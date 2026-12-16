//! Кристаллы и рудные узлы (глобальная переделка визуала, промпт пользователя 2026-11-21):
//! каждый узел — 3–5 гладких призм (6 или 5 граней) с острым или тупым кончиком,
//! наклонённых в разные стороны, на тёмном колотом бугре камня #4a4e54 вровень с полом.
//! Призмы рисует шейдер `crystal_shader.wesl` (только математика, без текстур, палитра из
//! 4 цветов на минерал — `palette`), бугор — обычный матовый материал с цветом вершин.
//!
//! Если пользователь пришлёт рисунок кристалла, форму этого минерала строить по рисунку
//! (своя ветка в `cluster`), шейдер и палитру оставить.
//!
//! У граней призм uv — координаты в метрах по плоскости грани (шейдер делит их на пиксели
//! одного размера на всех гранях), uv_b — размер грани: (ширина, высота) у боковой
//! прямоугольной, (−ширина, высота) у треугольной грани кончика. По ним шейдер находит
//! пиксели у рёбер и красит их светлой кромкой.

use super::ore::Mineral;
use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

/// 4 цвета минерала (sRGB): глубокая тень, середина, свет, кромка.
pub fn palette(m: Mineral) -> [u32; 4] {
    match m {
        Mineral::Tanzanite => [0x2e0654, 0x7e22ce, 0xd946ef, 0xffffff],
        Mineral::Lapis => [0x091540, 0x1d4ed8, 0x38bdf8, 0xe0f2fe],
        Mineral::Pyrite => [0x5c3409, 0xd97706, 0xfacc15, 0xffffff],
        Mineral::Ruby => [0x450a0a, 0xdc2626, 0xf87171, 0xffffff],
        Mineral::Emerald => [0x052e16, 0x16a34a, 0x4ade80, 0xffffff],
        Mineral::Silver => [0x1e293b, 0x64748b, 0xcbd5e1, 0xffffff],
        // Рыжая, как иконка и рудный камень (было серой, как серебро).
        Mineral::Iron => [0x3b1608, 0x9a4a24, 0xd9824f, 0xffe2c8],
        // Нет в промпте — подобраны в том же духе.
        Mineral::Gold => [0x5c3409, 0xf59e0b, 0xfde68a, 0xffffff],
        Mineral::Coal => [0x0b0b0d, 0x2e3036, 0x5b5e66, 0xa3a8b2],
        Mineral::Lead => [0x1e2329, 0x5b6472, 0x9aa5b4, 0xe2e8f0],
        Mineral::Galena => [0x1b1f27, 0x59616e, 0xa9b3c1, 0xffffff],
        Mineral::DesertRose => [0x5e4630, 0xb5946a, 0xe2cca2, 0xfdf3dc],
        Mineral::Aragonite => [0x6b3327, 0xd98a6c, 0xf7c9b2, 0xffffff],
        Mineral::OpticalCalcite => [0x3c5c7c, 0x8fbbdc, 0xd2e9f7, 0xffffff],
        Mineral::Vanadinite => [0x4d0d08, 0xc0301a, 0xf4672a, 0xffe0b0],
        Mineral::Moldavite => [0x182b0c, 0x47702a, 0x83b54a, 0xe6f7c2],
        Mineral::Charoite => [0x2d1248, 0x7440a8, 0xb488de, 0xf3e6ff],
        Mineral::Torbernite => [0x0c3a10, 0x2ba32c, 0x84e84a, 0xeeffc4],
        Mineral::Scheelite => [0x5a2c06, 0xcf7a14, 0xf8b748, 0xfff2cc],
        Mineral::WatermelonTourmaline => [0x14502c, 0xd8437a, 0xff92b4, 0xffe6ee],
        Mineral::Benitoite => [0x0a1250, 0x2148c8, 0x4aa4ff, 0xd8f4ff],
        Mineral::Painite => [0x1e0606, 0x5c1a14, 0x9c3c2a, 0xf6b89c],
        Mineral::Amethyst => [0x3d2373, 0x914ab7, 0xd2bdf3, 0xf9e6fe],
        Mineral::Aquamarine => [0x1f6f78, 0x53a9a1, 0x93d6de, 0xe8f6f1],
        Mineral::Peridot => [0x2f7a3a, 0x6cb95e, 0xace192, 0xe4fdd1],
        Mineral::RoseQuartz => [0xa8606e, 0xedadb9, 0xefe3e5, 0xfdf9f9],
        Mineral::Topaz => [0x7a3410, 0xc8641e, 0xf0a040, 0xffe0a8],
        Mineral::Ametrine => [0x4a2478, 0x8a48b8, 0xc89ae8, 0xf4e4ff],
        Mineral::Opal => [0x6d7896, 0x9aa6c4, 0xcdd6ea, 0xf8f9fa],
        Mineral::Bismuth => [0x3a3f4a, 0x707784, 0xb7bec9, 0xeef2f6],
        Mineral::Labradorite => [0x1c2228, 0x4a5866, 0x3f7fd8, 0x8fd0ff],
        Mineral::BlackOpal => [0x14181f, 0x323a46, 0x2fb8d8, 0xe84aa8],
        Mineral::Alexandrite => [0x0b4a3c, 0x14806a, 0x36c0a0, 0xb8f5e4],
        Mineral::Fluorite => [0x3a2a6e, 0x6a5ab0, 0xa898e0, 0xece8ff],
        Mineral::Malachite => [0x0a5a2e, 0x14884a, 0x2cb868, 0x7ae0a8],
        Mineral::TigersEye => [0x3a2008, 0x7a4a14, 0xb8822c, 0xe8c068],
        Mineral::Crocoite => [0x7a1404, 0xd03a08, 0xff6a1a, 0xffb070],
        Mineral::Stibnite => [0x22252c, 0x4a4f5a, 0x8a909c, 0xc8ccd4],
        Mineral::Azurmalachite => [0x0a0a4a, 0x1a1aa0, 0x2f3ae0, 0x8a9aff],
        Mineral::Cinnabar => [0x3a0206, 0x7a0a14, 0xb81a26, 0xf06070],
        Mineral::Rhodochrosite => [0x8a1a3a, 0xc8406a, 0xf07a9a, 0xffc8d8],
        Mineral::Kyanite => [0x0a1f6a, 0x1a3fb0, 0x3a6ae0, 0x9ec0ff],
        Mineral::Orpiment => [0x6a4a04, 0xc89008, 0xffd020, 0xfff4a0],
        Mineral::Realgar => [0x4a0404, 0xa0100c, 0xe0301c, 0xff8a70],
        Mineral::Dioptase => [0x002a22, 0x00584a, 0x00a08a, 0x80ffe0],
        Mineral::Celestite => [0x4a6a8e, 0x7aa4cc, 0xb4d4f0, 0xeef8ff],
        Mineral::Uvarovite => [0x101214, 0x2e3236, 0x1fa04a, 0x7ae88a],
        Mineral::Kunzite => [0x8a5a9a, 0xc090d0, 0xe8c8f0, 0xfff4ff],
        Mineral::Spodumene => [0x5a6a20, 0xa0b040, 0xd8e080, 0xf8ffd0],
        Mineral::RainbowObsidian => [0x08080a, 0x1e1e24, 0x8a3ac0, 0xd8c040],
        Mineral::Amber => [0x5a2804, 0xc2620e, 0xf0a030, 0xffe0a0],
        Mineral::Sulfur => [0x5a5004, 0xb8a810, 0xf0e040, 0xfffbb8],
    }
}

