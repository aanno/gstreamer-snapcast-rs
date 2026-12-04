# Project memory: state, decisions, limitations, plan

Working memory for agents and humans continuing this project. Keep it current: update
**Resume here**, **State** and **Plan** when a step is finished, and add decisions with a
date. This file holds only what is current, open or planned. The history up to the end of
the prototype (P1–P4 in detail, every decision with its reasons, the fixed limitations
L2–L13, all measurements) is in [memory-old-2026-11-22.md](memory-old-2026-11-22.md),
frozen; the evaluation in [../evaluation.md](../evaluation.md).

Last updated: 2026-12-03 (Snapweb for DLNA done, all of Plan step 2: Snapweb from the
daemon, rooms with names in groups of their own, a moved room followed; dms has no
GStreamer in it, the daemon's socket is the integration point. Next: the user runs host
tests 24 and 25 (`docs/testing-host.md`); then the gmrender relay, Plan step 3, only when
the user says so). Before: 2026-12-02 (the `pipewiresink` tags patch is merged upstream as
`bf6897fb7`, without the translation; snapcast-rs accepted 5 of the 14 fork commits;
the dms maintainer is interested; decision: Snapcast without configuration;
`gst-snapcast-session` replaces the `session-sender` example).

## Resume here (2026-11-28, end of day)

1. **The feasibility prototype is done: go** (user, 2026-11-22, agreeing to
   `docs/evaluation.md`). F1–F5 met; F1 and F2 with caveats (see Open items).
