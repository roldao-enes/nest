// SPDX-License-Identifier: GPL-3.0-or-later
//! The Slint UI and the entry points for each platform. Logic belongs in `nest-core`;
//! this crate only wires it to widgets.

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Span, Timestamp};
use nest_core::clock::Clock;
use nest_core::model::{EventDraft, Person, RecordId, TaskDraft};
use nest_core::recurrence::{Frequency, Recurrence};
use nest_core::{ReminderOffset, Store};
use std::cell::RefCell;
#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

static FOREGROUND_PENDING: AtomicBool = AtomicBool::new(false);

slint::include_modules!();

pub mod reminders;
pub mod sync_client;
pub mod viewmodel;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Store(#[from] nest_core::StoreError),
    #[error("UI error: {0}")]
    Ui(String),
}

/// Builds the window, bound to the data stored in `data_dir`. Separate from [`run`] so tests can
/// drive it with a headless backend.
#[cfg(not(target_arch = "wasm32"))]
pub fn build_window(data_dir: PathBuf) -> Result<MainWindow, Error> {
    build_window_with(Store::open(data_dir)?)
}

/// Everything the UI callbacks need to read and persist; kept alive by the callbacks.
struct AppState {
    store: Store,
    household: nest_core::Household,
    settings: nest_core::Settings,
    clock: Clock,
    event_handles: Vec<RecordId>,
    task_handles: Vec<RecordId>,
    editing_event_times: Option<(i64, i64)>,
    reminder_scheduler: Box<dyn reminders::ReminderScheduler>,
    reminder_status: reminders::ReminderStatus,
    foreground_timer: slint::Timer,
}

/// The worker thread's hand-off to the UI thread: whether a sync is running and its finished
/// result, waiting for the UI thread to pick it up.
#[derive(Default)]
struct SyncShared {
    in_flight: bool,
    pending: Option<(u64, Result<nest_core::Household, sync_client::SyncFailure>)>,
    generation: u64,
}

/// Builds the window on any [`Store`]: the one place UI and logic are wired together.
pub fn build_window_with(store: Store) -> Result<MainWindow, Error> {
    build_window_with_scheduler(store, Box::new(reminders::PlatformScheduler))
}

