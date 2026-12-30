#!/usr/bin/env bash

set -euo pipefail -x

# Run from anywhere: the paths below are relative to the repository root.
cd "$(dirname "$0")/.."
mkdir -p target/dlna-logs

export MPD=/usr/bin/mpd

mkdir -p ~/.config/mpd/playlists ~/.cache/mpd ~/.local/state/mpd || true

$MPD --no-daemon --stderr -v docs/mpd/mpd-private.conf 2>&1 | tee -a target/dlna-logs/mpd.log
