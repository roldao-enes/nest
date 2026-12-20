// SPDX-License-Identifier: GPL-3.0-or-later
//! End-to-end tests for the hub: real sockets, real threads, real store files.

use std::net::TcpListener;
use std::path::Path;
use std::thread;
use std::time::Duration;

use nest_core::clock::{Clock, DeviceId, MAX_SKEW_MS};
use nest_core::model::{EventDraft, RecordId, TaskDraft};
use nest_core::{Household, Store};
use nest_hub::run_once;
use nest_sync::{SyncError, request};

const TIMEOUT: Duration = Duration::from_secs(5);
const T0: u64 = 1_700_000_000_000;

fn event(title: &str, notes: &str) -> EventDraft {
    EventDraft {
        title: title.into(),
        start_ms: 1_000,
        end_ms: 2_000,
        all_day: false,
        zone: "UTC".into(),
        notes: notes.into(),
        location: String::new(),
        recurrence: None,
    }
}

fn task(title: &str) -> TaskDraft {
    TaskDraft {
        title: title.into(),
        notes: String::new(),
        done: false,
        due: None,
        assignee: None,
    }
}

/// Serve one connection with `run_once` on a thread while the client sends `client`.
/// Returns the listener (so the next call can reuse the same port) and the client's result.
fn hub_once(
    listener: TcpListener,
    data_dir: &Path,
    addr: &str,
    key: [u8; 32],
    now_ms: u64,
    client: &Household,
) -> (TcpListener, Result<Household, SyncError>) {
    let dir = data_dir.to_path_buf();
    let serve = thread::spawn(move || {
        let store = Store::open(&dir).expect("open the hub's store");
        let served = run_once(&listener, &key, &store, now_ms, TIMEOUT);
        (listener, served)
    });
    let reply = request(addr, &key, client, TIMEOUT);
    let (listener, served) = serve.join().expect("hub thread");
    served.expect("the hub exchange itself should finish");
    (listener, reply)
}

#[test]
fn two_clients_converge_through_the_hub() {
    let dir = tempfile::tempdir().unwrap();
    let mut listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let key = [9u8; 32];

    let mut clock_a = Clock::new(DeviceId(1), None);
    let mut clock_b = Clock::new(DeviceId(2), None);
    let mut a = Household::default();
    let mut b = Household::default();

    // A adds an event and syncs.
    a.upsert_event(&mut clock_a, T0, RecordId(1), event("dinner", ""))
        .unwrap();
    let (l, reply) = hub_once(listener, dir.path(), &addr, key, T0, &a);
    listener = l;
    a.merge(&reply.unwrap());

    // B adds a task and syncs.
    b.upsert_task(&mut clock_b, T0 + 1_000, RecordId(1), task("buy milk"))
        .unwrap();
    let (l, reply) = hub_once(listener, dir.path(), &addr, key, T0 + 1_000, &b);
    listener = l;
    b.merge(&reply.unwrap());

    // A syncs again and picks up B's task.
    let (l, reply) = hub_once(listener, dir.path(), &addr, key, T0 + 2_000, &a);
    listener = l;
    a.merge(&reply.unwrap());
    let _ = listener;

    for client in [&a, &b] {
        let events = client.live_events();
        assert_eq!(events.len(), 1, "both clients must see the event");
        assert_eq!(events[0].1.title, "dinner");
        let tasks = client.live_tasks();
        assert_eq!(tasks.len(), 1, "both clients must see the task");
        assert_eq!(tasks[0].1.title, "buy milk");
    }
}

