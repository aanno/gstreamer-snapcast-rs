#!/usr/bin/env bash

set -euo pipefail -x

# Run from anywhere: the paths below are relative to the repository root.
cd "$(dirname "$0")/.."
mkdir -p target/dlna-logs

mpd-follower --name fow --mpd localhost:6602 --sink "pulsesink client-name=\"follower\""
