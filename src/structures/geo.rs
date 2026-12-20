//! Гладкая геометрия построек: брёвна, доски со скруглёнными рёбрами, тела вращения,
//! гнутые камни, ткань. Сглаженные нормали, цвет в вершинах, без текстур и без кубиков:
//! пиксельный вид даёт общий фильтр экрана (`pixel.rs`).

use crate::sky::linear;
use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use std::f32::consts::TAU;

pub type Rgb = [f32; 3];

/// Коробка столкновений (низ, верх) в своих координатах постройки.
pub type Box3 = (Vec3, Vec3);

/// Сборщик меша с индексами. Всё, что добавляется, проходит через текущий перенос `xf`.
pub struct Geo {
    pos: Vec<[f32; 3]>,
    nrm: Vec<[f32; 3]>,
    col: Vec<[f32; 4]>,
    uv: Vec<[f32; 2]>,
    idx: Vec<u32>,
    pub xf: Transform,
    /// Коробки столкновений (уже в осях постройки).
    pub solids: Vec<Box3>,
    /// Вид материала для всего, что добавляется (вместо подбора по цвету `classify`):
    /// например 6 — крашеное без ржавчины, 4 — камень/бетон.
    pub kind: Option<u8>,
}

impl Default for Geo {
    fn default() -> Self {
        Self { pos: Vec::new(), nrm: Vec::new(), col: Vec::new(), uv: Vec::new(), idx: Vec::new(), xf: Transform::IDENTITY, solids: Vec::new(), kind: None }
    }
}

/// Смешать два цвета.
pub fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

pub fn shade(c: Rgb, k: f32) -> Rgb {
    [c[0] * k, c[1] * k, c[2] * k]
}

/// Вид материала для шейдера построек: 1 дерево, 2 ткань, 3 металл, 4 камень, 5 верёвка,
/// 6 крашеная обшивка (белые и бирюзовые панели Velora: без ржавых пятен металла).
/// По ближайшему цвету палитры (оттенок важнее яркости: доски бывают светлые и тёмные).
pub fn classify(c: Rgb) -> u8 {
    use super::models::palette::*;
    const TABLE: [(Rgb, u8); 18] = [
        (WOOD, 1), (WOOD_GRAY, 1), (WOOD_DARK, 1), ([0.80, 0.66, 0.46], 1),
        (CANVAS, 2), (CANVAS_TEAL, 2), ([0.52, 0.30, 0.24], 2), ([0.68, 0.36, 0.30], 2),
        (IRON, 3), (RUST, 3), (WHITE_PANEL, 6), (TEAL, 6), ([0.72, 0.74, 0.76], 6),
        (STONE, 4), (ROCK, 4), (CONCRETE, 4), (DIRT, 4),
        (ROPE, 5),
    ];
    let v = Vec3::from_array(c);
    let sum = (v.x + v.y + v.z).max(1e-3);
    let (ch, lum) = (v / sum, sum / 3.0);
    let mut best = (f32::MAX, 0u8);
    for (p, k) in TABLE {
        let q = Vec3::from_array(p);
        let qs = q.x + q.y + q.z;
        let d = (ch - q / qs).length() * 6.0 + (lum - qs / 3.0).abs();
        if d < best.0 {
            best = (d, k);
        }
    }
    // Почти чёрное (угли, щели) и слишком далёкое (свечение, ягоды) — без узора.
    if lum < 0.16 || best.0 > 0.45 { 0 } else { best.1 }
}

/// Ортонормальный базис вокруг оси.
fn basis(axis: Vec3) -> (Vec3, Vec3) {
    let u = if axis.y.abs() > 0.9 { Vec3::X } else { Vec3::Y };
    let u = (u - axis * u.dot(axis)).normalize();
    (u, axis.cross(u))
}

impl Geo {
    pub fn is_empty(&self) -> bool {
        self.idx.is_empty()
    }

    /// Сколько вершин уже есть (для `plane_uv`).
    pub fn verts(&self) -> usize {
        self.pos.len()
    }

    /// uv вершин начиная с `from` — координаты в плоскости окна (м) от его середины `c`
    /// по осям `side` и `up` (окна, window.wesl: комната за стеклом по центру окна).
    pub fn plane_uv(&mut self, from: usize, c: Vec3, side: Vec3, up: Vec3) {
        for i in from..self.pos.len() {
            let d = Vec3::from_array(self.pos[i]) - c;
            self.uv[i] = [d.dot(side), d.dot(up)];
        }
    }

