# Design: a shared Snapcast server across processes

Status: **implemented** (2026-11-22, steps 1 to 5 below). The outline was
agreed with the project owner on 2026-11-22 (`docs/claude/memory.md`, Decisions); the
open questions are answered at the end; the build-feature split of `snapsink` is a
confirmed too.

## Goal

Today every process with a `snapsink` runs its own embedded Snapcast server. Several
`snapsink`s in **one** process share a server per port, each with its own stream (L1,
done). Across processes they cannot: a second process on the same port fails to bind.

Wanted: the first pipeline with a `snapsink` starts one server; every further pipeline,
in any process of the same user, adds its stream to it; the server ends with the last
pipeline. The control API and Snapweb, if enabled, belong to that one server.

Agreed constraints:

- **Per user**, **autospawn only** (no systemd unit, no system service).
- **Default mode is shared.** Embedded stays available, and is the default where no
  daemon can be spawned (Android).
- **The timing work survives:** audio crosses the process boundary with its server
  timestamp, never re-timed on arrival.
- **No leader election** inside the pipelines: the server must not die with whichever
  pipeline happened to start it.

## Overview

```text
  process A (gst-launch, Mopidy, …)          process B
  ┌───────────────────────────────┐          ┌─────────────────────────┐
  │ … ! snapsink stream=music     │          │ … ! snapsink stream=tv  │
  │     engine: shared client     │          │   engine: shared client │
  └──────────────┬────────────────┘          └────────────┬────────────┘
                 │ Unix socket $XDG_RUNTIME_DIR/gst-snapcast/daemon.sock
                 ▼                                        ▼
  ┌──────────────────────────────────────────────────────────────────┐
  │ gst-snapcast-daemon (no GStreamer)                               │
  │   one IPC connection = one acquire_stream() of the engine        │
  │   engine registry: SnapServer per port, streams added at runtime │
  │   control API, Snapweb, mDNS                                     │
  └──────────────────────────────┬───────────────────────────────────┘
                                 │ Snapcast protocol (TCP 1704), JSON-RPC (1705/1780)
                                 ▼
                    snapsrc, C++ snapclient, Snapweb, …
```

The daemon is a thin process around the **existing engine**: each IPC connection does
what an embedded `snapsink` does today, `server::acquire_stream` with the sink's
options, and the stream is released when the connection closes. Everything that works
embedded (several streams per port, codecs, control API, Snapweb, mDNS, metadata,
`Stream.Control`) works in the daemon without new server code.

## Protocols

Three kinds of traffic, of which only the last one is new:

| Protocol | Between | Port / path | Changes with the daemon? |
|---|---|---|---|
| Snapcast stream protocol (binary messages: Hello, ServerSettings, CodecHeader, WireChunk, Time) | server → players (snapsrc, C++ snapclient, Snapcast apps) | TCP 1704 | no: served by the daemon instead of the pipeline's process |
| Snapcast control API: JSON-RPC 2.0 with notifications (`Client.OnVolumeChanged`, …) | server ↔ controllers (Snapweb, Snapdroid, Home Assistant, scripts) | TCP 1705 (newline-delimited), HTTP 1780: `POST /jsonrpc` and WebSocket `/jsonrpc`, plus static files (Snapweb) | no: served by the daemon |
| IPC: timestamped PCM and stream control; sessions for media servers | `snapsink` ↔ daemon; dms ↔ daemon (`OpenSession`) | Unix socket, private to the user | new (below) |

**Why a new protocol for the IPC.** No existing one carries what a sender has to hand
over: PCM *with* its server timestamp, plus the acquisition (stream name, format,
server options) and the stream's properties and commands. The C++ snapserver's
pipe/TCP sources carry raw PCM only and time it by arrival. Considered and not chosen:

- *JSON-RPC for the IPC* (e.g. a `Stream.AddStream` with a local URI): fine for the
  control messages, but PCM inside JSON is wasteful, and the URI form is exactly what
  the library refuses (sources are application-owned, see L1).
- *Snapcast's own binary framing* (`snapcast-proto`: `WireChunk` has a timestamp, and the
  `custom-protocol` feature allows extra message types): tested serialization, but its
  messages mean "server to player"; reusing them backwards for "sender to server"
  would confuse readers and tie the IPC to that crate's evolution. (Used the
  way it is meant, server to player, it is a candidate for sending the stream's
  metadata to clients: way d in `docs/pipewire.md`, section 1.)

