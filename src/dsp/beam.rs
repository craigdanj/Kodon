//! Vibration modes of a clamped steel bar with a lump of mass on it: a tine
//! with its tuning spring, or a reed with its blob of solder.
//!
//! A bare clamped bar rings at 1 : 6.27 : 17.5 : 34.4. The added mass pulls
//! each mode down by a different amount, depending on how much that mode
//! moves where the mass sits, and so sets where the bell-like overtones land
//! against the note. The loaded modes are found by the Rayleigh-Ritz method,
//! as sums of the bare bar's own mode shapes.

/// Bare-bar shapes the loaded modes are built from.
pub const BASIS: usize = 6;
/// Loaded modes kept.
pub const MODES: usize = 4;

/// Roots of `cos(b)·cosh(b) = -1`: the bare bar's wavenumbers × length.
const ROOTS: [f64; BASIS] = [
    1.875_104_068_711_961,
    4.694_091_132_974_175,
    7.854_757_438_237_613,
    10.995_540_734_875_467,
    14.137_168_391_046_47,
    17.278_759_532_088_237,
];

/// The bare bar's mode shapes at `x` (0 at the clamp, 1 at the tip), each
/// with a mean square of 1 along the bar, so ±2 at the tip.
pub fn basis(x: f64) -> [f64; BASIS] {
    ROOTS.map(|b| {
        let s = (b.sinh() - b.sin()) / (b.cosh() + b.cos());
        let u = b * x;
        (u.cosh() - u.cos()) - s * (u.sinh() - u.sin())
    })
}

/// The modes of one loaded bar. Each has the bar's own mass as modal mass.
#[derive(Debug, Clone, Copy)]
pub struct Bar {
    /// Frequencies relative to the first mode.
    pub ratios: [f32; MODES],
    /// Weights of the basis shapes in each mode.
    weights: [[f32; BASIS]; MODES],
}

impl Bar {
    /// A bar carrying `mass` (relative to its own) at `at` (0..=1).
    pub fn new(mass: f64, at: f64) -> Self {
        let phi = basis(at);
        // K q = w² M q with K = diag(b⁴), M = 1 + mass·φφᵀ, made symmetric:
        // K^-½ M K^-½ y = y / w²
        let mut a = [[0.0; BASIS]; BASIS];
        for i in 0..BASIS {
            for j in 0..BASIS {
                let m = f64::from(u8::from(i == j)) + mass * phi[i] * phi[j];
                a[i][j] = m / (ROOTS[i] * ROOTS[i] * ROOTS[j] * ROOTS[j]);
            }
        }
        let (values, vectors) = eigen(a);
        let mut order: [usize; BASIS] = std::array::from_fn(|i| i);
        order.sort_by(|&i, &j| values[j].total_cmp(&values[i]));
        let tip = basis(1.0);
        let first = values[order[0]];
        let mut bar = Self {
            ratios: [0.0; MODES],
            weights: [[0.0; BASIS]; MODES],
        };
        for (n, &k) in order.iter().take(MODES).enumerate() {
            bar.ratios[n] = (first / values[k]).sqrt() as f32;
            let mut q: [f64; BASIS] =
                std::array::from_fn(|i| vectors[i][k] / (ROOTS[i] * ROOTS[i]) / values[k].sqrt());
            // every mode moves the same way at the tip
            if q.iter().zip(&tip).map(|(q, t)| q * t).sum::<f64>() < 0.0 {
                q = q.map(|v| -v);
            }
            bar.weights[n] = q.map(|v| v as f32);
        }
        bar
    }

    /// Each mode's shape at the point whose [`basis`] is `at`.
    pub fn shapes(&self, at: &[f32; BASIS]) -> [f32; MODES] {
        self.weights
            .map(|w| w.iter().zip(at).map(|(w, b)| w * b).sum())
    }
}

/// Eigenvalues, and eigenvectors in columns, of a symmetric matrix (Jacobi).
fn eigen(mut a: [[f64; BASIS]; BASIS]) -> ([f64; BASIS], [[f64; BASIS]; BASIS]) {
    let mut v = [[0.0; BASIS]; BASIS];
    for (i, row) in v.iter_mut().enumerate() {
        row[i] = 1.0;
    }
    for _ in 0..40 {
        for p in 0..BASIS {
            for q in p + 1..BASIS {
                if a[p][q].abs() < 1e-300 {
                    continue;
                }
                let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
                let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
                let c = 1.0 / (t * t + 1.0).sqrt();
                let s = t * c;
                for k in 0..BASIS {
                    let (x, y) = (a[k][p], a[k][q]);
                    a[k][p] = c * x - s * y;
                    a[k][q] = s * x + c * y;
                }
                for k in 0..BASIS {
                    let (x, y) = (a[p][k], a[q][k]);
                    a[p][k] = c * x - s * y;
                    a[q][k] = s * x + c * y;
                }
                for row in &mut v {
                    let (x, y) = (row[p], row[q]);
                    row[p] = c * x - s * y;
                    row[q] = s * x + c * y;
                }
            }
        }
    }
    (std::array::from_fn(|i| a[i][i]), v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bare_bar_has_the_textbook_overtones() {
        let bar = Bar::new(0.0, 1.0);
        for (r, want) in bar.ratios.iter().zip([1.0, 6.267, 17.547, 34.386]) {
            assert!((r / want - 1.0).abs() < 1e-3, "{r} {want}");
        }
        let tip = bar.shapes(&basis(1.0).map(|v| v as f32));
        assert!(tip.iter().all(|t| (t - 2.0).abs() < 1e-3), "{tip:?}");
    }

    #[test]
    fn a_tip_mass_spreads_the_overtones() {
        // exact for a mass equal to the bar's at its tip: b = 1.2479, 4.0311
        let bar = Bar::new(1.0, 1.0);
        let want = (4.0311f32 / 1.2479).powi(2);
        assert!(
            (bar.ratios[1] / want - 1.0).abs() < 0.02,
            "{:?}",
            bar.ratios
        );
    }
}
