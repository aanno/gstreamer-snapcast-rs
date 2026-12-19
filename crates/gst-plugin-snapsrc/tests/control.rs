//! The control API end to end: `snapsink` with `control-port`/`http-port`, a
//! `snapsrc` receiver, and a controller speaking JSON-RPC like Snapweb does.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gst::prelude::*;
use serde_json::{Value, json};

const TIMEOUT: Duration = Duration::from_secs(10);

fn init() {
    use std::sync::Once;
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        gst::init().unwrap();
        gstsnapsink::plugin_register_static().expect("register snapsink plugin");
        gstsnapsrc::plugin_register_static().expect("register snapsrc plugin");
    });
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn wait_until<T>(what: &str, mut f: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        if let Some(v) = f() {
            return v;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// A JSON-RPC controller over TCP (newline-delimited), like Snapdroid.
struct Controller {
    reader: BufReader<TcpStream>,
    writer: TcpStream,
    next_id: u64,
}

impl Controller {
    fn connect(port: u16) -> Self {
        let stream = TcpStream::connect(("127.0.0.1", port)).expect("control port");
        stream.set_read_timeout(Some(TIMEOUT)).unwrap();
        Self {
            reader: BufReader::new(stream.try_clone().unwrap()),
            writer: stream,
            next_id: 1,
        }
    }

    /// Calls `method` and returns its `result`; notifications in between are skipped.
    fn call(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        let request = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        writeln!(self.writer, "{request}").unwrap();
        loop {
            let mut line = String::new();
            self.reader.read_line(&mut line).expect("reply");
            let msg: Value = serde_json::from_str(&line).unwrap();
            if msg["id"] == id {
                assert!(msg.get("error").is_none(), "{method} failed: {msg}");
                return msg["result"].clone();
            }
        }
    }
}

#[test]
fn snapweb_style_control_of_a_snapsink_server() {
    init();
    let (control_port, http_port) = (free_port(), free_port());
    let snapweb = std::env::temp_dir().join(format!("snapsink-snapweb-{}", std::process::id()));
    std::fs::create_dir_all(&snapweb).unwrap();
    std::fs::write(
        snapweb.join("index.html"),
        "<title>snapweb stand-in</title>",
    )
    .unwrap();

    let sender = gst::parse::launch(&format!(
        "audiotestsrc is-live=true \
         ! taginject tags=\"title=Song,artist=Band,album=Record\" \
         ! audio/x-raw,format=S16LE,rate=48000,channels=2 \
         ! snapsink name=sink port=0 mdns-name=\"\" buffer-ms=300 \
           control-port={control_port} http-port={http_port} snapweb-dir={} \
           controls=play+pause+next",
        snapweb.display()
    ))
    .unwrap();
    sender.set_state(gst::State::Playing).unwrap();
    let sink = sender
        .downcast_ref::<gst::Bin>()
        .unwrap()
        .by_name("sink")
        .unwrap();
    let port = wait_until("snapsink's server", || {
        Some(sink.property::<u32>("bound-port")).filter(|p| *p != 0)
    });

    let receiver = gst::parse::launch(&format!(
        "snapsrc name=src port={port} client-name=controlled ! fakesink sync=false"
    ))
    .unwrap();
    receiver.set_state(gst::State::Playing).unwrap();
    let src = receiver
        .downcast_ref::<gst::Bin>()
        .unwrap()
        .by_name("src")
        .unwrap();

    let mut ctl = Controller::connect(control_port);

    // The receiver shows up as a connected client; the stream carries the tags.
    let client_id = wait_until("the receiver in Server.GetStatus", || {
        let status = ctl.call("Server.GetStatus", json!({}));
        status["server"]["groups"]
            .as_array()?
            .iter()
            .flat_map(|g| g["clients"].as_array().into_iter().flatten())
            .find(|c| c["connected"] == true)
            .map(|c| c["id"].as_str().unwrap().to_owned())
    });
    let metadata = wait_until("the stream's metadata", || {
        let status = ctl.call("Server.GetStatus", json!({}));
        let metadata = status["server"]["streams"][0]["properties"]["metadata"].clone();
        (metadata["title"] == "Song").then_some(metadata)
    });
    assert_eq!(metadata["artist"], json!(["Band"]));
    assert_eq!(metadata["album"], "Record");

    // The controls and the playback status are stream properties too.
    let status = ctl.call("Server.GetStatus", json!({}));
    let properties = &status["server"]["streams"][0]["properties"];
    assert_eq!(properties["canControl"], true, "{properties}");
    assert_eq!(properties["canPlay"], true);
    assert_eq!(properties["canPause"], true);
    assert_eq!(properties["canGoNext"], true);
    assert_eq!(properties["canGoPrevious"], false);
    assert_eq!(properties["canSeek"], false);
    assert_eq!(properties["playbackStatus"], "playing");

    // `controls` can change while playing.
    sink.set_property_from_str("controls", "play+pause+next+seek");
    wait_until("canSeek after changing controls", || {
        let status = ctl.call("Server.GetStatus", json!({}));
        (status["server"]["streams"][0]["properties"]["canSeek"] == true).then_some(())
    });

    // Stream.Control arrives as an element message on the sender's bus.
    ctl.call(
        "Stream.Control",
        json!({"id": "default", "command": "next", "params": {}}),
    );
    let bus = sender.bus().unwrap();
    let message = bus.stream_control();
    let structure = message.structure().unwrap();
    assert_eq!(structure.name(), "snapcast-stream-control");
    assert_eq!(structure.get::<&str>("command").unwrap(), "next");
    assert_eq!(structure.get::<&str>("stream").unwrap(), "default");
    assert_eq!(structure.get::<&str>("params").unwrap(), "{}");

    // Changing the volume reaches snapsrc.
    let result = ctl.call(
        "Client.SetVolume",
        json!({"id": client_id, "volume": {"percent": 30, "muted": false}}),
    );
    assert_eq!(result["volume"]["percent"], 30);
    wait_until("snapsrc to apply the volume", || {
        (src.property::<u32>("volume") == 30).then_some(())
    });

    // HTTP: Snapweb's files.
    let mut http = TcpStream::connect(("127.0.0.1", http_port)).expect("http port");
    http.set_read_timeout(Some(TIMEOUT)).unwrap();
    write!(
        http,
        "GET /index.html HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut page = String::new();
    http.read_to_string(&mut page).unwrap();
    assert!(page.starts_with("HTTP/1.1 200"), "{page}");
    assert!(page.contains("snapweb stand-in"));

    receiver.set_state(gst::State::Null).unwrap();
    sender.set_state(gst::State::Null).unwrap();
    // The control ports close with the server.
    wait_until("the control port to close", || {
        TcpStream::connect(("127.0.0.1", control_port))
            .is_err()
            .then_some(())
    });
    std::fs::remove_dir_all(&snapweb).ok();
}

/// The loudest sample (F32) that reached `fakesink name=out`, reset by `take`.
fn peak_probe(pipeline: &gst::Element) -> Arc<Mutex<f32>> {
    let peak = Arc::new(Mutex::new(0.0f32));
    let sink = pipeline
        .downcast_ref::<gst::Bin>()
        .unwrap()
        .by_name("out")
        .unwrap();
    let pad = sink.static_pad("sink").unwrap();
    let seen = Arc::clone(&peak);
    pad.add_probe(gst::PadProbeType::BUFFER, move |_, info| {
        if let Some(buffer) = info.buffer() {
            let map = buffer.map_readable().unwrap();
            let loudest = map
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| f32::from_le_bytes(*b).abs())
                .fold(0.0f32, f32::max);
            let mut peak = seen.lock().unwrap();
            *peak = peak.max(loudest);
        }
        gst::PadProbeReturn::Ok
    });
    peak
}

/// `apply-volume=false` leaves the samples alone, but still reports the server's
/// volume (for an application that applies it itself, `docs/dlna/dlna-tests.md`
/// finding 12); the default scales them.
#[test]
fn apply_volume_false_reports_but_does_not_scale() {
    init();
    let control_port = free_port();
    let sender = gst::parse::launch(&format!(
        "audiotestsrc is-live=true wave=sine volume=0.5 \
         ! audio/x-raw,format=S16LE,rate=48000,channels=2 \
         ! snapsink name=sink port=0 mdns-name=\"\" buffer-ms=300 \
           control-port={control_port}"
    ))
    .unwrap();
    sender.set_state(gst::State::Playing).unwrap();
    let sink = sender
        .downcast_ref::<gst::Bin>()
        .unwrap()
        .by_name("sink")
        .unwrap();
    let port = wait_until("snapsink's server", || {
        Some(sink.property::<u32>("bound-port")).filter(|p| *p != 0)
    });

    let receiver = |name: &str, apply: bool| {
        let pipeline = gst::parse::launch(&format!(
            "snapsrc name=src port={port} client-name={name} host-id={name} \
             apply-volume={apply} ! fakesink name=out sync=false"
        ))
        .unwrap();
        let peak = peak_probe(&pipeline);
        pipeline.set_state(gst::State::Playing).unwrap();
        let src = pipeline
            .downcast_ref::<gst::Bin>()
            .unwrap()
            .by_name("src")
            .unwrap();
        (pipeline, src, peak)
    };
    let (scaled, scaled_src, scaled_peak) = receiver("scaled", true);
    let (raw, raw_src, raw_peak) = receiver("raw", false);
    assert!(!raw_src.property::<bool>("apply-volume"));

    // Both connected, then the volume of every client to 20 %.
    let mut ctl = Controller::connect(control_port);
    let ids = wait_until("both receivers in Server.GetStatus", || {
        let status = ctl.call("Server.GetStatus", json!({}));
        let ids: Vec<String> = status["server"]["groups"]
            .as_array()?
            .iter()
            .flat_map(|g| g["clients"].as_array().into_iter().flatten())
            .filter(|c| c["connected"] == true)
            .map(|c| c["id"].as_str().unwrap().to_owned())
            .collect();
        (ids.len() == 2).then_some(ids)
    });
    for id in &ids {
        ctl.call(
            "Client.SetVolume",
            json!({"id": id, "volume": {"percent": 20, "muted": false}}),
        );
    }
    for src in [&scaled_src, &raw_src] {
        wait_until("the volume at both receivers", || {
            (src.property::<u32>("volume") == 20).then_some(())
        });
    }

    // Audio played before the change (buffer-ms) has gone; measure afresh.
    std::thread::sleep(Duration::from_secs(1));
    *scaled_peak.lock().unwrap() = 0.0;
    *raw_peak.lock().unwrap() = 0.0;
    let (scaled_level, raw_level) = wait_until("audio at both receivers", || {
        let (s, r) = (*scaled_peak.lock().unwrap(), *raw_peak.lock().unwrap());
        (s > 0.0 && r > 0.0).then_some((s, r))
    });
    std::thread::sleep(Duration::from_millis(500));
    let (scaled_level, raw_level) = (
        scaled_level.max(*scaled_peak.lock().unwrap()),
        raw_level.max(*raw_peak.lock().unwrap()),
    );
    // gain(20 %) = (10^0.2 - 1) / 9 = 0.065: a peak of 0.5 becomes about 0.03.
    assert!(scaled_level < 0.1, "scaled peak {scaled_level}");
    assert!(raw_level > 0.4, "unscaled peak {raw_level}");

    scaled.set_state(gst::State::Null).unwrap();
    raw.set_state(gst::State::Null).unwrap();
    sender.set_state(gst::State::Null).unwrap();
}

/// `playbin uri=snapcast-tcp://…/b` picks `snapsrc` (URI handler), which joins
/// stream `b` via the control API, although the server puts new clients on the
/// first stream (`docs/dlna/dlna-design.md`, PoC step 2).
#[test]
fn playbin_plays_a_snapcast_tcp_uri_and_joins_its_stream() {
    init();
    let (port, control_port) = (free_port(), free_port());
    let launch = |stream: &str, extra: &str| {
        let p = gst::parse::launch(&format!(
            "audiotestsrc is-live=true ! audio/x-raw,format=S16LE,rate=48000,channels=2 \
             ! snapsink port={port} mode=embedded stream={stream} mdns-name=\"\" {extra}"
        ))
        .unwrap();
        p.set_state(gst::State::Playing).unwrap();
        p
    };
    let first = launch("a", &format!("control-port={control_port}"));
    let mut ctl = wait_until("the control port", || {
        TcpStream::connect(("127.0.0.1", control_port))
            .ok()
            .map(|_| Controller::connect(control_port))
    });
    let second = launch("b", "");

    let uri = format!("snapcast-tcp://127.0.0.1:{port}/b?control={control_port}");
    let player = gst::ElementFactory::make("playbin")
        .property("uri", &uri)
        .property(
            "audio-sink",
            gst::ElementFactory::make("fakesink").build().unwrap(),
        )
        .build()
        .unwrap();
    player.set_state(gst::State::Playing).unwrap();

    // The client ends up in a group playing `b`.
    wait_until("the playbin client on stream b", || {
        let status = ctl.call("Server.GetStatus", json!({}));
        status["server"]["groups"]
            .as_array()?
            .iter()
            .find(|g| {
                g["stream_id"] == "b"
                    && g["clients"]
                        .as_array()
                        .is_some_and(|c| c.iter().any(|c| c["connected"] == true))
            })
            .map(|_| ())
    });
    // And it plays: audio reaches the sink.
    let sink = player.property::<gst::Element>("audio-sink");
    wait_until("audio at playbin's sink", || {
        sink.property::<Option<gst::Sample>>("last-sample")
            .map(|_| ())
    });
    let src = player.property::<gst::Element>("source");
    assert_eq!(src.factory().unwrap().name(), "snapsrc");
    assert_eq!(src.property::<String>("stream"), "b");
    assert_eq!(src.property::<u32>("control-port"), u32::from(control_port));
    assert_eq!(
        src.dynamic_cast_ref::<gst::URIHandler>()
            .unwrap()
            .uri()
            .unwrap(),
        uri
    );

    for p in [&player, &second, &first] {
        p.set_state(gst::State::Null).unwrap();
    }
}

/// The group of client `id` in a `Server.GetStatus` result: (its stream, the ids
/// of its clients).
fn group_of(status: &Value, id: &str) -> Option<(String, Vec<String>)> {
    status["server"]["groups"].as_array()?.iter().find_map(|g| {
        let clients: Vec<String> = g["clients"]
            .as_array()?
            .iter()
            .filter_map(|c| c["id"].as_str().map(str::to_owned))
            .collect();
        clients.iter().any(|c| c == id).then(|| {
            (
                g["stream_id"].as_str().unwrap_or_default().to_owned(),
                clients,
            )
        })
    })
}

/// A room grouped with another one in Snapweb takes a group of its own to join a
/// session, so the other room stays on its stream, and names its client unless it
/// has a name already (the user, 2026-12-03).
#[test]
fn a_session_takes_a_group_of_its_own_and_names_its_client() {
    init();
    let (port, control_port) = (free_port(), free_port());
    let launch = |description: String| {
        let p = gst::parse::launch(&description).unwrap();
        p.set_state(gst::State::Playing).unwrap();
        p
    };
    let sender = |stream: &str, extra: &str| {
        launch(format!(
            "audiotestsrc is-live=true ! audio/x-raw,format=S16LE,rate=48000,channels=2 \
             ! snapsink port={port} mode=embedded stream={stream} mdns-name=\"\" {extra}"
        ))
    };
    let receiver = |host_id: &str, extra: &str| {
        launch(format!(
            "snapsrc host=127.0.0.1 port={port} host-id={host_id} instance=1 mdns-name=\"\" \
             {extra} \
             ! fakesink"
        ))
    };
    let a = sender("a", &format!("control-port={control_port}"));
    let mut ctl = wait_until("the control port", || {
        TcpStream::connect(("127.0.0.1", control_port))
            .ok()
            .map(|_| Controller::connect(control_port))
    });
    let b = sender("b", "");
    let x = receiver("x", "");
    let y = receiver("y", "");
    let status =
        || -> Value { Controller::connect(control_port).call("Server.GetStatus", json!({})) };
    let group = wait_until("x and y on stream a", || {
        let s = status();
        let on_a = |id| group_of(&s, id).is_some_and(|(stream, _)| stream == "a");
        (on_a("x") && on_a("y")).then_some(())?;
        s["server"]["groups"]
            .as_array()?
            .iter()
            .find(|g| g["clients"][0]["id"] == "x")
            .and_then(|g| g["id"].as_str().map(str::to_owned))
    });
    // Grouped as in Snapweb, and the group survives y's reconnect.
    ctl.call(
        "Group.SetClients",
        json!({"id": group, "clients": ["x", "y"]}),
    );
    y.set_state(gst::State::Null).unwrap();
    let (_, clients) = group_of(&status(), "y").expect("y still known");
    assert_eq!(clients.len(), 2, "y and x share a group: {clients:?}");

    // y joins a session on b, as a gmrender room would, with its room's name.
    let session = format!("stream=b control-port={control_port} display-name=\"room y\"");
    let y = receiver("y", &session);
    wait_until("y alone on b, x still on a", || {
        let s = status();
        let (sx, cx) = group_of(&s, "x")?;
        let (sy, cy) = group_of(&s, "y")?;
        (sx == "a" && cx == ["x"] && sy == "b" && cy == ["y"]).then_some(())
    });
    let name_of = |id: &str| -> Option<String> {
        status()["server"]["groups"]
            .as_array()?
            .iter()
            .filter_map(|g| g["clients"].as_array())
            .flatten()
            .find(|c| c["id"] == id)?["config"]["name"]
            .as_str()
            .map(str::to_owned)
    };
    wait_until("y named", || (name_of("y")? == "room y").then_some(()));
    // A rename in a controller stays through the next session.
    ctl.call("Client.SetName", json!({"id": "y", "name": "Kitchen"}));
    y.set_state(gst::State::Null).unwrap();
    let y = receiver("y", &session);
    wait_until("y back on b", || {
        let s = status();
        let (sy, _) = group_of(&s, "y")?;
        let connected = s["server"]["groups"]
            .as_array()?
            .iter()
            .filter_map(|g| g["clients"].as_array())
            .flatten()
            .any(|c| c["id"] == "y" && c["connected"] == true);
        (sy == "b" && connected).then_some(())
    });
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(name_of("y").as_deref(), Some("Kitchen"));

    for p in [&y, &x, &b, &a] {
        p.set_state(gst::State::Null).unwrap();
    }
}

/// The latest `snapcast-session` message on `bus` that satisfies `want`.
fn wait_for_session(bus: &gst::Bus, what: &str, want: impl Fn(&gst::StructureRef) -> bool) {
    let deadline = Instant::now() + TIMEOUT;
    while Instant::now() < deadline {
        let Some(message) = bus.timed_pop_filtered(
            gst::ClockTime::from_mseconds(100),
            &[gst::MessageType::Element, gst::MessageType::Error],
        ) else {
            continue;
        };
        if let gst::MessageView::Error(e) = message.view() {
            panic!("error while waiting for {what}: {}", e.error());
        }
        let s = message.structure().unwrap();
        if s.name() == "snapcast-session" && want(s) {
            return;
        }
    }
    panic!("timed out waiting for {what}");
}

/// A session (`docs/dlna/dlna-design.md`, PoC step 3): snapsrc follows the stream's properties
/// (`snapcast-session` messages) and sends `Stream.Control` and `Client.SetVolume`
/// (action signals); the sender acts on the command as dms will.
#[test]
fn snapsrc_follows_and_controls_a_session() {
    init();
    let (port, control_port) = (free_port(), free_port());
    let sender = gst::parse::launch(&format!(
        "audiotestsrc is-live=true ! audio/x-raw,format=S16LE,rate=48000,channels=2 \
         ! taginject tags=\"title=Song,artist=Band,album=Record,duration=(guint64)90000000000\" \
         ! snapsink port={port} mode=embedded stream=s mdns-name=\"\" buffer-ms=300 \
           control-port={control_port} controls=play+pause+seek"
    ))
    .unwrap();
    sender.set_state(gst::State::Playing).unwrap();
    wait_until("the control port", || {
        TcpStream::connect(("127.0.0.1", control_port)).ok()
    });

    let receiver = gst::parse::launch(&format!(
        "snapsrc name=src uri=snapcast-tcp://127.0.0.1:{port}/s?control={control_port} \
         ! fakesink name=out sync=false"
    ))
    .unwrap();
    let bin = receiver.downcast_ref::<gst::Bin>().unwrap();
    let src = bin.by_name("src").unwrap();
    let seen_tags: Arc<Mutex<Option<gst::TagList>>> = Arc::default();
    {
        let seen_tags = seen_tags.clone();
        let pad = bin.by_name("out").unwrap().static_pad("sink").unwrap();
        pad.add_probe(gst::PadProbeType::EVENT_DOWNSTREAM, move |_, info| {
            if let Some(gst::EventView::Tag(tag)) = info.event().map(|e| e.view()) {
                *seen_tags.lock().unwrap() = Some(tag.tag_owned());
            }
            gst::PadProbeReturn::Ok
        });
    }
    receiver.set_state(gst::State::Playing).unwrap();
    let bus = receiver.bus().unwrap();

    // Playing, with a position, the tags and what the stream accepts.
    wait_for_session(&bus, "a playing session with a position", |s| {
        s.get::<&str>("playback-status") == Ok("playing")
            && s.get::<f64>("position").is_ok_and(|p| p >= 0.0)
    });
    wait_for_session(&bus, "the session's title and controls", |s| {
        s.get::<&str>("title") == Ok("Song")
            && s.get::<&str>("artist") == Ok("Band")
            && s.get::<&str>("album") == Ok("Record")
            && s.get::<f64>("duration") == Ok(90.0)
            && s.get::<bool>("can-pause") == Ok(true)
            && s.get::<bool>("can-seek") == Ok(true)
            && s.get::<&str>("stream") == Ok("s")
    });

    // The metadata went downstream as a tag event (caught at the sink's pad: the
    // bus waits above drop tag messages).
    wait_until("the session's tags at the sink", || {
        let tags = seen_tags.lock().unwrap().clone()?;
        (tags
            .get::<gst::tags::Title>()
            .is_some_and(|t| t.get() == "Song")
            && tags
                .get::<gst::tags::Artist>()
                .is_some_and(|a| a.get() == "Band")
            && tags
                .get::<gst::tags::Album>()
                .is_some_and(|a| a.get() == "Record"))
        .then_some(())
    });

    // Pause from the receiver reaches the sender, which pauses; the receiver sees it.
    assert!(src.emit_by_name::<bool>("stream-control", &[&"pause", &""]));
    let message = sender.bus().unwrap().stream_control();
    let command = message.structure().unwrap();
    assert_eq!(command.get::<&str>("command").unwrap(), "pause");
    sender.set_state(gst::State::Paused).unwrap();
    wait_for_session(&bus, "the paused session", |s| {
        s.get::<&str>("playback-status") == Ok("paused")
    });

    // Parameters that aren't JSON are refused, not sent as null (gmrender under a
    // German locale wrote a decimal comma, and every seek went to the start).
    assert!(!src.emit_by_name::<bool>(
        "stream-control",
        &[&"setPosition", &r#"{"position":20,000}"#]
    ));
    // setPosition carries its parameters.
    assert!(src.emit_by_name::<bool>("stream-control", &[&"setPosition", &r#"{"position":42.5}"#]));
    let message = sender.bus().unwrap().stream_control();
    let command = message.structure().unwrap();
    assert_eq!(command.get::<&str>("command").unwrap(), "setPosition");
    let params: Value = serde_json::from_str(command.get::<&str>("params").unwrap()).unwrap();
    assert_eq!(params["position"], 42.5);

    // The volume goes to this client on the server and comes back.
    assert!(src.emit_by_name::<bool>("set-server-volume", &[&40u32, &false]));
    wait_until("the server volume back at snapsrc", || {
        (src.property::<u32>("volume") == 40).then_some(())
    });

    receiver.set_state(gst::State::Null).unwrap();
    sender.set_state(gst::State::Null).unwrap();
}

/// A controller (Snapweb) moves the session's group to another stream: snapsrc
/// follows it, reports that stream with its title and `url`, and its commands go
/// there (Snapweb for DLNA, step 4).
#[test]
fn snapsrc_follows_its_group_to_another_stream() {
    init();
    let (port, control_port) = (free_port(), free_port());
    let sender = |stream: &str, title: &str, extra: &str| {
        let p = gst::parse::launch(&format!(
            "audiotestsrc is-live=true ! audio/x-raw,format=S16LE,rate=48000,channels=2 \
             ! taginject tags=\"title={title}\" \
             ! snapsink port={port} mode=embedded stream={stream} mdns-name=\"\" \
               buffer-ms=300 controls=play+pause {extra}"
        ))
        .unwrap();
        p.set_state(gst::State::Playing).unwrap();
        p
    };
    let a = sender("a", "First", &format!("control-port={control_port}"));
    let mut ctl = wait_until("the control port", || {
        TcpStream::connect(("127.0.0.1", control_port))
            .ok()
            .map(|_| Controller::connect(control_port))
    });
    let b = sender("b", "Second", "");

    let receiver = gst::parse::launch(&format!(
        "snapsrc name=src port={port} stream=a control-port={control_port} host-id=mover \
         instance=1 ! fakesink sync=false"
    ))
    .unwrap();
    let src = receiver
        .downcast_ref::<gst::Bin>()
        .unwrap()
        .by_name("src")
        .unwrap();
    receiver.set_state(gst::State::Playing).unwrap();
    let bus = receiver.bus().unwrap();
    wait_for_session(&bus, "the session on a", |s| {
        s.get::<&str>("stream") == Ok("a") && s.get::<&str>("title") == Ok("First")
    });

    // Moved, as in Snapweb.
    let group = wait_until("mover's group", || {
        group_id_of(&ctl.call("Server.GetStatus", json!({})), "mover")
    });
    ctl.call("Group.SetStream", json!({"id": group, "stream_id": "b"}));
    wait_for_session(&bus, "the session on b", |s| {
        s.get::<&str>("stream") == Ok("b") && s.get::<&str>("title") == Ok("Second")
    });

    // Its commands now go to b.
    assert!(src.emit_by_name::<bool>("stream-control", &[&"pause", &""]));
    let message = b.bus().unwrap().stream_control();
    assert_eq!(
        message.structure().unwrap().get::<&str>("command").unwrap(),
        "pause"
    );

    for p in [&receiver, &b, &a] {
        p.set_state(gst::State::Null).unwrap();
    }
}

/// The id of client `id`'s group in a `Server.GetStatus` result.
fn group_id_of(status: &Value, id: &str) -> Option<String> {
    status["server"]["groups"].as_array()?.iter().find(|g| {
        g["clients"]
            .as_array()
            .is_some_and(|c| c.iter().any(|c| c["id"] == id))
    })?["id"]
        .as_str()
        .map(str::to_owned)
}

/// The next `snapcast-stream-control` message (at most 10 s), skipping the
/// sink's other element messages (its listener counts).
trait StreamControl {
    fn stream_control(&self) -> gst::Message;
}

impl StreamControl for gst::Bus {
    fn stream_control(&self) -> gst::Message {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let message = self
                .timed_pop_filtered(
                    gst::ClockTime::from_nseconds(u64::try_from(left.as_nanos()).unwrap_or(0)),
                    &[gst::MessageType::Element],
                )
                .expect("no snapcast-stream-control message");
            if message
                .structure()
                .is_some_and(|s| s.name() == "snapcast-stream-control")
            {
                return message;
            }
        }
    }
}

/// Convention 3 (`docs/snapsrc-session-control.md`): a room that joins a playing
/// session reports the group's position and the track's duration to its player,
/// not the time since the room started (it did until 2026-12-13: playbin asks the
/// sink, which answers from its segment).
#[test]
fn playbin_reports_the_groups_position_and_duration() {
    init();
    let (port, control_port) = (free_port(), free_port());
    let sender = gst::parse::launch(&format!(
        "audiotestsrc is-live=true ! audio/x-raw,format=S16LE,rate=48000,channels=2 \
         ! taginject tags=\"title=Song,duration=(guint64)90000000000\" \
         ! snapsink port={port} mode=embedded stream=s mdns-name=\"\" buffer-ms=300 \
           control-port={control_port} controls=play+pause+seek"
    ))
    .unwrap();
    sender.set_state(gst::State::Playing).unwrap();
    wait_until("the control port", || {
        TcpStream::connect(("127.0.0.1", control_port)).ok()
    });
    // The group plays for a while before the room joins.
    std::thread::sleep(Duration::from_secs(3));

    let uri = format!("snapcast-tcp://127.0.0.1:{port}/s?control={control_port}");
    let sink = gst::ElementFactory::make("fakesink")
        .property("sync", true)
        .build()
        .unwrap();
    let player = gst::ElementFactory::make("playbin")
        .property("uri", &uri)
        .property("audio-sink", &sink)
        .build()
        .unwrap();
    player.set_state(gst::State::Playing).unwrap();

    wait_until("the track's duration", || {
        (player.query_duration::<gst::ClockTime>()? == gst::ClockTime::from_seconds(90))
            .then_some(())
    });
    // What listeners hear: the sender's stream time less its buffer (snapsink's
    // `position`). The first anchor (from the join) may be up to a second off; the
    // next whole second corrects it.
    std::thread::sleep(Duration::from_millis(1500));
    for _ in 0..4 {
        let heard = sender
            .query_position::<gst::ClockTime>()
            .expect("sender position")
            .mseconds() as i64
            - 300;
        let room = player
            .query_position::<gst::ClockTime>()
            .expect("room position")
            .mseconds() as i64;
        assert!(
            heard > 3000,
            "the sender ran before the room joined: {heard} ms"
        );
        assert!(
            (room - heard).abs() < 400,
            "room at {room} ms, the group at {heard} ms"
        );
        std::thread::sleep(Duration::from_millis(500));
    }

    player.set_state(gst::State::Null).unwrap();
    sender.set_state(gst::State::Null).unwrap();
}

/// The name and id of client `id` in a `Server.GetStatus` result, if it is there.
fn client_name(status: &Value, id: &str) -> Option<String> {
    status["server"]["groups"]
        .as_array()?
        .iter()
        .filter_map(|g| g["clients"].as_array())
        .flatten()
        .find(|c| c["id"] == id)?["config"]["name"]
        .as_str()
        .map(str::to_owned)
}

/// A `renderer-identity` context with `name` and `id`.
fn identity(name: &str, id: &str) -> gst::Context {
    let mut context = gst::Context::new("renderer-identity", true);
    {
        let s = context.get_mut().unwrap().structure_mut();
        s.set("name", name);
        s.set("id", id);
    }
    context
}

/// Convention 6: snapsrc asks for the room's identity with `need-context`; the
/// player's answer names its Snapcast client and gives its id. Set on a bin
/// beforehand, the context needs no answer; set properties win.
#[test]
fn the_renderer_identity_context_names_the_client() {
    init();
    let (port, control_port) = (free_port(), free_port());
    let sender = gst::parse::launch(&format!(
        "audiotestsrc is-live=true ! audio/x-raw,format=S16LE,rate=48000,channels=2 \
         ! snapsink port={port} mode=embedded stream=s mdns-name=\"\" \
           control-port={control_port}"
    ))
    .unwrap();
    sender.set_state(gst::State::Playing).unwrap();
    wait_until("the control port", || {
        TcpStream::connect(("127.0.0.1", control_port)).ok()
    });
    let status = || Controller::connect(control_port).call("Server.GetStatus", json!({}));

    // 1. Answered on the bus, as gmrender will (a sync handler).
    let asked = Arc::new(Mutex::new(0));
    let receiver = |extra: &str| {
        let pipeline = gst::parse::launch(&format!(
            "snapsrc port={port} stream=s control-port={control_port} instance=1 {extra} \
             ! fakesink"
        ))
        .unwrap();
        let asked = asked.clone();
        pipeline.bus().unwrap().set_sync_handler(move |_, message| {
            if let gst::MessageView::NeedContext(m) = message.view()
                && m.context_type() == "renderer-identity"
            {
                *asked.lock().unwrap() += 1;
                let element = message
                    .src()
                    .unwrap()
                    .downcast_ref::<gst::Element>()
                    .unwrap();
                element.set_context(&identity("Living room", "uuid:room-1"));
            }
            gst::BusSyncReply::Pass
        });
        pipeline.set_state(gst::State::Playing).unwrap();
        pipeline
    };
    let first = receiver("");
    wait_until("the client named after the room", || {
        (client_name(&status(), "uuid:room-1")? == "Living room").then_some(())
    });
    assert_eq!(*asked.lock().unwrap(), 1);
    first.set_state(gst::State::Null).unwrap();

    // 2. Set properties win over the context.
    let second = receiver("host-id=explicit display-name=Kitchen");
    wait_until("the client with its own name and id", || {
        (client_name(&status(), "explicit")? == "Kitchen").then_some(())
    });
    second.set_state(gst::State::Null).unwrap();

    // 3. Set on playbin beforehand: its source inherits it, no question asked.
    let uri = format!("snapcast-tcp://127.0.0.1:{port}/s?control={control_port}");
    let player = gst::ElementFactory::make("playbin")
        .property("uri", &uri)
        .property(
            "audio-sink",
            gst::ElementFactory::make("fakesink").build().unwrap(),
        )
        .build()
        .unwrap();
    player.set_context(&identity("Bedroom", "uuid:room-2"));
    let questions = Arc::new(Mutex::new(0));
    {
        let questions = questions.clone();
        player.bus().unwrap().set_sync_handler(move |_, message| {
            if let gst::MessageView::NeedContext(m) = message.view()
                && m.context_type() == "renderer-identity"
            {
                *questions.lock().unwrap() += 1;
            }
            gst::BusSyncReply::Pass
        });
    }
    player.set_state(gst::State::Playing).unwrap();
    wait_until("the playbin client named after the room", || {
        (client_name(&status(), "uuid:room-2")? == "Bedroom").then_some(())
    });
    assert_eq!(*questions.lock().unwrap(), 0);

    player.set_state(gst::State::Null).unwrap();
    sender.set_state(gst::State::Null).unwrap();
}

/// Convention 2: a room's seek becomes the group's `setPosition` (no flush, the
/// room keeps playing), and the room's position follows once the sender moved, as
/// dms does. With `session-control=false`, snapsrc refuses seeks like a plain live
/// source.
#[test]
fn a_seek_in_a_room_seeks_the_group() {
    init();
    let (port, control_port) = (free_port(), free_port());
    // Not live, so that the sender can seek like a media server's feeder;
    // snapsink paces it.
    let sender = gst::parse::launch(&format!(
        "audiotestsrc ! audio/x-raw,format=S16LE,rate=48000,channels=2 \
         ! taginject tags=\"title=Song,duration=(guint64)90000000000\" \
         ! snapsink port={port} mode=embedded stream=s mdns-name=\"\" buffer-ms=300 \
           control-port={control_port} controls=play+pause+seek"
    ))
    .unwrap();
    sender.set_state(gst::State::Playing).unwrap();
    wait_until("the control port", || {
        TcpStream::connect(("127.0.0.1", control_port)).ok()
    });

    let uri = format!("snapcast-tcp://127.0.0.1:{port}/s?control={control_port}");
    let sink = gst::ElementFactory::make("fakesink")
        .property("sync", true)
        .build()
        .unwrap();
    let player = gst::ElementFactory::make("playbin")
        .property("uri", &uri)
        .property("audio-sink", &sink)
        .build()
        .unwrap();
    player.set_state(gst::State::Playing).unwrap();
    wait_until("the track's duration", || {
        player.query_duration::<gst::ClockTime>().map(|_| ())
    });

    // Seekable, up to the track's end.
    let mut q = gst::query::Seeking::new(gst::Format::Time);
    assert!(player.query(&mut q));
    let (seekable, _, end) = q.result();
    assert!(seekable);
    assert_eq!(
        end,
        gst::GenericFormattedValue::from(gst::ClockTime::from_seconds(90))
    );

    // The seek reaches the sender as setPosition.
    player
        .seek_simple(gst::SeekFlags::FLUSH, gst::ClockTime::from_seconds(42))
        .expect("seek accepted");
    let message = sender.bus().unwrap().stream_control();
    let command = message.structure().unwrap();
    assert_eq!(command.get::<&str>("command").unwrap(), "setPosition");
    let params: Value = serde_json::from_str(command.get::<&str>("params").unwrap()).unwrap();
    assert_eq!(params["position"], 42.0);
    // The room shows the target at once, before the sender reports it.
    wait_until("the room at the seek's target at once", || {
        let p = player.query_position::<gst::ClockTime>()?.seconds();
        (41..=46).contains(&p).then_some(())
    });
    // The sender hasn't moved yet: its reports of the old position are stale and
    // don't pull the room back (host test 31 step 11: 219 s, 8 s, 219 s).
    for _ in 0..15 {
        std::thread::sleep(Duration::from_millis(100));
        let p = player
            .query_position::<gst::ClockTime>()
            .map(|p| p.seconds());
        assert!(
            p.is_some_and(|p| (41..=46).contains(&p)),
            "back at {p:?} s after the seek"
        );
    }

    // The sender moves, as dms would; the room follows without a flush.
    sender
        .seek_simple(gst::SeekFlags::FLUSH, gst::ClockTime::from_seconds(42))
        .unwrap();
    wait_until("the room at the group's new position", || {
        let p = player.query_position::<gst::ClockTime>()?.seconds();
        (41..=46).contains(&p).then_some(())
    });
    let before = sink.property::<Option<gst::Sample>>("last-sample");
    std::thread::sleep(Duration::from_millis(300));
    assert_ne!(
        sink.property::<Option<gst::Sample>>("last-sample")
            .and_then(|s| s.buffer().and_then(|b| b.pts())),
        before.and_then(|s| s.buffer().and_then(|b| b.pts())),
        "the room plays on"
    );
    player.set_state(gst::State::Null).unwrap();

    // Off: refused, nothing sent.
    let room = gst::parse::launch(&format!(
        "snapsrc port={port} stream=s control-port={control_port} session-control=false \
         ! fakesink sync=true"
    ))
    .unwrap();
    room.set_state(gst::State::Playing).unwrap();
    let bus = room.bus().unwrap();
    wait_for_session(&bus, "the session", |s| {
        s.get::<f64>("duration") == Ok(90.0)
    });
    assert!(
        room.seek_simple(gst::SeekFlags::FLUSH, gst::ClockTime::from_seconds(10))
            .is_err()
    );
    let mut q = gst::query::Seeking::new(gst::Format::Time);
    if room.query(&mut q) {
        assert!(!q.result().0, "not seekable with session-control=false");
    }
    room.set_state(gst::State::Null).unwrap();
    sender.set_state(gst::State::Null).unwrap();
}

/// The next message on `bus` that `want` picks, within `within`.
fn next_message(
    bus: &gst::Bus,
    within: Duration,
    want: impl Fn(&gst::Message) -> bool,
) -> Option<gst::Message> {
    let deadline = Instant::now() + within;
    while Instant::now() < deadline {
        if let Some(m) = bus.timed_pop(gst::ClockTime::from_mseconds(50))
            && want(&m)
        {
            return Some(m);
        }
    }
    None
}

fn requested_state(m: &gst::Message) -> Option<gst::State> {
    match m.view() {
        gst::MessageView::RequestState(r) => Some(r.requested_state()),
        _ => None,
    }
}

/// The next stream command at the sender, if one comes within `within`.
fn next_command(sender: &gst::Element, within: Duration) -> Option<String> {
    next_message(&sender.bus().unwrap(), within, |m| {
        m.structure()
            .is_some_and(|s| s.name() == "snapcast-stream-control")
    })
    .map(|m| m.structure().unwrap().get::<String>("command").unwrap())
}

/// Conventions 1, 4 and 5: two rooms in one session. The user's Pause in one room
/// pauses the group, the other room is asked to follow (`request-state`) and sends
/// nothing back; Play in that room resumes the group, and the first follows. Stop
/// leaves the group alone, and a room that joins a paused group with Play resumes
/// it. Both report their controls as shared.
#[test]
fn pause_and_play_in_one_room_act_on_the_group() {
    init();
    let (port, control_port) = (free_port(), free_port());
    let sender = gst::parse::launch(&format!(
        "audiotestsrc is-live=true ! audio/x-raw,format=S16LE,rate=48000,channels=2 \
         ! snapsink port={port} mode=embedded stream=s mdns-name=\"\" buffer-ms=300 \
           control-port={control_port} controls=play+pause+seek"
    ))
    .unwrap();
    sender.set_state(gst::State::Playing).unwrap();
    wait_until("the control port", || {
        TcpStream::connect(("127.0.0.1", control_port)).ok()
    });
    let uri = format!("snapcast-tcp://127.0.0.1:{port}/s?control={control_port}");
    let room = || {
        let player = gst::ElementFactory::make("playbin")
            .property("uri", &uri)
            .property(
                "audio-sink",
                gst::ElementFactory::make("fakesink")
                    .property("sync", true)
                    .build()
                    .unwrap(),
            )
            .build()
            .unwrap();
        player.set_state(gst::State::Playing).unwrap();
        let bus = player.bus().unwrap();
        let controls = next_message(&bus, TIMEOUT, |m| {
            m.structure()
                .is_some_and(|s| s.name() == "transport-controls")
        })
        .expect("transport-controls");
        let s = controls.structure().unwrap();
        assert_eq!(s.get::<bool>("shared"), Ok(true));
        assert_eq!(s.get::<&str>("playback-medium"), Ok("X-SNAPCAST-SESSION"));
        wait_for_session(&bus, "the playing session", |s| {
            s.get::<&str>("playback-status") == Ok("playing")
        });
        player
    };
    let a = room();
    let b = room();
    let quiet = Duration::from_millis(700);
    // Nothing was sent on the way: both joined a playing group.
    assert_eq!(next_command(&sender, quiet), None);

    // Pause in A: the group pauses (the sender acts, as dms does); B follows.
    a.set_state(gst::State::Paused).unwrap();
    assert_eq!(next_command(&sender, TIMEOUT).as_deref(), Some("pause"));
    sender.set_state(gst::State::Paused).unwrap();
    let asked = next_message(&b.bus().unwrap(), TIMEOUT, |m| requested_state(m).is_some())
        .expect("request-state at B");
    assert_eq!(requested_state(&asked), Some(gst::State::Paused));
    // A paused itself: nobody asks it.
    assert!(next_message(&a.bus().unwrap(), quiet, |m| requested_state(m).is_some()).is_none());
    b.set_state(gst::State::Paused).unwrap(); // B's player follows: no echo
    assert_eq!(next_command(&sender, quiet), None);

    // Play in B: the group resumes; A follows.
    b.set_state(gst::State::Playing).unwrap();
    assert_eq!(next_command(&sender, TIMEOUT).as_deref(), Some("play"));
    sender.set_state(gst::State::Playing).unwrap();
    let asked = next_message(&a.bus().unwrap(), TIMEOUT, |m| requested_state(m).is_some())
        .expect("request-state at A");
    assert_eq!(requested_state(&asked), Some(gst::State::Playing));
    a.set_state(gst::State::Playing).unwrap();
    assert_eq!(next_command(&sender, quiet), None);

    // Stop in A (gmrender: READY): only A leaves.
    a.set_state(gst::State::Ready).unwrap();
    assert_eq!(next_command(&sender, quiet), None);

    // A room joining a paused group with Play resumes it.
    b.set_state(gst::State::Paused).unwrap();
    assert_eq!(next_command(&sender, TIMEOUT).as_deref(), Some("pause"));
    sender.set_state(gst::State::Paused).unwrap();
    wait_for_session(&b.bus().unwrap(), "the paused session", |s| {
        s.get::<&str>("playback-status") == Ok("paused")
    });
    a.set_state(gst::State::Playing).unwrap();
    assert_eq!(next_command(&sender, TIMEOUT).as_deref(), Some("play"));

    for p in [&a, &b, &sender] {
        p.set_state(gst::State::Null).unwrap();
    }
}

/// `session-control=false`: the controls aren't shared, and a pause stays in the room.
#[test]
fn without_session_control_a_pause_stays_in_the_room() {
    init();
    let (port, control_port) = (free_port(), free_port());
    let sender = gst::parse::launch(&format!(
        "audiotestsrc is-live=true ! audio/x-raw,format=S16LE,rate=48000,channels=2 \
         ! snapsink port={port} mode=embedded stream=s mdns-name=\"\" \
           control-port={control_port} controls=play+pause"
    ))
    .unwrap();
    sender.set_state(gst::State::Playing).unwrap();
    wait_until("the control port", || {
        TcpStream::connect(("127.0.0.1", control_port)).ok()
    });
    let room = gst::parse::launch(&format!(
        "snapsrc port={port} stream=s control-port={control_port} session-control=false \
         ! fakesink sync=true"
    ))
    .unwrap();
    room.set_state(gst::State::Playing).unwrap();
    let bus = room.bus().unwrap();
    let controls = next_message(&bus, TIMEOUT, |m| {
        m.structure()
            .is_some_and(|s| s.name() == "transport-controls")
    })
    .expect("transport-controls");
    assert_eq!(
        controls.structure().unwrap().get::<bool>("shared"),
        Ok(false)
    );
    wait_for_session(&bus, "the session", |s| {
        s.get::<&str>("playback-status") == Ok("playing")
    });
    room.set_state(gst::State::Paused).unwrap();
    assert_eq!(next_command(&sender, Duration::from_millis(700)), None);
    room.set_state(gst::State::Null).unwrap();
    sender.set_state(gst::State::Null).unwrap();
}

/// Convention 8: a group controller moves the room to another stream; snapsrc
/// tells the player with a redirect to that stream's item URL. A stream without a
/// URL gets no redirect (only a log line).
#[test]
fn a_moved_room_redirects_its_player() {
    init();
    let (port, control_port) = (free_port(), free_port());
    let sender = |stream: &str, tags: &str, extra: &str| {
        let p = gst::parse::launch(&format!(
            "audiotestsrc is-live=true ! audio/x-raw,format=S16LE,rate=48000,channels=2 \
             ! taginject tags=\"{tags}\" \
             ! snapsink port={port} mode=embedded stream={stream} mdns-name=\"\" \
               buffer-ms=300 controls=play+pause {extra}"
        ))
        .unwrap();
        p.set_state(gst::State::Playing).unwrap();
        p
    };
    let a = sender(
        "a",
        "title=First,location=http://media/a.flac",
        &format!("control-port={control_port}"),
    );
    let mut ctl = wait_until("the control port", || {
        TcpStream::connect(("127.0.0.1", control_port))
            .ok()
            .map(|_| Controller::connect(control_port))
    });
    let b = sender("b", "title=Second,location=http://media/b.flac", "");
    let c = sender("c", "title=Third", "");

    let room = gst::parse::launch(&format!(
        "snapsrc port={port} stream=a control-port={control_port} host-id=moved \
         instance=1 ! fakesink sync=true"
    ))
    .unwrap();
    room.set_state(gst::State::Playing).unwrap();
    let bus = room.bus().unwrap();
    wait_for_session(&bus, "the session on a", |s| {
        s.get::<&str>("url") == Ok("http://media/a.flac")
    });
    let redirect = |within: Duration| {
        next_message(&bus, within, |m| {
            matches!(m.view(), gst::MessageView::Redirect(_))
        })
        .map(|m| {
            let gst::MessageView::Redirect(r) = m.view() else {
                unreachable!()
            };
            r.entries().next().unwrap().0.to_owned()
        })
    };
    // Joining the stream asked for is no move.
    assert_eq!(redirect(Duration::from_millis(700)), None);

    let group = wait_until("the room's group", || {
        group_id_of(&ctl.call("Server.GetStatus", json!({})), "moved")
    });
    let mut move_to = |stream: &str| {
        ctl.call("Group.SetStream", json!({"id": group, "stream_id": stream}));
    };
    move_to("b");
    assert_eq!(redirect(TIMEOUT).as_deref(), Some("http://media/b.flac"));
    move_to("c");
    assert_eq!(redirect(Duration::from_millis(1500)), None, "c has no URL");
    move_to("a");
    assert_eq!(redirect(TIMEOUT).as_deref(), Some("http://media/a.flac"));

    for p in [&room, &c, &b, &a] {
        p.set_state(gst::State::Null).unwrap();
    }
}

/// The volume and mute of client `id` in a `Server.GetStatus` result.
fn client_volume(status: &Value, id: &str) -> Option<(u64, bool)> {
    let client = status["server"]["groups"]
        .as_array()?
        .iter()
        .filter_map(|g| g["clients"].as_array())
        .flatten()
        .find(|c| c["id"] == id)?;
    let volume = &client["config"]["volume"];
    Some((volume["percent"].as_u64()?, volume["muted"].as_bool()?))
}

/// Convention 9: in a session, the room's volume is the player's (playbin's
/// `volume` element here, a sound server's stream volume with `pulsesink`), kept in
/// sync with the server both ways; snapsrc then leaves the samples alone. At the
/// start, the player's volume goes to the server.
#[test]
fn the_room_volume_is_the_players() {
    use gst_audio::prelude::*;
    use gst_audio::{StreamVolume, StreamVolumeFormat::Cubic};
    init();
    let (port, control_port) = (free_port(), free_port());
    let sender = gst::parse::launch(&format!(
        "audiotestsrc is-live=true volume=0.8 ! audio/x-raw,format=S16LE,rate=48000,channels=2 \
         ! snapsink port={port} mode=embedded stream=s mdns-name=\"\" buffer-ms=300 \
           control-port={control_port} controls=play+pause"
    ))
    .unwrap();
    sender.set_state(gst::State::Playing).unwrap();
    let mut ctl = wait_until("the control port", || {
        TcpStream::connect(("127.0.0.1", control_port))
            .ok()
            .map(|_| Controller::connect(control_port))
    });

    let uri = format!("snapcast-tcp://127.0.0.1:{port}/s?control={control_port}");
    let player = gst::ElementFactory::make("playbin")
        .property("uri", &uri)
        .property(
            "audio-sink",
            gst::ElementFactory::make("fakesink")
                .property("sync", true)
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();
    player.set_context(&identity("Study", "uuid:vol"));
    let volume = player.dynamic_cast_ref::<StreamVolume>().unwrap().clone();
    volume.set_volume(Cubic, 0.6);
    // The loudest sample snapsrc sends (F32).
    let peak = Arc::new(Mutex::new(0.0f32));
    {
        let peak = peak.clone();
        player.connect("source-setup", false, move |args| {
            let source = args[1].get::<gst::Element>().unwrap();
            let peak = peak.clone();
            source.static_pad("src").unwrap().add_probe(
                gst::PadProbeType::BUFFER,
                move |_, info| {
                    if let Some(buffer) = info.buffer() {
                        let map = buffer.map_readable().unwrap();
                        let loudest = map
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .map(|b| f32::from_le_bytes(*b).abs())
                            .fold(0.0f32, f32::max);
                        let mut peak = peak.lock().unwrap();
                        *peak = (*peak).max(loudest);
                    }
                    gst::PadProbeReturn::Ok
                },
            );
            None
        });
    }
    player.set_state(gst::State::Playing).unwrap();
    let mut server = || client_volume(&ctl.call("Server.GetStatus", json!({})), "uuid:vol");

    // 1. The player's volume goes to the server.
    wait_until("the player's volume on the server", || {
        (server()? == (60, false)).then_some(())
    });

    // 2. A controller's volume goes to the player; the samples stay at unity.
    Controller::connect(control_port).call(
        "Client.SetVolume",
        json!({"id": "uuid:vol", "volume": {"percent": 25, "muted": false}}),
    );
    wait_until("the server's volume on the player", || {
        ((volume.volume(Cubic) - 0.25).abs() < 0.01).then_some(())
    });
    std::thread::sleep(Duration::from_millis(500));
    *peak.lock().unwrap() = 0.0;
    std::thread::sleep(Duration::from_millis(500));
    let loudest = *peak.lock().unwrap();
    assert!(
        loudest > 0.7,
        "snapsrc scaled the samples (peak {loudest}), the player has the volume"
    );

    // 3. The player's changes go to the server (after the echo window).
    std::thread::sleep(Duration::from_millis(600));
    volume.set_volume(Cubic, 0.8);
    wait_until("the player's new volume on the server", || {
        (server()? == (80, false)).then_some(())
    });
    volume.set_mute(true);
    wait_until("the player's mute on the server", || {
        (server()? == (80, true)).then_some(())
    });
    assert!((volume.volume(Cubic) - 0.8).abs() < 0.01, "no echo back");

    player.set_state(gst::State::Null).unwrap();
    sender.set_state(gst::State::Null).unwrap();
}

/// Convention 10: when the group's track ends (the session goes from playing to
/// `stopped`), the room plays out its audio and ends the stream (EOS), so that the
/// player moves on as at the end of a file; it is not asked to pause (host test 31,
/// 2026-12-13: control points showed Paused and stayed on the track).
#[test]
fn the_end_of_the_groups_track_ends_the_rooms_stream() {
    init();
    let (port, control_port) = (free_port(), free_port());
    // About 4 s of audio, then EOS: snapsink reports the stream `stopped`.
    let sender = gst::parse::launch(&format!(
        "audiotestsrc is-live=true samplesperbuffer=4800 num-buffers=40 \
         ! audio/x-raw,format=S16LE,rate=48000,channels=2 \
         ! snapsink port={port} mode=embedded stream=s mdns-name=\"\" buffer-ms=300 \
           control-port={control_port} controls=play+pause+seek"
    ))
    .unwrap();
    sender.set_state(gst::State::Playing).unwrap();
    wait_until("the control port", || {
        TcpStream::connect(("127.0.0.1", control_port)).ok()
    });
    let uri = format!("snapcast-tcp://127.0.0.1:{port}/s?control={control_port}");
    let player = gst::ElementFactory::make("playbin")
        .property("uri", &uri)
        .property(
            "audio-sink",
            gst::ElementFactory::make("fakesink")
                .property("sync", true)
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();
    player.set_state(gst::State::Playing).unwrap();
    let bus = player.bus().unwrap();
    let started = Instant::now();
    let end = next_message(&bus, TIMEOUT, |m| {
        matches!(
            m.view(),
            gst::MessageView::Eos(_) | gst::MessageView::RequestState(_)
        )
    })
    .expect("the end of the track");
    assert!(
        matches!(end.view(), gst::MessageView::Eos(_)),
        "the room was asked to {:?} instead of ending",
        requested_state(&end)
    );
    // After the track's audio, not at once.
    assert!(
        started.elapsed() > Duration::from_secs(2),
        "EOS after {:?}",
        started.elapsed()
    );
    player.set_state(gst::State::Null).unwrap();
    sender.set_state(gst::State::Null).unwrap();
}

/// `adjust-sink` also inside playbin, where the source is linked only once data
/// flows: the sink must end up at `slave-method=resample` (host test 31, 2026-12-13:
/// every gmrender room ran at `skew`). ALSA's `null` device is a real audio sink
/// without a sound card.
#[test]
fn adjust_sink_reaches_the_sink_inside_playbin() {
    init();
    if gst::ElementFactory::find("alsasink").is_none() {
        eprintln!("skipped: no alsasink");
        return;
    }
    let port = free_port();
    let sender = gst::parse::launch(&format!(
        "audiotestsrc is-live=true ! audio/x-raw,format=S16LE,rate=48000,channels=2 \
         ! snapsink port={port} mode=embedded stream=s mdns-name=\"\" buffer-ms=300"
    ))
    .unwrap();
    sender.set_state(gst::State::Playing).unwrap();
    let sink = gst::ElementFactory::make("alsasink")
        .property("device", "null")
        .build()
        .unwrap();
    let player = gst::ElementFactory::make("playbin")
        .property("uri", format!("snapcast-tcp://127.0.0.1:{port}/s"))
        .property("audio-sink", &sink)
        .build()
        .unwrap();
    player.set_state(gst::State::Playing).unwrap();
    let method = || {
        sink.property_value("slave-method")
            .get::<&gst::glib::EnumValue>()
            .map(|v| v.nick().to_owned())
            .unwrap_or_default()
    };
    wait_until("slave-method=resample on the sink", || {
        (method() == "resample").then_some(())
    });
    player.set_state(gst::State::Null).unwrap();
    sender.set_state(gst::State::Null).unwrap();
}
