#!/usr/bin/env bash

set -euo pipefail -x

# Run from anywhere: the paths below are relative to the repository root.
cd "$(dirname "$0")/.."
mkdir -p target/dlna-logs

target/dlna/dlna-relay run "room 1" --follower "room 2" -v     2>&1 | tee -a target/dlna-logs/dlna-relay.log
