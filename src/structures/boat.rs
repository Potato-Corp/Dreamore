//! Брошенная торговая лодка (Update 6.2): села на мель носом к берегу, накренилась на правый борт.
//!
//! Оси: нос к −z, палуба на `DECK`. Корпус строится ровно, потом вся лодка наклонена `lean()`
//! (крен и нос вверх); столкновения — мелкие коробки, повёрнутые вместе с ней.
//! Внутрь ведёт пробоина в правом борту, из трюма — лестница через люк на палубу, на корме рубка
//! торговца с его книгой (`reads`, записка 100) и сундуком. В трюме по щиколотку воды.

use super::geo::{Dice, Geo, Rgb, mix, shade};
use super::models::{Model, barrel, crate_box, palette::*, wood};
use super::sites::Site;
use crate::camp::ore::Mineral;
use crate::inventory::Item;
use bevy::prelude::*;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

/// Половина длины корпуса и полуширина посередине.
const LEN: f32 = 7.2;
const BEAM: f32 = 2.6;
/// Пол трюма, палуба и верх борта над килем.
const HOLD: f32 = 0.35;
const DECK: f32 = 2.6;
const RAIL: f32 = 3.3;
/// Пробоина в правом борту: от и до по z.
const HOLE: (f32, f32) = (-3.5, -1.5);
/// Люк над лестницей: полуширина и z от, до. Над нижними ступенями он длиннее лестницы: пол под телом —
/// самая высокая ступень под ним, и с коротким люком голова упиралась в палубу на полпути вниз.
const HATCH: (f32, f32, f32) = (0.75, -1.35, 2.4);
/// Где начинается лестница.
const STAIR_FROM: f32 = -0.3;
/// Рубка: полуширина, z от, до, высота стен.
const CABIN: (f32, f32, f32, f32) = (1.45, 3.4, 6.1, 2.05);

/// Крен на правый борт и нос вверх.
fn lean() -> Transform {
    Transform::from_xyz(0.0, 0.12, 0.0).with_rotation(Quat::from_rotation_z(-0.11) * Quat::from_rotation_x(0.04))
}

/// Полуширина корпуса на длине `z` и высоте `y`: острый нос, срезанная корма, к килю у́же.
fn width(z: f32, y: f32) -> f32 {
    let s = z / LEN;
    let plan = if s < 0.0 { (1.0 - (-s).powf(2.3)).max(0.0).powf(0.75) } else { 1.0 - 0.36 * s * s };
    let t = (y / 1.7).clamp(0.0, 1.0);
    BEAM * plan * (0.30 + 0.70 * (1.0 - (1.0 - t).powf(2.2))) + 0.02
}

/// Борт выше к носу и корме.
fn sheer(z: f32) -> f32 {
    0.45 * (z / LEN).powi(2)
}

fn in_hole(z: f32, y: f32) -> bool {
    // Края рваные: своя длина у каждой доски.
    let j = ((y * 7.3).sin() * 43.7).fract() * 0.22;
    z > HOLE.0 + j && z < HOLE.1 + j * 0.8 && y < 2.45
}

pub fn build(m: &mut Model, d: &mut Dice, _site: &Site) {
    let tilt = lean();
    m.body.xf = tilt;
    m.glow.xf = tilt;
    hull(&mut m.body, d);
    deck(&mut m.body, d);
    cabin(m, d);
    cargo(m, d);
    mast(&mut m.body, d);
    m.body.xf = Transform::IDENTITY;
    m.glow.xf = Transform::IDENTITY;
    // Отдельные вещи и сундуки стоят прямо, их точки наклонены вместе с лодкой.
    let at = |x: f32, y: f32, z: f32| tilt.transform_point(Vec3::new(x, y, z));
    m.chests.push((at(0.75, DECK + 0.02, 5.45), PI, vec![(Item::Coin, 8), (Item::Pearl, 2), (Item::GoldIngot, 2), (Item::Ore(Mineral::Ruby), 1), (Item::Ore(Mineral::Emerald), 1), (Item::Rope, 3), (Item::WaterBottle, 1)]));
    m.chests.push((at(0.0, HOLD + 0.3, 5.0), PI, vec![(Item::Glass, 6), (Item::IronIngot, 4), (Item::Coin, 4), (Item::Charcoal, 6), (Item::Rope, 3), (Item::WheatSeeds, 6), (Item::Torch, 4)]));
    m.reads.push((at(-0.85, DECK + 0.95, 5.5), 100, "[E] Открыть книгу учёта"));
    shore(m, d);
}

