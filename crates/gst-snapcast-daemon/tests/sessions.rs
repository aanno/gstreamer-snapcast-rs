//! The daemon's sessions (`OpenSession`), with a shell script as the session
//! helper: start, reuse, failures, the end of a helper.

#![cfg(unix)]

use std::io::BufReader;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use gst_snapcast_engine::ipc::{
    self, ErrorKind, Hello, Message, OpenSession, PROTOCOL_VERSION, SessionOpened,
};

/// A stand-in helper. Its arguments are `--paused --port P --control-port C
/// <path> <stream>`; the path's first directory says how it behaves. Each start
/// appends its arguments to `starts` next to it.
const HELPER: &str = r#"#!/bin/sh
echo "$*" >> "$(dirname "$0")/starts"
case "$6" in
/ok/*)    echo "snapcast-session 1"; echo "starting" >&2; echo "ready $7"; exec cat >/dev/null ;;
/short/*) echo "snapcast-session 1"; echo "ready $7"; sleep 1; echo "closing idle" ;;
/fail/*)  echo "snapcast-session 1"; echo "error cannot decode"; exit 1 ;;
/old/*)   echo "Session ready: x"; exec sleep 30 ;;
esac
"#;

struct Daemon {
    dir: PathBuf,
    socket: PathBuf,
}

impl Daemon {
    fn start(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("gss-sessions-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let helper = dir.join("helper.sh");
        std::fs::write(&helper, HELPER).unwrap();
        std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o755)).unwrap();
        let socket = ipc::socket_path(&dir);
        let listener = UnixListener::bind(&socket).unwrap();
        let options = gst_snapcast_daemon::Options {
            session_helper: helper.into_os_string(),
            ..Default::default()
        };
        std::thread::spawn(move || gst_snapcast_daemon::serve(&listener, &options));
        Self { dir, socket }
    }

    /// `Hello`, `OpenSession`, the answer.
    fn open(&self, stream: &str, path: &str) -> Message {
        self.open_with_url(stream, path, None)
    }

    /// As [`Self::open`], with the item's `url`.
    fn open_with_url(&self, stream: &str, path: &str, url: Option<&str>) -> Message {
        let connection = UnixStream::connect(&self.socket).unwrap();
        connection
            .set_read_timeout(Some(Duration::from_secs(15)))
            .unwrap();
        let mut reader = BufReader::new(connection.try_clone().unwrap());
        let mut writer = connection;
        ipc::write_message(
            &mut writer,
            &Message::Hello(Hello {
                version: PROTOCOL_VERSION,
                pid: std::process::id(),
                log_id: "test".into(),
            }),
        )
        .unwrap();
        assert!(matches!(
            ipc::read_message(&mut reader).unwrap(),
            Some(Message::Welcome(_))
        ));
        ipc::write_message(
            &mut writer,
            &Message::OpenSession(OpenSession {
                stream: stream.into(),
                path: path.into(),
                port: 1704,
                control_tcp_port: 1705,
                url: url.map(str::to_owned),
            }),
        )
        .unwrap();
        let answer = ipc::read_message(&mut reader).unwrap().expect("an answer");
        assert!(
            ipc::read_message(&mut reader).unwrap().is_none(),
            "one answer, then the connection ends"
        );
        answer
    }

    fn starts(&self) -> Vec<String> {
        std::fs::read_to_string(self.dir.join("starts"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

fn opened(answer: Message) -> SessionOpened {
    match answer {
        Message::SessionOpened(opened) => opened,
        other => panic!("expected SessionOpened, got {other:?}"),
    }
}

fn error(answer: Message) -> (ErrorKind, String) {
    match answer {
        Message::Error(e) => (e.kind, e.message),
        other => panic!("expected an error, got {other:?}"),
    }
}

fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < deadline, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn a_session_starts_once_and_is_reused() {
    let daemon = Daemon::start("reuse");
    let first = opened(daemon.open("dms-a", "/ok/a.flac"));
    assert!(!first.reused);
    assert_eq!(first.stream, "dms-a");
    // Again, as a second room (or a restarted media server) asks: the same helper.
    let second = opened(daemon.open("dms-a", "/ok/a.flac"));
    assert!(second.reused);
    assert_eq!(second.pid, first.pid);
    assert_eq!(
        daemon.starts(),
        ["--paused --port 1704 --control-port 1705 /ok/a.flac dms-a"]
    );
    // Another stream: another helper; the item's URL goes to it last.
    let other = opened(daemon.open_with_url(
        "dms-b",
        "/ok/b.flac",
        Some("http://dms:1338/res?path=b.flac"),
    ));
    assert_ne!(other.pid, first.pid);
    assert_eq!(
        daemon.starts()[1],
        "--paused --port 1704 --control-port 1705 /ok/b.flac dms-b \
         --item-url http://dms:1338/res?path=b.flac"
    );
}

#[test]
fn an_ended_session_is_forgotten_and_opens_anew() {
    let daemon = Daemon::start("ended");
    let first = opened(daemon.open("dms-s", "/short/s.flac"));
    // The helper exits after a second; the next request starts a new one.
    wait_until("a new helper after the first ended", || {
        let answer = opened(daemon.open("dms-s", "/short/s.flac"));
        answer.pid != first.pid && !answer.reused
    });
}

#[test]
fn failures_are_reported() {
    let daemon = Daemon::start("fail");
    let (kind, message) = error(daemon.open("dms-f", "/fail/f.flac"));
    assert_eq!(kind, ErrorKind::SessionFailed);
    assert!(message.contains("cannot decode"), "{message}");

    // Another protocol: refused at once, and the helper is stopped.
    let start = Instant::now();
    let (kind, message) = error(daemon.open("dms-o", "/old/o.flac"));
    assert_eq!(kind, ErrorKind::SessionFailed);
    assert!(message.contains("Session ready"), "{message}");
    assert!(start.elapsed() < Duration::from_secs(3));

    // Not passed to a helper at all.
    for (stream, path) in [("--port", "/ok/x.flac"), ("dms-x", "relative.flac")] {
        let (kind, _) = error(daemon.open(stream, path));
        assert_eq!(kind, ErrorKind::InvalidConfig, "{stream} {path}");
    }

    // A helper that can't be started.
    let missing = Path::new("/nonexistent/gst-snapcast-session");
    let dir = std::env::temp_dir().join(format!("gss-sessions-{}-missing", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let socket = ipc::socket_path(&dir);
    let listener = UnixListener::bind(&socket).unwrap();
    let options = gst_snapcast_daemon::Options {
        session_helper: missing.into(),
        ..Default::default()
    };
    std::thread::spawn(move || gst_snapcast_daemon::serve(&listener, &options));
    let daemon = Daemon { dir, socket };
    let (kind, message) = error(daemon.open("dms-m", "/ok/m.flac"));
    assert_eq!(kind, ErrorKind::SessionFailed);
    assert!(message.contains("GST_SNAPCAST_SESSION"), "{message}");
}
