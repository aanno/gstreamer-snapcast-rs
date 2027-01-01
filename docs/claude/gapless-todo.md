# Gapless play into a Snapcast session hangs gmrender (todo, 2027-01-01)

Status: **reproduced in the devcontainer, not fixed.** Found while looking for the
relay's silent next track (`docs/claude/dms-gmrender-relay-bug.md`). It's probably
not that bug: BubbleUPnP's "Gapless Play" is off by default, and the user didn't
switch it on.

**Who hits it** (updated 2027-01-01, after the host run with BubbleUPnP): not
BubbleUPnP. Even with its "Gapless Play" on, it sent gmrender no
`SetNextAVTransportURI` (`docs/dlna/dlna-controllers.md`, "Its renderer options").
So it takes a control point that does send it (none of ours so far), or `dlna-relay`
passing on a master's next item to a follower. The fix isn't urgent, but the hang
is silent and looks like playing, so it stays a todo.

## What happens

A control point that sends `SetNextAVTransportURI` during a track (gapless) leaves
gmrender silent on the next track, while it reports `PLAYING` and its position stays
at the end of the old track (e.g. `0:00:18 / 0:00:20`). It happens **with one room
and no relay, too.** Without gapless (the next `SetAVTransportURI` and `Play` after
`STOPPED`), the next track works, also with the relay, a rate change (44.1 → 48 kHz)
and a 400 ms sink buffer: both rooms within about ±1 ms of each other.

The sequence (gmrender `aanno/snapcast-on-representation` 984c8a2, dms 1fd9c5b):

1. `SetNextAVTransportURI` resolves the next item at once (`output_set_next_uri()`
   in `src/output.c`): a `GET` to dms opens the next track's session, paused. That's
   the early start the user remembered (it's the next URI, not a `HEAD`).
2. At the end of the track, playbin's `about-to-finish` (`prepare_next_stream()` in
   `src/output_gstreamer.c`) sets the session URI, and playbin starts a new `snapsrc`
   from the old source's streaming thread.
3. **The old `snapsrc` stays connected.** `Server.GetStatus` shows each room twice:
   instance 1 on the old track's stream, instance 2 (`<id>#2`) on the new one, each
   in its own group.
4. **The new `snapsrc` never pushes a buffer.** It connects, joins the stream, syncs
   its time, and can even resume the session ("Joined a paused group with the user's
   Play"). No `Pushing … frames` follows, and the sink gets nothing from it.

With the relay, the follower played the next track only by chance: the relay sent it
a plain `SetUri` 17 ms after its own gapless switch, which rebuilt its pipeline. Then
the relay saw the follower `STOPPED` while the stuck master said `PLAYING`, and kept
starting the track again in the follower.

**Not known yet:** why the new source stays silent. Likely a live source and playbin's
gapless switch (made for files: the next group prerolls while the old one drains; a
live source doesn't preroll). To confirm with playbin's and `uridecodebin`'s debug
output, not to assume.

## Fix direction

In gmrender: no gapless switch into or out of a session. When the current or the
next URI is a session, let `about-to-finish` do nothing and, at the end of the
track (EOS), start the next one fresh (`READY`, set the URI, `PLAYING`), as an
explicit `SetAVTransportURI` plus `Play` does, which works. Keep resolving the next
URI early (step 1): the session then waits, paused, and the fresh start is quick.
Check that the old `snapsrc` disconnects (one instance per room in
`Server.GetStatus`). Plain files keep real gapless playback.

Open: whether `snapsrc` should also handle playbin's gapless switch itself (a second
instance while the first drains). Probably not: a session's end is the group's, and
the rooms start the next session together anyway.

## Reproduce

The devcontainer setup of `docs/claude/dms-gmrender-relay-bug.md` ("The devcontainer
setup"), then with `scripts/upnp-ctl.sh`:

```sh
scripts/upnp-ctl.sh "$ROOM1" uri  "http://<host>:1338/res?path=a1.flac"
scripts/upnp-ctl.sh "$ROOM1" play
sleep 5
scripts/upnp-ctl.sh "$ROOM1" next "http://<host>:1338/res?path=a2.flac"
# after the track: 'pos' stays at the old end, 'state' says PLAYING, no sound
```

Test tracks: a 440 Hz tone for the first and 660 Hz for the second, so a recording
shows which one plays.
