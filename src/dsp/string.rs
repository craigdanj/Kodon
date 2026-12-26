//! One key of the Clav: a string struck by a rubber-tipped tangent that
//! presses it against an anvil and holds it there while the key is down.
//!
//! The tangent becomes the string's end, so the note starts because that end
//! moves: it travels a fraction of a millimetre at the speed of the key and
//! stops dead on the anvil. That pulse of motion runs up and down the string
//! in a digital waveguide. Two magnetic pickups listen part of the way
//! along, each deaf to the harmonics with a still point above it. When the
//! key comes up the whole string is freed, and the yarn woven through its far
//! end silences it.

use super::Rng;
use std::f32::consts::{PI, TAU};

/// Settings every string shares, read once per block.
#[derive(Debug, Clone, Copy)]
pub struct StringSettings {
    /// Tangent rubber, 0 worn soft to 1 hard.
    pub hardness: f32,
    /// How far the tangent pushes the string to reach the anvil, mm.
    pub travel: f32,
    pub decay: f32,
    /// Time the yarn takes to silence the string by 60 dB, s.
    pub damper: f32,
    /// Overall pitch, as a ratio.
    pub pitch: f32,
    pub wear: f32,
    /// Where the pickups sit along the string from its bridge, as fractions.
    pub pickups: [f32; 2],
    /// How much of each pickup is heard (negative: wired out of phase).
    pub mix: [f32; 2],
}

/// The end of the string moving: a rounded pulse of velocity.
#[derive(Debug, Clone, Copy, Default)]
struct Pulse {
    t: f32,
    /// Time at speed, and the time the rubber takes to grip and to give.
    hold: f32,
    edge: f32,
    level: f32,
}

impl Pulse {
    #[inline]
    fn next(&mut self, dt: f32) -> f32 {
        let end = self.hold + self.edge;
        if self.t >= end {
            return 0.0;
        }
        let ease = |x: f32| 0.5 - 0.5 * (PI * x.clamp(0.0, 1.0)).cos();
        let v = ease(self.t / self.edge) * ease((end - self.t) / self.edge);
        self.t += dt;
        v * self.level
    }
}

#[derive(Debug, Clone)]
pub struct StringVoice {
    f0: f32,
    quirks: [f32; 3],
    line: Vec<f32>,
    at: usize,
    /// Samples the line itself delays by; the filters make up the rest.
    delay: f32,
    /// Samples a whole round trip takes.
    period: f32,
    /// Loss: a one-pole low-pass with its state, and the gain per trip.
    pole: f32,
    low: f32,
    gain: f32,
    /// Stiffness: two all-passes that hold the low partials back.
    stiff: f32,
    ap: [f32; 2],
    pulse: Pulse,
    pickups: [f32; 2],
    level: f32,
    active: bool,
    released: bool,
    damp: f32,
    pitch: f32,
    decay: f32,
    damper: f32,
    loudness: f32,
}

