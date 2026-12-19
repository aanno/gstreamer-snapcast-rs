# PipeWire: what the desktop shows, `pulsesink` or `pipewiresink`, capturing desktop audio, several rooms

Status: **ideas and tests** (2026-11-28); section 1 has decisions (2026-11-29),
section 2 a recommendation (`pulsesink`, 2026-11-29) and the `pipewiresink`
patches (tags: MR 3210, merged 2026-12-02; volume: MR 3224, opened 2026-12-05;
state: `docs/upstream-prs.md`), section 3 options for
capturing desktop audio (rewritten 2026-11-29, not urgent), section 4 how to run
several rooms on one machine (for users). Three topics the user
raised during the DLNA tests. On the user's Fedora host, PipeWire is the sound
server; PulseAudio clients (`pulsesink`, `pactl`) reach it through pipewire-pulse.

## 1. What PipeWire shows of `snapsrc`'s playback

Status (2026-11-29): rewritten after DLNA test 13. **Decided:** tags from `snapsrc`
for sessions first, and no tag without metadata (way a below). **Built**
(2026-11-29): the session tags with way a; passed on the host (host test 15). Ways d and c come
later; the user leans towards building both, to be decided after a.

### Who makes the playback item

pavucontrol (or pwvucontrol) lists a playback item for every pipeline that plays a
`snapsrc` stream. That item isn't `snapsrc`'s: the **audio sink** downstream creates
it (`pulsesink`, `pipewiresink`, `autoaudiosink`), and the sink names it. Without
settings, the application is the process (`gmediarender`, `gst-launch-1.0`), and
the stream has a generic name. So two rooms in one gmrender each, or two listening
tests, look the same.

### What the two sinks show, and how to set it

On a PipeWire desktop, `pulsesink` is the recommended sink (section 2); it reaches
PipeWire through pipewire-pulse. `pipewiresink` works too. Seen on the host with PipeWire 1.6.12 and
WirePlumber 0.5.19 (DLNA test 13, host test 14), unless marked "to confirm":

| What | `pulsesink` | `pipewiresink` |
|---|---|---|
| A name per room | `client-name="room 1"`: the application's name (`application.name`) | `client-name="room 1"`: the stream's name (`media.name`); the stream has no `application.name`. pavucontrol shows "gmediarender: room 1" |
| The output | `device=<sink name>` | `target-object=<sink name>` |
| The role (`media.role=Music`), for the session manager's role rules | `stream-properties="props,media.role=Music"` | the same |
| WirePlumber saves volume (and output) under | `application.name:room 1` | `media.name:room 1` |
| The title and artist from tag events | used: `media.title`, `media.artist`, and `media.name` becomes "»title« by »artist«" (localized) | **ignored** (host test 14). With our patch (section 2): `media.title`, `media.artist`, and `media.name` only if `stream-properties` give an `application.name` (then WirePlumber's key is `application.name:room 1`) |
| The volume of a stream whose name WirePlumber hasn't seen | the usual default | seen at 0 (host test 11; to confirm) |

The sink names are the same in `pactl`, `wpctl status -n` and the sinks'
properties. In gmrender, the sink and its properties go into `--gstout-audiopipe`
(DLNA test 13).

### Reading what really happens

- **Saved outputs win over the requested one.** With WirePlumber's default
  `node.stream.restore-target true`, an output once picked by hand is saved per
  stream name, and from then on it beats the sink's `device`/`target-object`
  (in gmrender: on every track). `wpctl settings --save node.stream.restore-target
  false` turns this off; volumes are still restored. Explained in section 4.
- **A volume the application sets beats the saved one.** If anything sets the
  sink's `volume` (playbin's `volume` reaches `pulsesink`/`pipewiresink`), the sink
  sets the stream to it and opens later streams with it. gmrender did so at every
  session track, so a room went back to 100 % (host test 15; fixed in gmrender
  `cf1962b`, `docs/dlna/dlna-tests.md` finding 12). Don't set a sink's volume unless
  the user asked for that volume.
- **One volume per room in a session, with `pulsesink`** (gmrender `36d1000`,
  2026-11-29): BubbleUPnP, Snapweb and pavucontrol show and set the same volume
  (finding 12; the percent is pavucontrol's). With `pipewiresink`, which has no
  volume property, the two volumes stay: the Snapcast volume in `snapsrc`, the
  stream's in PipeWire. One more reason for `pulsesink`. (Host test 18: room 2
  on `pipewiresink` got quieter by ear, pavucontrol didn't follow.) **A second
  upstream patch, next** (planned by the user 2026-11-29 for after fork access,
  which came with MR 3210 on 2026-11-30): `volume` and `mute` properties for
  `pipewiresink`, like `pulsesink`'s (`GstStreamVolume`). gmrender would then
  find the `volume` property and sync room 2 too, with no change on our side.
  Its own merge request, separate from the tags patch; section 2, "A patch for
  `pipewiresink`: volume".
- **pwvucontrol shows the wrong output:** "Default (…)" for a stream that asked
  for another sink and plays there. pavucontrol, `pactl list short sink-inputs`
  (second column) and `pw-link -l` show the truth. Reported by the user as
  https://github.com/saivert/pwvucontrol/issues/125 (`docs/dlna/dlna-tests.md`,
  test 13).
- **All properties of a stream** (`application.name`, `media.name`,
  `media.title`, `target.object`, …): `wpctl inspect <id>`, `pw-cli info <id>` or
  `pw-dump`, with the id from `wpctl status`. The ids change with every new
  stream (every track in gmrender).

### What can be better, and where

| What | Who | How |
|---|---|---|
| A name, the output and the role per room | the application, **today** | The sink's properties above. No code |
| The room's name without extra settings | **gmrender** (fork, small) | If the sink has a `client-name` property and the pipeline doesn't set it, gmrender sets it to its friendly name (`-f`). Planned |
| A title, set by the application | the application, **today** | `taginject tags="title=…"` before the sink. No code |
| **The title and artist of what plays** | **`snapsrc`** | Tags, next part. Built for sessions (way a), 2026-11-29 |
| The title with `pipewiresink`, which ignores tags | **gmrender** (stopgap), **PipeWire** (patch) | Below, and section 2. Stopgap built (2026-11-29), patch in MR 3210 (2026-11-30) |

