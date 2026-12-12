//! Главный корпус Velora (2026-12-04, docs/ENDING_SECTOR.md): одно здание на мир, далеко
//! от лагеря (по возможности в Дюнах). Нижний этаж с дверью, над ним несимметричные
//! белые скруглённые блоки разного размера, окна круглые голубые.
//! Внизу холл с ресепшеном и служебный зал с люком в технический сектор (`sector`).
//! Красную/зелёную лампу у люка ставит `sector`.
//!
//! Оси постройки: вход на +z, пол холла на `FLOOR`.

use super::geo::{Dice, Geo, Rgb, mix, shade};
use super::models::Model;
use super::models::palette::{CONCRETE, TEAL, WHITE_PANEL};
use super::sites::Site;
use bevy::prelude::*;
use std::f32::consts::{FRAC_PI_2, TAU};

/// Пол холла (верх плиты).
pub const FLOOR: f32 = 0.3;
/// Половины нижнего блока по x и z, высота его стен.
const HX: f32 = 8.0;
pub const HZ: f32 = 6.5;
const WALL_H: f32 = 5.5;
const WALL_T: f32 = 0.25;
/// Низ потолка нижнего этажа (плита крыши: середина WALL_H + 0.25, полутолщина 0.35).
const CEIL: f32 = WALL_H - 0.1;
/// Вход: полуширина и верх проёма.
pub const DOOR_HALF: f32 = 1.6;
pub const DOOR_TOP: f32 = FLOOR + 3.2;
/// Перегородка между холлом и служебным залом (z), дверь в ней.
pub const PART_Z: f32 = -1.0;
pub const PART_DOOR: f32 = 1.1;
pub const PART_TOP: f32 = FLOOR + 2.6;

/// Люк в полу служебного зала: середина, точка перед ним (откуда встаёт игрок, выйдя
/// наверх) и лампа на стойке рядом.
/// Люк — в левом дальнем углу (просьба 2026-12-05), в правом — винтовая лестница на склад.
pub const HATCH: Vec3 = Vec3::new(-5.6, FLOOR + 0.12, -4.2);
pub const HATCH_FRONT: Vec3 = Vec3::new(-3.0, FLOOR, -2.6);
pub const HATCH_LAMP: Vec3 = Vec3::new(-3.95, FLOOR + 1.75, -5.75);
/// Винтовая лестница: середина (x, z) и полуразмер проёма в потолке.
const STAIR: Vec2 = Vec2::new(6.2, -4.7);
const WELL: f32 = 1.45;
/// Пол склада наверху (внутри правого блока).
const STORE_FLOOR: f32 = WALL_H + 0.7;
/// Экран терминала склада T-06 (его открывает `sector`, как терминалы сектора).
pub const TERMINAL: Vec3 = Vec3::new(1.2, STORE_FLOOR + 1.2, 3.3);

/// Верх (2026-12-04, после рисунков пользователя и «меньше, непропорциональнее,
/// асимметричнее»): слева высокий узкий блок, справа широкий приземистый со свесом
/// вправо, на нём сбоку маленький, у входа слева пристройка. Середина, половины, скругление.
const LEFT: (Vec3, Vec3, f32) = (Vec3::new(-4.25, 10.7, 5.0), Vec3::new(2.75, 4.8, 4.5), 1.2);
const RIGHT: (Vec3, Vec3, f32) = (Vec3::new(4.6, 9.2, -2.5), Vec3::new(6.4, 3.3, 6.5), 0.7);
/// Ржавая лестница из прутьев сзади корпуса на крышу правого блока: x середины, z прутьев
/// (у задней грани блока), полуширина. Лазать — `ladder_top` (W вверх, S вниз).
const LADDER_X: f32 = 3.0;
const LADDER_Z: f32 = RIGHT.0.z - RIGHT.1.z - 0.2;
const LADDER_HALF: f32 = 0.26;
/// Ящик с нубами на крыше: середина дна (из него по E достают нуба, `sector::use_key`).
pub const NOOB_CRATE: Vec3 = Vec3::new(0.9, RIGHT.0.y + RIGHT.1.y + 0.03, -3.9);
const TOP: (Vec3, Vec3, f32) = (Vec3::new(6.5, 14.1, -6.8), Vec3::new(2.5, 1.8, 2.5), 0.9);
const ANNEX: (Vec3, Vec3, f32) = (Vec3::new(-9.3, 5.0, -3.9), Vec3::new(1.7, 2.5, 2.3), 0.7);
/// Точка (в осях постройки) внутри корпуса: нижний этаж или один из верхних блоков.
/// Для песни у ящика с нубами (`sector::tacos`): внутри её не слышно.
pub fn indoors(l: Vec3) -> bool {
    let in_box = |c: Vec3, h: Vec3| (l - c).abs().cmple(h).all();
    in_box(Vec3::new(0.0, (FLOOR + WALL_H) * 0.5, 0.0), Vec3::new(HX, (WALL_H - FLOOR) * 0.5 + 0.3, HZ))
        || [LEFT, RIGHT, TOP, ANNEX].iter().any(|(c, h, _)| in_box(*c, *h))
}
/// Голубое стекло окон (как на рисунке).
const SKY_GLASS: Rgb = [0.50, 0.78, 0.90];

const SKIRT: Rgb = [0.60, 0.62, 0.63];
/// Прозрачное стекло нижнего этажа (оттенок).
const GLASS_CLEAR: Rgb = [0.62, 0.80, 0.86];
const FRAME: Rgb = [0.80, 0.83, 0.84];
const METAL: Rgb = [0.40, 0.42, 0.44];
const METAL_DARK: Rgb = [0.22, 0.23, 0.25];
const HAZARD: Rgb = [0.92, 0.75, 0.15];
const FLOOR_TILE: Rgb = [0.68, 0.70, 0.72];
const WOOD: Rgb = [0.62, 0.48, 0.34];
/// Обшивка склада изнутри.
const LINING: Rgb = [0.80, 0.80, 0.77];
const ROOF_BLACK: Rgb = [0.09, 0.09, 0.10];

/// Белая панель нижнего этажа: цоколь и две бирюзовые полосы.
fn panel(p: Vec3) -> Rgb {
    if p.y < 0.6 {
        SKIRT
    } else if (p.y - 0.75).abs() < 0.08 || (p.y - (WALL_H - 0.35)).abs() < 0.14 {
        TEAL
    } else {
        WHITE_PANEL
    }
}

/// Белый блок: чуть темнее снизу, светлее сверху.
fn white(_: Vec3, n: Vec3) -> Rgb {
    shade(WHITE_PANEL, 0.92 + 0.08 * n.y)
}

/// Стена-плита от `a` до `b` (по полу, вдоль оси) от `y0` до `y1`, со столкновением.
fn slab(m: &mut Model, a: Vec2, b: Vec2, y0: f32, y1: f32) {
    let c = (a + b) * 0.5;
    let half = ((b - a).abs() * 0.5).max(Vec2::splat(WALL_T));
    let h = Vec3::new(half.x, (y1 - y0) * 0.5, half.y);
    let center = Vec3::new(c.x, (y0 + y1) * 0.5, c.y);
    m.body.rbox_ex(center, h, 0.12, |p, _| panel(center + p), 0.0, None);
    m.body.solid(center - h, center + h);
}

/// Стена-плита с квадратными проёмами под круглые окна (середины `holes` вдоль стены,
/// все на высоте `hy`, полуразмер `half`). Столкновение — сплошное (стекло твёрдое).
#[allow(clippy::too_many_arguments)]
fn slab_holes(m: &mut Model, a: Vec2, b: Vec2, y0: f32, y1: f32, holes: &[f32], hy: f32, half: f32) {
    let along_x = (b.x - a.x).abs() > (b.y - a.y).abs();
    let (u0, u1) = if along_x { (a.x.min(b.x), a.x.max(b.x)) } else { (a.y.min(b.y), a.y.max(b.y)) };
    let fixed = if along_x { a.y } else { a.x };
    let piece = |m: &mut Model, ua: f32, ub: f32, ya: f32, yb: f32| {
        if ub - ua < 0.01 || yb - ya < 0.01 {
            return;
        }
        let (uc, uh) = ((ua + ub) * 0.5, (ub - ua) * 0.5);
        let c = if along_x { Vec3::new(uc, (ya + yb) * 0.5, fixed) } else { Vec3::new(fixed, (ya + yb) * 0.5, uc) };
        let h = if along_x { Vec3::new(uh, (yb - ya) * 0.5, WALL_T) } else { Vec3::new(WALL_T, (yb - ya) * 0.5, uh) };
        m.body.rbox_ex(c, h, 0.02, |p, _| panel(c + p), 0.0, None);
    };
    // Куски внахлёст на 3 см: иначе на стыках видны тонкие полоски.
    let o = 0.03;
    piece(m, u0, u1, y0, hy - half + o);
    piece(m, u0, u1, hy + half - o, y1);
    let mut from = u0;
    let mut list = holes.to_vec();
    list.sort_by(f32::total_cmp);
    for t in list {
        piece(m, from - o, t - half, hy - half, hy + half);
        from = t + half;
    }
    piece(m, from, u1 + o, hy - half, hy + half);
    let c = Vec3::new((a.x + b.x) * 0.5, (y0 + y1) * 0.5, (a.y + b.y) * 0.5);
    let h = if along_x { Vec3::new((u1 - u0) * 0.5, (y1 - y0) * 0.5, WALL_T) } else { Vec3::new(WALL_T, (y1 - y0) * 0.5, (u1 - u0) * 0.5) };
    m.body.solid(c - h, c + h);
}

/// Круглое окно в проёме стены (`slab_holes`): тонкое прозрачное стекло посередине,
/// обечайка по кругу сквозь стену и широкие кольца с обеих сторон (закрывают углы проёма).
fn wall_window(m: &mut Model, c: Vec3, n: Vec3, r: f32) {
    wall_window_t(m, c, n, r, WALL_T + 0.01);
}

/// То же для стены толщиной `2 * t` (середина стены в `c`).
fn wall_window_t(m: &mut Model, c: Vec3, n: Vec3, r: f32, t: f32) {
    let rot = Quat::from_rotation_arc(Vec3::Y, n);
    let from = m.glass.verts();
    m.glass.at(Transform::from_translation(c).with_rotation(rot), |g| {
        let d = 0.015;
        g.lathe(Vec3::ZERO, &[(0.0, d), (r, d), (r, d), (r, -d), (r, -d), (0.0, -d)], 24, |_| GLASS_CLEAR);
    });
    let (side, up) = window_axes(n);
    m.glass.plane_uv(from, c, side, up);
    let outer = r * 1.42 + 0.06;
    m.body.at(Transform::from_translation(c).with_rotation(rot), |g| {
        g.lathe(Vec3::ZERO, &[(r, -t), (r, t)], 24, |_| [0.74, 0.77, 0.78]);
        for s in [1.0f32, -1.0] {
            g.lathe(Vec3::ZERO, &[(r - 0.02, s * t), (r + 0.06, s * (t + 0.08)), (outer - 0.05, s * (t + 0.06)), (outer, s * t)], 24, |k| if k == 0 { [0.30, 0.33, 0.35] } else { FRAME });
        }
    });
}

/// Плоская панель с прямоугольными проёмами: середина `c` (наружная плоскость), оси `a`,
/// `b`, наружу `n`; полуразмеры `ha`, `hb`, толщина `t` внутрь. Проёмы — (середина,
/// полуразмер) в осях a, b. Возвращает коробки кусков (для столкновений).
#[allow(clippy::too_many_arguments)]
fn face_panel(g: &mut Geo, c: Vec3, a: Vec3, b: Vec3, n: Vec3, ha: f32, hb: f32, t: f32, holes: &[(Vec2, Vec2)], col: Rgb) -> Vec<(Vec3, Vec3)> {
    let (mut us, mut vs) = (vec![-ha, ha], vec![-hb, hb]);
    for (h, s) in holes {
        us.extend([h.x - s.x, h.x + s.x]);
        vs.extend([h.y - s.y, h.y + s.y]);
    }
    for l in [&mut us, &mut vs] {
        l.sort_by(f32::total_cmp);
        l.dedup_by(|x, y| (*x - *y).abs() < 1e-4);
    }
    let mut out = Vec::new();
    for i in 0..us.len() - 1 {
        for j in 0..vs.len() - 1 {
            let (u0, u1, v0, v1) = (us[i], us[i + 1], vs[j], vs[j + 1]);
            let mid = Vec2::new((u0 + u1) * 0.5, (v0 + v1) * 0.5);
            if u1 - u0 < 1e-3 || v1 - v0 < 1e-3 || holes.iter().any(|(h, s)| (mid - *h).abs().cmplt(*s).all()) {
                continue;
            }
            let center = c + a * mid.x + b * mid.y - n * t * 0.5;
            let half = a.abs() * ((u1 - u0) * 0.5 + 0.002) + b.abs() * ((v1 - v0) * 0.5 + 0.002) + n.abs() * t * 0.5;
            g.rbox_ex(center, half, 0.004, |_, nn| shade(col, 0.93 + 0.07 * nn.y), 0.0, None);
            out.push((center - half, center + half));
        }
    }
    out
}

/// Оси плоскости окна с нормалью `n` (как в window.wesl: вдоль и вверх).
fn window_axes(n: Vec3) -> (Vec3, Vec3) {
    let side = Vec3::Y.cross(n).try_normalize().unwrap_or(Vec3::X);
    (side, n.cross(side))
}

fn porthole_in(m: &mut Model, c: Vec3, n: Vec3, r: f32, depth: f32, glass: Rgb, inner: bool) {
    let rot = Quat::from_rotation_arc(Vec3::Y, n);
    // Всё стекло — материал окон (`glass`); uv — от середины окна (комната по центру).
    let geo = &mut m.glass;
    let from = geo.verts();
    geo.at(Transform::from_translation(c).with_rotation(rot), |g| {
        // Обе стороны: у стекла внутри стены видна и внутренняя грань.
        // Край повторён: у плоских граней ровная нормаль (иначе отражение шло кольцами).
        g.lathe(Vec3::ZERO, &[(0.0, depth), (r, depth), (r, depth), (r, -depth), (r, -depth), (0.0, -depth)], 20, |_| glass);
        g.lathe(Vec3::ZERO, &[(0.0, -depth), (r, -depth), (r, -depth), (r, depth), (r, depth), (0.0, depth)], 20, |_| glass);
    });
    let (side, up) = window_axes(n);
    m.glass.plane_uv(from, c, side, up);
    let w = 0.1 + r * 0.08;
    let ring = [(r - 0.02, 0.0), (r + w, 0.0), (r + w + 0.02, 0.08), (r + 0.06, 0.12), (r - 0.02, 0.08)];
    for side in if inner { [1.0f32, -1.0].as_slice() } else { [1.0f32].as_slice() } {
        let at = c + n * side * (depth - 0.02);
        let rot = Quat::from_rotation_arc(Vec3::Y, n * *side);
        m.body.at(Transform::from_translation(at).with_rotation(rot), |g| {
            g.lathe(Vec3::ZERO, &ring, 20, |k| if k == 0 { [0.30, 0.33, 0.35] } else { FRAME });
        });
    }
}

