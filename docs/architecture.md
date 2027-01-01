# Architecture and interfaces

Why this project exists and how it compares (part 0), how it is built (part 1), what an
application or user sees of it (part 2), and where it stands on licence and publishing
(part 3). Related documents:

- [README.md](../README.md) and the guides `README-*.md`; the crates' own READMEs (properties,
  flags); [development.md](development.md): getting started.
- [testing.md](testing.md): tests and their gotchas.
- [claude/memory.md](claude/memory.md): current state, decisions with dates, known
  limitations (L1…) and the plan. When this document and memory.md disagree about
  *state*, memory.md wins; this document describes the design.
- [gstreamer-plugins/](gstreamer-plugins/): the original design discussion (background).
- The module docs of `snapsink/imp.rs`, `snapsrc/imp.rs` and
  `gst-snapcast-engine/src/client.rs`: the timing design in detail.

## Part 0: Why Snapcast in GStreamer

### What it is

This is not a port of Snapcast. Two GStreamer elements **embed** the
[snapcast-rs](https://github.com/metaneutrons/snapcast-rs) libraries: `snapsink` runs a
Snapcast server inside the pipeline, `snapsrc` a Snapcast client. The wire protocol,
codecs, time sync and server state all come from snapcast-rs; this project adds the
translation between GStreamer and those libraries, and above all the mapping between the
two clock domains (GStreamer's pipeline clock and Snapcast's server timeline).

### What it is for

- **Any GStreamer source becomes a multiroom stream.** Desktop audio (`pipewiresrc`, no
  loopback device), files and web radio in any codec GStreamer decodes (`uridecodebin`),
  RTSP, WebRTC, a DLNA renderer.
- **Any sink becomes a synchronized room.** PipeWire, PulseAudio, ALSA, Bluetooth via
  PipeWire, a file, or another network stream.
- **Processing in the pipeline,** per room or before sending: EQ, room correction,
  crossovers, LV2, resampling.
- **Multiroom inside applications that already use GStreamer**, without FIFOs or extra
  daemons. The typical case is Mopidy: its usual Snapcast setup writes into a FIFO
  (`… ! filesink location=/tmp/snapfifo`) that a separate snapserver reads. With this
  project it is `… ! snapsink`. Likewise gmrender-resurrect, Rygel, or an Android app built
  on GStreamer for Android (the sender is meant to run there).

- **Multiroom for programs without GStreamer.** `gst-snapcast-daemon` has no
  GStreamer in it. A program opens a session on its Unix socket (`OpenSession`), and
  the daemon runs the GStreamer helper `gst-snapcast-session`. The DLNA PoC's dms
  (Go, no cgo) works this way (`docs/dlna/dlna-design.md`, "How dms plugs in").

**When not to use it:** a plain receiver, e.g. a Raspberry Pi on an amplifier, is simpler
with the C++ `snapclient` or `snapclient-rs`. A full multiroom server with sources,
groups and persistence out of the box is `snapserver`.

### Pros and cons

**Pros**

1. **Sources and outputs:** everything GStreamer can produce or play (see above).
   snapserver-rs reads pipe, file, TCP, process, AirPlay and librespot; snapclient-rs
   plays via cpal/ALSA.
2. **Processing** in the same pipeline, with GStreamer's elements.
3. **Embedding:** one element instead of a FIFO plus a daemon.
4. **Exact sender timestamps:** a pipe source can only stamp audio with the time it read
   it. `snapsink` takes the time from the pipeline clock (running time plus latency).
5. **Possible, not tested:** video in sync with multiroom audio, because `snapsrc`'s
   timestamps are on the Snapcast timeline. C++ Snapcast has no answer for that.
6. **Tooling:** `gst-launch-1.0` for ad-hoc setups, `GST_DEBUG` and GStreamer tracers.

**Cons**

1. **The hard part is ours.** Mapping the GStreamer clock onto the Snapcast timeline was
   most of the work (L12, L13, start-up alignment) and depends on the sink (`pulsesink`
   adds 130 ms latency, `alsasink` defaults to `skew`; see
   [Audio sink slaving](#audio-sink-slaving-adjust-sink)). snapclient-rs writes to a
   device and does not have this problem.
2. **Weight:** the GStreamer runtime is far bigger than a single client binary.
3. **A building block, not a product:** several streams per port only within one
   process; the room state is kept only by the shared server daemon (`--state-dir`). An application has to provide what snapserver provides as a daemon.
4. **Lifecycle:** the server lives in the application's process. If the application
   crashes or the pipeline stops, the server or its stream goes with it.
5. **Two moving upstreams:** gstreamer-rs has a breaking minor release once or twice a
   year (0.22 02/2024, 0.23 07/2024, 0.24 07/2025, 0.25 02/2026), and our snapcast-rs fork
   carries patches that are not upstream yet (memory.md lists them).
6. **Licence:** GPL-3.0, inherited from snapcast-rs. See [Licence](#licence).
7. **Receivers already exist everywhere** (C++ snapclient, Snapdroid). `snapsrc` is worth
   it mainly when the receiver needs processing or an unusual output.

### Compared with snapcast-rs

snapcast-rs has two layers: **libraries** (`snapcast-proto`, `snapcast-client`,
`snapcast-server`; protocol, codecs, time sync, server state, no devices, ports or files)
and **binaries** (`snapclient-rs`, `snapserver-rs`; audio devices, sources, config, the
JSON-RPC control plane). This project replaces the binaries' role with GStreamer elements
and reuses the libraries unchanged (apart from upstream PR candidates).

| | snapcast-rs binaries | This project |
|---|---|---|
| Receiver | `snapclient-rs`: ~1,500 lines; cpal/ALSA output; plays to the device's clock | `snapsrc` + client part of the engine: ~1,600 lines; any sink; maps to the pipeline clock and slaves the sink |
| Sender | `snapserver-rs`: ~4,200 lines; managed sources, control plane (TCP, HTTP/WebSocket), auth, config, persistence | `snapsink` + server part of the engine: ~1,000 lines; source is the pipeline; control plane planned (P2) |
| Libraries used | snapcast-client / -server / -proto (~11,000 lines) | the same, unchanged |
| Deployment | daemons, configured by files and command line | elements inside an application or `gst-launch` pipeline |

**Is it simpler?** Not as code. The receiver is about as large as snapclient-rs, because
fitting into GStreamer's timing model (pipeline clock, latency, sink slaving) is more work
than writing to an ALSA device. The sender is much smaller, because GStreamer provides the
sources, and because the control plane is still missing. The simplicity is for **users and
integrators**: one element instead of a FIFO and a daemon.

## Part 1: Architecture

### Crates

| Crate | Depends on GStreamer | Role |
|---|---|---|
| `crates/gst-snapcast-engine` | **no** | Glue around snapcast-rs: the shared tokio runtime, one embedded server per port (`server`), the control API (`control`), streams in the shared server daemon instead (`shared`: `server::Mode`, the IPC protocol `ipc`), embedded clients with play-out times (`client`), mDNS, client instance numbers |
| `crates/gst-snapcast-common` | yes | Code both plugins need on the GStreamer side; so far the logging bridge |
| `crates/gst-snapcast-daemon` | **no** | The shared server daemon (`docs/shared-server.md`): a binary around the engine, one stream acquisition per connection on a Unix socket; the protocol is the engine's `ipc` module (feature `shared`). It also starts and supervises session helpers for media servers (`sessions`, `OpenSession`; the helpers bring GStreamer in their own processes), and for an MPD output's stream it is the MPD client of its partition (`mpd`, `Acquire.mpd`; on `mpd-partition`) |
| `crates/gst-snapcast-session` | yes | A media file as a Snapcast session in the shared server, obeying `Stream.Control`: a binary with `snapsink` built in (statically registered, mode `shared`), dms's session feeder; a versioned line protocol on stdout (`docs/session-sender.md`) |
| `crates/gst-plugin-snapsink` | yes | `snapsink` (`GstBaseSink`): PCM in, Snapcast stream out (`libgstsnapsink.so`) |
| `crates/gst-plugin-snapsrc` | yes | `snapsrc` (live `GstPushSrc`): Snapcast in, timestamped PCM out (`libgstsnapsrc.so`) |
| `crates/dlna-relay` | **no** | The standalone DLNA relay (`docs/dlna/dlna-relay.md`): a UPnP control point that watches a master renderer, deduces its commands (`dlna-relay observe`) and gives them to followers (`dlna-relay run`). It has no Snapcast and does not use the engine. It is built on the `rupnp` fork |
| `crates/mpd-stream-player` | yes | **MIT OR Apache-2.0.** Plays the stream an MPD output publishes (`stream_uri`), following the partition's state: the play rule, the choice of stream, the `<MPD>` placeholder, a `playbin` per endpoint (`docs/claude/mpd-design.md`, "The client side"). gstreamer-rs only, no MPD library |
| `crates/mpd-follower` | yes | **MIT OR Apache-2.0.** A room that plays whenever an MPD partition plays: `mpd-partition` (MPD's `idle`) plus `mpd-stream-player` |
| `crates/mpd-partition` | **no** | **MIT OR Apache-2.0.** A connection to one MPD partition on `mpd_client`: the address, joining or waiting for a partition, the published streams, a backoff. Shared by `mpd-follower` and the daemon's MPD bridge |
| `snapcast-rs/` (submodule) | no | `snapcast-server`, `snapcast-client`, `snapcast-proto`; our fork, changes go upstream |
| `rupnp/` (submodule) | no | The UPnP library (fork `aanno/rupnp`, branch `aanno/fixes`, its own workspace, excluded from ours); fixes go upstream |

```text
gst-plugin-snapsink ──┬──> gst-snapcast-common ──> gstreamer-rs
gst-plugin-snapsrc  ──┤             │
                      └──> gst-snapcast-engine <───┘
                                  │
                                  └──> snapcast-server / snapcast-client / snapcast-proto
```

The engine was called `snapcast-engine` until 2026-11-21. The `gst-` prefix marks it as
part of this project's crate family (on crates.io it would otherwise look like part of
snapcast-rs), not a GStreamer dependency. Two plugin crates rather than one
`gst-plugin-snapcast` with features (decision 2026-11-21): the split between sender
(Android) and receiver (desktop) stays explicit.

### Dependency rules, and why

**`gst-snapcast-engine` does not depend on GStreamer.** (Decision 2026-11-21, which
replaces the earlier reason.) The rule was first justified with the Android port of the
sender. That reason does not hold: GStreamer for Android exists, and `snapsink` needs it
on Android anyway. The rule stays, for these reasons:

1. **Path upstream.** Engine code is a candidate for snapcast-rs (the control plane
   already goes there, L10), and snapcast-rs will never depend on GStreamer.
2. **One timing boundary.** The engine speaks only µs of `CLOCK_MONOTONIC`
   (`gst_snapcast_engine::now_usec`). All conversion from and to GStreamer clocks, running
   time and latency happens in the plugins, so the hard part has one home.
3. **Tests.** Engine tests run without `gst::init` and without the GStreamer libraries.
4. **gstreamer-rs churn** stays in the plugin crates.
5. Minor: a non-GStreamer embedder (e.g. an Android app on Oboe/AAudio) could use the
   engine as is.

Shared code that needs GStreamer goes into **`gst-snapcast-common`**, never into the engine.

**Android portability** is a separate rule and still applies to the sender path
(`snapsink`, `gst-snapcast-common`, the engine's `server` feature): no Linux-only APIs and
no system C libraries beyond what GStreamer for Android provides. The receiver
(`snapsrc`, `client`) is desktop-only. On Android the plugins are linked statically into
the app; see [Static linking](#static-linking-rust-applications).

**Only `gst-snapcast-engine` uses snapcast-rs.** (Decision 2026-12-19, recording what
was already true.) The plugins, `gst-snapcast-common`, the daemon and the session helper
talk to the engine's API, never to `snapcast-server`, `snapcast-client`,
`snapcast-proto` or `snapcast-control` directly; they may name them in comments and
`tracing` targets (the logging bridge maps those targets to debug categories). Only the
engine's `Cargo.toml` lists them. Reasons:

1. **One place to adapt.** snapcast-rs changes (upstream releases, our fork's commits)
   touch the engine only.
2. **The engine's API is the contract.** Swapping or slimming the library (see
   [GStreamer codecs instead of snapcast-rs's](#gstreamer-codecs-instead-of-snapcast-rss-considered-2026-12-19))
   is work in the engine, not in every crate. A separate trait between the engine and
   snapcast-rs would add little beyond mocks, so there is none.
3. **The timing boundary** (reason 2 above) stays in one crate on each side.

**The MIT OR Apache-2.0 crates** (`mpd-stream-player`, `mpd-follower`,
`mpd-partition`) never depend on our GPL crates, so MPD tools under other licences
can use them (`docs/claude/mpd-design.md`, decisions 9 and 13). The other direction is
fine: the GPL daemon uses `mpd-partition`.

Other rules (see also CLAUDE.md):

- One embedded `SnapServer` per port, owned by the engine (`server::acquire_stream`).
  Each `snapsink` feeds one named stream; further stream names join the running server
  (`ServerCommand::AddAudioStream`, since L1, 2026-11-22). A released stream stays on the
  server until it stops, so clients keep their assignment across a sender restart.
- Async work runs on `gst_snapcast_engine::runtime()`. GStreamer streaming threads never
  block on async code without a bound.

### GStreamer codecs instead of snapcast-rs's (considered 2026-12-19)

The question: a minimal snapcast-rs fork with only the wire protocol, with GStreamer
doing the rest, still compatible with C++ Snapcast. **Not done; no fork.** Two
snapcast-rs options are kept as a plan, to start only on a concrete need.

**Why no minimal fork.** We use about 15,000 lines of snapcast-rs: `snapcast-proto`
(~2,400), `snapcast-server` (~5,200), `snapcast-client` (~4,400), `snapcast-control`
(~2,900). GStreamer could replace only ~2,000–3,000 of them: the codecs (server
encoders ~800, client decoders on symphonia and opus-decoder ~800) and the client's
resampler (~180). The rest is the wire format, time sync, sessions, groups and the
JSON-RPC/HTTP control that C++ snapclient, snapserver and Snapweb rely on, so a fork
would keep it and maintain it alone, without upstream. Also, the daemon is
GStreamer-free and receives PCM over its IPC, so the Rust encoders stay for it anyway.
The current dependencies are pure Rust (fine for Android), and the timing is measured
(~1 ms, an hour's endurance).

**The two options,** each a small, upstreamable snapcast-rs PR behind a feature flag,
with the wire format unchanged (so C++ compatibility is unaffected):

1. **Client: pass encoded chunks through.** `snapcast-client` hands out the codec
   header and the encoded chunks with their server timestamps, and the decoders
   (symphonia, opus-decoder) become an optional feature. `snapsrc` decodes with
   GStreamer (`flacdec`, `opusdec`, …): the C libraries instead of symphonia and the
   young pure-Rust `opus-decoder`, and no symphonia in the receiver. Its latency
   answers must then include the decoder's.
2. **Server: accept encoded chunks.** `snapcast-server` takes the codec header and
   encoded chunks from the embedder. `snapsink` could encode with GStreamer (`flacenc`,
   `opusenc`); the daemon and IPC senders keep the Rust encoder.

**Effort:** about a week per snapcast-rs PR with tests; one to two weeks for the
engine and plugins; then `make test-interop` and the aloop timing tests (the play-out
schedule moves behind a decoder).

**When it becomes worth it:** a decoding problem in `snapsrc` (symphonia or
`opus-decoder` against C++ servers); size or build time on Android; `flacenc`'s CPU
cost on weak senders; or dropping symphonia from the receiver for its own sake.

### Threads

| Thread | Created by | Runs |
|---|---|---|
| GStreamer streaming threads | GStreamer | element code; calls into the engine (`acquire_stream`, `send_pcm`, `connect`, `recv` with a bound) |
| `gst-snapcast-engine` (tokio, multi-threaded) | `gst_snapcast_engine::runtime()`, on first use | snapcast-rs server and client tasks, engine event tasks (per server: the event loop, the listener count, `GetStatus` after events and every 2 s, and with a state file the saving task, its writes in `spawn_blocking`) |
| one per stream | snapcast-rs `SnapServer::serve` | the stream's encoder, on its own current-thread runtime |
| mdns-sd daemon | `mdns-sd` | announcement (snapsink) and discovery (snapsrc) |
| one per connection (daemon only) | `gst-snapcast-daemon` | reads a sender's frames and feeds its stream (`send_pcm` blocks: backpressure) |
| one writer per connection (daemon only) | `gst-snapcast-daemon` | sends `Command`s and `Listeners` to the sender (they arrive on the engine runtime, through an `mpsc` channel) |
| a task per MPD output's stream (daemon only, on the engine runtime) | `gst-snapcast-daemon` `mpd` | the MPD bridge: MPD's `idle`, the stream's commands and listener counts (unbounded channel from the stream's handlers); stopped and awaited before the stream is released |
| one reader per shared stream (snapsink, shared mode) | `gst-snapcast-engine` `shared` | hands the daemon's `Command`s and `Listeners` to the stream's handlers |
| three per session helper (daemon only) | `gst-snapcast-daemon` `sessions` | read the helper's protocol lines and its stderr, and wait for its end (polling `try_wait`, so that a helper with another protocol can be killed) |

### Timing (summary)

- **Sink:** server timestamp = `now_usec() + (base_time + running_time + latency − clock.time())`;
  works with any pipeline clock, falls back to counting samples without one.
- **Source:** play-out = `server_ts − diff_to_server + (buffer − server_latency − client_latency)`;
  PTS = play-out in pipeline time minus the pipeline latency (L13). `snapsrc` provides no
  clock; the audio sink downstream is slaved with `slave-method=resample` (next section).
- Network arrival time is never used.

Details, measurements and the reasoning: the module docs and memory.md ("Timing design").

### Audio sink slaving (`adjust-sink`)

**The problem.** A sound card plays at its own crystal's rate, which is never exactly
48 kHz: a few to a few hundred ppm off. The pipeline, however, runs on the pipeline clock,
and snapsrc's timestamps put each sample on the Snapcast timeline in that clock. So the
card's clock and the pipeline clock drift apart, and the audio sink has to *slave* the
card to the pipeline clock, or the sound slowly leaves the timeline. Every Snapcast client
has this problem; the C++ snapclient solves it by inserting or dropping single samples
itself.

**What GStreamer offers.** Audio sinks (`GstAudioBaseSink`: `alsasink`, `pulsesink`, …)
have the property `slave-method`:

| `slave-method` | Behaviour | Effect on Snapcast sync |
|---|---|---|
| `skew` (default) | The card runs freely; when it is more than `drift-tolerance` (default 40 ms) off, the sink jumps (skips or repeats a chunk) | Sound drifts up to 40 ms off the timeline, then jumps. Measured on a card at −300 ppm: the output followed the card (+300 ppm rate error), not the server (L12). Its start-up calibration also left each run up to ~4 ms off |
| `resample` | Continuously resamples the output to the pipeline clock's rate (inserting/dropping fractions of samples) | Follows the timeline: −17…+4 ppm rate error on the same card, within about 1 ms of the server timeline |
| `none` | No slaving | The card's drift goes straight into the output |

**What snapsrc does.** With `adjust-sink=true` (the default), snapsrc looks for the first
audio sink downstream when it starts, and sets `slave-method=resample` there if the sink
is still at `skew`. It follows pads through bins, so it also finds the sink inside
`autoaudiosink` (or `pipewiresink`/`pulsesink` behind converters and queues; through a
`tee` only the first branch). It logs what it did at INFO in the `snapsrc` category.

**Why snapsrc does it, not the user.** Elements normally don't touch other elements'
properties. But with `autoaudiosink`, the most common sink in examples, the user can't:
it creates its child only at runtime and passes no properties through. Leaving the default
`skew` silently breaks sync by tens of milliseconds, which is the one thing a Snapcast
receiver must not do. So the adjustment is on by default.

**Limits and opt-out:**
- snapsrc can't tell an explicit `slave-method=skew` from the default. If you set `skew`
  on purpose, also set `adjust-sink=false`. Other values (`none`, `resample`, `custom`)
  are left alone.
- **Watching it** (2027-01-01): `resample` plays at the rate of the sink clock's
  calibration (`rate_num/rate_denom`). snapsrc reads it once a second
  (`snapsrc/sinkclock.rs`; DEBUG: "… clock rate +2 ppm") and warns when it is more
  than 0.5 % off, once a minute, the first time also on the bus (`CoreError::Clock`):
  no card drifts that much, so the clock the sink gets is jumpy. Seen on a host whose
  PipeWire graph ran on another card's clock through a combined sink (the pitch sagged
  by up to 6 %, the rooms drifted ±25 ms; `docs/claude/dms-gmrender-relay-bug.md`). On
  the aloop card the rate settles within ±30 ppm.
- **Measured only with `alsasink`:** `pulsesink` on PipeWire gets a position that
  moves in quantum-sized steps, and a quantum change or another driver moves it more.
  How `resample` copes there, and whether a smoothed clock (below) or the sink at
  `none` with snapsrc's aligner correcting would be better, is open.
- `resample` costs a little CPU, and its rate estimate is sometimes restless: single runs
  showed tick-to-tick jitter of ±0.7 ms (memory.md, "Open items"). Smoother slaving via
  the sink clock's `window-size`/`timeout` would be possible, at the cost of slower
  convergence.
- Not chosen: making the card the master clock. An audio sink can provide its clock only
  after caps negotiation, too late for the pipeline's clock selection (PAUSED→PLAYING). So
  snapsrc provides no clock: in a live pipeline that means the system clock
  (`CLOCK_MONOTONIC`, the Snapcast clock domain), or another live element's clock.

snapsrc's own `align.rs` complements this on the timestamp side: it keeps the PTS
contiguous and steers towards the ideal timestamps by inserting/dropping single frames
(absorbs time-sync steps, L5).

### Logging

snapcast-rs and the engine log with [`tracing`](https://docs.rs/tracing); some
dependencies (`mdns-sd`, `symphonia`) with [`log`](https://docs.rs/log). The engine
installs nothing: it only emits. The plugins route all of it into the GStreamer debug
log, so `GST_DEBUG` controls everything (L9, 2026-11-21).

- **The bridge** (`gst-snapcast-common::log`) is a `tracing_subscriber` layer on a bare
  `Registry` (no fmt, no env filter) plus a `log::Log`. Both pick a GStreamer category by
  the crate of the event's target (table in part 2) and map the level.
- **Installation:** each plugin's `plugin_init` calls `gst_snapcast_common::log::init()`.
  It sets a **global** `tracing` subscriber and `log` logger, **only if none is set yet**,
  and leaves an existing one alone (logged at INFO in the `snapcast-engine` category).
  Global, because events come from threads nobody here creates (the encoder threads, the
  mdns-sd daemon, GStreamer's streaming threads). Each plugin `.so` links its own copy of
  `tracing` and `log`, so the two plugins never compete for the slot.
- **Element names:** the engine runs its work in spans with a `log_id` field
  (`gst_snapcast_engine::LOG_ID_FIELD`): the element name for a client (`snapsrc0`) and
  for a stream acquisition, `snapserver:<port>` for a shared server. The bridge logs an
  event with the innermost `log_id` of its span scope (`gst_debug_log_id`, GStreamer ≥ 1.22),
  so lines show `<snapsrc0>`. snapcast-rs's server keeps the caller's span in its own
  tasks and encoder threads (fork commit `fix(server): run spawned tasks and the encoder
  thread in the caller's tracing context`, upstream PR candidate). snapcast-client spawns
  no tasks of its own.
- **Cost:** callsites are registered as "sometimes", so each event costs one category
  threshold check, and `GST_DEBUG` changes at runtime apply.
- **Loops:** a GStreamer log function that turns lines back into `tracing` events or
  `log` records (see `tracing-gstreamer` below) would feed the bridge again. The bridge
  drops what a thread emits while it is already forwarding (`tracing` drops nested events
  by itself; `log` does not).

## Part 2: Interfaces

### Elements

`snapsink` and `snapsrc`, with the properties listed in their crate READMEs ([snapsink](../crates/gst-plugin-snapsink/README.md),
[snapsrc](../crates/gst-plugin-snapsrc/README.md))
(or `gst-inspect-1.0 snapsink`). `snapsink` keeps GstBaseSink's `sync` and `async`;
`async=false` is needed only when the same pipeline also receives from its server
([pipelines.md](pipelines.md#preroll-and-async-false), L14). Control plane (P2): `snapsink` can serve the Snapcast
JSON-RPC control API over TCP (`control-port`) and HTTP/WebSocket (`http-port`), with
Snapweb's files (`snapweb-dir`) as the user interface; no D-Bus. The API comes from the
snapcast-rs crate `snapcast-control` (contract: trait `SnapControl`); the engine owns it
per shared server (feature `control`, `server::ControlOptions`), and its listeners and
the event loop run on the engine runtime and stop with the server. Tags, `controls` and the
playback status become stream properties (`StreamHandle::set_properties`);
`Stream.Control` reaches the element through `StreamHandle::on_command` and becomes the
element message `snapcast-stream-control`; so does `Stream.SetProperty`, as the command
`setProperty` (`StreamCommand::SET_PROPERTY`, 2026-12-15). The stream's listeners (connected clients in a
group that plays it) reach it through `StreamHandle::on_listeners` and become the element
message `snapcast-stream-listeners` (fields `stream`, `listeners`; 2026-12-02). Plan:
[claude/memory-old-2026-11-22.md](claude/memory-old-2026-11-22.md), P2.

### Environment variables

| Variable | Default | Effect |
|---|---|---|
| `GST_DEBUG` | (GStreamer) | Thresholds per category, e.g. `snapsrc:5,snapcast*:4` |
| `GST_SNAPCAST_DAEMON` | `gst-snapcast-daemon` from `PATH` | The daemon binary a `snapsink` (modes `auto`, `shared`) or dms starts when none runs |
| `GST_SNAPCAST_SESSION` | `gst-snapcast-session` next to the daemon's binary, else from `PATH` | The session helper the daemon starts for a media server's `OpenSession` (`docs/session-sender.md`) |
| `GST_SNAPCAST_DAEMON_GRACE_SECS` | `5` | The daemon exits after this long without senders; `none`: never (`--grace-secs` overrides it) |
| `GST_SNAPCAST_DAEMON_STREAM_LINGER_SECS` | `60` | The daemon removes a released stream after this long, unless a sender takes it again; `none`: never (`--stream-linger-secs` overrides it) |
| `GST_SNAPCAST_DAEMON_HTTP_PORT` | `1780` if Snapweb's files are found, else off | Where the daemon serves Snapweb and JSON-RPC over HTTP for servers whose first sender asks for no HTTP port; `none`: off (`--http-port` overrides it; `docs/shared-server.md`) |
| `GST_SNAPCAST_DAEMON_SNAPWEB_DIR` | the first `snapweb/index.html` in `$XDG_DATA_HOME` (`~/.local/share`), then `$XDG_DATA_DIRS` | Snapweb's files for the daemon; `none`: no Snapweb (`--snapweb-dir` overrides it) |
| `GST_SNAPCAST_DAEMON_LOG` | `info` | Log level of `gst-snapcast-daemon` (`error` … `trace`); when autospawned it logs into `$XDG_RUNTIME_DIR/gst-snapcast/daemon.log`, started by hand to stderr |
| `GST_SNAPCAST_TRACING` | on | `0`, `false`, `no` or `off`: don't install the logging bridge (snapcast-rs and engine logs then go to the application's own `tracing` subscriber, or nowhere) |
| `XDG_RUNTIME_DIR` | temp dir | Where snapsrc keeps its instance lock files (`gst-snapcast-engine/instance-<n>.lock`; until 2026-11-21 `snapcast-engine/`) |

The test suites read more (`SNAPCLIENT`, `SNAPSERVER`, `ALOOP_*`); see [testing.md](testing.md).

### Debug categories

| Category | What logs there |
|---|---|
| `snapsink`, `snapsrc` | the elements |
| `snapcast-engine` | the engine glue (crate `gst-snapcast-engine`), and the logging bridge itself |
| `snapcast-server` | snapcast-rs server library (sessions, encoders, state) |
| `snapcast-client` | snapcast-rs client library (connection, time sync, decoder) |
| `snapcast-mdns` | mdns-sd (via `log`) |
| `snapcast-deps` | everything else, e.g. snapcast-proto, symphonia |

Levels: ERROR → ERROR, WARN → WARNING, INFO → INFO, DEBUG → DEBUG, TRACE → LOG.
Fields of an event follow its message as `name=value`:

```text
$ GST_DEBUG=snapsrc:4,snapcast*:5 gst-launch-1.0 snapsrc uri=snapcast-tcp://127.0.0.1:1704/ ! autoaudiosink
INFO  snapcast-client …/controller.rs:107:snapcast_client::controller:<snapsrc0> Connected scheme=tcp host=127.0.0.1 port=1704
DEBUG snapcast-client …/controller.rs:314:snapcast_client::controller:<snapsrc0> Time sync usable diff_ms=0.036

$ GST_DEBUG=snapcast-server:5 gst-launch-1.0 audiotestsrc is-live=true ! snapsink
DEBUG snapcast-server …/lib.rs:549:snapcast_server:<snapserver:1704> Stream encoder started stream=default codec=pcm
INFO  snapcast-server …/session.rs:308:snapcast_server::session:<snapserver:1704> Client hello id=… name=…
```

`gst-launch-1.0 --gst-debug-help | grep snapcast` lists the categories.

### Static linking (Rust applications)

When an application links the plugins statically (`plugin_register_static()`, also the
usual way on Android) it shares one copy of `tracing` and `log` with them:

- If the application installs its own subscriber or logger **before** registering the
  plugins, the bridge leaves it alone; snapcast-rs events go there.
- If it installs one **after** registering, its `init()` fails (`tracing_subscriber`'s
  `.init()` panics) because the bridge took the slot. Install first, or set
  `GST_SNAPCAST_TRACING=0`.
- An Android app in Kotlin/Java installs no Rust subscriber; nothing to do.

### Related: `tracing-gstreamer` (not used)

[`tracing-gstreamer`](https://github.com/standard-ai/tracing-gstreamer) bridges the other
way: GStreamer log → `tracing`, plus GStreamer tracer hooks (pad pushes, state changes)
as spans for profilers such as Tracy or Chrome tracing. It does not replace this bridge.
Version 0.9.0 (2025-07) depends on gstreamer-rs 0.24, we use 0.25, so it can't be used as
is. Possible later use: profiling the pipelines during the endurance run (F3), once it
supports 0.25. The two don't feed each other in the usual setups: with `.so` plugins they
use different copies of `tracing`, and a statically linking application that installs
`tracing-gstreamer` has its own subscriber, so the bridge is not installed. Should they
ever share one subscriber, the loop guards (above) stop the cycle.

## Part 3: Licence and publishing

### Licence

*Not legal advice; a summary of the reasoning (2026-11-21).*

**Current:** all crates are `GPL-3.0-only`, like snapcast-rs. `plugin_define!` says
`"GPL"`, because GStreamer only accepts fixed licence names.

**What is fixed:**
- snapcast-rs is `GPL-3.0-only` and "a Rust reimplementation of Snapcast" (C++ Snapcast:
  GPL-3.0, Johannes Pohl). Relicensing it would need all its authors, and as a
  reimplementation probably the C++ authors too. Practically impossible.
- Rust links crates statically. Every `.so` we build contains snapcast-rs, so **the
  binary is GPL-3.0 as a whole**, whatever licence our own source carries.
- GStreamer loads a plugin into the application's process and exchanges data with it in
  memory; that is generally treated as one combined work, not two programs talking.

**Who GPL-3.0 restricts.** The GPL governs *distribution*, not use:

| Case | GPL-3.0 plugin |
|---|---|
| A user installs it (e.g. a distro package) and uses it with any application | allowed |
| Distributed together with Apache-2.0 (Mopidy), MIT, MPL-2.0, LGPL or GPL-2.0-or-later software | allowed (the combination falls under GPL-3.0) |
| Distributed together with GPL-2.0-only software | incompatible |
| Distributed together with proprietary software | not allowed |
| Android app that bundles it | the app under a GPL-3.0-compatible licence, with source |
| Inclusion in gst-plugins-rs | excluded: it accepts only MPL-2.0, Apache-2.0 or MIT |

**Options considered:**

| Option | Effect on the binary | Assessment |
|---|---|---|
| Stay `GPL-3.0-only` | GPL-3.0 | Consistent with snapcast-rs; the integrations from part 0 (Mopidy etc.) are fine |
| Our source under LGPL-2.1/3.0-or-later | still GPL-3.0 (snapcast-rs inside) | No gain today. LGPL's "user can relink" model also fits Rust's static linking badly, and it would not get us into gst-plugins-rs either |
| Our source under MPL-2.0 (or MIT/Apache-2.0) | still GPL-3.0 | Only gain: our glue and timing code becomes reusable in non-GPL projects, and the plugins could follow if a non-GPL Snapcast implementation ever appears. MPL-2.0 is GPL-compatible and gst-plugins-rs's main licence. Costs: a mixed-licence explanation |
| Own Snapcast protocol implementation under a permissive licence | could be non-GPL | Contradicts the project's premise (no own wire protocol); snapcast-rs's libraries are ~11,000 lines |

**Decision (2026-11-21, user): GPL-3.0-only**, also for our own source. MPL-2.0 for our
code was considered and rejected: it would gain nothing while snapcast-rs is linked in.

### Publishing (crates.io and packages)

Not planned now; this records what it would take. **Not ready**, in order of weight:

1. **snapcast-rs releases (hard blocker).** Published crates may only depend on
   crates.io crates. crates.io has `snapcast-server`/`-client`/`-proto` 0.18.0, without
   our fork commits. The upstream PRs have to be merged and released first.
2. **All crates in the chain:** `gst-snapcast-engine` and `gst-snapcast-common` too, not
   only the two plugins. All names are free on crates.io (checked 2026-11-21).
3. **Maturity and semver:** a feasibility prototype; P2 and P4 are open. Publishing means
   committing to an API (the engine's is internal so far) and to maintenance.
4. **Housekeeping:** remove `publish = false`; keywords, categories (a README per crate exists since 2026-12-12);
   check that docs.rs can build against GStreamer. `gst-plugin-version-helper` handles
   builds from a crates.io tarball; path dev-dependencies are dropped on publish.
5. **Distribution is mostly elsewhere.** crates.io serves Rust applications that link
   statically. End users need a `.so`: `cargo cinstall` (cargo-c, as gst-plugins-rs does,
   with pkg-config files), a distribution package (e.g. a Fedora COPR) or a Flatpak
   extension. "Publishable" should include "packageable".
