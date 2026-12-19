//! Столкновения тела с постройками: коробки берутся из клеток вокруг, физических тел нет.

use super::grid::{self, CELL, Grid, Part};
use bevy::prelude::*;

/// На какую ступеньку постройки шагают без прыжка, м (лестница — полклетки).
pub const STEP: f32 = 0.55;
/// В воздухе подхватывает только самый край.
const AIR_STEP: f32 = 0.06;

type Box3 = (Vec3, Vec3);

/// Коробки тел в клетках, которые задевает область.
pub fn near(g: &Grid, lo: Vec3, hi: Vec3) -> Vec<Box3> {
    boxes_near(g, lo, hi, Part::body)
}

/// Коробки клеток и свободных блоков (`grid::Free`) вокруг области.
pub fn boxes_near(g: &Grid, lo: Vec3, hi: Vec3, of: impl Fn(Part) -> Vec<Box3>) -> Vec<Box3> {
    let mut out = cell_boxes(g, lo, hi, &of);
    for f in g.free_near(lo, hi) {
        let c = f.corner();
        out.extend(of(f.part).into_iter().map(|(l, h)| (c + l, c + h)));
    }
    out
}

/// Только клетки.
pub fn cell_boxes(g: &Grid, lo: Vec3, hi: Vec3, of: impl Fn(Part) -> Vec<Box3>) -> Vec<Box3> {
    let (a, b) = (grid::cell_of(lo), grid::cell_of(hi));
    let mut out = Vec::new();
    for z in a.z..=b.z {
        for y in a.y..=b.y {
            for x in a.x..=b.x {
                let c = IVec3::new(x, y, z);
                let Some(state) = g.cell(c) else { continue };
                let base = c.as_vec3();
                out.extend(state.parts.iter().flat_map(|p| of(*p)).map(|(l, h)| (base + l, base + h)));
            }
        }
    }
    out
}

/// Ближайшая точка прямоугольника к `p` (сверху).
fn closest(b: &Box3, p: Vec2) -> Vec2 {
    p.clamp(b.0.xz(), b.1.xz())
}

fn under(b: &Box3, p: Vec3, r: f32) -> bool {
    closest(b, p.xz()).distance_squared(p.xz()) <= r * r
}

/// Самый высокий верх под кругом, не выше `max_y` (и не ниже 4 м под ним).
pub fn floor_at(g: &Grid, p: Vec3, r: f32, max_y: f32) -> Option<f32> {
    let ext = Vec3::new(r, 0.0, r);
    near(g, p.with_y(max_y - 4.0) - ext, p.with_y(max_y) + ext)
        .iter()
        .filter(|b| b.1.y <= max_y && under(b, p, r))
        .map(|b| b.1.y)
        .reduce(f32::max)
}

/// Самый низкий потолок над точкой `from_y`.
fn ceiling_at(g: &Grid, p: Vec3, r: f32, from_y: f32) -> Option<f32> {
    let ext = Vec3::new(r, 0.0, r);
    near(g, p.with_y(from_y) - ext, p.with_y(from_y + 2.5) + ext)
        .iter()
        .filter(|b| b.0.y >= from_y && under(b, p, r))
        .map(|b| b.0.y)
        .reduce(f32::min)
}

/// Горизонтальный ход круга радиуса `r` и роста `h` со ступнями на `feet`.
fn walk(g: &Grid, from: Vec2, to: Vec2, feet: f32, r: f32, h: f32, step: f32) -> Vec2 {
    let delta = to - from;
    let n = (delta.length() / 0.2).ceil().max(1.0);
    let reach = Vec3::new(r + 0.1, 0.0, r + 0.1);
    let mut p = from;
    for _ in 0..n as usize {
        let old = p;
        let mut q = p + delta / n;
        let at = |q: Vec2| Vec3::new(q.x, feet, q.y);
        let boxes = near(g, at(q) - reach, at(q) + reach + Vec3::Y * h);
        for _ in 0..3 {
            for b in boxes.iter().filter(|b| b.1.y > feet + step && b.0.y < feet + h) {
                let c = closest(b, q);
                let d = q - c;
                if d.length_squared() >= r * r {
                    continue;
                }
                q = if d.length_squared() > 1e-8 {
                    c + d.normalize() * r
                } else {
                    // Середина внутри коробки: к ближней стороне.
                    let (lo, hi) = (b.0.xz() - r, b.1.xz() + r);
                    let out = [Vec2::new(lo.x, q.y), Vec2::new(hi.x, q.y), Vec2::new(q.x, lo.y), Vec2::new(q.x, hi.y)];
                    out.into_iter().min_by(|a, b| a.distance(q).total_cmp(&b.distance(q))).unwrap_or(q)
                };
            }
        }
        // Угол из двух стен может не пустить никуда: остаёмся на месте.
        let stuck = |q: Vec2| boxes.iter().any(|b| b.1.y > feet + step && b.0.y < feet + h && closest(b, q).distance(q) < r - 0.02);
        if stuck(q) && !stuck(old) {
            break;
        }
        // Ступенька, на которой не поместиться в рост, — тоже стена.
        if let Some(top) = floor_at(g, at(q), r * 0.8, feet + step)
            && top > feet + 0.05
            && ceiling_at(g, at(q), r, top + 0.1).is_some_and(|c| c - top < h)
        {
            break;
        }
        p = q;
    }
    p
}

