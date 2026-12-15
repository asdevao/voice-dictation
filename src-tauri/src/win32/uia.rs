//! Bounded-timeout UI Automation probes for focused control editability and
//! paste-consumption confirmation.

use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::System::Ole::{
    SafeArrayDestroy, SafeArrayGetElement, SafeArrayGetLBound, SafeArrayGetUBound,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationTextPattern,
    IUIAutomationValuePattern, UIA_ButtonControlTypeId, UIA_CheckBoxControlTypeId,
    UIA_ComboBoxControlTypeId, UIA_DocumentControlTypeId, UIA_EditControlTypeId,
    UIA_HeaderControlTypeId, UIA_HeaderItemControlTypeId, UIA_HyperlinkControlTypeId,
    UIA_ImageControlTypeId, UIA_MenuBarControlTypeId, UIA_MenuControlTypeId,
    UIA_MenuItemControlTypeId, UIA_ProgressBarControlTypeId, UIA_RadioButtonControlTypeId,
    UIA_ScrollBarControlTypeId, UIA_SeparatorControlTypeId, UIA_SliderControlTypeId,
    UIA_StatusBarControlTypeId, UIA_TabItemControlTypeId, UIA_TextEditPatternId,
    UIA_TextPattern2Id, UIA_TextPatternId, UIA_ThumbControlTypeId, UIA_TitleBarControlTypeId,
    UIA_ToolBarControlTypeId, UIA_ValuePatternId, UIA_CONTROLTYPE_ID,
};

use crate::platform::TargetEditability;

/// Maximum number of characters requested from a UIA document range when
/// comparing pre- and post-paste text.
const MAX_SNAPSHOT_CHARS: i32 = 8192;

/// Pure classification of a UIA control based on its properties and supported
/// patterns.
#[derive(Debug, Clone, Copy, Default)]
pub struct UiaElementFacts {
    pub is_enabled: Option<bool>,
    pub control_type: Option<i32>,
    pub value_pattern_read_only: Option<bool>,
    pub has_text_edit_pattern: bool,
    pub has_text_pattern: bool,
}

/// Maps extracted UIA properties into a [`TargetEditability`] verdict.
///
/// Ambiguous containers (such as Chromium panes before the accessibility tree
/// wakes up, Electron shells, or terminals) return [`TargetEditability::Unknown`]
/// so paste is attempted rather than falsely blocked.
pub fn classify_uia_editability(facts: UiaElementFacts) -> TargetEditability {
    if facts.is_enabled == Some(false) {
        return TargetEditability::NotEditable;
    }
    if facts.value_pattern_read_only == Some(true) {
        return TargetEditability::NotEditable;
    }
    if facts.has_text_edit_pattern {
        return TargetEditability::Editable;
    }
    if let Some(raw_type) = facts.control_type {
        let ct = UIA_CONTROLTYPE_ID(raw_type);
        if ct == UIA_EditControlTypeId || ct == UIA_DocumentControlTypeId {
            return TargetEditability::Editable;
        }
        if ct == UIA_ComboBoxControlTypeId && facts.value_pattern_read_only == Some(false) {
            return TargetEditability::Editable;
        }
        if is_clearly_non_editable_control_type(ct) {
            return TargetEditability::NotEditable;
        }
    }
    if facts.value_pattern_read_only == Some(false) || facts.has_text_pattern {
        return TargetEditability::Editable;
    }
    TargetEditability::Unknown
}

fn is_clearly_non_editable_control_type(ct: UIA_CONTROLTYPE_ID) -> bool {
    const NON_EDITABLE_TYPES: &[UIA_CONTROLTYPE_ID] = &[
        UIA_ButtonControlTypeId,
        UIA_CheckBoxControlTypeId,
        UIA_RadioButtonControlTypeId,
        UIA_SliderControlTypeId,
        UIA_ScrollBarControlTypeId,
        UIA_MenuItemControlTypeId,
        UIA_MenuBarControlTypeId,
        UIA_MenuControlTypeId,
        UIA_TabItemControlTypeId,
        UIA_ToolBarControlTypeId,
        UIA_HeaderControlTypeId,
        UIA_HeaderItemControlTypeId,
        UIA_SeparatorControlTypeId,
        UIA_ThumbControlTypeId,
        UIA_ProgressBarControlTypeId,
        UIA_StatusBarControlTypeId,
        UIA_TitleBarControlTypeId,
        UIA_ImageControlTypeId,
        UIA_HyperlinkControlTypeId,
    ];
    NON_EDITABLE_TYPES.contains(&ct)
}

