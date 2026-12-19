#!/usr/bin/env bash
# Installs gstreamer-snapcast-rs from a release tarball (`make dist`): the GStreamer
# plugins snapsink and snapsrc, the shared server daemon gst-snapcast-daemon, the
# session tool gst-snapcast-session (a media server's session feeder), and the DLNA
# relay dlna-relay (renderers follow a master renderer; dlna-relay.service is an
# example systemd user unit for it, not installed), and mpd-follower (a room that
# plays whenever an MPD partition plays). It also installs gst-snapcast-daemon.service,
# the daemon's systemd user unit, but doesn't enable it.
# Packed into the tarball as install.sh; run it from the unpacked directory.
#
# Usage: ./install.sh              for the current user (no root):
#                                    plugins  ~/.local/share/gstreamer-1.0/plugins
#                                    binaries ~/.local/bin
#                                    unit     ~/.config/systemd/user
#        sudo ./install.sh --system  system-wide:
#                                    plugins  GStreamer's plugins dir (pkg-config, or
#                                             PLUGIN_DIR=...), binaries /usr/local/bin,
#                                    unit     /etc/systemd/user (for every user)
#        ./install.sh --uninstall [--system]   remove what install.sh installed
#        ./install.sh -h | --help
#
# PLUGIN_DIR, BIN_DIR and UNIT_DIR override the directories.
set -euo pipefail

usage() { sed -n '2,/^set -euo/p' "$0" | sed '$d; s/^# \{0,1\}//'; }

system=0
uninstall=0
for arg in "$@"; do
    case "$arg" in
        --system) system=1 ;;
        --uninstall) uninstall=1 ;;
        -h | --help) usage; exit 0 ;;
        *) echo "unknown argument: $arg" >&2; usage >&2; exit 2 ;;
    esac
done

here=$(cd "$(dirname "$0")" && pwd)
plugins=(libgstsnapsink.so libgstsnapsrc.so)
daemon=gst-snapcast-daemon
bins=("$daemon" gst-snapcast-session dlna-relay mpd-follower)
unit=gst-snapcast-daemon.service

if [ "$system" = 1 ]; then
    if [ -z "${PLUGIN_DIR:-}" ]; then
        PLUGIN_DIR=$(pkg-config --variable=pluginsdir gstreamer-1.0 2>/dev/null || true)
    fi
    if [ -z "$PLUGIN_DIR" ]; then
        echo "cannot find GStreamer's plugins dir (no pkg-config / gstreamer-1.0.pc):" >&2
        echo "set PLUGIN_DIR, e.g. PLUGIN_DIR=/usr/lib64/gstreamer-1.0 (Fedora)" >&2
        exit 1
    fi
    BIN_DIR=${BIN_DIR:-/usr/local/bin}
    UNIT_DIR=${UNIT_DIR:-/etc/systemd/user}
else
    PLUGIN_DIR=${PLUGIN_DIR:-${XDG_DATA_HOME:-$HOME/.local/share}/gstreamer-1.0/plugins}
    BIN_DIR=${BIN_DIR:-$HOME/.local/bin}
    UNIT_DIR=${UNIT_DIR:-${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user}
fi

if [ "$uninstall" = 1 ]; then
    for f in "${plugins[@]}"; do rm -f "$PLUGIN_DIR/$f"; done
    for f in "${bins[@]}"; do rm -f "$BIN_DIR/$f"; done
    rm -f "$UNIT_DIR/$unit"
    echo "Removed the plugins from $PLUGIN_DIR, ${bins[*]} from $BIN_DIR and $unit from $UNIT_DIR."
    exit 0
fi

install -d "$PLUGIN_DIR" "$BIN_DIR" "$UNIT_DIR"
for f in "${plugins[@]}"; do install -m 0755 "$here/lib/gstreamer-1.0/$f" "$PLUGIN_DIR/"; done
for f in "${bins[@]}"; do install -m 0755 "$here/bin/$f" "$BIN_DIR/"; done
sed "s|@BIN_DIR@|$BIN_DIR|" "$here/$unit" > "$UNIT_DIR/$unit"
chmod 0644 "$UNIT_DIR/$unit"
echo "Installed the plugins into $PLUGIN_DIR, ${bins[*]} into $BIN_DIR and $unit into $UNIT_DIR."
echo "The daemon as a service (optional): systemctl --user daemon-reload &&" \
    "systemctl --user enable --now $daemon"

case ":$PATH:" in
    *":$BIN_DIR:"*) ;;
    *) echo "Note: $BIN_DIR is not on PATH, so snapsink cannot start $daemon;" \
        "add it to PATH or set GST_SNAPCAST_DAEMON=$BIN_DIR/$daemon." ;;
esac
if command -v gst-inspect-1.0 >/dev/null; then
    if gst-inspect-1.0 snapsink >/dev/null 2>&1 && gst-inspect-1.0 snapsrc >/dev/null 2>&1; then
        echo "GStreamer finds snapsink and snapsrc."
    else
        echo "GStreamer does not find snapsink/snapsrc yet: is $PLUGIN_DIR scanned" \
            "(GST_PLUGIN_PATH, a per-user dir only for the user who installed)?" \
            "Try: gst-inspect-1.0 snapsink"
    fi
fi
