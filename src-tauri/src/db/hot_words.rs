use chrono::Utc;
use rusqlite::{params, types::Value as SqlValue, Row};
use uuid::Uuid;

use crate::db::{escape_like_pattern, parse_cursor, Database};
use crate::error::{AppError, AppResult};
use crate::types::{
    HotWord, HotWordImportFailure, HotWordImportResult, HotWordSource, HotWordSourceFilter,
    ListHotWordsReq, Page,
};

const DEFAULT_PAGE_LIMIT: usize = 100;
const MAX_PAGE_LIMIT: usize = 200;
const MAX_HOT_WORD_CHARS: usize = 100;

/// Validates a hot word candidate according to R28:
/// - non-empty after trim
/// - <= 100 characters
/// - does not contain ASCII comma `,`
/// - does not contain newlines or control characters
pub fn validate_hot_word(raw: &str) -> Result<String, &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("empty");
    }
    if trimmed.contains(',') {
        return Err("containsComma");
    }
    if trimmed.chars().any(char::is_control) {
        return Err("invalidChars");
    }
    if trimmed.chars().count() > MAX_HOT_WORD_CHARS {
        return Err("tooLong");
    }
    Ok(trimmed.to_string())
}

impl Database {
    /// Lists hot words ordered by `created_at DESC, id DESC`.
    /// Filter `Manual` includes both `manual` and `import` sources per `ipc-contract.md` §4.
    pub fn list_hot_words(&self, req: &ListHotWordsReq) -> AppResult<Page<HotWord>> {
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
                "SELECT id, word, source, created_at
                 FROM hot_word
                 WHERE 1 = 1",
            );
            let mut bind_vals: Vec<SqlValue> = Vec::new();

            match req.source {
                HotWordSourceFilter::All => {}
                HotWordSourceFilter::Manual => {
                    sql.push_str(" AND source IN ('manual', 'import')");
                }
                HotWordSourceFilter::Auto => {
                    sql.push_str(" AND source = 'auto'");
                }
            }

