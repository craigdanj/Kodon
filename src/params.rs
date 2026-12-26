//! Every automatable control.

use crate::dsp::amp::Speaker;
use crate::dsp::effects::WahMode;
use crate::dsp::{Model, Pickups, Settings};
use ichos::prelude::*;

macro_rules! choice {
    ($type:ty, $names:expr) => {
        impl ParamEnum for $type {
            const NAMES: &'static [&'static str] = &$names;
            fn from_index(index: usize) -> Self {
                Self::ALL[index.min(Self::ALL.len() - 1)]
            }
            fn index(self) -> usize {
                self as usize
            }
        }
    };
}

choice!(Model, ["Tine", "Reed", "Clav"]);
choice!(Pickups, ["Neck", "Bridge", "Both", "Opposed"]);
choice!(Speaker, ["Direct", "Console", "Combo", "Suitcase"]);
choice!(WahMode, ["Off", "Touch", "Wheel"]);

#[derive(Debug, Params)]
pub struct PianoParams {
    pub model: EnumParam<Model>,

    pub hardness: FloatParam,
    pub strike: FloatParam,
    pub voicing: FloatParam,
    pub distance: FloatParam,
    pub decay: FloatParam,
    pub damper: FloatParam,
    pub mechanics: FloatParam,
    pub wear: FloatParam,
    pub touch: FloatParam,
    pub tune: FloatParam,

    pub pickups: EnumParam<Pickups>,
    pub soft: BoolParam,
    pub medium: BoolParam,
    pub treble_tab: BoolParam,
    pub brilliant: BoolParam,

    pub drive: FloatParam,
    pub bass: FloatParam,
    pub treble: FloatParam,
    pub speaker: EnumParam<Speaker>,

    pub wah: EnumParam<WahMode>,
    pub wah_amount: FloatParam,

    pub phaser: BoolParam,
    pub phaser_rate: FloatParam,
    pub phaser_depth: FloatParam,

    pub chorus: BoolParam,
    pub chorus_rate: FloatParam,
    pub chorus_depth: FloatParam,

    pub tremolo: BoolParam,
    pub tremolo_rate: FloatParam,
    pub tremolo_depth: FloatParam,
    pub tremolo_stereo: BoolParam,

    pub reverb: FloatParam,
    pub volume: FloatParam,
}

fn amount(id: &'static str, name: &'static str, default: f32) -> FloatParam {
    FloatParam::new(id, name, default, FloatRange::Linear { min: 0.0, max: 1.0 })
}

fn decibels(id: &'static str, name: &'static str) -> FloatParam {
    FloatParam::new(
        id,
        name,
        0.0,
        FloatRange::Linear {
            min: -15.0,
            max: 15.0,
        },
    )
    .with_unit(" dB")
    .with_decimals(1)
}

fn rate(id: &'static str, name: &'static str, default: f32, max: f32, middle: f32) -> FloatParam {
    FloatParam::new(
        id,
        name,
        default,
        FloatRange::skewed_around(0.05, max, middle),
    )
    .with_unit(" Hz")
    .with_decimals(2)
}

