// SPDX-License-Identifier: GPL-3.0-or-later
//! Headless UI tests: run the real windows against Slint's testing backend (no display needed).
#![cfg(not(any(target_os = "android", target_os = "ios")))]
use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use nest_core::clock::{Clock, DeviceId, MAX_SKEW_MS};
use nest_core::model::{EventDraft, Person, RecordId};
use nest_core::{Household, Settings, Store};
use slint::{ComponentHandle, Model};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

fn ms(zone: &str, year: i16, month: i8, day: i8, hour: i8, minute: i8) -> i64 {
    jiff::civil::Date::new(year, month, day)
        .unwrap()
        .at(hour, minute, 0, 0)
        .to_zoned(jiff::tz::TimeZone::get(zone).unwrap())
        .unwrap()
        .timestamp()
        .as_millisecond()
}

fn has_accessible_label(ui: &nest_ui::MainWindow, label: &str) -> bool {
    ElementHandle::find_by_accessible_label(ui, label)
        .next()
        .is_some()
}

fn accessible_label_count(ui: &nest_ui::MainWindow, label: &str) -> usize {
    ElementHandle::find_by_accessible_label(ui, label).count()
}

fn day_titles(ui: &nest_ui::MainWindow) -> Vec<String> {
    ui.get_day_events()
        .iter()
        .map(|row| row.title.to_string())
        .collect()
}

fn month_cell_has_events(ui: &nest_ui::MainWindow, date: &str) -> Option<bool> {
    ui.get_month_days()
        .iter()
        .find(|cell| cell.date.as_str() == date)
        .map(|cell| cell.has_events)
}

fn overview_event_titles(ui: &nest_ui::MainWindow) -> Vec<String> {
    let mut titles = Vec::new();
    for day in ui.get_overview_days().iter() {
        for event in day.events.iter() {
            titles.push(event.title.to_string());
        }
    }
    titles
}

fn overview_task_titles(ui: &nest_ui::MainWindow) -> Vec<String> {
    ui.get_overview_tasks()
        .iter()
        .map(|row| row.title.to_string())
        .collect()
}

#[test]
fn overview_screen_and_navigation() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    ui.window().set_size(slint::LogicalSize::new(420.0, 1400.0));
    ui.set_zone("UTC".into());
    ui.set_today("2027-05-09".into());
    ui.invoke_date_refresh("2027-05-10".into());

    assert_eq!(ui.get_current_tab(), 0);
    for label in [
        "Overview",
        "Overview content",
        "No upcoming events",
        "Open tasks",
        "No open tasks",
    ] {
        assert!(
            has_accessible_label(&ui, label),
            "missing accessible label {label:?}"
        );
    }

    ui.invoke_new_event();
    ui.set_editor_title("Dentist".into());
    ui.set_editor_start("2027-05-10 09:00".into());
    ui.set_editor_end("2027-05-10 10:00".into());
    ui.invoke_save_event();
    assert_eq!(ui.get_error_text().as_str(), "");
    assert_eq!(overview_event_titles(&ui), vec!["Dentist"]);
    let event_id = ui
        .get_overview_days()
        .iter()
        .flat_map(|day| day.events.iter().map(|event| event.id).collect::<Vec<_>>())
        .next()
        .expect("overview event id");
    assert!(has_accessible_label(
        &ui,
        &format!("Dentist, 09:00–10:00 (event {event_id})")
    ));

    ui.invoke_new_task();
    ui.set_task_editor_title("Buy milk".into());
    ui.invoke_save_task();
    assert_eq!(ui.get_error_text().as_str(), "");
    assert_eq!(overview_task_titles(&ui), vec!["Buy milk"]);
    let task_id = ui
        .get_overview_tasks()
        .iter()
        .find(|row| row.title.as_str() == "Buy milk")
        .expect("overview task")
        .id;
    assert!(has_accessible_label(
        &ui,
        &format!("Complete Buy milk (task {task_id})")
    ));
    assert!(has_accessible_label(
        &ui,
        &format!("Edit Buy milk (task {task_id})")
    ));

    let event_row = ElementHandle::find_by_accessible_label(
        &ui,
        &format!("Dentist, 09:00–10:00 (event {event_id})"),
    )
    .next()
    .expect("overview event row");
    event_row.invoke_accessible_default_action();
    assert!(ui.get_editor_open());
    assert_eq!(ui.get_editor_title().as_str(), "Dentist");
    ui.set_editor_title("Doctor".into());
    ui.invoke_save_event();
    assert_eq!(ui.get_error_text().as_str(), "");
    assert_eq!(overview_event_titles(&ui), vec!["Doctor"]);
    assert!(has_accessible_label(
        &ui,
        &format!("Doctor, 09:00–10:00 (event {event_id})")
    ));

    let edited_event_row = ElementHandle::find_by_accessible_label(
        &ui,
        &format!("Doctor, 09:00–10:00 (event {event_id})"),
    )
    .next()
    .expect("edited overview event row");
    edited_event_row.invoke_accessible_default_action();
    ui.invoke_delete_event(event_id);
    assert_eq!(ui.get_error_text().as_str(), "");
    assert!(overview_event_titles(&ui).is_empty());
    assert!(has_accessible_label(&ui, "No upcoming events"));

    let edit_task =
        ElementHandle::find_by_accessible_label(&ui, &format!("Edit Buy milk (task {task_id})"))
            .next()
            .expect("overview edit task");
    edit_task.invoke_accessible_default_action();
    assert!(ui.get_task_editor_open());
    assert_eq!(ui.get_task_editor_title().as_str(), "Buy milk");
    ui.set_task_editor_title("Buy oat milk".into());
    ui.invoke_save_task();
    assert_eq!(ui.get_error_text().as_str(), "");
    assert_eq!(overview_task_titles(&ui), vec!["Buy oat milk"]);
    assert!(has_accessible_label(
        &ui,
        &format!("Complete Buy oat milk (task {task_id})")
    ));

    let checkbox = ElementHandle::find_by_accessible_label(
        &ui,
        &format!("Complete Buy oat milk (task {task_id})"),
    )
    .next()
    .expect("overview task checkbox");
    checkbox.invoke_accessible_default_action();
    assert_eq!(ui.get_error_text().as_str(), "");
    assert!(overview_task_titles(&ui).is_empty());
    assert!(has_accessible_label(&ui, "No open tasks"));
    assert!(
        ui.get_task_rows()
            .iter()
            .any(|row| row.id == task_id && row.done)
    );

    let calendar_tab = ElementHandle::find_by_accessible_label(&ui, "Calendar")
        .next()
        .expect("calendar tab");
    calendar_tab.invoke_accessible_default_action();
    assert_eq!(ui.get_current_tab(), 1);
    for label in ["Previous month", "Next month", "Add event"] {
        assert!(has_accessible_label(&ui, label), "missing {label:?}");
    }

    let tasks_tab = ElementHandle::find_by_accessible_label(&ui, "Tasks")
        .next()
        .expect("tasks tab");
    tasks_tab.invoke_accessible_default_action();
    assert_eq!(ui.get_current_tab(), 2);
    assert!(has_accessible_label(&ui, "Add task"));

    let settings_tab = ElementHandle::find_by_accessible_label(&ui, "Settings")
        .next()
        .expect("settings tab");
    settings_tab.invoke_accessible_default_action();
    assert_eq!(ui.get_current_tab(), 3);
    for label in [
        "This device belongs to person B",
        "Connect to home hub",
        "Save",
    ] {
        assert!(has_accessible_label(&ui, label), "missing {label:?}");
    }

    let overview_tab = ElementHandle::find_by_accessible_label(&ui, "Overview")
        .next()
        .expect("overview tab");
    overview_tab.invoke_accessible_default_action();
    assert_eq!(ui.get_current_tab(), 0);
    assert!(has_accessible_label(&ui, "Overview content"));
}

#[test]
fn event_editor_reminder_defaults_to_disabled_and_all_day_clears_it() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();

    ui.invoke_new_event();
    assert_eq!(ui.get_editor_reminder(), 0);
    ui.set_editor_title("Reminder test".into());
    ui.set_editor_start("2027-05-10 09:00".into());
    ui.set_editor_end("2027-05-10 10:00".into());
    ui.set_editor_reminder(2);
    ui.set_editor_all_day(true);
    ui.invoke_save_event();

    assert_eq!(ui.get_error_text().as_str(), "");
    let settings = Store::open(dir.path()).unwrap().load_settings().unwrap();
    assert!(settings.reminders.is_empty());
}

