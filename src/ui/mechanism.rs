//! A cutaway of the last key struck: the tine, reed or string swinging in
//! front of its pickup, slowed down until you can see it. The pickup can be
//! dragged, which works the voicing and distance controls.

use super::accent;
use crate::dsp::Model;
use crate::params::PianoParams;
use ichos::params::Param;
use ichos::prelude::*;
use ichos::vello::paint::{alpha, mix, shade};
use ichos::vello::skin::SurfaceKind;
use ichos::vello::{
    Align2, Color32, Id, MouseCursor, Painter, Pos2, Rect, Stroke, Ui, Vec2, note_name,
    paint_surface,
};
use std::f32::consts::{PI, TAU};

/// How the key is moving.
#[derive(Debug, Clone, Copy)]
pub struct Motion {
    pub key: u8,
    /// How far it swings: reaches of the pickup, or 0..=1 for a string.
    pub swing: f32,
    /// Seconds since the panel opened.
    pub time: f32,
    /// The key is held.
    pub down: bool,
}

/// How fast the swing is shown, turns a second.
const SLOW: f32 = 5.0;
/// Pixels to a millimetre across the pickup's gap.
const SCALE: f32 = 13.0;

const STEEL: Color32 = Color32::from_rgb(196, 200, 206);
const DARK_STEEL: Color32 = Color32::from_rgb(92, 96, 104);
const COPPER: Color32 = Color32::from_rgb(190, 108, 62);
const RUBBER: Color32 = Color32::from_rgb(58, 54, 54);
const WOOD: Color32 = Color32::from_rgb(150, 108, 70);

pub fn show(ui: &mut Ui<'_>, rect: Rect, params: &PianoParams, m: &Motion) {
    paint_surface(ui, rect, 10.0, SurfaceKind::Screen);
    let model = params.model.value();
    let grabbed = drag(ui, rect, params, model);
    let theme = ui.theme().clone();
    let label = theme.typography.label().color(theme.palette.text_dim);
    let light = accent(model);
    let mut p = ui.painter();
    p.clipped_rounded(rect.shrink(1.0), 9.0, |p| match model {
        Model::Tine => tine(p, rect, params, m, light, grabbed),
        Model::Reed => reed(p, rect, params, m, light, grabbed),
        Model::Clav => string(p, rect, params, m, light, grabbed),
    });
    p.text(
        rect.left_top() + Vec2::new(12.0, 10.0),
        Align2::LEFT_TOP,
        &note_name(m.key.into()),
        &theme.typography.heading(1.0).color(light),
    );
    p.text(
        rect.right_top() + Vec2::new(-12.0, 11.0),
        Align2::RIGHT_TOP,
        "slowed down",
        &label,
    );
}

/// Dragging the pickup; whether it's being dragged or could be.
fn drag(ui: &mut Ui<'_>, rect: Rect, params: &PianoParams, model: Model) -> bool {
    let id = Id::new("pickup");
    let drag = ui.drag_area(id, |p| rect.contains(p));
    let clav = model == Model::Clav;
    if drag.started {
        let host = ui.host();
        host.begin_edit(&params.voicing);
        if !clav {
            host.begin_edit(&params.distance);
        }
        if drag.double_clicked {
            for param in [&params.voicing, &params.distance] {
                if !clav || param.id() == params.voicing.id() {
                    host.set_param(param, param.default_normalized());
                }
            }
        }
    } else if drag.dragging && drag.delta != Vec2::ZERO {
        let host = ui.host();
        let nudge = |param: &FloatParam, by: f32| {
            host.set_param(param, (param.normalized() + by).clamp(0.0, 1.0));
        };
        match model {
            Model::Clav => nudge(&params.voicing, -drag.delta.x / 180.0),
            Model::Tine => {
                nudge(&params.voicing, drag.delta.y / (2.4 * SCALE));
                nudge(&params.distance, drag.delta.x / (4.5 * SCALE));
            }
            Model::Reed => {
                nudge(&params.voicing, -drag.delta.y / (2.0 * SCALE));
                nudge(&params.distance, drag.delta.x / (4.5 * SCALE));
            }
        }
    }
    if drag.stopped {
        let host = ui.host();
        host.end_edit(&params.voicing);
        if !clav {
            host.end_edit(&params.distance);
        }
    }
    if drag.hovered || drag.dragging {
        ui.set_cursor(if drag.dragging {
            MouseCursor::HandGrabbing
        } else {
            MouseCursor::Hand
        });
    }
    drag.hovered || drag.dragging
}

