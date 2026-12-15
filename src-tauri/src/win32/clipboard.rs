//! Safe Win32 clipboard backup, history-excluded text writes, and sequence-checked
//! restoration.

use std::ffi::c_void;
use std::ptr::copy_nonoverlapping;
use std::thread;
use std::time::Duration;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
    GetClipboardFormatNameW, GetClipboardSequenceNumber, OpenClipboard, RegisterClipboardFormatW,
    SetClipboardData,
};
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows::Win32::System::Ole::{
    CF_BITMAP, CF_DIB, CF_DIBV5, CF_ENHMETAFILE, CF_GDIOBJFIRST, CF_GDIOBJLAST, CF_METAFILEPICT,
    CF_OWNERDISPLAY, CF_PALETTE, CF_PRIVATEFIRST, CF_PRIVATELAST, CF_UNICODETEXT,
};

/// Maximum size backed up for any single clipboard format (20 MiB per R18).
pub const MAX_CLIPBOARD_FORMAT_BYTES: usize = 20 * 1024 * 1024;
/// Maximum combined size backed up across all formats on the clipboard.
pub const MAX_CLIPBOARD_TOTAL_BYTES: usize = 64 * 1024 * 1024;

const OPEN_CLIPBOARD_ATTEMPTS: usize = 10;
const OPEN_CLIPBOARD_RETRY_DELAY: Duration = Duration::from_millis(15);

/// Windows 10/11 Clipboard History & Cloud Clipboard suppression formats.
const FMT_EXCLUDE_MONITOR: &str = "ExcludeClipboardContentFromMonitorProcessing";
const FMT_CAN_INCLUDE_HISTORY: &str = "CanIncludeInClipboardHistory";
const FMT_CAN_UPLOAD_CLOUD: &str = "CanUploadToCloudClipboard";

/// Registered clipboard format names that wrap live OLE / IStream / IStorage
/// objects and cannot be safely copied as raw `HGLOBAL` byte blobs.
const UNSAFE_REGISTERED_FORMATS: &[&str] = &[
    "Ole Private Data",
    "Object Descriptor",
    "Embed Source",
    "Embedded Object",
    "Link Source",
    "Link Source Descriptor",
    "Native",
    "OwnerLink",
    "DataObject",
    "FileContents",
];

/// Display-only clipboard format IDs (`CF_DSPTEXT`..=`CF_DSPENHMETAFILE`).
const CF_DSP_FIRST: u32 = 0x0081;
const CF_DSP_LAST: u32 = 0x008E;

/// Captured binary payload for a single clipboard format.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipboardFormatEntry {
    pub format: u32,
    pub bytes: Vec<u8>,
}

/// Snapshot of every safe format on the clipboard prior to paste.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClipboardBackup {
    pub entries: Vec<ClipboardFormatEntry>,
}

/// Outcome of inspecting and backing up the current clipboard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipboardBackupOutcome {
    /// Every format on the clipboard is safely backed up (including empty clipboard).
    BackedUp(ClipboardBackup),
    /// At least one format cannot be safely backed up (OLE/GDI handle, >20 MiB,
    /// or unreadable delayed render). Callers MUST NOT call `EmptyClipboard`.
    UnsafeToOverwrite,
    /// Could not open the clipboard at all.
    OpenFailed(String),
}

/// Outcome of restoring a prior [`ClipboardBackup`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipboardRestoreOutcome {
    Restored,
    ClipboardChanged,
    Failed,
}

/// Pure planning result for deciding which formats to back up vs reject.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormatBackupPlan {
    /// Safe to back up these format IDs (auto-synthesized formats omitted).
    Backup(Vec<u32>),
    /// Found at least one format that cannot be safely copied as `HGLOBAL`.
    Unsafe { format: u32, name: Option<String> },
}

