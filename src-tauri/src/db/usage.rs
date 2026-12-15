use std::collections::{BTreeSet, HashMap};

use chrono::{Datelike, Duration, Local, NaiveDate};
use rusqlite::params;

use crate::db::Database;
use crate::error::{AppError, AppResult};
use crate::types::{
    HeatmapDay, ModeFilter, UsageByMode, UsageDay, UsageOverview, UsageStreaks, UsageTotals,
    UsageWeek,
};

impl Database {
    /// Computes usage overview for the current local date.
    pub fn get_usage_overview(
        &self,
        mode: ModeFilter,
        typing_baseline_cpm: u32,
    ) -> AppResult<UsageOverview> {
        let today = Local::now().date_naive();
        self.get_usage_overview_on(mode, typing_baseline_cpm, today)
    }

    /// Deterministic variant taking an explicit `today` date for testing.
    pub fn get_usage_overview_on(
        &self,
        mode: ModeFilter,
        typing_baseline_cpm: u32,
        today: NaiveDate,
    ) -> AppResult<UsageOverview> {
        let baseline = f64::from(typing_baseline_cpm.max(1));

        // Current ISO week: Monday ..= Sunday
        let days_from_monday = i64::from(today.weekday().num_days_from_monday());
        let week_start = today - Duration::days(days_from_monday);
        let week_end = week_start + Duration::days(6);
        let week_start_str = week_start.format("%Y-%m-%d").to_string();
        let week_end_str = week_end.format("%Y-%m-%d").to_string();

        self.with_conn(|conn| {
            // 1. Current week breakdown by date & mode
            let mut week_dictate_chars: i64 = 0;
            let mut week_translate_chars: i64 = 0;
            let mut week_by_date: HashMap<String, i64> = HashMap::new();

            {
                let mut stmt = conn.prepare(
                    "SELECT date, mode, char_count
                     FROM daily_usage
                     WHERE date >= ?1 AND date <= ?2",
                )?;
                let rows = stmt.query_map(params![week_start_str, week_end_str], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, i64>(2)?,
                    ))
                })?;

                for row in rows {
                    let (date, row_mode, chars) = row?;
                    let include = match mode {
                        ModeFilter::All => true,
                        ModeFilter::Dictate => row_mode == "dictate",
                        ModeFilter::Translate => row_mode == "translate",
                    };
                    if !include {
                        continue;
                    }
                    if row_mode == "dictate" {
                        week_dictate_chars += chars;
                    } else if row_mode == "translate" {
                        week_translate_chars += chars;
                    }
                    *week_by_date.entry(date).or_insert(0) += chars;
                }
            }

            let mut days = Vec::with_capacity(7);
            for offset in 0..7 {
                let d = week_start + Duration::days(offset);
                let ds = d.format("%Y-%m-%d").to_string();
                let chars = week_by_date.get(&ds).copied().unwrap_or(0);
                days.push(UsageDay { date: ds, chars });
            }
            let week_asr_chars = week_dictate_chars + week_translate_chars;

            // 2. All-time totals filtered by mode
            let (total_sessions, total_chars, total_duration_ms): (i64, i64, i64) = match mode {
                ModeFilter::All => conn.query_row(
                    "SELECT COALESCE(SUM(session_count), 0),
                            COALESCE(SUM(char_count), 0),
                            COALESCE(SUM(duration_ms), 0)
                     FROM daily_usage",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )?,
                ModeFilter::Dictate => conn.query_row(
                    "SELECT COALESCE(SUM(session_count), 0),
                            COALESCE(SUM(char_count), 0),
                            COALESCE(SUM(duration_ms), 0)
                     FROM daily_usage
                     WHERE mode = 'dictate'",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )?,
                ModeFilter::Translate => conn.query_row(
                    "SELECT COALESCE(SUM(session_count), 0),
                            COALESCE(SUM(char_count), 0),
                            COALESCE(SUM(duration_ms), 0)
                     FROM daily_usage
                     WHERE mode = 'translate'",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )?,
            };

            let average_speed_cpm = if total_duration_ms > 0 {
                let minutes = (total_duration_ms as f64) / 60_000.0;
                round1((total_chars as f64) / minutes)
            } else {
                0.0
            };

            let speed_improvement_percent = if average_speed_cpm > 0.0 {
                round1(((average_speed_cpm - baseline) / baseline) * 100.0)
            } else {
                0.0
            };

            let typing_time_ms = ((total_chars as f64) / baseline) * 60_000.0;
            let time_saved_ms = (typing_time_ms - (total_duration_ms as f64))
                .max(0.0)
                .round() as i64;

            // 3. Active days & streaks filtered by mode
            let active_dates_sql = match mode {
                ModeFilter::All => {
                    "SELECT DISTINCT date FROM daily_usage WHERE char_count > 0 OR session_count > 0"
                }
                ModeFilter::Dictate => {
                    "SELECT DISTINCT date FROM daily_usage WHERE mode = 'dictate' AND (char_count > 0 OR session_count > 0)"
                }
                ModeFilter::Translate => {
                    "SELECT DISTINCT date FROM daily_usage WHERE mode = 'translate' AND (char_count > 0 OR session_count > 0)"
                }
            };
            let mut active_dates = BTreeSet::new();
            {
                let mut stmt = conn.prepare(active_dates_sql)?;
                let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
                for date_str in rows {
                    let ds = date_str?;
                    if let Ok(parsed) = NaiveDate::parse_from_str(&ds, "%Y-%m-%d") {
                        active_dates.insert(parsed);
                    }
                }
            }

            let streaks = compute_streaks(&active_dates, today);

            Ok(UsageOverview {
                week: UsageWeek {
                    asr_chars: week_asr_chars,
                    by_mode: UsageByMode {
                        dictate: week_dictate_chars,
                        translate: week_translate_chars,
                    },
                    days,
                },
                totals: UsageTotals {
                    speech_duration_ms: total_duration_ms,
                    speed_improvement_percent,
                    completed_count: total_sessions,
                    time_saved_ms,
                    asr_chars: total_chars,
                    average_speed_cpm,
                },
                streaks,
            })
        })
    }

