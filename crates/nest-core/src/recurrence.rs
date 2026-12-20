// SPDX-License-Identifier: GPL-3.0-or-later
//! Simple repeating events: daily, weekly, monthly or yearly.

use jiff::{Span, Timestamp, tz::TimeZone};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Frequency {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recurrence {
    pub freq: Frequency,
    /// Last instant (inclusive) an occurrence may start at; `None` repeats forever.
    pub until_ms: Option<i64>,
}

#[derive(Debug, thiserror::Error)]
pub enum RecurrenceError {
    #[error("unknown time zone {0:?}")]
    UnknownZone(String),
}

/// Upper bound on series steps examined per call, so a huge range (or a start far in the past)
/// cannot loop for long. Daily events are covered for about 270 years.
const MAX_STEPS: i64 = 100_000;

/// Start times of the series that fall in `from_ms..=to_ms` (both ends inclusive), as epoch ms.
///
/// The first occurrence is `start_ms`; the rest keep its local wall-clock time in `zone`. Each is
/// computed as `start + n * period` from the ORIGINAL start (never from the previous occurrence),
/// so month-end clamping does not drift (Jan 31, Feb 28, Mar 31). `rule.until_ms` is inclusive.
/// Stops after [`MAX_STEPS`] steps from the start.
pub fn occurrences_between(
    start_ms: i64,
    zone: &str,
    rule: &Recurrence,
    from_ms: i64,
    to_ms: i64,
) -> Result<Vec<i64>, RecurrenceError> {
    let bad = || RecurrenceError::UnknownZone(zone.to_string());
    let tz = TimeZone::get(zone).map_err(|_| bad())?;
    let start = Timestamp::from_millisecond(start_ms)
        .map_err(|_| bad())?
        .to_zoned(tz);
    let last = rule.until_ms.map_or(to_ms, |u| u.min(to_ms));
    let mut out = Vec::new();
    for n in 0..MAX_STEPS {
        let span = match rule.freq {
            Frequency::Daily => Span::new().days(n),
            Frequency::Weekly => Span::new().weeks(n),
            Frequency::Monthly => Span::new().months(n),
            Frequency::Yearly => Span::new().years(n),
        };
        // Out of jiff's supported range: nothing further can be represented.
        let Ok(at) = start.checked_add(span) else {
            break;
        };
        let t = at.timestamp().as_millisecond();
        if t > last {
            break;
        }
        if t >= from_ms {
            out.push(t);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    fn ms(zone: &str, y: i16, m: i8, d: i8, h: i8) -> i64 {
        date(y, m, d)
            .at(h, 0, 0, 0)
            .to_zoned(TimeZone::get(zone).unwrap())
            .unwrap()
            .timestamp()
            .as_millisecond()
    }

    fn rule(freq: Frequency, until_ms: Option<i64>) -> Recurrence {
        Recurrence { freq, until_ms }
    }

    #[test]
    fn weekly_0900_stays_0900_local_across_spring_forward() {
        let start = ms("Europe/Lisbon", 2027, 3, 27, 9);
        let got = occurrences_between(
            start,
            "Europe/Lisbon",
            &rule(Frequency::Weekly, None),
            start,
            start + 8 * 86_400_000,
        )
        .unwrap();
        let next = ms("Europe/Lisbon", 2027, 4, 3, 9);
        assert_eq!(got, vec![start, next]);
        let utc = Timestamp::from_millisecond(next).unwrap().to_string();
        assert!(utc.starts_with("2027-04-03T08:00:00"), "{utc}");
    }

    #[test]
    fn monthly_on_the_31st_uses_last_day_of_short_months() {
        let start = ms("Europe/Lisbon", 2027, 1, 31, 9);
        let got = occurrences_between(
            start,
            "Europe/Lisbon",
            &rule(Frequency::Monthly, None),
            start,
            ms("Europe/Lisbon", 2027, 3, 31, 23),
        )
        .unwrap();
        assert_eq!(
            got,
            vec![
                start,
                ms("Europe/Lisbon", 2027, 2, 28, 9),
                ms("Europe/Lisbon", 2027, 3, 31, 9)
            ]
        );
    }

    #[test]
    fn yearly_feb_29_falls_on_feb_28_in_common_years() {
        let start = ms("Europe/Lisbon", 2028, 2, 29, 9);
        let got = occurrences_between(
            start,
            "Europe/Lisbon",
            &rule(Frequency::Yearly, None),
            start,
            ms("Europe/Lisbon", 2029, 12, 31, 0),
        )
        .unwrap();
        assert_eq!(got, vec![start, ms("Europe/Lisbon", 2029, 2, 28, 9)]);
    }

    #[test]
    fn until_is_inclusive_and_stops_the_series() {
        let start = ms("Europe/Lisbon", 2027, 5, 1, 9);
        let third = ms("Europe/Lisbon", 2027, 5, 3, 9);
        let got = occurrences_between(
            start,
            "Europe/Lisbon",
            &rule(Frequency::Daily, Some(third)),
            start,
            ms("Europe/Lisbon", 2027, 5, 10, 0),
        )
        .unwrap();
        assert_eq!(got.len(), 3);
        assert_eq!(*got.last().unwrap(), third);
    }

    #[test]
    fn unknown_zone_is_an_error() {
        let r = occurrences_between(0, "Mars/Olympus", &rule(Frequency::Daily, None), 0, 1);
        assert!(matches!(r, Err(RecurrenceError::UnknownZone(_))));
    }
}
