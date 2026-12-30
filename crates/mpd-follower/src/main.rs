//! `mpd-follower`: plays an MPD partition's stream whenever the partition plays.

use std::fs::{File, TryLockError};
use std::path::PathBuf;
use std::process::ExitCode;

use mpd_follower::{Config, MpdAddress, VERSION, run};
use mpd_stream_player::{RoomSettings, Settings};
use tokio::signal::unix::{SignalKind, signal};
use tracing_subscriber::filter::{LevelFilter, Targets};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

const USAGE: &str = "\
Usage: mpd-follower [OPTIONS]

Plays an MPD partition's stream whenever the partition plays (or pauses, for
Snapcast), whoever pressed play. The stream is the one MPD's outputs publish
(the attributes stream_uri and stream_mime, the command \"streams\"): a Snapcast
stream in sync with the other rooms (needs the snapsrc GStreamer plugin), else
an httpd stream, else --fallback-url.

OPTIONS:
  --mpd ADDRESS      MPD: HOST, HOST:PORT, [IPV6]:PORT or /path/to/socket, with an
                     optional PASSWORD@ in front (default: $MPD_HOST, else
                     localhost; port: $MPD_PORT, else 6600)
  --partition NAME   the partition to follow (default: default)
  --fallback-url URI what to play if MPD publishes no stream (stock MPD with
                     httpd; <MPD> in it is replaced with MPD's host)
  --room ID          the room's Snapcast host id (default: HOSTNAME-mpd-PARTITION);
                     one follower per room on this machine
  --name NAME        the room's name in Snapcast controllers, if it has none yet
                     (default: HOSTNAME (follower), or
                     HOSTNAME (follower, PARTITION) if not default)
  --sink DESC        the audio sink, gst-launch syntax (default: autoaudiosink)
  --latency-ms N     extra local output latency to compensate (Snapcast)
  -v, --verbose      log every decision
  --version";

struct Args {
    config: Config,
    room: String,
    verbose: bool,
}

fn hostname() -> String {
    ["/proc/sys/kernel/hostname", "/etc/hostname"]
        .iter()
        .find_map(|p| std::fs::read_to_string(p).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "localhost".into())
}

/// The room's name in controllers: the host and that it is a follower, so it
/// differs from other rooms on the same machine (e.g. rmpc's).
fn default_name(host: &str, partition: Option<&str>) -> String {
    match partition {
        Some(p) if p != "default" => format!("{host} (follower, {p})"),
        _ => format!("{host} (follower)"),
    }
}

fn parse_args() -> Result<Option<Args>, String> {
    let mut it = std::env::args().skip(1);
    let mut mpd = std::env::var("MPD_HOST").ok();
    let mut partition = None;
    let mut fallback_url = None;
    let mut room = None;
    let mut name = None;
    let mut sink = None;
    let mut latency_ms = 0;
    let mut verbose = false;
    let value = |arg: &str, it: &mut dyn Iterator<Item = String>| {
        it.next().ok_or_else(|| format!("{arg} needs a value"))
    };
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(None);
            }
            "--version" => {
                println!("mpd-follower {VERSION}");
                return Ok(None);
            }
            "-v" | "--verbose" => verbose = true,
            "--mpd" => mpd = Some(value(&arg, &mut it)?),
            "--partition" => partition = Some(value(&arg, &mut it)?),
            "--fallback-url" => fallback_url = Some(value(&arg, &mut it)?),
            "--room" => room = Some(value(&arg, &mut it)?),
            "--name" => name = Some(value(&arg, &mut it)?),
            "--sink" => sink = Some(value(&arg, &mut it)?),
            "--latency-ms" => {
                let v = value(&arg, &mut it)?;
                latency_ms = v
                    .parse()
                    .map_err(|_| format!("--latency-ms: not a number: {v}"))?;
            }
            _ => return Err(format!("unexpected argument {arg:?}\n\n{USAGE}")),
        }
    }
    let default_port = match std::env::var("MPD_PORT") {
        Ok(p) => p
            .parse()
            .map_err(|_| format!("MPD_PORT: not a port: {p}"))?,
        Err(_) => 6600,
    };
    let (mpd, password) = MpdAddress::parse(mpd.as_deref().unwrap_or("localhost"), default_port)?;
    let host = hostname();
    let shown = partition.as_deref().unwrap_or("default");
    let room = room.unwrap_or_else(|| format!("{host}-mpd-{shown}"));
    let name = name.unwrap_or_else(|| default_name(&host, partition.as_deref()));
    let mut settings = Settings {
        room: RoomSettings {
            host_id: Some(room.clone()),
            display_name: Some(name),
            client_name: "mpd-follower".into(),
            latency_ms,
        },
        ..Settings::default()
    };
    if let Some(sink) = sink {
        settings.sink = sink;
    }
    Ok(Some(Args {
        config: Config {
            mpd,
            password,
            partition,
            fallback_url,
            settings,
            snapcast: true,
        },
        room,
        verbose,
    }))
}

