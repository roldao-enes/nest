// SPDX-License-Identifier: GPL-3.0-or-later
//! Hybrid logical clock: stamps that are totally ordered and survive wall-clock regressions.

use serde::{Deserialize, Serialize};

/// Identifies one device in the household.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct DeviceId(pub u64);

/// A hybrid-logical-clock timestamp; ordering is wall time, then counter, then device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Stamp {
    pub wall_ms: u64,
    pub counter: u32,
    pub device: DeviceId,
}

/// Remote stamps further than this ahead of local time (24h) are rejected.
pub const MAX_SKEW_MS: u64 = 86_400_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ClockError {
    #[error("stamp {stamp:?} is too far ahead of local time {now_ms}")]
    TooFarAhead { stamp: Stamp, now_ms: u64 },
}

/// Issues strictly increasing stamps for one device.
#[derive(Debug, Clone)]
pub struct Clock {
    last: Stamp,
}

impl Clock {
    /// Creates a clock for `device`; a persisted `last` stamp is kept but its device is replaced by `device`.
    pub fn new(device: DeviceId, last: Option<Stamp>) -> Self {
        let last = match last {
            Some(s) => Stamp { device, ..s },
            None => Stamp {
                wall_ms: 0,
                counter: 0,
                device,
            },
        };
        Self { last }
    }

    /// Issues the next stamp, strictly greater than every stamp issued or observed so far.
    pub fn tick(&mut self, now_ms: u64) -> Stamp {
        let device = self.last.device;
        let wall_ms = now_ms.max(self.last.wall_ms);
        let (wall_ms, counter) = if wall_ms != self.last.wall_ms {
            (wall_ms, 0)
        } else if let Some(c) = self.last.counter.checked_add(1) {
            (wall_ms, c)
        } else {
            // Counter exhausted: move to the next millisecond instead of repeating a stamp.
            (wall_ms.saturating_add(1), 0)
        };
        self.last = Stamp {
            wall_ms,
            counter,
            device,
        };
        self.last
    }

    /// Fold in a stamp seen from another device so later ticks sort after it.
    pub fn observe(&mut self, remote: Stamp, now_ms: u64) -> Result<(), ClockError> {
        if remote.wall_ms > now_ms.saturating_add(MAX_SKEW_MS) {
            return Err(ClockError::TooFarAhead {
                stamp: remote,
                now_ms,
            });
        }
        if (remote.wall_ms, remote.counter) > (self.last.wall_ms, self.last.counter) {
            self.last = Stamp {
                wall_ms: remote.wall_ms,
                counter: remote.counter,
                device: self.last.device,
            };
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const D: DeviceId = DeviceId(1);

    #[test]
    fn tick_is_strictly_increasing_even_if_wall_clock_goes_backwards() {
        let mut c = Clock::new(D, None);
        let a = c.tick(5000);
        let b = c.tick(4000);
        let d = c.tick(4000);
        assert!(a < b && b < d);
    }

    #[test]
    fn same_millisecond_bumps_counter() {
        let mut c = Clock::new(D, None);
        assert_eq!(c.tick(1000).counter, 0);
        assert_eq!(c.tick(1000).counter, 1);
    }

    #[test]
    fn observe_remote_ahead_makes_next_tick_larger() {
        let mut c = Clock::new(D, None);
        let remote = Stamp {
            wall_ms: 9000,
            counter: 3,
            device: DeviceId(2),
        };
        c.observe(remote, 1000).unwrap();
        assert!(c.tick(1000) > remote);
    }

    #[test]
    fn observe_rejects_stamp_more_than_24h_ahead() {
        let mut c = Clock::new(D, None);
        let before = c.tick(1000);
        let remote = Stamp {
            wall_ms: 1000 + MAX_SKEW_MS + 1,
            counter: 0,
            device: DeviceId(2),
        };
        let err = c.observe(remote, 1000).unwrap_err();
        assert_eq!(
            err,
            ClockError::TooFarAhead {
                stamp: remote,
                now_ms: 1000
            }
        );
        let after = c.tick(1000);
        assert_eq!((after.wall_ms, after.counter), (1000, before.counter + 1));
    }

    #[test]
    fn tick_after_counter_overflow_is_still_strictly_increasing() {
        let mut c = Clock::new(
            D,
            Some(Stamp {
                wall_ms: 1000,
                counter: u32::MAX,
                device: D,
            }),
        );
        let a = c.tick(1000);
        assert!(
            a > Stamp {
                wall_ms: 1000,
                counter: u32::MAX,
                device: D
            }
        );
        assert_eq!((a.wall_ms, a.counter), (1001, 0));
        let mut c = Clock::new(D, None);
        let remote = Stamp {
            wall_ms: 2000,
            counter: u32::MAX,
            device: DeviceId(2),
        };
        c.observe(remote, 1000).unwrap();
        let b = c.tick(1000);
        assert!(b > remote);
        assert!(c.tick(1000) > b);
    }

    #[test]
    fn observe_accepts_remote_exactly_at_the_skew_limit() {
        let mut c = Clock::new(D, None);
        let remote = Stamp {
            wall_ms: 1000 + MAX_SKEW_MS,
            counter: 0,
            device: DeviceId(2),
        };
        assert!(c.observe(remote, 1000).is_ok());
    }

    #[test]
    fn new_with_persisted_last_continues_past_it() {
        let last = Stamp {
            wall_ms: 5000,
            counter: 2,
            device: DeviceId(9),
        };
        let mut c = Clock::new(D, Some(last));
        let s = c.tick(1000);
        assert!(s > last);
        assert_eq!(s.device, D);
    }
}
