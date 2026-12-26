//! The front panel, drawn with Vello: GPU vector graphics on Ichos's
//! skeuomorphic skin, in the black, chrome and coloured lids of a 1970s
//! stage piano. Where Vello can't run (no usable GPU, or `ICHOS_GUI=egui`)
//! a plain list of the controls opens instead.

pub mod mechanism;

use crate::dsp::effects::WahMode;
use crate::dsp::{Model, key_hz};
use crate::params::PianoParams;
use crate::status::Status;
use ichos::dsp::monitor::{Scope, TapReader};
use ichos::gui::egui::{self, Key};
use ichos::gui::{PresetBar, undo_buttons};
use ichos::prelude::*;
use ichos::vello::{
    Align2, Chassis, Color32, Keyboard, Knob, Led, Meter, Module, ModuleRects, NoteEvent, Palette,
    PillButton, Pos2, Rect, Switch, Theme, Typography, Ui, Vec2, VelloEditor, Wheel, WindowIcon,
    layout,
};
use ichos::{EventSender, PresetLibrary};
use std::sync::Mutex;
use std::time::Instant;

/// Window size (logical pixels).
pub const SIZE: (u32, u32) = (1240, 800);

/// The smallest the window can be scaled to, as a fraction of [`SIZE`].
const MIN_SCALE: f32 = 0.7;

/// Each instrument's colour: sea green, tangerine and mustard.
pub fn accent(model: Model) -> Color32 {
    match model {
        Model::Tine => Color32::from_rgb(72, 208, 190),
        Model::Reed => Color32::from_rgb(255, 122, 66),
        Model::Clav => Color32::from_rgb(240, 190, 70),
    }
}

/// Lowest and highest key on the panel's 73-note keyboard.
const LOW_KEY: u8 = 28;
const HIGH_KEY: u8 = 100;

/// Samples of the output kept for the scope: a few cycles of a low note.
const SCOPE: usize = 8_192;

/// The computer keys that play notes, a semitone apart from C.
const PLAY_KEYS: [Key; 17] = [
    Key::A,
    Key::W,
    Key::S,
    Key::E,
    Key::D,
    Key::F,
    Key::T,
    Key::G,
    Key::Y,
    Key::H,
    Key::U,
    Key::J,
    Key::K,
    Key::O,
    Key::L,
    Key::P,
    Key::Semicolon,
];

/// The theme the panel is drawn in, lit in `model`'s colour.
pub fn theme(model: Model) -> Theme {
    let accent = accent(model);
    let palette = Palette {
        background: Color32::from_rgb(18, 18, 20),
        chassis: Color32::from_rgb(30, 30, 33),
        chassis_rim: Color32::from_rgb(92, 92, 96),
        module: Color32::from_rgb(42, 42, 46),
        highlight: Color32::from_rgb(88, 88, 94),
        well: Color32::from_rgb(20, 20, 23),
        knob: Color32::from_rgb(38, 38, 42),
        screen: Color32::from_rgb(12, 14, 16),
        grid: Color32::from_rgb(38, 42, 46),
        text: Color32::from_rgb(238, 232, 218),
        text_dim: Color32::from_rgb(158, 152, 140),
        shadow: Color32::from_black_alpha(160),
        accent,
        accents: [accent; 4],
    };
    Theme::skeuomorphic()
        .with_palette(palette)
        .with_typography(Typography {
            heading_size: 13.5,
            heading_weight: 700.0,
            label_size: 10.5,
            label_weight: 600.0,
            ..Typography::default()
        })
}

/// Everything the panel keeps between frames.
pub struct Panel {
    params: Arc<PianoParams>,
    status: Arc<Status>,
    tx: Arc<Mutex<EventSender>>,
    tap: Arc<Mutex<TapReader>>,
    scope: Scope,
    presets: PresetBar,
    /// Notes held anywhere (MIDI, mouse, computer keys), from the engine.
    held: Vec<u8>,
    /// Computer keys down, with the note each started.
    typing: Vec<(Key, u8)>,
    octave: i32,
    pedal: bool,
    bend: f32,
    wheel: f32,
    meter: (f32, f32),
    /// The swing the mechanism is drawn with, easing towards the engine's.
    swing: f32,
    started: Instant,
}

impl std::fmt::Debug for Panel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Panel").finish_non_exhaustive()
    }
}

