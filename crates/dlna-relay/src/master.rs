//! The network side: finding renderers, and watching a master (events and position).

use std::collections::HashMap;
use std::error::Error;
use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use futures_util::StreamExt;
use futures_util::stream::LocalBoxStream;
use rupnp::ssdp::{SearchTarget, URN};
use rupnp::{Device, Service};
use tokio::time::Instant;

use tokio::sync::{mpsc, watch};

use crate::discovery::News;
use crate::follower::{Job, MasterView};
use crate::group::{Group, Selection};
use crate::infer::{Command, Inference, Position, Settings};
use crate::renderer::SHARED_MEDIUM;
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
/// How often a subscription that failed is tried again.
const RESUBSCRIBE_RETRY: Duration = Duration::from_secs(5);
/// How often a master that neither plays nor pauses is asked whether it is there.
const IDLE_PROBE: Duration = Duration::from_secs(5);

/// The element in a device description by which gmrender says that it relays itself
/// (`--relay`; `<gmr:relay>` with the time it started), read from every description.
pub const RELAY_ELEMENT: &str = "relay";

/// Whether `device` relays itself (gmrender's `--relay`): its followers would get
/// what it is sent from two relays.
pub fn relays_itself(device: &Device) -> bool {
    device.get_extra_property(RELAY_ELEMENT).is_some()
}

