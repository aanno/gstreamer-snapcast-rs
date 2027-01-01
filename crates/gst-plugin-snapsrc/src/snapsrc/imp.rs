//! `snapsrc` implementation.
//!
//! # Timing
//!
//! `gst-snapcast-engine` hands out frames with a *local play-out time* in the
//! monotonic Snapcast clock domain (server timestamp corrected by Snapcast's
//! time sync plus the configured buffer): the moment the sound must come out of
//! the speaker. A sink renders a buffer at `PTS + pipeline latency` (and audio
//! sinks compensate their device delay within that latency). So we stamp each
//! buffer one pipeline latency *before* its play-out time, sampling the pipeline
//! clock:
//!
//! ```text
//! pts = clock.time() + (playout_usec - now_usec()) - base_time - latency
//! ```
//!
//! Network arrival time is never used. The pipeline announces its latency with a
//! LATENCY event, which sinks forward upstream; it arrives after the first
//! buffers and may change, so a change marks the next buffer DISCONT.
//!
//! Without the `- latency` term, the sound came out one pipeline latency late:
//! +62 ms behind `alsasink` (65 ms latency), while the C++ snapclient was on time
//! (L13; `aloop_*_plays_on_the_server_timeline`, 2026-11-19).
//!
//! Buffers arrive roughly `buffer-ms` ahead of their PTS.
//!
//! # Clock
//!
//! The element does not provide a clock. In a live pipeline the pipeline then
//! uses the system clock (`CLOCK_MONOTONIC`, the Snapcast clock domain): audio
//! sinks can offer their card's clock only after caps negotiation, too late for
//! the clock selection at PAUSED→PLAYING. Another live element (e.g. `alsasrc`)
//! may provide its card's clock instead; the formula above maps onto any clock.
//!
//! Two mechanisms keep the output on the Snapcast timeline:
//!
//! - **The audio sink** slaves its card to the pipeline clock. With its default
//!   `slave-method=skew` it follows the card and jumps back only after
//!   `drift-tolerance` (40 ms), and its start-up calibration left each run off by
//!   up to ~4 ms (L12 and start-up alignment, aloop tests 2026-11-19). With
//!   `slave-method=resample` it inserts/drops single samples continuously: rate
//!   error +4 ppm on a −300 ppm card, within 1 ms of the server timeline.
//!   `adjust-sink` (default on) therefore sets `resample` on the first audio sink
//!   downstream, if it is still at `skew`.
//! - **[`super::align`]** keeps the PTS contiguous, and corrects the difference
//!   between the ideal PTS and the sample count by inserting/dropping single frames.
//!   That absorbs time-sync steps (L5) and the drift of the pipeline clock against
//!   the Snapcast clock, if the pipeline clock is a card clock.
//!
//! Until 2026-11-19 the element provided a monotonic system clock itself. That is
//! equivalent for the sink, but it made snapsrc the clock provider even when
//! another element's clock would have been the better choice.

//! # Volume
//!
//! The server's volume and mute for this client (set by a controller, e.g. on a
//! C++ snapserver) are applied to the samples, with the C++ snapclient's volume
//! curve (`gain = (10^v - 1) / 9`, `gst_snapcast_engine::client::gain`): about even
//! steps in dB, and the same loudness as a C++ client at the same percent. They are
//! shown in the read-only `volume`/`mute` properties. A change is ramped across one buffer instead of jumping (no click).
//! The properties follow the client's events, not the audio: a C++ snapserver
//! sends no audio at all to a muted client, so snapsrc then produces no buffers.
//!
//! With `apply-volume=false` the samples are left alone (like the C++ snapclient's
//! `--mixer none`): the application applies `volume`/`mute` itself, e.g. as the
//! audio sink's stream volume, so that the sound server's mixer shows it (the
//! gmrender fork does this in sessions, `docs/dlna/dlna-tests.md` finding 12).
//!
//! In a session (with `session-control`, convention 9) the room's volume is the
//! player's: the first element downstream with a stream volume (`GstStreamVolume`:
//! `pulsesink`'s stream volume, or playbin's `volume` element, i.e. playbin's
//! `volume`/`mute`). snapsrc looks for it after each of the first buffers (inside
//! playbin the source is linked only once data flows). Found, it sends the
//! element's volume to the server (a sound server restores the stream's last
//! volume), then keeps both in sync: the server's changes go to the element, the
//! element's (the player's, the desktop mixer's) to the server, both as cubic
//! percent, what desktop mixers show. The element's notifications within
//! `VOLUME_QUIET` after snapsrc set it are late echoes; it is read once when the
//! window ends. The samples ramp to unity: the volume is applied once, downstream.
//! Without such an element (e.g. `alsasink`), snapsrc scales as above.
//!
//! # Sessions
//!
//! With `stream` set (or a `snapcast-tcp://host/stream` URI), the client joins that
//! stream and keeps a control connection to the server (`gst-snapcast-engine`,
//! `client::session`), so that an application can treat the stream as a shared
//! session, e.g. a DLNA renderer (`docs/dlna/dlna-snapcast-protocol.md`):
//!
//! - The stream's properties are posted as an element message `snapcast-session`
//!   whenever they change: `stream` (the stream the session follows: `stream`,
//!   or the one a controller moved this client's group to since; Snapweb),
//!   `url` (the item's location from the stream's metadata, or empty),
//!   `playback-status` (`playing`, `paused`,
//!   `stopped`, or empty), `position` and `duration` (seconds, -1 if unknown),
//!   `title`, `artist` (the names joined with ", "), `album`, `can-play`,
//!   `can-pause`, `can-seek`, and `properties` (all of them as JSON).
//! - **Tags:** the track's title, artists and album go downstream as a stream tag
//!   event when they change, so sinks and applications see what plays like any
//!   player's tags (`pulsesink` shows them in pavucontrol, gmrender passes them on
//!   as UPnP metadata; `pipewiresink` ignores tags, `docs/pipewire.md`). No tag
//!   is sent until there is metadata; a change to none sends an empty list. Without
//!   a session there is no metadata, so a plain `snapsrc` sends no tags.
//! - The action signal `stream-control(command, params-json)` sends
//!   `Stream.Control` for the stream (e.g. `pause`, or `setPosition` with
//!   `{"position":90}`). It acts on the session, so on every client playing it.
//! - The action signal `set-server-volume(percent, mute)` sets this client's volume
//!   on the server (`Client.SetVolume`). It comes back as `volume`/`mute`, and
//!   Snapweb shows it.
//! - `display-name` names the client on the server (`Client.SetName`) when it has
//!   no name there yet; Snapweb shows that name instead of the host name. With
//!   several clients on one host (DLNA rooms), give each its own `host-id` too:
//!   its id then stays the same from session to session (each host id counts its
//!   instances on its own), so the server's name and volume stay with it.
//!
//! While the session is paused, the server sends nothing and snapsrc fills silence
//! ("Gaps"); the pipeline itself keeps playing.
//!
//! The multiroom conventions (`docs/snapsrc-session-control.md`) built so far:
//!
//! - **Position and duration (convention 3):** a player asks its sinks for the
//!   position, and `GstBaseSink` answers from its segment and the clock without
//!   asking upstream: the time since this room started (2026-12-13, playbin). So
//!   snapsrc puts the group's position into the segment: when a new position
//!   arrives (the sender reports the position listeners hear, in whole seconds, once
//!   a second) and the stream time of the next buffer is more than
//!   `POSITION_TOLERANCE_NS` off, it sends a new segment that keeps the running time
//!   (`start` = the buffer's PTS, `base` = its running time) and sets `time` to the
//!   group's position at the moment the buffer is heard. The running time is
//!   untouched, so the timing is too. A duration query is answered with the track's
//!   duration. While the group is paused and the pipeline isn't, the position runs
//!   on with the silence (until convention 4 pauses the pipeline).
//! - **The room's identity (convention 6):** at NULL → READY, snapsrc posts
//!   `need-context` for `renderer-identity` unless it has that context already
//!   (set on the element or a bin above it). A player answers with a context whose
//!   structure has `name` and `id`; they become `display-name` and `host-id` unless
//!   those properties are set.
//! - **Seek (convention 2):** a seek in time at normal rate becomes the group's
//!   `setPosition`; GstBaseSrc's seek is never used (a live source can't), and the
//!   room doesn't flush: the group's audio after the jump arrives with the group's
//!   timing.
//! - **Pause and Play (convention 1):** the user's PLAYING -> PAUSED sends `pause`,
//!   PAUSED -> PLAYING sends `play`, if the group isn't in that state already.
//!   The user's: the top-level target state is PAUSED or PLAYING; Stop and a new
//!   track pass PAUSED on their way to READY (see `player_state_changed`).
//! - **Paused or resumed elsewhere (convention 4):** a change of the group's
//!   playback status that differs from the player's target posts `request-state`.
//! - **Shared controls (convention 5):** the element message `transport-controls`
//!   (`shared`, and `playback-medium` while shared) at READY -> PAUSED.
//! - **A moved room (convention 8):** when a group controller moves this client to
//!   another stream, a `GST_MESSAGE_REDIRECT` with the item's URL from the stream's
//!   metadata (see `follow_move`).
//! - **The room's volume (convention 9):** see "Volume".
//! - **The end of the group's track (convention 10):** when the session goes from
//!   playing to `stopped` (the sender's file ended, or a controller stopped it),
//!   the room plays out the audio it has and then ends the stream (EOS) at the first
//!   gap, instead of being asked to pause: the player moves on as at the end of a
//!   file (playbin's next URI, or its control point's next item). Found missing in
//!   host test 31 (2026-12-13): control points showed Paused and stayed.
//! - `session-control=false` switches the conventions 1, 2, 4, 8, 9 and 10 off
//!   (`shared` false).

