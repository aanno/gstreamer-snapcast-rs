//! The MPD bridge: the daemon as the MPD client of an MPD output's stream (Spec B,
//! `docs/claude/mpd-design.md`, decision 14).
//!
//! An MPD output plugin acquires its stream with [`MpdControl`] and then sends only
//! audio. The bridge, one per such stream, connects to that MPD, joins the output's
//! partition, and
//!
//! - turns the controllers' `Stream.Control` into MPD commands ([`translate`]),
//! - turns MPD's state (`status`, `currentsong`, after each `idle`) into the stream's
//!   properties ([`properties`]),
//! - follows the output when it is moved to another partition (`moveoutput`), and
//! - pauses the partition after it played to nobody for a while (unheard
//!   detection, if asked for).
//!
//! This is the place of Snapcast's `meta_mpd.py` control script, inside the daemon.
//! The MPD side (address, connecting, partitions, `streams`) is `mpd-partition`,
//! shared with `mpd-follower`. It runs on the engine runtime and reconnects with a
//! backoff whenever MPD goes away; it ends when the stream is released.

use std::sync::Arc;
use std::time::Duration;

use gst_snapcast_engine::ipc::MpdControl;
use gst_snapcast_engine::server::{
    LoopStatus, PlaybackStatus, StreamCommand, StreamControls, StreamMetadata, StreamProperties,
};
use mpd_client::Client;
use mpd_client::client::{ConnectionEvent, ConnectionEvents, Subsystem};
use mpd_client::protocol::command::Command as RawCommand;
use mpd_partition::{Backoff, DEFAULT_PORT, MpdAddress};
use tokio::sync::mpsc;
use tokio::time::{Instant, sleep_until};
use tracing::{Instrument, debug, info, warn};

/// Something for the bridge from the stream.
#[derive(Debug)]
enum Input {
    /// A controller's command.
    Command(StreamCommand),
    /// The stream's listener count changed.
    Listeners(u32),
}

/// Publishes the stream's properties (the daemon: `StreamHandle::set_properties`).
pub type Publish = Arc<dyn Fn(&StreamProperties) + Send + Sync>;

/// A running bridge. Dropping it stops it.
#[derive(Debug)]
pub struct Bridge {
    input: mpsc::UnboundedSender<Input>,
    task: tokio::task::JoinHandle<()>,
}

impl Bridge {
    /// Starts the bridge for `stream` on the engine runtime. Fails only on an
    /// address that doesn't parse; MPD being unreachable is retried.
    pub fn start(stream: &str, control: MpdControl, publish: Publish) -> Result<Self, String> {
        let (address, password) = MpdAddress::parse(&control.address, DEFAULT_PORT)?;
        let config = Config {
            address,
            password: control.password.or(password),
            output: control.output,
            partition: control.partition,
            unheard: control
                .unheard_pause_secs
                .filter(|&secs| secs > 0)
                .map(|secs| Duration::from_secs(secs.into())),
        };
        let (input, received) = mpsc::unbounded_channel();
        let span = tracing::info_span!("mpd", stream = %stream, mpd = %config.address);
        let task =
            gst_snapcast_engine::runtime().spawn(run(config, received, publish).instrument(span));
        Ok(Self { input, task })
    }

    /// Where the stream's commands and listener counts go.
    pub fn input(&self) -> BridgeInput {
        BridgeInput(self.input.clone())
    }

