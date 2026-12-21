// SPDX-License-Identifier: GPL-3.0-or-later
//! Pure presentation logic that turns core domain types into rows for the Slint UI.

use crate::{DayCell, EventRow, TaskRow};
use jiff::civil::{Date, Weekday};
use jiff::tz::TimeZone;
use jiff::{Span, Timestamp};
use nest_core::Household;
use nest_core::model::{Person, RecordId};
use nest_core::recurrence::occurrences_between;

/// Resolves `zone` to a time zone, falling back to UTC for an unknown name.
fn resolve_zone(zone: &str) -> (TimeZone, &str) {
    match TimeZone::get(zone) {
        Ok(tz) => (tz, zone),
        Err(_) => (TimeZone::UTC, "UTC"),
    }
}

/// The local calendar date `(year, month, day)`, or `None` when it does not exist.
fn date_from_tuple(day: (i32, u8, u8)) -> Option<Date> {
    let year = i16::try_from(day.0).ok()?;
    let month = i8::try_from(day.1).ok()?;
    let day_of_month = i8::try_from(day.2).ok()?;
    Date::new(year, month, day_of_month).ok()
}

/// Local `[start, end)` day boundaries in epoch milliseconds, or `None` for an invalid date.
fn day_bounds(day: (i32, u8, u8), tz: &TimeZone) -> Option<(i64, i64)> {
    let date = date_from_tuple(day)?;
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
    let (tz, zone_name) = resolve_zone(zone);
    events_for_day_in(household, day, &tz, zone_name)
}

