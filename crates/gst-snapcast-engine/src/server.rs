//! Embedded Snapcast server, shared by all senders in a process.
//!
//! [`acquire_stream`] returns a [`StreamHandle`] for one named stream of the
//! server listening on a given port. The first acquisition for a port creates
//! and starts the server; it is stopped when the last handle is dropped.
//!
//! # Several streams per server
//!
//! The first acquisition creates the server with its stream; acquiring another
//! stream name on the same port adds that stream to the running server
//! (`ServerCommand::AddAudioStream`). Each stream has its own codec and format.
//! A released stream stays on the server, unclaimed, for
//! [`ServerOptions::stream_linger`] (default [`DEFAULT_STREAM_LINGER`]), so
//! clients keep their stream assignment when a sender restarts. If nobody
//! re-acquires it meanwhile, it is removed: a server that lives long and gets a
//! new stream name per item (the DLNA PoC's sessions) doesn't collect dead
//! streams. Re-acquiring it with another codec or format replaces it: the old one
//! is removed (groups playing it are left without a stream) and a new one is
//! added.
//!
//! # Listeners
//!
//! [`StreamHandle::on_listeners`] reports how many connected clients are in a
//! group that plays the stream, whenever that number changes: an application can
//! pause a stream nobody hears (the DLNA PoC's sessions do, `docs/session-sender.md`).
//! A task per server counts them from the server's status after each event that
//! may change them (a client connects or leaves, a group changes its stream or its
//! clients), and every [`LISTENER_POLL`] in case an event was dropped.
//!
//! # Control API (feature `control`)
//!
//! With [`ServerOptions::control`], the server also serves the Snapcast JSON-RPC
//! control API (`snapcast-control`): over TCP, and over HTTP/WebSocket together with
//! Snapweb's files, so that Snapweb, Snapdroid or Home Assistant can manage clients,
//! groups and volumes. It belongs to the shared server: the first acquirer of a port
//! configures it, and it stops with the server.

mod state_file;

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, Weak};

use snapcast_server::{
    AudioData, AudioFrame, ServerCommand, ServerConfig, ServerEvent, SnapServer, StreamConfig,
};
use tokio::sync::{mpsc, oneshot};
use tracing::Instrument;

use crate::{EngineError, PcmFormat, runtime};

/// How long [`acquire_stream`] waits for a running server to add a stream.
const ADD_STREAM_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

/// Codec used when none is configured. PCM has no encoder delay and is
/// understood by every Snapcast client.
pub const DEFAULT_CODEC: &str = "pcm";

/// How long a released stream stays on its server by default
/// ([`ServerOptions::stream_linger`]): long enough for a sender that restarts
/// (a pipeline going through READY, an application restarting) to keep its
/// clients.
pub const DEFAULT_STREAM_LINGER: std::time::Duration = std::time::Duration::from_secs(60);

/// Distinguishes releases of a stream, so that a removal scheduled for an old
/// release doesn't remove a stream that was re-acquired and released again.
static RELEASES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Server-wide options. Only the first acquirer of a port decides them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerOptions {
    /// TCP port to listen on. `0` binds an ephemeral port and never shares the
    /// server with other acquirers (useful for tests).
    pub port: u16,
    /// End-to-end buffer in milliseconds announced to clients.
    pub buffer_ms: u32,
    /// Announce the server via mDNS (`_snapcast._tcp`) under this instance name, so
    /// clients find it without a host name (`None`: don't). Servers on an ephemeral
    /// port (`port == 0`) are never announced.
    pub mdns_name: Option<String>,
    /// The JSON-RPC control API (default: off). Served only with the feature
    /// `control`, or by the shared server daemon.
    pub control: ControlOptions,
    /// Where the server runs (default: [`Mode::Embedded`]).
    pub mode: Mode,
    /// How long a released stream stays on the server before it is removed,
    /// unless it is acquired again meanwhile (default [`DEFAULT_STREAM_LINGER`];
    /// `None`: until the server stops). The shared server daemon uses its own
    /// setting (`--stream-linger-secs`), not the sender's.
    pub stream_linger: Option<std::time::Duration>,
    /// Where the server keeps its state: the clients' names, volumes and
    /// latencies and the groups (default `None`: only in memory, lost when the
    /// server stops). Loaded when the server starts, saved after every change
    /// (at most every 250 ms, atomically); a file that isn't a state is moved
    /// aside (`.bad`). The shared server daemon uses its own setting
    /// (`--state-dir`), not the sender's.
    pub state_file: Option<std::path::PathBuf>,
}

/// Where the server of an acquisition runs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Mode {
    /// In the shared server daemon of the user if one runs, otherwise embedded
    /// (with a log line saying why).
    Auto,
    /// In the shared server daemon of the user (`gst-snapcast-daemon`, feature
    /// `shared`, Unix); an error if there is none.
    Shared,
    /// In this process, shared by the acquisitions of this process.
    #[default]
    Embedded,
}

impl Default for ServerOptions {
    fn default() -> Self {
        Self {
            port: snapcast_server::DEFAULT_STREAM_PORT,
            buffer_ms: 1000,
            mdns_name: None,
            control: ControlOptions::default(),
            mode: Mode::default(),
            stream_linger: Some(DEFAULT_STREAM_LINGER),
            state_file: None,
        }
    }
}

/// Where the server offers the JSON-RPC control API. Ports are bound on all
/// interfaces and need no authentication: anyone who can reach them controls the
/// server. With [`ServerOptions::mdns_name`], they are announced too
/// (`_snapcast-ctrl._tcp`, `_snapcast-http._tcp`, as the C++ snapserver does).
/// An embedded server serves them only with the feature `control`; without it
/// they are ignored with a warning.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ControlOptions {
    /// JSON-RPC over TCP (Snapcast's default is 1705). `None`: off; `Some(0)`: an
    /// ephemeral port (see [`StreamHandle::control_tcp_port`]).
    pub tcp_port: Option<u16>,
    /// JSON-RPC over HTTP POST and WebSocket at `/jsonrpc`, plus `snapweb_dir`
    /// (Snapcast's default is 1780). `None`: off; `Some(0)`: an ephemeral port.
    pub http_port: Option<u16>,
    /// Static files served over HTTP for every other path, normally Snapweb's
    /// release files (Debian's `/usr/share/snapserver/snapweb` is only a placeholder).
    pub snapweb_dir: Option<std::path::PathBuf>,
}

/// Track information of a stream, shown by controllers such as Snapweb
/// (Snapcast stream property `metadata`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StreamMetadata {
    /// Track title.
    pub title: Option<String>,
    /// Artists.
    pub artist: Vec<String>,
    /// Album.
    pub album: Option<String>,
    /// Track length in seconds.
    pub duration_secs: Option<f64>,
    /// The location of the media (Snapcast's `url`), e.g. the URL a renderer
    /// that is moved onto the stream reports to its control point.
    pub url: Option<String>,
    /// Album artists (Snapcast's `albumArtist`).
    pub album_artist: Vec<String>,
    /// The track number on the album disc (Snapcast's `trackNumber`).
    pub track_number: Option<u32>,
    /// The location of an image of the track or album (Snapcast's `artUrl`).
    pub art_url: Option<String>,
}

