# Multiroom with MPD

Rooms that play what an [MPD](https://www.musicpd.org/) partition plays, in sync,
controlled from the MPD clients you already have. Back to the overview:
[README.md](README.md).

Three parts, which combine:

- **MPD feeds a Snapcast stream:** the output `snapcast_daemon` sends a partition's
  audio to the shared Snapcast server of this project. The server's controllers
  (Snapweb, …) then play, pause, seek and skip in MPD and show its song.
- **`mpd-follower`:** a machine becomes a room of a partition. Whenever the partition
  plays, whoever pressed play, the room plays its stream; when it stops, the room goes
  quiet.
- **rmpc with local playback:** the terminal client [rmpc](https://github.com/mierak/rmpc)
  plays the partition's stream on the machine it runs on; the key `H` switches it on
  and off.

**State: a proof of concept.** It runs with our forks of MPD and rmpc, built from the
submodules; there are no packages, and none of it is in upstream MPD or rmpc. Stock
MPD works only partly: [Stock MPD](#stock-mpd-its-own-snapcast-output).

## What works with what

| Part | With us | Upstream | How to get it |
|---|---|---|---|
| MPD | publishes each output's stream (`stream_uri`, `stream_mime`, the `streams` command); the output `snapcast_daemon` | not proposed yet ([docs/upstream/mpd-stream.md](docs/upstream/mpd-stream.md) is a draft) | build the fork: submodule `mpd/MPD`, branch `aanno/snapcast-daemon` |
| Stock MPD | its `snapcast` output (in sync) or `httpd` output (no sync), played by `mpd-follower --fallback-url`; no discovery, no control from Snapcast; not tried on stock MPD yet | | your distribution |
| `mpd-follower` | ours, shipped with this project | | `make install` or the tarball ([docs/install.md](docs/install.md)) |
| rmpc | local playback (cargo feature `local_playback`) | not proposed | build the fork: submodule `mpd/rmpc`, branch `aanno/local-playback` |
| Snapcast controllers | Snapweb: play, pause, seek, skip, the rooms' volumes; others also MPD's volume, repeat and shuffle | | Snapweb: `make install` |

## Quick start

```sh
git clone --recurse-submodules git@github.com:aanno/gstreamer-snapcast-rs.git
cd gstreamer-snapcast-rs
make install          # the plugins (snapsrc), the shared server daemon, mpd-follower

# MPD from the fork (MPD's usual build dependencies, and nlohmann_json:
# Debian nlohmann-json3-dev)
cd mpd/MPD && git checkout aanno/snapcast-daemon
meson setup output/release --buildtype=release -Dsnapcast_daemon=enabled -Dnlohmann_json=enabled
ninja -C output/release
```

That builds whatever MPD finds installed. For a defined build (FLAC, MP3, Opus, AAC,
SQLite, io_uring; packages for Fedora and Debian; installing per user):
[docs/mpd/mpd-build.md](docs/mpd/mpd-build.md). A complete, commented `mpd.conf` for
the fork: [docs/mpd/mpd.conf](docs/mpd/mpd.conf).

In `mpd.conf`, an output that feeds the shared server (it starts the daemon if none
runs; MPD and the daemon must run as the same user on one machine):

```
audio_output {
	type        "snapcast_daemon"
	name        "Rooms"
	mixer_type  "software"     # MPD's volume: every room on the stream at once
}
```

Then, in each room:

```sh
mpd-follower --mpd musicbox                     # follows the default partition
mpd-follower --mpd musicbox --partition kitchen # or another one
```

Press play in any MPD client: every follower plays, in sync. With Snapweb installed
(`make install` installs it), `http://<the MPD machine>:1780` shows the
rooms and controls MPD. `mpd-follower` as a service:
[docs/install.md](docs/install.md#services). For
rmpc's local playback, build `mpd/rmpc` with `--features local_playback` and add a
`local_playback` section to its config ([docs/mpd/rmpc-build.md](docs/mpd/rmpc-build.md)).

## Stock MPD: its own `snapcast` output

Without our fork, MPD's built-in `snapcast` output can feed the rooms: MPD is then a
small Snapcast server itself (one stream, PCM), and `mpd-follower` plays it in sync.
The follower can't discover it there, so it gets the URL:

```
audio_output {
	type    "snapcast"
	name    "Rooms"
	format  "48000:16:2"   # required by this output
	# port  "1704"         # the default
}
```

```sh
mpd-follower --mpd musicbox --fallback-url 'snapcast-tcp://<MPD>:1704/'
```

`<MPD>` becomes the host the follower reached MPD at. Pause and play behave as with
the fork (the room stays joined and plays silence). For a second partition, give it
its own `snapcast` output on another `port`, and its followers that port.

What's missing compared with the fork and the shared server: no Snapweb or other
Snapcast controller (MPD's output has no JSON-RPC), so no room volumes and no groups;
nothing that drives MPD from Snapcast; no discovery. The follower needs our
snapcast-rs (the fix `fix(proto): accept Server Settings with missing fields`,
included in `make install`). rmpc's local playback works the same way with
`fallback_url: Some("snapcast-tcp://<MPD>:1704/")` in its `local_playback` section.

**State: untested on stock MPD.** The follower has played this output of our fork
(2026-12-15), which is the same code apart from the published attributes; stock MPD
itself hasn't been tried.

## Where the details are

- Building MPD and an example configuration: [docs/mpd/mpd-build.md](docs/mpd/mpd-build.md),
  [docs/mpd/mpd.conf](docs/mpd/mpd.conf); building rmpc: [docs/mpd/rmpc-build.md](docs/mpd/rmpc-build.md).
- The output's settings: `mpd/MPD/doc/plugins.rst`, section `snapcast_daemon`.
- What the daemon does as MPD's client, its volumes, and streams nobody hears:
  [crates/gst-snapcast-daemon](crates/gst-snapcast-daemon/README.md#mpd).
- The follower's options and behaviour: [crates/mpd-follower](crates/mpd-follower/README.md).
- For MPD client authors: [crates/mpd-stream-player](crates/mpd-stream-player/README.md)
  and [crates/mpd-partition](crates/mpd-partition/README.md) (MIT OR Apache-2.0).
- Design, choices and what was tried: [docs/claude/mpd-design.md](docs/claude/mpd-design.md).

## Limits

- **Everything needs our MPD fork,** except the follower playing a stock MPD's
  `snapcast` output (in sync) or `httpd` output (no sync), given by `--fallback-url`.
- **The stream appears with MPD's first playback** after its start: MPD enables an
  output only then.
- **Partitions forget their outputs on restart:** MPD's state file keeps only the
  default partition, so an output moved into another partition is back in `default`
  after MPD restarts; move it again (the daemon follows).
- **The daemon is per user:** a system MPD (its own user) can't reach a desktop
  user's daemon yet.
- **Not measured:** the sync of the MPD output on a sound card (checked by ear and in
  recordings only).

The full list, still to decide: [docs/upstream/mpd-stream.md](docs/upstream/mpd-stream.md),
"Still missing".
