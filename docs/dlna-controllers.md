# DLNA control points: what we found

The control points we tried with the DLNA PoC (`docs/dlna-design.md`), and what they
do differently or wrong. One section per control point, with a table of
glitches: what we saw, what it means for us, and what we do about it. Details
and logs are in `docs/dlna-tests.md` (findings) and `docs/testing-host.md`
(host tests). Add a control point when we try one.

So far: **BubbleUPnP** (Android, the main one) and **tutonaut** (desktop,
Python/Tk). Both control one renderer (room) at a time, so for two rooms we use
one control point per room (`docs/dlna-tests.md` finding 3).

## Summary

| | BubbleUPnP | tutonaut |
|---|---|---|
| Title and artist to the renderer (DIDL in `CurrentURIMetaData`) | yes | **no** (empty) |
| Volume and mute | yes | **no** (no controls) |
| Rooms at a time | one | one |
| Queue: next track at the end of a session | yes | yes, with a glitch at the first change |
| Session resource of an unknown MIME type | refused, silently | not tried |
| Play/Pause before a track is set | not seen | sends them (errors 704, 701) |
| Browsing dms | all items | showed only one item |

## BubbleUPnP

Android, the control point the PoC is built and tested with.

| Glitch | Seen | What it means | What we do |
|---|---|---|---|
| **Follows one renderer at a time.** Switching to another renderer stops the one before | test 13, 2026-11-28 (finding 3) | One BubbleUPnP can't keep two rooms playing | One control point per room: a second BubbleUPnP instance, or tutonaut |
| **Refuses a resource whose MIME type it doesn't know** (`audio/x-snapcast`), or a second resource with a `snapcast:` protocol, silently: it never sends `SetAVTransportURI` | tests 1–9, 2026-11-27 | The session can't be offered as an extra resource | The session is negotiated on the ordinary resource URL (`docs/dlna-snapcast-protocol.md`) |
| **Sends its own DIDL**, with only the chosen `<res>`, and rewrites the fourth `protocolInfo` field | tests 2026-11-27 (`docs/dlna-design.md`) | The renderer gets title, artist and album from BubbleUPnP, not from dms | Nothing; gmrender's titles stopgap uses this DIDL |
| **Probes each URL once** before sending it to the renderer, without gmrender's `Accept` | test 10 | dms sees an extra request; the probe gets the media, not a session | Nothing; harmless |
| **May reach dms over IPv6** | tests 2026-11-27 | dms must answer with an address the Snapcast server listens on | dms prefers the interface's IPv4 address |
| **Sends its volume on every Play** | finding 6 | Overwrote a volume set in Snapweb at each track | Solved with `pulsesink`: one volume per room (finding 12), Play sends nothing |
| **Resume after a long pause failed** (it offered a restart, which worked) | host test 18, 2026-11-29 | Not BubbleUPnP's fault: `session-sender` closed the paused session after `--idle-exit` | Fixed: `--pause-exit`, default 30 min |

## tutonaut

A Python/Tk UPnP control point for the desktop (`dlna/tutonaut-upnp-control`,
not under git yet; the user plans a GitHub repository for fixes). One of the few
desktop DLNA control points. Its README says playback with this release wasn't
tested. Its views are tailored to MiniDLNA.

| Glitch | Seen | What it means | What we do |
|---|---|---|---|
| **No title and artist:** `SetAVTransportURI` with an empty `CurrentURIMetaData` (no DIDL) | 2026-11-28 (finding 4); host test 18, 2026-11-29 | The renderer knows the title only from the stream's tags. In a session, gmrender reports the session's track anyway. But the `pipewiresink` titles stopgap has no title (it needs it before the stream starts): room 2 showed only its name | With `pulsesink`, or the patched `pipewiresink`, the session's tags show the title. A fix in tutonaut: send the item's DIDL |
| **No volume and mute controls** | host test 18, 2026-11-29 | Its room's volume can't be set from tutonaut | pavucontrol (with `pulsesink`, it's the room's volume), or Snapweb (not in the DLNA setup yet, `docs/dlna-design.md`) |
| **Showed only one dms item** (the one playing on room 1), though dms served 16 | test 13, 2026-11-28 (finding 4) | Room 2 couldn't pick the same item freely | Open: browse dms from the root while nothing plays; compare with BubbleUPnP |
| **Play and Pause before any URI** | finding 4 | Errors on the renderer (`Playing failed (704)`, `Transition to PAUSE not allowed (701)`); harmless | A fix in tutonaut: disable the buttons until a track is set |
| **Its queue glitched at the first change:** it sent the ended track again, then 8 s later the right one | test 13, 2026-11-28 (finding 4) | The restarted session played on unheard to its end (finding 5) | Worked afterwards; to watch |
