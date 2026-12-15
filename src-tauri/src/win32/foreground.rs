//! Foreground window inspection, process metadata, elevation detection, and
//! terminal-class classification.

use std::ffi::c_void;
use std::mem::size_of;
use std::path::Path;
use std::sync::OnceLock;

use windows::core::{BOOL, PWSTR};
use windows::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, HANDLE, HWND, LPARAM};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, OpenProcess, OpenProcessToken,
    QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, GetAncestor, GetClassNameW, GetForegroundWindow, GetGUIThreadInfo,
    GetWindowTextW, GetWindowThreadProcessId, IsWindow, SetForegroundWindow, GA_ROOT,
    GUITHREADINFO,
};

use crate::platform::{TargetEditability, TargetSnapshot};

/// Terminal-class process image names (lowercase, with `.exe` suffix).
const TERMINAL_PROCESSES: &[&str] = &[
    "windowsterminal.exe",
    "wt.exe",
    "cmd.exe",
    "powershell.exe",
    "pwsh.exe",
    "mintty.exe",
    "alacritty.exe",
    "wezterm-gui.exe",
    "wezterm.exe",
    "kitty.exe",
    "hyper.exe",
    "tabby.exe",
    "conhost.exe",
    "conemu.exe",
    "conemu64.exe",
    "conemuc.exe",
    "conemuc64.exe",
    "rio.exe",
    "warp.exe",
];

/// Applications known to consume clipboard paste asynchronously / slowly
/// (Office, Electron/Chromium shells, remote desktop clients).
const SLOW_PASTE_PROCESSES: &[&str] = &[
    "winword.exe",
    "excel.exe",
    "powerpnt.exe",
    "outlook.exe",
    "olk.exe",
    "onenote.exe",
    "mstsc.exe",
    "msrdc.exe",
    "code.exe",
    "code - insiders.exe",
    "cursor.exe",
    "slack.exe",
    "discord.exe",
    "teams.exe",
    "ms-teams.exe",
    "wechat.exe",
    "weixin.exe",
    "feishu.exe",
    "lark.exe",
    "dingtalk.exe",
    "notion.exe",
    "obsidian.exe",
];

/// Shell / desktop window classes that never accept text insertion.
const NON_EDITABLE_WINDOW_CLASSES: &[&str] = &[
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "NotifyIconOverflowWindow",
    "MultitaskingViewFrame",
];

/// Classic Win32 / terminal window classes known to accept text input.
const KNOWN_EDITABLE_WINDOW_CLASSES: &[&str] = &[
    "Edit",
    "RichEdit",
    "RichEdit20A",
    "RichEdit20W",
    "RICHEDIT50W",
    "RichEditD2DPT",
    "Scintilla",
    "ConsoleWindowClass",
    "CASCADIA_HOSTING_WINDOW_CLASS",
];