/// Classifies the enumerated clipboard formats before reading their payloads.
pub fn plan_clipboard_backup(formats: &[(u32, Option<String>)]) -> FormatBackupPlan {
    let cf_dib = u32::from(CF_DIB.0);
    let cf_dibv5 = u32::from(CF_DIBV5.0);
    let cf_bitmap = u32::from(CF_BITMAP.0);
    let cf_palette = u32::from(CF_PALETTE.0);
    let cf_metafilepict = u32::from(CF_METAFILEPICT.0);
    let cf_enhmetafile = u32::from(CF_ENHMETAFILE.0);
    let cf_ownerdisplay = u32::from(CF_OWNERDISPLAY.0);
    let cf_private_first = u32::from(CF_PRIVATEFIRST.0);
    let cf_private_last = u32::from(CF_PRIVATELAST.0);
    let cf_gdi_first = u32::from(CF_GDIOBJFIRST.0);
    let cf_gdi_last = u32::from(CF_GDIOBJLAST.0);

    let has_dib = formats
        .iter()
        .any(|(fmt, _)| *fmt == cf_dib || *fmt == cf_dibv5);

    let mut to_backup = Vec::with_capacity(formats.len());
    for (fmt, name) in formats {
        let fmt = *fmt;
        // Windows automatically synthesizes CF_BITMAP and CF_PALETTE when a DIB
        // is placed on the clipboard; restoring the DIB restores the image.
        if fmt == cf_bitmap || fmt == cf_palette {
            if has_dib {
                continue;
            }
            return FormatBackupPlan::Unsafe {
                format: fmt,
                name: name.clone(),
            };
        }
        if fmt == cf_metafilepict
            || fmt == cf_enhmetafile
            || fmt == cf_ownerdisplay
            || (CF_DSP_FIRST..=CF_DSP_LAST).contains(&fmt)
            || (cf_private_first..=cf_private_last).contains(&fmt)
            || (cf_gdi_first..=cf_gdi_last).contains(&fmt)
        {
            return FormatBackupPlan::Unsafe {
                format: fmt,
                name: name.clone(),
            };
        }
        if let Some(format_name) = name.as_deref() {
            if UNSAFE_REGISTERED_FORMATS
                .iter()
                .any(|unsafe_name| unsafe_name.eq_ignore_ascii_case(format_name))
            {
                return FormatBackupPlan::Unsafe {
                    format: fmt,
                    name: name.clone(),
                };
            }
        }
        to_backup.push(fmt);
    }

    FormatBackupPlan::Backup(to_backup)
}

/// RAII guard that keeps the Win32 clipboard open and closes it on drop.
struct ClipboardGuard;

impl ClipboardGuard {
    fn open() -> Result<Self, String> {
        let mut last_err = None;
        for attempt in 0..OPEN_CLIPBOARD_ATTEMPTS {
            match unsafe { OpenClipboard(None) } {
                Ok(()) => return Ok(Self),
                Err(err) => {
                    last_err = Some(err.to_string());
                    if attempt + 1 < OPEN_CLIPBOARD_ATTEMPTS {
                        thread::sleep(OPEN_CLIPBOARD_RETRY_DELAY);
                    }
                }
            }
        }
        Err(last_err.unwrap_or_else(|| "OpenClipboard failed".to_string()))
    }
}

impl Drop for ClipboardGuard {
    fn drop(&mut self) {
        let _ = unsafe { CloseClipboard() };
    }
}

fn format_name(format: u32) -> Option<String> {
    if format < 0xC000 {
        return None;
    }
    let mut buf = [0u16; 256];
    let len = unsafe { GetClipboardFormatNameW(format, &mut buf) };
    if len <= 0 {
        return None;
    }
    Some(String::from_utf16_lossy(&buf[..len as usize]))
}

fn register_format(name: &str) -> Option<u32> {
    let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    let id = unsafe { RegisterClipboardFormatW(PCWSTR(wide.as_ptr())) };
    (id != 0).then_some(id)
}

fn set_hglobal_bytes(format: u32, bytes: &[u8]) -> Result<(), String> {
    if bytes.is_empty() {
        return Ok(());
    }
    let hglobal = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len()) }
        .map_err(|err| format!("GlobalAlloc failed: {err}"))?;
    let ptr = unsafe { GlobalLock(hglobal) };
    if ptr.is_null() {
        let _ = unsafe { GlobalFree(Some(hglobal)) };
        return Err("GlobalLock returned null".to_string());
    }
    unsafe {
        copy_nonoverlapping(bytes.as_ptr(), ptr.cast::<u8>(), bytes.len());
        let _ = GlobalUnlock(hglobal);
    }
    if let Err(err) = unsafe { SetClipboardData(format, Some(HANDLE(hglobal.0))) } {
        let _ = unsafe { GlobalFree(Some(hglobal)) };
        return Err(format!("SetClipboardData({format}) failed: {err}"));
    }
    // Ownership of `hglobal` now belongs to the Windows clipboard.
    Ok(())
}