/// The renderers that answer a search within `timeout`, sorted by name. Devices whose
/// description can't be read are left out (and logged).
pub async fn discover(timeout: Duration) -> Result<Vec<Device>, BoxError> {
    let target = SearchTarget::URN(MEDIA_RENDERER);
    let mut found =
        Box::pin(rupnp::discover_with_properties(&target, timeout, None, &[RELAY_ELEMENT]).await?);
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

/// Watches `master` until Ctrl-C: logs every event, every position sample (at debug
/// level) and every command the inference deduces, with the time since start, and gives
/// the commands to the followers of `selection` (none: only observe).
///
/// The followers are those of `found` (the renderers found with the master), and those
/// that `news` brings later: new ones, and known ones at a new address. `urgent` tells
/// the discovery task that something is missing.
///
/// The followers also get the master's state (its item, whether it plays, its last
/// position) after every event and sample: they join late and realign with it
/// ([`crate::follower`]).
pub async fn run(
    master: Device,
    selection: Selection,
    found: Vec<Device>,
    mut news: mpsc::UnboundedReceiver<News>,
    urgent: watch::Sender<bool>,
    poll: Duration,
    settings: Settings,
) -> Result<(), BoxError> {
    let mut service = master
        .find_service(&AV_TRANSPORT)
        .ok_or("the master has no AVTransport service")?
        .clone();
    let mut url = master.url().clone();
    let name = master.friendly_name();
    // The first subscription must work: a master that can't be subscribed to at the
    // start is most likely the wrong one.
    let mut subscription = Some(subscribe(&service, &url).await?);
    tracing::info!(master = name, udn = master.udn(), %url, sid = subscription.as_ref().map(|s| s.0.as_str()), "subscribed");

    let start = Instant::now();
    let (view, view_rx) = watch::channel(MasterView::default());
    let mut group = Group::new(selection, view_rx);
    for device in found {
        group.offer(device);
    }
    // The commands go to the followers before the state that shows them: a follower
    // that sees the new state then also sees the commands queued.
    let publish = |inference: &Inference, shared: bool| {
        let (uri, meta) = inference.item();
        let (next_uri, next_meta) = inference.next_item();
        view.send_replace(MasterView {
            uri: uri.map(str::to_string),
            meta: meta.map(str::to_string),
            next_uri: next_uri.map(str::to_string),
            next_meta: next_meta.map(str::to_string),
            playing: inference.transport_state() == Some("PLAYING"),
            position: inference.last_position().map(|(at, pos)| (start + at, pos)),
            shared,
        });
    };
    let dispatch = |group: &Group, commands: &[Command], sampled: Instant, playing: bool| {
        for command in commands {
            group.dispatch(&Job {
                command: command.clone(),
                sampled,
                playing,
            });
        }
    };
    let mut inference = Inference::new(settings);
    // Whether the master's Pause and Seek reach every room already (its
    // PlaybackStorageMedium, evented).
    let mut shared = false;
    let mut last_seq: Option<u32> = None;
    // The first event of a new subscription after the first: the master's whole state,
    // which may be that of a restarted master.
    let mut renewed = false;
    // Whether the master answered its last position query; one that answers again
    // after it didn't may have restarted, and forgotten the subscription.
    let mut reachable = true;
    let mut resubscribe_at: Option<Instant> = None;
    let mut ticks = tokio::time::interval(poll);
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    // A position query runs beside the events, so events are timed when they arrive.
    type Query =
        Pin<Box<dyn Future<Output = (Instant, Instant, Result<Position, BoxError>)> + Send>>;
    let mut query: Option<Query> = None;
    let mut discovering = true;
    let mut stop = Stop::new();

    loop {
        tokio::select! {
            _ = stop.requested() => break,
            news = news.recv(), if discovering => match news {
                Some(News::Renderer(device)) => {
                    // A restarted master on another port: subscribed to there.
                    if let Some(device) = group.offer(*device)
                        && device.url() != &url
                        && let Some(new) = device.find_service(&AV_TRANSPORT)
                    {
                        tracing::info!(t = secs(start.elapsed()), old = %url, new = %device.url(), "the master answers at a new address; subscribing there");
                        end(&service, &url, &mut subscription).await;
                        service = new.clone();
                        url = device.url().clone();
                        // A query to the old address is of no use; the new address
                        // answered, so the resubscription isn't repeated.
                        query = None;
                        reachable = true;
                        resubscribe_at = Some(Instant::now());
                        ticks.reset();
                    }
                }
                Some(News::SearchDone) => {}
                None => discovering = false,
            },
            event = async { subscription.as_mut().expect("guarded").1.next().await }, if subscription.is_some() => {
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
                                // A restarted master has no item: it was told nothing,
                                // and the followers play on until it is told something.
                                if std::mem::take(&mut renewed)
                                    && vars.get("AVTransportURI").is_some_and(String::is_empty)
                                    && inference.item().0.is_some()
                                {
                                    tracing::info!(t = secs(at), "the master has forgotten its item (restarted?): the followers play on");
                                    inference = Inference::new(settings);
                                }
                                if let Some(medium) = vars.get("PlaybackStorageMedium") {
                                    let now = medium == SHARED_MEDIUM;
                                    if std::mem::replace(&mut shared, now) != now {
                                        if now {
                                            tracing::info!(t = secs(at), "the master's Pause and Seek reach every room (a Snapcast session)");
                                        } else {
                                            tracing::info!(t = secs(at), "no Snapcast session (any more): the master's Pause and Seek go to each room");
                                        }
                                    }
                                }
                                let was_active = active(&inference);
                                let commands = inference.event(at, &vars);
                                report(at, &commands);
                                dispatch(&group, &commands, start + at, inference.transport_state() == Some("PLAYING"));
                                publish(&inference, shared);
                                // Started: sample its position now, not after an idle probe's wait.
                                if !was_active && active(&inference) {
                                    query = None;
                                    ticks.reset_immediately();
                                }
                            }
                            Err(e) => tracing::warn!(t = secs(at), "unreadable LastChange: {e}"),
                        }
                    }
                    // A failed renewal: the master may have restarted, or the network
                    // been down.
                    Some(Err(e)) => {
                        tracing::warn!(t = secs(at), "event stream: {e}; subscribing again");
                        end(&service, &url, &mut subscription).await;
                        resubscribe_at = Some(Instant::now());
                    }
                    None => {
                        tracing::warn!(t = secs(at), "the event stream ended; subscribing again");
                        subscription = None;
                        resubscribe_at = Some(Instant::now());
                    }
                }
            }
            _ = tokio::time::sleep_until(resubscribe_at.unwrap_or_else(Instant::now)), if resubscribe_at.is_some() => {
                match subscribe(&service, &url).await {
                    Ok(new) => {
                        tracing::info!(master = name, sid = new.0, "subscribed again");
                        subscription = Some(new);
                        last_seq = None;
                        renewed = true;
                        resubscribe_at = None;
                    }
                    Err(e) => {
                        tracing::debug!("subscribing again: {e}");
                        resubscribe_at = Some(Instant::now() + RESUBSCRIBE_RETRY);
                    }
                }
            }
            _ = ticks.tick(), if query.is_none() => {
                let missing = group.missing() || !reachable;
                urgent.send_if_modified(|urgent| std::mem::replace(urgent, missing) != missing);
                // Also while the master is stopped, at a slower pace: the query shows
                // whether it is there.
                let (service, url) = (service.clone(), url.clone());
                let delay = if active(&inference) || !reachable { Duration::ZERO } else { IDLE_PROBE.saturating_sub(poll) };
                query = Some(Box::pin(async move {
                    tokio::time::sleep(delay).await;
                    let sent = Instant::now();
                    let result = position(&service, &url).await;
                    (sent, Instant::now(), result)
                }));
            }
            (sent, answered, result) = async { query.as_mut().expect("guarded").await }, if query.is_some() => {
                query = None;
                // The device read its position about halfway through the round trip.
                let at = (sent + (answered - sent) / 2).duration_since(start);
                match result {
                    Ok(pos) => {
                        if !std::mem::replace(&mut reachable, true) {
                            tracing::info!(t = secs(at), "the master answers again; subscribing again");
                            end(&service, &url, &mut subscription).await;
                            resubscribe_at = Some(Instant::now());
                            // Its state comes with the new subscription's first event; a
                            // position read against the old state would look like a seek.
                            continue;
                        }
                        if !active(&inference) {
                            continue;
                        }
                        tracing::debug!(t = secs(at), rel = ?pos.rel_time, duration = ?pos.duration, rtt_ms = (answered - sent).as_millis() as u64, "position");
                        let commands = inference.position(at, &pos);
                        report(at, &commands);
                        dispatch(&group, &commands, start + at, inference.transport_state() == Some("PLAYING"));
                        publish(&inference, shared);
                    }
                    Err(e) if std::mem::replace(&mut reachable, false) => {
                        tracing::warn!(t = secs(at), "GetPositionInfo: {e}; the master is gone?");
                    }
                    Err(e) => tracing::debug!(t = secs(at), "GetPositionInfo: {e}"),
                }
            }
        }
    }

    end(&service, &url, &mut subscription).await;
    Ok(())
}

