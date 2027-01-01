#!/usr/bin/env python3
"""Analyse a relay-bug recording (docs/claude/dms-gmrender-relay-bug.md).

Usage: analyze.py REC.wav [--start EPOCH] [--win SECONDS] [--all]

REC.wav: stereo S16LE, room 1 on the left channel and room 2 on the right, of the
test tracks made by gen-track.py (a tone, 440 or 660 Hz, and a 2 ms click at the
start of every second). Header sizes are ignored (a recording cut off by a kill has
wrong ones).

Prints, per window (default 1 s) and room: silence ("-"), the dominant tone, or
NOISE (sound without a clean tone: stutter, wrong decoding), with the level (0 dB:
the tone at full volume; the rooms' volume lowers it). Only changes of what plays
are printed, unless --all. Below about -60 dB the tone is a few LSB and may read as
NOISE. Then the clicks: for each run of clicks in both rooms, the
offset room 2 - room 1 (median, min, max) and clicks only one room played.
--start EPOCH (the recording's start, seconds since 1970, e.g. from
`date +%s.%N`) adds the wall-clock time, to find the moment in the logs.

Pure Python (no numpy, the devcontainer has none); a minute takes a few seconds.
"""
import math
import struct
import sys
import time

TONES = (440, 660)
# The level depends on the rooms' volume (PipeWire applies it before the null sink),
# so the thresholds follow the tone: its amplitude is about median(|x|) / 0.707, and
# the click is 3 times the tone (0.9 vs 0.3 FS). Digital silence is 0.
SILENCE_RMS = 0.7


def click_level(x):
    a = sorted(abs(v) for v in x)[len(x) // 2] / 0.707
    return max(2 * a, 3)


def read_wav(path):
    data = open(path, "rb").read()
    if data[:4] != b"RIFF" or data[8:12] != b"WAVE":
        sys.exit(f"{path}: not a WAV file")
    fmt = data.find(b"fmt ")
    channels, rate = struct.unpack("<HI", data[fmt + 10 : fmt + 16])
    bits = struct.unpack("<H", data[fmt + 22 : fmt + 24])[0]
    if channels != 2 or bits != 16:
        sys.exit(f"{path}: {channels} channels, {bits} bits; want 2, 16")
    pcm = data[data.find(b"data") + 8 :]
    n = len(pcm) // 4
    left, right = [0] * n, [0] * n
    for k, (a, b) in enumerate(struct.iter_unpack("<hh", pcm[: n * 4])):
        left[k] = a
        right[k] = b
    return rate, left, right


def goertzel(x, f, rate):
    w = 2 * math.pi * f / rate
    c = 2 * math.cos(w)
    s1 = s2 = 0.0
    for v in x:
        s1, s2 = v + c * s1 - s2, s1
    return 2 * math.sqrt(max(s1 * s1 + s2 * s2 - c * s1 * s2, 0)) / len(x)


def label(x, rate):
    # The tone is judged on the longest stretch without a click: cutting the click
    # out would leave a phase jump that looks like noise.
    level = click_level(x)
    segs, cur = [], []
    for v in x:
        if abs(v) >= level:
            if cur:
                segs.append(cur)
            cur = []
        else:
            cur.append(v)
    segs.append(cur)
    x = max(segs, key=len)
    if len(x) < rate // 25:
        return "click"
    rms = math.sqrt(sum(v * v for v in x) / len(x))
    if rms < SILENCE_RMS:
        return "-"
    # A pure tone's magnitude is its amplitude, rms * sqrt 2. Judged per 0.1 s and
    # averaged: a resampling sink (PipeWire, slave-method=resample) moves the tone
    # a fraction of a hertz, which over a whole second lowers the magnitude a lot.
    step = rate // 10
    parts = [x[i : i + step] for i in range(0, len(x) - step + 1, step)] or [x]
    best, f = max(
        (sum(goertzel(p, f, rate) for p in parts) / len(parts), f) for f in TONES
    )
    q = best / (rms * math.sqrt(2))
    db = 20 * math.log10(rms * math.sqrt(2) / 32768 / 0.3)  # 0 dB: the track's tone
    return f"{f if q > 0.7 else 'NOISE'} {db:+4.0f}dB"


def clicks(x, rate):
    # The threshold per second of audio, from that second's tone.
    out, k, level, block = [], 0, None, -1
    while k < len(x):
        if k // rate != block:
            block = k // rate
            level = click_level(x[block * rate : (block + 1) * rate])
        if abs(x[k]) > level:
            out.append(k / rate)
            k += rate // 2
        else:
            k += 1
    return out


def main():
    args = sys.argv[1:]
    if not args or args[0].startswith("-"):
        sys.exit(__doc__)
    path, start, win, show_all = args[0], None, 1.0, False
    i = 1
    while i < len(args):
        if args[i] == "--start":
            start = float(args[i + 1])
            i += 2
        elif args[i] == "--win":
            win = float(args[i + 1])
            i += 2
        elif args[i] == "--all":
            show_all = True
            i += 1
        else:
            sys.exit(f"unknown argument {args[i]}")
    rate, left, right = read_wav(path)

    def when(t):
        if start is None:
            return f"{t:7.1f}"
        wall = time.strftime("%H:%M:%S", time.localtime(start + t))
        return f"{t:7.1f} {wall}"

    print(f"{path}: {len(left) / rate:.1f} s at {rate} Hz")
    print(f"{'t':>7}{' wall' if start is not None else ''}  {'room1':>11}  {'room2':>11}"
          "   (level: 0 dB = the track's tone at full volume)")
    w = int(win * rate)
    prev = None
    for s in range(0, len(left) - w + 1, w):
        row = (label(left[s : s + w], rate), label(right[s : s + w], rate))
        # Only changes of what plays; the level is printed, not compared.
        key = tuple(r.split()[0] for r in row)
        if show_all or key != prev:
            print(f"{when(s / rate)}  {row[0]:>11}  {row[1]:>11}")
        prev = key

    cl, cr = clicks(left, rate), clicks(right, rate)
    print(f"clicks: room1 {len(cl)}, room2 {len(cr)}")
    # Pair each click of room 1 with the nearest of room 2 (within 0.4 s); a run
    # ends at a gap of more than 1.5 s (a track change, a pause).
    runs, run, last = [], [], None
    unpaired = []
    for a in cl:
        near = min(cr, key=lambda b: abs(b - a), default=None)
        if near is None or abs(near - a) > 0.4:
            unpaired.append(("room1", a))
            continue
        if last is not None and a - last > 1.5 and run:
            runs.append(run)
            run = []
        run.append((a, 1000 * (near - a)))
        last = a
    if run:
        runs.append(run)
    for b in cr:
        if not any(abs(b - a) <= 0.4 for a in cl):
            unpaired.append(("room2", b))
    for run in runs:
        offs = sorted(o for _, o in run)
        print(
            f"  {when(run[0][0])} .. {run[-1][0]:7.1f}: {len(run):3} clicks, "
            f"room2 - room1 median {offs[len(offs) // 2]:+6.1f} ms, "
            f"min {offs[0]:+6.1f}, max {offs[-1]:+6.1f}"
        )
    # Clicks only one room played, as runs (gap > 1.5 s or the other room ends one).
    alone = []
    for room, t in sorted(unpaired, key=lambda p: p[1]):
        if alone and alone[-1][0] == room and t - alone[-1][2] <= 1.5:
            alone[-1][2] = t
            alone[-1][3] += 1
        else:
            alone.append([room, t, t, 1])
    for room, first, end, count in alone:
        print(f"  {when(first)} .. {end:7.1f}: {count:3} clicks only in {room}")


main()