            if let Some(pattern) = like_pattern {
                sql.push_str(" AND word LIKE ? ESCAPE '\\'");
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
            let mut items: Vec<HotWord> = stmt
                .query_map(rusqlite::params_from_iter(bind_vals), map_hot_word)?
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

    /// Returns every hot word (newest first) for ASR/LLM glossary prompts.
    pub fn all_hot_words(&self) -> AppResult<Vec<String>> {
        self.with_conn(|conn| {
            let mut stmt =
                conn.prepare("SELECT word FROM hot_word ORDER BY created_at DESC, id DESC")?;
            let words = stmt
                .query_map([], |row| row.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(words)
        })
    }

    /// Adds a batch of hot words with case-insensitive deduplication and validation.
    pub fn add_hot_words(
        &self,
        words: &[String],
        source: HotWordSource,
    ) -> AppResult<HotWordImportResult> {
        let base_ts = Utc::now().timestamp_millis();
        self.with_conn(|conn| {
            let tx = conn.transaction()?;
            let mut added = 0usize;
            let mut duplicated = 0usize;
            let mut failed = Vec::new();

            {
                let mut insert_stmt = tx.prepare(
                    "INSERT OR IGNORE INTO hot_word (id, word, source, created_at)
                     VALUES (?1, ?2, ?3, ?4)",
                )?;

                for (idx, raw) in words.iter().enumerate() {
                    let line = idx + 1;
                    match validate_hot_word(raw) {
                        Ok(clean) => {
                            let id = Uuid::new_v4().to_string();
                            let ts = base_ts + (idx as i64);
                            let affected =
                                insert_stmt.execute(params![id, clean, source.as_str(), ts])?;
                            if affected > 0 {
                                added += 1;
                            } else {
                                duplicated += 1;
                            }
                        }
                        Err(reason) => {
                            failed.push(HotWordImportFailure {
                                line,
                                word: raw.clone(),
                                reason: reason.to_string(),
                            });
                        }
                    }
                }
            }

            tx.commit()?;
            Ok(HotWordImportResult {
                total: words.len(),
                added,
                duplicated,
                failed,
            })
        })
    }

    pub fn update_hot_word(&self, id: &str, new_word: &str) -> AppResult<HotWord> {
        let clean = validate_hot_word(new_word)
            .map_err(|reason| AppError::invalid_arg(format!("Invalid hot word ({reason})")))?;

        self.with_conn(|conn| {
            // Verify target row exists
            let existing = conn.query_row(
                "SELECT id, word, source, created_at FROM hot_word WHERE id = ?1",
                params![id],
                map_hot_word,
            );
            let mut item = match existing {
                Ok(v) => v,
                Err(rusqlite::Error::QueryReturnedNoRows) => {
                    return Err(AppError::not_found(format!("Hot word not found: {id}")));
                }
                Err(err) => return Err(err.into()),
            };

            // Check case-insensitive duplicate against other entries
            let conflict: i64 = conn.query_row(
                "SELECT COUNT(1) FROM hot_word WHERE word = ?1 COLLATE NOCASE AND id != ?2",
                params![clean, id],
                |r| r.get(0),
            )?;
            if conflict > 0 {
                return Err(AppError::new(
                    "duplicateHotWord",
                    format!("Hot word '{clean}' already exists"),
                ));
            }

            conn.execute(
                "UPDATE hot_word SET word = ?1 WHERE id = ?2",
                params![clean, id],
            )?;
            item.word = clean;
            Ok(item)
        })
    }

    pub fn delete_hot_words(&self, ids: &[String]) -> AppResult<usize> {
        if ids.is_empty() {
            return Ok(0);
        }
        self.with_conn(|conn| {
            let tx = conn.transaction()?;
            let mut deleted = 0usize;
            {
                let mut stmt = tx.prepare("DELETE FROM hot_word WHERE id = ?1")?;
                for id in ids {
                    deleted += stmt.execute(params![id])?;
                }
            }
            tx.commit()?;
            Ok(deleted)
        })
    }

    /// Parses one hot word per line, stripping UTF-8 BOM, trimming whitespace,
    /// skipping blank lines and `#` comment lines, and inserting with `source = 'import'`.
    pub fn import_hot_words_from_text(&self, text: &str) -> AppResult<HotWordImportResult> {
        let content = text.strip_prefix('\u{FEFF}').unwrap_or(text);
        let base_ts = Utc::now().timestamp_millis();

        self.with_conn(|conn| {
            let tx = conn.transaction()?;
            let mut total = 0usize;
            let mut added = 0usize;
            let mut duplicated = 0usize;
            let mut failed = Vec::new();

            {
                let mut insert_stmt = tx.prepare(
                    "INSERT OR IGNORE INTO hot_word (id, word, source, created_at)
                     VALUES (?1, ?2, 'import', ?3)",
                )?;

                for (idx, raw_line) in content.lines().enumerate() {
                    let line_no = idx + 1;
                    let trimmed = raw_line.trim();
                    if trimmed.is_empty() || trimmed.starts_with('#') {
                        continue;
                    }
                    total += 1;

                    match validate_hot_word(trimmed) {
                        Ok(clean) => {
                            let id = Uuid::new_v4().to_string();
                            let ts = base_ts + (idx as i64);
                            let affected = insert_stmt.execute(params![id, clean, ts])?;
                            if affected > 0 {
                                added += 1;
                            } else {
                                duplicated += 1;
                            }
                        }
                        Err(reason) => {
                            failed.push(HotWordImportFailure {
                                line: line_no,
                                word: trimmed.to_string(),
                                reason: reason.to_string(),
                            });
                        }
                    }
                }
            }

            tx.commit()?;
            Ok(HotWordImportResult {
                total,
                added,
                duplicated,
                failed,
            })
        })
    }

    /// Adds words learned from the user's own edits after a paste (source
    /// `auto`) and returns the words that were added, in the order given.
    ///
    /// A word that is already in the dictionary (compared without regard to
    /// letter case) or that is not a valid hot word is left out. Duplicates
    /// inside `words` are added once. The undo of the notice removes the
    /// returned ids, so this must report exactly what it inserted.
    pub fn add_auto_hot_words(&self, words: &[String]) -> AppResult<Vec<HotWord>> {
        let base_ts = Utc::now().timestamp_millis();
        self.with_conn(|conn| {
            let tx = conn.transaction()?;
            let mut added: Vec<HotWord> = Vec::new();
            {
                let mut exists =
                    tx.prepare("SELECT 1 FROM hot_word WHERE word = ?1 COLLATE NOCASE LIMIT 1")?;
                let mut insert = tx.prepare(
                    "INSERT INTO hot_word (id, word, source, created_at)
                     VALUES (?1, ?2, ?3, ?4)",
                )?;
                for (idx, raw) in words.iter().enumerate() {
                    let Ok(clean) = validate_hot_word(raw) else {
                        continue;
                    };
                    let known: Result<i64, rusqlite::Error> =
                        exists.query_row(params![clean], |row| row.get(0));
                    match known {
                        Ok(_) => continue,
                        Err(rusqlite::Error::QueryReturnedNoRows) => {}
                        Err(err) => return Err(err.into()),
                    }
                    let id = Uuid::new_v4().to_string();
                    let created_at = base_ts + idx as i64;
                    insert.execute(params![id, clean, HotWordSource::Auto.as_str(), created_at])?;
                    added.push(HotWord {
                        id,
                        word: clean,
                        source: HotWordSource::Auto,
                        created_at,
                        editable: true,
                    });
                }
            }
            tx.commit()?;
            Ok(added)
        })
    }
}

fn map_hot_word(row: &Row<'_>) -> rusqlite::Result<HotWord> {
    let source_str: String = row.get(2)?;
    Ok(HotWord {
        id: row.get(0)?,
        word: row.get(1)?,
        source: HotWordSource::parse(&source_str).unwrap_or(HotWordSource::Manual),
        created_at: row.get(3)?,
        editable: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automatic_words_are_added_once_with_the_auto_source_and_known_words_are_skipped() {
        let db = Database::open_in_memory().expect("open db");
        db.add_hot_words(&["Tauri".into()], HotWordSource::Manual)
            .expect("seed");

        let added = db
            .add_auto_hot_words(&[
                "闽南语".into(),
                "tauri".into(),
                "闽南语".into(),
                "WebView2".into(),
                "bad,comma".into(),
            ])
            .expect("add automatic words");
        let words: Vec<&str> = added.iter().map(|word| word.word.as_str()).collect();
        assert_eq!(words, ["闽南语", "WebView2"]);
        assert!(added.iter().all(|word| word.source == HotWordSource::Auto));
        assert!(added.iter().all(|word| !word.id.is_empty()));
        assert_eq!(added[0].created_at + 3, added[1].created_at);

        // The returned ids are the rows the undo of the notice removes.
        let stored = db.all_hot_words().expect("list");
        assert_eq!(stored.len(), 3);
        let removed = db.delete_hot_words(&[added[0].id.clone()]).expect("undo");
        assert_eq!(removed, 1);
        assert_eq!(db.all_hot_words().expect("list").len(), 2);

        // Nothing left to add gives an empty result, not an error.
        let again = db
            .add_auto_hot_words(&["TAURI".into(), "WebView2".into()])
            .expect("no additions");
        assert!(again.is_empty());
    }

    #[test]
    fn crud_case_insensitive_dedup_source_grouping_and_txt_import() {
        let db = Database::open_in_memory().expect("open db");

        // Add manual words with case-insensitive duplicate and invalid entry
        let res = db
            .add_hot_words(
                &[
                    "Tauri".into(),
                    "tauri".into(),
                    "VoiceDictation".into(),
                    "bad,comma".into(),
                ],
                HotWordSource::Manual,
            )
            .expect("add manual");
        assert_eq!(res.total, 4);
        assert_eq!(res.added, 2);
        assert_eq!(res.duplicated, 1);
        assert_eq!(res.failed.len(), 1);
        assert_eq!(res.failed[0].reason, "containsComma");

        // Add auto word
        let auto_res = db
            .add_hot_words(&["WebView2".into()], HotWordSource::Auto)
            .expect("add auto");
        assert_eq!(auto_res.added, 1);

        // Import TXT with BOM, blanks, comments, duplicate, and invalid line
        let txt = "\u{FEFF}# comment line\n\n  Rubato  \nTAURI\nfoo,bar\nCPAL\n";
        let imp = db.import_hot_words_from_text(txt).expect("import txt");
        assert_eq!(imp.total, 4);
        assert_eq!(imp.added, 2); // Rubato, CPAL
        assert_eq!(imp.duplicated, 1); // TAURI
        assert_eq!(imp.failed.len(), 1);
        assert_eq!(imp.failed[0].line, 5);
        assert_eq!(imp.failed[0].word, "foo,bar");

        // `manual` filter includes both `manual` and `import`, excludes `auto`
        let manual_page = db
            .list_hot_words(&ListHotWordsReq {
                source: HotWordSourceFilter::Manual,
                query: String::new(),
                cursor: None,
                limit: 100,
            })
            .expect("list manual");
        assert_eq!(manual_page.items.len(), 4);
        assert!(manual_page
            .items
            .iter()
            .all(|w| matches!(w.source, HotWordSource::Manual | HotWordSource::Import)));

        // `auto` filter
        let auto_page = db
            .list_hot_words(&ListHotWordsReq {
                source: HotWordSourceFilter::Auto,
                query: String::new(),
                cursor: None,
                limit: 100,
            })
            .expect("list auto");
        assert_eq!(auto_page.items.len(), 1);
        assert_eq!(auto_page.items[0].word, "WebView2");

        // Update hot word
        let target_id = auto_page.items[0].id.clone();
        let updated = db
            .update_hot_word(&target_id, "WebView2Runtime")
            .expect("update hot word");
        assert_eq!(updated.word, "WebView2Runtime");

        // Updating to existing word (case-insensitive) fails
        let dup_err = db.update_hot_word(&target_id, "rubato").unwrap_err();
        assert_eq!(dup_err.code, "duplicateHotWord");

        // Delete
        let deleted = db.delete_hot_words(&[target_id]).expect("delete");
        assert_eq!(deleted, 1);
    }
}