/// A bar clamped at `from`, bent so its tip is `bend` below straight.
fn bar_points(from: Pos2, length: f32, bend: f32) -> Vec<Pos2> {
    (0..=24)
        .map(|i| {
            let x = i as f32 / 24.0;
            // the first mode of a clamped bar, near enough
            let shape = x * x * (3.0 - x) / 2.0;
            from + Vec2::new(length * x, bend * shape)
        })
        .collect()
}

/// The bar's blur at the ends of its swing, and the bar itself.
fn swinging_bar(
    p: &mut Painter<'_>,
    from: Pos2,
    length: f32,
    bend: f32,
    reach: f32,
    width: f32,
    light: Color32,
) -> Vec<Pos2> {
    let (up, down) = (
        bar_points(from, length, -reach),
        bar_points(from, length, reach),
    );
    let mut fan = up.clone();
    fan.extend(down.iter().rev());
    if reach > 0.5 {
        p.polygon(&fan, alpha(light, 0.10));
        p.line_rounded(&up, Stroke::new(1.0, alpha(light, 0.45)));
        p.line_rounded(&down, Stroke::new(1.0, alpha(light, 0.45)));
    }
    let bar = bar_points(from, length, bend);
    p.line_rounded(
        &bar,
        Stroke::new(width + 1.5, Color32::from_black_alpha(170)),
    );
    p.line_rounded(&bar, Stroke::new(width, STEEL));
    let shine: Vec<Pos2> = bar
        .iter()
        .map(|q| *q - Vec2::new(0.0, width * 0.22))
        .collect();
    p.line_rounded(
        &shine,
        Stroke::new(width * 0.28, alpha(Color32::WHITE, 0.55)),
    );
    bar
}

fn block(p: &mut Painter<'_>, rect: Rect, radius: f32, color: Color32) {
    p.soft_rect(
        rect.translate(Vec2::new(0.0, 3.0)),
        radius,
        Color32::from_black_alpha(150),
        7.0,
    );
    p.rrect_gradient(rect, radius, shade(color, 0.22), shade(color, -0.25));
    p.rect_stroke(rect, radius, Stroke::new(1.0, alpha(Color32::WHITE, 0.10)));
}

/// A hammer on its stalk, its tip at `at`: up against the bar with the key
/// down, dropped back otherwise.
fn hammer(p: &mut Painter<'_>, at: Pos2, tip: Color32, down: bool) {
    let at = at + Vec2::new(0.0, if down { 13.0 } else { 26.0 });
    block(
        p,
        Rect::from_min_max(at + Vec2::new(-8.0, 13.0), at + Vec2::new(8.0, 90.0)),
        3.0,
        WOOD,
    );
    block(
        p,
        Rect::from_min_max(at + Vec2::new(-10.0, 0.0), at + Vec2::new(10.0, 15.0)),
        5.0,
        tip,
    );
}

/// Pixels the tip is from rest now, and the most it gets.
fn swing(m: &Motion, reach: f32) -> (f32, f32) {
    let most = (m.swing * reach * SCALE).min(38.0);
    (most * (TAU * SLOW * m.time).sin(), most)
}

