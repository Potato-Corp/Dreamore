//! Изба (переделка 2026-12-10, docs/FIXES_2026-12-10.md, этап «картинки»): просторный сруб
//! 8,4 × 6,6 м, цоколь и труба — кладка из тёсаных камней (не гладкие «облизанные» шары),
//! камин внутри у той же стены, что труба (`hearth`: арка, полка, живой огонь; топка уходит в основание трубы), окна со стеклом
//! Velora Center (`Model::glass`), пол заходит под нижний венец (без просветов), крыльцо на
//! сплошном настиле с юбкой и каменными ступенями, настоящая дверь (`Model::doors`).
//! Вариант 2 — зеркально, 3 — дыра в крыше, холодный камин, разгром.

use super::geo::{Dice, Geo, Rgb, mix, shade};
use super::models::palette::*;
use super::models::{Model, lantern, plank, wood};
use super::sites::Site;
use crate::inventory::Item;
use bevy::prelude::*;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

/// Полуразмеры сруба (по осям брёвен), высота пола.
pub const HX: f32 = 4.2;
pub const HZ: f32 = 3.3;
const FL: f32 = 0.5;
/// Радиус бревна и шаг рядов.
const R: f32 = 0.17;
const ROW_H: f32 = 0.31;
const ROWS: usize = 10;
/// Низ первого венца утоплен в пол (раньше бревно касалось пола линией — просвет).
const SINK: f32 = R * 0.7;
/// Дверной проём: полуширина и высота.
pub const DOOR_HALF: f32 = 0.55;
pub const DOOR_H: f32 = 2.05;

/// Узоры шейдера построек только для избы (правки 2026-12-10, п. 5.6: «брёвна и камни»):
/// 9 — кора бревна (продольные трещины, полосы коры, сучки), 10 — тёсаный камень (следы тёски).
const BARK: u8 = 9;
const HEWN: u8 = 10;

/// Бревно избы с узором коры.
fn blog(g: &mut Geo, a: Vec3, b: Vec3, r: f32, c: Rgb) {
    let old = g.kind.replace(BARK);
    g.log(a, b, r, c);
    g.kind = old;
}

/// Тёсаный камень: светлее/темнее, тёплый или холодный (всё ещё «камень» для шейдера).
fn cut_stone(d: &mut Dice) -> Rgb {
    shade(mix([0.72, 0.68, 0.61], [0.60, 0.57, 0.52], d.next()), d.range(0.9, 1.06))
}

/// Камень с гранями: прямоугольный, рёбра чуть скруглены, грани разной яркости
/// (верх светлее, бока по сторонам по-разному) — видна форма, а не мыльный шар.
fn block(g: &mut Geo, c: Vec3, half: Vec3, col: Rgb) {
    let old = g.kind.replace(HEWN);
    g.rbox_ex(c, half, half.min_element().min(0.035), move |_, n| shade(col, 0.86 + 0.12 * n.y.max(0.0) + 0.05 * n.x - 0.03 * n.z), 0.0, None);
    g.kind = old;
}

/// Кладка на грани: от точки `a` (на плоскости грани, внизу) вдоль `dir` (±X или ±Z) на `len`,
/// по высоте `y0..y1`, грань смотрит по `out`. Камни разной длины, ряды вразбежку,
/// каждый чуть выступает по-своему; между ними тёмный шов (раствор позади).
#[allow(clippy::too_many_arguments)]
fn ashlar(g: &mut Geo, d: &mut Dice, a: Vec3, dir: Vec3, len: f32, y0: f32, y1: f32, out: Vec3, depth: f32) {
    let mut y = y0;
    let mut row = 0;
    while y < y1 - 0.04 {
        let mut ch = d.range(0.19, 0.27);
        if y1 - (y + ch) < 0.1 {
            ch = y1 - y;
        }
        let mut s = if row % 2 == 1 { -d.range(0.12, 0.22) } else { 0.0 };
        while s < len - 0.02 {
            let l = d.range(0.28, 0.52);
            let s0 = s.max(0.0);
            let mut s1 = (s + l).min(len);
            if len - s1 < 0.12 {
                s1 = len;
            }
            let poke = d.range(0.0, 0.025);
            let ho = (depth + 0.02 + poke) * 0.5;
            let hl = (s1 - s0) * 0.5 - 0.012;
            let hy = ch * 0.5 - 0.012;
            let c = a + dir * ((s0 + s1) * 0.5) + Vec3::Y * (y + ch * 0.5 + d.range(-0.006, 0.006)) + out * (0.02 + poke - ho);
            let half = Vec3::new(dir.x.abs() * hl + out.x.abs() * ho, hy, dir.z.abs() * hl + out.z.abs() * ho);
            block(g, c, half, cut_stone(d));
            s = s1;
        }
        y += ch;
        row += 1;
    }
}

/// Коробка в осях избы, отражённая по x для зеркального варианта.
fn mbox(mx: f32, lo: Vec3, hi: Vec3) -> (Vec3, Vec3) {
    let (a, b) = (Vec3::new(lo.x * mx, lo.y, lo.z), Vec3::new(hi.x * mx, hi.y, hi.z));
    (a.min(b), a.max(b))
}

/// Тёмный раствор/сажа: заполняет кладку изнутри, чтобы в швах не было просветов.
const MORTAR: Rgb = [0.26, 0.25, 0.23];
const SOOT: Rgb = [0.13, 0.12, 0.11];

fn fill(g: &mut Geo, mx: f32, lo: Vec3, hi: Vec3, c: Rgb) {
    let (a, b) = mbox(mx, lo, hi);
    g.rbox_ex((a + b) * 0.5, (b - a) * 0.5, 0.01, |_, _| c, 0.0, None);
}

/// Насколько камин выступает от стены в комнату, полуширина портала, радиус арки топки.
const HEARTH_D: f32 = 0.44;
const HEARTH_W: f32 = 1.05;
const ARCH_R: f32 = 0.5;

