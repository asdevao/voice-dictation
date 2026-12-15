use std::collections::VecDeque;
use std::fmt::Write as FmtWrite;
use std::fs::{self, OpenOptions};
use std::io::Write as IoWrite;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use chrono::{Local, Utc};
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::layer::{Context, SubscriberExt};
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{EnvFilter, Layer};

use crate::error::AppResult;
use crate::types::{LogEntry, LogLevel};

const RING_BUFFER_CAPACITY: usize = 1000;
const REDACTED: &str = "[REDACTED]";

/// Sensitive keys whose values must be redacted in query strings, key=value pairs,
/// HTTP headers, and JSON payloads before storing or exporting logs.
const SENSITIVE_KEYS: &[&str] = &[
    "apikey",
    "api_key",
    "token",
    "access_token",
    "refresh_token",
    "authorization",
    "userid",
    "user_id",
    "secret",
    "password",
];

/// Thread-safe in-memory ring buffer and daily file logger with secret sanitization.
#[derive(Clone)]
pub struct LogStore {
    entries: Arc<Mutex<VecDeque<LogEntry>>>,
    file_lock: Arc<Mutex<()>>,
    logs_dir: PathBuf,
}

impl LogStore {
    pub fn new(logs_dir: PathBuf) -> Self {
        Self {
            entries: Arc::new(Mutex::new(VecDeque::with_capacity(RING_BUFFER_CAPACITY))),
            file_lock: Arc::new(Mutex::new(())),
            logs_dir,
        }
    }

    pub fn push(&self, level: LogLevel, target: &str, raw_message: &str) {
        let sanitized = sanitize_secrets(raw_message);
        let now_ms = Utc::now().timestamp_millis();
        let entry = LogEntry {
            time: now_ms,
            level,
            target: target.to_string(),
            message: sanitized.clone(),
        };

        if let Ok(mut guard) = self.entries.lock() {
            if guard.len() >= RING_BUFFER_CAPACITY {
                guard.pop_front();
            }
            guard.push_back(entry);
        }

        self.append_to_daily_file(level, target, &sanitized);
    }

    pub fn list(&self, limit: usize) -> Vec<LogEntry> {
        let cap = if limit == 0 {
            RING_BUFFER_CAPACITY
        } else {
            limit.min(RING_BUFFER_CAPACITY)
        };
        let Ok(guard) = self.entries.lock() else {
            return Vec::new();
        };
        let start = guard.len().saturating_sub(cap);
        guard.iter().skip(start).cloned().collect()
    }

    /// Clears only the in-memory log viewer buffer without deleting on-disk log files.
    pub fn clear(&self) {
        if let Ok(mut guard) = self.entries.lock() {
            guard.clear();
        }
    }

    /// Writes sanitized logs to `dest`. Prefers today's log file if present, combined
    /// with the in-memory ring buffer if the file has not been written yet.
    pub fn export_to_path(&self, dest: &Path) -> AppResult<()> {
        let mut output = String::new();
        let daily_path = self.current_log_file_path();

        if daily_path.exists() {
            let content = fs::read_to_string(&daily_path)?;
            for line in content.lines() {
                let clean = sanitize_secrets(line);
                output.push_str(&clean);
                output.push('\n');
            }
        } else {
            let entries = self.list(RING_BUFFER_CAPACITY);
            for entry in entries {
                let ts = chrono::DateTime::from_timestamp_millis(entry.time)
                    .map(|dt| {
                        dt.with_timezone(&Local)
                            .format("%Y-%m-%d %H:%M:%S%.3f")
                            .to_string()
                    })
                    .unwrap_or_else(|| entry.time.to_string());
                let _ = writeln!(
                    output,
                    "{} [{}] {} - {}",
                    ts,
                    entry.level.as_str(),
                    entry.target,
                    sanitize_secrets(&entry.message)
                );
            }
        }

        if let Some(parent) = dest.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        fs::write(dest, output)?;
        Ok(())
    }

    pub fn current_log_file_path(&self) -> PathBuf {
        let date = Local::now().format("%Y-%m-%d");
        self.logs_dir.join(format!("voicedictation-{date}.log"))
    }

    fn append_to_daily_file(&self, level: LogLevel, target: &str, sanitized_msg: &str) {
        let _guard = match self.file_lock.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        let path = self.current_log_file_path();
        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
            let ts = Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
            let _ = writeln!(file, "{ts} [{}] {target} - {sanitized_msg}", level.as_str());
        }
    }
}

