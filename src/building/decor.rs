//! Колонны, мосты, пьедестал, рамка и статуя нуба (Update 6.2, этап 3): модели, коробки и связи с соседями.
//! Живут как мебель (`furniture`): одна клетка `FULL`, перёд — +Z, поворот `orient & 3`.
//!
//! - Колонна одна на все места: база появляется внизу столба, капитель — вверху (биты `BELOW`, `ABOVE`).
//! - Мост — настил по низу клетки, идёт вдоль Z. Перила только там, где сбоку ничего нет (биты `LINK`).
//! - Биты соседей ведёт `Grid::linked`, как у стеклянных панелей; в сохранении они есть, но пересчитываются.
//! - Что лежит в рамке и на пьедестале — `display`.

use super::blocks::{self, Block};
use super::doors::turn;
use super::grid::CELL;
use crate::hands::voxel::Vox;
use crate::structures::geo::{Geo, Rgb, mix, shade};
use bevy::prelude::*;
use std::f32::consts::TAU;

/// Под колонной и над ней — тоже колонна.
pub const BELOW: u16 = 16;
pub const ABOVE: u16 = 32;
/// Первый бит соседей моста, дальше по порядку `glass::SIDES`.
pub const LINK: u16 = 16;
/// Перила на торцах моста (−Z, дальше +Z): там, где рядом мост идёт дальше или сворачивает.
pub const END: u16 = 256;
/// Внутренние углы моста (бит 0 — +X, бит 1 — +Z): столбик сводит перила двух соседей.
pub const CORNER: u16 = 1024;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Look {
    /// Цвет и вид материала (`Geo::kind`).
    Column(Rgb, u8),
    /// Каменный ли.
    Bridge(bool),
    Pedestal,
    Frame,
    Noob,
}

const STONE: Rgb = [0.60, 0.61, 0.64];
const BLACK: Rgb = [0.25, 0.25, 0.29];
const FRAME: Rgb = [0.62, 0.38, 0.14];
const SKIN: Rgb = [0.96, 0.80, 0.19];
const TORSO: Rgb = [0.02, 0.33, 0.75];
const LEGS: Rgb = [0.02, 0.62, 0.30];
const FACE: Rgb = [0.08, 0.07, 0.06];

pub fn look(block: Block) -> Option<Look> {
    Some(match block {
        Block::StoneColumn => Look::Column(STONE, 4),
        Block::BlackColumn => Look::Column(BLACK, 4),
        Block::MapleColumn => Look::Column(blocks::MAPLE_PLANKS[3], 1),
        Block::Bridge => Look::Bridge(false),
        Block::StoneBridge => Look::Bridge(true),
        Block::Pedestal => Look::Pedestal,
        Block::Frame => Look::Frame,
        Block::NoobStatue => Look::Noob,
        _ => return None,
    })
}

/// Куда смотрит сторона модели `d` после поворота.
pub fn world_side(d: IVec3, orient: u16) -> IVec3 {
    (turn(d.as_vec3() + 0.5, orient) - 0.5).round().as_ivec3()
}

/// Есть ли перила слева (−X) и справа (+X).
pub fn rails(orient: u16) -> [bool; 2] {
    [IVec3::NEG_X, IVec3::X].map(|d| {
        let side = world_side(d, orient);
        super::glass::SIDES.into_iter().position(|s| s == side).is_none_or(|k| orient & LINK << k == 0)
    })
}

/// Перила на торцах: −Z и +Z.
pub fn ends(orient: u16) -> [bool; 2] {
    [orient & END != 0, orient & END << 1 != 0]
}

/// Стороны внутренних углов (знаки X и Z).
fn corners(orient: u16) -> impl Iterator<Item = (f32, f32)> {
    (0..4u16).filter(move |q| orient & CORNER << q != 0).map(|q| (if q & 1 == 1 { 1.0 } else { -1.0 }, if q & 2 == 2 { 1.0 } else { -1.0 }))
}

