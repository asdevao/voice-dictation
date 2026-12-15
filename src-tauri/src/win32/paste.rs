//! Win32 [`PasteSink`] implementation backed by a serialized worker thread and
//! a unit-testable decision engine.

use std::collections::HashSet;
use std::mem::size_of;
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::Duration;

use async_trait::async_trait;
use crossbeam_channel::{bounded, Sender};
use tokio::sync::oneshot;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
    KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, VIRTUAL_KEY, VK_CONTROL, VK_LCONTROL, VK_LMENU, VK_LSHIFT,
    VK_LWIN, VK_RCONTROL, VK_RETURN, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT, VK_V,
};

use crate::platform::{PasteOutcome, PasteSink, TargetEditability, TargetSnapshot};
use crate::types::{PasteResult, PasteStatus, Settings};
use crate::win32::clipboard::{
    self, ClipboardBackup, ClipboardBackupOutcome, ClipboardRestoreOutcome,
};
use crate::win32::foreground;
use crate::win32::uia;

/// Extra-info tag attached to every synthetic `SendInput` event emitted by this
/// application (`"VDIN"` in ASCII).
pub const SYNTHETIC_INPUT_EXTRA_INFO: usize = 0x5644_494E;

/// Contract paste codes aligned with `src/windows/recorder/ResultCard.tsx`.
pub const PASTE_CODE_OK: &str = "ok";
pub const PASTE_CODE_COPIED_ONLY: &str = "copiedOnly";
pub const PASTE_CODE_NOT_INSERTED: &str = "notInserted";
pub const PASTE_CODE_SKIPPED: &str = "skipped";
pub const PASTE_CODE_COPY_FAILED: &str = "copyFailed";
pub const PASTE_CODE_FAILED: &str = "failed";
pub const PASTE_CODE_CLIPBOARD_CHANGED: &str = "clipboardChanged";
pub const PASTE_CODE_BLOCKED_ELEVATED: &str = "blockedElevated";

/// Maximum text length (in Unicode scalar values) eligible for direct
/// `KEYEVENTF_UNICODE` typing when the clipboard holds an unbackupable format.
pub const UNICODE_DIRECT_MAX_CHARS: usize = 100;

const MODIFIER_WAIT_POLLS: usize = 50;
const MODIFIER_WAIT_STEP: Duration = Duration::from_millis(20);
const UIA_EDITABILITY_TIMEOUT: Duration = Duration::from_millis(200);
const UIA_TEXT_SNAPSHOT_TIMEOUT: Duration = Duration::from_millis(120);
const OVERLAY_REFOCUS_SETTLE: Duration = Duration::from_millis(40);
const PASTE_MIN_SETTLE: Duration = Duration::from_millis(250);
const PASTE_SLOW_APP_SETTLE: Duration = Duration::from_millis(450);
const PASTE_CONFIRM_POLL_STEP: Duration = Duration::from_millis(80);
const PASTE_CONFIRM_MAX_POLLS: usize = 8;

/// All modifier keys monitored before sending `Ctrl+V` / `Ctrl+Shift+V`.
const MODIFIER_VKS: [VIRTUAL_KEY; 8] = [
    VK_LSHIFT,
    VK_RSHIFT,
    VK_LCONTROL,
    VK_RCONTROL,
    VK_LMENU,
    VK_RMENU,
    VK_LWIN,
    VK_RWIN,
];

/// Abstraction over Win32 clipboard, foreground, UIA, and input primitives so
/// the full paste decision table can be tested without touching the host OS.
pub trait PasteOps: Send + Sync {
    fn current_foreground_root_handle(&self) -> Option<String>;
    fn is_overlay_window(&self, handle: &str) -> bool;
    fn is_window_valid(&self, handle: &str) -> bool;
    fn restore_foreground_window(&self, handle: &str) -> bool;
    fn is_self_elevated(&self) -> bool;
    fn is_window_elevated(&self, handle: &str) -> bool;
    fn probe_focused_editability(&self, timeout: Duration) -> TargetEditability;
    fn probe_focused_text(&self, timeout: Duration) -> Option<String>;
    fn any_modifier_pressed(&self) -> bool;
    fn backup_clipboard(&self) -> ClipboardBackupOutcome;
    fn write_text_for_paste(&self, text: &str) -> Result<u32, String>;
    fn clipboard_sequence_number(&self) -> u32;
    fn restore_clipboard(
        &self,
        backup: &ClipboardBackup,
        expected_seq: u32,
    ) -> ClipboardRestoreOutcome;
    fn send_paste_shortcut(&self, ctrl_shift_v: bool) -> Result<(), String>;
    fn send_unicode_text(&self, text: &str) -> Result<(), String>;
    fn sleep(&self, duration: Duration);
}

/// Real Win32 implementation of [`PasteOps`].
struct RealPasteOps {
    overlay_handles: Arc<Mutex<HashSet<String>>>,
}

impl PasteOps for RealPasteOps {
    fn current_foreground_root_handle(&self) -> Option<String> {
        foreground::current_foreground_root_handle()
    }

    fn is_overlay_window(&self, handle: &str) -> bool {
        self.overlay_handles
            .lock()
            .map(|set| set.contains(handle))
            .unwrap_or(false)
    }

    fn is_window_valid(&self, handle: &str) -> bool {
        foreground::is_window_valid(handle)
    }

