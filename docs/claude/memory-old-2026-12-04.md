# Project memory, archive 2026-11-22 to 2026-12-04

**Archive, frozen.** This is `memory.md` as it stood on 2026-12-04, after Snapweb for
DLNA (Plan step 2) was done. It keeps the history of that period: the shared server
daemon, the DLNA PoC steps 1–5, the PipeWire work, the session helper and the daemon's
sessions, unheard sessions, Snapweb for DLNA. What was still current or open on
2026-12-04 (the state, the open items, the decisions in force, the limitations, the
plan) moved to [memory.md](memory.md); where the two disagree, `memory.md` wins. The
history before: [memory-old-2026-11-22.md](memory-old-2026-11-22.md).

---

Last updated: 2026-12-03 (Snapweb for DLNA done, all of Plan step 2: Snapweb from the
daemon, rooms with names in groups of their own, a moved room followed; dms has no
GStreamer in it, the daemon's socket is the integration point. Next: the user runs host
tests 24 and 25 (`docs/testing-host.md`); then the gmrender relay, Plan step 3, only when
the user says so). Before: 2026-12-02 (the `pipewiresink` tags patch is merged upstream as
`bf6897fb7`, without the translation; snapcast-rs accepted 5 of the 14 fork commits;
the dms maintainer is interested; decision: Snapcast without configuration;
`gst-snapcast-session` replaces the `session-sender` example).

## Resume here (2026-11-28, end of day)

1. **The feasibility prototype is done: go** (user, 2026-11-22, agreeing to
   `docs/evaluation.md`). F1–F5 met; F1 and F2 with caveats (see Open items).