    /// Stops the bridge and waits until it has (so it publishes nothing after the
    /// stream is released). Call it from a thread outside the engine runtime.
    pub fn stop(mut self) {
        self.task.abort();
        let _ = gst_snapcast_engine::runtime().block_on(&mut self.task);
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Hands a [`Bridge`] what the stream gets; for the stream's handlers, which run
/// on the engine runtime: nothing here blocks.
#[derive(Debug, Clone)]
pub struct BridgeInput(mpsc::UnboundedSender<Input>);

impl BridgeInput {
    /// A controller's command for the stream.
    pub fn command(&self, command: StreamCommand) {
        let _ = self.0.send(Input::Command(command));
    }

    /// The stream's listener count.
    pub fn listeners(&self, count: u32) {
        let _ = self.0.send(Input::Listeners(count));
    }
}

/// [`MpdControl`], parsed.
#[derive(Debug, Clone)]
struct Config {
    address: MpdAddress,
    password: Option<String>,
    output: String,
    partition: Option<String>,
    unheard: Option<Duration>,
}

/// The partition's player state, as far as the bridge needs it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum State {
    /// `stop` (also before the first `status`).
    #[default]
    Stop,
    /// `play`.
    Play,
    /// `pause`.
    Pause,
}

/// The MPD commands for a controller's command, each as words (the command and
/// its arguments), or `None` for one the bridge doesn't support. `state` is the
/// partition's state (`play` resumes a paused partition, `playPause` toggles).
/// The mapping is `meta_mpd.py`'s, `setProperty` included: `volume` (MPD's
/// mixer), `shuffle` (`random`) and `loopStatus` (`repeat` and `single`); MPD has
/// no mute and no rate.
pub fn translate(command: &StreamCommand, state: State) -> Option<Vec<Vec<String>>> {
    if let Some((property, value)) = command.as_set_property() {
        return set_property(property, value);
    }
    let words = |w: &[&str]| Some(vec![w.iter().map(|s| (*s).to_owned()).collect()]);
    let seconds = |key: &str| command.params.get(key).and_then(serde_json::Value::as_f64);
    match command.command.as_str() {
        "play" if state == State::Stop => words(&["play"]),
        "play" => words(&["pause", "0"]),
        "pause" => words(&["pause", "1"]),
        "playPause" => match state {
            State::Play => words(&["pause", "1"]),
            State::Pause => words(&["pause", "0"]),
            State::Stop => words(&["play"]),
        },
        "stop" => words(&["stop"]),
        "next" => words(&["next"]),
        "previous" => words(&["previous"]),
        "setPosition" => {
            let position = seconds("position")?.max(0.0);
            Some(vec![vec!["seekcur".into(), format!("{position}")]])
        }
        "seek" => {
            let offset = seconds("offset")?;
            Some(vec![vec!["seekcur".into(), format!("{offset:+}")]])
        }
        _ => None,
    }
}

/// [`translate`] for `setProperty`.
fn set_property(property: &str, value: &serde_json::Value) -> Option<Vec<Vec<String>>> {
    let command = |name: &str, argument: String| vec![name.to_owned(), argument];
    let flag = |on: bool| if on { "1" } else { "0" }.to_owned();
    match property {
        "volume" => {
            let volume = value.as_i64()?.clamp(0, 100);
            Some(vec![command("setvol", volume.to_string())])
        }
        "shuffle" => Some(vec![command("random", flag(value.as_bool()?))]),
        "loopStatus" => {
            let (repeat, single) = match value.as_str()? {
                "none" => (false, false),
                "track" => (true, true),
                "playlist" => (true, false),
                _ => return None,
            };
            Some(vec![
                command("repeat", flag(repeat)),
                command("single", flag(single)),
            ])
        }
        _ => None,
    }
}

/// The values of a response, by key; keys repeat (`Artist`).
#[derive(Debug, Default)]
pub struct Fields(Vec<(String, String)>);

impl Fields {
    /// From a response's `(key, value)` pairs.
    pub fn new<'a>(fields: impl IntoIterator<Item = (&'a str, &'a str)>) -> Self {
        Self(
            fields
                .into_iter()
                .map(|(k, v)| (k.to_owned(), v.to_owned()))
                .collect(),
        )
    }