/// Золотые крапинки в шейдере (только у лазурита): доля пикселей.
pub fn flecks(m: Mineral) -> f32 {
    if m == Mineral::Lapis { 0.04 } else { 0.0 }
}

/// Цвет бугра под кристаллами.
const MOUND: [f32; 3] = [0x4a as f32 / 255.0, 0x4e as f32 / 255.0, 0x54 as f32 / 255.0];

/// Готовый узел: призмы (материал кристалла), бугор (матовый камень) и точки для искр
/// (у кончиков, в осях модели).
pub struct Cluster {
    pub crystal: Mesh,
    pub mound: Mesh,
    pub sparks: Vec<Vec3>,
}

#[derive(Default)]
struct Geo {
    pos: Vec<[f32; 3]>,
    nrm: Vec<[f32; 3]>,
    uv: Vec<[f32; 2]>,
    size: Vec<[f32; 2]>,
    col: Vec<[f32; 4]>,
}

impl Geo {
    /// Треугольник с плоской нормалью (своими вершинами), лицом от точки `inside`.
    fn tri(&mut self, mut p: [Vec3; 3], mut uv: [Vec2; 3], size: Vec2, inside: Vec3, rgb: [f32; 3]) {
        let mut n = (p[1] - p[0]).cross(p[2] - p[0]);
        if n.length_squared() < 1e-12 || !n.is_finite() {
            return;
        }
        if n.dot((p[0] + p[1] + p[2]) / 3.0 - inside) < 0.0 {
            p.swap(1, 2);
            uv.swap(1, 2);
            n = -n;
        }
        let n = n.normalize();
        let c = Color::srgb(rgb[0], rgb[1], rgb[2]).to_linear();
        for k in 0..3 {
            self.pos.push(p[k].to_array());
            self.nrm.push(n.to_array());
            self.uv.push(uv[k].to_array());
            self.size.push(size.to_array());
            self.col.push([c.red, c.green, c.blue, 1.0]);
        }
    }

