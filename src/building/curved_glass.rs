//! Гнутое стекло: Г-образная стенка по двум точкам, угол скруглён. Одна часть на до девяти клеток.
//! Ноги идут по серединам клеток от угловой (главной) клетки до дальнего края последних.
//! `orient`: биты 0–1 и 2–3 — длины ног минус один, 4 и 5 — ноги в −X и −Z,
//! 8–11 — номер клетки (0 угол, дальше нога X, потом Z).

use super::blocks::Block;
use super::glass::{self, THICK};
use super::grid::Part;
use super::shapes::Quads;
use bevy::prelude::*;
use std::f32::consts::FRAC_PI_2;

/// Самая длинная нога, клеток.
const MAX_LEG: i32 = 4;
/// Радиус скругления не больше, м.
const MAX_RADIUS: f32 = 1.0;
/// Отрезков на скруглении.
const SEGMENTS: usize = 8;
const INDEX: u16 = 8;

fn legs(o: u16) -> (i32, i32) {
    (i32::from(o & 3) + 1, i32::from((o >> 2) & 3) + 1)
}

fn dirs(o: u16) -> (IVec3, IVec3) {
    (if o & 16 != 0 { IVec3::NEG_X } else { IVec3::X }, if o & 32 != 0 { IVec3::NEG_Z } else { IVec3::Z })
}

pub fn index(o: u16) -> u16 {
    (o >> INDEX) & 15
}

fn offset(o: u16, k: i32) -> IVec3 {
    let ((lx, _), (dx, dz)) = (legs(o), dirs(o));
    if k <= lx { dx * k } else { dz * (k - lx) }
}

/// Угловая клетка по любой из клеток.
pub fn master(cell: IVec3, o: u16) -> IVec3 {
    cell - offset(o, i32::from(index(o)))
}

/// Все клетки и их части, угловая первая.
pub fn pieces(cell: IVec3, part: Part) -> Vec<(IVec3, Part)> {
    let ((lx, lz), m) = (legs(part.orient), master(cell, part.orient));
    (0..=lx + lz).map(|k| (m + offset(part.orient, k), Part { orient: (part.orient & 63) | ((k as u16) << INDEX), ..part })).collect()
}

/// Часть по двум точкам. Угол — (x1, z2), с `flip` — (x2, z1). `None` — ноги не той длины.
pub fn from_points(a: IVec3, b: IVec3, flip: bool) -> Option<(IVec3, Part)> {
    let corner = if flip { IVec3::new(b.x, a.y, a.z) } else { IVec3::new(a.x, a.y, b.z) };
    let (x, z) = (a.x + b.x - corner.x * 2, a.z + b.z - corner.z * 2);
    let ok = |v: i32| (1..=MAX_LEG).contains(&v.abs());
    if !ok(x) || !ok(z) {
        return None;
    }
    let orient = (x.abs() - 1) as u16 | (((z.abs() - 1) as u16) << 2) | (u16::from(x < 0) << 4) | (u16::from(z < 0) << 5);
    Some((corner, Part { block: Block::Curved, mask: super::shapes::FULL, orient }))
}

/// Радиус скругления, клеток.
fn radius(o: u16) -> f32 {
    let (lx, lz) = legs(o);
    (lx.min(lz) as f32 * 0.5).min(MAX_RADIUS / super::grid::CELL)
}

/// Куда смотрит свободный край, если эта клетка последняя в ноге.
pub fn open_end(o: u16) -> Option<IVec3> {
    let ((lx, lz), (dx, dz)) = (legs(o), dirs(o));
    match i32::from(index(o)) {
        k if k == lx => Some(dx),
        k if k == lx + lz => Some(dz),
        _ => None,
    }
}

