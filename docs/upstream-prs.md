# Upstream contributions

What this project offered to other projects (pull requests, merge requests, issues),
with each one's state and outcome. One section per project, one subsection per
contribution. Update it when something is opened, answered, merged or closed. The
plan for what comes next is in `docs/claude/memory.md` (Plan, "Upstream"). This file
records what happened.

Last checked: 2026-12-05 (GitHub's and GitLab's public APIs; snapcast-rs by comparing
commits); rupnp issue #20 and gmrender PR #302 on 2026-12-12; gmrender PR #304 on 2026-12-13;
gmrender PR #302 again on 2026-12-29 (upstream's git history).

| Project | Contribution | State | Outcome |
|---|---|---|---|
| snapcast-rs | issue #82, the fork's patches | closed 2026-11-25 | 5 of 14 commits merged (PRs #84–#88, release 0.18.1) |
| snapcast-rs | PR #97, no player stream (`c141e5c`) | open since 2026-12-05 | all checks green, awaiting review |
| snapcast-rs | issue #98, design: the control API as a library crate | open since 2026-12-05 | no answer yet |
| snapcast-rs | issue #99, design: streams added and removed at runtime | open since 2026-12-05 | no answer yet |
| PipeWire | MR 3210, `pipewiresink` tags | merged 2026-12-02 | in `master`, not in a release yet |
| PipeWire | MR 3224, `pipewiresink` volume | open since 2026-12-05 | in review; a question answered |
| dms | issue #199, Snapcast sessions | open since 2026-11-28 | the maintainer is open to it |
| dms | PR #205, representations (content negotiation, no Snapcast code) | open since 2026-12-05 | awaiting review; CI not run yet |
| gmrender-resurrect | issue #301, Snapcast sessions | open since 2026-11-28 | no answer yet |
| gmrender-resurrect | PR #302, `GetMediaInfo` `PlayMedium` fix (branch `aanno/playmedium`) | merged 2026-12-13 | in `master` (`ba841b0`), not in a release yet |
| gmrender-resurrect | PR #303, representations (branch `aanno/representation`, `ab73a07`) | draft since 2026-12-12 | first answers (2026-12-19): rebased, test changed as asked; a setup description for the maintainer drafted |
| gmrender-resurrect | PR #304, volume levels rounded, not truncated (branch `aanno/rounding`, `65a8de1`; a level shown one lower, e.g. initial −55.2 dB as level 5) | open since 2026-12-13 | no answer yet |
| gmrender-resurrect | PR #297, the build on Fedora (issue #296) | closed 2026-11-04 | not merged; upstream fixed it its own way (#298) |
| rupnp | issue #20, the fork's patches (subscriptions, actions, errors) | open since 2026-12-05 | no answer yet |
| pwvucontrol | issue #125, the wrong output shown | open since 2026-11-30 | no answer yet |

## snapcast-rs (`metaneutrons/snapcast-rs`)

