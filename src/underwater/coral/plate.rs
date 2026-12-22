//! Пластинчатые кораллы: тонкие волнистые листы ярусами, чуть чашей, края в оборках и светлее.
//! Формы: ярусы тарелок, кубок-«роза», столик на ножке, «салат» из вертикальных лепестков.
//! Лист — линза из двух поверхностей (сверху толще к центру, к краю сходится в ноль).

use super::super::decor_mesh::Geo;
use super::kit::{Ctx, curve, noise, smooth};
use bevy::prelude::*;
use std::f32::consts::TAU;

pub const SHAPES: u32 = 4;

/// Тарелка: центр `at`, радиус `rad`, чаша `cup` (подъём края в долях радиуса), оборки `k` волн
/// высотой `amp`, наклон `tilt`, толщина в центре `thick`.
#[allow(clippy::too_many_arguments)]
fn plate(g: &mut Geo, c: &Ctx, at: Vec3, rad: f32, cup: f32, k: f32, amp: f32, tilt: Quat, thick: f32, nu: usize, off: Vec3) {
    let ph = off.x;
    let outline = |a: f32| 1.0 + 0.26 * noise(Vec3::new(a.cos(), a.sin(), 0.0) * 1.6 + off) + 0.08 * (a * 3.0 + ph).sin();
    let surf = |u: f32, v: f32, side: f32| {
        let a = u * TAU;
        let rr = rad * outline(a) * v;
        let wave = amp * rad * (a * k + ph).sin() * v.powf(2.2) + 0.35 * amp * rad * (a * (k * 2.0 + 1.0) - ph).sin() * v.powi(3);
        let y = cup * rad * v * v + wave + side * thick * (1.0 - v * v);
        at + tilt * Vec3::new(a.cos() * rr, y, a.sin() * rr)
    };
    g.grid(nu, 5, true, false, |u, v| (surf(u, v, 0.5), c.paint(smooth(0.78, 0.9, v))));
    g.grid(nu, 2, true, true, |u, v| (surf(u, v, -0.5), c.paint(smooth(0.92, 1.0, v))));
}

/// Кубок: стенка вращения от узкого низа к широкому краю с крупными волнами.
#[allow(clippy::too_many_arguments)]
fn cup(g: &mut Geo, c: &Ctx, at: Vec3, r0: f32, r1: f32, h: f32, k: f32, amp: f32, nu: usize, off: Vec3) {
    let ph = off.y;
    g.grid(nu, 6, true, false, |u, v| {
        let a = u * TAU;
        let flare = v.powf(1.6);
        let rr = (r0 + (r1 - r0) * flare) * (1.0 + 0.12 * noise(Vec3::new(a.cos(), a.sin(), v) + off));
        let wave = amp * (a * k + ph).sin() * v.powi(3);
        let y = h * v + wave;
        let lean = (1.0 + wave / h.max(0.01) * 0.6) * rr;
        (at + Vec3::new(a.cos() * lean, y, a.sin() * lean), c.paint(smooth(0.8, 0.92, v)))
    });
}

/// Ножка: короткая, толстая, с расширением у песка.
fn stalk(g: &mut Geo, c: &mut Ctx, from: Vec3, to: Vec3, r: f32) {
    let d = to - from;
    let path = curve(&mut c.r, from, d, d.length(), 3, Vec3::ZERO, 0.05);
    g.sweep(&path, 7, false, true, |t| r * (1.0 + 0.6 * (1.0 - t).powi(3)), |_, _| c.paint(0.0));
}