/// Путь по полу (в клетках от угла главной клетки): точка и нормаль вбок.
fn path(o: u16) -> Vec<(Vec3, Vec3)> {
    let ((lx, lz), (dx, dz)) = (legs(o), dirs(o));
    let (dx, dz) = (dx.as_vec3(), dz.as_vec3());
    let r = radius(o);
    let mid = Vec3::new(0.5, 0.0, 0.5);
    let mut out = vec![(mid + dx * (lx as f32 + 0.5), -dz)];
    for k in 0..=SEGMENTS {
        let (s, c) = (k as f32 / SEGMENTS as f32 * FRAC_PI_2).sin_cos();
        // Центр дуги — внутри угла, нормаль наружу.
        let n = -dz * c - dx * s;
        out.push((mid + (dx + dz) * r + n * r, n));
    }
    out.push((mid + dz * (lz as f32 + 0.5), -dx));
    out
}

pub fn build(q: &mut Quads, base: Vec3, o: u16) {
    let p = path(o);
    let total: f32 = p.windows(2).map(|w| w[0].0.distance(w[1].0)).sum();
    // Рисунок кончается целой клеткой: блики не режутся, рама только у свободных краёв.
    let scale = total.round().max(1.0) / total;
    let mut cuts: Vec<f32> = vec![0.0];
    for w in p.windows(2) {
        let (a, len) = (cuts[cuts.len() - 1], w[0].0.distance(w[1].0) * scale);
        cuts.push(a + len);
    }
    let count = total.round().max(1.0);
    for (w, at) in p.windows(2).zip(cuts.windows(2)) {
        let ((a, na), (b, nb)) = (w[0], w[1]);
        // Отрезок режется на границах клеток рисунка.
        let mut from = at[0];
        while from < at[1] - 1e-3 {
            let cell = (from + 1e-3).floor();
            let to = at[1].min(cell + 1.0);
            let k = |v: f32| (v - at[0]) / (at[1] - at[0]);
            let (f, g) = (k(from), k(to));
            let h = [na.lerp(nb, f), na.lerp(nb, g)].map(|n| n * THICK * 0.5);
            // Половина крайней клетки — с рамой, остальное без боков.
            let inner = cell > 0.5 && cell < count - 1.5;
            let add = if inner { 10.0 } else { 0.0 };
            let u = |v: f32| {
                let x = (v - cell).clamp(0.0, 1.0);
                // У крайних клеток рама только снаружи: внутренний край не доходит до последнего текселя.
                let x = if cell < 0.5 && count > 1.5 { x.min(0.92) } else { x };
                if cell > count - 1.5 && count > 1.5 { x.max(0.08) } else { x }
            };
            glass::wall(q, [base + a.lerp(b, f), base + a.lerp(b, g)], h, [u(from) + add, u(to) + add]);
            from = to;
        }
    }
    for (end, inner) in [(p[0], p[1]), (p[p.len() - 1], p[p.len() - 2])] {
        glass::end(q, base + end.0, (end.0 - inner.0).normalize());
    }
}

