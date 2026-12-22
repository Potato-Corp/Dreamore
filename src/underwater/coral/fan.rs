//! Морской веер (горгонария): плоская, чуть выгнутая сетка тонких веточек на короткой ножке.
//! Без прозрачных текстур — сетка из настоящих трубочек: лучи от ножки и косые перемычки
//! «ромбиком». Формы: широкий веер, высокое «весло», ветвистый куст в плоскости, двойной веер.

use super::super::decor_mesh::Geo;
use super::kit::{Ctx, curve, smooth};
use bevy::prelude::*;
use std::f32::consts::TAU;

pub const SHAPES: u32 = 4;

/// Сетка веера в своей плоскости (X — вбок, Y — вверх, выгиб по Z). `spread` — полуугол,
/// `rad` — высота, `rays`/`rows` — лучи и ряды перемычек.
#[allow(clippy::too_many_arguments)]
fn net(g: &mut Geo, c: &mut Ctx, root: Vec3, q: Quat, spread: f32, rad: f32, rays: usize, rows: usize, curv: f32) -> f32 {
    let s = c.s;
    // Узлы сетки с лёгким разбросом.
    let mut node = vec![vec![Vec3::ZERO; rows + 1]; rays];
    let ph = c.range(0.0, TAU);
    for (i, col) in node.iter_mut().enumerate() {
        let f = i as f32 / (rays - 1) as f32 * 2.0 - 1.0;
        let edge = 1.0 - 0.28 * f * f + 0.06 * (f * 5.0 + ph).sin();
        for (j, p) in col.iter_mut().enumerate() {
            let t = j as f32 / rows as f32;
            let th = f * spread * (0.35 + 0.65 * t.sqrt());
            let rr = rad * edge * (0.08 + 0.92 * t) * c.r.range(0.96, 1.04);
            let x = th.sin() * rr + c.r.range(-0.01, 0.01) * s;
            let y = th.cos() * rr;
            *p = root + q * Vec3::new(x, y, curv * x * x / rad.max(0.01));
        }
    }
    // Лучи: сплошные трубочки по узлам, концы скруглены и светлее.
    let rib = 0.017 * s;
    for col in &node {
        let mut path = vec![root];
        path.extend(col.iter().skip(1).copied());
        g.sweep(&path, 4, false, true, |t| rib * (1.4 - 0.6 * t), |t, _| c.tip(smooth(0.82, 0.97, t)));
    }
    // Перемычки ромбиком: в каждой клетке одна косая, направление чередуется.
    let link = 0.012 * s;
    for i in 0..rays - 1 {
        for j in 1..rows {
            let (a, b) = if (i + j).is_multiple_of(2) { (node[i][j], node[i + 1][j + 1]) } else { (node[i + 1][j], node[i][j + 1]) };
            let rim = if j + 1 == rows { 1.0 } else { 0.0 };
            g.sweep(&[a, b], 4, false, false, |_| link, |_, _| c.paint(rim));
        }
    }
    node.iter().flat_map(|c| c.iter()).fold(0.0f32, |m, p| m.max(p.y))
}

/// Ветвистый веер: деление надвое в плоскости.
#[allow(clippy::too_many_arguments)]
fn twig(g: &mut Geo, c: &mut Ctx, q: Quat, at: Vec3, ang: f32, len: f32, r: f32, depth: u32) -> f32 {
    let dir = q * Vec3::new(ang.sin(), ang.cos(), 0.0);
    let end = depth == 0;
    let path = curve(&mut c.r, at, dir, len, 2, Vec3::ZERO, 0.0);
    g.sweep(&path, 4, false, true, |t| r * (1.0 - 0.3 * t), |t, _| if end { c.tip(smooth(0.5, 0.9, t)) } else { c.paint(0.0) });
    let tip = *path.last().unwrap_or(&at);
    let mut top = tip.y;
    if !end {
        let split = c.range(0.25, 0.42);
        for sgn in [-1.0, 1.0] {
            let a = ang + sgn * split + c.range(-0.08, 0.08);
            let l = len * c.range(0.72, 0.9);
            top = top.max(twig(g, c, q, tip, a, l, r * 0.78, depth - 1));
        }
    }
    top
}

pub fn build(g: &mut Geo, c: &mut Ctx) -> f32 {
    let s = c.s;
    let h0 = 0.09 * s * c.range(0.8, 1.2);
    // Ножка с расширением у основания.
    let stem = curve(&mut c.r, Vec3::new(0.0, -0.03, 0.0), Vec3::Y, h0 + 0.03, 2, Vec3::ZERO, 0.08);
    g.sweep(&stem, 6, false, true, |t| 0.028 * s * (1.0 + 0.8 * (1.0 - t).powi(3)), |_, _| c.paint(0.0));
    let root = *stem.last().unwrap_or(&Vec3::ZERO);
    let curv = c.range(0.15, 0.35);
    match c.shape {
        0 => {
            let rad = 0.85 * s * c.range(0.9, 1.1);
            net(g, c, root, Quat::IDENTITY, 1.05, rad, 9, 7, curv)
        }
        1 => {
            let (rad, q) = (0.95 * s * c.range(0.9, 1.1), Quat::from_rotation_z(c.range(-0.15, 0.15)));
            net(g, c, root, q, 0.5, rad, 7, 7, curv)
        }
        2 => {
            let mut top: f32 = 0.0;
            for a in [-0.8, -0.48, -0.16, 0.16, 0.48, 0.8] {
                let a = a + c.range(-0.1, 0.1);
                let l = 0.3 * s * c.range(0.85, 1.1);
                top = top.max(twig(g, c, Quat::IDENTITY, root, a, l, 0.024 * s, 2));
            }
            top
        }
        _ => {
            let a = c.range(0.3, 0.5);
            let t1 = net(g, c, root, Quat::from_rotation_y(a) * Quat::from_rotation_z(0.25), 0.8, 0.55 * s, 7, 5, curv);
            let t2 = net(g, c, root, Quat::from_rotation_y(-a) * Quat::from_rotation_z(-0.25), 0.8, 0.62 * s, 7, 5, -curv);
            t1.max(t2)
        }
    }
}
