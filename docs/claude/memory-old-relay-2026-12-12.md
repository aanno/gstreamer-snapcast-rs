# The standalone DLNA relay: development notes, archive 2026-12-05 to 2026-12-12

**Archive, frozen.** This is `docs/dlna/dlna-relay.md` as it stood on 2026-12-12, after host
test 30 and the decision of step 4 (the user, 2026-12-12: the standalone relay is the
way, from proof of concept to tool; the gmrender relay is frozen on its branch
`aanno/relay`). It keeps the development history: why a master, the inference risk and
its measurements, the library search (`rupnp` and its fork, the XSD and SOAP generators
tried), steps 1–3, rediscovery, Snapcast sessions (options A–D) and host test 30 with
its four fixes. What is current (usage, how it works, the comparison with the gmrender
relay) is in [docs/dlna/dlna-relay.md](../dlna/dlna-relay.md); where the two disagree,
`dlna-relay.md` wins. The project's state and plan are in [memory.md](memory.md).

---

## A standalone DLNA relay in Rust (PoC, started 2026-12-05)

A UPnP control point, not a renderer: it watches one renderer (the **master**) and
drives others (the **followers**) to play the same thing. Any renderer can be the master:
a TV, a DLNA speaker, BubbleUPnP's local renderer, an unchanged gmrender. This is option 4
of `dlna/gmrender-resurrect/README-relay.md` (branch `aanno/relay`), "A standalone relay".

**Status:** a proof of concept, to decide later whether this is the way to go (the user,
2026-12-05). The gmrender relay (`--relay`, exact, because it sees the commands) stays;
the two don't exclude each other.

**State (2026-12-12):** steps 1–3 of the [plan](#plan) are built. `dlna-relay run` follows
a master by gmrender's relay rules (late join, realignment, busy rooms, the mark, two
relays) and survives a restarted master, follower or relay (devcontainer e2e). Host
test 29 passed for steps 1 and 2. Rediscovery is built (2026-12-12): followers and a
master found later or at a new address, `--all`. With Snapcast sessions (2026-12-12): a
follower in the master's session gets no Pause and no Seek (the gmrender fork reports
`PlaybackStorageMedium` `X-SNAPCAST-SESSION`; see the end). Host test 30 passed
(2026-12-12, `docs/testing-host.md`; four fixes, see the end), except A12 (a master that
isn't gmrender, deferred). **Next:** decide step 4.

## Why

A relay for every renderer, not only for gmrender. Nothing to upstream into a renderer, no
renderer changes. We already know what the rules have to do: the gmrender relay has them,
with 24 unit tests and host tests 26 and 28 behind it.

## Why a master, and why the relay isn't it (2026-12-12)

In gmrender's relay (`--relay`) the relay **is** the master: the control point plays on
that gmrender, and the same process passes what it is told on to the others. It sees the
commands, so it needs no inference. This relay is a different design: **a control point
next to the renderers**, not a renderer. It doesn't appear in the control point's list;
the user picks a real renderer there, and that renderer is the master.

Why a master at all:
1. **The control point talks to exactly one renderer.** UPnP AV has no groups: BubbleUPnP
   and the like pick one renderer and send it SOAP commands. Whatever the relay does, one
   device receives the user's commands. That device is the master.
2. **The relay can't intercept those commands.** They go from the control point straight
   to the renderer over HTTP; the relay is not on that path. It can only read what the
   master reports afterwards (events and the position), hence the inference.
3. **One source, one direction.** Commands go from the master to the followers, never
   back. A room that is controlled directly (own music, own Stop) leaves the group rather
   than steering the others (gmrender's busy-room rules). Without one source, two rooms
   changed at the same time would contradict each other, and a relay that mirrored every
   change both ways would echo its own commands.
4. **A reference for the position.** Late join and realignment need a clock to align to:
   the master's `RelTime`. Followers are aligned to it, not to each other.
5. **The master plays too.** It is one of the rooms, with its own sound, volume and queue
   as the control point shows them.

Why the relay isn't the renderer the control point sees (a "group renderer" that plays
nothing itself and fans out to all rooms):
- It would have to be a complete MediaRenderer (AVTransport, RenderingControl,
  ConnectionManager, GENA `LastChange`, position reporting) and pass every control point's
  quirks. That is gmrender's work again, without the sound.
- Its position and state would still come from one real renderer: a hidden master.
- **The goal is any renderer as the master** (above, "Why"), unchanged: a TV, a DLNA
  speaker, BubbleUPnP's local renderer. Where commands should be seen, not deduced, the
  gmrender relay already does that, and the fallback is a master interface (below).
- The same reasoning rejected gmrender with `snapsink` as a "virtual renderer"
  (`docs/dlna.md`, principle 1): it works around DLNA instead of using it.

## The biggest risk: inference

The relay doesn't see the commands a control point sends the master, only what the master
reports afterwards:
- **Events** (GENA, `LastChange` of AVTransport): `TransportState`, `AVTransportURI` and
  its metadata, `NextAVTransportURI`, `CurrentTrackURI`. Every UPnP AV renderer must event
  these, at most one `LastChange` per 0.2 s.
- **Polling:** the position isn't evented (by the spec), so `GetPositionInfo`, e.g. once a
  second while the master plays.

Seen versus deduced:

| What the master did | How the relay learns it | Certainty |
|---|---|---|
| a new item | `AVTransportURI` changes | seen |
| a next item (gapless) | `NextAVTransportURI`, then `CurrentTrackURI` | seen |
| Play, Pause | `TransportState` | seen, but after the fact |
| **Stop** | `STOPPED`, and the position wasn't near the end | deduced (the end of a track also shows `STOPPED`) |
| **Seek** | the position jumped further than the time that passed | deduced, up to one poll interval late; a short seek looks like jitter |
| **Play on the same item after Stop** | only `PLAYING` | deduced from the relay's memory |

**The delicate items are Seek, Stop and Play at the same time** (the user, 2026-12-05):
where the master's report is late, ambiguous or merged (Stop then Play of the same item in
one event window). So the PoC measures before it relays (step 1).

