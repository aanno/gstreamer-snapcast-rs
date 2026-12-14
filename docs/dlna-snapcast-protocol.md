# Snapcast sessions in DLNA/UPnP AV (protocol)

Status: **PoC** (2026-11-27). Implemented in the forks of dms (media server) and
gmrender-resurrect (renderer), with `snapsrc` and `snapsink` from this repo. The
negotiation was tested with BubbleUPnP (DLNA test 10). Playback control was tested in
the devcontainer with a controller's SOAP requests. Design,
decisions and history: [dlna-design.md](dlna-design.md). Tests: [dlna-tests.md](dlna-tests.md).

This document is for anyone who wants to add the feature to another media server or
renderer.

**An open specification.** This document is **not** covered by the project's
GPL-3.0: the specification is licensed under
[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) (the user, 2026-12-04).
Anyone may implement it, in open or closed source software, free or commercial,
without asking. Copying, quoting or adapting this text requires attribution:
name the source ("Snapcast sessions in DLNA/UPnP AV", gstreamer-snapcast-rs,
https://github.com/aanno/gstreamer-snapcast-rs) and say whether you changed it.
Implementing the protocol alone needs no attribution, though a mention is
appreciated. Other implementations are welcome and encouraged: the more media
servers and renderers speak it, the more useful it is. Only the code of this
project (`snapsrc`, `snapsink`, the daemon, the helper) and of the forks stays
under its own licence; an implementation of the protocol needs none of it.

## In short

A media server can offer **synchronized multiroom playback** of an item: instead of
the media, a renderer gets the address of a **Snapcast session**, and every renderer
that plays the same item joins the same session and plays in sync. The offer is made
by **HTTP content negotiation on the item's ordinary resource URL**:

```text
renderer ──HEAD /res?path=song.flac   Accept: audio/x-snapcast-tcp──▶ media server
         ◀─200   Content-Type: audio/x-snapcast-tcp─────────────────
renderer ──GET  /res?path=song.flac   Accept: audio/x-snapcast-tcp──▶ media server
         ◀─200   Content-Type: audio/x-snapcast-tcp─────────────────
                 snapcast-tcp://192.168.1.2:1704/dms-3f9a1c?control=1705
renderer ──Snapcast client: connect to 1704, join stream dms-3f9a1c (JSON-RPC on 1705)
```

| Party | Changes |
|---|---|
| Media server | Answers the negotiation; runs (or feeds) the Snapcast server and the session |
| Renderer | Asks before playing an `http://` URI; plays a `snapcast-tcp://` URI with a Snapcast client |
| **Control point** | **None.** It browses, picks a resource and sends `SetAVTransportURI`/`Play` as always |

A session puts rooms in sync; it doesn't group them: each room is started by a control
point. A **relay** does that (one control point for all rooms), independently of
sessions; the two together give groups that play in sync. See "Sessions and relays".

## Why content negotiation

The obvious ways to offer a second kind of stream don't survive real control points.
BubbleUPnP was tested (DLNA tests 1, 7, 8, 9):

- A resource with its own **protocol** (`snapcast:*:…:*`) is never sent to the renderer.
- An `http-get` resource with an **unknown MIME type** (`audio/x-snapcast`) is never
  sent either, even when the renderer lists that type in `SinkProtocolInfo`.
- The fourth protocolInfo field is **rewritten** by the control point
  (`DLNA.ORG_FLAGS=…;DLNA.ORG_OP=01`), and `CurrentURIMetaData` holds only the chosen
  `<res>`, so nothing in the DIDL-Lite can mark a session.

So the DIDL-Lite stays exactly as it is, and the renderer asks the server. A renderer
or server that doesn't know the feature sees ordinary HTTP.

## 1. The listing

Unchanged. The item has its usual `<res>` elements, e.g.

```xml
<res protocolInfo="http-get:*:audio/flac:DLNA.ORG_OP=01;…" duration="0:03:12.000">
  http://192.168.1.2:1338/res?path=song.flac</res>
```

A media server doesn't advertise the feature anywhere else either. The renderer finds
out per URL.

## 2. The negotiation (HTTP)

### Transports and their MIME types

A Snapcast client can reach a server over more than one wire protocol. Each such
**transport** has a URI scheme for the session and a MIME type that names it in the
negotiation:

| Transport | URI scheme | MIME type | Status |
|---|---|---|---|
| Snapcast's binary protocol over TCP (port 1704) | `snapcast-tcp://` | `audio/x-snapcast-tcp` | In use |
| The same over WebSocket (C++ snapserver: `/stream` on port 1780) | `snapcast-ws://` | `audio/x-snapcast-ws` | Reserved: snapcast-rs has no WebSocket audio yet (L11) |

Parameters may be added to the MIME types later; both sides must ignore unknown ones.

**Choosing a transport is ordinary HTTP content negotiation**, so DLNA itself
needs nothing new:

- The renderer lists every transport it can play in `Accept`, with q values for its
  preference, e.g. `Accept: audio/x-snapcast-tcp, audio/x-snapcast-ws;q=0.9`.
- The media server offers one session URI per transport its Snapcast server serves.
  It answers with the transport the renderer accepts with the highest q; on a tie, it
  uses its own order. Its `Content-Type` names that transport, and the URI uses its
  scheme.
- No common transport: the media, as for any other request.

**Where the knowledge comes from:** the GStreamer plugins, so that no list is
maintained by hand.

- **Renderer:** a transport is playable if an installed GStreamer source handles its
  URI scheme (`gst_uri_protocol_is_supported(GST_URI_SRC, "snapcast-tcp")`).
  `snapsrc` declares the schemes it plays as its URI handler's protocols: today
  `snapcast-tcp`; `snapcast-ws` once snapcast-rs's client can do it. gmrender builds
  its `Accept` header from that. If there's none, it doesn't negotiate at all.
- **Media server:** it needs the session URIs its Snapcast server serves. In the PoC,
  they're given to dms by hand (`-snapcastStream`, once per transport). Later,
  `snapsink` (or the daemon) should publish them, e.g. as a read-only property with
  one URI template per transport its server listens on (`snapcast-tcp://{host}:1704/<stream>?control=1705`;
  with WebSocket audio, also `snapcast-ws://{host}:1780/<stream>`). A server that
  serves both transports to the same stream keeps renderers in sync either way.

### Renderer

Before playing an `http://` URI it got from `SetAVTransportURI` or
`SetNextAVTransportURI`:

1. Send `HEAD <url>` with an `Accept` header listing the playable transports (above).
2. If the response is `200` and its `Content-Type` is one of them (parameters
   allowed), send `GET <url>` with the same header, and read the body's first line.
3. If that line is a URI with that transport's scheme (section 3), play the session
   instead of the URL. In anything else (another status, another type, a timeout, a
   bad body), play the URL as usual.

Notes:

- Only `http://` URLs are asked. `https://` can be added the same way.
- **Timeouts:** the server answers the `GET` once the session is open. That can
  take a few seconds: dms starts a feeder that opens the file, maybe on a network
  share. A server should answer within **10 s** (dms waits that long for its
  feeder, then serves the media). A renderer should wait at least **15 s** for the
  answer (gmrender: 15 s for connecting and for each read). A renderer that gives up
  earlier plays the media outside the session, out of sync with the rooms in it
  (DLNA tests, finding 9). The negotiation runs before playback starts.
- A server that doesn't know the feature answers the `HEAD` with the media's type. That
  costs one small extra request per track.
- A renderer **may** skip the `HEAD` and send only the `GET`. If the response isn't a
  session, it must then close the connection after the header, or use the response as
  the media.
- The renderer keeps reporting the control point's URL (`AVTransportURI`,
  `CurrentTrackURI`), not the session URI. The control point never sees the session.
