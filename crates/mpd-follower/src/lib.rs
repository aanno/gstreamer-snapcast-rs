//! `mpd-follower`: a room that plays whenever an MPD partition plays.
//!
//! It watches one partition (MPD's `idle`), reads the streams its outputs publish
//! (`streams`, or the `stream_*` attributes in `outputs`; `docs/upstream/mpd-stream.md`)
//! and plays the partition's stream with [`mpd_stream_player`]: Snapcast in sync with
//! the other rooms, httpd without. It follows the partition's state, whoever pressed
//! play. Design: `docs/claude/mpd-design.md`, "The client side".

use std::path::PathBuf;
use std::time::Duration;

use mpd_client::client::{CommandError, ConnectionEvent, Subsystem};
use mpd_client::protocol::command::Command as RawCommand;
use mpd_client::{Client, commands, responses};
use mpd_stream_player::{Event, PlayState, Player, Settings, Stream, choose};
use tokio::net::{TcpStream, UnixStream};
use tokio::sync::mpsc;
use tokio::time::{Instant, sleep, sleep_until};
use tracing::{debug, info, warn};

/// The version, for `--version`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// MPD's `ACK` code for an unknown command (`src/protocol/Ack.hxx`).
const ACK_ERROR_UNKNOWN: u64 = 5;

/// MPD's `ACK` code for something that doesn't exist (a partition).
const ACK_ERROR_NO_EXIST: u64 = 50;

/// The longest wait between two tries (connecting to MPD, starting a pipeline).
const MAX_BACKOFF: Duration = Duration::from_secs(30);

/// Where MPD listens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MpdAddress {
    /// TCP: a host name or address, and the port.
    Tcp {
        /// The host, as given (it also replaces the placeholder `<MPD>`).
        host: String,
        /// The port.
        port: u16,
    },
    /// A local socket.
    Unix(PathBuf),
}

impl MpdAddress {
    /// Parses MPD's usual `MPD_HOST` form: a host name, an IPv4 or IPv6 address (in
    /// brackets with a port), or an absolute path to a local socket; with an optional
    /// `password@` in front. The port: `host:port`, `[v6]:port`, else `default_port`.
    pub fn parse(value: &str, default_port: u16) -> Result<(Self, Option<String>), String> {
        let (password, rest) = match value.rsplit_once('@') {
            Some((password, rest)) if !password.is_empty() => (Some(password.to_string()), rest),
            _ => (None, value),
        };
        if rest.starts_with('/') || rest.starts_with('~') {
            let path = match rest.strip_prefix("~/") {
                Some(tail) => std::env::var_os("HOME")
                    .map(|home| PathBuf::from(home).join(tail))
                    .ok_or("~ in the MPD address, but no HOME")?,
                None => PathBuf::from(rest),
            };
            return Ok((Self::Unix(path), password));
        }
        let port_of = |p: &str| {
            p.parse::<u16>()
                .map_err(|_| format!("not a port in the MPD address {value:?}: {p:?}"))
        };
        let (host, port) = if let Some(v6) = rest.strip_prefix('[') {
            let (host, tail) = v6
                .split_once(']')
                .ok_or_else(|| format!("no ']' in the MPD address {value:?}"))?;
            let port = match tail.strip_prefix(':') {
                Some(p) => port_of(p)?,
                None if tail.is_empty() => default_port,
                None => return Err(format!("unexpected {tail:?} in the MPD address {value:?}")),
            };
            (host.to_string(), port)
        } else if rest.matches(':').count() == 1 {
            let (host, p) = rest.split_once(':').unwrap_or((rest, ""));
            (host.to_string(), port_of(p)?)
        } else {
            // A bare IPv6 address or a host name.
            (rest.to_string(), default_port)
        };
        if host.is_empty() {
            return Err(format!("no host in the MPD address {value:?}"));
        }
        Ok((Self::Tcp { host, port }, password))
    }

    /// The host that replaces the placeholder `<MPD>`: the host the follower reached
    /// MPD at, `localhost` over a local socket.
    pub fn placeholder_host(&self) -> &str {
        match self {
            Self::Tcp { host, .. } => host,
            Self::Unix(_) => "localhost",
        }
    }
}

impl std::fmt::Display for MpdAddress {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Tcp { host, port } if host.contains(':') => write!(f, "[{host}]:{port}"),
            Self::Tcp { host, port } => write!(f, "{host}:{port}"),
            Self::Unix(path) => write!(f, "{}", path.display()),
        }
    }
}