2. **Done on 2026-11-22, after P4** (details: `docs/shared-server.md`, the commits):
   - **L1** (fork `1b5b3b5`): `ServerCommand::AddAudioStream` for embedder-fed streams,
     `RemoveStream` stops the encoder; URI-based `Stream.AddStream` stays rejected. The
     engine adds further stream names to a running port; a released stream stays.
   - **Shared server daemon, all five design steps:** `gst-snapcast-daemon`, IPC protocol
     v2 (`gst_snapcast_engine::ipc`), `snapsink mode=auto|shared|embedded` (default
     `auto`) and read-only `active-mode`, autospawn, one daemon per user (lock file),
     5 s grace period, one reconnect after a crash, metadata and `Stream.Control`
     through it. `make test-aloop-shared`: all 10 aloop tests pass with the same numbers
     as embedded. Discussed and rejected (recorded in the design doc): GStreamer as the
     transport, timestamps in the daemon, `GstReferenceTimestampMeta` without embedded
     mode.
   - **Lean `snapsink`:** features `shared` (default) and `control` (off); `make
     install` builds it lean and installs the daemon into `~/.local/bin`.
   - **Fork `60cb098`:** JWT authentication of `snapcast-control` is the optional feature
     `auth`, **off by default (the user's wish)**, failing closed without it;
     `snapserver-rs` enables it. Effect: `snapsink` with `control` 4.9 MB / 174 crates
     (was 5.8 / 239), the daemon 5.0 MB (was 6.0), lean `snapsink` 3.1 MB / 127.
   - **`make dist`:** a tarball with plugins, daemon, `install.sh` (user, `--system`,
     `--uninstall`), `README.txt`, `BUILD-INFO`. README: a paths table, current status.
3. **Next session, candidates (the user picks):**
   - the user's host tests of the daemon: two streams in one server with Snapweb
     switching between them **passed (2026-11-24)**. The rest is the numbered "Host test
     plan" in `docs/testing-host.md` (1–10: crash recovery, grace exit, log, option
     mismatch, port conflict, second machine, mixed clients, Bluetooth, tarball,
     overnight); the user runs them over the next days and reports by number;
   - **DLNA/UPnP PoC: continue with DLNA tests 13 and 14 on the host** (step 5).
     **2026-11-28:**
     - Test 12 c/d passed on the host (40 min of an album).
     - The run's CSV showed dead streams piling up on the daemon. Fixed: stream
       linger, default 60 s, daemon `--stream-linger-secs`.
     - gmrender: Stop no longer extrapolates the session position.
     - Test 13 needs **two control points**: BubbleUPnP follows one renderer and
       stops the other. Next: BubbleUPnP for room 1, the user's "tutonaut" (a
       Python UPnP control point, outside git in `dlna/tutonaut-upnp-control`) for
       room 2, both from dms, the same item.
     - Open: tutonaut showed only one dms item; the cause is unknown.
     - Test 14 overnight again with the fix.
     - Seen, not changed: a session every room left plays on unheard to its end;
       gmrender re-sends its UPnP volume on every Play (solved 2026-11-29 for
       `pulsesink`: one volume per room, finding 12).
     - **Later on 2026-11-28, test 13 on the host** (BubbleUPnP on room 1,
       tutonaut on room 2, the same album queued in both): tracks 01–07 passed in
       sync. Stream linger verified (`dms_streams` follows the helpers, 0 at the end).
       - Track 08: room 2 fell out of the session (helper 5 s to be ready, gmrender
         gave up after 3 s). Fixed: gmrender waits 15 s (fork `85add42`).
       - From track 09: my container `make dlna-build` mid-test broke the host's
         `target/dlna` (absolute helper link). Fixed: relative link. **Never build
         into `target/dlna` while a host test runs.**
       - **Before the rerun:** `make dlna-build` on the host (gmrender's install
         has container paths now), restart dms and both gmrenders.
     - **Third test 13 run on the host (16:04–16:46): passed.** 10 tracks, one
       session each with both rooms, in sync, control from room 1 reached room 2,
       no fallback. Test 14 for those 45 min passed flat
       (`target/dlna-soak-20261128-1600.csv`); the night run is still to do.
       gmrender's RSS grows about 0.25 MB a track: to watch.
     - **Each room's own output (solved).** `--gstout-audiopipe 'pulsesink device=…'`
       reaches PipeWire (`target.object` set), but WirePlumber 0.5.19's saved
       routes (`node.stream.restore-target`, set by earlier pwvucontrol moves)
       win. pwvucontrol's "Default (…)" label is misleading; `pw-link -l` shows
       the real link (a probe to the loopback card was linked right). **Fixed:**
       `wpctl settings --save node.stream.restore-target false`, verified with
       `pactl` at a track change (each room on its `target.object`). Doc: test 13, per-room
       output, steps 3 and 4 (with a pactl/PipeWire tools table).
     - **Evening 2026-11-28:** test 13 with `pipewiresink` in both rooms passed
       (10 tracks; host test 11 passed too; the crackle at the start of a beep is
       the test tone). Open from it: the link to the output destroyed mid-track
       in both rooms at once (journal not looked at yet), and new `pipewiresink`
       streams starting at volume 0. README explains `restore-target`; a
       pwvucontrol bug report was sent by the user as
       https://github.com/saivert/pwvucontrol/issues/125 (`docs/dlna-tests.md`,
       test 13, step 5).
       The daemon's RSS jumped 7.4 → 13.5 MB once, during the output
       experiments, not in normal runs.
     - **`docs/session-sender.md`** (2026-11-28) is the main doc of dms's helper:
       `gst-snapcast-session` since 2026-12-02 (before, a cargo example of
       `gst-plugin-snapsink`); its interface with dms is arguments in, a versioned
       line protocol out, exit at the end or when stdin closes (control goes
       through Snapcast); its role in the protocol (one feeder, not part of it);
       why to replace it and how (a real tool first, then the daemon supervising
       helpers, or decoding in Rust with symphonia; GStreamer in the daemon
       rejected); Snapweb (two options in the helper, about an hour; making it
       good is more). Nothing of it decided.
     - Findings 1–10 with solutions: `docs/dlna-tests.md`, "Findings". The volume
       solution (finding 6) was built 2026-11-29, changed: one volume per room
       (finding 12).
     - **Following a room to the next track** (finding 8): designed in
       `docs/dlna.md`, not built. The user decides later whether and when; the
       current state is acceptable for now. Three ways are written up there:
       - the follow design (dms moves followers; gmrender stays and follows);
       - **the relay in gmrender** (the user's idea, liked as "in line with DLNA"):
         the leader forwards URIs, Play and Stop to other renderers. **Relaying
         is a flag only the master has** (user): `--relay` on one gmrender, which
         then relays to **all other renderers** by default (`--relay-except`,
         `--relay-to`). Followers are plain renderers, so no loops. Only idle
         rooms, or rooms still playing the master's last URI, are relayed to. It is
         separable from the Snapcast changes, useful for classic DLNA too, and
         the first upstream PR candidate;
       - Snapweb's groups as follow groups.
     - **Snapweb isn't served in the DLNA setup** (the helper asks for JSON-RPC
       only). Finding 11: snapsrc joins by setting its *group's* stream, so
       Snapweb-grouped rooms would drag each other. Decide before offering
       Snapweb.
     - **Upstream plan** (`docs/dlna.md`, "Offering the changes upstream"): an
       issue first, then small PRs, one idea each, off by default, Snapcast-free
       where possible. The relay goes first. The session-aware gmrender output
       stays in the fork. dms's negotiation and feeder are offered in a general
       form ("a configured type gets a URL from a configured command").

     State at the end of 2026-11-27 (details: `docs/dlna.md` status and PoC steps,
     `docs/dlna-tests.md` "Where we stand"):
     - **Steps 1–4 done, step 5 prepared.** The chain works on the host with
       BubbleUPnP (tests 10–12):
       1. BubbleUPnP sends the item's ordinary `/res` URL.
       2. gmrender (`--snapcast-sessions`) asks with HEAD/GET and
          `Accept: audio/x-snapcast-tcp`.
       3. dms (`-snapcastStream 'snapcast-tcp://{host}:1704/{stream}?control=1705'`,
          `-snapcastFeeder`, by default `gst-snapcast-session` on `PATH`) opens a
          session per item (`dms-<sha1 of path>`, one helper process each) and
          answers with the URI.
       4. `snapsrc` joins it.
       5. Pause, seek, volume (room's Snapcast volume) and the end of the track go
          through the session.

       Two renderers in one session passed in the devcontainer (SOAP).
     - **Where the code is:**
       - engine `client/session.rs`: join, properties in, `Stream.Control` /
         `Client.SetVolume` out;
       - snapsrc: URI handler `uri.rs`, message `snapcast-session`, signals
         `stream-control` / `set-server-volume`;
       - snapsink: position, duration, `stopped` at EOS, a bus warning when `auto`
         falls back to embedded;
       - `crates/gst-snapcast-session`: the helper (until 2026-12-02 the example
         `snapsink/examples/session-sender.rs`);
       - dms fork: `snapcast.go`, `snapcast_feeder.go`, `README-snapcast.md`;
       - gmrender fork: `snapcast_session.c` and the session branch in
         `output_gstreamer.c`.
     - **Docs:** `docs/dlna.md` (design and history), `docs/dlna-snapcast-protocol.md`
       (for implementers), `docs/dlna-tests.md` (tests 0–14), gotchas in
       `docs/testing-host.md`.
     - **Open:** how `snapsink` (or the daemon) publishes the session URIs per
       transport, so that dms needs no `-snapcastStream`; an ffmpeg `SessionFeeder`
       (maybe); gapless `SetNextAVTransportURI` into a session.
     - **Not pushed:** everything since 2026-11-25. Forks first (dms `852a2ed`,
       gmrender `455b52a`, both on `aanno/fixes`), then this repo.
     - The user found long back-and-forth days confusing: start each session with a
       short, plain recap.
   - the snapsrc wander experiment (Open items), measured as usual;
   - upstream PRs for the 14 fork commits (2026-12-02: 5 accepted upstream).
   Known, older: `snapcast-control`'s crate doctest calls `serve_http` and fails with
   `--no-default-features` (a small fork fix).
4. **Done on 2026-11-24:** `listen.sh` rejects a file path in `STREAM` (it's the
   name; the audio is `SRC=file:…`); README table of the listening-test variables; the
   numbered host test plan (`docs/testing-host.md`); DLNA design `docs/dlna.md` and
   tests `docs/dlna-tests.md`; forks `dlna/dms`, `dlna/gmrender-resurrect` added;
   `make dlna-build`. **Pushed** by the user up to `df00590` (this repo, including the
   devcontainer with Go and libupnp). **Not pushed yet:** this repo's session-end
   commit; check the forks `5e97329` (dms) and `f5997b3` (gmrender) are pushed too.
5. **Housekeeping:** the xerj index (`ax-docs`, `ax-snapcast-rs-docs`) is a snapshot from
   before 2026-11-21; reindex on the host before relying on it (`docs/claude/mcp-xerj.md`).
6. **Offer, not done:** start the C++ client in `listen.sh pair` with `--instance 2`, if the
   user wants `pair` to show Snapweb's instance mechanism (both clients have the same MAC;
   their ids differ already).