impl StreamMetadata {
    fn to_json(&self) -> serde_json::Value {
        let mut metadata = serde_json::Map::new();
        if let Some(title) = &self.title {
            metadata.insert("title".into(), title.clone().into());
        }
        if !self.artist.is_empty() {
            metadata.insert("artist".into(), self.artist.clone().into());
        }
        if let Some(album) = &self.album {
            metadata.insert("album".into(), album.clone().into());
        }
        if let Some(duration) = self.duration_secs {
            metadata.insert("duration".into(), duration.into());
        }
        if let Some(url) = &self.url {
            metadata.insert("url".into(), url.clone().into());
        }
        if !self.album_artist.is_empty() {
            metadata.insert("albumArtist".into(), self.album_artist.clone().into());
        }
        if let Some(track) = self.track_number {
            metadata.insert("trackNumber".into(), track.into());
        }
        if let Some(art_url) = &self.art_url {
            metadata.insert("artUrl".into(), art_url.clone().into());
        }
        metadata.into()
    }
}

/// Player commands a stream accepts from controllers (Snapcast `canPlay`,
/// `canPause`, `canGoNext`, `canGoPrevious`, `canSeek`). Controllers such as
/// Snapweb show the matching buttons; the commands arrive through
/// [`StreamHandle::on_command`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StreamControls {
    /// `play`.
    pub play: bool,
    /// `pause` (and `playPause`).
    pub pause: bool,
    /// `next`.
    pub next: bool,
    /// `previous`.
    pub previous: bool,
    /// `seek` / `setPosition`.
    pub seek: bool,
}

impl StreamControls {
    /// Whether any command is accepted (Snapcast `canControl`).
    pub fn any(&self) -> bool {
        self.play || self.pause || self.next || self.previous || self.seek
    }
}

/// Playback state of a stream, as shown by controllers (`playbackStatus`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackStatus {
    /// Playing.
    Playing,
    /// Paused.
    Paused,
    /// Stopped.
    Stopped,
}

impl PlaybackStatus {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Playing => "playing",
            Self::Paused => "paused",
            Self::Stopped => "stopped",
        }
    }

    #[cfg_attr(not(feature = "shared"), allow(dead_code))]
    pub(crate) fn from_str(s: &str) -> Option<Self> {
        match s {
            "playing" => Some(Self::Playing),
            "paused" => Some(Self::Paused),
            "stopped" => Some(Self::Stopped),
            _ => None,
        }
    }
}

/// The repeat mode of a stream's player (`loopStatus`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoopStatus {
    /// Playback stops after the last track.
    None,
    /// The current track repeats.
    Track,
    /// The playlist repeats.
    Playlist,
}

impl LoopStatus {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Track => "track",
            Self::Playlist => "playlist",
        }
    }

    #[cfg_attr(not(feature = "shared"), allow(dead_code))]
    pub(crate) fn from_str(s: &str) -> Option<Self> {
        match s {
            "none" => Some(Self::None),
            "track" => Some(Self::Track),
            "playlist" => Some(Self::Playlist),
            _ => None,
        }
    }
}

/// What controllers see of a stream (its Snapcast `properties`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StreamProperties {
    /// Track information.
    pub metadata: StreamMetadata,
    /// Accepted player commands.
    pub controls: StreamControls,
    /// Playback state (`None`: not reported).
    pub playback: Option<PlaybackStatus>,
    /// Playback position in seconds (`None`: not reported), as Snapcast's
    /// `position` property. Listeners hear it about the server buffer later.
    pub position_secs: Option<f64>,
    /// Repeat mode (`None`: not reported).
    pub loop_status: Option<LoopStatus>,
    /// Random order (`None`: not reported).
    pub shuffle: Option<bool>,
    /// The player's own volume in percent, 0–100 (`None`: not reported). It
    /// applies to every room on the stream; each room's volume is separate.
    pub volume: Option<u8>,
    /// The player's mute state (`None`: not reported).
    pub mute: Option<bool>,
}

impl StreamProperties {
    /// The stream `properties` object of the Snapcast control API.
    fn to_map(&self) -> HashMap<String, serde_json::Value> {
        let c = &self.controls;
        let mut map = HashMap::from([
            ("metadata".to_owned(), self.metadata.to_json()),
            ("canControl".to_owned(), c.any().into()),
            ("canPlay".to_owned(), c.play.into()),
            ("canPause".to_owned(), c.pause.into()),
            ("canGoNext".to_owned(), c.next.into()),
            ("canGoPrevious".to_owned(), c.previous.into()),
            ("canSeek".to_owned(), c.seek.into()),
        ]);
        if let Some(playback) = self.playback {
            map.insert("playbackStatus".to_owned(), playback.as_str().into());
        }
        if let Some(position) = self.position_secs {
            map.insert("position".to_owned(), position.into());
        }
        if let Some(loop_status) = self.loop_status {
            map.insert("loopStatus".to_owned(), loop_status.as_str().into());
        }
        if let Some(shuffle) = self.shuffle {
            map.insert("shuffle".to_owned(), shuffle.into());
        }
        if let Some(volume) = self.volume {
            map.insert("volume".to_owned(), volume.min(100).into());
        }
        if let Some(mute) = self.mute {
            map.insert("mute".to_owned(), mute.into());
        }
        map
    }
}

/// A player command for a stream from a controller: JSON-RPC `Stream.Control`,
/// or `Stream.SetProperty` as the command [`StreamCommand::SET_PROPERTY`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamCommand {
    /// The command: `play`, `pause`, `playPause`, `stop`, `next`, `previous`,
    /// `seek`, `setPosition`, … (as the controller sent it), or `setProperty`.
    pub command: String,
    /// Its parameters (`null` if none), e.g. `{"offset":30}` for `seek`,
    /// `{"position":90}` for `setPosition` or
    /// `{"property":"volume","value":40}` for `setProperty`.
    pub params: serde_json::Value,
}

impl StreamCommand {
    /// The command for a controller's `Stream.SetProperty`: a player property
    /// to set (`loopStatus`, `shuffle`, `volume`, `mute`, `rate`), with
    /// `params` `{"property": …, "value": …}`. The server has checked the value
    /// (`loopStatus` one of `none`/`track`/`playlist`, `shuffle` and `mute`
    /// booleans, `volume` an integer, `rate` a number); the stream's owner
    /// applies it and reports the new state with the stream's properties, or
    /// ignores what it can't do.
    pub const SET_PROPERTY: &str = "setProperty";

    /// A [`Self::SET_PROPERTY`] command.
    pub fn set_property(property: impl Into<String>, value: serde_json::Value) -> Self {
        Self {
            command: Self::SET_PROPERTY.into(),
            params: serde_json::json!({ "property": property.into(), "value": value }),
        }
    }

    /// The property and its value, if this is a [`Self::SET_PROPERTY`] command.
    pub fn as_set_property(&self) -> Option<(&str, &serde_json::Value)> {
        if self.command != Self::SET_PROPERTY {
            return None;
        }
        let property = self.params.get("property")?.as_str()?;
        Some((property, self.params.get("value")?))
    }
}