/// The follower's configuration.
#[derive(Clone, Debug)]
pub struct Config {
    /// Where MPD listens.
    pub mpd: MpdAddress,
    /// MPD's password, if it needs one.
    pub password: Option<String>,
    /// The partition to follow; `None`: the connection's (`default`).
    pub partition: Option<String>,
    /// What to play when MPD publishes no stream (stock MPD with httpd).
    pub fallback_url: Option<String>,
    /// The player's settings (the room, the sink).
    pub settings: Settings,
}

/// The fields of one entry of `streams`, or of one output of `outputs`.
#[derive(Debug, Default)]
struct Entry {
    partition: Option<String>,
    stream: Stream,
}

/// Parses the response of `streams`: one entry per output that publishes a
/// `stream_uri`, with its partition.
pub fn parse_streams<'a>(
    fields: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Vec<(Option<String>, Stream)> {
    parse_entries(fields, |entry, key, value| match key {
        "partition" => entry.partition = Some(value.to_string()),
        "stream_uri" => entry.stream.uri = value.to_string(),
        "stream_mime" => entry.stream.mime = Some(value.to_string()),
        _ => {}
    })
    .into_iter()
    .filter(|e| !e.stream.uri.is_empty())
    .map(|e| (e.partition, e.stream))
    .collect()
}

/// Parses the response of `outputs`: the streams in the `attribute: stream_*=...`
/// lines of the connection's partition. Outputs without `stream_uri` are left out.
pub fn parse_outputs<'a>(fields: impl IntoIterator<Item = (&'a str, &'a str)>) -> Vec<Stream> {
    parse_entries(fields, |entry, key, value| {
        if key != "attribute" {
            return;
        }
        match value.split_once('=') {
            Some(("stream_uri", uri)) => entry.stream.uri = uri.to_string(),
            Some(("stream_mime", mime)) => entry.stream.mime = Some(mime.to_string()),
            _ => {}
        }
    })
    .into_iter()
    .filter(|e| !e.stream.uri.is_empty())
    .map(|e| e.stream)
    .collect()
}

/// Splits a response into entries at each `outputid` and lets `field` fill them;
/// `outputenabled` is read here for both commands.
fn parse_entries<'a>(
    fields: impl IntoIterator<Item = (&'a str, &'a str)>,
    mut field: impl FnMut(&mut Entry, &str, &str),
) -> Vec<Entry> {
    let mut entries: Vec<Entry> = Vec::new();
    for (key, value) in fields {
        if key == "outputid" {
            entries.push(Entry::default());
            continue;
        }
        let Some(entry) = entries.last_mut() else {
            continue;
        };
        if key == "outputenabled" {
            entry.stream.enabled = value == "1";
        } else {
            field(entry, key, value);
        }
    }
    entries
}

/// Doubling waits up to [`MAX_BACKOFF`].
struct Backoff(Duration);

impl Backoff {
    const FIRST: Duration = Duration::from_secs(1);

    fn new() -> Self {
        Self(Self::FIRST)
    }

    fn next(&mut self) -> Duration {
        let now = self.0;
        self.0 = (self.0 * 2).min(MAX_BACKOFF);
        now
    }

    fn reset(&mut self) {
        self.0 = Self::FIRST;
    }
}

/// Follows the partition until the future is dropped (which stops the pipeline).
/// Connects again whenever the connection to MPD is lost.
pub async fn run(config: Config) {
    let (tx, mut events) = mpsc::unbounded_channel();
    let mut player = Player::new(config.settings.clone(), move |e| {
        let _ = tx.send(e);
    });
    let mut backoff = Backoff::new();
    loop {
        match session(&config, &mut player, &mut events, &mut backoff).await {
            Ok(()) => info!("MPD closed the connection"),
            Err(e) => warn!("{e}"),
        }
        player.stop();
        let delay = backoff.next();
        info!("connecting to MPD {} again in {delay:?}", config.mpd);
        sleep(delay).await;
    }
}

/// The state of one connection to MPD.
struct Session<'a> {
    config: &'a Config,
    client: Client,
    player: &'a mut Player,
    /// `false` once MPD said it doesn't know `streams` (stock MPD).
    has_streams: bool,
    /// When to build a pipeline that ended again, and the wait after that.
    retry: Option<Instant>,
    retry_backoff: Backoff,
}

