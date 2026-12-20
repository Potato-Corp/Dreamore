//! Подводные руины (Update 6.2): постройки древнего народа на глубоком дне у архипелага.
//!
//! Узнаются по трём вещам: всё круглое (кольца из клиновидных камней, круглые помосты, рёбра купола),
//! колонны витые, как раковина, и на камнях светятся знаки. Подземная крепость того же народа
//! должна брать отсюда `ring`, `column` и `glyph`.
//!
//! Варианты (`Site::variant`): 1 — стоячее кольцо-врата, 2 — лестница в никуда, 3 — ротонда с рёбрами купола.
//! Всё не выше 7 м над дном (`sites::RUINS_DEPTH` глубже), оси постройки: вход с −z.

use super::geo::{Dice, Geo, Rgb, mix, shade};
use super::models::Model;
use super::sites::Site;
use crate::camp::ore::Mineral;
use crate::inventory::Item;
use bevy::prelude::*;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

/// Светлый камень колец и ступеней, тёмный камень оснований, бронза, ракушечник и водоросль.
pub(super) const PALE: Rgb = [0.70, 0.73, 0.64];
pub(super) const DEEP: Rgb = [0.33, 0.43, 0.44];
pub(super) const BRONZE: Rgb = [0.62, 0.50, 0.24];
const SHELL: Rgb = [0.78, 0.72, 0.64];
const WEED: Rgb = [0.24, 0.42, 0.27];
const SAND: Rgb = [0.80, 0.72, 0.52];
/// Свет знаков (умножается на `GLOW`): бирюзовый.
pub(super) const SIGN: Rgb = [0.24, 0.72, 0.64];
pub(super) const SIGN_LIGHT: Color = Color::srgb(0.35, 1.0, 0.86);

/// Источник воздуха у руин (оси постройки, x и z): у края площадки сбоку от входа.
pub const VENT: Vec2 = Vec2::new(6.6, -6.2);

pub(super) fn tint(d: &mut Dice) -> Rgb {
    shade(mix(PALE, DEEP, d.range(0.0, 0.28)), d.range(0.88, 1.05))
}

/// Камень со скруглёнными краями: верх светлее, низ в зелени.
pub(super) fn block(g: &mut Geo, c: Vec3, half: Vec3, col: Rgb) {
    g.kind = Some(4);
    let r = (half.min_element() * 0.45).min(0.16);
    g.rbox_ex(c, half, r, |_, n| shade(col, 0.88 + 0.14 * n.y), 0.0, None);
    g.kind = None;
}

/// Насколько знаки ярче остального светящегося: ореол bloom должен быть виден и днём.
const RUNE: Rgb = [0.62, 1.75, 1.55];

/// Светящийся знак (`runes`). Лежит в плоскости XY переноса `tf`, лицом в +Z; `s` — половина размера.
pub(super) fn glyph(glow: &mut Geo, tf: Transform, s: f32, seed: u64) {
    let r = super::runes::rune(seed);
    glow.at(tf, |g| {
        let w = s * 0.075;
        for line in &r.strokes {
            let pts: Vec<Vec3> = line.iter().map(|p| (*p * s).extend(0.0)).collect();
            g.rope(&pts, w, RUNE);
            for p in [pts[0], pts[pts.len() - 1]] {
                g.blob(p, Vec3::splat(w), RUNE, 0.0, 0);
            }
        }
        for p in &r.dots {
            g.blob((*p * s).extend(0.0), Vec3::splat(w * 1.7), RUNE, 0.0, 0);
        }
    });
}

