//! The shared Snapcast server daemon: one process per user that hosts the Snapcast
//! servers for all `snapsink` pipelines of that user.
//!
//! Design: `docs/shared-server.md`. The daemon is a thin process around the
//! engine: each connection on its Unix socket does what an embedded `snapsink`
//! does, one [`server::acquire_stream`], and closing the connection releases the
//! stream. The protocol is in [`gst_snapcast_engine::ipc`].
//!
//! # Snapweb
//!
//! With [`Options::snapweb`], the daemon serves Snapweb (and JSON-RPC over HTTP)
//! on every server whose first sender asks for no HTTP port: media servers such as
//! dms and plain `snapsink` pipelines need no configuration for it. A sender's own
//! `http-port` wins. If the daemon's port is taken, the server starts without it.
//!
//! It also supervises sessions for media servers ([`sessions`]): on
//! [`OpenSession`](ipc::OpenSession) it starts a session helper, which then
//! connects as a sender like any other.
//!
//! # Threads
//!
//! One thread per connection reads its frames and feeds the stream
//! ([`StreamHandle::send_pcm`](server::StreamHandle::send_pcm) blocks while the
//! stream's queue is full, which in turn fills the socket buffer and blocks the
//! sender: that is the backpressure). The servers themselves run on the engine
//! runtime, as in a pipeline.
//!
//! # Lifetime
//!
//! [`serve`] counts the connections; the binary exits once there has been none for
//! a grace period (default 5 s), which covers senders that restart. It is started
//! by the first sender that finds no daemon (autospawn), and only one runs per
//! user: it holds a lock file next to its socket for its whole life.

#![warn(missing_docs)]

pub mod mpd;
pub mod sessions;

use std::io::{BufReader, BufWriter};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use gst_snapcast_engine::ipc::{
    self, Acquire, Acquired, ErrorKind, IpcError, Message, PROTOCOL_VERSION, ServerSettings,
    Welcome,
};
use gst_snapcast_engine::{EngineError, server};
use sessions::Sessions;

/// The daemon's package version, sent in [`Welcome`].
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// How the daemon serves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    /// Return once no sender has been connected for that long (`None`: serve
    /// until accepting fails).
    pub grace: Option<Duration>,
    /// How long a released stream stays on its server
    /// ([`server::ServerOptions::stream_linger`]). The daemon's setting, not the
    /// senders': it outlives them, and one sender restarting shouldn't decide
    /// for the others.
    pub stream_linger: Option<Duration>,
    /// The session helper started for [`OpenSession`](ipc::OpenSession)
    /// requests ([`sessions::default_helper`]).
    pub session_helper: std::ffi::OsString,
    /// Snapweb for servers whose first sender asks for no HTTP port (`None`:
    /// only what the senders ask for).
    pub snapweb: Option<Snapweb>,
    /// Where the servers keep their state (names, volumes, latencies, groups),
    /// one file per port: [`state_file`] (`None`: only in memory, lost when a
    /// server stops). The daemon's setting, not the senders'.
    pub state_dir: Option<PathBuf>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            grace: None,
            stream_linger: Some(server::DEFAULT_STREAM_LINGER),
            session_helper: sessions::default_helper(),
            snapweb: None,
            state_dir: None,
        }
    }
}

/// Where the daemon serves Snapweb ([`Options::snapweb`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapweb {
    /// The HTTP port: JSON-RPC at `/jsonrpc`, and `dir`'s files for every other
    /// path (Snapcast's default is [`DEFAULT_HTTP_PORT`]).
    pub http_port: u16,
    /// Snapweb's files (`None`: JSON-RPC over HTTP only). Also used when a
    /// sender asks for an HTTP port but names no directory.
    pub dir: Option<PathBuf>,
}

/// Snapcast's HTTP port, where Snapweb is expected.
pub const DEFAULT_HTTP_PORT: u16 = 1780;