    fn get(&self, key: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    fn all(&self, key: &str) -> Vec<String> {
        self.0
            .iter()
            .filter(|(k, _)| k == key)
            .map(|(_, v)| v.clone())
            .collect()
    }

    fn flag(&self, key: &str) -> bool {
        self.get(key) == Some("1")
    }

    fn seconds(&self, key: &str) -> Option<f64> {
        self.get(key)?.parse().ok()
    }
}

/// The partition's state in `status`.
pub fn state(status: &Fields) -> State {
    match status.get("state") {
        Some("play") => State::Play,
        Some("pause") => State::Pause,
        _ => State::Stop,
    }
}

/// The stream's properties from MPD's `status` and `currentsong`. The position
/// goes with every update; the bridge updates after MPD's `idle` (a state change,
/// a seek, another song, options, volume), so controllers extrapolate from it.
pub fn properties(status: &Fields, song: &Fields) -> StreamProperties {
    let state = state(status);
    let has_song = status.get("songid").is_some();
    let duration = status
        .seconds("duration")
        .or_else(|| song.seconds("duration"));
    let loop_status = match (status.flag("repeat"), status.flag("single")) {
        (true, true) => LoopStatus::Track,
        (true, false) => LoopStatus::Playlist,
        (false, _) => LoopStatus::None,
    };
    StreamProperties {
        metadata: StreamMetadata {
            // A radio stream has no title until it sends one, but a name; a
            // file without tags has its name (as MPD clients show it).
            title: song
                .get("Title")
                .or_else(|| song.get("Name"))
                .or_else(|| {
                    song.get("file")
                        .filter(|file| !file.contains("://"))
                        .and_then(|file| file.rsplit('/').next())
                })
                .map(Into::into),
            artist: song.all("Artist"),
            album: song.get("Album").map(Into::into),
            duration_secs: duration,
            // Only a location a controller can use: MPD's own songs are paths
            // relative to its music directory.
            url: song
                .get("file")
                .filter(|file| file.contains("://"))
                .map(Into::into),
            album_artist: song.all("AlbumArtist"),
            // "3" or "3/12".
            track_number: song
                .get("Track")
                .and_then(|t| t.split('/').next())
                .and_then(|n| n.trim().parse().ok()),
            art_url: None,
        },
        controls: StreamControls {
            play: status.get("playlistlength").is_some_and(|n| n != "0"),
            pause: true,
            next: status.get("nextsongid").is_some(),
            previous: has_song,
            seek: duration.is_some() && state != State::Stop,
        },
        playback: Some(match state {
            State::Play => PlaybackStatus::Playing,
            State::Pause => PlaybackStatus::Paused,
            State::Stop => PlaybackStatus::Stopped,
        }),
        position_secs: if state == State::Stop {
            None
        } else {
            status.seconds("elapsed")
        },
        loop_status: Some(loop_status),
        shuffle: Some(status.flag("random")),
        // Absent (or -1 before MPD 0.23) without a mixer.
        volume: status
            .get("volume")
            .and_then(|v| v.parse::<u8>().ok())
            .map(|v| v.min(100)),
        mute: None,
    }
}

/// How a session with MPD ended.
enum Ended {
    /// The stream was released: the bridge stops.
    Released,
    /// MPD went away: connect again.
    Lost(String),
}

async fn run(config: Config, mut input: mpsc::UnboundedReceiver<Input>, publish: Publish) {
    let mut backoff = Backoff::new();
    let mut listeners = None;
    loop {
        match session(&config, &mut input, &publish, &mut backoff, &mut listeners).await {
            Ended::Released => return,
            Ended::Lost(e) => warn!("{e}"),
        }
        let delay = backoff.next_delay();
        info!("connecting to MPD again in {delay:?}");
        // Commands that arrive meanwhile are dropped (MPD can't take them), but
        // the listener count is kept; a released stream ends the bridge.
        let until = Instant::now() + delay;
        loop {
            tokio::select! {
                () = sleep_until(until) => break,
                received = input.recv() => match received {
                    None => return,
                    Some(Input::Listeners(count)) => listeners = Some(count),
                    Some(Input::Command(c)) => info!(command = %c.command, "no MPD, command dropped"),
                },
            }
        }
    }
}

/// One connection to MPD.
struct Session<'a> {
    config: &'a Config,
    client: Client,
    publish: &'a Publish,
    /// The partition joined.
    partition: String,
    state: State,
    /// `false` once MPD said it doesn't know `streams` (stock MPD).
    has_streams: bool,
}

