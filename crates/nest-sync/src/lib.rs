// SPDX-License-Identifier: GPL-3.0-or-later
//! Encrypted full-state sync between one phone and the hub, over blocking sockets.
//!
//! One exchange is one round trip over the shared pairing key, speaking Noise
//! `Noise_NNpsk0_25519_ChaChaPoly_BLAKE2s`: the pairing key is the pre-shared key, so a
//! peer without it cannot even finish the handshake. Every message — both handshake
//! messages and every transport message of the chunk streams — travels as one
//! length-prefixed frame:
//!
//! ```text
//! client                                    hub
//! ------ version, handshake message 1 ---->   (the version byte rides in the clear,
//!        <------ handshake message 2 -----     so the hub can drop foreign builds)
//! ------ state chunks, encrypted -------->   (each chunk is a household as JSON,
//!        <------ merged chunks, or --------    split over fragments when too big for
//!                the hub's refusal ------      one Noise message; each payload is
//!                                              [kind][flags][fragment])
//! ```
//!
//! The first byte of the first frame is [`PROTOCOL_VERSION`]; a frame may declare at most
//! [`MAX_FRAME`] bytes, and that declaration is refused before any buffer is allocated
//! for it. Both directions bound every read by the frame cap and by a time budget.

use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use nest_core::Household;

/// The wire protocol this build speaks; the first byte of the first frame.
pub const PROTOCOL_VERSION: u8 = 2;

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
/// The only kind in a client's state stream.
const KIND_STATE: u8 = 0;
/// The first byte of the hub's reply: what follows is a merged household chunk.
const REPLY_MERGED: u8 = 0;
/// The first byte of the hub's reply: what follows is why the sync was refused.
const REPLY_REFUSED: u8 = 1;
/// Flags bit: this message is the last fragment of the current chunk.
const FLAG_CHUNK_END: u8 = 0x01;
/// Flags bit: this message is the last chunk of the stream.
const FLAG_STREAM_END: u8 = 0x02;
/// The flags bits this protocol defines; any other bit is a protocol violation.
const KNOWN_FLAGS: u8 = FLAG_CHUNK_END | FLAG_STREAM_END;
/// The two-byte `[kind][flags]` header that precedes every transport body.
const HEADER_BYTES: usize = 2;
/// The most chunk bytes one transport message can carry after its header.
const MAX_FRAGMENT_BYTES: usize = MAX_STATE_BYTES - HEADER_BYTES;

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
    let addresses = resolve_addresses(addr, deadline)?;
    let mut last_error = None;
    let mut stream = None;
    for address in &addresses {
        match TcpStream::connect_timeout(address, remaining(deadline)?) {
            Ok(connected) => {
                stream = Some(connected);
                break;
            }
            Err(error) => last_error = Some(error),
        }
    }
    let stream = stream.ok_or_else(|| {
        last_error.map(map_io).unwrap_or_else(|| {
            SyncError::Io(io::Error::new(
                io::ErrorKind::ConnectionRefused,
                "all resolved addresses refused the connection",
            ))
        })
    })?;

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

    // Frames 3+: our household in chunks, each encrypted.
    send_stream(&mut transport, &stream, KIND_STATE, mine, deadline)?;

    // Then the hub's merged reply stream, or its refusal.
    receive_reply(&mut transport, &stream, deadline)
}

type ResolveRequest = (String, Sender<Result<Vec<SocketAddr>, io::Error>>);

fn resolver() -> &'static Mutex<Sender<ResolveRequest>> {
    static RESOLVER: OnceLock<Mutex<Sender<ResolveRequest>>> = OnceLock::new();
    RESOLVER.get_or_init(|| {
        let (request_tx, request_rx): (Sender<ResolveRequest>, Receiver<ResolveRequest>) =
            mpsc::channel();
        std::thread::spawn(move || {
            while let Ok((address, reply)) = request_rx.recv() {
                let result = address
                    .to_socket_addrs()
                    .map(|addresses| addresses.collect::<Vec<_>>());
                let _ = reply.send(result);
            }
        });
        Mutex::new(request_tx)
    })
}