    fn mesh(self) -> Mesh {
        let idx: Vec<u32> = (0..self.pos.len() as u32).collect();
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.pos)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.nrm)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uv)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, self.size)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.col)
            .with_inserted_indices(Indices::U32(idx))
    }
}

/// Случайное 0..1 от зерна и номера.
fn rnd(seed: u32, k: u32) -> f32 {
    let mut h = seed.wrapping_mul(0x9E37_79B9) ^ k.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    (h % 10_000) as f32 / 10_000.0
}

/// Призма: основание в `base` (утоплено в бугор), ось `dir`, радиус `r`, длина боковых
/// граней `len`, `sides` граней, кончик высотой `tip` (маленький — тупой срез).
/// Возвращает точку кончика.
#[allow(clippy::too_many_arguments)]
fn prism(g: &mut Geo, base: Vec3, dir: Vec3, r: f32, len: f32, sides: usize, tip: f32, turn: f32) -> Vec3 {
    let d = dir.normalize();
    let (a, b) = d.any_orthonormal_pair();
    let ring = |k: usize| {
        let t = turn + k as f32 / sides as f32 * std::f32::consts::TAU;
        a * t.cos() * r + b * t.sin() * r
    };
    let top = base + d * len;
    let apex = top + d * tip;
    let white = [1.0, 1.0, 1.0];
    for k in 0..sides {
        let (o0, o1) = (ring(k), ring((k + 1) % sides));
        let (b0, b1, t0, t1) = (base + o0, base + o1, top + o0, top + o1);
        let w = b0.distance(b1);
        let size = Vec2::new(w, len);
        let axis = base + d * (len * 0.5);
        g.tri([b0, b1, t1], [Vec2::ZERO, Vec2::new(w, 0.0), Vec2::new(w, len)], size, axis, white);
        g.tri([b0, t1, t0], [Vec2::ZERO, Vec2::new(w, len), Vec2::new(0.0, len)], size, axis, white);
        // Грань кончика — треугольник от верхнего ребра к острию.
        let hh = apex.distance((t0 + t1) * 0.5);
        g.tri([t0, t1, apex], [Vec2::ZERO, Vec2::new(w, 0.0), Vec2::new(w * 0.5, hh)], Vec2::new(-w, hh), top, white);
    }
    apex
}