/// Коробки при нулевом повороте, 1/16 клетки.
pub fn boxes(look: Look, orient: u16) -> Vec<([f32; 3], [f32; 3])> {
    match look {
        Look::Column(..) => {
            let mut v = vec![([3.5, 0.0, 3.5], [12.5, 16.0, 12.5])];
            if orient & BELOW == 0 {
                v.push(([1.0, 0.0, 1.0], [15.0, 2.5, 15.0]));
            }
            if orient & ABOVE == 0 {
                v.push(([1.0, 13.5, 1.0], [15.0, 16.0, 15.0]));
            }
            v
        }
        Look::Bridge(_) => {
            let [l, r] = rails(orient);
            let mut v = vec![([0.0, 0.0, 0.0], [16.0, 3.0, 16.0])];
            if l {
                v.push(([0.0, 3.0, 0.0], [2.0, 14.0, 16.0]));
            }
            if r {
                v.push(([14.0, 3.0, 0.0], [16.0, 14.0, 16.0]));
            }
            let [near, far] = ends(orient);
            if near {
                v.push(([0.0, 3.0, 0.0], [16.0, 14.0, 2.0]));
            }
            if far {
                v.push(([0.0, 3.0, 14.0], [16.0, 14.0, 16.0]));
            }
            for (x, z) in corners(orient) {
                let at = |s: f32| if s > 0.0 { (14.0, 16.0) } else { (0.0, 2.0) };
                let ((x0, x1), (z0, z1)) = (at(x), at(z));
                v.push(([x0, 3.0, z0], [x1, 14.0, z1]));
            }
            v
        }
        Look::Pedestal => vec![([2.0, 0.0, 2.0], [14.0, 11.0, 14.0])],
        Look::Frame => vec![([1.0, 1.0, 0.0], [15.0, 15.0, 1.8])],
        Look::Noob => vec![([2.5, 0.0, 2.5], [13.5, 2.5, 13.5]), ([2.5, 2.5, 5.5], [13.5, 15.5, 10.5])],
    }
}

fn lit(c: Rgb) -> impl Fn(Vec3, Vec3) -> Rgb {
    move |_, n| shade(c, 0.9 + 0.12 * n.y.max(0.0) - 0.14 * (-n.y).max(0.0))
}

fn slab(g: &mut Geo, c: Vec3, half: Vec3, r: f32, col: Rgb) {
    g.rbox_ex(c, half, r.min(half.min_element() * 0.95), lit(col), 0.0, None);
}

/// Модель в мире: начало — середина пола клетки, метры.
pub fn mesh(look: Look, orient: u16) -> Mesh {
    let mut g = Geo::default();
    match look {
        Look::Column(c, kind) => column(&mut g, c, kind, orient & BELOW == 0, orient & ABOVE == 0),
        Look::Bridge(stone) => bridge(&mut g, stone, orient),
        Look::Pedestal => pedestal(&mut g),
        Look::Frame => frame(&mut g),
        Look::Noob => noob(&mut g),
    }
    g.build()
}

/// Колонна с каннелюрами: плита и вал внизу, подушка и плита вверху.
fn column(g: &mut Geo, c: Rgb, kind: u8, base: bool, capital: bool) {
    g.kind = Some(kind);
    let (y0, y1) = (if base { 0.17 } else { 0.0 }, if capital { CELL - 0.17 } else { CELL });
    g.surface(64, 2, true, |u, v| {
        let a = u * TAU;
        // 16 желобков: радиус уходит внутрь, в желобке темнее.
        let f = (a * 8.0).sin().abs().powf(0.6);
        let r = 0.235 + 0.02 * f;
        (Vec3::new(a.cos() * r, y0 + (y1 - y0) * v, a.sin() * r), shade(c, 0.84 + 0.14 * f))
    });
    if base {
        slab(g, Vec3::new(0.0, 0.045, 0.0), Vec3::new(0.39, 0.045, 0.39), 0.015, shade(c, 0.92));
        g.lathe(Vec3::ZERO, &[(0.34, 0.09), (0.365, 0.11), (0.35, 0.14), (0.29, 0.15), (0.275, 0.165), (0.285, 0.18), (0.25, 0.195), (0.235, 0.2)], 32, |k| shade(c, if k == 3 || k == 4 { 0.82 } else { 1.0 }));
    }
    if capital {
        let t = CELL;
        g.lathe(Vec3::ZERO, &[(0.235, t - 0.2), (0.27, t - 0.19), (0.27, t - 0.17), (0.25, t - 0.16), (0.30, t - 0.12), (0.36, t - 0.09), (0.36, t - 0.08)], 32, |k| shade(c, if k == 3 { 0.8 } else { 1.0 }));
        slab(g, Vec3::new(0.0, t - 0.042, 0.0), Vec3::new(0.39, 0.042, 0.39), 0.015, shade(c, 1.05));
    }
}

