# PipeWire: what the desktop shows, `pipewiresink`, a sink node per stream

Status: **ideas and tests, nothing decided** (2026-11-28). Three topics the user
raised during the DLNA tests. On the user's Fedora host, PipeWire is the sound
server; PulseAudio clients (`pulsesink`, `pactl`) reach it through pipewire-pulse.

## 1. What PipeWire shows of `snapsrc`'s playback

**Today:** pwvucontrol (or pavucontrol) lists a playback item for every pipeline that
plays a `snapsrc` stream. That item isn't `snapsrc`'s: the **audio sink** downstream
creates it (`pulsesink`, `pipewiresink`, `autoaudiosink`), and the sink names it:
- the application is the process (e.g. `gmediarender`, `gst-launch-1.0`);
- the media name is a generic "Playback Stream", or the title from stream tags if
  the sink gets any.

So two rooms in one gmrender each, or two listening tests, look the same. The
output picked in pwvucontrol doesn't stick when the sink's stream is recreated (each
track in gmrender, DLNA test 13).

**What can be better, and where:**

| What | Where | How |
|---|---|---|
| The application's name (e.g. "room 1") | the sink | `pulsesink client-name=…`, `pipewiresink client-name=…`. gmrender: `--gstout-audiopipe` (DLNA test 13). Could be the default from gmrender's `-f` |
| The role (`media.role=Music`), so that the session manager can apply role rules | the sink | `stream-properties="props,media.role=Music"` (both sinks) |
| The output, so that it sticks | the sink | `pulsesink device=…`, `pipewiresink target-object=…` |
| **The title and artist of what plays** | **`snapsrc`** | `snapsrc` knows the session's metadata (title, artist; `snapcast-session` message). It could push it downstream as a **tag event**, and sinks put tags into their stream's properties (`media.title`, `media.artist`). Then pwvucontrol shows the track, like any player. To check: which sinks use the tags (`pulsesink` does, as far as known; `pipewiresink`: test) |
| A name for a plain `snapsrc` without sessions | **`snapsrc`** | A tag with the Snapcast stream's name (e.g. "Snapcast: default") when there is no title |

`snapsrc` can't set the sink's properties itself, and shouldn't: the sink belongs
to the application. Tags are the GStreamer way for a source to describe its
content. It is small: a tag event when the metadata changes. It doesn't touch the
timing.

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
