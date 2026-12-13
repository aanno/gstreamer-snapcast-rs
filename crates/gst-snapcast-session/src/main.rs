//! `gst-snapcast-session`: a media file as a Snapcast session. It plays the file
//! into a stream of the user's shared Snapcast server (`gst-snapcast-daemon`,
//! through a built-in `snapsink mode=shared`) and obeys the stream's player
//! commands (`Stream.Control`: play, pause, seek, stop). The daemon runs one per
//! session for dms (`OpenSession`; or dms itself, with `-snapcastFeeder`). When
//! nobody listens (`snapsink`'s `snapcast-stream-listeners`), it pauses the
//! session after `--unheard-pause` and lets it idle. Documentation:
//! `docs/session-sender.md`.
//!
//! ```text
//! gst-snapcast-session [--paused] [--idle-exit SECS] [--pause-exit SECS]
//!     [--unheard-pause SECS] [--port PORT] [--control-port PORT]
//!     [--item-url URL] <file or URI> [stream]
//! ```
//!
//! # Line protocol, version 1
//!
//! stdout carries only protocol lines, `<word>[ <text>]`; stderr is free text for
//! people (commands, seeks, warnings).
//!
//! - `snapcast-session 1`: always the first line;
//! - `ready <stream>`: the stream exists on the server (renderers may join it);
//! - `ended`: the end of the file; the session is stopped, `play` starts it again;
//! - `unheard`: nobody has listened for `--unheard-pause`; the session is paused,
//!   and its idle time (`--idle-exit`, not `--pause-exit`) runs;
//! - `closing <reason>`: a normal exit follows (`idle`, `paused`, `stdin`);
//! - `error <text>`: a failure; exit status 1 follows (2 for bad arguments).
//!
//! Readers ignore words they don't know: new words keep the version, incompatible
//! changes raise it. stdin is not read in version 1, but when it closes (the
//! parent is gone), the session ends. A closed stdout ends it too.

use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use gst::prelude::*;

/// The line protocol's version, in the first line.
const PROTOCOL_VERSION: u32 = 1;

/// The default of `--idle-exit`: what dms passed in the PoC.
const DEFAULT_IDLE_EXIT: Duration = Duration::from_secs(120);

/// The default of `--pause-exit` (the user, 2026-11-29: about 30 minutes).
const DEFAULT_PAUSE_EXIT: Duration = Duration::from_secs(30 * 60);

/// The default of `--unheard-pause` (the user, 2026-12-02): covers a room that
/// reconnects, or drops out for a moment at a track change.
const DEFAULT_UNHEARD_PAUSE: Duration = Duration::from_secs(5);

/// The structure of the bus message posted when stdin closes.
const STDIN_CLOSED: &str = "gst-snapcast-session-stdin-closed";

const USAGE: &str = "usage: gst-snapcast-session [--paused] [--idle-exit SECS] \
                     [--pause-exit SECS] [--unheard-pause SECS] [--port PORT] \
                     [--control-port PORT] [--item-url URL] <file or URI> [stream]";

/// Set when a protocol line couldn't be written: the reader is gone.
static OUTPUT_GONE: AtomicBool = AtomicBool::new(false);

/// One protocol line on stdout. If stdout is closed, the reader is gone; the
/// main loop then ends the session, with the pipeline set to NULL first.
fn emit(line: &str) {
    let mut out = std::io::stdout().lock();
    if writeln!(out, "{line}").and_then(|()| out.flush()).is_err() {
        OUTPUT_GONE.store(true, Ordering::Relaxed);
    }
}

/// A line of free text on stderr. Never fails: `eprintln!` panics once the parent
/// (the reader) is gone, and that panic hung the helper instead of ending it (host
/// DLNA run, 2026-12-02: helpers outlived dms).
macro_rules! note {
    ($($arg:tt)*) => {{
        let _ = writeln!(std::io::stderr(), $($arg)*);
    }};
}

