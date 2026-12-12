#!/usr/bin/env bash

set -euo pipefail -x

# Run from anywhere: the paths below are relative to the repository root.
cd "$(dirname "$0")/.."
mkdir -p target/dlna-logs

# terminal 1: dms, the media server (MUSIC: the folder with your music)
export MUSIC=~/mnt/musik/Alice
# dms asks the daemon (terminal 0) for each session; the daemon runs
# gst-snapcast-session from next to itself (make install puts both into
# ~/.local/bin). To have dms run a build of the helper itself instead, add
#   -snapcastFeeder "$PWD/target/dlna/gst-snapcast-session"
target/dlna/dms -path "$MUSIC" -friendlyName "dms snapcast PoC" \
    -snapcastStream 'snapcast-tcp://{host}:1704/{stream}?control=1705' \
    2>&1 | tee -a target/dlna-logs/dms.log