`snapsrc` can't set the sink's properties, and shouldn't: the sink belongs to the
application. Tags are the GStreamer way for a source to describe its content.
(`adjust-sink` does change the sink, but only for timing: without it, the sink
drifts. A name isn't worth that intrusion.)

### Tags from `snapsrc`

**What:** `snapsrc` sends a tag event (title, artist, album) when the metadata
changes. `create()` pushes it before the next buffer, on the streaming thread. It
doesn't touch the timing. One tag path, fed by whichever source of metadata there
is (below), so nothing is built twice.

**Checked (host test 14, 2026-11-29):** WirePlumber's key doesn't follow the
title. With `pulsesink` it stays `application.name:room 1`, with `pipewiresink`
`media.name:room 1` (it ignores the tags). So saved volumes and outputs stay found.

**`pipewiresink` ignores tags** (PipeWire 1.6.12, and master: its event handler
only handles flushes). With it, tags from `snapsrc` show nothing in pavucontrol.
This is one of the reasons `pulsesink` is recommended again (section 2). The
tags are worth it anyway:
- `pulsesink` shows them (the title becomes the stream's name);
- they reach the application as tag messages on the bus, like any player's
  tags. gmrender already turns those into UPnP metadata (title, artist, album),
  so a control point shows artist and album, whatever the sink;
- for `pipewiresink`: a patch upstream (MR 3210, section 2), and until then a
  stopgap in gmrender (below).

Not checked either: tags that arrive mid-stream (`snapsrc` sends them on each
change). To check with `snapsrc` itself, once it sends them.

**Where the metadata comes from:**

- **In a session** (a stream in `snapsrc`'s URI, e.g. DLNA): the control connection already
  follows the stream's properties. The engine (`client::session`,
  `SessionProperties`) reads `title`, `artist`, `album` and `duration`; the
  `snapcast-session` message has them too (`artist` and `album` since
  2026-11-29). The sender has them: `snapsink`
  turns its tags into the stream's metadata.
- **Without a session**, `snapsrc` doesn't know which stream it plays. The
  Snapcast audio protocol tells the client only buffer, latency, volume and codec,
  no stream name. The ways:

| Way | What | Covers | Work | Catch |
|---|---|---|---|---|
| **a. No tag** (decided, first) | Without metadata, `snapsrc` sends no tag. The application can set one (`taginject`) | — | none | The item shows only what the application names |
| b. A fixed title | E.g. "Snapcast (host)" at start | — | small | Says no more than `client-name`. **Rejected** |
| **c. A watch-only control connection** | Without `stream`, `snapsrc` still connects to the control port, finds its own client in `Server.GetStatus` (by host id, as a session does), and follows its group's stream: metadata, and moves made by a controller | Any server with JSON-RPC, **including the C++ snapserver** (its librespot, MPD and AirPlay sources carry metadata) | medium: the session code already connects, finds the client and follows notifications. New: follow instead of join (no `Group.SetStream`), and group/stream change notifications | Needs the control port: none on our lean daemon build, none through a firewall that only opens the audio port. Must fail quietly and fall back to a. Perhaps a property to turn it off |
| **d. A custom message on the audio connection** (preferred next) | Our server sends each client its stream's metadata on the audio connection: when it connects, when its group changes stream, when the metadata changes. snapcast-rs has the mechanism (`custom-protocol` feature: `ServerCommand::SendToClient`, `ClientEvent::CustomMessage`; the server's events `ClientConnected`, `GroupStreamChanged`, `StreamMetaChanged`). The payload: the same JSON as `properties` in JSON-RPC, plus the stream's name | **Our servers**: embedded `snapsink`, the daemon, session-sender (all DLNA and listening cases) | small to medium, in `gst-snapcast-engine` (server and client side) and `snapsrc`; probably no snapcast-rs change | Only snapcast-rs servers send it. See the rules below |

**Why d is preferred:**
- It needs no control port, so it also works with the lean daemon.
- It comes on the connection that carries the audio, so it's always about the
  stream the client actually plays, wherever a controller moved it. With the
  stream's name in it, the client also knows which stream that is. The design for
  following a room (`docs/dlna/dlna-design.md`) needs exactly that.
- It can carry the server time from which it applies. `snapsrc` then sends the tag
  with the first buffer of the new track, not about a buffer early as with
  JSON-RPC.

**Rules for d** (to go into `docs/architecture.md` once it's built; like `f32lz4`,
it's an extension only snapcast-rs speaks):
- It's optional; nothing may depend on it. Sessions keep JSON-RPC for joining and
  commands.
- C++ clients keep working. They ignore unknown message types, but log `WARNING …
  Failed to deserialize message of type: N` for each one
  (`reference/snapcast/client/client_connection.cpp`). So it's sent only on
  change.
- snapcast-rs has no registry for the type ids (9 and up; SnapDog uses 9 for an
  EQ). We pick one, document it, and put a format version in the payload.
- The `custom-protocol` feature must be on in the workspace's snapcast-rs deps
  (server and client). It's plain Rust, so the Android sender isn't affected.
- The format is ours, so it lives in `gst-snapcast-engine`, not in snapcast-rs. A
  standard "stream metadata to clients" in snapcast-rs could be an upstream
  candidate later.
- It is server to player, the direction the binary protocol is meant for. The
  daemon's IPC rejected `custom-protocol` for the other direction, sender to
  server (`docs/shared-server.md`); that still holds.

**Order:** host test 14 (done, 2026-11-29). Then the session tags with way a (built,
2026-11-29: `snapsrc` module docs, "Sessions"; tests in `tests/control.rs` and
`tests/loopback.rs`). Then
the gmrender stopgap and the `pipewiresink` patch. Then decide on d and c. The
gmrender `client-name` default is independent.

### A stopgap for `pipewiresink` in gmrender (built, 2026-11-29)

Until `pipewiresink` uses tags, gmrender can put the track's title and artist
into the sink's `stream-properties` before each track: `media.title`,
`media.artist`, and `media.name` with an `application.name` (below). This is a hack, documented as one, in gmrender's code too, because:
- **It works around a missing feature** of another project's element; the right
  fix is the patch in section 2. Remove it when that patch has landed.
- **It needs NULL instead of READY.** `pipewiresink` reads `stream-properties`
  only when it creates its PipeWire stream, on NULL to READY. gmrender goes only
  to READY between tracks, so for each new track it has to go down to NULL: a
  new connection to PipeWire per track, and a slightly slower start.
- **The title comes from UPnP, not from `snapsrc`.** When the sink's stream is
  created, `snapsrc` hasn't reported anything yet. The control point's DIDL
  (`SetAVTransportURI`'s metadata) has the title before the track starts. The
  UPnP transport passes it to the output, through new optional hooks of the
  output API (`set_uri_meta`, `set_next_uri_meta`).

**How** (gmrender fork, `src/output_gstreamer.c`, the block comment at
`reset_for_new_track()`):
- **Off by default**, with the switch `--gstout-pipewire-titles`. It's only
  needed for `pipewiresink`: `pulsesink` takes the tags itself, and other sinks
  don't show titles.
- Only if the sink in the pipeline is a `pipewiresink` (found by factory name in
  `--gstout-audiosink` or `--gstout-audiopipe`); otherwise the switch does nothing,
  with an error line at startup ("has no effect"). When it's on, the log says
  `pipewiresink titles stopgap on`, and at each track `pipewiresink titles:
  title '…', artist '…'`.
- It merges `media.title` and `media.artist` into the `stream-properties` the user
  gave (e.g. `media.role`).
- **Since gmrender `75b9242`, also `media.name` and `application.name`.**
  pavucontrol shows "`application.name`: `media.name`", never `media.title` or
  `media.artist` (host test 16: only "gmediarender: room 2"). Not a pavucontrol
  bug: it is a PulseAudio client, and in PulseAudio `media.name` is the name to
  show, `media.title` an optional extra. So `media.name` becomes "Title –
  Artist" (the title alone without an artist, the `client-name` without a
  title). That is safe only with an `application.name`: WirePlumber saves a
  stream under the first of `media.role`, `application.id`, `application.name`,
  `media.name`, `node.name` it has (`state-stream.lua`, `formKey`), and a
  `pipewiresink` stream has no `application.name`. So the stopgap adds
  `application.name` = the sink's `client-name`, unless the user gave one in
  `stream-properties`. This is what `pulsesink` does by itself. Turning the
  switch on moves a room's saved volume and output once, from
  `media.name:<room>` to `application.name:<room>`.
- Going through NULL is also what "restart the pipeline after a sink error
  during a session" needs (planned, `docs/dlna/dlna-tests.md`, test 13). The two can
  share that code.
- Not on the gapless path (`about-to-finish` switches the URI without a state
  change): there the old title stays until the next track change. Sessions from
  BubbleUPnP don't take it (a `SetAVTransportURI` per track).

**On the host:** host test 16. First run (gmrender `7792b89`, 2026-11-29): the
titles reached `media.title`/`media.artist`, but pavucontrol didn't show them.
Second run (`75b9242`): pavucontrol shows "gmediarender: Title – Artist", and
WirePlumber saves the room under `application.name:room\s2`, with no key per
title. **The bold name stays "gmediarender":** pavucontrol shows the PulseAudio
*client's* name there, and pipewire-pulse takes it from the PipeWire client.
`pipewiresink` shares one client per process (`GstPipeWireCore`, a
`pw_context_new` without properties), named after the binary
(`/proc/self/exe`). The stream's `application.name` doesn't reach it. `pulsesink`
opens a PulseAudio context per element, named by `client-name`. Ways to get
"room 2" there, none built:
- a per-process client config: `context.properties = { application.name = "room 2" }`
  is applied after PipeWire's default (`pw_context_conf_update_props`), but only
  from a client config file for that process (e.g. `PIPEWIRE_CONFIG_NAME`
  pointing to a full copy of `client.conf`): clumsy, untested;
- a `pipewiresink` property for the client's properties (another upstream
  change, and the core is shared by all PipeWire elements of a process);
- `pulsesink`, which does this already (recommended anyway).

### Room 2 missing in pavucontrol (host test 31 step 11, 2026-12-13)

**Seen:** with `pipewiresink` and the stopgap, pavucontrol often didn't show room 2
at all (the user). The logs show the stopgap working (`pipewiresink titles:` at each
track); they can't show what pavucontrol listed. What `pipewiresink` does (read in
`src/gst/gstpipewiresink.c`, PipeWire master, 2026-12-13):
- **The node exists only while the stream is connected:** `pw_stream_new` at NULL
  to READY, but `pw_stream_connect` only in `set_caps`, when the first data arrives
  (with `snapsrc` inside playbin: about 300 ms after Play). `pw_stream_destroy` at
  READY to NULL.