/// Камин изнутри (переделан 2026-12-19): каменный выступ с арочной топкой, дубовая полка на
/// камнях-консолях, над ней грудь трубы до конька, приподнятый под, кованая решётка с поленьями,
/// живой огонь (`Model::fires`), поленница сбоку. У разгромленной избы холодный, с выпавшими камнями.
fn hearth(m: &mut Model, d: &mut Dice, mx: f32, fl: f32, wall_top: f32, ruined: bool) {
    let wall = HX - R;
    let front = wall - HEARTH_D;
    let x = |v: f32| v * mx;
    let room = Vec3::new(-mx, 0.0, 0.0);
    // Центр арки и верх портала (под полкой).
    let (cy, top) = (fl + 0.46, fl + 1.22);
    let g = &mut m.body;

    // Раствор внутри: бока, верх; сама топка — сажа.
    for s in [-1.0f32, 1.0] {
        let (z0, z1) = if s < 0.0 { (-HEARTH_W + 0.05, -ARCH_R - 0.03) } else { (ARCH_R + 0.03, HEARTH_W - 0.05) };
        fill(g, mx, Vec3::new(front + 0.05, fl, z0), Vec3::new(wall + 0.1, top, z1), MORTAR);
        let (z0, z1) = if s < 0.0 { (-ARCH_R - 0.05, -ARCH_R) } else { (ARCH_R, ARCH_R + 0.05) };
        fill(g, mx, Vec3::new(front + 0.06, fl, z0), Vec3::new(wall + 0.2, top - 0.1, z1), SOOT);
    }
    fill(g, mx, Vec3::new(front + 0.07, cy + ARCH_R + 0.02, -HEARTH_W + 0.06), Vec3::new(wall + 0.1, top, HEARTH_W - 0.06), SOOT);

    // Стойки портала: лицо и боковые грани.
    for z0 in [-HEARTH_W, ARCH_R] {
        ashlar(g, d, Vec3::new(x(front), 0.0, z0), Vec3::Z, HEARTH_W - ARCH_R, fl, cy, room, 0.2);
    }
    for s in [-1.0f32, 1.0] {
        ashlar(g, d, Vec3::new(x(front), 0.0, s * HEARTH_W), Vec3::new(mx, 0.0, 0.0), HEARTH_D, fl, top, Vec3::Z * s, 0.2);
    }
    // Клинчатая арка: девять камней веером, замковый крупнее.
    let n = 9;
    for k in 0..n {
        let a = (k as f32 + 0.5) / n as f32 * PI;
        let key = k == n / 2;
        let (len, out) = if key { (0.15, 0.05) } else { (0.115, d.range(0.0, 0.02)) };
        let half_w = (ARCH_R + 0.11) * PI / n as f32 * 0.5 - 0.012;
        let r = ARCH_R + len;
        let c = cut_stone(d);
        let at = Vec3::new(x(front + 0.08 - out), cy + a.sin() * r, a.cos() * r);
        // Длинная сторона — от центра арки.
        g.at(Transform::from_translation(at).with_rotation(Quat::from_rotation_x(FRAC_PI_2 - a)), |g| block(g, Vec3::ZERO, Vec3::new(0.12, len, half_w), c));
    }
    // Плечи арки: ряды камней от её края до угла.
    let ro = ARCH_R + 0.23;
    let rows = 4;
    let h = (top - cy) / rows as f32;
    for r in 0..rows {
        let y = cy + (r as f32 + 0.5) * h;
        // По нижнему краю ряда арка шире всего: камень не лезет на клинья.
        let dy = y - h * 0.5 - cy;
        let edge = if dy < ro { (ro * ro - dy * dy).sqrt() } else { 0.0 };
        for s in [-1.0f32, 1.0] {
            let w = HEARTH_W - edge;
            if w < 0.08 {
                continue;
            }
            let parts = (w / 0.36).ceil().max(1.0);
            for j in 0..parts as usize {
                let z = edge + w * (j as f32 + 0.5) / parts;
                block(g, Vec3::new(x(front + 0.09 - d.range(0.0, 0.02)), y, s * z), Vec3::new(0.1, h * 0.5 - 0.01, w / parts * 0.5 - 0.01), cut_stone(d));
            }
        }
    }

    // Полка: дубовый брус на двух консолях.
    for s in [-0.82f32, 0.82] {
        block(g, Vec3::new(x(front - 0.08), top - 0.1, s), Vec3::new(0.1, 0.1, 0.11), cut_stone(d));
    }
    let shelf = top + 0.07;
    let old = g.kind.replace(BARK);
    g.rbox_ex(Vec3::new(x(front + 0.1), shelf, 0.0), Vec3::new(0.34, 0.075, HEARTH_W + 0.14), 0.03, |_, n| shade(WOOD_DARK, 1.0 + 0.16 * n.y.max(0.0)), 0.0, None);
    g.kind = old;

    // Грудь трубы над полкой, уже портала; у разгромленной обвалилась до половины.
    let (bx, bz) = (wall - 0.27, 0.68);
    let cap = if ruined { wall_top - 0.9 } else { wall_top + 1.0 };
    let y0 = shelf + 0.07;
    fill(g, mx, Vec3::new(bx + 0.05, y0, -bz + 0.05), Vec3::new(wall + 0.1, cap - 0.03, bz - 0.05), MORTAR);
    ashlar(g, d, Vec3::new(x(bx), 0.0, -bz), Vec3::Z, 2.0 * bz, y0, cap, room, 0.2);
    for s in [-1.0f32, 1.0] {
        ashlar(g, d, Vec3::new(x(bx), 0.0, s * bz), Vec3::new(mx, 0.0, 0.0), wall - bx, y0, cap, Vec3::Z * s, 0.2);
    }
    if !ruined {
        block(g, Vec3::new(x((bx + wall) * 0.5 - 0.02), cap + 0.05, 0.0), Vec3::new((wall - bx) * 0.5 + 0.06, 0.06, bz + 0.05), cut_stone(d));
    }

    // Приподнятый под перед топкой из трёх плит и сама топка: зола, решётка.
    let lip = front - 0.42;
    for (k, w) in [(-1.0f32, 0.37), (0.0, 0.40), (1.0, 0.37)] {
        block(g, Vec3::new(x((lip + front) * 0.5 + 0.02), fl + 0.035, k * 0.78), Vec3::new((front - lip) * 0.5 + 0.02, 0.045, w), cut_stone(d));
    }
    fill(g, mx, Vec3::new(front - 0.01, fl - 0.04, -ARCH_R - 0.02), Vec3::new(HX + 0.8, fl + 0.07, ARCH_R + 0.02), shade(STONE, 0.45));
    let fire = Vec3::new(x(wall + 0.06), fl + 0.07, 0.0);
    g.blob(fire + Vec3::Y * 0.005, Vec3::new(0.3, 0.035, 0.34), [0.34, 0.33, 0.32], 0.3, 5);
    let iron = [0.17, 0.17, 0.19];
    for s in [-0.24f32, 0.24] {
        // Козлы: стойка с шаром спереди и лежень вглубь.
        let f = Vec3::new(x(front + 0.14), fl + 0.07, s);
        g.tube(f, f + Vec3::Y * 0.3, 0.018, 0.018, 8, iron, Some(iron));
        g.blob(f + Vec3::Y * 0.32, Vec3::splat(0.035), iron, 0.0, 1);
        g.tube(f + Vec3::Y * 0.1, f + Vec3::new(x(0.5), 0.1, 0.0), 0.015, 0.015, 8, iron, Some(iron));
    }
    let bark = if ruined { SOOT } else { [0.24, 0.16, 0.10] };
    for (dx, y, r, tilt) in [(-0.09f32, 0.17, 0.065, 0.04f32), (0.09, 0.17, 0.06, -0.05), (0.0, 0.275, 0.055, 0.12)] {
        let c = fire + Vec3::new(x(dx), y, 0.0);
        blog(g, c + Vec3::new(x(tilt), 0.0, -0.36), c + Vec3::new(x(-tilt), 0.0, 0.36), r, bark);
    }

    // На полке: кувшин, книги, подсвечник.
    let on = Vec3::new(x(front - 0.02), shelf + 0.075, 0.0);
    if !ruined {
        g.lathe(on + Vec3::Z * -0.8, &[(0.0, 0.0), (0.07, 0.0), (0.1, 0.08), (0.09, 0.17), (0.045, 0.23), (0.06, 0.27), (0.0, 0.27)], 14, |_| [0.56, 0.32, 0.20]);
        for (k, c) in [[0.46, 0.16, 0.14], [0.18, 0.28, 0.40], [0.26, 0.36, 0.20]].into_iter().enumerate() {
            let h = [0.12, 0.10, 0.135][k];
            g.rbox_ex(on + Vec3::new(0.0, h, 0.5 + k as f32 * 0.062), Vec3::new(0.085, h, 0.027), 0.008, move |_, _| c, 0.0, None);
        }
        let z = Vec3::Z * 0.9;
        g.lathe(on + z, &[(0.0, 0.0), (0.06, 0.0), (0.06, 0.015), (0.018, 0.03), (0.018, 0.09), (0.035, 0.1), (0.0, 0.1)], 12, |_| [0.62, 0.48, 0.22]);
        g.lathe(on + z + Vec3::Y * 0.1, &[(0.0, 0.0), (0.02, 0.0), (0.02, 0.13), (0.0, 0.135)], 10, |_| [0.92, 0.88, 0.76]);
        // Поленница между камином и задней стеной.
        for (row, count) in [(0, 3), (1, 2), (2, 1)] {
            for k in 0..count {
                let r = 0.075;
                let z = HEARTH_W + 0.22 + (k as f32 + row as f32 * 0.5) * r * 2.05;
                let p = Vec3::new(x(wall - 0.3), fl + r + row as f32 * r * 1.75, z);
                blog(g, p - Vec3::X * 0.24, p + Vec3::X * 0.24, r, wood(d));
            }
        }
        for j in 0..9u32 {
            let off = Vec3::new(d.range(-0.16, 0.16), d.range(0.045, 0.09), d.range(-0.24, 0.24));
            m.glow.blob(fire + off, Vec3::new(0.05, 0.03, 0.05), if j % 3 == 0 { [1.0, 0.62, 0.2] } else { [1.0, 0.36, 0.08] }, 0.25, j);
        }
        m.glow.blob(on + z + Vec3::Y * 0.265, Vec3::new(0.012, 0.03, 0.012), [1.0, 0.8, 0.4], 0.0, 3);
        for (z, s) in [(-0.19f32, 1.05f32), (0.02, 1.45), (0.2, 0.95)] {
            m.fires.push((fire + Vec3::new(x(-0.04), 0.2, z), s));
        }
        m.lights.push((Vec3::new(x(front - 0.25), fl + 0.6, 0.0), Color::srgb(1.0, 0.55, 0.25), 0.8));
    } else {
        // Выпавшие камни на полу перед камином.
        for (px, pz, a) in [(0.75f32, -0.5f32, 0.4f32), (0.95, 0.15, 1.1), (0.6, 0.7, 0.2), (1.2, -0.15, 0.8)] {
            let c = cut_stone(d);
            let half = Vec3::new(d.range(0.1, 0.16), 0.09, d.range(0.12, 0.2));
            g.at(Transform::from_xyz(x(front - px), fl + 0.085, pz).with_rotation(Quat::from_rotation_y(a)), |g| block(g, Vec3::ZERO, half, c));
        }
    }

    // Столкновения: портал с топкой (в огонь не войти), грудь трубы, порог пода.
    let g = &mut m.body;
    for (lo, hi) in [
        (Vec3::new(front, fl, -HEARTH_W), Vec3::new(wall, shelf + 0.08, HEARTH_W)),
        (Vec3::new(bx, shelf, -bz), Vec3::new(wall, cap, bz)),
        (Vec3::new(lip, fl, -HEARTH_W - 0.1), Vec3::new(front, fl + 0.08, HEARTH_W + 0.1)),
    ] {
        let (lo, hi) = mbox(mx, lo, hi);
        g.solid(lo, hi);
    }
}