fn tine(
    p: &mut Painter<'_>,
    rect: Rect,
    params: &PianoParams,
    m: &Motion,
    light: Color32,
    grabbed: bool,
) {
    let reach = 1.6 + 4.5 * params.distance.value();
    let y = rect.top() + rect.height() * 0.46;
    let from = Pos2::new(rect.left() + 80.0, y);
    let length = 215.0;
    // the tone bar, the fork's other half, screwed to the same block
    let bar = Rect::from_min_max(
        Pos2::new(from.x - 26.0, y - 47.0),
        Pos2::new(from.x + length * 0.92, y - 34.0),
    );
    block(p, bar, 3.0, Color32::from_rgb(150, 144, 128));
    hammer(
        p,
        Pos2::new(from.x + length * (0.80 - 0.36 * params.strike.value()), y),
        RUBBER,
        m.down,
    );
    let (bend, most) = swing(m, reach);
    let points = swinging_bar(p, from, length, bend, most, 4.0, light);
    // the tuning spring near the tip
    for i in 0..7 {
        let q = points[20] + (points[21] - points[20]) * (i as f32 * 0.42 - 1.2);
        p.line_round(
            [q + Vec2::new(-1.2, -5.5), q + Vec2::new(1.2, 5.5)],
            Stroke::new(1.8, if i % 2 == 0 { STEEL } else { DARK_STEEL }),
        );
    }
    block(
        p,
        Rect::from_min_max(
            Pos2::new(from.x - 32.0, y - 34.0),
            Pos2::new(from.x + 4.0, y + 15.0),
        ),
        4.0,
        DARK_STEEL,
    );

    // the pickup: a pole ground to a wedge, in its coil
    let tip = Pos2::new(
        from.x + length + 5.0 + reach * SCALE * 0.75,
        y + 2.4 * params.voicing.value() * SCALE,
    );
    // its field
    for i in 1..=3 {
        let r = 13.0 * i as f32 * (0.7 + 0.12 * reach);
        p.arc(
            tip,
            r,
            PI * 0.72,
            PI * 1.28,
            Stroke::new(1.2, alpha(light, 0.42 / i as f32)),
        );
    }
    pickup_body(p, tip, light, grabbed);
}

fn pickup_body(p: &mut Painter<'_>, tip: Pos2, light: Color32, grabbed: bool) {
    let pole = [
        tip + Vec2::new(0.0, -2.0),
        tip + Vec2::new(17.0, -9.0),
        tip + Vec2::new(30.0, -9.0),
        tip + Vec2::new(30.0, 9.0),
        tip + Vec2::new(17.0, 9.0),
        tip + Vec2::new(0.0, 2.0),
    ];
    p.polygon(&pole, STEEL);
    let coil = Rect::from_min_max(tip + Vec2::new(26.0, -23.0), tip + Vec2::new(72.0, 23.0));
    block(p, coil, 4.0, COPPER);
    for i in 1..11 {
        let x = coil.left() + i as f32 * coil.width() / 11.0;
        p.line_segment(
            [
                Pos2::new(x, coil.top() + 2.0),
                Pos2::new(x, coil.bottom() - 2.0),
            ],
            Stroke::new(1.0, Color32::from_black_alpha(80)),
        );
    }
    for x in [coil.left() - 2.0, coil.right() - 2.0] {
        let end = Rect::from_min_size(
            Pos2::new(x, coil.top() - 5.0),
            Vec2::new(5.0, coil.height() + 10.0),
        );
        block(p, end, 1.5, RUBBER);
    }
    if grabbed {
        p.rect_stroke(
            coil.expand2(Vec2::new(7.0, 9.0)),
            6.0,
            Stroke::new(1.5, alpha(light, 0.8)),
        );
    }
}

