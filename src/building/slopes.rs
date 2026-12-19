//! Скошенные формы в общем меше чанка (Update 6.2, этап 3): скат крыши, внешний и внутренний углы, конёк, арка.
//!
//! - Нулевой поворот: высокая сторона — −Z (у углов — угол −X −Z), конёк идёт вдоль X, у арки опора у −Z,
//!   проём открыт в +Z (две арки навстречу — полный свод). Поворот — `doors::turn`, как у лестниц.
//! - Бит 4 в `orient` — вверх ногами (у конька и арки его нет).
//! - Занятость — маска октантов (`mask`), соседние грани эти формы не прячут (`Grid::cover`).
//! - Скат идёт под 45°, поэтому угол, скат и конёк стыкуются краями: высота на общей грани одинаковая.

use super::blocks::{Block, Form};
use super::doors::turn;
use super::grid::Part;
use super::shapes::{self, Quads};
use crate::hands::voxel::Vox;
use bevy::prelude::*;
use std::f32::consts::FRAC_PI_2;

/// Свес крыши за край клетки и толщина свеса (в клетках).
pub const EAVE: f32 = 0.15;
const EAVE_THICK: f32 = 0.1;
/// Накладка конька: полуширина и подъём над скатом.
const CAP: f32 = 0.16;
const CAP_LIFT: f32 = 0.07;
/// Радиус проёма арки.
const ARCH_R: f32 = 0.82;
const ARCH_STEPS: usize = 8;

const FLIP: u16 = 4;

/// Занятые октанты при повороте `rot`.
pub fn mask(form: Form, rot: u8, flip: bool) -> u8 {
    let base: u8 = match form {
        Form::RoofOuter => shapes::SLAB_LOW | 1 << 2,
        Form::RoofInner => 0x7f,
        Form::RoofRidge => return shapes::SLAB_LOW,
        Form::Arch => return shapes::stairs(rot, true),
        _ => return shapes::stairs(rot, flip),
    };
    let mut out = 0;
    for q in (0..8).filter(|q| base & (1 << q) != 0) {
        let mut p = Vec3::new((q & 1) as f32, (q >> 1 & 1) as f32, (q >> 2 & 1) as f32) * 0.5 + 0.25;
        if flip {
            p.y = 1.0 - p.y;
        }
        let p = turn(p, u16::from(rot));
        out |= 1 << (u8::from(p.x > 0.5) | u8::from(p.y > 0.5) << 1 | u8::from(p.z > 0.5) << 2);
    }
    out
}

/// Треугольник; обход выбирается так, чтобы нормаль смотрела по `out`.
fn tri(q: &mut Quads, [a, mut b, mut c]: [Vec3; 3], out: Vec3) {
    let mut n = (b - a).cross(c - a).normalize_or_zero();
    if n == Vec3::ZERO {
        return;
    }
    if n.dot(out) < 0.0 {
        std::mem::swap(&mut b, &mut c);
        n = -n;
    }
    // Четвёртая вершина не рисуется: она держит счёт «по четыре на грань» для призрака (`ghost_thin`).
    let k = q.pos.len() as u32;
    for p in [a, b, c, c] {
        q.pos.push(p.to_array());
        q.nor.push(n.to_array());
        q.uv.push([0.0, 0.0]);
    }
    q.idx.extend([k, k + 1, k + 2]);
}

/// Выпуклая грань при нулевом повороте: углы и сторона, куда она смотрит.
type Poly = (Vec<Vec3>, Vec3);

fn v(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3::new(x, y, z)
}

fn x_to_z(p: Vec3) -> Vec3 {
    v(p.z, p.y, p.x)
}

/// Свес у края z = 1 от `x0` до `x1` (`x1` внизу — `far`, у внешнего угла он длиннее): низ и торец.
fn eave(out: &mut Vec<Poly>, far: f32) {
    let (e, t) = (1.0 + EAVE, EAVE_THICK);
    out.push((vec![v(0.0, 0.0, 1.0), v(1.0, 0.0, 1.0), v(far, -EAVE - t, e), v(0.0, -EAVE - t, e)], v(0.0, -1.0, -0.6)));
    out.push((vec![v(0.0, -EAVE - t, e), v(far, -EAVE - t, e), v(far, -EAVE, e), v(0.0, -EAVE, e)], Vec3::Z));
}