impl StringVoice {
    /// A string for `key`. Allocates its delay line.
    pub fn new(key: u8, sample_rate: f32) -> Self {
        let f0 = super::key_hz(key);
        let mut rng = Rng::new(0x51F1 * (u32::from(key) + 1));
        // room for a bend of a few semitones down
        let size = (sample_rate / f0 * 1.4) as usize + 16;
        Self {
            f0,
            quirks: std::array::from_fn(|_| rng.bipolar()),
            line: vec![0.0; size.next_power_of_two()],
            at: 0,
            delay: 8.0,
            period: 16.0,
            pole: 0.0,
            low: 0.0,
            gain: 0.0,
            stiff: 0.0,
            ap: [0.0; 2],
            pulse: Pulse::default(),
            pickups: [0.1, 0.25],
            level: 1.0,
            active: false,
            released: false,
            damp: 0.0,
            pitch: 1.0,
            decay: 1.0,
            damper: 0.1,
            loudness: 0.0,
        }
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Output level lately.
    pub fn loudness(&self) -> f32 {
        self.loudness
    }

    pub fn reset(&mut self) {
        self.line.fill(0.0);
        self.low = 0.0;
        self.ap = [0.0; 2];
        self.pulse = Pulse::default();
        self.active = false;
        self.loudness = 0.0;
    }

    /// Presses the key, the tangent meeting the string at `speed` mm/s.
    pub fn strike(&mut self, speed: f32, s: &StringSettings, sample_rate: f32) {
        let [tune, pickup, level] = self.quirks.map(|q| q * s.wear);
        self.pitch = s.pitch * 2f32.powf(9.0 * tune / 1200.0);
        self.level = 10f32.powf(2.5 * level / 20.0);
        self.decay = s.decay;
        self.damper = s.damper;
        self.damp = 0.0;
        self.released = false;
        // the pickups cross the strings at a slant: further along the short ones
        let t = (self.f0 / 43.65).log2() / 5.0;
        self.pickups = s
            .pickups
            .map(|p| (p * (1.0 + 0.55 * t) * (1.0 + 0.08 * pickup)).clamp(0.02, 0.5));
        self.tune(1.0, sample_rate);
        self.pulse = Pulse {
            t: 0.0,
            hold: s.travel / speed,
            // rubber gives over 0.05 to 0.5 ms, less when hit fast
            edge: 5e-4 * 0.1f32.powf(s.hardness) * (1_000.0 / speed).powf(0.25),
            level: speed.powf(1.25) * 0.14,
        };
        self.loudness = 1.0;
        self.active = true;
    }

    /// Lets the key up: the tangent peels off the string with a small kick.
    pub fn release(&mut self) {
        if self.active && !self.released {
            self.released = true;
            self.pulse = Pulse {
                t: 0.0,
                hold: 1.2e-3,
                edge: 6e-4,
                level: -60.0,
            };
        }
    }

    /// Sets how much the yarn damps the string, 0..=1.
    pub fn set_damp(&mut self, damp: f32, bend: f32, sample_rate: f32) {
        if damp != self.damp {
            self.damp = damp;
            self.tune(bend, sample_rate);
        }
    }

    /// Sets the loop for the pitch at `bend` (a ratio).
    pub fn tune(&mut self, bend: f32, sample_rate: f32) {
        let f = self.f0 * self.pitch * bend;
        let w = TAU * f / sample_rate;
        self.period = sample_rate / f;
        // decay times at the fundamental and up at 5 kHz (or above the note)
        let slow = 3.2 * (440.0 / f).powf(0.36) * self.decay;
        let fast = 0.85 * (440.0 / f).powf(0.22) * self.decay;
        let high = (5_000.0f32).max(2.5 * f).min(0.4 * sample_rate);
        let trip = |t60: f32| 10f32.powf(-3.0 / (t60 * f));
        let ratio = (trip(fast) / trip(slow)).powi(2);
        // the one-pole low-pass whose gain at `high` gives that ratio
        let (a, b) = (1.0 - ratio, 1.0 - ratio * (TAU * high / sample_rate).cos());
        self.pole = ((b - (b * b - a * a).max(0.0).sqrt()) / a.max(1e-9)).clamp(0.0, 0.95);
        let damped = 1.0 / (1.0 / slow + self.damp / self.damper);
        let lost =
            (1.0 - self.pole) / (1.0 - 2.0 * self.pole * w.cos() + self.pole * self.pole).sqrt();
        self.gain = (trip(damped) / lost).min(0.999_99);
        self.stiff = -0.42 * (110.0 / f).min(1.0).powf(0.35);
        self.delay = (self.period - pole_delay(self.pole, w) - 2.0 * allpass_delay(self.stiff, w))
            .clamp(2.0, (self.line.len() - 4) as f32);
    }

    /// The line `d` samples ago, between samples.
    #[inline]
    fn tap(&self, d: f32) -> f32 {
        let whole = d as usize;
        let t = d - whole as f32;
        let mask = self.line.len() - 1;
        let i = self.at.wrapping_sub(whole);
        let (a, b) = (self.line[i & mask], self.line[i.wrapping_sub(1) & mask]);
        a + (b - a) * t
    }

    /// Adds the pickups' output to `out`.
    pub fn render(&mut self, s: &StringSettings, out: &mut [f32], sample_rate: f32) {
        let dt = 1.0 / sample_rate;
        let mask = self.line.len() - 1;
        let whole = self.delay as usize;
        // third-order Lagrange weights for the loop's fraction of a sample
        let t = self.delay - whole as f32;
        let weights = [
            -t * (t - 1.0) * (t - 2.0) / 6.0,
            (t + 1.0) * (t - 1.0) * (t - 2.0) / 2.0,
            -(t + 1.0) * t * (t - 2.0) / 2.0,
            (t + 1.0) * t * (t - 1.0) / 6.0,
        ];
        // each pickup hears the wave going out and, inverted, coming back
        let taps = self.pickups.map(|p| {
            let half = 0.5 * self.period;
            [(1.0 - p) * half, (1.0 + p) * half]
        });
        let mut peak = 0.0f32;
        for o in out.iter_mut() {
            self.at = (self.at + 1) & mask;
            let i = self.at.wrapping_sub(whole);
            let mut x = 0.0;
            for (k, w) in weights.iter().enumerate() {
                x += w * self.line[i.wrapping_add(1).wrapping_sub(k) & mask];
            }
            for z in &mut self.ap {
                let y = self.stiff * x + *z;
                *z = x - self.stiff * y;
                x = y;
            }
            self.low = x + (self.low - x) * self.pole;
            self.line[self.at] = self.low * self.gain + self.pulse.next(dt);
            let mut y = 0.0;
            for ([there, back], mix) in taps.iter().zip(s.mix) {
                if mix != 0.0 {
                    y += (self.tap(*there) - self.tap(*back)) * mix;
                }
            }
            peak = peak.max(y.abs());
            *o += y * self.level;
        }
        // hold over at least a period of the lowest note
        self.loudness = peak.max(self.loudness * (1.0 - 25.0 * out.len() as f32 * dt).max(0.0));
        if self.loudness < 0.02 && self.pulse.t >= self.pulse.hold {
            self.reset();
        }
    }
}

/// Phase delay in samples of the loss filter at `w` radians a sample.
fn pole_delay(a: f32, w: f32) -> f32 {
    (a * w.sin()).atan2(1.0 - a * w.cos()) / w
}

/// Phase delay in samples of `(c + 1/z) / (1 + c/z)` at `w` radians a sample.
fn allpass_delay(c: f32, w: f32) -> f32 {
    1.0 + 2.0 * (-c * w.sin()).atan2(1.0 + c * w.cos()) / w
}
