#!/usr/bin/env bash
# The relay's silent next track, on the host (docs/claude/dms-gmrender-relay-bug.md,
# "Test setup on the host"): a dms with the test tracks, two gmrender rooms and
# dlna-relay, for BubbleUPnP on a phone. Both rooms play into one PipeWire null sink,
# room 1 on the left, room 2 on the right, which is recorded; the devcontainer
# analyses the recording and the logs (scripts/relaybug/analyze.py).
#
# Usage: scripts/test-relaybug-host.sh [LISTEN=1] [IFACE=X] [SLAVE1=M] [SLAVE2=M]
#   LISTEN=1   also hear the null sink on the default output (both rooms mixed)
#   IFACE=X    the network interface for dms and gmrender (default: theirs)
#   SLAVE1=M, SLAVE2=M  pulsesink's slave-method in room 1 or 2: none or resample
#              (default: skew, which snapsrc turns into resample; it leaves the
#              others alone). SLAVE2=none against room 1's resample: an A/B test.
#   LOCKQ=1    both rooms ask PipeWire not to change the graph's quantum while
#              they play (pulsesink stream-properties node.lock-quantum; an
#              experiment: check with pw-dump that the node has it)
#   (Stop with Ctrl-C.)
# All also work as environment variables (LISTEN=1 scripts/test-relaybug-host.sh).
#
# Needs: make install (daemon, session tool, plugins, dlna-relay) and make dlna-build
# (target/dlna/dms, target/dlna/gmediarender); for every UPnP request in the room
# logs, build with: make dlna-build GMR_CPPFLAGS=-DENABLE_ACTION_LOGGING
# The test tracks: target/relaybug/music (see the doc for making them again).
#
# Writes into target/relaybug/<date-time>/: rec.wav, rec.start (its start, epoch
# seconds), dms.log, room1.log, room2.log, relay.log, status.jsonl (Server.GetStatus
# every 2 s), daemon.log (if this script started the daemon), events.txt (the
# notes you type while it runs: press Enter, type what you just did in BubbleUPnP),
# info.txt (the machine: CPUs, load, what is installed), top.txt (the busiest
# processes every 5 s: a slow machine's CPU at the track changes) and pwtop.txt
# (pw-top every 30 s: PipeWire's quantum, rates, drivers and errors).
#
# The rooms, "relaybug 1" and "relaybug 2", have their own UUIDs and ports (49511,
# 49512), the dms "dms relaybug" its own port (1339): your usual rooms and dms can
# keep running. The Snapcast daemon is shared: an already running one is used.
set -euo pipefail

cd "$(dirname "$0")/.."
ROOT=$PWD
MUSIC=$ROOT/target/relaybug/music
OUT=$ROOT/target/relaybug/$(date +%Y%m%d-%H%M%S)
DMS=$ROOT/target/dlna/dms
GMR=$ROOT/target/dlna/gmediarender
SINK=relaybug

die() { echo "test-relaybug-host: $*" >&2; exit 1; }
for arg in "$@"; do
    case $arg in
        LISTEN=* | IFACE=* | SLAVE1=* | SLAVE2=* | LOCKQ=*) export "${arg?}" ;;
        -h | --help) sed -n '2,34p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) die "unknown argument '$arg' (LISTEN=1, IFACE=X, SLAVE1=M, SLAVE2=M, LOCKQ=1; --help)" ;;
    esac
done
for v in "${SLAVE1:-}" "${SLAVE2:-}"; do
    case $v in "" | none | resample | skew) ;; *) die "slave-method '$v': none, resample or skew" ;; esac
