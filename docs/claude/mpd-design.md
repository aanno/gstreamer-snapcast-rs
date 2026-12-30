# MPD and Snapcast: design (draft)

Status 2026-12-15: **phases 1–5 built**: the IPC changes and `snapsrc`'s `uri`;
Spec A in the MPD fork (the RFC `docs/upstream/mpd-stream.md`); `mpd-stream-player` and
`mpd-follower` (the client side, below); MPD's `snapcast_daemon` output and Spec B by
the daemon ("Spec B with classic MPD: built", below).
This is a condensed version of the design conversation in
`docs/gstreamer-plugins/mpd-snapcast.md` (the user's raw notes, with decisions revised
along the way; its sections "Review 2026-12-15" and "Round 3" hold the findings, the
verdict and the phased plan). Where the two
disagree, this file wins. It records the decisions and the open points.
The submodules: `mpd/MPD` (classic MPD), `mpd/rmpd` (fork `aanno/rmpd` of
M0Rf30/rmpd, branch `main`), `mpd/rmpc` (fork `aanno/rmpc` of mierak/rmpc, branch
`master`), `mpd/mpd_client` (reference).

## Goal

An MPD server publishes the streams its outputs make, and MPD clients find them. A
client can then play the partition's audio itself, with Snapcast in sync with every
other room, or over HTTP without sync. Rooms and groups stay outside MPD (Snapcast
and Snapweb manage them), just as they stay outside DLNA.

## What exists today, and what is new

- **Today, without us:** MPD's `fifo` output feeds a `pipe://` stream in the C++
  snapserver, one stream per partition if you like. Snapcast ships the control script
  `meta_mpd.py` (`reference/snapcast/server/etc/plug-ins/`, enabled with
  `controlscript=` on the stream). It maps Snapweb's `Stream.Control` to MPD
  commands, MPD's state to the stream's properties, and the stream's `volume` to
  MPD's `setvol`. snapcast-rs has no control scripts.
- **What this design adds:**
  1. **Discovery:** a client learns which stream belongs to its partition (`stream_*`
     attributes, the `streams` command). Today that is configuration in the user's head.
  2. **Local playback in the client:** rmpc presses play and hears it on the same
     machine, in sync if the stream is Snapcast.
  3. **A follower:** a room that plays whenever the partition plays, without a UI,
     with Snapcast or with MPD's httpd output.
  4. **Control from Snapweb without a script:** the output itself (rmpd) answers
     `Stream.Control`.

  An RFC to MPD must open with this list.

## Decisions

