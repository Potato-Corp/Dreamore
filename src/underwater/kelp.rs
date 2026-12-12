//! Ламинария: лента-стебель с листьями. Качает её вершинный шейдер (underwater.wesl, режим 1):
//! в uv_b вершины — вес по высоте (0 у дна) и фаза стебля.

use super::decor_mesh::Geo;
use super::placement::Inst;
use crate::nature::models::Rng;
use crate::sky::linear;
use bevy::prelude::*;

const GREENS: [[f32; 3]; 3] = [[0.30, 0.46, 0.16], [0.40, 0.42, 0.14], [0.20, 0.42, 0.22]];
/// Длина звена стебля, м.
const STEP: f32 = 0.55;

/// Стебель высотой `i.size`.
pub fn stalk(g: &mut Geo, i: &Inst, at: Vec3) {
    let mut r = Rng::new(i.variant as u64 * 6151 + 11);
    r.next();
    let phase = i.variant as f32 / 4096.0;
    let c = GREENS[i.variant as usize % GREENS.len()];
    let col = |k: f32, y: f32| {
        // К верхушке светлее.
        let l = linear(c.map(|v| (v * k * (0.75 + 0.45 * y / i.size)).min(1.0)));
        [l[0], l[1], l[2], 0.0]
    };
    // Полный размах — у стебля в 4 м; короткие качаются слабее.
    let weight = |y: f32| (0.22 + y / 3.2).min(1.45) * (y / 0.6).min(1.0);
    let dir = Quat::from_rotation_y(i.yaw);
    let quad = |g: &mut Geo, q: [(Vec3, f32); 4], n: Vec3, k: f32| {
        for j in [0usize, 1, 2, 0, 2, 3] {
            let (p, y) = q[j];
            g.vertex(at + p, n, [0.0; 2], [weight(y), phase], col(k, y));
        }
    };
    let n = (i.size / STEP).ceil().max(2.0) as usize;
    let y_at = |k: usize| i.size * k as f32 / n as f32;
    // Нормали смотрят вверх: лента не чернеет с теневой стороны.
    let up = Vec3::new(0.2, 0.95, 0.2).normalize();
    for cross in 0..2 {
        let side = dir * Quat::from_rotation_y(cross as f32 * std::f32::consts::FRAC_PI_2) * Vec3::X * 0.035;
        for k in 0..n {
            let (a, b) = (y_at(k), y_at(k + 1));
            let (wa, wb) = (1.0 - 0.6 * a / i.size, 1.0 - 0.6 * b / i.size);
            let (pa, pb) = (Vec3::Y * a, Vec3::Y * b);
            quad(g, [(pa - side * wa, a), (pa + side * wa, a), (pb + side * wb, b), (pb - side * wb, b)], up, 0.8);
        }
    }
    // Листья: по одному на звено, по кругу.
    for k in 1..=n {
        let y = y_at(k) - STEP * 0.2;
        let turn = dir * Quat::from_rotation_y(k as f32 * 2.3 + r.range(-0.4, 0.4));
        let out = turn * Vec3::X;
        let side = turn * Vec3::Z * 0.085;
        let len = r.range(0.35, 0.62);
        let (p0, p1, p2) = (Vec3::Y * y, Vec3::Y * (y + 0.12) + out * len * 0.5, Vec3::Y * (y + 0.02) + out * len);
        quad(g, [(p0 - side * 0.3, y), (p0 + side * 0.3, y), (p1 + side, y), (p1 - side, y)], up, 1.0);
        quad(g, [(p1 - side, y), (p1 + side, y), (p2 + side * 0.2, y), (p2 - side * 0.2, y)], up, 0.9);
    }
}