    /// Вершина: точка, нормаль, цвет и `uv` в метрах по поверхности (u — вдоль волокон).
    /// Альфа цвета несёт вид материала (`classify`), его читает шейдер построек.
    fn vert(&mut self, p: Vec3, n: Vec3, c: Rgb, uv: Vec2) -> u32 {
        let i = self.pos.len() as u32;
        self.pos.push(self.xf.transform_point(p).to_array());
        self.nrm.push((self.xf.rotation * n).normalize_or(Vec3::Y).to_array());
        let mut col = linear(c);
        col[3] = self.kind.unwrap_or_else(|| classify(c)) as f32 / 8.0;
        self.col.push(col);
        self.uv.push(uv.to_array());
        i
    }

    fn tri(&mut self, a: u32, b: u32, c: u32) {
        self.idx.extend_from_slice(&[a, b, c]);
    }

    /// Сделать `f` со сдвигом и поворотом поверх текущего переноса.
    pub fn at(&mut self, tf: Transform, f: impl FnOnce(&mut Geo)) {
        let old = self.xf;
        self.xf = old * tf;
        f(self);
        self.xf = old;
    }

    /// Коробка столкновений по двум углам в осях текущего переноса (поворот только вокруг Y).
    pub fn solid(&mut self, a: Vec3, b: Vec3) {
        let (p, q) = (self.xf.transform_point(a), self.xf.transform_point(b));
        let (lo, hi) = (p.min(q), p.max(q));
        // Повёрнутая коробка: берём все углы.
        let mut l = lo;
        let mut h = hi;
        for k in 0..8 {
            let c = Vec3::new(if k & 1 == 0 { a.x } else { b.x }, if k & 2 == 0 { a.y } else { b.y }, if k & 4 == 0 { a.z } else { b.z });
            let w = self.xf.transform_point(c);
            l = l.min(w);
            h = h.max(w);
        }
        self.solids.push((l, h));
    }

    /// Сетка `nu`×`nv` точек `f(u, v)` (u, v от 0 до 1). Нормали по соседям; `flip` — смотреть в другую сторону.
    pub fn surface(&mut self, nu: usize, nv: usize, flip: bool, f: impl Fn(f32, f32) -> (Vec3, Rgb)) {
        let at = |i: usize, j: usize| f(i as f32 / (nu - 1) as f32, j as f32 / (nv - 1) as f32);
        // Длины сторон по средним линиям сетки: uv в метрах.
        let lu: f32 = (0..nu - 1).map(|i| at(i, nv / 2).0.distance(at(i + 1, nv / 2).0)).sum();
        let lv: f32 = (0..nv - 1).map(|j| at(nu / 2, j).0.distance(at(nu / 2, j + 1).0)).sum();
        let mut base = Vec::with_capacity(nu * nv);
        for j in 0..nv {
            for i in 0..nu {
                let (p, c) = at(i, j);
                let (pu0, pu1) = (at(i.saturating_sub(1), j).0, at((i + 1).min(nu - 1), j).0);
                let (pv0, pv1) = (at(i, j.saturating_sub(1)).0, at(i, (j + 1).min(nv - 1)).0);
                let mut n = (pu1 - pu0).cross(pv1 - pv0).normalize_or(Vec3::Y);
                if flip {
                    n = -n;
                }
                let (u, v) = (i as f32 / (nu - 1) as f32 * lu, j as f32 / (nv - 1) as f32 * lv);
                base.push(self.vert(p, n, c, if lu >= lv { Vec2::new(u, v) } else { Vec2::new(v, u) }));
            }
        }
        for j in 0..nv - 1 {
            for i in 0..nu - 1 {
                let (a, b, c, d) = (base[j * nu + i], base[j * nu + i + 1], base[(j + 1) * nu + i], base[(j + 1) * nu + i + 1]);
                if flip {
                    self.tri(a, d, b);
                    self.tri(a, c, d);
                } else {
                    self.tri(a, b, d);
                    self.tri(a, d, c);
                }
            }
        }
    }

    /// Поле квадратов `nu`×`nv` вершин: остаются только те, где `keep(i, j)`. `f` — точка, нормаль и цвет вершины.
    /// Обход — лицом вверх (u вдоль +X, v вдоль +Z).
    pub fn field(&mut self, nu: usize, nv: usize, keep: impl Fn(usize, usize) -> bool, f: impl Fn(usize, usize) -> (Vec3, Vec3, Rgb)) {
        let mut at = vec![u32::MAX; nu * nv];
        for j in 0..nv - 1 {
            for i in 0..nu - 1 {
                if !keep(i, j) {
                    continue;
                }
                let [a, b, c, d] = [(i, j), (i + 1, j), (i, j + 1), (i + 1, j + 1)].map(|(i, j)| {
                    let k = j * nu + i;
                    if at[k] == u32::MAX {
                        let (p, n, col) = f(i, j);
                        at[k] = self.vert(p, n, col, p.xz());
                    }
                    at[k]
                });
                self.tri(a, d, b);
                self.tri(a, c, d);
            }
        }
    }

