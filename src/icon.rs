//! The app icon (docs/logo/kodon-icon.svg), drawn in code so the window and
//! Dock can show it without an image decoder: a bell, which is what the name
//! means, in the stripes of a 1970s stage piano.

const CREAM: u32 = 0xEE_E8DA;
/// The stripes down the bell: where each starts, and its colour.
const STRIPES: [(f32, u32); 4] = [
    (0.0, CREAM),
    (232.0, 0x48_D0BE),
    (278.0, 0xF0_BE46),
    (324.0, 0xFF_7A42),
];
/// Top and bottom of the bell's body.
const BODY: (f32, f32) = (118.0, 380.0);
/// Light and shade round the bell: (x, brightness, strength).
const ROUND: [(f32, f32, f32); 4] = [
    (94.0, 0.0, 0.42),
    (210.6, 255.0, 0.20),
    (288.4, 0.0, 0.0),
    (418.0, 0.0, 0.48),
];

/// Half the bell's width at height `y`: a dome, then a flare.
fn half_width(y: f32) -> f32 {
    let t = (y - BODY.0) / (BODY.1 - BODY.0);
    if t < 0.2 {
        74.0 * (1.0 - (1.0 - t / 0.2).powi(2)).max(0.0).sqrt()
    } else {
        let u = (t - 0.2) / 0.8;
        74.0 + 26.0 * u + 58.0 * u.powi(4)
    }
}

/// Signed distance to a rounded box centred on `c`.
fn rounded(x: f32, y: f32, c: (f32, f32), half: (f32, f32), r: f32) -> f32 {
    let (qx, qy) = ((x - c.0).abs() - half.0 + r, (y - c.1).abs() - half.1 + r);
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
}

/// The icon as `n`×`n` straight-alpha RGBA.
pub fn rgba(n: u32) -> Vec<u8> {
    let k = 512.0 / n as f32; // icon units per pixel
    let cov = |d: f32| (0.5 - d / k).clamp(0.0, 1.0);
    let hex = |c: u32| [(c >> 16) as f32, ((c >> 8) & 255) as f32, (c & 255) as f32];
    let lerp = |a: [f32; 3], b: [f32; 3], t: f32| {
        [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t.clamp(0.0, 1.0))
    };
    let over = |c: &mut [f32; 3], col: [f32; 3], a: f32| *c = lerp(*c, col, a);
    let mut out = Vec::with_capacity((n * n * 4) as usize);
    for py in 0..n {
        for px in 0..n {
            let (x, y) = ((px as f32 + 0.5) * k, (py as f32 + 0.5) * k);
            let tile = rounded(x, y, (256.0, 256.0), (240.0, 240.0), 108.0);
            let mut c = lerp(hex(0x36363B), hex(0x141416), (y - 16.0) / 480.0);
            over(&mut c, [255.0; 3], 0.10 * cov((tile + 2.0).abs() - 1.0));

            // the crown it hangs from, and the clapper
            let crown = ((x - 256.0).hypot(y - 102.0) - 19.0).abs() - 5.5;
            over(&mut c, hex(CREAM), cov(crown));
            over(&mut c, hex(CREAM), cov((x - 256.0).hypot(y - 414.0) - 27.0));

            // the bell
            if y > BODY.0 && y < BODY.1 + 2.0 {
                let w = half_width(y);
                let slope = (half_width(y + 1.0) - half_width(y - 1.0)) * 0.5;
                let d = ((x - 256.0).abs() - w) / slope.hypot(1.0);
                let (_, stripe) = STRIPES
                    .iter()
                    .rfind(|s| y >= s.0)
                    .copied()
                    .unwrap_or(STRIPES[0]);
                let mut col = hex(stripe);
                for pair in ROUND.windows(2) {
                    let ((x0, _, a0), (x1, _, a1)) = (pair[0], pair[1]);
                    if x >= x0 && x < x1 {
                        let t = (x - x0) / (x1 - x0);
                        // premultiplied, as an SVG gradient looks near enough
                        let (b0, b1) = (pair[0].1 * a0, pair[1].1 * a1);
                        let a = a0 + (a1 - a0) * t;
                        let b = b0 + (b1 - b0) * t;
                        col = col.map(|v| v * (1.0 - a) + b);
                    }
                }
                over(&mut c, col, cov(d));
            }
            over(
                &mut c,
                hex(CREAM),
                cov(rounded(x, y, (256.0, 386.0), (172.0, 12.0), 12.0)),
            );
            out.extend_from_slice(&[
                c[0] as u8,
                c[1] as u8,
                c[2] as u8,
                (cov(tile) * 255.0) as u8,
            ]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn size_and_transparent_corners() {
        let px = super::rgba(64);
        assert_eq!(px.len(), 64 * 64 * 4);
        assert_eq!(px[3], 0, "corner outside the rounded square");
        assert_eq!(px[(32 * 64 + 32) * 4 + 3], 255, "centre is opaque");
    }

    /// Writes `target/looks/icon.png`.
    #[test]
    #[ignore = "writes a picture to look at"]
    fn picture() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/looks");
        std::fs::create_dir_all(&folder).unwrap();
        let (width, height) = (512, 512);
        let shot = ichos::vello::offscreen::Snapshot {
            width,
            height,
            rgba: super::rgba(512),
        };
        shot.save_png(&folder.join("icon.png")).unwrap();
    }
}
