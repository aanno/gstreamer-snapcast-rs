//! The network side: finding renderers, and watching a master (events and position).

use std::collections::HashMap;
use std::error::Error;
use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use futures_util::StreamExt;
use rupnp::ssdp::{SearchTarget, URN};
use rupnp::{Device, Service};
use tokio::time::Instant;

use crate::follower::{Follower, Job, MasterView};
use crate::infer::{Command, Inference, Position, Settings};
use crate::renderer::Renderer;
use crate::{lastchange, time};

/// Boxed errors: the observer only reports them.
pub type BoxError = Box<dyn Error + Send + Sync>;

/// A UPnP AV renderer.
pub const MEDIA_RENDERER: URN = URN::device("schemas-upnp-org", "MediaRenderer", 1);
/// The renderer service the relay watches and drives.
pub const AV_TRANSPORT: URN = URN::service("schemas-upnp-org", "AVTransport", 1);

/// How long a subscription is asked for; the subscription stream renews it.
const SUBSCRIPTION_SECS: u32 = 300;
/// How long a position query may take.
const ACTION_TIMEOUT: Duration = Duration::from_secs(2);

/// The renderers that answer a search within `timeout`, sorted by name. Devices whose
/// description can't be read are left out (and logged).
pub async fn discover(timeout: Duration) -> Result<Vec<Device>, BoxError> {
    let target = SearchTarget::URN(MEDIA_RENDERER);
    let mut found = Box::pin(rupnp::discover(&target, timeout, None).await?);
    let mut devices: Vec<Device> = Vec::new();
    while let Some(device) = found.next().await {
        match device {
            Ok(device) if !devices.iter().any(|d| d.udn() == device.udn()) => devices.push(device),
            Ok(_) => {}
            Err(e) => tracing::debug!("a renderer answered, but its description failed: {e}"),
        }
    }
    devices.sort_by(|a, b| a.friendly_name().cmp(b.friendly_name()));
    Ok(devices)
}

/// The renderers named in `names`, in that order: each by its description URL
/// (`http://…`), its UDN (`uuid:…`, or a unique part of it), or its friendly name (case
/// ignored). Searches once, and only if a name isn't a URL.
pub async fn find(names: &[String], timeout: Duration) -> Result<Vec<Device>, BoxError> {
    let is_url = |name: &str| name.starts_with("http://") || name.starts_with("https://");
    let devices = if names.iter().all(|name| is_url(name)) {
        Vec::new()
    } else {
        discover(timeout).await?
    };
    let mut found = Vec::new();
    for name in names {
        if is_url(name) {
            found.push(Device::from_url(name.parse()?).await?);
            continue;
        }
        let by_name: Vec<_> = devices
            .iter()
            .filter(|d| d.friendly_name().eq_ignore_ascii_case(name))
            .collect();
        let by_udn: Vec<_> = devices
            .iter()
            .filter(|d| d.udn().contains(name.as_str()))
            .collect();
        match (by_name.as_slice(), by_udn.as_slice()) {
            ([device], _) | ([], [device]) => found.push((*device).clone()),
            ([], []) => {
                return Err(format!(
                    "no renderer named {name:?} answered within {timeout:?} (try `dlna-relay list`)"
                )
                .into());
            }
            _ => {
                return Err(
                    format!("{name:?} names more than one renderer; give its UDN or URL").into(),
                );
            }
        }
    }
    Ok(found)
}