**Fallback if inference isn't good enough** (the user, 2026-12-05): an interface to the
master renderer, so that a master that knows the relay tells it what it was told. For
example, the master events the command it carried out (a vendor state variable in
`LastChange`), or the relay subscribes to a hook in the renderer. gmrender's relay hook
(`output.h`) is where that would start. Not built; only if step 1 shows the need.

## Not a goal: the relay inside the Snapcast daemon

`README-relay.md` (language section) lists "a path into the daemon" as an advantage of
Rust: groups from Snapweb, and no inference with a session as the master. **The user
disagrees (2026-12-05):** that helps only with Snapcast sessions, and the relay is meant for
all renderers. With a Snapcast session, Pause and Seek go through the session anyway. The
relay stays a standalone program. Whether it shares code with the daemon later is open.

## Library: `rupnp`, forked where needed

A search (2026-12-05) of crates.io and the web:

| Crate | What | Verdict |
|---|---|---|
| [`rupnp`](https://github.com/jakobhellermann/rupnp) 3.0.0 | SSDP discovery (`ssdp-client`), device descriptions, SOAP actions, GENA subscriptions (feature `subscribe`); hyper 1, roxmltree, tokio; MIT/Apache-2.0; about 90,000 recent downloads | **the base** |
| [`switchy_upnp`](https://docs.rs/switchy_upnp) 0.5 (MoosicBox) | AVTransport and RenderingControl on top of `rupnp`; MPL-2.0 | brings MoosicBox's framework (`switchy_async`, `moosicbox_assert`); read for ideas, don't depend on it |
| [`upnp-rs`](https://docs.rs/upnp-rs) 0.2 | GENA eventing, control not done; last release 2022 | no |
| `upnp-client` 0.1 | a client on hyper 0.14, surf, xml-rs | old stack, no |
| `upnpav2`, `cotton-ssdp`, `igd*` | device side, SSDP only, router port mapping | not a control point |
| [`lexinda/rupnp`](https://github.com/lexinda/rupnp) (a fork, 27 commits, Oct 2026, docs in Chinese) | a casting application on top of `rupnp`: AVTransport and DIDL modules, a `CastGroup` (one URL to several devices, no sync rules), MP4/MP3 tools around ffmpeg, `anyhow`, HTTP timeouts, relative service URLs resolved against the base URL, `subscribe_with_callback` (an explicit callback address) and a callback address chosen by subnet | not a base (far from upstream, an application more than a library); read for ideas, e.g. the base-URL fix and timeouts |
| [`ssdp-client`](https://github.com/jakobhellermann/ssdp-client) 2.1 (same author, `rupnp`'s discovery) | M-SEARCH only, despite its description: no listener for `ssdp:alive` / `ssdp:byebye`; binds to the interface of the route to 8.8.8.8, so it searches only the default route's network; checks for 2024 bytes read with a 2048-byte buffer | enough for the PoC (search again periodically). Later candidates for a fork: listening to alive/byebye (would show a renderer restart at once, the case of host test 28), searching on every interface |

So there's no real alternative to `rupnp`, as expected. Our workspace already has its
stack (hyper 1, if-addrs 0.13). Upstream is small but takes outside pull requests (#10,
#12–#15 merged; last commit 2025-06-30); its `master` equals 3.0.0 in `service.rs`.

**`rupnp`'s subscriptions don't hold up for a relay** (read in 3.0.0's `service.rs`):
1. **The callback address:** `get_local_addr()` takes the first private IPv4 address of
   any interface. On a host with Podman, Docker, libvirt or a VPN that is often an address
   the renderer can't reach, so no event ever arrives. The right one is the local address
   of the route to the device.
2. **One listener per subscription,** on a new port each. Fine for one master; a relay with
   several groups needs one listener, routed by callback path or `SID`.
3. **The NOTIFY parsing reads lines** until `</e:propertyset>`, skips the HTTP headers and
   ignores `Content-Length`. XML that doesn't start at the beginning of a line, or ends
   without a line break, is lost or hangs the connection. `SID` and `SEQ` aren't checked,
   so a lost event goes unnoticed.
4. **Connections are served one after another,** and a renderer that keeps one open blocks
   all later events.
5. **No renewal of its own:** the example renews after each event, so a quiet master's
   subscription expires (typically after 300 s or 1800 s).
6. **No `LastChange` parsing:** the event value is escaped XML of its own, left to the
   user (that is fine for a general library; the relay parses it).

**The approach (the user, 2026-12-05): fork `rupnp`, fix it there, offer the fixes
upstream**, as with snapcast-rs: a submodule `rupnp/` (fork `aanno/rupnp`, branch
`aanno/fixes`), each fix a small PR candidate with tests, its own commits, then a pointer
bump here. Candidates, in order: 1 (callback address from the route), 3 (parse NOTIFY as
HTTP, with `SID`/`SEQ`), 4 (concurrent connections), 5 (a renewal helper), 2 (one shared
listener). lexinda's fork solved 1 by subnet, and only 1.

**Fork state** (submodule `rupnp/`, branch `aanno/fixes` on upstream `main` 3.0.0,
`98204f1`; MSRV 1.75, edition 2018, conventional commits; excluded from our workspace):
- 3 and 4 done (2026-12-05, `f120a51`): every connection served by hyper's HTTP/1
  server, all at once inside the stream (no spawned tasks); NOTIFY checked as UDA 1.1
  4.3.2 (405/400/412, no event); 1 MiB body limit; `subscribe`'s item type unchanged.
  Six tests with raw requests (one-line XML without a line break, chunked, two events
  on one connection, an idle connection beside another, refused requests, broken XML);
  all six fail on the old code.
- Added (2026-12-05, `be7c97b`): `subscribe_events`, an `Event` with `sid`, `seq`
  (gaps show lost events) and `variables`; `subscribe` maps to the variables.
- 5 done (2026-12-05, `4d4565e`): `subscribe_events` renews by itself while polled, at
  half the granted timeout (`TIMEOUT` header, at least 1 s, bounded by 10 s, beside
  the connections); a failed renewal is an error in the stream and ends renewing.
  `subscribe` unchanged. Tests against a fake device (initial event end to end, two
  renewals in 2.5 s for a granted 2 s, 412, `TIMEOUT` forms); five runs green.
- 6 done (2026-12-05, `209d38b`): `action_with_args(url, action, [(name, value)…])`,
  values escaped with quick-xml 0.39 (the newest series within MSRV 1.75), names
  checked as plain XML names. Three tests (escaping read back by an XML parser).
- 7 done (2026-12-05, `c431cbb`): a failed action returns the device's `UPnPError`
  (e.g. 701) instead of `HttpErrorCode(500)`; the fault body used to be discarded.
  Three tests against a fake device.
- Left: 2 (one shared listener), only for a relay with several masters. The user's
  limit (2026-12-05): if `rupnp` shows more severe problems, stop and consider Go
  (`goupnp`) instead.
- 1 done (2026-12-05, `8cfe603`): `utils::local_addr_for(url)`, the source address of
  the route (a connected UDP socket, no packet sent); IPv6 too; falls back to the old
  choice. Three loopback tests. clippy warnings unchanged (upstream's own). The relay's own code doesn't wait for upstream: it uses the fork, like the
engine uses the snapcast-rs fork.

## Libraries before parsers of our own (the user, 2026-12-05)

Hand-written parsers are error-prone: use a library wherever one fits. HTTP: hyper
(the fork's NOTIFY fix replaced a line reader). XML (`LastChange`, DIDL-Lite, SOAP
responses): roxmltree, already in `rupnp`; escaping: a library (e.g. `quick-xml`).
**No SOAP library:** none is alive in Rust (`savon` 0.2, 2020, generates clients
from WSDL, which UPnP doesn't have), and UPnP's SOAP is one fixed envelope that
`rupnp` already builds and parses with roxmltree; its weak spot is the unescaped
argument string (candidate 6 above).

### Generators tried (2026-12-05)

The user prefers a parser generator to hand parsing, so both Rust XSD generators were
tried on the UPnP Forum's schemas (`avt-event-v2.xsd` for `LastChange`,
`didl-lite-v2.xsd`; www.upnp.org/schemas/av/, imports fetched and made local):

- **[zeep](https://github.com/mibes404/zeep)** (XSD/WSDL → `yaserde` structs and a
  `reqwest` SOAP client; MIT; not on crates.io): **unusable here.** Its SOAP client
  needs a WSDL, which UPnP doesn't have. From the XSDs it drops what matters: the event
  root and `InstanceID` come out empty (an unbounded `xsd:choice` and `xsd:group` are
  lost); DIDL-Lite's `ItemType` gets the same field twice (doesn't compile), groups
  become elements, and the Dublin Core prefix becomes `11`.
- **[xsd-parser](https://github.com/Bergmann89/xsd-parser) 1.8** (quick-xml
  code, groups, choices, unions; active): **works, with workarounds.** For
  `avt-event-v2.xsd` it needs:
  - the whitespace in multi-line `memberTypes` normalised (an xsd-parser bug: XSD lists
    may be separated by any whitespace; an upstream report candidate);
  - one module per namespace (`USE_MODULES`) and a naming that keeps separators and
    spells `+` (`string.len.0` vs `string.len.0_`, `DVD-R` vs `DVD+R`).
  Then about 8,500 lines are generated and compile, and they read gmrender's events:
  `TransportState` (including a vendor value outside the enumeration),
  `AVTransportURI`, `CurrentTrackDuration`; a vendor element is skipped.
  **But three findings speak against it for events:**
  1. **The official schema is incomplete:** `avt-event-v2.xsd` has a type for
     `AVTransportURIMetaData` but no element in `InstanceID`'s group, so the parser
     drops the item's metadata silently, the field the relay needs most (the item
     mark). We'd maintain patched copies of the schemas.
  2. **Silent loss:** with unknown elements skipped (needed for real renderers), a
     renderer that uses another namespace (`…/AVT_RCS`, seen in the wild) yields an
     empty event, without an error.
  3. **Round trips:** the relay passes the master's DIDL-Lite on and only adds its
     mark; typed structs would drop whatever the schema doesn't know.

- **[rsoap](https://github.com/ouertani/rsoap) 0.4.1** (a SOAP client: `SoapClient`
  on reqwest/rustls, typed requests and responses with serde/quick-xml, from a WSDL by
  a derive macro or written by hand; MIT; 2026-10, about 100 recent downloads): tried
  with `GetPositionInfo` and `GetSystemUpdateID` written by hand, offline and live
  against dms. **Unusable for UPnP as it is:**
  1. **It can't read UPnP responses.** It finds the body by searching the text for
     `<soap:Body>`, `<env:Body>` or `<Body>`; UPnP stacks write `<s:Body>` (the UPnP
     spec's own examples; libupnp; dms too, tested live: `200 OK`, then "could not find
     Body tag in SOAP envelope"). A hand-written string parser, the kind the user wants
     to avoid; `is_soap_fault` likewise searches for strings.
  2. **Its request isn't UPnP's:** every SOAP 1.1 envelope carries a WS-Addressing
     `<Action soap:mustUnderstand="true">` header and lacks UDA's required
     `s:encodingStyle`. dms ignores the header; a strict stack must refuse it
     (`mustUnderstand`), libupnp untested (the host's gmrender build doesn't run in the
     container: libupnp 22 vs 17).
  3. **A second HTTP stack** (reqwest, rustls, anyhow, tokio `full` by default) beside
     `rupnp`'s hyper; its README states Rust 1.95+, above our MSRV 1.94.1.
  What it does well: request arguments are serialised by serde/quick-xml, so they
  are escaped, which is `rupnp`'s weak spot (candidate 6). That idea, not the crate,
  is worth taking: candidate 6 could serialise the arguments with quick-xml too.

  Considered (the user, 2026-12-05): namespace support for rsoap (a prefix is only a
  name for the namespace URI, so `s:Body` = `soap:Body`; a namespace-aware reader,
  quick-xml's `NsReader`, would fix point 1 in about 50 lines). Not pursued: points
  2 and 3 would remain, and `rupnp` already matches response elements by local name
  with roxmltree.

**Decided (the user, 2026-12-05): roxmltree.** Read `LastChange` with **roxmltree** (the XML parser, a library):
every child of `InstanceID` becomes name → `val`, whatever the namespace and whether a
schema knows it. That is a tree walk of a few lines, not a parser of our own, and it
is the tolerance real renderers need. DIDL-Lite likewise: read the few fields needed
(title, `res`, the mark) with roxmltree, and insert the mark with `quick-xml`'s
reader/writer, which keeps everything else as it is. xsd-parser stays an option for a
strictly defined format of our own later.

## Plan

1. **Observe and measure** (`dlna-relay observe <master>`): discover, subscribe, poll,
   print every event and every deduced command with timestamps; no followers yet. A pure,
   unit-tested inference module (events and position samples in, commands out). On the
   host, against several masters, driven by `scripts/upnp-ctl.sh` (so we know what was
   sent): gmrender, BubbleUPnP's local renderer, a TV or speaker if there is one.
   Measures: event delay after the command; Seek found or not, by jump size; Stop versus
   end of track; Stop and Play in quick succession.
2. **Follow, simply:** `dlna-relay run --master A --follower B …`: the deduced commands to
   the followers (SetAVTransportURI, Play, Pause, Stop, Seek). Host test with two rooms.
3. **The rules from gmrender:** port `upnp_relay.c`'s rules and its 24 tests (late join,
   adopt, realign when more than 2 s off, the item mark, the same item under another host,
   two relays). From host test 29 (2026-12-11):
   - **rediscovery** from time to time: a follower that is gone, new or back again
     (back: late join); a restarted master is subscribed to again instead of ending
     the relay;
   - **realign after Pause and Play:** a follower came out about a second off (likely
     the sinks); realign when more than 2 s off. Under a second, a relay over UPnP
     can't see it (whole seconds): Snapcast sessions;
   - **no Seek to an idle follower:** today the wait for its media blocks its queue
     for 5 s.

   **Built (2026-12-11)**, see "Step 3: built"; rediscovery built 2026-12-12 (see
   "Rediscovery: built").
4. **Decide** with the numbers from step 1 and the host tests: this relay, the gmrender
   relay, or both; and whether a master interface (above) is needed.

**Where:** a GStreamer-free crate `crates/dlna-relay` in this workspace (a library and a
binary), without `gst-snapcast-engine`: it needs no Snapcast at all. Its tests run in
`make check` (the inference and parsing without a network).

## Step 1: built (2026-12-05)

`crates/dlna-relay` (commit `fb2086d`):
- `dlna-relay list` lists the renderers that answer within `--search-secs` (default 3),
  with their UDN and description URL.
- `dlna-relay observe <renderer> [--poll-ms N] [--seek-threshold-ms N]
  [--end-margin-ms N] [-v]`: the renderer is given by friendly name, UDN (or a unique part
  of it), or URL. The observer:
  - subscribes to AVTransport (300 s; the rupnp fork renews it);
  - polls `GetPositionInfo` while the renderer is `PLAYING` or `PAUSED_PLAYBACK`;
  - logs each event, the deduced commands and, with `-v`, the position samples. Every
    line carries the seconds since start;
  - warns on a SEQ gap;
  - unsubscribes on Ctrl-C.

Modules:
- `time`: the `H+:MM:SS[.F|F0/F1]` format.
- `lastchange`: roxmltree, by local name.
- `infer`: pure; events and position samples in, commands out. About 13 unit tests.
- `master`: the network side. A position query runs beside the events, so events are
  timed when they arrive. A sample counts as taken at the middle of the round trip.

The deduced commands: `SetUri`, `SetNextUri`, `NextTrack`, `Play`, `Pause`, `Stop`,
`EndOfTrack`, and `Seek { to, jump_secs }`.

**Devcontainer e2e against gmrender** (`aanno/fixes`, built out of tree; dms served the
media; commands sent with curl):

| What was sent | What the observer reported |
|---|---|
| SetAVTransportURI, Play, Pause, Stop | the event came about 26–56 ms after the command (curl's overhead included); the command was right |
| Seek, 2 s and more, forward and back | `Seek`, at the next position poll (0.5–0.8 s late with `--poll-ms 1000`) |
| the track played to its end | `EndOfTrack`, not `Stop` |

Two findings changed the inference:
- **gmrender reports `RelTime` in whole seconds.** With a 1 s threshold, a 2 s seek could
  look like jitter, so the default seek threshold is 1.5 s. Shorter seeks are not
  found; that is a known limit of inference.
- **At the end of a track, gmrender clears `AVTransportURI` in the same event as
  `STOPPED`.** The URI reset dropped the last position sample, and the end of the track
  showed as `Stop`. Now "near the end" is computed before the event is applied.

Not measured yet: Stop and Play in quick succession; other masters (BubbleUPnP's local
renderer, a TV or speaker); event delay on the host's network. These are the next part
of step 1, on the host (host test 29).

## Step 2: built (2026-12-05)

`dlna-relay run <master> --follower <renderer> [--follower …]` (commit `3a2dd1a`)
does what `observe` does and gives the commands to the followers (`follower.rs`):

| Deduced command | Sent to each follower |
|---|---|
| `SetUri` | `SetAVTransportURI` with the master's metadata |
| `SetNextUri` | `SetNextAVTransportURI` |
| `NextTrack` | nothing, if the follower took the next item; otherwise `SetAVTransportURI` and `Play` |
| `Play`, `Pause`, `Stop` | the same |
| `Seek { to }` | `Seek` (`REL_TIME`) to `to` plus the time since the sample, if the master plays |
| `EndOfTrack` | nothing: the follower's track ends by itself |

- **Queues:** every follower has a task and a queue of its own. A slow or absent
  follower holds up nobody else, and each follower gets its actions in order. A
  failed action is logged (with the UPnP error) and not repeated.
- **Seek waits for the media:** before a Seek, the follower is polled every 0.2 s
  until its position is past 0, for at most 5 s (since step 3 only for a follower that
  plays; an idle one gets no Seek). gmrender answers a Seek that comes
  before its pipeline has started with success, and doesn't seek
  (`output_gstreamer_seek` fails, and `seek()` in `upnp_transport.c` ignores it). The
  duration is no sign of a loaded item: gmrender keeps it after Stop.
- **Late start:** after a new item, the first position sample while the master plays
  aligns the followers. If the master is more than the seek threshold into the
  track, they get a Seek to its position. This covers a relay started while the
  master plays. Followers that drift, join later or are used on their own are step 3.
  (Replaced in step 3 by the followers' own checks.)

**Devcontainer e2e** (two gmrenders built out of tree, with `fakesink sync=true`; dms;
the commands sent to the master with `scripts/upnp-ctl.sh`; positions compared with
`GetPositionInfo` after each step):
- new item and Play, Pause, Play, Seek to 20 s, Stop, Play after Stop: the follower
  did each, and its position equalled the master's every time. Actions took 0–6 ms
  on the follower.
- **Late start:** the master played at 16 s, and the follower was stopped. The relay
  sent `SetAVTransportURI`, `Play`, and 1.4 s later (when the follower's position had
  moved) `Seek 0:00:17.429`. Four seconds later: master 22 s, follower 21 s. Before
  the wait, the Seek came 1 ms after Play and was lost (follower at 5 s).

Precision: gmrender reports whole seconds, so "equal" means within a second. An
alignment is off by up to that much plus the follower's start, which no event
shows. A sync test by ear is in host test 29 (`docs/testing-host.md`), together with
the step-1 measurements left over.

**Host test 29** (2026-12-11, results in `docs/testing-host.md`): steps 1 and 2 work on
the host with BubbleUPnP, and with `unke` (gmrender on another machine) as the master
and both rooms following. Commands reach the followers 1–54 ms after the master's
event; forward Seeks of 49 s and more are found at the next poll. Out of step after Pause and
Play (about a second, likely the sinks), restarted followers ignored until the next
item, and a Seek blocking an idle follower's queue go to step 3 (above). Open: a
master that isn't gmrender.

## Step 3: built (2026-12-11)

Commits `566cb5d` (the follower rules), `7ba5057` (the master's resubscription),
`fb825d5` (the mark, the same item, adopt, two relays). 51 unit tests, 23 of them the
rules against a fake renderer (17 ported from gmrender's `test_relay.c`, 6 new).

### The rules

As in gmrender's relay (`upnp_relay.h`, branch `aanno/relay`), with the changes marked
**new**:

- **Join idle rooms, don't take over busy ones.** A follower gets the master's item only
  if it is idle (`STOPPED`, `NO_MEDIA_PRESENT`) or still plays what it was sent. One that
  plays its own music keeps it, and leaves the group until it is idle again.
- **Only followers in the group get Play, Pause, Stop and Seek.** **New:** before each
  of them the follower is asked what it plays. If its own control point has given it
  something else since the last check, it leaves the group and gets nothing (e2e: the
  master's Stop used to stop a follower's own music).
- **Late join.** A follower that is idle while the master plays gets the master's item
  (and next item), Play, and, once it really plays (its position is past 0, at most
  5 s), a Seek to the master's position. This covers a relay started while the master
  plays, a follower that comes online, and one whose own music ended.
- **A restarted follower** (**new**): one in the group that has no item any more joins
  anew at once. Until now it counted as stopped by its own control point and waited for
  the master's next item (test 28's step 6 with this relay). One that fails 3 calls in a
  row is forgotten, and joins anew when it answers again.
- **Its own Stop sticks** until the master's next item: idle at two checks in a row while
  the master plays (once could be the end of the track). **New:** also when the master
  pauses before a check saw it. An idle follower at the master's Pause was stopped by
  its own control point, and leaves at once; the master's Play would have started it
  again (e2e). **Not across a restart:** an idle follower out of the group with no item
  at all was restarted (gmrender keeps its item after a Stop and has none after a
  restart), and joins at once (host test 30, B6: restarted between two checks, so it
  never counted as gone).
- **Realign:** a follower in the group that plays the master's item more than 2 s off
  the master's position gets a Seek to it, checked after 1 s and sent once more if it
  didn't take. At most twice per item (a stream that can't seek isn't sent a Seek every
  few seconds).
- **No Seek to an idle follower** (**new**, host test 29); a Seek to a playing one waits
  until it plays.
- **The same item under another host** counts as the same (scheme, port and path, read
  with `http::Uri`): a follower given the master's item by another control point under
  dms's IPv6 address stays in the group (host test 27).
- **The mark:** every item the relay sends carries `<desc id="relay"
  nameSpace="urn:gstreamer-snapcast-rs:dlna-relay">` with **the master's UDN** (a relay
  is known by its master), inserted with quick-xml, read with roxmltree (`item.rs`).
  Renderers keep the metadata and hand it back (`GetMediaInfo`). Only items with
  metadata can be marked (BubbleUPnP sends it; `upnp-ctl.sh` doesn't).
- **A restarted relay** takes back a follower that plays a marked item: at the master's
  next item, or at once if the master plays. **New:** one that plays the master's item
  is adopted without being sent anything. The master's first event repeats its item and
  Play, and the item sent again started the follower over (e2e). Another relay's marked
  music is a busy room.
- **Two relays:** a gmrender with `--relay` says so in its device description
  (`<gmr:relay>`, read with rupnp's extra properties). As the master it is refused (its
  followers would get every command twice); as a follower it is left out (it would pass
  the commands on); `list` shows it.

**Not ported:** gmrender's `controls_are_shared()` (Pause and Seek not forwarded during a
Snapcast session): the standalone relay doesn't know whether a session plays. See "Open".

### The master

- **Its state for the followers:** after every event and position sample the master
  publishes its item, next item, whether it plays, and its last position sample on a
  `watch` channel; a follower reads the position extrapolated to now. Commands are
  queued before the state that shows them, and a check with commands queued does
  nothing (else a late join would repeat them). This replaces step 2's one-off
  alignment.
- **Subscribed again** (every 5 s until it works) when a renewal fails, the event stream
  ends, or the master answers again after it didn't. A restarted master forgets the
  subscription and sends nothing, and the renewal would only fail minutes later. So the
  master is also asked for its position every 5 s while it neither plays nor pauses.
- **A restarted master** has no item: the first event of the new subscription then starts
  the inference afresh, no Stop is deduced, and **the followers play on** until the
  master is told something (as with gmrender's relay). The first answer after the master
  was gone isn't a position sample (against the old state it looked like a seek to 0;
  e2e).

### Structure

- `renderer.rs`: the trait `Renderer` (transport state and item, position, an action),
  `UpnpRenderer` over rupnp. Tests use a fake renderer on tokio's paused clock: a test
  runs in no time and in a fixed order.
- `follower.rs`: a task per follower with a queue; it handles the master's commands, and
  checks the follower every 5 s when idle (2 s after an item or Play).
- `item.rs`: `same_item`, `mark`, `marked_by`.
- `master.rs`: the subscription, the polling, the inference, and the master's state.
- Since rediscovery (below): `discovery.rs` (the search task, UDN → LOCATION) and
  `group.rs` (`Selection`: who is master and who follows; `Group`: the follower tasks by
  UDN).

### Devcontainer e2e (2026-12-11)

Setup: dms and two gmrenders (`e2e master`, `e2e follower`, `aanno/relay` built out of
tree in a scratch directory, `fakesink sync=true`), a 10-minute FLAC; the commands sent
with `scripts/upnp-ctl.sh`; positions read with its `pos`.

| Case | Result |
|---|---|
| Relay started while the master plays at 2:00, follower stopped | joined, realigned about 3 s later: master 2:07, follower 2:06 |
| Follower moved 69 s off by hand | realigned within 5 s: both 2:28. A third drift on the same item stays (at most twice per item) |
| Follower's gmrender restarted | `has no item any more: it joins anew`, item, Play, Seek after 1.6 s: both 2:59 |
| Follower stopped by hand, then the master seeks, pauses, plays | no Seek, no wait, nothing sent; its Stop sticks |
| Follower given its own file by hand; the master stops, plays, pauses, plays | `leaves the group: it plays something of its own`, nothing sent; when its own music stopped: joined at the master's position (0:17 / 0:16) |
| Master's gmrender restarted while playing | `the master answers again; subscribing again`, `the master has forgotten its item (restarted?): the followers play on`; the follower played on; the master's next item reached it |
| Relay restarted while both play | `plays the master's item: in the group again`, nothing sent but the master's Play: 0:57 / 0:56 |
| A gmrender with `--relay` (`--relay-to` a name that doesn't exist) | `list`: `(relays itself: gmrender --relay)`; as master: refused; as follower: left out |

Not tested end to end: the mark (the test commands carry no metadata; unit-tested); a
failed renewal (the restarted master covers the same path).

### Open

1. **Rediscovery: built (2026-12-12)**, see "Rediscovery: built" above. Passed on the
   host (host test 30).
2. **Snapcast sessions: built (2026-12-12)**, see "Snapcast sessions" below. Passed on
   the host (host test 30, part B).
3. **Host test 30: passed (2026-12-12), except A12** (a master that isn't gmrender,
   deferred: none at hand). It covered step 3 on the host (late join, own music, own Stop, a restarted
   follower, master and relay; drift after Pause and Play), rediscovery (a follower
   switched on later, restarts on another port, `--all`), Snapcast sessions (gmrender
   from `aanno/fixes` with `fe29a9e`: Seek and Pause once, a late join without Seek, a
   follower without sessions), and a master that isn't gmrender (test 29's step 7).
4. **Limits:** a late join without a session plays about a second of the track's start
   before its Seek (host test 30, A5; fix 2 below, not built); rooms in sync only within about a second (whole-second positions, the
   renderers' start; a drift under 2 s isn't corrected); two `dlna-relay`s on the same
   master aren't detected (same mark, no announcement); two renderers with the same UDN
   (a misconfiguration) make the relay switch between their addresses at every search.
5. **Deferred (step 3's small items):** rupnp's fix 2 (one shared listener; the relay
   holds one subscription), gapless playback on the host (BubbleUPnP doesn't send
   `SetNextAVTransportURI`), a service unit and `make install` (after the decision, step
   4).

## Rediscovery: built (2026-12-12)

Decided with the user on 2026-12-12; commits `f3025c4` (the discovery task), `da100d6`
(followers found later or at a new address), `b3ba12a` (the master at a new address),
`0c8d417` (the master waited for at the start), `ea97506` (`--all`, `--except`). 60 unit
tests.

Before, the relay looked for renderers once, at its start; a known follower that
restarted on the same address was handled, a new one or one on a new address was not. A
restart often comes back on a new port (libupnp takes the next free one from 49152).

- **Search again periodically** (`discovery.rs`, M-SEARCH): every 60 s while everything
  wanted is there, every 5 s while something is missing (a named follower not found yet,
  one forgotten after 3 failures, a master that doesn't answer), and always with
  `--all`, since any new renderer is wanted (`99c7dd2`; host test 30, run 2: a room
  switched on later was found only after 52 s). **No
  `ssdp:alive`/`byebye` listener** (no fork of `ssdp-client`): failures plus the 5 s
  search find a restart about as fast.
- **Renderers are known by UDN**, not by address (`group.rs`, `Selection`). A search
  answer is matched by USN and LOCATION; a description is read only for an unknown UDN or
  a new LOCATION (so the 5 s search stays cheap; `ssdp-client` directly, since rupnp's
  `discover` reads every description). A name binds the first renderer that fits it; from
  then on the renderer is known by its UDN, also under a new name. A part of a UDN as a
  name must be 8 characters at least (shorter ones matched by accident).
- **New addresses go to the running tasks:** a follower's task gets the new renderer,
  forgets its state and joins late (`Msg::Moved`); the master is subscribed to at the new
  address (the resubscribe path).
- **A renderer that is gone keeps its task**, still checked every 5 s (quiet in the log
  after 3 failures). Checked less often, one restarted on the same address would wait for
  that, since the search reports only changes.
- **`--all`** as gmrender's `--relay`: every renderer but the master and those that relay
  themselves, also those found later; `--except <renderer>` leaves one out. In addition to
  `--follower`.
- **At the start, missing renderers are waited for:** followers as long as the relay
  runs; the master for 60 s (the calm search interval), then an error. Errors that can't
  wait stay: a name given twice (master, follower, excepted), a master that relays itself.

### Devcontainer e2e (2026-12-12)

Same setup as step 3's (dms, gmrender `aanno/relay` built out of tree, `fakesink
sync=true`, `scripts/upnp-ctl.sh`):

| Case | Result |
|---|---|
| Relay started while the master plays, follower not running | `not found yet: it follows once it answers`; follower started at :08, found and joined at :11 (`following`, item, Play, Seek): 0:34 / 0:33 |
| Follower restarted on another port (49601 → 49611) | forgotten after 3 failures (10 s), found at the new address 0.1 s later, joined anew: 1:05 / 1:04 |
| Master restarted on another port (49600 → 49610) | found 1 s after its first failed query, `subscribing there`; `forgotten its item: the followers play on`; its next item, Play and Seek reached the follower |
| Relay started before the master | `not found yet: waiting for it up to 60s`; master started 12 s later, found 4 s after that |
| Master that never comes | error after 60 s |
| `--all --except "e2e skip"`, a third renderer started later | the third joined at the master's position (2:44 / 2:44); `e2e skip` stayed stopped |

With `--all`, the test played a silent file: the container shares the LAN, and `--all`
would drive any renderer on it.

## Snapcast sessions (2026-12-12)

Host test 29 ran without sessions (the rooms were on the gmrender branch `aanno/relay`).
With sessions, the master's Pause and Seek already reach the followers through the
session; gmrender's relay then doesn't forward them (`controls_are_shared()`). This relay
didn't know about sessions.

Setup: the daemon and `gst-snapcast-session` (`target/debug`), dms with
`-snapcastStream`, two gmrenders from `aanno/fixes` (built out of tree from `git archive`,
`ENABLE_ACTION_LOGGING`, `--snapcast-sessions`, `fakesink sync=true`), `dlna-relay run`.

| Case | Result |
|---|---|
| The master gets an item and Play; the relay gives them to the follower | **passed:** both in one session (`dms-88c73ca581f6`), both at 0:10 |
| Pause, then Play on the master | **harmless:** the session paused the follower 6 ms before the relay's Pause arrived; gmrender then sent no second session command |
| Seek on the master to 3:00 | **a feedback loop:** the relay forwarded the Seek, the follower sent the session a second `setPosition`. Each one costs about 2 s of the session's position (after `setPosition(X)`, the master reports X-1 a second later), so the relay deduced a Seek back by 2 s and forwarded that, once a second, without end: 3:00, 2:59, … 2:52 until the relay was stopped. The session then played on |
| Relay started while the master plays a session | harmless: the master's state came as item and Play, the follower joined the running session in step, no Seek |
| The follower restarts during a session (late join) | **the same loop:** the late join's Seek (to 4:13) moved the session for both, then one `setPosition` a second, back to 4:01 |

So, while the master and a follower play the same session, the relay must send that
follower **no Seek** (neither the master's, nor a late join's, nor a realignment's), and
need not send Pause. Play, Stop and the items are fine (a Play to a room that already plays
sends the session a harmless `play`).

**How does the relay learn that a room plays a session?** gmrender shows nothing over
UPnP: the URI stays the `http://` item, and `controls_are_shared()` is internal. Options:

- **A. A vendor value in gmrender's `PlaybackStorageMedium`** (in `GetMediaInfo` as
  `PlayMedium`, and evented in `LastChange`): for example `X-SNAPCAST-SESSION` while it
  plays a session, `NETWORK` otherwise (today `NOT_IMPLEMENTED`). The AVTransport spec
  allows vendor-defined values there; control points show or ignore it. The relay already
  reads `GetMediaInfo` from followers and `LastChange` from the master. It is known per
  room, so a mixed setup (a follower without sessions, test 28 step 8) still gets Pause
  and Seek. A small change in gmrender's PoC session code; only our gmrender plays
  sessions anyway.
- **B. A relay option** (`--sessions`): the user says that the rooms play sessions, and
  the relay forwards no Pause or Seek at all. No gmrender change, but wrong for a follower
  without sessions, and for items from a server without them.
- **C. Ask the Snapcast server** (JSON-RPC `Server.GetStatus` on the control port):
  which clients play which stream. No gmrender change, but it ties the relay to Snapcast,
  and renderers would have to be matched to Snapcast clients by name.
- **D. A capability in the device description** (like `<gmr:relay>`): says only that a
  renderer *can* play sessions, not that it plays one (the server may offer none).

Recommendation: A. **Decided (the user, 2026-12-12): A.**

### Built (2026-12-12)

- **gmrender** (`aanno/fixes`): `f2a0433` (an upstream bug: `GetMediaInfo` answered
  `PlayMedium` with `PossibleRecordStorageMedia`; prepared for upstream on the branch
  `aanno/playmedium`, `docs/upstream-prs.md`), `fe29a9e` (`PlaybackStorageMedium` is
  `X-SNAPCAST-SESSION` while `controls_are_shared()`, else `UNKNOWN`, set with every
  transport state change, so it comes in `LastChange` with the state).
- **dlna-relay** `bc26b30`: `Transport::shared` (the follower's `PlayMedium`) and
  `MasterView::shared` (the master's evented `PlaybackStorageMedium`). A follower in the
  group for which both are true gets neither the master's Pause and Seek, nor a late
  join's Seek, nor a realignment. Play, Stop and the items as before. 63 unit tests (4
  new).
- The extension is listed with the project's others in `docs/dlna/dlna-snapcast-protocol.md`,
  "Extensions to UPnP AV".

Devcontainer e2e with the new gmrender (same setup):

| Case | Result |
|---|---|
| Seek on the master to 5:00 | `in the master's session: it got it from there`; the session got one `setPosition`; both 5:06 |
| Pause, Play on the master | the follower got Play only; the session one `pause`, one `play` |
| The follower restarts (late join) | item and Play, `in the master's session: no Seek`; both 5:32 |
| The follower without `--snapcast-sessions` (plays the file) | late join with Seek, then the master's Seek, Pause and Play: 7:05 / 7:04 |

## Host test 30 (2026-12-12)

Spec and results: `docs/testing-host.md`, test 30. Run 1, part A: A1–A7 passed, A8 to
redo (BubbleUPnP sent Stop, then Play and Pause 17 ms apart, by itself, after room 1's
restart; the relay passed them on as it should).

- **Fix 1, built (`7cf9839`):** after each late join or realignment, the follower was
  1–2 s behind the master (whole-second readings), never ahead. Two causes add up:
  gmrender cuts `RelTime` to whole seconds, so the relay's estimate of the master is
  about 0.5 s low, and a renderer needs a moment after a Seek before it plays again. A
  follower is now sent `WHOLE_SECONDS_BIAS` (0.5 s, only for a master that reports whole
  seconds) plus `SEEK_LEAD` (0.5 s) ahead (`MasterView::seek_target_at`). Forwarded
  master Seeks are unchanged (no measurements; test 29 had two rooms end a track 61 ms
  apart after two of them). Devcontainer (`fakesink`): rejoins read equal or 1 s ahead,
  before 1 s behind; the host's sinks restart more slowly.
- **Fix 2, recorded, not built:** a late join without a session plays the start of the
  track for about a second (A5: item and Play at 11:12:30.33, the Seek at 11:12:31.80),
  because the relay waits until the follower plays (gmrender loses an earlier Seek). A
  fix: mute the follower (RenderingControl `SetMute`) from Play until the Seek took,
  unless it was muted already. Not now (the user, 2026-12-12): with sessions a late join
  gets no Seek, so there is nothing to hide; and the mute shows in control points and
  pavucontrol, touches the one volume per room, and would stay on if the relay died in
  between.

Run 2, part A: A1–A10 passed (A4, A8, A9 as designed; the spec now says so), A12
deferred (no master other than gmrender at hand). **A11's repeat of A7 failed:** with
`--all` nothing counted as missing, so a room switched on later waited for the 60 s
search, and by then BubbleUPnP had paused the master (Play, Pause, Pause by itself on
the new item). **Fix 3, built (`99c7dd2`):** with `--all` the relay searches every 5 s
all the time. Redone on the host: room 2 joined within seconds.

Run 1, part B (with sessions): B1–B6 passed. **After B6, room 2 didn't rejoin:**
yaacc stopped it (13:47:36 local), the relay let it go (its own Stop sticks), and its
restart with sessions took 2.4 s, between two checks, so it never counted as gone. The
new process, idle and without an item, still counted as stopped by its own control
point. **Fix 4, built:** an idle follower out of the group without any item has
restarted; its own Stop no longer holds, and it joins at once.

Run 2, part B: B1–B7 passed (fix 4 confirmed). After the master's restart BubbleUPnP
went on with the next track by itself, and after the master moved to another port it
lost control of it, while the relay found the new address within 10 s: both are
BubbleUPnP's. Part B shows the relay with sessions as designed: one session per track
in both rooms, the master's Pause and Seek only through the session.
