//! How much of one CPU core each instrument needs with every voice ringing:
//! `cargo run --release --example load`

use ichos::params::Param;
use ichos::prelude::*;
use kodon::Kodon;
use kodon::dsp::Model;
use std::time::Instant;

fn main() {
    for (i, model) in Model::ALL.into_iter().enumerate() {
        for notes in [1u32, 8, 32, 64] {
            let mut piano = Kodon::default();
            let p = piano.params();
            p.model.set_normalized(i as f32 / 2.0);
            for on in [&p.phaser, &p.chorus, &p.tremolo] {
                on.set_normalized(1.0);
            }
            let mut events = vec![Event::new(
                0,
                EventKind::ControlChange {
                    channel: 0,
                    cc: 64,
                    value: 1.0,
                },
            )];
            events.extend((0..notes).map(|n| {
                let key = 30 + n as u8;
                Event::new(
                    n,
                    EventKind::NoteOn {
                        channel: 0,
                        key,
                        velocity: 0.8,
                        note_id: -1,
                    },
                )
            }));
            let start = Instant::now();
            let _ = ichos::render(&mut piano, 48_000.0, 128, 96_000, &events);
            let load = start.elapsed().as_secs_f64() / 2.0;
            println!("{model:?} {notes:2} notes: {:4.1}% of a core", load * 100.0);
        }
    }
}