/// Watches `master` until Ctrl-C: logs every event, every position sample (at debug
/// level) and every command the inference deduces, with the time since start, and gives
/// the commands to the `followers` (none: only observe).
///
/// The followers also get the master's state (its item, whether it plays, its last
/// position) after every event and sample: they join late and realign with it
/// ([`crate::follower`]).
pub async fn run<R: Renderer>(
    master: Device,
    followers: Vec<R>,
    poll: Duration,
    settings: Settings,
) -> Result<(), BoxError> {
    let service = master
        .find_service(&AV_TRANSPORT)
        .ok_or("the master has no AVTransport service")?
        .clone();
    let url = master.url().clone();
    let (sid, events) = service.subscribe_events(&url, SUBSCRIPTION_SECS).await?;
    let mut events = Box::pin(events);
    tracing::info!(master = master.friendly_name(), udn = master.udn(), %url, %sid, "subscribed");

    let start = Instant::now();
    let (view, view_rx) = tokio::sync::watch::channel(MasterView::default());
    let followers: Vec<_> = followers
        .into_iter()
        .map(|renderer| Follower::new(renderer, view_rx.clone()).spawn())
        .collect();
    // The commands go to the followers before the state that shows them: a follower
    // that sees the new state then also sees the commands queued.
    let publish = |inference: &Inference| {
        let (uri, meta) = inference.item();
        let (next_uri, next_meta) = inference.next_item();
        view.send_replace(MasterView {
            uri: uri.map(str::to_string),
            meta: meta.map(str::to_string),
            next_uri: next_uri.map(str::to_string),
            next_meta: next_meta.map(str::to_string),
            playing: inference.transport_state() == Some("PLAYING"),
            position: inference.last_position().map(|(at, pos)| (start + at, pos)),
        });
    };
    let dispatch = |commands: &[Command], sampled: Instant, playing: bool| {
        for command in commands {
            for follower in &followers {
                // A follower's task ends only with the relay.
                let _ = follower.send(Job {
                    command: command.clone(),
                    sampled,
                    playing,
                });
            }
        }
    };
    let mut inference = Inference::new(settings);
    let mut last_seq: Option<u32> = None;
    let mut ticks = tokio::time::interval(poll);
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    // A position query runs beside the events, so events are timed when they arrive.
    type Query =
        Pin<Box<dyn Future<Output = (Instant, Instant, Result<Position, BoxError>)> + Send>>;
    let mut query: Option<Query> = None;

    let result = loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => break Ok(()),
            event = events.next() => {
                let at = start.elapsed();
                match event {
                    Some(Ok(event)) => {
                        if let (Some(last), Some(seq)) = (last_seq, event.seq)
                            && seq != last.wrapping_add(1)
                            && !(last == u32::MAX && seq == 1)
                        {
                            tracing::warn!(last, seq, "events lost (SEQ gap)");
                        }
                        last_seq = event.seq.or(last_seq);
                        let Some(last_change) = event.variables.get("LastChange") else {
                            tracing::info!(t = secs(at), seq = ?event.seq, vars = ?event.variables, "event without LastChange");
                            continue;
                        };
                        match lastchange::parse(last_change) {
                            Ok(vars) => {
                                tracing::info!(t = secs(at), seq = ?event.seq, vars = %summary(&vars), "event");
                                let commands = inference.event(at, &vars);
                                report(at, &commands);
                                dispatch(&commands, start + at, inference.transport_state() == Some("PLAYING"));
                                publish(&inference);
                            }
                            Err(e) => tracing::warn!(t = secs(at), "unreadable LastChange: {e}"),
                        }
                    }
                    Some(Err(e)) => tracing::warn!(t = secs(at), "event stream: {e}"),
                    None => break Err("the event stream ended".into()),
                }
            }
            _ = ticks.tick(), if query.is_none() => {
                if matches!(inference.transport_state(), Some("PLAYING" | "PAUSED_PLAYBACK")) {
                    let (service, url) = (service.clone(), url.clone());
                    query = Some(Box::pin(async move {
                        let sent = Instant::now();
                        let result = position(&service, &url).await;
                        (sent, Instant::now(), result)
                    }));
                }
            }
            (sent, answered, result) = async { query.as_mut().expect("guarded").await }, if query.is_some() => {
                query = None;
                // The device read its position about halfway through the round trip.
                let at = (sent + (answered - sent) / 2).duration_since(start);
                match result {
                    Ok(pos) => {
                        tracing::debug!(t = secs(at), rel = ?pos.rel_time, duration = ?pos.duration, rtt_ms = (answered - sent).as_millis() as u64, "position");
                        let commands = inference.position(at, &pos);
                        report(at, &commands);
                        dispatch(&commands, start + at, inference.transport_state() == Some("PLAYING"));
                        publish(&inference);
                    }
                    Err(e) => tracing::warn!(t = secs(at), "GetPositionInfo: {e}"),
                }
            }
        }
    };

    if let Err(e) = service.unsubscribe(&url, &sid).await {
        tracing::debug!("unsubscribe: {e}");
    }
    result
}

/// `GetPositionInfo` of instance 0.
async fn position(service: &Service, url: &rupnp::http::Uri) -> Result<Position, BoxError> {
    let call = service.action_with_args(url, "GetPositionInfo", [("InstanceID", "0")]);
    let values = tokio::time::timeout(ACTION_TIMEOUT, call)
        .await
        .map_err(|_| "no answer in time")??;
    Ok(Position {
        track_uri: values.get("TrackURI").filter(|v| !v.is_empty()).cloned(),
        rel_time: values.get("RelTime").and_then(|v| time::parse(v)),
        duration: values.get("TrackDuration").and_then(|v| time::parse(v)),
    })
}

fn report(at: Duration, commands: &[Command]) {
    for command in commands {
        match command {
            Command::SetUri { uri, metadata } | Command::SetNextUri { uri, metadata } => {
                let kind = if matches!(command, Command::SetUri { .. }) {
                    "SetUri"
                } else {
                    "SetNextUri"
                };
                tracing::info!(
                    t = secs(at),
                    uri,
                    metadata_bytes = metadata.as_ref().map_or(0, String::len),
                    "command: {kind}"
                );
            }
            other => tracing::info!(t = secs(at), "command: {other:?}"),
        }
    }
}

/// The variables of an event in one line, long values (metadata) shortened.
fn summary(vars: &HashMap<String, String>) -> String {
    let mut names: Vec<_> = vars.keys().collect();
    names.sort();
    names
        .into_iter()
        .map(|name| {
            let value = &vars[name];
            if value.chars().count() > 80 {
                format!("{name}=<{} bytes>", value.len())
            } else {
                format!("{name}={value:?}")
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Seconds with millisecond precision, for the logs.
fn secs(d: Duration) -> f64 {
    (d.as_millis() as f64) / 1000.0
}
