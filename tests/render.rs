//! Renders the whole plugin offline, as a host would run it.

use ichos::params::{Param, Params};
use ichos::prelude::*;
use kodon::Kodon;
use kodon::dsp::Model;

const SR: f64 = 48_000.0;

fn on(time: u32, key: u8, velocity: f32) -> Event {
    Event::new(
        time,
        EventKind::NoteOn {
            channel: 0,
            key,
            velocity,
            note_id: -1,
        },
    )
}

fn off(time: u32, key: u8) -> Event {
    Event::new(
        time,
        EventKind::NoteOff {
            channel: 0,
            key,
            velocity: 0.0,
            note_id: -1,
        },
    )
}

fn pedal(time: u32, value: f32) -> Event {
    Event::new(
        time,
        EventKind::ControlChange {
            channel: 0,
            cc: 64,
            value,
        },
    )
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0f32, |m, s| m.max(s.abs()))
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|s| s * s).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

/// A piano playing `model`, dry, with everything in perfect adjustment.
fn dry(model: Model) -> Kodon {
    let piano = Kodon::default();
    let p = piano.params();
    p.model.set_normalized(model as usize as f32 / 2.0);
    for param in [&p.reverb, &p.wear, &p.mechanics, &p.drive] {
        param.set_normalized(0.0);
    }
    p.tremolo.set_normalized(0.0);
    p.speaker.set_normalized(0.0);
    piano
}

/// Amplitude at `hz`, over a Hann window.
fn tone(x: &[f32], hz: f64) -> f64 {
    let (mut re, mut im) = (0.0, 0.0);
    for (i, s) in x.iter().enumerate() {
        let h = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / x.len() as f64).cos();
        let (sin, cos) = (std::f64::consts::TAU * hz * i as f64 / SR).sin_cos();
        re += f64::from(*s) * h * cos;
        im += f64::from(*s) * h * sin;
    }
    4.0 * re.hypot(im) / x.len() as f64
}

#[test]
fn every_instrument_plays_in_tune_across_the_keyboard() {
    for model in Model::ALL {
        for key in (28..=100).step_by(6) {
            let mut piano = dry(model);
            let out = ichos::render(&mut piano, SR, 256, 36_000, &[on(0, key, 0.6)]);
            let hz = 440.0 * 2f64.powf((f64::from(key) - 69.0) / 12.0);
            let x = &out[0][3_000..];
            // The strongest harmonic: a weaker one can fade through nothing
            // as the swing settles, which smears where its peak seems to be.
            let near = |h: f64, c: i32| tone(x, h * hz * 2f64.powf(f64::from(c) / 1200.0));
            let h = [1.0, 2.0, 3.0]
                .into_iter()
                .max_by(|a, b| near(*a, 0).total_cmp(&near(*b, 0)))
                .unwrap();
            let (cents, _) = (-40i32..=40)
                .map(|c| (c, near(h, c)))
                .fold((0, 0.0), |b, c| if c.1 > b.1 { c } else { b });
            assert!(cents.abs() <= 3, "{model:?} {key}: {cents} cents out");
        }
    }
}

#[test]
fn harder_is_louder_and_brighter() {
    for model in Model::ALL {
        let mut last = (0.0, 0.0);
        for velocity in [0.2, 0.5, 0.8, 1.0] {
            let out = ichos::render(&mut dry(model), SR, 256, 24_000, &[on(0, 48, velocity)]);
            let level = rms(&out[0]);
            // how much of it is above the fundamental
            let steps: f32 = rms(&out[0].windows(2).map(|w| w[1] - w[0]).collect::<Vec<_>>());
            let bright = steps / level;
            assert!(
                level > last.0 && bright > last.1 * 0.98,
                "{model:?} at {velocity}: {level} {bright}, was {last:?}"
            );
            last = (level, bright);
        }
    }
}

#[test]
fn a_note_stops_when_released_unless_the_pedal_is_down() {
    for model in Model::ALL {
        let late = |events: &[Event]| {
            let out = ichos::render(&mut dry(model), SR, 256, 72_000, events);
            rms(&out[0][48_000..])
        };
        let released = late(&[on(0, 60, 0.8), off(12_000, 60)]);
        let held = late(&[on(0, 60, 0.8)]);
        let pedalled = late(&[pedal(0, 1.0), on(0, 60, 0.8), off(12_000, 60)]);
        let lifted = late(&[
            pedal(0, 1.0),
            on(0, 60, 0.8),
            off(12_000, 60),
            pedal(20_000, 0.0),
        ]);
        assert!(released < 0.01 * held, "{model:?}: {released} {held}");
        assert!(
            (pedalled / held - 1.0).abs() < 0.05,
            "{model:?}: {pedalled} {held}"
        );
        assert!(lifted < 0.01 * held, "{model:?}: {lifted} {held}");
    }
}