/// Куст: несколько комков листвы с узором листьев (вид материала 7, structure_surface.wesl).
fn bush(g: &mut Geo, c: Vec3, size: f32, seed: u32) {
    let keep = g.kind;
    g.kind = Some(7);
    let mut d = Dice::new(seed as u64 + 77);
    let greens: [Rgb; 3] = [[0.26, 0.52, 0.27], [0.32, 0.60, 0.30], [0.22, 0.45, 0.25]];
    g.blob(c + Vec3::Y * size * 0.25, Vec3::new(size, size * 0.75, size), greens[0], 0.18, seed);
    for k in 0..4 {
        let a = k as f32 / 4.0 * TAU + d.next();
        let at = c + Vec3::new(a.cos() * size * 0.55, size * (0.1 + 0.4 * d.next()), a.sin() * size * 0.55);
        g.blob(at, Vec3::splat(size * (0.45 + 0.2 * d.next())), greens[(k + 1) % 3], 0.2, seed * 7 + k as u32);
    }
    g.kind = keep;
}

/// Окна блоков: (блок, середина окна относительно середины блока по двум осям грани,
/// радиус стекла) — для проверки, что рама целиком на ровной части грани.
#[cfg(test)]
fn upper_windows() -> Vec<(Vec2, Vec2, f32)> {
    // (блок, смещение (вдоль, вверх), полуразмеры ровной грани (вдоль, вверх), радиус)
    let flat = |b: (Vec3, Vec3, f32), along_x: bool| {
        let (_, h, r) = b;
        Vec2::new(if along_x { h.x } else { h.z } - r, h.y - r)
    };
    let list = vec![
        (LEFT, Vec2::new(0.0, 1.9), flat(LEFT, true), 1.1),
        (LEFT, Vec2::new(-0.6, -2.0), flat(LEFT, true), 0.7),
        (LEFT, Vec2::new(-1.0, 1.0), flat(LEFT, false), 1.0),
        (RIGHT, Vec2::new(3.0, 0.0), flat(RIGHT, true), 1.6),
        (RIGHT, Vec2::new(-2.1, 0.8), flat(RIGHT, true), 0.8),
        (RIGHT, Vec2::new(2.5, 0.0), flat(RIGHT, false), 1.5),
        (RIGHT, Vec2::new(-1.0, 0.0), flat(RIGHT, true), 1.4),
        (TOP, Vec2::new(-0.3, 0.0), flat(TOP, true), 0.7),
        (TOP, Vec2::new(0.0, 0.0), flat(TOP, false), 0.6),
        (ANNEX, Vec2::new(0.0, 0.0), flat(ANNEX, false), 1.0),
    ];
    list.into_iter().map(|(_, at, f, r)| (at, f, r)).collect()
}

/// Круглая плоская лампа (видна с обеих сторон).
fn disc(g: &mut Geo, c: Vec3, r: f32, col: Rgb) {
    g.lathe(c, &[(0.0, 0.0), (r, 0.0), (r, 0.04), (0.0, 0.04)], 20, |_| col);
    g.lathe(c, &[(0.0, 0.04), (r, 0.04), (r, 0.0), (0.0, 0.0)], 20, |_| col);
}

pub fn build(m: &mut Model, d: &mut Dice, _site: &Site) {
    // Без ржавчины: всё крашеное (Velora), площадка — бетон.
    m.body.kind = Some(4);
    let plaza = Vec3::new(0.0, FLOOR * 0.5 - 0.25, 3.5);
    let ph = Vec3::new(11.0, FLOOR * 0.5 + 0.25, 12.5);
    m.body.rbox_ex(plaza, ph, 0.25, |p, n| shade(mix(CONCRETE, [0.70, 0.70, 0.67], ((p.x * 0.4).sin() * (p.z * 0.6).cos()).abs() * 0.4), 0.88 + 0.12 * n.y.max(0.0)), 0.0, None);
    m.body.solid(plaza - ph, plaza + ph);
    m.body.kind = Some(6);
    // Стёкла: 0 — прозрачные (видно, что за ними), 1 — с нарисованной комнатой (window.wesl).
    m.glass.kind = Some(0);
    ground_floor(m, d);
    upper(m, d);
    outside(m);
    hall(m, d);
    service(m, d);
    m.body.kind = None;
}

/// Нижний этаж: пол, стены с круглыми окнами, козырёк над входом, вывеска.
fn ground_floor(m: &mut Model, _d: &mut Dice) {
    m.body.beam(Vec3::new(0.0, FLOOR + 0.005, 0.0), Vec3::new(HX - 0.2, 0.005, HZ - 0.2), FLOOR_TILE);
    let mut x = -HX + 2.0;
    while x < HX - 0.5 {
        m.body.beam(Vec3::new(x, FLOOR + 0.012, 0.0), Vec3::new(0.015, 0.003, HZ - 0.25), [0.50, 0.52, 0.54]);
        x += 2.0;
    }
    let mut z = -HZ + 2.0;
    while z < HZ - 0.5 {
        m.body.beam(Vec3::new(0.0, FLOOR + 0.012, z), Vec3::new(HX - 0.25, 0.003, 0.015), [0.50, 0.52, 0.54]);
        z += 2.0;
    }
    let (x0, x1, z0, z1) = (-HX, HX, -HZ, HZ);
    // Стены с настоящими проёмами под круглые окна (сквозь стекло видно наружу и внутрь).
    let (wy, wr) = (FLOOR + 2.2, 0.6);
    // Не ближе 1,7 м к углам (толстые скруглённые углы наезжали на рамы); слева сзади пристройка.
    let (left, right, back) = ([1.0f32, 3.6], [1.0f32, 3.6], [-5.5f32, 5.5]);
    slab_holes(m, Vec2::new(x0, z0), Vec2::new(x1, z0), FLOOR, WALL_H, &back, WALL_H - 1.2, 0.45);
    slab_holes(m, Vec2::new(x0, z0), Vec2::new(x0, z1), FLOOR, WALL_H, &left, wy, wr);
    slab_holes(m, Vec2::new(x1, z0), Vec2::new(x1, z1), FLOOR, WALL_H, &right, wy, wr);
    slab(m, Vec2::new(x0, z1), Vec2::new(-DOOR_HALF, z1), FLOOR, WALL_H);
    slab(m, Vec2::new(DOOR_HALF, z1), Vec2::new(x1, z1), FLOOR, WALL_H);
    slab(m, Vec2::new(-DOOR_HALF, z1), Vec2::new(DOOR_HALF, z1), DOOR_TOP, WALL_H);
    // Рамы проёмов входа и служебной двери: закрывают скругления стен, щелей у створок нет.
    for (z, half, top) in [(z1, DOOR_HALF, DOOR_TOP), (PART_Z, PART_DOOR, PART_TOP)] {
        for sx in [-1.0f32, 1.0] {
            let c = Vec3::new(sx * (half + 0.1), (FLOOR + top) * 0.5, z);
            let h = Vec3::new(0.12, (top - FLOOR) * 0.5 + 0.06, WALL_T + 0.05);
            m.body.rbox_ex(c, h, 0.04, |_, _| FRAME, 0.0, None);
        }
        let c = Vec3::new(0.0, top + 0.1, z);
        m.body.rbox_ex(c, Vec3::new(half + 0.22, 0.12, WALL_T + 0.05), 0.04, |_, _| FRAME, 0.0, None);
    }
    // Толстые скруглённые углы.
    for (x, z) in [(x0, z0), (x1, z0), (x0, z1), (x1, z1)] {
        let c = Vec3::new(x, (FLOOR + WALL_H) * 0.5, z);
        let h = Vec3::new(0.8, (WALL_H - FLOOR) * 0.5 + 0.1, 0.8);
        m.body.rbox_ex(c, h, 0.7, |p, _| panel(c + p), 0.0, None);
        // Твёрдые: раньше в них можно было зайти.
        m.body.solid(c - h, c + h);
    }
    // Круглые окна сквозь стены: видно и снаружи, и изнутри.
    for z in left {
        wall_window(m, Vec3::new(x0, wy, z), Vec3::NEG_X, wr);
    }
    for z in right {
        wall_window(m, Vec3::new(x1, wy, z), Vec3::X, wr);
    }
    // Фасад нижнего этажа без окон, с вертикальными швами (как на рисунке).
    for x in [-6.2f32, -4.6, 4.6, 6.2] {
        m.body.beam(Vec3::new(x, (WALL_H + FLOOR) * 0.5, z1 + WALL_T + 0.01), Vec3::new(0.04, (WALL_H - FLOOR) * 0.5 - 0.7, 0.02), [0.74, 0.77, 0.78]);
    }
    for x in back {
        wall_window(m, Vec3::new(x, WALL_H - 1.2, z0), Vec3::NEG_Z, 0.45);
    }
    // Крыша нижнего этажа: скруглённая плита, снизу — светлый потолок.
    let roof = Vec3::new(0.0, WALL_H + 0.25, 0.0);
    let rh = Vec3::new(HX + 0.4, 0.35, HZ + 0.4);
    // Без плоских середин сверху и снизу: их закрывают панели с проёмом под лестницу.
    m.body.rbox_open(roof, rh, 0.3, |p, n| if n.y < -0.5 { [0.84, 0.86, 0.86] } else if p.y.abs() < 0.1 { TEAL } else { WHITE_PANEL }, 0b1100);
    let well = [(STAIR, Vec2::splat(WELL))];
    let (fa, fb) = (rh.x - 0.3, rh.z - 0.3);
    face_panel(&mut m.body, roof + Vec3::Y * rh.y, Vec3::X, Vec3::Z, Vec3::Y, fa, fb, 0.05, &well, WHITE_PANEL);
    face_panel(&mut m.body, roof - Vec3::Y * rh.y, Vec3::X, Vec3::Z, Vec3::NEG_Y, fa, fb, 0.05, &well, [0.84, 0.86, 0.86]);
    // Столкновение крыши — четыре коробки вокруг проёма.
    let (y0, y1) = (roof.y - rh.y, roof.y + rh.y);
    let (wx0, wx1, wz0, wz1) = (STAIR.x - WELL, STAIR.x + WELL, STAIR.y - WELL, STAIR.y + WELL);
    for (lo, hi) in [
        (Vec3::new(-rh.x, y0, -rh.z), Vec3::new(rh.x, y1, wz0)),
        (Vec3::new(-rh.x, y0, wz1), Vec3::new(rh.x, y1, rh.z)),
        (Vec3::new(-rh.x, y0, wz0), Vec3::new(wx0, y1, wz1)),
        (Vec3::new(wx1, y0, wz0), Vec3::new(rh.x, y1, wz1)),
    ] {
        m.body.solid(lo, hi);
    }
    // Обшивка проёма от потолка до пола склада.
    for (c, h) in [
        (Vec3::new(STAIR.x, 0.0, wz0), Vec3::new(WELL, 0.0, 0.03)),
        (Vec3::new(STAIR.x, 0.0, wz1), Vec3::new(WELL, 0.0, 0.03)),
        (Vec3::new(wx0, 0.0, STAIR.y), Vec3::new(0.03, 0.0, WELL)),
        (Vec3::new(wx1, 0.0, STAIR.y), Vec3::new(0.03, 0.0, WELL)),
    ] {
        let mid = (y0 + STORE_FLOOR) * 0.5;
        m.body.rbox_ex(c + Vec3::Y * mid, h + Vec3::Y * ((STORE_FLOOR - y0) * 0.5), 0.01, |_, _| [0.80, 0.82, 0.82], 0.0, None);
    }
    // Вывеска VELORA над входом: значок-кольцо и строка «букв».
    let sign = Vec3::new(0.0, WALL_H - 0.95, HZ + 0.3);
    m.body.rbox_ex(sign, Vec3::new(2.8, 0.45, 0.1), 0.3, |_, _| TEAL, 0.0, None);
    m.glow.at(Transform::from_translation(sign + Vec3::new(-2.15, 0.0, 0.11)).with_rotation(Quat::from_rotation_x(FRAC_PI_2)), |g| {
        g.lathe(Vec3::ZERO, &[(0.22, 0.0), (0.31, 0.0), (0.31, 0.02), (0.22, 0.02)], 24, |_| [0.6, 1.0, 0.95]);
    });
    for k in 0..6 {
        m.glow.rbox_ex(sign + Vec3::new(-1.35 + k as f32 * 0.6, 0.0, 0.11), Vec3::new(0.2, 0.26, 0.01), 0.06, |_, _| [0.88, 0.98, 0.96], 0.0, None);
    }
}

/// Верх: блоки разного размера со смещением, круглые голубые окна разного размера.
fn upper(m: &mut Model, _d: &mut Dice) {
    for (c, h, r) in [LEFT, ANNEX] {
        m.body.rbox_ex(c, h, r, white, 0.0, None);
        m.body.solid(c - h, c + h);
    }
    right_block(m);
    let (c, h, r) = TOP;
    m.body.rbox_ex(c, h, r, |_, n| shade([0.76, 0.78, 0.79], 0.92 + 0.08 * n.y), 0.0, None);
    m.body.solid(c - h, c + h);
    // Блоки сплошные: за их окнами шейдер рисует комнату.
    m.glass.kind = Some(1);
    let win = |m: &mut Model, at: Vec3, n: Vec3, r: f32| porthole_in(m, at, n, r, 0.06, SKY_GLASS, false);
    // Окна разного размера, не по центру.
    let (c, h, _) = LEFT;
    let f = c.z + h.z;
    win(m, Vec3::new(c.x, c.y + 1.9, f), Vec3::Z, 1.1);
    win(m, Vec3::new(c.x - 0.6, c.y - 2.0, f), Vec3::Z, 0.7);
    win(m, Vec3::new(c.x - h.x, c.y + 1.0, c.z - 1.0), Vec3::NEG_X, 1.0);
    let (c, h, _) = TOP;
    // В комнатке за передним окном — картина пользователя в рамке (режим 2).
    m.glass.kind = Some(2);
    win(m, Vec3::new(c.x - 0.3, c.y, c.z + h.z), Vec3::Z, 0.7);
    m.glass.kind = Some(1);
    win(m, Vec3::new(c.x + h.x, c.y, c.z), Vec3::X, 0.6);
    // Пристройка: одно окно сбоку.
    let (c, h, _) = ANNEX;
    win(m, Vec3::new(c.x - h.x, c.y, c.z), Vec3::NEG_X, 1.0);
    // Под свесом над входом — круглые лампы.
    for x in [-5.6f32, -2.9] {
        disc(&mut m.glow, Vec3::new(x, WALL_H + 0.52, HZ + 1.3), 0.35, [0.98, 0.96, 0.86]);
        m.lights.push((Vec3::new(x, WALL_H, HZ + 1.6), Color::srgb(1.0, 0.94, 0.82), 0.6));
    }
    balcony(m);
    roof_tech(m);
}

