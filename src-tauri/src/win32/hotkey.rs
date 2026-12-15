//! Windows low-level global keyboard & mouse hook (`WH_KEYBOARD_LL` /
//! `WH_MOUSE_LL`) and tap-to-toggle hotkey state machine.
//!
//! Architecture constraints (see `architecture.md` §6 and `AGENTS.md` §3):
//! - The OS hook callbacks run on a dedicated Win32 message-loop thread and
//!   perform ZERO heap allocations, ZERO lock acquisition, and ZERO I/O. They
//!   fast-path skip `WM_MOUSEMOVE` and injected events, push a `Copy` event
//!   onto a bounded `crossbeam_channel` with `try_send`, and always delegate
//!   to `CallNextHookEx` (never swallowing user keystrokes).
//! - All binding matching, warm-up scheduling, menu-mask injection, capture
//!   reporting, and secondary observer fan-out run on a separate worker thread.
//! - Secondary consumers (future R42 typing-activity hint and R43 post-paste
//!   manual-edit detection) plug in via [`InputObserver`] without changing the
//!   hook callbacks or hotkey state machine.
//! - A supervisor thread restarts the hook thread when it ends for any reason
//!   (requirement N2), up to [`MAX_HOOK_RESTARTS`] immediate restarts per
//!   cycle before retrying with increasing backoff ([`HOOK_RETRY_BACKOFF_SECS`]),
//!   and the worker thread watches for silent hooks that the system stopped
//!   calling (see [`HookLivenessWatchdog`]).

use std::collections::BTreeSet;
use std::mem::size_of;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, TryRecvError};
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::dictation;
use crate::state::AppState;
use crate::types::{
    DictationPhase, DictationSource, HotkeyCapturedPayload, HotkeyConfig, Mode,
    EVENT_HOTKEY_CAPTURED,
};
use crate::windows::WINDOW_SETTINGS;

#[cfg(windows)]
use windows::Win32::Foundation::{HINSTANCE, LPARAM, LRESULT, WPARAM};
#[cfg(windows)]
use windows::Win32::System::Threading::GetCurrentThreadId;
#[cfg(windows)]
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
    KEYEVENTF_KEYUP, VIRTUAL_KEY,
};
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, PostThreadMessageW, SetWindowsHookExW,
    TranslateMessage, UnhookWindowsHookEx, HHOOK, KBDLLHOOKSTRUCT, LLKHF_EXTENDED, LLKHF_INJECTED,
    LLKHF_LOWER_IL_INJECTED, LLMHF_INJECTED, LLMHF_LOWER_IL_INJECTED, MSG, MSLLHOOKSTRUCT,
    WH_KEYBOARD_LL, WH_MOUSE_LL, WM_APP, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_MBUTTONDOWN,
    WM_MBUTTONUP, WM_MOUSEMOVE, WM_QUIT, WM_RBUTTONDOWN, WM_SYSKEYDOWN, WM_SYSKEYUP,
    WM_XBUTTONDOWN, WM_XBUTTONUP, XBUTTON1, XBUTTON2,
};

/// Unassigned virtual key code (`0xE8`) used as the Windows menu-mask key.
/// Injecting a press/release of an unassigned VK while Alt is held causes
/// `DefWindowProc` to cancel menu-bar activation (`SC_KEYMENU`) on Alt release
/// without affecting `Alt+Tab`, `Alt+F4`, or application shortcuts.
pub const VK_MENU_MASK: u16 = 0xE8;

/// Tag written to `KEYBDINPUT::dwExtraInfo` for synthetic menu-mask events so
/// our hook recognizes and ignores them even independently of `LLKHF_INJECTED`.
pub const MENU_MASK_EXTRA_INFO: usize = 0x5644_4D4B; // "VDMK"

/// Fixed capacity of the lock-free channel from the LL hook thread to the
/// hotkey worker thread.
const RAW_EVENT_CHANNEL_CAPACITY: usize = 256;

/// Idle interval after which held keys are reconciled against
/// `GetAsyncKeyState` (recovers from key-up loss across UAC / lock screen).
#[cfg(windows)]
const STUCK_KEY_RECONCILE_INTERVAL: Duration = Duration::from_millis(250);

/// Custom thread message asking the hook thread to reinstall both hooks.
#[cfg(windows)]
const WM_APP_REINSTALL_HOOKS: u32 = WM_APP + 1;

/* -------------------------------------------------------------------------- */
/* Win32 virtual key constants (platform-neutral numbers for pure unit tests) */
/* -------------------------------------------------------------------------- */

pub mod vk {
    pub const BACK: u16 = 0x08;
    pub const TAB: u16 = 0x09;
    pub const RETURN: u16 = 0x0D;
    pub const SHIFT: u16 = 0x10;
    pub const CONTROL: u16 = 0x11;
    pub const MENU: u16 = 0x12;
    pub const PAUSE: u16 = 0x13;
    pub const CAPITAL: u16 = 0x14;
    pub const ESCAPE: u16 = 0x1B;
    pub const SPACE: u16 = 0x20;
    pub const PRIOR: u16 = 0x21;
    pub const NEXT: u16 = 0x22;
    pub const END: u16 = 0x23;
    pub const HOME: u16 = 0x24;
    pub const LEFT: u16 = 0x25;
    pub const UP: u16 = 0x26;
    pub const RIGHT: u16 = 0x27;
    pub const DOWN: u16 = 0x28;
    pub const SNAPSHOT: u16 = 0x2C;
    pub const INSERT: u16 = 0x2D;
    pub const DELETE: u16 = 0x2E;
    pub const DIGIT_0: u16 = 0x30;
    pub const DIGIT_9: u16 = 0x39;
    pub const KEY_A: u16 = 0x41;
    pub const KEY_K: u16 = 0x4B;
    pub const KEY_Z: u16 = 0x5A;
    pub const LWIN: u16 = 0x5B;
    pub const RWIN: u16 = 0x5C;
    pub const APPS: u16 = 0x5D;
    pub const NUMPAD0: u16 = 0x60;
    pub const NUMPAD9: u16 = 0x69;
    pub const MULTIPLY: u16 = 0x6A;
    pub const ADD: u16 = 0x6B;
    pub const SUBTRACT: u16 = 0x6D;
    pub const DECIMAL: u16 = 0x6E;
    pub const DIVIDE: u16 = 0x6F;
    pub const F1: u16 = 0x70;
    pub const F24: u16 = 0x87;
    pub const SCROLL: u16 = 0x91;
    pub const LSHIFT: u16 = 0xA0;
    pub const RSHIFT: u16 = 0xA1;
    pub const LCONTROL: u16 = 0xA2;
    pub const RCONTROL: u16 = 0xA3;
    pub const LMENU: u16 = 0xA4;
    pub const RMENU: u16 = 0xA5;
    pub const OEM_1: u16 = 0xBA;
    pub const OEM_PLUS: u16 = 0xBB;
    pub const OEM_COMMA: u16 = 0xBC;
    pub const OEM_MINUS: u16 = 0xBD;
    pub const OEM_PERIOD: u16 = 0xBE;
    pub const OEM_2: u16 = 0xBF;
    pub const OEM_3: u16 = 0xC0;
    pub const OEM_4: u16 = 0xDB;
    pub const OEM_5: u16 = 0xDC;
    pub const OEM_6: u16 = 0xDD;
    pub const OEM_7: u16 = 0xDE;
    pub const MBUTTON: u16 = 0x04;
    pub const XBUTTON1_VK: u16 = 0x05;
    pub const XBUTTON2_VK: u16 = 0x06;
}

/* -------------------------------------------------------------------------- */
/* Event & Observer types (seam for future R42 and R43)                       */
/* -------------------------------------------------------------------------- */

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
    Side1,
    Side2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RawInputKind {
    KeyDown { vk: u16, scan: u16, extended: bool },
    KeyUp { vk: u16, scan: u16, extended: bool },
    MouseDown(MouseButton),
    MouseUp(MouseButton),
}

/// Fixed-size, `Copy` event emitted by the Win32 low-level hook callbacks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RawInputEvent {
    pub kind: RawInputKind,
    pub injected: bool,
    pub timestamp_ms: u32,
    pub extra_info: usize,
}

/// High-level physical input observation delivered off the hook thread to
/// secondary observers (R42 typing-activity hint, R43 post-paste manual edits).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObservedInput {
    KeyDown {
        vk: u16,
        is_repeat: bool,
        ctrl: bool,
        alt: bool,
        shift: bool,
        win: bool,
        /// `true` for keys that enter or edit text (letters, digits, OEM
        /// punctuation, numpad keys, Space, Enter, Backspace, Delete).
        is_typing_key: bool,
        timestamp_ms: u32,
    },
    KeyUp {
        vk: u16,
        timestamp_ms: u32,
    },
    MouseClick {
        button: MouseButton,
        timestamp_ms: u32,
    },
}

/// Extension trait for observers that need global keyboard/mouse activity
/// without installing additional OS hooks.
///
/// Later stages register implementations via [`HotkeyManager::add_observer`]
/// (or [`AppState::add_input_observer`]):
/// - R42 (typing hint): watch `ObservedInput::KeyDown` with `is_typing_key` and
///   no Ctrl/Alt/Win modifiers held.
/// - R43 (automatic hot words): watch post-paste `ObservedInput::KeyDown`
///   (Backspace, Delete, typing keys, Ctrl+Z) and `ObservedInput::MouseClick`.
///
/// Callbacks execute on the hotkey worker thread (never inside the Win32 low-
/// level hook callback) and should remain non-blocking.
pub trait InputObserver: Send + Sync {
    fn on_input(&self, event: ObservedInput);
}

/* -------------------------------------------------------------------------- */
/* Canonical key representation & binding compilation                         */
/* -------------------------------------------------------------------------- */

/// Physical key or bindable mouse button tracked while held.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PhysicalKey {
    rank: u8,
    name: &'static str,
}

impl PhysicalKey {
    fn new(name: &'static str) -> Self {
        Self {
            rank: canonical_rank(name),
            name,
        }
    }

    pub fn as_str(&self) -> &'static str {
        self.name
    }

    pub fn is_modifier(&self) -> bool {
        matches!(
            self.name,
            "LeftCtrl"
                | "RightCtrl"
                | "LeftAlt"
                | "RightAlt"
                | "LeftShift"
                | "RightShift"
                | "LeftWin"
                | "RightWin"
        )
    }

    fn is_alt(&self) -> bool {
        matches!(self.name, "LeftAlt" | "RightAlt")
    }

    fn is_ctrl(&self) -> bool {
        matches!(self.name, "LeftCtrl" | "RightCtrl")
    }

    fn is_shift(&self) -> bool {
        matches!(self.name, "LeftShift" | "RightShift")
    }

    fn is_win(&self) -> bool {
        matches!(self.name, "LeftWin" | "RightWin")
    }

    pub fn is_mouse(&self) -> bool {
        matches!(self.name, "MouseMiddle" | "MouseSide1" | "MouseSide2")
    }
}

/// One key element inside a compiled hotkey binding.
#[derive(Debug, Clone, PartialEq, Eq)]
enum BindingKey {
    AnyCtrl,
    AnyAlt,
    AnyShift,
    AnyWin,
    Exact(String),
}

impl BindingKey {
    fn parse(canonical: &str) -> Self {
        match canonical {
            "Ctrl" => Self::AnyCtrl,
            "Alt" => Self::AnyAlt,
            "Shift" => Self::AnyShift,
            "Win" => Self::AnyWin,
            other => Self::Exact(other.to_string()),
        }
    }

    fn matches(&self, key: &PhysicalKey) -> bool {
        match self {
            Self::AnyCtrl => key.is_ctrl(),
            Self::AnyAlt => key.is_alt(),
            Self::AnyShift => key.is_shift(),
            Self::AnyWin => key.is_win(),
            Self::Exact(name) => key.name == name.as_str(),
        }
    }

    fn is_modifier(&self) -> bool {
        match self {
            Self::AnyCtrl | Self::AnyAlt | Self::AnyShift | Self::AnyWin => true,
            Self::Exact(name) => matches!(
                name.as_str(),
                "LeftCtrl"
                    | "RightCtrl"
                    | "LeftAlt"
                    | "RightAlt"
                    | "LeftShift"
                    | "RightShift"
                    | "LeftWin"
                    | "RightWin"
            ),
        }
    }

    fn is_alt(&self) -> bool {
        matches!(self, Self::AnyAlt)
            || matches!(self, Self::Exact(n) if n == "LeftAlt" || n == "RightAlt")
    }

    fn is_mouse(&self) -> bool {
        matches!(
            self,
            Self::Exact(n) if n == "MouseMiddle" || n == "MouseSide1" || n == "MouseSide2"
        )
    }
}

#[derive(Debug, Clone)]
struct CompiledBinding {
    mode: Mode,
    keys: Vec<BindingKey>,
    all_modifiers: bool,
    involves_alt: bool,
    has_mouse: bool,
}

impl CompiledBinding {
    fn from_raw(mode: Mode, raw: &[String]) -> Option<Self> {
        if raw.is_empty() {
            return None;
        }
        let keys: Vec<BindingKey> = raw.iter().map(|k| BindingKey::parse(k)).collect();
        let all_modifiers = keys.iter().all(BindingKey::is_modifier);
        let involves_alt = keys.iter().any(BindingKey::is_alt);
        let has_mouse = keys.iter().any(BindingKey::is_mouse);
        Some(Self {
            mode,
            keys,
            all_modifiers,
            involves_alt,
            has_mouse,
        })
    }

    /// True if `held` has the exact same cardinality and each key in `held`
    /// pairs one-to-one with a key in `self.keys`.
    fn matches_exact(&self, held: &BTreeSet<PhysicalKey>) -> bool {
        if held.len() != self.keys.len() {
            return false;
        }
        let items: Vec<&PhysicalKey> = held.iter().collect();
        bipartite_subset_match(&items, &self.keys)
    }

    /// True if `held` is a non-empty subset that can still be extended to
    /// match `self.keys` (order-independent prefix).
    fn matches_prefix(&self, held: &BTreeSet<PhysicalKey>) -> bool {
        if held.is_empty() || held.len() > self.keys.len() {
            return false;
        }
        let items: Vec<&PhysicalKey> = held.iter().collect();
        bipartite_subset_match(&items, &self.keys)
    }
}

/// Small backtracking bipartite matcher (bindings have at most 3 keys).
fn bipartite_subset_match(held: &[&PhysicalKey], pattern: &[BindingKey]) -> bool {
    fn dfs(idx: usize, held: &[&PhysicalKey], pattern: &[BindingKey], used: &mut [bool]) -> bool {
        if idx == held.len() {
            return true;
        }
        for (j, pat) in pattern.iter().enumerate() {
            if !used[j] && pat.matches(held[idx]) {
                used[j] = true;
                if dfs(idx + 1, held, pattern, used) {
                    return true;
                }
                used[j] = false;
            }
        }
        false
    }

    let mut used = vec![false; pattern.len()];
    dfs(0, held, pattern, &mut used)
}

fn canonical_rank(name: &str) -> u8 {
    match name {
        "Ctrl" | "LeftCtrl" | "RightCtrl" => 0,
        "Alt" | "LeftAlt" | "RightAlt" => 1,
        "Shift" | "LeftShift" | "RightShift" => 2,
        "Win" | "LeftWin" | "RightWin" => 3,
        "MouseMiddle" | "MouseSide1" | "MouseSide2" => 4,
        _ => 5,
    }
}

/// Converts a Win32 virtual key (plus scan code and extended flag) into the
/// canonical key identifier shared with `settings.rs` and the frontend.
pub fn vk_to_canonical_key(vk_code: u16, scan_code: u16, extended: bool) -> Option<&'static str> {
    match vk_code {
        vk::LCONTROL => Some("LeftCtrl"),
        vk::RCONTROL => Some("RightCtrl"),
        vk::CONTROL => Some(if extended { "RightCtrl" } else { "LeftCtrl" }),
        vk::LMENU => Some("LeftAlt"),
        vk::RMENU => Some("RightAlt"),
        vk::MENU => Some(if extended { "RightAlt" } else { "LeftAlt" }),
        vk::LSHIFT => Some("LeftShift"),
        vk::RSHIFT => Some("RightShift"),
        vk::SHIFT => Some(if scan_code == 0x36 {
            "RightShift"
        } else {
            "LeftShift"
        }),
        vk::LWIN => Some("LeftWin"),
        vk::RWIN => Some("RightWin"),
        vk::ESCAPE => Some("Escape"),
        vk::SPACE => Some("Space"),
        vk::TAB => Some("Tab"),
        vk::CAPITAL => Some("CapsLock"),
        vk::RETURN => Some("Enter"),
        vk::BACK => Some("Backspace"),
        vk::DELETE => Some("Delete"),
        vk::INSERT => Some("Insert"),
        vk::HOME => Some("Home"),
        vk::END => Some("End"),
        vk::PRIOR => Some("PageUp"),
        vk::NEXT => Some("PageDown"),
        vk::UP => Some("ArrowUp"),
        vk::DOWN => Some("ArrowDown"),
        vk::LEFT => Some("ArrowLeft"),
        vk::RIGHT => Some("ArrowRight"),
        vk::SNAPSHOT => Some("PrintScreen"),
        vk::SCROLL => Some("ScrollLock"),
        vk::PAUSE => Some("Pause"),
        vk::APPS => Some("ContextMenu"),
        vk::OEM_3 => Some("Backquote"),
        vk::OEM_MINUS => Some("Minus"),
        vk::OEM_PLUS => Some("Equal"),
        vk::OEM_4 => Some("BracketLeft"),
        vk::OEM_6 => Some("BracketRight"),
        vk::OEM_5 => Some("Backslash"),
        vk::OEM_1 => Some("Semicolon"),
        vk::OEM_7 => Some("Quote"),
        vk::OEM_COMMA => Some("Comma"),
        vk::OEM_PERIOD => Some("Period"),
        vk::OEM_2 => Some("Slash"),
        vk::ADD => Some("NumpadAdd"),
        vk::SUBTRACT => Some("NumpadSubtract"),
        vk::MULTIPLY => Some("NumpadMultiply"),
        vk::DIVIDE => Some("NumpadDivide"),
        vk::DECIMAL => Some("NumpadDecimal"),
        0x30 => Some("Digit0"),
        0x31 => Some("Digit1"),
        0x32 => Some("Digit2"),
        0x33 => Some("Digit3"),
        0x34 => Some("Digit4"),
        0x35 => Some("Digit5"),
        0x36 => Some("Digit6"),
        0x37 => Some("Digit7"),
        0x38 => Some("Digit8"),
        0x39 => Some("Digit9"),
        0x41 => Some("KeyA"),
        0x42 => Some("KeyB"),
        0x43 => Some("KeyC"),
        0x44 => Some("KeyD"),
        0x45 => Some("KeyE"),
        0x46 => Some("KeyF"),
        0x47 => Some("KeyG"),
        0x48 => Some("KeyH"),
        0x49 => Some("KeyI"),
        0x4A => Some("KeyJ"),
        0x4B => Some("KeyK"),
        0x4C => Some("KeyL"),
        0x4D => Some("KeyM"),
        0x4E => Some("KeyN"),
        0x4F => Some("KeyO"),
        0x50 => Some("KeyP"),
        0x51 => Some("KeyQ"),
        0x52 => Some("KeyR"),
        0x53 => Some("KeyS"),
        0x54 => Some("KeyT"),
        0x55 => Some("KeyU"),
        0x56 => Some("KeyV"),
        0x57 => Some("KeyW"),
        0x58 => Some("KeyX"),
        0x59 => Some("KeyY"),
        0x5A => Some("KeyZ"),
        0x60 => Some("Numpad0"),
        0x61 => Some("Numpad1"),
        0x62 => Some("Numpad2"),
        0x63 => Some("Numpad3"),
        0x64 => Some("Numpad4"),
        0x65 => Some("Numpad5"),
        0x66 => Some("Numpad6"),
        0x67 => Some("Numpad7"),
        0x68 => Some("Numpad8"),
        0x69 => Some("Numpad9"),
        0x70 => Some("F1"),
        0x71 => Some("F2"),
        0x72 => Some("F3"),
        0x73 => Some("F4"),
        0x74 => Some("F5"),
        0x75 => Some("F6"),
        0x76 => Some("F7"),
        0x77 => Some("F8"),
        0x78 => Some("F9"),
        0x79 => Some("F10"),
        0x7A => Some("F11"),
        0x7B => Some("F12"),
        0x7C => Some("F13"),
        0x7D => Some("F14"),
        0x7E => Some("F15"),
        0x7F => Some("F16"),
        0x80 => Some("F17"),
        0x81 => Some("F18"),
        0x82 => Some("F19"),
        0x83 => Some("F20"),
        0x84 => Some("F21"),
        0x85 => Some("F22"),
        0x86 => Some("F23"),
        0x87 => Some("F24"),
        _ => None,
    }
}