fn reed(
    p: &mut Painter<'_>,
    rect: Rect,
    params: &PianoParams,
    m: &Motion,
    light: Color32,
    grabbed: bool,
) {
    let gap = 0.9 + 3.4 * params.distance.value();
    let y = rect.top() + rect.height() * 0.46;
    let from = Pos2::new(rect.left() + 100.0, y);
    let length = 225.0;
    hammer(
        p,
        Pos2::new(from.x + length * (0.80 - 0.36 * params.strike.value()), y),
        Color32::from_rgb(196, 186, 164),
        m.down,
    );
    let (bend, most) = swing(m, gap);
    let points = swinging_bar(p, from, length, bend, most, 5.0, light);
    // the solder that tunes it
    if let Some(tip) = points.last() {
        p.soft_circle(
            *tip + Vec2::new(-9.0, -2.0),
            8.0,
            Color32::from_black_alpha(120),
            4.0,
        );
        p.fill_shape(
            &ichos::vello::kurbo::Ellipse::new(
                (f64::from(tip.x - 9.0), f64::from(tip.y - 3.5)),
                (10.0, 5.5),
                0.0,
            ),
            Color32::from_rgb(168, 172, 178),
        );
    }
    // the reed's base, screwed down
    let base = Rect::from_min_max(
        Pos2::new(from.x - 48.0, y - 15.0),
        Pos2::new(from.x + 6.0, y + 13.0),
    );
    block(p, base, 3.0, DARK_STEEL);
    let screw = base.center() - Vec2::new(4.0, 0.0);
    p.disc_gradient(screw, 8.0, shade(STEEL, 0.1), shade(STEEL, -0.35));
    p.line_segment(
        [screw - Vec2::new(5.0, 3.0), screw + Vec2::new(5.0, 3.0)],
        Stroke::new(2.0, DARK_STEEL),
    );

    // the charged plate: the reed swings through its slot
    let x = from.x + length + 6.0 + gap * SCALE * 0.75;
    let centre = y + (0.35 - 0.9 * params.voicing.value()) * gap * SCALE * 0.5;
    let slot = 9.0;
    for (top, bottom) in [
        (centre - 54.0, centre - slot),
        (centre + slot, centre + 54.0),
    ] {
        let plate = Rect::from_min_max(Pos2::new(x, top), Pos2::new(x + 15.0, bottom));
        p.soft_rect(plate, 3.0, alpha(light, 0.35), 12.0);
        block(p, plate, 2.0, mix(STEEL, light, 0.25));
    }
    let back = Rect::from_min_max(
        Pos2::new(x + 15.0, centre - 60.0),
        Pos2::new(x + 31.0, centre + 60.0),
    );
    block(p, back, 3.0, RUBBER);
    for i in 0..4 {
        let q = Pos2::new(x - 9.0, centre - 40.0 + i as f32 * 26.0);
        p.line_segment(
            [q - Vec2::new(3.0, 0.0), q + Vec2::new(3.0, 0.0)],
            Stroke::new(1.3, alpha(light, 0.6)),
        );
        p.line_segment(
            [q - Vec2::new(0.0, 3.0), q + Vec2::new(0.0, 3.0)],
            Stroke::new(1.3, alpha(light, 0.6)),
        );
    }
    if grabbed {
        let all = Rect::from_min_max(
            Pos2::new(x - 5.0, centre - 65.0),
            Pos2::new(x + 36.0, centre + 65.0),
        );
        p.rect_stroke(all, 6.0, Stroke::new(1.5, alpha(light, 0.8)));
    }
}

