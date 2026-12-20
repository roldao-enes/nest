// SPDX-License-Identifier: GPL-3.0-or-later
//! The Slint UI and the entry points for each platform. Logic belongs in `nest-core`;
//! this crate only wires it to widgets.

use jiff::Timestamp;
use jiff::tz::TimeZone;
use nest_core::Store;
use nest_core::clock::Clock;
use nest_core::model::Person;
use std::cell::RefCell;
#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

slint::include_modules!();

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
}

/// Builds the window on any [`Store`]: the one place UI and logic are wired together.
pub fn build_window_with(store: Store) -> Result<MainWindow, Error> {
    let household = store.load_household()?;
    let settings = store.load_settings()?;
    let clock = Clock::new(settings.device, settings.last_stamp);
    let ui = MainWindow::new().map_err(|e| Error::Ui(e.to_string()))?;
    let state = Rc::new(RefCell::new(AppState {
        store,
        household,
        settings,
        clock,
    }));

    {
        let state = state.borrow();
        ui.set_me_is_b(matches!(state.settings.me, Person::B));
        ui.set_name_a(state.household.name(Person::A).into());
        ui.set_name_b(state.household.name(Person::B).into());
        ui.set_hub_addr(state.settings.hub_addr.as_str().into());
        ui.set_key_hex(state.settings.key_hex.as_str().into());
        ui.set_last_sync_text(last_sync_text(state.settings.last_sync_ms).into());
        ui.set_error_text("".into());
    }

    let weak = ui.as_weak();
    ui.on_save_settings(move || {
        if let Some(ui) = weak.upgrade() {
            match save_settings_from_ui(&ui, &state) {
                Ok(()) => ui.set_error_text("".into()),
                Err(error) => ui.set_error_text(error.to_string().into()),
            }
        }
    });
    Ok(ui)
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
    } = &mut *state;
    household.set_name(clock, now_ms, Person::A, name_a);
    household.set_name(clock, now_ms, Person::B, name_b);
    settings.me = me;
    settings.hub_addr = hub_addr;
    settings.key_hex = key_hex;
    store.save_household(household)?;
    store.save_settings(settings)?;
    Ok(())
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}

/// Text for the settings screen's sync status line.
fn last_sync_text(last_sync_ms: Option<u64>) -> String {
    match last_sync_ms {
        None => "Never synced".to_string(),
        Some(ms) => match format_utc_ms(ms) {
            Some(when) => format!("Last synced: {when}"),
            None => "Last synced: unknown".to_string(),
        },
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

#[cfg(target_os = "android")]
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub fn android_main(app: slint::android::AndroidApp) {
    let dir = app
        .internal_data_path()
        .expect("Android private data directory unavailable");
    slint::android::init(app).expect("Slint Android backend failed");
    run(dir).expect("app failed");
}

#[cfg(target_os = "ios")]
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn nest_ios_main() {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .expect("iOS HOME unavailable");
    run(home.join("Documents")).expect("app failed");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_sync_text_never_and_formatted_utc() {
        assert_eq!(last_sync_text(None), "Never synced");
        assert_eq!(
            last_sync_text(Some(1_700_000_000_000)),
            "Last synced: 2023-11-14 22:13 UTC"
        );
        assert_eq!(last_sync_text(Some(u64::MAX)), "Last synced: unknown");
    }
}
