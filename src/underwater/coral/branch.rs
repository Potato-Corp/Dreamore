//! Ветвистый коралл (акропора, «олений рог»): ветки рекурсивно сужаются, концы скруглены
//! и светлее (акцент), углы неровные. Формы: рога, густой куст, раскидистый «столик».

use super::super::decor_mesh::Geo;
use super::kit::{Ctx, along, curve, deflect, smooth};
use bevy::prelude::*;
use std::f32::consts::TAU;

pub const SHAPES: u32 = 3;

pub fn build(g: &mut Geo, c: &mut Ctx) -> f32 {
    let s = c.s;
    // (стволов, раскрытие, длина, толщина, глубина ветвления, тяга вверх)
    let (trunks, spread, len, rad, depth, up) = match c.shape {
        0 => (3, 0.5, 0.26, 0.075, 2, 0.9),
        1 => (6 + (c.range(0.0, 2.5) as usize), 1.0, 0.17, 0.052, 1, 1.3),
        _ => (3, 2.0, 0.27, 0.068, 2, 1.6),
    };
    // Основание: низкий бугор, из которого растут стволы.
    let foot = Vec3::new(0.12, 0.06, 0.12) * s * if c.shape == 1 { 1.4 } else { 1.0 };
    let (pal, tint, seed) = (c.pal, c.tint, c.seed);
    g.blob(Vec3::new(0.0, 0.01, 0.0), foot, 4, 10, -0.3, |d| 1.0 + 0.2 * super::kit::noise(d * 2.0 + seed), |_| super::super::shape::Paint::new(pal).tint(tint));
    let a0 = c.range(0.0, TAU);
    let mut top: f32 = 0.0;
    for k in 0..trunks {
        let a = a0 + TAU * (k as f32 + c.range(-0.3, 0.3)) / trunks as f32;
        let sp = spread * c.range(0.75, 1.25);
        let dir = Vec3::new(a.cos() * sp, 1.0, a.sin() * sp).normalize();
        let start = Vec3::new(a.cos(), 0.0, a.sin()) * foot.x * 0.4 + Vec3::Y * foot.y * 0.5;
        let l = len * s * c.range(0.8, 1.2);
        let r = rad * s * c.range(0.85, 1.15);
        top = top.max(limb(g, c, start, dir, l, r, depth, up));
    }
    top
}

/// Ветка и её дети. Возвращает высоту самой высокой точки.
#[allow(clippy::too_many_arguments)]
fn limb(g: &mut Geo, c: &mut Ctx, start: Vec3, dir: Vec3, len: f32, rad: f32, depth: u32, up: f32) -> f32 {
    let end = depth == 0;
    let n = match depth {
        0 => 2,
        1 => 3,
        _ => 4,
    };
    let wob = 0.12;
    let path = curve(&mut c.r, start, dir, len, n, Vec3::Y * up, wob);
    let sides = match depth {
        0 | 1 => 5,
        _ => 6,
    };
    let narrow = if end { 0.25 } else { 0.22 };
    g.sweep(&path, sides, false, true, |t| rad * (1.0 - narrow * t), |t, _| if end { c.tip(smooth(0.4, 0.75, t)) } else { c.paint(0.0) });
    let mut top = path.iter().fold(0.0f32, |m, p| m.max(p.y));
    if !end {
        let kids = if c.range(0.0, 1.0) < 0.2 { 3 } else { 2 };
        let spin0 = c.range(0.0, TAU);
        for k in 0..kids {
            let t = if k == 0 { 1.0 } else { c.range(0.45, 0.85) };
            let (at, d) = along(&path, t);
            let ang = c.range(0.35, 0.75);
            let nd = deflect(d, ang, spin0 + TAU * k as f32 / kids as f32 + c.range(-0.4, 0.4));
            let r = rad * (1.0 - 0.3 * t) * 0.82;
            let l = len * c.range(0.6, 0.85);
            top = top.max(limb(g, c, at - d * r * 0.5, nd, l, r, depth - 1, up));
        }
    }
    top
}