/// Обшивка внахлёст (клинкер), киль, штевни, рёбра и пол трюма.
fn hull(g: &mut Geo, d: &mut Dice) {
    const ROWS: usize = 11;
    const COLS: usize = 18;
    let tar = mix(WOOD_DARK, WOOD, 0.45);
    for side in [-1.0f32, 1.0] {
        for row in 0..ROWS {
            let (t0, t1) = (row as f32 / ROWS as f32, (row + 1) as f32 / ROWS as f32);
            // Верхние доски — крашеный пояс торговца.
            let paint = row == ROWS - 2;
            let mut col = wood(d);
            for c in 0..COLS {
                if c % 4 == row % 4 {
                    col = wood(d);
                }
                let z = |u: f32| -LEN + (c as f32 + u) / COLS as f32 * 2.0 * LEN;
                let y = |t: f32, z: f32| t * (RAIL + sheer(z));
                let mid = (z(0.5), y((t0 + t1) * 0.5, z(0.5)));
                if side > 0.0 && in_hole(mid.0, mid.1) {
                    continue;
                }
                let base = if paint { mix(CANVAS_TEAL, col, 0.35) } else if row < 4 { mix(tar, col, 0.3) } else { col };
                let base = shade(base, d.range(0.94, 1.04));
                g.kind = Some(1);
                g.surface(5, 3, side < 0.0, |u, v| {
                    let zz = z(u);
                    let yy = y(t0 - 0.012 + (t1 - t0 + 0.012) * v, zz);
                    // Низ доски выступает над верхом нижней.
                    let x = width(zz, yy) + 0.045 * (1.0 - v);
                    (Vec3::new(side * x, yy, zz), shade(base, 0.86 + 0.14 * v))
                });
                g.kind = None;
            }
        }
        // Планширь: брус по верху борта.
        let pts: Vec<Vec3> = (0..=24).map(|i| {
            let z = -LEN + i as f32 / 24.0 * 2.0 * LEN;
            Vec3::new(side * width(z, RAIL), RAIL + sheer(z), z)
        }).collect();
        let c = shade(wood(d), 0.85);
        for w in pts.windows(2) {
            g.beam_to(w[0], w[1], 0.17, 0.11, c);
        }
        // Рёбра изнутри.
        for k in 0..11 {
            let z = -5.6 + k as f32 * 1.15;
            let c = shade(WOOD_DARK, d.range(0.95, 1.25));
            let pts: Vec<Vec3> = (0..=7).map(|i| {
                let y = 0.1 + (DECK - 0.1) * i as f32 / 7.0;
                Vec3::new(side * (width(z, y) - 0.06), y, z)
            }).collect();
            for w in pts.windows(2) {
                let y = (w[0].y + w[1].y) * 0.5;
                // У пробоины рёбра сломаны: торчит только низ.
                if side > 0.0 && z > HOLE.0 && z < HOLE.1 && y > 0.5 {
                    continue;
                }
                g.beam_to(w[0], w[1], 0.12, 0.13, c);
            }
        }
        // Столкновения борта.
        let n = 24;
        for i in 0..n {
            let (za, zb) = (-LEN + i as f32 / n as f32 * 2.0 * LEN, -LEN + (i + 1) as f32 / n as f32 * 2.0 * LEN);
            let zc = (za + zb) * 0.5;
            for (y0, y1) in [(0.0f32, 0.9f32), (0.9, 1.8), (1.8, 2.5), (2.5, RAIL)] {
                let yc = (y0 + y1) * 0.5;
                if side > 0.0 && zc > HOLE.0 + 0.05 && zc < HOLE.1 + 0.1 && yc < 2.4 {
                    continue;
                }
                let x = side * width(zc, yc);
                // У носа борт идёт наискось: коробка шире.
                let slope = (width(za, yc) - width(zb, yc)).abs() * 0.5 + 0.05;
                g.solid(Vec3::new(x - slope, y0, za), Vec3::new(x + slope, y1 + if y1 == RAIL { sheer(zc) } else { 0.0 }, zb));
            }
        }
    }
    // Обломки досок у пробоины.
    for (y, z, len, a) in [(0.75f32, HOLE.0 + 0.1, 0.5f32, 0.5f32), (1.5, HOLE.0 + 0.2, 0.35, 0.2), (2.0, HOLE.1 - 0.05, -0.45, -0.3), (1.1, HOLE.1 + 0.05, -0.35, 0.25)] {
        let x = width(z, y);
        g.beam_to(Vec3::new(x, y, z), Vec3::new(x + 0.16, y - a * 0.3, z + len), 0.22, 0.035, shade(wood(d), 0.95));
    }
    // Корма: доски поперёк.
    for row in 0..ROWS {
        let (y0, y1) = (row as f32 / ROWS as f32 * (RAIL + sheer(LEN)), (row + 1) as f32 / ROWS as f32 * (RAIL + sheer(LEN)));
        let yc = (y0 + y1) * 0.5;
        let c = if row == ROWS - 2 { CANVAS_TEAL } else { wood(d) };
        g.kind = Some(1);
        g.rbox_ex(Vec3::new(0.0, yc, LEN), Vec3::new(width(LEN, yc) + 0.03, (y1 - y0) * 0.5 + 0.01, 0.05), 0.02, |_, _| c, 0.0, None);
        g.kind = None;
    }
    g.solid(Vec3::new(-width(LEN, 2.0), 0.0, LEN - 0.08), Vec3::new(width(LEN, 2.0), RAIL + 0.45, LEN + 0.08));
    // Киль, форштевень дугой, руль (сорван с верхней петли).
    let dark = shade(WOOD_DARK, 0.9);
    g.beam(Vec3::new(0.0, 0.02, 0.2), Vec3::new(0.12, 0.14, LEN - 0.2), dark);
    let stem: Vec<Vec3> = (0..=8).map(|i| {
        let t = i as f32 / 8.0;
        // До борта штевень прижат к обшивке, выше загибается вперёд.
        let y = t * 4.5;
        Vec3::new(0.0, y, -LEN - 0.02 - 0.5 * ((y - RAIL - 0.3).max(0.0) / 0.9).powi(2))
    }).collect();
    for w in stem.windows(2) {
        g.beam_to(w[0], w[1], 0.2, 0.24, dark);
    }
    // Завиток на носу: кольцо с жемчужиной, тот же мотив, что у руин.
    let top = stem[8];
    let curl: Vec<Vec3> = (0..=14).map(|i| {
        let a = -0.6 + i as f32 / 14.0 * 5.0;
        let r = 0.34 - 0.012 * i as f32;
        top + Vec3::new(0.0, 0.3 - a.cos() * r, -0.1 - a.sin() * r)
    }).collect();
    g.rope(&curl, 0.075, shade(WOOD, 0.9));
    g.blob(top + Vec3::new(0.0, 0.3, -0.1), Vec3::splat(0.1), [0.86, 0.84, 0.80], 0.0, 0);
    g.at(Transform::from_xyz(0.1, 1.2, LEN + 0.32).with_rotation(Quat::from_rotation_y(0.5) * Quat::from_rotation_z(0.14)), |g| {
        g.beam(Vec3::ZERO, Vec3::new(0.05, 1.25, 0.28), wood(d));
        g.beam(Vec3::new(0.0, -0.4, 0.0), Vec3::new(0.065, 0.05, 0.3), IRON);
    });
    // Пол трюма.
    let mut x = -1.75f32;
    while x < 1.75 {
        let hw = 0.115;
        let c = shade(mix(WOOD_DARK, WOOD_GRAY, d.range(0.2, 0.6)), 0.95);
        // Доска идёт, пока помещается в корпус.
        let fits = |z: f32| width(z, HOLD) > x.abs() + 0.1;
        let (mut z0, mut z1) = (0.0f32, 0.0f32);
        while z0 > -LEN && fits(z0 - 0.2) {
            z0 -= 0.2;
        }
        while z1 < LEN - 0.3 && fits(z1 + 0.2) {
            z1 += 0.2;
        }
        g.beam(Vec3::new(x, HOLD - 0.03, (z0 + z1) * 0.5), Vec3::new(hw, 0.03, (z1 - z0) * 0.5), c);
        x += 0.245;
    }
    for i in 0..20 {
        let (a, b) = (-6.6 + i as f32 * 0.68, -5.92 + i as f32 * 0.68);
        let w = width(a, HOLD).min(width(b, HOLD));
        for k in 0..4 {
            let (p, q) = (-w + k as f32 * w * 0.5, -w + (k + 1) as f32 * w * 0.5);
            g.solid(Vec3::new(p, 0.0, a), Vec3::new(q, HOLD, b));
        }
    }
    // Ракушки и водоросли по старой ватерлинии.
    for _ in 0..60 {
        let side = if d.next() < 0.5 { -1.0 } else { 1.0 };
        let (z, y) = (d.range(-6.4, 6.6), d.range(0.3, 1.25));
        if side > 0.0 && in_hole(z, y) {
            continue;
        }
        let p = Vec3::new(side * (width(z, y) + 0.05), y, z);
        if d.next() < 0.6 {
            g.blob(p, Vec3::splat(d.range(0.04, 0.08)), shade([0.74, 0.70, 0.62], d.range(0.8, 1.05)), 0.2, 3);
        } else {
            let h = d.range(0.2, 0.5);
            g.surface(3, 5, false, |u, v| (p + Vec3::new(side * 0.03, -v * h, (u - 0.5) * 0.09 * (1.1 - v)), shade([0.26, 0.40, 0.22], 1.1 - 0.4 * v)));
        }
    }
}

