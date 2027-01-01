#!/usr/bin/env python3
# spectrum.py REC.wav T0 T1 CH: a closer look at a stretch of a relay-bug recording
# (analyze.py): per 0.1 s window the level (RMS, clicks left out) and the magnitude at
# a few frequencies; CH 0 = room 1 (left), 1 = room 2. A clean tone gives about 9800
# at its frequency and near 0 elsewhere; a phase jump (stutter) drops it in one window.
import math, struct, sys
path, t0, t1, ch = sys.argv[1], float(sys.argv[2]), float(sys.argv[3]), int(sys.argv[4])
data = open(path, 'rb').read(); pcm = data[data.find(b'data')+8:]; rate = 48000
x = [f[ch] for f in struct.iter_unpack('<hh', pcm[int(t0*rate)*4:int(t1*rate)*4])]
def g(x, f):
    w = 2*math.pi*f/rate; c = 2*math.cos(w); s1 = s2 = 0.0
    for v in x: s1, s2 = v + c*s1 - s2, s1
    return 2*math.sqrt(max(s1*s1 + s2*s2 - c*s1*s2, 0))/len(x)
fs = [220, 400, 440, 480, 660, 880, 1320]
print('t     rms   ' + ' '.join(f'{f:>6}' for f in fs))
w = 4800
for s in range(0, len(x)-w, w):
    y = [v for v in x[s:s+w] if abs(v) < 15000]
    rms = math.sqrt(sum(v*v for v in y)/len(y))
    print(f'{t0+s/rate:5.1f} {rms:6.0f} ' + ' '.join(f'{g(y,f):6.0f}' for f in fs))