done
[ -d "$MUSIC" ] && ls "$MUSIC"/*.flac >/dev/null 2>&1 || die "no test tracks in $MUSIC"
[ -x "$DMS" ] && [ -x "$GMR" ] || die "no $DMS or $GMR: run make dlna-build"
for tool in gst-snapcast-daemon dlna-relay pactl parecord python3; do
    command -v "$tool" >/dev/null || die "$tool isn't on PATH"
done
for port in 1339 49511 49512; do
    if (exec 3<>"/dev/tcp/127.0.0.1/$port") 2>/dev/null; then die "port $port is in use"; fi
done
mkdir -p "$OUT"
{
    echo "$(date -Is) $(uname -a)"
    echo "SLAVE1=${SLAVE1:-} SLAVE2=${SLAVE2:-} LOCKQ=${LOCKQ:-} LISTEN=${LISTEN:-}"
    echo "CPUs: $(nproc)  load: $(cut -d' ' -f1-3 /proc/loadavg)"
    grep -m1 'model name' /proc/cpuinfo || true
    echo; scripts/check-installed.sh 2>&1 || true
} > "$OUT/info.txt"

pids=() modules=()
cleanup() {
    trap - INT TERM EXIT
    echo; echo "Stopping ..."
    [ -n "${rec:-}" ] && kill -INT "$rec" 2>/dev/null && wait "$rec" 2>/dev/null
    for pid in "${pids[@]}"; do kill "$pid" 2>/dev/null || true; done
    wait 2>/dev/null || true
    for m in "${modules[@]}"; do pactl unload-module "$m" 2>/dev/null || true; done
    echo "Logs and recording: $OUT"
}
trap cleanup INT TERM EXIT

# The daemon: a running one is used (its log is yours then: a systemd unit logs into
# the journal); else one with a debug log for this test.
if pgrep -x gst-snapcast-da >/dev/null; then
    echo "Using the running Snapcast daemon (for its debug log: stop it and start this again)"
else
    GST_SNAPCAST_DAEMON_LOG=debug gst-snapcast-daemon --grace-secs 86400 \
        --stream-linger-secs 60 --log "$OUT/daemon.log" &
    pids+=($!)
    sleep 1
fi

# The null sink both rooms play into, and its recording.
modules+=("$(pactl load-module module-null-sink sink_name=$SINK rate=48000 channels=2 \
    sink_properties=device.description=relaybug)")
if [ "${LISTEN:-0}" = 1 ]; then
    modules+=("$(pactl load-module module-loopback source=$SINK.monitor)")
fi
date +%s.%N > "$OUT/rec.start"
parecord --device=$SINK.monitor --format=s16le --rate=48000 --channels=2 \
    --file-format=wav "$OUT/rec.wav" &
rec=$!

iface=()
[ -n "${IFACE:-}" ] && iface=(-I "$IFACE")
dms_iface=()
[ -n "${IFACE:-}" ] && dms_iface=(-ifname "$IFACE")

GST_DEBUG_NO_COLOR=1 GST_DEBUG=snapsink:4 "$DMS" -path "$MUSIC" -friendlyName "dms relaybug" \
    -http :1339 "${dms_iface[@]}" \
    -snapcastStream 'snapcast-tcp://{host}:1704/{stream}?control=1705' \
    > "$OUT/dms.log" 2>&1 &
pids+=($!)

# room N SIDE: a room playing into the null sink on one channel only (the mix
# matrix: rows are the output channels, columns the input ones).
room() {
    local n=$1 m slave_var="SLAVE$1" slave=""
    if [ -n "${!slave_var:-}" ]; then slave="slave-method=${!slave_var}"; fi
    if [ "${LOCKQ:-0}" = 1 ]; then slave="$slave stream-properties=\"props,node.lock-quantum=(string)true\""; fi
    if [ "$2" = left ]; then m='<<(float)0.5,(float)0.5>,<(float)0.0,(float)0.0>>'
    else m='<<(float)0.0,(float)0.0>,<(float)0.5,(float)0.5>>'; fi
    GST_DEBUG_NO_COLOR=1 GST_DEBUG='snapsrc:5,snapcast*:4,2' "$GMR" -f "relaybug $n" \
        -u "6a1c4e2f-5b3d-4c7a-9e10-2f8b6d4a1c1$n" -p "4951$n" "${iface[@]}" \
        --snapcast-sessions --logfile stdout \
        --gstout-audiopipe "audioconvert ! audio/x-raw,channels=2 ! audioconvert mix-matrix=\"$m\" ! audio/x-raw,channels=2 ! pulsesink device=$SINK $slave client-name=\"relaybug $n\"" \
        > "$OUT/room$n.log" 2>&1 &
    pids+=($!)
}
room 1 left
room 2 right
sleep 2

dlna-relay run "relaybug 1" --follower "relaybug 2" -v > "$OUT/relay.log" 2>&1 &
pids+=($!)

# The 15 busiest processes every 5 s (the session helpers come and go with the tracks).
# (A read loop, not awk: mawk buffers its input.)
top -b -d 5 -w 200 | while IFS= read -r line; do
    case $line in "top -"*) n=0 ;; esac
    n=$((n + 1))
    if [ "$n" -le 22 ]; then printf '%s\n' "$line"; fi
done > "$OUT/top.txt" &
pids+=($!)

# PipeWire's view every 30 s: each node's quantum, rate, driver and errors (xruns).
if command -v pw-top >/dev/null; then
    while :; do date +%T; pw-top -b -n 2 2>&1; sleep 30; done > "$OUT/pwtop.txt" &
    pids+=($!)
fi

# Server.GetStatus every 2 s (port 1705; nothing until a session runs).
python3 -I - "$OUT/status.jsonl" <<'EOF' &
import json, socket, sys, time
out = open(sys.argv[1], "a")
while True:
    try:
        with socket.create_connection(("127.0.0.1", 1705), timeout=2) as s:
            s.sendall(b'{"id":1,"jsonrpc":"2.0","method":"Server.GetStatus"}\r\n')
            buf = b""
            while b"\n" not in buf:
                chunk = s.recv(65536)
                if not chunk:
                    break
                buf += chunk
        answer = json.loads(buf.split(b"\n")[0])
        out.write(json.dumps({"t": time.time(), "status": answer.get("result")}) + "\n")
        out.flush()
    except (OSError, ValueError):
        pass
    time.sleep(2)
EOF
pids+=($!)

cat <<EOT

Running. In BubbleUPnP: media server "dms relaybug", renderer "relaybug 1" (the
master; the relay makes "relaybug 2" follow). Play the tracks a1, a2, b1, b2 in a row.
Type a note and Enter after each thing you do (e.g. "play a1", "gapless on"), and
Ctrl-C at the end. Output: $OUT
EOT
while read -r -p "note> " note; do
    printf '%s %s\n' "$(date +%T.%3N)" "$note" >> "$OUT/events.txt"
done
