#!/usr/bin/env python3
"""Generates the audio test fixtures used by the NEXUS DJ test-suites.

Creates a 12 s synthetic house loop at 128 BPM in A minor (kick on every beat,
off-beat hats, A-minor pad + bass), then encodes it with ffmpeg into every
format the engine claims to support. Run from the repo root:
    python3 scripts/make_fixtures.py
"""
import math, os, random, struct, subprocess, sys, wave

OUT = os.path.join(os.path.dirname(__file__), "..", "engine", "fixtures")
SR = 44100
BPM = 128.0
DUR = 12.0

def synth(sr=SR, dur=DUR, bpm=BPM, freqs=(110.0, 220.0, 261.63, 329.63, 440.0)):
    n = int(sr * dur)
    beat = 60.0 / bpm
    out = [0.0] * n
    rnd = random.Random(42)
    # kick
    t_beat = 0.0
    while t_beat < dur:
        start = int(t_beat * sr)
        phase = 0.0
        for i in range(int(0.25 * sr)):
            if start + i >= n: break
            t = i / sr
            f = 50.0 + 90.0 * math.exp(-t * 30.0)
            phase += 2 * math.pi * f / sr
            out[start + i] += 0.8 * math.sin(phase) * math.exp(-t * 9.0)
        # off-beat hat
        hs = int((t_beat + beat / 2) * sr)
        for i in range(int(0.04 * sr)):
            if hs + i >= n: break
            out[hs + i] += 0.12 * (rnd.random() * 2 - 1) * math.exp(-i / sr * 90.0)
        t_beat += beat
    # pad (A minor) and bass
    for i in range(n):
        t = i / sr
        s = 0.0
        for k, f in enumerate(freqs):
            s += math.sin(2 * math.pi * f * t + k) * (0.10 if k else 0.16)
        out[i] += s * (0.6 + 0.4 * math.sin(2 * math.pi * 0.25 * t))
    peak = max(abs(v) for v in out)
    return [v / peak * 0.89 for v in out]

def write_wav(path, samples, sr=SR, channels=2):
    with wave.open(path, "wb") as w:
        w.setnchannels(channels); w.setsampwidth(2); w.setframerate(sr)
        frames = bytearray()
        for v in samples:
            iv = int(max(-1, min(1, v)) * 32767)
            frames += struct.pack("<h", iv) * channels
        w.writeframes(bytes(frames))

def ff(*args):
    subprocess.run(["ffmpeg", "-y", "-loglevel", "error", *args], check=True)

def main():
    os.makedirs(OUT, exist_ok=True)
    s = synth()
    base = os.path.join(OUT, "loop128_am.wav")
    write_wav(base, s)
    meta = ["-metadata", "title=Fixture Loop", "-metadata", "artist=Nexus Test", "-metadata", "album=Fixtures",
            "-metadata", "genre=House", "-metadata", "date=2024"]
    ff("-i", base, *meta, "-codec:a", "libmp3lame", "-b:a", "192k", os.path.join(OUT, "loop128_am.mp3"))
    ff("-i", base, *meta, os.path.join(OUT, "loop128_am.flac"))
    ff("-i", base, *meta, "-c:a", "pcm_s16be", os.path.join(OUT, "loop128_am.aiff"))
    ff("-i", base, *meta, "-c:a", "aac", "-b:a", "160k", os.path.join(OUT, "loop128_am.m4a"))
    ff("-i", base, "-c:a", "aac", "-b:a", "160k", "-f", "adts", os.path.join(OUT, "loop128_am.aac"))
    ff("-i", base, *meta, "-c:a", "alac", os.path.join(OUT, "loop128_am_alac.m4a"))
    ff("-i", base, *meta, "-c:a", "libvorbis", "-q:a", "4", os.path.join(OUT, "loop128_am.ogg"))
    # 96 kHz 24-bit float WAV and a mono file
    ff("-i", base, "-t", "3", "-ar", "96000", "-c:a", "pcm_f32le", os.path.join(OUT, "loop128_96k_float.wav"))
    ff("-i", base, "-ac", "1", os.path.join(OUT, "loop128_mono.wav"))
    # Different track: 100 BPM in C major for analysis tests (6 s)
    c = synth(dur=12.0, bpm=100.0, freqs=(130.81, 261.63, 329.63, 392.0, 523.25))
    write_wav(os.path.join(OUT, "loop100_c.wav"), c)
    # MP3 with embedded cover art (1x1 PNG)
    png = os.path.join(OUT, "_cover.png")
    ff("-f", "lavfi", "-i", "color=c=blue:s=16x16", "-frames:v", "1", png)
    ff("-i", os.path.join(OUT, "loop128_am.mp3"), "-i", png, "-map", "0:a", "-map", "1:v", "-c", "copy",
       "-id3v2_version", "3", "-metadata:s:v", "title=Album cover", "-metadata:s:v", "comment=Cover (front)",
       os.path.join(OUT, "with_cover.mp3"))
    os.remove(png)
    # Corrupted file: valid header followed by garbage
    good = open(os.path.join(OUT, "loop128_am.mp3"), "rb").read()
    rnd = random.Random(7)
    bad = good[:2000] + bytes(rnd.getrandbits(8) for _ in range(20000))
    open(os.path.join(OUT, "corrupt.mp3"), "wb").write(bad)
    open(os.path.join(OUT, "not_audio.mp3"), "wb").write(b"this is not an audio file" * 40)
    print("fixtures written to", os.path.abspath(OUT))

if __name__ == "__main__":
    sys.exit(main())
