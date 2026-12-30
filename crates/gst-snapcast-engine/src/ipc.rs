//! The protocol between senders and the shared server daemon (`gst-snapcast-daemon`).
//!
//! Design and reasons: `docs/shared-server.md`. A sender connects to the daemon's
//! Unix socket ([`socket_path`]), says [`Hello`], acquires one stream
//! ([`Acquire`]), then sends [`Message::Pcm`] frames and, when they change, the
//! stream's [`Properties`]. The daemon sends the [`Command`]s that controllers
//! address to the stream, and, if [`Acquire::listeners`] asks for them, the
//! stream's [`Listeners`] whenever their number changes. Closing the connection
//! releases the stream.
//!
//! A media server asks for a session instead (after [`Hello`]): [`OpenSession`]
//! makes the daemon start a session helper (`gst-snapcast-session`) that plays a
//! file into a stream, or find the one already running; the daemon answers
//! [`SessionOpened`] once the stream exists, and closes the connection. The
//! session lives on its own, until its helper ends (`docs/session-sender.md`).
//!
//! # Framing
//!
//! Every message is one frame: a type byte, the payload length as `u32` little
//! endian, then the payload (at most [`MAX_FRAME_LEN`] bytes). Control messages
//! carry JSON; [`Message::Pcm`] carries the server timestamp as `i64` little endian
//! followed by the interleaved PCM bytes. The protocol is versioned
//! ([`PROTOCOL_VERSION`]): sender and daemon must speak the same version. The part
//! media servers use ([`Hello`], [`OpenSession`], [`SessionOpened`], [`IpcError`])
//! is a stable contract since version 2, used outside this repository (dms); its
//! rules for changes are in `docs/shared-server.md`, "Stability". The sender's part
//! ([`Acquire`], [`Message::Pcm`], [`Properties`], [`Command`], [`Listeners`]) is
//! stable too, since 2026-12-15 (MPD's `snapcast_daemon` output, which sets
//! [`Acquire::mpd`]).
//!
//! # Time
//!
//! PCM timestamps are [`crate::now_usec`] values, `CLOCK_MONOTONIC`, which is the
//! same clock in every process of the host. The daemon passes them on unchanged.

use crate::EngineError;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Version of this protocol; [`Hello`] and [`Welcome`] carry it. Additions that an
/// older peer refuses cleanly (a new first request, answered with
/// [`ErrorKind::Protocol`]) or that only a peer which asks for them gets keep the
/// version: [`OpenSession`] came with version 2, and so did [`Listeners`] (an
/// older daemon ignores [`Acquire::listeners`] and never sends them).
pub const PROTOCOL_VERSION: u32 = 2;

/// Largest payload of a frame. A PCM frame of 100 ms at 192 kHz, 32 bit, 8 channels
/// is about 600 kB.
pub const MAX_FRAME_LEN: usize = 4 << 20;

/// Name of the directory below `$XDG_RUNTIME_DIR` with the daemon's socket and lock.
pub const DIR_NAME: &str = "gst-snapcast";

/// The daemon's directory, `$XDG_RUNTIME_DIR/gst-snapcast`. `None` without
/// `XDG_RUNTIME_DIR` (then there is no shared server).
pub fn runtime_dir() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_RUNTIME_DIR").filter(|v| !v.is_empty())?;
    Some(Path::new(&base).join(DIR_NAME))
}

/// The daemon's socket in `dir` (see [`runtime_dir`]).
pub fn socket_path(dir: &Path) -> PathBuf {
    dir.join("daemon.sock")
}

/// The longest Unix socket path, in bytes: `sun_path` holds 108 bytes on Linux
/// (104 on the BSDs and macOS), including the terminating NUL.
#[cfg(target_os = "linux")]
pub const MAX_SOCKET_PATH: usize = 107;
/// The longest Unix socket path, in bytes (see the Linux variant).
#[cfg(not(target_os = "linux"))]
pub const MAX_SOCKET_PATH: usize = 103;

/// Fails with [`EngineError::InvalidConfig`] if `socket` is too long for a Unix
/// socket. That happens when `XDG_RUNTIME_DIR` is a long path (it is
/// `/run/user/<uid>` normally); the daemon could never be reached there.
pub fn check_socket_path(socket: &Path) -> Result<(), EngineError> {
    let len = socket.as_os_str().len();
    if len > MAX_SOCKET_PATH {
        return Err(EngineError::InvalidConfig(format!(
            "the shared server's socket path {} is {len} bytes, but Unix sockets allow \
             at most {MAX_SOCKET_PATH}: set a shorter XDG_RUNTIME_DIR",
            socket.display()
        )));
    }
    Ok(())
}