/// An `error` line, then exit with `code`.
fn fail(code: i32, text: &str) -> ! {
    emit(&format!("error {}", text.replace('\n', " ")));
    std::process::exit(code);
}

#[derive(Debug, PartialEq)]
struct Options {
    file: String,
    stream: String,
    port: u16,
    control: u16,
    paused: bool,
    /// `None`: never exit for idling (`--idle-exit 0`).
    idle_exit: Option<Duration>,
    pause_exit: Duration,
    /// `None`: play on when nobody listens (`--unheard-pause 0`).
    unheard_pause: Option<Duration>,
    /// The item's location for renderers, published as the stream's metadata
    /// `url` (`--item-url`; dms: the item's `/res` URL).
    item_url: Option<String>,
}

/// What the command line asks for.
#[derive(Debug, PartialEq)]
enum Command {
    Run(Options),
    Help,
}

fn parse(args: impl IntoIterator<Item = String>) -> Result<Command, String> {
    fn secs(value: Option<String>, name: &str) -> Result<Duration, String> {
        value
            .and_then(|s| s.parse().ok())
            .map(Duration::from_secs)
            .ok_or_else(|| format!("{name} needs seconds"))
    }
    fn port(value: Option<String>, name: &str) -> Result<u16, String> {
        value
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| format!("{name} needs a port"))
    }
    let mut positional = Vec::new();
    let mut paused = false;
    let mut idle_exit = Some(DEFAULT_IDLE_EXIT);
    let mut pause_exit = DEFAULT_PAUSE_EXIT;
    let mut unheard_pause = Some(DEFAULT_UNHEARD_PAUSE);
    let (mut port_opt, mut control_opt) = (None, None);
    let mut item_url = None;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--help" | "-h" => return Ok(Command::Help),
            "--paused" => paused = true,
            "--port" => port_opt = Some(port(args.next(), "--port")?),
            "--control-port" => control_opt = Some(port(args.next(), "--control-port")?),
            "--idle-exit" => {
                idle_exit = Some(secs(args.next(), "--idle-exit")?).filter(|d| !d.is_zero());
            }
            "--pause-exit" => pause_exit = secs(args.next(), "--pause-exit")?,
            "--item-url" => item_url = Some(args.next().ok_or("--item-url needs a URL")?),
            "--unheard-pause" => {
                unheard_pause =
                    Some(secs(args.next(), "--unheard-pause")?).filter(|d| !d.is_zero());
            }
            a if a.starts_with("--") => return Err(format!("unknown option {a}")),
            _ => positional.push(arg),
        }
    }
    let mut positional = positional.into_iter();
    let file = positional.next().ok_or("no file given")?;
    let stream = positional.next().unwrap_or_else(|| "default".to_owned());
    if let Some(extra) = positional.next() {
        return Err(format!("unexpected argument {extra}"));
    }
    let port = port_opt.unwrap_or(1704);
    Ok(Command::Run(Options {
        file,
        stream,
        port,
        control: control_opt.unwrap_or(port.saturating_add(1)),
        paused,
        idle_exit,
        pause_exit,
        unheard_pause,
        item_url,
    }))
}

fn uri_of(arg: &str) -> String {
    if arg.contains("://") {
        return arg.to_owned();
    }
    // A missing file is the caller's mistake (e.g. dms's -path), not a bug.
    let path = std::fs::canonicalize(arg).unwrap_or_else(|e| fail(1, &format!("{arg}: {e}")));
    gst::glib::filename_to_uri(&path, None)
        .unwrap_or_else(|e| fail(1, &format!("{arg}: {e}")))
        .to_string()
}

fn seek_to(pipeline: &gst::Element, secs: f64) {
    let target = gst::ClockTime::from_nseconds((secs.max(0.0) * 1e9) as u64);
    note!("seek to {target}");
    if pipeline
        .seek_simple(gst::SeekFlags::FLUSH | gst::SeekFlags::ACCURATE, target)
        .is_err()
    {
        note!("seek to {target} failed");
    }
}