    /// Труба от `a` к `b` с радиусами `ra`, `rb`, гладкая; `cap` — закрыть торцы цветом `end`.
    #[allow(clippy::too_many_arguments)]
    pub fn tube(&mut self, a: Vec3, b: Vec3, ra: f32, rb: f32, sides: usize, c: Rgb, end: Option<Rgb>) {
        let axis = (b - a).normalize_or(Vec3::Y);
        let (u, v) = basis(axis);
        let mut ring = Vec::with_capacity(sides * 2 + 2);
        for s in 0..=sides {
            let t = s as f32 / sides as f32 * TAU;
            let d = u * t.cos() + v * t.sin();
            // Лёгкая неровность цвета по кругу: дерево и металл не плоские.
            let k = 0.94 + 0.06 * (t * 3.0).sin();
            let around = t * (ra + rb) * 0.5;
            let len = a.distance(b);
            ring.push((self.vert(a + d * ra, d, shade(c, k), Vec2::new(0.0, around)), self.vert(b + d * rb, d, shade(c, k), Vec2::new(len, around))));
        }
        for s in 0..sides {
            let (a0, b0) = ring[s];
            let (a1, b1) = ring[s + 1];
            self.tri(a0, b1, b0);
            self.tri(a0, a1, b1);
        }
        if let Some(e) = end {
            for (p, r, n) in [(a, ra, -axis), (b, rb, axis)] {
                let mid = self.vert(p, n, e, Vec2::ZERO);
                let first = self.pos.len() as u32;
                for s in 0..=sides {
                    let t = s as f32 / sides as f32 * TAU;
                    let o = Vec2::new(t.cos(), t.sin()) * r * 0.97;
                    self.vert(p + (u * t.cos() + v * t.sin()) * r * 0.97, n, mix(e, c, 0.35), o);
                }
                for s in 0..sides as u32 {
                    if n == axis {
                        self.tri(mid, first + s, first + s + 1);
                    } else {
                        self.tri(mid, first + s + 1, first + s);
                    }
                }
            }
        }
    }

    /// Бревно: труба с годичными кольцами на торцах.
    pub fn log(&mut self, a: Vec3, b: Vec3, r: f32, c: Rgb) {
        self.tube(a, b, r, r * 0.96, 10, c, Some(mix(c, [0.86, 0.72, 0.52], 0.55)));
    }

    /// Ломаная из труб (верёвка, трубопровод), стыки скруглены шариками.
    pub fn rope(&mut self, pts: &[Vec3], r: f32, c: Rgb) {
        for w in pts.windows(2) {
            self.tube(w[0], w[1], r, r, 6, c, None);
        }
        for p in &pts[1..pts.len().saturating_sub(1)] {
            self.blob(*p, Vec3::splat(r), c, 0.0, 0);
        }
    }

    /// Коробка со скруглёнными рёбрами: центр, половины размеров, радиус скругления.
    /// `taper` расширяет верх (тачка, ящик-корыто), `bend` гнёт вдоль X по дуге радиуса `bend` (камни колодца).
    #[allow(clippy::too_many_arguments)]
    pub fn rbox_ex(&mut self, c: Vec3, half: Vec3, r: f32, col: impl Fn(Vec3, Vec3) -> Rgb, taper: f32, bend: Option<f32>) {
        self.rbox_inner(c, half, r, col, taper, bend, 0);
    }

    /// Как `rbox_ex`, но у граней из `open` (биты: 0 +X, 1 −X, 2 +Y, 3 −Y, 4 +Z, 5 −Z)
    /// нет плоской середины (±(половина − радиус)): её закрывают своими панелями с проёмами
    /// (полые блоки с настоящими окнами). Скругления и углы остаются.
    pub fn rbox_open(&mut self, c: Vec3, half: Vec3, r: f32, col: impl Fn(Vec3, Vec3) -> Rgb, open: u8) {
        self.rbox_inner(c, half, r, col, 0.0, None, open);
    }

