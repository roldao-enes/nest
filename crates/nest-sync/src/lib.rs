// SPDX-License-Identifier: GPL-3.0-or-later
//! Encrypted full-state sync between one phone and the hub, over blocking sockets.
//!
//! One exchange is one round trip over the shared pairing key, speaking Noise
//! `Noise_NNpsk0_25519_ChaChaPoly_BLAKE2s`: the pairing key is the pre-shared key, so a
//! peer without it cannot even finish the handshake. Every message — both handshake
//! messages and both transport messages — travels as one length-prefixed frame:
//!
//! ```text
//! client                                    hub
//! ------ version, handshake message 1 ---->   (the version byte rides in the clear,
//!        <------ handshake message 2 -----     so the hub can drop foreign builds)
//! ------ encrypted household as JSON ---->
//!        <------ merged household, or -------- (the reply says which of the two it is)
//!                the hub's refusal ------
//! ```
//!
//! The first byte of the first frame is [`PROTOCOL_VERSION`]; a frame may declare at most
//! [`MAX_FRAME`] bytes, and that declaration is refused before any buffer is allocated
//! for it. Both directions bound every read by the frame cap and by a time budget.

use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

use nest_core::Household;

/// The wire protocol this build speaks; the first byte of the first frame.
pub const PROTOCOL_VERSION: u8 = 1;

/// The most bytes one frame may declare; longer declarations are refused before allocating.
pub const MAX_FRAME: usize = 16 * 1024 * 1024;

/// Noise caps one message at 64 KiB, and ChaChaPoly's authentication tag rides inside that
/// cap; snow enforces both, so the limits are checked before handing it any bytes.
const NOISE_MAX_MESSAGE: usize = 65_535;
const NOISE_TAG: usize = 16;
/// One full handshake message: the ephemeral key, the (empty) payload, and the tag.
const NOISE_HANDSHAKE: usize = 32 + NOISE_TAG;
/// The most plaintext one transport message can carry.
const MAX_STATE_BYTES: usize = NOISE_MAX_MESSAGE - NOISE_TAG;
/// The Noise pattern both sides must agree on, with the pairing key as its pre-shared key.
const PATTERN: &str = "Noise_NNpsk0_25519_ChaChaPoly_BLAKE2s";
/// The first byte of the hub's reply: what follows is the merged household.
const REPLY_MERGED: u8 = 0;
/// The first byte of the hub's reply: what follows is why the sync was refused.
const REPLY_REFUSED: u8 = 1;

/// Everything that can go wrong during one sync exchange.
#[derive(Debug)]
pub enum SyncError {
    /// The socket itself failed.
    Io(std::io::Error),
    /// The connect or the exchange ran out of its time budget.
    Timeout,
    /// Noise rejected the peer: the pairing key does not match, or a frame failed
    /// authentication.
    Crypto,
    /// The peer is not speaking this protocol: a bad version, framing or JSON.
    Protocol(String),
    /// The hub's handler refused the sync; the message says why.
    Rejected(String),
}

impl std::fmt::Display for SyncError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SyncError::Io(error) => write!(f, "network error: {error}"),
            SyncError::Timeout => write!(f, "the sync did not finish within its time budget"),
            SyncError::Crypto => write!(f, "the peer failed Noise authentication"),
            SyncError::Protocol(message) => write!(f, "protocol violation: {message}"),
            SyncError::Rejected(message) => write!(f, "the hub refused the sync: {message}"),
        }
    }
}

impl std::error::Error for SyncError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            SyncError::Io(error) => Some(error),
            _ => None,
        }
    }
}

