//! `gst-snapcast-daemon`: the shared Snapcast server of one user. See the library
//! docs and `docs/shared-server.md`.
//!
//! Usage: `gst-snapcast-daemon [--socket PATH] [--grace-secs S]
//! [--stream-linger-secs S] [--state-dir DIR] [--http-port PORT] [--snapweb-dir DIR]
//! [--log FILE] [--version] [-h | --help]`.
//!
//! - `--socket`: default `$XDG_RUNTIME_DIR/gst-snapcast/daemon.sock`. The lock file
//!   is next to it, with the extension `.lock`; whoever holds it is the one daemon.
//!   A second daemon waits up to 2 s for the lock, then exits quietly.
//! - `--grace-secs`: exit after this long without senders (default 5, or
//!   `GST_SNAPCAST_DAEMON_GRACE_SECS`; `none`: never, for a daemon run as a service).
//! - `--stream-linger-secs`: remove a released stream after this long, unless a
//!   sender acquires it again (default 60, or
//!   `GST_SNAPCAST_DAEMON_STREAM_LINGER_SECS`; `none`: keep it until the server
//!   stops).
//! - `--state-dir`: where the servers keep the rooms' names, volumes, latencies
//!   and groups across restarts, one file `server-<port>.json` per server
//!   (default `$XDG_STATE_HOME/gst-snapcast-daemon`, i.e.
//!   `~/.local/state/gst-snapcast-daemon`, or `GST_SNAPCAST_DAEMON_STATE_DIR`;
//!   `none`: only in memory).
//! - `--snapweb-dir`: Snapweb's files (or `GST_SNAPCAST_DAEMON_SNAPWEB_DIR`;
//!   `none`: no Snapweb). Default: the first `snapweb` directory with an
//!   `index.html` in `$XDG_DATA_HOME` (`~/.local/share`, where
//!   `scripts/fetch-snapweb.sh` puts it), then in `$XDG_DATA_DIRS`.
//! - `--http-port`: where Snapweb and JSON-RPC over HTTP are served, for servers
//!   whose first sender asks for no HTTP port (or `GST_SNAPCAST_DAEMON_HTTP_PORT`;
//!   `none`: off). Default: 1780 if Snapweb was found, else off.
//! - `--log`: log into this file (truncated) instead of stderr; senders that
//!   autospawn the daemon pass `daemon.log` next to the socket.
//!
//! Log level: `GST_SNAPCAST_DAEMON_LOG` (`error`, `warn`, `info` (default), `debug`,
//! `trace`).

use std::fs::File;
use std::os::unix::fs::{DirBuilderExt, FileTypeExt};
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use gst_snapcast_engine::ipc;
use tracing_subscriber::filter::LevelFilter;

const DEFAULT_GRACE_SECS: f64 = 5.0;

/// `--help`: what the module docs say, for the command line.
const HELP: &str = "\
Usage: gst-snapcast-daemon [OPTIONS]

The shared Snapcast server of one user: GStreamer pipelines (snapsink), media
servers (dms's sessions) and MPD (its snapcast_daemon output) send their streams
into this one server, so that clients and Snapweb see them all. A sender starts
it when none runs; one runs per user (a lock file next to the socket).

OPTIONS:
  --socket PATH             the senders' socket (default:
                            $XDG_RUNTIME_DIR/gst-snapcast/daemon.sock)
  --grace-secs S            exit S seconds after the last sender has gone
                            (default 5, or $GST_SNAPCAST_DAEMON_GRACE_SECS);
                            none: never (as a service)
  --stream-linger-secs S    remove a released stream after S seconds, unless a
                            sender takes it again (default 60, or
                            $GST_SNAPCAST_DAEMON_STREAM_LINGER_SECS); none: keep it
  --state-dir DIR           keep the rooms' names, volumes, latencies and groups
                            across restarts, in DIR/server-<port>.json (default:
                            gst-snapcast-daemon in $XDG_STATE_HOME, i.e.
                            ~/.local/state; or $GST_SNAPCAST_DAEMON_STATE_DIR);
                            none: only in memory
  --http-port PORT          Snapweb and JSON-RPC over HTTP, on all interfaces
                            (default 1780 if Snapweb was found, else off; or
                            $GST_SNAPCAST_DAEMON_HTTP_PORT); none: off
  --snapweb-dir DIR         Snapweb's files (default: snapweb in $XDG_DATA_HOME,
                            i.e. ~/.local/share, then in $XDG_DATA_DIRS; or
                            $GST_SNAPCAST_DAEMON_SNAPWEB_DIR); none: no Snapweb
  --log FILE                log into FILE (truncated) instead of stderr; a daemon
                            a sender starts logs into daemon.log next to the socket
  --version                 print the version
  -h, --help                print this help