fn set_dword_format(name: &str, value: u32) {
    if let Some(format) = register_format(name) {
        let _ = set_hglobal_bytes(format, &value.to_ne_bytes());
    }
}

/// Returns the current Win32 clipboard sequence number.
pub fn clipboard_sequence_number() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}

/// Inspects and backs up the current clipboard contents if every format can be
/// safely copied and restored.
pub fn backup_clipboard() -> ClipboardBackupOutcome {
    let _guard = match ClipboardGuard::open() {
        Ok(guard) => guard,
        Err(err) => return ClipboardBackupOutcome::OpenFailed(err),
    };

    let mut enumerated = Vec::new();
    let mut current = 0u32;
    loop {
        current = unsafe { EnumClipboardFormats(current) };
        if current == 0 {
            break;
        }
        enumerated.push((current, format_name(current)));
    }

    let formats_to_backup = match plan_clipboard_backup(&enumerated) {
        FormatBackupPlan::Backup(list) => list,
        FormatBackupPlan::Unsafe { format, name } => {
            tracing::debug!(
                format,
                name = ?name,
                "Clipboard contains a format that cannot be safely backed up"
            );
            return ClipboardBackupOutcome::UnsafeToOverwrite;
        }
    };

    let mut entries = Vec::with_capacity(formats_to_backup.len());
    let mut total_bytes = 0usize;

    for format in formats_to_backup {
        let handle = match unsafe { GetClipboardData(format) } {
            Ok(h) if !h.is_invalid() => h,
            _ => {
                tracing::debug!(format, "GetClipboardData failed during backup");
                return ClipboardBackupOutcome::UnsafeToOverwrite;
            }
        };
        let hglobal = HGLOBAL(handle.0);
        let size = unsafe { GlobalSize(hglobal) };
        if size == 0 || size > MAX_CLIPBOARD_FORMAT_BYTES {
            tracing::debug!(
                format,
                size,
                "Skipping unsafe or oversized clipboard format"
            );
            return ClipboardBackupOutcome::UnsafeToOverwrite;
        }
        total_bytes = total_bytes.saturating_add(size);
        if total_bytes > MAX_CLIPBOARD_TOTAL_BYTES {
            tracing::debug!(total_bytes, "Clipboard backup exceeded total size ceiling");
            return ClipboardBackupOutcome::UnsafeToOverwrite;
        }
        let ptr = unsafe { GlobalLock(hglobal) };
        if ptr.is_null() {
            return ClipboardBackupOutcome::UnsafeToOverwrite;
        }
        let mut bytes = vec![0u8; size];
        unsafe {
            copy_nonoverlapping(ptr.cast::<u8>(), bytes.as_mut_ptr(), size);
            let _ = GlobalUnlock(hglobal);
        }
        entries.push(ClipboardFormatEntry { format, bytes });
    }

    ClipboardBackupOutcome::BackedUp(ClipboardBackup { entries })
}

/// Writes `text` as `CF_UNICODETEXT` and attaches Windows Clipboard History /
/// Cloud Clipboard exclusion flags so dictated text does not enter Win+V.
///
/// Returns the clipboard sequence number recorded immediately after closing the
/// clipboard.
pub fn write_text_excluding_history(text: &str) -> Result<u32, String> {
    let _guard = ClipboardGuard::open()?;
    unsafe { EmptyClipboard() }.map_err(|err| format!("EmptyClipboard failed: {err}"))?;

    let utf16: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let byte_len = utf16.len() * std::mem::size_of::<u16>();
    let hglobal = unsafe { GlobalAlloc(GMEM_MOVEABLE, byte_len) }
        .map_err(|err| format!("GlobalAlloc failed: {err}"))?;
    let ptr = unsafe { GlobalLock(hglobal) };
    if ptr.is_null() {
        let _ = unsafe { GlobalFree(Some(hglobal)) };
        return Err("GlobalLock returned null".to_string());
    }
    unsafe {
        copy_nonoverlapping(utf16.as_ptr().cast::<c_void>(), ptr, byte_len);
        let _ = GlobalUnlock(hglobal);
    }
    if let Err(err) =
        unsafe { SetClipboardData(u32::from(CF_UNICODETEXT.0), Some(HANDLE(hglobal.0))) }
    {
        let _ = unsafe { GlobalFree(Some(hglobal)) };
        return Err(format!("SetClipboardData(CF_UNICODETEXT) failed: {err}"));
    }

    set_dword_format(FMT_EXCLUDE_MONITOR, 1);
    set_dword_format(FMT_CAN_INCLUDE_HISTORY, 0);
    set_dword_format(FMT_CAN_UPLOAD_CLOUD, 0);

    drop(_guard);
    Ok(clipboard_sequence_number())
}

