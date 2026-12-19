//! From what a master renderer reports to the commands it was given.
//!
//! The relay doesn't see the commands a control point sends the master, only the
//! master's events (`LastChange`) and, by polling, its position (`GetPositionInfo`).
//! [`Inference`] turns both into [`Command`]s, the ones the followers would need.
//! Seen: a new item, a next item, Play and Pause. Deduced (`docs/dlna/dlna-relay.md`, "The
//! master: seen and deduced"):
//! - **Stop or end of track:** both report `STOPPED`; it is the end of the track if the
//!   position was within [`Settings::end_margin`] of the duration.
//! - **Seek:** the position moved by more than [`Settings::seek_threshold`] beyond what
//!   the time since the last sample explains, so it is found up to one poll interval
//!   late, and a short seek looks like jitter.
//!
//! Pure: all times are given as the time since some start, so tests need no clock.

use std::collections::HashMap;
use std::time::Duration;

use crate::time;

/// Thresholds of the inference.
#[derive(Debug, Clone, Copy)]
pub struct Settings {
    /// A position that differs from the expected one by more than this is a seek.
    pub seek_threshold: Duration,
    /// `STOPPED` within this of the end of the track is the end of the track, not Stop.
    pub end_margin: Duration,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            // Renderers may report RelTime in whole seconds (gmrender does), so two
            // samples can differ by up to 1 s from rounding alone.
            seek_threshold: Duration::from_millis(1500),
            end_margin: Duration::from_secs(3),
        }
    }
}

/// A position sample from `GetPositionInfo`.
#[derive(Debug, Clone, Default)]
pub struct Position {
    /// `TrackURI`.
    pub track_uri: Option<String>,
    /// `RelTime`: the position in the track.
    pub rel_time: Option<Duration>,
    /// `TrackDuration`.
    pub duration: Option<Duration>,
}

/// What the master was told, as far as can be seen or deduced.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// A new item (`AVTransportURI` changed), with its metadata if evented.
    SetUri {
        /// The item's URI.
        uri: String,
        /// `AVTransportURIMetaData` (DIDL-Lite), if the event had it.
        metadata: Option<String>,
    },
    /// The item to play next (`NextAVTransportURI`), for gapless playback.
    SetNextUri {
        /// The next item's URI.
        uri: String,
        /// `NextAVTransportURIMetaData`, if the event had it.
        metadata: Option<String>,
    },
    /// The master went on to its next item by itself (`CurrentTrackURI` became the next
    /// URI).
    NextTrack {
        /// The URI it plays now.
        uri: String,
    },
    /// `PLAYING`.
    Play,
    /// `PAUSED_PLAYBACK`.
    Pause,
    /// `STOPPED`, not near the end of the track: a Stop (deduced).
    Stop,
    /// `STOPPED` near the end of the track: the track ended by itself (deduced).
    EndOfTrack,
    /// The position jumped (deduced).
    Seek {
        /// The position now.
        to: Duration,
        /// How far it jumped beyond what the time explains, in seconds (negative:
        /// backwards).
        jump_secs: f64,
    },
}

/// The inference's view of the master. Feed it every event and position sample in order.
#[derive(Debug, Default)]
pub struct Inference {
    settings: Settings,
    /// The last stable transport state (`TRANSITIONING` doesn't count).
    state: Option<String>,
    uri: Option<String>,
    meta: Option<String>,
    next_uri: Option<String>,
    next_meta: Option<String>,
    track_uri: Option<String>,
    duration: Option<Duration>,
    /// The last position sample: when, and where.
    last: Option<(Duration, Duration)>,
}

impl Inference {
    /// An inference with the given thresholds.
    pub fn new(settings: Settings) -> Self {
        Inference {
            settings,
            ..Default::default()
        }
    }

    /// The master's transport state as last reported, e.g. `PLAYING`.
    pub fn transport_state(&self) -> Option<&str> {
        self.state.as_deref()
    }

    /// The master's item and its metadata, as last reported.
    pub fn item(&self) -> (Option<&str>, Option<&str>) {
        (self.uri.as_deref(), self.meta.as_deref())
    }

    /// The master's next item and its metadata, as last reported.
    pub fn next_item(&self) -> (Option<&str>, Option<&str>) {
        (self.next_uri.as_deref(), self.next_meta.as_deref())
    }

    /// The last position sample since the last change of item or state: when (since
    /// the start), and where.
    pub fn last_position(&self) -> Option<(Duration, Duration)> {
        self.last
    }