//! # Gaps
//!
//! When the server sends nothing (the sender is paused, the server is gone, or a
//! C++ snapserver mutes this client), snapsrc outputs silence buffers flagged GAP,
//! so that downstream sees a live source whose time goes on: sinks play silence,
//! recorders and mixers keep a continuous timeline. A slot is filled shortly
//! (`GAP_LEAD_NS`, 50 ms) before it is rendered; real audio for it would have arrived
//! about `buffer-ms` earlier. When audio returns, the hole up to its first frame is
//! bridged with one more silence buffer, so the output stays contiguous (no resync, no
//! DISCONT), and frames for slots already filled are dropped. A hole in the stream
//! itself (a jump forward beyond the aligner's resync threshold, e.g. a live sender
//! re-anchoring its timestamps after a pause) is bridged the same way. Before the
//! first frame there is nothing to continue, so no silence.
//!
//! # Late frames
//!
//! Downstream decides when `create()` runs: an audio sink blocks the streaming
//! thread until its ring buffer has room, so a frame may leave the client queue
//! only shortly before its render time. A frame is late only once that render
//! time (`PTS + latency`, i.e. its play-out time) has passed; it is then dropped
//! and the next buffer marked DISCONT, e.g. frames queued while PAUSED.
//!
//! An earlier version stamped `pts = playout` but still checked `playout < now`:
//! behind `pulsesink` (130 ms latency, small ring buffer) about every fourth
//! 96 ms block was dropped as "late" although the sink could still render it
//! (audible gaps, 2026-11-19; `aloop_snapsrc_loses_no_frames_behind_a_high_latency_sink`).

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex};

use gst::glib;
use gst::glib::translate::FromGlib;
use gst::prelude::*;
use gst::subclass::prelude::*;
use gst_audio::prelude::*;
use gst_base::subclass::base_src::CreateSuccess;
use gst_base::subclass::prelude::*;
use gst_snapcast_engine::client::{
    self, ClientHandle, ClientOptions, SessionControl, SessionProperties,
};
use gst_snapcast_engine::{now_usec, runtime};

use super::align::{self, Aligner};
use super::uri::{self, SnapUri};
use tokio::sync::watch;

static CAT: LazyLock<gst::DebugCategory> = LazyLock::new(|| {
    gst::DebugCategory::new(
        "snapsrc",
        gst::DebugColorFlags::empty(),
        Some("Snapcast client source"),
    )
});

const DEFAULT_HOST: &str = "127.0.0.1";
// Snapcast's default stream port (snapcast_proto::DEFAULT_STREAM_PORT).
const DEFAULT_PORT: u32 = 1704;
const DEFAULT_CLIENT_NAME: &str = "gst-snapsrc";
/// 0 = automatic: the lowest number no other snapsrc on this host uses.
const DEFAULT_INSTANCE: u32 = 0;
const DEFAULT_LATENCY_MS: i32 = 0;
const DEFAULT_ADJUST_SINK: bool = true;
const DEFAULT_APPLY_VOLUME: bool = true;
/// The multiroom conventions in a session (decided 2026-12-12: on by default).
const DEFAULT_SESSION_CONTROL: bool = true;
/// Name of the element message with the session's stream properties.
const SESSION_MESSAGE: &str = "snapcast-session";
/// The element message saying whether the transport controls are shared (5).
const TRANSPORT_CONTROLS: &str = "transport-controls";
/// What a UPnP renderer may report as `PlaybackStorageMedium` while they are; what
/// `dlna-relay` reads.
const PLAYBACK_MEDIUM: &str = "X-SNAPCAST-SESSION";
/// The context type a player answers with the room's name and id (convention 6).
const IDENTITY_CONTEXT: &str = "renderer-identity";
/// The stream time may be this far off the group's position before snapsrc sends a
/// new segment. The anchor is good to tens of milliseconds (the sender reports when
/// a second ticks over), a first one from the join up to a second.
const POSITION_TOLERANCE_NS: i64 = 250_000_000;

/// How long `create()` waits for a frame before it checks for a gap to fill.
const GAP_POLL: std::time::Duration = std::time::Duration::from_millis(10);
/// Silence for an open gap goes out this long before it is rendered.
const GAP_LEAD_NS: i64 = 50_000_000;
/// The longest silence buffer for a gap that is still open.
const MAX_GAP_CHUNK_NS: i64 = 100_000_000;
/// Jumps of the ideal PTS beyond this are bridged with silence (forward) or trimmed
/// (backward) at once; smaller ones are the aligner's gradual correction. Well above
/// the clock-reading jitter (a fraction of a millisecond).
const JUMP_NS: i64 = 5_000_000;
/// The longest jump that is bridged or trimmed; beyond that, the output resyncs
/// (DISCONT) instead.
const MAX_BRIDGE_NS: i64 = 5_000_000_000;

/// The URI the settings `host`, `port`, `stream` and `control-port` make.
fn settings_uri(s: &Settings) -> String {
    SnapUri {
        host: s.host.clone(),
        port: Some(s.port as u16),
        stream: s.stream.clone(),
        control_port: (s.control_port != 0).then_some(s.control_port as u16),
    }
    .to_string()
}

/// Sets `host`, `port`, `stream` and `control-port` from `uri`; on an error the
/// settings stay as they were.
fn apply_uri(s: &mut Settings, uri: &str) -> Result<(), String> {
    let parsed = SnapUri::parse(uri)?;
    s.host = parsed.host;
    s.port = parsed.port.map_or(DEFAULT_PORT, u32::from);
    s.stream = parsed.stream;
    s.control_port = parsed.control_port.map_or(0, u32::from);
    Ok(())
}

#[derive(Debug, Clone)]
struct Settings {
    host: String,
    port: u32,
    client_name: String,
    instance: u32,
    latency_ms: i32,
    adjust_sink: bool,
    apply_volume: bool,
    host_id: String,
    mdns_name: String,
    stream: String,
    control_port: u32,
    display_name: String,
    session_control: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            host: DEFAULT_HOST.to_owned(),
            port: DEFAULT_PORT,
            client_name: DEFAULT_CLIENT_NAME.to_owned(),
            instance: DEFAULT_INSTANCE,
            latency_ms: DEFAULT_LATENCY_MS,
            adjust_sink: DEFAULT_ADJUST_SINK,
            apply_volume: DEFAULT_APPLY_VOLUME,
            host_id: String::new(),
            mdns_name: String::new(),
            stream: String::new(),
            control_port: 0,
            display_name: String::new(),
            session_control: DEFAULT_SESSION_CONTROL,
        }
    }
}

#[derive(Debug)]
struct Active {
    client: ClientHandle,
    info: Option<gst_audio::AudioInfo>,
    discont: bool,
    /// The pipeline latency the last PTS was computed with.
    latency_usec: i64,
    /// Keeps the output contiguous and on the Snapcast timeline (drift correction).
    aligner: Aligner,
    /// Buffers pushed, for periodic diagnostics.
    buffers: u64,
    /// The gain applied at the end of the last buffer (start of the next ramp).
    gain: f32,
    /// Apply the server's volume to the samples (`apply-volume`).
    apply_volume: bool,
    /// Silence was output since the last frame (see "Gaps" in the module docs).
    filling: bool,
    /// A frame held back while the silence up to it goes out first.
    pending: Option<client::PlayoutFrame>,
    /// The `Anchor::generation` the segment was last checked against.
    anchor_seen: u64,
    /// Convention 9: the room's volume element was looked for (buffers so far),
    /// and found.
    room_volume_tries: u32,
    room_volume_found: bool,
    /// `adjust-sink`: an audio sink was found (adjusted or left alone), and the tries.
    sink_adjusted: bool,
    sink_tries: u32,
    /// The sink's slaving rate, read once a second (see `super::sinkclock`).
    sink_clock: super::sinkclock::SinkClockWatch,
}

/// Convention 9: the room's volume, kept in sync between the server (this client's
/// volume) and the first element downstream with a stream volume (the sink's own,
/// e.g. `pulsesink`, or playbin's `volume` element), which is also the player's
/// `volume` property. See "Volume" in the module docs.
struct RoomVolume {
    element: glib::WeakRef<gst::Element>,
    handlers: Vec<glib::SignalHandlerId>,
    /// The volume synced last, as percent (cubic) and mute.
    synced: (u32, bool),
    /// The element's notifications until then are (late) echoes of our own set.
    quiet_until: std::time::Instant,
    recheck_pending: bool,
}

/// The group's position as last reported, for the segment and the queries (see
/// "Sessions" in the module docs).
#[derive(Debug, Clone, PartialEq)]
struct Anchor {
    /// The position in ns at `at_usec` (`CLOCK_MONOTONIC`), if reported.
    position_ns: Option<i64>,
    at_usec: i64,
    playing: bool,
    /// `stopped`: the track ended (or a controller stopped it).
    stopped: bool,
    duration_ns: Option<u64>,
    /// The stream accepts `setPosition`, `play`, `pause`.
    can_seek: bool,
    can_play: bool,
    can_pause: bool,
    /// Counts the anchors, so that `create()` sees a new one.
    generation: u64,
}

/// After this room's seek: reports of the old position are stale. The sender's
/// next report or two may still carry it (seen in host test 31 step 11: 219 s,
/// 8 s, 219 s; a relay took the jumps for seeks), so they are ignored until one is
/// near the target, for at most [`SeekHold::MAX_USEC`].
#[derive(Debug, Clone, Copy)]
struct SeekHold {
    target_ns: i64,
    at_usec: i64,
}

impl SeekHold {
    const MAX_USEC: i64 = 3_000_000;
    const TOLERANCE_NS: i64 = 2_000_000_000;

    /// Whether a report of `position_ns` at `now_usec` still is from before the seek.
    fn is_stale(&self, position_ns: Option<i64>, now_usec: i64) -> bool {
        let Some(position) = position_ns else {
            return false;
        };
        let elapsed = now_usec - self.at_usec;
        elapsed < Self::MAX_USEC
            && (position < self.target_ns - Self::TOLERANCE_NS
                || position > self.target_ns + elapsed * 1000 + Self::TOLERANCE_NS)
    }
}

impl Anchor {
    /// The group's position at `now_usec` plus `ahead_ns`.
    fn position_at(&self, now_usec: i64, ahead_ns: i64) -> Option<i64> {
        let position = self.position_ns?;
        if !self.playing {
            return Some(position);
        }
        Some(position + (now_usec - self.at_usec) * 1000 + ahead_ns)
    }
}

/// The stream the player was last told about (convention 8), and the stream a move
/// without a URL was logged for.
struct Moves {
    followed: String,
    logged: Option<String>,
}

impl Moves {
    fn new(joined: String) -> Self {
        Self {
            followed: joined,
            logged: None,
        }
    }
}

/// How long the room's volume element's notifications count as echoes of our set.
const VOLUME_QUIET: std::time::Duration = std::time::Duration::from_millis(500);

/// A stream volume as percent (cubic, as desktop mixers show it) and mute.
fn stream_volume_of(element: &gst::Element) -> (u32, bool) {
    let volume = element
        .dynamic_cast_ref::<gst_audio::StreamVolume>()
        .expect("picked so");
    let cubic = volume.volume(gst_audio::StreamVolumeFormat::Cubic);
    let percent = (cubic * 100.0).round().clamp(0.0, 100.0) as u32;
    (percent, volume.is_muted())
}