impl Panel {
    pub fn new(
        params: Arc<PianoParams>,
        status: Arc<Status>,
        tx: Arc<Mutex<EventSender>>,
        tap: Arc<Mutex<TapReader>>,
        library: PresetLibrary,
    ) -> Self {
        Self {
            params,
            status,
            tx,
            tap,
            scope: Scope::new(1, SCOPE),
            presets: PresetBar::new(library),
            held: Vec::with_capacity(128),
            typing: Vec::new(),
            octave: 0,
            pedal: false,
            bend: 0.0,
            wheel: 0.0,
            meter: (0.0, 0.0),
            swing: 0.0,
            started: Instant::now(),
        }
    }

    fn send(&self, kind: EventKind) {
        if let Ok(mut tx) = self.tx.lock() {
            tx.send(kind);
        }
    }

    fn control(&self, cc: u8, value: f32) {
        self.send(EventKind::ControlChange {
            channel: 0,
            cc,
            value,
        });
    }

    fn note(&self, key: u8, velocity: f32) {
        let (channel, note_id) = (0, -1);
        self.send(if velocity > 0.0 {
            EventKind::NoteOn {
                channel,
                key,
                velocity,
                note_id,
            }
        } else {
            EventKind::NoteOff {
                channel,
                key,
                velocity,
                note_id,
            }
        });
    }

    /// Draws the whole panel; called every frame.
    pub fn show(&mut self, ui: &mut Ui<'_>) {
        let model = self.params.model.value();
        ui.set_theme(theme(model));
        self.computer_keys(ui);
        self.status.held(&mut self.held);
        let peaks = self.status.take_peaks();
        let fall = 0.9;
        self.meter = (
            peaks.0.max(self.meter.0 * fall),
            peaks.1.max(self.meter.1 * fall),
        );
        if let Ok(mut tap) = self.tap.lock() {
            tap.drain(|frame| self.scope.push(frame));
        }

        let inside = Chassis::new().show(ui, ui.rect());
        let (header, rest) = layout::split_top(inside, 30.0, 12.0);
        let (row1, rest) = layout::split_top(rest, 298.0, 12.0);
        let (row2, keys) = layout::split_top(rest, 212.0, 12.0);
        self.header(ui, header, model);
        let (view, knobs) = layout::split_left(row1, 660.0, 12.0);
        self.instrument(ui, view, model);
        self.mechanism_knobs(ui, knobs, model);
        let [preamp, wah, phaser, chorus, tremolo, output] =
            layout::columns_weighted(row2, &[3.4, 2.3, 1.7, 1.7, 2.1, 2.1], 10.0)[..]
        else {
            return;
        };
        self.preamp(ui, preamp);
        self.wah(ui, wah);
        self.phaser(ui, phaser);
        self.chorus(ui, chorus);
        self.tremolo(ui, tremolo);
        self.output(ui, output);
        self.keys(ui, keys, model);
    }

    fn header(&mut self, ui: &mut Ui<'_>, rect: Rect, model: Model) {
        let theme = ui.theme().clone();
        let title = theme.typography.heading(1.9);
        let end = ui.text(
            rect.left_center() + Vec2::new(4.0, 0.0),
            Align2::LEFT_CENTER,
            "KODON",
            &title.color(accent(model)),
        );
        let dim = theme.typography.label().color(theme.palette.text_dim);
        let end = ui.text(
            end.right_center() + Vec2::new(14.0, 1.0),
            Align2::LEFT_CENTER,
            "MODELLED ELECTRIC PIANOS",
            &dim,
        );
        let (rest, undo) = layout::split_right(rect, 70.0, 8.0);
        let presets = Rect::from_min_size(
            Pos2::new(end.right() + 28.0, rest.top()),
            Vec2::new(
                (rest.right() - end.right() - 28.0).min(440.0),
                rest.height(),
            ),
        );
        let (params, bar) = (&self.params, &mut self.presets);
        ui.egui_in("presets", presets, |ui| bar.show(ui, &**params, None));
        ui.egui_in("undo", undo, |ui| undo_buttons(ui, &**params));
    }

