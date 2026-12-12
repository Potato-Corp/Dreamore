//! Пиксельные (воксельные) модели: предмет рисуется кубиками-«пикселями», как спрайт в 3D.
//! Каждый кубик своего цвета с лёгким шумом, грани между соседями не строятся.

use super::geo::{Rgb, shade};
use crate::nature::models::Builder;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;

#[derive(Default)]
pub struct Vox {
    cells: HashMap<IVec3, Rgb>,
}

/// Шум цвета кубика: −1..1, одинаковый для одной клетки.
fn hash(p: IVec3) -> f32 {
    let mut h = (p.x as u32).wrapping_mul(0x8da6_b343)
        ^ (p.y as u32).wrapping_mul(0xd816_3841)
        ^ (p.z as u32).wrapping_mul(0xcb1a_b31f);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^= h >> 15;
    (h & 0xffff) as f32 / 32767.5 - 1.0
}

/// Цвет обводки: тот же оттенок, но тёмный и чуть насыщеннее (как контур в пиксель-арте).
fn outline_color(c: Rgb) -> Rgb {
    let l = (c[0] + c[1] + c[2]) / 3.0;
    let sat = |v: f32| ((v - l) * 1.3 + l).max(0.0) * 0.36 + 0.025;
    [sat(c[0]), sat(c[1]), sat(c[2])]
}

impl Vox {
    pub fn set(&mut self, p: IVec3, c: Rgb) {
        self.cells.insert(p, c);
    }

    pub fn has(&self, p: IVec3) -> bool {
        self.cells.contains_key(&p)
    }

    pub fn get(&self, p: IVec3) -> Option<Rgb> {
        self.cells.get(&p).copied()
    }

    /// Та же модель со сдвигом.
    pub fn shifted(&self, by: IVec3) -> Vox {
        Vox { cells: self.cells.iter().map(|(p, c)| (*p + by, *c)).collect() }
    }

