#!/usr/bin/env python3
"""Own notification sound (BA-30 T08): a soft two-tone chime, synthesised here – no third-party
audio, so no licence question. Writes a 16-bit mono WAV; `build`-free conversion with ffmpeg:
  python3 werkzeuge/ton_erzeugen.py /tmp/ton.wav
  ffmpeg -i /tmp/ton.wav -c:a pcm_s16le ios/App/Toene/benachrichtigung.caf
  ffmpeg -i /tmp/ton.wav -c:a libvorbis -q:a 4 android/app/src/main/res/raw/benachrichtigung.ogg
"""
import math
import struct
import sys
import wave

RATE = 44100


def ton(freq, start, dauer, laut, puffer):
    for i in range(int(dauer * RATE)):
        t = i / RATE
        # Soft attack, exponential decay; a quiet octave overtone for a bell-like colour.
        huelle = min(1.0, t / 0.008) * math.exp(-t * 7.0)
        w = math.sin(2 * math.pi * freq * t) + 0.25 * math.sin(4 * math.pi * freq * t)
        j = int(start * RATE) + i
        if j < len(puffer):
            puffer[j] += laut * huelle * w


def main(ziel):
    puffer = [0.0] * int(0.75 * RATE)
    ton(784.0, 0.0, 0.6, 0.45, puffer)   # G5
    ton(1046.5, 0.12, 0.6, 0.4, puffer)  # C6
    spitze = max(abs(x) for x in puffer) or 1.0
    with wave.open(ziel, "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(RATE)
        w.writeframes(b"".join(struct.pack("<h", int(x / spitze * 0.8 * 32767)) for x in puffer))


if __name__ == "__main__":
    main(sys.argv[1])
