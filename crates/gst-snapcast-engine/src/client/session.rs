//! Playing a named stream as a session, via the server's JSON-RPC control API.
//!
//! A Snapcast client can't choose its stream in the stream protocol: the server
//! plays its group's stream. To play a given stream (e.g. a DLNA session,
//! `docs/dlna/dlna-snapcast-protocol.md`), the client finds its own group in
//! `Server.GetStatus` and sets the group's stream with `Group.SetStream`, as a
//! controller (Snapweb) would. That moves the whole group, so a client the user
//! grouped with others (in Snapweb) first leaves its group: `Group.SetClients`
//! with the others gives it a group of its own, on the old stream (C++ and
//! snapcast-rs alike). A session moves only this client, on purpose (the user,
//! 2026-12-03). A client already on the stream stays in its group.
//!
//! The client then **follows its group's stream**: if a controller moves the group
//! to another stream (Snapweb), the session becomes that stream's: its properties
//! come in, and `Stream.Control` goes to it (`Group.OnStreamChanged` or a
//! `Server.OnUpdate` showing the group on another stream; plan step 4 of Snapweb
//! for DLNA, 2026-12-03). The audio needs nothing: the server sends the new stream
//! on the same connection. After a reconnect, the client rejoins the stream it
//! followed last.
//!
//! The control connection then stays open, for the session's other directions:
//!
//! - **Properties in:** the stream's `properties` (playback status, position,
//!   metadata, what it accepts), from `Server.GetStatus` and then from the server's
//!   notifications (`Stream.OnProperties`, `Stream.OnUpdate`, `Server.OnUpdate`).
//! - **Commands out:** `Stream.Control` for the stream (play, pause, setPosition,
//!   ...) and `Client.SetVolume` for this client.
//!
//! The control API is newline-delimited JSON-RPC 2.0 over TCP (port 1705 by
//! default), on snapcast-rs servers and the C++ snapserver alike.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::net::tcp::OwnedWriteHalf;
use tokio::sync::{Notify, mpsc, watch};

/// How long one join attempt may take (both calls).
const ATTEMPT_TIMEOUT: Duration = Duration::from_secs(5);
/// Join attempts per connection: the client or the stream may show up in the
/// server's status a little later.
const ATTEMPTS: u32 = 20;
/// Pause between join attempts.
const RETRY_DELAY: Duration = Duration::from_millis(250);
/// Pause before reconnecting a lost control connection.
const RECONNECT_DELAY: Duration = Duration::from_secs(1);
/// Commands queued while there is no control connection.
const COMMAND_QUEUE: usize = 32;

/// The id the server knows this client by: the host id (empty: the MAC address,
/// as snapcast-client sends it), with `#<instance>` for instances other than 1
/// (`Hello::unique_id` in snapcast-proto, `Hello::getUniqueId` in C++).
pub(crate) fn client_id(host_id: &str, instance: u32) -> String {
    let id = if host_id.is_empty() {
        mac_address::get_mac_address()
            .ok()
            .flatten()
            .map(|mac| mac.to_string().to_lowercase())
            .unwrap_or_else(|| "00:00:00:00:00:00".to_owned())
    } else {
        host_id.to_owned()
    };
    if instance == 1 {
        id
    } else {
        format!("{id}#{instance}")
    }
}

/// A session's stream properties, as the server reports them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SessionProperties {
    /// The stream these are of: the one joined, or the one the client's group was
    /// moved to since (see the module docs).
    pub stream: String,
    /// The item's location, if the stream's metadata has one (`url`).
    pub url: Option<String>,
    /// `playing`, `paused`, `stopped`, or `None`: not reported.
    pub playback: Option<String>,
    /// Playback position in seconds, if reported.
    pub position_secs: Option<f64>,
    /// Track length in seconds, if reported.
    pub duration_secs: Option<f64>,
    /// Track title, if reported.
    pub title: Option<String>,
    /// Track artists, if reported (Snapcast sends a list; a single string is
    /// accepted too).
    pub artist: Vec<String>,
    /// Album, if reported.
    pub album: Option<String>,
    /// The stream accepts `play`.
    pub can_play: bool,
    /// The stream accepts `pause`.
    pub can_pause: bool,
    /// The stream accepts `seek` / `setPosition`.
    pub can_seek: bool,
    /// The whole `properties` object, as JSON text.
    pub json: String,
}

