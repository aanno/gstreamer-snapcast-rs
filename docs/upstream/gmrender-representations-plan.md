# Plan: gmrender's Snapcast support upstream, the way of dms's representations

Status (2026-12-12): **PR A posted** as draft PR #303 (gmrender fork branch
`aanno/representation`, `bb94882`); PR text in `docs/upstream/gmrender-pr-representations.md`.
Decided (the user, 2026-12-12): section 2's option 1, no registry and no `--enable-*`
options (section 3), at least for now. **B started 2026-12-13:** step 1 in `snapsrc`;
B's gmrender side goes to the fork branch `aanno/snapcast-on-representation`
(decisions: `docs/claude/memory.md`, 2026-12-13). Agreed (the user, 2026-12-12):
- **A, then B.** First a general "representations" feature in gmrender, the renderer's
  side of dms PR #205, without a Snapcast word (A). Then move the session control from
  gmrender into `snapsrc`, behind standard GStreamer mechanisms, so that upstream
  gmrender needs no Snapcast module at all (B). The `struct transport_extension` of
  `dlna/gmrender-resurrect/README-snapcast.md` ("Before a pull request upstream", C)
  is dropped in favour of B.
- **Post A soon**, to learn how upstream reacts, also while #301 and #302 are open.
- Decided: option 1 of section 2; no registry, no `--enable-*` (section 3).

## What B really defines: GStreamer conventions for multiroom sources

Added 2026-12-12 (the user): **B isn't "gmrender's Snapcast code moved into `snapsrc`".
It defines GStreamer conventions between a multiroom source element and the player
that uses it** (state changes and seeks that act on the group, position queries,
`request-state`, a `transport-controls` message, a `renderer-identity` context, tags, a
redirect, the volume). Snapcast (`snapsrc`) is the first source, gmrender the first
player; other systems could follow them. The conventions, what happens without each
of them, and the design: `docs/snapsrc-session-control.md`. Later a protocol document
of its own.

## 1. What the fork has, sorted by where it should go

`aanno/fixes` on the gmrender fork: 24 commits, about 1,640 lines on upstream's
`master` `8a99c64` (2026-12-12), most of it in `output_gstreamer.c` (874 lines).

| Part | Today (fork) | Where it goes |
|---|---|---|
| The negotiation: `Accept` on `HEAD`/`GET` of an `http://` item, the answer's URI played instead, 15 s timeouts, fallback to the media | `snapcast_session.c` (`snapcast_session_resolve()`), called from `output.c` for `SetAVTransportURI` and `SetNextAVTransportURI`; `--snapcast-sessions` | **A:** gmrender's core, general ("representations") |
| Advertising the transports as `http-get` MIME types in `GetProtocolInfo` | `--snapcast-formats` | **A**, or dropped (to decide in A: is it needed once the negotiation runs?) |
| Pause, Seek, position and duration from the session | `output_gstreamer.c` (`session_command`, `get_position`) | **B:** `snapsrc` (a state change or a seek event becomes the session command; queries answered from the session) |
| Pause or resume elsewhere shown in UPnP (`PLAY_PAUSED`, `PLAY_RESUMED`) | `output.h`, `upnp_transport.c` | **B:** gmrender reacts to GStreamer's `request-state` message, which `snapsrc` posts: general |
| One volume per room (sink volume ↔ server volume) | `output_gstreamer.c` (about 300 lines) | **B:** `snapsrc`; gmrender shows playbin's `notify::volume`/`mute` in RenderingControl: general |
| A room moved to another session shows the new item | `output_uri_cb_t`, `session_moved()` | **B:** open, see 4.3 |
| The room's name and UUID for its Snapcast client | `snapcast_session_set_room()`, `source-setup` | **B:** open, see 4.3 |
| Pause and Seek shared (`controls_are_shared()`), `PlaybackStorageMedium` = `X-SNAPCAST-SESSION` | `output_module.h`, `upnp_transport.c` | **B:** open, see 4.3 |
| `GetMediaInfo` `PlayMedium` fix | `f2a0433` | upstream already: PR #302 |
| `--gstout-pipewire-titles` stopgap | `output_gstreamer.c` | never upstream; dropped once PipeWire's tags patch is released |

## 2. Which representations gmrender asks for (decision open)

The protocol (`docs/dlna/dlna-snapcast-protocol.md`, section 2) has the renderer name the
transports it can play in `Accept`; the server answers with one of them as
`Content-Type` and a URI in the body, or with the media. Three questions for gmrender:

1. **Which MIME types go into `Accept`?**
2. **How does gmrender know it can play the answer?**
3. **What is general about it, for upstream?**

### Option 1: named by the user

`--representation audio/x-snapcast-tcp` (repeatable, with an optional `;q=`). The
answer is played if its `Content-Type` is one that was asked for and its body is a URI
whose scheme a GStreamer source handles (`gst_uri_protocol_is_supported(GST_URI_SRC,
scheme)`); otherwise the media.

