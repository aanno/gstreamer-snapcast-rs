# PipeWire: what the desktop shows, `pipewiresink`, a sink node per stream

Status: **ideas and tests** (2026-11-28); section 1 has decisions (2026-11-29),
section 2 a recommendation. Three topics the user
raised during the DLNA tests. On the user's Fedora host, PipeWire is the sound
server; PulseAudio clients (`pulsesink`, `pactl`) reach it through pipewire-pulse.

## 1. What PipeWire shows of `snapsrc`'s playback

Status (2026-11-29): rewritten after DLNA test 13. **Decided:** tags from `snapsrc`
for sessions first, and no tag without metadata (way a below). Ways d and c come
later; the user leans towards building both, to be decided after a.

### Who makes the playback item

pavucontrol (or pwvucontrol) lists a playback item for every pipeline that plays a
`snapsrc` stream. That item isn't `snapsrc`'s: the **audio sink** downstream creates
it (`pulsesink`, `pipewiresink`, `autoaudiosink`), and the sink names it. Without
settings, the application is the process (`gmediarender`, `gst-launch-1.0`), and
the stream has a generic name. So two rooms in one gmrender each, or two listening
tests, look the same.

### What the two sinks show, and how to set it

On a PipeWire desktop, `pipewiresink` is the recommended sink (section 2); `pulsesink`
reaches PipeWire through pipewire-pulse. Seen on the host with PipeWire 1.6.12 and
WirePlumber 0.5.19 (DLNA test 13, host test 14), unless marked "to confirm":

| What | `pulsesink` | `pipewiresink` |
|---|---|---|
| A name per room | `client-name="room 1"`: the application's name (`application.name`) | `client-name="room 1"`: the stream's name (`media.name`); the stream has no `application.name`. pavucontrol shows "gmediarender: room 1" |
| The output | `device=<sink name>` | `target-object=<sink name>` |
| The role (`media.role=Music`), for the session manager's role rules | `stream-properties="props,media.role=Music"` | the same |
| WirePlumber saves volume (and output) under | `application.name:room 1` | `media.name:room 1` |
| The title and artist from tag events | used: `media.title`, `media.artist`, and `media.name` becomes "»title« by »artist«" (localized) | **ignored** (host test 14) |
| The volume of a stream whose name WirePlumber hasn't seen | the usual default | seen at 0 (host test 11; to confirm) |

The sink names are the same in `pactl`, `wpctl status -n` and the sinks'
properties. In gmrender, the sink and its properties go into `--gstout-audiopipe`
(DLNA test 13).

### Reading what really happens

- **Saved outputs win over the requested one.** With WirePlumber's default
  `node.stream.restore-target true`, an output once picked by hand is saved per
  stream name, and from then on it beats the sink's `device`/`target-object`
  (in gmrender: on every track). `wpctl settings --save node.stream.restore-target
  false` turns this off; volumes are still restored. Explained in README.md,
  "Several receivers on one machine, each on its own output (PipeWire)".
- **pwvucontrol shows the wrong output:** "Default (…)" for a stream that asked
  for another sink and plays there. pavucontrol, `pactl list short sink-inputs`
  (second column) and `pw-link -l` show the truth. A bug report is drafted in
  `docs/dlna-tests.md`, test 13.
- **All properties of a stream** (`application.name`, `media.name`,
  `media.title`, `target.object`, …): `wpctl inspect <id>`, `pw-cli info <id>` or
  `pw-dump`, with the id from `wpctl status`. The ids change with every new
  stream (every track in gmrender).

### What can be better, and where

| What | Who | How |
|---|---|---|
| A name, the output and the role per room | the application, **today** | The sink's properties above. No code |
| The room's name without extra settings | **gmrender** (fork, small) | If the sink has a `client-name` property and the pipeline doesn't set it, gmrender sets it to its friendly name (`-f`). Planned |
| A title, set by the application | the application, **today** | `taginject tags="title=…"` before the sink. No code |
| **The title and artist of what plays** | **`snapsrc`** | Tags, next part. Decided for sessions (way a) |

