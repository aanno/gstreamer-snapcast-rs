//! Rediscovery (`docs/dlna/dlna-relay.md`, "Rediscovery"): a task that searches for renderers
//! again and again, and reports the ones that are new or answer at a new address.
//!
//! - **The interval adapts:** every [`CALM_INTERVAL`] while everything the relay wants is
//!   there, every [`URGENT_INTERVAL`] while something is missing (the relay says so
//!   through a `watch` channel; with `--all` always, since any new renderer is
//!   wanted). A restarted renderer first fails its calls; the quick
//!   search then finds it again, also on a new port. So no `ssdp:alive`/`byebye`
//!   listener is needed (`ssdp-client` has none).
//! - **Renderers are known by UDN**, not by address. A search answer carries the USN
//!   (the UDN in front) and the description URL (LOCATION). A description is read only
//!   for an unknown UDN or a new LOCATION, so a search every few seconds stays cheap.
//!   `rupnp::discover` would read every description on every search.

use std::collections::HashMap;
use std::time::Duration;

use futures_util::StreamExt;
use rupnp::Device;
use rupnp::ssdp::SearchTarget;
use tokio::sync::{mpsc, watch};
use tokio::time::Instant;

use crate::master::{MEDIA_RENDERER, RELAY_ELEMENT};

/// How often renderers are searched while everything wanted is there (gmrender's
/// relay's `SEARCH_INTERVAL_S`).
pub const CALM_INTERVAL: Duration = Duration::from_secs(60);
/// How often renderers are searched while something wanted is missing.
pub const URGENT_INTERVAL: Duration = Duration::from_secs(5);
/// How long reading a description may take.
const DESCRIPTION_TIMEOUT: Duration = Duration::from_secs(3);

/// What the discovery task reports.
#[derive(Debug)]
pub enum News {
    /// A renderer that is new, or answers at a new description URL.
    Renderer(Box<Device>),
    /// A search is over (the first one: the renderers there at the start are reported).
    SearchDone,
}

/// The UDN in a USN (`uuid:…::urn:…`, or only `uuid:…`).
pub fn udn_of(usn: &str) -> &str {
    usn.split_once("::").map_or(usn, |(udn, _)| udn)
}

/// The renderers whose description was read: UDN → description URL.
#[derive(Debug, Default)]
pub struct Known(HashMap<String, String>);

impl Known {
    /// Whether an answer from `udn` at `location` is news: an unknown renderer, or one
    /// at a new address.
    pub fn is_news(&self, udn: &str, location: &str) -> bool {
        self.0.get(udn).is_none_or(|known| known != location)
    }

    /// The description of `udn` at `location` was read.
    pub fn read(&mut self, udn: &str, location: &str) {
        self.0.insert(udn.to_string(), location.to_string());
    }
}

/// Starts the discovery task: a search right away, then every [`CALM_INTERVAL`], or
/// every [`URGENT_INTERVAL`] while `urgent` is true. Each search waits `answer` for
/// the renderers' answers. The task ends when the receiver is dropped.
pub fn spawn(answer: Duration, mut urgent: watch::Receiver<bool>) -> mpsc::UnboundedReceiver<News> {
    let (tx, rx) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        let mut known = Known::default();
        loop {
            let started = Instant::now();
            if let Err(e) = search(answer, &mut known, &tx).await {
                tracing::warn!("searching renderers: {e}");
            }
            if tx.send(News::SearchDone).is_err() {
                return;
            }
            loop {
                let wait = if *urgent.borrow_and_update() {
                    URGENT_INTERVAL
                } else {
                    CALM_INTERVAL
                };
                tokio::select! {
                    _ = tokio::time::sleep_until(started + wait) => break,
                    changed = urgent.changed() => if changed.is_err() {
                        // The relay is gone; the next send ends the task.
                        urgent = watch::channel(false).1;
                    },
                    _ = tx.closed() => return,
                }
            }
        }
    });
    rx
}

/// One search: reports the renderers that are news.
async fn search(
    answer: Duration,
    known: &mut Known,
    tx: &mpsc::UnboundedSender<News>,
) -> Result<(), rupnp::ssdp::Error> {
    let target = SearchTarget::URN(MEDIA_RENDERER);
    let mx = answer.as_secs().max(1) as usize;
    let responses = rupnp::ssdp::search(&target, answer, mx, None).await?;
    let mut responses = std::pin::pin!(responses);
    while let Some(response) = responses.next().await {
        let response = match response {
            Ok(response) => response,
            Err(e) => {
                tracing::debug!("a search answer: {e}");
                continue;
            }
        };
        let (udn, location) = (udn_of(response.usn()), response.location());
        if !known.is_news(udn, location) {
            continue;
        }
        let Ok(url) = location.parse() else {
            tracing::debug!(udn, location, "a renderer with an unusable LOCATION");
            continue;
        };
        let read = Device::from_url_and_properties(url, &[RELAY_ELEMENT]);
        match tokio::time::timeout(DESCRIPTION_TIMEOUT, read).await {
            Ok(Ok(device)) => {
                // Known by the UDN it answered with: that's what the next answer
                // carries, whatever the description says.
                known.read(udn, location);
                tracing::debug!(
                    name = device.friendly_name(),
                    udn,
                    location,
                    "renderer found"
                );
                if tx.send(News::Renderer(Box::new(device))).is_err() {
                    break;
                }
            }
            // Not recorded: the next search tries again.
            Ok(Err(e)) => tracing::debug!(udn, location, "its description: {e}"),
            Err(_) => tracing::debug!(udn, location, "its description: no answer in time"),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_udn_is_in_front_of_the_usn() {
        assert_eq!(
            udn_of("uuid:1234-ab::urn:schemas-upnp-org:device:MediaRenderer:1"),
            "uuid:1234-ab"
        );
        assert_eq!(udn_of("uuid:1234-ab"), "uuid:1234-ab");
    }

    #[test]
    fn only_new_renderers_and_new_addresses_are_news() {
        let mut known = Known::default();
        let (a, b) = (
            "http://10.0.0.2:49152/desc.xml",
            "http://10.0.0.2:49153/desc.xml",
        );
        assert!(known.is_news("uuid:1", a));
        known.read("uuid:1", a);
        assert!(!known.is_news("uuid:1", a));
        // Restarted on another port.
        assert!(known.is_news("uuid:1", b));
        known.read("uuid:1", b);
        assert!(!known.is_news("uuid:1", b));
        assert!(known.is_news("uuid:1", a));
        assert!(known.is_news("uuid:2", a));
    }
}