- The feature should be switchable (gmrender: `--snapcast-sessions`), so that a room
  can still play an item on its own.

### Media server

For a request for an item's resource:

- **Offer a session** only if the item can be played as one (e.g. audio), sessions are
  enabled, and the `Accept` header names one of the server's transports explicitly with
  `q` above 0. Never because of `*/*` or `audio/*`.
  - Respond `200` with the chosen transport's MIME type as `Content-Type`, plus
    `Vary: Accept` and `Cache-Control: no-store`.
  - For `GET`, the body is the session URI as one line of UTF-8, ending with `\n`.
    For `HEAD`, there's no body.
  - The `GET` is the renderer's **request to open the session**, so the server
    creates it (section 4) before it answers. A `HEAD` doesn't open anything.
- **Otherwise** answer as before (the media, with ranges, transcoding and so on).
  Requests without the header, from control points probing the URL and from renderers
  that don't know Snapcast, keep getting the media.

## 3. The URI

```text
snapcast-tcp://<host>[:<port>]/<stream>[?control=<port>]
```

(`snapcast-ws://` will follow the same pattern, with its own default port; it's
specified when snapcast-rs implements it.)

| Part | Default | Meaning |
|---|---|---|
| `host` | (required in answers) | The Snapcast server: name, IPv4 address or `[IPv6]` |
| `port` | `1704` | Its stream port (TCP) |
| `stream` | (required in answers) | The Snapcast stream id of the session, percent-encoded |
| `control` | `port + 1` | Its JSON-RPC control port (TCP), used to join the stream |

