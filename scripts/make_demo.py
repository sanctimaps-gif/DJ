#!/usr/bin/env python3
"""Generates the two royalty-free demo tracks bundled with the web edition."""
import os, sys, subprocess
sys.path.insert(0, os.path.dirname(__file__))
from make_fixtures import synth, write_wav

OUT = os.path.join(os.path.dirname(__file__), "..", "app", "public", "demo")
os.makedirs(OUT, exist_ok=True)
tracks = [
    ("Nexus Demo - Electric Drive", 126.0, (110.0, 220.0, 261.63, 329.63, 440.0), "8A"),   # A minor
    ("Nexus Demo - Violet Horizon", 124.0, (82.41, 164.81, 196.0, 246.94, 329.63), "9A"),  # E minor
]
for name, bpm, freqs, _ in tracks:
    wav = os.path.join(OUT, "_tmp.wav")
    write_wav(wav, synth(dur=48.0, bpm=bpm, freqs=freqs))
    subprocess.run(["ffmpeg", "-y", "-loglevel", "error", "-i", wav, "-metadata", f"title={name.split(' - ')[1]}",
                    "-metadata", "artist=Nexus Demo", "-metadata", "album=NEXUS DJ Démo", "-metadata", "genre=House",
                    "-codec:a", "libmp3lame", "-b:a", "160k", os.path.join(OUT, name + ".mp3")], check=True)
    os.remove(wav)
print("demo tracks written to", os.path.abspath(OUT))