pub fn build_window_with_scheduler(
    store: Store,
    reminder_scheduler: Box<dyn reminders::ReminderScheduler>,
) -> Result<MainWindow, Error> {
    let household = store.load_household()?;
    let settings = store.load_settings()?;
    let clock = Clock::new(settings.device, settings.last_stamp);
    let ui = MainWindow::new().map_err(|e| Error::Ui(e.to_string()))?;
    let state = Rc::new(RefCell::new(AppState {
        store,
        household,
        settings,
        clock,
        event_handles: Vec::new(),
        task_handles: Vec::new(),
        editing_event_times: None,
        reminder_scheduler,
        reminder_status: reminders::ReminderStatus::Ready,
        foreground_timer: slint::Timer::default(),
    }));
    let sync_shared: Arc<Mutex<SyncShared>> = Arc::new(Mutex::new(SyncShared::default()));

    {
        let state_weak = Rc::downgrade(&state);
        let ui_weak = ui.as_weak();
        state.borrow_mut().foreground_timer.start(
            slint::TimerMode::Repeated,
            std::time::Duration::from_millis(250),
            move || {
                if !FOREGROUND_PENDING.swap(false, Ordering::AcqRel) {
                    return;
                }
                let (Some(state), Some(ui)) = (state_weak.upgrade(), ui_weak.upgrade()) else {
                    return;
                };
                let status = reconcile_state_reminders(&state);
                ui.set_error_text(reminder_status_text(status).into());
            },
        );
    }

    {
        let state = state.borrow();
        ui.set_me_is_b(matches!(state.settings.me, Person::B));
        ui.set_name_a(state.household.name(Person::A).into());
        ui.set_name_b(state.household.name(Person::B).into());
        ui.set_hub_addr(state.settings.hub_addr.as_str().into());
        ui.set_key_hex(state.settings.key_hex.as_str().into());
        ui.set_connection_configured(connection_configured(
            &state.settings.hub_addr,
            &state.settings.key_hex,
        ));
        ui.set_last_sync_text(last_sync_text(state.settings.last_sync_ms).into());
        ui.set_last_sync_short(last_sync_short(state.settings.last_sync_ms, now_ms()).into());
        ui.set_sync_status(sync_client::SyncFailure::NotPaired.to_string().into());
        ui.set_error_text("".into());
    }

    let zone = TimeZone::system().iana_name().unwrap_or("UTC").to_string();
    let (year, month, day) = today_in(&zone);
    let today = format!("{year:04}-{month:02}-{day:02}");
    ui.set_zone(zone.into());
    ui.set_today(today.clone().into());
    ui.set_selected_day(today.into());
    ui.set_view_month(format!("{year:04}-{month:02}").into());
    refresh_calendar(&ui, &state);
    refresh_tasks(&ui, &state);
    refresh_overview(&ui, &state);
    let reminder_status = reconcile_state_reminders(&state);
    ui.set_error_text(reminder_status_text(reminder_status).into());

    let weak = ui.as_weak();
    ui.on_save_settings({
        let weak = weak.clone();
        let state = state.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                match save_settings_from_ui(&ui, &state) {
                    Ok(()) => {
                        ui.set_error_text("".into());
                        let configured = {
                            let state = state.borrow();
                            connection_configured(&state.settings.hub_addr, &state.settings.key_hex)
                        };
                        ui.set_connection_configured(configured);
                        refresh_tasks(&ui, &state);
                        refresh_overview(&ui, &state);
                    }
                    Err(error) => ui.set_error_text(error.to_string().into()),
                }
            }
        }
    });

    ui.on_select_day({
        let weak = weak.clone();
        let state = state.clone();
        move |date| {
            let Some(ui) = weak.upgrade() else { return };
            match parse_iso_date(&date) {
                Some((year, month, day)) => {
                    ui.set_selected_day(format!("{year:04}-{month:02}-{day:02}").into());
                    ui.set_view_month(format!("{year:04}-{month:02}").into());
                    ui.set_error_text("".into());
                    refresh_calendar(&ui, &state);
                    ui.invoke_reveal_calendar_agenda();
                }
                None => ui.set_error_text("Invalid date; use YYYY-MM-DD".into()),
            }
        }
    });

    ui.on_shift_month({
        let weak = weak.clone();
        let state = state.clone();
        move |delta| {
            let Some(ui) = weak.upgrade() else { return };
            let view_month = ui.get_view_month().to_string();
            let Some((year, month)) = parse_view_month(&view_month) else {
                ui.set_error_text("Invalid month".into());
                return;
            };
            let (Ok(year), Ok(month)) = (i16::try_from(year), i8::try_from(month)) else {
                ui.set_error_text("Invalid month".into());
                return;
            };
            let Ok(first) = Date::new(year, month, 1) else {
                ui.set_error_text("Invalid month".into());
                return;
            };
            let Ok(span) = Span::new().try_months(i64::from(delta)) else {
                return;
            };
            let Ok(shifted) = first.checked_add(span) else {
                return;
            };
            ui.set_view_month(format!("{:04}-{:02}", shifted.year(), shifted.month()).into());
            ui.set_error_text("".into());
            refresh_calendar(&ui, &state);
        }
    });

    ui.on_new_event({
        let weak = weak.clone();
        let state = state.clone();
        move || {
            let Some(ui) = weak.upgrade() else { return };
            let zone = ui.get_zone().to_string();
            let selected_day = ui.get_selected_day().to_string();
            let date = match parse_iso_date(&selected_day) {
                Some((year, month, day)) => format!("{year:04}-{month:02}-{day:02}"),
                None => {
                    let (year, month, day) = today_in(&zone);
                    format!("{year:04}-{month:02}-{day:02}")
                }
            };
            ui.set_editor_id(0);
            state.borrow_mut().editing_event_times = None;
            ui.set_editor_title("".into());
            ui.set_editor_start(format!("{date} 09:00").into());
            ui.set_editor_end(format!("{date} 10:00").into());
            ui.set_editor_all_day(false);
            ui.set_editor_reminder(0);
            ui.set_editor_notes("".into());
            ui.set_editor_location("".into());
            ui.set_editor_recurrence(0);
            ui.set_editor_recurrence_until("".into());
            ui.set_editor_open(true);
            ui.set_error_text("".into());
        }
    });

    ui.on_edit_event({
        let weak = weak.clone();
        let state = state.clone();
        move |id| {
            let Some(ui) = weak.upgrade() else { return };
            let zone_name = ui.get_zone().to_string();
            let Ok(tz) = TimeZone::get(&zone_name) else {
                ui.set_error_text(format!("Unknown time zone: {zone_name}").into());
                return;
            };
            let record_id = {
                let state = state.borrow();
                handle_index(id).and_then(|index| state.event_handles.get(index).copied())
            };
            let Some(record_id) = record_id else {
                ui.set_error_text("Event not found".into());
                return;
            };
            let found = {
                let state = state.borrow();
                state
                    .household
                    .live_events()
                    .into_iter()
                    .find(|(rid, _)| *rid == record_id)
            };
            let Some((_, draft)) = found else {
                ui.set_error_text("Event not found".into());
                return;
            };
            let (Some(start), Some(end)) = (
                format_local_datetime(draft.start_ms, &tz),
                format_local_datetime(draft.end_ms, &tz),
            ) else {
                ui.set_error_text("Event time is out of range".into());
                return;
            };
            let recurrence = match draft.recurrence {
                None => 0,
                Some(rule) => match rule.freq {
                    Frequency::Daily => 1,
                    Frequency::Weekly => 2,
                    Frequency::Monthly => 3,
                    Frequency::Yearly => 4,
                },
            };
            let until = draft
                .recurrence
                .and_then(|rule| rule.until_ms)
                .and_then(|ms| format_local_date(ms, &tz))
                .unwrap_or_default();
            ui.set_editor_id(id);
            state.borrow_mut().editing_event_times = Some((draft.start_ms, draft.end_ms));
            ui.set_editor_title(draft.title.into());
            ui.set_editor_start(start.into());
            ui.set_editor_end(end.into());
            ui.set_editor_all_day(draft.all_day);
            ui.set_editor_reminder(
                state
                    .borrow()
                    .settings
                    .reminder(record_id)
                    .map(reminder_choice)
                    .unwrap_or(0),
            );
            ui.set_editor_notes(draft.notes.into());
            ui.set_editor_location(draft.location.into());
            ui.set_editor_recurrence(recurrence);
            ui.set_editor_recurrence_until(until.into());
            ui.set_editor_open(true);
            ui.set_error_text("".into());
        }
    });

    ui.on_save_event({
        let weak = weak.clone();
        let state = state.clone();
        move || {
            let Some(ui) = weak.upgrade() else { return };
            match save_event_from_ui(&ui, &state) {
                Ok(saved_id) => {
                    let status = state.borrow().reminder_status;
                    ui.set_error_text(reminder_status_text(status).into());
                    ui.set_editor_id(saved_id);
                    ui.set_editor_open(false);
                    state.borrow_mut().editing_event_times = None;
                    refresh_calendar(&ui, &state);
                    refresh_overview(&ui, &state);
                }
                Err(error) => ui.set_error_text(error.into()),
            }
        }
    });

    ui.on_delete_event({
        let weak = weak.clone();
        let state = state.clone();
        move |id| {
            let Some(ui) = weak.upgrade() else { return };
            let editor_id = ui.get_editor_id();
            let Some(record_id) =
                handle_index(id).and_then(|index| state.borrow().event_handles.get(index).copied())
            else {
                ui.set_error_text("Event not found".into());
                return;
            };
            let result = (|| -> Result<(), String> {
                let mut state = state.borrow_mut();
                let AppState {
                    store,
                    household,
                    clock,
                    settings,
                    reminder_scheduler,
                    reminder_status,
                    ..
                } = &mut *state;
                let mut next_household = household.clone();
                let mut next_clock = clock.clone();
                next_household.delete_event(&mut next_clock, now_ms(), record_id);
                store
                    .save_household(&next_household)
                    .map_err(|e| e.to_string())?;
                let mut next_settings = settings.clone();
                next_settings.remove_reminder(record_id);
                store
                    .save_settings(&next_settings)
                    .map_err(|e| e.to_string())?;
                *household = next_household;
                *clock = next_clock;
                *settings = next_settings;
                *reminder_status = match reminders::reconcile_reminders(
                    household,
                    settings,
                    now_ms(),
                    &mut **reminder_scheduler,
                ) {
                    Ok(status) => status,
                    Err(_) => reminders::ReminderStatus::Unsupported,
                };
                Ok(())
            })();
            match result {
                Ok(()) => {
                    let status = state.borrow().reminder_status;
                    ui.set_error_text(reminder_status_text(status).into());
                    if editor_id == id {
                        ui.set_editor_open(false);
                        ui.set_editor_id(0);
                    }
                    refresh_calendar(&ui, &state);
                    refresh_overview(&ui, &state);
                }
                Err(error) => ui.set_error_text(error.into()),
            }
        }
    });

    ui.on_cancel_edit({
        let weak = weak.clone();
        let state = state.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_editor_open(false);
                state.borrow_mut().editing_event_times = None;
                ui.set_error_text("".into());
            }
        }
    });

    ui.on_new_task({
        let weak = weak.clone();
        move || {
            let Some(ui) = weak.upgrade() else { return };
            ui.set_task_editor_id(0);
            ui.set_task_editor_title("".into());
            ui.set_task_editor_notes("".into());
            ui.set_task_editor_done(false);
            ui.set_task_editor_due("".into());
            ui.set_task_editor_assignee(0);
            ui.set_task_editor_open(true);
            ui.set_error_text("".into());
        }
    });

    ui.on_edit_task({
        let weak = weak.clone();
        let state = state.clone();
        move |id| {
            let Some(ui) = weak.upgrade() else { return };
            let Some(record_id) =
                handle_index(id).and_then(|index| state.borrow().task_handles.get(index).copied())
            else {
                ui.set_error_text("Task not found".into());
                return;
            };
            let found = {
                let state = state.borrow();
                viewmodel::find_live_task(&state.household, record_id)
            };
            let Some(draft) = found else {
                ui.set_error_text("Task not found".into());
                return;
            };
            let assignee = match draft.assignee {
                None => 0,
                Some(Person::A) => 1,
                Some(Person::B) => 2,
            };
            ui.set_task_editor_id(id);
            ui.set_task_editor_title(draft.title.into());
            ui.set_task_editor_notes(draft.notes.into());
            ui.set_task_editor_done(draft.done);
            ui.set_task_editor_due(draft.due.unwrap_or_default().into());
            ui.set_task_editor_assignee(assignee);
            ui.set_task_editor_open(true);
            ui.set_error_text("".into());
        }
    });

    ui.on_save_task({
        let weak = weak.clone();
        let state = state.clone();
        move || {
            let Some(ui) = weak.upgrade() else { return };
            match save_task_from_ui(&ui, &state) {
                Ok(saved_id) => {
                    ui.set_error_text("".into());
                    ui.set_task_editor_id(saved_id);
                    ui.set_task_editor_open(false);
                    refresh_tasks(&ui, &state);
                    refresh_overview(&ui, &state);
                }
                Err(error) => ui.set_error_text(error.into()),
            }
        }
    });

    ui.on_delete_task({
        let weak = weak.clone();
        let state = state.clone();
        move |id| {
            let Some(ui) = weak.upgrade() else { return };
            let editor_id = ui.get_task_editor_id();
            let Some(record_id) =
                handle_index(id).and_then(|index| state.borrow().task_handles.get(index).copied())
            else {
                ui.set_error_text("Task not found".into());
                return;
            };
            let result = (|| -> Result<(), String> {
                let mut state = state.borrow_mut();
                let AppState {
                    store,
                    household,
                    clock,
                    ..
                } = &mut *state;
                let mut next_household = household.clone();
                let mut next_clock = clock.clone();
                next_household.delete_task(&mut next_clock, now_ms(), record_id);
                store
                    .save_household(&next_household)
                    .map_err(|e| e.to_string())?;
                *household = next_household;
                *clock = next_clock;
                Ok(())
            })();
            match result {
                Ok(()) => {
                    ui.set_error_text("".into());
                    if editor_id == id {
                        ui.set_task_editor_open(false);
                        ui.set_task_editor_id(0);
                    }
                    refresh_tasks(&ui, &state);
                    refresh_overview(&ui, &state);
                }
                Err(error) => ui.set_error_text(error.into()),
            }
        }
    });

    ui.on_toggle_task({
        let weak = weak.clone();
        let state = state.clone();
        move |id, done| {
            let Some(ui) = weak.upgrade() else { return };
            let Some(record_id) =
                handle_index(id).and_then(|index| state.borrow().task_handles.get(index).copied())
            else {
                ui.set_error_text("Task not found".into());
                return;
            };
            let found = {
                let state = state.borrow();
                viewmodel::find_live_task(&state.household, record_id)
            };
            let Some(mut draft) = found else {
                ui.set_error_text("Task not found".into());
                return;
            };
            draft.done = done;
            let result = (|| -> Result<(), String> {
                let mut state = state.borrow_mut();
                let AppState {
                    store,
                    household,
                    clock,
                    ..
                } = &mut *state;
                let mut next_household = household.clone();
                let mut next_clock = clock.clone();
                match next_household.upsert_task(&mut next_clock, now_ms(), record_id, draft) {
                    Ok(()) => {
                        store
                            .save_household(&next_household)
                            .map_err(|e| e.to_string())?;
                        *household = next_household;
                        *clock = next_clock;
                        Ok(())
                    }
                    Err(error) => Err(error.to_string()),
                }
            })();
            match result {
                Ok(()) => {
                    ui.set_error_text("".into());
                    refresh_tasks(&ui, &state);
                    refresh_overview(&ui, &state);
                }
                Err(error) => ui.set_error_text(error.into()),
            }
        }
    });

    ui.on_cancel_task_edit({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_task_editor_open(false);
                ui.set_error_text("".into());
            }
        }
    });

    ui.on_sync_now({
        let weak = weak.clone();
        let state = state.clone();
        let shared = sync_shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                start_sync(&ui, &state, &shared);
            }
        }
    });

    ui.on_pump_sync({
        let weak = weak.clone();
        let state = state.clone();
        let shared = sync_shared.clone();
        move || {
            let Some(ui) = weak.upgrade() else { return };
            let pending = {
                let mut shared = lock_sync(&shared);
                shared.pending.take()
            };
            if let Some((generation, result)) = pending {
                let current = {
                    let mut shared = lock_sync(&shared);
                    if shared.generation == generation {
                        shared.in_flight = false;
                        true
                    } else {
                        false
                    }
                };
                if !current {
                    return;
                }
                apply_sync_result(&ui, &state, result);
            }
        }
    });

    ui.on_date_refresh({
        let weak = weak.clone();
        let state = state.clone();
        move |supplied| {
            let Some(ui) = weak.upgrade() else { return };
            let last_sync = state.borrow().settings.last_sync_ms;
            ui.set_last_sync_short(last_sync_short(last_sync, now_ms()).into());
            let zone = ui.get_zone().to_string();
            let current = if supplied.as_str().trim().is_empty() {
                let (year, month, day) = today_in(&zone);
                format!("{year:04}-{month:02}-{day:02}")
            } else {
                match parse_iso_date(supplied.as_str()) {
                    Some((year, month, day)) => format!("{year:04}-{month:02}-{day:02}"),
                    None => {
                        ui.set_error_text("Invalid date; use YYYY-MM-DD".into());
                        return;
                    }
                }
            };
            if ui.get_today().as_str() == current {
                return;
            }
            ui.set_today(current.clone().into());
            ui.set_selected_day(current.clone().into());
            if let Some((year, month, _)) = parse_iso_date(&current) {
                ui.set_view_month(format!("{year:04}-{month:02}").into());
            }
            ui.set_error_text("".into());
            refresh_calendar(&ui, &state);
            ui.invoke_reveal_calendar_agenda();
            refresh_overview(&ui, &state);
        }
    });

    let paired = {
        let state = state.borrow();
        connection_configured(&state.settings.hub_addr, &state.settings.key_hex)
    };
    if paired {
        start_sync(&ui, &state, &sync_shared);
    }

    Ok(ui)
}

