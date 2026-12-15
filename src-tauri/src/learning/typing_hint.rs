//! Pure logic of the typing hint (R42): a notice is offered when the user
//! typed 60 keys within 20 seconds in an editable control and has not used
//! voice input for at least 10 minutes. The user can close the notice for the
//! rest of the day; it is offered at most 3 times per day.

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

/// Length of the window in which the keys are counted.
pub const TYPING_WINDOW_MS: u64 = 20_000;
/// Keys inside [`TYPING_WINDOW_MS`] that trigger the hint check.
pub const TYPING_KEY_THRESHOLD: usize = 60;
/// Minimum time since the last dictation start before a hint may be shown.
pub const VOICE_IDLE_BEFORE_HINT_MS: i64 = 10 * 60 * 1000;
/// Maximum hints per local day.
pub const MAX_HINTS_PER_DAY: u32 = 3;
/// Minimum spacing between two reads of the focused control, so that a key
/// burst does not turn into a burst of UI Automation probes.
pub const FOCUS_PROBE_INTERVAL_MS: u64 = 400;

/// Per-day bookkeeping of shown and dismissed hints.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TypingHintState {
    /// Local day (`YYYY-MM-DD`) the counters below belong to.
    pub day: Option<String>,
    pub shown: u32,
    /// The user closed the hint on that day.
    pub dismissed: bool,
}

/// Facts that decide whether a hint may be shown right now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HintGate {
    pub enabled: bool,
    /// A dictation session is running.
    pub dictation_busy: bool,
    /// The settings window is learning a hotkey.
    pub hotkey_capturing: bool,
    pub onboarding_active: bool,
    /// A toast notice is already on screen.
    pub notice_showing: bool,
    /// Epoch milliseconds of the last dictation start, when there was one.
    pub last_dictation_started_ms: Option<i64>,
    pub now_ms: i64,
}

/// `true` when no dictation started within the last 10 minutes.
pub fn voice_input_is_stale(last_dictation_started_ms: Option<i64>, now_ms: i64) -> bool {
    match last_dictation_started_ms {
        None => true,
        Some(last) => now_ms.saturating_sub(last) >= VOICE_IDLE_BEFORE_HINT_MS,
    }
}

fn counters_for_day(state: &TypingHintState, today: &str) -> (u32, bool) {
    if state.day.as_deref() == Some(today) {
        (state.shown, state.dismissed)
    } else {
        (0, false)
    }
}

/// Decides whether the hint may be shown now.
pub fn may_show_hint(state: &TypingHintState, today: &str, gate: &HintGate) -> bool {
    let (shown, dismissed) = counters_for_day(state, today);
    gate.enabled
        && !gate.dictation_busy
        && !gate.hotkey_capturing
        && !gate.onboarding_active
        && !gate.notice_showing
        && !dismissed
        && shown < MAX_HINTS_PER_DAY
        && voice_input_is_stale(gate.last_dictation_started_ms, gate.now_ms)
}

/// Records a shown hint; the day counters restart on a new day.
pub fn record_hint_shown(state: &mut TypingHintState, today: &str) {
    let (shown, dismissed) = counters_for_day(state, today);
    state.day = Some(today.to_string());
    state.shown = shown + 1;
    state.dismissed = dismissed;
}

/// Records that the user closed the hint on `today`.
pub fn record_hint_dismissed(state: &mut TypingHintState, today: &str) {
    let (shown, _) = counters_for_day(state, today);
    state.day = Some(today.to_string());
    state.shown = shown;
    state.dismissed = true;
}

/// Sliding-window counter of key press times (epoch milliseconds).
#[derive(Debug, Default)]
pub struct TypingCounter {
    presses_ms: VecDeque<u64>,
}

