//! The tool's line protocol and lifecycle, against a daemon in the test process.
//!
//! One test, because the daemon is found through `XDG_RUNTIME_DIR`, a private
//! directory for this test (never the user's), passed to the tool's process.

#![cfg(unix)]

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use gst_snapcast_engine::ipc;

const TOOL: &str = env!("CARGO_BIN_EXE_gst-snapcast-session");

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// A few seconds of silence as a WAV file (wavparse is in gst-plugins-good).
fn write_wav(path: &Path, secs: u32) {
    let (rate, channels, bytes_per_sample) = (48_000u32, 2u16, 2u16);
    let data_len = secs * rate * u32::from(channels * bytes_per_sample);
    let mut f = std::fs::File::create(path).unwrap();
    f.write_all(b"RIFF").unwrap();
    f.write_all(&(36 + data_len).to_le_bytes()).unwrap();
    f.write_all(b"WAVEfmt ").unwrap();
    f.write_all(&16u32.to_le_bytes()).unwrap();
    f.write_all(&1u16.to_le_bytes()).unwrap(); // PCM
    f.write_all(&channels.to_le_bytes()).unwrap();
    f.write_all(&rate.to_le_bytes()).unwrap();
    f.write_all(&(rate * u32::from(channels * bytes_per_sample)).to_le_bytes())
        .unwrap();
    f.write_all(&(channels * bytes_per_sample).to_le_bytes())
        .unwrap();
    f.write_all(&(bytes_per_sample * 8).to_le_bytes()).unwrap();
    f.write_all(b"data").unwrap();
    f.write_all(&data_len.to_le_bytes()).unwrap();
    f.write_all(&vec![0u8; data_len as usize]).unwrap();
}

fn spawn(runtime_dir: &Path, args: &[&str]) -> Child {
    Command::new(TOOL)
        .args(args)
        .env("XDG_RUNTIME_DIR", runtime_dir)
        // Never start an installed daemon: the test's own one serves.
        .env("GST_SNAPCAST_DAEMON", "/nonexistent/gst-snapcast-daemon")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap()
}

/// The tool's stdout, line by line, with a timeout per line.
struct Lines(mpsc::Receiver<String>);

impl Lines {
    fn new(stdout: ChildStdout) -> Self {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        Self(rx)
    }

    fn next(&self) -> Option<String> {
        // Generous: the first run may rebuild GStreamer's plugin registry.
        self.0.recv_timeout(Duration::from_secs(60)).ok()
    }
}

/// Stream `stream`'s metadata `url` on the server's control port.
fn stream_url(control: u16, stream: &str) -> Option<String> {
    let mut tcp = std::net::TcpStream::connect(("127.0.0.1", control)).ok()?;
    tcp.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    writeln!(
        tcp,
        r#"{{"id":1,"jsonrpc":"2.0","method":"Server.GetStatus"}}"#
    )
    .ok()?;
    let mut reader = BufReader::new(tcp);
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).ok()?;
        let message: serde_json::Value = serde_json::from_str(&line).ok()?;
        if message["id"] == 1 {
            return message["result"]["server"]["streams"]
                .as_array()?
                .iter()
                .find(|s| s["id"] == stream)?["properties"]["metadata"]["url"]
                .as_str()
                .map(str::to_owned);
        }
    }
}

