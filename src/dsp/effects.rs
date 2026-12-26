//! The effects electric pianos are played through that Ichos doesn't already
//! have as a block: a wah that follows your touch, and the tremolo.

use super::Glide;
use ichos::dsp::{FilterMode, Svf};
use std::f32::consts::TAU;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WahMode {
    #[default]
    Off,
    /// Opens with how hard you play.
    Touch,
    /// Follows the mod wheel.
    Wheel,
}

impl WahMode {
    pub const ALL: [Self; 3] = [Self::Off, Self::Touch, Self::Wheel];
}

/// A resonant band-pass swept between 350 Hz and 2.6 kHz.
#[derive(Debug, Clone)]
pub struct Wah {
    sample_rate: f32,
    band: Svf,
    low: Svf,
    envelope: f32,
    attack: f32,
    fall: f32,
    /// Sweep position 0..=1, and how much of the wah is heard.
    sweep: Glide,
    mix: Glide,
    count: u32,
}

impl Wah {
    pub fn new(sample_rate: f32) -> Self {
        let coef = |s: f32| 1.0 - (-1.0 / (s * sample_rate)).exp();
        let mut w = Self {
            sample_rate,
            band: Svf::new(FilterMode::BandPass),
            low: Svf::new(FilterMode::LowPass),
            envelope: 0.0,
            attack: coef(0.004),
            fall: coef(0.16),
            sweep: Glide::default(),
            mix: Glide::default(),
            count: 0,
        };
        w.sweep.set_time(0.006, sample_rate);
        w.mix.set_time(0.02, sample_rate);
        w
    }

    pub fn reset(&mut self) {
        self.band.reset();
        self.low.reset();
        self.envelope = 0.0;
        self.count = 0;
    }

    /// Where the sweep is, 0..=1.
    pub fn position(&self) -> f32 {
        self.sweep.value
    }

    #[inline]
    pub fn process(&mut self, x: f32, mode: WahMode, amount: f32, wheel: f32) -> f32 {
        let level = x.abs();
        let coef = if level > self.envelope {
            self.attack
        } else {
            self.fall
        };
        self.envelope += (level - self.envelope) * coef;
        let mix = self.mix.next(if mode == WahMode::Off { 0.0 } else { 1.0 });
        if mix < 1e-4 {
            return x;
        }
        let target = match mode {
            WahMode::Wheel => wheel,
            _ => {
                let e = self.envelope * (0.8 + 7.0 * amount * amount);
                e / (0.35 + e)
            }
        };
        let sweep = self.sweep.next(target);
        if self.count == 0 {
            let hz = 350.0 * 7.5f32.powf(sweep);
            let q = 2.2 + 2.2 * amount;
            self.band.set(hz, q, f64::from(self.sample_rate));
            self.low.set(hz, q, f64::from(self.sample_rate));
        }
        self.count = (self.count + 1) % 8;
        // some low-pass in with the band-pass keeps the body of the note
        let wet = 1.1 * self.band.process(x) + 0.45 * self.low.process(x);
        x + (wet - x) * mix
    }
}

/// Tremolo: one side of a stereo pair pulses against the other, or both
/// together.
#[derive(Debug, Clone, Default)]
pub struct Tremolo {
    phase: f32,
    depth: Glide,
    /// 0 both sides together, 1 against each other.
    spread: Glide,
    sample_rate: f32,
}

impl Tremolo {
    pub fn new(sample_rate: f32) -> Self {
        let mut t = Self {
            sample_rate,
            ..Self::default()
        };
        t.depth.set_time(0.03, sample_rate);
        t.spread.set_time(0.03, sample_rate);
        t
    }

    pub fn reset(&mut self) {
        self.phase = 0.0;
    }

    /// Gains for the left and right sides.
    #[inline]
    pub fn next(&mut self, rate: f32, depth: f32, stereo: bool) -> (f32, f32) {
        self.phase += rate / self.sample_rate;
        self.phase -= self.phase.floor();
        let depth = self.depth.next(depth);
        let spread = self.spread.next(if stereo { 1.0 } else { 0.0 });
        if depth < 1e-4 {
            return (1.0, 1.0);
        }
        let s = (TAU * self.phase).sin();
        // the stage piano's lamps switch over quickly and linger at the
        // ends; the school piano's single one swells smoothly
        let square = super::amp::tanh_fast(2.0 * s) / 0.964;
        let (l, r) = (s + (square - s) * spread, s + (-square - s) * spread);
        let gain = |v: f32| 1.0 - depth * (0.5 - 0.5 * v);
        // give back some of the level the pulsing takes away
        let lift = 1.0 + 0.3 * depth;
        (gain(l) * lift, gain(r) * lift)
    }
}