async fn session(
    config: &Config,
    player: &mut Player,
    events: &mut mpsc::UnboundedReceiver<Event>,
    backoff: &mut Backoff,
) -> Result<(), String> {
    let (client, mut changes) = connect(config).await?;
    backoff.reset();
    info!("connected to MPD {}", config.mpd);
    if let Some(partition) = &config.partition {
        // A partition that doesn't exist yet: wait for MPD's `idle partition`
        // (newpartition notifies every client) and try again.
        loop {
            match client
                .raw_command(RawCommand::new("partition").argument(partition.as_str()))
                .await
            {
                Ok(_) => break,
                Err(CommandError::ErrorResponse { error, .. })
                    if error.code == ACK_ERROR_NO_EXIST =>
                {
                    info!("partition {partition} doesn't exist; waiting for it");
                    loop {
                        match changes.next().await {
                            Some(ConnectionEvent::SubsystemChange(Subsystem::Partition)) => break,
                            Some(ConnectionEvent::SubsystemChange(_)) => {}
                            Some(ConnectionEvent::ConnectionClosed(e)) => {
                                return Err(format!("connection to MPD lost: {e}"));
                            }
                            None => return Ok(()),
                        }
                    }
                }
                Err(e) => return Err(format!("partition {partition}: {e}")),
            }
        }
    }
    let mut session = Session {
        config,
        client,
        player,
        has_streams: true,
        retry: None,
        retry_backoff: Backoff::new(),
    };
    session.reconcile().await?;
    loop {
        let retry = session.retry;
        tokio::select! {
            change = changes.next() => match change {
                Some(ConnectionEvent::SubsystemChange(
                    Subsystem::Player | Subsystem::Output | Subsystem::Partition,
                )) => session.reconcile().await?,
                Some(ConnectionEvent::SubsystemChange(_)) => {}
                Some(ConnectionEvent::ConnectionClosed(e)) => {
                    return Err(format!("connection to MPD lost: {e}"));
                }
                None => return Ok(()),
            },
            Some(event) = events.recv() => session.on_player_event(event),
            () = sleep_until(retry.unwrap_or_else(Instant::now)), if retry.is_some() => {
                session.retry = None;
                info!("starting the pipeline again");
                if let Err(e) = session.player.restart() {
                    warn!("{e}");
                    session.schedule_retry();
                }
            }
        }
    }
}

async fn connect(config: &Config) -> Result<mpd_client::client::Connection, String> {
    let password = config.password.as_deref();
    let failed = |e: &dyn std::fmt::Display| format!("connecting to MPD {}: {e}", config.mpd);
    match &config.mpd {
        MpdAddress::Tcp { host, port } => {
            let io = TcpStream::connect((host.as_str(), *port))
                .await
                .map_err(|e| failed(&e))?;
            Client::connect_with_password_opt(io, password).await
        }
        MpdAddress::Unix(path) => {
            let io = UnixStream::connect(path).await.map_err(|e| failed(&e))?;
            Client::connect_with_password_opt(io, password).await
        }
    }
    .map_err(|e| failed(&format!("{e:?}")))
}