#[test]
fn overview_keeps_first_items_in_mobile_viewport() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    ui.window().set_size(slint::LogicalSize::new(420.0, 640.0));
    ui.set_zone("UTC".into());
    ui.set_today("2027-05-09".into());
    ui.invoke_date_refresh("2027-05-10".into());

    for (title, start, end) in [
        ("Dentist", "2027-05-10 09:00", "2027-05-10 10:00"),
        ("Dinner", "2027-05-10 18:00", "2027-05-10 19:00"),
        ("Partner event", "2027-05-11 10:00", "2027-05-11 11:00"),
    ] {
        ui.invoke_new_event();
        ui.set_editor_title(title.into());
        ui.set_editor_start(start.into());
        ui.set_editor_end(end.into());
        ui.invoke_save_event();
    }
    for (title, due) in [("Buy groceries", "2027-05-11"), ("Take out bins", "")] {
        ui.invoke_new_task();
        ui.set_task_editor_title(title.into());
        ui.set_task_editor_due(due.into());
        ui.invoke_save_task();
    }

    let event_id = ui
        .get_overview_days()
        .iter()
        .flat_map(|day| day.events.iter().map(|event| event.id).collect::<Vec<_>>())
        .next()
        .expect("overview event id");
    assert!(has_accessible_label(
        &ui,
        &format!("Dentist, 09:00–10:00 (event {event_id})")
    ));
    assert!(has_accessible_label(&ui, "Open tasks"));
    let task_id = ui
        .get_overview_tasks()
        .iter()
        .next()
        .expect("first open task")
        .id;
    assert!(has_accessible_label(
        &ui,
        &format!("Complete Buy groceries (task {task_id})")
    ));
}

#[test]
fn overview_rolls_over_at_midnight() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    ui.set_zone("UTC".into());
    ui.set_today("2027-05-09".into());
    ui.invoke_date_refresh("2027-05-10".into());
    assert_eq!(ui.get_today().as_str(), "2027-05-10");
    assert_eq!(ui.get_selected_day().as_str(), "2027-05-10");
    assert_eq!(ui.get_selected_day_label().as_str(), "10th");
    let dates: Vec<String> = ui
        .get_overview_days()
        .iter()
        .map(|day| day.date.to_string())
        .collect();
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

    ui.invoke_new_event();
    ui.set_editor_title("Tomorrow event".into());
    ui.set_editor_start("2027-05-11 09:00".into());
    ui.set_editor_end("2027-05-11 10:00".into());
    ui.invoke_save_event();
    assert_eq!(ui.get_error_text().as_str(), "");

    ui.invoke_date_refresh("2027-05-11".into());
    assert_eq!(ui.get_today().as_str(), "2027-05-11");
    assert_eq!(ui.get_selected_day().as_str(), "2027-05-11");
    assert_eq!(ui.get_selected_day_label().as_str(), "11th");
    let dates: Vec<String> = ui
        .get_overview_days()
        .iter()
        .map(|day| day.date.to_string())
        .collect();
    assert_eq!(
        dates,
        vec![
            "2027-05-11",
            "2027-05-12",
            "2027-05-13",
            "2027-05-14",
            "2027-05-15",
            "2027-05-16",
            "2027-05-17"
        ]
    );
    let first_day = ui.get_overview_days().iter().next().expect("first day");
    assert_eq!(first_day.label.as_str(), "Today · 11 May");
    let first_event = first_day
        .events
        .iter()
        .next()
        .expect("tomorrow event is now today's event");
    assert_eq!(first_event.title.as_str(), "Tomorrow event");

    ui.invoke_date_refresh("2027-06-01".into());
    assert_eq!(ui.get_today().as_str(), "2027-06-01");
    assert_eq!(ui.get_selected_day().as_str(), "2027-06-01");
    assert_eq!(ui.get_view_month().as_str(), "2027-06");
    let dates: Vec<String> = ui
        .get_overview_days()
        .iter()
        .map(|day| day.date.to_string())
        .collect();
    assert_eq!(
        dates,
        vec![
            "2027-06-01",
            "2027-06-02",
            "2027-06-03",
            "2027-06-04",
            "2027-06-05",
            "2027-06-06",
            "2027-06-07"
        ]
    );
}

#[test]
fn main_window_exposes_accessible_shell_controls() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();

    for label in [
        "Refresh sync",
        "Calendar",
        "Tasks",
        "Settings",
        "Not paired yet",
    ] {
        assert!(
            has_accessible_label(&ui, label),
            "missing accessible label {label:?}"
        );
    }
}

#[test]
fn shell_tabs_fit_within_minimum_width() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    ui.window().set_size(slint::LogicalSize::new(360.0, 640.0));

    let mut spans = Vec::new();
    for label in ["Overview", "Calendar", "Tasks", "Settings"] {
        let tab = ElementHandle::find_by_accessible_label(&ui, label)
            .find(|el| el.accessible_role() == Some(AccessibleRole::Tab))
            .unwrap_or_else(|| panic!("missing {label} tab"));
        let pos = tab.absolute_position();
        let size = tab.size();
        assert!(
            pos.x >= 0.0 && pos.x + size.width <= 360.0,
            "{label} tab overflows the 360px window: x={} width={}",
            pos.x,
            size.width
        );
        spans.push((pos.x, pos.x + size.width));
    }
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    for pair in spans.windows(2) {
        assert!(
            pair[0].1 <= pair[1].0,
            "tabs overlap: {:?} and {:?}",
            pair[0],
            pair[1]
        );
    }
}

#[test]
fn shell_exposes_compact_actions_and_sync_timestamp() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();

    ui.set_last_sync_short("2 minutes ago".into());
    ui.set_sync_status("Synced".into());

    assert!(has_accessible_label(&ui, "Refresh sync"));
    assert!(has_accessible_label(&ui, "Synced · 2 minutes ago"));
}

#[test]
fn refresh_is_not_actionable_while_syncing() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();

    ui.set_sync_status("Syncing…".into());
    let refresh = ElementHandle::find_by_accessible_label(&ui, "Refresh sync")
        .next()
        .expect("refresh button");
    refresh.invoke_accessible_default_action();

    assert_eq!(ui.get_sync_status().as_str(), "Syncing…");
}

#[test]
fn calendar_uses_month_grid_and_selected_day_agenda() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    ui.window().set_size(slint::LogicalSize::new(420.0, 1400.0));
    let calendar_tab = ElementHandle::find_by_accessible_label(&ui, "Calendar")
        .next()
        .expect("calendar tab");
    calendar_tab.invoke_accessible_default_action();
    ui.set_zone("UTC".into());
    ui.invoke_select_day("2027-05-10".into());
    assert_eq!(accessible_label_count(&ui, "2027-05-10"), 1);

    for label in ["Previous month", "Next month", "Add event"] {
        assert!(
            has_accessible_label(&ui, label),
            "missing accessible label {label:?}"
        );
    }
    assert!(has_accessible_label(&ui, "Events on the 10th"));

    let next = ElementHandle::find_by_accessible_label(&ui, "Next month")
        .next()
        .expect("next month button");
    next.invoke_accessible_default_action();
    assert_eq!(ui.get_view_month().as_str(), "2027-06");

    let add = ElementHandle::find_by_accessible_label(&ui, "Add event")
        .next()
        .expect("add event button");
    add.invoke_accessible_default_action();
    assert!(ui.get_editor_open());
    ui.set_editor_title("Dentist".into());
    ui.set_editor_start("2027-05-10 09:00".into());
    ui.set_editor_end("2027-05-10 10:00".into());
    ui.invoke_save_event();
    let event_id = ui.get_day_events().iter().next().expect("event row").id;
    assert!(has_accessible_label(
        &ui,
        &format!("Dentist, 09:00–10:00 (event {event_id})")
    ));
}

#[test]
fn calendar_heading_uses_ordinal_day_number() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    ui.window().set_size(slint::LogicalSize::new(420.0, 1400.0));
    let calendar_tab = ElementHandle::find_by_accessible_label(&ui, "Calendar")
        .next()
        .expect("calendar tab");
    calendar_tab.invoke_accessible_default_action();
    ui.set_zone("UTC".into());
    ui.invoke_select_day("2027-05-18".into());

    assert_eq!(ui.get_selected_day().as_str(), "2027-05-18");
    assert_eq!(ui.get_selected_day_label().as_str(), "18th");
    assert!(has_accessible_label(&ui, "Events on the 18th"));
    assert!(!has_accessible_label(&ui, "Events on 2027-05-18"));
}

#[test]
fn editors_progressively_disclose_optional_fields() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    ui.window().set_size(slint::LogicalSize::new(420.0, 1400.0));

    ui.invoke_new_event();
    for label in [
        "Title",
        "Start",
        "End",
        "All day",
        "More details",
        "Save",
        "Cancel",
    ] {
        assert!(
            has_accessible_label(&ui, label),
            "missing event label {label:?}"
        );
    }
    for label in ["Location", "Notes", "Repeats"] {
        assert!(
            !has_accessible_label(&ui, label),
            "optional event field should be hidden: {label:?}"
        );
    }
    let more_event = ElementHandle::find_by_accessible_label(&ui, "More details")
        .next()
        .expect("event details disclosure");
    more_event.invoke_accessible_default_action();
    for label in ["Location", "Notes", "Repeats"] {
        assert!(
            has_accessible_label(&ui, label),
            "missing expanded event field {label:?}"
        );
    }

    ui.invoke_cancel_edit();
    let tasks_tab = ElementHandle::find_by_accessible_label(&ui, "Tasks")
        .next()
        .expect("tasks tab");
    tasks_tab.invoke_accessible_default_action();
    ui.invoke_new_task();
    for label in ["Title", "Done", "More details", "Save", "Cancel"] {
        assert!(
            has_accessible_label(&ui, label),
            "missing task label {label:?}"
        );
    }
    for label in ["Notes", "Due date", "Assignee"] {
        assert!(
            !has_accessible_label(&ui, label),
            "optional task field should be hidden: {label:?}"
        );
    }
    let more_task = ElementHandle::find_by_accessible_label(&ui, "More details")
        .next()
        .expect("task details disclosure");
    more_task.invoke_accessible_default_action();
    for label in ["Notes", "Due date", "Assignee"] {
        assert!(
            has_accessible_label(&ui, label),
            "missing expanded task field {label:?}"
        );
    }
}

