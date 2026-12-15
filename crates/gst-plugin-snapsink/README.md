# gst-plugin-snapsink: the `snapsink` element

A GStreamer sink (`GstBaseSink`) that sends PCM into a named stream of a Snapcast
server. Any GStreamer source becomes a multiroom stream; standard Snapcast clients
(C++ `snapclient`, Snapdroid, `snapsrc`, …) play it, provided the codec is `pcm` or
`flac`.

```sh
gst-launch-1.0 uridecodebin uri=file:///music/song.flac ! audioconvert ! audioresample ! snapsink stream=music
```

**Who needs it:** anyone who sends audio from a GStreamer pipeline or app into
Snapcast. Guide: [README-gstreamer.md](../../README-gstreamer.md); pipelines:
[docs/pipelines.md](../../docs/pipelines.md).

## Where the server runs

All `snapsink` elements of a user share one Snapcast server per port, also across
processes (`mode=auto`, the default): the first one starts the shared server daemon
[`gst-snapcast-daemon`](../gst-snapcast-daemon/README.md), which ends 5 s after the
last one. Without the daemon (or with `mode=embedded`, or `port=0`) the server runs
in the pipeline's process. Each element feeds one stream. Design:
[docs/shared-server.md](../../docs/shared-server.md).

## Properties

| Property | Default | Meaning |
|---|---|---|
| `stream` | `default` | Snapcast stream name |
| `port` | `1704` | Server port, shared by all snapsinks using it (`0` = ephemeral, always embedded) |
| `mode` | `auto` | Where the server runs: `shared` in the user's server daemon `gst-snapcast-daemon` (pipelines in several processes share one server; the first `snapsink` starts it, it exits 5 s after the last; needs `gst-snapcast-daemon` on `PATH` or `GST_SNAPCAST_DAEMON`), `embedded` in this process, `auto` shared if the daemon runs, else embedded |
| `codec` | `pcm` | `pcm` or `flac` |
| `buffer-ms` | `1000` | End-to-end buffer announced to clients |
| `mdns-name` | `gst-snapsink` | Announce the server via mDNS (`_snapcast._tcp`) under this name; empty: don't (never for `port=0`) |
| `control-port` | `0` (off) | Snapcast JSON-RPC control API over TCP (Snapcast uses 1705), for Snapdroid, Home Assistant, scripts. **No authentication** |
| `http-port` | `0` (off) | The same over HTTP and WebSocket (Snapcast uses 1780), plus `snapweb-dir`. **No authentication**. With `0`, the shared server daemon serves Snapweb on 1780 if `~/.local/share/snapweb` exists |
| `controls` | (none) | Player commands the stream accepts (`play+pause+next+previous+seek`); Snapweb shows those buttons, and each press arrives as element message `snapcast-stream-control` (below). Changeable while playing |
| `snapweb-dir` | (empty) | Snapweb's files, served on `http-port` (`scripts/fetch-snapweb.sh` downloads them; Debian's package has only a placeholder) |
| `bound-port` | (read-only) | Port actually listened on |
| `active-mode` | (read-only) | `shared` or `embedded` while a stream runs (what `auto` chose), else `auto` |
| `async` | `true` | (from GstBaseSink) Wait for the first buffer ("preroll") before the pipeline counts as PAUSED. Set `false` when the same pipeline also contains a `snapsrc` (below) |
| `sync` | `true` | (from GstBaseSink) Render on the pipeline clock. With `false`, `snapsink` still paces non-live sources (files) to real time itself |

`port`, `buffer-ms`, `mdns-name` and the control properties belong to the server, which
all snapsinks on one port share: the first snapsink to start sets them. With
`mdns-name`, the control ports are announced too (`_snapcast-ctrl._tcp`,
`_snapcast-http._tcp`).

## Messages and tags

- **Tags** (title, artist, album, album artist, track number, duration; a location
  tag as `url`) become the stream's metadata, which Snapweb and other controllers show.
- **`snapcast-stream-control`** (element message; fields `stream`, `command`,
  `params` as JSON text): a player button pressed in a controller, for the application to act on.
  A controller's `Stream.SetProperty` arrives the same way, as the command `setProperty`
  with `params` `{"property": …, "value": …}` (`loopStatus`, `shuffle`, `volume`,
  `mute`, `rate`; the value checked by the server); the application applies it and
  reports the new state, or ignores it. Not gated by `controls`.
- **`snapcast-stream-listeners`** (element message; fields `stream`, `listeners`):
  the number of connected clients in a group that plays the stream, at the start and
  whenever it changes. `gst-snapcast-session` pauses a session nobody has heard for 5 s
  ([docs/session-sender.md](../../docs/session-sender.md)).

## `async=false`

Needed in one case: a sender and a receiver of the same server in **one** pipeline (a
demo or test; normally they run in separate processes, usually on separate machines).
With the default, nothing plays and Ctrl+C hangs: the pipeline waits for every sink to
receive its first buffer, but the receiver's sink only gets data once `snapsink`
plays. Details: [docs/pipelines.md](../../docs/pipelines.md#preroll-and-async-false).

## Build features

| Feature | Default | What |
|---|---|---|
| `shared` | on | feed the shared server daemon (`mode=shared`/`auto`) |
| `control` | off | the control API (JSON-RPC, Snapweb) in mode `embedded` |

Without `control`, `snapsink` is smaller (release, 2026-11-22: 3.1 MB instead of
4.9 MB), because the HTTP stack is left out. In mode `shared` the control API runs in
the daemon, so it is still available. `make install` builds the lean `snapsink`;
`make install SNAPSINK_FEATURES=control` adds the control API for mode `embedded`. For
Android: `--no-default-features` (no daemon), plus `control` if wanted.

Underneath: `snapcast-server` (encodes PCM and FLAC; `opus`/`vorbis` are off, they
would need C libraries), with `control` also `snapcast-control` (its JWT `auth` is off).
No feature adds a C library beyond GStreamer. Features that break interoperability
with the C++ Snapcast (`f32lz4`, `encryption`, `custom-protocol`) are not enabled.

## Details

- Timing (how buffer PTS map onto the server timeline), threads, logging (debug
  category `snapsink`, the engine's `snapcast-*`): [docs/architecture.md](../../docs/architecture.md).
- `gst-inspect-1.0 snapsink` is the authoritative list of properties.
