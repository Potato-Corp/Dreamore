//! Гладкие модели лагеря и шахты «как рыба» (правки 2026-12-10, этап B): беседка, стога, фонари,
//! пирс, вышка лифта, крепь, люк, настил у ствола, факелы, костёр. Брёвна, доски со скруглёнными
//! рёбрами, тела вращения (`structures::geo::Geo`), узор материала даёт шейдер построек
//! (`StructureMat`, вид материала в альфе цвета вершин). Размеры и точки (высоты, столбы, свет)
//! совпадают со старыми кубиковыми: столкновения и крыша беседки не меняются.
//! В руке и на значках модели остаются кубиковыми (как у верстака и печи).

use super::models::VOX;
use crate::structures::geo::{Dice, Geo, Rgb, mix, shade};
use bevy::prelude::*;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

const POST: Rgb = [0.44, 0.29, 0.17];
const PLANK: Rgb = [0.66, 0.46, 0.28];
const PLANK_DARK: Rgb = [0.48, 0.32, 0.19];
const IRON: Rgb = [0.30, 0.30, 0.33];
const IRON_LIGHT: Rgb = [0.44, 0.44, 0.48];
const STRAW: Rgb = [0.92, 0.76, 0.38];
const STRAW_DARK: Rgb = [0.74, 0.56, 0.24];
const TRUNK: Rgb = [0.86, 0.62, 0.38];
const GLOW_CORE: Rgb = [1.0, 0.86, 0.48];
const WAX: Rgb = [0.95, 0.90, 0.78];

/// Доска со скруглёнными рёбрами, чуть светлее сверху.
fn board(g: &mut Geo, c: Vec3, half: Vec3, col: Rgb) {
    let r = (half.min_element() * 0.45).min(0.03);
    g.rbox_ex(c, half, r, move |_, n| shade(col, 0.86 + 0.14 * n.y.max(0.0)), 0.0, None);
}

/// Кривоватое бревно-ствол из нескольких отрезков: от `a` к `b`, радиус от `ra` к `rb`.
#[allow(clippy::too_many_arguments)]
fn crooked(g: &mut Geo, a: Vec3, b: Vec3, ra: f32, rb: f32, wobble: f32, d: &mut Dice, col: Rgb) {
    let n = 5;
    let mut pts = vec![a];
    for k in 1..n {
        let t = k as f32 / n as f32;
        pts.push(a.lerp(b, t) + Vec3::new(d.range(-wobble, wobble), 0.0, d.range(-wobble, wobble)));
    }
    pts.push(b);
    for k in 0..n {
        let (t0, t1) = (k as f32 / n as f32, (k + 1) as f32 / n as f32);
        let (r0, r1) = (ra + (rb - ra) * t0, ra + (rb - ra) * t1);
        g.tube(pts[k], pts[k + 1], r0, r1, 12, shade(col, 0.95 + 0.1 * d.next()), None);
        if k > 0 {
            g.blob(pts[k], Vec3::splat(r0), col, 0.0, 0);
        }
    }
    g.blob(b, Vec3::splat(rb), col, 0.0, 0);
}

/// Беседка: дощатый пол, столбы-стволы с развилками к обвязке, обвязка из брёвен под крышей.
/// Пол сверху на `VOX` (как у кубиковой), столбы и обвязка там же, где были.
pub fn gazebo() -> Mesh {
    let mut g = Geo::default();
    let half = super::models::GAZEBO_HALF as f32 * VOX;
    let mut d = Dice::new(5);
    // Основание под досками: снизу и в щелях не видно неба.
    board(&mut g, Vec3::new(0.0, -0.05, 0.0), Vec3::new(half, 0.075, half), [0.62, 0.43, 0.25]);
    // Доски пола поперёк Z, разного тона.
    let w = 0.375;
    let count = (2.0 * half / w).round() as i32;
    for k in 0..count {
        let z = -half + (k as f32 + 0.5) * w;
        let tone = if k % 5 == 2 { [0.90, 0.66, 0.38] } else { mix([1.0, 0.80, 0.50], [0.92, 0.70, 0.43], d.next()) };
        board(&mut g, Vec3::new(0.0, 0.075, z), Vec3::new(half - 0.08, 0.05, w * 0.5 - 0.008), tone);
    }
    // Кромка по краю пола.
    for s in [-1.0f32, 1.0] {
        board(&mut g, Vec3::new(0.0, 0.07, s * (half - 0.06)), Vec3::new(half, 0.06, 0.07), [0.72, 0.50, 0.29]);
        board(&mut g, Vec3::new(s * (half - 0.06), 0.07, 0.0), Vec3::new(0.07, 0.06, half), [0.72, 0.50, 0.29]);
    }
    // Столбы: те же клетки, что у кубиковой беседки.
    let h = super::models::GAZEBO_HALF;
    let posts = [(-h + 2, -h + 2), (h - 3, -h + 2), (-h + 2, h - 3), (h - 3, h - 3), (-1, -h + 2), (-1, h - 3), (-h + 2, -1), (h - 3, -1)];
    let top = (super::models::GAZEBO_POSTS + 1) as f32 * VOX;
    let ring = (-(h - 2) as f32 + 0.5) * VOX;
    for (k, (x, z)) in posts.iter().enumerate() {
        let lean = Vec3::new(((k * 5) % 3) as f32 * 0.3 - 0.3, 0.0, ((k * 3) % 3) as f32 * 0.3 - 0.3) * VOX;
        let a = Vec3::new((*x as f32 + 0.5) * VOX, VOX, (*z as f32 + 0.5) * VOX);
        let b = Vec3::new(a.x, top + 0.06, a.z) + lean;
        // Корневой наплыв у пола.
        g.blob(a + Vec3::Y * 0.04, Vec3::new(0.27, 0.10, 0.27), shade(TRUNK, 0.85), 0.25, k as u32);
        crooked(&mut g, a, b, 0.20, 0.16, 0.035, &mut d, TRUNK);
        // Развилка: ветки наружу-вверх к обвязке.
        let out = Vec3::new((*x as f32).signum(), 0.0, (*z as f32).signum());
        for side in [Vec3::new(out.x, 0.0, 0.0), Vec3::new(0.0, 0.0, out.z)] {
            if side.length() > 0.0 && (x.abs() > 2 || z.abs() > 2) {
                let c = a + Vec3::Y * (top - 6.0 * VOX) + lean * 0.8;
                let e = c + side * 0.5 + Vec3::Y * (top - c.y - 0.02);
                g.tube(c, e, 0.11, 0.075, 10, TRUNK, None);
                g.blob(e, Vec3::splat(0.075), TRUNK, 0.0, 0);
            }
        }
    }
    // Обвязка под крышей: четыре бревна по столбам, концы чуть выступают.
    let y = top - 0.07;
    for s in [-1.0f32, 1.0] {
        let z = if s < 0.0 { ring } else { -ring };
        g.log(Vec3::new(ring - 0.15, y, z), Vec3::new(-ring + 0.15, y, z), 0.09, TRUNK);
        g.log(Vec3::new(z, y - 0.02, ring - 0.15), Vec3::new(z, y - 0.02, -ring + 0.15), 0.09, TRUNK);
    }
    g.build()
}

