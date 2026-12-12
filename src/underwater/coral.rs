//! Кораллы: ветки, трубки, «мозг», веер, столик. Треть светится: вершины несут glow, шейдер
//! не даёт им темнеть ниже этой ступени (как у CrystalMaterial) и чуть пульсирует.

use super::decor_mesh::{Geo, place};
use super::placement::Inst;
use crate::nature::models::Rng;
use bevy::prelude::*;

const COLORS: [[f32; 3]; 6] = [[0.94, 0.36, 0.42], [0.98, 0.60, 0.26], [0.80, 0.34, 0.72], [0.94, 0.80, 0.36], [0.42, 0.40, 0.80], [0.90, 0.52, 0.62]];
const GLOWS: [[f32; 3]; 4] = [[0.25, 0.95, 0.90], [0.45, 0.60, 1.0], [0.95, 0.40, 0.95], [0.45, 1.0, 0.50]];

pub fn glows(i: &Inst) -> bool {
    (i.variant / 8).is_multiple_of(3)
}

pub fn build(g: &mut Geo, i: &Inst, at: Vec3) {
    let mut r = Rng::new(i.variant as u64 * 4021 + 5);
    r.next();
    let lit = glows(i);
    let c = if lit { GLOWS[i.variant as usize / 24 % GLOWS.len()] } else { COLORS[i.variant as usize / 24 % COLORS.len()] };
    let body = if lit { c.map(|v| v * 0.45) } else { c };
    let tip = if lit { c } else { c.map(|v| (v * 1.2 + 0.08).min(1.0)) };
    let phase = r.next();
    let (dim, hot) = if lit { (0.35, 0.95) } else { (0.0, 0.0) };
    g.tag = [0.0, phase];
    let q = place(i);
    let s = i.size;
    match i.variant % 5 {
        0 => {
            for _ in 0..3 {
                let a = r.range(0.0, std::f32::consts::TAU);
                let dir = q * Vec3::new(a.cos() * 0.55, 1.0, a.sin() * 0.55).normalize();
                branch(g, &mut r, at, dir, 0.34 * s, 0.06 * s, 3, (body, dim), (tip, hot));
            }
        }
        1 => {
            for _ in 0..5 {
                let off = q * Vec3::new(r.range(-0.2, 0.2), 0.0, r.range(-0.2, 0.2)) * s;
                let top = at + off * 1.3 + Vec3::Y * r.range(0.3, 0.75) * s;
                let w = r.range(0.06, 0.1) * s;
                g.glow = dim;
                g.tube(at + off, top, w * 0.8, w, 6, body, body);
                g.glow = hot;
                g.tube(top, top + Vec3::Y * 0.03, w * 1.12, w * 0.7, 6, tip, tip.map(|v| v * 0.4));
            }
        }
        2 => {
            g.glow = dim.max(hot * 0.5);
            let rr = Vec3::new(0.34, 0.27, 0.34) * s;
            g.ball(at, rr, 7, 10, -0.2, |d| if (d.x * 7.0 + (d.z * 6.0).sin() * 1.6).sin() > 0.1 { tip } else { body });
        }
        3 => {
            // Веер: плоская сетка лучей.
            let side = q * Vec3::X;
            for k in -3..=3 {
                let a = k as f32 * 0.24;
                let dir = (q * Vec3::Y) * a.cos() + side * a.sin();
                let end = at + dir * (0.75 - 0.05 * (k as f32).abs()) * s;
                g.glow = dim;
                g.tube(at, at.lerp(end, 0.6), 0.035 * s, 0.024 * s, 4, body, body);
                g.glow = hot;
                g.tube(at.lerp(end, 0.6), end, 0.024 * s, 0.012 * s, 4, tip, tip);
                if k < 3 {
                    let b = (k + 1) as f32 * 0.24;
                    let next = (q * Vec3::Y) * b.cos() + side * b.sin();
                    for t in [0.3, 0.48, 0.64] {
                        g.glow = dim;
                        g.tube(at + dir * t * s, at + next * (t + 0.02) * s, 0.014 * s, 0.014 * s, 3, body, body);
                    }
                }
            }
        }
        _ => {
            // Столики ярусами.
            let mut base = at;
            for k in 0..3 {
                let top = base + q * Vec3::Y * 0.2 * s + q * Vec3::new(r.range(-0.1, 0.1), 0.0, r.range(-0.1, 0.1));
                let w = (0.42 - 0.1 * k as f32) * s;
                g.glow = dim;
                g.tube(base, top, 0.06 * s, 0.09 * s, 5, body, body);
                g.tube(top, top + q * Vec3::Y * 0.05 * s, w * 0.7, w, 8, body, body);
                g.glow = hot;
                g.tube(top + q * Vec3::Y * 0.05 * s, top + q * Vec3::Y * 0.065 * s, w, w * 0.9, 8, tip, tip);
                base = top;
            }
        }
    }
    g.glow = 0.0;
    g.tag = [0.0; 2];
}

type Tone = ([f32; 3], f32);

#[allow(clippy::too_many_arguments)]
fn branch(g: &mut Geo, r: &mut Rng, at: Vec3, dir: Vec3, len: f32, w: f32, left: u32, body: Tone, tip: Tone) {
    let end = at + dir * len;
    let (c, glow) = if left == 1 { tip } else { body };
    g.glow = glow;
    g.tube(at, end, w, w * 0.7, 5, c, tip.0);
    if left > 1 {
        for _ in 0..2 {
            let d = (dir + Vec3::new(r.range(-0.7, 0.7), r.range(0.0, 0.5), r.range(-0.7, 0.7))).normalize_or(Vec3::Y);
            branch(g, r, end, d, len * 0.7, w * 0.7, left - 1, body, tip);
        }
    }
}