#[test]
fn late_sync_does_not_lose_older_edits() {
    let dir = tempfile::tempdir().unwrap();
    let mut listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let key = [5u8; 32];

    let mut clock_a = Clock::new(DeviceId(1), None);
    let mut clock_b = Clock::new(DeviceId(2), None);
    let mut a = Household::default();
    let mut b = Household::default();

    // Shared starting point: A creates the event at t=1; B pulls it.
    a.upsert_event(&mut clock_a, 1, RecordId(1), event("dinner", "original"))
        .unwrap();
    let (l, reply) = hub_once(listener, dir.path(), &addr, key, 1, &a);
    listener = l;
    a.merge(&reply.unwrap());
    let (l, reply) = hub_once(listener, dir.path(), &addr, key, 1, &b);
    listener = l;
    b.merge(&reply.unwrap());
    assert_eq!(
        b.live_events().len(),
        1,
        "B must start from the shared event"
    );

    // B edits the notes offline at t=10, touching only the notes field.
    b.upsert_event(&mut clock_b, 10, RecordId(1), event("dinner", "bring wine"))
        .unwrap();

    // A changes the title at t=20 and syncs.
    a.upsert_event(&mut clock_a, 20, RecordId(1), event("supper", "original"))
        .unwrap();
    let (l, reply) = hub_once(listener, dir.path(), &addr, key, 20, &a);
    listener = l;
    a.merge(&reply.unwrap());

    // B syncs late at t=30: its older notes edit must survive A's newer title edit.
    let (l, reply) = hub_once(listener, dir.path(), &addr, key, 30, &b);
    listener = l;
    b.merge(&reply.unwrap());

    // A syncs again and receives B's edit.
    let (l, reply) = hub_once(listener, dir.path(), &addr, key, 40, &a);
    listener = l;
    a.merge(&reply.unwrap());
    let _ = listener;

    let (_, draft) = a.live_events().pop().expect("A must still have the event");
    assert_eq!(draft.title, "supper");
    assert_eq!(draft.notes, "bring wine");
}

#[test]
fn skewed_client_is_rejected_and_hub_data_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let mut listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let key = [3u8; 32];

    // Seed the hub with one normal sync so "unchanged" means real data, not an empty file.
    let mut clock_seed = Clock::new(DeviceId(1), None);
    let mut seed = Household::default();
    seed.upsert_event(&mut clock_seed, T0, RecordId(1), event("dinner", ""))
        .unwrap();
    let (l, reply) = hub_once(listener, dir.path(), &addr, key, T0, &seed);
    listener = l;
    seed.merge(&reply.unwrap());

    let store = Store::open(dir.path()).unwrap();
    let before_household = store.load_household().unwrap();
    let before_bytes = std::fs::read(store.path()).unwrap();

    // A phone more than 24 h ahead of the hub's clock.
    let mut clock_skewed = Clock::new(DeviceId(2), None);
    let mut skewed = Household::default();
    let ahead = T0 + MAX_SKEW_MS + 1;
    skewed
        .upsert_event(
            &mut clock_skewed,
            ahead,
            RecordId(9),
            event("from the future", ""),
        )
        .unwrap();
    let (l, reply) = hub_once(listener, dir.path(), &addr, key, T0, &skewed);
    listener = l;
    match reply {
        Err(SyncError::Rejected(reason)) => {
            assert!(
                reason.contains("clock"),
                "the refusal should explain the clock: {reason}"
            );
        }
        other => panic!("a skewed client must be rejected, got {other:?}"),
    }
    assert_eq!(
        store.load_household().unwrap(),
        before_household,
        "a rejection must not change the hub's household"
    );
    assert_eq!(
        std::fs::read(store.path()).unwrap(),
        before_bytes,
        "a rejection must not touch the hub's file"
    );

    // The hub still serves a normal client afterwards.
    let mut clock_ok = Clock::new(DeviceId(3), None);
    let mut ok = Household::default();
    ok.upsert_task(&mut clock_ok, T0 + 1_000, RecordId(2), task("buy milk"))
        .unwrap();
    let (l, reply) = hub_once(listener, dir.path(), &addr, key, T0 + 1_000, &ok);
    listener = l;
    ok.merge(&reply.unwrap());
    let _ = listener;

    assert_eq!(ok.live_events().len(), 1);
    assert_eq!(ok.live_tasks().len(), 1);
    let saved = store.load_household().unwrap();
    assert_eq!(saved.live_events().len(), 1);
    assert_eq!(saved.live_events()[0].1.title, "dinner");
    assert_eq!(saved.live_tasks().len(), 1);
    assert_eq!(saved.live_tasks()[0].1.title, "buy milk");
}