/// Коробки отрезков, попавших в эту клетку (0..1).
pub fn boxes(o: u16) -> Vec<(Vec3, Vec3)> {
    let shift = offset(o, i32::from(index(o))).as_vec3();
    let mut out = Vec::new();
    for w in path(o).windows(2) {
        // Толщина — только поперёк, иначе прямая вылезла бы за край.
        let pts = w.iter().flat_map(|(p, n)| [*p + *n * THICK * 0.5, *p - *n * THICK * 0.5]);
        let (lo, hi) = pts.fold((Vec3::MAX, Vec3::MIN), |(lo, hi), p| (lo.min(p), hi.max(p)));
        let (lo, hi) = ((lo - shift).max(Vec3::ZERO), (hi + Vec3::Y - shift).min(Vec3::ONE));
        if (hi - lo).min_element() > 1e-3 {
            out.push((lo, hi));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::building::grid::Grid;

    #[test]
    fn corner_choice_and_leg_limits() {
        let (a, b) = (IVec3::new(2, 7, -3), IVec3::new(5, 7, -5));
        let (c, p) = from_points(a, b, false).unwrap();
        assert_eq!(c, IVec3::new(2, 7, -5));
        assert_eq!((legs(p.orient), dirs(p.orient)), ((3, 2), (IVec3::X, IVec3::Z)));
        let (c, p) = from_points(a, b, true).unwrap();
        assert_eq!(c, IVec3::new(5, 7, -3));
        assert_eq!((legs(p.orient), dirs(p.orient)), ((3, 2), (IVec3::NEG_X, IVec3::NEG_Z)));
        assert!(from_points(a, a + IVec3::X, false).is_none() && from_points(a, a, true).is_none());
        for (n, ok) in [(1, true), (4, true), (5, false)] {
            assert_eq!(from_points(a, a + IVec3::new(n, 0, -1), false).is_some(), ok);
            assert_eq!(from_points(a, a + IVec3::new(1, 0, n), true).is_some(), ok);
        }
        // Обе точки — концы.
        for flip in [false, true] {
            let (c, p) = from_points(a, b, flip).unwrap();
            let cells: Vec<IVec3> = pieces(c, p).into_iter().map(|c| c.0).collect();
            assert!(cells.contains(&a) && cells.contains(&b) && cells.len() == 6);
        }
    }

    #[test]
    fn radius_is_half_of_the_short_leg_and_capped() {
        assert_eq!(radius(0), 0.5);
        assert_eq!(radius(1 << 2), 0.5);
        assert!((radius(3 | 3 << 2) * crate::building::grid::CELL - MAX_RADIUS).abs() < 1e-5);
    }

    #[test]
    fn every_shape_is_valid() {
        for o in 0..64u16 {
            let part = Part { block: Block::Curved, mask: 0xff, orient: o };
            let at = IVec3::new(14, 3, -1);
            let all = pieces(at, part);
            let mut q = Quads::default();
            build(&mut q, Vec3::ZERO, o);
            q.check();
            // Меш не вылезает из своих клеток, и в каждой клетке есть коробка.
            for v in &q.pos {
                let v = Vec3::from(*v) + at.as_vec3();
                let inside = |c: IVec3| v.cmpge(c.as_vec3() - 1e-3).all() && v.cmple(c.as_vec3() + 1.0 + 1e-3).all();
                assert!(all.iter().any(|c| inside(c.0)), "{o} {v}");
            }
            for (c, p) in &all {
                assert!(!p.boxes().is_empty());
                assert_eq!((master(*c, p.orient), pieces(*c, *p)), (at, all.clone()));
            }
            assert_eq!(all.iter().filter(|c| open_end(c.1.orient).is_some()).count(), 2);
            // Ломается с любой клетки целиком.
            for (c, _) in &all {
                let mut g = Grid::default();
                assert!(g.add(at, part) && !g.add(*c, part));
                assert_eq!(g.remove(*c, 6).unwrap().block, Block::Curved);
                assert!(g.is_empty());
            }
        }
    }

    #[test]
    fn busy_cell_rejects_and_pane_joins_the_end() {
        let (c, p) = from_points(IVec3::new(3, 0, 0), IVec3::new(0, 0, 2), true).unwrap();
        let mut g = Grid::default();
        g.add(c + IVec3::X * 2, Part { block: Block::StonePillar, mask: crate::building::shapes::pillar(0), orient: 0 });
        // С этим углом ноги идут от (0, 0): одна в +X, другая в +Z.
        assert_eq!(c, IVec3::ZERO);
        assert!(!g.add(c, p) && g.mask(c) == 0);
        let mut g = Grid::default();
        assert!(g.add(c, p));
        let end = IVec3::new(4, 0, 0);
        g.add(end, Part { block: Block::Pane, mask: 0xff, orient: 16 });
        assert_eq!(g.cell(end).unwrap().parts[0].orient & 15, 2);
        // Сбоку от стенки связи нет.
        let side = IVec3::new(2, 0, -1);
        g.add(side, Part { block: Block::Pane, mask: 0xff, orient: 0 });
        assert_eq!(g.cell(side).unwrap().parts[0].orient & 15, 0);
    }
}