/// Receives the commands for one stream; runs on the engine runtime, so it must
/// not block.
pub(crate) type CommandHandler = Arc<dyn Fn(StreamCommand) + Send + Sync>;
/// Command handlers by stream name.
type CommandHandlers = Arc<Mutex<HashMap<String, CommandHandler>>>;

/// Receives a stream's listener count; runs on the engine runtime (or a shared
/// stream's reader thread), so it must not block.
pub(crate) type ListenerHandler = Arc<dyn Fn(u32) + Send + Sync>;

/// How often the listeners are counted without an event (the server drops events
/// when its event queue is full).
pub const LISTENER_POLL: std::time::Duration = std::time::Duration::from_secs(2);

/// The streams whose listeners someone wants to know, by name, with the count each
/// handler was told last.
#[derive(Default)]
struct ListenerWatch {
    handlers: Mutex<HashMap<String, (ListenerHandler, Option<u32>)>>,
    /// Count again (an event, or a new handler).
    changed: tokio::sync::Notify,
}

/// Per-stream options.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamOptions {
    /// Stream name (Snapcast stream id).
    pub name: String,
    /// Codec: `"pcm"` or `"flac"`.
    pub codec: String,
    /// PCM format of the data passed to [`StreamHandle::send_pcm`].
    pub format: PcmFormat,
    /// Id for log lines of this acquisition (e.g. the element name), as the
    /// [`crate::LOG_ID_FIELD`] of its span. Empty: none. The server itself is
    /// shared and logs as `snapserver:<port>`.
    pub log_id: String,
}

struct StreamSlot {
    tx: mpsc::Sender<AudioFrame>,
    codec: String,
    format: PcmFormat,
    claimed: bool,
    /// The release this slot waits in (see [`RELEASES`]), `None` while claimed.
    released: Option<u64>,
}

/// A running server. Dropped (and thereby stopped) with its last [`StreamHandle`].
struct ServerEntry {
    requested_port: u16,
    /// The options of the acquisition that started the server.
    options: ServerOptions,
    local_port: u16,
    cmd_tx: mpsc::Sender<ServerCommand>,
    streams: Mutex<HashMap<String, StreamSlot>>,
    /// The mDNS announcement, withdrawn together with the server.
    _announcement: Option<crate::mdns::Announcement>,
    /// Bound control ports (TCP, HTTP).
    control_ports: (Option<u16>, Option<u16>),
    /// Tasks to abort with the server (the control listeners).
    tasks: Vec<tokio::task::AbortHandle>,
    /// Where `Stream.Control` (and `Stream.SetProperty`) commands go.
    handlers: CommandHandlers,
    /// Who wants to know the streams' listeners.
    listeners: Arc<ListenerWatch>,
}

impl ServerEntry {
    /// Remove stream `name` if it is still in the release `token` (unclaimed
    /// since then).
    fn remove_released(&self, name: &str, token: u64) {
        let mut streams = self.streams.lock().unwrap();
        if !streams
            .get(name)
            .is_some_and(|slot| !slot.claimed && slot.released == Some(token))
        {
            return;
        }
        let command = ServerCommand::RemoveStream {
            stream_id: name.to_owned(),
        };
        match send_command(&self.cmd_tx, command) {
            Ok(()) => {
                streams.remove(name);
                tracing::info!(stream = name, "Removed the released stream");
            }
            // It stays until the server stops, as without a linger time.
            Err(e) => tracing::warn!(stream = name, error = %e, "Released stream not removed"),
        }
    }
}

impl Drop for ServerEntry {
    fn drop(&mut self) {
        let _ = self.cmd_tx.try_send(ServerCommand::Stop);
        for task in &self.tasks {
            task.abort();
        }
        let mut registry = REGISTRY.lock().unwrap();
        // Only remove our own (now dead) entry, not a newer replacement.
        if registry
            .get(&self.requested_port)
            .is_some_and(|w| w.strong_count() == 0)
        {
            registry.remove(&self.requested_port);
        }
    }
}

/// Running servers by requested port (never contains port 0).
static REGISTRY: LazyLock<Mutex<HashMap<u16, Weak<ServerEntry>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Exclusive handle to one stream of a server: embedded in this process or in
/// the shared server daemon (see [`Mode`]).
pub struct StreamHandle {
    name: String,
    backend: Backend,
    /// Why mode auto runs the server embedded (no shared server daemon).
    fallback_reason: Option<String>,
}

enum Backend {
    Embedded(EmbeddedStream),
    #[cfg(all(feature = "shared", unix))]
    Shared(Box<crate::shared::SharedStream>),
}

/// A stream of a server in this process.
struct EmbeddedStream {
    server: Arc<ServerEntry>,
    name: String,
    tx: mpsc::Sender<AudioFrame>,
}

impl Drop for EmbeddedStream {
    fn drop(&mut self) {
        self.server.handlers.lock().unwrap().remove(&self.name);
        self.server
            .listeners
            .handlers
            .lock()
            .unwrap()
            .remove(&self.name);
        let token = RELEASES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        match self.server.streams.lock().unwrap().get_mut(&self.name) {
            Some(slot) => {
                slot.claimed = false;
                slot.released = Some(token);
            }
            None => return,
        }
        let Some(linger) = self.server.options.stream_linger else {
            return;
        };
        // Doesn't keep the server alive: it stops with its last handle anyway.
        let server = Arc::downgrade(&self.server);
        let name = self.name.clone();
        let span = tracing::info_span!(
            parent: None,
            "snapcast_server",
            log_id = %format!("snapserver:{}", self.server.local_port)
        );
        runtime().spawn(
            async move {
                tokio::time::sleep(linger).await;
                if let Some(server) = server.upgrade() {
                    server.remove_released(&name, token);
                }
            }
            .instrument(span),
        );
    }
}

impl std::fmt::Debug for StreamHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StreamHandle")
            .field("name", &self.name)
            .field("port", &self.port())
            .field("shared", &self.is_shared())
            .finish()
    }
}

impl StreamHandle {
    /// Port the server is actually listening on.
    pub fn port(&self) -> u16 {
        match &self.backend {
            Backend::Embedded(e) => e.server.local_port,
            #[cfg(all(feature = "shared", unix))]
            Backend::Shared(s) => s.port,
        }
    }

    /// Stream name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Why [`Mode::Auto`] fell back to an embedded server, if it did: the shared
    /// server daemon was unavailable. Then other processes can't add streams to
    /// this port (they fail to bind it), so callers should tell the user.
    pub fn fallback_reason(&self) -> Option<&str> {
        self.fallback_reason.as_deref()
    }

    /// Whether the stream is fed through the shared server daemon.
    pub fn is_shared(&self) -> bool {
        match &self.backend {
            Backend::Embedded(_) => false,
            #[cfg(all(feature = "shared", unix))]
            Backend::Shared(_) => true,
        }
    }