- **For:** symmetric to dms (`Server.Representations` is keyed by MIME type); no
  Snapcast knowledge in gmrender; nothing to maintain; the same option serves any
  other "the server knows a better URI for this item" (an RTSP or SRT stream, a
  multicast RTP group, an HLS playlist of a live source).
- **Against:** the user must know the MIME type; a type asked for that gmrender then
  can't play is found out only at the first answer, and the `GET` may already have
  opened something on the server (a dms session lingers for 60 s). gmrender can't check
  at startup, because a MIME type says nothing about the URI scheme that will come back.

### Option 2: derived from the installed GStreamer sources

What the fork does: for each transport in a built-in table (`audio/x-snapcast-tcp` ↔
`snapcast-tcp`), ask only if a GStreamer source handles the scheme.

- **For:** no configuration; never asks for what it can't play.
- **Against:** the table is Snapcast's convention inside gmrender's core. A general rule
  instead (`audio/x-<scheme>` for every scheme a source handles) would invent a MIME
  naming convention and ask every server for dozens of types (`rtsp`, `srt`, `udp`, …)
  on every track. GStreamer has no API by which an element declares a MIME type for its
  URIs.

### Option 3: both

Option 1's mechanism, plus a check at startup for the types gmrender knows: a short
table of MIME type → expected scheme (`audio/x-snapcast-tcp` → `snapcast-tcp`), used
only to warn ("asked for audio/x-snapcast-tcp, but no GStreamer source plays
snapcast-tcp://") and to drop the type. Unknown types are asked for as given.

- **For:** general, and safe for the case we know.
- **Against:** still a (tiny, optional) Snapcast entry in the core.

**Recommendation: option 1 for PR A**, with the scheme check at answer time and a
fallback to the media. Option 3's warning can follow in the Snapcast part (B), where it
belongs. The fork's `--snapcast-sessions` becomes `--representation
audio/x-snapcast-tcp` (the fork may keep `--snapcast-sessions` as a shorthand).

Details that are the same in every option (from the fork, already tested on the host):
`HEAD` first, then `GET` only if the `HEAD` answered with a type asked for (a server
that doesn't know the feature costs one small request per track); 15 s timeouts;
`AVTransportURI` keeps the control point's URL; `http://` only (`https://` later); off
unless a type is configured.

**One change from the fork:** the next item (`SetNextAVTransportURI`) is resolved when
it is set, as today in `output.c`, never in playbin's `about-to-finish` callback (a
network request there would delay the gapless switch). That is how the fork does it
already; it stays.

## 3. Compile-time plugins, as rmpd does them (evaluated)

