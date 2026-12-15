use std::fs;
use std::path::{Component, Path, PathBuf};

use crate::error::{AppError, AppResult};

pub const ENV_DATA_DIR: &str = "VOICEDICTATION_DATA_DIR";
const DEFAULT_APP_FOLDER: &str = "VoiceDictation";

/// Resolved filesystem layout for application data, audio recordings, and logs.
#[derive(Debug, Clone)]
pub struct AppPaths {
    pub root_dir: PathBuf,
    pub data_dir: PathBuf,
    pub audio_dir: PathBuf,
    pub logs_dir: PathBuf,
    pub db_path: PathBuf,
    pub muted_sessions_path: PathBuf,
}

impl AppPaths {
    /// Resolves the root directory from `VOICEDICTATION_DATA_DIR` when non-empty,
    /// falling back to `dirs::data_dir()/VoiceDictation`, and ensures required
    /// subdirectories (`data/`, `audio/`, `logs/`) exist.
    pub fn resolve() -> AppResult<Self> {
        let root = match std::env::var_os(ENV_DATA_DIR) {
            Some(val) if !val.is_empty() => PathBuf::from(val),
            _ => {
                let base = dirs::data_dir().ok_or_else(|| {
                    AppError::io("Could not determine system application data directory")
                })?;
                base.join(DEFAULT_APP_FOLDER)
            }
        };
        Self::from_root(root)
    }

    /// Creates an `AppPaths` anchored at `root_dir` and ensures all subdirectories exist.
    /// Useful for isolated unit tests and custom data directories.
    pub fn from_root(root_dir: impl Into<PathBuf>) -> AppResult<Self> {
        let root_dir = root_dir.into();
        let data_dir = root_dir.join("data");
        let audio_dir = root_dir.join("audio");
        let logs_dir = root_dir.join("logs");

        fs::create_dir_all(&root_dir)?;
        fs::create_dir_all(&data_dir)?;
        fs::create_dir_all(&audio_dir)?;
        fs::create_dir_all(&logs_dir)?;

        let db_path = data_dir.join("app.db");
        let muted_sessions_path = data_dir.join("muted_sessions.json");

        Ok(Self {
            root_dir,
            data_dir,
            audio_dir,
            logs_dir,
            db_path,
            muted_sessions_path,
        })
    }

    /// Safely resolves a stored relative audio path inside `root_dir`.
    /// Rejects path traversal (`..`) or absolute paths outside `root_dir`.
    pub fn resolve_audio_path(&self, stored_rel_path: &str) -> Option<PathBuf> {
        let trimmed = stored_rel_path.trim();
        if trimmed.is_empty() {
            return None;
        }
        let rel = Path::new(trimmed);
        if rel.is_absolute() {
            return None;
        }
        for comp in rel.components() {
            if matches!(
                comp,
                Component::ParentDir | Component::Prefix(_) | Component::RootDir
            ) {
                return None;
            }
        }
        Some(self.root_dir.join(rel))
    }

    /// Best-effort deletion of audio files referenced by deleted/expired history rows.
    /// Silently ignores files that are already missing and logs warnings on I/O errors.
    pub fn remove_audio_files(&self, rel_paths: &[String]) {
        for rel in rel_paths {
            let Some(full_path) = self.resolve_audio_path(rel) else {
                tracing::warn!(audio_file = %rel, "Skipping invalid relative audio path during cleanup");
                continue;
            };
            if !full_path.exists() {
                continue;
            }
            if let Err(err) = fs::remove_file(&full_path) {
                tracing::warn!(
                    path = %full_path.display(),
                    error = %err,
                    "Failed to remove expired or deleted audio file"
                );
            }
        }
    }
}

#[cfg(test)]
pub(crate) fn create_test_temp_dir(prefix: &str) -> PathBuf {
    let unique = format!("{prefix}_{}", uuid::Uuid::new_v4());
    let mut candidates: Vec<PathBuf> = Vec::new();

    if let Some(cargo_tmp) = std::env::var_os("CARGO_TARGET_TMPDIR") {
        candidates.push(PathBuf::from(cargo_tmp));
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let local_temp = PathBuf::from(local).join("Temp");
        candidates.push(local_temp.join("opencode"));
        candidates.push(local_temp);
    }
    candidates.push(std::env::temp_dir());
    candidates.push(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("test-tmp"),
    );

    let mut last_err = None;
    for root in candidates {
        if !root.is_dir() && fs::create_dir_all(&root).is_err() {
            continue;
        }
        let dir = root.join(&unique);
        match fs::create_dir_all(&dir) {
            Ok(()) => return dir,
            Err(err) => last_err = Some((dir, err)),
        }
    }

    panic!(
        "Unable to create isolated test temp dir for '{prefix}': {:?}",
        last_err
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_root_creates_expected_subdirectories() {
        let base = create_test_temp_dir("voicedictation_paths_test");
        let paths = AppPaths::from_root(&base).expect("create paths");
        assert!(paths.data_dir.is_dir());
        assert!(paths.audio_dir.is_dir());
        assert!(paths.logs_dir.is_dir());
        assert_eq!(paths.db_path, base.join("data").join("app.db"));

        // Safe audio resolution
        assert_eq!(
            paths.resolve_audio_path("audio/sample.wav"),
            Some(base.join("audio/sample.wav"))
        );
        assert_eq!(paths.resolve_audio_path("../escape.wav"), None);
        assert_eq!(paths.resolve_audio_path(""), None);

        let _ = fs::remove_dir_all(&base);
    }
}