## State

What works, with the tests that cover it (all details in the archive and in
`docs/testing.md`):

- **Workspace:** `gst-snapcast-engine` (no GStreamer), `gst-snapcast-common` (logging
  bridge), `gst-plugin-snapsink`, `gst-plugin-snapsrc`. snapcast-rs is a submodule (fork
  `aanno/snapcast-rs`, branch `aanno/fixes`). Crates, rules, threads and logging:
  `docs/architecture.md`.
- **Sender** `snapsink`: one server per port, in the user's shared daemon
  `gst-snapcast-daemon` (`mode=auto`, the default, autospawned; `shared`) or embedded in
  the process (`mode=embedded`, the fallback, and always for `port=0`, read
  `bound-port`); each sink feeds its own stream, further names join the running server.
  `active-mode` tells which. Paces non-live sources. mDNS announce. Control plane: JSON-RPC (TCP,
  HTTP/WebSocket) and Snapweb (`control-port`, `http-port`, `snapweb-dir`; opt-in), tags as
  stream metadata, `controls` with `Stream.Control` as the bus message
  `snapcast-stream-control`. PCM and FLAC (default `pcm`).
- **Receiver** `snapsrc`: embedded client, PTS from server time; adjusts the downstream
  audio sink to `slave-method=resample` (`adjust-sink`); provides no clock; fills gaps with
  silence flagged GAP; reconnects; client id with automatic `instance`; server volume/mute;
  mDNS discovery.
