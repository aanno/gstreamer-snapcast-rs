# Multiroom sources in GStreamer: conventions, and snapsrc's session control

Status: **design, decided in its main points** (the user, 2026-12-12). Step 1 built
(2026-12-13): conventions 3 and 6 in `snapsrc`, and gmrender's side on the fork branch
`aanno/snapcast-on-representation` (`d9f1624`: the identity as a context on playbin;
the position needed no gmrender change: `GetPositionInfo` shows the group's). Step 2's
Seek built (2026-12-13), its `transport-controls` moved on to step 3. Step 3 built
(2026-12-13): Pause and Play, `request-state` and `transport-controls` in `snapsrc`;
gmrender follows `request-state` (`043fec4`) and reports the shared controls
(`ea50173`, with PR #302's `PlayMedium` fix cherry-picked, `8e3b084`). Step 4 built
(2026-12-13): the redirect, and gmrender follows it (`89e8ef3`). Step 5 built
(2026-12-13): the volume (section 3.7); gmrender shows playbin's volume (`782c5fc`).
Host test 31 (2026-12-13, run 2) found convention 10 missing, the end of the track
(section 3.8): built the same day in `snapsrc` (`699fed5`), gmrender needs nothing.
Next: test 31 again from step 7.
Part B of `docs/upstream/gmrender-representations-plan.md`. Later, sections 1–3 become
a protocol document of their own (e.g. `docs/gst-multiroom-conventions.md`, versioned
like `docs/dlna/dlna-snapcast-protocol.md`), for authors of other sources and players.

## 1. What this defines

A **multiroom source** is a live GStreamer source whose stream a group of players plays
in sync, and which is controlled for the whole group: Pause in one room pauses every
room, as with Sonos speakers. A Snapcast session (`snapsrc` playing a
`snapcast-tcp://` URI with a control port) is one. A Squeezebox (slimproto) client, an
AirPlay 2 receiver or an RTP stream with a shared clock could be others.

This document defines **conventions between such a source and the player that uses
it**: what each side does, with names and meanings agreed on top of what GStreamer
already has (state changes, events, queries, messages, contexts, tags). Nothing in them
is Snapcast-specific. The player needs no knowledge of any multiroom system: it follows
the conventions, and whichever source playbin picked for the URI does the rest.

- **The first source:** `snapsrc` (this repository).
- **The first player:** gmrender-resurrect. Today its fork has about 870 lines of
  Snapcast code in its GStreamer output (`aanno/fixes`); with these conventions,
  upstream gmrender needs only small general changes and no Snapcast code
  (`docs/upstream/gmrender-representations-plan.md`, B).
- **Not part of the conventions:** how the player finds a multiroom stream (for DLNA:
  the representation negotiation, gmrender PR #303), and each system's URI scheme and
  MIME type.

**Neither side may assume the other follows the conventions.** A source must work in
`gst-launch-1.0`; a player must work with ordinary sources. So every convention says
what happens without it (section 2).

## 2. The conventions

| # | Convention | Direction | With the convention | Without it (the source doesn't follow it, or the player ignores it) |
|---|---|---|---|---|
| 1 | **State changes act on the group:** the user's Pause (PLAYING → PAUSED) pauses the group, Play (PAUSED → PLAYING) resumes it; other state changes don't (section 4) | player → source | Pause on one room pauses every room; Play resumes all in sync | Only this room's pipeline pauses; a live source drops or buffers meanwhile; the other rooms play on, and this room is out of step afterwards |
| 2 | **A seek event seeks the group** | player → source | Every room jumps together | A live source refuses the seek: the player reports an error, or this room alone jumps and is out of step |
| 3 | **Position and duration queries** are answered from the group's timeline | player → source | The control point shows the track's position and length | `0:00:00` (seen with PR #303 alone); control points may take the track for ended or unseekable |
| 4 | **`request-state` when paused or resumed elsewhere** (`GST_MESSAGE_REQUEST_STATE` with PAUSED or PLAYING) | source → player | The player shows the pause another room or a group controller made, and its pipeline follows | The player keeps showing PLAYING while the room is silent (or PAUSED while it plays); control points show the wrong state |
| 5 | **`transport-controls` element message**, field `shared` (boolean) | source → player | The player reports it (gmrender: `PlaybackStorageMedium`), and a relay sends this room no second Pause or Seek | The player counts the controls as not shared: a relay forwards Pause and Seek, which then reach the group twice; a second Seek moves the group again, possibly in a loop (seen on 2026-12-12). **The dangerous case:** a source that follows 1 or 2 must follow 5 |
| 6 | **`renderer-identity` GstContext**, fields `name` and `id` | player → source (asked by the source) | The group's controllers (Snapweb) show the room's name; rooms on one host stay apart (names, volumes) | The source falls back to its own settings or defaults (the host name); rooms on one host may share an identity, and so a volume |
| 7 | **Tags** for the current item: title, artist, album (standard tags) | source → player | The control point shows what the group plays, also after another room changed it | No title, or the old item's |
| 8 | **`GST_MESSAGE_REDIRECT`** with the new item's URL when a group controller moves the room to another stream | source → player | The player follows it (new URI, its negotiation, the new stream): the URI it reports is right, and a relay notices | The room plays the new stream but reports the old item; a relay doesn't notice the move |
| 9 | **Volume:** the source's `volume`/`mute` (with notify) is the room's volume in the group | both | One volume per room: control point, group controller and desktop mixer agree | Two volumes (the group's and the sink's) drift apart; changes in the group controller don't show in the control point |
| 10 | **The end of the group's track is EOS** (after its audio has played), not a pause | source → player | The player moves on as at the end of a file: its next URI (gapless), or its control point's next item | Added 2026-12-13 (host test 31). Without it: the room is asked to pause, the control point shows Paused and stays on the track; a source that just goes silent leaves the player PLAYING forever |

## 3. The conventions in detail

### 3.1 State changes (1) and seeks (2)

- The source acts on **the user's** Pause and Play only. Section 4 says how it tells
  them from the state changes GStreamer makes for other reasons.
- **No echoes:** the source sends a command only if the group isn't in that state
  already. A Pause that answers its own `request-state` (4) sends nothing.
- **Play joins:** PAUSED → PLAYING while the group is paused resumes the group. That is
  the protocol's meaning of Play on a room (`docs/dlna/dlna-snapcast-protocol.md`, section
  4): the user pressed Play in this room.
- **Seek:** the source answers a seek event by seeking the group and reports itself
  seekable while it plays a group stream. A flushing seek flushes this room's pipeline
  as usual; the group's audio after the seek arrives with the group's timing, so the
  room lands in sync with the others.

### 3.2 Position and duration (3)

Answered from the group's timeline: the last known position plus the time since, while
the group plays; the duration of the group's current item. Format `TIME`. Until the
source knows them, it answers as an ordinary live source does.

**Position goes through the segment, not a query answer** (found 2026-12-13): a player
asks its sinks (`GstBin` sends position queries to them), and `GstBaseSink` answers
from its segment and the clock without asking upstream. Measured with playbin before
the change: the time since this room started, while the group had played for seconds.
So the source sends a new segment whose `time` is the group's position, keeping the
running time (`start` = the next buffer's PTS, `base` = its running time). Then every
player's position query is right, with nothing to know. `snapsrc` does that when a
new position arrives and the stream time is more than 250 ms off; an audio sink
doesn't resync on such a segment (`alsasink`, 2026-12-13). After its own seek, the
room takes the target as its position at once (`2dcff2a`) and ignores reports far from
it for up to 3 s (host test 31 step 11 run 2: the sender's next report still carried
the old position, 219 s, 8 s, 219 s, and a relay took the jumps for seeks). The duration does travel
upstream, so it is a query answer. Without convention 4, a group paused while the room's
pipeline plays on lets the position run on with the silence.

### 3.3 Paused or resumed elsewhere (4)

When the group pauses or resumes and this room didn't ask for it, the source posts
`GST_MESSAGE_REQUEST_STATE` (a standard message: "please set the pipeline to this
state"). The player sets the state (and shows it to its control point); by 3.1 that
sends nothing back. A player that ignores the message keeps its state; the source then
plays silence or holds, as it does today.

### 3.4 Shared controls (5)

- **Element message** `transport-controls` on the bus, fields:
  - `shared` (boolean): Pause, Play and Seek on this pipeline reach the whole group;
  - `playback-medium` (string, optional): the value a UPnP renderer may report as
    `PlaybackStorageMedium` while `shared` is true; `snapsrc`: `X-SNAPCAST-SESSION`
    (what `dlna-relay` reads). A player without it reports a value of its own.
- **When:** at READY → PAUSED, before any data, with an explicit true or false, and
  again whenever it changes (session control switched off, the session ended). The
  player **resets to not shared for every new URI** and updates what it reports as
  soon as a message arrives.
- **The small window:** a player may report PLAYING a few milliseconds before the
  message arrives. `dlna-relay` waits until a follower really plays before a late
  join's Seek; forwarded Seeks in that window are the remaining risk, to measure in the
  host test.
- Why a message and not a property or a query (decided 2026-12-12): it is pushed, in
  order with the state changes that caused it, and it is how `snapsrc` already talks to
  its player (`snapcast-session`). A property needs the player to find the source; a
  custom query needs every element in between to forward it.

### 3.5 Identity (6)

- The source posts `need-context` for the context type `renderer-identity` at NULL →
  READY. The player answers (bus sync handler, `gst_element_set_context`) with a
  context whose structure has `name` (what controllers show, e.g. the UPnP friendly
  name) and `id` (stable per room, e.g. the UPnP UUID).
- `snapsrc` maps them to `display-name` and `host-id`. **Properties set explicitly
  win** over the context.
- Why a context (decided 2026-12-12): it is GStreamer's way for an element to ask the
  application for something, at whatever moment the element is created; the player
  needs no knowledge of the source. `g_get_application_name()` would give only a name.

### 3.6 Tags (7) and redirect (8)

- **Tags:** standard tags (title, artist, album) when the group's item changes;
  `snapsrc` does that already, and upstream gmrender already shows tags.
- **Redirect:** when a group controller (Snapweb) moves the room to another stream,
  the source posts `GST_MESSAGE_REDIRECT` with the new item's URL (for `snapsrc`: the
  session's metadata `url`, the item's `http://` URL at the media server). The player
  treats it like a new item from its control point: it reports the URL, sets it
  (gmrender: the representation negotiation finds the stream again) and plays. Cost: a
  gap of about a second when a room is moved. Decided 2026-12-12 (the user: "very
  fitting").
- A redirect without a URL (no metadata `url`): no message, an INFO line in the log
  (once per move). Decided 2026-12-12. Degraded, not wrong: the room still follows the
  move (the server routes the group's audio, the tags change), only the player keeps
  showing the old URI; a Play on it takes the room back to the old stream, as asked.

### 3.7 Volume (9)

Built 2026-12-13 (`snapsrc` `f8d08ee`, gmrender `782c5fc`). The gmrender fork's "one
volume per room" (about 300 lines on `aanno/fixes`) moved into `snapsrc`; the player
does nothing Snapcast-specific:

- **The room's volume element** is the first element downstream with a
  `GstStreamVolume`: `pulsesink` (its stream volume, the desktop mixer's), or the
  `volume` element playsink inserts for sinks without one. Either way it is playbin's
  `volume`/`mute`. `snapsrc` looks for it after each of its first buffers (in playbin
  the source is linked only once data flows). Only in a session with
  `session-control` and `apply-volume`; without such an element (`alsasink`) or with
  `apply-volume=false`, `snapsrc` behaves as before.
- **At the start the element's volume wins** and goes to the server: it is what the
  room last played at (a sink keeps it from track to track, a sound server restores
  it for a new stream), and the server gives a client it doesn't know 100 %.
- **Then both follow each other**, as cubic percent (what desktop mixers and Snapweb
  show): the server's changes go to the element, the element's to the server. A value
  equal to the last synced (1 % slack) is an echo. After `snapsrc` set the element,
  its notifications are ignored for 0.5 s and read once afterwards (the fork's host
  test 18: `pulsesink` confirmed quick steps late, and a replaced step went back).
- `snapsrc` then ramps its own gain to unity: the volume is applied once.
- **The player** shows playbin's volume and mute changes in its control point
  (gmrender: an output volume callback, `RenderingControl` and `LastChange`; general,
  a desktop mixer's change shows too). gmrender's UPnP level is on a dB scale, so the
  numbers differ: level 50 is −20 dB, 46 % cubic. Measured end to end
  (devcontainer, `fakesink`): SetVolume 50 → the server 46 %; Snapweb 25 % → level
  30; mute both ways; no echoes.
- To check in the host test: that `pulsesink`'s restored stream volume reaches the
  server (it arrives after the stream connects, as a notification, so it goes the
  element → server way).

### 3.8 The end of the track (10)

Built 2026-12-13 (`snapsrc` `699fed5`), after host test 31 found it missing: the
nine conventions had no end. A Snapcast session's sender reports `stopped` when its
file ends (dms's sessions: `gst-snapcast-session`; snapsink reports EOS so). `snapsrc`
took every status other than `playing` for a pause (4), so both rooms' control points
showed Paused at the end of each track and never moved on. On `aanno/fixes`, gmrender
itself had treated a `stopped` session as the end of the stream.

- **Playing → `stopped` is the end**, also when a group controller (Snapweb) stopped
  the stream: for the rooms the track is over either way. Paused → `stopped`, or a
  `stopped` session at the start, is not an end (the start's "Play joins" plays it).
- **EOS after the audio:** the room keeps pushing what arrives (up to the server's
  buffer), and `create()` returns EOS at the first gap, so every room hears the
  track to its end. playbin then posts EOS, or, with a next URI, switches to it at
  `about-to-finish` without a gap.
- **gmrender needs nothing:** its EOS handling (STOPPED, or the next URI) is general.
  Tested end to end in the devcontainer: without a next URI, STOPPED at the session's
  end; with `SetNextAVTransportURI`, playbin went on to the next session.
- **Snapweb's "next" is out of reach:** the playlist lives in each room's control
  point, and UPnP has no way for a renderer to ask its control point for the next
  item. The session helper offers `play`, `pause` and `seek` only (`canGoNext`
  false). A next for the group would need the group's playlist in the media server
  (a later topic, not B).

## 4. The user's Pause versus other state changes (decided)

A pipeline passes PLAYING → PAUSED not only when the user pauses:

| Sequence | Cause | Must the group pause? |
|---|---|---|
| PLAYING → PAUSED, stays | the user's Pause | **yes** |
| PLAYING → PAUSED → READY (→ NULL) | Stop: only this room leaves (protocol) | no |
| PLAYING → PAUSED → READY → … new URI | a new track | no |
| PLAYING → PAUSED → PLAYING within milliseconds | lost clock, or the application's buffering handling | no |
| PAUSED → PLAYING at the start (after preroll) | Play on this room | yes: Play (joins, 3.1) |

**Options:**
- **A. The pipeline's target state.** In its PLAYING → PAUSED transition, the source
  looks at the top-level pipeline's target state (`GST_STATE_TARGET`): `set_state` sets
  it before the children change. PAUSED: the user's Pause; READY or NULL: Stop or a
  new track. Deterministic, no timer. To verify: that playbin and `gst_bin` set the
  target before the children's transitions in every case we care about, and that
  reading an ancestor's state from a child's `change_state` is safe (object lock).
- **B. A grace period.** Pause the group only if the pipeline is still PAUSED after,
  say, 100 ms; cancel on PAUSED → READY or → PLAYING. Simple, covers the bounce, but a
  heuristic, and it delays every Pause.
- **C. The player says it.** A custom event or a property set by the player before
  its Pause. Exact, but a convention a player must follow for the most basic action;
  without it, a Pause wouldn't reach the group at all.

**Decided (the user, 2026-12-12): A, with B's grace only as a fallback** if A turns out
unreliable in a case. Before code: a test pipeline per sequence of the table (playbin with
`snapsrc`), logging what the source sees.

**Measured (2026-12-13, playbin, the target read under the pipeline's object lock
from `snapsrc`'s `change_state`, no deadlock):**

| Sequence | Transition in the source, top-level target |
|---|---|
| The user's Pause | PLAYING → PAUSED, target PAUSED |
| Play, a start, a new track | PAUSED → PLAYING, target PLAYING |
| Stop; gmrender's Play of a new URI (READY first); NULL | PLAYING → PAUSED, target READY or NULL |
| The application's bounce (PAUSED, at once PLAYING) | target PAUSED, then PLAYING: like a Pause and a Play |
| A flushing seek | no state change in the source (step 2 takes the seek) |

No buffering or clock-lost message came, even with playbin's `buffer-duration` set:
uridecodebin buffers no `snapcast-tcp://` stream, so gmrender's buffering handling
(the one bounce in gmrender) never runs for a session. So **A without the grace**;
the bounce pauses the group briefly, documented as the limit. Built that way; the
test of two rooms checks it against a mutant that ignores the target.

**`request-state` rules as built:** only on a change of the group's playback status
that differs from the player's target (so no echo of the room's own Pause); the
first status after a start, paused while the player plays, is the user's Play
instead and resumes the group ("Play joins").

**Also decided (2026-12-12):**
- **Default: on** for session URIs, with a property to switch it off. The question was: Whether `snapsrc` follows conventions 1–4 by default for a
  session URI (with a control port), or only with a property (`session-control`). On:
  any convention-following player works out of the box, but an application that
  pauses for its own reasons pauses the group. Off: safe, but every player must know a
  Snapcast property, which the conventions want to avoid.
- **The redirect's URL:** not required. Used when the session has it (dms's sessions
  do), an INFO line when not (3.6).

## 5. Building it

In `snapsrc` first (this repository, with tests), then the matching general changes in
gmrender (one PR each, after #303's outcome), with `aanno/fixes` following each step so
the fork keeps working on the host:

| Step | `snapsrc` | gmrender (general) | Risk |
|---|---|---|---|
| 1 | position and duration (3); the `renderer-identity` context (6). **Built 2026-12-13** | set the context on playbin (it passes it on; no `need-context` handler needed). **Built**, `d9f1624` | low |
| 2 | seek → the group's seek (2); the `session-control` property. **Built 2026-12-13** | nothing: a UPnP Seek arrives as `setPosition` (tested) | low |
| 3 | section 4 settled; Pause and Play (1); `request-state` (4); `transport-controls` (5). **Built 2026-12-13** | handle `request-state` (`043fec4`); report `transport-controls` (`ea50173`). **Built**, tested with a second room | **the hard part** |
| 4 | redirect (8). **Built 2026-12-13** | follow a redirect like a new item (`89e8ef3`). **Built**, tested with a representation-offering media server | medium (a gap on a move) |
| 5 | volume (9). **Built 2026-12-13** | show playbin's volume and mute (`782c5fc`). **Built**, tested end to end | medium (the fork's 300 lines) |
| 5a | the end of the track (10), found by host test 31. **Built 2026-12-13** (`699fed5`) | nothing (its EOS handling is general; tested) | low |

`transport-controls` moved from step 1 to step 3 (2026-12-13): conventions 1, 2 and 5
must arrive together before anything runs next to a relay. With Seek but no message
(steps 2 to 3), a relay forwards Seek and the group seeks once per room. With the
message but no Pause, a relay stops forwarding Pause, which then reaches nobody.
The gmrender branch isn't deployed before step 5, so steps 2 and 3 may sit apart.
The seek doesn't flush the room: the group's audio after the jump arrives with the
group's timing, and the room's buffered audio plays out like every other room's.

Tests per step: `snapsrc` integration tests against an embedded server with a session
(control API), as far as possible without sound devices; the host test with two rooms
and `dlna-relay` at the end of steps 3 and 5.
