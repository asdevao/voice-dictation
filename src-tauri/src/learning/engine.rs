//! State machine shared by the typing hint (R42) and the automatic hot words
//! (R43). It is pure: the thread in `super` feeds it input events, focus
//! probes and clock ticks, and runs the actions it returns. Nothing here
//! touches Win32, the clipboard or the database.

use super::hot_words::{self, OBSERVE_AFTER_PASTE_MS, READ_TIMEOUT_MS};
use super::typing_hint::{
    TypingCounter, FOCUS_PROBE_INTERVAL_MS, TYPING_KEY_THRESHOLD, TYPING_WINDOW_MS,
};
use super::PasteRecord;
use crate::win32::uia::runtime_id_key;

/// One read of the focused control.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FocusProbe {
    /// Foreground root window handle (`foreground::format_hwnd` format).
    pub window: String,
    /// Runtime identifier of the focused control, `None` when unknown.
    pub control: Option<String>,
    pub editable: bool,
    /// Control text; only filled by a [`ProbeKind::Text`] probe.
    pub text: Option<String>,
}

/// Kind of read to run on the focused control.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeKind {
    /// Window, control identifier and editability.
    Identity,
    /// The same plus the control text.
    Text,
}

/// What the caller has to do after one step.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Actions {
    /// Read of the focused control to run next.
    pub probe: Option<ProbeKind>,
    /// Offer the typing hint.
    pub typing_hint: bool,
    /// Words the user added after the paste. The caller removes those already
    /// in the dictionary and saves the rest.
    pub learn: Vec<String>,
}