    /// The instrument switch over a view of the last key struck.
    fn instrument(&mut self, ui: &mut Ui<'_>, rect: Rect, model: Model) {
        let p = self.params.clone();
        let module = Module::new("").show(ui, rect);
        let (choice, rest) = layout::split_top(module.body, 34.0, 10.0);
        ui.segmented(&p.model, choice);
        ui.tooltip(
            choice,
            "Tine: tuning forks, bell-like. Reed: steel reeds, warm to snarling. Clav: struck strings, percussive and funky",
        );
        let (screens, strip) = layout::split_bottom(rest, 30.0, 10.0);
        let (picture, scope) = layout::split_right(screens, 176.0, 10.0);

        let view = self.status.view();
        self.swing += (view.swing - self.swing) * 0.35;
        mechanism::show(
            ui,
            picture,
            &p,
            &mechanism::Motion {
                key: view.key,
                swing: self.swing,
                time: self.started.elapsed().as_secs_f32(),
                down: self.held.contains(&view.key),
            },
        );
        // three cycles of the note, whatever its pitch
        let cycles = (3.0 * view.sample_rate / key_hz(view.key)) as usize;
        let wave = self.scope.window();
        let wave = wave
            .first()
            .map_or(&[][..], |w| &w[..cycles.clamp(16, SCOPE).min(w.len())]);
        mechanism::scope(ui, scope, wave, accent(model));

        if model == Model::Clav {
            let (pickups, tabs) = layout::split_left(strip, 286.0, 14.0);
            ui.segmented(&p.pickups, pickups);
            ui.tooltip(
                pickups,
                "Which pickups you hear. Opposed wires them against each other for a thin, hollow sound",
            );
            for ((param, label, tip), cell) in [
                (&p.soft, "SOFT", "Lets the lowest band through"),
                (&p.medium, "MEDIUM", "Lets the low middle through"),
                (&p.treble_tab, "TREBLE", "Lets the upper middle through"),
                (&p.brilliant, "BRILLIANT", "Lets the highest band through"),
            ]
            .into_iter()
            .zip(layout::columns(tabs, 4, 6.0))
            {
                PillButton::toggle(label, param)
                    .accent(accent(model))
                    .size(cell.size())
                    .tooltip(tip)
                    .show(ui, cell.min);
            }
        } else {
            let theme = ui.theme().clone();
            let dim = theme.typography.label().color(theme.palette.text_dim);
            let text = if model == Model::Tine {
                "Drag the pickup: level with the tine it growls an octave up, off-centre it sings. Closer is dirtier"
            } else {
                "Drag the pickup plate: nearer the reed is louder and snarls sooner, further off is pure and mellow"
            };
            ui.text_in(strip, Align2::CENTER_CENTER, text, &dim);
        }
    }

    fn mechanism_knobs(&mut self, ui: &mut Ui<'_>, rect: Rect, model: Model) {
        let p = self.params.clone();
        let module = Module::new("MECHANISM").show(ui, rect);
        let (strike, strike_tip) = match model {
            Model::Tine => (
                "BELL",
                "Where the hammer lands: mellow, to where the tine's bell overtone rings most",
            ),
            Model::Reed => (
                "BITE",
                "Where the hammer lands: mellow, to where the reed's buzz rings most",
            ),
            Model::Clav => (
                "SNAP",
                "How far the tangent pushes the string: rounder, to short and sharp",
            ),
        };
        let (voicing, voicing_tip) = match model {
            Model::Tine => (
                "VOICING",
                "The pickup's height against the tine: level gives the octave growl, off-centre a rounder note",
            ),
            Model::Reed => (
                "VOICING",
                "How near the plate the reed rests: nearer is more lopsided and reedy",
            ),
            Model::Clav => (
                "PICKUP POS",
                "Slides the pickups along the string: nearer the bridge is thinner and more nasal",
            ),
        };
        let knobs: [(&FloatParam, &str, &str); 10] = [
            (
                &p.hardness,
                "HAMMER",
                "How hard the hammer tip is: soft and round to hard and bright",
            ),
            (&p.strike, strike, strike_tip),
            (&p.voicing, voicing, voicing_tip),
            (
                &p.distance,
                "DISTANCE",
                "How far the pickup sits: near is louder, brighter and dirtier",
            ),
            (
                &p.touch,
                "TOUCH",
                "How the keyboard answers: heavy on the left, light on the right",
            ),
            (&p.decay, "DECAY", "How long notes ring while you hold them"),
            (
                &p.damper,
                "DAMPER",
                "How long notes take to stop once you let go",
            ),
            (
                &p.mechanics,
                "NOISE",
                "The thump and click of the keys, hammers and dampers",
            ),
            (
                &p.wear,
                "WEAR",
                "How far each key has drifted out of adjustment: tuning, pickup and loudness",
            ),
            (
                &p.tune,
                "TUNE",
                "Overall tuning, up to a semitone either way",
            ),
        ];
        let rows = layout::rows(module.body, 2, 10.0);
        for (row, knobs) in rows.into_iter().zip(knobs.chunks(5)) {
            for (cell, (param, label, tip)) in layout::columns(row, 5, 4.0).into_iter().zip(knobs) {
                let knob = Knob::new(*param).arc(true).label(*label).tooltip(*tip);
                let knob = if *label == "TUNE" || *label == "TOUCH" {
                    knob.bipolar()
                } else {
                    knob
                };
                knob.show_labelled(ui, cell);
            }
        }
    }