/// Maps a canonical physical key back to a Win32 VK for stuck-key reconciliation.
#[cfg(windows)]
fn canonical_key_to_vk(name: &str) -> Option<u16> {
    match name {
        "LeftCtrl" => Some(vk::LCONTROL),
        "RightCtrl" => Some(vk::RCONTROL),
        "LeftAlt" => Some(vk::LMENU),
        "RightAlt" => Some(vk::RMENU),
        "LeftShift" => Some(vk::LSHIFT),
        "RightShift" => Some(vk::RSHIFT),
        "LeftWin" => Some(vk::LWIN),
        "RightWin" => Some(vk::RWIN),
        "MouseMiddle" => Some(vk::MBUTTON),
        "MouseSide1" => Some(vk::XBUTTON1_VK),
        "MouseSide2" => Some(vk::XBUTTON2_VK),
        "Escape" => Some(vk::ESCAPE),
        "Space" => Some(vk::SPACE),
        "Tab" => Some(vk::TAB),
        "CapsLock" => Some(vk::CAPITAL),
        "Enter" => Some(vk::RETURN),
        "Backspace" => Some(vk::BACK),
        "Delete" => Some(vk::DELETE),
        "Insert" => Some(vk::INSERT),
        "Home" => Some(vk::HOME),
        "End" => Some(vk::END),
        "PageUp" => Some(vk::PRIOR),
        "PageDown" => Some(vk::NEXT),
        "ArrowUp" => Some(vk::UP),
        "ArrowDown" => Some(vk::DOWN),
        "ArrowLeft" => Some(vk::LEFT),
        "ArrowRight" => Some(vk::RIGHT),
        "PrintScreen" => Some(vk::SNAPSHOT),
        "ScrollLock" => Some(vk::SCROLL),
        "Pause" => Some(vk::PAUSE),
        "ContextMenu" => Some(vk::APPS),
        "Backquote" => Some(vk::OEM_3),
        "Minus" => Some(vk::OEM_MINUS),
        "Equal" => Some(vk::OEM_PLUS),
        "BracketLeft" => Some(vk::OEM_4),
        "BracketRight" => Some(vk::OEM_6),
        "Backslash" => Some(vk::OEM_5),
        "Semicolon" => Some(vk::OEM_1),
        "Quote" => Some(vk::OEM_7),
        "Comma" => Some(vk::OEM_COMMA),
        "Period" => Some(vk::OEM_PERIOD),
        "Slash" => Some(vk::OEM_2),
        "NumpadAdd" => Some(vk::ADD),
        "NumpadSubtract" => Some(vk::SUBTRACT),
        "NumpadMultiply" => Some(vk::MULTIPLY),
        "NumpadDivide" => Some(vk::DIVIDE),
        "NumpadDecimal" => Some(vk::DECIMAL),
        other => {
            if let Some(ch) = other.strip_prefix("Key").and_then(|s| s.as_bytes().first()) {
                if other.len() == 4 && ch.is_ascii_uppercase() {
                    return Some(u16::from(*ch));
                }
            }
            if let Some(ch) = other
                .strip_prefix("Digit")
                .and_then(|s| s.as_bytes().first())
            {
                if other.len() == 6 && ch.is_ascii_digit() {
                    return Some(u16::from(*ch));
                }
            }
            if let Some(ch) = other
                .strip_prefix("Numpad")
                .and_then(|s| s.as_bytes().first())
            {
                if other.len() == 7 && ch.is_ascii_digit() {
                    return Some(vk::NUMPAD0 + u16::from(*ch - b'0'));
                }
            }
            if let Some(rest) = other.strip_prefix('F') {
                if let Ok(n) = rest.parse::<u16>() {
                    if (1..=24).contains(&n) {
                        return Some(vk::F1 + (n - 1));
                    }
                }
            }
            None
        }
    }
}

pub fn mouse_button_to_canonical_key(button: MouseButton) -> Option<&'static str> {
    match button {
        MouseButton::Middle => Some("MouseMiddle"),
        MouseButton::Side1 => Some("MouseSide1"),
        MouseButton::Side2 => Some("MouseSide2"),
        MouseButton::Left | MouseButton::Right => None,
    }
}

/// Returns `true` when `vk_code` represents a text-entry or editing key
/// relevant for typing-activity and post-paste edit observers.
pub fn is_typing_vk(vk_code: u16) -> bool {
    matches!(
        vk_code,
        vk::DIGIT_0..=vk::DIGIT_9
            | vk::KEY_A..=vk::KEY_Z
            | vk::NUMPAD0..=vk::NUMPAD9
            | vk::SPACE
            | vk::RETURN
            | vk::BACK
            | vk::DELETE
            | vk::OEM_1..=vk::OEM_3
            | vk::OEM_4..=vk::OEM_7
            | vk::ADD
            | vk::SUBTRACT
            | vk::MULTIPLY
            | vk::DIVIDE
            | vk::DECIMAL
    )
}

/* -------------------------------------------------------------------------- */
/* Pure Hotkey State Machine (unit-tested without OS hooks)                   */
/* -------------------------------------------------------------------------- */

/// Runtime context read on every event by [`HotkeyEngine`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HookContext {
    /// True while settings hotkey capture mode is active.
    pub capturing: bool,
    /// True while the onboarding flow is active.
    pub onboarding: bool,
    /// True while a dictation session is in `Connecting | Recording | Reconnecting`.
    pub recording_active: bool,
    /// True while any dictation session slot is busy (including `Processing`).
    pub session_busy: bool,
}

/// Actions emitted by [`HotkeyEngine::handle_event`] for the worker to execute.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotkeyAction {
    /// Matching binding pressed down while idle: pre-warm local audio capture.
    Warmup(Mode),
    /// Previously started warm-up was cancelled by another key/click/capture.
    CancelWarmup,
    /// Inject a benign unassigned key while Alt is held so releasing a bound
    /// Alt key does not focus the foreground window's menu bar.
    InjectMenuMask,
    /// Toggle a dictation/translation session with explicit routing source.
    TriggerToggle { mode: Mode, source: DictationSource },
    /// `Escape` pressed during an active recording.
    CancelRecording,
    /// Key combination captured during hotkey capture mode (`hotkey:captured`).
    Captured(Vec<String>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ArmedMatch {
    mode: Mode,
    all_modifiers: bool,
    involves_alt: bool,
    has_mouse: bool,
}

#[derive(Debug, Clone)]
pub struct HotkeyEngine {
    bindings: Vec<CompiledBinding>,
    pressed: BTreeSet<PhysicalKey>,
    chord_peak: BTreeSet<PhysicalKey>,
    chord_contaminated: bool,
    altgr_chord: bool,
    armed: Option<ArmedMatch>,
    warmup_active: bool,
    menu_mask_sent: bool,
    /// Tracks whether the previous trigger in this chord was a mouse-combo so
    /// holding a modifier and clicking the bound mouse button again to stop
    /// works seamlessly ("hold modifier, click mouse to start, click again to stop").
    last_trigger_was_mouse_combo: bool,
    // Capture-mode tracking (isolated from normal chord matching)
    capture_pressed: BTreeSet<PhysicalKey>,
    capture_peak: BTreeSet<PhysicalKey>,
    capture_committed: bool,
}

impl HotkeyEngine {
    pub fn new(config: &HotkeyConfig) -> Self {
        let mut engine = Self {
            bindings: Vec::new(),
            pressed: BTreeSet::new(),
            chord_peak: BTreeSet::new(),
            chord_contaminated: false,
            altgr_chord: false,
            armed: None,
            warmup_active: false,
            menu_mask_sent: false,
            last_trigger_was_mouse_combo: false,
            capture_pressed: BTreeSet::new(),
            capture_peak: BTreeSet::new(),
            capture_committed: false,
        };
        engine.reload_bindings(config);
        engine
    }

    pub fn reload_bindings(&mut self, config: &HotkeyConfig) -> Vec<HotkeyAction> {
        let mut compiled = Vec::with_capacity(config.dictate.len() + config.translate.len());
        for raw in &config.dictate {
            if let Some(binding) = CompiledBinding::from_raw(Mode::Dictate, raw) {
                compiled.push(binding);
            }
        }
        for raw in &config.translate {
            if let Some(binding) = CompiledBinding::from_raw(Mode::Translate, raw) {
                compiled.push(binding);
            }
        }
        self.bindings = compiled;
        self.reset_state()
    }

    /// Resets transient chord and capture state (e.g., on settings reload,
    /// capture toggle, hook reinstall, or desktop switch).
    pub fn reset_state(&mut self) -> Vec<HotkeyAction> {
        let mut actions = Vec::new();
        if self.warmup_active {
            actions.push(HotkeyAction::CancelWarmup);
        }
        self.pressed.clear();
        self.chord_peak.clear();
        self.chord_contaminated = false;
        self.altgr_chord = false;
        self.armed = None;
        self.warmup_active = false;
        self.menu_mask_sent = false;
        self.last_trigger_was_mouse_combo = false;
        self.capture_pressed.clear();
        self.capture_peak.clear();
        self.capture_committed = false;
        actions
    }

    pub fn has_pressed_keys(&self) -> bool {
        !self.pressed.is_empty() || !self.capture_pressed.is_empty()
    }

    /// Drops keys from `pressed` that the OS reports are no longer physically
    /// down (guards against lost key-up events across UAC / lock screen).
    pub fn retain_still_pressed<F>(&mut self, mut is_down: F) -> Vec<HotkeyAction>
    where
        F: FnMut(&str) -> bool,
    {
        let before = self.pressed.len();
        self.pressed.retain(|k| is_down(k.as_str()));
        self.capture_pressed.retain(|k| is_down(k.as_str()));
        if self.pressed.len() != before && self.pressed.is_empty() {
            return self.reset_state();
        }
        Vec::new()
    }

    /// Processes one low-level input event and returns both hotkey actions and
    /// an optional [`ObservedInput`] for secondary observers (R42 / R43).
    pub fn handle_event(
        &mut self,
        event: RawInputEvent,
        ctx: HookContext,
    ) -> (Vec<HotkeyAction>, Option<ObservedInput>) {
        // Always ignore injected input and our own menu-mask key.
        if event.injected || event.extra_info == MENU_MASK_EXTRA_INFO {
            return (Vec::new(), None);
        }

        if ctx.capturing {
            // Leaving normal chord mode if a warmup was in flight.
            let mut actions = Vec::new();
            if self.warmup_active {
                actions.push(HotkeyAction::CancelWarmup);
                self.warmup_active = false;
            }
            self.pressed.clear();
            self.chord_peak.clear();
            self.chord_contaminated = false;
            self.altgr_chord = false;
            self.armed = None;
            self.menu_mask_sent = false;
            self.last_trigger_was_mouse_combo = false;

            self.handle_capture_event(event, &mut actions);
            return (actions, None);
        }

        // Clear any leftover capture state once capture mode has exited.
        if !self.capture_pressed.is_empty()
            || !self.capture_peak.is_empty()
            || self.capture_committed
        {
            self.capture_pressed.clear();
            self.capture_peak.clear();
            self.capture_committed = false;
        }

        let mut actions = Vec::new();
        let observed = self.handle_normal_event(event, ctx, &mut actions);
        (actions, observed)
    }

    fn handle_capture_event(&mut self, event: RawInputEvent, actions: &mut Vec<HotkeyAction>) {
        match event.kind {
            RawInputKind::KeyDown {
                vk: vk_code,
                scan,
                extended,
            } => {
                if vk_code == vk::ESCAPE {
                    self.capture_pressed.clear();
                    self.capture_peak.clear();
                    self.capture_committed = true;
                    actions.push(HotkeyAction::Captured(vec!["Escape".to_string()]));
                    return;
                }
                let Some(name) = vk_to_canonical_key(vk_code, scan, extended) else {
                    return;
                };
                let key = PhysicalKey::new(name);
                // Ignore key auto-repeat during capture.
                if !self.capture_pressed.insert(key.clone()) {
                    return;
                }
                if !self.capture_committed {
                    self.capture_peak.insert(key);
                }
            }
            RawInputKind::KeyUp {
                vk: vk_code,
                scan,
                extended,
            } => {
                let Some(name) = vk_to_canonical_key(vk_code, scan, extended) else {
                    return;
                };
                let key = PhysicalKey::new(name);
                let was_down = self.capture_pressed.remove(&key);
                if was_down && !self.capture_committed && !self.capture_peak.is_empty() {
                    let captured: Vec<String> = self
                        .capture_peak
                        .iter()
                        .map(|k| k.as_str().to_string())
                        .collect();
                    self.capture_committed = true;
                    actions.push(HotkeyAction::Captured(captured));
                }
                if self.capture_pressed.is_empty() {
                    self.capture_peak.clear();
                    self.capture_committed = false;
                }
            }
            RawInputKind::MouseDown(button) => {
                // Ignore Left/Right clicks in capture mode so UI buttons remain clickable.
                let Some(name) = mouse_button_to_canonical_key(button) else {
                    return;
                };
                let key = PhysicalKey::new(name);
                if !self.capture_pressed.insert(key.clone()) {
                    return;
                }
                if !self.capture_committed {
                    self.capture_peak.insert(key);
                }
            }
            RawInputKind::MouseUp(button) => {
                let Some(name) = mouse_button_to_canonical_key(button) else {
                    return;
                };
                let key = PhysicalKey::new(name);
                let was_down = self.capture_pressed.remove(&key);
                if was_down && !self.capture_committed && !self.capture_peak.is_empty() {
                    let captured: Vec<String> = self
                        .capture_peak
                        .iter()
                        .map(|k| k.as_str().to_string())
                        .collect();
                    self.capture_committed = true;
                    actions.push(HotkeyAction::Captured(captured));
                }
                if self.capture_pressed.is_empty() {
                    self.capture_peak.clear();
                    self.capture_committed = false;
                }
            }
        }
    }

    fn handle_normal_event(
        &mut self,
        event: RawInputEvent,
        ctx: HookContext,
        actions: &mut Vec<HotkeyAction>,
    ) -> Option<ObservedInput> {
        match event.kind {
            RawInputKind::KeyDown {
                vk: vk_code,
                scan,
                extended,
            } => {
                let canonical = vk_to_canonical_key(vk_code, scan, extended);
                let is_repeat = canonical
                    .map(PhysicalKey::new)
                    .is_some_and(|k| self.pressed.contains(&k));

                let observed = Some(ObservedInput::KeyDown {
                    vk: vk_code,
                    is_repeat,
                    ctrl: self.has_ctrl(),
                    alt: self.has_alt(),
                    shift: self.has_shift(),
                    win: self.has_win(),
                    is_typing_key: is_typing_vk(vk_code),
                    timestamp_ms: event.timestamp_ms,
                });

                if is_repeat {
                    return observed;
                }

                // Escape cancels an active recording when pressed without modifiers.
                if vk_code == vk::ESCAPE {
                    if ctx.recording_active && self.pressed.is_empty() {
                        self.cancel_pending_chord(actions);
                        actions.push(HotkeyAction::CancelRecording);
                        return observed;
                    }
                    // Otherwise Escape contaminates any in-flight chord.
                    if !self.pressed.is_empty() {
                        self.contaminate_chord(actions);
                    }
                    return observed;
                }

                let Some(name) = canonical else {
                    // Unmapped hardware key (e.g., volume/media key) invalidates
                    // any pending lone-modifier trigger.
                    if !self.pressed.is_empty() {
                        self.contaminate_chord(actions);
                    }
                    return observed;
                };

                let key = PhysicalKey::new(name);
                self.pressed.insert(key.clone());
                self.chord_peak.insert(key);
                self.evaluate_down(ctx, false, actions);
                observed
            }
            RawInputKind::KeyUp {
                vk: vk_code,
                scan,
                extended,
            } => {
                let observed = Some(ObservedInput::KeyUp {
                    vk: vk_code,
                    timestamp_ms: event.timestamp_ms,
                });

                let Some(name) = vk_to_canonical_key(vk_code, scan, extended) else {
                    return observed;
                };
                let key = PhysicalKey::new(name);
                if !self.pressed.remove(&key) {
                    return observed;
                }

                self.evaluate_up(ctx, actions);
                observed
            }
            RawInputKind::MouseDown(button) => {
                let observed = Some(ObservedInput::MouseClick {
                    button,
                    timestamp_ms: event.timestamp_ms,
                });

                let Some(name) = mouse_button_to_canonical_key(button) else {
                    // Unbound mouse click (Left/Right) while holding a key cancels
                    // any pending lone-modifier trigger and warm-up (R16).
                    if !self.pressed.is_empty() {
                        self.contaminate_chord(actions);
                    }
                    return observed;
                };

                let key = PhysicalKey::new(name);
                if !self.pressed.insert(key.clone()) {
                    return observed;
                }
                self.chord_peak.insert(key);
                self.evaluate_down(ctx, true, actions);
                observed
            }
            RawInputKind::MouseUp(button) => {
                let name = mouse_button_to_canonical_key(button)?;
                let key = PhysicalKey::new(name);
                if !self.pressed.remove(&key) {
                    return None;
                }

                self.evaluate_up(ctx, actions);
                None
            }
        }
    }

    fn evaluate_down(
        &mut self,
        ctx: HookContext,
        is_mouse_down: bool,
        actions: &mut Vec<HotkeyAction>,
    ) {
        // AltGr transparency: Windows generates Ctrl + RightAlt for AltGr on
        // European keyboard layouts. Never arm, warm up, mask, or trigger.
        if self.is_altgr_active() {
            self.altgr_chord = true;
            self.contaminate_chord(actions);
            return;
        }
        if self.altgr_chord {
            return;
        }

        // Special allowance for mouse-button bindings: if the user kept
        // holding the modifier(s) after triggering a mouse-combo binding and
        // clicks the bound mouse button again to stop, re-arm that binding.
        if self.chord_contaminated {
            if is_mouse_down && self.last_trigger_was_mouse_combo {
                let matched = self.find_exact_match(&self.pressed).and_then(|binding| {
                    binding.has_mouse.then_some(ArmedMatch {
                        mode: binding.mode,
                        all_modifiers: binding.all_modifiers,
                        involves_alt: binding.involves_alt,
                        has_mouse: binding.has_mouse,
                    })
                });
                if let Some(armed) = matched {
                    self.armed = Some(armed);
                    if !ctx.session_busy {
                        actions.push(HotkeyAction::Warmup(armed.mode));
                        self.warmup_active = true;
                    }
                    return;
                }
            }
            self.armed = None;
            return;
        }

        // Exact match against the full chord peak (so pressing extra keys and
        // releasing them mid-chord never masquerades as a clean match).
        if self.pressed == self.chord_peak {
            if let Some(binding) = self.find_exact_match(&self.pressed) {
                let armed = ArmedMatch {
                    mode: binding.mode,
                    all_modifiers: binding.all_modifiers,
                    involves_alt: binding.involves_alt,
                    has_mouse: binding.has_mouse,
                };
                self.armed = Some(armed);

                // Emit menu mask while Alt is still physically held so Windows
                // cancels SC_KEYMENU before WM_SYSKEYUP reaches the foreground
                // window. Only for modifier-only Alt bindings (e.g. RightAlt or
                // RightAlt+RightShift) and never for AltGr.
                if armed.all_modifiers && armed.involves_alt && !self.menu_mask_sent {
                    actions.push(HotkeyAction::InjectMenuMask);
                    self.menu_mask_sent = true;
                }

                if !ctx.session_busy {
                    actions.push(HotkeyAction::Warmup(armed.mode));
                    self.warmup_active = true;
                }
                return;
            }
        }

        // Not an exact match. Check whether the current peak can still become
        // a valid multi-key binding (e.g. LeftCtrl held before Space).
        if self.is_prefix_of_any(&self.chord_peak) {
            self.armed = None;
            return;
        }

        // Neither a match nor a valid prefix (e.g. RightAlt + Tab).
        self.contaminate_chord(actions);
    }

    fn evaluate_up(&mut self, ctx: HookContext, actions: &mut Vec<HotkeyAction>) {
        if let Some(armed) = self.armed.take() {
            let allow_retrigger_mouse = armed.has_mouse && self.last_trigger_was_mouse_combo;
            if !self.altgr_chord && (!self.chord_contaminated || allow_retrigger_mouse) {
                let source = if ctx.onboarding {
                    DictationSource::Onboarding
                } else {
                    DictationSource::Hotkey
                };
                self.warmup_active = false;
                self.chord_contaminated = true;
                self.last_trigger_was_mouse_combo = armed.has_mouse && !self.pressed.is_empty();
                actions.push(HotkeyAction::TriggerToggle {
                    mode: armed.mode,
                    source,
                });
            }
        }

        if self.pressed.is_empty() {
            if self.warmup_active {
                actions.push(HotkeyAction::CancelWarmup);
                self.warmup_active = false;
            }
            self.chord_peak.clear();
            self.chord_contaminated = false;
            self.altgr_chord = false;
            self.armed = None;
            self.menu_mask_sent = false;
            self.last_trigger_was_mouse_combo = false;
        }
    }

    fn contaminate_chord(&mut self, actions: &mut Vec<HotkeyAction>) {
        self.chord_contaminated = true;
        self.armed = None;
        self.last_trigger_was_mouse_combo = false;
        if self.warmup_active {
            actions.push(HotkeyAction::CancelWarmup);
            self.warmup_active = false;
        }
    }

    fn cancel_pending_chord(&mut self, actions: &mut Vec<HotkeyAction>) {
        self.armed = None;
        self.chord_contaminated = true;
        if self.warmup_active {
            actions.push(HotkeyAction::CancelWarmup);
            self.warmup_active = false;
        }
    }

    fn find_exact_match(&self, held: &BTreeSet<PhysicalKey>) -> Option<&CompiledBinding> {
        self.bindings.iter().find(|b| b.matches_exact(held))
    }

    fn is_prefix_of_any(&self, held: &BTreeSet<PhysicalKey>) -> bool {
        self.bindings.iter().any(|b| b.matches_prefix(held))
    }

    fn is_altgr_active(&self) -> bool {
        self.has_ctrl() && self.pressed.iter().any(|k| k.name == "RightAlt")
    }

    fn has_ctrl(&self) -> bool {
        self.pressed.iter().any(PhysicalKey::is_ctrl)
    }

    fn has_alt(&self) -> bool {
        self.pressed.iter().any(PhysicalKey::is_alt)
    }

    fn has_shift(&self) -> bool {
        self.pressed.iter().any(PhysicalKey::is_shift)
    }

    fn has_win(&self) -> bool {
        self.pressed.iter().any(PhysicalKey::is_win)
    }
}

/* -------------------------------------------------------------------------- */
/* Win32 hook installation, menu-mask injection, and lifecycle manager        */
/* -------------------------------------------------------------------------- */

enum ControlMsg {
    ReloadBindings(HotkeyConfig),
    ResetState,
    /// The hook thread was restarted: transient chord state and the liveness
    /// baseline of the worker start over, and liveness monitoring resumes.
    HooksRestarted,
    /// Global hooks are paused (for example while the supervisor waits in
    /// backoff after exhausting the restart budget): drop transient chord
    /// state and stop liveness evaluation until [`ControlMsg::HooksRestarted`].
    HooksPaused,
    Shutdown,
}

/// Name of the thread that runs [`HotkeyEngine`] and dispatches hotkey actions.
/// The panic hook uses it to tell which thread panicked.
pub const HOTKEY_WORKER_THREAD_NAME: &str = "hotkey-worker";
/// Name of the thread that owns the two Win32 low-level hooks.
pub const HOOK_THREAD_NAME: &str = "win32-input-hooks";
/// Name of the thread that restarts the hook thread when it ends.
const HOOK_SUPERVISOR_THREAD_NAME: &str = "hotkey-supervisor";

/// Immediate restarts of the hook thread allowed before entering backoff retry
/// (requirement N2). Once exhausted, liveness monitoring pauses and the
/// supervisor retries with increasing intervals ([`HOOK_RETRY_BACKOFF_SECS`]).
pub const MAX_HOOK_RESTARTS: u32 = 3;

/// Backoff delays in seconds before retrying hook installation after
/// [`MAX_HOOK_RESTARTS`] immediate restarts are exhausted. The final delay
/// (600 s) is reused for every subsequent retry without an upper bound.
pub const HOOK_RETRY_BACKOFF_SECS: [u64; 5] = [30, 60, 120, 300, 600];

/// Key presses the operating system reports while the hook procedures report
/// no callbacks, needed before the hooks count as no longer delivering input.
pub const MIN_UNSEEN_KEY_PRESSES: usize = 4;
/// Time in which the presses counted by [`MIN_UNSEEN_KEY_PRESSES`] must happen.
pub const UNSEEN_PRESS_WINDOW_MS: u64 = 10_000;

/// Why the global hooks are being removed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookTeardownReason {
    /// Application exit or restart.
    Shutdown,
    /// The hook thread is about to be started again.
    Restart,
    /// The hotkey worker thread panicked.
    WorkerPanic,
}

