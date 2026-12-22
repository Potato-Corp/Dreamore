//! Мозговик и глыбовые кораллы: бугристое тело с извилистыми бороздами (изолинии шума —
//! лабиринт, как у настоящего мозговика). Борозды вдавлены и окрашены акцентом (тёмным).
//! Формы: купол, бугристая глыба, сросшиеся купола, плоская подушка. Низ утоплен в песок.

use super::super::decor_mesh::Geo;
use super::kit::{Ctx, fbm, smooth};
use bevy::prelude::*;
use std::f32::consts::TAU;

pub const SHAPES: u32 = 4;

/// Один купол: полуоси `r`, `lumps` — крупные бугры, `k` — частота борозд, `deep` — их глубина.
#[allow(clippy::too_many_arguments)]
fn dome(g: &mut Geo, c: &Ctx, at: Vec3, r: Vec3, rings: usize, sides: usize, lumps: f32, k: f32, deep: f32, off: Vec3) {
    let floor = -0.25;
    let ridge = |d: Vec3| (fbm(d * 1.5 + off, 3) * k).sin();
    let shape = |d: Vec3| {
        let st = ridge(d);
        // Гребни округлые, борозды узкие и глубже.
        let groove = smooth(-0.35, -0.9, st);
        1.0 + lumps * fbm(d * 1.1 + off * 0.7, 2) + deep * (0.35 * st - groove)
    };
    let (pal, tint) = (c.pal, c.tint);
    // Центр так, чтобы срез (floor) лёг чуть ниже песка.
    let center = at + Vec3::Y * (-floor * r.y - 0.03 * r.y.max(0.1));
    g.blob(center, r, rings, sides, floor, shape, |d| {
        let st = ridge(d);
        let a = if st < -0.4 { 1.0 } else { 0.0 };
        super::super::shape::Paint::new(pal).accent(a).tint(tint)
    });
}

pub fn build(g: &mut Geo, c: &mut Ctx) -> f32 {
    let s = c.s;
    let off = c.seed;
    match c.shape {
        0 => {
            let r = Vec3::new(c.range(0.36, 0.44), c.range(0.36, 0.44), c.range(0.33, 0.42)) * s;
            dome(g, c, Vec3::ZERO, r, 16, 32, 0.12, 14.0, 0.11, off);
            r.y * 1.25
        }
        1 => {
            let r = Vec3::new(c.range(0.42, 0.5), c.range(0.4, 0.5), c.range(0.38, 0.46)) * s;
            dome(g, c, Vec3::ZERO, r, 16, 30, 0.24, 20.0, 0.07, off);
            r.y * 1.3
        }
        2 => {
            let n = 3;
            let a0 = c.range(0.0, TAU);
            let mut top: f32 = 0.0;
            for k in 0..n {
                let a = a0 + TAU * k as f32 / n as f32 + c.range(-0.3, 0.3);
                let big = if k == 0 { 1.0 } else { c.range(0.55, 0.8) };
                let r = Vec3::new(0.26, 0.27, 0.25) * s * big;
                let at = if k == 0 { Vec3::ZERO } else { Vec3::new(a.cos(), 0.0, a.sin()) * 0.28 * s };
                dome(g, c, at, r, 11, 22, 0.14, 13.0, 0.1, off + Vec3::splat(k as f32 * 3.1));
                top = top.max(r.y * 1.25);
            }
            top
        }
        _ => {
            let r = Vec3::new(c.range(0.5, 0.6), c.range(0.24, 0.29), c.range(0.45, 0.55)) * s;
            dome(g, c, Vec3::ZERO, r, 14, 34, 0.15, 16.0, 0.11, off);
            r.y * 1.3
        }
    }
}
