// SPDX-License-Identifier: GPL-3.0-or-later
//! The shared household data: events and tasks as per-field last-write-wins records.

use crate::clock::{Clock, ClockError, DeviceId, MAX_SKEW_MS, Stamp};
use crate::field::Lww;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub use crate::recurrence::Recurrence;

/// The half-year window used to chunk households for sync: 183 days in milliseconds.
const SYNC_WINDOW_MS: i64 = 183 * 24 * 60 * 60 * 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct RecordId(pub u128);

impl RecordId {
    /// Scoped ids set the top bit so they can never collide with legacy ids, which are
    /// stored as small decimal numbers in the same JSON map. The remaining bits carry
    /// the full 64-bit device id and a 63-bit per-device sequence.
    const SCOPED_MARKER: u128 = 1 << 127;
    const DEVICE_SHIFT: u32 = 63;
    const SEQUENCE_MASK: u128 = (1 << Self::DEVICE_SHIFT) - 1;
    const MAX_SEQUENCE: u64 = Self::SEQUENCE_MASK as u64;

    fn scoped(device: DeviceId, sequence: u64) -> Option<Self> {
        if sequence == 0 || sequence > Self::MAX_SEQUENCE {
            return None;
        }
        Some(Self(
            Self::SCOPED_MARKER
                | (u128::from(device.0) << Self::DEVICE_SHIFT)
                | u128::from(sequence),
        ))
    }

    /// The device that allocated this id, or `None` for a legacy unscoped id.
    pub fn device(self) -> Option<DeviceId> {
        if self.0 & Self::SCOPED_MARKER == 0 {
            return None;
        }
        Some(DeviceId(
            ((self.0 >> Self::DEVICE_SHIFT) & u128::from(u64::MAX)) as u64,
        ))
    }