/// The first directory named `snapweb` with an `index.html` in `data_home`, then
/// in `data_dirs` (the XDG base directories: `$XDG_DATA_HOME`, by default
/// `~/.local/share`, where `scripts/fetch-snapweb.sh` puts it; then
/// `$XDG_DATA_DIRS`, by default `/usr/local/share:/usr/share`). Debian's
/// `/usr/share/snapserver/snapweb` is only a placeholder page, so it isn't
/// searched.
pub fn find_snapweb(data_home: Option<&Path>, data_dirs: &[PathBuf]) -> Option<PathBuf> {
    data_home
        .into_iter()
        .chain(data_dirs.iter().map(PathBuf::as_path))
        .map(|dir| dir.join("snapweb"))
        .find(|dir| dir.join("index.html").is_file())
}

/// The state file of the server on `port` in `state_dir`; none for an
/// ephemeral port, which is another one on every start.
pub fn state_file(state_dir: &Path, port: u16) -> Option<PathBuf> {
    (port != 0).then(|| state_dir.join(format!("server-{port}.json")))
}

/// The default [`Options::state_dir`]: `gst-snapcast-daemon` in
/// `$XDG_STATE_HOME` (by default `~/.local/state`); `None` without a home.
pub fn default_state_dir() -> Option<PathBuf> {
    let non_empty = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
    non_empty("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| non_empty("HOME").map(|home| Path::new(&home).join(".local/state")))
        .map(|dir| dir.join("gst-snapcast-daemon"))
}

/// [`find_snapweb`] with this process's XDG environment.
pub fn find_snapweb_from_env() -> Option<PathBuf> {
    let non_empty = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
    let data_home = non_empty("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| non_empty("HOME").map(|home| Path::new(&home).join(".local/share")));
    let data_dirs: Vec<PathBuf> = match non_empty("XDG_DATA_DIRS") {
        Some(dirs) => std::env::split_paths(&dirs).collect(),
        None => vec!["/usr/local/share".into(), "/usr/share".into()],
    };
    find_snapweb(data_home.as_deref(), &data_dirs)
}

/// What every connection needs.
#[derive(Clone)]
struct Context {
    linger: Option<Duration>,
    sessions: Arc<Sessions>,
    snapweb: Option<Snapweb>,
    state_dir: Option<PathBuf>,
}

/// How many senders are connected, and whether the daemon is shutting down.
#[derive(Debug)]
struct Lifetime {
    connections: usize,
    /// When the number of connections last changed.
    since: Instant,
    /// Set when the daemon decided to exit; later connections are dropped.
    closing: bool,
}

type Shared = Arc<(Mutex<Lifetime>, Condvar)>;

/// Counts a connection while it lives.
struct Connection(Shared);

impl Drop for Connection {
    fn drop(&mut self) {
        let (lock, changed) = &*self.0;
        let mut lifetime = lock.lock().unwrap();
        lifetime.connections -= 1;
        lifetime.since = Instant::now();
        changed.notify_all();
    }
}

/// Serve connections on `listener`, each on its own thread.
///
/// With [`Options::grace`], return once no sender has been connected for that long (also
/// right after the start, when the sender that spawned the daemon never
/// connects). Connections that arrive while returning are closed at once, so
/// that their sender retries (and spawns a new daemon). Without it, serve until
/// accepting fails.
pub fn serve(listener: &UnixListener, options: &Options) -> std::io::Result<()> {
    let context = Context {
        linger: options.stream_linger,
        sessions: Sessions::new(options.session_helper.clone()),
        snapweb: options.snapweb.clone(),
        state_dir: options.state_dir.clone(),
    };
    let shared: Shared = Arc::new((
        Mutex::new(Lifetime {
            connections: 0,
            since: Instant::now(),
            closing: false,
        }),
        Condvar::new(),
    ));
    let Some(grace) = options.grace else {
        return accept_loop(listener, &shared, &context);
    };
    let accepting = listener.try_clone()?;
    let for_accept = Arc::clone(&shared);
    std::thread::Builder::new()
        .name("gst-snapcast-daemon-accept".into())
        .spawn(move || {
            if let Err(e) = accept_loop(&accepting, &for_accept, &context) {
                tracing::error!(error = %e, "Accepting connections failed");
            }
        })?;

    let (lock, changed) = &*shared;
    let mut lifetime = lock.lock().unwrap();
    loop {
        let idle = lifetime.since.elapsed();
        if lifetime.connections == 0 && idle >= grace {
            lifetime.closing = true;
            tracing::info!(?grace, "No senders, exiting");
            return Ok(());
        }
        let wait = if lifetime.connections == 0 {
            grace - idle
        } else {
            grace
        };
        lifetime = changed.wait_timeout(lifetime, wait).unwrap().0;
    }
}

fn accept_loop(listener: &UnixListener, shared: &Shared, context: &Context) -> std::io::Result<()> {
    loop {
        let (stream, _) = listener.accept()?;
        {
            let (lock, changed) = &**shared;
            let mut lifetime = lock.lock().unwrap();
            if lifetime.closing {
                // The sender sees the connection closed and retries.
                continue;
            }
            lifetime.connections += 1;
            lifetime.since = Instant::now();
            changed.notify_all();
        }
        let connection = Connection(Arc::clone(shared));
        let context = context.clone();
        std::thread::Builder::new()
            .name("gst-snapcast-daemon-conn".into())
            .spawn(move || {
                let _connection = connection;
                if let Err(e) = handle_connection(stream, &context) {
                    tracing::warn!(error = %e, "Connection failed");
                }
            })?;
    }
}

/// `asked` with the daemon's Snapweb: its port if the sender asked for no HTTP
/// port, and its directory if the sender named none. A server that runs already
/// keeps the options it was started with.
fn with_snapweb(asked: &server::ServerOptions, snapweb: Option<&Snapweb>) -> server::ServerOptions {
    let mut options = asked.clone();
    let Some(snapweb) = snapweb else {
        return options;
    };
    let control = &mut options.control;
    control.http_port.get_or_insert(snapweb.http_port);
    if control.snapweb_dir.is_none() {
        control.snapweb_dir.clone_from(&snapweb.dir);
    }
    options
}

/// Send an error to the sender (best effort); the connection ends afterwards.
fn reject(
    writer: &mut impl std::io::Write,
    kind: ErrorKind,
    message: impl Into<String>,
) -> std::io::Result<()> {
    let error = IpcError {
        kind,
        message: message.into(),
    };
    tracing::info!(?kind, message = %error.message, "Refused");
    ipc::write_message(writer, &Message::Error(error))
}

/// One connection: `Hello`, then either a sender (`Acquire`, then PCM and
/// properties until the connection closes; commands for the stream go back to
/// it) or a media server's `OpenSession` (one answer, then the connection ends).
fn handle_connection(stream: UnixStream, context: &Context) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut writer = BufWriter::new(stream);

    let hello = match ipc::read_message(&mut reader)? {
        Some(Message::Hello(hello)) => hello,
        Some(_) => return reject(&mut writer, ErrorKind::Protocol, "expected Hello"),
        None => return Ok(()),
    };
    let span = tracing::info_span!(
        "ipc_sender",
        log_id = %hello.log_id,
        pid = hello.pid
    );
    let _entered = span.enter();
    if hello.version != PROTOCOL_VERSION {
        return reject(
            &mut writer,
            ErrorKind::Version,
            format!(
                "protocol version {} of the sender, {PROTOCOL_VERSION} of the daemon {VERSION}",
                hello.version
            ),
        );
    }
    ipc::write_message(
        &mut writer,
        &Message::Welcome(Welcome {
            version: PROTOCOL_VERSION,
            daemon_version: VERSION.into(),
        }),
    )?;

    let Acquire {
        server: server_settings,
        stream: stream_settings,
        listeners: wants_listeners,
        mpd: mpd_control,
    } = match ipc::read_message(&mut reader)? {
        Some(Message::Acquire(acquire)) => acquire,
        Some(Message::OpenSession(request)) => {
            let answer = match context.sessions.open(&request) {
                Ok(opened) => Message::SessionOpened(opened),
                Err(e) => {
                    tracing::info!(stream = %request.stream, message = %e.message, "Session not opened");
                    Message::Error(e)
                }
            };
            return ipc::write_message(&mut writer, &answer);
        }
        Some(_) => {
            return reject(
                &mut writer,
                ErrorKind::Protocol,
                "expected Acquire or OpenSession",
            );
        }
        None => return Ok(()),
    };
    // Mode::Embedded: the server runs here, in the daemon.
    let settings = server_settings.to_options();
    let asked = server::ServerOptions {
        stream_linger: context.linger,
        state_file: context
            .state_dir
            .as_deref()
            .and_then(|dir| state_file(dir, settings.port)),
        ..settings
    };
    let stream_options = stream_settings.to_options();
    let with_snapweb = with_snapweb(&asked, context.snapweb.as_ref());
    let acquired = match server::acquire_stream(&with_snapweb, &stream_options) {
        // The daemon's own port is taken (e.g. by a C++ snapserver): a server
        // without Snapweb is better than none.
        Err(EngineError::Bind(port, e))
            if with_snapweb.control.http_port == Some(port)
                && asked.control.http_port != Some(port) =>
        {
            tracing::warn!(port, error = %e, "Snapweb's port is taken, serving without it");
            server::acquire_stream(&asked, &stream_options)
        }
        other => other,
    };
    let handle = match acquired {
        Ok(handle) => handle,
        Err(e) => {
            tracing::info!(stream = %stream_settings.name, error = %e, "Acquisition failed");
            return ipc::write_message(&mut writer, &Message::Error((&e).into()));
        }
    };
    let handle = Arc::new(handle);
    // An MPD output's stream: the daemon is the MPD client (`mpd`), and the
    // sender only sends audio.
    let bridge = match mpd_control {
        Some(control) => {
            let for_bridge = Arc::clone(&handle);
            let publish: mpd::Publish = Arc::new(move |properties| {
                if let Err(e) = for_bridge.set_properties(properties) {
                    tracing::warn!(error = %e, "Stream properties from MPD not applied");
                }
            });
            match mpd::Bridge::start(handle.name(), control, publish) {
                Ok(bridge) => Some(bridge),
                Err(e) => return reject(&mut writer, ErrorKind::InvalidConfig, e),
            }
        }
        None => None,
    };
    tracing::info!(
        stream = %handle.name(),
        port = handle.port(),
        mpd = bridge.is_some(),
        "Stream acquired"
    );
    ipc::write_message(
        &mut writer,
        &Message::Acquired(Acquired {
            port: handle.port(),
            control_tcp_port: handle.control_tcp_port(),
            control_http_port: handle.control_http_port(),
            server: ServerSettings::from_options(handle.server_options()),
        }),
    )?;

    // From here on, two directions at once: this thread reads the sender's
    // frames; a writer thread sends the controllers' commands (which arrive on the
    // engine runtime and must not block there) and a final error.
    let (outgoing, to_send) = std::sync::mpsc::channel::<Message>();
    let writer_thread = std::thread::Builder::new()
        .name("gst-snapcast-daemon-write".into())
        .spawn(move || {
            for message in to_send {
                if ipc::write_message(&mut writer, &message).is_err() {
                    break;
                }
            }
        })?;
    let to_bridge = bridge.as_ref().map(mpd::Bridge::input);
    let commands = outgoing.clone();
    let commands_to_bridge = to_bridge.clone();
    handle.on_command(move |command| match &commands_to_bridge {
        Some(bridge) => bridge.command(command),
        None => {
            tracing::debug!(command = %command.command, "Stream command for the sender");
            let _ = commands.send(Message::Command((&command).into()));
        }
    });
    // The stream's listener counts, for a sender that asked (`Acquire.listeners`):
    // `snapsink` posts them as `snapcast-stream-listeners`, and the session helper
    // pauses a session nobody hears ("unheard", `docs/session-sender.md`). The
    // MPD bridge does the same for its partition.
    if wants_listeners || to_bridge.is_some() {
        let listeners = wants_listeners.then(|| outgoing.clone());
        let stream = handle.name().to_owned();
        handle.on_listeners(move |count| {
            tracing::info!(stream, count, "Stream listeners");
            if let Some(listeners) = &listeners {
                let _ = listeners.send(Message::Listeners(ipc::Listeners { count }));
            }
            if let Some(bridge) = &to_bridge {
                bridge.listeners(count);
            }
        });
    }

    let result = loop {
        match ipc::read_message(&mut reader) {
            Ok(Some(Message::Pcm {
                timestamp_usec,
                data,
            })) => {
                if let Err(e) = handle.send_pcm(data, timestamp_usec) {
                    let _ = outgoing.send(Message::Error((&e).into()));
                    break Ok(());
                }
            }
            Ok(Some(Message::Properties(_))) if bridge.is_some() => {
                tracing::debug!("Properties from an MPD output ignored: the daemon reads MPD");
            }
            Ok(Some(Message::Properties(properties))) => {
                if let Err(e) = handle.set_properties(&(&properties).into()) {
                    tracing::warn!(error = %e, "Stream properties not applied");
                }
            }
            Ok(Some(_)) => {
                let error = IpcError {
                    kind: ErrorKind::Protocol,
                    message: "only PCM and Properties after Acquire".into(),
                };
                tracing::info!(message = %error.message, "Refused");
                let _ = outgoing.send(Message::Error(error));
                break Ok(());
            }
            Ok(None) => break Ok(()),
            Err(e) => break Err(e),
        }
    };
    tracing::info!(stream = %handle.name(), "Stream released");
    // The bridge first: it holds the handle to publish properties.
    if let Some(bridge) = bridge {
        bridge.stop();
    }
    // Releasing the stream also drops the command handler and its sender, so
    // the writer thread ends once it has sent what is queued.
    drop(handle);
    drop(outgoing);
    let _ = writer_thread.join();
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapweb_is_found_in_the_data_home_first_and_needs_an_index() {
        let root = std::env::temp_dir().join(format!("daemon-find-snapweb-{}", std::process::id()));
        let (home, system, empty) = (root.join("home"), root.join("system"), root.join("empty"));
        for dir in [&home, &system, &empty] {
            std::fs::create_dir_all(dir.join("snapweb")).unwrap();
        }
        std::fs::write(home.join("snapweb/index.html"), "").unwrap();
        std::fs::write(system.join("snapweb/index.html"), "").unwrap();

        let found = |home: Option<&Path>, dirs: &[PathBuf]| find_snapweb(home, dirs);
        assert_eq!(
            found(Some(&home), std::slice::from_ref(&system)),
            Some(home.join("snapweb"))
        );
        assert_eq!(
            found(Some(&empty), std::slice::from_ref(&system)),
            Some(system.join("snapweb"))
        );
        assert_eq!(found(None, std::slice::from_ref(&empty)), None);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn the_daemons_snapweb_fills_in_what_the_sender_left_open() {
        let snapweb = Snapweb {
            http_port: 1780,
            dir: Some("/srv/snapweb".into()),
        };
        let none = server::ServerOptions::default();
        let filled = with_snapweb(&none, Some(&snapweb));
        assert_eq!(filled.control.http_port, Some(1780));
        assert_eq!(filled.control.snapweb_dir, Some("/srv/snapweb".into()));
        assert_eq!(with_snapweb(&none, None), none);

        let mut own = none.clone();
        own.control.http_port = Some(8080);
        own.control.snapweb_dir = Some("/mine".into());
        assert_eq!(with_snapweb(&own, Some(&snapweb)), own);
    }
}
