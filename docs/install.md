# Installing

How to install the plugins and tools, what goes where, and what they need. Building
from source for development: [development.md](development.md).

What gets installed:

| File | What |
|---|---|
| `libgstsnapsink.so`, `libgstsnapsrc.so` | the GStreamer plugins ([snapsink](../crates/gst-plugin-snapsink/README.md), [snapsrc](../crates/gst-plugin-snapsrc/README.md)) |
| `gst-snapcast-daemon` | the shared Snapcast server, started by `snapsink` ([README](../crates/gst-snapcast-daemon/README.md)) |
| `gst-snapcast-session` | a media file as a Snapcast session, started by the daemon ([README](../crates/gst-snapcast-session/README.md)) |
| `dlna-relay` | DLNA renderers that follow a master ([README](../crates/dlna-relay/README.md)) |
| `mpd-follower` | a room that plays whenever an MPD partition plays ([README](../crates/mpd-follower/README.md)) |
| `gst-snapcast-daemon.service` | the daemon's systemd user unit, installed but not enabled ([the daemon as a service](#the-daemon-as-a-service)) |

## From the source tree

You need a Rust toolchain (>= 1.94.1) and the GStreamer development packages
([testing-host.md](testing-host.md#setup) has the package lists; `make doctor` reports
what is missing).

```sh
make install            # release build: plugins into ~/.local/share/gstreamer-1.0/plugins,
                        #   the binaries into ~/.local/bin, the daemon's user unit into
                        #   ~/.config/systemd/user (no root)
make uninstall
make release && sudo make install-system    # or system-wide (GStreamer's own plugins dir,
sudo make uninstall-system                  #   the binaries into /usr/local/bin)
```

`snapsink` starts the daemon `gst-snapcast-daemon` from `PATH` (Fedora has
`~/.local/bin` on it; elsewhere set `GST_SNAPCAST_DAEMON` to its path). Without it,
`snapsink` runs its server embedded and says so in a warning. `make install
SNAPSINK_FEATURES=control` adds the control API to `snapsink` for mode `embedded`
([build features](../crates/gst-plugin-snapsink/README.md#build-features)).

## A tarball for machines without the source

```sh
make dist      # target/dist/gstreamer-snapcast-rs-<version>-<commit>-linux-<arch>.tar.gz
```

The tarball holds the release plugins, the binaries, `install.sh`, `fetch-snapweb.sh`,
the daemon's systemd user unit, an example one for `dlna-relay`, a short `README.txt`, the `LICENSE` and
a `BUILD-INFO` (commit, glibc, GStreamer version). On the target machine:

```sh
tar xzf gstreamer-snapcast-rs-*.tar.gz && cd gstreamer-snapcast-rs-*/
./install.sh                    # for the current user: the same places as make install
sudo ./install.sh --system      # or system-wide: GStreamer's plugins dir, /usr/local/bin,
                                #   the unit into /etc/systemd/user
./install.sh --uninstall        # (add --system for a system install)
```

It needs GStreamer 1.22 or newer with gst-plugins-base, the same CPU architecture, and a
glibc at least as new as the build machine's (the devcontainer: Debian trixie, glibc
2.41; Fedora 45 is newer). `PLUGIN_DIR`, `BIN_DIR` and `UNIT_DIR` override the
directories.

## The daemon as a service

By default the first sender starts `gst-snapcast-daemon`, and it exits 5 s after its
last sender. To keep it running (Snapweb and the rooms stay up between senders; with
MPD's `snapcast_daemon` output under systemd, the daemon isn't stopped with MPD's
service), enable the installed user unit:

```sh
systemctl --user daemon-reload
systemctl --user enable --now gst-snapcast-daemon
journalctl --user -u gst-snapcast-daemon -f     # its log
loginctl enable-linger                         # optional: also while logged out
```

It runs `gst-snapcast-daemon --grace-secs none`; senders find it on its socket instead
of starting their own. Other options: `systemctl --user edit gst-snapcast-daemon`
(the unit itself is replaced by the next install). `make install-system` doesn't
install the unit; `install.sh --system` puts it into `/etc/systemd/user` for every user.

## Snapweb

The web UI of Snapcast. `scripts/fetch-snapweb.sh` (also in the tarball) puts it into
`~/.local/share/snapweb`; the daemon then serves it on <http://localhost:1780>.

## Paths

Everything the plugins and the daemon install, create or read, per user unless noted.
`$XDG_RUNTIME_DIR` is normally `/run/user/<uid>` (private to the user, emptied at logout).

| What | Path | Notes |
|------|------|-------|
| Plugins, per user | `~/.local/share/gstreamer-1.0/plugins/libgstsnapsink.so`, `libgstsnapsrc.so` | `make install`, `./install.sh`; GStreamer scans it for this user only |
| Plugins, system-wide | GStreamer's plugins dir (`pkg-config --variable=pluginsdir gstreamer-1.0`: Fedora `/usr/lib64/gstreamer-1.0`, Debian `/usr/lib/<triplet>/gstreamer-1.0`) | `make install-system`, `./install.sh --system` |
| Plugins, development | `target/debug` | via `GST_PLUGIN_PATH` (the devcontainer sets it); takes precedence |
| Binaries | `~/.local/bin/` (system: `/usr/local/bin`) | `snapsink` starts the daemon from `PATH`, or from `GST_SNAPCAST_DAEMON` |
| Daemon socket (Unix stream socket) | `$XDG_RUNTIME_DIR/gst-snapcast/daemon.sock` | `snapsink` ↔ daemon; removed when the daemon exits |
| Daemon lock | `$XDG_RUNTIME_DIR/gst-snapcast/daemon.lock` | held while a daemon runs (one per user); the empty file stays |
| Daemon log | `$XDG_RUNTIME_DIR/gst-snapcast/daemon.log` | when started by `snapsink`; truncated at each start. Started by hand: stderr; as a service: the journal. Level: `GST_SNAPCAST_DAEMON_LOG` |
| Daemon's user unit | `~/.config/systemd/user/gst-snapcast-daemon.service` (`install.sh --system`: `/etc/systemd/user`) | `make install`, `./install.sh`; not enabled |
| `snapsrc` instance locks | `$XDG_RUNTIME_DIR/gst-snapcast-engine/instance-<n>.lock` | one per running `snapsrc` (its client instance number); temp dir without `XDG_RUNTIME_DIR` |
| Snapweb (web UI) files | `~/.local/share/snapweb` | default of `scripts/fetch-snapweb.sh` |
| GStreamer's plugin cache | `~/.cache/gstreamer-1.0/registry.<arch>.bin` | GStreamer's own; delete it if a new plugin build is not picked up |
| Release tarballs | `target/dist/` | `make dist` |
| Test output | `target/endurance-<time>.csv`, `target/aloop-runtime/` | `make test-endurance`; `make test-aloop-shared` (its daemon log) |

Network ports, on all interfaces: `1704` Snapcast stream (`port`), `1705` JSON-RPC over
TCP (`control-port`, off by default), `1780` HTTP/WebSocket and Snapweb (`http-port`;
the daemon serves it when Snapweb is installed). The control ports have no
authentication. A firewall on the sender must let the stream port in (TCP), and mDNS
if receivers should find it by themselves. Fedora:
`sudo firewall-cmd --add-port=1704/tcp --add-service=mdns` (add `--permanent` to keep it).

`make doctor` shows which `snapsink`/`snapsrc` files GStreamer actually loads.
`GST_PLUGIN_PATH` takes precedence over installed copies.