    /// The server-wide options in effect: those of the acquisition that started
    /// the server, which may differ from the caller's.
    pub fn server_options(&self) -> &ServerOptions {
        match &self.backend {
            Backend::Embedded(e) => &e.server.options,
            #[cfg(all(feature = "shared", unix))]
            Backend::Shared(s) => &s.server_options,
        }
    }

    /// Port of the JSON-RPC control API over TCP, if the server offers it.
    pub fn control_tcp_port(&self) -> Option<u16> {
        match &self.backend {
            Backend::Embedded(e) => e.server.control_ports.0,
            #[cfg(all(feature = "shared", unix))]
            Backend::Shared(s) => s.control_tcp_port,
        }
    }

    /// Port of the JSON-RPC control API over HTTP/WebSocket (and Snapweb), if the
    /// server offers it.
    pub fn control_http_port(&self) -> Option<u16> {
        match &self.backend {
            Backend::Embedded(e) => e.server.control_ports.1,
            #[cfg(all(feature = "shared", unix))]
            Backend::Shared(s) => s.control_http_port,
        }
    }

    /// Publish what controllers see of this stream (replaces the previous
    /// properties as a whole).
    ///
    /// Does not block: fails with [`EngineError::Busy`] if the server's command
    /// queue is full. Shared: sent to the daemon, blocking at most 2 s.
    pub fn set_properties(&self, properties: &StreamProperties) -> Result<(), EngineError> {
        match &self.backend {
            Backend::Embedded(e) => send_command(
                &e.server.cmd_tx,
                ServerCommand::SetStreamMeta {
                    stream_id: self.name.clone(),
                    metadata: properties.to_map(),
                },
            ),
            #[cfg(all(feature = "shared", unix))]
            Backend::Shared(shared) => shared.set_properties(properties),
        }
    }

    /// Call `handler` for each player command a controller sends to this stream
    /// (replaces a previous handler; removed when the handle is dropped). It runs
    /// on an engine thread (the runtime, or the shared stream's reader thread) and
    /// must not block. Controllers only offer the commands announced in
    /// [`StreamProperties::controls`].
    pub fn on_command(&self, handler: impl Fn(StreamCommand) + Send + Sync + 'static) {
        match &self.backend {
            Backend::Embedded(e) => {
                e.server
                    .handlers
                    .lock()
                    .unwrap()
                    .insert(self.name.clone(), Arc::new(handler));
            }
            #[cfg(all(feature = "shared", unix))]
            Backend::Shared(shared) => shared.on_command(Arc::new(handler)),
        }
    }

    /// Call `handler` with the number of listeners of this stream: connected
    /// clients in a group that plays it. First soon after this call, then whenever
    /// the number changes (replaces a previous handler; removed when the handle is
    /// dropped). It runs on an engine thread and must not block. Shared: the daemon
    /// counts and sends the changes.
    pub fn on_listeners(&self, handler: impl Fn(u32) + Send + Sync + 'static) {
        match &self.backend {
            Backend::Embedded(e) => {
                let watch = &e.server.listeners;
                watch
                    .handlers
                    .lock()
                    .unwrap()
                    .insert(self.name.clone(), (Arc::new(handler), None));
                watch.changed.notify_one();
            }
            #[cfg(all(feature = "shared", unix))]
            Backend::Shared(shared) => shared.on_listeners(Arc::new(handler)),
        }
    }

    /// Submit interleaved little-endian PCM in the stream's format.
    ///
    /// `timestamp_usec` is the server time (see [`crate::now_usec`]) of the
    /// first frame in `data`. Blocks while the stream's queue is full (shared: at
    /// most 2 s); must not be called from within the async runtime.
    pub fn send_pcm(&self, data: Vec<u8>, timestamp_usec: i64) -> Result<(), EngineError> {
        match &self.backend {
            Backend::Embedded(e) => {
                e.tx.blocking_send(AudioFrame {
                    data: AudioData::Pcm(data),
                    timestamp_usec,
                })
                .map_err(|_| EngineError::ServerGone)
            }
            #[cfg(all(feature = "shared", unix))]
            Backend::Shared(s) => s.send_pcm(data, timestamp_usec),
        }
    }

    /// The embedded server entry (tests).
    #[cfg(test)]
    fn entry(&self) -> &Arc<ServerEntry> {
        match &self.backend {
            Backend::Embedded(e) => &e.server,
            #[cfg(all(feature = "shared", unix))]
            Backend::Shared(_) => panic!("not embedded"),
        }
    }
}

/// Get exclusive access to stream `stream.name` of the server on `server.port`,
/// starting that server if necessary, and adding the stream to a running server
/// that does not have it yet (blocks until the server answers, at most 5 s).
///
/// [`ServerOptions::mode`] says where the server runs. A port of `0` (ephemeral)
/// is never shared, so it always means embedded.
pub fn acquire_stream(
    server: &ServerOptions,
    stream: &StreamOptions,
) -> Result<StreamHandle, EngineError> {
    let span =
        tracing::info_span!("snapcast_stream", log_id = %stream.log_id, stream = %stream.name);
    let _entered = span.enter();
    let mode = if server.port == 0 {
        Mode::Embedded
    } else {
        server.mode
    };
    // Only mode auto with the `shared` feature falls back.
    #[cfg_attr(not(all(feature = "shared", unix)), allow(unused_mut))]
    let mut fallback_reason = None;
    let backend = match mode {
        Mode::Embedded => Backend::Embedded(acquire_embedded(server, stream)?),
        #[cfg(all(feature = "shared", unix))]
        Mode::Shared | Mode::Auto => {
            use crate::shared::Failure;
            match crate::shared::acquire(server, stream) {
                Ok(shared) => {
                    tracing::info!(port = shared.port, "Stream acquired from the shared server");
                    Backend::Shared(Box::new(shared))
                }
                Err(Failure::Engine(e)) => return Err(e),
                Err(Failure::Unavailable(reason)) if mode == Mode::Shared => {
                    return Err(EngineError::Daemon(reason));
                }
                Err(Failure::Unavailable(reason)) => {
                    tracing::warn!(reason, "No shared server, running embedded");
                    let embedded = acquire_embedded(server, stream)?;
                    fallback_reason = Some(reason);
                    Backend::Embedded(embedded)
                }
            }
        }
        #[cfg(not(all(feature = "shared", unix)))]
        Mode::Shared => {
            return Err(EngineError::InvalidConfig(
                "mode shared needs the engine feature `shared` (Unix)".into(),
            ));
        }
        #[cfg(not(all(feature = "shared", unix)))]
        Mode::Auto => Backend::Embedded(acquire_embedded(server, stream)?),
    };
    Ok(StreamHandle {
        name: stream.name.clone(),
        backend,
        fallback_reason,
    })
}

/// [`acquire_stream`] in this process.
fn acquire_embedded(
    server: &ServerOptions,
    stream: &StreamOptions,
) -> Result<EmbeddedStream, EngineError> {
    let mut registry = REGISTRY.lock().unwrap();

    if server.port != 0
        && let Some(entry) = registry.get(&server.port).and_then(Weak::upgrade)
    {
        // Release the registry lock first: dropping `entry` on an error path
        // may run ServerEntry::drop, which takes it again.
        drop(registry);
        return claim_existing(entry, stream);
    }

    let entry = start_server(server, stream)?;
    if server.port != 0 {
        registry.insert(server.port, Arc::downgrade(&entry));
    }
    drop(registry);
    claim_existing(entry, stream)
}

