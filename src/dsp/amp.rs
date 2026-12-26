//! What the pickups are plugged into: a valve preamp with bass and treble
//! controls, the Clav's four filter rockers, and the speakers.

use super::Glide;
use ichos::dsp::{EqBand, EqShape, Oversampler, Phase};
use std::f32::consts::TAU;

/// Fast tanh, accurate to about 2e-4 and exactly ±1 beyond ±4.97.
#[inline]
pub fn tanh_fast(x: f32) -> f32 {
    let x = x.clamp(-4.97, 4.97);
    let x2 = x * x;
    let n = x * (135_135.0 + x2 * (17_325.0 + x2 * (378.0 + x2)));
    let d = 135_135.0 + x2 * (62_370.0 + x2 * (3_150.0 + x2 * 28.0));
    (n / d).clamp(-1.0, 1.0)
}

/// A valve stage: the positive swing clips at 1, the negative at 0.75, with
/// unit slope through zero.
#[inline]
fn valve(u: f32) -> f32 {
    if u >= 0.0 {
        tanh_fast(u)
    } else {
        0.75 * tanh_fast(u / 0.75)
    }
}

/// Signal level the valve sees at no drive: low enough to stay clean.
const HEADROOM: f32 = 0.3;

/// Bass and treble shelves into a valve that can be pushed into overdrive.
/// The curve runs at 4× the sample rate, so its harmonics don't fold back.
#[derive(Debug, Clone)]
pub struct Preamp {
    sample_rate: f32,
    bass: EqBand,
    treble: EqBand,
    tone: (f32, f32),
    drive: Glide,
    os: Oversampler,
    dc: (f32, f32),
    dc_coef: f32,
}

impl Preamp {
    pub fn new(sample_rate: f32) -> Self {
        let mut drive = Glide::default();
        drive.set_time(0.03, sample_rate);
        Self {
            sample_rate,
            bass: EqBand::new(),
            treble: EqBand::new(),
            tone: (0.0, 0.0),
            drive,
            os: Oversampler::new(4, 4, Phase::Minimum),
            dc: (0.0, 0.0),
            dc_coef: (-TAU * 8.0 / sample_rate).exp(),
        }
    }

    /// Bass and treble, dB.
    pub fn set_tone(&mut self, bass: f32, treble: f32) {
        // redesign the filters only for a change worth hearing
        if (bass - self.tone.0).abs() + (treble - self.tone.1).abs() > 0.02 {
            let sr = f64::from(self.sample_rate);
            self.tone = (bass, treble);
            self.bass.set(EqShape::LowShelf, 160.0, 0.6, bass, sr);
            self.treble
                .set(EqShape::HighShelf, 2_400.0, 0.6, treble, sr);
        }
    }

    pub fn reset(&mut self, drive: f32) {
        self.bass.reset();
        self.treble.reset();
        self.os.reset();
        self.dc = (0.0, 0.0);
        self.drive.value = drive;
    }

    /// One sample, with `drive` in 0..=1.
    #[inline]
    pub fn process(&mut self, x: f32, drive: f32) -> f32 {
        let x = self.treble.process(self.bass.process(x));
        let d = self.drive.next(drive);
        // up to +34 dB into the valve, most of it given back afterwards
        let gain = HEADROOM * (1.0 + 49.0 * d * d);
        let makeup = 1.0 / (HEADROOM * (1.0 + 49.0 * d * d).powf(0.62));
        // a hard-driven valve's bias shifts, which keeps the growl lopsided
        let bias = 0.12 + 0.05 * d;
        let rest = valve(bias);
        let y = self.os.process(x * gain, |v| valve(v + bias) - rest) * makeup;
        let out = y - self.dc.0 + self.dc_coef * self.dc.1;
        self.dc = (y, out);
        out
    }
}

/// The Clav's filter rockers. Each lets one band of the pickups through; all
/// four down is the full sound, and so is none (the real one falls silent).
#[derive(Debug, Clone)]
pub struct Rockers {
    coefs: [f32; 3],
    low: [f32; 3],
    gains: [Glide; 4],
}

impl Rockers {
    pub fn new(sample_rate: f32) -> Self {
        let mut gain = Glide {
            value: 1.0,
            ..Glide::default()
        };
        gain.set_time(0.01, sample_rate);
        Self {
            coefs: [420.0, 1_100.0, 2_800.0].map(|hz| 1.0 - (-TAU * hz / sample_rate).exp()),
            low: [0.0; 3],
            gains: [gain; 4],
        }
    }