/// Кольцо из клиновидных камней. Лежит в плоскости XZ переноса `tf` (ось — Y): радиус середины `r`,
/// `half` — полувысота по оси и полутолщина по радиусу, углы от `a0` до `a1` (0 — вдоль +Z, к +X).
/// `keep(k)` — стоит ли камень. На каждом третьем камне с обеих сторон — знак.
#[allow(clippy::too_many_arguments)]
pub(super) fn ring(m: &mut Model, d: &mut Dice, tf: Transform, r: f32, half: Vec2, a0: f32, a1: f32, n: usize, signs: bool, keep: impl Fn(usize) -> bool) {
    let step = (a1 - a0) / n as f32;
    for k in 0..n {
        let (col, jut, seed) = (tint(d), d.range(-0.035, 0.035), (d.next() * 1e6) as u64);
        if !keep(k) {
            continue;
        }
        let a = a0 + (k as f32 + 0.5) * step;
        let at = tf * Transform::from_rotation(Quat::from_rotation_y(a)) * Transform::from_xyz(0.0, 0.0, r + jut);
        m.body.at(at, |g| {
            g.kind = Some(4);
            let h = Vec3::new(r * step * 0.5 - 0.02, half.x, half.y);
            g.rbox_ex(Vec3::ZERO, h, 0.07, |_, n| shade(col, 0.92 + 0.08 * n.y.abs()), 0.0, Some(r));
            g.kind = Some(6);
            // Бронзовая жила по внутренней стороне кольца.
            if k % 3 != 1 {
                g.rbox_ex(Vec3::new(0.0, 0.0, -half.y), Vec3::new(h.x * 0.9, half.x * 0.22, 0.03), 0.02, |_, _| BRONZE, 0.0, Some(r - half.y));
            }
            g.kind = None;
            // Коробка мельче камня: у наклонных она и так раздувается.
            g.solid(-h * 0.82, h * 0.82);
        });
        if signs && k % 3 == 1 {
            for s in [-1.0f32, 1.0] {
                let face = at * Transform::from_xyz(0.0, s * (half.x + 0.005), 0.0).with_rotation(Quat::from_rotation_x(-s * FRAC_PI_2));
                glyph(&mut m.glow, face, half.y * 0.55, seed);
            }
        }
    }
}

/// Радиус ствола у основания.
const COLUMN_R: f32 = 0.42;

/// Ствол витой колонны: восемь валиков закручены, к верху тоньше. Часть от `v0` до `v1` высоты `h`,
/// обломанные торцы неровные.
pub(super) fn shaft(g: &mut Geo, at: Vec3, h: f32, v0: f32, v1: f32, col: Rgb, seed: f32) {
    let radius = move |th: f32, v: f32| COLUMN_R * (1.0 - 0.2 * v) * (1.0 + 0.085 * (8.0 * th + v * 9.0).cos());
    let edge = move |th: f32| 0.5 * (th * 2.0 + seed).sin() + 0.3 * (th * 5.0 - seed * 2.0).sin() + 0.2 * (th * 11.0 + seed).cos();
    // Обломанный край гуляет на 18 см.
    let rough = |v: f32| if v > 0.001 && v < 0.999 { 0.18 } else { 0.0 };
    let (r0, r1) = (rough(v0), rough(v1));
    let y = move |th: f32, t: f32| (v0 + (v1 - v0) * t) * h + edge(th) * (r0 * (1.0 - t) + r1 * t);
    g.kind = Some(4);
    g.surface(49, ((v1 - v0) * h * 3.5) as usize + 4, true, |u, t| {
        let th = u * TAU;
        let v = v0 + (v1 - v0) * t;
        let r = radius(th, v);
        let groove = 0.5 + 0.5 * (8.0 * th + v * 9.0).cos();
        (at + Vec3::new(th.cos() * r, y(th, t), th.sin() * r), shade(mix(DEEP, col, 0.35 + 0.65 * groove), 1.0))
    });
    for (t, v, up) in [(0.0, v0, false), (1.0, v1, true)] {
        g.surface(33, 4, up, |u, k| {
            let th = u * TAU;
            let r = radius(th, v) * k;
            // К середине излом ровнее.
            (at + Vec3::new(th.cos() * r, v * h + (y(th, t) - v * h) * k, th.sin() * r), shade(col, 0.82))
        });
    }
    g.kind = None;
}