/// A session nobody heard (`unheard`) that is wanted again starts at the beginning:
/// every room left it (a Stop, another item), so a room that plays the item again
/// expects its start, as after a Stop in UPnP (the user, 2026-12-13; host test 31,
/// where a reused session began at 1:06). Until then it went on where nobody heard
/// it any more. A pause in a room keeps the room a listener, so it never gets here.
fn restart_unheard(pipeline: &gst::Element, why: &str) {
    note!("{why} after nobody heard the session: it starts again at the beginning");
    seek_to(pipeline, 0.0);
}

/// Post [`STDIN_CLOSED`] on `bus` once stdin reaches its end (or fails).
fn watch_stdin(bus: gst::Bus) {
    let spawned = std::thread::Builder::new()
        .name("gst-snapcast-session-stdin".into())
        .spawn(move || {
            let mut stdin = std::io::stdin().lock();
            let mut buf = [0u8; 256];
            // Version 1 reads nothing from stdin; it only waits for its end.
            while matches!(stdin.read(&mut buf), Ok(n) if n > 0) {}
            let _ = bus.post(gst::message::Application::new(gst::Structure::new_empty(
                STDIN_CLOSED,
            )));
        });
    if let Err(e) = spawned {
        fail(1, &format!("cannot watch stdin: {e}"));
    }
}