/// Палуба с люком и провалами, лестница, комингс, якорь.
fn deck(g: &mut Geo, d: &mut Dice) {
    let open = |x: f32, z: f32| x.abs() < HATCH.0 && z > HATCH.1 && z < HATCH.2;
    let lanes = 21;
    for i in 0..lanes {
        let x = (i as f32 - (lanes - 1) as f32 * 0.5) * 0.25;
        let end = |dir: f32| {
            let mut z = 0.0f32;
            while z.abs() < LEN - 0.15 && width(z + dir * 0.1, DECK) > x.abs() + 0.14 {
                z += dir * 0.1;
            }
            z
        };
        let (z0, z1) = (end(-1.0), end(1.0));
        // Доски по длине кусками; у люка разрыв.
        let mut cuts = [z0, z0 + d.range(1.8, 3.4), HATCH.1, HATCH.2, d.range(4.0, 5.4), z1];
        cuts.sort_by(f32::total_cmp);
        for w in cuts.windows(2) {
            let (a, b) = (w[0].max(z0), w[1].min(z1));
            // Одной доски у правого борта над пробоиной нет: в трюм падает свет.
            let gone = (14..=15).contains(&i) && a < -2.0 && b > -3.4;
            if b - a < 0.12 || open(x, (a + b) * 0.5) || gone {
                continue;
            }
            g.beam(Vec3::new(x, DECK - 0.035 + d.range(-0.008, 0.008), (a + b) * 0.5), Vec3::new(0.118, 0.035, (b - a) * 0.5 - 0.01), wood(d));
        }
    }
    let mut z = -LEN + 0.4;
    while z < LEN - 0.2 {
        let w = width(z, DECK);
        let n = (w * 2.0 / 0.5).ceil().max(1.0);
        for k in 0..n as usize {
            let (a, b) = (-w + k as f32 * 2.0 * w / n, -w + (k + 1) as f32 * 2.0 * w / n);
            if open((a + b) * 0.5, z + 0.15) {
                continue;
            }
            // Край люка режет коробку, а не она заходит в проём.
            let (a, b) = if z + 0.3 > HATCH.1 && z < HATCH.2 { if a + b < 0.0 { (a, b.min(-HATCH.0)) } else { (a.max(HATCH.0), b) } } else { (a, b) };
            g.solid(Vec3::new(a, DECK - 0.12, z), Vec3::new(b, DECK, z + 0.3));
        }
        z += 0.3;
    }
    // Бимсы под палубой.
    for k in 0..9 {
        let z = -5.0 + k as f32 * 1.3;
        if z > HATCH.1 && z < HATCH.2 {
            continue;
        }
        g.beam(Vec3::new(0.0, DECK - 0.13, z), Vec3::new(width(z, DECK) - 0.05, 0.06, 0.07), shade(WOOD_DARK, 1.1));
    }
    // Комингс люка низкий: через него перешагивают.
    let (hx, a, b) = HATCH;
    for s in [-1.0f32, 1.0] {
        g.beam(Vec3::new(s * (hx + 0.05), DECK + 0.07, (a + b) * 0.5), Vec3::new(0.05, 0.09, (b - a) * 0.5), shade(WOOD_DARK, 1.2));
    }
    // Лестница из трюма к корме.
    let a = STAIR_FROM;
    let n = 8;
    for k in 0..n {
        let y = HOLD + (DECK - HOLD) * (k + 1) as f32 / n as f32;
        let z = a + (b - a) * (k as f32 + 0.5) / n as f32;
        let run = (b - a) / n as f32;
        g.beam(Vec3::new(0.0, y - 0.03, z), Vec3::new(0.55, 0.03, run * 0.5 + 0.02), wood(d));
        g.solid(Vec3::new(-0.56, y - 0.25, z - run * 0.5), Vec3::new(0.56, y, z + run * 0.5));
    }
    for s in [-1.0f32, 1.0] {
        g.beam_to(Vec3::new(s * 0.58, HOLD, a - 0.05), Vec3::new(s * 0.58, DECK - 0.05, b), 0.05, 0.2, shade(WOOD_DARK, 1.15));
    }
    // Якорь у носа на канате и бухта каната.
    let at = Vec3::new(-0.5, DECK + 0.03, -4.7);
    let coil: Vec<Vec3> = (0..=40).map(|i| {
        let t = i as f32 / 40.0;
        let a = t * TAU * 3.2;
        at + Vec3::new(a.cos(), 0.0, a.sin()) * (0.34 - 0.06 * t) + Vec3::Y * (0.04 + t * 0.16)
    }).collect();
    g.rope(&coil, 0.032, ROPE);
}

