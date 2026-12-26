//! The sound of the machine itself: keys bottoming out, hammers dropping back
//! and dampers landing, heard through the case.

use super::Rng;
use ichos::dsp::{FilterMode, Svf};

#[derive(Debug, Clone)]
pub struct Mechanics {
    rng: Rng,
    thump: f32,
    click: f32,
    thump_fall: f32,
    click_fall: f32,
    case: Svf,
    board: Svf,
    felt: Svf,
}

impl Mechanics {
    pub fn new(sample_rate: f32) -> Self {
        let filter = |hz, q| {
            let mut f = Svf::new(FilterMode::BandPass);
            f.set(hz, q, f64::from(sample_rate));
            f
        };
        Self {
            rng: Rng::new(0xC0D0),
            thump: 0.0,
            click: 0.0,
            thump_fall: (-1.0 / (0.022 * sample_rate)).exp(),
            click_fall: (-1.0 / (0.004 * sample_rate)).exp(),
            case: filter(115.0, 2.5),
            board: filter(290.0, 2.0),
            felt: filter(2_300.0, 0.7),
        }
    }

    pub fn reset(&mut self) {
        self.thump = 0.0;
        self.click = 0.0;
        self.case.reset();
        self.board.reset();
        self.felt.reset();
    }

    /// A key going down at `velocity`, 0..=1.
    pub fn press(&mut self, velocity: f32) {
        self.thump = (self.thump + 0.3 + 0.7 * velocity).min(2.0);
        self.click = (self.click + 0.5 * velocity).min(1.0);
    }

    /// A key coming up and its damper landing.
    pub fn lift(&mut self) {
        self.thump = (self.thump + 0.22).min(2.0);
        self.click = (self.click + 0.25).min(1.0);
    }

    pub fn is_active(&self) -> bool {
        self.thump > 1e-4
    }

    #[inline]
    pub fn next(&mut self) -> f32 {
        if !self.is_active() {
            return 0.0;
        }
        let n = self.rng.bipolar();
        self.thump *= self.thump_fall;
        self.click *= self.click_fall;
        let low = n * self.thump;
        self.case.process(low) * 0.9
            + self.board.process(low) * 0.35
            + self.felt.process(n * self.click) * 0.18
    }
}