/// Restores `backup` only if the clipboard sequence number still matches
/// `expected_sequence`. Never overwrites content copied by the user during the
/// paste window.
pub fn restore_clipboard_if_unchanged(
    backup: &ClipboardBackup,
    expected_sequence: u32,
) -> ClipboardRestoreOutcome {
    if clipboard_sequence_number() != expected_sequence {
        return ClipboardRestoreOutcome::ClipboardChanged;
    }
    let _guard = match ClipboardGuard::open() {
        Ok(guard) => guard,
        Err(err) => {
            tracing::warn!(error = %err, "Failed to open clipboard for restoration");
            return ClipboardRestoreOutcome::Failed;
        }
    };
    if clipboard_sequence_number() != expected_sequence {
        return ClipboardRestoreOutcome::ClipboardChanged;
    }
    if let Err(err) = unsafe { EmptyClipboard() } {
        tracing::warn!(error = %err, "EmptyClipboard failed during restoration");
        return ClipboardRestoreOutcome::Failed;
    }
    for entry in &backup.entries {
        if let Err(err) = set_hglobal_bytes(entry.format, &entry.bytes) {
            tracing::warn!(
                format = entry.format,
                error = %err,
                "Failed to restore a clipboard format"
            );
        }
    }
    ClipboardRestoreOutcome::Restored
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backup_plan_accepts_text_and_synthesized_bitmap_with_dib() {
        let formats = vec![
            (u32::from(CF_UNICODETEXT.0), None),
            (u32::from(CF_DIB.0), None),
            (u32::from(CF_BITMAP.0), None),
            (u32::from(CF_PALETTE.0), None),
            (0xC100, Some("HTML Format".to_string())),
        ];
        assert_eq!(
            plan_clipboard_backup(&formats),
            FormatBackupPlan::Backup(vec![
                u32::from(CF_UNICODETEXT.0),
                u32::from(CF_DIB.0),
                0xC100,
            ])
        );
    }

    #[test]
    fn backup_plan_rejects_raw_bitmap_without_dib_and_ole_objects() {
        let raw_bitmap = vec![(u32::from(CF_BITMAP.0), None)];
        assert!(matches!(
            plan_clipboard_backup(&raw_bitmap),
            FormatBackupPlan::Unsafe { format, .. } if format == u32::from(CF_BITMAP.0)
        ));

        let ole_copy = vec![
            (u32::from(CF_UNICODETEXT.0), None),
            (0xC200, Some("Ole Private Data".to_string())),
        ];
        assert!(matches!(
            plan_clipboard_backup(&ole_copy),
            FormatBackupPlan::Unsafe { format: 0xC200, .. }
        ));

        let file_contents = vec![(0xC201, Some("FileContents".to_string()))];
        assert!(matches!(
            plan_clipboard_backup(&file_contents),
            FormatBackupPlan::Unsafe { format: 0xC201, .. }
        ));

        let enhanced_metafile = vec![(u32::from(CF_ENHMETAFILE.0), None)];
        assert!(matches!(
            plan_clipboard_backup(&enhanced_metafile),
            FormatBackupPlan::Unsafe { .. }
        ));
    }

    #[test]
    fn backup_plan_accepts_empty_clipboard() {
        assert_eq!(plan_clipboard_backup(&[]), FormatBackupPlan::Backup(vec![]));
    }
}
