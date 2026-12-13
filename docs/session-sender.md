# `gst-snapcast-session`: the helper that feeds dms's Snapcast sessions

Status: **a tool of its own since 2026-12-02** (way forward 1 below), **started and
supervised by the daemon** since the same day (way a; dms asks the daemon). Until then it
was `session-sender`, a cargo example of `snapsink` (PoC, 2026-11-28; DLNA test 13,
two rooms, 10 tracks each run, is from that time). This page is the main documentation. dms's side is in
`dlna/dms/README-snapcast.md` (options, logs, troubleshooting), the design in
`docs/dlna-design.md`, the protocol in `docs/dlna-snapcast-protocol.md`.

## What it is

- **A small Rust program**, `crates/gst-snapcast-session`: it plays one media file
  into one Snapcast stream, and obeys that stream's player commands (play, pause,
  seek, stop). It isn't part of the `snapsink` plugin (the installed `.so`), and
  it's neither Go nor part of gmrender. Its pipeline:

  ```text
  uridecodebin uri=file://… ! audioconvert ! audioresample ! audio/x-raw,format=S16LE
      ! snapsink stream=<stream> mode=shared controls=play+pause+seek …
  ```

  It registers `snapsink` statically (`gstsnapsink::plugin_register_static()`), so it
  needs no installed plugin, only GStreamer's usual elements and decoders. It always
  uses the per-user shared server (`gst-snapcast-daemon`), so it is built without
  `snapsink`'s `control` feature (the daemon serves the control API).
- **Who runs it:** **dms** (the media server fork, `dlna/dms`), one process per
  session, i.e. per item that a renderer plays as a session. Not the renderer:
  gmrender only *joins* sessions (with `snapsrc`).
- **Building:** `make install` puts it into `~/.local/bin` next to the daemon, and
  `make dist` ships it (`make dlna-build` linked it as `target/dlna/gst-snapcast-session`
  until 2026-12-13; now `make check-installed` checks the installed one). By hand:
  `cargo build --release -p gst-snapcast-session`.

## Command line

```sh
gst-snapcast-session [--paused] [--idle-exit SECS] [--pause-exit SECS] \
    [--unheard-pause SECS] [--port PORT] [--control-port PORT] [--item-url URL] \
    <file or URI> [stream]
```

The defaults are what dms needs, so dms passes nothing but what it appends.

| Option | Meaning | Default |
|---|---|---|
| `--paused` | Preroll, then wait for `play` | off; dms always appends it |
| `--idle-exit SECS` | Exit when the session hasn't played for that long: ended, or never started. `0`: never | 120 |
| `--pause-exit SECS` | With `--idle-exit`: exit when the session has been paused for that long (at least `--idle-exit`). `0`: a pause counts as idle | 1800 (30 min, the user, 2026-11-29; a pause used to count as idle, and a resume after 2 min failed, host test 18) |
| `--unheard-pause SECS` | When nobody has listened for that long (no connected client in a group that plays the stream), pause, and close after `--idle-exit` instead of `--pause-exit`. A listener that comes back, or a `play`, ends it and starts the session again at the beginning (2026-12-13). `0`: play on to nobody | 5 (the user, 2026-12-02) |
| `--port`, `--control-port` | Snapcast stream port and JSON-RPC port; must match dms's `-snapcastStream` | 1704, port + 1 |
| `--item-url URL` | The item's own URL (dms's `/res` URL), published as the stream's Snapcast metadata `url` (as a `location` tag into `snapsink`), so that a renderer moved onto the stream can show its control point the item (2026-12-03). May follow the arguments | none; the daemon appends it when dms sends one |
| `<file or URI>` | What to play | dms appends the item's absolute path |
| `stream` | The Snapcast stream's name | `default`; dms appends `dms-<hash>` |

`session-sender`'s `--mode` is gone (always the shared server), and so are the ports
as positional arguments.

## The interface with dms

Two ways, both in dms (`dlna/dms/dlna/dms/`); all control goes through Snapcast
either way (next section):