/// Two volumes are the same within 1 % (rounding between the scales).
fn same_volume(a: (u32, bool), b: (u32, bool)) -> bool {
    a.0.abs_diff(b.0) <= 1 && a.1 == b.1
}

/// Seconds as reported by the session to ns (negative or not finite: none).
fn secs_to_ns(secs: Option<f64>) -> Option<u64> {
    secs.filter(|s| s.is_finite() && *s >= 0.0)
        .map(|s| (s * 1e9) as u64)
}

pub struct SnapSrc {
    settings: Mutex<Settings>,
    state: Mutex<Option<Active>>,
    /// Set by `unlock()` to interrupt a blocking `create()`.
    flushing: watch::Sender<bool>,
    /// Pipeline latency in ns, from the LATENCY event. Not in `state`: `create()`
    /// holds that lock while waiting for data, and events must not block on it.
    pipeline_latency_ns: AtomicU64,
    /// The server's volume (percent) and mute, for the read-only properties.
    /// Atomics for the same reason as `pipeline_latency_ns`.
    volume: AtomicU32,
    muted: AtomicBool,
    /// Commands to the session (with `stream` set). Not in `state`, for the same
    /// reason: the action signals must not wait for `create()`.
    session: Mutex<Option<SessionControl>>,
    /// The group's position and duration (with `stream` set). Not in `state`: queries
    /// must not wait for `create()`.
    anchor: Mutex<Option<Anchor>>,
    /// Convention 9 (see `RoomVolume`). Not in `state`: the notifications and the
    /// server's changes come from other threads.
    room_volume: Mutex<Option<RoomVolume>>,
    /// Convention 10: the group's track ended; `create()` ends the stream at the next
    /// gap.
    track_ended: AtomicBool,
    /// The target of this room's last seek (`SeekHold`), until the sender reports it.
    seek_hold: Mutex<Option<SeekHold>>,
}

/// The track metadata `snapsrc` sends downstream as tags: title, artists, album.
#[derive(Debug, Clone, PartialEq, Default)]
struct TrackTags {
    title: Option<String>,
    artist: Vec<String>,
    album: Option<String>,
}

impl TrackTags {
    fn from_properties(p: &SessionProperties) -> Self {
        let text = |v: &Option<String>| v.clone().filter(|t| !t.is_empty());
        Self {
            title: text(&p.title),
            artist: p.artist.iter().filter(|a| !a.is_empty()).cloned().collect(),
            album: text(&p.album),
        }
    }

    fn is_empty(&self) -> bool {
        self.title.is_none() && self.artist.is_empty() && self.album.is_none()
    }

    /// A stream-scoped tag list (it replaces the previous one downstream).
    fn to_tag_list(&self) -> gst::TagList {
        let mut tags = gst::TagList::new();
        {
            let tags = tags.get_mut().expect("just created");
            if let Some(title) = &self.title {
                tags.add::<gst::tags::Title>(&title.as_str(), gst::TagMergeMode::Replace);
            }
            for artist in &self.artist {
                tags.add::<gst::tags::Artist>(&artist.as_str(), gst::TagMergeMode::Append);
            }
            if let Some(album) = &self.album {
                tags.add::<gst::tags::Album>(&album.as_str(), gst::TagMergeMode::Replace);
            }
        }
        tags
    }
}

impl Default for SnapSrc {
    fn default() -> Self {
        Self {
            settings: Mutex::default(),
            state: Mutex::default(),
            flushing: watch::Sender::new(false),
            pipeline_latency_ns: AtomicU64::new(0),
            volume: AtomicU32::new(100),
            muted: AtomicBool::new(false),
            session: Mutex::default(),
            anchor: Mutex::default(),
            room_volume: Mutex::default(),
            track_ended: AtomicBool::new(false),
            seek_hold: Mutex::default(),
        }
    }
}

impl SnapSrc {
    /// Applies the server's volume (see "Volume"), ramping from the previous gain.
    fn apply_volume(
        &self,
        active: &mut Active,
        frame: &client::PlayoutFrame,
        samples: &mut [f32],
        channels: usize,
    ) {
        if !active.apply_volume {
            return; // the application applies it (see "Volume")
        }
        // With the room's volume downstream (convention 9): ramp to unity once.
        let to = if active.room_volume_found {
            1.0
        } else {
            frame.gain()
        };
        let from = active.gain;
        active.gain = to;
        if from == 1.0 && to == 1.0 {
            return;
        }
        let n = (samples.len() / channels.max(1)).max(1) as f32;
        for (i, f) in samples.chunks_mut(channels.max(1)).enumerate() {
            let g = from + (to - from) * (i as f32 + 1.0) / n;
            for s in f {
                *s *= g;
            }
        }
    }

    /// Keeps the read-only `volume`/`mute` properties up to date, independent of the
    /// audio: a C++ snapserver sends no audio to a muted client. The task ends with
    /// the client (its sender is dropped) or the element.
    fn watch_volume(&self, mut volume: watch::Receiver<(u16, bool)>) {
        let element = self.obj().downgrade();
        runtime().spawn(async move {
            loop {
                let (percent, muted) = *volume.borrow_and_update();
                let Some(obj) = element.upgrade() else { break };
                let imp = obj.imp();
                if imp.volume.swap(u32::from(percent), Ordering::Relaxed) != u32::from(percent) {
                    gst::info!(CAT, obj = obj, "Server volume {percent} %");
                    obj.notify("volume");
                }
                if imp.muted.swap(muted, Ordering::Relaxed) != muted {
                    gst::info!(CAT, obj = obj, "Server mute {muted}");
                    obj.notify("mute");
                }
                imp.server_volume_changed(u32::from(percent), muted);
                drop(obj);
                if volume.changed().await.is_err() {
                    break;
                }
            }
        });
    }

    /// Posts the session's stream properties on the bus as they change (see
    /// "Sessions" in the module docs). The task ends with the client or the element.
    fn watch_session(
        &self,
        mut properties: watch::Receiver<Option<SessionProperties>>,
        joined: String,
    ) {
        let element = self.obj().downgrade();
        runtime().spawn(async move {
            // The metadata last sent as tags (see "Tags" in the module docs).
            let mut tagged: Option<TrackTags> = None;
            let mut moves = Moves::new(joined);
            loop {
                let current = properties.borrow_and_update().clone();
                let Some(obj) = element.upgrade() else { break };
                if let Some(p) = current {
                    gst::debug!(CAT, obj = obj, "Session properties {}", p.json);
                    obj.imp().update_anchor(&p);
                    obj.imp().follow_move(&mut moves, &p);
                    let track = TrackTags::from_properties(&p);
                    // Way a: no tag until there is metadata; afterwards every change,
                    // also to none (an empty list replaces the previous track's tags).
                    let changed = match &tagged {
                        None => !track.is_empty(),
                        Some(last) => *last != track,
                    };
                    if changed {
                        gst::info!(CAT, obj = obj, "Tags for the session: {track:?}");
                        // GstBaseSrc queues a serialized event sent to the element and
                        // pushes it on the streaming thread before the next buffer
                        // (after caps and segment). So no lock with create(), and
                        // the timing is untouched.
                        obj.send_event(gst::event::Tag::new(track.to_tag_list()));
                        tagged = Some(track);
                    }
                    let s = gst::Structure::builder(SESSION_MESSAGE)
                        // The stream followed now: a controller may have moved the
                        // client's group (the engine's session module docs).
                        .field("stream", &p.stream)
                        .field("url", p.url.as_deref().unwrap_or(""))
                        .field("playback-status", p.playback.as_deref().unwrap_or(""))
                        .field("position", p.position_secs.unwrap_or(-1.0))
                        .field("duration", p.duration_secs.unwrap_or(-1.0))
                        .field("title", p.title.as_deref().unwrap_or(""))
                        .field("artist", p.artist.join(", "))
                        .field("album", p.album.as_deref().unwrap_or(""))
                        .field("can-play", p.can_play)
                        .field("can-pause", p.can_pause)
                        .field("can-seek", p.can_seek)
                        .field("properties", &p.json)
                        .build();
                    let _ = obj.post_message(gst::message::Element::builder(s).src(&obj).build());
                }
                drop(obj);
                if properties.changed().await.is_err() {
                    break;
                }
            }
        });
    }

    /// A new anchor when the position or the playback status changed. Other changes
    /// (a title, a volume) keep the anchor: re-anchoring the same whole second later
    /// would put the position behind.
    fn update_anchor(&self, p: &SessionProperties) {
        let position_ns = secs_to_ns(p.position_secs).map(|n| n as i64);
        let playing = p.playback.as_deref() == Some("playing");
        let stopped = p.playback.as_deref() == Some("stopped");
        let duration_ns = secs_to_ns(p.duration_secs);
        {
            let mut hold = self.seek_hold.lock().unwrap();
            if let Some(h) = *hold {
                if h.is_stale(position_ns, now_usec()) {
                    gst::debug!(
                        CAT,
                        imp = self,
                        "Ignoring a report from before the seek: {position_ns:?} ns"
                    );
                    return;
                }
                *hold = None;
            }
        }
        let mut anchor = self.anchor.lock().unwrap();
        match anchor.as_mut() {
            Some(a)
                if a.position_ns == position_ns && a.playing == playing && a.stopped == stopped =>
            {
                a.duration_ns = duration_ns;
                a.can_seek = p.can_seek;
                a.can_play = p.can_play;
                a.can_pause = p.can_pause;
            }
            _ => {
                let generation = anchor.as_ref().map_or(1, |a| a.generation + 1);
                // The playback status changed (or is known for the first time).
                let status_change = match anchor.as_ref() {
                    None => Some(None),
                    Some(a) if a.playing != playing => Some(Some(a.playing)),
                    Some(_) => None,
                };
                // Convention 10: playing -> stopped is the end of the group's track.
                let ended = stopped && anchor.as_ref().is_some_and(|a| a.playing);
                *anchor = Some(Anchor {
                    position_ns,
                    at_usec: now_usec(),
                    playing,
                    stopped,
                    duration_ns,
                    can_seek: p.can_seek,
                    can_play: p.can_play,
                    can_pause: p.can_pause,
                    generation,
                });
                drop(anchor);
                if ended {
                    self.group_track_ended();
                } else if playing {
                    // Played again (e.g. `play` after the end): no end any more.
                    self.track_ended.store(false, Ordering::Relaxed);
                }
                if let Some(was) = status_change
                    && !ended
                {
                    self.group_state_changed(was, playing);
                }
            }
        }
    }

