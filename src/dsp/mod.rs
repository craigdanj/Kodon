//! The sound: keys → pickups → preamp → wah → speaker → phaser, chorus,
//! tremolo and room.
//!
//! Every key has its own bar or string that goes on ringing whatever else is
//! played, as in the real instruments, so there's no voice stealing. The
//! mechanics and the pickups, whose curves add harmonics, run at twice the
//! sample rate.

pub mod amp;
pub mod bar;
pub mod beam;
pub mod effects;
pub mod noise;
pub mod string;

use amp::{Cabinet, Preamp, Rockers, Speaker};
use bar::{BarSettings, BarVoice, Kind, Pickup};
use effects::{Tremolo, Wah, WahMode};
use ichos::dsp::{Chorus, Downsampler, Phase, Phaser, Reverb};
use noise::Mechanics;
use std::f32::consts::TAU;
use string::{StringSettings, StringVoice};

/// Lowest and highest MIDI notes that sound (A0 to C8).
pub const LOW_KEY: u8 = 21;
pub const HIGH_KEY: u8 = 108;
const KEYS: usize = (HIGH_KEY - LOW_KEY + 1) as usize;

/// Longest stretch rendered at once, in frames.
const CHUNK: usize = 32;

/// Pitch wheel range, semitones either way.
const BEND_RANGE: f32 = 2.0;
/// How far leaning on a key bends a Clav string, semitones.
const LEAN_RANGE: f32 = 0.5;

/// A note's frequency in equal temperament, Hz.
pub fn key_hz(key: u8) -> f32 {
    440.0 * 2f32.powf((f32::from(key) - 69.0) / 12.0)
}

/// A small, fast xorshift generator. Deterministic, so a render with the
/// same notes is the same every time.
#[derive(Debug, Clone)]
pub struct Rng(u32);

impl Rng {
    pub fn new(seed: u32) -> Self {
        let mut rng = Self(seed.max(1));
        // small seeds start out alike
        for _ in 0..4 {
            rng.next_u32();
        }
        rng
    }
    #[inline]
    pub fn next_u32(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x
    }
    /// Evenly spread over -1..=1.
    #[inline]
    pub fn bipolar(&mut self) -> f32 {
        self.next_u32() as f32 / u32::MAX as f32 * 2.0 - 1.0
    }
}

/// One-pole smoothing towards a target, per sample.
#[derive(Debug, Clone, Copy, Default)]
pub struct Glide {
    pub value: f32,
    coef: f32,
}

impl Glide {
    pub fn set_time(&mut self, seconds: f32, sample_rate: f32) {
        self.coef = 1.0 - (-1.0 / (seconds * sample_rate).max(1.0)).exp();
    }
    #[inline]
    pub fn next(&mut self, target: f32) -> f32 {
        self.value += (target - self.value) * self.coef;
        self.value
    }
}

/// A straight line from one value to another over a stretch of samples.
#[derive(Debug, Clone, Copy)]
pub struct Ramp {
    value: f32,
    step: f32,
}

impl Ramp {
    pub fn new(from: f32, to: f32, samples: usize) -> Self {
        Self {
            value: from,
            step: (to - from) / samples.max(1) as f32,
        }
    }
    pub fn fixed(value: f32) -> Self {
        Self { value, step: 0.0 }
    }
    #[inline]
    pub fn step(&mut self) -> f32 {
        self.value += self.step;
        self.value
    }
}

/// Which instrument plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Model {
    /// Tuning forks before magnetic pickups.
    #[default]
    Tine,
    /// Steel reeds before a charged plate.
    Reed,
    /// Strings hammered against an anvil.
    Clav,
}

impl Model {
    pub const ALL: [Self; 3] = [Self::Tine, Self::Reed, Self::Clav];
}

/// The Clav's pickup switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Pickups {
    Neck,
    Bridge,
    #[default]
    Both,
    /// Both, wired against each other: thin and hollow.
    Opposed,
}

impl Pickups {
    pub const ALL: [Self; 4] = [Self::Neck, Self::Bridge, Self::Both, Self::Opposed];

