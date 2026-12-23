// SPDX-License-Identifier: GPL-3.0-or-later
//! The sync hub's logic, kept out of the binary so integration tests can drive it directly.
//!
//! The hub is just another replica: for each authenticated client it checks the client's
//! clock skew, merges the client's household into its own, saves it, and replies with the
//! merged household.

pub mod web;

use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use nest_core::{Household, Store};
use nest_sync::{SyncError, serve_one};

/// The command line help text, shown alongside argument errors.
pub const USAGE: &str = "usage: nest-hub --listen <addr> --data-dir <dir> --key-file <file>\n       \
     nest-hub --listen <addr> --data-dir <dir> --key-file <file> --web-listen <addr> --web-root <dir>\n       \
     nest-hub --new-key";

/// Optional same-origin HTTP serving configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebConfig {
    /// The address the HTTP server binds to.
    pub listen: String,
    /// The directory whose files are served at `/`.
    pub root: PathBuf,
}

/// What the command line asked the hub to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Print a fresh 64-character hex pairing key and exit.
    NewKey,
    /// Serve sync requests.
    Serve {
        listen: String,
        data_dir: PathBuf,
        key_file: PathBuf,
        web: Option<WebConfig>,
    },
}

/// Parse the arguments after the binary name.
pub fn parse_args<I>(args: I) -> Result<Command, String>
where
    I: IntoIterator<Item = String>,
{
    let args: Vec<String> = args.into_iter().collect();
    if args.is_empty() {
        return Err(USAGE.into());
    }
    if args.iter().any(|arg| arg == "--new-key") {
        if args.len() == 1 {
            return Ok(Command::NewKey);
        }
        return Err(format!(
            "--new-key cannot be combined with other arguments\n{USAGE}"
        ));
    }

    let mut listen = None;
    let mut data_dir = None;
    let mut key_file = None;
    let mut web_listen = None;
    let mut web_root = None;
    let mut args = args.into_iter();
    while let Some(flag) = args.next() {
        let slot = match flag.as_str() {
            "--listen" => &mut listen,
            "--data-dir" => &mut data_dir,
            "--key-file" => &mut key_file,
            "--web-listen" => &mut web_listen,
            "--web-root" => &mut web_root,
            other => return Err(format!("unknown argument {other:?}\n{USAGE}")),
        };
        let value = args
            .next()
            .ok_or_else(|| format!("{flag} needs a value\n{USAGE}"))?;
        if slot.replace(value).is_some() {
            return Err(format!("{flag} was given more than once\n{USAGE}"));
        }
    }

    let listen = listen.ok_or_else(|| format!("missing --listen\n{USAGE}"))?;
    let data_dir = data_dir.ok_or_else(|| format!("missing --data-dir\n{USAGE}"))?;
    let key_file = key_file.ok_or_else(|| format!("missing --key-file\n{USAGE}"))?;
    let web = match (web_listen, web_root) {
        (None, None) => None,
        (Some(listen), Some(root)) => Some(WebConfig {
            listen,
            root: PathBuf::from(root),
        }),
        (Some(_), None) => {
            return Err(format!("--web-listen requires --web-root\n{USAGE}"));
        }
        (None, Some(_)) => {
            return Err(format!("--web-root requires --web-listen\n{USAGE}"));
        }
    };
    Ok(Command::Serve {
        listen,
        data_dir: PathBuf::from(data_dir),
        key_file: PathBuf::from(key_file),
        web,
    })
}

/// Encode a raw pairing key as 64 lowercase hex characters.
pub fn encode_key(key: &[u8; 32]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for &byte in key {
        out.push(HEX[usize::from(byte >> 4)] as char);
        out.push(HEX[usize::from(byte & 0x0f)] as char);
    }
    out
}

/// Decode a key from its text form: 64 hex characters, surrounding whitespace ignored.
pub fn decode_key(text: &str) -> Result<[u8; 32], String> {
    let text = text.trim();
    if text.len() != 64 {
        return Err(format!(
            "the key must be exactly 64 hex characters, got {}",
            text.len()
        ));
    }
    let mut key = [0u8; 32];
    for (index, pair) in text.as_bytes().as_chunks::<2>().0.iter().enumerate() {
        let high = hex_digit(pair[0])
            .ok_or_else(|| format!("the key has a non-hex character at position {}", index * 2))?;
        let low = hex_digit(pair[1]).ok_or_else(|| {
            format!(
                "the key has a non-hex character at position {}",
                index * 2 + 1
            )
        })?;
        key[index] = (high << 4) | low;
    }
    Ok(key)
}

fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// A fresh 32-byte pairing key from the operating system's random source.
pub fn generate_key() -> Result<[u8; 32], getrandom::Error> {
    let mut key = [0u8; 32];
    getrandom::fill(&mut key)?;
    Ok(key)
}

/// Read and decode a key file.
pub fn read_key_file(path: &Path) -> Result<[u8; 32], String> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("cannot read key file {}: {error}", path.display()))?;
    decode_key(&text).map_err(|error| format!("invalid key file {}: {error}", path.display()))
}

/// Check the client's clock, merge its household into the stored one, save, and reply
/// with the merged household. A rejection or store failure is an error message for the
/// client, never a panic, and leaves the stored data untouched.
fn handle_household(store: &Store, client: Household, now_ms: u64) -> Result<Household, String> {
    if let Err(error) = client.check_skew(now_ms) {
        return Err(format!("client clock is too far ahead: {error}"));
    }
    let mut household = store
        .load_household()
        .map_err(|error| format!("cannot load the household: {error}"))?;
    household.merge(&client);
    store
        .save_household(&household)
        .map_err(|error| format!("cannot save the household: {error}"))?;
    Ok(household)
}