/// Стог сена: купол с узором соломы (вид 11 шейдера построек: соломинки-столбики сверху вниз),
/// поверх — сотни соломинок, лежащих по куполу сверху вниз (как сено, сброшенное вилами),
/// у земли — рваная юбка из соломинок, расползающихся по земле. Соломинки прижаты к куполу
/// и не торчат палками (правки 2026-12-11: «рандомные палочки»; 2026-12-12c: «пластилин и глина»).
pub fn haystack(seed: i32) -> Mesh {
    let mut g = Geo::default();
    g.kind = Some(11);
    let hs = |a: i32, b: i32| ((a as u32).wrapping_mul(0x8da6_b343) ^ (b as u32).wrapping_mul(0xd816_3841)) >> 7;
    let r = (10.0 + (hs(seed, 1) % 3) as f32) * VOX;
    let hgt = (21.0 + (hs(seed, 3) % 3) as f32) * VOX;
    let ph = seed as f32 * 1.7;
    // Гладкий шум по углу и высоте (решётка 9×6 со сглаживанием): бугры случайные, не волны.
    let cell = |i: i32, j: i32| (hs(i.rem_euclid(9) + seed * 13, j + 71) % 1000) as f32 / 1000.0;
    let noise = |a: f32, t: f32| {
        let (x, y) = (a.rem_euclid(TAU) / TAU * 9.0, t * 6.0);
        let (i, j) = (x.floor() as i32, y.floor() as i32);
        let (fx, fy) = (x - x.floor(), y - y.floor());
        let (sx, sy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
        let top = cell(i, j) + (cell(i + 1, j) - cell(i, j)) * sx;
        let bot = cell(i, j + 1) + (cell(i + 1, j + 1) - cell(i, j + 1)) * sx;
        top + (bot - top) * sy
    };
    let radius = |t: f32, a: f32| -> f32 {
        // Классический стог: пузо ниже середины, кверху сужается в округлую макушку.
        let k = (1.0 - t).max(0.0).powf(0.5) * (1.0 + 0.45 * t * (1.0 - t)) * (1.0 + 0.10 * (1.0 - t) * (1.0 - t));
        r * k * (0.92 + 0.16 * noise(a + ph, t))
    };
    let point = |t: f32, a: f32, lift: f32| {
        let rr = radius(t, a) + lift;
        Vec3::new(a.cos() * rr, t * hgt + lift * t, a.sin() * rr)
    };
    g.surface(48, 20, true, |u, v| {
        let a = u * TAU;
        let n = noise(a * 1.3 + 5.0, v * 1.7);
        let c = mix(STRAW_DARK, STRAW, 0.3 + 0.6 * n);
        (point(v, a, 0.0), shade(c, 0.74 + 0.26 * v))
    });
    let mut d = Dice::new((seed as u64).wrapping_mul(31).wrapping_add(7));
    // Соломинки по куполу: сверху вниз, чуть вбок, на 1–4 см над ним, к концу отходят сильнее.
    for _ in 0..420 {
        let a0 = d.range(0.0, TAU);
        let t0 = d.next().powf(0.8) * 0.97;
        let len = d.range(0.22, 0.5) / hgt;
        let drift = d.range(-0.25, 0.25);
        let c = mix(STRAW_DARK, [1.0, 0.86, 0.48], d.range(0.25, 1.0));
        let c = shade(c, 0.8 + 0.2 * t0);
        let w = d.range(0.009, 0.016);
        let lift = d.range(0.01, 0.035);
        let pts: Vec<Vec3> = (0..4)
            .map(|k| {
                let s = k as f32 / 3.0;
                let t = (t0 - len * s).max(0.0);
                point(t, a0 + drift * len * s * 3.0, lift + 0.03 * s * s)
            })
            .collect();
        for k in 0..3 {
            let (wa, wb) = (w * (1.0 - 0.25 * k as f32), w * (1.0 - 0.25 * (k + 1) as f32));
            g.tube(pts[k], pts[k + 1], wa, wb.max(0.004), 4, c, None);
        }
    }
    // Макушка: пучок соломинок, свисающих во все стороны.
    for k in 0..36 {
        let a = k as f32 / 36.0 * TAU + d.range(-0.1, 0.1);
        let top = Vec3::Y * (hgt + 0.02);
        let out = Vec3::new(a.cos(), 0.0, a.sin());
        let mid = top + out * d.range(0.1, 0.18) + Vec3::Y * d.range(0.0, 0.05);
        let end = point(d.range(0.82, 0.9), a, 0.02);
        let c = mix(STRAW_DARK, STRAW, d.range(0.4, 1.0));
        g.tube(top, mid, 0.014, 0.012, 4, c, None);
        g.tube(mid, end, 0.012, 0.005, 4, c, None);
    }
    // Юбка у земли: соломинки расползаются наружу и ложатся на землю.
    for _ in 0..150 {
        let a = d.range(0.0, TAU);
        let out = Vec3::new(a.cos(), 0.0, a.sin());
        let p0 = point(d.range(0.05, 0.16), a, 0.0);
        let rr = radius(0.0, a);
        let p1 = out * (rr + d.range(0.02, 0.1)) + Vec3::Y * 0.06;
        let side = Vec3::new(-out.z, 0.0, out.x) * d.range(-0.12, 0.12);
        let p2 = out * (rr + d.range(0.15, 0.4)) + side + Vec3::Y * 0.015;
        let c = mix(STRAW_DARK, STRAW, d.range(0.15, 0.85));
        g.tube(p0, p1, 0.014, 0.012, 4, c, None);
        g.tube(p1, p2, 0.012, 0.005, 4, c, None);
    }
    g.build()
}

/// Корпус фонаря: основание в `c`, круглое дно, четыре прута, крышка с ручкой. Высота ~0,85 м
/// (как кубиковый). Ядро света — отдельно (`lantern_core`).
fn lantern_body(g: &mut Geo, c: Vec3, handle: bool) {
    g.lathe(c, &[(0.0, 0.0), (0.21, 0.0), (0.235, 0.03), (0.235, 0.09), (0.20, 0.125), (0.0, 0.125)], 16, |k| if k == 2 || k == 3 { IRON_LIGHT } else { IRON });
    for k in 0..4 {
        let a = PI / 4.0 + k as f32 * FRAC_PI_2;
        let o = Vec3::new(a.cos(), 0.0, a.sin()) * 0.19;
        g.tube(c + o + Vec3::Y * 0.11, c + o + Vec3::Y * 0.52, 0.022, 0.022, 8, IRON_LIGHT, None);
    }
    // Стекло вокруг ядра (тёплое, полупрозрачным его не сделать — светлое матовое).
    g.lathe(c, &[(0.0, 0.5), (0.20, 0.5), (0.25, 0.53), (0.24, 0.60), (0.15, 0.66), (0.09, 0.71), (0.06, 0.75), (0.0, 0.76)], 16, |k| if k == 2 { IRON_LIGHT } else { IRON });
    // Свеча на дне (правки 2026-12-12c: «внутри не овал, а нормальный источник света»):
    // восковой столбик с наплывами, тарелочка-подсвечник и фитиль. Пламя — в `lantern_core`.
    g.lathe(c, &[(0.0, 0.125), (0.10, 0.125), (0.105, 0.14), (0.0, 0.145)], 14, |_| IRON_LIGHT);
    g.lathe(c, &[(0.0, 0.14), (0.052, 0.14), (0.05, 0.27), (0.044, 0.285), (0.02, 0.29), (0.0, 0.285)], 12, |_| WAX);
    for k in 0..3 {
        let a = k as f32 * 2.1 + 0.4;
        let o = Vec3::new(a.cos(), 0.0, a.sin()) * 0.05;
        g.blob(c + o + Vec3::Y * (0.25 - 0.03 * k as f32), Vec3::new(0.012, 0.03, 0.012), shade(WAX, 0.96), 0.0, 0);
    }
    g.tube(c + Vec3::Y * 0.28, c + Vec3::Y * 0.305, 0.004, 0.004, 4, [0.12, 0.1, 0.08], None);
    if handle {
        let pts: Vec<Vec3> = (0..=8).map(|k| {
            let a = k as f32 / 8.0 * PI;
            c + Vec3::new(a.cos() * 0.08, 0.76 + a.sin() * 0.09, 0.0)
        }).collect();
        g.rope(&pts, 0.014, IRON_LIGHT);
    }
}

/// Светящееся ядро фонаря с основанием в `c`.
fn lantern_core(g: &mut Geo, c: Vec3) {
    // Пламя свечи: капля с тёплым низом, ярче белого (свечение — блумом камеры).
    g.lathe(c, &[(0.0, 0.295), (0.018, 0.305), (0.028, 0.325), (0.024, 0.35), (0.012, 0.375), (0.0, 0.395)], 12, |k| if k <= 1 { [1.0, 0.55, 0.18] } else { GLOW_CORE });
}

/// Цепочка звеньями от `top` вниз до `bottom` (по Y). Звенья ровно на весь отрезок и
/// заходят друг в друга, нижнее — в ручку фонаря (правки 2026-12-11: «между цепью и лампой просветы»).
fn chain(g: &mut Geo, top: Vec3, bottom: Vec3) {
    let span = (top.y - bottom.y).max(0.05);
    let n = (span / 0.07).ceil().max(1.0) as i32;
    let step = span / n as f32;
    for k in 0..=n {
        // Середины от `top` до `bottom` включительно: верхнее звено держится за крюк, нижнее — за ручку.
        let c = top.lerp(bottom, k as f32 / n as f32);
        let turn = if k % 2 == 0 { 0.0 } else { FRAC_PI_2 };
        let half = (step * 0.5 + 0.02).max(0.045);
        let pts: Vec<Vec3> = (0..=12)
            .map(|i| {
                let a = i as f32 / 12.0 * TAU;
                let p = Vec3::new(a.cos() * 0.026, a.sin() * half, 0.0);
                c + Quat::from_rotation_y(turn) * p
            })
            .collect();
        g.rope(&pts, 0.009, if k % 2 == 0 { IRON } else { IRON_LIGHT });
    }
}

/// Фонарь на столбе с крюком (у стогов, на пирсе): (корпус, ядро, точка света).
pub fn lantern_post() -> (Mesh, Mesh, Vec3) {
    let mut body = Geo::default();
    let mut glow = Geo::default();
    let at = Vec3::new(0.625, 0.875, 0.0);
    body.blob(Vec3::Y * 0.03, Vec3::new(0.16, 0.08, 0.16), shade(POST, 0.8), 0.2, 2);
    body.log(Vec3::ZERO, Vec3::Y * 2.12, 0.1, POST);
    body.beam_to(Vec3::new(-0.05, 2.04, 0.0), Vec3::new(0.72, 2.04, 0.0), 0.12, 0.12, POST);
    body.tube(Vec3::new(0.0, 1.62, 0.0), Vec3::new(0.34, 1.99, 0.0), 0.04, 0.04, 8, shade(POST, 0.9), None);
    // Крюк и короткая цепочка до ручки фонаря.
    body.rope(&[Vec3::new(at.x, 1.98, 0.0), Vec3::new(at.x, 1.90, 0.0), Vec3::new(at.x + 0.04, 1.86, 0.0)], 0.014, IRON);
    chain(&mut body, Vec3::new(at.x, 1.87, 0.0), at + Vec3::Y * 0.83);
    lantern_body(&mut body, at, true);
    lantern_core(&mut glow, at);
    (body.build(), glow.build(), at + Vec3::Y * 0.31)
}

/// Фонарь на цепочке: верх в нуле (крюк в потолке), висит вниз на `chain` кубиков.
pub fn lantern_hanging(links: i32) -> (Mesh, Mesh, Vec3) {
    let mut body = Geo::default();
    let mut glow = Geo::default();
    let at = Vec3::Y * ((-links - 5) as f32 * VOX);
    body.lathe(Vec3::ZERO, &[(0.0, 0.0), (0.12, 0.0), (0.12, 0.05), (0.0, 0.06)], 12, |_| IRON);
    chain(&mut body, Vec3::Y * -0.02, at + Vec3::Y * 0.83);
    lantern_body(&mut body, at, true);
    lantern_core(&mut glow, at);
    (body.build(), glow.build(), at + Vec3::Y * 0.31)
}

/// Фонарь, стоящий на полу: (корпус, ядро, точка света).
pub fn lantern_standing() -> (Mesh, Mesh, Vec3) {
    let mut body = Geo::default();
    let mut glow = Geo::default();
    lantern_body(&mut body, Vec3::ZERO, true);
    lantern_core(&mut glow, Vec3::ZERO);
    (body.build(), glow.build(), Vec3::Y * 0.31)
}

/// Пирс: от нуля вдоль +X, верх настила в нуле. Доски поперёк, круглые сваи в дно,
/// продольные лаги, на конце площадка с бухтой каната.
pub fn pier() -> Mesh {
    use super::layout::{PIER_HALF, PIER_HEAD, PIER_HEAD_HALF, PIER_LEN, PIER_Y};
    let mut g = Geo::default();
    let mut d = Dice::new(17);
    let water = PIER_Y - crate::water::WATER_Y;
    let bw = 0.5;
    let mut x = -0.5;
    let mut k = 0;
    while x < PIER_LEN - 0.01 {
        let w = if x + bw * 0.5 >= PIER_LEN - PIER_HEAD { PIER_HEAD_HALF } else { PIER_HALF };
        let gray = d.next() < 0.25;
        let c: Rgb = if gray { [0.62, 0.55, 0.46] } else { [0.70, 0.54, 0.36] };
        let off = d.range(-0.06, 0.06);
        let mut half = Vec3::new(bw * 0.5 - 0.02, 0.05, w - 0.05 - off.abs());
        if k % 7 == 3 {
            half.z -= 0.08;
        }
        board(&mut g, Vec3::new(x + bw * 0.5, -0.06 + d.range(-0.008, 0.008), off), half, shade(c, 0.86 + 0.24 * d.next()));
        x += bw;
        k += 1;
    }
    // Лаги под досками.
    for (x0, x1, w) in [(-0.5, PIER_LEN - PIER_HEAD, PIER_HALF), (PIER_LEN - PIER_HEAD, PIER_LEN, PIER_HEAD_HALF)] {
        for z in [-w + 0.3, w - 0.4] {
            board(&mut g, Vec3::new((x0 + x1) * 0.5, -0.22, z), Vec3::new((x1 - x0) * 0.5, 0.11, 0.1), PLANK_DARK);
        }
    }
    // Сваи: у воды темнее и с зелёным налётом.
    let pile = |g: &mut Geo, x: f32, z: f32, up: f32| {
        let base = Vec3::new(x, 0.0, z);
        let (deep, wet) = (-water - 0.6, -water + 0.12);
        g.tube(base - Vec3::Y * 10.0, base + Vec3::Y * deep, 0.13, 0.13, 12, shade(POST, 0.7), None);
        g.tube(base + Vec3::Y * deep, base + Vec3::Y * wet, 0.13, 0.13, 12, [0.26, 0.36, 0.20], None);
        g.tube(base + Vec3::Y * wet, base + Vec3::Y * up, 0.13, 0.12, 12, shade(POST, 1.15), Some(mix(POST, [0.86, 0.72, 0.52], 0.5)));
    };
    let mut x = 0.625;
    while x < PIER_LEN - PIER_HEAD {
        for z in [-PIER_HALF - 0.125, PIER_HALF + 0.125] {
            pile(&mut g, x, z, if (((x - 0.625) / 3.0).round() as i32) % 2 == 0 { 0.85 } else { 0.2 });
        }
        x += 3.0;
    }
    let (hx, wz) = (PIER_LEN - PIER_HEAD + 0.125, PIER_HEAD_HALF + 0.125);
    for (x, z, up) in [(hx, -wz, 0.85), (hx, wz, 0.85), (PIER_LEN - 0.125, -wz, 0.85), (PIER_LEN - 0.125, wz, 0.85), (PIER_LEN - 0.125, 0.0, -0.1)] {
        pile(&mut g, x, z, up);
    }
    // Бухта каната на площадке.
    let c = Vec3::new(PIER_LEN - PIER_HEAD + 1.0, 0.0, PIER_HEAD_HALF - 1.0);
    let pts: Vec<Vec3> = (0..=90)
        .map(|i| {
            let a = i as f32 / 30.0 * TAU;
            let r = 0.5 - 0.12 * (i as f32 / 90.0);
            c + Vec3::new(a.cos() * r, 0.04 + 0.07 * (i as f32 / 90.0), a.sin() * r)
        })
        .collect();
    g.kind = Some(5);
    g.rope(&pts, 0.04, STRAW_DARK);
    g.build()
}

/// Вышка над стволом: четыре бревна-столба, обвязка на двух уровнях, раскосы по бокам X.
/// `height` — высота столбов в кубиках, `wheel` — колесо со спицами наверху (на поверхности).
pub fn headframe(height: i32, wheel: bool) -> Mesh {
    let mut g = Geo::default();
    let mut d = Dice::new(23);
    let p = 1.25;
    let top = (height + 1) as f32 * VOX;
    for (x, z) in [(-p, -p), (p, -p), (-p, p), (p, p)] {
        g.log(Vec3::new(x, 0.0, z), Vec3::new(x, top, z), 0.13, shade(POST, 0.95 + 0.1 * d.next()));
    }
    for y in [(height / 2) as f32 * VOX + 0.06, height as f32 * VOX + 0.06] {
        for s in [-1.0f32, 1.0] {
            g.log(Vec3::new(-p - 0.14, y, s * p), Vec3::new(p + 0.14, y, s * p), 0.085, PLANK_DARK);
            g.log(Vec3::new(s * p, y + 0.03, -p - 0.14), Vec3::new(s * p, y + 0.03, p + 0.14), 0.085, PLANK_DARK);
        }
    }
    // Раскосы на боковых сторонах X: от низа одного столба к середине другого.
    for s in [-1.0f32, 1.0] {
        g.tube(Vec3::new(s * p, 0.1, -p + 0.1), Vec3::new(s * p, (height / 2) as f32 * VOX, p - 0.1), 0.065, 0.065, 10, PLANK, None);
    }
    if wheel {
        let axle_y = (height + 5) as f32 * VOX + VOX * 0.5;
        let c = Vec3::new(0.0, axle_y, 0.0625);
        // Обод, спицы, ступица.
        let (rr, tr) = (0.6, 0.055);
        g.surface(40, 8, true, |u, v| {
            let a = u * TAU;
            let b = v * TAU;
            let rad = rr + tr * b.cos();
            (c + Vec3::new(a.cos() * rad, a.sin() * rad, tr * b.sin()), PLANK_DARK)
        });
        for k in 0..8 {
            let a = k as f32 / 8.0 * TAU + 0.2;
            g.tube(c, c + Vec3::new(a.cos(), a.sin(), 0.0) * (rr - 0.03), 0.03, 0.025, 8, PLANK_DARK, None);
        }
        g.blob(c, Vec3::new(0.11, 0.11, 0.09), IRON, 0.0, 0);
        // Ось вдоль Z и стойки-«козлы» на верхней обвязке.
        g.tube(Vec3::new(0.0, axle_y, -p - 0.1), Vec3::new(0.0, axle_y, p + 0.1), 0.035, 0.035, 10, IRON, Some(IRON_LIGHT));
        let beam = height as f32 * VOX + 0.06;
        for s in [-1.0f32, 1.0] {
            for sx in [-1.0f32, 1.0] {
                g.tube(Vec3::new(sx * 0.45, beam + 0.05, s * p), Vec3::new(0.0, axle_y + 0.02, s * p), 0.05, 0.045, 8, PLANK, None);
            }
        }
    }
    g.build()
}

/// Крепь: два бревна по краям хода и балка поверху (вдоль X, ход вдоль Z), подкосы под балкой.
/// `height` — от пола до потолка, `half` — от середины до столба, м.
pub fn support(height: f32, half: f32) -> Mesh {
    let mut g = Geo::default();
    let top = (height / VOX).floor() * VOX;
    let w = (half / VOX).floor() * VOX;
    for s in [-1.0f32, 1.0] {
        g.log(Vec3::new(s * w, 0.0, 0.0), Vec3::new(s * w, top - 0.02, 0.0), 0.12, POST);
        // Подкос от столба к балке.
        g.tube(Vec3::new(s * (w - 0.06), top - 0.65, 0.0), Vec3::new(s * (w - 0.55), top - 0.1, 0.0), 0.05, 0.05, 8, PLANK_DARK, None);
    }
    g.log(Vec3::new(-w - 0.16, top - 0.02, 0.0), Vec3::new(w + 0.16, top - 0.02, 0.0), 0.12, PLANK);
    g.build()
}

/// Половинка люка над стволом (1,25 × 2,5 м): три доски вдоль Z и две железные полосы.
pub fn hatch() -> Mesh {
    let mut g = Geo::default();
    let bw = 1.25 / 3.0;
    for k in 0..3 {
        let x = -0.625 + (k as f32 + 0.5) * bw;
        board(&mut g, Vec3::new(x, 0.06, -0.0625), Vec3::new(bw * 0.5 - 0.008, 0.055, 1.25), if k == 1 { shade(PLANK, 0.9) } else { PLANK });
    }
    for z in [-0.9375, 0.9375] {
        g.rbox_ex(Vec3::new(0.0, 0.122, z), Vec3::new(0.63, 0.012, 0.055), 0.008, |_, _| IRON, 0.0, None);
    }
    g.build()
}

/// Дощатый настил вокруг ствола у земли с бортиком по внутреннему краю (кроме середины +Z).
pub fn collar(inner: f32, outer: f32) -> Mesh {
    let mut g = Geo::default();
    let (i, o) = ((inner / VOX).floor() * VOX, (outer / VOX).floor() * VOX);
    let y = 0.0625;
    let mut d = Dice::new(29);
    // Полосы досок: спереди и сзади во всю ширину, по бокам между ними.
    let bw = 0.33;
    for (z0, z1) in [(-o, -i), (i, o)] {
        let n = ((z1 - z0) / bw).ceil() as i32;
        for k in 0..n {
            let a = z0 + (z1 - z0) * k as f32 / n as f32;
            let b = z0 + (z1 - z0) * (k + 1) as f32 / n as f32;
            board(&mut g, Vec3::new(0.0, y, (a + b) * 0.5), Vec3::new(o, 0.055, (b - a) * 0.5 - 0.006), shade(PLANK, 0.85 + 0.2 * d.next()));
        }
    }
    for (x0, x1) in [(-o, -i), (i, o)] {
        let n = ((x1 - x0) / bw).ceil() as i32;
        for k in 0..n {
            let a = x0 + (x1 - x0) * k as f32 / n as f32;
            let b = x0 + (x1 - x0) * (k + 1) as f32 / n as f32;
            board(&mut g, Vec3::new((a + b) * 0.5, y, 0.0), Vec3::new((b - a) * 0.5 - 0.006, 0.055, i), shade(PLANK, 0.85 + 0.2 * d.next()));
        }
    }
    // Бортик: сзади (−Z) и по бокам; спереди (+Z) только на углах — вход в клетку.
    let ry = 0.17;
    g.log(Vec3::new(-i - 0.06, ry, -i - 0.06), Vec3::new(i + 0.06, ry, -i - 0.06), 0.06, PLANK_DARK);
    for s in [-1.0f32, 1.0] {
        g.log(Vec3::new(s * (i + 0.06), ry, -i - 0.06), Vec3::new(s * (i + 0.06), ry, i + 0.06), 0.06, PLANK_DARK);
    }
    g.build()
}

/// Факел на столбе шахты: палка с держателем к −Z (`flame` — только пламя). Палка по центру.
pub fn torch(flame: bool) -> Mesh {
    let mut g = Geo::default();
    if flame {
        return torch_fire(0, Vec3::Y * 0.47, 0.075, 0.38);
    } else {
        g.tube(Vec3::ZERO, Vec3::Y * 0.5, 0.04, 0.05, 10, [0.52, 0.34, 0.18], Some([0.40, 0.26, 0.14]));
        g.blob(Vec3::Y * 0.47, Vec3::new(0.06, 0.06, 0.06), [0.20, 0.17, 0.15], 0.15, 9);
        // Держатель: хомут и пластина к стене.
        g.lathe(Vec3::Y * 0.17, &[(0.052, 0.0), (0.058, 0.01), (0.058, 0.05), (0.052, 0.06)], 10, |_| IRON);
        g.tube(Vec3::new(0.0, 0.2, -0.05), Vec3::new(0.0, 0.2, -0.13), 0.018, 0.018, 8, IRON, None);
        g.rbox_ex(Vec3::new(0.0, 0.2, -0.135), Vec3::new(0.04, 0.07, 0.008), 0.006, |_, _| IRON_LIGHT, 0.0, None);
    }
    g.build()
}

/// Язык пламени: капля от `base` высотой `h`, наклон `lean` вдоль X. Цвет от белого к оранжевому.
pub fn tongue(g: &mut Geo, base: Vec3, w: f32, h: f32, lean: f32) {
    let prof: Vec<(f32, f32)> = (0..=9)
        .map(|i| {
            let t = i as f32 / 9.0;
            let r = if i == 9 { 0.0 } else { w * (4.0 * t * (1.0 - t)).max(0.0).sqrt() * (1.2 - 0.7 * t) + if i == 0 { w * 0.3 } else { 0.0 } };
            (r, t * h)
        })
        .collect();
    g.at(Transform::from_translation(base).with_rotation(Quat::from_rotation_z(lean)), |g| {
        g.lathe(Vec3::ZERO, &prof, 10, |i| if i < 3 { [1.0, 0.95, 0.62] } else if i < 6 { [1.0, 0.70, 0.22] } else { [0.97, 0.40, 0.09] })
    });
}

/// Поставленный факел (`qol::torch`): палка высотой `len`, шириной `w`, сверху обмотка с углём.
pub fn torch_stick(len: f32, w: f32) -> Mesh {
    let mut g = Geo::default();
    let wrap = len - 3.0 * 0.055;
    g.tube(Vec3::ZERO, Vec3::Y * wrap, w * 0.42, w * 0.5, 10, [0.52, 0.34, 0.18], Some([0.40, 0.26, 0.14]));
    g.lathe(Vec3::Y * wrap, &[(w * 0.5, 0.0), (w * 0.62, 0.02), (w * 0.64, len - wrap - 0.03), (w * 0.4, len - wrap), (0.0, len - wrap + 0.005)], 10, |k| if k % 2 == 0 { [0.13, 0.12, 0.13] } else { [0.24, 0.19, 0.15] });
    g.build()
}

/// Кадров живого огня факела (`torch_fire`): цикл без скачка, кадры идут подряд.
pub const FIRE_FRAMES: usize = 16;

/// Живой огонь факела, кадр `frame` из `FIRE_FRAMES`: капля от `base` шириной `w` и высотой `h`,
/// изгибается волной снизу вверх (низ на месте, кончик гуляет сильнее), высота дышит,
/// по боку бегут языки; иногда от кончика отрывается и улетает огонёк. Все колебания —
/// целые гармоники кадра, поэтому цикл замкнут (правки 2026-12-11: «анимацию огня переделай»).
pub fn torch_fire(frame: usize, base: Vec3, w: f32, h: f32) -> Mesh {
    let mut g = Geo::default();
    let f = (frame % FIRE_FRAMES) as f32 / FIRE_FRAMES as f32 * TAU;
    let tall = h * (1.0 + 0.13 * (f * 2.0).sin() + 0.07 * (f * 3.0 + 1.3).sin());
    let bend = |v: f32| {
        let k = v.powf(1.4);
        Vec3::new(w * 0.75 * k * (f + v * 2.6).sin(), 0.0, w * 0.45 * k * (f * 2.0 + v * 2.0 + 0.8).sin())
    };
    g.surface(14, 14, true, |u, v| {
        let a = u * TAU;
        // Капля: пузо в нижней трети, кончик острый, дно круглое.
        let mut r = w * 1.55 * v.max(0.0).powf(0.42) * (1.0 - v).max(0.0).powf(0.95);
        // Языки по боку: бегут вверх и по кругу.
        r *= 1.0 + 0.16 * v * (a * 3.0 + f * 2.0 - v * 7.0).sin();
        let p = base + bend(v) + Vec3::new(a.cos() * r, v * tall, a.sin() * r);
        let c = if v < 0.18 {
            [1.0, 0.97, 0.80]
        } else if v < 0.42 {
            mix([1.0, 0.96, 0.70], [1.0, 0.80, 0.32], (v - 0.18) / 0.24)
        } else {
            mix([1.0, 0.66, 0.20], [0.92, 0.30, 0.07], ((v - 0.42) / 0.58).min(1.0))
        };
        (p, c)
    });
    // Отрыв огонька: половину цикла летит вверх от кончика и гаснет.
    let life = ((frame % FIRE_FRAMES) as f32 / FIRE_FRAMES as f32 * 2.0).fract();
    if life > 0.15 && life < 0.75 {
        let up = (life - 0.15) / 0.6;
        let at = base + bend(1.0) * 1.2 + Vec3::Y * (tall * (0.95 + 0.45 * up));
        let s = w * 0.3 * (1.0 - up);
        g.blob(at, Vec3::new(s, s * 1.6, s), mix([1.0, 0.70, 0.22], [0.95, 0.35, 0.08], up), 0.0, 0);
    }
    g.build()
}

/// Пламя поставленного факела, кадр `frame` из `FIRE_FRAMES`: над обмоткой на высоте `y0` (клетка `cell`).
pub fn torch_flame(frame: usize, y0: f32, cell: f32) -> Mesh {
    torch_fire(frame, Vec3::Y * (y0 - cell * 0.6), cell * 1.6, cell * 6.2)
}

/// Костёр в мире (клетка `cell`): кольцо крупных камней вплотную, внутри зола с угольками,
/// круглая решётка лежит прямо на камнях на высоте `grill` клеток — без железных ножек
/// (правки 2026-12-11b: клетка на ножках «просто не выглядит как костёр»).
/// Дрова — отдельно (`campfire_logs`): их видно, только пока в костре есть топливо.
pub fn campfire(cell: f32, grill: i32) -> Mesh {
    let mut g = Geo::default();
    let mut d = Dice::new(41);
    let top = (grill as f32 + 0.5) * cell;
    // Камни: 10 штук по кругу, сплюснутые и разные, касаются соседей; верх у решётки.
    let n = 10;
    for k in 0..n {
        let a = k as f32 / n as f32 * TAU + d.range(-0.08, 0.08);
        let out = Vec3::new(a.cos(), 0.0, a.sin());
        let c = out * d.range(7.8, 8.4) * cell;
        let hy = top * d.range(0.5, 0.56);
        let b = d.range(0.28, 0.44);
        let col = [b, b * d.range(0.97, 1.0), b * d.range(1.0, 1.05)];
        // Длинная сторона камня — вдоль кольца.
        let rot = Quat::from_rotation_y(-(a + FRAC_PI_2));
        g.at(Transform::from_translation(c + Vec3::Y * hy * 0.92).with_rotation(rot), |g| {
            g.blob(Vec3::ZERO, Vec3::new(d.range(2.6, 3.1) * cell, hy, d.range(2.0, 2.6) * cell), col, 0.14, k as u32);
        });
    }
    // Зола: тёмная чаша внутри кольца, серые бугорки пепла и чёрные угольки.
    g.lathe(Vec3::ZERO, &[(0.0, 0.035), (3.0 * cell, 0.03), (6.2 * cell, 0.012), (6.8 * cell, 0.0)], 20, |k| if k < 2 { [0.12, 0.11, 0.11] } else { [0.20, 0.19, 0.18] });
    for k in 0..9 {
        let a = d.range(0.0, TAU);
        let r = d.range(0.5, 5.0) * cell;
        let p = Vec3::new(a.cos() * r, 0.03, a.sin() * r);
        let (col, s) = if k % 3 == 0 { ([0.42, 0.40, 0.38], 1.3) } else { ([0.09, 0.08, 0.08], 0.9) };
        g.blob(p, Vec3::new(s, 0.5 * s, s * 0.8) * cell, col, 0.2, 200 + k);
    }
    // Решётка: обод и прутья поперёк, лежат на камнях.
    let rr = 7.4 * cell;
    let iron = [0.25, 0.25, 0.28];
    let ring: Vec<Vec3> = (0..=28).map(|k| {
        let a = k as f32 / 28.0 * TAU;
        Vec3::new(a.cos() * rr, top, a.sin() * rr)
    }).collect();
    g.rope(&ring, cell * 0.32, iron);
    for k in -3..=3 {
        let x = k as f32 * 2.0 * cell;
        let z = (rr * rr - x * x).max(0.0).sqrt();
        g.tube(Vec3::new(x, top, -z), Vec3::new(x, top, z), cell * 0.22, cell * 0.22, 6, iron, None);
    }
    g.build()
}

/// Вариантов кучи дров у костра (`campfire_logs`).
pub const LOG_PILES: usize = 4;

/// Дрова костра, куча `seed`: (поленья, угли на них). Поленья лежат как попало — шалашиком
/// с разными углами, длинами и толщиной, одно-два плашмя поперёк; угли — на верхних сторонах
/// поленьев ближе к середине (правки 2026-12-11: «рандомно, а не идеально симметрично»).
pub fn campfire_logs(cell: f32, seed: u64) -> (Mesh, Mesh) {
    let mut g = Geo::default();
    g.kind = Some(9);
    let mut e = Geo::default();
    let mut d = Dice::new(seed * 977 + 13);
    let mut logs: Vec<(Vec3, Vec3, f32)> = Vec::new();
    // Плашмя на золе: одно-два полена под случайным углом.
    for _ in 0..1 + (d.next() < 0.5) as usize {
        let a = d.range(0.0, TAU);
        let half = d.range(4.0, 5.8) * cell;
        let off = Vec3::new(d.range(-1.5, 1.5), 0.0, d.range(-1.5, 1.5)) * cell;
        let dir = Vec3::new(a.cos(), d.range(-0.04, 0.04), a.sin());
        let r = d.range(0.9, 1.2) * cell;
        logs.push((off - dir * half + Vec3::Y * r, off + dir * half + Vec3::Y * r, r));
    }
    // Шалаш: 4–5 поленьев снаружи на земле, концы сходятся над серединой (не в одну точку).
    let n = 4 + (d.next() < 0.5) as usize;
    let turn = d.range(0.0, TAU);
    for k in 0..n {
        let a = turn + k as f32 / n as f32 * TAU + d.range(-0.4, 0.4);
        let out = d.range(4.6, 5.8) * cell;
        let r = d.range(0.8, 1.1) * cell;
        let foot = Vec3::new(a.cos() * out, r, a.sin() * out);
        let tip = Vec3::new(d.range(-1.6, 1.6) * cell, d.range(2.6, 3.6) * cell, d.range(-1.6, 1.6) * cell);
        logs.push((foot, tip, r));
    }
    for (k, (a, b, r)) in logs.iter().copied().enumerate() {
        let bark = mix([0.27, 0.17, 0.10], [0.42, 0.28, 0.16], d.next());
        g.log(a, b, r, bark);
        // Угли на верхней стороне, ближе к огню; у лежачих — посередине.
        for j in 0..3 {
            let t = if k < 2 && a.y < 2.0 * cell { d.range(0.3, 0.7) } else { d.range(0.55, 0.95) };
            let p = a.lerp(b, t) + Vec3::Y * r * 0.75;
            let c = if (j + k) % 2 == 0 { [1.0, 0.36, 0.08] } else { [0.85, 0.22, 0.05] };
            e.blob(p, Vec3::new(0.7, 0.4, 0.7) * cell, c, 0.2, (k * 3 + j) as u32);
        }
    }
    (g.build(), e.build())
}

/// Пламя костра, кадр `frame`: большой язык в середине и четыре малых вокруг (клетка `cell`).
pub fn campfire_flame(frame: usize, cell: f32) -> Mesh {
    let mut g = Geo::default();
    let lean = [0.0, 0.12, 0.0, -0.12][frame];
    let tongues = [(0.0, 0.0, 2.6, [12.0, 11.0, 13.0, 12.0][frame]), (3.0, 1.0, 1.5, [4.0, 5.0, 5.0, 3.0][frame]), (-3.0, -1.0, 1.5, [5.0, 3.0, 4.0, 5.0][frame]), (1.0, -3.0, 1.5, [3.0, 4.0, 5.0, 4.0][frame]), (-1.0, 3.0, 1.5, [5.0, 4.0, 3.0, 5.0][frame])];
    for (k, (x, z, r, tall)) in tongues.into_iter().enumerate() {
        tongue(&mut g, Vec3::new(x * cell, 2.0 * cell, z * cell), r * cell, tall * cell, lean * if k % 2 == 0 { 1.0 } else { -0.7 });
    }
    g.build()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ни одной NaN в вершинах (одна NaN прячет весь меш) и меши не пустые.
    #[test]
    fn smooth_camp_meshes_are_valid() {
        let meshes = [
            gazebo(),
            haystack(3),
            lantern_post().0,
            lantern_hanging(20).0,
            lantern_standing().1,
            pier(),
            headframe(36, true),
            support(3.6, 1.5),
            hatch(),
            collar(1.5, 2.3),
            torch(false),
            torch(true),
            torch_stick(0.6, 0.11),
            torch_flame(1, 0.6, 0.055),
            campfire(0.055, 4),
            campfire_flame(2, 0.055),
            campfire_logs(0.055, 1).0,
            campfire_logs(0.055, 2).1,
        ];
        let more: Vec<Mesh> = (0..FIRE_FRAMES).map(|f| torch_fire(f, Vec3::ZERO, 0.08, 0.4)).chain((0..6).map(haystack)).chain((0..LOG_PILES as u64).map(|k| campfire_logs(0.055, k).0)).collect();
        for (i, m) in meshes.iter().chain(more.iter()).enumerate() {
            let Some(bevy::mesh::VertexAttributeValues::Float32x3(p)) = m.attribute(Mesh::ATTRIBUTE_POSITION) else { panic!("{i}: нет позиций") };
            assert!(!p.is_empty(), "{i}: пустой меш");
            assert!(p.iter().flatten().all(|v| v.is_finite()), "{i}: NaN в вершинах");
        }
    }
}