/// Why the hook thread stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HookExitReason {
    /// `WM_QUIT` was posted: normal shutdown, or the supervisor asked the
    /// thread to stop before starting it again.
    Quit,
    /// `GetMessageW` returned -1.
    MessageLoopFailed,
    /// The hooks could not be installed on the fresh thread.
    InstallFailed(String),
    /// Reinstalling the hooks on the running thread failed.
    ReinstallFailed(String),
    /// The thread body panicked.
    Panicked(String),
}

impl std::fmt::Display for HookExitReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Quit => f.write_str("WM_QUIT received"),
            Self::MessageLoopFailed => f.write_str("GetMessageW failed"),
            Self::InstallFailed(err) => write!(f, "hook installation failed: {err}"),
            Self::ReinstallFailed(err) => write!(f, "hook reinstallation failed: {err}"),
            Self::Panicked(message) => write!(f, "thread panicked: {message}"),
        }
    }
}

/// Sent by the hook thread when it has ended. `generation` identifies the
/// thread run, so a late report of a replaced thread is ignored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookExitReport {
    pub generation: u64,
    pub reason: HookExitReason,
}

/// Sent by the worker's [`HookLivenessWatchdog`]: the hooks installed for
/// thread run `generation` are no longer delivering input events.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookFailure {
    pub generation: u64,
    pub unseen_presses: usize,
    pub unseen_vks: Vec<u16>,
    pub ms_since_last_callback: Option<u64>,
}

/// Counts hook thread restarts against a per-cycle limit. The counter is
/// supplied by the caller so restarts are tracked across the process.
#[derive(Debug)]
pub struct RestartBudget<'a> {
    used: &'a AtomicU32,
    max: u32,
}

impl<'a> RestartBudget<'a> {
    pub fn new(used: &'a AtomicU32, max: u32) -> Self {
        Self { used, max }
    }

    pub fn used(&self) -> u32 {
        self.used.load(Ordering::SeqCst)
    }

    pub fn remaining(&self) -> u32 {
        self.max.saturating_sub(self.used())
    }

    /// Resets the used restart count to zero before a backoff retry cycle.
    pub fn reset(&self) {
        self.used.store(0, Ordering::SeqCst);
    }

    /// Takes one restart while one is left; `false` once the limit is reached.
    pub fn try_consume(&self) -> bool {
        let mut used = self.used.load(Ordering::SeqCst);
        loop {
            if used >= self.max {
                return false;
            }
            match self.used.compare_exchange_weak(
                used,
                used + 1,
                Ordering::SeqCst,
                Ordering::SeqCst,
            ) {
                Ok(_) => return true,
                Err(current) => used = current,
            }
        }
    }
}

/// Why the supervisor stopped immediate restarts of the hook thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GiveUpCause {
    /// The application is shutting down.
    ShuttingDown,
    /// The hotkey worker thread panicked; the hooks were removed on purpose.
    DisabledByWorkerPanic,
    /// [`MAX_HOOK_RESTARTS`] immediate restarts were used up.
    BudgetExhausted,
}

/// What the supervisor does after the hook thread ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RestartDecision {
    /// Start a new hook thread; `attempt` counts from 1.
    Restart {
        attempt: u32,
        reason: HookExitReason,
    },
    /// Stop immediate restarts; see [`decide_after_give_up`] for whether the
    /// supervisor enters backoff retry or exits permanently.
    GiveUp { cause: GiveUpCause, attempts: u32 },
}

/// What the supervisor does after [`decide_after_hook_exit`] returns
/// [`RestartDecision::GiveUp`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryDecision {
    /// Pause liveness checks, wait `delay`, reset the restart budget, and
    /// start a fresh hook thread (`retry_attempt` counts from 1).
    RetryAfter { retry_attempt: u32, delay: Duration },
    /// Leave the hooks off permanently (shutdown or worker panic).
    Stop { cause: GiveUpCause },
}

/// Returns the backoff delay before retry number `completed_retries` (0-based:
/// `0 => 30s`, `1 => 60s`, `2 => 120s`, `3 => 300s`, `4+ => 600s`).
pub fn retry_backoff_delay(completed_retries: u32) -> Duration {
    let idx = usize::try_from(completed_retries)
        .unwrap_or(usize::MAX)
        .min(HOOK_RETRY_BACKOFF_SECS.len() - 1);
    Duration::from_secs(HOOK_RETRY_BACKOFF_SECS[idx])
}

/// Decides whether the supervisor should wait and retry after a
/// [`RestartDecision::GiveUp`] outcome. Only [`GiveUpCause::BudgetExhausted`]
/// schedules a retry; shutdown and worker panic stop permanently.
pub fn decide_after_give_up(
    cause: GiveUpCause,
    flags: HookLifecycleFlags,
    completed_retries: u32,
) -> RecoveryDecision {
    if flags.shutting_down {
        return RecoveryDecision::Stop {
            cause: GiveUpCause::ShuttingDown,
        };
    }
    if flags.disabled_by_worker_panic {
        return RecoveryDecision::Stop {
            cause: GiveUpCause::DisabledByWorkerPanic,
        };
    }
    match cause {
        GiveUpCause::BudgetExhausted => RecoveryDecision::RetryAfter {
            retry_attempt: completed_retries.saturating_add(1),
            delay: retry_backoff_delay(completed_retries),
        },
        other => RecoveryDecision::Stop { cause: other },
    }
}

/// Checks lifecycle flags after a backoff wait has elapsed and resets `budget`
/// when a retry is still permitted. Returns `false` if shutdown or worker
/// panic occurred during the wait.
pub fn prepare_backoff_retry(flags: HookLifecycleFlags, budget: &RestartBudget<'_>) -> bool {
    if flags.shutting_down || flags.disabled_by_worker_panic {
        return false;
    }
    budget.reset();
    true
}

/// Process state the restart decision depends on besides the exit reason.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HookLifecycleFlags {
    /// The application is shutting down.
    pub shutting_down: bool,
    /// The hooks were removed because the hotkey worker thread panicked.
    pub disabled_by_worker_panic: bool,
}

/// Decides whether the hook thread is started again after it ended. Every exit
/// reason leads to a restart, as long as the process is not shutting down, the
/// hooks were not removed on purpose, and a restart is left.
pub fn decide_after_hook_exit(
    reason: &HookExitReason,
    flags: HookLifecycleFlags,
    budget: &RestartBudget<'_>,
) -> RestartDecision {
    if flags.shutting_down {
        return RestartDecision::GiveUp {
            cause: GiveUpCause::ShuttingDown,
            attempts: budget.used(),
        };
    }
    if flags.disabled_by_worker_panic {
        return RestartDecision::GiveUp {
            cause: GiveUpCause::DisabledByWorkerPanic,
            attempts: budget.used(),
        };
    }
    if budget.try_consume() {
        RestartDecision::Restart {
            attempt: budget.used(),
            reason: reason.clone(),
        }
    } else {
        RestartDecision::GiveUp {
            cause: GiveUpCause::BudgetExhausted,
            attempts: budget.used(),
        }
    }
}

/// A report belongs to the hook thread run it names; reports of an older run
/// arrive late and must not start another restart.
pub fn report_is_current(generation: u64, current_generation: u64) -> bool {
    generation == current_generation
}

/* -------------------------------------------------------------------------- */
/* Hook-delivery watchdog (pure logic, unit-tested without OS hooks)          */
/* -------------------------------------------------------------------------- */

/// Virtual-key codes the watchdog polls: mouse buttons and keys, minus the
/// codes Windows never reports as being down (0x07-0x0F), the three generic
/// modifier codes (the hooks report the left/right variants instead) and the
/// menu-mask key this app injects itself.
pub fn is_polled_vk(vk: u16) -> bool {
    (0x01..=0xFE).contains(&vk) && !(0x07..=0x12).contains(&vk) && vk != VK_MENU_MASK
}

/// Four 64-bit words: one bit for every byte code (`0x00`-`0xFF`).
const SEEN_BITMAP_WORDS: usize = 4;

/// Marks in `bitmap` that the hook procedures saw `vk` go down (`down`) or up.
pub fn mark_seen(bitmap: &[AtomicU64; SEEN_BITMAP_WORDS], vk: u16, down: bool) {
    let word = (vk >> 6) as usize;
    if word >= SEEN_BITMAP_WORDS {
        return;
    }
    let bit = 1u64 << (vk & 63);
    if down {
        bitmap[word].fetch_or(bit, Ordering::Relaxed);
    } else {
        bitmap[word].fetch_and(!bit, Ordering::Relaxed);
    }
}

/// Whether the hook procedures reported `vk` down and not up again.
pub fn is_seen(bitmap: &[AtomicU64; SEEN_BITMAP_WORDS], vk: u16) -> bool {
    let word = (vk >> 6) as usize;
    if word >= SEEN_BITMAP_WORDS {
        return false;
    }
    bitmap[word].load(Ordering::Relaxed) & (1u64 << (vk & 63)) != 0
}

/// Sentinel stored in [`LAST_HOOK_CALLBACK_MS`] before any hook callback runs.
const NO_HOOK_CALLBACK_MS: u64 = u64::MAX;

/// Records that a hook procedure received a callback at monotonic time `now_ms`.
pub fn record_callback_at(slot: &AtomicU64, now_ms: u64) {
    slot.store(now_ms.min(NO_HOOK_CALLBACK_MS - 1), Ordering::Release);
}

/// Reads the monotonic timestamp recorded by [`record_callback_at`], or `None`
/// if no callback has been recorded yet.
pub fn last_callback_at(slot: &AtomicU64) -> Option<u64> {
    let raw = slot.load(Ordering::Acquire);
    (raw != NO_HOOK_CALLBACK_MS).then_some(raw)
}

/// Evidence collected by [`HookLivenessWatchdog`] when the hooks appear to
/// have stopped delivering input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WatchdogReport {
    /// Number of unexplained presses within [`UNSEEN_PRESS_WINDOW_MS`].
    pub unseen_presses: usize,
    /// Virtual-key codes of the unexplained presses, in the order observed.
    pub unseen_vks: Vec<u16>,
    /// Elapsed milliseconds since the hook procedures last received any
    /// callback, or `None` if no callback was ever recorded.
    pub ms_since_last_callback: Option<u64>,
}

/// Formats virtual-key codes as a hex list for diagnostic logs (e.g.
/// `[0x41, 0x42, 0x01]`).
pub fn format_vk_hex_list(vks: &[u16]) -> String {
    let items: Vec<String> = vks.iter().map(|vk| format!("0x{vk:02X}")).collect();
    format!("[{}]", items.join(", "))
}

/// Formats elapsed milliseconds since the last hook callback for logs
/// (`"never"` if no hook callback has ever been recorded).
pub fn format_last_callback_age_ms(ms: Option<u64>) -> String {
    match ms {
        Some(elapsed) => elapsed.to_string(),
        None => "never".to_string(),
    }
}

/// Notices hooks that the system stopped calling (for example after a
/// low-level hook time-out) by comparing key presses reported by the operating
/// system with both the presses and general callback activity of the hook
/// procedures.
///
/// A failure is reported only when both conditions hold:
/// 1. At least [`MIN_UNSEEN_KEY_PRESSES`] unexplained presses accumulated
///    within [`UNSEEN_PRESS_WINDOW_MS`].
/// 2. No hook callback has arrived since the first unexplained press in that
///    batch.
///
/// Any hook callback between two polls (including `WM_MOUSEMOVE`) proves the
/// hook chain is still invoking our procedures and clears accumulated unseen
/// presses. Keys held before the baseline was taken do not count, and neither
/// do presses whose bits the hook procedures set.
#[derive(Debug, Clone)]
pub struct HookLivenessWatchdog {
    /// Key codes down at the previous poll.
    was_down: Vec<u16>,
    /// `(time, key)` of unexplained presses inside the counting window.
    unseen: Vec<(u64, u16)>,
    /// Most recent hook callback timestamp observed at the previous poll.
    last_observed_callback_ms: Option<u64>,
    /// `false` until the first poll has recorded the keys currently held.
    baselined: bool,
    /// `true` after restart budget exhaustion until hooks are started again.
    paused: bool,
}

impl Default for HookLivenessWatchdog {
    fn default() -> Self {
        Self::new()
    }
}

impl HookLivenessWatchdog {
    pub fn new() -> Self {
        Self {
            was_down: Vec::new(),
            unseen: Vec::new(),
            last_observed_callback_ms: None,
            baselined: false,
            paused: false,
        }
    }

    /// Forgets held keys and earlier evidence; the next [`Self::observe`] only
    /// records which keys are down right now. Does not change paused state.
    pub fn reset_baseline(&mut self) {
        self.was_down.clear();
        self.unseen.clear();
        self.last_observed_callback_ms = None;
        self.baselined = false;
    }