/// Рубка торговца: стены, крыша, проём к носу, стол с книгой и весами, полка.
fn cabin(m: &mut Model, d: &mut Dice) {
    let (hx, z0, z1, h) = CABIN;
    let g = &mut m.body;
    let wall = |g: &mut Geo, d: &mut Dice, a: Vec2, b: Vec2, y0: f32, y1: f32| {
        let n = (a.distance(b) / 0.24).round().max(1.0);
        for k in 0..n as usize {
            let p = a.lerp(b, (k as f32 + 0.5) / n);
            let along = (b - a).abs();
            let half = if along.x > along.y { Vec3::new(along.x / n * 0.5 - 0.006, (y1 - y0) * 0.5, 0.03) } else { Vec3::new(0.03, (y1 - y0) * 0.5, along.y / n * 0.5 - 0.006) };
            g.beam(Vec3::new(p.x, DECK + (y0 + y1) * 0.5, p.y), half, wood(d));
        }
        // Коробка кусками и по длине, и по высоте: иначе крен раздувает её и сужает дверь.
        let rows = ((y1 - y0) / 0.5).ceil();
        let k = (a.distance(b) / 0.5).ceil();
        for i in 0..k as usize {
            let (p, q) = (a.lerp(b, i as f32 / k), a.lerp(b, (i + 1) as f32 / k));
            for r in 0..rows as usize {
                let y = |t: f32| DECK + y0 + (y1 - y0) * t / rows;
                g.solid(Vec3::new(p.x.min(q.x) - 0.03, y(r as f32), p.y.min(q.y) - 0.03), Vec3::new(p.x.max(q.x) + 0.03, y(r as f32 + 1.0), p.y.max(q.y) + 0.03));
            }
        }
    };
    // Бока с окном, зад глухой, спереди проём 1 м.
    for s in [-1.0f32, 1.0] {
        let x = s * hx;
        wall(g, d, Vec2::new(x, z0), Vec2::new(x, 4.35), 0.0, h);
        wall(g, d, Vec2::new(x, 4.35), Vec2::new(x, 5.15), 0.0, 1.0);
        wall(g, d, Vec2::new(x, 4.35), Vec2::new(x, 5.15), 1.6, h);
        wall(g, d, Vec2::new(x, 5.15), Vec2::new(x, z1), 0.0, h);
        wall(g, d, Vec2::new(s * 0.52, z0), Vec2::new(x, z0), 0.0, h);
        for z in [z0, z1] {
            g.beam(Vec3::new(x, DECK + h * 0.5, z), Vec3::new(0.07, h * 0.5, 0.07), WOOD_DARK);
        }
        g.beam(Vec3::new(s * 0.55, DECK + h * 0.5, z0), Vec3::new(0.045, h * 0.5, 0.055), WOOD_DARK);
    }
    wall(g, d, Vec2::new(-hx, z1), Vec2::new(hx, z1), 0.0, h);
    // Крыша дугой, доски вдоль; двух нет.
    let n = 13;
    for k in 0..n {
        let t = (k as f32 + 0.5) / n as f32 * 2.0 - 1.0;
        let (x, y) = (t * (hx + 0.2), DECK + h + 0.3 * (1.0 - t * t));
        if k != 8 {
            g.at(Transform::from_xyz(x, y, (z0 + z1) * 0.5).with_rotation(Quat::from_rotation_z(-0.6 * t * 0.35)), |g| {
                g.beam(Vec3::ZERO, Vec3::new((hx + 0.2) / n as f32 - 0.004, 0.03, (z1 - z0) * 0.5 + 0.22), wood(d));
            });
        }
        for i in 0..6 {
            let z = z0 - 0.2 + i as f32 * 0.52;
            g.solid(Vec3::new(x - 0.13, y - 0.06, z), Vec3::new(x + 0.13, y + 0.03, z + 0.52));
        }
    }
    for z in [z0, z1] {
        // Фронтон под дугой крыши.
        for k in 0..12 {
            let x = (k as f32 + 0.5) / 12.0 * 2.0 * hx - hx;
            let top = 0.3 * (1.0 - (x / (hx + 0.2)).powi(2)) - 0.02;
            g.beam(Vec3::new(x, DECK + h + top * 0.5, z), Vec3::new(hx / 12.0 - 0.005, top * 0.5, 0.028), wood(d));
        }
        g.beam(Vec3::new(0.0, DECK + h + 0.02, z), Vec3::new(hx, 0.06, 0.06), WOOD_DARK);
    }
    // Стол у левой стены: столешница, книга учёта, весы, чернильница.
    let desk = Vec3::new(-0.98, DECK + 0.78, 5.35);
    g.beam(desk, Vec3::new(0.4, 0.03, 0.6), shade(WOOD, 1.05));
    for (sx, sz) in [(-1.0f32, -1.0f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        g.beam(desk + Vec3::new(sx * 0.34, -0.4, sz * 0.54), Vec3::new(0.035, 0.38, 0.035), WOOD_DARK);
    }
    g.solid(desk - Vec3::new(0.4, 0.78, 0.6), desk + Vec3::new(0.4, 0.03, 0.6));
    g.at(Transform::from_translation(desk + Vec3::new(0.08, 0.035, 0.15)).with_rotation(Quat::from_rotation_y(FRAC_PI_2 + 0.2)), |g| {
        g.kind = Some(2);
        g.rbox_ex(Vec3::Y * 0.008, Vec3::new(0.25, 0.008, 0.17), 0.006, |_, _| [0.42, 0.20, 0.16], 0.0, None);
        g.kind = Some(0);
        for s in [-1.0f32, 1.0] {
            g.surface(7, 3, false, |u, v| (Vec3::new(s * u * 0.235, 0.018 + 0.045 * (u * PI).sin() * (1.0 - u * 0.5), (v - 0.5) * 0.31 * -s), shade([0.90, 0.85, 0.70], 1.0 - 0.15 * (1.0 - u))));
            for k in 0..6 {
                g.beam(Vec3::new(s * 0.13, 0.064, -0.11 + k as f32 * 0.04), Vec3::new(0.075, 0.002, 0.004), [0.25, 0.20, 0.18]);
            }
        }
        g.kind = None;
    });
    let sc = desk + Vec3::new(-0.05, 0.03, -0.35);
    g.kind = Some(6);
    let brass = [0.74, 0.58, 0.26];
    g.lathe(sc, &[(0.11, 0.0), (0.1, 0.025), (0.02, 0.05), (0.014, 0.34), (0.022, 0.37), (0.0, 0.39)], 12, |_| brass);
    let (l, r) = (sc + Vec3::new(-0.2, 0.29, 0.0), sc + Vec3::new(0.2, 0.41, 0.0));
    g.tube(l, r, 0.01, 0.01, 6, brass, Some(brass));
    for p in [l, r] {
        let pan = p - Vec3::Y * 0.19;
        for a in [0.5f32, 2.6, 4.7] {
            g.tube(p, pan + Vec3::new(a.cos(), 0.0, a.sin()) * 0.075, 0.004, 0.004, 4, brass, None);
        }
        g.lathe(pan, &[(0.0, -0.025), (0.05, -0.018), (0.085, 0.004), (0.05, -0.008), (0.0, -0.015)], 12, |_| brass);
    }
    g.kind = None;
    // Жемчужина на нижней чаше: торговец так и не закончил взвешивать.
    g.blob(l - Vec3::Y * 0.175, Vec3::splat(0.028), [0.92, 0.90, 0.86], 0.0, 0);
    // Полка с рулонами ткани и кувшинами.
    let shelf = Vec3::new(0.2, DECK + 1.25, z1 - 0.2);
    g.beam(shelf, Vec3::new(1.1, 0.025, 0.16), wood(d));
    for (k, c) in [[0.62, 0.28, 0.24], [0.28, 0.46, 0.52], [0.76, 0.64, 0.34]].into_iter().enumerate() {
        let x = shelf.x - 0.85 + k as f32 * 0.2;
        g.kind = Some(2);
        g.tube(Vec3::new(x, shelf.y + 0.11, shelf.z - 0.17), Vec3::new(x, shelf.y + 0.11, shelf.z + 0.13), 0.085, 0.085, 12, c, Some(shade(c, 0.7)));
        g.kind = None;
    }
    for x in [0.35f32, 0.62, 0.9] {
        jar(g, shelf + Vec3::new(x, 0.025, 0.0), 0.26, shade([0.66, 0.40, 0.28], d.range(0.85, 1.1)));
    }
    // Погасший фонарь у входа.
    super::models::lantern(m, Vec3::new(0.0, DECK + h + 0.2, 4.3), false);
}

pub(super) fn jar(g: &mut Geo, at: Vec3, h: f32, c: Rgb) {
    g.lathe(at, &[(0.0, 0.0), (h * 0.22, 0.0), (h * 0.36, h * 0.3), (h * 0.38, h * 0.5), (h * 0.2, h * 0.8), (h * 0.17, h * 0.9), (h * 0.23, h), (h * 0.15, h * 0.98)], 14, |k| if k == 3 { shade(c, 0.7) } else { c });
}

/// Товар в трюме и на палубе: ящики, бочки, кувшины, тюки.
fn cargo(m: &mut Model, d: &mut Dice) {
    let g = &mut m.body;
    for (at, half, yaw) in [
        (Vec3::new(-1.15, HOLD, -2.6), Vec3::new(0.4, 0.33, 0.45), 0.08),
        (Vec3::new(-1.1, HOLD + 0.66, -2.7), Vec3::new(0.32, 0.26, 0.34), -0.25),
        (Vec3::new(-1.2, HOLD, -1.5), Vec3::new(0.36, 0.3, 0.4), -0.1),
        (Vec3::new(1.15, HOLD, 3.6), Vec3::new(0.42, 0.34, 0.4), 0.2),
        (Vec3::new(-1.5, DECK, -3.3), Vec3::new(0.38, 0.3, 0.42), 0.15),
        // Помост под сундуком трюма: вода его не достаёт.
        (Vec3::new(0.0, HOLD - 0.1, 5.0), Vec3::new(0.62, 0.2, 0.5), 0.0),
    ] {
        crate_box(g, d, at, half, yaw);
    }
    for (x, y, z, h) in [(-1.25f32, HOLD, 1.0f32, 0.95f32), (-1.2, HOLD, 1.9, 0.9), (1.3, HOLD, 2.7, 0.95), (1.7, DECK, -0.4, 0.95)] {
        barrel(g, d, Vec3::new(x, y, z), h);
    }
    // Бочка скатилась к правому борту и лежит.
    g.at(Transform::from_xyz(1.0, HOLD + 0.3, 0.4).with_rotation(Quat::from_rotation_y(0.3) * Quat::from_rotation_x(FRAC_PI_2)), |g| barrel(g, d, Vec3::new(0.0, -0.45, 0.0), 0.9));
    for (x, z) in [(-0.7f32, -4.3f32), (-0.3, -4.6), (0.15, -4.35), (0.35, -4.75)] {
        let c = shade([0.66, 0.40, 0.28], d.range(0.85, 1.1));
        jar(g, Vec3::new(x, HOLD, z), d.range(0.5, 0.62), c);
        g.solid(Vec3::new(x - 0.18, HOLD, z - 0.18), Vec3::new(x + 0.18, HOLD + 0.5, z + 0.18));
    }
    // Тюки ткани, перевязанные верёвкой.
    for (at, c) in [(Vec3::new(1.55, DECK + 0.24, 1.2), [0.60, 0.30, 0.26]), (Vec3::new(1.5, DECK + 0.22, 2.1), [0.34, 0.48, 0.52]), (Vec3::new(-1.65, DECK + 0.24, 1.6), [0.74, 0.64, 0.40])] {
        g.kind = Some(2);
        g.rbox_ex(at, Vec3::new(0.34, 0.24, 0.4), 0.18, |_, n| shade(c, 0.9 + 0.1 * n.y), 0.0, None);
        g.kind = None;
        g.beam(at, Vec3::new(0.35, 0.25, 0.02), ROPE);
        g.solid(at - Vec3::new(0.32, 0.24, 0.36), at + Vec3::new(0.32, 0.22, 0.36));
    }
}

/// Сломанная мачта: пенёк на палубе, упавшая часть лежит через левый борт, парус со знаком.
fn mast(g: &mut Geo, d: &mut Dice) {
    let foot = Vec3::new(0.0, 0.2, -3.9);
    let stump = Vec3::new(0.0, DECK + 1.5, -3.9);
    let c = shade(mix(WOOD, WOOD_GRAY, 0.5), 0.95);
    g.tube(foot, stump, 0.19, 0.17, 12, c, Some([0.80, 0.66, 0.46]));
    for k in 0..5 {
        let a = k as f32 * 1.3;
        let o = Vec3::new(a.cos(), 0.0, a.sin()) * 0.1;
        g.tube(stump + o - Vec3::Y * 0.1, stump + o * 1.15 + Vec3::Y * d.range(0.12, 0.42), 0.045, 0.008, 5, [0.78, 0.63, 0.43], None);
    }
    g.solid(foot - Vec3::new(0.16, 0.0, 0.16), stump + Vec3::new(0.16, 0.0, 0.16));
    // Упавшая часть опёрлась на левый борт, верхушка в воде.
    let a = Vec3::new(0.5, DECK + 1.25, -3.6);
    let b = Vec3::new(-6.4, 0.5, -1.7);
    g.tube(a, b, 0.17, 0.09, 12, c, Some([0.80, 0.66, 0.46]));
    for i in 0..14 {
        let (p, q) = (a.lerp(b, i as f32 / 14.0), a.lerp(b, (i + 1) as f32 / 14.0));
        g.solid(p.min(q) - Vec3::splat(0.07), p.max(q) + Vec3::splat(0.07));
    }
    // Рей поперёк и парус: свисает с него на борт, низ рваный.
    let m0 = a.lerp(b, 0.42);
    let yard = Vec3::new(0.26, 0.0, 0.96).normalize();
    let (y0, y1) = (m0 - yard * 1.9 + Vec3::Y * 0.12, m0 + yard * 2.1 + Vec3::Y * 0.12);
    g.tube(y0, y1, 0.07, 0.06, 8, shade(c, 0.9), Some(WOOD));
    g.kind = Some(2);
    let cloth = |u: f32, v: f32| {
        let p = y0.lerp(y1, u);
        // Наружу за борт и вниз, складками.
        let drop = v * (1.35 + 0.35 * (u * 9.0).sin().max(-0.4));
        let out = 0.25 + 0.55 * (v * 2.0).min(1.0);
        p + Vec3::new(-out * v, -0.06 - drop + 0.12 * (v * PI).sin(), 0.1 * (u * 11.0).sin() * v)
    };
    g.surface(21, 11, false, |u, v| {
        // Знак народа: незамкнутое кольцо посреди паруса.
        let q = Vec2::new((u - 0.5) * 4.0, (v - 0.48) * 1.5);
        let ring = (q.length() - 0.45).abs() < 0.12 && q.to_angle().abs() > 0.5;
        (cloth(u, v), if ring { [0.20, 0.50, 0.50] } else { shade(CANVAS, 1.0 - 0.25 * v) })
    });
    g.kind = None;
    // Оборванные ванты.
    for s in [-1.0f32, 1.0] {
        let rail = Vec3::new(s * width(-3.0, RAIL), RAIL + 0.1, -3.0);
        let pts: Vec<Vec3> = (0..=8).map(|i| {
            let t = i as f32 / 8.0;
            stump.lerp(rail, t) - Vec3::Y * (t * PI).sin() * 0.35
        }).collect();
        g.rope(&pts, 0.018, ROPE);
    }
}

/// Вокруг лодки: сходня, следы команды — ящик и бочка на берегу, вещи открываются и ломаются.
fn shore(m: &mut Model, d: &mut Dice) {
    use super::models::{PropKind, PropSpec};
    // Доска-сходня к пробоине.
    let c = wood(d);
    m.body.beam_to(Vec3::new(4.3, 0.05, -2.2), Vec3::new(2.45, 0.28, -2.45), 0.6, 0.06, c);
    m.props.push(PropSpec::new(PropKind::Barrel, Vec3::new(3.3, 0.0, -0.6), 0.0, Vec3::new(0.0, 0.95, 0.0)));
    m.props.push(PropSpec::new(PropKind::Crate, Vec3::new(3.6, 0.0, -4.3), 0.5, Vec3::new(0.4, 0.32, 0.36)));
    m.props.push(PropSpec::new(PropKind::Crate, Vec3::new(-3.3, 0.0, 2.6), -0.3, Vec3::new(0.36, 0.3, 0.36)));
    // Кувшин выпал из пробоины и лежит в песке.
    m.body.at(Transform::from_xyz(3.2, 0.12, -3.0).with_rotation(Quat::from_rotation_y(0.8) * Quat::from_rotation_x(1.4)), |g| jar(g, Vec3::ZERO, 0.55, [0.62, 0.38, 0.27]));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::structures::{collide as boxes, models, sites::Kind};

    /// По лестнице трюма проходят в обе стороны (правка 2026-12-20: спуститься было нельзя).
    #[test]
    fn hold_stairs_work_both_ways() {
        let site = Site { id: 9400, kind: Kind::Boat, pos: Vec2::ZERO, turn: 0, level: 0.0, span: 0.0, seed: 0x9A7C };
        let up = Vec3::Y * 400.0;
        boxes::register(9400, models::build(&site).body.solids.iter().map(|(a, b)| (*a + up, *b + up)).collect());
        let walk = |from: Vec3, to: f32| {
            let mut p = from + up;
            let (mut vy, mut on) = (0.0f32, true);
            for _ in 0..600 {
                let dt = 1.0 / 60.0;
                vy -= 25.0 * dt;
                let v = (to - p.z).clamp(-0.06, 0.06);
                let m = boxes::step(p, p + Vec3::new(0.0, vy * dt, v), 0.3, 1.75, on);
                let g = m.floor.unwrap_or(f32::MIN);
                p = m.pos;
                on = p.y <= g || (on && p.y - g < 0.4);
                if on {
                    p.y = g;
                    vy = 0.0;
                }
            }
            p - up
        };
        let tilt = lean();
        let low = walk(tilt.transform_point(Vec3::new(0.0, DECK + 0.2, 2.9)), -1.6);
        let high = walk(tilt.transform_point(Vec3::new(0.0, HOLD + 0.2, -1.6)), 2.9);
        boxes::register(9400, vec![(Vec3::splat(-1e6), Vec3::splat(-1e6 + 0.1))]);
        assert!(low.z < -1.4 && low.y < 1.0, "вниз: {low}");
        assert!(high.z > 2.7 && high.y > 2.3, "вверх: {high}");
    }
}