| # | Decision | Date, by | Why |
|---|---|---|---|
| 1 | **Classic MPD is the server for now** (replaces "rmpd and rmpc for the PoC"); rmpc stays the client. If we touch rmpd at all, real partitions come first and go upstream, and our parts build on them | 2026-12-15, the user | MPD has real partitions and is the upstream target of Spec A anyway |
| 2 | **Discovery through output attributes, not new player semantics.** Reserved, read-only `stream_*` attributes in `outputs` (MPD 0.21's attribute map), plus a read-only `streams` command across partitions | 2026-12-15, the user (more configuration is fine) | The smallest upstream change; existing clients ignore unknown attributes |
| 3 | **No claim command** (`streamclaim` dropped) | 2026-12-15, agreed | Presence: the daemon counts listeners. Existence: the stream is acquired before its URI is published. Playing to nobody: unheard detection pauses the partition. Followers follow the partition's state |
| 4 | **The player joins the stream itself** (`snapsrc` calls `Group.SetStream`); MPD never touches room state | given | Built (the stream in `snapsrc`'s URI, convention 1) |
| 5 | **URI and MIME as for DLNA:** `snapcast-tcp://host:1704/<stream>?control=1705`, `audio/x-snapcast-tcp` | given | `docs/dlna/dlna-snapcast-protocol.md` |
| 6 | **Stream name `mpd-{partition}`**, fixed for the PoC | 2026-12-15, the user | Avoids a clash with `default` (the session helper's default stream, which would get `StreamTaken`) |
| 7 | **httpd is the vehicle upstream: MPD's httpd output publishes `stream_uri`/`stream_mime` too.** Important, don't forget it | 2026-12-15, the user | Discovery helps every MPD user, with or without Snapcast. The Snapcast output itself never goes upstream to MPD |
| 8 | **The follower comes**, as a small standalone program that follows the partition's state (whoever pressed play). It works without Snapcast (httpd) | 2026-12-15, the user | With httpd a follower is the only way to get "this room plays when MPD plays" without a UI. Following the state needs no claim |
| 9 | **No linking of our GPL code into rmpd or rmpc.** rmpd's Snapcast output speaks the daemon's IPC in its own code; the clients use gstreamer-rs and load `snapsrc` as an installed plugin. Contributions follow each upstream's licence | 2026-12-15, the user | Everything can go upstream; the daemon is a separate program |
| 10 | **The daemon's IPC is the command channel for every sender** (GStreamer apps, rmpd if it comes; for MPD's output see 14): `Acquire`, `Pcm`, `Properties`, `Command`, `Listeners`. The sender part is declared stable on its first outside use (the MPD output) | 2026-12-15, the user | One Spec B for all senders; outside senders need a contract |
| 11 | **Volume is mapped:** rmpd's software mixer is the stream's volume (a master volume for all rooms on it); reported as the `volume`/`mute` properties, set through `Stream.SetProperty` once snapcast-rs passes that on | 2026-12-15, agreed | Snapcast's stream API has it, `meta_mpd.py` does it; room volumes stay with Snapcast |
| 12 | **`snapsrc` gets a `uri` property** (a setter for its URI handler); `host`, `port`, `stream`, `control-port` deprecated. Built 2026-12-15 | 2026-12-15, the user | `gst-launch` lines and generic code; `playbin` already works through the URI handler |
| 14 | **Spec B with MPD: our daemon is the MPD client** (b2, `meta_mpd.py`'s place): the output's `Acquire` names MPD's address and partition, the daemon turns `Stream.Control`/`SetProperty` into MPD commands and MPD's `idle` into properties. The output in MPD sends only audio and attributes | 2026-12-15, the user | The least C++ in a fork; the MPD side shared with the follower |
| 15 | **The follower uses `mpd_client`**, not the `mpd` crate | 2026-12-15, the user | `raw_command` (`partition`, `streams`, attributes); the `mpd` crate's `Output` has no attributes |
| 16 | **DASH (dash-mpd-rs) is a misfit for now**, kept as a later example for Spec A | 2026-12-15, the user | No packager, no server, no live playback in that library |
| 13 | **`mpd-stream-player` (our library: the play rule, the pipelines) is MIT OR Apache-2.0** and depends only on gstreamer-rs | 2026-12-15, agreed | rmpc and the follower can link it under their licences. A new licence in this repository; all other crates stay GPL-3.0-only |

## Spec A: the protocol extension (for upstream)

**Attributes.** Reserved, read-only, set only by the output. They show in `outputs` as
`attribute: <name>=<value>`. MPD allows only alphanumerics and `_` in attribute names
(rmpd copies `IsValidAttributeName`: `rmpd-protocol/src/commands/outputs.rs`), so no
dots.

| Name | Value | Required |
|---|---|---|
| `stream_uri` | The URI a client plays; opaque apart from its scheme | yes |
| `stream_mime` | The transport's MIME type (`audio/x-snapcast-tcp`, `audio/mpeg`, …) | yes |
| `stream_id` | A stable name on the distribution side; compare streams by this, not by URI | no |
| `stream_listeners` | The number of consumers, if the output can observe them | no |

- An output without an endpoint (not acquired yet, a local socket) leaves out
  `stream_uri`. In the upstream branch (2026-12-15) the attributes stay published
  while the output is disabled: they describe the configuration, and clients check
  `outputenabled` (simpler, no thread-safety question in the plugins).
- `outputset` on a `stream_*` name answers `ACK [2@0] {outputset} Read-only attribute`.
- Any change to a reserved attribute, including one the plugin makes itself, emits
  `changed: output`. Plugins need a path for "my attributes changed".
- Values must not contain newlines. That would break the line protocol.

**`streams`** (`read` permission; doesn't change the connection's partition): one
entry per output with a `stream_uri`.

```text
streams
outputid: 3
outputname: Snapcast
partition: kitchen
outputenabled: 1
stream_uri: snapcast-tcp://<MPD>:1704/mpd-kitchen?control=1705
stream_mime: audio/x-snapcast-tcp
stream_id: mpd-kitchen
stream_listeners: 2
OK
```

`streams` also prints `outputenabled` (2026-12-15, the upstream branch).
`stream_id` and `stream_listeners` are not in the upstream branch; the RFC asks about
them (`docs/upstream/mpd-stream.md`, question 5).

**The host in `stream_uri`: a placeholder (decided 2026-12-15, the user; first an
empty host).** Without a configured address, the host is the literal `<MPD>`
(`http://<MPD>:8000/`); the client replaces it with the host it used to reach MPD.
`<MPD>` is no valid host, so an unreplaced URI fails at once, and it reads better
than `http://:8000/`. The server
stays stateless and the attributes stay plain stored values. An optional configured
`advertise_host` publishes a complete URI (NAT, proxies). The client must resolve the
URI before passing it on (with the empty host, an unresolved URI would have meant
mDNS to `snapsrc`; `<MPD>` removes that trap). Unix-socket clients resolve against `localhost`. Filling in the
host per connection (dms's way) stays possible later as an addition.

## Spec B: control flowing back

Commands arrive as the daemon's IPC `Command` frames (decision 10). The sender reads
them on its own thread and calls rmpd's `PlayerHandle`
(`rmpd-protocol/src/player_handle.rs`: the same command handlers MPD clients reach;
the MPRIS integration uses it). The same mapping holds for any later sender.

| From Snapcast | rmpd |
|---|---|
| `Stream.Control play` | `play` if stopped, else `pause 0` |
| `pause` / `playPause` / `stop` | `pause 1` / `pause` / `stop` |
| `setPosition {position}` | `seekcur <position>` |
| `seek {offset}` | `seekcur` to elapsed + offset |
| `next` / `previous` | `next` / `previous` |
| `Stream.SetProperty volume` / `mute` | `setvol` (software mixer) / ignored: MPD has no mute (as `meta_mpd.py`; built 2026-12-15) |
| `Stream.SetProperty loopStatus` / `shuffle` | `repeat`/`single` / `random` |
| anything else | ignored, logged |

Properties go out on rmpd's events (player, options, playlist, mixer):
`playbackStatus`, `position` (on a state change or seek only, since clients
extrapolate), `loopStatus`, `shuffle`, `volume`, `mute`, `metadata` (from
`currentsong`), `canGoNext`/`canGoPrevious` from the queue. The MPRIS integration
already maps these (copy it).

- **No echo loop:** commands change the state, and properties only report it.
- **Latency:** a pause or a seek is heard only after the audio already sent, up to
  about one Snapcast buffer (`buffer_ms`). Host test 31 run 5 showed the same thing
  for DLNA rooms: the old position for up to about a second. So send `position`
  after a seek as the target, and don't let a poll in between pull it back.
- **Volume** (decision 11): rmpd's `mixer_type = software` scales the PCM before it
  is sent, so it changes every room on the stream at once. Each room's own volume
  stays a Snapcast client volume. snapcast-rs treated `Stream.SetProperty` as
  "overwrite the metadata"; the fork passes it to the stream's owner now (`c08cfdb`,
  an upstream candidate), and the daemon on to MPD. Still: Snapweb neither sets nor shows a stream's
  volume, repeat or shuffle: the daemon's README, "Volume: two kinds, and Snapweb has
  only one".
- **Unheard detection:** `unheard_pause = 5`. After that many seconds with no
  listeners while playing, the partition is paused. It never resumes by itself (the
  session helper's rule).

## The IPC: the changes before it was declared stable (built 2026-12-15)

The sender part of the daemon's IPC is a contract in `docs/shared-server.md` ("The
sender's part"), **stable since 2026-12-15**: its first outside use is MPD's
`snapcast_daemon` output (phase 5). Built (version stays 2):

1. **`Command.params`** as a JSON value; `params_json` (JSON text) is deprecated but
   still sent for older sinks, so dms and old installs aren't affected.
2. **`Properties`** gained `loop_status`, `shuffle`, `volume`, `mute`, `art_url`,
   `album_artist`, `track_number` (optional), carried into the stream's Snapcast
   properties; `snapsink` fills album artist and track number from tags.
3. **The rules an outside sender can't guess** (clock, PCM layout, pacing,
   `Listeners`) and **who starts the daemon** are written down.

With decision 14, the MPD output needs only `Hello`, `Acquire`, `Pcm`, plus the
optional `Acquire.mpd` (built in phase 5: `address`, `password`, `output`,
`partition`, `unheard_pause_secs`).

`Stream.SetProperty` (Spec B, volume) reaches MPD through the daemon's bridge, or a
sender as the `Command` `setProperty` (2026-12-15).

## Spec B with classic MPD: built (2026-12-15)

The table in "Spec B" was written for rmpd; with classic MPD and decision 14 the same
mapping lives in the daemon. Built:

- **MPD's output `snapcast_daemon`** (fork branch `aanno/snapcast-daemon`, on top of
  `aanno/stream-attributes`; one commit; settings in the fork's `doc/plugins.rst`). An
  IPC audio sender in C++: `Hello`, `Acquire` (with `mpd`), `Pcm` with
  `CLOCK_MONOTONIC` timestamps, at most 200 ms ahead (`Delay()` paces `Play()`), the
  first frame after a start, pause, seek or underrun 50 ms ahead; `Pause()` sends
  nothing. It starts the daemon if nobody answers (a double fork, so MPD never reaps
  it) and replaces a broken connection once while playing. It publishes `stream_uri`
  (`snapcast-tcp://<MPD>:PORT/STREAM?control=CPORT`) and `stream_mime`. JSON with
  nlohmann_json, as MPD's own snapcast output (meson option `snapcast_daemon`).
- **The MPD bridge in the daemon** (`crates/gst-snapcast-daemon/src/mpd.rs`), on
  `mpd-partition` (the MPD side, moved out of the follower and shared with it):
  `Stream.Control` → MPD commands (`meta_mpd.py`'s mapping), `status` and
  `currentsong` → the stream's properties after each `idle`, `moveoutput` followed,
  unheard detection, reconnects.

My choices (open to change):

- **The stream name defaults to `mpd-` plus the output's name** (`mpd-rooms`), not
  `mpd-{partition}` (decision 6): an output doesn't know its partition (MPD gives
  plugins no way to ask, and `moveoutput` changes it at runtime), and the name must be
  unique per output. The setting `stream` names it.
- **The daemon finds the partition** with `streams` by the output's name, and follows
  `moveoutput` on `idle output`; the setting `partition` fixes one instead.
- **The stream lives from `Enable()` to `Disable()`:** MPD enables an output on its
  first playback (or on `enableoutput`), so the stream, and Snapweb's play button for
  it, appear with the first playback after MPD's start. After that the connection
  stays across stops.
- **Unheard detection is off by default** (`unheard_pause "0"`): with it, pressing
  play in an MPD client before a room listens would pause MPD after a few seconds.
- **The title** falls back to the file's name for songs without tags.

Tried by hand (2026-12-15, the fork's MPD with only DSD decoders, a DSF tone of 440
and one of 880 Hz, `mpd-follower` with `snapsrc` as the room, recorded to WAV): the
plugin starts the daemon and acquires `mpd-rooms`; the room plays the tone at the
same level as in phase 4; `pause`, `playPause`, `setPosition`, `seek`, `next`,
`previous` and `stop` from JSON-RPC reach MPD (pause audible as silence, `next` as
880 Hz); MPD's state, volume and repeat show in `Server.GetStatus`; `moveoutput` to
a new partition is followed; unheard detection pauses after 3 s, not while a room
listens, and 3 s after it leaves; `kill -9` of the daemon while playing: the output
starts a new one and playback goes on; the daemon exits 5 s after MPD stops. The
automated test (`crates/gst-snapcast-daemon/tests/mpd.rs`) uses a stand-in for MPD.

Not shown: the software mixer scaling the audio (MPD applies it before converting
DSD to PCM, so it does nothing with a DSD source; the volume property itself is
right), a real sound card, an MPD password, GCC 12 or clang 14.

Found on the way: **snapcast-rs reported every stream's status as `idle`**, playing or
not (`snapcast-server` never set `playing`); fixed in the fork (`df784eb`, 2026-12-15,
an upstream candidate), with a daemon test (`stream_status_follows_the_audio`).

## rmpc's local playback: built (2026-12-15)

Phase 6, in the rmpc fork (`mpd/rmpc`, branch `aanno/local-playback`, not pushed;
two commits, `(AI-assisted)` as rmpc's rules ask):

1. **`rmpc-mpd` parses output attributes** (`Output::attributes`, from
   `attribute: name=value`; before, each line was logged as an unknown key). Small and
   independent: the first upstream candidate.
2. **Local playback** behind the cargo feature `local_playback`, configured by a
   `local_playback` section in rmpc's config (off without it):

   ```ron
   local_playback: (
       room: "kitchen",          // host-id; default <hostname>-rmpc
       name: "Kitchen",          // display-name for a new room; default "<hostname> (rmpc)"
       sink: "autoaudiosink",    // gst-launch description
       latency_ms: 0,
       fallback_url: None,       // e.g. MPD's httpd output on a stock MPD
   ),
   ```

   Built with `cargo build --features local_playback`. Snapcast streams need
   `snapsrc` installed (or `GST_PLUGIN_PATH`).

How it is built, my choices (open to change):

- **No `streams` command in rmpc:** rmpc already keeps the current partition's outputs
  (`ctx.outputs`, read at the start, on `idle output` and on reconnect) and its
  state. With the attributes in `outputs`, that is all the play rule needs; `streams`
  would only add the other partitions.
- **The player lives in rmpc's main loop** (like its tmux hooks), not in `Ctx`; it
  is updated after each status and outputs update and when the connection is lost
  (stop). Its events come back as an `AppEvent`; a pipeline that ended is started
  again after 1 s, doubling to 30 s (rmpc's scheduler).
- **`mpd-stream-player` is a path dependency** into this repo (rmpc's workspace
  `Cargo.toml`). Upstream would need it published on crates.io.
- **The config is read at the start only;** rmpc's config hot reload doesn't restart
  local playback.
- **The key `H`** (action `ToggleLocalPlayback`; `L` is the queue's SelectAlbum)
  switches it on and off (built 2026-12-15, third fork commit). With the feature built
  in it is always available: without a `local_playback` section it starts off with
  the defaults; `enabled` sets the state at the start. The default header shows it
  as `H` in the `[zxcvH]` box (status property `LocalPlayback`), the `States` widget
  as "Local". Tried by hand: off at the start, `H` joins, `H` again leaves, the
  header's `H` turns bold yellow.

Tried by hand (2026-12-15, the fork's MPD with the `snapcast_daemon` output, rmpc in
a pseudo-terminal, sink `fakesink sync=true`): rmpc joins the stream as the room
`devbox-rmpc` ("Devbox", client `rmpc`); paused: joined, MPD stays paused; play:
the pipeline plays; stop: it is torn down; play again: rebuilt. Automated: rmpc's
tests with and without the feature (the attribute parser, the MPD host for `<MPD>`).
Not tried: an httpd stream through rmpc (the library's tests cover it), a real
sound card, nightly `rustfmt` (rmpc formats with it; not installed here, so the
code follows its style by hand).

Found on the way: **joining a paused partition resumed it.** `snapsrc`'s session
control takes the pipeline's start as the user's Play ("Play joins",
`docs/snapsrc-session-control.md`), and since phase 5 the daemon's bridge passes that
on to MPD; the follower had the same problem. `mpd-stream-player` now sets
`session-control=false`: it follows MPD and never acts on the group.

## The PoC on rmpd

**rmpd's partitions.** They are output groups around one daemon-wide queue and player
(`rmpd-core/src/partition.rs` says so: "MPD's per-partition queues and players are not
implemented"). For "partition = stream" there are two ways:

- **Variant b: one rmpd process per stream.** No change to rmpd; all processes share
  one Snapcast server through the daemon, so Snapweb sees every stream.
- **Variant a: real partitions in rmpd** (checked 2026-12-15). Smaller than the call
  sites suggest (`state.queue` 91, `state.status` 95, `state.engine` 39), because
  rmpd's state is built for it:
  - `AppState` is a `Clone` of `Arc` fields, and each connection owns its clone
    (`server.rs`, `handle_client_inner`) and already knows its partition
    (`ConnectionState::current_partition`). A per-partition bundle (queue, status,
    engine, `atomic_state`, `stream_title`, `playback_error_count`, `stop_on_error`),
    swapped into the connection's clone on `partition`, leaves the command handlers
    untouched.
  - `PlaybackEngine::set_outputs` exists, and outputs carry their partition, so one
    engine per partition with its own outputs fits; `moveoutput` updates two engines.
  - The real work: the event bus is daemon-wide. Player, playlist, options and mixer
    events need the partition (a tag on the bus, filtered in `idle`), while database
    events stay global. The background tasks per partition (`queue_playback.rs`'s
    song advance, the mixer watch); `PlayerStatus` mixes player state with the
    global `updating_db`; the state file, MPRIS and history stay on `default`.
  - About ten files of wiring, the command handlers unchanged. **It could go
    upstream:** the gap is documented in rmpd's own code, the project is active and
    takes PRs, and rmpd has no rules for AI (checked 2026-12-14). Ask the
    maintainer first (an issue, written by the user).

  Variant a is the better PoC if the maintainer agrees: one process, real MPD
  semantics, and MPD's own partitions then behave the same.

A new crate in the fork, `rmpd-snapcast` (MIT OR Apache-2.0, decision 9): an IPC
client of the daemon in rmpd's own code (the framing and the JSON frames of
`docs/shared-server.md`; no dependency on our crates).

| Part | Role |
|---|---|
| registry | A process-wide `name → sender` (the IPC connection). It outlives rmpd's per-playback output instances |
| `SnapcastOutput: AudioOutput` | Audio only: resample to the fixed stream format (fixed at `Acquire`), f32 → S16LE, timestamps, `Pcm` frames (`write` runs on a blocking thread) |
| `SnapcastIntegration: Integration` | Starts the daemon if needed and acquires the stream at start (rmpd's `AudioOutput` has no enable hook: `start` means open for playback), publishes the attributes, Spec B, unheard detection |

Timestamps (no pipeline clock: the source is a decoder; `now` is `CLOCK_MONOTONIC`):

```text
write(samples):
    ts = anchor + frames * 1e6 / rate
    if ts < now + LEAD (50 ms):  anchor = now + LEAD; frames = 0; ts = anchor   # start, pause, seek, underrun
    while ts - now > MAX_AHEAD (200 ms): sleep (at most 20 ms)
    send Pcm(ts, pcm); frames += n
```

Changes to rmpd itself (small, additive): `PlayerHandle::set_output_attributes`
(default `Unavailable`, rmpd's pattern for extensions) emitting `OutputsChanged`;
the `outputset` guard; the `streams` command; the httpd output (`rmpd-player`'s
`HttpdOutput`) publishing `stream_uri`/`stream_mime`; the registry entries.

```toml
[[audio_output]]
type = "snapcast"
name = "snapcast"
stream = "mpd-kitchen"
format = "48000:16:2"
codec = "flac"
mixer_type = "software"

[[integration]]
type = "snapcast"
output = "snapcast"
port = 1704
control_port = 1705
buffer_ms = 1000
unheard_pause = 5
```

Risks: the first acquirer sets the server-wide options (the same applies to dms; start
the daemon with explicit options); check that rmpd's flush-drop before `write`
doesn't make a burst after a seek.

## The client side

**The play rule** (the same for rmpc's local playback and for the follower):

```text
desired = the partition is play or pause, and an endpoint exists
endpoint: 1. stream_mime audio/x-snapcast-tcp → snapsrc pipeline (in sync)
          2. another stream_uri (httpd)       → HTTP pipeline (not in sync)
          3. a configured fallback URL          → HTTP pipeline (stock MPD with httpd)
          4. none                               → no local audio
stop  → pipeline torn down;  play → running
pause → Snapcast: keep running (snapsrc sends GAP silence); HTTP: pause, reconnect on play
a different stream_uri → rebuild. A room that Snapweb moved to another stream
is not a change (snapsrc follows the move; don't fight it).
```

**Pipelines:** `playbin` (or `uridecodebin` into the sink) with the resolved URI for
both kinds; GStreamer picks the source by the scheme. No dependency on our crates
(decision 9): `snapsrc` is found as an installed plugin through its URI handler for
`snapcast-tcp://`, and the room settings are set by property name in
`source-setup`:

```text
snapcast-tcp://H:P/S?control=C  → snapsrc   host-id=<room> display-name=<room>
                                            client-name=rmpc latency-ms=<cfg>
http://H:8000/                  → souphttpsrc (is-live) ! decodebin (MPD's httpd: MP3, Ogg, FLAC, WAV)
```

HTTP playback is GStreamer's standard path (`gst-plugins-good`'s `souphttpsrc` and the
usual decoders); nothing of ours is needed. `host-id` gives the room a stable
identity: without it the MAC address is used, and several clients on one host collide.
Volume: Snapcast through `snapsrc`'s `set-server-volume`, HTTP through the sink.

**`mpd-stream-player`** (decision 13): the play rule and the pipelines; state and
endpoint in, the pipeline managed, no MPD library.

**rmpc** (`mpd/rmpc`): `rmpc-mpd` parses `attribute:` lines into `Output.attributes`
(today it ignores them: `proto_client.rs`, `from_mpd.rs`) and gains `streams`. `rmpc`
gets a `local_playback` module behind a cargo feature, fed from its idle handling
(`core/event_loop.rs`, `IdleEvent::Player` and `IdleEvent::Output`), using
`mpd-stream-player`.

**The follower** (decision 8): a small program, `mpd-follower`, MIT OR Apache-2.0
like the library: `mpd_client` (MIT OR Apache-2.0, tokio) for the idle loop, plus
`mpd-stream-player`. Configuration: the MPD server, the partition, the room identity,
a fallback URL for stock MPD.

**Built (2026-12-15):** `crates/mpd-stream-player` and `crates/mpd-follower`
(their READMEs: options, behaviour, what was tried). As designed, with these
details: the pipeline is `playbin` for both kinds; an HTTP stream is torn down on
pause and rebuilt on play; a pipeline that ends by itself is rebuilt after a backoff
(1 s doubling to 30 s), never by `update`; events carry a generation, so late events
of a stopped pipeline are ignored; the `streams` command first, the attributes in
`outputs` on a server without it (stock MPD, untested). `mpd_client`'s idle follows a
`partition` switch on the same connection (tried). **`snapsrc` plays from MPD's
built-in snapcast output** (the question of phase 4), once snapcast-rs reads MPD's
short Server Settings (`{"bufferMs": 1000}`; fork commit `fdfcab9`, an upstream
candidate in `docs/upstream-prs.md`). Without a stream name in the URI there is no
session: the room joins the server's only stream, no Snapweb control.

## Licenses and contribution rules

- **No linking across licences** (decision 9). snapcast-rs and this repo are
  GPL-3.0. rmpd is MIT OR Apache-2.0, rmpc is BSD-3-Clause. Our code in the forks is
  under the fork's licence: rmpd talks to the daemon over its socket (a separate GPL
  program; talking to it isn't linking), rmpc and the follower load `snapsrc` at
  runtime as an installed GStreamer plugin. Whether a GPL plugin loaded at runtime
  makes the program a GPL work is disputed; it is common GStreamer practice, and the
  program's source keeps its licence either way. The conservative fallback is
  spawning a player process.
- **rmpc's rules for AI** (`AGENTS.md`, `CONTRIBUTING.md`, "AI usage"): disclose AI use
  in every message, commits included, with the text `(AI-assisted)`. Never create
  issues or PRs: if asked, put a file in the diff that says "These changes were AI
  generated and not reviewed by a human". PR and issue texts must be written by a
  human; AI-generated text goes only in its own labelled section. The contributor
  must understand the change. rmpd has no such file (checked 2026-12-14).

## Alternatives to rmpd and rmpc (looked at 2026-12-15)

| | Licence | For us |
|---|---|---|
| **MPD** (C++) | GPL-2.0-or-later | The reference and the upstream target of Spec A; real per-partition players. Prototype Spec A and the httpd attributes here: that patch is the RFC's proof. A Snapcast output in MPD would be an IPC sender (decision 10), later |
| **rmpd** (Rust) | MIT OR Apache-2.0 | Active; partitions only as output groups (variant a fixes that). Good for the Snapcast output |
| Mopidy-MPD (Python) | Apache-2.0 | No partitions, no output toggling, maintenance on life support: out |
| **rmpc** (Rust, TUI) | BSD-3-Clause | Active, strict AI rules; fine for the PoC |
| Euphonica (Rust, GTK4) | GPL-3.0-or-later | A GUI fits "press play, hear it here" better than a TUI; beta. Not looked at in depth |
| ncmpcpp (C++, TUI) | GPL-2.0-or-later | Mature; C++, no gain over rmpc |
| `mpd_client` (Rust crate) | MIT OR Apache-2.0 | The follower's MPD library |

With decision 9 the licences no longer decide. Proposal: keep rmpd (variant a if its
maintainer agrees) and rmpc for the PoC, prototype Spec A in MPD itself, and look at
Euphonica when a GUI client is wanted.

## Path upstream

1. MPD: a discussion issue with the RFC (what's new, Spec A), linking the PoC and the
   MPD patch with httpd publishing (decision 7).
2. MPD: `protocol.rst` (the reserved attributes, `streams`), then the implementation.
3. rmpd: per-partition players (variant a), if the maintainer wants them; the
   protocol surface; the Snapcast output (an IPC sender, no GPL dependency).
4. rmpc: attribute parsing in `rmpc-mpd` (small); local playback with
   `mpd-stream-player` (both built in the fork, "rmpc's local playback: built").
   Under rmpc's AI rules: the user opens the PRs.
5. snapcast-rs: `Stream.SetProperty` passed to the stream's owner (built in the fork,
   `c08cfdb`).

PoC order: the IPC fixes and the `snapsrc` `uri` property → rmpd (variant a or b)
with the Snapcast output and httpd attributes → `mpd-stream-player` and the follower →
rmpc's local playback → the MPD patch and RFC.

## Last exit: stock MPD, without our MPD changes (2026-12-19)

Recorded at the user's request as the **last exit**, not as the plan: what to do if
neither the RFC nor the forks are an option. Nothing is built or decided.

Our MPD fork changes three things: (a) the `streams` command, (b) the `stream_*`
attributes (Spec A), and (c) the `snapcast_daemon` output (phase 5). Without them:

- **(c) Audio: MPD's stock `fifo` output and a feeder of ours** that runs all the time
  (the C++ snapserver's own MPD setup: `fifo` into a `pipe://` stream). The feeder
  reads the PCM, timestamps it on arrival, and sends it to the daemon over the IPC
  (`Acquire` with `Acquire.mpd`, `Pcm`). The daemon's MPD bridge uses only stock
  commands and stays as it is.
  - Not `pipe`: stock MPD closes it on every pause (it has no `Pause()`, so even
    `always_on` doesn't keep it open: `src/output/Control.cxx`), which would restart
    the feeder and drop the stream. With `fifo`, MPD just stops writing.
  - Sync between rooms is unaffected: they all follow the one Snapcast timeline. Only
    the delay against MPD's own position moves, as with the C++ `pipe://` stream.
    A pause takes effect when the fifo runs dry, so the cut isn't exact.
- **(a) `streams`: not needed.** A client, or the daemon, does the same on a
  connection of its own with stock commands: `listpartitions`, then `partition X`
  and `outputs` for each. `mpd-partition` would find an output's partition that way.
- **(b) Discovery: the hard part.** Stock MPD refuses attributes a plugin doesn't
  know (`outputset` answers "Unsupported attribute", `src/output/Interface.cxx`).
  Instead:
  1. **Snapcast as the registry:** the daemon shows each stream's MPD and output
     (from `Acquire.mpd`) in `Server.GetStatus`. A client knows its MPD and
     partition, and `outputs` lists its partition's output names. It finds the
     Snapcast server (mDNS, or MPD's host) and picks the stream of an output in its
     partition.
  2. **A naming convention** as fallback: the stream `mpd-<output name>` at
     `snapcast-tcp://<MPD host>:1704/`.
  3. Ruled out: MPD's client-to-client channels (messages aren't kept, a later
     client misses them), stickers (they need a sticker database and belong to songs).
  - httpd without Snapcast: `outputs` shows `plugin: httpd` but no port, so the
    client tries 8000 or takes the URL from its configuration.
- **With only one of (a) and (b) upstream:** (b), ideally only for httpd (decision 7).
  It is plugin code only, with no new command. (a) alone is useless: `streams` only
  lists the `stream_*` attributes.
- **Lost without (b):** discovery isn't part of MPD's protocol. Only clients that
  know our convention find the stream (the rmpc fork, `mpd-follower`, the daemon),
  not generic MPD clients.
- **The work:** the feeder (most of the C++ output's logic, in Rust, outside MPD), the
  registry fields in the daemon, the matching in `mpd-stream-player`, the partition
  loop in `mpd-partition`.
- **Even simpler, without the daemon, and usable today:** MPD's stock `snapcast`
  output (MPD as a Snapcast server, one PCM stream, announced via mDNS) played by
  `mpd-follower --fallback-url 'snapcast-tcp://<MPD>:1704/'` (`README-mpd.md`, "Stock
  MPD"). Needs no code: the follower takes a `snapcast-tcp://` fallback as a Snapcast
  stream (stays joined on pause). `snapsrc` connects to this output since the
  snapcast-rs fix `fdfcab9` (2026-12-15; tried against the fork's MPD, the same output
  code without the attributes; stock MPD itself untested). Lost: groups, room volumes
  and Snapweb (no JSON-RPC in its source), control of MPD from Snapcast, discovery
  (one URL per follower; a partition needs its own output and port). rmpc's local
  playback takes the same URL (`fallback_url`, the same `mpd-stream-player`).
  (Updated 2026-12-19.)

## Open points

0. **The RFC to MPD is unlikely to be accepted soon** (the user, 2026-12-15): MPD is
   widely used but maintained by one person, who is overwhelmed by AI-generated
   submissions. So the forks stay the way to run this for now, and anything that
   works with stock MPD is worth more than before: e.g. stream discovery without
   Spec A (the daemon's mDNS announcement, or MPD's client-to-client channels,
   Option D in `docs/gstreamer-plugins/mpd-snapcast.md`), or audio from a stock MPD
   output (`fifo`/`pipe`) into the daemon, with the bridge as today. To discuss.
   Worked out on 2026-12-19 as the last exit (the section above).

1. **rmpd variant a or b:** ask rmpd's maintainer about per-partition players (the
   user writes the issue).
2. **The follower's details** (built 2026-12-15, my choices, open to change): one
   partition per process (`--partition`); the room's `host-id` is
   `HOSTNAME-mpd-PARTITION` unless `--room`, one follower per room and machine (a lock
   file); it waits for a partition that doesn't exist yet. Still open: where it runs
   (a user service next to the daemon? not in `make install` yet).
3. **Euphonica** instead of or besides rmpc, when a GUI is wanted.
4. **Timing:** after dms #205 and the gmrender PRs have answers, unless MPD is what
   the user wants for daily use (agreed 2026-12-15).
5. **Phase 5's choices** ("Spec B with classic MPD: built"): the default stream name,
   the stream appearing with the first playback. Unheard detection off by default:
   kept (the user, 2026-12-15; documented with the other senders in the daemon's
   README, "Streams nobody hears").
6. **`Stream.SetProperty`** (volume, repeat, shuffle from a controller): snapcast-rs
   passes it to the stream's owner now (fork `c08cfdb`, path upstream, item 5), and
   the engine on as the command `setProperty`: to the MPD bridge (`setvol`, `random`,
   `repeat`/`single`), to IPC senders, and to `snapsink`'s bus (built 2026-12-15).
