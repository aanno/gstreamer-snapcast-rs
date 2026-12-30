# mpd-follower: a room that plays whenever MPD plays

`mpd-follower` makes a machine a room of an MPD partition. Whenever the partition
plays, whoever pressed play, the room plays the partition's stream; when it stops, the
room goes quiet. It needs no MPD client of its own and no configuration in MPD beyond
the outputs MPD already has.

- **With a Snapcast stream** (MPD's `snapcast` output), the room plays in sync with
  every other room, through the `snapsrc` GStreamer plugin. On pause it stays joined
  (the server sends silence).
- **With an httpd stream** (MPD's `httpd` output), it plays without sync. On pause it
  disconnects, and connects again on play, so no old audio piles up.
- **Discovery:** it reads the stream from MPD's `stream_uri` and `stream_mime` output
  attributes and the `streams` command (our MPD branch `aanno/stream-attributes`, the
  RFC `docs/upstream/mpd-stream.md`). Stock MPD publishes nothing: give
  `--fallback-url` there.

Licence: MIT OR Apache-2.0 (not GPL like the rest of this repository): it links no GPL
crate of ours, and finds `snapsrc` at runtime as an installed GStreamer plugin. Design:
[docs/claude/mpd-design.md](../../docs/claude/mpd-design.md), "The client side". The
player itself is the library [mpd-stream-player](../mpd-stream-player/README.md).

## Usage

```sh
mpd-follower                                   # MPD on localhost:6600 ($MPD_HOST, $MPD_PORT)
mpd-follower --mpd musicbox --partition kitchen
mpd-follower --mpd secret@musicbox:6601 --sink pulsesink
mpd-follower --mpd /run/mpd/socket --fallback-url 'http://<MPD>:8000/'
```

| Option | Default | Meaning |
|---|---|---|
| `--mpd ADDRESS` | `$MPD_HOST`, else `localhost`; port `$MPD_PORT`, else 6600 | `HOST`, `HOST:PORT`, `[IPV6]:PORT` or a socket path, with an optional `PASSWORD@` in front |
| `--partition NAME` | `default` | The partition to follow. If it doesn't exist yet, the follower waits for it |
| `--fallback-url URI` | none | What to play when MPD publishes no stream (stock MPD with httpd). `<MPD>` in it becomes MPD's host |
| `--room ID` | `HOSTNAME-mpd-PARTITION` | The room's Snapcast host id, so it keeps its name and volume on the server. One follower per room and machine (a lock file in `$XDG_RUNTIME_DIR`) |
| `--name NAME` | `HOSTNAME (follower)`, or `HOSTNAME (follower, PARTITION)` if not default | The room's name in Snapcast controllers, if it has none there yet (only with a stream name in the URI, i.e. our Snapcast server). A room named before keeps its name (a rename in Snapweb) while the server runs; [the daemon forgets it when it ends](../gst-snapcast-daemon/README.md#lifetime) |
| `--sink DESC` | `autoaudiosink` | The audio sink in `gst-launch` syntax, e.g. `pulsesink` |
| `--latency-ms N` | 0 | Extra local output latency to compensate (Snapcast) |
| `-v` | | Log every decision |

**Which stream:** a Snapcast stream first, else any other stream of the partition's
enabled outputs, else `--fallback-url`. The placeholder `<MPD>` in a `stream_uri`
becomes the host the follower reached MPD at (`localhost` over a socket).

**When it plays:** `play` → plays; `pause` → Snapcast keeps playing (silence), other
streams stop; `stop` → stops. A pipeline that ends by itself (MPD restarted its
output, the network) is started again after 1 s, doubling up to 30 s. A lost
connection to MPD is retried the same way.

**Snapcast:** `snapsrc` must be installed (`make install`, or `GST_PLUGIN_PATH`).
Without it, the follower warns at startup and skips Snapcast streams: it plays an
httpd stream of the partition or `--fallback-url` instead (not in sync), or nothing
(`nothing to play without snapsrc`). It doesn't exit, because those still play.
MPD's built-in snapcast output needs snapcast-rs with the Server Settings fix of
2026-12-15 (`fix(proto): accept Server Settings with missing fields`); without it
`snapsrc` can't connect to MPD.

## As a service

`make install` and the tarball's `install.sh` install the systemd user unit
`mpd-follower.service` (`scripts/`), not enabled. It runs `mpd-follower` with the
defaults: the MPD on localhost, partition `default`.

```sh
systemctl --user daemon-reload
systemctl --user enable --now mpd-follower
journalctl --user -u mpd-follower -f
```

Another MPD, partition or sink: `systemctl --user edit mpd-follower`, e.g.

```ini
[Service]
Environment=MPD_HOST=musicbox
ExecStart=
ExecStart=%h/.local/bin/mpd-follower --partition kitchen --sink pulsesink
```

A second room on the same machine needs a copy of the unit under another name.

## Tried by hand (2026-12-15)

Against the fork's MPD (`mpd/MPD`, built in `output/dev`) with an httpd output
(wave encoder) and the snapcast output, a generated DSF tone (MPD built without
other decoders plays DSD), the sink `audioconvert ! wavenc ! filesink` and the WAV
analysed in windows: the 440 Hz tone at the right level over httpd and over Snapcast;
silence during a pause with Snapcast; play, pause, play, stop followed; two followers
on two partitions (the snapcast output moved to `kitchen`, the default partition then
on httpd); a follower started before its partition waited for `newpartition`; MPD
restarted (reconnected); a second follower for the same room refused; SIGTERM. Not
tried: stock MPD (`--fallback-url`, the `outputs` path), a real sound card, a password.
