//! Plays the stream an MPD output publishes, following the partition's state.
//!
//! MPD outputs that serve a stream publish it as the attributes `stream_uri` and
//! `stream_mime` (`docs/upstream/mpd-stream.md`). This library holds what every client
//! that plays such a stream needs, without an MPD library: the play rule, the choice
//! between the streams, the host placeholder `<MPD>`, and a GStreamer pipeline that
//! follows the rule ([`Player`]).
//!
//! The play rule (`docs/claude/mpd-design.md`, "The client side"):
//!
//! - `stop`: no pipeline;
//! - `play`: the pipeline runs;
//! - `pause`: a Snapcast stream keeps running (the server sends silence and every room
//!   stays joined); any other stream is torn down, because a paused HTTP connection
//!   would fill with old audio. It is built again on `play`.
//! - Another endpoint means a new pipeline. A Snapcast room that a controller moved to
//!   another stream is not another endpoint: `snapsrc` follows the move itself.
//!
//! Snapcast streams (`snapcast-tcp://`) need the `snapsrc` GStreamer plugin installed;
//! it is looked up at runtime through its URI handler, never linked.

mod player;

pub use player::{Error, Event, Player, RoomSettings, Settings, init, snapcast_supported};

/// The host of a `stream_uri` that the client replaces with the host it reached MPD at.
pub const HOST_PLACEHOLDER: &str = "<MPD>";

/// The `stream_mime` of a Snapcast stream (the URI scheme `snapcast-tcp`).
pub const SNAPCAST_MIME: &str = "audio/x-snapcast-tcp";

/// The URI scheme of a Snapcast stream.
pub const SNAPCAST_SCHEME: &str = "snapcast-tcp";

/// The partition's play state, as MPD's `status` reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayState {
    /// `state: stop`
    Stop,
    /// `state: play`
    Play,
    /// `state: pause`
    Pause,
}

/// A stream an output publishes (from `streams`, or the attributes in `outputs`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stream {
    /// `stream_uri`, still with the placeholder.
    pub uri: String,
    /// `stream_mime`, if published.
    pub mime: Option<String>,
    /// `outputenabled`: only an enabled output's stream is played.
    pub enabled: bool,
}

/// How an endpoint is played.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A Snapcast stream: `snapsrc`, in sync with every other room.
    Snapcast,
    /// Any other URI (MPD's httpd output: HTTP): GStreamer's own source and
    /// decoders, not in sync.
    Other,
}

/// What a client plays: a resolved URI and its kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    /// The URI, the placeholder replaced.
    pub uri: String,
    /// How it is played.
    pub kind: Kind,
}

impl Endpoint {
    /// An endpoint for `uri`, its kind taken from the scheme.
    pub fn new(uri: impl Into<String>) -> Self {
        let uri = uri.into();
        let kind = if scheme(&uri).eq_ignore_ascii_case(SNAPCAST_SCHEME) {
            Kind::Snapcast
        } else {
            Kind::Other
        };
        Self { uri, kind }
    }
}

fn scheme(uri: &str) -> &str {
    uri.split_once("://").map_or("", |(scheme, _)| scheme)
}

/// Replaces the placeholder `<MPD>` in `uri` with `mpd_host`, the host the client
/// used to reach MPD (`localhost` over a local socket). An IPv6 address is put in
/// brackets. A URI without the placeholder is returned as it is.
pub fn resolve(uri: &str, mpd_host: &str) -> String {
    let host = mpd_host.trim_start_matches('[').trim_end_matches(']');
    let host = if host.contains(':') {
        format!("[{host}]")
    } else {
        host.to_string()
    };
    uri.replacen(HOST_PLACEHOLDER, &host, 1)
}

/// Chooses the endpoint for a partition's streams, in this order:
///
/// 1. an enabled Snapcast stream (by `stream_mime`, or the scheme without one);
/// 2. any other enabled stream (httpd);
/// 3. `fallback`, a URI the user configured (stock MPD without `stream_*`
///    attributes; its host is taken as it is).
///
/// `None`: nothing to play.
pub fn choose(streams: &[Stream], mpd_host: &str, fallback: Option<&str>) -> Option<Endpoint> {
    choose_playable(streams, mpd_host, fallback, true)
}

/// [`choose`], but without Snapcast endpoints unless `snapcast` (whether `snapsrc`
/// is installed: [`snapcast_supported`]), so that a client without it plays an
/// httpd stream or `fallback` instead of failing on the Snapcast stream.
pub fn choose_playable(
    streams: &[Stream],
    mpd_host: &str,
    fallback: Option<&str>,
    snapcast: bool,
) -> Option<Endpoint> {
    let playable = |e: &Endpoint| snapcast || e.kind != Kind::Snapcast;
    let usable = || {
        streams
            .iter()
            .filter(|s| s.enabled && !s.uri.is_empty())
            .filter(|s| playable(&Endpoint::new(s.uri.as_str())))
    };
    let is_snapcast = |s: &Stream| match &s.mime {
        Some(mime) => mime.eq_ignore_ascii_case(SNAPCAST_MIME),
        None => scheme(&s.uri).eq_ignore_ascii_case(SNAPCAST_SCHEME),
    };
    usable()
        .find(|s| is_snapcast(s))
        .or_else(|| usable().next())
        .map(|s| Endpoint::new(resolve(&s.uri, mpd_host)))
        .or_else(|| {
            fallback
                .filter(|uri| !uri.is_empty())
                .map(|uri| Endpoint::new(resolve(uri, mpd_host)))
                .filter(playable)
        })
}

