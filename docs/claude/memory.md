# Project memory: state, decisions, limitations, plan

Working memory for agents and humans continuing this project. Keep it current: update
**Resume here**, **State** and **Plan** when a step is finished, and add decisions with a
date. This file holds only what is current, open or planned. History:
[memory-old-2026-12-04.md](memory-old-2026-12-04.md) (2026-11-22 to 2026-12-04: the
daemon, the DLNA PoC, PipeWire, the session helper, Snapweb for DLNA) and
[memory-old-2026-11-22.md](memory-old-2026-11-22.md) (the prototype P1–P4, the fixed
limitations, all measurements), both frozen; the evaluation in
[../evaluation.md](../evaluation.md).

Last updated: 2027-01-01 evening (the silent room: a race at connect in snapcast-rs's server, fixed in `fb5506a`, rerun on unke next; the bends: unke's `combined_sink`, confirmed; `snapsrc` warns about a jumpy sink clock, `make doctor` checks PipeWire; before, the same day: the relay's next track works everywhere; the "noise": `resample` slaving on unke's PipeWire graph; gapless into a session hangs gmrender; a host test setup for BubbleUPnP, `docs/claude/dms-gmrender-relay-bug.md`; before: 2026-12-30, planned: the next track with dlna-relay; the daemon keeps the rooms across restarts, `--state-dir`; snapcast-rs emits `StateChanged` on connect and disconnect; rmpc and `mpd-follower` rooms named `<host> (rmpc)` and `<host> (follower[, partition])`; MPD: `snapcast_daemon`'s `mpd_address` defaults to where MPD listens, the example units `docs/mpd/mpd-user.service` and `docs/mpd/mpd.service`; before: 2026-12-29, dms: the browse fixes on `aanno/upstream-fixes`, the folder-watcher issue drafted; dms and gmrender exit with 78 when Snapcast sessions can't work, the daemon warns without the session helper; before: 2026-12-28, Snapweb and the user units of the daemon, `dlna-relay` and `mpd-follower` in `make install` and the tarball, `uninstall.sh`, the daemon's `--help`; before: 2026-12-19, gmrender rebased on upstream's `make check`, PR #303's review comments addressed; MPD's "last exit" without our MPD changes, and stock MPD's `snapcast` output with `--fallback-url` documented; only the engine uses snapcast-rs, GStreamer codecs as two options; `docs/mpd/`: MPD build, example `mpd.conf`, rmpc build; the daemon's `--grace-secs none` and systemd user unit; host test 32 (MPD) written; the DLNA documents moved to `docs/dlna/`; before: 2026-12-15, MPD phase 6: rmpc's local playback; before: `Stream.SetProperty` through the engine to MPD; before: snapcast-rs: the stream status and `Stream.SetProperty` to the owner; before: MPD phase 5: MPD's `snapcast_daemon` output on the fork branch `aanno/snapcast-daemon`, the daemon as MPD client (Spec B), `mpd-partition`, the IPC's sender part stable; before: MPD phase 4: `mpd-stream-player` and `mpd-follower`, snapcast-rs reads MPD's Server Settings; before: MPD: the RFC discussed, the host placeholder `<MPD>` in Spec A; before: MPD phases 2 and 3: the rules, Spec A on `aanno/stream-attributes` in `mpd/MPD`, the RFC draft `docs/upstream/mpd-stream.md`; before: MPD phase 1: IPC `Command.params`, more stream properties, the sender's draft contract; `snapsrc`'s `uri` property, the four old ones deprecated; classic MPD as the server, Spec B by our daemon as MPD client; before: MPD: the design reviewed: no linking, the IPC as every sender's channel, a follower, rmpd's partitions checked; before: MPD: design note `docs/claude/mpd-design.md`, rmpd and rmpc forks in `mpd/`; before: host test 31 run 5 passed with dms from `aanno/snapcast-on-representation`; the old position right after a seek is the pipeline's, not a report; before: dms: the branch `aanno/snapcast-on-representation`, the Snapcast representation on top of PR #205, built; `-snapcastFeeder` gone; dms's and gmrender's `aanno/fixes` frozen; before: B: step 5, the volume, built; before: step 4, the redirect, built; package installs need the user's OK (CLAUDE.md); before: step 3, Pause and Play on the group, built; before: step 2, Seek, built; before: B started: step 1 in `snapsrc`, position and duration through the segment, the `renderer-identity` context; the gmrender branch `aanno/snapcast-on-representation` for B's general side; before: the documentation reorganised by readers: overview README, guides, crate READMEs; this repo on `main`; before: B's Pause detection, default and redirect decided, still planning; before: gmrender PR A, representations, posted as draft PR #303, the submodule back on `aanno/fixes`; B's design note: GStreamer conventions for multiroom sources; before: step 4 decided: dlna-relay is the way, a tool now; the gmrender relay frozen; dlna-relay.md split, history archived; rupnp #20 and gmrender #302 recorded; next: gmrender's Snapcast support for upstream like dms's representations; before: host test 30 part B run 2: B1–B7 passed; before: part B run 1, a restart after an own Stop now rejoins; before: host test 30 run 2: with `--all` search every 5 s; before: host test 30 spec; sessions and relays explained in the protocol doc; before: dlna-relay with Snapcast sessions built; gmrender PlayMedium fix prepared for upstream; before: sessions tested, Seek loop; before: rediscovery built; before: rediscovery decided, why a master documented; before: dlna-relay step 3 built, rediscovery left; before: host test 29 of dlna-relay done; before: dlna-relay steps 1 and 2 built; before: test merge of the relay and the Snapcast PoC on the gmrender
branch `aanno/fixes-and-relay`).

## Resume here (2026-12-04)

The user finds long back-and-forth days confusing: **start each session with a short,
plain recap.**

1. **Where we stand:** the feasibility prototype ended with a go (2026-11-22). The
   shared server daemon is done. The DLNA PoC works on the host with BubbleUPnP and two
   rooms: dms offers a session per item, gmrender plays it through `snapsrc`, and
   Snapweb (served by the daemon) shows and moves the rooms. dms has no GStreamer in
   it: the daemon's socket is the integration point for media servers.
2. **Host tests 24 and 25 (2026-12-04):** 24 passed except step 1: Snapweb shows room 2
   (on `pipewiresink`) as "gmediarender", although the server's `config.name` is
   "room 2" (`Server.GetStatus`) and Snapweb shows only `config.name` or `host.name`
   (`blacksnapper`). Unexplained; next: reload Snapweb, look at the row's details.
   A rerun of 25 passed steps 1–4 and 6, and Snapweb showed both names right (a
   fresh server). Deferred to a later host run (the user, 2026-12-04): step 5 (after Stop, a
   plain Play must rejoin B; the control point sent a new URI instead) and the
   moved room's title with the rebuilt gmrender, and room 2's "gmediarender" in test 24
   didn't come back. Fixed from it: a moved room's stale title (gmrender
   `3717c64`), the stream in the daemon's listener log. Before a host run:
   `make install && make dlna-build`, and stop an old daemon. **Never build into
   `target/dlna` while a host test runs** (build gmrender out of tree elsewhere).