    fn preamp(&mut self, ui: &mut Ui<'_>, rect: Rect) {
        let p = self.params.clone();
        let module = Module::new("PREAMP").show(ui, rect);
        let (knobs, speaker) = layout::split_bottom(module.body, 28.0, 8.0);
        let cells = layout::columns(knobs, 3, 4.0);
        knob(
            ui,
            &p.drive,
            "DRIVE",
            "Pushes the valve preamp into overdrive",
            cells[0],
        );
        Knob::new(&p.bass)
            .arc(true)
            .bipolar()
            .label("BASS")
            .tooltip("Bass, before the valve")
            .show_labelled(ui, cells[1]);
        Knob::new(&p.treble)
            .arc(true)
            .bipolar()
            .label("TREBLE")
            .tooltip("Treble, before the valve")
            .show_labelled(ui, cells[2]);
        ui.segmented(&p.speaker, speaker);
        ui.tooltip(
            speaker,
            "Direct: straight from the preamp. Console: small speakers in a piano's lid. Combo: a clean 2x12 guitar amp. Suitcase: a 4x12 cabinet",
        );
    }

    fn wah(&mut self, ui: &mut Ui<'_>, rect: Rect) {
        let p = self.params.clone();
        let module = Module::new("WAH").show(ui, rect);
        let lit = if p.wah.value() == WahMode::Off {
            0.0
        } else {
            0.25 + 0.75 * self.status.view().wah
        };
        Led::new(lit)
            .color(ui.theme().palette.accent)
            .show_at(ui, module.header.right_center() - Vec2::new(8.0, 4.0));
        let (dial, choice) = layout::split_bottom(module.body, 28.0, 8.0);
        knob(
            ui,
            &p.wah_amount,
            "AMOUNT",
            "How readily the wah opens, and how sharp it is",
            dial,
        );
        ui.segmented(&p.wah, choice);
        ui.tooltip(
            choice,
            "Touch: opens with how hard you play. Wheel: follows the mod wheel",
        );
    }

    fn phaser(&mut self, ui: &mut Ui<'_>, rect: Rect) {
        let p = self.params.clone();
        let module = Module::new("PHASER").show(ui, rect);
        power(
            ui,
            &module,
            &p.phaser,
            "A slow, swirling sweep: the sound of a pedal between piano and amp",
        );
        let rows = layout::rows(module.body, 2, 4.0);
        knob(
            ui,
            &p.phaser_rate,
            "RATE",
            "How fast the phaser sweeps",
            rows[0],
        );
        knob(
            ui,
            &p.phaser_depth,
            "DEPTH",
            "How far the phaser sweeps",
            rows[1],
        );
    }

    fn chorus(&mut self, ui: &mut Ui<'_>, rect: Rect) {
        let p = self.params.clone();
        let module = Module::new("CHORUS").show(ui, rect);
        power(
            ui,
            &module,
            &p.chorus,
            "Drifting copies that widen and thicken the sound",
        );
        let rows = layout::rows(module.body, 2, 4.0);
        knob(
            ui,
            &p.chorus_rate,
            "RATE",
            "How fast the copies drift",
            rows[0],
        );
        knob(
            ui,
            &p.chorus_depth,
            "DEPTH",
            "How far the copies drift out of tune",
            rows[1],
        );
    }

