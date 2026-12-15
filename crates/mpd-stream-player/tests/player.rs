//! The player against a small HTTP server that streams WAV as MPD's httpd output does
//! (a header with a fake data length, then PCM without end).

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use mpd_stream_player::{Endpoint, Event, Kind, PlayState, Player, Settings, Stream, choose};

const RATE: u32 = 44_100;

fn wav_header() -> Vec<u8> {
    // MPD's wave encoder: a fake data length of 0x0FFFFFFF.
    let data_size: u32 = 0x0FFF_FFFF;
    let mut h = Vec::with_capacity(44);
    h.extend_from_slice(b"RIFF");
    h.extend_from_slice(&(36 + data_size).to_le_bytes());
    h.extend_from_slice(b"WAVEfmt ");
    h.extend_from_slice(&16u32.to_le_bytes());
    h.extend_from_slice(&1u16.to_le_bytes()); // PCM
    h.extend_from_slice(&2u16.to_le_bytes()); // channels
    h.extend_from_slice(&RATE.to_le_bytes());
    h.extend_from_slice(&(RATE * 4).to_le_bytes());
    h.extend_from_slice(&4u16.to_le_bytes());
    h.extend_from_slice(&16u16.to_le_bytes());
    h.extend_from_slice(b"data");
    h.extend_from_slice(&data_size.to_le_bytes());
    h
}

/// Serves every connection a WAV stream of silence in real time, until the client
/// goes away. Returns the port.
fn serve_wav() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(mut conn) = conn else { continue };
            thread::spawn(move || {
                let mut request = Vec::new();
                let mut byte = [0u8; 1];
                while !request.ends_with(b"\r\n\r\n") {
                    if conn.read(&mut byte).unwrap_or(0) == 0 {
                        return;
                    }
                    request.push(byte[0]);
                }
                let head =
                    "HTTP/1.0 200 OK\r\nContent-Type: audio/wav\r\nConnection: close\r\n\r\n";
                if conn.write_all(head.as_bytes()).is_err()
                    || conn.write_all(&wav_header()).is_err()
                {
                    return;
                }
                // 20 ms of silence every 20 ms.
                let chunk = vec![0u8; (RATE / 50 * 4) as usize];
                while conn.write_all(&chunk).is_ok() {
                    thread::sleep(Duration::from_millis(20));
                }
            });
        }
    });
    port
}

fn player() -> (Player, mpsc::Receiver<Event>) {
    gst::init().unwrap();
    let (tx, rx) = mpsc::channel();
    let settings = Settings {
        sink: "fakesink sync=true".into(),
        ..Settings::default()
    };
    let tx = std::sync::Mutex::new(tx);
    let player = Player::new(settings, move |e| {
        let _ = tx.lock().unwrap().send(e);
    });
    (player, rx)
}

/// Waits for an event of the current generation that `matches`.
fn wait_for(
    rx: &mpsc::Receiver<Event>,
    generation: u64,
    what: &str,
    matches: impl Fn(&Event) -> bool,
) -> Event {
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    loop {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        match rx.recv_timeout(left) {
            Ok(e) if e.generation() == generation && matches(&e) => return e,
            Ok(Event::Ended { error, .. }) if error.is_some() => {
                panic!("pipeline failed while waiting for {what}: {error:?}")
            }
            Ok(_) => continue,
            Err(_) => panic!("no {what} within 10 s"),
        }
    }
}

#[test]
fn plays_an_http_stream_and_follows_the_state() {
    let port = serve_wav();
    let (mut player, rx) = player();
    let streams = [Stream {
        uri: format!("http://<MPD>:{port}/"),
        mime: Some("audio/wav".into()),
        enabled: true,
    }];
    let endpoint = choose(&streams, "127.0.0.1", None).unwrap();
    assert_eq!(endpoint.kind, Kind::Other);
    assert_eq!(endpoint.uri, format!("http://127.0.0.1:{port}/"));

    player.update(PlayState::Play, Some(&endpoint)).unwrap();
    let generation = player.generation();
    wait_for(&rx, generation, "Playing", |e| {
        matches!(e, Event::Playing { .. })
    });

    // The same state again changes nothing.
    player.update(PlayState::Play, Some(&endpoint)).unwrap();
    assert_eq!(player.generation(), generation);

    // Pause tears an HTTP stream down; play builds it again.
    player.update(PlayState::Pause, Some(&endpoint)).unwrap();
    assert!(player.pipeline().is_none());
    player.update(PlayState::Play, Some(&endpoint)).unwrap();
    let generation = player.generation();
    wait_for(&rx, generation, "Playing after pause", |e| {
        matches!(e, Event::Playing { .. })
    });

    player.update(PlayState::Stop, Some(&endpoint)).unwrap();
    assert!(player.endpoint().is_none());
    // Late events of the stopped pipeline don't match any more.
    assert_ne!(player.generation(), generation);
}

#[test]
fn reports_a_stream_that_is_not_there() {
    // A port nobody listens on: bind, take the port, close.
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let (mut player, rx) = player();
    let endpoint = Endpoint::new(format!("http://127.0.0.1:{port}/"));
    // The error comes either from set_state or as an event.
    if player.update(PlayState::Play, Some(&endpoint)).is_ok() {
        let generation = player.generation();
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        loop {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            match rx.recv_timeout(left) {
                Ok(Event::Ended {
                    generation: g,
                    error: Some(_),
                    ..
                }) if g == generation => break,
                Ok(_) => continue,
                Err(_) => panic!("no error within 10 s"),
            }
        }
        // The dead pipeline stays until restart.
        assert_eq!(player.endpoint(), Some(&endpoint));
        player.restart().ok();
        // Stopped (+1) and started again (+1).
        assert_eq!(player.generation(), generation + 2);
    }
}
