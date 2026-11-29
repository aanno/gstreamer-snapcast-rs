#!/usr/bin/env bash

set -euo pipefail -x

pgrep -a gst-snapcast-da || true
sleep 1

# terminal 0: the shared server daemon, with its log at hand
# normally at ~/.local/bin/gst-snapcast-daemon - but only after an install
gst-snapcast-daemon --grace-secs 86400 --stream-linger-secs 60 --log target/dlna-logs/daemon.log