/// Runs a UI Automation closure on a dedicated MTA helper thread and bounds the
/// wait to `timeout` so a hung provider cannot stall the paste worker.
fn run_uia_with_timeout<T, F>(timeout: Duration, default: T, job: F) -> T
where
    T: Send + 'static,
    F: FnOnce(&IUIAutomation) -> T + Send + 'static,
{
    let (tx, rx) = mpsc::sync_channel(1);
    let spawned = thread::Builder::new()
        .name("vd-uia-probe".to_string())
        .spawn(move || {
            let com_hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            let should_uninit = com_hr.is_ok();
            let result = unsafe {
                CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
            }
            .ok()
            .map(|automation| job(&automation));
            if should_uninit {
                unsafe { CoUninitialize() };
            }
            if let Some(value) = result {
                let _ = tx.send(value);
            }
        });
    if spawned.is_err() {
        return default;
    }
    rx.recv_timeout(timeout).unwrap_or(default)
}

/// Probes whether the currently focused UI Automation element accepts text
/// input, returning [`TargetEditability::Unknown`] on timeout or error.
pub fn probe_focused_editability(timeout: Duration) -> TargetEditability {
    run_uia_with_timeout(timeout, TargetEditability::Unknown, |automation| {
        let Ok(element) = (unsafe { automation.GetFocusedElement() }) else {
            return TargetEditability::Unknown;
        };
        let facts = extract_element_facts(&element);
        classify_uia_editability(facts)
    })
}

fn extract_element_facts(element: &IUIAutomationElement) -> UiaElementFacts {
    let is_enabled = unsafe { element.CurrentIsEnabled() }
        .ok()
        .map(|b| b.as_bool());
    let control_type = unsafe { element.CurrentControlType() }.ok().map(|ct| ct.0);

    let value_pattern_read_only =
        unsafe { element.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId) }
            .ok()
            .and_then(|pat| unsafe { pat.CurrentIsReadOnly() }.ok())
            .map(|b| b.as_bool());

    let has_text_edit_pattern = unsafe { element.GetCurrentPattern(UIA_TextEditPatternId) }.is_ok();
    let has_text_pattern = unsafe { element.GetCurrentPattern(UIA_TextPattern2Id) }.is_ok()
        || unsafe { element.GetCurrentPattern(UIA_TextPatternId) }.is_ok();

    UiaElementFacts {
        is_enabled,
        control_type,
        value_pattern_read_only,
        has_text_edit_pattern,
        has_text_pattern,
    }
}

/// Reads a snapshot of the focused control's text (via `ValuePattern` or
/// `TextPattern`) so the paste flow can verify whether text actually changed.
pub fn probe_focused_text(timeout: Duration) -> Option<String> {
    run_uia_with_timeout(timeout, None, |automation| {
        let element = unsafe { automation.GetFocusedElement() }.ok()?;
        read_element_text(&element)
    })
}

fn read_element_text(element: &IUIAutomationElement) -> Option<String> {
    if let Ok(value_pat) =
        unsafe { element.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId) }
    {
        if let Ok(bstr) = unsafe { value_pat.CurrentValue() } {
            return Some(bstr.to_string());
        }
    }
    if let Ok(text_pat) =
        unsafe { element.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId) }
    {
        if let Ok(range) = unsafe { text_pat.DocumentRange() } {
            if let Ok(bstr) = unsafe { range.GetText(MAX_SNAPSHOT_CHARS) } {
                return Some(bstr.to_string());
            }
        }
    }
    None
}

/// What the learning features need to know about the focused control.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FocusedIdentity {
    /// UI Automation runtime identifier of the focused element, which stays
    /// the same while the element lives; `None` when it cannot be read.
    pub runtime_id: Option<Vec<i32>>,
    pub editability: TargetEditability,
    /// Control text, read only when requested.
    pub text: Option<String>,
}

/// Compact key for comparing runtime identifiers.
pub fn runtime_id_key(runtime_id: &[i32]) -> String {
    runtime_id
        .iter()
        .map(|part| format!("{part:X}"))
        .collect::<Vec<_>>()
        .join(".")
}