impl SessionProperties {
    /// From a Snapcast stream `properties` object of `stream`.
    fn from_json(stream: &str, p: &Value) -> Self {
        let flag = |k: &str| p[k].as_bool().unwrap_or(false);
        Self {
            stream: stream.to_owned(),
            url: p["metadata"]["url"].as_str().map(str::to_owned),
            playback: p["playbackStatus"].as_str().map(str::to_owned),
            position_secs: p["position"].as_f64(),
            duration_secs: p["metadata"]["duration"].as_f64(),
            title: p["metadata"]["title"].as_str().map(str::to_owned),
            artist: match &p["metadata"]["artist"] {
                Value::Array(names) => names
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect(),
                Value::String(name) => vec![name.clone()],
                _ => Vec::new(),
            },
            album: p["metadata"]["album"].as_str().map(str::to_owned),
            can_play: flag("canPlay"),
            can_pause: flag("canPause"),
            can_seek: flag("canSeek"),
            json: p.to_string(),
        }
    }
}

/// A request from the application to the server.
#[derive(Debug)]
pub(crate) enum Request {
    /// `Stream.Control` for the session's stream, with its parameters.
    StreamControl { command: String, params: Value },
    /// `Client.SetVolume` for this client.
    SetVolume { percent: u16, muted: bool },
}

/// Where and as whom to play the session.
#[derive(Debug, Clone)]
pub(crate) struct Target {
    pub host: String,
    pub port: u16,
    pub client_id: String,
    pub stream: String,
    /// Set as the client's name if it has none ([`ClientOptions::display_name`](crate::client::ClientOptions::display_name)).
    pub display_name: String,
}

/// The application's side of a session's control connection.
pub(crate) struct Session {
    pub requests: mpsc::Sender<Request>,
    pub properties: watch::Receiver<Option<SessionProperties>>,
    /// Join again (the stream connection was re-established).
    pub rejoin: Arc<Notify>,
}

/// Starts the control task for `target` on the current runtime. It ends when the
/// returned [`Session`]'s request sender is dropped.
pub(crate) fn start(target: Target) -> (Session, tokio::task::JoinHandle<()>) {
    let (requests, rx) = mpsc::channel(COMMAND_QUEUE);
    let (properties_tx, properties) = watch::channel(None);
    let rejoin = Arc::new(Notify::new());
    let task = tokio::spawn({
        let rejoin = Arc::clone(&rejoin);
        async move { run(target, rx, properties_tx, rejoin).await }
    });
    (
        Session {
            requests,
            properties,
            rejoin,
        },
        task,
    )
}

/// The group of a client in a `Server.GetStatus` result.
#[derive(Debug, PartialEq)]
struct Membership {
    group: String,
    stream: String,
    /// The group's other clients.
    others: Vec<String>,
}