/// Колотый бугор: кольцо точек у пола, второе выше и уже, вершина. Грани плоские,
/// тон чуть разный на гранях.
fn mound(g: &mut Geo, rx: f32, rz: f32, h: f32, seed: u32) {
    let n = 8;
    let at = |k: usize, lift: f32, shrink: f32, s: u32| {
        let t = k as f32 / n as f32 * std::f32::consts::TAU + rnd(seed, s + k as u32) * 0.5;
        let j = 0.8 + 0.35 * rnd(seed, s + 40 + k as u32);
        Vec3::new(t.cos() * rx * j * shrink, lift, t.sin() * rz * j * shrink)
    };
    let low: Vec<Vec3> = (0..n).map(|k| at(k, -0.03, 1.0, 1)).collect();
    let mid: Vec<Vec3> = (0..n).map(|k| at(k, h * (0.55 + 0.3 * rnd(seed, 90 + k as u32)), 0.62, 20)).collect();
    let top = Vec3::new(rx * 0.1 * (rnd(seed, 7) - 0.5), h, rz * 0.1 * (rnd(seed, 8) - 0.5));
    let inside = Vec3::new(0.0, -h, 0.0);
    let tone = |k: u32| {
        let v = 0.86 + 0.24 * rnd(seed, 200 + k);
        MOUND.map(|c| c * v)
    };
    let z = [Vec2::ZERO; 3];
    for k in 0..n {
        let j = (k + 1) % n;
        g.tri([low[k], low[j], mid[j]], z, Vec2::ZERO, inside, tone(k as u32));
        g.tri([low[k], mid[j], mid[k]], z, Vec2::ZERO, inside, tone(k as u32 + 20));
        g.tri([mid[k], mid[j], top], z, Vec2::ZERO, inside, tone(k as u32 + 40));
    }
    // Низ: самородок катается и ложится на бок, без него снизу была дыра (правка 2026-12-16).
    let under = Vec3::new(0.0, -0.03 - h * 0.35, 0.0);
    for k in 0..n {
        g.tri([low[k], low[(k + 1) % n], under], z, Vec2::ZERO, Vec3::ZERO, tone(k as u32 + 60));
    }
}

/// Выпуклый многогранник из четырёхугольников: 8 углов коробки с осями `ax` (половины размеров).
fn boxy(g: &mut Geo, at: Vec3, ax: [Vec3; 3]) {
    for a in 0..3 {
        let (n, u, w) = (ax[a], ax[(a + 1) % 3], ax[(a + 2) % 3]);
        let size = Vec2::new(u.length(), w.length()) * 2.0;
        for side in [-1.0f32, 1.0] {
            let p = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, y): (f32, f32)| at + n * side + u * x + w * y);
            let uv = [Vec2::ZERO, Vec2::new(size.x, 0.0), size, Vec2::new(0.0, size.y)];
            g.tri([p[0], p[1], p[2]], [uv[0], uv[1], uv[2]], size, at, [1.0; 3]);
            g.tri([p[0], p[2], p[3]], [uv[0], uv[2], uv[3]], size, at, [1.0; 3]);
        }
    }
}

