# Bringing Snapcast to other protocols and apps

For system designers and developers who want synchronized multiroom audio in a
protocol, media server, player or controller of their own. Back to the overview:
[README.md](README.md).

This project grew a set of building blocks around
[Snapcast](https://github.com/badaix/snapcast) that don't belong to any one protocol.
DLNA/UPnP AV is the first protocol built from them ([README-dlna.md](README-dlna.md)):
a media server and renderers offer and play Snapcast sessions, and control points
stay as they are. Other protocols can be added the same way; the MPD protocol, for
example, would be one.

## The building blocks

| # | Building block | Use it when | Cost | Details |
|---|---|---|---|---|
| 1 | **GStreamer elements:** `snapsink` sends, `snapsrc` receives | your app already uses GStreamer | one element in the pipeline | [README-gstreamer.md](README-gstreamer.md) |
| 2 | **The shared server daemon and its socket** | your app has no GStreamer, or several processes feed one server | a Unix socket, a few framed JSON messages; no library to link | [crates/gst-snapcast-daemon](crates/gst-snapcast-daemon/README.md), [docs/shared-server.md](docs/shared-server.md) ("IPC protocol", "Stability") |
| 3 | **Sessions:** a media item as a Snapcast stream that several rooms join; play, pause and seek act on all of them | a server hands out items that rooms should play together | none for you: the daemon runs `gst-snapcast-session` per session | [crates/gst-snapcast-session](crates/gst-snapcast-session/README.md), [docs/session-sender.md](docs/session-sender.md) |
| 4 | **Offering a session by content negotiation:** the client asks for the item's ordinary URL with `Accept: audio/x-snapcast-tcp`, the server answers with a `snapcast-tcp://` URI | the protocol already passes media URLs around (DLNA, and many others) | an `Accept` check in the server's resource handler; on the player's side, a `HEAD` and a `GET` before playing | [docs/dlna/dlna-snapcast-protocol.md](docs/dlna/dlna-snapcast-protocol.md) (open, CC BY 4.0) |
| 5 | **Multiroom conventions for GStreamer sources:** state changes, seeks and position act on the group; shared controls, the room's identity, a moved room travel with the stream | a GStreamer player should behave right in a group without knowing Snapcast | the player handles a few standard messages (built; the host test with two rooms is next) | [docs/snapsrc-session-control.md](docs/snapsrc-session-control.md) |
| 6 | **A relaying control point** (no Snapcast): one renderer is the master, others follow its commands | the devices can't be changed, or a loose sync (about a second) is enough | a separate small program | [crates/dlna-relay](crates/dlna-relay/README.md), [docs/dlna/dlna-relay.md](docs/dlna/dlna-relay.md) |

How they fit together in DLNA:

```text
control point ──UPnP──▶ renderer (gmrender + snapsrc)       media server (dms, Go)
                           │  GET item URL, Accept: audio/x-snapcast-tcp   │
                           │◀──────── snapcast-tcp://host:1704/dms-… ──────│ (4)
                           │                                OpenSession ──▶ daemon (2)
                           │                                                 │ runs
                           └──── Snapcast stream (1704), controls (1705) ◀── gst-snapcast-session (3)
```

## Adding a protocol: a checklist

1. **Which roles exist?** Something that owns the media (server), something that
   plays it (renderer, player), something that controls (controller). Snapcast
   replaces only the audio path between owner and players; the protocol keeps its
   control path.
2. **Where does the session come from?** Usually the owner opens it on the daemon
   (block 2; any language, no GStreamer) and hands its URI to the players.
3. **How does a player get the URI?** If the protocol passes media URLs, use content
   negotiation (block 4): nothing changes for controllers, and peers without
   Snapcast keep working. Otherwise the protocol needs a field of its own for it.
4. **How does the player play it?** With GStreamer, `playbin` plays the URI
   (`snapsrc`); follow the multiroom conventions (block 5) so that Pause, Seek and
   position act on the group. Without GStreamer, any Snapcast client can join the
   stream, and the session's controls go over Snapcast's JSON-RPC (`Stream.Control`).
5. **What must the protocol report back?** Position, state and the item for each
   room, read from the session, so that every controller shows the truth even when
   another room paused.
6. **Upstream:** offer the project an extension interface first, with no Snapcast
   word in it (dms: representations, PR #205; gmrender: draft PR #303), then the
   Snapcast part as a small follow-up. State: [docs/upstream-prs.md](docs/upstream-prs.md).

## Rules that hold everywhere

- **Timing comes from the Snapcast server's timeline**, never from network arrival:
  that is what keeps rooms in sync.
- **PCM or FLAC** on the wire, for interoperability with the C++ Snapcast and its
  clients.
- **The engine stays without GStreamer** (`gst-snapcast-engine`), so the server and
  client lifecycle can be used elsewhere, and Android stays possible for the sender.

Reasons and the rest: [docs/architecture.md](docs/architecture.md).