/// Боковина свеса в плоскости x.
fn eave_side(out: &mut Vec<Poly>, x: f32, n: Vec3) {
    let (e, t) = (1.0 + EAVE, EAVE_THICK);
    out.push((vec![v(x, 0.0, 1.0), v(x, -EAVE - t, e), v(x, -EAVE, e)], n));
}

fn floor() -> Poly {
    (vec![v(0.0, 0.0, 0.0), v(1.0, 0.0, 0.0), v(1.0, 0.0, 1.0), v(0.0, 0.0, 1.0)], Vec3::NEG_Y)
}

fn wall_z0() -> Poly {
    (vec![v(0.0, 0.0, 0.0), v(1.0, 0.0, 0.0), v(1.0, 1.0, 0.0), v(0.0, 1.0, 0.0)], Vec3::NEG_Z)
}

/// Зеркало относительно x = z: грань другой стороны угла.
fn mirrored(p: &Poly) -> Poly {
    (p.0.iter().map(|p| x_to_z(*p)).collect(), x_to_z(p.1))
}

fn polys(form: Form) -> Vec<Poly> {
    let e = 1.0 + EAVE;
    let mut out: Vec<Poly> = Vec::new();
    match form {
        Form::RoofOuter => {
            // Высота 1 − max(x, z): два ската сходятся в ребро к дальнему углу.
            let mut half = vec![
                (vec![v(0.0, 1.0, 0.0), v(0.0, -EAVE, e), v(e, -EAVE, e)], v(0.0, 1.0, 1.0)),
                (vec![v(0.0, 0.0, 0.0), v(0.0, 0.0, 1.0), v(0.0, 1.0, 0.0)], Vec3::NEG_X),
            ];
            eave(&mut half, e);
            eave_side(&mut half, 0.0, Vec3::NEG_X);
            out.extend(half.iter().map(mirrored));
            out.extend(half);
            out.push(floor());
        }
        Form::RoofInner => {
            // Высота 1 − min(x, z): два ската сходятся в ендову.
            let half = [
                (vec![v(0.0, 1.0, 0.0), v(1.0, 1.0, 0.0), v(1.0, 0.0, 1.0)], v(0.0, 1.0, 1.0)),
                (vec![v(1.0, 0.0, 0.0), v(1.0, 0.0, 1.0), v(1.0, 1.0, 0.0)], Vec3::X),
                wall_z0(),
            ];
            out.extend(half.iter().map(mirrored));
            out.extend(half);
            out.push(floor());
        }
        Form::RoofRidge => {
            // Два ската до середины клетки и накладка сверху; свесы ложатся на скаты соседей.
            let c = 0.5 + CAP;
            for s in [1.0f32, -1.0] {
                let m = |p: Vec3| if s > 0.0 { p } else { v(p.x, p.y, 1.0 - p.z) };
                let n = |p: Vec3| p * v(1.0, 1.0, s);
                let mut add = |pts: &[Vec3], out_n: Vec3| out.push((pts.iter().map(|p| m(*p)).collect(), n(out_n)));
                add(&[v(0.0, 0.5, 0.5), v(1.0, 0.5, 0.5), v(1.0, 0.0, 1.0), v(0.0, 0.0, 1.0)], v(0.0, 1.0, 1.0));
                add(&[v(0.0, 0.5 + CAP_LIFT, 0.5), v(1.0, 0.5 + CAP_LIFT, 0.5), v(1.0, 0.5 - CAP + CAP_LIFT, c), v(0.0, 0.5 - CAP + CAP_LIFT, c)], v(0.0, 1.0, 1.0));
                add(&[v(0.0, 0.5 - CAP, c), v(1.0, 0.5 - CAP, c), v(1.0, 0.5 - CAP + CAP_LIFT, c), v(0.0, 0.5 - CAP + CAP_LIFT, c)], Vec3::Z);
                for (x, side) in [(0.0, Vec3::NEG_X), (1.0, Vec3::X)] {
                    add(&[v(x, 0.0, 0.5), v(x, 0.0, 1.0), v(x, 0.5, 0.5)], side);
                    add(&[v(x, 0.5, 0.5), v(x, 0.5 - CAP, c), v(x, 0.5 - CAP + CAP_LIFT, c), v(x, 0.5 + CAP_LIFT, 0.5)], side);
                }
            }
            out.push(floor());
        }
        Form::Arch => {
            let at = |k: usize| {
                let a = k as f32 / ARCH_STEPS as f32 * FRAC_PI_2;
                v(0.0, a.sin() * ARCH_R, 1.0 - a.cos() * ARCH_R)
            };
            // Край клетки напротив точки дуги: сперва по стене z = 0, от угла — по верху.
            let edge = |k: usize| {
                let h = ARCH_STEPS / 2;
                if k <= h { v(0.0, k as f32 / h as f32, 0.0) } else { v(0.0, 1.0, (k - h) as f32 / (ARCH_STEPS - h) as f32) }
            };
            for k in 0..ARCH_STEPS {
                let (a, b) = (at(k), at(k + 1));
                let mid = (a + b) * 0.5;
                out.push((vec![a, b, b + Vec3::X, a + Vec3::X], v(0.0, -mid.y, 1.0 - mid.z)));
                for (x, n) in [(0.0, Vec3::NEG_X), (1.0, Vec3::X)] {
                    out.push(([a, b, edge(k + 1), edge(k)].map(|p| p + Vec3::X * x).to_vec(), n));
                }
            }
            out.push((vec![v(0.0, 0.0, 0.0), v(1.0, 0.0, 0.0), v(1.0, 0.0, 1.0 - ARCH_R), v(0.0, 0.0, 1.0 - ARCH_R)], Vec3::NEG_Y));
            out.push((vec![v(0.0, ARCH_R, 1.0), v(1.0, ARCH_R, 1.0), v(1.0, 1.0, 1.0), v(0.0, 1.0, 1.0)], Vec3::Z));
            out.push((vec![v(0.0, 1.0, 0.0), v(1.0, 1.0, 0.0), v(1.0, 1.0, 1.0), v(0.0, 1.0, 1.0)], Vec3::Y));
            out.push(wall_z0());
        }
        _ => {
            out.push((vec![v(0.0, 1.0, 0.0), v(1.0, 1.0, 0.0), v(1.0, -EAVE, e), v(0.0, -EAVE, e)], v(0.0, 1.0, 1.0)));
            out.push(floor());
            out.push(wall_z0());
            eave(&mut out, 1.0);
            for (x, n) in [(0.0, Vec3::NEG_X), (1.0, Vec3::X)] {
                out.push((vec![v(x, 0.0, 0.0), v(x, 0.0, 1.0), v(x, 1.0, 0.0)], n));
                eave_side(&mut out, x, n);
            }
        }
    }
    out
}

