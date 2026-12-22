//! Ламинария и водоросли пучками (Update 6.3, «принцип рыбы»): гладкие ленты из `Geo::grid`,
//! пиксельный вид даёт шейдер (underwater.wesl, режим 1). Один `Inst` — один пучок.
//!
//! Четыре вида пучка по номеру варианта (`variant % 4`):
//! 0. ленточная ламинария — длинные узкие ленты с волнистым краем, почти прямые;
//! 1. листостебельная — тонкие стебли с очерёдными ланцетными листьями (как на референсах);
//! 2. широкая волнистая — несколько широких гофрированных листьев-лопастей;
//! 3. кустик — много узких лент, дугой наружу.
//!
//! Краска: палитра «kelp» по `variant / 4`, низ без акцента и темнее, акцент — на верху и кончиках.
//! В `Paint.data`: x — высота вершины над основанием пучка в метрах (0 у дна: основание стоит),
//! y — фаза качания (0..1, своя у пучка и чуть своя у каждой ленты). Самая высокая лента — ровно
//! `i.size` (расстановка гарантирует, что верх под водой); качание её не поднимает.

use super::config::cfg;
use super::decor_mesh::Geo;
use super::placement::Inst;
use super::shape::Paint;
use crate::nature::models::Rng;
use bevy::prelude::*;
use std::f32::consts::{PI, TAU};

/// Пучков-форм: ленточная, листостебельная, широкая, кустик.
pub const SHAPES: u32 = 4;
/// Шаг рядов по длине ленты, м (меньше — глаже изгиб, больше треугольников).
const ROW: f32 = 0.42;
/// Корни чуть утоплены в песок: на неровном дне не видно щели.
const SINK: f32 = 0.08;

/// Форма пучка по варианту.
pub fn shape_of(variant: u32) -> u32 {
    variant % SHAPES
}

/// Пучок водорослей высотой `i.size` в точке `at` (координаты меша чанка).
pub fn tuft(g: &mut Geo, i: &Inst, at: Vec3) {
    let mut r = Rng::new(i.variant as u64 * 7919 + 101);
    r.next();
    let f = cfg();
    let palette = f.palette_for("kelp", i.variant / SHAPES);
    let (lo, hi) = (f.kelp_blades.0.max(1), f.kelp_blades.1.max(f.kelp_blades.0.max(1)));
    // Сколько лент: у каждой формы своя доля диапазона из конфига.
    let pick = |r: &mut Rng, a: f32, b: f32| {
        let span = (hi - lo) as f32;
        (lo as f32 + span * r.range(a, b)).round().clamp(lo as f32, hi as f32) as usize
    };
    let size = i.size.max(0.3);
    let up = Vec3::Y.lerp(i.normal.normalize_or(Vec3::Y), 0.25).normalize();
    let rot = Quat::from_rotation_arc(Vec3::Y, up) * Quat::from_rotation_y(i.yaw);
    let tint = r.range(0.95, 1.15);
    let phase0 = (i.variant as f32 * 0.618_034).fract();
    let shape = shape_of(i.variant);
    let count = match shape {
        0 => pick(&mut r, 0.35, 0.85),
        1 => pick(&mut r, 0.15, 0.4),
        2 => pick(&mut r, 0.0, 0.35),
        _ => pick(&mut r, 0.6, 1.0),
    };
    let from = g.len();
    // Самая высокая лента — первая, остальные ниже (от трети до почти полной).
    for b in 0..count {
        let frac = if b == 0 { 1.0 } else { r.range(0.35, 0.95) };
        let around = TAU * (b as f32 + r.range(-0.3, 0.3)) / count as f32;
        let out = Vec3::new(around.cos(), 0.0, around.sin());
        let spread = match shape {
            3 => 0.18,
            2 => 0.12,
            _ => 0.09,
        } * size.max(0.01).sqrt();
        let blade = Blade {
            root: out * spread * r.range(0.2, 1.0),
            out,
            height: size * frac,
            tint: tint * r.range(0.88, 1.12),
            phase: (phase0 + r.range(0.0, 0.18)).fract(),
            twist: r.range(-1.2, 1.2),
            seed: r.range(0.0, 100.0),
            palette,
        };
        match shape {
            0 => blade.ribbon(g, &mut r, size),
            1 => blade.frond(g, &mut r, size),
            2 => blade.broad(g, &mut r),
            _ => blade.bushy(g, &mut r),
        }
    }
    // Листья и гофр могут чуть выйти выше `size`: сжать пучок по высоте (от корней), вес — заново.
    let top = g.p[from..].iter().map(|p| p[1]).fold(f32::MIN, f32::max);
    if top > size {
        let k = (size + SINK) / (top + SINK);
        for v in from..g.len() {
            g.p[v][1] = (g.p[v][1] + SINK) * k - SINK;
            let n = Vec3::from_array(g.n[v]);
            g.n[v] = Vec3::new(n.x, n.y / k, n.z).normalize_or(Vec3::Y).to_array();
            g.data[v][0] = g.p[v][1].max(0.0);
        }
    }
    g.transform(from, rot, at);
}

