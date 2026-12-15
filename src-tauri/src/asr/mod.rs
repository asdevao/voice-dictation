//! Streaming ASR abstractions and the multi-final transcript accumulator.
//!
//! The provider side is split into [`AsrProvider`] (creates sessions) and
//! [`AsrSession`] (one WebSocket streaming session) so the dictation coordinator
//! never talks to a concrete service. [`AsrTranscriptAccumulator`] is the
//! deterministic state machine that merges interim updates and final segments
//! (the service emits several finals when the speaker pauses ≥ 2 s; they are
//! concatenated in order and never overwritten).

use std::fmt;

use async_trait::async_trait;
use tokio::sync::mpsc;

use crate::types::AsrConfig;

pub mod dotc;

pub use dotc::{DotcAsrSession, DotcStreamAsr};

/// Provider id of the `dotcwsasr` implementation.
pub const PROVIDER_DOTC: &str = dotc::DOTC_PROVIDER_ID;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AsrEvent {
    Interim {
        text: String,
    },
    Final {
        text: String,
        begin_ms: Option<u64>,
        end_ms: Option<u64>,
    },
    Error {
        code: String,
        message: String,
    },
    Closed {
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AsrError {
    /// URL, user id or token missing.
    NotConfigured,
    InvalidUrl(String),
    /// TCP/proxy/TLS/WebSocket handshake failure.
    Connect {
        code: String,
        message: String,
    },
    Send(String),
    Closed(String),
}

impl AsrError {
    /// Stable error code (also used for `feedback`/history diagnostics).
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotConfigured => "notConfigured",
            Self::InvalidUrl(_) => "invalidUrl",
            Self::Connect { .. } => "connectFailed",
            Self::Send(_) => "sendFailed",
            Self::Closed(_) => "closed",
        }
    }

    pub fn message(&self) -> String {
        match self {
            Self::NotConfigured => "ASR url, user id and token are required".to_string(),
            Self::InvalidUrl(message) => message.clone(),
            Self::Connect { message, .. } => message.clone(),
            Self::Send(message) => message.clone(),
            Self::Closed(message) => message.clone(),
        }
    }
}

impl fmt::Display for AsrError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code(), self.message())
    }
}

impl std::error::Error for AsrError {}

pub type AsrEventSender = mpsc::UnboundedSender<AsrEvent>;

/// One streaming recognition session.
#[async_trait]
pub trait AsrSession: Send {
    /// Sends 16 kHz mono s16le PCM (any length; partial frames are buffered).
    async fn send_audio(&mut self, pcm: &[i16]) -> Result<(), AsrError>;
    /// Flushes buffered audio and sends trailing silence so the service emits
    /// the last final segment. Never sends a text end frame.
    async fn finish(&mut self) -> Result<(), AsrError>;
    /// Closes the session immediately without waiting for results.
    async fn abort(&mut self);
}

/// Factory for streaming sessions.
#[async_trait]
pub trait AsrProvider: Send + Sync {
    fn id(&self) -> &'static str;
    async fn connect(
        &self,
        config: &AsrConfig,
        events: AsrEventSender,
    ) -> Result<Box<dyn AsrSession>, AsrError>;
}

/* -------------------------------------------------------------------------- */
/* Transcript accumulator                                                     */
/* -------------------------------------------------------------------------- */

/// Joins two transcript pieces, adding a space only between Latin words.
pub fn smart_join(left: &str, right: &str) -> String {
    if left.is_empty() {
        return right.to_string();
    }
    if right.is_empty() {
        return left.to_string();
    }
    let needs_space = left
        .chars()
        .next_back()
        .is_some_and(|character| character.is_ascii_alphanumeric())
        && right
            .chars()
            .next()
            .is_some_and(|character| character.is_ascii_alphanumeric());
    if needs_space {
        format!("{left} {right}")
    } else {
        format!("{left}{right}")
    }
}

/// Deterministic state machine merging interim and final ASR results.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AsrTranscriptAccumulator {
    finals: Vec<String>,
    current_interim: String,
}

impl AsrTranscriptAccumulator {
    pub fn new() -> Self {
        Self::default()
    }

    /// Records an interim result. Returns `false` when it repeats the previous
    /// interim (the service resends identical updates).
    pub fn push_interim(&mut self, text: &str) -> bool {
        let text = text.trim();
        if text == self.current_interim {
            return false;
        }
        self.current_interim = text.to_string();
        true
    }

    /// Records a final segment. Final texts are appended in arrival order and
    /// never replace earlier finals; the pending interim is cleared. Returns
    /// `false` when the final carried no text (and no interim to promote).
    pub fn push_final(&mut self, text: &str) -> bool {
        let text = text.trim();
        let text = if text.is_empty() {
            std::mem::take(&mut self.current_interim)
        } else {
            self.current_interim.clear();
            text.to_string()
        };
        if text.is_empty() {
            return false;
        }
        self.finals.push(text);
        true
    }

    /// Feeds an [`AsrEvent`]; returns `true` when the transcript changed.
    pub fn apply(&mut self, event: &AsrEvent) -> bool {
        match event {
            AsrEvent::Interim { text } => self.push_interim(text),
            AsrEvent::Final { text, .. } => self.push_final(text),
            AsrEvent::Error { .. } | AsrEvent::Closed { .. } => false,
        }
    }

    /// All finals joined with smart CJK/Latin spacing.
    pub fn joined_finals(&self) -> String {
        self.finals
            .iter()
            .fold(String::new(), |joined, piece| smart_join(&joined, piece))
    }