- **DLNA PoC** (`docs/dlna.md`): Snapcast sessions negotiated on a media server's
  ordinary resource URL, `snapsrc` as `snapcast-tcp://` URI handler that follows and
  controls a session, dms feeding a session per item, gmrender mapping its actions to
  the session. Host tests 10–12 passed with BubbleUPnP.
- **Logging:** `tracing`/`log` bridged into the GStreamer debug log (`snapcast-*`
  categories); `GST_SNAPCAST_TRACING=0` turns it off.
- **Tests:** `make check` (unit, loopback, lifecycle, control, logging, reconnect),
  `make test-interop` (C++ peers both ways), `make test-aloop` (timing on the snd-aloop
  card), `make test-endurance` (F3, an hour), `make test-mdns`. Green in the devcontainer;
  on the host last checked fully on 2026-11-19.
- **Timing design** (details in the module docs of `snapsink/imp.rs`, `snapsrc/imp.rs`,
  `snapsrc/align.rs` and `gst-snapcast-engine/src/client.rs`). Engine times are µs of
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

## Open items (timing and evaluation)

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

## Decisions in force

Short form; dates and reasons in the archive. CLAUDE.md has the coding rules.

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
  coordinated host-wide by lock files; C++ clients need `--instance` above the snapsrc numbers.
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
- 2026-11-21: **control direction**: Snapweb is the UI (served from `snapweb-dir`, never
  vendored); JSON-RPC is the only inter-process control interface (no D-Bus, except an
  optional MPRIS add-on); the contract is the trait `SnapControl` in `snapcast-control`.
  Reference submodules are read-only.
