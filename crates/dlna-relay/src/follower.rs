//! The followers: renderers that are told what the master was told (step 2 of
//! `docs/dlna-relay.md`, "follow, simply").
//!
//! Every follower has a task of its own with a queue, so a slow or absent follower
//! doesn't hold up the others, and each follower gets its actions in order. [`plan`]
//! turns a deduced [`Command`] into AVTransport actions; it is pure.
//!
//! Not yet (step 3, the rules of gmrender's relay): realigning a follower that drifted,
//! a follower that joins later, or a follower that does something of its own.

use std::time::Duration;

use rupnp::Device;
use rupnp::Service;
use rupnp::http::Uri;
use tokio::sync::mpsc;
use tokio::time::Instant;

use crate::infer::Command;
use crate::master::{AV_TRANSPORT, BoxError};
use crate::time;

/// How long an action on a follower may take.
const ACTION_TIMEOUT: Duration = Duration::from_secs(2);
/// How long a seek waits for the follower to load its media.
const LOAD_TIMEOUT: Duration = Duration::from_secs(5);
/// How often the follower is asked whether it has loaded its media.
const LOAD_POLL: Duration = Duration::from_millis(200);

/// A renderer that follows the master.
#[derive(Debug, Clone)]
pub struct Follower {
    name: String,
    service: Service,
    url: Uri,
}

impl Follower {
    /// The follower `device`; it needs an AVTransport service.
    pub fn new(device: &Device) -> Result<Self, BoxError> {
        let service = device
            .find_service(&AV_TRANSPORT)
            .ok_or_else(|| format!("{} has no AVTransport service", device.friendly_name()))?
            .clone();
        Ok(Follower {
            name: device.friendly_name().to_string(),
            service,
            url: device.url().clone(),
        })
    }

    /// Its friendly name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Starts the follower's task; it ends when the sender is dropped.
    pub fn spawn(self) -> mpsc::UnboundedSender<Job> {
        let (tx, rx) = mpsc::unbounded_channel();
        tokio::spawn(self.serve(rx));
        tx
    }

    async fn serve(self, mut jobs: mpsc::UnboundedReceiver<Job>) {
        let mut next: Option<Next> = None;
        while let Some(job) = jobs.recv().await {
            for action in plan(&job.command, next.as_ref()) {
                if matches!(action, Action::Seek(_)) {
                    self.wait_until_loaded().await;
                }
                // A seek target is the master's position when it was sampled; by now the
                // master has played on.
                let action = match action {
                    Action::Seek(to) if job.playing => Action::Seek(to + job.sampled.elapsed()),
                    action => action,
                };
                let ok = self.send(&action).await;
                match action {
                    Action::SetUri { .. } => next = None,
                    Action::SetNextUri { uri, metadata } => {
                        next = Some(Next {
                            uri,
                            metadata,
                            accepted: ok,
                        })
                    }
                    _ => {}
                }
            }
            if matches!(job.command, Command::NextTrack { .. }) {
                next = None;
            }
        }
    }

    /// Waits until the follower plays its media: until its position is past 0, at most
    /// [`LOAD_TIMEOUT`]. A renderer that has just been told to play may not be able to
    /// seek yet, and may still say it did (gmrender does while its pipeline starts). The
    /// duration is no sign: a renderer keeps it after Stop (gmrender does).
    async fn wait_until_loaded(&self) {
        let since = Instant::now();
        loop {
            let call =
                self.service
                    .action_with_args(&self.url, "GetPositionInfo", [("InstanceID", "0")]);
            if let Ok(Ok(values)) = tokio::time::timeout(ACTION_TIMEOUT, call).await
                && values
                    .get("RelTime")
                    .and_then(|v| time::parse(v))
                    .is_some_and(|t| !t.is_zero())
            {
                break;
            }
            if since.elapsed() >= LOAD_TIMEOUT {
                tracing::warn!(
                    follower = self.name,
                    "has not loaded its media; seeking anyway"
                );
                return;
            }
            tokio::time::sleep(LOAD_POLL).await;
        }
        let ms = since.elapsed().as_millis() as u64;
        if ms >= LOAD_POLL.as_millis() as u64 {
            tracing::debug!(follower = self.name, ms, "waited for the media to load");
        }
    }