    /// Text shown while recording: finals plus the current interim.
    pub fn preview(&self) -> String {
        smart_join(&self.joined_finals(), &self.current_interim)
    }

    /// Merged transcript once the stream ended. Falls back to the last interim
    /// when the service never sent a final.
    pub fn final_transcript(&self) -> String {
        let joined = self.joined_finals();
        if joined.is_empty() {
            self.current_interim.clone()
        } else {
            joined
        }
    }

    pub fn is_empty(&self) -> bool {
        self.finals.is_empty() && self.current_interim.is_empty()
    }

    pub fn final_count(&self) -> usize {
        self.finals.len()
    }

    pub fn clear(&mut self) {
        self.finals.clear();
        self.current_interim.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_interims_are_deduplicated() {
        let mut accumulator = AsrTranscriptAccumulator::new();
        assert!(accumulator.push_interim("今天"));
        assert!(accumulator.push_interim("今天天气"));
        assert!(!accumulator.push_interim("今天天气"));
        assert!(!accumulator.push_interim(" 今天天气 "));
        assert_eq!(accumulator.preview(), "今天天气");
    }

    #[test]
    fn interim_chinese_numerals_are_replaced_by_arabic_final() {
        let mut accumulator = AsrTranscriptAccumulator::new();
        accumulator.push_interim("三点开会");
        assert_eq!(accumulator.preview(), "三点开会");
        accumulator.push_interim("三点开会，记得");
        accumulator.push_final("3点开会，记得");
        assert_eq!(accumulator.final_transcript(), "3点开会，记得");
        assert_eq!(accumulator.final_count(), 1);
        assert_eq!(accumulator.preview(), "3点开会，记得");
    }

    #[test]
    fn two_second_pause_produces_two_finals_in_order() {
        let mut accumulator = AsrTranscriptAccumulator::new();
        accumulator.push_interim("周四上午开会");
        accumulator.push_final("周四上午开会，记得带电脑。");
        // The service restarts its interim results after every final
        // (docs/research/2026-12-12-livekit-demo-service-reuse.md §3.2).
        accumulator.push_interim("另外");
        assert_eq!(accumulator.preview(), "周四上午开会，记得带电脑。另外");
        accumulator.push_final("另外别忘了打印文件。");
        assert_eq!(
            accumulator.final_transcript(),
            "周四上午开会，记得带电脑。另外别忘了打印文件。"
        );
        assert_eq!(accumulator.final_count(), 2);
        assert_ne!(
            accumulator.final_transcript(),
            "另外别忘了打印文件。",
            "a later final must never overwrite an earlier one"
        );
    }

    #[test]
    fn empty_finals_are_ignored() {
        let mut accumulator = AsrTranscriptAccumulator::new();
        assert!(!accumulator.push_final(""));
        assert!(!accumulator.push_final("   "));
        assert_eq!(accumulator.final_count(), 0);
        assert!(accumulator.is_empty());
    }

    #[test]
    fn interim_is_used_when_the_stream_ends_without_final() {
        let mut accumulator = AsrTranscriptAccumulator::new();
        accumulator.push_interim("只有中间结果");
        assert_eq!(accumulator.final_transcript(), "只有中间结果");
        assert_eq!(accumulator.joined_finals(), "");
    }

    #[test]
    fn smart_spacing_between_cjk_and_latin() {
        assert_eq!(smart_join("", "abc"), "abc");
        assert_eq!(smart_join("abc", ""), "abc");
        assert_eq!(smart_join("hello world", "again"), "hello world again");
        assert_eq!(smart_join("你好", "world"), "你好world");
        assert_eq!(smart_join("OK", "好的"), "OK好的");
        assert_eq!(smart_join("第一段。", "第二段"), "第一段。第二段");
        assert_eq!(smart_join("item 1", "item 2"), "item 1 item 2");

        let mut accumulator = AsrTranscriptAccumulator::new();
        accumulator.push_final("hello world");
        accumulator.push_final("again");
        assert_eq!(accumulator.final_transcript(), "hello world again");
    }

    #[test]
    fn empty_final_promotes_the_pending_interim() {
        let mut accumulator = AsrTranscriptAccumulator::new();
        accumulator.push_interim("中间结果一");
        assert!(accumulator.push_final(""));
        assert_eq!(accumulator.final_transcript(), "中间结果一");
        assert_eq!(accumulator.final_count(), 1);
        // Nothing is pending any more: the empty final is ignored.
        assert!(!accumulator.push_final("  "));
        assert_eq!(accumulator.final_count(), 1);
    }

    #[test]
    fn apply_dispatches_events_and_clear_resets() {
        let mut accumulator = AsrTranscriptAccumulator::new();
        assert!(accumulator.apply(&AsrEvent::Interim {
            text: "你".to_string()
        }));
        assert!(accumulator.apply(&AsrEvent::Final {
            text: "你好。".to_string(),
            begin_ms: Some(0),
            end_ms: Some(900),
        }));
        assert!(!accumulator.apply(&AsrEvent::Error {
            code: "-1".to_string(),
            message: "boom".to_string()
        }));
        assert!(!accumulator.apply(&AsrEvent::Closed {
            reason: "done".to_string()
        }));
        assert_eq!(accumulator.final_transcript(), "你好。");
        accumulator.clear();
        assert!(accumulator.is_empty());
    }
}
