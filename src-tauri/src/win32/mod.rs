//! Windows native platform layer (foreground window inspection, clipboard
//! backup/restore, UI Automation checks, auto-paste, per-session audio muting,
//! global input hooks, and overlay window styling).

pub mod audio_mute;
pub mod clipboard;
pub mod foreground;
pub mod hotkey;
pub mod mic_change;
pub mod paste;
pub mod placement;
pub mod uia;

pub use audio_mute::Win32AudioMuter;
pub use hotkey::{HotkeyManager, InputObserver, ObservedInput};
pub use paste::Win32PasteSink;