impl TypingCounter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a key press and returns the number of presses inside the window
    /// ending at `now_ms`.
    pub fn record(&mut self, now_ms: u64, window_ms: u64) -> usize {
        self.presses_ms.push_back(now_ms);
        self.drop_expired(now_ms, window_ms);
        self.presses_ms.len()
    }

    fn drop_expired(&mut self, now_ms: u64, window_ms: u64) {
        while let Some(&oldest) = self.presses_ms.front() {
            if now_ms.saturating_sub(oldest) >= window_ms {
                self.presses_ms.pop_front();
            } else {
                break;
            }
        }
    }

    pub fn len(&self) -> usize {
        self.presses_ms.len()
    }

    pub fn is_empty(&self) -> bool {
        self.presses_ms.is_empty()
    }

    pub fn reset(&mut self) {
        self.presses_ms.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(day: &str, shown: u32, dismissed: bool) -> TypingHintState {
        TypingHintState {
            day: Some(day.to_string()),
            shown,
            dismissed,
        }
    }

    fn open_gate() -> HintGate {
        HintGate {
            enabled: true,
            now_ms: 1_000_000,
            ..HintGate::default()
        }
    }

    #[test]
    fn counter_counts_presses_inside_the_window_only() {
        let mut counter = TypingCounter::new();
        for i in 0..59u64 {
            assert_eq!(counter.record(i * 100, TYPING_WINDOW_MS), (i + 1) as usize);
        }
        assert_eq!(counter.record(59 * 100, TYPING_WINDOW_MS), 60);
        // At 20_000 ms, only key 0 (at t=0) has expired (age 20_000 >= 20_000),
        // so 59 older keys remain plus the new press = 60.
        // At 21_000 ms, keys 0..=10 (t=0..=1_000) have expired (11 keys), leaving
        // 49 older keys + 1 new key = 50.
        assert_eq!(counter.record(21_000, TYPING_WINDOW_MS), 50);
        assert_eq!(counter.record(100_000, TYPING_WINDOW_MS), 1);
        counter.reset();
        assert!(counter.is_empty());
    }

    #[test]
    fn hint_needs_60_keys_inside_20_seconds() {
        let mut counter = TypingCounter::new();
        for i in 0..59u64 {
            counter.record(i * 250, TYPING_WINDOW_MS);
        }
        assert_eq!(counter.len(), 59, "59 keys never reach the threshold");

        // The same 60 keys spread over more than 20 seconds never reach it.
        let mut spread = TypingCounter::new();
        for i in 0..200u64 {
            spread.record(i * 350, TYPING_WINDOW_MS);
        }
        assert!(spread.len() < TYPING_KEY_THRESHOLD);
    }

    #[test]
    fn hint_allowed_when_idle_and_within_limits() {
        let s = state("2026-12-13", 2, false);
        assert!(may_show_hint(&s, "2026-12-13", &open_gate()));
        assert!(!may_show_hint(
            &state("2026-12-13", 3, false),
            "2026-12-13",
            &open_gate()
        ));
        assert!(!may_show_hint(
            &state("2026-12-13", 0, true),
            "2026-12-13",
            &open_gate()
        ));
    }

    #[test]
    fn busy_states_block_the_hint() {
        let s = state("2026-12-13", 0, false);
        let dictating = HintGate {
            dictation_busy: true,
            ..open_gate()
        };
        assert!(!may_show_hint(&s, "2026-12-13", &dictating));
        let capturing = HintGate {
            hotkey_capturing: true,
            ..open_gate()
        };
        assert!(!may_show_hint(&s, "2026-12-13", &capturing));
        let onboarding = HintGate {
            onboarding_active: true,
            ..open_gate()
        };
        assert!(!may_show_hint(&s, "2026-12-13", &onboarding));
        let showing = HintGate {
            notice_showing: true,
            ..open_gate()
        };
        assert!(!may_show_hint(&s, "2026-12-13", &showing));
        let disabled = HintGate {
            enabled: false,
            ..open_gate()
        };
        assert!(!may_show_hint(&s, "2026-12-13", &disabled));
    }

    #[test]
    fn voice_input_within_ten_minutes_blocks_the_hint() {
        let s = state("2026-12-13", 0, false);
        let now = 10_000_000i64;
        let recent = HintGate {
            now_ms: now,
            last_dictation_started_ms: Some(now - (VOICE_IDLE_BEFORE_HINT_MS - 1)),
            ..open_gate()
        };
        assert!(!may_show_hint(&s, "2026-12-13", &recent));
        let exactly_idle = HintGate {
            now_ms: now,
            last_dictation_started_ms: Some(now - VOICE_IDLE_BEFORE_HINT_MS),
            ..open_gate()
        };
        assert!(may_show_hint(&s, "2026-12-13", &exactly_idle));
        let never = HintGate {
            now_ms: now,
            last_dictation_started_ms: None,
            ..open_gate()
        };
        assert!(may_show_hint(&s, "2026-12-13", &never));
        // A clock moved backwards never counts as idle.
        assert!(!voice_input_is_stale(Some(now + 5_000), now));
    }

    #[test]
    fn day_rollover_resets_limits_and_dismissal() {
        let yesterday = state("2026-12-12", 3, true);
        assert!(may_show_hint(&yesterday, "2026-12-13", &open_gate()));

        let mut s = TypingHintState::default();
        record_hint_shown(&mut s, "2026-12-12");
        record_hint_dismissed(&mut s, "2026-12-12");
        assert_eq!(s, state("2026-12-12", 1, true));
        record_hint_shown(&mut s, "2026-12-13");
        assert_eq!(s, state("2026-12-13", 1, false));
    }

    #[test]
    fn shown_and_dismissed_bookkeeping() {
        let mut s = TypingHintState::default();
        record_hint_shown(&mut s, "2026-12-13");
        record_hint_shown(&mut s, "2026-12-13");
        assert_eq!(s.shown, 2);
        record_hint_dismissed(&mut s, "2026-12-13");
        assert_eq!(s, state("2026-12-13", 2, true));
        assert_eq!(
            serde_json::to_string(&s).unwrap(),
            r#"{"day":"2026-12-13","shown":2,"dismissed":true}"#
        );
        let restored: TypingHintState = serde_json::from_str(r#"{"shown":1}"#).unwrap();
        assert_eq!(restored.day, None);
        assert_eq!(restored.shown, 1);
        assert!(!restored.dismissed);
    }
}
