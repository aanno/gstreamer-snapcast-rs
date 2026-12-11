# A standalone DLNA relay in Rust (PoC, started 2026-12-05)

A UPnP control point, not a renderer: it watches one renderer (the **master**) and
drives others (the **followers**) to play the same thing. Any renderer can be the master:
a TV, a DLNA speaker, BubbleUPnP's local renderer, an unchanged gmrender. This is option 4
of `dlna/gmrender-resurrect/README-relay.md` (branch `aanno/relay`), "A standalone relay".

**Status:** a proof of concept, to decide later whether this is the way to go (the user,
2026-12-05). The gmrender relay (`--relay`, exact, because it sees the commands) stays;
the two don't exclude each other.

## Why

A relay for every renderer, not only for gmrender. Nothing to upstream into a renderer, no
renderer changes. We already know what the rules have to do: the gmrender relay has them,
with 24 unit tests and host tests 26 and 28 behind it.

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
  until its position is past 0, for at most 5 s. gmrender answers a Seek that comes
  before its pipeline has started with success, and doesn't seek
  (`output_gstreamer_seek` fails, and `seek()` in `upnp_transport.c` ignores it). The
  duration is no sign of a loaded item: gmrender keeps it after Stop.
- **Late start:** after a new item, the first position sample while the master plays
  aligns the followers. If the master is more than the seek threshold into the
  track, they get a Seek to its position. This covers a relay started while the
  master plays. Followers that drift, join later or are used on their own are step 3.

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