fn reconcile_state_reminders(state: &Rc<RefCell<AppState>>) -> reminders::ReminderStatus {
    let mut state = state.borrow_mut();
    let AppState {
        store,
        household,
        settings,
        reminder_scheduler,
        reminder_status,
        ..
    } = &mut *state;
    let before = settings.reminders.clone();
    *reminder_status = match reminders::reconcile_reminders(
        household,
        settings,
        now_ms(),
        &mut **reminder_scheduler,
    ) {
        Ok(status) => status,
        Err(_) => reminders::ReminderStatus::Unsupported,
    };
    if settings.reminders != before {
        let _ = store.save_settings(settings);
    }
    *reminder_status
}

/// The status shown while the worker is talking to the hub.
const SYNCING: &str = "Syncing…";

/// Locks the cross-thread sync state without panicking if a previous holder panicked.
fn lock_sync(shared: &Mutex<SyncShared>) -> MutexGuard<'_, SyncShared> {
    shared
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Starts one background sync unless one is already running or the app is not paired.
fn start_sync(ui: &MainWindow, state: &Rc<RefCell<AppState>>, shared: &Arc<Mutex<SyncShared>>) {
    let (household, settings) = {
        let state = state.borrow();
        (state.household.clone(), state.settings.clone())
    };

    let (paired, generation) = {
        let mut shared = lock_sync(shared);
        if shared.in_flight {
            return;
        }
        let paired = !settings.hub_addr.trim().is_empty() && !settings.key_hex.trim().is_empty();
        if paired {
            shared.in_flight = true;
            shared.generation = shared.generation.wrapping_add(1);
        }
        (paired, shared.generation)
    };
    if !paired {
        ui.set_sync_status(sync_client::SyncFailure::NotPaired.to_string().into());
        ui.set_sync_retry_pending(false);
        return;
    }

    ui.set_sync_status(SYNCING.into());
    ui.set_sync_retry_pending(false);

    let ui_weak = ui.as_weak();
    let shared = Arc::clone(shared);
    std::thread::spawn(move || {
        let now = now_ms();
        let result = sync_client::fetch(&household, &settings, now, sync_client::SYNC_TIMEOUT);
        {
            let mut shared = lock_sync(&shared);
            shared.pending = Some((generation, result));
        }
        // In headless tests there is no event loop provider; the result stays pending until
        // the test pumps it explicitly.
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = ui_weak.upgrade() {
                ui.invoke_pump_sync();
            }
        });
    });
}