    /// Convention 10: the group's track ended (the session went from playing to
    /// `stopped`). Not a pause: the room plays out the audio it has, then `create()`
    /// ends the stream at the first gap (EOS), so that the player moves on like at
    /// the end of a file: its next URI, or its control point's next item.
    fn group_track_ended(&self) {
        if self.group_control().is_none() {
            return;
        }
        gst::info!(
            CAT,
            imp = self,
            "The group's track ended: end of stream once its audio has played"
        );
        self.track_ended.store(true, Ordering::Relaxed);
    }

    /// Conventions 1 and 4 (section 4 of `docs/snapsrc-session-control.md`):
    /// PLAYING -> PAUSED (`playing` false) or PAUSED -> PLAYING (true) of this
    /// element. Only the user's: the top-level target state tells them from Stop,
    /// a new track or NULL, which pass PAUSED on their way to READY (measured
    /// 2026-12-13 with playbin). An application that pauses and plays again at once
    /// (its own buffering handling) pauses the group briefly; uridecodebin buffers
    /// no `snapcast-tcp://` stream, so gmrender doesn't.
    fn player_state_changed(&self, playing: bool) {
        let Some(anchor) = self.group_control() else {
            return;
        };
        let (top, target) = self.top_level_target();
        let wanted = if playing {
            gst::State::Playing
        } else {
            gst::State::Paused
        };
        if target != wanted {
            gst::debug!(
                CAT,
                imp = self,
                "{} heads for {target:?}: not the user's, the group stays",
                top.name()
            );
            return;
        }
        if anchor.playing == playing {
            return; // the group is there already (e.g. this answers request-state)
        }
        let (command, accepted) = if playing {
            ("play", anchor.can_play)
        } else {
            ("pause", anchor.can_pause)
        };
        if !accepted {
            gst::info!(
                CAT,
                imp = self,
                "The group's stream doesn't accept {command}: only this room changes"
            );
            return;
        }
        gst::info!(
            CAT,
            imp = self,
            "The user's {command}: the group's {command}"
        );
        self.stream_control(command, "");
    }

    /// The group's playback status changed (`was`: before; `None`: the first one
    /// known). Convention 4: when it differs from what the player asked for, the
    /// player is asked to follow (`request-state`). The first status, paused while
    /// the player plays, is the user's Play of this room instead: it joins and
    /// resumes the group (section 3.1, "Play joins"). Runs on the session watcher.
    fn group_state_changed(&self, was: Option<bool>, playing: bool) {
        let Some(anchor) = self.group_control() else {
            return;
        };
        let (top, target) = self.top_level_target();
        let player_playing = match target {
            gst::State::Playing => true,
            gst::State::Paused => false,
            _ => return, // starting or stopping: nothing to follow
        };
        if player_playing == playing {
            return;
        }
        if was.is_none() && player_playing && anchor.can_play {
            gst::info!(
                CAT,
                imp = self,
                "Joined a paused group with the user's Play: the group's play"
            );
            self.stream_control("play", "");
            return;
        }
        let state = if playing {
            gst::State::Playing
        } else {
            gst::State::Paused
        };
        gst::info!(
            CAT,
            imp = self,
            "The group {} elsewhere: asking {} for {state:?}",
            if playing { "plays" } else { "paused" },
            top.name()
        );
        let obj = self.obj();
        let _ = obj.post_message(
            gst::message::RequestState::builder(state)
                .src(&*obj)
                .build(),
        );
    }

    /// Convention 8: a group controller moved this room to another stream. The
    /// engine follows it already (the audio, the tags); the player is told the new
    /// item's URL with `GST_MESSAGE_REDIRECT`, so that it reports it and plays it
    /// as a new item (it finds the stream again through its negotiation). Without
    /// the URL in the stream's metadata: one INFO line per move (decided
    /// 2026-12-12), and the redirect follows if the URL comes later.
    fn follow_move(&self, moves: &mut Moves, p: &SessionProperties) {
        if p.stream == moves.followed {
            moves.logged = None;
            return;
        }
        if !self.settings.lock().unwrap().session_control {
            return;
        }
        match p.url.as_deref().filter(|u| !u.is_empty()) {
            Some(url) => {
                gst::info!(
                    CAT,
                    imp = self,
                    "Moved to stream {} by a group controller: redirecting to {url}",
                    p.stream
                );
                let obj = self.obj();
                let _ = obj.post_message(gst::message::Redirect::builder(url).src(&*obj).build());
                moves.followed = p.stream.clone();
                moves.logged = None;
            }
            None if moves.logged.as_deref() != Some(p.stream.as_str()) => {
                gst::info!(
                    CAT,
                    imp = self,
                    "Moved to stream {} by a group controller; its metadata has no url, \
                     so the player keeps showing the old item",
                    p.stream
                );
                moves.logged = Some(p.stream.clone());
            }
            None => {}
        }
    }

    /// Convention 5: whether Pause, Play and Seek on this pipeline reach the whole
    /// group, posted at READY -> PAUSED (true or false).
    fn post_transport_controls(&self, shared: bool) {
        let mut s = gst::Structure::builder(TRANSPORT_CONTROLS).field("shared", shared);
        if shared {
            s = s.field("playback-medium", PLAYBACK_MEDIUM);
        }
        gst::info!(CAT, imp = self, "Transport controls shared: {shared}");
        let obj = self.obj();
        let _ = obj.post_message(gst::message::Element::builder(s.build()).src(&*obj).build());
    }

    /// Puts the group's position into the segment before `buffer` goes out (see
    /// "Sessions" in the module docs). Called on the streaming thread, from
    /// `create()`: `new_segment()` needs the stream lock.
    fn follow_group_position(&self, active: &mut Active, buffer: &gst::BufferRef) {
        let Some(anchor) = self.anchor.lock().unwrap().clone() else {
            return;
        };
        let Some(pts) = buffer.pts() else { return };
        let obj = self.obj();
        let segment = obj.segment();
        let Some(segment) = segment.downcast_ref::<gst::ClockTime>() else {
            return;
        };
        // snapsrc's segments have rate 1, so signed arithmetic gives the running and
        // stream time also before the segment's start: a latency change at startup
        // resyncs the PTS backwards, before a segment set just before (seen
        // 2026-12-13, alsasink: 1.32 s -> 1.11 s), and the sink would drop those
        // buffers as outside the segment.
        let ns = |t: Option<gst::ClockTime>| t.map_or(0, |t| t.nseconds() as i64);
        let since_start = pts.nseconds() as i64 - ns(segment.start());
        let running_ns = ns(segment.base()) + since_start;
        let stream_ns = ns(segment.time()) + since_start;
        if anchor.generation == active.anchor_seen && since_start >= 0 {
            return;
        }
        active.anchor_seen = anchor.generation;
        let (Some(clock), Some(base_time)) = (obj.clock(), obj.base_time()) else {
            return;
        };
        if running_ns < 0 {
            return; // before the pipeline started
        }
        // The buffer is heard at base time + running time + latency.
        let latency_ns = self.pipeline_latency_ns.load(Ordering::Relaxed) as i64;
        let heard_in_ns =
            base_time.nseconds() as i64 + running_ns + latency_ns - clock.time().nseconds() as i64;
        let Some(group_ns) = anchor.position_at(now_usec(), heard_in_ns) else {
            return;
        };
        let group_ns = group_ns.max(0);
        if since_start >= 0 && (stream_ns - group_ns).abs() <= POSITION_TOLERANCE_NS {
            return;
        }
        let mut new = segment.clone();
        new.set_start(pts);
        new.set_base(gst::ClockTime::from_nseconds(running_ns as u64));
        new.set_time(gst::ClockTime::from_nseconds(group_ns as u64));
        new.set_position(pts);
        gst::debug!(
            CAT,
            imp = self,
            "Stream time {stream_ns} ns -> {} (the group's position), running time kept",
            gst::ClockTime::from_nseconds(group_ns as u64)
        );
        if let Err(e) = obj.new_segment(new.upcast_ref()) {
            gst::warning!(CAT, imp = self, "New segment for the position: {e}");
        }
    }

    /// The group's anchor, if this element follows the multiroom conventions now:
    /// a session, `session-control` on, and the stream's properties known.
    fn group_control(&self) -> Option<Anchor> {
        if !self.settings.lock().unwrap().session_control {
            return None;
        }
        self.session.lock().unwrap().as_ref()?;
        self.anchor.lock().unwrap().clone()
    }

    /// Convention 2: a seek of the player becomes the group's `setPosition`.
    /// Only absolute seeks in time at normal rate; others are refused.
    fn seek_group(&self, seek: &gst::event::Seek) -> bool {
        let (rate, _flags, start_type, start, _stop_type, _stop) = seek.get();
        let position = match start {
            gst::GenericFormattedValue::Time(Some(t))
                if rate == 1.0 && start_type == gst::SeekType::Set =>
            {
                t
            }
            _ => {
                gst::info!(
                    CAT,
                    imp = self,
                    "Refusing seek (rate {rate}, {start_type:?} {start:?}): the group \
                     seeks only to a time at normal rate"
                );
                return false;
            }
        };
        let secs = position.nseconds() as f64 / 1e9;
        // Rust formats f64 without locale (gmrender under a German locale once wrote
        // a decimal comma, and every seek went to the start) and without exponent.
        let params = format!("{{\"position\":{secs}}}");
        gst::info!(
            CAT,
            imp = self,
            "Seek to {position}: the group's setPosition"
        );
        if !self.stream_control("setPosition", &params) {
            return false;
        }
        // The room's position goes to the target at once: until the sender's next
        // report (once a second) it showed the old one, and a control point's slider
        // jumped back for a moment (host test 31, 2026-12-13: 249 s, 16 s, 249 s; the
        // relay took the jumps for seeks). The next report corrects this anchor.
        // Reports from before the seek may still come: held off (`SeekHold`).
        let at_usec = now_usec();
        let target_ns = position.nseconds() as i64;
        *self.seek_hold.lock().unwrap() = Some(SeekHold { target_ns, at_usec });
        if let Some(a) = self.anchor.lock().unwrap().as_mut() {
            a.position_ns = Some(target_ns);
            a.at_usec = at_usec;
            a.generation += 1;
        }
        true
    }