/// Initializes global `tracing` subscriber writing to stderr (filtered) and `LogStore`.
pub fn init_tracing(log_store: LogStore) {
    let env_filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,voice_dictation_lib=debug"));

    let ring_layer = RingBufferLayer { store: log_store };

    let _ = tracing_subscriber::registry()
        .with(env_filter)
        .with(tracing_subscriber::fmt::layer().with_ansi(false))
        .with(ring_layer)
        .try_init();
}

struct RingBufferLayer {
    store: LogStore,
}

impl<S: Subscriber> Layer<S> for RingBufferLayer {
    fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
        let meta = event.metadata();
        let level = match *meta.level() {
            Level::TRACE => LogLevel::Trace,
            Level::DEBUG => LogLevel::Debug,
            Level::INFO => LogLevel::Info,
            Level::WARN => LogLevel::Warn,
            Level::ERROR => LogLevel::Error,
        };
        let mut visitor = EventMessageVisitor::default();
        event.record(&mut visitor);
        let msg = visitor.finish();
        self.store.push(level, meta.target(), &msg);
    }
}

#[derive(Default)]
struct EventMessageVisitor {
    message: Option<String>,
    fields: Vec<String>,
}

impl EventMessageVisitor {
    fn finish(self) -> String {
        match (self.message, self.fields.is_empty()) {
            (Some(msg), true) => msg,
            (Some(msg), false) => format!("{msg} {}", self.fields.join(" ")),
            (None, false) => self.fields.join(" "),
            (None, true) => String::new(),
        }
    }
}

impl Visit for EventMessageVisitor {
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.message = Some(value.to_string());
        } else {
            self.fields.push(format!("{}={}", field.name(), value));
        }
    }

    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        let rendered = format!("{value:?}");
        if field.name() == "message" {
            self.message = Some(rendered);
        } else {
            self.fields.push(format!("{}={}", field.name(), rendered));
        }
    }
}

/// Redacts `Bearer ...` tokens, HTTP `Authorization` headers, JSON secret fields
/// (`"apiKey": "..."`, `"token": "..."`, etc.), and URL/key-value secrets
/// (`userid=...`, `token=...`, `apiKey=...`).
pub fn sanitize_secrets(input: &str) -> String {
    let pass1 = redact_bearer_tokens(input);
    redact_key_value_secrets(&pass1)
}