fn events_for_day_in(
    household: &Household,
    day: (i32, u8, u8),
    tz: &TimeZone,
    zone_name: &str,
) -> Vec<EventRow> {
    let Some((day_start, day_end)) = day_bounds(day, tz) else {
        return Vec::new();
    };
    let last_ms = day_end.saturating_sub(1);

    let live_events = household.live_events();
    let mut rows: Vec<(i64, RecordId, EventRow)> = Vec::new();
    for (id, draft) in live_events.iter().cloned() {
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
            format!("{}–{}", hhmm(start_ms, tz), hhmm(end_ms, tz))
        };
        rows.push((
            start_ms,
            id,
            EventRow {
                id: live_events
                    .iter()
                    .position(|(live_id, _)| *live_id == id)
                    .and_then(|index| i32::try_from(index + 1).ok())
                    .unwrap_or(i32::MAX),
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

/// "YYYY-MM-DD" for a local calendar date.
fn iso_date(date: Date) -> String {
    format!("{:04}-{:02}-{:02}", date.year(), date.month(), date.day())
}

fn day_cell(
    household: &Household,
    date: Date,
    tz: &TimeZone,
    zone_name: &str,
    in_month: bool,
) -> DayCell {
    let year = i32::from(date.year());
    let month = u8::try_from(date.month()).unwrap_or(1);
    let day_of_month = u8::try_from(date.day()).unwrap_or(1);
    DayCell {
        date: iso_date(date).into(),
        day: i32::from(date.day()),
        has_events: !events_for_day_in(household, (year, month, day_of_month), tz, zone_name)
            .is_empty(),
        in_month,
    }
}

/// One cell per day of `year`-`month` in ascending order, flagging days that have events
/// (including recurring occurrences). An invalid year or month yields no cells; an unknown zone
/// falls back to UTC.
pub fn month_cells(household: &Household, year: i32, month: u8, zone: &str) -> Vec<DayCell> {
    let (tz, zone_name) = resolve_zone(zone);
    let Ok(year) = i16::try_from(year) else {
        return Vec::new();
    };
    let Ok(month) = i8::try_from(month) else {
        return Vec::new();
    };
    let Ok(first) = Date::new(year, month, 1) else {
        return Vec::new();
    };
    let last = first.last_of_month();
    let mut cells = Vec::new();
    let mut date = first;
    loop {
        cells.push(day_cell(household, date, &tz, zone_name, true));
        if date == last {
            break;
        }
        let Ok(next) = date.tomorrow() else {
            break;
        };
        date = next;
    }
    cells
}

/// Six Monday-first weeks covering `year`-`month`, including the overlap days from the previous
/// and next months. Days outside the view month have `in_month = false`. An invalid year or month
/// yields no cells; an unknown zone falls back to UTC.
pub fn month_grid(household: &Household, year: i32, month: u8, zone: &str) -> Vec<DayCell> {
    let (tz, zone_name) = resolve_zone(zone);
    let Ok(year) = i16::try_from(year) else {
        return Vec::new();
    };
    let Ok(month) = i8::try_from(month) else {
        return Vec::new();
    };
    let Ok(first) = Date::new(year, month, 1) else {
        return Vec::new();
    };
    let offset = i64::from(first.weekday().to_monday_zero_offset());
    let Ok(start) = first.checked_add(Span::new().days(-offset)) else {
        return Vec::new();
    };
    let mut cells = Vec::with_capacity(42);
    let mut date = start;
    for _ in 0..42 {
        let in_month = date.year() == year && date.month() == month;
        cells.push(day_cell(household, date, &tz, zone_name, in_month));
        let Ok(next) = date.tomorrow() else {
            break;
        };
        date = next;
    }
    cells
}

/// The seven days Monday to Sunday of the week containing `selected_day`, flagging days that
/// have events. An invalid date yields no cells; an unknown zone falls back to UTC.
pub fn week_days(household: &Household, selected_day: (i32, u8, u8), zone: &str) -> Vec<DayCell> {
    let (tz, zone_name) = resolve_zone(zone);
    let Some(date) = date_from_tuple(selected_day) else {
        return Vec::new();
    };
    // jiff numbers weekdays Monday = 1 through Sunday = 7.
    let offset = i64::from(date.weekday() as i8) - 1;
    let Ok(monday) = date.checked_add(Span::new().days(-offset)) else {
        return Vec::new();
    };
    let mut cells = Vec::with_capacity(7);
    let mut date = monday;
    for index in 0..7 {
        cells.push(day_cell(household, date, &tz, zone_name, true));
        if index < 6 {
            let Ok(next) = date.tomorrow() else {
                return Vec::new();
            };
            date = next;
        }
    }
    cells
}

/// The tasks screen's rows, with due open tasks first for the seven-day Overview.
///
/// Only incomplete tasks are included. Due tasks sort ascending by due date, followed by
/// undated tasks; ties break by record id. The zone is accepted for symmetry with other
/// presentation helpers and does not affect ISO due-date ordering.
pub fn overview_tasks(household: &Household, _zone: &str) -> Vec<TaskRow> {
    let mut rows: Vec<TaskRow> = task_rows(household)
        .into_iter()
        .filter(|row| !row.done)
        .collect();
    rows.sort_by(|a, b| {
        let a_undated = a.due.as_str().is_empty();
        let b_undated = b.due.as_str().is_empty();
        a_undated
            .cmp(&b_undated)
            .then_with(|| a.due.as_str().cmp(b.due.as_str()))
            .then_with(|| a.id.cmp(&b.id))
    });
    rows
}

/// One local day in the seven-day Overview horizon.
pub struct OverviewDayData {
    pub date: String,
    pub label: String,
    pub is_today: bool,
    pub events: Vec<EventRow>,
}

fn month_name(month: i8) -> &'static str {
    const NAMES: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    usize::try_from(month - 1)
        .ok()
        .and_then(|index| NAMES.get(index))
        .copied()
        .unwrap_or("")
}

fn weekday_name(weekday: Weekday) -> &'static str {
    match weekday {
        Weekday::Monday => "Monday",
        Weekday::Tuesday => "Tuesday",
        Weekday::Wednesday => "Wednesday",
        Weekday::Thursday => "Thursday",
        Weekday::Friday => "Friday",
        Weekday::Saturday => "Saturday",
        Weekday::Sunday => "Sunday",
    }
}

fn overview_day_label(date: Date, index: usize) -> String {
    let date_text = format!("{} {}", date.day(), month_name(date.month()));
    match index {
        0 => format!("Today · {date_text}"),
        1 => format!("Tomorrow · {date_text}"),
        _ => format!("{} · {date_text}", weekday_name(date.weekday())),
    }
}

/// Seven inclusive local civil dates beginning at `today`, with expanded event rows per day.
///
/// An invalid date yields no days; an unknown zone falls back to UTC.
pub fn overview_days(
    household: &Household,
    today: (i32, u8, u8),
    zone: &str,
) -> Vec<OverviewDayData> {
    let Some(mut date) = date_from_tuple(today) else {
        return Vec::new();
    };
    let (tz, zone_name) = resolve_zone(zone);
    let mut days = Vec::with_capacity(7);
    for index in 0..7 {
        let day = (
            i32::from(date.year()),
            u8::try_from(date.month()).unwrap_or(1),
            u8::try_from(date.day()).unwrap_or(1),
        );
        let events = events_for_day_in(household, day, &tz, zone_name);
        days.push(OverviewDayData {
            date: iso_date(date),
            label: overview_day_label(date, index),
            is_today: index == 0,
            events,
        });
        if index < 6 {
            match date.tomorrow() {
                Ok(next) => date = next,
                Err(_) => break,
            }
        }
    }
    days
}

/// An English ordinal day number such as `1st`, `11th`, or `21st`.
pub fn ordinal_day(day: u8) -> String {
    let suffix = match (day % 100, day % 10) {
        (11..=13, _) => "th",
        (_, 1) => "st",
        (_, 2) => "nd",
        (_, 3) => "rd",
        _ => "th",
    };
    format!("{day}{suffix}")
}

/// The draft of the live task with `id`, or `None` if it never existed or was deleted.
pub fn find_live_task(household: &Household, id: RecordId) -> Option<nest_core::model::TaskDraft> {
    household.live_task(id)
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
                id: 0,
                title: draft.title.into(),
                done,
                due: draft.due.unwrap_or_default().into(),
                assignee: assignee.into(),
            };
            (done, id, row)
        })
        .collect();
    rows.sort_by_key(|(done, id, _)| (*done, *id));
    rows.into_iter()
        .enumerate()
        .map(|(index, (_, _, mut row))| {
            row.id = i32::try_from(index + 1).unwrap_or(i32::MAX);
            row
        })
        .collect()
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
        assert_eq!(rows[0].id, 1);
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
    fn month_cells_lists_every_day_with_event_flags() {
        let mut household = Household::default();
        let mut clock = Clock::new(DeviceId(1), None);
        let start = ms(LISBON, 2027, 5, 10, 9, 0);
        household
            .upsert_event(
                &mut clock,
                NOW,
                RecordId(1),
                event("Dentist", start, start + 60 * 60 * 1000, LISBON),
            )
            .unwrap();

        let cells = month_cells(&household, 2027, 5, LISBON);
        assert_eq!(cells.len(), 31);
        assert_eq!(cells[0].date.as_str(), "2027-05-01");
        assert_eq!(cells[0].day, 1);
        assert_eq!(cells[30].date.as_str(), "2027-05-31");
        assert_eq!(cells[30].day, 31);
        let flagged: Vec<_> = cells
            .iter()
            .filter(|c| c.has_events)
            .map(|c| c.date.to_string())
            .collect();
        assert_eq!(flagged, vec!["2027-05-10"]);
    }

    #[test]
    fn month_cells_flags_recurring_occurrences() {
        let mut household = Household::default();
        let mut clock = Clock::new(DeviceId(1), None);
        let start = ms(LISBON, 2027, 5, 3, 9, 0);
        let mut weekly = event("Standup", start, start + 30 * 60 * 1000, LISBON);
        weekly.recurrence = Some(Recurrence {
            freq: Frequency::Weekly,
            until_ms: None,
        });
        household
            .upsert_event(&mut clock, NOW, RecordId(1), weekly)
            .unwrap();

        let cells = month_cells(&household, 2027, 5, LISBON);
        let flagged: Vec<_> = cells
            .iter()
            .filter(|c| c.has_events)
            .map(|c| c.date.to_string())
            .collect();
        assert_eq!(
            flagged,
            vec![
                "2027-05-03",
                "2027-05-10",
                "2027-05-17",
                "2027-05-24",
                "2027-05-31"
            ]
        );
    }

    #[test]
    fn month_cells_handles_month_lengths_and_invalid_months() {
        let household = Household::default();
        assert_eq!(month_cells(&household, 2028, 2, "UTC").len(), 29);
        assert_eq!(month_cells(&household, 2027, 2, "UTC").len(), 28);
        assert_eq!(month_cells(&household, 2027, 4, "UTC").len(), 30);
        assert!(month_cells(&household, 2027, 0, "UTC").is_empty());
        assert!(month_cells(&household, 2027, 13, "UTC").is_empty());
    }

    #[test]
    fn month_grid_includes_adjacent_month_days() {
        let mut household = Household::default();
        let mut clock = Clock::new(DeviceId(1), None);
        let start = ms(LISBON, 2027, 6, 2, 9, 0);
        household
            .upsert_event(
                &mut clock,
                NOW,
                RecordId(1),
                event("Picnic", start, start + 60 * 60 * 1000, LISBON),
            )
            .unwrap();

        let cells = month_grid(&household, 2027, 5, LISBON);
        assert_eq!(cells.len(), 42);
        // May 2027 starts on a Saturday, so the grid opens on Monday 26 April.
        assert_eq!(cells[0].date.as_str(), "2027-04-26");
        assert!(!cells[0].in_month);
        assert_eq!(cells[4].date.as_str(), "2027-04-30");
        assert!(!cells[4].in_month);
        assert_eq!(cells[5].date.as_str(), "2027-05-01");
        assert!(cells[5].in_month);
        assert_eq!(cells[35].date.as_str(), "2027-05-31");
        assert!(cells[35].in_month);
        assert_eq!(cells[36].date.as_str(), "2027-06-01");
        assert!(!cells[36].in_month);
        assert_eq!(cells[41].date.as_str(), "2027-06-06");
        assert!(!cells[41].in_month);
        let flagged: Vec<_> = cells
            .iter()
            .filter(|c| c.has_events)
            .map(|c| c.date.to_string())
            .collect();
        assert_eq!(flagged, vec!["2027-06-02"]);
        assert!(month_grid(&household, 2027, 0, "UTC").is_empty());
        assert!(month_grid(&household, 2027, 13, "UTC").is_empty());
    }

    #[test]
    fn week_days_is_monday_to_sunday_around_the_selected_day() {
        let mut household = Household::default();
        let mut clock = Clock::new(DeviceId(1), None);
        let start = ms(LISBON, 2027, 5, 12, 9, 0);
        household
            .upsert_event(
                &mut clock,
                NOW,
                RecordId(1),
                event("Dentist", start, start + 60 * 60 * 1000, LISBON),
            )
            .unwrap();

        let cells = week_days(&household, (2027, 5, 13), LISBON);
        let dates: Vec<_> = cells.iter().map(|c| c.date.to_string()).collect();
        assert_eq!(
            dates,
            vec![
                "2027-05-10",
                "2027-05-11",
                "2027-05-12",
                "2027-05-13",
                "2027-05-14",
                "2027-05-15",
                "2027-05-16"
            ]
        );
        assert_eq!(cells[0].day, 10);
        let flagged: Vec<_> = cells
            .iter()
            .filter(|c| c.has_events)
            .map(|c| c.date.to_string())
            .collect();
        assert_eq!(flagged, vec!["2027-05-12"]);

        let crossing = week_days(&household, (2027, 5, 1), LISBON);
        let dates: Vec<_> = crossing.iter().map(|c| c.date.to_string()).collect();
        assert_eq!(
            dates,
            vec![
                "2027-04-26",
                "2027-04-27",
                "2027-04-28",
                "2027-04-29",
                "2027-04-30",
                "2027-05-01",
                "2027-05-02"
            ]
        );
        assert!(week_days(&household, (2027, 2, 30), LISBON).is_empty());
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

    #[test]
    fn overview_days_covers_seven_inclusive_local_dates() {
        let mut household = Household::default();
        let mut clock = Clock::new(DeviceId(1), None);
        for (id, title, day) in [
            (1, "Before", (2027, 5, 9)),
            (2, "First", (2027, 5, 10)),
            (3, "Last", (2027, 5, 16)),
            (4, "After", (2027, 5, 17)),
        ] {
            let (year, month, day_of_month) = day;
            let start = ms(LISBON, year, month, day_of_month, 9, 0);
            household
                .upsert_event(
                    &mut clock,
                    NOW,
                    RecordId(id),
                    event(title, start, start + 60 * 60 * 1000, LISBON),
                )
                .unwrap();
        }

        let days = overview_days(&household, (2027, 5, 10), LISBON);
        let dates: Vec<_> = days.iter().map(|day| day.date.as_str()).collect();
        assert_eq!(
            dates,
            vec![
                "2027-05-10",
                "2027-05-11",
                "2027-05-12",
                "2027-05-13",
                "2027-05-14",
                "2027-05-15",
                "2027-05-16"
            ]
        );
        assert_eq!(days[0].label, "Today · 10 May");
        assert_eq!(days[1].label, "Tomorrow · 11 May");
        assert_eq!(days[2].label, "Wednesday · 12 May");
        assert_eq!(days[0].events.len(), 1);
        assert_eq!(days[0].events[0].title.as_str(), "First");
        assert!(days[1].events.is_empty());
        assert_eq!(days[6].events.len(), 1);
        assert_eq!(days[6].events[0].title.as_str(), "Last");
    }

    #[test]
    fn overview_days_marks_only_first_day_as_today() {
        let household = Household::default();
        let days = overview_days(&household, (2027, 5, 10), "UTC");
        assert!(days[0].is_today);
        assert!(days[1..].iter().all(|day| !day.is_today));
    }

    #[test]
    fn overview_days_uses_civil_dates_across_dst() {
        let mut household = Household::default();
        let mut clock = Clock::new(DeviceId(1), None);
        // Europe/Lisbon springs forward on 2027-03-28.
        let start = ms(LISBON, 2027, 3, 29, 9, 0);
        household
            .upsert_event(
                &mut clock,
                NOW,
                RecordId(1),
                event("After DST", start, start + 60 * 60 * 1000, LISBON),
            )
            .unwrap();

        let days = overview_days(&household, (2027, 3, 25), LISBON);
        let dates: Vec<_> = days.iter().map(|day| day.date.as_str()).collect();
        assert_eq!(
            dates,
            vec![
                "2027-03-25",
                "2027-03-26",
                "2027-03-27",
                "2027-03-28",
                "2027-03-29",
                "2027-03-30",
                "2027-03-31"
            ]
        );
        assert_eq!(days[4].events.len(), 1);
        assert_eq!(days[4].events[0].title.as_str(), "After DST");
    }

    #[test]
    fn overview_days_expands_recurring_events_on_each_local_date() {
        let mut household = Household::default();
        let mut clock = Clock::new(DeviceId(1), None);
        let start = ms(LISBON, 2027, 5, 10, 9, 0);
        let mut daily = event("Standup", start, start + 30 * 60 * 1000, LISBON);
        daily.recurrence = Some(Recurrence {
            freq: Frequency::Daily,
            until_ms: None,
        });
        household
            .upsert_event(&mut clock, NOW, RecordId(1), daily)
            .unwrap();

        let days = overview_days(&household, (2027, 5, 10), LISBON);
        assert_eq!(days.len(), 7);
        for day in &days {
            assert_eq!(day.events.len(), 1, "on {}", day.date);
            assert_eq!(day.events[0].title.as_str(), "Standup");
        }
    }

    #[test]
    fn overview_tasks_sorts_due_open_tasks_before_undated() {
        let mut household = Household::default();
        let mut clock = Clock::new(DeviceId(1), None);
        household
            .upsert_task(&mut clock, NOW, RecordId(1), task("Undated", false))
            .unwrap();
        let mut late = task("Late", false);
        late.due = Some("2027-05-12".into());
        household
            .upsert_task(&mut clock, NOW, RecordId(2), late)
            .unwrap();
        let mut early = task("Early", false);
        early.due = Some("2027-05-10".into());
        household
            .upsert_task(&mut clock, NOW, RecordId(3), early)
            .unwrap();

        let rows = overview_tasks(&household, LISBON);
        let titles: Vec<_> = rows.iter().map(|row| row.title.as_str()).collect();
        assert_eq!(titles, vec!["Early", "Late", "Undated"]);
        assert_eq!(rows[0].due.as_str(), "2027-05-10");
        assert_eq!(rows[1].due.as_str(), "2027-05-12");
        assert_eq!(rows[2].due.as_str(), "");
    }

    #[test]
    fn overview_tasks_omits_completed_tasks() {
        let mut household = Household::default();
        let mut clock = Clock::new(DeviceId(1), None);
        household
            .upsert_task(&mut clock, NOW, RecordId(1), task("Open", false))
            .unwrap();
        household
            .upsert_task(&mut clock, NOW, RecordId(2), task("Done", true))
            .unwrap();

        let rows = overview_tasks(&household, LISBON);
        let titles: Vec<_> = rows.iter().map(|row| row.title.as_str()).collect();
        assert_eq!(titles, vec!["Open"]);
        assert!(rows.iter().all(|row| !row.done));
    }

    #[test]
    fn ordinal_day_uses_english_suffixes() {
        for (day, expected) in [
            (1, "1st"),
            (2, "2nd"),
            (3, "3rd"),
            (4, "4th"),
            (11, "11th"),
            (12, "12th"),
            (13, "13th"),
            (21, "21st"),
            (22, "22nd"),
            (23, "23rd"),
            (31, "31st"),
        ] {
            assert_eq!(ordinal_day(day), expected, "day {day}");
        }
    }

    #[test]
    fn find_live_task_returns_only_live_matching_tasks() {
        let mut household = Household::default();
        let mut clock = Clock::new(DeviceId(1), None);
        let mut assigned = task("live", false);
        assigned.notes = "keep me".into();
        household
            .upsert_task(&mut clock, NOW, RecordId(1), assigned)
            .unwrap();
        household
            .upsert_task(&mut clock, NOW, RecordId(2), task("deleted", false))
            .unwrap();
        household.delete_task(&mut clock, NOW + 1, RecordId(2));

        let found = find_live_task(&household, RecordId(1)).expect("live task");
        assert_eq!(found.title, "live");
        assert_eq!(found.notes, "keep me");
        assert!(find_live_task(&household, RecordId(2)).is_none());
        assert!(find_live_task(&household, RecordId(99)).is_none());
    }
}