    /// The per-device sequence number, or `None` for a legacy unscoped id.
    pub fn sequence(self) -> Option<u64> {
        if self.0 & Self::SCOPED_MARKER == 0 {
            return None;
        }
        Some((self.0 & Self::SEQUENCE_MASK) as u64)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Person {
    A,
    B,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EventDraft {
    pub title: String,
    pub start_ms: i64,
    pub end_ms: i64,
    pub all_day: bool,
    pub zone: String,
    pub notes: String,
    pub location: String,
    pub recurrence: Option<Recurrence>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TaskDraft {
    pub title: String,
    pub notes: String,
    pub done: bool,
    /// "YYYY-MM-DD"
    pub due: Option<String>,
    pub assignee: Option<Person>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ModelError {
    #[error("title must not be empty")]
    EmptyTitle,
    #[error("event ends before it starts")]
    EndBeforeStart,
    #[error(transparent)]
    TooFarAhead(#[from] ClockError),
    #[error("the record id space for this device is exhausted")]
    RecordIdsExhausted,
}

/// Stamps `$field` with `$s` only when `$v` differs from the current value.
macro_rules! touch {
    ($rec:expr, $s:expr, $($field:ident = $v:expr),+ $(,)?) => {
        $( if $rec.$field.value != $v { $rec.$field.set($v, $s); } )+
    };
}

// A new record field must be added to this list and to `stamps()` of the same record.
macro_rules! merge_fields {
    ($a:expr, $b:expr, $($field:ident),+ $(,)?) => { $( $a.$field.merge(&$b.$field); )+ };
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct EventRec {
    title: Lww<String>,
    start_ms: Lww<i64>,
    end_ms: Lww<i64>,
    all_day: Lww<bool>,
    zone: Lww<String>,
    notes: Lww<String>,
    location: Lww<String>,
    recurrence: Lww<Option<Recurrence>>,
    deleted: Lww<bool>,
}

impl EventRec {
    fn new(d: EventDraft, s: Stamp) -> Self {
        Self {
            title: Lww::new(d.title, s),
            start_ms: Lww::new(d.start_ms, s),
            end_ms: Lww::new(d.end_ms, s),
            all_day: Lww::new(d.all_day, s),
            zone: Lww::new(d.zone, s),
            notes: Lww::new(d.notes, s),
            location: Lww::new(d.location, s),
            recurrence: Lww::new(d.recurrence, s),
            deleted: Lww::new(false, s),
        }
    }

    fn draft(&self) -> EventDraft {
        EventDraft {
            title: self.title.value.clone(),
            start_ms: self.start_ms.value,
            end_ms: self.end_ms.value,
            all_day: self.all_day.value,
            zone: self.zone.value.clone(),
            notes: self.notes.value.clone(),
            location: self.location.value.clone(),
            recurrence: self.recurrence.value,
        }
    }

    fn merge(&mut self, o: &Self) {
        merge_fields!(
            self, o, title, start_ms, end_ms, all_day, zone, notes, location, recurrence, deleted
        );
    }

    fn stamps(&self) -> impl Iterator<Item = Stamp> {
        [
            self.title.stamp,
            self.start_ms.stamp,
            self.end_ms.stamp,
            self.all_day.stamp,
            self.zone.stamp,
            self.notes.stamp,
            self.location.stamp,
            self.recurrence.stamp,
            self.deleted.stamp,
        ]
        .into_iter()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct TaskRec {
    title: Lww<String>,
    notes: Lww<String>,
    done: Lww<bool>,
    due: Lww<Option<String>>,
    assignee: Lww<Option<Person>>,
    deleted: Lww<bool>,
}

impl TaskRec {
    fn new(d: TaskDraft, s: Stamp) -> Self {
        Self {
            title: Lww::new(d.title, s),
            notes: Lww::new(d.notes, s),
            done: Lww::new(d.done, s),
            due: Lww::new(d.due, s),
            assignee: Lww::new(d.assignee, s),
            deleted: Lww::new(false, s),
        }
    }

    fn draft(&self) -> TaskDraft {
        TaskDraft {
            title: self.title.value.clone(),
            notes: self.notes.value.clone(),
            done: self.done.value,
            due: self.due.value.clone(),
            assignee: self.assignee.value,
        }
    }

    fn merge(&mut self, o: &Self) {
        merge_fields!(self, o, title, notes, done, due, assignee, deleted);
    }

    fn stamps(&self) -> impl Iterator<Item = Stamp> {
        [
            self.title.stamp,
            self.notes.stamp,
            self.done.stamp,
            self.due.stamp,
            self.assignee.stamp,
            self.deleted.stamp,
        ]
        .into_iter()
    }
}

fn merge_map<R: Clone>(
    mine: &mut BTreeMap<RecordId, R>,
    theirs: &BTreeMap<RecordId, R>,
    merge: impl Fn(&mut R, &R),
) {
    for (id, rec) in theirs {
        match mine.get_mut(id) {
            Some(m) => merge(m, rec),
            None => {
                mine.insert(*id, rec.clone());
            }
        }
    }
}

/// All shared data of one household; every field is its own last-write-wins register.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Household {
    events: BTreeMap<RecordId, EventRec>,
    tasks: BTreeMap<RecordId, TaskRec>,
    names: [Lww<String>; 2],
}

impl Default for Household {
    fn default() -> Self {
        let zero = Stamp {
            wall_ms: 0,
            counter: 0,
            device: DeviceId(0),
        };
        Self {
            events: BTreeMap::new(),
            tasks: BTreeMap::new(),
            names: [Lww::new(String::new(), zero), Lww::new(String::new(), zero)],
        }
    }
}

impl Household {
    pub fn upsert_event(
        &mut self,
        clock: &mut Clock,
        now_ms: u64,
        id: RecordId,
        d: EventDraft,
    ) -> Result<(), ModelError> {
        if d.title.trim().is_empty() {
            return Err(ModelError::EmptyTitle);
        }
        if d.end_ms < d.start_ms {
            return Err(ModelError::EndBeforeStart);
        }
        let s = clock.tick(now_ms);
        match self.events.get_mut(&id) {
            None => {
                self.events.insert(id, EventRec::new(d, s));
            }
            Some(r) => {
                let changed = r.draft() != d;
                touch!(
                    r,
                    s,
                    title = d.title,
                    start_ms = d.start_ms,
                    end_ms = d.end_ms,
                    all_day = d.all_day,
                    zone = d.zone,
                    notes = d.notes,
                    location = d.location,
                    recurrence = d.recurrence
                );
                if changed || r.deleted.value {
                    r.deleted.set(false, s);
                }
            }
        }
        Ok(())
    }

    pub fn delete_event(&mut self, clock: &mut Clock, now_ms: u64, id: RecordId) {
        if let Some(r) = self.events.get_mut(&id) {
            r.deleted.set(true, clock.tick(now_ms));
        }
    }

    pub fn upsert_task(
        &mut self,
        clock: &mut Clock,
        now_ms: u64,
        id: RecordId,
        d: TaskDraft,
    ) -> Result<(), ModelError> {
        if d.title.trim().is_empty() {
            return Err(ModelError::EmptyTitle);
        }
        let s = clock.tick(now_ms);
        match self.tasks.get_mut(&id) {
            None => {
                self.tasks.insert(id, TaskRec::new(d, s));
            }
            Some(r) => {
                let changed = r.draft() != d;
                touch!(
                    r,
                    s,
                    title = d.title,
                    notes = d.notes,
                    done = d.done,
                    due = d.due,
                    assignee = d.assignee
                );
                if changed || r.deleted.value {
                    r.deleted.set(false, s);
                }
            }
        }
        Ok(())
    }

    pub fn delete_task(&mut self, clock: &mut Clock, now_ms: u64, id: RecordId) {
        if let Some(r) = self.tasks.get_mut(&id) {
            r.deleted.set(true, clock.tick(now_ms));
        }
    }

    /// The next unused record id for `device`: one past the largest sequence that device
    /// has ever used for an event or task, tombstones included. Different devices never
    /// choose the same id, so replicas can create records before syncing.
    pub fn next_record_id(&self, device: DeviceId) -> Result<RecordId, ModelError> {
        let max = self
            .events
            .keys()
            .chain(self.tasks.keys())
            .filter_map(|id| {
                id.device()
                    .filter(|allocator| *allocator == device)
                    .and(id.sequence())
            })
            .max()
            .unwrap_or(0);
        let sequence = max.checked_add(1).ok_or(ModelError::RecordIdsExhausted)?;
        RecordId::scoped(device, sequence).ok_or(ModelError::RecordIdsExhausted)
    }

    /// Live events, sorted by start time then id.
    pub fn live_events(&self) -> Vec<(RecordId, EventDraft)> {
        let mut v: Vec<_> = self
            .events
            .iter()
            .filter(|(_, r)| !r.deleted.value)
            .map(|(id, r)| (*id, r.draft()))
            .collect();
        v.sort_by_key(|(id, d)| (d.start_ms, *id));
        v
    }

    pub fn live_tasks(&self) -> Vec<(RecordId, TaskDraft)> {
        self.tasks
            .iter()
            .filter(|(_, r)| !r.deleted.value)
            .map(|(id, r)| (*id, r.draft()))
            .collect()
    }

    /// The live event with `id`, or `None` if it does not exist or was deleted.
    pub fn live_event(&self, id: RecordId) -> Option<EventDraft> {
        self.events
            .get(&id)
            .filter(|record| !record.deleted.value)
            .map(EventRec::draft)
    }

    /// The live task with `id`, or `None` if it does not exist or was deleted.
    pub fn live_task(&self, id: RecordId) -> Option<TaskDraft> {
        self.tasks
            .get(&id)
            .filter(|record| !record.deleted.value)
            .map(TaskRec::draft)
    }

    pub fn name(&self, who: Person) -> &str {
        &self.names[who as usize].value
    }

    pub fn set_name(&mut self, clock: &mut Clock, now_ms: u64, who: Person, name: String) {
        if self.names[who as usize].value != name {
            let s = clock.tick(now_ms);
            self.names[who as usize].set(name, s);
        }
    }

    /// Split this household into sync-sized pieces: one per non-empty half-year window
    /// of event start times, in ascending window order, followed by a final piece
    /// holding all tasks and names. There is always at least one piece, and merging all
    /// pieces with [`Household::merge`] restores the original household.
    pub fn sync_chunks(&self) -> Vec<Household> {
        let mut buckets: BTreeMap<i64, BTreeMap<RecordId, EventRec>> = BTreeMap::new();
        for (id, rec) in &self.events {
            let bucket = rec.start_ms.value.div_euclid(SYNC_WINDOW_MS);
            buckets.entry(bucket).or_default().insert(*id, rec.clone());
        }
        let mut chunks: Vec<Household> = buckets
            .into_values()
            .map(|events| Household {
                events,
                ..Household::default()
            })
            .collect();
        chunks.push(Household {
            tasks: self.tasks.clone(),
            names: self.names.clone(),
            ..Household::default()
        });
        chunks
    }

    pub fn merge(&mut self, other: &Household) {
        merge_map(&mut self.events, &other.events, EventRec::merge);
        merge_map(&mut self.tasks, &other.tasks, TaskRec::merge);
        for (a, b) in self.names.iter_mut().zip(&other.names) {
            a.merge(b);
        }
    }

    pub fn max_stamp(&self) -> Option<Stamp> {
        self.events
            .values()
            .flat_map(|r| r.stamps())
            .chain(self.tasks.values().flat_map(|r| r.stamps()))
            .chain(self.names.iter().map(|n| n.stamp))
            .max()
    }

    /// Errors when any stamp is more than `MAX_SKEW_MS` ahead of `now_ms`.
    pub fn check_skew(&self, now_ms: u64) -> Result<(), ClockError> {
        match self.max_stamp() {
            Some(stamp) if stamp.wall_ms > now_ms.saturating_add(MAX_SKEW_MS) => {
                Err(ClockError::TooFarAhead { stamp, now_ms })
            }
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_000_000;

    fn clock(d: u64) -> Clock {
        Clock::new(DeviceId(d), None)
    }

    fn ev(title: &str) -> EventDraft {
        EventDraft {
            title: title.into(),
            start_ms: 1000,
            end_ms: 2000,
            all_day: false,
            zone: "Europe/Lisbon".into(),
            notes: String::new(),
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

    #[test]
    fn empty_title_is_rejected() {
        let mut h = Household::default();
        let mut c = clock(1);
        assert_eq!(
            h.upsert_event(&mut c, NOW, RecordId(1), ev("  \t")),
            Err(ModelError::EmptyTitle)
        );
        assert_eq!(
            h.upsert_task(&mut c, NOW, RecordId(1), task("")),
            Err(ModelError::EmptyTitle)
        );
        assert_eq!(h, Household::default());
        assert_eq!(
            c.tick(NOW).counter,
            0,
            "rejected edit must not tick the clock"
        );
    }

    #[test]
    fn end_before_start_is_rejected() {
        let mut h = Household::default();
        let mut c = clock(1);
        let mut d = ev("x");
        d.end_ms = d.start_ms - 1;
        assert_eq!(
            h.upsert_event(&mut c, NOW, RecordId(1), d),
            Err(ModelError::EndBeforeStart)
        );
        assert!(h.live_events().is_empty());
    }

    #[test]
    fn edits_to_different_fields_both_survive_a_merge() {
        let mut a = Household::default();
        let mut ca = clock(1);
        a.upsert_event(&mut ca, NOW, RecordId(1), ev("Dinner"))
            .unwrap();
        let mut b = a.clone();
        let mut cb = clock(2);
        let mut da = ev("Late dinner");
        a.upsert_event(&mut ca, NOW + 10, RecordId(1), da.clone())
            .unwrap();
        let mut db = ev("Dinner");
        db.location = "Home".into();
        b.upsert_event(&mut cb, NOW + 20, RecordId(1), db).unwrap();
        let mut ab = a.clone();
        ab.merge(&b);
        let mut ba = b.clone();
        ba.merge(&a);
        assert_eq!(ab, ba);
        da.location = "Home".into();
        assert_eq!(ab.live_events(), vec![(RecordId(1), da)]);
    }

    #[test]
    fn merge_is_commutative_associative_idempotent() {
        let mut base = Household::default();
        let mut c0 = clock(9);
        base.upsert_event(&mut c0, NOW, RecordId(1), ev("e"))
            .unwrap();
        let (mut x, mut y, mut z) = (base.clone(), base.clone(), base.clone());
        let (mut cx, mut cy, mut cz) = (clock(1), clock(2), clock(3));
        x.upsert_event(&mut cx, NOW + 1, RecordId(1), ev("ex"))
            .unwrap();
        x.upsert_task(&mut cx, NOW + 2, RecordId(7), task("tx"))
            .unwrap();
        y.upsert_event(&mut cy, NOW + 1, RecordId(1), ev("ey"))
            .unwrap();
        y.delete_event(&mut cy, NOW + 3, RecordId(1));
        z.upsert_task(&mut cz, NOW + 1, RecordId(8), task("tz"))
            .unwrap();
        z.set_name(&mut cz, NOW + 1, Person::A, "Ana".into());
        let m = |p: &Household, q: &Household| {
            let mut r = p.clone();
            r.merge(q);
            r
        };
        assert_eq!(m(&x, &y), m(&y, &x));
        assert_eq!(m(&m(&x, &y), &z), m(&x, &m(&y, &z)));
        assert_eq!(m(&m(&x, &y), &z), m(&m(&z, &x), &y));
        assert_eq!(m(&x, &x), x);
        let all = m(&m(&x, &y), &z);
        assert_eq!(m(&all, &all), all);
        assert_eq!(all.live_tasks().len(), 2);
    }

    #[test]
    fn delete_then_later_edit_resurrects() {
        let mut h = Household::default();
        let mut c = clock(1);
        h.upsert_event(&mut c, NOW, RecordId(1), ev("a")).unwrap();
        h.delete_event(&mut c, NOW + 1, RecordId(1));
        assert!(h.live_events().is_empty());
        h.upsert_event(&mut c, NOW + 2, RecordId(1), ev("a"))
            .unwrap();
        assert_eq!(h.live_events().len(), 1);
    }

    #[test]
    fn edit_then_later_delete_hides() {
        let mut a = Household::default();
        let mut ca = clock(1);
        a.upsert_task(&mut ca, NOW, RecordId(1), task("t")).unwrap();
        let mut b = a.clone();
        let mut cb = clock(2);
        let mut d = task("t");
        d.done = true;
        b.upsert_task(&mut cb, NOW + 1, RecordId(1), d).unwrap();
        a.delete_task(&mut ca, NOW + 2, RecordId(1));
        let mut ab = a.clone();
        ab.merge(&b);
        let mut ba = b.clone();
        ba.merge(&a);
        assert_eq!(ab, ba);
        assert!(ab.live_tasks().is_empty());
    }

    #[test]
    fn noop_resave_does_not_undo_a_concurrent_delete() {
        let mut a = Household::default();
        let mut ca = clock(1);
        a.upsert_event(&mut ca, NOW, RecordId(1), ev("e")).unwrap();
        let mut b = a.clone();
        let mut cb = clock(2);
        a.delete_event(&mut ca, NOW + 1, RecordId(1));
        b.upsert_event(&mut cb, NOW + 5, RecordId(1), ev("e"))
            .unwrap();
        let mut ab = a.clone();
        ab.merge(&b);
        let mut ba = b.clone();
        ba.merge(&a);
        assert_eq!(ab, ba);
        assert!(ab.live_events().is_empty());
    }

    #[test]
    fn real_edit_after_unseen_delete_resurrects() {
        let mut a = Household::default();
        let mut ca = clock(1);
        a.upsert_event(&mut ca, NOW, RecordId(1), ev("e")).unwrap();
        let mut b = a.clone();
        let mut cb = clock(2);
        a.delete_event(&mut ca, NOW + 20, RecordId(1));
        b.upsert_event(&mut cb, NOW + 30, RecordId(1), ev("B title"))
            .unwrap();
        let mut ab = a.clone();
        ab.merge(&b);
        let mut ba = b.clone();
        ba.merge(&a);
        assert_eq!(ab, ba);
        let live = ab.live_events();
        assert_eq!(live.len(), 1);
        assert_eq!(live[0].1.title, "B title");
    }

    #[test]
    fn delete_then_later_edit_on_other_replica_resurrects() {
        let mut a = Household::default();
        let mut ca = clock(1);
        a.upsert_task(&mut ca, NOW, RecordId(1), task("t")).unwrap();
        let mut b = a.clone();
        let mut cb = clock(2);
        a.delete_task(&mut ca, NOW + 1, RecordId(1));
        let mut d = task("t");
        d.done = true;
        // B has seen the delete (a blind edit never stamps `deleted`), then edits later.
        b.merge(&a);
        cb.observe(a.max_stamp().unwrap(), NOW).unwrap();
        b.upsert_task(&mut cb, NOW + 5, RecordId(1), d).unwrap();
        let mut ab = a.clone();
        ab.merge(&b);
        let mut ba = b.clone();
        ba.merge(&a);
        assert_eq!(ab, ba);
        assert_eq!(ab.live_tasks().len(), 1);
    }

    #[test]
    fn next_record_id_is_device_scoped_and_never_reuses_tombstones() {
        let h = Household::default();
        let mut c = clock(1);
        let first = h.next_record_id(DeviceId(1)).unwrap();
        assert_eq!(first, h.next_record_id(DeviceId(1)).unwrap());

        let mut h = Household::default();
        h.upsert_event(&mut c, NOW, first, ev("e")).unwrap();
        let second = h.next_record_id(DeviceId(1)).unwrap();
        assert_ne!(second, first);
        h.upsert_task(&mut c, NOW, second, task("t")).unwrap();
        let third = h.next_record_id(DeviceId(1)).unwrap();
        assert_ne!(third, second);
        h.delete_task(&mut c, NOW + 1, second);
        assert_eq!(
            h.next_record_id(DeviceId(1)).unwrap(),
            third,
            "tombstoned ids are never reused"
        );
        assert_ne!(
            third,
            h.next_record_id(DeviceId(2)).unwrap(),
            "devices allocate from separate namespaces"
        );
    }

    #[test]
    fn two_replicas_creating_records_before_syncing_keep_both() {
        let mut a = Household::default();
        let mut b = Household::default();
        let mut ca = clock(1);
        let mut cb = clock(2);
        let id_a = a.next_record_id(DeviceId(1)).unwrap();
        let id_b = b.next_record_id(DeviceId(2)).unwrap();
        assert_ne!(id_a, id_b);
        a.upsert_event(&mut ca, NOW, id_a, ev("from A")).unwrap();
        b.upsert_event(&mut cb, NOW, id_b, ev("from B")).unwrap();

        let mut ab = a.clone();
        ab.merge(&b);
        let mut ba = b.clone();
        ba.merge(&a);
        assert_eq!(ab, ba);
        let mut titles: Vec<String> = ab
            .live_events()
            .into_iter()
            .map(|(_, draft)| draft.title)
            .collect();
        titles.sort();
        assert_eq!(titles, vec!["from A", "from B"]);
    }

    #[test]
    fn device_scoped_ids_round_trip_json_and_do_not_collide_with_legacy_ids() {
        let mut h = Household::default();
        let mut c = clock(1);
        h.upsert_event(&mut c, NOW, RecordId(1), ev("legacy"))
            .unwrap();
        let scoped = h.next_record_id(DeviceId(u64::MAX)).unwrap();
        h.upsert_event(&mut c, NOW, scoped, ev("scoped")).unwrap();
        let json = serde_json::to_string(&h).unwrap();
        assert_eq!(serde_json::from_str::<Household>(&json).unwrap(), h);

        let legacy_json = r#"{"events":{"1":{"title":{"value":"old","stamp":{"wall_ms":1,"counter":0,"device":0}},"start_ms":{"value":0,"stamp":{"wall_ms":1,"counter":0,"device":0}},"end_ms":{"value":0,"stamp":{"wall_ms":1,"counter":0,"device":0}},"all_day":{"value":false,"stamp":{"wall_ms":1,"counter":0,"device":0}},"zone":{"value":"UTC","stamp":{"wall_ms":1,"counter":0,"device":0}},"notes":{"value":"","stamp":{"wall_ms":1,"counter":0,"device":0}},"location":{"value":"","stamp":{"wall_ms":1,"counter":0,"device":0}},"recurrence":{"value":null,"stamp":{"wall_ms":1,"counter":0,"device":0}},"deleted":{"value":false,"stamp":{"wall_ms":1,"counter":0,"device":0}}}},"tasks":{},"names":[{"value":"","stamp":{"wall_ms":0,"counter":0,"device":0}},{"value":"","stamp":{"wall_ms":0,"counter":0,"device":0}}]}"#;
        let loaded: Household = serde_json::from_str(legacy_json).unwrap();
        assert_eq!(loaded.live_events()[0].0, RecordId(1));
    }

    #[test]
    fn live_lookup_returns_only_undeleted_records() {
        let mut h = Household::default();
        let mut c = clock(1);
        h.upsert_event(&mut c, NOW, RecordId(1), ev("event"))
            .unwrap();
        h.upsert_task(&mut c, NOW, RecordId(2), task("task"))
            .unwrap();
        assert_eq!(h.live_event(RecordId(1)).unwrap().title, "event");
        assert_eq!(h.live_task(RecordId(2)).unwrap().title, "task");
        assert!(h.live_event(RecordId(2)).is_none());
        assert!(h.live_task(RecordId(1)).is_none());
        h.delete_event(&mut c, NOW + 1, RecordId(1));
        h.delete_task(&mut c, NOW + 2, RecordId(2));
        assert!(h.live_event(RecordId(1)).is_none());
        assert!(h.live_task(RecordId(2)).is_none());
    }

    #[test]
    fn json_round_trip_equals() {
        let mut h = Household::default();
        let mut c = clock(1);
        let mut e = ev("a");
        e.recurrence = Some(Recurrence {
            freq: crate::recurrence::Frequency::Weekly,
            until_ms: Some(5_000),
        });
        h.upsert_event(&mut c, NOW, RecordId(42), e).unwrap();
        h.upsert_task(&mut c, NOW, RecordId(u128::from(u64::MAX)), task("t"))
            .unwrap();
        h.set_name(&mut c, NOW, Person::B, "Bo".into());
        let json = serde_json::to_string(&h).unwrap();
        assert_eq!(serde_json::from_str::<Household>(&json).unwrap(), h);
    }

    #[test]
    fn recurrence_survives_json_and_merges() {
        let rule = Recurrence {
            freq: crate::recurrence::Frequency::Weekly,
            until_ms: Some(5_000),
        };
        let mut a = Household::default();
        let mut ca = clock(1);
        let mut e = ev("a");
        e.recurrence = Some(rule);
        a.upsert_event(&mut ca, NOW, RecordId(1), e).unwrap();
        let json = serde_json::to_string(&a).unwrap();
        let back: Household = serde_json::from_str(&json).unwrap();
        assert_eq!(back.live_events()[0].1.recurrence, Some(rule));
        let mut b = Household::default();
        b.merge(&back);
        assert_eq!(b.live_events()[0].1.recurrence, Some(rule));
    }

    #[test]
    fn check_skew_rejects_a_year_ahead_replica() {
        let mut far = Household::default();
        let mut c = clock(2);
        let year = 365 * 86_400_000;
        far.upsert_task(&mut c, NOW + year, RecordId(1), task("t"))
            .unwrap();
        assert!(matches!(
            far.check_skew(NOW),
            Err(ClockError::TooFarAhead { .. })
        ));
        assert!(far.check_skew(NOW + year).is_ok());
        assert!(Household::default().check_skew(0).is_ok());
        assert!(far.max_stamp().is_some());
    }

    #[test]
    fn sync_chunks_keeps_events_in_their_half_year_buckets() {
        const HALF_YEAR_MS: i64 = 183 * 24 * 60 * 60 * 1000;
        let mut h = Household::default();
        let mut c = clock(1);
        let mut early = ev("early");
        early.start_ms = 1_000;
        early.end_ms = 2_000;
        let mut late = ev("late in the same window");
        late.start_ms = HALF_YEAR_MS - 1_000;
        late.end_ms = HALF_YEAR_MS - 500;
        let mut next = ev("next half year");
        next.start_ms = HALF_YEAR_MS + 1_000;
        next.end_ms = HALF_YEAR_MS + 2_000;
        h.upsert_event(&mut c, NOW, RecordId(1), early).unwrap();
        h.upsert_event(&mut c, NOW, RecordId(2), late).unwrap();
        h.upsert_event(&mut c, NOW, RecordId(3), next).unwrap();
        h.upsert_task(&mut c, NOW, RecordId(10), task("buy milk"))
            .unwrap();
        h.set_name(&mut c, NOW, Person::A, "Ana".into());
        h.set_name(&mut c, NOW, Person::B, "Bo".into());

        let chunks = h.sync_chunks();
        assert_eq!(chunks.len(), 3, "two event buckets plus the final chunk");
        let ids = |chunk: &Household| -> Vec<RecordId> {
            chunk.live_events().into_iter().map(|(id, _)| id).collect()
        };
        assert_eq!(ids(&chunks[0]), vec![RecordId(1), RecordId(2)]);
        assert_eq!(ids(&chunks[1]), vec![RecordId(3)]);
        assert!(chunks[0].live_tasks().is_empty());
        assert!(chunks[1].live_tasks().is_empty());
        assert!(chunks[2].live_events().is_empty());
        assert_eq!(chunks[2].live_tasks().len(), 1);
        assert_eq!(chunks[2].name(Person::A), "Ana");
        assert_eq!(chunks[2].name(Person::B), "Bo");
    }

    #[test]
    fn merging_sync_chunks_restores_the_household() {
        const HALF_YEAR_MS: i64 = 183 * 24 * 60 * 60 * 1000;
        let mut h = Household::default();
        let mut c = clock(1);
        for (index, bucket) in [0i64, 1, 3, 5].into_iter().enumerate() {
            let mut d = ev(&format!("event {index}"));
            d.start_ms = bucket * HALF_YEAR_MS + 100;
            d.end_ms = d.start_ms + 1_000;
            h.upsert_event(&mut c, NOW, RecordId(index as u128 + 1), d)
                .unwrap();
        }
        let mut deleted = ev("deleted");
        deleted.start_ms = 2 * HALF_YEAR_MS + 100;
        deleted.end_ms = deleted.start_ms + 1_000;
        h.upsert_event(&mut c, NOW, RecordId(9), deleted).unwrap();
        h.delete_event(&mut c, NOW + 1, RecordId(9));
        h.upsert_task(&mut c, NOW, RecordId(20), task("buy milk"))
            .unwrap();
        h.set_name(&mut c, NOW, Person::A, "Ana".into());
        h.set_name(&mut c, NOW, Person::B, "Bo".into());

        let chunks = h.sync_chunks();
        assert_eq!(chunks.len(), 6, "five event buckets plus the final chunk");
        let mut restored = Household::default();
        for chunk in &chunks {
            restored.merge(chunk);
        }
        assert_eq!(restored, h);

        let empty = Household::default().sync_chunks();
        assert_eq!(empty.len(), 1);
        assert_eq!(empty[0], Household::default());
    }
}