fn main() {
    emit(&format!("snapcast-session {PROTOCOL_VERSION}"));
    let o = match parse(std::env::args().skip(1)) {
        Ok(Command::Run(o)) => o,
        Ok(Command::Help) => {
            note!("{USAGE}");
            std::process::exit(0);
        }
        Err(e) => {
            note!("{USAGE}");
            fail(2, &e);
        }
    };
    if let Err(e) = gst::init() {
        fail(1, &format!("GStreamer: {e}"));
    }
    if let Err(e) = gstsnapsink::plugin_register_static() {
        fail(1, &format!("snapsink: {e}"));
    }
    // mode=shared, always: every session is a stream of the one per-user server,
    // which also serves the control API that renderers use (control-port).
    // --item-url: a location tag (taginject, set below, not in the description,
    // so that the URL needs no quoting), which snapsink publishes as `url`.
    let pipeline = gst::parse::launch(&format!(
        "uridecodebin uri=\"{}\" ! audioconvert ! audioresample \
         ! audio/x-raw,format=S16LE {} ! snapsink name=sink stream=\"{}\" port={} \
           mode=shared control-port={} controls=play+pause+seek",
        uri_of(&o.file),
        if o.item_url.is_some() {
            "! taginject name=location"
        } else {
            ""
        },
        o.stream,
        o.port,
        o.control
    ))
    .unwrap_or_else(|e| fail(1, &format!("pipeline: {e}")));
    if let (Some(url), Some(bin)) = (&o.item_url, pipeline.downcast_ref::<gst::Bin>())
        && let Some(inject) = bin.by_name("location")
    {
        let quoted = url.replace('\\', "\\\\").replace('"', "\\\"");
        inject.set_property("tags", format!("location=\"{quoted}\""));
    }
    let bus = pipeline.bus().expect("a pipeline has a bus");
    let initial = if o.paused {
        gst::State::Paused
    } else {
        gst::State::Playing
    };
    let _ = pipeline.set_state(initial);
    // Prerolled: snapsink has its caps, so the stream exists on the server.
    let (result, _, _) = pipeline.state(gst::ClockTime::from_seconds(10));
    if result.is_err() {
        let mut reason = "the pipeline didn't start".to_owned();
        while let Some(message) =
            bus.pop_filtered(&[gst::MessageType::Error, gst::MessageType::Warning])
        {
            match message.view() {
                gst::MessageView::Error(e) => {
                    note!("error: {} ({:?})", e.error(), e.debug());
                    reason = format!("{reason}: {}", e.error());
                }
                gst::MessageView::Warning(w) => {
                    note!("warning: {} ({:?})", w.error(), w.debug())
                }
                _ => {}
            }
        }
        let _ = pipeline.set_state(gst::State::Null);
        fail(1, &reason);
    }
    emit(&format!("ready {}", o.stream));
    note!(
        "session {} on port {} (control {}): {}, {}",
        o.stream,
        o.port,
        o.control,
        o.file,
        if o.paused { "paused" } else { "playing" }
    );
    watch_stdin(bus.clone());

    let mut ended = false;
    let mut played = false;
    let mut last_played = Instant::now();
    // Since when nobody listens (snapsink's listener counts), and whether that
    // lasted --unheard-pause: then the session is paused and only idles.
    let mut nobody_since: Option<Instant> = None;
    let mut unheard = false;
    let status = loop {
        if OUTPUT_GONE.load(Ordering::Relaxed) {
            note!("stdout closed: the parent is gone, closing the session");
            break 0;
        }
        let (_, state, _) = pipeline.state(gst::ClockTime::ZERO);
        if let (Some(grace), Some(since)) = (o.unheard_pause, nobody_since)
            && played
            && !ended
            && !unheard
            && since.elapsed() >= grace
        {
            note!("nobody has listened for {grace:?}: the session pauses and idles");
            emit("unheard");
            unheard = true;
            if state == gst::State::Playing {
                let _ = pipeline.set_state(gst::State::Paused);
                last_played = Instant::now();
            }
        }
        if state == gst::State::Playing && !ended && !unheard {
            played = true;
            last_played = Instant::now();
        } else if let Some(idle) = o.idle_exit {
            // Paused after playing: the listener may come back (--pause-exit).
            // Ended, never started, or nobody listens: --idle-exit.
            let paused = played && !ended && !unheard && !o.pause_exit.is_zero();
            let limit = if paused { o.pause_exit.max(idle) } else { idle };
            if last_played.elapsed() >= limit {
                note!("the session hasn't played for {limit:?}, closing it");
                emit(if paused {
                    "closing paused"
                } else {
                    "closing idle"
                });
                break 0;
            }
        }
        let Some(message) = bus.timed_pop(gst::ClockTime::from_seconds(1)) else {
            continue;
        };
        match message.view() {
            gst::MessageView::Eos(_) => {
                note!("end of the track: the session is stopped (play starts it again)");
                emit("ended");
                ended = true;
            }
            gst::MessageView::Error(e) => {
                note!("error: {} ({:?})", e.error(), e.debug());
                emit(&format!(
                    "error {}",
                    e.error().to_string().replace('\n', " ")
                ));
                break 1;
            }
            gst::MessageView::Warning(w) => {
                note!("warning: {} ({:?})", w.error(), w.debug());
            }
            gst::MessageView::Application(a)
                if a.structure().is_some_and(|s| s.name() == STDIN_CLOSED) =>
            {
                note!("stdin closed: the parent is gone, closing the session");
                emit("closing stdin");
                break 0;
            }
            gst::MessageView::Element(e) => {
                let Some(s) = e.structure() else {
                    continue;
                };
                if s.name() == "snapcast-stream-listeners" {
                    let count = s.get::<u32>("listeners").unwrap_or_default();
                    note!("listeners: {count}");
                    if count == 0 {
                        nobody_since.get_or_insert_with(Instant::now);
                    } else {
                        nobody_since = None;
                        if std::mem::take(&mut unheard) {
                            restart_unheard(&pipeline, "a listener is back");
                        }
                    }
                    continue;
                }
                if s.name() != "snapcast-stream-control" {
                    continue;
                }
                let command = s.get::<&str>("command").unwrap_or_default();
                let params: serde_json::Value =
                    serde_json::from_str(s.get::<&str>("params").unwrap_or("null"))
                        .unwrap_or_default();
                // `params` is null for commands without parameters (play, pause).
                if params.is_null() {
                    note!("command {command}");
                } else {
                    note!("command {command} {params}");
                }
                let (_, state, _) = pipeline.state(gst::ClockTime::from_mseconds(100));
                match command {
                    "play" => {
                        // Someone wants it played: the session is heard again (and
                        // the time without listeners starts anew).
                        if nobody_since.is_some() {
                            nobody_since = Some(Instant::now());
                        }
                        if std::mem::take(&mut unheard) {
                            restart_unheard(&pipeline, "play");
                        }
                        if std::mem::take(&mut ended) {
                            seek_to(&pipeline, 0.0);
                        }
                        let _ = pipeline.set_state(gst::State::Playing);
                    }
                    "pause" => {
                        let _ = pipeline.set_state(gst::State::Paused);
                    }
                    "playPause" => {
                        let next = if state == gst::State::Playing {
                            gst::State::Paused
                        } else {
                            gst::State::Playing
                        };
                        let _ = pipeline.set_state(next);
                    }
                    "stop" => {
                        let _ = pipeline.set_state(gst::State::Paused);
                        seek_to(&pipeline, 0.0);
                    }
                    "setPosition" => {
                        ended = false;
                        seek_to(&pipeline, params["position"].as_f64().unwrap_or(0.0));
                    }
                    "seek" => {
                        ended = false;
                        let now = pipeline
                            .query_position::<gst::ClockTime>()
                            .map_or(0.0, |t| t.nseconds() as f64 / 1e9);
                        seek_to(&pipeline, now + params["offset"].as_f64().unwrap_or(0.0));
                    }
                    other => note!("(ignored: {other})"),
                }
            }
            _ => {}
        }
    };
    let _ = pipeline.set_state(gst::State::Null);
    std::process::exit(status);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(args: &[&str]) -> Result<Command, String> {
        parse(args.iter().map(|a| (*a).to_owned()))
    }

    #[test]
    fn defaults_are_what_dms_needs() {
        let Ok(Command::Run(o)) = run(&["--paused", "/m/a.flac", "dms-1"]) else {
            panic!()
        };
        assert_eq!(
            o,
            Options {
                file: "/m/a.flac".into(),
                stream: "dms-1".into(),
                port: 1704,
                control: 1705,
                paused: true,
                idle_exit: Some(DEFAULT_IDLE_EXIT),
                pause_exit: DEFAULT_PAUSE_EXIT,
                unheard_pause: Some(DEFAULT_UNHEARD_PAUSE),
                item_url: None,
            }
        );
    }

    #[test]
    fn options_override_the_defaults() {
        let Ok(Command::Run(o)) = run(&[
            "--port",
            "2000",
            "--idle-exit",
            "0",
            "--pause-exit",
            "5",
            "--unheard-pause",
            "0",
            "--item-url",
            "http://dms:1338/res?path=a.flac",
            "a.flac",
        ]) else {
            panic!()
        };
        assert_eq!(
            (o.port, o.control, o.stream.as_str()),
            (2000, 2001, "default")
        );
        assert_eq!((o.idle_exit, o.pause_exit), (None, Duration::from_secs(5)));
        assert_eq!(o.unheard_pause, None);
        assert_eq!(
            o.item_url.as_deref(),
            Some("http://dms:1338/res?path=a.flac")
        );
    }

    #[test]
    fn bad_arguments_are_refused() {
        for args in [
            &[][..],
            &["--mode", "shared", "a.flac"],
            &["--port", "x", "a.flac"],
            &["a.flac", "--item-url"],
            &["a.flac", "s", "1704"],
        ] {
            assert!(run(args).is_err(), "{args:?}");
        }
        assert_eq!(run(&["--help"]), Ok(Command::Help));
    }
}
