# Testing on the host (Fedora desktop)

The host is where the listening tests happen: real speakers, PipeWire, and possibly
receivers on other machines. Overview of all tests: [testing.md](testing.md).

## Setup

You need a Rust toolchain (>= 1.94.1; with rustup, `rust-toolchain.toml` is picked up)
and the GStreamer development packages:

```sh
# Fedora
sudo dnf install pkg-config gstreamer1-devel gstreamer1-plugins-base-devel \
    gstreamer1-plugins-good pipewire-gstreamer alsa-utils
# Debian/Ubuntu
sudo apt install pkg-config libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev \
    gstreamer1.0-tools gstreamer1.0-plugins-base gstreamer1.0-plugins-good gstreamer1.0-alsa
git submodule update --init --recursive
make doctor    # reports anything that is still missing
```

The C++ `snapserver`/`snapclient` are optional. They're used by `make test-interop`,
`make test-aloop` and some listening tests. Set `SNAPCLIENT=`/`SNAPSERVER=` to use
self-compiled binaries.

For `make test-aloop` (and for the devcontainer's sound), load the loopback card:

```sh
sudo modprobe snd-aloop
echo snd-aloop | sudo tee /etc/modules-load.d/snd-aloop.conf    # load it at boot
```

### Install

```sh
make install            # release build into ~/.local/share/gstreamer-1.0/plugins (no root)
make uninstall
make release && sudo make install-system    # or system-wide (GStreamer's own plugins dir)
sudo make uninstall-system
```

`make doctor` shows which `snapsink`/`snapsrc` files GStreamer actually loads.

`scripts/test-host.sh` runs all of the following (install, doctor, check, interop, aloop,
listen-all) and writes `*-host.log` files into the repo folder (git-ignored).

## Quick reference: sinks and the standard DLNA setup

The canonical forms, to copy. Background and alternatives: the sections below,
`docs/pipewire.md`, and `docs/dlna/dlna-tests.md`, test 13.

### Audio sinks for `snapsrc` (and gmrender)

| Sink | When | Default output | A given output |
|---|---|---|---|
| **`pulsesink`** (recommended on a PipeWire desktop, 2026-11-29) | always, through pipewire-pulse | `pulsesink client-name="room 1"` | `pulsesink device=<sink name> client-name="room 1"` |
| `pipewiresink` | PipeWire natively. No track titles (it ignores tags; gmrender: `--gstout-pipewire-titles`), no rate matching from `adjust-sink`, a lost link on a refused format change (`docs/pipewire.md`, section 2) | `pipewiresink client-name="room 1"` | `pipewiresink target-object=<sink name> client-name="room 1"` |
| `alsasink` through PipeWire's ALSA layer | next to everything else that plays | `alsasink` | — (PipeWire's routing decides) |
| `alsasink` directly on a card | past PipeWire; pause PipeWire first ("Switching between PipeWire and ALSA") | — | `alsasink device=plughw:1,0` |
| `alsasink` on the loopback card | the measuring tests only (`make test-aloop`) | — | `alsasink device=hw:Loopback,0,0` |

- **Sink names:** `pactl list short sinks` (2nd column) or `wpctl status -n`; both
  show the same names.
- **Once per desktop, for fixed outputs:** `wpctl settings --save
  node.stream.restore-target false` (`docs/pipewire.md`, section 4,
  explains both values). Otherwise an output once picked by hand beats
  the sink's `device`/`target-object`.
- **Where it really plays:** pavucontrol, `pactl list short sink-inputs` (2nd
  column), or `pw-link -l`. Not pwvucontrol (it shows such streams as "Default").
- **In `listen.sh`:** `SINK="<sink with properties>"`, e.g. `make listen-recv
  SINK="pulsesink device=<sink name>"`. The default is `pulsesink` if a PulseAudio
  server answers, else `autoaudiosink`.
- **In gmrender:** `--gstout-audiopipe '<sink with properties>'`.

### The standard DLNA test: dms and two rooms

The setup of DLNA test 13 (`docs/dlna/dlna-tests.md`, where each step is explained).
Four terminals in the repo root on the host; logs go to `target/dlna-logs/`.

```sh
# once, and after changes
make install                      # plugins, gst-snapcast-daemon, -session and dlna-relay into ~/.local
make dlna-build                   # the forks dms and gmrender into target/dlna; checks the installed ones
mkdir -p target/dlna-logs
pgrep -a gst-snapcast-da          # an old daemon? stop its senders, or pkill -x gst-snapcast-da

# terminal 0: the shared server daemon, with its log at hand
# (the same log file as a daemon started by dms: one place; copy it after the test)
gst-snapcast-daemon --grace-secs 86400 --stream-linger-secs 60 \
    --log "$XDG_RUNTIME_DIR/gst-snapcast/daemon.log"

# terminal 1: dms, the media server (MUSIC: the folder with your music)
MUSIC=~/Music
target/dlna/dms -path "$MUSIC" -friendlyName "dms snapcast PoC" \
    -snapcastStream 'snapcast-tcp://{host}:1704/{stream}?control=1705' \
    2>&1 | tee target/dlna-logs/dms.log

# terminals 2 and 3: the rooms, each with its own name, UUID, port and output
target/dlna/gmediarender -f "room 1" -u 6a1c4e2f-5b3d-4c7a-9e10-2f8b6d4a1c01 -p 49500 \
    --snapcast-sessions --logfile stdout \
    --gstout-audiopipe 'pulsesink device=<sink 1> client-name="room 1"' \
    2>&1 | tee target/dlna-logs/room1.log
target/dlna/gmediarender -f "room 2" -u 6a1c4e2f-5b3d-4c7a-9e10-2f8b6d4a1c02 -p 49501 \
    --snapcast-sessions --logfile stdout \
    --gstout-audiopipe 'pulsesink device=<sink 2> client-name="room 2"' \
    2>&1 | tee target/dlna-logs/room2.log
```

- **Two control points,** one per room (BubbleUPnP follows only one renderer):
  e.g. BubbleUPnP for room 1, a second BubbleUPnP or tutonaut for room 2. Both
  play **the same item from dms**, so both rooms join one session.
- **dms asks the daemon** for each session (since 2026-12-02), and the daemon runs
  the helper `gst-snapcast-session` from next to its own binary (`make install` puts
  both into `~/.local/bin`; so after a change, `make install` and restart the
  daemon). The helpers' lines are in `daemon.log`. (`-snapcastFeeder`, where dms ran
  the helper itself, as in host test 20, is gone since 2026-12-14: dms's branch
  `aanno/snapcast-on-representation` doesn't have it.)