/// Applies one finished sync on the UI thread: merge and save on success, or show why not.
fn apply_sync_result(
    ui: &MainWindow,
    state: &Rc<RefCell<AppState>>,
    result: Result<nest_core::Household, sync_client::SyncFailure>,
) {
    let merged = match result {
        Ok(merged) => merged,
        Err(failure) => {
            ui.set_sync_status(failure.to_string().into());
            ui.set_sync_retry_pending(true);
            return;
        }
    };

    let now = now_ms();
    let outcome = {
        let mut state = state.borrow_mut();
        let AppState {
            store,
            household,
            settings,
            clock,
            ..
        } = &mut *state;
        merge_and_save(store, household, settings, clock, &merged, now)
    };

    match outcome {
        Ok(()) => {
            let reminder_status = reconcile_state_reminders(state);
            ui.set_error_text(reminder_status_text(reminder_status).into());
            refresh_calendar(ui, state);
            refresh_tasks(ui, state);
            refresh_overview(ui, state);
            ui.set_last_sync_text(last_sync_text(Some(now)).into());
            ui.set_last_sync_short(last_sync_short(Some(now), now).into());
            ui.set_sync_status("Synced".into());
            ui.set_sync_retry_pending(false);
        }
        Err(message) => {
            ui.set_sync_status(message.into());
            ui.set_sync_retry_pending(true);
        }
    }
}

/// Merges a hub reply into the local household and persists it. A clock problem is reported as
/// [`sync_client::SyncFailure::ClockOff`] and leaves both the household and the store untouched.
fn merge_and_save(
    store: &Store,
    household: &mut nest_core::Household,
    settings: &mut nest_core::Settings,
    clock: &mut Clock,
    merged: &nest_core::Household,
    now_ms: u64,
) -> Result<(), String> {
    merged
        .check_skew(now_ms)
        .map_err(|_| sync_client::SyncFailure::ClockOff.to_string())?;
    if let Some(max) = merged.max_stamp() {
        clock
            .observe(max, now_ms)
            .map_err(|_| sync_client::SyncFailure::ClockOff.to_string())?;
    }
    let mut next_household = household.clone();
    next_household.merge(merged);
    let mut next_settings = settings.clone();
    next_settings.last_sync_ms = Some(now_ms);
    next_settings.last_stamp = next_household.max_stamp();
    store
        .save_household(&next_household)
        .map_err(|error| error.to_string())?;
    store
        .save_settings(&next_settings)
        .map_err(|error| error.to_string())?;
    *household = next_household;
    *settings = next_settings;
    *clock = Clock::new(settings.device, settings.last_stamp);
    Ok(())
}