    /// `on`: soft, medium, treble, brilliant.
    #[inline]
    pub fn process(&mut self, x: f32, on: [bool; 4]) -> f32 {
        let mut below = 0.0;
        let mut out = 0.0;
        let any = on.iter().any(|o| *o);
        for i in 0..4 {
            let upto = if i < 3 {
                self.low[i] += (x - self.low[i]) * self.coefs[i];
                self.low[i]
            } else {
                x
            };
            // a band switched out still leaks a little
            let target = match (any, on[i]) {
                (false, _) => 1.0,
                (_, true) => 1.0 + 0.35 * f32::from(on.iter().filter(|o| !**o).count() as u8) / 3.0,
                _ => 0.1,
            };
            out += (upto - below) * self.gains[i].next(target);
            below = upto;
        }
        out
    }
}

/// Where the sound comes out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Speaker {
    /// Straight from the preamp.
    #[default]
    Direct,
    /// The small speakers in the lid of a school piano.
    Console,
    /// A clean open-backed 2×12 guitar combo.
    Combo,
    /// The 4×12 cabinet a stage piano stands on.
    Suitcase,
}

impl Speaker {
    pub const ALL: [Self; 4] = [Self::Direct, Self::Console, Self::Combo, Self::Suitcase];
}

/// A speaker's response, as filters.
#[derive(Debug, Clone)]
pub struct Cabinet {
    bands: [EqBand; 6],
    count: usize,
    gain: f32,
    speaker: Speaker,
    sample_rate: f32,
}

impl Cabinet {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            bands: std::array::from_fn(|_| EqBand::new()),
            count: 0,
            gain: 1.0,
            speaker: Speaker::Direct,
            sample_rate,
        }
    }

    pub fn speaker(&self) -> Speaker {
        self.speaker
    }

    pub fn set(&mut self, speaker: Speaker) {
        use EqShape::{Bell, HighPass, LowPass};
        self.speaker = speaker;
        let (gain, bands): (f32, &[(EqShape, f32, f32, f32)]) = match speaker {
            Speaker::Direct => (1.0, &[]),
            Speaker::Console => (
                1.0,
                &[
                    (HighPass, 150.0, 0.9, 0.0),
                    (Bell, 420.0, 1.0, 3.0),
                    (Bell, 1_100.0, 1.4, -2.5),
                    (Bell, 2_500.0, 1.3, 4.5),
                    (LowPass, 5_600.0, 0.8, 0.0),
                    (LowPass, 7_500.0, 0.6, 0.0),
                ],
            ),
            Speaker::Combo => (
                0.95,
                &[
                    (HighPass, 78.0, 1.0, 0.0),
                    (Bell, 140.0, 1.0, 2.0),
                    (Bell, 480.0, 0.8, -3.5),
                    (Bell, 2_700.0, 1.0, 5.0),
                    (LowPass, 5_800.0, 0.9, 0.0),
                    (LowPass, 7_000.0, 0.6, 0.0),
                ],
            ),
            Speaker::Suitcase => (
                0.95,
                &[
                    (HighPass, 48.0, 0.9, 0.0),
                    (Bell, 105.0, 0.9, 3.0),
                    (Bell, 650.0, 0.8, -2.0),
                    (Bell, 1_900.0, 0.9, 2.0),
                    (LowPass, 4_600.0, 0.7, 0.0),
                    (LowPass, 8_500.0, 0.6, 0.0),
                ],
            ),
        };
        self.gain = gain;
        self.count = bands.len();
        for (band, (shape, hz, q, db)) in self.bands.iter_mut().zip(bands) {
            band.reset();
            band.set(*shape, *hz, *q, *db, f64::from(self.sample_rate));
        }
    }

    pub fn reset(&mut self) {
        self.bands.iter_mut().for_each(EqBand::reset);
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        self.bands[..self.count]
            .iter_mut()
            .fold(x, |x, band| band.process(x))
            * self.gain
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_rockers_down_is_the_whole_sound() {
        let mut r = Rockers::new(48_000.0);
        for i in 0..4_800 {
            let x = (i as f32 * 0.21).sin();
            assert!((r.process(x, [true; 4]) - x).abs() < 1e-5);
        }
    }

    #[test]
    fn the_preamp_is_clean_when_clean_and_level_when_driven() {
        let peak = |drive: f32| {
            let mut p = Preamp::new(48_000.0);
            p.reset(drive);
            (0..48_000)
                .map(|i| p.process(0.4 * (i as f32 * TAU * 300.0 / 48_000.0).sin(), drive))
                .skip(24_000)
                .fold(0.0f32, |m, y| m.max(y.abs()))
        };
        assert!((peak(0.0) - 0.4).abs() < 0.03, "{}", peak(0.0));
        assert!(peak(1.0) > 0.2 && peak(1.0) < 1.0, "{}", peak(1.0));
    }
}