/// One follower per room on this machine: a lock file in `$XDG_RUNTIME_DIR` (else
/// the temporary directory), held while the process runs.
fn lock_room(room: &str) -> Result<File, String> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let safe: String = room
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '.' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let path = dir.join(format!("mpd-follower-{safe}.lock"));
    let file = File::create(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(format!(
            "another mpd-follower plays the room {room} ({})",
            path.display()
        )),
        Err(TryLockError::Error(e)) => Err(format!("{}: {e}", path.display())),
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let mut args = match parse_args() {
        Ok(Some(args)) => args,
        Ok(None) => return ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    let level = if args.verbose {
        LevelFilter::DEBUG
    } else {
        LevelFilter::INFO
    };
    let filter = Targets::new()
        .with_default(LevelFilter::WARN)
        .with_target("mpd_follower", level);
    tracing_subscriber::registry()
        .with(tracing_subscriber::fmt::layer())
        .with(filter)
        .init();

    if let Err(e) = gst::init() {
        tracing::error!("GStreamer: {e}");
        return ExitCode::FAILURE;
    }
    args.config.snapcast = mpd_stream_player::snapcast_supported();
    if !args.config.snapcast {
        // Not fatal: an httpd stream or --fallback-url still plays (not in sync).
        tracing::warn!(
            "no GStreamer source for snapcast-tcp:// (the snapsrc plugin): Snapcast \
             streams are skipped, only an httpd stream or --fallback-url plays; \
             install snapsrc (gstreamer-snapcast-rs: make install), check with \
             gst-inspect-1.0 snapsrc"
        );
    }
    let _lock = match lock_room(&args.room) {
        Ok(lock) => lock,
        Err(e) => {
            tracing::error!("{e}");
            return ExitCode::FAILURE;
        }
    };
    tracing::info!(
        "mpd-follower {VERSION}: room {}, MPD {}",
        args.room,
        args.config.mpd
    );
    let mut term = match signal(SignalKind::terminate()) {
        Ok(term) => term,
        Err(e) => {
            tracing::error!("SIGTERM: {e}");
            return ExitCode::FAILURE;
        }
    };
    tokio::select! {
        () = run(args.config) => {}
        _ = tokio::signal::ctrl_c() => tracing::info!("stopping"),
        _ = term.recv() => tracing::info!("stopping (SIGTERM)"),
    }
    // Leaving the select dropped `run`, and with it the pipeline.
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::default_name;

    #[test]
    fn the_default_name_says_follower_and_the_partition() {
        assert_eq!(default_name("box", None), "box (follower)");
        assert_eq!(default_name("box", Some("default")), "box (follower)");
        assert_eq!(
            default_name("box", Some("kitchen")),
            "box (follower, kitchen)"
        );
    }
}
