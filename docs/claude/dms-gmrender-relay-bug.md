# dms, gmrender and dlna-relay: the next track is silent or noise (plan, 2026-12-30)

Status (2027-01-01): **not reproduced yet.** In the devcontainer, with
`scripts/upnp-ctl.sh` as the control point and no gapless, the next track works:
with the relay, with a rate change (44.1 → 48 kHz) and with a 400 ms sink buffer,
both rooms within about ±1 ms. Hypothesis 3 (format change) is ruled out for that
path. Gapless (`SetNextAVTransportURI`) hangs gmrender, also without the relay
(`docs/claude/gapless-todo.md`), but BubbleUPnP's "Gapless Play" is off by default.
Next: BubbleUPnP itself on two rooms the phone can see, and its options "Use Send of
Events" and "Recognize external Stop".

## What the user saw (2026-12-30, another computer)

- dms and gmrender from our forks, Snapcast sessions on, BubbleUPnP (BU) as the
  control point.
- **Without the relay:** works. The user's impression: Snapcast adjusts the timing
  in the first seconds of every track.
- **With dlna-relay** and a second gmrender (on a Bluetooth speaker): the first track
  plays in sync in both rooms. **The next track never worked:** BU shows it playing,
  pavucontrol shows audio going to both sinks, but there is nothing to hear, or only
  some noise. That happened in every attempt.

## What we know already

- **A `HEAD` never opens a session; only a `GET` does** (`docs/session-sender.md`,
  "dms asks the daemon"; `docs/dlna/dlna-snapcast-protocol.md`). The user remembered
  it the other way round: that the daemon gets ready to stream on the `HEAD`. It
  doesn't. A `GET` with `Accept: audio/x-snapcast-tcp` makes the daemon start a helper
  with `--paused`. The first room's Play (PAUSED → PLAYING in `snapsrc`, rule 1 of
  `docs/snapsrc-session-control.md`) resumes the session. Then `snapsink` stamps the
  audio as it plays, from the pipeline clock. So no timestamps are made ahead of
  time. A second room's `GET` reuses the running session and joins it in sync.
- **Gapless (`SetNextAVTransportURI`) into a session isn't handled.** The next track
  starts after `stopped` (`docs/dlna/dlna-design.md`, "Known limits").
- **Each session has its own format:** the helper's caps fix only `S16LE`, so the rate
  and channels come from the file. Two tracks may have different codec headers.
- **In sessions, the relay hands on only the tracks and Play,** never Pause or Seek
  (`crates/dlna-relay/README.md`, "With Snapcast sessions").
- **The adjustment in a track's first seconds** is probably the known start-up
  alignment: `snapsrc` slaves the audio sink (`adjust-sink`), and `resample` slaving
  takes a moment to converge (`docs/testing.md`; `docs/architecture.md`, "Audio sink
  slaving"). To measure, not to guess.

## Hypotheses, most likely first

1. **One room's old pipeline acts on the new session.** At the track change, room 2's
   pipeline for track 1 may still be connected, or may change state, after room 1 has
   moved the group onto track 2's session. If both rooms are in one Snapcast group, a
   state change of the old pipeline reaches the group (rule 1). Rule 4 says only
   PAUSED ↔ PLAYING acts on the group, so this needs checking against the logs, not
   just the rules. If it does happen, it pauses or stops track 2 for everyone, while BU
   and pavucontrol still show playing. The server sends silence when paused.
2. **Two instances of one room.** The new `snapsrc` connects with the same host id
   while the old one is still connected. The server then counts it as a second
   instance (another client id, a new group, a default stream). The room then plays
   the wrong stream, or none, until the old instance is gone.
3. **A format change at the stream switch.** Track 2's session has another rate or
   channel count, and a client that switches streams on one connection decodes the new
   chunks with the old codec header. That would explain noise. It doesn't explain why
   it only happens with the relay, unless the relay's timing makes a switch on one
   connection more likely.
4. **The relay's timing.** The follower gets track 2 seconds after the master. The
   session is already running then, so a late joiner should be in sync at once; a
   timeout (dms 10 s, gmrender 15 s) would play the plain file instead.

## What to collect on the host (next run)

`target/dlna-logs/`, or wherever the run logs: `daemon.log` (next to the socket,
with `GST_SNAPCAST_DAEMON_LOG=debug`), dms, both gmrenders with
`GST_DEBUG=snapsrc:5,snapcast*:4`, and the relay with `-v`. Also `Server.GetStatus`
(port 1705) once before and once just after the track change: which clients there
are, their instances, groups and streams, and the sessions' status.

## Reproduce in the devcontainer

- **Setup:** the daemon, dms (`-snapcastStream`), two gmrenders
  (`--snapcast-sessions`), and `dlna-relay` with room 1 as the master, as in
  `scripts/test-term*.sh`. Don't run `dlna-build` during a host test
  (`docs/testing-host.md`).
- **Control point:** `scripts/upnp-ctl.sh` in place of BU: `uri` and `play` for track
  1, then at `STOPPED` the next `uri` and `play`. That's what the dms and gmrender logs
  of the host run should show BU doing; check them. If BU sends
  `SetNextAVTransportURI` instead, add a `next URL` action.
- **Recording instead of listening:** each gmrender gets
  `--gstout-audiopipe "audioconvert ! audio/x-raw,format=S16LE ! wavenc ! filesink location=…"`.
  `wavenc` doesn't slave, so the recording doesn't show the sink's adjustment; for
  that, record from the `snd-aloop` card as `make test-aloop` does.
- **Test tracks:** generated with GStreamer, 20 s each. Track 1 is 440 Hz and track 2
  is 660 Hz, so the recording shows which track plays. Add a short click every
  second, for the offset between the rooms. One pair at the same rate, and one pair
  with 44.1 kHz then 48 kHz, for hypothesis 3.
- **Analysis without a byte comparison** (Snapcast drops, stretches and pads, so bytes
  won't match). Per 50 ms window:
  - the level (RMS): silence or sound;
  - the strongest of the expected tones (Goertzel, pure Python: numpy isn't in the
    container), to see which track plays, or noise when neither tone dominates;
  - the times of the clicks in both recordings, which give the sync offset between
    the rooms and how it settles in the first seconds.

  Pass: both rooms play track 2's tone within a few seconds of the change, with
  clicks less than about 5 ms apart.

## A "client reset" command?

The user's idea: a command that clears all client buffers and starts streaming anew.

- **What it would be:** Snapcast's protocol has no reset. A client clears its buffer
  when it changes streams or connects again, so a reset means a reconnect. `snapsrc`
  could offer that as an action signal, or the daemon as a JSON-RPC method for its
  own clients.
- **Why only later:** it would hide the bug rather than fix it. As a way out for
  users, it's worth it once the cause is known, and only if no clean fix prevents the
  stuck state. Decide after the reproduction.