/// Reads the runtime identifier of a UIA element; the array returned by COM
/// is copied into a vector and freed.
///
/// # Safety
/// `element` must be a valid interface pointer.
unsafe fn read_runtime_id(element: &IUIAutomationElement) -> Option<Vec<i32>> {
    let array = unsafe { element.GetRuntimeId() }.ok()?;
    if array.is_null() {
        return None;
    }
    let mut result = None;
    if let (Ok(lower), Ok(upper)) = (unsafe { SafeArrayGetLBound(array, 1) }, unsafe {
        SafeArrayGetUBound(array, 1)
    }) {
        if upper >= lower && upper - lower < 64 {
            let mut parts = Vec::with_capacity((upper - lower + 1) as usize);
            for index in lower..=upper {
                let mut value: i32 = 0;
                let read = unsafe {
                    SafeArrayGetElement(
                        array,
                        &index,
                        &mut value as *mut i32 as *mut core::ffi::c_void,
                    )
                };
                if read.is_err() {
                    break;
                }
                parts.push(value);
            }
            if parts.len() == (upper - lower + 1) as usize {
                result = Some(parts);
            }
        }
    }
    unsafe { SafeArrayDestroy(array) }.ok();
    result
}

/// Probes the focused control in one UIA session: runtime identifier,
/// editability and, on request, its text. Unreadable parts are `None`.
pub fn probe_focused_identity(timeout: Duration, with_text: bool) -> FocusedIdentity {
    let unknown = FocusedIdentity {
        runtime_id: None,
        editability: TargetEditability::Unknown,
        text: None,
    };
    run_uia_with_timeout(timeout, unknown, move |automation| {
        let Ok(element) = (unsafe { automation.GetFocusedElement() }) else {
            return FocusedIdentity {
                runtime_id: None,
                editability: TargetEditability::Unknown,
                text: None,
            };
        };
        let runtime_id = unsafe { read_runtime_id(&element) };
        let editability = classify_uia_editability(extract_element_facts(&element));
        let text = with_text.then(|| read_element_text(&element)).flatten();
        FocusedIdentity {
            runtime_id,
            editability,
            text,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uia_classifier_handles_editable_readonly_and_ambiguous_controls() {
        assert_eq!(
            classify_uia_editability(UiaElementFacts {
                is_enabled: Some(false),
                control_type: Some(UIA_EditControlTypeId.0),
                ..Default::default()
            }),
            TargetEditability::NotEditable
        );
        assert_eq!(
            classify_uia_editability(UiaElementFacts {
                is_enabled: Some(true),
                control_type: Some(UIA_EditControlTypeId.0),
                value_pattern_read_only: Some(true),
                ..Default::default()
            }),
            TargetEditability::NotEditable
        );
        assert_eq!(
            classify_uia_editability(UiaElementFacts {
                is_enabled: Some(true),
                control_type: Some(UIA_ButtonControlTypeId.0),
                ..Default::default()
            }),
            TargetEditability::NotEditable
        );
        assert_eq!(
            classify_uia_editability(UiaElementFacts {
                is_enabled: Some(true),
                control_type: Some(UIA_EditControlTypeId.0),
                value_pattern_read_only: Some(false),
                ..Default::default()
            }),
            TargetEditability::Editable
        );
        assert_eq!(
            classify_uia_editability(UiaElementFacts {
                is_enabled: Some(true),
                has_text_edit_pattern: true,
                ..Default::default()
            }),
            TargetEditability::Editable
        );
        assert_eq!(
            classify_uia_editability(UiaElementFacts {
                is_enabled: Some(true),
                control_type: None,
                ..Default::default()
            }),
            TargetEditability::Unknown
        );
    }

    #[test]
    fn runtime_id_key_is_stable_and_distinguishes_ids() {
        assert_eq!(runtime_id_key(&[42, 7]), "2A.7");
        assert_eq!(runtime_id_key(&[42, 7]), runtime_id_key(&[42, 7]));
        assert_ne!(runtime_id_key(&[42, 7]), runtime_id_key(&[42, 8]));
        assert_ne!(runtime_id_key(&[42, 7]), runtime_id_key(&[420, 7]));
        assert_eq!(runtime_id_key(&[]), "");
    }
}
