// SPDX-License-Identifier: GPL-3.0-or-later
//! Pure presentation logic that turns core domain types into rows for the Slint UI.

use crate::{EventRow, TaskRow};
use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use nest_core::Household;
use nest_core::model::{Person, RecordId};
use nest_core::recurrence::occurrences_between;

fn saturating_i32(id: u64) -> i32 {
    i32::try_from(id).unwrap_or(i32::MAX)
}

/// Local `[start, end)` day boundaries in epoch milliseconds, or `None` for an invalid date.
fn day_bounds(day: (i32, u8, u8), tz: &TimeZone) -> Option<(i64, i64)> {
    let year = i16::try_from(day.0).ok()?;
    let month = i8::try_from(day.1).ok()?;
    let day_of_month = i8::try_from(day.2).ok()?;
    let date = Date::new(year, month, day_of_month).ok()?;
    let start = date
        .at(12, 0, 0, 0)
        .to_zoned(tz.clone())
        .ok()?
        .start_of_day()
        .ok()?;
    let end = date
        .tomorrow()
        .ok()?
        .at(12, 0, 0, 0)
        .to_zoned(tz.clone())
        .ok()?
        .start_of_day()
        .ok()?;
    Some((
        start.timestamp().as_millisecond(),
        end.timestamp().as_millisecond(),
    ))
}

/// "HH:MM" in `tz`, or `--:--` if the instant is out of jiff's range.
fn hhmm(ms: i64, tz: &TimeZone) -> String {
    Timestamp::from_millisecond(ms)
        .ok()
        .map(|ts| ts.to_zoned(tz.clone()).datetime())
        .map(|dt| format!("{:02}:{:02}", dt.hour(), dt.minute()))
        .unwrap_or_else(|| "--:--".to_string())
}

/// The events (including recurring occurrences) visible on one local calendar day.
///
/// `day` is a local date `(year, month, day)` in `zone`; an unknown zone falls back to UTC and
/// an invalid date yields no rows. Rows are sorted by occurrence start, then record id.
pub fn events_for_day(household: &Household, day: (i32, u8, u8), zone: &str) -> Vec<EventRow> {
    let (tz, zone_name) = match TimeZone::get(zone) {
        Ok(tz) => (tz, zone),
        Err(_) => (TimeZone::UTC, "UTC"),
    };
    let Some((day_start, day_end)) = day_bounds(day, &tz) else {
        return Vec::new();
    };
    let last_ms = day_end.saturating_sub(1);

    let mut rows: Vec<(i64, RecordId, EventRow)> = Vec::new();
    for (id, draft) in household.live_events() {
        let start_ms = match draft.recurrence {
            None => {
                if draft.start_ms < day_start || draft.start_ms >= day_end {
                    continue;
                }
                draft.start_ms
            }
            Some(rule) => {
                let occurrences =
                    occurrences_between(draft.start_ms, zone_name, &rule, day_start, last_ms)
                        .unwrap_or_default();
                let Some(&first) = occurrences.first() else {
                    continue;
                };
                first
            }
        };
        let time = if draft.all_day {
            "All day".to_string()
        } else {
            let duration = draft.end_ms.saturating_sub(draft.start_ms);
            let end_ms = start_ms.saturating_add(duration);
            format!("{}–{}", hhmm(start_ms, &tz), hhmm(end_ms, &tz))
        };
        rows.push((
            start_ms,
            id,
            EventRow {
                id: saturating_i32(id.0),
                title: draft.title.into(),
                time: time.into(),
                all_day: draft.all_day,
                location: draft.location.into(),
            },
        ));
    }
    rows.sort_by_key(|(start, id, _)| (*start, *id));
    rows.into_iter().map(|(_, _, row)| row).collect()
}