/// Serve one connection on `listener`: authenticate, receive the client's household, check
/// its clock against `now_ms`, merge, save, and reply. The timeout covers the exchange
/// after the connection is accepted.
pub fn run_once(
    listener: &TcpListener,
    key: &[u8; 32],
    store: &Store,
    now_ms: u64,
    timeout: Duration,
) -> Result<(), SyncError> {
    let mut handle = |client: Household| handle_household(store, client, now_ms);
    serve_one(listener, key, timeout, &mut handle)
}

/// Serve connections one at a time forever. Each connection is checked against the hub's
/// clock when the client's household has arrived, so a hub idle for days still accepts a
/// correctly set phone. Every failed connection is logged to stderr and the loop continues.
pub fn serve_forever(
    listener: &TcpListener,
    key: &[u8; 32],
    store: &Store,
    timeout: Duration,
) -> ! {
    loop {
        let mut handle = |client: Household| handle_household(store, client, unix_now_ms());
        if let Err(error) = serve_one(listener, key, timeout, &mut handle) {
            eprintln!("nest-hub: dropped connection: {error}");
        }
    }
}

fn unix_now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_hex_round_trips_lowercase() {
        let key: [u8; 32] = std::array::from_fn(|i| (i as u8) * 7 + 1);
        let hex = encode_key(&key);
        assert_eq!(hex.len(), 64);
        assert!(
            hex.chars()
                .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
        );
        assert_eq!(decode_key(&hex).unwrap(), key);
        assert_eq!(decode_key(&format!("  {hex}\n")).unwrap(), key);
        assert_eq!(decode_key(&hex.to_uppercase()).unwrap(), key);
    }

    #[test]
    fn key_decode_rejects_bad_text() {
        assert!(decode_key("").is_err());
        assert!(decode_key(&"a".repeat(63)).is_err());
        assert!(decode_key(&"a".repeat(65)).is_err());
        assert!(decode_key(&"z".repeat(64)).is_err());
    }

    #[test]
    fn generated_key_is_64_hex_chars() {
        let hex = encode_key(&generate_key().unwrap());
        assert_eq!(hex.len(), 64);
        assert!(decode_key(&hex).is_ok());
    }

    #[test]
    fn parse_args_accepts_new_key_alone() {
        assert_eq!(
            parse_args(["--new-key".to_string()]).unwrap(),
            Command::NewKey
        );
        assert!(parse_args(["--new-key".to_string(), "--listen".into()]).is_err());
    }

    #[test]
    fn parse_args_parses_serve_flags_in_any_order() {
        let cmd = parse_args([
            "--key-file".into(),
            "/etc/nest-hub.key".into(),
            "--listen".into(),
            "0.0.0.0:7878".into(),
            "--data-dir".into(),
            "/var/lib/nest-hub".into(),
        ])
        .unwrap();
        assert_eq!(
            cmd,
            Command::Serve {
                listen: "0.0.0.0:7878".into(),
                data_dir: PathBuf::from("/var/lib/nest-hub"),
                key_file: PathBuf::from("/etc/nest-hub.key"),
                web: None,
            }
        );
    }

    #[test]
    fn parse_args_parses_web_serving_flags() {
        let cmd = parse_args([
            "--listen".into(),
            "0.0.0.0:7878".into(),
            "--data-dir".into(),
            "/var/lib/nest-hub".into(),
            "--key-file".into(),
            "/etc/nest-hub.key".into(),
            "--web-listen".into(),
            "127.0.0.1:8787".into(),
            "--web-root".into(),
            "web-spike".into(),
        ])
        .unwrap();
        assert_eq!(
            cmd,
            Command::Serve {
                listen: "0.0.0.0:7878".into(),
                data_dir: PathBuf::from("/var/lib/nest-hub"),
                key_file: PathBuf::from("/etc/nest-hub.key"),
                web: Some(WebConfig {
                    listen: "127.0.0.1:8787".into(),
                    root: PathBuf::from("web-spike"),
                }),
            }
        );
    }

    #[test]
    fn parse_args_requires_both_web_flags_and_rejects_duplicates() {
        let base = [
            "--listen".into(),
            "0.0.0.0:7878".into(),
            "--data-dir".into(),
            "/d".into(),
            "--key-file".into(),
            "/k".into(),
        ];
        let mut missing_root = base.to_vec();
        missing_root.extend(["--web-listen".into(), "127.0.0.1:8787".into()]);
        assert!(parse_args(missing_root).is_err());

        let mut missing_listen = base.to_vec();
        missing_listen.extend(["--web-root".into(), "web-spike".into()]);
        assert!(parse_args(missing_listen).is_err());

        let mut duplicate = base.to_vec();
        duplicate.extend([
            "--web-listen".into(),
            "127.0.0.1:8787".into(),
            "--web-listen".into(),
            "127.0.0.1:8788".into(),
            "--web-root".into(),
            "web-spike".into(),
        ]);
        assert!(parse_args(duplicate).is_err());
    }

    #[test]
    fn parse_args_rejects_missing_unknown_or_duplicate_flags() {
        assert!(parse_args(std::iter::empty::<String>()).is_err());
        assert!(parse_args(["--listen".into(), "0.0.0.0:7878".into()]).is_err());
        assert!(parse_args(["--listen".into()]).is_err());
        assert!(
            parse_args([
                "--listen".into(),
                "0.0.0.0:7878".into(),
                "--data-dir".into(),
                "/d".into(),
                "--key-file".into(),
                "/k".into(),
                "--wat".into(),
            ])
            .is_err()
        );
        assert!(
            parse_args([
                "--listen".into(),
                "a".into(),
                "--listen".into(),
                "b".into(),
                "--data-dir".into(),
                "/d".into(),
                "--key-file".into(),
                "/k".into(),
            ])
            .is_err()
        );
    }
}