    /// Convention 9: looks for the room's volume element downstream, from the
    /// streaming thread after each of the first buffers (in playbin, the source is
    /// linked only once data flows, so `start()` is too early). Found: its volume is
    /// what the room last played at (a sound server restores a stream's volume, a
    /// sink keeps it from track to track), so it goes to the server, whose volume
    /// for a client it doesn't know yet is 100 %. Only in a session with
    /// `session-control` and `apply-volume`.
    fn find_room_volume(&self, active: &mut Active) {
        const MAX_TRIES: u32 = 50;
        if active.room_volume_found || active.room_volume_tries >= MAX_TRIES {
            return;
        }
        active.room_volume_tries += 1;
        if !active.apply_volume || self.group_control_settings().is_none() {
            active.room_volume_tries = MAX_TRIES;
            return;
        }
        let Some(element) = self.downstream(|e| e.is::<gst_audio::StreamVolume>()) else {
            if active.room_volume_tries == MAX_TRIES {
                gst::info!(
                    CAT,
                    imp = self,
                    "No stream volume downstream: snapsrc applies the room's volume"
                );
            }
            return;
        };
        active.room_volume_found = true;
        let (percent, muted) = stream_volume_of(&element);
        gst::info!(
            CAT,
            imp = self,
            "The room's volume is {}'s: {percent} %{}, to the server",
            element.name(),
            if muted { " (muted)" } else { "" }
        );
        let mut handlers = Vec::new();
        for property in ["notify::volume", "notify::mute"] {
            let weak = self.obj().downgrade();
            handlers.push(element.connect(property, false, move |_| {
                if let Some(obj) = weak.upgrade() {
                    runtime().spawn(async move { obj.imp().element_volume_changed().await });
                }
                None
            }));
        }
        *self.room_volume.lock().unwrap() = Some(RoomVolume {
            element: element.downgrade(),
            handlers,
            synced: (percent, muted),
            quiet_until: std::time::Instant::now(),
            recheck_pending: false,
        });
        self.set_server_volume(percent, muted);
    }

    /// `session-control` on and a session: the conditions of the conventions,
    /// without needing the stream's properties yet.
    fn group_control_settings(&self) -> Option<()> {
        if !self.settings.lock().unwrap().session_control {
            return None;
        }
        self.session.lock().unwrap().as_ref().map(|_| ())
    }

    /// The server's volume for this client changed (a controller, or a player's
    /// SetVolume that went there): to the room's volume element, unless it is the
    /// value synced last (1 % slack for rounding).
    fn server_volume_changed(&self, percent: u32, muted: bool) {
        let mut guard = self.room_volume.lock().unwrap();
        let Some(room) = guard.as_mut() else { return };
        if same_volume(room.synced, (percent, muted)) {
            return;
        }
        let Some(element) = room.element.upgrade() else {
            return;
        };
        room.synced = (percent, muted);
        // The element confirms late (pulsesink: after quick steps it reported a step
        // already replaced, gmrender fork, host test 18).
        room.quiet_until = std::time::Instant::now() + VOLUME_QUIET;
        drop(guard);
        gst::info!(
            CAT,
            imp = self,
            "Room volume {percent} %{}: the server's, to {}",
            if muted { " (muted)" } else { "" },
            element.name()
        );
        let volume = element
            .dynamic_cast_ref::<gst_audio::StreamVolume>()
            .expect("picked so");
        volume.set_volume(
            gst_audio::StreamVolumeFormat::Cubic,
            f64::from(percent) / 100.0,
        );
        volume.set_mute(muted);
    }

    /// The room's volume element changed (the player's volume, a sound server's
    /// mixer): to the server. Within the quiet window after our own set, read once
    /// when it ends.
    async fn element_volume_changed(&self) {
        let wait = {
            let mut guard = self.room_volume.lock().unwrap();
            let Some(room) = guard.as_mut() else { return };
            let now = std::time::Instant::now();
            if now < room.quiet_until {
                if room.recheck_pending {
                    return;
                }
                room.recheck_pending = true;
                Some(room.quiet_until - now)
            } else {
                None
            }
        };
        if let Some(wait) = wait {
            tokio::time::sleep(wait).await;
            if let Some(room) = self.room_volume.lock().unwrap().as_mut() {
                room.recheck_pending = false;
            }
        }
        // Read, compare and record in one go: `notify::volume` and `notify::mute` come
        // together, and both sent each change (host test 31, 2026-12-13). Reading
        // under the lock is safe: the notify handlers only spawn.
        let (element, now) = {
            let mut guard = self.room_volume.lock().unwrap();
            let Some(room) = guard.as_mut() else { return };
            let Some(element) = room.element.upgrade() else {
                return;
            };
            let now = stream_volume_of(&element);
            if same_volume(room.synced, now) {
                return; // our own, back, or already sent
            }
            room.synced = now;
            (element, now)
        };
        gst::info!(
            CAT,
            imp = self,
            "Room volume {} %{}: {}'s, to the server",
            now.0,
            if now.1 { " (muted)" } else { "" },
            element.name()
        );
        self.set_server_volume(now.0, now.1);
    }

    /// The `stream-control` action signal.
    fn stream_control(&self, command: &str, params: &str) -> bool {
        let Some(session) = self.session.lock().unwrap().clone() else {
            gst::warning!(
                CAT,
                imp = self,
                "stream-control {command}: no session (set 'stream')"
            );
            return false;
        };
        gst::info!(CAT, imp = self, "Session command {command} {params}");
        session
            .stream_control(command, params)
            .inspect_err(|e| gst::warning!(CAT, imp = self, "stream-control {command}: {e}"))
            .is_ok()
    }

    /// The `set-server-volume` action signal.
    fn set_server_volume(&self, percent: u32, muted: bool) -> bool {
        let Some(session) = self.session.lock().unwrap().clone() else {
            gst::warning!(
                CAT,
                imp = self,
                "set-server-volume: no session (set 'stream')"
            );
            return false;
        };
        let percent = percent.min(100) as u16;
        gst::info!(
            CAT,
            imp = self,
            "Setting server volume {percent} %, mute {muted}"
        );
        session
            .set_server_volume(percent, muted)
            .inspect_err(|e| gst::warning!(CAT, imp = self, "set-server-volume: {e}"))
            .is_ok()
    }

    /// The first audio sink downstream, following pads into and out of bins
    /// (e.g. the child of `autoaudiosink`).
    fn downstream_audio_sink(&self) -> Option<gst_audio::AudioBaseSink> {
        self.downstream(|e| e.is::<gst_audio::AudioBaseSink>())?
            .downcast()
            .ok()
    }

    /// The first element downstream that `pick` picks, following pads into and out
    /// of bins.
    fn downstream(&self, pick: impl Fn(&gst::Element) -> bool) -> Option<gst::Element> {
        let mut pad = self.obj().static_pad("src")?.peer()?;
        for _ in 0..64 {
            if let Some(ghost) = pad.downcast_ref::<gst::GhostPad>() {
                // Into a bin: continue at the child's pad.
                pad = ghost.target()?;
                continue;
            }
            let Some(element) = pad.parent_element() else {
                // The inner side of a bin's ghost pad: out of the bin.
                let ghost = pad.downcast_ref::<gst::ProxyPad>()?.internal()?;
                pad = ghost.peer()?;
                continue;
            };
            if pick(&element) {
                return Some(element);
            }
            pad = element.src_pads().into_iter().next()?.peer()?;
        }
        None
    }

    /// Sets `slave-method=resample` on the downstream audio sink (see "Clock").
    /// Returns whether there was an audio sink downstream (adjusted or left alone).
    fn adjust_sink(&self) -> bool {
        let Some(sink) = self.downstream_audio_sink() else {
            gst::debug!(
                CAT,
                imp = self,
                "No audio sink downstream (yet), nothing to adjust"
            );
            return false;
        };
        let current = sink.property_value("slave-method");
        let nick = current
            .get::<&glib::EnumValue>()
            .ok()
            .map(|v| v.nick().to_owned())
            .unwrap_or_default();
        if nick == "skew" {
            sink.set_property_from_str("slave-method", "resample");
            gst::info!(
                CAT,
                imp = self,
                "Set slave-method=resample on {} (was skew), so that it follows the \
                 Snapcast timeline (adjust-sink=false keeps it)",
                sink.name()
            );
        } else {
            gst::info!(
                CAT,
                imp = self,
                "Leaving {} at slave-method={nick}",
                sink.name()
            );
        }
        true
    }

    /// Reads the rate the audio sink's slaving applies (its clock's calibration),
    /// once a second, and warns when it is beyond any card's drift: the clock the
    /// sink gets is jumpy, and the pitch bends (see `super::sinkclock`). Runs on the
    /// streaming thread; the clock calls don't block.
    fn watch_sink_clock(&self, active: &mut Active) {
        use super::sinkclock::{LIMIT_PPM, rate_ppm};
        let now = std::time::Instant::now();
        if !active.sink_adjusted || !active.sink_clock.due(now) {
            return;
        }
        let Some(sink) = self.downstream_audio_sink() else {
            return;
        };
        let Some(clock) = sink.provide_clock() else {
            return;
        };
        let (_, _, num, denom) = clock.calibration();
        let Some(ppm) = rate_ppm(num, denom) else {
            return;
        };
        gst::debug!(
            CAT,
            imp = self,
            "{}'s clock rate {ppm:+.0} ppm",
            sink.name()
        );
        let Some(swing) = active.sink_clock.observe(now, ppm) else {
            return;
        };
        let text = format!(
            "The audio sink {} corrects its clock by {:+.2} … {:+.2} % (a sound card \
             drifts less than {:.1} %): the clock it gets is jumpy, so the pitch bends \
             and rooms drift apart. On PipeWire check the graph's driver and quantum \
             (pw-top), e.g. a combined sink that links this sink to another card",
            sink.name(),
            swing.min_ppm / 1e4,
            swing.max_ppm / 1e4,
            LIMIT_PPM / 1e4,
        );
        gst::warning!(CAT, imp = self, "{text}");
        if active.sink_clock.warnings == 1 {
            gst::element_imp_warning!(self, gst::CoreError::Clock, ["{}", text]);
        }
    }

    /// `adjust-sink` from the streaming thread, after each of the first buffers, until
    /// a sink is found: inside playbin the source is linked only once data flows, so
    /// `start()` found none, and every gmrender room ran its sink at `skew`, up to
    /// `drift-tolerance` (40 ms) off (host test 31, 2026-12-13).
    fn adjust_sink_late(&self, active: &mut Active) {
        const MAX_TRIES: u32 = 50;
        if active.sink_adjusted || active.sink_tries >= MAX_TRIES {
            return;
        }
        active.sink_tries += 1;
        active.sink_adjusted = self.adjust_sink();
        if !active.sink_adjusted && active.sink_tries == MAX_TRIES {
            gst::info!(
                CAT,
                imp = self,
                "No audio sink downstream: adjust-sink has nothing to do"
            );
        }
    }
}