/// Finds the group of `client_id` in a `Server.GetStatus` result.
fn membership(status: &Value, client_id: &str) -> Option<Membership> {
    let ids = |g: &Value| -> Vec<String> {
        g["clients"]
            .as_array()
            .map(|c| {
                c.iter()
                    .filter_map(|c| c["id"].as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default()
    };
    let group = status["server"]["groups"]
        .as_array()?
        .iter()
        .find(|g| ids(g).iter().any(|id| id == client_id))?;
    Some(Membership {
        group: group["id"].as_str().unwrap_or_default().to_owned(),
        stream: group["stream_id"].as_str().unwrap_or_default().to_owned(),
        others: ids(group)
            .into_iter()
            .filter(|id| id != client_id)
            .collect(),
    })
}

/// The `properties` of stream `stream_id` in a `Server.GetStatus` result (or in a
/// `Server.OnUpdate` notification, which carries the same object).
fn stream_properties<'a>(status: &'a Value, stream_id: &str) -> Option<&'a Value> {
    let server = if status["server"].is_object() {
        &status["server"]
    } else {
        status
    };
    server["streams"]
        .as_array()?
        .iter()
        .find(|s| s["id"] == stream_id)
        .map(|s| &s["properties"])
}

/// The stream the client's group (`group`) plays now, if `message` says it changed:
/// `Some((group, stream))`, with the group found anew in a `Server.OnUpdate`
/// (`Group.SetClients` makes new groups).
fn moved_to(message: &Value, client_id: &str, group: &str) -> Option<(String, String)> {
    let params = &message["params"];
    match message["method"].as_str()? {
        "Group.OnStreamChanged" if params["id"] == group => {
            Some((group.to_owned(), params["stream_id"].as_str()?.to_owned()))
        }
        "Server.OnUpdate" => {
            let member = membership(params, client_id)?;
            Some((member.group, member.stream))
        }
        _ => None,
    }
}

/// The new properties of `stream_id` in a notification, if it has any.
fn notified_properties<'a>(message: &'a Value, stream_id: &str) -> Option<&'a Value> {
    let params = &message["params"];
    match message["method"].as_str()? {
        "Stream.OnProperties" if params["id"] == stream_id => Some(&params["properties"]),
        "Stream.OnUpdate" if params["id"] == stream_id => Some(&params["stream"]["properties"]),
        "Server.OnUpdate" => stream_properties(params, stream_id),
        _ => None,
    }
}

/// A JSON-RPC connection to the control port: lines are read by a task of their
/// own (`read_line` isn't cancel-safe, and we wait for lines and requests at once).
struct Rpc {
    lines: mpsc::Receiver<Value>,
    writer: OwnedWriteHalf,
    next_id: u64,
}

impl Rpc {
    async fn connect(host: &str, port: u16) -> Result<Self, String> {
        let stream = TcpStream::connect((host, port))
            .await
            .map_err(|e| format!("control port {host}:{port}: {e}"))?;
        let (reader, writer) = stream.into_split();
        let (tx, lines) = mpsc::channel(64);
        tokio::spawn(async move {
            let mut reader = BufReader::new(reader);
            let mut line = String::new();
            loop {
                line.clear();
                match reader.read_line(&mut line).await {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {}
                }
                if let Ok(message) = serde_json::from_str::<Value>(&line)
                    && tx.send(message).await.is_err()
                {
                    break;
                }
            }
        });
        Ok(Self {
            lines,
            writer,
            next_id: 1,
        })
    }

    /// Sends a request; returns its id.
    async fn send(&mut self, method: &str, params: Value) -> Result<u64, String> {
        let id = self.next_id;
        self.next_id += 1;
        let mut request =
            json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string();
        request.push('\n');
        self.writer
            .write_all(request.as_bytes())
            .await
            .map_err(|e| format!("{method}: {e}"))?;
        Ok(id)
    }

    /// Calls `method` and returns its result. Messages in between are dropped
    /// (only used while joining; the properties are read afresh afterwards).
    async fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.send(method, params).await?;
        loop {
            let message = self
                .lines
                .recv()
                .await
                .ok_or_else(|| format!("{method}: connection closed"))?;
            if message["id"] != id {
                continue;
            }
            if let Some(error) = message.get("error") {
                return Err(format!("{method}: {error}"));
            }
            return Ok(message["result"].clone());
        }
    }
}

