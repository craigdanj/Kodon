//! What the audio thread shows the panel: held keys, levels, and how far the
//! last bar or string struck is swinging. Plain atomics, so neither side ever
//! waits for the other.

use crate::dsp::View;
use std::sync::atomic::{AtomicU8, AtomicU32, AtomicU64, Ordering::Relaxed};

#[derive(Debug, Default)]
struct AtomicF32(AtomicU32);

impl AtomicF32 {
    fn get(&self) -> f32 {
        f32::from_bits(self.0.load(Relaxed))
    }
    fn set(&self, v: f32) {
        self.0.store(v.to_bits(), Relaxed);
    }
}

#[derive(Debug, Default)]
pub struct Status {
    sample_rate: AtomicF32,
    peak_l: AtomicF32,
    peak_r: AtomicF32,
    key: AtomicU8,
    swing: AtomicF32,
    tremolo_l: AtomicF32,
    tremolo_r: AtomicF32,
    wah: AtomicF32,
    held: [AtomicU64; 2],
}

impl Status {
    pub fn set_view(&self, v: View) {
        self.sample_rate.set(v.sample_rate);
        self.key.store(v.key, Relaxed);
        self.swing.set(v.swing);
        self.tremolo_l.set(v.tremolo.0);
        self.tremolo_r.set(v.tremolo.1);
        self.wah.set(v.wah);
    }

    pub fn view(&self) -> View {
        View {
            sample_rate: self.sample_rate.get(),
            key: self.key.load(Relaxed),
            swing: self.swing.get(),
            tremolo: (self.tremolo_l.get(), self.tremolo_r.get()),
            wah: self.wah.get(),
        }
    }

    /// Records the block's peaks; the panel reads and decays them.
    pub fn set_peaks(&self, l: f32, r: f32) {
        self.peak_l.set(self.peak_l.get().max(l));
        self.peak_r.set(self.peak_r.get().max(r));
    }

    /// Peaks since the last call.
    pub fn take_peaks(&self) -> (f32, f32) {
        let p = (self.peak_l.get(), self.peak_r.get());
        self.peak_l.set(0.0);
        self.peak_r.set(0.0);
        p
    }

    pub fn set_held(&self, is_down: impl Fn(u8) -> bool) {
        for (word, bits) in self.held.iter().enumerate() {
            let v = (0..64)
                .filter(|b| is_down((word * 64 + b) as u8))
                .fold(0u64, |v, b| v | 1 << b);
            bits.store(v, Relaxed);
        }
    }

    /// Notes held down, from any source.
    pub fn held(&self, into: &mut Vec<u8>) {
        into.clear();
        for (word, bits) in self.held.iter().enumerate() {
            let v = bits.load(Relaxed);
            into.extend(
                (0..64)
                    .filter(|b| v & (1 << b) != 0)
                    .map(|b| (word * 64 + b) as u8),
            );
        }
    }
}
