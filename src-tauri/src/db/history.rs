use chrono::{Local, TimeZone};
use rusqlite::{params, types::Value as SqlValue, Connection, Row, Transaction};

use crate::db::{escape_like_pattern, parse_cursor, Database};
use crate::error::{AppError, AppResult};
use crate::types::{
    HistoryDetail, HistoryItem, HistoryRetention, HistoryStatus, ListHistoryReq, Mode, ModeFilter,
    NewHistoryRecord, Page,
};

const DEFAULT_PAGE_LIMIT: usize = 20;
const MAX_PAGE_LIMIT: usize = 200;

/// Fields of a history record that a retry is allowed to replace.
#[derive(Debug, Clone)]
pub struct HistoryRetryUpdate {
    pub result_text: String,
    pub char_count: i64,
    pub polish_applied: bool,
    pub status: HistoryStatus,
    pub failure_code: Option<String>,
    pub failure_retryable: bool,
    /// Recognized text when the retry re-ran the speech recognition;
    /// `None` keeps the stored source text.
    pub source_text: Option<String>,
}

impl Database {
    /// Inserts a history record (unless `retention == HistoryRetention::Never`) and
    /// updates `daily_usage` inside the SAME SQLite transaction.
    ///
    /// Also runs retention cleanup in the same transaction when retention is bounded,
    /// returning relative audio file paths of any expired rows for disk cleanup.
    pub fn insert_history_with_usage(
        &self,
        record: &NewHistoryRecord,
        retention: HistoryRetention,
    ) -> AppResult<Vec<String>> {
        let local_date = timestamp_ms_to_local_date(record.created_at);

        self.with_conn(|conn| {
            let tx = conn.transaction()?;

            if record.status == HistoryStatus::Success {
                tx.execute(
                    "INSERT INTO daily_usage (date, mode, session_count, char_count, duration_ms)
                     VALUES (?1, ?2, 1, ?3, ?4)
                     ON CONFLICT(date, mode) DO UPDATE SET
                        session_count = session_count + 1,
                        char_count = char_count + excluded.char_count,
                        duration_ms = duration_ms + excluded.duration_ms",
                    params![
                        local_date,
                        record.mode.as_str(),
                        record.char_count.max(0),
                        record.duration_ms.max(0),
                    ],
                )?;
            }

            if retention != HistoryRetention::Never {
                tx.execute(
                    "INSERT INTO history (
                        id, created_at, mode, source_text, result_text,
                        target_language, context_text, app_name,
                        duration_ms, char_count, polish_applied,
                        status, failure_code, failure_retryable,
                        audio_file, audio_save_failed
                    ) VALUES (
                        ?1, ?2, ?3, ?4, ?5,
                        ?6, ?7, ?8,
                        ?9, ?10, ?11,
                        ?12, ?13, ?14,
                        ?15, ?16
                    )",
                    params![
                        record.id,
                        record.created_at,
                        record.mode.as_str(),
                        record.source_text,
                        record.result_text,
                        record.target_language,
                        record.context_text,
                        record.app_name,
                        record.duration_ms,
                        record.char_count,
                        i32::from(record.polish_applied),
                        record.status.as_str(),
                        record.failure_code,
                        i32::from(record.failure_retryable),
                        record.audio_file,
                        i32::from(record.audio_save_failed),
                    ],
                )?;
            }

            let expired_audio = cleanup_retention_in_tx(&tx, retention, record.created_at)?;
            tx.commit()?;
            Ok(expired_audio)
        })
    }

    /// Lists history items ordered by `created_at DESC, id DESC` with optional mode
    /// filter, `LIKE` search on `source_text` and `result_text`, and cursor pagination.
    pub fn list_history(&self, req: &ListHistoryReq) -> AppResult<Page<HistoryItem>> {
        let limit = if req.limit == 0 {
            DEFAULT_PAGE_LIMIT
        } else {
            req.limit.min(MAX_PAGE_LIMIT)
        };
        let fetch_limit = (limit + 1) as i64;

        let cursor_pair = match req.cursor.as_deref().map(str::trim) {
            Some(c) if !c.is_empty() => Some(parse_cursor(c)?),
            _ => None,
        };

        let query_trimmed = req.query.trim();
        let like_pattern = if query_trimmed.is_empty() {
            None
        } else {
            Some(escape_like_pattern(query_trimmed))
        };

        self.with_conn(|conn| {
            let mut sql = String::from(
                "SELECT id, created_at, mode, source_text, result_text,
                        target_language, context_text, app_name,
                        duration_ms, char_count, polish_applied,
                        status, failure_code, failure_retryable,
                        audio_file, audio_save_failed
                 FROM history
                 WHERE status != 'cancelled'",
            );
            let mut bind_vals: Vec<SqlValue> = Vec::new();

            match req.mode {
                ModeFilter::All => {}
                ModeFilter::Dictate => {
                    sql.push_str(" AND mode = ?");
                    bind_vals.push(SqlValue::Text("dictate".to_string()));
                }
                ModeFilter::Translate => {
                    sql.push_str(" AND mode = ?");
                    bind_vals.push(SqlValue::Text("translate".to_string()));
                }
            }

            if let Some(pattern) = like_pattern {
                sql.push_str(
                    " AND (source_text LIKE ? ESCAPE '\\' OR result_text LIKE ? ESCAPE '\\')",
                );
                bind_vals.push(SqlValue::Text(pattern.clone()));
                bind_vals.push(SqlValue::Text(pattern));
            }

            if let Some((cursor_ts, cursor_id)) = cursor_pair {
                sql.push_str(" AND (created_at < ? OR (created_at = ? AND id < ?))");
                bind_vals.push(SqlValue::Integer(cursor_ts));
                bind_vals.push(SqlValue::Integer(cursor_ts));
                bind_vals.push(SqlValue::Text(cursor_id));
            }

            sql.push_str(" ORDER BY created_at DESC, id DESC LIMIT ?");
            bind_vals.push(SqlValue::Integer(fetch_limit));

            let mut stmt = conn.prepare(&sql)?;
            let mut items: Vec<HistoryItem> = stmt
                .query_map(rusqlite::params_from_iter(bind_vals), map_history_item)?
                .collect::<Result<Vec<_>, _>>()?;

            let next_cursor = if items.len() > limit {
                items.truncate(limit);
                items
                    .last()
                    .map(|last| format!("{}:{}", last.created_at, last.id))
            } else {
                None
            };

            Ok(Page { items, next_cursor })
        })
    }

    pub fn get_history(&self, id: &str) -> AppResult<HistoryDetail> {
        self.with_conn(|conn| get_history_inner(conn, id))
    }

    /// Loads several history records by id (any order). Unknown ids are skipped.
    pub fn get_history_items(&self, ids: &[String]) -> AppResult<Vec<HistoryItem>> {
        self.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, created_at, mode, source_text, result_text,
                        target_language, context_text, app_name,
                        duration_ms, char_count, polish_applied,
                        status, failure_code, failure_retryable,
                        audio_file, audio_save_failed
                 FROM history
                 WHERE id = ?1",
            )?;
            let mut items = Vec::with_capacity(ids.len());
            for id in ids {
                let mut rows = stmt.query(params![id])?;
                if let Some(row) = rows.next()? {
                    items.push(map_history_item(row)?);
                }
            }
            Ok(items)
        })
    }

    /// Applies the outcome of a retried polish/translation (or of a repeated
    /// speech recognition) to an existing record and returns the updated item.
    pub fn update_history_retry_result(
        &self,
        id: &str,
        update: &HistoryRetryUpdate,
    ) -> AppResult<HistoryItem> {
        self.with_conn(|conn| {
            conn.execute(
                "UPDATE history
                 SET result_text = ?2,
                     char_count = ?3,
                     polish_applied = ?4,
                     status = ?5,
                     failure_code = ?6,
                     failure_retryable = ?7,
                     source_text = COALESCE(?8, source_text)
                 WHERE id = ?1",
                params![
                    id,
                    update.result_text,
                    update.char_count.max(0),
                    i32::from(update.polish_applied),
                    update.status.as_str(),
                    update.failure_code,
                    i32::from(update.failure_retryable),
                    update.source_text,
                ],
            )?;
            get_history_inner(conn, id).map(|detail| detail.item)
        })
    }

    /// Deletes history rows matching `ids` in a single transaction and returns any
    /// non-empty relative `audio_file` paths so callers can delete them from disk.
    pub fn delete_history(&self, ids: &[String]) -> AppResult<Vec<String>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }

        self.with_conn(|conn| {
            let tx = conn.transaction()?;
            let mut audio_paths = Vec::new();
            {
                let mut select_stmt = tx.prepare("SELECT audio_file FROM history WHERE id = ?1")?;
                let mut delete_stmt = tx.prepare("DELETE FROM history WHERE id = ?1")?;

                for id in ids {
                    if let Ok(Some(audio)) =
                        select_stmt.query_row(params![id], |r| r.get::<_, Option<String>>(0))
                    {
                        if !audio.trim().is_empty() {
                            audio_paths.push(audio);
                        }
                    }
                    delete_stmt.execute(params![id])?;
                }
            }
            tx.commit()?;
            Ok(audio_paths)
        })
    }

    /// Clears history rows matching `mode` (`all`, `dictate`, or `translate`) and
    /// returns associated relative `audio_file` paths for disk cleanup.
    pub fn clear_history(&self, mode: ModeFilter) -> AppResult<Vec<String>> {
        self.with_conn(|conn| {
            let tx = conn.transaction()?;
            let audio_paths = match mode {
                ModeFilter::All => {
                    let paths = collect_audio_paths(
                        &tx,
                        "SELECT audio_file FROM history WHERE audio_file IS NOT NULL AND audio_file != ''",
                        [],
                    )?;
                    tx.execute("DELETE FROM history", [])?;
                    paths
                }
                ModeFilter::Dictate => {
                    let paths = collect_audio_paths(
                        &tx,
                        "SELECT audio_file FROM history WHERE mode = 'dictate' AND audio_file IS NOT NULL AND audio_file != ''",
                        [],
                    )?;
                    tx.execute("DELETE FROM history WHERE mode = 'dictate'", [])?;
                    paths
                }
                ModeFilter::Translate => {
                    let paths = collect_audio_paths(
                        &tx,
                        "SELECT audio_file FROM history WHERE mode = 'translate' AND audio_file IS NOT NULL AND audio_file != ''",
                        [],
                    )?;
                    tx.execute("DELETE FROM history WHERE mode = 'translate'", [])?;
                    paths
                }
            };
            tx.commit()?;
            Ok(audio_paths)
        })
    }

    /// Deletes history rows older than the configured retention period relative to
    /// `now_ms`, returning relative `audio_file` paths of deleted rows for disk cleanup.
    ///
    /// Note: `Forever` and `Never` ("do not save new records") do not purge existing rows.
    pub fn cleanup_retention(
        &self,
        retention: HistoryRetention,
        now_ms: i64,
    ) -> AppResult<Vec<String>> {
        self.with_conn(|conn| {
            let tx = conn.transaction()?;
            let removed = cleanup_retention_in_tx(&tx, retention, now_ms)?;
            tx.commit()?;
            Ok(removed)
        })
    }
}

