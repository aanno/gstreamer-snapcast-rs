# Building our MPD fork

How to build classic MPD from the submodule `mpd/MPD` (branch `aanno/snapcast-daemon`)
for a music collection of FLAC, MP3, Opus and AAC, with what this project needs and
nothing exotic. The configuration to go with it: [mpd.conf](mpd.conf). The overview:
[README-mpd.md](../../README-mpd.md).

MPD's own build notes: `mpd/MPD/doc/user.rst`, "Compiling from source"; every option
with its description: `mpd/MPD/meson_options.txt`.

## Why a fixed option list

Almost every MPD option is a meson *feature* that defaults to `auto`: it is built if
its library happens to be installed. The same command then gives a different MPD on
each machine, and a missing `-devel` package silently drops a plugin. So:

- `-Dauto_features=disabled` turns every `auto` off, and the list below turns on
  exactly what we want. A missing library is then an error at `meson setup`, not a
  missing plugin at runtime.
- Plain on/off options (`httpd`, `snapcast`, `fifo`, `pipe`, `recorder`, `cue`, `dsd`,
  `inotify`, `database`, `neighbor`, `wave_encoder`) are booleans, default on, and
  need no library; `auto_features` doesn't touch them.
- `zeroconf` and `upnp` are combos with their own `auto`, so they are set explicitly.
- `--wrap-mode=nofallback`: MPD ships meson wraps (`mpd/MPD/subprojects`) that
  download and build a library when the system has none. Without this flag a
  forgotten package gives a bundled copy instead of an error.

## What goes in, and why