    fn restore_foreground_window(&self, handle: &str) -> bool {
        foreground::restore_foreground_window(handle)
    }

    fn is_self_elevated(&self) -> bool {
        foreground::is_current_process_elevated()
    }

    fn is_window_elevated(&self, handle: &str) -> bool {
        foreground::is_window_elevated(handle)
    }

    fn probe_focused_editability(&self, timeout: Duration) -> TargetEditability {
        uia::probe_focused_editability(timeout)
    }

    fn probe_focused_text(&self, timeout: Duration) -> Option<String> {
        uia::probe_focused_text(timeout)
    }

    fn any_modifier_pressed(&self) -> bool {
        any_modifier_key_down()
    }

    fn backup_clipboard(&self) -> ClipboardBackupOutcome {
        clipboard::backup_clipboard()
    }

    fn write_text_for_paste(&self, text: &str) -> Result<u32, String> {
        clipboard::write_text_excluding_history(text)
    }

    fn clipboard_sequence_number(&self) -> u32 {
        clipboard::clipboard_sequence_number()
    }

    fn restore_clipboard(
        &self,
        backup: &ClipboardBackup,
        expected_seq: u32,
    ) -> ClipboardRestoreOutcome {
        clipboard::restore_clipboard_if_unchanged(backup, expected_seq)
    }

    fn send_paste_shortcut(&self, ctrl_shift_v: bool) -> Result<(), String> {
        send_win32_paste_shortcut(ctrl_shift_v)
    }

    fn send_unicode_text(&self, text: &str) -> Result<(), String> {
        send_win32_unicode_text(text)
    }

    fn sleep(&self, duration: Duration) {
        thread::sleep(duration);
    }
}

/// Checks via `GetAsyncKeyState` whether any left/right Shift, Ctrl, Alt, or
/// Win modifier key is currently held down.
pub fn any_modifier_key_down() -> bool {
    MODIFIER_VKS.iter().any(|vk| {
        let state = unsafe { GetAsyncKeyState(i32::from(vk.0)) };
        (state as u16 & 0x8000) != 0
    })
}

fn keyboard_input(vk: VIRTUAL_KEY, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: SYNTHETIC_INPUT_EXTRA_INFO,
            },
        },
    }
}

/// Emits `Ctrl+V` or `Ctrl+Shift+V` via `SendInput`.
pub fn send_win32_paste_shortcut(ctrl_shift_v: bool) -> Result<(), String> {
    let inputs: Vec<INPUT> = if ctrl_shift_v {
        vec![
            keyboard_input(VK_CONTROL, 0, KEYBD_EVENT_FLAGS(0)),
            keyboard_input(VK_SHIFT, 0, KEYBD_EVENT_FLAGS(0)),
            keyboard_input(VK_V, 0, KEYBD_EVENT_FLAGS(0)),
            keyboard_input(VK_V, 0, KEYEVENTF_KEYUP),
            keyboard_input(VK_SHIFT, 0, KEYEVENTF_KEYUP),
            keyboard_input(VK_CONTROL, 0, KEYEVENTF_KEYUP),
        ]
    } else {
        vec![
            keyboard_input(VK_CONTROL, 0, KEYBD_EVENT_FLAGS(0)),
            keyboard_input(VK_V, 0, KEYBD_EVENT_FLAGS(0)),
            keyboard_input(VK_V, 0, KEYEVENTF_KEYUP),
            keyboard_input(VK_CONTROL, 0, KEYEVENTF_KEYUP),
        ]
    };

    let sent = unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
    if sent as usize != inputs.len() {
        return Err(format!(
            "SendInput only inserted {sent} of {} events",
            inputs.len()
        ));
    }
    Ok(())
}

/// Types short text directly via `SendInput` + `KEYEVENTF_UNICODE` without
/// touching the clipboard.
pub fn send_win32_unicode_text(text: &str) -> Result<(), String> {
    if text.is_empty() {
        return Ok(());
    }
    let mut inputs = Vec::with_capacity(text.len() * 2);
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\r' && chars.peek() == Some(&'\n') {
            continue;
        }
        if ch == '\n' || ch == '\r' {
            inputs.push(keyboard_input(VK_RETURN, 0, KEYBD_EVENT_FLAGS(0)));
            inputs.push(keyboard_input(VK_RETURN, 0, KEYEVENTF_KEYUP));
            continue;
        }
        let mut utf16 = [0u16; 2];
        for unit in ch.encode_utf16(&mut utf16) {
            inputs.push(keyboard_input(VIRTUAL_KEY(0), *unit, KEYEVENTF_UNICODE));
            inputs.push(keyboard_input(
                VIRTUAL_KEY(0),
                *unit,
                KEYEVENTF_UNICODE | KEYEVENTF_KEYUP,
            ));
        }
    }
    if inputs.is_empty() {
        return Ok(());
    }
    for chunk in inputs.chunks(64) {
        let sent = unsafe { SendInput(chunk, size_of::<INPUT>() as i32) };
        if sent as usize != chunk.len() {
            return Err(format!(
                "SendInput(UNICODE) only inserted {sent} of {} events",
                chunk.len()
            ));
        }
    }
    Ok(())
}

fn outcome(status: PasteStatus, code: &str, app_name: Option<String>) -> PasteOutcome {
    PasteOutcome {
        result: PasteResult {
            status,
            code: code.to_string(),
        },
        app_name,
    }
}