fn claim_existing(
    entry: Arc<ServerEntry>,
    stream: &StreamOptions,
) -> Result<EmbeddedStream, EngineError> {
    let tx = {
        // Held while the server adds a stream, so that concurrent acquisitions
        // of one name don't both add it.
        let mut streams = entry.streams.lock().unwrap();
        match streams.get_mut(&stream.name) {
            Some(slot) if slot.claimed => {
                return Err(EngineError::StreamTaken(stream.name.clone()));
            }
            Some(slot) if slot.format == stream.format && slot.codec == stream.codec => {
                slot.claimed = true;
                slot.released = None;
                slot.tx.clone()
            }
            existing => {
                if let Some(slot) = existing {
                    tracing::info!(
                        old = %format!("{} {}", slot.codec, slot.format),
                        new = %format!("{} {}", stream.codec, stream.format),
                        "Replacing the released stream with another format"
                    );
                    send_command(
                        &entry.cmd_tx,
                        ServerCommand::RemoveStream {
                            stream_id: stream.name.clone(),
                        },
                    )?;
                    streams.remove(&stream.name);
                }
                let tx = add_stream_at_runtime(&entry.cmd_tx, stream)?;
                streams.insert(
                    stream.name.clone(),
                    StreamSlot {
                        tx: tx.clone(),
                        codec: stream.codec.clone(),
                        format: stream.format,
                        claimed: true,
                        released: None,
                    },
                );
                tx
            }
        }
    };
    Ok(EmbeddedStream {
        server: entry,
        name: stream.name.clone(),
        tx,
    })
}

/// Queue a command for the server without blocking.
fn send_command(
    cmd_tx: &mpsc::Sender<ServerCommand>,
    cmd: ServerCommand,
) -> Result<(), EngineError> {
    use mpsc::error::TrySendError;
    cmd_tx.try_send(cmd).map_err(|e| match e {
        TrySendError::Full(_) => EngineError::Busy,
        TrySendError::Closed(_) => EngineError::ServerGone,
    })
}

/// Add `stream` to a running server and wait (bounded) for its audio sender.
/// Callable from any thread except the engine runtime's own.
fn add_stream_at_runtime(
    cmd_tx: &mpsc::Sender<ServerCommand>,
    stream: &StreamOptions,
) -> Result<mpsc::Sender<AudioFrame>, EngineError> {
    let (response_tx, response_rx) = oneshot::channel();
    send_command(
        cmd_tx,
        ServerCommand::AddAudioStream {
            name: stream.name.clone(),
            config: stream_config(stream),
            response_tx,
        },
    )?;
    // Wait on the runtime, bounded, and hand the answer to this thread.
    let (done_tx, done_rx) = std::sync::mpsc::channel();
    runtime().spawn(async move {
        let _ = done_tx.send(tokio::time::timeout(ADD_STREAM_TIMEOUT, response_rx).await);
    });
    match done_rx.recv() {
        Ok(Ok(Ok(Ok(tx)))) => {
            tracing::info!("Stream added to the running server");
            Ok(tx)
        }
        Ok(Ok(Ok(Err(reason)))) => Err(EngineError::StreamNotAdded {
            stream: stream.name.clone(),
            reason,
        }),
        Ok(Ok(Err(_))) | Err(_) => Err(EngineError::ServerGone),
        Ok(Err(_)) => Err(EngineError::Busy),
    }
}

/// The server-side configuration of a stream: always explicit, because the
/// server's defaults are those of its first stream.
fn stream_config(stream: &StreamOptions) -> StreamConfig {
    StreamConfig {
        codec: Some(stream.codec.clone()),
        sample_format: Some(stream.format.to_string()),
    }
}

fn start_server(
    server: &ServerOptions,
    stream: &StreamOptions,
) -> Result<Arc<ServerEntry>, EngineError> {
    let std_listener = bind_with_retry(server.port)?;
    std_listener
        .set_nonblocking(true)
        .map_err(|e| EngineError::Bind(server.port, e))?;
    let local_port = std_listener
        .local_addr()
        .map_err(|e| EngineError::Bind(server.port, e))?
        .port();
    #[cfg(feature = "control")]
    let control = ControlListeners::bind(&server.control)?;

    // The server outlives the sink that started it: its own span, not the caller's.
    let span = tracing::info_span!(
        parent: None,
        "snapcast_server",
        log_id = %format!("snapserver:{local_port}")
    );
    let initial_state = server
        .state_file
        .as_deref()
        .and_then(|path| span.in_scope(|| state_file::load(path)));
    let config = ServerConfig {
        buffer_ms: server.buffer_ms,
        codec: stream.codec.clone(),
        sample_format: stream.format.to_string(),
        initial_state,
        ..ServerConfig::default()
    };
    let (mut snap, events) = SnapServer::new(config);
    let tx = snap.add_stream_with_config(&stream.name, stream_config(stream));
    let cmd_tx = snap.command_sender();
    let rt = runtime();
    let listener = {
        let _guard = rt.enter();
        tokio::net::TcpListener::from_std(std_listener)
            .map_err(|e| EngineError::Bind(server.port, e))?
    };
    rt.spawn(
        async move {
            if let Err(e) = snap.serve(listener).await {
                tracing::error!(error = %e, port = local_port, "Snapcast server failed");
            }
        }
        .instrument(span.clone()),
    );
    let mut tasks = Vec::new();
    #[cfg(feature = "control")]
    let control_ports = control.ports();
    #[cfg(feature = "control")]
    let events = control.spawn(cmd_tx.clone(), events, &span, &mut tasks)?;
    #[cfg(not(feature = "control"))]
    let control_ports = {
        let c = &server.control;
        if c.tcp_port.is_some() || c.http_port.is_some() {
            let _entered = span.enter();
            tracing::warn!(
                "The control API needs the shared server or a build with the feature \
                 `control`; not served"
            );
        }
        (None, None)
    };
    // The event channel is bounded; drain it so the server never stalls.
    let handlers = CommandHandlers::default();
    let listeners = Arc::new(ListenerWatch::default());
    let saver = server
        .state_file
        .clone()
        .map(|path| state_file::Saver::spawn(path, &span));
    rt.spawn(
        drain_events(events, Arc::clone(&handlers), Arc::clone(&listeners), saver)
            .instrument(span.clone()),
    );
    let counter =
        rt.spawn(count_listeners(cmd_tx.clone(), Arc::clone(&listeners)).instrument(span.clone()));
    tasks.push(counter.abort_handle());

    let mut streams = HashMap::new();
    streams.insert(
        stream.name.clone(),
        StreamSlot {
            tx,
            codec: stream.codec.clone(),
            format: stream.format,
            claimed: false,
            released: None,
        },
    );
    let announcement = match &server.mdns_name {
        Some(name) if server.port != 0 && !name.is_empty() => {
            let _entered = span.enter();
            let mut services = vec![(crate::mdns::SERVICE_TYPE, local_port)];
            let (tcp, http) = control_ports;
            services.extend(tcp.map(|p| (crate::mdns::CONTROL_SERVICE_TYPE, p)));
            services.extend(http.map(|p| (crate::mdns::HTTP_SERVICE_TYPE, p)));
            crate::mdns::announce(name, &services)
                .inspect_err(|e| tracing::warn!(error = %e, "Server runs without mDNS"))
                .ok()
        }
        _ => None,
    };
    Ok(Arc::new(ServerEntry {
        requested_port: server.port,
        options: server.clone(),
        local_port,
        cmd_tx,
        streams: Mutex::new(streams),
        _announcement: announcement,
        control_ports,
        tasks,
        handlers,
        listeners,
    }))
}