- **The default (since 2026-12-02): the daemon supervises the helpers**
  (`snapcast_daemon.go`, `DaemonFeeder`; in the daemon, the `sessions` module of
  `gst-snapcast-daemon`). dms asks the daemon, and the daemon starts the helper.
- **With `-snapcastFeeder`: dms starts the helper itself** (`snapcast_feeder.go`,
  `ProcessFeeder`), e.g. to test another build, or without the daemon's sessions.

### The default: dms asks the daemon

1. **Start.** A renderer's `GET` with `Accept: audio/x-snapcast-tcp` for an audio
   item makes dms look up the item's stream, `dms-` + the first 12 hex digits of
   the SHA-1 of the item's path. dms connects to the daemon's socket
   (`$XDG_RUNTIME_DIR/gst-snapcast/daemon.sock`), says `Hello`, and sends
   `OpenSession {stream, path, port, control_tcp_port, url}` (the ports from
   `-snapcastStream`; `url` is the `/res` URL the renderer asked for, optional;
   IPC protocol, `docs/shared-server.md`). If no daemon answers,
   dms starts one (`gst-snapcast-daemon` from `PATH` or `GST_SNAPCAST_DAEMON`, in a
   process group of its own, so that a Ctrl-C for dms doesn't stop it), as
   `snapsink` does.
   - `HEAD` requests only ask: they never open a session.
2. **The daemon starts the helper** with `--paused --port P --control-port C
   <path> <stream>` (and `--item-url <url>` last, if dms sent one): `GST_SNAPCAST_SESSION`, else `gst-snapcast-session` next to
   the daemon's binary (installed together), else from `PATH`. It reads the
   helper's line protocol, waits for `ready` (at most 8 s), and answers
   `SessionOpened {stream, pid, reused}`, or an error (`SessionFailed`: the helper
   can't start, reports `error`, ends first, or speaks another protocol, and is
   then killed). The helper's stderr goes into `daemon.log`.
3. **Reuse.** If a helper already runs for the stream, the daemon answers with its
   session (`reused: true`) at once. That's how a second room joins, and how a
   **restarted dms finds its sessions again**: sessions outlive dms (the user,
   2026-12-02).
4. **Ready, or not.** dms waits at most 10 s for the answer, then answers the
   renderer with the session's URI, or serves the plain media (the room plays
   outside any session, out of sync). gmrender waits up to 15 s.
5. **End.** The helper exits by itself (`--idle-exit`, `--pause-exit`, an error);
   the daemon logs `Session closed … status=…` and forgets the session. The next
   `GET` starts a new helper. The daemon holds each helper's stdin: if the daemon
   ends (or crashes), its helpers end too. A helper keeps the daemon alive, as
   every sender does.

### With `-snapcastFeeder`: dms starts the helper

The contract of `ProcessFeeder`, from before the daemon's sessions:

1. **Start.** On the renderer's `GET`, if no helper runs for the stream, dms
   starts `-snapcastFeeder`'s command with `--paused <absolute file> <stream>`
   appended. A second room asking for the same item finds the running helper and
   joins the same session.
2. **Ready.** The helper builds its pipeline and prerolls it. Then `snapsink` has
   its caps, and the stream exists on the Snapcast server. Now it prints
   `ready <stream>` (the line protocol below). dms waits for it at most **10 s**
   (`ReadyTimeout`). Only then does it answer the renderer with the session's URI,
   which it builds from `-snapcastStream`. That's the guarantee the protocol needs:
   a renderer never gets a URI for a stream that doesn't exist yet. On the host, a
   helper once took 5 s (a network mount).
3. **Not ready.** If the helper exits first, the 10 s pass, or its first line isn't
   `snapcast-session 1` (dms then kills it), dms serves the plain media instead.
4. **Running.** dms logs the helper's protocol lines (`ended`, `closing …`,
   `error …`) and its stderr (`command pause`, `seek to 0:03:48`, warnings). It
   doesn't act on them.
5. **End.** The helper exits by itself: after `--idle-exit` seconds without
   playing (ended or never started), after `--pause-exit` seconds paused, on a
   pipeline error, or when its stdin closes. dms logs `snapcast session closed …
   exit=…` and forgets the session. The daemon removes the released stream 60 s
   later (stream linger).