    /// Bridge and neck levels.
    fn mix(self) -> [f32; 2] {
        match self {
            Self::Neck => [0.0, 1.0],
            Self::Bridge => [1.35, 0.0],
            Self::Both => [0.75, 0.75],
            Self::Opposed => [1.25, -1.25],
        }
    }
}

/// Settings the plugin reads from its parameters once per block. Amounts are
/// 0..=1 unless they say otherwise.
#[derive(Debug, Clone, Copy)]
pub struct Settings {
    pub model: Model,
    /// Hammer tip, soft to hard.
    pub hardness: f32,
    /// Where the blow lands: mellow to all bell.
    pub strike: f32,
    /// The bar's height against the pickup, or the string pickups' position.
    pub voicing: f32,
    /// How far off the pickup sits.
    pub distance: f32,
    /// Scales the ringing time.
    pub decay: f32,
    /// Time a damped note takes to die, s.
    pub damper: f32,
    pub mechanics: f32,
    pub wear: f32,
    /// Heavy to light keyboard; 0.5 is even.
    pub touch: f32,
    /// Overall tuning, cents.
    pub tune: f32,
    pub pickups: Pickups,
    /// Soft, medium, treble, brilliant.
    pub rockers: [bool; 4],
    pub drive: f32,
    /// dB.
    pub bass: f32,
    pub treble: f32,
    pub speaker: Speaker,
    pub wah: WahMode,
    pub wah_amount: f32,
    pub phaser: bool,
    /// Hz.
    pub phaser_rate: f32,
    pub phaser_depth: f32,
    pub chorus: bool,
    pub chorus_rate: f32,
    pub chorus_depth: f32,
    pub tremolo: bool,
    pub tremolo_rate: f32,
    pub tremolo_depth: f32,
    pub tremolo_stereo: bool,
    pub reverb: f32,
    /// Output gain (linear).
    pub volume: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            model: Model::Tine,
            hardness: 0.5,
            strike: 0.5,
            voicing: 0.5,
            distance: 0.4,
            decay: 1.0,
            damper: 0.2,
            mechanics: 0.3,
            wear: 0.3,
            touch: 0.5,
            tune: 0.0,
            pickups: Pickups::Both,
            rockers: [true; 4],
            drive: 0.1,
            bass: 0.0,
            treble: 0.0,
            speaker: Speaker::Direct,
            wah: WahMode::Off,
            wah_amount: 0.5,
            phaser: false,
            phaser_rate: 0.4,
            phaser_depth: 0.6,
            chorus: false,
            chorus_rate: 0.6,
            chorus_depth: 0.4,
            tremolo: false,
            tremolo_rate: 5.0,
            tremolo_depth: 0.5,
            tremolo_stereo: true,
            reverb: 0.0,
            volume: 0.5,
        }
    }
}

/// What the panel shows of the engine.
#[derive(Debug, Clone, Copy, Default)]
pub struct View {
    pub sample_rate: f32,
    /// The key struck last.
    pub key: u8,
    /// How far its bar swings, in reaches of the pickup, or how loud its
    /// string is, 0..=1.
    pub swing: f32,
    /// Tremolo gains.
    pub tremolo: (f32, f32),
    pub wah: f32,
}

#[derive(Debug)]
pub struct Engine {
    sample_rate: f32,
    /// How many times the sample rate the mechanics run at, and that rate.
    factor: usize,
    fast_rate: f32,
    settings: Settings,
    model: Model,
    tines: Vec<BarVoice>,
    reeds: Vec<BarVoice>,
    strings: Vec<StringVoice>,
    held: [bool; 128],
    pedal: f32,
    bend: f32,
    lean: f32,
    /// The pitch ratio the voices were last tuned to.
    tuned: f32,
    offset: f32,
    reach: f32,
    /// The pickups' own roll-off, at the fast rate.
    coil: f32,
    coil_coef: f32,
    bus: [f32; CHUNK * 2],
    down: Downsampler,
    mechanics: Mechanics,
    rockers: Rockers,
    preamp: Preamp,
    wah: Wah,
    cabinet: Cabinet,
    phaser: Phaser,
    chorus: Chorus,
    tremolo: Tremolo,
    reverb: Reverb,
    /// Falls to silence while the instrument or speaker is changed.
    duck: Glide,
    wheel: f32,
    expression: f32,
    volume: Glide,
    noise_level: Glide,
    /// Frames since anything last moved, to let the effects ring out.
    quiet: usize,
    view: View,
}