/// Logs the server's events until it stops, hands `Stream.Control` and
/// `Stream.SetProperty` commands to the handler of their stream, has the
/// listeners counted again when they may have changed, and gives the state's
/// snapshots to `saver` (dropped, and so saving the last one, when the server
/// stops).
async fn drain_events(
    mut events: mpsc::Receiver<ServerEvent>,
    handlers: CommandHandlers,
    listeners: Arc<ListenerWatch>,
    saver: Option<state_file::Saver>,
) {
    while let Some(event) = events.recv().await {
        if let (Some(saver), ServerEvent::StateChanged(state)) = (&saver, &event) {
            saver.changed(state.clone());
        }
        tracing::debug!(?event, "Snapcast server event");
        if matches!(
            event,
            ServerEvent::ClientConnected { .. }
                | ServerEvent::ClientDisconnected { .. }
                | ServerEvent::GroupStreamChanged { .. }
                | ServerEvent::StateChanged(_)
                | ServerEvent::ServerUpdated
        ) {
            listeners.changed.notify_one();
        }
        let (stream_id, command) = match event {
            ServerEvent::StreamControl {
                stream_id,
                command,
                params,
            } => (stream_id, StreamCommand { command, params }),
            ServerEvent::StreamSetProperty {
                stream_id,
                property,
                value,
            } => (stream_id, StreamCommand::set_property(property, value)),
            _ => continue,
        };
        // Clone the handler out of the lock: it may take a while.
        let handler = handlers.lock().unwrap().get(&stream_id).cloned();
        match handler {
            Some(handler) => handler(command),
            None => tracing::info!(
                stream_id,
                command = command.command,
                "No handler for stream command"
            ),
        }
    }
}

/// Count the listeners of the watched streams after each change (and every
/// [`LISTENER_POLL`]), and tell the handlers whose count changed. Runs until the
/// server stops (it is one of the server's tasks).
async fn count_listeners(cmd_tx: mpsc::Sender<ServerCommand>, watch: Arc<ListenerWatch>) {
    loop {
        let _ = tokio::time::timeout(LISTENER_POLL, watch.changed.notified()).await;
        if watch.handlers.lock().unwrap().is_empty() {
            continue;
        }
        let (response_tx, response_rx) = oneshot::channel();
        if cmd_tx
            .send(ServerCommand::GetStatus { response_tx })
            .await
            .is_err()
        {
            return;
        }
        let Ok(Ok(status)) = tokio::time::timeout(LISTENER_POLL, response_rx).await else {
            continue;
        };
        let counts = listener_counts(&status.server);
        let changed: Vec<(ListenerHandler, u32, String)> = watch
            .handlers
            .lock()
            .unwrap()
            .iter_mut()
            .filter_map(|(name, (handler, last))| {
                let count = counts.get(name.as_str()).copied().unwrap_or(0);
                (*last != Some(count)).then(|| {
                    *last = Some(count);
                    (Arc::clone(handler), count, name.clone())
                })
            })
            .collect();
        // Outside the lock: a handler may take a while.
        for (handler, count, stream) in changed {
            tracing::debug!(stream, count, "Stream listeners");
            handler(count);
        }
    }
}

/// Connected clients per stream, counted over the groups that play it.
fn listener_counts(server: &snapcast_server::status::Server) -> HashMap<&str, u32> {
    let mut counts = HashMap::new();
    for group in &server.groups {
        let connected = group.clients.iter().filter(|c| c.connected).count();
        *counts.entry(group.stream_id.as_str()).or_insert(0) +=
            u32::try_from(connected).unwrap_or(u32::MAX);
    }
    counts
}

/// Bound, not yet served control listeners.
#[cfg(feature = "control")]
struct ControlListeners {
    tcp: Option<std::net::TcpListener>,
    http: Option<std::net::TcpListener>,
    snapweb_dir: Option<std::path::PathBuf>,
}

#[cfg(feature = "control")]
impl ControlListeners {
    /// Binds the configured ports, so that a taken port fails the acquisition.
    fn bind(options: &ControlOptions) -> Result<Self, EngineError> {
        let bind = |port: Option<u16>| {
            port.map(|port| {
                let listener = bind_with_retry(port)?;
                listener
                    .set_nonblocking(true)
                    .map_err(|e| EngineError::Bind(port, e))?;
                Ok(listener)
            })
            .transpose()
        };
        Ok(Self {
            tcp: bind(options.tcp_port)?,
            http: bind(options.http_port)?,
            snapweb_dir: options.snapweb_dir.clone(),
        })
    }

    fn ports(&self) -> (Option<u16>, Option<u16>) {
        let port = |l: &Option<std::net::TcpListener>| {
            l.as_ref()
                .and_then(|l| l.local_addr().ok())
                .map(|a| a.port())
        };
        (port(&self.tcp), port(&self.http))
    }

    /// Serves the control API on the listeners. Returns the server's events,
    /// passed through once they became notifications (`events` itself without any
    /// listener).
    fn spawn(
        self,
        cmd_tx: mpsc::Sender<ServerCommand>,
        events: mpsc::Receiver<ServerEvent>,
        span: &tracing::Span,
        tasks: &mut Vec<tokio::task::AbortHandle>,
    ) -> Result<mpsc::Receiver<ServerEvent>, EngineError> {
        if self.tcp.is_none() && self.http.is_none() {
            return Ok(events);
        }
        let rt = runtime();
        let to_tokio = |l: std::net::TcpListener| {
            let port = l.local_addr().map_or(0, |a| a.port());
            let _guard = rt.enter();
            tokio::net::TcpListener::from_std(l).map_err(|e| EngineError::Bind(port, e))
        };
        let control = snapcast_control::ControlServer::new(cmd_tx);

        if let Some(listener) = self.tcp {
            let listener = to_tokio(listener)?;
            let control = control.clone();
            let task = rt.spawn(
                async move {
                    if let Err(e) = control.serve_tcp(listener).await {
                        tracing::error!(error = %e, "JSON-RPC control (TCP) failed");
                    }
                }
                .instrument(span.clone()),
            );
            tasks.push(task.abort_handle());
        }
        if let Some(listener) = self.http {
            let listener = to_tokio(listener)?;
            let control = control.clone();
            let snapweb_dir = self.snapweb_dir;
            if let Some(dir) = snapweb_dir.as_ref().filter(|d| !d.is_dir()) {
                let _entered = span.enter();
                tracing::warn!(dir = %dir.display(), "Snapweb directory not found");
            }
            let task = rt.spawn(
                async move {
                    if let Err(e) = control.serve_http(listener, snapweb_dir).await {
                        tracing::error!(error = %e, "JSON-RPC control (HTTP) failed");
                    }
                }
                .instrument(span.clone()),
            );
            tasks.push(task.abort_handle());
        }

        let (passthrough_tx, passthrough_rx) = mpsc::channel(64);
        rt.spawn(
            async move { control.forward_events(events, Some(passthrough_tx)).await }
                .instrument(span.clone()),
        );
        Ok(passthrough_rx)
    }
}