`snapsrc` can't set the sink's properties, and shouldn't: the sink belongs to the
application. Tags are the GStreamer way for a source to describe its content.
(`adjust-sink` does change the sink, but only for timing: without it, the sink
drifts. A name isn't worth that intrusion.)

### Tags from `snapsrc`

**What:** `snapsrc` sends a tag event (title, artist, album) when the metadata
changes. `create()` pushes it before the next buffer, on the streaming thread. It
doesn't touch the timing. One tag path, fed by whichever source of metadata there
is (below), so nothing is built twice.

**Checked (host test 14, 2026-11-29):** WirePlumber's key doesn't follow the
title. With `pulsesink` it stays `application.name:room 1`, with `pipewiresink`
`media.name:room 1` (it ignores the tags). So saved volumes and outputs stay found.

**But `pipewiresink` ignores tags** (PipeWire 1.6.12), and it's the sink we
recommend. So with it, tags from `snapsrc` show nothing in pavucontrol. They are
still worth it:
- `pulsesink` shows them (the title becomes the stream's name);
- they reach the application as tag messages on the bus, like any player's
  tags, without our element message;
- `pipewiresink` could learn them: on a tag event, update the stream's
  properties (`media.title`, `media.artist`, with `pw_stream_update_properties`).
  A small patch for PipeWire's GStreamer plugin; an upstream candidate, outside
  this repo. Not checked yet: whether a newer PipeWire already does it.

Not checked either: tags that arrive mid-stream (`snapsrc` sends them on each
change). To check with `snapsrc` itself, once it sends them.

**Where the metadata comes from:**

- **In a session** (`stream` set, e.g. DLNA): the control connection already
  follows the stream's properties. The engine (`client::session`,
  `SessionProperties`) reads `title` and `duration` today. To add: `artist` and
  `album`, also in the `snapcast-session` message. The sender has them: `snapsink`
  turns its tags into the stream's metadata.
- **Without a session**, `snapsrc` doesn't know which stream it plays. The
  Snapcast audio protocol tells the client only buffer, latency, volume and codec,
  no stream name. The ways:

| Way | What | Covers | Work | Catch |
|---|---|---|---|---|
| **a. No tag** (decided, first) | Without metadata, `snapsrc` sends no tag. The application can set one (`taginject`) | — | none | The item shows only what the application names |
| b. A fixed title | E.g. "Snapcast (host)" at start | — | small | Says no more than `client-name`. **Rejected** |
| **c. A watch-only control connection** | Without `stream`, `snapsrc` still connects to the control port, finds its own client in `Server.GetStatus` (by host id, as a session does), and follows its group's stream: metadata, and moves made by a controller | Any server with JSON-RPC, **including the C++ snapserver** (its librespot, MPD and AirPlay sources carry metadata) | medium: the session code already connects, finds the client and follows notifications. New: follow instead of join (no `Group.SetStream`), and group/stream change notifications | Needs the control port: none on our lean daemon build, none through a firewall that only opens the audio port. Must fail quietly and fall back to a. Perhaps a property to turn it off |
| **d. A custom message on the audio connection** (preferred next) | Our server sends each client its stream's metadata on the audio connection: when it connects, when its group changes stream, when the metadata changes. snapcast-rs has the mechanism (`custom-protocol` feature: `ServerCommand::SendToClient`, `ClientEvent::CustomMessage`; the server's events `ClientConnected`, `GroupStreamChanged`, `StreamMetaChanged`). The payload: the same JSON as `properties` in JSON-RPC, plus the stream's name | **Our servers**: embedded `snapsink`, the daemon, session-sender (all DLNA and listening cases) | small to medium, in `gst-snapcast-engine` (server and client side) and `snapsrc`; probably no snapcast-rs change | Only snapcast-rs servers send it. See the rules below |

**Why d is preferred:**
- It needs no control port, so it also works with the lean daemon.
- It comes on the connection that carries the audio, so it's always about the
  stream the client actually plays, wherever a controller moved it. With the
  stream's name in it, the client also knows which stream that is. The design for
  following a room (`docs/dlna.md`) needs exactly that.
