//! Plays a phrase on each instrument and every factory preset to WAV files,
//! for listening without a host:
//! `cargo run --release --example demo` → target/demo/*.wav

use ichos::io::{SampleFormat, WavWriter};
use ichos::params::{Param, Params};
use ichos::prelude::*;
use kodon::Kodon;
use kodon::dsp::Model;
use std::path::Path;

const SR: f64 = 48_000.0;

type Note = (f32, f32, u8, f32);

/// A slow turnaround with a tune on top, for the tine and reed pianos:
/// (beat, length, key, velocity).
#[rustfmt::skip]
const BALLAD: &[Note] = &[
    (0.0, 3.6, 41, 0.62), (0.02, 3.4, 56, 0.45), (0.04, 3.4, 60, 0.45), (0.06, 3.4, 63, 0.48), (0.08, 1.4, 67, 0.70),
    (1.5, 0.45, 68, 0.55), (2.0, 0.95, 70, 0.72), (3.0, 0.45, 72, 0.66), (3.5, 0.5, 75, 0.82),
    (4.0, 3.6, 46, 0.66), (4.02, 3.4, 56, 0.46), (4.04, 3.4, 60, 0.46), (4.06, 3.4, 62, 0.50), (4.08, 1.9, 74, 0.86),
    (6.0, 0.45, 72, 0.60), (6.5, 0.45, 70, 0.56), (7.0, 0.9, 67, 0.64),
    (8.0, 3.8, 39, 0.70), (8.02, 3.6, 55, 0.50), (8.04, 3.6, 58, 0.48), (8.06, 3.6, 62, 0.52), (8.08, 1.4, 65, 0.74),
    (9.5, 0.3, 67, 0.62), (9.75, 0.3, 70, 0.70), (10.0, 1.7, 74, 0.95), (11.75, 0.25, 77, 0.88),
    (12.0, 4.5, 39, 0.92), (12.0, 4.5, 51, 0.88), (12.02, 4.5, 58, 0.80), (12.03, 4.5, 62, 0.82), (12.04, 4.5, 67, 0.90), (12.05, 4.5, 79, 1.0),
];

/// Two bars of sixteenths in E minor, for the Clav.
#[rustfmt::skip]
const FUNK: &[Note] = &[
    (0.0, 0.22, 40, 1.0), (0.25, 0.10, 52, 0.45), (0.5, 0.12, 55, 0.7), (0.5, 0.12, 62, 0.7), (0.75, 0.2, 40, 0.8),
    (1.0, 0.10, 64, 0.95), (1.25, 0.10, 52, 0.4), (1.5, 0.2, 43, 0.85), (1.75, 0.2, 45, 0.9),
    (2.0, 0.12, 52, 0.5), (2.25, 0.2, 40, 0.95), (2.5, 0.10, 62, 0.8), (2.5, 0.10, 67, 0.8), (2.75, 0.1, 52, 0.4),
    (3.0, 0.3, 46, 0.9), (3.25, 0.2, 47, 1.0), (3.5, 0.10, 59, 0.6), (3.75, 0.10, 62, 0.7),
    (4.0, 0.22, 40, 1.0), (4.25, 0.10, 52, 0.45), (4.5, 0.12, 55, 0.7), (4.5, 0.12, 62, 0.7), (4.75, 0.2, 40, 0.8),
    (5.0, 0.10, 64, 0.95), (5.25, 0.10, 52, 0.4), (5.5, 0.2, 43, 0.85), (5.75, 0.2, 45, 0.9),
    (6.0, 0.1, 67, 0.9), (6.25, 0.1, 64, 0.6), (6.5, 0.1, 62, 0.8), (6.75, 0.1, 59, 0.6),
    (7.0, 0.2, 57, 0.9), (7.25, 0.2, 55, 0.7), (7.5, 0.2, 52, 0.95), (7.75, 0.2, 50, 0.7),
    (8.0, 1.2, 40, 1.0), (8.0, 1.2, 52, 0.95), (8.0, 1.2, 59, 0.9), (8.0, 1.2, 62, 0.9), (8.0, 1.2, 67, 1.0),
];

fn play(piano: &mut Kodon, name: &str, dir: &Path) {
    let clav = piano.params().model.value() == Model::Clav;
    let (notes, beat) = if clav {
        (FUNK, 60.0 / 104.0)
    } else {
        (BALLAD, 60.0 / 76.0)
    };
    let mut events = Vec::new();
    for &(start, length, key, velocity) in notes {
        let at = |b: f32| (f64::from(b) * beat * SR) as u32;
        let (channel, note_id) = (0, -1);
        events.push(Event::new(
            at(start),
            EventKind::NoteOn {
                channel,
                key,
                velocity,
                note_id,
            },
        ));
        events.push(Event::new(
            at(start + length),
            EventKind::NoteOff {
                channel,
                key,
                velocity: 0.0,
                note_id,
            },
        ));
    }
    events.sort_by_key(|e| e.time);
    let end = events.last().map_or(0, |e| e.time) as usize + 2 * SR as usize;
    let out = ichos::render(piano, SR, 256, end, &events);
    let level = |x: &[f32]| x.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    let rms = (out[0].iter().map(|x| x * x).sum::<f32>() / end as f32).sqrt();
    println!(
        "{name:28} peak {:.2} rms {:5.1} dB",
        level(&out[0]).max(level(&out[1])),
        20.0 * rms.log10()
    );
    let file = std::fs::File::create(dir.join(format!("{name}.wav"))).expect("create wav");
    let channels: Vec<&[f32]> = out.iter().map(Vec::as_slice).collect();
    WavWriter::new(
        std::io::BufWriter::new(file),
        SR as u32,
        2,
        SampleFormat::Int16,
    )
    .and_then(|mut w| w.write_planar(&channels).map(|()| w))
    .and_then(WavWriter::finish)
    .expect("write wav");
}

fn main() {
    let dir = Path::new("target/demo");
    std::fs::create_dir_all(dir).expect("create target/demo");
    for (i, model) in Model::ALL.into_iter().enumerate() {
        let mut piano = Kodon::default();
        piano.params().model.set_normalized(i as f32 / 2.0);
        play(
            &mut piano,
            &format!("{}-{model:?}", i + 1).to_lowercase(),
            dir,
        );
    }
    for preset in kodon::factory_presets() {
        let mut piano = Kodon::default();
        let params = piano.params();
        let values = preset.values(&*params).expect("all ids known");
        for (param, v) in params.list().into_iter().zip(values) {
            param.set_normalized(v);
        }
        let name = preset.name.to_lowercase().replace([' ', '\''], "-");
        play(&mut piano, &format!("preset-{name}"), dir);
    }
}