/// The daemon's lock file in `dir`: whoever holds it is the one daemon.
pub fn lock_path(dir: &Path) -> PathBuf {
    dir.join("daemon.lock")
}

/// First message of a sender.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    /// The sender's [`PROTOCOL_VERSION`].
    pub version: u32,
    /// The sender's process id (for the daemon's log).
    pub pid: u32,
    /// Who is sending (e.g. the element name), for the daemon's log.
    pub log_id: String,
}

/// The daemon's answer to [`Hello`] (or an [`IpcError`] of kind
/// [`ErrorKind::Version`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Welcome {
    /// The daemon's [`PROTOCOL_VERSION`].
    pub version: u32,
    /// The daemon's package version.
    pub daemon_version: String,
}

/// Server-wide options of an acquisition (see `server::ServerOptions`). Only the
/// first acquirer of a port decides them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerSettings {
    /// Stream port; `0`: an ephemeral port, never shared.
    pub port: u16,
    /// End-to-end buffer in milliseconds.
    pub buffer_ms: u32,
    /// mDNS instance name, `None`: not announced.
    pub mdns_name: Option<String>,
    /// JSON-RPC over TCP: `None` off, `Some(0)` ephemeral.
    pub control_tcp_port: Option<u16>,
    /// JSON-RPC over HTTP/WebSocket and Snapweb: `None` off, `Some(0)` ephemeral.
    pub control_http_port: Option<u16>,
    /// Snapweb's files.
    pub snapweb_dir: Option<PathBuf>,
}

/// The stream of an acquisition (see `server::StreamOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamSettings {
    /// Stream name.
    pub name: String,
    /// Codec: `pcm` or `flac`.
    pub codec: String,
    /// Sample rate in Hz.
    pub rate: u32,
    /// Bits per sample.
    pub bits: u16,
    /// Channels.
    pub channels: u16,
    /// Id for log lines of this acquisition.
    pub log_id: String,
}

/// Acquire one stream; at most once per connection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Acquire {
    /// Server-wide options.
    pub server: ServerSettings,
    /// The stream.
    pub stream: StreamSettings,
    /// Send [`Listeners`] for the stream. Absent from older senders, which don't
    /// know the frame.
    #[serde(default)]
    pub listeners: bool,
    /// The stream is an MPD output's: the daemon controls that MPD itself (since
    /// 2026-12-15). Optional on the wire.
    #[serde(default)]
    pub mpd: Option<MpdControl>,
}

/// Control of an MPD partition by the daemon ([`Acquire::mpd`]): the daemon is an
/// MPD client for the stream, in the place of Snapcast's `meta_mpd.py`. It turns the
/// controllers' `Stream.Control` into MPD commands and MPD's state into the
/// stream's properties, so the sender (an MPD output plugin) sends only audio. The
/// daemon then sends the sender no [`Command`]s, and ignores its [`Properties`].
/// Design: `docs/claude/mpd-design.md`, decision 14.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MpdControl {
    /// Where MPD listens, in the `MPD_HOST` form: `host`, `host:port`,
    /// `[v6]:port` or the path of a local socket (port 6600 if none).
    pub address: String,
    /// MPD's password, if it needs one.
    #[serde(default)]
    pub password: Option<String>,
    /// The name of the sender's output in MPD (`outputname`): the daemon finds
    /// its partition with MPD's `streams` command and follows `moveoutput`.
    pub output: String,
    /// The partition to control instead (`None`: the output's).
    #[serde(default)]
    pub partition: Option<String>,
    /// Pause the partition after that many seconds of playing to nobody (no
    /// listeners on the stream); `None` or 0: never. It never resumes by itself.
    #[serde(default)]
    pub unheard_pause_secs: Option<u32>,
}

/// The daemon acquired the stream.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Acquired {
    /// The port the server listens on.
    pub port: u16,
    /// Bound control port over TCP, if any.
    pub control_tcp_port: Option<u16>,
    /// Bound control port over HTTP, if any.
    pub control_http_port: Option<u16>,
    /// The server-wide options in effect (those of the server's first acquirer).
    pub server: ServerSettings,
}

