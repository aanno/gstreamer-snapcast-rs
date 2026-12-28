# Snapcast in GStreamer: `snapsink` and `snapsrc`

Two GStreamer elements, written in Rust, that connect pipelines to
[Snapcast](https://github.com/badaix/snapcast) synchronized multiroom audio. They embed
the Snapcast server and client engines of
[snapcast-rs](https://github.com/metaneutrons/snapcast-rs), so no external
`snapserver`/`snapclient` is needed. Back to the overview: [README.md](README.md).

| Element | Role | Reference |
|---|---|---|
| `snapsink` | Sender: PCM into a named stream of a Snapcast server | [crates/gst-plugin-snapsink](crates/gst-plugin-snapsink/README.md) |
| `snapsrc` | Receiver: a Snapcast client that outputs synchronized PCM | [crates/gst-plugin-snapsrc](crates/gst-plugin-snapsrc/README.md) |

```text
sender:    pipewiresrc ! audioconvert ! audioresample ! snapsink stream=desktop
                                                          │  (Snapcast TCP, port 1704)
receiver:  snapsrc uri=snapcast-tcp://sender/ ! audioconvert ! audioresample ! autoaudiosink
```

Standard Snapcast clients (C++ `snapclient`, Snapdroid, …) play what `snapsink` sends,
and `snapsrc` plays from a C++ `snapserver`, provided the codec is PCM or FLAC.

## Why Snapcast as a GStreamer element?

Any GStreamer source becomes a multiroom stream, and any sink a synchronized room,
without FIFOs or extra daemons.

- **Sources:** desktop audio (`pipewiresrc`), files and web radio in any codec
  (`uridecodebin`), RTSP, WebRTC, a DLNA renderer.
- **Outputs:** PipeWire, PulseAudio, ALSA, Bluetooth via PipeWire, files, other streams.
- **Processing** in the same pipeline, per room or before sending: EQ, room correction,
  crossovers, resampling.
- **Apps that already use GStreamer** get multiroom with one element. Mopidy, for
  example, usually feeds Snapcast through a FIFO (`… ! filesink location=/tmp/snapfifo`)
  and a separate `snapserver`; here it is `… ! snapsink`.

When not to use it: a plain receiver (e.g. a Raspberry Pi on an amplifier) is simpler
with `snapclient`, and a ready multiroom server with sources, groups and persistence is
`snapserver`. Pros and cons, the comparison with snapcast-rs:
[docs/architecture.md](docs/architecture.md), Part 0.

## Install and check

```sh
make install                 # plugins and tools for this user; or a tarball: make dist
gst-inspect-1.0 snapsink     # lists its properties
```

Requirements, the tarball, paths and ports: [docs/install.md](docs/install.md).

## First steps

```sh
# terminal 1: sender
gst-launch-1.0 audiotestsrc is-live=true ! audio/x-raw,format=S16LE,rate=48000,channels=2 \
    ! snapsink buffer-ms=500
# terminal 2: receiver (or any Snapcast client, e.g. `snapclient -h 127.0.0.1`)
gst-launch-1.0 snapsrc ! audioconvert ! audioresample ! autoaudiosink
```

**On several machines** (the normal setup): the sender's server listens on all
interfaces, port 1704. On each receiver, name the sender, or let mDNS find it:

```sh
gst-launch-1.0 snapsrc uri=snapcast-tcp://192.168.1.10/ ! audioconvert ! audioresample ! autoaudiosink
gst-launch-1.0 snapsrc uri=snapcast-tcp:/// ! audioconvert ! audioresample ! autoaudiosink   # mDNS
```

- **Synchronization** uses Snapcast's own time sync: every receiver plays each chunk at
  the sender's server time + `buffer-ms`. No NTP or PTP setup.
- **`buffer-ms`** (on `snapsink`, default 1000) must cover the network: over Wi-Fi keep
  ~1000 ms or more, on a wired LAN a few hundred ms are usually enough.
- **`latency-ms`** (on `snapsrc`) compensates an output's own delay, e.g. a Bluetooth
  speaker.
- **Firewall:** the sender must let TCP 1704 in, and mDNS for discovery
  ([docs/install.md](docs/install.md#paths)).

`make listen-send` and `make listen-recv HOST=…` do the same with ready-made sources
and sinks ([docs/development.md](docs/development.md#listening-tests)).

## In your own app

- **Sending:** end your pipeline in `snapsink stream=<name>`. Tags (title, artist,
  album) become the stream's metadata in Snapweb; player buttons pressed there arrive as
  the element message `snapcast-stream-control` (`controls` property).
- **Receiving:** `playbin uri=snapcast-tcp://host/stream` picks `snapsrc` (or
  `snapsrc uri=…` directly). With a stream in the URI, `snapsrc` follows that stream as a
  shared session (message
  `snapcast-session`, action signal `stream-control`).
- **Multiroom conventions** (built, the host test is next): Pause, Play and Seek act on
  the whole group, a pause elsewhere reaches the player (`request-state`), the group's
  position and duration, shared controls, a moved room (redirect), the room's identity,
  and the player's volume is the room's:
  [docs/snapsrc-session-control.md](docs/snapsrc-session-control.md).
- **One pipeline with both** a `snapsink` and a `snapsrc` of the same server: set
  `snapsink async=false` ([why](crates/gst-plugin-snapsink/README.md#asyncfalse)).

From `gst-launch-1.0` to your own program, more senders and receivers (desktop audio,
files, several streams, devices, EQ, recording): [docs/pipelines.md](docs/pipelines.md).
Apps without GStreamer, or other protocols: [README-protocols.md](README-protocols.md).

## The shared server

All `snapsink` elements of a user share one Snapcast server per port, also across
processes: the first one starts the daemon `gst-snapcast-daemon`, which ends 5 s after
the last one (`mode=auto`, the default; `embedded` keeps the server in the pipeline's
process). With Snapweb installed (`make install` installs it), the daemon serves it on
port 1780 of every IPv4 interface (<http://localhost:1780>). The control API has **no authentication**.
Reference: [crates/gst-snapcast-daemon](crates/gst-snapcast-daemon/README.md); design:
[docs/shared-server.md](docs/shared-server.md).

## PipeWire desktops

- `pulsesink` (through pipewire-pulse) is the recommended sink: it shows the title and
  artist in the desktop mixer and survives format changes.
- Several rooms on one machine, each on its own output: name the output
  (`pulsesink device=… client-name="kitchen"`), and turn off WirePlumber's
  remembered outputs, which otherwise beat the requested device:
  `wpctl settings --save node.stream.restore-target false`.
- Capturing desktop audio into Snapcast: `pipewiresrc ! … ! snapsink`.

Why, and the details: [docs/pipewire.md](docs/pipewire.md) (sections 2 and 4).

## Troubleshooting

- **A new build isn't picked up:** `make doctor` shows which plugin files GStreamer
  loads; `GST_PLUGIN_PATH` wins over installed copies; delete
  `~/.cache/gstreamer-1.0/registry.*.bin`.
- **Debug log:** `GST_DEBUG=snapsink:6` (or `snapsrc:6`). snapcast-rs and the engine log
  into it too, in the categories `snapcast-client`, `snapcast-server`,
  `snapcast-engine`, `snapcast-mdns` and `snapcast-deps`, tagged with the element
  (`<snapsrc0>`) or the shared server (`<snapserver:1704>`):

  ```sh
  GST_DEBUG=snapsrc:5,snapcast*:5 gst-launch-1.0 snapsrc ! autoaudiosink
  ```

  `GST_SNAPCAST_TRACING=0` turns that bridge off
  ([docs/architecture.md](docs/architecture.md#logging)).
- **The daemon:** its log is `$XDG_RUNTIME_DIR/gst-snapcast/daemon.log`.
- **Nothing plays and Ctrl+C hangs** with a sender and a receiver in one pipeline:
  `snapsink async=false`.

Limitations: S16LE/S32LE input only; Snapweb's in-browser player is not supported;
Android is not built yet. The full list: [docs/claude/memory.md](docs/claude/memory.md).