- The **host** must be an address the renderer can reach the Snapcast server at,
  whatever address it used for the media server. dms uses the local address of the
  HTTP request, and the interface's IPv4 address if the request came over IPv6, since
  a Snapcast server may listen on IPv4 only.
- The URI carries no audio format: the Snapcast stream announces it to each client (its
  codec header). It carries no volume either: each room keeps its own (section 5).
- Unknown query parameters must be ignored.
- `snapsrc` (GStreamer) handles this scheme, so a GStreamer renderer can hand the URI
  to `playbin` as it is. It also accepts an empty host (`snapcast-tcp:///stream`) to
  find a server via mDNS. Answers from a media server always name the host.

## 4. Sessions

- **A session is one Snapcast stream.** The media server names it per item (dms:
  `dms-<hash of the item>`), so every renderer that gets the same item joins the same
  session. Two independent playbacks of one item aren't possible, and aren't needed.
- **Joining:** the Snapcast stream protocol can't choose a stream; the server plays the
  client's group's stream. So after connecting, the renderer's Snapcast client looks up
  its own group in `Server.GetStatus` (by its client id) and calls
  `Group.SetStream { id: <group>, stream_id: <stream> }` on the control port. It
  retries for a few seconds (the stream may still be starting), and does it again
  after every reconnect. Only that client joins: if the user grouped it with others
  (Snapweb), it first leaves its group with `Group.SetClients { id: <group>,
  clients: <the others> }`, which gives it a group of its own (2026-12-03). A
  client already on the stream stays in its group.
- **The renderer as a Snapcast client** (recommended): a client id of its own (e.g.
  from its UPnP UUID), so that several renderers on one host don't swap ids between
  sessions, and its friendly name as the client's name (`Client.SetName`, only if it
  has none yet, so that a rename in a controller stays). gmrender does both
  (2026-12-03).
- **Moved by a controller** (2026-12-03): if a Snapcast controller (Snapweb) moves
  the renderer's group to another stream, the client follows it. Commands then go to
  that stream, and a reconnect rejoins it. The sender publishes its item's URL as
  the stream's metadata `url` (a standard Snapcast field), so the renderer can show
  its control point the item it now plays (gmrender: the transport URI; the title
  comes from the tags).
- **Opening and closing:** the media server opens the session on the renderer's `GET`,
  and closes it when no client has listened to it for a while.

### Playback control

Built on the renderer's side (PoC step 3): gmrender with `snapsrc`, and the stand-in
sender `make dlna-session`. A media server's own feeder comes in step 4.