/// Колонна у точки `at`: `whole` — какая доля ствола стоит. Целая — с капителью-чашей.
pub(super) fn column(m: &mut Model, d: &mut Dice, at: Vec3, h: f32, whole: f32) {
    let col = tint(d);
    let g = &mut m.body;
    g.kind = Some(4);
    // Основание: две сплюснутые шайбы.
    g.lathe(at, &[(0.0, 0.0), (0.66, 0.0), (0.72, 0.06), (0.72, 0.16), (0.64, 0.22), (0.56, 0.24), (0.58, 0.31), (0.54, 0.38), (0.40, 0.42)], 20, |k| if k < 5 { DEEP } else { col });
    g.kind = None;
    let base = at + Vec3::Y * 0.36;
    let tall = h - 0.36 - 0.5;
    shaft(g, base, tall, 0.0, whole, col, d.range(0.0, 6.0));
    g.solid(at - Vec3::new(0.5, 0.0, 0.5), at + Vec3::new(0.5, 0.4, 0.5));
    g.solid(at - Vec3::new(0.36, 0.0, 0.36), at + Vec3::new(0.36, 0.36 + tall * whole, 0.36));
    if whole >= 0.999 {
        let top = base + Vec3::Y * tall;
        g.kind = Some(4);
        g.lathe(top, &[(0.34, -0.04), (0.40, 0.02), (0.36, 0.08), (0.46, 0.22), (0.66, 0.36), (0.72, 0.42), (0.70, 0.50), (0.0, 0.50)], 20, |k| if k < 3 { BRONZE } else { col });
        g.kind = None;
        g.solid(top - Vec3::new(0.55, -0.15, 0.55), top + Vec3::new(0.55, 0.5, 0.55));
    } else {
        weeds(g, d, base + Vec3::Y * tall * whole, 0.26, 3);
    }
}

/// Упавшая колонна: два-три куска ствола лежат от `at` в сторону `yaw`, наполовину в песке.
fn fallen(m: &mut Model, d: &mut Dice, at: Vec3, yaw: f32, h: f32) {
    let col = tint(d);
    let mut v = 0.05;
    let mut shift = 0.0;
    for k in 0..3 {
        let v1: f32 = (v + d.range(0.24, 0.34)).min(0.98);
        let turn = yaw + d.range(-0.16, 0.16) * k as f32;
        let tf = Transform::from_translation(at + Vec3::Y * 0.2).with_rotation(Quat::from_rotation_y(turn) * Quat::from_rotation_x(FRAC_PI_2));
        let seed = d.range(0.0, 6.0);
        m.body.at(tf, |g| {
            shaft(g, Vec3::Y * shift, h, v, v1, col, seed);
            // Коробки короткими кусками: ствол лежит под углом.
            let n = ((v1 - v) * h / 0.4).ceil() as usize;
            for i in 0..n {
                let y = |t: f32| shift + (v + (v1 - v) * t / n as f32) * h;
                g.solid(Vec3::new(-0.22, y(i as f32), -0.26), Vec3::new(0.22, y(i as f32 + 1.0), 0.26));
            }
        });
        v = v1 + 0.015;
        shift += d.range(0.12, 0.3);
    }
}

/// Пучок водорослей: изогнутые ленты.
fn weeds(g: &mut Geo, d: &mut Dice, at: Vec3, spread: f32, n: usize) {
    g.kind = Some(0);
    for _ in 0..n {
        let o = Vec2::from_angle(d.range(0.0, TAU)) * spread * d.next();
        let (h, a, lean) = (d.range(0.35, 1.1), d.range(0.0, TAU), d.range(0.1, 0.4));
        let side = Vec3::new(a.cos(), 0.0, a.sin());
        let fwd = Vec3::new(-a.sin(), 0.0, a.cos());
        let col = shade(WEED, d.range(0.75, 1.25));
        g.surface(3, 7, false, |u, v| {
            let w = 0.055 * (1.0 - v * v) + 0.004;
            let sway = fwd * (lean * v * v + 0.06 * (v * 7.0 + a).sin()) * h;
            (at + Vec3::new(o.x, v * h - 0.05, o.y) + sway + side * (u - 0.5) * 2.0 * w, shade(col, 0.7 + 0.5 * v))
        });
    }
    g.kind = None;
}

/// Ракушечник: гроздь маленьких конусов на камне.
fn barnacles(g: &mut Geo, d: &mut Dice, at: Vec3, n: usize) {
    for _ in 0..n {
        let o = Vec2::from_angle(d.range(0.0, TAU)) * 0.35 * d.next().sqrt();
        let r = d.range(0.04, 0.09);
        let c = shade(SHELL, d.range(0.8, 1.05));
        g.lathe(at + Vec3::new(o.x, -0.02, o.y), &[(r, 0.0), (r * 0.75, r * 0.7), (r * 0.5, r * 1.1), (r * 0.32, r * 0.75), (0.0, r * 0.6)], 8, |k| if k > 2 { [0.22, 0.2, 0.2] } else { c });
    }
}

