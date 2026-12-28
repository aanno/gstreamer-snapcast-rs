# dlna-relay: DLNA renderers that follow a master renderer

`dlna-relay` makes several DLNA/UPnP AV renderers play the same music. You play on one
renderer with any control point (BubbleUPnP, yaacc, …); that renderer is the
**master**, and the relay gives the same item, Play, Pause, Stop and Seek to the
others, the **followers**.

- **Works with renderers as they are:** it is a control point of its own, next to them.
  It plays nothing, needs no GStreamer and no Snapcast, and no configuration beyond
  naming the master.
- **Rooms come and go:** renderers switched on later, restarted or moved to another
  port are found again; a late room joins at the master's position.
- **Polite:** a room you control directly leaves the group, and rejoins when it is
  idle again.
- **With Snapcast sessions** (this project's dms and gmrender forks), the rooms play
  exactly in sync, and Pause and Seek stay with the session.

**Who needs it:** anyone with several DLNA renderers who wants them to play together.
How it works inside, and how it compares with gmrender's own relay:
[docs/dlna/dlna-relay.md](../../docs/dlna/dlna-relay.md). DLNA with this project in general:
[README-dlna.md](../../README-dlna.md).


## Install

- From a release tarball (`make dist`): `./install.sh` puts `dlna-relay` into
  `~/.local/bin` (`sudo ./install.sh --system`: `/usr/local/bin`).
- From the source tree: `make install` (with the plugins and the daemon), or just
  `cargo build --release -p dlna-relay` (`target/release/dlna-relay`).
- For the DLNA test setup the same: `make install` (since 2026-12-13 `make dlna-build`
  builds only the forks dms and gmrender; `make check-installed` says whether the
  `dlna-relay` on PATH is up to date).

## Commands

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

## Options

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

## What to expect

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

## With Snapcast sessions

With dms (`-snapcastStream`) and gmrender (`--snapcast-sessions`) from this project's
forks, every room plays the same Snapcast session for a track: the rooms are in sync to
a few milliseconds, and the master's Pause and Seek reach every room through the
session. The relay then hands on only the tracks and Play; it sends a follower in the
master's session no Pause and no Seek (also no late-join Seek: a late joiner is in sync
at once). A follower without sessions in the same group still gets Pause and Seek.
Setup: `dlna/dms/README-snapcast.md`, `dlna/gmrender-resurrect/README-snapcast.md`.

## As a service

`make install` and the tarball's `install.sh` install the systemd user unit template
`dlna-relay@.service` (`scripts/`), not enabled. The instance name is the master; it
runs `dlna-relay run <master> --all`:

```sh
systemctl --user daemon-reload
systemctl --user enable --now "dlna-relay@$(systemd-escape 'room 1')"
journalctl --user -u 'dlna-relay@*' -f
```

Other followers or options: `systemctl --user edit "dlna-relay@$(systemd-escape 'room 1')"`,
with an empty `ExecStart=` and then your own, e.g.
`ExecStart=%h/.local/bin/dlna-relay run "%I" --follower "room 2"` (the unit's comments
have the details). A master that isn't there is waited for 60 s; then the relay exits
and systemd starts it again 10 s later.

## Reading the log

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

## Limits and troubleshooting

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