/// Самородки минералов из docs/archive/MINERALS.md: кубы галенита, иглы арагонита, пластинки торбернита,
/// двойные пирамиды шеелита. Искр 4–6, как у остальных.
fn shaped(g: &mut Geo, sparks: &mut Vec<Vec3>, m: Mineral, k: f32, mh: f32, seed: u32) {
    let top = Vec3::Y * mh;
    match m {
        Mineral::Galena => {
            let q = Quat::from_rotation_y(rnd(seed, 3) * 3.0) * Quat::from_rotation_x(0.2);
            for (p, h) in [(Vec3::new(0.0, 0.09, 0.0), 0.1), (Vec3::new(0.12, 0.03, 0.04), 0.075), (Vec3::new(-0.07, 0.03, 0.11), 0.07)] {
                let at = top + q * p * k;
                boxy(g, at, [q * Vec3::X, q * Vec3::Y, q * Vec3::Z].map(|a| a * h * k));
                sparks.push(at + q * Vec3::ONE * h * k);
            }
            sparks.push(top + Vec3::Y * 0.22 * k);
        }
        Mineral::Aragonite => {
            for i in 0..14u32 {
                let f = (i as f32 + 0.5) / 14.0;
                let (lean, a) = (f.sqrt() * 1.3, i as f32 * 2.4 + rnd(seed, i) * 0.4);
                let dir = Vec3::new(a.cos() * lean.sin(), lean.cos(), a.sin() * lean.sin());
                let len = k * (0.24 + 0.12 * rnd(seed, i + 40)) * (1.0 - 0.25 * f);
                let apex = prism(g, top - dir * 0.03 * k, dir, 0.02 * k, len, 5, 0.05 * k, 0.0);
                if i % 3 == 0 {
                    sparks.push(apex);
                }
            }
        }
        Mineral::Torbernite => {
            for i in 0..3u32 {
                let a = i as f32 * 2.1 + rnd(seed, i) * 0.5;
                let q = Quat::from_euler(EulerRot::YXZ, a, 0.35 * i as f32, 0.2);
                for l in 0..4 {
                    let w = (0.13 - 0.016 * l as f32 - 0.02 * i as f32) * k;
                    let at = top + Vec3::new(a.cos(), 0.0, a.sin()) * 0.09 * k * i.min(1) as f32 + q * Vec3::new(0.012 * l as f32, 0.03 + 0.042 * l as f32, 0.0) * k;
                    let turn = q * Quat::from_rotation_y(0.15 * l as f32);
                    boxy(g, at, [turn * Vec3::X * w, turn * Vec3::Y * 0.017 * k, turn * Vec3::Z * w]);
                    if l == 3 {
                        sparks.push(at + turn * Vec3::new(w, 0.03 * k, w));
                    }
                }
            }
            sparks.push(top + Vec3::Y * 0.25 * k);
        }
        _ => {
            for (i, (p, r)) in [(Vec3::new(0.0, 0.12, 0.0), 0.12), (Vec3::new(0.13, 0.04, 0.03), 0.08), (Vec3::new(-0.08, 0.03, 0.11), 0.07)].into_iter().enumerate() {
                let q = Quat::from_euler(EulerRot::YXZ, rnd(seed, i as u32) * 3.0, 0.25 * i as f32, -0.2 * i as f32);
                let (at, r) = (top + p * k, r * k);
                let h = r * 1.5;
                for s in 0..4 {
                    let c = |s: i32| {
                        let a = s as f32 * std::f32::consts::FRAC_PI_2;
                        at + q * Vec3::new(a.cos() * r, 0.0, a.sin() * r)
                    };
                    let w = c(s).distance(c(s + 1));
                    let hh = (h * h + w * w * 0.25).sqrt();
                    let uv = [Vec2::ZERO, Vec2::new(w, 0.0), Vec2::new(w * 0.5, hh)];
                    for up in [1.0, -1.0] {
                        g.tri([c(s), c(s + 1), at + q * Vec3::Y * h * up], uv, Vec2::new(-w, hh), at, [1.0; 3]);
                    }
                }
                sparks.push(at + q * Vec3::Y * (h + 0.02));
            }
            sparks.push(top + Vec3::Y * 0.2 * k);
        }
    }
}

