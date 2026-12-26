//! Kodon: modelled electric pianos.
//!
//! The same code runs as a desktop app (`src/main.rs`) and as a CLAP, VST3,
//! LV2 and AU plugin; Ichos provides the formats, audio and MIDI.

pub mod dsp;
pub mod icon;
pub mod params;
pub mod status;
pub mod ui;

use dsp::Engine;
use ichos::dsp::monitor::{TapReader, TapWriter, audio_tap};
use ichos::prelude::*;
use ichos::{EventReceiver, EventSender, event_queue};
use params::PianoParams;
use status::Status;
use std::sync::Mutex;

/// MIDI controllers the pianos answer to.
const CC_MOD_WHEEL: u8 = 1;
const CC_EXPRESSION: u8 = 11;
const CC_SUSTAIN: u8 = 64;
const CC_ALL_SOUND_OFF: u8 = 120;
const CC_ALL_NOTES_OFF: u8 = 123;

/// Presets that ship with the pianos, embedded at compile time.
const FACTORY_PRESETS: &[&str] = &[
    include_str!("../presets/stage-seventy-three.ichospreset"),
    include_str!("../presets/suitcase-ballad.ichospreset"),
    include_str!("../presets/glass-bells.ichospreset"),
    include_str!("../presets/fusion-bark.ichospreset"),
    include_str!("../presets/slow-phase-dreams.ichospreset"),
    include_str!("../presets/dusty-sampler.ichospreset"),
    include_str!("../presets/class-of-sixty-eight.ichospreset"),
    include_str!("../presets/velvet-reeds.ichospreset"),
    include_str!("../presets/midnight-logic.ichospreset"),
    include_str!("../presets/reed-riot.ichospreset"),
    include_str!("../presets/funk-machine.ichospreset"),
    include_str!("../presets/touch-wah-clav.ichospreset"),
    include_str!("../presets/hollow-body.ichospreset"),
    include_str!("../presets/harpsichord-lute.ichospreset"),
    include_str!("../presets/swamp-strings.ichospreset"),
];

/// The factory presets, parsed.
pub fn factory_presets() -> Vec<ichos::Preset> {
    FACTORY_PRESETS
        .iter()
        .map(|text| ichos::Preset::parse(text).expect("factory presets are valid"))
        .collect()
}

pub struct Kodon {
    params: Arc<PianoParams>,
    engine: Engine,
    /// Notes from the on-screen keyboard. The GUI end is shared because hosts
    /// may close and reopen the editor; only the GUI thread locks it.
    keyboard_tx: Arc<Mutex<EventSender>>,
    keyboard_rx: EventReceiver,
    /// The output, for the panel's scope; likewise shared.
    scope_tx: TapWriter,
    scope_rx: Arc<Mutex<TapReader>>,
    status: Arc<Status>,
}

impl std::fmt::Debug for Kodon {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Kodon").finish_non_exhaustive()
    }
}

impl Default for Kodon {
    fn default() -> Self {
        let (tx, rx) = event_queue(512);
        let (scope_tx, scope_rx) = audio_tap(1, 8_192);
        Self {
            params: Arc::new(PianoParams::default()),
            engine: Engine::new(48_000.0),
            keyboard_tx: Arc::new(Mutex::new(tx)),
            keyboard_rx: rx,
            scope_tx,
            scope_rx: Arc::new(Mutex::new(scope_rx)),
            status: Arc::new(Status::default()),
        }
    }
}

impl Kodon {
    fn handle(&mut self, kind: &EventKind) {
        let engine = &mut self.engine;
        match *kind {
            EventKind::NoteOn { key, velocity, .. } if velocity > 0.0 => {
                engine.note_on(key, velocity);
            }
            EventKind::NoteOn { key, .. } | EventKind::NoteOff { key, .. } => engine.note_off(key),
            EventKind::PitchBend { value, .. } => engine.set_bend(value),
            EventKind::ChannelPressure { pressure, .. } => engine.set_lean(pressure),
            EventKind::ControlChange { cc, value, .. } => match cc {
                CC_MOD_WHEEL => engine.set_wheel(value),
                CC_EXPRESSION => engine.set_expression(value),
                CC_SUSTAIN => engine.set_pedal(value),
                CC_ALL_SOUND_OFF => engine.silence(),
                CC_ALL_NOTES_OFF => engine.all_notes_off(),
                _ => {}
            },
            _ => {}
        }
    }
}

impl Plugin for Kodon {
    const INFO: PluginInfo = PluginInfo {
        name: "Kodon",
        vendor: "Kodon",
        id: "audio.kodon.epiano",
        version: env!("CARGO_PKG_VERSION"),
        ..PluginInfo::instrument()
    };
    type Params = PianoParams;

    fn params(&self) -> Arc<PianoParams> {
        self.params.clone()
    }

    fn factory_presets() -> Vec<ichos::Preset> {
        factory_presets()
    }

    fn prepare(&mut self, config: &ProcessConfig) -> bool {
        // building the engine allocates, which is fine here
        let rate = config.sample_rate as f32;
        if rate != self.engine.sample_rate() {
            self.engine = Engine::new(rate);
        }
        true
    }

    fn reset(&mut self) {
        self.engine.apply(&self.params.settings());
        self.engine.reset();
    }

    fn process(
        &mut self,
        buffer: &mut Buffer<'_, '_>,
        context: &mut ProcessContext<'_>,
    ) -> ProcessStatus {
        self.engine.apply(&self.params.settings());
        while let Some(kind) = self.keyboard_rx.try_recv() {
            self.handle(&kind);
        }

        let frames = buffer.frames();
        let mut channels = buffer.channels_mut();
        let (Some(left), Some(right)) = (channels.next(), channels.next()) else {
            return ProcessStatus::Error("Kodon needs a stereo output");
        };
        let (left, right) = (&mut left[..frames], &mut right[..frames]);
        // render up to each event, then apply it: sample-accurate notes
        let mut start = 0;
        for event in context.events {
            let at = (event.time as usize).min(frames);
            if at > start {
                self.engine
                    .render(&mut left[start..at], &mut right[start..at]);
                start = at;
            }
            self.handle(&event.kind);
        }
        if start < frames {
            self.engine.render(&mut left[start..], &mut right[start..]);
        }

        let peak = |x: &[f32]| x.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        self.status.set_peaks(peak(left), peak(right));
        self.status.set_view(self.engine.view());
        let engine = &self.engine;
        self.status.set_held(|n| engine.is_held(n));
        self.scope_tx.write(&[&*left]);
        if self.engine.is_active() {
            ProcessStatus::Normal
        } else {
            ProcessStatus::Sleep
        }
    }

    fn editor(&mut self) -> Option<Box<dyn Editor>> {
        Some(ui::editor(ui::Panel::new(
            self.params.clone(),
            self.status.clone(),
            self.keyboard_tx.clone(),
            self.scope_rx.clone(),
            ichos::PresetLibrary::new(&Self::INFO, Self::factory_presets()),
        )))
    }
}

ichos::clap::export_clap!(Kodon);
ichos::vst3::export_vst3!(Kodon);
ichos::lv2::export_lv2!(Kodon);
