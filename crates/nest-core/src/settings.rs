// SPDX-License-Identifier: GPL-3.0-or-later
//! Per-device settings, stored beside (not inside) the shared household.

use crate::clock::{DeviceId, Stamp};
use crate::model::Person;
use crate::model::RecordId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReminderOffset {
    Disabled,
    AtStart,
    Minutes5,
    Minutes15,
    Hour1,
    Day1,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    /// This device's id, random and created on first run.
    pub device: DeviceId,
    /// Which of the two people uses this device.
    #[serde(default = "default_me")]
    pub me: Person,
    #[serde(default)]
    pub hub_addr: String,
    #[serde(default)]
    pub key_hex: String,
    #[serde(default)]
    pub last_sync_ms: Option<u64>,
    #[serde(default)]
    pub last_stamp: Option<Stamp>,
    #[serde(default)]
    pub reminders: BTreeMap<RecordId, ReminderOffset>,
}

fn default_me() -> Person {
    Person::A
}

impl Settings {
    /// Settings for a device that has never run: random id, person A, not paired, never synced.
    pub fn first_run() -> Self {
        let mut bytes = [0u8; 8];
        getrandom::fill(&mut bytes).expect("operating system random source unavailable");
        Self {
            device: DeviceId(u64::from_le_bytes(bytes)),
            me: Person::A,
            hub_addr: String::new(),
            key_hex: String::new(),
            last_sync_ms: None,
            last_stamp: None,
            reminders: BTreeMap::new(),
        }
    }

    pub fn reminder(&self, id: RecordId) -> Option<ReminderOffset> {
        self.reminders.get(&id).copied()
    }

    pub fn set_reminder(&mut self, id: RecordId, reminder: ReminderOffset) {
        self.reminders.insert(id, reminder);
    }

    pub fn remove_reminder(&mut self, id: RecordId) {
        self.reminders.remove(&id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::RecordId;

    #[test]
    fn first_run_has_no_reminders() {
        assert!(Settings::first_run().reminders.is_empty());
    }

    #[test]
    fn legacy_settings_without_reminders_load_empty() {
        let json = r#"{
            "device": 7,
            "me": "A",
            "hub_addr": "",
            "key_hex": "",
            "last_sync_ms": null,
            "last_stamp": null
        }"#;

        let settings: Settings = serde_json::from_str(json).unwrap();

        assert!(settings.reminders.is_empty());
    }

    #[test]
    fn reminder_offsets_and_record_ids_round_trip() {
        let mut settings = Settings::first_run();
        let id = RecordId(42);
        settings.reminders.insert(id, ReminderOffset::Disabled);
        settings
            .reminders
            .insert(RecordId(43), ReminderOffset::AtStart);
        settings
            .reminders
            .insert(RecordId(44), ReminderOffset::Minutes5);
        settings
            .reminders
            .insert(RecordId(45), ReminderOffset::Minutes15);
        settings
            .reminders
            .insert(RecordId(46), ReminderOffset::Hour1);
        settings
            .reminders
            .insert(RecordId(47), ReminderOffset::Day1);

        let round_trip: Settings =
            serde_json::from_slice(&serde_json::to_vec(&settings).unwrap()).unwrap();

        assert_eq!(round_trip.reminders, settings.reminders);
    }

    #[test]
    fn reminder_crud_replaces_and_removes_deterministically() {
        let mut settings = Settings::first_run();
        let id = RecordId(42);

        settings.set_reminder(id, ReminderOffset::Minutes15);
        assert_eq!(settings.reminder(id), Some(ReminderOffset::Minutes15));

        settings.set_reminder(id, ReminderOffset::Hour1);
        assert_eq!(settings.reminder(id), Some(ReminderOffset::Hour1));

        settings.remove_reminder(id);
        assert_eq!(settings.reminder(id), None);
        assert!(settings.reminders.is_empty());
    }
}