    /// Takes the state variables of an event (from [`crate::lastchange::parse`]) that
    /// arrived at `at`, and returns the commands it shows.
    pub fn event(&mut self, at: Duration, vars: &HashMap<String, String>) -> Vec<Command> {
        let mut commands = Vec::new();
        let var = |name: &str| vars.get(name).map(String::as_str);
        // Before anything resets the position: at the end of a track, renderers may clear
        // the URI in the same event as STOPPED (gmrender does).
        let near_end = self.near_end(at);

        if let Some(uri) = var("AVTransportURI")
            && self.uri.as_deref() != Some(uri)
        {
            self.uri = (!uri.is_empty()).then(|| uri.to_string());
            self.meta = None;
            self.track_uri = None;
            self.last = None;
            if !uri.is_empty() {
                commands.push(Command::SetUri {
                    uri: uri.to_string(),
                    metadata: var("AVTransportURIMetaData").map(str::to_string),
                });
            }
        }
        // The metadata may come with the URI or in an event of its own.
        if let Some(meta) = var("AVTransportURIMetaData")
            && self.uri.is_some()
        {
            self.meta = Some(meta.to_string());
        }
        if let Some(next) = var("NextAVTransportURI")
            && self.next_uri.as_deref() != Some(next)
        {
            self.next_uri = (!next.is_empty()).then(|| next.to_string());
            self.next_meta = None;
            if !next.is_empty() {
                commands.push(Command::SetNextUri {
                    uri: next.to_string(),
                    metadata: var("NextAVTransportURIMetaData").map(str::to_string),
                });
            }
        }
        if let Some(meta) = var("NextAVTransportURIMetaData")
            && self.next_uri.is_some()
        {
            self.next_meta = Some(meta.to_string());
        }
        if let Some(track) = var("CurrentTrackURI") {
            commands.extend(self.track_changed(track));
        }
        if let Some(duration) = var("CurrentTrackDuration") {
            self.duration = time::parse(duration).or(self.duration);
        }
        if let Some(state) = var("TransportState") {
            commands.extend(self.state_changed(state, near_end));
        }
        commands
    }

    /// Takes a position sample taken at `at`, and returns the commands it shows (a
    /// seek, or a next track that no event reported).
    pub fn position(&mut self, at: Duration, position: &Position) -> Vec<Command> {
        let mut commands = Vec::new();
        if let Some(track) = &position.track_uri
            && !track.is_empty()
            && self.track_uri.as_deref() != Some(track.as_str())
        {
            commands.extend(self.track_changed(track));
            self.last = position.rel_time.map(|pos| (at, pos));
            return commands;
        }
        if position.duration.is_some() {
            self.duration = position.duration;
        }
        let Some(pos) = position.rel_time else {
            return commands;
        };
        if let Some((then, was)) = self.last {
            let expected = if self.state.as_deref() == Some("PLAYING") {
                was + at.saturating_sub(then)
            } else {
                was
            };
            let jump = pos.as_secs_f64() - expected.as_secs_f64();
            if jump.abs() > self.settings.seek_threshold.as_secs_f64() {
                commands.push(Command::Seek {
                    to: pos,
                    jump_secs: jump,
                });
            }
        }
        self.last = Some((at, pos));
        commands
    }

    fn track_changed(&mut self, track: &str) -> Vec<Command> {
        let mut commands = Vec::new();
        if track.is_empty() || self.track_uri.as_deref() == Some(track) {
            return commands;
        }
        // The first track URI of an item is the item itself; a later one that is the next
        // URI means the master went on by itself.
        if self.track_uri.is_some() && self.next_uri.as_deref() == Some(track) {
            commands.push(Command::NextTrack {
                uri: track.to_string(),
            });
            self.uri = Some(track.to_string());
            self.meta = self.next_meta.take();
            self.next_uri = None;
        }
        self.track_uri = Some(track.to_string());
        self.last = None;
        commands
    }

    fn state_changed(&mut self, state: &str, near_end: bool) -> Vec<Command> {
        if state == "TRANSITIONING" || self.state.as_deref() == Some(state) {
            return Vec::new();
        }
        let previous = self.state.replace(state.to_string());
        // A state change changes how the position moves: start over.
        self.last = None;
        match state {
            "PLAYING" => vec![Command::Play],
            "PAUSED_PLAYBACK" => vec![Command::Pause],
            "STOPPED" if previous.is_none() => Vec::new(),
            "STOPPED" if near_end => vec![Command::EndOfTrack],
            "STOPPED" => vec![Command::Stop],
            _ => Vec::new(),
        }
    }

    /// Whether the master was within the end margin of the track at `at`, estimated
    /// from the last position sample.
    fn near_end(&self, at: Duration) -> bool {
        let (Some((then, was)), Some(duration)) = (self.last, self.duration) else {
            return false;
        };
        let now = if self.state.as_deref() == Some("PLAYING") {
            was + at.saturating_sub(then)
        } else {
            was
        };
        duration.saturating_sub(now) <= self.settings.end_margin
    }
}

