// SPDX-License-Identifier: GPL-3.0-or-later
//! Per-device settings, stored beside (not inside) the shared household.

use crate::clock::{DeviceId, Stamp};
use crate::model::Person;
use serde::{Deserialize, Serialize};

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
        }
    }
}
