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
test 30's fixes) is in [memory-old-relay-2026-12-12.md](claude/memory-old-relay-2026-12-12.md).

Contents: [1. Usage](#1-usage) · [2. How it works](#2-how-it-works) ·
[3. dlna-relay or gmrender's relay](#3-dlna-relay-or-gmrenders-relay)

## 1. Usage

### Install

- From a release tarball (`make dist`): `./install.sh` puts `dlna-relay` into
  `~/.local/bin` (`sudo ./install.sh --system`: `/usr/local/bin`).
- From the source tree: `make install` (with the plugins and the daemon), or just
  `cargo build --release -p dlna-relay` (`target/release/dlna-relay`).
- For the DLNA test setup: `make dlna-build` links it as `target/dlna/dlna-relay`.

### Commands

```sh
dlna-relay list                                     # the renderers on the network
dlna-relay observe "room 1"                         # watch a renderer, change nothing
dlna-relay run "room 1" --follower "room 2"         # room 2 follows room 1
dlna-relay run "room 1" --all                       # every other renderer follows
dlna-relay run "room 1" --all --except "kitchen tv" # all but one
```

- **`list`** shows every renderer that answers within `--search-secs`: its friendly
  name, UDN and description URL, and whether it relays itself (`gmrender --relay`).
- **`observe <master>`** subscribes to the renderer's events, polls its position, and
  logs each event and each command it deduces (`Play`, `Pause`, `Stop`, `EndOfTrack`,
  `Seek`, `SetUri`, …). Useful to see what the relay would pass on.
- **`run <master> …`** does the same and gives the commands to the followers. It runs
  until Ctrl-C or SIGTERM, and unsubscribes from the master before it ends.

**Naming a renderer** (`<master>`, `--follower`, `--except`): its friendly name (case
ignored), its UDN or a part of it (at least 8 characters), or its description URL
(`http://…/description.xml`, for a renderer that doesn't answer searches, e.g. on
another subnet). Once found, a renderer is known by its UDN, so it is followed also
after a restart on another port or under a new name. `dlna-relay list` shows the names.

### Options

| Option | Default | What |
|---|---|---|
| `--follower <renderer>` | | a follower; repeat for more |
| `--all` | | every renderer but the master follows, also those switched on later; renderers that relay themselves (`gmrender --relay`) are left out |
| `--except <renderer>` | | with `--all`: leave this one out; repeat for more |
| `--search-secs N` | 3 | how long `list` and each search wait for answers |
| `--poll-ms N` | 1000 | how often the master's position is asked for while it plays or pauses |
| `--seek-threshold-ms N` | 1500 | a position jump larger than this (beyond the time that passed) counts as a Seek |
| `--end-margin-ms N` | 3000 | `STOPPED` this close to the end of the track is the end of the track, not a Stop |
| `-v`, `--verbose` | | also log position samples and decisions (the relay's own debug log) |
| `--version`, `-h` | | |

Exit status: 0 after Ctrl-C or SIGTERM, 1 on an error (e.g. no master found within
60 s), 2 on wrong arguments.

### What to expect

- **Followers join idle rooms only.** A follower gets the master's music if it is
  stopped or still plays what the relay sent it. A room that plays something of its
  own keeps it and is left alone; when its music ends or is stopped, it joins.
- **A room you control directly leaves the group.** Give it another track, and it
  plays that. Stop it with its own control point, and it stays stopped until the
  master's next track (or until it is restarted).
- **Late join:** a follower that is switched on, restarted, or idle again while the
  master plays gets the master's item, Play, and a Seek to the master's position.
  Without a Snapcast session you hear the first second of the track before the Seek.
- **Drift:** a follower more than 2 s off the master is moved to the master's
  position, at most twice per track.
- **Renderers come and go:** the relay searches every 60 s, every 5 s while a follower
  is missing, and always every 5 s with `--all`. A follower that isn't there at the
  start follows once it answers. A master that isn't there yet is waited for up to 60 s.
- **A restarted master** has forgotten its track; the followers play on until the
  control point gives the master something new. Some control points do that by
  themselves (BubbleUPnP went on with the next track); after a restart on another
  port, BubbleUPnP lost the master until it was chosen again, while the relay found it
  within seconds.
- **The master is never one of the followers**, and a gmrender running `--relay` can't
  be the master (its followers would get every command twice).

### With Snapcast sessions

With dms (`-snapcastStream`) and gmrender (`--snapcast-sessions`) from this project's
forks, every room plays the same Snapcast session for a track: the rooms are in sync to
a few milliseconds, and the master's Pause and Seek reach every room through the
session. The relay then hands on only the tracks and Play; it sends a follower in the
master's session no Pause and no Seek (also no late-join Seek: a late joiner is in sync
at once). A follower without sessions in the same group still gets Pause and Seek.
Setup: `dlna/dms/README-snapcast.md`, `dlna/gmrender-resurrect/README-snapcast.md`.

### As a service

The tarball has an example systemd user unit, `dlna-relay.service`:

```sh
cp dlna-relay.service ~/.config/systemd/user/   # then set the master in ExecStart
systemctl --user daemon-reload
systemctl --user enable --now dlna-relay
journalctl --user -u dlna-relay -f
```

### Reading the log

| Log line | Meaning |
|---|---|
| `subscribed master=…` | the relay watches the master |
| `command: Seek { to: 277s, … }` | a command deduced from the master's events and position |
| `following follower=…` | a follower was found |
| `joins` / `idle while the master plays: it joins now` | a follower gets the master's item |
| `leaves the group: it plays something of its own` | its own control point gave it something else |
| `leaves the group: stopped by its own control point` | it stays stopped until the master's next item |
| `in the master's session: it got it from there` | Pause or Seek not sent: the session did it |
| `doesn't answer: it joins anew when it is back` | a follower is gone (3 failed calls) |
| `the master has forgotten its item (restarted?)` | the master restarted; the followers play on |
| `the master answers at a new address` | the master restarted on another port |

### Limits and troubleshooting

- **Without sessions, rooms are in sync to about a second:** renderers report their
  position in whole seconds, and drift under 2 s isn't corrected.
- **Seeks shorter than 1.5 s on the master aren't noticed** (`--seek-threshold-ms`).
- **Two `dlna-relay`s on the same master** aren't detected; run one.
- **Two renderers with the same UDN** (a misconfiguration, e.g. self-built gmrenders
  without `-u`) make the relay switch between them.
- **No events from the master** (`observe` shows `subscribed` and the first event, then
  only positions, or nothing): the relay receives events on a random TCP port; a
  firewall that blocks incoming connections stops them.
- **`--all` drives every renderer on the network**, TVs and speakers included; use
  `--except`, or name the followers.
- **A renderer isn't found:** check `dlna-relay list`; for one on another subnet, name
  it by its description URL.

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
`docs/dlna-snapcast-protocol.md`, "Sessions and relays".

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