fn resolve_addresses(addr: &str, deadline: Instant) -> Result<Vec<SocketAddr>, SyncError> {
    let (reply_tx, reply_rx) = mpsc::channel();
    resolver()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .send((addr.to_owned(), reply_tx))
        .map_err(|_| SyncError::Io(io::Error::other("resolver stopped")))?;
    let addresses = reply_rx
        .recv_timeout(remaining(deadline)?)
        .map_err(|_| SyncError::Timeout)?
        .map_err(map_io)?;
    if addresses.is_empty() {
        return Err(SyncError::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{addr:?} did not resolve to a socket address"),
        )));
    }
    Ok(addresses)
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
    serve_connected(stream, key, timeout, handle)
}

/// Hub side for one already-accepted connection: the same handshake and exchange as
/// [`serve_one`], with the timeout starting now. Used by the combined HTTP/TCP hub loop
/// so it can poll both listeners on one thread.
pub fn serve_connected(
    stream: TcpStream,
    key: &[u8; 32],
    timeout: Duration,
    handle: &mut dyn FnMut(Household) -> Result<Household, String>,
) -> Result<(), SyncError> {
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

    // Frame 3+: the client's household in chunks. Only after the whole stream has
    // been authenticated, parsed and merged does `handle` run.
    let client_state = receive_state(&mut transport, &stream, deadline)?;

    // Reply: whatever the handler decided, or a single refusal message.
    match handle(client_state) {
        Ok(merged) => send_stream(&mut transport, &stream, REPLY_MERGED, &merged, deadline),
        Err(reason) => {
            let payload = transport_payload(
                &[REPLY_REFUSED, FLAG_CHUNK_END | FLAG_STREAM_END],
                reason.as_bytes(),
            )?;
            write_transport_message(&mut transport, &stream, &payload, deadline)
        }
    }
}

/// A Noise builder with the pairing key as the pattern's pre-shared key.
fn noise_builder(key: &[u8; 32]) -> Result<snow::Builder<'_>, SyncError> {
    let pattern = PATTERN
        .parse()
        .expect("PATTERN is a valid Noise protocol name");
    snow::Builder::new(pattern).psk(0, key).map_err(map_snow)
}

/// Encrypt `payload` into one Noise transport message and write it as one frame.
fn write_transport_message(
    transport: &mut snow::TransportState,
    stream: &TcpStream,
    payload: &[u8],
    deadline: Instant,
) -> Result<(), SyncError> {
    let mut message = vec![0u8; payload.len() + NOISE_TAG];
    let n = transport
        .write_message(payload, &mut message)
        .map_err(map_snow)?;
    write_frame(stream, &message[..n], deadline)
}

/// Read one frame, decrypt it as a Noise transport message, and split its
/// `[kind][flags][body]` header from the body.
fn read_transport_message(
    transport: &mut snow::TransportState,
    stream: &TcpStream,
    deadline: Instant,
) -> Result<(u8, u8, Vec<u8>), SyncError> {
    let frame = read_frame(stream, deadline)?;
    check_noise_len(frame.len())?;
    let mut plain = vec![0u8; frame.len()];
    let n = transport
        .read_message(&frame, &mut plain)
        .map_err(map_snow)?;
    let payload = &plain[..n];
    let Some((kind, rest)) = payload.split_first() else {
        return Err(SyncError::Protocol("the transport message is empty".into()));
    };
    let Some((flags, body)) = rest.split_first() else {
        return Err(SyncError::Protocol(
            "the transport message has no flags byte".into(),
        ));
    };
    Ok((*kind, *flags, body.to_vec()))
}

/// Refuse any flags bit this protocol does not define.
fn check_flags(flags: u8) -> Result<(), SyncError> {
    if flags & !KNOWN_FLAGS != 0 {
        return Err(SyncError::Protocol(format!(
            "unknown transport flags {flags:#04x}"
        )));
    }
    Ok(())
}

