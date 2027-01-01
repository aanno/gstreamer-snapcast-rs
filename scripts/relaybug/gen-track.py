#!/usr/bin/env python3
# gen-track.py OUT.wav FREQ RATE [SECS]: a test track for the relay bug
# (docs/claude/dms-gmrender-relay-bug.md): stereo S16, a tone at FREQ (amplitude 0.3)
# and a 2 ms click (3 kHz burst, 0.9) at the start of every second; 20 s by default.
# To FLAC: gst-launch-1.0 filesrc location=OUT.wav ! wavparse ! audioconvert ! flacenc ! filesink location=OUT.flac
import math, struct, sys, wave
out, freq, rate = sys.argv[1], float(sys.argv[2]), int(sys.argv[3])
secs = int(sys.argv[4]) if len(sys.argv) > 4 else 20
click = int(rate * 0.002)
frames = bytearray()
for n in range(rate * secs):
    t = n / rate
    v = 0.3 * math.sin(2 * math.pi * freq * t)
    if n % rate < click:
        v = 0.9 * math.sin(2 * math.pi * 3000 * t)
    s = int(v * 32767)
    frames += struct.pack('<hh', s, s)
w = wave.open(out, 'wb'); w.setnchannels(2); w.setsampwidth(2); w.setframerate(rate)
w.writeframes(bytes(frames)); w.close()
