//! Days that end at the cutoff hour instead of midnight, in local time.

use std::collections::BTreeSet;

use chrono::{DateTime, Datelike, Days, NaiveDate, TimeDelta, TimeZone, Timelike, Utc};

pub struct Calendar<Tz> {
    pub zone: Tz,
    pub cutoff_hour: u32,
}

impl<Tz: TimeZone> Calendar<Tz> {
    pub fn day_of(&self, ts: i64) -> NaiveDate {
        let local = DateTime::<Utc>::from_timestamp(ts, 0)
            .unwrap_or_default()
            .with_timezone(&self.zone)
            .naive_local();
        if local.hour() < self.cutoff_hour {
            local.date() - Days::new(1)
        } else {
            local.date()
        }
    }

    /// The moment a day begins. A clock change can skip the cutoff hour, and
    /// then the day begins at the first hour that exists after it.
    pub fn start_of(&self, day: NaiveDate) -> Option<i64> {
        let cutoff = day.and_hms_opt(self.cutoff_hour, 0, 0)?;
        (0..3).find_map(|hours| {
            self.zone
                .from_local_datetime(&(cutoff + TimeDelta::hours(hours)))
                .earliest()
                .map(|start| start.timestamp())
        })
    }

    /// Splits a span of time into seconds per day.
    pub fn split(&self, start: i64, end: i64) -> Vec<(NaiveDate, i64)> {
        let mut parts = Vec::new();
        let mut from = start;
        while from < end {
            let day = self.day_of(from);
            let to = match self.start_of(day + Days::new(1)) {
                Some(next) if next > from => next.min(end),
                _ => end,
            };
            parts.push((day, to - from));
            from = to;
        }
        parts
    }
}

/// The first day of the week that `day` is in.
pub fn monday(day: NaiveDate) -> NaiveDate {
    day - Days::new(day.weekday().num_days_from_monday().into())
}

/// Consecutive active days up to today. A today without work yet doesn't break
/// the streak: it still has until the cutoff.
pub fn streak(active: &BTreeSet<NaiveDate>, today: NaiveDate) -> u32 {
    let mut day = today;
    if !active.contains(&day) {
        day = day - Days::new(1);
    }
    let mut count = 0;
    while active.contains(&day) {
        count += 1;
        day = day - Days::new(1);
    }
    count
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use chrono_tz::{America::New_York, Europe::Rome, Tz};

    const HOUR: i64 = 3600;

    fn at(zone: Tz, text: &str) -> i64 {
        let naive = chrono::NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M").unwrap();
        zone.from_local_datetime(&naive)
            .earliest()
            .unwrap()
            .timestamp()
    }

    fn day(text: &str) -> NaiveDate {
        text.parse().unwrap()
    }

    fn rome(cutoff_hour: u32) -> Calendar<Tz> {
        Calendar {
            zone: Rome,
            cutoff_hour,
        }
    }

    #[test]
    fn a_day_ends_at_the_cutoff() {
        let calendar = rome(4);
        assert_eq!(
            calendar.day_of(at(Rome, "2026-03-10 03:59")),
            day("2026-03-09")
        );
        assert_eq!(
            calendar.day_of(at(Rome, "2026-03-10 04:00")),
            day("2026-03-10")
        );
        assert_eq!(
            rome(0).day_of(at(Rome, "2026-03-10 00:00")),
            day("2026-03-10")
        );
    }

    #[test]
    fn a_session_across_the_cutoff_is_split() {
        let parts = rome(4).split(at(Rome, "2026-03-10 03:00"), at(Rome, "2026-03-10 04:30"));
        assert_eq!(
            parts,
            [(day("2026-03-09"), HOUR), (day("2026-03-10"), HOUR / 2)]
        );
        assert!(rome(4).split(100, 100).is_empty());
    }

    #[test]
    fn days_with_a_clock_change_have_23_or_25_hours() {
        // Rome changes its clocks on 2026-03-29 and 2026-10-25, before 04:00,
        // so the change belongs to the day before.
        for (from, to, date, hours) in [
            ("2026-03-28 04:00", "2026-03-29 04:00", "2026-03-28", 23),
            ("2026-10-24 04:00", "2026-10-25 04:00", "2026-10-24", 25),
        ] {
            let parts = rome(4).split(at(Rome, from), at(Rome, to));
            assert_eq!(parts, [(day(date), hours * HOUR)]);
        }
    }

    #[test]
    fn a_cutoff_hour_skipped_by_the_clock_change_still_splits() {
        // In New York 02:00 doesn't exist on 2026-03-08: 01:59 is followed by 03:00.
        let calendar = Calendar {
            zone: New_York,
            cutoff_hour: 2,
        };
        let parts = calendar.split(
            at(New_York, "2026-03-08 01:00"),
            at(New_York, "2026-03-08 04:00"),
        );
        assert_eq!(
            parts,
            [(day("2026-03-07"), HOUR), (day("2026-03-08"), HOUR)]
        );
    }

    #[test]
    fn streaks() {
        let active: BTreeSet<_> = ["2026-03-27", "2026-03-28", "2026-03-29", "2026-03-25"]
            .map(day)
            .into();
        assert_eq!(streak(&active, day("2026-03-29")), 3);
        assert_eq!(
            streak(&active, day("2026-03-30")),
            3,
            "today can still be saved"
        );
        assert_eq!(streak(&active, day("2026-03-31")), 0);
        assert_eq!(streak(&BTreeSet::new(), day("2026-03-31")), 0);
    }

    #[test]
    fn late_commits_around_a_clock_change_keep_the_streak() {
        let calendar = rome(4);
        let active: BTreeSet<_> = [
            "2026-03-28 23:00",
            "2026-03-30 03:30", // Late on the 29th.
            "2026-03-30 12:00",
        ]
        .map(|text| calendar.day_of(at(Rome, text)))
        .into();
        assert_eq!(streak(&active, day("2026-03-30")), 3);
    }
}
