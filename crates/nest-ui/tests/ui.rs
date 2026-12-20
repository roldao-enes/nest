// SPDX-License-Identifier: GPL-3.0-or-later
//! Headless UI tests: run the real windows against Slint's testing backend (no display needed).
#![cfg(not(any(target_os = "android", target_os = "ios")))]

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
