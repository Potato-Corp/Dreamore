//! Мягкие кораллы и актинии: пучок мягких пальцевидных лопастей, кончики толще и светлее.
//! Качаются в шейдере (Paint.data: вес по высоте, фаза), основание неподвижно.
//! Формы: «пальцы» (кожистый коралл), «деревце» с шишковатой кроной, актиния со щупальцами.

use super::super::decor_mesh::Geo;
use super::kit::{Ctx, along, curve, deflect, noise, smooth};
use bevy::prelude::*;
use std::f32::consts::TAU;

pub const SHAPES: u32 = 3;

/// Лопасть: мягкая сосиска, к концу чуть толще, конец круглый и светлее.
#[allow(clippy::too_many_arguments)]
fn lobe(g: &mut Geo, c: &mut Ctx, at: Vec3, dir: Vec3, len: f32, r: f32, club: f32, sides: usize) -> Vec<Vec3> {
    let path = curve(&mut c.r, at, dir, len, 4, Vec3::Y * 0.5, 0.1);
    g.sweep(&path, sides, false, true, |t| r * (1.0 - 0.25 * t + club * smooth(0.55, 1.0, t)), |t, _| c.tip(smooth(0.62, 0.9, t)));
    path
}

pub fn build(g: &mut Geo, c: &mut Ctx) -> f32 {
    let s = c.s;
    let off = c.seed;
    let (pal, tint) = (c.pal, c.tint);
    let foot_paint = move |_: Vec3| super::super::shape::Paint::new(pal).tint(tint);
    let mut top: f32 = 0.0;
    match c.shape {
        0 => {
            // Пальцы из общей подошвы, центральные выше.
            let foot = Vec3::new(0.2, 0.08, 0.18) * s;
            g.blob(Vec3::ZERO, foot, 5, 12, -0.2, |d| 1.0 + 0.2 * noise(d * 2.0 + off), foot_paint);
            let n = 10 + (c.range(0.0, 4.0) as usize);
            for _ in 0..n {
                let a = c.range(0.0, TAU);
                let d = c.range(0.0, 1.0).sqrt();
                let at = Vec3::new(a.cos() * foot.x, 0.0, a.sin() * foot.z) * d * 0.8 + Vec3::Y * foot.y * 0.5;
                let dir = Vec3::new(a.cos() * d * 0.7, 1.0, a.sin() * d * 0.7);
                let len = s * c.range(0.26, 0.42) * (1.15 - 0.4 * d);
                let r = s * c.range(0.042, 0.056);
                let p = lobe(g, c, at, dir, len, r, 0.25, 6);
                top = top.max(p.iter().fold(0.0f32, |m, q| m.max(q.y)));
            }
        }
        1 => {
            // Деревце: мясистый ствол делится, крона из коротких шишковатых лопастей.
            let trunks = 2 + (c.range(0.0, 1.99) as usize);
            let a0 = c.range(0.0, TAU);
            for k in 0..trunks {
                let a = a0 + TAU * k as f32 / trunks as f32;
                let dir = Vec3::new(a.cos() * 0.35, 1.0, a.sin() * 0.35);
                let len = s * c.range(0.28, 0.38);
                let r0 = 0.06 * s;
                let path = curve(&mut c.r, Vec3::new(0.0, -0.03, 0.0), dir, len, 4, Vec3::ZERO, 0.08);
                g.sweep(&path, 8, false, true, |t| r0 * (1.0 - 0.35 * t + 0.4 * (1.0 - t).powi(4)), |_, _| c.paint(0.0));
                let buds = 5 + (c.range(0.0, 2.0) as usize);
                for b in 0..buds {
                    let t = 0.45 + 0.55 * (b as f32 + 0.5) / buds as f32;
                    let (at, d) = along(&path, t);
                    let nd = deflect(d, c.range(0.5, 1.0), c.range(0.0, TAU));
                    let l = s * c.range(0.09, 0.15);
                    let p = lobe(g, c, at, nd, l, 0.03 * s, 0.45, 6);
                    top = top.max(p.iter().fold(0.0f32, |m, q| m.max(q.y)));
                }
            }
        }
        _ => {
            // Актиния: толстая колонна, на диске два кольца щупалец, загнутых наружу.
            let h = s * c.range(0.12, 0.18);
            let rc = s * c.range(0.09, 0.12);
            let col = curve(&mut c.r, Vec3::new(0.0, -0.03, 0.0), Vec3::Y, h + 0.03, 3, Vec3::ZERO, 0.04);
            g.sweep(&col, 10, false, false, |t| rc * (1.15 - 0.2 * t + 0.1 * (t * 6.0).sin()), |_, _| c.paint(0.0));
            let disc = *col.last().unwrap_or(&Vec3::ZERO);
            // Ротовой диск — плоский бугорок с акцентом.
            g.blob(disc - Vec3::Y * 0.01, Vec3::new(rc, 0.03 * s, rc), 4, 10, -0.6, |_| 1.0, move |d| super::super::shape::Paint::new(pal).tint(tint).accent(if d.y > 0.7 { 1.0 } else { 0.0 }));
            let n = 14;
            for k in 0..n {
                let ring = k % 2;
                let a = TAU * k as f32 / n as f32 + c.range(-0.12, 0.12);
                let out = Vec3::new(a.cos(), 0.0, a.sin());
                let at = disc + out * rc * if ring == 0 { 0.9 } else { 0.55 };
                let dir = out * if ring == 0 { 1.1 } else { 0.45 } + Vec3::Y;
                let len = s * c.range(0.16, 0.26) * if ring == 0 { 1.0 } else { 0.85 };
                let path = curve(&mut c.r, at, dir, len, 4, out * 1.2 - Vec3::Y * 0.3, 0.1);
                let r = 0.016 * s;
                g.sweep(&path, 5, false, true, |t| r * (1.0 - 0.55 * t), |t, _| c.tip(smooth(0.55, 0.85, t)));
                top = top.max(path.iter().fold(0.0f32, |m, q| m.max(q.y)));
            }
        }
    }
    top
}
