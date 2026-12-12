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
- **Ends** `--grace-secs` (5 s) after the last sender. A released stream lingers
  `--stream-linger-secs` (60 s), so a sender that comes back finds its clients.
- **Senders reconnect** after a crash of the daemon.
- **Sessions:** on `OpenSession`, it starts and supervises a
  [`gst-snapcast-session`](../gst-snapcast-session/README.md) per session (from
  `PATH`, or `GST_SNAPCAST_SESSION`); sessions outlive the media server that opened
  them.

## Command line

```sh
gst-snapcast-daemon [--socket PATH] [--grace-secs S] [--stream-linger-secs S] \
    [--http-port PORT] [--snapweb-dir DIR] [--log FILE] [--version]
```

| Option | Environment | Default | What |
|---|---|---|---|
| `--socket` | | `$XDG_RUNTIME_DIR/gst-snapcast/daemon.sock` | the IPC socket; the lock file is next to it (`.lock`) |
| `--grace-secs` | `GST_SNAPCAST_DAEMON_GRACE_SECS` | 5 | exit after this long without senders |
| `--stream-linger-secs` | `GST_SNAPCAST_DAEMON_STREAM_LINGER_SECS` | 60 | remove a released stream after this long; `none`: keep it until the server stops |
| `--snapweb-dir` | `GST_SNAPCAST_DAEMON_SNAPWEB_DIR` | the first `snapweb/` with an `index.html` in `$XDG_DATA_HOME`, then `$XDG_DATA_DIRS` | Snapweb's files; `none`: no Snapweb (`scripts/fetch-snapweb.sh` downloads them) |
| `--http-port` | `GST_SNAPCAST_DAEMON_HTTP_PORT` | 1780 if Snapweb was found, else off | Snapweb and JSON-RPC over HTTP, for servers whose first sender asks for no HTTP port; `none`: off |
| `--log` | | stderr | log into this file (truncated) |
| | `GST_SNAPCAST_DAEMON_LOG` | `info` | log level: `error`, `warn`, `info`, `debug`, `trace` |

## Snapweb

With Snapweb installed (`~/.local/share/snapweb`), open <http://localhost:1780>: rooms
show their names in groups of their own, and a room moved to another stream follows
it. No authentication: the control API is reachable by everyone on the network.

## For integrators

The socket's media-server part (`OpenSession` and friends) is declared stable
(2026-12-05): [docs/shared-server.md](../../docs/shared-server.md), "Stability". dms's
use of it: `dlna/dms/README-snapcast.md` (in the dms fork). The patterns for other
protocols: [README-protocols.md](../../README-protocols.md).

## Build features

None; it uses the engine's `server`, `control` and `shared` features (`snapcast-server`,
`snapcast-control` without JWT `auth`). Unix only (a Unix socket).
