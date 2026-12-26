//! One key of the Tine or Reed piano: a hammer striking a clamped steel bar
//! that vibrates in front of a pickup.
//!
//! The bar is a bank of its vibration modes ([`super::beam`]). The hammer is
//! a mass behind a rubber or felt tip whose stiffness rises as it's squashed,
//! stepped sample by sample against the moving bar, so harder blows are
//! shorter and brighter and a key struck again while it rings adds to the
//! motion already there. Lengths are in mm, masses in g, times in s.

use super::beam::{BASIS, Bar, MODES};
use super::{Ramp, Rng};
use std::f32::consts::{PI, TAU};

/// The bar's modes, the tone bar's, and padding to a round number of lanes.
const LANES: usize = 8;
/// Lane of the tone bar.
const TONE_BAR: usize = MODES;

/// Which instrument's pickup and proportions a key has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Tine,
    Reed,
}

/// What doesn't change about a key.
#[derive(Debug, Clone, Copy)]
struct Spec {
    kind: Kind,
    f0: f32,
    bar: Bar,
    /// Mass of the bar, g.
    mass: f32,
    /// Mass the hammer strikes with, g: light enough against the bar to
    /// bounce clear before the bar swings back and is robbed of its motion.
    hammer: f32,
    /// How long a middling blow with a middling tip touches the bar, s.
    contact: f32,
    /// Time each lane takes to fall 60 dB, s.
    t60: [f32; LANES],
    /// This key's own quirks, -1..=1: tuning, pickup, loudness.
    quirks: [f32; 3],
}

/// Settings every key shares, read once per block.
#[derive(Debug, Clone, Copy)]
pub struct BarSettings {
    /// Hammer tip, 0 soft to 1 hard.
    pub hardness: f32,
    /// The bare bar's mode shapes where the hammer lands.
    pub strike: [f32; BASIS],
    /// Scales every decay time.
    pub decay: f32,
    /// Time a damped key takes to fall 60 dB, s.
    pub damper: f32,
    /// Overall pitch, as a ratio.
    pub pitch: f32,
    /// How far each key strays from perfect adjustment, 0..=1.
    pub wear: f32,
}

/// The pickup over one stretch of samples, moving evenly between two states.
#[derive(Debug, Clone, Copy)]
pub struct Pickup {
    /// Rest position of the bar relative to the pickup, mm.
    pub offset: Ramp,
    /// Reach of the pickup's field, or the gap to its plate, mm.
    pub reach: Ramp,
}

#[derive(Debug, Clone, Copy, Default)]
struct Hammer {
    x: f32,
    v: f32,
    stiffness: f32,
    active: bool,
    touched: bool,
}

#[derive(Debug, Clone)]
pub struct BarVoice {
    spec: Spec,
    /// Displacement and velocity/frequency of each mode.
    x: [f32; LANES],
    u: [f32; LANES],
    /// One sample's rotation, decay included.
    cos: [f32; LANES],
    sin: [f32; LANES],
    omega: [f32; LANES],
    /// Mode shapes at the tip and where the hammer hits.
    tip: [f32; LANES],
    strike: [f32; LANES],
    /// Velocity (over frequency) each mode gains per unit of force and sample.
    push: [f32; LANES],
    hammer: Hammer,
    active: bool,
    /// How firmly the damper rests on the bar, 0..=1.
    damp: f32,
    pitch: f32,
    decay: f32,
    damper: f32,
    /// This key's error in the pickup's position, in reaches, and its loudness.
    offset: f32,
    gain: f32,
    /// Largest tip displacement in the last stretch, mm.
    swing: f32,
}