/// Open a session (instead of [`Acquire`]): play `path` into `stream`, by a
/// session helper the daemon starts and supervises. If a helper already runs for
/// `stream`, the daemon answers with that session (so a restarted media server
/// finds its sessions again). The session starts paused.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenSession {
    /// The Snapcast stream's name.
    pub stream: String,
    /// What to play: an absolute file path or a URI.
    pub path: String,
    /// Stream port of the server.
    pub port: u16,
    /// JSON-RPC port over TCP (renderers control the session there).
    pub control_tcp_port: u16,
    /// The item's location for renderers (dms: its `/res` URL), published as the
    /// stream's metadata `url`: a renderer moved onto the stream reports it.
    /// Optional on the wire (absent from older media servers).
    #[serde(default)]
    pub url: Option<String>,
}

/// The daemon's answer to [`OpenSession`]: the stream exists on the server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionOpened {
    /// The stream's name.
    pub stream: String,
    /// The helper's process id.
    pub pid: u32,
    /// `true`: the helper was already running (the request joined its session).
    pub reused: bool,
}

/// What went wrong, so that the sender can map it to its own errors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ErrorKind {
    /// Another sender feeds this stream.
    StreamTaken,
    /// The server refused to add the stream.
    StreamNotAdded,
    /// A port could not be bound.
    Bind,
    /// The server terminated.
    ServerGone,
    /// The server's command queue is full.
    Busy,
    /// Invalid options.
    InvalidConfig,
    /// Sender and daemon speak different protocol versions.
    Version,
    /// A message that is not allowed here, or a malformed one.
    Protocol,
    /// The session helper couldn't be started, or ended before it was ready.
    SessionFailed,
}

/// An error answer of the daemon. After it, the daemon closes the connection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IpcError {
    /// Kind of the error.
    pub kind: ErrorKind,
    /// Human-readable description.
    pub message: String,
}

impl std::fmt::Display for IpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for IpcError {}

/// What controllers see of the stream (see `server::StreamProperties`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Properties {
    /// Track title.
    pub title: Option<String>,
    /// Artists.
    pub artist: Vec<String>,
    /// Album.
    pub album: Option<String>,
    /// Track length in seconds.
    pub duration_secs: Option<f64>,
    /// Accepts `play`.
    pub can_play: bool,
    /// Accepts `pause` (and `playPause`).
    pub can_pause: bool,
    /// Accepts `next`.
    pub can_go_next: bool,
    /// Accepts `previous`.
    pub can_go_previous: bool,
    /// Accepts `seek` / `setPosition`.
    pub can_seek: bool,
    /// `playing`, `paused`, `stopped`, or `None`: not reported.
    pub playback: Option<String>,
    /// Playback position in seconds. Optional on the wire (absent from older
    /// peers).
    #[serde(default)]
    pub position_secs: Option<f64>,
    /// The media's location (metadata `url`). Optional on the wire.
    #[serde(default)]
    pub url: Option<String>,
    /// Album artists (metadata `albumArtist`). Optional on the wire (since
    /// 2026-12-15, as all fields below).
    #[serde(default)]
    pub album_artist: Vec<String>,
    /// The track number on the album disc (metadata `trackNumber`).
    #[serde(default)]
    pub track_number: Option<u32>,
    /// An image of the track or album (metadata `artUrl`).
    #[serde(default)]
    pub art_url: Option<String>,
    /// Repeat mode: `none`, `track`, `playlist`, or `None`: not reported.
    #[serde(default)]
    pub loop_status: Option<String>,
    /// Random order, `None`: not reported.
    #[serde(default)]
    pub shuffle: Option<bool>,
    /// The player's own volume in percent, 0–100, `None`: not reported.
    #[serde(default)]
    pub volume: Option<u8>,
    /// The player's mute state, `None`: not reported.
    #[serde(default)]
    pub mute: Option<bool>,
}

/// A player command from a controller for the stream (JSON-RPC `Stream.Control`,
/// or `Stream.SetProperty` as the command `setProperty` with `params`
/// `{"property", "value"}`: see `server::StreamCommand::SET_PROPERTY`).
///
/// Build it with [`Command::new`], which fills the deprecated `params_json` too.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Command {
    /// The command, as the controller sent it (`play`, `next`, `seek`, …).
    pub command: String,
    /// Its parameters, `null` if none. Absent from daemons before 2026-12-15,
    /// which sent only `params_json`.
    #[serde(default)]
    pub params: serde_json::Value,
    /// **Deprecated** (2026-12-15): the parameters as JSON text. The daemon still
    /// sends it for older senders, which require it; readers use `params` (see
    /// [`Command::params`]). Goes away with the next protocol version.
    #[serde(default)]
    pub params_json: String,
}

