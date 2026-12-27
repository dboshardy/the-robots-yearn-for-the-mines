"""Generates the game's weapon and explosion sounds into game/sounds/.

Every sound is synthesized from noise and tones, so the game ships no
recorded audio. Run from the repository root:

    python3 tools/make_sounds.py

Needs numpy. Output: 16-bit mono WAV, 22050 Hz. The seed is fixed, so the
files only change when this script does.
"""

import os
import wave

import numpy as np

RATE = 22050
OUT = os.path.join(os.path.dirname(__file__), "..", "game", "sounds")
rng = np.random.default_rng(7)


def t(seconds):
    return np.arange(int(seconds * RATE)) / RATE


def noise(seconds):
    return rng.uniform(-1.0, 1.0, int(seconds * RATE))


def lowpass(x, hz):
    """One-pole low-pass filter."""
    a = np.exp(-2.0 * np.pi * hz / RATE)
    y = np.empty_like(x)
    acc = 0.0
    for i, v in enumerate(x):
        acc = (1.0 - a) * v + a * acc
        y[i] = acc
    return y


def highpass(x, hz):
    return x - lowpass(x, hz)


def decay(seconds, rate):
    return np.exp(-t(seconds) * rate)


def attack(seconds, rise):
    return np.minimum(t(seconds) / rise, 1.0)


def sweep(seconds, f0, f1):
    """A sine whose pitch glides from f0 to f1 (exponential)."""
    tt = t(seconds)
    f = f0 * (f1 / f0) ** (tt / seconds)
    return np.sin(2.0 * np.pi * np.cumsum(f) / RATE)


def save(name, x, peak=0.9):
    x = x / max(np.max(np.abs(x)), 1e-6) * peak
    data = (x * 32767).astype("<i2").tobytes()
    with wave.open(os.path.join(OUT, name + ".wav"), "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(RATE)
        w.writeframes(data)


def crack(seconds, rate, hp, lp, body_hz=0.0, body=0.0):
    """A gunshot: a sharp noise crack with an optional low body."""
    x = lowpass(highpass(noise(seconds), hp), lp) * decay(seconds, rate)
    if body:
        x += sweep(seconds, body_hz, body_hz * 0.5) * decay(seconds, rate * 0.7) * body
    return x


def boom(seconds, rate, lp, body_hz, body):
    """An explosion: low rumble with a noisy tail."""
    n = lowpass(lowpass(noise(seconds), lp), lp * 1.5)
    x = n * decay(seconds, rate) * attack(seconds, 0.004)
    x += sweep(seconds, body_hz, body_hz * 0.35) * decay(seconds, rate * 1.6) * body
    # A crackle of debris early on.
    x += highpass(noise(seconds), 2000.0) * decay(seconds, rate * 4.0) * 0.15
    return x


def main():
    os.makedirs(OUT, exist_ok=True)
    # Small arms.
    save("rifle", crack(0.12, 45.0, 900.0, 6000.0), 0.6)
    save("machine_gun", crack(0.14, 35.0, 500.0, 5000.0, 160.0, 0.4), 0.7)
    # Gatling: a short burr of six rounds, played a few times a second.
    burr = np.zeros(int(0.2 * RATE))
    one = crack(0.05, 60.0, 600.0, 7000.0, 220.0, 0.3)
    for k in range(6):
        s = int(k * 0.028 * RATE)
        burr[s:s + len(one)] += one[: len(burr) - s]
    save("gatling", burr, 0.7)
    # Autocannon: a deeper thump.
    save("autocannon", crack(0.3, 16.0, 120.0, 2500.0, 90.0, 1.0), 0.85)
    # Mortar: a hollow launch.
    save("mortar", crack(0.45, 10.0, 60.0, 900.0, 70.0, 1.2), 0.85)
    # Heavy cannon and heavy walker lance: a big, low boom.
    save("cannon", crack(0.7, 7.0, 40.0, 1200.0, 55.0, 1.4), 0.95)
    # Flamethrower: a roar with a soft attack.
    roar = lowpass(noise(0.5), 700.0) + lowpass(highpass(noise(0.5), 1500.0), 4000.0) * 0.25
    save("flame", roar * attack(0.5, 0.06) * decay(0.5, 4.0), 0.6)
    # Burning: quiet crackle.
    clicks = (rng.uniform(0, 1, int(0.6 * RATE)) > 0.996) * rng.uniform(-1, 1, int(0.6 * RATE))
    crackle = lowpass(clicks, 3000.0) * 4.0 + lowpass(noise(0.6), 300.0) * 0.3
    save("burn", crackle * attack(0.6, 0.1) * decay(0.6, 3.0), 0.4)
    # Energy weapons.
    zap = sweep(0.3, 2400.0, 500.0) + 0.4 * sweep(0.3, 3600.0, 750.0)
    save("laser", zap * decay(0.3, 10.0) * attack(0.3, 0.003), 0.5)
    hum = sweep(0.6, 220.0, 70.0) + 0.5 * sweep(0.6, 440.0, 140.0) + lowpass(noise(0.6), 900.0) * 0.4
    save("energy", hum * decay(0.6, 5.0) * attack(0.6, 0.01), 0.8)
    clicks = (rng.uniform(0, 1, int(0.25 * RATE)) > 0.97) * rng.uniform(-1, 1, int(0.25 * RATE))
    save("arc", (highpass(clicks, 800.0) + sweep(0.25, 120.0, 100.0) * 0.2) * decay(0.25, 10.0), 0.55)
    # Explosions.
    save("explosion_small", boom(0.8, 7.0, 900.0, 80.0, 0.8), 0.85)
    save("explosion_large", boom(1.8, 2.6, 500.0, 55.0, 1.0), 1.0)


if __name__ == "__main__":
    main()
