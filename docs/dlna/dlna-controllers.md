# DLNA control points: what we found

The control points we tried with the DLNA PoC (`docs/dlna/dlna-design.md`), and what they
do differently or wrong. One section per control point, with a table of
glitches: what we saw, what it means for us, and what we do about it. Details
and logs are in `docs/dlna/dlna-tests.md` (findings) and `docs/testing-host.md`
(host tests). Add a control point when we try one.

So far: **BubbleUPnP** (Android, the main one), **tutonaut** (desktop,
Python/Tk) and **yaacc** (Android, the second room's in the host tests since
2026-12-05). All control one renderer (room) at a time, so for two rooms we use
one control point per room (`docs/dlna/dlna-tests.md` finding 3).

## Summary

| | BubbleUPnP | tutonaut | yaacc |
|---|---|---|---|
| Title and artist to the renderer (DIDL in `CurrentURIMetaData`) | yes | **no** (empty) | not checked |
| Volume and mute | yes | **no** (no controls) | yes, and shows changes made elsewhere |
| Rooms at a time | one | one | one |
| Queue: next track at the end of a session | yes | yes, with a glitch at the first change | yes (host test 31 run 4, without the relay) |
| Shows a track set by another control point (the relay) | not needed so far (the master) | not tried | **no**: shows its own queue's track |
| Shows Pause and Play made elsewhere | yes | not tried | yes |
| Session resource of an unknown MIME type | refused, silently | not tried | not tried |
| Play/Pause before a track is set | not seen | sends them (errors 704, 701) | not seen |
| Browsing dms | all items | showed only one item | not checked |
| Gapless (`SetNextAVTransportURI`) | not sent, even with its "Gapless Play" on (2027-01-01) | not seen | not seen |

## BubbleUPnP

Android, the control point the PoC is built and tested with.

| Glitch | Seen | What it means | What we do |
|---|---|---|---|
| **Follows one renderer at a time.** Switching to another renderer stops the one before | test 13, 2026-11-28 (finding 3) | One BubbleUPnP can't keep two rooms playing | One control point per room: a second BubbleUPnP instance, or tutonaut |
| **Refuses a resource whose MIME type it doesn't know** (`audio/x-snapcast`), or a second resource with a `snapcast:` protocol, silently: it never sends `SetAVTransportURI` | tests 1–9, 2026-11-27 | The session can't be offered as an extra resource | The session is negotiated on the ordinary resource URL (`docs/dlna/dlna-snapcast-protocol.md`) |
| **Sends its own DIDL**, with only the chosen `<res>`, and rewrites the fourth `protocolInfo` field | tests 2026-11-27 (`docs/dlna/dlna-design.md`) | The renderer gets title, artist and album from BubbleUPnP, not from dms | Nothing; gmrender's titles stopgap uses this DIDL |
| **Probes each URL once** before sending it to the renderer, without gmrender's `Accept` | test 10 | dms sees an extra request; the probe gets the media, not a session | Nothing; harmless |
| **May reach dms over IPv6** | tests 2026-11-27 | dms must answer with an address the Snapcast server listens on | dms prefers the interface's IPv4 address |
| **Sends its volume on every Play** | finding 6 | Overwrote a volume set in Snapweb at each track | Solved with `pulsesink`: one volume per room (finding 12), Play sends nothing |
| **Resume after a long pause failed** (it offered a restart, which worked) | host test 18, 2026-11-29 | Not BubbleUPnP's fault: `session-sender` closed the paused session after `--idle-exit` | Fixed: `--pause-exit`, default 30 min |

### Its renderer options