const H: f32 = CELL * 0.5;
/// Верх настила, м.
const DECK: f32 = CELL * 3.0 / 16.0;
const RAIL_TOP: f32 = CELL * 14.0 / 16.0;

/// Отступ середины перил от края клетки и полуширина поручня.
const INSET: f32 = 0.055;
const HAND: f32 = 0.05;

/// Перила у стороны −X от `z0` до `z1`.
fn rail(g: &mut Geo, stone: bool, z0: f32, z1: f32) {
    let (x, mid, half) = (-(H - INSET), (z0 + z1) * 0.5, (z1 - z0) * 0.5);
    if stone {
        let y = (DECK + RAIL_TOP - 0.07) * 0.5;
        slab(g, Vec3::new(x, y, mid), Vec3::new(0.045, y - DECK + 0.01, half), 0.004, shade(STONE, 0.9));
        slab(g, Vec3::new(x, RAIL_TOP - 0.035, mid), Vec3::new(HAND, 0.035, half), 0.004, shade(STONE, 1.08));
        return;
    }
    let w = blocks::PALM_PLANKS;
    post(g, stone, x, mid);
    slab(g, Vec3::new(x, RAIL_TOP - 0.025, mid), Vec3::new(HAND, 0.025, half), 0.004, mix(w[3], w[2], 0.3));
    slab(g, Vec3::new(x, (DECK + RAIL_TOP) * 0.5, mid), Vec3::new(0.018, 0.028, half), 0.004, w[3]);
}

/// Столбик от настила до поручня.
fn post(g: &mut Geo, stone: bool, x: f32, z: f32) {
    if stone {
        let y = (DECK + RAIL_TOP - 0.07) * 0.5;
        slab(g, Vec3::new(x, y, z), Vec3::new(0.047, y - DECK + 0.01, 0.047), 0.004, shade(STONE, 0.9));
    } else {
        let w = blocks::PALM_PLANKS;
        g.tube(Vec3::new(x, DECK - 0.03, z), Vec3::new(x, RAIL_TOP - 0.03, z), 0.038, 0.032, 10, w[1], Some(w[1]));
    }
}

fn bridge(g: &mut Geo, stone: bool, orient: u16) {
    let ([left, right], [near, far]) = (rails(orient), ends(orient));
    let w = blocks::PALM_PLANKS;
    g.kind = Some(if stone { 4 } else { 1 });
    // Настил сплошной до самых краёв клетки: на стыках нет щелей.
    if stone {
        slab(g, Vec3::new(0.0, DECK * 0.35, 0.0), Vec3::new(H, DECK * 0.35, H), 0.003, shade(STONE, 0.82));
        for k in 0..3 {
            let z = (k as f32 - 1.0) * CELL / 3.0;
            let cut = if k % 2 == 0 { -0.1 } else { 0.12 };
            for (a, b, t) in [(-H, cut, 1.0), (cut, H, 0.93)] {
                slab(g, Vec3::new((a + b) * 0.5, DECK * 0.83, z), Vec3::new((b - a) * 0.5 - 0.006, DECK * 0.17, CELL / 6.0 - 0.006), 0.01, shade(STONE, t));
            }
        }
    } else {
        for s in [-1.0f32, 1.0] {
            slab(g, Vec3::new(s * 0.28, 0.03, 0.0), Vec3::new(0.05, 0.03, H), 0.005, shade(w[1], 0.85));
        }
        slab(g, Vec3::new(0.0, 0.085, 0.0), Vec3::new(H, 0.03, H), 0.003, shade(w[1], 0.8));
        for k in 0..6 {
            let z = -H + (k as f32 + 0.5) * CELL / 6.0;
            let c = [w[3], mix(w[3], w[2], 0.35), shade(w[3], 0.92)][k % 3];
            slab(g, Vec3::new(0.0, (DECK + 0.1) * 0.5, z), Vec3::new(H, (DECK - 0.1) * 0.5, CELL / 12.0 - 0.004), 0.005, c);
        }
    }
    // Боковые перила — во всю клетку; торцевые упираются в них.
    let turned = |g: &mut Geo, a: f32, z0: f32, z1: f32| g.at(Transform::from_rotation(Quat::from_rotation_y(a)), |g| rail(g, stone, z0, z1));
    if left {
        turned(g, 0.0, -H, H);
    }
    if right {
        turned(g, TAU * 0.5, -H, H);
    }
    let from = |side: bool| if side { H - INSET - HAND } else { H };
    if near {
        turned(g, -TAU * 0.25, -from(right), from(left));
    }
    if far {
        turned(g, TAU * 0.25, -from(left), from(right));
    }
    // Столбики на внешних углах и на внутренних — там ещё кусок поручня.
    let at = H - INSET;
    for (x, side) in [(-at, left), (at, right)] {
        for (z, end) in [(-at, near), (at, far)] {
            if side && end {
                post(g, stone, x, z);
            }
        }
    }
    for (x, z) in corners(orient) {
        post(g, stone, x * at, z * at);
        let (y, c) = if stone { (0.035, shade(STONE, 1.08)) } else { (0.025, mix(w[3], w[2], 0.3)) };
        slab(g, Vec3::new(x * at, RAIL_TOP - y, z * at), Vec3::new(INSET, y, INSET), 0.004, c);
        if !stone {
            slab(g, Vec3::new(x * at, (DECK + RAIL_TOP) * 0.5, z * at), Vec3::new(INSET, 0.028, INSET), 0.004, w[3]);
        }
    }
}