#[test]
fn settings_and_task_actions_are_clear() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    ui.window().set_size(slint::LogicalSize::new(420.0, 1400.0));

    let tasks_tab = ElementHandle::find_by_accessible_label(&ui, "Tasks")
        .next()
        .expect("tasks tab");
    tasks_tab.invoke_accessible_default_action();
    assert!(has_accessible_label(&ui, "Add task"));
    ui.invoke_new_task();
    ui.set_task_editor_title("Buy milk".into());
    ui.invoke_save_task();
    let task_id = ui
        .get_task_rows()
        .iter()
        .find(|row| row.title.as_str() == "Buy milk")
        .expect("saved task")
        .id;
    assert!(has_accessible_label(
        &ui,
        &format!("Edit Buy milk (task {task_id})")
    ));
    assert!(!has_accessible_label(
        &ui,
        &format!("Delete Buy milk (task {task_id})")
    ));
    let row =
        ElementHandle::find_by_accessible_label(&ui, &format!("Edit Buy milk (task {task_id})"))
            .find(|el| el.accessible_role() == Some(AccessibleRole::Button))
            .expect("task row action");
    row.invoke_accessible_default_action();
    assert!(ui.get_task_editor_open());
    assert!(has_accessible_label(&ui, "Delete task"));
    ui.invoke_cancel_task_edit();

    let settings_tab = ElementHandle::find_by_accessible_label(&ui, "Settings")
        .next()
        .expect("settings tab");
    settings_tab.invoke_accessible_default_action();
    for label in [
        "Household",
        "Connect to home hub",
        "Sync status",
        "Save",
        "Hostname or IP and port, e.g. 192.168.1.10:7777",
        "64 hex characters",
        "Not synced",
    ] {
        assert!(has_accessible_label(&ui, label), "missing label {label:?}");
    }
}

#[test]
fn calendar_controls_and_errors_are_accessible() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    ui.window().set_size(slint::LogicalSize::new(420.0, 1400.0));
    let calendar_tab = ElementHandle::find_by_accessible_label(&ui, "Calendar")
        .next()
        .expect("calendar tab");
    calendar_tab.invoke_accessible_default_action();
    ui.set_zone("UTC".into());
    ui.invoke_select_day("2027-05-10".into());
    assert_eq!(ui.get_view_month().as_str(), "2027-05");

    for label in ["Previous month", "Next month", "Add event"] {
        assert!(
            has_accessible_label(&ui, label),
            "missing accessible label {label:?}"
        );
    }
    let next = ElementHandle::find_by_accessible_label(&ui, "Next month")
        .next()
        .expect("next month button");
    next.invoke_accessible_default_action();
    assert_eq!(ui.get_view_month().as_str(), "2027-06");

    ui.set_error_text("Invalid date; use YYYY-MM-DD".into());
    assert!(has_accessible_label(&ui, "Invalid date; use YYYY-MM-DD"));

    let add = ElementHandle::find_by_accessible_label(&ui, "Add event")
        .next()
        .expect("add event button");
    add.invoke_accessible_default_action();
    assert!(ui.get_editor_open());
}

#[test]
fn clicking_an_adjacent_month_day_switches_month() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    ui.window().set_size(slint::LogicalSize::new(420.0, 1400.0));
    let calendar_tab = ElementHandle::find_by_accessible_label(&ui, "Calendar")
        .next()
        .expect("calendar tab");
    calendar_tab.invoke_accessible_default_action();
    ui.set_zone("UTC".into());
    ui.invoke_select_day("2027-05-10".into());
    assert_eq!(ui.get_view_month().as_str(), "2027-05");

    let previous_day = ElementHandle::find_by_accessible_label(&ui, "2027-04-30")
        .next()
        .expect("previous month day");
    previous_day.invoke_accessible_default_action();
    assert_eq!(ui.get_view_month().as_str(), "2027-04");
    assert_eq!(ui.get_selected_day().as_str(), "2027-04-30");
    assert!(has_accessible_label(&ui, "Events on the 30th"));

    let next_day = ElementHandle::find_by_accessible_label(&ui, "2027-05-02")
        .next()
        .expect("next month day");
    next_day.invoke_accessible_default_action();
    assert_eq!(ui.get_view_month().as_str(), "2027-05");
    assert_eq!(ui.get_selected_day().as_str(), "2027-05-02");
}

#[test]
fn tasks_screen_exposes_accessible_row_actions() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();

    let tasks_tab = ElementHandle::find_by_accessible_label(&ui, "Tasks")
        .next()
        .expect("tasks tab");
    tasks_tab.invoke_accessible_default_action();
    assert!(has_accessible_label(&ui, "Add task"));

    ui.invoke_new_task();
    ui.set_task_editor_title("Buy milk".into());
    ui.invoke_save_task();
    assert_eq!(ui.get_error_text().as_str(), "");
    let id = ui
        .get_task_rows()
        .iter()
        .find(|row| row.title.as_str() == "Buy milk")
        .expect("saved task row")
        .id;
    assert!(has_accessible_label(
        &ui,
        &format!("Edit Buy milk (task {id})")
    ));
    assert!(!has_accessible_label(
        &ui,
        &format!("Delete Buy milk (task {id})")
    ));
    let row = ElementHandle::find_by_accessible_label(&ui, &format!("Edit Buy milk (task {id})"))
        .find(|el| el.accessible_role() == Some(AccessibleRole::Button))
        .expect("task row action");
    row.invoke_accessible_default_action();
    assert!(ui.get_task_editor_open());
    assert!(has_accessible_label(&ui, "Delete task"));
}

#[test]
fn settings_screen_exposes_accessible_controls() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    ui.window().set_size(slint::LogicalSize::new(420.0, 1400.0));

    let settings_tab = ElementHandle::find_by_accessible_label(&ui, "Settings")
        .next()
        .expect("settings tab");
    settings_tab.invoke_accessible_default_action();

    for label in [
        "Settings",
        "This device belongs to person B",
        "Save",
        "Not synced",
        "Hostname or IP and port, e.g. 192.168.1.10:7777",
        "64 hex characters",
    ] {
        assert!(
            has_accessible_label(&ui, label),
            "missing accessible label {label:?}"
        );
    }
}

#[test]
fn settings_persist_across_restarts() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();

    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    ui.set_me_is_b(true);
    ui.set_name_a("Ana".into());
    ui.set_name_b("Bo".into());
    ui.set_hub_addr("192.168.1.10:7777".into());
    ui.set_key_hex("deadbeef".into());
    ui.invoke_save_settings();
    assert_eq!(ui.get_error_text().as_str(), "");
    drop(ui);

    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    assert!(ui.get_me_is_b());
    assert_eq!(ui.get_name_a().as_str(), "Ana");
    assert_eq!(ui.get_name_b().as_str(), "Bo");
    assert_eq!(ui.get_hub_addr().as_str(), "192.168.1.10:7777");
    assert_eq!(ui.get_key_hex().as_str(), "deadbeef");
}

#[test]
fn last_sync_text_says_never_on_first_run() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();

    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    assert_eq!(ui.get_last_sync_text().as_str(), "Not synced");
}

#[test]
fn month_grid_starts_on_the_right_weekday() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    ui.set_zone("UTC".into());

    // 1 May 2027 is a Saturday: five blank cells precede day 1.
    ui.invoke_select_day("2027-05-10".into());
    assert_eq!(ui.get_view_month().as_str(), "2027-05");
    assert_eq!(ui.get_month_start_offset(), 5);

    // 1 February 2027 is a Monday: the grid starts with day 1.
    ui.invoke_select_day("2027-02-10".into());
    assert_eq!(ui.get_view_month().as_str(), "2027-02");
    assert_eq!(ui.get_month_start_offset(), 0);
}

#[test]
fn adding_an_event_shows_it_on_that_day() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    ui.set_zone("UTC".into());
    ui.invoke_select_day("2027-05-10".into());
    ui.invoke_new_event();
    ui.set_editor_title("Dentist".into());
    ui.set_editor_start("2027-05-10 09:00".into());
    ui.set_editor_end("2027-05-10 10:00".into());
    ui.set_editor_location("Clinic".into());
    ui.set_editor_notes("bring card".into());
    ui.invoke_save_event();

    assert_eq!(ui.get_error_text().as_str(), "");
    let rows: Vec<_> = ui.get_day_events().iter().collect();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title.as_str(), "Dentist");
    assert_eq!(rows[0].time.as_str(), "09:00–10:00");
    assert_eq!(rows[0].location.as_str(), "Clinic");
    assert_eq!(month_cell_has_events(&ui, "2027-05-10"), Some(true));

    let household = Store::open(dir.path()).unwrap().load_household().unwrap();
    let live = household.live_events();
    assert_eq!(live.len(), 1);
    let draft = &live[0].1;
    assert_eq!(draft.title, "Dentist");
    assert_eq!(draft.start_ms, ms("UTC", 2027, 5, 10, 9, 0));
    assert_eq!(draft.end_ms, ms("UTC", 2027, 5, 10, 10, 0));
    assert!(!draft.all_day);
    assert_eq!(draft.zone, "UTC");
    assert_eq!(draft.notes, "bring card");
    assert_eq!(draft.location, "Clinic");
    assert_eq!(draft.recurrence, None);
}

