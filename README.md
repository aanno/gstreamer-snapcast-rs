# gstreamer-snapcast-rs

GStreamer plugins, written in Rust, that connect GStreamer pipelines to
[Snapcast](https://github.com/badaix/snapcast) synchronized multiroom audio.
The plugins embed the Snapcast server and client engines from
[snapcast-rs](https://github.com/metaneutrons/snapcast-rs), so no external
`snapserver`/`snapclient` process is needed.

| Element    | Plugin crate          | Base class    | Role                                                                  |
|------------|-----------------------|---------------|-----------------------------------------------------------------------|
| `snapsink` | `gst-plugin-snapsink` | `GstBaseSink` | Sender: submits raw PCM to a named stream of an embedded Snapcast server |
| `snapsrc`  | `gst-plugin-snapsrc`  | `GstPushSrc`  | Receiver: embedded Snapcast client that pushes synchronized PCM downstream |

```text
sender:    pipewiresrc ! audioconvert ! audioresample ! snapsink stream=desktop
                                                          │  (Snapcast TCP, port 1704)
receiver:  snapsrc host=sender ! audioconvert ! audioresample ! autoaudiosink
```

All `snapsink` elements of a user share one Snapcast server per port, also across
processes: the first one starts the shared server daemon `gst-snapcast-daemon`, which
ends 5 s after the last one (or, without the daemon, the server runs embedded in the
pipeline's process). Each element feeds one stream. Standard Snapcast clients (C++
`snapclient`, Snapdroid, ...) can connect to it, provided you use the PCM or FLAC codec.

### Why Snapcast as a GStreamer element?

Snapcast as a pipeline element: any GStreamer source becomes a multiroom stream, and any
sink a synchronized room, without FIFOs or extra daemons.

- **Sources:** desktop audio (`pipewiresrc`), files and web radio in any codec
  (`uridecodebin`), RTSP, WebRTC, a DLNA renderer.
- **Outputs:** PipeWire, PulseAudio, ALSA, Bluetooth via PipeWire, files, other streams.
- **Processing** in the same pipeline, per room or before sending: EQ, room correction,
  crossovers, resampling.
- **Applications that already use GStreamer** get multiroom with one element. Mopidy, for
  example, usually feeds Snapcast through a FIFO (`… ! filesink location=/tmp/snapfifo`)
  and a separate `snapserver`; here it is `… ! snapsink`.

When not to use it: a plain receiver (e.g. a Raspberry Pi on an amplifier) is simpler with
`snapclient`, and a ready multiroom server with sources, groups and persistence is
`snapserver`. Pros and cons, the comparison with snapcast-rs, licence (GPL-3.0) and
publishing: [docs/architecture.md](docs/architecture.md).

> **Status (2026-11-30): prototype evaluated with a go; shared server daemon done; DLNA
> proof of concept plays two rooms in sync.**
> `snapsink → server → snapsrc` works for `pcm` and `flac`, and interoperates with the C++
> Snapcast in both directions (`snapsink` → `snapclient`, `snapserver` → `snapsrc`;
> `make test-interop`). Measured on a loopback sound card, receivers play within about
> 1 ms of each other and of the server timeline, also on a drifting card, with the
> server embedded or in the daemon (`make test-aloop`, `make test-aloop-shared`), and
> for an hour without dropouts or growth (`make test-endurance`).
>
> - **Server:** pipelines of a user share one server per port through the daemon
>   `gst-snapcast-daemon` (started by the first `snapsink`, one per user, ends 5 s after
>   the last; reconnects after a crash); several streams per server; a released stream
>   is removed after 60 s (`--stream-linger-secs`); `mode=embedded` (and the fallback
>   without the daemon, which now warns) keeps the server in the pipeline's process.
> - **Control:** the Snapcast JSON-RPC API and Snapweb (`control-port`, `http-port`,
>   `snapweb-dir`; opt-in), track tags as stream metadata, Snapweb's player buttons as a
>   bus message (`controls`).
> - **Receiver:** `snapsrc` finds a sender via mDNS, reconnects after a server restart,
>   applies the server's volume and mute (with the C++ snapclient's volume curve), and
>   outputs silence (GAP buffers) on a continuous timeline while nothing is sent. It
>   plays `snapcast-tcp://host/stream?control=port` URIs (`playbin` picks it) and
>   follows and controls that stream as a shared session.
> - **DLNA/UPnP (proof of concept, `docs/dlna.md`):** forks of the media server dms and
>   the renderer gmrender-resurrect (submodules under `dlna/`). A renderer asks the
>   media server for a Snapcast session on the item's ordinary URL (HTTP content
>   negotiation, `docs/dlna-snapcast-protocol.md`), so control points such as
>   BubbleUPnP need no changes. Rooms that play the same item join one session, and
>   pause, seek and the end of the track act on all of them. dms (Go) has no
>   GStreamer in it: it opens each session on the daemon's socket, and the daemon
>   runs a helper per session, `gst-snapcast-session` (Rust, GStreamer with `snapsink`;
>   `docs/session-sender.md`: its line protocol with dms, and how it could be
>   replaced). On the host, two rooms played a whole album in
>   sync, each from its own control point (`docs/dlna-tests.md`, test 13, with
>   findings and designs for what's next). The desktop mixer shows each room's
>   title and artist (`snapsrc` sends them as tags), and a room on `pulsesink` has
>   one volume: the control point, Snapweb and pavucontrol show and set the same
>   (`snapsrc` `apply-volume`).
> - **A standalone DLNA relay (started 2026-12-05, a tool since 2026-12-12,
>   `docs/dlna-relay.md`):** `dlna-relay` watches any renderer as the master and
>   deduces the commands it was given (`observe`), and gives them to other renderers
>   (`run --follower …`, or `--all`). Tested in the devcontainer and on the host (two
>   rooms, BubbleUPnP). It follows gmrender's relay rules (idle rooms only, late join,
>   realignment) and finds renderers again (switched on later, restarted on another
>   port), and with Snapcast sessions leaves Pause and Seek to the session; host test 30
>   passed (2026-12-12; a master that isn't gmrender still to test). Installed and
>   shipped with the rest; an example systemd user unit is in the tarball.
> - **Install:** `make install`, or a tarball with `install.sh` (`make dist`).
>
> Limitations: S16LE/S32LE input only; no authentication on the control API; Snapweb's
> in-browser player is not supported; `snapsrc` wanders by ±1.5…3 ms in some runs;
> Android is not built yet; in the DLNA PoC a joined room doesn't follow to the next
> track by itself (designed, not built). On PipeWire desktops `pulsesink` is the
> recommended output (through pipewire-pulse; `pipewiresink` works too, with caveats: no titles and no volume of its own yet;
> the tags patch is merged upstream as PipeWire MR 3210, not yet released, and the volume
> patch is MR 3224; all upstream work: [docs/upstream-prs.md](docs/upstream-prs.md));
> PipeWire ideas:
> [docs/pipewire.md](docs/pipewire.md). State, decisions, known limitations
> and the plan:
> [docs/claude/memory.md](docs/claude/memory.md); architecture:
> [docs/architecture.md](docs/architecture.md); the shared server:
> [docs/shared-server.md](docs/shared-server.md); the evaluation of the prototype (F1–F5,
> an hour-long endurance run): [docs/evaluation.md](docs/evaluation.md).

### Element properties

| Element    | Property      | Default     | Meaning |
|------------|---------------|-------------|---------|
| `snapsink` | `stream`      | `default`   | Snapcast stream name |
|            | `port`        | `1704`      | Server port, shared by all snapsinks using it (`0` = ephemeral, always embedded) |
|            | `mode`        | `auto`      | Where the server runs: `shared` in the user's server daemon `gst-snapcast-daemon` (pipelines in several processes share one server; the first `snapsink` starts it, it exits 5 s after the last; needs `gst-snapcast-daemon` on `PATH` or `GST_SNAPCAST_DAEMON`), `embedded` in this process, `auto` shared if the daemon runs, else embedded |
|            | `codec`       | `pcm`       | `pcm` or `flac` |
|            | `buffer-ms`   | `1000`      | End-to-end buffer announced to clients |
|            | `mdns-name`   | `gst-snapsink` | Announce the server via mDNS (`_snapcast._tcp`) under this name; empty: don't (never for `port=0`) |
|            | `control-port` | `0` (off)  | Snapcast JSON-RPC control API over TCP (Snapcast uses 1705), for Snapdroid, Home Assistant, scripts. **No authentication** |
|            | `http-port`   | `0` (off)   | The same over HTTP and WebSocket (Snapcast uses 1780), plus `snapweb-dir`. **No authentication**. With `0`, the shared server daemon serves Snapweb on 1780 if `~/.local/share/snapweb` exists (`docs/shared-server.md`) |
|            | `controls`    | (none)      | Player commands the stream accepts (`play+pause+next+previous+seek`); Snapweb shows those buttons, and each press arrives as element message `snapcast-stream-control` (fields `stream`, `command`, `params`) for the application. Changeable while playing |
|            | `snapweb-dir` | (empty)     | Snapweb's files, served on `http-port` (`scripts/fetch-snapweb.sh` downloads them; Debian's package has only a placeholder) |
|            | `bound-port`  | (read-only) | Port actually listened on |
|            | listeners     |             | Element message `snapcast-stream-listeners` (fields `stream`, `listeners`): the number of connected clients in a group that plays the stream, at the start and whenever it changes. The application decides what to do with it: `gst-snapcast-session` pauses a session nobody has heard for 5 s (`--unheard-pause`, [docs/session-sender.md](docs/session-sender.md)) |
|            | `active-mode` | (read-only) | `shared` or `embedded` while a stream runs (what `auto` chose), else `auto` |
|            | `async`       | `true`      | (from GstBaseSink) Wait for the first buffer ("preroll") before the pipeline counts as PAUSED. Set `false` when the same pipeline also contains a `snapsrc` (see below) |
|            | `sync`        | `true`      | (from GstBaseSink) Render on the pipeline clock. With `false`, `snapsink` still paces non-live sources (files) to real time itself |
| `snapsrc`  | `host`/`port` | `127.0.0.1`/`1704` | Server to connect to; empty `host`: find one via mDNS (its port is used) |
|            | `mdns-name`   | (empty)     | With an empty `host`: only the server announced under this name |
|            | `client-name` | `gst-snapsrc` | Client software name reported to the server (Snapweb: "Client"); controllers show the host name until you rename the client there |
|            | `instance`    | `0` (auto)  | Tells several clients on one host apart (the server sees `<host-id>#<instance>`); `0` picks the lowest number no other snapsrc on this host uses |
|            | `latency-ms`  | `0`         | Extra local output latency to compensate |
|            | `host-id`     | (MAC address) | Unique client id towards the server, like snapclient's `--hostID`. Each host id counts its `instance` numbers on its own |
|            | `volume`/`mute` | (read-only) | The server's volume (0–100) and mute for this client, applied to the audio with the C++ snapclient's curve (`(10^v − 1) / 9`: 50 % ≈ −12 dB) |
|            | `apply-volume` | `true`     | Apply `volume`/`mute` to the samples. `false`: leave them alone, the application applies them itself (like snapclient's `--mixer none`; the gmrender fork puts them on the sink's stream volume, one volume per room) |
|            | `adjust-sink` | `true`      | Set `slave-method=resample` on the downstream audio sink (if at `skew`) |
|            | `stream`      | (empty)     | Join this stream via the control API: only this client (one grouped with others in Snapweb takes a group of its own first); empty: the server's choice |
|            | `display-name` | (empty)    | With `stream`: the name Snapweb shows for this client, set when joining if it has none on the server yet (a rename there stays). Several clients on one host: give each its own `host-id` too, so its id stays the same |
|            | `control-port` | `0` (port + 1) | The server's JSON-RPC port, used to join `stream` |
|            | URI           |             | `snapsrc` handles `snapcast-tcp://host[:port]/stream[?control=port]`, so `playbin uri=snapcast-tcp://…` picks it (DLNA PoC, `docs/dlna-snapcast-protocol.md`) |
|            | session       |             | With `stream`: element message `snapcast-session` (the stream followed, also after a controller moved the client's group to another one; its playback status, position, duration, `url`, …) and action signals `stream-control(command, params)` and `set-server-volume(percent, mute)` (module docs, "Sessions") |

`port`, `buffer-ms`, `mdns-name` and the control properties belong to the server, which
all snapsinks on one port share: the first snapsink to start sets them. With
`mdns-name`, the control ports are announced too (`_snapcast-ctrl._tcp`,
`_snapcast-http._tcp`). Track tags (title, artist, album, duration; a location tag as
`url`) become the stream's metadata, which Snapweb and other controllers show. The
number of the stream's listeners is posted as element message
`snapcast-stream-listeners` whenever it changes (dms's sessions pause when nobody
listens: "unheard sessions", [docs/session-sender.md](docs/session-sender.md)).

**`snapsink async=false`** is needed in one case: a sender and a receiver of the same
server in **one** pipeline (a demo or test; normally they run in separate processes,
usually on separate machines). With the default, nothing plays and Ctrl+C hangs: the
pipeline waits for every sink to receive its first buffer, but the receiver's sink only
gets data once `snapsink` plays. The same applies to any setup where another sink's
first buffer depends on `snapsink` playing. Details:
[docs/pipelines.md](docs/pipelines.md#preroll-and-async-false).

`snapsrc` outputs F32LE, timestamped so that the sound leaves the speaker at the
Snapcast play-out time (the pipeline latency is compensated). The audio sink follows the
pipeline clock with `slave-method=resample`, which `snapsrc` sets for you
(`adjust-sink`), so a drifting sound card stays on the Snapcast timeline.

Background and design discussion:
[docs/gstreamer-plugins/](docs/gstreamer-plugins/) (see `dlna-rs-gstreamer-2.md`
first).

## Repository layout

```text
.
├── Cargo.toml                 # Cargo workspace (excludes snapcast-rs/)
├── scripts/                   # doctor.sh, listen.sh (used by the Makefile), host test/play helpers,
│                              #   xerj-host.sh (xerj search for Claude Code, on the host)
├── assets/audio/              # CC0 music for listening tests (see its README)
├── crates/
│   ├── gst-snapcast-engine/   # GStreamer-free glue: tokio runtime, shared server/client lifecycle
│   ├── gst-snapcast-common/   # GStreamer-side code shared by both plugins (logging bridge)
│   ├── gst-snapcast-daemon/   # shared server for all pipelines of a user (no GStreamer)
│   ├── gst-snapcast-session/  # a media file as a Snapcast session: dms's session
│   │                          #   feeder (DLNA PoC, docs/session-sender.md)
│   ├── gst-plugin-snapsink/   # -> libgstsnapsink.so  (element: snapsink)
│   ├── gst-plugin-snapsrc/    # -> libgstsnapsrc.so   (element: snapsrc)
│   └── dlna-relay/            # standalone DLNA relay (docs/dlna-relay.md; no GStreamer, no Snapcast)
├── snapcast-rs/               # git submodule (fork of metaneutrons/snapcast-rs), own Cargo workspace
├── rupnp/                     # git submodule (fork of jakobhellermann/rupnp, UPnP), own Cargo workspace
├── reference/                 # read-only submodules, not fetched by default: C++ snapcast, snapweb
├── docs/
│   ├── architecture.md        # crates and their rules, threads, logging, interfaces
│   ├── pipelines.md           # cookbook: your own pipelines with snapsink/snapsrc
│   ├── testing*.md            # tests, host and devcontainer setup, gotchas
│   ├── gstreamer-plugins/     # design discussion (background)
│   ├── evaluation.md          # the prototype's evaluation (F1–F5), go
│   ├── shared-server.md       # design draft: one server per user across processes
│   ├── dlna*.md               # DLNA PoC: design, protocol, tests
│   ├── session-sender.md      # gst-snapcast-session: line protocol, control path, future
│   ├── snapsrc-session-control.md # GStreamer conventions for multiroom sources (design)
│   └── claude/memory*.md      # current state, decisions, limitations, plan; history
└── .devcontainer/             # VS Code devcontainer (Rust + GStreamer dev packages)
```

`snapcast-rs` stays a separate project. We depend on its library crates
(`snapcast-server`, `snapcast-client`, `snapcast-proto`) through path
dependencies declared once in the root `Cargo.toml`. Changes to snapcast-rs
are committed in the submodule, never mixed into commits of this repository,
and are meant to be upstreamed to
[metaneutrons/snapcast-rs](https://github.com/metaneutrons/snapcast-rs). What upstream has taken so far:
[docs/upstream-prs.md](docs/upstream-prs.md).

## Getting started

### Devcontainer (recommended)

1. Clone with submodules:
   `git clone --recurse-submodules git@github.com:aanno/gstreamer-snapcast-rs.git`
2. Open `gstreamer-snapcast-rs.code-workspace` in VS Code and choose
   **Reopen in Container**.

The container provides the Rust toolchain (pinned to stable via
`rust-toolchain.toml`), the GStreamer 1.26 development packages, `gst-launch-1.0`
and `gst-inspect-1.0`, rust-analyzer (checking with clippy) and CodeLLDB. It also
installs the reference C++ `snapserver`/`snapclient` (Debian's 0.31.0; upstream is at
0.34.0), for interop testing only.
`GST_PLUGIN_PATH` points to `target/debug`, so freshly built plugins are found
automatically.

The container has no speakers. It gets the host's `snd-aloop` loopback card for the
timing tests (`sudo modprobe snd-aloop` on the host first), and ALSA's default device
plays into it. Claude Code's configuration lives on a named volume, so it survives
rebuilds. Details and gotchas: [docs/testing-devcontainer.md](docs/testing-devcontainer.md).

### Without the devcontainer (e.g. on a Fedora desktop)

You need a Rust toolchain (>= 1.94.1) and the GStreamer development packages; the
package lists, the optional C++ Snapcast peers and `snd-aloop` are in
[docs/testing-host.md](docs/testing-host.md#setup). `make doctor` reports anything that
is still missing.

### Install

```sh
make install            # release build: plugins into ~/.local/share/gstreamer-1.0/plugins,
                        #   the shared server daemon into ~/.local/bin (no root)
make uninstall
make release && sudo make install-system    # or system-wide (GStreamer's own plugins dir,
sudo make uninstall-system                  #   the daemon into /usr/local/bin)
```

`snapsink` starts the daemon `gst-snapcast-daemon` from `PATH` (Fedora has
`~/.local/bin` on it; elsewhere set `GST_SNAPCAST_DAEMON` to its path). Without it,
`snapsink` runs its server embedded, as before, and says so in a warning. Design:
[docs/shared-server.md](docs/shared-server.md).

#### A tarball for machines without the source

```sh
make dist      # target/dist/gstreamer-snapcast-rs-<version>-<commit>-linux-<arch>.tar.gz
```

The tarball holds the release plugins, the daemon, `install.sh`, `fetch-snapweb.sh`, a
short `README.txt`, the `LICENSE` and a `BUILD-INFO` (commit, glibc, GStreamer version).
On the target machine:

```sh
tar xzf gstreamer-snapcast-rs-*.tar.gz && cd gstreamer-snapcast-rs-*/
./install.sh                    # for the current user: the same places as make install
sudo ./install.sh --system      # or system-wide: GStreamer's plugins dir, /usr/local/bin
./install.sh --uninstall        # (add --system for a system install)
```

It needs GStreamer 1.22 or newer with gst-plugins-base, the same CPU architecture, and a
glibc at least as new as the build machine's (the devcontainer: Debian trixie, glibc
2.41; Fedora 45 is newer). `PLUGIN_DIR` and `BIN_DIR` override the directories.

### Paths

Everything the plugins and the daemon install, create or read, per user unless noted.
`$XDG_RUNTIME_DIR` is normally `/run/user/<uid>` (private to the user, emptied at logout).

| What | Path | Notes |
|------|------|-------|
| Plugins, per user | `~/.local/share/gstreamer-1.0/plugins/libgstsnapsink.so`, `libgstsnapsrc.so` | `make install`, `./install.sh`; GStreamer scans it for this user only |
| Plugins, system-wide | GStreamer's plugins dir (`pkg-config --variable=pluginsdir gstreamer-1.0`: Fedora `/usr/lib64/gstreamer-1.0`, Debian `/usr/lib/<triplet>/gstreamer-1.0`) | `make install-system`, `./install.sh --system` |
| Plugins, development | `target/debug` | via `GST_PLUGIN_PATH` (the devcontainer sets it); takes precedence |
| Daemon binary | `~/.local/bin/gst-snapcast-daemon` (system: `/usr/local/bin`) | `snapsink` starts it from `PATH`, or from `GST_SNAPCAST_DAEMON` |
| Daemon socket (Unix stream socket) | `$XDG_RUNTIME_DIR/gst-snapcast/daemon.sock` | `snapsink` ↔ daemon; removed when the daemon exits |
| Daemon lock | `$XDG_RUNTIME_DIR/gst-snapcast/daemon.lock` | held while a daemon runs (one per user); the empty file stays |
| Daemon log | `$XDG_RUNTIME_DIR/gst-snapcast/daemon.log` | when started by `snapsink`; truncated at each start. Started by hand: stderr. Level: `GST_SNAPCAST_DAEMON_LOG` |
| `snapsrc` instance locks | `$XDG_RUNTIME_DIR/gst-snapcast-engine/instance-<n>.lock` | one per running `snapsrc` (its client instance number); temp dir without `XDG_RUNTIME_DIR` |
| Snapweb (web UI) files | `~/.local/share/snapweb` | default of `scripts/fetch-snapweb.sh`; give it to `snapsink snapweb-dir=` |
| GStreamer's plugin cache | `~/.cache/gstreamer-1.0/registry.<arch>.bin` | GStreamer's own; delete it if a new plugin build is not picked up |
| Release tarballs | `target/dist/` | `make dist` |
| Test output | `target/endurance-<time>.csv`, `target/aloop-runtime/` | `make test-endurance`; `make test-aloop-shared` (its daemon log) |

Network ports, on all interfaces: `1704` Snapcast stream (`port`), `1705` JSON-RPC over
TCP (`control-port`, off by default), `1780` HTTP/WebSocket and Snapweb (`http-port`, off
by default). The control ports have no authentication.

`make doctor` shows which `snapsink`/`snapsrc` files GStreamer actually loads. Note that
`GST_PLUGIN_PATH` (set in the devcontainer) takes precedence over installed copies.

### Build features

Each crate enables what it needs in `gst-snapcast-engine`, which in turn picks the
snapcast-rs crates (their features:
[snapcast-rs/README.md](snapcast-rs/README.md#build-features)).

| Crate | Features | Uses | snapcast-rs underneath |
|-------|----------|------|------------------------|
| `gst-plugin-snapsink` | `shared` (default): feed the shared server daemon; `control`: the control API in mode `embedded` | engine `server` (+ `shared`, `control`) | `snapcast-server` (default features: encodes PCM and FLAC; `opus`/`vorbis` are off, they would need libopus/libvorbis); with `control`: `snapcast-control` (default `http`: JSON-RPC over TCP and HTTP/WebSocket, Snapweb's files) |
| `gst-plugin-snapsrc` | none | engine `client` | `snapcast-client` without default features (decodes PCM, FLAC, Opus and Vorbis, all pure Rust) |
| `gst-snapcast-daemon` | none | engine `server` + `control` + `shared` | `snapcast-server`, `snapcast-control` |
| `gst-snapcast-engine` | `server`, `control` (implies `server`), `shared` (the daemon's protocol; implies `server`, Unix), `client`; none by default | as above, plus `mdns-sd` for mDNS (pure Rust) |

**`snapsink` without `control`** is smaller (release, 2026-11-22: 3.1 MB instead of
4.9 MB; 127 instead of 174 crates including GStreamer's), because the HTTP stack is left
out. The JWT authentication of `snapcast-control` is an optional feature (`auth`, off) in
our fork, so neither `snapsink` nor the daemon contains its crypto crates (before that:
5.8 MB and 239 crates with `control`). In mode `shared` the control API runs
in the daemon, so it is still available. `make install` builds this lean `snapsink`;
`make install SNAPSINK_FEATURES=control` adds the control API for mode `embedded`. For
Android: `--no-default-features` (no daemon), plus `control` if wanted.

No feature adds a C library beyond GStreamer itself. Features that would break
interoperability with the C++ Snapcast (`f32lz4`, `encryption`, `custom-protocol`) are not
enabled. The control API can be switched off at runtime (`control-port=0`, `http-port=0`,
the defaults).

## Development

```sh
make setup     # once: git hooks here and in snapcast-rs (the devcontainer does it for you)
make build     # cargo build --workspace
make test      # cargo test --workspace
make clippy    # lints, warnings are errors
make fmt       # rustfmt check (make fmt-fix to apply)
make doc       # rustdoc, warnings are errors (cargo doc --open to browse)
make check     # all of the above (except build)
make inspect   # gst-inspect-1.0 the freshly built plugins
make dist      # release tarball for other machines (target/dist/, see Install)
make test-interop  # against the C++ snapclient/snapserver (not part of make check)
make test-aloop    # timing on the snd-aloop card: receiver offset, drift (not part of make check)
make test-aloop-shared  # the same with the sender in the shared server daemon
make test-endurance  # an hour on the snd-aloop card: dropouts, offsets, memory (F3)
make doctor    # tools, elements, plugins and sound devices on this machine
```

Git hooks (`.githooks`, enabled by `make setup`): commit messages follow
[Conventional Commits](https://www.conventionalcommits.org/) (`feat(snapsrc): …`,
`fix(snapsink): …`, `build(deps): bump snapcast-rs (…)`), `cargo fmt --check` runs on
every commit, `make check` on every push (`SKIP_TESTS=1 git push` skips the tests,
`--no-verify` everything). The snapcast-rs submodule has its own hooks.

### Testing

[docs/testing.md](docs/testing.md) describes all tests, what they need and how to read the
results. Setup, listening tests (`make listen-*`) and gotchas with their solutions:
[on the host](docs/testing-host.md) and [in the devcontainer](docs/testing-devcontainer.md).

### Trying the elements

From the command line:

```sh
export GST_PLUGIN_PATH=$PWD/target/debug     # already set in the devcontainer
gst-inspect-1.0 snapsink

# terminal 1: sender
gst-launch-1.0 audiotestsrc is-live=true ! audio/x-raw,format=S16LE,rate=48000,channels=2 \
    ! snapsink buffer-ms=500
# terminal 2: receiver (or any Snapcast client, e.g. `snapclient -h 127.0.0.1`)
gst-launch-1.0 snapsrc ! audioconvert ! audioresample ! autoaudiosink
```

More recipes (desktop audio, files, several streams, devices, EQ, recording) and an
introduction to `gst-launch-1.0`: [docs/pipelines.md](docs/pipelines.md).
### Listening tests

`make listen-<command>` runs a sender or receivers on real speakers
([scripts/listen.sh](scripts/listen.sh)). Before it runs anything, it prints each command, ready
to copy, with a note per element. It uses the installed plugins; add `LOCAL=1` to use a fresh
release build from this tree instead.

| Command | What it runs |
|---|---|
| `make listen-send` | sender: `SRC ! snapsink` |
| `make listen-recv` | receiver: `snapsrc ! SINK` |
| `make listen-cpp-client` | receiver: the C++ `snapclient` |
| `make listen-cpp-server` | sender: the C++ `snapserver`, fed by `SRC` through a pipe |
| `make listen-pair` | `recv` and `cpp-client` together (needs a running sender) |
| `make listen-all` | `send`, `recv` and `cpp-client` on this machine |
| `make listen-show WHAT=send` | prints the commands and notes, runs nothing (`WHAT` defaults to `all`) |

Variables go on the command line, e.g. `make listen-send SRC=sine` or
`SRC=sine make listen-send`:

| Variable | Default | Meaning | Example |
|---|---|---|---|
| `SRC` | `ticks` | What the sender plays: `ticks` (a click every second; in sync, several receivers sound like one click), `sine` (440 Hz), `desktop` (what the desktop plays, via PipeWire), `mic`, or `file:<path>` (any format GStreamer decodes) | `SRC=file:assets/audio/freejazz_medley.flac` (CC0, in this repo), `SRC="file:$HOME/Music/My Song.flac"` |
| `STREAM` | `default` | The stream's name, shown in Snapweb and other controllers. A name, not the audio: that's `SRC` | `STREAM=Kitchen` |
| `PORT` | `1704` | Stream port of the server (sender) or the one to connect to (receiver) | `PORT=1804` |
| `HOST` | `127.0.0.1` | Server the receivers connect to; empty finds one via mDNS | `HOST=192.168.1.10`, `HOST=` |
| `MODE` | `auto` | Where `snapsink`'s server runs: `auto` (shared daemon, else embedded), `shared`, `embedded` | `MODE=embedded` |
| `CODEC` | `pcm` | Stream codec: `pcm` or `flac` | `CODEC=flac` |
| `BUFFER_MS` | `1000` | End-to-end buffer: how far ahead of play-out the audio is sent | `BUFFER_MS=500` |
| `LATENCY_MS` | `0` | Extra output latency of the receivers (e.g. a Bluetooth speaker) | `LATENCY_MS=150` |
| `CONTROL` | `0` | `1`: the sender also serves JSON-RPC on 1705 and Snapweb on http://<host>:1780/ | `CONTROL=1` |
| `SNAPWEB_DIR` | `~/.local/share/snapweb` | Snapweb's files for `CONTROL=1` (get them with `scripts/fetch-snapweb.sh`) | `SNAPWEB_DIR=/opt/snapweb` |
| `SINK` | `pulsesink` if a PulseAudio server answers (e.g. pipewire-pulse; not in a container), else `autoaudiosink` | GStreamer sink of `listen-recv` | `SINK="pulsesink device=<name>"`, `SINK=pipewiresink` |
| `SOUNDCARD` | `default` | ALSA device of the C++ `snapclient` | `SOUNDCARD=hw:Loopback,0,1` |
| `SNAPCLIENT`, `SNAPSERVER` | from `PATH` | The C++ binaries | `SNAPCLIENT=/opt/snapcast/bin/snapclient` |
| `QUIET` | `0` | `1`: print the commands without the notes | `QUIET=1` |
| `LOCAL` | unset | `1`: use a fresh release build from this tree, not the installed plugins | `LOCAL=1` |
| `GST_DEBUG` | unset | GStreamer debug log | `GST_DEBUG=snapsink:5,snapcast*:4` |

For example, play a file with Snapweb on the sender, and listen on another machine:

```sh
make listen-send CONTROL=1 STREAM=Music SRC="file:$HOME/Music/My Song.flac"
make listen-recv HOST=192.168.1.10        # on the receiver machine
```

### Sender and receivers on different machines

That's the normal multiroom setup, and it works as is: `snapsink`'s server listens on all
interfaces (`0.0.0.0`, port `1704` by default). Install the plugins on each machine
(`make install`), then:

```sh
# sender machine, e.g. 192.168.1.10: play something into snapsink
gst-launch-1.0 audiotestsrc is-live=true ! audio/x-raw,format=S16LE,rate=48000,channels=2 \
    ! snapsink

# each receiver machine: name the sender ...
gst-launch-1.0 snapsrc host=192.168.1.10 ! audioconvert ! audioresample ! autoaudiosink
# ... or let mDNS find it (empty host; add mdns-name=... if there are several servers).
# The quotes must reach gst-launch, hence the single quotes around them.
gst-launch-1.0 snapsrc 'host=""' ! audioconvert ! audioresample ! autoaudiosink
# ... or use any Snapcast client, e.g. the C++ one
snapclient -h 192.168.1.10
```

With the listening scripts: `make listen-send` on the sender, `make listen-recv HOST=192.168.1.10`
(or `HOST=` for mDNS) on each receiver.

Things to know:

- **Firewall on the sender:** open the stream port for TCP, and mDNS if receivers should find
  it by themselves. Fedora: `sudo firewall-cmd --add-port=1704/tcp --add-service=mdns`
  (add `--permanent` to keep it).
- **Synchronization** works across machines: every receiver plays each chunk at the sender's
  server time + `buffer-ms`, using Snapcast's own time sync. No NTP or PTP setup is needed.
- **`buffer-ms`** (on `snapsink`, default 1000) must cover the network: over Wi-Fi keep
  ~1000 ms or more, on a wired LAN a few hundred ms are usually enough.
- **Several receivers on one machine** (e.g. line-out and a Bluetooth speaker) are fine:
  each `snapsrc` gets its own instance number automatically.
- **`latency-ms`** on `snapsrc` compensates an output device's own delay (e.g. a Bluetooth
  speaker), so that it stays in sync with the others.

More in [docs/testing-host.md](docs/testing-host.md) (mDNS, several receivers, gotchas).

### Several receivers on one machine, each on its own output (PipeWire)

Give each receiver its output by name. On PipeWire, `wpctl status -n` and
`pactl list short sinks` show the same names. `pulsesink` (through pipewire-pulse) is the
recommended sink on a PipeWire desktop:

```sh
gst-launch-1.0 snapsrc ! audioconvert ! audioresample \
    ! pulsesink device=alsa_output.usb-…analog-stereo client-name="kitchen"
# or: ! pipewiresink target-object=alsa_output.usb-…analog-stereo client-name="kitchen"
```

Why `pulsesink` (2026-11-29; details in [docs/pipewire.md](docs/pipewire.md), section 2):
it shows the track's title and artist in pavucontrol (`pipewiresink` ignores tags); when
PipeWire refuses a format change, pipewire-pulse absorbs it, while `pipewiresink` loses its
link and the application has to restart; and `snapsrc`'s `adjust-sink` gives it
`slave-method=resample` (measured), while `pipewiresink` stays at `none` (not measured).
`pipewiresink` works otherwise (clean stops, own outputs, two rooms in sync by ear).

The DLNA renderer does the same per room (`--gstout-audiopipe 'pulsesink device=… client-name="room 1"'`,
[docs/dlna-tests.md](docs/dlna-tests.md), test 13). Verified on the host by ear: two rooms on
different hardware stayed in sync over 10 tracks, with either sink (2026-11-28); not yet
measured.

**On a desktop with WirePlumber (Fedora, Ubuntu, …), this is important:** WirePlumber may send
the receiver somewhere else, whatever device it asks for. The cause is the setting
`node.stream.restore-target`, and for receivers with a fixed output it should be off:

```sh
wpctl settings --save node.stream.restore-target false
```

What its two values do:

- **`true` (WirePlumber's default): remember outputs picked by hand.** When you move an
  application's stream to another output (pwvucontrol, pavucontrol, `pactl move-sink-input`),
  WirePlumber saves that output under the application's name. Every later stream with that name
  goes there, **even if it asks for another device**. Useful for applications that can't name
  an output. Bad for receivers: a single earlier move silently beats the `device=` on the
  command line. With a renderer like gmrender, which opens a new stream for every track, the
  old output comes back at every track. Seen on the host: two rooms, each started with its own
  device, played swapped.
- **`false`: the stream decides.** A stream that names a device gets that device; one that
  doesn't gets the default output. A move by hand still works, but only for the stream that is
  playing; the next one isn't moved. Volumes are still remembered (that's
  `node.stream.restore-props`).

The setting applies to every application on the desktop: an application you used to move by
hand (say, a browser to the headphones) now starts on the default again. Without `--save` it
lasts until WirePlumber restarts; `wpctl settings --delete node.stream.restore-target` goes back
to the default. The saved outputs are in `~/.local/state/wireplumber/stream-properties`.

**Check where a receiver really plays** with `pactl list short sink-inputs` (2nd column: the
sink's number), `pw-link -l`, or pavucontrol. Not with pwvucontrol: it shows such a stream as
"Default (…)" even when it plays on another output (seen with pwvucontrol on Fedora 45,
2026-11-28).

### Debugging

`gstreamer-snapcast-rs.code-workspace` contains CodeLLDB launch
configurations that:

* run `gst-launch-1.0` with a test pipeline around `snapsink` / `snapsrc`, with
  the plugin loaded from `target/debug` (breakpoints in plugin code work), and
* debug each plugin's integration tests.

`GST_DEBUG=snapsink:6` (or `snapsrc:6`) enables the elements' debug logs.
The logs of snapcast-rs and of the engine are in the GStreamer debug log too, in the
categories `snapcast-client`, `snapcast-server`, `snapcast-engine`, `snapcast-mdns` and
`snapcast-deps`, tagged with the element (`<snapsrc0>`) or the shared server
(`<snapserver:1704>`):

```sh
GST_DEBUG=snapsrc:5,snapcast*:5 gst-launch-1.0 snapsrc ! autoaudiosink
```

`GST_SNAPCAST_TRACING=0` turns that bridge off. Details:
[docs/architecture.md](docs/architecture.md#logging).

## License

GPL-3.0-only, the same license as snapcast-rs. See [LICENSE](LICENSE).
The protocol specification [docs/dlna-snapcast-protocol.md](docs/dlna-snapcast-protocol.md)
is the exception: it is licensed under CC BY 4.0 (attribution required when the
text is copied or adapted), so that anyone may implement it, also in closed-source
software.

GStreamer reports the plugins' license as `GPL`, because it only accepts a
fixed set of license names.