BubbleUPnP has options per renderer (the renderer's settings in the app; the names
as the user's app shows them). Tested on 2027-01-01 with the relay and Snapcast
sessions (`scripts/test-relaybug-host.sh`, `docs/claude/dms-gmrender-relay-bug.md`):
four tracks in a row on the master, one option changed per round. In every round
every track played in both rooms, in sync (medians within ±2.5 ms).

| Option | Default | What we saw (2027-01-01) | Recommended with dlna-relay and sessions |
|---|---|---|---|
| Use Send of Events | Off | On: BubbleUPnP also subscribes to the renderer's AVTransport events and still polls `GetPositionInfo` (about once a second while playing) and `GetTransportInfo`. Worked both ways | Off (the default); On works too |
| Recognize external Stop | Off | No visible difference; worked both ways. The relay sends the master nothing, so the master's stops are its own | Off (the default) |
| Gapless Play | Off | On: still **no** `SetNextAVTransportURI`; the next track came after `STOPPED` as usual. gmrender would hang on gapless into a session (`docs/claude/gapless-todo.md`) | **Off** (the default), until gapless into a session is fixed |
| Audio Format | Auto | not tested | Auto. LPCM or WAV would make BubbleUPnP convert the audio itself and hand the renderer its own URL, not dms's: no session (expected, not tested) |
| Max. Samplerate (kHz) | Unlimited | not tested | Unlimited, for the same reason (a limit means converting) |
| Mixdown multi channel to stereo | Off | not tested | Off (converting) |
| 24 Bit to 16 Bit | Off | not tested | Off (converting). The session is 16 bit anyway (`S16LE`, `docs/dlna/dlna-design.md`) |
| Volume Limit | 100 | not tested | 100; the room's volume is the Snapcast client's (finding 12) |
| Supports Shoutcast | On | not tested | On; not about dms's files |
| Mime-Type Check | On | not tested | On (the default); the session is negotiated on the ordinary URL and MIME type (`docs/dlna/dlna-snapcast-protocol.md`) |
| Use Proxy for Qobuz Tracks | Off | not tested | Off; not about dms's files |

In short: **BubbleUPnP's defaults are right for the relay with sessions.** What to
avoid is anything that makes BubbleUPnP convert or proxy the audio, and gapless.

## tutonaut

A Python/Tk UPnP control point for the desktop (`dlna/tutonaut-upnp-control`,
not under git yet; the user plans a GitHub repository for fixes). One of the few
desktop DLNA control points. Its README says playback with this release wasn't
tested. Its views are tailored to MiniDLNA.

| Glitch | Seen | What it means | What we do |
|---|---|---|---|
| **No title and artist:** `SetAVTransportURI` with an empty `CurrentURIMetaData` (no DIDL) | 2026-11-28 (finding 4); host test 18, 2026-11-29 | The renderer knows the title only from the stream's tags. In a session, gmrender reports the session's track anyway. But the `pipewiresink` titles stopgap has no title (it needs it before the stream starts): room 2 showed only its name | With `pulsesink`, or the patched `pipewiresink`, the session's tags show the title. A fix in tutonaut: send the item's DIDL |
| **No volume and mute controls** | host test 18, 2026-11-29 | Its room's volume can't be set from tutonaut | pavucontrol (with `pulsesink`, it's the room's volume), or Snapweb (not in the DLNA setup yet, `docs/dlna/dlna-design.md`) |
| **Showed only one dms item** (the one playing on room 1), though dms served 16 | test 13, 2026-11-28 (finding 4) | Room 2 couldn't pick the same item freely | Open: browse dms from the root while nothing plays; compare with BubbleUPnP |
| **Play and Pause before any URI** | finding 4 | Errors on the renderer (`Playing failed (704)`, `Transition to PAUSE not allowed (701)`); harmless | A fix in tutonaut: disable the buttons until a track is set |
| **Its queue glitched at the first change:** it sent the ended track again, then 8 s later the right one | test 13, 2026-11-28 (finding 4) | The restarted session played on unheard to its end (finding 5) | Worked afterwards; to watch |

## yaacc

Android ([yaacc](https://github.com/tobexyz/yaacc-code)), the control point for room 2
in the host tests since test 27 (2026-12-05), with `dlna-relay` making room 2 follow
room 1. Pause, Play and Seek work, and it shows the state changes another room made
(host test 31, 2026-12-13: Pause on BubbleUPnP showed as Paused in yaacc). Its
trouble is its queue when someone else changes its renderer's track.

| Glitch | Seen | What it means | What we do |
|---|---|---|---|
| **Shows its own queue's track, not the renderer's.** When the relay set room 2's next track (at the end of the track, or after BubbleUPnP's next), yaacc kept showing the track before; gmrender's `LastChange` events carry the new URI and title | host test 31, runs 2 and 3, 2026-12-13 | The user sees the wrong track for room 2; it plays the right one | Nothing on our side (the events are right). A likely yaacc issue: follow `CurrentTrackURI`/`CurrentTrackMetaData` from the renderer's events. Worth reporting upstream after a check with yaacc alone (two yaacc instances, one changing the other's renderer) |
| **Sends its queue's track by itself, late:** at 10:55:50 it sent room 2 track 4 again (Stop, Stop, `SetAVTransportURI`, Play), 45 s after the relay had set track 4 (the relay's log has no request then). Similar in test 27 (11:21:44: track 01 again) | host tests 27 (2026-12-05) and 31 runs 3 and 4 (2026-12-13; run 4: 11:12:25, 22 s after the relay) | With sessions harmless: the same item is the same session, and room 2 rejoined it in sync. Another item takes the room out of the group (the relay lets it go: its own music) | Unclear whether the user pressed anything in yaacc then; to watch. Probably the same stale queue as above (its "next" from the track it believed was playing) |
| **Offers itself as a Snapcast source:** it sent the daemon's Snapcast control port `Stream.AddStream` with `tcp://0.0.0.0:4953?name=YAACC%20YAACC%20…&mode=server&sampleformat=48000:16:2&codec=flac` (three times in 40 s), apparently to stream the phone's audio into the server it found | host test 31 run 5, 2026-12-14 (the name points to yaacc; the log has no peer address) | It would add a stream of its own to our server. snapcast-rs refuses it (sources are the application's), with a WARN in `daemon.log` | Nothing for now. The nearest plan is option C in `docs/pipewire.md`, a TCP input in the daemon, but with `mode=client` (the daemon connects); yaacc's `mode=server` would have the daemon listen on port 4953 |
| **Lost its place after a Stop:** after room 2's Stop it showed track 1 again; two "next" presses brought it to the right track, and room 2 rejoined the running session in sync | host test 31 run 2, step 6, 2026-12-13 | The user has to find the track again | Nothing on our side |