/// Форма в клетке с углом `base`.
pub fn build(q: &mut Quads, base: Vec3, part: Part) {
    let form = part.block.form();
    let flip = part.orient & FLIP != 0;
    let up = |p: Vec3, full: f32| if flip { Vec3::new(p.x, full - p.y, p.z) } else { p };
    for (pts, n) in polys(form) {
        let p: Vec<Vec3> = pts.iter().map(|p| base + turn(up(*p, 1.0), part.orient)).collect();
        let n = turn(up(n, 0.0) + 0.5, part.orient) - 0.5;
        for k in 1..p.len() - 1 {
            tri(q, [p[0], p[k], p[k + 1]], n);
        }
    }
}

/// Меш одной части; начало — середина клетки.
pub fn mesh(part: Part) -> Mesh {
    let mut q = Quads::default();
    build(&mut q, Vec3::splat(-0.5), part);
    q.mesh()
}

/// Высота верха над полом в точке клетки (0..1) — для кубиков иконки.
fn top(form: Form, x: f32, z: f32) -> f32 {
    match form {
        Form::RoofOuter => 1.0 - x.max(z),
        Form::RoofInner => 1.0 - x.min(z),
        Form::RoofRidge => 0.56 - (z - 0.5).abs(),
        Form::Arch => 1.0,
        _ => 1.0 - z,
    }
}