/// The current local date `(year, month, day)` in `zone`, falling back to UTC for an unknown
/// zone and to the Unix epoch outside jiff's range.
fn today_in(zone: &str) -> (i32, u8, u8) {
    let tz = TimeZone::get(zone).unwrap_or(TimeZone::UTC);
    let now = i64::try_from(now_ms()).unwrap_or(i64::MAX);
    match Timestamp::from_millisecond(now)
        .ok()
        .map(|ts| ts.to_zoned(tz).datetime())
    {
        Some(dt) => (
            i32::from(dt.year()),
            u8::try_from(dt.month()).unwrap_or(1),
            u8::try_from(dt.day()).unwrap_or(1),
        ),
        None => (1970, 1, 1),
    }
}

fn all_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

/// Parses a strict "YYYY-MM-DD" date that exists on the calendar.
fn parse_iso_date(text: &str) -> Option<(i32, u8, u8)> {
    let text = text.trim();
    if !text.is_ascii() || text.len() != 10 {
        return None;
    }
    let bytes = text.as_bytes();
    if bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    if !all_digits(&text[0..4]) || !all_digits(&text[5..7]) || !all_digits(&text[8..10]) {
        return None;
    }
    let year: i32 = text[0..4].parse().ok()?;
    let month: u8 = text[5..7].parse().ok()?;
    let day: u8 = text[8..10].parse().ok()?;
    Date::new(
        i16::try_from(year).ok()?,
        i8::try_from(month).ok()?,
        i8::try_from(day).ok()?,
    )
    .ok()?;
    Some((year, month, day))
}

/// Parses a strict "YYYY-MM" month.
fn parse_view_month(text: &str) -> Option<(i32, u8)> {
    let text = text.trim();
    if !text.is_ascii() || text.len() != 7 {
        return None;
    }
    let bytes = text.as_bytes();
    if bytes[4] != b'-' {
        return None;
    }
    if !all_digits(&text[0..4]) || !all_digits(&text[5..7]) {
        return None;
    }
    let year: i32 = text[0..4].parse().ok()?;
    let month: u8 = text[5..7].parse().ok()?;
    Date::new(i16::try_from(year).ok()?, i8::try_from(month).ok()?, 1).ok()?;
    Some((year, month))
}

fn parse_hhmm(text: &str) -> Option<(u8, u8)> {
    if !text.is_ascii() || text.len() != 5 {
        return None;
    }
    let bytes = text.as_bytes();
    if bytes[2] != b':' {
        return None;
    }
    if !all_digits(&text[0..2]) || !all_digits(&text[3..5]) {
        return None;
    }
    let hour: u8 = text[0..2].parse().ok()?;
    let minute: u8 = text[3..5].parse().ok()?;
    if hour > 23 || minute > 59 {
        return None;
    }
    Some((hour, minute))
}

/// Parses "YYYY-MM-DD HH:MM" (or "YYYY-MM-DD" as 00:00) in `tz` to epoch milliseconds.
fn parse_local_datetime(text: &str, tz: &TimeZone) -> Option<i64> {
    let text = text.trim();
    let (date_part, time_part) = match text.split_once(' ') {
        Some((date, time)) => (date, Some(time)),
        None => (text, None),
    };
    let (year, month, day) = parse_iso_date(date_part)?;
    let (hour, minute) = match time_part {
        Some(time) => parse_hhmm(time.trim())?,
        None => (0, 0),
    };
    let date = Date::new(
        i16::try_from(year).ok()?,
        i8::try_from(month).ok()?,
        i8::try_from(day).ok()?,
    )
    .ok()?;
    let datetime = date.at(i8::try_from(hour).ok()?, i8::try_from(minute).ok()?, 0, 0);
    let zoned = datetime.to_zoned(tz.clone()).ok()?;
    Some(zoned.timestamp().as_millisecond())
}

/// The last millisecond of the local day "YYYY-MM-DD" in `tz` (inclusive repeat end).
fn end_of_local_day_ms(text: &str, tz: &TimeZone) -> Option<i64> {
    let (year, month, day) = parse_iso_date(text)?;
    let date = Date::new(
        i16::try_from(year).ok()?,
        i8::try_from(month).ok()?,
        i8::try_from(day).ok()?,
    )
    .ok()?;
    let next_start = date
        .tomorrow()
        .ok()?
        .at(12, 0, 0, 0)
        .to_zoned(tz.clone())
        .ok()?
        .start_of_day()
        .ok()?
        .timestamp()
        .as_millisecond();
    Some(next_start.saturating_sub(1))
}

fn format_local_datetime(ms: i64, tz: &TimeZone) -> Option<String> {
    let dt = Timestamp::from_millisecond(ms)
        .ok()?
        .to_zoned(tz.clone())
        .datetime();
    Some(format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        dt.year(),
        dt.month(),
        dt.day(),
        dt.hour(),
        dt.minute()
    ))
}

fn same_local_minute(a_ms: i64, b_ms: i64, tz: &TimeZone) -> bool {
    format_local_datetime(a_ms, tz) == format_local_datetime(b_ms, tz)
}

fn preserve_subminute(displayed_ms: i64, original_ms: i64) -> i64 {
    displayed_ms.saturating_add(original_ms.rem_euclid(60_000))
}

fn format_local_date(ms: i64, tz: &TimeZone) -> Option<String> {
    let dt = Timestamp::from_millisecond(ms)
        .ok()?
        .to_zoned(tz.clone())
        .datetime();
    Some(format!(
        "{:04}-{:02}-{:02}",
        dt.year(),
        dt.month(),
        dt.day()
    ))
}

fn reminder_choice(offset: ReminderOffset) -> i32 {
    match offset {
        ReminderOffset::Disabled => 0,
        ReminderOffset::AtStart => 1,
        ReminderOffset::Minutes5 => 2,
        ReminderOffset::Minutes15 => 3,
        ReminderOffset::Hour1 => 4,
        ReminderOffset::Day1 => 5,
    }
}

fn reminder_offset(choice: i32) -> Result<ReminderOffset, String> {
    match choice {
        0 => Ok(ReminderOffset::Disabled),
        1 => Ok(ReminderOffset::AtStart),
        2 => Ok(ReminderOffset::Minutes5),
        3 => Ok(ReminderOffset::Minutes15),
        4 => Ok(ReminderOffset::Hour1),
        5 => Ok(ReminderOffset::Day1),
        _ => Err("Invalid reminder choice".to_string()),
    }
}

fn reminder_status_text(status: reminders::ReminderStatus) -> &'static str {
    match status {
        reminders::ReminderStatus::Ready => "",
        reminders::ReminderStatus::PermissionDenied => {
            "Event saved, but notifications are disabled in system settings."
        }
        reminders::ReminderStatus::Unsupported => {
            "Event saved, but notifications are unavailable on this device."
        }
    }
}