/// The live tasks, undone ones first, for the tasks screen.
///
/// Within each done/undone group rows are ordered by record id, so the order is deterministic.
pub fn task_rows(household: &Household) -> Vec<TaskRow> {
    let mut rows: Vec<(bool, RecordId, TaskRow)> = household
        .live_tasks()
        .into_iter()
        .map(|(id, draft)| {
            let assignee: String = draft
                .assignee
                .map(|person: Person| household.name(person).to_string())
                .unwrap_or_default();
            let done = draft.done;
            let row = TaskRow {
                id: saturating_i32(id.0),
                title: draft.title.into(),
                done,
                due: draft.due.unwrap_or_default().into(),
                assignee: assignee.into(),
            };
            (done, id, row)
        })
        .collect();
    rows.sort_by_key(|(done, id, _)| (*done, *id));
    rows.into_iter().map(|(_, _, row)| row).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::Date;
    use jiff::tz::TimeZone;
    use nest_core::clock::{Clock, DeviceId};
    use nest_core::model::{EventDraft, Person, RecordId, TaskDraft};
    use nest_core::recurrence::{Frequency, Recurrence};

    const NOW: u64 = 1_000_000;
    const LISBON: &str = "Europe/Lisbon";

    fn ms(zone: &str, year: i16, month: i8, day: i8, hour: i8, minute: i8) -> i64 {
        Date::new(year, month, day)
            .unwrap()
            .at(hour, minute, 0, 0)
            .to_zoned(TimeZone::get(zone).unwrap())
            .unwrap()
            .timestamp()
            .as_millisecond()
    }

    fn event(title: &str, start_ms: i64, end_ms: i64, zone: &str) -> EventDraft {
        EventDraft {
            title: title.into(),
            start_ms,
            end_ms,
            all_day: false,
            zone: zone.into(),
            notes: String::new(),
            location: String::new(),
            recurrence: None,
        }
    }

    fn task(title: &str, done: bool) -> TaskDraft {
        TaskDraft {
            title: title.into(),
            notes: String::new(),
            done,
            due: None,
            assignee: None,
        }
    }

    #[test]
    fn event_on_the_requested_day_appears_and_other_days_do_not() {
        let mut household = Household::default();
        let mut clock = Clock::new(DeviceId(1), None);
        let start = ms(LISBON, 2027, 5, 10, 9, 0);
        let mut dentist = event("Dentist", start, start + 60 * 60 * 1000, LISBON);
        dentist.location = "Clinic".into();
        household
            .upsert_event(&mut clock, NOW, RecordId(2), dentist)
            .unwrap();
        let other_day = ms(LISBON, 2027, 5, 11, 9, 0);
        household
            .upsert_event(
                &mut clock,
                NOW,
                RecordId(1),
                event("Other day", other_day, other_day + 60 * 60 * 1000, LISBON),
            )
            .unwrap();

        let rows = events_for_day(&household, (2027, 5, 10), LISBON);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, 2);
        assert_eq!(rows[0].title.as_str(), "Dentist");
        assert_eq!(rows[0].time.as_str(), "09:00–10:00");
        assert_eq!(rows[0].location.as_str(), "Clinic");
        assert!(!rows[0].all_day);
    }

    #[test]
    fn weekly_recurring_event_appears_on_a_later_occurrence_day() {
        let mut household = Household::default();
        let mut clock = Clock::new(DeviceId(1), None);
        let start = ms(LISBON, 2027, 5, 3, 9, 0);
        let mut weekly = event("Standup", start, start + 30 * 60 * 1000, LISBON);
        weekly.recurrence = Some(Recurrence {
            freq: Frequency::Weekly,
            until_ms: None,
        });
        household
            .upsert_event(&mut clock, NOW, RecordId(7), weekly)
            .unwrap();

        let rows = events_for_day(&household, (2027, 5, 17), LISBON);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].title.as_str(), "Standup");
        assert_eq!(rows[0].time.as_str(), "09:00–09:30");
        assert!(events_for_day(&household, (2027, 5, 18), LISBON).is_empty());
    }

    #[test]
    fn all_day_event_shows_all_day_time() {
        let mut household = Household::default();
        let mut clock = Clock::new(DeviceId(1), None);
        let start = ms(LISBON, 2027, 6, 1, 0, 0);
        let mut holiday = event("Holiday", start, start + 24 * 60 * 60 * 1000, LISBON);
        holiday.all_day = true;
        household
            .upsert_event(&mut clock, NOW, RecordId(1), holiday)
            .unwrap();

        let rows = events_for_day(&household, (2027, 6, 1), LISBON);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].time.as_str(), "All day");
        assert!(rows[0].all_day);
    }

    #[test]
    fn invalid_day_and_unknown_zone_do_not_panic() {
        let mut household = Household::default();
        let mut clock = Clock::new(DeviceId(1), None);
        let start = ms("UTC", 2027, 5, 10, 9, 0);
        household
            .upsert_event(
                &mut clock,
                NOW,
                RecordId(1),
                event("Utc event", start, start + 1000, "UTC"),
            )
            .unwrap();

        assert!(events_for_day(&household, (2027, 2, 30), LISBON).is_empty());
        assert!(events_for_day(&household, (100_000, 5, 10), LISBON).is_empty());
        let rows = events_for_day(&household, (2027, 5, 10), "Mars/Olympus");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].time.as_str(), "09:00–09:00");
    }

    #[test]
    fn task_rows_puts_done_tasks_last() {
        let mut household = Household::default();
        let mut clock = Clock::new(DeviceId(1), None);
        household
            .upsert_task(&mut clock, NOW, RecordId(1), task("already done", true))
            .unwrap();
        household
            .upsert_task(&mut clock, NOW, RecordId(2), task("open one", false))
            .unwrap();
        household
            .upsert_task(&mut clock, NOW, RecordId(3), task("open two", false))
            .unwrap();

        let rows = task_rows(&household);
        let titles: Vec<_> = rows.iter().map(|r| r.title.as_str()).collect();
        assert_eq!(titles, vec!["open one", "open two", "already done"]);
        assert_eq!(
            rows.iter().map(|r| r.done).collect::<Vec<_>>(),
            vec![false, false, true]
        );
    }

    #[test]
    fn task_rows_uses_household_names_for_the_assignee() {
        let mut household = Household::default();
        let mut clock = Clock::new(DeviceId(1), None);
        household.set_name(&mut clock, NOW, Person::A, "Ana".into());
        household.set_name(&mut clock, NOW, Person::B, "Bo".into());
        let mut assigned = task("Take out bins", false);
        assigned.assignee = Some(Person::B);
        assigned.due = Some("2027-05-10".into());
        household
            .upsert_task(&mut clock, NOW, RecordId(1), assigned)
            .unwrap();
        household
            .upsert_task(&mut clock, NOW, RecordId(2), task("Unassigned", false))
            .unwrap();

        let rows = task_rows(&household);
        assert_eq!(rows[0].assignee.as_str(), "Bo");
        assert_eq!(rows[0].due.as_str(), "2027-05-10");
        assert_eq!(rows[1].assignee.as_str(), "");
        assert_eq!(rows[1].due.as_str(), "");
    }
}