impl Engine {
    /// Allocates: call off the audio thread.
    pub fn new(sample_rate: f32) -> Self {
        let factor = if sample_rate < 70_000.0 { 2 } else { 1 };
        let fast_rate = sample_rate * factor as f32;
        let keys = LOW_KEY..=HIGH_KEY;
        let mut phaser = Phaser::default();
        let mut chorus = Chorus::default();
        let mut reverb = Reverb::default();
        phaser.prepare(f64::from(sample_rate), 2);
        chorus.prepare(f64::from(sample_rate), 2);
        reverb.prepare(f64::from(sample_rate), 2);
        let _ = phaser.set_stages(4);
        let glide = |seconds| {
            let mut g = Glide::default();
            g.set_time(seconds, sample_rate);
            g
        };
        let mut engine = Self {
            sample_rate,
            factor,
            fast_rate,
            settings: Settings::default(),
            model: Model::Tine,
            tines: keys.clone().map(|k| BarVoice::new(Kind::Tine, k)).collect(),
            reeds: keys.clone().map(|k| BarVoice::new(Kind::Reed, k)).collect(),
            strings: keys.map(|k| StringVoice::new(k, fast_rate)).collect(),
            held: [false; 128],
            pedal: 0.0,
            bend: 0.0,
            lean: 0.0,
            tuned: 1.0,
            offset: 1.0,
            reach: 3.0,
            coil: 0.0,
            coil_coef: 1.0,
            bus: [0.0; CHUNK * 2],
            down: Downsampler::new(factor, 2, Phase::Minimum),
            mechanics: Mechanics::new(sample_rate),
            rockers: Rockers::new(sample_rate),
            preamp: Preamp::new(sample_rate),
            wah: Wah::new(sample_rate),
            cabinet: Cabinet::new(sample_rate),
            phaser,
            chorus,
            tremolo: Tremolo::new(sample_rate),
            reverb,
            duck: glide(0.003),
            wheel: 0.0,
            expression: 1.0,
            volume: glide(0.02),
            noise_level: glide(0.02),
            quiet: usize::MAX,
            view: View {
                sample_rate,
                key: 60,
                tremolo: (1.0, 1.0),
                ..View::default()
            },
        };
        let s = engine.settings;
        engine.apply(&s);
        engine.reset();
        engine
    }

    pub fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    /// Takes new settings; continuous ones glide to them.
    pub fn apply(&mut self, s: &Settings) {
        self.settings = *s;
        self.preamp.set_tone(s.bass, s.treble);
        let on = |on: bool, mix: f32| if on { mix } else { 0.0 };
        let _ = self
            .phaser
            .set(s.phaser_rate, s.phaser_depth, 0.35, on(s.phaser, 0.5));
        let _ = self
            .chorus
            .set(s.chorus_rate, 0.4 + 4.6 * s.chorus_depth, on(s.chorus, 0.5));
        let _ = self.reverb.set(
            1.9,
            0.5 * s.reverb.clamp(0.0, 1.0),
            5_500.0,
            16.0,
            0.75,
            0.3,
        );
    }

    /// Silences everything and jumps to the current settings.
    pub fn reset(&mut self) {
        self.silence();
        self.switch();
        self.held = [false; 128];
        self.pedal = 0.0;
        self.bend = 0.0;
        self.lean = 0.0;
        self.wheel = 0.0;
        self.coil = 0.0;
        self.down.reset();
        self.preamp.reset(self.settings.drive);
        self.wah.reset();
        self.cabinet.reset();
        self.phaser.reset();
        self.chorus.reset();
        self.tremolo.reset();
        self.reverb.reset();
        self.duck.value = 1.0;
        self.volume.value = self.settings.volume;
        self.noise_level.value = self.settings.mechanics;
        (self.offset, self.reach) = self.pickup_place();
        self.quiet = usize::MAX;
    }