fn month_title(month: Option<(i32, u8)>) -> String {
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
    match month {
        Some((year, month)) => match NAMES.get(usize::from(month.saturating_sub(1))) {
            Some(name) if (1..=12).contains(&month) => format!("{name} {year}"),
            _ => format!("{year:04}-{month:02}"),
        },
        None => String::new(),
    }
}

/// How many blank cells precede the 1st of `year`-`month` in a Monday-first grid
/// (Monday = 0 through Sunday = 6), or 0 for an invalid month.
fn month_start_offset_for(year: i32, month: u8) -> i32 {
    let Ok(year) = i16::try_from(year) else {
        return 0;
    };
    let Ok(month) = i8::try_from(month) else {
        return 0;
    };
    match Date::new(year, month, 1) {
        Ok(first) => i32::from(first.weekday().to_monday_zero_offset()),
        Err(_) => 0,
    }
}

/// Recomputes the month grid and selected-day list from the UI's zone and dates.
fn refresh_calendar(ui: &MainWindow, state: &Rc<RefCell<AppState>>) {
    let zone = ui.get_zone().to_string();
    let view_month = ui.get_view_month().to_string();
    let selected_day = ui.get_selected_day().to_string();
    let month = parse_view_month(&view_month);
    let selected = parse_iso_date(&selected_day);
    let month_start_offset = match month {
        Some((year, month)) => month_start_offset_for(year, month),
        None => 0,
    };
    let selected_day_label = selected
        .map(|(_, _, day)| viewmodel::ordinal_day(day))
        .unwrap_or_default();
    let (month_days, mut day_events) = {
        let state = state.borrow();
        let month_days = match month {
            Some((year, month)) => viewmodel::month_grid(&state.household, year, month, &zone),
            None => Vec::new(),
        };
        let day_events = match selected {
            Some(day) => viewmodel::events_for_day(&state.household, day, &zone),
            None => Vec::new(),
        };
        (month_days, day_events)
    };
    {
        let mut state = state.borrow_mut();
        let live_ids: Vec<_> = state
            .household
            .live_events()
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        for id in &live_ids {
            if !state.event_handles.contains(id) {
                state.event_handles.push(*id);
            }
        }
        for row in &mut day_events {
            if let Some(index) = handle_index(row.id)
                && let Some(id) = live_ids.get(index)
            {
                row.id = handle_for_id(&state.event_handles, *id);
            }
        }
    }
    ui.set_month_title(month_title(month).into());
    ui.set_month_start_offset(month_start_offset);
    ui.set_selected_day_label(selected_day_label.into());
    ui.set_month_days(slint::ModelRc::new(slint::VecModel::from(month_days)));
    ui.set_day_events(slint::ModelRc::new(slint::VecModel::from(day_events)));
}

/// Reads the editor fields from the UI, validates them and stores the event. Returns the saved
/// record id.
fn save_event_from_ui(ui: &MainWindow, state: &Rc<RefCell<AppState>>) -> Result<i32, String> {
    let zone_name = ui.get_zone().to_string();
    let editor_id = ui.get_editor_id();
    let title = ui.get_editor_title().to_string();
    let start_text = ui.get_editor_start().to_string();
    let end_text = ui.get_editor_end().to_string();
    let all_day = ui.get_editor_all_day();
    let notes = ui.get_editor_notes().to_string();
    let location = ui.get_editor_location().to_string();
    let recurrence_choice = ui.get_editor_recurrence();
    let until_text = ui.get_editor_recurrence_until().to_string();
    let reminder_choice = ui.get_editor_reminder();

    if title.trim().is_empty() {
        return Err("Title is required".to_string());
    }
    let tz = TimeZone::get(&zone_name).map_err(|_| format!("Unknown time zone: {zone_name}"))?;
    let mut start_ms = parse_local_datetime(&start_text, &tz)
        .ok_or_else(|| "Invalid start date or time".to_string())?;
    let mut end_ms = parse_local_datetime(&end_text, &tz)
        .ok_or_else(|| "Invalid end date or time".to_string())?;
    if editor_id > 0
        && let Some((original_start, original_end)) = state.borrow().editing_event_times
    {
        if same_local_minute(start_ms, original_start, &tz) {
            start_ms = preserve_subminute(start_ms, original_start);
        }
        if same_local_minute(end_ms, original_end, &tz) {
            end_ms = preserve_subminute(end_ms, original_end);
        }
    }
    if end_ms < start_ms {
        return Err("Event ends before it starts".to_string());
    }
    let freq = match recurrence_choice {
        0 => None,
        1 => Some(Frequency::Daily),
        2 => Some(Frequency::Weekly),
        3 => Some(Frequency::Monthly),
        4 => Some(Frequency::Yearly),
        _ => return Err("Invalid recurrence".to_string()),
    };
    let recurrence = match freq {
        None => None,
        Some(freq) => {
            let until_ms = if until_text.trim().is_empty() {
                None
            } else {
                Some(
                    end_of_local_day_ms(&until_text, &tz)
                        .ok_or_else(|| "Invalid repeat end date".to_string())?,
                )
            };
            Some(Recurrence { freq, until_ms })
        }
    };
    let reminder = if all_day {
        ReminderOffset::Disabled
    } else {
        reminder_offset(reminder_choice)?
    };
    let draft = EventDraft {
        title,
        start_ms,
        end_ms,
        all_day,
        zone: zone_name,
        notes,
        location,
        recurrence,
    };

    let now_ms = now_ms();
    let mut state = state.borrow_mut();
    let device = state.settings.device;
    let existing_id =
        handle_index(editor_id).and_then(|index| state.event_handles.get(index).copied());
    let AppState {
        store,
        household,
        clock,
        event_handles,
        settings,
        reminder_scheduler,
        reminder_status,
        ..
    } = &mut *state;
    let id = if editor_id > 0 {
        existing_id.ok_or_else(|| "Event not found".to_string())?
    } else {
        household
            .next_record_id(device)
            .map_err(|error| error.to_string())?
    };
    let mut next_household = household.clone();
    let mut next_clock = clock.clone();
    next_household
        .upsert_event(&mut next_clock, now_ms, id, draft)
        .map_err(|error| error.to_string())?;
    store
        .save_household(&next_household)
        .map_err(|error| error.to_string())?;
    let mut next_settings = settings.clone();
    if reminder == ReminderOffset::Disabled {
        next_settings.remove_reminder(id);
    } else {
        next_settings.set_reminder(id, reminder);
    }
    store
        .save_settings(&next_settings)
        .map_err(|error| error.to_string())?;
    *household = next_household;
    *clock = next_clock;
    *settings = next_settings;
    *reminder_status = match reminders::reconcile_reminders(
        household,
        settings,
        now_ms,
        &mut **reminder_scheduler,
    ) {
        Ok(status) => status,
        Err(_) => reminders::ReminderStatus::Unsupported,
    };
    let ui_id = if editor_id > 0 {
        editor_id
    } else {
        event_handles.push(id);
        handle_for_id(event_handles, id)
    };
    Ok(ui_id)
}