    fn tremolo(&mut self, ui: &mut Ui<'_>, rect: Rect) {
        let p = self.params.clone();
        let module = Module::new("TREMOLO").show(ui, rect);
        power(
            ui,
            &module,
            &p.tremolo,
            "Pulses the volume, or swings it from side to side",
        );
        let (knobs, stereo) = layout::split_bottom(module.body, 28.0, 8.0);
        let cells = layout::columns(knobs, 2, 4.0);
        knob(ui, &p.tremolo_rate, "RATE", "How fast it pulses", cells[0]);
        knob(
            ui,
            &p.tremolo_depth,
            "DEPTH",
            "How deep it pulses. The mod wheel adds to it",
            cells[1],
        );
        // lamps for the two sides, beside the stereo switch
        let on = self.params.tremolo.value();
        let (l, r) = self.status.view().tremolo;
        let color = ui.theme().palette.accent;
        for (x, g) in [(stereo.left() + 8.0, l), (stereo.right() - 8.0, r)] {
            Led::new(if on { (g * g).min(1.0) } else { 0.0 })
                .color(color)
                .show_at(ui, Pos2::new(x, stereo.center().y));
        }
        let button = stereo.shrink2(Vec2::new(24.0, 0.0));
        PillButton::toggle("STEREO", &p.tremolo_stereo)
            .accent(color)
            .size(button.size())
            .tooltip("On, it swings from side to side; off, both sides pulse together")
            .show(ui, button.min);
    }

    fn output(&mut self, ui: &mut Ui<'_>, rect: Rect) {
        let p = self.params.clone();
        let module = Module::new("OUTPUT").show(ui, rect);
        let (knobs, meters) = layout::split_right(module.body, 30.0, 8.0);
        let rows = layout::rows(knobs, 2, 4.0);
        knob(
            ui,
            &p.reverb,
            "REVERB",
            "How much of the room you hear",
            rows[0],
        );
        knob(ui, &p.volume, "VOLUME", "Output level", rows[1]);
        let db = |x: f32| 20.0 * x.max(1e-6).log10();
        for (bar, level) in layout::columns(meters, 2, 4.0)
            .into_iter()
            .zip([self.meter.0, self.meter.1])
        {
            Meter::db(db(level), -48.0).segments(20).show(ui, bar);
        }
    }

    fn keys(&mut self, ui: &mut Ui<'_>, rect: Rect, model: Model) {
        let module = Module::new("").show(ui, rect);
        let body = module.rect.shrink2(Vec2::new(16.0, 11.0));
        let (body, hint) = layout::split_bottom(body, 14.0, 6.0);
        let (wheels, keyboard) = layout::split_left(body, 2.0 * 40.0 + 8.0, 14.0);
        let wheels = layout::columns(wheels, 2, 8.0);
        let before = self.bend;
        Wheel::pitch(&mut self.bend)
            .label("BEND")
            .accent(accent(model))
            .show(ui, wheels[0]);
        ui.tooltip(
            wheels[0],
            "Bends the pitch up to two semitones; springs back",
        );
        if self.bend != before {
            self.send(EventKind::PitchBend {
                channel: 0,
                value: self.bend,
            });
        }
        let before = self.wheel;
        Wheel::modulation(&mut self.wheel)
            .label("MOD")
            .accent(accent(model))
            .show(ui, wheels[1]);
        ui.tooltip(
            wheels[1],
            "Adds tremolo, or works the wah when it's set to Wheel",
        );
        if self.wheel != before {
            self.control(1, self.wheel);
        }
        let (_, events) = Keyboard::new(LOW_KEY..=HIGH_KEY)
            .held(&self.held)
            .highlight_color(accent(model))
            .show(ui, keyboard);
        for e in events {
            match e {
                NoteEvent::On { note, velocity } => self.note(note, velocity.max(0.05)),
                NoteEvent::Off { note } => self.note(note, 0.0),
            }
        }
        let octave = if self.octave == 0 {
            String::new()
        } else {
            format!(" (octave {:+})", self.octave)
        };
        let pedal = if self.pedal {
            "PEDAL DOWN"
        } else {
            "space bar for the sustain pedal"
        };
        let theme = ui.theme().clone();
        let dim = theme.typography.label().color(theme.palette.text_dim);
        ui.text_in(
            hint,
            Align2::CENTER_CENTER,
            &format!(
                "Play with a MIDI keyboard, the mouse (lower on a key is louder), or A W S E D F T G Y H U J K O L P ;   -   Z / X change octave{octave}   -   {pedal}"
            ),
            &dim,
        );
    }