fn wait(child: &mut Child) -> i32 {
    for _ in 0..100 {
        if let Some(status) = child.try_wait().unwrap() {
            return status.code().unwrap_or(-1);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = child.kill();
    panic!("the tool didn't exit");
}

#[test]
fn speaks_the_line_protocol_and_ends_with_its_stdin() {
    let runtime_dir: PathBuf =
        std::env::temp_dir().join(format!("snapcast-session-test-{}", std::process::id()));
    std::fs::create_dir_all(&runtime_dir).unwrap();
    let dir = runtime_dir.join(ipc::DIR_NAME);
    std::fs::create_dir_all(&dir).unwrap();
    let listener = UnixListener::bind(ipc::socket_path(&dir)).unwrap();
    std::thread::spawn(move || gst_snapcast_daemon::serve(&listener, &Default::default()));
    let wav = runtime_dir.join("silence.wav");
    write_wav(&wav, 3);

    // A missing file: the version line, then an error, exit 1.
    let mut child = spawn(&runtime_dir, &["/nonexistent/a.flac", "s0"]);
    let lines = Lines::new(child.stdout.take().unwrap());
    assert_eq!(lines.next().as_deref(), Some("snapcast-session 1"));
    let error = lines.next().unwrap();
    assert!(error.starts_with("error /nonexistent/a.flac"), "{error}");
    assert_eq!(wait(&mut child), 1);

    // Bad arguments: exit 2.
    let mut child = spawn(&runtime_dir, &["--mode", "shared", "a.flac"]);
    let lines = Lines::new(child.stdout.take().unwrap());
    assert_eq!(lines.next().as_deref(), Some("snapcast-session 1"));
    assert!(lines.next().unwrap().starts_with("error "));
    assert_eq!(wait(&mut child), 2);

    // A session, paused as dms starts it: ready, and closing its stdin ends it.
    let (port, control) = (free_port(), free_port());
    let (port_arg, control_arg) = (port.to_string(), control.to_string());
    let wav_arg = wav.to_str().unwrap();
    // The item's URL (with characters a gst-launch description would need
    // quoted) becomes the stream's metadata `url`.
    let item_url = r#"http://dms:1338/res?path=A%20b.flac&x="1""#;
    let args = [
        "--port",
        &port_arg,
        "--control-port",
        &control_arg,
        "--item-url",
        item_url,
        "--paused",
        wav_arg,
        "s1",
    ];
    let mut child = spawn(&runtime_dir, &args);
    let lines = Lines::new(child.stdout.take().unwrap());
    assert_eq!(lines.next().as_deref(), Some("snapcast-session 1"));
    assert_eq!(lines.next().as_deref(), Some("ready s1"));
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        let url = stream_url(control, "s1");
        if url.as_deref() == Some(item_url) {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "metadata url: {url:?}"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    drop(child.stdin.take());
    assert_eq!(lines.next().as_deref(), Some("closing stdin"));
    assert_eq!(wait(&mut child), 0);

    // The parent dies: stdin, stdout and stderr close at once. The helper must
    // still end (a panic on the closed stderr hung it, 2026-12-02).
    let mut child = Command::new(TOOL)
        .args(args)
        .env("XDG_RUNTIME_DIR", &runtime_dir)
        .env("GST_SNAPCAST_DAEMON", "/nonexistent/gst-snapcast-daemon")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    for expected in ["snapcast-session 1", "ready s1"] {
        let mut line = String::new();
        stdout.read_line(&mut line).unwrap();
        assert_eq!(line.trim_end(), expected);
    }
    drop(child.stderr.take());
    drop(stdout);
    drop(child.stdin.take());
    assert_eq!(wait(&mut child), 0);

    // Played to its end: ended, then closing idle after --idle-exit.
    let mut child = spawn(
        &runtime_dir,
        &[
            "--port",
            &port_arg,
            "--control-port",
            &control_arg,
            "--idle-exit",
            "1",
            // Nobody listens here: played to its end only if that doesn't count.
            "--unheard-pause",
            "0",
            wav_arg,
            "s2",
        ],
    );
    let lines = Lines::new(child.stdout.take().unwrap());
    assert_eq!(lines.next().as_deref(), Some("snapcast-session 1"));
    assert_eq!(lines.next().as_deref(), Some("ready s2"));
    assert_eq!(lines.next().as_deref(), Some("ended"));
    assert_eq!(lines.next().as_deref(), Some("closing idle"));
    assert_eq!(wait(&mut child), 0);

    // Playing to nobody: unheard after --unheard-pause, paused, then closing idle
    // after --idle-exit (not --pause-exit), long before the end of the file.
    let long = runtime_dir.join("long.wav");
    write_wav(&long, 30);
    let started = std::time::Instant::now();
    let mut child = spawn(
        &runtime_dir,
        &[
            "--port",
            &port_arg,
            "--control-port",
            &control_arg,
            "--unheard-pause",
            "1",
            "--idle-exit",
            "1",
            long.to_str().unwrap(),
            "s3",
        ],
    );
    let lines = Lines::new(child.stdout.take().unwrap());
    assert_eq!(lines.next().as_deref(), Some("snapcast-session 1"));
    assert_eq!(lines.next().as_deref(), Some("ready s3"));
    assert_eq!(lines.next().as_deref(), Some("unheard"));
    assert_eq!(lines.next().as_deref(), Some("closing idle"));
    assert_eq!(wait(&mut child), 0);
    assert!(
        started.elapsed() < Duration::from_secs(20),
        "{:?}",
        started.elapsed()
    );

    // A room comes back to a session nobody heard: it starts again at the beginning
    // (as after a Stop), not where nobody heard it any more (host test 31,
    // 2026-12-13: a reused session began at 1:06).
    let mut child = spawn(
        &runtime_dir,
        &[
            "--port",
            &port_arg,
            "--control-port",
            &control_arg,
            "--unheard-pause",
            "3",
            long.to_str().unwrap(),
            "s4",
        ],
    );
    let lines = Lines::new(child.stdout.take().unwrap());
    assert_eq!(lines.next().as_deref(), Some("snapcast-session 1"));
    assert_eq!(lines.next().as_deref(), Some("ready s4"));
    assert_eq!(lines.next().as_deref(), Some("unheard"));
    let position = rejoin_and_play(port, control, "s4");
    assert!(
        position < 2.5,
        "the room came back at {position} s, not at the beginning"
    );
    drop(child.stdin.take());
    assert_eq!(lines.next().as_deref(), Some("closing stdin"));
    assert_eq!(wait(&mut child), 0);

    let _ = std::fs::remove_dir_all(&runtime_dir);
}

/// A room joins `stream` and plays it, as `snapsrc` does ("Play joins"); returns
/// the session's position 1.5 s later. Nobody heard the session for at least 3 s
/// of playing, so where it went on from would show as 3 s or more.
fn rejoin_and_play(port: u16, control: u16, stream: &str) -> f64 {
    use gst_snapcast_engine::client;
    let mut handle = client::connect(&client::ClientOptions {
        port,
        control_port: control,
        stream: stream.to_owned(),
        host_id: "session-test-room".to_owned(),
        ..Default::default()
    })
    .unwrap();
    let mut properties = handle.session_properties().unwrap();
    let control_api = handle.session_control().unwrap();
    gst_snapcast_engine::runtime().block_on(async {
        tokio::time::timeout(Duration::from_secs(20), async {
            // Joined: the session reports itself.
            properties
                .wait_for(|p| p.as_ref().is_some_and(|p| p.stream == stream))
                .await
                .unwrap();
            control_api.stream_control("play", "").unwrap();
            let heard = tokio::time::sleep(Duration::from_millis(1500));
            tokio::pin!(heard);
            // Take the frames, as a room does, until the position is read.
            loop {
                tokio::select! {
                    () = &mut heard => break,
                    _ = handle.recv() => {}
                }
            }
            properties
                .borrow()
                .as_ref()
                .and_then(|p| p.position_secs)
                .unwrap_or(f64::NAN)
        })
        .await
        .expect("the room didn't join and play in time")
    })
}