    /// Вдвое мельче: для руки.
    pub fn halved(&self) -> Vox {
        let mut out = Vox::default();
        for (p, c) in &self.cells {
            if *p % 2 == IVec3::ZERO {
                out.set(*p / 2, *c);
            }
        }
        out
    }

    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.cells.len()
    }

    /// Только кусок, связанный с клеткой, ближайшей к точке `at` (соседи — и по диагонали).
    pub fn connected(&self, at: Vec3) -> Vox {
        let dist = |p: &IVec3| (p.as_vec3() + Vec3::splat(0.5)).distance_squared(at);
        let Some(&first) = self.cells.keys().min_by(|a, b| dist(a).total_cmp(&dist(b))) else {
            return Vox::default();
        };
        let mut out = Vox::default();
        let mut queue = vec![first];
        while let Some(p) = queue.pop() {
            let Some(&c) = self.cells.get(&p) else {
                continue;
            };
            if out.cells.insert(p, c).is_some() {
                continue;
            }
            for i in 0..27 {
                queue.push(p + IVec3::new(i % 3 - 1, i / 3 % 3 - 1, i / 9 - 1));
            }
        }
        out
    }

    /// Крайние клетки.
    pub fn bounds(&self) -> (IVec3, IVec3) {
        self.cells.keys().fold((IVec3::MAX, IVec3::MIN), |(a, b), p| (a.min(*p), b.max(*p)))
    }

    /// Поменять цвета клеток.
    pub fn recolor(&mut self, f: impl Fn(IVec3, Rgb) -> Rgb) {
        for (p, c) in self.cells.iter_mut() {
            *c = f(*p, *c);
        }
    }

    /// Копия только с клетками, для которых `keep` истинно (части модели: звенья удилища и т. п.).
    pub fn retain(&self, keep: impl Fn(IVec3) -> bool) -> Vox {
        Vox { cells: self.cells.iter().filter(|(p, _)| keep(**p)).map(|(p, c)| (*p, *c)).collect() }
    }

    /// Прямоугольный блок клеток `a..=b`, цвет по клетке.
    pub fn block(&mut self, a: IVec3, b: IVec3, color: impl Fn(IVec3) -> Rgb) {
        for x in a.x.min(b.x)..=a.x.max(b.x) {
            for y in a.y.min(b.y)..=a.y.max(b.y) {
                for z in a.z.min(b.z)..=a.z.max(b.z) {
                    let p = IVec3::new(x, y, z);
                    self.set(p, color(p));
                }
            }
        }
    }

    /// Капсула от `a` до `b` радиуса `r` (в клетках, центр клетки — (i+0.5)).
    /// Цвет получает долю пути 0..1 и клетку.
    pub fn capsule(&mut self, a: Vec3, b: Vec3, r: f32, color: impl Fn(f32, IVec3) -> Rgb) {
        let lo = (a.min(b) - Vec3::splat(r + 1.0)).floor().as_ivec3();
        let hi = (a.max(b) + Vec3::splat(r + 1.0)).ceil().as_ivec3();
        let ab = b - a;
        let len2 = ab.length_squared().max(1e-6);
        for x in lo.x..=hi.x {
            for y in lo.y..=hi.y {
                for z in lo.z..=hi.z {
                    let p = IVec3::new(x, y, z);
                    let c = p.as_vec3() + Vec3::splat(0.5);
                    let t = ((c - a).dot(ab) / len2).clamp(0.0, 1.0);
                    if c.distance(a + ab * t) <= r {
                        self.set(p, color(t, p));
                    }
                }
            }
        }
    }

    /// Пиксельная обводка, как у спрайта: вокруг силуэта в плоскости, перпендикулярной `flat`
    /// (ось толщины предмета), добавляется рамка в одну клетку — тёмный вариант соседнего цвета.
    pub fn outline(&mut self, flat: IVec3) {
        let dirs: Vec<IVec3> = [IVec3::X, IVec3::Y, IVec3::Z]
            .into_iter()
            .filter(|d| *d != flat.abs())
            .flat_map(|d| [d, -d])
            .collect();
        let mut add: HashMap<IVec3, Rgb> = HashMap::default();
        for (&p, &c) in &self.cells {
            for &d in &dirs {
                let q = p + d;
                if !self.has(q) {
                    add.entry(q).or_insert_with(|| outline_color(c));
                }
            }
        }
        self.cells.extend(add);
    }

    /// Меш: клетка размером `size`, грани наружу с плоской нормалью.
    /// `noise` — сила разброса цвета между клетками (пиксельная «зернистость»).
    pub fn build(&self, b: &mut Builder, size: f32, offset: Vec3, noise: f32) {
        const DIRS: [IVec3; 6] = [
            IVec3::X,
            IVec3::NEG_X,
            IVec3::Y,
            IVec3::NEG_Y,
            IVec3::Z,
            IVec3::NEG_Z,
        ];
        for (&p, &c) in &self.cells {
            let c = shade(c, 1.0 + hash(p) * noise);
            for d in DIRS {
                if self.has(p + d) {
                    continue;
                }
                let n = d.as_vec3();
                // Свет сверху запекаем слабо: основное даёт материал.
                let k = 0.92 + 0.10 * n.y + 0.03 * n.z;
                let col = shade(c, k);
                let center = (p.as_vec3() + Vec3::splat(0.5) + n * 0.5) * size + offset;
                let (u, v) = (
                    n.any_orthonormal_pair().0 * size * 0.5,
                    n.any_orthonormal_pair().1 * size * 0.5,
                );
                let q = [
                    center - u - v,
                    center + u - v,
                    center + u + v,
                    center - u + v,
                ];
                // Обход против часовой при взгляде снаружи.
                let (q1, q3) = if (q[1] - q[0]).cross(q[2] - q[0]).dot(n) > 0.0 {
                    (q[1], q[3])
                } else {
                    (q[3], q[1])
                };
                b.flat(q[0], q1, q[2], col);
                b.flat(q[0], q[2], q3, col);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_faces_are_skipped() {
        let mut v = Vox::default();
        v.block(IVec3::ZERO, IVec3::new(1, 0, 0), |_| [1.0; 3]);
        let mut b = Builder::default();
        v.build(&mut b, 1.0, Vec3::ZERO, 0.0);
        let m = b.build();
        // Два кубика вплотную: 10 граней по 2 треугольника.
        assert_eq!(m.count_vertices(), 10 * 6);
    }
}