fn string(
    p: &mut Painter<'_>,
    rect: Rect,
    params: &PianoParams,
    m: &Motion,
    light: Color32,
    grabbed: bool,
) {
    let y = rect.top() + rect.height() * 0.42;
    let (yarn, bridge) = (rect.left() + 26.0, rect.right() - 34.0);
    let tangent = rect.left() + 92.0;
    let length = bridge - tangent;

    // pickups under the string, where the engine puts them
    let along = 0.55 + 0.9 * params.voicing.value();
    let mix = params.pickups.value();
    use crate::dsp::Pickups::{Bridge, Neck};
    for (at, live, name) in [(0.24, mix != Bridge, "NECK"), (0.10, mix != Neck, "BRIDGE")] {
        let x = bridge - length * at * along * 1.25;
        let body = Rect::from_center_size(Pos2::new(x, y + 46.0), Vec2::new(17.0, 44.0));
        if live {
            p.soft_rect(body, 4.0, alpha(light, 0.45), 14.0);
        }
        block(
            p,
            body,
            4.0,
            if live {
                RUBBER
            } else {
                Color32::from_rgb(38, 36, 36)
            },
        );
        let pole = Rect::from_center_size(Pos2::new(x, body.top() + 3.0), Vec2::new(9.0, 6.0));
        p.rect_filled(pole, 1.5, if live { light } else { DARK_STEEL });
        if grabbed {
            p.rect_stroke(body.expand(4.0), 6.0, Stroke::new(1.5, alpha(light, 0.8)));
        }
        let style = ichos::vello::TextStyle {
            size: 8.5,
            weight: 600.0,
            ..Default::default()
        };
        p.text(
            Pos2::new(x, body.bottom() + 11.0),
            Align2::CENTER_CENTER,
            name,
            &style.color(alpha(STEEL, 0.7)),
        );
    }

    // the anvil over the tangent
    let pressed = if m.down { 4.0 } else { 0.0 };
    let anvil = Rect::from_center_size(Pos2::new(tangent, y - 20.0), Vec2::new(26.0, 28.0));
    block(p, anvil, 3.0, DARK_STEEL);
    hammer(p, Pos2::new(tangent, y - 10.0), RUBBER, m.down);

    // the string: a blur between the ends of its swing, and where it is now
    let most = (m.swing.sqrt() * 15.0).min(15.0);
    let now = most * (TAU * SLOW * m.time).sin();
    let from = Pos2::new(tangent, y - pressed);
    let to = Pos2::new(bridge, y);
    let curve = |amount: f32| -> Vec<Pos2> {
        (0..=40)
            .map(|i| {
                let x = i as f32 / 40.0;
                from + (to - from) * x + Vec2::new(0.0, amount * (PI * x).sin())
            })
            .collect()
    };
    if most > 0.3 {
        let (up, down) = (curve(-most), curve(most));
        let mut fan = up.clone();
        fan.extend(down.iter().rev());
        p.polygon(&fan, alpha(light, 0.10));
        p.line_rounded(&up, Stroke::new(1.0, alpha(light, 0.45)));
        p.line_rounded(&down, Stroke::new(1.0, alpha(light, 0.45)));
    }
    p.line_round([Pos2::new(yarn, y), from], Stroke::new(2.4, STEEL));
    p.line_rounded(&curve(now), Stroke::new(2.4, STEEL));
    // yarn woven round the far end
    for i in 0..6 {
        let q = Pos2::new(yarn + 6.0 + i as f32 * 5.5, y);
        p.line_round(
            [q + Vec2::new(-3.0, -9.0), q + Vec2::new(3.0, 9.0)],
            Stroke::new(4.2, Color32::from_rgb(166, 60, 52)),
        );
        p.line_round(
            [q + Vec2::new(-3.4, -8.0), q + Vec2::new(1.0, 4.0)],
            Stroke::new(1.2, Color32::from_rgb(208, 104, 92)),
        );
    }
    let nut = Rect::from_center_size(to + Vec2::new(4.0, 7.0), Vec2::new(12.0, 26.0));
    block(p, nut, 2.5, STEEL);
}

/// The output's waveform, drawn to fill the screen whatever its level.
pub fn scope(ui: &mut Ui<'_>, rect: Rect, wave: &[f32], light: Color32) {
    paint_surface(ui, rect, 10.0, SurfaceKind::Screen);
    let theme = ui.theme().clone();
    let label = theme.typography.label().color(theme.palette.text_dim);
    let mut p = ui.painter();
    let inner = Rect::from_min_max(
        rect.min + Vec2::new(12.0, 36.0),
        rect.max - Vec2::new(12.0, 14.0),
    );
    for i in 0..=4 {
        let x = inner.left() + inner.width() * i as f32 / 4.0;
        p.line_segment(
            [Pos2::new(x, inner.top()), Pos2::new(x, inner.bottom())],
            Stroke::new(1.0, theme.palette.grid),
        );
    }
    let mid = inner.center().y;
    p.line_segment(
        [Pos2::new(inner.left(), mid), Pos2::new(inner.right(), mid)],
        Stroke::new(1.0, theme.palette.grid),
    );
    p.text(
        rect.left_top() + Vec2::new(12.0, 11.0),
        Align2::LEFT_TOP,
        "WAVEFORM",
        &label,
    );
    let peak = wave.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    if wave.len() < 2 || peak < 1e-4 {
        return;
    }
    // quiet notes fill the screen too, down to where they're fading out
    let gain = inner.height() * 0.5 / peak.max(0.01);
    let columns = (inner.width() as usize).min(wave.len());
    let points: Vec<Pos2> = (0..columns)
        .map(|c| {
            let t = c as f32 / (columns - 1).max(1) as f32;
            let at = t * (wave.len() - 1) as f32;
            let i = (at as usize).min(wave.len() - 2);
            let v = wave[i] + (wave[i + 1] - wave[i]) * (at - i as f32);
            Pos2::new(inner.left() + inner.width() * t, mid - v * gain)
        })
        .collect();
    p.glow_curve(&points, 1.6, shade(light, 0.15), 5.0);
}