fn redact_bearer_tokens(input: &str) -> String {
    let bytes = input.as_bytes();
    let lower = input.to_ascii_lowercase();
    let lower_bytes = lower.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;

    while i < bytes.len() {
        if lower_bytes[i..].starts_with(b"bearer ")
            && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric())
        {
            out.push_str(&input[i..i + 7]);
            i += 7;
            // Skip leading spaces
            while i < bytes.len() && bytes[i] == b' ' {
                out.push(' ');
                i += 1;
            }
            // Consume token characters until delimiter
            let token_start = i;
            while i < bytes.len() && !is_token_delimiter(bytes[i]) {
                i += 1;
            }
            if i > token_start {
                out.push_str(REDACTED);
            }
        } else {
            let ch = input[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn redact_key_value_secrets(input: &str) -> String {
    let bytes = input.as_bytes();
    let lower = input.to_ascii_lowercase();
    let lower_bytes = lower.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;

    while i < bytes.len() {
        if let Some(key_len) = match_sensitive_key(bytes, lower_bytes, i) {
            // Check separator after optional closing quote
            let mut j = i + key_len;
            let mut had_quote = false;
            if j < bytes.len() && (bytes[j] == b'"' || bytes[j] == b'\'') {
                had_quote = true;
                j += 1;
            }
            // Skip spaces before separator
            let sep_scan_start = j;
            while j < bytes.len() && bytes[j] == b' ' {
                j += 1;
            }
            if j < bytes.len() && (bytes[j] == b'=' || bytes[j] == b':') {
                let sep = bytes[j];
                j += 1;
                // Copy key + optional quote + spaces + separator
                out.push_str(&input[i..j]);
                // Preserve spaces right after separator
                while j < bytes.len() && bytes[j] == b' ' {
                    out.push(' ');
                    j += 1;
                }
                // Check if value is quoted
                if j < bytes.len() && (bytes[j] == b'"' || bytes[j] == b'\'') {
                    let quote = bytes[j];
                    out.push(quote as char);
                    j += 1;
                    while j < bytes.len() {
                        if bytes[j] == b'\\' && j + 1 < bytes.len() {
                            j += 2;
                            continue;
                        }
                        if bytes[j] == quote {
                            break;
                        }
                        j += 1;
                    }
                    out.push_str(REDACTED);
                    if j < bytes.len() && bytes[j] == quote {
                        out.push(quote as char);
                        j += 1;
                    }
                    i = j;
                    continue;
                }

                // Special case: `Authorization: Bearer ...` (including already-redacted pass1)
                if sep == b':' && input[j..].to_ascii_lowercase().starts_with("bearer ") {
                    out.push_str(&input[j..j + 7]);
                    j += 7;
                    while j < bytes.len() && bytes[j] == b' ' {
                        out.push(' ');
                        j += 1;
                    }
                    if input[j..].starts_with(REDACTED) {
                        j += REDACTED.len();
                    } else {
                        while j < bytes.len() && !is_token_delimiter(bytes[j]) {
                            j += 1;
                        }
                    }
                    out.push_str(REDACTED);
                    i = j;
                    continue;
                }

                // Unquoted value until delimiter
                let val_start = j;
                while j < bytes.len() && !is_value_delimiter(bytes[j], sep) {
                    j += 1;
                }
                if j > val_start {
                    out.push_str(REDACTED);
                } else if had_quote && sep_scan_start == j {
                    // no-op
                }
                i = j;
                continue;
            }
        }

        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }

    out
}

fn match_sensitive_key(bytes: &[u8], lower_bytes: &[u8], pos: usize) -> Option<usize> {
    // Must begin on a word boundary (start of string or preceded by non-identifier char)
    if pos > 0 && is_ident_char(bytes[pos - 1]) {
        return None;
    }
    for &key in SENSITIVE_KEYS {
        let kb = key.as_bytes();
        if lower_bytes[pos..].starts_with(kb) {
            let after = pos + kb.len();
            if after == bytes.len() || !is_ident_char(bytes[after]) {
                return Some(kb.len());
            }
        }
    }
    None
}

fn is_ident_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn is_token_delimiter(b: u8) -> bool {
    b.is_ascii_whitespace() || matches!(b, b'"' | b'\'' | b',' | b';' | b')' | b'}' | b']' | b'&')
}

fn is_value_delimiter(b: u8, sep: u8) -> bool {
    if b.is_ascii_whitespace() {
        return true;
    }
    if sep == b'=' {
        matches!(
            b,
            b'&' | b';' | b',' | b'"' | b'\'' | b')' | b'}' | b']' | b'#'
        )
    } else {
        matches!(b, b',' | b';' | b'"' | b'\'' | b')' | b'}' | b']')
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_api_key_token_bearer_and_userid() {
        let raw = "Connecting wss://asr.example.test/ws?userid=user_9988&token=tok_secret_123 \
                   with Authorization: Bearer sk-live-abcdef123456 and payload {\"apiKey\":\"sk-proj-999\",\"model\":\"demo\"}";
        let clean = sanitize_secrets(raw);
        assert!(!clean.contains("user_9988"), "userid leaked: {clean}");
        assert!(!clean.contains("tok_secret_123"), "token leaked: {clean}");
        assert!(
            !clean.contains("sk-live-abcdef123456"),
            "bearer leaked: {clean}"
        );
        assert!(!clean.contains("sk-proj-999"), "apiKey leaked: {clean}");
        assert!(clean.contains("userid=[REDACTED]"));
        assert!(clean.contains("token=[REDACTED]"));
        assert!(clean.contains("Bearer [REDACTED]"));
        assert!(clean.contains("\"apiKey\":\"[REDACTED]\""));
        assert!(clean.contains("\"model\":\"demo\""));
    }

    #[test]
    fn does_not_corrupt_regular_words_containing_key_substrings() {
        let raw = "tokenizer initialized with 4096 context length";
        assert_eq!(sanitize_secrets(raw), raw);
    }

    #[test]
    fn ring_buffer_caps_at_capacity_and_clears() {
        let tmp = crate::paths::create_test_temp_dir("voicedictation_log_test");
        let store = LogStore::new(tmp.clone());

        for idx in 0..1050 {
            store.push(
                LogLevel::Info,
                "test",
                &format!("entry {idx} token=secret_{idx}"),
            );
        }
        let all = store.list(2000);
        assert_eq!(all.len(), RING_BUFFER_CAPACITY);
        assert!(all.first().unwrap().message.contains("entry 50"));
        assert!(!all.last().unwrap().message.contains("secret_1049"));

        let top5 = store.list(5);
        assert_eq!(top5.len(), 5);

        store.clear();
        assert!(store.list(10).is_empty());

        let _ = fs::remove_dir_all(&tmp);
    }
}
