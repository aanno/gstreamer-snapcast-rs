# dms, gmrender and dlna-relay: the next track is silent or noise (2026-12-30 – 2027-01-01)

## Summary (2027-01-01)

Status (2027-01-01, evening): **both reproduced on unke. The silent room: a race in snapcast-rs's server when a client's group changes stream right at connect (below, run 20270101-182226). The bends: a combined sink on unke, confirmed.** The
bends' cause isn't the relay, the track change or Snapcast's timeline but the
audio sink's clock slaving on a PipeWire graph with a coarse, changing clock.

1. **The next track works** in every setup tried: the devcontainer
   (`scripts/upnp-ctl.sh`), this host and unke (BubbleUPnP on the phone, four rounds
   of its renderer options each). Every track played in both rooms, the right one.
   The silence of 2026-12-30 is still unexplained; the one way found to get it is
   gapless, below.
2. **Gapless into a session hangs gmrender** (silent, reports `PLAYING`), with or
   without the relay: `docs/claude/gapless-todo.md`. BubbleUPnP doesn't trigger it:
   even with its "Gapless Play" on it sent no `SetNextAVTransportURI`.
3. **BubbleUPnP's defaults are right** for the relay with sessions; its options
   "Use Send of Events" and "Recognize external Stop" change nothing that matters
   (`docs/dlna/dlna-controllers.md`, "Its renderer options").
4. **On unke the pitch bends**, in both rooms: the tone sags by up to 6 % for a
   second or two, or wanders ±1.5 % as a sawtooth, and the rooms drift up to ±25 ms
   apart. That sounds like the reported noise. Not on this host (660 ± 2 Hz, the
   rooms within ±2.5 ms).
5. **It's `pulsesink`'s `resample` slaving** (set by `snapsrc`, `adjust-sink`): with
   `slave-method=none` the same room on unke played clean (the user: "much better").
   `snapsrc`'s own timeline had no jumps.
6. **Not the load, not real-time priority, not only the rate:** the same bends with
   owntone stopped (load 0.1); PipeWire's data loops already run `SCHED_RR`; the
   48 kHz track bends too.
