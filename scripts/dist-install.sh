#!/usr/bin/env bash
# Installs gstreamer-snapcast-rs from a release tarball (`make dist`): the GStreamer
# plugins snapsink and snapsrc, the shared server daemon gst-snapcast-daemon, the
# session tool gst-snapcast-session (a media server's session feeder), the DLNA relay
# dlna-relay (renderers follow a master renderer), mpd-follower (a room that plays
# whenever an MPD partition plays), Snapweb (the web UI the daemon serves on port
# 1780), and the systemd user units gst-snapcast-daemon.service, dlna-relay@.service
# and mpd-follower.service (installed, not enabled; see inside each).
# Packed into the tarball as install.sh; run it from the unpacked directory.
#
# Usage: ./install.sh              for the current user (no root):
#                                    plugins  ~/.local/share/gstreamer-1.0/plugins
#                                    binaries ~/.local/bin
#                                    units    ~/.config/systemd/user
#                                    Snapweb  ~/.local/share/snapweb
#        sudo ./install.sh --system  system-wide:
#                                    plugins  GStreamer's plugins dir (pkg-config, or
#                                             PLUGIN_DIR=...), binaries /usr/local/bin,
#                                    units    /etc/systemd/user (for every user)
#                                    Snapweb  /usr/local/share/snapweb
#        ./install.sh --uninstall [--system]   remove what install.sh installed
#                                    (the same as ./uninstall.sh [--system])
#        ./install.sh -h | --help
#
# PLUGIN_DIR, BIN_DIR, UNIT_DIR and SNAPWEB_DIR override the directories.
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
units=(gst-snapcast-daemon.service dlna-relay@.service mpd-follower.service)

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
    SNAPWEB_DIR=${SNAPWEB_DIR:-/usr/local/share/snapweb}
else
    PLUGIN_DIR=${PLUGIN_DIR:-${XDG_DATA_HOME:-$HOME/.local/share}/gstreamer-1.0/plugins}
    BIN_DIR=${BIN_DIR:-$HOME/.local/bin}
    UNIT_DIR=${UNIT_DIR:-${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user}
    SNAPWEB_DIR=${SNAPWEB_DIR:-${XDG_DATA_HOME:-$HOME/.local/share}/snapweb}
fi

if [ "$uninstall" = 1 ]; then
    for f in "${plugins[@]}"; do rm -f "$PLUGIN_DIR/$f"; done
    for f in "${bins[@]}"; do rm -f "$BIN_DIR/$f"; done
    for u in "${units[@]}"; do rm -f "$UNIT_DIR/$u"; done
    rm -rf "$SNAPWEB_DIR"
    echo "Removed the plugins from $PLUGIN_DIR, ${bins[*]} from $BIN_DIR," \
        "${units[*]} from $UNIT_DIR and Snapweb ($SNAPWEB_DIR)."
    echo "Enabled units leave links behind: systemctl --user disable <unit> first" \
        "(systemctl --user list-unit-files 'gst-snapcast-*' 'dlna-relay@*' 'mpd-follower*')."
    exit 0
fi

install -d "$PLUGIN_DIR" "$BIN_DIR" "$UNIT_DIR"
for f in "${plugins[@]}"; do install -m 0755 "$here/lib/gstreamer-1.0/$f" "$PLUGIN_DIR/"; done
for f in "${bins[@]}"; do install -m 0755 "$here/bin/$f" "$BIN_DIR/"; done
for u in "${units[@]}"; do
    sed "s|@BIN_DIR@|$BIN_DIR|g" "$here/units/$u" > "$UNIT_DIR/$u"
    chmod 0644 "$UNIT_DIR/$u"
done
rm -rf "$SNAPWEB_DIR"
mkdir -p "$(dirname "$SNAPWEB_DIR")"
cp -r "$here/share/snapweb" "$SNAPWEB_DIR"
echo "Installed the plugins into $PLUGIN_DIR, ${bins[*]} into $BIN_DIR," \
    "${units[*]} into $UNIT_DIR and Snapweb into $SNAPWEB_DIR."
echo "Services (optional, see README.txt): systemctl --user daemon-reload &&" \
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
