//! `mpd-partition`: a connection to one MPD partition.
//!
//! What `mpd-follower` and the shared server daemon's MPD bridge both need: MPD's
//! address in the usual `MPD_HOST` form, connecting (TCP or a local socket),
//! joining a partition or waiting until it exists, the streams the outputs publish
//! (`streams`, or the `stream_*` attributes in `outputs`;
//! `docs/upstream/mpd-stream.md`), and a backoff for reconnecting. Built on
//! [`mpd_client`]. Design: `docs/claude/mpd-design.md`.
//!
//! MIT OR Apache-2.0, like `mpd-stream-player`: it depends on no GPL crate.

use std::path::PathBuf;
use std::time::Duration;

use mpd_client::Client;
use mpd_client::client::{CommandError, Connection, ConnectionEvent, ConnectionEvents, Subsystem};
use mpd_client::protocol::command::Command as RawCommand;
use tokio::net::{TcpStream, UnixStream};
use tracing::info;

/// MPD's `ACK` code for an unknown command (`src/protocol/Ack.hxx`).
pub const ACK_ERROR_UNKNOWN: u64 = 5;

/// MPD's `ACK` code for something that doesn't exist (a partition).
pub const ACK_ERROR_NO_EXIST: u64 = 50;

/// MPD's default port.
pub const DEFAULT_PORT: u16 = 6600;

/// The longest wait of a [`Backoff`].
pub const MAX_BACKOFF: Duration = Duration::from_secs(30);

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

    /// The host that replaces the placeholder `<MPD>`: the host MPD was reached
    /// at, `localhost` over a local socket.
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

/// Connects to MPD at `address` (with `password`, if it needs one).
pub async fn connect(address: &MpdAddress, password: Option<&str>) -> Result<Connection, String> {
    let failed = |e: &dyn std::fmt::Display| format!("connecting to MPD {address}: {e}");
    match address {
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

/// Switches the connection to `partition`. One that doesn't exist yet is waited
/// for: MPD's `idle partition` (`newpartition` notifies every client), then the
/// switch is tried again. `Ok(false)`: MPD closed the connection meanwhile.
/// MPD's idle follows the switch (the events are then the partition's).
pub async fn join(
    client: &Client,
    events: &mut ConnectionEvents,
    partition: &str,
) -> Result<bool, String> {
    loop {
        match client
            .raw_command(RawCommand::new("partition").argument(partition))
            .await
        {
            Ok(_) => return Ok(true),
            Err(CommandError::ErrorResponse { error, .. }) if error.code == ACK_ERROR_NO_EXIST => {
                info!("partition {partition} doesn't exist; waiting for it");
                loop {
                    match events.next().await {
                        Some(ConnectionEvent::SubsystemChange(Subsystem::Partition)) => break,
                        Some(ConnectionEvent::SubsystemChange(_)) => {}
                        Some(ConnectionEvent::ConnectionClosed(e)) => {
                            return Err(format!("connection to MPD lost: {e}"));
                        }
                        None => return Ok(false),
                    }
                }
            }
            Err(e) => return Err(format!("partition {partition}: {e}")),
        }
    }
}

/// One entry of `streams`, or one output of `outputs` with a `stream_uri`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StreamEntry {
    /// The output's name (`outputname`).
    pub output_name: String,
    /// Its partition; `None` from `outputs` (the connection's partition).
    pub partition: Option<String>,
    /// `outputenabled`.
    pub enabled: bool,
    /// `stream_uri`, still with the placeholder `<MPD>` if MPD published one.
    pub uri: String,
    /// `stream_mime`.
    pub mime: Option<String>,
}

/// Parses the response of `streams`: one entry per output that publishes a
/// `stream_uri`, with its partition.
pub fn parse_streams<'a>(fields: impl IntoIterator<Item = (&'a str, &'a str)>) -> Vec<StreamEntry> {
    parse_entries(fields, |entry, key, value| match key {
        "partition" => entry.partition = Some(value.to_string()),
        "stream_uri" => entry.uri = value.to_string(),
        "stream_mime" => entry.mime = Some(value.to_string()),
        _ => {}
    })
}