/// How the relay is told to end: Ctrl-C, or SIGTERM (a service manager's stop, e.g.
/// systemd's). Either way it unsubscribes from the master first.
struct Stop {
    #[cfg(unix)]
    term: Option<tokio::signal::unix::Signal>,
}

impl Stop {
    fn new() -> Self {
        Stop {
            // Registered once, so that a SIGTERM between two waits isn't lost.
            #[cfg(unix)]
            term: tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
                .inspect_err(|e| {
                    tracing::warn!("SIGTERM: {e}; only Ctrl-C stops the relay cleanly")
                })
                .ok(),
        }
    }

    async fn requested(&mut self) {
        #[cfg(unix)]
        let term = async {
            match self.term.as_mut() {
                Some(term) => {
                    term.recv().await;
                }
                None => std::future::pending().await,
            }
        };
        #[cfg(not(unix))]
        let term = std::future::pending::<()>();
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = term => {}
        }
    }
}

/// Whether the master plays or pauses: its position is sampled every poll interval.
fn active(inference: &Inference) -> bool {
    matches!(
        inference.transport_state(),
        Some("PLAYING" | "PAUSED_PLAYBACK")
    )
}

/// The master's AVTransport events.
type Events = LocalBoxStream<'static, Result<rupnp::Event, rupnp::Error>>;

/// Subscribes to the master's AVTransport events: the SID and the events.
async fn subscribe(
    service: &Service,
    url: &rupnp::http::Uri,
) -> Result<(String, Events), BoxError> {
    let (sid, events) = service.subscribe_events(url, SUBSCRIPTION_SECS).await?;
    Ok((sid, events.boxed_local()))
}

/// Ends `subscription`, if any: unsubscribes (a gone master doesn't answer; that's fine).
async fn end(
    service: &Service,
    url: &rupnp::http::Uri,
    subscription: &mut Option<(String, Events)>,
) {
    if let Some((sid, _)) = subscription.take()
        && let Err(e) = tokio::time::timeout(ACTION_TIMEOUT, service.unsubscribe(url, &sid))
            .await
            .unwrap_or(Err(rupnp::Error::ParseError("no answer in time")))
    {
        tracing::debug!("unsubscribe: {e}");
    }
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