#[test]
fn editing_title_keeps_other_fields() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    ui.set_zone("UTC".into());
    ui.invoke_select_day("2027-05-10".into());
    ui.invoke_new_event();
    ui.set_editor_title("Dentist".into());
    ui.set_editor_start("2027-05-10 09:00".into());
    ui.set_editor_end("2027-05-10 10:00".into());
    ui.set_editor_location("Clinic".into());
    ui.set_editor_notes("bring card".into());
    ui.set_editor_recurrence(2);
    ui.set_editor_recurrence_until("2027-06-30".into());
    ui.invoke_save_event();
    assert_eq!(ui.get_error_text().as_str(), "");

    let id = ui
        .get_day_events()
        .iter()
        .next()
        .expect("saved event row")
        .id;
    let original = Store::open(dir.path())
        .unwrap()
        .load_household()
        .unwrap()
        .live_events()[0]
        .1
        .clone();

    ui.invoke_edit_event(id);
    assert_eq!(ui.get_editor_title().as_str(), "Dentist");
    assert_eq!(ui.get_editor_start().as_str(), "2027-05-10 09:00");
    assert_eq!(ui.get_editor_end().as_str(), "2027-05-10 10:00");
    assert_eq!(ui.get_editor_location().as_str(), "Clinic");
    assert_eq!(ui.get_editor_notes().as_str(), "bring card");
    assert_eq!(ui.get_editor_recurrence(), 2);
    assert_eq!(ui.get_editor_recurrence_until().as_str(), "2027-06-30");

    ui.set_editor_title("Doctor".into());
    ui.invoke_save_event();
    assert_eq!(ui.get_error_text().as_str(), "");

    let household = Store::open(dir.path()).unwrap().load_household().unwrap();
    let live = household.live_events();
    assert_eq!(live.len(), 1);
    let saved = &live[0].1;
    assert_eq!(saved.title, "Doctor");
    assert_eq!(saved.start_ms, original.start_ms);
    assert_eq!(saved.end_ms, original.end_ms);
    assert_eq!(saved.all_day, original.all_day);
    assert_eq!(saved.zone, original.zone);
    assert_eq!(saved.notes, original.notes);
    assert_eq!(saved.location, original.location);
    assert_eq!(saved.recurrence, original.recurrence);
    assert_eq!(
        saved.recurrence,
        Some(nest_core::recurrence::Recurrence {
            freq: nest_core::recurrence::Frequency::Weekly,
            until_ms: Some(ms("UTC", 2027, 7, 1, 0, 0) - 1),
        })
    );
    assert_eq!(day_titles(&ui), vec!["Doctor"]);
}

#[test]
fn saving_an_empty_title_shows_an_error_and_stores_nothing() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    ui.set_zone("UTC".into());
    ui.invoke_select_day("2027-05-10".into());
    ui.invoke_new_event();
    ui.set_editor_title("   ".into());
    ui.set_editor_start("2027-05-10 09:00".into());
    ui.set_editor_end("2027-05-10 10:00".into());
    ui.invoke_save_event();

    assert!(!ui.get_error_text().is_empty());
    assert_eq!(ui.get_day_events().iter().count(), 0);
    let household = Store::open(dir.path()).unwrap().load_household().unwrap();
    assert!(household.live_events().is_empty());
}

#[test]
fn weekly_event_appears_on_each_week_of_the_month() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    ui.set_zone("UTC".into());
    ui.invoke_select_day("2027-05-03".into());
    ui.invoke_new_event();
    ui.set_editor_title("Standup".into());
    ui.set_editor_start("2027-05-03 09:00".into());
    ui.set_editor_end("2027-05-03 09:30".into());
    ui.set_editor_recurrence(2);
    ui.set_editor_recurrence_until("".into());
    ui.invoke_save_event();
    assert_eq!(ui.get_error_text().as_str(), "");

    for date in [
        "2027-05-03",
        "2027-05-10",
        "2027-05-17",
        "2027-05-24",
        "2027-05-31",
    ] {
        ui.invoke_select_day(date.into());
        assert_eq!(ui.get_error_text().as_str(), "");
        assert_eq!(day_titles(&ui), vec!["Standup"], "on {date}");
        assert_eq!(month_cell_has_events(&ui, date), Some(true), "cell {date}");
    }
    ui.invoke_select_day("2027-05-04".into());
    assert_eq!(ui.get_day_events().iter().count(), 0);
    assert_eq!(month_cell_has_events(&ui, "2027-05-04"), Some(false));
}

#[test]
fn deleting_removes_it_from_the_day_list() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    ui.set_zone("UTC".into());
    ui.invoke_select_day("2027-05-10".into());
    ui.invoke_new_event();
    ui.set_editor_title("Dentist".into());
    ui.set_editor_start("2027-05-10 09:00".into());
    ui.set_editor_end("2027-05-10 10:00".into());
    ui.invoke_save_event();
    assert_eq!(ui.get_error_text().as_str(), "");
    let id = ui
        .get_day_events()
        .iter()
        .next()
        .expect("saved event row")
        .id;
    assert_eq!(ui.get_day_events().iter().count(), 1);

    ui.invoke_delete_event(id);
    assert_eq!(ui.get_error_text().as_str(), "");
    assert_eq!(ui.get_day_events().iter().count(), 0);
    assert_eq!(month_cell_has_events(&ui, "2027-05-10"), Some(false));
    let household = Store::open(dir.path()).unwrap().load_household().unwrap();
    assert!(household.live_events().is_empty());
}

#[test]
fn adding_a_task_lists_it() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();

    ui.invoke_new_task();
    ui.set_task_editor_title("Buy milk".into());
    ui.set_task_editor_due("2027-05-12".into());
    ui.set_task_editor_assignee(1);
    ui.set_task_editor_notes("2 litres".into());
    ui.invoke_save_task();

    assert_eq!(ui.get_error_text().as_str(), "");
    let rows: Vec<_> = ui.get_task_rows().iter().collect();
    let row = rows
        .iter()
        .find(|row| row.title.as_str() == "Buy milk")
        .expect("saved task row");
    assert_eq!(row.due.as_str(), "2027-05-12");
    assert!(!row.done);

    let household = Store::open(dir.path()).unwrap().load_household().unwrap();
    let live = household.live_tasks();
    assert_eq!(live.len(), 1);
    let draft = &live[0].1;
    assert_eq!(draft.title, "Buy milk");
    assert_eq!(draft.notes, "2 litres");
    assert!(!draft.done);
    assert_eq!(draft.due.as_deref(), Some("2027-05-12"));
    assert_eq!(draft.assignee, Some(Person::A));
}

#[test]
fn checking_a_task_marks_it_done_and_sorts_it_last() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();

    for title in ["First", "Second"] {
        ui.invoke_new_task();
        ui.set_task_editor_title(title.into());
        ui.invoke_save_task();
        assert_eq!(ui.get_error_text().as_str(), "");
    }
    let task_id = |title: &str| {
        ui.get_task_rows()
            .iter()
            .find(|row| row.title.as_str() == title)
            .map(|row| row.id)
            .expect("task row")
    };
    let first_id = task_id("First");
    let _second_id = task_id("Second");

    ui.invoke_toggle_task(first_id, true);
    assert_eq!(ui.get_error_text().as_str(), "");
    let rows: Vec<_> = ui.get_task_rows().iter().collect();
    let titles: Vec<_> = rows.iter().map(|row| row.title.to_string()).collect();
    assert_eq!(titles, vec!["Second".to_string(), "First".to_string()]);
    assert!(!rows[0].done);
    assert!(rows[1].done);

    let household = Store::open(dir.path()).unwrap().load_household().unwrap();
    let drafts: std::collections::HashMap<_, _> = household
        .live_tasks()
        .into_iter()
        .map(|(_, draft)| (draft.title.clone(), draft))
        .collect();
    assert!(drafts["First"].done);
    assert!(!drafts["Second"].done);
}

#[test]
fn assignee_name_comes_from_the_household_names() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();

    ui.set_name_a("Ana".into());
    ui.set_name_b("Bo".into());
    ui.invoke_save_settings();
    assert_eq!(ui.get_error_text().as_str(), "");

    ui.invoke_new_task();
    ui.set_task_editor_title("Take out bins".into());
    ui.set_task_editor_assignee(2);
    ui.invoke_save_task();
    assert_eq!(ui.get_error_text().as_str(), "");

    let rows: Vec<_> = ui.get_task_rows().iter().collect();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].assignee.as_str(), "Bo");
    let id = rows[0].id;

    let household = Store::open(dir.path()).unwrap().load_household().unwrap();
    let live = household.live_tasks();
    assert_eq!(live.len(), 1);
    assert_eq!(live[0].1.assignee, Some(Person::B));

    ui.invoke_edit_task(id);
    assert_eq!(ui.get_task_editor_assignee(), 2);
    assert_eq!(ui.get_task_editor_title().as_str(), "Take out bins");
}

