//! Гладкие формы подводной растительности («принцип рыбы», Update 6.3).
//!
//! Всё строится одной сеткой-поверхностью `Geo::grid`: точки (u, v) → место и краска; нормали
//! сглажены (сумма нормалей соседних треугольников), вершины общие (индексы). Поверх неё — `sweep`
//! (сужающаяся труба по кривой со скруглёнными концами), `blob` (бугристое тело), `ribbon` (лента).
//! UV — метры по поверхности: шейдер по ним ставит сетку пикселей, поэтому пиксели не «ползут»,
//! когда растение качается.
//!
//! Краска (`Paint`) не цвет, а номер палитры из `underwater_flora.ron`: шейдер сам выбирает тень,
//! основу или блик по свету и акцент по `accent` (0..1, граница — ступенькой по пикселям).

use super::decor_mesh::Geo;
use bevy::prelude::*;
use std::f32::consts::{FRAC_PI_2, TAU};

/// Чем закрасить вершину. Кодируется в цвет вершины: r — палитра, g — доля акцента,
/// b — яркость экземпляра, a — 2 + свечение (у старого декора a < 2: обычный цвет).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paint {
    pub palette: u32,
    pub accent: f32,
    /// Множитель яркости (разброс между экземплярами), 0.8..1.2.
    pub tint: f32,
    pub glow: f32,
    /// uv_b для шейдера: у качающихся — (вес качания 0..1, фаза).
    pub data: [f32; 2],
}

impl Paint {
    pub fn new(palette: u32) -> Self {
        Self { palette, accent: 0.0, tint: 1.0, glow: 0.0, data: [0.0; 2] }
    }
    pub fn accent(self, accent: f32) -> Self {
        Self { accent: accent.clamp(0.0, 1.0), ..self }
    }
    pub fn tint(self, tint: f32) -> Self {
        Self { tint, ..self }
    }
    pub fn glow(self, glow: f32) -> Self {
        Self { glow, ..self }
    }
    pub fn data(self, data: [f32; 2]) -> Self {
        Self { data, ..self }
    }
    pub fn color(&self) -> [f32; 4] {
        [self.palette as f32, self.accent, self.tint, 2.0 + self.glow]
    }
}

/// Рамка вдоль кривой без закручивания (параллельный перенос).
pub fn frames(path: &[Vec3]) -> Vec<(Vec3, Vec3, Vec3)> {
    let n = path.len();
    let dir = |k: usize| {
        let a = path[k.saturating_sub(1)];
        let b = path[(k + 1).min(n - 1)];
        (b - a).normalize_or(Vec3::Y)
    };
    let mut out = Vec::with_capacity(n);
    let t0 = dir(0);
    let (mut x, _) = t0.any_orthonormal_pair();
    for k in 0..n {
        let t = dir(k);
        x = (x - t * x.dot(t)).normalize_or(t.any_orthonormal_vector());
        let y = t.cross(x);
        out.push((t, x, y));
    }
    out
}