    /// Stops evaluating and drops accumulated evidence until [`Self::resume`].
    pub fn pause(&mut self) {
        self.reset_baseline();
        self.paused = true;
    }

    /// Resumes evaluation from a fresh baseline (called when hooks restart).
    pub fn resume(&mut self) {
        self.paused = false;
        self.reset_baseline();
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    /// Feeds one poll at monotonic time `now_ms`, together with the monotonic
    /// timestamp `last_callback_ms` of the most recent hook procedure call
    /// (`None` if no callback has ever run).
    ///
    /// Returns a [`WatchdogReport`] once [`MIN_UNSEEN_KEY_PRESSES`] unexplained
    /// presses happened within [`UNSEEN_PRESS_WINDOW_MS`] while the hooks
    /// received no callbacks since the first unexplained press, and starts over
    /// from a fresh baseline.
    pub fn observe(
        &mut self,
        now_ms: u64,
        last_callback_ms: Option<u64>,
        is_down: impl Fn(u16) -> bool,
        hook_saw_down: impl Fn(u16) -> bool,
    ) -> Option<WatchdogReport> {
        if self.paused {
            return None;
        }

        let callback_arrived_since_prev_poll = self.baselined
            && match (self.last_observed_callback_ms, last_callback_ms) {
                (_, None) => false,
                (None, Some(_)) => true,
                (Some(prev), Some(curr)) => curr > prev,
            };

        if callback_arrived_since_prev_poll {
            self.unseen.clear();
        } else {
            let window_start = now_ms.saturating_sub(UNSEEN_PRESS_WINDOW_MS);
            self.unseen.retain(|(seen_at, _)| *seen_at >= window_start);
        }

        let mut down_now = Vec::with_capacity(self.was_down.len());
        for vk in (0x01..=0xFE_u16).filter(|vk| is_polled_vk(*vk)) {
            if !is_down(vk) {
                continue;
            }
            down_now.push(vk);
            let was_down = self.was_down.contains(&vk);
            if self.baselined
                && !callback_arrived_since_prev_poll
                && !was_down
                && !hook_saw_down(vk)
            {
                self.unseen.push((now_ms, vk));
            }
        }
        self.was_down = down_now;
        self.last_observed_callback_ms = last_callback_ms;
        self.baselined = true;

        let silent_since_first_unseen = match (self.unseen.first(), last_callback_ms) {
            (Some(&(first_at, _)), Some(cb_ms)) => cb_ms < first_at,
            (Some(_), None) => true,
            (None, _) => false,
        };

        if self.unseen.len() >= MIN_UNSEEN_KEY_PRESSES && silent_since_first_unseen {
            let unseen_vks: Vec<u16> = self.unseen.iter().map(|(_, vk)| *vk).collect();
            let unseen_presses = unseen_vks.len();
            let ms_since_last_callback = last_callback_ms.map(|cb_ms| now_ms.saturating_sub(cb_ms));
            self.reset_baseline();
            Some(WatchdogReport {
                unseen_presses,
                unseen_vks,
                ms_since_last_callback,
            })
        } else {
            None
        }
    }
}

#[cfg(windows)]
static HOOK_ACTIVE: AtomicBool = AtomicBool::new(false);
#[cfg(windows)]
static RAW_EVENT_TX: OnceLock<Sender<RawInputEvent>> = OnceLock::new();
#[cfg(windows)]
static KEYBOARD_HOOK_RAW: AtomicIsize = AtomicIsize::new(0);
#[cfg(windows)]
static MOUSE_HOOK_RAW: AtomicIsize = AtomicIsize::new(0);
#[cfg(windows)]
static HOOK_THREAD_ID: AtomicU32 = AtomicU32::new(0);
/// Key and mouse-button codes the hook procedures reported down and not up
/// again, read by the worker's [`HookLivenessWatchdog`].
static HOOK_SEEN_DOWN: [AtomicU64; SEEN_BITMAP_WORDS] =
    [const { AtomicU64::new(0) }; SEEN_BITMAP_WORDS];
/// Monotonic millisecond timestamp (`liveness_now_ms`) of the most recent
/// `WH_KEYBOARD_LL` or `WH_MOUSE_LL` callback, or [`NO_HOOK_CALLBACK_MS`]
/// before any callback runs.
#[cfg(windows)]
static LAST_HOOK_CALLBACK_MS: AtomicU64 = AtomicU64::new(NO_HOOK_CALLBACK_MS);

#[cfg(windows)]
#[inline]
fn record_hook_callback_now() {
    record_callback_at(&LAST_HOOK_CALLBACK_MS, liveness_now_ms());
}

#[cfg(windows)]
#[inline]
fn last_hook_callback_ms() -> Option<u64> {
    last_callback_at(&LAST_HOOK_CALLBACK_MS)
}
/// Set when the panic hook removed the hooks because the worker panicked; the
/// supervisor then leaves them off.
#[cfg(windows)]
static HOOKS_DISABLED_BY_WORKER_PANIC: AtomicBool = AtomicBool::new(false);
/// Code of the last [`uninstall_hooks_now`] call (0 = none), for diagnostics
/// and unit tests.
static LAST_TEARDOWN_CODE: AtomicU32 = AtomicU32::new(0);
/// Identifies the current hook thread run; increased for every start.
#[cfg(windows)]
static HOOK_GENERATION: AtomicU64 = AtomicU64::new(0);
/// Hook thread restarts used up in this process.
static RESTARTS_USED: AtomicU32 = AtomicU32::new(0);
/// Number of [`uninstall_hooks_now`] calls in this process (unit tests use it
/// to prove that a code path did not touch the hooks).
static TEARDOWN_COUNT: AtomicU32 = AtomicU32::new(0);

fn teardown_code(reason: HookTeardownReason) -> u32 {
    match reason {
        HookTeardownReason::Shutdown => 1,
        HookTeardownReason::Restart => 2,
        HookTeardownReason::WorkerPanic => 3,
    }
}

/// Reason of the last [`uninstall_hooks_now`] call in this process.
pub fn last_teardown_reason() -> Option<HookTeardownReason> {
    match LAST_TEARDOWN_CODE.load(Ordering::SeqCst) {
        1 => Some(HookTeardownReason::Shutdown),
        2 => Some(HookTeardownReason::Restart),
        3 => Some(HookTeardownReason::WorkerPanic),
        _ => None,
    }
}

/// Number of [`uninstall_hooks_now`] calls in this process.
pub fn teardown_count() -> u32 {
    TEARDOWN_COUNT.load(Ordering::SeqCst)
}

/// Generation number of the hook thread run started last.
#[cfg(windows)]
pub fn current_hook_generation() -> u64 {
    HOOK_GENERATION.load(Ordering::SeqCst)
}

/// Removes the hooks at once. Called on exit, before a restart, and from the
/// panic hook when the hotkey worker thread panicked.
///
/// Uses only atomic loads/swaps and Win32 `UnhookWindowsHookEx` /
/// `PostThreadMessageW`, so it can safely run inside `std::panic::set_hook`
/// without risking lock deadlocks or secondary panics.
pub fn uninstall_hooks_now(reason: HookTeardownReason) {
    #[cfg(windows)]
    {
        HOOK_ACTIVE.store(false, Ordering::SeqCst);
        LAST_TEARDOWN_CODE.store(teardown_code(reason), Ordering::SeqCst);
        TEARDOWN_COUNT.fetch_add(1, Ordering::SeqCst);

        if let Err(err) = remove_installed_hooks() {
            tracing::warn!(
                error = %err,
                "UnhookWindowsHookEx failed while removing the global input hooks"
            );
        }

        let tid = HOOK_THREAD_ID.swap(0, Ordering::SeqCst);
        if tid != 0 {
            let _ = unsafe { PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0)) };
        }
    }
    #[cfg(not(windows))]
    let _ = reason;
}

/// Panic-hook entry for a panic in the thread named
/// [`HOTKEY_WORKER_THREAD_NAME`]: the hooks are removed and the supervisor is
/// told not to start them again, so the hotkeys stay off until the app is
/// restarted.
#[cfg(windows)]
pub fn disable_hooks_after_worker_panic() {
    HOOKS_DISABLED_BY_WORKER_PANIC.store(true, Ordering::SeqCst);
    uninstall_hooks_now(HookTeardownReason::WorkerPanic);
}

/// Takes the handle of each installed hook out of its slot and unhooks it.
/// Returns the first failure; the other handle is still removed.
#[cfg(windows)]
fn remove_installed_hooks() -> Result<(), String> {
    let mut first_error: Option<String> = None;

    let keyboard = KEYBOARD_HOOK_RAW.swap(0, Ordering::SeqCst);
    if keyboard != 0 {
        if let Err(err) = unsafe { UnhookWindowsHookEx(HHOOK(keyboard as *mut core::ffi::c_void)) }
        {
            first_error = Some(format!("keyboard hook: {err}"));
        }
    }

    let mouse = MOUSE_HOOK_RAW.swap(0, Ordering::SeqCst);
    if mouse != 0 {
        if let Err(err) = unsafe { UnhookWindowsHookEx(HHOOK(mouse as *mut core::ffi::c_void)) } {
            first_error.get_or_insert_with(|| format!("mouse hook: {err}"));
        }
    }

    match first_error {
        Some(err) => Err(err),
        None => Ok(()),
    }
}

/* Window messages of the mouse hook, as plain numbers so the mapping below
 * compiles into platform-neutral unit tests as well. */
const MSG_LBUTTONDOWN: u32 = 0x0201;
const MSG_LBUTTONUP: u32 = 0x0202;
const MSG_RBUTTONDOWN: u32 = 0x0204;
const MSG_RBUTTONUP: u32 = 0x0205;
const MSG_MBUTTONDOWN: u32 = 0x0207;
const MSG_MBUTTONUP: u32 = 0x0208;
const MSG_XBUTTONDOWN: u32 = 0x020B;
const MSG_XBUTTONUP: u32 = 0x020C;
/// `MSLLHOOKSTRUCT.mouseData` high word for the two extra mouse buttons.
const XBUTTON1_DATA: u32 = 0x0001;
const XBUTTON2_DATA: u32 = 0x0002;

/// Returns the virtual-key code of a mouse button and whether the message is
/// a press (for the hook-seen bitmap; the operating system reports mouse
/// buttons through the same codes as `GetAsyncKeyState`).
pub fn mouse_button_vk_and_direction(msg: u32, mouse_data: u32) -> Option<(u16, bool)> {
    let down = matches!(
        msg,
        MSG_LBUTTONDOWN | MSG_RBUTTONDOWN | MSG_MBUTTONDOWN | MSG_XBUTTONDOWN
    );
    let vk = match msg {
        MSG_LBUTTONDOWN | MSG_LBUTTONUP => 0x01,
        MSG_RBUTTONDOWN | MSG_RBUTTONUP => 0x02,
        MSG_MBUTTONDOWN | MSG_MBUTTONUP => 0x04,
        MSG_XBUTTONDOWN | MSG_XBUTTONUP => match (mouse_data >> 16) & 0xFFFF {
            XBUTTON1_DATA => 0x05,
            XBUTTON2_DATA => 0x06,
            _ => return None,
        },
        _ => return None,
    };
    Some((vk, down))
}

/// Injects an unassigned virtual key (`0xE8`) press + release with
/// [`MENU_MASK_EXTRA_INFO`] so releasing a lone Alt key does not focus the
/// foreground window's menu bar.
#[cfg(windows)]
pub fn inject_menu_mask_key() {
    let inputs = [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(VK_MENU_MASK),
                    wScan: 0,
                    dwFlags: KEYBD_EVENT_FLAGS(0),
                    time: 0,
                    dwExtraInfo: MENU_MASK_EXTRA_INFO,
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(VK_MENU_MASK),
                    wScan: 0,
                    dwFlags: KEYEVENTF_KEYUP,
                    time: 0,
                    dwExtraInfo: MENU_MASK_EXTRA_INFO,
                },
            },
        },
    ];
    let sent = unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
    if sent != inputs.len() as u32 {
        tracing::debug!(
            sent,
            expected = inputs.len(),
            "Menu mask SendInput was partially ignored (target may be elevated)"
        );
    }
}

#[cfg(not(windows))]
pub fn inject_menu_mask_key() {}