/// Parses the response of `outputs`: the streams in the `attribute: stream_*=...`
/// lines of the connection's partition. Outputs without `stream_uri` are left out.
pub fn parse_outputs<'a>(fields: impl IntoIterator<Item = (&'a str, &'a str)>) -> Vec<StreamEntry> {
    parse_entries(fields, |entry, key, value| {
        if key != "attribute" {
            return;
        }
        match value.split_once('=') {
            Some(("stream_uri", uri)) => entry.uri = uri.to_string(),
            Some(("stream_mime", mime)) => entry.mime = Some(mime.to_string()),
            _ => {}
        }
    })
}

/// Splits a response into entries at each `outputid` and lets `field` fill them;
/// `outputname` and `outputenabled` are read here for both commands. Entries
/// without `stream_uri` are left out.
fn parse_entries<'a>(
    fields: impl IntoIterator<Item = (&'a str, &'a str)>,
    mut field: impl FnMut(&mut StreamEntry, &str, &str),
) -> Vec<StreamEntry> {
    let mut entries: Vec<StreamEntry> = Vec::new();
    for (key, value) in fields {
        if key == "outputid" {
            entries.push(StreamEntry::default());
            continue;
        }
        let Some(entry) = entries.last_mut() else {
            continue;
        };
        match key {
            "outputname" => entry.output_name = value.to_string(),
            "outputenabled" => entry.enabled = value == "1",
            _ => field(entry, key, value),
        }
    }
    entries.retain(|e| !e.uri.is_empty());
    entries
}

/// Reads the published streams: `streams` (every partition), or on a server
/// without it (stock MPD) the attributes in `outputs` (the connection's
/// partition, `partition` `None`). `has_streams` remembers which: it starts
/// `true` and turns `false` once MPD said it doesn't know `streams`.
pub async fn read_streams(
    client: &Client,
    has_streams: &mut bool,
) -> Result<Vec<StreamEntry>, CommandError> {
    if *has_streams {
        match client.raw_command(RawCommand::new("streams")).await {
            Ok(frame) => return Ok(parse_streams(frame.fields())),
            Err(CommandError::ErrorResponse { error, .. }) if error.code == ACK_ERROR_UNKNOWN => {
                info!("MPD has no \"streams\" command; reading the outputs' attributes");
                *has_streams = false;
            }
            Err(e) => return Err(e),
        }
    }
    let frame = client.raw_command(RawCommand::new("outputs")).await?;
    Ok(parse_outputs(frame.fields()))
}

/// Doubling waits, from one second up to [`MAX_BACKOFF`].
#[derive(Debug)]
pub struct Backoff(Duration);

impl Backoff {
    const FIRST: Duration = Duration::from_secs(1);

    /// Starts at one second.
    pub fn new() -> Self {
        Self(Self::FIRST)
    }

    /// The next wait; the one after it is twice as long.
    pub fn next_delay(&mut self) -> Duration {
        let now = self.0;
        self.0 = (self.0 * 2).min(MAX_BACKOFF);
        now
    }

    /// Back to one second (after a success).
    pub fn reset(&mut self) {
        self.0 = Self::FIRST;
    }
}

impl Default for Backoff {
    fn default() -> Self {
        Self::new()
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
        assert_eq!(streams[0].output_name, "HTTP");
        assert_eq!(streams[0].partition.as_deref(), Some("default"));
        assert_eq!(streams[0].uri, "http://<MPD>:8000/");
        assert_eq!(streams[0].mime.as_deref(), Some("audio/wav"));
        assert!(streams[0].enabled);
        assert_eq!(streams[1].output_name, "Snapcast");
        assert_eq!(streams[1].partition.as_deref(), Some("kitchen"));
        assert!(!streams[1].enabled);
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
        assert_eq!(streams[0].output_name, "HTTP");
        assert_eq!(streams[0].uri, "http://<MPD>:8000/a=b");
        assert_eq!(streams[0].mime.as_deref(), Some("audio/mpeg"));
        assert_eq!(streams[0].partition, None);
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

    #[test]
    fn backoff_doubles_up_to_the_maximum() {
        let mut backoff = Backoff::new();
        let waits: Vec<u64> = (0..7).map(|_| backoff.next_delay().as_secs()).collect();
        assert_eq!(waits, [1, 2, 4, 8, 16, 30, 30]);
        backoff.reset();
        assert_eq!(backoff.next_delay().as_secs(), 1);
    }
}