#[derive(Debug, Default)]
struct TypingTrack {
    /// Tracked window and control; `None` while there is no foreground window.
    context: Option<TypingContext>,
    counter: TypingCounter,
    last_probe_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct TypingContext {
    window: String,
    control: Option<String>,
    editable: bool,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
enum Watch {
    #[default]
    Idle,
    /// Waiting for the first edit in the pasted window.
    Armed,
    /// An edit was seen in the pasted window; the next focus probe tells
    /// whether it happened in the pasted control.
    Confirming,
    /// The pasted control is being edited; read the text once input stops.
    Observing { last_activity_ms: u64 },
    /// Waiting for the control text.
    Reading { requested_ms: u64 },
}

/// State machine of both learning features.
#[derive(Debug, Default)]
pub struct LearningEngine {
    typing: TypingTrack,
    paste: Option<WatchedPaste>,
    watch: Watch,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct WatchedPaste {
    window: String,
    control: String,
    pasted_text: String,
    text_after_paste: String,
    pasted_at_ms: u64,
}

impl LearningEngine {
    pub fn new() -> Self {
        Self::default()
    }

    /// A plain typing key (no Ctrl/Alt/Win, not auto-repeat) was pressed
    /// while `window` is the foreground root window.
    ///
    /// `hint_allowed` is asked only when the key threshold is reached; when it
    /// answers `false` the count starts again, so another 60 keys are needed
    /// before the question is asked again.
    pub fn on_typing_key(
        &mut self,
        now_ms: u64,
        window: Option<&str>,
        hint_allowed: impl FnOnce() -> bool,
    ) -> Actions {
        let mut actions = Actions::default();
        let Some(window) = window else {
            self.typing.context = None;
            self.typing.counter.reset();
            return actions;
        };
        let tracked = self.typing.context.as_ref();
        if tracked.map_or(true, |context| context.window != window) {
            // Another window, or the first key: nothing is known about the
            // focused control yet, so nothing is counted until it is read.
            self.typing.context = Some(TypingContext {
                window: window.to_string(),
                control: None,
                editable: false,
            });
            self.typing.counter.reset();
            self.typing.last_probe_ms = Some(now_ms);
            actions.probe = Some(ProbeKind::Identity);
            return actions;
        }
        let context = self
            .typing
            .context
            .as_mut()
            .expect("tracked context exists");
        if context.editable {
            let count = self.typing.counter.record(now_ms, TYPING_WINDOW_MS);
            if count >= TYPING_KEY_THRESHOLD {
                self.typing.counter.reset();
                if hint_allowed() {
                    actions.typing_hint = true;
                }
            }
        }
        if now_ms.saturating_sub(self.typing.last_probe_ms.unwrap_or(0)) >= FOCUS_PROBE_INTERVAL_MS
        {
            self.typing.last_probe_ms = Some(now_ms);
            actions.probe = Some(ProbeKind::Identity);
        }
        actions
    }

    /// Result of a focus probe.
    pub fn on_focus_probe(&mut self, probe: FocusProbe, now_ms: u64) -> Actions {
        let mut actions = Actions::default();
        let control_key = probe.control.clone();

        if let Some(context) = self.typing.context.as_mut() {
            if context.window == probe.window {
                // Another control of the same window: count from zero, and
                // only when the control accepts text.
                if context.control != control_key {
                    self.typing.counter.reset();
                }
                context.control = control_key.clone();
                context.editable = probe.editable && control_key.is_some();
            }
        }

        match (&self.paste, &self.watch) {
            (Some(paste), Watch::Confirming) => {
                if probe.window == paste.window
                    && control_key.as_deref() == Some(paste.control.as_str())
                {
                    self.watch = Watch::Observing {
                        last_activity_ms: now_ms,
                    };
                } else {
                    self.clear_watch();
                }
            }
            (Some(paste), Watch::Reading { .. }) => {
                let in_pasted_control = probe.window == paste.window
                    && control_key.as_deref() == Some(paste.control.as_str());
                if in_pasted_control {
                    if let Some(text_now) = probe.text {
                        actions.learn = hot_words::extract_candidates(
                            &paste.pasted_text,
                            &paste.text_after_paste,
                            &text_now,
                            &[],
                        );
                    }
                }
                self.clear_watch();
            }
            _ => {}
        }
        actions
    }

    /// A paste finished. Observation starts only when the control identifier
    /// and the text after the paste are known.
    pub fn on_paste(&mut self, record: &PasteRecord, now_ms: u64) -> Actions {
        self.clear_watch();
        let inside_window = now_ms.saturating_sub(record.pasted_at_ms) <= OBSERVE_AFTER_PASTE_MS;
        if record.control_id.is_empty() || !inside_window {
            return Actions::default();
        }
        let Some(text_after_paste) = record.text_after_paste.clone() else {
            return Actions::default();
        };
        self.paste = Some(WatchedPaste {
            window: record.window.clone(),
            control: runtime_id_key(&record.control_id),
            pasted_text: record.pasted_text.clone(),
            text_after_paste,
            pasted_at_ms: record.pasted_at_ms,
        });
        self.watch = Watch::Armed;
        Actions::default()
    }

    /// Input in the foreground root window `window` after a paste.
    /// `starts_observation` tells whether the input is an edit (typing key,
    /// Backspace, Delete, Ctrl+Z, mouse click); any other input only extends
    /// the time without input while the control is already observed.
    pub fn on_input(
        &mut self,
        now_ms: u64,
        window: Option<&str>,
        starts_observation: bool,
    ) -> Actions {
        let mut actions = Actions::default();
        let Some(paste) = self.paste.as_ref() else {
            return actions;
        };
        if window != Some(paste.window.as_str()) {
            // The user moved to another application.
            self.clear_watch();
            return actions;
        }
        match &mut self.watch {
            Watch::Armed if starts_observation => {
                self.watch = Watch::Confirming;
                actions.probe = Some(ProbeKind::Identity);
            }
            Watch::Observing { last_activity_ms } => *last_activity_ms = now_ms,
            _ => {}
        }
        actions
    }

    /// Timer step: stops the observation after 15 seconds, asks for the
    /// control text after 1.5 seconds without input, and gives up when that
    /// read takes too long.
    pub fn advance(&mut self, now_ms: u64) -> Actions {
        let mut actions = Actions::default();
        let Some(paste) = self.paste.as_ref() else {
            return actions;
        };
        if now_ms.saturating_sub(paste.pasted_at_ms) > OBSERVE_AFTER_PASTE_MS {
            self.clear_watch();
            return actions;
        }
        match self.watch {
            Watch::Observing { last_activity_ms } => {
                if now_ms.saturating_sub(last_activity_ms) >= hot_words::IDLE_BEFORE_READ_MS {
                    self.watch = Watch::Reading {
                        requested_ms: now_ms,
                    };
                    actions.probe = Some(ProbeKind::Text);
                }
            }
            Watch::Reading { requested_ms }
                if now_ms.saturating_sub(requested_ms) > READ_TIMEOUT_MS =>
            {
                self.clear_watch();
            }
            _ => {}
        }
        actions
    }

    /// Milliseconds until the next [`Self::advance`] can change something;
    /// `None` when nothing is observed.
    pub fn next_wake_ms(&self, now_ms: u64) -> Option<u64> {
        let paste = self.paste.as_ref()?;
        let until_end =
            OBSERVE_AFTER_PASTE_MS.saturating_sub(now_ms.saturating_sub(paste.pasted_at_ms));
        match self.watch {
            Watch::Armed | Watch::Confirming => Some(until_end),
            Watch::Observing { last_activity_ms } => Some(
                until_end.min(
                    hot_words::IDLE_BEFORE_READ_MS
                        .saturating_sub(now_ms.saturating_sub(last_activity_ms)),
                ),
            ),
            Watch::Reading { requested_ms } => Some(
                until_end.min(READ_TIMEOUT_MS.saturating_sub(now_ms.saturating_sub(requested_ms))),
            ),
            Watch::Idle => None,
        }
    }

    /// `true` while a paste is being observed.
    pub fn is_observing_paste(&self) -> bool {
        !matches!(self.watch, Watch::Idle)
    }

    /// Ends the observation of a paste at once: a dictation session, a hotkey
    /// capture or onboarding started, or the feature was switched off.
    pub fn cancel(&mut self) {
        self.clear_watch();
    }

    fn clear_watch(&mut self) {
        self.paste = None;
        self.watch = Watch::Idle;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: &str = "0x00010000";

    fn editable_probe(control: &str, editable: bool) -> FocusProbe {
        FocusProbe {
            window: WINDOW.to_string(),
            control: Some(control.to_string()),
            editable,
            text: None,
        }
    }

    fn paste_record(text_after_paste: Option<&str>) -> PasteRecord {
        PasteRecord {
            window: WINDOW.to_string(),
            control_id: vec![42, 4, 7],
            pasted_text: "今天开会".to_string(),
            text_after_paste: text_after_paste.map(str::to_string),
            pasted_at_ms: 1_000,
        }
    }

    fn key(engine: &mut LearningEngine, now_ms: u64, hint_allowed: bool) -> Actions {
        engine.on_typing_key(now_ms, Some(WINDOW), || hint_allowed)
    }

    /// Drives the engine to the state "editable control is being typed into".
    fn ready_engine() -> LearningEngine {
        let mut engine = LearningEngine::new();
        let actions = key(&mut engine, 0, true);
        assert_eq!(actions.probe, Some(ProbeKind::Identity));
        engine.on_focus_probe(editable_probe("2A.4.7", true), 0);
        engine
    }

    #[test]
    fn typing_hint_after_sixty_keys_in_an_editable_control() {
        let mut engine = ready_engine();
        for i in 1..60u64 {
            let actions = key(&mut engine, i * 100, true);
            assert!(!actions.typing_hint, "hint offered too early at key {i}");
        }
        let actions = key(&mut engine, 60 * 100, true);
        assert!(actions.typing_hint);
        // The count starts again: the next hint needs 60 more keys.
        let actions = key(&mut engine, 60 * 100 + 1, true);
        assert!(!actions.typing_hint);
    }

    #[test]
    fn typing_hint_is_not_offered_when_the_policy_says_no() {
        let mut engine = ready_engine();
        for i in 0..59u64 {
            key(&mut engine, i * 100, false);
        }
        assert!(!key(&mut engine, 59 * 100, false).typing_hint);
        // Policy changed its mind later: a full new 60-key count is needed.
        for i in 60..119u64 {
            assert!(!key(&mut engine, i * 100, true).typing_hint);
        }
        assert!(key(&mut engine, 119 * 100, true).typing_hint);
    }

    #[test]
    fn keys_are_counted_only_inside_a_20_second_window() {
        let mut engine = ready_engine();
        // 59 keys, then a pause, then 59 more: never 60 inside 20 seconds.
        for i in 0..59u64 {
            key(&mut engine, i * 100, true);
        }
        for i in 0..59u64 {
            let actions = key(&mut engine, 30_000 + i * 100, true);
            assert!(!actions.typing_hint);
        }
    }

    #[test]
    fn nothing_is_counted_in_a_non_editable_control() {
        let mut engine = LearningEngine::new();
        key(&mut engine, 0, true);
        engine.on_focus_probe(editable_probe("2A.4.7", false), 0);
        for i in 1..80u64 {
            let actions = key(&mut engine, i * 100, true);
            assert!(!actions.typing_hint);
        }
    }

    #[test]
    fn changing_window_or_control_restarts_the_count() {
        let mut engine = ready_engine();
        for i in 1..30u64 {
            key(&mut engine, i * 100, true);
        }
        // Focus moves to another control of the same window.
        key(&mut engine, 3_000, true);
        engine.on_focus_probe(editable_probe("99.1.1", true), 3_000);
        for i in 31..90u64 {
            let actions = key(&mut engine, i * 100, true);
            assert!(!actions.typing_hint, "keys counted across a control change");
        }
        assert!(key(&mut engine, 90 * 100, true).typing_hint);

        // Another window: counting waits until its focused control is read.
        let actions = engine.on_typing_key(20_000, Some("0x00020000"), || true);
        assert_eq!(actions.probe, Some(ProbeKind::Identity));
        assert!(
            !engine
                .on_typing_key(20_001, Some("0x00020000"), || true)
                .typing_hint
        );
        engine.on_focus_probe(
            FocusProbe {
                window: "0x00020000".to_string(),
                ..editable_probe("5.0.0", true)
            },
            20_002,
        );
        for i in 1..60u64 {
            assert!(
                !engine
                    .on_typing_key(20_002 + i, Some("0x00020000"), || true)
                    .typing_hint
            );
        }
        assert!(
            engine
                .on_typing_key(20_062, Some("0x00020000"), || true)
                .typing_hint
        );
    }

    #[test]
    fn focus_probes_are_spaced_out() {
        let mut engine = LearningEngine::new();
        assert_eq!(key(&mut engine, 0, true).probe, Some(ProbeKind::Identity));
        engine.on_focus_probe(editable_probe("2A.4.7", true), 0);
        for i in 1..8u64 {
            let at = i * 50;
            assert_eq!(key(&mut engine, at, true).probe, None, "probe at {at} ms");
        }
        assert_eq!(
            key(&mut engine, FOCUS_PROBE_INTERVAL_MS, true).probe,
            Some(ProbeKind::Identity)
        );
    }

    #[test]
    fn no_foreground_window_clears_the_typing_context() {
        let mut engine = ready_engine();
        for i in 1..30u64 {
            key(&mut engine, i * 100, true);
        }
        let actions = engine.on_typing_key(3_100, None, || true);
        assert_eq!(actions, Actions::default());
        // Back in the window: the control is read again before counting.
        assert_eq!(
            key(&mut engine, 3_200, true).probe,
            Some(ProbeKind::Identity)
        );
        assert!(!key(&mut engine, 3_300, true).typing_hint);
    }

    #[test]
    fn probes_of_another_window_are_ignored_by_the_typing_track() {
        let mut engine = ready_engine();
        for i in 1..=30u64 {
            key(&mut engine, i * 100, true);
        }
        engine.on_focus_probe(
            FocusProbe {
                window: "0x00020000".to_string(),
                ..editable_probe("5.0.0", false)
            },
            3_100,
        );
        // The tracked control is unchanged, so the count continues (30 + 29 = 59, then 60th triggers).
        for i in 31..60u64 {
            assert!(!key(&mut engine, i * 100, true).typing_hint);
        }
        assert!(key(&mut engine, 60 * 100, true).typing_hint);
    }

    #[test]
    fn full_hot_word_flow() {
        let mut engine = LearningEngine::new();
        let record = paste_record(Some("今天开会"));
        assert_eq!(engine.on_paste(&record, 1_100), Actions::default());
        assert!(engine.is_observing_paste());

        // Typing in the pasted window: confirm the control first.
        let actions = engine.on_input(2_000, Some(WINDOW), true);
        assert_eq!(actions.probe, Some(ProbeKind::Identity));
        assert_eq!(
            engine.on_focus_probe(editable_probe("2A.4.7", true), 2_010),
            Actions::default()
        );
        assert_eq!(engine.advance(3_000), Actions::default(), "still typing");

        // 1.5 seconds without input: read the control text once.
        let actions = engine.advance(3_510);
        assert_eq!(actions.probe, Some(ProbeKind::Text));
        assert_eq!(engine.advance(3_600), Actions::default());

        let actions = engine.on_focus_probe(
            FocusProbe {
                text: Some("今天开会 讨论预算".to_string()),
                ..editable_probe("2A.4.7", true)
            },
            3_700,
        );
        assert_eq!(actions.learn, vec!["讨论预算"]);
        assert!(!engine.is_observing_paste());
    }

    #[test]
    fn edits_in_another_control_or_window_are_not_learned() {
        // Another control of the same window.
        let mut engine = LearningEngine::new();
        engine.on_paste(&paste_record(Some("今天开会")), 1_100);
        assert_eq!(
            engine.on_input(2_000, Some(WINDOW), true).probe,
            Some(ProbeKind::Identity)
        );
        assert_eq!(
            engine.on_focus_probe(editable_probe("99.9.9", true), 2_010),
            Actions::default()
        );
        assert!(!engine.is_observing_paste());

        // Another window.
        let mut engine = LearningEngine::new();
        engine.on_paste(&paste_record(Some("今天开会")), 1_100);
        assert_eq!(
            engine.on_input(2_000, Some("0x00020000"), true),
            Actions::default()
        );
        assert!(!engine.is_observing_paste());

        // Text read from another control during the read.
        let mut engine = LearningEngine::new();
        engine.on_paste(&paste_record(Some("今天开会")), 1_100);
        engine.on_input(2_000, Some(WINDOW), true);
        engine.on_focus_probe(editable_probe("2A.4.7", true), 2_010);
        assert_eq!(engine.advance(3_510).probe, Some(ProbeKind::Text));
        let actions = engine.on_focus_probe(
            FocusProbe {
                text: Some("今天开会 讨论预算".to_string()),
                ..editable_probe("99.9.9", true)
            },
            3_700,
        );
        assert!(actions.learn.is_empty());
    }

    #[test]
    fn observation_stops_after_15_seconds_or_when_the_read_takes_too_long() {
        let mut engine = LearningEngine::new();
        engine.on_paste(&paste_record(Some("今天开会")), 1_100);
        assert_eq!(engine.advance(16_100), Actions::default());
        assert!(!engine.is_observing_paste());

        let mut engine = LearningEngine::new();
        engine.on_paste(&paste_record(Some("今天开会")), 1_100);
        engine.on_input(2_000, Some(WINDOW), true);
        engine.on_focus_probe(editable_probe("2A.4.7", true), 2_010);
        assert_eq!(engine.advance(3_510).probe, Some(ProbeKind::Text));
        assert_eq!(engine.advance(3_510 + READ_TIMEOUT_MS), Actions::default());
        assert!(engine.is_observing_paste());
        engine.advance(3_511 + READ_TIMEOUT_MS);
        assert!(!engine.is_observing_paste());

        // A paste record that arrives late is not observed.
        let mut engine = LearningEngine::new();
        engine.on_paste(
            &paste_record(Some("今天开会")),
            1_000 + OBSERVE_AFTER_PASTE_MS + 1,
        );
        assert!(!engine.is_observing_paste());
    }

    #[test]
    fn input_that_is_not_an_edit_extends_the_observation_only() {
        let mut engine = LearningEngine::new();
        engine.on_paste(&paste_record(Some("今天开会")), 1_100);
        // Arrow keys right after the paste do not start the observation.
        assert_eq!(
            engine.on_input(2_000, Some(WINDOW), false),
            Actions::default()
        );
        assert_eq!(engine.advance(3_600), Actions::default());

        engine.on_input(4_000, Some(WINDOW), true);
        engine.on_focus_probe(editable_probe("2A.4.7", true), 4_010);
        // Non-edit input keeps the observation alive.
        assert_eq!(engine.advance(5_000), Actions::default());
        assert_eq!(
            engine.on_input(5_400, Some(WINDOW), false),
            Actions::default()
        );
        assert_eq!(engine.advance(6_899), Actions::default());
        assert_eq!(engine.advance(6_900).probe, Some(ProbeKind::Text));
    }

    #[test]
    fn paste_without_control_text_is_not_observed() {
        let mut engine = LearningEngine::new();
        engine.on_paste(&paste_record(None), 1_100);
        assert!(!engine.is_observing_paste());
        let mut record = paste_record(Some("今天开会"));
        record.control_id.clear();
        engine.on_paste(&record, 1_100);
        assert!(!engine.is_observing_paste());
        // A new paste replaces the previous one.
        let mut engine = LearningEngine::new();
        engine.on_paste(&paste_record(Some("今天开会")), 1_100);
        engine.on_paste(&paste_record(None), 1_200);
        assert!(!engine.is_observing_paste());
    }

    #[test]
    fn next_wake_follows_the_observation() {
        let mut engine = LearningEngine::new();
        assert_eq!(engine.next_wake_ms(0), None);
        engine.on_paste(&paste_record(Some("今天开会")), 1_100);
        assert_eq!(
            engine.next_wake_ms(1_200),
            Some(OBSERVE_AFTER_PASTE_MS - 200)
        );
        engine.on_input(2_000, Some(WINDOW), true);
        engine.on_focus_probe(editable_probe("2A.4.7", true), 2_010);
        assert_eq!(
            engine.next_wake_ms(2_500),
            Some(hot_words::IDLE_BEFORE_READ_MS - 490)
        );
        assert_eq!(engine.advance(3_510).probe, Some(ProbeKind::Text));
        assert_eq!(engine.next_wake_ms(3_600), Some(READ_TIMEOUT_MS - 90));
    }

    #[test]
    fn repeated_paste_watch_ends_when_the_user_stops_without_editing() {
        let mut engine = LearningEngine::new();
        engine.on_paste(&paste_record(Some("今天开会")), 1_100);
        assert_eq!(engine.next_wake_ms(16_100), Some(0));
        engine.advance(16_101);
        assert!(!engine.is_observing_paste());
        assert_eq!(engine.next_wake_ms(16_102), None);
    }
}