- It can carry the server time from which it applies. `snapsrc` then sends the tag
  with the first buffer of the new track, not about a buffer early as with
  JSON-RPC.

**Rules for d** (to go into `docs/architecture.md` once it's built; like `f32lz4`,
it's an extension only snapcast-rs speaks):
- It's optional; nothing may depend on it. Sessions keep JSON-RPC for joining and
  commands.
- C++ clients keep working. They ignore unknown message types, but log `WARNING …
  Failed to deserialize message of type: N` for each one
  (`reference/snapcast/client/client_connection.cpp`). So it's sent only on
  change.
- snapcast-rs has no registry for the type ids (9 and up; SnapDog uses 9 for an
  EQ). We pick one, document it, and put a format version in the payload.
- The `custom-protocol` feature must be on in the workspace's snapcast-rs deps
  (server and client). It's plain Rust, so the Android sender isn't affected.
- The format is ours, so it lives in `gst-snapcast-engine`, not in snapcast-rs. A
  standard "stream metadata to clients" in snapcast-rs could be an upstream
  candidate later.
- It is server to player, the direction the binary protocol is meant for. The
  daemon's IPC rejected `custom-protocol` for the other direction, sender to
  server (`docs/shared-server.md`); that still holds.

**Order:** host test 14 (done, 2026-11-29). Then the session tags with way a. Then
decide on d and c. The gmrender `client-name` default and a `pipewiresink` patch
for tags are independent.

## 2. `pipewiresink`: what we know, and tests

**What's recorded:**
- **A hang on stop:** `pipewiresink` deadlocked when the pipeline went to NULL,
  also with `audiotestsrc`. Seen **only in the devcontainer**, with PipeWire 1.4.2
  started by hand there (no session manager setup like a desktop's;
  `docs/testing-devcontainer.md`), and a gotcha row in `docs/testing-host.md`.
  **Not tested on the host** (Fedora 45, a newer PipeWire). So it may be the
  container's setup, or an old bug.
- **The rate matching:** `pipewiresink` has `slave-method` with `none` (default) and
  `resample`. `alsasink` and `pulsesink` have `skew` (default), `resample` and
  `none`, plus `drift-tolerance`, `buffer-time` and `latency-time`
  (`docs/testing-host.md`, "alsasink examples"). `snapsrc`'s `adjust-sink` only
  changes `skew` to `resample`, so it leaves `pipewiresink` at `none`. That means no
  matching between PipeWire's graph clock and the pipeline's clock. Expected: a
  slowly growing offset, or a correction now and then. **Never measured.**

So the old advice "use `pulsesink`, not `pipewiresink`" was based on one container
observation and on the properties.

**On the host, 2026-11-28: `pipewiresink` works, and is now the recommendation on
PipeWire desktops.** DLNA test 13 with `pipewiresink` in both gmrender rooms
(PipeWire 1.6.12, WirePlumber 0.5.19): clean stops at every track change (10
tracks), each room on its own output (`target-object`), and no audible shift between
the two rooms on different hardware (USB and HDMI, each with its own clock). Open:
measured timing (test 3 below), and whether `slave-method=resample` is better.
Names: with `client-name="room 1"`, pavucontrol shows "gmediarender: room 1" (the
room is the stream's name), and WirePlumber saves it under `media.name:room 1`.

**Tests (host):** recorded as host tests 11–13 in `docs/testing-host.md`, "Host test
plan".
1. **Stop:** does `pipewiresink` stop cleanly? A loop of short pipelines, each with a
   timeout, so that a hang shows as exit 124. Then gmrender with
   `--gstout-audiosink pipewiresink` over several tracks (a state change per
   track).
2. **Listening:** `snapsrc` into `pipewiresink`, with `slave-method=none` and
   `=resample`, half an hour each, next to a `pulsesink` room. Listen for
   drift (an echo growing between the rooms), clicks and dropouts.
3. **Measured:** the aloop timing tests through PipeWire. PipeWire plays to the
   loopback card, and the other end is measured as today. This needs the aloop
   tests to take a sink (`pulsesink`/`pipewiresink` with the loopback card as the
   target) instead of `alsasink`. Only if tests 1 and 2 make `pipewiresink` worth
   it.

**Seen 2026-11-28:** a mid-track `pipewiresink0: all buffers have been removed (PipeWire
link to remote node was destroyed)`. The journal had `port_set_param(Format) failed:
Invalid argument` in the same second: a format renegotiation the stream refused. The
same journal error came during `pulsesink` runs too, where pipewire-pulse absorbs it.
With `pipewiresink` the application gets the error and must restart the pipeline
(gmrender doesn't yet). Details: `docs/dlna-tests.md`, test 13.

**Next:** measure it (test 3). If `resample` turns out better, `snapsrc`'s
`adjust-sink` could set it on `pipewiresink` too.

## 3. A PipeWire node per `snapsink` stream

**The question:** pwvucontrol shows `snapsrc`'s playback, but nothing for
`snapsink`. A user would expect each Snapcast stream to appear as a device. More
precisely, as an **output device** that applications can play into: "Snapcast:
kitchen" in the list of outputs. The user first thought of "input devices", but an
application plays *into* a sink.

**Why there's nothing today:** `snapsink` is the end of a GStreamer pipeline. Its
audio comes from upstream elements in the same process, not from PipeWire, and goes
to the network. PipeWire never sees it. Making `snapsink` itself appear in PipeWire
would be cosmetic: nobody could play into it.

**What would be useful:** a PipeWire sink node per Snapcast stream. Any application
(a browser, a music player, the whole desktop) plays into it, and its audio goes to
that Snapcast stream. That's what the C++ snapserver does with its `pipe` and
`pipewire` sources, the other way round.

**Options:**

| Option | How | Pros | Cons |
|---|---|---|---|
| **a. A virtual sink plus a capture pipeline** | Per stream: a null sink (`pactl load-module module-null-sink sink_name=snapcast-kitchen`, or a `pw-loopback`), and `pipewiresrc target-object=snapcast-kitchen ! … ! snapsink stream=kitchen`. Like `SRC=desktop` today (`docs/pipelines.md` 4.2), but for one sink | No new code in the plugins; a script or make target. Works today | A pipeline per stream, kept running. The null sink and the pipeline live separately (one can stay when the other is gone). The latency of the monitor path. Also depends on `pipewiresrc`, which is untested like `pipewiresink` |
| **b. `snapsink` shows itself in PipeWire** | Register a node for each `snapsink` | — | Cosmetic and misleading: nothing can be routed into it. Rejected |
| **c. A native sink node in the daemon** | The daemon (`gst-snapcast-daemon`) creates a PipeWire stream (`Audio/Sink`) per Snapcast stream it is asked for, with `pipewire-rs`, and feeds the engine directly | The most natural for users: "Snapcast: kitchen" is an output like any other, with no GStreamer pipeline at all. One process for all streams. The node appears and goes with the stream | A C library dependency (libpipewire) in the daemon, behind a feature. The engine stays free of it, and Android isn't affected (no daemon there). **The timing has to be done again:** PipeWire's graph clock and its latency reports must map onto `CLOCK_MONOTONIC`, the hard part this project solved for GStreamer. `pipewire-rs` churn. Who creates the node (a config file, a command, Snapweb)? |

**Difficulty:**
- **a** is an afternoon (a script and a make target, plus testing).
- **c** is days. Most of it is the timing: measuring it on the aloop card through
  PipeWire, as for `snapsink`. The rest is node lifecycle and configuration.

**Suggestion:** start with **a** as `make listen-send SRC=sink:<name>` (or a small
script). It shows whether people use it and what the latency is. Do **c** only if
**a** proves the use and its limits matter. Settle section 2 first: both depend on
how GStreamer's PipeWire elements behave on the host.