    /// Stops every key at once.
    pub fn silence(&mut self) {
        self.tines.iter_mut().for_each(BarVoice::reset);
        self.reeds.iter_mut().for_each(BarVoice::reset);
        self.strings.iter_mut().for_each(StringVoice::reset);
        self.mechanics.reset();
    }

    /// Puts the chosen instrument and speaker in place.
    fn switch(&mut self) {
        if self.model != self.settings.model {
            self.silence();
            self.model = self.settings.model;
            (self.offset, self.reach) = self.pickup_place();
        }
        if self.cabinet.speaker() != self.settings.speaker {
            self.cabinet.set(self.settings.speaker);
        }
    }

    fn index(key: u8) -> Option<usize> {
        (LOW_KEY..=HIGH_KEY)
            .contains(&key)
            .then(|| usize::from(key - LOW_KEY))
    }

    fn bar_settings(&self) -> BarSettings {
        let s = &self.settings;
        // from near the second mode's still point to where it moves the most
        let at = 0.80 - 0.36 * s.strike;
        BarSettings {
            hardness: s.hardness,
            strike: beam::basis(f64::from(at)).map(|v| v as f32),
            decay: s.decay,
            damper: s.damper,
            pitch: 2f32.powf(s.tune / 1200.0),
            wear: s.wear,
        }
    }

    fn string_settings(&self) -> StringSettings {
        let s = &self.settings;
        let along = 0.55 + 0.9 * s.voicing;
        StringSettings {
            hardness: s.hardness,
            travel: 1.3 * 0.2f32.powf(s.strike),
            decay: s.decay,
            damper: 0.4 * s.damper,
            pitch: 2f32.powf(s.tune / 1200.0),
            wear: s.wear,
            pickups: [0.10 * along, 0.24 * along],
            mix: s.pickups.mix(),
        }
    }

    /// Rest offset and reach of the bars' pickups, mm.
    fn pickup_place(&self) -> (f32, f32) {
        let s = &self.settings;
        match self.settings.model {
            Model::Reed => {
                let gap = 0.9 + 3.4 * s.distance;
                (gap * (0.9 * s.voicing - 0.35), gap)
            }
            _ => (2.4 * s.voicing, 1.6 + 4.5 * s.distance),
        }
    }

    fn bend_ratio(&self) -> f32 {
        let lean = if self.model == Model::Clav {
            self.lean * LEAN_RANGE
        } else {
            0.0
        };
        2f32.powf((self.bend * BEND_RANGE + lean) / 12.0)
    }

    /// How firmly the dampers of keys that are up rest on them, 0..=1. The
    /// pedal lifts them gradually, so half-pedalling works.
    fn damping(&self) -> f32 {
        let d = ((0.7 - self.pedal) / 0.45).clamp(0.0, 1.0);
        d * d
    }

    pub fn note_on(&mut self, key: u8, velocity: f32) {
        let Some(i) = Self::index(key) else { return };
        self.held[usize::from(key)] = true;
        self.quiet = 0;
        self.view.key = key;
        let velocity = velocity.clamp(0.0, 1.0);
        let touch = velocity.powf(2f32.powf(1.2 - 2.4 * self.settings.touch));
        self.mechanics.press(touch);
        let rate = self.fast_rate;
        let bend = self.bend_ratio();
        match self.model {
            Model::Tine => {
                let s = self.bar_settings();
                self.tines[i].strike(260.0 * 10.5f32.powf(touch), &s, rate);
                self.tines[i].tune(bend, rate);
            }
            Model::Reed => {
                let s = self.bar_settings();
                self.reeds[i].strike(260.0 * 10.5f32.powf(touch), &s, rate);
                self.reeds[i].tune(bend, rate);
            }
            Model::Clav => {
                let s = self.string_settings();
                self.strings[i].strike(420.0 * 8f32.powf(touch), &s, rate);
                self.strings[i].tune(bend, rate);
            }
        }
    }