/// RAII wrapper for a Win32 `HANDLE` that closes it on drop.
struct OwnedHandle(HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: `self.0` is an owned Win32 kernel handle obtained from
            // `OpenProcess` or `OpenProcessToken`.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

/// Formats a native `HWND` as a canonical hex string.
pub fn format_hwnd(hwnd: HWND) -> Option<String> {
    if hwnd.is_invalid() {
        None
    } else {
        Some(format!("0x{:016x}", hwnd.0 as usize))
    }
}

/// Parses a formatted `HWND` hex string back into a Win32 `HWND`.
pub fn parse_hwnd(raw: &str) -> Option<HWND> {
    let hex = raw
        .strip_prefix("0x")
        .or_else(|| raw.strip_prefix("0X"))
        .unwrap_or(raw);
    let value = usize::from_str_radix(hex, 16).ok()?;
    if value == 0 {
        return None;
    }
    Some(HWND(value as *mut c_void))
}

/// Normalizes a full executable path or bare process name to a lowercase image
/// filename (e.g. `C:\Windows\System32\cmd.exe` -> `cmd.exe`).
pub fn normalize_process_image_name(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let basename = trimmed.rsplit(['\\', '/']).next().unwrap_or(trimmed);
    basename.to_ascii_lowercase()
}

/// Returns `true` when `process_name` refers to a terminal-class program that
/// expects `Ctrl+Shift+V` rather than `Ctrl+V`.
pub fn is_terminal_process(process_name: &str) -> bool {
    let normalized = normalize_process_image_name(process_name);
    if normalized.is_empty() {
        return false;
    }
    let with_exe = if normalized.ends_with(".exe") {
        normalized
    } else {
        format!("{normalized}.exe")
    };
    TERMINAL_PROCESSES.contains(&with_exe.as_str())
}

/// Returns `true` when the target application is known to read clipboard
/// contents slowly after `Ctrl+V`.
pub fn is_slow_paste_process(process_name: &str) -> bool {
    let normalized = normalize_process_image_name(process_name);
    if normalized.is_empty() {
        return false;
    }
    let with_exe = if normalized.ends_with(".exe") {
        normalized
    } else {
        format!("{normalized}.exe")
    };
    SLOW_PASTE_PROCESSES.contains(&with_exe.as_str())
}

/// Returns `true` when a Win32 window class belongs to the desktop or taskbar
/// shell and cannot accept text input.
pub fn is_non_editable_window_class(class_name: &str) -> bool {
    NON_EDITABLE_WINDOW_CLASSES
        .iter()
        .any(|candidate| candidate.eq_ignore_ascii_case(class_name))
}

/// Returns `true` when a Win32 window class is a well-known text control.
pub fn is_known_editable_window_class(class_name: &str) -> bool {
    KNOWN_EDITABLE_WINDOW_CLASSES
        .iter()
        .any(|candidate| candidate.eq_ignore_ascii_case(class_name))
}

/// Pure UIPI check: a non-elevated process cannot inject input into an elevated
/// target window.
pub fn is_blocked_by_uipi(target_elevated: bool, self_elevated: bool) -> bool {
    target_elevated && !self_elevated
}

/// Returns whether the current process is running elevated (Administrator).
/// Cached once for the lifetime of the process.
pub fn is_current_process_elevated() -> bool {
    static ELEVATED: OnceLock<bool> = OnceLock::new();
    *ELEVATED.get_or_init(|| unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let _token_guard = OwnedHandle(token);
        query_token_elevated(token).unwrap_or(false)
    })
}

/// Queries whether the process identified by `pid` is elevated.
///
/// When the current process is not elevated and `OpenProcess` or
/// `OpenProcessToken` fails with `ERROR_ACCESS_DENIED`, the target process is
/// running at a higher integrity level (or protected), so this returns `true`.
pub fn is_process_elevated(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    let self_pid = unsafe { GetCurrentProcessId() };
    if pid == self_pid {
        return is_current_process_elevated();
    }
    let self_elevated = is_current_process_elevated();
    let access_denied_hr = ERROR_ACCESS_DENIED.to_hresult();

    let process = match unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) } {
        Ok(handle) => OwnedHandle(handle),
        Err(err) => {
            return !self_elevated && err.code() == access_denied_hr;
        }
    };

    let mut token = HANDLE::default();
    if let Err(err) = unsafe { OpenProcessToken(process.0, TOKEN_QUERY, &mut token) } {
        return !self_elevated && err.code() == access_denied_hr;
    }
    let _token_guard = OwnedHandle(token);
    query_token_elevated(token).unwrap_or(false)
}

fn query_token_elevated(token: HANDLE) -> Option<bool> {
    let mut elevation = TOKEN_ELEVATION::default();
    let mut returned = 0u32;
    unsafe {
        GetTokenInformation(
            token,
            TokenElevation,
            Some((&mut elevation as *mut TOKEN_ELEVATION).cast::<c_void>()),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut returned,
        )
        .ok()?;
    }
    Some(elevation.TokenIsElevated != 0)
}

/// Queries the process executable image filename (e.g. `notepad.exe`) for `pid`.
pub fn query_process_image_name(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let _guard = OwnedHandle(process);

    let mut buf = vec![0u16; 1024];
    let mut len = buf.len() as u32;
    unsafe {
        QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .ok()?;
    }
    let full = String::from_utf16_lossy(&buf[..len as usize]);
    let basename = Path::new(&full)
        .file_name()
        .and_then(|name| name.to_str())
        .map(str::to_string)?;
    (!basename.is_empty()).then_some(basename)
}