| UPnP action on a renderer | Effect |
|---|---|
| `SetAVTransportURI` | Negotiation; the renderer joins the session (after every reconnect too) |
| `Play` | `Stream.Control play` on the session (nothing happens if it's already playing) |
| `Pause` | `Stream.Control pause`: **pauses every room** |
| `Seek` | `Stream.Control setPosition`: **seeks every room** |
| `Stop` | Only this renderer leaves the session; the others play on |
| `GetPositionInfo`, `GetTransportInfo` | From the session's stream properties (`Stream.OnProperties`); a pause or resume elsewhere changes the renderer's transport state |
| End of the track | The sender reports `playbackStatus: stopped`; renderers treat it as the end of the stream, so control points move on |
| RenderingControl volume, mute | This room's Snapcast client volume (`Client.SetVolume`), as the control point's 0..100 level. A renderer whose output has a volume of its own may keep the three in step, one volume per room (the gmrender fork with `pulsesink`: the output's volume at a session's start, nothing sent on Play; `docs/dlna-tests.md` finding 12) |

Pause and seek take effect after up to the Snapcast buffer (`buffer-ms`, default
1 s): clients play out what they already hold.

## 5. What a media server needs

1. The negotiation of section 2, on the existing resource handler, with one session
   URI per transport its Snapcast server serves.
2. A Snapcast server reachable by the renderers, and a way to feed the item into a
   **stream of its own** (one name per item, so that renderers of the same item meet),
   opened on the renderer's `GET` and closed when idle (and best paused when
   nobody listens any more, below). The simplest way needs no
   GStreamer in the media server (dms, since 2026-12-02):
   - The Snapcast server is `gst-snapcast-daemon`, shared by all sessions.
   - The media server sends `OpenSession {stream, path, port, control_tcp_port,
     url}` on the daemon's Unix socket (`docs/shared-server.md`, "IPC protocol") and
     waits for `SessionOpened`. It starts the daemon if none answers. The daemon
     runs a helper per session (`gst-snapcast-session`, GStreamer with `snapsink`),
     which does point 3.
   - dms: `-snapcastStream 'snapcast-tcp://{host}:1704/{stream}?control=1705'`;
     `dlna/dms/README-snapcast.md`, "How dms plugs into gstreamer-snapcast-rs".
