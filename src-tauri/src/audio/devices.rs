//! Input device enumeration and microphone checks (cpal WASAPI host).

use std::fmt;
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait};

use crate::audio::capture::{probe_level, AudioFormat};
use crate::types::{InputDevice, TestResult};

/// How long `check_microphone` listens for a signal.
pub const CHECK_DURATION: Duration = Duration::from_millis(400);
/// Minimum peak level considered an audible microphone signal.
pub const SIGNAL_LEVEL_THRESHOLD: f32 = 0.02;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceError {
    /// The configured device id does not exist any more.
    NotFound(String),
    /// No usable input device exists or the stream could not be opened.
    Unavailable(String),
    /// Unexpected backend failure.
    Backend(String),
}

impl DeviceError {
    /// Code shared with the `check_microphone` result (`notFound` / `unavailable`).
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotFound(_) => "notFound",
            Self::Unavailable(_) | Self::Backend(_) => "unavailable",
        }
    }

    pub fn from_cpal(err: cpal::Error) -> Self {
        match err.kind() {
            cpal::ErrorKind::DeviceNotAvailable
            | cpal::ErrorKind::DeviceChanged
            | cpal::ErrorKind::DeviceBusy
            | cpal::ErrorKind::HostUnavailable
            | cpal::ErrorKind::StreamInvalidated
            | cpal::ErrorKind::PermissionDenied
            | cpal::ErrorKind::RealtimeDenied => Self::Unavailable(err.to_string()),
            _ => Self::Backend(err.to_string()),
        }
    }
}

impl fmt::Display for DeviceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound(id) => write!(f, "Microphone not found: {id}"),
            Self::Unavailable(message) => write!(f, "Microphone unavailable: {message}"),
            Self::Backend(message) => write!(f, "Audio backend error: {message}"),
        }
    }
}

impl std::error::Error for DeviceError {}

/// An input device selected by id or by system default.
pub struct ResolvedInputDevice {
    pub device: cpal::Device,
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

fn device_name(device: &cpal::Device) -> String {
    device
        .description()
        .map(|description| description.name().to_string())
        .unwrap_or_else(|_| "Microphone".to_string())
}

fn default_input_id(host: &cpal::Host) -> Option<String> {
    host.default_input_device()?
        .id()
        .ok()
        .map(|id| id.id().to_string())
}

/// Lists every input device. Device ids are the stable endpoint ids reported by
/// the audio backend; the default device is listed first.
pub fn list_input_devices() -> Result<Vec<InputDevice>, String> {
    let host = cpal::default_host();
    let default_id = default_input_id(&host);
    let devices = host
        .input_devices()
        .map_err(|err| format!("Failed to enumerate microphones: {err}"))?;
    let mut result = Vec::new();
    for device in devices {
        if !device.supports_input() {
            continue;
        }
        let Ok(id) = device.id() else {
            continue;
        };
        let format = device
            .default_input_config()
            .ok()
            .map(|config| AudioFormat {
                sample_rate: config.sample_rate(),
                channels: config.channels(),
            });
        result.push(InputDevice {
            id: id.id().to_string(),
            name: device_name(&device),
            is_default: default_id.as_deref() == Some(id.id()),
            sample_rate: format.map(|format| format.sample_rate),
            channels: format.map(|format| format.channels),
        });
    }
    result.sort_by(|left, right| {
        right
            .is_default
            .cmp(&left.is_default)
            .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
    });
    Ok(result)
}

/// Resolves the preferred device by id, falling back to the system default when
/// no id is given. A missing id yields [`DeviceError::NotFound`].
pub fn resolve_input_device(
    preferred_id: Option<&str>,
) -> Result<ResolvedInputDevice, DeviceError> {
    let host = cpal::default_host();
    let default_id = default_input_id(&host);
    let wanted = preferred_id.map(str::trim).filter(|id| !id.is_empty());
    let Some(wanted) = wanted else {
        let Some(device) = host.default_input_device() else {
            return Err(DeviceError::Unavailable(
                "No default input device is available".to_string(),
            ));
        };
        let id = device
            .id()
            .map(|id| id.id().to_string())
            .unwrap_or_default();
        let name = device_name(&device);
        return Ok(ResolvedInputDevice {
            device,
            id,
            name,
            is_default: true,
        });
    };
    let devices = host.input_devices().map_err(DeviceError::from_cpal)?;
    for device in devices {
        if !device.supports_input() {
            continue;
        }
        let Ok(id) = device.id() else {
            continue;
        };
        if id.id() == wanted {
            let name = device_name(&device);
            return Ok(ResolvedInputDevice {
                device,
                id: wanted.to_string(),
                name,
                is_default: default_id.as_deref() == Some(wanted),
            });
        }
    }
    Err(DeviceError::NotFound(wanted.to_string()))
}

/// Opens the selected microphone for a short moment and reports whether it
/// delivers a signal. `code` is `ok`, `noSignal`, `notFound` or `unavailable`.
pub fn check_microphone(device_id: Option<&str>) -> TestResult {
    let started = Instant::now();
    let device_label = device_id.unwrap_or("default microphone");
    match probe_level(device_id, CHECK_DURATION) {
        Ok(probe) => {
            let ok = probe.peak_level >= SIGNAL_LEVEL_THRESHOLD;
            let code = if ok { "ok" } else { "noSignal" };
            let message = if ok {
                format!("Microphone signal detected (level {:.2})", probe.peak_level)
            } else {
                "No signal detected from the microphone".to_string()
            };
            TestResult {
                ok,
                code: code.to_string(),
                message,
                elapsed_ms: started.elapsed().as_millis() as u64,
            }
        }
        Err(err) => TestResult {
            ok: false,
            code: err.code().to_string(),
            message: format!("{err} (device: {device_label})"),
            elapsed_ms: started.elapsed().as_millis() as u64,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_error_codes_match_the_ipc_contract() {
        assert_eq!(DeviceError::NotFound("x".to_string()).code(), "notFound");
        assert_eq!(
            DeviceError::Unavailable("y".to_string()).code(),
            "unavailable"
        );
        assert_eq!(DeviceError::Backend("z".to_string()).code(), "unavailable");
        let message = DeviceError::NotFound("mic-1".to_string()).to_string();
        assert!(message.contains("mic-1"), "{message}");
    }

    #[test]
    fn device_listing_runs_without_panicking() {
        // Hardware independent: enumeration must always produce a result value.
        let result = list_input_devices();
        assert!(result.is_ok(), "{result:?}");
    }

    #[test]
    fn missing_device_is_reported_as_not_found() {
        let error = match resolve_input_device(Some("voice-dictation-no-such-device")) {
            Ok(_) => panic!("unknown ids never resolve"),
            Err(error) => error,
        };
        assert_eq!(
            error,
            DeviceError::NotFound("voice-dictation-no-such-device".to_string())
        );
        assert_eq!(error.code(), "notFound");
    }
}