impl Geo {
    /// Поверхность из (nu × nv) клеток. `f(u, v)` при u, v в 0..1 → место и краска.
    /// `wrap_u`: по u замкнута (u = 1 совпадает с u = 0, нормали сшиты). `flip` — развернуть лицо.
    /// Возвращает номер первой вершины.
    pub fn grid(&mut self, nu: usize, nv: usize, wrap_u: bool, flip: bool, f: impl Fn(f32, f32) -> (Vec3, Paint)) -> usize {
        let (nu, nv) = (nu.max(1), nv.max(1));
        let cols = nu + 1;
        let mut pos = Vec::with_capacity(cols * (nv + 1));
        let mut paint = Vec::with_capacity(cols * (nv + 1));
        for j in 0..=nv {
            for i in 0..=nu {
                let u = if wrap_u && i == nu { 0.0 } else { i as f32 / nu as f32 };
                let (p, c) = f(u, j as f32 / nv as f32);
                pos.push(p);
                paint.push(c);
            }
        }
        let at = |i: usize, j: usize| j * cols + i;
        // Сглаженные нормали: сумма нормалей треугольников (длина = вес площади).
        let mut normal = vec![Vec3::ZERO; pos.len()];
        let mut tris = Vec::with_capacity(nu * nv * 2);
        for j in 0..nv {
            for i in 0..nu {
                let q = [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)];
                for t in [[q[0], q[1], q[2]], [q[0], q[2], q[3]]] {
                    let t = if flip { [t[0], t[2], t[1]] } else { t };
                    let n = (pos[t[1]] - pos[t[0]]).cross(pos[t[2]] - pos[t[0]]);
                    if !n.is_finite() || n.length_squared() < 1e-14 {
                        continue;
                    }
                    for k in t {
                        normal[k] += n;
                    }
                    tris.push(t);
                }
            }
        }
        if wrap_u {
            for j in 0..=nv {
                let s = normal[at(0, j)] + normal[at(nu, j)];
                normal[at(0, j)] = s;
                normal[at(nu, j)] = s;
            }
        }
        // UV в метрах: по u — длина вдоль ряда, по v — вдоль столбца.
        let mut uv = vec![[0.0f32; 2]; pos.len()];
        for j in 0..=nv {
            for i in 1..=nu {
                uv[at(i, j)][0] = uv[at(i - 1, j)][0] + pos[at(i, j)].distance(pos[at(i - 1, j)]);
            }
        }
        for i in 0..=nu {
            for j in 1..=nv {
                uv[at(i, j)][1] = uv[at(i, j - 1)][1] + pos[at(i, j)].distance(pos[at(i, j - 1)]);
            }
        }
        let first = self.len();
        for k in 0..pos.len() {
            let n = normal[k].normalize_or(Vec3::Y);
            self.raw(pos[k], n, uv[k], paint[k].data, paint[k].color());
        }
        for t in tris {
            self.index(t.map(|k| (first + k) as u32));
        }
        first
    }

    /// Труба по кривой `path` с радиусом `radius(t)` (t 0..1 по длине), `sides` граней по кругу.
    /// `tip`/`base` — скруглить конец/начало полусферой. `paint(t, угол 0..1)`.
    #[allow(clippy::too_many_arguments)]
    pub fn sweep(&mut self, path: &[Vec3], sides: usize, base: bool, tip: bool, radius: impl Fn(f32) -> f32, paint: impl Fn(f32, f32) -> Paint) -> usize {
        if path.len() < 2 {
            return self.len();
        }
        let fr = frames(path);
        let mut len = vec![0.0f32];
        for k in 1..path.len() {
            len.push(len[k - 1] + path[k].distance(path[k - 1]));
        }
        let total = len[path.len() - 1].max(1e-4);
        // Кольца: (центр, рамка, радиус, t). На концах — четверть круга из колец.
        let mut rings: Vec<(Vec3, (Vec3, Vec3, Vec3), f32, f32)> = Vec::new();
        const CAP: usize = 4;
        if base {
            let (c, f, r) = (path[0], fr[0], radius(0.0));
            for k in 0..CAP {
                let a = FRAC_PI_2 * (1.0 - k as f32 / CAP as f32);
                rings.push((c - f.0 * r * a.sin(), f, r * a.cos().max(0.0), 0.0));
            }
        }
        for k in 0..path.len() {
            let t = len[k] / total;
            rings.push((path[k], fr[k], radius(t), t));
        }
        if tip {
            let n = path.len() - 1;
            let (c, f, r) = (path[n], fr[n], radius(1.0));
            for k in 1..=CAP {
                let a = FRAC_PI_2 * k as f32 / CAP as f32;
                rings.push((c + f.0 * r * a.sin(), f, r * a.cos().max(0.0), 1.0));
            }
        }
        let nv = rings.len() - 1;
        self.grid(sides, nv, true, false, |u, v| {
            let (c, (_, x, y), r, t) = rings[((v * nv as f32).round() as usize).min(nv)];
            let a = u * TAU;
            (c + (x * a.cos() + y * a.sin()) * r, paint(t, u))
        })
    }

    /// Бугристое тело вокруг `at` с полуосями `r`; `shape(направление)` — множитель радиуса.
    /// Ниже `floor` (доля полуоси y, −1..1) срезано плоско — «утоплено в песок».
    #[allow(clippy::too_many_arguments)]
    pub fn blob(&mut self, at: Vec3, r: Vec3, rings: usize, sides: usize, floor: f32, shape: impl Fn(Vec3) -> f32, paint: impl Fn(Vec3) -> Paint) -> usize {
        self.grid(sides, rings, true, true, |u, v| {
            let lat = -FRAC_PI_2 + v * std::f32::consts::PI;
            let lon = u * TAU;
            let d = Vec3::new(lat.cos() * lon.cos(), lat.sin(), lat.cos() * lon.sin());
            let mut p = d * r * shape(d);
            p.y = p.y.max(floor * r.y);
            (at + p, paint(d))
        })
    }

    /// Лента по кривой: ширина `width(t)`, поперёк — `side(t)` (единичный, поперёк пути), `cols`
    /// клеток поперёк. Двусторонняя (материал без отсечения граней).
    pub fn ribbon(&mut self, path: &[Vec3], cols: usize, width: impl Fn(f32) -> f32, side: impl Fn(f32) -> Vec3, paint: impl Fn(f32, f32) -> Paint) -> usize {
        if path.len() < 2 {
            return self.len();
        }
        let nv = path.len() - 1;
        self.grid(cols, nv, false, false, |u, v| {
            let k = ((v * nv as f32).round() as usize).min(nv);
            let w = width(v);
            (path[k] + side(v) * (u - 0.5) * w, paint(v, u))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn normals_point_out(g: &Geo, from: usize, center: impl Fn(Vec3) -> Vec3) -> f32 {
        let (mut ok, mut all) = (0, 0);
        for k in from..g.len() {
            let p = Vec3::from_array(g.p[k]);
            let n = Vec3::from_array(g.n[k]);
            assert!(n.is_finite() && (n.length() - 1.0).abs() < 1e-3);
            all += 1;
            if n.dot(p - center(p)) > 0.0 {
                ok += 1;
            }
        }
        ok as f32 / all as f32
    }

    #[test]
    fn smooth_shapes_face_outward_and_share_vertices() {
        let mut g = Geo::default();
        let first = g.blob(Vec3::ZERO, Vec3::splat(1.0), 8, 12, -1.0, |_| 1.0, |_| Paint::new(0));
        assert!(normals_point_out(&g, first, |_| Vec3::ZERO) > 0.97);
        // Вершины общие: треугольников заметно больше, чем вершин / 3.
        assert!(g.idx.len() / 3 > g.len() - first);

        let mut g = Geo::default();
        let path: Vec<Vec3> = (0..6).map(|k| Vec3::new(0.0, k as f32 * 0.2, 0.0)).collect();
        let first = g.sweep(&path, 8, false, true, |t| 0.1 * (1.0 - 0.5 * t), |_, _| Paint::new(0));
        assert!(normals_point_out(&g, first, |p| Vec3::new(0.0, p.y.min(1.0), 0.0)) > 0.9);
        for c in &g.c {
            assert!(c[3] >= 2.0, "краска кодируется a ≥ 2");
        }
        // UV в метрах: вдоль трубы растёт до её длины (с концом).
        let vmax = g.uv.iter().map(|u| u[1]).fold(0.0, f32::max);
        assert!(vmax > 0.9 && vmax < 1.3, "{vmax}");
    }
}