#[cfg(test)]
mod tests {
    use super::{Command, Inference, Position};
    use std::collections::HashMap;
    use std::time::Duration;

    fn secs(s: f64) -> Duration {
        Duration::from_secs_f64(s)
    }

    fn vars(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    fn at_pos(rel: f64) -> Position {
        Position {
            track_uri: None,
            rel_time: Some(secs(rel)),
            duration: None,
        }
    }

    /// A master that plays `a.flac` (3 minutes) since t = 0.
    fn playing() -> Inference {
        let mut inf = Inference::default();
        let commands = inf.event(
            secs(0.0),
            &vars(&[
                ("TransportState", "PLAYING"),
                ("AVTransportURI", "http://h/a.flac"),
                ("AVTransportURIMetaData", "<DIDL-Lite/>"),
                ("CurrentTrackURI", "http://h/a.flac"),
                ("CurrentTrackDuration", "0:03:00"),
            ]),
        );
        assert_eq!(
            commands,
            vec![
                Command::SetUri {
                    uri: "http://h/a.flac".into(),
                    metadata: Some("<DIDL-Lite/>".into())
                },
                Command::Play
            ]
        );
        inf
    }

    #[test]
    fn pause_and_play() {
        let mut inf = playing();
        let pause = vars(&[("TransportState", "PAUSED_PLAYBACK")]);
        assert_eq!(inf.event(secs(5.0), &pause), vec![Command::Pause]);
        assert_eq!(
            inf.event(secs(5.1), &pause),
            vec![],
            "no change, no command"
        );
        let play = vars(&[("TransportState", "PLAYING")]);
        assert_eq!(inf.event(secs(9.0), &play), vec![Command::Play]);
        assert_eq!(inf.transport_state(), Some("PLAYING"));
    }

    #[test]
    fn transitioning_is_not_a_change() {
        let mut inf = playing();
        let transitioning = vars(&[("TransportState", "TRANSITIONING")]);
        assert_eq!(inf.event(secs(1.0), &transitioning), vec![]);
        let play = vars(&[("TransportState", "PLAYING")]);
        assert_eq!(inf.event(secs(1.2), &play), vec![], "still the same Play");
    }

    #[test]
    fn a_position_jump_while_playing_is_a_seek() {
        let mut inf = playing();
        assert_eq!(inf.position(secs(1.0), &at_pos(1.0)), vec![]);
        // Jitter of half a second is no seek.
        assert_eq!(inf.position(secs(2.0), &at_pos(2.5)), vec![]);
        assert_eq!(inf.position(secs(3.0), &at_pos(3.4)), vec![]);
        match inf.position(secs(4.0), &at_pos(60.0))[..] {
            [Command::Seek { to, jump_secs }] => {
                assert_eq!(to, secs(60.0));
                assert!((jump_secs - 55.6).abs() < 1e-6, "{jump_secs}");
            }
            ref other => panic!("{other:?}"),
        }
        // Backwards too.
        assert!(matches!(
            inf.position(secs(5.0), &at_pos(10.0))[..],
            [Command::Seek { jump_secs, .. }] if jump_secs < -50.0
        ));
    }

    #[test]
    fn a_seek_while_paused() {
        let mut inf = playing();
        inf.event(secs(10.0), &vars(&[("TransportState", "PAUSED_PLAYBACK")]));
        assert_eq!(inf.position(secs(11.0), &at_pos(10.0)), vec![]);
        // Paused: the position should stay, however much time passes.
        assert_eq!(inf.position(secs(30.0), &at_pos(10.0)), vec![]);
        assert!(matches!(
            inf.position(secs(31.0), &at_pos(90.0))[..],
            [Command::Seek { .. }]
        ));
    }

    #[test]
    fn a_long_pause_then_play_is_no_seek() {
        let mut inf = playing();
        inf.position(secs(10.0), &at_pos(10.0));
        inf.event(secs(10.5), &vars(&[("TransportState", "PAUSED_PLAYBACK")]));
        inf.event(secs(70.0), &vars(&[("TransportState", "PLAYING")]));
        assert_eq!(inf.position(secs(71.0), &at_pos(11.0)), vec![]);
        assert_eq!(inf.position(secs(72.0), &at_pos(12.0)), vec![]);
    }

    #[test]
    fn stopped_mid_track_is_stop_and_near_the_end_is_end_of_track() {
        let stopped = vars(&[("TransportState", "STOPPED")]);

        let mut inf = playing();
        inf.position(secs(30.0), &at_pos(30.0));
        assert_eq!(inf.event(secs(30.5), &stopped), vec![Command::Stop]);

        let mut inf = playing();
        inf.position(secs(178.0), &at_pos(178.0));
        assert_eq!(inf.event(secs(179.5), &stopped), vec![Command::EndOfTrack]);

        // Estimated from the last sample: 176 + 2 s of playing = 178 of 180.
        let mut inf = playing();
        inf.position(secs(176.0), &at_pos(176.0));
        assert_eq!(inf.event(secs(178.0), &stopped), vec![Command::EndOfTrack]);

        // Without a sample, nothing says it was the end.
        let mut inf = playing();
        assert_eq!(inf.event(secs(179.0), &stopped), vec![Command::Stop]);
    }

    #[test]
    fn end_of_track_with_the_uri_cleared_in_the_same_event() {
        // As gmrender reports the end of a track (host-free e2e, 2026-12-05).
        let mut inf = playing();
        inf.position(secs(179.0), &at_pos(179.0));
        let end = vars(&[
            ("TransportState", "STOPPED"),
            ("AVTransportURI", ""),
            ("CurrentTrackURI", ""),
        ]);
        assert_eq!(inf.event(secs(179.6), &end), vec![Command::EndOfTrack]);
    }

    #[test]
    fn a_two_second_seek_with_whole_second_positions() {
        // gmrender's RelTime has whole seconds: 28 s expected 29, then a seek to 27.
        let mut inf = playing();
        inf.position(secs(20.0), &at_pos(28.0));
        assert!(matches!(
            inf.position(secs(21.0), &at_pos(27.0))[..],
            [Command::Seek { .. }]
        ));
        // Rounding alone (up to a second) is no seek.
        let mut inf = playing();
        inf.position(secs(20.0), &at_pos(28.0));
        assert_eq!(inf.position(secs(21.0), &at_pos(28.0)), vec![]);
        assert_eq!(inf.position(secs(22.0), &at_pos(30.0)), vec![]);
    }

    #[test]
    fn stop_then_play_of_the_same_item() {
        let mut inf = playing();
        inf.position(secs(20.0), &at_pos(20.0));
        assert_eq!(
            inf.event(secs(20.5), &vars(&[("TransportState", "STOPPED")])),
            vec![Command::Stop]
        );
        assert_eq!(
            inf.event(secs(25.0), &vars(&[("TransportState", "PLAYING")])),
            vec![Command::Play]
        );
    }

    #[test]
    fn a_master_that_starts_stopped_says_nothing() {
        let mut inf = Inference::default();
        assert_eq!(
            inf.event(secs(0.0), &vars(&[("TransportState", "STOPPED")])),
            vec![]
        );
        assert_eq!(inf.transport_state(), Some("STOPPED"));
    }

    #[test]
    fn gapless_next_track() {
        let mut inf = playing();
        assert_eq!(
            inf.event(
                secs(100.0),
                &vars(&[("NextAVTransportURI", "http://h/b.flac")])
            ),
            vec![Command::SetNextUri {
                uri: "http://h/b.flac".into(),
                metadata: None
            }]
        );
        inf.position(secs(179.0), &at_pos(179.0));
        assert_eq!(
            inf.event(
                secs(180.2),
                &vars(&[
                    ("CurrentTrackURI", "http://h/b.flac"),
                    ("CurrentTrackDuration", "0:04:00")
                ])
            ),
            vec![Command::NextTrack {
                uri: "http://h/b.flac".into()
            }]
        );
        // The new track's position starts over: no seek.
        assert_eq!(inf.position(secs(181.0), &at_pos(0.8)), vec![]);
    }

    #[test]
    fn a_track_change_seen_only_by_polling() {
        let mut inf = playing();
        inf.event(
            secs(1.0),
            &vars(&[("NextAVTransportURI", "http://h/b.flac")]),
        );
        let moved_on = Position {
            track_uri: Some("http://h/b.flac".into()),
            rel_time: Some(secs(2.0)),
            duration: Some(secs(240.0)),
        };
        assert_eq!(
            inf.position(secs(182.0), &moved_on),
            vec![Command::NextTrack {
                uri: "http://h/b.flac".into()
            }]
        );
        assert_eq!(inf.position(secs(183.0), &at_pos(3.0)), vec![]);
    }

    #[test]
    fn a_new_item_starts_over() {
        let mut inf = playing();
        inf.position(secs(50.0), &at_pos(50.0));
        let commands = inf.event(
            secs(51.0),
            &vars(&[
                ("AVTransportURI", "http://h/c.flac"),
                ("TransportState", "TRANSITIONING"),
            ]),
        );
        assert_eq!(
            commands,
            vec![Command::SetUri {
                uri: "http://h/c.flac".into(),
                metadata: None
            }]
        );
        assert_eq!(inf.position(secs(52.0), &at_pos(0.5)), vec![], "no seek");
    }
}