/// One join attempt: `Ok(status)` once the client is on the stream (with the
/// status it was checked in), `Err(reason)` to retry.
async fn attempt(rpc: &mut Rpc, target: &Target) -> Result<Value, String> {
    let mut status = rpc.call("Server.GetStatus", json!({})).await?;
    let not_known = || format!("client {} not in the server's status yet", target.client_id);
    let mut member = membership(&status, &target.client_id).ok_or_else(not_known)?;
    if member.stream == target.stream {
        tracing::debug!(client = %target.client_id, stream = %target.stream, "On the stream");
        return Ok(status);
    }
    if stream_properties(&status, &target.stream).is_none() {
        return Err(format!(
            "the server has no stream '{}' (yet)",
            target.stream
        ));
    }
    if !member.others.is_empty() {
        // Setting the group's stream would move the others too.
        rpc.call(
            "Group.SetClients",
            json!({"id": member.group, "clients": member.others}),
        )
        .await?;
        tracing::info!(
            client = %target.client_id,
            others = ?member.others,
            "Left a shared group, to join the session alone"
        );
        status = rpc.call("Server.GetStatus", json!({})).await?;
        member = membership(&status, &target.client_id).ok_or_else(not_known)?;
        if !member.others.is_empty() {
            return Err(format!("client {} still shares a group", target.client_id));
        }
    }
    rpc.call(
        "Group.SetStream",
        json!({"id": member.group, "stream_id": target.stream}),
    )
    .await?;
    tracing::info!(client = %target.client_id, stream = %target.stream, "Joined stream");
    Ok(status)
}

/// The client's name on the server in `status` (`config.name`; empty: none).
fn client_name<'a>(status: &'a Value, client_id: &str) -> Option<&'a str> {
    status["server"]["groups"]
        .as_array()?
        .iter()
        .filter_map(|g| g["clients"].as_array())
        .flatten()
        .find(|c| c["id"] == client_id)?["config"]["name"]
        .as_str()
}

/// Gives the client its display name, unless it has a name already (a rename in
/// a controller stays). Best effort.
async fn name(rpc: &mut Rpc, target: &Target, status: &Value) {
    if target.display_name.is_empty()
        || client_name(status, &target.client_id).is_some_and(|n| !n.is_empty())
    {
        return;
    }
    match rpc
        .call(
            "Client.SetName",
            json!({"id": target.client_id, "name": target.display_name}),
        )
        .await
    {
        Ok(_) => {
            tracing::info!(client = %target.client_id, name = %target.display_name, "Named the client")
        }
        Err(reason) => {
            tracing::warn!(client = %target.client_id, %reason, "Cannot name the client")
        }
    }
}

/// Joins the stream on `rpc`, retrying for a few seconds. Returns the status.
async fn join(rpc: &mut Rpc, target: &Target) -> Result<Value, String> {
    let mut last = String::new();
    for _ in 0..ATTEMPTS {
        match tokio::time::timeout(ATTEMPT_TIMEOUT, attempt(rpc, target)).await {
            Ok(Ok(status)) => return Ok(status),
            Ok(Err(reason)) => last = reason,
            Err(_) => last = "timed out".to_owned(),
        }
        tracing::debug!(reason = %last, "Joining stream, retrying");
        tokio::time::sleep(RETRY_DELAY).await;
    }
    Err(last)
}

/// Sends `request` on `rpc` (its response is ignored).
async fn forward(rpc: &mut Rpc, target: &Target, request: Request) -> Result<(), String> {
    match request {
        Request::StreamControl { command, params } => {
            tracing::info!(stream = %target.stream, %command, %params, "Stream.Control");
            rpc.send(
                "Stream.Control",
                json!({"id": target.stream, "command": command, "params": params}),
            )
            .await?;
        }
        Request::SetVolume { percent, muted } => {
            tracing::info!(client = %target.client_id, percent, muted, "Client.SetVolume");
            rpc.send(
                "Client.SetVolume",
                json!({"id": target.client_id, "volume": {"percent": percent, "muted": muted}}),
            )
            .await?;
        }
    }
    Ok(())
}