#[glib::object_subclass]
impl ObjectSubclass for SnapSrc {
    const NAME: &'static str = "GstSnapSrc";
    type Type = super::SnapSrc;
    type ParentType = gst_base::PushSrc;
    type Interfaces = (gst::URIHandler,);
}

impl ObjectImpl for SnapSrc {
    fn signals() -> &'static [glib::subclass::Signal] {
        static SIGNALS: LazyLock<Vec<glib::subclass::Signal>> = LazyLock::new(|| {
            vec![
                // stream-control(command, params-json) -> accepted
                glib::subclass::Signal::builder("stream-control")
                    .param_types([String::static_type(), String::static_type()])
                    .return_type::<bool>()
                    .action()
                    .class_handler(|args| {
                        let obj = args[0].get::<super::SnapSrc>().expect("signal arg");
                        let command = args[1].get::<String>().expect("signal arg");
                        let params = args[2].get::<Option<String>>().expect("signal arg");
                        Some(
                            obj.imp()
                                .stream_control(&command, params.as_deref().unwrap_or(""))
                                .to_value(),
                        )
                    })
                    .build(),
                // set-server-volume(percent, mute) -> accepted
                glib::subclass::Signal::builder("set-server-volume")
                    .param_types([u32::static_type(), bool::static_type()])
                    .return_type::<bool>()
                    .action()
                    .class_handler(|args| {
                        let obj = args[0].get::<super::SnapSrc>().expect("signal arg");
                        let percent = args[1].get::<u32>().expect("signal arg");
                        let muted = args[2].get::<bool>().expect("signal arg");
                        Some(obj.imp().set_server_volume(percent, muted).to_value())
                    })
                    .build(),
            ]
        });
        SIGNALS.as_ref()
    }

    fn properties() -> &'static [glib::ParamSpec] {
        static PROPERTIES: LazyLock<Vec<glib::ParamSpec>> = LazyLock::new(|| {
            vec![
                glib::ParamSpecString::builder("uri")
                    .nick("URI")
                    .blurb(
                        "snapcast-tcp://<host>[:<port>]/<stream>[?control=<port>]: the \
                         server, the stream to join and the control port in one (sets \
                         host, port, stream and control-port). An empty host \
                         (snapcast-tcp:///<stream>) finds a server via mDNS",
                    )
                    .default_value(Some("snapcast-tcp://127.0.0.1:1704/"))
                    .mutable_ready()
                    .build(),
                glib::ParamSpecString::builder("host")
                    .nick("Host")
                    .blurb(
                        "Deprecated, use uri. Snapcast server host name or address; empty: \
                         find a server via mDNS (then its announced port is used, not the \
                         port property)",
                    )
                    .deprecated()
                    .default_value(Some(DEFAULT_HOST))
                    .mutable_ready()
                    .build(),
                glib::ParamSpecUInt::builder("port")
                    .nick("Port")
                    .blurb("Deprecated, use uri. Snapcast server stream port")
                    .deprecated()
                    .minimum(1)
                    .maximum(u16::MAX.into())
                    .default_value(DEFAULT_PORT)
                    .mutable_ready()
                    .build(),
                glib::ParamSpecString::builder("client-name")
                    .nick("Client name")
                    .blurb(
                        "Client software name reported to the server (Snapweb shows it with \
                         the version as 'Client'). The display name is set in the controller",
                    )
                    .default_value(Some(DEFAULT_CLIENT_NAME))
                    .mutable_ready()
                    .build(),
                glib::ParamSpecUInt::builder("instance")
                    .nick("Instance")
                    .blurb(
                        "Instance number, to tell several clients on one host apart (the \
                         server sees <host-id>#<instance>); 0 = the lowest number no \
                         other snapsrc on this host uses",
                    )
                    .minimum(0)
                    .default_value(DEFAULT_INSTANCE)
                    .mutable_ready()
                    .build(),
                glib::ParamSpecInt::builder("latency-ms")
                    .nick("Latency")
                    .blurb("Additional local output latency in ms, played out that much earlier")
                    .minimum(0)
                    .maximum(10_000)
                    .default_value(DEFAULT_LATENCY_MS)
                    .mutable_ready()
                    .build(),
                glib::ParamSpecString::builder("mdns-name")
                    .nick("mDNS name")
                    .blurb(
                        "With an empty host: only use the server announced under this \
                         mDNS name (empty: the first one found)",
                    )
                    .default_value(Some(""))
                    .mutable_ready()
                    .build(),
                glib::ParamSpecString::builder("display-name")
                    .nick("Display name")
                    .blurb(
                        "With 'stream': the name controllers (Snapweb) show for this \
                         client, set when joining if it has no name on the server yet \
                         (a rename there stays). Empty: they show the host name",
                    )
                    .default_value(Some(""))
                    .mutable_ready()
                    .build(),
                glib::ParamSpecString::builder("host-id")
                    .nick("Host id")
                    .blurb(
                        "Unique id of this client towards the server (empty: the MAC \
                         address), like snapclient's --hostID",
                    )
                    .default_value(Some(""))
                    .mutable_ready()
                    .build(),
                glib::ParamSpecString::builder("stream")
                    .nick("Stream")
                    .deprecated()
                    .blurb(
                        "Deprecated, use uri. Stream to play: joins it via the server's control API (this \
                         client only: a client grouped with others takes a group of its \
                         own first). Empty: the stream the server assigns",
                    )
                    .default_value(Some(""))
                    .mutable_ready()
                    .build(),
                glib::ParamSpecUInt::builder("control-port")
                    .nick("Control port")
                    .deprecated()
                    .blurb(
                        "Deprecated, use uri. The server's JSON-RPC control port (TCP), used to join 'stream'; \
                         0 = port + 1",
                    )
                    .maximum(u16::MAX.into())
                    .default_value(0)
                    .mutable_ready()
                    .build(),
                glib::ParamSpecBoolean::builder("session-control")
                    .nick("Session control")
                    .blurb(
                        "In a session: the player's Pause, Play and seeks act on the \
                         whole group, and a pause or resume elsewhere is passed on as \
                         request-state, and the volume downstream is the room's \
                         (the multiroom conventions, docs/snapsrc-session-control.md). \
                         False: only this room pauses, and seeks are refused, like a \
                         plain live source",
                    )
                    .default_value(DEFAULT_SESSION_CONTROL)
                    .mutable_ready()
                    .build(),
                glib::ParamSpecUInt::builder("volume")
                    .nick("Volume")
                    .blurb("The server's volume for this client in percent (applied)")
                    .maximum(100)
                    .default_value(100)
                    .read_only()
                    .build(),
                glib::ParamSpecBoolean::builder("mute")
                    .nick("Mute")
                    .blurb("Muted by the server (applied)")
                    .default_value(false)
                    .read_only()
                    .build(),
                glib::ParamSpecBoolean::builder("adjust-sink")
                    .nick("Adjust sink")
                    .blurb(
                        "Set slave-method=resample on the downstream audio sink (if it is \
                         at skew), so that it follows the Snapcast timeline exactly",
                    )
                    .default_value(DEFAULT_ADJUST_SINK)
                    .mutable_ready()
                    .build(),
                glib::ParamSpecBoolean::builder("apply-volume")
                    .nick("Apply volume")
                    .blurb(
                        "Apply the server's volume and mute to the samples. False: \
                         leave them alone; the application applies the volume and \
                         mute properties itself (e.g. as the sink's stream volume)",
                    )
                    .default_value(DEFAULT_APPLY_VOLUME)
                    .mutable_ready()
                    .build(),
            ]
        });
        PROPERTIES.as_ref()
    }

    fn set_property(&self, _id: usize, value: &glib::Value, pspec: &glib::ParamSpec) {
        let mut settings = self.settings.lock().unwrap();
        let string_or = |default: &str| {
            value
                .get::<Option<String>>()
                .expect("type checked upstream")
                .unwrap_or_else(|| default.to_owned())
        };
        match pspec.name() {
            "uri" => {
                let uri = string_or("");
                if let Err(e) = apply_uri(&mut settings, &uri) {
                    // A property setter can't fail; the settings stay as they were.
                    gst::error!(CAT, imp = self, "Ignoring the uri: {e}");
                }
            }
            "host" => settings.host = string_or(DEFAULT_HOST),
            "port" => settings.port = value.get().expect("type checked upstream"),
            "client-name" => settings.client_name = string_or(DEFAULT_CLIENT_NAME),
            "instance" => settings.instance = value.get().expect("type checked upstream"),
            "latency-ms" => settings.latency_ms = value.get().expect("type checked upstream"),
            "adjust-sink" => settings.adjust_sink = value.get().expect("type checked upstream"),
            "apply-volume" => settings.apply_volume = value.get().expect("type checked upstream"),
            "host-id" => settings.host_id = string_or(""),
            "display-name" => settings.display_name = string_or(""),
            "mdns-name" => settings.mdns_name = string_or(""),
            "stream" => settings.stream = string_or(""),
            "control-port" => settings.control_port = value.get().expect("type checked upstream"),
            "session-control" => {
                settings.session_control = value.get().expect("type checked upstream")
            }
            _ => unimplemented!(),
        }
    }

    fn property(&self, _id: usize, pspec: &glib::ParamSpec) -> glib::Value {
        let settings = self.settings.lock().unwrap();
        match pspec.name() {
            "uri" => settings_uri(&settings).to_value(),
            "host" => settings.host.to_value(),
            "port" => settings.port.to_value(),
            "client-name" => settings.client_name.to_value(),
            "instance" => settings.instance.to_value(),
            "latency-ms" => settings.latency_ms.to_value(),
            "adjust-sink" => settings.adjust_sink.to_value(),
            "apply-volume" => settings.apply_volume.to_value(),
            "host-id" => settings.host_id.to_value(),
            "display-name" => settings.display_name.to_value(),
            "mdns-name" => settings.mdns_name.to_value(),
            "stream" => settings.stream.to_value(),
            "control-port" => settings.control_port.to_value(),
            "session-control" => settings.session_control.to_value(),
            "volume" => self.volume.load(Ordering::Relaxed).to_value(),
            "mute" => self.muted.load(Ordering::Relaxed).to_value(),
            _ => unimplemented!(),
        }
    }

    fn constructed(&self) {
        self.parent_constructed();
        let obj = self.obj();
        // Snapcast is inherently live; buffers are timestamped in TIME format.
        obj.set_live(true);
        obj.set_format(gst::Format::Time);
        // No PROVIDE_CLOCK: the audio sink's clock drives the pipeline ("Clock" above).
    }
}