/// Recomputes the task list from the household.
fn refresh_tasks(ui: &MainWindow, state: &Rc<RefCell<AppState>>) {
    let mut state = state.borrow_mut();
    let mut rows = viewmodel::task_rows(&state.household);
    let mut sorted_ids: Vec<_> = state.household.live_tasks().into_iter().collect();
    sorted_ids.sort_by_key(|(id, draft)| (draft.done, *id));
    for (id, _) in &sorted_ids {
        if !state.task_handles.contains(id) {
            state.task_handles.push(*id);
        }
    }
    for (row, (id, _)) in rows.iter_mut().zip(sorted_ids) {
        row.id = handle_for_id(&state.task_handles, id);
    }
    ui.set_task_rows(slint::ModelRc::new(slint::VecModel::from(rows)));
}

/// Recomputes the seven-day Overview and its open-task list from the household.
fn refresh_overview(ui: &MainWindow, state: &Rc<RefCell<AppState>>) {
    let zone = ui.get_zone().to_string();
    let today_text = ui.get_today().to_string();
    let today = parse_iso_date(&today_text).unwrap_or_else(|| today_in(&zone));
    let (mut days, tasks, has_events) = {
        let state = state.borrow();
        let days = viewmodel::overview_days(&state.household, today, &zone);
        let has_events = days.iter().any(|day| !day.events.is_empty());
        let tasks = viewmodel::overview_tasks(&state.household, &zone);
        (days, tasks, has_events)
    };
    {
        let mut state = state.borrow_mut();
        let live_ids: Vec<_> = state
            .household
            .live_events()
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        for id in &live_ids {
            if !state.event_handles.contains(id) {
                state.event_handles.push(*id);
            }
        }
        for day in &mut days {
            for row in &mut day.events {
                if let Some(index) = handle_index(row.id)
                    && let Some(id) = live_ids.get(index)
                {
                    row.id = handle_for_id(&state.event_handles, *id);
                }
            }
        }
    }
    let days: Vec<OverviewDayData> = days
        .into_iter()
        .map(|day| OverviewDayData {
            date: day.date.into(),
            label: day.label.into(),
            is_today: day.is_today,
            events: slint::ModelRc::new(slint::VecModel::from(day.events)),
        })
        .collect();
    let sections: Vec<OverviewDayData> = days
        .iter()
        .filter(|day| slint::Model::row_count(&day.events) > 0)
        .cloned()
        .collect();
    ui.set_overview_days(slint::ModelRc::new(slint::VecModel::from(days)));
    ui.set_overview_sections(slint::ModelRc::new(slint::VecModel::from(sections)));
    ui.set_overview_tasks(slint::ModelRc::new(slint::VecModel::from(tasks)));
    ui.set_overview_has_events(has_events);
}

/// Reads the task editor fields from the UI, validates them and stores the task. Returns the
/// saved record id.
fn save_task_from_ui(ui: &MainWindow, state: &Rc<RefCell<AppState>>) -> Result<i32, String> {
    let task_id = ui.get_task_editor_id();
    let title = ui.get_task_editor_title().to_string();
    let notes = ui.get_task_editor_notes().to_string();
    let done = ui.get_task_editor_done();
    let due_text = ui.get_task_editor_due().to_string();
    let assignee_choice = ui.get_task_editor_assignee();

    if title.trim().is_empty() {
        return Err("Title is required".to_string());
    }
    let due = if due_text.trim().is_empty() {
        None
    } else {
        let (year, month, day) = parse_iso_date(&due_text)
            .ok_or_else(|| "Invalid due date; use YYYY-MM-DD".to_string())?;
        Some(format!("{year:04}-{month:02}-{day:02}"))
    };
    let assignee = match assignee_choice {
        0 => None,
        1 => Some(Person::A),
        2 => Some(Person::B),
        _ => return Err("Invalid assignee".to_string()),
    };
    let draft = TaskDraft {
        title,
        notes,
        done,
        due,
        assignee,
    };

    let now_ms = now_ms();
    let mut state = state.borrow_mut();
    let device = state.settings.device;
    let existing_id =
        handle_index(task_id).and_then(|index| state.task_handles.get(index).copied());
    let AppState {
        store,
        household,
        clock,
        task_handles,
        ..
    } = &mut *state;
    let id = if task_id > 0 {
        existing_id.ok_or_else(|| "Task not found".to_string())?
    } else {
        household
            .next_record_id(device)
            .map_err(|error| error.to_string())?
    };
    let mut next_household = household.clone();
    let mut next_clock = clock.clone();
    next_household
        .upsert_task(&mut next_clock, now_ms, id, draft)
        .map_err(|error| error.to_string())?;
    store
        .save_household(&next_household)
        .map_err(|error| error.to_string())?;
    *household = next_household;
    *clock = next_clock;
    let ui_id = if task_id > 0 {
        task_id
    } else {
        task_handles.push(id);
        handle_for_id(task_handles, id)
    };
    Ok(ui_id)
}

/// Copies the settings screen's fields into the household and settings, then persists both.
fn save_settings_from_ui(
    ui: &MainWindow,
    state: &Rc<RefCell<AppState>>,
) -> Result<(), nest_core::StoreError> {
    let me = if ui.get_me_is_b() {
        Person::B
    } else {
        Person::A
    };
    let name_a = ui.get_name_a().to_string();
    let name_b = ui.get_name_b().to_string();
    let hub_addr = ui.get_hub_addr().to_string();
    let key_hex = ui.get_key_hex().to_string();
    let now_ms = now_ms();

    let mut state = state.borrow_mut();
    let AppState {
        store,
        household,
        settings,
        clock,
        ..
    } = &mut *state;
    let mut next_household = household.clone();
    let mut next_settings = settings.clone();
    let mut next_clock = clock.clone();
    next_household.set_name(&mut next_clock, now_ms, Person::A, name_a);
    next_household.set_name(&mut next_clock, now_ms, Person::B, name_b);
    next_settings.me = me;
    next_settings.hub_addr = hub_addr;
    next_settings.key_hex = key_hex;
    next_settings.last_stamp = next_household.max_stamp();
    store.save_household(&next_household)?;
    store.save_settings(&next_settings)?;
    *household = next_household;
    *settings = next_settings;
    *clock = next_clock;
    Ok(())
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}

