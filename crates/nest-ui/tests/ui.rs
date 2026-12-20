// SPDX-License-Identifier: GPL-3.0-or-later
//! Headless UI test: runs the real window against Slint's testing backend (no display needed).
#![cfg(not(any(target_os = "android", target_os = "ios")))]

use nest_core::Store;
use nest_core::clock::{Clock, DeviceId};
use nest_core::model::{EventDraft, RecordId};

#[test]
fn window_shows_the_live_event_count() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();

    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    assert_eq!(ui.get_event_count(), 0);
    drop(ui);

    let store = Store::open(dir.path()).unwrap();
    let mut household = store.load_household().unwrap();
    household
        .upsert_event(
            &mut Clock::new(DeviceId(1), None),
            10,
            RecordId(1),
            EventDraft {
                title: "Dentist".into(),
                start_ms: 0,
                end_ms: 1,
                all_day: false,
                zone: "UTC".into(),
                notes: String::new(),
                location: String::new(),
                recurrence: None,
            },
        )
        .unwrap();
    store.save_household(&household).unwrap();

    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    assert_eq!(ui.get_event_count(), 1);
}
