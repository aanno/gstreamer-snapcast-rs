# gst-plugin-snapsrc: the `snapsrc` element

A live GStreamer source (`GstPushSrc`) with an embedded Snapcast client. It receives a
Snapcast stream and outputs F32LE PCM timestamped so that the sound leaves the speaker
at the Snapcast play-out time: any GStreamer sink becomes a room in sync with the
others. It plays from `snapsink`, the C++ `snapserver` and snapcast-rs servers.

```sh
gst-launch-1.0 snapsrc uri=snapcast-tcp://192.168.1.10/ ! audioconvert ! audioresample ! autoaudiosink
gst-launch-1.0 snapsrc uri=snapcast-tcp:///music ! audioconvert ! audioresample ! autoaudiosink  # mDNS
gst-launch-1.0 playbin uri=snapcast-tcp://192.168.1.10/music
```

**Who needs it:** players and apps that want to be a Snapcast room. Desktop only (the
engine's `client` feature); a plain receiver on an amplifier is simpler with
`snapclient`. Guide: [README-gstreamer.md](../../README-gstreamer.md); pipelines:
[docs/pipelines.md](../../docs/pipelines.md).

## Properties

| Property | Default | Meaning |
|---|---|---|
| `uri` | `snapcast-tcp://127.0.0.1:1704/` | `snapcast-tcp://<host>[:<port>]/<stream>[?control=<port>]` (below): the server, the stream to join and the control port in one. An empty host (`snapcast-tcp:///<stream>`) finds a server via mDNS (its port is used). An invalid URI is logged and ignored |
| `mdns-name` | (empty) | With an empty host: only the server announced under this name |
| `client-name` | `gst-snapsrc` | Client software name reported to the server (Snapweb: "Client"); controllers show the host name until you rename the client there |
| `instance` | `0` (auto) | Tells several clients on one host apart (the server sees `<host-id>#<instance>`); `0` picks the lowest number no other snapsrc on this host uses |
| `latency-ms` | `0` | Extra local output latency to compensate |
| `host-id` | (MAC address) | Unique client id towards the server, like snapclient's `--hostID`. Each host id counts its `instance` numbers on its own |
| `volume`/`mute` | (read-only) | The server's volume (0–100) and mute for this client, applied to the audio with the C++ snapclient's curve (`(10^v − 1) / 9`: 50 % ≈ −12 dB) |
| `apply-volume` | `true` | Apply `volume`/`mute` to the samples. `false`: leave them alone, the application applies them itself (like snapclient's `--mixer none`; the gmrender fork puts them on the sink's stream volume, one volume per room) |
| `adjust-sink` | `true` | Set `slave-method=resample` on the downstream audio sink (if at `skew`) |
| `display-name` | (empty) | With a stream in the URI: the name Snapweb shows for this client, set when joining if it has none on the server yet (a rename there stays). Several clients on one host: give each its own `host-id` too, so its id stays the same |
| `session-control` | `true` | In a session: the player's Pause, Play and seeks act on the whole group, a pause or resume elsewhere reaches the player, and the player's volume is the room's (multiroom conventions, below). `false`: only this room pauses, seeks are refused, as by a plain live source |

**Deprecated** (2026-12-15, replaced by `uri`; they still work, carry GLib's
`DEPRECATED` flag, and go away in a later release): `host` and `port` (the server),
`stream` (the stream to join), `control-port` (the JSON-RPC port, `0`: port + 1). Each
sets its part of `uri`, and `uri` sets all four.

## URIs and sessions

- **The URI:** `snapcast-tcp://<host>[:<port>]/<stream>[?control=<port>]`. `host`: a
  name or address, IPv6 in brackets, empty for mDNS; `port`: the stream port, default
  1704; `stream`: the stream to join (percent-encoded), empty: the server's choice;
  `control`: the JSON-RPC port for joining, default the stream port + 1. With a
  stream, `snapsrc` joins it via the control API: only this client (one grouped with
  others in Snapweb takes a group of its own first).
- `snapsrc` is the URI handler for `snapcast-tcp://`, so `playbin uri=snapcast-tcp://…`
  picks it, the same as its `uri` property. This is how DLNA renderers play Snapcast
  sessions ([docs/dlna/dlna-snapcast-protocol.md](../../docs/dlna/dlna-snapcast-protocol.md)).
- **Session** (with a stream in the URI): element message `snapcast-session` (the stream
  followed, also after a controller moved the client's group to another one; its
  playback status, position, duration, `url`, …) and the action signals
  `stream-control(command, params)` and `set-server-volume(percent, mute)` (the
  module docs, "Sessions").
- **Tags:** the session's title, artist and album, for the desktop mixer and the
  player's display.
- **Position and duration** (in a session): a player's position query shows the
  group's position, also for a room that joined late, and a duration query the
  track's length. `snapsrc` puts the position into the segment's stream time,
  because sinks answer position queries themselves.
- **The room's identity:** `snapsrc` asks for a `renderer-identity` GstContext
  (`need-context` at NULL → READY; fields `name`, `id`). A player that answers, or
  sets the context on its pipeline beforehand, names the Snapcast client (as
  `display-name`) and gives its id (as `host-id`). The properties win if set.
- **Seek** (in a session, `session-control`): a seek in time at normal rate becomes the
  group's `setPosition`; every room jumps, this one without a flush. This room shows
  the target at once; the sender's reports of the old position that may still come
  are ignored for up to 3 s. Seekable (the seeking query) while the group's stream
  accepts seeks.
- **Pause and Play** (in a session, `session-control`): the player's Pause (PLAYING →
  PAUSED) pauses the group, Play resumes it; Stop and a new track (which pass PAUSED
  on their way to READY) don't. When the group is paused or resumed elsewhere,
  `snapsrc` posts `request-state` (`GST_MESSAGE_REQUEST_STATE`) for the player to
  follow. A player that pauses and plays again at once (its own buffering handling)
  pauses the group briefly.