Log level: $GST_SNAPCAST_DAEMON_LOG (error, warn, info (default), debug, trace).
Under systemd (gst-snapcast-daemon.service) the log goes to the journal.
Details: https://github.com/aanno/gstreamer-snapcast-rs/blob/main/crates/gst-snapcast-daemon/README.md
";
/// How long a second daemon waits for the lock (the first one may be exiting).
const LOCK_WAIT: Duration = Duration::from_secs(2);

struct Args {
    socket: Option<PathBuf>,
    /// `None`: never exit (`none`).
    grace: Option<Duration>,
    stream_linger: Option<Duration>,
    log: Option<PathBuf>,
    /// `None`: not given (the default depends on the Snapweb directory);
    /// `Some(None)`: `none`.
    http_port: Option<Option<u16>>,
    snapweb_dir: Option<Option<PathBuf>>,
    /// `None`: `none` (or no home to put it in).
    state_dir: Option<PathBuf>,
}

fn parse_args() -> Result<Option<Args>, String> {
    let grace_secs = |v: &str| -> Result<Option<Duration>, String> {
        if v == "none" {
            return Ok(None);
        }
        v.parse::<f64>()
            .ok()
            .filter(|s| s.is_finite() && *s >= 0.0)
            .map(|s| Some(Duration::from_secs_f64(s)))
            .ok_or_else(|| format!("invalid grace period '{v}' (seconds, or none)"))
    };
    let linger_secs = |v: &str| -> Result<Option<Duration>, String> {
        if v == "none" {
            return Ok(None);
        }
        v.parse::<f64>()
            .ok()
            .filter(|s| s.is_finite() && *s >= 0.0)
            .map(|s| Some(Duration::from_secs_f64(s)))
            .ok_or_else(|| format!("invalid stream linger time '{v}' (seconds, or none)"))
    };
    let http_port = |v: &str| -> Result<Option<u16>, String> {
        if v == "none" {
            return Ok(None);
        }
        v.parse::<u16>()
            .ok()
            .filter(|p| *p != 0)
            .map(Some)
            .ok_or_else(|| format!("invalid HTTP port '{v}' (1-65535, or none)"))
    };
    let snapweb_dir = |v: &str| -> Option<PathBuf> { (v != "none").then(|| v.into()) };
    let state_dir = |v: &str| -> Option<PathBuf> { (v != "none").then(|| v.into()) };
    let mut args = Args {
        socket: None,
        grace: match std::env::var("GST_SNAPCAST_DAEMON_GRACE_SECS") {
            Ok(v) => grace_secs(&v)?,
            Err(_) => Some(Duration::from_secs_f64(DEFAULT_GRACE_SECS)),
        },
        stream_linger: match std::env::var("GST_SNAPCAST_DAEMON_STREAM_LINGER_SECS") {
            Ok(v) => linger_secs(&v)?,
            Err(_) => Some(gst_snapcast_engine::server::DEFAULT_STREAM_LINGER),
        },
        log: None,
        http_port: match std::env::var("GST_SNAPCAST_DAEMON_HTTP_PORT") {
            Ok(v) => Some(http_port(&v)?),
            Err(_) => None,
        },
        snapweb_dir: std::env::var("GST_SNAPCAST_DAEMON_SNAPWEB_DIR")
            .ok()
            .map(|v| snapweb_dir(&v)),
        state_dir: match std::env::var("GST_SNAPCAST_DAEMON_STATE_DIR") {
            Ok(v) => state_dir(&v),
            Err(_) => gst_snapcast_daemon::default_state_dir(),
        },
    };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        let mut value = || it.next().ok_or_else(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--socket" => args.socket = Some(value()?.into()),
            "--grace-secs" => args.grace = grace_secs(&value()?)?,
            "--stream-linger-secs" => args.stream_linger = linger_secs(&value()?)?,
            "--log" => args.log = Some(value()?.into()),
            "--http-port" => args.http_port = Some(http_port(&value()?)?),
            "--snapweb-dir" => args.snapweb_dir = Some(snapweb_dir(&value()?)),
            "--state-dir" => args.state_dir = state_dir(&value()?),
            "-h" | "--help" => {
                println!(
                    "gst-snapcast-daemon {}\n\n{HELP}",
                    gst_snapcast_daemon::VERSION
                );
                return Ok(None);
            }
            "--version" => {
                println!("gst-snapcast-daemon {}", gst_snapcast_daemon::VERSION);
                return Ok(None);
            }
            other => return Err(format!("unknown argument '{other}' (see --help)")),
        }
    }
    Ok(Some(args))
}

fn socket_path(arg: Option<PathBuf>) -> Result<PathBuf, String> {
    if let Some(socket) = arg {
        return Ok(socket);
    }
    let dir = ipc::runtime_dir().ok_or("XDG_RUNTIME_DIR is not set; give --socket")?;
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)
        .map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    Ok(ipc::socket_path(&dir))
}

