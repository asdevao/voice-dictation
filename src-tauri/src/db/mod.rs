pub mod history;
pub mod hot_words;
pub mod settings_store;
pub mod usage;

use std::path::Path;
use std::sync::{Arc, Mutex};

use rusqlite::Connection;

use crate::error::{AppError, AppResult};

const SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS history (
    id TEXT PRIMARY KEY,
    created_at INTEGER NOT NULL,
    mode TEXT NOT NULL,
    source_text TEXT NOT NULL DEFAULT '',
    result_text TEXT NOT NULL DEFAULT '',
    target_language TEXT,
    context_text TEXT,
    app_name TEXT,
    duration_ms INTEGER NOT NULL DEFAULT 0,
    char_count INTEGER NOT NULL DEFAULT 0,
    polish_applied INTEGER NOT NULL DEFAULT 0,
    status TEXT NOT NULL,
    failure_code TEXT,
    failure_retryable INTEGER NOT NULL DEFAULT 0,
    audio_file TEXT,
    audio_save_failed INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS history_created ON history(created_at DESC);
CREATE INDEX IF NOT EXISTS history_mode_created ON history(mode, created_at DESC);

CREATE TABLE IF NOT EXISTS hot_word (
    id TEXT PRIMARY KEY,
    word TEXT NOT NULL UNIQUE COLLATE NOCASE,
    source TEXT NOT NULL,
    created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS hot_word_created ON hot_word(created_at DESC);

CREATE TABLE IF NOT EXISTS setting (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS daily_usage (
    date TEXT NOT NULL,
    mode TEXT NOT NULL,
    session_count INTEGER NOT NULL DEFAULT 0,
    char_count INTEGER NOT NULL DEFAULT 0,
    duration_ms INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (date, mode)
);
"#;

/// Thread-safe handle to the SQLite database.
///
/// `rusqlite::Connection` is `Send` but not `Sync`, so all callers should run
/// database work inside `tokio::task::spawn_blocking` when invoked from async commands
/// and never hold the mutex across `.await`.
#[derive(Clone)]
pub struct Database {
    conn: Arc<Mutex<Connection>>,
}

impl Database {
    /// Opens (or creates) the SQLite database file at `path`, enables WAL mode and
    /// foreign keys, and runs idempotent schema migrations.
    pub fn open(path: &Path) -> AppResult<Self> {
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        Self::init_connection(conn)
    }

    /// Opens an isolated in-memory SQLite database for unit tests.
    pub fn open_in_memory() -> AppResult<Self> {
        let conn = Connection::open_in_memory()?;
        Self::init_connection(conn)
    }

    fn init_connection(conn: Connection) -> AppResult<Self> {
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "busy_timeout", 5000)?;
        run_migrations(&conn)?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    pub fn with_conn<F, T>(&self, f: F) -> AppResult<T>
    where
        F: FnOnce(&mut Connection) -> AppResult<T>,
    {
        let mut guard = self
            .conn
            .lock()
            .map_err(|_| AppError::db("Database mutex poisoned"))?;
        f(&mut guard)
    }
}

pub(crate) fn run_migrations(conn: &Connection) -> AppResult<()> {
    conn.execute_batch(SCHEMA_SQL)?;

    // Idempotent column check for `history.audio_save_failed` in case an existing DB
    // was created from an earlier schema revision.
    let mut has_audio_save_failed = false;
    {
        let mut stmt = conn.prepare("PRAGMA table_info(history)")?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(1))?;
        for col in rows {
            if col? == "audio_save_failed" {
                has_audio_save_failed = true;
                break;
            }
        }
    }
    if !has_audio_save_failed {
        conn.execute(
            "ALTER TABLE history ADD COLUMN audio_save_failed INTEGER NOT NULL DEFAULT 0",
            [],
        )?;
    }

    Ok(())
}

/// Escapes `%`, `_`, and `\` for SQLite `LIKE ... ESCAPE '\'` searches.
pub(crate) fn escape_like_pattern(query: &str) -> String {
    let mut escaped = String::with_capacity(query.len() + 2);
    escaped.push('%');
    for ch in query.chars() {
        match ch {
            '\\' | '%' | '_' => {
                escaped.push('\\');
                escaped.push(ch);
            }
            _ => escaped.push(ch),
        }
    }
    escaped.push('%');
    escaped
}

/// Parses a composite cursor formatted as `"{created_at}:{id}"`.
pub(crate) fn parse_cursor(cursor: &str) -> AppResult<(i64, String)> {
    let (ts_part, id_part) = cursor
        .split_once(':')
        .ok_or_else(|| AppError::invalid_arg("Invalid pagination cursor format"))?;
    let ts = ts_part
        .parse::<i64>()
        .map_err(|_| AppError::invalid_arg("Invalid timestamp in pagination cursor"))?;
    if id_part.is_empty() {
        return Err(AppError::invalid_arg("Missing id in pagination cursor"));
    }
    Ok((ts, id_part.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migration_creates_all_tables_and_is_idempotent() {
        let db = Database::open_in_memory().expect("open in-memory db");
        // Running migrations a second time must succeed without error
        db.with_conn(|conn| {
            run_migrations(conn)?;

            let mut stmt =
                conn.prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")?;
            let tables: Vec<String> = stmt
                .query_map([], |r| r.get(0))?
                .collect::<Result<Vec<_>, _>>()?;

            assert!(tables.contains(&"history".to_string()));
            assert!(tables.contains(&"hot_word".to_string()));
            assert!(tables.contains(&"setting".to_string()));
            assert!(tables.contains(&"daily_usage".to_string()));
            Ok(())
        })
        .expect("verify tables");
    }
}