/// Правый блок — полый склад: скорлупа без плоских середин спереди, справа и сзади,
/// их закрывают панели с настоящими проёмами под круглые окна. Стены — тонкие коробки.
/// Грань блока: середина, ось вдоль, наружу, полуразмер вдоль, окна (вдоль, вверх, радиус).
type Face = (Vec3, Vec3, Vec3, f32, &'static [(f32, f32, f32)]);

fn right_block(m: &mut Model) {
    let (c, h, r) = RIGHT;
    // Без плоских середин спереди, справа, сзади и снизу (снизу — панель с проёмом лестницы).
    m.body.rbox_open(c, h, r, white, 0b11_1001);
    let t = 0.06;
    let (fx, fy, fz) = (h.x - r, h.y - r, h.z - r);
    // (середина грани, ось вдоль, наружу, полуразмер вдоль, окна: (вдоль, вверх, радиус))
    let faces: [Face; 3] = [
        (c + Vec3::Z * h.z, Vec3::X, Vec3::Z, fx, &[(3.0, 0.0, 1.6), (-2.1, 0.8, 0.8)]),
        (c + Vec3::X * h.x, Vec3::Z, Vec3::X, fz, &[(2.5, 0.0, 1.5)]),
        (c - Vec3::Z * h.z, Vec3::X, Vec3::NEG_Z, fx, &[(-1.0, 0.0, 1.4)]),
    ];
    m.glass.kind = Some(0);
    let keep = m.body.kind;
    for (fc, a, n, ha, wins) in faces {
        let holes: Vec<(Vec2, Vec2)> = wins.iter().map(|w| (Vec2::new(w.0, w.1), Vec2::splat(w.2))).collect();
        face_panel(&mut m.body, fc, a, Vec3::Y, n, ha, fy, t, &holes, WHITE_PANEL);
        for w in wins {
            wall_window_t(m, fc + a * w.0 + Vec3::Y * w.1 - n * t * 0.5, n, w.2, t * 0.5 + 0.01);
        }
        // Обшивка изнутри: ровные светлые листы без узора, с теми же проёмами.
        m.body.kind = Some(0);
        face_panel(&mut m.body, fc - n * 0.1, a, Vec3::Y, n, ha, fy, 0.02, &holes, LINING);
        m.body.kind = keep;
    }
    m.body.kind = Some(0);
    face_panel(&mut m.body, c - Vec3::X * (h.x - 0.1), Vec3::Z, Vec3::Y, Vec3::NEG_X, fz, fy, 0.02, &[], LINING);
    face_panel(&mut m.body, c + Vec3::Y * (h.y - 0.1), Vec3::X, Vec3::Z, Vec3::Y, fx, fz, 0.02, &[], [0.30, 0.32, 0.34]);
    m.body.kind = keep;
    // Дно: панель с проёмом под лестницу (раньше сплошное дно закрывало проём).
    let well = [(STAIR - Vec2::new(c.x, c.z), Vec2::splat(WELL))];
    face_panel(&mut m.body, c - Vec3::Y * h.y, Vec3::X, Vec3::Z, Vec3::NEG_Y, fx, fz, 0.05, &well, WHITE_PANEL);
    // Стены и крыша склада для столкновений.
    let (lo, hi) = (c - h, c + h);
    for (a, b) in [
        (Vec3::new(hi.x - 0.12, lo.y, lo.z), hi),
        (lo, Vec3::new(lo.x + 0.12, hi.y, hi.z)),
        (Vec3::new(lo.x, lo.y, hi.z - 0.12), hi),
        (lo, Vec3::new(hi.x, hi.y, lo.z + 0.12)),
        (Vec3::new(lo.x, hi.y - 0.12, lo.z), hi),
    ] {
        m.body.solid(a, b);
    }
    storage(m);
}

/// Склад наверху: пол из плитки с проёмом лестницы и перилами, обшивка с полосой понизу,
/// балки под крышей с подвесными лампами, стеллажи для поддонов, поддоны с грузом,
/// верстак, ящики, бочки, баллоны, два сундука с лутом, стол с терминалом T-06.
fn storage(m: &mut Model) {
    let (c, h, _) = RIGHT;
    let mut d = Dice::new(0x5707);
    let keep = m.body.kind;
    // Пол: серая плитка (вид 8), внутри скорлупы.
    let fc = Vec3::new(c.x, STORE_FLOOR, c.z);
    let (ha, hb) = (h.x - 0.15, h.z - 0.15);
    let well = [(STAIR - Vec2::new(c.x, c.z), Vec2::splat(WELL))];
    m.body.kind = Some(8);
    for (lo, hi) in face_panel(&mut m.body, fc, Vec3::X, Vec3::Z, Vec3::Y, ha, hb, 0.1, &well, [0.55, 0.57, 0.57]) {
        m.body.solid(lo, hi);
    }
    m.body.kind = Some(0);
    let y = STORE_FLOOR;
    // Жёлтая разметка проходов на полу.
    for (p, hh) in [
        (Vec3::new(2.0, y + 0.006, -2.45), Vec3::new(3.6, 0.004, 0.05)),
        (Vec3::new(4.0, y + 0.006, -6.9), Vec3::new(0.05, 0.004, 1.5)),
        (Vec3::new(8.2, y + 0.006, -2.45), Vec3::new(0.6, 0.004, 0.05)),
    ] {
        m.body.beam(p, hh, HAZARD);
    }
    // Полоса понизу стен: тёмно-бирюзовая панель и жёлтая черта над ней.
    let (lo, hi) = (c - h, c + h);
    let inset = 0.17;
    for (p, hh) in [
        (Vec3::new(hi.x - inset, 0.0, c.z), Vec3::new(0.01, 0.0, h.z - 0.3)),
        (Vec3::new(lo.x + inset, 0.0, c.z), Vec3::new(0.01, 0.0, h.z - 0.3)),
        (Vec3::new(c.x, 0.0, hi.z - inset), Vec3::new(h.x - 0.3, 0.0, 0.01)),
        (Vec3::new(c.x, 0.0, lo.z + inset), Vec3::new(h.x - 0.3, 0.0, 0.01)),
    ] {
        m.body.beam(p + Vec3::Y * (y + 0.6), hh + Vec3::Y * 0.6, [0.26, 0.40, 0.43]);
        m.body.beam(p + Vec3::Y * (y + 1.24), hh + Vec3::Y * 0.03, HAZARD);
    }
    // Площадка от верхней ступеньки до края пола (+x): раньше между ними была щель,
    // в неё проваливались и застревали за оградой лестницы.
    let (wx0, wx1, wz0, wz1) = (STAIR.x - WELL, STAIR.x + WELL, STAIR.y - WELL, STAIR.y + WELL);
    let (lz0, lz1) = (STAIR.y - 0.5, STAIR.y + 0.6);
    let land = (Vec3::new(STAIR.x + 0.45, y - 0.1, lz0), Vec3::new(wx1 + 0.05, y, lz1));
    m.body.rbox_ex((land.0 + land.1) * 0.5, (land.1 - land.0) * 0.5, 0.01, |_, n| if n.y > 0.5 { [0.46, 0.48, 0.50] } else { [0.36, 0.38, 0.40] }, 0.0, None);
    m.body.beam(Vec3::new(STAIR.x + 0.47, y + 0.004, (lz0 + lz1) * 0.5), Vec3::new(0.03, 0.004, (lz1 - lz0) * 0.5), HAZARD);
    m.body.solid(land.0, land.1);
    // Перила по всем краям проёма, кроме выхода на площадку.
    for (a, b) in [
        (Vec3::new(wx0, y, wz0), Vec3::new(wx0, y, wz1)),
        (Vec3::new(wx0, y, wz1), Vec3::new(wx1, y, wz1)),
        (Vec3::new(wx0, y, wz0), Vec3::new(wx1, y, wz0)),
        (Vec3::new(wx1, y, wz0), Vec3::new(wx1, y, lz0)),
        (Vec3::new(wx1, y, lz1), Vec3::new(wx1, y, wz1)),
    ] {
        let n = ((a.distance(b) / 0.8).ceil() as usize).max(1);
        for k in 0..=n {
            let p = a.lerp(b, k as f32 / n as f32);
            m.body.tube(p, p + Vec3::Y * 1.0, 0.035, 0.035, 8, HAZARD, None);
        }
        m.body.tube(a + Vec3::Y * 1.0, b + Vec3::Y * 1.0, 0.045, 0.045, 8, HAZARD, None);
        m.body.tube(a + Vec3::Y * 0.5, b + Vec3::Y * 0.5, 0.025, 0.025, 6, METAL, None);
        m.body.solid(a.min(b) - Vec3::new(0.05, 0.0, 0.05), a.max(b) + Vec3::new(0.05, 1.0, 0.05));
    }
    // Высокие стеллажи у левой стены.
    let x_left = c.x - h.x + 0.6;
    for z in [-7.0f32, -3.6, -0.2] {
        shelf(m, &mut d, Vec3::new(x_left, y, z), Vec3::Z, 1.5, 0.4, 2.6, 4);
    }
    // Стеллажи для поддонов у задней стены (окно между ними свободно).
    let z_back = lo.z + 0.65;
    pallet_rack(m, &mut d, Vec3::new(0.65, y, z_back), 1.25, 0.45, 2);
    pallet_rack(m, &mut d, Vec3::new(7.1, y, z_back), 1.6, 0.45, 2);
    // Поддоны с грузом посреди склада, рядом стопка пустых и тележка.
    for (x, z) in [(0.9f32, -4.6f32), (2.9, -4.6), (0.9, -6.3)] {
        pallet(m, &mut d, Vec3::new(x, y, z), true);
        m.body.solid(Vec3::new(x - 0.4, y, z - 0.4), Vec3::new(x + 0.4, y + 0.9, z + 0.4));
    }
    m.body.solid(Vec3::new(2.6, y, -7.0), Vec3::new(3.4, y + 0.6, -6.2));
    for k in 0..4 {
        pallet(m, &mut d, Vec3::new(3.0, y + k as f32 * 0.15, -6.6), false);
    }
    pallet_jack(m, Vec3::new(3.0, y, -5.6));
    // Ящики и бочки у правой стены.
    for (x, z, s) in [(9.9f32, -4.4f32, 0.42f32), (9.9, -3.4, 0.36), (9.85, -4.35, 0.3), (9.2, -5.6, 0.34)] {
        let base = if s < 0.32 { y + 0.84 } else { y };
        let p = Vec3::new(x, base + s, z);
        m.body.rbox_ex(p, Vec3::splat(s), 0.04, |q, _| if q.y.abs() > s - 0.05 || q.x.abs() > s - 0.05 { [0.52, 0.40, 0.28] } else { WOOD }, 0.0, None);
        m.body.solid(p - Vec3::splat(s), p + Vec3::splat(s));
    }
    for (x, z) in [(10.0f32, -1.6f32), (9.4, -1.1), (10.0, -0.5)] {
        let p = Vec3::new(x, y, z);
        m.body.lathe(p, &[(0.0, 0.0), (0.3, 0.0), (0.33, 0.1), (0.33, 0.8), (0.3, 0.9), (0.0, 0.9)], 16, |k| if k == 2 || k == 3 { [0.25, 0.50, 0.55] } else { [0.20, 0.40, 0.45] });
        m.body.solid(p - Vec3::new(0.33, 0.0, 0.33), p + Vec3::new(0.33, 0.9, 0.33));
    }
    // Баллоны у стены (с цепью).
    for (z, col) in [(0.55f32, [0.20f32, 0.45, 0.70]), (0.95, [0.85, 0.25, 0.20]), (1.35, [0.20, 0.45, 0.70])] {
        let p = Vec3::new(10.55, y, z);
        m.body.lathe(p, &[(0.0, 0.0), (0.15, 0.0), (0.16, 0.05), (0.16, 1.1), (0.12, 1.25), (0.05, 1.3), (0.05, 1.4), (0.0, 1.4)], 12, |k| if k >= 5 { METAL } else { col });
    }
    m.body.tube(Vec3::new(10.38, y + 0.9, 0.3), Vec3::new(10.38, y + 0.9, 1.6), 0.015, 0.015, 4, METAL, None);
    m.body.solid(Vec3::new(10.35, y, 0.35), Vec3::new(10.75, y + 1.4, 1.55));
    // Верстак у правой стены: тиски, ящик с инструментом, перфопанель с инструментом.
    let wb = Vec3::new(10.35, y, 2.6);
    m.body.rbox_ex(wb + Vec3::Y * 0.88, Vec3::new(0.42, 0.04, 0.95), 0.02, |_, _| WOOD, 0.0, None);
    m.body.rbox_ex(wb + Vec3::Y * 0.3, Vec3::new(0.4, 0.02, 0.9), 0.01, |_, _| METAL_DARK, 0.0, None);
    for (sx, sz) in [(-0.38f32, -0.9f32), (0.38, -0.9), (-0.38, 0.9), (0.38, 0.9)] {
        m.body.tube(wb + Vec3::new(sx, 0.0, sz), wb + Vec3::new(sx, 0.86, sz), 0.03, 0.03, 6, METAL_DARK, None);
    }
    m.body.solid(wb - Vec3::new(0.42, 0.0, 0.95), wb + Vec3::new(0.42, 0.92, 0.95));
    m.body.rbox_ex(wb + Vec3::new(-0.2, 1.0, -0.6), Vec3::new(0.08, 0.08, 0.12), 0.02, |_, _| [0.25, 0.42, 0.65], 0.0, None);
    m.body.rbox_ex(wb + Vec3::new(-0.05, 1.02, 0.4), Vec3::new(0.18, 0.1, 0.3), 0.03, |_, _| [0.80, 0.22, 0.18], 0.0, None);
    let peg = Vec3::new(hi.x - inset - 0.03, y + 1.75, 2.6);
    m.body.beam(peg, Vec3::new(0.015, 0.45, 0.8), [0.62, 0.52, 0.40]);
    for (dz, dy, ln, col) in [(-0.5f32, 0.1f32, 0.28f32, METAL), (-0.25, 0.0, 0.34, [0.80, 0.22, 0.18]), (0.05, 0.12, 0.22, METAL), (0.3, -0.05, 0.36, [0.90, 0.70, 0.15]), (0.55, 0.08, 0.25, METAL_DARK)] {
        m.body.beam(peg + Vec3::new(-0.03, dy, dz), Vec3::new(0.015, ln * 0.5, 0.025), col);
    }
    // Огнетушитель на левой стене.
    let ext = Vec3::new(lo.x + inset + 0.14, y + 0.55, 1.7);
    m.body.lathe(ext, &[(0.0, 0.0), (0.11, 0.0), (0.12, 0.05), (0.12, 0.5), (0.07, 0.6), (0.0, 0.62)], 12, |_| [0.85, 0.12, 0.10]);
    m.body.tube(ext + Vec3::Y * 0.62, ext + Vec3::new(0.1, 0.66, 0.0), 0.02, 0.02, 4, METAL_DARK, None);
    // Конусы у проёма лестницы.
    for x in [4.35f32, 8.05] {
        let p = Vec3::new(x, y, -2.85);
        m.body.rbox_ex(p + Vec3::Y * 0.02, Vec3::new(0.18, 0.02, 0.18), 0.01, |_, _| [0.12, 0.12, 0.13], 0.0, None);
        m.body.lathe(p, &[(0.0, 0.04), (0.13, 0.04), (0.03, 0.55), (0.0, 0.55)], 10, |_| [0.95, 0.45, 0.10]);
        m.body.lathe(p + Vec3::Y * 0.22, &[(0.095, 0.0), (0.075, 0.12)], 10, |_| [0.95, 0.95, 0.92]);
    }
    // Сундуки с лутом (выдаются один раз за мир, как в других постройках).
    use crate::inventory::Item;
    m.chests.push((Vec3::new(9.6, y, -7.6), 0.0, vec![(Item::Coin, 6), (Item::IronIngot, 4), (Item::Lamp, 1), (Item::Rope, 3), (Item::Torch, 4)]));
    m.chests.push((Vec3::new(-0.6, y, 2.9), 0.0, vec![(Item::Coin, 4), (Item::Bread, 3), (Item::Bottle, 2), (Item::Charcoal, 5), (Item::Support, 4), (Item::Picture, 1)]));
    // Стол с терминалом T-06 у передней стены (экран смотрит внутрь, на −z).
    let desk = Vec3::new(TERMINAL.x, y, 3.2);
    m.body.rbox_ex(desk + Vec3::Y * 0.72, Vec3::new(0.95, 0.04, 0.45), 0.03, |_, _| WOOD, 0.0, None);
    for (sx, sz) in [(-0.85f32, -0.35f32), (0.85, -0.35), (-0.85, 0.35), (0.85, 0.35)] {
        m.body.tube(desk + Vec3::new(sx, 0.0, sz), desk + Vec3::new(sx, 0.7, sz), 0.03, 0.03, 6, METAL_DARK, None);
    }
    m.body.solid(desk - Vec3::new(0.95, 0.0, 0.45), desk + Vec3::new(0.95, 0.76, 0.45));
    let mon = Vec3::new(TERMINAL.x, TERMINAL.y, TERMINAL.z + 0.04);
    m.body.rbox_ex(mon, Vec3::new(0.42, 0.3, 0.12), 0.06, |_, _| [0.84, 0.80, 0.68], 0.0, None);
    m.body.tube(desk + Vec3::new(0.0, 0.76, 0.15), mon - Vec3::Y * 0.3, 0.05, 0.05, 8, [0.70, 0.66, 0.55], None);
    m.glow.beam(Vec3::new(mon.x, mon.y, mon.z - 0.125), Vec3::new(0.34, 0.23, 0.004), [0.20, 0.55, 0.28]);
    m.body.rbox_ex(desk + Vec3::new(-0.2, 0.79, -0.25), Vec3::new(0.3, 0.015, 0.1), 0.01, |_, _| [0.80, 0.76, 0.64], 0.0, None);
    m.body.rbox_ex(desk + Vec3::new(0.55, 0.78, -0.1), Vec3::new(0.16, 0.005, 0.22), 0.002, |_, _| [0.93, 0.92, 0.86], 0.0, None);
    // Стул у стола.
    let ch = desk + Vec3::new(-0.1, 0.0, -0.85);
    m.body.rbox_ex(ch + Vec3::Y * 0.46, Vec3::new(0.24, 0.04, 0.24), 0.03, |_, _| [0.26, 0.40, 0.43], 0.0, None);
    m.body.rbox_ex(ch + Vec3::new(0.0, 0.8, -0.22), Vec3::new(0.22, 0.28, 0.03), 0.03, |_, _| [0.26, 0.40, 0.43], 0.0, None);
    m.body.tube(ch, ch + Vec3::Y * 0.44, 0.03, 0.03, 6, METAL_DARK, None);
    // Всякая всячина: накрытое брезентом, моток кабеля, стопка старых мониторов,
    // картонные коробки, стремянка.
    m.body.kind = Some(2);
    m.body.blob(Vec3::new(3.0, y + 0.55, -1.4), Vec3::new(0.9, 0.6, 0.7), [0.36, 0.50, 0.50], 0.12, 9);
    m.body.kind = Some(0);
    m.body.solid(Vec3::new(2.1, y, -2.1), Vec3::new(3.9, y + 1.1, -0.7));
    m.body.at(Transform::from_translation(Vec3::new(6.8, y + 0.08, -0.8)), |g| {
        g.lathe(Vec3::ZERO, &[(0.25, 0.0), (0.45, 0.0), (0.45, 0.16), (0.25, 0.16)], 18, |_| [0.12, 0.12, 0.13]);
    });
    for k in 0..3 {
        let p = Vec3::new(8.6, y + 0.25 + k as f32 * 0.5, 2.9);
        m.body.rbox_ex(p, Vec3::new(0.34, 0.24, 0.3), 0.05, |_, _| [0.82, 0.78, 0.66], 0.0, None);
        m.glow.beam(p - Vec3::Z * 0.305, Vec3::new(0.25, 0.16, 0.003), [0.10, 0.16, 0.14]);
    }
    m.body.solid(Vec3::new(8.25, y, 2.6), Vec3::new(8.95, y + 1.5, 3.2));
    for (x, z, s, up) in [(3.1f32, 1.6f32, 0.28f32, 0.0f32), (3.6, 1.7, 0.22, 0.0), (3.3, 1.65, 0.18, 0.56), (3.0, 2.3, 0.25, 0.0)] {
        let p = Vec3::new(x, y + up + s, z);
        m.body.rbox_ex(p, Vec3::new(s * 1.2, s, s), 0.02, |q, _| if q.y > s - 0.03 && q.x.abs() < 0.03 { [0.62, 0.50, 0.36] } else { [0.72, 0.57, 0.40] }, 0.0, None);
    }
    m.body.solid(Vec3::new(2.7, y, 1.3), Vec3::new(3.95, y + 0.7, 2.6));
    let lad = Vec3::new(4.6, y, 3.4);
    for sx in [-0.25f32, 0.25] {
        m.body.tube(lad + Vec3::X * sx, lad + Vec3::new(sx, 2.3, 0.35), 0.03, 0.03, 6, METAL, None);
    }
    for k in 1..7 {
        let t = k as f32 / 7.0;
        m.body.tube(lad + Vec3::new(-0.25, 2.3 * t, 0.35 * t), lad + Vec3::new(0.25, 2.3 * t, 0.35 * t), 0.02, 0.02, 5, METAL, None);
    }
    // Балки под крышей и подвесные лампы на них.
    let beam_y = hi.y - 0.12 - 0.16;
    for x in [0.3f32, 4.6, 8.9] {
        let b = Vec3::new(x, beam_y, c.z);
        m.body.beam(b, Vec3::new(0.035, 0.16, h.z - 0.5), METAL_DARK);
        for s in [-1.0f32, 1.0] {
            m.body.beam(b + Vec3::Y * s * 0.15, Vec3::new(0.11, 0.015, h.z - 0.5), METAL_DARK);
        }
    }
    // Кабельный лоток вдоль склада.
    m.body.beam(Vec3::new(c.x, beam_y - 0.4, 3.3), Vec3::new(h.x - 0.6, 0.03, 0.18), [0.40, 0.42, 0.44]);
    m.body.beam(Vec3::new(c.x, beam_y - 0.35, 3.3), Vec3::new(h.x - 0.6, 0.03, 0.12), [0.14, 0.14, 0.15]);
    let lamp_y = y + 3.9;
    for (x, z) in [(0.3f32, -5.4f32), (0.3, 0.8), (4.6, -1.2), (4.6, 2.2), (8.9, -6.4), (8.9, -0.4)] {
        let top = Vec3::new(x, beam_y - 0.16, z);
        let p = Vec3::new(x, lamp_y, z);
        m.body.tube(top, p + Vec3::Y * 0.25, 0.012, 0.012, 4, METAL_DARK, None);
        m.body.lathe(p, &[(0.0, 0.32), (0.09, 0.32), (0.12, 0.25), (0.42, 0.02), (0.46, 0.0), (0.44, -0.02)], 16, |k| if k >= 3 { [0.85, 0.85, 0.80] } else { [0.20, 0.36, 0.34] });
        m.glow.blob(p - Vec3::Y * 0.02, Vec3::new(0.2, 0.12, 0.2), [1.0, 0.95, 0.82], 0.0, 0);
        m.lights.push((p - Vec3::Y * 0.4, Color::srgb(1.0, 0.93, 0.80), 1.5));
    }
    m.body.kind = keep;
}

/// Стеллаж для поддонов: оранжевые стойки, синие балки, на ярусах поддоны с грузом.
/// `at` — середина основания, вдоль x полудлина `half`, полуглубина `depth`.
fn pallet_rack(m: &mut Model, d: &mut Dice, at: Vec3, half: f32, depth: f32, levels: usize) {
    const POST: Rgb = [0.92, 0.48, 0.12];
    const BEAM: Rgb = [0.20, 0.34, 0.66];
    let lvl = 1.05;
    let hgt = levels as f32 * lvl + 0.35;
    let secs = ((half * 2.0) / 1.3).round().max(1.0) as usize;
    let step = half * 2.0 / secs as f32;
    for i in 0..=secs {
        let x = -half + i as f32 * step;
        for s in [-1.0f32, 1.0] {
            let p = at + Vec3::new(x, hgt * 0.5, s * (depth - 0.04));
            m.body.beam(p, Vec3::new(0.04, hgt * 0.5, 0.04), POST);
        }
        // Раскосы рамы.
        for k in 0..(levels * 2) {
            let (y0, y1) = (0.1 + k as f32 * lvl * 0.5, 0.1 + (k + 1) as f32 * lvl * 0.5);
            let (z0, z1) = if k % 2 == 0 { (-depth + 0.04, depth - 0.04) } else { (depth - 0.04, -depth + 0.04) };
            m.body.beam_to(at + Vec3::new(x, y0, z0), at + Vec3::new(x, y1, z1), 0.02, 0.02, POST);
        }
    }
    for k in 0..=levels {
        let yy = 0.12 + k as f32 * lvl;
        for s in [-1.0f32, 1.0] {
            m.body.beam(at + Vec3::new(0.0, yy, s * (depth - 0.04)), Vec3::new(half, 0.05, 0.03), BEAM);
        }
        if k == levels {
            continue;
        }
        for i in 0..secs {
            let x = -half + (i as f32 + 0.5) * step;
            if d.next() < 0.85 {
                pallet(m, d, at + Vec3::new(x, yy + 0.05, 0.0), true);
            }
        }
    }
    m.body.solid(at - Vec3::new(half + 0.05, 0.0, depth), at + Vec3::new(half + 0.05, hgt, depth));
}

/// Поддон (0,8×0,8) с грузом или пустой: плёнка, коробки или бочонки.
fn pallet(m: &mut Model, d: &mut Dice, at: Vec3, load: bool) {
    let p = at + Vec3::Y * 0.07;
    m.body.rbox_ex(p + Vec3::Y * 0.05, Vec3::new(0.4, 0.02, 0.4), 0.005, |_, _| [0.66, 0.52, 0.36], 0.0, None);
    for s in [-1.0f32, 0.0, 1.0] {
        m.body.rbox_ex(p + Vec3::new(s * 0.33, -0.02, 0.0), Vec3::new(0.05, 0.05, 0.4), 0.005, |_, _| [0.56, 0.43, 0.30], 0.0, None);
    }
    if !load {
        return;
    }
    let top = p.y + 0.07;
    let kind = (d.next() * 3.0) as usize;
    let hgt = d.range(0.35, 0.7);
    match kind {
        0 => {
            // Груз в плёнке.
            let c = Vec3::new(p.x, top + hgt * 0.5, p.z);
            m.body.rbox_ex(c, Vec3::new(0.38, hgt * 0.5, 0.38), 0.05, |q, _| if (q.y * 6.0).fract().abs() < 0.15 { [0.70, 0.74, 0.76] } else { [0.82, 0.85, 0.87] }, 0.0, None);
        }
        1 => {
            // Коробки стопкой.
            for (dx, dz, lvl) in [(-0.19f32, -0.19f32, 0), (0.19, -0.19, 0), (-0.19, 0.19, 0), (0.19, 0.19, 0), (0.0, 0.0, 1)] {
                let s = 0.18;
                if lvl == 1 && d.next() < 0.4 {
                    continue;
                }
                let c = Vec3::new(p.x + dx, top + s + lvl as f32 * 2.0 * s, p.z + dz);
                m.body.rbox_ex(c, Vec3::splat(s - 0.005), 0.015, |q, _| if q.y > s - 0.03 && q.x.abs() < 0.025 { [0.60, 0.48, 0.34] } else { [0.72, 0.57, 0.40] }, 0.0, None);
            }
        }
        _ => {
            // Бочонки.
            let col = if d.next() < 0.5 { [0.20, 0.36, 0.62] } else { [0.25, 0.45, 0.30] };
            for (dx, dz) in [(-0.19f32, -0.19f32), (0.19, -0.19), (-0.19, 0.19), (0.19, 0.19)] {
                let c = Vec3::new(p.x + dx, top, p.z + dz);
                m.body.lathe(c, &[(0.0, 0.0), (0.17, 0.0), (0.18, 0.04), (0.18, 0.44), (0.16, 0.48), (0.0, 0.48)], 12, |_| col);
            }
        }
    }
}

/// Ручная тележка для поддонов: вилы и ручка.
fn pallet_jack(m: &mut Model, at: Vec3) {
    const RED: Rgb = [0.78, 0.18, 0.14];
    for s in [-1.0f32, 1.0] {
        m.body.beam(at + Vec3::new(s * 0.2, 0.06, -0.1), Vec3::new(0.08, 0.03, 0.55), RED);
    }
    m.body.rbox_ex(at + Vec3::new(0.0, 0.2, 0.5), Vec3::new(0.3, 0.14, 0.1), 0.03, |_, _| RED, 0.0, None);
    m.body.tube(at + Vec3::new(0.0, 0.3, 0.55), at + Vec3::new(0.0, 1.1, 0.85), 0.025, 0.025, 6, METAL_DARK, None);
    m.body.tube(at + Vec3::new(-0.15, 1.1, 0.85), at + Vec3::new(0.15, 1.1, 0.85), 0.025, 0.025, 6, METAL_DARK, None);
    m.body.solid(at - Vec3::new(0.3, 0.0, 0.65), at + Vec3::new(0.3, 0.4, 0.62));
}

/// Стеллаж: середина основания `at`, вдоль `along`, полудлина `half`, полуглубина `depth`,
/// высота `hgt`, полок `levels`; на полках коробки и банки случайно.
#[allow(clippy::too_many_arguments)]
fn shelf(m: &mut Model, d: &mut Dice, at: Vec3, along: Vec3, half: f32, depth: f32, hgt: f32, levels: usize) {
    let across = Vec3::Y.cross(along);
    for s in [-1.0f32, 1.0] {
        for t in [-1.0f32, 1.0] {
            let p = at + along * (s * (half - 0.03)) + across * (t * (depth - 0.03));
            m.body.tube(p, p + Vec3::Y * hgt, 0.025, 0.025, 6, METAL_DARK, None);
        }
    }
    let ext = along.abs() * half + across.abs() * depth;
    for k in 0..levels {
        let y = 0.15 + k as f32 * (hgt - 0.2) / (levels.max(2) - 1) as f32;
        m.body.rbox_ex(at + Vec3::Y * y, ext + Vec3::Y * 0.02, 0.01, |_, _| [0.46, 0.48, 0.50], 0.0, None);
        let mut u = -half + 0.12;
        while u < half - 0.2 {
            let w = d.range(0.12, 0.28);
            if d.next() < 0.75 && k + 1 < levels.max(2) || levels == 2 && k == 1 && d.next() < 0.8 {
                let hh = d.range(0.08, 0.2);
                let col = [[0.62, 0.48, 0.34], [0.80, 0.76, 0.64], [0.36, 0.55, 0.56], [0.75, 0.30, 0.22], [0.40, 0.42, 0.44]][(d.next() * 5.0) as usize % 5];
                let p = at + along * (u + w) + Vec3::Y * (y + 0.02 + hh);
                m.body.rbox_ex(p, along.abs() * w * 0.9 + across.abs() * (depth * d.range(0.5, 0.85)) + Vec3::Y * hh, 0.02, |_, _| col, 0.0, None);
            }
            u += w * 2.0 + 0.04;
        }
    }
    m.body.solid(at - ext, at + ext + Vec3::Y * hgt);
}

/// Винтовая лестница в правом углу служебного зала: 30 ступеней на 2,5 оборота вокруг
/// столба, от пола до склада; столбики и поручень по краю. Ступени — коробки в реестре.
fn spiral(m: &mut Model) {
    use std::f32::consts::PI;
    let base = Vec3::new(STAIR.x, FLOOR, STAIR.y);
    let n = 30;
    let rise = (STORE_FLOOR - FLOOR) / n as f32;
    let tall = STORE_FLOOR - FLOOR + 1.0;
    m.body.tube(base, base + Vec3::Y * tall, 0.13, 0.13, 14, [0.86, 0.88, 0.88], None);
    m.body.solid(base - Vec3::new(0.13, 0.0, 0.13), base + Vec3::new(0.13, tall, 0.13));
    let mut rail = Vec::new();
    for k in 0..n {
        let a = PI + k as f32 * (PI / 6.0);
        let top = FLOOR + (k + 1) as f32 * rise;
        let dir = Vec3::new(a.cos(), 0.0, a.sin());
        m.body.at(Transform::from_translation(base + dir * 0.7 + Vec3::Y * (top - FLOOR - 0.035)).with_rotation(Quat::from_rotation_y(-a)), |g| {
            g.rbox_ex(Vec3::ZERO, Vec3::new(0.56, 0.035, 0.3), 0.02, |_, nn| if nn.y > 0.5 { [0.55, 0.58, 0.60] } else { [0.36, 0.38, 0.40] }, 0.0, None);
        });
        let p = base + dir * 0.75;
        m.body.solid(Vec3::new(p.x - 0.32, top - 0.1, p.z - 0.32), Vec3::new(p.x + 0.32, top, p.z + 0.32));
        let o = base + dir * 1.2 + Vec3::Y * (top - FLOOR);
        m.body.tube(o, o + Vec3::Y * 0.92, 0.018, 0.018, 5, METAL_DARK, None);
        // Ограда по краю: столбики-коробки чаще шага игрока (внизу вход, наверху выход свободны).
        if (2..28).contains(&k) {
            for f in [0.0f32, 0.5] {
                let fd = Vec3::new((a + f * PI / 6.0).cos(), 0.0, (a + f * PI / 6.0).sin());
                let q = base + fd * 1.22;
                m.body.solid(Vec3::new(q.x - 0.09, top - 0.1, q.z - 0.09), Vec3::new(q.x + 0.09, top + 1.3, q.z + 0.09));
            }
        }
        rail.push(o + Vec3::Y * 0.95);
    }
    m.body.rope(&rail, 0.035, TEAL);
    let mid: Vec<Vec3> = rail.iter().map(|p| *p - Vec3::Y * 0.47).collect();
    m.body.rope(&mid, 0.02, METAL_DARK);
}

/// Балкон там, где правый блок отступает назад: настил на крыше нижнего этажа,
/// перила со стеклом, стеклянная дверь в блок, столик, стулья, куст.
fn balcony(m: &mut Model) {
    let (c, h, _) = RIGHT;
    let wall = c.z + h.z;
    let y = WALL_H + 0.6;
    let (x0, x1, z1) = (-1.2f32, HX + 0.2, HZ + 0.3);
    // Деревянный настил.
    let deck = Vec3::new((x0 + x1) * 0.5, y + 0.04, (wall + z1) * 0.5);
    m.body.rbox_ex(deck, Vec3::new((x1 - x0) * 0.5, 0.04, (z1 - wall) * 0.5), 0.03, |p, _| if (p.x * 3.0).fract().abs() < 0.08 { shade(WOOD, 0.8) } else { WOOD }, 0.0, None);
    // Перила: столбики, поручень и прозрачное стекло между ними (спереди и справа).
    m.glass.kind = Some(0);
    let rail = 1.05;
    let post = |m: &mut Model, p: Vec3| {
        m.body.tube(p, p + Vec3::Y * rail, 0.04, 0.04, 8, [0.88, 0.90, 0.90], None);
    };
    let runs = [(Vec3::new(x0, y, z1), Vec3::new(x1, y, z1)), (Vec3::new(x1, y, z1), Vec3::new(x1, y, wall + 0.2))];
    for (a, b) in runs {
        let len = a.distance(b);
        let n = (len / 1.4).ceil() as usize;
        for k in 0..=n {
            post(m, a.lerp(b, k as f32 / n as f32));
        }
        m.body.tube(a + Vec3::Y * rail, b + Vec3::Y * rail, 0.05, 0.05, 8, [0.88, 0.90, 0.90], None);
        let mid = (a + b) * 0.5 + Vec3::Y * (rail * 0.5);
        let half = ((b - a).abs() * 0.5 + Vec3::splat(0.012)).with_y(rail * 0.42);
        m.glass.rbox_ex(mid, half, 0.01, |_, _| [0.55, 0.78, 0.86], 0.0, None);
        m.body.solid(a.min(b) - Vec3::new(0.05, 0.0, 0.05), a.max(b) + Vec3::new(0.05, rail, 0.05));
    }
    // Стеклянная дверь в правый блок со скруглённой рамой (за ней — нарисованная комната).
    m.glass.kind = Some(1);
    let door = Vec3::new(0.6, y + 1.15, wall);
    m.body.rbox_ex(door, Vec3::new(0.72, 1.17, 0.08), 0.25, |_, _| FRAME, 0.0, None);
    let from = m.glass.verts();
    m.glass.rbox_ex(door + Vec3::Z * 0.03, Vec3::new(0.58, 1.03, 0.07), 0.2, |_, _| [0.45, 0.70, 0.82], 0.0, None);
    let (side, up) = window_axes(Vec3::Z);
    m.glass.plane_uv(from, door, side, up);
    m.body.beam(door + Vec3::new(0.0, 0.0, 0.11), Vec3::new(0.02, 1.03, 0.01), FRAME);
    // Столик, два стула, куст в кадке.
    let t = Vec3::new(3.4, y + 0.08, (wall + z1) * 0.5);
    m.body.lathe(t, &[(0.0, 0.0), (0.22, 0.0), (0.05, 0.05), (0.05, 0.7), (0.42, 0.72), (0.42, 0.76), (0.0, 0.77)], 18, |k| if k >= 4 { WHITE_PANEL } else { METAL });
    for dx in [-0.75f32, 0.75] {
        let ch = t + Vec3::X * dx;
        m.body.rbox_ex(ch + Vec3::Y * 0.42, Vec3::new(0.22, 0.04, 0.22), 0.04, |_, _| TEAL, 0.0, None);
        m.body.rbox_ex(ch + Vec3::new(dx.signum() * 0.2, 0.7, 0.0), Vec3::new(0.03, 0.26, 0.2), 0.03, |_, _| TEAL, 0.0, None);
        for (sx, sz) in [(-0.17f32, -0.17f32), (0.17, -0.17), (-0.17, 0.17), (0.17, 0.17)] {
            m.body.tube(ch + Vec3::new(sx, 0.0, sz), ch + Vec3::new(sx, 0.4, sz), 0.015, 0.015, 5, METAL_DARK, None);
        }
    }
    let pot = Vec3::new(x1 - 0.6, y + 0.08, wall + 0.6);
    m.body.rbox_ex(pot + Vec3::Y * 0.3, Vec3::new(0.38, 0.3, 0.38), 0.15, |_, _| WHITE_PANEL, 0.0, None);
    bush(&mut m.body, pot + Vec3::Y * 0.85, 0.45, 11);
}

/// Чёрная техника на крышах: кондиционеры с вентиляторами, щиток, воздуховод,
/// вытяжки, мачта с антеннами и огнём, тарелка на левом блоке.
fn roof_tech(m: &mut Model) {
    const BLACK: Rgb = [0.09, 0.09, 0.10];
    const DARK: Rgb = [0.17, 0.18, 0.19];
    let (c, h, r) = RIGHT;
    let roof = c.y + h.y;
    black_roof(m, RIGHT);
    black_roof(m, LEFT);
    for (x, z) in [(6.6f32, -1.1f32), (6.6, -2.9)] {
        radiator(m, Vec3::new(x, roof, z), 1.5);
    }
    pipes(m, roof, c, h, r);
    ladder(m, roof);
    noob_crate(m, NOOB_CRATE);
    for x in [0.4f32, 2.8] {
        let u = Vec3::new(x, roof + 0.55, 1.6);
        m.body.rbox_ex(u, Vec3::new(1.0, 0.55, 0.8), 0.12, |p, _| if (p.x * 8.0).fract().abs() < 0.2 && p.z > 0.7 { DARK } else { BLACK }, 0.0, None);
        m.body.lathe(u + Vec3::Y * 0.55, &[(0.0, 0.02), (0.55, 0.02), (0.6, 0.0), (0.6, 0.06), (0.0, 0.06)], 18, |k| if k < 2 { DARK } else { BLACK });
        for k in 0..3 {
            let a = k as f32 / 3.0 * TAU;
            m.body.beam(u + Vec3::new(a.cos() * 0.25, 0.6, a.sin() * 0.25), Vec3::new(0.22, 0.01, 0.06), [0.25, 0.26, 0.27]);
        }
    }
    // Воздуховод от кондиционера к маленькому блоку: лежит на крыше на подкладках, со
    // скруглённым поворотом, конец уходит в стену блока (раньше висел дугой в воздухе).
    let (tc, th, _) = TOP;
    let dy = roof + 0.25;
    let (dx, dz, wall) = (2.8f32, -6.2f32, tc.x - th.x + 0.05);
    let mut duct = vec![Vec3::new(dx, dy, 0.85), Vec3::new(dx, dy, dz + 0.6)];
    for k in 1..=5 {
        let a = k as f32 / 6.0 * FRAC_PI_2;
        duct.push(Vec3::new(dx + 0.6 - 0.6 * a.cos(), dy, dz + 0.6 - 0.6 * a.sin()));
    }
    duct.push(Vec3::new(dx + 0.6, dy, dz));
    duct.push(Vec3::new(wall, dy, dz));
    m.body.rope(&duct, 0.22, DARK);
    for z in [0.0f32, -2.0, -4.0] {
        m.body.beam(Vec3::new(dx, roof + 0.04, z), Vec3::new(0.3, 0.04, 0.08), BLACK);
    }
    m.body.lathe(Vec3::new(wall - 0.08, dy, dz), &[(0.27, -0.04), (0.27, 0.04)], 14, |_| BLACK);
    // Щиток с трубами у правого края.
    let b = Vec3::new(c.x + h.x - 1.6, roof + 0.5, 1.2);
    m.body.rbox_ex(b, Vec3::new(0.5, 0.5, 1.1), 0.08, |_, _| BLACK, 0.0, None);
    for dz in [-0.6f32, 0.0, 0.6] {
        m.body.tube(b + Vec3::new(-0.5, -0.1, dz), b + Vec3::new(-1.4, -0.1, dz), 0.06, 0.06, 8, DARK, None);
        m.body.tube(b + Vec3::new(-1.4, -0.1, dz), b + Vec3::new(-1.4, -0.5, dz), 0.06, 0.06, 8, DARK, None);
    }
    m.glow.beam(b + Vec3::new(-0.51, 0.25, -0.7), Vec3::new(0.005, 0.03, 0.03), [0.3, 1.0, 0.4]);
    m.glow.beam(b + Vec3::new(-0.51, 0.25, -0.55), Vec3::new(0.005, 0.03, 0.03), [1.0, 0.3, 0.2]);
    // Вытяжки-грибки.
    for (x, z) in [(9.6f32, -2.2f32), (-0.6, -2.5), (2.0, -7.6)] {
        let p = Vec3::new(x, roof, z);
        m.body.tube(p, p + Vec3::Y * 0.9, 0.16, 0.16, 12, BLACK, None);
        m.body.lathe(p + Vec3::Y * 0.9, &[(0.0, 0.0), (0.32, 0.0), (0.3, 0.12), (0.0, 0.22)], 12, |_| DARK);
    }
    // Мачта с антеннами и красным огнём.
    // Стоит так, чтобы растяжки опирались на ровную крышу, а не висели за скруглённым краем.
    let mast = Vec3::new(0.0, roof, -6.8);
    m.body.tube(mast, mast + Vec3::Y * 4.5, 0.09, 0.05, 8, BLACK, None);
    for k in 0..3 {
        let y = 1.8 + k as f32 * 1.0;
        m.body.tube(mast + Vec3::new(-0.6 + k as f32 * 0.1, y, 0.0), mast + Vec3::new(0.6 - k as f32 * 0.1, y, 0.0), 0.025, 0.025, 6, BLACK, None);
    }
    for a in [0.0f32, 2.1, 4.2] {
        let foot = mast + Vec3::new(a.cos() * 1.4, 0.07, a.sin() * 1.4);
        m.body.tube(mast + Vec3::Y * 2.4, foot, 0.018, 0.018, 6, DARK, None);
        // Анкер на крыше: пластина с проушиной.
        m.body.beam(foot - Vec3::Y * 0.03, Vec3::new(0.09, 0.02, 0.09), BLACK);
    }
    m.glow.blob(mast + Vec3::Y * 4.6, Vec3::splat(0.1), [1.0, 0.15, 0.1], 0.0, 0);
    // Тарелка на левом блоке и чёрный ящик рядом.
    let (c, h, _) = LEFT;
    let top = Vec3::new(c.x + 0.6, c.y + h.y, c.z - 1.5);
    m.body.tube(top, top + Vec3::Y * 0.7, 0.07, 0.07, 8, BLACK, None);
    m.body.at(Transform::from_translation(top + Vec3::Y * 0.7).with_rotation(Quat::from_rotation_x(-0.8)), |g| {
        g.lathe(Vec3::ZERO, &[(0.0, 0.0), (0.35, 0.04), (0.8, 0.2), (0.95, 0.34), (0.9, 0.36), (0.0, 0.1)], 22, |_| DARK);
        g.tube(Vec3::Y * 0.1, Vec3::Y * 0.8, 0.025, 0.025, 6, BLACK, None);
    });
    m.body.rbox_ex(Vec3::new(c.x - 1.0, c.y + h.y + 0.4, c.z + 1.8), Vec3::new(0.7, 0.4, 0.5), 0.1, |_, _| BLACK, 0.0, None);
}

/// Ржавая лестница: два прута-тетивы от земли до перил над крышей, перекладины через 30 см,
/// кронштейны к стене блока. Цвет каждого прутка чуть свой — пятна ржавчины.
fn ladder(m: &mut Model, roof: f32) {
    const RUST: [Rgb; 4] = [[0.42, 0.20, 0.09], [0.52, 0.27, 0.12], [0.34, 0.16, 0.08], [0.47, 0.31, 0.18]];
    let z = LADDER_Z;
    let top = roof + 1.0;
    for (k, s) in [-1.0f32, 1.0].into_iter().enumerate() {
        let x = LADDER_X + s * LADDER_HALF;
        // Тетива кусками разного оттенка (ржавчина пятнами).
        let mut y = -0.4;
        let mut i = k;
        while y < top {
            let y1 = (y + 1.3).min(top);
            m.body.tube(Vec3::new(x, y, z), Vec3::new(x, y1, z), 0.03, 0.03, 6, RUST[i % 4], None);
            y = y1;
            i += 1;
        }
        // Перила: загибаются над краем на крышу.
        m.body.tube(Vec3::new(x, top, z), Vec3::new(x, top + 0.1, z + 0.35), 0.03, 0.03, 6, RUST[(k + 1) % 4], None);
        m.body.tube(Vec3::new(x, top + 0.1, z + 0.35), Vec3::new(x, roof + 0.05, z + 0.9), 0.03, 0.03, 6, RUST[(k + 2) % 4], None);
        // Кронштейны к стене блока (снизу стены нет — там навес над нижним этажом).
        let mut b = RIGHT.0.y - RIGHT.1.y + 1.0;
        while b < roof {
            m.body.tube(Vec3::new(x, b, z), Vec3::new(x, b, z + 0.22), 0.02, 0.02, 4, RUST[2], None);
            b += 2.0;
        }
    }
    let mut y = 0.0;
    let mut i = 0;
    while y < top - 0.1 {
        m.body.tube(Vec3::new(LADDER_X - LADDER_HALF, y, z), Vec3::new(LADDER_X + LADDER_HALF, y, z), 0.018, 0.018, 5, RUST[(i * 7 + 3) % 4], None);
        y += 0.3;
        i += 1;
    }
}

/// Стоит ли игрок у лестницы главного корпуса (ноги в `p`): тогда высота, выше которой
/// лезть уже некуда (ноги на уровне крыши — шаг вперёд на крышу), и направление к стене.
pub fn ladder_top(p: Vec3) -> Option<(f32, Vec3)> {
    let roof = RIGHT.0.y + RIGHT.1.y;
    super::sites::all().into_iter().filter(|s| s.kind == super::sites::Kind::Hq).find_map(|s| {
        let l = s.rot().inverse() * (p - s.origin());
        let near = (l.x - LADDER_X).abs() < LADDER_HALF + 0.25 && l.z < LADDER_Z + 0.25 && l.z > LADDER_Z - 0.75 && l.y > -0.6 && l.y < roof + 0.4;
        near.then(|| (s.origin().y + roof + 0.15, s.rot() * Vec3::Z))
    })
}

/// Чёрное покрытие плоской крыши блока (листы со швами, вид 8).
fn black_roof(m: &mut Model, block: (Vec3, Vec3, f32)) {
    let (c, h, r) = block;
    let keep = m.body.kind;
    m.body.kind = Some(8);
    face_panel(&mut m.body, c + Vec3::Y * (h.y + 0.03), Vec3::X, Vec3::Z, Vec3::Y, h.x - r + 0.08, h.z - r + 0.08, 0.04, &[], ROOF_BLACK);
    m.body.kind = keep;
}

/// Радиатор (конденсатор) на крыше: рама, рёбра по бокам, вентиляторы сверху.
/// `at` — середина основания, вдоль x полудлина `hx`.
fn radiator(m: &mut Model, at: Vec3, hx: f32) {
    const FRAME_BLACK: Rgb = [0.08, 0.08, 0.09];
    const FIN: Rgb = [0.30, 0.31, 0.33];
    let (hy, hz) = (0.5, 0.5);
    let c = at + Vec3::Y * (hy + 0.15);
    for sx in [-1.0f32, 1.0] {
        for sz in [-1.0f32, 1.0] {
            m.body.beam(at + Vec3::new(sx * (hx - 0.06), 0.08, sz * (hz - 0.06)), Vec3::new(0.05, 0.08, 0.05), FRAME_BLACK);
            m.body.beam(c + Vec3::new(sx * (hx - 0.03), 0.0, sz * (hz - 0.03)), Vec3::new(0.035, hy, 0.035), FRAME_BLACK);
        }
    }
    for s in [-1.0f32, 1.0] {
        m.body.rbox_ex(c + Vec3::Y * s * (hy - 0.04), Vec3::new(hx, 0.04, hz), 0.02, |_, _| FRAME_BLACK, 0.0, None);
    }
    m.body.beam(c, Vec3::new(hx - 0.06, hy - 0.06, hz - 0.12), [0.04, 0.04, 0.05]);
    let mut x = -hx + 0.08;
    while x < hx - 0.06 {
        for s in [-1.0f32, 1.0] {
            m.body.beam(c + Vec3::new(x, 0.0, s * (hz - 0.06)), Vec3::new(0.012, hy - 0.08, 0.05), FIN);
        }
        x += 0.075;
    }
    let n = (hx / 0.75).round().max(1.0) as usize;
    for i in 0..n {
        let f = c + Vec3::new(-hx + (i as f32 + 0.5) * (2.0 * hx / n as f32), hy, 0.0);
        m.body.lathe(f, &[(0.36, 0.0), (0.42, 0.0), (0.42, 0.1), (0.36, 0.1), (0.36, 0.0)], 18, |_| FRAME_BLACK);
        m.body.lathe(f, &[(0.0, 0.0), (0.36, 0.0), (0.36, 0.01), (0.0, 0.01)], 18, |_| [0.03, 0.03, 0.04]);
        for k in 0..4 {
            let a = k as f32 * FRAC_PI_2 + i as f32 * 0.4;
            m.body.at(Transform::from_translation(f + Vec3::Y * 0.04).with_rotation(Quat::from_rotation_y(a) * Quat::from_rotation_x(0.35)), |g| {
                g.beam(Vec3::new(0.18, 0.0, 0.0), Vec3::new(0.16, 0.008, 0.06), [0.22, 0.23, 0.24]);
            });
        }
        m.body.lathe(f + Vec3::Y * 0.02, &[(0.0, 0.0), (0.07, 0.0), (0.07, 0.05), (0.0, 0.06)], 10, |_| FRAME_BLACK);
        for s in [-1.0f32, 1.0] {
            m.body.beam(f + Vec3::new(0.0, 0.1, s * 0.15), Vec3::new(0.4, 0.008, 0.008), [0.20, 0.21, 0.22]);
            m.body.beam(f + Vec3::new(s * 0.15, 0.1, 0.0), Vec3::new(0.008, 0.008, 0.4), [0.20, 0.21, 0.22]);
        }
    }
    m.body.solid(at - Vec3::new(hx, 0.0, hz), at + Vec3::new(hx, hy * 2.0 + 0.3, hz));
}

/// Трубы по крыше: три трубы на опорах вдоль переднего края, поворачивают назад
/// и уходят вверх стояками с колпаками.
fn pipes(m: &mut Model, roof: f32, c: Vec3, h: Vec3, r: f32) {
    const PIPE: [Rgb; 3] = [[0.10, 0.10, 0.11], [0.16, 0.17, 0.18], [0.20, 0.38, 0.38]];
    let x0 = c.x - (h.x - r) + 0.5;
    for (i, rad) in [0.09f32, 0.07, 0.06].into_iter().enumerate() {
        let z = 3.1 - i as f32 * 0.22;
        let y = roof + 0.32 + i as f32 * 0.02;
        let xe = 10.25 - i as f32 * 0.22;
        let col = PIPE[i];
        let pts = [Vec3::new(x0, roof, z), Vec3::new(x0, y, z), Vec3::new(xe, y, z), Vec3::new(xe, y, -0.9 + i as f32 * 0.3), Vec3::new(xe, y + 1.1 + i as f32 * 0.25, -0.9 + i as f32 * 0.3)];
        for w in pts.windows(2) {
            m.body.tube(w[0], w[1], rad, rad, 10, col, None);
        }
        for p in &pts[1..4] {
            m.body.blob(*p, Vec3::splat(rad * 1.25), col, 0.0, 0);
        }
        let top = pts[4];
        m.body.lathe(top, &[(0.0, 0.0), (rad * 2.2, 0.02), (rad * 2.0, 0.1), (0.0, 0.16)], 10, |_| [0.08, 0.08, 0.09]);
        // Фланцы через равные промежутки.
        let mut x = x0 + 1.0;
        while x < xe - 0.4 {
            m.body.lathe(Vec3::new(x, y, z), &[(rad * 1.35, -0.03), (rad * 1.35, 0.03)], 10, |_| [0.06, 0.06, 0.07]);
            x += 2.0;
        }
    }
    // Опоры под трубами.
    let mut x = x0 + 0.6;
    while x < 10.0 {
        m.body.beam(Vec3::new(x, roof + 0.13, 2.88), Vec3::new(0.04, 0.13, 0.04), [0.08, 0.08, 0.09]);
        m.body.beam(Vec3::new(x, roof + 0.22, 2.88), Vec3::new(0.05, 0.02, 0.38), [0.08, 0.08, 0.09]);
        x += 1.6;
    }
    m.body.solid(Vec3::new(x0 - 0.1, roof, 2.55), Vec3::new(10.4, roof + 0.45, 3.25));
}

/// Пасхалка на крыше: большой серый сколоченный ящик (доски с щелями, раскосы, гвозди),
/// доверху набитый нубами (отсылка); крышка прислонена, рядом лом.
fn noob_crate(m: &mut Model, at: Vec3) {
    const PLANK: Rgb = [0.56, 0.57, 0.56];
    const PLANK_DARK: Rgb = [0.44, 0.45, 0.45];
    const NAIL: Rgb = [0.16, 0.16, 0.17];
    let keep = m.body.kind;
    m.body.kind = Some(1);
    let (hx, hy, hz, t) = (1.3f32, 0.7f32, 1.0f32, 0.05f32);
    let c = at + Vec3::Y * hy;
    // Дно.
    m.body.rbox_ex(c - Vec3::Y * (hy - t), Vec3::new(hx, t, hz), 0.01, |_, _| PLANK_DARK, 0.0, None);
    // Стенки из досок с щелями: 4 доски по высоте.
    let boards = 4;
    let bh = (2.0 * hy) / boards as f32;
    for k in 0..boards {
        let y = -hy + bh * (k as f32 + 0.5);
        let shade_k = [1.0f32, 0.93, 0.97, 0.9][k % 4];
        let col = shade(PLANK, shade_k);
        for s in [-1.0f32, 1.0] {
            m.body.rbox_ex(c + Vec3::new(0.0, y, s * (hz - t)), Vec3::new(hx, bh * 0.5 - 0.015, t), 0.01, |_, _| col, 0.0, None);
            m.body.rbox_ex(c + Vec3::new(s * (hx - t), y, 0.0), Vec3::new(t, bh * 0.5 - 0.015, hz - 2.0 * t), 0.01, |_, _| col, 0.0, None);
        }
    }
    // Угловые бруски и раскосы снаружи, на них гвозди.
    for sx in [-1.0f32, 1.0] {
        for sz in [-1.0f32, 1.0] {
            m.body.rbox_ex(c + Vec3::new(sx * (hx + 0.02), 0.0, sz * (hz + 0.02)), Vec3::new(0.07, hy + 0.02, 0.07), 0.01, |_, _| PLANK_DARK, 0.0, None);
        }
    }
    for s in [-1.0f32, 1.0] {
        // Длинные стенки: раскос из угла в угол.
        let z = s * (hz + 0.06);
        let (a, b) = (c + Vec3::new(-hx + 0.08, -hy + 0.08, z), c + Vec3::new(hx - 0.08, hy - 0.08, z));
        m.body.beam_to(a, b, 0.12, 0.04, PLANK_DARK);
        // Короткие стенки: перекладина посередине.
        m.body.rbox_ex(c + Vec3::new(s * (hx + 0.06), 0.0, 0.0), Vec3::new(0.03, 0.07, hz), 0.01, |_, _| PLANK_DARK, 0.0, None);
        // Гвозди по краям досок.
        for k in 0..boards {
            let y = -hy + bh * (k as f32 + 0.5);
            for sx in [-1.0f32, 1.0] {
                m.body.beam(c + Vec3::new(sx * (hx - 0.12), y, s * (hz + 0.003)), Vec3::new(0.012, 0.012, 0.004), NAIL);
                m.body.beam(c + Vec3::new(s * (hx + 0.003), y, sx * (hz - 0.12)), Vec3::new(0.004, 0.012, 0.012), NAIL);
            }
        }
    }
    // Крышка, прислонённая к короткой стенке, и лом рядом.
    m.body.at(Transform::from_translation(c + Vec3::new(-hx - 0.45, -0.02, 0.0)).with_rotation(Quat::from_rotation_z(-0.35)), |g| {
        for k in 0..5 {
            let z = -hz + (k as f32 + 0.5) * (2.0 * hz / 5.0);
            g.rbox_ex(Vec3::new(0.0, 0.0, z), Vec3::new(0.035, hy, hz / 5.0 - 0.012), 0.01, |_, _| shade(PLANK, [1.0, 0.92, 0.97, 0.9, 0.95][k]), 0.0, None);
        }
        for y in [-0.45f32, 0.45] {
            g.rbox_ex(Vec3::new(-0.06, y, 0.0), Vec3::new(0.03, 0.07, hz - 0.05), 0.01, |_, _| PLANK_DARK, 0.0, None);
        }
    });
    m.body.kind = keep;
    let bar = at + Vec3::new(-hx - 0.3, 0.04, hz + 0.45);
    m.body.tube(bar, bar + Vec3::new(1.3, 0.0, -0.25), 0.025, 0.025, 6, [0.55, 0.12, 0.10], None);
    m.body.tube(bar, bar + Vec3::new(-0.12, 0.0, 0.1), 0.025, 0.02, 6, [0.55, 0.12, 0.10], None);
    m.body.solid(at - Vec3::new(hx + 0.1, 0.0, hz + 0.1), at + Vec3::new(hx + 0.1, 2.0 * hy, hz + 0.1));
    // Куча нубов горкой: падают по одному, ближе к середине; каждый ложится на тех,
    // кто уже лежит (карта высот), и наклоняется по их склону. Одинаково в каждом мире.
    let s: f32 = 0.2;
    let mut d = Dice::new(0x0B0B);
    let mid = 2.6 * s;
    let floor = at.y + 2.0 * t;
    let (ix, iz) = (hx - 2.0 * t, hz - 2.0 * t);
    // Карта высот верха кучи: клетки по 8 см.
    let cell = 0.08;
    let (gx, gz) = ((2.0 * ix / cell) as usize, (2.0 * iz / cell) as usize);
    let mut hmap = vec![floor; gx * gz];
    let idx = |x: f32, z: f32| -> Option<usize> {
        let (i, j) = (((x + ix) / cell).floor(), ((z + iz) / cell).floor());
        (i >= 0.0 && j >= 0.0 && (i as usize) < gx && (j as usize) < gz).then(|| j as usize * gx + i as usize)
    };
    // Лёжа нуб занимает: вдоль роста 5,16·s, поперёк по рукам 4,04·s, толщина 1·s.
    let (len, wid, thick) = (5.16 * s, 4.04 * s, 1.0 * s);
    for _ in 0..34 {
        let yaw = d.range(0.0, TAU);
        let (cy, sy) = (yaw.cos(), yaw.sin());
        // Точка рамки (u поперёк, v вдоль роста, голова на −v) в осях ящика.
        let at_uv = |x: f32, z: f32, u: f32, v: f32| (x + u * cy + v * sy, z - u * sy + v * cy);
        let reach = 0.5 * (len * len + wid * wid).sqrt() * 0.75;
        // Средние высоты под нубом: голова, ноги, левый, правый край, весь.
        let probe = |x: f32, z: f32, hmap: &[f32]| {
            let mut sum = [0.0f32; 5];
            let mut n = [0.0f32; 5];
            for a in 0..7 {
                for b in 0..7 {
                    let (u, v) = ((a as f32 / 6.0 - 0.5) * wid, (b as f32 / 6.0 - 0.5) * len);
                    let (px, pz) = at_uv(x, z, u, v);
                    let h = idx(px, pz).map(|k| hmap[k]).unwrap_or(floor);
                    for (i, on) in [b <= 1, b >= 5, a <= 1, a >= 5, true].into_iter().enumerate() {
                        if on {
                            sum[i] += h;
                            n[i] += 1.0;
                        }
                    }
                }
            }
            let m = |i: usize| sum[i] / n[i];
            (m(0), m(1), m(2), m(3), m(4))
        };
        // Из восьми мест падения — самое низкое (куча оседает, а не растёт столбом);
        // к середине допускается выше на 0,4 м — так выходит горка.
        let mut best = None;
        let mut best_cost = f32::MAX;
        for _ in 0..8 {
            let x = d.range(-ix + reach, ix - reach);
            let z = d.range(-iz + reach * 0.8, iz - reach * 0.8);
            let h = probe(x, z, &hmap);
            let edge = (x / ix).abs().max((z / iz).abs()).min(1.0);
            let cost = h.4 - 0.4 * (1.0 - edge);
            if cost < best_cost {
                best_cost = cost;
                best = Some((x, z, h));
            }
        }
        let Some((x, z, (hh, hf, hl, hr, hmax))) = best else { continue };
        // Наклон по склону (не круче ~30°), середина — чтобы не проваливался.
        let pitch = ((hh - hf) / len).atan().clamp(-0.4, 0.4);
        let roll = ((hr - hl) / wid).atan().clamp(-0.4, 0.4);
        let hc = hmax;
        let flat = if d.next() < 0.55 { Quat::from_rotation_x(-FRAC_PI_2) } else { Quat::from_rotation_x(FRAC_PI_2) * Quat::from_rotation_y(std::f32::consts::PI) };
        let rot = Quat::from_rotation_y(yaw) * Quat::from_rotation_x(pitch) * Quat::from_rotation_z(roll) * flat;
        let centre = Vec3::new(at.x + x, hc + thick * 0.5, at.z + z);
        let dark = 0.55 + 0.45 * ((hc - floor) / 1.6).clamp(0.0, 1.0);
        noob(m, centre - rot * Vec3::Y * mid, rot, s, dark);
        // Верх нового нуба — в карту высот: под ним всё поднимается на его толщину.
        let steps = 14;
        let mut cells = Vec::new();
        for a in 0..=steps {
            for b in 0..=steps {
                let (u, v) = ((a as f32 / steps as f32 - 0.5) * wid, (b as f32 / steps as f32 - 0.5) * len);
                let (px, pz) = at_uv(x, z, u, v);
                if let Some(k) = idx(px, pz) {
                    cells.push(k);
                }
            }
        }
        // Каждая клетка — один раз (точек на клетку бывает несколько).
        cells.sort_unstable();
        cells.dedup();
        for k in cells {
            hmap[k] = (hmap[k] + thick * 0.9).max(hc + thick * 0.4);
        }
    }
}

/// Нуб (пасхалка-отсылка): ступни в `feet`, лицом по +z (до поворота `rot`), единица `s`
/// (рост 5,16 · s). Жёлтые голова и руки, синий торс, зелёные ноги, края слегка
/// скруглены, улыбка. `dark` — затемнение (глубже в куче — темнее).
fn noob(m: &mut Model, feet: Vec3, rot: Quat, s: f32, dark: f32) {
    let skin = shade([0.961, 0.804, 0.188], dark);
    let torso = shade([0.0, 0.333, 0.749], dark);
    let legs = shade([0.0, 0.651, 0.314], dark);
    const FACE: Rgb = [0.08, 0.07, 0.06];
    let keep = m.body.kind;
    m.body.kind = Some(0);
    m.body.at(Transform::from_translation(feet).with_rotation(rot), |g| {
        let b = |g: &mut Geo, c: Vec3, h: Vec3, r: f32, col: Rgb| g.rbox_ex(c * s, h * s, r * s, |_, _| col, 0.0, None);
        for x in [-0.505f32, 0.505] {
            b(g, Vec3::new(x, 1.0, 0.0), Vec3::new(0.495, 1.0, 0.5), 0.13, legs);
        }
        b(g, Vec3::new(0.0, 3.0, 0.0), Vec3::new(1.0, 1.0, 0.5), 0.13, torso);
        for x in [-1.51f32, 1.51] {
            b(g, Vec3::new(x, 3.0, 0.0), Vec3::new(0.5, 1.0, 0.5), 0.13, skin);
        }
        // Голова — скруглённый «цилиндр».
        b(g, Vec3::new(0.0, 4.6, 0.0), Vec3::new(0.62, 0.6, 0.62), 0.3, skin);
        // Глаза — вертикальные чёрточки, рот — дуга-улыбка.
        for x in [-0.2f32, 0.2] {
            g.beam(Vec3::new(x, 4.75, 0.625) * s, Vec3::new(0.045, 0.1, 0.01) * s, FACE);
        }
        for k in 0..7 {
            let a = (k as f32 / 6.0 - 0.5) * 2.2;
            let p = Vec3::new(a.sin() * 0.3, 4.48 - a.cos() * 0.14, 0.625);
            g.beam(p * s, Vec3::new(0.05, 0.03, 0.01) * s, FACE);
        }
    });
    m.body.kind = keep;
}

/// Снаружи: фонари вдоль дорожки, скамейки, клумбы, урны.
fn outside(m: &mut Model) {
    for x in [-4.5f32, 4.5] {
        for z in [HZ + 4.5, HZ + 8.5] {
            let p = Vec3::new(x, FLOOR, z);
            m.body.tube(p, p + Vec3::Y * 3.0, 0.08, 0.06, 10, [0.86, 0.88, 0.88], None);
            m.body.lathe(p + Vec3::Y * 3.0, &[(0.0, -0.05), (0.28, 0.0), (0.3, 0.12), (0.0, 0.2)], 14, |_| WHITE_PANEL);
            m.glow.lathe(p + Vec3::Y * 2.96, &[(0.0, 0.0), (0.24, 0.0), (0.24, 0.04), (0.0, 0.04)], 14, |_| [0.98, 0.96, 0.85]);
            m.lights.push((p + Vec3::Y * 2.6, Color::srgb(1.0, 0.92, 0.78), 0.7));
            m.body.solid(p - Vec3::new(0.1, 0.0, 0.1), p + Vec3::new(0.1, 3.0, 0.1));
        }
    }
    // Дорожка из светлых плит к входу.
    let mut z = HZ + 1.2;
    // До края площадки (её ровный верх — до z = 15,75), последняя плита не свисает.
    while z < HZ + 8.8 {
        m.body.rbox_ex(Vec3::new(0.0, FLOOR + 0.02, z), Vec3::new(1.6, 0.03, 0.42), 0.03, |_, _| [0.82, 0.83, 0.82], 0.0, None);
        z += 1.0;
    }
    // Белые скамейки и клумбы-кадки вдоль фасада.
    for s in [-1.0f32, 1.0] {
        let b = Vec3::new(s * 6.0, FLOOR, HZ + 2.2);
        m.body.rbox_ex(b + Vec3::Y * 0.25, Vec3::new(1.2, 0.25, 0.35), 0.2, |_, n| if n.y > 0.5 { WOOD } else { WHITE_PANEL }, 0.0, None);
        m.body.solid(b - Vec3::new(1.2, 0.0, 0.35), b + Vec3::new(1.2, 0.5, 0.35));
        let pot = Vec3::new(s * 8.8, FLOOR, HZ + 1.9);
        m.body.rbox_ex(pot + Vec3::Y * 0.35, Vec3::new(0.7, 0.35, 0.7), 0.3, |_, _| WHITE_PANEL, 0.0, None);
        bush(&mut m.body, pot + Vec3::Y * 0.85, 0.7, (s + 2.0) as u32);
        m.body.solid(pot - Vec3::new(0.7, 0.0, 0.7), pot + Vec3::new(0.7, 0.7, 0.7));
    }
    for x in [-3.6f32, 3.6] {
        let p = Vec3::new(x, FLOOR, HZ + 1.4);
        m.body.lathe(p, &[(0.0, 0.0), (0.22, 0.0), (0.25, 0.75), (0.2, 0.78), (0.0, 0.75)], 14, |_| [0.42, 0.66, 0.64]);
        m.body.solid(p - Vec3::new(0.25, 0.0, 0.25), p + Vec3::new(0.25, 0.78, 0.25));
    }
}

/// Холл: ресепшен, зона ожидания, макет здания, табло, часы, плакаты, растения.
fn hall(m: &mut Model, d: &mut Dice) {
    let back = PART_Z + WALL_T;
    // Ресепшен справа: скруглённая стойка вдоль x, монитор, кресло, кулер позади.
    let desk = Vec3::new(4.6, FLOOR, 2.0);
    m.body.rbox_ex(desk + Vec3::Y * 0.55, Vec3::new(2.0, 0.55, 0.5), 0.3, |p, _| if (p.y - 0.2).abs() < 0.06 { TEAL } else { [0.88, 0.90, 0.90] }, 0.0, None);
    m.body.rbox_ex(desk + Vec3::Y * 1.12, Vec3::new(2.1, 0.04, 0.6), 0.04, |_, _| WOOD, 0.0, None);
    m.glow.beam(desk + Vec3::new(0.0, 0.35, 0.51), Vec3::new(1.8, 0.012, 0.004), [0.30, 0.95, 0.85]);
    m.body.solid(desk - Vec3::new(2.1, 0.0, 0.6), desk + Vec3::new(2.1, 1.16, 0.6));
    for (x, rot) in [(3.6f32, 0.25f32), (5.4, -0.2)] {
        let mon = desk + Vec3::new(x - desk.x, 1.16, -0.2);
        m.body.at(Transform::from_translation(mon).with_rotation(Quat::from_rotation_y(rot)), |g| {
            g.tube(Vec3::ZERO, Vec3::Y * 0.25, 0.03, 0.03, 6, METAL_DARK, None);
            g.rbox_ex(Vec3::new(0.0, 0.45, 0.0), Vec3::new(0.32, 0.22, 0.03), 0.03, |_, _| [0.16, 0.17, 0.19], 0.0, None);
        });
        m.glow.at(Transform::from_translation(mon).with_rotation(Quat::from_rotation_y(rot)), |g| {
            g.beam(Vec3::new(0.0, 0.45, -0.035), Vec3::new(0.28, 0.18, 0.004), [0.30, 0.80, 0.75]);
        });
    }
    let chair = desk + Vec3::new(0.0, 0.0, -1.1);
    m.body.lathe(chair, &[(0.0, 0.0), (0.3, 0.0), (0.3, 0.04), (0.04, 0.06), (0.04, 0.45), (0.28, 0.48), (0.3, 0.56), (0.0, 0.58)], 14, |k| if k > 4 { [0.24, 0.46, 0.48] } else { METAL_DARK });
    m.body.rbox_ex(chair + Vec3::new(0.0, 0.85, -0.25), Vec3::new(0.26, 0.28, 0.05), 0.05, |_, _| [0.24, 0.46, 0.48], 0.0, None);
    let cooler = Vec3::new(7.2, FLOOR, 0.0);
    m.body.rbox_ex(cooler + Vec3::Y * 0.55, Vec3::new(0.25, 0.55, 0.25), 0.1, |_, _| WHITE_PANEL, 0.0, None);
    m.glow.lathe(cooler + Vec3::Y * 1.1, &[(0.0, 0.0), (0.17, 0.02), (0.19, 0.35), (0.12, 0.42), (0.0, 0.43)], 14, |_| [0.45, 0.75, 0.95]);
    m.body.solid(cooler - Vec3::new(0.25, 0.0, 0.25), cooler + Vec3::new(0.25, 1.5, 0.25));
    // Табло над ресепшеном на перегородке.
    let board = Vec3::new(4.8, FLOOR + 3.6, back + 0.06);
    m.body.rbox_ex(board, Vec3::new(2.3, 0.85, 0.06), 0.08, |_, _| [0.16, 0.18, 0.20], 0.0, None);
    let cols = [[0.95, 0.55, 0.25], [0.35, 0.95, 0.55], [0.40, 0.70, 1.0], [0.85, 0.45, 1.0], [0.95, 0.85, 0.35]];
    for row in 0..5 {
        for col in 0..12 {
            if row == 0 && (1..11).contains(&col) {
                continue;
            }
            m.glow.beam(board + Vec3::new(-1.98 + col as f32 * 0.36, 0.62 - row as f32 * 0.31, 0.065), Vec3::new(0.15, 0.12, 0.004), shade(cols[(col / 2 + row) % cols.len()], 0.75));
        }
    }
    // Зона ожидания слева: два дивана друг напротив друга, круглый столик, ковёр.
    m.body.rbox_ex(Vec3::new(-5.0, FLOOR + 0.02, 3.4), Vec3::new(2.2, 0.01, 1.8), 0.01, |_, _| [0.36, 0.55, 0.56], 0.0, None);
    for (z, face) in [(1.9f32, 1.0f32), (4.9, -1.0)] {
        let s = Vec3::new(-5.0, FLOOR, z);
        m.body.rbox_ex(s + Vec3::Y * 0.25, Vec3::new(1.4, 0.22, 0.4), 0.18, |_, _| [0.24, 0.46, 0.48], 0.0, None);
        m.body.rbox_ex(s + Vec3::new(0.0, 0.62, -face * 0.32), Vec3::new(1.4, 0.3, 0.1), 0.09, |_, _| [0.22, 0.42, 0.44], 0.0, None);
        m.body.solid(s - Vec3::new(1.4, 0.0, 0.42), s + Vec3::new(1.4, 0.9, 0.42));
    }
    let table = Vec3::new(-5.0, FLOOR, 3.4);
    m.body.lathe(table, &[(0.0, 0.0), (0.25, 0.0), (0.06, 0.05), (0.06, 0.38), (0.55, 0.4), (0.55, 0.45), (0.0, 0.46)], 20, |k| if k >= 4 { WHITE_PANEL } else { METAL });
    m.body.solid(table - Vec3::new(0.55, 0.0, 0.55), table + Vec3::new(0.55, 0.46, 0.55));
    for k in 0..3 {
        let p = table + Vec3::new(-0.2 + k as f32 * 0.18, 0.47, (k as f32 - 1.0) * 0.12);
        m.body.rbox_ex(p, Vec3::new(0.12, 0.008 + k as f32 * 0.006, 0.16), 0.004, |_, _| [[0.85, 0.30, 0.25], [0.95, 0.92, 0.85], [0.30, 0.55, 0.85]][k], 0.0, None);
    }
    // Макет самого здания на круглой тумбе у входа.
    let ped = Vec3::new(-2.7, FLOOR, 3.4);
    m.body.lathe(ped, &[(0.0, 0.0), (0.45, 0.0), (0.4, 0.9), (0.48, 0.95), (0.0, 0.96)], 20, |_| [0.86, 0.88, 0.88]);
    m.body.solid(ped - Vec3::new(0.48, 0.0, 0.48), ped + Vec3::new(0.48, 0.96, 0.48));
    mini(&mut m.body, ped + Vec3::Y * 0.96, 0.035);
    // Часы и плакаты на перегородке слева.
    let clock = Vec3::new(-2.6, FLOOR + 3.9, back + 0.01);
    m.body.at(Transform::from_translation(clock).with_rotation(Quat::from_rotation_x(FRAC_PI_2)), |g| {
        g.lathe(Vec3::ZERO, &[(0.0, 0.06), (0.42, 0.06), (0.45, 0.03), (0.45, 0.0)], 24, |k| if k == 0 { [0.95, 0.95, 0.92] } else { TEAL });
    });
    m.body.beam(clock + Vec3::new(0.0, 0.12, 0.07), Vec3::new(0.015, 0.15, 0.005), [0.12, 0.12, 0.13]);
    m.body.beam(clock + Vec3::new(0.1, 0.0, 0.075), Vec3::new(0.11, 0.012, 0.005), [0.12, 0.12, 0.13]);
    for (k, x) in [-6.6f32, -4.9].into_iter().enumerate() {
        let p = Vec3::new(x, FLOOR + 2.2, back + 0.02);
        m.body.beam(p, Vec3::new(0.65, 0.9, 0.01), [0.94, 0.94, 0.90]);
        m.body.beam(p + Vec3::new(0.0, 0.55, 0.012), Vec3::new(0.5, 0.12, 0.003), TEAL);
        let c = [[0.95, 0.60, 0.25], [0.45, 0.70, 0.95]][k];
        m.body.at(Transform::from_translation(p + Vec3::new(0.0, -0.1, 0.013)).with_rotation(Quat::from_rotation_x(FRAC_PI_2)), |g| {
            g.lathe(Vec3::ZERO, &[(0.0, 0.0), (0.32, 0.0), (0.32, 0.004), (0.0, 0.004)], 20, |_| c);
        });
        for l in 0..3 {
            m.body.beam(p + Vec3::new(0.0, -0.6 - l as f32 * 0.09, 0.013), Vec3::new(0.45 - l as f32 * 0.1, 0.018, 0.003), [0.40, 0.42, 0.44]);
        }
    }
    // Растения в кадках по углам холла.
    for (x, z) in [(-7.0f32, 5.6f32), (-7.0, 0.0), (2.2, 0.0), (7.0, 5.6)] {
        let pot = Vec3::new(x, FLOOR, z);
        m.body.lathe(pot, &[(0.0, 0.0), (0.28, 0.0), (0.34, 0.55), (0.3, 0.57), (0.0, 0.52)], 16, |_| [0.86, 0.88, 0.88]);
        for k in 0..10 {
            let b = k as f32 / 10.0 * TAU + x + z;
            let tip = pot + Vec3::new(b.cos() * 0.5, 1.2 + (k % 3) as f32 * 0.2 + d.next() * 0.2, b.sin() * 0.5);
            m.body.tube(pot + Vec3::Y * 0.5, tip, 0.045, 0.01, 5, [0.26, 0.56, 0.30], None);
        }
        m.body.solid(pot - Vec3::new(0.34, 0.0, 0.34), pot + Vec3::new(0.34, 0.6, 0.34));
    }
    // Бирюзовая дорожка в полу от входа к служебной двери.
    m.glow.beam(Vec3::new(0.0, FLOOR + 0.015, (HZ + PART_Z) * 0.5), Vec3::new(0.08, 0.004, (HZ - PART_Z) * 0.5 - 0.6), [0.20, 0.70, 0.62]);
    // Свет: круглые потолочные лампы.
    for x in [-4.8f32, 0.0, 4.8] {
        for z in [1.4f32, 4.6] {
            disc(&mut m.glow, Vec3::new(x, CEIL - 0.06, z), 0.55, [0.97, 0.97, 0.92]);
        }
        m.lights.push((Vec3::new(x, WALL_H - 1.4, 3.0), Color::srgb(0.95, 0.97, 1.0), 1.7));
    }
}

/// Маленький макет корпуса (для тумбы в холле): те же блоки в масштабе `s`.
fn mini(g: &mut Geo, base: Vec3, s: f32) {
    let o = base - Vec3::Y * FLOOR * s;
    g.rbox_ex(o + Vec3::Y * (WALL_H * 0.5) * s, Vec3::new(HX, WALL_H * 0.5, HZ) * s, 0.5 * s, white, 0.0, None);
    for (c, h, r) in [LEFT, RIGHT, TOP, ANNEX] {
        g.rbox_ex(o + c * s, h * s, r * s, white, 0.0, None);
    }
}

/// Служебный (технический) зал за перегородкой: люк в левом дальнем углу, винтовая
/// лестница на склад в правом, между ними стойки, верстак, шкафчики, ящики, пульт.
fn service(m: &mut Model, d: &mut Dice) {
    let (x0, x1) = (-HX, HX);
    let front = PART_Z - WALL_T;
    // Перегородка с дверью и табличкой над ней.
    slab(m, Vec2::new(x0, PART_Z), Vec2::new(-PART_DOOR, PART_Z), FLOOR, WALL_H);
    slab(m, Vec2::new(PART_DOOR, PART_Z), Vec2::new(x1, PART_Z), FLOOR, WALL_H);
    slab(m, Vec2::new(-PART_DOOR, PART_Z), Vec2::new(PART_DOOR, PART_Z), PART_TOP, WALL_H);
    m.body.rbox_ex(Vec3::new(0.0, PART_TOP + 0.45, PART_Z + 0.3), Vec3::new(0.9, 0.18, 0.04), 0.05, |_, _| [0.80, 0.16, 0.12], 0.0, None);
    m.glow.beam(Vec3::new(0.0, PART_TOP + 0.45, PART_Z + 0.345), Vec3::new(0.7, 0.05, 0.004), [1.0, 0.85, 0.8]);
    // Стойки вдоль задней стены с огоньками (между люком и лестницей).
    let mut x: f32 = -3.3;
    while x < 4.3 {
        let c = Vec3::new(x, FLOOR + 1.0, -HZ + WALL_T + 0.42);
        m.body.rbox_ex(c, Vec3::new(0.32, 1.0, 0.36), 0.08, |p, _| if (p.y * 6.0).fract() < 0.06 { [0.16, 0.17, 0.19] } else { [0.24, 0.26, 0.30] }, 0.0, None);
        m.body.solid(c - Vec3::new(0.32, 1.0, 0.36), c + Vec3::new(0.32, 1.0, 0.36));
        for k in 0..8 {
            if d.next() < 0.3 {
                continue;
            }
            let col = [[0.30, 1.0, 0.45], [1.0, 0.65, 0.15], [0.35, 0.75, 1.0]][(d.next() * 3.0) as usize % 3];
            m.glow.beam(c + Vec3::new(-0.15 + (k % 3) as f32 * 0.1, -0.6 + k as f32 * 0.16, 0.365), Vec3::new(0.014, 0.012, 0.004), col);
        }
        x += 0.72;
    }
    // Трубы и кабели под потолком (не над проёмом лестницы).
    for (z, r, c) in [(-6.0f32, 0.12f32, [0.62, 0.66, 0.68]), (-1.6, 0.1, [0.62, 0.66, 0.68])] {
        m.body.tube(Vec3::new(x0 + 0.3, WALL_H - 0.45, z), Vec3::new(x1 - 0.3, WALL_H - 0.45, z), r, r, 10, c, None);
    }
    m.body.tube(Vec3::new(x0 + 0.3, WALL_H - 0.45, -2.1), Vec3::new(STAIR.x - WELL - 0.2, WALL_H - 0.45, -2.1), 0.08, 0.08, 10, TEAL, None);
    for x in [-5.0f32, 2.0] {
        let pts: Vec<Vec3> = (0..=10).map(|k| {
            let t = k as f32 / 10.0;
            Vec3::new(x + t * 0.6, WALL_H - 0.3 - 0.9 * (t * std::f32::consts::PI).sin(), -HZ + 0.8 + t * (front + HZ - 1.4))
        }).collect();
        m.body.rope(&pts, 0.05, [0.12, 0.12, 0.13]);
    }
    // Верстак у правой стены перед лестницей, над ним панель с инструментами.
    let bench = Vec3::new(x1 - WALL_T - 0.5, FLOOR, -2.3);
    m.body.rbox_ex(bench + Vec3::Y * 0.45, Vec3::new(0.45, 0.45, 0.85), 0.08, |_, _| [0.40, 0.48, 0.50], 0.0, None);
    m.body.rbox_ex(bench + Vec3::Y * 0.93, Vec3::new(0.5, 0.04, 0.9), 0.03, |_, _| WOOD, 0.0, None);
    m.body.solid(bench - Vec3::new(0.5, 0.0, 0.9), bench + Vec3::new(0.5, 0.97, 0.9));
    let peg = Vec3::new(x1 - WALL_T - 0.02, FLOOR + 1.9, -2.3);
    m.body.beam(peg, Vec3::new(0.01, 0.55, 0.8), [0.70, 0.62, 0.48]);
    for k in 0..4 {
        let p = peg + Vec3::new(-0.04, 0.1 - (k % 2) as f32 * 0.3, -0.6 + k as f32 * 0.4);
        m.body.tube(p + Vec3::Y * 0.2, p - Vec3::Y * 0.2, 0.025, 0.02, 6, [[0.85, 0.30, 0.20], [0.30, 0.32, 0.35], [0.95, 0.75, 0.20]][k % 3], None);
    }
    m.body.rbox_ex(bench + Vec3::new(-0.05, 1.07, 0.4), Vec3::new(0.2, 0.1, 0.3), 0.03, |_, _| [0.80, 0.22, 0.18], 0.0, None);
    // Шкафчики у перегородки (со стороны зала).
    for (k, x) in [2.4f32, 3.2, 4.0].into_iter().enumerate() {
        let c = Vec3::new(x, FLOOR + 1.0, front - 0.4);
        m.body.rbox_ex(c, Vec3::new(0.38, 1.0, 0.38), 0.06, |p, _| if p.z < -0.36 && (p.x - 0.2).abs() < 0.03 { METAL_DARK } else { [[0.42, 0.62, 0.62], [0.55, 0.66, 0.70], [0.42, 0.62, 0.62]][k] }, 0.0, None);
        m.body.solid(c - Vec3::new(0.38, 1.0, 0.38), c + Vec3::new(0.38, 1.0, 0.38));
    }
    // Ящики и бочки.
    for (p, h) in [(Vec3::new(2.4, FLOOR + 0.35, -4.0), 0.35f32), (Vec3::new(3.1, FLOOR + 0.3, -4.2), 0.3), (Vec3::new(2.45, FLOOR + 0.92, -4.0), 0.22)] {
        m.body.rbox_ex(p, Vec3::splat(h), 0.04, |q, _| if q.y.abs() > h - 0.05 || q.x.abs() > h - 0.05 { [0.52, 0.40, 0.28] } else { WOOD }, 0.0, None);
        m.body.solid(p - Vec3::splat(h), p + Vec3::splat(h));
    }
    for (x, z) in [(5.3f32, -1.9f32), (4.7, -2.5)] {
        let p = Vec3::new(x, FLOOR, z);
        m.body.lathe(p, &[(0.0, 0.0), (0.3, 0.0), (0.33, 0.1), (0.33, 0.8), (0.3, 0.9), (0.0, 0.9)], 16, |k| if k == 2 || k == 3 { [0.25, 0.50, 0.55] } else { [0.20, 0.40, 0.45] });
        m.body.solid(p - Vec3::new(0.33, 0.0, 0.33), p + Vec3::new(0.33, 0.9, 0.33));
    }
    // Пульт у люка (у левой стены, ближе к двери): наклонная панель с огоньками и экраном.
    let desk = Vec3::new(x0 + WALL_T + 0.45, FLOOR, -1.95);
    m.body.rbox_ex(desk + Vec3::Y * 0.5, Vec3::new(0.4, 0.5, 0.55), 0.08, |_, _| [0.70, 0.73, 0.74], 0.0, None);
    m.body.at(Transform::from_translation(desk + Vec3::new(0.1, 1.05, 0.0)).with_rotation(Quat::from_rotation_z(-0.5)), |g| {
        g.rbox_ex(Vec3::ZERO, Vec3::new(0.38, 0.05, 0.53), 0.04, |_, _| [0.24, 0.26, 0.30], 0.0, None);
    });
    m.glow.at(Transform::from_translation(desk + Vec3::new(0.1, 1.05, 0.0)).with_rotation(Quat::from_rotation_z(-0.5)), |g| {
        g.beam(Vec3::new(0.08, 0.055, -0.15), Vec3::new(0.18, 0.004, 0.2), [0.30, 0.90, 0.70]);
        for k in 0..5 {
            let c = [[1.0, 0.3, 0.2], [0.3, 1.0, 0.4], [1.0, 0.8, 0.2]][k % 3];
            g.beam(Vec3::new(-0.18, 0.055, 0.1 + k as f32 * 0.08), Vec3::new(0.025, 0.004, 0.025), c);
        }
    });
    m.body.solid(desk - Vec3::new(0.45, 0.0, 0.55), desk + Vec3::new(0.45, 1.15, 0.55));
    // Люк: скруглённая рама в полу, створка с жёлто-чёрной полосой, штурвал.
    let h = HATCH;
    m.body.rbox_ex(h - Vec3::Y * 0.06, Vec3::new(1.2, 0.08, 1.2), 0.12, |p, _| if ((p.x + p.z) * 2.5).fract().abs() < 0.5 { HAZARD } else { [0.16, 0.16, 0.17] }, 0.0, None);
    m.body.rbox_ex(h, Vec3::new(0.9, 0.05, 0.9), 0.08, |_, _| [0.46, 0.48, 0.52], 0.0, None);
    // Штурвал — отдельная вещь (`sector::ride`): крутится при спуске.
    // Стойка лампы (сама лампа — `sector`, меняет цвет).
    let post = Vec3::new(HATCH_LAMP.x, FLOOR, HATCH_LAMP.z);
    m.body.tube(post, post + Vec3::Y * 1.6, 0.05, 0.05, 8, METAL_DARK, None);
    m.body.lathe(post + Vec3::Y * 1.6, &[(0.0, 0.0), (0.14, 0.0), (0.14, 0.06), (0.0, 0.07)], 12, |_| METAL_DARK);
    m.body.solid(post - Vec3::new(0.08, 0.0, 0.08), post + Vec3::new(0.08, 1.6, 0.08));
    // Предупреждающая разметка вокруг люка.
    let f = FLOOR + 0.008;
    for (c, hh) in [
        (Vec3::new(h.x, f, h.z - 1.55), Vec3::new(1.55, 0.004, 0.08)),
        (Vec3::new(h.x, f, h.z + 1.55), Vec3::new(1.55, 0.004, 0.08)),
        (Vec3::new(h.x - 1.55, f, h.z), Vec3::new(0.08, 0.004, 1.55)),
        (Vec3::new(h.x + 1.55, f, h.z), Vec3::new(0.08, 0.004, 1.55)),
    ] {
        m.body.beam(c, hh, HAZARD);
    }
    spiral(m);
    for x in [-4.5f32, 0.0, 3.0] {
        disc(&mut m.glow, Vec3::new(x, CEIL - 0.06, -3.6), 0.45, [0.85, 0.90, 0.88]);
        m.lights.push((Vec3::new(x, WALL_H - 1.4, -3.6), Color::srgb(0.9, 0.95, 1.0), 1.4));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Рама окна (радиус стекла + кольцо) не заходит на скругление блока.
    #[test]
    fn windows_fit_flat_faces() {
        for (i, (at, flat, r)) in upper_windows().into_iter().enumerate() {
            let ring = r + 0.1 + r * 0.08 + 0.02;
            assert!(at.x.abs() + ring <= flat.x + 0.01 && at.y.abs() + ring <= flat.y + 0.01, "окно {i}: {at} r {r}, ровная часть {flat}");
        }
    }
}