const KEY: [u8; 32] = [0xaa; 32];

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}

fn paired_settings(addr: &str) -> Settings {
    Settings {
        device: DeviceId(1),
        me: Person::A,
        hub_addr: addr.into(),
        key_hex: "aa".repeat(32),
        last_sync_ms: None,
        last_stamp: None,
        reminders: std::collections::BTreeMap::new(),
    }
}

fn event(title: &str, start_ms: i64) -> EventDraft {
    EventDraft {
        title: title.into(),
        start_ms,
        end_ms: start_ms + 3_600_000,
        all_day: false,
        zone: "UTC".into(),
        notes: String::new(),
        location: String::new(),
        recurrence: None,
    }
}

fn seed_hub_household(dir: &Path, title: &str, start_ms: i64, stamp_ms: u64) {
    let store = Store::open(dir).unwrap();
    let mut clock = Clock::new(DeviceId(2), None);
    let mut household = Household::default();
    household
        .upsert_event(&mut clock, stamp_ms, RecordId(10), event(title, start_ms))
        .unwrap();
    store.save_household(&household).unwrap();
}

fn seed_client_settings(dir: &Path, addr: &str) {
    let store = Store::open(dir).unwrap();
    store.save_settings(&paired_settings(addr)).unwrap();
}

fn serve_hub_once(
    listener: TcpListener,
    data_dir: PathBuf,
    now: u64,
) -> thread::JoinHandle<Result<(), nest_sync::SyncError>> {
    thread::spawn(move || {
        let store = Store::open(&data_dir).unwrap();
        nest_hub::run_once(&listener, &KEY, &store, now, Duration::from_secs(5))
    })
}

fn wait_for_sync_status(ui: &nest_ui::MainWindow, expected: &str) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        ui.invoke_pump_sync();
        let status = ui.get_sync_status().to_string();
        if status == expected {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for sync status {expected:?}; last was {status:?}"
        );
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn sync_at_start_pulls_the_partners_events() {
    i_slint_backend_testing::init_no_event_loop();
    let client_dir = tempfile::tempdir().unwrap();
    let hub_dir = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let start = ms("UTC", 2027, 5, 10, 9, 0);
    seed_hub_household(hub_dir.path(), "Partner event", start, now_ms());
    seed_client_settings(client_dir.path(), &addr);

    let serve = serve_hub_once(listener, hub_dir.path().to_path_buf(), now_ms());
    let ui = nest_ui::build_window(client_dir.path().into()).unwrap();
    wait_for_sync_status(&ui, "Synced");

    ui.set_zone("UTC".into());
    ui.invoke_select_day("2027-05-10".into());
    assert_eq!(day_titles(&ui), vec!["Partner event".to_string()]);

    let household = Store::open(client_dir.path())
        .unwrap()
        .load_household()
        .unwrap();
    assert!(
        household
            .live_events()
            .iter()
            .any(|(_, draft)| draft.title == "Partner event")
    );
    serve.join().unwrap().unwrap();
}

#[test]
fn overview_refreshes_after_successful_sync() {
    i_slint_backend_testing::init_no_event_loop();
    let client_dir = tempfile::tempdir().unwrap();
    let hub_dir = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    seed_hub_household(
        hub_dir.path(),
        "Partner event",
        ms("UTC", 2027, 5, 10, 9, 0),
        now_ms(),
    );
    seed_client_settings(client_dir.path(), &addr);

    let (ready_tx, ready_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let hub_path = hub_dir.path().to_path_buf();
    let serve = thread::spawn(move || {
        let store = Store::open(&hub_path).unwrap();
        let mut handle = |theirs: Household| -> Result<Household, String> {
            ready_tx.send(()).unwrap();
            release_rx.recv().unwrap();
            let mut household = store.load_household().unwrap();
            household.merge(&theirs);
            store.save_household(&household).unwrap();
            Ok(household)
        };
        nest_sync::serve_one(&listener, &KEY, Duration::from_secs(5), &mut handle)
    });

    let ui = nest_ui::build_window(client_dir.path().into()).unwrap();
    ready_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("the sync must reach the hub handler");
    ui.set_zone("UTC".into());
    ui.set_today("2027-05-09".into());
    ui.invoke_date_refresh("2027-05-10".into());
    release_tx.send(()).unwrap();
    wait_for_sync_status(&ui, "Synced");

    let titles = overview_event_titles(&ui);
    assert!(
        titles.contains(&"Partner event".to_string()),
        "overview missing synced event: {titles:?}"
    );
    serve.join().unwrap().unwrap();
}

#[test]
fn unreachable_hub_shows_error_and_keeps_local_data() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    drop(listener);

    let store = Store::open(dir.path()).unwrap();
    let mut clock = Clock::new(DeviceId(1), None);
    let mut household = Household::default();
    household
        .upsert_event(
            &mut clock,
            now_ms(),
            RecordId(1),
            event("Local event", ms("UTC", 2027, 5, 11, 9, 0)),
        )
        .unwrap();
    store.save_household(&household).unwrap();
    store.save_settings(&paired_settings(&addr)).unwrap();
    let before = std::fs::read(store.path()).unwrap();
    drop(store);

    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    wait_for_sync_status(&ui, "Cannot reach home hub");
    assert!(ui.get_sync_retry_pending());
    assert_eq!(ui.get_last_sync_text().as_str(), "Not synced");

    let reopened = Store::open(dir.path()).unwrap();
    let household = reopened.load_household().unwrap();
    assert!(
        household
            .live_events()
            .iter()
            .any(|(_, draft)| draft.title == "Local event")
    );
    assert_eq!(reopened.load_settings().unwrap().last_sync_ms, None);
    assert_eq!(std::fs::read(reopened.path()).unwrap(), before);
}

#[test]
fn edit_made_during_sync_survives() {
    i_slint_backend_testing::init_no_event_loop();
    let client_dir = tempfile::tempdir().unwrap();
    let hub_dir = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    seed_hub_household(
        hub_dir.path(),
        "Partner event",
        ms("UTC", 2027, 5, 10, 9, 0),
        now_ms(),
    );
    seed_client_settings(client_dir.path(), &addr);

    let (seen_tx, seen_rx) = mpsc::channel();
    let hub_path = hub_dir.path().to_path_buf();
    let serve = thread::spawn(move || {
        let store = Store::open(&hub_path).unwrap();
        let mut handle = |theirs: Household| -> Result<Household, String> {
            let mut household = store.load_household().unwrap();
            household.merge(&theirs);
            store.save_household(&household).unwrap();
            seen_tx.send(()).unwrap();
            thread::sleep(Duration::from_millis(300));
            Ok(household)
        };
        nest_sync::serve_one(&listener, &KEY, Duration::from_secs(5), &mut handle)
    });

    let ui = nest_ui::build_window(client_dir.path().into()).unwrap();
    seen_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("the sync must reach the hub handler");

    ui.set_zone("UTC".into());
    ui.invoke_select_day("2027-05-11".into());
    ui.invoke_new_event();
    ui.set_editor_title("Local edit".into());
    ui.set_editor_start("2027-05-11 09:00".into());
    ui.set_editor_end("2027-05-11 10:00".into());
    ui.invoke_save_event();
    assert_eq!(ui.get_error_text().as_str(), "");

    wait_for_sync_status(&ui, "Synced");
    let household = Store::open(client_dir.path())
        .unwrap()
        .load_household()
        .unwrap();
    let titles: Vec<String> = household
        .live_events()
        .into_iter()
        .map(|(_, draft)| draft.title)
        .collect();
    assert!(
        titles.contains(&"Partner event".to_string()),
        "partner event missing: {titles:?}"
    );
    assert!(
        titles.contains(&"Local edit".to_string()),
        "local edit lost during sync: {titles:?}"
    );
    serve.join().unwrap().unwrap();
}

#[test]
fn skewed_hub_reply_is_rejected_and_nothing_is_merged() {
    i_slint_backend_testing::init_no_event_loop();
    let client_dir = tempfile::tempdir().unwrap();
    let hub_dir = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    seed_hub_household(
        hub_dir.path(),
        "Future event",
        ms("UTC", 2027, 5, 10, 9, 0),
        now_ms() + 2 * MAX_SKEW_MS,
    );
    seed_client_settings(client_dir.path(), &addr);

    let serve = serve_hub_once(listener, hub_dir.path().to_path_buf(), now_ms());
    let ui = nest_ui::build_window(client_dir.path().into()).unwrap();
    wait_for_sync_status(&ui, "Clock is far off");
    assert!(ui.get_sync_retry_pending());
    assert_eq!(ui.get_last_sync_text().as_str(), "Not synced");

    let store = Store::open(client_dir.path()).unwrap();
    assert!(store.load_household().unwrap().live_events().is_empty());
    assert_eq!(store.load_settings().unwrap().last_sync_ms, None);
    serve.join().unwrap().unwrap();
}