6. **If dms ends first:** dms holds each helper's stdin open and never writes to it.
   When dms exits (or crashes), the kernel closes those pipes, and every helper
   ends (it logs `closing stdin` if anyone still reads). The first host run
   (2026-12-02) found helpers outliving dms: with dms gone, stderr was closed too,
   and the helper's next log line panicked and hung it. Fixed the same day: writes
   to stderr and stdout never fail the helper; a test closes all three pipes.

### The line protocol, version 1

- **stdout** carries only protocol lines, `<word>[ <text>]`, one per event:

  | Line | When |
  |---|---|
  | `snapcast-session 1` | Always the first line, before anything else |
  | `ready <stream>` | The stream exists on the server; renderers may join it. Once |
  | `ended` | The end of the file: the session is stopped, `play` starts it again |
  | `unheard` | Nobody has listened for `--unheard-pause`: the session is paused and idles (2026-12-02) |
  | `closing <reason>` | A normal exit follows (status 0). Reasons: `idle` (ended or never started), `paused` (`--pause-exit`), `stdin` (the parent is gone) |
  | `error <text>` | A failure; exit status 1 follows (2 for bad arguments) |

- **Compatibility:** readers ignore words they don't know. New words keep the
  version; an incompatible change raises it, and dms refuses a version it doesn't
  know.
- **stderr** is free text for people: commands, seeks, warnings, GStreamer errors.
- **stdin** isn't read in version 1 (it could carry commands later). Its end ends
  the session. So whoever starts the helper by hand must keep stdin open (a
  terminal does; `</dev/null` ends it at once).
- A closed stdout ends the helper too (the reader is gone).

## The control path: how play, pause and seek reach the helper

The renderers, the helper and dms don't talk to each other directly. Everything
goes through the Snapcast server (in the daemon):

```text
control point (BubbleUPnP) --UPnP Pause--> gmrender (room 1)
  gmrender --stream-control "pause"--> snapsrc (room 1's Snapcast client)
  snapsrc --JSON-RPC Stream.Control (TCP 1705)--> Snapcast server (gst-snapcast-daemon)
  daemon --IPC Command (Unix socket)--> snapsink in the helper
  snapsink --bus message "snapcast-stream-control"--> gst-snapcast-session: pipeline PAUSED
  snapsink --IPC Properties (playbackStatus paused, position)--> daemon
  daemon --Stream.OnProperties--> every client of the stream (rooms 1 and 2)
  snapsrc --bus message "snapcast-session"--> gmrender: transport PAUSED_PLAYBACK
```

| Command (`Stream.Control`) | What the helper does |
|---|---|
| `play` | pipeline PLAYING; after the end of the track, first a seek to 0 |
| `pause` | pipeline PAUSED (`snapsink` sends nothing while paused) |
| `playPause` | toggles |
| `stop` | PAUSED and a seek to 0 |
| `setPosition {"position": s}` | a flushing, accurate seek to `s` |
| `seek {"offset": s}` | a seek relative to the current position |
| end of file (EOS) | `snapsink` reports `stopped`; the next `play` starts again from 0 |