impl BarVoice {
    pub fn new(kind: Kind, key: u8) -> Self {
        let f0 = super::key_hz(key);
        // 0 at A0, 1 at C8
        let t = (f32::from(key) - 21.0) / 87.0;
        let mut rng = Rng::new(0x9E37 * (u32::from(key) + 1) + kind as u32 * 77);
        let quirks = std::array::from_fn(|_| rng.bipolar());
        let spec = match kind {
            Kind::Tine => {
                // steel rod 1.9 mm thick, cut to length for the pitch; the
                // spring matters more on the short ones
                let load = 0.30 + 0.35 * t;
                let bar = Bar::new(f64::from(load), 0.84 - 0.06 * f64::from(t));
                let length = (1.343e6 / f0 / (1.0 + 2.6 * load)).sqrt();
                let ring = 9.0 * (440.0 / f0).powf(0.48);
                let bell = 0.75 * (440.0 / f0).powf(0.35);
                let mut t60 = [1.0; LANES];
                t60[0] = ring;
                t60[1] = bell;
                t60[2] = bell * 0.38;
                t60[3] = bell * 0.18;
                t60[TONE_BAR] = ring * 0.16;
                let mass = 0.0223 * length;
                Spec {
                    kind,
                    f0,
                    bar,
                    mass,
                    hammer: 0.55 * mass,
                    contact: 0.52e-3 * (261.6 / f0).powf(0.55),
                    t60,
                    quirks,
                }
            }
            Kind::Reed => {
                // a flat spring-steel tongue with solder at its tip, more on
                // the low ones
                let load = 0.20 - 0.14 * t;
                let bar = Bar::new(f64::from(load), 0.93);
                let length = (0.57e6 / f0 / (1.0 + 3.4 * load)).sqrt();
                let ring = 3.4 * (440.0 / f0).powf(0.42);
                let buzz = 0.32 * (440.0 / f0).powf(0.3);
                let mut t60 = [1.0; LANES];
                t60[0] = ring;
                t60[1] = buzz;
                t60[2] = buzz * 0.4;
                t60[3] = buzz * 0.2;
                let mass = 0.0165 * length;
                Spec {
                    kind,
                    f0,
                    bar,
                    mass,
                    hammer: 0.55 * mass,
                    contact: 0.85e-3 * (261.6 / f0).powf(0.6),
                    t60,
                    quirks,
                }
            }
        };
        Self {
            spec,
            x: [0.0; LANES],
            u: [0.0; LANES],
            cos: [0.0; LANES],
            sin: [0.0; LANES],
            omega: [0.0; LANES],
            tip: [0.0; LANES],
            strike: [0.0; LANES],
            push: [0.0; LANES],
            hammer: Hammer::default(),
            active: false,
            damp: 0.0,
            pitch: 1.0,
            decay: 1.0,
            damper: 0.2,
            offset: 0.0,
            gain: 1.0,
            swing: 0.0,
        }
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Largest tip displacement lately, mm.
    pub fn swing(&self) -> f32 {
        self.swing
    }

    pub fn reset(&mut self) {
        self.x = [0.0; LANES];
        self.u = [0.0; LANES];
        self.hammer.active = false;
        self.active = false;
        self.swing = 0.0;
    }

    /// Strikes the key with the hammer moving at `speed` mm/s.
    pub fn strike(&mut self, speed: f32, s: &BarSettings, sample_rate: f32) {
        let spec = self.spec;
        let [tune, pickup, level] = spec.quirks.map(|q| q * s.wear);
        self.offset = pickup
            * match spec.kind {
                Kind::Tine => 0.25,
                Kind::Reed => 0.16,
            };
        self.gain = 10f32.powf(2.5 * level / 20.0);
        self.pitch = s.pitch * 2f32.powf(9.0 * tune / 1200.0);
        self.decay = s.decay;
        self.damper = s.damper;
        self.damp = 0.0;

        let at_strike = spec.bar.shapes(&s.strike);
        let at_tip = spec.bar.shapes(&TIP);
        self.strike[..MODES].copy_from_slice(&at_strike);
        self.tip[..MODES].copy_from_slice(&at_tip);
        if spec.kind == Kind::Tine {
            // the tone bar, the fork's heavy half: close to the tine's pitch,
            // it takes some of the blow and gives a bloom to the attack
            self.strike[TONE_BAR] = at_strike[0] * 0.5;
            self.tip[TONE_BAR] = at_tip[0] * 0.4;
        }
        self.tune(1.0, sample_rate);

        // tip stiffness giving the wanted contact time against this bar
        let give: f32 = self.strike[..MODES].iter().map(|p| p * p).sum::<f32>() / spec.mass;
        let reduced = 1.0 / (1.0 / spec.hammer + give);
        let contact = spec.contact * 2f32.powf(1.3 - 2.6 * s.hardness);
        let squash = 1_000.0 * contact * 0.5;
        self.hammer = Hammer {
            x: self.strike_position().min(0.0) - 0.05,
            v: speed,
            stiffness: reduced * (PI / contact).powi(2) / squash.powf(1.5),
            active: true,
            touched: false,
        };
        self.active = true;
    }

    /// Sets how firmly the damper rests on the bar, 0 (lifted) to 1.
    pub fn set_damp(&mut self, damp: f32, bend: f32, sample_rate: f32) {
        if damp != self.damp {
            self.damp = damp;
            self.tune(bend, sample_rate);
        }
    }

    /// Works out each mode's rotation at pitch bend `bend` (a ratio).
    pub fn tune(&mut self, bend: f32, sample_rate: f32) {
        let spec = &self.spec;
        for i in 0..LANES {
            let ratio = match i {
                0..MODES => spec.bar.ratios[i],
                TONE_BAR => 1.0 + 0.45 / spec.f0,
                _ => 0.0,
            };
            let w = TAU * spec.f0 * self.pitch * bend * ratio;
            // leave out what the sample rate can't carry
            if ratio == 0.0 || w > 0.8 * PI * sample_rate || w > TAU * 19_000.0 {
                self.cos[i] = 0.0;
                self.sin[i] = 0.0;
                self.push[i] = 0.0;
                self.omega[i] = 1.0;
                continue;
            }
            // felt soaks up the fast modes sooner
            let free = 6.91 / (spec.t60[i] * self.decay);
            let felt = self.damp * 6.91 / self.damper * (1.0 + 0.25 * (ratio - 1.0));
            let r = (-(free + felt) / sample_rate).exp();
            let (sin, cos) = (w / sample_rate).sin_cos();
            self.cos[i] = r * cos;
            self.sin[i] = r * sin;
            self.omega[i] = w;
            self.push[i] = self.strike[i] / (spec.mass * w * sample_rate);
        }
    }

    fn strike_position(&self) -> f32 {
        self.x.iter().zip(&self.strike).map(|(x, s)| x * s).sum()
    }

    /// Adds the pickup's output to `out`.
    pub fn render(&mut self, mut pickup: Pickup, out: &mut [f32], sample_rate: f32) {
        let dt = 1.0 / sample_rate;
        let speed: [f32; LANES] = std::array::from_fn(|i| self.tip[i] * self.omega[i]);
        let mut swing = 0.0f32;
        for o in out.iter_mut() {
            if self.hammer.active {
                self.step_hammer(dt);
            }
            let (mut y, mut v) = (0.0, 0.0);
            for i in 0..LANES {
                let (x, u) = (self.x[i], self.u[i]);
                let nx = self.cos[i] * x + self.sin[i] * u;
                let nu = self.cos[i] * u - self.sin[i] * x;
                self.x[i] = nx;
                self.u[i] = nu;
                y += self.tip[i] * nx;
                v += speed[i] * nu;
            }
            swing = swing.max(y.abs());
            let a = (y + pickup.offset.step()) / pickup.reach.step() + self.offset;
            let sensed = match self.spec.kind {
                Kind::Tine => tine_pickup(a),
                Kind::Reed => reed_pickup(a),
            };
            *o += sensed * v * self.gain;
        }
        self.swing = swing;
        if !self.hammer.active {
            let energy: f32 = (0..LANES)
                .map(|i| speed[i] * speed[i] * (self.x[i] * self.x[i] + self.u[i] * self.u[i]))
                .sum();
            // a hundred-odd dB below a firm note
            if energy < 1e-3 {
                self.reset();
            }
        }
    }

    #[inline]
    fn step_hammer(&mut self, dt: f32) {
        let h = &mut self.hammer;
        let y: f32 = self.x.iter().zip(&self.strike).map(|(x, s)| x * s).sum();
        let squash = h.x - y;
        if squash > 0.0 {
            h.touched = true;
            let force = h.stiffness * squash * squash * squash.sqrt();
            h.v -= force / self.spec.hammer * dt;
            for i in 0..LANES {
                self.u[i] += force * self.push[i];
            }
        } else if h.touched {
            // the action catches the hammer after one bounce
            h.active = false;
        }
        h.x += h.v * dt;
    }
}

/// The bare bar's mode shapes at the tip.
const TIP: [f32; BASIS] = [2.0, -2.0, 2.0, -2.0, 2.0, -2.0];

/// How fast the flux through a magnetic pickup changes as a steel tip passes
/// its pole, against position in units of the field's reach. The field is a
/// bell, `(1 + a²)^-1.5`: a tip swinging across its flank gives a rounded,
/// lopsided wave, and one swinging right across the pole sounds an octave up.
#[inline]
pub fn tine_pickup(a: f32) -> f32 {
    let q = 1.0 / (1.0 + a * a);
    3.0 * a * q * q * q.sqrt()
}

/// How fast the capacitance between a reed and its pickup plate changes,
/// against position in units of the gap. It rises steeply as the reed nears
/// the plate, then falls as it passes through the slot: a gentle note is
/// nearly pure and a hard one snarls.
#[inline]
pub fn reed_pickup(a: f32) -> f32 {
    let d = 1.0 - a;
    let q = 1.0 / (d * d + 0.12);
    d * q * q.sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsp::beam::basis;

    fn settings() -> BarSettings {
        BarSettings {
            hardness: 0.5,
            strike: basis(0.55).map(|v| v as f32),
            decay: 1.0,
            damper: 0.2,
            pitch: 1.0,
            wear: 0.0,
        }
    }

    fn pickup() -> Pickup {
        Pickup {
            offset: Ramp::fixed(1.0),
            reach: Ramp::fixed(3.0),
        }
    }

    #[test]
    fn the_hammer_bounces_off_and_the_motion_stays_physical() {
        for kind in [Kind::Tine, Kind::Reed] {
            for key in 21..=108 {
                let mut v = BarVoice::new(kind, key);
                let mut s = settings();
                s.hardness = 1.0;
                v.strike(4_000.0, &s, 88_200.0);
                let mut out = [0.0; 8_820];
                v.render(pickup(), &mut out, 88_200.0);
                assert!(!v.hammer.active, "{kind:?} {key} stuck to the bar");
                assert!(
                    v.swing() > 0.0 && v.swing() < 40.0,
                    "{kind:?} {key}: {} mm",
                    v.swing()
                );
                assert!(out.iter().all(|x| x.is_finite()));
            }
        }
    }

    #[test]
    fn a_damped_key_stops() {
        let mut v = BarVoice::new(Kind::Tine, 60);
        v.strike(1_000.0, &settings(), 96_000.0);
        let mut out = vec![0.0; 9_600];
        v.render(pickup(), &mut out, 96_000.0);
        v.set_damp(1.0, 1.0, 96_000.0);
        for _ in 0..10 {
            out.fill(0.0);
            v.render(pickup(), &mut out, 96_000.0);
        }
        assert!(!v.is_active());
    }
}