- **Where `daemon.log` is:** always `$XDG_RUNTIME_DIR/gst-snapcast/daemon.log` (on
  Fedora `/run/user/<uid>/gst-snapcast/daemon.log`), whether terminal 0 or dms (or
  the first `snapsink`) started the daemon. After the test: `cp
  "$XDG_RUNTIME_DIR/gst-snapcast/daemon.log" target/dlna-logs/`. (Until
  2026-12-03 terminal 0 logged into `target/dlna-logs/daemon.log`, and copying the
  other file over it lost the run's log three times in host test 23.) `pgrep -a gst-snapcast-da` shows the
  running daemon's `--log` file. A newly started daemon overwrites that file, so
  copy it to `target/dlna-logs/` before starting the next one. Follow it with
  `tail -F <file>`. Never copy onto the log of a running daemon: the copy replaces
  its start, and the daemon goes on writing at its old offset, so the file gets a
  gap of NUL bytes (`file` says `data`; host test 23, 2026-12-03).
- **Checks:** the daemon's first line has `stream_linger=Some(60s)`; dms logs
  `snapcast session requested`; each room logs `Asking servers for Snapcast
  sessions` at startup (gmrender `aanno/fixes`; on `aanno/snapcast-on-representation`:
  `Asking media servers for representations: Accept: audio/x-snapcast-tcp`). Add `-I <interface>` to a room if it registers on the
  wrong network.
- **With `pipewiresink` instead:** `--gstout-audiopipe 'pipewiresink
  target-object=<sink 1> client-name="room 1"'`, plus `--gstout-pipewire-titles`
  for track titles (host test 16).
- **After a build in the devcontainer:** never during a host test (it rebuilt
  `target/dlna` under a running test once; `docs/dlna/dlna-tests.md`, finding 10).

## Listening tests

`make listen-*` runs [scripts/listen.sh](../scripts/listen.sh) with the installed plugins,
or with `LOCAL=1` for a fresh release build of this tree:

```sh
make listen-all                   # sender + snapsrc + C++ snapclient on this machine
make listen-send SRC=desktop      # send what the desktop plays (PipeWire); stop local playback first
make listen-recv HOST=192.168.1.10    # on another machine
make listen-cpp-client HOST=...   # same, with the C++ snapclient
make listen-pair HOST=...         # both receivers at once
make listen-cpp-server            # C++ snapserver as sender; then listen-recv
make listen-show WHAT=all         # only print the commands, with a note per element
```

Each target first prints the commands it runs, ready to copy, with a short note per
element (`QUIET=1` drops the notes; `scripts/listen.sh --help` for all settings). For
writing your own pipelines see [pipelines.md](pipelines.md).

The default source is `SRC=ticks`, a click every second. With two receivers on the same
speakers, in sync sounds like a single click and out of sync like a double click.
Other sources: `sine`, `desktop`, `mic` and `file:/path/to/audio`. Further settings:
`PORT`, `STREAM`, `CODEC=pcm|flac`, `BUFFER_MS`, `LATENCY_MS`, `SINK` (GStreamer sink of
`snapsrc`), `SOUNDCARD` (ALSA device of the C++ `snapclient`). All targets run until
Ctrl+C. If one part dies, the script stops the others and says which one died.

### Which audio path does each test use?

Only `make test-aloop` uses ALSA directly, on purpose: it plays and records on the
`snd-aloop` card and bypasses PipeWire, so that it can measure exactly. Everything you
*hear* goes through PipeWire:

| Test | Audio path on the host |
|---|---|
| `make test`, `make check`, `make test-interop` | no sound device at all |
| `make test-aloop` | ALSA directly: `alsasink`/`alsasrc` on `hw:Loopback` |
| `make listen-*`, snapsrc | `pulsesink` (the default; `autoaudiosink` without a PulseAudio server) → PipeWire (pipewire-pulse) → speakers |
| `make listen-*`, C++ snapclient | ALSA `default` → PipeWire (pipewire-alsa) → speakers |

### Switching between PipeWire and ALSA

`SINK` (GStreamer sink of `snapsrc`) and `SOUNDCARD` (ALSA device of the C++
`snapclient`) choose the path; they work with every `listen-*` target and `host-play.sh`:

| Path | snapsrc | C++ snapclient |
|---|---|---|
| PipeWire via its PulseAudio layer (**the default**, recommended since 2026-11-29, if a PulseAudio server answers) | `SINK=pulsesink`, `SINK=autoaudiosink` (→ `pulsesink`) | — |
| PipeWire via its ALSA layer | `SINK=alsasink` | `SOUNDCARD=default` (default) |
| PipeWire natively | `SINK=pipewiresink` (works on the host, it hung only in the devcontainer; no track titles, no rate matching from `adjust-sink`: `docs/pipewire.md` section 2) | — |
| **ALSA directly, without PipeWire** | `SINK="alsasink device=hw:1,0"` | `SOUNDCARD=hw:1,0` |

For ALSA directly, find the card with `aplay -l`. PipeWire must not hold it at the same
time (`fuser -v /dev/snd/*`): pause it for the test (`systemctl --user stop pipewire.socket
pipewire.service wireplumber.service`, then `start` again), or use a second sound card or
USB headset. `hw:` devices accept only formats the hardware supports; `plughw:1,0`
converts automatically. Example, both receivers directly on ALSA:

```sh
make listen-pair SINK="alsasink device=plughw:1,0" SOUNDCARD=plughw:1,0
```

Only one program can use a `hw:` device at a time, so for two receivers on one card use
`dmix` (like `.devcontainer/asoundrc`), or put them on different cards.

### PipeWire's quantum

PipeWire processes audio in blocks of one **quantum** (its graph period; on Fedora usually
1024 frames, about 21 ms at 48 kHz, and it can change with the clients' requests). A sink
behind PipeWire sees its clock advance in such steps. That may make the sink's clock
slaving noisier, and with it the receivers' timing. It is a candidate for the timing
experiment (`docs/claude/memory.md`, Open items): snapsrc wanders by up to ±1.5 ms in some
runs. That was measured on the aloop card *without* PipeWire, so the quantum is not its
only cause. Not measured on the host yet.

```sh
pw-top                                   # QUANT column: each node's current quantum
pw-metadata -n settings                  # clock.quantum, clock.force-quantum, ...

# for the whole graph (all programs), until reset or PipeWire restarts
pw-metadata -n settings 0 clock.force-quantum 256
pw-metadata -n settings 0 clock.force-quantum 0      # back to automatic

# per program, depending on how it reaches PipeWire
PULSE_LATENCY_MSEC=5 make listen-recv           # snapsrc via pulsesink / pipewire-pulse
PIPEWIRE_QUANTUM=256/48000 make listen-cpp-client  # C++ snapclient via pipewire-alsa
```

A smaller quantum means more wake-ups per second (CPU load), and a risk of xruns
(crackles) on a busy machine. Check `pw-top` (ERR column) while listening. snapsrc
compensates its pipeline latency, so a changed quantum must not shift it against the C++
client. If it does, that is a finding worth noting.

### `alsasink` examples

`alsasink` is GStreamer's ALSA output. Its `device` property takes any ALSA PCM name; it
defaults to `default`, which on Fedora is PipeWire's ALSA layer.

```sh
aplay -l                                            # cards and devices: "card 1: ... device 0"
aplay -L | grep -E '^(default|plughw|hw|pipewire)'  # PCM names alsasink accepts

# receiver through PipeWire's ALSA layer (works next to everything else that plays)
make listen-recv SINK=alsasink
make listen-recv SINK="alsasink device=pipewire"    # the same, explicitly

# receiver directly on card 1 device 0, past PipeWire (pause PipeWire first, see above)
make listen-recv SINK="alsasink device=plughw:1,0"  # with format/rate conversion
make listen-recv SINK="alsasink device=hw:1,0"      # no conversion: only what the hardware takes

# C++ snapclient on the same paths
make listen-cpp-client SOUNDCARD=default            # via PipeWire (the default)
make listen-cpp-client SOUNDCARD=plughw:1,0         # directly on ALSA

# test the device on its own, without Snapcast
gst-launch-1.0 audiotestsrc num-buffers=200 ! audioconvert ! alsasink device=plughw:1,0
```

`alsasink` properties that matter here:

| Property | Default | Effect |
|---|---|---|
| `device` | `default` | ALSA PCM name (`default`, `pipewire`, `hw:C,D`, `plughw:C,D`, a name from `~/.asoundrc`) |
| `buffer-time` | 200000 µs | size of the ring buffer; a direct `hw:` device may round it |
| `latency-time` | 10000 µs | period size, i.e. how often data is handed over |
| `slave-method` | `skew` | how it follows the pipeline clock: `skew` jumps after `drift-tolerance`, `resample` adjusts continuously. **snapsrc sets `resample`** on the first audio sink downstream (`adjust-sink=true`, default) unless you chose something other than `skew` (L12) |
| `drift-tolerance` | 40000 µs | how much drift `skew` accepts before it jumps |

Example with all of them, for experiments with L12. `adjust-sink` only changes `skew`,
so the explicit `skew` here stays unless you also disable it in `snapsrc`:

```sh
make listen-recv SINK="alsasink device=plughw:1,0 buffer-time=100000 latency-time=10000 slave-method=none"
gst-launch-1.0 snapsrc adjust-sink=false ! audioconvert ! alsasink slave-method=skew drift-tolerance=5000
```

`pulsesink` has the same four properties with the same defaults (checked with
`gst-inspect-1.0`, GStreamer 1.26), so the same experiments work there. `pipewiresink` is
different: it has only its own `slave-method` (default `none`) and none of the others.

### mDNS: receivers without a host name

snapsink announces its server via mDNS (`_snapcast._tcp`, name `gst-snapsink`, property
`mdns-name`; never for `port=0`). snapsrc with an empty host (`uri=snapcast-tcp:///`) finds a server (the first
one, or the one named by its `mdns-name`) within 5 s and uses its announced port. Both
use the pure-Rust `mdns-sd`, so no Avahi library is needed, but it is the same protocol
as Avahi. `make test-mdns` tests snapsink → snapsrc. With the C++ peers, by hand
(they use Avahi, so `avahi-daemon` must run, as it does on Fedora by default):

```sh
avahi-browse -rt _snapcast._tcp            # lists gst-snapsink (and other servers)
make listen-send                           # terminal 1: snapsink, announced
make listen-recv HOST=                     # terminal 2: snapsrc finds it (empty HOST)
make listen-cpp-client HOST=               # or the C++ snapclient (no -h: it browses)
snapserver &  make listen-recv HOST=       # snapsrc finds a C++ snapserver
```

Open ports for others on the network: 5353/udp (mDNS) besides the stream port
(`sudo firewall-cmd --add-service=mdns`).

### Several receivers on one host

Several `snapsrc` on one machine are fine, e.g. line-out and a Bluetooth speaker in sync.
A server identifies a client as `<host-id>#<instance>` (`host-id` defaults to the MAC
address), so each receiver needs its own instance number. snapsrc picks one
automatically (`instance=0`, the default): the lowest number no other snapsrc on this host
uses, coordinated through lock files in `$XDG_RUNTIME_DIR/gst-snapcast-engine`. The C++
snapclient doesn't take part; start it with `--instance` above the snapsrc numbers
(e.g. `--instance 9`) next to them, or give each receiver its own `host-id`.

```sh
gst-launch-1.0 snapsrc ! audioconvert ! alsasink device=hw:0 \
               snapsrc ! audioconvert ! pulsesink device=bluez_output.XX_XX_XX_XX_XX_XX.1
```

### Control with Snapweb (F4)

snapsink can offer the Snapcast control API (`control-port`, `http-port`, off by
default) and serve Snapweb (`snapweb-dir`). Automated tests (also run in the
devcontainer):

- `make test`: `crates/gst-plugin-snapsrc/tests/control.rs` drives a snapsink → snapsrc
  pair over JSON-RPC like a controller: the receiver appears as a client, tags arrive as
  stream metadata, `controls` and the playback status appear as stream properties,
  `Client.SetVolume` changes snapsrc's `volume`, `Stream.Control` arrives as a
  `snapcast-stream-control` bus message, and Snapweb's files are served over HTTP.
  `gst-snapcast-engine` and snapcast-rs (`snapcast-tests/tests/control.rs`) have their
  own control tests.
- `make test-mdns`: snapsink announces `_snapcast-ctrl._tcp` and `_snapcast-http._tcp`
  next to `_snapcast._tcp`.

In a browser, by hand:

```sh
scripts/fetch-snapweb.sh                  # once: Snapweb into ~/.local/share/snapweb
CONTROL=1 make listen-send                # terminal 1: sender with control-port=1705, http-port=1780
make listen-recv                          # terminal 2: a receiver (and/or listen-cpp-client)
xdg-open http://localhost:1780/           # or http://<host>:1780/ from another device
```

What to check, and what to expect:

| In Snapweb | Expected |
|---|---|
| Stream | `default`, title "Ticks", artist "gstreamer-snapcast-rs" (from `taginject` in `listen.sh`; a file shows its own tags) |
| Volume, mute | change the receiver; snapsrc's `volume`/`mute` follow |
| Client name | the host name until you rename it in the client's details |
| Details: Client | `gst-snapsrc` and the snapcast-rs version (C++: `Snapclient 0.31.0`) |
| Details: ID | the MAC address for the first instance on a host, `<MAC>#2` for the second (as the C++ server: `#n` only for instance ≠ 1) |
| Details: IP, OS | the receiver's address and its distribution name (e.g. `Fedora Linux 45 …`, from `/etc/os-release`, as the C++ snapclient) |
| Groups | moving a client to another group, and a group to another stream (needs a second stream, i.e. a second server port, L1) |

Player buttons appear only for streams that announce them (`controls`). Each press
arrives as an element message for the application; `gst-launch-1.0 -m` prints them:

```sh
gst-launch-1.0 -m -e audiotestsrc is-live=true wave=ticks ! audio/x-raw,format=S16LE,rate=48000,channels=2 \
    ! snapsink http-port=1780 snapweb-dir=$HOME/.local/share/snapweb controls=play+pause+next \
  | grep snapcast-stream-control
```

Open ports for others on the network: 1705/tcp and 1780/tcp besides the stream port
(`sudo firewall-cmd --add-port=1705/tcp --add-port=1780/tcp`). The control API has no
authentication.

### Music through snapsink → snapsrc

The quickest way to hear how well the plugins work with real music:

1. **Install the current build** (or put `LOCAL=1` in front of the commands below):
   ```sh
   make install
   ```
2. **Terminal 1, the receiver, first.** `snapsrc` plays through PipeWire to your speakers:
   ```sh
   make listen-recv
   ```
   It waits for the server and keeps retrying the connection, so it can start before the
   sender. **Start it first:** the sender plays the file in real time from second 0, whether
   a receiver listens or not, so a receiver started later misses the beginning (with the
   38 s test file, a large part of it).
3. **Terminal 2, the sender.** It plays a music file into `snapsink`. Without an argument,
   `host-play.sh` uses the CC0 jazz loop in [assets/audio](../assets/audio/README.md)
   (38 s, 44.1 kHz):
   ```sh
   scripts/host-play.sh                              # or: scripts/host-play.sh ~/Music/song.flac
   make listen-send SRC=file:$HOME/Music/song.flac   # the same, by hand
   ```
   FLAC, Ogg and MP3 work with the standard Fedora GStreamer packages. AAC/M4A needs
   extra plugins (e.g. `gstreamer1-plugin-libav`). About a second after the sender starts
   (`BUFFER_MS=1000`) you hear the music: the pure snapsink → snapsrc path.
4. **Listen for:** dropouts or crackles, changes of pitch or speed, and whether it stays
   clean over several minutes.
5. **Stop** with Ctrl+C in both terminals. The sender also stops by itself when the file
   ends; the receiver keeps waiting for more.

Variations:

- `CODEC=flac` in terminal 2 sends FLAC instead of PCM. The receiver detects the codec by
  itself.
- Another output path for snapsrc, e.g. ALSA: see the next section.
- `make listen-cpp-client` in terminal 1 (instead of `listen-recv`) plays the same stream
  through the reference C++ client: an A/B comparison of the sound.
- `make listen-pair` in terminal 1 plays both receivers at once. They should sound as
  one: no echo, no flanging, and with `SRC=ticks` single clicks. (Before the L13 fix of
  2026-11-19, snapsrc played ~62 ms late and the pair echoed; see
  `docs/claude/memory-old-2026-11-22.md`.) An echo now is a bug.

Don't:

- Use `SRC=desktop` with a receiver **on the same machine**: `snapsrc` plays into the
  desktop output that the sender captures, which is a feedback loop. Use it only with
  the receiver on another machine or another output (`SINK=…`).
- Use music with `listen-all` and expect clean sound: it's `listen-pair` plus the sender,
  so it has the same echo.

By hand:

```sh
export GST_PLUGIN_PATH=$PWD/target/debug     # only to use the tree's debug build
# terminal 1: sender
gst-launch-1.0 audiotestsrc is-live=true ! audio/x-raw,format=S16LE,rate=48000,channels=2 \
    ! snapsink buffer-ms=500
# terminal 2: receiver (or any Snapcast client, e.g. `snapclient -h 127.0.0.1`)
gst-launch-1.0 snapsrc ! audioconvert ! audioresample ! autoaudiosink
```

## Host test plan (from 2026-11-24)

Tests to try one by one, mostly for the shared server daemon (`docs/shared-server.md`).
Refer to them by number ("host test 3"). The numbers stay fixed: new tests are appended,
and tests that are done keep their number with a result line.

Already done (2026-11-24): `CONTROL=1 STREAM=a make listen-send` and `STREAM=b make
listen-send` in two terminals join one server, and Snapweb switches a client between `a`
and `b`.

The daemon's process name is cut to 15 characters, so `pgrep`/`pkill` need
`-x gst-snapcast-da`. Its log is `$XDG_RUNTIME_DIR/gst-snapcast/daemon.log`.

1. **Crash recovery.** With the two senders above running, run `pkill -9 -x
   gst-snapcast-da`. Expect both pipelines to keep running and a new daemon to start
   within a few seconds. Streams `a` and `b` should come back in Snapweb, with their
   track titles. Receivers may stop briefly.
2. **Grace exit.** Stop both senders. About 5 s later the daemon should be gone
   (`pgrep -x gst-snapcast-da` prints nothing). A new sender starts a new daemon.
3. **Log and doctor.** Run `make doctor` and read the daemon section. Read `daemon.log`
   after tests 1 and 2. It should show the connects, the restart after the crash and the
   grace exit, with no unexpected errors.
4. **Different options.** With one sender running, start a second one with
   `BUFFER_MS=500 CONTROL=0`. It joins the existing server, whose options win. Expect a
   warning from `snapsink` that its effective settings differ. Is the message clear?
5. **Port conflict.** While the daemon runs, start `MODE=embedded make listen-send`. It
   wants port 1704 in its own process, so it should fail with a clear error, not hang.
6. **A second machine.** Run `make listen-recv HOST=<sender-ip>` there, then `HOST=`
   (mDNS). Open the firewall on the sender first
   (`sudo firewall-cmd --add-port=1704/tcp --add-service=mdns`). With `SRC=ticks`, all
   rooms should sound like a single click.
7. **Mixed clients.** Use `snapsrc` on one device, the C++ `snapclient` on another, and a
   phone app (Snapdroid) if available. They should stay in sync, and volume and mute
   should work per client from Snapweb.
8. **Bluetooth speaker.** Play through a Bluetooth speaker next to a wired output, and
   raise `LATENCY_MS` on the Bluetooth receiver until the two line up. Note the value.
9. **Tarball install.** Run `make uninstall`, then `make dist`. Unpack
   `target/dist/*.tar.gz` outside the tree and run `./install.sh`, then repeat the
   two-stream test without `LOCAL=1`. This checks the path a user without the source
   takes, including the PATH note and the `gst-inspect` check. Afterwards
   `./install.sh --uninstall`, or `make install` again.
10. **Overnight run.** Leave a file (or `SRC=desktop`) playing with a receiver for hours.
    Note dropouts, drift you can hear, and the daemon's memory over time
    (`ps -o rss= -C gst-snapcast-da`). This also feeds the open snapsrc wander item
    (`docs/claude/memory.md`).
11. **`pipewiresink` stops cleanly?** (2026-11-28, `docs/pipewire.md` section 2.) The
    hang on stop was only seen in the devcontainer. On the host:

    ```sh
    for i in $(seq 10); do
        timeout 10 gst-launch-1.0 -q audiotestsrc num-buffers=100 ! pipewiresink; echo "run $i: exit $?"
    done
    ```

    Exit 0 every time means it stops; exit 124 is a hang (the timeout killed it).
    Then gmrender with `--gstout-audiosink pipewiresink` (DLNA setup) over five
    tracks: each track change stops and starts the sink.
    - **Result, 2026-11-28 (PipeWire 1.6.12): passed.** 10 beeps, no hang. The
      gmrender part: DLNA test 13 with `pipewiresink` in both rooms, 10 clean
      track changes.
      - **A crackle at the start of each beep:** also with `pulsesink`, and also
        with the output kept awake (`audiotestsrc wave=silence ! pipewiresink &`
        in the background). So it is the test tone itself: `audiotestsrc` starts
        a full-scale sine without a fade-in. Harmless; no crackle with music in
        the rooms.
      - **The volume started at 0** for the first `pipewiresink` stream of
        `gst-launch-1.0`, as for the `pipewiresink` rooms at their first start. A
        new `pw-play` stream started at about 50%, and later streams of the same
        name get the saved volume. So, likely: a `pipewiresink` stream with a
        name WirePlumber hasn't seen starts at 0. To confirm:
        `gst-launch-1.0 audiotestsrc num-buffers=500 ! pipewiresink
        target-object=<loopback sink> stream-properties="props,media.name=<new
        name>"` and its volume in pavucontrol. If so, a report for GStreamer's
        PipeWire plugin (part of PipeWire).
12. **`snapsrc` into `pipewiresink` by ear.** Two receivers on one sender (`SRC=ticks`):
    one with `pulsesink`, one with `pipewiresink`, for half an hour, then again with
    `pipewiresink slave-method=resample`:

    ```sh
    make listen-send SRC=ticks
    make listen-recv SINK=pulsesink
    make listen-recv SINK=pipewiresink                   # then: SINK="pipewiresink slave-method=resample"
    ```

    The ticks should stay one click. Note whether an echo grows (drift), and any
    clicks or dropouts. `snapsrc` leaves `pipewiresink` at `slave-method=none`.
13. **Measured through PipeWire** (only if 11 and 12 make `pipewiresink` worth it):
    the aloop timing tests with PipeWire in between. This needs the tests to take a
    sink that targets the loopback card through PipeWire. Not built yet.
14. **Do the sinks use tags?** (2026-11-29, `docs/pipewire.md` section 1.) Before
    `snapsrc` sends titles, check what `pulsesink` and `pipewiresink` do with a tag
    event, with no `snapsrc` involved. The playback stream exists only while it
    plays and gets a new id each time, so this function finds it itself (`jq`:
    `sudo dnf install jq`). Don't use `wpctl inspect` on an id from the sinks
    list, nor on a level-meter stream of pavucontrol ("PulseAudio-Lautstärkeregler")
    linked to the room:

    ```sh
    probe() {   # $1 = sink with its properties, $2 = title
        gst-launch-1.0 -q audiotestsrc volume=0.05 num-buffers=400 \
            ! taginject tags="title=$2,artist=Bar" ! $1 &
        sleep 3
        pw-dump | jq -r '.[] | select(.info.props["media.class"]=="Stream/Output/Audio")
            | .info.props | "id=\(."object.id") app=\(."application.name") name=\(."media.name") title=\(."media.title") artist=\(."media.artist") target=\(."target.object")"'
        wait
        grep 'room\\s1\|Foo\|Baz' ~/.local/state/wireplumber/stream-properties
        echo ---
    }
    probe 'pulsesink client-name="room 1"' Foo
    probe 'pulsesink client-name="room 1"' Baz
    probe 'pipewiresink client-name="room 1"' Foo
    probe 'pipewiresink client-name="room 1"' Baz
    ```

    Per run: the stream's properties while it plays, then WirePlumber's saved keys.
    The second title shows whether the key moves with the title. Look at
    pavucontrol meanwhile.
    - **Result, 2026-11-29 (PipeWire 1.6.12, WirePlumber 0.5.19):**

      | | `pulsesink` | `pipewiresink` |
      |---|---|---|
      | `application.name` | `room 1` | not set on the stream |
      | `media.name` | `»Foo« durch »Bar«` (made from the tags, localized) | `room 1` (from `client-name`) |
      | `media.title`, `media.artist` | `Foo`, `Bar` | not set: **the tags are ignored** |
      | WirePlumber key | `application.name:room\s1`, the same for both titles | `media.name:room\s1`, the same for both titles |

      So the key doesn't follow the title with either sink (the risk in
      `docs/pipewire.md` doesn't happen). But `pipewiresink` shows no title. One
      of the reasons `pulsesink` is recommended again (2026-11-29). Not checked: tags that arrive mid-stream (`taginject`
      sends them once at the start; `snapsrc` will send them on each change).
15. **The session's tags** (2026-11-29, `docs/pipewire.md` section 1; `snapsrc`
    since `ba6c739`). `make install` first (the plugins changed, gmrender didn't).
    1. `make listen-show WHAT=recv` prints `pulsesink` as the sink (the default
       since 2026-11-29, when a PulseAudio server answers).
    2. The standard DLNA setup (quick reference above), room 1 on `pulsesink`.
       Play three tracks with tags (title, artist, album) from dms.
    3. Check per track:
       - pavucontrol shows room 1 as "»Title« durch »Artist«" (the `probe`
         function of test 14 shows `media.title`, `media.artist`);
       - the control point (BubbleUPnP) shows the artist and album, not only
         the title (gmrender turns the tags into UPnP metadata);
       - `grep 'room\\s1' ~/.local/state/wireplumber/stream-properties`: still
         one key per room, `application.name:room\s1`.
    4. A room on `pipewiresink` (without the switch of test 16) shows no title:
       expected.
    5. (Added after the first run.) Turn room 1 down in pavucontrol, then let the
       next track start: the volume must stay. In BubbleUPnP, change the volume:
       the room gets quieter, pavucontrol's slider stays (two volumes, see
       `docs/dlna/dlna-tests.md` finding 12; since gmrender `36d1000` the slider
       follows: one volume per room, test 18). gmrender's log has a `playbin volume`
       line only when playbin's volume really changes, never at each track.
    - **Result, 2026-11-29 (steps 1–4), with a bad find:**
      - Title and artist show in pavucontrol. WirePlumber has room 1 under
        `application.name:room\s1` (with its output and the volume set in
        pavucontrol); the `media.name:room\s1` key is left over from the
        `pipewiresink` tests.
      - **At the next track, room 1's volume went back to 100 %**, over what was
        set in pavucontrol. That can be very loud. Cause: gmrender set playbin's
        volume to 1.0 at each session track, and playbin passes it on to
        `pulsesink`, which then opens the stream at 100 %. **Fixed in gmrender
        `cf1962b`** (it sets playbin's volume only when it changes); step 5 checks
        it (`make distclean` in `dlna/gmrender-resurrect` if built by hand, then
        `make dlna-build`). Finding 12 in `docs/dlna/dlna-tests.md`.
      - BubbleUPnP's volume works, but pavucontrol doesn't show it: by design (the
        Snapcast volume, applied in `snapsrc`). Finding 12.
    - **Result, 2026-11-29 (step 5, gmrender `cf1962b`): passed.** Room 1 turned
      down in pavucontrol keeps its volume at the next track; the log has no
      `playbin volume` line at all. Still wanted (user): BubbleUPnP's volume should
      show in pavucontrol (finding 12, "two volumes").
16. **The gmrender stopgap for `pipewiresink` titles** (2026-11-29,
    `--gstout-pipewire-titles`, gmrender `7792b89`; `docs/pipewire.md` section 1).
    `make dlna-build` first (with a by-hand build in `dlna/gmrender-resurrect`, run
    `make distclean` there before).
    1. Start room 1 as in the quick reference, with
       `--gstout-audiopipe 'pipewiresink target-object=<sink 1> client-name="room 1"'
       --gstout-pipewire-titles`. Its log says `pipewiresink titles stopgap on`.
       Without a `pipewiresink` in the pipe it says `has no effect` instead.
    2. Play three tracks. At each, the log has `pipewiresink titles: title '…',
       artist '…'`.
    3. Check per track:
       - pavucontrol, or the `probe` function of test 14, shows `media.title`
         and `media.artist` for room 1, changing with the track;
       - `media.name` stays `room 1`, and `stream-properties` has room 1 only
         under `media.name:room\s1` (no key with a title);
       - the track change sounds no worse than without the switch (the pipeline
         now goes through NULL: a new PipeWire connection per track). Note the
         gap between tracks with and without the switch, by ear.
    - **Result, 2026-11-29: the stopgap works, but pavucontrol doesn't show it.**
      The log has `pipewiresink titles stopgap on (pipewiresink0)` and a
      `pipewiresink titles: title '…', artist '…'` line per track. pavucontrol
      still shows only "gmediarender" and `room 2`: it shows the stream's
      `application.name` (missing on a `pipewiresink` stream, so the process name)
      and `media.name`, never `media.title`/`media.artist`. With `pulsesink` the
      title shows because `pulsesink` builds `media.name` from the tags (test 14).
      To confirm: test 14's `probe` on room 2 shows `media.title` per track. The
      same holds for the patched `pipewiresink` (test 17 was checked with `probe`
      only). Also seen: the test scripts passed `$SINK1`/`$SINK2` in single
      quotes, unexpanded, so both rooms went to the default output (fixed in
      the scripts).
    4. **Again with gmrender `75b9242`** (the stopgap also sets `media.name`, and
       `application.name` = `client-name`; `make dlna-build`, restart room 2 with
       `scripts/test-term3-room2-pw.sh`). Per track:
       - the log line ends with `media.name 'Title – Artist'`;
       - pavucontrol shows "room 2: Title – Artist";
       - `grep 'room\\s2' ~/.local/state/wireplumber/stream-properties`: a new
         key `application.name:room\s2` (the old `media.name:room\s2` stays,
         unused), and **no key with a title**;
       - turn room 2 down in pavucontrol: the next track keeps the volume and
         the output.
    - **Result, 2026-11-29 (step 4): passed, except the bold name.** pavucontrol
      shows "gmediarender: Title – Artist". WirePlumber has the new key
      `application.name:room\s2` (the old `media.name:room\s2` stays, unused),
      no key with a title. The bold name is the PipeWire *client's*
      `application.name`, not the stream's: `pipewiresink` shares one client per
      process (its core), and PipeWire names it after the binary
      (`/proc/self/exe`, `pw_get_client_name`). `pulsesink` opens one PulseAudio
      context per element, named by `client-name`, so it shows "room 1". See
      `docs/pipewire.md`, section 1 (stopgap).
17. **A patched `pipewiresink`** (written 2026-11-29, `docs/pipewire.md` section 2).
    Built from the temporary checkout `pipewire/`, branch
    `pipewiresink-tags-1.6.12` (the host's version):
    1. Build: `sudo dnf builddep pipewire`, then in `pipewire/` `meson setup
       builddir && meson compile -C builddir`. Then `./pw-uninstalled.sh -b
       builddir`: a new shell where the plugin, its libpipewire and their SPA
       plugins all come from `builddir` (it sets `GST_PLUGIN_PATH` too; a plain
       `GST_PLUGIN_PATH` fails, see the gotchas). Redefine test 14's `probe` there.
       `gst-inspect-1.0 pipewiresink | grep Filename` shows the patched plugin,
       not the system one. The daemon stays the system's.
    2. Test 14's `probe` with `pipewiresink`: `media.title=Foo`, `media.artist=Bar`
       on the stream; `media.name` stays `room 1`; WirePlumber's key unchanged.
    3. A title change mid-stream: `snapsrc` in a session (test 15's setup, room 1
       on the patched `pipewiresink`, no stopgap switch): the title follows the
       track.
    - **Result, 2026-11-29 (steps 1 and 2): passed.** In `pw-uninstalled.sh`,
      `probe` with the patched `pipewiresink`: `title=Foo artist=Bar`, then
      `title=Baz`; `media.name` stays `room 1`; WirePlumber's key stays
      `media.name:room\s1`, with no key for a title. `pulsesink` unchanged.
      Step 3 is open. But pavucontrol wouldn't show these titles (test 16), so
      the patch was revised: step 4.
    4. **The revised patch** (2026-11-29, `0182d8865` on
       `pipewiresink-tags-1.6.12`: also `media.name`, if the stream has an
       `application.name`). Rebuild (`meson compile -C builddir`), then in
       `pw-uninstalled.sh`:
       - `probe` as before, without `application.name`: as in step 2,
         `media.name` stays `room 1` (nothing changes for existing users);
       - `probe` with `stream-properties="props,application.name=(string)\"room 1\""`
         added to the `pipewiresink`: `media.name` becomes `Foo – Bar`, then
         `Baz`; pavucontrol shows "room 1: Foo – Bar"; WirePlumber's key is
         `application.name:room\s1`, with no key for a title.
    - **Result, 2026-11-29 (step 4): passed.** The build has the revised
      handler (`strings … | grep "name '%s'"`). Without `application.name`:
      `app=null name=room 1 title=Foo artist=Bar`, then `Baz`, as in step 2.
      With it: `app=room 1 name=Foo – Bar`, then `name=Baz – Bar`. WirePlumber
      used the existing `application.name:room\s1` entry (the same key as the
      `pulsesink` room 1); no new key, none with a title. Open: step 3.

18. **One volume per room** (2026-11-29, gmrender `36d1000`, `snapsrc`
    `apply-volume`; `docs/dlna/dlna-tests.md` finding 12). `make install` (the plugins)
    and `make dlna-build` first. The standard setup, room 1 on `pulsesink`
    (`scripts/test-term2-room1-pa.sh`). Its log says `Session volume: one per
    room, on pulsesink…`. Then:
    1. Play a track. The log: `Room volume N %: the stream's, to the session`,
       with N the volume pavucontrol shows for room 1. BubbleUPnP and Snapweb
       show N too.
    2. pavucontrol → room 1 to 40 %: BubbleUPnP and Snapweb follow (log: `the
       stream's, to the session`). **To watch:** if nothing comes, playbin
       doesn't pass on `pulsesink`'s volume changes; then say so.
    3. BubbleUPnP → 60: pavucontrol and Snapweb follow (`the session's, to the
       stream`, then `playbin volume 0.216`).
    4. Snapweb → 20: pavucontrol and BubbleUPnP follow.
    5. Next track: the volume stays everywhere (`Room volume … the stream's`,
       the same N). No jump to 100 %.
    6. Mute in BubbleUPnP, then unmute: pavucontrol mutes and unmutes the stream.
    7. Restart room 1: the first track starts at the volume WirePlumber saved,
       not at 100 %.
    8. Room 2 on `pipewiresink`: as before (`Session volume: applied by snapsrc
       (the sink has no volume)`).
    - **Result, 2026-11-29: passed for BubbleUPnP and pavucontrol.**
      - BubbleUPnP → pavucontrol: room 1 follows, room 2 not (as it should).
        pavucontrol → session: the log follows the slider (`the stream's, to the
        session`). Next track: no volume change in either room.
      - One bounce: BubbleUPnP 51, 41, then `51 %: the stream's, to the session`
        (`pulsesink` confirmed the 51 late), settled 40 ms later at 41. Fixed in
        gmrender `455b52a`: after a set, the sink's reports wait 0.5 s.
      - Not tested: Snapweb (none in the DLNA setup: the daemon serves it only if
        the first stream asks for `http-port`/`snapweb-dir`, and `session-sender`
        doesn't; open in `docs/dlna/dlna-design.md`), a volume from tutonaut (it has none).
      - **Found: a resume after a 3 min pause failed.** `session-sender
        --idle-exit 120` counted the pause as idle and closed the session after 2
        min (dms: `idle: the session hasn't played for 120s`). BubbleUPnP's
        restart worked. Fixed: `--pause-exit` (default 30 min) for a paused
        session, `--idle-exit` only for ended or never started ones.
      - Room 1 shows title and artist. Room 2 (stopgap) shows no title: its
        controller (tutonaut) sends no DIDL (`AVTransportURIMetaData` empty), and
        the stopgap needs the title before the stream starts. The session's tags
        come later; only the patched `pipewiresink` takes those.
    - **Second run, 2026-11-29 (after `455b52a` and `--pause-exit`): passed for
      room 1.** BubbleUPnP's volume, mute and seek work; a long pause at the end of
      track 1, then resume: works; the next track keeps the volume. BubbleUPnP on
      **room 2** (`pipewiresink`): its volume is sent to the server (`Session
      volume … %: sent`) and applied by `snapsrc`, but pavucontrol doesn't follow:
      expected, `pipewiresink` has no volume (step 8). By ear room 2 got quieter
      (the user): `snapsrc` applies it.

19. **`pipewiresink` with a volume** (2026-11-30, `docs/pipewire.md` section 2,
    "A patch for `pipewiresink`: volume"). Built like test 17, from the
    temporary checkout `pipewire/`, branch `pipewiresink-volume-1.6.12` (the
    tags patch plus the volume patch, on 1.6.12): `git checkout
    pipewiresink-volume-1.6.12 && meson compile -C builddir`, then
    `./pw-uninstalled.sh -b builddir`. Everything below in that shell.
    1. `gst-inspect-1.0 pipewiresink`: `volume` (0–10, default 1) and `mute`
       listed, and `GstStreamVolume` under "Implemented Interfaces".
    2. **Set by the application:** `gst-launch-1.0 audiotestsrc ! pipewiresink
       client-name=voltest volume=0.5`. `wpctl status` → the stream's id, then
       `wpctl get-volume <id>`: 0.50. pavucontrol: 79 % (cubic: 0.5^(1/3)).
    3. **Not set:** the same without `volume=`, after setting voltest to 30 %
       in pavucontrol in step 2 and restarting: it starts at 30 % (WirePlumber's
       saved volume), not 100 %.
    4. **Changed elsewhere:** `gst-launch-1.0 -v …` as in step 3, then move the
       slider in pavucontrol and mute: `-v` prints `volume = …` and `mute =
       true` for `pipewiresink0` (deep-notify), once per change, no loop.
    5. **DLNA room 2 on `pipewiresink`** (`scripts/test-term3-room2-pw.sh`,
       started in the `pw-uninstalled.sh` shell): its log says `Session volume:
       one per room, on pipewiresink0's stream volume` (the element's name),
       not `applied by snapsrc`. Then test 18
       steps 1–7 with room 2: control point (BubbleUPnP), pavucontrol and the
       session show the same volume; the next track keeps it; mute both ways.
    6. Room 1 on `pulsesink` unchanged (test 18 still passes next to it).
    7. **Quick steps:** BubbleUPnP's volume up and down quickly on room 2: no
       bounce (with `GST_DEBUG=pipewiresink:5`, our echoes show as `volume …:
       ours`), and the slider ends where it was left.
20. **The session helper `gst-snapcast-session`** (2026-12-02,
    `docs/session-sender.md`): its line protocol with dms, the default feeder, and
    an exit with dms. `make install && make dlna-build`, then the standard DLNA
    test above, **without `-snapcastFeeder`** (dms takes the helper from `PATH`;
    with it, the same checks apply to the named build). BubbleUPnP on both rooms.
    1. **A session opens:** dms logs `snapcast session opening stream=dms-…`,
       `snapcast session ready` within the second, then `snapcast session
       requested … method=GET`. No `the feeder says …` error, no warning that
       `gst-snapcast-session` isn't on `PATH`.
    2. **The second room joins** the same item's session: its GET opens nothing
       new (no second `opening`).
    3. **Control:** play, pause and seeks show as the helper's stderr in dms's
       log (`feeder="command pause"`, `feeder="seek to …"`).
    4. **The end of a track:** `event=ended`; the next track opens its session
       within about 2 s. 120 s after the end, `event="closing idle"` and `snapcast
       session closed … exit=<nil>` (if dms still runs).
    5. **An exit with dms:** with a session open (paused, within its idle time),
       stop dms alone (Ctrl-C in terminal 1; that stops `tee` too, so dms's log
       shows nothing more). Then `pgrep -a gst-snapcast-se` shows nothing within
       about a second, and `daemon.log` shows `Stream released` for each helper.
       When the last one goes, `Server stopped` follows at once (the server stops
       with its last stream). That is not the daemon's own exit: it keeps running.
    - **Result 2026-12-02: passed** (after a fix). The first run, with
      `-snapcastFeeder`, passed 1–4 (three tracks), but in 5 the helpers outlived
      dms: a panic on the closed stderr hung them. Fixed (`fix(session)`, the
      helper's writes never fail it); the second run, without `-snapcastFeeder`,
      passed 1–5. (Then dms still ran the helper itself; since host test 21 that's
      `-snapcastFeeder` only.)
21. **The daemon runs the session helpers** (2026-12-02, `docs/session-sender.md`,
    "The default: dms asks the daemon"). `make install && make dlna-build`, stop an
    old daemon (`pkill -x gst-snapcast-da` once nothing plays: an old one doesn't
    know `OpenSession`), then the standard DLNA test, without `-snapcastFeeder`
    (`scripts/test-term*.sh`).
    1. **Startup:** dms logs `snapcast sessions through the daemon port=1704
       control=1705`.
    2. **A session opens:** dms logs `snapcast session ready stream=dms-… pid=…
       reused=false`, then `requested … method=GET`. `daemon.log`: `Session
       opening`, the helper's stderr (`Session … helper="session dms-… on port
       1704 …"`), `Stream acquired`, `Session ready`.
    3. **The second room** on the same item: dms logs `reused=true` with the same
       pid; one helper (`pgrep -a gst-snapcast-se`).
    4. **Control** as in test 20 (play, pause, seek, the next track); the
       helpers' `command …` lines are now in `daemon.log`.
    5. **dms restarts, the rooms play on:** while both rooms play, stop dms
       (Ctrl-C in terminal 1) and start it again. The music doesn't stop, and the
       helper stays (`pgrep`). Then play the same item from a control point again:
       dms logs `reused=true`, and the room is in the same session as the other.
    6. **The end of a track:** 120 s after it, `daemon.log` shows `Session closed …
       status=exit status: 0`, then `Stream released`.
    7. **dms starts the daemon:** stop everything, start dms without terminal 0,
       and play an item. dms logs `started the Snapcast daemon pid=…`; its log is
       `$XDG_RUNTIME_DIR/gst-snapcast/daemon.log`. A Ctrl-C for dms doesn't stop
       that daemon (its own process group); it exits 5 s after its last helper.
    8. **The daemon ends, its helpers end:** with a session open, stop the daemon
       of terminal 0: `pgrep -a gst-snapcast-se` shows nothing within about a second.
    - Done in the devcontainer (2026-12-02, curl as the renderer, ports 2704/2705):
      2, 5 (the second dms got `reused=true`, same pid), 6 (a helper ended:
      `Session closed`), and 7 (dms started the daemon; it exited 5 s after the
      helper).
    - **Host run (2026-12-02): all eight passed.** With terminal 0's
      daemon: 1–4 and 6 (`Session reused` with the same helper pid for the second
      room; `closing idle` 120 s after `ended`, then `Session closed … exit
      status: 0` and `Removed the released stream` 60 s later). Without it: 7 (dms
      logged `started the Snapcast daemon`; that daemon's log was copied to
      `target/dlna-logs/daemon-spawned.log` before the next one overwrote it).
      Step 5 in a later run: after a Ctrl-C for dms both rooms played on, in sync,
      and paused together through the session's control. The run's logs don't show
      the restarted dms's `reused=true` (the restarted dms's own lines never
      reached `dms.log`), so that half comes from the devcontainer. Step 8 with the
      daemon dms had started: `kill` (SIGTERM) for it, and both of its helpers
      were gone at the next `pgrep`. Note: `pgrep gst-snapcast-se` matches only the
      helpers; the daemon is `gst-snapcast-da` (names are cut to 15 characters).
      Seen on the way: a room that opens a session and never plays it leaves the
      helper waiting out its 120 s (the "unheard sessions" step).
22. **Unheard sessions pause** (passed 2026-12-03; 2026-12-02, `docs/session-sender.md`, way forward 4).
    `make install && make dlna-build`, stop an old daemon (`pkill -x gst-snapcast-da`
    once nothing plays: an old one sends no listener counts), then the standard DLNA
    test (`scripts/test-term*.sh`).
    1. **Counts:** play an item on room 1. `daemon.log`: `Stream listeners stream="dms-…" count=1`
       for its stream (the helper's stderr: `Session … helper="listeners: 1"`).
       Room 2 joins the same item: `count=2`.
    2. **One room leaves:** Stop on room 2. `count=1`; room 1 plays on, nothing
       else happens.
    3. **The last room leaves:** Stop on room 1 too. `count=0`, then about 5 s later
       `Session … event=unheard` and the helper's `nobody has listened for 5s`.
       120 s later: `closing idle`, `Session closed … exit status: 0`. Before, the
       session played on to the end of the track (finding 5 in `docs/dlna/dlna-tests.md`).
    4. **Back within the idle time:** as 3, but Play the same item on room 1 again
       within 120 s. dms logs `reused=true`; the music resumes where the session
       went unheard (not live from further on, not from the start); `count=1`, and
       the helper doesn't close after 120 s.
    5. **Switching items:** play another item on the only room. The old session
       gets `count=0` and `unheard` after 5 s (no longer played to its end).
    6. **A pause is still a pause:** pause room 1 (it stays connected): no
       `unheard`; after more than 120 s, play resumes (`--pause-exit` 30 min).
    7. **Track changes:** play an album through; at each track change no
       `unheard` for the new session (a room's short drop-out stays below 5 s).
    - **First host run (2026-12-03):** dms started the daemon (no
      terminal 0), one room at a time; logs in `target/dlna-logs/` (`daemon.log`
      up to the pause at 16:06:27Z). Passed:
      - 1 for one room (`count=0` at session start, `count=1` when room 1
        connected).
      - 5: switching from track 1 to 2 by hand gave the old session `count=0`,
        `unheard` 5.3 s later, `closing idle` exactly 120 s after that, then
        `Session closed … exit status: 0`.
      - 7: two automatic track changes (2 → 3, 3 → 4) with `ended` for the old
        session and no `unheard` for the new one.
      - A Stop on room 1, then Play on room 2 5.3 s later: `reused=true`, and
        no `unheard` in between. The check runs once a second (the helper's bus
        poll), so `unheard` comes 5–6 s after `count=0`. The session played on
        meanwhile, so room 2 started about 5 s further on.
    - **Second part of the same run (2026-12-03): all seven passed.** Same daemon,
      log up to 16:20Z, then `kill` for the daemon, and its helper was gone
      (as in host test 21, step 8).
      - 1 and 2: room 2 joined (`#2`): `count=2`; one room stopped: `count=1`,
        and the other played on; twice.
      - 3 by Stop: Stop on the only room at 0:55 of track 5: `count=0`, and
        `unheard` 5.005 s later.
      - 4: Play on that room 14 s later: `reused=true`, `count=1`, `a listener is
        back: a pause counts as a pause again`, and the room started at 1:00. That
        is where the session paused, after the 5 s it played on unheard.
      - 6: pauses of about 4 min (16:06:27–16:10:33 and 16:15:37–16:19:40) with
        the room connected (`count` stayed 1): no `unheard`, no close, and play
        resumed.
      - The ended sessions closed idle 120 s after `ended` (all three), and their
        streams were removed 60 s later.
      Seen on the way: when a room changes items, its client reconnects into its
      old group first, so the old stream briefly gets `count=1` and then 0 again
      (within 1 ms). That restarts the 5 s grace and is harmless.
      Both rooms use the client id `70:85:…` when they don't play at the same
      time. Together, the second one gets `#2` (`daemon-spawned.log`).

23. **The daemon serves Snapweb** (passed 2026-12-03; `docs/shared-server.md`; Snapweb for
    DLNA, step 1). `make install`; `scripts/fetch-snapweb.sh` if
    `~/.local/share/snapweb` is missing; stop an old daemon (`pkill -x
    gst-snapcast-da` once nothing plays); open 1780 in the firewall for other
    machines (`sudo firewall-cmd --add-port=1780/tcp`). Then the standard DLNA
    test (`scripts/test-term*.sh`).
    **Snapweb is there only while something plays:** the daemon runs a server (and
    Snapweb with it) only while a session is open, and with dms starting it, the
    daemon itself only from the first item played. Nothing played: nothing on
    1780.
    1. **Doctor:** `make doctor` shows `Snapweb: …/.local/share/snapweb`.
    2. **Startup:** `daemon.log`'s first lines have `Snapweb for servers whose
       senders ask for no HTTP port http_port=1780 dir=Some(…)` (a daemon without
       this line, nor `No Snapweb`, is an old one: stop it).
    3. **Snapweb:** with dms and the rooms running, play an item on room 1, and
       while it plays open `http://<this host>:1780/`
       (also from a phone). Expect the stream `dms-…` with the track's title, the
       room as a client (named after the host for now: plan step 3), its volume
       in step with the control point, and play/pause from Snapweb (the room's
       transport follows, as in test 11). No `started with other options` warning
       in the rooms' logs.
    4. **Two rooms:** room 2 joins the same item; both show in Snapweb. Note what
       Snapweb's groups look like (input for the groups decision, plan step 2).
       In Snapweb each card is a group (its stream on top) with a row per client;
       both rooms are named after the host (plan step 3), the ID in a row's menu
       (⋮, details) tells them apart (`…:9f`, `…:9f#2`), and rooms that don't play
       show only with Settings → "Show offline clients". The same from the shell:
       ```sh
       curl -s -d '{"id":1,"jsonrpc":"2.0","method":"Server.GetStatus"}' \
           http://localhost:1780/jsonrpc \
         | jq '.result.server.groups[] | {group: .id, stream: .stream_id,
               clients: [.clients[] | {id, name: .host.name, connected}]}'
       ```
    5. **Moved in Snapweb (just look):** move room 2's group to another stream in
       Snapweb. Expected today: the old session's `count` drops; the control
       point still shows the old item (plan step 4).
    6. **The port is taken:** stop everything, block 1780 (`python3 -m
       http.server 1780` in another terminal), start the daemon and play an item.
       `daemon.log`: `Snapweb's port is taken, serving without it`, and the music
       plays.
    7. **Off:** `gst-snapcast-daemon --http-port none …` logs `No Snapweb`, and
       nothing answers on 1780.
    - **First host run (2026-12-03):** at first nothing on
      `http://localhost:1780/`: no item had been played since the install, so no
      daemon ran (the steps above didn't say that; fixed). With an item playing,
      Snapweb worked (the user). The daemon's log of the run was lost (copied
      over while that daemon wrote to it; gotcha above), so steps 2, 6 and 7 are
      unconfirmed.
    - **Second host run (2026-12-03):** step 2 passed (`Snapweb for servers …
      http_port=1780 dir=Some("/home/…/.local/share/snapweb")`); Snapweb showed
      one stream, `dms-8ed1cb24e0f9`. Step 4 with the `curl` above: **two groups,
      one room each**, both on `dms-8ed1cb24e0f9` (`…:9f` connected, `…:9f#2` not
      connected at that moment). So each room has a group of its own as long as
      nobody groups them in Snapweb, and joining a session moves only that room.
      Then with both rooms playing the item: the same two groups, both clients
      `connected: true`. Step 4 passed. 6 and 7 passed (the user). Step 5:
      several Snapweb moves, but the daemon's log was lost again (the third
      time: the old dms-started daemon's log was copied over terminal 0's; since
      then terminal 0 logs to the same place). The rooms' logs show session
      states nobody commanded: room 1 `playing -> paused` 18:19:15, `paused ->
      playing` 18:19:38, `playing -> paused` 18:19:55; room 2 `playing ->
      paused` 18:19:30, `paused -> playing` 18:19:45 (local time), without a
      `Session command` before them. That fits the expected weak point: a room
      moved in Snapweb still follows its old session, which pauses 5 s after
      its last listener left (`unheard`), and the room and its control point
      show that pause (plan step 4). To be confirmed with the daemon's log.
    - **Step 5 redone (2026-12-03, 17:24–17:26Z): passed, as expected.** Room 1
      on `dms-1397…`, room 2 on `dms-8ed1…`, then moves in Snapweb (no `Client
      hello`, so no reconnect):
      - 17:25:10 room 2 to `1beb…`: `8ed1…` 1 → 0, `1beb…` 0 → 1 (`a listener is
        back`, it stays paused), `play` from Snapweb 2 s later; `8ed1…`
        `unheard` 5.2 s after the move. Room 2's log then shows `playing ->
        paused` (its old session), while it plays `1beb…`.
      - 17:25:15 room 2 on to `1397…` (count 2), 17:25:22 back to `1beb…`,
        17:25:57 room 1 to `8ed1…` (`1397…` `unheard` 5.2 s later, and room 1
        shows `PAUSED_PLAYBACK` while it plays `8ed1…`), 17:26:06 room 2 to
        `8ed1…` too (count 2), and `1beb…` `unheard` 5.5 s later.
      - So: counts follow Snapweb's moves at once; a stream nobody hears pauses
        after 5 s; a room moved onto a paused stream hears nothing until Play in
        Snapweb; and gmrender shows the old session's state (plan step 4).
      - Seen on the way: `No handler for stream command stream_id=dms-b96b…`
        at 17:24:09: Play in a Snapweb page still showing a stream of the
        daemon before. Harmless.
      - Volume (the user): Snapweb, the control point and pavucontrol are in
        step for room 1 (`pulsesink`); for room 2 (`pipewiresink`) Snapweb's is
        apart, as expected (its volume patch). In the devcontainer, a
        `Client.SetVolume` over TCP reached a WebSocket controller as
        `Client.OnVolumeChanged`, but twice (a duplicate notification, harmless).
      **Host test 23 passed** (all seven steps).

24. **Rooms with their names, each in a group of its own** (2026-12-03; Snapweb for
    DLNA, steps 2 and 3). `make install && make dlna-build` (no host test running),
    stop an old daemon, then the standard DLNA test. The rooms' Snapcast clients
    are new (new ids), so Snapweb shows them as new clients.
    1. **Names and ids:** play an item on each room. Snapweb shows the rows "room
       1" and "room 2" (not `blacksnapper`); a row's details show the room's UUID
       as ID (`6a1c4e2f-…-1c01`, `…-1c02`). The `curl … Server.GetStatus` of test
       23 shows the same (`config.name` is the room's name).
    2. **Stable ids:** stop both rooms, start room 2 first, then room 1: the ids
       stay with their rooms (before, the first one connected got the bare MAC).
       Room 1's volume in Snapweb is still its own.
    3. **A rename stays:** rename room 1 in Snapweb ("Küche"), play another item
       on it: the name stays (`display-name` is set only when there is none).
    4. **Grouped in Snapweb:** put both rooms into one group in Snapweb (a
       group's menu, "Clients"), playing the same item. Then play another item
       on room 2 only: room 2 leaves the group (`daemon.log`: nothing; room 2's
       `GST_DEBUG=snapcast*:4`: `Left a shared group, to join the session
       alone`), and room 1 plays on its item, unmoved.
    - **Result, 2026-12-04: steps 2–4 passed; step 1 open.** `daemon.log`: each
      room says hello with its own id (`…1c01`, `…1c02`) on every connect, no
      warnings or errors in any log. Snapweb showed "room 1", but **"gmediarender"
      for room 2** (on `pipewiresink`, with `--gstout-pipewire-titles`). Not
      explained yet: Snapweb shows `config.name` (or the host name,
      `blacksnapper`), PipeWire can't reach it, and the only `Client.SetName` comes
      from `snapsrc`'s `display-name`, which gmrender sets to `-f` ("room 2",
      its startup line). "gmediarender" is gmrender's default `-f`, and the name
      pavucontrol shows in bold for every gmrender (test 16). To check in test
      25: the `curl … Server.GetStatus` of test 23 while both rooms play (room
      2's `config.name`), and room 2 with `GST_DEBUG=snapcast*:4` (`Named the
      client … name=…`).

25. **A room moved in Snapweb follows, and its control point shows it**
    (2026-12-03; Snapweb for DLNA, step 4; dms `c917701`, gmrender `9cff87b`).
    `make install && make dlna-build` (no host test running), stop an old
    daemon, then the standard DLNA test with Snapweb (test 23).
    1. **Two sessions:** play item A on room 1 and item B on room 2. Snapweb
       shows two `dms-…` streams, each with its title.
    2. **Move room 1 to B's stream** in Snapweb (its group's menu, stream B).
       Room 1 now plays B, in sync with room 2. Room 1's gmrender log shows
       `The room moved to stream dms-… (http://…/res?path=…)`, and its
       `GST_DEBUG=snapcast*:4` shows `The group moved to another stream:
       following it`.
    3. **Room 1's control point** shows item B: its title (and artist), and the
       transport's URI is B's `/res` URL. Its position is B's.
    4. **Control from room 1** goes to B: Pause in room 1's control point
       pauses both rooms, and Play resumes both.
    5. **Stop and Play on room 1** rejoins B (not A): `curl … Server.GetStatus`
       (test 23) shows room 1's group on B's stream again.
    6. **A's session** pauses after 5 s with nobody listening (`daemon.log`:
       `unheard`, test 22) and closes later.
    - **Result, 2026-12-04: steps 1, 2, 3 and 6 passed (from the logs); 4 and 5
      not in the logs.** Room 1 on A (`dms-b96b…`), room 2 on B (`dms-1beb…`),
      room 1 moved to B in Snapweb at 14:07:33: room 1's log `The room moved to
      stream dms-1beb… (…02+Cieli+del+nord.flac)`, its transport URI B's `/res`
      URL, its position B's (1:22 at 14:08:11, B had played 24 s before), and A
      `unheard` 5.6 s later. After the move, room 1's log has no Pause, Play or
      Stop until 14:08:11 (the end of the run), so steps 4 and 5 still need a
      run. **Found:** for 0.9 s after the move, room 1's control point showed
      **A's title** with B's URL (gmrender re-sent its last tags, which were A's;
      B's tags came 0.9 s later through the pipeline). Fixed in gmrender: on a
      move it takes the title, artist and album from `snapsrc`'s message. Also
      changed: `daemon.log`'s `Stream listeners` lines name the stream (they
      didn't, which made this run hard to read). Room 2's name: the server has
      `config.name` 'room 2' (`curl`), yet Snapweb showed "gmediarender" (test
      24, open).
    - **Rerun, 2026-12-04 (13:15–13:23 UTC; gmrender and the daemon not yet
      rebuilt): steps 1–4 and 6 passed, 5 to be confirmed.** Snapweb showed
      "room 1" and "room 2" (a new server: it had stopped with the last session,
      so test 24's "Küche" was gone too; renames don't survive a server restart).
      Room 1 on `dms-1beb…`, room 2 on `dms-b96b…`; room 1 moved at 13:17:34;
      `dms-1beb…` `unheard` 5.3 s later, closed after 120 s, removed 60 s after
      that. Pause and Play from room 1's control point (13:17:48, 13:17:51)
      reached the helper of `dms-b96b…`, and room 2 followed (`PAUSED_PLAYBACK`,
      `PLAYING`). Step 5: room 1 stopped at 13:19:21, but then its control point
      sent a new URI (`03 Visioni`, 13:19:50), not a plain Play, so the rejoin of
      B isn't in the log. The stale title showed again (old gmrender, 1 s).
      **Deferred (the user, 2026-12-04):** step 5 (Stop, then a plain Play on the
      moved room rejoins B), and the moved room's title with the rebuilt gmrender
      (`3717c64`), in a later host run.

26. **The relay, without Snapcast** (2026-12-04; gmrender branch `aanno/relay`,
    `docs/dlna/dlna-design.md` "Alternative: a relay in gmrender", "Built"; usage: gmrender's
    `INSTALL.md`). The branch is upstream master plus the relay, without the Snapcast
    code: there is no `--snapcast-sessions`, and the rooms play the plain files, in
    step but not in sync.
    - **Setup:**
      1. `cd dlna/gmrender-resurrect && git checkout aanno/relay && cd ../..`, then
         `make dlna-build` (no host test running).
      2. dms as in the standard setup, but without `-snapcastStream`.
      3. The rooms without `--snapcast-sessions`:
         - room 1 is the master: add `--relay --relay-to "room 2"`, so that other
           renderers on the LAN stay out (step 8 tries without it);
         - room 2 is plain.
         - Logs: `target/dlna-logs/relay-room1.log` and `relay-room2.log`.
      4. **Afterwards:** `git checkout aanno/fixes` in `dlna/gmrender-resurrect`
         and `make dlna-build`, before any Snapcast test.
    1. **Follow:** BubbleUPnP on room 1 plays an album. Room 2 plays the same track
       (by ear: within a second or so). Room 1's log: `Relaying to room 2`, `room 2
       joins`.
    2. **Controls:** Pause, Play and Seek (the slider) on room 1; room 2 follows each.
       At the end of a track (or with BubbleUPnP's "next"), both play the next one.
    3. **Volume per room:** room 1's volume in BubbleUPnP leaves room 2's alone.
    4. **Room 2's own Stop sticks:** stop room 2 from a second control point. It stays
       stopped while room 1 plays on (room 1's log: `room 2 leaves the group: stopped
       by its own control point`). At room 1's next track, room 2 joins again.
    5. **A busy room is left alone:** the second control point plays another item
       on room 2. At room 1's next track, room 2 keeps its own (`room 2 is busy
       (PLAYING), left alone`). Then stop room 2 from its control point. It is
       idle now, and not in the group, so it **joins right away**, at room 1's
       position (`room 2 is idle while the master plays: it joins now`, `to the
       master's position …`).
    6. **A late joiner:** quit room 2's gmrender (Ctrl-C) while room 1 plays, and
       start it again. Within a few seconds it plays room 1's track, at room 1's
       position.
    7. **Stop on room 1 stops both.**
    8. **Two masters, and `--relay` alone:**
       - Restart room 2 with `--relay` added. Both logs show an error: room 1
         `room 2 … relays too, but started later: it stops relaying, and follows
         this renderer`, room 2 `room 1 … relays too, and started first`. Room 2
         still plays along with room 1. Quit room 1: room 2's log shows `… said
         goodbye: this renderer relays again`. (Changed 2026-12-04, gmrender
         `e58cd1d`; before, the two left each other out.)
       - Then restart room 1 with `--relay` alone (no `--relay-to`, room 2 plain
         again). Room 1's log lists every renderer it found (`Relaying to …` or
         `Not relaying to …`). An idle renderer on the LAN (a TV, a speaker) would
         join too: note which ones, and leave them out with `--relay-except` if
         needed.
    - **Result, 2026-12-04 (15:34–15:43 UTC, logs `room1.log`, `room2.log`):
      steps 1–4 and 7 passed, 5 passed after a fix, 6 and 8 not run yet.**
      - Room 1 ran with `--relay` alone and found only room 2 (15:34:55); no
        other renderer on the LAN showed up.
      - 1: room 2 joined at room 1's first item (15:36:10).
      - 2 and 3: Pause, Play and the next track followed; the volume stayed per
        room.
      - 4: room 2's own Stop (15:39:51) stuck (`leaves the group: stopped by
        its own control point`, 15:39:57). Room 2 joined again at room 1's next
        item.
      - 5: room 2's own item was left alone (`room 2 is busy (PLAYING), left
        alone`, 15:41:34). But after room 2 was stopped (15:42:34), it waited for
        room 1's next track (15:42:55) instead of joining right away.
        **Bug, fixed in gmrender `2e33613`:** the mark "stopped by its own
        control point" from step 4 stayed while room 2 played its own items.
        Playing something of its own now clears it, and a unit test covers the
        sequence. To be confirmed in the rerun.
      - Left for a rerun: 5's last part with the fix, 6, 8.
    - **Rerun, 2026-12-04 (15:52–15:54 UTC; gmrender `2e33613`): 5, 6 and 8
      passed, and 8 found a design flaw.**
      - 5 and 6: room 2, plain, joined room 1's current track at once (15:53:40,
        at 0:00:33.7).
      - 8: room 2 restarted with `--relay` (15:54:03), and the two left each other
        out, as built, so room 2 didn't play along. The user expected the second
        relay to act as if it had no `--relay`. **Changed (gmrender
        `e58cd1d`):** the relay that started later steps down and follows, and
        relays again when the first one says goodbye. Tested in the devcontainer;
        8's first part to be rerun on the host.
    - **Rerun of 8's first part, 2026-12-04 (16:01 UTC; gmrender `e58cd1d`):
      passed.** Room 2, started later with `--relay`, stepped down (room 1:
      `room 2 … relays too, but started later: it stops relaying, and follows
      this renderer`, 16:01:28) and joined room 1 (16:01:45). **Test 26 passed.**

27. **Play after Pause and a Seek while paused** (2026-12-05; `docs/claude/memory.md`,
    "Play after Pause and Seek doesn't resume"). In test 26's last run, BubbleUPnP
    paused room 1 and moved the slider while paused; both rooms went to 0:03:25. Then
    Play did nothing, and room 1's log had no trace of it. A paused gmrender logs
    nothing, and gmrender doesn't log incoming requests by default. So the log can't
    tell "Play never arrived" from "room 1 hangs". This test tells them apart.
    - **What is known:** in the devcontainer (2026-12-05: `file://` URL,
      `fakesink`, no BubbleUPnP) the sequence works with the relay: Play resumes
      on both rooms. So the cause lies in what only the host has: HTTP from dms,
      `pulsesink`/`pipewiresink`, or BubbleUPnP.
    - **Setup:**
      1. gmrender on branch `aanno/relay`. Build it with request logging (no host
         test running):

         ```sh
         make dlna-build GMR_CPPFLAGS=-DENABLE_ACTION_LOGGING
         ```

         Every request is now logged with its XML: `Action 'Play'; Request: …`
         when it starts, `Action 'Play' OK` when it is done. The logs grow fast
         (BubbleUPnP asks for the position every second).
      2. dms, room 1 (with `--relay`) and room 2 (plain), as in test 26, with the
         `scripts/test-term*.sh` scripts (logs `target/dlna-logs/room1.log`,
         `room2.log`).
      3. A fifth terminal, at the repository root, with the rooms' addresses, as
         gmrender logs them at startup:

         ```sh
         ROOM1=$(grep -o 'Registered IPv4 [0-9.:]*' target/dlna-logs/room1.log | tail -1 | cut -d' ' -f3)
         ROOM2=$(grep -o 'Registered IPv4 [0-9.:]*' target/dlna-logs/room2.log | tail -1 | cut -d' ' -f3)
         C=scripts/upnp-ctl.sh
         $C "$ROOM1" state; $C "$ROOM2" state     # each prints e.g. "NO_MEDIA_PRESENT (12 ms)"
         ```

         `scripts/upnp-ctl.sh` sends one request, as a control point would, and
         waits at most 5 s (`TIMEOUT=…`). `NO ANSWER within 5 s: the renderer hangs`
         means just that. `scripts/upnp-ctl.sh` alone lists the actions.
    1. **With BubbleUPnP, as before:** play an album on room 1, Pause, move the
       slider while paused, then Play. If it resumes, repeat a few times (also: two
       slider moves while paused). If it doesn't:
       - `$C "$ROOM1" state`:
         - an answer (`PAUSED_PLAYBACK`): room 1 is fine.
         - `NO ANSWER`: room 1 hangs. Go to step 4 now, before anything else.
       - `grep -n "Action 'Play'" target/dlna-logs/room1.log | tail -3`:
         - no line after the Seek: Play didn't come in. Either BubbleUPnP didn't
           send it, or it waits for a lock that a hung request holds (then the
           `state` above found no answer either).
         - `Action 'Play'; Request` without a matching `Action 'Play' OK`: Play
           hangs inside gmrender: step 4.
       - Is the last `Action 'Seek'` followed by `Action 'Seek' OK`? If not, the
         Seek hangs, not the Play.
    2. **Without BubbleUPnP**, the same steps by script. Take the URL of the item
       room 1 played last (any long track; the Seek target must lie inside it):

       ```sh
       URL=$(grep -o 'CurrentTrackURI: http[^ ]*' target/dlna-logs/room1.log | tail -1 | cut -d' ' -f2)
       $C "$ROOM1" uri "$URL"; $C "$ROOM1" play; sleep 10
       $C "$ROOM1" pause;  $C "$ROOM1" state          # PAUSED_PLAYBACK
       $C "$ROOM1" seek 0:03:25; $C "$ROOM1" state    # PAUSED_PLAYBACK
       sleep 5
       $C "$ROOM1" play;   $C "$ROOM1" state          # PLAYING
       sleep 3; $C "$ROOM1" pos; $C "$ROOM2" pos      # both a little after 0:03:25
       ```

       Each line prints `OK` (or the state or position) and the time it took.
       Expected: no `NO ANSWER`, both rooms play on after 0:03:25.
    3. **Without the relay:** restart room 1 without `--relay` (room 2 then
       doesn't follow, which is expected), and run step 2 again on room 1 alone.
       It hangs only with the relay: the relay's bug. It hangs here too: upstream
       gmrender or GStreamer.
    4. **If a renderer hangs: stack traces.** While it hangs (no Ctrl-C before),
       once `sudo dnf install gdb`, then:

       ```sh
       for p in $(pgrep -x gmediarender); do
         echo "=== $p: $(tr '\0' ' ' < /proc/$p/cmdline | cut -c1-80)"
         sudo gdb -p "$p" -batch -ex 'thread apply all bt' 2>&1
       done > target/dlna-logs/gmr-stacks.txt
       ```

       `sudo`, because Fedora lets only root attach to a process it didn't start.
       gmrender's own frames have names and lines (the build has `-g`). If gdb
       offers to download debug info for GLib or GStreamer, say yes. The file
       shows which thread waits on which lock, and who holds it.
    - **Afterwards:** `make dlna-build` without `GMR_CPPFLAGS` builds gmrender
      without request logging again. Copy the logs (and `gmr-stacks.txt`) aside
      first.
    - **Run, 2026-12-05 (11:08–11:16 local, logs `room1.log`, `room2.log`, with
      request logging; a `state` loop for both rooms): no hang, but no Seek
      either, so the original sequence is still to be tried.** Every request got
      an answer within 40 ms, and every Pause and Play from BubbleUPnP reached room 1.
      What the user saw instead (BubbleUPnP's Pause paused room 1 only, from the
      first Pause on):
      - 11:10:43: BubbleUPnP plays track 01 on room 1. Its URL has dms's **IPv6**
        address (`http://[fd0d:…]:1338/res?path=…01…`). Room 2 joins.
      - 11:11:02: a second control point (by its URL most likely YAACC, to be
        confirmed) sends room 2 `SetAVTransportURI` with the same track at dms's
        **IPv4** address, and Play. Room 2 restarts track 01 from 0:00.
      - 11:11:03: room 1's relay: `room 2 leaves the group: it plays something of
        its own`, as designed (the URL differs from the one it sent). From then on,
        room 1's Pause and Play no longer reach room 2 (11:11:16, 11:11:31, 11:12:03,
        11:12:11).
      - 11:11:40 and 11:11:51: YAACC pauses and resumes room 2. Because room 2 had
        left the group, it stayed independent of BubbleUPnP.
    - **Second run, 2026-12-05 (11:20–11:23 local): no hang; the Seek was done while
      playing, not while paused (Pause 11:22:42, Play 11:22:45, Seek 11:22:47).**
      - Seeks (0:03:39, 0:04:26, 0:02:04), Pause, Play, the end of a track and the
        next track: room 2 followed each.
      - 11:21:44: YAACC sent room 2 track 01 again (IPv4 address): room 2 left the
        group, as in the first run. YAACC stopped it at 11:22:12; it joined again at
        once, at room 1's position (the first Seek was lost, `71.0 s off`, and the
        second one took).
      - 11:20:09–11:20:12: room 1 found room 2 before room 2 had started (an old
        announcement), dropped it, and found it again. Harmless.
      - **Changed (gmrender `12c6b01`):** URLs that differ only in the host name the
        same item, so room 2 stays in the group. A room in the group more than 2 s
        off room 1's position is sent room 1's position (at most twice per item).
    - **Rerun with `12c6b01`** (`make dlna-build GMR_CPPFLAGS=-DENABLE_ACTION_LOGGING`):
      1. BubbleUPnP plays on room 1; then YAACC plays the same track on room 2.
         Room 1's log: `room 2 plays the master's item, but … s off` and `room 2: to
         the master's position …`, and no `leaves the group`. Room 2 is back in step
         within about 5 s.
      2. BubbleUPnP's Pause and Play then reach both rooms.
      3. Still open: Pause, then move the slider **while paused**, then Play.
    - **Third run, 2026-12-05 (11:32–11:36 local; gmrender `12c6b01`): passed, as the
      user expected; no hang.**
      - Room 2 followed every Pause, Play and Seek (five Seeks), and two track
        changes.
      - 11:35:26: YAACC played *another* track on room 2 (04 while room 1 played
        03): room 2 left the group, correctly. After YAACC's Stop (11:35:49) it joined
        at once, at room 1's position (first Seek lost, the second took), and
        followed the next Pause.
      - Not exercised: the same track from YAACC (`plays the master's item, but …
        s off` doesn't appear; BubbleUPnP used dms's IPv4 address this time). The
        unit test covers it.
      - Again no Seek **while paused**: every Seek came after the Play (e.g. Play
        11:34:19, Seek 11:34:20). Over three runs the 2026-12-04 hang didn't come
        back.
      - 11:33:28–33: `Can't read the description http://127.0.0.1:58645/…` (also
        10.0.0.2, 10.184.152.6): another UPnP device on the host announced
        addresses that don't answer. Harmless; the relay tries it again on its next
        announcement.
    - **Scripted Seek while paused, 2026-12-05 (11:40–11:41 local): passed. Test 27
      passed.** BubbleUPnP's UI doesn't allow a Seek while paused, so step 2's script
      did it: Pause 11:40:58.51, Seek 0:03:25 at 11:40:58.54, Play 11:41:03.61. Both
      rooms paused, went to 0:03:25, and played on from there (0:03:26 at 11:41:04
      and 11:41:03). No hang. The 2026-12-04 hang is not reproducible; it remains
      unknown what sent that Seek while paused and why no Play arrived.

28. **The relay with Snapcast sessions** (2026-12-05; gmrender branch
    `aanno/fixes-and-relay`, a test merge of `aanno/relay` into `aanno/fixes`;
    gmrender's `README-snapcast.md`, "With the relay"). Room 1 relays; both rooms
    play Snapcast sessions. So the rooms are **in sync** (one session, one clock), not
    only in step as in test 26. While room 1 plays a session, its Pause and Seek
    reach room 2 through the session. The relay then forwards neither, so that room 2
    doesn't pause or jump twice (`controls_are_shared()`). Play, Stop and the items
    are still forwarded.
    - **Setup:**
      1. gmrender on the test branch, built with request logging, so that room 2's log
         shows which requests the relay sends it (no host test running):

         ```sh
         git -C dlna/gmrender-resurrect checkout aanno/fixes-and-relay
         make dlna-build GMR_CPPFLAGS=-DENABLE_ACTION_LOGGING
         ```

      2. The standard DLNA setup (above), with the daemon in terminal 0, and:
         - dms **with** `-snapcastStream` (in `scripts/test-term1-dms.sh`, put the
           commented-out `-snapcastStream …` line back before the `2>&1` line);
         - room 1 with `--relay --snapcast-sessions` (in
           `scripts/test-term2-room1-pa.sh`, add `--snapcast-sessions` next to
           `--relay`);
         - room 2 with `--snapcast-sessions` only, no `--relay` (in
           `scripts/test-term3-room2-pw.sh`, add it next to `--logfile stdout`).
      3. **Checks at startup:** both rooms log `Asking servers for Snapcast sessions`;
         room 1 logs `Relaying to room 2`.
      4. A fifth terminal for the checks (`state`, `pos` as in test 27):

         ```sh
         ROOM1=$(grep -o 'Registered IPv4 [0-9.:]*' target/dlna-logs/room1.log | tail -1 | cut -d' ' -f3)
         ROOM2=$(grep -o 'Registered IPv4 [0-9.:]*' target/dlna-logs/room2.log | tail -1 | cut -d' ' -f3)
         C=scripts/upnp-ctl.sh
         # what the relay sent room 2 (only the actions, not BubbleUPnP's position polling)
         r2() { grep -E "Action '(SetAVTransportURI|SetNextAVTransportURI|Play|Pause|Stop|Seek)';" target/dlna-logs/room2.log | cut -c1-80 | tail -${1:-5}; }
         ```

    1. **One session, in sync:** BubbleUPnP plays an album on room 1. Room 2 joins.
       - Both logs: `Session snapcast-tcp://… for http://…`, with **the same stream**
         in both URLs (`…/dms-…?…`).
       - Room 1: `room 2 joins`. `r2` shows `SetAVTransportURI` and `Play`.
       - By ear: no echo between the rooms (test 26 had up to a second).
    2. **Pause and Play:** Pause on room 1 in BubbleUPnP, wait a few seconds, then Play.
       - Both rooms pause and resume together. Room 2's log: `Session playing ->
         paused` and back, without a request of its own.
       - `r2`: **no `Pause`** since step 1. A `Play` is there (forwarded; harmless,
         the session plays already).
       - `$C "$ROOM2" state` while paused: `PAUSED_PLAYBACK` (room 2 shows the
         session's state).
    3. **Seek:** move the slider on room 1.
       - Both rooms jump **once** to the new position (listen for a second jump about
         a second later: that would be a forwarded Seek).
       - `r2`: **no `Seek`**. `$C "$ROOM1" pos; $C "$ROOM2" pos`: the same position,
         within a second.
       - Room 1's log has no `room 2 plays the master's item, but … s off`: no
         realignment in a session.
    4. **The next track:** at the end of a track (or BubbleUPnP's "next"), both rooms
       play the next one, again in one session (the same stream in both `Session …`
       lines). `r2`: `SetNextAVTransportURI` or `SetAVTransportURI`, as BubbleUPnP
       sent room 1.
    5. **Volume per room:** room 1's volume in BubbleUPnP leaves room 2 alone (and
       Snapweb shows each room's own volume).
    6. **A late joiner:** quit room 2's gmrender (Ctrl-C) while room 1 plays; start it
       again.
       - Within a few seconds it plays along, in sync, at room 1's position.
       - Room 1: `room 2 is idle while the master plays: it joins now`, and **no**
         `to the master's position` (the session gives the position; a Seek would
         move room 1 too). `r2`: `SetAVTransportURI`, `Play`, no `Seek`.
    7. **Stop on room 1 stops both.** `r2`: `Stop`. `$C "$ROOM2" state`: `STOPPED`.
    8. **A room without sessions (a known limit, to confirm):** restart room 2
       without `--snapcast-sessions` while room 1 plays.
       - Expected: room 2 joins and plays the **file** from the start of the track,
         out of step. Room 1's Pause and Seek don't reach it (`r2`: no `Pause`, no
         `Seek`). Room 1's Stop does.
       - That is why every room needs `--snapcast-sessions` with the relay
         (gmrender's `README-snapcast.md`, "With the relay", "Limit"). Note if it
         behaves otherwise.
    9. **Room 1 (the master) restarts** (added 2026-12-05, gmrender `fb11dba`; build
       the test branch again first). Both rooms play in one session; quit room 1
       (Ctrl-C) and start it again. Room 2 plays on meanwhile.
       - In BubbleUPnP, play a track on room 1 (another one than before, or the
         same). Room 1's log: `room 2 plays what this relay sent it: it stays in
         the group`, not `room 2 is busy (PLAYING), left alone`. Both rooms play
         the new track in one session; Pause on room 1 pauses both.
       - If room 1 plays already when room 2 is checked (within 5 s): `room 2
         plays what this relay sent it before: it joins now`.
       - The same track again: either line above, or `room 2 plays the master's
         item: in the group again`.
       - In room 2's log, the `SetAVTransportURI` request now carries the mark:
         `<desc id="relay" nameSpace="urn:gmrender-resurrect:relay">uuid:…01</desc>`
         (escaped, as `&lt;desc …`).
    - **Afterwards:**
      - Copy the logs aside (`room1.log`, `room2.log`, `dms.log`, and `daemon.log`
        as in the standard setup).
      - `make dlna-build` without `GMR_CPPFLAGS` builds gmrender without request
        logging again.
      - The gmrender checkout stays on `aanno/fixes-and-relay` until the merge
        decision. For a Snapcast test without the relay, take `--relay` out of
        room 1's script.
    - **Run, 2026-12-05 (13:38–13:44 local, logs `room1.log`, `room2.log`,
      `dms.log`, with request logging; room 1 `pulsesink`, room 2 `pipewiresink`):
      steps 1–5 passed. 6–8 are open.**
      - 1: room 1 relays to all renderers (`--relay` alone) and found only room 2.
        At 13:40:56 both rooms played track 01 in the **same session**
        (`dms-b96b71cf9e0b`; dms: one helper, the second request `reused=true`).
        Room 1 logged `room 2 joins`; room 2 got `SetAVTransportURI` and `Play`.
      - 2: Pause at 13:41:13.847. Room 2 was paused by the session 2 ms later
        (`Session playing -> paused`) and got **no `Pause`** request. Play at
        13:41:20.057 was forwarded (room 2: `Session command play`, harmless). The
        same at 13:42:17/18.
      - 3: Seeks to 0:03:52 (13:41:24.53) and 0:04:43 (13:41:44.96). Room 2 got **no
        `Seek`**, and its position followed through the session (0:03:51 at
        13:41:24.59; 0:04:42 at 13:41:45.09). No realignment (`… s off`) in room
        1's log.
      - 4: the track ended in both rooms at 13:42:06.9 (`Session ended`).
        BubbleUPnP then sent Stop, `SetAVTransportURI` (track 02) and Play to room
        1 (13:42:08; no `SetNextAVTransportURI`, so a gap of about 1.5 s); the relay
        forwarded all three. Both rooms joined the new session `dms-1beb47250b8a`.
      - 5: 36 `SetVolume` requests on room 1, none on room 2: the volume stays per
        room. Room 2 (`pipewiresink` without the volume patch) logs `Session
        volume: applied by snapsrc`, as expected.
    - **Steps 6 and 7 (13:44–13:47, logs lost: the scripts' `tee` overwrote them at
      the next restart; they append now): passed, by the user's account.**
    - **A restart of room 1, the master (13:58–14:01, logs appended): a design gap.**
      - Before: both rooms in session `dms-80486db3d92f` (track 07), in sync.
      - 14:00:3x: room 1 quit (Ctrl-C). Room 2 played on in the session (nothing
        stopped it).
      - 14:00:37: room 1 restarted and found room 2 at once. BubbleUPnP sent it
        track **08** (14:00:39).
      - The relay: `room 2 is busy (PLAYING), left alone` (14:00:39, and again for
        track 09 at 14:00:53). The new process doesn't know that it sent room 2 its
        item, so it takes room 2's music for room 2's own. **So the rooms played
        different tracks** (not in sync), and room 1's Pause (14:00:42) paused only
        room 1 (the user: "problems to pause"). Room 2 would have rejoined only once
        its own track ended.
      - The fix agreed on earlier (a follower that plays the master's item counts as
        in the group) wouldn't have helped: room 1 came back with another track.
    - **Also seen: a Stop/Play loop on track 07 (13:59:43–14:00:02).** BubbleUPnP sent
      Stop about 2 s after each Play, then the same track again 2 s later, five
      times, until a Pause at 14:00:02. URIs and states were as sent. Each Stop took
      the rooms out of the session, but the session played on, so each Play rejoined
      it further on (0:00:01, 0:00:04, 0:00:09, 0:00:13, 0:00:17). **The user pressed
      Pause (and Play) there: BubbleUPnP sent Stop instead of Pause**, five times,
      then Pause from the sixth press on. Why is open. It came after two Stops
      (13:59:38/39) and a new track; the other Pauses in the run went out as Pause.
      With a session, Stop and Play doesn't pause: the session plays on meanwhile.
    - **Fixed (gmrender `fb11dba`, on `aanno/relay` as `ae77ba8`):** the relay marks
      the items it sends (a `<desc>` with its UDN in the DIDL-Lite metadata). A
      restarted master recognizes a follower that plays a marked item as its own;
      as a fallback, also one that plays the master's current item. Step 9 tests it.
    - **Step 9, 2026-12-05 (14:28–14:29 local, gmrender `fb11dba`): passed.** Both
      rooms played track 03 in one session (14:28:05). Room 1 restarted at 14:29:05;
      room 2 played on. At 14:29:07 BubbleUPnP sent room 1 Stop and **track 04**
      (it moved on in its queue by itself, as at 14:00:39 before). Room 1's relay:
      `room 2 plays what this relay sent it: it stays in the group`; both rooms
      played track 04 in one session, and Seek (14:29:18) and Pause (14:29:23)
      reached both through it.
    - **Step 8, 2026-12-05 (14:34–14:36 local): as expected, the known limit.** Room
      2 without `--snapcast-sessions` got the plain file (`Set uri to 'http://…01…'`)
      while room 1 played the session. Room 1's Pauses (14:35:05, 14:35:47) and Seek
      (14:35:43) didn't reach room 2; Play (14:35:23) and Stop (14:35:58) did.
      **Test 28 passed** (all nine steps).
29. **The standalone relay, `dlna-relay`** (2026-12-05; `docs/claude/memory-old-relay-2026-12-12.md`, steps 1
    and 2). A control point of its own: it watches a master renderer and drives the
    followers, deducing the commands from the master's events and position. The
    rooms play the plain files, in step but not in sync (as in test 26). This test
    measures the inference with real control points and other masters.
    - **Setup:**
      1. On the host: `make install` (the relay, on PATH) and `make dlna-build` (the
         forks; until 2026-12-13 it also linked `target/dlna/dlna-relay`). No
         devcontainer build during the test.
      2. The standard DLNA setup, without Snapcast:
         - dms without `-snapcastStream`;
         - both rooms without `--snapcast-sessions` and **without `--relay`**. Two
           relays would fight over room 2. In `scripts/test-term2-room1-pa.sh`,
           take `--relay` out.
      3. A fifth terminal for the relay; its log goes to
         `target/dlna-logs/dlna-relay.log`:

         ```sh
         dlna-relay list
         dlna-relay run "room 1" --follower "room 2" -v \
             2>&1 | tee target/dlna-logs/dlna-relay.log
         ```

         Checks: `list` shows both rooms (and other renderers on the LAN). The relay
         logs `following follower="room 2"` and `subscribed master="room 1"`.
      4. A sixth terminal for the checks: `ROOM1`, `ROOM2` and `C` as in test 28.
         `$C "$ROOM1" pos; $C "$ROOM2" pos` compares the positions.
    1. **Follow:** BubbleUPnP on room 1 plays an album. The relay logs `command:
       SetUri` and `command: Play`, then `SetAVTransportURI …` and `Play` for room 2.
       Room 2 plays the same track; by ear, within about a second.
    2. **Pause, Play, Stop:** each on room 1 in BubbleUPnP, a few seconds apart.
       Room 2 follows each. The log has `command: Pause`, `Play` and `Stop`, never
       `EndOfTrack` for a Stop.
    3. **Seek:** with the slider, a big jump and a small one (2–3 s), forward and
       back. The log has `command: Seek { to: …, jump_secs: … }` within a poll
       interval (1 s). Room 2 jumps there. A jump under 1.5 s is expected to be
       missed (`--seek-threshold-ms`). Note which jumps were found.
    4. **The next track:** at the end of a track (or BubbleUPnP's "next"). The log
       shows `SetNextUri` and `NextTrack`, or `EndOfTrack` and then `SetUri` and
       `Play`; note which. Room 2 plays the next track too.
    5. **The delicate case: Stop and Play in quick succession** (under a second, if
       BubbleUPnP allows). Does the log have both `Stop` and `Play`, and does room 2
       play on? Note what the events showed (the `event` lines).
    6. **A late start:** stop the relay (Ctrl-C) while room 1 plays, and stop room 2
       with `$C "$ROOM2" stop`. Start the relay again. Within about 2 s, room 2 plays
       room 1's track at room 1's position: `aligning the followers with the
       master`, then `Seek …` for room 2. `pos` on both: within a second.
    7. **Another master:** BubbleUPnP's own renderer on the phone ("Local renderer"),
       or a TV or speaker, if there is one. `dlna-relay observe
       "<its name>" -v` first, then `run "<its name>" --follower "room 1"
       --follower "room 2"`, and steps 1–5 again. For the decision: which events it
       sends (a renderer that sends none breaks the relay), and whether its `RelTime`
       has fractions.
    - **Afterwards:** put `--relay` back into `scripts/test-term2-room1-pa.sh` if
      wanted. Keep `target/dlna-logs/dlna-relay.log` for the results.
    - **Runs, 2026-12-11 (14:40–15:25 local; room 1 `pulsesink`, room 2
      `pipewiresink`; BubbleUPnP; gmrender with request logging from the second run):
      steps 1–4 and 6 passed, step 5 not reproducible, step 7 half done.**
      1. Room 2 got every command 1–43 ms after room 1's event (one `Play` 87 ms).
      2. Pause, Play and Stop followed; a Stop was never taken for `EndOfTrack`.
      3. Nine jumps found, all forward, 49–253 s (one while paused), each at the next
         poll (up to 1 s late). Small and backward jumps were not tried. After two
         Seeks, both rooms reached the end of the track 61 ms apart.
      4. BubbleUPnP never sends `SetNextAVTransportURI`: at the end of a track gmrender
         goes to STOPPED with an empty URI (`EndOfTrack`), and BubbleUPnP sends the
         next item 1–2 s later, always as `Stop` → `SetAVTransportURI` → `Play`.
      5. Not reproducible: BubbleUPnP's Play after a Stop is a new item (above). Its
         repeated commands (a second Pause while paused, Stops while stopped) change
         nothing and send no event, so the relay ignores them, rightly.
      6. Passed: room 2 started at room 1's position 1.5 s after the relay's start.
      7. Master `unke` (gmrender 0.3.1 on another machine, upstream's default UUID):
         `observe` and `run` with both rooms as followers worked (commands 0–54 ms,
         once 130 ms); `observe` and `run` were subscribed at the same time without
         trouble. Its `RelTime` has no fractions. Still open: a master that isn't
         gmrender (BubbleUPnP's local renderer, a TV).

      **Findings** (step 3 in `docs/claude/memory-old-relay-2026-12-12.md`):
      - **Out of step after Pause and Play:** after a pause of 2.8 s, room 2 was
        about a second further on than room 1 (from 0.4–1.8 s behind to 0.1–1.6 s
        ahead, read from both rooms' whole-second positions). The relay sent each
        command within 5 ms. Likely cause: the sinks (`pipewiresink` drops its queued
        audio on pause, `pulsesink` keeps it); not verified with the same sink in both
        rooms. The relay never compares positions, so the offset stays.
      - **A restarted follower is ignored** until the next item: the relay discovers
        only at its start (found with test 28's step 6 run against this relay). Late
        join and rediscovery are step 3. A restarted master would end the relay
        (`the event stream ended`, from the code; not tried).
      - **A Seek to an idle follower blocks its queue for 5 s** (the wait for the media,
        then `has not loaded its media; seeking anyway`); the Stop, item and Play
        behind it came late.
      - **Room 1 hung once** (14:42:03, not the relay): Play and Pause 11 ms apart on a
        new item; WirePlumber: `link failed: some node was destroyed before the link
        was created`; room 1's stream was never linked, gmrender answered nothing
        for 30 s (`pulsesink0: Failed to connect stream: Zeitüberschreitung`),
        pipewire-pulse: `[room 1] timeout on stream`. The process had to be killed.
        Not seen again. Next time: stack traces (test 26, step 4) and
        `wpctl set-log-level 4` before killing it.

30. **`dlna-relay` on the host: its rules, rediscovery, and Snapcast sessions**
    (2026-12-12; `docs/claude/memory-old-relay-2026-12-12.md`, "Step 3: built", "Rediscovery: built", "Snapcast
    sessions"). Test 29 checked the inference; this test checks what was built since,
    with real sinks and BubbleUPnP. Part A without Snapcast (the rooms in step), part B
    with sessions (the rooms in sync; only there may the relay send room 2 neither Pause
    nor Seek). Each step names the log lines to look for; note the times of anything odd.
    - **Setup (both parts):**
      1. gmrender on `aanno/fixes` (at least `fe29a9e`, the `X-SNAPCAST-SESSION`
         value; the submodule was switched there on 2026-12-12), built **on the host**
         with request logging, so that room 2's log shows what the relay sends it:

         ```sh
         git -C dlna/gmrender-resurrect log --oneline -1    # fe29a9e or later
         make dlna-build GMR_CPPFLAGS=-DENABLE_ACTION_LOGGING
         ```

         No devcontainer build during the test.
      2. The standard DLNA setup, both rooms **without `--relay`** (`dlna-relay` is the
         relay; `aanno/fixes` has no `--relay` anyway). **Both rooms log with `tee -a`**:
         the rooms are restarted in A5–A9 and B5–B7, and a plain `tee` overwrites the
         log at each start (room 1's log before its restart in the first run of A8 was
         lost so).
      3. A fifth terminal for the relay (its log is appended, so part A and part B end
         up in one file; restart it the same way when a step says so):

         ```sh
         dlna-relay run "room 1" --follower "room 2" -v \
             2>&1 | tee -a target/dlna-logs/dlna-relay.log
         ```

      4. A sixth terminal for the checks:

         ```sh
         ROOM1=$(grep -o 'Registered IPv4 [0-9.:]*' target/dlna-logs/room1.log | tail -1 | cut -d' ' -f3)
         ROOM2=$(grep -o 'Registered IPv4 [0-9.:]*' target/dlna-logs/room2.log | tail -1 | cut -d' ' -f3)
         C=scripts/upnp-ctl.sh
         # the positions of both rooms
         pp() { $C "$ROOM1" pos; $C "$ROOM2" pos; }
         # what the relay sent room 2 (not BubbleUPnP's polling)
         r2() { grep -E "Action '(SetAVTransportURI|SetNextAVTransportURI|Play|Pause|Stop|Seek)';" target/dlna-logs/room2.log | cut -c1-80 | tail -${1:-5}; }
         # what the session was told (part B): one line per Pause, Play, Seek
         dc() { grep 'helper=command' "$XDG_RUNTIME_DIR/gst-snapcast/daemon.log" | cut -c1-150 | tail -${1:-5}; }
         ```

         After a room restarts, set `ROOM1`/`ROOM2` again (the port may change).

    **Part A: without Snapcast.** dms without `-snapcastStream`, both rooms without
    `--snapcast-sessions` (as `scripts/test-term1-dms.sh`, `-term2-` and `-term3-` are
    on 2026-12-12). BubbleUPnP plays an album on room 1.

    1. **Late join:** stop the relay (Ctrl-C) and room 2 (`$C "$ROOM2" stop`), start
       the relay again. Room 2 gets item, Play and Seek (`idle while the master plays:
       it joins now`, `to the master's position …`) and plays at room 1's position;
       `pp` within about a second.
    2. **Realignment after Pause and Play** (test 29's finding: a second off after a
       pause): Pause on room 1 for about 3 s, then Play; five times. If a room is
       more than 2 s off, the relay logs `plays the master's item, but off its
       position` and seeks it, at most twice per track. Note `pp` after each; under
       2 s nothing is corrected (the known limit).
    3. **Room 2 plays its own music:** a second control point (a second BubbleUPnP, or
       tutonaut) plays another track on room 2. The relay: `leaves the group: it plays
       something of its own`. Pause, Play and a Seek on room 1 don't reach room 2
       (`r2` shows nothing new). Stop room 2's own music: within about 5 s it joins
       again at room 1's position.
    4. **Room 2's own Stop sticks:** first wait until room 2 is back in the group
       after step 3 (the relay logged its join, `r2` shows the item). A Stop while it
       is still out of the group finds an idle room, which joins at once (step 3's
       rule; run 2). Then `$C "$ROOM2" stop` while both play. The relay:
       `stopped by its own control point`. Pause, Play and a Seek on room 1 leave
       room 2 stopped. At room 1's next track, room 2 plays again.
    5. **Room 2 restarts on the same port:** Ctrl-C in terminal 3, start it again.
       Within about 10 s: `has no item any more: it joins anew`, room 2 plays at room
       1's position.
    6. **Room 2 restarts on another port:** Ctrl-C, start it with `-p 49511` instead of
       `-p 49501`. After about 10 s (three failed checks): `doesn't answer`, then
       `found at a new address` and `answers at a new address: it joins anew`; room 2
       plays at room 1's position. Afterwards back to 49501 (it moves again, the same
       way).
    7. **Room 2 switched on later:** Ctrl-C room 2 and the relay. Start the relay: it
       logs `not found yet: it follows once it answers`. Start room 2 a minute later:
       within about 5 s `following follower="room 2"`, and it joins.
    8. **Room 1 (the master) restarts**, while both play: Ctrl-C in terminal 2, start it
       again (same port), then once more with `-p 49510`. The relay: `the master
       answers again; subscribing again` (same port) or `the master answers at a new
       address; subscribing there`, then `the master has forgotten its item
       (restarted?): the followers play on`. Room 2 plays on. Pick room 1 again in
       BubbleUPnP if needed and play a track: room 2 follows. Note whether BubbleUPnP
       found room 1 again by itself. Afterwards back to 49500. A restarted master has
       no item until the control point sends one, so room 2 plays its track to the end
       and then waits: it follows at the next item (run 2: as expected).
    9. **The master is started after the relay:** Ctrl-C room 1 and the relay. Start
       the relay (`not found yet: waiting for it up to 60s`), start room 1 within the
       minute: the relay subscribes. (Without room 1, the relay ends after 60 s with
       `no renderer named "room 1" answered`.) Room 2 follows at the first item
       room 1 gets (a fresh master has none).
    10. **The relay restarts** while both play: Ctrl-C, start it again. `plays the
        master's item: in the group again`, and room 2 isn't restarted (no
        `SetAVTransportURI` in `r2`).
    11. **`--all`:** `dlna-relay list` first. **Every renderer it lists
        follows with `--all`**: give each one that isn't a room `--except "<name>"`
        (a TV would start playing). Then `run "room 1" --all --except …`: the relay
        logs `following` for room 2 only, and steps 1 and 7 work as before. With
        `--all` the relay searches every 5 s all the time, so in step 7 room 2 joins
        within about 5 s of starting (until `99c7dd2`: up to 60 s).
    12. **A master that isn't gmrender** (test 29's step 7, still open): BubbleUPnP's
        local renderer on the phone, or a TV or speaker. `observe "<its name>" -v`,
        then `run "<its name>" --follower "room 1" --follower "room 2"`, and steps 1–3
        of test 29 (follow; Pause, Play, Stop; Seek).

    **Part B: with Snapcast sessions.** Terminal 0 runs the daemon; dms with
    `-snapcastStream` and both rooms with `--snapcast-sessions` (the committed
    versions of the three scripts: `git diff scripts/` shows what to put back).
    Restart dms and both rooms, then the relay as above.

    0. **Checks at startup:** both rooms log `Asking servers for Snapcast sessions`.
       Once room 1 plays a session, the relay logs `the master's Pause and Seek reach
       every room (a Snapcast session)`.
    1. **One session, in sync:** BubbleUPnP plays an album on room 1. Room 2 joins.
       Both rooms log `Session snapcast-tcp://… for http://…` with **the same stream**
       (`…/dms-…?…`). By ear: no echo between the rooms.
    2. **Pause and Play** on room 1, a few times. Both rooms pause and resume together.
       `dc`: one `pause` and one `play` per press. `r2`: `Play`, but no `Pause`; the
       relay log (with `-v`): `in the master's session: it got it from there`.
    3. **Seek**, big and small, forward and back. Both rooms jump together. `dc`: **one
       `setPosition` per seek**, not one a second (the loop of 2026-12-12; if it shows,
       stop the relay at once and note the times). `r2`: no `Seek`.
    4. **The next track** (at the end, or BubbleUPnP's "next"): both rooms play the
       next track in one new session (the same stream name in both logs).
    5. **Room 2 restarts** (as in A5): item and Play, then `in the master's session: no
       Seek`; by ear in sync at once; `dc` shows no `setPosition`.
    6. **Room 2 without sessions** (test 28's step 8, now with this relay): restart room
       2 without `--snapcast-sessions`. It plays the file (`Set uri to 'http://…'` in
       its log) and gets the master's Pause and Seek from the relay (`r2` shows them);
       in step, not in sync. `dc`: still one `setPosition` per seek (room 1's).
    7. **Room 1's restart in a session** (as in A8): room 2 plays on in the session;
       the next track reaches both.

    - **Afterwards:** keep `target/dlna-logs/dlna-relay.log`, `room1.log`, `room2.log`,
      and copy the daemon log: `cp "$XDG_RUNTIME_DIR/gst-snapcast/daemon.log"
      target/dlna-logs/`.
    - **Run 1, part A, 2026-12-12 (11:04–11:20 local; room 1 `pulsesink`, room 2
      `pipewiresink`; BubbleUPnP): A1–A7 passed, A8 to redo.**
      - A1: `pp` 0:29 / 0:28. A2: after the pauses 1:29 / 1:29, 1:33 / 1:34, 1:42 /
        1:42. A3, A4, A6: as expected.
      - **A5: the start of the track was audible** for under a second before room 2
        jumped to room 1's position: item and Play at 11:12:30.33, the Seek at
        11:12:31.80. The relay waits until the follower plays before it seeks, because
        gmrender loses a Seek sent earlier (step 2's finding). The same holds for every
        late join.
      - **A7: about 2 s behind.** After each join Seek, room 2's whole-second position
        was steadily behind room 1's: 1 s in A1, A5, A6 and after the realignments, 2 s
        in A7 (10:17:09). Never ahead. Under the 2 s tolerance nothing is corrected; at
        11:18:00 room 2 read 2.5 s off and was realigned, and was 2 s behind again.
        Likely: the master's `RelTime` is cut to whole seconds (the relay's estimate of
        the master is about 0.5 s low on average), and the follower needs a moment after
        a Seek before it plays again, a moment its position doesn't count.
      - **A8:** room 1 was restarted (gone at 11:18:32, back at 11:18:42; the relay
        subscribed again within 0.1 s: `the master has forgotten its item (restarted?):
        the followers play on`). Room 2 played track 04 on until its end (11:19:05),
        then stopped: the restarted master had no item. At 11:19:23 BubbleUPnP sent room
        1 `Stop`, at 11:19:28 track 05 with `Play` and, 17 ms later, `Pause` (room 1's
        log: `Action 'Pause'`, from the control point, not the relay). The relay passed
        both on, so both rooms stood paused. The same Play-then-Pause 11–17 ms apart as
        in test 29's hang (14:42:03). The second restart (`-p 49510`, 11:20:46) was cut
        short. Room 1's log before 11:18:42 is lost (`tee` without `-a`).
        **The user sent neither the Stop nor the Pause** (BubbleUPnP has no stop
        button; a Stop needs an emptied playlist): BubbleUPnP sent both by itself
        after room 1 came back.
      - **Changes after run 1** (`docs/claude/memory-old-relay-2026-12-12.md`, "Host test 30"): late joins and
        realignments aim about 1 s ahead (`7cf9839`); the audible track start of A5 is
        recorded as a limit. Redo from A1.
    - **Run 2, part A, 2026-12-12 (with `7cf9839`; BubbleUPnP): A1–A11 passed (A11's
      repeat of A7 after the fix `99c7dd2`), A12 deferred.**
      - Sync: A1 `pp` 0:22 / 0:22.012; A7 1:16 / 1:15. A2: after pauses room 2 read
        1–2 s *ahead* (the sink after a resume; under the 2 s tolerance).
      - A3, A5, A6, A10: as expected.
      - **A4: room 2 joined on the current track**, not the next one. Spec order: the
        Stop reached room 2 while it was still out of the group after A3, so it was an
        idle room and joined at once (A3's rule), as designed. The step now waits for
        the join first.
      - **A8, A9: room 2 followed only after a track change** (BubbleUPnP's "next";
        the same after the port change). As designed: a restarted or fresh master has
        no item, and the relay has nothing to hand on until the control point sends
        one. Now stated in both steps.
      - A11: `list` showed room 1 (49510), room 2 and `unke`; `run "room 1" --all
        --except "unke"`. Repeat of A1: passed. **Repeat of A7: room 2 didn't join the
        current track, and the next track had problems too.** Room 2 registered at
        11:04:44 UTC and was found at the 60 s search, 11:05:36: `--all` had no
        missing follower, so the calm interval applied. By then BubbleUPnP had sent
        room 1 Play, Pause and Pause by itself on the new item, so the master stood
        paused and there was nothing to join. Fixed in `99c7dd2`: with `--all` the
        relay always searches every 5 s. **Redone with `99c7dd2`: passed**, room 2
        joined within seconds (11:15–11:17 UTC; the relay log: room 2's gmrender up
        at 11:17:19.5, found at 11:17:20.9, item and Play at once, the Seek 1.6 s
        later, after it played, to 0:00:40.660 against the master's 0:40 reading;
        before it, the room's own Stop at 11:16:52 seen at 11:16:58.7, and a forwarded
        Pause, Play, Seek and next track as in A1–A3).
      - A12: deferred (no renderer other than gmrender at hand).
    - **Run 1, part B, 2026-12-12 (12:42–12:49 UTC; room 2 controlled with yaacc):
      B1–B6 passed; room 2's restart after B6 didn't rejoin (fixed), B7 not run.**
      - B1–B4: both rooms in the same session per track (`dms-b96b71cf9e0b`, then
        `dms-1beb47250b8a`); Pause and Seek reached room 2 through the session only
        (`in the master's session: it got it from there`).
      - Extra, between B4 and B5: yaacc played track 01 on room 2 (the relay let it go:
        `plays something of its own`), then "next" to track 02, the master's item. Room
        2 got the master's session `dms-1beb47250b8a` and played in sync, not from the
        start; the relay took it back (`plays the master's item: in the group again`).
      - B5: rejoined at once, `in the master's session: no Seek`. B6: without sessions,
        item, Play and a Seek to the master's position.
      - **After B6:** yaacc stopped room 2 (13:47:36 local); the relay let it go (its
        own Stop sticks). Room 2 was restarted with sessions on its usual port 49501;
        it was down for 2.4 s (13:48:02.7–13:48:05.1), between two checks, so the relay
        never saw it gone. The new process, idle and without an item, still counted as
        stopped by its own control point, and was left out. Fixed: an idle follower out
        of the group without any item has restarted, and joins at once (gmrender keeps
        its item after a Stop). Redo: B6's Stop and restart, then B7.
    - **Run 2, part B, 2026-12-12 (13:34–13:41 UTC; with `b7d0c1e`; BubbleUPnP on room
      1, yaacc on room 2): B1–B7 passed.**
      - B6 redone: yaacc stopped room 2 (14:37:24 local), its restart was gone for
        three checks (`doesn't answer`), then joined at once in the master's session
        `dms-8ed1cb24e0f9` (`in the master's session: no Seek`).
      - **B7: after room 1's restart, BubbleUPnP went on with the next track.** Room 1
        was gone at 13:38:40 UTC and back at 13:38:45; the relay subscribed again at
        13:38:46 (`the master has forgotten its item`), room 2 played on in track 03's
        session. At 14:38:47 local BubbleUPnP sent room 1 Stop, track 04 and Play by
        itself (track 03 was at about 1:35 of 4:34), and the relay handed track 04 to
        room 2: both in session `dms-1397df43761f`. BubbleUPnP's choice, as in run 1's
        A8 (it went on with track 05 there); the relay only follows.
      - **Room 1 on another port (49510, 14:40:44 local): BubbleUPnP lost control**
        and sent room 1 nothing more. The relay found the new address at 13:40:46.98
        UTC and subscribed there, so it is BubbleUPnP that still used the old address.
        (In run 2's A9 it coped; how room 1 was stopped may differ: with Ctrl-C
        gmrender says goodbye over SSDP, killed it does not.) Choosing the renderer
        again in BubbleUPnP should help.
      - The relay logged `the master's Pause and Seek reach every room (a Snapcast
        session) shared=false` when a restarted master had no session yet: misleading;
        it now logs `no Snapcast session (any more): …` then.

31. **B on the host: the multiroom conventions with two rooms and `dlna-relay`**
    (2026-12-13; `docs/snapsrc-session-control.md`, steps 1–5). gmrender no longer
    knows Snapcast sessions: `snapsrc` controls the session and gmrender follows
    general GStreamer messages (gmrender branch `aanno/snapcast-on-representation`).
    This test repeats test 30's part B with that build, and checks what moved into
    `snapsrc`: Pause and Play from any room, the group's position, the room's name,
    a moved room, and one volume per room. It decides whether the submodule pointer
    moves from `aanno/fixes` to the new branch.
    - **Setup:**
      1. **The build, on the host** (no devcontainer build during the test):

         ```sh
         git -C dlna/gmrender-resurrect log --oneline -1   # 43ccbfc or later
         ls dlna/gmrender-resurrect/config.status          # exists: see below
         make install                                       # snapsrc with the conventions
         make dlna-build GMR_CPPFLAGS=-DENABLE_ACTION_LOGGING
         target/dlna/gmediarender --help | grep -A1 snapcast-sessions   # "Short for --representation"
         make check-installed                               # no WARNING (also in make doctor)
         gst-inspect-1.0 snapsrc | grep -c session-control  # 1 or more: the new snapsrc
         ```

         **These checks are required:** with the old `snapsrc` the rooms stay silent
         (run 1, below). `make check-installed` names the file GStreamer loads and
         warns about an old one, and about a running daemon older than its binary
         (stop it; dms starts a new one). In the rooms' log, `snapsrc`'s `Starting
         with Settings { … }` line must contain `session_control`. A plain `make`
         only lists the targets (until 2026-12-13 it ran `setup`, which builds
         nothing).

         `make dlna-build` refuses while `dlna/gmrender-resurrect` is configured in
         place (`config.status`, from a build by hand there): `make distclean` in
         `dlna/gmrender-resurrect` first (it removes only that in-place build).
         Restart the daemon after `make install` (stop old senders: `pgrep -a
         gst-snapcast-da`).
      2. The standard DLNA setup with sessions, as in test 30's part B: terminal 0 the
         daemon, dms with `-snapcastStream`, both rooms with `--snapcast-sessions`,
         logs with `tee -a`. **Both rooms with `pulsesink`** (the volume steps need a
         sink with a stream volume; `pipewiresink` only in step 11). **Start both
         rooms with `GST_DEBUG_NO_COLOR=1 GST_DEBUG=snapsrc:4` in front**: the volume
         and the conventions are `snapsrc`'s now, and only its log shows them.
      3. The relay and the check terminal as in test 30 (`pp`, `r2`, `dc`), plus:

         ```sh
         # what snapsrc did in a room: the conventions' log lines
         sv() { grep -E "Room volume|room's volume|requests state|redirects to|Redirected to|transport controls|Renderer identity" target/dlna-logs/room${1:-1}.log | sed -E 's/^.*imp.rs:[0-9]+:[^>]*> //' | cut -c1-150 | tail -${2:-5}; }
         ```

      4. Snapweb from the daemon (`http://localhost:1780`), and `pavucontrol`.
    - **Steps** (note the times of anything odd):
      0. **At startup:** both rooms log `Accept: audio/x-snapcast-tcp`. Once a
         session plays, Snapweb shows the clients **`room 1` and `room 2`** (their
         names now come from gmrender's `renderer-identity` context, not from
         `display-name` set by gmrender), each in a group of its own.
      1. **One session, in sync** (B1): BubbleUPnP plays an album on room 1, room 2
         joins; the same `dms-…` stream in both logs; by ear no echo.
      2. **Pause and Play on room 1** (B2), a few times: both pause and resume.
         `dc`: one `pause` and one `play` per press. `r2`: no `Pause` (the relay
         sees `X-SNAPCAST-SESSION`). **New:** room 2's control point shows
         Paused and then Playing again (`snapsrc` posted `request-state`, gmrender
         followed it).
      3. **Pause and Play on room 2's control point** (yaacc or a second
         BubbleUPnP): both rooms pause, and **room 1's BubbleUPnP shows Paused**;
         Play on room 2 resumes both. `dc`: one command per press. Before B, only the
         master's Pause reached the group.
      4. **Seek and position** (B3): seeks on room 1, big and small. Both jump
         together; `dc`: one `setPosition` per seek. **New:** a seek on room 2's
         control point seeks the group too. Room 2's control point shows the
         group's position and duration (`pp`: both within about a second), not
         the time since room 2 started.
      5. **Pause in Snapweb** (the stream's pause button, if shown; else skip):
         both control points show Paused; Play in Snapweb: both show Playing.
      6. **Stop on room 2 only:** room 2 stops, room 1 plays on (a Stop is the
         room's, never the group's). Play on room 2: it joins the running session,
         in sync, without restarting the track (`dc`: no `play`).
      7. **The next track** (B4): both rooms in one new session.
      8. **One volume per room** (`sv 1`, `sv 2`):
         1. BubbleUPnP's volume on room 1 → Snapweb's slider for room 1 follows
            (the numbers differ: UPnP's level is in dB, level 50 is about 46 %).
         2. Snapweb's slider for room 2 → room 2's control point follows, and so does
            room 2's stream in `pavucontrol`.
         3. `pavucontrol`, room 1's stream → Snapweb and BubbleUPnP follow.
         4. Five quick presses on BubbleUPnP's volume: it ends at the last value and
            doesn't jump back (test 18's bounce).
         5. Mute in Snapweb → `pavucontrol` shows room 1 muted; unmute in
            BubbleUPnP → Snapweb unmuted.
         6. **The open point:** set room 1 to about 30 % in `pavucontrol`, restart
            room 1 (Ctrl-C, start it again) and play. PipeWire restores the stream at
            30 %: does Snapweb show about 30 % for room 1 after the start (`sv 1`:
            `The room's volume is …`, then perhaps `Room volume … to the server`)?
            Note what it shows.
      9. **Room 2 restarts** in the session (B5): rejoins at once, in sync, no
         `setPosition` in `dc`.
      10. **A moved room** (test 25 with B; **stop the relay first**, it would take
          room 2 back): play item A on room 1 and item B on room 2 (two `dms-…`
          streams in Snapweb). Move room 1 to B's stream in Snapweb. Room 1 plays B
          in sync with room 2; its control point shows B (its URI is B's `/res`
          URL, its title B's); `sv 1` shows the redirect. Pause on room 1 then pauses
          both. Start the relay again afterwards.
      11. **Optional, `pipewiresink` titles** (test 16 with this build): room 2 with
          `--gstout-audiopipe 'pipewiresink target-object=<sink 2> client-name="room
          2"' --gstout-pipewire-titles`: `pavucontrol` shows `room 2: <title> –
          <artist>` per track. Its volume then stays `snapsrc`'s (no stream volume),
          so step 8 doesn't apply to it.
    - **Afterwards:** keep `room1.log`, `room2.log`, `dlna-relay.log`, and copy the
      daemon log: `cp "$XDG_RUNTIME_DIR/gst-snapcast/daemon.log"
      target/dlna-logs/`. Then tell Claude Code; for the logs: `docs/testing-host.md`
      run notes as in test 30.
    - **Run 1, 2026-12-13 (09:56 local): step 1 silent in both rooms, nothing in
      `pavucontrol`; to redo.** The rooms loaded the **old `snapsrc`** (the log's
      `imp.rs` line numbers are those of `ad0cd8d`, its settings have no
      `session_control`): `target/release` held the plugins of 2026-12-11, so `make
      install` had not run since. Both rooms got the session URI, joined, and got
      the track's tags, but no audio (no `Stream format` line). dms's session starts
      paused until a room plays it: on `aanno/fixes` gmrender sent that `play`, now
      `snapsrc` does (convention 1, "Play joins"); the old `snapsrc` doesn't, so the
      session stayed paused. Added: the `gst-inspect-1.0` check above.
    - **Run 2, 2026-12-13 (10:24–10:41 local; BubbleUPnP on room 1, yaacc on room 2;
      both `pulsesink`): steps 0–6 and 8–10 passed; step 7 and the end of each track
      failed: fixed, redo from step 7.**
      - Passed: one session in sync; Pause, Play and Seek from either control point
        reach the group, and each control point shows the other's (`request-state`);
        Snapweb's Pause and Play; Stop stays in its room; volumes both ways; room 2's
        restart; the moved room.
      - **No next track at a track's end:** the helper logged `end of the track: the
        session is stopped` (09:25:07 UTC), and both rooms' `snapsrc` asked for PAUSED
        (`The group paused elsewhere`): BubbleUPnP showed Paused and stayed on the
        track. The nine conventions had no end of track; gmrender on `aanno/fixes` had
        treated `stopped` as EOS itself. Fixed in `snapsrc` (`699fed5`, convention 10,
        `docs/snapsrc-session-control.md` 3.8): EOS after the audio. "Next" from
        BubbleUPnP or yaacc while that happened was "delicate" because the rooms stood
        paused, with Play restarting the ended track (`play starts it again`).
      - **Snapweb's "next" did nothing:** by design, the sessions offer no next
        (`canGoNext` false); the playlist is the control point's (3.8).
      - Step 6: yaacc lost its place in the playlist after room 2's Stop (it showed
        track 1 again); after two "next" presses room 2 rejoined the right session in
        sync. yaacc's own behaviour.
      - Found in the logs: each `pavucontrol` change reached the server twice (both
        notifications sent it); fixed in `699fed5`.
    - **Run 3, 2026-12-13 (10:50–10:59 local; with `699fed5`): from step 7; 7–10
      passed, the end of the track works; slightly out of sync on track 4; 11 not
      run.**
      - **The end of the track:** tracks 3 and 4 ended (10:53:17, 10:59:13): both
        rooms `The group's track has played out: EOS`, STOPPED, and BubbleUPnP and
        yaacc (and the relay) went on to the next track in one session. yaacc then
        showed the previous track (yaacc's own display; it sent room 2 track 4 again
        by itself at 10:55:50, with dms's IPv6 URL, 45 s after the relay had: room 2
        rejoined the same session).
      - **Track 4 slightly out of sync by ear** while `pp` showed both at 0:01:31
        (whole seconds). No room logged `slave-method`: inside playbin `adjust-sink`
        never found the sink (the source is linked only once data flows), so both
        `pulsesink`s ran at `skew`, up to 40 ms off (`drift-tolerance`). True of
        every gmrender room before; reproduced in the devcontainer with playbin and
        `alsasink`. Fixed in `23e3d86`: `create()` tries again. **To check in run
        4:** both rooms log `Set slave-method=resample on pulsesink0`, and no echo.
    - **Run 4, 2026-12-13 (11:10–11:15 local; with `23e3d86`): steps 1–10 passed
      by the logs; step 11 to run separately.**
      - Both rooms `Set slave-method=resample on pulsesink0` at their first track,
        `Leaving pulsesink0 at slave-method=resample` at the later ones. No warning
        or error in either room.
      - Track ends at 11:12:02 and 11:15:15: EOS, STOPPED, the next track in one
        session; at 11:15:17 (relay stopped for step 10) yaacc's own queue moved room
        2 on. Two Seeks, two `setPosition`; Pause and Play from both control points.
        Step 10: room 1 moved to room 2's stream, `source redirects to …02+Cieli…`.
      - yaacc again sent room 2 its track a second time by itself (11:12:25, 22 s
        after the relay; `docs/dlna/dlna-controllers.md`).
      - **Found in the relay's log:** after the Seek to 249 s room 1's position read
        249, 16, 249 within two seconds (the old anchor until the sender's next
        report); the relay logged three seeks but sent nothing (a session). Fixed in
        `2dcff2a`: a seek re-anchors the room's position at once.
    - **Step 11, run 1, 2026-12-13 (11:21–11:24 local; room 2 on `pipewiresink`
      with `--gstout-pipewire-titles`): strange to the user, problems with Pause;
      to redo.**
      - By the logs every Pause worked: BubbleUPnP's Pause on room 1 (11:23:02,
        11:23:34, 11:23:57) became the session's `pause`, room 2 followed (`The
        group paused elsewhere`, `PAUSED_PLAYBACK`), the relay's positions stood
        still. But BubbleUPnP then sent Pause again and again (6, 1 and 3 times;
        all answered OK) and never Play: it seems to have kept showing "playing",
        although room 1 evented `PAUSED_PLAYBACK`. Cause open. Before (11:21:20–57,
        room 1 just restarted and stopped) it sent 4 Stops and 4 Pauses (701).
      - Track 4 began at 1:06 in room 1: dms reused its session (`Session reused`),
        which yaacc had played in room 2 a minute before, then unheard since
        11:22:54. Fixed: an unheard session that is wanted again starts at the
        beginning (`gst-snapcast-session`, decision in `docs/claude/memory.md`).
      - BubbleUPnP's Seek to 2:18 75 ms after Play was lost (no `setPosition`),
        while gmrender answered OK: playbin hadn't linked the source yet. Fixed in
        gmrender `4842bd7`: the seek is kept and tried again every 100 ms.
      - Titles: `media.name` was the file name for the first two tracks (no DIDL
        title before Play), then `Visioni – Alice`, `Tempo senza tempo – Alice`.
      - pavucontrol often didn't show room 2: `docs/pipewire.md`, "Room 2 missing in
        pavucontrol" (what to capture in the rerun).
      - Room 2: `No audio sink downstream: adjust-sink has nothing to do`
        (`pipewiresink` isn't an audio base sink; expected).
      - **For the rerun:** restart BubbleUPnP after the rooms; note per Pause what
        each room plays and what BubbleUPnP shows.
    - **Step 11, run 2, 2026-12-13 (11:42–11:48 local): working; seeking and next
      track from yaacc (room 2) "a bit delicate" (the user).**
      - Pause and Play from both control points reached the group every time (room
        1 eight times, room 2 four); seeks from both (BubbleUPnP 3:58, 4:33, 3:39;
        yaacc 0:52, 2:52) became one `setPosition` each. The end of track 1 moved both
        rooms on (EOS, the relay's next item). No warning or error in the rooms.
      - An unheard session wanted again started at 0 (11:48:19, `a listener is back
        after nobody heard the session`). No seek came before the stream had
        started, so gmrender's kept seek wasn't needed.
      - **Found:** after BubbleUPnP's Seek to 3:39 (11:44:21) room 1's position read
        219, 8, 219 s (the relay's log): `2dcff2a` set the target at once, but the
        sender's next report still carried the old position. Fixed: reports far
        from the target are ignored for up to 3 s after the room's own seek.
      - **Next track from yaacc moves only room 2**: room 2 is the relay's follower,
        so an item of its own takes it out of the group (`leaves the group: it plays
        something of its own`, 11:44:40, 11:46:04, 11:46:47) until it plays the
        master's item again (11:44:45, 11:46:25). The group's next track is room 1's
        control point's (`docs/dlna/dlna-relay.md`). After yaacc's Stop on room 2
        (11:47:05) the relay took it back at once onto room 1's track
        (`idle while the master plays: it joins now`, 11:47:07).
      - Room 2's gmrender started anew at 11:47:18: the user restarted it, as the
        test asks (no crash; the relay: `client error (Connect)` at 11:47:17).
    - **Run 5, 2026-12-14 (15:57–16:09 local; dms from `aanno/snapcast-on-representation`
      with `-snapcastStream`, gmrender from its branch of the same name; room 2 on
      `pipewiresink` with titles): working by the logs.**
      - **dms's representation:** each request logs `snapcast session offered`
        and `serving representation … type=audio/x-snapcast-tcp`. The first GET
        started the daemon (`started the Snapcast daemon`), a new item opened one
        session (`reused=false`), the second room's GET reused it (`reused=true`),
        and the HEADs opened nothing. When yaacc sent room 2 an item by IPv6
        (`http://[fd0d:…]:1338/res?…`), dms still offered `snapcast-tcp://192.168.10.139:…`
        (IPv4 first) and room 2 played it.
      - Seven sessions, three track ends (EOS, `EndOfTrack`, both rooms on the
        next item in one new session). Pause and Play from both control points. Four
        seeks, one `setPosition` each: BubbleUPnP on room 1 to 3:53, yaacc on room 2
        to 0:31 (room 2 alone), 1:28 and 3:51. Sessions closed 120 s after their
        last play. An unheard session that was wanted again after it had closed
        opened anew (16:05:00, `reused=false`).
      - Room 2 was restarted twice (16:04:07, 16:07:52). The relay took it back
        (`has no item any more: it joins anew`, `in the master's session: no Seek`).
        An item of room 2's own took it out of the group (16:05:03) until it played
        the master's item again (16:05:49), as in run 2.
      - No warning or error in the rooms. In the relay, only `client error
        (Connect)` during room 2's restart.
      - **The seek hold (`70c22b7`), and what is left:** the relay saw exactly one
        jump per seek (233, 88, 231 s), with no jump back like run 2's 219, 8,
        219. But the room that seeks still shows the old position once: room 1
        logged 3:53, then **0:08** 15 ms later, then 3:54. Room 2 did the same at
        each of its three seeks (old position 0.1–0.8 s after the seek). It came
        15 ms after `seek_group`, before any report from the sender, so it is not
        a stale report. It is the pipeline's position: the buffers before the
        seek, up to about one Snapcast buffer, are still on their way to the sink,
        and the sink answers with their stream time. The relay polls once a
        second, so it can still catch it, but in a session it only logs the jump
        and sends nothing (run 2). Afterwards the position steps back by one
        second (3:54 → 3:53, 1:29 → 1:28): the sender's first report corrects the
        target set at the seek.
      - **New:** most likely yaacc (the stream is named `YAACC YAACC 23aacdbc`)
        sent the daemon's control port `Stream.AddStream` three times (16:07:18,
        :31, :55) with `tcp://0.0.0.0:4953?…&mode=server&sampleformat=48000:16:2&codec=flac`.
        snapcast-rs refuses it (`Dynamic stream addition requires
        application-owned stream orchestration`, a WARN; `docs/dlna/dlna-controllers.md`).

32. **MPD on the host: the fork, the daemon's unit, rmpc, stock MPD** (2026-12-19;
    `README-mpd.md`, `docs/mpd/`, `docs/claude/mpd-design.md`). The MPD parts were
    only tried by hand in the devcontainer (2026-12-15, a minimal MPD, a DSF tone into
    a WAV file). This test runs them as a user would: a full MPD build, the user's
    music, real sound cards, systemd. Each part stands alone; note the result per
    letter.
    - **A. Build MPD** (`docs/mpd/mpd-build.md`).
      1. Install the Fedora packages listed there. Note every name that is wrong or
         missing (they were written without a Fedora at hand), and fix the list.
      2. `ffmpeg -hide_banner -decoders | grep -i aac`: is AAC there with
         `ffmpeg-free`, or is RPM Fusion's FFmpeg needed?
      3. The `meson setup` line as written. Expect no error; an error names a missing
         pkg-config module.
      4. `ninja -C output/release install`, then `~/.local/bin/mpd --version`: the
         decoders `flac`, `mpg123`, `opus`, `ffmpeg`; the output `snapcast_daemon`;
         the input `curl`; under "Other features" `avahi`, `dbus`, `icu`, `inotify`,
         `ipv6`, `systemd`. And `ldd ~/.local/bin/mpd | grep -E 'sqlite|uring|pcre2|libz'`
         lists all four.
    - **B. The configuration** (`docs/mpd/mpd.conf`, copied to
      `~/.config/mpd/mpd.conf`, `music_directory` adjusted).
      1. `mpd --no-daemon --stderr ~/.config/mpd/mpd.conf`: no config error; the
         first scan of the library finishes (`mpc stats`).
      2. Play a FLAC, an MP3, an Opus and an AAC (`.m4a`) file, and a 44.1 kHz file
         (resampled to the stream's 48 kHz by soxr). All play, with tags.
      3. Stickers work: `mpc sticker "<a file>" set rating 5`, then `get`.
      4. A web radio URL plays (`mpc add http://…`; curl).
    - **C. The daemon as a service** (`docs/install.md`, "The daemon as a service").
      1. `make install`; `~/.config/systemd/user/gst-snapcast-daemon.service` has
         `ExecStart=` with the full path to `~/.local/bin`.
      2. `systemctl --user daemon-reload && systemctl --user enable --now
         gst-snapcast-daemon`. `systemctl --user status gst-snapcast-daemon` is
         active, and stays active after a minute with no sender (`--grace-secs none`).
         `journalctl --user -u gst-snapcast-daemon` shows `Daemon listening …
         grace=None`.
      3. A sender (`make listen-send`) uses it: no second daemon
         (`pgrep -x gst-snapcast-da` prints one PID, the service's).
      4. **Takeover:** `systemctl --user stop gst-snapcast-daemon`, start a sender
         (it spawns its own daemon), then `systemctl --user start
         gst-snapcast-daemon`. Expect the service's daemon to exit at once (another
         holds the lock), restart every 5 s, and take over about 5 s after the sender
         stops. Is the journal readable during this?
      5. `systemctl --user stop gst-snapcast-daemon`: the socket is gone; senders
         reconnect when it starts again.
    - **D. MPD with the `snapcast_daemon` output** (the fork; `README-mpd.md`,
      "Quick start").
      1. MPD in the foreground first, the daemon's service running. Play from rmpc
         or `mpc`. `mpc outputs` shows the output with `stream_uri` and
         `stream_mime`; Snapweb (<http://localhost:1780>) shows the stream
         `mpd-rooms` with the song's title.
      2. Two followers, on this host and a second machine (`mpd-follower --mpd
         <host>`, a real sound card each). They play in sync (`SRC=ticks` isn't
         available here: listen to a track with sharp attacks, or record both).
      3. From Snapweb: play, pause, seek, next, previous reach MPD (`mpc status`).
         Each room's volume in Snapweb changes one room; `mpc volume 50` changes
         every room.
      4. `unheard_pause "30"` on the output: stop all followers while MPD plays.
         About 30 s later MPD pauses, and stays paused.
      5. MPD restarted (`mpc kill`, start again): the followers reconnect and play
         when MPD plays again.
    - **E. MPD as a user service** (`docs/mpd/mpd-build.md`, "Running it").
      1. `systemctl --user edit mpd` with `Wants=` and `After=
         gst-snapcast-daemon.service`; `systemctl --user enable --now mpd`. D.1
         again: does MPD's sandbox (`PrivateUsers=yes`, `ProtectSystem=yes`) let the
         output reach the daemon's socket?
      2. `systemctl --user restart mpd`: the daemon keeps running (its own service),
         the followers continue after MPD is back.
      3. For comparison, without the daemon's service: stop it, let MPD start the
         daemon (D.1), then `systemctl --user stop mpd`. Expect the daemon to stop
         with MPD (it is in MPD's cgroup). This is why the unit exists; note what
         actually happens.
    - **F. Partitions.**
      1. Uncomment the `kitchen` partition and add a second `snapcast_daemon` output
         named `Kitchen`. Move it in with rmpc (or `mpc` in that partition:
         `moveoutput Kitchen`). A follower with `--partition kitchen` plays the
         kitchen's queue, independent of the default partition; the daemon controls
         the kitchen (play from Snapweb's `mpd-kitchen` stream).
      2. Restart MPD. Expected (a known limit, `README-mpd.md`): the output is back in
         `default`. Confirm, and check that moving it again is enough.
    - **G. rmpc with local playback** (`docs/mpd/rmpc-build.md`). The build works
      (`cargo build`, `cargo build --release`, the user, 2026-12-19).
      1. `cargo install --locked --path rmpc --features local_playback`, the
         `local_playback` section in `config.ron`.
      2. Press play: the `[zxcvH]` box shows `H` highlighted, the room
         `<hostname> (rmpc)` (id `<hostname>-rmpc`) appears in Snapweb and plays in sync
         with the followers (`<hostname> (follower)`).
         `H` switches it off and on.
      3. Pause in rmpc: the room stays joined (silence), play resumes without a
         reconnect.
    - **H. Stock MPD** (`README-mpd.md`, "Stock MPD": untested so far). Fedora's
      `mpd` package (or the upstream `master` branch built as in A, without
      `-Dsnapcast_daemon`), on another port or with the fork stopped.
      1. An output `type "snapcast"`, `format "48000:16:2"`; the daemon's service
         **stopped** (both want port 1704). `mpd-follower --mpd <host> --fallback-url
         'snapcast-tcp://<MPD>:1704/'` on two machines: in sync; pause keeps them
         joined; stop stops them.
      2. rmpc with `fallback_url: Some("snapcast-tcp://<MPD>:1704/")`: plays the same.
      3. An `httpd` output instead and `--fallback-url 'http://<MPD>:8000/'`: plays,
         not in sync; pause disconnects, play reconnects.
      4. A C++ `snapclient -h <host>` on the `snapcast` output, for comparison.
33. **The tarball and the user units on a second machine** (2026-12-28; the user's
    remote DLNA try found Snapweb, the relay unit and the uninstall hard to find;
    `docs/install.md`, "Services"). `make dist` here, copy the tarball over, nothing
    compiled there.
    - **A. Install.** `./install.sh`: the plugins, the binaries, the three units in
      `~/.config/systemd/user`, Snapweb in `~/.local/share/snapweb`.
      `gst-snapcast-daemon --help` prints the options.
    - **B. Snapweb from another machine.** `systemctl --user daemon-reload &&
      systemctl --user enable --now gst-snapcast-daemon`; a sender (dms or
      `gst-launch-1.0 audiotestsrc is-live=true ! snapsink`); `ss -ltnp | grep 1780`
      shows `0.0.0.0:1780` and the daemon. `http://<its address>:1780/` from a third
      machine: if it fails, `sudo firewall-cmd --list-all` (open it with
      `--add-port=1780/tcp`), and note which it was.
    - **C. The relay unit.** `systemctl --user enable --now
      "dlna-relay@$(systemd-escape '<master>')"`: the followers join (log:
      `journalctl --user -u 'dlna-relay@*'`). A wrong master name: it exits after 60 s
      and restarts 10 s later. A drop-in with `--follower` instead of `--all` works.
    - **D. The follower unit.** `systemctl --user enable --now mpd-follower` with a
      drop-in `Environment=MPD_HOST=<the MPD machine>`: it plays when MPD plays; after
      a logout and login it is back; `systemctl --user restart pipewire` doesn't kill
      it for good.
    - **E. Uninstall.** Disable the enabled units, `./uninstall.sh`: nothing of ours is
      left (`~/.local/bin`, the plugin dir, the units, Snapweb).

## Gotchas

General ones are in [testing.md](testing.md#gotchas-both-environments).

| Symptom | Cause | Solution |
|---|---|---|
| A self-built `pipewiresink` (`GST_PLUGIN_PATH=<pipewire>/builddir/src/gst`) fails: `pw_loop_new(): can't make support.system handle: No such file or directory`, then `Failed to connect` | The plugin loads the libpipewire from the build tree, which looks for its SPA plugins and modules under the build's prefix (`/usr/local/…`), where nothing is installed | Run it in PipeWire's uninstalled environment: `./pw-uninstalled.sh -b builddir` in the checkout opens a shell with `SPA_PLUGIN_DIR`, `PIPEWIRE_MODULE_DIR`, `GST_PLUGIN_PATH` etc. pointing into `builddir` (host test 17). Found 2026-11-29 |
| `gst-launch-1.0 snapsrc mdns-name="" ! …` gives `erroneous pipeline`, or the deprecated `host=""` connects to a strange host | The shell removes the quotes, and gst-launch joins its arguments into one string: `host= !` makes the next word the value | Quote the quotes: `'mdns-name=""'`. For mDNS, use `uri=snapcast-tcp:///` (no empty value; `listen.sh` does this for `HOST=`) |
| Rooms on gmrender `aanno/snapcast-on-representation` stay silent; `snapsrc` joins the session and logs its tags, but no `Stream format` | An old `snapsrc` is installed (`make install` not run after the update; `snapsrc`'s `Starting with Settings` line lacks `session_control`): it doesn't send the session the `play` that gmrender no longer sends | `make install`, then `make check-installed` (also part of `make doctor` and `make dlna-build`): it names the file GStreamer loads and warns if it, or the running daemon, is older than the sources. Found 2026-12-13 (host test 31, run 1: built with a plain `make`, which ran `setup`; now it lists the targets) |
| A room's log starts at its last restart; what came before is gone | The room was started with `… | tee <log>`: `tee` truncates the file at each start | `tee -a` for every process that is restarted during a test (rooms in host test 30; the scripts `scripts/test-term*.sh`). Found 2026-12-12 (host test 30, step A8) |
| A receiver on another machine cannot connect | firewalld blocks the stream port | `sudo firewall-cmd --add-port=1704/tcp` (add `--permanent` to keep it), or use another `PORT` |
| `snapclient` 0.35: `Options '--host' and '--port' are deprecated` | Newer versions want the server URI as last argument (`tcp://HOST:PORT`); 0.31 (devcontainer) only knows `-h`/`-p` | Harmless: 0.35 still accepts them, so `listen.sh` and the tests keep `-h`/`-p` for both versions |
| `snapserver` 0.35: `Exception: cannot open file: '…/none.conf'` | 0.35 refuses a missing `--config` file; 0.31 used built-in defaults for it | Fixed 2026-11-19: the tests and `listen.sh cpp-server` pass an empty config file (verified with 0.31 and 0.35). If snapserver fails to start in `make test-interop`, the test prints its output |
| `make check`: `error: no such command: fmt` | Fedora's `cargo` package ships neither rustfmt nor clippy (`make doctor` reports both as `miss`) | `sudo dnf install rustfmt clippy`, or use rustup |
| A log written with `make … \| tee file` lacks the errors | cargo, the tests and gst-launch write to stderr | `make … 2>&1 \| tee file` (as in `scripts/test-host.sh`) |
| `SRC=desktop` records silence or the microphone | It relies on the PipeWire property `stream.capture.sink=true`, i.e. on capturing the default sink's monitor | Check in `pw-top`/`qpwgraph` what `pipewiresrc` is linked to. `SRC=desktop` together with `listen-all` is refused (feedback loop) |
| A self-built gmrender (DLNA PoC) does not appear in BubbleUPnP, while an installed gmrender does | Run from its build tree it has no icons (its description lists them, fetching fails), and every build uses the same default UUID `GMediaRender-1_0-000-000-002`, so control points take it for the device they already know | Install it into a prefix and give it its own UUID: `make dlna-build`, or see `docs/dlna/dlna-tests.md` (Setup). Fixed 2026-11-25 (DLNA test 0) |
| A gmrender room (DLNA test 13) plays on the wrong output, although `pulsesink device=…` names the right one; `pactl list sink-inputs` shows the right `target.object` but another sink | WirePlumber's stream restore: it saved the output last picked by hand (pwvucontrol) for that application name, and that wins over the requested device | Turn off the saved routes: `wpctl settings --save node.stream.restore-target false` (verified 2026-11-28 with WirePlumber 0.5.19; `docs/dlna/dlna-tests.md`, test 13, step 4). Check the real link with `pactl list short sink-inputs` or `pw-link -l`: pwvucontrol shows such a stream as "Default (…)" even when it is on another output. Or move the stream once to the right output (pwvucontrol, or `pactl move-sink-input` with the current number, which changes per track: `move_room` in `docs/dlna/dlna-tests.md`, test 13). WirePlumber saves it in `~/.local/state/wireplumber/stream-properties`, and later streams follow. Found 2026-11-28 |
| snapsink fails with `the shared server's socket path … is N bytes, but Unix sockets allow at most 107` | `XDG_RUNTIME_DIR` is a long path (e.g. a test's temporary directory); the daemon's socket can't live there | Use a short one (normally `/run/user/<uid>`; the aloop tests use `target/aloop-runtime`). Since 2026-11-27 this is an error; before, `mode=auto` quietly ran an embedded server instead |
| No Snapcast session opens; dms logs `snapcast session failed … shared Snapcast server: cannot start …` | The session helper always uses the shared server, and can't find `gst-snapcast-daemon` | Put it on `PATH` (`make install`) or set `GST_SNAPCAST_DAEMON` |
| `make dlna-build`: `No rule to make target '/workspaces/…/dlna/gmrender-resurrect/src/main.c', needed by 'main.o'` | `target/` is shared by the devcontainer and the host, which see the repo under different paths; gmrender's build tree (`target/dlna/gmrender-build`) kept the other side's absolute paths in `src/.deps` | Fixed 2026-11-27: the target wipes a build tree configured for another path and configures afresh (so switching sides rebuilds gmrender once). By hand: `rm -rf target/dlna/gmrender-build` |
| dms: no item plays; gmrender logs `Not Found (404), URL: http://…:1338/res?path=…`; dms logs `snapcast session not opened` (since 2026-12-14: `representation failed … not opened`), and the helper `cannot open …: No such file or directory` (before 2026-11-28 a panic, exit 101) | dms's `-path` isn't the folder the control point browsed. The control point showed items from an earlier dms run (e.g. BubbleUPnP's browse cache), whose files aren't under the new `-path` (2026-11-28: `-path ~/Music` copied from the test text, the album was in another folder) | Start dms with the folder that holds the music, then browse dms again from its root in the control point. Check: dms's first lines say `serving folder path=…` |
| dms: `fork/exec …/target/dlna/gst-snapcast-session: no such file or directory`, so no session opens and every room plays the plain file; or gmrender can't find its icons (`Could not stat …`) | `make dlna-build` ran on the *other* side (devcontainer or host) meanwhile. `target/` is shared: the helper's link pointed at an absolute path of that side (fixed 2026-11-28: relative now), and gmrender's install records that side's checkout path | Run `make dlna-build` on the side that runs the test, just before it, and restart dms and the gmrenders. Don't build into `target/dlna` from the other side while a test runs |
| dms: `flag provided but not defined: -snapcastFeeder` | A command line from before 2026-12-14: dms's branch `aanno/snapcast-on-representation` has no `-snapcastFeeder`; the daemon runs the helpers | Leave it out; `make install` puts the helper next to the daemon |
| Echo with `SRC=desktop` | The desktop plays the source locally *and* the receivers play it again | Mute local playback, or play the receivers on another machine/output |
| `test-aloop` (or the devcontainer) gets `Device or resource busy` on `hw:Loopback,…` | PipeWire/WirePlumber treats the loopback card as a normal sound card and may hold it open (e.g. if it became the default output) | Don't pick "Loopback" as output. To hide it from PipeWire completely, see the snippet below (not yet verified on the user's host) |
| Music (or ticks) through `snapsrc` → `pulsesink` "wobbles" with short pauses; `GST_DEBUG=snapsrc:5` shows `Dropping frame … too late` | Fixed 2026-11-19: snapsrc dropped frames as late without counting the pipeline latency (`pulsesink`: 130 ms). About every fourth 96 ms block was lost. Regression test: `aloop_snapsrc_loses_no_frames_behind_a_high_latency_sink` | `make install` again. For an older build: `SINK="queue max-size-time=3000000000 max-size-buffers=0 max-size-bytes=0 ! pulsesink"` |
| `pipewiresink` hangs when the pipeline stops (`Setting pipeline to NULL ...`) | Deadlock in GStreamer's PipeWire plugin, seen **only in the devcontainer** (PipeWire 1.4.2 started by hand, also with `audiotestsrc`, so not ours). On the host (PipeWire 1.6.12) it stops cleanly: DLNA test 13, 2026-11-28 | In the devcontainer use `autoaudiosink` (→ `pulsesink` via pipewire-pulse) or `alsasink`. On the host, `pipewiresink` is fine |
| The pitch of `snapsrc` rooms bends (a tone sags by up to 6 % for a second, or wanders ±1.5 % as a sawtooth) and the rooms drift tens of ms apart; no underrun, no resync in the logs; `snapsrc` warns "corrects its clock by … %" (since 2027-01-01) | The PipeWire graph's clock: on unke (2027-01-01) a `libpipewire-module-combine-stream` whose `stream.rules` matched every `Audio/Sink`, so each new sink (the rooms', a Bluetooth speaker's) joined one graph driven by the snd-aloop card, whose quantum changed (2048, 256) and which had errors. `pulsesink`'s `resample` slaving (set by `snapsrc`'s `adjust-sink`) chased that clock | `make doctor` (section "PipeWire graph") finds such a combined sink and nodes with errors. Match the wanted sinks by `node.name` in the combined sink's rules, or remove it (move the file out of `~/.config/pipewire/pipewire.conf.d/`, then `systemctl --user restart pipewire pipewire-pulse wireplumber`). Details: `docs/claude/dms-gmrender-relay-bug.md` |
| Plugin changes don't show up | `GST_PLUGIN_PATH` points at a build that takes precedence over the installed copy, or vice versa | `make doctor`; `make install` after changes, or `LOCAL=1` |

Hiding the loopback card from WirePlumber (0.5 syntax), in
`~/.config/wireplumber/wireplumber.conf.d/51-hide-snd-aloop.conf`, then
`systemctl --user restart wireplumber`:

```text
monitor.alsa.rules = [
  {
    matches = [ { device.name = "~alsa_card.platform-snd_aloop.*" } ]
    actions = { update-props = { device.disabled = true } }
  }
]
```

Check the exact `device.name` with `wpctl status` and `wpctl inspect <id>` first.