/// Одна лента пучка (в осях пучка: основание в нуле, вверх — Y).
struct Blade {
    root: Vec3,
    out: Vec3,
    height: f32,
    tint: f32,
    phase: f32,
    twist: f32,
    seed: f32,
    palette: u32,
}

/// Изгиб: наклон наружу, дуга к концу и лёгкая змейка вбок.
#[derive(Clone, Copy)]
struct Bend {
    lean: f32,
    arc: f32,
    wob: f32,
}

impl Bend {
    fn new(r: &mut Rng, lean: (f32, f32), arc: (f32, f32), wob: (f32, f32)) -> Self {
        Self { lean: r.range(lean.0, lean.1), arc: r.range(arc.0, arc.1), wob: r.range(wob.0, wob.1) }
    }

    /// Точка ленты высотой `h` по доле `t`: по Y ровно от −SINK до `h`, вбок — изгиб.
    fn at(&self, b: &Blade, h: f32, t: f32) -> Vec3 {
        let y = -SINK + (h + SINK) * t;
        let side = Vec3::new(-b.out.z, 0.0, b.out.x);
        let wave = (t * 2.3 + b.seed).sin() * self.wob * t;
        b.root + Vec3::Y * y + b.out * h * (self.lean * t + self.arc * t * t) + side * h * wave
    }
}

impl Blade {
    /// Краска вершины: `t` — доля длины ленты, `y` — высота над дном, `edge` 0..1 — к краю ленты.
    fn paint(&self, t: f32, y: f32, edge: f32, tip_from: f32) -> Paint {
        // Акцент: кончик и светлые края в верхней половине; у основания никогда.
        let tip = ((t - tip_from) / (1.0 - tip_from).max(0.05)).clamp(0.0, 1.0);
        let rim = edge * ((t - 0.45) / 0.3).clamp(0.0, 1.0) * 0.75;
        // Низ темнее ступеньками, без длинной плавной растяжки.
        let dark = if t < 0.18 {
            0.74
        } else if t < 0.32 {
            0.87
        } else {
            1.0
        };
        Paint::new(self.palette).accent(tip.max(rim)).tint(self.tint * dark).data([y.max(0.0), self.phase])
    }

    /// Лента по `path(t)` шириной `width(t)`: поперёк `cols` клеток, гофр — сдвиг по нормали ленты.
    #[allow(clippy::too_many_arguments)]
    fn strip(&self, g: &mut Geo, rows: usize, cols: usize, path: impl Fn(f32) -> Vec3, width: impl Fn(f32) -> f32, ruffle: impl Fn(f32, f32) -> f32, tip_from: f32) {
        let step = 1.0 / rows as f32;
        // Поперёк — горизонталь поперёк «наружу», с закруткой по длине.
        let base_side = Vec3::new(-self.out.z, 0.0, self.out.x);
        g.grid(cols, rows, false, false, |u, v| {
            let p = path(v);
            let tan = (path((v + step * 0.5).min(1.0)) - path((v - step * 0.5).max(0.0))).normalize_or(Vec3::Y);
            let side = Quat::from_axis_angle(tan, self.twist * v) * base_side;
            let side = (side - tan * side.dot(tan)).normalize_or(base_side);
            let normal = tan.cross(side);
            let a = u * 2.0 - 1.0;
            let pos = p + side * a * 0.5 * width(v) + normal * ruffle(v, a);
            (pos, self.paint(v, pos.y, a.abs(), tip_from))
        });
    }