Our fork: `aanno/snapcast-rs`, branch `aanno/fixes` (the submodule `snapcast-rs/`).
The fork branched off upstream at the tag `root` (`c4333fe`, "ci: pin Ubuntu runner
version (#81)", 0.18.0).

### Issue #82: "I've got some patches" (2026-11-19, closed 2026-11-25)

<https://github.com/metaneutrons/snapcast-rs/issues/82>

- **Asked:** whether PRs for the fork's commits are welcome, given that parts were
  written with Claude Code.
- **Outcome:** the maintainer reviewed the series himself and opened five focused PRs.
  They keep our authorship and name the original commits ("Adapted from
  aanno/snapcast-rs@…"). All five were merged on 2026-11-26 and released in **0.18.1**
  (2026-11-26). We don't need to open these PRs again.
- **His answer on the rest:**
  - "The unbounded player queue for consumers that only read audio frames is worth
    addressing. I'd like to keep existing `ClientConfig` struct literals working."
    This is `c141e5c`.
  - "The control crate and runtime stream management are larger API changes and would
    benefit from separate design discussions." These are `9a4c2b4` and `1b5b3b5`.

### PR #97: "feat(client): let embedders turn off the player stream" (2026-12-05, open)

<https://github.com/metaneutrons/snapcast-rs/pull/97>, branch `aanno/player-stream`
(`3b608cc`, on upstream 0.18.2). The text is from
`docs/upstream/snapcast-rs-pr-player-stream.md`.

- **What:** `c141e5c` as the maintainer wanted it. `SnapClient::set_player_stream(false)`
  instead of a `ClientConfig` field, so struct literals keep compiling.
- **State (2026-12-05, 14:43 UTC): all checks green**, awaiting review. The commit
  is now `6d3c44e` (signed off), and the declaration is posted (14:42:29).
- **How the licence check works** (`scripts/check-contribution-license.py`
  upstream): the PR author's account must have a top-level PR comment whose whole
  text is exactly the declaration, and that was never edited (`created_at` equals
  `updated_at`); every commit needs a `Signed-off-by` with its author's email. The
  check runs on each push and each comment. A push before the comment fails; the
  comment then starts a run that passes (here: failed 14:42:09, passed 14:42:31).

### Issue #98: "Design: the JSON-RPC control API as a library crate" (2026-12-05, open)

<https://github.com/metaneutrons/snapcast-rs/issues/98>; draft:
`docs/upstream/snapcast-rs-issue-control-crate.md`.

- **About:** `9a4c2b4` (a `snapcast-control` crate) and `60cb098` (authentication as
  a feature `auth`). Five questions: a crate or a feature, the `SnapControl` trait,
  events (`forward_events` or a `Clone`/broadcast `ServerEvent`), `auth` off by
  default, and a split into three PRs.
- **State:** open, no answer yet.

### Issue #99: "Design: add and remove embedder-fed streams while the server runs" (2026-12-05, open)

<https://github.com/metaneutrons/snapcast-rs/issues/99>; draft:
`docs/upstream/snapcast-rs-issue-runtime-streams.md`.

- **About:** `1b5b3b5` (`AddAudioStream`; `RemoveStream` stops the encoder). Five
  questions: a command or a handle, the name, groups on a removed stream, a
  `StreamRemoved` event, and a split into two PRs.
- **State:** open, no answer yet.

### Fork commits and their state upstream

Compared on 2026-12-05: `root..aanno/fixes` (14 commits) against `root..main` of
`metaneutrons/snapcast-rs` (`f5420d2`, release 0.18.2).

| Fork commit | Subject | Upstream |
|---|---|---|
| `f4a3f97` | fix(server): stamp encoded chunks with the time of their first sample | **merged**, adapted: `424ff83` (PR #86), "timestamp FLAC chunks from their first sample", with a regression test |
| `ca0fb89` | feat(client): emit TimeSyncUsable once enough time-sync replies arrived | not offered |
| `c141e5c` | feat(client): option to not fill the player stream | **PR #97** (open), as a setter instead of a `ClientConfig` field |
| `7377493` | fix(server): tell client instances on one host apart, like the C++ server | **merged**, adapted: `9378874` (PR #85) |
| `facdf4d` | fix(server): run spawned tasks and the encoder thread in the caller's tracing context | **merged**, adapted: `a57c4fa` (PR #88), also carries the current span |
| `abc373a` | docs(server): link SnapServer::serve instead of the removed run | **merged**: `ae65dec` (PR #84) |
| `9a4c2b4` | feat(control): extract the JSON-RPC control API into a snapcast-control crate | **design discussion: issue #98** |
| `152dce6` | fix(proto): serialize stream properties with the C++ field names | **merged**, with `7aede14` as `4ecd180` (PR #87); also still reads the old snake_case names |
| `7aede14` | fix(server): report stream properties in the status | **merged** (see `152dce6`) |
| `5b77ff7` | fix(server): report what clients tell about themselves in the status | not offered |
| `4f8cb71` | feat(client): report the distribution name as OS, like the C++ snapclient | not offered |
| `da298e3` | docs(readme): build features overview for all crates | not offered |
| `1b5b3b5` | feat(server): add and remove embedder-fed streams while the server runs | **design discussion: issue #99**; L1 depends on it |
| `60cb098` | feat(control): make JWT authentication an optional feature `auth` | **in issue #98**; builds on `9a4c2b4` |
| `fdfcab9` | fix(proto): accept Server Settings with missing fields, as the C++ client does | not offered yet; a good small PR (2026-12-15): without it no snapcast-rs client can connect to MPD's built-in Snapcast server, which sends only `bufferMs` |
| `df784eb` | fix(server): report a stream's status, playing or idle, as the C++ server does | not offered yet (2026-12-15): every stream was `idle`, playing or not; now `playing` while non-silent audio arrives, `idle` 100 ms after silence or no data, each change a `Stream.OnUpdate` |
| `c08cfdb` | fix(control): accept Stream.SetProperty as specified and forward it to the stream | not offered yet (2026-12-15): the specified `{id, property, value}`, checked like the C++ server, becomes `ServerEvent::StreamSetProperty` for the stream's owner (as `Stream.Control` does); the old `properties` form stays |
| `bdf4596` | feat(server): emit StateChanged when a client connects or disconnects | not offered yet (2026-12-30), a good small PR: an embedder persisting `StateChanged` (the 0.17 contract) missed clients that only connected; test `snapcast-tests/tests/state_events.rs` |

So: 6 of the 17 commits are in upstream, as 5 adapted commits. 1 is in PR #97, 3
are in design issues (#98, #99), and 7 have not been offered yet.

**What follows for the fork:** `aanno/fixes` still holds our original versions of the
six merged commits. When it is rebased on upstream 0.18.2 (fork `main` is at 0.18.1,
`ad3019c`), drop them in favour of upstream's. Upstream's versions differ (more tests,
other details), so expect conflicts in these files rather than clean drops.

### Upstream changes that affect us (seen 2026-12-05)

- **A contribution licence (PRs #92–#96, 2026-12-03, CLA v2).** New contributions are
  licensed under Apache-2.0, while the project as a whole stays GPL-3.0-only. Every PR
  needs:
  - the declaration as a top-level comment, posted from the contributor's own account;
  - `git commit -s` sign-offs, with an email address GitHub links to the account;
  - AI-assisted material identified.

  A `contribution-licence/v2` status check enforces it. This applies to our next PRs.
  It also applies to Claude's `Co-Authored-By` trailer: every named co-author needs a
  matching `Signed-off-by`, so drop that trailer from commits meant for upstream, or
  ask the maintainer how to name the AI assistance. (The five merged PRs predate it.)
- **MSRV 1.96.0 proposed** (PR #90, open since 2026-11-26). Our MSRV of 1.94.1 is
  dictated by snapcast-rs, so it would follow.
- **0.18.2** (2026-12-04): `TcpConnection::recv` is cancel-safe now (PR #91, by
  someone else). This touches the client, which `snapsrc` uses; take it in with the
  next rebase.

### Next candidates

All three from the maintainer's answer are posted (2026-12-05): PR #97 and issues
#98, #99 (above). Next:
- After #97 is merged and released, our engine switches from the fork's
  `ClientConfig::player_stream` field to `SnapClient::set_player_stream(false)`.
- PRs for #98 and #99 once the maintainer has answered, rebased on `main`.
- Not offered yet: `ca0fb89` (TimeSyncUsable), `5b77ff7` (client info in the
  status), `4f8cb71` (the distribution as OS), `da298e3` (README features),
  `fdfcab9` (Server Settings defaults, MPD interop; independent of the others, the
  easiest to offer), `df784eb` (the stream status) and `c08cfdb`
  (`Stream.SetProperty` to the stream's owner), both found in MPD's phase 5 and
  independent of #98/#99 in content, though `c08cfdb` touches `snapcast-control`.

## PipeWire (`gitlab.freedesktop.org/pipewire/pipewire`)

Our checkout: `pipewire/`. Background: `docs/pipewire.md`. **PipeWire's rules for AI
agents apply:**
- the user writes every commit message, MR text and reply to reviewers;
- commits carry no trailer;
- agents don't write to GitLab.

### MR 3210: "gst: pipewiresink: show the title from tags" (2026-11-30, merged 2026-12-02)

<https://gitlab.freedesktop.org/pipewire/pipewire/-/merge_requests/3210>, branch
`pipewiresink-tags`.

- **What:** `pipewiresink` puts the title and artist from GStreamer tags into the
  stream's `media.name`, so pavucontrol shows what plays.
- **Outcome:** merged into `master` as `bf6897fb7` (2 comments). It names the stream
  "title – artist" (en dash). A reviewer asked why the en dash; `pipewiresink-tags-v2`
  (`'%s' by '%s'`, translated, as `pulsesink` does) was prepared but is not part of the
  merge.
- **Not in a release yet:** the latest release is 1.6.12 (2026-11-26). Asked in the
  MR: whether a second MR for the 1.6 branch is wanted (`pipewiresink-tags-1.6.12`).
- **What it unblocks:** once it is in a release, gmrender's
  `--gstout-pipewire-titles` stopgap can go.

### MR 3224: "Implement GstStreamVolume with the properties volume and mute for pipewiresink" (2026-12-05, open)

<https://gitlab.freedesktop.org/pipewire/pipewire/-/merge_requests/3224>, branch
`pipewiresink-volume`, into `master`.

- **What:** `volume` and `mute` properties and `GstStreamVolume`, as `pulsesink` has.
  `playbin` then uses the sink's volume, and gmrender gets one volume per room with
  `pipewiresink` too.
- **Open point, raised in the description:** the detection of the sink's own changes
  coming back through `control_info` (the echo). The user would fall back to no
  detection if reviewers object.
- **State:** open, in review. pobrn asked (2026-12-05) whether the `stream_open`
  flag is needed, since `pwstream` is non-NULL only between open and close. The user
  answered: the flag guards `core`, which `gst_pipewire_stream_close` releases after
  the loop unlock, so without it a concurrent READY→NULL goes wrong.

## dms (`anacrolix/dms`)

Our fork: `aanno/dms` (the submodule `dlna/dms`). It has these branches:
- `aanno/fixes`: the Snapcast PoC, on an old upstream master; **frozen** (the user,
  2026-12-14);
- `aanno/representation`: representations, PR #205 below, on upstream's v1.9.1;
- `aanno/snapcast-on-representation`: the Snapcast representation (the package
  `dlna/dms/snapcast`, `-snapcastStream`) on top of `aanno/representation`, the
  next PR's candidate (2026-12-14). `-snapcastFeeder` is gone there.
- `aanno/upstream-fixes`: browse fixes for large libraries, on upstream's master
  `9472fa7` (2026-12-29), each commit meant as its own PR (see below).

### Planned: browse fixes from `aanno/upstream-fixes` (2026-12-29, not posted)

The user's library (800 artists, 1,200 albums, 12,000 tracks on a network mount): a
root Browse took 31 s (`RequestedCount=0`) or 17 s (`RequestedCount=50`), and
BubbleUPnP gave up. One PR per commit. 1 and 2 apply alone onto master, each built and
tested alone; 4 needs 3. Only `CHANGELOG.md`'s Unreleased section conflicts between them.
1. `d548560` "Show the probed resolution of video items": `ffInfo` was shadowed.
2. `696be20` "Search for playable items without a stat per regular file": 20,400 →
   7,200 file system calls per root Browse on a generated tree of the same shape.
3. `6224674` "Keep what browsing a folder finds for a while (-browseCacheTTL)":
   default 5 minutes; a second root Browse makes 3 calls.
4. `36d9502` "Refresh expired browse entries in the background" and `a1eef8f` "Probe
   only the items of the requested page". Either as one PR or as two, both after 3.
5. A folder watcher (fsnotify; on network mounts the TTL stays): an issue first,
   draft `docs/upstream/dms-issue-folder-watching.md`.

The user will put the fixes onto `aanno/snapcast-on-representation` on a branch of
their own.

### Issue #199: "snapcast in DLNA/Upnp-av" (2026-11-28, open)

<https://github.com/anacrolix/dms/issues/199>

- **Asked:** would dms take Snapcast sessions (the protocol in
  `docs/dlna/dlna-snapcast-protocol.md`), or a plugin system for them, once ready?
- **Answer (anacrolix, 2026-11-29):** open to Snapcast: "Given it appears open-source I
  think it's fine to provide direct integration here." He also likes a pluggable
  backend for choosing between GStreamer, ffmpeg and others.
- **Next:** the `Representation` interface with the negotiation first, then small PRs
  (dms's `README-snapcast.md`, "Before a pull request upstream").

### PR #205: "Add representations: other forms of an item, chosen by content negotiation" (2026-12-05, open)

<https://github.com/anacrolix/dms/pull/205>, from the branch `aanno/representation`
(pushed by the user), one commit (`e13cc83`) on upstream's
master at v1.9.1 (`9472fa7`), without a Snapcast word.
- **What:** `Server.Representations`: other forms of an item (e.g. a stream URL an
  external tool opens), which a renderer asks for by naming their MIME type in the
  `Accept` header of its `/res` request. Explicit types only, highest q first,
  fallback to the media; `Vary: Accept`; only regular files under the media root.
- **Tests:** seven, with a fake representation; `go test -race ./...` and `go vet`
  pass. A CHANGELOG entry under Unreleased.
- **Left out on purpose:** the Snapcast representation (the next PR, if upstream
  takes this one) and `-snapcastFeeder` (the user, 2026-12-05). The daemon protocol
  it will use is stable since 2026-12-05 (`docs/shared-server.md`, "Stability").
- **PR text:** `docs/upstream/dms-pr-representations.md`, posted as the first comment
  (the PR description is the commit message). It makes clear that the PoC
  works without GStreamer in dms, that dms's part stays lean (the daemon does the
  work), and that a developer installs everything per user with `make install`.
- **State:** open, no review yet. No CI checks have run so far (as of 2026-12-05);
  upstream's workflow may need the maintainer's approval for a first-time contributor.

## gmrender-resurrect (`hzeller/gmrender-resurrect`)

Our fork: `aanno/gmrender-resurrect` (the submodule `dlna/gmrender-resurrect`). It has
these branches:
- `aanno/fixes`: the Snapcast PoC; **frozen** (the user, 2026-12-14);
- `aanno/relay`: the relay, without Snapcast; **frozen** (the user, 2026-12-12: the
  standalone `dlna-relay` is the way; no upstream PR for it for now);
- `aanno/fixes-and-relay`: a test merge of the two;
- `aanno/issue-296`;
- `aanno/playmedium`: the `PlayMedium` fix below, on upstream's `master`;
- `aanno/representation`: representations (the renderer's side of dms PR #205), on
  upstream's `master`, prepared 2026-12-12 (below);
- `aanno/snapcast-on-representation`: B, the Snapcast session control through
  `snapsrc`'s conventions, on top of `aanno/representation`; the submodule's branch
  (since 2026-12-14) Rebased with it on upstream's `3499c5d`
  (2026-12-19): upstream's new unit tests replace the output functions with stubs, so
  each commit that adds an `output_*` function also adds its stub to
  `upnp_{control,transport,renderer}_test.c`.

### PR #303: "Ask media servers for other representations of an item (--representation)" (2026-12-12, draft)

<https://github.com/hzeller/gmrender-resurrect/pull/303>, branch `aanno/representation`
(commits `cdbe3c3`, `ab73a07`) on upstream's `master` `3499c5d` (2026-12-19; first
`bb94882` on `8a99c64`); opened as a draft by the user on 2026-12-12.
`--representation <mime-type>`: `HEAD`/`GET` with `Accept`, the answered URI
played if the output can play its scheme; no Snapcast code. Plan:
`docs/upstream/gmrender-representations-plan.md` (PR A); PR text:
`docs/upstream/gmrender-pr-representations.md`.

- **The maintainer's answers to the PR's questions** (before a real review; the PR is
  still a draft): leaving old GLib behind is fine; the requests in the UPnP thread
  (`SetAVTransportURI`): keep the blocking time low, maybe async, but not for the
  first review; `make check` is new upstream (#300), so rebase and wire up the test.
  Asked for: a description of how to set up a Snapcast environment to try it.
- **Review comments on the test:** no `g_test*`, plain functions with the macros from
  `test-helpers.h`; `pthread_mutex*` instead of GMutex (the project's style); name it
  `representation_test.c` like the other tests.
- **Done (2026-12-19):** rebased on `3499c5d` (one conflict, the sorted includes in
  `main.c`). The test rewritten as asked, its fake HTTP server now on POSIX sockets and a
  pthread instead of GIO, and added to upstream's `TESTS` (our own `TESTS =` had been
  overridden by upstream's, so the test silently didn't run). Folded into the first
  commit, since the PR is a draft. `make check` 13/13 at every commit; the PR branch
  alone checked by hand with a fake server that offers another file.
- **Setup description:** drafted for the user to post (two parts: a fake HTTP server
  without Snapcast, checked by hand; two rooms with the dms fork and `snapsrc`).
- **Open:** the async question waits for the real review.

### Issue #301: "snapcast in DLNA/Upnp-av" (2026-11-28, open)

<https://github.com/hzeller/gmrender-resurrect/issues/301>

- **Asked:** the same question as for dms.
- **State:** open, no answer yet.
- **Next:** the relay is no longer offered (frozen, 2026-12-12). Snapcast sessions
  behind an extension interface, like dms's representations (PR #205): being planned
  (2026-12-12).

### PR #302: "GetMediaInfo: answer PlayMedium with PlaybackStorageMedium" (2026-12-12, merged 2026-12-13)

<https://github.com/hzeller/gmrender-resurrect/pull/302>, branch `aanno/playmedium`
(commit `bcd0b62`, one line in `src/upnp_transport.c`), on upstream's `master`
`8a99c64`. Opened by the user on 2026-12-12; **merged** by the maintainer on
2026-12-13 (merge commit `ba841b0` in upstream's `master`, not in a release yet;
seen 2026-12-29). Our branches are based on a `master` that has it, so the fork no
longer carries the fix as a commit of its own.

- **The bug:** `get_media_info()` appends `TRANSPORT_VAR_REC_MEDIA`
  (`PossibleRecordStorageMedia`, `NOT_IMPLEMENTED`) as `PlayMedium`, although the
  action's argument table (and so the SCPD) relates `PlayMedium` to
  `PlaybackStorageMedium`. In upstream since 2013 (`97b749d`). Found while adding the
  `X-SNAPCAST-SESSION` value on `aanno/fixes` (`f2a0433` is the same fix there).
- **Tested:** built on upstream's `master`; `GetMediaInfo` answers `<PlayMedium>UNKNOWN`
  instead of `NOT_IMPLEMENTED`.
- **The description suggested** (the user opened the PR with it or an edit of it):

  > **GetMediaInfo: answer PlayMedium with PlaybackStorageMedium**
  >
  > `get_media_info()` returns `PossibleRecordStorageMedia` (`NOT_IMPLEMENTED`) as
  > `PlayMedium`. The action's argument table already relates `PlayMedium` to
  > `PlaybackStorageMedium` (`TRANSPORT_VAR_PLAY_MEDIUM`), as the AVTransport spec
  > does; this one-line change answers with that variable (`UNKNOWN` by default).
  >
  > Found while working on a control point that reads `PlayMedium`. Tested with a
  > `GetMediaInfo` request before and after.

### PR #297: "Fix for #296" (2026-10-22, closed 2026-11-04, not merged)

<https://github.com/hzeller/gmrender-resurrect/pull/297>, branch `aanno/issue-296`.

- **What:** gmrender didn't compile on Fedora 45 (GCC 16, a newer libupnp: issue
  #296). The PR adds an autoconf test for the `const`-ness of libupnp's event
  argument, and updates autoconf.
- **Outcome:** hzeller fixed it in #298 with a narrower `#if UPNP_VERSION …` instead.
  The user confirmed that #298 works ("a matter of taste"), and the PR was closed.
  Issue #296 is still open, although #298 fixed it.

## rupnp (`jakobhellermann/rupnp`)

Our fork: `aanno/rupnp` (the submodule `rupnp/`, branch `aanno/fixes`), the base of
`dlna-relay` (`docs/dlna/dlna-relay.md`). Upstream's last commit is from 2025-06-30.

### Issue #20: "I've got some patches" (2026-12-05, open)

<https://github.com/jakobhellermann/rupnp/issues/20>

- **Asked:** whether real PRs are welcome for the fork's commits (one fix per commit,
  linked; much of the code written with Claude Code, said openly). The commits: GENA
  subscriptions served by hyper's HTTP/1 server and NOTIFY checked by UDA 1.1,
  `subscribe_events` (SID, SEQ, renewal while polled), `action_with_args` (escaped
  values), and the device's `UPnPError` for a failed action.
- **State:** open, no answer yet (2026-12-12).
- **Next:** wait; the relay keeps using the fork meanwhile.

## pwvucontrol (`saivert/pwvucontrol`)

### Issue #125: the Playback tab shows "Default" for a stream on another output (2026-11-30, open)

<https://github.com/saivert/pwvucontrol/issues/125>

- **What:** a stream that asked for a specific sink is listed as "Default (…)",
  although it plays there. Found in DLNA test 13 (`docs/dlna/dlna-tests.md`).
- **State:** open, no answer yet.