    /// Plays notes from the computer keyboard (A W S E D … ;), Z and X
    /// changing octave and the space bar holding the pedal. Not while a text
    /// field has the keyboard.
    fn computer_keys(&mut self, ui: &mut Ui<'_>) {
        let ctx = ui.egui().clone();
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let (events, focused) = ctx.input(|i| (i.events.clone(), i.focused));
        for e in events {
            let egui::Event::Key {
                key,
                pressed,
                repeat,
                modifiers,
                ..
            } = e
            else {
                continue;
            };
            if repeat || (pressed && (modifiers.command || modifiers.ctrl || modifiers.alt)) {
                continue;
            }
            if key == Key::Space {
                self.set_pedal(pressed);
            } else if pressed {
                match key {
                    Key::Z => self.octave = (self.octave - 1).max(-3),
                    Key::X => self.octave = (self.octave + 1).min(3),
                    _ => {
                        if let Some(i) = PLAY_KEYS.iter().position(|k| *k == key)
                            && !self.typing.iter().any(|(k, _)| *k == key)
                        {
                            let note = (60 + 12 * self.octave + i as i32).clamp(0, 127) as u8;
                            self.typing.push((key, note));
                            self.note(note, 0.75);
                        }
                    }
                }
            } else if let Some(i) = self.typing.iter().position(|(k, _)| *k == key) {
                let (_, note) = self.typing.swap_remove(i);
                self.note(note, 0.0);
            }
        }
        // the window lost focus with keys down: let them go
        if !focused {
            for (_, note) in std::mem::take(&mut self.typing) {
                self.note(note, 0.0);
            }
            self.set_pedal(false);
        }
    }

    fn set_pedal(&mut self, down: bool) {
        if down != self.pedal {
            self.pedal = down;
            self.control(64, f32::from(u8::from(down)));
        }
    }
}

fn knob(ui: &mut Ui<'_>, param: &FloatParam, label: &str, tip: &str, cell: Rect) {
    Knob::new(param)
        .arc(true)
        .label(label)
        .tooltip(tip)
        .show_labelled(ui, cell);
}

/// An effect's on switch, at the right of its title.
fn power(ui: &mut Ui<'_>, module: &ModuleRects, param: &BoolParam, tip: &str) {
    let size = Vec2::new(36.0, 18.0);
    let at = Pos2::new(
        module.header.right() - size.x,
        module.header.center().y - size.y / 2.0 - 4.0,
    );
    Switch::new(param)
        .no_label()
        .size(size)
        .tooltip(tip)
        .show(ui, at);
}

/// The editor: the Vello panel, with a plain list of controls as its fallback.
pub fn editor(panel: Panel) -> Box<dyn Editor> {
    let params = panel.params.clone();
    let start = theme(params.model.value());
    let fallback = ichos::gui::create_editor((520, 720), params, |ui, params| {
        egui::ScrollArea::vertical().show(ui, |ui| ichos::gui::generic_ui(ui, &**params));
    });
    VelloEditor::new(SIZE, panel, |ui, panel| panel.show(ui))
        .with_theme(start)
        // Drag the window's corner to scale the whole panel.
        .with_scaling(MIN_SCALE)
        .with_icon(WindowIcon {
            rgba: crate::icon::rgba(256),
            width: 256,
            height: 256,
        })
        .with_fallback(fallback)
        .boxed()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Draws the panel for each instrument without a window, to
    /// `target/looks/<instrument>.png` (egui's preset bar and undo buttons
    /// aren't drawn).
    #[test]
    #[ignore = "renders on the GPU; run by hand to look at the panel"]
    fn looks() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/looks");
        std::fs::create_dir_all(&folder).unwrap();
        for (i, model) in Model::ALL.into_iter().enumerate() {
            let mut piano = crate::Kodon::default();
            let params = piano.params();
            params.model.set_normalized(i as f32 / 2.0);
            let on = |time, key| {
                Event::new(
                    time,
                    EventKind::NoteOn {
                        channel: 0,
                        key,
                        velocity: 0.9,
                        note_id: -1,
                    },
                )
            };
            let _ = ichos::render(&mut piano, 48_000.0, 256, 24_000, &[on(0, 60), on(1, 48)]);
            let library = PresetLibrary::new(&crate::Kodon::INFO, Vec::new());
            let mut panel = Panel::new(
                params,
                piano.status.clone(),
                piano.keyboard_tx.clone(),
                piano.scope_rx.clone(),
                library,
            );
            panel.swing = piano.status.view().swing;
            let shot =
                ichos::vello::offscreen::render(SIZE, 2.0, theme(model), |ui| panel.show(ui));
            if let Some(shot) = shot {
                shot.save_png(&folder.join(format!("{model:?}.png").to_lowercase()))
                    .unwrap();
            }
        }
    }
}