- **The stopgap goes to NULL at every track** (`reset_for_new_track()`), so room 2's
  node is destroyed at every track change and comes back with the next data, under
  a new name (the title, `media.name`) and a new id. Stop alone (READY) keeps it.
- **Pause:** PLAYING to PAUSED calls `pw_stream_set_active(false)` ("stop play ASAP by
  corking"); the node stays. Whether pavucontrol shows an inactive stream differently
  is not checked.

So the entry comes and goes with each track and changes its name; a missing entry
for longer than a track change is not explained yet. **For the rerun:** when room 2
is missing in pavucontrol, `pactl list short sink-inputs` and `pw-cli ls Node | grep
-B2 -A8 'room 2\|gmediarender'`, with the time.

**A fix in PipeWire: already merged.** The stopgap exists only because
`pipewiresink` ignored tags. MR 3210 (tags into `media.title`, `media.artist` and
`media.name`; `docs/upstream-prs.md`) is in master, not yet in a release. With a
release that has it, gmrender runs without `--gstout-pipewire-titles`, stays at READY
between tracks, and room 2 keeps one node with one name; the titles change in place
(`pw_stream_update_properties`). Nothing else to change in PipeWire for this; a new
issue would first need the evidence above.

**Not PipeWire's: rate matching.** `pipewiresink` has had `slave-method`
(`none`/`resample`, default `none`) since PipeWire 1.3.81 (`0658ff93d`, 2024-12-03),
but it isn't a `GstAudioBaseSink`, so `snapsrc`'s `adjust-sink` doesn't find it
(`No audio sink downstream: adjust-sink has nothing to do` in room 2's log). Its
`resample` steers the stream's rate by the queue's fill, not like the base class's
`resample`. Teaching `adjust-sink` about it would be a change in `snapsrc`, after
measuring (section 2, test 3).

### Desktop media controls: MPRIS (an idea, not planned)

What desktops show as "what plays" (GNOME's and KDE's media controls, the lock
screen) isn't the stream's properties, but MPRIS: a player's D-Bus interface.
gmrender has none. With MPRIS, a room would show title and artist there, with
play and pause, whatever the sink. That's gmrender's job, not `snapsrc`'s.

## 2. `pulsesink` or `pipewiresink`

**Recommended: `pulsesink`** (through pipewire-pulse), on PipeWire desktops too
(user, 2026-11-29). From 2026-11-28 to 2026-11-29 `pipewiresink` was recommended,
after it passed DLNA test 13. What changed the advice:

| | `pulsesink` | `pipewiresink` |
|---|---|---|
| **Track titles** (tags from the source) | shown: `media.title`, `media.artist`, and the stream's name becomes "»title« by »artist«" | **ignored** (host test 14; its event handler only handles flushes, PipeWire master too) |
| **A format renegotiation that PipeWire refuses** (`port_set_param(Format) failed`, seen in the journal) | absorbed by pipewire-pulse; the stream plays on | the link is gone (`all buffers have been removed`), the sink posts an error, and the application must restart the pipeline. gmrender doesn't, so the room goes silent (twice in DLNA test 13) |
| **Rate matching** with `snapsrc`'s `adjust-sink` | `slave-method=resample`, from the base class it shares with `alsasink`; measured with `alsasink` on the aloop card (+4 ppm against +300 ppm with `skew`) | stays at `slave-method=none` (`adjust-sink` only changes `skew`); never measured |
| **The volume of a new stream name** | the usual default | seen at 0 (host test 11; to confirm) |
| **Stops cleanly** | yes | yes on the host (host test 11, DLNA test 13). The hang was only in the devcontainer (PipeWire 1.4.2, started by hand there) |
| **Own output per room** | `device=<sink name>` | `target-object=<sink name>` |
| **Sync between rooms** | by ear, like `pipewiresink`. The aloop measurements go through `alsasink`, not through PipeWire (test 3 below) | by ear: two rooms on USB and HDMI stayed in sync over 10 tracks (2026-11-28) |

So `pipewiresink` works, and it's the native way. It stays documented as an
option, with these caveats. Names: with `client-name="room 1"`, pavucontrol shows
"gmediarender: room 1" (the room is the stream's name), and WirePlumber saves it
under `media.name:room 1`.

**What would change the advice back:**
- `pipewiresink` uses tags: the patch below (MR 3210) is merged and released;
- `pipewiresink` has a volume: the second patch below;
- the application restarts after a lost link (gmrender: planned, "restart the
  pipeline after a sink error during a session", `docs/dlna/dlna-tests.md`, test 13);
- measured timing (test 3 below), with `slave-method=none` or `resample`.

### A patch for `pipewiresink`: tags (upstream, MR 3210 since 2026-11-30)

`pipewiresink` belongs to PipeWire, not to GStreamer: `src/gst/gstpipewiresink.c`
in https://gitlab.freedesktop.org/pipewire/pipewire (merge requests there; a
read-only mirror is https://github.com/PipeWire/pipewire). No issue found for it
(a quick search; PipeWire's GitLab blocks automated reading). Another player
did the same for its PipeWire output: MPD's `SendTag` sets the title with
`pw_stream_update_properties`.

**What the patch does:** `gst_pipewire_sink_event` handles `GST_EVENT_TAG`. From
the tag list it takes title and artist, and updates the stream's `media.title`
and `media.artist` with `pw_stream_update_properties` (PipeWire has no key for
the album, nor has PulseAudio)
(under the thread loop's lock). Tags may come before the stream exists (the first
tags arrive before the caps): then keep them and set them when the stream is
created or connected.

**`media.name` only with an `application.name`.** pavucontrol (and other
mixers) show "`application.name`: `media.name`", never `media.title` (host test
16), so without `media.name` the titles stay invisible. But WirePlumber saves a
stream under the first of `media.role`, `application.id`, `application.name`,
`media.name` it has, and a `pipewiresink` stream has no `application.name`: there
`media.name` (from `client-name`) is the key (`media.name:room 1`, host test 14).
Changing it per track would lose the saved volume and output at every track. So
the patch sets `media.name` ("title – artist", or the title alone) only if the
stream has an `application.name`, e.g. from `stream-properties`:
`pipewiresink client-name="room 1"
stream-properties="props,application.name=(string)\"room 1\""`. Then the key is
`application.name:room 1`, as with `pulsesink`. Nothing changes for existing
users, and no new property is needed.

**Written (2026-11-29), revised the same day** (`media.name` with an
`application.name`: `0182d8865` on the 1.6.12 branch, `33e43a6f0` on the master
branch, both compile-checked). The first version (only `media.title`/`media.artist`)
was built on the host and passed host test 17 steps 1–2, but those were checked
with `probe`, and pavucontrol wouldn't have shown the title. Host test 17 step 4
passed with the revised patch (2026-11-29): without `application.name` only
`media.title`/`media.artist` change; with it, `media.name` becomes "Foo – Bar",
and WirePlumber keeps `application.name:room 1`. Open: a title change
mid-stream (step 3). The merge request is open (below). The checkout is temporary at
`pipewire/` in the repo root (not a submodule; excluded in `.git/info/exclude`),
with two branches holding the same commit:
- `pipewiresink-tags-1.6.12` (from tag `1.6.12`, the host's version): for the
  host test. A different version would have to talk to the host's daemon;
- `pipewiresink-tags` (from `master`): the merge request's branch.

Both pass a compile check in the devcontainer (`-Wall -Wextra`, with stub
`config.h`/`version.h`); a real build needs meson, on the host.

**How to build and test it (host test 17):**

```sh
sudo dnf builddep pipewire                  # PipeWire's build dependencies
cd pipewire && git checkout pipewiresink-tags-1.6.12
meson setup builddir && meson compile -C builddir
./pw-uninstalled.sh -b builddir             # a shell with everything from builddir
gst-inspect-1.0 pipewiresink | grep Filename
```

The last line must show `builddir`, not the system's plugin. A full build, so the
plugin and its libpipewire match the host's daemon. A plain `GST_PLUGIN_PATH` is
not enough: the build's libpipewire then finds no SPA plugins (`can't make
support.system handle`, `docs/testing-host.md`, gotchas).

**The merge request: opened by the user on 2026-11-30**, after freedesktop
granted fork access:
<https://gitlab.freedesktop.org/pipewire/pipewire/-/merge_requests/3210>,
"gst: pipewiresink: show the title from tags", branch `pipewiresink-tags`
(`33e43a6f0`) into `master`. The description explains `media.name` only with an
`application.name` (WirePlumber's key), gives the `stream-properties` example,
and asks whether a second MR for the 1.6 branch is wanted (`0182d8865` is ready
on `pipewiresink-tags-1.6.12`). Open on 2026-11-30, one comment (not read here:
GitLab's API wants a login for comments). Follow-ups go into the same branch;
PipeWire has no property key for the album, nor has PulseAudio.

**Review comment (2026-11-30): why the en dash?** It was the agent's choice, not
pulsesink's. pulsesink names the stream `'%s' by '%s'` (translated; German
`»%s« durch »%s«`, host test 15) with `pa_stream_set_name()`, which is
`media.name` in PulseAudio; `keys.h` gives "Pink Floyd: Time" as an example.
No rule across projects, but matching pulsesink weighs most (the user). Every
PipeWire stream has a `media.name` (`pw_stream_new()`), and pipewire-pulse gives
it to pavucontrol as the stream's name, so dropping it would hide the titles.
**Branch `pipewiresink-tags-v2`** on top of `pipewiresink-tags`, for the user's
review: `'%s' by '%s'` (untranslated: the plugin has no gettext), no
`props &&` check (`pw_stream_get_properties()` never returns NULL), a shorter
comment. **A second commit translates it** (the user, 2026-11-30), so it can be
offered as optional and dropped on its own: `_("'%s' by '%s'")` from
`<pipewire/i18n.h>` (`pw_gettext()`, exported by libpipewire; the plugin's
`pw_init()` binds the text domain), a `TRANSLATORS:` comment as pulsesink's, and
`src/gst/gstpipewiresink.c` in `po/POTFILES.in`. xgettext extracts it as
`c-format` with the comment. English until PipeWire's translators add it.

### PipeWire's rules for AI agents (read 2026-11-30)

PipeWire's tree has an `AGENTS.md`/`CLAUDE.md` (in `pipewire/`). In short:
- agents never write to GitLab (no MRs, issues or comments, not even by API);
- **commit messages, MR descriptions and replies to reviewers must not be written
  by AI**, and commits carry no "Co-authored-by" trailer: the human is
  responsible for all of it;
- the agent gives guidance (where the code is, what to read, what to decide)
  rather than a finished solution, and goes on only once the human can explain
  the change to reviewers on their own.

The maintainers may ban people who break these rules. **MR 3210 breaks two of
them:** commit `33e43a6f0` (and `0182d8865` on the 1.6.12 branch) has the
agent's commit message and a `Co-Authored-By: Claude` trailer, and its
description started from the agent's draft. The user leaves MR 3210 as it is (2026-11-30: a first MR, the reaction will
show). **For the volume MR** (the user): the agent writes code once the user has
answered the design questions and asks about the alternatives; the user reviews
and tests it here, and writes the commit message and the MR text; no trailer.

### A patch for `pipewiresink`: volume (written 2026-11-30, host test 19 open)

**Written** by the agent at the user's request (2026-11-30), after the user
answered the six questions below; the user reviews it, writes the commit message
and opens the MR. Branches in `pipewire/`: `pipewiresink-volume` (from master,
for the MR) and `pipewiresink-volume-1.6.12` (on the tags branch, for host test
19); both carry a placeholder commit subject, without a trailer. Compile-checked
in the devcontainer (`-Wall -Wextra`, no warnings).

**How it works** (the decisions, with the user's answers):
- `volume`/`mute` and `GstStreamVolume`; the values live under the object lock.
- Set before the stream has a format: kept as pending (`volume_pending`), and
  sent in `on_param_changed(Format)`, after WirePlumber restored its saved volume
  (it does that when the node appears, `state-props.lua`). Sent once; a new
  stream after NULL keeps WirePlumber's volume (pulsesink would reuse the last
  set volume, the cause of our finding 12). Decided with the user (2026-11-30):
  that's what a user expects, like a hifi device.
- Never set: nothing is sent; the property follows the stream.
- `channelVolumes`: the same value on every channel; the property reads the
  maximum. Sent only once the control has reported its channel count.
- `control_info`: a value changed elsewhere (or clamped by PipeWire) updates
  the property and notifies, via `gst_element_call_async`: not with the loop
  locked, since a handler may set the property (gmrender does). Decided with the
  user (2026-11-30).
- **Echoes** (the user's expected-value guard plus a counter, decided
  2026-11-30): per control a `GstPipeWireSinkEcho`, the newest value sent and
  the number of sent values still to be reported (`control_echo_sent()`,
  `control_echo_take()`). A report equal to the newest is our echo (count to 0);
  while more than one is on its way, any other report is an older echo of ours
  (count down); else it is external or clamped: update, notify. This relies on
  PipeWire reporting a control's values in the order it applied them: an
  outside change after our newest set is reported after our echo, so it is
  notified; one before it is overwritten by ours. With a single expected value,
  two quick sets 0.5, 0.6 would notify 0.5 and could bounce an application that
  binds the property both ways (as `pulsesink` did in host test 18). A value the
  stream already has is not sent while nothing is on its way (it would get no
  report). Volume and mute have their own send functions
  (`gst_pipewire_sink_send_volume()`, `_send_mute()`). Checked with a small C
  test of the guard (14 cases: single, older echo, skipped echo, clamped, clamped
  after an older echo, external before our echo, many sets).
- Setters from any thread: a `control_lock` keeps READY→NULL from closing the
  stream (and the shared core) while a setter uses the loop. Lock order:
  `control_lock` → loop → object lock; the loop thread never takes
  `control_lock`.

**Alternatives discussed (2026-11-30):** one expected value (bounces with quick
sets); a history of the last values sent (correct too, but three times the
code; replaced by the counter); no guard, like pipewire-pulse and `pulsesink`
(the application handles bounces, as gmrender does); reusing a set volume for a new
stream like pulsesink (rejected); notifying in the loop thread (rejected:
deadlock-prone). The loop lock: the setters need `control_lock`, MR 3210's tag
handler doesn't (it runs on the streaming thread, which exists only while the
stream is open).

**The goal:** `pipewiresink` gets `volume` (double, linear, 0–10, default 1.0)
and `mute` (bool) properties, like `pulsesink`'s, and implements
`GstStreamVolume`. Then `playsink` uses the sink's volume instead of scaling in
software, and gmrender finds a `volume` property (`sink_has_volume()` in
`output_gstreamer.c`) and syncs room 2 like room 1 (one volume per room), with
no change on our side. Its own MR, after MR 3210 has been fixed (above).

**Where to look** (to read, not to copy):

| What | Where |
|---|---|
| The sink: properties, `on_param_changed`, `stream_events`, the tags handler (MR 3210) | `src/gst/gstpipewiresink.c` |
| Setting a control: `pw_stream_set_control(stream, SPA_PROP_channelVolumes, n, values, 0)`; `SPA_PROP_mute` with 1 value (0.0/1.0) | `src/pipewire/stream.h` (~line 607) |
| Hearing a change from outside (pavucontrol): the `control_info` event, `struct pw_stream_control` (`values`, `n_values`) | `src/pipewire/stream.h` (~lines 280, 435) |
| A PipeWire client doing both, with a "set by the client" flag | `src/modules/module-protocol-pulse/pulse-server.c`: `stream_control_info`, the `volume_set`/`muted_set` flags, `pw_stream_set_control` after the format is known |
| The behaviour to match | gst-plugins-good, `ext/pulse/pulsesink.c`: `PROP_VOLUME`, `PROP_MUTE`, `GstStreamVolume`, notify on outside changes |

**Questions for the user to answer before coding** (the agent checks the
answers against the code):
1. Which thread calls `control_info`, and which lock must be held around
   `pw_stream_set_control`? What does that mean for `g_object_notify`?
2. A volume set before the stream is connected (playbin sets it early): keep it
   and apply it when? Which event says the stream can take controls?
3. **Don't set a volume the application never set:** if `pipewiresink` always
   sent its 1.0 at start, WirePlumber's saved volume would be lost at every
   stream (our finding 12 with `pulsesink`). How does `pulse-server.c` avoid
   that, and how will the sink?
4. `channelVolumes` has one value per channel, the property one value. Which
   value to report when the channels differ (`pulsesink` reports the maximum),
   and what to set (the same value on every channel)?
5. No echo: a change the sink set itself comes back through `control_info`.
   When to notify, and when not?
6. `volume` is linear like `channelVolumes`; pavucontrol's percent is cubic.
   Where is the conversion, if any?

**Tests (host test 19, to write once the code exists):** build as in host test
17 (`pw-uninstalled.sh`), then:
1. `gst-inspect-1.0 pipewiresink`: `volume` and `mute` listed, and the
   `GstStreamVolume` interface;
2. `gst-launch-1.0 -v audiotestsrc ! pipewiresink volume=0.5`: `wpctl
   get-volume <id>` shows 0.50; without `volume=`, the saved volume stays;
3. pavucontrol moves the slider: `-v` prints the `volume` notify;
4. DLNA room 2 on the patched `pipewiresink`: host test 18 steps 1–7 pass as
   for room 1.

### Tests (host)

Recorded as host tests 11–14 in `docs/testing-host.md`, "Host test plan".
1. **Stop:** does `pipewiresink` stop cleanly? **Passed** (host test 11, DLNA
   test 13).
2. **Listening:** `snapsrc` into `pipewiresink`, with `slave-method=none` and
   `=resample`, half an hour each, next to a `pulsesink` room. Listen for
   drift (an echo growing between the rooms), clicks and dropouts (host test
   12).
3. **Measured:** the aloop timing tests through PipeWire. PipeWire plays to the
   loopback card, and the other end is measured as today. This needs the aloop
   tests to take a sink (`pulsesink`/`pipewiresink` with the loopback card as the
   target) instead of `alsasink` (host test 13). Worth it for `pulsesink` too,
   now that it's the recommendation.
4. **Tags:** done (host test 14).

**The link losses, 2026-11-28:** a mid-track `pipewiresink0: all buffers have been
removed (PipeWire link to remote node was destroyed)`. The journal had
`port_set_param(Format) failed: Invalid argument` in the same second: a format
renegotiation the stream refused. The same journal error came during `pulsesink`
runs too, where pipewire-pulse absorbs it. Details: `docs/dlna/dlna-tests.md`, test 13.

## 3. Capturing desktop audio into Snapcast

Rewritten 2026-11-29 (the user). **Not urgent;** nothing here is planned yet. A and
C look promising.

**The scenario (the user):** an application plays on the desktop. pavucontrol
shows it under "Wiedergabe" (playback), on a real output. The user moves it to a
"Snapcast" output, from where it goes to the Snapcast rooms. Ideally that output
has a name of one's choice. Probably the most common wish: "send what plays here,
or one application, to the rooms".

**Whose job:** mostly PipeWire's. An output that applications play into is a
PipeWire sink node; GStreamer only helps in option A. The earlier ideas for this
section (a virtual sink plus a capture pipeline; `snapsink` registering itself
in PipeWire, rejected as cosmetic; a native sink node in the daemon) are options
A and D below.

### What exists: PipeWire's `module-snapcast-discover`

PipeWire has this, upstream, since 1.1.82 (Fedora's 1.6.12 has it). What it does,
from its source (`src/modules/module-snapcast-discover.c` in the `pipewire/`
checkout) and its documentation:
1. It browses mDNS for Snapcast servers' control services (`_snapcast-ctrl._tcp`,
   `_snapcast-jsonrpc._tcp`). Our daemon announces `_snapcast-ctrl._tcp` already.
   Servers on the same host only with `snapcast.discover-local = true` (off by
   default).
2. For each server that matches `stream.rules` (all, without rules) it creates a
   sink: an ordinary output in pavucontrol. It loads `module-protocol-simple`,
   which serves the sink's audio as plain PCM on a TCP port.
3. It connects to the server's JSON-RPC port and calls `Stream.RemoveStream`, then
   `Stream.AddStream` with `tcp://<pipewire host>:<port>?name=<stream>&mode=client&sampleformat=<rate>:<bits>:<channels>&codec=pcm&chunk_ms=20`.
   The server connects to that port as a client and reads the PCM.
4. Naming: `snapcast.stream-name` (the stream on the server; default
   `PipeWire-<hostname>`) and `node.name` (the sink) in the `create-stream`
   action; the other properties go to `module-protocol-simple` (rate, format,
   channels, latency). Rooms still have to be put on that stream with a Snapcast
   controller.

**Our gap:** the daemon can't take that request. The fork's server can add
streams while running (`ServerCommand::AddAudioStream`, since L1), but only
streams the embedder feeds itself. A URI request from JSON-RPC
(`Stream.AddStream`) is refused ("not supported by the embeddable server after
run()"): the library owns no stream readers, so it can't open a `tcp://` source.

### The options

| | How | Pros | Cons |
|---|---|---|---|
| **A. A virtual sink + a capture pipeline** | `pactl load-module module-null-sink sink_name=snapcast sink_properties=device.description="Snapcast Kitchen"`, plus `pipewiresrc target-object=snapcast.monitor ! audioconvert ! snapsink stream=kitchen` | Works today, no code. Any name. Moving playbacks in pavucontrol works | Two pieces that live separately (one can outlive the other). The latency of the monitor path. `pipewiresrc` untested |
| **B. PipeWire's pipe sink + a reader** | `module-pipe-tunnel` (`tunnel.mode = sink`, `pipe.filename = …`), and a reader that feeds the FIFO into `snapsink` | No GStreamer PipeWire elements. How the C++ snapserver's `pipe://` source is usually fed | A FIFO's blocking and buffering troubles; still two pieces |
| **C. PipeWire's snapcast-discover + a TCP input in our daemon** | The daemon accepts `Stream.AddStream` with `tcp://…?mode=client`: it connects to PipeWire's port, reads the PCM, and feeds it into a stream added at run time | **Established, upstream on PipeWire's side.** The output appears by itself, one per server, named by configuration; one config file for the user. On our side no libpipewire, no GStreamer, nothing Linux-only. Works with the C++ snapserver too, so the PipeWire side can be checked first | New code in the daemon and in snapcast-rs (below). Timestamps on arrival, as the C++ server's `tcp` source does: fine for capture, but the delay is PipeWire's quantum plus TCP, and the reader must cope with drift (below). One sink per server, not per stream, unless `stream.rules` say otherwise |
| **D. Our own PipeWire node in the daemon** | The daemon creates a PipeWire sink stream per Snapcast stream with `pipewire-rs`, and feeds the engine directly | The most control (below) | Days of work: the timing done again, and a C library dependency (below). C gives most of it for much less |

### What C needs

1. **snapcast-rs (a small upstreamable change):** the server hands a URI
   request (`ServerCommand::AddStream { uri, response_tx }`) to the embedder
   (e.g. an event with the responder, or a hook in the config), instead of
   answering it with an error. An embedder without readers answers as today.
2. **The daemon:** for `tcp://host:port?name=…&mode=client&sampleformat=…`, add a
   stream (`AddAudioStream`, the given name and format), connect to the port,
   read PCM in chunks, timestamp them on the server's timeline (on arrival,
   smoothed), and feed them. Reconnect if the connection drops; remove the
   stream on `Stream.RemoveStream` or when PipeWire is gone. The daemon is the
   right place: the request reaches the server, the server lives there, and
   there's no pipeline. (A `tcp` server mode, where the source pushes, would be
   the same reader.)
3. **Drift:** PipeWire paces its sink by its graph's driver (a sound card's or a
   dummy clock), the daemon by `CLOCK_MONOTONIC`. Over hours the two drift (ppm),
   so the reader's buffer slowly fills or empties. Arrival timestamps follow
   PipeWire's pace, so the stream drifts against the server's clock only as far
   as the arrival times do; whether a drop or repeat of a chunk now and then is
   needed has to be measured (an hour, as for `snapsink`).
4. **Tests:** the C++ snapserver first (only the PipeWire side, nothing to build:
   a conf file with `snapcast.discover-local = true`), then the daemon on the
   aloop card, as the other timing tests.

### Why D is harder, and why C makes it mostly unnecessary

D would make the daemon a PipeWire client with its own sink node per stream.
That gives the most control, but two things make it costly.

**The timing has to be done again.** For `snapsink` the project solved the hard
part inside GStreamer:
- buffer timestamps and running time map onto the Snapcast timeline;
- latency queries are answered;
- live sources are paced by the pipeline clock;
- all of it measured on the aloop card (within ~1 ms).

A PipeWire node has none of that from GStreamer. The daemon would get a buffer
per graph cycle (the quantum, e.g. 1024 frames) with PipeWire's own timing
(`spa_io_position`: the driver's clock time, the cycle's rate correction, the
delay). It would have to:
- **Map each cycle onto the Snapcast timeline.** Take the cycle's time in
  PipeWire's clock (`CLOCK_MONOTONIC` on Linux, but the driver's rate, not
  wall rate), add the node's latency, and turn it into server time.
- **Follow the driver's drift.** A sink nobody drives directly follows the
  graph's driver: the sound card that plays the rest of the desktop, whose
  crystal is off by some ppm. The stream must stay on the server's clock
  anyway: resample, or drop/repeat, as `snapsrc` does on the other side.
- **Report its latency to PipeWire** (`node.latency`, the `Latency` param), so
  that applications that care (video players, for lip sync) can compensate.
- **Be measured again:** on the aloop card through PipeWire, an hour of
  endurance, and the wander checks, as was done for `snapsink`.

**The C library dependency.** `pipewire-rs` binds libpipewire (C) with bindgen:
- building needs the libpipewire headers;
- running needs a matching libpipewire;
- `pipewire-rs` changes its API often (churn like gstreamer-rs's);
- the daemon so far depends on no extra system C library.

It would have to sit behind a feature. Android isn't affected: there is no
daemon there.

**Why C gives most of that for much less:** in C, PipeWire does the hard half
itself:
- the sink node, its clock, its latency and its place in pavucontrol;
- pacing the PCM out over TCP at the graph's rate;
- the user-facing configuration (`stream.rules`, names, formats).

Our side only reads a TCP stream and timestamps it, the job the C++ snapserver's
`tcp` source has done for years. That needs no libpipewire, no GStreamer, and
nothing Linux-only. It's the same code for a C++-compatible `tcp://` source in
general.

What D would still do better:
- timestamps from PipeWire's clock instead of arrival times (less jitter, a
  known delay);
- a lower delay (no TCP hop);
- a node per Snapcast stream that comes and goes with the stream.

Worth it only if C's delay or jitter turn out to matter in practice.

### Suggestion (not urgent)

1. **A** as a quick try, to feel the use and the delay. No code; at most a
   script or a `make listen-send SRC=sink:<name>`.
2. **C's PipeWire side against the C++ snapserver**, on another port or with
   our daemon stopped: does the sink appear, is the naming right, how is the
   delay. If yes, build C (snapcast-rs hook, then the daemon's TCP reader).
3. **D** only if C's limits matter. **B** probably never.

### Sources

- PipeWire, `module-snapcast-discover`: <https://pipewire.pages.freedesktop.org/pipewire/page_module_snapcast_discover.html>;
  man page: <https://man.archlinux.org/man/libpipewire-module-snapcast-discover.7.en>;
  source: `pipewire/src/modules/module-snapcast-discover.c` (the `Stream.AddStream`
  call in `handle_connect`), added in commit `26c1993e8`, first in tag `1.1.82`.
- PipeWire, `module-protocol-simple` (the TCP PCM server C relies on):
  <https://man.archlinux.org/man/extra/libpipewire/libpipewire-module-protocol-simple.7.en>.
- PipeWire, `module-pipe-tunnel` (option B): <https://docs.pipewire.org/page_module_pipe_tunnel.html>;
  the request for a pipe sink: <https://gitlab.freedesktop.org/pipewire/pipewire/-/issues/934>.
- NixOS wiki, Snapcast (PipeWire to Snapcast, the version caveat for 1.6):
  <https://wiki.nixos.org/wiki/Snapcast>.
- Snapcast's player setup (PulseAudio/PipeWire pipe sinks, `pipe://` sources):
  <https://sources.debian.org/src/snapcast/0.34.0-2/doc/player_setup.md>.
- snapcast-rs (fork): `ServerCommand::AddStream` (refused) and `AddAudioStream`
  (runtime streams) in `snapcast-rs/crates/snapcast-server/src/lib.rs` and
  `command.rs`.

## 4. Several rooms on one machine, each on its own output

For users (moved here from the README, 2026-12-12).

Give each receiver its output by name. On PipeWire, `wpctl status -n` and
`pactl list short sinks` show the same names. `pulsesink` (through pipewire-pulse) is the
recommended sink on a PipeWire desktop:

```sh
gst-launch-1.0 snapsrc ! audioconvert ! audioresample \
    ! pulsesink device=alsa_output.usb-…analog-stereo client-name="kitchen"
# or: ! pipewiresink target-object=alsa_output.usb-…analog-stereo client-name="kitchen"
```

Why `pulsesink` (2026-11-29; details in section 2):
it shows the track's title and artist in pavucontrol (`pipewiresink` ignores tags); when
PipeWire refuses a format change, pipewire-pulse absorbs it, while `pipewiresink` loses its
link and the application has to restart; and `snapsrc`'s `adjust-sink` gives it
`slave-method=resample` (measured), while `pipewiresink` stays at `none` (not measured).
`pipewiresink` works otherwise (clean stops, own outputs, two rooms in sync by ear).

The DLNA renderer does the same per room (`--gstout-audiopipe 'pulsesink device=… client-name="room 1"'`,
[dlna/dlna-tests.md](dlna/dlna-tests.md), test 13). Verified on the host by ear: two rooms on
different hardware stayed in sync over 10 tracks, with either sink (2026-11-28); not yet
measured.

**On a desktop with WirePlumber (Fedora, Ubuntu, …), this is important:** WirePlumber may send
the receiver somewhere else, whatever device it asks for. The cause is the setting
`node.stream.restore-target`, and for receivers with a fixed output it should be off:

```sh
wpctl settings --save node.stream.restore-target false
```

What its two values do:

- **`true` (WirePlumber's default): remember outputs picked by hand.** When you move an
  application's stream to another output (pwvucontrol, pavucontrol, `pactl move-sink-input`),
  WirePlumber saves that output under the application's name. Every later stream with that name
  goes there, **even if it asks for another device**. Useful for applications that can't name
  an output. Bad for receivers: a single earlier move silently beats the `device=` on the
  command line. With a renderer like gmrender, which opens a new stream for every track, the
  old output comes back at every track. Seen on the host: two rooms, each started with its own
  device, played swapped.
- **`false`: the stream decides.** A stream that names a device gets that device; one that
  doesn't gets the default output. A move by hand still works, but only for the stream that is
  playing; the next one isn't moved. Volumes are still remembered (that's
  `node.stream.restore-props`).

The setting applies to every application on the desktop: an application you used to move by
hand (say, a browser to the headphones) now starts on the default again. Without `--save` it
lasts until WirePlumber restarts; `wpctl settings --delete node.stream.restore-target` goes back
to the default. The saved outputs are in `~/.local/state/wireplumber/stream-properties`.

**Check where a receiver really plays** with `pactl list short sink-inputs` (2nd column: the
sink's number), `pw-link -l`, or pavucontrol. Not with pwvucontrol: it shows such a stream as
"Default (…)" even when it plays on another output (seen with pwvucontrol on Fedora 45,
2026-11-28).
