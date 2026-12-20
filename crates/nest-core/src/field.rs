// SPDX-License-Identifier: GPL-3.0-or-later
//! Last-write-wins register: the higher stamp wins, so merges commute and are idempotent.

use crate::clock::Stamp;
use serde::{Deserialize, Serialize};

/// A value tagged with the stamp of the write that produced it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Lww<T> {
    pub value: T,
    pub stamp: Stamp,
}

impl<T: Clone + PartialEq> Lww<T> {
    pub fn new(value: T, stamp: Stamp) -> Self {
        Self { value, stamp }
    }

    /// Applies the write only if `stamp` is strictly greater than the current one.
    pub fn set(&mut self, value: T, stamp: Stamp) {
        if stamp > self.stamp {
            self.value = value;
            self.stamp = stamp;
        }
    }

    /// Takes `other` if its stamp is strictly greater; returns true if `self` changed.
    pub fn merge(&mut self, other: &Lww<T>) -> bool {
        if other.stamp > self.stamp {
            self.value = other.value.clone();
            self.stamp = other.stamp;
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::DeviceId;

    fn st(wall_ms: u64, device: u64) -> Stamp {
        Stamp {
            wall_ms,
            counter: 0,
            device: DeviceId(device),
        }
    }

    #[test]
    fn higher_stamp_wins_either_way_round() {
        let a = Lww::new("a", st(1, 1));
        let b = Lww::new("b", st(2, 2));
        let mut ab = a.clone();
        assert!(ab.merge(&b));
        let mut ba = b.clone();
        assert!(!ba.merge(&a));
        assert_eq!(ab, ba);
        assert_eq!(ab.value, "b");
    }

    #[test]
    fn merge_is_idempotent() {
        let mut a = Lww::new(1, st(1, 1));
        let b = Lww::new(2, st(2, 2));
        assert!(a.merge(&b));
        let once = a.clone();
        assert!(!a.merge(&b));
        assert_eq!(a, once);
    }

    #[test]
    fn equal_stamps_keep_existing_value() {
        let mut a = Lww::new("mine", st(5, 1));
        let other = Lww::new("theirs", st(5, 1));
        assert!(!a.merge(&other));
        assert_eq!(a.value, "mine");
        a.set("later", st(5, 1));
        assert_eq!(a.value, "mine");
    }

    #[test]
    fn set_applies_only_newer_stamps() {
        let mut a = Lww::new(1, st(5, 1));
        a.set(2, st(4, 1));
        assert_eq!(a.value, 1);
        a.set(3, st(6, 1));
        assert_eq!((a.value, a.stamp), (3, st(6, 1)));
    }

    #[test]
    fn serde_round_trips() {
        let a = Lww::new("x".to_string(), st(9, 3));
        let json = serde_json::to_string(&a).unwrap();
        assert_eq!(serde_json::from_str::<Lww<String>>(&json).unwrap(), a);
    }
}