fn cleanup_retention_in_tx(
    tx: &Transaction<'_>,
    retention: HistoryRetention,
    now_ms: i64,
) -> AppResult<Vec<String>> {
    let Some(window_ms) = retention.duration_ms() else {
        return Ok(Vec::new());
    };
    let cutoff = now_ms.saturating_sub(window_ms);

    let paths = collect_audio_paths(
        tx,
        "SELECT audio_file FROM history WHERE created_at < ?1 AND audio_file IS NOT NULL AND audio_file != ''",
        params![cutoff],
    )?;
    tx.execute("DELETE FROM history WHERE created_at < ?1", params![cutoff])?;
    Ok(paths)
}

fn collect_audio_paths<P: rusqlite::Params>(
    tx: &Transaction<'_>,
    sql: &str,
    params: P,
) -> AppResult<Vec<String>> {
    let mut stmt = tx.prepare(sql)?;
    let rows = stmt.query_map(params, |r| r.get::<_, String>(0))?;
    let mut paths = Vec::new();
    for path in rows {
        let p = path?;
        if !p.trim().is_empty() {
            paths.push(p);
        }
    }
    Ok(paths)
}

fn get_history_inner(conn: &Connection, id: &str) -> AppResult<HistoryDetail> {
    let mut stmt = conn.prepare(
        "SELECT id, created_at, mode, source_text, result_text,
                target_language, context_text, app_name,
                duration_ms, char_count, polish_applied,
                status, failure_code, failure_retryable,
                audio_file, audio_save_failed
         FROM history
         WHERE id = ?1",
    )?;
    let mut rows = stmt.query(params![id])?;
    let Some(row) = rows.next()? else {
        return Err(AppError::not_found(format!("History item not found: {id}")));
    };
    let item = map_history_item(row)?;
    let audio_path: Option<String> = row.get(14)?;
    let audio_path = audio_path.filter(|s| !s.trim().is_empty());
    Ok(HistoryDetail { item, audio_path })
}

