# Project memory: state, decisions, limitations, plan

Working memory for agents and humans continuing this project. Keep it current: update
**Resume here**, **State** and **Plan** when a step is finished, and add decisions with a
date. This file holds only what is current, open or planned. History:
[memory-old-2026-12-04.md](memory-old-2026-12-04.md) (2026-11-22 to 2026-12-04: the
daemon, the DLNA PoC, PipeWire, the session helper, Snapweb for DLNA) and
[memory-old-2026-11-22.md](memory-old-2026-11-22.md) (the prototype P1–P4, the fixed
limitations, all measurements), both frozen; the evaluation in
[../evaluation.md](../evaluation.md).

Last updated: 2026-12-12 (host test 30 part B run 2: B1–B7 passed; before: part B run 1, a restart after an own Stop now rejoins; before: host test 30 run 2: with `--all` search every 5 s; before: host test 30 spec; sessions and relays explained in the protocol doc; before: dlna-relay with Snapcast sessions built; gmrender PlayMedium fix prepared for upstream; before: sessions tested, Seek loop; before: rediscovery built; before: rediscovery decided, why a master documented; before: dlna-relay step 3 built, rediscovery left; before: host test 29 of dlna-relay done; before: dlna-relay steps 1 and 2 built; before: test merge of the relay and the Snapcast PoC on the gmrender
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
   (upstream master plus 6 commits, no Snapcast code; `docs/dlna.md`, "Built").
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
- **DLNA PoC** (`docs/dlna.md`, `docs/dlna-snapcast-protocol.md`; forks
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
- DLNA test 14 overnight (`docs/dlna-tests.md`); the 45-minute run passed.

### DLNA PoC

- **Seen, to watch:** gmrender's RSS grows about 0.25 MB a track; the daemon's RSS
  jumped 7.4 → 13.5 MB once during output experiments (2026-11-28), not in normal
  runs; `Client.OnVolumeChanged` reaches a WebSocket controller twice.
- **Open, not scheduled:**
  - the session URIs per transport published by `snapsink` or the daemon, so that dms
    needs no `-snapcastStream`;
  - an ffmpeg `SessionFeeder` in dms (maybe);
  - gapless `SetNextAVTransportURI` into a session;
  - a room moved in Snapweb onto a paused (unheard) stream needs Play in Snapweb;
  - the user's "tutonaut" control point (outside git, `dlna/tutonaut-upnp-control`)
    showed only one dms item; cause unknown.
- **The link losses with `pipewiresink`** (2026-11-28): the journal shows a refused
  format renegotiation (`port_set_param(Format) failed`) at 18:52:20, nothing for
  18:58:33. A room node error at 18:00:48 lines up with the daemon's RSS jump
  (hypothesis: a stalled client). To decide: gmrender restarts its pipeline after a
  sink error during a session.

### Housekeeping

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
  upstream"; `docs/dlna.md`, "Offering the changes upstream").
- 2026-12-04 (user): **the DLNA protocol specification is public**
  (`docs/dlna-snapcast-protocol.md`, CC BY 4.0, not GPL-3.0; the user chose
  attribution over CC0): anyone may implement it, also closed source; other
  implementations are encouraged.

- 2026-12-05 (user): **a standalone DLNA relay in Rust, as a PoC** (`docs/dlna-relay.md`):
  any renderer as the master, a GStreamer-free crate `crates/dlna-relay`. Measure the
  inference first (Seek, Stop and Play at the same time are the delicate items); if it
  isn't good enough, an interface to the master renderer. **Not** inside the Snapcast
  daemon (it would help only with sessions). Library: `rupnp`; **fixes go into a fork
  (`aanno/rupnp`, submodule) and are offered upstream**, as with snapcast-rs.
- 2026-12-12 (user): **dlna-relay rediscovery scheme** (`docs/dlna-relay.md`, "Open",
  1) and **why the relay is a control point next to a master, not the renderer the
  control point sees** (`docs/dlna-relay.md`, "Why a master"): in gmrender's `--relay`
  the relay is the master; here any unchanged renderer is.

## Known limitations (open)

Fixed ones are in the archives (L1–L5, L7–L10, L12, L13).

| # | Limitation | Where | Current workaround | Fix |
|---|---|---|---|---|
| L6 | Sink input is only S16LE/S32LE; no S24_32LE | `snapsink` | `audioconvert` upstream | When finishing snapsink |
| L11 | snapcast-rs cannot serve **audio** over WebSocket (C++ snapserver: `/stream` on port 1780, used by Snapweb's in-browser player) | snapcast-rs server | — | Only if a WebSocket audio client must work; a separate snapcast-rs change |
| L14 | `snapsink` and `snapsrc` **in one pipeline** never reach PLAYING (preroll) | both elements | `async=false` on one sink; `docs/pipelines.md` 5.4 | Won't fix (2026-11-21): a rare setup |
| — | No authentication on the control API (snapcast-control has `auth`, off) | `snapsink`, daemon | opt-in ports, local network | Later, if needed |

## Plan

1. **The relay in gmrender** (`docs/dlna.md`, "Alternative: a relay in gmrender",
   "Built"). Done without Snapcast on `aanno/relay` (2026-12-04, 13 unit tests,
   devcontainer e2e). The user's decisions (2026-12-04): `--relay` alone relays to all
   discovered renderers; a late joiner joins right away (Seek to the master's
   position); Stop on the master stops everybody; two-master detection in the same PR,
   its own commit; separate the relay from its renderers by an interface (`struct
   relay_target`). Left:
   1. host test 26: passed (2026-12-04). The user worries about the size (about
      2,140 lines in a PR); a smaller first PR, or the standalone relay, is open;
   2. merge `aanno/relay` into `aanno/fixes`: replaced by the branch rule above
      (2026-12-05). Done as a test merge on
      `aanno/fixes-and-relay` (2026-12-05, squashed; `output_gstreamer` answers
      `controls_are_shared()` during a session; `README-snapcast.md` updated; builds,
      `make check` passes; pushed by the user). Left: host test 28
      (`docs/testing-host.md`; passed 2026-12-05, all nine steps), then the real merge
      and the pointer. 2026-12-05: a restarted master took its followers for busy
      (rooms on different tracks); fixed by marking the items the relay sends
      (`<desc>` with its UDN; fallback: the same item), the user's choice. On
      `aanno/relay` (`ae77ba8`) and the test branch (`fb11dba`), 24 unit tests. Known limit: a
      follower without `--snapcast-sessions` gets no Pause/Seek while the master
      plays a session (`README-snapcast.md`, "With the relay");
   3. a host test with Snapcast sessions: two rooms in sync through the relay;
   4. the upstream PR from `aanno/relay` (after the user's go).
2. **Upstream:**
   - **snapcast-rs:** PRs for the fork commits to `metaneutrons/snapcast-rs`, one per
     change (14 commits; 6 of them merged as 5 adapted commits in 0.18.1, the rest
     listed in `docs/upstream-prs.md`, which tracks all upstream work since
     2026-12-05). New since 2026-12-03: a contribution licence (CLA v2, Apache-2.0
     for contributions, sign-offs; affects the Co-Authored-By trailer).
   - **dms and gmrender:** an extension interface first (decision 2026-12-04), then
     small PRs, one idea each, off by default, no Snapcast words in the general parts.
     The steps per fork: their `README-snapcast.md`, "Before a pull request upstream".
     Order: the gmrender relay; the gmrender output → UPnP hooks; dms's
     `Representation` interface with the negotiation; the Snapcast parts only if
     upstream wants them. **2026-12-05:** the daemon protocol's media-server part is
     declared stable (`docs/shared-server.md`, "Stability"); the dms interface is
     built on the branch `aanno/representation` (`e13cc83`, from upstream v1.9.1) and
     **posted as dms PR #205** (2026-12-05; `docs/upstream-prs.md`); `-snapcastFeeder`
     stays out (the user). Next for dms: wait for the review; the Snapcast
     representation as a package of its own follows on top, after upstream's answer. The dms maintainer is interested; no answer from
     gmrender-resurrect yet (both contacted by 2026-12-02). Candidates to move from
     gmrender into `snapsrc` (smaller renderer code, for every GStreamer player):
     position and duration queries, one volume per room. Not decided.
   - Before any PR: the forks pushed, and the PoC state tested on the host.
3. **The standalone DLNA relay (PoC, `docs/dlna-relay.md`, started 2026-12-05):**
   1. observe and measure: **built** (2026-12-05, `fb2086d`, `dlna-relay observe`;
      devcontainer e2e against gmrender passed, results in `docs/dlna-relay.md`,
      "Step 1: built"). Left: host measurements (BubbleUPnP's renderer, other
      masters; Stop and Play in quick succession), in host test 29;
   2. follow simply: **built** (2026-12-05, `3a2dd1a`, `dlna-relay run`; devcontainer
      e2e with two gmrenders passed, including a late start; "Step 2: built").
      Host test 29: **done** (2026-12-11; steps 1–4 and 6 passed, the findings in
      `docs/testing-host.md`, test 29). Left: a master that isn't gmrender
      (BubbleUPnP's local renderer, a TV);
   3. the gmrender rules ported, plus test 29's findings: **built** (2026-12-11,
      `566cb5d`, `7ba5057`, `fb825d5`; `docs/dlna-relay.md`, "Step 3: built"). Followers
      by gmrender's rules (join idle rooms only, late join, realign at most twice per
      item, own Stop sticks, gapless, item mark, adopt, two relays refused), the master
      resubscribed after a restart. All devcontainer e2e cases passed, without Snapcast.
      **Rediscovery: built** (2026-12-12, `f3025c4`..`ea97506`; `docs/dlna-relay.md`,
      "Rediscovery: built"): search every 60 s / 5 s while something is missing, no
      alive/byebye listener, renderers known by UDN, new addresses to the running
      tasks, `--all`/`--except`, the master waited for 60 s. Devcontainer e2e passed.
      **Next, in this order** (2026-12-12):
      **Snapcast sessions: built** (2026-12-12; `docs/dlna-relay.md`, "Snapcast
      sessions"): a Seek to a follower in the master's session looped (devcontainer).
      Decided (the user): gmrender reports `PlaybackStorageMedium` `X-SNAPCAST-SESSION`
      (`aanno/fixes` `fe29a9e`; the vendor extensions are listed in
      `docs/dlna-snapcast-protocol.md`, "Extensions to UPnP AV"); the relay sends such a
      follower no Pause and no Seek (`bc26b30`). Devcontainer e2e passed. An upstream
      fix found on the way (`PlayMedium`), prepared as gmrender branch
      `aanno/playmedium` (`docs/upstream-prs.md`); the user pushes it. The gmrender
      submodule pointer is not bumped (the user's).
      1. host test 30 (`docs/testing-host.md`, spec written 2026-12-12; run 1: A1–A7
         passed, then fix 1 `7cf9839` (seek lead), so redo from A1; fix 2, muting a
         late join, recorded, not built; run 2: A1–A10 passed, A11's repeat of A7
         failed, fixed by `99c7dd2` (with `--all` search every 5 s; redone: passed),
         A12 deferred; part B run 1: B1–B6 passed, room 2's quick restart after its
         own Stop wasn't rejoined, fixed (fix 4 `b7d0c1e`: no item at all =
         restarted); part B run 2: B1–B7 passed; open: A12, a master that isn't
         gmrender): part A
         without Snapcast (rules, rediscovery, `--all`, a master that isn't gmrender),
         part B with sessions. The gmrender submodule is on `aanno/fixes` since
         2026-12-12 (the user allowed switching; pointer not committed); the user
         builds on the host;
      2. decide (step 4).
   rupnp fork: submodule `rupnp/` on `aanno/fixes`. Six of the seven fixes are done
   (`docs/dlna-relay.md`, "Fork state"); fix 2, the shared listener, is left. Decided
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
5. **Not scheduled:** the wander experiment (Open items); finishing `snapsink` (L6,
   Android build and CI); infrastructure (CI, packaging: distribution packages would
   help the upstream PRs); L11 if a WebSocket audio client must work; a longer F1
   listening session.
