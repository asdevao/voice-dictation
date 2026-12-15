use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Unified IPC error payload serialized as `{ "code": "...", "message": "..." }`.
///
/// Frontend resolves user-visible copy via `code`; `message` is English diagnostic text
/// intended for logs and the diagnostics view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Error)]
#[serde(rename_all = "camelCase")]
#[error("[{code}] {message}")]
pub struct AppError {
    pub code: String,
    pub message: String,
}

pub type AppResult<T> = Result<T, AppError>;

impl AppError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }

    pub fn invalid_arg(message: impl Into<String>) -> Self {
        Self::new("invalidArgument", message)
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new("notFound", message)
    }

    pub fn db(message: impl Into<String>) -> Self {
        Self::new("dbError", message)
    }

    pub fn io(message: impl Into<String>) -> Self {
        Self::new("ioError", message)
    }

    pub fn not_implemented(message: impl Into<String>) -> Self {
        Self::new("notImplemented", message)
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::new("internal", message)
    }

    pub fn window(message: impl Into<String>) -> Self {
        Self::new("windowError", message)
    }

    pub fn invalid_hotkey(message: impl Into<String>) -> Self {
        Self::new("invalidHotkey", message)
    }

    pub fn reserved_hotkey(message: impl Into<String>) -> Self {
        Self::new("reservedHotkey", message)
    }

    pub fn duplicate_hotkey(message: impl Into<String>) -> Self {
        Self::new("duplicateHotkey", message)
    }

    pub fn too_many_keys(message: impl Into<String>) -> Self {
        Self::new("tooManyKeys", message)
    }

    pub fn duplicate_binding(message: impl Into<String>) -> Self {
        Self::new("duplicateBinding", message)
    }
}

impl From<rusqlite::Error> for AppError {
    fn from(err: rusqlite::Error) -> Self {
        Self::db(err.to_string())
    }
}

impl From<std::io::Error> for AppError {
    fn from(err: std::io::Error) -> Self {
        Self::io(err.to_string())
    }
}

impl From<serde_json::Error> for AppError {
    fn from(err: serde_json::Error) -> Self {
        Self::invalid_arg(format!("JSON serialization error: {err}"))
    }
}

impl From<tauri::Error> for AppError {
    fn from(err: tauri::Error) -> Self {
        Self::window(err.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_to_code_and_message_camel_case() {
        let err = AppError::invalid_hotkey("Fn key is not supported on Windows");
        let json = serde_json::to_value(&err).expect("serialize AppError");
        assert_eq!(json["code"], "invalidHotkey");
        assert_eq!(json["message"], "Fn key is not supported on Windows");
    }
}