/// One control connection: join, then follow the properties and forward requests
/// until the connection fails (`Err`), a rejoin is asked for (`Ok(true)`), or the
/// application is gone (`Ok(false)`).
async fn connection(
    target: &mut Target,
    requests: &mut mpsc::Receiver<Request>,
    properties: &watch::Sender<Option<SessionProperties>>,
    rejoin: &Notify,
) -> Result<bool, String> {
    let mut rpc = Rpc::connect(&target.host, target.port).await?;
    let status = match join(&mut rpc, target).await {
        Ok(status) => {
            name(&mut rpc, target, &status).await;
            status
        }
        Err(reason) => {
            tracing::warn!(client = %target.client_id, stream = %target.stream, %reason,
                "Cannot join the stream; playing the stream the server assigned");
            // Stay connected for commands and properties anyway.
            rpc.call("Server.GetStatus", json!({})).await?
        }
    };
    let publish = |stream: &str, p: &Value| {
        let new = SessionProperties::from_json(stream, p);
        properties.send_if_modified(|old| {
            if old.as_ref() == Some(&new) {
                return false;
            }
            tracing::debug!(properties = %new.json, "Session properties");
            *old = Some(new);
            true
        });
    };
    if let Some(p) = stream_properties(&status, &target.stream) {
        publish(&target.stream, p);
    }
    let mut group = membership(&status, &target.client_id)
        .map(|m| m.group)
        .unwrap_or_default();
    loop {
        tokio::select! {
            message = rpc.lines.recv() => {
                let message = message.ok_or("connection closed")?;
                if let Some((now_in, stream)) = moved_to(&message, &target.client_id, &group) {
                    group = now_in;
                    if stream != target.stream {
                        tracing::info!(client = %target.client_id, from = %target.stream,
                            to = %stream, "The group moved to another stream: following it");
                        target.stream = stream;
                        // The new stream's properties as they are now.
                        let status = rpc.call("Server.GetStatus", json!({})).await?;
                        let none = Value::Object(Default::default());
                        publish(
                            &target.stream,
                            stream_properties(&status, &target.stream).unwrap_or(&none),
                        );
                        continue;
                    }
                }
                if let Some(p) = notified_properties(&message, &target.stream) {
                    publish(&target.stream, p);
                }
            }
            request = requests.recv() => {
                let Some(request) = request else { return Ok(false) };
                forward(&mut rpc, target, request).await?;
            }
            () = rejoin.notified() => return Ok(true),
        }
    }
}

