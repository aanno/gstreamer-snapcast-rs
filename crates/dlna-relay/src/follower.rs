//! The followers: renderers that play what the master plays (`docs/dlna/dlna-relay.md`,
//! "How it works").
//!
//! Every follower has a task of its own with a queue, so a slow or absent follower
//! doesn't hold up the others, and each follower gets its actions in order. When there
//! is nothing to send, the task checks the follower every few seconds. The rules are
//! gmrender's relay's (`upnp_relay.h` on gmrender's branch `aanno/relay`):
//!
//! - **Join idle rooms, don't take over busy ones:** a follower gets the master's item
//!   only if it is idle (`STOPPED`, `NO_MEDIA_PRESENT`) or still plays what it was
//!   sent. A follower playing its own music keeps it, and leaves the group until it is
//!   idle again.
//! - **Late join:** a follower that is idle while the master plays (it came online,
//!   restarted, or its own music ended) gets the master's item, Play, and the master's
//!   position. One that was stopped by its own control point while in the group waits
//!   for the master's next item, so that its Stop sticks; unless it has no item at all
//!   any more (it restarted).
//! - **Realign:** a follower in the group that plays the master's item more than
//!   [`SEEK_TOLERANCE`] off the master's position is sent the master's position, at most
//!   [`MAX_REALIGNS`] times per item.
//! - Only followers in the group get the master's Play, Pause, Stop and Seek; a Seek
//!   only if the follower plays or pauses.
//! - **Sessions:** a follower that plays the master's Snapcast session (both say
//!   [`crate::renderer::SHARED_MEDIUM`]) gets no Pause and no Seek at all, neither the
//!   master's nor a late join's nor a realignment's: the session's Pause and Seek
//!   reach it already, and a second Seek moves the session for every room again
//!   (devcontainer, 2026-12-12: the relay deduced the next Seek from it, once a
//!   second). gmrender's `controls_are_shared()`, asked per follower.
//!
//! [`plan`] turns a deduced [`Command`] into AVTransport actions; it is pure.

use std::time::Duration;

use tokio::sync::{mpsc, watch};
use tokio::time::Instant;

use crate::infer::Command;
use crate::item::{mark, marked_by, same_item};
use crate::renderer::{Renderer, Transport};
use crate::time;

/// How often a follower is checked when there is nothing to send.
pub const CHECK_INTERVAL: Duration = Duration::from_secs(5);
/// How long a follower that was told to play may take to really play before it is sent
/// a position.
const PLAY_WAIT: Duration = Duration::from_secs(5);
/// How often a follower is asked whether it plays yet.
const PLAY_POLL: Duration = Duration::from_millis(200);
/// How long a renderer may take to carry out a Seek.
const SEEK_SETTLE: Duration = Duration::from_secs(1);
/// How far off the master's position a follower may be. Renderers report whole
/// seconds (gmrender does), the master's position is a sample a second old at most, and
/// a renderer's start isn't seen: less would chase rounding.
pub const SEEK_TOLERANCE: Duration = Duration::from_secs(2);
/// How often a follower is sent the master's position per item. Bounded, so a renderer
/// that can't seek (a stream) isn't sent a Seek every few seconds.
pub const MAX_REALIGNS: u32 = 2;
/// Calls that fail in a row until the follower counts as gone: it then joins anew when
/// it answers again.
const MAX_FAILURES: u32 = 3;
/// How soon a follower is checked after it was given an item or Play: whether it plays
/// in step shows then.
const QUICK_CHECK: Duration = Duration::from_secs(2);
/// How far ahead of the master's estimated position a follower is sent, on top of
/// [`WHOLE_SECONDS_BIAS`]: a renderer needs a moment after a Seek before it plays
/// again, and its position doesn't count that moment. Host test 30 (run 1): after each
/// late join or realignment the follower was 1–2 s behind, never ahead.
pub const SEEK_LEAD: Duration = Duration::from_millis(500);
/// What a master that reports whole seconds (gmrender cuts `RelTime`) is ahead of its
/// report on average: half a second.
pub const WHOLE_SECONDS_BIAS: Duration = Duration::from_millis(500);
/// How long the first check waits for the master's state.
const FIRST_STATE_WAIT: Duration = Duration::from_secs(2);

/// What the followers know of the master.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MasterView {
    /// Its item.
    pub uri: Option<String>,
    /// The metadata of [`MasterView::uri`].
    pub meta: Option<String>,
    /// Its next item (gapless).
    pub next_uri: Option<String>,
    /// The metadata of [`MasterView::next_uri`].
    pub next_meta: Option<String>,
    /// Whether it plays.
    pub playing: bool,
    /// Its last position sample: when, and where.
    pub position: Option<(Instant, Duration)>,
    /// Its Pause and Seek reach every room in its Snapcast session already
    /// ([`crate::renderer::SHARED_MEDIUM`]).
    pub shared: bool,
}

impl MasterView {
    /// Where a follower should be sent at `at` to play in step with the master: its
    /// position, plus [`WHOLE_SECONDS_BIAS`] if it reports whole seconds, plus
    /// [`SEEK_LEAD`].
    pub fn seek_target_at(&self, at: Instant) -> Option<Duration> {
        let (_, sampled) = self.position?;
        let bias = if sampled.subsec_nanos() == 0 {
            WHOLE_SECONDS_BIAS
        } else {
            Duration::ZERO
        };
        Some(self.position_at(at)? + bias + SEEK_LEAD)
    }