    #[allow(clippy::too_many_arguments)]
    fn rbox_inner(&mut self, c: Vec3, half: Vec3, r: f32, col: impl Fn(Vec3, Vec3) -> Rgb, taper: f32, bend: Option<f32>, open: u8) {
        let r = r.min(half.min_element() * 0.95).max(0.001);
        let inner = half - Vec3::splat(r);
        // На каждой грани сетка 4×4: края, начало скругления, конец скругления.
        let g = |h: f32, i: f32| -> [f32; 4] { [-h, -(h - i), h - i, h] };
        let faces: [(Vec3, Vec3, Vec3); 6] = [
            (Vec3::X, Vec3::Y, Vec3::Z),
            (Vec3::NEG_X, Vec3::Z, Vec3::Y),
            (Vec3::Y, Vec3::Z, Vec3::X),
            (Vec3::NEG_Y, Vec3::X, Vec3::Z),
            (Vec3::Z, Vec3::X, Vec3::Y),
            (Vec3::NEG_Z, Vec3::Y, Vec3::X),
        ];
        for (fi, (n, a, b)) in faces.into_iter().enumerate() {
            let ha = (a.abs() * half).max_element();
            let hb = (b.abs() * half).max_element();
            let hn = (n.abs() * half).max_element();
            let (ga, gb) = (g(ha, r), g(hb, r));
            let mut ids = [0u32; 16];
            for (j, vb) in gb.iter().enumerate() {
                for (i, va) in ga.iter().enumerate() {
                    let q = n * hn + a * *va + b * *vb;
                    let cl = q.clamp(-inner, inner);
                    let dir = (q - cl).normalize_or(n);
                    let mut p = cl + dir * r;
                    let mut nn = dir;
                    // Расширение кверху.
                    if taper != 0.0 {
                        let k = 1.0 + taper * (p.y + half.y) / (2.0 * half.y);
                        p.x *= k;
                        p.z *= k;
                    }
                    if let Some(rad) = bend {
                        // X вдоль дуги, Z от центра наружу.
                        let ang = p.x / rad;
                        let rr = rad + p.z;
                        let np = Vec3::new(rr * ang.sin(), p.y, rr * ang.cos() - rad);
                        let rotn = Quat::from_rotation_y(ang);
                        nn = rotn * Vec3::new(nn.x, nn.y, nn.z);
                        p = np;
                    }
                    let color = col(p, nn);
                    // u — вдоль длинной стороны грани (волокна доски вдоль доски).
                    let uv = if ha >= hb { Vec2::new(q.dot(a), q.dot(b)) } else { Vec2::new(q.dot(b), q.dot(a)) };
                    ids[j * 4 + i] = self.vert(c + p, nn, color, uv);
                }
            }
            for j in 0..3 {
                for i in 0..3 {
                    if i == 1 && j == 1 && open & (1 << fi) != 0 {
                        continue;
                    }
                    let (p0, p1, p2, p3) = (ids[j * 4 + i], ids[j * 4 + i + 1], ids[(j + 1) * 4 + i], ids[(j + 1) * 4 + i + 1]);
                    self.tri(p0, p1, p3);
                    self.tri(p0, p3, p2);
                }
            }
        }
    }

    /// Доска или брус со скруглёнными рёбрами одного цвета (чуть светлее сверху).
    pub fn beam(&mut self, c: Vec3, half: Vec3, color: Rgb) {
        let r = (half.min_element() * 0.35).min(0.05);
        self.rbox_ex(c, half, r, |_, n| shade(color, 0.9 + 0.1 * n.y.max(0.0)), 0.0, None);
    }

    /// Брус из точки `a` в точку `b` сечением `w`×`h` (повёрнут по направлению).
    pub fn beam_to(&mut self, a: Vec3, b: Vec3, w: f32, h: f32, color: Rgb) {
        let d = b - a;
        let len = d.length();
        if len < 1e-4 {
            return;
        }
        let rot = Quat::from_rotation_arc(Vec3::X, d / len);
        self.at(Transform::from_translation((a + b) * 0.5).with_rotation(rot), |g| g.beam(Vec3::ZERO, Vec3::new(len * 0.5, h * 0.5, w * 0.5), color));
    }

