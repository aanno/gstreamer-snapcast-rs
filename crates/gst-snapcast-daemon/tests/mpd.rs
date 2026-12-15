//! The daemon as the MPD client of an MPD output's stream (`Acquire.mpd`), against
//! a stand-in for MPD: the controllers' commands become MPD commands, MPD's state
//! becomes the stream's properties.

use std::io::{BufRead, BufReader, BufWriter, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gst_snapcast_engine::ipc::{
    self, Acquire, Hello, Message, MpdControl, PROTOCOL_VERSION, ServerSettings, StreamSettings,
};

/// What the stand-in knows and what it was told.
#[derive(Default)]
struct MpdState {
    /// `play`, `pause` or `stop`.
    state: String,
    /// The mixer's volume.
    volume: u8,
    /// Every command received, in order.
    commands: Vec<String>,
    /// Bumped on every change; an `idle` returns `changed: player` when it moves.
    version: u32,
}

/// A minimal MPD: the commands the bridge uses, one partition `kitchen` holding
/// the output `Rooms`.
struct FakeMpd {
    port: u16,
    state: Arc<Mutex<MpdState>>,
}

impl FakeMpd {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let state = Arc::new(Mutex::new(MpdState {
            state: "play".into(),
            volume: 40,
            ..MpdState::default()
        }));
        let shared = Arc::clone(&state);
        std::thread::spawn(move || {
            for connection in listener.incoming() {
                let Ok(connection) = connection else { return };
                let state = Arc::clone(&shared);
                std::thread::spawn(move || serve(connection, &state));
            }
        });
        Self { port, state }
    }

    fn commands(&self) -> Vec<String> {
        self.state.lock().unwrap().commands.clone()
    }

    fn wait_for_command(&self, command: &str) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !self.commands().iter().any(|c| c == command) {
            assert!(
                Instant::now() < deadline,
                "MPD never got {command:?}: {:?}",
                self.commands()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

fn serve(connection: TcpStream, state: &Mutex<MpdState>) {
    connection
        .set_read_timeout(Some(Duration::from_millis(20)))
        .unwrap();
    let mut reader = BufReader::new(connection.try_clone().unwrap());
    let mut writer = connection;
    let _ = writer.write_all(b"OK MPD 0.25.0\n");
    // In `idle`; and the version this client was last told about: like MPD,
    // a change while the client wasn't idle is reported by its next `idle`.
    let mut idle = false;
    let mut told = state.lock().unwrap().version;
    let mut line = String::new();
    loop {
        let version = state.lock().unwrap().version;
        if idle && version != told {
            idle = false;
            told = version;
            let _ = writer.write_all(b"changed: player\nOK\n");
        }
        match reader.read_line(&mut line) {
            Ok(0) => return,
            Ok(_) => {}
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                // A partial line stays in `line` until its newline arrives.
                continue;
            }
            Err(_) => return,
        }
        let command = line.trim_end().to_owned();
        line.clear();
        let mut s = state.lock().unwrap();
        s.commands.push(command.clone());
        let answer = match command.as_str() {
            c if c == "idle" || c.starts_with("idle ") => {
                idle = true;
                continue;
            }
            "noidle" => {
                idle = false;
                "OK\n".to_owned()
            }
            "streams" => "outputid: 0\noutputname: Rooms\npartition: kitchen\noutputenabled: 1\n\
                 stream_mime: audio/x-snapcast-tcp\n\
                 stream_uri: snapcast-tcp://<MPD>:1704/mpd-rooms?control=1705\nOK\n"
                .to_owned(),
            "partition kitchen" => "OK\n".to_owned(),
            "status" => format!(
                "volume: {}\nrepeat: 0\nrandom: 1\nsingle: 0\nplaylistlength: 2\nstate: {}\n\
                 song: 0\nsongid: 1\nnextsong: 1\nnextsongid: 2\nelapsed: 3.5\nduration: 200.0\n\
                 partition: kitchen\nOK\n",
                s.volume, s.state
            ),
            "currentsong" => {
                "file: a/song.flac\nTitle: Fake Song\nArtist: Fake Band\nTrack: 4\nOK\n".to_owned()
            }
            "pause 1" => {
                s.state = "pause".into();
                s.version += 1;
                "OK\n".to_owned()
            }
            c if c.starts_with("setvol ") => match c[7..].parse() {
                Ok(volume) => {
                    s.volume = volume;
                    s.version += 1;
                    "OK\n".to_owned()
                }
                Err(_) => "ACK [2@0] {setvol} Integer expected\n".to_owned(),
            },
            "repeat 1" | "single 1" => "OK\n".to_owned(),
            _ => "ACK [5@0] {} unknown command\n".to_owned(),
        };
        drop(s);
        if writer.write_all(answer.as_bytes()).is_err() {
            return;
        }
    }
}

/// A daemon on a fresh socket in a temp dir; returns the socket path.
fn start_daemon() -> PathBuf {
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "gst-snapcast-daemon-mpd-test-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let socket = ipc::socket_path(&dir);
    let _ = std::fs::remove_file(&socket);
    let listener = UnixListener::bind(&socket).unwrap();
    std::thread::spawn(move || {
        gst_snapcast_daemon::serve(&listener, &gst_snapcast_daemon::Options::default())
    });
    socket
}

/// One JSON-RPC request over TCP; the reply (notifications have no `id`).
fn rpc(port: u16, request: &str) -> serde_json::Value {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    writeln!(stream, "{request}").unwrap();
    let mut reader = BufReader::new(stream);
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let message: serde_json::Value = serde_json::from_str(&line).unwrap();
        if message.get("id").is_some() {
            return message;
        }
    }
}

/// The stream's properties, once `check` accepts them.
fn wait_for_properties(
    control: u16,
    check: impl Fn(&serde_json::Value) -> bool,
) -> serde_json::Value {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let status = rpc(
            control,
            r#"{"jsonrpc":"2.0","id":1,"method":"Server.GetStatus"}"#,
        );
        let properties = status["result"]["server"]["streams"][0]["properties"].clone();
        if check(&properties) {
            return properties;
        }
        assert!(
            Instant::now() < deadline,
            "properties never matched: {properties}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// An MPD output acquires its stream with `mpd`: the daemon finds the output's
/// partition, publishes MPD's state, and turns `Stream.Control` and
/// `Stream.SetProperty` into MPD commands
/// instead of sending them to the output.
#[test]
fn the_daemon_controls_the_mpd_partition_of_the_output() {
    let mpd = FakeMpd::start();
    let socket = start_daemon();

    let stream = UnixStream::connect(&socket).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut writer = BufWriter::new(stream);
    let mut send = |message: &Message| ipc::write_message(&mut writer, message).unwrap();
    send(&Message::Hello(Hello {
        version: PROTOCOL_VERSION,
        pid: std::process::id(),
        log_id: "mpd/Rooms".into(),
    }));
    assert!(matches!(
        ipc::read_message(&mut reader).unwrap(),
        Some(Message::Welcome(_))
    ));
    send(&Message::Acquire(Acquire {
        server: ServerSettings {
            port: 0,
            buffer_ms: 500,
            mdns_name: None,
            control_tcp_port: Some(0),
            control_http_port: None,
            snapweb_dir: None,
        },
        stream: StreamSettings {
            name: "mpd-rooms".into(),
            codec: "pcm".into(),
            rate: 48000,
            bits: 16,
            channels: 2,
            log_id: "mpd/Rooms".into(),
        },
        listeners: false,
        mpd: Some(MpdControl {
            address: format!("127.0.0.1:{}", mpd.port),
            password: None,
            output: "Rooms".into(),
            partition: None,
            unheard_pause_secs: None,
        }),
    }));
    let Some(Message::Acquired(acquired)) = ipc::read_message(&mut reader).unwrap() else {
        panic!("not acquired");
    };
    let control = acquired.control_tcp_port.expect("a control port");

    // MPD's state, in the output's partition.
    let properties = wait_for_properties(control, |p| p["metadata"]["title"] == "Fake Song");
    assert_eq!(properties["playbackStatus"], "playing");
    assert_eq!(
        properties["metadata"]["artist"],
        serde_json::json!(["Fake Band"])
    );
    assert_eq!(properties["metadata"]["trackNumber"], 4);
    assert_eq!(properties["position"], 3.5);
    assert_eq!(properties["volume"], 40);
    assert_eq!(properties["shuffle"], true);
    assert_eq!(properties["canGoNext"], true);
    assert!(mpd.commands().iter().any(|c| c == "partition kitchen"));

    // A controller pauses: MPD gets `pause 1`, and its new state comes back.
    rpc(
        control,
        r#"{"jsonrpc":"2.0","id":2,"method":"Stream.Control","params":{"id":"mpd-rooms","command":"pause","params":{}}}"#,
    );
    mpd.wait_for_command("pause 1");
    wait_for_properties(control, |p| p["playbackStatus"] == "paused");

    // A controller sets the volume and the loop: MPD's mixer and options.
    rpc(
        control,
        r#"{"jsonrpc":"2.0","id":3,"method":"Stream.SetProperty","params":{"id":"mpd-rooms","property":"volume","value":70}}"#,
    );
    mpd.wait_for_command("setvol 70");
    wait_for_properties(control, |p| p["volume"] == 70);
    rpc(
        control,
        r#"{"jsonrpc":"2.0","id":4,"method":"Stream.SetProperty","params":{"id":"mpd-rooms","property":"loopStatus","value":"track"}}"#,
    );
    mpd.wait_for_command("repeat 1");
    mpd.wait_for_command("single 1");

    // The output gets no command: the daemon handled it.
    reader
        .get_ref()
        .set_read_timeout(Some(Duration::from_millis(300)))
        .unwrap();
    let nothing = ipc::read_message(&mut reader);
    assert!(
        matches!(&nothing, Err(e) if e.kind() == std::io::ErrorKind::WouldBlock),
        "the output got {nothing:?}"
    );
}