2. **Done on 2026-11-22, after P4** (details: `docs/shared-server.md`, the commits):
   - **L1** (fork `1b5b3b5`): `ServerCommand::AddAudioStream` for embedder-fed streams,
     `RemoveStream` stops the encoder; URI-based `Stream.AddStream` stays rejected. The
     engine adds further stream names to a running port; a released stream stays.
   - **Shared server daemon, all five design steps:** `gst-snapcast-daemon`, IPC protocol
     v2 (`gst_snapcast_engine::ipc`), `snapsink mode=auto|shared|embedded` (default
     `auto`) and read-only `active-mode`, autospawn, one daemon per user (lock file),
     5 s grace period, one reconnect after a crash, metadata and `Stream.Control`
     through it. `make test-aloop-shared`: all 10 aloop tests pass with the same numbers
     as embedded. Discussed and rejected (recorded in the design doc): GStreamer as the
     transport, timestamps in the daemon, `GstReferenceTimestampMeta` without embedded
     mode.
   - **Lean `snapsink`:** features `shared` (default) and `control` (off); `make
     install` builds it lean and installs the daemon into `~/.local/bin`.
   - **Fork `60cb098`:** JWT authentication of `snapcast-control` is the optional feature
     `auth`, **off by default (the user's wish)**, failing closed without it;
     `snapserver-rs` enables it. Effect: `snapsink` with `control` 4.9 MB / 174 crates
     (was 5.8 / 239), the daemon 5.0 MB (was 6.0), lean `snapsink` 3.1 MB / 127.
   - **`make dist`:** a tarball with plugins, daemon, `install.sh` (user, `--system`,
     `--uninstall`), `README.txt`, `BUILD-INFO`. README: a paths table, current status.
3. **Next session, candidates (the user picks):**
   - the user's host tests of the daemon: two streams in one server with Snapweb
     switching between them **passed (2026-11-24)**. The rest is the numbered "Host test
     plan" in `docs/testing-host.md` (1–10: crash recovery, grace exit, log, option
     mismatch, port conflict, second machine, mixed clients, Bluetooth, tarball,
     overnight); the user runs them over the next days and reports by number;
   - **DLNA/UPnP PoC: continue with DLNA tests 13 and 14 on the host** (step 5).
     **2026-11-28:**
     - Test 12 c/d passed on the host (40 min of an album).
     - The run's CSV showed dead streams piling up on the daemon. Fixed: stream
       linger, default 60 s, daemon `--stream-linger-secs`.
     - gmrender: Stop no longer extrapolates the session position.
     - Test 13 needs **two control points**: BubbleUPnP follows one renderer and
       stops the other. Next: BubbleUPnP for room 1, the user's "tutonaut" (a
       Python UPnP control point, outside git in `dlna/tutonaut-upnp-control`) for
       room 2, both from dms, the same item.
     - Open: tutonaut showed only one dms item; the cause is unknown.
     - Test 14 overnight again with the fix.
     - Seen, not changed: a session every room left plays on unheard to its end;
       gmrender re-sends its UPnP volume on every Play (solved 2026-11-29 for
       `pulsesink`: one volume per room, finding 12).
     - **Later on 2026-11-28, test 13 on the host** (BubbleUPnP on room 1,
       tutonaut on room 2, the same album queued in both): tracks 01–07 passed in
       sync. Stream linger verified (`dms_streams` follows the helpers, 0 at the end).
       - Track 08: room 2 fell out of the session (helper 5 s to be ready, gmrender
         gave up after 3 s). Fixed: gmrender waits 15 s (fork `85add42`).
       - From track 09: my container `make dlna-build` mid-test broke the host's
         `target/dlna` (absolute helper link). Fixed: relative link. **Never build
         into `target/dlna` while a host test runs.**
       - **Before the rerun:** `make dlna-build` on the host (gmrender's install
         has container paths now), restart dms and both gmrenders.
     - **Third test 13 run on the host (16:04–16:46): passed.** 10 tracks, one
       session each with both rooms, in sync, control from room 1 reached room 2,
       no fallback. Test 14 for those 45 min passed flat
       (`target/dlna-soak-20261128-1600.csv`); the night run is still to do.
       gmrender's RSS grows about 0.25 MB a track: to watch.
     - **Each room's own output (solved).** `--gstout-audiopipe 'pulsesink device=…'`
       reaches PipeWire (`target.object` set), but WirePlumber 0.5.19's saved
       routes (`node.stream.restore-target`, set by earlier pwvucontrol moves)
       win. pwvucontrol's "Default (…)" label is misleading; `pw-link -l` shows
       the real link (a probe to the loopback card was linked right). **Fixed:**
       `wpctl settings --save node.stream.restore-target false`, verified with
       `pactl` at a track change (each room on its `target.object`). Doc: test 13, per-room
       output, steps 3 and 4 (with a pactl/PipeWire tools table).
     - **Evening 2026-11-28:** test 13 with `pipewiresink` in both rooms passed
       (10 tracks; host test 11 passed too; the crackle at the start of a beep is
       the test tone). Open from it: the link to the output destroyed mid-track
       in both rooms at once (journal not looked at yet), and new `pipewiresink`
       streams starting at volume 0. README explains `restore-target`; a
       pwvucontrol bug report was sent by the user as
       https://github.com/saivert/pwvucontrol/issues/125 (`docs/dlna/dlna-tests.md`,
       test 13, step 5).
       The daemon's RSS jumped 7.4 → 13.5 MB once, during the output
       experiments, not in normal runs.
     - **`docs/session-sender.md`** (2026-11-28) is the main doc of dms's helper:
       `gst-snapcast-session` since 2026-12-02 (before, a cargo example of
       `gst-plugin-snapsink`); its interface with dms is arguments in, a versioned
       line protocol out, exit at the end or when stdin closes (control goes
       through Snapcast); its role in the protocol (one feeder, not part of it);
       why to replace it and how (a real tool first, then the daemon supervising
       helpers, or decoding in Rust with symphonia; GStreamer in the daemon
       rejected); Snapweb (two options in the helper, about an hour; making it
       good is more). Nothing of it decided.
     - Findings 1–10 with solutions: `docs/dlna/dlna-tests.md`, "Findings". The volume
       solution (finding 6) was built 2026-11-29, changed: one volume per room
       (finding 12).
     - **Following a room to the next track** (finding 8): designed in
       `docs/dlna.md`, not built. The user decides later whether and when; the
       current state is acceptable for now. Three ways are written up there:
       - the follow design (dms moves followers; gmrender stays and follows);
       - **the relay in gmrender** (the user's idea, liked as "in line with DLNA"):
         the leader forwards URIs, Play and Stop to other renderers. **Relaying
         is a flag only the master has** (user): `--relay` on one gmrender, which
         then relays to **all other renderers** by default (`--relay-except`,
         `--relay-to`). Followers are plain renderers, so no loops. Only idle
         rooms, or rooms still playing the master's last URI, are relayed to. It is
         separable from the Snapcast changes, useful for classic DLNA too, and
         the first upstream PR candidate;
       - Snapweb's groups as follow groups.
     - **Snapweb isn't served in the DLNA setup** (the helper asks for JSON-RPC
       only). Finding 11: snapsrc joins by setting its *group's* stream, so
       Snapweb-grouped rooms would drag each other. Decide before offering
       Snapweb.
     - **Upstream plan** (`docs/dlna.md`, "Offering the changes upstream"): an
       issue first, then small PRs, one idea each, off by default, Snapcast-free
       where possible. The relay goes first. The session-aware gmrender output
       stays in the fork. dms's negotiation and feeder are offered in a general
       form ("a configured type gets a URL from a configured command").

     State at the end of 2026-11-27 (details: `docs/dlna.md` status and PoC steps,
     `docs/dlna/dlna-tests.md` "Where we stand"):
     - **Steps 1–4 done, step 5 prepared.** The chain works on the host with
       BubbleUPnP (tests 10–12):
       1. BubbleUPnP sends the item's ordinary `/res` URL.
       2. gmrender (`--snapcast-sessions`) asks with HEAD/GET and
          `Accept: audio/x-snapcast-tcp`.
       3. dms (`-snapcastStream 'snapcast-tcp://{host}:1704/{stream}?control=1705'`,
          `-snapcastFeeder`, by default `gst-snapcast-session` on `PATH`) opens a
          session per item (`dms-<sha1 of path>`, one helper process each) and
          answers with the URI.
       4. `snapsrc` joins it.
       5. Pause, seek, volume (room's Snapcast volume) and the end of the track go
          through the session.

       Two renderers in one session passed in the devcontainer (SOAP).
     - **Where the code is:**
       - engine `client/session.rs`: join, properties in, `Stream.Control` /
         `Client.SetVolume` out;
       - snapsrc: URI handler `uri.rs`, message `snapcast-session`, signals
         `stream-control` / `set-server-volume`;
       - snapsink: position, duration, `stopped` at EOS, a bus warning when `auto`
         falls back to embedded;
       - `crates/gst-snapcast-session`: the helper (until 2026-12-02 the example
         `snapsink/examples/session-sender.rs`);
       - dms fork: `snapcast.go`, `snapcast_feeder.go`, `README-snapcast.md`;
       - gmrender fork: `snapcast_session.c` and the session branch in
         `output_gstreamer.c`.
     - **Docs:** `docs/dlna.md` (design and history), `docs/dlna/dlna-snapcast-protocol.md`
       (for implementers), `docs/dlna/dlna-tests.md` (tests 0–14), gotchas in
       `docs/testing-host.md`.
     - **Not pushed:** everything since 2026-11-25. Forks first (dms `852a2ed`,
       gmrender `455b52a`, both on `aanno/fixes`), then this repo.
   - the snapsrc wander experiment (Open items), measured as usual;
   - upstream PRs for the 14 fork commits (2026-12-02: 5 accepted upstream).
4. **Done on 2026-11-24:** `listen.sh` rejects a file path in `STREAM` (it's the
   name; the audio is `SRC=file:…`); README table of the listening-test variables; the
   numbered host test plan (`docs/testing-host.md`); DLNA design `docs/dlna.md` and
   tests `docs/dlna/dlna-tests.md`; forks `dlna/dms`, `dlna/gmrender-resurrect` added;
   `make dlna-build`. **Pushed** by the user up to `df00590` (this repo, including the
   devcontainer with Go and libupnp). **Not pushed yet:** this repo's session-end
   commit; check the forks `5e97329` (dms) and `f5997b3` (gmrender) are pushed too.
(State, Open items, Decisions in force and Known limitations moved to
[memory.md](memory.md) on 2026-12-04.)

## Plan

1. ~~**L1 in the fork**~~ done 2026-11-22 (see Resume here).
2. ~~**Design doc for the shared-server daemon**~~ agreed 2026-11-22 (`docs/shared-server.md`).
3. ~~**The daemon**~~ done 2026-11-22 (all five steps of the design doc). Left: the
   user's test on the host.
4. **Next candidates** (the user's choice): the wander experiment (Open items); upstream
   PRs for the fork commits (now 15, including runtime streams and the `auth` feature).

6. **PipeWire** (2026-11-28, `docs/pipewire.md`):
   - **What the desktop shows** (section 1, rewritten 2026-11-29): `snapsrc` sends
     title, artist and album as tags (one tag path). Host test 14 (2026-11-29):
     `pulsesink` shows the tags, `pipewiresink` ignores them (an upstream patch
     candidate); WirePlumber's key doesn't follow the title. Tags for sessions with way a (no tag
     without metadata): built 2026-11-29; host test 15 passed for the tags
     (pavucontrol shows title and artist), but found that **a room's stream volume
     went back to 100 % at every track** (gmrender set playbin's volume each
     track; `pulsesink` took it over). Fixed in gmrender `cf1962b` (set only on a
     change), re-check passed (test 15 step 5; `docs/dlna/dlna-tests.md` finding 12). The gmrender
     stopgap: built (below). Next: the `pipewiresink` patch, then decide on d (our
     metadata as a `custom-protocol` message on the audio connection, preferred) and
     c (a watch-only control connection, for C++ servers). The user leans towards
     building both. Also planned: gmrender defaults the sink's `client-name` to
     its `-f` name;
   - **`pulsesink` is recommended again** (user, 2026-11-29; `pipewiresink` was
     recommended 2026-11-28 to 2026-11-29, after DLNA test 13 passed with it).
     Why (`docs/pipewire.md` section 2): `pipewiresink` ignores tags, loses its
     link on a refused format renegotiation (pipewire-pulse absorbs it), and
     stays at `slave-method=none`. `make listen-recv` defaults to `pulsesink`
     when a PulseAudio server answers (not in a container). `pipewiresink`
     stays an option;
   - **planned for `pipewiresink`** (user, 2026-11-29): an upstream patch (tags →
     `media.title`/`media.artist`, never `media.name`): **written 2026-11-29** in
     the temporary checkout `pipewire/` (branches `pipewiresink-tags-1.6.12` for
     the host test 17, `pipewiresink-tags` from master for the MR). Host test 17
     steps 1–2 passed (2026-11-29), but pavucontrol shows only
     "`application.name`: `media.name`" (test 16), so **revised the same day**
     (user): `media.name` from the tags too, but only if the stream has an
     `application.name` (WirePlumber's key is then `application.name:<room>`):
     `0182d8865` (1.6.12) and `33e43a6f0` (master), host test 17 step 4 passed
     (2026-11-29); open: mid-stream title change (step 3). **MR opened by the
     user 2026-11-30:**
     https://gitlab.freedesktop.org/pipewire/pipewire/-/merge_requests/3210
     (`33e43a6f0`; asks whether a 1.6 MR is wanted). Test 16 step
     4 passed too (the bold name in pavucontrol stays "gmediarender": the
     PipeWire client is per process). Also a
     gmrender stopgap behind a switch, off by default (DIDL title into
     `stream-properties`, NULL instead of READY per track; marked as a hack in
     code and docs): **built 2026-11-29** (`--gstout-pipewire-titles`, gmrender
     `7792b89`); host test 16: works, but invisible in pavucontrol; since
     `75b9242` it also sets `media.name` and `application.name` (= `client-name`),
     host re-run passed (test 16 step 4). **One volume per room** (user,
     2026-11-29): **built** (`snapsrc` `apply-volume`, gmrender `36d1000`):
     BubbleUPnP, Snapweb and pavucontrol show and set the same volume (cubic
     percent); the stream's volume wins at a session start; `pulsesink` only
     (`pipewiresink` has no volume); replaces finding 6's solution there.
     Checked in the devcontainer; host test 18 passed for BubbleUPnP and
     pavucontrol (2026-11-29). Fixed from it: a bounce after quick steps
     (gmrender `455b52a`, a 0.5 s quiet window), and a resume after a long
     pause (`session-sender --pause-exit`, default 30 min, the user). Open:
     Snapweb in the DLNA setup (`docs/dlna.md`). **Next** (the user, 2026-11-30; fork access
     came with MR 3210): a second `pipewiresink` patch, `volume`/`mute`
     properties (`docs/pipewire.md` section 2, "A patch for `pipewiresink`:
     volume"), so that rooms on `pipewiresink` get one volume too. MPRIS for gmrender: an idea, not planned;
**Next session** (the user, 2026-11-29; to be carved out then):
1. **`session-sender`:** `docs/session-sender.md`, "Ways forward", point 1 **done
   2026-12-02**: `gst-snapcast-session` (`crates/gst-snapcast-session`; the user
   chose a crate of its own, the shared server only with dms's values as defaults,
   stdout for a versioned line protocol and stderr for the log, and dms following:
   dms `d408e6c`, the default feeder when on `PATH`). Checked in the devcontainer
   (its test against an in-process daemon, dms's tests). **Host run 2026-12-02**
   (the standard test-term scripts, BubbleUPnP on both rooms, three tracks):
   sessions opened (`ready` within the second), the second room joined, play,
   pause, seeks and `ended` worked; **found:** the helpers outlived dms (a panic on
   the closed stderr hung them), fixed the same day; the second run, without
   `-snapcastFeeder` (the helper from `PATH`), **passed**, the exit with dms
   included (host test 20 in `docs/testing-host.md`). Point 3, way a, **done
   2026-12-02**: the daemon supervises the helpers (`OpenSession` in the IPC
   protocol, the daemon's `sessions` module; dms `9e5153a`, `DaemonFeeder`, the
   default; `-snapcastFeeder` keeps dms running a helper itself). The user's
   choices: sessions outlive dms (a restarted dms gets them back, `reused`), dms
   starts the daemon if none runs, unheard sessions later as a step of their own.
   Checked in the devcontainer (tests; dms, daemon and helper end to end, a dms
   restart reusing the session). Host test 21 (2026-12-02) passed (step 5 on the host:
   the rooms play on after a Ctrl-C for dms; the re-attach seen in the devcontainer).
   **Unheard sessions done 2026-12-02** (`docs/session-sender.md`, way forward 4; the
   user's choices: pause in place, then idle 120 s; after 5 s without listeners; the
   count in `snapsink` for every application): the engine counts a stream's listeners
   (`StreamHandle::on_listeners`), the daemon sends them on request (IPC frame
   `Listeners`, opt-in by `Acquire.listeners`, version stays 2), `snapsink` posts
   `snapcast-stream-listeners`, and the helper pauses (`--unheard-pause`, line
   `unheard`). Finding 5 solved. **Host test 22 passed** (2026-12-03, all seven
   steps, `docs/testing-host.md`): a paused room stays connected, so a pause doesn't
   count as unheard; an unheard session resumes where it paused.
2. **Next after host test 22: Snapweb for DLNA** (the user, 2026-12-02). The design
   allows it now: Snapweb would show the `dms-…` streams (title, position) and the
   rooms with their volumes; play and pause from Snapweb work already; a room moved
   to another stream in Snapweb lets the old session pause after 5 s (listener
   count). To do:
   1. **Serve it from the daemon: done 2026-12-03, host test 23 passed.** The daemon
      serves Snapweb on 1780 for servers whose first sender asks for no HTTP port,
      if `snapweb/index.html` is in `$XDG_DATA_HOME` (`~/.local/share`) or
      `$XDG_DATA_DIRS`; `--http-port`/`--snapweb-dir` (`none`) and env vars
      override; a taken port leaves the server without HTTP (warning). `snapsink`
      no longer warns about control settings it left open. dms and the helper
      unchanged. `docs/shared-server.md`. Test findings: a room moved in Snapweb
      onto a paused (unheard) stream needs Play in Snapweb; gmrender shows the old
      session's state (step 4); Snapweb is there only while a session is open (the
      daemon runs a server only then; keep one up without senders? the user's
      call: the user, 2026-12-03: **Snapweb may go away when nothing plays**);
      `Client.OnVolumeChanged` reaches a WebSocket controller twice.
   2. **Snapweb groups: done 2026-12-03** (the user's choice: `snapsrc` takes a group
      of its own on purpose). A session's client leaves a shared group first
      (`Group.SetClients` with the others), so it moves alone; no follow groups.
   3. **Room names: done 2026-12-03.** `client-name` is the client *software* name,
      so instead: `snapsrc` `display-name` (`Client.SetName` when joining, if the
      client has no name yet, so a rename in Snapweb stays), and gmrender gives it
      the room's UUID as `host-id` and its friendly name. Instance locks now count
      per host id, so each room is instance 1 with a stable id (it was `<MAC>` and
      `<MAC>#2` in connect order, and swapped). Host test 24 open.
   4. **A room moved in Snapweb: done 2026-12-03.** The engine follows its group
      to the other stream (`Group.OnStreamChanged`, or `Server.OnUpdate`). Commands
      go there, and a reconnect rejoins it. The item's URL travels dms →
      `OpenSession.url` → the helper's `--item-url` → a `location` tag → `snapsink`'s
      metadata `url` → `Properties.url` → `snapsrc`'s message (`stream`, `url`).
      gmrender (`9cff87b`) shows it as its transport URI through a new output hook
      (`set_uri_callback`) and rewrites its session URI, so a Stop and Play rejoins
      the new stream. Host tests 24 and 25 open. **All of step 2 is done; stop
      before the relay** (the user, 2026-12-03).
      Observation (the user, 2026-12-03): dms uses all this **without GStreamer in
      it** (two frames on the daemon's socket). The daemon is the integration point
      for media servers. Documented in `dlna/dms/README-snapcast.md` ("How dms plugs
      into gstreamer-snapcast-rs"), `docs/dlna.md` ("How dms plugs in"), and
      `docs/dlna/dlna-snapcast-protocol.md` section 5.
   5. Done or not possible: volume across tracks (rooms on `pulsesink`;
      `pipewiresink` waits for its volume patch); Snapweb's browser player needs
      WebSocket audio (L11), which snapcast-rs lacks.