/// Client: connect to `addr` (`"host:port"` or `"ip:port"`), send `mine` encrypted, and
/// return the hub's merged reply — or the hub's refusal as [`SyncError::Rejected`].
/// `timeout` covers the connect and the whole exchange; the key is the raw 32-byte pairing
/// key, so turning its text form into bytes is the caller's job.
pub fn request(
    addr: &str,
    key: &[u8; 32],
    mine: &Household,
    timeout: Duration,
) -> Result<Household, SyncError> {
    let deadline = Instant::now() + timeout;
    // Name resolution has no deadline of its own; everything after it is budgeted.
    let addr = addr
        .to_socket_addrs()
        .map_err(map_io)?
        .next()
        .ok_or_else(|| {
            SyncError::Io(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("{addr:?} did not resolve to a socket address"),
            ))
        })?;
    let stream = TcpStream::connect_timeout(&addr, remaining(deadline)?).map_err(map_io)?;

    let mut initiator = noise_builder(key)?.build_initiator().map_err(map_snow)?;

    // Frame 1: the protocol version in the clear, then the first handshake message.
    let mut message = vec![0u8; NOISE_HANDSHAKE];
    let n = initiator
        .write_message(&[], &mut message)
        .map_err(map_snow)?;
    let mut first = Vec::with_capacity(1 + n);
    first.push(PROTOCOL_VERSION);
    first.extend_from_slice(&message[..n]);
    write_frame(&stream, &first, deadline)?;

    // Frame 2: the hub's half of the handshake, then transport mode.
    let reply = read_frame(&stream, deadline)?;
    check_noise_len(reply.len())?;
    let mut plain = vec![0u8; reply.len()];
    initiator
        .read_message(&reply, &mut plain)
        .map_err(map_snow)?;
    let mut transport = initiator.into_transport_mode().map_err(map_snow)?;

    // Frame 3: our whole household, encrypted.
    let state = serde_json::to_vec(mine)
        .map_err(|e| SyncError::Protocol(format!("serialising the household: {e}")))?;
    let state = transport_payload(&[], &state)?;
    let mut message = vec![0u8; state.len() + NOISE_TAG];
    let n = transport
        .write_message(&state, &mut message)
        .map_err(map_snow)?;
    write_frame(&stream, &message[..n], deadline)?;

    // Frame 4: the merged household, or the refusal.
    let reply = read_frame(&stream, deadline)?;
    check_noise_len(reply.len())?;
    let mut plain = vec![0u8; reply.len()];
    let n = transport
        .read_message(&reply, &mut plain)
        .map_err(map_snow)?;
    decode_reply(&plain[..n])
}

/// Hub side: accept one connection on `listener`, run the handshake against the pairing
/// key, hand the client's household to `handle`, and send whatever `handle` returns: its
/// reply travels to the client as it is, a refusal arrives there as
/// [`SyncError::Rejected`], and delivering either is a successful exchange. `timeout`
/// bounds the exchange after the accept; the accept itself waits for a client, as a hub
/// should.
pub fn serve_one(
    listener: &TcpListener,
    key: &[u8; 32],
    timeout: Duration,
    handle: &mut dyn FnMut(Household) -> Result<Household, String>,
) -> Result<(), SyncError> {
    let (stream, _) = listener.accept().map_err(map_io)?;
    let deadline = Instant::now() + timeout;

    let mut responder = noise_builder(key)?.build_responder().map_err(map_snow)?;

    // Frame 1: the version in the clear, then the client's first handshake message.
    let first = read_frame(&stream, deadline)?;
    let Some((version, handshake)) = first.split_first() else {
        return Err(SyncError::Protocol("the first frame is empty".into()));
    };
    if *version != PROTOCOL_VERSION {
        return Err(SyncError::Protocol(format!(
            "protocol version {version}, expected {PROTOCOL_VERSION}"
        )));
    }
    check_noise_len(handshake.len())?;
    let mut plain = vec![0u8; handshake.len()];
    responder
        .read_message(handshake, &mut plain)
        .map_err(map_snow)?;

    // Frame 2: our half of the handshake, then transport mode.
    let mut message = vec![0u8; NOISE_HANDSHAKE];
    let n = responder
        .write_message(&[], &mut message)
        .map_err(map_snow)?;
    write_frame(&stream, &message[..n], deadline)?;
    let mut transport = responder.into_transport_mode().map_err(map_snow)?;

    // Frame 3: the client's household. Only now, authenticated, does `handle` run.
    let frame = read_frame(&stream, deadline)?;
    check_noise_len(frame.len())?;
    let mut plain = vec![0u8; frame.len()];
    let n = transport
        .read_message(&frame, &mut plain)
        .map_err(map_snow)?;
    let client_state: Household = serde_json::from_slice(&plain[..n]).map_err(|e| {
        SyncError::Protocol(format!(
            "the client's state is not valid household data: {e}"
        ))
    })?;

    // Frame 4: whatever the handler decided.
    let reply = match handle(client_state) {
        Ok(merged) => {
            let json = serde_json::to_vec(&merged)
                .map_err(|e| SyncError::Protocol(format!("serialising the reply: {e}")))?;
            transport_payload(&[REPLY_MERGED], &json)?
        }
        Err(reason) => transport_payload(&[REPLY_REFUSED], reason.as_bytes())?,
    };
    let mut message = vec![0u8; reply.len() + NOISE_TAG];
    let n = transport
        .write_message(&reply, &mut message)
        .map_err(map_snow)?;
    write_frame(&stream, &message[..n], deadline)?;
    Ok(())
}

