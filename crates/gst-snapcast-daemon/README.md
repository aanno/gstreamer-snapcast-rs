# gst-snapcast-daemon: the shared Snapcast server of a user

A small binary, without GStreamer, that runs one Snapcast server per user. All
`snapsink` pipelines of the user feed their streams into it, also across processes;
media servers without GStreamer (dms, in Go) open Snapcast sessions on its socket. It
serves Snapweb and the JSON-RPC control API.

**Who needs it:** everyone who uses `snapsink` (it is started for you) and developers
who integrate a media server or app without GStreamer. Design, IPC protocol and its
stability: [docs/shared-server.md](../../docs/shared-server.md).

## Lifetime

- **Autospawned:** the first `snapsink` in `mode=auto` or `shared` starts it (from
  `PATH`, or `GST_SNAPCAST_DAEMON`), with its log in `daemon.log` next to the socket.
- **One per user:** a lock file next to the socket; a second daemon waits up to 2 s for
  the lock, then exits quietly.
- **Or as a service:** the systemd user unit `gst-snapcast-daemon.service`
  (`make install` and the tarball's `install.sh` install it, not enabled) runs it with
  `--grace-secs none`, so it stays up; senders find it on its socket
  ([docs/install.md](../../docs/install.md#the-daemon-as-a-service)).
- **Ends** `--grace-secs` (5 s) after the last sender (never with `none`). A released stream lingers
  `--stream-linger-secs` (60 s), so a sender that comes back finds its clients.
- **Senders reconnect** after a crash of the daemon.
- **Sessions:** on `OpenSession`, it starts and supervises a
  [`gst-snapcast-session`](../gst-snapcast-session/README.md) per session (from
  `PATH`, or `GST_SNAPCAST_SESSION`); sessions outlive the media server that opened
  them. If the helper isn't found, the daemon warns at startup (`Session helper not
  found`) and still serves senders, which need no helper.
- **Keeps the rooms across restarts** (2026-12-30): each server saves its state, the
  rooms' names, volumes, latencies and groups, in `--state-dir`
  (`~/.local/state/gst-snapcast-daemon/server-<port>.json`), as the C++ snapserver
  does in `server.json`. A name set in Snapweb stays after a new login, `make
  install` or a crash. The file is written after every change (at most every
  250 ms; a temporary file renamed over it), so a crash loses at most the last
  quarter second. Streams aren't kept: they come back with their senders, and a room
  goes back into its saved group. A file that can't be read is moved aside
  (`server-<port>.json.bad`) and the server starts without it. To start from
  scratch: stop the daemon and delete the file. Ephemeral ports (`port=0`) keep no
  state.

## Command line

```sh
gst-snapcast-daemon [--socket PATH] [--grace-secs S] [--stream-linger-secs S] \
    [--state-dir DIR] [--http-port PORT] [--snapweb-dir DIR] [--log FILE] \
    [--version] [-h | --help]
```

| Option | Environment | Default | What |
|---|---|---|---|
| `--socket` | | `$XDG_RUNTIME_DIR/gst-snapcast/daemon.sock` | the IPC socket; the lock file is next to it (`.lock`) |
| `--grace-secs` | `GST_SNAPCAST_DAEMON_GRACE_SECS` | 5 | exit after this long without senders; `none`: never (the systemd unit) |
| `--stream-linger-secs` | `GST_SNAPCAST_DAEMON_STREAM_LINGER_SECS` | 60 | remove a released stream after this long; `none`: keep it until the server stops |
| `--state-dir` | `GST_SNAPCAST_DAEMON_STATE_DIR` | `$XDG_STATE_HOME/gst-snapcast-daemon` (`~/.local/state/gst-snapcast-daemon`) | where each server keeps its rooms (names, volumes, latencies, groups) across restarts, in `server-<port>.json`; `none`: only in memory |
| `--snapweb-dir` | `GST_SNAPCAST_DAEMON_SNAPWEB_DIR` | the first `snapweb/` with an `index.html` in `$XDG_DATA_HOME`, then `$XDG_DATA_DIRS` | Snapweb's files; `none`: no Snapweb (`make install` and `install.sh` install them) |
| `--http-port` | `GST_SNAPCAST_DAEMON_HTTP_PORT` | 1780 if Snapweb was found, else off | Snapweb and JSON-RPC over HTTP, on all IPv4 interfaces, for servers whose first sender asks for no HTTP port; `none`: off |
| `--log` | | stderr | log into this file (truncated). A daemon a sender starts gets `--log $XDG_RUNTIME_DIR/gst-snapcast/daemon.log`; the systemd unit logs to the journal |
| | `GST_SNAPCAST_DAEMON_LOG` | `info` | log level: `error`, `warn`, `info`, `debug`, `trace` |

## Snapweb

With Snapweb installed (`~/.local/share/snapweb`), open <http://localhost:1780>, or
`http://<the machine's address>:1780` from another one (the firewall must let port 1780
in: [docs/install.md](../../docs/install.md#network-ports)): rooms show their names in
groups of their own, and a room moved to another stream follows it. No
authentication: the control API is reachable by everyone on the network.

## MPD

MPD's `snapcast_daemon` output (in our MPD fork, `mpd/MPD`, branch
`aanno/snapcast-daemon`; its settings are in the fork's `doc/plugins.rst`) feeds a
stream here and names its MPD in `Acquire` (`mpd`). The daemon is then the MPD client
of the output's partition, in the place of Snapcast's `meta_mpd.py`:

- Snapcast's `Stream.Control` becomes MPD commands: `play` (`play`, or `pause 0` when
  paused), `pause` (`pause 1`), `playPause`, `stop`, `next`, `previous`,
  `setPosition` and `seek` (`seekcur`). Others are logged and ignored.
- MPD's state becomes the stream's properties after each `idle` (player, mixer,
  options, queue): playback status, position, duration, title (the file's name if the
  song has no tags), artists, album, album artists, track number, repeat
  (`loopStatus`), random (`shuffle`), MPD's volume.
- It finds the output's partition with MPD's `streams` command and follows
  `moveoutput`; it reconnects to MPD (1 s doubling to 30 s).
- With `unheard_pause` set on the output, it pauses the partition after that many
  seconds of playing with no Snapcast client listening, and never resumes by itself
  (off by default; see "Streams nobody hears").
- A controller's `Stream.SetProperty` becomes MPD commands too: `volume` (`setvol`,
  MPD's mixer, so every room on the stream), `shuffle` (`random`), `loopStatus`
  (`repeat` and `single`). MPD has no mute and no rate; those are logged and ignored.

### Volume: two kinds, and Snapweb has only one

A room on an MPD stream has two volumes:

| Volume | What it changes | Set with |
|---|---|---|
| **The stream's**: MPD's mixer (`mixer_type "software"` on the output) | every room on the stream at once, before the audio is sent | an MPD client (`mpc volume`, rmpc, …), or a Snapcast controller's `Stream.SetProperty volume` |
| **The room's**: the Snapcast client's volume | one room | any Snapcast controller (`Client.SetVolume`) |

**Snapweb (0.9.3) can't change the stream's volume.** It sends only
`Client.SetVolume`; its group slider moves the volumes of the group's rooms. It also
doesn't show the stream's `volume`, `loopStatus` or `shuffle`, and sends no
`Stream.SetProperty` at all (checked in `reference/snapweb`, 2026-12-15). With
Snapweb alone, repeat, shuffle and the stream's volume are set from an MPD client.
The other properties need a controller that sends `Stream.SetProperty`. Which ones
do is untested; the daemon test and a JSON-RPC request by hand show that the path
works.

Without a mixer (no `mixer_type`), MPD reports no volume and refuses `setvol` (the
daemon logs it). The
software mixer does nothing for a DSD source: MPD applies it before converting DSD
to PCM (seen 2026-12-15). With a non-DSD source it is untested.

## Streams nobody hears

The daemon counts a stream's listeners: connected clients in a group that plays it.
What happens when a stream plays to nobody depends on its sender, not on the daemon:

| Sender | Pauses when nobody listens | Why | Setting |
|---|---|---|---|
| [`gst-snapcast-session`](../gst-snapcast-session/README.md) (dms's DLNA sessions) | **yes**, after 5 s; then it idles and closes | a session is opened for rooms: nobody listening means it was abandoned | `--unheard-pause SECS`, `0`: never |
| MPD's `snapcast_daemon` output (section "MPD") | **no** by default; if set, it pauses the partition and never resumes it | MPD is a player of its own: play may be pressed before a room joins, or heard through another output | `unheard_pause "SECS"` on the output |
| [`snapsink`](../gst-plugin-snapsink/README.md) | **never** by itself | an element only reports: the count goes on the bus (`snapcast-stream-listeners`), the application decides | none |

(Decided: the session helper's 5 s by the user, 2026-12-02; MPD's default off,
2026-12-15.)

## For integrators

The socket's media-server part (`OpenSession` and friends) is declared stable
(2026-12-05), and so is the sender's part (`Acquire`, `Pcm`, …; 2026-12-15, with
MPD's output as its first user outside this repository):
[docs/shared-server.md](../../docs/shared-server.md), "Stability" and "The sender's
part". dms's
use of it: `dlna/dms/README-snapcast.md` (in the dms fork). The patterns for other
protocols: [README-protocols.md](../../README-protocols.md).

## Build features

None; it uses the engine's `server`, `control` and `shared` features (`snapcast-server`,
`snapcast-control` without JWT `auth`). Unix only (a Unix socket).