#[test]
fn it_goes_to_sleep_silent() {
    for model in Model::ALL {
        let mut piano = Kodon::default();
        piano
            .params()
            .model
            .set_normalized(model as usize as f32 / 2.0);
        let n = 8 * SR as usize;
        let out = ichos::render(&mut piano, SR, 512, n, &[on(0, 52, 1.0), off(9_600, 52)]);
        let tail = peak(&out[0][6 * SR as usize..]);
        assert!(tail < 1e-3, "{model:?}: {tail}");
    }
}

#[test]
fn block_size_does_not_change_the_sound() {
    // events land on their exact frame, so any block size plays the same
    for model in Model::ALL {
        let render = |block| {
            let notes = [on(100, 60, 0.7), on(3_333, 67, 0.9), off(10_000, 60)];
            ichos::render(&mut dry(model), SR, block, 24_000, &notes)
        };
        let (a, b) = (render(64), render(500));
        let diff = a[0]
            .iter()
            .zip(&b[0])
            .fold(0.0f32, |m, (x, y)| m.max((x - y).abs()));
        assert!(diff < 1e-3, "{model:?}: {diff}");
    }
}

#[test]
fn it_works_at_every_sample_rate() {
    for rate in [44_100.0, 88_200.0, 96_000.0, 192_000.0] {
        for model in Model::ALL {
            let n = rate as usize / 2;
            let notes = [on(0, 21, 1.0), on(0, 64, 1.0), on(0, 108, 1.0)];
            let out = ichos::render(&mut dry(model), rate, 256, n, &notes);
            let p = peak(&out[0]);
            assert!(
                p > 0.05 && p < 1.0 && out[0].iter().all(|s| s.is_finite()),
                "{model:?} at {rate}: {p}"
            );
        }
    }
}

/// Every control at both ends, with a bend and the pedal, on every
/// instrument: nothing blows up or clips.
#[test]
fn the_extremes_of_every_control_are_safe() {
    let count = Kodon::default().params().list().len();
    std::thread::scope(|s| {
        for model in Model::ALL {
            s.spawn(move || {
                for i in 1..count {
                    for end in [0.0, 1.0] {
                        let mut piano = Kodon::default();
                        let params = piano.params();
                        params.model.set_normalized(model as usize as f32 / 2.0);
                        params.volume.set_normalized(1.0);
                        params.list()[i].set_normalized(end);
                        let bend = |time, value| {
                            Event::new(time, EventKind::PitchBend { channel: 0, value })
                        };
                        let mut events = vec![pedal(0, 1.0), bend(10, -1.0)];
                        events.extend([33, 45, 52, 57, 64, 69, 76].map(|k| on(20, k, 1.0)));
                        events.push(bend(4_000, 1.0));
                        events.push(on(6_000, 33, 1.0));
                        let out = ichos::render(&mut piano, SR, 256, 12_000, &events);
                        let ok = out.iter().flatten().all(|x| x.is_finite() && x.abs() < 1.0);
                        assert!(ok, "{model:?} with {} at {end}", params.list()[i].name());
                    }
                }
            });
        }
    });
}

#[test]
fn changing_instrument_while_playing_does_not_click() {
    let mut piano = dry(Model::Tine);
    let params = piano.params();
    let mut worst = 0.0f32;
    let mut last = 0.0;
    for i in 0..60 {
        if i == 20 {
            params.model.set_normalized(0.5);
        }
        let events = if i == 0 { vec![on(0, 60, 0.6)] } else { vec![] };
        let out = ichos::render(&mut piano, SR, 256, 256, &events);
        for x in &out[0] {
            if i >= 19 {
                worst = worst.max((x - last).abs());
            }
            last = *x;
        }
    }
    assert!(worst < 0.05, "{worst}");
}

#[test]
fn every_factory_preset_loads_and_plays_at_a_sensible_level() {
    let presets = kodon::factory_presets();
    assert!(presets.len() >= 15);
    for preset in presets {
        let mut piano = Kodon::default();
        let params = piano.params();
        let values = preset.values(&*params).expect("all ids known");
        assert_eq!(values.len(), params.list().len());
        for (param, v) in params.list().into_iter().zip(values) {
            param.set_normalized(v);
        }
        let chord = [40, 52, 59, 62, 67].map(|k| on(0, k, 0.8));
        let out = ichos::render(&mut piano, SR, 256, 48_000, &chord);
        let p = peak(&out[0]).max(peak(&out[1]));
        assert!(p > 0.15 && p < 0.99, "{}: peak {p}", preset.name);
    }
}