impl Default for PianoParams {
    fn default() -> Self {
        Self {
            model: EnumParam::new("model", "Instrument", Model::Tine),

            hardness: amount("hardness", "Hammer Hardness", 0.5),
            strike: amount("strike", "Strike Point", 0.5),
            voicing: amount("voicing", "Pickup Voicing", 0.5),
            distance: amount("distance", "Pickup Distance", 0.4),
            decay: FloatParam::new(
                "decay",
                "Decay",
                1.0,
                FloatRange::skewed_around(0.2, 3.0, 1.0),
            )
            .with_unit("x")
            .with_decimals(2),
            damper: FloatParam::new(
                "damper",
                "Damper Release",
                0.2,
                FloatRange::skewed_around(0.05, 2.0, 0.3),
            )
            .with_unit(" s")
            .with_decimals(2),
            mechanics: amount("mechanics", "Mechanical Noise", 0.3),
            wear: amount("wear", "Wear", 0.25),
            touch: amount("touch", "Touch", 0.5),
            tune: FloatParam::new(
                "tune",
                "Tune",
                0.0,
                FloatRange::Linear {
                    min: -100.0,
                    max: 100.0,
                },
            )
            .with_unit(" ct")
            .with_decimals(0),

            pickups: EnumParam::new("pickups", "Clav Pickups", Pickups::Both),
            soft: BoolParam::new("soft", "Clav Soft", true),
            medium: BoolParam::new("medium", "Clav Medium", true),
            treble_tab: BoolParam::new("treble_tab", "Clav Treble", true),
            brilliant: BoolParam::new("brilliant", "Clav Brilliant", true),

            drive: amount("drive", "Drive", 0.15),
            bass: decibels("bass", "Bass"),
            treble: decibels("treble", "Treble"),
            speaker: EnumParam::new("speaker", "Speaker", Speaker::Suitcase),

            wah: EnumParam::new("wah", "Wah", WahMode::Off),
            wah_amount: amount("wah_amount", "Wah Amount", 0.5),

            phaser: BoolParam::new("phaser", "Phaser", false),
            phaser_rate: rate("phaser_rate", "Phaser Rate", 0.4, 5.0, 0.6),
            phaser_depth: amount("phaser_depth", "Phaser Depth", 0.6),

            chorus: BoolParam::new("chorus", "Chorus", false),
            chorus_rate: rate("chorus_rate", "Chorus Rate", 0.6, 6.0, 0.8),
            chorus_depth: amount("chorus_depth", "Chorus Depth", 0.4),

            tremolo: BoolParam::new("tremolo", "Tremolo", true),
            tremolo_rate: rate("tremolo_rate", "Tremolo Rate", 4.5, 12.0, 4.0),
            tremolo_depth: amount("tremolo_depth", "Tremolo Depth", 0.35),
            tremolo_stereo: BoolParam::new("tremolo_stereo", "Tremolo Stereo", true),

            reverb: amount("reverb", "Reverb", 0.2),
            volume: FloatParam::new(
                "volume",
                "Volume",
                -6.0,
                FloatRange::Linear {
                    min: -40.0,
                    max: 6.0,
                },
            )
            .with_unit(" dB")
            .with_decimals(1),
        }
    }
}

impl PianoParams {
    /// The engine's settings for where the controls are now.
    pub fn settings(&self) -> Settings {
        Settings {
            model: self.model.value(),
            hardness: self.hardness.value(),
            strike: self.strike.value(),
            voicing: self.voicing.value(),
            distance: self.distance.value(),
            decay: self.decay.value(),
            damper: self.damper.value(),
            mechanics: self.mechanics.value(),
            wear: self.wear.value(),
            touch: self.touch.value(),
            tune: self.tune.value(),
            pickups: self.pickups.value(),
            rockers: [
                self.soft.value(),
                self.medium.value(),
                self.treble_tab.value(),
                self.brilliant.value(),
            ],
            drive: self.drive.value(),
            bass: self.bass.value(),
            treble: self.treble.value(),
            speaker: self.speaker.value(),
            wah: self.wah.value(),
            wah_amount: self.wah_amount.value(),
            phaser: self.phaser.value(),
            phaser_rate: self.phaser_rate.value(),
            phaser_depth: self.phaser_depth.value(),
            chorus: self.chorus.value(),
            chorus_rate: self.chorus_rate.value(),
            chorus_depth: self.chorus_depth.value(),
            tremolo: self.tremolo.value(),
            tremolo_rate: self.tremolo_rate.value(),
            tremolo_depth: self.tremolo_depth.value(),
            tremolo_stereo: self.tremolo_stereo.value(),
            reverb: self.reverb.value(),
            volume: ichos::dsp::db_to_gain(self.volume.value()),
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_id_is_valid_and_unique() {
        ichos::params::validate(&super::PianoParams::default()).unwrap();
    }
}
