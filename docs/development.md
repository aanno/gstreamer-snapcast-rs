# Development

Building, testing and debugging this project. Agents: read `CLAUDE.md` first.
Installing for use: [install.md](install.md).

## Repository layout

```text
.
├── Cargo.toml                 # Cargo workspace (excludes snapcast-rs/ and rupnp/)
├── README*.md                 # overview and guides (GStreamer, DLNA, protocols)
├── scripts/                   # doctor.sh, listen.sh (used by the Makefile), host test/play helpers,
│                              #   xerj-host.sh (xerj search for Claude Code, on the host)
├── assets/audio/              # CC0 music for listening tests (see its README)
├── crates/                    # each with a README.md
│   ├── gst-snapcast-engine/   # GStreamer-free glue: tokio runtime, shared server/client lifecycle
│   ├── gst-snapcast-common/   # GStreamer-side code shared by both plugins (logging bridge)
│   ├── gst-snapcast-daemon/   # shared server for all pipelines of a user (no GStreamer)
│   ├── gst-snapcast-session/  # a media file as a Snapcast session (dms's session feeder)
│   ├── gst-plugin-snapsink/   # -> libgstsnapsink.so  (element: snapsink)
│   ├── gst-plugin-snapsrc/    # -> libgstsnapsrc.so   (element: snapsrc)
│   ├── dlna-relay/            # standalone DLNA relay (no GStreamer, no Snapcast)
│   ├── mpd-partition/         # a connection to one MPD partition (MIT OR Apache-2.0)
│   ├── mpd-stream-player/     # plays the stream an MPD output publishes (MIT OR Apache-2.0)
│   └── mpd-follower/          # a room that plays whenever an MPD partition plays
├── snapcast-rs/               # git submodule (fork of metaneutrons/snapcast-rs), own Cargo workspace
├── rupnp/                     # git submodule (fork of jakobhellermann/rupnp, UPnP), own Cargo workspace
├── dlna/                      # git submodules: the dms and gmrender-resurrect forks (DLNA)
├── mpd/                       # git submodules: classic MPD, rmpd and rmpc forks, mpd_client
├── reference/                 # read-only submodules, not fetched by default: C++ snapcast, snapweb
├── docs/
│   ├── architecture.md        # crates and their rules, threads, logging, interfaces
│   ├── install.md, development.md
│   ├── pipelines.md           # cookbook: your own pipelines with snapsink/snapsrc
│   ├── pipewire.md            # PipeWire desktops: sinks, several rooms, desktop audio
│   ├── testing*.md            # tests, host and devcontainer setup, gotchas
│   ├── shared-server.md       # the shared server daemon: design, IPC protocol
│   ├── session-sender.md      # gst-snapcast-session: line protocol, control path, future
│   ├── snapsrc-session-control.md # GStreamer conventions for multiroom sources (design)
│   ├── dlna*.md               # DLNA: design, protocol, relay, tests, controllers
│   ├── evaluation.md          # the prototype's evaluation (F1–F5), go
│   ├── upstream-prs.md, upstream/  # what we offered upstream, and the PR texts
│   ├── gstreamer-plugins/     # design discussion (background)
│   └── claude/memory*.md      # current state, decisions, limitations, plan; history
└── .devcontainer/             # VS Code devcontainer (Rust + GStreamer dev packages)
```

`snapcast-rs` stays a separate project. We depend on its library crates through path
dependencies declared once in the root `Cargo.toml`. Changes to snapcast-rs are
committed in the submodule, never mixed into commits of this repository, and are meant
to be upstreamed to [metaneutrons/snapcast-rs](https://github.com/metaneutrons/snapcast-rs).
The same holds for `rupnp/` and the DLNA forks under `dlna/`. What upstream has taken
so far: [upstream-prs.md](upstream-prs.md).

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
0.34.0), for interop testing only. `GST_PLUGIN_PATH` points to `target/debug`, so
freshly built plugins are found automatically.

The container has no speakers. It gets the host's `snd-aloop` loopback card for the
timing tests (`sudo modprobe snd-aloop` on the host first), and ALSA's default device
plays into it. Claude Code's configuration lives on a named volume, so it survives
rebuilds. Details and gotchas: [testing-devcontainer.md](testing-devcontainer.md).

### Without the devcontainer (e.g. on a Fedora desktop)

You need a Rust toolchain (>= 1.94.1) and the GStreamer development packages; the
package lists, the optional C++ Snapcast peers and `snd-aloop` are in
[testing-host.md](testing-host.md#setup). `make doctor` reports anything that is still
missing.

## Make targets

```sh
make setup     # once: git hooks here and in snapcast-rs (the devcontainer does it for you)
make build     # cargo build --workspace
make test      # cargo test --workspace
make clippy    # lints, warnings are errors
make fmt       # rustfmt check (make fmt-fix to apply)
make doc       # rustdoc, warnings are errors (cargo doc --open to browse)
make check     # all of the above (except build)
make inspect   # gst-inspect-1.0 the freshly built plugins
make dist      # release tarball for other machines (target/dist/, install.md)
make test-interop  # against the C++ snapclient/snapserver (not part of make check)
make test-aloop    # timing on the snd-aloop card: receiver offset, drift (not part of make check)
make test-aloop-shared  # the same with the sender in the shared server daemon
make test-endurance  # an hour on the snd-aloop card: dropouts, offsets, memory (F3)
make test-mdns     # mDNS discovery (needs multicast)
make dlna-build    # the DLNA forks (dms, gmediarender) into target/dlna (DLNA tests)
make doctor    # tools, elements, plugins and sound devices on this machine
make check-installed  # the plugins GStreamer loads, the daemon, session tool, dlna-relay and mpd-follower on PATH: older than the sources? (in doctor, dlna-build)
make           # lists the targets (it builds nothing)
```

Git hooks (`.githooks`, enabled by `make setup`): commit messages follow
[Conventional Commits](https://www.conventionalcommits.org/) (`feat(snapsrc): …`,
`fix(snapsink): …`, `build(deps): bump snapcast-rs (…)`), `cargo fmt --check` runs on
every commit, `make check` on every push (`SKIP_TESTS=1 git push` skips the tests,
`--no-verify` everything). The snapcast-rs submodule has its own hooks.

## Testing

[testing.md](testing.md) describes all tests, what they need and how to read the
results. Setup and gotchas with their solutions: [on the host](testing-host.md) and
[in the devcontainer](testing-devcontainer.md). DLNA tests: [dlna/dlna-tests.md](dlna/dlna-tests.md).

### Listening tests

`make listen-<command>` runs a sender or receivers on real speakers
([scripts/listen.sh](../scripts/listen.sh)). Before it runs anything, it prints each
command, ready to copy, with a note per element. It uses the installed plugins; add
`LOCAL=1` to use a fresh release build from this tree instead.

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

## Debugging

`gstreamer-snapcast-rs.code-workspace` contains CodeLLDB launch configurations that:

* run `gst-launch-1.0` with a test pipeline around `snapsink` / `snapsrc`, with the
  plugin loaded from `target/debug` (breakpoints in plugin code work), and
* debug each plugin's integration tests.

The debug log (`GST_DEBUG`, the categories, `GST_SNAPCAST_TRACING`):
[README-gstreamer.md](../README-gstreamer.md#troubleshooting) and
[architecture.md](architecture.md#logging).