pub fn build(g: &mut Geo, c: &mut Ctx) -> f32 {
    let s = c.s;
    let off = c.seed;
    match c.shape {
        0 => {
            // Ярусы: снизу шире, выше меньше, смещены и наклонены.
            let n = 3 + (c.range(0.0, 1.5) as usize);
            let mut top: f32 = 0.0;
            let a0 = c.range(0.0, TAU);
            let base = Vec3::new(0.0, -0.02, 0.0);
            for k in 0..n {
                let f = k as f32 / n as f32;
                let a = a0 + k as f32 * 2.1;
                let at = Vec3::new(a.cos(), 0.0, a.sin()) * 0.15 * s * (1.0 - f) + Vec3::Y * (0.1 + 0.5 * f) * s;
                let rad = (0.36 - 0.17 * f) * s * c.range(0.85, 1.1);
                let tilt = Quat::from_rotation_x(c.range(-0.35, 0.35)) * Quat::from_rotation_z(c.range(-0.35, 0.35));
                stalk(g, c, base + (at - base) * 0.1, at, 0.035 * s);
                plate(g, c, at, rad, 0.32, 7.0 + k as f32, 0.09, tilt, 0.03 * s, 22, off + Vec3::splat(k as f32 * 2.7));
                top = top.max(at.y + rad * 0.4);
            }
            top
        }
        1 => {
            // «Роза»: два кубка, внутренний выше и уже, края волнами.
            let h = 0.4 * s * c.range(0.85, 1.15);
            cup(g, c, Vec3::new(0.0, -0.03, 0.0), 0.07 * s, 0.42 * s, h, 5.0, 0.08 * s, 26, off);
            cup(g, c, Vec3::new(0.03 * s, -0.02, 0.0), 0.05 * s, 0.24 * s, h * 1.12, 4.0, 0.06 * s, 20, off + Vec3::splat(5.0));
            h * 1.25
        }
        2 => {
            // Столик: широкий почти плоский верх на толстой ножке и меньшая тарелка ниже.
            let at = Vec3::Y * 0.46 * s * c.range(0.9, 1.1);
            stalk(g, c, Vec3::new(0.0, -0.03, 0.0), at, 0.06 * s);
            let tilt = Quat::from_rotation_x(c.range(-0.12, 0.12));
            plate(g, c, at, 0.5 * s, 0.24, 9.0, 0.08, tilt, 0.04 * s, 28, off);
            // Ниже — две тарелки поменьше, торчат из-под края в разные стороны.
            let a = c.range(0.0, TAU);
            for (k, (dy, rr)) in [(0.24, 0.3), (0.12, 0.22)].into_iter().enumerate() {
                let b = a + k as f32 * 2.4;
                let lo = Vec3::new(b.cos() * 0.2 * s, dy * s, b.sin() * 0.2 * s);
                let t = Quat::from_rotation_arc(Vec3::Y, Vec3::new(b.cos() * 0.35, 1.0, b.sin() * 0.35).normalize());
                stalk(g, c, Vec3::new(0.0, -0.02, 0.0), lo, 0.03 * s);
                plate(g, c, lo, rr * s, 0.28, 8.0, 0.08, t, 0.03 * s, 18, off + Vec3::splat(3.0 + k as f32));
            }
            at.y + 0.1 * s
        }
        _ => {
            // «Салат»: изогнутые вертикальные лепестки вокруг центра.
            let n = 5 + (c.range(0.0, 2.0) as usize);
            let a0 = c.range(0.0, TAU);
            let mut top: f32 = 0.0;
            for k in 0..n {
                let a = a0 + TAU * k as f32 / n as f32 + c.range(-0.25, 0.25);
                let w = c.range(0.9, 1.4);
                let h = 0.42 * s * c.range(0.7, 1.15);
                let r = 0.08 * s * c.range(0.6, 1.4);
                let ph = c.range(0.0, TAU);
                let curl = c.range(0.6, 1.0);
                g.grid(8, 5, false, false, |u, v| {
                    let b = a + (u - 0.5) * w;
                    let rr = r + v * h * 0.55 * curl;
                    let wave = 0.06 * s * (u * 9.0 + ph).sin() * v.powi(2);
                    let rad = Vec3::new(b.cos(), 0.0, b.sin());
                    let p = rad * (rr + wave) + Vec3::Y * (v * h * (1.0 - 0.25 * (u - 0.5).powi(2) * 4.0) - 0.03);
                    (p, c.paint(smooth(0.8, 0.92, v)))
                });
                top = top.max(h);
            }
            top
        }
    }
}