impl GstObjectImpl for SnapSrc {}

/// `snapcast-tcp://host[:port]/stream[?control=port]` (see the `uri` module), so that
/// `playbin` and `uridecodebin` pick `snapsrc` for such URIs (e.g. a DLNA renderer
/// playing a Snapcast session, `docs/dlna/dlna-design.md`). The same as the `uri` property.
impl URIHandlerImpl for SnapSrc {
    const URI_TYPE: gst::URIType = gst::URIType::Src;

    fn protocols() -> &'static [&'static str] {
        &[uri::SCHEME]
    }

    fn uri(&self) -> Option<String> {
        Some(settings_uri(&self.settings.lock().unwrap()))
    }

    fn set_uri(&self, uri: &str) -> Result<(), glib::Error> {
        if self.obj().current_state() > gst::State::Ready {
            return Err(glib::Error::new(
                gst::URIError::BadState,
                "Cannot change the URI while running",
            ));
        }
        apply_uri(&mut self.settings.lock().unwrap(), uri)
            .map_err(|e| glib::Error::new(gst::URIError::BadUri, &e))?;
        gst::info!(CAT, imp = self, "URI {uri}");
        Ok(())
    }
}

impl ElementImpl for SnapSrc {
    fn metadata() -> Option<&'static gst::subclass::ElementMetadata> {
        static METADATA: LazyLock<gst::subclass::ElementMetadata> = LazyLock::new(|| {
            gst::subclass::ElementMetadata::new(
                "Snapcast Source",
                "Source/Audio/Network",
                "Receives synchronized PCM from a Snapcast server",
                "aanno",
            )
        });
        Some(&*METADATA)
    }

    fn pad_templates() -> &'static [gst::PadTemplate] {
        static PAD_TEMPLATES: LazyLock<Vec<gst::PadTemplate>> = LazyLock::new(|| {
            // snapcast-client hands out decoded audio as interleaved f32.
            let caps = gst_audio::AudioCapsBuilder::new_interleaved()
                .format(gst_audio::AudioFormat::F32le)
                .build();
            vec![
                gst::PadTemplate::new(
                    "src",
                    gst::PadDirection::Src,
                    gst::PadPresence::Always,
                    &caps,
                )
                .unwrap(),
            ]
        });
        PAD_TEMPLATES.as_ref()
    }

    fn change_state(
        &self,
        transition: gst::StateChange,
    ) -> Result<gst::StateChangeSuccess, gst::StateChangeError> {
        if transition == gst::StateChange::NullToReady
            && self.obj().context(IDENTITY_CONTEXT).is_none()
        {
            // Convention 6: a player answers synchronously (bus sync handler, then
            // set_context()), so start() sees the context. Nobody answering is fine.
            gst::debug!(CAT, imp = self, "Asking for the {IDENTITY_CONTEXT} context");
            let message = gst::message::NeedContext::builder(IDENTITY_CONTEXT)
                .src(&*self.obj())
                .build();
            let _ = self.obj().post_message(message);
        }
        let result = self.parent_change_state(transition)?;
        match transition {
            gst::StateChange::PlayingToPaused => self.player_state_changed(false),
            gst::StateChange::PausedToPlaying => self.player_state_changed(true),
            _ => {}
        }
        Ok(result)
    }
}

impl SnapSrc {
    /// The top-level element (the pipeline) and its target state: the state its
    /// application last asked for (`GST_STATE_TARGET`). `gst_element_set_state()`
    /// sets it before the children change state (section 4 of
    /// `docs/snapsrc-session-control.md`).
    fn top_level_target(&self) -> (gst::Element, gst::State) {
        let mut top: gst::Element = self.obj().clone().upcast();
        while let Some(parent) = top.parent().and_then(|p| p.downcast::<gst::Element>().ok()) {
            top = parent;
        }
        let target = {
            let _lock = top.object_lock();
            // SAFETY: a GstElement's target_state, read under its object lock as
            // GST_STATE_TARGET() is documented to be; no gstreamer-rs accessor.
            let raw = unsafe { (*top.as_ptr()).target_state };
            unsafe { gst::State::from_glib(raw) }
        };
        (top, target)
    }
}

impl SnapSrc {
    /// `display-name` and `host-id`, from the `renderer-identity` context where the
    /// properties are empty (see "Sessions" in the module docs).
    fn identity(&self, settings: &Settings) -> (String, String) {
        let mut name = settings.display_name.clone();
        let mut id = settings.host_id.clone();
        if let Some(context) = self.obj().context(IDENTITY_CONTEXT) {
            let s = context.structure();
            let field = |f: &str| {
                s.get::<Option<String>>(f)
                    .ok()
                    .flatten()
                    .filter(|v| !v.is_empty())
            };
            if name.is_empty()
                && let Some(n) = field("name")
            {
                name = n;
            }
            if id.is_empty()
                && let Some(i) = field("id")
            {
                id = i;
            }
            gst::info!(
                CAT,
                imp = self,
                "Room identity {s}: display-name {name:?}, host-id {id:?}"
            );
        }
        (name, id)
    }
}

impl BaseSrcImpl for SnapSrc {
    fn start(&self) -> Result<(), gst::ErrorMessage> {
        let settings = self.settings.lock().unwrap().clone();
        gst::info!(CAT, imp = self, "Starting with {settings:?}");
        let (display_name, host_id) = self.identity(&settings);
        *self.anchor.lock().unwrap() = None;
        *self.seek_hold.lock().unwrap() = None;
        self.track_ended.store(false, Ordering::Relaxed);
        let options = ClientOptions {
            host: settings.host,
            port: settings.port as u16,
            client_name: settings.client_name,
            instance: settings.instance,
            latency_ms: settings.latency_ms,
            host_id,
            mdns_name: settings.mdns_name,
            stream: settings.stream.clone(),
            control_port: settings.control_port as u16,
            display_name,
            log_id: self.obj().name().to_string(),
        };
        let client = client::connect(&options)
            .map_err(|e| gst::error_msg!(gst::ResourceError::OpenRead, ["{e}"]))?;
        let (host, port) = client.server();
        gst::info!(
            CAT,
            imp = self,
            "Client instance {} for server {host}:{port}",
            client.instance()
        );
        self.watch_volume(client.volume());
        // Before the watcher: its first properties may already ask for the session.
        *self.session.lock().unwrap() = client.session_control();
        // Before the watcher too: a player learns that the controls are shared before
        // the first `snapcast-session` message (the watcher posts from another thread,
        // and came first under load, 2026-12-13).
        self.post_transport_controls(
            settings.session_control && self.session.lock().unwrap().is_some(),
        );
        if let Some(properties) = client.session_properties() {
            self.watch_session(properties, settings.stream.clone());
        }
        // Downstream elements change state before us, so the sink (and the child of
        // an autoaudiosink) exists by now, if it is linked: in playbin it isn't yet,
        // and `create()` tries again (`adjust_sink_late`).
        let sink_adjusted = !settings.adjust_sink || self.adjust_sink();
        self.flushing.send_replace(false);
        *self.state.lock().unwrap() = Some(Active {
            client,
            info: None,
            discont: true,
            latency_usec: 0,
            aligner: Aligner::default(),
            buffers: 0,
            gain: 1.0,
            apply_volume: settings.apply_volume,
            filling: false,
            pending: None,
            anchor_seen: 0,
            room_volume_tries: 0,
            room_volume_found: false,
            sink_adjusted,
            sink_tries: 0,
            sink_clock: super::sinkclock::SinkClockWatch::new(std::time::Instant::now()),
        });
        Ok(())
    }

    fn stop(&self) -> Result<(), gst::ErrorMessage> {
        // Dropping the handle stops the client (and its session).
        *self.session.lock().unwrap() = None;
        *self.state.lock().unwrap() = None;
        *self.anchor.lock().unwrap() = None;
        if let Some(room) = self.room_volume.lock().unwrap().take()
            && let Some(element) = room.element.upgrade()
        {
            for handler in room.handlers {
                element.disconnect(handler);
            }
        }
        gst::info!(CAT, imp = self, "Stopped");
        Ok(())
    }

    fn query(&self, query: &mut gst::QueryRef) -> bool {
        if let gst::QueryViewMut::Latency(q) = query.view_mut() {
            // Buffers arrive ahead of their PTS (by about the Snapcast buffer),
            // so we add no latency, and the client queue lets us hold back
            // data for as long as downstream needs.
            q.set(true, gst::ClockTime::ZERO, gst::ClockTime::NONE);
            return true;
        }
        if let gst::QueryViewMut::Duration(q) = query.view_mut()
            && q.format() == gst::Format::Time
            && let Some(duration) = self
                .anchor
                .lock()
                .unwrap()
                .as_ref()
                .and_then(|a| a.duration_ns)
        {
            // The group's track (convention 3; the position is in the segment).
            q.set(gst::ClockTime::from_nseconds(duration));
            return true;
        }
        if let gst::QueryViewMut::Seeking(q) = query.view_mut()
            && q.format() == gst::Format::Time
            && let Some(anchor) = self.group_control()
        {
            // Convention 2: seekable while the group's stream accepts it.
            let end = anchor.duration_ns.map(gst::ClockTime::from_nseconds);
            q.set(anchor.can_seek, gst::ClockTime::ZERO, end);
            return true;
        }
        BaseSrcImplExt::parent_query(self, query)
    }

    /// The stream decides the format, and it is known only once audio arrives:
    /// `create()` then sets the caps. Before that, the default negotiation would
    /// fixate the template to `rate=1, channels=1`, and elements that configure
    /// themselves once (e.g. `wavenc`) could not follow the real format later
    /// (`snapsrc ! audioconvert ! wavenc` failed with not-negotiated).
    fn negotiate(&self) -> Result<(), gst::LoggableError> {
        // The pad's caps, not `state`: `create()` holds that lock while it waits.
        match self.obj().src_pad().current_caps() {
            // Renegotiation (e.g. downstream asked for RECONFIGURE): same format.
            Some(caps) => self
                .obj()
                .set_caps(&caps)
                .map_err(|_| gst::loggable_error!(CAT, "Failed to set caps {caps}")),
            None => Ok(()),
        }
    }

