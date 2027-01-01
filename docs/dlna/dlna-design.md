# DLNA/UPnP with Snapcast streams (design)

Status: **agreed** (2026-11-24); the way the session is offered changed twice after
tests with BubbleUPnP. Since **2026-11-27** it is **HTTP content negotiation on the
item's ordinary resource**, with `snapcast-tcp` as the name of the transport.
**PoC steps 1 to 4 are done, and step 5 is under way** (2026-11-28):

- `snapsrc` plays `snapcast-tcp://` URIs and joins the session's stream.
- dms answers the negotiation, and feeds a session per item.
- gmrender asks before playing, and plays the session.
- Pause, Seek, position, volume and the end of a track go through the session.

- Two renderers in one session work (devcontainer, SOAP).
- On the host, 40 minutes of an album with a session per track passed (2026-11-28,
  test 12). The run found dead streams piling up on the daemon, fixed the same day:
  a released stream is removed after a linger time (60 s).

Next: tests 13 (two renderers, one control point each: BubbleUPnP follows only one
renderer) and 14 (a night of playing) on the host. The findings so far and their
proposed solutions are in [dlna-tests.md](dlna-tests.md), "Findings".

The wire protocol, for anyone implementing it in another server or renderer, is in
[dlna-snapcast-protocol.md](dlna-snapcast-protocol.md). Tests are in
[dlna-tests.md](dlna-tests.md). What the control points we tried (BubbleUPnP,
tutonaut) do wrong or differently: [dlna-controllers.md](dlna-controllers.md).

Targets for the proof of concept:

- the media server [dms](https://github.com/anacrolix/dms) (Go);
- the renderer [gmrender-resurrect](https://github.com/hzeller/gmrender-resurrect)
  (C, GStreamer).

Both are used at home and work there. Background:
`docs/gstreamer-plugins/dlna-rs-gstreamer-1.md` (the original idea of a Snapcast URI
and `snapsrc` in gmrender).

## Goal

Synchronized playback on several DLNA renderers, driven by ordinary DLNA control points,
with as little new protocol as possible:

- The **media server** offers a Snapcast session for an item, next to the media
  itself.
- **Negotiation** decides what a renderer gets. A renderer without Snapcast support
  gets the media, as it does today.
- Renderers that get the same item play **one shared session**, in sync.
- **Control points stay as they are.**

## Decisions

From 2026-11-24 (the user), with later changes marked:

1. **The media server provides the stream**, not a renderer: it is the media server's
   job to give the renderer a URL for the media, and to serve the media itself when
   needed (transcoding). A Snapcast session is one more such offer. (A gmrender instance
   with `snapsink` as its output, as a "virtual renderer", was discussed and rejected:
   it works around DLNA instead of using it.)
2. **Negotiation decides, and the media is the fallback.** *Changed 2026-11-27:* it
   is HTTP content negotiation on the resource URL, not `protocolInfo`, because
   control points pass on only what they know (see "How we got here"). Format details
   aren't negotiated: the Snapcast stream announces its codec and format to each client.
3. **The control point starts and pauses the stream**, as in any DLNA use case.
4. **Pause and seek are global:** they act on the session, for all renderers in it.
5. **A second renderer joins** a running session.
6. **The URI** names host, port and stream (and the control port). An initial volume
   was considered and dropped: it would be the same for every room, and the Snapcast
   server already remembers each room's volume.
7. **dms uses GStreamer for the PoC** for Snapcast sessions; ffmpeg stays for
   everything else. *Changed 2026-11-27:* not in-process through `go-gst`, but as a
   helper process per session (`session-sender`, now `gst-snapcast-session`, GStreamer with `snapsink`) behind a
   `SessionFeeder` interface, so dms stays pure Go. *Changed 2026-12-14:* the
   daemon runs the helpers, and dms's part is a `dms.Representation` (the package
   `dlna/dms/snapcast` on the fork's branch `aanno/snapcast-on-representation`). See
   "Feeding the session".
8. **The renderer must know the new type and prefer it.** *Since 2026-11-27:* a
   renderer with sessions enabled (gmrender `--snapcast-sessions`) asks for a
   session first and plays it whenever the server offers one.
9. **Video with the audio split off** (video to a TV, audio as Snapcast to several
   devices) is a valid scenario. It is designed for here but comes after audio.
10. **Naming** (2026-11-27): not plain "snapcast" but the transport, `snapcast-tcp`:
    the URI scheme `snapcast-tcp://`, the MIME type `audio/x-snapcast-tcp`.
    `snapcast-ws` is reserved for Snapcast over WebSocket.
11. **Transport variants** (2026-11-27): the renderer's `Accept` header lists the
    transports it can play, and the server picks one. The renderer's list comes from
    the GStreamer registry (URI handlers). The server's list comes from its Snapcast
    server, by hand in the PoC, later published by `snapsink`.
12. **One session per item, Stop leaves, the item's own sample rate** (2026-11-24):
    see "Sessions".

## Roles

| Role | DLNA | Here | Changes |
|---|---|---|---|
| Media server | ContentDirectory, HTTP | dms | Answers the negotiation; feeds the session into the Snapcast server |
| Snapcast server | none | `gst-snapcast-daemon` on the media server's machine | Serves the sessions (started by `snapsink`) |
| Renderer | AVTransport, RenderingControl, ConnectionManager | gmrender + `snapsrc` | Asks for a session; plays `snapcast-tcp://` URIs; maps actions to the session |
| Control point | Browse, picks the resource, Play/Pause/Seek | BubbleUPnP, any | **None** |

## Offering the session

Details: [dlna-snapcast-protocol.md](dlna-snapcast-protocol.md). In short:

1. The listing is unchanged: the item has its ordinary `http-get` resource.
2. The control point sends that URL to the renderer, as always.
3. Before playing it, the renderer sends a `HEAD` request for it with
   `Accept: audio/x-snapcast-tcp` (one MIME type for each transport it can play).
4. A media server that offers a session answers with that `Content-Type`. The
   renderer then sends a `GET` with the same header and gets the session URI
   (one line):

   ```text
   snapcast-tcp://<host>[:<port>]/<stream>[?control=<port>]
   ```

   | Part | Default | Meaning |
   |---|---|---|
   | `host` | (required) | The Snapcast server (the media server's machine), name or IP |
   | `port` | `1704` | Its stream port |
   | `stream` | (required) | The Snapcast stream (= the session), percent-encoded |
   | `control` | port + 1 | Its JSON-RPC port, to join the stream (and later to send Play/Pause/Seek) |

5. The renderer plays that URI. `snapsrc` connects and joins the stream.
6. Any other server answers the `HEAD` with the media's type, and the renderer plays
   the URL as usual.

The renderer's `GET` is also dms's cue to **open the session**. That makes sessions
on demand simple (below).

### How we got here

| Date | Design | Result with BubbleUPnP (DLNA test) |
|---|---|---|
| 2026-11-24 | A second `<res>` with its own protocol, `snapcast:*:audio/flac:*`, listed first by dms and by the renderer | Never sent to the renderer, no fallback (tests 1, 7) |
| 2026-11-25 | A second `<res>` as `http-get` with its own MIME type `audio/x-snapcast`, whose URL answers with the session URI | Never sent either (test 8, confirmed 2026-11-27) |
| 2026-11-27 | The same with a type BubbleUPnP knows (`audio/flac`, `audio/x-scpls`) | Reaches gmrender (tests 9a, 9b). But any renderer would get the one-line answer instead of music, and nothing in the DIDL can mark it as a session |
| 2026-11-27 | **Content negotiation on the ordinary resource** | Nothing changes for the control point; built and tested by hand (PoC step 2) |

Other findings from those tests:

- BubbleUPnP sends its own DIDL in `CurrentURIMetaData`, with only the chosen
  `<res>`. It rewrites the fourth protocolInfo field.
- Before sending a URL to the renderer, BubbleUPnP probes it once.
- It may reach dms over IPv6, so dms answers with an address the Snapcast server
  listens on (IPv4 if the interface has one).
- No other control point worked here (test 4), so the design must work with
  BubbleUPnP.

## Sessions

**A session is one Snapcast stream.** All renderers playing it play the same audio at
the same moment; that is what the Snapcast server does.

**Stream name per item** (`dms-<hash of the item id>`): every renderer given the same
item joins the same session. Playing the same item in two rooms independently is
therefore not possible, and not needed (2026-11-24). The sample rate is the item's own
(dms does not resample; Snapcast clients resample to their device anyway). The default
codec is `flac`: lossless, about half of PCM's bit rate, and safer over Wi-Fi.

### How a session runs

Built on the renderer's side (steps 2 and 3). dms opening and feeding a session per
item is step 4; until then, `make dlna-session` stands in for it.

```text
control point        renderer A / B (gmrender + snapsrc)          dms (+ snapsink, daemon)
   │ Browse ───────────────────────────────────────────────────────────────────▶ │
   │ SetAVTransportURI(http://nas:1338/res?path=song.flac) ──▶ A                  │
   │                      A: HEAD/GET, Accept: audio/x-snapcast-tcp ───────────▶ │
   │                                         opens session dms-3f9a1c (paused) │
   │                      A ◀── snapcast-tcp://nas:1704/dms-3f9a1c?control=1705  │
   │                      A: connect 1704, Group.SetStream(dms-3f9a1c)            │
   │                      A: STOPPED (session ready)                              │
   │ Play ──────────────▶ A: Stream.Control play ─────────────────────────────▶ │
   │                                                  ◀────── audio from position │
   │                      A: PLAYING (follows the session's playback state)       │
   │ SetAVTransportURI + Play ──▶ B: same item → same session, already playing    │
   │ Pause ─────────────▶ B: Stream.Control pause ────────────────────────────▶ │
   │                      A and B: PAUSED (Stream.OnProperties)                   │
```

- **Start (decision 3):** the control point's `Play` on a renderer becomes
  `Stream.Control play` on the session. dms starts feeding.
- **Pause and seek (decision 4)** on any renderer become `Stream.Control pause` and
  `Stream.Control setPosition`, so they act on the whole session. Every renderer in the
  session follows the session's playback state (`Stream.OnProperties`) and reports it
  through its own AVTransport events. A control point that only knows renderer A
  therefore also sees a pause that came from B.
- **Join (decision 5):** `Play` on a session that is already playing changes nothing.
  The renderer simply joins in.
- **Stop is local** (decided 2026-11-24): `Stop` makes that renderer leave the
  session; the others go on playing. Pause is for the whole session; Stop is how one
  room drops out. When the last renderer has left and the session is paused or
  stopped, dms closes it after a while (idle timeout).
- **End of the track:** dms reports playback `stopped`, every renderer goes to STOPPED,
  and the control point moves on as usual, by `SetAVTransportURI` with the next item
  (or `SetNextAVTransportURI`). Each renderer is told separately but gets the same next
  item, so they meet again in the next session. A renderer that arrives a few hundred
  ms later misses only the first moment, then plays in sync.

### Latency of control

Snapcast clients hold up to `buffer-ms` of audio (default 1000 ms) that the server
already sent. The protocol has no "discard what you have" message. So pause and seek
take effect only after up to `buffer-ms`: what is already buffered still plays. That's
acceptable for music. A smaller `buffer-ms` for these sessions shortens it, and a flush
would be a Snapcast protocol extension (later, if at all).

### Mapping of the renderer's actions

| UPnP action | On the renderer | On the session |
|---|---|---|
| `SetAVTransportURI(http://…)` | Negotiation; with a session: `snapsrc` connects and joins the stream | Opened by dms on the `GET` (step 4) |
| `Play` | starts or resumes the session; playbin plays | `Stream.Control play` (no-op when playing) |
| `Pause` | playbin keeps playing (silence) | `Stream.Control pause` |
| `Seek(REL_TIME)` | nothing locally | `Stream.Control setPosition` |
| `Stop` | leaves the session (playbin to READY), forgets its state | none (closed when idle; if every room left, the helper pauses after 5 s and then idles, `docs/session-sender.md`) |
| `GetPositionInfo` | the session's position (extrapolated between updates) and duration | from the stream's properties |
| `GetTransportInfo` | follows the session: paused or resumed elsewhere moves the state | from the stream's properties |
| end of the track | `stopped` after `playing` counts as EOS: the next URI, or STOPPED | the sender reports `stopped` |
| `Next`/`Previous` | as today (the control point's playlist) | none |
| RenderingControl `SetVolume`/`SetMute` | this room only | `Client.SetVolume` of this renderer's client, with the control point's 0..100 level as percent. With a sink that has a volume (`pulsesink`, since 2026-11-29): one volume per room, the server's volume becomes the stream's volume (pavucontrol), a change there goes back to the server and the control point, and Play sends nothing (`docs/dlna/dlna-tests.md` finding 12). Otherwise playbin stays at full volume, `snapsrc` applies it, and it is sent on every Play (finding 6) |

All of this is built (steps 2 and 3, `docs/dlna/dlna-tests.md` test 11).

The renderer keeps reporting the control point's URL as `AVTransportURI`, never the
session URI.

## Media server side (dms)

### The negotiation (built)

`dlna/dms/snapcast.go` in the fork:

- `-snapcastStream <uri>` gives the session URI for a transport. It can be repeated,
  once per transport. `{host}` stands for this machine, and `{stream}` for the item's
  stream (`dms-<hash of its path>`).
- A request for an audio item's `/res` whose `Accept` header names one of those
  transports gets the best match instead of the media.
- Without `{stream}`, every item points at one fixed stream that something else
  feeds (e.g. `make dlna-session`, as in tests 10 and 11).

### Feeding the session (built, PoC step 4)

In the fork's branch `aanno/snapcast-on-representation` (since 2026-12-14; before,
`aanno/fixes`, now frozen): the package `dlna/dms/snapcast`, a `dms.Representation`
(dms PR #205's interface: dms's core does the negotiation, the representation
answers with the session URI). How to run it (options, building and placing the
helper, logs, troubleshooting): `dlna/dms/README-snapcast.md`.

Feeding is scoped to the session feed only, not to all of dms's media handling (the
user asked whether the whole backend could be configurable, 2026-11-27). Probing,
transcoding and thumbnails are ffmpeg/ffprobe throughout dms, and abstracting all of
that would be a large refactor with little gain.

**The daemon feeds the sessions** (since 2026-12-02): on a renderer's `GET`, dms asks
the Snapcast daemon (`OpenSession`), which starts and supervises a helper per session,
and sessions outlive dms (`docs/session-sender.md`, "dms asks the daemon"). The PoC's
first way, `ProcessFeeder` (`-snapcastFeeder`: dms ran the helper itself), is gone
since 2026-12-14 (the user).

- **One helper process per session.** The daemon starts it with `--paused <file>
  <stream>`, waits for the helper's `ready <stream>` line (its line protocol,
  `docs/session-sender.md`), and answers dms, which answers the renderer.
- **Reuse:** a second `GET` for the same item finds the session running and gets the
  same URI. That's how a second room joins.
- **Logging:** the helper's protocol lines and its stderr go into the daemon's log.
- **Fallback:** if the session can't be opened within 10 s, the renderer gets the
  media.
- **The helper** is `gst-snapcast-session` (`crates/gst-snapcast-session`, since
  2026-12-02; before, `snapsink`'s example `session-sender`). `make install` puts it
  next to the daemon, where the daemon finds it; all about it: `docs/session-sender.md`. It plays the file through GStreamer into
  `snapsink stream=<stream> mode=shared`, so all sessions share the daemon's server
  on one port.
- **The helper handles the session's control itself:**

  | Session | In the helper |
  |---|---|
  | `Stream.Control` from a renderer | `snapsink` posts `snapcast-stream-control` on the bus; the helper acts on it |
  | play, pause, playPause | pipeline PLAYING or PAUSED (paused, `snapsink` sends nothing) |
  | seek (`setPosition`, `seek`), stop | a flushing seek (stop: pause, back to 0) |
  | position, duration, playback state | `snapsink` publishes them (step 3) |
  | end of track | EOS: `stopped`; `play` starts again from 0 |
  | idle | `--idle-exit SECS`: the helper exits when the session hasn't played that long (ended or never started); `--pause-exit SECS` (default 30 min) for a paused session |

Why a process, not `go-gst` in dms (the plan until 2026-11-27):

- The only published go-gst versions were `v0.0.1`–`v0.0.4`, the newest two days
  old: a fresh restart of the bindings.
- It would also have brought cgo and GStreamer headers into dms.
- The original reason for in-process (dms must see `snapsink`'s bus messages) is
  gone, because the helper acts on them itself.

Tested in the devcontainer (SOAP, 2026-11-27):

- two items became two sessions;
- a second room (`playbin` with the session URI) joined the first item's session;
- pause in one room paused both;
- after Stop, one room moved on to the second item while the other stayed on the
  first;
- tracks ended (`stopped`, gmrender STOPPED), and the sessions closed after the idle
  time.

The helper always runs `snapsink mode=shared`: in `mode=auto`, `snapsink` would fall
back to an embedded server when the daemon can't be reached, the first session would
hold the port, and the next couldn't bind it. `shared` fails loudly instead.

### How dms plugs in: no GStreamer in the media server

dms (Go) uses all of this without GStreamer, cgo or Rust in it (2026-12-03). The
GStreamer part is in `gst-snapcast-session`, which the daemon starts. dms only:

1. answers the negotiation on `/res` with the session's URI (`snapcast/snapcast.go`,
   through dms's representations);
2. names a stream per item;
3. opens the session through the daemon's socket (`snapcast/daemon.go`, about 200
   lines). That is two frames: `Hello`, then `OpenSession {stream, path, port,
   control_tcp_port, url}` → `SessionOpened` or `Error`. If no daemon answers, dms
   starts one.

dms is not in the control path, and it tracks no rooms. So **the daemon is the
integration point for media servers without GStreamer**: minidlna, Jellyfin or a
Python server would do the same three things. What has to be done, for users and for
other media servers: `dlna/dms/README-snapcast.md`, "How dms plugs into
gstreamer-snapcast-rs". The next step in that direction is the ffmpeg feeder
(next section), which would also take GStreamer out of the session's feed.

### Feeding the session, later: ffmpeg and the daemon socket

A second way to feed sessions, without GStreamer. dms already transcodes with ffmpeg. For a
Snapcast session it would run ffmpeg to raw PCM at the item's rate and feed it into the
daemon over its Unix socket (`docs/shared-server.md`, the IPC protocol): `Hello`,
`Acquire`, then `Pcm` frames, `Properties` for title, artist, album, duration, position
and playback state, and `Command`s back for play, pause and seek. The protocol is
small (a frame is type, length and payload; control messages are JSON). A Go client is
a few hundred lines, and would be the first producer of the daemon that is not
`snapsink`.

- **Timestamps:** each `Pcm` frame carries its capture time on `CLOCK_MONOTONIC`
  (`golang.org/x/sys/unix.ClockGettime`). dms paces the feed in real time, as
  `snapsink` does.
- **Seek:** restart ffmpeg at the new position (`-ss`), report the new position.
- **Pause:** stop feeding, report `paused`. The session stays open.
- **Daemon:** dms runs on the same machine and as the same user as the daemon (the
  socket is private to the user), and starts it if needed, as `snapsink` does
  (`GST_SNAPCAST_DAEMON` or `PATH`). As a system service, both run under dms's service
  user.

Only if the PoC succeeds and dms upstream is interested.

### Sessions on demand

A session must exist before a renderer can join it, but dms cannot create one for every
item it lists (a folder can hold hundreds). With content negotiation, **the renderer's
`GET` tells dms which item to open** (built, above). The session closes itself when it
hasn't played for a while (the helper's idle exit).

This replaced the earlier plan (2026-11-24), in which the daemon asked dms to open
unknown streams: a daemon IPC v3 (`Provide`/`Open`/`Close`) and a "streams on demand"
hook in snapcast-rs. Neither is needed.

### Which transports (later)

dms must know which transports its Snapcast server serves, and on which ports. In the
PoC it gets them by hand (`-snapcastStream`, once per transport). Later, `snapsink`
(or the daemon) should publish them: for example, a read-only property with one URI
template per transport the server listens on. dms then needs no configuration
beyond turning sessions on.

## Renderer side (gmrender + snapsrc)

How to run it, how gmrender plugs into `snapsrc` (only GStreamer's own interfaces:
a URI scheme, properties, action signals, a bus message), its code, and why it has
more code than dms: `dlna/gmrender-resurrect/README-snapcast.md`.

### Built (PoC step 2)

- **`snapsrc`:**
  - It is the `GstURIHandler` for `snapcast-tcp://` (`src/snapsrc/uri.rs`), so
    `playbin` picks it by itself.
  - The URI sets the properties `host`, `port`, `stream` and `control-port` (since
    2026-12-15 the same as the `uri` property; those four are deprecated).
  - With `stream` set, the engine's client joins that stream via JSON-RPC
    (`Server.GetStatus` to find its group by its client id, then `Group.SetStream`).
    It does this after every (re)connect and retries for a few seconds
    (`gst-snapcast-engine`, `src/client/join.rs`).
  - Test: `control.rs`, `playbin_plays_a_snapcast_tcp_uri_and_joins_its_stream`.
- **gmrender** (`src/snapcast_session.c`, option `--snapcast-sessions`):
  - Before an `http://` URI goes to the output (`output_set_uri`,
    `output_set_next_uri`), gmrender runs the negotiation and hands the
    `snapcast-tcp://` URI to `playbin` instead.
  - Its `Accept` header lists the transports whose URI scheme an installed GStreamer
    source handles. Without `snapsrc`, it doesn't negotiate at all.

### Built (PoC step 3)

- **`snapsrc` follows the session** (module docs, "Sessions"):
  - The engine keeps the control connection open after the join (`client/session.rs`).
    It follows the stream's properties (`Stream.OnProperties` and friends), and
    `snapsrc` posts them as the element message `snapcast-session`: playback status,
    position, duration, title, artist, album, what the stream accepts. Title,
    artist and album also go downstream as tags (2026-11-29, `docs/pipewire.md`
    section 1).
  - Commands go the other way through action signals: `stream-control(command,
    params)` (`Stream.Control`) and `set-server-volume(percent, mute)`
    (`Client.SetVolume`).
  - While paused, the session sends no audio, and `snapsrc` outputs silence marked
    GAP (F5).
- **`snapsink` reports what a renderer shows:**
  - the position: whole seconds of stream time, minus its buffer, so it's what
    listeners hear;
  - the duration: from the tags, or else a query upstream;
  - `stopped` after EOS.
- **gmrender** (`output_gstreamer.c`) has a small branch for "the source is a
  session": the mapping table above. A pause or resume elsewhere moves its transport
  state (new output feedback `PLAY_PAUSED`/`PLAY_RESUMED`).
- **The stand-in sender** `make dlna-session` (then `snapsink`'s example
  `session-sender`, now `gst-snapcast-session`) plays a file into a stream and obeys play, pause, seek and stop,
  as dms's feeder will.

Known limits:

- Gapless `SetNextAVTransportURI` into a session **hangs gmrender**: silent on the
  next track while it reports `PLAYING` (2027-01-01, `docs/claude/gapless-todo.md`).
  Without gapless (BubbleUPnP's default), the next track starts after `stopped`.
- Pause and seek take effect after up to the Snapcast buffer ("Latency of control").
- The level sounds a little different in a session than with gmrender's own volume.
  gmrender maps 0..100 to −60…0 dB; `snapsrc` uses the C++ snapclient's curve
  (since 2026-11-27, test 11d), e.g. 50 ≈ −12 dB there vs −20 dB in gmrender.

Licenses: gmrender is GPL-2.0-or-later (the source headers). Loading the GPL-3.0-only
`snapsrc` into it is compatible; the combination is GPL-3.0. dms is BSD-3-Clause and
does not link anything of ours (it talks to the daemon over a socket).

## Following a room to the next track (design, not built)

Status: **design only** (2026-11-28). Whether and when to build it is open. The
current state is acceptable for now. The problem is in `dlna-tests.md`, "Findings"
8.

### The problem

A session is one track. At its end, each renderer asks *its own* control point
for the next one. Room 1's control point (BubbleUPnP, with the album queued) goes
on. Room 2 was joined by a second control point without that queue, so it stops.
Plain DLNA control points know nothing about other rooms, so they can't fix this.

Today's workaround is the same queue on both control points (test 13). It works,
but a skip or reorder on one control point splits the rooms.

### The idea

Room 2 follows room 1, the way Snapcast groups rooms anyway: the server moves the
listeners of the ended session onto the next one.

1. **The leader:** a room that asks for the next item soon after its session ended.
   Its control point picked the track.
2. **Followers:** the session's other rooms that haven't asked for anything else
   since it ended.
3. **dms moves the followers** to the new session's stream (`Group.SetStream`)
   before it answers the leader. The new session starts paused, and the leader's
   Play starts it for everybody, so the rooms start together.
4. **A follower's gmrender stays in the session for a while** after it ended. When
   the server moves it to another stream, it plays along and tells its control
   point what it plays now.

A room's own choice always wins. If room 2's control point sends an item, room 2
plays that, as today, and it's no follower any more.

### Who is in a session: the client id

dms needs to know which Snapcast client belongs to which renderer. IP addresses
aren't enough: two rooms can run on one machine (as in test 13).

- **snapsrc** gets a read-only property `client-id`: the id it gives the Snapcast
  server (host id or MAC, plus `#<instance>`). It is known once the element runs.
  For the negotiation, before playback, gmrender gets it from a snapsrc instance
  made for that purpose, or from the last session.
- **gmrender** sends it with the negotiation: `Snapcast-Client-Id: <id>` on the
  `HEAD` and `GET`. It's an optional header; a server that doesn't know it ignores
  it.
- **dms** records the client ids that asked for each session: its participants.

### dms

- **When a session ended:** the helper prints `end of the track` at the end of the
  file. dms already reads its output, so it notes the time per session.
- **The rule, on a GET from client X for item B:**
  1. X's last session A ended less than the follow window ago (30 s; BubbleUPnP
     took up to 6 s to send the next track in test 12).
  2. The followers are A's participants other than X that haven't asked dms for
     anything since A ended.
  3. dms opens B's session, as today.
  4. For each follower whose group still plays A's stream, dms sends
     `Group.SetStream(group, B's stream)` over the JSON-RPC control port. dms
     takes the port from `-snapcastStream`'s `control=`.
  5. dms answers X.
- **JSON-RPC in Go:** `Server.GetStatus` (groups and their clients) and
  `Group.SetStream`, over TCP. A few dozen lines; dms stays pure Go. It would sit
  in the package `dlna/dms/snapcast`.
- **A switch:** `-snapcastFollow` (default on), to turn it off.
- **The item's URL for the follower:** the helper publishes it in the stream's
  metadata, as `url`: dms passes `--item-url <the /res URL>` to the helper. A
  follower reports that URL to its control point.

### snapsrc and the engine

- **Follow the group's stream.** Today the session follows the stream named in
  the URI. Instead, it follows whatever stream its group plays:
  - on `Group.OnStreamChanged` for its group, or a `Server.OnUpdate` showing
    another `stream_id`, it switches to that stream's properties;
  - after a reconnect it rejoins the stream it last played, not the URI's.

  The audio needs no change: the Snapcast server sends the new stream on the same
  client connection, in sync with the leader.

  A simpler way to notice the move (2026-11-29, not decided): our server sends
  each client its stream's name and metadata on the audio connection whenever its
  group changes stream (way d in `docs/pipewire.md`, section 1). Then the client
  learns about the move on the connection that carries the new stream, with no
  group notifications on the control connection.
- **The `snapcast-session` message** gets a field `stream` (the stream it follows
  now) and `url` (from the stream's metadata, if any).
- Tests in `client/session.rs` (a move, then properties of the new stream; a
  reconnect after a move), and a snapsrc integration test with two streams.

### gmrender

- **At the end of a session with no next URI:** today gmrender reports STOPPED and
  leaves (playbin to READY). In follow mode, it reports STOPPED to UPnP (so a
  control point with a queue still moves on), but it **stays connected** for the
  follow window (30 s): playbin keeps playing silence.
- **If the server moves it within the window:** when snapsrc reports another
  `stream` that is playing, gmrender follows:
  - `TransportState` PLAYING;
  - `AVTransportURI` and `CurrentTrackURI`: the item's URL from `url`, never the
    session URI (as today);
  - `CurrentTrackMetaData`: title and duration from the session;
  - position, pause, seek and volume as for any session.
- **Otherwise:** after the window, it leaves, as today.
- **Its own control point always wins:** a `SetAVTransportURI` or Stop ends
  following at once.
- **A switch:** `--snapcast-follow` (default on with `--snapcast-sessions`).

### Cases

| Case | What happens |
|---|---|
| Room 1 (queue) at the end of A; room 2 has no queue | Room 1 asks for B; dms moves room 2 to B; both start with room 1's Play |
| Both rooms have the same queue | Room 1 asks for B and moves room 2. Room 2 then asks for B itself and is already in it. Nothing changes |
| Room 2's queue has C | If room 2 asks for C first, it isn't a follower. If room 1 asks first, room 2 is moved to B, then its own request takes it to C. Its own choice wins either way |
| Room 1 stops (Stop) during A | Room 1 leaves; room 2 plays A to its end. Nobody asks for a next item, so room 2 stops after the window |
| The leader's control point needs longer than the window | No move; room 2 stops, as today |
| A room's control point is BubbleUPnP and sees its renderer play a track it didn't send | BubbleUPnP shows the new URI from the event. It may treat it as playback started elsewhere. To check in a test |
| Both rooms ask for different items at the same moment | Each is the other's follower only if it asked for nothing since A ended: whoever asks second has asked, so it isn't moved |

### Alternatives considered

- **One stream per group of rooms, not per item:** dms feeds the leader's next file
  into the same stream, so followers just stay. But the session is then no longer
  "the item": a room joins an item by asking for it (decided 2026-11-24), and
  dms can't tell who leads which stream without the same client ids. Rejected.
- **Renderers talking to each other:** gmrender instances coordinating over the
  LAN. That duplicates what the Snapcast server already does (groups, streams).
  Rejected.
- **Moving rooms by hand in Snapweb:** works today, but per track, since every
  track is a new stream. Not a solution.
- **A control point that drives several renderers:** right in principle, but
  needs a new control point. The design above works with any control point.

### What it would take

| Where | Change |
|---|---|
| engine `client/session.rs`, snapsrc | Follow the group's stream; `client-id` property; `stream` and `url` in the message; tests |
| `gst-snapcast-session` | `--item-url`, published as the stream's metadata `url` |
| dms (fork) | Participants per session, the end time, the follow rule, JSON-RPC `Group.SetStream`, `-snapcastFollow`; tests with a fake control port |
| gmrender (fork) | `Snapcast-Client-Id` header; stay in the session after its end; follow a move; report URI and metadata; `--snapcast-follow` |
| `dlna-snapcast-protocol.md` | The optional header and the follow behaviour, for other implementers |
| `dlna-tests.md` | A test: BubbleUPnP plays an album on room 1; room 2 joins one track from tutonaut and follows the album |

About a day of work, most of it in gmrender (the states around the end of a
session) and in testing.

### Alternative: a relay in gmrender

**Frozen (the user, 2026-12-12):** the standalone `dlna-relay` replaces it
(`docs/dlna/dlna-relay.md`, part 3 compares the two); `aanno/relay` stays as it is, and
isn't offered upstream for now. The rest of this section is its history.

Proposed by the user (2026-11-28). It fits the idea of DLNA: a home audio and video
setup made of plain devices that work together.

**Built (2026-12-04)** on the gmrender branch `aanno/relay`, from upstream master
and without any Snapcast code, as an upstream PR candidate. It is not merged into
`aanno/fixes` yet. Usage: gmrender's `INSTALL.md`, "--relay, --relay-to and
--relay-except". What was built, where it differs from the design below:

- **Commits:**
  1. observers of the AVTransport actions (`struct transport_observer`);
  2. `controls_are_shared()` in the output module;
  3. Seek accepts fractions of a second;
  4. the relay;
  5. two masters: the later one steps down and follows (first: they left each other
     out; changed after host test 26);
  6. `INSTALL.md`.
- **Separation:**
  - The rules (`upnp_relay.c`) talk to renderers only through `struct
    relay_target`, a struct of function pointers, C's version of a trait.
  - `upnp_relay_target.c` implements it with SSDP discovery and SOAP.
  - `test_relay` (`make check`, 16 tests) implements it with fake renderers.
- **Followers:** discovery from the start (`UpnpSearchAsync` every 60 s, ALIVE and
  BYEBYE). `--relay-to` and `--relay-except` take friendly names or UDNs; there are
  no description URLs.
- **Calls are synchronous**, on one thread and one queue per follower, so a slow
  follower holds up only itself. After 3 failed calls in a row a follower is
  dropped, and discovery finds it again later.
- **A room stopped by its own control point** waits for the master's next item;
  a Play on the master doesn't bring it back (the user, 2026-12-04: that would undo
  a deliberate Stop elsewhere). Playing its own music clears that.
- **Late joiners join right away** (the user, 2026-12-04), not at the master's
  next track: the item, Play, then a Seek to the master's position. The Seek waits
  until the follower really plays (it knows the duration or its position moved),
  because renderers say `PLAYING` as soon as they accept Play. It is checked after
  a second and sent once more if it was lost.
- **Stop on the master stops every room** (the user, 2026-12-04). A room stopped by
  its own control point stays stopped until the master's next item. It counts as
  stopped by its own after two idle checks in a row (5 s apart), so the end of a
  track doesn't count.
- **Two masters:** a relay says so in its description, with its start time
  (`<gmr:relay xmlns:gmr="urn:schemas-gmrender-resurrect:relay-1-0">SINCE</gmr:relay>`,
  with a prefix because libupnp's parser ignores a default namespace declared on the
  element itself). The one that started first stays the master; the other stops
  relaying and plays along as a follower, as if without `--relay`, until the first
  says goodbye (the user, 2026-12-04, host test 26: leaving each other out helped
  nobody). Both log an error.
- **Tested in the devcontainer** with two gmrenders, `fakesink sync=true` and a
  file served with Range support:
  - play, pause, seek and stop mirrored;
  - a late joiner ended within 13 ms of the master;
  - a busy follower was left alone, and joined right away when its own item ended
    (its first Seek was lost and the retry fixed it);
  - a follower's own Stop stuck until the next item;
  - two masters: the later one stepped down and followed, and relayed again when
    the first one quit.
- **Next:**
  - merge into `aanno/fixes`, where `output_gstreamer` answers
    `controls_are_shared()` during a session;
  - a host test with BubbleUPnP (`dlna-tests.md`, test 26).

**The idea:** gmrender A (the leader) forwards the UPnP commands it gets to other
renderers B, C, … (the followers). Each follower is an ordinary DLNA renderer. A
sends them actions as a control point would.

**Why it gives "follow":** keeping rooms in sync is still done by the sessions. The
relay only decides *what* each room plays:

1. A's control point sends `SetAVTransportURI(url)` to A. A forwards it to B.
2. B asks dms for the same URL and gets the same session.
3. A's forwarded `Play` starts both rooms together.
4. At the end of the track, A's control point sends A the next URL, and A
   forwards it. B is in the next session too.

**What to forward:**

| Action | Forward? | Why |
|---|---|---|
| `SetAVTransportURI`, `SetNextAVTransportURI` | yes | the point of the relay |
| `Play`, `Stop` | yes | start and stop together; a follower leaves with the leader |
| `Pause`, `Seek` | only without a session | in a session they reach every room already; forwarded too, they'd act twice (a double seek is a small glitch) |
| `SetVolume`, `SetMute` | no | per room |

**Which followers:**
- **On the command line:** `--relay-to <name or description URL>`, repeatable.
  This is the first step: a standing group ("the kitchen plays what the living
  room plays").
- **Discovery** (SSDP, with libupnp's control point API: `UpnpSearchAsync` for
  `MediaRenderer`) finds **all** renderers on the LAN, as BubbleUPnP's cast button
  does, and notices when they come and go. What it can't tell is which of them
  should follow: a control point lets you pick, and a relay without a UI needs a
  rule. Possible rules:
  - **The default: all other renderers** (the user, 2026-11-28: the sane default
    for a home). **Relaying is a flag, and only the master has it** (the user,
    2026-11-28): `--relay` on one gmrender makes it the master, and every other
    renderer discovered is a follower, under the rule below. Followers are plain
    renderers without the flag. `--relay-except <name>` (repeatable) leaves some
    out, e.g. the TV.
  - **names on the command line** (`--relay-to <name>`, repeatable) instead of
    all: discovery finds their addresses, also when they change;
  - **a name pattern** (e.g. every renderer whose name starts with "room");
  - **a group set at run time:** a custom UPnP action (no control point offers
    it), or Snapweb's groups (see "Snapweb", below).

**No loops, by construction:** only the master relays, and followers never do, so
a command can't come back. Nothing has to be marked. Two masters on one network
would each relay to the other: the master warns at startup if it discovers
another one (it can tell by asking for a description element the master
adds), and leaves it out.

**The rule that makes "all others" safe: join idle rooms, don't take over busy
ones.** The master relays only to renderers that are idle (`GetTransportInfo`:
`STOPPED` or `NO_MEDIA_PRESENT`), or already play what it sent last (their
`GetMediaInfo` `CurrentURI` is the URI it forwarded). Without that rule, every
command to the master would switch every room. With it:
- a room playing its own music (from its own control point) keeps it;
- a stopped room joins the music the master plays;
- a follower given its own track by its control point leaves the group. When it
  is idle again, it rejoins at the master's next track.

An idle TV may still be woken up by it, which is what `--relay-except` is for. A
narrower default ("only renderers that can play Snapcast sessions") would need
them to advertise it; gmrender doesn't today.

**Pros:**
- **Only gmrender changes.** dms, the engine, snapsrc and the protocol stay as they
  are. There's no client-id header, no participant tracking and no stream moves.
- **Simple to reason about:** one control point drives the leader, and the leader
  drives the followers.
- **Followers are any DLNA renderers.** With Snapcast sessions they play in sync;
  without them they play the same tracks, not in sync.
- **The parts exist:** libupnp, which gmrender uses, has the control point side
  (`UpnpRegisterClient`, `UpnpSendActionAsync`, `UpnpSearchAsync`).
- **Small:** about half a day for followers given on the command line, against
  about a day for the follow design.

**Cons:**
- **Standing groups, not ad hoc.** A room doesn't join by playing the same item:
  the group is configured (by names, a pattern or "all"), not picked per track.
- **One way.** Commands sent to a follower directly aren't relayed: the room only
  follows the master. That's intended; only the master has `--relay`.
- **"Idle" is a guess.** A room that was stopped a minute ago, on purpose, joins
  the next track that is started elsewhere. That's the price of the home default.
  `--relay-to` gives fixed groups for whoever doesn't want it.
- **A slow or offline follower must not block the leader.** Actions go out
  asynchronously, and failures are only logged.
- **The follower's own control point is surprised:** its renderer plays tracks it
  didn't send. That's more visible than in the follow design, because the URI
  changes on every track.

**Compared with the follow design:** the relay suits standing groups and is
simpler; following suits joining a room for a while from any control point, and is
more flexible. They don't exclude each other. If standing groups are the main
case, the relay comes first.

### Keeping the relay separate

The relay can be a change of its own, independent of the Snapcast changes, so
far and later. (The design, 2026-11-28. As built: observers instead of calls in the
handlers, and `struct relay_target`; see "Built" above.)

- **Its own module:** `src/upnp_relay.{c,h}`. It parses the followers, resolves
  them, keeps their AVTransport control URLs, and sends actions asynchronously.
- **Its own hook:** a call in each AVTransport action handler of
  `upnp_transport.c` after the local handling. It is one line per action, and
  nothing if `--relay-to` isn't given.
- **One interface to the Snapcast part:** "does this action reach the followers
  anyway?" It's a function the output module may provide, and false by default.
  With a session, Pause and Seek answer yes. That is the only coupling.
- **Its own branch and PR:** built and tested without Snapcast (two plain gmrenders,
  any media server).

### Is the relay useful for classic DLNA too?

Yes, which is why it's worth offering upstream on its own:

- **"The same music in several rooms"** is a common wish, and plain DLNA has no
  answer. Many control points (BubbleUPnP among them, test 13) drive one renderer
  at a time, and proprietary systems solve it only within their own brand.
- **Rooms that can't hear each other** don't need sample-accurate sync. Two
  renderers that start the same file within a fraction of a second, apart from
  some drift over a long track, are fine for a kitchen and a living room. Where
  sync matters, Snapcast sessions add it, with the same relay.
- **Any renderer can follow:** a TV, a DLNA speaker, another gmrender. Only the
  leader needs the relay.
- **It's easy to explain:** "this renderer can pass what it plays on to other
  renderers".

### Snapweb in this scenario

Snapweb (Snapcast's web UI) shows streams and clients, and moves clients between
streams. Can it be part of the DLNA setup?

**Today:**
- **Served by the daemon** (2026-12-03): `gst-snapcast-session` asks the daemon
  for JSON-RPC over TCP (1705) only, and the daemon adds Snapweb on 1780 when
  Snapweb's files are in `~/.local/share/snapweb` (`scripts/fetch-snapweb.sh`) or
  `$XDG_DATA_DIRS` (`docs/shared-server.md`). No configuration in dms or the
  helper. Before, there was no HTTP port and no Snapweb.
- **What would work once served:**
  - the streams, named `dms-…`, with title and position;
  - each room's volume, in step with the control point and pavucontrol for
    rooms on `pulsesink` (one volume per room, finding 12);
  - play and pause from Snapweb. The helper obeys, and gmrender's transport
    follows (test 11).

**Problems, and how they could be solved:**

| Problem | Solution |
|---|---|
| Both rooms on one machine show the same name (the host name) | **Solved 2026-12-03:** gmrender gives snapsrc the room's UUID as `host-id` and its friendly name (`-f`) as `display-name` (`Client.SetName` if the client has no name yet). Before, the rooms were `<MAC>` and `<MAC>#2` in connect order, and swapped |
| Rooms grouped in Snapweb drag each other along to every new session | **Solved 2026-12-03 (the user's choice):** a session's client leaves a shared group first (`Group.SetClients` with the others), so it moves alone. Snapweb groups are no follow groups |
| Streams come and go with every track (`dms-<hash>`, removed 60 s after the end) | By design (a session per item). Snapweb shows the title; the stream id isn't meant for people |
| A room moved to another stream in Snapweb: gmrender reports the old session's state | **Solved 2026-12-03:** the engine follows its group to the other stream (commands then go there, a reconnect rejoins it), and `snapsrc`'s `snapcast-session` message names the stream and its item's URL (Snapcast metadata `url`, from dms through the daemon and the helper). gmrender then shows that URL as its transport URI, the title follows from the tags, and a Stop and Play rejoins the new stream |
| A volume set in Snapweb is overwritten at the next track | Solved for rooms on `pulsesink` (one volume per room, findings 6 and 12, 2026-11-29); `pipewiresink` needs a volume patch (`docs/pipewire.md`, section 2) |
| Snapweb's in-browser player plays nothing | Needs WebSocket audio (L11, `snapcast-ws`), not in snapcast-rs |
| **Hidden today: Snapweb groups and per-item sessions clash.** snapsrc joins a session by setting its *group's* stream (`Group.SetStream` in `client/session.rs`). If Snapweb put two rooms into one group, a room playing another item moves the whole group, and the other room with it | Either snapsrc leaves the group first (a group of its own, `Group.SetClients`), or the group is treated as a follow group on purpose (next row). Decide before Snapweb is offered |

**Snapweb's groups as follow groups:** the clash above is also an opportunity.
- Snapcast's own groups already mean "these rooms play the same stream".
- If rooms grouped in Snapweb are a follow group, the leader's join moves the whole
  group to its next session. That happens today already, without dms knowing.
- What's missing is the gmrender part of the follow design: a follower stays in
  the session after its end and plays along when its group moves.
- dms then needs no participant tracking. Snapweb becomes the place to set up
  groups at run time, which neither the relay nor plain DLNA has.

Worth considering together with the relay, which covers standing groups.

### Offering the changes upstream

The goal: changes that are useful without Snapcast, small, and easy to
understand. Where that isn't possible, they stay in the forks. Ask the maintainers
first (an issue describing the idea), then open small PRs, one idea each.

**The user's direction (2026-12-04): an extension interface in each project**, a
"trait" through which a transport or representation like Snapcast plugs in, so
that the core of dms and gmrender knows no Snapcast word and another protocol is
easy to add. Snapcast is then one implementation in files of its own. What has to
be done before a PR, for each fork, with a sketch of the interface:
`dlna/dms/README-snapcast.md` and `dlna/gmrender-resurrect/README-snapcast.md`,
"Before a pull request upstream".

**gmrender-resurrect** (about 1,240 lines of C, 2026-12-04; why more than dms:
its README, "Why there is more code here than in dms"):

| Change | Useful without Snapcast? | How to offer |
|---|---|---|
| **The relay** (`--relay`) | yes: the same music in several rooms (above) | not offered: frozen on `aanno/relay` (2026-12-12), `dlna-relay` instead |
| Hooks from the output to the UPnP layer (paused or resumed elsewhere, volume, URI) | yes: any output whose state changes from outside | a small PR |
| The extension interface with the negotiation (`Accept`, HEAD/GET) | yes, as "ask the server for a better representation" | a PR if upstream is interested; off by default, needs only GIO |
| The Snapcast extension (Pause, Seek, position and volume through a session; room names; a moved room) | no | only if upstream wants Snapcast support; smaller if parts move into `snapsrc` (position queries, one volume per room) |
| `--gstout-pipewire-titles` | no (a stopgap) | never; dropped once PipeWire's tags patch is released |

**dms** (about 600 lines of Go plus 220 of tests; upstream code touched in two
places):

| Change | Useful without Snapcast? | How to offer |
|---|---|---|
| A `Representation` interface with the negotiation on `/res` (`Accept`, `Vary`, `HEAD`) | yes: a renderer that asks for type X gets another form of the item (a session URI, a live transcode, a stream URL) | the first PR, with a test representation |
| The Snapcast representation (URI templates, a stream per item, the daemon client) | no | a second PR, in a package of its own |
| ~~`-snapcastFeeder` (`ProcessFeeder`)~~ | the general part: "run a command per item and offer what it prints" | **left out (2026-12-05), removed (2026-12-14)**: the daemon is the one way |

The fork's earlier non-Snapcast fixes (e.g. `ssdp/ssdp.go`) are no longer in its
diff against upstream (2026-12-04).

**How to present it:**
- One idea per PR, off by default, with a short README section and tests (dms has Go
  tests; gmrender needs a manual test description).
- No Snapcast words in the general parts.
- The Snapcast-specific parts point at `dlna-snapcast-protocol.md` and this
  project. Upstream will ask where users get `snapsrc` and the daemon: packages of
  gstreamer-snapcast-rs would help.

## Video with the audio split off (later)

The media server offers the video (HTTP), and its audio track as a Snapcast session.
The control point sends the video to the TV and the item to the speakers. The speakers
negotiate the session. The TV plays on its own clock, not on the Snapcast timeline.
Lip sync therefore needs:

- the same start: the control point starts both, and the TV's start lag must be measured
  per TV;
- a per-TV offset, much like `snapsrc`'s `latency-ms`, set by hand;
- for pause and seek, both sides must be told. That's the control point's job, so a
  standard control point will not do it. This needs a control point that knows about it.

Worth designing for now; not part of the PoC.

## What changes where

| Where | Change | Status | Upstream |
|---|---|---|---|
| this repo, `snapsrc` + engine | `snapcast-tcp://` URI handler; join a stream via JSON-RPC | **done** | ours |
| this repo, `snapsrc` + engine | Session state on the bus; `Stream.Control` and `Client.SetVolume` by action signals | **done** | ours |
| this repo, `snapsink` | `position`, duration from a query, `stopped` after EOS; `gst-snapcast-session` (dms's helper, a tool of its own since 2026-12-02) | **done** | ours |
| this repo, `snapsink` | Publish the session URI templates per transport | later | ours |
| dms (fork) | Negotiation, transport by `Accept`: representations | **done** | PR #205 (`aanno/representation`) |
| dms (fork) | A session per item through the daemon: the Snapcast representation | **done** | the next PR (`aanno/snapcast-on-representation`), after #205 |
| dms (fork) | An ffmpeg feeder (PCM into the daemon socket) | later, maybe | PR candidate, if dms wants it |
| gmrender-resurrect (fork) | Negotiation before playing, `Accept` from the GStreamer registry | **done** | PR candidate |
| gmrender-resurrect (fork) | Session-aware Pause/Seek/position/volume, end of track | **done** | PR candidate |
| snapcast-rs (fork) | WebSocket audio (L11), then `snapcast-ws` in both plugins | later | PR candidate |

## PoC steps

1. ~~**Control point check**~~ done 2026-11-27 (DLNA tests 0–9): BubbleUPnP passes
   only resources it knows, so the design moved to content negotiation (see "How we
   got here").
2. ~~**`snapsrc` URI handler and stream join; the negotiation in dms and
   gmrender**~~ done 2026-11-27. Tested:
   - `playbin` with a `snapcast-tcp://` URI (integration test);
   - by hand, a controller's SOAP requests → gmrender → dms negotiation → `snapsrc`
     on the right stream, with the HTTP fallback.

   - with BubbleUPnP on the host: DLNA test 10, passed the same day.
3. ~~**gmrender** maps Pause/Seek/position/volume to the session~~ done 2026-11-27.
   `make dlna-session` stands in for dms. Tested by hand in the devcontainer (SOAP);
   test 11 is for BubbleUPnP on the host.
4. ~~**dms** feeds a session per item~~ done 2026-11-27: `SessionFeeder` with a
   helper process per session (`session-sender`), opened on the renderer's `GET`,
   with an idle close. Tested by hand in the devcontainer; test 12 is for the host.
5. **Two renderers in one session**, then the overnight test as for the daemon.
   Under way since 2026-11-27:
   - in the devcontainer (two gmrenders, SOAP), one session for both rooms passed:
     a pause in one room showed as paused in the other, a seek from either moved
     both, the volume stayed per room, Stop left one room playing, and the end of
     the track stopped both;
   - on the host, 2026-11-28: a session per track over 40 minutes passed (test 12 c
     and d). The monitor (`scripts/dlna-soak.sh`) showed the daemon collecting one
     dead stream per track. Fixed: a released stream is removed after
     `--stream-linger-secs` (default 60 s).
   - on the host, 2026-11-28: two rooms from **one** BubbleUPnP don't work, because
     it follows one renderer and stops the other. Test 13 now uses one control point
     per room (a second BubbleUPnP, or tutonaut).
   - still open on the host: test 13, and test 14 overnight with the fix.

### Running the PoC

Setup, numbered tests and suggestions: [dlna-tests.md](dlna-tests.md).

## Repository layout during the PoC

Both projects as **forks** (`aanno/dms`, `aanno/gmrender-resurrect`) and git submodules
under `dlna/` in this repo, like `snapcast-rs`: changes committed in the fork, the
pointer bumped here in its own commit. They are not part of `make check`; they have
their own make target (`make dlna-build`). The devcontainer needs Go (dms, pure Go)
and libupnp plus autotools (gmrender). After the PoC, the DLNA integration may
move into a repo of its own.

## Open questions

1. How does `snapsink` (or the daemon) publish the session URIs per transport, so
   that dms needs no `-snapcastStream`? A read-only property, a line from the helper,
   or the daemon's status?
2. *(Answered 2026-12-02: `snapsink` counts the listeners for every application,
   element message `snapcast-stream-listeners`; the helper pauses a session nobody
   has heard for 5 s, then closes it after the idle time. Host test 22 passed
   2026-12-03. `docs/session-sender.md`; `dlna-tests.md`, "Findings" 5.)*
3. *(Answered, below: one volume per room.)*
4. **Grouping rooms from one control point.** BubbleUPnP drives one renderer at a
   time. Today rooms join by playing the same item, each from its own control
   point, or are moved with a Snapcast controller. (`dlna-tests.md`, "Findings"
   3.)
5. **A joined room follows to the next track?** Today a room joined by a second
   control point stops at the end of the track. Designed (2026-11-28, "Following a
   room to the next track"), with the relay in gmrender as an alternative for
   standing groups and Snapweb's groups as a third way. Not built; whether and when
   is open. (`dlna-tests.md`, "Findings" 8.)
6. **Snapweb in the DLNA setup?** Not served today (the helper asks for JSON-RPC
   only). Before offering it, decide how Snapweb groups and per-item sessions go
   together ("Snapweb in this scenario").
7. **Upstream:** which changes to offer, and in what form ("Offering the changes
   upstream"). Ask the maintainers first.

Answered:

- Initial `volume` in the URI: dropped (decision 6, 2026-11-24).
- One volume per room: built 2026-11-29 for rooms on `pulsesink` (gmrender
  `36d1000`, `snapsrc` `apply-volume`; host test 18). The control point, the
  Snapcast server (Snapweb) and the stream's volume (pavucontrol) show and set
  the same volume; Play sends nothing; at a session's start the stream's volume
  wins. With `pipewiresink` (no volume property) the two volumes stay until a
  volume patch for it (`docs/pipewire.md`, section 2). (`dlna-tests.md`,
  "Findings" 6 and 12.)
- Independent playback of the same item in two rooms: not needed; one session per item
  (2026-11-24).
- Stop: leaves the session; the others play on (2026-11-24).
- Sample rate: the item's own; dms does not resample (2026-11-24).
- Do control points pass a Snapcast resource through? No (BubbleUPnP), hence content
  negotiation (2026-11-27).
- Does the negotiation work with BubbleUPnP? Yes (DLNA test 10, 2026-11-27).
- dms's feeder: a `SessionFeeder` scoped to sessions, not a configurable media
  backend; built as a helper process per session, not `go-gst` (2026-11-27).
- Transport variants: through `Accept` and q values; the lists come from GStreamer
  (2026-11-27).
