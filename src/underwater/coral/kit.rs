//! Общее для кораллов и камней 6.3: шум, изогнутые пути, разброс экземпляра (`Ctx`).

use super::super::decor_mesh::Geo;
use super::super::placement::Inst;
use super::super::shape::Paint;
use crate::nature::models::Rng;
use bevy::prelude::*;

/// Перемешанное число из варианта и «соли» (выбор формы, свечения и т. п. независимо от палитры).
pub fn hash(v: u32, salt: u32) -> u32 {
    let mut x = v.wrapping_mul(0x9E37_79B9) ^ salt.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    x = x.wrapping_mul(0x297A_2D39);
    x ^ (x >> 15)
}

fn lattice(x: i32, y: i32, z: i32) -> f32 {
    let h = hash((x as u32).wrapping_mul(73_856_093) ^ (y as u32).wrapping_mul(19_349_663) ^ (z as u32).wrapping_mul(83_492_791), 7);
    (h & 0xFFFF) as f32 / 32_767.5 - 1.0
}

/// Плавный шум значений, −1..1.
pub fn noise(p: Vec3) -> f32 {
    let b = p.floor();
    let f = p - b;
    let w = f * f * (Vec3::splat(3.0) - 2.0 * f);
    let (x, y, z) = (b.x as i32, b.y as i32, b.z as i32);
    let v = |dx: i32, dy: i32, dz: i32| lattice(x + dx, y + dy, z + dz);
    let x00 = v(0, 0, 0) + (v(1, 0, 0) - v(0, 0, 0)) * w.x;
    let x10 = v(0, 1, 0) + (v(1, 1, 0) - v(0, 1, 0)) * w.x;
    let x01 = v(0, 0, 1) + (v(1, 0, 1) - v(0, 0, 1)) * w.x;
    let x11 = v(0, 1, 1) + (v(1, 1, 1) - v(0, 1, 1)) * w.x;
    let y0 = x00 + (x10 - x00) * w.y;
    let y1 = x01 + (x11 - x01) * w.y;
    y0 + (y1 - y0) * w.z
}

/// Несколько октав шума, примерно −1..1.
pub fn fbm(p: Vec3, octaves: u32) -> f32 {
    let (mut sum, mut amp, mut q, mut norm) = (0.0, 1.0, p, 0.0);
    for _ in 0..octaves {
        sum += noise(q) * amp;
        norm += amp;
        amp *= 0.5;
        q = q * 2.03 + Vec3::new(17.1, 3.7, 9.3);
    }
    sum / norm
}

pub fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Разброс одного экземпляра: палитра, яркость, свечение, масштаб, случайные числа, номер формы.
pub struct Ctx {
    pub pal: u32,
    pub tint: f32,
    pub glow: f32,
    pub s: f32,
    pub r: Rng,
    pub shape: u32,
    /// Сдвиг шума (у каждого экземпляра свой рисунок).
    pub seed: Vec3,
}

impl Ctx {
    /// `shapes` — сколько форм у вида; `glowing` — может ли светиться (каждый четвёртый).
    pub fn new(i: &Inst, key: &str, shapes: u32, glowing: bool) -> Self {
        let pal = super::super::config::cfg().palette_for(key, i.variant);
        let mut r = Rng::new(hash(i.variant, 0xC0) as u64 + 11);
        r.next();
        let tint = r.range(0.88, 1.12);
        let glow = if glowing && hash(i.variant, 0x61).is_multiple_of(4) { r.range(0.35, 0.55) } else { 0.0 };
        let seed = Vec3::new(r.range(0.0, 50.0), r.range(0.0, 50.0), r.range(0.0, 50.0));
        Self { pal, tint, glow, s: i.size.max(0.05), r, shape: hash(i.variant, 0x5A) % shapes.max(1), seed }
    }

    pub fn paint(&self, accent: f32) -> Paint {
        Paint::new(self.pal).accent(accent).tint(self.tint)
    }

    /// Кончик: акцент и (у светящихся) свечение по доле `a` 0..1.
    pub fn tip(&self, a: f32) -> Paint {
        self.paint(a).glow(if a > 0.5 { self.glow } else { 0.0 })
    }

    pub fn range(&mut self, a: f32, b: f32) -> f32 {
        self.r.range(a, b)
    }
}

/// Путь из `n` отрезков: от `start` по `dir`, загибается к `pull`, чуть виляет.
pub fn curve(r: &mut Rng, start: Vec3, dir: Vec3, len: f32, n: usize, pull: Vec3, wobble: f32) -> Vec<Vec3> {
    let mut out = vec![start];
    let mut d = dir.normalize_or(Vec3::Y);
    let step = len / n as f32;
    let mut p = start;
    for _ in 0..n {
        let jitter = Vec3::new(r.range(-1.0, 1.0), r.range(-1.0, 1.0), r.range(-1.0, 1.0)) * wobble;
        d = (d + pull / n as f32 + jitter).normalize_or(d);
        p += d * step;
        out.push(p);
    }
    out
}

/// Точка пути по доле длины 0..1 и направление там.
pub fn along(path: &[Vec3], t: f32) -> (Vec3, Vec3) {
    let n = path.len() - 1;
    let x = (t.clamp(0.0, 1.0) * n as f32).min(n as f32 - 1e-3);
    let k = x.floor() as usize;
    let d = (path[k + 1] - path[k]).normalize_or(Vec3::Y);
    (path[k].lerp(path[k + 1], x - k as f32), d)
}

/// Направление, отклонённое от `d` на угол `a` в случайную сторону (поворот `spin` вокруг `d`).
pub fn deflect(d: Vec3, a: f32, spin: f32) -> Vec3 {
    let (x, y) = d.any_orthonormal_pair();
    let side = x * spin.cos() + y * spin.sin();
    (d * a.cos() + side * a.sin()).normalize_or(d)
}

/// Изгиб всего экземпляра: сдвиг вбок, растущий с высотой (квадрат доли `h`).
pub fn bend(g: &mut Geo, from: usize, lean: Vec3, h: f32) {
    if h <= 0.0 {
        return;
    }
    for k in from..g.p.len() {
        let y = g.p[k][1].max(0.0) / h;
        let off = lean * y * y;
        g.p[k][0] += off.x;
        g.p[k][2] += off.z;
    }
}

/// Вес качания (квадрат доли высоты) и фаза — всем вершинам с `from`.
pub fn sway(g: &mut Geo, from: usize, h: f32, phase: f32) {
    for k in from..g.p.len() {
        let y = (g.p[k][1] / h.max(0.01)).clamp(0.0, 1.0);
        g.data[k] = [y, phase];
    }
}