| Option | Library | Why |
|---|---|---|
| `flac` | libFLAC | FLAC decoder, and the FLAC encoder (for `httpd`) |
| `mpg123` | libmpg123 | MP3 (better than `mad`, which is unmaintained) |
| `opus` | libopus, libogg | Opus in Ogg |
| `ffmpeg` | libavformat, libavcodec, libavutil (FFmpeg ≥ 7.1) | **AAC**: `.m4a`/`.mp4` need it; the `faad` plugin only reads raw `.aac` (ADTS) files. Also the fallback for anything else (Ogg Vorbis, WAV in odd forms, …) |
| `id3tag` | libid3tag | ID3 tags, ReplayGain and embedded cue sheets from ID3 |
| `curl` | libcurl | web radio and other `http(s)://` URLs |
| `sqlite` | SQLite 3 | **stickers** (ratings, play counts, used by many clients) |
| `zlib` | zlib | the compressed song database |
| `io_uring` | liburing ≥ 2.3 | asynchronous file reads on Linux |
| `icu` | ICU | Unicode case folding and sorting in searches |
| `pcre` | PCRE2 | regular expressions in filters |
| `soxr` | libsoxr | good, fast resampling (when an output needs another rate) |
| `nlohmann_json` | nlohmann/json | required by `snapcast_daemon` (and the `snapcast` output's metadata) |
| `snapcast_daemon` | — | **our output**: the stream of the shared Snapcast server |
| `zeroconf=avahi`, `dbus` | Avahi, libdbus | MPD and its `snapcast` output announce themselves on the network; Avahi needs `dbus` |
| `systemd` | libsystemd | `Type=notify` and the user unit |
| `pipewire`, `pulse`, `alsa` | each one's client library | local outputs; keep the ones your machine has |
| `ipv6` | — | |

Left out on purpose: the tracker and game formats (`adplug`, `gme`, `mikmod`,
`modplug`, `openmpt`, `sidplay`, `fluidsynth`, `wildmidi`, …), `faad` and `mad`
(covered above), `vorbis`/`wavpack`/`mpcdec`/`audiofile`/`sndfile` (FFmpeg plays
them), CD and archive input (`cdio_paranoia`, `iso9660`, `zzip`, `bzip2`), network
filesystems and media servers (`nfs`, `smbclient`, `webdav`, `upnp`, `udisks`,
`libmpdclient` for the proxy database), streaming encoders (`lame`, `shine`,
`twolame`, `vorbisenc`; `httpd` gets FLAC or WAV), `shout`, `jack`, `ao`, `openal`,
`oss`, `sndio`, `chromaprint`, `qobuz`, the documentation (needs Sphinx; the manual
is online). Add one back with `-D<name>=enabled` if you need it.

Optional: `sodium` (libsodium) if you set a `password` and want Argon2id hashes for
it instead of the plain text.

## Packages

Fedora (the host):

```sh
sudo dnf install meson ninja-build gcc-c++ pkgconf-pkg-config \
  fmt-devel flac-devel mpg123-devel opus-devel libogg-devel ffmpeg-free-devel \
  libid3tag-devel libcurl-devel sqlite-devel zlib-ng-compat-devel liburing-devel \
  libicu-devel pcre2-devel soxr-devel json-devel avahi-devel dbus-devel \
  systemd-devel pipewire-devel pulseaudio-libs-devel alsa-lib-devel
```

**AAC on Fedora:** `ffmpeg-free` leaves out some patented codecs. Check that MPD will
decode AAC: `ffmpeg -hide_banner -decoders | grep -i aac` should list `aac`. If not,
use RPM Fusion's `ffmpeg-devel` instead of `ffmpeg-free-devel`.

Debian trixie (the devcontainer):

```sh
sudo apt install meson g++ pkgconf \
  libfmt-dev libflac-dev libmpg123-dev libopus-dev libogg-dev \
  libavformat-dev libavcodec-dev libavutil-dev \
  libid3tag0-dev libcurl4-gnutls-dev libsqlite3-dev zlib1g-dev liburing-dev \
  libicu-dev libpcre2-dev libsoxr-dev nlohmann-json3-dev libavahi-client-dev \
  libdbus-1-dev libsystemd-dev libpipewire-0.3-dev libpulse-dev libasound2-dev
```

The package names are from the distributions' usual naming; if `meson setup` reports a
missing dependency, it names the pkg-config module (`dnf install 'pkgconfig(NAME)'`
finds the Fedora package).

## Configure, build, install

Per user, into `~/.local` (MPD has to run as the same user as the shared server
daemon, see [mpd.conf](mpd.conf)):

```sh
cd mpd/MPD
git checkout aanno/snapcast-daemon
meson setup output/release \
  --buildtype=debugoptimized -Db_ndebug=true \
  --prefix="$HOME/.local" \
  --wrap-mode=nofallback \
  -Dauto_features=disabled \
  -Dflac=enabled -Dmpg123=enabled -Dopus=enabled -Dffmpeg=enabled \
  -Did3tag=enabled -Dcurl=enabled \
  -Dsqlite=enabled -Dzlib=enabled -Dio_uring=enabled \
  -Dicu=enabled -Dpcre=enabled -Dsoxr=enabled \
  -Dnlohmann_json=enabled -Dsnapcast_daemon=enabled \
  -Dzeroconf=avahi -Ddbus=enabled -Dupnp=disabled \
  -Dsystemd=enabled -Dsystemd_user_unit_dir="$HOME/.config/systemd/user" \
  -Dpipewire=enabled -Dpulse=enabled -Dalsa=enabled \
  -Dipv6=enabled -Ddocumentation=disabled
ninja -C output/release
ninja -C output/release install
```

- `--buildtype=debugoptimized -Db_ndebug=true` is what MPD's manual recommends:
  optimized, with symbols for a useful backtrace.
- `-Dsystemd_user_unit_dir` keeps the user unit out of `/usr` (otherwise
  `ninja install` wants root for it). It installs `mpd.service` and `mpd.socket`.
- Build directories go under `output/` (MPD's convention; ignored by its
  `.gitignore`).

**Check what you got:** `~/.local/bin/mpd --version` lists the decoder, output
(`snapcast_daemon` must be there), input and encoder plugins, and under "Other
features" `avahi`, `dbus`, `icu`, `inotify`, `ipv6`, `systemd`. A plugin missing there
was not built. SQLite, io_uring, PCRE2 and zlib aren't listed there; check that MPD
links them: `ldd ~/.local/bin/mpd | grep -E 'sqlite|uring|pcre2|libz'`.

To change an option later: `meson configure output/release -D<name>=enabled`, then
`ninja -C output/release install` again. After updating the branch (`git pull` or a
rebase): `ninja -C output/release install` is enough.

## Running it

Start it in the foreground the first time, to see the log:

```sh
mpd --no-daemon --stderr ~/.config/mpd/mpd.conf
```

Then as a user service: `systemctl --user enable --now mpd.service`. Use either the
service or `mpd.socket` (socket activation on port 6600 and `%t/mpd/socket`), not
both; with only `mpd.service`, `bind_to_address` in `mpd.conf` applies.

**Run the shared server daemon as its own service too.** MPD's output starts the
daemon if none answers, but under systemd that daemon is then part of MPD's service:
it stops when MPD stops, and MPD's sandbox (`PrivateUsers=yes`, `ProtectSystem=yes`)
applies to it. `make install` installs a user unit for the daemon; enable it, and
start MPD after it:

```sh
systemctl --user enable --now gst-snapcast-daemon
systemctl --user edit mpd      # add the three lines below, then save
```

```ini
[Unit]
Wants=gst-snapcast-daemon.service
After=gst-snapcast-daemon.service
```

A whole unit with these lines: [mpd-user.service](mpd-user.service) (MPD's own
user unit plus the daemon). For MPD as a system service:
[mpd.service](mpd.service), MPD's system unit run as your user (`User=`, with
`XDG_RUNTIME_DIR` set and lingering, since the daemon is per user). Their headers
say how to install them. Details:
[docs/install.md](../install.md#the-daemon-as-a-service). Not tried yet
(2026-12-30): MPD's user unit together with `snapcast_daemon`.

**Where the daemon finds MPD** (2026-12-30): without `mpd_address`, the output
tells the daemon where this MPD listens: `localhost:<port>` with `bind_to_address
"any"` or none, else the first address MPD is bound to, else its local socket;
with `mpd.socket`, the sockets systemd passes. MPD logs it when the stream is
acquired (`the daemon controls MPD at ...`). Set `mpd_address` only to pick
another one.

**The output's checks at startup** (2026-12-29): MPD refuses to start if the output
has no socket (no `XDG_RUNTIME_DIR`, e.g. MPD as a system service, and no `socket`
setting), or if `daemon` (or `GST_SNAPCAST_DAEMON`) names no executable file. If the
default `gst-snapcast-daemon` isn't in MPD's `PATH`, it only warns: the output then
works while the daemon service runs. A user service's `PATH` lacks `~/.local/bin`,
so with the daemon from `make install` either run the daemon's service (above) or
set `daemon "/home/<you>/.local/bin/gst-snapcast-daemon"` in the output.