#[test]
fn last_synced_time_updates_only_on_success() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let reserved = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = reserved.local_addr().unwrap().to_string();
    drop(reserved);
    seed_client_settings(dir.path(), &addr);

    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    wait_for_sync_status(&ui, "Cannot reach home hub");
    assert_eq!(ui.get_last_sync_text().as_str(), "Not synced");
    assert_eq!(
        Store::open(dir.path())
            .unwrap()
            .load_settings()
            .unwrap()
            .last_sync_ms,
        None
    );

    let listener = TcpListener::bind(addr.as_str()).unwrap();
    let hub_dir = tempfile::tempdir().unwrap();
    let serve = serve_hub_once(listener, hub_dir.path().to_path_buf(), now_ms());
    ui.invoke_sync_now();
    wait_for_sync_status(&ui, "Synced");
    assert!(ui.get_last_sync_text().starts_with("Last synced: "));
    assert!(
        Store::open(dir.path())
            .unwrap()
            .load_settings()
            .unwrap()
            .last_sync_ms
            .is_some()
    );
    serve.join().unwrap().unwrap();
}

#[test]
fn repeated_rows_have_unique_accessible_actions_and_task_checkbox_works() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    ui.window().set_size(slint::LogicalSize::new(420.0, 1400.0));

    let tasks_tab = ElementHandle::find_by_accessible_label(&ui, "Tasks")
        .next()
        .expect("tasks tab");
    tasks_tab.invoke_accessible_default_action();

    for _ in 0..2 {
        ui.invoke_new_task();
        ui.set_task_editor_title("Buy milk".into());
        ui.invoke_save_task();
        assert_eq!(ui.get_error_text().as_str(), "");
    }
    let task_ids: Vec<_> = ui.get_task_rows().iter().map(|row| row.id).collect();
    assert_eq!(task_ids.len(), 2);
    for id in &task_ids {
        let label = format!("Complete Buy milk (task {id})");
        let checkbox = ElementHandle::find_by_accessible_label(&ui, &label)
            .next()
            .unwrap_or_else(|| panic!("missing accessible label {label:?}"));
        checkbox.invoke_accessible_default_action();
        let row = ui
            .get_task_rows()
            .iter()
            .find(|row| row.id == *id)
            .expect("task row");
        assert!(row.done, "accessible action did not complete task {id}");
        assert!(has_accessible_label(
            &ui,
            &format!("Edit Buy milk (task {id})")
        ));
        assert!(!has_accessible_label(
            &ui,
            &format!("Delete Buy milk (task {id})")
        ));
    }
    let first = task_ids[0];
    let row =
        ElementHandle::find_by_accessible_label(&ui, &format!("Edit Buy milk (task {first})"))
            .find(|el| el.accessible_role() == Some(AccessibleRole::Button))
            .expect("task row action");
    row.invoke_accessible_default_action();
    assert!(ui.get_task_editor_open());
    assert!(has_accessible_label(&ui, "Delete task"));
    ui.invoke_cancel_task_edit();

    let calendar_tab = ElementHandle::find_by_accessible_label(&ui, "Calendar")
        .next()
        .expect("calendar tab");
    calendar_tab.invoke_accessible_default_action();
    ui.invoke_select_day("2027-05-10".into());
    for _ in 0..2 {
        ui.invoke_new_event();
        ui.set_editor_title("Dentist".into());
        ui.set_editor_start("2027-05-10 09:00".into());
        ui.set_editor_end("2027-05-10 10:00".into());
        ui.invoke_save_event();
        assert_eq!(ui.get_error_text().as_str(), "");
    }
    let event_ids: Vec<_> = ui.get_day_events().iter().map(|row| row.id).collect();
    assert_eq!(event_ids.len(), 2);
    for id in event_ids {
        assert!(has_accessible_label(
            &ui,
            &format!("Dentist, 09:00–10:00 (event {id})")
        ));
    }
}

#[test]
fn shell_controls_meet_touch_target() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    ui.window().set_size(slint::LogicalSize::new(360.0, 640.0));

    let refresh = ElementHandle::find_by_accessible_label(&ui, "Refresh sync")
        .next()
        .expect("refresh button");
    let size = refresh.size();
    assert!(
        size.width >= 48.0 && size.height >= 48.0,
        "refresh is {}x{}",
        size.width,
        size.height
    );

    for label in ["Overview", "Calendar", "Tasks", "Settings"] {
        let tab = ElementHandle::find_by_accessible_label(&ui, label)
            .find(|el| el.accessible_role() == Some(AccessibleRole::Tab))
            .unwrap_or_else(|| panic!("missing {label} tab"));
        assert!(tab.size().height >= 48.0, "{label} tab is too short");
    }
}

#[test]
fn calendar_controls_meet_touch_target() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    ui.window().set_size(slint::LogicalSize::new(360.0, 640.0));
    let calendar_tab = ElementHandle::find_by_accessible_label(&ui, "Calendar")
        .find(|el| el.accessible_role() == Some(AccessibleRole::Tab))
        .expect("calendar tab");
    calendar_tab.invoke_accessible_default_action();
    ui.set_zone("UTC".into());
    ui.invoke_select_day("2027-05-10".into());

    for label in ["Previous month", "Next month"] {
        let button = ElementHandle::find_by_accessible_label(&ui, label)
            .find(|el| el.accessible_role() == Some(AccessibleRole::Button))
            .unwrap_or_else(|| panic!("missing {label}"));
        let size = button.size();
        assert!(
            size.width >= 48.0 && size.height >= 48.0,
            "{label} is {}x{}",
            size.width,
            size.height
        );
    }

    let cell = ElementHandle::find_by_accessible_label(&ui, "2027-05-10")
        .find(|el| el.accessible_role() == Some(AccessibleRole::Button))
        .expect("day cell");
    let size = cell.size();
    assert!(
        size.width >= 48.0 && size.height >= 48.0,
        "day cell is {}x{}",
        size.width,
        size.height
    );
}

#[test]
fn cancelling_editors_and_switching_tabs_clear_stale_errors() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();

    ui.invoke_new_task();
    ui.set_error_text("Title is required".into());
    ui.invoke_cancel_task_edit();
    assert_eq!(ui.get_error_text().as_str(), "");

    ui.set_error_text("Invalid date".into());
    let calendar_tab = ElementHandle::find_by_accessible_label(&ui, "Calendar")
        .find(|el| el.accessible_role() == Some(AccessibleRole::Tab))
        .expect("calendar tab");
    calendar_tab.invoke_accessible_default_action();
    assert_eq!(ui.get_error_text().as_str(), "");
}

#[test]
fn sync_status_copy_uses_short_timestamp() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    ui.set_last_sync_short("2 minutes ago".into());
    ui.set_sync_status("Synced".into());
    assert!(has_accessible_label(&ui, "Synced · 2 minutes ago"));
}

#[test]
fn editing_populated_records_expands_optional_details() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    ui.window().set_size(slint::LogicalSize::new(420.0, 1400.0));
    ui.set_zone("UTC".into());
    ui.invoke_select_day("2027-05-10".into());

    ui.invoke_new_event();
    ui.set_editor_title("Dentist".into());
    ui.set_editor_start("2027-05-10 09:00".into());
    ui.set_editor_end("2027-05-10 10:00".into());
    ui.set_editor_location("Clinic".into());
    ui.set_editor_notes("Bring card".into());
    ui.invoke_save_event();
    let event_id = ui.get_day_events().iter().next().expect("saved event").id;
    ui.invoke_edit_event(event_id);
    assert!(has_accessible_label(&ui, "Location"));
    assert!(has_accessible_label(&ui, "Notes"));
    ui.invoke_cancel_edit();

    ui.invoke_new_task();
    ui.set_task_editor_title("Buy milk".into());
    ui.set_task_editor_due("2027-05-12".into());
    ui.set_task_editor_assignee(1);
    ui.invoke_save_task();
    let task_id = ui.get_task_rows().iter().next().expect("saved task").id;
    ui.invoke_edit_task(task_id);
    assert!(has_accessible_label(&ui, "Due date"));
    assert!(has_accessible_label(&ui, "Assignee"));
}

#[test]
fn app_bar_shows_current_destination() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    assert!(has_accessible_label(&ui, "Current screen: Overview"));
    let calendar_tab = ElementHandle::find_by_accessible_label(&ui, "Calendar")
        .find(|el| el.accessible_role() == Some(AccessibleRole::Tab))
        .expect("calendar tab");
    calendar_tab.invoke_accessible_default_action();
    assert!(has_accessible_label(&ui, "Current screen: Calendar"));
}

#[test]
fn app_bar_aligns_with_content_column_at_wide_width() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    ui.window().set_size(slint::LogicalSize::new(800.0, 640.0));

    let content = ElementHandle::find_by_accessible_label(&ui, "Overview content")
        .next()
        .expect("overview content");
    let refresh = ElementHandle::find_by_accessible_label(&ui, "Refresh sync")
        .next()
        .expect("refresh button");
    let cpos = content.absolute_position();
    let csize = content.size();
    let rpos = refresh.absolute_position();
    let rsize = refresh.size();
    assert!(
        rpos.x >= cpos.x && rpos.x + rsize.width <= cpos.x + csize.width,
        "refresh {}..{} outside content {}..{}",
        rpos.x,
        rpos.x + rsize.width,
        cpos.x,
        cpos.x + csize.width
    );
}

