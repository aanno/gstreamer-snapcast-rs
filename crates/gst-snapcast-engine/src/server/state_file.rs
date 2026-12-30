//! The server's state on disk ([`super::ServerOptions::state_file`]): the
//! clients' names, volumes and latencies and the groups, as the C++ snapserver
//! keeps them in its `server.json`.
//!
//! snapcast-rs reads and writes no files: it takes the state to start with
//! (`ServerConfig::initial_state`) and reports every change
//! (`ServerEvent::StateChanged`, with a snapshot). This module is that
//! embedder's part. Saving runs off the server's event loop, in a task of its
//! own: the first change is written at once, the changes of the next
//! [`SAVE_INTERVAL`] go into one more write. A write replaces the file
//! atomically (a temporary file, then a rename), so a crash leaves the old or
//! the new state, never half of one.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use snapcast_server::state::ServerState;
use tokio::sync::watch;
use tracing::Instrument;

/// The least time between two writes; changes in between are combined.
pub(super) const SAVE_INTERVAL: Duration = Duration::from_millis(250);

/// The state saved in `path`, ready to start a server with; `None` if there is
/// none yet or it can't be read (with a warning). A file that isn't a state is
/// moved aside (`<name>.bad`), so the next save doesn't overwrite what may be
/// worth a look.
///
/// Streams are left out: they come back as their senders register them, and a
/// saved one nobody sends would be listed as idle. Every client is
/// disconnected until it connects again.
pub(super) fn load(path: &Path) -> Option<ServerState> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            tracing::info!(path = %path.display(), "No saved server state yet");
            return None;
        }
        Err(e) => {
            tracing::warn!(path = %path.display(), error = %e, "Cannot read the saved server state; starting without it");
            return None;
        }
    };
    let mut state: ServerState = match serde_json::from_slice(&bytes) {
        Ok(state) => state,
        Err(e) => {
            let bad = with_suffix(path, ".bad");
            let moved = std::fs::rename(path, &bad);
            tracing::warn!(
                path = %path.display(),
                error = %e,
                moved_to = %bad.display(),
                moved = moved.is_ok(),
                "The saved server state is not valid; starting without it"
            );
            return None;
        }
    };
    state.streams.clear();
    for client in state.clients.values_mut() {
        client.connected = false;
    }
    tracing::info!(
        path = %path.display(),
        clients = state.clients.len(),
        groups = state.groups.len(),
        "Loaded the saved server state"
    );
    Some(state)
}

/// Where the snapshots of [`ServerEvent::StateChanged`] go, to be saved in the
/// state file. Dropping it saves the last snapshot (if not saved yet) and ends
/// the saving task.
///
/// [`ServerEvent::StateChanged`]: snapcast_server::ServerEvent::StateChanged
pub(super) struct Saver(watch::Sender<Option<ServerState>>);

impl Saver {
    /// Starts saving into `path` on the engine's runtime, in `span`.
    pub(super) fn spawn(path: PathBuf, span: &tracing::Span) -> Self {
        let (tx, rx) = watch::channel(None);
        crate::runtime().spawn(save_loop(path, rx).instrument(span.clone()));
        Self(tx)
    }

    /// The state changed to `state`.
    pub(super) fn changed(&self, state: ServerState) {
        // Without receivers (the task ended) there is nothing to do.
        let _ = self.0.send(Some(state));
    }
}

/// Writes the newest snapshot after each change, at most every
/// [`SAVE_INTERVAL`], until the [`Saver`] is gone and the last one is written.
async fn save_loop(path: PathBuf, mut rx: watch::Receiver<Option<ServerState>>) {
    // `changed` reports a snapshot not saved yet even after the sender is gone.
    while rx.changed().await.is_ok() {
        let Some(state) = rx.borrow_and_update().clone() else {
            continue;
        };
        let target = path.clone();
        match tokio::task::spawn_blocking(move || save(&target, &state)).await {
            Ok(Ok(())) => tracing::trace!(path = %path.display(), "Saved the server state"),
            Ok(Err(e)) => {
                tracing::warn!(path = %path.display(), error = %e, "Cannot save the server state");
            }
            Err(e) => tracing::warn!(error = %e, "Saving the server state failed"),
        }
        tokio::time::sleep(SAVE_INTERVAL).await;
    }
}

/// Writes `state` into `path` atomically, creating its directory.
pub(super) fn save(path: &Path, state: &ServerState) -> std::io::Result<()> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    let json = serde_json::to_vec_pretty(state).map_err(std::io::Error::other)?;
    let tmp = with_suffix(path, ".tmp");
    {
        let mut file = std::fs::File::create(&tmp)?;
        file.write_all(&json)?;
        file.sync_all()?;
    }
    std::fs::rename(&tmp, path)
}

/// `path` with `suffix` appended to its file name (`server.json.tmp`).
fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use snapcast_server::state::{Client, ClientConfig, Group, StreamInfo};

    /// A fresh directory for one test.
    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("gst-snapcast-engine-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn state() -> ServerState {
        let mut state = ServerState::default();
        state.clients.insert(
            "kitchen".into(),
            Client {
                id: "kitchen".into(),
                host_name: "box".into(),
                mac: "00:11:22:33:44:55".into(),
                connected: true,
                config: ClientConfig {
                    name: "Kitchen".into(),
                    latency: 20,
                    ..ClientConfig::default()
                },
                info: Default::default(),
            },
        );
        state.groups.push(Group {
            id: "g1".into(),
            name: "Downstairs".into(),
            stream_id: "mpd-rooms".into(),
            muted: false,
            clients: vec!["kitchen".into()],
        });
        state.streams.push(StreamInfo {
            id: "mpd-rooms".into(),
            status: "playing".into(),
            uri: String::new(),
            properties: Default::default(),
        });
        state
    }

    #[test]
    fn a_saved_state_loads_without_streams_and_disconnected() {
        let dir = temp_dir("roundtrip");
        let path = dir.join("sub").join("server-1704.json");
        save(&path, &state()).unwrap();
        assert!(!with_suffix(&path, ".tmp").exists());

        let loaded = load(&path).unwrap();
        let client = &loaded.clients["kitchen"];
        assert_eq!(client.config.name, "Kitchen");
        assert_eq!(client.config.latency, 20);
        assert!(!client.connected);
        assert_eq!(loaded.groups[0].name, "Downstairs");
        assert_eq!(loaded.groups[0].stream_id, "mpd-rooms");
        assert!(loaded.streams.is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn no_file_is_no_state() {
        let dir = temp_dir("missing");
        assert!(load(&dir.join("server-1704.json")).is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_invalid_file_is_moved_aside() {
        let dir = temp_dir("invalid");
        let path = dir.join("server-1704.json");
        std::fs::write(&path, b"{ not json").unwrap();
        assert!(load(&path).is_none());
        assert!(!path.exists());
        assert_eq!(
            std::fs::read(with_suffix(&path, ".bad")).unwrap(),
            b"{ not json"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_saver_writes_the_last_snapshot() {
        let dir = temp_dir("saver");
        let path = dir.join("server-1704.json");
        let saver = Saver::spawn(path.clone(), &tracing::Span::none());
        let mut first = state();
        first.clients.get_mut("kitchen").unwrap().config.name = "First".into();
        saver.changed(first);
        let mut last = state();
        last.clients.get_mut("kitchen").unwrap().config.name = "Last".into();
        saver.changed(last);
        drop(saver);

        // The first write is at once, the last one after SAVE_INTERVAL.
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            let name = load(&path).map(|s| s.clients["kitchen"].config.name.clone());
            if name.as_deref() == Some("Last") {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "last snapshot not saved: {name:?}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