/// Нанос песка: пологий холмик.
fn drift(g: &mut Geo, d: &mut Dice, at: Vec3, r: f32, h: f32) {
    g.kind = Some(4);
    let seed = (d.next() * 90.0) as u32;
    g.blob(at - Vec3::Y * 0.03, Vec3::new(r, h, r * d.range(0.6, 0.9)), shade(SAND, d.range(0.9, 1.0)), 0.06, seed);
    g.kind = None;
}

/// Круглый помост ступенями: радиусы сверху вниз считаются от `r`, верх на `top`.
/// Бронзовые кольца врезаны в верх.
fn dais(m: &mut Model, d: &mut Dice, r: f32, steps: usize, rise: f32) -> f32 {
    let g = &mut m.body;
    g.kind = Some(4);
    for k in 0..steps {
        let rad = r + (steps - 1 - k) as f32 * 0.55;
        let (y0, y1) = (if k == 0 { -0.6 } else { k as f32 * rise }, (k + 1) as f32 * rise);
        let col = shade(mix(PALE, DEEP, if k % 2 == 0 { 0.5 } else { 0.2 }), d.range(0.94, 1.0));
        // Удвоенные точки: бок и верх не сливаются в один гладкий холм.
        g.lathe(Vec3::ZERO, &[(rad, y0), (rad, y1 - 0.05), (rad, y1 - 0.049), (rad - 0.05, y1), (rad - 0.051, y1), (0.0, y1)], 56, |_| col);
        // Коробки полосами: круг без углов.
        let n = (rad * 2.0 / 0.5).ceil() as usize;
        for i in 0..n {
            let (x0, x1) = (-rad + i as f32 * 2.0 * rad / n as f32, -rad + (i + 1) as f32 * 2.0 * rad / n as f32);
            let x = ((x0 + x1) * 0.5).abs();
            let z = (rad * rad - x * x).max(0.0).sqrt();
            g.solid(Vec3::new(x0, y0, -z), Vec3::new(x1, y1, z));
        }
    }
    let top = steps as f32 * rise;
    // Швы плит: лучи и бронзовые кольца.
    for k in 0..12 {
        let a = k as f32 / 12.0 * TAU + 0.13;
        let u = Vec3::new(a.cos(), 0.0, a.sin());
        g.beam_to(u * (r * 0.45) + Vec3::Y * top, u * (r - 0.12) + Vec3::Y * top, 0.035, 0.012, shade(DEEP, 0.7));
    }
    g.kind = Some(6);
    for rr in [r * 0.42, r * 0.47, r * 0.86] {
        g.lathe(Vec3::Y * top, &[(rr + 0.05, -0.01), (rr + 0.04, 0.012), (rr - 0.04, 0.012), (rr - 0.05, -0.01)], 48, |_| BRONZE);
    }
    g.kind = None;
    top
}

/// Камень с надписью: наклонная плита, на ней светятся три знака.
pub(super) fn stele(m: &mut Model, d: &mut Dice, at: Vec3, yaw: f32, note: u8) {
    let tf = Transform::from_translation(at).with_rotation(Quat::from_rotation_y(yaw) * Quat::from_rotation_x(-0.14));
    let col = tint(d);
    m.body.at(tf, |g| {
        block(g, Vec3::new(0.0, 0.1, 0.0), Vec3::new(0.72, 0.16, 0.34), DEEP);
        g.kind = Some(4);
        g.rbox_ex(Vec3::new(0.0, 0.95, 0.0), Vec3::new(0.52, 0.8, 0.13), 0.1, |_, n| shade(col, 0.9 + 0.1 * n.y), -0.12, None);
        g.kind = None;
        g.solid(Vec3::new(-0.5, 0.0, -0.12), Vec3::new(0.5, 1.7, 0.12));
    });
    for (k, y) in [1.4f32, 0.95, 0.5].into_iter().enumerate() {
        glyph(&mut m.glow, tf * Transform::from_xyz(0.0, y, 0.145), 0.13, note as u64 * 31 + k as u64);
    }
    barnacles(&mut m.body, d, at + Vec3::new(0.55, 0.2, 0.1), 5);
    m.lights.push(((tf * Transform::from_xyz(0.0, 1.0, 0.9)).translation, SIGN_LIGHT, 1.6));
    m.reads.push(((tf * Transform::from_xyz(0.0, 1.0, 0.14)).translation, note, "[E] Прочитать знаки"));
}