/// Take the daemon lock, waiting up to [`LOCK_WAIT`]. `None`: another daemon has it.
fn lock(path: &PathBuf) -> Result<Option<File>, String> {
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
        .map_err(|e| format!("cannot open {}: {e}", path.display()))?;
    let deadline = Instant::now() + LOCK_WAIT;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(Some(file)),
            Err(std::fs::TryLockError::WouldBlock) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(std::fs::TryLockError::WouldBlock) => return Ok(None),
            Err(std::fs::TryLockError::Error(e)) => {
                return Err(format!("cannot lock {}: {e}", path.display()));
            }
        }
    }
}

/// The daemon's Snapweb from the arguments: an explicit port, else
/// [`DEFAULT_HTTP_PORT`](gst_snapcast_daemon::DEFAULT_HTTP_PORT) if there are
/// Snapweb's files.
fn snapweb(
    http_port: Option<Option<u16>>,
    dir: Option<Option<PathBuf>>,
) -> Option<gst_snapcast_daemon::Snapweb> {
    let dir = dir.unwrap_or_else(gst_snapcast_daemon::find_snapweb_from_env);
    let http_port = http_port
        .unwrap_or_else(|| dir.as_ref().map(|_| gst_snapcast_daemon::DEFAULT_HTTP_PORT))?;
    Some(gst_snapcast_daemon::Snapweb { http_port, dir })
}

fn init_logging(log: Option<&PathBuf>) -> Result<(), String> {
    let level = std::env::var("GST_SNAPCAST_DAEMON_LOG")
        .ok()
        .and_then(|v| v.parse::<LevelFilter>().ok())
        .unwrap_or(LevelFilter::INFO);
    let builder = tracing_subscriber::fmt().with_max_level(level);
    match log {
        Some(path) => {
            let file =
                File::create(path).map_err(|e| format!("cannot open {}: {e}", path.display()))?;
            builder.with_writer(std::sync::Mutex::new(file)).init();
        }
        None => builder.with_writer(std::io::stderr).init(),
    }
    Ok(())
}

fn run() -> Result<(), String> {
    let Some(args) = parse_args()? else {
        return Ok(());
    };
    let socket = socket_path(args.socket)?;
    ipc::check_socket_path(&socket).map_err(|e| e.to_string())?;
    let lock_path = socket.with_extension("lock");
    let Some(_lock) = lock(&lock_path)? else {
        // Not an error: several senders may spawn a daemon at the same time.
        eprintln!(
            "gst-snapcast-daemon: another daemon holds {}",
            lock_path.display()
        );
        return Ok(());
    };
    // From here on, this is the one daemon.
    init_logging(args.log.as_ref())?;

    // A socket left by a daemon that died is ours to replace.
    if std::fs::symlink_metadata(&socket).is_ok_and(|m| m.file_type().is_socket()) {
        let _ = std::fs::remove_file(&socket);
    }
    let listener = UnixListener::bind(&socket)
        .map_err(|e| format!("cannot listen on {}: {e}", socket.display()))?;
    tracing::info!(
        socket = %socket.display(),
        grace = ?args.grace,
        stream_linger = ?args.stream_linger,
        state_dir = ?args.state_dir,
        version = gst_snapcast_daemon::VERSION,
        pid = std::process::id(),
        "Daemon listening"
    );
    let options = gst_snapcast_daemon::Options {
        grace: args.grace,
        stream_linger: args.stream_linger,
        snapweb: snapweb(args.http_port, args.snapweb_dir),
        state_dir: args.state_dir,
        ..Default::default()
    };
    match &options.snapweb {
        Some(snapweb) => tracing::info!(
            http_port = snapweb.http_port,
            dir = ?snapweb.dir,
            "Snapweb for servers whose senders ask for no HTTP port"
        ),
        None => tracing::info!(
            "No Snapweb (none in ~/.local/share/snapweb or $XDG_DATA_DIRS; \
             scripts/fetch-snapweb.sh, --snapweb-dir, --http-port)"
        ),
    }
    // Not fatal: senders (snapsink, MPD) need no helper, only media servers'
    // sessions (dms) do. Each of those would fail with the same reason.
    match gst_snapcast_daemon::sessions::find_helper(&options.session_helper) {
        Some(helper) => tracing::info!(helper = %helper.display(), "Session helper"),
        None => tracing::warn!(
            helper = %std::path::Path::new(&options.session_helper).display(),
            "Session helper not found: media servers' sessions (dms) won't open; \
             install gst-snapcast-session next to the daemon, or set GST_SNAPCAST_SESSION"
        ),
    }
    let result = gst_snapcast_daemon::serve(&listener, &options);
    // Remove the socket before the lock is released, so that senders find no
    // daemon (and spawn a new one) rather than a dead socket.
    let _ = std::fs::remove_file(&socket);
    result.map_err(|e| format!("serving failed: {e}"))
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            if tracing::dispatcher::has_been_set() {
                tracing::error!("{e}");
            } else {
                eprintln!("gst-snapcast-daemon: {e}");
            }
            ExitCode::FAILURE
        }
    }
}