So the IPC is a minimal private framing (next section), versioned, and never exposed
on the network. The daemon and `snapsink` speak it, both from this repo; since
2026-12-02 dms (the DLNA PoC's fork) speaks part of it too, in Go
(`dlna/dms/dlna/dms/snapcast/daemon.go`: `Hello`, `OpenSession` and the answer),
without GStreamer in dms: the daemon is the integration point for media servers
(`docs/dlna/dlna-design.md`, "How dms plugs in"). So
additions stay compatible where they can (see "Versioning" below).

## Web server: needed or not?

What needs HTTP:

- **Snapweb** talks JSON-RPC over a **WebSocket**, and a WebSocket starts as an HTTP
  upgrade, so some HTTP handling is needed for it. Its static files can come from
  anywhere: Snapweb has a setting for the server address (it defaults to the host the
  page came from), so it could be served by any web server and pointed at the daemon.
- **Snapweb's in-browser player** needs `/stream` (audio over WebSocket), which
  snapcast-rs does not have (L11).
- **Controllers over TCP** (Snapdroid, Home Assistant's Snapcast integration, scripts with
  `nc`) need **no** web server: JSON-RPC over TCP 1705.

So HTTP is only needed for browser controllers. In the shared setup it lives in **one**
process, the daemon, which is the natural place for it; the pipelines don't need it.

**REST as an alternative?**

| | JSON-RPC (Snapcast's API) | REST |
|---|---|---|
| Existing controllers | Snapweb, Snapdroid, Home Assistant, Snapcast apps all speak it | none; each would need an adapter |
| Push updates | notifications over TCP and WebSocket, built in | needs SSE or a WebSocket next to it anyway |
| Spec | the C++ snapserver's `doc/json_rpc_api/`, one implementation in `snapcast-control` | ours to design, document and keep in sync |
| Ease from the shell | `POST /jsonrpc` with curl works already | nicer: `GET /streams`, cacheable, OpenAPI tooling |
| Dependencies | the same HTTP stack | the same HTTP stack |

REST would only make sense as an *additional* convenience layer for scripts, and the
existing `POST /jsonrpc` covers that use already. Recommendation: **no REST**; keep
JSON-RPC as the only control API (as decided on 2026-11-21).

## Build features of `snapsink` (agreed, done in step 2)

Today `snapsink` always builds the engine with `server` and `control`, and the control
stack roughly doubles its dependency tree. Measured with `cargo tree` (normal
dependencies, unique crates, 2026-11-22):

| Engine features | Crates |
|---|---|
| `server` | 80 |
| `server` + `control` (TCP, HTTP, Snapweb, auth) | 199 |

Inside `snapcast-control`: its HTTP part (axum, hyper, tower-http, tungstenite) adds
about 50 crates; most of the other ~70 come from its authentication (jsonwebtoken
with RSA and elliptic-curve crypto), which is always compiled in although it is off by
default.

With the daemon, the control API runs in the daemon, not in the pipeline. So:

- **`snapsink` default build:** engine `server` (for `mode=embedded` and the `auto`
  fallback) + `shared` (the IPC client). No control stack. The properties
  `control-port`, `http-port`, `snapweb-dir` stay: in shared mode they go to the daemon
  with the acquisition, and the daemon serves the API. In embedded mode without the
  `control` feature, setting them gives a warning ("control API needs the shared
  server or a build with feature `control`").
- **`snapsink` feature `control`** (off by default): the control API in embedded mode, as
  today. For Android (no daemon) and for anyone who wants embedded with Snapweb.
- **The daemon** always has `control`.
- **The daemon serves Snapweb by default** (2026-12-03, for the DLNA sessions,
  which ask only for TCP 1705): on 1780, for every server whose first sender asks
  for no HTTP port, with Snapweb's files from the first `snapweb/index.html` in
  `$XDG_DATA_HOME` (`~/.local/share`, where `scripts/fetch-snapweb.sh` puts it), then
  in `$XDG_DATA_DIRS`. Without those files the port stays off. A sender's own
  `http-port` wins, and a sender's HTTP port without `snapweb-dir` gets the daemon's
  directory. `--http-port PORT|none` and `--snapweb-dir DIR|none` (or
  `GST_SNAPCAST_DAEMON_HTTP_PORT`, `GST_SNAPCAST_DAEMON_SNAPWEB_DIR`) override it. If
  1780 is taken (e.g. by a C++ snapserver), the server starts without HTTP and the
  daemon logs a warning. Like 1705, the port is open to everyone in the network
  without authentication. The daemon logs its choice at startup (`Snapweb for
  servers …` or `No Snapweb`), and `make doctor` shows whether Snapweb's files are
  there.
- **snapcast-rs, an upstream PR candidate:** make authentication an optional feature of
  `snapcast-control` (`auth`), like `http` already is. That shrinks every build that
  doesn't need it, including a TCP-only control API for Android (Snapdroid).

## Components

| Part | Where | GStreamer? |
|---|---|---|
| IPC protocol (frames, messages) | `gst-snapcast-engine`, new module `ipc`, feature `shared` | no |
| Client side: connect or spawn, a `StreamHandle` backed by a socket | `gst-snapcast-engine`, feature `shared` | no |
| Daemon binary | new crate `crates/gst-snapcast-daemon` | no |
| `mode` property | `snapsink` | yes (translation only) |

The engine keeps one public entry point. `acquire_stream` gets a mode and returns the
same `StreamHandle` API as today (`send_pcm`, `set_properties`, `on_command`, ports), with
an embedded or a shared backend behind it. `snapsink` stays a translator, as the
architecture rules require. The `shared` feature is Unix-only (`std::os::unix`) and off
in the Android build.

## Discovery, autospawn and the singleton

- **Socket:** `$XDG_RUNTIME_DIR/gst-snapcast/daemon.sock`. `XDG_RUNTIME_DIR` is per user
  and mode 0700, so the socket is private without further checks. Without
  `XDG_RUNTIME_DIR`: shared mode is unavailable (see `mode`). A socket path must fit in
  `sun_path` (108 bytes on Linux): fine for `/run/user/<uid>`, but a long custom
  directory fails with "path must be shorter than SUN_LEN".
- **One daemon per user, for all ports.** The engine registry inside it already keys
  servers by port.
- **Singleton:** the daemon takes an exclusive `flock` on
  `$XDG_RUNTIME_DIR/gst-snapcast/daemon.lock` for its whole life before it binds the
  socket. A second daemon fails to get the lock and exits at once. A stale socket file
  (left by a crashed daemon) is removed by the daemon that holds the lock.
- **Connect or spawn** (in the engine, at `acquire_stream`):
  1. connect; on success, done;
  2. otherwise spawn the daemon and retry connecting for up to 5 s (20 ms steps;
     the daemon normally listens within ms, but under load it took almost 2 s);
  3. if several sinks spawn at once, the lock lets one daemon win; the others' spawns
     exit, and all sinks connect to the winner.
- **Spawning:** the daemon is started detached (`setsid`, stdin/stdout to `/dev/null`).
  Without that, Ctrl+C on `gst-launch-1.0` would send SIGINT to the daemon too (same
  process group) and kill every other pipeline's stream.
- **Finding the binary:** `GST_SNAPCAST_DAEMON` (path), else `gst-snapcast-daemon` on
  `PATH`. `make install` puts it in `~/.local/bin` (per user) or `$(bindir)` (system).

## Lifetime

- The daemon counts IPC connections. When the last one closes, it waits a **grace
  period** (default 5 s, `--grace-secs`; `none`: never, for the systemd user unit) and
  exits if nobody connected meanwhile. The grace period covers sinks that restart (READY → PAUSED again, an application that
  rebuilds its pipeline between tracks), so clients don't lose the server, its stream
  assignment or the control connection.
- **A pipeline crashes:** the kernel closes its socket; the daemon releases the stream
  like a normal stop. No heartbeat needed.
- **The daemon crashes:** every sink's next write fails. The sink reconnects once
  (which respawns the daemon) and re-acquires its stream; if that fails, it posts an
  element error. Snapcast clients reconnect by themselves (snapsrc and the C++ client
  both do), and go back into their groups: the daemon keeps each server's state in
  its state directory (`--state-dir`, since 2026-12-30), saved at most 250 ms after a
  change.
- **Released streams** stay on the server, unclaimed, for a linger time (default
  60 s), so a restarting sender keeps its clients. Then the server removes them,
  unless a sender acquired them again (groups playing a removed stream are left
  without one). The daemon decides the linger time, not the senders:
  `--stream-linger-secs` / `GST_SNAPCAST_DAEMON_STREAM_LINGER_SECS` (`none`: until
  the server stops, the behaviour before 2026-11-28). In process, it is
  `ServerOptions::stream_linger`. Found in the DLNA PoC's long run: dms gives every
  item a stream of its own, and the daemon collected one dead stream (and a thread)
  per track played.
- **Sessions** (`OpenSession`, 2026-12-02) end with their helper
  (`gst-snapcast-session`, `docs/session-sender.md`): it closes a session that
  hasn't played for 120 s, or has been paused for 30 min, and it pauses a session
  nobody has listened to for 5 s ("unheard", 2026-12-02), which then idles. The
  listener counts come from the daemon: a sender that sets `Acquire.listeners`
  gets a `Listeners` frame whenever its stream's count changes (connected clients
  in a group that plays it; the engine's `StreamHandle::on_listeners`).

## IPC protocol

A Unix stream socket, `$XDG_RUNTIME_DIR/gst-snapcast/daemon.sock` (`ipc::socket_path`).
Each message is a frame: `type: u8`, `length: u32` (little endian), payload, written
with a single `write_all`. A payload is at most 4 MiB (`MAX_FRAME_LEN`); a longer one,
or an unknown type byte, is an error. Control messages carry JSON (serde; the engine
already depends on `serde_json`); PCM carries an `i64` little-endian timestamp
(`CLOCK_MONOTONIC` µs, see "Timing") and then the raw samples. No new dependencies.
The code: the engine's `ipc` module (feature `shared`).

Both ends use blocking `std::os::unix::net::UnixStream`s and threads, not tokio: that
keeps the IPC away from GStreamer's streaming threads and the engine runtime, and it
needs no system C library (the Android sender path).

| Type | Direction | Message | Payload |
|---|---|---|---|
| 1 | sink → daemon | `Hello` | protocol version, pid, `log_id` |
| 2 | daemon → sink | `Welcome` | daemon version |
| 3 | sink → daemon | `Acquire` | `ServerOptions`, `StreamOptions` (as today); `listeners`: send `Listeners` (2026-12-02, absent = no) |
| 4 | daemon → sink | `Acquired` | bound port, control ports, the effective server options |
| 5 | daemon → sink | `Error` | the `EngineError` as text (and a kind, so the sink can map it) |
| 6 | sink → daemon | `Pcm` | `timestamp_usec: i64`, interleaved PCM |
| 7 | sink → daemon | `Properties` | `StreamProperties` |
| 8 | daemon → sink | `Command` | `StreamCommand` (`Stream.Control` from a controller) |
| 9 | media server → daemon | `OpenSession` | instead of `Acquire` (2026-12-02): stream, path, port, control port, and `url` (the item's URL, optional, 2026-12-03); the daemon starts a session helper (`docs/session-sender.md`) |
| 10 | daemon → media server | `SessionOpened` | stream, the helper's pid, `reused`; then the daemon closes the connection |
| 11 | daemon → sink | `Listeners` | `count`: connected clients in a group that plays the stream; sent when it changes, only if `Acquire` asked (2026-12-02) |
| | either | close | release |

**Threads.** The daemon runs one thread per connection. After `Acquired` it reads the
sender's frames, and a writer thread sends `Command`s and `Listeners`: they arrive on
the engine runtime and must not block there, so they go through a `std::sync::mpsc`
channel. The sender writes PCM and properties under a mutex, and a reader thread hands
`Command`s and `Listeners` to the stream's handlers. If the connection breaks while
sending, the sender connects once more (see "Lifetime").

- **Versioning:** `Hello` carries a protocol version; a mismatch is an error naming both
  versions. Additions that an older daemon refuses cleanly keep the version:
  `OpenSession` came with version 2 (an older daemon answers `Error` of kind
  `Protocol`, "expected Acquire"). This happens when an old daemon from a previous install still runs; it
  exits by itself after its last client, so retrying later works. A new frame that
  only a peer which asks for it gets keeps the version, too: `Listeners` is asked for
  with `Acquire.listeners`, which an older daemon ignores (serde skips unknown fields),
  and an older sink never sets, so it never gets a frame type it doesn't know.
- **Server-wide options** (`buffer-ms`, control ports, `snapweb-dir`, `mdns-name`) are
  set by the first acquirer of a port, as today. Across processes that is less
  obvious, so `Acquired` returns the effective options and the sink logs a warning when
  its own differ. Control settings the sink left open (e.g. the daemon's Snapweb on
  1780 for a sink without `http-port`) are no conflict and give no warning.
- **Errors keep their meaning:** a taken stream name, a taken port, a rejected codec
  reach the sink as the same `EngineError` kinds as in embedded mode, and become the
  same element errors.

### Stability: the media-server part is a contract (2026-12-05)

Media servers outside this repository (dms, for a pull request upstream) talk to the
daemon. The part they use is **stable since protocol version 2**:

- the socket `$XDG_RUNTIME_DIR/gst-snapcast/daemon.sock` and the framing above;
- `Hello` (1) → `Welcome` (2), then `OpenSession` (9) → `SessionOpened` (10) or
  `Error` (5), after which the daemon closes the connection;
- the JSON fields:

  | Frame | Fields |
  |---|---|
  | `Hello` | `version` (2), `pid`, `log_id` |
  | `Welcome` | `version`, `daemon_version` |
  | `OpenSession` | `stream`, `path` (a file path or a URI), `port`, `control_tcp_port`, `url` (optional) |
  | `SessionOpened` | `stream`, `pid`, `reused` |
  | `Error` | `kind` (`StreamTaken`, `StreamNotAdded`, `Bind`, `ServerGone`, `Busy`, `InvalidConfig`, `Version`, `Protocol`, `SessionFailed`), `message` |

**Rules for changes** (the user, 2026-12-05):
- **New fields are optional.** A reader ignores fields it doesn't know (serde does by
  default; dms's Go client too), and a new field has a default when it is absent
  (`#[serde(default)]`, as `url` has).
- **New frames only for a peer that asks** (as `Listeners`), or as a new first
  request that an older daemon refuses with `Error` of kind `Protocol` (as
  `OpenSession` was). Both keep the version.
- **Incompatible changes raise the version** (`PROTOCOL_VERSION`). Every media
  server built for the old one then gets `Error` of kind `Version`, so look for a
  compatible way first.
- New `Error` kinds: a reader treats an unknown kind as a plain error.

### The sender's part: a contract (stable since 2026-12-15)

The sender's part (`Acquire`, `Pcm`, …) became a stable contract, under the rules
above, **on its first use outside this repository** (decided by the user,
2026-12-15): MPD's `snapcast_daemon` output, in the MPD fork (`mpd/MPD`, branch
`aanno/snapcast-daemon`; `docs/claude/mpd-design.md`). What an outside sender needs:

| Frame | Fields |
|---|---|
| `Hello` → `Welcome` | as above |
| `Acquire` | `server`: `port`, `buffer_ms`, `mdns_name`, `control_tcp_port`, `control_http_port`, `snapweb_dir` (`null`: off or unset; the first acquirer of a port decides them); `stream`: `name`, `codec` (`pcm`, `flac`), `rate`, `bits`, `channels`, `log_id`; `listeners` (optional, default `false`); `mpd` (optional, since 2026-12-15: below) |
| `Acquired` | `port`, `control_tcp_port`, `control_http_port`, `server` (the options in effect) |
| `Error` | as above; then the daemon closes the connection |
| `Pcm` (binary) | `timestamp_usec` (`i64` LE), then interleaved PCM (below) |
| `Properties` | `title`, `artist` (list), `album`, `duration_secs`, `can_play`, `can_pause`, `can_go_next`, `can_go_previous`, `can_seek`, `playback` (`playing`, `paused`, `stopped`, `null`); optional: `position_secs`, `url`, and since 2026-12-15 `album_artist` (list), `track_number`, `art_url`, `loop_status` (`none`, `track`, `playlist`), `shuffle`, `volume` (0–100, the player's own volume, for every room on the stream), `mute` |
| `Command` (daemon → sender) | `command` (`play`, `pause`, `playPause`, `stop`, `next`, `previous`, `seek`, `setPosition`, … as the controller sent it; `setProperty` with `params` `{"property", "value"}` for a controller's `Stream.SetProperty`, since 2026-12-15), `params` (a JSON value, `null` if none; since 2026-12-15), `params_json` (**deprecated** 2026-12-15: the same as JSON text; still sent for older senders, goes away with the next version) |
| `Listeners` (daemon → sender) | `count`; only if `Acquire.listeners` was `true` |

Rules an outside sender can't guess:

- **One stream per connection:** `Hello`, then one `Acquire`; closing the connection
  releases the stream (see "Lifetime" for the linger time).
- **The clock:** `timestamp_usec` is `CLOCK_MONOTONIC` in µs on the daemon's host,
  the server time of the frame's first sample; clients play it one server buffer
  (`buffer_ms`) later (see "Timing"). So senders run on the same host.
- **PCM:** interleaved, signed integer, little endian, in the format of `Acquire`
  (`bits` 16: 2 bytes a sample, `bits` 32: 4 bytes), whole frames only, at most
  `MAX_FRAME_LEN` (4 MiB) a frame.
- **Pacing:** the sender paces itself, at most about 200 ms ahead of `now`
  (`snapsink`'s `MAX_AHEAD_USEC`); the daemon adds no buffer and blocks a sender
  that runs far ahead (see "Timing", backpressure).
- **Properties** are sent whole, when they change; the position only on a state
  change or a seek (controllers extrapolate it).
- **An MPD output** (`Acquire.mpd`, 2026-12-15): `address` (MPD's `MPD_HOST`
  form: `host`, `host:port`, `[v6]:port` or a local socket's path; port 6600 if
  none), `password` (optional), `output` (its `outputname`), `partition` (optional;
  default: the output's own, found with MPD's `streams` command, following
  `moveoutput`), `unheard_pause_secs` (optional; 0 or absent: never). The daemon is
  then the MPD client of that partition (the MPD bridge, `crates/gst-snapcast-daemon`,
  module `mpd`): `Stream.Control` and `Stream.SetProperty` become MPD commands, MPD's state becomes the
  stream's properties. The sender gets no `Command`s, and its `Properties` are
  ignored; it sends only audio. An `address` that doesn't parse is refused with
  `Error` of kind `InvalidConfig`; an unreachable MPD is retried (1 s doubling to
  30 s).
- **Starting the daemon:** connect to the socket; if nobody listens, start
  `gst-snapcast-daemon --log $XDG_RUNTIME_DIR/gst-snapcast/daemon.log` detached
  (`$GST_SNAPCAST_DAEMON` names another binary) and retry for up to 5 s. Concurrent
  starts are safe (see "Discovery, autospawn and the singleton").

## Timing

The engine's time base is `CLOCK_MONOTONIC` in µs (`now_usec`), and that clock is
system-wide: a timestamp taken in the sink's process means the same instant in the
daemon. So:

- `snapsink` computes the server timestamp exactly as today
  (`now_usec() + render_clock_time − clock.time()`), and the daemon passes it on
  unchanged. Arrival time at the daemon plays no role, so the extra hop adds no error.
- **Pacing** (`MAX_AHEAD_USEC`, 200 ms) stays in `snapsink`; the daemon adds no buffer
  of its own beyond its stream channel.
- **Backpressure:** the daemon reads a connection only as fast as its stream channel
  accepts frames, so a full channel fills the socket buffer and blocks the sink's
  write, as `blocking_send` blocks today. The write gets a bound (a send timeout, 2 s)
  and is interrupted by `unlock()` (flushing), as the rules require.
- **Cost:** a stream of 48 kHz, 16 bit, stereo is 192 kB/s, copied once through a
  socket. That is negligible; shared memory or lock-free rings would add complexity
  without a measurable gain here.
- **Check:** an aloop run with the sender in shared mode must give the same offsets as
  embedded, within the usual noise.
- **Caveat:** processes in different time namespaces (Linux `CLONE_NEWTIME`) see
  different `CLOCK_MONOTONIC` values. Desktop sandboxes don't use them today; if one
  does, shared mode is wrong for it and embedded mode is the fallback.

## The `mode` property of `snapsink`

| Value | Behaviour |
|---|---|
| `auto` (default) | Shared if the daemon can be reached or spawned; otherwise embedded, with a warning saying why. In builds without the `shared` feature (Android): embedded. |
| `shared` | Shared or an error. |
| `embedded` | Today's behaviour: the server in this process. |

`mode` is `.mutable_ready()`, like the other server options. `port=0` (ephemeral, for
tests) implies embedded, because an ephemeral port is never shared anyway.

An embedded sink and the daemon can collide on a port: whichever binds first wins, and
the other gets the usual "cannot listen on port" error.

## Logging

- The daemon installs its own `tracing` subscriber (it is a binary; the engine still
  never installs one). Level from `GST_SNAPCAST_DAEMON_LOG` (`error` … `trace`, default
  `info`; a level rather than a filter string, to avoid the regex dependency). Output:
  stderr when started by hand; `$XDG_RUNTIME_DIR/gst-snapcast/daemon.log` when
  autospawned (the sender passes `--log`; the daemon truncates it once it holds the lock).
- The sink side keeps logging through `gst-snapcast-common` into the GStreamer debug log
  (`snapcast-engine`), including the IPC client. What the server logs about a stream
  stays in the daemon log; errors that matter to a sink are sent to it (`Error`) and
  posted on its bus.
- `docs/architecture.md` gets the daemon in its thread and interface sections, and its
  environment variables in the table.

## Testing

- **Unit:** frame encoding and decoding; version mismatch; the lock-file singleton.
- **Engine integration** (no GStreamer): two acquisitions over IPC share a port and list
  both streams (JSON-RPC); a closed connection releases its stream; the daemon exits
  after the grace period; concurrent spawns give one daemon; a killed client process
  releases its stream.
- **Plugin integration:** two `gst-launch-1.0` processes with `snapsink mode=shared` on one
  port and a `snapsrc` receiving; Ctrl+C on the first one leaves the second playing.
- **Timing:** an aloop variant with the sender in shared mode (`make test-aloop`), compared
  with embedded.
- Tests use their own `XDG_RUNTIME_DIR` (a temp dir) and the daemon from
  `target/debug`, so they don't meet a user's running daemon and can run in parallel.

## Steps

1. ~~Protocol module and the daemon with `Hello`/`Acquire`/`Pcm`/close, started by hand;
   engine tests.~~ Done 2026-11-22: `gst_snapcast_engine::ipc` (feature `shared`),
   `crates/gst-snapcast-daemon` (`--socket PATH`). Tests: protocol unit tests; daemon
   integration tests (version, order, two senders on one port, release on close, and a
   marker that plays −14…−21 µs from its timestamp + buffer, through the daemon).
2. ~~Engine client backend and `acquire_stream` with a mode; `snapsink`'s `mode`.~~ Done
   2026-11-22: `ServerOptions::mode` (`Mode::{Auto, Shared, Embedded}`, engine default
   embedded), `StreamHandle` with an embedded and a shared backend, `ControlOptions`
   always present (served only with `control`, else a warning), `EngineError::Daemon`.
   `snapsink`: `mode` (default `auto`), read-only `active-mode`, features `shared`
   (default) and `control`; release 3.1 MB instead of 5.8 MB. `make release` builds each
   crate on its own (feature merging) and, until steps 3 and 5, `snapsink` with `control`.
   Without autospawn, `auto` falls back to embedded unless a daemon was started by hand
   (an info line, not a warning, when there is simply no daemon). Properties and
   commands came with step 4. Tested: two
   `gst-launch-1.0` processes on one port via the daemon binary; Ctrl+C on the first
   leaves the second and the control API running.
3. ~~Autospawn, singleton, grace period, reconnect after a daemon crash.~~ Done
   2026-11-22. Daemon: lock file `daemon.lock` next to the socket (std `File::try_lock`;
   a second daemon waits up to 2 s, then exits quietly), the socket is removed before
   the lock is released, `--grace-secs` / `GST_SNAPCAST_DAEMON_GRACE_SECS`, `--log`
   (truncated, after the lock is taken). Connections arriving while it exits are closed
   at once; the sender then tries once more, which spawns a new daemon. Engine:
   connect, else spawn (`GST_SNAPCAST_DAEMON` or `PATH`, `process_group(0)`, a thread
   reaps the child) and wait up to 2 s; one reconnect when a write fails (not on a write
   timeout). `auto` now logs a warning when it falls back (the binary is missing, …).
   No SIGPIPE: Rust's socket writes suppress it, so a C application such as
   `gst-launch-1.0` gets an error, not a signal (checked by hand). Tests: the real
   binary in `crates/gst-snapcast-daemon/tests/autospawn.rs` (four senders spawn one
   daemon, `kill -9` and reconnect, exit after the grace period). By hand: two
   `gst-launch-1.0` in mode `auto`, `kill -9` of the daemon, both reconnected and kept
   playing, the daemon exited 5 s after the last.
4. ~~`Properties` and `Command` (metadata and `Stream.Control` through the daemon).~~
   Done 2026-11-22: frames 7 (`Properties`: metadata, accepted commands, playback
   status) and 8 (`Command`); protocol version 2 (an old daemon from before answers with
   a clear version mismatch). Daemon: a writer thread per connection sends the commands,
   which arrive on the engine runtime and must not block there. Sender: a reader thread
   per connection calls the command handler; the last properties are sent again after
   a reconnect. Tests: daemon (properties in `Server.GetStatus`, `Stream.Control` back
   as `Command`), `snapsink` end to end (tags from `taginject` and `controls=next` shown
   through the daemon, the command as `snapcast-stream-control` on the bus), autospawn
   (the title survives `kill -9` of the daemon).
5. ~~Plugin and aloop tests; `make install`, `make doctor`, `scripts/listen.sh`, docs.~~
   Done 2026-11-22. `make test-aloop-shared` runs the aloop suite with the sender in the
   daemon (`ALOOP_SENDER_MODE=shared`, the daemon from `target/debug`, its own runtime
   directory `target/aloop-runtime`): all 10 tests pass with the same numbers as
   embedded (receivers +0.1…+0.9 ms from the server timeline, the pair within 0.7 ms,
   ±300 ppm drift followed; one daemon for the whole run, gone 5 s after it).
   `make install` puts the daemon into `BIN_DIR` (`~/.local/bin`, with a note if that is
   not on `PATH`) and builds the lean `snapsink` (`SNAPSINK_FEATURES=control` adds the
   control API for mode embedded); `install-system` uses `/usr/local/bin`. `make doctor`
   reports the daemon binary and whether one runs; `listen.sh` has `MODE` and, with
   `LOCAL=1`, uses the daemon from the tree.

Each step ends with `make check` green and a commit. No snapcast-rs change is expected.

## Alternatives considered

- **Leader election among the pipelines** (the first one hosts, the others connect):
  the server would die with the first pipeline. Rejected.
- **C++ snapserver with a pipe or TCP source:** loses the timestamps (the source is
  timed by arrival), so the timing work would not survive. Rejected.
- **systemd user service or socket activation:** rejected for now (autospawn only);
  socket activation could be added later without changing the protocol.
- **D-Bus:** no session bus on Android, more dependencies, no gain over a private Unix
  socket. Rejected.
- **Shared memory for PCM:** not needed at these data rates (see Timing).

### GStreamer as the transport (discussed 2026-11-22)

The project owner asked whether GStreamer itself, whose main domain is moving media,
should carry the audio from `snapsink` to the daemon instead of our socket protocol.
Three variants were discussed; all are possible, none makes the code simpler, so the
socket protocol stays. To be revisited if the daemon ever needs GStreamer for other
reasons (mixing, converting, processing audio).

**1. A GStreamer IPC element pair for the PCM.** Candidates, all in gst-plugins-bad
(not installed in the devcontainer, so taken from the documentation, not tested):

| Elements | Buffer timestamps |
|---|---|
| `shmsink` / `shmsrc` (shared memory) | lost: the receiver stamps buffers on arrival, which the timing design forbids |
| `unixfdsink` / `unixfdsrc` (GStreamer ≥ 1.24, memory passed as file descriptors) | kept, with caps and (serializable) metas |
| `gdppay` / `gdpdepay` over a pipe or socket | kept, with caps and events |

Against it:

- A GStreamer timestamp is relative to its own pipeline's base time and clock; the
  daemon's pipeline is another one, so it would need the sender's base time and latency
  to get back to an absolute time. Our frames carry an absolute `CLOCK_MONOTONIC` time,
  valid in every process of the host (measured through the daemon: −14…−21 µs).
- The control traffic remains: acquiring the stream, server options, errors (name in
  use, port taken), stream properties, and commands back to the sender. So each sender
  would need two connections that have to be paired and torn down together, instead of
  one.
- The daemon would need GStreamer (a pipeline per sender instead of a read loop), and
  `snapsink` a runtime dependency on gst-plugins-bad ≥ 1.24 that it does not have now.
- Little to gain: 192 kB/s per stereo stream, so zero-copy saves nothing measurable.

**2. Timestamps made in the daemon.** True: only the clients' agreement matters; a
constant offset at the server shifts all clients equally. But the daemon would have to
stamp by arrival (scheduling noise of several ms reaches the clients as uneven playout)
or by counting samples (drifts against a sender whose clock is a sound card, until it
jumps: the known weakness of the C++ snapserver's pipe sources). Handling that means
smoothing, drift estimation and resyncs in the daemon, while embedded mode still needs
`snapsink`'s own mapping (about 40 lines): two timing methods instead of one, and the
sender side (lip sync with video in the same pipeline, the latency query) would lose a
fixed, known delay.

**3. The Snapcast timestamp as per-buffer metadata, and no embedded mode.** Tags do not
fit (they are stream-level events, not per buffer); the right tool would be a
`GstReferenceTimestampMeta` (a timestamp in another clock domain, named by caps) that
`snapsink` attaches and the daemon reads, carried by `unixfdsink` if it serializes that
meta (to be checked; probably yes since 1.24). The timing design would survive. But the
control channel stays (see 1), so this adds a second transport next to the protocol
rather than replacing it; the daemon runs a GStreamer pipeline per sender; and users
need gst-plugins-bad ≥ 1.24. Dropping embedded mode is a separate question with a small
gain (the backend switch and the fallback, about 100 lines) and real costs: most tests
(loopback, lifecycle, aloop) use embedded mode on an ephemeral port, and Android needs it.

## Decisions (2026-11-22, with the project owner)

1. **Names:** crate and binary `gst-snapcast-daemon`, socket directory `gst-snapcast/`.
2. **`mode=auto`** is the default: shared, falling back to embedded with a warning.
   Since 2026-11-27 (DLNA PoC, the user) that warning is a GStreamer WARNING message
   on the bus (`gst-launch-1.0` prints it), not only a debug-log line: another
   process can't add a stream to that port afterwards. A socket path that is too
   long for a Unix socket (a long `XDG_RUNTIME_DIR`, limit 107 bytes on Linux) is a
   configuration error in every mode, with no fallback (`ipc::check_socket_path`;
   the daemon checks it too).
3. **Grace period** 5 s.
4. **Released streams** stay until the daemon exits.
5. **Daemon crash:** reconnect once (respawning the daemon), then an element error.

6. **Build features** of `snapsink`: lean by default, as proposed above.