/// The play rule: what should play in `state` with `endpoint` available.
pub fn wanted(state: PlayState, endpoint: Option<&Endpoint>) -> Option<&Endpoint> {
    match state {
        PlayState::Stop => None,
        PlayState::Play => endpoint,
        PlayState::Pause => endpoint.filter(|e| e.kind == Kind::Snapcast),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stream(uri: &str, mime: Option<&str>, enabled: bool) -> Stream {
        Stream {
            uri: uri.into(),
            mime: mime.map(Into::into),
            enabled,
        }
    }

    #[test]
    fn resolve_replaces_the_placeholder() {
        assert_eq!(
            resolve("http://<MPD>:8000/", "musicbox"),
            "http://musicbox:8000/"
        );
        assert_eq!(
            resolve("snapcast-tcp://<MPD>:1704/", "192.168.1.2"),
            "snapcast-tcp://192.168.1.2:1704/"
        );
        assert_eq!(resolve("http://<MPD>:8000/", "::1"), "http://[::1]:8000/");
        assert_eq!(resolve("http://<MPD>:8000/", "[::1]"), "http://[::1]:8000/");
        assert_eq!(
            resolve("http://192.168.1.2:8000/", "musicbox"),
            "http://192.168.1.2:8000/"
        );
    }

    #[test]
    fn choose_prefers_snapcast() {
        let streams = [
            stream("http://<MPD>:8000/", Some("audio/mpeg"), true),
            stream("snapcast-tcp://<MPD>:1704/", Some(SNAPCAST_MIME), true),
        ];
        let e = choose(&streams, "h", None).unwrap();
        assert_eq!(e.uri, "snapcast-tcp://h:1704/");
        assert_eq!(e.kind, Kind::Snapcast);
    }

    #[test]
    fn choose_skips_disabled_and_empty() {
        let streams = [
            stream("snapcast-tcp://<MPD>:1704/", Some(SNAPCAST_MIME), false),
            stream("", Some("audio/mpeg"), true),
            stream("http://<MPD>:8000/", Some("audio/mpeg"), true),
        ];
        let e = choose(&streams, "h", None).unwrap();
        assert_eq!(e, Endpoint::new("http://h:8000/"));
        assert_eq!(e.kind, Kind::Other);
    }

    #[test]
    fn choose_playable_skips_snapcast_without_snapsrc() {
        let streams = [
            stream("snapcast-tcp://<MPD>:1704/", Some(SNAPCAST_MIME), true),
            stream("http://<MPD>:8000/", Some("audio/mpeg"), true),
        ];
        let e = choose_playable(&streams, "h", None, false).unwrap();
        assert_eq!(e, Endpoint::new("http://h:8000/"));
        let snapcast_only = [stream("snapcast-tcp://<MPD>:1704/", None, true)];
        assert_eq!(choose_playable(&snapcast_only, "h", None, false), None);
        assert_eq!(
            choose_playable(&snapcast_only, "h", Some("http://<MPD>:8000/"), false),
            Some(Endpoint::new("http://h:8000/"))
        );
        assert_eq!(
            choose_playable(&[], "h", Some("snapcast-tcp://<MPD>:1704/"), false),
            None
        );
        assert_eq!(
            choose_playable(&snapcast_only, "h", None, true),
            Some(Endpoint::new("snapcast-tcp://h:1704/"))
        );
    }

    #[test]
    fn choose_by_scheme_without_mime() {
        let streams = [
            stream("http://<MPD>:8000/", None, true),
            stream("snapcast-tcp://<MPD>:1704/", None, true),
        ];
        assert_eq!(choose(&streams, "h", None).unwrap().kind, Kind::Snapcast);
    }

    #[test]
    fn choose_falls_back() {
        assert_eq!(choose(&[], "h", None), None);
        assert_eq!(choose(&[], "h", Some("")), None);
        assert_eq!(
            choose(&[], "h", Some("http://radio:8000/mpd")),
            Some(Endpoint::new("http://radio:8000/mpd"))
        );
        let disabled = [stream("http://<MPD>:8000/", None, false)];
        assert_eq!(
            choose(&disabled, "h", Some("http://<MPD>:8001/")),
            Some(Endpoint::new("http://h:8001/"))
        );
    }

    #[test]
    fn the_play_rule() {
        let snap = Endpoint::new("snapcast-tcp://h:1704/");
        let http = Endpoint::new("http://h:8000/");
        assert_eq!(wanted(PlayState::Stop, Some(&snap)), None);
        assert_eq!(wanted(PlayState::Play, Some(&snap)), Some(&snap));
        assert_eq!(wanted(PlayState::Play, Some(&http)), Some(&http));
        assert_eq!(wanted(PlayState::Pause, Some(&snap)), Some(&snap));
        assert_eq!(wanted(PlayState::Pause, Some(&http)), None);
        assert_eq!(wanted(PlayState::Play, None), None);
    }
}