/// Итог шага тела.
pub struct Moved {
    pub pos: Vec3,
    /// Верх постройки под ногами.
    pub floor: Option<f32>,
    /// Упёрся головой.
    pub bumped: bool,
    /// Выше этого макушке нельзя.
    pub ceiling: Option<f32>,
}

/// Ход тела (метры) `from` → `to`: стены, потолок и пол из построек.
pub fn step_body(from: Vec3, to: Vec3, r: f32, h: f32, on_ground: bool) -> Moved {
    let m = grid::with(|g| step_in(g, from / CELL, to / CELL, r / CELL, h / CELL, on_ground));
    let Some(m) = m else { return Moved { pos: to, floor: None, bumped: false, ceiling: None } };
    // Нетронутая ось остаётся точной: деление и умножение чуть сдвигают.
    let back = |v: f32, was: f32| if (v - was / CELL).abs() < 1e-5 { was } else { v * CELL };
    Moved {
        pos: Vec3::new(back(m.pos.x, to.x), back(m.pos.y, to.y), back(m.pos.z, to.z)),
        floor: m.floor.map(|y| y * CELL),
        bumped: m.bumped,
        ceiling: m.ceiling.map(|y| y * CELL),
    }
}

fn step_in(g: &Grid, from: Vec3, to: Vec3, r: f32, h: f32, on_ground: bool) -> Moved {
    let step = if on_ground { STEP / CELL } else { AIR_STEP };
    let xz = walk(g, from.xz(), to.xz(), from.y, r, h, step);
    let mut pos = Vec3::new(xz.x, to.y, xz.y);
    let ceiling = ceiling_at(g, pos, r * 0.9, from.y + h - 0.4);
    let bumped = ceiling.is_some_and(|c| pos.y + h > c);
    if let (true, Some(c)) = (bumped, ceiling) {
        pos.y = (c - h).min(pos.y);
    }
    Moved { pos, floor: floor_at(g, pos, r * 0.8, from.y + step), bumped, ceiling }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::building::blocks::Block;
    use crate::building::shapes;

    fn world(list: &[(IVec3, u8)]) -> Grid {
        let mut g = Grid::default();
        for (c, mask) in list {
            assert!(g.add(*c, Part { block: Block::Stone, mask: *mask, orient: 0 }));
        }
        g
    }

    #[test]
    fn wall_stops_and_lets_slide() {
        let g = world(&[(IVec3::new(2, 0, 0), 0xff), (IVec3::new(2, 1, 0), 0xff), (IVec3::new(2, 0, 1), 0xff)]);
        let from = Vec3::new(1.0, 0.0, 0.5);
        let m = step_in(&g, from, Vec3::new(3.5, 0.0, 0.9), 0.3, 1.8, true);
        assert!(m.pos.x <= 1.701 && m.pos.z > 0.6, "{}", m.pos);
        // Даже за один огромный шаг сквозь стену не пройти.
        assert!(step_in(&g, from, Vec3::new(9.0, 0.0, 0.5), 0.3, 1.8, false).pos.x < 1.71);
    }

    #[test]
    fn slab_and_stairs_are_steps_but_block_is_not() {
        let stairs = shapes::stairs(3, false);
        let g = world(&[(IVec3::new(1, 0, 0), stairs), (IVec3::new(2, 0, 0), 0xff)]);
        let m = step_in(&g, Vec3::new(0.6, 0.0, 0.5), Vec3::new(1.2, 0.0, 0.5), 0.3, 1.8, true);
        assert!(m.pos.x > 1.15, "на первую ступень: {}", m.pos);
        assert_eq!(m.floor, Some(0.5));
        let m = step_in(&g, Vec3::new(1.2, 0.5, 0.5), Vec3::new(1.7, 0.5, 0.5), 0.3, 1.8, true);
        assert_eq!(m.floor, Some(1.0));
        let g = world(&[(IVec3::new(1, 0, 0), 0xff)]);
        assert!(step_in(&g, Vec3::new(0.5, 0.0, 0.5), Vec3::new(1.5, 0.0, 0.5), 0.3, 1.8, true).pos.x < 0.71);
        // Сверху — пол.
        assert_eq!(step_in(&g, Vec3::new(1.5, 1.2, 0.5), Vec3::new(1.5, 0.3, 0.5), 0.3, 1.8, false).floor, Some(1.0));
    }

    #[test]
    fn low_gaps_and_ceilings_hold() {
        // Потолок на 2 м: в рост 1,8 проходим, прыжок упирается.
        let g = world(&[(IVec3::new(0, 2, 0), 0xff), (IVec3::new(1, 2, 0), 0xff)]);
        let m = step_in(&g, Vec3::new(0.5, 0.0, 0.5), Vec3::new(0.5, 0.5, 0.5), 0.3, 1.8, false);
        assert!(m.bumped && (m.pos.y - 0.2).abs() < 1e-4);
        // Плита под тем же потолком оставляет 1,5 м: не пускает.
        let g = world(&[(IVec3::new(1, 2, 0), 0xff), (IVec3::new(1, 0, 0), shapes::SLAB_LOW)]);
        let m = step_in(&g, Vec3::new(0.5, 0.0, 0.5), Vec3::new(1.4, 0.0, 0.5), 0.3, 1.8, true);
        assert!(m.pos.x < 1.0, "{}", m.pos);
    }
}