/// Что лежит в сундуке руин.
fn loot(variant: u8) -> Vec<(Item, u32)> {
    let gem = match variant {
        1 => Mineral::Aquamarine,
        2 => Mineral::Lapis,
        _ => Mineral::Opal,
    };
    vec![(Item::Pearl, 3), (Item::Ore(gem), 3), (Item::Ore(Mineral::Silver), 3), (Item::GoldIngot, 2), (Item::Coin, 6), (Item::Ore(Mineral::Tanzanite), 1)]
}

pub fn build(m: &mut Model, d: &mut Dice, site: &Site) {
    match site.variant() {
        1 => gate(m, d),
        2 => stairs(m, d),
        _ => rotunda(m, d),
    }
    // Наносы и заросли по краю площадки.
    for _ in 0..7 {
        let a = d.range(0.0, TAU);
        let r = d.range(6.6, 8.2);
        let at = Vec3::new(a.cos() * r, 0.0, a.sin() * r);
        if at.xz().distance(VENT) < 2.4 {
            continue;
        }
        let wide = d.range(0.9, 1.8);
        drift(&mut m.body, d, at, wide, 0.26);
        weeds(&mut m.body, d, at + Vec3::Y * 0.12, 0.8, 6);
    }
}

/// 1. Врата: на помосте стоит кольцо, верхняя четверть выпала, вокруг колонны.
fn gate(m: &mut Model, d: &mut Dice) {
    let top = dais(m, d, 4.9, 3, 0.24);
    let r = 2.55;
    let c = Vec3::new(0.0, top + r - 0.15, 0.9);
    // Ось кольца — вдоль z: поворот вокруг X. Угол 0 приходится вниз.
    let tf = Transform::from_translation(c).with_rotation(Quat::from_rotation_x(FRAC_PI_2));
    let n = 24;
    ring(m, d, tf, r, Vec2::new(0.42, 0.36), 0.0, TAU, n, true, |k| !(14..=17).contains(&k));
    // Подпоры кольца у помоста.
    for s in [-1.0f32, 1.0] {
        let g = &mut m.body;
        g.kind = Some(4);
        g.lathe(Vec3::new(s * 1.35, top, 0.9), &[(0.62, -0.05), (0.66, 0.08), (0.6, 0.18), (0.5, 0.3), (0.52, 0.52), (0.6, 0.66), (0.56, 0.75), (0.0, 0.78)], 22, |k| if k < 3 { DEEP } else { PALE });
        g.kind = None;
        g.solid(Vec3::new(s * 1.35 - 0.5, top, 0.3), Vec3::new(s * 1.35 + 0.5, top + 0.75, 1.5));
    }
    // Выпавшие камни лежат у кольца.
    for (x, z, yaw, lean) in [(-3.1f32, 0.1f32, 0.4f32, 0.5f32), (-2.5, 2.2, 1.9, -0.35), (-3.9, 1.6, 2.7, 0.2)] {
        let col = tint(d);
        m.body.at(Transform::from_xyz(x, top + 0.3, z).with_rotation(Quat::from_rotation_y(yaw) * Quat::from_rotation_x(lean)), |g| {
            g.kind = Some(4);
            g.rbox_ex(Vec3::ZERO, Vec3::new(0.32, 0.42, 0.36), 0.07, |_, n| shade(col, 0.9 + 0.1 * n.y), 0.0, Some(r));
            g.kind = None;
            g.solid(Vec3::new(-0.3, -0.4, -0.3), Vec3::new(0.3, 0.3, 0.3));
        });
    }
    // Светятся знаки, за кольцом — сундук.
    m.lights.push((c + Vec3::new(0.0, 0.3, 0.0), SIGN_LIGHT, 3.0));
    m.chests.push((Vec3::new(0.0, top, 3.1), PI, loot(1)));
    stele(m, d, Vec3::new(2.5, top, -2.6), PI + 0.35, 101);
    // Проектор спрятан за помостом, с обратной стороны от входа.
    super::holo::body(m, Vec3::new(-1.6, 0.0, 6.75));
    let whole = [1.0, 0.45, 1.0, 0.0, 0.7, 1.0, 0.28, 1.0];
    for (k, w) in whole.into_iter().enumerate() {
        let a = (k as f32 + 0.5) / 8.0 * TAU;
        let at = Vec3::new(a.cos() * 5.5, 0.1, a.sin() * 5.5);
        if w == 0.0 {
            fallen(m, d, at, 0.9 - a, 4.4);
        } else {
            column(m, d, at, 4.6, w);
        }
    }
    barnacles(&mut m.body, d, Vec3::new(1.4, top + 0.75, 0.6), 9);
    weeds(&mut m.body, d, Vec3::new(-1.4, top + 0.74, 1.0), 0.35, 6);
}

