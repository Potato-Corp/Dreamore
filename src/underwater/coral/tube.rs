//! Трубчатый коралл: пучки полых трубок разной высоты с раструбом. Стенка — тело вращения по
//! профилю: снаружи вверх, раструб с загнутой губой (акцент), внутрь и вниз — видно нутро.
//! Формы: «орган» (тесный пучок), букет (трубки расходятся и гнутся), бочонки (мало, но широкие).

use super::super::decor_mesh::Geo;
use super::kit::{Ctx, noise};
use bevy::prelude::*;
use std::f32::consts::TAU;

pub const SHAPES: u32 = 3;

/// Профиль трубки: (доля радиуса, доля высоты, акцент). Снаружи вверх, губа, внутрь вниз.
const PROFILE: [(f32, f32, f32); 11] = [
    (1.10, -0.05, 0.0),
    (1.00, 0.30, 0.0),
    (0.94, 0.66, 0.0),
    (1.00, 0.86, 0.0),
    (1.22, 0.96, 0.6),
    (1.36, 1.01, 1.0),
    (1.26, 1.045, 1.0),
    (1.04, 1.02, 1.0),
    (0.84, 0.95, 0.4),
    (0.78, 0.72, 0.0),
    (0.74, 0.45, 0.0),
];

/// Трубка от `at`: ось `axis` (гнётся к `bend` к верху), радиус `r`, высота `h`, раструб `flare`.
#[allow(clippy::too_many_arguments)]
fn tube(g: &mut Geo, c: &Ctx, at: Vec3, axis: Vec3, bend: Vec3, r: f32, h: f32, flare: f32, sides: usize, off: Vec3) {
    let n = PROFILE.len() - 1;
    let a = axis.normalize_or(Vec3::Y);
    let ph = off.z;
    g.grid(sides, n, true, false, |u, v| {
        let (pr, py, acc) = PROFILE[((v * n as f32).round() as usize).min(n)];
        let s = py.max(0.0);
        // Ось: прямая + изгиб по квадрату; рамка от касательной.
        let c0 = at + a * h * py + bend * h * s * s;
        let t = (a + bend * 2.0 * s).normalize_or(Vec3::Y);
        let x = (Vec3::X - t * t.x).normalize_or(Vec3::Z);
        let y = t.cross(x);
        let ang = u * TAU;
        let lip = if py > 0.85 { 1.0 + (flare - 1.0) * ((pr - 1.0) / 0.36).clamp(0.0, 1.0) } else { 1.0 };
        let wob = 1.0 + 0.08 * noise(Vec3::new(ang.cos(), ang.sin(), py * 2.0) * 1.5 + off) + if py > 0.9 { 0.06 * (ang * 5.0 + ph).sin() } else { 0.0 };
        let rr = r * pr * lip * wob;
        (c0 + (x * ang.cos() + y * ang.sin()) * rr, c.tip(acc))
    });
}

pub fn build(g: &mut Geo, c: &mut Ctx) -> f32 {
    let s = c.s;
    let off = c.seed;
    // (трубок, радиус, высота от/до, разброс оснований, наклон, раструб, граней)
    let (n, r, hl, hh, area, lean, flare, sides) = match c.shape {
        0 => (5 + (c.range(0.0, 2.0) as usize), 0.065, 0.22, 0.55, 0.14, 0.12, 1.3, 10),
        1 => (5 + (c.range(0.0, 2.0) as usize), 0.055, 0.3, 0.6, 0.09, 0.55, 1.4, 9),
        _ => (2 + (c.range(0.0, 2.0) as usize), 0.13, 0.24, 0.42, 0.15, 0.18, 1.2, 14),
    };
    // Общая подошва — бугор, в который уходят трубки.
    let foot = Vec3::new(area + r * 1.5, 0.06, area + r * 1.5) * s;
    let (pal, tint) = (c.pal, c.tint);
    g.blob(Vec3::new(0.0, 0.0, 0.0), foot, 4, 12, -0.2, |d| 1.0 + 0.25 * noise(d * 2.0 + off), |_| super::super::shape::Paint::new(pal).tint(tint));
    let a0 = c.range(0.0, TAU);
    let mut top: f32 = 0.0;
    for k in 0..n {
        let a = a0 + TAU * k as f32 / n as f32 + c.range(-0.4, 0.4);
        let dist = if k == 0 { 0.0 } else { area * s * c.range(0.45, 1.0) };
        let out = Vec3::new(a.cos(), 0.0, a.sin());
        let at = out * dist;
        // Центральные выше, крайние ниже.
        let h = s * if k == 0 { hh } else { c.range(hl, hh * 0.9) };
        let axis = Vec3::Y + out * lean * c.range(0.5, 1.0) * if k == 0 { 0.2 } else { 1.0 };
        let bend = out * lean * 0.25 * c.range(0.0, 1.0);
        let rr = r * s * c.range(0.8, 1.2);
        let o = off + Vec3::splat(k as f32 * 1.9);
        tube(g, c, at, axis, bend, rr, h, flare, sides, o);
        top = top.max(h * 1.05);
    }
    top
}