pub fn build(m: &mut Model, d: &mut Dice, site: &Site) {
    let v = site.variant();
    let mx = if v == 2 { -1.0 } else { 1.0 };
    let ruined = v == 3;
    let (hx, hz, fl) = (HX, HZ, FL);
    let row_y = |row: usize| fl + SINK + row as f32 * ROW_H;
    let wall_top = row_y(ROWS - 1) + R;
    let ridge = wall_top + 1.9;

    // ---------- Цоколь: два ряда тёсаных камней по периметру ----------
    {
        let g = &mut m.body;
        let (ex, ez) = (hx + 0.2, hz + 0.2);
        // Стороны: (начало, направление, длина, наружу).
        let sides = [
            (Vec3::new(-ex, 0.0, -ez), Vec3::X, 2.0 * ex, Vec3::NEG_Z),
            (Vec3::new(-ex, 0.0, ez), Vec3::X, 2.0 * ex, Vec3::Z),
            (Vec3::new(-ex, 0.0, -ez), Vec3::Z, 2.0 * ez, Vec3::NEG_X),
            (Vec3::new(ex, 0.0, -ez), Vec3::Z, 2.0 * ez, Vec3::X),
        ];
        for (a, dir, len, out) in sides {
            // `a` на y = 0: высоту рядов задают y0..y1 (раньше камни опускались ещё на 0,35 м и уходили в землю).
            ashlar(g, d, a, dir, len, -0.35, fl - SINK * 0.4, out, 0.34);
        }
        // Раствор внутри цоколя (видно в швах) и под полом.
        g.rbox_ex(Vec3::new(0.0, (fl - 0.4) * 0.5 - 0.2, 0.0), Vec3::new(ex - 0.05, (fl + 0.4) * 0.5 - 0.02, ez - 0.05), 0.01, |_, _| MORTAR, 0.0, None);
        g.solid(Vec3::new(-ex - 0.05, -0.6, -ez - 0.05), Vec3::new(ex + 0.05, fl, ez + 0.05));
    }

    // ---------- Пол: доски до осей стен (под нижним венцом), лаги ----------
    {
        let g = &mut m.body;
        let n = 28;
        let w = 2.0 * (hx + 0.05) / n as f32;
        for i in 0..n {
            let x = -(hx + 0.05) + (i as f32 + 0.5) * w;
            let c = shade(mix(WOOD, WOOD_GRAY, d.range(0.0, 0.35)), d.range(0.86, 1.0));
            plank(g, Vec3::new(x, fl, 0.0), Vec2::new(w * 0.5 + 0.004, hz + 0.05), c);
        }
    }

    // ---------- Крыльцо: настил с юбкой до земли, ступени, столбы, навес ----------
    let porch_z = -hz - 1.75;
    {
        let g = &mut m.body;
        let pw = 2.0;
        let nb = 14;
        for i in 0..nb {
            let x = -pw + (i as f32 + 0.5) * (2.0 * pw / nb as f32);
            plank(g, Vec3::new(x, fl, (-hz - 0.15 + porch_z) * 0.5), Vec2::new(pw / nb as f32 + 0.004, (porch_z + hz + 0.15).abs() * 0.5), shade(wood(d), 0.95));
        }
        // Юбка: вертикальные доски по трём сторонам настила, от земли до настила.
        let skirt = |g: &mut Geo, a: Vec3, b: Vec3, n: usize, c: Rgb| {
            for i in 0..n {
                let (t0, t1) = (i as f32 / n as f32, (i + 1) as f32 / n as f32);
                let (p0, p1) = (a.lerp(b, t0), a.lerp(b, t1));
                let cc = shade(c, 0.9 + 0.1 * (i % 3) as f32 / 2.0);
                g.surface(2, 2, false, |u, vv| (p0.lerp(p1, u) + Vec3::Y * (-0.3 + (fl + 0.3) * vv), cc));
            }
        };
        let sk = shade(mix(WOOD_DARK, WOOD, 0.4), 1.0);
        skirt(g, Vec3::new(pw, 0.0, porch_z), Vec3::new(-pw, 0.0, porch_z), 14, sk);
        skirt(g, Vec3::new(-pw, 0.0, porch_z), Vec3::new(-pw, 0.0, -hz - 0.15), 6, sk);
        skirt(g, Vec3::new(pw, 0.0, -hz - 0.15), Vec3::new(pw, 0.0, porch_z), 6, sk);
        // Кромка настила — плоский брус по краю (закрывает торцы досок).
        g.rbox_ex(Vec3::new(0.0, fl - 0.05, porch_z), Vec3::new(pw + 0.03, 0.06, 0.04), 0.015, |_, _| WOOD_DARK, 0.0, None);
        g.solid(Vec3::new(-pw, -0.6, porch_z), Vec3::new(pw, fl, -hz - 0.15));
        // Две каменные ступени по центру.
        for (k, h) in [(0usize, fl * 0.34), (1, fl * 0.67)] {
            let z = porch_z - 0.32 * (2 - k) as f32 + 0.16;
            let c = cut_stone(d);
            block(g, Vec3::new(0.0, (h - 0.3) * 0.5, z), Vec3::new(0.85, (h + 0.3) * 0.5, 0.17), c);
            g.solid(Vec3::new(-0.85, -0.3, z - 0.17), Vec3::new(0.85, h, z + 0.17));
        }
        // Столбы на настиле и балка навеса.
        let post_z = porch_z + 0.2;
        let post_top = fl + 2.42;
        for x in [-pw + 0.2, pw - 0.2] {
            blog(g, Vec3::new(x, fl - 0.02, post_z), Vec3::new(x, post_top, post_z), 0.09, wood(d));
            g.solid(Vec3::new(x - 0.1, fl, post_z - 0.1), Vec3::new(x + 0.1, post_top, post_z + 0.1));
        }
        blog(g, Vec3::new(-pw - 0.15, post_top + 0.04, post_z), Vec3::new(pw + 0.15, post_top + 0.04, post_z), 0.1, WOOD_DARK);
        // Навес: от-под свеса крыши до балки и чуть дальше, ряды дранки.
        let (z0, y0) = (-hz - 0.55, wall_top - 0.32);
        let (z1, y1) = (porch_z - 0.3, post_top + 0.02);
        for i in 0..4 {
            let (t0, t1) = (i as f32 / 4.0, (i + 1) as f32 / 4.0 + 0.03);
            let c = shade(mix(WOOD_DARK, WOOD_GRAY, 0.3 + 0.15 * (i % 2) as f32), 1.0);
            g.surface(2, 2, false, |u, vv| {
                let t = t0 + (t1 - t0) * vv;
                (Vec3::new((u - 0.5) * 2.0 * (pw + 0.3), y0 + (y1 - y0) * t + 0.03 * vv, z0 + (z1 - z0) * t), c)
            });
        }
    }

    // ---------- Стены из брёвен ----------
    let bed_wall = if mx > 0.0 { 2 } else { 3 };
    let fire_wall = 5 - bed_wall;
    // Проёмы: (стена, от, до, низ, верх от пола). Стены: 0 — перед (−z), 1 — зад, 2 — x = −hx, 3 — x = +hx.
    // Окна на стене камина — в стороне от топки (топка по середине стены, z = 0).
    let win = (1.0, 1.85);
    let holes: Vec<(usize, f32, f32, f32, f32)> = vec![
        (0, -DOOR_HALF, DOOR_HALF, 0.0, DOOR_H),
        (0, 1.9, 3.0, win.0, win.1),
        (1, -2.9, -1.8, win.0, win.1),
        (1, 1.4, 2.5, win.0, win.1),
        (bed_wall, -0.55, 0.55, win.0, win.1),
        (fire_wall, -2.6, -1.6, win.0, win.1),
        (fire_wall, -0.5, 0.5, 0.0, 0.85),
    ];
    let cut = |yy: f32, h0: f32, h1: f32| yy + R * 0.6 > h0 && yy - R * 0.6 < h1;
    let yy = |row: usize| row_y(row) - fl;
    // Где кончаются брёвна у проёма: верх целого ряда под ним и низ целого ряда над ним.
    let edge = |h0: f32, h1: f32| {
        let lo = (0..ROWS).map(yy).filter(|&y| !cut(y, h0, h1) && y < h0).fold(-R, f32::max) + R;
        let hi = (0..ROWS).map(yy).filter(|&y| !cut(y, h0, h1) && y > h1).fold(9.0f32, f32::min) - R;
        (lo, hi)
    };
    {
        let g = &mut m.body;
        for wall in 0..4 {
            let along_x = wall < 2;
            let fixed = match wall {
                0 => -hz,
                1 => hz,
                2 => -hx,
                _ => hx,
            };
            let ext = if along_x { hx + 0.32 } else { hz + 0.32 };
            for row in 0..ROWS {
                let y = row_y(row);
                let mut cuts: Vec<(f32, f32)> = holes.iter().filter(|h| h.0 == wall && cut(y - fl, h.3, h.4)).map(|h| (h.1, h.2)).collect();
                cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
                let mut from = -ext;
                let mut segs = Vec::new();
                for (a, b) in cuts {
                    segs.push((from, a));
                    from = b;
                }
                segs.push((from, ext));
                let c = wood(d);
                for (a, b) in segs {
                    if b - a < 0.1 {
                        continue;
                    }
                    let (pa, pb) = if along_x { (Vec3::new(a, y, fixed), Vec3::new(b, y, fixed)) } else { (Vec3::new(fixed, y, a), Vec3::new(fixed, y, b)) };
                    blog(g, pa, pb, R, shade(c, d.range(0.95, 1.05)));
                }
            }
            // Коробки стен (окна — сплошные, как стекло; дверь — проём).
            let top = wall_top + 0.05;
            if along_x {
                let segs: Vec<(f32, f32)> = if wall == 0 { vec![(-hx, -DOOR_HALF), (DOOR_HALF, hx)] } else { vec![(-hx, hx)] };
                for (a, b) in segs {
                    g.solid(Vec3::new(a, fl, fixed - R), Vec3::new(b, top, fixed + R));
                }
                if wall == 0 {
                    g.solid(Vec3::new(-DOOR_HALF, fl + DOOR_H + 0.05, fixed - R), Vec3::new(DOOR_HALF, top, fixed + R));
                }
            } else {
                g.solid(Vec3::new(fixed - R, fl, -hz), Vec3::new(fixed + R, top, hz));
            }
        }
    }

    // ---------- Фронтоны, стропила, кровля ----------
    let roof_y = |z: f32| ridge - (ridge - wall_top) * z.abs() / hz;
    {
        let g = &mut m.body;
        for s in [-1.0f32, 1.0] {
            let nb = 24;
            for i in 0..nb {
                let (z0, z1) = (-hz + 2.0 * hz * i as f32 / nb as f32, -hz + 2.0 * hz * (i + 1) as f32 / nb as f32);
                let c = shade(mix(WOOD, WOOD_GRAY, 0.3 + 0.3 * (i % 3) as f32 / 2.0), 0.92);
                g.surface(2, 2, false, |u, vv| {
                    let z = z0 + (z1 - z0) * u;
                    let y = (wall_top - R) + (roof_y(z) + 0.05 - (wall_top - R)) * vv;
                    (Vec3::new(s * (hx - 0.02), y, z), c)
                });
                g.surface(2, 2, true, |u, vv| {
                    let z = z0 + (z1 - z0) * u;
                    let y = (wall_top - R) + (roof_y(z) + 0.05 - (wall_top - R)) * vv;
                    (Vec3::new(s * (hx - 0.06), y, z), shade(c, 0.85))
                });
            }
        }
        blog(g, Vec3::new(-hx - 0.5, ridge, 0.0), Vec3::new(hx + 0.5, ridge, 0.0), 0.14, WOOD_DARK);
        for x in [-hx, -hx * 0.5, 0.0, hx * 0.5, hx] {
            for s in [-1.0f32, 1.0] {
                blog(g, Vec3::new(x, ridge - 0.12, 0.0), Vec3::new(x, wall_top - 0.42, s * (hz + 0.6)), 0.07, WOOD_DARK);
            }
        }
        // Поперечные балки на высоте верха стен (под ними свободно).
        for x in [-hx * 0.5, hx * 0.5] {
            blog(g, Vec3::new(x, wall_top - 0.05, -hz), Vec3::new(x, wall_top - 0.05, hz), 0.1, WOOD_DARK);
        }
        let eave_z = hz + 0.65;
        let eave_y = roof_y(eave_z);
        let roof_rows = 10;
        // Кровля твёрдая: ступени по скату (ниже шага), изнутри держат голову, снаружи по ним ходят.
        // У заброшенной избы дыра в скате остаётся дырой.
        const STEPS: usize = 20;
        let y_at = |t: f32| ridge - (ridge - eave_y) * t;
        for s in [-1.0f32, 1.0] {
            for k in 0..STEPS {
                let (t0, t1) = (k as f32 / STEPS as f32, (k + 1) as f32 / STEPS as f32);
                let (za, zb) = (s * eave_z * t0, s * eave_z * t1);
                let hole = ruined && s > 0.0 && (8..12).contains(&k);
                let spans: &[(f32, f32)] = if hole { &[(-hx - 0.5, 0.4), (1.8, hx + 0.5)] } else { &[(-hx - 0.5, hx + 0.5)] };
                for &(x0, x1) in spans {
                    g.solid(Vec3::new(x0, y_at(t1) - 0.06, za.min(zb)), Vec3::new(x1, y_at(t0) + 0.03, za.max(zb)));
                }
                // Фронтоны: треугольные стены под скатом.
                if y_at(t1) > wall_top {
                    for x in [-hx, hx] {
                        g.solid(Vec3::new(x - 0.1, wall_top, za.min(zb)), Vec3::new(x + 0.1, y_at(t1), za.max(zb)));
                    }
                }
            }
        }
        for s in [-1.0f32, 1.0] {
            for row in 0..roof_rows {
                let (t0, t1) = (row as f32 / roof_rows as f32, (row + 1) as f32 / roof_rows as f32 + 0.04);
                let c = shade(mix(WOOD_DARK, WOOD_GRAY, 0.25 + 0.25 * ((row * 7 + (s > 0.0) as usize) % 3) as f32 / 2.0), 0.95);
                let hole = ruined && s > 0.0 && (4..=5).contains(&row);
                let spans: Vec<(f32, f32)> = if hole { vec![(-hx - 0.5, 0.4), (1.8, hx + 0.5)] } else { vec![(-hx - 0.5, hx + 0.5)] };
                for (x0, x1) in spans {
                    let surf = |u: f32, vv: f32| {
                        let t = t0 + (t1 - t0) * vv;
                        (Vec3::new(x0 + (x1 - x0) * u, ridge - (ridge - eave_y) * t + 0.04 * vv, s * eave_z * t), c)
                    };
                    g.surface(2, 2, false, surf);
                    // Изнутри — потолок из тех же досок (снизу кровля не прозрачная).
                    g.surface(2, 2, true, |u, vv| {
                        let (p, c) = surf(u, vv);
                        (p - Vec3::Y * 0.03, shade(c, 0.8))
                    });
                }
            }
            blog(g, Vec3::new(-hx - 0.5, eave_y - 0.03, s * eave_z), Vec3::new(hx + 0.5, eave_y - 0.03, s * eave_z), 0.06, WOOD_DARK);
        }
    }

    // ---------- Дверь: коробка и настоящее полотно (открывается на E) ----------
    {
        let g = &mut m.body;
        for x in [-DOOR_HALF - 0.05, DOOR_HALF + 0.05] {
            blog(g, Vec3::new(x, fl - 0.02, -hz), Vec3::new(x, fl + DOOR_H + 0.08, -hz), 0.08, WOOD_DARK);
        }
        blog(g, Vec3::new(-DOOR_HALF - 0.15, fl + DOOR_H + 0.1, -hz), Vec3::new(DOOR_HALF + 0.15, fl + DOOR_H + 0.1, -hz), 0.09, WOOD_DARK);
        // Порог.
        g.rbox_ex(Vec3::new(0.0, fl + 0.01, -hz), Vec3::new(DOOR_HALF + 0.05, 0.025, R), 0.012, |_, _| WOOD_DARK, 0.0, None);
        // Петли слева (снаружи), полотно вдоль +x, открывается внутрь.
        m.doors.push((Vec3::new(-DOOR_HALF + 0.02, fl + 0.02, -hz + 0.02), 0.0, Vec2::new(2.0 * DOOR_HALF - 0.04, DOOR_H - 0.04)));
    }

    // ---------- Окна: рамы и стекло Velora Center ----------
    m.glass.kind = Some(0);
    for &(wall, a, b, h0, h1) in holes.iter().filter(|h| h.3 > 0.5) {
        let (lo, hi) = edge(h0, h1);
        let (y0, y1) = (fl + lo + 0.02, fl + hi - 0.02);
        let at = |t: f32, y: f32| match wall {
            0 => Vec3::new(t, y, -hz),
            1 => Vec3::new(t, y, hz),
            2 => Vec3::new(-hx, y, t),
            _ => Vec3::new(hx, y, t),
        };
        let g = &mut m.body;
        let c = WOOD_DARK;
        blog(g, at(a - 0.06, y0), at(b + 0.06, y0), 0.055, c);
        blog(g, at(a - 0.06, y1), at(b + 0.06, y1), 0.055, c);
        blog(g, at(a, y0), at(a, y1), 0.055, c);
        blog(g, at(b, y0), at(b, y1), 0.055, c);
        blog(g, at((a + b) * 0.5, y0), at((a + b) * 0.5, y1), 0.025, c);
        blog(g, at(a, (y0 + y1) * 0.5), at(b, (y0 + y1) * 0.5), 0.025, c);
        let tint = if ruined { [0.36, 0.42, 0.44] } else { [0.62, 0.80, 0.86] };
        let from = m.glass.verts();
        m.glass.surface(2, 2, false, |u, vv| (at(a + (b - a) * u, y0 + (y1 - y0) * vv), tint));
        m.glass.surface(2, 2, true, |u, vv| (at(a + (b - a) * u, y0 + (y1 - y0) * vv), tint));
        let side = if wall < 2 { Vec3::X } else { Vec3::Z };
        m.glass.plane_uv(from, at((a + b) * 0.5, (y0 + y1) * 0.5), side, Vec3::Y);
    }

    // ---------- Труба и камин (одна стена: топка уходит в основание трубы) ----------
    let fx = hx; // стена камина в осях до отражения (+x), всё ниже умножается на mx
    let top = ridge + 0.85;
    let (bx0, bx1, bz) = (fx + R, fx + 1.15, 0.8);
    let (sx0, sx1, sz) = (fx + R, fx + 1.0, 0.5);
    let shoulder = fl + 1.75;
    let fire_top = fl + edge(0.0, 0.85).1;
    {
        let g = &mut m.body;
        let ox = Vec3::new(mx, 0.0, 0.0);
        // Основание: наружная грань и две боковые.
        ashlar(g, d, Vec3::new(bx1 * mx, 0.0, -bz), Vec3::Z, 2.0 * bz, -0.3, shoulder, ox, 0.3);
        ashlar(g, d, Vec3::new(bx0.min(bx1) * mx, 0.0, -bz), Vec3::new(mx, 0.0, 0.0), bx1 - bx0, -0.3, shoulder, Vec3::NEG_Z, 0.3);
        ashlar(g, d, Vec3::new(bx0 * mx, 0.0, bz), Vec3::new(mx, 0.0, 0.0), bx1 - bx0, -0.3, shoulder, Vec3::Z, 0.3);
        // Плечо: плита-отлив поверх основания.
        let c = cut_stone(d);
        block(g, Vec3::new((bx0 + bx1) * 0.5 * mx, shoulder + 0.06, 0.0), Vec3::new((bx1 - bx0) * 0.5 + 0.04, 0.07, bz + 0.04), c);
        // Ствол: четыре грани кладки до верха.
        ashlar(g, d, Vec3::new(sx1 * mx, 0.0, -sz), Vec3::Z, 2.0 * sz, shoulder + 0.13, top, ox, 0.24);
        ashlar(g, d, Vec3::new(sx0 * mx, 0.0, -sz), Vec3::Z, 2.0 * sz, wall_top - 0.2, top, -ox, 0.24);
        ashlar(g, d, Vec3::new(sx0 * mx, 0.0, -sz), Vec3::new(mx, 0.0, 0.0), sx1 - sx0, shoulder + 0.13, top, Vec3::NEG_Z, 0.24);
        ashlar(g, d, Vec3::new(sx0 * mx, 0.0, sz), Vec3::new(mx, 0.0, 0.0), sx1 - sx0, shoulder + 0.13, top, Vec3::Z, 0.24);
        // Шапка и чёрное устье.
        let c = cut_stone(d);
        block(g, Vec3::new((sx0 + sx1) * 0.5 * mx, top + 0.06, 0.0), Vec3::new((sx1 - sx0) * 0.5 + 0.06, 0.07, sz + 0.06), c);
        g.rbox_ex(Vec3::new((sx0 + sx1) * 0.5 * mx, top + 0.135, 0.0), Vec3::new(0.2, 0.01, 0.26), 0.005, |_, _| [0.05, 0.05, 0.05], 0.0, None);
        // Раствор внутри кладки; у топки — сажа (задняя стенка и бока), под топкой — под.
        fill(g, mx, Vec3::new(bx0, -0.3, -bz + 0.05), Vec3::new(bx1 - 0.05, fl, bz - 0.05), MORTAR);
        fill(g, mx, Vec3::new(bx0, fire_top, -bz + 0.05), Vec3::new(bx1 - 0.05, shoulder + 0.1, bz - 0.05), MORTAR);
        fill(g, mx, Vec3::new(fx + 0.8, fl, -bz + 0.05), Vec3::new(bx1 - 0.05, fire_top, bz - 0.05), SOOT);
        fill(g, mx, Vec3::new(bx0 - R, fl, 0.5), Vec3::new(fx + 0.8, fire_top, bz - 0.05), SOOT);
        fill(g, mx, Vec3::new(bx0 - R, fl, -bz + 0.05), Vec3::new(fx + 0.8, fire_top, -0.5), SOOT);
        fill(g, mx, Vec3::new(sx0 + 0.04, shoulder + 0.1, -sz + 0.04), Vec3::new(sx1 - 0.04, top, sz - 0.04), MORTAR);
        let (lo, hi) = mbox(mx, Vec3::new(bx0, -0.3, -bz), Vec3::new(bx1, shoulder + 0.13, bz));
        g.solid(lo, hi);
        let (lo, hi) = mbox(mx, Vec3::new(sx0, shoulder, -sz), Vec3::new(sx1, top, sz));
        g.solid(lo, hi);
    }
    hearth(m, d, mx, fl, wall_top, ruined);

    // ---------- Обстановка ----------
    let g = &mut m.body;
    // Кровать в дальнем углу у стены без камина, изголовьем к задней стене.
    let bed = Vec3::new(-(hx - 0.8) * mx, fl, hz - 1.25);
    for (sx, sz) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        let h = if sz > 0.0 { 0.85 } else { 0.5 };
        blog(g, bed + Vec3::new(sx * 0.52, 0.0, sz * 0.98), bed + Vec3::new(sx * 0.52, h, sz * 0.98), 0.06, WOOD_DARK);
    }
    for sx in [-0.52f32, 0.52] {
        blog(g, bed + Vec3::new(sx, 0.28, -0.98), bed + Vec3::new(sx, 0.28, 0.98), 0.055, wood(d));
    }
    blog(g, bed + Vec3::new(-0.52, 0.7, 0.98), bed + Vec3::new(0.52, 0.7, 0.98), 0.05, wood(d));
    g.rbox_ex(bed + Vec3::Y * 0.4, Vec3::new(0.48, 0.1, 0.92), 0.09, |_, n| shade([0.74, 0.68, 0.56], 0.85 + 0.15 * n.y.max(0.0)), 0.0, None);
    g.rbox_ex(bed + Vec3::new(0.0, 0.55, 0.68), Vec3::new(0.32, 0.07, 0.16), 0.065, |_, _| [0.88, 0.86, 0.80], 0.0, None);
    g.surface(8, 8, true, |u, vv| {
        let p = bed + Vec3::new((u - 0.5) * 1.04, 0.52 + 0.05 * (u * 9.0 + vv * 4.0).sin() * (u * PI).sin(), (vv - 0.5) * 1.3 - 0.3);
        (p, shade(if ((u * 4.0) as i32 + (vv * 5.0) as i32) % 2 == 0 { [0.56, 0.24, 0.20] } else { [0.70, 0.36, 0.26] }, 0.9))
    });
    g.solid(bed - Vec3::new(0.58, 0.0, 1.04), bed + Vec3::new(0.58, 0.55, 1.04));
    m.beds.push((bed + Vec3::Y * 0.3, Vec3::new(0.55, 0.35, 1.0)));
    let g = &mut m.body;
    // Круглый стол у заднего окна и два пенька.
    let table = Vec3::new(1.4 * mx, fl, 1.9);
    let tc = wood(d);
    g.lathe(table, &[(0.0, 0.0), (0.32, 0.0), (0.3, 0.05), (0.08, 0.12), (0.07, 0.68), (0.55, 0.7), (0.56, 0.76), (0.0, 0.77)], 18, |i| if i >= 4 { tc } else { WOOD_DARK });
    g.solid(table - Vec3::new(0.56, 0.0, 0.56), table + Vec3::new(0.56, 0.77, 0.56));
    for s in [-1.0f32, 1.0] {
        let st = table + Vec3::new(s * 0.95, 0.0, -0.15);
        g.lathe(st, &[(0.0, 0.0), (0.24, 0.0), (0.2, 0.06), (0.19, 0.44), (0.0, 0.45)], 12, |i| if i == 4 { [0.80, 0.66, 0.46] } else { WOOD });
        g.solid(st - Vec3::new(0.22, 0.0, 0.22), st + Vec3::new(0.22, 0.45, 0.22));
    }
    g.lathe(table + Vec3::new(0.15, 0.77, -0.1), &[(0.0, 0.0), (0.05, 0.0), (0.05, 0.1), (0.0, 0.1)], 10, |_| [0.80, 0.78, 0.72]);
    // Коврик перед камином: овал с каймой.
    g.surface(24, 4, false, |u, vv| {
        let a = u * TAU;
        let p = Vec3::new((hx - 2.05) * mx + a.cos() * 0.8 * vv, fl + 0.006, a.sin() * 1.1 * vv);
        let c = if vv > 0.75 { [0.52, 0.22, 0.18] } else if vv > 0.45 { [0.82, 0.74, 0.56] } else { [0.62, 0.30, 0.22] };
        (p, c)
    });
    // Полка с бутылками на стене у кровати (у разгромленной — сорвалась).
    let shelf = Vec3::new(-(hx - R - 0.15) * mx, fl + 1.5, -1.2);
    let bottle = [(0.0, 0.0), (0.05, 0.0), (0.05, 0.16), (0.02, 0.21), (0.016, 0.27), (0.0, 0.27)];
    if ruined {
        g.at(Transform::from_xyz(shelf.x + 0.35 * mx, fl + 0.03, -0.9).with_rotation(Quat::from_rotation_y(0.3)), |g| g.rbox_ex(Vec3::ZERO, Vec3::new(0.15, 0.025, 0.7), 0.024, |_, _| WOOD, 0.0, None));
        for k in 0..3 {
            let p = Vec3::new(shelf.x + (0.6 + k as f32 * 0.3) * mx, fl + 0.05, -0.5 - k as f32 * 0.3);
            g.at(Transform::from_translation(p).with_rotation(Quat::from_rotation_y(k as f32 * 1.1) * Quat::from_rotation_z(FRAC_PI_2)), |g| g.lathe(Vec3::ZERO, &bottle, 10, |_| [0.30, 0.46, 0.34]));
        }
    } else {
        g.rbox_ex(shelf, Vec3::new(0.15, 0.025, 0.7), 0.024, |_, _| WOOD, 0.0, None);
        for z in [-0.5f32, 0.5] {
            blog(g, shelf + Vec3::new(0.0, -0.02, z), shelf + Vec3::new(-0.1 * mx, -0.25, z), 0.03, WOOD_DARK);
        }
        for k in 0..3 {
            g.lathe(shelf + Vec3::new(0.0, 0.025, -0.4 + k as f32 * 0.35), &bottle, 10, |_| [[0.30, 0.46, 0.34], [0.50, 0.32, 0.18], [0.36, 0.40, 0.52]][k]);
        }
    }
    // Фонарь на балке посередине.
    g.rope(&[Vec3::new(0.0, wall_top + 0.6, 0.0), Vec3::new(0.0, wall_top - 0.3, 0.0)], 0.012, ROPE);
    lantern(m, Vec3::new(0.0, wall_top - 0.3, 0.0), !ruined);
    // Сундук у передней стены в углу, лицом в комнату (+z).
    m.chests.push((Vec3::new((hx - 0.9) * mx, fl, -hz + 0.6), PI, vec![(Item::Coin, 4), (Item::Bread, 2), (Item::Bottle, 2), (Item::Torch, 3), (Item::Rope, 2), (Item::Potato, 3), (Item::Wood, 6), (Item::Lamp, 1)]));
}