/// The control task: (re)connects and joins until the application is gone.
async fn run(
    mut target: Target,
    mut requests: mpsc::Receiver<Request>,
    properties: watch::Sender<Option<SessionProperties>>,
    rejoin: Arc<Notify>,
) {
    loop {
        match connection(&mut target, &mut requests, &properties, &rejoin).await {
            Ok(true) => continue,
            Ok(false) => return,
            Err(reason) => {
                tracing::debug!(%reason, "Control connection lost, reconnecting");
                tokio::time::sleep(RECONNECT_DELAY).await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status() -> Value {
        json!({"server": {
            "groups": [
                {"id": "g1", "stream_id": "default", "clients": [{"id": "aa:bb#2"}]},
                {"id": "g2", "stream_id": "radio", "clients": [{"id": "kitchen"}, {"id": "aa:bb"}]}
            ],
            "streams": [
                {"id": "default", "properties": {"playbackStatus": "playing"}},
                {"id": "radio", "properties": {"playbackStatus": "paused", "position": 12.0,
                  "canSeek": true, "metadata": {"title": "News", "duration": 60.5,
                  "artist": ["Anna", "Ben"], "album": "Daily"}}}
            ]
        }})
    }

    #[test]
    fn finds_the_group_by_exact_client_id() {
        let s = status();
        assert_eq!(
            membership(&s, "aa:bb"),
            Some(Membership {
                group: "g2".into(),
                stream: "radio".into(),
                others: vec!["kitchen".into()],
            })
        );
        let alone = membership(&s, "aa:bb#2").unwrap();
        assert_eq!((alone.group.as_str(), alone.others.len()), ("g1", 0));
        assert_eq!(membership(&s, "aa:bb#3"), None);
        assert!(stream_properties(&s, "radio").is_some());
        assert!(stream_properties(&s, "dms-1").is_none());
    }

    #[test]
    fn notices_its_group_moving_to_another_stream() {
        let changed = |group: &str, stream: &str| json!({"method": "Group.OnStreamChanged", "params": {"id": group, "stream_id": stream}});
        assert_eq!(
            moved_to(&changed("g2", "default"), "aa:bb", "g2"),
            Some(("g2".into(), "default".into()))
        );
        assert_eq!(moved_to(&changed("g1", "default"), "aa:bb", "g2"), None);
        // Server.OnUpdate: the group as it is now (here: still g2 on radio).
        let update = json!({"method": "Server.OnUpdate", "params": status()});
        assert_eq!(
            moved_to(&update, "aa:bb", "g2"),
            Some(("g2".into(), "radio".into()))
        );
        assert_eq!(moved_to(&update, "nobody", "g2"), None);
        let other = json!({"method": "Stream.OnProperties", "params": {"id": "radio"}});
        assert_eq!(moved_to(&other, "aa:bb", "g2"), None);
    }

    #[test]
    fn reads_a_clients_name() {
        let s = json!({"server": {"groups": [{"clients": [
            {"id": "a", "config": {"name": "Kitchen"}},
            {"id": "b", "config": {"name": ""}}
        ]}]}});
        assert_eq!(client_name(&s, "a"), Some("Kitchen"));
        assert_eq!(client_name(&s, "b"), Some(""));
        assert_eq!(client_name(&s, "c"), None);
    }

    #[test]
    fn reads_session_properties() {
        let s = status();
        let p = SessionProperties::from_json("radio", stream_properties(&s, "radio").unwrap());
        assert_eq!((p.stream.as_str(), p.url.as_deref()), ("radio", None));
        assert_eq!(p.playback.as_deref(), Some("paused"));
        assert_eq!(p.position_secs, Some(12.0));
        assert_eq!(p.duration_secs, Some(60.5));
        assert_eq!(p.title.as_deref(), Some("News"));
        assert_eq!(p.artist, ["Anna", "Ben"]);
        assert_eq!(p.album.as_deref(), Some("Daily"));
        assert!(p.can_seek && !p.can_pause && !p.can_play);
        // One artist as a plain string; none at all.
        let one = json!({"metadata": {"artist": "Anna"}});
        assert_eq!(SessionProperties::from_json("s", &one).artist, ["Anna"]);
        assert!(
            SessionProperties::from_json("s", &json!({}))
                .artist
                .is_empty()
        );
        let located = json!({"metadata": {"url": "http://dms/res?path=a.flac"}});
        assert_eq!(
            SessionProperties::from_json("s", &located).url.as_deref(),
            Some("http://dms/res?path=a.flac")
        );
    }

    #[test]
    fn picks_properties_from_notifications() {
        let on_properties = json!({"method": "Stream.OnProperties",
            "params": {"id": "radio", "properties": {"playbackStatus": "stopped"}}});
        assert_eq!(
            notified_properties(&on_properties, "radio").unwrap()["playbackStatus"],
            "stopped"
        );
        assert!(notified_properties(&on_properties, "default").is_none());
        let on_update = json!({"method": "Stream.OnUpdate",
            "params": {"id": "radio", "stream": {"id": "radio", "properties": {"position": 3}}}});
        assert_eq!(
            notified_properties(&on_update, "radio").unwrap()["position"],
            3
        );
        let server = json!({"method": "Server.OnUpdate", "params": status()});
        assert_eq!(
            notified_properties(&server, "radio").unwrap()["position"],
            12.0
        );
        let other = json!({"method": "Client.OnVolumeChanged", "params": {"id": "radio"}});
        assert!(notified_properties(&other, "radio").is_none());
    }

    #[test]
    fn client_id_appends_instances_other_than_one() {
        assert_eq!(client_id("pi", 1), "pi");
        assert_eq!(client_id("pi", 3), "pi#3");
        let mac = client_id("", 1);
        assert_eq!(mac.len(), 17, "a MAC address: {mac}");
    }
}