**rmpd** (a Rust MPD server, <https://github.com/M0Rf30/rmpd>,
`docs/PLUGIN_ARCHITECTURE.md`): every plugin category (outputs, sources, input schemes,
integrations, …) is a trait plus a static name → factory registry. Cargo features
decide what is compiled in, the config file chooses at runtime by name, and there is
deliberately no dynamic loading ("Rust has no stable ABI, and MPD itself links all
plugins statically").

**gmrender has the same pattern already, for its outputs:** `struct output_module` (a
table of function pointers) in `output_module.h`, a static `modules[]` in `output.c`
gated by `#ifdef HAVE_GST` (from `configure`), chosen at runtime with `--output`. So a
compile-time plugin interface would look familiar to upstream.

What it would mean here: `struct representation_module { name; accept types; check;
resolve; }`, a static registry gated by `configure` options (`--enable-snapcast`), and
`--representation <name>` at runtime.

| | A registry of representation modules | One general mechanism (section 2, option 1) |
|---|---|---|
| Snapcast in upstream's tree | a module (small after B: an `Accept` type and a scheme check) | none |
| Upstream's review | a new interface with one user, or with a Snapcast module they may not want | one feature, one option |
| A second kind of representation | a second module | nothing to write: another `--representation` |
| Fits gmrender | yes, like `output_module` | yes |
| `configure` | `--enable-snapcast`, `--enable-representation` | no option needed: off at runtime by default; GIO is part of GLib, which gmrender already needs |

**The pattern pays off when the modules differ in code**, as rmpd's outputs or
gmrender's output modules do. With B, the Snapcast-specific code moves into `snapsrc`,
and what is left per representation is a MIME type and a URI scheme: data, not code.
Without B (option C), a Snapcast module with session control would be exactly such a
plugin, and the registry would be the right shape.

**Recommendation: no registry in PR A.** Keep the negotiation in a file of its own
(`src/representation.c`) with a small internal struct per configured type, so a
registry can be added if a representation ever needs code of its own. Revisit at the
end of B, if something Snapcast-specific is left in gmrender that `snapsrc` can't take.

## 4. The steps

### 4.1 PR A: representations (gmrender)

**Built (2026-12-12, `bb94882`):** as below, with these details: an optional
`can_play_uri` in `struct output_module` (the GStreamer output:
`gst_uri_protocol_is_supported()`), so the negotiation itself has no GStreamer in
it; GLib >= 2.66 (`GUri`) and GIO; docs in `INSTALL.md` and the manpage (upstream's
`README.md` has no option list); 11 `g_test` cases against a fake server on the
loopback (clean under ASan/UBSan); live in the devcontainer against dms with
sessions (the `snapcast-tcp://` URI played through `snapsrc`) and without (the
media). Not in A: the position in a session reads 0:00:00 (upstream gmrender asks
playbin; `snapsrc` doesn't answer position queries yet: B).

1. Branch `aanno/representation` in the gmrender fork, from upstream's `master`
   (`8a99c64`, or newer when we start).
2. `src/representation.{c,h}`: the negotiation, generalised from
   `snapcast_session.c` (about 200 lines there): the configured types and q values,
   `HEAD`/`GET` with GIO, the body's first line as a URI, the scheme check, timeouts,
   logging under its own category. Called from `output.c` as in the fork.
3. `main.c`: `--representation <mime-type>[;q=…]`, repeatable. `configure.ac`:
   `gio-2.0` (the fork's one-line change).
4. Upstream's style: tabs, `Log_*` categories, GPL-2.0-or-later headers in new files.
5. Documentation in upstream's files (`INSTALL.md` options, a short section in
   `README.md`): what a representation is, the protocol in four sentences, an example
   with a server that offers one. Snapcast may appear as the motivating example, as in
   dms's PR text, not in the code.
6. Tests: GLib's `g_test` for the parts without a network (parsing `Accept` entries and
   q values, choosing by `Content-Type`, reading the URI line), wired into `make check`
   (upstream has no tests; the fork's `aanno/relay` branch shows how). Plus a manual
   test: gmrender against dms `aanno/representation` with a fake representation, and
   against plain dms (no session: the media, one extra `HEAD`).
7. The PR text in `docs/upstream/gmrender-pr-representations.md` (as for dms); the user
   pushes and posts. Size: about 300 lines with tests.
8. Afterwards `aanno/fixes` uses it: `snapcast_session.c` shrinks to the
   Snapcast-specific rest, `--snapcast-sessions` becomes a shorthand.

### 4.2 B: session control into snapsrc (gstreamer-snapcast-rs first)

A design note first (`docs/snapsrc-session-control.md`), then one `snapsrc` change per
mechanism, each with tests in this repository, then the matching general gmrender PR:

| Mechanism | `snapsrc` (this repository) | gmrender (general, upstreamable) |
|---|---|---|
| Pause, Play | in a session, PLAYING → PAUSED sends `pause`, PAUSED → PLAYING sends `play` (a property switches it on) | nothing: it already sets the pipeline's state |
| Seek | a seek event becomes `setPosition` | nothing: it already sends a seek |
| Position, duration | answers position and duration queries from the session's properties | nothing: it already queries playbin |
| Paused or resumed elsewhere | posts `request-state` (PAUSED / PLAYING) | handles `GST_MESSAGE_REQUEST_STATE` and shows the new state in AVTransport (general: any element may ask) |
| Volume | one volume per room inside `snapsrc` (server ↔ sink stream volume) | shows playbin's volume/mute changes in RenderingControl (general: e.g. the desktop's mixer) |
| Shared controls | posts `transport-controls` (`shared`) | reports it (`PlaybackStorageMedium`) |
| Room name and UUID | asks for the `renderer-identity` context | answers `need-context` with its friendly name and UUID |
| A moved room | posts `GST_MESSAGE_REDIRECT` with the new item's URL | follows a redirect (general: any element may post one) |

The hard part, as README-snapcast.md warns: a state change of one room's pipeline must
mean "pause the session" only when the user paused this room, not when GStreamer
changes state for other reasons (preroll, a new track, buffering). The design note
must settle that before any code.

### 4.3 Decided for B (the user, 2026-12-12)

The three points that were open:
- **Shared controls:** the `transport-controls` element message (field `shared`),
  posted at READY → PAUSED and on every change, reset for every new URI; gmrender
  reports it as `PlaybackStorageMedium`.
- **The room's name and UUID:** the `renderer-identity` GstContext (fields `name`,
  `id`), asked for by `snapsrc` with `need-context`, answered by gmrender.
- **A moved room:** tags for the display (they work already); `GST_MESSAGE_REDIRECT`
  with the new item's URL, which gmrender follows.

Conventions 5, 6 and 8 of `docs/snapsrc-session-control.md`, which has the details
and the Pause detection (decided 2026-12-12: the pipeline's target state, a grace period as fallback).

### 4.4 Order and dependencies

1. Decide section 2 and 3 (the user): done.
2. PR A, posted soon (no dependency on B): draft PR #303.
3. B's design note, then `snapsrc` changes (here, independent of upstream).
4. gmrender PRs for B's general parts, one per mechanism, after A's outcome.
5. `aanno/fixes` follows each step, so the fork keeps working on the host.
