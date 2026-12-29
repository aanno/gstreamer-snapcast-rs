//! The pipeline that follows the play rule.

use std::fmt;
use std::sync::Arc;

use gst::prelude::*;

use crate::{Endpoint, Kind, PlayState, SNAPCAST_SCHEME, wanted};

/// How this client appears as a Snapcast room. Applied to `snapsrc` by property name,
/// so an older `snapsrc` without one of them still plays.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomSettings {
    /// `host-id`: the room's identity towards the Snapcast server. `None`: the MAC
    /// address, which several clients on one host share.
    pub host_id: Option<String>,
    /// `display-name`: the name a controller shows, set only if the server has none
    /// yet, and only when the URI names a stream.
    pub display_name: Option<String>,
    /// `client-name`: the client software, as the server reports it.
    pub client_name: String,
    /// `latency-ms`: extra local output latency to compensate.
    pub latency_ms: i32,
}

impl Default for RoomSettings {
    fn default() -> Self {
        Self {
            host_id: None,
            display_name: None,
            client_name: "mpd-stream-player".into(),
            latency_ms: 0,
        }
    }
}

/// The player's settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// The room, for Snapcast streams.
    pub room: RoomSettings,
    /// The audio sink as a `gst-launch` description, e.g. `autoaudiosink` or
    /// `pulsesink`.
    pub sink: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            room: RoomSettings::default(),
            sink: "autoaudiosink".into(),
        }
    }
}

/// What a pipeline reports. Every event carries the pipeline's generation: events of a
/// pipeline that was replaced in the meantime can arrive late, and the application
/// compares the generation with [`Player::generation`] before acting.
#[derive(Clone, Debug)]
pub enum Event {
    /// The pipeline reached `PLAYING`.
    Playing {
        /// The pipeline's generation.
        generation: u64,
        /// What it plays.
        endpoint: Endpoint,
    },
    /// The pipeline ended by itself: the server closed the stream (end of stream) or
    /// an error. The player keeps the dead pipeline until [`Player::restart`] or the
    /// next change, so the application decides when to try again.
    Ended {
        /// The pipeline's generation.
        generation: u64,
        /// What it played.
        endpoint: Endpoint,
        /// The error, or `None` at the end of the stream.
        error: Option<String>,
    },
    /// A `snapcast-session` message from `snapsrc` (the stream it plays, the title,
    /// the state of the session), as text, for a log or a display.
    Session {
        /// The pipeline's generation.
        generation: u64,
        /// The message's structure, serialized.
        details: String,
    },
}

impl Event {
    /// The generation of the pipeline that sent this event.
    pub fn generation(&self) -> u64 {
        match self {
            Event::Playing { generation, .. }
            | Event::Ended { generation, .. }
            | Event::Session { generation, .. } => *generation,
        }
    }
}

/// An error building or starting a pipeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

/// Initializes GStreamer, as [`Player::new`] needs; for clients that don't use
/// GStreamer themselves. Calling it again (or after `gst::init()`) is fine.
pub fn init() -> Result<(), Error> {
    gst::init().map_err(|e| Error(format!("initializing GStreamer: {e}")))
}

/// Whether GStreamer can play Snapcast streams: an installed source handles
/// `snapcast-tcp://` URIs (`snapsrc`), as `playbin` would pick it. GStreamer must
/// be initialized ([`init`]).
pub fn snapcast_supported() -> bool {
    gst::Element::make_from_uri(
        gst::URIType::Src,
        &format!("{SNAPCAST_SCHEME}://localhost/default"),
        None,
    )
    .is_ok()
}

struct Running {
    endpoint: Endpoint,
    pipeline: gst::Element,
}

/// Plays an endpoint as the play rule says ([`wanted`]): call [`Player::update`] with
/// the partition's state and its endpoint whenever either may have changed. Events
/// arrive through the callback given to [`Player::new`], on a GStreamer thread.
pub struct Player {
    settings: Settings,
    on_event: Arc<dyn Fn(Event) + Send + Sync>,
    running: Option<Running>,
    generation: u64,
}

impl Player {
    /// A player that plays nothing yet. GStreamer must be initialized ([`init`]).
    pub fn new(settings: Settings, on_event: impl Fn(Event) + Send + Sync + 'static) -> Self {
        Self {
            settings,
            on_event: Arc::new(on_event),
            running: None,
            generation: 0,
        }
    }

    /// Applies the play rule: starts, replaces or stops the pipeline. Does nothing if
    /// the wanted endpoint already plays (also after it ended: that is
    /// [`Player::restart`]'s job).
    pub fn update(&mut self, state: PlayState, endpoint: Option<&Endpoint>) -> Result<(), Error> {
        let want = wanted(state, endpoint);
        if self.endpoint() == want {
            return Ok(());
        }
        self.stop();
        match want {
            Some(endpoint) => self.start(endpoint.clone()),
            None => Ok(()),
        }
    }

    /// Builds the current endpoint's pipeline again (after [`Event::Ended`]).
    pub fn restart(&mut self) -> Result<(), Error> {
        match self.running.as_ref().map(|r| r.endpoint.clone()) {
            Some(endpoint) => {
                self.stop();
                self.start(endpoint)
            }
            None => Ok(()),
        }
    }