7. **Likely the graph's clock on unke:** `pw-top` shows the null sink `relaybug` in a
   `combined_sink` with the snd-aloop card and HDMI, the graph driven by
   `alsa_output.platform-snd_aloop`, its quantum changing (2048, then 256) and the
   drivers' error counts growing (3 → 6). The rooms' stream clock then comes from the
   aloop card's coarse timer and jumps when the quantum changes; `resample` slaving
   chases it. Also two `relaybug` nodes (one left from an earlier run).
   **Where the `combined_sink` came from:** the user's
   `~/.config/pipewire/pipewire.conf.d/combined-sink.conf`, a
   `libpipewire-module-combine-stream` (`combine.mode = sink`,
   `combine.latency-compensate = true`) whose `stream.rules` match
   `media.class = "Audio/Sink"`: every sink, so also each new one such as
   `relaybug` (or a Bluetooth speaker's), which links them all into one graph with
   one driver. Removed on unke 2027-01-01 (moving the file, then restarting
   PipeWire); to keep such a sink, match the wanted sinks by `node.name` instead.
8. **`none` isn't the fix by itself:** without slaving, room 2 stayed a constant
   16.4 ms behind room 1 (the start isn't aligned), and on a real card it would drift
   with the card's clock error.

**Why `resample` at all** (the project's history, checked 2027-01-01): L12
(2026-11-19). A real card drifts from the system clock (a few to hundreds of ppm);
with the default `skew` the output followed the card, up to 40 ms off before the sink
jumped; `resample` kept it within about 1 ms (measured on a −300 ppm card). `none`
passes the card's drift straight through, so it's no option for real cards (on unke
it was clean because the null sink has no crystal of its own). But `resample` was
measured only with `alsasink`, whose position is fine-grained; `pulsesink` on PipeWire
moves in quantum steps. And its rate estimate was already known to be "sometimes
restless" (the open item "snapsrc wander", ±1.5…3 ms in one run of four), with a
remedy noted then: smoothing the sink clock's regression (`window-size`/`timeout`),
or the card clock as pipeline clock with `snapsrc`'s aligner correcting. Unke is the
extreme case of that open item.

**Built 2027-01-01** (items 2–4 of the plan):

- `snapsrc` reads the sink's slaving rate once a second (its clock's calibration,
  `snapsrc/sinkclock.rs`) and warns when it is more than 0.5 % off: once a minute in
  its log, the first time also on the bus. On the devcontainer's aloop card the rate
  settles within ±30 ppm (no warning); on unke it would have warned.
- `make doctor`, section "PipeWire graph": a combine-stream that matches every
  `Audio/Sink`, a `module-combine-sink`, and nodes with errors (`pw-top`).
- `scripts/test-relaybug-host.sh LOCKQ=1`: both rooms ask PipeWire not to change the
  quantum while they play (`pulsesink stream-properties`, `node.lock-quantum`). An
  experiment: whether pipewire-pulse takes it from there is unverified
  (`pw-dump | grep lock-quantum` while it plays).
- A gotcha row in `docs/testing-host.md`.

**Solved? Not yet.** What's open, in order:

1. ~~Fix the silent room in snapcast-rs~~: done 2027-01-01, `aanno/fixes` `fb5506a`
   (`fix(server): a client whose group changes stream at connect stays silent`; a
   test that fails without it). **Still to do: rerun on unke** after `make install`
   there (`scripts/check-installed.sh` must say up to date), with the saved state
   left as it is, `SLAVE2=none` or the defaults, `LISTEN=1`: both rooms must play
   every track. Then an upstream PR candidate for metaneutrons/snapcast-rs.
2. ~~Confirm the combined sink on unke~~: done, room 1 clean without it. Still to do:
   once with the config back, to see `snapsrc`'s warning.
   The Bluetooth speaker test (2026-12-30 had one) stays worth a run after the fix.
3. **Make `resample` robust on PipeWire** (the real fix against such setups): a
   measured experiment, as the open item "snapsrc wander" already planned: the sink
   clock's `window-size`/`timeout`, or the sink at `none` with `snapsrc`'s aligner
   correcting the drift from the sink's delay. Measure with `make test-aloop` and on
   unke with the combined sink back as the reproducer (the user kept the file).
4. **`LOCKQ=1`:** try it on unke with the combined sink back; if it helps and
   pipewire-pulse honours it, consider setting it from `snapsrc` or in the rooms'
   recommended sinks.
5. Gapless into a session: `docs/claude/gapless-todo.md` (not urgent).

## Runs

**Devcontainer 2027-01-01:** **not reproduced.** With
`scripts/upnp-ctl.sh` as the control point and no gapless, the next track works:
with the relay, with a rate change (44.1 → 48 kHz) and with a 400 ms sink buffer,
both rooms within about ±1 ms. Hypothesis 3 (format change) is ruled out for that
path. Gapless (`SetNextAVTransportURI`) hangs gmrender, also without the relay
(`docs/claude/gapless-todo.md`), but BubbleUPnP's "Gapless Play" is off by default.

**Host run 2027-01-01** (`target/relaybug/20270101-152519`, the user's BU on the
phone, `scripts/test-relaybug-host.sh`, four rounds of a1, a2, b1, b2): **not
reproduced either.** In every round every track played in both rooms, the right
tone, the clicks a few ms apart (medians within ±2.5 ms). The rounds: defaults; "Use
Send of Events" on (BU then also subscribed to AVTransport, and kept polling
`GetPositionInfo`); "Gapless Play" on (BU sent **no** `SetNextAVTransportURI`, so
the gapless hang wasn't hit); "Recognize external Stop" on. So the difference must be
in the setup where it failed (the computer "unke", a Bluetooth speaker, the versions
installed there): to find out next.

**Run on unke 2027-01-01** (`target/relaybug/20270101-164719`; an i3-5010U, 2 cores,
4 threads; the same four rounds, all installed up to date): **every track played in
both rooms, the right tone, but worse:**

- **Pitch bends.** In every round, seconds in the middle of tracks read as `NOISE`.
  A close-up (50 ms windows) shows the tone falling from 440 to about 412 Hz (−6 %)
  for about 1.5 s, then coming back over another second: the audio sink correcting a
  large timing error by resampling (`snapsrc` sets `slave-method=resample` on
  `pulsesink`). Often in both rooms at the same moment (50.45 and 50.55 s), sometimes
  in one. That sounds like "noise" and may be the user's report, or half of it.
- **The rooms drift apart** while it happens: offsets within a track up to ±25 ms,
  single clicks up to +83 ms (this host: medians within ±2.5 ms).
- **Not from `snapsrc`'s timeline:** 32 resyncs (two per track, at its start), none
  over 2 ms; the rooms' only warnings are the usual underflow at each track's end.
  So the bends come after `snapsrc`: the sink's slaving, or PipeWire's timing.
- **unke was busy elsewhere:** owntone (another media server) at 15–45 % CPU and an
  I/O wait of about 18 % (dm-crypt writes) during the rounds, both gone between
  rounds 3 and 4; the CPU was otherwise 65–75 % idle.
- The next track was never silent; BU sent no `SetNextAVTransportURI` in round 4.

**unke without owntone, 2027-01-01** (`target/relaybug/20270101-173541`, round 1
only; the user paused a1 once): **the same bends**, at a load of 0.1, the CPU 80–97 %
idle and no I/O wait. So the load isn't the cause. A 50 ms trace of a2 shows the
shape: the 660 Hz tone wanders between about 648 and 670 Hz (±1.5 %) as a sawtooth,
rising for about 2 s and dropping abruptly, again and again. On this host the same
track stays at 660 ± 2 Hz (183 of 200 windows exactly 660). That's `pulsesink`'s
`resample` slaving hunting: the stream position it gets from PipeWire on unke must be
coarse or jumpy.

- **Not real-time priority:** PipeWire's `data-loop.0` threads on unke run
  `SCHED_RR` 20 (RTKit grants it; `ps -eLo pid,tid,cls,rtprio,ni,comm`), in
  `pipewire`, `pipewire-pulse` and `wireplumber`.
- **Not only a rate mismatch:** b2 (48 kHz, PipeWire's rate) bends too, by −1 to −5 %.
- **Next:** an A/B run, `scripts/test-relaybug-host.sh SLAVE2=none` (room 1 keeps
  `resample`, room 2 doesn't slave; `snapsrc` leaves a sink alone that isn't at
  `skew`), with `pwtop.txt` (PipeWire's quantum, rates, drivers and errors every
  30 s). If room 2 is clean, the fix is in the slaving: another method, or tuning
  `resample` for PipeWire (or the `alignment-threshold`, `drift-tolerance`). Then
  compare `pw-top` on unke with this host's.

**A/B run on unke, 2027-01-01** (`target/relaybug/20270101-174701`,
`SLAVE2=none LISTEN=1`, round 1; room 1 left the recording at 17:48:10, when the user
moved it to the loopback card to hear room 2 alone): **room 2 (`none`) clean** in all
four tracks, every 50 ms window of a1, a2 and b2 at the track's frequency; the user:
"room 2 is _much_ better!". Room 1 (`resample`) was clean in a1 this time, its only
full track in the recording. Room 2 stayed a constant +16.4 ms behind room 1
through a1 (no drift in 18 s). `pwtop.txt`: the graph driven by
`alsa_output.platform-snd_aloop.0.analog-stereo` (quantum 2048, later 256; ERR 3,
later 6; HDMI the same), `relaybug` inside a `combined_sink`, the stream
`relaybug 1` at quantum 4320.

**unke without the combined sink, 2027-01-01** (`target/relaybug/20270101-182226`,
`SLAVE2=none`, round 1, PipeWire restarted without `combined-sink.conf`): `pw-top`
shows no `combined_sink` and no errors; `relaybug` drives itself (quantum 256).
**Room 1 (`resample`) clean:** every 50 ms window of all four tracks within the
tracker's ±2 Hz of the tone (before: sags of up to −6 %), its resyncs all "off by 0".
So the combined sink caused the bends. **Room 2 was silent all run**, while its
gmrender said `PLAYING`: the silent room, reproduced. Cause, from `daemon.log`: the
server loaded the saved state (`--state-dir`), in which room 2's group still had the
old session stream `dms-b824e8a08333`; room 2 connected on it ("No codec header
registered for stream"), and 0.4 ms later the engine's join moved its group to
`dms-bfb24a2a7469` (`GroupStreamChanged`). Room 1 got "Stream switch" and the codec
header; room 2 didn't, and stayed without a codec (no audio, typefind "not enough
data" after 20 s, and so on for each track). A race in snapcast-rs's
`snapcast-server/src/session.rs` `handle_client`: (a) `session_loop` starts with
`routing_rx.borrow()`, so a change between the initial codec header and the loop is
taken as the current routing and never switches (no codec header for the new stream);
(b) the routing sender is registered only after the state lock is released, so a
change in that gap isn't delivered at all. It doesn't need the saved state: any client
whose group is on another stream when the session joins can hit it, as every
session's `snapsrc` does on each track.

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

## Test setup on the host (2027-01-01)

BubbleUPnP (BU) on a phone is the control point the bug was seen with; the
devcontainer's renderers can't be seen from the phone (below). So the rooms run on
the host, and the devcontainer analyses what they wrote into `target/` (shared).

**Start** (the user, on the host): `scripts/test-relaybug-host.sh [LISTEN=1] [IFACE=…]` (`LISTEN=1` to hear
both rooms mixed, `IFACE=…` to pick the interface). It starts:

- dms "dms relaybug" on port 1339, serving the test tracks in `target/relaybug/music`;
- two gmrenders, "relaybug 1" and "relaybug 2" (ports 49511 and 49512, their own
  UUIDs), with `--snapcast-sessions`, both into one PipeWire null sink `relaybug`:
  room 1 on the left channel, room 2 on the right (an `audioconvert mix-matrix`);
- `dlna-relay run "relaybug 1" --follower "relaybug 2" -v`;
- a recording of the null sink's monitor (`parecord`, 48 kHz S16LE stereo), so both
  rooms have one time base;
- `Server.GetStatus` every 2 s (port 1705), for the clients' instances, groups and
  streams before and after a track change;
- the Snapcast daemon only if none runs (then with a debug log); a running one is
  used, and it keeps the two test rooms in its state file afterwards (harmless).

Your usual dms and rooms can keep running. For every UPnP request BU sends in the
room logs, build gmrender with `make dlna-build GMR_CPPFLAGS=-DENABLE_ACTION_LOGGING`
first (not during a host test; a plain `make dlna-build` undoes it).

**Run** (the procedure of 2027-01-01, four rounds in one run of the script):

- **Before:** in BU, pick the media server "dms relaybug" and the renderer
  "relaybug 1" (the master). Set all of the renderer's BU options to their defaults
  (`docs/dlna/dlna-controllers.md`, "Its renderer options"). Too loud with
  `LISTEN=1`? Turn down the computer's output, not BU's volume: BU's volume reaches
  both rooms and lowers the recording too (the analysis copes down to about −60 dB).
- **Each round:** type `start round N (<option>)` at the prompt, set the option in
  BU, put a1, a2, b1, b2 into BU's queue and start a1; type a note for anything odd
  at once (`a2 silent, BU shows playing`); let the queue play through (about 1.5
  minutes) without touching BU; type `end round N`; set the option back to its
  default.
- **The rounds:**
  1. all defaults (the case of 2026-12-30);
  2. "Use Send of Events" on;
  3. "Recognize external Stop" on;
  4. "Gapless Play" on (the gapless hang, `docs/claude/gapless-todo.md`, if BU sends
     `SetNextAVTransportURI`; so far it didn't).
- **After:** Ctrl-C. Each note in `events.txt` has the local time; `analyze.py`
  prints the same local time if the analysis runs with the recording machine's time
  zone (`TZ=Europe/Berlin`; the devcontainer's is UTC).

**Output:** `target/relaybug/<date-time>/`: `rec.wav` and `rec.start`, `room1.log`,
`room2.log`, `dms.log`, `relay.log`, `status.jsonl`, `events.txt`, `info.txt` (CPUs,
load, `scripts/check-installed.sh`), `top.txt` (the busiest processes every 5 s)
and, if the script started the daemon, `daemon.log`.

**On another machine** (e.g. unke, 2 cores): the repository there with
`make install` and `make dlna-build`, and the test tracks copied over (`target/` is
not in git): `rsync -a target/relaybug/music <machine>:<repo>/target/relaybug/`.
Afterwards copy the run's folder back into this checkout's `target/relaybug/` (the
whole folder; `rec.wav` is about 11 MB a minute) for the analysis.

**Analysis** (the devcontainer):

```sh
D=target/relaybug/<date-time>
python3 -I scripts/relaybug/analyze.py $D/rec.wav --start "$(cat $D/rec.start)"
python3 -I scripts/relaybug/spectrum.py $D/rec.wav 38 39 0   # a closer look
```

`analyze.py` prints, per second and room, silence (`-`), the tone (440 or 660 Hz:
which track plays) or `NOISE` (sound without a clean tone: stutter, wrong decoding),
only where that changes; then the offset room 2 − room 1 per run of clicks (median,
min, max) and clicks only one room played. `NOISE` in the first or last second of a
track is the track's edge, not a fault. The wall-clock times match the logs and
`events.txt`. Pass: both rooms play each track's tone within a few seconds of the
change, clicks less than about 5 ms apart.

**Why not the devcontainer's rooms from the phone:** rootless Podman's network
(pasta) passes no SSDP multicast to the LAN, and the container's ports aren't
published. SSDP re-announcers such as `dlnapass` (Go, MIT) or `dlnaproxy` (Rust,
GPL-3.0) only send the `alive` messages for a device; the phone would still need to
reach gmrender's description, SOAP and event URLs directly. That would mean
publishing the rooms' ports in the devcontainer's `runArgs` (a rebuild) plus the
re-announcer on the host. Not worth it while the host can run the rooms itself.

## The devcontainer setup (2027-01-01)

What found the gapless hang, with `scripts/upnp-ctl.sh` as the control point:

- **gmrender** built out of tree in a scratch directory (`target/dlna`'s is linked
  against the host's libupnp, `docs/testing-devcontainer.md`), on `-I eno1`.
- **Recording:** both rooms play `alsasink device=default` (the dmix on loopback
  subdevice 2) through the same mix matrix as on the host, recorded with
  `arecord -D hw:Loopback,1,2 -f S16_LE -r 48000 -c 2`. `alsasink` slaves as a real
  sink does, so the recording shows the sink's adjustment too.
- **Control:** `uri` and `play` for track 1; at `STOPPED`, `uri` and `play` for track
  2 (what BU did in host test 31: `EndOfTrack`, then `SetUri` about 1 s later). For
  gapless: `next URL` 5 s into track 1.
- **Test tracks:** `scripts/relaybug/gen-track.py` (20 s, a 440 or 660 Hz tone and a
  click every second), encoded to FLAC with `flacenc`: `a1-440-44k`, `a2-660-44k`,
  `b1-440-44k`, `b2-660-48k` (the second pair for hypothesis 3).
- **Analysis without a byte comparison** (Snapcast drops, stretches and pads):
  `scripts/relaybug/analyze.py`, pure Python (numpy isn't in the container).

Results: see Status at the top.

## A "client reset" command?

The user's idea: a command that clears all client buffers and starts streaming anew.

- **What it would be:** Snapcast's protocol has no reset. A client clears its buffer
  when it changes streams or connects again, so a reset means a reconnect. `snapsrc`
  could offer that as an action signal, or the daemon as a JSON-RPC method for its
  own clients.
- **Why only later:** it would hide the bug rather than fix it. As a way out for
  users, it's worth it once the cause is known, and only if no clean fix prevents the
  stuck state. Decide after the reproduction.