    /// Ширина листа: узко у основания, шире к середине, к концу сходится; край неровный.
    fn leaf_width(&self, t: f32, w: f32, pointed: bool) -> f32 {
        let body = (PI * t.powf(0.75)).sin().max(0.0).powf(0.6);
        let neck = 0.22 + 0.78 * (t / 0.12).min(1.0);
        let end = if pointed { (1.0 - t).max(0.0).powf(0.6) } else { (1.0 - t * t * t).max(0.0).sqrt() };
        let noise = 1.0 + 0.16 * (t * 13.0 + self.seed).sin() + 0.08 * (t * 31.0 + self.seed * 1.7).sin();
        w * (0.35 + 0.65 * body).min(end * 1.6) * neck * noise
    }

    fn rows(&self) -> usize {
        ((self.height / ROW).ceil() as usize).clamp(5, 15)
    }

    /// Ленточная ламинария: длинная, узкая, почти прямая, с мелкой волной края.
    fn ribbon(&self, g: &mut Geo, r: &mut Rng, size: f32) {
        let h = self.height;
        let bend = Bend::new(r, (0.02, 0.1), (0.0, 0.12), (0.02, 0.06));
        let w = r.range(0.11, 0.17) * size.max(0.01).sqrt().min(1.8);
        let pointed = r.next() < 0.5;
        let (ruf, seed) = (w * 0.35, self.seed);
        self.strip(
            g,
            self.rows(),
            2,
            |t| bend.at(self, h, t),
            |t| self.leaf_width(t, w, pointed),
            |t, a| a * a * ruf * (t * h * 4.0 + seed).sin() * (t / 0.3).min(1.0),
            0.72,
        );
    }

    /// Широкая волнистая лопасть: гофрированный край, заметный изгиб наружу.
    fn broad(&self, g: &mut Geo, r: &mut Rng) {
        let h = self.height;
        let bend = Bend::new(r, (0.08, 0.2), (0.1, 0.3), (0.03, 0.08));
        let w = r.range(0.2, 0.32) * h.max(0.01).sqrt().clamp(0.7, 1.6);
        let (ruf, seed) = (w * 0.22, self.seed);
        let rows = ((h / 0.3).ceil() as usize).clamp(6, 14);
        self.strip(
            g,
            rows,
            4,
            |t| bend.at(self, h, t),
            |t| self.leaf_width(t, w, false),
            // Гофр: края волной в разные стороны, середина ровная.
            |t, a| a * a * ruf * (t * 9.0 + seed + a * 1.4).sin() * (0.3 + t),
            0.6,
        );
    }

    /// Кустик: много узких лент, дугой наружу.
    fn bushy(&self, g: &mut Geo, r: &mut Rng) {
        let h = self.height;
        let bend = Bend::new(r, (0.15, 0.3), (0.25, 0.55), (0.03, 0.1));
        let w = r.range(0.08, 0.12) * h.max(0.01).sqrt().clamp(0.8, 1.5);
        let rows = ((h / 0.3).ceil() as usize).clamp(5, 10);
        self.strip(g, rows, 2, |t| bend.at(self, h, t), |t| self.leaf_width(t, w, true), |_, a| a * a * w * 0.25, 0.55);
    }