    /// Tears the pipeline down. Its events still on their way get a generation that
    /// is no longer current.
    pub fn stop(&mut self) {
        if let Some(running) = self.running.take() {
            self.generation += 1;
            if let Some(bus) = running.pipeline.bus() {
                bus.unset_sync_handler();
            }
            // Failing to reach NULL leaves nothing to clean up that dropping doesn't.
            let _ = running.pipeline.set_state(gst::State::Null);
        }
    }

    /// The endpoint of the current pipeline, if there is one.
    pub fn endpoint(&self) -> Option<&Endpoint> {
        self.running.as_ref().map(|r| &r.endpoint)
    }

    /// The current generation: it changes whenever a pipeline starts or stops, so
    /// events of an earlier pipeline don't match it. 0 before the first one.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// The current pipeline (a `playbin`), e.g. for its `volume`.
    pub fn pipeline(&self) -> Option<&gst::Element> {
        self.running.as_ref().map(|r| &r.pipeline)
    }

    fn start(&mut self, endpoint: Endpoint) -> Result<(), Error> {
        self.generation += 1;
        let generation = self.generation;
        let pipeline = self.build(&endpoint, generation)?;
        self.running = Some(Running {
            endpoint: endpoint.clone(),
            pipeline: pipeline.clone(),
        });
        if let Err(e) = pipeline.set_state(gst::State::Playing) {
            self.stop();
            return Err(Error(format!("{}: {e}", endpoint.uri)));
        }
        Ok(())
    }

    fn build(&self, endpoint: &Endpoint, generation: u64) -> Result<gst::Element, Error> {
        let err = |e: &dyn fmt::Display| Error(format!("{}: {e}", endpoint.uri));
        // playbin picks the source by the URI's scheme: snapsrc for snapcast-tcp (an
        // installed plugin), souphttpsrc for http, and decodes what it gets.
        let playbin = gst::ElementFactory::make("playbin")
            .property("uri", &endpoint.uri)
            .build()
            .map_err(|e| err(&e))?;
        playbin.set_property_from_str("flags", "audio");
        let sink = gst::parse::bin_from_description(&self.settings.sink, true)
            .map_err(|e| err(&format!("sink {:?}: {e}", self.settings.sink)))?;
        playbin.set_property("audio-sink", &sink);

        if endpoint.kind == Kind::Snapcast {
            let room = self.settings.room.clone();
            playbin.connect("source-setup", false, move |args| {
                if let Ok(source) = args[1].get::<gst::Element>() {
                    configure_room(&source, &room);
                }
                None
            });
        }

        let bus = playbin.bus().ok_or_else(|| err(&"playbin has no bus"))?;
        let on_event = Arc::clone(&self.on_event);
        let endpoint = endpoint.clone();
        let weak = playbin.downgrade();
        bus.set_sync_handler(move |_, msg| {
            if let Some(event) = translate(msg, &weak, generation, &endpoint) {
                on_event(event);
            }
            gst::BusSyncReply::Drop
        });
        Ok(playbin)
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Sets the room's properties on `snapsrc`, each only if the element has it.
fn configure_room(source: &gst::Element, room: &RoomSettings) {
    let latency = room.latency_ms.to_string();
    let values = [
        ("host-id", room.host_id.as_deref()),
        ("display-name", room.display_name.as_deref()),
        ("client-name", Some(room.client_name.as_str())),
        ("latency-ms", Some(latency.as_str())),
        // The player follows the partition's state; it never acts on the group.
        // With session control, snapsrc takes the pipeline's start (PAUSED →
        // PLAYING) as the user's Play and resumes the stream, so a client that
        // joins a paused partition would resume MPD.
        ("session-control", Some("false")),
    ];
    for (name, value) in values {
        if let Some(value) = value
            && source.find_property(name).is_some()
        {
            source.set_property_from_str(name, value);
        }
    }
}

fn translate(
    msg: &gst::Message,
    playbin: &gst::glib::WeakRef<gst::Element>,
    generation: u64,
    endpoint: &Endpoint,
) -> Option<Event> {
    use gst::MessageView;
    let ended = |error| Event::Ended {
        generation,
        endpoint: endpoint.clone(),
        error,
    };
    match msg.view() {
        MessageView::StateChanged(s)
            if s.current() == gst::State::Playing
                && s.old() != gst::State::Playing
                && playbin
                    .upgrade()
                    .is_some_and(|p| msg.src() == Some(p.upcast_ref())) =>
        {
            Some(Event::Playing {
                generation,
                endpoint: endpoint.clone(),
            })
        }
        MessageView::Eos(_) => Some(ended(None)),
        MessageView::Error(e) => Some(ended(Some(match e.debug() {
            Some(debug) => format!("{} ({debug})", e.error()),
            None => e.error().to_string(),
        }))),
        MessageView::Element(e) => e
            .structure()
            .filter(|s| s.name() == "snapcast-session")
            .map(|s| Event::Session {
                generation,
                details: s.to_string(),
            }),
        _ => None,
    }
}
