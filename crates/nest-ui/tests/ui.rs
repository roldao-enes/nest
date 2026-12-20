// SPDX-License-Identifier: GPL-3.0-or-later
//! Headless UI tests: run the real windows against Slint's testing backend (no display needed).
#![cfg(not(any(target_os = "android", target_os = "ios")))]
use nest_core::Store;
use nest_core::model::Person;
use slint::Model;

fn ms(zone: &str, year: i16, month: i8, day: i8, hour: i8, minute: i8) -> i64 {
    jiff::civil::Date::new(year, month, day)
        .unwrap()
        .at(hour, minute, 0, 0)
        .to_zoned(jiff::tz::TimeZone::get(zone).unwrap())
        .unwrap()
        .timestamp()
        .as_millisecond()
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
    assert_eq!(ui.get_last_sync_text().as_str(), "Never synced");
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
    let second_id = task_id("Second");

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
        .map(|(id, draft)| (id.0, draft))
        .collect();
    let first = u64::try_from(first_id).unwrap();
    let second = u64::try_from(second_id).unwrap();
    assert!(drafts[&first].done);
    assert!(!drafts[&second].done);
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