impl Command {
    /// A command with `params`, filling the deprecated `params_json` as well.
    pub fn new(command: impl Into<String>, params: serde_json::Value) -> Self {
        Self {
            command: command.into(),
            params_json: params.to_string(),
            params,
        }
    }

    /// The parameters: `params`, or, from a daemon before 2026-12-15 that sent
    /// only `params_json`, those parsed (`null` if they are no JSON).
    pub fn params(&self) -> serde_json::Value {
        if self.params.is_null() && !self.params_json.trim().is_empty() {
            serde_json::from_str(&self.params_json).unwrap_or(serde_json::Value::Null)
        } else {
            self.params.clone()
        }
    }
}

/// The stream's listeners: connected clients in a group that plays it (see
/// `server::StreamHandle::on_listeners`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listeners {
    /// How many.
    pub count: u32,
}

/// A message of the protocol.
#[derive(Debug, Clone, PartialEq)]
pub enum Message {
    /// Sender → daemon, first.
    Hello(Hello),
    /// Daemon → sender, answer to `Hello`.
    Welcome(Welcome),
    /// Sender → daemon.
    Acquire(Acquire),
    /// Daemon → sender, answer to `Acquire`.
    Acquired(Acquired),
    /// Daemon → sender; the daemon closes the connection afterwards.
    Error(IpcError),
    /// Sender → daemon, after `Acquired`: the stream's properties (replace the
    /// previous ones).
    Properties(Properties),
    /// Daemon → sender, after `Acquired`: a controller's command for the stream.
    Command(Command),
    /// Daemon → sender, after `Acquired` (if asked for): the stream's listeners
    /// changed.
    Listeners(Listeners),
    /// Media server → daemon, after `Welcome` (instead of `Acquire`).
    OpenSession(OpenSession),
    /// Daemon → media server, answer to `OpenSession`.
    SessionOpened(SessionOpened),
    /// Sender → daemon: interleaved little-endian PCM in the acquired format.
    Pcm {
        /// Server time ([`crate::now_usec`]) of the first frame in `data`.
        timestamp_usec: i64,
        /// The samples.
        data: Vec<u8>,
    },
}

const HELLO: u8 = 1;
const WELCOME: u8 = 2;
const ACQUIRE: u8 = 3;
const ACQUIRED: u8 = 4;
const ERROR: u8 = 5;
const PCM: u8 = 6;
const PROPERTIES: u8 = 7;
const COMMAND: u8 = 8;
const OPEN_SESSION: u8 = 9;
const SESSION_OPENED: u8 = 10;
const LISTENERS: u8 = 11;