    /// Листостебельная: тонкий стебель-лента и очерёдные ланцетные листья по спирали.
    fn frond(&self, g: &mut Geo, r: &mut Rng, size: f32) {
        let h = self.height;
        let bend = Bend::new(r, (0.03, 0.12), (0.02, 0.15), (0.02, 0.05));
        let sw = 0.035 * size.max(0.01).sqrt().min(1.6);
        self.strip(g, (self.rows() / 2).max(4), 1, |t| bend.at(self, h, t), |t| sw * (1.0 - 0.6 * t), |_, _| 0.0, 0.85);
        // Листья: от 12 % высоты до верха, шаг растёт с высотой (не больше 18 на стебель).
        let n = ((h / 0.22).round() as usize).clamp(5, 18);
        let leaf_len = (0.3 + 0.09 * size).min(0.75);
        for k in 0..n {
            let t = 0.12 + 0.86 * k as f32 / (n - 1) as f32;
            let at = bend.at(self, h, t);
            let around = k as f32 * 2.39996 + self.seed;
            let dir = Vec3::new(around.cos(), 0.0, around.sin());
            // Нижние листья отходят шире, верхние прижаты к стеблю.
            let rise = 0.55 + 0.35 * t + r.range(-0.1, 0.1);
            let len = leaf_len * (1.05 - 0.45 * t * t) * r.range(0.8, 1.15);
            let w = len * r.range(0.24, 0.34);
            let droop = r.range(0.15, 0.35);
            let leaf = Blade { root: at, out: dir, height: len, twist: r.range(-0.5, 0.5), seed: self.seed + k as f32 * 3.1, ..*self };
            let reach = dir * rise.cos() + Vec3::Y * rise.sin();
            leaf.strip(g, 3, 1, |s| at + reach * len * s - Vec3::Y * droop * len * s * s, |s| leaf.leaf_width(s, w, true), |_, _| 0.0, 0.5);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inst(variant: u32, size: f32) -> Inst {
        Inst { id: 0, kind: super::super::placement::Kind::Kelp, variant, pos: Vec3::ZERO, normal: Vec3::Y, yaw: variant as f32 * 0.7, size }
    }

    fn build(variant: u32, size: f32) -> Geo {
        let mut g = Geo::default();
        tuft(&mut g, &inst(variant, size), Vec3::ZERO);
        g
    }

    #[test]
    fn kelp_tuft_is_deterministic_finite_and_in_budget() {
        let mut tris = 0;
        let mut shapes = [0usize; SHAPES as usize];
        let n = 160;
        for k in 0..n {
            let variant = k * 37 + 5;
            let size = 1.0 + (k % 12) as f32 * 0.48;
            let g = build(variant, size);
            let again = build(variant, size);
            assert_eq!(g.p, again.p, "тот же вариант — тот же пучок");
            assert!(!g.is_empty());
            for (p, n) in g.p.iter().zip(&g.n) {
                assert!(Vec3::from_array(*p).is_finite() && Vec3::from_array(*n).is_finite());
                assert!((Vec3::from_array(*n).length() - 1.0).abs() < 1e-3);
            }
            let t = g.idx.len() / 3;
            assert!(t <= 1000, "вариант {variant}: {t} треугольников");
            tris += t;
            shapes[shape_of(variant) as usize] += 1;
            // Самая высокая лента — почти `size` и не выше.
            let top = g.p.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
            assert!(top <= size + 1e-3 && top > size * 0.85, "вариант {variant}: верх {top} при {size}");
        }
        let avg = tris / n as usize;
        println!("в среднем {avg} треугольников на пучок");
        assert!(avg <= 600, "в среднем {avg} треугольников на пучок");
        assert!(shapes.iter().all(|&s| s > 0));
    }

    #[test]
    fn kelp_base_never_sways() {
        for variant in [1, 2, 3, 4, 990, 1967] {
            let g = build(variant, 4.0);
            for (p, d) in g.p.iter().zip(&g.data) {
                // Вес — высота над дном: у корней ноль, растёт кверху.
                assert!(d[0] >= 0.0 && d[0] <= p[1].max(0.0) + 1e-3);
                if p[1] <= 0.0 {
                    assert_eq!(d[0], 0.0);
                }
                assert!((0.0..1.0).contains(&d[1]), "фаза < 1.5: иначе шейдер примет за медузу");
            }
            assert!(g.p.iter().zip(&g.data).any(|(p, d)| p[1] < 0.0 && d[0] == 0.0), "корни утоплены и стоят");
        }
    }

    #[test]
    fn kelp_shapes_differ() {
        // Разные формы — заметно разные: число треугольников и ширина пучка.
        let stats: Vec<(usize, f32)> = (0..SHAPES)
            .map(|s| {
                let g = build(s + 40, 4.0);
                let wide = g.p.iter().map(|p| Vec2::new(p[0], p[2]).length()).fold(0.0, f32::max);
                (g.idx.len() / 3, wide)
            })
            .collect();
        for a in 0..stats.len() {
            for b in a + 1..stats.len() {
                assert!(stats[a] != stats[b]);
            }
        }
    }
}