/// 2. Лестница в никуда: широкие ступени поднимаются на арках и обрываются посреди воды.
fn stairs(m: &mut Model, d: &mut Dice) {
    const N: usize = 19;
    const RISE: f32 = 0.29;
    const RUN: f32 = 0.56;
    let (z0, hw) = (-5.6f32, 1.9f32);
    let step_at = |k: usize| (z0 + k as f32 * RUN, (k + 1) as f32 * RISE);
    for k in 0..N {
        let (z, y) = step_at(k);
        let col = tint(d);
        // Последние ступени обломаны: всё уже и сдвинуты к одному краю.
        let cut = [0.0, 0.5, 1.3, 2.2][(k + 4).saturating_sub(N).min(3)] * if k + 3 >= N { 1.0 } else { 0.0 };
        let (x0, x1) = (-hw, hw - cut);
        let thick = if k < 4 { y * 0.5 + 0.2 } else { 0.34 };
        let g = &mut m.body;
        block(g, Vec3::new((x0 + x1) * 0.5, y - thick, z + RUN * 0.5), Vec3::new((x1 - x0) * 0.5, thick, RUN * 0.5 + 0.03), col);
        g.solid(Vec3::new(x0, y - thick * 2.0, z), Vec3::new(x1, y, z + RUN));
        // Бронзовый край каждой третьей ступени.
        if k % 3 == 2 && cut == 0.0 {
            g.kind = Some(6);
            g.rbox_ex(Vec3::new(0.0, y + 0.004, z + 0.07), Vec3::new(hw - 0.2, 0.014, 0.03), 0.01, |_, _| BRONZE, 0.0, None);
            g.kind = None;
        }
    }
    // Опоры с полукруглыми арками поперёк: чем дальше, тем выше.
    for (i, k) in [7usize, 11, 15].into_iter().enumerate() {
        let (z, y) = step_at(k);
        let under = y - 0.7;
        let r = 1.0f32;
        let spring = (under - r - 0.3).max(0.15);
        for s in [-1.0f32, 1.0] {
            // Витые столбы: те же, что у колонн, только без чаши.
            let foot = Vec3::new(s * (hw - 0.36), -0.1, z + RUN * 0.5);
            let (col, seed) = (tint(d), d.range(0.0, 6.0));
            let g = &mut m.body;
            shaft(g, foot, under + 0.25, 0.0, 1.0, col, seed);
            g.kind = Some(4);
            g.lathe(foot, &[(0.56, 0.0), (0.6, 0.16), (0.52, 0.28), (0.42, 0.34)], 20, |_| DEEP);
            g.kind = None;
            g.solid(foot - Vec3::new(0.34, 0.0, 0.34), foot + Vec3::new(0.34, under + 0.2, 0.34));
        }
        // Полукольцо: верхняя половина, угол от +X через верх к −X.
        let tf = Transform::from_xyz(0.0, spring, z + RUN * 0.5).with_rotation(Quat::from_rotation_x(-FRAC_PI_2));
        ring(m, d, tf, r, Vec2::new(0.26, 0.17), -FRAC_PI_2, FRAC_PI_2, 9, i > 0, |_| true);
    }
    // Наверху — половина портала: лестница вела к нему.
    let (z, y) = step_at(N - 3);
    let tf = Transform::from_xyz(0.35, y + 0.1, z - 0.2).with_rotation(Quat::from_rotation_x(-FRAC_PI_2));
    ring(m, d, tf, 1.45, Vec2::new(0.24, 0.2), -FRAC_PI_2 - 0.2, 0.35, 8, true, |_| true);
    m.lights.push((Vec3::new(-0.5, y + 0.9, z - 0.9), SIGN_LIGHT, 2.2));
    // Под лестницей, за арками, — сундук.
    m.body.at(Transform::IDENTITY, |g| drift(g, d, Vec3::new(0.9, 0.0, 4.4), 1.3, 0.3));
    m.chests.push((Vec3::new(-0.4, 0.0, 3.0), PI, loot(2)));
    m.lights.push((Vec3::new(0.0, 1.5, 2.2), SIGN_LIGHT, 1.8));
    // Обломки оборванного конца на дне.
    for (x, z, yaw, lean) in [(0.4f32, 6.2f32, 0.5f32, 0.3f32), (-1.6, 6.7, 1.4, -0.2), (1.9, 5.3, 2.5, 0.45)] {
        let col = tint(d);
        m.body.at(Transform::from_xyz(x, 0.2, z).with_rotation(Quat::from_rotation_y(yaw) * Quat::from_rotation_x(lean)), |g| {
            block(g, Vec3::ZERO, Vec3::new(0.8, 0.17, 0.3), col);
            g.solid(Vec3::new(-0.7, -0.2, -0.25), Vec3::new(0.7, 0.15, 0.25));
        });
    }
    // Вход: две пары колонн, одна упала.
    column(m, d, Vec3::new(-3.1, 0.0, -5.0), 4.4, 1.0);
    column(m, d, Vec3::new(3.1, 0.0, -5.0), 4.4, 0.55);
    column(m, d, Vec3::new(-3.1, 0.0, -1.2), 4.4, 0.35);
    fallen(m, d, Vec3::new(3.4, 0.0, -1.6), 0.5, 4.4);
    stele(m, d, Vec3::new(-2.5, 0.0, -6.9), PI - 0.3, 102);
    // Проектор — на последней ступени: лестница всё-таки куда-то ведёт.
    super::holo::body(m, Vec3::new(-1.15, step_at(N - 1).1, step_at(N - 1).0 + RUN * 0.5));
    weeds(&mut m.body, d, Vec3::new(1.2, step_at(5).1, step_at(5).0 + 0.2), 0.3, 5);
    weeds(&mut m.body, d, Vec3::new(-1.5, step_at(10).1, step_at(10).0 + 0.2), 0.25, 4);
    barnacles(&mut m.body, d, Vec3::new(-1.3, step_at(3).1, step_at(3).0 + 0.3), 8);
}

