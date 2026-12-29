# Multiroom with DLNA/UPnP AV

Rooms that play in sync, controlled from the DLNA control points you already have
(BubbleUPnP, yaacc, …), without changes to them. Back to the overview:
[README.md](README.md).

Two ways, which combine:

- **Snapcast sessions:** a media server and renderers that know them play one item as
  a shared [Snapcast](https://github.com/badaix/snapcast) stream. The rooms are in sync
  to about a millisecond, and Pause, Seek and the end of the track act on all of them,
  whichever room's control point gave the command. Needs our media server and
  renderer forks.
- **`dlna-relay`:** you play on one renderer, the **master**, and any other DLNA
  renderers follow it: the same item, Play, Pause, Stop, Seek. It works with renderers
  as they are, needs no Snapcast and no configuration beyond naming the master. With
  Snapcast sessions on top, the followers are in sync to the sample.

## What works with what

| Role | App | With us | Upstream | How to get it |
|---|---|---|---|---|
| Media server | [dms](https://github.com/anacrolix/dms) | Snapcast sessions (our fork, `-snapcastStream`) | representations: PR [#205](https://github.com/anacrolix/dms/pull/205) open; Snapcast: issue [#199](https://github.com/anacrolix/dms/issues/199), maintainer open to it | build the fork: submodule `dlna/dms`, branch `aanno/snapcast-on-representation` |
| Media server | any other (rygel, …) | plain DLNA: fine as the source for `dlna-relay`; no sessions | | your distribution |
| Renderer | [gmrender-resurrect](https://github.com/hzeller/gmrender-resurrect) | Snapcast sessions (our fork, `--snapcast-sessions`), one volume per room | representations: draft PR [#303](https://github.com/hzeller/gmrender-resurrect/pull/303); issue [#301](https://github.com/hzeller/gmrender-resurrect/issues/301); PR [#302](https://github.com/hzeller/gmrender-resurrect/pull/302) (a fix, merged) | build the fork: submodule `dlna/gmrender-resurrect`, branch `aanno/snapcast-on-representation` |
| Renderer | any other | master or follower of `dlna-relay` (tested with gmrender as the master; others still to test) | | your distribution |
| Relay | `dlna-relay` | ours, shipped with this project | | `make install` or the tarball ([docs/install.md](docs/install.md)) |
| Control point | BubbleUPnP (Android) | works best: titles, volume, queue | | app store |
| Control point | yaacc (Android) | works (used in the relay tests) | | app store, F-Droid |
| Control point | tutonaut | plays, but no titles to the renderer and no volume | | |
| Control point | UpPlay | doesn't work with this setup | | |

Today the forks are built from the submodules; there are no packages. The state of
every upstream contribution: [docs/upstream-prs.md](docs/upstream-prs.md). What we found
in the control points: [docs/dlna/dlna-controllers.md](docs/dlna/dlna-controllers.md); other
implementations we looked at: [docs/dlna/dlna-implementations.md](docs/dlna/dlna-implementations.md).

## Quick start: Snapcast sessions

```sh
git clone --recurse-submodules git@github.com:aanno/gstreamer-snapcast-rs.git
cd gstreamer-snapcast-rs
make install              # the plugins, the shared server daemon, the session helper, dlna-relay
make dlna-build           # the forks dms and gmediarender into target/dlna/

# the media server
target/dlna/dms -path ~/Music -friendlyName "dms snapcast" \
    -snapcastStream 'snapcast-tcp://{host}:1704/{stream}?control=1705'
# one renderer per room (give each its own name and UUID)
target/dlna/gmediarender -f "room 1" -u 6a1c4e2f-5b3d-4c7a-9e10-2f8b6d4a1c01 \
    --snapcast-sessions --gstout-audiopipe 'pulsesink client-name="room 1"'
```

Both check at startup that Snapcast sessions can work (gmediarender: `snapsrc` is
installed; dms: it can start the daemon, or one runs) and otherwise exit with status
78; their example systemd units don't restart on it.
Then pick the server and a room in your control point and play. A second room that
plays the same item joins the session and is in sync. Options, logs and
troubleshooting: the forks' own READMEs, `dlna/dms/README-snapcast.md` and
`dlna/gmrender-resurrect/README-snapcast.md`. Several rooms on one machine (PipeWire):
[docs/pipewire.md](docs/pipewire.md), section 4. Snapweb (`make install`
installs it): `http://<the machine's address>:1780` shows the rooms, and a room moved
there follows ([firewall](docs/install.md#network-ports)). `dlna-relay` as a service:
[docs/install.md](docs/install.md#services).

## `dlna-relay`: every room plays what one room plays

Why it is worth having:

- **Any renderer, as it is:** TVs, speakers, gmrender, phones. The relay is a control
  point of its own; nothing to install on the renderers.
- **Zero configuration:** name the master, add `--all`, done. Renderers switched on
  later, restarted or moved to another port are found again; a late room joins at the
  master's position.
- **It respects your rooms:** a room you control directly leaves the group, and
  rejoins when it is idle again.
- **With Snapcast sessions,** the rooms are in sync to the sample, and Pause and Seek
  travel through the session.

```sh
dlna-relay list                                     # the renderers on the network
dlna-relay run "room 1" --all                       # every other renderer follows room 1
dlna-relay run "room 1" --all --except "kitchen tv" # all but one
```

An example systemd user unit comes with the tarball. Options, what to expect, the log
and troubleshooting: [crates/dlna-relay/README.md](crates/dlna-relay/README.md). How
it works, and how it compares with gmrender's own relay:
[docs/dlna/dlna-relay.md](docs/dlna/dlna-relay.md).

## For developers

A renderer that plays Snapcast sessions asks for the item's ordinary URL with
`Accept: audio/x-snapcast-tcp`; a media server that offers one answers with the
session's URI (`snapcast-tcp://host:1704/stream?control=1705`) instead of the media,
and anything else gets the media as before. So control points need no changes, and
servers and renderers without it keep working. The protocol is open (CC BY 4.0):
[docs/dlna/dlna-snapcast-protocol.md](docs/dlna/dlna-snapcast-protocol.md).

- **A media server** opens the session on the shared server daemon's socket; it needs
  no GStreamer (dms is Go): `dlna/dms/README-snapcast.md`,
  [crates/gst-snapcast-daemon](crates/gst-snapcast-daemon/README.md).
- **A renderer** with GStreamer plays the URI with `playbin` (`snapsrc`):
  [README-gstreamer.md](README-gstreamer.md), `dlna/gmrender-resurrect/README-snapcast.md`.
- **The building blocks,** and how to bring Snapcast to other protocols:
  [README-protocols.md](README-protocols.md).

Further reading: the design ([docs/dlna/dlna-design.md](docs/dlna/dlna-design.md)), the tests
([docs/dlna/dlna-tests.md](docs/dlna/dlna-tests.md)).