Position, duration and playback state come from `snapsink` (published as the
stream's properties), not from the helper's own code.

## Its role in the protocol (`docs/dlna-snapcast-protocol.md`)

The protocol defines what passes between a **renderer** and a **media server**: the
negotiation on the ordinary resource URL, the `snapcast-tcp://` URI, the timeouts,
what a session is, and how it is controlled (Snapcast's `Stream.Control` and
properties). It says what a media server needs (section 5), not how it feeds the
stream.

`gst-snapcast-session` is **one implementation of the media server's feeding side**, the
one dms uses in the PoC. The protocol doesn't know it exists. Any feeder that meets
these requirements will do:
- the stream exists on the Snapcast server **before** the media server answers with
  its URI;
- it publishes position, duration and the playback state (`stopped` at the end);
- it obeys `Stream.Control` (play, pause, seek);
- it ends the session when nobody plays it.

Replacing it (below) changes nothing for renderers or control points.

## Why it should be replaced (in time)

It was built to get the PoC running, and that worked. Its weak points:

| Weak point | Effect |
|---|---|
| ~~**A cargo example**~~ | **Fixed 2026-12-02:** `gst-snapcast-session`, installed and shipped, without the `control` feature |
| **A process per session** | About 17 MB and 5 threads each, plus GStreamer's start-up per track (ready in 0.1–5 s). A helper stays up to `--idle-exit` after its track (two run side by side at every track change) |
| ~~**An informal contract**~~ | **Fixed 2026-12-02:** the line protocol, version 1 (above) |
| ~~**No clean shutdown**~~ | **Fixed 2026-12-02:** a helper ends when its stdin closes, i.e. with its parent (the daemon, or dms with `-snapcastFeeder`) |
| ~~**It can't know the listeners**~~ | **Fixed 2026-12-02:** `snapsink` posts its stream's listener count (`snapcast-stream-listeners`), and the helper pauses a session nobody hears (`--unheard-pause`, `unheard`; next section). It used to play on to its end (finding 5 in `docs/dlna-tests.md`) |
| **Server options per sender** | The daemon takes server-wide options (ports, `buffer-ms`, Snapweb) from the first sender of a port, so every helper must be started with the same ones |
| **GStreamer on the media server** | dms itself is pure Go; the helper brings GStreamer to the server machine |

### Ways forward

1. **Make it a real tool.** **Done 2026-12-02** (the user's choices: a crate of its
   own, the shared server only with dms's values as defaults, stdout for the
   protocol and stderr for the log, dms follows): `gst-snapcast-session`, the line
   protocol above, an exit when stdin closes, and dms uses it without
   `-snapcastFeeder` when it is on `PATH`.
2. **An ffmpeg feeder in dms** (designed in `docs/dlna-design.md`, "Feeding the session,
   later"). dms runs ffmpeg to raw PCM and feeds it into the daemon's Unix socket
   itself (a Go client of the IPC protocol, a few hundred lines). No GStreamer, and
   dms already uses ffmpeg. Seek means restarting ffmpeg. Only if dms upstream wants
   it.
3. **The daemon owns the sessions** (next section). Way a, the daemon supervises
   the helpers: **done 2026-12-02** (the user's choices: sessions outlive dms, which
   finds them again; dms starts the daemon if none runs; `-snapcastFeeder` stays
   for dms starting a helper itself; unheard sessions later, as a step of their
   own).
4. **Unheard sessions.** **Done 2026-12-02** (the user's choices: pause in place and
   idle 120 s, after 5 s without listeners; the count in `snapsink`, for every
   application, not only in the daemon). How it works:
   - The engine counts each stream's listeners: connected clients in a group that
     plays it, from the server's status after each event that may change them (and
     every 2 s). `StreamHandle::on_listeners` reports each change.
   - In the shared server, the daemon counts and sends `Listeners` to a sender that
     asks for them (`docs/shared-server.md`, IPC protocol).
   - `snapsink` posts each count as the element message `snapcast-stream-listeners`
     (fields `stream`, `listeners`).
   - The helper starts a timer at 0. After `--unheard-pause` it emits `unheard`,
     pauses (if playing), and closes after `--idle-exit`. A listener that comes back
     makes a pause a pause again (`--pause-exit`); a `play` resumes. **Since
     2026-12-13 both start the session again at the beginning** (the user, after
     host test 31: BubbleUPnP chose an item again a minute after the last room had
     left it, and the room began at 1:06 instead of 0:00; after a Stop, UPnP
     expects the start). Until then a room's `play` for the same item within the
     idle time resumed where nobody heard it any more. A room that pauses stays a
     listener, so its pause never gets here; a room back within the 5 s still
     joins the running session.
   - The daemon logs the counts (`Stream listeners stream=… count=…`; the stream since 2026-12-04) and the helper's
     `unheard` (`Session … event=unheard`).

## Could it be part of `gst-snapcast-daemon`?

**Yes, it's feasible, and probably the best end state for "normal" users.** But not
by moving the helper's code in as it is.

- **The obstacle:** the daemon is **GStreamer-free by design** (`docs/architecture.md`,
  `docs/shared-server.md`): a small binary around the engine, which itself must
  never depend on GStreamer. `gst-snapcast-session` *is* GStreamer (decoding, converting,
  seeking).
- **Three ways in:**

  | Way | How | For | Against |
  |---|---|---|---|
  | **a. The daemon supervises helpers** (**done 2026-12-02**) | dms asks the daemon over its socket (`OpenSession {stream, path, …}`); the daemon starts and supervises `gst-snapcast-session` | Clean lifecycle (the daemon owns the sessions); the daemon knows the listeners and could pause or end unheard sessions; dms only needs the socket, not the helper's path | Still a process per session with GStreamer; a new IPC request |
  | **b. The daemon decodes in Rust** | Decoding with `symphonia` (pure Rust: FLAC, MP3, AAC, Vorbis, WAV, ALAC, …), resampling with `rubato`, pacing on `CLOCK_MONOTONIC` as `snapsink` does; dms sends `Open {stream, path}` | One process for all sessions, no GStreamer on the server, small memory; the daemon knows the listeners; sessions start in milliseconds | Fewer formats than GStreamer (no Opus, for example); seeking and gapless are ours to get right; decoding code in the daemon (behind a feature, so the lean daemon stays lean) |
  | **c. GStreamer in the daemon** | The helper's pipeline moves in | Every format | Breaks the daemon's rule (GStreamer-free), and with it the reason the daemon is small and the engine's path upstream. **Rejected** |

- **Both a and b need:** a Go client in dms for the daemon's socket (`Hello`, then
  `Open`), the same small client that the ffmpeg feeder would need; and the daemon
  must be able to read the media files (it runs as the same user as dms, which is
  the normal case).
