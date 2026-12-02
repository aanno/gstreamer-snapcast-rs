#!/usr/bin/env bash

set -euo pipefail -x

# Run from anywhere: the paths below are relative to the repository root.
cd "$(dirname "$0")/.."
mkdir -p target/dlna-logs

# terminal 1: dms, the media server (MUSIC: the folder with your music)
export MUSIC=~/mnt/musik/Alice
# The session helper from make dlna-build, not an older one on PATH (without
# -snapcastFeeder dms takes gst-snapcast-session from PATH).
FEEDER=$PWD/target/dlna/gst-snapcast-session
test -x "$FEEDER" || { echo "$FEEDER missing: run make dlna-build (on this side)" >&2; exit 1; }
target/dlna/dms -path "$MUSIC" -friendlyName "dms snapcast PoC" \
    -snapcastStream 'snapcast-tcp://{host}:1704/{stream}?control=1705' \
    -snapcastFeeder "$FEEDER" \
    2>&1 | tee target/dlna-logs/dms.log