    /// Returns one `HeatmapDay` entry for every calendar day in `month` (`"YYYY-MM"`),
    /// with heat level `0..=3` matching `ipc-contract.md` §2.
    pub fn get_usage_heatmap(&self, month: &str) -> AppResult<Vec<HeatmapDay>> {
        let (year, month_num) = parse_year_month(month)?;
        let first_day = NaiveDate::from_ymd_opt(year, month_num, 1)
            .ok_or_else(|| AppError::invalid_arg(format!("Invalid month: {month}")))?;
        let next_month_first = if month_num == 12 {
            NaiveDate::from_ymd_opt(year + 1, 1, 1)
        } else {
            NaiveDate::from_ymd_opt(year, month_num + 1, 1)
        }
        .ok_or_else(|| AppError::invalid_arg(format!("Invalid month: {month}")))?;
        let last_day = next_month_first - Duration::days(1);

        let start_str = first_day.format("%Y-%m-%d").to_string();
        let end_str = last_day.format("%Y-%m-%d").to_string();

        let chars_by_date: HashMap<String, i64> = self.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT date, COALESCE(SUM(char_count), 0)
                 FROM daily_usage
                 WHERE date >= ?1 AND date <= ?2
                 GROUP BY date",
            )?;
            let rows = stmt.query_map(params![start_str, end_str], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
            })?;
            let mut map = HashMap::new();
            for row in rows {
                let (d, c) = row?;
                map.insert(d, c);
            }
            Ok(map)
        })?;

        let day_count = last_day.day();
        let mut result = Vec::with_capacity(day_count as usize);
        for day in 1..=day_count {
            let d = NaiveDate::from_ymd_opt(year, month_num, day).unwrap();
            let ds = d.format("%Y-%m-%d").to_string();
            let chars = chars_by_date.get(&ds).copied().unwrap_or(0);
            result.push(HeatmapDay {
                date: ds,
                level: heatmap_level(chars),
                chars,
            });
        }

        Ok(result)
    }
}

fn heatmap_level(chars: i64) -> u8 {
    match chars {
        ..=0 => 0,
        1..=200 => 1,
        201..=1000 => 2,
        _ => 3,
    }
}

fn parse_year_month(month: &str) -> AppResult<(i32, u32)> {
    let trimmed = month.trim();
    if trimmed.len() != 7 || trimmed.as_bytes()[4] != b'-' {
        return Err(AppError::invalid_arg("month must be formatted as YYYY-MM"));
    }
    let year = trimmed[..4]
        .parse::<i32>()
        .map_err(|_| AppError::invalid_arg("Invalid year in month parameter"))?;
    let month_num = trimmed[5..7]
        .parse::<u32>()
        .map_err(|_| AppError::invalid_arg("Invalid month in month parameter"))?;
    if !(1..=12).contains(&month_num) {
        return Err(AppError::invalid_arg("Month must be between 01 and 12"));
    }
    Ok((year, month_num))
}

