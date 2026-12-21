// SPDX-License-Identifier: GPL-3.0-or-later
//! The app's sync client: turns the saved pairing into one encrypted exchange with the hub and
//! maps every failure to a short line for the status bar.

use std::fmt;
use std::time::Duration;

use nest_core::{Household, Settings};
use nest_sync::SyncError;

/// How long one sync may take before it is reported as unreachable.
pub const SYNC_TIMEOUT: Duration = Duration::from_secs(3);

/// Why a sync attempt did not produce a merged household.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncFailure {
    /// The hub could not be reached, timed out, or spoke the wrong protocol.
    Unreachable,
    /// The hub or its reply is more than 24 hours ahead of this device.
    ClockOff,
    /// The pairing key is not valid hex, or the hub rejected it.
    WrongKey,
    /// No hub address or pairing key is saved yet.
    NotPaired,
}

impl fmt::Display for SyncFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SyncFailure::Unreachable => write!(f, "Cannot reach home hub"),
            SyncFailure::ClockOff => write!(f, "Clock is far off"),
            SyncFailure::WrongKey => write!(f, "Wrong key"),
            SyncFailure::NotPaired => write!(f, "Not paired yet"),
        }
    }
}

/// Decodes the 64-character hex pairing key, ignoring surrounding whitespace.
pub fn decode_key_hex(text: &str) -> Option<[u8; 32]> {
    let text = text.trim();
    if text.len() != 64 {
        return None;
    }
    let mut key = [0u8; 32];
    for (index, pair) in text.as_bytes().as_chunks::<2>().0.iter().enumerate() {
        key[index] = (hex_digit(pair[0])? << 4) | hex_digit(pair[1])?;
    }
    Some(key)
}

fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// Fetches the hub's merged household, or the short reason the attempt failed.
pub fn fetch(
    household: &Household,
    settings: &Settings,
    now_ms: u64,
    timeout: Duration,
) -> Result<Household, SyncFailure> {
    if settings.hub_addr.trim().is_empty() || settings.key_hex.trim().is_empty() {
        return Err(SyncFailure::NotPaired);
    }
    let key = decode_key_hex(&settings.key_hex).ok_or(SyncFailure::WrongKey)?;
    let merged = nest_sync::request(settings.hub_addr.trim(), &key, household, timeout)
        .map_err(map_sync_error)?;
    merged
        .check_skew(now_ms)
        .map_err(|_| SyncFailure::ClockOff)?;
    Ok(merged)
}

fn map_sync_error(error: SyncError) -> SyncFailure {
    match error {
        SyncError::Crypto => SyncFailure::WrongKey,
        SyncError::Io(_) | SyncError::Timeout | SyncError::Protocol(_) => SyncFailure::Unreachable,
        SyncError::Rejected(reason) => {
            let reason = reason.to_lowercase();
            if reason.contains("clock") || reason.contains("skew") || reason.contains("ahead") {
                SyncFailure::ClockOff
            } else {
                SyncFailure::Unreachable
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nest_core::Household;
    use nest_core::clock::DeviceId;
    use nest_core::model::Person;

    fn paired_settings(hub_addr: &str, key_hex: &str) -> Settings {
        Settings {
            device: DeviceId(1),
            me: Person::A,
            hub_addr: hub_addr.into(),
            key_hex: key_hex.into(),
            last_sync_ms: None,
            last_stamp: None,
            reminders: std::collections::BTreeMap::new(),
        }
    }

    #[test]
    fn hex_key_decodes_lowercase_uppercase_and_trimmed() {
        let key: [u8; 32] = std::array::from_fn(|i| (i as u8) * 7 + 1);
        let hex: String = key.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(decode_key_hex(&hex), Some(key));
        assert_eq!(decode_key_hex(&format!("  {hex}\n")), Some(key));
        assert_eq!(decode_key_hex(&hex.to_uppercase()), Some(key));
        assert_eq!(
            decode_key_hex(&"aa".repeat(32)),
            Some([0xaa; 32]),
            "the test hub's key must round-trip"
        );
    }

    #[test]
    fn hex_key_rejects_wrong_length_and_non_hex() {
        assert_eq!(decode_key_hex(""), None);
        assert_eq!(decode_key_hex(&"a".repeat(63)), None);
        assert_eq!(decode_key_hex(&"a".repeat(65)), None);
        assert_eq!(decode_key_hex(&"z".repeat(64)), None);
        assert_eq!(decode_key_hex(&format!("{}g", "a".repeat(63))), None);
        assert_eq!(decode_key_hex(&format!("{} ", "a".repeat(63))), None);
    }

    #[test]
    fn failures_display_the_status_bar_text() {
        assert_eq!(
            SyncFailure::Unreachable.to_string(),
            "Cannot reach home hub"
        );
        assert_eq!(SyncFailure::ClockOff.to_string(), "Clock is far off");
        assert_eq!(SyncFailure::WrongKey.to_string(), "Wrong key");
        assert_eq!(SyncFailure::NotPaired.to_string(), "Not paired yet");
    }

    #[test]
    fn rejected_reasons_about_the_clock_map_to_clock_off() {
        for reason in [
            "client clock is 14 months ahead",
            "skew too large",
            "the client is AHEAD",
        ] {
            assert_eq!(
                map_sync_error(SyncError::Rejected(reason.into())),
                SyncFailure::ClockOff,
                "reason {reason:?}"
            );
        }
        for reason in ["unknown household", "bad request"] {
            assert_eq!(
                map_sync_error(SyncError::Rejected(reason.into())),
                SyncFailure::Unreachable,
                "reason {reason:?}"
            );
        }
        assert_eq!(map_sync_error(SyncError::Crypto), SyncFailure::WrongKey);
        assert_eq!(map_sync_error(SyncError::Timeout), SyncFailure::Unreachable);
        assert_eq!(
            map_sync_error(SyncError::Protocol("bad frame".into())),
            SyncFailure::Unreachable
        );
    }

    #[test]
    fn fetch_without_pairing_reports_not_paired() {
        let empty = paired_settings("", "");
        assert_eq!(
            fetch(&Household::default(), &empty, 0, SYNC_TIMEOUT),
            Err(SyncFailure::NotPaired)
        );
        let blank = paired_settings("  ", "\n");
        assert_eq!(
            fetch(&Household::default(), &blank, 0, SYNC_TIMEOUT),
            Err(SyncFailure::NotPaired)
        );
        let missing_key = paired_settings("127.0.0.1:1", "");
        assert_eq!(
            fetch(&Household::default(), &missing_key, 0, SYNC_TIMEOUT),
            Err(SyncFailure::NotPaired)
        );
        let missing_addr = paired_settings("", &"aa".repeat(32));
        assert_eq!(
            fetch(&Household::default(), &missing_addr, 0, SYNC_TIMEOUT),
            Err(SyncFailure::NotPaired)
        );
    }

    #[test]
    fn fetch_with_a_malformed_key_reports_wrong_key() {
        let settings = paired_settings("127.0.0.1:1", &"zz".repeat(32));
        assert_eq!(
            fetch(&Household::default(), &settings, 0, SYNC_TIMEOUT),
            Err(SyncFailure::WrongKey)
        );
    }

    #[test]
    fn timeout_is_three_seconds() {
        assert_eq!(SYNC_TIMEOUT, Duration::from_secs(3));
    }
}
