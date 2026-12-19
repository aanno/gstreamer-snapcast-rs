//! What the relay needs of a follower, as a trait: [`Renderer`]. [`UpnpRenderer`] is a
//! real one (AVTransport over SOAP); the follower's tests use a fake one.

use std::future::Future;
use std::time::Duration;

use rupnp::http::Uri;
use rupnp::{Device, Service};

use crate::follower::Action;
use crate::master::{AV_TRANSPORT, BoxError};
use crate::time;

/// How long a call on a renderer may take.
const ACTION_TIMEOUT: Duration = Duration::from_secs(2);

/// `PlaybackStorageMedium` (`PlayMedium` in `GetMediaInfo`) of a renderer whose Pause
/// and Seek reach every room already: the gmrender fork while it plays a Snapcast
/// session (a vendor-defined value; `docs/dlna/dlna-snapcast-protocol.md`, "Extensions to
/// UPnP AV").
pub const SHARED_MEDIUM: &str = "X-SNAPCAST-SESSION";

/// A renderer's transport: its state, and the item it has.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Transport {
    /// `CurrentTransportState`, e.g. `PLAYING`.
    pub state: String,
    /// `CurrentURI`, empty if none.
    pub uri: String,
    /// `CurrentURIMetaData` (DIDL-Lite), empty if none.
    pub meta: String,
    /// Its Pause and Seek reach every room already ([`SHARED_MEDIUM`]: it plays a
    /// Snapcast session).
    pub shared: bool,
}

impl Transport {
    /// Stopped, or without media: free to join.
    pub fn is_idle(&self) -> bool {
        matches!(self.state.as_str(), "STOPPED" | "NO_MEDIA_PRESENT")
    }
}

/// A renderer that can follow the master. Calls are made from the follower's task only.
pub trait Renderer: Send + Sync + 'static {
    /// Its friendly name, for the logs.
    fn name(&self) -> &str;
    /// Its transport state and current item (`GetTransportInfo`, `GetMediaInfo`).
    fn transport(&self) -> impl Future<Output = Result<Transport, BoxError>> + Send;
    /// Its position in the current track (`GetPositionInfo` `RelTime`); `None` if it
    /// doesn't say.
    fn position(&self) -> impl Future<Output = Result<Option<Duration>, BoxError>> + Send;
    /// Carries out `action`.
    fn act(&self, action: &Action) -> impl Future<Output = Result<(), BoxError>> + Send;
}

/// A UPnP AV renderer, driven through its AVTransport service (instance 0).
#[derive(Debug, Clone)]
pub struct UpnpRenderer {
    name: String,
    service: Service,
    url: Uri,
}

impl UpnpRenderer {
    /// The renderer `device`; it needs an AVTransport service.
    pub fn new(device: &Device) -> Result<Self, BoxError> {
        let service = device
            .find_service(&AV_TRANSPORT)
            .ok_or_else(|| format!("{} has no AVTransport service", device.friendly_name()))?
            .clone();
        Ok(UpnpRenderer {
            name: device.friendly_name().to_string(),
            service,
            url: device.url().clone(),
        })
    }

    async fn call<'a>(
        &self,
        action: &str,
        args: impl IntoIterator<Item = (&'a str, &'a str)>,
    ) -> Result<std::collections::HashMap<String, String>, BoxError> {
        let call = self.service.action_with_args(&self.url, action, args);
        Ok(tokio::time::timeout(ACTION_TIMEOUT, call)
            .await
            .map_err(|_| "no answer in time")??)
    }
}

impl Renderer for UpnpRenderer {
    fn name(&self) -> &str {
        &self.name
    }

    async fn transport(&self) -> Result<Transport, BoxError> {
        let info = self.call("GetTransportInfo", [("InstanceID", "0")]).await?;
        let media = self.call("GetMediaInfo", [("InstanceID", "0")]).await?;
        let get = |values: &std::collections::HashMap<String, String>, name: &str| {
            values.get(name).cloned().unwrap_or_default()
        };
        Ok(Transport {
            state: get(&info, "CurrentTransportState"),
            uri: get(&media, "CurrentURI"),
            meta: get(&media, "CurrentURIMetaData"),
            shared: get(&media, "PlayMedium") == SHARED_MEDIUM,
        })
    }

    async fn position(&self) -> Result<Option<Duration>, BoxError> {
        let values = self.call("GetPositionInfo", [("InstanceID", "0")]).await?;
        Ok(values.get("RelTime").and_then(|v| time::parse(v)))
    }

    async fn act(&self, action: &Action) -> Result<(), BoxError> {
        let args = action.args();
        self.call(
            action.name(),
            args.iter().map(|(name, value)| (*name, value.as_str())),
        )
        .await
        .map(|_| ())
    }
}