fn map_history_item(row: &Row<'_>) -> rusqlite::Result<HistoryItem> {
    let mode_str: String = row.get(2)?;
    let status_str: String = row.get(11)?;
    let audio_file: Option<String> = row.get(14)?;
    let has_audio = audio_file
        .as_deref()
        .is_some_and(|path| !path.trim().is_empty());

    Ok(HistoryItem {
        id: row.get(0)?,
        created_at: row.get(1)?,
        mode: Mode::parse(&mode_str).unwrap_or(Mode::Dictate),
        source_text: row.get(3)?,
        result_text: row.get(4)?,
        target_language: row.get(5)?,
        context_text: row.get(6)?,
        app_name: row.get(7)?,
        duration_ms: row.get(8)?,
        char_count: row.get(9)?,
        polish_applied: row.get::<_, i64>(10)? != 0,
        status: HistoryStatus::parse(&status_str).unwrap_or(HistoryStatus::Failed),
        failure_code: row.get(12)?,
        failure_retryable: row.get::<_, i64>(13)? != 0,
        has_audio,
        audio_save_failed: row.get::<_, i64>(15)? != 0,
    })
}

pub(crate) fn timestamp_ms_to_local_date(ts_ms: i64) -> String {
    match Local.timestamp_millis_opt(ts_ms).single() {
        Some(dt) => dt.format("%Y-%m-%d").to_string(),
        None => Local::now().format("%Y-%m-%d").to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::AppPaths;
    use std::fs;

    fn sample_record(
        id: &str,
        created_at: i64,
        mode: Mode,
        source: &str,
        result: &str,
        audio_file: Option<&str>,
    ) -> NewHistoryRecord {
        NewHistoryRecord {
            id: id.to_string(),
            created_at,
            mode,
            source_text: source.to_string(),
            result_text: result.to_string(),
            target_language: if mode == Mode::Translate {
                Some("en".to_string())
            } else {
                None
            },
            context_text: None,
            app_name: Some("notepad.exe".to_string()),
            duration_ms: 3000,
            char_count: result.chars().count() as i64,
            polish_applied: mode == Mode::Dictate,
            status: HistoryStatus::Success,
            failure_code: None,
            failure_retryable: false,
            audio_file: audio_file.map(ToString::to_string),
            audio_save_failed: false,
        }
    }

    #[test]
    fn transactional_insert_updates_daily_usage_and_supports_filter_search_pagination() {
        let db = Database::open_in_memory().expect("open db");
        let base_ts: i64 = 1_765_584_000_000; // Fixed timestamp

        let r1 = sample_record(
            "h1",
            base_ts + 1000,
            Mode::Dictate,
            "原始语音内容",
            "润色后的文本",
            Some("audio/h1.wav"),
        );
        let r2 = sample_record(
            "h2",
            base_ts + 2000,
            Mode::Translate,
            "你好世界",
            "Hello world",
            Some("audio/h2.wav"),
        );
        let r3 = sample_record(
            "h3",
            base_ts + 3000,
            Mode::Dictate,
            "关于 Rust 的笔记",
            "Rust 学习总结",
            None,
        );

        db.insert_history_with_usage(&r1, HistoryRetention::Forever)
            .expect("insert r1");
        db.insert_history_with_usage(&r2, HistoryRetention::Forever)
            .expect("insert r2");
        db.insert_history_with_usage(&r3, HistoryRetention::Forever)
            .expect("insert r3");

        // Verify daily_usage updated transactionally
        let date_str = timestamp_ms_to_local_date(base_ts + 1000);
        db.with_conn(|conn| {
            let (sessions, chars): (i64, i64) = conn.query_row(
                "SELECT session_count, char_count FROM daily_usage WHERE date = ?1 AND mode = 'dictate'",
                params![date_str],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            assert_eq!(sessions, 2);
            assert_eq!(chars, r1.char_count + r3.char_count);
            Ok(())
        })
        .expect("check daily_usage");

        // Cursor pagination (page size 2)
        let page1 = db
            .list_history(&ListHistoryReq {
                mode: ModeFilter::All,
                query: String::new(),
                cursor: None,
                limit: 2,
            })
            .expect("page1");
        assert_eq!(page1.items.len(), 2);
        assert_eq!(page1.items[0].id, "h3");
        assert_eq!(page1.items[1].id, "h2");
        assert!(page1.next_cursor.is_some());

        let page2 = db
            .list_history(&ListHistoryReq {
                mode: ModeFilter::All,
                query: String::new(),
                cursor: page1.next_cursor,
                limit: 2,
            })
            .expect("page2");
        assert_eq!(page2.items.len(), 1);
        assert_eq!(page2.items[0].id, "h1");
        assert!(page2.next_cursor.is_none());

        // Mode filter
        let tr = db
            .list_history(&ListHistoryReq {
                mode: ModeFilter::Translate,
                query: String::new(),
                cursor: None,
                limit: 10,
            })
            .expect("translate filter");
        assert_eq!(tr.items.len(), 1);
        assert_eq!(tr.items[0].id, "h2");

        // LIKE search matches both source_text and result_text
        let by_source = db
            .list_history(&ListHistoryReq {
                mode: ModeFilter::All,
                query: "原始语音".to_string(),
                cursor: None,
                limit: 10,
            })
            .expect("search source");
        assert_eq!(by_source.items.len(), 1);
        assert_eq!(by_source.items[0].id, "h1");

        let by_result = db
            .list_history(&ListHistoryReq {
                mode: ModeFilter::All,
                query: "Hello".to_string(),
                cursor: None,
                limit: 10,
            })
            .expect("search result");
        assert_eq!(by_result.items.len(), 1);
        assert_eq!(by_result.items[0].id, "h2");

        // Get detail
        let detail = db.get_history("h1").expect("get detail");
        assert!(detail.item.has_audio);
        assert_eq!(detail.audio_path.as_deref(), Some("audio/h1.wav"));

        // Batch delete returns audio paths
        let removed_audio = db
            .delete_history(&["h1".to_string(), "h3".to_string()])
            .expect("delete batch");
        assert_eq!(removed_audio, vec!["audio/h1.wav".to_string()]);

        // Clear remaining by mode
        let cleared_audio = db
            .clear_history(ModeFilter::Translate)
            .expect("clear translate");
        assert_eq!(cleared_audio, vec!["audio/h2.wav".to_string()]);

        let empty = db
            .list_history(&ListHistoryReq {
                mode: ModeFilter::All,
                query: String::new(),
                cursor: None,
                limit: 10,
            })
            .expect("list empty");
        assert!(empty.items.is_empty());
    }

    #[test]
    fn retention_never_skips_history_row_but_updates_usage_and_cleanup_removes_expired_files() {
        let base = crate::paths::create_test_temp_dir("voicedictation_retention_test");
        let paths = AppPaths::from_root(&base).expect("paths");
        let db = Database::open(&paths.db_path).expect("open db");

        let now_ms: i64 = 1_765_600_000_000;
        let old_ts = now_ms - 10 * 24 * 60 * 60 * 1000; // 10 days ago
        let recent_ts = now_ms - 2 * 60 * 60 * 1000; // 2 hours ago

        // Create real audio files on disk
        let old_audio_full = paths.audio_dir.join("old.wav");
        let recent_audio_full = paths.audio_dir.join("recent.wav");
        fs::write(&old_audio_full, b"RIFFold").expect("write old wav");
        fs::write(&recent_audio_full, b"RIFFrecent").expect("write recent wav");

        db.insert_history_with_usage(
            &sample_record(
                "old",
                old_ts,
                Mode::Dictate,
                "old",
                "old",
                Some("audio/old.wav"),
            ),
            HistoryRetention::Forever,
        )
        .expect("insert old");
        db.insert_history_with_usage(
            &sample_record(
                "recent",
                recent_ts,
                Mode::Dictate,
                "recent",
                "recent",
                Some("audio/recent.wav"),
            ),
            HistoryRetention::Forever,
        )
        .expect("insert recent");

        // Retention 7d should delete `old` and return its audio path
        let expired = db
            .cleanup_retention(HistoryRetention::Days7, now_ms)
            .expect("cleanup 7d");
        assert_eq!(expired, vec!["audio/old.wav".to_string()]);
        paths.remove_audio_files(&expired);
        assert!(!old_audio_full.exists());
        assert!(recent_audio_full.exists());

        // Retention Never: does not insert into history, still increments daily_usage
        db.insert_history_with_usage(
            &sample_record("skipped", now_ms, Mode::Translate, "hi", "你好", None),
            HistoryRetention::Never,
        )
        .expect("insert under never");
        assert!(db.get_history("skipped").is_err());

        let today_str = timestamp_ms_to_local_date(now_ms);
        db.with_conn(|conn| {
            let count: i64 = conn.query_row(
                "SELECT session_count FROM daily_usage WHERE date = ?1 AND mode = 'translate'",
                params![today_str],
                |r| r.get(0),
            )?;
            assert_eq!(count, 1);
            Ok(())
        })
        .expect("verify usage updated under never");

        drop(db);
        let _ = fs::remove_dir_all(&base);
    }
}