/// 3. Ротонда: круг колонн, от них рёбра купола сходятся к кольцу, половина рёбер рухнула.
fn rotunda(m: &mut Model, d: &mut Dice) {
    let top = dais(m, d, 5.3, 2, 0.24);
    let (r, h) = (4.6f32, 3.5f32);
    let n = 9;
    let whole = [1.0, 1.0, 1.0, 1.0, 1.0, 0.6, 0.0, 0.3, 1.0];
    for (k, w) in whole.into_iter().enumerate() {
        // Вход с −z: между первой и последней колонной.
        let a = -FRAC_PI_2 + (k as f32 + 0.5) / n as f32 * TAU;
        let u = Vec3::new(a.cos(), 0.0, a.sin());
        let at = u * r + Vec3::Y * top;
        if w == 0.0 {
            fallen(m, d, at + u * 0.4, FRAC_PI_2 - a, 4.2);
            column(m, d, at, h, 0.12);
            continue;
        }
        column(m, d, at, h, w);
        if w < 1.0 {
            continue;
        }
        // Ребро купола: дуга от капители к кольцу наверху; у крайних обломано.
        let full = (0..5).contains(&k);
        let end = if full { 1.0 } else { 0.45 };
        let col = tint(d);
        let pt = |t: f32| {
            let q = t * FRAC_PI_2 * 0.86;
            u * (0.9 + (r - 0.9) * (1.0 - (1.0 - q.cos()) * 1.02).max(0.0)) + Vec3::Y * (top + h + q.sin() * 2.6)
        };
        let side = Vec3::new(-u.z, 0.0, u.x);
        let g = &mut m.body;
        g.kind = Some(4);
        // Сечение ребра — скруглённый прямоугольник (сверхэллипс).
        g.surface(17, 15, true, |q, v| {
            let t = v * end;
            let p = pt(t);
            let along = (pt(t + 0.02) - pt(t - 0.02)).normalize_or(Vec3::Y);
            let out = side.cross(along).normalize_or(Vec3::Y);
            let (s, c) = (q * TAU).sin_cos();
            let f = |x: f32| x.signum() * x.abs().powf(0.55);
            let k = if v > 0.97 && !full { 0.5 } else { 1.0 };
            (p + side * f(c) * 0.2 * k + out * f(s) * 0.27 * k, shade(col, 0.95 - 0.12 * v))
        });
        g.kind = None;
        for i in 0..8 {
            let p = pt((i as f32 + 0.5) / 8.0 * end);
            g.solid(p - Vec3::splat(0.2), p + Vec3::splat(0.2));
        }
        if full {
            let p = pt(0.34);
            // Знак лежит на нижней грани ребра (раньше висел рядом с ней).
            let along = (pt(0.36) - pt(0.32)).normalize_or(Vec3::Y);
            let out = side.cross(along).normalize_or(Vec3::Y);
            let out = if out.dot(u + Vec3::Y * 0.3) < 0.0 { -out } else { out };
            let face = Transform::from_translation(p - out * 0.268).looking_to(out, along);
            glyph(&mut m.glow, face, 0.13, 900 + k as u64);
        }
    }
    // Кольцо купола держится на уцелевших рёбрах, дальше обломано.
    let y = top + h + (FRAC_PI_2 * 0.86).sin() * 2.6;
    ring(m, d, Transform::from_xyz(0.0, y, 0.0), 0.95, Vec2::new(0.2, 0.22), -0.3, PI + 0.55, 8, false, |_| true);
    // Чаша в середине, в ней «Сердце моря» (`pearls`).
    let g = &mut m.body;
    g.kind = Some(4);
    g.lathe(Vec3::Y * top, &[(0.8, 0.0), (0.82, 0.12), (0.46, 0.2), (0.34, 0.45), (0.4, 0.62), (0.86, 0.86), (0.98, 1.0), (0.9, 1.02), (0.6, 0.86), (0.0, 0.78)], 28, |k| if (5..8).contains(&k) { PALE } else { mix(PALE, DEEP, 0.45) });
    g.kind = Some(6);
    g.lathe(Vec3::Y * (top + 0.88), &[(0.9, 0.0), (0.955, 0.03), (0.965, 0.07), (0.93, 0.1)], 28, |_| BRONZE);
    g.kind = None;
    g.solid(Vec3::new(-0.7, top, -0.7), Vec3::new(0.7, top + 1.0, 0.7));
    m.pearls.push((Vec3::Y * (top + 1.2), Item::SeaHeart, 0.34));
    m.chests.push((Vec3::new(0.3, top, 2.9), PI, loot(3)));
    stele(m, d, Vec3::new(-1.9, top, -2.9), PI - 0.45, 103);
    // Проектор — на самом верху, на кольце купола.
    super::holo::body(m, Vec3::new(0.95, y + 0.16, 0.0));
    // Рухнувшие рёбра: куски на полу.
    for (x, z, yaw) in [(-2.6f32, 0.6f32, 0.7f32), (-2.0, 2.4, 2.2), (-5.9, 2.6, 1.3)] {
        let col = tint(d);
        let y = if Vec2::new(x, z).length() < 5.0 { top } else { 0.0 };
        m.body.at(Transform::from_xyz(x, y + 0.2, z).with_rotation(Quat::from_rotation_y(yaw)), |g| {
            g.kind = Some(4);
            g.rbox_ex(Vec3::ZERO, Vec3::new(0.85, 0.2, 0.25), 0.1, |_, n| shade(col, 0.9 + 0.1 * n.y), 0.0, Some(3.2));
            g.kind = None;
            for i in -2..2 {
                g.solid(Vec3::new(i as f32 * 0.4, -0.2, -0.2), Vec3::new(i as f32 * 0.4 + 0.4, 0.2, 0.2));
            }
        });
    }
    barnacles(&mut m.body, d, Vec3::new(0.5, top + 0.12, -0.6), 8);
    weeds(&mut m.body, d, Vec3::new(2.2, top, 1.2), 0.5, 6);
}