async fn session(
    config: &Config,
    input: &mut mpsc::UnboundedReceiver<Input>,
    publish: &Publish,
    backoff: &mut Backoff,
    listeners: &mut Option<u32>,
) -> Ended {
    let (client, mut changes) =
        match mpd_partition::connect(&config.address, config.password.as_deref()).await {
            Ok(connection) => connection,
            Err(e) => return Ended::Lost(e),
        };
    backoff.reset();
    info!("connected to MPD");
    let mut session = Session {
        config,
        client,
        publish,
        partition: String::new(),
        state: State::Stop,
        has_streams: true,
    };
    if let Err(e) = session.follow_output(&mut changes).await {
        return Ended::Lost(e);
    }
    // Unheard detection: when the partition began playing to nobody.
    let mut unheard_since: Option<Instant> = None;
    loop {
        let deadline = match (config.unheard, unheard_since) {
            (Some(after), Some(since)) => Some(since + after),
            _ => None,
        };
        tokio::select! {
            change = changes.next() => {
                let result = match change {
                    Some(ConnectionEvent::SubsystemChange(
                        Subsystem::Output | Subsystem::Partition,
                    )) => session.follow_output(&mut changes).await,
                    Some(ConnectionEvent::SubsystemChange(
                        Subsystem::Player | Subsystem::Mixer | Subsystem::Options
                        | Subsystem::Queue,
                    )) => session.refresh().await,
                    Some(ConnectionEvent::SubsystemChange(_)) => Ok(()),
                    Some(ConnectionEvent::ConnectionClosed(e)) => {
                        Err(format!("connection to MPD lost: {e}"))
                    }
                    None => Err("MPD closed the connection".into()),
                };
                if let Err(e) = result {
                    return Ended::Lost(e);
                }
            }
            received = input.recv() => match received {
                None => return Ended::Released,
                Some(Input::Command(command)) => {
                    if let Err(e) = session.execute(&command).await {
                        return Ended::Lost(e);
                    }
                }
                Some(Input::Listeners(count)) => *listeners = Some(count),
            },
            () = sleep_until(deadline.unwrap_or_else(Instant::now)), if deadline.is_some() => {
                info!(partition = %session.partition, "played to nobody for {:?}: pausing", config.unheard.unwrap_or_default());
                unheard_since = None;
                if let Err(e) = session.run(&["pause", "1"]).await {
                    return Ended::Lost(e);
                }
                continue;
            }
        }
        let unheard = session.state == State::Play && *listeners == Some(0);
        match (unheard, unheard_since) {
            (true, None) => unheard_since = Some(Instant::now()),
            (false, Some(_)) => unheard_since = None,
            _ => {}
        }
    }
}