#[test]
fn task_row_opens_editor_and_delete_lives_in_editor() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    ui.window().set_size(slint::LogicalSize::new(420.0, 1400.0));
    let tasks_tab = ElementHandle::find_by_accessible_label(&ui, "Tasks")
        .find(|el| el.accessible_role() == Some(AccessibleRole::Tab))
        .expect("tasks tab");
    tasks_tab.invoke_accessible_default_action();
    ui.invoke_new_task();
    ui.set_task_editor_title("Buy milk".into());
    ui.invoke_save_task();
    let id = ui.get_task_rows().iter().next().expect("task").id;

    let row = ElementHandle::find_by_accessible_label(&ui, &format!("Edit Buy milk (task {id})"))
        .find(|el| el.accessible_role() == Some(AccessibleRole::Button))
        .expect("task row action");
    assert!(
        row.size().width >= 200.0,
        "task row target is only {}",
        row.size().width
    );
    assert!(!has_accessible_label(
        &ui,
        &format!("Delete Buy milk (task {id})")
    ));
    row.invoke_accessible_default_action();
    assert!(ui.get_task_editor_open());
    assert!(has_accessible_label(&ui, "Delete task"));
}

#[test]
fn calendar_add_event_stays_visible_at_minimum_height() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    ui.window().set_size(slint::LogicalSize::new(360.0, 480.0));
    let calendar_tab = ElementHandle::find_by_accessible_label(&ui, "Calendar")
        .find(|el| el.accessible_role() == Some(AccessibleRole::Tab))
        .expect("calendar tab");
    calendar_tab.invoke_accessible_default_action();
    ui.set_zone("UTC".into());
    ui.invoke_select_day("2027-05-10".into());

    let add = ElementHandle::find_by_accessible_label(&ui, "Add event")
        .next()
        .expect("add event");
    let pos = add.absolute_position();
    let size = add.size();
    let tab_bar_top = 480.0 - 56.0;
    assert!(
        pos.y + size.height <= tab_bar_top,
        "Add event bottom {} overlaps tab bar at {}",
        pos.y + size.height,
        tab_bar_top
    );
}

#[test]
fn settings_collapses_configured_connection() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    ui.window().set_size(slint::LogicalSize::new(420.0, 1400.0));
    ui.set_hub_addr("192.168.1.10:7777".into());
    ui.set_key_hex("aa".repeat(32).into());
    ui.invoke_save_settings();

    let settings_tab = ElementHandle::find_by_accessible_label(&ui, "Settings")
        .find(|el| el.accessible_role() == Some(AccessibleRole::Tab))
        .expect("settings tab");
    settings_tab.invoke_accessible_default_action();
    assert!(has_accessible_label(&ui, "Home hub configured"));
    assert!(!has_accessible_label(&ui, "Hub address"));
    assert!(has_accessible_label(&ui, "Save"));

    let edit = ElementHandle::find_by_accessible_label(&ui, "Edit home hub connection")
        .find(|el| el.accessible_role() == Some(AccessibleRole::Button))
        .expect("edit connection");
    edit.invoke_accessible_default_action();
    assert!(has_accessible_label(&ui, "Hub address"));
    assert!(has_accessible_label(&ui, "Pairing key"));
}

#[test]
fn settings_identity_copy_uses_person_b_name() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    ui.set_name_b("Bo".into());
    let settings_tab = ElementHandle::find_by_accessible_label(&ui, "Settings")
        .find(|el| el.accessible_role() == Some(AccessibleRole::Tab))
        .expect("settings tab");
    settings_tab.invoke_accessible_default_action();
    assert!(has_accessible_label(&ui, "This device belongs to Bo"));
}

#[test]
fn settings_does_not_collapse_before_connection_is_saved() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    ui.window().set_size(slint::LogicalSize::new(420.0, 1400.0));
    let settings_tab = ElementHandle::find_by_accessible_label(&ui, "Settings")
        .find(|el| el.accessible_role() == Some(AccessibleRole::Tab))
        .expect("settings tab");
    settings_tab.invoke_accessible_default_action();

    ui.set_hub_addr("192.168.1.10:7777".into());
    ui.set_key_hex("aa".repeat(32).into());
    assert!(!has_accessible_label(&ui, "Home hub configured"));
    assert!(has_accessible_label(&ui, "Hub address"));
    assert!(has_accessible_label(&ui, "Pairing key"));

    ui.invoke_save_settings();
    assert!(has_accessible_label(&ui, "Home hub configured"));
}

#[test]
fn relative_sync_time_refreshes_on_minute_tick() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    let mut settings = paired_settings("");
    settings.last_sync_ms = Some(now_ms().saturating_sub(125_000));
    store.save_settings(&settings).unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();

    ui.set_last_sync_short("stale".into());
    ui.invoke_date_refresh("".into());
    assert_eq!(ui.get_last_sync_short().as_str(), "2 min ago");
}

fn rect_of(el: &ElementHandle) -> (f32, f32, f32, f32) {
    let pos = el.absolute_position();
    let size = el.size();
    (pos.x, pos.y, pos.x + size.width, pos.y + size.height)
}

fn assert_gap(actual: f32, expected: f32, what: &str) {
    assert!(
        (actual - expected).abs() <= 1.0,
        "{what}: gap is {actual}, expected {expected}"
    );
}

#[test]
fn white_space_overview_rhythm_and_gutters() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    ui.window().set_size(slint::LogicalSize::new(420.0, 1400.0));
    ui.set_zone("UTC".into());
    ui.set_today("2027-05-09".into());
    ui.invoke_date_refresh("2027-05-10".into());

    for (title, start, end) in [
        ("Dentist", "2027-05-10 09:00", "2027-05-10 10:00"),
        ("Dinner", "2027-05-10 18:00", "2027-05-10 19:00"),
        ("Partner event", "2027-05-11 10:00", "2027-05-11 11:00"),
    ] {
        ui.invoke_new_event();
        ui.set_editor_title(title.into());
        ui.set_editor_start(start.into());
        ui.set_editor_end(end.into());
        ui.invoke_save_event();
    }
    ui.invoke_new_task();
    ui.set_task_editor_title("Buy groceries".into());
    ui.invoke_save_task();

    let event_id = |title: &str| -> i32 {
        for day in ui.get_overview_days().iter() {
            for event in day.events.iter() {
                if event.title.as_str() == title {
                    return event.id;
                }
            }
        }
        panic!("overview event {title:?} not found");
    };
    let dentist = ElementHandle::find_by_accessible_label(
        &ui,
        &format!("Dentist, 09:00–10:00 (event {})", event_id("Dentist")),
    )
    .find(|el| el.accessible_role() == Some(AccessibleRole::Button))
    .expect("Dentist button");
    let dinner = ElementHandle::find_by_accessible_label(
        &ui,
        &format!("Dinner, 18:00–19:00 (event {})", event_id("Dinner")),
    )
    .find(|el| el.accessible_role() == Some(AccessibleRole::Button))
    .expect("Dinner button");
    let partner = ElementHandle::find_by_accessible_label(
        &ui,
        &format!(
            "Partner event, 10:00–11:00 (event {})",
            event_id("Partner event")
        ),
    )
    .find(|el| el.accessible_role() == Some(AccessibleRole::Button))
    .expect("Partner event button");
    let today_heading = ElementHandle::find_by_accessible_label(&ui, "Today · 10 May")
        .next()
        .expect("today heading");
    let tomorrow_heading = ElementHandle::find_by_accessible_label(&ui, "Tomorrow · 11 May")
        .next()
        .expect("tomorrow heading");
    let open_tasks = ElementHandle::find_by_accessible_label(&ui, "Open tasks")
        .next()
        .expect("open tasks heading");
    let task_id = ui
        .get_overview_tasks()
        .iter()
        .next()
        .expect("overview task")
        .id;
    let task = ElementHandle::find_by_accessible_label(
        &ui,
        &format!("Edit Buy groceries (task {task_id})"),
    )
    .find(|el| el.accessible_role() == Some(AccessibleRole::Button))
    .expect("task row button");

    let (dentist_x, dentist_y, dentist_right, dentist_bottom) = rect_of(&dentist);
    assert_gap(dentist_x, 16.0, "overview page gutter");
    assert_gap(
        dentist_right - dentist_x,
        420.0 - 32.0,
        "overview content width",
    );
    assert_gap(
        dentist_bottom - dentist_y,
        64.0,
        "overview event card height",
    );

    let (_, _, _, today_bottom) = rect_of(&today_heading);
    let (_, dinner_y, _, dinner_bottom) = rect_of(&dinner);
    let (_, tomorrow_y, _, tomorrow_bottom) = rect_of(&tomorrow_heading);
    let (_, partner_y, _, partner_bottom) = rect_of(&partner);
    let (_, tasks_y, _, tasks_bottom) = rect_of(&open_tasks);
    let (_, task_y, _, task_bottom) = rect_of(&task);

    assert_gap(dentist_y - today_bottom, 8.0, "heading to first card");
    assert_gap(dinner_y - dentist_bottom, 8.0, "same-day card gap");
    assert!(tomorrow_y >= today_bottom);
    assert_gap(tomorrow_y - dinner_bottom, 24.0, "gap between day groups");
    assert_gap(partner_y - tomorrow_bottom, 8.0, "tomorrow heading to card");
    assert_gap(tasks_y - partner_bottom, 24.0, "gap before open tasks");
    assert_gap(task_y - tasks_bottom, 8.0, "open tasks heading to row");
    assert_gap(task_bottom - task_y, 72.0, "task row height");
}