    pub fn note_off(&mut self, key: u8) {
        let Some(i) = Self::index(key) else { return };
        if !std::mem::take(&mut self.held[usize::from(key)]) {
            return;
        }
        if self.damping() > 0.0 {
            self.mechanics.lift();
            if self.model == Model::Clav {
                self.strings[i].release();
            }
        }
        self.damp_keys();
    }

    pub fn all_notes_off(&mut self) {
        self.held = [false; 128];
        self.damp_keys();
    }

    /// The sustain pedal, 0..=1.
    pub fn set_pedal(&mut self, value: f32) {
        self.pedal = value;
        self.damp_keys();
    }

    /// Pitch wheel, -1..=1.
    pub fn set_bend(&mut self, value: f32) {
        self.bend = value.clamp(-1.0, 1.0);
    }

    /// Weight on the keys (aftertouch), 0..=1.
    pub fn set_lean(&mut self, value: f32) {
        self.lean = value.clamp(0.0, 1.0);
    }

    pub fn set_wheel(&mut self, value: f32) {
        self.wheel = value.clamp(0.0, 1.0);
    }

    /// Volume pedal, 0..=1.
    pub fn set_expression(&mut self, value: f32) {
        self.expression = value.clamp(0.0, 1.0);
    }

    pub fn is_held(&self, key: u8) -> bool {
        self.held.get(usize::from(key)).is_some_and(|h| *h)
    }

    pub fn view(&self) -> View {
        self.view
    }

    /// Whether anything still sounds, effects included.
    pub fn is_active(&self) -> bool {
        self.quiet < 5 * self.sample_rate as usize
    }

    /// Rests the damper on every sounding key that's up.
    fn damp_keys(&mut self) {
        let (damping, bend, rate) = (self.damping(), self.tuned, self.fast_rate);
        for i in 0..KEYS {
            let damp = if self.held[i + usize::from(LOW_KEY)] {
                0.0
            } else {
                damping
            };
            match self.model {
                Model::Tine if self.tines[i].is_active() => {
                    self.tines[i].set_damp(damp, bend, rate);
                }
                Model::Reed if self.reeds[i].is_active() => {
                    self.reeds[i].set_damp(damp, bend, rate);
                }
                Model::Clav if self.strings[i].is_active() => {
                    self.strings[i].set_damp(damp, bend, rate);
                }
                _ => {}
            }
        }
    }

