#!/usr/bin/env python3
"""Helpers for scripts/play.sh and scripts/checks/play.sh (stdlib only).

  playlib.py window
      Prints the id of the largest visible window on $DISPLAY (doomrs's).
  playlib.py wav RAW OUT.wav
      Wraps the recorded mono s16le 22050 Hz audio in a WAV header.
  playlib.py match SHOT.ppm FULL TRACE FROM_TICK TO_TICK [OUT.ppm]
      Scales the window screenshot down to Doom's 320x200 screen and finds the
      reference frame (from doomref --full FULL, with ticks from its TRACE)
      drawn between FROM_TICK and TO_TICK that it matches best. Prints
      "<fraction of pixels identical> <tick of that frame>"; OUT.ppm gets the
      reference frame, to look at side by side.
  playlib.py diff A.ppm B.ppm
      Prints the fraction of pixels that differ between two screenshots.
  playlib.py loud PLAYDIR FROM TO
      RMS loudness (0..1) of what the speakers played between FROM and TO
      seconds after the recording started.
  playlib.py at PLAYDIR EVENT...
      Seconds after the recording started at which the first event of
      $play/events was logged (shot NAME, key KEY, window, launch).
"""
import array
import math
import os
import re
import subprocess
import sys
import wave

W, H = 320, 200
RATE = 22050


def window():
    ids = set()
    for args in (["--name", ""], ["--class", ""], ["--classname", ""]):
        r = subprocess.run(["xdotool", "search", "--onlyvisible", *args], capture_output=True, text=True)
        ids.update(x for x in r.stdout.split() if x.isdigit())
    best, area = None, 0
    for wid in ids:
        r = subprocess.run(["xdotool", "getwindowgeometry", wid], capture_output=True, text=True)
        m = re.search(r"Geometry: (\d+)x(\d+)", r.stdout)
        if m and int(m.group(1)) >= W and int(m.group(2)) >= H and int(m.group(1)) * int(m.group(2)) > area:
            best, area = wid, int(m.group(1)) * int(m.group(2))
    if best is None:
        sys.exit(1)
    print(best)


def read_ppm(path):
    data = open(path, "rb").read()
    fields, pos = [], 0
    while len(fields) < 4:
        while data[pos:pos + 1].isspace():
            pos += 1
        if data[pos:pos + 1] == b"#":
            pos = data.index(b"\n", pos) + 1
            continue
        end = pos
        while not data[end:end + 1].isspace():
            end += 1
        fields.append(data[pos:end])
        pos = end
    if fields[0] != b"P6" or fields[3] != b"255":
        raise SystemExit(f"{path}: not an 8-bit P6 PPM")
    w, h = int(fields[1]), int(fields[2])
    return w, h, data[pos + 1: pos + 1 + w * h * 3]


def write_ppm(path, w, h, rgb):
    with open(path, "wb") as f:
        f.write(b"P6\n%d %d\n255\n" % (w, h) + rgb)


def to_screen(path):
    """The window's picture as Doom's 320x200 screen. The window must show the
    screen scaled by a whole number k in both directions, filling the window or
    centred in it (spec: README.md, "Playing it"). k is the largest scale at
    which the centred 320k x 200k area is made of uniform k x k blocks."""
    w, h, rgb = read_ppm(path)
    if w < W or h < H:
        raise SystemExit(f"window is {w}x{h}: smaller than 320x200")

    def px(x, y):
        s = (y * w + x) * 3
        return rgb[s:s + 3]

    def origin(k):
        return (w - W * k) // 2, (h - H * k) // 2

    def uniform(k):
        ox, oy = origin(k)
        bad = total = 0
        for by in range(0, H, 7):
            for bx in range(0, W, 5):
                x0, y0 = ox + bx * k, oy + by * k
                c = px(x0, y0)
                total += 1
                if any(px(x0 + i, y0 + j) != c for j in range(k) for i in range(k)):
                    bad += 1
        return bad <= total // 100

    k = next((k for k in range(min(w // W, h // H), 1, -1) if uniform(k)), 1)
    ox, oy = origin(k)
    out = bytearray(W * H * 3)
    for y in range(H):
        for x in range(W):
            d = (y * W + x) * 3
            out[d:d + 3] = px(ox + x * k + k // 2, oy + y * k + k // 2)
    return bytes(out)


def ref_frames(full, trace, lo, hi):
    """{rgb: first tick} for the reference's frames presented between lo and hi."""
    ticks = {}
    for line in open(trace):
        p = line.split()
        if p and p[0] == "F":
            ticks[int(p[1])] = int(p[2])
    data = open(full, "rb").read()
    frames, pos = {}, 0
    while True:
        pos = data.find(b"=== frame ", pos)
        if pos < 0:
            break
        nl = data.index(b"\n", pos)
        n = int(data[pos + 10:nl])
        rgb = data[nl + 1: nl + 1 + W * H * 3]
        pos = nl + 1 + W * H * 3
        t = ticks.get(n)
        if t is not None and lo <= t <= hi and len(rgb) == W * H * 3:
            frames.setdefault(rgb, t)
    return frames


def same_pixels(a, b):
    n, rowb = 0, W * 3
    for r in range(0, len(a), rowb):
        ra, rb = a[r:r + rowb], b[r:r + rowb]
        if ra == rb:
            n += W
        else:
            n += sum(1 for i in range(0, rowb, 3) if ra[i:i + 3] == rb[i:i + 3])
    return n


def match(shot, full, trace, lo, hi, out=None):
    s = to_screen(shot)
    frames = ref_frames(full, trace, int(lo), int(hi))
    if not frames:
        raise SystemExit(f"the reference drew no frames between ticks {lo} and {hi}")
    best, bt, bf = -1, None, None
    for rgb, t in frames.items():
        n = same_pixels(s, rgb)
        if n > best:
            best, bt, bf = n, t, rgb
            if n == W * H:
                break
    if out:
        write_ppm(out, W, H, bf)
        write_ppm(out.replace(".ppm", "") + ".shot320.ppm", W, H, s)
    print(f"{best / (W * H):.4f} {bt}")


def diff(a, b):
    sa, sb = to_screen(a), to_screen(b)
    print(f"{1 - same_pixels(sa, sb) / (W * H):.4f}")


def wav(raw, out):
    with wave.open(out, "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(RATE)
        w.writeframes(open(raw, "rb").read())


def t0(play):
    return float(open(os.path.join(play, "audio.t0")).read().split()[0]) if os.path.exists(
        os.path.join(play, "audio.t0")) else None


def at(play, *event):
    start = t0(play) or float(open(os.path.join(play, "events")).readline().split()[0])
    for line in open(os.path.join(play, "events")):
        p = line.split()
        if p[1:1 + len(event)] == list(event):
            print(f"{float(p[0]) - start:.3f}")
            return
    raise SystemExit(f"no event '{' '.join(event)}'")


def loud(play, a, b):
    samples = array.array("h")
    raw = open(os.path.join(play, "audio.raw"), "rb").read()
    samples.frombytes(raw[: len(raw) // 2 * 2])
    i, j = max(0, int(float(a) * RATE)), min(len(samples), int(float(b) * RATE))
    if j <= i:
        print("0.0000")
        return
    print(f"{math.sqrt(sum(x * x for x in samples[i:j]) / (j - i)) / 32768:.4f}")


if __name__ == "__main__":
    cmd, args = sys.argv[1], sys.argv[2:]
    {"window": window, "wav": wav, "match": match, "diff": diff, "loud": loud, "at": at}[cmd](*args)