#[cfg(windows)]
unsafe extern "system" fn keyboard_hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    record_hook_callback_now();
    if code >= 0 && HOOK_ACTIVE.load(Ordering::Relaxed) {
        let msg = wparam.0 as u32;
        if matches!(msg, WM_KEYDOWN | WM_KEYUP | WM_SYSKEYDOWN | WM_SYSKEYUP) {
            let kb = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
            // One atomic read-modify-write, injected events included: the
            // liveness watchdog compares this bitmap with the system key state.
            mark_seen(
                &HOOK_SEEN_DOWN,
                kb.vkCode as u16,
                matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN),
            );
            let injected = kb.flags.contains(LLKHF_INJECTED)
                || kb.flags.contains(LLKHF_LOWER_IL_INJECTED)
                || kb.dwExtraInfo == MENU_MASK_EXTRA_INFO;
            if !injected {
                let extended = kb.flags.contains(LLKHF_EXTENDED);
                let kind = match msg {
                    WM_KEYDOWN | WM_SYSKEYDOWN => RawInputKind::KeyDown {
                        vk: kb.vkCode as u16,
                        scan: kb.scanCode as u16,
                        extended,
                    },
                    _ => RawInputKind::KeyUp {
                        vk: kb.vkCode as u16,
                        scan: kb.scanCode as u16,
                        extended,
                    },
                };
                if let Some(tx) = RAW_EVENT_TX.get() {
                    let _ = tx.try_send(RawInputEvent {
                        kind,
                        injected: false,
                        timestamp_ms: kb.time,
                        extra_info: kb.dwExtraInfo,
                    });
                }
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

#[cfg(windows)]
unsafe extern "system" fn mouse_hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    record_hook_callback_now();
    if code >= 0 && HOOK_ACTIVE.load(Ordering::Relaxed) {
        let msg = wparam.0 as u32;
        // Fast-path skip WM_MOUSEMOVE before touching the hook struct.
        if msg != WM_MOUSEMOVE {
            let ms = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
            if let Some((vk, down)) = mouse_button_vk_and_direction(msg, ms.mouseData) {
                mark_seen(&HOOK_SEEN_DOWN, vk, down);
            }
            let injected = (ms.flags & (LLMHF_INJECTED | LLMHF_LOWER_IL_INJECTED)) != 0;
            if !injected {
                let kind = match msg {
                    WM_LBUTTONDOWN => Some(RawInputKind::MouseDown(MouseButton::Left)),
                    WM_RBUTTONDOWN => Some(RawInputKind::MouseDown(MouseButton::Right)),
                    WM_MBUTTONDOWN => Some(RawInputKind::MouseDown(MouseButton::Middle)),
                    WM_MBUTTONUP => Some(RawInputKind::MouseUp(MouseButton::Middle)),
                    WM_XBUTTONDOWN => {
                        xbutton_from_mouse_data(ms.mouseData).map(RawInputKind::MouseDown)
                    }
                    WM_XBUTTONUP => {
                        xbutton_from_mouse_data(ms.mouseData).map(RawInputKind::MouseUp)
                    }
                    _ => None,
                };
                if let Some(kind) = kind {
                    if let Some(tx) = RAW_EVENT_TX.get() {
                        let _ = tx.try_send(RawInputEvent {
                            kind,
                            injected: false,
                            timestamp_ms: ms.time,
                            extra_info: ms.dwExtraInfo,
                        });
                    }
                }
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

#[cfg(windows)]
#[inline]
fn xbutton_from_mouse_data(mouse_data: u32) -> Option<MouseButton> {
    match ((mouse_data >> 16) & 0xFFFF) as u16 {
        XBUTTON1 => Some(MouseButton::Side1),
        XBUTTON2 => Some(MouseButton::Side2),
        _ => None,
    }
}

/// Whether [`install_hooks_on_current_thread`] runs on a fresh thread or
/// replaces the hooks of a running thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InstallMode {
    /// First installation of a new hook thread.
    Initial,
    /// Replacement after `WM_APP_REINSTALL_HOOKS` or a watchdog report.
    Reinstall,
}

#[cfg(windows)]
fn install_hooks_on_current_thread(mode: InstallMode) -> Result<(), String> {
    // Remove handles left by a previous run first. On a fresh thread these
    // can only be stale handles of a thread that died without cleaning up,
    // so a failure to remove them is logged and ignored; while reinstalling
    // on the running thread the old hooks must go before new ones are set.
    if let Err(err) = remove_installed_hooks() {
        match mode {
            InstallMode::Initial => {
                tracing::warn!(error = %err, "A stale global input hook could not be removed");
            }
            InstallMode::Reinstall => {
                return Err(format!("the previous hooks could not be removed: {err}"));
            }
        }
    }

    // Ensure the monotonic clock origin is initialized before any hook callback
    // can fire, so hook procedures never contend on OnceLock initialization.
    let _ = liveness_now_ms();

    let kb = unsafe {
        SetWindowsHookExW(
            WH_KEYBOARD_LL,
            Some(keyboard_hook_proc),
            Some(HINSTANCE::default()),
            0,
        )
    }
    .map_err(|err| format!("SetWindowsHookExW(WH_KEYBOARD_LL) failed: {err}"))?;
    KEYBOARD_HOOK_RAW.store(kb.0 as isize, Ordering::SeqCst);

    let mouse = match unsafe {
        SetWindowsHookExW(
            WH_MOUSE_LL,
            Some(mouse_hook_proc),
            Some(HINSTANCE::default()),
            0,
        )
    } {
        Ok(handle) => handle,
        Err(err) => {
            let raw = KEYBOARD_HOOK_RAW.swap(0, Ordering::SeqCst);
            if raw != 0 {
                let _ = unsafe { UnhookWindowsHookEx(HHOOK(raw as *mut core::ffi::c_void)) };
            }
            return Err(format!("SetWindowsHookExW(WH_MOUSE_LL) failed: {err}"));
        }
    };
    MOUSE_HOOK_RAW.store(mouse.0 as isize, Ordering::SeqCst);
    HOOK_ACTIVE.store(true, Ordering::SeqCst);
    Ok(())
}

/// Manages the dedicated Win32 hook thread, the supervisor that restarts that
/// thread when it ends, the event worker thread, binding reloads, and
/// secondary input observers.
pub struct HotkeyManager {
    control_tx: Sender<ControlMsg>,
    observers: Arc<RwLock<Vec<Arc<dyn InputObserver>>>>,
    hook_thread: Arc<Mutex<Option<JoinHandle<()>>>>,
    worker_thread: Mutex<Option<JoinHandle<()>>>,
    supervisor_thread: Mutex<Option<JoinHandle<()>>>,
    /// Latest bindings; loaded again into the worker after every hook restart.
    current_bindings: Arc<Mutex<HotkeyConfig>>,
    shutting_down: Arc<AtomicBool>,
    stop_tx: Sender<()>,
}

impl HotkeyManager {
    /// Starts the global Win32 hook thread, its supervisor, and the event
    /// worker thread for a live Tauri application.
    pub fn start<R: Runtime>(app: AppHandle<R>, initial_hotkeys: HotkeyConfig) -> Arc<Self> {
        let (control_tx, control_rx) = crossbeam_channel::unbounded::<ControlMsg>();
        let (failure_tx, failure_rx) = crossbeam_channel::unbounded::<HookFailure>();
        let (stop_tx, stop_rx) = crossbeam_channel::unbounded::<()>();
        let observers: Arc<RwLock<Vec<Arc<dyn InputObserver>>>> = Arc::new(RwLock::new(Vec::new()));
        let current_bindings = Arc::new(Mutex::new(initial_hotkeys.clone()));
        let hook_thread: Arc<Mutex<Option<JoinHandle<()>>>> = Arc::new(Mutex::new(None));
        let shutting_down = Arc::new(AtomicBool::new(false));

        let raw_rx = init_raw_channel();

        let worker_observers = Arc::clone(&observers);
        let worker_app = app.clone();
        let worker_handle = thread::Builder::new()
            .name(HOTKEY_WORKER_THREAD_NAME.to_string())
            .spawn(move || {
                run_worker_loop(
                    worker_app,
                    initial_hotkeys,
                    raw_rx,
                    control_rx,
                    worker_observers,
                    failure_tx,
                );
            })
            .ok();

        #[cfg(windows)]
        let (exit_tx, exit_rx) = crossbeam_channel::unbounded::<HookExitReport>();
        #[cfg(windows)]
        let initial_generation = match spawn_hook_thread(exit_tx.clone()) {
            Ok((generation, handle)) => {
                if let Ok(mut slot) = hook_thread.lock() {
                    *slot = Some(handle);
                }
                generation
            }
            Err(err) => {
                tracing::error!(
                    error = %err,
                    "Could not start the global input hook thread"
                );
                // Reported to the supervisor like a failed installation, so
                // the start is retried within the restart limit.
                let generation = HOOK_GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
                let _ = exit_tx.send(HookExitReport {
                    generation,
                    reason: HookExitReason::InstallFailed(format!(
                        "thread could not be spawned: {err}"
                    )),
                });
                generation
            }
        };

        #[cfg(not(windows))]
        let initial_generation: u64 = 0;

        let shared = Arc::new(SupervisorShared {
            hook_thread: Arc::clone(&hook_thread),
            control_tx: control_tx.clone(),
            current_bindings: Arc::clone(&current_bindings),
            shutting_down: Arc::clone(&shutting_down),
        });

        #[cfg(windows)]
        let supervisor_handle = thread::Builder::new()
            .name(HOOK_SUPERVISOR_THREAD_NAME.to_string())
            .spawn({
                let shared = Arc::clone(&shared);
                let exit_tx = exit_tx.clone();
                move || {
                    run_hook_supervisor(
                        shared,
                        initial_generation,
                        exit_tx,
                        exit_rx,
                        failure_rx,
                        stop_rx,
                    )
                }
            })
            .ok();

        #[cfg(not(windows))]
        let supervisor_handle: Option<JoinHandle<()>> = None;
        #[cfg(not(windows))]
        let _ = (&shared, failure_rx, stop_rx, initial_generation);

        Arc::new(Self {
            control_tx,
            observers,
            hook_thread,
            worker_thread: Mutex::new(worker_handle),
            supervisor_thread: Mutex::new(supervisor_handle),
            current_bindings,
            shutting_down,
            stop_tx,
        })
    }

    /// Reloads active hotkey bindings after settings change. The bindings are
    /// kept here as well, so they are loaded again after a hook restart.
    pub fn reload_bindings(&self, config: HotkeyConfig) {
        match self.current_bindings.lock() {
            Ok(mut guard) => *guard = config.clone(),
            Err(poisoned) => *poisoned.into_inner() = config.clone(),
        }
        let _ = self.control_tx.send(ControlMsg::ReloadBindings(config));
    }

    /// Clears transient chord state (e.g., when entering/exiting capture or
    /// onboarding mode).
    pub fn reset_state(&self) {
        let _ = self.control_tx.send(ControlMsg::ResetState);
    }

    /// Asks the Win32 hook thread to reinstall both low-level hooks (N2 recovery).
    pub fn reinstall_hooks(&self) {
        #[cfg(windows)]
        {
            let tid = HOOK_THREAD_ID.load(Ordering::SeqCst);
            if tid != 0 {
                let _ = unsafe {
                    PostThreadMessageW(tid, WM_APP_REINSTALL_HOOKS, WPARAM(0), LPARAM(0))
                };
            }
        }
        self.reset_state();
    }

    /// Registers a secondary observer for global keyboard/mouse activity
    /// (extension seam for R42 typing hint and R43 post-paste hot-word edits).
    pub fn add_observer(&self, observer: Arc<dyn InputObserver>) {
        match self.observers.write() {
            Ok(mut guard) => guard.push(observer),
            Err(poisoned) => poisoned.into_inner().push(observer),
        }
    }

    /// Hook thread restarts used up so far in this process (0 when the thread
    /// never ended unexpectedly).
    pub fn restarts_used(&self) -> u32 {
        RESTARTS_USED.load(Ordering::SeqCst)
    }

    /// Unhooks OS hooks and shuts down the hook thread, its supervisor, and
    /// the worker thread. Each thread is waited for at most its timeout, so an
    /// exit or restart path can never hang on a thread that is stuck or is the
    /// caller itself.
    pub fn shutdown(&self) -> bool {
        self.shutting_down.store(true, Ordering::SeqCst);
        uninstall_hooks_now(HookTeardownReason::Shutdown);
        let _ = self.control_tx.send(ControlMsg::Shutdown);
        let _ = self.stop_tx.send(());

        let hook_stopped = join_bounded(&self.hook_thread, HOOK_THREAD_EXIT_TIMEOUT);
        let worker_stopped = join_bounded(&self.worker_thread, WORKER_THREAD_EXIT_TIMEOUT);
        let supervisor_stopped = join_bounded(&self.supervisor_thread, SUPERVISOR_EXIT_TIMEOUT);
        // A hook thread started during the shutdown window is told to stop
        // as well; its hooks are removed here in any case.
        uninstall_hooks_now(HookTeardownReason::Shutdown);
        hook_stopped && worker_stopped && supervisor_stopped
    }
}

/// Upper bound on the wait for the Win32 hook thread to leave its message loop.
const HOOK_THREAD_EXIT_TIMEOUT: Duration = Duration::from_millis(1500);
/// Upper bound on the wait for the worker thread to drain pending actions.
const WORKER_THREAD_EXIT_TIMEOUT: Duration = Duration::from_millis(1500);
/// Upper bound on the wait for the supervisor to handle the final exit report.
const SUPERVISOR_EXIT_TIMEOUT: Duration = Duration::from_millis(1500);
/// Pause between two checks of a thread's state.
const JOIN_POLL_INTERVAL: Duration = Duration::from_millis(5);

/// Takes the handle out of `slot` and joins its thread when that thread ends
/// within `timeout`. Returns `false` when it is still running; the handle is
/// then dropped without joining, and process exit ends the thread.
fn join_bounded(slot: &Mutex<Option<JoinHandle<()>>>, timeout: Duration) -> bool {
    let handle = match slot.lock() {
        Ok(mut guard) => guard.take(),
        Err(poisoned) => poisoned.into_inner().take(),
    };
    match handle {
        None => true,
        Some(handle) => {
            if wait_for_finish(&handle, timeout, thread::sleep) {
                let _ = handle.join();
                true
            } else {
                false
            }
        }
    }
}

/// Waits until `handle` reports its thread finished or `timeout` passes.
/// `sleep` is injected so the decision can be tested without real waiting.
fn wait_for_finish(
    handle: &JoinHandle<()>,
    timeout: Duration,
    mut sleep: impl FnMut(Duration),
) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if handle.is_finished() {
            return true;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return handle.is_finished();
        }
        sleep(JOIN_POLL_INTERVAL.min(remaining));
    }
}

impl Drop for HotkeyManager {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(windows)]
fn init_raw_channel() -> Receiver<RawInputEvent> {
    let (tx, rx) = crossbeam_channel::bounded(RAW_EVENT_CHANNEL_CAPACITY);
    if RAW_EVENT_TX.set(tx).is_err() {
        tracing::warn!("Global hotkey raw-event sender was already initialized");
    }
    rx
}

#[cfg(not(windows))]
fn init_raw_channel() -> Receiver<RawInputEvent> {
    let (_tx, rx) = crossbeam_channel::bounded(RAW_EVENT_CHANNEL_CAPACITY);
    rx
}

#[cfg(windows)]
fn run_win32_hook_thread(generation: u64, report_tx: Sender<HookExitReport>) {
    // The body owns the message loop; a panic in it ends the thread here and
    // is reported like every other end, so the supervisor starts a new thread.
    // (A panic inside an `extern "system"` hook procedure cannot be caught
    // and aborts the process; nothing can be done about that here.)
    let reason = match catch_unwind(AssertUnwindSafe(hook_thread_body)) {
        Ok(reason) => reason,
        Err(payload) => {
            HOOK_ACTIVE.store(false, Ordering::SeqCst);
            let _ = remove_installed_hooks();
            HookExitReason::Panicked(panic_payload_text(payload.as_ref()))
        }
    };
    if reason != HookExitReason::Quit {
        tracing::warn!(
            generation,
            reason = %reason,
            "Global input hook thread ended unexpectedly"
        );
    }
    let _ = report_tx.send(HookExitReport { generation, reason });
}

/// Message text of a panic payload (`&str`, `String`, or anything else).
fn panic_payload_text(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(text) = payload.downcast_ref::<&str>() {
        (*text).to_string()
    } else if let Some(text) = payload.downcast_ref::<String>() {
        text.clone()
    } else {
        "non-string panic payload".to_string()
    }
}

/// Installs both low-level hooks on the calling thread and runs its message
/// loop until `WM_QUIT` arrives or the hooks cannot be (re)installed.
#[cfg(windows)]
fn hook_thread_body() -> HookExitReason {
    let tid = unsafe { GetCurrentThreadId() };
    HOOK_THREAD_ID.store(tid, Ordering::SeqCst);

    if let Err(err) = install_hooks_on_current_thread(InstallMode::Initial) {
        tracing::error!(error = %err, "Failed to install global input hooks");
        HOOK_THREAD_ID.store(0, Ordering::SeqCst);
        return HookExitReason::InstallFailed(err);
    }
    tracing::info!(
        thread_id = tid,
        "Installed WH_KEYBOARD_LL and WH_MOUSE_LL hooks"
    );

    let outcome = hook_message_loop();

    HOOK_ACTIVE.store(false, Ordering::SeqCst);
    if let Err(err) = remove_installed_hooks() {
        tracing::warn!(
            error = %err,
            "UnhookWindowsHookEx failed while the hook thread was stopping"
        );
    }
    HOOK_THREAD_ID
        .compare_exchange(tid, 0, Ordering::SeqCst, Ordering::SeqCst)
        .ok();
    if outcome == HookExitReason::Quit {
        tracing::info!("Uninstalled global input hooks");
    }
    outcome
}

/// Runs the hook thread's message loop until `WM_QUIT` arrives, `GetMessageW`
/// fails, or the hooks cannot be reinstalled.
#[cfg(windows)]
fn hook_message_loop() -> HookExitReason {
    let mut msg = MSG::default();
    loop {
        let status = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        // GetMessageW returns -1 on failure and 0 for WM_QUIT.
        if status.0 == -1 {
            return HookExitReason::MessageLoopFailed;
        }
        if status.0 == 0 {
            return HookExitReason::Quit;
        }
        if msg.message == WM_APP_REINSTALL_HOOKS {
            match install_hooks_on_current_thread(InstallMode::Reinstall) {
                Ok(()) => tracing::info!("Reinstalled global input hooks"),
                Err(err) => {
                    // Going on without hooks would silently disable every
                    // hotkey: end the thread so the supervisor starts a new one
                    // (counted against the per-process restart limit).
                    tracing::error!(
                        error = %err,
                        "Failed to reinstall the global input hooks; the hook thread restarts"
                    );
                    return HookExitReason::ReinstallFailed(err);
                }
            }
            continue;
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// Starts the hook thread and returns its run number. The run number is
/// taken before the thread starts, so the worker's failure reports can name it.
#[cfg(windows)]
fn spawn_hook_thread(report_tx: Sender<HookExitReport>) -> std::io::Result<(u64, JoinHandle<()>)> {
    let generation = HOOK_GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    let handle = thread::Builder::new()
        .name(HOOK_THREAD_NAME.to_string())
        .spawn(move || run_win32_hook_thread(generation, report_tx))?;
    Ok((generation, handle))
}

/// State the hook supervisor shares with [`HotkeyManager`].
struct SupervisorShared {
    hook_thread: Arc<Mutex<Option<JoinHandle<()>>>>,
    control_tx: Sender<ControlMsg>,
    /// Bindings to load into the worker after a restarted hook thread is up.
    current_bindings: Arc<Mutex<HotkeyConfig>>,
    shutting_down: Arc<AtomicBool>,
}

/// Spawns a fresh hook thread, stores its join handle, updates
/// `current_generation`, and tells the worker to reload bindings and resume
/// liveness monitoring from a fresh baseline.
#[cfg(windows)]
fn start_restarted_hook_thread(
    shared: &Arc<SupervisorShared>,
    exit_tx: &Sender<HookExitReport>,
    current_generation: &mut u64,
) {
    match spawn_hook_thread(exit_tx.clone()) {
        Ok((generation, handle)) => {
            *current_generation = generation;
            if let Ok(mut slot) = shared.hook_thread.lock() {
                *slot = Some(handle);
            }
            // The worker keeps running across the restart: load the current
            // bindings, drop stale chord state, and resume the watchdog from
            // a fresh baseline.
            let bindings = shared
                .current_bindings
                .lock()
                .map(|guard| guard.clone())
                .unwrap_or_default();
            let _ = shared.control_tx.send(ControlMsg::ReloadBindings(bindings));
            let _ = shared.control_tx.send(ControlMsg::HooksRestarted);
        }
        Err(err) => {
            tracing::error!(
                error = %err,
                "Could not start the global input hook thread"
            );
            let generation = HOOK_GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
            let _ = exit_tx.send(HookExitReport {
                generation,
                reason: HookExitReason::InstallFailed(format!(
                    "thread could not be spawned: {err}"
                )),
            });
            *current_generation = generation;
        }
    }
}

/// Waits for `delay` before a backoff retry, returning `false` immediately if
/// `stop_rx` signals or disconnects, `failure_rx`/`exit_rx` disconnects, or
/// `shutting_down` / `disabled_by_worker_panic` is set. Stale messages arriving
/// on `failure_rx` or `exit_rx` during the pause are drained without extending
/// the deadline.
fn wait_for_retry_backoff(
    delay: Duration,
    stop_rx: &Receiver<()>,
    failure_rx: &Receiver<HookFailure>,
    exit_rx: &Receiver<HookExitReport>,
    shutting_down: &AtomicBool,
    disabled_by_worker_panic: &AtomicBool,
) -> bool {
    let deadline = Instant::now() + delay;
    loop {
        if shutting_down.load(Ordering::SeqCst) || disabled_by_worker_panic.load(Ordering::SeqCst) {
            return false;
        }
        match stop_rx.try_recv() {
            Ok(()) | Err(TryRecvError::Disconnected) => return false,
            Err(TryRecvError::Empty) => {}
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return true;
        }
        crossbeam_channel::select! {
            recv(stop_rx) -> _ => return false,
            recv(failure_rx) -> msg => {
                if msg.is_err() {
                    return false;
                }
            }
            recv(exit_rx) -> msg => {
                if msg.is_err() {
                    return false;
                }
            }
            default(remaining) => {
                let stopped = matches!(
                    stop_rx.try_recv(),
                    Ok(()) | Err(TryRecvError::Disconnected)
                );
                return !stopped
                    && !shutting_down.load(Ordering::SeqCst)
                    && !disabled_by_worker_panic.load(Ordering::SeqCst);
            }
        }
    }
}

/// Restarts the hook thread whenever it ends. Up to [`MAX_HOOK_RESTARTS`]
/// immediate restarts run per cycle; once the budget is exhausted, liveness
/// monitoring pauses and the supervisor retries with increasing backoff
/// ([`HOOK_RETRY_BACKOFF_SECS`]), resetting the budget on each retry without
/// an upper bound. Shutdown and worker-thread panic stop supervision
/// permanently.
#[cfg(windows)]
fn run_hook_supervisor(
    shared: Arc<SupervisorShared>,
    mut current_generation: u64,
    exit_tx: Sender<HookExitReport>,
    exit_rx: Receiver<HookExitReport>,
    failure_rx: Receiver<HookFailure>,
    stop_rx: Receiver<()>,
) {
    let budget = RestartBudget::new(&RESTARTS_USED, MAX_HOOK_RESTARTS);
    let mut backoff_retries: u32 = 0;

    loop {
        let reason = crossbeam_channel::select! {
            recv(stop_rx) -> _ => return,
            recv(exit_rx) -> report => match report {
                Ok(report) if report_is_current(report.generation, current_generation) => report.reason,
                // A report of a replaced thread run, or no hook thread was ever started.
                Ok(_) => continue,
                Err(_) => return,
            },
            recv(failure_rx) -> report => {
                let Ok(failure) = report else {
                    // The worker thread is gone: its failure reports cannot arrive any more.
                    return;
                };
                if !report_is_current(failure.generation, current_generation) {
                    tracing::debug!(
                        generation = failure.generation,
                        current_generation,
                        "Ignoring a hook failure report of a replaced thread"
                    );
                    continue;
                }
                if shared.shutting_down.load(Ordering::SeqCst) {
                    return;
                }
                let unseen_vks = format_vk_hex_list(&failure.unseen_vks);
                let ms_since_last_callback =
                    format_last_callback_age_ms(failure.ms_since_last_callback);
                tracing::warn!(
                    unseen_presses = failure.unseen_presses,
                    unseen_vks = %unseen_vks,
                    ms_since_last_callback = %ms_since_last_callback,
                    generation = failure.generation,
                    "The global input hooks no longer receive key presses; restarting the hook thread"
                );
                uninstall_hooks_now(HookTeardownReason::Restart);
                // Wait for this thread to report its end, so it is gone
                // before the replacement installs its hooks.
                match exit_rx.recv_timeout(HOOK_THREAD_EXIT_TIMEOUT) {
                    Ok(report) if report_is_current(report.generation, current_generation) => {
                        report.reason
                    }
                    Ok(_) => continue,
                    Err(_) => HookExitReason::Quit,
                }
            }
        };

        let flags = HookLifecycleFlags {
            shutting_down: shared.shutting_down.load(Ordering::SeqCst),
            disabled_by_worker_panic: HOOKS_DISABLED_BY_WORKER_PANIC.load(Ordering::SeqCst),
        };
        match decide_after_hook_exit(&reason, flags, &budget) {
            RestartDecision::Restart { attempt, .. } => {
                tracing::warn!(
                    attempt,
                    max = MAX_HOOK_RESTARTS,
                    reason = %reason,
                    "Restarting the global input hook thread"
                );
                start_restarted_hook_thread(&shared, &exit_tx, &mut current_generation);
            }
            RestartDecision::GiveUp { cause, attempts } => {
                let _ = shared.control_tx.send(ControlMsg::HooksPaused);
                match decide_after_give_up(cause, flags, backoff_retries) {
                    RecoveryDecision::Stop {
                        cause: GiveUpCause::ShuttingDown,
                    } => {
                        tracing::debug!(
                            attempts,
                            reason = %reason,
                            "Hook supervisor stopping because the application is shutting down"
                        );
                        return;
                    }
                    RecoveryDecision::Stop { cause } => {
                        tracing::error!(
                            cause = ?cause,
                            attempts,
                            reason = %reason,
                            "Global hotkeys are unavailable until the app is restarted; the application keeps running"
                        );
                        return;
                    }
                    RecoveryDecision::RetryAfter {
                        retry_attempt,
                        delay,
                    } => {
                        tracing::warn!(
                            cause = ?cause,
                            attempts,
                            retry = retry_attempt,
                            backoff_secs = delay.as_secs(),
                            reason = %reason,
                            "Global hotkey restart budget exhausted; pausing liveness watch and retrying after backoff"
                        );
                        if !wait_for_retry_backoff(
                            delay,
                            &stop_rx,
                            &failure_rx,
                            &exit_rx,
                            &shared.shutting_down,
                            &HOOKS_DISABLED_BY_WORKER_PANIC,
                        ) {
                            return;
                        }
                        let retry_flags = HookLifecycleFlags {
                            shutting_down: shared.shutting_down.load(Ordering::SeqCst),
                            disabled_by_worker_panic: HOOKS_DISABLED_BY_WORKER_PANIC
                                .load(Ordering::SeqCst),
                        };
                        if !prepare_backoff_retry(retry_flags, &budget) {
                            return;
                        }
                        backoff_retries = retry_attempt;
                        tracing::info!(
                            retry = retry_attempt,
                            backoff_secs = delay.as_secs(),
                            "Retrying global input hook installation after backoff"
                        );
                        start_restarted_hook_thread(&shared, &exit_tx, &mut current_generation);
                    }
                }
            }
        }
    }
}

fn read_hook_context<R: Runtime>(app: &AppHandle<R>) -> HookContext {
    let state = app.state::<AppState>();
    let phase = state.dictation_snapshot().phase;
    let recording_active = matches!(
        phase,
        DictationPhase::Connecting | DictationPhase::Recording | DictationPhase::Reconnecting
    );
    HookContext {
        capturing: state.is_hotkey_capturing(),
        onboarding: state.is_onboarding_active(),
        recording_active,
        session_busy: state.dictation.is_busy(),
    }
}

fn dispatch_actions<R: Runtime>(app: &AppHandle<R>, actions: Vec<HotkeyAction>) {
    for action in actions {
        match action {
            HotkeyAction::InjectMenuMask => {
                inject_menu_mask_key();
            }
            HotkeyAction::Warmup(mode) => {
                dictation::warmup_from_external(app, mode);
            }
            HotkeyAction::CancelWarmup => {
                dictation::cancel_warmup_from_external(app);
            }
            HotkeyAction::TriggerToggle { mode, source: _ } => {
                dictation::toggle_from_external(app, mode);
            }
            HotkeyAction::CancelRecording => {
                dictation::cancel_from_external(app);
            }
            HotkeyAction::Captured(keys) => {
                let payload = HotkeyCapturedPayload { keys };
                if let Err(err) = app.emit_to(WINDOW_SETTINGS, EVENT_HOTKEY_CAPTURED, payload) {
                    tracing::warn!(error = %err, "Failed to emit hotkey:captured to settings window");
                }
            }
        }
    }
}

fn fan_out_observed(observers: &Arc<RwLock<Vec<Arc<dyn InputObserver>>>>, observed: ObservedInput) {
    let snapshot: Vec<Arc<dyn InputObserver>> = match observers.read() {
        Ok(guard) => guard.clone(),
        Err(poisoned) => poisoned.into_inner().clone(),
    };
    for observer in snapshot {
        observer.on_input(observed);
    }
}

fn run_worker_loop<R: Runtime>(
    app: AppHandle<R>,
    initial_hotkeys: HotkeyConfig,
    raw_rx: Receiver<RawInputEvent>,
    control_rx: Receiver<ControlMsg>,
    observers: Arc<RwLock<Vec<Arc<dyn InputObserver>>>>,
    failure_tx: Sender<HookFailure>,
) {
    let mut engine = HotkeyEngine::new(&initial_hotkeys);
    let mut liveness = HookLivenessWatchdog::new();

    loop {
        // Drain control messages promptly before processing raw input.
        loop {
            match control_rx.try_recv() {
                Ok(ControlMsg::ReloadBindings(cfg)) => {
                    let actions = engine.reload_bindings(&cfg);
                    dispatch_actions(&app, actions);
                }
                Ok(ControlMsg::ResetState) => {
                    let actions = engine.reset_state();
                    dispatch_actions(&app, actions);
                }
                Ok(ControlMsg::HooksRestarted) => {
                    let actions = engine.reset_state();
                    dispatch_actions(&app, actions);
                    liveness.resume();
                }
                Ok(ControlMsg::HooksPaused) => {
                    let actions = engine.reset_state();
                    dispatch_actions(&app, actions);
                    liveness.pause();
                }
                Ok(ControlMsg::Shutdown) => {
                    let actions = engine.reset_state();
                    dispatch_actions(&app, actions);
                    return;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return,
            }
        }

        let wait_timeout = if engine.has_pressed_keys() {
            #[cfg(windows)]
            {
                STUCK_KEY_RECONCILE_INTERVAL
            }
            #[cfg(not(windows))]
            {
                Duration::from_millis(250)
            }
        } else {
            Duration::from_millis(100)
        };

        crossbeam_channel::select! {
            recv(control_rx) -> msg => {
                match msg {
                    Ok(ControlMsg::ReloadBindings(cfg)) => {
                        let actions = engine.reload_bindings(&cfg);
                        dispatch_actions(&app, actions);
                    }
                    Ok(ControlMsg::ResetState) => {
                        let actions = engine.reset_state();
                        dispatch_actions(&app, actions);
                    }
                    Ok(ControlMsg::HooksRestarted) => {
                        let actions = engine.reset_state();
                        dispatch_actions(&app, actions);
                        liveness.resume();
                    }
                    Ok(ControlMsg::HooksPaused) => {
                        let actions = engine.reset_state();
                        dispatch_actions(&app, actions);
                        liveness.pause();
                    }
                    Ok(ControlMsg::Shutdown) | Err(_) => {
                        let actions = engine.reset_state();
                        dispatch_actions(&app, actions);
                        return;
                    }
                }
            }
            recv(raw_rx) -> msg => {
                let Ok(event) = msg else {
                    return;
                };
                let ctx = read_hook_context(&app);
                let (actions, observed) = engine.handle_event(event, ctx);
                dispatch_actions(&app, actions);
                if let Some(obs) = observed {
                    fan_out_observed(&observers, obs);
                }
            }
            default(wait_timeout) => {
                #[cfg(windows)]
                {
                    if engine.has_pressed_keys() {
                        let actions = engine.retain_still_pressed(|name| {
                            canonical_key_to_vk(name)
                                .map(|vk_code| (unsafe { GetAsyncKeyState(i32::from(vk_code)) } as u16 & 0x8000) != 0)
                                .unwrap_or(false)
                        });
                        dispatch_actions(&app, actions);
                    }
                    if HOOK_ACTIVE.load(Ordering::Relaxed) {
                        let last_callback_ms = last_hook_callback_ms();
                        let now_ms = liveness_now_ms();
                        if let Some(report) = liveness.observe(
                            now_ms,
                            last_callback_ms,
                            |vk: u16| unsafe { GetAsyncKeyState(i32::from(vk)) } as u16 & 0x8000 != 0,
                            |vk: u16| is_seen(&HOOK_SEEN_DOWN, vk),
                        ) {
                            let generation = current_hook_generation();
                            let unseen_vks = format_vk_hex_list(&report.unseen_vks);
                            let ms_since_last_callback =
                                format_last_callback_age_ms(report.ms_since_last_callback);
                            tracing::warn!(
                                unseen_presses = report.unseen_presses,
                                unseen_vks = %unseen_vks,
                                ms_since_last_callback = %ms_since_last_callback,
                                generation,
                                "The global input hooks no longer receive key presses"
                            );
                            let _ = failure_tx.send(HookFailure {
                                generation,
                                unseen_presses: report.unseen_presses,
                                unseen_vks: report.unseen_vks,
                                ms_since_last_callback: report.ms_since_last_callback,
                            });
                        }
                    }
                }
            }
        }
    }
}

/// Monotonic milliseconds for the liveness watchdog's evidence window.
#[cfg(windows)]
fn liveness_now_ms() -> u64 {
    static ORIGIN: OnceLock<Instant> = OnceLock::new();
    ORIGIN.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/* -------------------------------------------------------------------------- */
/* Unit tests (pure logic, zero OS hooks installed)                           */
/* -------------------------------------------------------------------------- */

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex as StdMutex;

    fn default_config() -> HotkeyConfig {
        HotkeyConfig::default()
    }

    fn key_down(vk_code: u16) -> RawInputEvent {
        RawInputEvent {
            kind: RawInputKind::KeyDown {
                vk: vk_code,
                scan: 0,
                extended: matches!(
                    vk_code,
                    vk::RMENU | vk::RCONTROL | vk::INSERT | vk::DELETE | vk::HOME | vk::END
                ),
            },
            injected: false,
            timestamp_ms: 100,
            extra_info: 0,
        }
    }

    fn key_up(vk_code: u16) -> RawInputEvent {
        RawInputEvent {
            kind: RawInputKind::KeyUp {
                vk: vk_code,
                scan: 0,
                extended: matches!(
                    vk_code,
                    vk::RMENU | vk::RCONTROL | vk::INSERT | vk::DELETE | vk::HOME | vk::END
                ),
            },
            injected: false,
            timestamp_ms: 150,
            extra_info: 0,
        }
    }

    fn mouse_down(button: MouseButton) -> RawInputEvent {
        RawInputEvent {
            kind: RawInputKind::MouseDown(button),
            injected: false,
            timestamp_ms: 200,
            extra_info: 0,
        }
    }

    fn mouse_up(button: MouseButton) -> RawInputEvent {
        RawInputEvent {
            kind: RawInputKind::MouseUp(button),
            injected: false,
            timestamp_ms: 240,
            extra_info: 0,
        }
    }

    #[test]
    fn lone_right_alt_tap_warms_up_masks_and_toggles() {
        let mut engine = HotkeyEngine::new(&default_config());
        let idle = HookContext::default();

        let (down_actions, _) = engine.handle_event(key_down(vk::RMENU), idle);
        assert_eq!(
            down_actions,
            vec![
                HotkeyAction::InjectMenuMask,
                HotkeyAction::Warmup(Mode::Dictate),
            ]
        );

        let (up_actions, _) = engine.handle_event(key_up(vk::RMENU), idle);
        assert_eq!(
            up_actions,
            vec![HotkeyAction::TriggerToggle {
                mode: Mode::Dictate,
                source: DictationSource::Hotkey,
            }]
        );
    }

    #[test]
    fn lone_right_alt_cancelled_by_alt_tab_or_unbound_mouse_click() {
        let mut engine = HotkeyEngine::new(&default_config());
        let idle = HookContext::default();

        // Alt + Tab
        let (a1, _) = engine.handle_event(key_down(vk::RMENU), idle);
        assert!(a1.contains(&HotkeyAction::Warmup(Mode::Dictate)));

        let (a2, _) = engine.handle_event(key_down(vk::TAB), idle);
        assert_eq!(a2, vec![HotkeyAction::CancelWarmup]);

        assert!(engine.handle_event(key_up(vk::TAB), idle).0.is_empty());
        assert!(engine.handle_event(key_up(vk::RMENU), idle).0.is_empty());

        // RightAlt + LeftClick
        let (b1, _) = engine.handle_event(key_down(vk::RMENU), idle);
        assert!(b1.contains(&HotkeyAction::Warmup(Mode::Dictate)));

        let (b2, _) = engine.handle_event(mouse_down(MouseButton::Left), idle);
        assert_eq!(b2, vec![HotkeyAction::CancelWarmup]);

        assert!(engine.handle_event(key_up(vk::RMENU), idle).0.is_empty());
    }

    #[test]
    fn combo_triggers_in_either_press_order_without_firing_lone_modifier_subset() {
        let mut engine = HotkeyEngine::new(&default_config());
        let idle = HookContext::default();

        // Order 1: RightAlt -> RightShift -> release RightShift -> release RightAlt
        let (a1, _) = engine.handle_event(key_down(vk::RMENU), idle);
        assert_eq!(
            a1,
            vec![
                HotkeyAction::InjectMenuMask,
                HotkeyAction::Warmup(Mode::Dictate),
            ]
        );
        let (a2, _) = engine.handle_event(key_down(vk::RSHIFT), idle);
        // Menu mask was already sent once for this chord; warm-up upgrades to Translate.
        assert_eq!(a2, vec![HotkeyAction::Warmup(Mode::Translate)]);

        let (a3, _) = engine.handle_event(key_up(vk::RSHIFT), idle);
        assert_eq!(
            a3,
            vec![HotkeyAction::TriggerToggle {
                mode: Mode::Translate,
                source: DictationSource::Hotkey,
            }]
        );
        // Releasing RightAlt must NOT trigger Dictate!
        assert!(engine.handle_event(key_up(vk::RMENU), idle).0.is_empty());

        // Order 2: RightShift -> RightAlt -> release RightAlt -> release RightShift
        assert!(engine.handle_event(key_down(vk::RSHIFT), idle).0.is_empty());
        let (b2, _) = engine.handle_event(key_down(vk::RMENU), idle);
        assert_eq!(
            b2,
            vec![
                HotkeyAction::InjectMenuMask,
                HotkeyAction::Warmup(Mode::Translate),
            ]
        );
        let (b3, _) = engine.handle_event(key_up(vk::RMENU), idle);
        assert_eq!(
            b3,
            vec![HotkeyAction::TriggerToggle {
                mode: Mode::Translate,
                source: DictationSource::Hotkey,
            }]
        );
        assert!(engine.handle_event(key_up(vk::RSHIFT), idle).0.is_empty());
    }

    #[test]
    fn mouse_button_combo_and_repeated_click_while_holding_modifier() {
        let cfg = HotkeyConfig {
            dictate: vec![vec!["LeftCtrl".to_string(), "MouseSide1".to_string()]],
            translate: vec![vec!["MouseMiddle".to_string()]],
        };
        let mut engine = HotkeyEngine::new(&cfg);
        let idle = HookContext::default();
        let recording = HookContext {
            recording_active: true,
            session_busy: true,
            ..Default::default()
        };

        // Hold LeftCtrl, click MouseSide1 to start
        assert!(engine
            .handle_event(key_down(vk::LCONTROL), idle)
            .0
            .is_empty());
        assert_eq!(
            engine.handle_event(mouse_down(MouseButton::Side1), idle).0,
            vec![HotkeyAction::Warmup(Mode::Dictate)]
        );
        assert_eq!(
            engine.handle_event(mouse_up(MouseButton::Side1), idle).0,
            vec![HotkeyAction::TriggerToggle {
                mode: Mode::Dictate,
                source: DictationSource::Hotkey,
            }]
        );

        // Keep holding LeftCtrl, click MouseSide1 again while recording to stop
        assert!(engine
            .handle_event(mouse_down(MouseButton::Side1), recording)
            .0
            .is_empty());
        assert_eq!(
            engine
                .handle_event(mouse_up(MouseButton::Side1), recording)
                .0,
            vec![HotkeyAction::TriggerToggle {
                mode: Mode::Dictate,
                source: DictationSource::Hotkey,
            }]
        );
        // Release LeftCtrl -> nothing extra fires
        assert!(engine.handle_event(key_up(vk::LCONTROL), idle).0.is_empty());

        // Standalone MouseMiddle
        assert_eq!(
            engine.handle_event(mouse_down(MouseButton::Middle), idle).0,
            vec![HotkeyAction::Warmup(Mode::Translate)]
        );
        assert_eq!(
            engine.handle_event(mouse_up(MouseButton::Middle), idle).0,
            vec![HotkeyAction::TriggerToggle {
                mode: Mode::Translate,
                source: DictationSource::Hotkey,
            }]
        );
    }

    #[test]
    fn altgr_stays_completely_transparent() {
        let mut engine = HotkeyEngine::new(&default_config());
        let idle = HookContext::default();

        // Standard Windows AltGr sequence: LControl down -> RMenu down -> KeyQ -> up
        assert!(engine
            .handle_event(key_down(vk::LCONTROL), idle)
            .0
            .is_empty());
        assert!(engine.handle_event(key_down(vk::RMENU), idle).0.is_empty());
        assert!(engine.handle_event(key_down(vk::KEY_A), idle).0.is_empty());
        assert!(engine.handle_event(key_up(vk::KEY_A), idle).0.is_empty());
        assert!(engine.handle_event(key_up(vk::LCONTROL), idle).0.is_empty());
        assert!(engine.handle_event(key_up(vk::RMENU), idle).0.is_empty());

        // Reverse order (RMenu arrives first, then LControl): cancels warm-up and never triggers
        let (a1, _) = engine.handle_event(key_down(vk::RMENU), idle);
        assert!(a1.contains(&HotkeyAction::Warmup(Mode::Dictate)));
        let (a2, _) = engine.handle_event(key_down(vk::LCONTROL), idle);
        assert_eq!(a2, vec![HotkeyAction::CancelWarmup]);
        assert!(engine.handle_event(key_up(vk::LCONTROL), idle).0.is_empty());
        assert!(engine.handle_event(key_up(vk::RMENU), idle).0.is_empty());
    }

    #[test]
    fn auto_repeat_is_ignored_for_matching_and_flagged_for_observers() {
        let mut engine = HotkeyEngine::new(&default_config());
        let idle = HookContext::default();

        let (a1, obs1) = engine.handle_event(key_down(vk::RMENU), idle);
        assert_eq!(a1.len(), 2);
        assert!(matches!(
            obs1,
            Some(ObservedInput::KeyDown {
                is_repeat: false,
                ..
            })
        ));

        // Auto-repeat while RightAlt is held: no duplicate warmup or menu mask
        let (a2, obs2) = engine.handle_event(key_down(vk::RMENU), idle);
        assert!(a2.is_empty());
        assert!(matches!(
            obs2,
            Some(ObservedInput::KeyDown {
                is_repeat: true,
                ..
            })
        ));

        // Releasing still triggers once
        let (a3, _) = engine.handle_event(key_up(vk::RMENU), idle);
        assert_eq!(
            a3,
            vec![HotkeyAction::TriggerToggle {
                mode: Mode::Dictate,
                source: DictationSource::Hotkey,
            }]
        );
    }

    #[test]
    fn escape_cancels_recording_only_when_recording_and_without_modifiers() {
        let mut engine = HotkeyEngine::new(&default_config());
        let idle = HookContext::default();
        let recording = HookContext {
            recording_active: true,
            session_busy: true,
            ..Default::default()
        };

        // Idle: Escape does nothing
        assert!(engine.handle_event(key_down(vk::ESCAPE), idle).0.is_empty());

        // Recording + plain Escape -> CancelRecording
        assert_eq!(
            engine.handle_event(key_down(vk::ESCAPE), recording).0,
            vec![HotkeyAction::CancelRecording]
        );
        assert!(engine
            .handle_event(key_up(vk::ESCAPE), recording)
            .0
            .is_empty());

        // Recording + Ctrl+Shift+Escape (Task Manager): must NOT cancel
        assert!(engine
            .handle_event(key_down(vk::LCONTROL), recording)
            .0
            .is_empty());
        assert!(engine
            .handle_event(key_down(vk::LSHIFT), recording)
            .0
            .is_empty());
        assert!(engine
            .handle_event(key_down(vk::ESCAPE), recording)
            .0
            .is_empty());
    }

    #[test]
    fn capture_mode_suppresses_triggers_reports_combo_and_exits_on_escape() {
        let mut engine = HotkeyEngine::new(&default_config());
        let capture = HookContext {
            capturing: true,
            recording_active: true, // even if recording was running
            session_busy: true,
            onboarding: false,
        };

        // Pressing default RightAlt in capture mode does NOT toggle or mask; reports RightAlt on up
        assert!(engine
            .handle_event(key_down(vk::RMENU), capture)
            .0
            .is_empty());
        let (up_actions, obs) = engine.handle_event(key_up(vk::RMENU), capture);
        assert_eq!(
            up_actions,
            vec![HotkeyAction::Captured(vec!["RightAlt".to_string()])]
        );
        assert!(obs.is_none());

        // Multi-key combo reports sorted canonical order on first key up, not twice
        assert!(engine
            .handle_event(key_down(vk::KEY_K), capture)
            .0
            .is_empty());
        assert!(engine
            .handle_event(key_down(vk::LCONTROL), capture)
            .0
            .is_empty());
        assert_eq!(
            engine.handle_event(key_up(vk::KEY_K), capture).0,
            vec![HotkeyAction::Captured(vec![
                "LeftCtrl".to_string(),
                "KeyK".to_string(),
            ])]
        );
        assert!(engine
            .handle_event(key_up(vk::LCONTROL), capture)
            .0
            .is_empty());

        // Escape in capture mode emits ["Escape"] and does NOT emit CancelRecording
        assert_eq!(
            engine.handle_event(key_down(vk::ESCAPE), capture).0,
            vec![HotkeyAction::Captured(vec!["Escape".to_string()])]
        );

        // Left mouse click in capture mode is ignored so UI buttons work
        assert!(engine
            .handle_event(mouse_down(MouseButton::Left), capture)
            .0
            .is_empty());
        assert!(engine
            .handle_event(mouse_up(MouseButton::Left), capture)
            .0
            .is_empty());
    }

    #[test]
    fn injected_events_and_menu_mask_extra_info_are_ignored() {
        let mut engine = HotkeyEngine::new(&default_config());
        let idle = HookContext::default();

        let mut injected_down = key_down(vk::RMENU);
        injected_down.injected = true;
        let (a1, obs1) = engine.handle_event(injected_down, idle);
        assert!(a1.is_empty());
        assert!(obs1.is_none());

        let mut mask_down = key_down(VK_MENU_MASK);
        mask_down.extra_info = MENU_MASK_EXTRA_INFO;
        let (a2, obs2) = engine.handle_event(mask_down, idle);
        assert!(a2.is_empty());
        assert!(obs2.is_none());
    }

    #[test]
    fn onboarding_mode_routes_triggers_to_onboarding_source() {
        let mut engine = HotkeyEngine::new(&default_config());
        let onboarding = HookContext {
            onboarding: true,
            ..Default::default()
        };

        let (down_actions, _) = engine.handle_event(key_down(vk::RMENU), onboarding);
        assert!(down_actions.contains(&HotkeyAction::Warmup(Mode::Dictate)));

        let (up_actions, _) = engine.handle_event(key_up(vk::RMENU), onboarding);
        assert_eq!(
            up_actions,
            vec![HotkeyAction::TriggerToggle {
                mode: Mode::Dictate,
                source: DictationSource::Onboarding,
            }]
        );
    }

    #[test]
    fn generic_modifier_binding_matches_either_left_or_right_side() {
        let cfg = HotkeyConfig {
            dictate: vec![vec!["Ctrl".to_string(), "Space".to_string()]],
            translate: vec![vec!["F9".to_string()]],
        };
        let mut engine = HotkeyEngine::new(&cfg);
        let idle = HookContext::default();

        // LeftCtrl + Space
        assert!(engine
            .handle_event(key_down(vk::LCONTROL), idle)
            .0
            .is_empty());
        assert_eq!(
            engine.handle_event(key_down(vk::SPACE), idle).0,
            vec![HotkeyAction::Warmup(Mode::Dictate)]
        );
        assert_eq!(
            engine.handle_event(key_up(vk::SPACE), idle).0,
            vec![HotkeyAction::TriggerToggle {
                mode: Mode::Dictate,
                source: DictationSource::Hotkey,
            }]
        );
        assert!(engine.handle_event(key_up(vk::LCONTROL), idle).0.is_empty());

        // RightCtrl + Space
        assert!(engine
            .handle_event(key_down(vk::RCONTROL), idle)
            .0
            .is_empty());
        assert_eq!(
            engine.handle_event(key_down(vk::SPACE), idle).0,
            vec![HotkeyAction::Warmup(Mode::Dictate)]
        );
        assert_eq!(
            engine.handle_event(key_up(vk::RCONTROL), idle).0,
            vec![HotkeyAction::TriggerToggle {
                mode: Mode::Dictate,
                source: DictationSource::Hotkey,
            }]
        );
        assert!(engine.handle_event(key_up(vk::SPACE), idle).0.is_empty());
    }

    #[test]
    fn reload_bindings_cancels_active_warmup_and_applies_new_keys() {
        let mut engine = HotkeyEngine::new(&default_config());
        let idle = HookContext::default();

        let (a1, _) = engine.handle_event(key_down(vk::RMENU), idle);
        assert!(a1.contains(&HotkeyAction::Warmup(Mode::Dictate)));

        let new_cfg = HotkeyConfig {
            dictate: vec![vec!["F8".to_string()]],
            translate: vec![vec!["F9".to_string()]],
        };
        let reload_actions = engine.reload_bindings(&new_cfg);
        assert_eq!(reload_actions, vec![HotkeyAction::CancelWarmup]);

        // Old RightAlt no longer triggers
        assert!(engine.handle_event(key_down(vk::RMENU), idle).0.is_empty());
        assert!(engine.handle_event(key_up(vk::RMENU), idle).0.is_empty());

        // New F8 triggers without menu mask
        assert_eq!(
            engine.handle_event(key_down(vk::F1 + 7), idle).0,
            vec![HotkeyAction::Warmup(Mode::Dictate)]
        );
        assert_eq!(
            engine.handle_event(key_up(vk::F1 + 7), idle).0,
            vec![HotkeyAction::TriggerToggle {
                mode: Mode::Dictate,
                source: DictationSource::Hotkey,
            }]
        );
    }

    #[test]
    fn input_observer_fan_out_delivers_typing_and_edit_events() {
        struct RecordingObserver(StdMutex<Vec<ObservedInput>>);
        impl InputObserver for RecordingObserver {
            fn on_input(&self, event: ObservedInput) {
                self.0.lock().unwrap().push(event);
            }
        }

        let obs = Arc::new(RecordingObserver(StdMutex::new(Vec::new())));
        let observers: Arc<RwLock<Vec<Arc<dyn InputObserver>>>> =
            Arc::new(RwLock::new(vec![obs.clone()]));

        let mut engine = HotkeyEngine::new(&default_config());
        let idle = HookContext::default();

        let (_, e1) = engine.handle_event(key_down(vk::KEY_A), idle);
        if let Some(ev) = e1 {
            fan_out_observed(&observers, ev);
        }
        let (_, e2) = engine.handle_event(key_down(vk::BACK), idle);
        if let Some(ev) = e2 {
            fan_out_observed(&observers, ev);
        }

        let captured = obs.0.lock().unwrap();
        assert_eq!(captured.len(), 2);
        assert!(matches!(
            captured[0],
            ObservedInput::KeyDown {
                vk: vk::KEY_A,
                is_typing_key: true,
                is_repeat: false,
                ctrl: false,
                alt: false,
                ..
            }
        ));
        assert!(matches!(
            captured[1],
            ObservedInput::KeyDown {
                vk: vk::BACK,
                is_typing_key: true,
                ..
            }
        ));
    }

    #[test]
    fn wait_for_finish_reports_a_finished_thread_without_sleeping() {
        let handle = thread::spawn(|| {});
        // Wait for the thread to end without consuming the handle.
        while !handle.is_finished() {
            thread::sleep(Duration::from_millis(1));
        }
        let mut sleeps = 0;
        assert!(wait_for_finish(&handle, Duration::from_secs(1), |_| {
            sleeps += 1
        }));
        assert_eq!(sleeps, 0);
    }

    /// Starts a thread that stays busy (so a bounded wait must give up) until
    /// `stop` is set, and returns its handle with the stop flag.
    fn spawn_busy_thread() -> (JoinHandle<()>, Arc<AtomicBool>) {
        let stop = Arc::new(AtomicBool::new(false));
        let handle = {
            let stop = Arc::clone(&stop);
            thread::spawn(move || {
                while !stop.load(Ordering::SeqCst) {
                    thread::sleep(Duration::from_millis(1));
                }
            })
        };
        (handle, stop)
    }

    #[test]
    fn wait_for_finish_gives_up_after_the_timeout() {
        let (handle, stop) = spawn_busy_thread();
        let started = Instant::now();
        let mut sleeps = 0;
        // The sleep does not advance the clock, so only the real deadline ends the wait.
        let finished = wait_for_finish(&handle, Duration::from_millis(20), |_| sleeps += 1);
        assert!(!finished, "a running thread is reported as still running");
        assert!(started.elapsed() >= Duration::from_millis(20));
        assert!(sleeps > 0);
        stop.store(true, Ordering::SeqCst);
        let _ = handle.join();
    }

    #[test]
    fn join_bounded_returns_true_for_an_empty_slot_and_a_finished_thread() {
        let empty: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);
        assert!(join_bounded(&empty, Duration::from_millis(10)));

        let handle = thread::spawn(|| {});
        while !handle.is_finished() {
            thread::sleep(Duration::from_millis(1));
        }
        let slot: Mutex<Option<JoinHandle<()>>> = Mutex::new(Some(handle));
        assert!(join_bounded(&slot, Duration::from_secs(1)));
        assert!(
            slot.lock().unwrap().is_none(),
            "the handle is taken out exactly once"
        );
        assert!(join_bounded(&slot, Duration::from_secs(1)));
    }

    #[test]
    fn join_bounded_does_not_block_on_a_running_thread() {
        let (handle, stop) = spawn_busy_thread();
        let slot: Mutex<Option<JoinHandle<()>>> = Mutex::new(Some(handle));
        let started = Instant::now();
        assert!(!join_bounded(&slot, Duration::from_millis(30)));
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "a running thread must not be joined without a bound"
        );
        stop.store(true, Ordering::SeqCst);
    }

    /* ---------- Hook thread restart (requirement N2) ---------- */

    fn exit_reasons() -> Vec<HookExitReason> {
        vec![
            HookExitReason::Quit,
            HookExitReason::MessageLoopFailed,
            HookExitReason::InstallFailed(
                "SetWindowsHookExW(WH_KEYBOARD_LL) failed: 5".to_string(),
            ),
            HookExitReason::ReinstallFailed(
                "the previous hooks could not be removed: keyboard hook: 6".to_string(),
            ),
            HookExitReason::Panicked("hook body failure".to_string()),
        ]
    }

    #[test]
    fn every_hook_exit_reason_leads_to_a_restart() {
        for reason in exit_reasons() {
            let used = AtomicU32::new(0);
            let budget = RestartBudget::new(&used, 1);
            let decision = decide_after_hook_exit(&reason, HookLifecycleFlags::default(), &budget);
            assert_eq!(
                decision,
                RestartDecision::Restart {
                    attempt: 1,
                    reason: reason.clone()
                },
                "{reason}"
            );
            assert_eq!(budget.remaining(), 0);
        }
    }

    #[test]
    fn restarts_stop_after_the_per_process_limit_without_stopping_the_app() {
        let used = AtomicU32::new(0);
        let budget = RestartBudget::new(&used, MAX_HOOK_RESTARTS);
        assert_eq!(budget.used(), 0);
        assert_eq!(budget.remaining(), MAX_HOOK_RESTARTS);

        let reasons = exit_reasons();
        let mut attempts = Vec::new();
        let mut give_up = None;
        for index in 0..(reasons.len() + 3) {
            match decide_after_hook_exit(
                &reasons[index % reasons.len()],
                HookLifecycleFlags::default(),
                &budget,
            ) {
                RestartDecision::Restart { attempt, .. } => attempts.push(attempt),
                RestartDecision::GiveUp { cause, attempts } => {
                    give_up = Some((cause, attempts));
                }
            }
        }

        assert_eq!(attempts, (1..=MAX_HOOK_RESTARTS).collect::<Vec<_>>());
        assert_eq!(
            give_up,
            Some((GiveUpCause::BudgetExhausted, MAX_HOOK_RESTARTS))
        );
        assert_eq!(
            budget.used(),
            MAX_HOOK_RESTARTS,
            "the limit is never exceeded"
        );
        assert_eq!(budget.remaining(), 0);
    }

    #[test]
    fn a_hook_exit_during_shutdown_does_not_restart() {
        let used = AtomicU32::new(0);
        let budget = RestartBudget::new(&used, MAX_HOOK_RESTARTS);
        let decision = decide_after_hook_exit(
            &HookExitReason::Panicked("late panic".to_string()),
            HookLifecycleFlags {
                shutting_down: true,
                disabled_by_worker_panic: false,
            },
            &budget,
        );
        assert_eq!(
            decision,
            RestartDecision::GiveUp {
                cause: GiveUpCause::ShuttingDown,
                attempts: 0
            }
        );
        assert_eq!(budget.remaining(), MAX_HOOK_RESTARTS);
    }

    #[test]
    fn a_hook_exit_after_a_worker_panic_does_not_restart() {
        let used = AtomicU32::new(0);
        let budget = RestartBudget::new(&used, MAX_HOOK_RESTARTS);
        let decision = decide_after_hook_exit(
            &HookExitReason::Quit,
            HookLifecycleFlags {
                shutting_down: false,
                disabled_by_worker_panic: true,
            },
            &budget,
        );
        assert_eq!(
            decision,
            RestartDecision::GiveUp {
                cause: GiveUpCause::DisabledByWorkerPanic,
                attempts: 0
            }
        );
        assert_eq!(budget.remaining(), MAX_HOOK_RESTARTS);
    }

    #[test]
    fn shutdown_takes_precedence_over_the_worker_panic_flag() {
        let used = AtomicU32::new(0);
        let budget = RestartBudget::new(&used, MAX_HOOK_RESTARTS);
        assert_eq!(
            decide_after_hook_exit(
                &HookExitReason::Quit,
                HookLifecycleFlags {
                    shutting_down: true,
                    disabled_by_worker_panic: true,
                },
                &budget
            ),
            RestartDecision::GiveUp {
                cause: GiveUpCause::ShuttingDown,
                attempts: 0
            }
        );
    }

    #[test]
    fn the_restart_counter_is_shared_by_every_budget_over_it() {
        let used = AtomicU32::new(0);
        let first = RestartBudget::new(&used, MAX_HOOK_RESTARTS);
        let second = RestartBudget::new(&used, MAX_HOOK_RESTARTS);
        assert!(first.try_consume());
        assert!(second.try_consume());
        assert!(first.try_consume());
        assert!(!second.try_consume(), "the fourth restart is refused");
        assert_eq!(second.used(), MAX_HOOK_RESTARTS);
        assert_eq!(second.remaining(), 0);
    }

    #[test]
    fn restart_decision_keeps_the_exit_reason_for_the_log() {
        let used = AtomicU32::new(0);
        let budget = RestartBudget::new(&used, MAX_HOOK_RESTARTS);
        let reason = HookExitReason::InstallFailed("access denied".to_string());
        match decide_after_hook_exit(&reason, HookLifecycleFlags::default(), &budget) {
            RestartDecision::Restart {
                attempt,
                reason: logged,
            } => {
                assert_eq!(attempt, 1);
                assert_eq!(logged, reason);
                assert_eq!(
                    logged.to_string(),
                    "hook installation failed: access denied"
                );
            }
            other => panic!("expected a restart, got {other:?}"),
        }
    }

    #[test]
    fn exit_reports_of_a_replaced_thread_run_are_ignored() {
        assert!(report_is_current(1, 1));
        assert!(report_is_current(4, 4));
        assert!(
            !report_is_current(1, 2),
            "a late report of the first thread"
        );
        assert!(
            !report_is_current(3, 2),
            "a report of a thread that was not started yet"
        );
    }

    #[test]
    fn exit_reasons_have_readable_log_text() {
        assert_eq!(HookExitReason::Quit.to_string(), "WM_QUIT received");
        assert_eq!(
            HookExitReason::MessageLoopFailed.to_string(),
            "GetMessageW failed"
        );
        assert_eq!(
            HookExitReason::Panicked("boom".to_string()).to_string(),
            "thread panicked: boom"
        );
    }

    /* ---------- Hook delivery watchdog ---------- */

    #[test]
    fn hook_seen_bitmap_round_trips_and_ignores_out_of_range_codes() {
        let bitmap = [const { AtomicU64::new(0) }; SEEN_BITMAP_WORDS];
        assert!(!is_seen(&bitmap, 0x41));
        mark_seen(&bitmap, 0x41, true);
        assert!(is_seen(&bitmap, 0x41));
        assert!(!is_seen(&bitmap, 0x42), "only the marked code is down");
        mark_seen(&bitmap, 0x41, false);
        assert!(!is_seen(&bitmap, 0x41), "the up event clears the bit");

        mark_seen(&bitmap, 0x05, true);
        mark_seen(&bitmap, 0xFE, true);
        // The bitmap covers every byte code, so 0xFF is stored as well.
        mark_seen(&bitmap, 0xFF, true);
        assert!(is_seen(&bitmap, 0x05));
        assert!(is_seen(&bitmap, 0xFE));
        assert!(is_seen(&bitmap, 0xFF));

        mark_seen(&bitmap, 0x100, true);
        mark_seen(&bitmap, 0xFFFF, true);
        assert!(!is_seen(&bitmap, 0x100));
        assert!(!is_seen(&bitmap, 0xFFFF));
        assert!(is_seen(&bitmap, 0xFE), "out-of-range codes change nothing");
    }

    #[test]
    fn polled_codes_cover_keys_and_mouse_buttons_but_not_generic_modifiers() {
        for vk in [
            0x01_u16, 0x02, 0x04, 0x05, 0x06, 0x13, 0x41, 0xA0, 0xA5, 0xE7, 0xFE,
        ] {
            assert!(is_polled_vk(vk), "{vk:#04x}");
        }
        for vk in [0x00_u16, 0x07, 0x0F, 0x10, 0x11, 0x12, VK_MENU_MASK, 0xFF] {
            assert!(!is_polled_vk(vk), "{vk:#04x}");
        }
    }

    #[test]
    fn mouse_messages_map_to_the_key_codes_the_system_reports() {
        assert_eq!(
            mouse_button_vk_and_direction(MSG_LBUTTONDOWN, 0),
            Some((0x01, true))
        );
        assert_eq!(
            mouse_button_vk_and_direction(MSG_LBUTTONUP, 0),
            Some((0x01, false))
        );
        assert_eq!(
            mouse_button_vk_and_direction(MSG_RBUTTONDOWN, 0),
            Some((0x02, true))
        );
        assert_eq!(
            mouse_button_vk_and_direction(MSG_RBUTTONUP, 0),
            Some((0x02, false))
        );
        assert_eq!(
            mouse_button_vk_and_direction(MSG_MBUTTONDOWN, 0),
            Some((0x04, true))
        );
        assert_eq!(
            mouse_button_vk_and_direction(MSG_MBUTTONUP, 0),
            Some((0x04, false))
        );
        assert_eq!(
            mouse_button_vk_and_direction(MSG_XBUTTONDOWN, XBUTTON1_DATA << 16),
            Some((0x05, true))
        );
        assert_eq!(
            mouse_button_vk_and_direction(MSG_XBUTTONUP, XBUTTON2_DATA << 16),
            Some((0x06, false))
        );
        assert_eq!(
            mouse_button_vk_and_direction(MSG_XBUTTONDOWN, 0x0009 << 16),
            None,
            "an unknown extra button has no key code"
        );
        assert_eq!(
            mouse_button_vk_and_direction(0x0200, 0),
            None,
            "WM_MOUSEMOVE is not a button"
        );
    }

    /// Feeds one poll of `watchdog` with an explicit last hook callback
    /// monotonic timestamp: `down` are held according to the OS, `seen` were
    /// reported down by the hooks.
    fn poll_with_callback(
        watchdog: &mut HookLivenessWatchdog,
        now_ms: u64,
        last_callback_ms: Option<u64>,
        down: &[u16],
        seen: &[u16],
    ) -> Option<WatchdogReport> {
        watchdog.observe(
            now_ms,
            last_callback_ms,
            |vk| down.contains(&vk),
            |vk| seen.contains(&vk),
        )
    }

    /// Feeds one poll of `watchdog` while the hooks have never produced a
    /// callback: the keys in `down` are held according to the system, the keys
    /// in `seen` were reported down by the hooks.
    fn poll(
        watchdog: &mut HookLivenessWatchdog,
        now_ms: u64,
        down: &[u16],
        seen: &[u16],
    ) -> Option<usize> {
        poll_with_callback(watchdog, now_ms, None, down, seen).map(|report| report.unseen_presses)
    }

    #[test]
    fn watchdog_takes_the_keys_held_at_the_first_poll_as_baseline() {
        let mut watchdog = HookLivenessWatchdog::default();
        assert_eq!(poll(&mut watchdog, 0, &[0x41], &[]), None);
        // The same key still down is not a new press, however long it stays.
        for step in 1..=12_u64 {
            assert_eq!(
                poll(&mut watchdog, step * 100, &[0x41], &[]),
                None,
                "poll {step}"
            );
        }
    }

    #[test]
    fn watchdog_ignores_presses_the_hooks_reported() {
        let mut watchdog = HookLivenessWatchdog::new();
        poll(&mut watchdog, 0, &[], &[]);
        for step in 1..=30_u64 {
            // A different key is pressed at every poll and the hook procedures saw it.
            let key = 0x41 + (step % 26) as u16;
            assert_eq!(
                poll(&mut watchdog, step * 100, &[key], &[key]),
                None,
                "poll {step}"
            );
        }
    }

    #[test]
    fn watchdog_reports_keys_pressed_while_no_hook_callback_arrives() {
        let mut watchdog = HookLivenessWatchdog::new();
        poll(&mut watchdog, 0, &[], &[]);
        let keys = [0x41_u16, 0x42, 0x43, 0x44];
        for (index, key) in keys.iter().enumerate() {
            let presses = index + 1;
            let expected = (presses >= MIN_UNSEEN_KEY_PRESSES).then_some(presses);
            assert_eq!(
                poll(&mut watchdog, 100 * presses as u64, &[*key], &[]),
                expected,
                "press {presses}"
            );
        }
    }

    #[test]
    fn watchdog_counts_a_held_key_once_and_needs_several_distinct_presses() {
        let mut watchdog = HookLivenessWatchdog::new();
        poll(&mut watchdog, 0, &[], &[]);
        // One key goes down and stays down: one unexplained press in total.
        for step in 1..=10_u64 {
            assert_eq!(poll(&mut watchdog, step * 100, &[0x41], &[]), None);
        }
        // Two more keys on top of it: three in total, one short of the limit.
        assert_eq!(poll(&mut watchdog, 1_100, &[0x41, 0x42], &[]), None);
        assert_eq!(poll(&mut watchdog, 1_200, &[0x41, 0x42, 0x43], &[]), None);
        // The fourth unexplained press is reported.
        assert_eq!(
            poll(&mut watchdog, 1_300, &[0x41, 0x42, 0x43, 0x44], &[]),
            Some(MIN_UNSEEN_KEY_PRESSES)
        );
    }

    #[test]
    fn watchdog_ignores_generic_modifiers_and_the_menu_mask_key() {
        let mut watchdog = HookLivenessWatchdog::new();
        poll(&mut watchdog, 0, &[], &[]);
        // The hooks report the left/right variants (0xA0-0xA5), never the
        // generic codes, so the generic codes must not count as unexplained.
        let generic = [0x10_u16, 0x11, 0x12, VK_MENU_MASK];
        for step in 1..=12_u64 {
            let down: &[u16] = if step % 2 == 0 { &generic } else { &[] };
            assert_eq!(poll(&mut watchdog, step * 100, down, &[]), None);
        }
    }

    #[test]
    fn watchdog_evidence_expires_and_the_count_starts_over_after_a_report() {
        let mut watchdog = HookLivenessWatchdog::new();
        poll(&mut watchdog, 0, &[], &[]);
        for (index, key) in [0x41_u16, 0x42, 0x43].iter().enumerate() {
            let now = 100 * (index as u64 + 1);
            assert_eq!(poll(&mut watchdog, now, &[*key], &[]), None);
        }

        // More than the window later, the three earlier presses have expired.
        let late = UNSEEN_PRESS_WINDOW_MS + 500;
        assert_eq!(poll(&mut watchdog, late, &[0x44], &[]), None);
        assert_eq!(poll(&mut watchdog, late + 100, &[0x45], &[]), None);
        assert_eq!(poll(&mut watchdog, late + 200, &[0x46], &[]), None);
        assert_eq!(
            poll(&mut watchdog, late + 300, &[0x47], &[]),
            Some(MIN_UNSEEN_KEY_PRESSES)
        );

        // After a report the count starts from a fresh baseline.
        assert_eq!(poll(&mut watchdog, late + 400, &[0x48], &[]), None);
        assert_eq!(poll(&mut watchdog, late + 500, &[0x49], &[]), None);
    }

    #[test]
    fn watchdog_counts_mouse_buttons_like_keys() {
        let mut watchdog = HookLivenessWatchdog::new();
        poll(&mut watchdog, 0, &[], &[]);
        for (index, button) in [0x01_u16, 0x02, 0x04, 0x05].iter().enumerate() {
            let presses = index + 1;
            let expected = (presses >= MIN_UNSEEN_KEY_PRESSES).then_some(presses);
            assert_eq!(
                poll(&mut watchdog, 100 * presses as u64, &[*button], &[]),
                expected,
                "button press {presses}"
            );
        }
    }

    #[test]
    fn reset_baseline_forgets_held_keys_and_evidence() {
        let mut watchdog = HookLivenessWatchdog::new();
        poll(&mut watchdog, 0, &[], &[]);
        assert_eq!(poll(&mut watchdog, 100, &[0x41], &[]), None);
        assert_eq!(poll(&mut watchdog, 200, &[0x42], &[]), None);
        assert_eq!(poll(&mut watchdog, 300, &[0x43], &[]), None);

        watchdog.reset_baseline();
        // The key still held becomes part of the new baseline and the three
        // earlier presses are forgotten.
        assert_eq!(poll(&mut watchdog, 400, &[0x43], &[]), None);
        for (index, key) in [0x44_u16, 0x45, 0x46].iter().enumerate() {
            let now = 500 + 100 * index as u64;
            assert_eq!(poll(&mut watchdog, now, &[*key], &[]), None);
        }
        assert_eq!(
            poll(&mut watchdog, 800, &[0x47], &[]),
            Some(MIN_UNSEEN_KEY_PRESSES)
        );
    }

    #[test]
    fn hook_callback_timestamp_slot_records_and_reads_monotonic_ms() {
        let slot = AtomicU64::new(NO_HOOK_CALLBACK_MS);
        assert_eq!(last_callback_at(&slot), None);

        record_callback_at(&slot, 0);
        assert_eq!(
            last_callback_at(&slot),
            Some(0),
            "timestamp 0 must remain distinct from no callback recorded"
        );

        record_callback_at(&slot, 42_500);
        assert_eq!(last_callback_at(&slot), Some(42_500));
    }

    #[test]
    fn watchdog_does_not_report_when_hook_receives_other_callbacks() {
        let mut watchdog = HookLivenessWatchdog::new();
        assert_eq!(
            poll_with_callback(&mut watchdog, 0, Some(0), &[], &[]),
            None
        );

        // Three unseen key presses accumulate while no callback arrives.
        assert_eq!(
            poll_with_callback(&mut watchdog, 100, Some(0), &[0x41], &[]),
            None
        );
        assert_eq!(
            poll_with_callback(&mut watchdog, 200, Some(0), &[0x42], &[]),
            None
        );
        assert_eq!(
            poll_with_callback(&mut watchdog, 300, Some(0), &[0x43], &[]),
            None
        );

        // A hook callback (such as WM_MOUSEMOVE) arrives at t=350 before the
        // 4th unseen press: accumulated evidence is cleared and no failure is
        // reported.
        assert_eq!(
            poll_with_callback(&mut watchdog, 400, Some(350), &[0x44], &[]),
            None
        );

        // Three more silent unseen presses are still below the threshold
        // because the earlier three were cleared by the t=350 callback.
        assert_eq!(
            poll_with_callback(&mut watchdog, 500, Some(350), &[0x45], &[]),
            None
        );
        assert_eq!(
            poll_with_callback(&mut watchdog, 600, Some(350), &[0x46], &[]),
            None
        );
        assert_eq!(
            poll_with_callback(&mut watchdog, 700, Some(350), &[0x47], &[]),
            None
        );

        // Even four simultaneous unseen keys in one poll do not trigger if a
        // callback arrived during that same poll interval.
        assert_eq!(
            poll_with_callback(
                &mut watchdog,
                800,
                Some(750),
                &[0x48, 0x49, 0x4A, 0x4B],
                &[],
            ),
            None
        );
    }

    #[test]
    fn watchdog_reports_when_hook_is_completely_silent_with_vks_and_age() {
        let mut watchdog = HookLivenessWatchdog::new();
        assert_eq!(
            poll_with_callback(&mut watchdog, 1_000, Some(500), &[], &[]),
            None
        );

        let keys = [0x41_u16, 0x42, 0x01, 0xA5];
        for (index, key) in keys[..3].iter().enumerate() {
            let now = 1_100 + 100 * index as u64;
            assert_eq!(
                poll_with_callback(&mut watchdog, now, Some(500), &[*key], &[]),
                None,
                "press {}",
                index + 1
            );
        }

        let report = poll_with_callback(&mut watchdog, 1_400, Some(500), &[0xA5], &[])
            .expect("4 unseen presses with complete hook silence must report");
        assert_eq!(
            report,
            WatchdogReport {
                unseen_presses: MIN_UNSEEN_KEY_PRESSES,
                unseen_vks: vec![0x41, 0x42, 0x01, 0xA5],
                ms_since_last_callback: Some(900),
            }
        );
        assert_eq!(
            format_vk_hex_list(&report.unseen_vks),
            "[0x41, 0x42, 0x01, 0xA5]"
        );
        assert_eq!(
            format_last_callback_age_ms(report.ms_since_last_callback),
            "900"
        );

        // When no callback was ever recorded, ms_since_last_callback is None.
        let mut never_called = HookLivenessWatchdog::new();
        assert_eq!(
            poll_with_callback(&mut never_called, 0, None, &[], &[]),
            None
        );
        for (index, key) in [0x41_u16, 0x42, 0x43].iter().enumerate() {
            assert_eq!(
                poll_with_callback(
                    &mut never_called,
                    100 * (index as u64 + 1),
                    None,
                    &[*key],
                    &[]
                ),
                None
            );
        }
        let never_report = poll_with_callback(&mut never_called, 400, None, &[0x44], &[])
            .expect("4 unseen presses with no callback ever recorded must report");
        assert_eq!(never_report.ms_since_last_callback, None);
        assert_eq!(
            format_last_callback_age_ms(never_report.ms_since_last_callback),
            "never"
        );
    }

    #[test]
    fn watchdog_pause_stops_evaluation_until_resume() {
        let mut watchdog = HookLivenessWatchdog::new();
        poll(&mut watchdog, 0, &[], &[]);
        assert_eq!(poll(&mut watchdog, 100, &[0x41], &[]), None);
        assert_eq!(poll(&mut watchdog, 200, &[0x42], &[]), None);
        assert_eq!(poll(&mut watchdog, 300, &[0x43], &[]), None);

        watchdog.pause();
        assert!(watchdog.is_paused());
        for step in 4..=12_u64 {
            let key = 0x41 + (step % 26) as u16;
            assert_eq!(
                poll(&mut watchdog, step * 100, &[key], &[]),
                None,
                "paused poll {step} must never report"
            );
        }

        watchdog.resume();
        assert!(!watchdog.is_paused());
        // First poll after resume establishes a fresh baseline.
        assert_eq!(poll(&mut watchdog, 1_300, &[0x44], &[]), None);
        assert_eq!(poll(&mut watchdog, 1_400, &[0x45], &[]), None);
        assert_eq!(poll(&mut watchdog, 1_500, &[0x46], &[]), None);
        assert_eq!(poll(&mut watchdog, 1_600, &[0x47], &[]), None);
        assert_eq!(
            poll(&mut watchdog, 1_700, &[0x48], &[]),
            Some(MIN_UNSEEN_KEY_PRESSES)
        );
    }

    #[test]
    fn retry_backoff_sequence_follows_30_60_120_300_600_cap() {
        let expected_secs = [30_u64, 60, 120, 300, 600, 600, 600];
        for (retry_index, secs) in expected_secs.iter().enumerate() {
            assert_eq!(
                retry_backoff_delay(retry_index as u32),
                Duration::from_secs(*secs),
                "retry index {retry_index}"
            );
        }
        assert_eq!(
            retry_backoff_delay(u32::MAX),
            Duration::from_secs(600),
            "retry count has no upper bound and stays capped at 600 s"
        );
    }

    #[test]
    fn supervisor_logic_allows_restart_again_after_budget_exhaustion() {
        let used = AtomicU32::new(0);
        let budget = RestartBudget::new(&used, MAX_HOOK_RESTARTS);

        // Exhaust the immediate restart budget.
        for expected_attempt in 1..=MAX_HOOK_RESTARTS {
            assert_eq!(
                decide_after_hook_exit(
                    &HookExitReason::Quit,
                    HookLifecycleFlags::default(),
                    &budget,
                ),
                RestartDecision::Restart {
                    attempt: expected_attempt,
                    reason: HookExitReason::Quit,
                }
            );
        }
        assert_eq!(
            decide_after_hook_exit(
                &HookExitReason::Quit,
                HookLifecycleFlags::default(),
                &budget,
            ),
            RestartDecision::GiveUp {
                cause: GiveUpCause::BudgetExhausted,
                attempts: MAX_HOOK_RESTARTS,
            }
        );

        // After budget exhaustion, recovery schedules a 30 s backoff retry.
        assert_eq!(
            decide_after_give_up(
                GiveUpCause::BudgetExhausted,
                HookLifecycleFlags::default(),
                0
            ),
            RecoveryDecision::RetryAfter {
                retry_attempt: 1,
                delay: Duration::from_secs(30),
            }
        );

        // Once the wait completes, preparing the retry resets the budget so
        // immediate restarts are allowed again.
        assert!(prepare_backoff_retry(
            HookLifecycleFlags::default(),
            &budget
        ));
        assert_eq!(budget.used(), 0);
        assert_eq!(budget.remaining(), MAX_HOOK_RESTARTS);
        assert_eq!(
            decide_after_hook_exit(
                &HookExitReason::MessageLoopFailed,
                HookLifecycleFlags::default(),
                &budget,
            ),
            RestartDecision::Restart {
                attempt: 1,
                reason: HookExitReason::MessageLoopFailed,
            }
        );

        // Second exhaustion advances to the 60 s backoff slot.
        assert_eq!(
            decide_after_give_up(
                GiveUpCause::BudgetExhausted,
                HookLifecycleFlags::default(),
                1
            ),
            RecoveryDecision::RetryAfter {
                retry_attempt: 2,
                delay: Duration::from_secs(60),
            }
        );

        // Shutdown and worker panic still stop permanently and refuse retry.
        let shutdown_flags = HookLifecycleFlags {
            shutting_down: true,
            disabled_by_worker_panic: false,
        };
        assert_eq!(
            decide_after_give_up(GiveUpCause::BudgetExhausted, shutdown_flags, 2),
            RecoveryDecision::Stop {
                cause: GiveUpCause::ShuttingDown,
            }
        );
        assert!(!prepare_backoff_retry(shutdown_flags, &budget));
        assert_eq!(budget.used(), 1, "denied retry must not reset the budget");

        let panic_flags = HookLifecycleFlags {
            shutting_down: false,
            disabled_by_worker_panic: true,
        };
        assert_eq!(
            decide_after_give_up(GiveUpCause::BudgetExhausted, panic_flags, 2),
            RecoveryDecision::Stop {
                cause: GiveUpCause::DisabledByWorkerPanic,
            }
        );
        assert!(!prepare_backoff_retry(panic_flags, &budget));
    }

    #[test]
    fn retry_backoff_wait_is_interrupted_by_stop_signal_and_completes_when_elapsed() {
        let (stop_tx, stop_rx) = crossbeam_channel::unbounded::<()>();
        let (_failure_tx, failure_rx) = crossbeam_channel::unbounded::<HookFailure>();
        let (_exit_tx, exit_rx) = crossbeam_channel::unbounded::<HookExitReport>();
        let shutting_down = Arc::new(AtomicBool::new(false));
        let panic_disabled = Arc::new(AtomicBool::new(false));

        let wait_shutting_down = Arc::clone(&shutting_down);
        let wait_panic = Arc::clone(&panic_disabled);
        let started = Instant::now();
        let handle = thread::spawn(move || {
            wait_for_retry_backoff(
                Duration::from_secs(60),
                &stop_rx,
                &failure_rx,
                &exit_rx,
                &wait_shutting_down,
                &wait_panic,
            )
        });
        stop_tx.send(()).expect("send stop signal");
        let completed = handle.join().expect("backoff wait thread joined");
        assert!(!completed, "stop_rx must interrupt backoff wait");
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "stop_rx interruption must return promptly"
        );

        // A short backoff completes even when a stale failure arrives during wait.
        let (_stop_tx2, stop_rx2) = crossbeam_channel::unbounded::<()>();
        let (failure_tx2, failure_rx2) = crossbeam_channel::unbounded::<HookFailure>();
        let (_exit_tx2, exit_rx2) = crossbeam_channel::unbounded::<HookExitReport>();
        failure_tx2
            .send(HookFailure {
                generation: 1,
                unseen_presses: 4,
                unseen_vks: vec![0x41, 0x42, 0x43, 0x44],
                ms_since_last_callback: Some(500),
            })
            .expect("queue stale failure");
        let completed = wait_for_retry_backoff(
            Duration::from_millis(15),
            &stop_rx2,
            &failure_rx2,
            &exit_rx2,
            &shutting_down,
            &panic_disabled,
        );
        assert!(
            completed,
            "elapsed backoff wait must proceed to retry after draining stale failures"
        );
    }

    #[test]
    fn worker_thread_name_is_the_one_the_panic_hook_looks_for() {
        assert_eq!(
            crate::shutdown::effect_for_panic(Some(HOTKEY_WORKER_THREAD_NAME)),
            crate::shutdown::PanicEffect::RemoveHooks
        );
        assert_eq!(
            crate::shutdown::effect_for_panic(Some(HOOK_THREAD_NAME)),
            crate::shutdown::PanicEffect::KeepHooks
        );
    }
}
