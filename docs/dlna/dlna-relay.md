# dlna-relay: DLNA renderers that follow a master renderer

`dlna-relay` makes several DLNA/UPnP AV renderers play the same music. You play on one
renderer with any control point (BubbleUPnP, yaacc, …); that renderer is the
**master**, and the relay gives the same item, Play, Pause, Stop and Seek to the
others, the **followers**. It is a control point of its own, next to the renderers:
it plays nothing, needs no GStreamer and no Snapcast, and works with renderers as they
are. With the Snapcast sessions of this project's gmrender and dms forks, the rooms
play exactly in sync.

**State (2026-12-12):** a tool, installed and shipped with the rest of the project.
Tested in the devcontainer and on the host (host tests 29 and 30, `docs/testing-host.md`)
with gmrender as the master; a master that isn't gmrender is still to test. The
development history (design reasons, measurements, the library search, steps 1–3, host
test 30's fixes) is in [memory-old-relay-2026-12-12.md](../claude/memory-old-relay-2026-12-12.md).

Contents: [1. Usage](#1-usage) · [2. How it works](#2-how-it-works) ·
[3. dlna-relay or gmrender's relay](#3-dlna-relay-or-gmrenders-relay)

## 1. Usage

Install, commands, options, what to expect, the systemd unit, the log and
troubleshooting: [crates/dlna-relay/README.md](../../crates/dlna-relay/README.md).

## 2. How it works

### Why a master, and why the relay isn't a renderer

- **A control point talks to one renderer.** UPnP AV has no groups; BubbleUPnP and the
  like send their commands to the renderer the user picked. That renderer is the master.
- **The relay can't intercept those commands** (they go straight from the control point
  to the renderer), so it reads what the master reports afterwards.
- **One source, one direction:** commands go from the master to the followers, never
  back. A room controlled directly leaves the group instead of steering the others;
  otherwise two rooms changed at once would contradict each other, and the relay would
  echo its own commands.
- **A reference clock:** late joins and realignments align to the master's position.
- **The master plays too:** it is one of the rooms.

A "group renderer" that the control point sees and that fans out to all rooms would have
to be a complete MediaRenderer (gmrender's work again, without the sound), would still
take its position from one real room, and couldn't make any existing renderer the
master. The full reasoning: the archive, "Why a master, and why the relay isn't it".

### The master: seen and deduced

The relay can't see the commands a control point sends the master; it reads what the
master reports afterwards:
- **Events** (GENA subscription to AVTransport, `LastChange`): the state, the item and
  its metadata, the next item, `PlaybackStorageMedium`. The subscription is renewed by
  itself and made again when it fails, the master restarts, or it moves to another
  address. While the master neither plays nor pauses, it is asked every 5 s whether it
  is still there.
- **Position** (`GetPositionInfo`, every `--poll-ms`): the position isn't evented.

| What the master did | How the relay learns it | |
|---|---|---|
| a new item, a next item | `AVTransportURI`, `NextAVTransportURI`, `CurrentTrackURI` | seen |
| Play, Pause | `TransportState` | seen |
| Stop vs end of track | `STOPPED`, and whether the position was within `--end-margin-ms` of the end | deduced |
| Seek | the position jumped more than `--seek-threshold-ms` beyond the time that passed | deduced, at the next poll |

The inference (`infer.rs`) is pure: events and position samples in, commands out,
unit-tested without a network. Host tests: commands reach the followers 1–54 ms after
the master's event; one Seek per seek, also for 2 s seeks back.

### The followers: the rules

Each follower has a task with a queue (`follower.rs`), so a slow or absent one holds up
nobody, and gets its actions in order. The rules are gmrender's relay's
(`upnp_relay.c` on `aanno/relay`), extended by the host tests:

- **Idle rooms only:** the master's item goes to a follower that is idle (`STOPPED`,
  `NO_MEDIA_PRESENT`) or plays what it was sent. Before each Play, Pause, Stop or Seek
  the follower is asked what it plays; if that is something of its own, it leaves the
  group and gets nothing.
- **Checks** every 5 s (2 s after an item or Play) while its queue is empty: busy with
  its own music → out; idle while the master plays → late join, unless stopped by its
  own control point (idle at two checks in a row, or at the master's Pause); without
  any item at all → it restarted, and joins.
- **Late join:** item (and next item), Play, wait until it really plays (its position
  moves, at most 5 s; gmrender loses an earlier Seek), then a Seek to the master's
  position extrapolated to now, plus 0.5 s for the renderer's restart after a Seek
  (`SEEK_LEAD`) and 0.5 s more for a master that reports whole seconds
  (`WHOLE_SECONDS_BIAS`).
- **Realign:** more than 2 s off the master → Seek, checked after 1 s, at most twice
  per item.
- **Failures:** 3 failed calls in a row and the follower is forgotten; it joins anew
  when it answers again.
- **The same item under another host** counts as the same (scheme, port and path), so
  a follower given the master's item by another control point under the server's IPv6
  address stays in the group.

### The mark, restarts and two relays

- **The mark:** every item the relay sends carries `<desc id="relay"
  nameSpace="urn:gstreamer-snapcast-rs:dlna-relay">` with the master's UDN in its
  DIDL-Lite metadata (inserted with quick-xml, read with roxmltree; `item.rs`).
  Renderers hand it back in `GetMediaInfo`.
- **A restarted relay** takes back followers that play its marked items, and adopts
  one that plays the master's item without sending it anything. Another relay's marked
  music is a busy room.
- **gmrender's `--relay`** announces itself in its device description (`<gmr:relay>`):
  refused as the master, left out as a follower.

### Rediscovery

`discovery.rs` searches (SSDP M-SEARCH) every 60 s, or every 5 s while a follower is
missing or the master doesn't answer, and always every 5 s with `--all`. Renderers are
known by UDN (`group.rs`); a description is read only for a new UDN or a new address. A
follower at a new address gets a fresh task state and joins late; the master is
subscribed to at its new address. There is no `ssdp:alive`/`byebye` listener: failed
calls plus the 5 s search find a restart about as fast.

### Snapcast sessions

The project's gmrender reports `PlaybackStorageMedium` = `X-SNAPCAST-SESSION` while it
plays a Snapcast session (`GetMediaInfo` `PlayMedium`, and evented with the state),
`UNKNOWN` otherwise. When both the master and a follower report it, the follower gets
no Pause, no Seek, no late-join Seek and no realignment: each would reach the session a
second time (a forwarded Seek moved the session back 2 s once a second, without end,
before this rule). This and the other extensions are listed in
`docs/dlna/dlna-snapcast-protocol.md`, "Sessions and relays".

### Code and libraries

| Module | What |
|---|---|
| `main.rs` | arguments, logging (`tracing`), the start: the first search, the master waited for |
| `master.rs` | the subscription, the position polls, the inference, the master's state on a `watch` channel, SIGTERM/Ctrl-C |
| `infer.rs`, `lastchange.rs`, `time.rs` | the deduction; `LastChange` read with roxmltree; UPnP time values |
| `follower.rs`, `renderer.rs` | the follower tasks and rules; the `Renderer` trait and its UPnP implementation |
| `group.rs`, `discovery.rs` | who is master and who follows, by UDN; the search task |
| `item.rs` | the same item, the mark |

- **`rupnp`**, forked as the submodule `rupnp/` (branch `aanno/fixes`): the event
  callback address from the route to the device, NOTIFY served by hyper and checked as
  UDA 1.1, subscriptions with SID/SEQ that renew themselves, escaped action arguments,
  the device's `UPnPError`. Offered upstream (`docs/upstream-prs.md`, rupnp #20).
- 65 unit tests in `make check`; the rules run against a fake renderer on tokio's
  paused clock, so they take no time and run in a fixed order.

## 3. dlna-relay or gmrender's relay

gmrender's relay (`--relay`, `--relay-to`, `--relay-except`; branch `aanno/relay` of
the gmrender fork, `README-relay.md` there) is the same rules inside a renderer: the
control point plays on that gmrender, and it passes on what it is told. **Decided (the
user, 2026-12-12): `dlna-relay` is the way; gmrender's relay is frozen on its branch**
(no upstream pull request for now).

| | `dlna-relay` | gmrender's relay (`aanno/relay`) |
|---|---|---|
| Master | any renderer: a TV, a speaker, BubbleUPnP's local renderer, an unchanged gmrender | only a gmrender with `--relay` |
| Followers | any renderer | any renderer |
| How it learns the commands | deduced from events and position | sees them: it is the renderer |
| Seeks | found if longer than 1.5 s, up to a poll interval late | every seek, exactly, at once |
| Stop vs end of track | deduced (a margin of 3 s before the end) | known |
| Late join without sessions | to the master's whole-second position, plus a lead | to the master's own position in milliseconds |
| With Snapcast sessions | in sync; learns the session from `PlaybackStorageMedium` | in sync; knows the session itself |
| Running it | a separate program (or a systemd user unit) | an option of the renderer; nothing extra |
| Language, size | Rust, about 4,000 lines with tests, 65 unit tests | C, about 2,140 lines with tests, 24 unit tests |
| Depends on | `rupnp` (our fork until upstream answers) | libupnp, inside gmrender; needs upstream to accept a large PR |
| Other relays | refuses a `--relay` master, leaves out `--relay` followers | two masters: the first stays master, the other follows |
| Rules fixed by the host tests | all (tests 29, 30) | up to test 28; later fixes not ported |

**Why `dlna-relay`:** one set of rules instead of two, any renderer as the master, no
dependency on a gmrender upstream PR, and with Snapcast sessions (the case this project
is about) inference's weak spots (short seeks, Stop vs Play) don't matter: Pause and
Seek go through the session. What gmrender's relay does better, exact commands, would
come to `dlna-relay` through a master interface (the master events what it was told) if
ever needed; tests 29 and 30 gave no case for it.