/// Верх пьедестала, м: сюда ставится предмет (`display`).
pub const PEDESTAL_TOP: f32 = CELL * 11.0 / 16.0;

fn pedestal(g: &mut Geo) {
    g.kind = Some(4);
    let c = shade(STONE, 1.08);
    let t = PEDESTAL_TOP;
    slab(g, Vec3::new(0.0, 0.05, 0.0), Vec3::new(0.335, 0.05, 0.335), 0.018, shade(c, 0.85));
    slab(g, Vec3::new(0.0, 0.125, 0.0), Vec3::new(0.285, 0.03, 0.285), 0.018, shade(c, 0.95));
    slab(g, Vec3::new(0.0, t * 0.52, 0.0), Vec3::new(0.225, t * 0.34, 0.225), 0.03, shade(c, 0.97));
    // Вдавленная панель с каждой стороны.
    for k in 0..4 {
        g.at(Transform::from_rotation(Quat::from_rotation_y(k as f32 * TAU / 4.0)), |g| {
            slab(g, Vec3::new(0.0, t * 0.53, 0.222), Vec3::new(0.14, t * 0.22, 0.008), 0.006, shade(c, 0.78));
        });
    }
    slab(g, Vec3::new(0.0, t - 0.085, 0.0), Vec3::new(0.27, 0.025, 0.27), 0.018, shade(c, 0.92));
    slab(g, Vec3::new(0.0, t - 0.035, 0.0), Vec3::new(0.335, 0.035, 0.335), 0.018, shade(c, 1.05));
}

/// Лицо задника рамки от стены, м: к нему прижат предмет (`display`). Рама выступает до 0,09.
pub const FRAME_BACK: f32 = 0.035;

fn frame(g: &mut Geo) {
    g.kind = Some(1);
    let (mid, half, bar) = (Vec3::new(0.0, H, -H + 0.045), 0.39f32, 0.045f32);
    for s in [-1.0f32, 1.0] {
        slab(g, mid + Vec3::Y * s * (half - bar), Vec3::new(half, bar, 0.045), 0.016, shade(FRAME, if s > 0.0 { 1.25 } else { 0.95 }));
        slab(g, mid + Vec3::X * s * (half - bar), Vec3::new(bar, half - bar * 1.8, 0.04), 0.016, FRAME);
    }
    // Задник — светлая ткань.
    g.kind = Some(2);
    slab(g, mid - Vec3::Z * 0.025, Vec3::new(half - bar, half - bar, 0.012), 0.004, [0.86, 0.78, 0.62]);
}