/// Reads the title text of `hwnd`.
pub fn query_window_title(hwnd: HWND) -> Option<String> {
    if hwnd.is_invalid() {
        return None;
    }
    let mut buf = [0u16; 512];
    let len = unsafe { GetWindowTextW(hwnd, &mut buf) };
    if len <= 0 {
        return None;
    }
    let title = String::from_utf16_lossy(&buf[..len as usize]);
    let trimmed = title.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

/// Reads the Win32 class name of `hwnd`.
pub fn query_window_class_name(hwnd: HWND) -> Option<String> {
    if hwnd.is_invalid() {
        return None;
    }
    let mut buf = [0u16; 256];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    if len <= 0 {
        return None;
    }
    Some(String::from_utf16_lossy(&buf[..len as usize]))
}

/// For UWP windows hosted inside `ApplicationFrameHost.exe`, resolves the real
/// child `CoreWindow` PID so process matching (e.g. Windows Terminal / Notepad)
/// sees the actual app executable.
fn resolve_uwp_child_pid(root: HWND, host_pid: u32) -> Option<u32> {
    struct SearchState {
        host_pid: u32,
        found_pid: Option<u32>,
    }

    unsafe extern "system" fn enum_proc(child: HWND, lparam: LPARAM) -> BOOL {
        let state = &mut *(lparam.0 as *mut SearchState);
        let mut child_pid = 0u32;
        GetWindowThreadProcessId(child, Some(&mut child_pid));
        if child_pid != 0 && child_pid != state.host_pid {
            state.found_pid = Some(child_pid);
            return BOOL(0);
        }
        BOOL(1)
    }

    let mut state = SearchState {
        host_pid,
        found_pid: None,
    };
    unsafe {
        let _ = EnumChildWindows(
            Some(root),
            Some(enum_proc),
            LPARAM(&mut state as *mut SearchState as isize),
        );
    }
    state.found_pid
}

/// Returns the root top-level window handle for `hwnd`.
pub fn root_window(hwnd: HWND) -> HWND {
    if hwnd.is_invalid() {
        return hwnd;
    }
    let root = unsafe { GetAncestor(hwnd, GA_ROOT) };
    if root.is_invalid() {
        hwnd
    } else {
        root
    }
}

/// Returns the formatted hex handle of the current foreground top-level window.
pub fn current_foreground_root_handle() -> Option<String> {
    let fg = unsafe { GetForegroundWindow() };
    if fg.is_invalid() {
        return None;
    }
    format_hwnd(root_window(fg))
}

/// Returns whether the window identified by `handle` still exists.
pub fn is_window_valid(handle: &str) -> bool {
    let Some(hwnd) = parse_hwnd(handle) else {
        return false;
    };
    unsafe { IsWindow(Some(hwnd)).as_bool() }
}

/// Returns whether the window identified by `handle` belongs to an elevated
/// process.
pub fn is_window_elevated(handle: &str) -> bool {
    let Some(hwnd) = parse_hwnd(handle) else {
        return false;
    };
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    if pid == 0 {
        return false;
    }
    if let Some(image) = query_process_image_name(pid) {
        if image.eq_ignore_ascii_case("ApplicationFrameHost.exe") {
            if let Some(child_pid) = resolve_uwp_child_pid(hwnd, pid) {
                return is_process_elevated(child_pid);
            }
        }
    }
    is_process_elevated(pid)
}

/// Attempts to return foreground focus to `handle` (used only when focus
/// briefly drifted to one of our own non-interactive overlay windows).
pub fn restore_foreground_window(handle: &str) -> bool {
    let Some(hwnd) = parse_hwnd(handle) else {
        return false;
    };
    unsafe { SetForegroundWindow(hwnd).as_bool() }
}

/// Captures metadata about the current foreground window and focused control.
///
/// Runs fast Win32 queries only (no UI Automation / COM), so it is safe to call
/// immediately when a dictation session starts without delaying audio capture.
pub fn capture_foreground_target() -> TargetSnapshot {
    let fg = unsafe { GetForegroundWindow() };
    if fg.is_invalid() {
        return TargetSnapshot::default();
    }
    let root = root_window(fg);
    let mut pid = 0u32;
    let tid = unsafe { GetWindowThreadProcessId(root, Some(&mut pid)) };

    let mut effective_pid = pid;
    let mut app_name = query_process_image_name(pid);
    if app_name
        .as_deref()
        .is_some_and(|name| name.eq_ignore_ascii_case("ApplicationFrameHost.exe"))
    {
        if let Some(child_pid) = resolve_uwp_child_pid(root, pid) {
            if let Some(child_name) = query_process_image_name(child_pid) {
                effective_pid = child_pid;
                app_name = Some(child_name);
            }
        }
    }

    let window_title = query_window_title(root);
    let root_class = query_window_class_name(root);

    let mut gui_info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    let has_gui_info = tid != 0 && unsafe { GetGUIThreadInfo(tid, &mut gui_info).is_ok() };

    let focus_hwnd = if has_gui_info && !gui_info.hwndFocus.is_invalid() {
        gui_info.hwndFocus
    } else {
        fg
    };
    let focus_class = query_window_class_name(focus_hwnd);
    let has_caret = has_gui_info && !gui_info.hwndCaret.is_invalid();

    let editability =
        classify_initial_editability(root_class.as_deref(), focus_class.as_deref(), has_caret);
    let is_terminal = app_name.as_deref().is_some_and(is_terminal_process);
    let is_elevated = is_process_elevated(effective_pid);

    TargetSnapshot {
        handle: format_hwnd(root),
        app_name,
        window_title,
        focus_handle: format_hwnd(focus_hwnd),
        editability,
        is_terminal,
        is_elevated,
    }
}

/// Pure helper that converts Win32 class names and caret presence into a fast
/// initial editability verdict.
pub fn classify_initial_editability(
    root_class: Option<&str>,
    focus_class: Option<&str>,
    has_caret: bool,
) -> TargetEditability {
    if root_class.is_some_and(is_non_editable_window_class)
        || focus_class.is_some_and(is_non_editable_window_class)
    {
        return TargetEditability::NotEditable;
    }
    if has_caret || focus_class.is_some_and(is_known_editable_window_class) {
        return TargetEditability::Editable;
    }
    TargetEditability::Unknown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_process_list_matches_case_insensitively_and_rejects_editors() {
        for name in [
            "WindowsTerminal.exe",
            "windowsterminal.exe",
            "C:\\Program Files\\WindowsApps\\WindowsTerminal.exe",
            "cmd.exe",
            "CMD.EXE",
            "powershell.exe",
            "pwsh.exe",
            "mintty.exe",
            "alacritty.exe",
            "wezterm-gui.exe",
            "kitty.exe",
            "Hyper.exe",
            "Tabby.exe",
            "conhost.exe",
            "wt",
            "powershell",
        ] {
            assert!(
                is_terminal_process(name),
                "expected {name} to be recognized as terminal-class"
            );
        }

        for non_terminal in [
            "",
            "notepad.exe",
            "WINWORD.EXE",
            "chrome.exe",
            "Code.exe",
            "WeChat.exe",
            "explorer.exe",
            "mycmdhelper.exe",
        ] {
            assert!(
                !is_terminal_process(non_terminal),
                "expected {non_terminal} NOT to be recognized as terminal-class"
            );
        }
    }

    #[test]
    fn hwnd_round_trips_through_hex_format() {
        let hwnd = HWND(0x0000_0000_0012_34AB as *mut c_void);
        let formatted = format_hwnd(hwnd).expect("non-null handle");
        assert_eq!(formatted, "0x00000000001234ab");
        assert_eq!(parse_hwnd(&formatted), Some(hwnd));
        assert_eq!(format_hwnd(HWND(std::ptr::null_mut())), None);
        assert_eq!(parse_hwnd("0x0"), None);
        assert_eq!(parse_hwnd("not-hex"), None);
    }

    #[test]
    fn initial_editability_classifies_shell_and_classic_controls() {
        assert_eq!(
            classify_initial_editability(Some("Progman"), Some("SysListView32"), false),
            TargetEditability::NotEditable
        );
        assert_eq!(
            classify_initial_editability(Some("Shell_TrayWnd"), None, false),
            TargetEditability::NotEditable
        );
        assert_eq!(
            classify_initial_editability(Some("Notepad"), Some("Edit"), false),
            TargetEditability::Editable
        );
        assert_eq!(
            classify_initial_editability(
                Some("Chrome_WidgetWin_1"),
                Some("Chrome_RenderWidgetHostHWND"),
                true
            ),
            TargetEditability::Editable
        );
        assert_eq!(
            classify_initial_editability(
                Some("Chrome_WidgetWin_1"),
                Some("Chrome_RenderWidgetHostHWND"),
                false
            ),
            TargetEditability::Unknown
        );
    }

    #[test]
    fn uipi_blocks_only_when_target_elevated_and_self_is_not() {
        assert!(is_blocked_by_uipi(true, false));
        assert!(!is_blocked_by_uipi(true, true));
        assert!(!is_blocked_by_uipi(false, false));
        assert!(!is_blocked_by_uipi(false, true));
    }
}