- **Effort:** a is one to two days; b is several days (decoding, seek, the end of
  the track, tests).
- **Suggestion:** first way 1 above (a real tool, done 2026-12-02), then a (done
  2026-12-02), which keeps GStreamer
  and fixes the lifecycle and the unheard sessions. b only if a process per session
  turns out to be a problem (small machines), or the server should not need
  GStreamer at all.

## Snapweb in this setup

Snapweb (Snapcast's web UI) isn't served in the DLNA setup today.

**Why:** the daemon has the control API and the web server built in, but it takes
the server-wide options from the first sender of a port. `gst-snapcast-session` passes
only `control-port` to `snapsink`, so the daemon opens JSON-RPC on TCP 1705 (which
the renderers use), but no HTTP port and no Snapweb.

**To serve it** (about an hour, plus a test):
1. `gst-snapcast-session`: two options, `--http-port PORT` and `--snapweb-dir DIR`, passed
   on to `snapsink`'s `http-port` and `snapweb-dir` properties (it has them).
2. dms: no code change; the options go into `-snapcastFeeder`:
   `-snapcastFeeder "gst-snapcast-session --http-port 1780 --snapweb-dir $HOME/.local/share/snapweb"`.
   Every helper gets the same options, as required.
3. Snapweb's files: `scripts/fetch-snapweb.sh`.

Then Snapweb shows the `dms-…` streams with their titles and positions, the rooms
and their volumes, and play and pause from Snapweb work (the helper obeys, gmrender
follows).

**To make it good** (more work; the details are in `docs/dlna-design.md`, "Snapweb in this
scenario"):
- the rooms' names: gmrender sets `snapsrc`'s `client-name` to its friendly name
  (small);
- the volume set in Snapweb survives the next track: **done for rooms on
  `pulsesink`** (one volume per room, finding 12, 2026-11-29); with
  `pipewiresink` it waits for a volume patch there (`docs/pipewire.md`, section 2);
- **groups:** `snapsrc` joins a session by setting its *group's* stream, so rooms
  grouped in Snapweb drag each other along. Decide first whether groups become
  follow groups (`docs/dlna-design.md`), a day or more with the follow design;
- Snapweb's in-browser player needs WebSocket audio, which snapcast-rs doesn't have.

With ways a or b (the daemon owns the sessions), the daemon itself could be started with the HTTP port
and Snapweb's directory (its own options instead of the first sender's). That would
be the cleaner place for it.