3. **The gmrender relay is built (2026-12-04)** on the gmrender branch `aanno/relay`
   (upstream master plus 6 commits, no Snapcast code; `docs/dlna/dlna-design.md`, "Built").
   `make dlna-build` builds whatever is checked out in the submodule. Host test
   26 (2026-12-04): all steps passed; 5 found a bug (fixed, `2e33613`), and 8 a
   design flaw: two relays left each other out. Now the later one steps down and
   follows (`e58cd1d`, the user's expectation); its rerun passed. Test 26 is done.
   **Branches (decision 2026-12-05, the user):** `aanno/fixes` (Snapcast) and
   `aanno/relay` (the relay, no Snapcast code) are the development branches; every
   fix goes to one of them. `aanno/fixes-and-relay` is a test branch only, made
   again by a squash merge of `aanno/relay` into `aanno/fixes` whenever a side
   changes, never developed on, force-pushed by the user. The integration lives on
   `aanno/fixes`: the relay's hook commit (cherry-picked, `bdfa380`),
   `controls_are_shared()` in `output_gstreamer` and `README-snapcast.md` "With the
   relay" (`797ae89`), whose "Branches" has the recipe and the conflicts. Test branch
   now `e86caf7` (same code as the `fb11dba` host test 28 ran). **The pointer here
   records `aanno/fixes`** (the user, 2026-12-05). `git rerere` is on in this
   clone's gmrender (`rerere.enabled`, `rerere.autoUpdate`; local config, not
   pushed) and knows the five conflicts of the squash merge: a new
   `git merge --squash aanno/relay` resolves and stages them by itself (verified
   2026-12-05). In a new clone, resolve once by hand (README's recipe). Ways to offer
   the relay, and a standalone relay for any master (C or Rust):
   `dlna/gmrender-resurrect/README-relay.md`.
4. **Closed (2026-12-05): "after a Pause, Play doesn't resume"** (the user's run of
   2026-12-04, 16:08 UTC). Not reproducible in host test 27 (four runs, request
   logging, `scripts/upnp-ctl.sh`): no request ever hung, and the scripted Pause, Seek
   while paused, Play resumed both rooms. BubbleUPnP's UI allows no Seek while paused,
   so what sent the Seek at 16:08:18, and why no Play arrived, stays unknown. If it
   comes back: test 27 (logging build, the `state` loop, `gdb` traces).
   Found on the way and fixed (gmrender `12c6b01`, agreed with the user): the same
   item from another control point, under another address of the server (BubbleUPnP
   IPv6, YAACC IPv4), took the room out of the group. Now URLs that differ only in the
   host are the same item, and a follower more than 2 s off is sent the master's
   position (at most twice per item).
   - Also in that log: 16:07:13 `Transition to PAUSE not allowed` (BubbleUPnP sent a
     Pause before any item; harmless).
5. **Not pushed:** the user pushes. Before a push, the forks first (dms and gmrender
   on `aanno/fixes`), then this repo.

## State

What works, with the tests that cover it (details in the archives and in
`docs/testing.md`):

- **Workspace:** `gst-snapcast-engine` (no GStreamer), `gst-snapcast-common` (logging
  bridge), `gst-plugin-snapsink`, `gst-plugin-snapsrc`, `gst-snapcast-daemon` (the
  per-user shared server), `gst-snapcast-session` (a media file as a session, dms's
  helper). snapcast-rs is a submodule (fork `aanno/snapcast-rs`, branch `aanno/fixes`).
  Crates, rules, threads and logging: `docs/architecture.md`.
- **Sender** `snapsink`: one server per port, in the user's shared daemon
  (`mode=auto`, the default, autospawned; `shared`) or embedded (`mode=embedded`, the
  fallback with a bus warning, and always for `port=0`); each sink feeds its own
  stream; `active-mode` tells which. Paces non-live sources. mDNS. Control plane:
  JSON-RPC (TCP, HTTP/WebSocket) and Snapweb (opt-in ports; the daemon serves Snapweb
  on 1780 by itself if `~/.local/share/snapweb` exists). Tags as stream metadata (a
  location tag as `url`), `controls` with `Stream.Control` as the bus message
  `snapcast-stream-control`, the listener count as `snapcast-stream-listeners`.
  Position, duration, `stopped` at EOS. PCM and FLAC. Lean by default (`control` off).
- **Daemon** `gst-snapcast-daemon` (`docs/shared-server.md`): IPC protocol version 2,
  one per user (lock file), 5 s grace, one reconnect after a crash, released streams
  linger 60 s, `Listeners` on request, and `OpenSession` for media servers: it starts
  and supervises one `gst-snapcast-session` per session (sessions outlive dms).
- **Session helper** `gst-snapcast-session` (`docs/session-sender.md`): a versioned
  line protocol on stdout; obeys play, pause and seek; idles out after 120 s, a pause
  after 30 min; pauses a session nobody has listened to for 5 s (`unheard`); publishes
  the item's URL (`--item-url`).
- **Receiver** `snapsrc`: embedded client, PTS from server time; adjusts the
  downstream audio sink (`adjust-sink`); no clock of its own; fills gaps with GAP
  silence; reconnects; client id with automatic `instance` (per `host-id`); server
  volume/mute (`apply-volume`); mDNS discovery. Sessions: `snapcast-tcp://` URI
  handler, `stream`/`display-name`, the `snapcast-session` message (also after a
  controller moved its group), `stream-control` and `set-server-volume`, tags; it
  leaves a shared group before joining (a group of its own).
- **DLNA PoC** (`docs/dlna/dlna-design.md`, `docs/dlna/dlna-snapcast-protocol.md`; forks
  `dlna/dms`, `dlna/gmrender-resurrect` with a `README-snapcast.md` each):
  negotiation on the ordinary `/res` URL; a session per item; gmrender maps Pause,
  Seek, position, the end of the track and the volume (one per room, with
  `pulsesink`) to the session, names the room in Snapweb, and follows a room moved
  there.
- **Logging:** `tracing`/`log` bridged into the GStreamer debug log (`snapcast-*`);
  `GST_SNAPCAST_TRACING=0` turns it off.
- **Tests:** `make check`, `make test-interop`, `make test-aloop`,
  `make test-aloop-shared`, `make test-endurance`, `make test-mdns`. Green in the
  devcontainer. Host test plan: `docs/testing-host.md` (results per test there).
- **Timing design** (module docs of `snapsink/imp.rs`, `snapsrc/imp.rs`,
  `snapsrc/align.rs`, `gst-snapcast-engine/src/client.rs`). Engine times are µs of
  `CLOCK_MONOTONIC` (`gst_snapcast_engine::now_usec`).
  - **Sink:** server timestamp = `now_usec() + (base_time + running_time + latency − clock.time())`;
    without a clock it counts samples.
  - **Source:** play-out = `server_ts − diff_to_server + (buffer − server_latency − client_latency)`,
    ideal PTS = `clock.time() + (playout − now_usec()) − base_time − pipeline latency`.
    `align.rs` keeps the PTS contiguous and steers towards the ideal by inserting/dropping
    single frames (deadband; resync with DISCONT beyond `RESYNC_NS` or on a latency change).
    Network arrival time is never used.
  - **Gaps:** when nothing arrives, silence (GAP) up to 50 ms before render; a hole up to
    returning audio is bridged with silence, an overlap is trimmed (jumps > 5 ms).
  - **Clock:** in live pipelines the monotonic system clock; the audio sink resamples its
    card to it.
  - **Late frames:** dropped when `playout + latency < now`; the next buffer is DISCONT.
- **Measured (2026-11-19…22):** receivers about 1 ms or less from the server timeline;
  snapsrc + snapsrc usually < 0.1 ms apart, snapsrc + C++ within 1 ms; under −300 ppm card
  drift snapsrc follows the server (−17…+4 ppm). An hour: all ticks, no gaps, no growth in
  latency or memory. Numbers: `docs/evaluation.md`.

## Open items

### Timing and evaluation

- **snapsrc wander** (the main timing item): in about one run in four or five, snapsrc
  wanders by ±1.5…3 ms against the server within a run; the C++ client does not. Not the
  aligner (0 corrections in those runs) but the audio sink's `resample` slaving, whose rate
  estimate is sometimes restless. Happened as often before the gap filling (2 of 10 runs).
  Makes the 1 ms aloop tests flaky (rerun). **Experiment** (user's idea: "the price for
  GStreamer instead of ALSA directly? RT tricks?"), measured before changing anything:
  real-time priority for the sink's streaming thread; smoother slaving via the sink clock's
  `window-size`/`timeout`; the card clock as pipeline clock with snapsrc's aligner
  correcting (no sink slaving); direct/DMA (mmap) buffers and lock-free paths (user's
  questions); on the host, PipeWire's quantum (default 1024 frames ≈ 21 ms;
  `PIPEWIRE_QUANTUM=256/48000` or `pw-metadata -n settings 0 clock.force-quantum 256`,
  `docs/testing-host.md`). My view: the rate estimate, not the buffer transfer, so RT
  priority and the slaving method first.
- **Run-to-run offset snapsrc ↔ C++ client** (0…+0.8 ms, constant within a run; the C++
  client moves against the server). Inside 1 ms; look at it with the wander.
- **C++ client under drift and after gaps:** +1.7…+2.0 ms off the server on a −300 ppm card
  (so the drift tests allow 2.5 ms), +2…+3.5 ms for ~3 s after a stream gap. The reference's
  behaviour, not ours.
- **Endurance capture jitter:** median 10.5 ms, max 19.3 ms in the second hour-long run,
  close to the 20 ms gate (`ENDURANCE_MAX_JITTER_MS`); raise it if long runs start
  skipping windows.
- **F1:** only short listening sessions so far; a longer one with desktop music is open.
- **Test setup:** both aloop receivers share one card, so "two cards drifting against each
  other" is not covered.

### Host tests not run yet (`docs/testing-host.md`)

- 25 step 5, and with the rebuilt gmrender the moved room's title (above);
- 26, the relay without Snapcast (gmrender `aanno/relay`);
- 30, `dlna-relay` on the host: rules, rediscovery, Snapcast sessions;
- 1–10, the daemon plan (crash recovery, grace exit, log, option mismatch, port
  conflict, second machine, mixed clients, Bluetooth, tarball, overnight). Two
  streams in one server with Snapweb switching passed 2026-11-24;
- 12 and 13 (`pipewiresink` by ear and measured; only if worth it);
- 19 (`pipewiresink` with the volume patch, below);
- DLNA test 14 overnight (`docs/dlna/dlna-tests.md`); the 45-minute run passed.
- 32, MPD on the host (2026-12-19): the MPD build of `docs/mpd/mpd-build.md`, the
  example `mpd.conf`, the daemon's systemd user unit, the fork's output with
  followers, MPD as a user service, partitions, rmpc's local playback, stock MPD.
- 33, the tarball and the three user units on a second machine (2026-12-28), with
  Snapweb from a third one.

### DLNA PoC

- **Next: the next track with dlna-relay** (seen by the user on 2026-12-30, another
  computer): the first track plays in sync in both rooms, the next one is silent or
  noise while BubbleUPnP and pavucontrol show it playing; without the relay it
  works. Plan, hypotheses and a reproduction with recorded tones:
  `docs/claude/dms-gmrender-relay-bug.md`. A `HEAD` never opens a session (checked).
  2027-01-01: the next track works everywhere tried (devcontainer, this host, unke,
  BubbleUPnP's options); gapless hangs gmrender (`docs/claude/gapless-todo.md`). The
  bends: on unke `pulsesink`'s `resample` slaving (set by `snapsrc`) chased a jumpy
  graph clock from the user's `combined_sink` (up to −6 %, rooms ±25 ms apart);
  without it room 1 was clean (run 20270101-182226, confirmed). `snapsrc` now warns
  about such a sink clock, `make doctor` checks the PipeWire graph. **The silent room,
  reproduced the same evening:** a race in snapcast-rs's server when a client's group
  changes stream right at connect (no codec header, no audio, `PLAYING`); fixed on
  `aanno/fixes` `fb5506a`. **Next (2027-01-02): rerun on unke** after `make install`
  there; details and the open items: `docs/claude/dms-gmrender-relay-bug.md`.
- **Seen, to watch:** gmrender's RSS grows about 0.25 MB a track; the daemon's RSS
  jumped 7.4 → 13.5 MB once during output experiments (2026-11-28), not in normal
  runs; `Client.OnVolumeChanged` reaches a WebSocket controller twice.
- **Open, not scheduled:**
  - the session URIs per transport published by `snapsink` or the daemon, so that dms
    needs no `-snapcastStream`;
  - an ffmpeg `SessionFeeder` in dms (maybe);
  - gapless `SetNextAVTransportURI` into a session: hangs gmrender (silent, reports
    `PLAYING`; reproduced 2027-01-01, fix direction in `docs/claude/gapless-todo.md`);
  - a room moved in Snapweb onto a paused (unheard) stream needs Play in Snapweb;
  - the user's "tutonaut" control point (outside git, `dlna/tutonaut-upnp-control`)
    showed only one dms item; cause unknown.
- **The link losses with `pipewiresink`** (2026-11-28): the journal shows a refused
  format renegotiation (`port_set_param(Format) failed`) at 18:52:20, nothing for
  18:58:33. A room node error at 18:00:48 lines up with the daemon's RSS jump
  (hypothesis: a stalled client). To decide: gmrender restarts its pipeline after a
  sink error during a session.

### Housekeeping

- **A flaky test** (2026-12-19, once in `make check`, then 5 of 5 green):
  `snapsrc_follows_and_controls_a_session` (`crates/gst-plugin-snapsrc/tests/control.rs`)
  timed out waiting for a playing session with a position, and the process then
  aborted: a second panic, `already immutably borrowed` (atomic_refcell) in
  gstreamer-base's `BaseSrc` create while the pipeline went down. Look at both if it
  comes back: the timeout under load, and the abort after a failed test.
- The xerj index (`ax-docs`, `ax-snapcast-rs-docs`) is an old snapshot; reindex on the
  host before relying on it (`docs/claude/mcp-xerj.md`).
- `snapcast-control`'s crate doctest calls `serve_http` and fails with
  `--no-default-features` (a small fork fix).
- **Offer, not done:** start the C++ client in `listen.sh pair` with `--instance 2`, if
  the user wants `pair` to show Snapweb's instance mechanism.

## Decisions in force

Short form; dates and reasons in the archives. CLAUDE.md has the coding rules.

- 2026-11-07: **snapcast-rs changes go upstream** to `metaneutrons/snapcast-rs`: small,
  self-contained PR candidates in the fork, its conventions, no project-specific hacks.
- 2026-11-07: **Android is a near-term target for the sender** (snapsink, engine `server`):
  no Linux-only APIs, no system C libraries beyond GStreamer for Android. **No Android
  receiver** (a websocket-based app exists); snapsrc may stay desktop-only.
- 2026-11-10: **F4 (controller) is optional**; the Android app (WebSocket audio plus
  control) is not needed now, so L11 stays open.
- 2026-11-19: **snapsrc adjusts the downstream audio sink** (`adjust-sink`, opt-out) and
  provides no clock. Why: `docs/architecture.md`, "Audio sink slaving".
- 2026-11-19 (user): **the MAC must not be the only client id**: automatic `instance`,
  coordinated host-wide by lock files (per `host-id` since 2026-12-03); C++ clients need
  `--instance` above the snapsrc numbers.
- 2026-11-19: **mDNS via `mdns-sd`** (pure Rust), not Avahi. Tests on fixed ports set
  `mdns-name=""`.
- 2026-11-19 (user): **nothing is copied from `snapserver-rs`**; shared code becomes library
  crates in snapcast-rs (done for control: `snapcast-control`).
- 2026-11-21: **the engine stays GStreamer-free** (upstream path, one timing boundary,
  tests without GStreamer, gstreamer-rs churn in the plugins); shared GStreamer code goes
  into `gst-snapcast-common`. **Two plugin crates stay.**
- 2026-11-21: **logging bridge**: global subscriber only if none is set, opt-out
  `GST_SNAPCAST_TRACING=0`, element names via `log_id` spans.
- 2026-11-21: **licence GPL-3.0-only**; **not ready for crates.io** (fork commits
  unreleased; `docs/architecture.md`, "Publishing").
- 2026-11-21: **control direction**: Snapweb is the UI (never vendored); JSON-RPC is the
  only inter-process control interface (no D-Bus, except an optional MPRIS add-on); the
  contract is the trait `SnapControl` in `snapcast-control`. Reference submodules are
  read-only.
- 2026-11-22 (user): **Conventional Commits** here too, enforced by `.githooks/` (`make setup`).
- 2026-11-22 (with the user): **shared server across processes** (`docs/shared-server.md`,
  "Decisions"): a separate GStreamer-free daemon owns server, control, Snapweb and mDNS;
  per user (Unix socket in `$XDG_RUNTIME_DIR`), autospawn only, no systemd; IPC carries
  PCM with `CLOCK_MONOTONIC` timestamps; default mode shared, embedded stays (Android).
- 2026-11-22 (user): **the audio between `snapsink` and the daemon stays on our socket
  protocol** with absolute timestamps; GStreamer as the transport and timestamps made in
  the daemon were rejected (`docs/shared-server.md`, "Alternatives considered").
- 2026-11-22 (user): **`snapsink` is lean by default** (features `shared` on, `control`
  off), and **`snapcast-control`'s JWT authentication is an optional feature `auth`, off
  by default** (fork `60cb098`).
- 2026-11-27 (user): **DLNA: content negotiation, not a second resource.** A renderer
  asks for the item's ordinary URL with `Accept: audio/x-snapcast-tcp` and gets the
  session URI; control points stay unchanged. Transports are chosen by `Accept` q
  values; each side's list comes from what it can serve or play.
- 2026-11-27 (user): **naming `snapcast-tcp`** (URI scheme `snapcast-tcp://`, MIME
  `audio/x-snapcast-tcp`); `snapcast-ws` reserved for WebSocket audio.
- 2026-11-27 (user): **dms feeds sessions through a `SessionFeeder`**, scoped to the
  session feed. **dms stays pure Go** (no `go-gst`, no cgo).
- 2026-11-27 (user): **`mode=auto` falling back to embedded posts a bus WARNING**; a
  daemon socket path too long for a Unix socket is a configuration error in every mode.
- 2026-11-27 (user): **snapsrc applies the server volume with the C++ snapclient's
  curve** `(10^v − 1) / 9`, not linearly.
- 2026-11-28 (user): **a released stream is removed after a linger time** (default
  60 s; the daemon decides, `--stream-linger-secs`).
- 2026-11-29 (user): **`pulsesink` is the recommended sink on PipeWire desktops**,
  `pipewiresink` an option with caveats (`docs/pipewire.md`, section 2).
- 2026-11-29 (user): **`snapsrc` names what plays with tags**, never with the sink's
  properties (the sink belongs to the application); no tag without metadata.
  Candidates: our metadata as a `custom-protocol` message (way d, preferred) and a
  watch-only control connection for C++ servers (way c); the user leans towards both
  (`docs/pipewire.md`, section 1).
- 2026-11-29 (user): **one volume per room**: the control point, Snapweb and the
  desktop's mixer show and set the same value (`snapsrc apply-volume=false`, gmrender
  on the sink's stream volume; `pulsesink` only until `pipewiresink` has a volume).
- 2026-12-02 (user): **make Snapcast much simpler, without any configuration.** The PoC
  shows that this is possible. Details to be worked out with the user.
- 2026-12-02 (user): **`gst-snapcast-session` is a tool of its own** (shared server only,
  dms's values as defaults, a versioned line protocol on stdout), and **the daemon
  starts and supervises the helpers** (`OpenSession`); **sessions outlive dms**; dms
  starts the daemon if none runs.
- 2026-12-02 (user): **unheard sessions pause in place** after 5 s without listeners,
  then idle 120 s; the listener count lives in `snapsink`, for every application.
  **Changed 2026-12-13 (user):** wanted again (a listener back, or `play`), an
  unheard session starts at the beginning, not where nobody heard it (host test 31
  step 11: a reused session began at 1:06).
- 2026-12-13 (user): **`dlna-relay` and the session tool are built and installed with
  the other crates** (`make release`/`install`/`dist`/`install-system`, into
  `~/.local/bin` next to the daemon); `make dlna-build` builds only the forks dms and
  gmrender, and `check-installed` checks all three programs on PATH.
- 2026-12-03 (user): **Snapweb may go away when nothing plays** (the daemon runs a
  server only while a sender is connected).
- 2026-12-03 (user): **`snapsrc` takes a group of its own on purpose** when joining a
  session: Snapweb groups are no follow groups.
- 2026-12-03 (user): **gmrender names the room's Snapcast client** after its friendly
  name (`display-name`) with its UUID as `host-id`.
- 2026-12-03: **the daemon is the integration point for media servers** without
  GStreamer (two frames on its socket; `dlna/dms/README-snapcast.md`).
- 2026-12-04 (user): **upstream PRs to dms and gmrender go through an extension
  interface** in each project, so that Snapcast is one implementation and other
  transports are easy to add (both `README-snapcast.md`, "Before a pull request
  upstream"; `docs/dlna/dlna-design.md`, "Offering the changes upstream").
- 2026-12-04 (user): **the DLNA protocol specification is public**
  (`docs/dlna/dlna-snapcast-protocol.md`, CC BY 4.0, not GPL-3.0; the user chose
  attribution over CC0): anyone may implement it, also closed source; other
  implementations are encouraged.

- 2026-12-05 (user): **a standalone DLNA relay in Rust, as a PoC** (`docs/dlna/dlna-relay.md`;
  history in `docs/claude/memory-old-relay-2026-12-12.md`):
  any renderer as the master, a GStreamer-free crate `crates/dlna-relay`. Measure the
  inference first (Seek, Stop and Play at the same time are the delicate items); if it
  isn't good enough, an interface to the master renderer. **Not** inside the Snapcast
  daemon (it would help only with sessions). Library: `rupnp`; **fixes go into a fork
  (`aanno/rupnp`, submodule) and are offered upstream**, as with snapcast-rs.
- 2026-12-12 (user): **dlna-relay rediscovery scheme** and **why the relay is a
  control point next to a master, not the renderer the control point sees**
  (`docs/claude/memory-old-relay-2026-12-12.md`, "Open", 1, and "Why a master"; short
  form in `docs/dlna/dlna-relay.md`, "How it works"): in gmrender's `--relay` the relay is
  the master; here any unchanged renderer is.
- 2026-12-12 (user): **step 4 decided: `dlna-relay` is the way**, from PoC to tool; no
  master interface; **the gmrender relay is frozen** on `aanno/relay` (no upstream PR
  for now). `docs/dlna/dlna-relay.md` is split: usage, how it works, and a comparison with
  the gmrender relay; the development notes are archived in
  `docs/claude/memory-old-relay-2026-12-12.md`.
- 2026-12-12 (user): **gmrender's Snapcast support goes upstream like dms's
  representations** (`aanno/representation`, dms PR #205): a general feature first,
  no Snapcast in it (A), then the session control into `snapsrc` (B), not a Snapcast
  module in gmrender. Plan: `docs/upstream/gmrender-representations-plan.md`.
- 2026-12-12 (user): **the documentation is sorted by its readers**, every fact in one
  home: `README.md` (overview, "What works today"), short guides `README-gstreamer.md`,
  `README-dlna.md`, `README-protocols.md` that point into `docs/`, a `README.md` per
  crate (properties, flags, features), `docs/install.md`, `docs/development.md`;
  `docs/dlna.md` renamed to `docs/dlna/dlna-design.md` (a stub stays for old links). MPD
  only as an example in one sentence. Rules: `CLAUDE.md`, "Documentation".
- 2026-12-19 (user): **the DLNA documents moved to `docs/dlna/`** (`dlna-design.md`,
  `dlna-relay.md`, `dlna-tests.md`, `dlna-controllers.md`, `dlna-implementations.md`,
  `dlna-snapcast-protocol.md`). Stubs stay at `docs/dlna.md` and
  `docs/dlna-snapcast-protocol.md`: the PR texts posted to dms (#205) and gmrender
  (#303) link there.
- 2026-12-13 (user): **B is built, the planning ended.** The gmrender fork branch
  `aanno/snapcast-on-representation` (from `aanno/representation`, PR A) gets B's
  general gmrender side, one commit per mechanism (cherry-pickable into one upstream
  PR each); not a port of `aanno/fixes`. Per step of `docs/snapsrc-session-control.md`,
  section 5: `snapsrc` here first, then the gmrender commit. From `aanno/fixes`:
  `--snapcast-sessions` stays as a shorthand for `--representation
  audio/x-snapcast-tcp`; `--snapcast-formats` is dropped; `--gstout-pipewire-titles`
  comes along as a fork-only commit; no startup warning (option 3);
  `f2a0433` (PR #302) cherry-picked; `README-snapcast.md` rewritten at the end. **The
  submodule pointer here stays on `aanno/fixes`** until step 5 and the two-room host
  test with `dlna-relay` pass.
- 2026-12-14 (user): **dms gets `aanno/snapcast-on-representation`**, like gmrender:
  the Snapcast part on top of `aanno/representation` (PR #205), as the package
  `dlna/dms/snapcast` (a `dms.Representation`) registered by `-snapcastStream`; dms's
  core unchanged beyond #205. **`-snapcastFeeder` is dropped** (was: left out of the
  PR, 2026-12-05): the daemon is the one way to run sessions, and the docs say so.
  **dms's `aanno/fixes` is frozen, and gmrender's too** (the user, the same day). Reasons: the next PR's candidate exists and is
  testable before #205's review; `aanno/fixes` sits on an old upstream master without
  v1.9.0's path confinement (#200) and #203. The submodule pointer is the user's.
- 2026-12-13: `transport-controls` moved from B's step 1 to step 3: conventions 1
  (Pause), 2 (Seek) and 5 (the message) must come together before anything runs
  next to a relay (Seek without the message: the group seeks once per room; the
  message without Pause: Pause reaches nobody). The gmrender branch isn't deployed
  before step 5. PR #303's branch got a `const` fix (`db7bfc1`); the B branch is
  rebased on it.
- 2026-12-12 (user): **this repo works on `main`**: fast-forwarded from `aanno/fixes`,
  which is deleted locally (the user pushes `main` and deletes the remote branch). The
  forks keep their `aanno/fixes`.
- 2026-12-19: **gmrender's branches rebased on upstream's `master` `3499c5d`**
  (upstream added `make check` with unit tests, sorted includes, `.clang-format`).
  The tests link the real `upnp_*.c` with stubs for the output functions: a new
  `output_*` function needs a stub in `upnp_{control,transport,renderer}_test.c`, in the
  same commit. PR #303 got its first comments and changes (`docs/upstream-prs.md`).
  Check after a rebase that our tests still run (`grep PASS` in `make check`'s output):
  a second `TESTS =` silently replaced ours.
- 2026-12-19 (user): **only `gst-snapcast-engine` uses snapcast-rs** (a rule now, it
  was already true; `docs/architecture.md`, dependency rules). **No minimal
  snapcast-rs fork** with GStreamer codecs: GStreamer could replace only ~2–3k of the
  ~15k lines we use, the rest is what C++ compatibility needs. Two upstreamable
  options are kept for a concrete need (client passes encoded chunks through, server
  accepts encoded chunks): `docs/architecture.md`, "GStreamer codecs instead of
  snapcast-rs's".
- 2026-12-28 (user's remote DLNA try): **`make install` and the tarball install
  Snapweb and three user units** (`gst-snapcast-daemon.service`, the template
  `dlna-relay@.service` with the master as instance, `mpd-follower.service`), none
  enabled; options go into drop-ins. `make dist` downloads Snapweb once into
  `target/snapweb` and packs it (GPL-3.0 like us; README.txt names the source tag);
  the tarball has `uninstall.sh`. Snapweb's port already listened on `0.0.0.0` (the
  remote failure was not the bind; firewall suspected, not confirmed): **no
  bind/subnet option** for now; IPv6 isn't bound (`docs/install.md`, network ports).
  The daemon has `-h`/`--help`.
- 2026-12-29: **dms and gmrender fail at startup when Snapcast sessions can't
  work**, exit status 78 (`EX_CONFIG`); their example user units have
  `RestartPreventExitStatus=78`. gmrender (`--snapcast-sessions`, fork `3ec5749`):
  the output can't play `snapcast-tcp://` (no `snapsrc`; before, it silently played
  the file). dms (`snapcastStreams` with `{stream}`, fork `1fd9c5b`):
  `GST_SNAPCAST_DAEMON` names no executable, or neither the daemon binary on `PATH`
  nor a running daemon; a malformed URI exits 78 too (was 2). **The daemon only
  warns** when `gst-snapcast-session` isn't found: senders need no helper.
  **MPD's `snapcast_daemon`** (fork `7daab11e9`, the user commits the pointer): MPD
  refuses to start without a socket path or with a `daemon`/`GST_SNAPCAST_DAEMON`
  that isn't executable (MPD's way: configuration errors at startup, runtime
  failures only disable the output, retried every 10 s); the default daemon missing
  in `PATH` only warns; the spawn fails at once without the binary. **`mpd-follower`
  doesn't exit without `snapsrc`** (it can still play httpd and `--fallback-url`): a
  warning, and `choose_playable` skips Snapcast streams (`mpd-stream-player`).
  **The MPD branches rebased** onto upstream's `acbc58d6f` (the user, 2026-12-29):
  `HttpdOutputPlugin.cxx` kept both sides of a conflict with upstream's Zeroconf
  commit and didn't compile; fixed in the httpd commit (now `7cecaf9b0`), every
  commit of both branches built (with httpd, snapcast, Zeroconf), MPD's 28 tests
  pass. Old tips kept as `backup/stream-attributes-2026-12-29`,
  `backup/snapcast-daemon-2026-12-29`.
- 2026-12-29: **dms browse fixes for large libraries** on the fork branch
  `aanno/upstream-fixes` (on upstream's master), one PR per commit (the user): the
  `ffInfo` shadowing, the search for playable items without a stat per file, the
  browse cache `-browseCacheTTL` (default 5 min, stale-while-revalidate), and probing
  only the requested page. **A folder watcher only after an issue**
  (`docs/upstream/dms-issue-folder-watching.md`): fsnotify on local disks, the TTL on
  network mounts, where inotify can't see remote changes. Details and hashes:
  `docs/upstream-prs.md`, dms. The submodule stays on
  `aanno/snapcast-on-representation`; the user ports the fixes there.
- 2026-12-30: **`snapcast_daemon`'s `mpd_address` defaults to where MPD listens**
  (the user; fork `aanno/snapcast-daemon`, `1a950e3f8` `event/ServerSocket:
  add GetLocalAddresses()` and `6fdb89442`): `localhost:<port>` with
  `bind_to_address "any"` or none, else the first bound address, else the first
  local socket's path; only abstract sockets: MPD refuses to start. Main hands the
  listener to the plugin (not MPD's style: plugins see only their block; fine for
  our fork-only plugin). Found on the host: `port "6602"` and the old fixed
  `localhost` (6600). Tried in the container with six configurations (`any`, none,
  `127.0.0.1`, `::1`, a socket path, abstract only); MPD's 28 tests pass. The
  example units are not tried under systemd yet: `docs/mpd/mpd-user.service` (MPD's
  user unit plus the daemon) and `docs/mpd/mpd.service` (MPD's system unit as the
  user, `XDG_RUNTIME_DIR` set, lingering, after `user@<uid>.service`).
- 2026-12-30: **Room names say which program plays** (the user): `mpd-follower`
  `<host> (follower)`, `<host> (follower, <partition>)` for another partition; rmpc
  `<host> (rmpc)` without the partition (its id `<host>-rmpc` doesn't depend on it;
  fork `e96965d`). Before, both were the bare hostname. The ids are unchanged, and a
  room named on the server keeps its name. Tried on the host (the user): rmpc's
  local playback and `mpd-follower --mpd localhost:6602` play.
- 2026-12-30: **The daemon keeps the rooms across restarts** (the user; it was L15):
  the engine's `ServerOptions::state_file` (default off: `snapsink` without the
  daemon keeps nothing) loads the state at start (streams dropped, clients
  disconnected; an unreadable file moved to `.bad`) and saves every
  `StateChanged` snapshot, the first at once and then at most every 250 ms, through a
  temporary file and a rename (`server/state_file.rs`). The daemon names it per
  port: `--state-dir` (default `~/.local/state/gst-snapcast-daemon`,
  `server-<port>.json`; port 0: none). snapcast-rs on `aanno/fixes` `bdf4596`
  (`feat(server): emit StateChanged when a client connects or disconnects`, a PR
  candidate): before, a room nobody renamed or moved wasn't saved. Tests: engine
  unit tests (round trip, missing, invalid, the saver's last snapshot), the daemon's
  `a_rooms_name_survives_a_restart_of_its_server`, snapcast-rs's `state_events.rs`.

## Known limitations (open)

Fixed ones are in the archives (L1–L5, L7–L10, L12, L13); L15 (the daemon forgot the rooms) fixed 2026-12-30.

| # | Limitation | Where | Current workaround | Fix |
|---|---|---|---|---|
| L6 | Sink input is only S16LE/S32LE; no S24_32LE | `snapsink` | `audioconvert` upstream | When finishing snapsink |
| L11 | snapcast-rs cannot serve **audio** over WebSocket (C++ snapserver: `/stream` on port 1780, used by Snapweb's in-browser player) | snapcast-rs server | — | Only if a WebSocket audio client must work; a separate snapcast-rs change |
| L14 | `snapsink` and `snapsrc` **in one pipeline** never reach PLAYING (preroll) | both elements | `async=false` on one sink; `docs/pipelines.md` 5.4 | Won't fix (2026-11-21): a rare setup |
| — | No authentication on the control API (snapcast-control has `auth`, off) | `snapsink`, daemon | opt-in ports, local network | Later, if needed |

## Plan

1. **The relay in gmrender: frozen** (the user, 2026-12-12) on the gmrender branch
   `aanno/relay` (24 unit tests, host tests 26 and 28 passed; the test merge
   `aanno/fixes-and-relay`). `dlna-relay` replaces it (item 3); no upstream PR for now.
   The comparison: `docs/dlna/dlna-relay.md`, part 3. History: `docs/dlna/dlna-design.md`, "Alternative:
   a relay in gmrender", and the archive `memory-old-relay-2026-12-12.md`.
2. **Upstream:**
   - **snapcast-rs:** PRs for the fork commits to `metaneutrons/snapcast-rs`, one per
     change (14 commits; 6 of them merged as 5 adapted commits in 0.18.1, the rest
     listed in `docs/upstream-prs.md`, which tracks all upstream work since
     2026-12-05). New since 2026-12-03: a contribution licence (CLA v2, Apache-2.0
     for contributions, sign-offs; affects the Co-Authored-By trailer).
   - **dms and gmrender:** an extension interface first (decision 2026-12-04), then
     small PRs, one idea each, off by default, no Snapcast words in the general parts.
     The steps per fork: their `README-snapcast.md`, "Before a pull request upstream".
     Order (updated 2026-12-12: the gmrender relay is frozen): dms's
     `Representation` interface with the negotiation; **gmrender's side the same
     way**: plan in `docs/upstream/gmrender-representations-plan.md` (2026-12-12;
     agreed: A, a general "representations" PR, posted soon, then B, the session
     control moved into `snapsrc`; decided: `--representation <mime-type>`, no plugin
     registry, no `--enable-*`). **PR A built** (2026-12-12, gmrender branch
     `aanno/representation`, `bb94882`; PR text
     `docs/upstream/gmrender-pr-representations.md`): **posted as draft PR #303**
     (2026-12-12); the submodule is back on `aanno/fixes`.
     B's design note written (2026-12-12, `docs/snapsrc-session-control.md`): B
     defines **GStreamer conventions for multiroom sources** (the user: Snapcast is
     the first, others like Sonos-style systems could follow; later a protocol
     document of its own). Decided: `transport-controls` element message,
     `renderer-identity` GstContext, tags plus `GST_MESSAGE_REDIRECT` for a moved room.
     Also decided (2026-12-12): the user's Pause is told apart by the pipeline's
     target state (a grace period only as fallback); session control on by default
     for session URIs; the redirect URL is optional (INFO log without it). **B
     started 2026-12-13** (decision above): step 1 built: `snapsrc` (position and
     duration, the `renderer-identity` context) and gmrender `d9f1624` on
     `aanno/snapcast-on-representation` (the identity as a persistent context on
     playbin; tested in the devcontainer: Snapcast client named by UUID and friendly
     name, `GetPositionInfo` shows the group's position). Step 2 built (2026-12-13):
     Seek becomes the group's `setPosition`, `session-control` property (default on);
     gmrender needs nothing (a UPnP Seek tested end to end). `transport-controls` moved
     to step 3 (with Pause; decision below). Step 3 built (2026-12-13): Pause and
     Play by the top-level target state (measured; no grace), `request-state`,
     `transport-controls`; gmrender `043fec4` (request-state), `8e3b084` (PR #302's
     fix, cherry-picked), `ea50173` (`PlaybackStorageMedium` from the message);
     tested end to end with a second room (gst-launch follows `request-state`) and a
     sender that acts like dms (a scratch program). Step 4 built (2026-12-13): the
     redirect for a moved room; gmrender `89e8ef3` follows it like SetAVTransportURI
     and Play (tested end to end with a Python media server that offers Snapcast
     representations, scratch). Step 5 built (2026-12-13): the player's volume is
     the room's (`snapsrc` syncs the first `GstStreamVolume` downstream with the
     server); gmrender `782c5fc` shows playbin's volume changes (and rounds its
     level conversion). On the gmrender branch also `--snapcast-sessions` (`935646b`,
     a shorthand) and the pipewire-titles stopgap (`43ccbfc`, fork only). Host test 31
     run 2 (2026-12-13): all passed but the end of the track (the rooms paused
     instead of moving on): convention 10 added, EOS after the audio (`699fed5`);
     Snapweb's "next" can't work (the playlist is the control point's). Run 3:
     the end of the track works; slightly out of sync on track 4: `adjust-sink` never
     reached the sink inside playbin (every gmrender room so far ran at `skew`), fixed
     `23e3d86`. Run 4
     passed steps 1–10 by the logs (resample set in both rooms, track ends, seeks,
     redirect); a seek's position glitch fixed (`2dcff2a`). Step 11 run 1
     (`pipewiresink` titles): the session and the rooms paused, but BubbleUPnP kept
     sending Pause (cause open); a reused unheard session began at 1:06 (now starts
     at 0); a Seek right after Play was lost (gmrender pending seek). Run 2 worked;
     a stale report after a seek pulled the position back (now held off for 3 s);
     next track from yaacc moves only the follower (the relay's design). Run 5
     (2026-12-14, dms and gmrender from their `aanno/snapcast-on-representation`
     branches): working by the logs. The relay saw one jump per seek. Left over:
     the seeking room shows the old position once (0.1–0.8 s): it is the
     pipeline's (buffers before the seek, still on their way to the sink), not a
     report, so the seek hold can't catch it. That is cosmetic in a session. yaacc
     tried `Stream.AddStream` (`mode=server`, refused; `docs/dlna/dlna-controllers.md`).
     Open: BubbleUPnP resending Pause in run 1 (not seen since); gmrender's kept
     seek (`4842bd7`) not yet needed in a host test. The user moved
     gmrender's pointer to `aanno/snapcast-on-representation` (2026-12-14). The
     Snapcast parts only if upstream wants them. gmrender PR #302 (`PlayMedium`, opened 2026-12-12) was merged on 2026-12-13. **2026-12-05:** the daemon protocol's media-server part is
     declared stable (`docs/shared-server.md`, "Stability"); the dms interface is
     built on the branch `aanno/representation` (`e13cc83`, from upstream v1.9.1) and
     **posted as dms PR #205** (2026-12-05; `docs/upstream-prs.md`); `-snapcastFeeder`
     stays out (the user). **2026-12-14:** the Snapcast representation is
     built on dms's branch `aanno/snapcast-on-representation` (`f2bdbec` the package
     `dlna/dms/snapcast`, `48ab867` `-snapcastStream`, `513c67f` README-snapcast.md;
     `go test -race ./...` passes; a devcontainer E2E with the daemon passed: HEAD
     only answers, GET opens, a second GET reuses, `*/*` and non-audio get the
     media). The user moved both pointers (`9449394` for dms). Host test 31 run 5
     (2026-12-14) passed with dms from this branch. Next: wait for #205's review,
     then offer this as the next PR. The dms maintainer is interested; no answer from
     gmrender-resurrect yet (both contacted by 2026-12-02). 
   - Before any PR: the forks pushed, and the PoC state tested on the host.
3. **The standalone DLNA relay, `dlna-relay`** (`docs/dlna/dlna-relay.md`; started
   2026-12-05 as a PoC, a tool since 2026-12-12). Steps 1–3, rediscovery and Snapcast
   sessions built; host tests 29 and 30 passed (30: four fixes, `7cf9839`, `99c7dd2`,
   `b7d0c1e`, plus a log message `550e938`). Step 4 decided (the user, 2026-12-12):
   this relay is the way, no master interface; the gmrender relay is frozen. From PoC
   to tool: `b00211d` (installed and shipped, an example systemd user unit, a clean
   end on SIGTERM). The development history: `docs/claude/memory-old-relay-2026-12-12.md`.
   Open:
   1. a master that isn't gmrender (host test 30's A12; BubbleUPnP's local renderer,
      a TV);
   2. fix 2, muting a late join without a session: recorded, not built (the user);
   3. small items: gapless on the host (BubbleUPnP sends no
      `SetNextAVTransportURI`), rupnp's fix 2 (one shared listener).
   rupnp fork: submodule `rupnp/` on `aanno/fixes`. Six of the seven fixes are done
   (`docs/claude/memory-old-relay-2026-12-12.md`, "Fork state"); fix 2, the shared
   listener, is left. Offered upstream as rupnp issue #20 (2026-12-05, no answer yet). Decided
   (2026-12-05): roxmltree for XML, after generators and rsoap were tried. If rupnp
   shows severe problems, the next try is Go (the user).
4. **PipeWire** (`docs/pipewire.md`). **PipeWire's rules for AI agents first**
   (`pipewire/CLAUDE.md`): no AI-written commit messages or MR texts, no
   Co-authored-by trailer, no agent writes to GitLab; placeholder commit subjects only.
   The user still wants the agent's code after answering the design questions.
   - The tags patch is merged (MR 3210, `bf6897fb7`, 2026-12-02). Once it is in a
     release, gmrender's `--gstout-pipewire-titles` stopgap can go.
   - **The `pipewiresink` volume patch** (`volume`/`mute` properties, written
     2026-11-30, branches `pipewiresink-volume`, `pipewiresink-volume-1.6.12` in
     `pipewire/`): **MR 3224, opened by the user 2026-12-05**. It gives rooms on
     `pipewiresink` one volume too. In review: the user answered pobrn's question on
     the `stream_open` flag (it guards `core`; 2026-12-05).
   - **Capturing desktop audio** (section 3, not urgent; the user: move a playback in
     pavucontrol onto a named "Snapcast" output). Promising: A (a null sink plus
     `pipewiresrc ! snapsink`, no code) and C (PipeWire's `module-snapcast-discover`:
     needs a snapcast-rs hook for URI requests and a TCP reader in the daemon). D (our
     own PipeWire node) only if C's delay matters. First step: try A, and C's PipeWire
     side against the C++ snapserver.
   - MPRIS for gmrender: an idea, not planned.
5. **MPD** (`docs/claude/mpd-design.md`; the phased plan in
   `docs/gstreamer-plugins/mpd-snapcast.md`, "Round 3"). Classic MPD (`mpd/MPD`) is
   the server for now; Spec A (`stream_*` attributes, `streams`) goes upstream with
   httpd and MPD's own snapcast output; Spec B: our daemon is the MPD client (b2);
   the follower on `mpd_client`; no linking of our GPL code into others' projects.
   **Phase 1 built (2026-12-15):** the IPC's `Command.params` (`params_json`
   deprecated), the new `Properties` fields, the sender's draft contract in
   `docs/shared-server.md` (stable on first outside use); `snapsrc`'s `uri` property,
   with `host`, `port`, `stream`, `control-port` deprecated. **Phase 2 done:** MPD's
   rules in `CLAUDE.md`. **Phase 3 built (2026-12-15):** Spec A on the fork's branch
   `aanno/stream-attributes` (4 commits, not pushed); the RFC draft
   `docs/upstream/mpd-stream.md`, discussed with the user (2026-12-15: the host
   placeholder `<MPD>` instead of an empty host, built into the branch; `stream_id`
   and `stream_listeners` as a question; AI disclosure; a feature-request issue).
   The user posts the RFC (2026-12-15). **Phase 4 built (2026-12-15):** the crates
   `mpd-stream-player` (library) and `mpd-follower` (binary), MIT OR Apache-2.0,
   tried by hand against the fork's MPD: httpd and MPD's built-in snapcast output,
   pause, partitions, reconnects (`crates/mpd-follower/README.md`). Found on the way:
   snapcast-rs couldn't connect to MPD's snapcast server (Server Settings without
   `latency`); fixed in the fork (`fdfcab9`, an upstream candidate). **Phase 5 built
   (2026-12-15):** MPD's output `snapcast_daemon` (fork branch
   `aanno/snapcast-daemon`, on top of `aanno/stream-attributes`, not pushed) feeds the
   daemon and names its MPD in `Acquire.mpd`; the daemon is the MPD client of its
   partition (`gst-snapcast-daemon`'s `mpd`, on the new MIT crate `mpd-partition`,
   shared with the follower): Snapcast controllers play, pause, seek and skip in MPD,
   MPD's state shows in Snapcast, `moveoutput` is followed, unheard detection. The
   IPC's sender part is declared stable. Tried by hand, and a daemon test with a
   stand-in MPD (`docs/claude/mpd-design.md`, "Spec B with classic MPD: built"). The stream
   status (`playing`/`idle`) and `Stream.SetProperty` to the stream's owner fixed in
   the snapcast-rs fork (`df784eb`, `c08cfdb`, 2026-12-15). `Stream.SetProperty`
   goes on through the engine (the command `setProperty`) to the MPD bridge
   (volume, shuffle, repeat), IPC senders and `snapsink`'s bus. **Phase 6 built (2026-12-15):** rmpc's local playback (fork branch
   `aanno/local-playback`, 2 commits, not pushed; feature `local_playback`), on
   `mpd-stream-player`, which now turns `snapsrc`'s session control off (joining a
   paused partition resumed it). Tried by hand (`docs/claude/mpd-design.md`, "rmpc's
   local playback: built"); the key `H` switches it, the header shows it (third fork
   commit). `make install` and `make dist` ship `mpd-follower`; the guide
   `README-mpd.md`; nightly rustfmt in the Dockerfile (for rmpc only). The RFC to MPD
   is unlikely to be accepted soon (the user, 2026-12-15: one overwhelmed
   maintainer), so stock-MPD paths matter more (open point 0 in `mpd-design.md`).
   Next: the user tests MPD in the coming days. Open: phase 5's choices (open point 5), the missing
   pieces in `docs/upstream/mpd-stream.md`; the `mpd/MPD` and `mpd/rmpc` pointers
   are the user's to commit.
6. **Not scheduled:** the wander experiment (Open items); finishing `snapsink` (L6,
   Android build and CI); infrastructure (CI, packaging: distribution packages would
   help the upstream PRs); L11 if a WebSocket audio client must work; a longer F1
   listening session. GStreamer codecs in snapcast-rs (two options, decision
   2026-12-19) only on a concrete need.