- **A moved room:** when a group controller (Snapweb) moves this client to another
  stream, `snapsrc` posts `GST_MESSAGE_REDIRECT` with that stream's item URL (its
  metadata `url`), so that the player plays it as a new item; without a URL, a log
  line only.
- **Shared controls:** the element message `transport-controls` at READY → PAUSED:
  `shared` (true in a session with `session-control`) and `playback-medium`
  (`X-SNAPCAST-SESSION`, for a UPnP renderer's `PlaybackStorageMedium`).
- **The room's volume** (in a session, `session-control`, with `apply-volume`): the
  first element downstream with a stream volume (`pulsesink`, or playbin's volume,
  i.e. playbin's `volume`/`mute`) is the room's volume. At the start its volume goes
  to the server; afterwards both follow each other (cubic percent, as desktop
  mixers show it), and `snapsrc` leaves the samples alone. Without such an element
  (`alsasink`), `snapsrc` scales the samples as usual.
- **The end of the track** (in a session, `session-control`): when the group's track
  ends (the session goes from playing to `stopped`), `snapsrc` plays out its audio
  and ends the stream (EOS), so that the player moves on as at the end of a file
  (playbin's next URI, `about-to-finish`, or its control point's next item).
- These are GStreamer conventions for multiroom sources; other sources and players
  can follow them.
  Details: [docs/snapsrc-session-control.md](../../docs/snapsrc-session-control.md).

## Timing

The output is timestamped from Snapcast server time, never from network arrival. The
pipeline latency is compensated, and the audio sink follows the pipeline clock with
`slave-method=resample` (set for you, `adjust-sink`), so a drifting sound card stays
on the Snapcast timeline. If the sink's slaving corrects by more than 0.5 % (no
sound card drifts that much: the clock the sink gets is jumpy, e.g. a PipeWire graph
driven by another card through a combined sink), `snapsrc` warns once a minute in its
log (and once on the bus), since the pitch then bends; `GST_DEBUG=snapsrc:5` logs the
rate every second. Between streams `snapsrc` outputs silence (GAP buffers) on a
continuous timeline; it reconnects after a server restart. Measured: within about
1 ms of the server timeline ([docs/evaluation.md](../../docs/evaluation.md)).

## Build features

None. Underneath: `snapcast-client` without default features (decodes PCM, FLAC, Opus
and Vorbis, all pure Rust).

## Details

- Clock decisions, threads, logging (debug category `snapsrc`, the engine's
  `snapcast-*`): [docs/architecture.md](../../docs/architecture.md).
- On PipeWire desktops: `pulsesink` or `pipewiresink`, several rooms on one machine:
  [docs/pipewire.md](../../docs/pipewire.md).
- `gst-inspect-1.0 snapsrc` is the authoritative list of properties.