- 2026-11-22 (user): **Conventional Commits** here too, enforced by `.githooks/` (`make setup`).
- 2026-11-22 (user): **P4 ends with go**; `docs/evaluation.md` agreed.
- 2026-11-22 (with the user): **shared server across processes**, done the same day
  (`docs/shared-server.md`, its "Decisions" section has the details). The first
  pipeline with `snapsink` starts one server instance (with control and Snapweb, if
  enabled); each further pipeline adds a *stream*; the instance ends with the last
  pipeline. Outline (details in a design doc first):
  - a separate **daemon executable** (engine + IPC server, no GStreamer) owns server,
    control, Snapweb and mDNS; `snapsink` becomes a thin IPC client; no leader election;
  - **per user**: Unix socket in `$XDG_RUNTIME_DIR`; **autospawn only** (exits after the
    last sink plus a grace period); no systemd;
  - IPC carries PCM with `CLOCK_MONOTONIC` timestamps, so the timing work survives;
  - **default mode is shared** (user's wish); embedded stays available and is the default
    where no daemon can be spawned (Android). Settled: `mode=auto` falls back to
    embedded with a warning;
  - prerequisite: **L1**.
- 2026-11-22 (user): **`snapsink` is lean by default** (features `shared` on, `control`
  off; the daemon serves the control API), and **`snapcast-control`'s JWT
  authentication is an optional feature `auth`, off by default** (fork `60cb098`).
- 2026-11-27 (user): **DLNA: content negotiation, not a second resource.** A renderer
  asks for the item's ordinary URL with `Accept: audio/x-snapcast-tcp` and gets the
  session URI; control points stay unchanged. BubbleUPnP passes on neither a
  `snapcast:` protocol nor an unknown MIME type (tests 1–9). Transports are chosen
  by `Accept` q values, and each side's list comes from what it can serve or play
  (gmrender: the GStreamer registry's URI handlers).
- 2026-11-27 (user): **naming `snapcast-tcp`** (URI scheme `snapcast-tcp://`, MIME
  `audio/x-snapcast-tcp`); `snapcast-ws` reserved for WebSocket audio.
- 2026-11-27 (user): **dms feeds sessions through a `SessionFeeder`**, scoped to the
  session feed, not a configurable media backend. The PoC implementation is one
  `session-sender` helper process per session (GStreamer, `snapsink mode=shared`),
  not `go-gst` (only v0.0.x, days old). dms stays pure Go.
- 2026-11-27 (user): **`mode=auto` falling back to embedded posts a bus WARNING**; a
  daemon socket path too long for a Unix socket is a configuration error in every
  mode.
- 2026-11-27 (user): **snapsrc applies the server volume with the C++ snapclient's
  curve** `(10^v − 1) / 9` (default software mixer), not linearly like snapclient-rs:
  even dB steps, and the same loudness as C++ rooms at the same percent (DLNA test 11d).
- 2026-11-28 (user): **a released stream is removed after a linger time** (default
  60 s, `ServerOptions::stream_linger`; the daemon decides with
  `--stream-linger-secs`, `none` keeps the old behaviour). Before, it stayed until
  the server stopped (L1), and dms's one stream per item piled up dead streams on
  the long-lived daemon (DLNA test 12, third host run).
- 2026-11-29 (user): **`pulsesink` is the recommended sink on PipeWire desktops**
  again, `pipewiresink` an option with caveats (tags ignored, link loss on a
  refused renegotiation, no rate matching from `adjust-sink`). Replaces the
  recommendation of 2026-11-28. `docs/pipewire.md`, section 2.
- 2026-11-29 (user): **`snapsrc` names what plays with tags**, never with the
  sink's properties (the sink belongs to the application). First for sessions;
  without metadata no tag (way a). Next candidates: our servers send metadata to
  clients as a `custom-protocol` message (way d, optional, C++ clients only log a
  warning), and a watch-only control connection for C++ servers (way c).
  `docs/pipewire.md`, section 1.
- 2026-11-22 (user): **the audio between `snapsink` and the daemon stays on our socket
  protocol** with absolute `CLOCK_MONOTONIC` timestamps; GStreamer as the transport and
  timestamps made in the daemon were discussed and rejected (`docs/shared-server.md`,
  "Alternatives considered").
- 2026-12-02 (user): **make Snapcast much simpler, without any configuration.** The
  PoC shows that this is possible. Details to be worked out with the user.

## Known limitations (open)

Fixed ones (L2–L5, L7–L10, L12, L13) are in the archive.

| # | Limitation | Where | Current workaround | Fix |
|---|---|---|---|---|
| L1 | ~~Streams are fixed once `SnapServer::serve()` runs~~ | snapcast-rs server | — | **Fixed 2026-11-22** (fork `1b5b3b5`, upstream PR candidate): `ServerCommand::AddAudioStream` for embedder-fed streams; URI-based `Stream.AddStream` stays rejected (upstream's "application-owned" stance). Engine and snapsink use it. Left: streams are shared only within one process (the daemon) |
| L6 | Sink input is only S16LE/S32LE; no S24_32LE | `snapsink` | `audioconvert` upstream | When finishing snapsink |
| L11 | snapcast-rs cannot serve **audio** over WebSocket (C++ snapserver: `/stream` on port 1780, used by Snapweb's in-browser player). Its WebSocket endpoint carries only JSON-RPC (upstream README: "No WebSocket audio transport") | snapcast-rs server | — | Only if a WebSocket audio client must work with `snapsink`; a separate snapcast-rs change |
| L14 | `snapsink` and `snapsrc` **in one pipeline** never reach PLAYING: snapsink prerolls and waits for PLAYING, the receiver's sink waits for its first buffer | both elements, GStreamer preroll | `async=false` on one sink (e.g. `snapsink async=false`); documented in `docs/pipelines.md` 5.4 | Won't fix (2026-11-21): a rare setup |
| — | No authentication on the control API in `snapsink` (snapcast-control has auth, off) | `snapsink` | opt-in ports, local network | Later, if needed |

## Plan

1. ~~**L1 in the fork**~~ done 2026-11-22 (see Resume here).
2. ~~**Design doc for the shared-server daemon**~~ agreed 2026-11-22 (`docs/shared-server.md`).
3. ~~**The daemon**~~ done 2026-11-22 (all five steps of the design doc). Left: the
   user's test on the host.
4. **Next candidates** (the user's choice): the wander experiment (Open items); upstream
   PRs for the fork commits (now 15, including runtime streams and the `auth` feature).

5. **Upstream plan** (2026-11-28, with the user):
   - **snapcast-rs:** PRs for the fork commits (15, including runtime streams and the
     `auth` feature) to `metaneutrons/snapcast-rs`, one per change.
   - **gmrender-resurrect and dms:** `docs/dlna.md`, "Offering the changes upstream".
     Both contacted by the user (by 2026-12-02): the dms maintainer is interested;
     no answer from gmrender-resurrect yet. Ask the maintainers first (an issue), then small PRs, one idea each, off by
     default, without Snapcast in the general parts. Order:
     1. the gmrender **relay** (useful for classic DLNA; not built yet);
     2. small fixes: the locale fix in gmrender, dms's non-Snapcast fixes;
     3. dms's negotiation plus feeder in a general form ("a configured type gets a
        URL from a configured command");
     4. the session-aware gmrender output only if upstream wants Snapcast support.
        Otherwise it stays in the fork.
   - Before any PR: the forks pushed, and the PoC state tested on the host.
6. **PipeWire** (2026-11-28, `docs/pipewire.md`):
   - **What the desktop shows** (section 1, rewritten 2026-11-29): `snapsrc` sends
     title, artist and album as tags (one tag path). Host test 14 (2026-11-29):
     `pulsesink` shows the tags, `pipewiresink` ignores them (an upstream patch
     candidate); WirePlumber's key doesn't follow the title. Tags for sessions with way a (no tag
     without metadata): built 2026-11-29; host test 15 passed for the tags
     (pavucontrol shows title and artist), but found that **a room's stream volume
     went back to 100 % at every track** (gmrender set playbin's volume each
     track; `pulsesink` took it over). Fixed in gmrender `cf1962b` (set only on a
     change), re-check passed (test 15 step 5; `docs/dlna-tests.md` finding 12). The gmrender
     stopgap: built (below). Next: the `pipewiresink` patch, then decide on d (our
     metadata as a `custom-protocol` message on the audio connection, preferred) and
     c (a watch-only control connection, for C++ servers). The user leans towards
     building both. Also planned: gmrender defaults the sink's `client-name` to
     its `-f` name;
   - **`pulsesink` is recommended again** (user, 2026-11-29; `pipewiresink` was
     recommended 2026-11-28 to 2026-11-29, after DLNA test 13 passed with it).
     Why (`docs/pipewire.md` section 2): `pipewiresink` ignores tags, loses its
     link on a refused format renegotiation (pipewire-pulse absorbs it), and
     stays at `slave-method=none`. `make listen-recv` defaults to `pulsesink`
     when a PulseAudio server answers (not in a container). `pipewiresink`
     stays an option;
   - **planned for `pipewiresink`** (user, 2026-11-29): an upstream patch (tags →
     `media.title`/`media.artist`, never `media.name`): **written 2026-11-29** in
     the temporary checkout `pipewire/` (branches `pipewiresink-tags-1.6.12` for
     the host test 17, `pipewiresink-tags` from master for the MR). Host test 17
     steps 1–2 passed (2026-11-29), but pavucontrol shows only
     "`application.name`: `media.name`" (test 16), so **revised the same day**
     (user): `media.name` from the tags too, but only if the stream has an
     `application.name` (WirePlumber's key is then `application.name:<room>`):
     `0182d8865` (1.6.12) and `33e43a6f0` (master), host test 17 step 4 passed
     (2026-11-29); open: mid-stream title change (step 3). **MR opened by the
     user 2026-11-30:**
     https://gitlab.freedesktop.org/pipewire/pipewire/-/merge_requests/3210
     (`33e43a6f0`; asks whether a 1.6 MR is wanted). Test 16 step
     4 passed too (the bold name in pavucontrol stays "gmediarender": the
     PipeWire client is per process). Also a
     gmrender stopgap behind a switch, off by default (DIDL title into
     `stream-properties`, NULL instead of READY per track; marked as a hack in
     code and docs): **built 2026-11-29** (`--gstout-pipewire-titles`, gmrender
     `7792b89`); host test 16: works, but invisible in pavucontrol; since
     `75b9242` it also sets `media.name` and `application.name` (= `client-name`),
     host re-run passed (test 16 step 4). **One volume per room** (user,
     2026-11-29): **built** (`snapsrc` `apply-volume`, gmrender `36d1000`):
     BubbleUPnP, Snapweb and pavucontrol show and set the same volume (cubic
     percent); the stream's volume wins at a session start; `pulsesink` only
     (`pipewiresink` has no volume); replaces finding 6's solution there.
     Checked in the devcontainer; host test 18 passed for BubbleUPnP and
     pavucontrol (2026-11-29). Fixed from it: a bounce after quick steps
     (gmrender `455b52a`, a 0.5 s quiet window), and a resume after a long
     pause (`session-sender --pause-exit`, default 30 min, the user). Open:
     Snapweb in the DLNA setup (`docs/dlna.md`). **Next** (the user, 2026-11-30; fork access
     came with MR 3210): a second `pipewiresink` patch, `volume`/`mute`
     properties (`docs/pipewire.md` section 2, "A patch for `pipewiresink`:
     volume"), so that rooms on `pipewiresink` get one volume too. MPRIS for gmrender: an idea, not planned;
   - the link losses: the journal shows a refused format renegotiation
     (`port_set_param(Format) failed`) at 18:52:20; nothing for 18:58:33. A room
     node error at 18:00:48 lines up with the daemon's RSS jump (hypothesis: a
     stalled client). To decide: gmrender restarts its pipeline after a sink
     error during a session;
   - **capturing desktop audio** (section 3, rewritten 2026-11-29, not urgent;
     the user: move a playback in pavucontrol onto a named "Snapcast" output).
     Promising: A (a null sink plus `pipewiresrc ! snapsink`, no code) and C
     (PipeWire's own `module-snapcast-discover`, since 1.1.82: it creates the
     sink and asks the server with `Stream.AddStream tcp://…?mode=client`; needs
     a snapcast-rs hook for URI requests and a TCP reader in the daemon). D (our
     own PipeWire node) only if C's delay matters; B probably never. First step
     when it's picked up: try A, and C's PipeWire side against the C++
     snapserver.

**First (2026-11-30): PipeWire's rules for AI agents** (`pipewire/CLAUDE.md`,
`docs/pipewire.md` section 2): no AI-written commit messages or MR texts, no
Co-authored-by trailer, no agent writes to GitLab, and the agent guides instead of
writing the code. MR 3210's commit breaks this; the user keeps it as it is
(2026-11-30). A review comment questioned the en dash: branch
`pipewiresink-tags-v2` (pulsesink's `'%s' by '%s'`, a second commit translates
it). **Merged 2026-12-02** to PipeWire master as `bf6897fb7`, without the
translation; the tags-v2 gettext commit `09b645de7` is obsolete. The **`pipewiresink` volume patch**: the user answered the six
questions and asked the agent for the code; **written 2026-11-30** (branches
`pipewiresink-volume`, `pipewiresink-volume-1.6.12` in `pipewire/`, placeholder
commit subject); next: host test 19, the user's review and questions about the
alternatives, then the user's own commit message and MR.

**Next session** (the user, 2026-11-29; to be carved out then):
1. **`session-sender`:** `docs/session-sender.md`, "Ways forward", point 1 **done
   2026-12-02**: `gst-snapcast-session` (`crates/gst-snapcast-session`; the user
   chose a crate of its own, the shared server only with dms's values as defaults,
   stdout for a versioned line protocol and stderr for the log, and dms following:
   dms `d408e6c`, the default feeder when on `PATH`). Checked in the devcontainer
   (its test against an in-process daemon, dms's tests). **Host run 2026-12-02**
   (the standard test-term scripts, BubbleUPnP on both rooms, three tracks):
   sessions opened (`ready` within the second), the second room joined, play,
   pause, seeks and `ended` worked; **found:** the helpers outlived dms (a panic on
   the closed stderr hung them), fixed the same day; the second run, without
   `-snapcastFeeder` (the helper from `PATH`), **passed**, the exit with dms
   included (host test 20 in `docs/testing-host.md`). Point 3, way a, **done
   2026-12-02**: the daemon supervises the helpers (`OpenSession` in the IPC
   protocol, the daemon's `sessions` module; dms `9e5153a`, `DaemonFeeder`, the
   default; `-snapcastFeeder` keeps dms running a helper itself). The user's
   choices: sessions outlive dms (a restarted dms gets them back, `reused`), dms
   starts the daemon if none runs, unheard sessions later as a step of their own.
   Checked in the devcontainer (tests; dms, daemon and helper end to end, a dms
   restart reusing the session). Host test 21 (2026-12-02) passed (step 5 on the host:
   the rooms play on after a Ctrl-C for dms; the re-attach seen in the devcontainer).
   **Unheard sessions done 2026-12-02** (`docs/session-sender.md`, way forward 4; the
   user's choices: pause in place, then idle 120 s; after 5 s without listeners; the
   count in `snapsink` for every application): the engine counts a stream's listeners
   (`StreamHandle::on_listeners`), the daemon sends them on request (IPC frame
   `Listeners`, opt-in by `Acquire.listeners`, version stays 2), `snapsink` posts
   `snapcast-stream-listeners`, and the helper pauses (`--unheard-pause`, line
   `unheard`). Finding 5 solved. **Host test 22 passed** (2026-12-03, all seven
   steps, `docs/testing-host.md`): a paused room stays connected, so a pause doesn't
   count as unheard; an unheard session resumes where it paused.
2. **Next after host test 22: Snapweb for DLNA** (the user, 2026-12-02). The design
   allows it now: Snapweb would show the `dms-…` streams (title, position) and the
   rooms with their volumes; play and pause from Snapweb work already; a room moved
   to another stream in Snapweb lets the old session pause after 5 s (listener
   count). To do:
   1. **Serve it from the daemon: done 2026-12-03, host test 23 passed.** The daemon
      serves Snapweb on 1780 for servers whose first sender asks for no HTTP port,
      if `snapweb/index.html` is in `$XDG_DATA_HOME` (`~/.local/share`) or
      `$XDG_DATA_DIRS`; `--http-port`/`--snapweb-dir` (`none`) and env vars
      override; a taken port leaves the server without HTTP (warning). `snapsink`
      no longer warns about control settings it left open. dms and the helper
      unchanged. `docs/shared-server.md`. Test findings: a room moved in Snapweb
      onto a paused (unheard) stream needs Play in Snapweb; gmrender shows the old
      session's state (step 4); Snapweb is there only while a session is open (the
      daemon runs a server only then; keep one up without senders? the user's
      call: the user, 2026-12-03: **Snapweb may go away when nothing plays**);
      `Client.OnVolumeChanged` reaches a WebSocket controller twice.
   2. **Snapweb groups: done 2026-12-03** (the user's choice: `snapsrc` takes a group
      of its own on purpose). A session's client leaves a shared group first
      (`Group.SetClients` with the others), so it moves alone; no follow groups.
   3. **Room names: done 2026-12-03.** `client-name` is the client *software* name,
      so instead: `snapsrc` `display-name` (`Client.SetName` when joining, if the
      client has no name yet, so a rename in Snapweb stays), and gmrender gives it
      the room's UUID as `host-id` and its friendly name. Instance locks now count
      per host id, so each room is instance 1 with a stable id (it was `<MAC>` and
      `<MAC>#2` in connect order, and swapped). Host test 24 open.
   4. **A room moved in Snapweb: done 2026-12-03.** The engine follows its group
      to the other stream (`Group.OnStreamChanged`, or `Server.OnUpdate`). Commands
      go there, and a reconnect rejoins it. The item's URL travels dms →
      `OpenSession.url` → the helper's `--item-url` → a `location` tag → `snapsink`'s
      metadata `url` → `Properties.url` → `snapsrc`'s message (`stream`, `url`).
      gmrender (`9cff87b`) shows it as its transport URI through a new output hook
      (`set_uri_callback`) and rewrites its session URI, so a Stop and Play rejoins
      the new stream. Host tests 24 and 25 open. **All of step 2 is done; stop
      before the relay** (the user, 2026-12-03).
      Observation (the user, 2026-12-03): dms uses all this **without GStreamer in
      it** (two frames on the daemon's socket). The daemon is the integration point
      for media servers. Documented in `dlna/dms/README-snapcast.md` ("How dms plugs
      into gstreamer-snapcast-rs"), `docs/dlna.md` ("How dms plugs in"), and
      `docs/dlna-snapcast-protocol.md` section 5.
   5. Done or not possible: volume across tracks (rooms on `pulsesink`;
      `pipewiresink` waits for its volume patch); Snapweb's browser player needs
      WebSocket audio (L11), which snapcast-rs lacks.
3. **The relay in gmrender** (`docs/dlna.md`): first without Snapcast (to offer
   upstream), then the Snapcast variant (open question 5, following a room).

**After that** (not scheduled): upstream PRs for the fork commits; finishing `snapsink`
(L6, Android build and CI); infrastructure (CI, packaging); L11 if a WebSocket audio client
must work; a longer F1 listening session.