impl Session<'_> {
    /// Reads the partition's state and streams, and applies the play rule.
    async fn reconcile(&mut self) -> Result<(), String> {
        let status = self
            .client
            .command(commands::Status)
            .await
            .map_err(|e| format!("status: {e}"))?;
        let state = match status.state {
            responses::PlayState::Stopped => PlayState::Stop,
            responses::PlayState::Playing => PlayState::Play,
            responses::PlayState::Paused => PlayState::Pause,
        };
        let partition = status.partition.unwrap_or_else(|| "default".into());
        let streams = self
            .streams(&partition)
            .await
            .map_err(|e| format!("reading the streams: {e}"))?;
        let endpoint = choose(
            &streams,
            self.config.mpd.placeholder_host(),
            self.config.fallback_url.as_deref(),
        );
        debug!(?state, %partition, ?streams, ?endpoint, "reconcile");
        let before = (self.player.generation(), self.player.endpoint().cloned());
        let result = self.player.update(state, endpoint.as_ref());
        let after = (self.player.generation(), self.player.endpoint().cloned());
        if before != after {
            // A new pipeline or none: a pending retry was for the old one.
            self.retry = None;
            self.retry_backoff.reset();
            match &after.1 {
                Some(e) => info!("partition {partition} {state:?}: playing {}", e.uri),
                None => info!("partition {partition} {state:?}: nothing to play"),
            }
        }
        if let Err(e) = result {
            warn!("{e}");
            self.schedule_retry();
        }
        Ok(())
    }

    /// The streams of `partition`: from `streams`, or from `outputs` on a server
    /// without it.
    async fn streams(&mut self, partition: &str) -> Result<Vec<Stream>, CommandError> {
        if self.has_streams {
            match self.client.raw_command(RawCommand::new("streams")).await {
                Ok(frame) => {
                    return Ok(parse_streams(frame.fields())
                        .into_iter()
                        .filter(|(p, _)| p.as_deref().unwrap_or("default") == partition)
                        .map(|(_, s)| s)
                        .collect());
                }
                Err(CommandError::ErrorResponse { error, .. })
                    if error.code == ACK_ERROR_UNKNOWN =>
                {
                    info!("MPD has no \"streams\" command; reading the outputs' attributes");
                    self.has_streams = false;
                }
                Err(e) => return Err(e),
            }
        }
        let frame = self.client.raw_command(RawCommand::new("outputs")).await?;
        Ok(parse_outputs(frame.fields()))
    }

    fn on_player_event(&mut self, event: Event) {
        if event.generation() != self.player.generation() {
            return;
        }
        match event {
            Event::Playing { endpoint, .. } => {
                info!("playing {}", endpoint.uri);
                self.retry_backoff.reset();
            }
            Event::Ended {
                endpoint, error, ..
            } => {
                match error {
                    Some(e) => warn!("{}: {e}", endpoint.uri),
                    None => info!("{}: the stream ended", endpoint.uri),
                }
                self.schedule_retry();
            }
            Event::Session { details, .. } => info!("snapcast session: {details}"),
        }
    }

    fn schedule_retry(&mut self) {
        let delay = self.retry_backoff.next();
        info!("trying again in {delay:?}");
        self.retry = Some(Instant::now() + delay);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_streams() {
        let fields = [
            ("outputid", "0"),
            ("outputname", "HTTP"),
            ("partition", "default"),
            ("outputenabled", "1"),
            ("stream_mime", "audio/wav"),
            ("stream_uri", "http://<MPD>:8000/"),
            ("outputid", "3"),
            ("outputname", "Snapcast"),
            ("partition", "kitchen"),
            ("outputenabled", "0"),
            ("stream_mime", "audio/x-snapcast-tcp"),
            ("stream_uri", "snapcast-tcp://<MPD>:1704/"),
        ];
        let streams = parse_streams(fields);
        assert_eq!(streams.len(), 2);
        assert_eq!(streams[0].0.as_deref(), Some("default"));
        assert_eq!(streams[0].1.uri, "http://<MPD>:8000/");
        assert_eq!(streams[0].1.mime.as_deref(), Some("audio/wav"));
        assert!(streams[0].1.enabled);
        assert_eq!(streams[1].0.as_deref(), Some("kitchen"));
        assert!(!streams[1].1.enabled);
    }

    #[test]
    fn parses_outputs_attributes() {
        let fields = [
            ("outputid", "0"),
            ("outputname", "ALSA"),
            ("plugin", "alsa"),
            ("outputenabled", "1"),
            ("attribute", "dop=0"),
            ("outputid", "1"),
            ("outputname", "HTTP"),
            ("plugin", "httpd"),
            ("outputenabled", "1"),
            ("attribute", "stream_mime=audio/mpeg"),
            ("attribute", "stream_uri=http://<MPD>:8000/a=b"),
        ];
        let streams = parse_outputs(fields);
        assert_eq!(streams.len(), 1);
        assert_eq!(streams[0].uri, "http://<MPD>:8000/a=b");
        assert_eq!(streams[0].mime.as_deref(), Some("audio/mpeg"));
        assert!(streams[0].enabled);
    }

    #[test]
    fn parses_mpd_addresses() {
        let tcp = |host: &str, port| MpdAddress::Tcp {
            host: host.into(),
            port,
        };
        assert_eq!(
            MpdAddress::parse("musicbox", 6600),
            Ok((tcp("musicbox", 6600), None))
        );
        assert_eq!(
            MpdAddress::parse("secret@musicbox:6601", 6600),
            Ok((tcp("musicbox", 6601), Some("secret".into())))
        );
        assert_eq!(MpdAddress::parse("::1", 6600), Ok((tcp("::1", 6600), None)));
        assert_eq!(
            MpdAddress::parse("[::1]:6601", 6600),
            Ok((tcp("::1", 6601), None))
        );
        assert_eq!(
            MpdAddress::parse("/run/mpd/socket", 6600),
            Ok((MpdAddress::Unix("/run/mpd/socket".into()), None))
        );
        assert!(MpdAddress::parse("musicbox:x", 6600).is_err());
        assert!(MpdAddress::parse("[::1", 6600).is_err());
        assert_eq!(tcp("::1", 6600).placeholder_host(), "::1");
        assert_eq!(
            MpdAddress::Unix("/s".into()).placeholder_host(),
            "localhost"
        );
        assert_eq!(tcp("::1", 6600).to_string(), "[::1]:6600");
    }
}