/// Bind `0.0.0.0:port`, retrying briefly on `AddrInUse`: a server stopped
/// just before (e.g. a sink restarting) releases its listener asynchronously.
fn bind_with_retry(port: u16) -> Result<std::net::TcpListener, EngineError> {
    const ATTEMPTS: u32 = 20;
    for attempt in 1.. {
        match std::net::TcpListener::bind(("0.0.0.0", port)) {
            Ok(l) => return Ok(l),
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse && attempt < ATTEMPTS => {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Err(e) => return Err(EngineError::Bind(port, e)),
        }
    }
    unreachable!()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn free_port() -> u16 {
        std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
    }

    fn stream(name: &str) -> StreamOptions {
        StreamOptions {
            name: name.into(),
            codec: DEFAULT_CODEC.into(),
            format: PcmFormat {
                rate: 48000,
                bits: 16,
                channels: 2,
            },
            log_id: String::new(),
        }
    }

    #[test]
    fn listeners_are_connected_clients_in_groups_playing_the_stream() {
        use snapcast_server::status::{Client, Group, Server};
        let client = |connected| Client {
            connected,
            ..Client::default()
        };
        let group = |stream: &str, clients| Group {
            stream_id: stream.into(),
            clients,
            ..Group::default()
        };
        let server = Server {
            groups: vec![
                group("a", vec![client(true), client(false)]),
                group("a", vec![client(true)]),
                group("b", vec![client(false)]),
            ],
            ..Server::default()
        };
        let counts = listener_counts(&server);
        assert_eq!(counts.get("a"), Some(&2));
        assert_eq!(counts.get("b"), Some(&0));
        assert_eq!(counts.get("c"), None);
    }

    #[test]
    fn stream_is_exclusive_and_server_is_shared_then_released() {
        let opts = ServerOptions {
            port: free_port(),
            buffer_ms: 500,
            ..ServerOptions::default()
        };
        let a = acquire_stream(&opts, &stream("a")).unwrap();
        assert_eq!(a.port(), opts.port);

        assert!(matches!(
            acquire_stream(&opts, &stream("a")),
            Err(EngineError::StreamTaken(_))
        ));
        // Another stream name joins the running server.
        let b = acquire_stream(&opts, &stream("b")).unwrap();
        assert!(Arc::ptr_eq(a.entry(), b.entry()));
        let mut other_format = stream("a");
        other_format.format.rate = 44100;
        drop(a);
        drop(b);

        // Last handle gone: the server stops and the port can be reused,
        // now with a different stream set.
        let c = acquire_stream(&opts, &stream("c")).unwrap();
        assert_eq!(c.port(), opts.port);
        drop(c);
        let _d = acquire_stream(&opts, &other_format).unwrap();
    }

    #[test]
    fn released_stream_can_be_reclaimed_while_server_runs() {
        let opts = ServerOptions {
            port: free_port(),
            buffer_ms: 500,
            ..ServerOptions::default()
        };
        let a = acquire_stream(&opts, &stream("a")).unwrap();
        // Keep the server alive through a second user of the same entry.
        let server = Arc::clone(a.entry());
        drop(a);
        let a2 = acquire_stream(&opts, &stream("a")).unwrap();
        assert!(Arc::ptr_eq(&server, a2.entry()));
        let mut other = stream("a");
        other.codec = "flac".into();
        drop(a2);
        // Released with another codec: replaced on the same server.
        let a3 = acquire_stream(&opts, &other).unwrap();
        assert!(Arc::ptr_eq(&server, a3.entry()));
        drop(a3);
        // An invalid format is the server's to reject.
        let mut invalid = stream("z");
        invalid.codec = "bogus".into();
        assert!(matches!(
            acquire_stream(&opts, &invalid),
            Err(EngineError::StreamNotAdded { .. })
        ));
    }

    /// One JSON-RPC request over TCP; returns the reply line. Notifications the
    /// server pushes meanwhile (e.g. `Server.OnUpdate` after a stream was added)
    /// have no `id` and are skipped.
    #[cfg(feature = "control")]
    fn rpc_over_tcp(port: u16, request: &str) -> String {
        use std::io::{BufRead, Write};
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .set_read_timeout(Some(std::time::Duration::from_secs(5)))
            .unwrap();
        writeln!(stream, "{request}").unwrap();
        let mut reader = std::io::BufReader::new(stream);
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let message: serde_json::Value = serde_json::from_str(&line).unwrap();
            if message.get("id").is_some() {
                return line;
            }
        }
    }

    #[cfg(feature = "control")]
    #[test]
    fn control_api_runs_and_stops_with_the_server() {
        let opts = ServerOptions {
            port: 0,
            buffer_ms: 500,
            control: ControlOptions {
                tcp_port: Some(0),
                http_port: Some(0),
                snapweb_dir: None,
            },
            ..ServerOptions::default()
        };
        let a = acquire_stream(&opts, &stream("x")).unwrap();
        let tcp = a.control_tcp_port().expect("TCP control port");
        let http = a.control_http_port().expect("HTTP control port");
        assert_ne!(tcp, 0);
        assert_ne!(http, 0);

        let reply = rpc_over_tcp(
            tcp,
            r#"{"jsonrpc":"2.0","id":1,"method":"Server.GetStatus"}"#,
        );
        let reply: serde_json::Value = serde_json::from_str(&reply).unwrap();
        assert_eq!(reply["id"], 1);
        assert_eq!(reply["result"]["server"]["streams"][0]["id"], "x");

        // Metadata shows up as the stream's properties.
        a.set_properties(&StreamProperties {
            metadata: StreamMetadata {
                title: Some("Song".into()),
                artist: vec!["Band".into()],
                album_artist: vec!["Various".into()],
                track_number: Some(6),
                art_url: Some("http://host/cover.jpg".into()),
                ..StreamMetadata::default()
            },
            controls: StreamControls {
                next: true,
                ..StreamControls::default()
            },
            playback: Some(PlaybackStatus::Playing),
            position_secs: Some(12.0),
            loop_status: Some(LoopStatus::Playlist),
            shuffle: Some(true),
            volume: Some(80),
            mute: Some(false),
        })
        .unwrap();
        let (command_tx, command_rx) = std::sync::mpsc::channel();
        a.on_command(move |c| {
            let _ = command_tx.send(c);
        });
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let reply = rpc_over_tcp(
                tcp,
                r#"{"jsonrpc":"2.0","id":2,"method":"Server.GetStatus"}"#,
            );
            let reply: serde_json::Value = serde_json::from_str(&reply).unwrap();
            let metadata = &reply["result"]["server"]["streams"][0]["properties"]["metadata"];
            if metadata["title"] == "Song" {
                assert_eq!(metadata["artist"], serde_json::json!(["Band"]));
                assert_eq!(metadata["albumArtist"], serde_json::json!(["Various"]));
                assert_eq!(metadata["trackNumber"], 6);
                assert_eq!(metadata["artUrl"], "http://host/cover.jpg");
                let properties = &reply["result"]["server"]["streams"][0]["properties"];
                assert_eq!(properties["canControl"], true);
                assert_eq!(properties["canGoNext"], true);
                assert_eq!(properties["canPlay"], false);
                assert_eq!(properties["playbackStatus"], "playing");
                assert_eq!(properties["loopStatus"], "playlist");
                assert_eq!(properties["shuffle"], true);
                assert_eq!(properties["volume"], 80);
                assert_eq!(properties["mute"], false);
                break;
            }
            assert!(std::time::Instant::now() < deadline, "metadata not applied");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }

        // Stream.Control reaches the stream's handler.
        rpc_over_tcp(
            tcp,
            r#"{"jsonrpc":"2.0","id":3,"method":"Stream.Control","params":{"id":"x","command":"next","params":{}}}"#,
        );
        let command = command_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("command");
        assert_eq!(command.command, "next");
        assert_eq!(command.params, serde_json::json!({}));

        // So does Stream.SetProperty, as the command `setProperty`.
        rpc_over_tcp(
            tcp,
            r#"{"jsonrpc":"2.0","id":4,"method":"Stream.SetProperty","params":{"id":"x","property":"volume","value":40}}"#,
        );
        let command = command_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("setProperty");
        assert_eq!(
            command.as_set_property(),
            Some(("volume", &serde_json::json!(40)))
        );

        // The control ports close with the server.
        drop(a);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while std::net::TcpStream::connect(("127.0.0.1", tcp)).is_ok()
            || std::net::TcpStream::connect(("127.0.0.1", http)).is_ok()
        {
            assert!(
                std::time::Instant::now() < deadline,
                "control ports still open"
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    #[cfg(feature = "control")]
    #[test]
    fn controllers_see_every_stream_of_the_server() {
        let opts = ServerOptions {
            port: free_port(),
            buffer_ms: 500,
            control: ControlOptions {
                tcp_port: Some(0),
                ..ControlOptions::default()
            },
            ..ServerOptions::default()
        };
        let x = acquire_stream(&opts, &stream("x")).unwrap();
        let mut flac = stream("y");
        flac.codec = "flac".into();
        let _y = acquire_stream(&opts, &flac).unwrap();
        let tcp = x.control_tcp_port().expect("TCP control port");
        let reply = rpc_over_tcp(
            tcp,
            r#"{"jsonrpc":"2.0","id":1,"method":"Server.GetStatus"}"#,
        );
        let reply: serde_json::Value = serde_json::from_str(&reply).unwrap();
        let ids: Vec<&str> = reply["result"]["server"]["streams"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, ["x", "y"]);
    }

    fn has_stream(entry: &ServerEntry, name: &str) -> bool {
        entry.streams.lock().unwrap().contains_key(name)
    }

    #[test]
    fn released_stream_is_removed_after_the_linger_time() {
        use std::time::Duration;
        let opts = ServerOptions {
            port: free_port(),
            buffer_ms: 500,
            stream_linger: Some(Duration::from_millis(300)),
            ..ServerOptions::default()
        };
        // "keep" keeps the server running.
        let _keep = acquire_stream(&opts, &stream("keep")).unwrap();
        let a = acquire_stream(&opts, &stream("a")).unwrap();
        let server = Arc::clone(a.entry());
        drop(a);
        // Taken again within the linger time: the first release's removal
        // must not remove it, even after the linger time.
        let a = acquire_stream(&opts, &stream("a")).unwrap();
        std::thread::sleep(Duration::from_millis(500));
        assert!(has_stream(&server, "a"));
        drop(a);
        std::thread::sleep(Duration::from_millis(100));
        assert!(has_stream(&server, "a"), "removed before the linger time");
        std::thread::sleep(Duration::from_millis(500));
        assert!(
            !has_stream(&server, "a"),
            "not removed after the linger time"
        );
        assert!(has_stream(&server, "keep"));
        // A removed stream can be acquired again (it is added anew).
        let _a = acquire_stream(&opts, &stream("a")).unwrap();
        assert!(has_stream(&server, "a"));
    }

    #[test]
    fn released_stream_stays_without_a_linger_time() {
        let opts = ServerOptions {
            port: free_port(),
            buffer_ms: 500,
            stream_linger: None,
            ..ServerOptions::default()
        };
        let _keep = acquire_stream(&opts, &stream("keep")).unwrap();
        let a = acquire_stream(&opts, &stream("a")).unwrap();
        let server = Arc::clone(a.entry());
        drop(a);
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert!(has_stream(&server, "a"));
    }

    /// The removal reaches the server itself: controllers don't list the stream.
    #[cfg(feature = "control")]
    #[test]
    fn removed_stream_disappears_from_the_control_api() {
        use std::time::{Duration, Instant};
        let opts = ServerOptions {
            port: 0,
            buffer_ms: 500,
            control: ControlOptions {
                tcp_port: Some(0),
                ..ControlOptions::default()
            },
            stream_linger: Some(Duration::from_millis(100)),
            ..ServerOptions::default()
        };
        let keep = acquire_stream(&opts, &stream("keep")).unwrap();
        let tcp = keep.control_tcp_port().expect("TCP control port");
        let server = Arc::clone(keep.entry());
        // Port 0 is never shared, so add the second stream on this entry.
        let gone = claim_existing(Arc::clone(&server), &stream("gone")).unwrap();
        let ids = || -> Vec<String> {
            let reply = rpc_over_tcp(
                tcp,
                r#"{"jsonrpc":"2.0","id":1,"method":"Server.GetStatus"}"#,
            );
            let reply: serde_json::Value = serde_json::from_str(&reply).unwrap();
            reply["result"]["server"]["streams"]
                .as_array()
                .unwrap()
                .iter()
                .map(|s| s["id"].as_str().unwrap().to_owned())
                .collect()
        };
        assert_eq!(ids(), ["keep", "gone"]);
        drop(gone);
        let deadline = Instant::now() + Duration::from_secs(5);
        while ids() != ["keep"] {
            assert!(Instant::now() < deadline, "still listed: {:?}", ids());
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    #[test]
    fn port_zero_is_ephemeral_and_never_shared() {
        let opts = ServerOptions {
            port: 0,
            buffer_ms: 500,
            ..ServerOptions::default()
        };
        let a = acquire_stream(&opts, &stream("x")).unwrap();
        let b = acquire_stream(&opts, &stream("x")).unwrap();
        assert_ne!(a.port(), 0);
        assert_ne!(a.port(), b.port());
    }
}