/// A Noise builder with the pairing key as the pattern's pre-shared key.
fn noise_builder(key: &[u8; 32]) -> Result<snow::Builder<'_>, SyncError> {
    let pattern = PATTERN
        .parse()
        .expect("PATTERN is a valid Noise protocol name");
    snow::Builder::new(pattern).psk(0, key).map_err(map_snow)
}

/// The hub's transport message: a tag byte, then the merged household or the refusal.
fn decode_reply(plain: &[u8]) -> Result<Household, SyncError> {
    let Some((tag, body)) = plain.split_first() else {
        return Err(SyncError::Protocol("the reply is empty".into()));
    };
    match *tag {
        REPLY_MERGED => serde_json::from_slice(body).map_err(|e| {
            SyncError::Protocol(format!("the hub's reply is not valid household data: {e}"))
        }),
        REPLY_REFUSED => Err(SyncError::Rejected(
            String::from_utf8_lossy(body).into_owned(),
        )),
        other => Err(SyncError::Protocol(format!("unknown reply kind {other}"))),
    }
}

/// One transport-message payload: `prefix`, then `body`, refused when one Noise message
/// could not carry it.
fn transport_payload(prefix: &[u8], body: &[u8]) -> Result<Vec<u8>, SyncError> {
    if prefix.len() + body.len() > MAX_STATE_BYTES {
        return Err(SyncError::Protocol(format!(
            "the message is {} bytes, above the {}-byte Noise cap",
            prefix.len() + body.len(),
            MAX_STATE_BYTES
        )));
    }
    let mut payload = Vec::with_capacity(prefix.len() + body.len());
    payload.extend_from_slice(prefix);
    payload.extend_from_slice(body);
    Ok(payload)
}

/// Noise itself caps one message at 64 KiB; check before handing bytes over so a too-long
/// message is an honest protocol error instead of snow's `Input`.
fn check_noise_len(len: usize) -> Result<(), SyncError> {
    if len > NOISE_MAX_MESSAGE {
        return Err(SyncError::Protocol(format!(
            "a {len}-byte Noise message is above the {NOISE_MAX_MESSAGE}-byte cap"
        )));
    }
    Ok(())
}

/// What is left of the time budget, or [`SyncError::Timeout`] once it is spent.
fn remaining(deadline: Instant) -> Result<Duration, SyncError> {
    let left = deadline.saturating_duration_since(Instant::now());
    if left.is_zero() {
        return Err(SyncError::Timeout);
    }
    Ok(left)
}

/// Point the socket's read and write timeouts at whatever budget is left.
fn budget(stream: &TcpStream, deadline: Instant) -> Result<(), SyncError> {
    let left = remaining(deadline)?;
    stream.set_read_timeout(Some(left)).map_err(map_io)?;
    stream.set_write_timeout(Some(left)).map_err(map_io)?;
    Ok(())
}

/// Timeouts surface as `WouldBlock` or `TimedOut` depending on the platform.
fn map_io(error: io::Error) -> SyncError {
    match error.kind() {
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut => SyncError::Timeout,
        _ => SyncError::Io(error),
    }
}

/// A Noise failure is an authentication failure: the peer does not share the pairing key.
fn map_snow(_: snow::Error) -> SyncError {
    SyncError::Crypto
}

/// Write one length-prefixed frame, bounded by the deadline.
fn write_frame(mut stream: &TcpStream, frame: &[u8], deadline: Instant) -> Result<(), SyncError> {
    if frame.len() > MAX_FRAME {
        return Err(SyncError::Protocol(format!(
            "a {}-byte frame is above the {MAX_FRAME}-byte cap",
            frame.len()
        )));
    }
    budget(stream, deadline)?;
    let header = u64::try_from(frame.len())
        .map_err(|_| SyncError::Protocol("the frame does not fit the length prefix".into()))?
        .to_be_bytes();
    stream.write_all(&header).map_err(map_io)?;
    stream.write_all(frame).map_err(map_io)?;
    Ok(())
}