fn compute_streaks(active_dates: &BTreeSet<NaiveDate>, today: NaiveDate) -> UsageStreaks {
    let active_days = active_dates.len() as i64;
    if active_dates.is_empty() {
        return UsageStreaks {
            current_days: 0,
            longest_days: 0,
            active_days: 0,
        };
    }

    let mut longest = 0i64;
    let mut run = 0i64;
    let mut prev: Option<NaiveDate> = None;
    for &d in active_dates {
        if prev.is_some_and(|p| p + Duration::days(1) == d) {
            run += 1;
        } else {
            run = 1;
        }
        if run > longest {
            longest = run;
        }
        prev = Some(d);
    }

    // Current streak counts backwards from `today` if active today, else from `today - 1 day`.
    let anchor = if active_dates.contains(&today) {
        Some(today)
    } else if active_dates.contains(&(today - Duration::days(1))) {
        Some(today - Duration::days(1))
    } else {
        None
    };

    let mut current = 0i64;
    if let Some(mut cursor) = anchor {
        while active_dates.contains(&cursor) {
            current += 1;
            cursor -= Duration::days(1);
        }
    }

    UsageStreaks {
        current_days: current,
        longest_days: longest,
        active_days,
    }
}

fn round1(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aggregates_usage_overview_and_monthly_heatmap() {
        let db = Database::open_in_memory().expect("open db");

        // Seed daily_usage rows across February 2026 (28 days) and earlier streak
        db.with_conn(|conn| {
            conn.execute_batch(
                "INSERT INTO daily_usage (date, mode, session_count, char_count, duration_ms) VALUES
                 ('2026-02-01', 'dictate', 2, 120, 60000),
                 ('2026-02-02', 'dictate', 3, 500, 120000),
                 ('2026-02-03', 'translate', 1, 1500, 180000),
                 ('2026-02-09', 'dictate', 2, 240, 60000),
                 ('2026-02-10', 'translate', 1, 160, 60000);",
            )?;
            Ok(())
        })
        .expect("seed usage");

        // 2026-02-10 is a Tuesday (ISO week starts Monday 2026-02-09)
        let today = NaiveDate::from_ymd_opt(2026, 2, 10).unwrap();
        let overview = db
            .get_usage_overview_on(ModeFilter::All, 40, today)
            .expect("overview");

        // Week chars: Feb 9 (240) + Feb 10 (160) = 400
        assert_eq!(overview.week.asr_chars, 400);
        assert_eq!(overview.week.by_mode.dictate, 240);
        assert_eq!(overview.week.by_mode.translate, 160);
        assert_eq!(overview.week.days.len(), 7);
        assert_eq!(overview.week.days[0].date, "2026-02-09");
        assert_eq!(overview.week.days[0].chars, 240);
        assert_eq!(overview.week.days[1].date, "2026-02-10");
        assert_eq!(overview.week.days[1].chars, 160);

        // Totals: 2520 chars over 480000 ms (8 min) => 315.0 cpm
        assert_eq!(overview.totals.completed_count, 9);
        assert_eq!(overview.totals.asr_chars, 2520);
        assert_eq!(overview.totals.speech_duration_ms, 480_000);
        assert!((overview.totals.average_speed_cpm - 315.0).abs() < 0.01);
        // (315 - 40) / 40 * 100 = 687.5%
        assert!((overview.totals.speed_improvement_percent - 687.5).abs() < 0.01);
        // Typing 2520 chars at 40 cpm = 63 min = 3_780_000 ms; saved = 3_300_000 ms
        assert_eq!(overview.totals.time_saved_ms, 3_300_000);

        // Streaks: Feb 1-3 (3 days), Feb 9-10 (2 days ending today)
        assert_eq!(overview.streaks.active_days, 5);
        assert_eq!(overview.streaks.longest_days, 3);
        assert_eq!(overview.streaks.current_days, 2);

        // Monthly heatmap for 2026-02 (28 calendar days)
        let heatmap = db.get_usage_heatmap("2026-02").expect("heatmap");
        assert_eq!(heatmap.len(), 28);
        assert_eq!(
            heatmap[0],
            HeatmapDay {
                date: "2026-02-01".into(),
                level: 1,
                chars: 120
            }
        );
        assert_eq!(
            heatmap[1],
            HeatmapDay {
                date: "2026-02-02".into(),
                level: 2,
                chars: 500
            }
        );
        assert_eq!(
            heatmap[2],
            HeatmapDay {
                date: "2026-02-03".into(),
                level: 3,
                chars: 1500
            }
        );
        assert_eq!(
            heatmap[3],
            HeatmapDay {
                date: "2026-02-04".into(),
                level: 0,
                chars: 0
            }
        );

        // Invalid month rejected
        assert_eq!(
            db.get_usage_heatmap("2026-13").unwrap_err().code,
            "invalidArgument"
        );
    }
}