    fn event(&self, event: &gst::Event) -> bool {
        if let gst::EventView::Latency(e) = event.view() {
            gst::debug!(CAT, imp = self, "Pipeline latency {}", e.latency());
            self.pipeline_latency_ns
                .store(e.latency().nseconds(), Ordering::Relaxed);
        }
        if let gst::EventView::Seek(seek) = event.view()
            && self.group_control().is_some()
        {
            // Never GstBaseSrc's seek: a live source can't, and a flush isn't
            // needed (see "Sessions" in the module docs).
            return self.seek_group(seek);
        }
        self.parent_event(event)
    }

    fn unlock(&self) -> Result<(), gst::ErrorMessage> {
        self.flushing.send_replace(true);
        Ok(())
    }

    fn unlock_stop(&self) -> Result<(), gst::ErrorMessage> {
        self.flushing.send_replace(false);
        Ok(())
    }
}

impl SnapSrc {
    /// Silence from the aligner's next PTS up to `until_ns` (running time), flagged GAP,
    /// or `None` if there is nothing to fill or no format yet.
    fn silence(active: &mut Active, until_ns: i64) -> Option<gst::Buffer> {
        let info = active.info.as_ref()?;
        let next = active.aligner.next_pts()?;
        let rate = info.rate();
        let n_frames =
            usize::try_from(i128::from(until_ns - next) * i128::from(rate) / 1_000_000_000)
                .ok()
                .filter(|&n| n > 0)?;
        let pts_ns = u64::try_from(active.aligner.fill(n_frames)).ok()?;
        active.filling = true;
        let mut buffer = gst::Buffer::from_mut_slice(vec![0u8; n_frames * info.bpf() as usize]);
        {
            let buffer = buffer.get_mut().unwrap();
            buffer.set_pts(gst::ClockTime::from_nseconds(pts_ns));
            buffer.set_duration(gst::ClockTime::SECOND.mul_div_floor(n_frames as u64, rate.into()));
            buffer.set_flags(gst::BufferFlags::GAP);
        }
        Some(buffer)
    }
}

impl PushSrcImpl for SnapSrc {
    fn create(
        &self,
        _buffer: Option<&mut gst::BufferRef>,
    ) -> Result<CreateSuccess, gst::FlowError> {
        let mut state = self.state.lock().unwrap();
        let Some(active) = state.as_mut() else {
            return Err(gst::FlowError::Flushing);
        };
        let buffer = self.next_buffer(active)?;
        self.follow_group_position(active, &buffer);
        self.adjust_sink_late(active);
        self.watch_sink_clock(active);
        self.find_room_volume(active);
        Ok(CreateSuccess::NewBuffer(buffer))
    }
}

impl SnapSrc {
    /// The next buffer: audio, or silence for a gap (see "Gaps").
    fn next_buffer(&self, active: &mut Active) -> Result<gst::Buffer, gst::FlowError> {
        let obj = self.obj();
        let mut flushing = self.flushing.subscribe();

        loop {
            let was_pending = active.pending.is_some();
            let frame = match active.pending.take() {
                Some(frame) => Some(frame),
                None => {
                    let received = runtime().block_on(async {
                        tokio::select! {
                            frame = active.client.recv() => Ok(Some(frame)),
                            _ = flushing.wait_for(|f| *f) => Err(gst::FlowError::Flushing),
                            _ = tokio::time::sleep(GAP_POLL) => Ok(None),
                        }
                    })?;
                    let Some(frame) = received else {
                        if self.track_ended.load(Ordering::Relaxed) {
                            // Convention 10: the group's track ended, and its audio has
                            // all gone out (nothing arrives any more).
                            gst::info!(CAT, imp = self, "The group's track has played out: EOS");
                            return Err(gst::FlowError::Eos);
                        }
                        // Nothing arrived: cover the slots that are due with silence.
                        let (Some(clock), Some(base_time)) = (obj.clock(), obj.base_time()) else {
                            continue;
                        };
                        // Fill the slots rendered (PTS + latency) within GAP_LEAD from now.
                        let latency_ns = self.pipeline_latency_ns.load(Ordering::Relaxed) as i64;
                        let due_ns = clock.time().nseconds() as i64 - base_time.nseconds() as i64
                            + GAP_LEAD_NS
                            - latency_ns;
                        let until = active
                            .aligner
                            .next_pts()
                            .map(|next| due_ns.min(next + MAX_GAP_CHUNK_NS));
                        if let Some(buffer) = until.and_then(|u| Self::silence(active, u)) {
                            return Ok(buffer);
                        }
                        continue;
                    };
                    frame
                }
            };
            let Some(mut frame) = frame else {
                let reason = active.client.last_error().unwrap_or_default();
                gst::element_imp_error!(
                    self,
                    gst::ResourceError::Read,
                    ["Snapcast client terminated: {reason}"]
                );
                return Err(gst::FlowError::Error);
            };

            let now = now_usec();
            // The sink renders at PTS + latency = play-out time (see "Timing" and
            // "Late frames" in the module docs): late only once that has passed.
            if frame.playout_usec < now {
                gst::debug!(
                    CAT,
                    imp = self,
                    "Dropping frame {} µs too late",
                    now - frame.playout_usec
                );
                active.discont = true;
                continue;
            }
            let latency_usec = (self.pipeline_latency_ns.load(Ordering::Relaxed) / 1000) as i64;
            let latency_changed = latency_usec != active.latency_usec;
            if latency_changed {
                // The PTS jumps by the difference: tell downstream.
                gst::debug!(
                    CAT,
                    imp = self,
                    "Pipeline latency {} -> {latency_usec} µs, play-out compensated",
                    active.latency_usec
                );
                active.latency_usec = latency_usec;
                active.discont = true;
            }
            let (Some(clock), Some(base_time)) = (obj.clock(), obj.base_time()) else {
                gst::element_imp_error!(self, gst::CoreError::Clock, ["No clock"]);
                return Err(gst::FlowError::Error);
            };
            // Signed: the PTS lies one latency before play-out, which may be before the
            // pipeline started.
            let mut ideal_ns = clock.time().nseconds() as i64
                + (frame.playout_usec - latency_usec - now) * 1000
                - base_time.nseconds() as i64;
            if ideal_ns < 0 {
                continue; // before pipeline start
            }
            let same_format = active.info.as_ref().is_some_and(|i| {
                i.rate() == frame.rate && i.channels() == u32::from(frame.channels)
            });
            if let Some(next) = active
                .aligner
                .next_pts()
                .filter(|_| same_format && !was_pending && !latency_changed)
            {
                // Jumps beyond JUMP_NS (after a gap, or a sender re-anchoring its
                // timestamps) are handled at once, so that the output stays both
                // contiguous and on the timeline; smaller errors are the aligner's. A
                // latency change resyncs instead: its DISCONT makes the audio sink
                // re-align (without it, the drift tests got noisy, 2026-11-22).
                let min_jump = if active.filling { 0 } else { JUMP_NS };
                let hole = ideal_ns - next;
                if hole > min_jump
                    && hole <= MAX_BRIDGE_NS
                    && let Some(buffer) = Self::silence(active, ideal_ns)
                {
                    // A hole before this frame: close it with silence, then play the
                    // frame contiguously (no resync, no DISCONT).
                    gst::debug!(CAT, imp = self, "Bridging {} µs with silence", hole / 1000);
                    active.pending = Some(frame);
                    return Ok(buffer);
                }
                if -hole > min_jump && -hole <= MAX_BRIDGE_NS {
                    // This frame starts before the output's end: drop the overlap.
                    let channels = usize::from(frame.channels.max(1));
                    let overlap =
                        usize::try_from(i128::from(-hole) * i128::from(frame.rate) / 1_000_000_000)
                            .unwrap_or(0);
                    if overlap * channels >= frame.samples.len() {
                        gst::debug!(CAT, imp = self, "Dropping frame, its slot is covered");
                        continue;
                    }
                    gst::debug!(CAT, imp = self, "Dropping {overlap} overlapping frames");
                    frame.samples.drain(..overlap * channels);
                    ideal_ns += (overlap as i64) * 1_000_000_000 / i64::from(frame.rate);
                    active.discont = false; // contiguous again
                }
            }
            if was_pending {
                active.discont = false; // bridged: contiguous
            }
            active.filling = false;

            let info = gst_audio::AudioInfo::builder(
                gst_audio::AudioFormat::F32le,
                frame.rate,
                frame.channels.into(),
            )
            .build()
            .map_err(|_| gst::FlowError::NotNegotiated)?;
            if active.info.as_ref() != Some(&info) {
                let caps = info.to_caps().map_err(|_| gst::FlowError::NotNegotiated)?;
                gst::info!(CAT, imp = self, "Stream format {caps}");
                obj.set_caps(&caps)
                    .map_err(|_| gst::FlowError::NotNegotiated)?;
                active.info = Some(info);
                active.discont = true;
            }

            let channels = usize::from(frame.channels.max(1));
            if active.discont {
                active.aligner.reset();
            }
            let place = active
                .aligner
                .place(ideal_ns, frame.samples.len() / channels, frame.rate);
            if place.resync {
                gst::debug!(
                    CAT,
                    imp = self,
                    "Resync to {} (off by {} µs)",
                    gst::ClockTime::from_nseconds(ideal_ns as u64),
                    (place.pts_ns - ideal_ns) / 1000
                );
                active.discont = true;
            } else if place.correction != 0 {
                gst::trace!(
                    CAT,
                    imp = self,
                    "Drift correction {:+} frames",
                    place.correction
                );
            }
            active.buffers += 1;
            if active.buffers.is_multiple_of(256) {
                let (error_ns, corrected) = active.aligner.stats();
                gst::debug!(
                    CAT,
                    imp = self,
                    "Alignment: error {:+.0} µs, {corrected:+} frames corrected since resync",
                    error_ns / 1000.0
                );
            }
            let mut samples = align::stretch(&frame.samples, channels, place.correction);
            self.apply_volume(active, &frame, &mut samples, channels);
            let Ok(pts_ns) = u64::try_from(place.pts_ns) else {
                continue; // before pipeline start
            };
            let pts = gst::ClockTime::from_nseconds(pts_ns);

            let n_frames = (samples.len() / channels) as u64;
            let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
            let mut buffer = gst::Buffer::from_mut_slice(bytes);
            {
                let buffer = buffer.get_mut().unwrap();
                buffer.set_pts(pts);
                buffer.set_duration(
                    gst::ClockTime::SECOND.mul_div_floor(n_frames, frame.rate.into()),
                );
                if std::mem::take(&mut active.discont) {
                    buffer.set_flags(gst::BufferFlags::DISCONT);
                }
            }
            gst::trace!(CAT, imp = self, "Pushing {n_frames} frames, pts {pts}");
            return Ok(buffer);
        }
    }
}
