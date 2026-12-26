//! Measures the bare instruments, for tuning the models by numbers:
//! `cargo run --example probe`. For each instrument, key and velocity: level,
//! how far the pitch is off, the harmonics, the bell overtone and the decay.

use kodon::dsp::{Engine, Model, Settings, key_hz};
use std::f32::consts::TAU;
use std::fmt::Write;

const SR: f32 = 48_000.0;

/// Amplitude at `hz` over a Hann window.
fn tone(x: &[f32], hz: f32) -> f32 {
    let n = x.len() as f32;
    let w = f64::from(TAU * hz / SR);
    let (mut re, mut im) = (0.0f64, 0.0f64);
    for (i, s) in x.iter().enumerate() {
        let h = 0.5 - 0.5 * (TAU * i as f32 / n).cos();
        let (sin, cos) = (w * i as f64).sin_cos();
        re += f64::from(s * h) * cos;
        im += f64::from(s * h) * sin;
    }
    (4.0 * (re * re + im * im).sqrt() / f64::from(n)) as f32
}

fn db(x: f32) -> f32 {
    20.0 * x.max(1e-9).log10()
}

/// One instrument's table.
fn measure(model: Model) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "\n{model:?}: key vel | peak dB rms dB | cents | h2..h6, h10 re h1 | loudest inharmonic | T60 | swing"
    );
    for key in [28u8, 40, 52, 60, 72, 84, 96] {
        for vel in [0.25f32, 0.6, 1.0] {
            let mut e = Engine::new(SR);
            let s = Settings {
                model,
                wear: 0.0,
                drive: 0.0,
                mechanics: 0.0,
                volume: 1.0,
                ..Settings::default()
            };
            e.apply(&s);
            e.reset();
            e.note_on(key, vel);
            let n = 2 * SR as usize;
            let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
            e.render(&mut l[..4_800], &mut r[..4_800]);
            let swing = e.view().swing;
            e.render(&mut l[4_800..], &mut r[4_800..]);
            let peak = l.iter().fold(0.0f32, |m, x| m.max(x.abs()));
            let rms = (l[..24_000].iter().map(|x| x * x).sum::<f32>() / 24_000.0).sqrt();
            let f = key_hz(key);
            let win = &l[4_800..4_800 + 16_384];
            let cents = (-30..=30)
                .map(|c| (c, tone(win, 2.0 * f * 2f32.powf(c as f32 / 1200.0))))
                .fold((0, 0.0), |b, c| if c.1 > b.1 { c } else { b })
                .0;
            let h1 = tone(win, f);
            let harmonics: Vec<String> = [2, 3, 4, 5, 6, 10]
                .iter()
                .map(|h| {
                    let hz = f * *h as f32;
                    if hz > 20_000.0 {
                        "  .".into()
                    } else {
                        format!("{:4.0}", db(tone(win, hz) / h1))
                    }
                })
                .collect();
            // the loudest thing in the attack that isn't a harmonic
            let start = &l[..4_096];
            let mut bell = (0.0, 0.0);
            let mut hz = 2.5 * f;
            while hz < 16_000.0 {
                let ratio = hz / f;
                if (ratio - ratio.round()).abs() > 0.2 && f > 60.0 {
                    let a = tone(start, hz);
                    if a > bell.0 {
                        bell = (a, ratio);
                    }
                }
                hz += 12.0f32.max(0.02 * f);
            }
            let (a, b) = (tone(&l[4_800..21_184], f), tone(&l[76_800..93_184], f));
            let t60 = 60.0 * 1.5 / (db(a) - db(b)).max(0.01);
            let _ = writeln!(
                out,
                "  {key:3} {vel:4.2} | {:5.1} {:5.1} | {cents:3} | {} | {:4.0} at {:4.1}x | {t60:5.1} | {swing:.2}",
                db(peak),
                db(rms),
                harmonics.join(" "),
                db(bell.0 / tone(start, f)),
                bell.1
            );
        }
    }
    out
}

fn main() {
    std::thread::scope(|s| {
        let runs = Model::ALL.map(|m| s.spawn(move || measure(m)));
        for run in runs {
            print!("{}", run.join().expect("measured"));
        }
    });
}