/// Узел минерала. `big` — рудный узел на камне шахты (3–5 призм, ~0,5 м), иначе
/// выпавший самородок (3 призмы, ~0,25 м). Центр основания в нуле, растёт вверх.
pub fn cluster(m: Mineral, big: bool, seed: u32) -> Cluster {
    let seed = seed ^ (m as u32).wrapping_mul(0x51ed_270b);
    let mut c = Geo::default();
    let mut s = Geo::default();
    let k = if big { 1.0 } else { 0.5 };
    let (rx, rz) = (0.26 * k, 0.21 * k);
    let mh = 0.1 * k;
    mound(&mut s, rx, rz, mh, seed);
    let count = if big { 3 + (rnd(seed, 1) * 2.99) as usize } else { 3 };
    let mut sparks = Vec::new();
    if matches!(m, Mineral::Galena | Mineral::Aragonite | Mineral::Torbernite | Mineral::Scheelite) {
        shaped(&mut c, &mut sparks, m, k, mh, seed);
        return Cluster { crystal: c.mesh(), mound: s.mesh(), sparks };
    }
    for i in 0..count {
        let q = i as u32 * 10;
        // Первая призма — главная: крупнее и почти вертикальная, остальные вокруг и наклонены.
        let main = i == 0;
        let ang = rnd(seed, q + 2) * std::f32::consts::TAU;
        let off = if main { 0.15 } else { 0.45 + 0.35 * rnd(seed, q + 3) };
        let foot = Vec3::new(ang.cos() * rx * off, mh * 0.35, ang.sin() * rz * off);
        let lean = if main { 0.12 + 0.15 * rnd(seed, q + 4) } else { 0.35 + 0.45 * rnd(seed, q + 4) };
        let dir = Vec3::new(ang.cos() * lean, 1.0, ang.sin() * lean);
        let r = k * if main { 0.075 } else { 0.045 + 0.025 * rnd(seed, q + 5) };
        let len = k * if main { 0.34 + 0.1 * rnd(seed, q + 6) } else { 0.16 + 0.14 * rnd(seed, q + 6) };
        let sides = if rnd(seed, q + 7) < 0.6 { 6 } else { 5 };
        // Острый или тупой кончик.
        let tip = if rnd(seed, q + 8) < 0.65 { r * (1.1 + 0.6 * rnd(seed, q + 9)) } else { r * 0.35 };
        let apex = prism(&mut c, foot - dir.normalize() * 0.05 * k, dir, r, len, sides, tip, rnd(seed, q + 11) * 3.0);
        sparks.push(apex + dir.normalize() * 0.03 * k);
        if main {
            // Ещё одна искра у бока главной призмы.
            let side = Vec3::new(-ang.sin(), 0.0, ang.cos()) * (r * 1.8);
            sparks.push(foot + dir.normalize() * len * 0.55 + side);
        }
    }
    Cluster { crystal: c.mesh(), mound: s.mesh(), sparks }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clusters_have_3_to_5_prisms_and_no_nan() {
        for m in Mineral::ALL {
            for seed in 0..20 {
                for big in [true, false] {
                    let c = cluster(m, big, seed);
                    // Бугор закрыт и снизу: есть грани, глядящие вниз.
                    let Some(bevy::mesh::VertexAttributeValues::Float32x3(n)) = c.mound.attribute(Mesh::ATTRIBUTE_NORMAL) else { panic!() };
                    assert!(n.iter().filter(|n| n[1] < -0.5).count() >= 24, "{m:?}: снизу пусто");
                    for mesh in [&c.crystal, &c.mound] {
                        let Some(bevy::mesh::VertexAttributeValues::Float32x3(p)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION) else {
                            panic!()
                        };
                        assert!(!p.is_empty() && p.iter().flatten().all(|v| v.is_finite()));
                    }
                    // Искр по одной на призму и одна у главной.
                    let prisms = c.sparks.len() - 1;
                    assert!((3..=5).contains(&prisms), "{m:?}: призм {prisms}");
                }
            }
        }
    }
}