    /// Sends `action`; logs and returns whether the follower accepted it.
    async fn send(&self, action: &Action) -> bool {
        let args = action.args();
        let call = self.service.action_with_args(
            &self.url,
            action.name(),
            args.iter().map(|(name, value)| (*name, value.as_str())),
        );
        let sent = Instant::now();
        let result = tokio::time::timeout(ACTION_TIMEOUT, call).await;
        let ms = sent.elapsed().as_millis() as u64;
        match result {
            Ok(Ok(_)) => {
                tracing::info!(follower = self.name, ms, "{}", action.describe());
                true
            }
            Ok(Err(e)) => {
                tracing::warn!(follower = self.name, ms, "{}: {e}", action.describe());
                false
            }
            Err(_) => {
                tracing::warn!(
                    follower = self.name,
                    ms,
                    "{}: no answer in time",
                    action.describe()
                );
                false
            }
        }
    }
}

/// A command for the followers, with what a seek needs to aim.
#[derive(Debug, Clone)]
pub struct Job {
    /// What the master was told.
    pub command: Command,
    /// When the master's position in a [`Command::Seek`] was sampled.
    pub sampled: Instant,
    /// Whether the master was playing then (its position moves on).
    pub playing: bool,
}

/// The next item a follower was given, and whether it took it.
#[derive(Debug, Clone, PartialEq)]
pub struct Next {
    /// Its URI.
    pub uri: String,
    /// Its metadata.
    pub metadata: Option<String>,
    /// Whether the follower accepted `SetNextAVTransportURI`.
    pub accepted: bool,
}

/// An AVTransport action on a follower (instance 0).
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// `SetAVTransportURI`.
    SetUri {
        /// `CurrentURI`.
        uri: String,
        /// `CurrentURIMetaData`.
        metadata: Option<String>,
    },
    /// `SetNextAVTransportURI`.
    SetNextUri {
        /// `NextURI`.
        uri: String,
        /// `NextURIMetaData`.
        metadata: Option<String>,
    },
    /// `Play` at speed 1.
    Play,
    /// `Pause`.
    Pause,
    /// `Stop`.
    Stop,
    /// `Seek` to a position in the track (`REL_TIME`).
    Seek(Duration),
}

impl Action {
    /// The UPnP action's name.
    pub fn name(&self) -> &'static str {
        match self {
            Action::SetUri { .. } => "SetAVTransportURI",
            Action::SetNextUri { .. } => "SetNextAVTransportURI",
            Action::Play => "Play",
            Action::Pause => "Pause",
            Action::Stop => "Stop",
            Action::Seek(_) => "Seek",
        }
    }

    /// Its arguments, in the order of the service description.
    pub fn args(&self) -> Vec<(&'static str, String)> {
        let mut args = vec![("InstanceID", "0".to_string())];
        match self {
            Action::SetUri { uri, metadata } => {
                args.push(("CurrentURI", uri.clone()));
                args.push(("CurrentURIMetaData", metadata.clone().unwrap_or_default()));
            }
            Action::SetNextUri { uri, metadata } => {
                args.push(("NextURI", uri.clone()));
                args.push(("NextURIMetaData", metadata.clone().unwrap_or_default()));
            }
            Action::Play => args.push(("Speed", "1".to_string())),
            Action::Pause | Action::Stop => {}
            Action::Seek(to) => {
                args.push(("Unit", "REL_TIME".to_string()));
                args.push(("Target", time::format(*to)));
            }
        }
        args
    }

    /// For the log: the name, and the URI or target.
    fn describe(&self) -> String {
        match self {
            Action::SetUri { uri, .. } | Action::SetNextUri { uri, .. } => {
                format!("{} {uri}", self.name())
            }
            Action::Seek(to) => format!("Seek {}", time::format(*to)),
            _ => self.name().to_string(),
        }
    }
}

