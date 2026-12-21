"""Offline instrument voices and stereo sends. Times in seconds, pitches in MIDI."""
from pathlib import Path
import numpy as np
from scipy import signal

OUT = Path(__file__).resolve().parents[2] / "public/sounds/friendo"
SR = 44100
TAU = np.pi * 2
sin, exp = np.sin, np.exp


def hz(note):
    return 440 * 2 ** ((note - 69) / 12)


def clock(duration):
    return np.arange(round(SR * duration)) / SR


def gate(t, attack, release):
    return sin(np.minimum(1, t / attack) * np.pi / 2) ** 2 * sin(
        np.minimum(1, (t[-1] - t) / release) * np.pi / 2) ** 2


def band(x, lo, hi):
    return signal.sosfilt(signal.butter(2, [lo, hi], fs=SR, btype="bandpass", output="sos"), x)


def breath(rng, t, lo, hi):
    x = band(rng.standard_normal(len(t)), lo, hi)
    return x / (np.std(x) + 1e-8)


def voice(kind, note, length, rng):
    t = clock(length)
    f = hz(note)
    p = TAU * f * t
    # Small pitch drift is independent for each attack.
    p += .13 * sin(TAU * rng.uniform(.42, .84) * t)
    if kind == "pad":
        phase = rng.uniform(0, TAU)
        x = .49 * sin(p + phase) + .28 * sin(p * .996 + phase + 1.5) + .28 * sin(p * 1.003 - phase)
        x += (.16 + .095 * sin(1.8*t+phase)) * sin(2*p) + .085*sin(3.002*p+phase)
        return x * gate(t, .48, min(1.2, length*.34))
    if kind == "bow":
        p += .19 * sin(31*t) * np.minimum(1, t*2)
        x = sin(p) + .33*sin(2*p+.3) + .19*sin(3*p) + .09*sin(4*p)
        return (x + .026*breath(rng, t, 1100, 3300)) * gate(t, .29, .48)
    if kind == "bass":
        p += .31 * (1-exp(-55*t))
        x = sin(p) + .36*sin(2*p)*exp(-1.4*t) + .26*sin(3*p)*exp(-5*t)
        return np.tanh(1.22*x) * gate(t, .012, .115) * exp(-.47*t)
    if kind == "flute":
        p += .18*sin(t*30)*np.minimum(1, t*1.7) + .72*exp(-t*20)
        x = sin(p + .21*sin(p)) + .14*sin(3*p)
        return (x + .058*breath(rng,t,950,4100)) * gate(t,.105,.21) * (.91+.09*sin(29*t))
    if kind == "chip":
        x = sum(sin(k*p) / k for k in (1, 3, 5, 7) if f*k < 15500)
        return x * (.43+.57*exp(-12*t)) * gate(t,.004,.055)
    if kind == "reactor":
        # Two detuned stacks whose upper partials close first, like a filter shutting.
        x = sum(sin(k*p*d + k) / k * exp(-(1.1+.8*k)*t)
                for d in (.9965, 1.0035) for k in range(1, 10) if f*k < 9500)
        return np.tanh(.95*x) * gate(t,.003,.09)
    if kind == "tine":
        x = sin(p + (.09 + .82*exp(-t*13))*sin(2.001*p)) + .09*sin(4.01*p)*exp(-9*t)
        x += .24*sin(p*1.003+.6)
        return np.tanh(x) * (.86+.14*sin(t*24)) * exp(-1.15*t) * gate(t,.007,.14)
    # (frequency ratio, amplitude, damping per second) of the vibrating modes.
    modes = {
        "porcelain": [(1,1,2.8),(2.71,.37,7),(4.14,.22,13),(6.2,.12,19)],
        "wood": [(1,1,6),(2.924,.42,18),(4.7,.32,29),(7.48,.19,55)],
        "glass": [(1,1,1.55),(1.004,.16,1.3),(2.01,.21,4),(3.97,.19,7),(5.44,.1,10)],
        "felt": [(1,1,1.16),(2.0005,.47,1.85),(3.002,.22,3),(4.004,.12,5),(6.02,.05,8)],
        "nylon": [(1,1,2.25),(2,.54,3.2),(3.0008,.32,5),(5.002,.16,7),(7,.11,12)],
        "steel": [(1,1,1.65),(2,.21,2.8),(3,.29,2.7),(5,.18,4.8),(6.014,.12,6)],
    }[kind]
    x = sum(amp * sin(r*p + .12*r) * exp(-d*t) for r,amp,d in modes if f*r < 16500)
    if kind in ("nylon", "steel", "felt"):
        x += .27*sin(p*.998)*exp(-1.85*t)
    x += .082 * breath(rng,t,650,5100) * exp(-88*t)
    return x * gate(t, .006 if kind == "felt" else .0018, .13)


class Room:
    def __init__(self, duration, seed, loop=False):
        self.rng = np.random.default_rng(seed)
        self.dry = np.zeros((round(duration * SR), 2), dtype=np.float32)
        self.send = np.zeros_like(self.dry)
        self.loop = loop

    def add(self, start, wave, level, pan=0, wet=.25):
        """Wrap the ends of sustained notes into the next downbeat."""
        n = len(self.dry)
        i = round(start * SR)
        if self.loop:
            i %= n
        if i >= n:
            return
        pan = np.clip(pan, -1, 1)
        stereo = (wave[:, None] * level * np.sqrt([1-pan, 1+pan])).astype(np.float32)
        m = min(n-i, len(wave))
        self.dry[i:i+m] += stereo[:m]
        self.send[i:i+m] += wet*stereo[:m]
        if self.loop and m < len(wave):
            self.dry[:len(wave)-m] += stereo[m:]
            self.send[:len(wave)-m] += wet*stereo[m:]

    def play(self, kind, pitch, start, length, level, pan=0, wet=.25):
        self.add(start, voice(kind, pitch, length, self.rng), level, pan, wet)

    def mix(self, tail, echo=0):
        n = len(self.dry)
        out = self.dry.copy()
        t = clock(tail)
        for side in range(2):
            send = self.send[:,side] * .68 + self.send[:,1-side] * .32
            ir = breath(self.rng,t,330,5850) * gate(t,.027,.035) * exp(-6*t/tail)
            ir /= np.linalg.norm(ir)
            for delay, gain in [(13,.28),(31,.21),(49,.16),(77,.12)]:
                ir[round(SR*.001*(delay+4*side))] += gain
            y = signal.oaconvolve(send, ir.astype(np.float32))
            out[:,side] += y[:n]
            if self.loop:
                out[:len(y)-n,side] += y[n:]
                if echo:
                    for mul, gain in [(1,.59),(2,.3),(3,.16)]:
                        out[:,side] += gain * np.roll(send,round((mul+.025*side)*echo*SR))
        return out