/// Нуб на каменной плите, лицом к +Z.
fn noob(g: &mut Geo) {
    g.kind = Some(4);
    slab(g, Vec3::new(0.0, 0.045, 0.0), Vec3::new(0.31, 0.045, 0.31), 0.018, shade(STONE, 0.9));
    slab(g, Vec3::new(0.0, 0.112, 0.0), Vec3::new(0.26, 0.026, 0.26), 0.018, STONE);
    g.kind = Some(6);
    let y = 0.138;
    let r = 0.022;
    for s in [-1.0f32, 1.0] {
        slab(g, Vec3::new(s * 0.066, y + 0.13, 0.0), Vec3::new(0.063, 0.13, 0.066), r, LEGS);
        slab(g, Vec3::new(s * 0.2, y + 0.39, 0.0), Vec3::new(0.062, 0.13, 0.064), r, SKIN);
    }
    slab(g, Vec3::new(0.0, y + 0.39, 0.0), Vec3::new(0.132, 0.13, 0.068), r, TORSO);
    let head = Vec3::new(0.0, y + 0.602, 0.0);
    slab(g, head, Vec3::new(0.08, 0.08, 0.08), 0.034, SKIN);
    for s in [-1.0f32, 1.0] {
        g.blob(head + Vec3::new(s * 0.03, 0.02, 0.079), Vec3::new(0.009, 0.016, 0.005), FACE, 0.0, 0);
    }
    let smile: Vec<Vec3> = (0..=8)
        .map(|k| {
            let a = (k as f32 / 8.0 - 0.5) * 2.2;
            head + Vec3::new(a.sin() * 0.044, 0.008 - a.cos() * 0.036, 0.081)
        })
        .collect();
    g.rope(&smile, 0.005, FACE);
}