#[test]
fn white_space_tasks_gutters_and_section_gap() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    ui.window().set_size(slint::LogicalSize::new(420.0, 640.0));
    for title in ["Buy milk", "Take out bins"] {
        ui.invoke_new_task();
        ui.set_task_editor_title(title.into());
        ui.invoke_save_task();
    }
    let tasks_tab = ElementHandle::find_by_accessible_label(&ui, "Tasks")
        .find(|el| el.accessible_role() == Some(AccessibleRole::Tab))
        .expect("tasks tab");
    tasks_tab.invoke_accessible_default_action();

    let add = ElementHandle::find_by_accessible_label(&ui, "Add task")
        .find(|el| el.accessible_role() == Some(AccessibleRole::Button))
        .expect("add task");
    let rows: Vec<_> = ui
        .get_task_rows()
        .iter()
        .map(|row| {
            ElementHandle::find_by_accessible_label(
                &ui,
                &format!("Edit {} (task {})", row.title, row.id),
            )
            .find(|el| el.accessible_role() == Some(AccessibleRole::Button))
            .expect("task row")
        })
        .collect();

    let (add_x, add_y, add_right, add_bottom) = rect_of(&add);
    let (row_x, row_y, row_right, row_bottom) = rect_of(&rows[0]);
    let (_, second_y, _, _) = rect_of(&rows[1]);
    assert_gap(add_x, 16.0, "tasks page gutter");
    assert_gap(add_right - add_x, 420.0 - 32.0, "tasks content width");
    assert_gap(add_bottom - add_y, 48.0, "add task touch target");
    assert_gap(row_x, 16.0, "task row gutter");
    assert_gap(row_right - row_x, 420.0 - 32.0, "task row width");
    assert_gap(row_bottom - row_y, 72.0, "task row height");
    assert_gap(row_y - add_bottom, 24.0, "add button to list gap");
    assert_gap(second_y - row_bottom, 8.0, "task row gap");
}

#[test]
fn white_space_settings_actions_follow_all_groups() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    ui.window().set_size(slint::LogicalSize::new(420.0, 1400.0));
    let settings_tab = ElementHandle::find_by_accessible_label(&ui, "Settings")
        .find(|el| el.accessible_role() == Some(AccessibleRole::Tab))
        .expect("settings tab");
    settings_tab.invoke_accessible_default_action();
    ui.set_last_sync_text("Last synced just now".into());

    let heading = ElementHandle::find_by_accessible_label(&ui, "Sync status")
        .next()
        .expect("sync status heading");
    let sync_card = ElementHandle::find_by_accessible_label(&ui, "Last synced just now")
        .next()
        .expect("sync status card");
    let save = ElementHandle::find_by_accessible_label(&ui, "Save")
        .find(|el| el.accessible_role() == Some(AccessibleRole::Button))
        .expect("save button");
    let (_, _, _, heading_bottom) = rect_of(&heading);
    let (_, _, _, card_bottom) = rect_of(&sync_card);
    let (save_x, save_y, save_right, _) = rect_of(&save);
    assert!(
        save_y >= card_bottom,
        "Save ({save_y}) should follow Sync status ({card_bottom})"
    );
    assert_gap(save_x, 16.0, "settings page gutter");
    assert_gap(save_right - save_x, 420.0 - 32.0, "settings content width");
    assert_gap(save_y - card_bottom, 24.0, "sync group to actions gap");
    assert!(heading_bottom <= card_bottom);

    ui.set_error_text("Could not save".into());
    let error = ElementHandle::find_by_accessible_label(&ui, "Could not save")
        .next()
        .expect("error banner text");
    let (error_x, error_y, _, _) = rect_of(&error);
    assert!(
        error_y >= card_bottom + 24.0,
        "error text ({error_y}) should sit in the action area after Sync status ({card_bottom})"
    );
    assert_gap(error_x, 16.0 + 12.0, "settings error banner inset");
    let save = ElementHandle::find_by_accessible_label(&ui, "Save")
        .find(|el| el.accessible_role() == Some(AccessibleRole::Button))
        .expect("save button after error");
    assert!(rect_of(&save).1 > error_y);
}

#[test]
fn white_space_editor_action_gap_and_gutter() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    ui.window().set_size(slint::LogicalSize::new(420.0, 1400.0));

    ui.invoke_new_event();
    let details = ElementHandle::find_by_accessible_label(&ui, "More details")
        .find(|el| el.accessible_role() == Some(AccessibleRole::Button))
        .expect("event details button");
    let cancel = ElementHandle::find_by_accessible_label(&ui, "Cancel")
        .find(|el| el.accessible_role() == Some(AccessibleRole::Button))
        .expect("event cancel button");
    let save = ElementHandle::find_by_accessible_label(&ui, "Save")
        .find(|el| el.accessible_role() == Some(AccessibleRole::Button))
        .expect("event save button");
    let (_, _, _, details_bottom) = rect_of(&details);
    let (cancel_x, cancel_y, cancel_right, _) = rect_of(&cancel);
    let (save_x, _, save_right, _) = rect_of(&save);
    assert_gap(cancel_y - details_bottom, 24.0, "event action gap");
    assert_gap(cancel_x, 16.0, "event editor gutter");
    assert_gap(save_x - cancel_right, 8.0, "event action button gap");
    assert_gap(save_right, 420.0 - 16.0, "event editor right edge");
    ui.invoke_cancel_edit();

    ui.invoke_new_task();
    let details = ElementHandle::find_by_accessible_label(&ui, "More details")
        .find(|el| el.accessible_role() == Some(AccessibleRole::Button))
        .expect("task details button");
    let cancel = ElementHandle::find_by_accessible_label(&ui, "Cancel")
        .find(|el| el.accessible_role() == Some(AccessibleRole::Button))
        .expect("task cancel button");
    let (_, _, _, details_bottom) = rect_of(&details);
    let (cancel_x, cancel_y, _, _) = rect_of(&cancel);
    assert_gap(cancel_y - details_bottom, 24.0, "task action gap");
    assert_gap(cancel_x, 16.0, "task editor gutter");
}

#[test]
fn white_space_error_banner_padding_and_gutter() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    ui.window().set_size(slint::LogicalSize::new(360.0, 640.0));
    ui.set_error_text("Something went wrong".into());
    let error = ElementHandle::find_by_accessible_label(&ui, "Something went wrong")
        .next()
        .expect("error banner text");
    let (x, _, _, _) = rect_of(&error);
    assert_gap(x, 16.0 + 12.0, "error banner text inset");
}

#[test]
fn white_space_calendar_cards_and_agenda_visibility() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    ui.window().set_size(slint::LogicalSize::new(360.0, 480.0));
    ui.set_zone("UTC".into());
    ui.invoke_select_day("2027-05-10".into());
    ui.invoke_new_event();
    ui.set_editor_title("Dentist".into());
    ui.set_editor_start("2027-05-10 09:00".into());
    ui.set_editor_end("2027-05-10 10:00".into());
    ui.invoke_save_event();
    let event_id = ui.get_day_events().iter().next().expect("event").id;

    let calendar_tab = ElementHandle::find_by_accessible_label(&ui, "Calendar")
        .find(|el| el.accessible_role() == Some(AccessibleRole::Tab))
        .expect("calendar tab");
    calendar_tab.invoke_accessible_default_action();
    let _ = ElementHandle::find_by_accessible_label(&ui, "Add event")
        .next()
        .expect("add event")
        .size();
    let event = ElementHandle::find_by_accessible_label(
        &ui,
        &format!("Dentist, 09:00–10:00 (event {event_id})"),
    )
    .find(|el| el.accessible_role() == Some(AccessibleRole::Button))
    .expect("calendar event row");
    let (x, y, right, bottom) = rect_of(&event);
    assert_gap(bottom - y, 64.0, "calendar event card height");
    assert_gap(x, 12.0, "calendar compact gutter");
    assert_gap(right - x, 360.0 - 24.0, "calendar content width");
    assert!(
        y >= 56.0 && bottom <= 352.5,
        "selected-day event row {y}..{bottom} should be visible above the action bar"
    );
    let title = ElementHandle::find_by_accessible_label(&ui, "Dentist")
        .next()
        .expect("event title");
    let (title_x, _, _, _) = rect_of(&title);
    assert_gap(title_x, 12.0 + 12.0, "calendar event card padding");

    ui.invoke_select_day("2027-05-11".into());
    ui.invoke_select_day("2027-05-10".into());
    let event = ElementHandle::find_by_accessible_label(
        &ui,
        &format!("Dentist, 09:00–10:00 (event {event_id})"),
    )
    .find(|el| el.accessible_role() == Some(AccessibleRole::Button))
    .expect("calendar event row after reselect");
    let (_, y, _, bottom) = rect_of(&event);
    assert!(
        y >= 56.0 && bottom <= 352.5,
        "reselected event row {y}..{bottom} should be visible above the action bar"
    );
}