/// Serialize `household` into its sync chunks and send each as one or more
/// `[kind][flags][fragment]` transport messages.
fn send_stream(
    transport: &mut snow::TransportState,
    stream: &TcpStream,
    kind: u8,
    household: &Household,
    deadline: Instant,
) -> Result<(), SyncError> {
    let chunks = household.sync_chunks();
    let last_chunk = chunks.len().saturating_sub(1);
    for (chunk_index, chunk) in chunks.iter().enumerate() {
        let json = serde_json::to_vec(chunk)
            .map_err(|e| SyncError::Protocol(format!("serialising a household chunk: {e}")))?;
        let fragment_count = json.len().div_ceil(MAX_FRAGMENT_BYTES);
        for fragment_index in 0..fragment_count {
            let start = fragment_index * MAX_FRAGMENT_BYTES;
            let end = json.len().min(start + MAX_FRAGMENT_BYTES);
            let fragment = &json[start..end];
            let mut flags = 0u8;
            if fragment_index == fragment_count - 1 {
                flags |= FLAG_CHUNK_END;
            }
            if chunk_index == last_chunk && fragment_index == fragment_count - 1 {
                flags |= FLAG_STREAM_END;
            }
            let payload = transport_payload(&[kind, flags], fragment)?;
            write_transport_message(transport, stream, &payload, deadline)?;
        }
    }
    Ok(())
}

/// Append a fragment to `pending`, parse and merge the chunk when it completes,
/// and report whether the stream ended. `label` names the data in errors.
fn accumulate_chunk(
    state: &mut Household,
    pending: &mut Vec<u8>,
    body: &[u8],
    flags: u8,
    label: &str,
) -> Result<bool, SyncError> {
    let chunk_end = flags & FLAG_CHUNK_END != 0;
    let stream_end = flags & FLAG_STREAM_END != 0;
    if stream_end && !chunk_end {
        return Err(SyncError::Protocol(format!(
            "the {label} stream ended mid-chunk"
        )));
    }
    if body.len() > MAX_FRAME - pending.len() {
        return Err(SyncError::Protocol(format!(
            "a {label} chunk of {} bytes is above the {MAX_FRAME}-byte cap",
            pending.len() + body.len()
        )));
    }
    pending.extend_from_slice(body);
    if chunk_end {
        let chunk: Household = serde_json::from_slice(pending).map_err(|e| {
            SyncError::Protocol(format!("the {label} is not valid household data: {e}"))
        })?;
        state.merge(&chunk);
        pending.clear();
    }
    Ok(stream_end)
}

/// Receive the client's `KIND_STATE` stream until its final chunk and merge it.
fn receive_state(
    transport: &mut snow::TransportState,
    stream: &TcpStream,
    deadline: Instant,
) -> Result<Household, SyncError> {
    let mut state = Household::default();
    let mut pending = Vec::new();
    loop {
        let (kind, flags, body) = read_transport_message(transport, stream, deadline)?;
        if kind != KIND_STATE {
            return Err(SyncError::Protocol(format!("unknown state kind {kind}")));
        }
        check_flags(flags)?;
        if accumulate_chunk(&mut state, &mut pending, &body, flags, "client's state")? {
            return Ok(state);
        }
    }
}

