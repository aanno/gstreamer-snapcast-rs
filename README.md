# gstreamer-snapcast-rs

Synchronized multiroom audio with [Snapcast](https://github.com/badaix/snapcast), easy
and with little configuration: from GStreamer apps, and from DLNA/UPnP AV media
servers, renderers and control points, and from MPD. Built on the Snapcast engines of
[snapcast-rs](https://github.com/metaneutrons/snapcast-rs), in Rust; no separate
`snapserver` or `snapclient` needed, and the C++ Snapcast, its clients and Snapweb
work with it. Other protocols can be added from the same building blocks.

## Pick your way in

| You … | Read |
|---|---|
| use GStreamer apps, or write one, and want them to play in several rooms | [README-gstreamer.md](README-gstreamer.md) |
| use DLNA: a media server, renderers, a control point such as BubbleUPnP | [README-dlna.md](README-dlna.md) |
| use MPD and want its music in several rooms | [README-mpd.md](README-mpd.md) |
| want to bring Snapcast to another protocol, media server or app | [README-protocols.md](README-protocols.md) |

## Highlights

- **Multiroom in one element:** `… ! snapsink` sends any GStreamer source to every room;
  `snapsrc ! …` makes any sink a room in sync. ([README-gstreamer.md](README-gstreamer.md))
- **One server per user, started for you:** all pipelines share it, it ends when the
  last one does, and it serves Snapweb. ([gst-snapcast-daemon](crates/gst-snapcast-daemon/README.md))
- **DLNA rooms in sync to about a millisecond,** controlled from ordinary control
  points: renderers ask the media server for a Snapcast session on the item's usual
  URL, so control points need no changes. ([README-dlna.md](README-dlna.md))
- **`dlna-relay`:** every DLNA renderer plays what one of them plays. Any renderer, no
  configuration beyond naming the master; renderers that come and go are found again.
  ([crates/dlna-relay](crates/dlna-relay/README.md))
- **MPD in every room:** an MPD output feeds the shared server, Snapcast controllers
  control MPD, and `mpd-follower` makes a machine a room that plays whenever MPD
  plays. Needs our MPD fork for now. ([README-mpd.md](README-mpd.md))
- **Media servers without GStreamer** (dms is Go) open sessions on a small, stable socket
  protocol. ([README-protocols.md](README-protocols.md))

## What works today

| Area | State | Where |
|---|---|---|
| Sender `snapsink`, receiver `snapsrc` | works; PCM and FLAC; interoperates with the C++ Snapcast both ways; within ~1 ms of the server timeline, an hour without dropouts | [README-gstreamer.md](README-gstreamer.md), [docs/evaluation.md](docs/evaluation.md) |
| Shared server daemon | works: autospawned, one per user, crash reconnect, Snapweb, JSON-RPC | [crates/gst-snapcast-daemon](crates/gst-snapcast-daemon/README.md) |
| DLNA with Snapcast sessions | proof of concept with our dms and gmrender forks; two rooms in sync on real hardware; upstream pull requests open | [README-dlna.md](README-dlna.md) |
| `dlna-relay` | a tool, installed and shipped; tested with gmrender as the master | [crates/dlna-relay](crates/dlna-relay/README.md) |
| Multiroom conventions for GStreamer players | works (host test with two rooms, 2026-12-14): Pause, Play and Seek on the group, position, duration, shared controls, a moved room, the room's identity and its volume | [docs/snapsrc-session-control.md](docs/snapsrc-session-control.md) |
| MPD | proof of concept, tried by hand with our MPD and rmpc forks: MPD publishes its streams (RFC to MPD drafted); `mpd-follower` and our rmpc fork (local playback) play them, Snapcast in sync or httpd; an MPD output feeds the shared server, and Snapcast controllers play, pause, seek, skip and set volume, shuffle and repeat in MPD | [README-mpd.md](README-mpd.md), [docs/claude/mpd-design.md](docs/claude/mpd-design.md) |
| `mpd-follower` | a tool, installed and shipped; tried by hand with our MPD fork (Snapcast in sync, httpd) | [crates/mpd-follower](crates/mpd-follower/README.md) |
| Android (sender) | planned, not built | [docs/architecture.md](docs/architecture.md) |

Main limitations: S16LE/S32LE input only; no authentication on the control API;
Snapweb's in-browser player is not supported; `snapsrc` wanders by ±1.5…3 ms in some
runs. The current state, decisions and plan: [docs/claude/memory.md](docs/claude/memory.md);
what went upstream: [docs/upstream-prs.md](docs/upstream-prs.md).

## Install

```sh
git clone --recurse-submodules git@github.com:aanno/gstreamer-snapcast-rs.git
cd gstreamer-snapcast-rs && make install     # for this user, no root
make dist                                    # or a tarball with install.sh for other machines
```

Requirements, system-wide installs, paths and ports: [docs/install.md](docs/install.md).

## Which crate do I need

| Crate | What it is | Who needs it |
|---|---|---|
| [gst-plugin-snapsink](crates/gst-plugin-snapsink/README.md) | the `snapsink` element: sender | GStreamer apps that send |
| [gst-plugin-snapsrc](crates/gst-plugin-snapsrc/README.md) | the `snapsrc` element: receiver, plays `snapcast-tcp://` | GStreamer players, DLNA renderers |
| [gst-snapcast-daemon](crates/gst-snapcast-daemon/README.md) | the shared Snapcast server of a user | everyone who uses `snapsink` (started for you); media servers |
| [gst-snapcast-session](crates/gst-snapcast-session/README.md) | a media file as a Snapcast session | nobody directly: the daemon runs it for media servers |
| [dlna-relay](crates/dlna-relay/README.md) | DLNA renderers that follow a master renderer | DLNA users with several renderers |
| [mpd-follower](crates/mpd-follower/README.md) | a room that plays whenever an MPD partition plays | MPD users |
| [mpd-stream-player](crates/mpd-stream-player/README.md) | the player behind it, for MPD clients (MIT OR Apache-2.0) | MPD client authors |
| [mpd-partition](crates/mpd-partition/README.md) | a connection to one MPD partition, shared by the follower and the daemon (MIT OR Apache-2.0) | contributors, MPD tool authors |
| [gst-snapcast-engine](crates/gst-snapcast-engine/README.md) | the glue around snapcast-rs, without GStreamer | contributors |
| [gst-snapcast-common](crates/gst-snapcast-common/README.md) | GStreamer code shared by the plugins | contributors |

## Documentation map

- **Guides:** `README-gstreamer.md`, `README-dlna.md`, `README-mpd.md`, `README-protocols.md`.
- **Reference:** each crate's `README.md`; `gst-inspect-1.0 snapsink` / `snapsrc`.
- **Using it:** [install](docs/install.md), [your own pipelines](docs/pipelines.md),
  [PipeWire desktops](docs/pipewire.md).
- **Design and protocols:** [architecture](docs/architecture.md),
  [shared server](docs/shared-server.md), [sessions](docs/session-sender.md),
  [DLNA design](docs/dlna/dlna-design.md), [the DLNA session protocol](docs/dlna/dlna-snapcast-protocol.md),
  [dlna-relay inside](docs/dlna/dlna-relay.md), [multiroom conventions](docs/snapsrc-session-control.md).
- **Development:** [building and debugging](docs/development.md), [tests](docs/testing.md)
  ([host](docs/testing-host.md), [devcontainer](docs/testing-devcontainer.md),
  [DLNA](docs/dlna/dlna-tests.md)), [upstream contributions](docs/upstream-prs.md),
  [state and plan](docs/claude/memory.md); agents: [CLAUDE.md](CLAUDE.md).

## License

GPL-3.0-only, the same license as snapcast-rs. See [LICENSE](LICENSE).
There are two exceptions:

- The protocol specification [docs/dlna/dlna-snapcast-protocol.md](docs/dlna/dlna-snapcast-protocol.md)
  is licensed under CC BY 4.0 (attribution required when the text is copied or
  adapted), so that anyone may implement it, also in closed-source software.
- `mpd-stream-player`, `mpd-follower` and `mpd-partition` are MIT OR Apache-2.0, so
  that MPD clients can use them under their own licences.

GStreamer reports the plugins' license as `GPL`, because it only accepts a fixed set of
license names.