/// Attempts copy-only delivery without overwriting clipboard history flags.
fn copy_only_fallback(
    text: &str,
    app_name: Option<String>,
    success_status: PasteStatus,
    success_code: &str,
    ops: &dyn PasteOps,
) -> PasteOutcome {
    match ops.write_text_for_paste(text) {
        Ok(_) => outcome(success_status, success_code, app_name),
        Err(err) => {
            tracing::warn!(error = %err, "Copy-only clipboard write failed");
            outcome(PasteStatus::Failed, PASTE_CODE_COPY_FAILED, app_name)
        }
    }
}

/// Attempts direct Unicode insertion for short text when the clipboard cannot
/// be safely overwritten.
fn unicode_or_skip_fallback(
    text: &str,
    app_name: Option<String>,
    clipboard_unavailable: bool,
    ops: &dyn PasteOps,
) -> PasteOutcome {
    if text.chars().count() <= UNICODE_DIRECT_MAX_CHARS {
        match ops.send_unicode_text(text) {
            Ok(()) => outcome(PasteStatus::Pasted, PASTE_CODE_OK, app_name),
            Err(err) => {
                tracing::warn!(error = %err, "Direct Unicode SendInput fallback failed");
                outcome(PasteStatus::Failed, PASTE_CODE_FAILED, app_name)
            }
        }
    } else if clipboard_unavailable {
        outcome(PasteStatus::Failed, PASTE_CODE_FAILED, app_name)
    } else {
        outcome(PasteStatus::Skipped, PASTE_CODE_SKIPPED, app_name)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PasteConsumption {
    Confirmed,
    NotConsumed,
    Unverifiable,
}

fn wait_and_confirm_consumption(
    text: &str,
    before_text: Option<&str>,
    is_slow_app: bool,
    expected_seq: u32,
    ops: &dyn PasteOps,
) -> (PasteConsumption, bool) {
    let initial_settle = if is_slow_app && before_text.is_none() {
        PASTE_SLOW_APP_SETTLE
    } else {
        PASTE_MIN_SETTLE
    };
    ops.sleep(initial_settle);

    if ops.clipboard_sequence_number() != expected_seq {
        return (PasteConsumption::Unverifiable, true);
    }

    let Some(before) = before_text else {
        return (PasteConsumption::Unverifiable, false);
    };

    let mut saw_unchanged_snapshot = false;
    for attempt in 0..PASTE_CONFIRM_MAX_POLLS {
        if let Some(after) = ops.probe_focused_text(UIA_TEXT_SNAPSHOT_TIMEOUT) {
            if after != before {
                let seq_changed = ops.clipboard_sequence_number() != expected_seq;
                return (PasteConsumption::Confirmed, seq_changed);
            }
            saw_unchanged_snapshot = true;
        }
        if ops.clipboard_sequence_number() != expected_seq {
            return (PasteConsumption::Unverifiable, true);
        }
        if attempt + 1 < PASTE_CONFIRM_MAX_POLLS {
            ops.sleep(PASTE_CONFIRM_POLL_STEP);
        }
    }

    let seq_changed = ops.clipboard_sequence_number() != expected_seq;
    if saw_unchanged_snapshot && !before.contains(text) {
        (PasteConsumption::NotConsumed, seq_changed)
    } else {
        (PasteConsumption::Unverifiable, seq_changed)
    }
}

/// Core pure decision flow for automatic text delivery.
pub fn deliver_with_ops(
    text: &str,
    target: &TargetSnapshot,
    settings: &Settings,
    ops: &dyn PasteOps,
) -> PasteOutcome {
    let app_name = target.app_name.clone();

    if text.is_empty() || !settings.auto_paste {
        return outcome(PasteStatus::Skipped, PASTE_CODE_SKIPPED, app_name);
    }

    let Some(captured_handle) = target.handle.as_deref() else {
        return copy_only_fallback(
            text,
            app_name,
            PasteStatus::CopiedOnly,
            PASTE_CODE_COPIED_ONLY,
            ops,
        );
    };

    // 1. Focus check: never steal focus from a different application the user
    //    switched to. Only restore focus to the captured target if focus
    //    briefly drifted to one of our own non-interactive overlay windows.
    let current_fg = ops.current_foreground_root_handle();
    if current_fg.as_deref() != Some(captured_handle) {
        let drifted_to_overlay = current_fg
            .as_deref()
            .is_some_and(|fg| ops.is_overlay_window(fg));
        if drifted_to_overlay && ops.is_window_valid(captured_handle) {
            if ops.restore_foreground_window(captured_handle) {
                ops.sleep(OVERLAY_REFOCUS_SETTLE);
            }
            if ops.current_foreground_root_handle().as_deref() != Some(captured_handle) {
                return outcome(PasteStatus::Skipped, PASTE_CODE_SKIPPED, app_name);
            }
        } else {
            return outcome(PasteStatus::Skipped, PASTE_CODE_SKIPPED, app_name);
        }
    }

    // 2. UIPI check: a non-elevated app cannot inject SendInput into an
    //    elevated window. Fall back honestly to copy-only.
    let target_elevated = target.is_elevated || ops.is_window_elevated(captured_handle);
    if foreground::is_blocked_by_uipi(target_elevated, ops.is_self_elevated()) {
        return copy_only_fallback(
            text,
            app_name,
            PasteStatus::BlockedElevated,
            PASTE_CODE_BLOCKED_ELEVATED,
            ops,
        );
    }

    // 3. Focused control editability check (capture-time hint + bounded UIA).
    let editability = match target.editability {
        TargetEditability::NotEditable => TargetEditability::NotEditable,
        _ => ops.probe_focused_editability(UIA_EDITABILITY_TIMEOUT),
    };
    if editability == TargetEditability::NotEditable {
        return copy_only_fallback(
            text,
            app_name,
            PasteStatus::NotInserted,
            PASTE_CODE_NOT_INSERTED,
            ops,
        );
    }

    // 4. Wait for the user to release held modifier keys (never synthesize
    //    modifier key-up events).
    let mut modifiers_released = !ops.any_modifier_pressed();
    if !modifiers_released {
        for _ in 0..MODIFIER_WAIT_POLLS {
            ops.sleep(MODIFIER_WAIT_STEP);
            if !ops.any_modifier_pressed() {
                modifiers_released = true;
                break;
            }
        }
    }
    if !modifiers_released {
        return copy_only_fallback(
            text,
            app_name,
            PasteStatus::CopiedOnly,
            PASTE_CODE_COPIED_ONLY,
            ops,
        );
    }

    // Re-check foreground right before mutating the clipboard or sending keys.
    if ops.current_foreground_root_handle().as_deref() != Some(captured_handle) {
        return outcome(PasteStatus::Skipped, PASTE_CODE_SKIPPED, app_name);
    }

    // 5. Back up the clipboard safely before writing dictated text.
    let backup = match ops.backup_clipboard() {
        ClipboardBackupOutcome::BackedUp(backup) => backup,
        ClipboardBackupOutcome::UnsafeToOverwrite => {
            return unicode_or_skip_fallback(text, app_name, false, ops);
        }
        ClipboardBackupOutcome::OpenFailed(err) => {
            tracing::warn!(error = %err, "Could not open clipboard for backup");
            return unicode_or_skip_fallback(text, app_name, true, ops);
        }
    };

    // 6. Capture pre-paste UIA text snapshot (best effort, bounded timeout).
    let before_text = ops.probe_focused_text(UIA_TEXT_SNAPSHOT_TIMEOUT);

    // 7. Write dictated text with Win+V / Cloud Clipboard exclusion markers.
    let seq = match ops.write_text_for_paste(text) {
        Ok(seq) => seq,
        Err(err) => {
            tracing::warn!(error = %err, "Failed to write dictated text to clipboard");
            if text.chars().count() <= UNICODE_DIRECT_MAX_CHARS {
                return match ops.send_unicode_text(text) {
                    Ok(()) => outcome(PasteStatus::Pasted, PASTE_CODE_OK, app_name),
                    Err(_) => outcome(PasteStatus::Failed, PASTE_CODE_FAILED, app_name),
                };
            }
            return outcome(PasteStatus::Failed, PASTE_CODE_COPY_FAILED, app_name);
        }
    };

    // 8. Send Ctrl+V (or Ctrl+Shift+V for terminal-class apps when enabled).
    let use_ctrl_shift_v = settings.terminal_paste_workaround && target.is_terminal;
    if let Err(err) = ops.send_paste_shortcut(use_ctrl_shift_v) {
        tracing::warn!(error = %err, use_ctrl_shift_v, "SendInput paste shortcut failed");
        // Text is already on the clipboard; leave it there so the user can
        // paste manually instead of restoring the old clipboard.
        return outcome(PasteStatus::NotInserted, PASTE_CODE_NOT_INSERTED, app_name);
    }

    // 9. Confirm consumption and restore clipboard only if unchanged.
    let is_slow_app = target
        .app_name
        .as_deref()
        .is_some_and(foreground::is_slow_paste_process);
    let (consumption, seq_changed) =
        wait_and_confirm_consumption(text, before_text.as_deref(), is_slow_app, seq, ops);

    if seq_changed {
        return outcome(
            PasteStatus::ClipboardChanged,
            PASTE_CODE_CLIPBOARD_CHANGED,
            app_name,
        );
    }

    match consumption {
        PasteConsumption::NotConsumed => {
            // Leave the dictated text on the clipboard so the user can press
            // Ctrl+V manually.
            outcome(PasteStatus::NotInserted, PASTE_CODE_NOT_INSERTED, app_name)
        }
        PasteConsumption::Confirmed | PasteConsumption::Unverifiable => {
            match ops.restore_clipboard(&backup, seq) {
                ClipboardRestoreOutcome::Restored => {
                    outcome(PasteStatus::Pasted, PASTE_CODE_OK, app_name)
                }
                ClipboardRestoreOutcome::ClipboardChanged => outcome(
                    PasteStatus::ClipboardChanged,
                    PASTE_CODE_CLIPBOARD_CHANGED,
                    app_name,
                ),
                ClipboardRestoreOutcome::Failed => {
                    tracing::warn!("Paste completed, but restoring prior clipboard failed");
                    outcome(PasteStatus::Pasted, PASTE_CODE_OK, app_name)
                }
            }
        }
    }
}

/// Wait before reading the control text after a paste: applications update
/// their text asynchronously after the paste shortcut.
const PASTE_SETTLE_BEFORE_READ: Duration = Duration::from_millis(150);

/// Receives successful pastes so the learning features can watch the pasted
/// text. Called on the paste worker thread; implementations must not block.
pub trait PasteListener: Send + Sync {
    fn text_pasted(&self, record: crate::learning::PasteRecord);
}

/// Normalizes line endings and trailing whitespace of control text.
fn normalize_control_text(text: &str) -> String {
    text.replace("\r\n", "\n").trim_end().to_string()
}

/// Returns the control text to use as the baseline after a paste, or `None`
/// when the control text cannot serve as baseline: unreadable, or the pasted
/// text is not found in it (control not updated yet, text truncated, or text
/// read from another control).
pub fn usable_text_after_paste(pasted_text: &str, control_text: Option<&str>) -> Option<String> {
    let control = normalize_control_text(control_text?);
    let pasted = normalize_control_text(pasted_text);
    if pasted.is_empty() || !control.contains(&pasted) {
        return None;
    }
    Some(control)
}

/// Reads the control that received the paste for the learning features (R43):
/// UI Automation runtime identifier, editability and text. Returns `None`
/// when the control has no readable identifier or is not editable; the text
/// baseline is `None` when it cannot be read (the caller skips such pastes).
fn read_paste_record(
    text: &str,
    target: &TargetSnapshot,
    ops: &RealPasteOps,
) -> Option<crate::learning::PasteRecord> {
    ops.sleep(PASTE_SETTLE_BEFORE_READ);
    let identity = uia::probe_focused_identity(UIA_TEXT_SNAPSHOT_TIMEOUT, true);
    let control_id = identity.runtime_id?;
    if identity.editability != TargetEditability::Editable {
        return None;
    }
    let window = ops
        .current_foreground_root_handle()
        .or_else(|| target.handle.clone())?;
    Some(crate::learning::PasteRecord {
        window,
        control_id,
        pasted_text: text.to_string(),
        text_after_paste: usable_text_after_paste(text, identity.text.as_deref()),
        pasted_at_ms: crate::learning::unix_now_ms(),
    })
}

struct PasteJob {
    text: String,
    target: TargetSnapshot,
    settings: Settings,
    reply: oneshot::Sender<PasteOutcome>,
}

/// Real Windows [`PasteSink`] that serializes all clipboard and input delivery
/// onto a dedicated worker thread.
pub struct Win32PasteSink {
    overlay_handles: Arc<Mutex<HashSet<String>>>,
    listener: Mutex<Option<Arc<dyn PasteListener>>>,
    worker: OnceLock<Sender<PasteJob>>,
}

impl Default for Win32PasteSink {
    fn default() -> Self {
        Self::new()
    }
}

impl Win32PasteSink {
    pub fn new() -> Self {
        Self {
            overlay_handles: Arc::new(Mutex::new(HashSet::new())),
            listener: Mutex::new(None),
            worker: OnceLock::new(),
        }
    }

    /// Sets the listener told about successful pastes. Call before the first
    /// paste: the paste worker takes the listener when it starts.
    pub fn set_listener(&self, listener: Arc<dyn PasteListener>) {
        if let Ok(mut slot) = self.listener.lock() {
            *slot = Some(listener);
        }
    }

    /// Registers one of this application's non-interactive overlay window
    /// handles (`recorder`, `toast-notice`) so brief focus drift onto it can
    /// safely return to the captured target without ever stealing focus from
    /// another application.
    pub fn register_overlay_handle(&self, handle: String) {
        if let Ok(mut set) = self.overlay_handles.lock() {
            set.insert(handle);
        }
    }

    fn worker_sender(&self) -> &Sender<PasteJob> {
        self.worker.get_or_init(|| {
            let (tx, rx) = bounded::<PasteJob>(8);
            let overlay_handles = Arc::clone(&self.overlay_handles);
            let listener = self.listener.lock().ok().and_then(|slot| slot.clone());
            let _ = thread::Builder::new()
                .name("vd-paste-worker".to_string())
                .spawn(move || {
                    let ops = RealPasteOps { overlay_handles };
                    while let Ok(job) = rx.recv() {
                        let PasteJob {
                            text,
                            target,
                            settings,
                            reply,
                        } = job;
                        let result = deliver_with_ops(&text, &target, &settings, &ops);
                        // The session gets its result first; reading the
                        // control for the learning features takes extra time.
                        let _ = reply.send(result.clone());
                        if result.result.status == PasteStatus::Pasted {
                            if let Some(listener) = &listener {
                                if let Some(record) = read_paste_record(&text, &target, &ops) {
                                    listener.text_pasted(record);
                                }
                            }
                        }
                    }
                });
            tx
        })
    }
}

#[async_trait]
impl PasteSink for Win32PasteSink {
    fn capture_target(&self) -> TargetSnapshot {
        foreground::capture_foreground_target()
    }

    async fn deliver_text(
        &self,
        text: &str,
        target: &TargetSnapshot,
        settings: &Settings,
    ) -> PasteOutcome {
        let (reply_tx, reply_rx) = oneshot::channel();
        let job = PasteJob {
            text: text.to_string(),
            target: target.clone(),
            settings: settings.clone(),
            reply: reply_tx,
        };
        if self.worker_sender().send(job).is_err() {
            return outcome(
                PasteStatus::Failed,
                PASTE_CODE_FAILED,
                target.app_name.clone(),
            );
        }
        reply_rx.await.unwrap_or_else(|_| {
            outcome(
                PasteStatus::Failed,
                PASTE_CODE_FAILED,
                target.app_name.clone(),
            )
        })
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn text_after_paste_baseline_requires_the_pasted_text_in_the_control() {
        let baseline = super::usable_text_after_paste("你好", Some("前文你好\r\n后文"));
        assert_eq!(baseline.as_deref(), Some("前文你好\n后文"));
        // Not updated yet, or read from another control.
        assert_eq!(super::usable_text_after_paste("你好", Some("前文")), None);
        assert_eq!(super::usable_text_after_paste("你好", None), None);
        assert_eq!(super::usable_text_after_paste("", Some("x")), None);
    }

    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;
    use crate::win32::clipboard::ClipboardFormatEntry;

    struct MockPasteOps {
        foreground_sequence: Mutex<Vec<Option<String>>>,
        overlay_handles: HashSet<String>,
        window_valid: bool,
        restore_focus_ok: bool,
        self_elevated: bool,
        window_elevated: bool,
        editability: TargetEditability,
        text_snapshots: Mutex<Vec<Option<String>>>,
        modifier_polls: Mutex<Vec<bool>>,
        backup_outcome: Mutex<Option<ClipboardBackupOutcome>>,
        write_result: Mutex<Result<u32, String>>,
        sequence_numbers: Mutex<Vec<u32>>,
        restore_outcome: ClipboardRestoreOutcome,
        paste_shortcut_result: Mutex<Result<(), String>>,
        unicode_result: Mutex<Result<(), String>>,
        // Observations
        sent_shortcuts: Mutex<Vec<bool>>,
        sent_unicode: Mutex<Vec<String>>,
        clipboard_writes: Mutex<Vec<String>>,
        restore_calls: AtomicUsize,
        focus_restore_calls: AtomicUsize,
    }

    impl Default for MockPasteOps {
        fn default() -> Self {
            Self {
                foreground_sequence: Mutex::new(vec![Some("0x0000000000010001".to_string())]),
                overlay_handles: HashSet::new(),
                window_valid: true,
                restore_focus_ok: true,
                self_elevated: false,
                window_elevated: false,
                editability: TargetEditability::Editable,
                text_snapshots: Mutex::new(vec![]),
                modifier_polls: Mutex::new(vec![false]),
                backup_outcome: Mutex::new(Some(ClipboardBackupOutcome::BackedUp(
                    ClipboardBackup {
                        entries: vec![ClipboardFormatEntry {
                            format: 13,
                            bytes: b"old\0".to_vec(),
                        }],
                    },
                ))),
                write_result: Mutex::new(Ok(42)),
                sequence_numbers: Mutex::new(vec![42]),
                restore_outcome: ClipboardRestoreOutcome::Restored,
                paste_shortcut_result: Mutex::new(Ok(())),
                unicode_result: Mutex::new(Ok(())),
                sent_shortcuts: Mutex::new(Vec::new()),
                sent_unicode: Mutex::new(Vec::new()),
                clipboard_writes: Mutex::new(Vec::new()),
                restore_calls: AtomicUsize::new(0),
                focus_restore_calls: AtomicUsize::new(0),
            }
        }
    }

    impl PasteOps for MockPasteOps {
        fn current_foreground_root_handle(&self) -> Option<String> {
            let mut seq = self.foreground_sequence.lock().unwrap();
            if seq.len() > 1 {
                seq.remove(0)
            } else {
                seq.first().cloned().flatten()
            }
        }

        fn is_overlay_window(&self, handle: &str) -> bool {
            self.overlay_handles.contains(handle)
        }

        fn is_window_valid(&self, _handle: &str) -> bool {
            self.window_valid
        }

        fn restore_foreground_window(&self, _handle: &str) -> bool {
            self.focus_restore_calls.fetch_add(1, Ordering::SeqCst);
            self.restore_focus_ok
        }

        fn is_self_elevated(&self) -> bool {
            self.self_elevated
        }

        fn is_window_elevated(&self, _handle: &str) -> bool {
            self.window_elevated
        }

        fn probe_focused_editability(&self, _timeout: Duration) -> TargetEditability {
            self.editability
        }

        fn probe_focused_text(&self, _timeout: Duration) -> Option<String> {
            let mut snaps = self.text_snapshots.lock().unwrap();
            if snaps.len() > 1 {
                snaps.remove(0)
            } else {
                snaps.first().cloned().flatten()
            }
        }

        fn any_modifier_pressed(&self) -> bool {
            let mut polls = self.modifier_polls.lock().unwrap();
            if polls.len() > 1 {
                polls.remove(0)
            } else {
                polls.first().copied().unwrap_or(false)
            }
        }

        fn backup_clipboard(&self) -> ClipboardBackupOutcome {
            self.backup_outcome
                .lock()
                .unwrap()
                .clone()
                .unwrap_or(ClipboardBackupOutcome::BackedUp(ClipboardBackup::default()))
        }

        fn write_text_for_paste(&self, text: &str) -> Result<u32, String> {
            self.clipboard_writes.lock().unwrap().push(text.to_string());
            self.write_result.lock().unwrap().clone()
        }

        fn clipboard_sequence_number(&self) -> u32 {
            let mut seqs = self.sequence_numbers.lock().unwrap();
            if seqs.len() > 1 {
                seqs.remove(0)
            } else {
                seqs.first().copied().unwrap_or(42)
            }
        }

        fn restore_clipboard(
            &self,
            _backup: &ClipboardBackup,
            _expected_seq: u32,
        ) -> ClipboardRestoreOutcome {
            self.restore_calls.fetch_add(1, Ordering::SeqCst);
            self.restore_outcome
        }

        fn send_paste_shortcut(&self, ctrl_shift_v: bool) -> Result<(), String> {
            self.sent_shortcuts.lock().unwrap().push(ctrl_shift_v);
            self.paste_shortcut_result.lock().unwrap().clone()
        }

        fn send_unicode_text(&self, text: &str) -> Result<(), String> {
            self.sent_unicode.lock().unwrap().push(text.to_string());
            self.unicode_result.lock().unwrap().clone()
        }

        fn sleep(&self, _duration: Duration) {}
    }

    fn editor_target() -> TargetSnapshot {
        TargetSnapshot {
            handle: Some("0x0000000000010001".to_string()),
            app_name: Some("notepad.exe".to_string()),
            window_title: Some("Untitled - Notepad".to_string()),
            focus_handle: Some("0x0000000000010002".to_string()),
            editability: TargetEditability::Editable,
            is_terminal: false,
            is_elevated: false,
        }
    }

    #[test]
    fn auto_paste_off_returns_skipped_without_touching_clipboard() {
        let ops = MockPasteOps::default();
        let settings = Settings {
            auto_paste: false,
            ..Settings::default()
        };
        let res = deliver_with_ops("hello", &editor_target(), &settings, &ops);
        assert_eq!(res.result.status, PasteStatus::Skipped);
        assert_eq!(res.result.code, PASTE_CODE_SKIPPED);
        assert!(ops.clipboard_writes.lock().unwrap().is_empty());
        assert!(ops.sent_shortcuts.lock().unwrap().is_empty());
    }

    #[test]
    fn switching_to_another_app_never_steals_focus_and_returns_skipped() {
        let ops = MockPasteOps {
            foreground_sequence: Mutex::new(vec![Some("0x0000000000099999".to_string())]),
            ..MockPasteOps::default()
        };
        let res = deliver_with_ops("hello", &editor_target(), &Settings::default(), &ops);
        assert_eq!(res.result.status, PasteStatus::Skipped);
        assert_eq!(res.result.code, PASTE_CODE_SKIPPED);
        assert_eq!(ops.focus_restore_calls.load(Ordering::SeqCst), 0);
        assert!(ops.sent_shortcuts.lock().unwrap().is_empty());
    }

    #[test]
    fn brief_drift_to_own_overlay_refocuses_target_and_pastes() {
        let mut overlays = HashSet::new();
        overlays.insert("0x000000000000aaaa".to_string());
        let ops = MockPasteOps {
            foreground_sequence: Mutex::new(vec![
                Some("0x000000000000aaaa".to_string()),
                Some("0x0000000000010001".to_string()),
                Some("0x0000000000010001".to_string()),
            ]),
            overlay_handles: overlays,
            ..MockPasteOps::default()
        };
        let res = deliver_with_ops("hello", &editor_target(), &Settings::default(), &ops);
        assert_eq!(res.result.status, PasteStatus::Pasted);
        assert_eq!(res.result.code, PASTE_CODE_OK);
        assert_eq!(ops.focus_restore_calls.load(Ordering::SeqCst), 1);
        assert_eq!(*ops.sent_shortcuts.lock().unwrap(), vec![false]);
        assert_eq!(ops.restore_calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn elevated_target_copies_to_clipboard_and_reports_blocked_elevated() {
        let ops = MockPasteOps {
            window_elevated: true,
            ..MockPasteOps::default()
        };
        let mut target = editor_target();
        target.is_elevated = true;
        let res = deliver_with_ops("admin text", &target, &Settings::default(), &ops);
        assert_eq!(res.result.status, PasteStatus::BlockedElevated);
        assert_eq!(res.result.code, PASTE_CODE_BLOCKED_ELEVATED);
        assert!(ops.sent_shortcuts.lock().unwrap().is_empty());
        assert_eq!(*ops.clipboard_writes.lock().unwrap(), vec!["admin text"]);
        assert_eq!(ops.restore_calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn non_editable_target_copies_only_and_reports_not_inserted() {
        let ops = MockPasteOps {
            editability: TargetEditability::NotEditable,
            ..MockPasteOps::default()
        };
        let res = deliver_with_ops("hello", &editor_target(), &Settings::default(), &ops);
        assert_eq!(res.result.status, PasteStatus::NotInserted);
        assert_eq!(res.result.code, PASTE_CODE_NOT_INSERTED);
        assert!(ops.sent_shortcuts.lock().unwrap().is_empty());
        assert_eq!(*ops.clipboard_writes.lock().unwrap(), vec!["hello"]);
    }

    #[test]
    fn modifiers_held_past_timeout_falls_back_to_copied_only() {
        let ops = MockPasteOps {
            modifier_polls: Mutex::new(vec![true]),
            ..MockPasteOps::default()
        };
        let res = deliver_with_ops("hello", &editor_target(), &Settings::default(), &ops);
        assert_eq!(res.result.status, PasteStatus::CopiedOnly);
        assert_eq!(res.result.code, PASTE_CODE_COPIED_ONLY);
        assert!(ops.sent_shortcuts.lock().unwrap().is_empty());
        assert_eq!(*ops.clipboard_writes.lock().unwrap(), vec!["hello"]);
    }

    #[test]
    fn terminal_target_uses_ctrl_shift_v_when_enabled_and_ctrl_v_when_disabled() {
        let mut target = editor_target();
        target.app_name = Some("WindowsTerminal.exe".to_string());
        target.is_terminal = true;

        let ops_enabled = MockPasteOps::default();
        let res = deliver_with_ops("ls -la", &target, &Settings::default(), &ops_enabled);
        assert_eq!(res.result.status, PasteStatus::Pasted);
        assert_eq!(*ops_enabled.sent_shortcuts.lock().unwrap(), vec![true]);

        let ops_disabled = MockPasteOps::default();
        let settings = Settings {
            terminal_paste_workaround: false,
            ..Settings::default()
        };
        let res = deliver_with_ops("ls -la", &target, &settings, &ops_disabled);
        assert_eq!(res.result.status, PasteStatus::Pasted);
        assert_eq!(*ops_disabled.sent_shortcuts.lock().unwrap(), vec![false]);
    }

    #[test]
    fn paste_confirmed_by_uia_change_restores_clipboard_and_reports_pasted() {
        let ops = MockPasteOps {
            text_snapshots: Mutex::new(vec![
                Some("prefix ".to_string()),
                Some("prefix hello".to_string()),
            ]),
            ..MockPasteOps::default()
        };
        let res = deliver_with_ops("hello", &editor_target(), &Settings::default(), &ops);
        assert_eq!(res.result.status, PasteStatus::Pasted);
        assert_eq!(res.result.code, PASTE_CODE_OK);
        assert_eq!(ops.restore_calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn paste_not_consumed_per_uia_leaves_text_on_clipboard_and_reports_not_inserted() {
        let ops = MockPasteOps {
            text_snapshots: Mutex::new(vec![Some("unchanged".to_string())]),
            ..MockPasteOps::default()
        };
        let res = deliver_with_ops("hello", &editor_target(), &Settings::default(), &ops);
        assert_eq!(res.result.status, PasteStatus::NotInserted);
        assert_eq!(res.result.code, PASTE_CODE_NOT_INSERTED);
        assert_eq!(ops.restore_calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn clipboard_changed_during_paste_skips_restore_and_reports_clipboard_changed() {
        let ops = MockPasteOps {
            sequence_numbers: Mutex::new(vec![43]),
            ..MockPasteOps::default()
        };
        let res = deliver_with_ops("hello", &editor_target(), &Settings::default(), &ops);
        assert_eq!(res.result.status, PasteStatus::ClipboardChanged);
        assert_eq!(res.result.code, PASTE_CODE_CLIPBOARD_CHANGED);
        assert_eq!(ops.restore_calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn unsafe_clipboard_format_uses_unicode_for_short_text_and_skips_long_text() {
        let short_ops = MockPasteOps {
            backup_outcome: Mutex::new(Some(ClipboardBackupOutcome::UnsafeToOverwrite)),
            ..MockPasteOps::default()
        };
        let res_short = deliver_with_ops(
            "short text",
            &editor_target(),
            &Settings::default(),
            &short_ops,
        );
        assert_eq!(res_short.result.status, PasteStatus::Pasted);
        assert_eq!(res_short.result.code, PASTE_CODE_OK);
        assert!(short_ops.clipboard_writes.lock().unwrap().is_empty());
        assert_eq!(*short_ops.sent_unicode.lock().unwrap(), vec!["short text"]);

        let long_text = "a".repeat(UNICODE_DIRECT_MAX_CHARS + 5);
        let long_ops = MockPasteOps {
            backup_outcome: Mutex::new(Some(ClipboardBackupOutcome::UnsafeToOverwrite)),
            ..MockPasteOps::default()
        };
        let res_long = deliver_with_ops(
            &long_text,
            &editor_target(),
            &Settings::default(),
            &long_ops,
        );
        assert_eq!(res_long.result.status, PasteStatus::Skipped);
        assert_eq!(res_long.result.code, PASTE_CODE_SKIPPED);
        assert!(long_ops.clipboard_writes.lock().unwrap().is_empty());
        assert!(long_ops.sent_unicode.lock().unwrap().is_empty());
    }

    #[test]
    fn copy_failure_and_total_delivery_failure_map_to_distinct_codes() {
        let elevated_copy_fail = MockPasteOps {
            window_elevated: true,
            write_result: Mutex::new(Err("clipboard locked".to_string())),
            ..MockPasteOps::default()
        };
        let res = deliver_with_ops(
            "secret",
            &editor_target(),
            &Settings::default(),
            &elevated_copy_fail,
        );
        assert_eq!(res.result.status, PasteStatus::Failed);
        assert_eq!(res.result.code, PASTE_CODE_COPY_FAILED);

        let both_fail = MockPasteOps {
            backup_outcome: Mutex::new(Some(ClipboardBackupOutcome::OpenFailed("locked".into()))),
            unicode_result: Mutex::new(Err("sendinput blocked".into())),
            ..MockPasteOps::default()
        };
        let res = deliver_with_ops("short", &editor_target(), &Settings::default(), &both_fail);
        assert_eq!(res.result.status, PasteStatus::Failed);
        assert_eq!(res.result.code, PASTE_CODE_FAILED);
    }
}
