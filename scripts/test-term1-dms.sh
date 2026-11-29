#!/usr/bin/env bash

set -euo pipefail -x

# terminal 1: dms, the media server (MUSIC: the folder with your music)
export MUSIC=~/mnt/musik/Alice
target/dlna/dms -path "$MUSIC" -friendlyName "dms snapcast PoC" \
    -snapcastStream 'snapcast-tcp://{host}:1704/{stream}?control=1705' \
    -snapcastFeeder "$PWD/target/dlna/session-sender --mode shared --idle-exit 120" \
    2>&1 | tee target/dlna-logs/dms.log