/// Read one length-prefixed frame. The declared length is refused before a buffer is
/// allocated for it, and the read itself is bounded by the deadline.
fn read_frame(mut stream: &TcpStream, deadline: Instant) -> Result<Vec<u8>, SyncError> {
    budget(stream, deadline)?;
    let mut header = [0u8; 8];
    stream.read_exact(&mut header).map_err(map_io)?;
    let declared = u64::from_be_bytes(header);
    let len =
        usize::try_from(declared).map_err(|_| SyncError::Protocol(frame_too_large(declared)))?;
    if len > MAX_FRAME {
        return Err(SyncError::Protocol(frame_too_large(declared)));
    }
    let mut frame = vec![0u8; len];
    stream.read_exact(&mut frame).map_err(map_io)?;
    Ok(frame)
}

fn frame_too_large(declared: u64) -> String {
    format!("a declared {declared}-byte frame is above the {MAX_FRAME}-byte cap")
}

#[cfg(test)]
mod tests {
    use super::*;
    use nest_core::clock::{Clock, DeviceId};
    use nest_core::model::{EventDraft, RecordId, TaskDraft};
    use std::io::Write;
    use std::net::TcpStream;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, mpsc};
    use std::thread;
    use std::time::Instant;

    /// A household with one event and one task, so what travels is real data, not `{}`.
    fn household_with(title: &str) -> Household {
        let mut clock = Clock::new(DeviceId(1), None);
        let mut h = Household::default();
        h.upsert_event(
            &mut clock,
            1_000,
            RecordId(1),
            EventDraft {
                title: title.into(),
                start_ms: 100,
                end_ms: 200,
                all_day: false,
                zone: "UTC".into(),
                notes: String::new(),
                location: String::new(),
                recurrence: None,
            },
        )
        .unwrap();
        h.upsert_task(
            &mut clock,
            1_001,
            RecordId(2),
            TaskDraft {
                title: "buy milk".into(),
                notes: String::new(),
                done: false,
                due: None,
                assignee: None,
            },
        )
        .unwrap();
        h
    }

    #[test]
    fn round_trip_returns_the_handlers_household() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let key = [42u8; 32];
        let mine = household_with("dinner");
        let mut merged = household_with("dinner");
        let mut hub_clock = Clock::new(DeviceId(2), None);
        merged
            .upsert_event(
                &mut hub_clock,
                2_000,
                RecordId(9),
                EventDraft {
                    title: "cinema".into(),
                    start_ms: 300,
                    end_ms: 400,
                    all_day: false,
                    zone: "UTC".into(),
                    notes: String::new(),
                    location: String::new(),
                    recurrence: None,
                },
            )
            .unwrap();
        let expected = merged.clone();
        assert_ne!(expected, mine);

        let (seen_tx, seen_rx) = mpsc::channel();
        let serve = thread::spawn(move || {
            let mut handle = |theirs: Household| -> Result<Household, String> {
                seen_tx
                    .send(theirs)
                    .expect("the test thread is waiting for the handler's view");
                Ok(merged.clone())
            };
            serve_one(&listener, &key, Duration::from_secs(10), &mut handle)
        });

        let got = request(&addr, &key, &mine, Duration::from_secs(10)).unwrap();
        assert_eq!(got, expected);
        assert_eq!(seen_rx.recv().unwrap(), mine);
        let served = serve.join().unwrap();
        assert!(
            served.is_ok(),
            "the exchange itself must succeed: {served:?}"
        );
    }

    #[test]
    fn wrong_key_fails_and_handler_is_never_called() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let key = [42u8; 32];
        let typo_key = [7u8; 32];
        let called = Arc::new(AtomicBool::new(false));
        let mark = Arc::clone(&called);

        let serve = thread::spawn(move || {
            let mut handle = |_: Household| -> Result<Household, String> {
                mark.store(true, Ordering::SeqCst);
                Ok(Household::default())
            };
            serve_one(&listener, &key, Duration::from_secs(10), &mut handle)
        });

        let got = request(
            &addr,
            &typo_key,
            &Household::default(),
            Duration::from_secs(10),
        );
        assert!(got.is_err(), "a wrong key must not produce a sync: {got:?}");
        let served = serve.join().unwrap();
        assert!(
            matches!(served, Err(SyncError::Crypto)),
            "the hub must drop the unauthenticated handshake: {served:?}"
        );
        assert!(
            !called.load(Ordering::SeqCst),
            "the handler must never see an unauthenticated peer"
        );
    }

    #[test]
    fn garbage_bytes_do_not_crash_serve_one() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let key = [42u8; 32];
        let called = Arc::new(AtomicBool::new(false));
        let mark = Arc::clone(&called);

        let serve = thread::spawn(move || {
            let mut garbage_handle = |_: Household| -> Result<Household, String> {
                mark.store(true, Ordering::SeqCst);
                Ok(Household::default())
            };
            let from_garbage = serve_one(
                &listener,
                &key,
                Duration::from_secs(10),
                &mut garbage_handle,
            );
            // The same listener must keep serving after the garbage connection died.
            let mut echo_handle = |theirs: Household| -> Result<Household, String> { Ok(theirs) };
            let from_real_client =
                serve_one(&listener, &key, Duration::from_secs(10), &mut echo_handle);
            (from_garbage, from_real_client)
        });

        // A frame that only looks well-formed: a real length prefix and version byte,
        // then pseudo-random garbage no Noise handshake could ever authenticate.
        let mut garbage = Vec::new();
        garbage.extend_from_slice(&100u64.to_be_bytes());
        garbage.push(PROTOCOL_VERSION);
        let mut x = 0x9E37_799B_97F4_A7C1u64;
        for _ in 0..99 {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            garbage.push(x as u8);
        }
        let mut evil = TcpStream::connect(&addr).unwrap();
        evil.write_all(&garbage).unwrap();
        drop(evil);

        // The hub is still up: a real sync on the same listener succeeds.
        let mine = household_with("after garbage");
        let got = request(&addr, &key, &mine, Duration::from_secs(10)).unwrap();
        assert_eq!(got, mine);
        let (from_garbage, from_real_client) = serve.join().unwrap();
        assert!(
            from_garbage.is_err(),
            "garbage must be dropped: {from_garbage:?}"
        );
        assert!(
            from_real_client.is_ok(),
            "the hub must serve the next client: {from_real_client:?}"
        );
        assert!(
            !called.load(Ordering::SeqCst),
            "the handler must never see the garbage connection"
        );
    }

    #[test]
    fn oversized_frame_header_is_rejected_without_allocating() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let key = [42u8; 32];
        let called = Arc::new(AtomicBool::new(false));
        let mark = Arc::clone(&called);
        let (served_tx, served_rx) = mpsc::channel();

        let serve = thread::spawn(move || {
            let mut handle = |_: Household| -> Result<Household, String> {
                mark.store(true, Ordering::SeqCst);
                Ok(Household::default())
            };
            // A generous budget: the header must be rejected before its bytes are ever read.
            let result = serve_one(&listener, &key, Duration::from_secs(30), &mut handle);
            served_tx
                .send(())
                .expect("the test thread is waiting for the serve result");
            result
        });

        let mut evil = TcpStream::connect(&addr).unwrap();
        // The declared length prefix only: MAX_FRAME + 1 bytes promised, none delivered.
        evil.write_all(&((MAX_FRAME + 1) as u64).to_be_bytes())
            .unwrap();
        drop(evil);

        served_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("the hub must reject the header, not wait for its bytes");
        let served = serve.join().unwrap();
        assert!(
            matches!(served, Err(SyncError::Protocol(_))),
            "an oversized header is a protocol violation: {served:?}"
        );
        assert!(
            !called.load(Ordering::SeqCst),
            "the handler must never see an oversized frame"
        );
    }

    #[test]
    fn unreachable_address_times_out_within_the_limit() {
        let key = [42u8; 32];
        let started = Instant::now();
        let got = request(
            "10.255.255.1:9",
            &key,
            &Household::default(),
            Duration::from_secs(1),
        );
        let took = started.elapsed();
        assert!(
            got.is_err(),
            "an unreachable hub must not look like a sync: {got:?}"
        );
        assert!(
            took < Duration::from_secs(3),
            "the call must fail fast, not hang: took {took:?}"
        );
    }

    // The plan fixes this test's name; it is kept verbatim, capital R included.
    #[allow(non_snake_case)]
    #[test]
    fn handler_rejection_reaches_the_client_as_Rejected() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let key = [42u8; 32];

        let serve = thread::spawn(move || {
            let mut handle = |_: Household| -> Result<Household, String> {
                Err("client clock is 14 months ahead".into())
            };
            serve_one(&listener, &key, Duration::from_secs(10), &mut handle)
        });

        let got = request(
            &addr,
            &key,
            &household_with("planning"),
            Duration::from_secs(10),
        );
        assert!(
            matches!(
                &got,
                Err(SyncError::Rejected(reason)) if reason == "client clock is 14 months ahead"
            ),
            "the handler's refusal must reach the client: {got:?}"
        );
        let served = serve.join().unwrap();
        assert!(
            served.is_ok(),
            "delivering a refusal is still a completed exchange: {served:?}"
        );
    }
}
