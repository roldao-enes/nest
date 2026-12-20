// SPDX-License-Identifier: GPL-3.0-or-later
//! The shared household data: events and tasks as per-field last-write-wins records.

use crate::clock::{Clock, ClockError, DeviceId, MAX_SKEW_MS, Stamp};
use crate::field::Lww;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub use crate::recurrence::Recurrence;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct RecordId(pub u64);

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

    pub fn name(&self, who: Person) -> &str {
        &self.names[who as usize].value
    }

    pub fn set_name(&mut self, clock: &mut Clock, now_ms: u64, who: Person, name: String) {
        if self.names[who as usize].value != name {
            let s = clock.tick(now_ms);
            self.names[who as usize].set(name, s);
        }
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
    fn json_round_trip_equals() {
        let mut h = Household::default();
        let mut c = clock(1);
        let mut e = ev("a");
        e.recurrence = Some(Recurrence {
            freq: crate::recurrence::Frequency::Weekly,
            until_ms: Some(5_000),
        });
        h.upsert_event(&mut c, NOW, RecordId(42), e).unwrap();
        h.upsert_task(&mut c, NOW, RecordId(u64::MAX), task("t"))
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
}