fn json<T: serde::de::DeserializeOwned>(payload: &[u8]) -> io::Result<T> {
    serde_json::from_slice(payload).map_err(io::Error::from)
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

/// Write `message` as one frame (a single `write_all`).
pub fn write_message(w: &mut impl Write, message: &Message) -> io::Result<()> {
    let (kind, payload) = match message {
        Message::Hello(m) => (HELLO, serde_json::to_vec(m)?),
        Message::Welcome(m) => (WELCOME, serde_json::to_vec(m)?),
        Message::Acquire(m) => (ACQUIRE, serde_json::to_vec(m)?),
        Message::Acquired(m) => (ACQUIRED, serde_json::to_vec(m)?),
        Message::Error(m) => (ERROR, serde_json::to_vec(m)?),
        Message::Properties(m) => (PROPERTIES, serde_json::to_vec(m)?),
        Message::Command(m) => (COMMAND, serde_json::to_vec(m)?),
        Message::OpenSession(m) => (OPEN_SESSION, serde_json::to_vec(m)?),
        Message::SessionOpened(m) => (SESSION_OPENED, serde_json::to_vec(m)?),
        Message::Listeners(m) => (LISTENERS, serde_json::to_vec(m)?),
        Message::Pcm {
            timestamp_usec,
            data,
        } => {
            let mut payload = Vec::with_capacity(8 + data.len());
            payload.extend_from_slice(&timestamp_usec.to_le_bytes());
            payload.extend_from_slice(data);
            (PCM, payload)
        }
    };
    if payload.len() > MAX_FRAME_LEN {
        return Err(invalid(format!(
            "frame of {} bytes exceeds {MAX_FRAME_LEN}",
            payload.len()
        )));
    }
    let len = u32::try_from(payload.len()).map_err(|_| invalid("frame too long"))?;
    let mut frame = Vec::with_capacity(5 + payload.len());
    frame.push(kind);
    frame.extend_from_slice(&len.to_le_bytes());
    frame.extend_from_slice(&payload);
    w.write_all(&frame)?;
    w.flush()
}

/// Read one frame. `Ok(None)` when the peer closed the connection between frames.
pub fn read_message(r: &mut impl Read) -> io::Result<Option<Message>> {
    let mut header = [0u8; 5];
    match r.read_exact(&mut header[..1]) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    r.read_exact(&mut header[1..])?;
    let len = u32::from_le_bytes([header[1], header[2], header[3], header[4]]) as usize;
    if len > MAX_FRAME_LEN {
        return Err(invalid(format!(
            "frame of {len} bytes exceeds {MAX_FRAME_LEN}"
        )));
    }
    let mut payload = vec![0u8; len];
    r.read_exact(&mut payload)?;
    Ok(Some(match header[0] {
        HELLO => Message::Hello(json(&payload)?),
        WELCOME => Message::Welcome(json(&payload)?),
        ACQUIRE => Message::Acquire(json(&payload)?),
        ACQUIRED => Message::Acquired(json(&payload)?),
        ERROR => Message::Error(json(&payload)?),
        PROPERTIES => Message::Properties(json(&payload)?),
        COMMAND => Message::Command(json(&payload)?),
        OPEN_SESSION => Message::OpenSession(json(&payload)?),
        SESSION_OPENED => Message::SessionOpened(json(&payload)?),
        LISTENERS => Message::Listeners(json(&payload)?),
        PCM => {
            let Some((timestamp, data)) = payload.split_first_chunk::<8>() else {
                return Err(invalid("PCM frame without timestamp"));
            };
            Message::Pcm {
                timestamp_usec: i64::from_le_bytes(*timestamp),
                data: data.to_vec(),
            }
        }
        other => return Err(invalid(format!("unknown frame type {other}"))),
    }))
}

#[cfg(feature = "server")]
mod convert {
    //! Between the wire types and the engine's server types.

    use super::{Command, ErrorKind, IpcError, Properties, ServerSettings, StreamSettings};
    use crate::server::{
        ControlOptions, LoopStatus, Mode, PlaybackStatus, ServerOptions, StreamCommand,
        StreamControls, StreamMetadata, StreamOptions, StreamProperties,
    };
    use crate::{EngineError, PcmFormat};

    impl ServerSettings {
        /// The wire form of `options` (the mode stays on the sender's side).
        pub fn from_options(options: &ServerOptions) -> Self {
            Self {
                port: options.port,
                buffer_ms: options.buffer_ms,
                mdns_name: options.mdns_name.clone(),
                control_tcp_port: options.control.tcp_port,
                control_http_port: options.control.http_port,
                snapweb_dir: options.control.snapweb_dir.clone(),
            }
        }

        /// The engine options, with [`Mode::Embedded`]: in the daemon, the
        /// server runs in the daemon's process.
        pub fn to_options(&self) -> ServerOptions {
            ServerOptions {
                port: self.port,
                buffer_ms: self.buffer_ms,
                mdns_name: self.mdns_name.clone(),
                control: ControlOptions {
                    tcp_port: self.control_tcp_port,
                    http_port: self.control_http_port,
                    snapweb_dir: self.snapweb_dir.clone(),
                },
                mode: Mode::Embedded,
                // The daemon's own settings apply (it overrides these).
                stream_linger: Some(crate::server::DEFAULT_STREAM_LINGER),
                state_file: None,
            }
        }
    }

    impl StreamSettings {
        /// The wire form of `options`.
        pub fn from_options(options: &StreamOptions) -> Self {
            Self {
                name: options.name.clone(),
                codec: options.codec.clone(),
                rate: options.format.rate,
                bits: options.format.bits,
                channels: options.format.channels,
                log_id: options.log_id.clone(),
            }
        }

        /// The engine options.
        pub fn to_options(&self) -> StreamOptions {
            StreamOptions {
                name: self.name.clone(),
                codec: self.codec.clone(),
                format: PcmFormat {
                    rate: self.rate,
                    bits: self.bits,
                    channels: self.channels,
                },
                log_id: self.log_id.clone(),
            }
        }
    }

    impl From<&StreamProperties> for Properties {
        fn from(p: &StreamProperties) -> Self {
            Self {
                title: p.metadata.title.clone(),
                artist: p.metadata.artist.clone(),
                album: p.metadata.album.clone(),
                duration_secs: p.metadata.duration_secs,
                can_play: p.controls.play,
                can_pause: p.controls.pause,
                can_go_next: p.controls.next,
                can_go_previous: p.controls.previous,
                can_seek: p.controls.seek,
                playback: p.playback.map(|s| s.as_str().to_owned()),
                position_secs: p.position_secs,
                url: p.metadata.url.clone(),
                album_artist: p.metadata.album_artist.clone(),
                track_number: p.metadata.track_number,
                art_url: p.metadata.art_url.clone(),
                loop_status: p.loop_status.map(|l| l.as_str().to_owned()),
                shuffle: p.shuffle,
                volume: p.volume,
                mute: p.mute,
            }
        }
    }

    impl From<&Properties> for StreamProperties {
        /// An unknown `playback` or `loop_status` value counts as not reported.
        fn from(p: &Properties) -> Self {
            Self {
                metadata: StreamMetadata {
                    title: p.title.clone(),
                    artist: p.artist.clone(),
                    album: p.album.clone(),
                    duration_secs: p.duration_secs,
                    url: p.url.clone(),
                    album_artist: p.album_artist.clone(),
                    track_number: p.track_number,
                    art_url: p.art_url.clone(),
                },
                controls: StreamControls {
                    play: p.can_play,
                    pause: p.can_pause,
                    next: p.can_go_next,
                    previous: p.can_go_previous,
                    seek: p.can_seek,
                },
                playback: p.playback.as_deref().and_then(PlaybackStatus::from_str),
                position_secs: p.position_secs,
                loop_status: p.loop_status.as_deref().and_then(LoopStatus::from_str),
                shuffle: p.shuffle,
                volume: p.volume,
                mute: p.mute,
            }
        }
    }

    impl From<&StreamCommand> for Command {
        fn from(c: &StreamCommand) -> Self {
            Self::new(c.command.clone(), c.params.clone())
        }
    }

    impl From<Command> for StreamCommand {
        fn from(c: Command) -> Self {
            Self {
                params: c.params(),
                command: c.command,
            }
        }
    }

    impl From<&EngineError> for IpcError {
        fn from(e: &EngineError) -> Self {
            let kind = match e {
                EngineError::StreamTaken(_) => ErrorKind::StreamTaken,
                EngineError::StreamNotAdded { .. } => ErrorKind::StreamNotAdded,
                EngineError::Bind(..) => ErrorKind::Bind,
                EngineError::ServerGone => ErrorKind::ServerGone,
                EngineError::Busy => ErrorKind::Busy,
                EngineError::Daemon(_) => ErrorKind::Protocol,
                _ => ErrorKind::InvalidConfig,
            };
            Self {
                kind,
                message: e.to_string(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn socket_paths_beyond_the_unix_limit_are_a_configuration_error() {
        let ok = socket_path(Path::new("/run/user/1000/gst-snapcast"));
        assert!(check_socket_path(&ok).is_ok());
        let long = Path::new("/").join("x".repeat(MAX_SOCKET_PATH));
        let err = check_socket_path(&long).unwrap_err();
        assert!(matches!(err, EngineError::InvalidConfig(_)), "{err}");
        assert!(err.to_string().contains("XDG_RUNTIME_DIR"), "{err}");
        let exact = Path::new("/").join("x".repeat(MAX_SOCKET_PATH - 1));
        assert!(
            check_socket_path(&exact).is_ok(),
            "{MAX_SOCKET_PATH} bytes fit"
        );
    }

    fn round_trip(message: Message) {
        let mut buf = Vec::new();
        write_message(&mut buf, &message).unwrap();
        let mut r = buf.as_slice();
        assert_eq!(read_message(&mut r).unwrap(), Some(message));
        assert_eq!(
            read_message(&mut r).unwrap(),
            None,
            "clean end after a frame"
        );
    }

    fn settings() -> (ServerSettings, StreamSettings) {
        (
            ServerSettings {
                port: 1704,
                buffer_ms: 1000,
                mdns_name: Some("Living room".into()),
                control_tcp_port: Some(1705),
                control_http_port: None,
                snapweb_dir: Some("/usr/share/snapweb".into()),
            },
            StreamSettings {
                name: "music".into(),
                codec: "flac".into(),
                rate: 48000,
                bits: 16,
                channels: 2,
                log_id: "snapsink0".into(),
            },
        )
    }

    #[test]
    fn every_message_survives_a_round_trip() {
        let (server, stream) = settings();
        round_trip(Message::Hello(Hello {
            version: PROTOCOL_VERSION,
            pid: 42,
            log_id: "snapsink0".into(),
        }));
        round_trip(Message::Welcome(Welcome {
            version: PROTOCOL_VERSION,
            daemon_version: "0.1.0".into(),
        }));
        round_trip(Message::Acquire(Acquire {
            server: server.clone(),
            stream: stream.clone(),
            listeners: true,
            mpd: None,
        }));
        round_trip(Message::Acquire(Acquire {
            server: server.clone(),
            stream,
            listeners: false,
            mpd: Some(MpdControl {
                address: "/run/mpd/socket".into(),
                password: Some("secret".into()),
                output: "Snapcast (rooms)".into(),
                partition: None,
                unheard_pause_secs: Some(5),
            }),
        }));
        round_trip(Message::Acquired(Acquired {
            port: 1704,
            control_tcp_port: Some(1705),
            control_http_port: None,
            server,
        }));
        round_trip(Message::OpenSession(OpenSession {
            stream: "dms-1beb47250b8a".into(),
            path: "/music/02 Cieli del nord.flac".into(),
            port: 1704,
            control_tcp_port: 1705,
            url: Some("http://192.168.10.139:1338/res?path=02.flac".into()),
        }));
        round_trip(Message::SessionOpened(SessionOpened {
            stream: "dms-1beb47250b8a".into(),
            pid: 4711,
            reused: true,
        }));
        round_trip(Message::Error(IpcError {
            kind: ErrorKind::StreamTaken,
            message: "stream 'music' is already in use".into(),
        }));
        round_trip(Message::Properties(Properties {
            title: Some("Song".into()),
            artist: vec!["Band".into()],
            album: None,
            duration_secs: Some(201.5),
            can_play: true,
            can_go_next: true,
            playback: Some("playing".into()),
            album_artist: vec!["Various".into()],
            track_number: Some(6),
            art_url: Some("http://host/cover.jpg".into()),
            loop_status: Some("playlist".into()),
            shuffle: Some(false),
            volume: Some(80),
            mute: Some(true),
            ..Properties::default()
        }));
        round_trip(Message::Command(Command::new(
            "seek",
            serde_json::json!({"offset": 30}),
        )));
        round_trip(Message::Listeners(Listeners { count: 2 }));
        round_trip(Message::Pcm {
            timestamp_usec: -5,
            data: vec![1, 2, 3, 4],
        });
        round_trip(Message::Pcm {
            timestamp_usec: i64::MAX,
            data: Vec::new(),
        });
    }

    #[test]
    fn an_older_senders_acquire_asks_for_no_listeners() {
        let (server, stream) = settings();
        let mut json = serde_json::to_value(Acquire {
            server,
            stream,
            listeners: true,
            mpd: None,
        })
        .unwrap();
        json.as_object_mut().unwrap().remove("listeners");
        json.as_object_mut().unwrap().remove("mpd");
        let acquire: Acquire = serde_json::from_value(json).unwrap();
        assert!(!acquire.listeners);
        assert_eq!(acquire.mpd, None);
    }

    #[test]
    fn an_mpd_output_names_only_the_address_and_its_output() {
        // What the MPD output plugin sends at least (the C++ side).
        let mpd: MpdControl =
            serde_json::from_str(r#"{"address":"localhost:6600","output":"Snapcast"}"#).unwrap();
        assert_eq!(mpd.password, None);
        assert_eq!(mpd.partition, None);
        assert_eq!(mpd.unheard_pause_secs, None);
    }

    #[test]
    fn an_older_media_servers_open_session_has_no_url() {
        // dms before 2026-12-03 sent these four fields only.
        let open: OpenSession = serde_json::from_str(
            r#"{"stream":"dms-1","path":"/m/a.flac","port":1704,"control_tcp_port":1705}"#,
        )
        .unwrap();
        assert_eq!(open.url, None);
    }

    #[test]
    fn commands_carry_params_and_the_deprecated_params_json() {
        let command = Command::new("seek", serde_json::json!({"offset": 30}));
        let json = serde_json::to_value(&command).unwrap();
        assert_eq!(json["params"], serde_json::json!({"offset": 30}));
        assert_eq!(
            json["params_json"], r#"{"offset":30}"#,
            "older senders need it"
        );
        // A daemon before 2026-12-15 sent only `params_json`.
        let old: Command =
            serde_json::from_str(r#"{"command":"seek","params_json":"{\"offset\":30}"}"#).unwrap();
        assert_eq!(old.params(), serde_json::json!({"offset": 30}));
        // A future daemon may send only `params`.
        let new: Command = serde_json::from_str(r#"{"command":"next","params":{}}"#).unwrap();
        assert_eq!(new.params(), serde_json::json!({}));
        assert_eq!(new.params_json, "");
    }

    #[test]
    fn older_properties_have_none_of_the_newer_fields() {
        // A sender before 2026-12-15 sent these fields only.
        let p: Properties = serde_json::from_str(
            r#"{"title":"Song","artist":[],"album":null,"duration_secs":null,
                "can_play":true,"can_pause":true,"can_go_next":false,
                "can_go_previous":false,"can_seek":false,"playback":"paused"}"#,
        )
        .unwrap();
        assert!(p.album_artist.is_empty());
        assert_eq!(
            (p.track_number, p.loop_status, p.shuffle, p.volume, p.mute),
            (None, None, None, None, None)
        );
    }

    #[cfg(feature = "server")]
    #[test]
    fn properties_convert_both_ways_and_ignore_unknown_loop_status() {
        use crate::server::{LoopStatus, StreamProperties};
        let wire = Properties {
            loop_status: Some("track".into()),
            volume: Some(40),
            album_artist: vec!["A".into()],
            ..Properties::default()
        };
        let engine = StreamProperties::from(&wire);
        assert_eq!(engine.loop_status, Some(LoopStatus::Track));
        assert_eq!(engine.metadata.album_artist, vec!["A".to_owned()]);
        assert_eq!(Properties::from(&engine), wire);
        let unknown = Properties {
            loop_status: Some("sometimes".into()),
            ..Properties::default()
        };
        assert_eq!(StreamProperties::from(&unknown).loop_status, None);
    }

    #[test]
    fn a_pcm_frame_is_type_length_timestamp_samples() {
        let mut buf = Vec::new();
        write_message(
            &mut buf,
            &Message::Pcm {
                timestamp_usec: 0x0102,
                data: vec![0xaa, 0xbb],
            },
        )
        .unwrap();
        assert_eq!(
            buf,
            [6, 10, 0, 0, 0, 0x02, 0x01, 0, 0, 0, 0, 0, 0, 0xaa, 0xbb]
        );
    }

    #[test]
    fn bad_frames_are_errors() {
        // Unknown type.
        assert!(read_message(&mut [99u8, 0, 0, 0, 0].as_slice()).is_err());
        // Too long.
        let len = (MAX_FRAME_LEN as u32 + 1).to_le_bytes();
        assert!(read_message(&mut [PCM, len[0], len[1], len[2], len[3]].as_slice()).is_err());
        // PCM without a timestamp.
        assert!(read_message(&mut [PCM, 2, 0, 0, 0, 1, 2].as_slice()).is_err());
        // Truncated inside a frame (not a clean end).
        assert!(read_message(&mut [HELLO, 10, 0, 0, 0, b'{'].as_slice()).is_err());
        // Malformed JSON.
        assert!(read_message(&mut [HELLO, 2, 0, 0, 0, b'{', b'x'].as_slice()).is_err());
    }

    #[test]
    fn paths_live_in_the_users_runtime_dir() {
        let dir = Path::new("/run/user/1000/gst-snapcast");
        assert_eq!(
            socket_path(dir),
            Path::new("/run/user/1000/gst-snapcast/daemon.sock")
        );
        assert_eq!(
            lock_path(dir),
            Path::new("/run/user/1000/gst-snapcast/daemon.lock")
        );
    }
}