    /// Тело вращения вокруг Y: профиль (радиус, высота) снизу вверх, цвет по номеру точки профиля.
    pub fn lathe(&mut self, c: Vec3, prof: &[(f32, f32)], sides: usize, col: impl Fn(usize) -> Rgb) {
        let n = prof.len();
        let mut rows: Vec<Vec<u32>> = Vec::with_capacity(n);
        for (k, &(r, y)) in prof.iter().enumerate() {
            // Нормаль по соседям профиля.
            let (r0, y0) = prof[k.saturating_sub(1)];
            let (r1, y1) = prof[(k + 1).min(n - 1)];
            let t = Vec2::new(r1 - r0, y1 - y0).normalize_or(Vec2::Y);
            let nn2 = Vec2::new(t.y, -t.x);
            let mut row = Vec::with_capacity(sides + 1);
            for s in 0..=sides {
                let a = s as f32 / sides as f32 * TAU;
                let d = Vec3::new(a.cos(), 0.0, a.sin());
                let nrm = d * nn2.x + Vec3::Y * nn2.y;
                row.push(self.vert(c + d * r + Vec3::Y * y, nrm, col(k), Vec2::new(y, a * r.max(0.05))));
            }
            rows.push(row);
        }
        for k in 0..n - 1 {
            for s in 0..sides {
                let (a, b, cc, d) = (rows[k][s], rows[k][s + 1], rows[k + 1][s], rows[k + 1][s + 1]);
                self.tri(a, cc, d);
                self.tri(a, d, b);
            }
        }
    }

    /// Шар-комок с неровностью `bump` (камни, руда, угли). `seed` — свой рисунок неровности.
    pub fn blob(&mut self, c: Vec3, r: Vec3, col: Rgb, bump: f32, seed: u32) {
        let (nu, nv) = (12, 8);
        let s = seed as f32 * 1.37;
        self.surface(nu, nv, true, |u, v| {
            let th = u * TAU;
            let ph = (v - 0.5) * std::f32::consts::PI;
            let d = Vec3::new(ph.cos() * th.cos(), ph.sin(), ph.cos() * th.sin());
            let wob = 1.0 + bump * ((th * 3.0 + s).sin() * (ph * 2.0 + s * 0.7).cos() + 0.5 * (th * 5.0 - s).cos());
            let k = 0.88 + 0.12 * d.y;
            (c + d * r * wob, shade(col, k))
        });
    }

    /// Плоский выпуклый многоугольник веером от середины, лицом в сторону `n` (крышки, торцы).
    pub fn fan(&mut self, pts: &[Vec3], n: Vec3, c: Rgb) {
        if pts.len() < 3 {
            return;
        }
        let mid = pts.iter().copied().sum::<Vec3>() / pts.len() as f32;
        let m = self.vert(mid, n, c, Vec2::ZERO);
        let first = self.pos.len() as u32;
        for p in pts {
            let d = *p - mid;
            self.vert(*p, n, c, Vec2::new(d.x + d.y, d.z));
        }
        // Обход против часовой, если смотреть со стороны `n`.
        let facing = (pts[0] - mid).cross(pts[1] - mid).dot(n) > 0.0;
        let k = pts.len() as u32;
        for s in 0..k {
            let (a, b) = (first + s, first + (s + 1) % k);
            if facing { self.tri(m, a, b) } else { self.tri(m, b, a) }
        }
    }

    /// Треугольники с цветом (для выгрузки моделей в тестах).
    #[cfg(test)]
    pub fn triangles(&self) -> Vec<([Vec3; 3], [f32; 4])> {
        self.idx.chunks(3).map(|t| ([0, 1, 2].map(|k| Vec3::from_array(self.pos[t[k] as usize])), self.col[t[0] as usize])).collect()
    }

    /// Добавить другую модель в текущем переносе.
    pub fn append(&mut self, o: Geo) {
        let base = self.pos.len() as u32;
        let rot = self.xf.rotation;
        self.pos.extend(o.pos.iter().map(|p| self.xf.transform_point(Vec3::from(*p)).to_array()));
        self.nrm.extend(o.nrm.iter().map(|n| (rot * Vec3::from(*n)).to_array()));
        self.col.extend(o.col);
        self.uv.extend(o.uv);
        self.idx.extend(o.idx.iter().map(|i| i + base));
    }

    /// Все вершины по порядку.
    pub fn points(&self) -> impl Iterator<Item = Vec3> + '_ {
        self.pos.iter().map(|p| Vec3::from(*p))
    }

    pub fn build(self) -> Mesh {
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.pos)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.nrm)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.col)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uv)
            .with_inserted_indices(Indices::U32(self.idx))
    }
}

/// Простой детерминированный случайный поток для моделей.
pub struct Dice(u64);

impl Dice {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x2545_F491_4F6C_DD1D | 1)
    }
    pub fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
    pub fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.next()
    }
}