    /// Renders `left.len()` frames into `left` and `right`.
    pub fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        for (l, r) in left.chunks_mut(CHUNK).zip(right.chunks_mut(CHUNK)) {
            self.render_chunk(l, r);
        }
    }

    fn render_chunk(&mut self, left: &mut [f32], right: &mut [f32]) {
        let frames = left.len();
        let s = self.settings;
        let moving = s.model != self.model || s.speaker != self.cabinet.speaker();
        if moving && self.duck.value < 0.01 {
            self.switch();
        }
        let duck_to = if s.model != self.model || s.speaker != self.cabinet.speaker() {
            0.0
        } else {
            1.0
        };

        let any = self.render_keys(frames);
        self.quiet = if any || self.mechanics.is_active() {
            0
        } else {
            self.quiet.saturating_add(frames)
        };

        let level = LEVELS[self.model as usize];
        // the mod wheel brings in tremolo, unless it has the wah to work
        let push = if s.wah == WahMode::Wheel {
            0.0
        } else {
            self.wheel
        };
        let depth = if s.tremolo {
            s.tremolo_depth.max(push)
        } else {
            push
        };
        let pedal = self.expression * self.expression;
        for (i, (l, r)) in left.iter_mut().zip(right.iter_mut()).enumerate() {
            let duck = self.duck.next(duck_to);
            let mut x = self
                .down
                .process(&self.bus[i * self.factor..][..self.factor])
                * level;
            if self.model == Model::Clav {
                x = self.rockers.process(x, s.rockers);
            }
            x += self.mechanics.next() * self.noise_level.next(s.mechanics) * NOISE_LEVEL;
            x = self.preamp.process(x * duck, s.drive);
            x = self.wah.process(x, s.wah, s.wah_amount, self.wheel);
            x = self.cabinet.process(x) * duck;
            let mut frame = [x, x];
            self.phaser.process_frame(&mut frame);
            self.chorus.process_frame(&mut frame);
            let (tl, tr) = self.tremolo.next(s.tremolo_rate, depth, s.tremolo_stereo);
            self.view.tremolo = (tl, tr);
            frame[0] *= tl;
            frame[1] *= tr;
            self.reverb.process_frame(&mut frame);
            let v = self.volume.next(s.volume * pedal);
            *l = soft_limit(frame[0] * v);
            *r = soft_limit(frame[1] * v);
        }
        self.view.wah = self.wah.position();
    }

    /// Renders every sounding key into the bus at the fast rate; whether
    /// there were any.
    fn render_keys(&mut self, frames: usize) -> bool {
        let n = frames * self.factor;
        let bend = self.bend_ratio();
        let retune = (bend - self.tuned).abs() > 1e-6;
        self.tuned = bend;
        let rate = self.fast_rate;
        self.bus[..n].fill(0.0);
        let mut any = false;
        let shown = Self::index(self.view.key);
        if self.model == Model::Clav {
            let s = self.string_settings();
            for (i, voice) in self.strings.iter_mut().enumerate() {
                if !voice.is_active() {
                    continue;
                }
                any = true;
                if retune {
                    voice.tune(bend, rate);
                }
                voice.render(&s, &mut self.bus[..n], rate);
                if shown == Some(i) {
                    self.view.swing = (voice.loudness() / 2_500.0).min(1.0);
                }
            }
        } else {
            let (offset, reach) = self.pickup_place();
            // follow the knobs over about 10 ms
            let follow = 1.0 - (-(frames as f32) / (0.01 * self.sample_rate)).exp();
            let next = (
                self.offset + (offset - self.offset) * follow,
                self.reach + (reach - self.reach) * follow,
            );
            let pickup = Pickup {
                offset: Ramp::new(self.offset, next.0, n),
                reach: Ramp::new(self.reach, next.1, n),
            };
            (self.offset, self.reach) = next;
            let voices = if self.model == Model::Tine {
                &mut self.tines
            } else {
                &mut self.reeds
            };
            for (i, voice) in voices.iter_mut().enumerate() {
                if !voice.is_active() {
                    continue;
                }
                any = true;
                if retune {
                    voice.tune(bend, rate);
                }
                voice.render(pickup, &mut self.bus[..n], rate);
                if shown == Some(i) {
                    self.view.swing = voice.swing() / next.1;
                }
            }
        }
        if !any {
            self.view.swing = 0.0;
        }

        // the coil's inductance, the plate's resistor and capacitance, or how
        // wide a stretch of string the Clav's pickups see from where they are
        let corner = match self.model {
            Model::Tine => 6_500.0,
            Model::Reed => 2_300.0,
            Model::Clav => 13_000.0 * 0.18f32.powf(self.settings.distance),
        };
        self.coil_coef = 1.0 - (-TAU * corner / rate).exp();
        for x in &mut self.bus[..n] {
            self.coil += (*x - self.coil) * self.coil_coef;
            *x = self.coil;
        }
        any
    }
}

/// Brings each instrument's pickups (in units of speed) to line level.
const LEVELS: [f32; 3] = [2.0e-4, 1.1e-4, 1.7e-4];
const NOISE_LEVEL: f32 = 0.05;

/// Leaves everything up to 0.8 alone and rounds off what would clip.
#[inline]
fn soft_limit(x: f32) -> f32 {
    let a = x.abs();
    if a <= 0.8 {
        x
    } else {
        x.signum() * (0.8 + 0.199 * amp::tanh_fast((a - 0.8) / 0.199))
    }
}