/// Receive the hub's reply stream: either merged chunks or a refusal.
fn receive_reply(
    transport: &mut snow::TransportState,
    stream: &TcpStream,
    deadline: Instant,
) -> Result<Household, SyncError> {
    let mut state = Household::default();
    let mut pending = Vec::new();
    loop {
        let (kind, flags, body) = read_transport_message(transport, stream, deadline)?;
        check_flags(flags)?;
        match kind {
            REPLY_MERGED => {
                if accumulate_chunk(&mut state, &mut pending, &body, flags, "hub's reply")? {
                    return Ok(state);
                }
            }
            REPLY_REFUSED => {
                if flags != FLAG_CHUNK_END | FLAG_STREAM_END {
                    return Err(SyncError::Protocol(
                        "a refusal must be one complete stream message".into(),
                    ));
                }
                return Err(SyncError::Rejected(
                    String::from_utf8_lossy(&body).into_owned(),
                ));
            }
            other => return Err(SyncError::Protocol(format!("unknown reply kind {other}"))),
        }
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
    use nest_core::model::{EventDraft, Person, RecordId, TaskDraft};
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

    #[test]
    fn large_household_round_trips_in_chunks() {
        const HALF_YEAR_MS: i64 = 183 * 24 * 60 * 60 * 1000;
        const DAY_MS: i64 = 24 * 60 * 60 * 1000;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let key = [42u8; 32];

        let mut clock = Clock::new(DeviceId(1), None);
        let mut mine = Household::default();
        for i in 0..140i64 {
            let start_ms = i * 8 * DAY_MS;
            mine.upsert_event(
                &mut clock,
                1_000,
                RecordId((i as u128) + 1),
                EventDraft {
                    title: format!("event {i}"),
                    start_ms,
                    end_ms: start_ms + 3_600_000,
                    all_day: false,
                    zone: "Europe/Lisbon".into(),
                    notes: "n".repeat(600),
                    location: String::new(),
                    recurrence: None,
                },
            )
            .unwrap();
        }
        mine.upsert_task(
            &mut clock,
            1_001,
            RecordId(1),
            TaskDraft {
                title: "buy milk".into(),
                notes: String::new(),
                done: false,
                due: None,
                assignee: None,
            },
        )
        .unwrap();
        mine.set_name(&mut clock, 1_002, Person::A, "Ana".into());
        mine.set_name(&mut clock, 1_003, Person::B, "Bo".into());

        let encoded = serde_json::to_vec(&mine).unwrap();
        assert!(
            encoded.len() > MAX_STATE_BYTES,
            "the household JSON ({} bytes) must exceed one Noise message ({MAX_STATE_BYTES} bytes)",
            encoded.len()
        );
        assert!(
            mine.sync_chunks().len() >= 4,
            "events spanning over two years must produce several chunks"
        );

        let mut expected = mine.clone();
        let mut hub_clock = Clock::new(DeviceId(2), None);
        let extra_start = 12 * HALF_YEAR_MS;
        expected
            .upsert_event(
                &mut hub_clock,
                2_000,
                RecordId(9_999),
                EventDraft {
                    title: "hub event".into(),
                    start_ms: extra_start,
                    end_ms: extra_start + 1_000,
                    all_day: false,
                    zone: "UTC".into(),
                    notes: String::new(),
                    location: String::new(),
                    recurrence: None,
                },
            )
            .unwrap();
        assert_ne!(expected, mine);

        let (seen_tx, seen_rx) = mpsc::channel();
        let reply = expected.clone();
        let serve = thread::spawn(move || {
            let mut handle = |theirs: Household| -> Result<Household, String> {
                seen_tx
                    .send(theirs)
                    .expect("the test thread is waiting for the handler's view");
                Ok(reply.clone())
            };
            serve_one(&listener, &key, Duration::from_secs(10), &mut handle)
        });

        let got = request(&addr, &key, &mine, Duration::from_secs(10)).unwrap();
        assert_eq!(got, expected);
        assert_eq!(seen_rx.recv().unwrap(), mine);
        let served = serve.join().unwrap();
        assert!(
            served.is_ok(),
            "the chunked exchange itself must succeed: {served:?}"
        );
    }

    #[test]
    fn oversized_single_chunk_is_fragmented_across_messages() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let key = [42u8; 32];

        let mut clock = Clock::new(DeviceId(1), None);
        let mut mine = Household::default();
        mine.upsert_event(
            &mut clock,
            1_000,
            RecordId(1),
            EventDraft {
                title: "huge notes".into(),
                start_ms: 100,
                end_ms: 200,
                all_day: false,
                zone: "UTC".into(),
                notes: "x".repeat(MAX_STATE_BYTES + 1_000),
                location: String::new(),
                recurrence: None,
            },
        )
        .unwrap();
        let chunks = mine.sync_chunks();
        assert!(
            serde_json::to_vec(&chunks[0]).unwrap().len() > MAX_STATE_BYTES,
            "the event chunk must need more than one Noise message"
        );

        let (seen_tx, seen_rx) = mpsc::channel();
        let serve = thread::spawn(move || {
            let mut handle = |theirs: Household| -> Result<Household, String> {
                seen_tx
                    .send(theirs.clone())
                    .expect("the test thread is waiting for the handler's view");
                Ok(theirs)
            };
            serve_one(&listener, &key, Duration::from_secs(10), &mut handle)
        });

        let got = request(&addr, &key, &mine, Duration::from_secs(10)).unwrap();
        assert_eq!(got, mine);
        assert_eq!(seen_rx.recv().unwrap(), mine);
        let served = serve.join().unwrap();
        assert!(
            served.is_ok(),
            "the fragmented exchange itself must succeed: {served:?}"
        );
    }
}