    /// The master's position at `at`, from its last sample.
    pub fn position_at(&self, at: Instant) -> Option<Duration> {
        let (then, pos) = self.position?;
        Some(if self.playing {
            pos + at.saturating_duration_since(then)
        } else {
            pos
        })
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

/// What a follower's task is given.
pub enum Msg<R> {
    /// A command for it.
    Job(Job),
    /// The same renderer at a new address (it restarted on another port): the follower
    /// is new to the group.
    Moved(R),
}

/// A running follower's task.
pub struct Handle<R> {
    tx: mpsc::UnboundedSender<Msg<R>>,
    absent: watch::Receiver<bool>,
}

impl<R> Handle<R> {
    /// Queues `job`. A follower's task ends only with the relay.
    pub fn send(&self, job: Job) {
        let _ = self.tx.send(Msg::Job(job));
    }

    /// The follower answers at a new address now.
    pub fn moved(&self, renderer: R) {
        let _ = self.tx.send(Msg::Moved(renderer));
    }

    /// Whether the follower doesn't answer (3 calls in a row): it is
    /// searched for more often then.
    pub fn absent(&self) -> bool {
        *self.absent.borrow()
    }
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

/// A renderer that follows the master, and what the relay knows about it.
pub struct Follower<R> {
    renderer: R,
    master: watch::Receiver<MasterView>,
    /// The relay's mark in the items it sends (the master's UDN).
    mark_id: String,
    /// It plays the master's items.
    joined: bool,
    /// It left the group by its own control point's Stop: it waits for the master's
    /// next item.
    stopped_by_own: bool,
    /// The item it was sent last.
    sent_uri: Option<String>,
    /// The next item it was sent.
    next: Option<Next>,
    /// Checks in a row it was idle while in the group and the master played.
    idle_checks: u32,
    /// Seeks to the master's position since the last item it was sent.
    realigns: u32,
    /// Calls that failed in a row.
    failures: u32,
    /// Whether it counts as gone (shown to the relay).
    absent: watch::Sender<bool>,
}

impl<R: Renderer> Follower<R> {
    /// A follower `renderer`, which learns the master's state from `master`, and marks
    /// the items it sends with `mark_id` (the master's UDN: a relay is known by its
    /// master).
    pub fn new(renderer: R, master: watch::Receiver<MasterView>, mark_id: &str) -> Self {
        Follower {
            renderer,
            master,
            mark_id: mark_id.to_string(),
            joined: false,
            stopped_by_own: false,
            sent_uri: None,
            next: None,
            idle_checks: 0,
            realigns: 0,
            failures: 0,
            absent: watch::channel(false).0,
        }
    }

    /// Starts the follower's task; it ends when the handle is dropped.
    pub fn spawn(self) -> Handle<R> {
        let (tx, rx) = mpsc::unbounded_channel();
        let absent = self.absent.subscribe();
        tokio::spawn(self.serve(rx));
        Handle { tx, absent }
    }

    fn name(&self) -> &str {
        self.renderer.name()
    }

    async fn serve(mut self, mut jobs: mpsc::UnboundedReceiver<Msg<R>>) {
        // A new follower may join right away, once the master's state is known.
        let _ = tokio::time::timeout(FIRST_STATE_WAIT, self.master.changed()).await;
        self.check(&jobs).await;
        let mut next_check = Instant::now() + CHECK_INTERVAL;
        loop {
            tokio::select! {
                msg = jobs.recv() => match msg {
                    Some(Msg::Moved(renderer)) => {
                        tracing::info!(follower = renderer.name(), "answers at a new address: it joins anew");
                        self.renderer = renderer;
                        self.failures = 0;
                        self.absent.send_replace(false);
                        self.forget();
                        self.check(&jobs).await;
                        next_check = Instant::now() + CHECK_INTERVAL;
                    }
                    Some(Msg::Job(job)) => {
                        let starts = matches!(
                            job.command,
                            Command::SetUri { .. } | Command::NextTrack { .. } | Command::Play
                        );
                        self.handle(job).await;
                        if starts {
                            next_check = next_check.min(Instant::now() + QUICK_CHECK);
                        }
                    }
                    None => break,
                },
                _ = tokio::time::sleep_until(next_check) => {
                    self.check(&jobs).await;
                    next_check = Instant::now() + CHECK_INTERVAL;
                }
            }
        }
    }

    /// Counts a call's result: [`MAX_FAILURES`] in a row and the follower is
    /// forgotten, so that it joins anew when it is back.
    fn counted<T>(&mut self, result: Result<T, crate::master::BoxError>, what: &str) -> Option<T> {
        match result {
            Ok(value) => {
                if self.failures >= MAX_FAILURES {
                    tracing::info!(follower = self.name(), "answers again");
                    self.absent.send_replace(false);
                }
                self.failures = 0;
                Some(value)
            }
            Err(e) => {
                self.failures += 1;
                if self.failures <= MAX_FAILURES {
                    tracing::warn!(follower = self.name(), "{what}: {e}");
                }
                if self.failures == MAX_FAILURES {
                    tracing::warn!(
                        follower = self.name(),
                        "doesn't answer: it joins anew when it is back"
                    );
                    self.forget();
                    self.absent.send_replace(true);
                }
                None
            }
        }
    }

    async fn transport(&mut self) -> Option<Transport> {
        let result = self.renderer.transport().await;
        self.counted(result, "GetTransportInfo/GetMediaInfo")
    }

    async fn position(&mut self) -> Option<Duration> {
        let result = self.renderer.position().await;
        self.counted(result, "GetPositionInfo").flatten()
    }

    /// Sends `action` (an item marked as this relay's); logs, and returns whether the
    /// follower accepted it.
    async fn act(&mut self, action: Action) -> bool {
        let action = match action {
            Action::SetUri { uri, metadata } => Action::SetUri {
                uri,
                metadata: metadata.map(|m| mark(&m, &self.mark_id)),
            },
            Action::SetNextUri { uri, metadata } => Action::SetNextUri {
                uri,
                metadata: metadata.map(|m| mark(&m, &self.mark_id)),
            },
            action => action,
        };
        let sent = Instant::now();
        let result = self.renderer.act(&action).await;
        let ms = sent.elapsed().as_millis() as u64;
        let ok = result.is_ok();
        if ok {
            tracing::info!(follower = self.name(), ms, "{}", action.describe());
        }
        self.counted(result, &action.describe());
        ok
    }

    /// Forgets the follower's history: it is new to the group.
    fn forget(&mut self) {
        self.joined = false;
        self.stopped_by_own = false;
        self.sent_uri = None;
        self.next = None;
        self.idle_checks = 0;
        self.realigns = 0;
    }

    /// Does the follower play what it was sent last (or the next item it took)? Also
    /// when another control point sent it the same item under another address of the
    /// server.
    fn plays_what_was_sent(&self, uri: &str) -> bool {
        self.sent_uri
            .as_deref()
            .is_some_and(|sent| same_item(sent, uri))
            || self
                .next
                .as_ref()
                .is_some_and(|next| next.accepted && same_item(&next.uri, uri))
    }

    /// Does the follower play the master's Snapcast session? Then the master's Pause and
    /// Seek reach it through the session.
    fn shares_session(&self, transport: &Transport) -> bool {
        transport.shared && self.master.borrow().shared
    }

    /// Does the follower play an item this relay sent it, maybe before the relay was
    /// restarted?
    fn plays_ours(&self, transport: &Transport) -> bool {
        marked_by(&transport.meta, &self.mark_id)
    }

    async fn handle(&mut self, job: Job) {
        if let Command::SetUri { uri, metadata } = &job.command {
            return self.handle_set_uri(uri, metadata.clone()).await;
        }
        if !self.joined {
            if !matches!(job.command, Command::EndOfTrack) {
                tracing::debug!(follower = self.name(), command = ?job.command, "not in the group: skipped");
            }
            return;
        }
        // What the follower plays now: its own control point may have given it
        // something else since the last check, and then the master's transport is none
        // of its business.
        let transport = if matches!(
            job.command,
            Command::Play | Command::Pause | Command::Stop | Command::Seek { .. }
        ) {
            let Some(transport) = self.transport().await else {
                return;
            };
            if !transport.is_idle() && !self.plays_what_was_sent(&transport.uri) {
                self.leave("it plays something of its own");
                return;
            }
            Some(transport)
        } else {
            None
        };
        let idle = transport.as_ref().is_some_and(Transport::is_idle);
        let shared = transport.as_ref().is_some_and(|t| self.shares_session(t));
        for action in plan(&job.command, self.next.as_ref()) {
            match action {
                Action::Seek(_) | Action::Stop if idle => {
                    tracing::debug!(follower = self.name(), command = ?job.command, "idle: skipped");
                }
                Action::Seek(_) | Action::Pause if shared && !idle => {
                    tracing::debug!(follower = self.name(), command = ?job.command, "in the master's session: it got it from there");
                }
                Action::Seek(to) => self.seek(to, &job).await,
                // An idle follower was stopped by its own control point while the master
                // played: it leaves the group now, before the master's Play would start
                // it again (a check would see it only later).
                Action::Pause if idle => {
                    self.leave("stopped by its own control point");
                    self.stopped_by_own = true;
                }
                Action::SetNextUri { uri, metadata } => {
                    let accepted = self
                        .act(Action::SetNextUri {
                            uri: uri.clone(),
                            metadata: metadata.clone(),
                        })
                        .await;
                    self.next = Some(Next {
                        uri,
                        metadata,
                        accepted,
                    });
                }
                action => {
                    self.act(action).await;
                }
            }
        }
        if let Command::NextTrack { uri } = &job.command {
            // Whether it went on by itself or was sent the item: that is its item now.
            self.sent_uri = Some(uri.clone());
            self.next = None;
            self.realigns = 0;
        }
    }

    /// The master's item, for a follower that should play it now.
    async fn handle_set_uri(&mut self, uri: &str, metadata: Option<String>) {
        let Some(transport) = self.transport().await else {
            return;
        };
        if !self.joined && !transport.is_idle() && same_item(&transport.uri, uri) {
            // It plays this item already (the relay was restarted, and the master's
            // first event repeats its item): sent again, it would start over.
            self.adopt(&transport.uri);
        } else if transport.is_idle() || (self.joined && self.plays_what_was_sent(&transport.uri)) {
            self.join(uri, metadata).await;
        } else if self.plays_ours(&transport) {
            // Not in the group as far as the relay knows (it was restarted), but it
            // plays what the relay sent it: it is.
            tracing::info!(
                follower = self.name(),
                "plays what this relay sent it: it stays in the group"
            );
            self.join(uri, metadata).await;
        } else {
            self.leave("it plays something of its own");
            self.stopped_by_own = false;
            tracing::info!(
                follower = self.name(),
                state = transport.state,
                "busy: left alone"
            );
        }
    }

    async fn join(&mut self, uri: &str, metadata: Option<String>) {
        if !self.joined {
            tracing::info!(follower = self.name(), "joins");
        }
        self.joined = true;
        self.stopped_by_own = false;
        self.idle_checks = 0;
        self.realigns = 0;
        self.sent_uri = Some(uri.to_string());
        self.next = None;
        self.act(Action::SetUri {
            uri: uri.to_string(),
            metadata,
        })
        .await;
    }

    fn leave(&mut self, why: &str) {
        if self.joined {
            tracing::info!(follower = self.name(), "leaves the group: {why}");
        }
        self.joined = false;
    }

    /// The master's Seek, for a follower that plays or pauses. One that has just been
    /// told to play is given time to start, or it may lose the Seek.
    async fn seek(&mut self, to: Duration, job: &Job) {
        if self
            .transport()
            .await
            .is_some_and(|transport| transport.state == "PLAYING")
        {
            self.wait_until_playing().await;
        }
        // The target is the master's position when it was sampled; by now the master
        // has played on.
        let to = if job.playing {
            to + job.sampled.elapsed()
        } else {
            to
        };
        self.act(Action::Seek(to)).await;
    }

    /// Nothing to send for a while: is the follower still with the group, or should it
    /// join?
    async fn check(&mut self, jobs: &mpsc::UnboundedReceiver<Msg<R>>) {
        let Some(transport) = self.transport().await else {
            return;
        };
        // The master's state first, then the queue: a command the master's state shows
        // is queued before that state is published. With commands queued, they decide
        // (else a late join would repeat them).
        let master = self.master.borrow().clone();
        if !jobs.is_empty() {
            return;
        }
        let master_plays = master.playing && master.uri.is_some();

        // A follower without an item lost it (it restarted): new to the group.
        if self.joined && transport.uri.is_empty() {
            tracing::info!(
                follower = self.name(),
                "has no item any more: it joins anew"
            );
            self.forget();
        }
        // Stopped by its own control point, then restarted between two checks (so it
        // never counted as gone; host test 30, B6): gmrender keeps its item after a
        // Stop and has none after a restart. Its Stop was the old process's.
        if !self.joined && self.stopped_by_own && transport.uri.is_empty() {
            tracing::info!(
                follower = self.name(),
                "has no item any more: its own Stop no longer holds"
            );
            self.stopped_by_own = false;
        }

        if self.joined {
            if self.plays_what_was_sent(&transport.uri) {
                // A gapless switch: the next item is its item now.
                if let Some(next) = self
                    .next
                    .take_if(|next| same_item(&next.uri, &transport.uri))
                {
                    self.sent_uri = Some(next.uri);
                    self.realigns = 0;
                }
                // Idle while the master plays: stopped by its own control point. Twice
                // in a row, because at the end of a track the follower may be a moment
                // earlier.
                if transport.is_idle() && master_plays {
                    self.idle_checks += 1;
                    if self.idle_checks >= 2 {
                        self.leave("stopped by its own control point");
                        self.stopped_by_own = true;
                    }
                } else {
                    self.idle_checks = 0;
                    self.realign_if_off(&transport, &master).await;
                }
            } else if !transport.is_idle() {
                self.leave("it plays something of its own");
            } else if master_plays {
                self.leave("stopped by its own control point");
                self.stopped_by_own = true;
            }
        } else if !transport.is_idle() {
            // It plays something of its own now: its earlier Stop no longer matters.
            // When its own music ends (or is stopped), it joins right away.
            self.stopped_by_own = false;
            // Unless it is the relay's music after all: the relay was restarted and has
            // forgotten what it sent.
            if let Some(uri) = master.uri.as_deref().filter(|_| master_plays) {
                if same_item(&transport.uri, uri) {
                    self.adopt(&transport.uri);
                } else if self.plays_ours(&transport) {
                    self.join_late("plays what this relay sent it before").await;
                }
            }
        } else if master_plays && !self.stopped_by_own {
            self.join_late("idle while the master plays").await;
        }
    }

    /// A follower that plays the master's item already (from before the relay was
    /// restarted): in the group again, without sending it anything. A realignment
    /// follows if it is off the master's position.
    fn adopt(&mut self, current: &str) {
        tracing::info!(
            follower = self.name(),
            "plays the master's item: in the group again"
        );
        self.joined = true;
        self.stopped_by_own = false;
        self.idle_checks = 0;
        self.realigns = 0;
        self.sent_uri = Some(current.to_string());
        self.next = None;
    }

    /// A follower that is idle while the master plays joins right away: the master's
    /// item, Play, and the master's position once it plays.
    async fn join_late(&mut self, why: &str) {
        let master = self.master.borrow().clone();
        let Some(uri) = master.uri else {
            return;
        };
        tracing::info!(follower = self.name(), "{why}: it joins now");
        self.join(&uri, master.meta).await;
        if let Some(next_uri) = master.next_uri {
            let accepted = self
                .act(Action::SetNextUri {
                    uri: next_uri.clone(),
                    metadata: master.next_meta.clone(),
                })
                .await;
            self.next = Some(Next {
                uri: next_uri,
                metadata: master.next_meta,
                accepted,
            });
        }
        if !self.act(Action::Play).await {
            return;
        }
        if self.wait_until_playing().await {
            // In the master's session, it is where the master is already.
            match self.transport().await {
                Some(transport) if self.shares_session(&transport) => {
                    tracing::info!(follower = self.name(), "in the master's session: no Seek");
                }
                Some(_) => self.seek_to_master().await,
                None => {}
            }
        }
    }

    /// Waits until the follower plays: until its position is past 0, at most
    /// [`PLAY_WAIT`]. A renderer says `PLAYING` as soon as it accepted Play, but a Seek
    /// before it really plays may be lost (gmrender answers it with success and doesn't
    /// seek). The duration is no sign: a renderer keeps it after Stop (gmrender does).
    async fn wait_until_playing(&mut self) -> bool {
        let since = Instant::now();
        loop {
            if self
                .position()
                .await
                .is_some_and(|position| !position.is_zero())
            {
                let ms = since.elapsed().as_millis() as u64;
                if ms >= PLAY_POLL.as_millis() as u64 {
                    tracing::debug!(follower = self.name(), ms, "waited until it played");
                }
                return true;
            }
            if since.elapsed() >= PLAY_WAIT {
                tracing::info!(
                    follower = self.name(),
                    "doesn't play yet: it starts at the beginning"
                );
                return false;
            }
            tokio::time::sleep(PLAY_POLL).await;
        }
    }

    /// Sends the follower the master's position; checks that the Seek took, and sends
    /// it once more if not.
    async fn seek_to_master(&mut self) {
        self.realigns += 1;
        for attempt in 1..=2 {
            let Some(target) = self.master.borrow().seek_target_at(Instant::now()) else {
                break;
            };
            tracing::info!(
                follower = self.name(),
                "to the master's position {}{}",
                time::format(target),
                if attempt > 1 { " (again)" } else { "" }
            );
            if !self.act(Action::Seek(target)).await {
                break;
            }
            tokio::time::sleep(SEEK_SETTLE).await;
            match self.distance().await {
                Some(off) if off > SEEK_TOLERANCE => tracing::info!(
                    follower = self.name(),
                    off_secs = off.as_secs_f64(),
                    "off the master"
                ),
                _ => break,
            }
        }
    }

    /// How far the follower is off the master, if both report a position.
    async fn distance(&mut self) -> Option<Duration> {
        let own = self.position().await?;
        let master = self.master.borrow().position_at(Instant::now())?;
        Some(own.abs_diff(master))
    }

    /// A follower in the group that plays the master's item, but more than
    /// [`SEEK_TOLERANCE`] off its position, is sent the master's position again: a Seek
    /// got lost, the follower drifted (after a pause, host test 29), or another control
    /// point sent it the item or seeked it. At most [`MAX_REALIGNS`] times per item.
    async fn realign_if_off(&mut self, transport: &Transport, master: &MasterView) {
        if !master.playing
            || transport.state != "PLAYING"
            || !master
                .uri
                .as_deref()
                .is_some_and(|uri| same_item(uri, &transport.uri))
            || self.realigns >= MAX_REALIGNS
            || self.shares_session(transport)
        {
            return;
        }
        let Some(off) = self.distance().await else {
            return;
        };
        if off <= SEEK_TOLERANCE {
            return;
        }
        tracing::info!(
            follower = self.name(),
            off_secs = off.as_secs_f64(),
            "plays the master's item, but off its position"
        );
        self.seek_to_master().await;
    }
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
    pub fn describe(&self) -> String {
        match self {
            Action::SetUri { uri, .. } | Action::SetNextUri { uri, .. } => {
                format!("{} {uri}", self.name())
            }
            Action::Seek(to) => format!("Seek {}", time::format(*to)),
            _ => self.name().to_string(),
        }
    }
}

/// The actions a follower in the group needs for `command`, given the next item it was
/// told about.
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
    use super::{Action, CHECK_INTERVAL, Follower, Handle, Job, MasterView, Next, plan};
    use crate::infer::Command;
    use crate::master::BoxError;
    use crate::renderer::{Renderer, Transport};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;
    use tokio::sync::watch;
    use tokio::time::Instant;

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

    /// The master's position in the view: frozen while it doesn't play.
    #[test]
    fn seek_target_leads_the_master() {
        let at = Instant::now();
        let whole = MasterView {
            playing: true,
            position: Some((at, Duration::from_secs(10))),
            ..Default::default()
        };
        // Whole seconds: half a second for the cut, half a second for the follower.
        assert_eq!(
            whole.seek_target_at(at + Duration::from_secs(3)),
            Some(Duration::from_secs(14))
        );
        let fractions = MasterView {
            position: Some((at, Duration::from_millis(10_250))),
            ..whole
        };
        assert_eq!(
            fractions.seek_target_at(at + Duration::from_secs(3)),
            Some(Duration::from_millis(13_750))
        );
        assert_eq!(MasterView::default().seek_target_at(at), None);
    }

    #[test]
    fn master_position() {
        let at = Instant::now();
        let mut view = MasterView {
            playing: true,
            position: Some((at, Duration::from_secs(10))),
            ..Default::default()
        };
        assert_eq!(
            view.position_at(at + Duration::from_secs(3)),
            Some(Duration::from_secs(13))
        );
        view.playing = false;
        assert_eq!(
            view.position_at(at + Duration::from_secs(3)),
            Some(Duration::from_secs(10))
        );
    }

    /* The rules, with a fake renderer and the tokio clock paused: time moves only
     * when every task waits, so a test runs in no time and in a fixed order. Ported
     * from gmrender's src/test_relay.c (branch aanno/relay). */

    #[derive(Debug, Default)]
    struct FakeState {
        state: String,
        uri: String,
        meta: String,
        /// "set_uri A; play; seek 0:01:15.000; ..."
        calls: Vec<String>,
        /// Every call fails.
        fail: bool,
        /// It plays the master's Snapcast session (`PlayMedium`).
        shared: bool,
        /// Its position when it last started, paused or seeked, and when that was.
        position: Duration,
        since: Option<Instant>,
        /// Position queries it answers with 0 before it really plays.
        slow_start: u32,
        /// Seeks it ignores (and answers with success).
        lose_seeks: u32,
    }

    /// A fake renderer: it records the calls it gets, and acts on them as a renderer
    /// would.
    #[derive(Clone)]
    struct Fake(Arc<Mutex<FakeState>>);

    impl Fake {
        fn new(state: &str, uri: &str) -> Self {
            Fake(Arc::new(Mutex::new(FakeState {
                state: state.into(),
                uri: uri.into(),
                ..Default::default()
            })))
        }

        /// Its own control point: a state and/or its own item.
        fn set(&self, state: Option<&str>, uri: Option<&str>) {
            let mut f = self.0.lock().unwrap();
            if let Some(state) = state {
                f.state = state.into();
            }
            if let Some(uri) = uri {
                f.uri = uri.into();
                f.meta = String::new();
            }
        }

        /// It plays `uri` with `meta` (e.g. sent by an earlier relay).
        fn play_meta(&self, uri: &str, meta: &str) {
            self.with(|f| {
                f.state = "PLAYING".into();
                f.uri = uri.into();
                f.meta = meta.into();
                f.since = Some(Instant::now());
            });
        }

        /// The calls since the last time.
        fn calls(&self) -> String {
            std::mem::take(&mut self.0.lock().unwrap().calls).join("; ")
        }

        fn with(&self, change: impl FnOnce(&mut FakeState)) {
            change(&mut self.0.lock().unwrap());
        }
    }

    impl FakeState {
        fn now(&self) -> Duration {
            match self.since {
                Some(since) if self.state == "PLAYING" => self.position + since.elapsed(),
                _ => self.position,
            }
        }
    }

    impl Renderer for Fake {
        fn name(&self) -> &str {
            "fake"
        }

        async fn transport(&self) -> Result<Transport, BoxError> {
            let f = self.0.lock().unwrap();
            if f.fail {
                return Err("unreachable".into());
            }
            Ok(Transport {
                state: f.state.clone(),
                uri: f.uri.clone(),
                meta: f.meta.clone(),
                shared: f.shared,
            })
        }

        async fn position(&self) -> Result<Option<Duration>, BoxError> {
            let mut f = self.0.lock().unwrap();
            if f.fail {
                return Err("unreachable".into());
            }
            if f.slow_start > 0 {
                f.slow_start -= 1;
                return Ok(Some(Duration::ZERO));
            }
            Ok(Some(f.now()))
        }

        async fn act(&self, action: &Action) -> Result<(), BoxError> {
            let mut f = self.0.lock().unwrap();
            if f.fail {
                return Err("unreachable".into());
            }
            let call = match action {
                Action::SetUri { uri, metadata } => {
                    f.uri = uri.clone();
                    f.meta = metadata.clone().unwrap_or_default();
                    f.position = Duration::ZERO;
                    f.since = Some(Instant::now());
                    format!("set_uri {uri}")
                }
                Action::SetNextUri { uri, .. } => format!("set_next {uri}"),
                Action::Play => {
                    f.position = f.now();
                    f.state = "PLAYING".into();
                    f.since = Some(Instant::now());
                    "play".into()
                }
                Action::Pause => {
                    f.position = f.now();
                    f.state = "PAUSED_PLAYBACK".into();
                    "pause".into()
                }
                Action::Stop => {
                    f.state = "STOPPED".into();
                    f.position = Duration::ZERO;
                    "stop".into()
                }
                Action::Seek(to) => {
                    if f.lose_seeks > 0 {
                        f.lose_seeks -= 1;
                    } else {
                        f.position = *to;
                        f.since = Some(Instant::now());
                    }
                    format!("seek {}", crate::time::format(*to))
                }
            };
            f.calls.push(call);
            Ok(())
        }
    }

    /// The master's UDN: the relay's mark.
    const MASTER: &str = "uuid:master";

    /// The master, as the relay sees it, and the follower's queue.
    struct Group {
        master: watch::Sender<MasterView>,
        follower: Handle<Fake>,
    }

    impl Group {
        /// A group with `fake` as its follower, after its first checks.
        async fn new(fake: &Fake) -> Self {
            Self::with_master(fake, MasterView::default()).await
        }

        async fn with_master(fake: &Fake, view: MasterView) -> Self {
            let (master, rx) = watch::channel(view);
            let follower = Follower::new(fake.clone(), rx, MASTER).spawn();
            let group = Group { master, follower };
            settle().await;
            group
        }

        /// The master was told `command` (and its state shows it).
        fn command(&self, command: Command) {
            self.follower.send(Job {
                command: command.clone(),
                sampled: Instant::now(),
                playing: self.master.borrow().playing,
            });
            self.master.send_modify(|view| match command {
                Command::SetUri { uri, metadata } => {
                    view.uri = Some(uri);
                    view.meta = metadata;
                    view.position = None;
                }
                Command::Play => {
                    view.playing = true;
                    view.position
                        .get_or_insert((Instant::now(), Duration::ZERO));
                }
                Command::Pause | Command::Stop | Command::EndOfTrack => view.playing = false,
                _ => {}
            });
        }

        fn set_uri(&self, uri: &str) {
            self.command(Command::SetUri {
                uri: uri.into(),
                metadata: None,
            });
        }

        /// The master plays at `pos` now.
        fn master_at(&self, pos: Duration) {
            self.master
                .send_modify(|view| view.position = Some((Instant::now(), pos)));
        }
    }

    /// Lets the follower handle what is queued (time is paused: nothing else moves).
    async fn flush() {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }

    /// Lets the follower check itself a few times.
    async fn settle() {
        tokio::time::sleep(CHECK_INTERVAL * 3).await;
    }

    fn secs(s: u64) -> Duration {
        Duration::from_secs(s)
    }

    fn master_playing_at(pos: Duration) -> MasterView {
        MasterView {
            uri: Some("http://a".into()),
            playing: true,
            position: Some((Instant::now(), pos)),
            ..Default::default()
        }
    }

    #[tokio::test(start_paused = true)]
    async fn idle_follower_joins() {
        let f = Fake::new("STOPPED", "");
        let g = Group::new(&f).await;
        assert_eq!(f.calls(), "", "the master plays nothing");

        g.set_uri("http://a");
        g.command(Command::Play);
        flush().await;
        assert_eq!(f.calls(), "set_uri http://a; play");

        g.command(Command::Pause);
        g.command(Command::Seek {
            to: secs(60),
            jump_secs: 60.0,
        });
        g.command(Command::Stop);
        flush().await;
        assert_eq!(f.calls(), "pause; seek 0:01:00.000; stop");
    }

    #[tokio::test(start_paused = true)]
    async fn busy_follower_is_left_alone() {
        let f = Fake::new("PLAYING", "http://own");
        let g = Group::new(&f).await;
        g.set_uri("http://a");
        g.command(Command::Play);
        g.command(Command::Pause);
        settle().await;
        assert_eq!(f.calls(), "", "neither the item nor Play nor Pause");

        // Its own music ends: it joins right away.
        f.set(Some("STOPPED"), None);
        g.command(Command::Play);
        settle().await;
        let calls = f.calls();
        assert!(calls.starts_with("set_uri http://a; play"), "{calls}");
    }

    #[tokio::test(start_paused = true)]
    async fn follower_with_its_own_track_leaves() {
        let f = Fake::new("STOPPED", "");
        let g = Group::new(&f).await;
        g.set_uri("http://a");
        g.command(Command::Play);
        flush().await;
        assert_eq!(f.calls(), "set_uri http://a; play");

        // Its own control point gives it another track.
        f.set(Some("PLAYING"), Some("http://own"));
        settle().await;
        g.set_uri("http://b");
        g.command(Command::Play);
        settle().await;
        assert_eq!(f.calls(), "");
    }

    #[tokio::test(start_paused = true)]
    async fn late_joiner_gets_the_position() {
        let f = Fake::new("NO_MEDIA_PRESENT", "");
        let _g = Group::with_master(&f, master_playing_at(secs(75))).await;
        let calls = f.calls();
        assert!(
            calls.starts_with("set_uri http://a; play; seek 0:01:1"),
            "{calls}"
        );
        assert_eq!(calls.matches("seek").count(), 1, "in step: {calls}");
    }

    #[tokio::test(start_paused = true)]
    async fn slow_late_joiner_gets_the_position() {
        let f = Fake::new("STOPPED", "");
        f.with(|f| f.slow_start = 3); // says PLAYING, but doesn't play yet
        let _g = Group::with_master(&f, master_playing_at(secs(75))).await;
        let calls = f.calls();
        assert!(
            calls.starts_with("set_uri http://a; play; seek "),
            "{calls}"
        );
        assert_eq!(calls.matches("seek").count(), 1, "{calls}");
    }

    #[tokio::test(start_paused = true)]
    async fn lost_seek_is_sent_again() {
        let f = Fake::new("STOPPED", "");
        f.with(|f| f.lose_seeks = 1);
        let _g = Group::with_master(&f, master_playing_at(secs(75))).await;
        let calls = f.calls();
        assert_eq!(calls.matches("seek").count(), 2, "{calls}");
    }

    #[tokio::test(start_paused = true)]
    async fn drifted_follower_is_realigned_at_most_twice() {
        let f = Fake::new("STOPPED", "");
        let g = Group::new(&f).await;
        g.set_uri("http://a");
        g.command(Command::Play);
        settle().await;
        assert_eq!(f.calls(), "set_uri http://a; play", "in step: nothing more");

        // It drifts (it came out of a pause a few seconds off, host test 29).
        let drift = |f: &Fake| f.with(|f| f.position += secs(4));
        drift(&f);
        settle().await;
        let calls = f.calls();
        assert_eq!(calls.matches("seek").count(), 1, "{calls}");
        drift(&f);
        settle().await;
        assert_eq!(f.calls().matches("seek").count(), 1);
        drift(&f);
        settle().await;
        assert_eq!(f.calls(), "", "twice per item at most");

        // The next item: realigned again if needed.
        g.set_uri("http://b");
        g.command(Command::Play);
        flush().await;
        f.calls();
        drift(&f);
        settle().await;
        assert_eq!(f.calls().matches("seek").count(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn seek_to_an_idle_follower_is_not_sent() {
        let f = Fake::new("STOPPED", "");
        let g = Group::new(&f).await;
        g.set_uri("http://a");
        g.command(Command::Play);
        flush().await;
        f.calls();
        // Its own control point stops it; the master seeks before the next check.
        f.set(Some("STOPPED"), None);
        let before = Instant::now();
        g.command(Command::Seek {
            to: secs(60),
            jump_secs: 60.0,
        });
        g.command(Command::Pause);
        flush().await;
        assert_eq!(f.calls(), "", "no Seek, and the queue went on");
        assert!(before.elapsed() < Duration::from_secs(1), "no waiting");
    }

    /// Its own control point gives it its own music, and the master stops before a
    /// check sees it (devcontainer e2e): its own music is left alone.
    #[tokio::test(start_paused = true)]
    async fn own_music_is_not_stopped_by_the_master() {
        let f = Fake::new("STOPPED", "");
        let g = Group::new(&f).await;
        g.set_uri("http://a");
        g.command(Command::Play);
        flush().await;
        f.calls();
        f.set(Some("PLAYING"), Some("http://own"));
        g.command(Command::Stop);
        g.command(Command::Play);
        g.command(Command::Pause);
        settle().await;
        assert_eq!(f.calls(), "");
    }

    /// Stopped by its own control point, then the master pauses and plays again before
    /// a check sees it (devcontainer e2e): its Stop sticks.
    #[tokio::test(start_paused = true)]
    async fn own_stop_sticks_through_pause_and_play() {
        let f = Fake::new("STOPPED", "");
        let g = Group::new(&f).await;
        g.set_uri("http://a");
        g.command(Command::Play);
        flush().await;
        f.calls();
        f.set(Some("STOPPED"), None);
        g.command(Command::Pause);
        g.command(Command::Play);
        settle().await;
        assert_eq!(f.calls(), "");
    }

    #[tokio::test(start_paused = true)]
    async fn own_stop_sticks_until_the_next_item() {
        let f = Fake::new("STOPPED", "");
        let g = Group::new(&f).await;
        g.set_uri("http://a");
        g.command(Command::Play);
        flush().await;
        assert_eq!(f.calls(), "set_uri http://a; play");

        // Its own control point stops it: it stays stopped ...
        f.set(Some("STOPPED"), None);
        settle().await;
        settle().await;
        g.command(Command::Pause);
        g.command(Command::Play);
        flush().await;
        assert_eq!(f.calls(), "", "out of the group");
        // ... until the master's next item.
        g.set_uri("http://b");
        g.command(Command::Play);
        flush().await;
        assert_eq!(f.calls(), "set_uri http://b; play");
    }

    /// Stopped by its own control point, then restarted between two checks (host test
    /// 30, B6): it has no item any more and joins right away.
    #[tokio::test(start_paused = true)]
    async fn restart_after_own_stop_joins() {
        let f = Fake::new("STOPPED", "");
        let g = Group::new(&f).await;
        g.set_uri("http://a");
        g.command(Command::Play);
        flush().await;
        assert_eq!(f.calls(), "set_uri http://a; play");

        // Its own control point stops it; it keeps its item, and stays out.
        f.set(Some("STOPPED"), None);
        settle().await;
        settle().await;
        assert_eq!(f.calls(), "", "out of the group");
        // Restarted: no item.
        f.set(Some("STOPPED"), Some(""));
        settle().await;
        let calls = f.calls();
        assert!(
            calls.starts_with("set_uri http://a; play; seek "),
            "{calls}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn own_music_after_own_stop_then_joins() {
        let f = Fake::new("STOPPED", "");
        let g = Group::new(&f).await;
        g.set_uri("http://a");
        g.command(Command::Play);
        flush().await;
        assert_eq!(f.calls(), "set_uri http://a; play");

        // Its own control point stops it (it stays stopped), then plays something of
        // its own, then stops that.
        f.set(Some("STOPPED"), None);
        settle().await;
        f.set(Some("PLAYING"), Some("http://own"));
        settle().await;
        f.set(Some("STOPPED"), None);
        settle().await;
        // Its own music is over: it joins right away, not at the next item.
        let calls = f.calls();
        assert!(
            calls.starts_with("set_uri http://a; play; seek "),
            "{calls}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn next_uri_and_gapless_switch() {
        let f = Fake::new("STOPPED", "");
        let g = Group::new(&f).await;
        g.set_uri("http://a");
        g.command(Command::SetNextUri {
            uri: "http://b".into(),
            metadata: None,
        });
        g.command(Command::Play);
        flush().await;
        assert_eq!(f.calls(), "set_uri http://a; set_next http://b; play");

        // The follower moves on to the next item by itself: still with us.
        f.set(None, Some("http://b"));
        settle().await;
        g.set_uri("http://c");
        flush().await;
        assert_eq!(f.calls(), "set_uri http://c");
    }

    #[tokio::test(start_paused = true)]
    async fn end_of_track_is_no_own_stop() {
        let f = Fake::new("STOPPED", "");
        let g = Group::new(&f).await;
        g.set_uri("http://a");
        g.command(Command::Play);
        flush().await;
        assert_eq!(f.calls(), "set_uri http://a; play");

        // The track ends: the follower a moment before the master.
        f.set(Some("STOPPED"), None);
        tokio::time::sleep(CHECK_INTERVAL).await;
        g.command(Command::EndOfTrack);
        settle().await;
        // No late join while the master doesn't play ...
        assert_eq!(f.calls(), "");
        // ... and the next item from the master's control point comes along.
        g.set_uri("http://b");
        g.command(Command::Play);
        flush().await;
        assert_eq!(f.calls(), "set_uri http://b; play");
    }

    /// A follower that restarted (host test 29, with test 28's step 6) has lost its
    /// item: it joins anew, at the master's position, without waiting for the next item.
    #[tokio::test(start_paused = true)]
    async fn restarted_follower_joins_anew() {
        let f = Fake::new("STOPPED", "");
        let g = Group::new(&f).await;
        g.set_uri("http://a");
        g.command(Command::Play);
        flush().await;
        f.calls();
        g.master_at(secs(40));

        // It restarts: stopped, no item.
        f.set(Some("STOPPED"), Some(""));
        settle().await;
        let calls = f.calls();
        assert!(
            calls.starts_with("set_uri http://a; play; seek "),
            "{calls}"
        );
    }

    /// A follower that doesn't answer is forgotten; when it is back, it joins anew.
    #[tokio::test(start_paused = true)]
    async fn unreachable_follower_joins_anew_when_back() {
        let f = Fake::new("STOPPED", "");
        let g = Group::new(&f).await;
        g.set_uri("http://a");
        g.command(Command::Play);
        flush().await;
        f.calls();

        f.with(|f| f.fail = true);
        settle().await;
        settle().await;
        // Back, stopped, with the item it had.
        f.with(|f| {
            f.fail = false;
            f.state = "STOPPED".into();
        });
        g.master_at(secs(40));
        settle().await;
        let calls = f.calls();
        assert!(
            calls.starts_with("set_uri http://a; play; seek "),
            "{calls}"
        );
    }

    /// Snapcast sessions: the master and the follower play one session, so the
    /// master's Pause and Seek reach the follower through it. Another Seek would move
    /// the session for every room again (devcontainer, 2026-12-12: a loop).
    #[tokio::test(start_paused = true)]
    async fn follower_in_the_master_s_session_gets_no_pause_or_seek() {
        let f = Fake::new("STOPPED", "");
        f.with(|f| f.shared = true);
        let g = Group::new(&f).await;
        g.master.send_modify(|view| view.shared = true);
        g.set_uri("http://a");
        g.command(Command::Play);
        flush().await;
        assert_eq!(f.calls(), "set_uri http://a; play");

        g.command(Command::Pause);
        g.command(Command::Seek {
            to: secs(60),
            jump_secs: 60.0,
        });
        g.command(Command::Play);
        g.command(Command::Stop);
        flush().await;
        assert_eq!(f.calls(), "play; stop", "Play and Stop are its own");
    }

    /// The same without a session on the follower (no `--snapcast-sessions`): it plays
    /// the file and needs the master's Pause and Seek.
    #[tokio::test(start_paused = true)]
    async fn follower_without_the_session_gets_pause_and_seek() {
        let f = Fake::new("STOPPED", "");
        let g = Group::new(&f).await;
        g.master.send_modify(|view| view.shared = true);
        g.set_uri("http://a");
        g.command(Command::Play);
        flush().await;
        f.calls();
        g.command(Command::Pause);
        g.command(Command::Seek {
            to: secs(60),
            jump_secs: 60.0,
        });
        flush().await;
        assert_eq!(f.calls(), "pause; seek 0:01:00.000");
    }

    #[tokio::test(start_paused = true)]
    async fn late_joiner_in_the_master_s_session_gets_no_seek() {
        let f = Fake::new("STOPPED", "");
        f.with(|f| f.shared = true);
        let master = MasterView {
            shared: true,
            ..master_playing_at(secs(75))
        };
        let _g = Group::with_master(&f, master).await;
        assert_eq!(f.calls(), "set_uri http://a; play");
    }

    #[tokio::test(start_paused = true)]
    async fn follower_in_the_master_s_session_isn_t_realigned() {
        let f = Fake::new("STOPPED", "");
        f.with(|f| f.shared = true);
        let g = Group::new(&f).await;
        g.master.send_modify(|view| view.shared = true);
        g.set_uri("http://a");
        g.command(Command::Play);
        flush().await;
        f.calls();
        // Its position looks off (a session reports it from its own clock).
        f.with(|f| f.position += secs(4));
        settle().await;
        assert_eq!(f.calls(), "");
    }

    /// A follower that doesn't answer is shown as absent; found again at a new address
    /// (restarted on another port), it joins anew right away, and isn't absent any more.
    #[tokio::test(start_paused = true)]
    async fn moved_follower_joins_anew_at_its_new_address() {
        let f = Fake::new("STOPPED", "");
        let g = Group::new(&f).await;
        g.set_uri("http://a");
        g.command(Command::Play);
        flush().await;
        f.calls();
        assert!(!g.follower.absent());

        f.with(|f| f.fail = true);
        settle().await;
        settle().await;
        assert!(g.follower.absent());

        // The old address stays dead; the new one answers.
        let moved = Fake::new("STOPPED", "");
        g.master_at(secs(40));
        g.follower.moved(moved.clone());
        // Right away: well before the next check.
        tokio::time::sleep(Duration::from_secs(1)).await;
        let calls = moved.calls();
        assert!(
            calls.starts_with("set_uri http://a; play; seek "),
            "{calls}"
        );
        assert!(!g.follower.absent());
    }

    const DIDL: &str = r#"<DIDL-Lite xmlns="urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/"><item id="1"><res>http://a</res></item></DIDL-Lite>"#;

    #[tokio::test(start_paused = true)]
    async fn followers_get_marked_items() {
        let f = Fake::new("STOPPED", "");
        let g = Group::new(&f).await;
        g.command(Command::SetUri {
            uri: "http://a".into(),
            metadata: Some(DIDL.into()),
        });
        flush().await;
        let meta = f.0.lock().unwrap().meta.clone();
        assert!(crate::item::marked_by(&meta, MASTER), "{meta}");
    }

    /// The relay was restarted; a follower plays the master's item (under another
    /// address of the server, without the mark): it is in the group again, unasked.
    #[tokio::test(start_paused = true)]
    async fn restarted_relay_adopts_the_master_s_item() {
        let f = Fake::new("STOPPED", "");
        f.play_meta("http://[fd00::1]:1338/a", "");
        let mut view = master_playing_at(secs(0));
        view.uri = Some("http://192.168.1.2:1338/a".into());
        let g = Group::with_master(&f, view).await;
        assert_eq!(f.calls(), "", "adopted, nothing sent");
        g.command(Command::Pause);
        flush().await;
        assert_eq!(f.calls(), "pause", "and it follows");
    }

    /// The relay was restarted: the master's first event repeats its item and Play. A
    /// follower that plays that item is adopted, not sent it again (devcontainer e2e:
    /// it started over).
    #[tokio::test(start_paused = true)]
    async fn restarted_relay_doesn_t_restart_the_follower() {
        let f = Fake::new("STOPPED", "");
        let g = Group::new(&f).await;
        f.play_meta("http://a", "");
        f.with(|f| f.position = secs(30));
        g.set_uri("http://a");
        g.command(Command::Play);
        g.master_at(secs(30));
        settle().await;
        assert_eq!(f.calls(), "play", "no item again, no Seek");
    }

    /// The relay was restarted; a follower plays an item it sent before (marked), and
    /// the master plays another one now: it joins right away.
    #[tokio::test(start_paused = true)]
    async fn restarted_relay_takes_back_its_follower_while_playing() {
        let f = Fake::new("STOPPED", "");
        f.play_meta("http://old", &crate::item::mark(DIDL, MASTER));
        let _g = Group::with_master(&f, master_playing_at(secs(30))).await;
        let calls = f.calls();
        assert!(
            calls.starts_with("set_uri http://a; play; seek "),
            "{calls}"
        );
    }

    /// The relay was restarted while the master doesn't play; its follower plays what
    /// it sent before. The master's next item: it stays in the group.
    #[tokio::test(start_paused = true)]
    async fn restarted_relay_takes_back_its_follower_at_the_next_item() {
        let f = Fake::new("STOPPED", "");
        f.play_meta("http://old", &crate::item::mark(DIDL, MASTER));
        let g = Group::new(&f).await;
        assert_eq!(f.calls(), "");
        g.set_uri("http://b");
        g.command(Command::Play);
        flush().await;
        assert_eq!(f.calls(), "set_uri http://b; play");
    }

    /// Another relay's music (its mark) is a busy room.
    #[tokio::test(start_paused = true)]
    async fn another_relay_s_music_is_left_alone() {
        let f = Fake::new("STOPPED", "");
        f.play_meta(
            "http://other",
            &crate::item::mark(DIDL, "uuid:another-master"),
        );
        let g = Group::with_master(&f, master_playing_at(secs(30))).await;
        g.set_uri("http://b");
        g.command(Command::Play);
        settle().await;
        assert_eq!(f.calls(), "");
    }

    /// Another control point sends a follower the master's item under another address,
    /// and Play: it starts from the beginning. It stays in the group, is sent the
    /// master's position, and still follows the master's Pause (host test 27).
    #[tokio::test(start_paused = true)]
    async fn same_item_from_another_control_point_stays() {
        let f = Fake::new("STOPPED", "");
        let g = Group::new(&f).await;
        g.set_uri("http://192.168.1.2:1338/a");
        g.command(Command::Play);
        flush().await;
        f.calls();
        g.master_at(secs(60));
        f.play_meta("http://[fd00::1]:1338/a", "");
        f.with(|f| f.position = Duration::ZERO);
        settle().await;
        let calls = f.calls();
        assert!(calls.starts_with("seek 0:01:"), "{calls}");
        g.command(Command::Pause);
        flush().await;
        assert_eq!(f.calls(), "pause");
    }
}