3. With its own feeder instead: handle `Stream.Control` (`play`, `pause`, `playPause`, `stop`, `setPosition`
   `{"position": s}`, `seek` `{"offset": s}`), and publish the stream's
   `playbackStatus` (`stopped` at the end of the track), `position` (seconds, about
   once a second), `metadata.duration` and, so that a moved renderer can show it,
   `metadata.url` (the item's URL). With `snapsink` that's
   handling its `snapcast-stream-control` bus message and driving the pipeline. It
   publishes the properties itself. See `gst-snapcast-session`
   (`docs/session-sender.md`: its interface with dms, and why it isn't part of this
   protocol). Recommended: pause the session when no renderer listens any more
   (all rooms left or moved on), so that it doesn't play on to nobody. A sender
   with `snapsink` gets the count as the bus message `snapcast-stream-listeners`;
   `gst-snapcast-session` pauses after 5 s and then idles ("unheard").

## 6. What a renderer needs

1. The negotiation of section 2, before an `http://` URI goes to the player, asking
   for the transports its player can play.
2. A Snapcast client that plays a `snapcast-tcp://` URI and joins its stream
   (section 4). With GStreamer, that's `snapsrc` (the URI handler picks it by itself).
3. Pause, Seek and position go to the session instead of the local player (the
   player keeps running), and the volume goes to its Snapcast client. With
   `snapsrc`, that's its `snapcast-session` bus message and its action signals
   `stream-control` and `set-server-volume`; for one volume per room also its
   `volume`/`mute` properties (notify) and `apply-volume=false`, so the output's
   volume applies the room's volume instead of `snapsrc`. The track's title, artist and album
   also go downstream as tags (since 2026-11-29), so a player that handles tag
   messages (gmrender does) shows them without knowing about sessions.

4. Optional, for relays: while Pause and Seek go to the session, report the vendor-defined
   `PlaybackStorageMedium` value `X-SNAPCAST-SESSION` (see "Extensions to UPnP AV"), so
   that a control point that relays this renderer to others doesn't send a second Pause
   or Seek, which would move the session for every room again.

The gmrender fork does all four: `dlna/gmrender-resurrect/README-snapcast.md`, "How
gmrender plugs into gstreamer-snapcast-rs" and "With the relay".

## 7. Security

The Snapcast control port has no authentication: anyone who reaches it can control the
server. The PoC is meant for a home network, like DLNA itself.

## Sessions and relays

### Two extensions that don't need each other

UPnP AV has no groups of renderers. A control point (BubbleUPnP, a TV's app) picks
**one** renderer and sends it commands. Playing in several rooms takes two things, and
this project solves them separately:

- **Playing in sync:** the rooms play the same audio on the same clock. That is the
  **Snapcast session** of this document. On its own, each room still needs to be
  started on the same item, by a control point of its own (DLNA test 13 used one
  BubbleUPnP per room).
- **Acting as a group:** what one room is told (an item, Play, Pause, Seek, Stop),
  the other rooms are told too, so one control point drives all of them. That is a
  **relay**: a program that passes the commands of one renderer, the **master**, on to
  others, the **followers**. There are two relays in this project:
  - **gmrender's `--relay`** (the gmrender fork, branch `aanno/relay`). The master
    *is* the relay: it sees the commands it gets and forwards them.
  - **`dlna-relay`** (`crates/dlna-relay`, `docs/dlna-relay.md`). A control point
    next to the renderers, for **any** renderer as the master, unchanged. It deduces
    the commands from the master's events and position.

**A relay is independent of Snapcast sessions.** Both relays work with plain DLNA:
every renderer, media server and file as they are, without a Snapcast server. The
followers then play the item's file each on its own, **in step but not in sync**:
within about a second, from the renderers' start-up and whole-second positions. A
relay needs no change to the media server or to control points.

### What a relay needs from the protocol

Small extensions, so that relays behave well among themselves and after restarts (the
table below has the details):

- **The item mark:** a relay marks the items it sends in their DIDL-Lite metadata (a
  `<desc>` element, DIDL-Lite's place for vendor data, with the master's UDN). A
  restarted relay recognizes a follower that still plays what it sent it, instead of
  taking it for a room playing something of its own.
- **The relay announcement** (gmrender's `<gmr:relay>` in its device description): a
  renderer that relays itself says so, so that no follower gets every command from two
  relays.

### Together: groups that play in sync

With both, the rooms act as one group **and** play in sync: the control point drives
one room, the relay gives the followers the same item, and each follower, asking the
media server itself, gets **the same session** as the master. The relay brings the
group, the session the sync:

| | Grouped (one control point) | In sync | Pause and Seek |
|---|---|---|---|
| Sessions only | no: a control point per room | yes (Snapcast, a few ms) | through the session, for every room |
| A relay only | yes | no: in step, within about a second | forwarded by the relay |
| **Both** | **yes** | **yes** | **through the session; the relay forwards them only to rooms outside it** |

That last column needs one more extension: in a session, Pause and Seek reach every room
already, and a second Seek from the relay would move the session for everyone again (in a
test, `dlna-relay` then deduced the next Seek from that jump, once a second). gmrender's
relay knows this internally (`controls_are_shared()`). For a relay outside the renderer,
the renderer reports it: **`PlaybackStorageMedium` = `X-SNAPCAST-SESSION`** (section 6,
item 4). A follower that plays the file instead (no session support) still gets Pause and
Seek from the relay.

### The extensions

What this project adds to UPnP AV / DLNA, in one place. Each one stays within what the
specs allow (content negotiation, vendor-defined values, elements in our own XML
namespaces), so control points, servers and renderers that don't know it are not
disturbed: they ignore it or show it as it is.

| Extension | For | Where | Written by | Read by | Purpose |
|---|---|---|---|---|---|
| **Session negotiation:** `Accept: audio/x-snapcast-tcp` (and the other transports) on the item's resource URL, answered with a `snapcast-tcp://` URI | sessions | HTTP, sections 2 and 3 | renderer (asks), media server (answers) | the same | Snapcast sessions (this document) |
| **The item mark** `<desc id="relay" nameSpace="…">ID</desc>`: `urn:gmrender-resurrect:relay` (gmrender's relay) or `urn:gstreamer-snapcast-rs:dlna-relay` (`dlna-relay`), with the master's UDN | relays | DIDL-Lite of the items a relay sends | the relays | the same relay, after a restart | a restarted relay recognizes the followers that play what it sent them |
| **`<gmr:relay>`** (namespace `urn:schemas-gmrender-resurrect:relay-1-0`), the time the relay started | relays | the renderer's device description | gmrender with `--relay` (branch `aanno/relay`) | gmrender's relay, `dlna-relay` | no commands from two relays: of two gmrender relays the later one follows; `dlna-relay` refuses such a master and leaves out such a follower |
| **`PlaybackStorageMedium` = `X-SNAPCAST-SESSION`** (since 2026-12-12) | relays with sessions | AVTransport state variable: `GetMediaInfo` `PlayMedium`, and `LastChange` with the transport state. The AVTransport spec allows vendor-defined values there | the gmrender fork, while Pause and Seek go to a session (`controls_are_shared()`); `UNKNOWN` otherwise, as upstream | `dlna-relay` (master and followers) | a relay sends a follower in the master's session no Pause and no Seek (`docs/dlna-relay.md`, "Snapcast sessions") |

Related, but no extension of the protocols: Snapcast's own `Stream.Control` and stream
properties (section 4), and the daemon's socket protocol for media servers
(`dlna/dms/README-snapcast.md`).

## Implementations

| Part | Where | What |
|---|---|---|
| Media server | `dlna/dms` (fork, branch `aanno/snapcast-on-representation`: the package `dlna/dms/snapcast`, a `dms.Representation`; no GStreamer) | Negotiation on `/res` by dms's representations, transport by `Accept` q; a stream per item (`{stream}`), opened by the Snapcast daemon; flag `-snapcastStream` (repeatable, one per transport) |
| Renderer | `dlna/gmrender-resurrect` (fork, `src/snapcast_session.c`) | Negotiation before `set_uri`/`set_next_uri`, `Accept` from the GStreamer registry; flag `--snapcast-sessions` |
| Snapcast client | `snapsrc` (`crates/gst-plugin-snapsrc/src/snapsrc/uri.rs`, `imp.rs` "Sessions") | `snapcast-tcp://` URI handler; properties `stream`, `control-port`; message `snapcast-session`; signals `stream-control`, `set-server-volume` |
| Session control | `gst-snapcast-engine` (`src/client/session.rs`) | Join (`Server.GetStatus`, `Group.SetStream`) after each (re)connect; properties in, `Stream.Control`/`Client.SetVolume` out |
| Sender | `snapsink`, `gst-snapcast-session` (dms's helper; `make dlna-session` by hand) | Position, duration, `stopped`; obeys `Stream.Control`; `--paused`, `--idle-exit`, `--unheard-pause` (pauses a session nobody hears), line protocol version 1 (`ready <stream>`, `unheard`) |
| Relay in the renderer | `dlna/gmrender-resurrect`, branch `aanno/relay` (`src/upnp_relay*.c`, `README-relay.md`) | `--relay`: the master forwards what it is told; the item mark, `<gmr:relay>`; `controls_are_shared()` on `aanno/fixes-and-relay` |
| Relay as a control point | `crates/dlna-relay` (`docs/dlna-relay.md`) | Any renderer as the master; deduces its commands; the item mark; reads `<gmr:relay>` and `PlaybackStorageMedium` |
| `X-SNAPCAST-SESSION` | `dlna/gmrender-resurrect`, branch `aanno/fixes` (`src/upnp_transport.c`, `change_transport_state()`) | `PlaybackStorageMedium` while `controls_are_shared()` |