/// Кубики для значка и руки (16 на клетку, угол в нуле).
pub fn vox(look: Look) -> Vox {
    let mut m = Vox::default();
    let mut cube = |a: [i32; 3], b: [i32; 3], c: Rgb| {
        m.block(IVec3::from(a), IVec3::from(b), |p| shade(c, if p.y == b[1] { 1.08 } else { 0.94 + 0.1 * blocks::noise(p.x + p.z * 3, p.y, 61) }));
    };
    match look {
        Look::Column(c, _) => {
            cube([1, 0, 1], [14, 1, 14], shade(c, 0.9));
            cube([2, 2, 2], [13, 2, 13], c);
            for x in 4..12 {
                cube([x, 3, 4], [x, 12, 11], if x % 2 == 0 { c } else { shade(c, 0.8) });
            }
            cube([2, 13, 2], [13, 13, 13], c);
            cube([1, 14, 1], [14, 15, 14], shade(c, 1.05));
        }
        Look::Bridge(stone) => {
            let w = blocks::PALM_PLANKS;
            let (a, b, rail) = if stone { (STONE, shade(STONE, 0.86), shade(STONE, 0.94)) } else { (w[3], w[1], w[2]) };
            for z in 0..16 {
                cube([0, 1, z], [15, 2, z], if z % 3 == 2 { b } else { a });
            }
            for x in [0, 14] {
                if stone {
                    cube([x, 3, 0], [x + 1, 10, 15], b);
                } else {
                    for z in [1, 7, 13] {
                        cube([x, 3, z], [x + 1, 10, z + 1], b);
                    }
                }
                cube([x, 11, 0], [x + 1, 12, 15], rail);
            }
        }
        Look::Pedestal => {
            cube([2, 0, 2], [13, 1, 13], shade(STONE, 0.85));
            cube([4, 2, 4], [11, 8, 11], STONE);
            cube([6, 4, 11], [9, 7, 11], shade(STONE, 0.75));
            cube([2, 9, 2], [13, 10, 13], shade(STONE, 1.08));
        }
        Look::Frame => {
            cube([1, 1, 7], [14, 14, 7], [0.86, 0.78, 0.62]);
            for (a, b) in [([1, 1, 8], [14, 2, 8]), ([1, 13, 8], [14, 14, 8]), ([1, 3, 8], [2, 12, 8]), ([13, 3, 8], [14, 12, 8])] {
                cube(a, b, FRAME);
            }
        }
        Look::Noob => {
            cube([2, 0, 3], [13, 1, 12], STONE);
            cube([5, 2, 6], [7, 6, 9], LEGS);
            cube([8, 2, 6], [10, 6, 9], shade(LEGS, 0.9));
            cube([5, 7, 6], [10, 11, 9], TORSO);
            cube([3, 7, 6], [4, 11, 9], SKIN);
            cube([11, 7, 6], [12, 11, 9], SKIN);
            cube([6, 12, 6], [9, 15, 9], SKIN);
            for (x, y) in [(6, 14), (9, 14), (7, 12), (8, 12)] {
                cube([x, y, 9], [x, y, 9], FACE);
            }
        }
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::building::grid::{Grid, Part};
    use crate::building::shapes;

    fn part(block: Block, orient: u16) -> Part {
        Part { block, mask: shapes::FULL, orient }
    }

    fn at(g: &Grid, c: IVec3) -> u16 {
        g.cell(c).unwrap().parts[0].orient
    }

    /// База только внизу столба, капитель только вверху; сломали середину — концы снова с ними.
    #[test]
    fn column_grows_base_and_capital() {
        let mut g = Grid::default();
        for y in 0..3 {
            assert!(g.add(IVec3::Y * y, part(Block::StoneColumn, 0)));
        }
        assert_eq!([0, 1, 2].map(|y| at(&g, IVec3::Y * y)), [ABOVE, ABOVE | BELOW, BELOW]);
        // Модели видят те же биты, что и клетки.
        for (c, p) in g.models() {
            assert_eq!(p.orient, at(&g, c));
        }
        g.remove(IVec3::Y, 0);
        assert_eq!((at(&g, IVec3::ZERO), at(&g, IVec3::Y * 2)), (0, 0));
    }

    /// Мост в одну клетку — с перилами по бокам; рядом второй такой же — между ними перил нет.
    #[test]
    fn bridge_rails_open_to_neighbours() {
        for rot in 0..4u16 {
            let side = world_side(IVec3::X, rot);
            let along = world_side(IVec3::Z, rot);
            let mut g = Grid::default();
            for k in 0..3 {
                assert!(g.add(along * k, part(Block::Bridge, rot)));
            }
            assert_eq!(rails(at(&g, along)), [true, true], "{rot}");
            assert!(g.add(along + side, part(Block::Bridge, rot)));
            assert_eq!(rails(at(&g, along)), [true, false], "{rot}");
            assert_eq!(rails(at(&g, along + side)), [false, true], "{rot}");
            g.remove(along + side, 0);
            assert_eq!(rails(at(&g, along)), [true, true], "{rot}");
        }
    }

    /// Короткий ряд у широкого моста и угол закрыты с торца, ровное начало широкого моста открыто.
    #[test]
    fn bridge_ends_close_at_steps_and_corners() {
        let closed = |g: &Grid, c: IVec3| {
            let o = at(g, c);
            [IVec3::NEG_Z, IVec3::Z].into_iter().zip(ends(o)).filter(|e| e.1).map(|e| world_side(e.0, o)).collect::<Vec<_>>()
        };
        for rot in 0..4u16 {
            let (side, along) = (world_side(IVec3::X, rot), world_side(IVec3::Z, rot));
            let mut g = Grid::default();
            for k in 0..4 {
                g.add(along * k, part(Block::Bridge, rot));
            }
            assert!(closed(&g, IVec3::ZERO).is_empty(), "обычный мост с торца открыт");
            for k in 1..4 {
                g.add(side + along * k, part(Block::StoneBridge, rot));
            }
            assert_eq!(closed(&g, side + along), vec![-along], "начало короткого ряда");
            assert!(closed(&g, side + along * 3).is_empty() && closed(&g, along * 3).is_empty(), "ровный конец");
            // Внутренний угол — в клетке, где сходятся оба ряда.
            assert!(at(&g, along) >> 10 != 0);
            g.add(side, part(Block::Bridge, rot));
            assert!(closed(&g, side + along).is_empty() && at(&g, along) >> 10 == 0);
            // Поворот: торец за веткой закрыт.
            let mut g = Grid::default();
            g.add(IVec3::ZERO, part(Block::Bridge, rot));
            g.add(along, part(Block::Bridge, rot));
            g.add(along + side, part(Block::Bridge, (rot + 1) % 4));
            assert_eq!(closed(&g, along), vec![along]);
        }
    }

    #[test]
    fn bridge_is_walkable_and_rails_hold() {
        let mut g = Grid::default();
        g.add(IVec3::ZERO, part(Block::Bridge, 0));
        let top = crate::building::colliders::floor_at(&g, Vec3::new(0.5, 0.0, 0.5), 0.1, 0.6).unwrap();
        assert!((top - 3.0 / 16.0).abs() < 1e-4 && top * CELL < crate::building::colliders::STEP);
        assert!(g.ray(Vec3::new(3.0, 0.6, 0.5), Vec3::NEG_X, 5.0).is_some_and(|h| (h.point.x - 1.0).abs() < 1e-3));
        // Вдоль хода пусто.
        assert!(g.ray(Vec3::new(0.5, 0.6, 3.0), Vec3::NEG_Z, 5.0).is_none());
    }
}