fn handle_index(handle: i32) -> Option<usize> {
    usize::try_from(handle).ok()?.checked_sub(1)
}

fn handle_for_id(handles: &[RecordId], id: RecordId) -> i32 {
    handles
        .iter()
        .position(|candidate| *candidate == id)
        .and_then(|index| i32::try_from(index + 1).ok())
        .unwrap_or(i32::MAX)
}

/// Text for the settings screen's sync status line.
fn last_sync_text(last_sync_ms: Option<u64>) -> String {
    match last_sync_ms {
        None => "Not synced".to_string(),
        Some(ms) => match format_utc_ms(ms) {
            Some(when) => format!("Last synced: {when}"),
            None => "Last synced: unknown".to_string(),
        },
    }
}

/// Whether both connection fields are saved and non-blank, matching the sync client's check.
fn connection_configured(hub_addr: &str, key_hex: &str) -> bool {
    !hub_addr.trim().is_empty() && !key_hex.trim().is_empty()
}

/// Short relative text for the app bar's sync status; the full timestamp stays in Settings.
fn last_sync_short(last_sync_ms: Option<u64>, now_ms: u64) -> String {
    let Some(last) = last_sync_ms else {
        return "Not synced".to_string();
    };
    let elapsed = now_ms.saturating_sub(last);
    if elapsed < 60_000 {
        "just now".to_string()
    } else if elapsed < 3_600_000 {
        format!("{} min ago", elapsed / 60_000)
    } else if elapsed < 86_400_000 {
        format!("{} h ago", elapsed / 3_600_000)
    } else {
        format!("{} d ago", elapsed / 86_400_000)
    }
}

fn format_utc_ms(ms: u64) -> Option<String> {
    let ms = i64::try_from(ms).ok()?;
    let dt = Timestamp::from_millisecond(ms)
        .ok()?
        .to_zoned(TimeZone::UTC)
        .datetime();
    Some(format!(
        "{:04}-{:02}-{:02} {:02}:{:02} UTC",
        dt.year(),
        dt.month(),
        dt.day(),
        dt.hour(),
        dt.minute()
    ))
}

#[cfg(not(target_arch = "wasm32"))]
fn run(data_dir: PathBuf) -> Result<(), Error> {
    build_window(data_dir)?
        .run()
        .map_err(|e| Error::Ui(e.to_string()))
}

/// Where the desktop app keeps its data. `NEST_DATA_DIR` overrides it (handy for trying a
/// package without touching real data, and for tests).
#[cfg(not(any(target_os = "android", target_os = "ios", target_arch = "wasm32")))]
pub fn desktop_data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("NEST_DATA_DIR") {
        return dir.into();
    }
    directories::ProjectDirs::from("com", "nunoenes", "nest")
        .map(|dirs| dirs.data_dir().to_owned())
        .unwrap_or_else(|| std::env::temp_dir().join("nest"))
}

#[cfg(not(any(target_os = "android", target_os = "ios", target_arch = "wasm32")))]
pub fn run_desktop() -> Result<(), Error> {
    run(desktop_data_dir())
}

#[cfg(any(target_os = "android", target_os = "ios"))]
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn nest_ui_foreground() {
    FOREGROUND_PENDING.store(true, Ordering::Release);
}

#[cfg(target_os = "android")]
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nunoenes_nest_NestActivity_notifyRustForeground(
    _env: *mut std::ffi::c_void,
    _class: *mut std::ffi::c_void,
) {
    nest_ui_foreground();
}

#[cfg(target_os = "android")]
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub fn android_main(app: slint::android::AndroidApp) {
    let dir = app
        .internal_data_path()
        .expect("Android private data directory unavailable");
    slint::android::init(app.clone()).expect("Slint Android backend failed");
    let store = Store::open(dir).expect("Android store failed");
    build_window_with_scheduler(
        store,
        Box::new(reminders::AndroidScheduler::new(app).expect("Android JNI setup failed")),
    )
    .and_then(|window| window.run().map_err(|e| Error::Ui(e.to_string())))
    .expect("app failed");
}

#[cfg(target_os = "ios")]
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn nest_ios_main() {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .expect("iOS HOME unavailable");
    let store = Store::open(home.join("Documents")).expect("iOS store failed");
    build_window_with_scheduler(store, Box::new(reminders::IosScheduler::new()))
        .and_then(|window| window.run().map_err(|e| Error::Ui(e.to_string())))
        .expect("app failed");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_sync_text_never_and_formatted_utc() {
        assert_eq!(last_sync_text(None), "Not synced");
    }

    #[test]
    fn last_sync_short_uses_relative_units() {
        assert_eq!(last_sync_short(None, 1_000_000), "Not synced");
        assert_eq!(last_sync_short(Some(1_000_000), 1_000_000), "just now");
        assert_eq!(last_sync_short(Some(1_000_000), 1_059_000), "just now");
        assert_eq!(last_sync_short(Some(1_000_000), 1_060_000), "1 min ago");
        assert_eq!(
            last_sync_short(Some(1_000_000), 1_000_000 + 119_000),
            "1 min ago"
        );
        assert_eq!(
            last_sync_short(Some(1_000_000), 1_000_000 + 120_000),
            "2 min ago"
        );
        assert_eq!(
            last_sync_short(Some(1_000_000), 1_000_000 + 3_600_000),
            "1 h ago"
        );
        assert_eq!(
            last_sync_short(Some(1_000_000), 1_000_000 + 7_200_000),
            "2 h ago"
        );
        assert_eq!(
            last_sync_short(Some(1_000_000), 1_000_000 + 86_400_000),
            "1 d ago"
        );
        assert_eq!(
            last_sync_short(Some(1_000_000), 1_000_000 + 172_800_000),
            "2 d ago"
        );
    }

    #[test]
    fn last_sync_short_handles_clock_moving_backwards() {
        assert_eq!(last_sync_short(Some(2_000_000), 1_000_000), "just now");
        assert_eq!(
            last_sync_text(Some(1_700_000_000_000)),
            "Last synced: 2023-11-14 22:13 UTC"
        );
        assert_eq!(last_sync_text(Some(u64::MAX)), "Last synced: unknown");
    }
}
