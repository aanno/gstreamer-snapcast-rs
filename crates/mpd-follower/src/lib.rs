//! `mpd-follower`: a room that plays whenever an MPD partition plays.
//!
//! It watches one partition (MPD's `idle`), reads the streams its outputs publish
//! (`streams`, or the `stream_*` attributes in `outputs`; `docs/upstream/mpd-stream.md`)
//! and plays the partition's stream with [`mpd_stream_player`]: Snapcast in sync with
//! the other rooms, httpd without. It follows the partition's state, whoever pressed
//! play. Design: `docs/claude/mpd-design.md`, "The client side".

use mpd_client::client::{CommandError, ConnectionEvent, Subsystem};
use mpd_client::{Client, commands, responses};
use mpd_partition::Backoff;
pub use mpd_partition::MpdAddress;
use mpd_stream_player::{Event, PlayState, Player, Settings, Stream, choose_playable};
use tokio::sync::mpsc;
use tokio::time::{Instant, sleep, sleep_until};
use tracing::{debug, info, warn};

/// The version, for `--version`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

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
    /// Whether Snapcast streams can play (`snapsrc` is installed); without, an
    /// httpd stream or the fallback plays instead.
    pub snapcast: bool,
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
        let delay = backoff.next_delay();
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
    let (client, mut changes) =
        mpd_partition::connect(&config.mpd, config.password.as_deref()).await?;
    backoff.reset();
    info!("connected to MPD {}", config.mpd);
    if let Some(partition) = &config.partition
        && !mpd_partition::join(&client, &mut changes, partition).await?
    {
        return Ok(());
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
        let endpoint = choose_playable(
            &streams,
            self.config.mpd.placeholder_host(),
            self.config.fallback_url.as_deref(),
            self.config.snapcast,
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
                None if !self.config.snapcast && state != PlayState::Stop => {
                    warn!("partition {partition} {state:?}: nothing to play without snapsrc")
                }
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
        let entries = mpd_partition::read_streams(&self.client, &mut self.has_streams).await?;
        Ok(entries
            .into_iter()
            .filter(|e| e.partition.as_deref().unwrap_or(partition) == partition)
            .map(|e| Stream {
                uri: e.uri,
                mime: e.mime,
                enabled: e.enabled,
            })
            .collect())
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
        let delay = self.retry_backoff.next_delay();
        info!("trying again in {delay:?}");
        self.retry = Some(Instant::now() + delay);
    }
}
