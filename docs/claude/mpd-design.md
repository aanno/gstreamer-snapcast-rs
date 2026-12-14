# MPD and Snapcast: design (draft)

Status 2026-12-14: **design, no code.** This is a condensed version of the design
conversation in `docs/gstreamer-plugins/mpd-snapcast.md` (the user's raw notes, with
decisions revised along the way). Where the two disagree, this file wins. It records the
decisions and the open points.
The forks are submodules: `mpd/rmpd` (fork `aanno/rmpd` of M0Rf30/rmpd, branch
`main`) and `mpd/rmpc` (fork `aanno/rmpc` of mierak/rmpc, branch `master`).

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
  commands and MPD's state to the stream's properties. snapcast-rs has no control
  scripts.
- **What this design adds:**
  1. **Discovery:** a client learns which stream belongs to its partition (`stream_*`
     attributes, the `streams` command). Today that is configuration in the user's head.
  2. **Local playback in the client:** rmpc presses play and hears it on the same
     machine, in sync if the stream is Snapcast.
  3. **Control from Snapweb without a script:** the output itself (rmpd) answers
     `Stream.Control`.

  An RFC to MPD must open with this list.

## Decisions

| # | Decision | Date, by | Why |
|---|---|---|---|
| 1 | **rmpd and rmpc for the PoC**, although neither is the ideal fit (rmpd's partitions share one player; rmpc is a TUI) | 2026-12-14, the user | Rust: rmpd links `gst-snapcast-engine` directly; rmpc can link `snapsrc` |
| 2 | **Discovery through output attributes, not new player semantics.** Reserved, read-only `stream_*` attributes in `outputs` (MPD 0.21's attribute map), plus a read-only `streams` command across partitions | proposed | The smallest upstream change; existing clients ignore unknown attributes |
| 3 | **No claim command** (`streamclaim` dropped) | proposed | Presence: the engine counts listeners. Existence: the stream is acquired before its URI is published. Playing to nobody: unheard detection pauses the partition. Followers: they watch `changed: output` |
| 4 | **The player joins the stream itself** (`snapsrc` calls `Group.SetStream`); MPD never touches room state | given | Built (`snapsrc`'s `stream` property, convention 1) |
| 5 | **URI and MIME as for DLNA:** `snapcast-tcp://host:1704/<stream>?control=1705`, `audio/x-snapcast-tcp` | given | `docs/dlna-snapcast-protocol.md` |
| 6 | **Stream name `mpd-{partition}`** | proposed | Avoids a clash with `default` (the session helper's default stream, which would get `StreamTaken`) |
| 7 | **httpd is the vehicle upstream:** MPD's httpd output publishes `stream_uri`/`stream_mime` too | proposed | Discovery helps every MPD user, with or without Snapcast. The Snapcast output itself never goes upstream |
| 8 | **The follower: open** | 2026-12-14, the user: needs more discussion | Open point 1 |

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

- An output without an endpoint (disabled, not acquired yet) leaves out `stream_uri`.
- `outputset` on a `stream_*` name answers `ACK [2@0] {outputset} read-only attribute`.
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
stream_uri: snapcast-tcp://192.168.1.2:1704/mpd-kitchen?control=1705
stream_mime: audio/x-snapcast-tcp
stream_id: mpd-kitchen
stream_listeners: 2
OK
```

**The host in `stream_uri`.** The output may run behind any address, and the daemon is
on the same host as the server. Two candidates:

| | a. The server fills in the host per connection (dms's way: the local address of the client's connection, IPv4 first) | b. **Relative:** `stream_uri` without a host resolves against the host the client used to reach MPD |
|---|---|---|
| Pro | Every client gets a complete URI | The server stays stateless; attributes stay plain stored values; the client already knows the host |
| Con | `outputs` depends on the connection: unusual for MPD, a harder sell; Unix-socket clients have no address | The client must resolve it before passing it on; an empty host means mDNS to `snapsrc`, so the URI must not reach `snapsrc` unresolved |

Proposal (2026-12-14): **b**, with an optional configured `advertise_host` that
publishes a complete URI (NAT, proxies). This is open point 3.

## Spec B: control flowing back (rmpd only)

Commands arrive through the engine's `StreamHandle::on_command`. That runs on the
engine runtime and must not block, so they go into a channel to a task that calls
rmpd's `PlayerHandle` (`rmpd-protocol/src/player_handle.rs`: the same command handlers
MPD clients reach; the MPRIS integration uses it).

| `Stream.Control` | rmpd |
|---|---|
| `play` | `play` if stopped, else `pause 0` |
| `pause` / `playPause` / `stop` | `pause 1` / `pause` / `stop` |
| `setPosition {position}` | `seekcur <position>` |
| `seek {offset}` | `seekcur` to elapsed + offset |
| `next` / `previous` | `next` / `previous` |
| anything else | ignored, logged |

Properties go out on rmpd's events (player, options, playlist): `playbackStatus`,
`position` (on a state change or seek only, since clients extrapolate), `loopStatus`,
`shuffle`, `metadata` (from `currentsong`), `canGoNext`/`canGoPrevious` from the
queue. The MPRIS integration already maps these (copy it).

- **No echo loop:** commands change the state, and properties only report it.
- **Latency:** a pause or a seek is heard only after the audio already sent, up to
  about one Snapcast buffer (`buffer_ms`). Host test 31 run 5 showed the same thing
  for DLNA rooms: the old position for up to about a second. So send `position`
  after a seek as the target, and don't let a poll in between pull it back.
- **Volume:** not mapped. Room volume belongs to the Snapcast clients
  (`mixer_type = none`).
- **Unheard detection:** `unheard_pause = 5`. After that many seconds with no
  listeners while playing, the partition is paused. It never resumes by itself (the
  session helper's rule).

## The PoC on rmpd

**Variant b: one rmpd process per stream.** rmpd's partitions are output groups
around one daemon-wide queue and player (`rmpd-core/src/partition.rs`), so
"partition = stream" needs either about 180 call sites moved into the partition
(variant a) or one process per stream. All processes share one Snapcast server through
the daemon (shared mode), so Snapweb sees every stream. Per-partition players come
later, if rmpd's maintainer wants them.

A new crate in the fork, `rmpd-snapcast`, uses `gst-snapcast-engine` with the
`shared` feature (no GStreamer):

| Part | Role |
|---|---|
| registry | A process-wide `name → Arc<StreamHandle>`. The handle outlives rmpd's per-playback output instances |
| `SnapcastOutput: AudioOutput` | Audio only: resample to the fixed stream format (fixed at acquire), f32 → S16LE, timestamps, `send_pcm` (`write` runs on a blocking thread) |
| `SnapcastIntegration: Integration` | Acquires the stream at start (rmpd's `AudioOutput` has no enable hook: `start` means open for playback), publishes the attributes, Spec B, unheard detection |

Timestamps (no pipeline clock: the source is a decoder):

```text
write(samples):
    ts = anchor + frames * 1e6 / rate
    if ts < now + LEAD (50 ms):  anchor = now + LEAD; frames = 0; ts = anchor   # start, pause, seek, underrun
    while ts - now > MAX_AHEAD (200 ms): sleep (at most 20 ms)
    send_pcm(pcm, ts); frames += n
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
mixer_type = "none"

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

**The play rule** (the same for rmpc's local playback and for a follower):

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

Pipelines (the plugins registered statically, `plugin_register_static`, as in
`gst-snapcast-session`):

```text
snapsrc host=H port=P control-port=C stream=S host-id=<room> display-name=<room>
        client-name=rmpc latency-ms=<cfg> ! audioconvert ! audioresample ! <sink>
souphttpsrc location=<uri> is-live=true ! decodebin ! audioconvert ! audioresample ! <sink>
```

`snapsrc` has no `uri` property (`playbin` uses the URI handler), so the client parses
the URI itself. `host-id` gives the room a stable identity: without it the MAC
address is used, and several clients on one host collide. Volume: Snapcast through
`set-server-volume`, HTTP through the sink.

**rmpc** (`mpd/rmpc`): `rmpc-mpd` parses `attribute:` lines into `Output.attributes`
(today it ignores them: `proto_client.rs`, `from_mpd.rs`) and gains `streams`. `rmpc` gets
a `local_playback` module behind a cargo feature, fed from its idle handling
(`core/event_loop.rs`, `IdleEvent::Player` and `IdleEvent::Output`). The pipeline
logic is a library of ours, `mpd-stream-player`: state and endpoint in, the pipeline
managed, no MPD library.

## Licenses and contribution rules

- **GPL meets permissive.** snapcast-rs and this repo are GPL-3.0. rmpd is MIT OR
  Apache-2.0, rmpc is BSD-3-Clause. A binary that links `gst-snapcast-engine`,
  `snapsrc` or `mpd-stream-player` is GPL-3.0 as a whole. That is fine in the forks,
  but upstream rmpd or rmpc won't take such a dependency. Upstream gets only the
  protocol parts (Spec A, attribute parsing, `streams`). For rmpc's local playback
  upstream, the client would have to spawn a separate GPL program (a player process)
  instead of linking it. This is open point 4.
- **rmpc's rules for AI** (`AGENTS.md`, `CONTRIBUTING.md`, "AI usage"): disclose AI use
  in every message, commits included, with the text `(AI-assisted)`. Never create
  issues or PRs: if asked, put a file in the diff that says "These changes were AI
  generated and not reviewed by a human". PR and issue texts must be written by a
  human; AI-generated text goes only in its own labelled section. The contributor
  must understand the change. rmpd has no such file (checked 2026-12-14).

## Path upstream

1. MPD: a discussion issue with the RFC (what's new, Spec A), linking the PoC.
2. MPD: `protocol.rst` (the reserved attributes, `streams`), then the implementation,
   with httpd publishing.
3. rmpd: the same protocol surface. Per-partition players as a separate proposal.
4. rmpc: attribute parsing and `streams` in `rmpc-mpd` (small). Local playback stays in
   the fork while it links GPL code.

PoC order: rmpd variant b with the Snapcast output and httpd attributes →
`mpd-stream-player` → rmpc's local playback → the MPD RFC.

## Open points

1. **The follower** (the user, 2026-12-14: needs discussion). Its job would be a room
   that plays whenever the partition plays, without a UI. Against it: in Snapcast a
   room already follows by being an always-connected client whose group is on the
   stream (silence when nothing plays). A follower would add only the discovery of the
   URI and starting and stopping. If it comes: does it follow the partition's state
   (whoever plays), or only our client's play (that needs a marker of who started,
   which is a claim again)? Where would it live: rmpcd (Lua plugin, spawning a player)
   or a small binary in this workspace (`mpd_client` + `snapsrc`)?
2. **Stream naming:** `mpd-{partition}` fixed, or configurable?
3. **The host in `stream_uri`:** relative (b) or filled in per connection (a)?
4. **Licenses:** is GPL for the fork binaries acceptable, and does rmpc's local
   playback link our library or spawn a player process?
5. **Sender IPC stable?** A C++ MPD output would be an external sender of the daemon
   (`Acquire`, `Pcm`, `Properties`, `Command`, `Listeners`), a part
   `docs/shared-server.md` doesn't declare stable yet. Only needed after rmpd.
6. **Timing:** after dms #205 and the gmrender PRs have answers, unless MPD is what
   the user wants for daily use.
