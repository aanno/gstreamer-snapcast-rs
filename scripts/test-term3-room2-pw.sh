#!/usr/bin/env bash

set -euo pipefail -x

# Run from anywhere: the paths below are relative to the repository root.
cd "$(dirname "$0")/.."
mkdir -p target/dlna-logs

SINK1=alsa_output.usb-eMeet_Tech_eMeet_M0_000000000012-00.mono-fallback
SINK2=alsa_output.pci-0000_01_00.1.hdmi-stereo

# terminals 2 and 3: the rooms, each with its own name, UUID, port and output
GST_DEBUG_NO_COLOR=1 GST_DEBUG=snapsrc:4 target/dlna/gmediarender -f "room 2" -u 6a1c4e2f-5b3d-4c7a-9e10-2f8b6d4a1c02 -p 49501 \
    --snapcast-sessions --logfile stdout \
    --gstout-audiopipe "pipewiresink target-object=$SINK2 client-name=\"room 2\"" \
    --gstout-pipewire-titles \
    2>&1 | tee -a target/dlna-logs/room2.log

# --gstout-audiopipe 'pipewiresink target-object=<sink 1> client-name="room 1"', plus --gstout-pipewire-titles
# --gstout-audiopipe 'pulsesink device=<sink 2> client-name="room 2"' \

#    --gstout-audiopipe "pipewiresink target-object=$SINK2 client-name=\"room 2\"" \
#    --gstout-pipewire-titles \