/// The actions a follower needs for `command`, given the next item it was told about.
pub fn plan(command: &Command, next: Option<&Next>) -> Vec<Action> {
    match command {
        Command::SetUri { uri, metadata } => vec![Action::SetUri {
            uri: uri.clone(),
            metadata: metadata.clone(),
        }],
        Command::SetNextUri { uri, metadata } => vec![Action::SetNextUri {
            uri: uri.clone(),
            metadata: metadata.clone(),
        }],
        // A follower that took the next item goes on by itself; any other is given it.
        Command::NextTrack { uri } => match next {
            Some(next) if next.accepted && next.uri == *uri => Vec::new(),
            next => vec![
                Action::SetUri {
                    uri: uri.clone(),
                    metadata: next
                        .filter(|n| n.uri == *uri)
                        .and_then(|n| n.metadata.clone()),
                },
                Action::Play,
            ],
        },
        Command::Play => vec![Action::Play],
        Command::Pause => vec![Action::Pause],
        Command::Stop => vec![Action::Stop],
        // A follower's track ends by itself.
        Command::EndOfTrack => Vec::new(),
        Command::Seek { to, .. } => vec![Action::Seek(*to)],
    }
}

#[cfg(test)]
mod tests {
    use super::{Action, Next, plan};
    use crate::infer::Command;
    use std::time::Duration;

    fn next(uri: &str, accepted: bool) -> Next {
        Next {
            uri: uri.into(),
            metadata: Some("<DIDL-Lite/>".into()),
            accepted,
        }
    }

    #[test]
    fn commands_to_actions() {
        let set = Command::SetUri {
            uri: "http://h/a.flac".into(),
            metadata: None,
        };
        assert_eq!(
            plan(&set, None),
            vec![Action::SetUri {
                uri: "http://h/a.flac".into(),
                metadata: None
            }]
        );
        assert_eq!(plan(&Command::Play, None), vec![Action::Play]);
        assert_eq!(plan(&Command::Pause, None), vec![Action::Pause]);
        assert_eq!(plan(&Command::Stop, None), vec![Action::Stop]);
        assert_eq!(plan(&Command::EndOfTrack, None), vec![]);
        let seek = Command::Seek {
            to: Duration::from_secs(42),
            jump_secs: 30.0,
        };
        assert_eq!(
            plan(&seek, None),
            vec![Action::Seek(Duration::from_secs(42))]
        );
    }

    #[test]
    fn next_track_only_where_the_next_item_was_not_taken() {
        let command = Command::NextTrack {
            uri: "http://h/b.flac".into(),
        };
        assert_eq!(plan(&command, Some(&next("http://h/b.flac", true))), vec![]);
        let given = vec![
            Action::SetUri {
                uri: "http://h/b.flac".into(),
                metadata: Some("<DIDL-Lite/>".into()),
            },
            Action::Play,
        ];
        assert_eq!(plan(&command, Some(&next("http://h/b.flac", false))), given);
        // Another next item, or none: the URI without metadata.
        let bare = vec![
            Action::SetUri {
                uri: "http://h/b.flac".into(),
                metadata: None,
            },
            Action::Play,
        ];
        assert_eq!(plan(&command, Some(&next("http://h/c.flac", true))), bare);
        assert_eq!(plan(&command, None), bare);
    }

    #[test]
    fn arguments() {
        assert_eq!(
            Action::Seek(Duration::from_millis(83_250)).args(),
            vec![
                ("InstanceID", "0".to_string()),
                ("Unit", "REL_TIME".to_string()),
                ("Target", "0:01:23.250".to_string()),
            ]
        );
        assert_eq!(
            Action::SetUri {
                uri: "http://h/a?x=1&y=2".into(),
                metadata: None
            }
            .args(),
            vec![
                ("InstanceID", "0".to_string()),
                ("CurrentURI", "http://h/a?x=1&y=2".to_string()),
                ("CurrentURIMetaData", String::new()),
            ]
        );
        assert_eq!(
            Action::Play.args(),
            vec![("InstanceID", "0".to_string()), ("Speed", "1".to_string())]
        );
    }
}