/// Кубики для иконки и руки: ряды соломы или черепицы по скату, у арки — рисунок её камня.
pub fn vox(block: Block) -> Vox {
    const N: i32 = 16;
    let form = block.form();
    let straw = block.base() == Block::Roof;
    let mut m = Vox::default();
    for z in 0..N {
        for x in 0..N {
            let (fx, fz) = ((x as f32 + 0.5) / N as f32, (z as f32 + 0.5) / N as f32);
            let high = (top(form, fx, fz) * N as f32).ceil().clamp(1.0, N as f32) as i32 - 1;
            for y in 0..=high {
                let c = if form == Form::Arch {
                    let fy = (y as f32 + 0.5) / N as f32;
                    if Vec2::new(fy, 1.0 - fz).length() < ARCH_R {
                        continue;
                    }
                    if x == N - 1 || x == 0 { block.texel(z, N - 1 - y, false) } else { block.texel(x, N - 1 - y, y == high) }
                } else if straw {
                    let row = (high - y + (x / 3) % 2) / 4;
                    if (high - y) % 4 == 3 {
                        [0.48, 0.35, 0.13]
                    } else if super::blocks::noise(x, row * 7 + y, 51) < 0.3 {
                        [0.66, 0.51, 0.18]
                    } else if y == high {
                        [0.89, 0.78, 0.42]
                    } else {
                        [0.79, 0.64, 0.26]
                    }
                } else {
                    // Черепица: рисунок по высоте, вдоль ската — та сторона, что поперёк уклона.
                    let along = if form == Form::RoofOuter && fx > fz || form == Form::RoofInner && fx < fz { z } else { x };
                    block.texel(along, N - 1 - y, false)
                };
                // Арка на значке — боком к зрителю: виден проём.
                let at = if form == Form::Arch { IVec3::new(z, y, x) } else { IVec3::new(x, y, z) };
                m.set(at, c);
            }
        }
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Block; 4] = [Block::TileRoof, Block::TileOuter, Block::TileInner, Block::StoneArch];

    /// Обход и нормали верны, вершины не улетают из клетки (кроме свеса).
    #[test]
    fn slopes_are_valid_in_every_turn() {
        for block in ALL.into_iter().chain([Block::TileRidge, Block::Roof, Block::ThatchRidge]) {
            for orient in 0..8u16 {
                let mut q = Quads::default();
                build(&mut q, Vec3::ZERO, Part { block, mask: shapes::FULL, orient });
                q.check();
                assert!(q.pos.iter().flatten().all(|c| (-0.3..=1.3).contains(c)), "{block:?} {orient}");
            }
        }
    }

    /// Маска — там же, где сама форма: в середине занятого верхнего октанта форма выше половины клетки.
    #[test]
    fn masks_follow_the_shape() {
        for (form, n) in [(Form::Roof, 6), (Form::RoofOuter, 5), (Form::RoofInner, 7), (Form::RoofRidge, 4), (Form::Arch, 6)] {
            for rot in 0..4u8 {
                assert_eq!(mask(form, rot, false).count_ones(), n, "{form:?}");
                if matches!(form, Form::RoofRidge | Form::Arch) {
                    continue;
                }
                for (x, z) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                    let p = turn(Vec3::new(x, 0.75, z), u16::from(rot));
                    let bit = 1 << (u8::from(p.x > 0.5) | 2 | u8::from(p.z > 0.5) << 2);
                    assert_eq!(mask(form, rot, false) & bit != 0, top(form, x, z) > 0.5, "{form:?} {rot} {x} {z}");
                    assert_eq!(mask(form, rot, true) & (bit >> 2) != 0, top(form, x, z) > 0.5, "вверх ногами");
                }
            }
        }
    }

    /// Угол стыкуется со скатами: на общей грани высота одинаковая.
    #[test]
    fn corners_meet_straight_slopes() {
        for k in 0..=10 {
            let t = k as f32 / 10.0;
            // Внешний: сосед слева — скат с высокой стороной −Z, сзади — со стороной −X.
            assert!((top(Form::RoofOuter, 0.0, t) - (1.0 - t)).abs() < 1e-6);
            assert!((top(Form::RoofOuter, t, 0.0) - (1.0 - t)).abs() < 1e-6);
            // Внутренний: скаты справа и спереди.
            assert!((top(Form::RoofInner, 1.0, t) - (1.0 - t)).abs() < 1e-6);
            assert!((top(Form::RoofInner, t, 1.0) - (1.0 - t)).abs() < 1e-6);
        }
    }
}
