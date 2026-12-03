#!/usr/bin/env bash

set -euo pipefail -x

# Run from anywhere: the paths below are relative to the repository root.
cd "$(dirname "$0")/.."
mkdir -p target/dlna-logs

pgrep -a gst-snapcast-da || true
sleep 1

# terminal 0: the shared server daemon, with its log at hand
# normally at ~/.local/bin/gst-snapcast-daemon - but only after an install
# Its log is where a daemon started by dms or snapsink logs, too: one place, and
# after the test `cp "$XDG_RUNTIME_DIR/gst-snapcast/daemon.log" target/dlna-logs/`.
gst-snapcast-daemon --grace-secs 86400 --stream-linger-secs 60 \
    --log "$XDG_RUNTIME_DIR/gst-snapcast/daemon.log"

