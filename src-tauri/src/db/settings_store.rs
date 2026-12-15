use chrono::Utc;
use rusqlite::params;
use serde_json::{Map, Value};

use crate::db::Database;
use crate::error::{AppError, AppResult};
use crate::types::Settings;

impl Database {
    /// Loads persisted settings from the `setting` key-value table, overlaying any
    /// stored fields on top of `Settings::default()`.
    pub fn load_settings(&self) -> AppResult<Settings> {
        self.with_conn(|conn| {
            let mut merged = match serde_json::to_value(Settings::default())? {
                Value::Object(map) => map,
                _ => unreachable!("Settings always serializes to a JSON object"),
            };

            let mut stmt = conn.prepare("SELECT key, value FROM setting")?;
            let rows = stmt.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;

            for row in rows {
                let (key, raw_value) = row?;
                if !merged.contains_key(&key) {
                    continue;
                }
                match serde_json::from_str::<Value>(&raw_value) {
                    Ok(parsed) => {
                        merged.insert(key, parsed);
                    }
                    Err(err) => {
                        tracing::warn!(
                            key = %key,
                            error = %err,
                            "Ignoring malformed persisted setting value; keeping default"
                        );
                    }
                }
            }

            let settings: Settings =
                serde_json::from_value(Value::Object(merged)).unwrap_or_else(|err| {
                    tracing::warn!(
                        error = %err,
                        "Failed to deserialize merged settings; falling back to defaults"
                    );
                    Settings::default()
                });
            Ok(settings)
        })
    }

    /// Persists every top-level field of `settings` atomically in a single transaction.
    pub fn save_settings(&self, settings: &Settings) -> AppResult<()> {
        let map: Map<String, Value> = match serde_json::to_value(settings)? {
            Value::Object(m) => m,
            _ => {
                return Err(AppError::internal(
                    "Settings did not serialize to an object",
                ))
            }
        };

        let now_ms = Utc::now().timestamp_millis();

        self.with_conn(|conn| {
            let tx = conn.transaction()?;
            {
                let mut stmt = tx.prepare(
                    "INSERT INTO setting (key, value, updated_at)
                     VALUES (?1, ?2, ?3)
                     ON CONFLICT(key) DO UPDATE SET
                        value = excluded.value,
                        updated_at = excluded.updated_at",
                )?;
                for (key, value) in &map {
                    let encoded = serde_json::to_string(value)?;
                    stmt.execute(params![key, encoded, now_ms])?;
                }
            }
            tx.commit()?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{HistoryRetention, ThemeSetting, UiLanguage};

    #[test]
    fn settings_round_trip_in_sqlite() {
        let db = Database::open_in_memory().expect("open db");
        // Empty table returns defaults
        let initial = db.load_settings().expect("load defaults");
        assert_eq!(initial, Settings::default());

        let mut modified = Settings {
            theme: ThemeSetting::Dark,
            ui_language: UiLanguage::En,
            typing_baseline_cpm: 65,
            history_retention: HistoryRetention::Days7,
            input_device_id: Some("mic-usb-01".to_string()),
            ..Settings::default()
        };
        modified.asr.url = "wss://asr.example.test/ws".to_string();
        modified.hotkeys.dictate = vec![vec!["RightCtrl".to_string()]];

        db.save_settings(&modified).expect("save settings");
        let reloaded = db.load_settings().expect("reload settings");
        assert_eq!(reloaded, modified);
    }
}