impl Session<'_> {
    /// Joins the output's partition (or the configured one) if it isn't joined
    /// yet, then publishes the state.
    async fn follow_output(&mut self, changes: &mut ConnectionEvents) -> Result<(), String> {
        let wanted = match &self.config.partition {
            Some(partition) => partition.clone(),
            None => self.output_partition().await?,
        };
        if wanted != self.partition {
            if !mpd_partition::join(&self.client, changes, &wanted).await? {
                return Err("MPD closed the connection".into());
            }
            info!(output = %self.config.output, "controlling partition {wanted}");
            self.partition = wanted;
        }
        self.refresh().await
    }

    /// The partition of the output, by `streams`; `default` if it isn't listed
    /// (a server without `streams`, or a renamed output).
    async fn output_partition(&mut self) -> Result<String, String> {
        let streams = mpd_partition::read_streams(&self.client, &mut self.has_streams)
            .await
            .map_err(|e| format!("reading the streams: {e}"))?;
        let found = streams
            .into_iter()
            .find(|s| s.output_name == self.config.output)
            .and_then(|s| s.partition);
        Ok(found.unwrap_or_else(|| {
            debug!(output = %self.config.output, "output not in \"streams\"; using partition default");
            "default".into()
        }))
    }

    /// Reads `status` and `currentsong` and publishes the properties.
    async fn refresh(&mut self) -> Result<(), String> {
        let status = self.fields("status").await?;
        let song = self.fields("currentsong").await?;
        self.state = state(&status);
        let properties = properties(&status, &song);
        debug!(?properties, "publishing");
        (self.publish)(&properties);
        Ok(())
    }

    async fn fields(&self, command: &str) -> Result<Fields, String> {
        let frame = self
            .client
            .raw_command(RawCommand::new(command))
            .await
            .map_err(|e| format!("{command}: {e}"))?;
        Ok(Fields::new(frame.fields()))
    }

    /// Runs a controller's command in MPD. MPD refusing it (nothing to play, no
    /// song to seek in) is logged, not an error.
    async fn execute(&mut self, command: &StreamCommand) -> Result<(), String> {
        let Some(words) = translate(command, self.state) else {
            info!(command = %command.command, params = %command.params, "command not supported");
            return Ok(());
        };
        for words in words {
            info!(command = %command.command, params = %command.params, mpd = %words.join(" "), "command");
            let words: Vec<&str> = words.iter().map(String::as_str).collect();
            self.run(&words).await?;
        }
        Ok(())
    }

    async fn run(&self, words: &[&str]) -> Result<(), String> {
        let Some((name, arguments)) = words.split_first() else {
            return Ok(());
        };
        let mut command = RawCommand::new(name);
        for argument in arguments {
            command = command.argument(*argument);
        }
        match self.client.raw_command(command).await {
            Ok(_) => Ok(()),
            Err(mpd_client::client::CommandError::ErrorResponse { error, .. }) => {
                info!(command = %words.join(" "), "MPD refused: {}", error.message);
                Ok(())
            }
            Err(e) => Err(format!("{}: {e}", words.join(" "))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn command(name: &str, params: serde_json::Value) -> StreamCommand {
        StreamCommand {
            command: name.into(),
            params,
        }
    }

    fn words(command: &StreamCommand, state: State) -> Option<String> {
        translate(command, state).map(|commands| {
            commands
                .iter()
                .map(|w| w.join(" "))
                .collect::<Vec<_>>()
                .join("; ")
        })
    }

    #[test]
    fn commands_become_mpd_commands() {
        let none = serde_json::Value::Null;
        let play = command("play", none.clone());
        assert_eq!(words(&play, State::Stop).as_deref(), Some("play"));
        assert_eq!(words(&play, State::Pause).as_deref(), Some("pause 0"));
        let toggle = command("playPause", none.clone());
        assert_eq!(words(&toggle, State::Play).as_deref(), Some("pause 1"));
        assert_eq!(words(&toggle, State::Pause).as_deref(), Some("pause 0"));
        assert_eq!(words(&toggle, State::Stop).as_deref(), Some("play"));
        for (name, mpd) in [
            ("pause", "pause 1"),
            ("stop", "stop"),
            ("next", "next"),
            ("previous", "previous"),
        ] {
            assert_eq!(
                words(&command(name, none.clone()), State::Play).as_deref(),
                Some(mpd)
            );
        }
        let at = command("setPosition", json!({"position": 90.5}));
        assert_eq!(words(&at, State::Play).as_deref(), Some("seekcur 90.5"));
        let forward = command("seek", json!({"offset": 30}));
        assert_eq!(words(&forward, State::Play).as_deref(), Some("seekcur +30"));
        let back = command("seek", json!({"offset": -10.0}));
        assert_eq!(words(&back, State::Play).as_deref(), Some("seekcur -10"));
        assert_eq!(words(&command("seek", none.clone()), State::Play), None);
        assert_eq!(words(&command("rewind", none), State::Play), None);
    }

    #[test]
    fn properties_become_mpd_commands() {
        let set = |property: &str, value: serde_json::Value| {
            words(&StreamCommand::set_property(property, value), State::Play)
        };
        assert_eq!(set("volume", json!(40)).as_deref(), Some("setvol 40"));
        assert_eq!(set("volume", json!(140)).as_deref(), Some("setvol 100"));
        assert_eq!(set("shuffle", json!(true)).as_deref(), Some("random 1"));
        assert_eq!(set("shuffle", json!(false)).as_deref(), Some("random 0"));
        assert_eq!(
            set("loopStatus", json!("track")).as_deref(),
            Some("repeat 1; single 1")
        );
        assert_eq!(
            set("loopStatus", json!("playlist")).as_deref(),
            Some("repeat 1; single 0")
        );
        assert_eq!(
            set("loopStatus", json!("none")).as_deref(),
            Some("repeat 0; single 0")
        );
        // MPD has neither; and what the server didn't check is ignored.
        assert_eq!(set("mute", json!(true)), None);
        assert_eq!(set("rate", json!(1.0)), None);
        assert_eq!(set("volume", json!("loud")), None);
        assert_eq!(set("loopStatus", json!("always")), None);
    }

    #[test]
    fn mpd_state_becomes_properties() {
        let status = Fields::new([
            ("volume", "80"),
            ("repeat", "1"),
            ("random", "1"),
            ("single", "0"),
            ("playlistlength", "3"),
            ("state", "pause"),
            ("song", "1"),
            ("songid", "2"),
            ("nextsong", "2"),
            ("nextsongid", "3"),
            ("elapsed", "12.5"),
            ("duration", "201.3"),
            ("partition", "kitchen"),
        ]);
        let song = Fields::new([
            ("file", "a/b.flac"),
            ("Artist", "One"),
            ("Artist", "Two"),
            ("AlbumArtist", "Various"),
            ("Title", "Song"),
            ("Album", "Album"),
            ("Track", "3/12"),
        ]);
        let p = properties(&status, &song);
        assert_eq!(p.playback, Some(PlaybackStatus::Paused));
        assert_eq!(p.position_secs, Some(12.5));
        assert_eq!(p.metadata.duration_secs, Some(201.3));
        assert_eq!(p.metadata.title.as_deref(), Some("Song"));
        assert_eq!(p.metadata.artist, ["One", "Two"]);
        assert_eq!(p.metadata.album_artist, ["Various"]);
        assert_eq!(p.metadata.track_number, Some(3));
        assert_eq!(p.metadata.url, None, "a path in MPD's music directory");
        assert_eq!(p.loop_status, Some(LoopStatus::Playlist));
        assert_eq!(p.shuffle, Some(true));
        assert_eq!(p.volume, Some(80));
        assert_eq!(
            p.controls,
            StreamControls {
                play: true,
                pause: true,
                next: true,
                previous: true,
                seek: true,
            }
        );
    }

    #[test]
    fn a_stopped_partition_without_mixer_or_queue() {
        let status = Fields::new([
            ("volume", "-1"),
            ("repeat", "1"),
            ("single", "1"),
            ("random", "0"),
            ("playlistlength", "0"),
            ("state", "stop"),
        ]);
        let p = properties(&status, &Fields::default());
        assert_eq!(p.playback, Some(PlaybackStatus::Stopped));
        assert_eq!(p.metadata.title, None);
        assert_eq!(p.position_secs, None);
        assert_eq!(p.volume, None);
        assert_eq!(p.loop_status, Some(LoopStatus::Track));
        assert!(!p.controls.play && !p.controls.next && !p.controls.seek);
        assert_eq!(p.metadata, StreamMetadata::default());
    }

    #[test]
    fn a_file_without_tags_shows_its_name() {
        let song = Fields::new([("file", "tones/a440.dsf"), ("duration", "8.0")]);
        let p = properties(&Fields::new([("state", "play")]), &song);
        assert_eq!(p.metadata.title.as_deref(), Some("a440.dsf"));
        assert_eq!(p.metadata.duration_secs, Some(8.0));
    }

    #[test]
    fn a_radio_stream_shows_its_name_and_url() {
        let song = Fields::new([("file", "http://radio/stream"), ("Name", "Radio")]);
        let p = properties(&Fields::new([("state", "play")]), &song);
        assert_eq!(p.metadata.title.as_deref(), Some("Radio"));
        assert_eq!(p.metadata.url.as_deref(), Some("http://radio/stream"));
    }
}
