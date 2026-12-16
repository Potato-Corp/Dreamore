//! Мебель: стул, стол, подвесная лампа — отдельные модели, как двери (клетка `FULL`, бьют и держат тело
//! по своим коробкам `boxes`). Соломенная крыша — скат в общем меше чанка (`roof`), занятость как у лестницы.
//! Вид сетки: перёд — +Z, поворот `orient & 3` как у станций. Сидеть пока нельзя: место для этого —
//! `seat` (высота сиденья), его прочитает будущая система «сесть на E».

use super::blocks::Block;
use super::grid::{self, CELL, Part};
use super::shapes::Quads;
use crate::hands::voxel::Vox;
use crate::qol::light_sources::LightSource;
use bevy::light::NotShadowCaster;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use std::f32::consts::FRAC_PI_2;

/// Кубиков на клетку.
const N: i32 = 16;
const POP: f32 = 0.12;
/// Свес крыши за край клетки и толщина свеса (в клетках).
const EAVE: f32 = 0.15;
const EAVE_THICK: f32 = 0.1;

type Rgb = [f32; 3];
const IRON: Rgb = [0.30, 0.31, 0.35];
const SHINE: Rgb = [0.56, 0.58, 0.64];
const BRASS: Rgb = [0.85, 0.66, 0.24];

/// Бит `orient` лампы: стоит на полу (без цепи), а не висит (правки 2026-12-12c).
pub const LAMP_STAND: u16 = 32;
/// Насколько стоящая лампа ниже висящей: низ корпуса на полу (кубиков).
const STAND_DROP: f32 = 1.9;

fn standing(part: Part) -> bool {
    part.block == Block::Lamp && part.orient & LAMP_STAND != 0
}

/// Высота сиденья стула, м (крючок для «сесть»).
#[allow(dead_code)]
pub const SEAT: f32 = CELL * 9.0 / 16.0;

/// Доски: щель, тёмные волокна, светлая кромка, основа (`blocks::PALM_PLANKS`, `MAPLE_PLANKS`).
type Wood = [Rgb; 4];

fn board(w: &Wood, across: i32, along: i32) -> Rgb {
    let h = super::blocks::noise(across, along / 3, 23);
    match across.rem_euclid(4) {
        3 => w[0],
        _ if h < 0.22 => w[1],
        0 => w[2],
        _ => w[3],
    }
}

fn leg(w: &Wood, p: IVec3) -> Rgb {
    if p.y % 4 == 0 { shade(w[1], 0.84) } else { w[1] }
}

pub fn shade(c: Rgb, k: f32) -> Rgb {
    c.map(|v| (v * k).min(1.0))
}

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}

fn cube(m: &mut Vox, a: [i32; 3], b: [i32; 3], f: impl Fn(IVec3) -> Rgb) {
    m.block(IVec3::from(a), IVec3::from(b), f);
}

/// Стул: четыре ноги, сиденье из досок, спинка с двумя планками сзади (−Z).
fn chair(w: &Wood) -> Vox {
    let mut m = Vox::default();
    for (x, z) in [(2, 2), (12, 2), (2, 12), (12, 12)] {
        cube(&mut m, [x, 0, z], [x + 1, 7, z + 1], |p| leg(w, p));
    }
    cube(&mut m, [1, 7, 1], [14, 8, 14], |p| {
        if p.y == 8 {
            board(w, p.x, p.z)
        } else {
            shade(w[1], 0.89)
        }
    });
    for x in [2, 12] {
        cube(&mut m, [x, 9, 1], [x + 1, 15, 2], |p| leg(w, p));
    }
    cube(&mut m, [3, 14, 1], [11, 15, 2], |p| board(w, p.y, p.x));
    for x in [5, 9] {
        cube(&mut m, [x, 9, 1], [x + 1, 13, 2], |_| mix(w[1], w[3], 0.6));
    }
    m
}

/// Стол: столешница с тёмной кромкой, царга, четыре ноги.
fn table(w: &Wood) -> Vox {
    let mut m = Vox::default();
    cube(&mut m, [0, 13, 0], [15, 14, 15], |p| {
        let rim = p.x == 0 || p.z == 0 || p.x == N - 1 || p.z == N - 1;
        if rim && p.y == 13 {
            w[0]
        } else if rim {
            mix(w[1], w[3], 0.6)
        } else {
            board(w, p.z, p.x)
        }
    });
    cube(&mut m, [1, 12, 1], [14, 12, 14], |p| {
        if p.x == 1 || p.z == 1 || p.x == 14 || p.z == 14 {
            shade(w[1], 0.89)
        } else {
            w[0]
        }
    });
    for (x, z) in [(1, 1), (13, 1), (1, 13), (13, 13)] {
        cube(&mut m, [x, 0, z], [x + 1, 11, z + 1], |p| leg(w, p));
    }
    m
}

/// Что за мебель и из чего (Prerelease Update Part 2).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Look {
    Chair(Wood),
    Table(Wood),
    Pouf(Rgb),
    Tumba(Rgb),
    /// Ковёр: основа и узор.
    Rug(Rgb, Rgb),
}

/// Цвета ковра: красная основа, песочный узор.
pub const RUG: (Rgb, Rgb) = ([0.62, 0.17, 0.16], [0.93, 0.78, 0.50]);

pub const WHITE_FABRIC: Rgb = [0.98, 0.90, 0.76];
pub const WHITE_QUARTZ: Rgb = [0.99, 0.92, 0.80];

/// Коричневый краситель из камыша.
pub const BROWN: Rgb = [0.45, 0.27, 0.14];

/// Цвет по номеру: белый, чёрный, серый, красный, зелёный, оранжевый, жёлтый, синий, розовый, коричневый.
fn color(k: usize, white: Rgb) -> Rgb {
    [
        white,
        [0.17, 0.17, 0.19],
        [0.56, 0.57, 0.60],
        [0.74, 0.20, 0.19],
        [0.32, 0.58, 0.34],
        [0.93, 0.54, 0.20],
        [0.95, 0.78, 0.22],
        [0.27, 0.42, 0.84],
        [0.92, 0.56, 0.72],
        BROWN,
    ][k]
}

pub fn look(block: Block) -> Option<Look> {
    use super::blocks::{MAPLE_PLANKS, PALM_PLANKS};
    const POUFS: [Block; 10] = [
        Block::Pouf,
        Block::PoufBlack,
        Block::PoufGrey,
        Block::PoufRed,
        Block::PoufGreen,
        Block::PoufOrange,
        Block::PoufYellow,
        Block::PoufBlue,
        Block::PoufPink,
        Block::PoufBrown,
    ];
    const TUMBAS: [Block; 10] = [
        Block::Tumba,
        Block::TumbaBlack,
        Block::TumbaGrey,
        Block::TumbaRed,
        Block::TumbaGreen,
        Block::TumbaOrange,
        Block::TumbaYellow,
        Block::TumbaBlue,
        Block::TumbaPink,
        Block::TumbaBrown,
    ];
    if let Some(k) = POUFS.iter().position(|b| *b == block) {
        return Some(Look::Pouf(color(k, WHITE_FABRIC)));
    }
    if let Some(k) = TUMBAS.iter().position(|b| *b == block) {
        return Some(Look::Tumba(color(k, WHITE_QUARTZ)));
    }
    match block {
        Block::Chair => Some(Look::Chair(PALM_PLANKS)),
        Block::MapleChair => Some(Look::Chair(MAPLE_PLANKS)),
        Block::Table => Some(Look::Table(PALM_PLANKS)),
        Block::MapleTable => Some(Look::Table(MAPLE_PLANKS)),
        Block::Rug => Some(Look::Rug(RUG.0, RUG.1)),
        _ => None,
    }
}

/// Цвет ткани пуфика или камня тумбы.
pub fn tint(block: Block) -> Option<Rgb> {
    match look(block)? {
        Look::Pouf(c) | Look::Tumba(c) | Look::Rug(c, _) => Some(c),
        _ => None,
    }
}

/// Пуфик кубиками (иконка, рука): пузатый бочонок со швами, пуговица сверху.
fn pouf_vox(c: Rgb) -> Vox {
    let mut m = Vox::default();
    for y in 0..8 {
        let r = match y {
            0 | 7 => 5.8f32,
            1 | 6 => 6.7,
            _ => 7.1,
        };
        cube(&mut m, [1, y, 1], [14, y, 14], |p| {
            let (dx, dz) = (p.x as f32 - 7.5, p.z as f32 - 7.5);
            let seam = (dz.atan2(dx) * 4.0).sin();
            let top = shade(c, 1.06);
            if p.y == 7 { top } else if seam > 0.85 { shade(c, 0.84) } else { c }
        });
        m = m.retain(|p| p.y != y || Vec2::new(p.x as f32 - 7.5, p.z as f32 - 7.5).length() <= r);
    }
    m.set(IVec3::new(7, 8, 7), shade(c, 0.7));
    m
}

/// Ковёр кубиками (в руке и на значке): овал с кольцами, как коврик в избе.
fn rug_vox(c: Rgb, p: Rgb) -> Vox {
    let mut m = Vox::default();
    for x in 0..16 {
        for z in 0..16 {
            let (u, v) = ((x as f32 - 7.5) / 5.8, (z as f32 - 7.5) / 8.0);
            let r = (u * u + v * v).sqrt();
            if r <= 1.0 {
                m.set(IVec3::new(x, 0, z), rug_texel(c, p, 0.0, r));
            }
        }
    }
    m
}

/// Узор ковра (как коврик в избе): `v` — расстояние от середины овала (0..1); `u` не нужен.
/// Кайма, светлое кольцо, середина.
pub fn rug_texel(_c: Rgb, _p: Rgb, _u: f32, v: f32) -> Rgb {
    if v > 0.75 {
        [0.52, 0.22, 0.18]
    } else if v > 0.45 {
        [0.82, 0.74, 0.56]
    } else {
        [0.62, 0.30, 0.22]
    }
}

/// Тумба кубиками: тёмная ножка-цилиндр, круглая каменная столешница с прожилками.
fn tumba_vox(c: Rgb) -> Vox {
    let mut m = Vox::default();
    for y in 0..9 {
        let r = if y < 5 { 4.6f32 } else { 7.4 };
        cube(&mut m, [0, y, 0], [15, y, 15], |p| {
            let d = Vec2::new(p.x as f32 - 7.5, p.z as f32 - 7.5).length();
            if p.y < 5 {
                shade(c, 0.78)
            } else if p.y == 8 && d < 6.5 && (p.x * 3 + p.z * 2) % 11 == 0 {
                shade(c, 0.82)
            } else if p.y == 5 || d > 6.6 {
                shade(c, 0.9)
            } else {
                c
            }
        });
        m = m.retain(|p| p.y != y || Vec2::new(p.x as f32 - 7.5, p.z as f32 - 7.5).length() <= r);
    }
    m
}

/// Фонарь: цепь от потолка, крышка, железные стойки, латунное дно. Стёкла — в `lamp_glow`.
fn lamp() -> Vox {
    let mut m = Vox::default();
    for y in 11..N {
        m.set(IVec3::new(7, y, 7), if y % 2 == 0 { SHINE } else { IRON });
    }
    cube(&mut m, [6, 11, 6], [8, 11, 8], |_| IRON);
    cube(&mut m, [5, 10, 5], [10, 10, 10], |p| {
        if (p.x + p.z) % 3 == 0 { SHINE } else { IRON }
    });
    for (x, z) in [(5, 5), (10, 5), (5, 10), (10, 10)] {
        cube(&mut m, [x, 3, z], [x, 9, z], |_| IRON);
    }
    cube(&mut m, [5, 2, 5], [10, 2, 10], |p| {
        if p.x == 5 || p.z == 5 {
            [1.0, 0.86, 0.48]
        } else {
            BRASS
        }
    });
    m
}

/// Светящиеся стёкла фонаря и огонёк внутри (без света сцены).
fn lamp_glow() -> Vox {
    let mut m = Vox::default();
    let warm = |p: IVec3| -> Rgb {
        let k = 0.85 + 0.15 * super::blocks::noise(p.x + p.z, p.y, 41);
        if p.y == 8 {
            [0.95 * k, 0.70 * k, 0.36 * k]
        } else {
            [k, 0.84 * k, 0.52 * k]
        }
    };
    cube(&mut m, [6, 3, 5], [9, 8, 5], warm);
    cube(&mut m, [6, 3, 10], [9, 8, 10], warm);
    cube(&mut m, [5, 3, 6], [5, 8, 9], warm);
    cube(&mut m, [10, 3, 6], [10, 8, 9], warm);
    m
}

/// Крыша для иконки и руки: клин, высокая сторона сзади (−Z), ряды соломы.
fn roof_model() -> Vox {
    let mut m = Vox::default();
    for z in 0..N {
        let top = N - 1 - z;
        for y in 0..=top {
            for x in 0..N {
                let row = (top - y + (x / 3) % 2) / 4;
                let c = if (top - y) % 4 == 3 {
                    [0.48, 0.35, 0.13]
                } else if super::blocks::noise(x, row * 7 + y, 51) < 0.3 {
                    [0.66, 0.51, 0.18]
                } else if y == top {
                    [0.89, 0.78, 0.42]
                } else {
                    [0.79, 0.64, 0.26]
                };
                m.set(IVec3::new(x, y, z), c);
            }
        }
    }
    m
}

/// Модель для иконки и руки (угол в нуле).
pub fn model(block: Block) -> Vox {
    match look(block) {
        Some(Look::Chair(w)) => return chair(&w),
        Some(Look::Table(w)) => return table(&w),
        Some(Look::Pouf(c)) => return pouf_vox(c),
        Some(Look::Tumba(c)) => return tumba_vox(c),
        Some(Look::Rug(c, p)) => return rug_vox(c, p),
        None => {}
    }
    match block {
        Block::Lamp => {
            let mut m = lamp();
            let g = lamp_glow();
            for x in 0..N {
                for y in 0..N {
                    for z in 0..N {
                        if let Some(c) = g.get(IVec3::new(x, y, z)) {
                            m.set(IVec3::new(x, y, z), c);
                        }
                    }
                }
            }
            m
        }
        _ => roof_model(),
    }
}

/// Коробки при нулевом повороте (клетка 0..1).
fn local_boxes(block: Block) -> Vec<(Vec3, Vec3)> {
    let b = |a: [i32; 3], c: [i32; 3]| {
        (
            Vec3::from(a.map(|v| v as f32 / 16.0)),
            Vec3::from(c.map(|v| v as f32 / 16.0)),
        )
    };
    match look(block) {
        Some(Look::Chair(_)) => return vec![b([1, 0, 1], [15, 9, 15]), b([2, 9, 1], [14, 16, 3])],
        Some(Look::Pouf(_)) | Some(Look::Tumba(_)) => return vec![b([1, 0, 1], [15, 9, 15])],
        Some(Look::Rug(..)) => return vec![b([1, 0, 0], [15, 1, 16])],
        _ => {}
    }
    match block {
        Block::Table | Block::MapleTable => {
            let mut v = vec![b([0, 12, 0], [16, 15, 16])];
            v.extend(
                [(1, 1), (13, 1), (1, 13), (13, 13)].map(|(x, z)| b([x, 0, z], [x + 2, 12, z + 2])),
            );
            v
        }
        _ => vec![b([5, 2, 5], [11, 11, 11]), b([7, 11, 7], [9, 16, 9])],
    }
}

/// Коробки части (клетка 0..1): по ним бьют, целятся и упираются.
pub fn boxes(part: Part) -> Vec<(Vec3, Vec3)> {
    let list = if standing(part) {
        vec![(Vec3::new(5.0, 0.0, 5.0) / 16.0, Vec3::new(11.0, 12.5, 11.0) / 16.0)]
    } else {
        local_boxes(part.block)
    };
    list.into_iter()
        .map(|(lo, hi)| {
            let (a, b) = (
                super::doors::turn(lo, part.orient),
                super::doors::turn(hi, part.orient),
            );
            (a.min(b), a.max(b))
        })
        .collect()
}

// ---------- Крыша в общем меше ----------

/// Треугольник; обход выбирается так, чтобы нормаль смотрела по `out`.
fn tri(q: &mut Quads, [a, mut b, mut c]: [Vec3; 3], out: Vec3) {
    let mut n = (b - a).cross(c - a).normalize();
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

/// Скат крыши в клетке `base`: клин (высокая сторона там же, где у лестницы) и свес у низкого края.
pub fn roof(q: &mut Quads, base: Vec3, part: Part) {
    let flip = part.orient & 4 != 0;
    let put = |p: Vec3| {
        let p = if flip {
            Vec3::new(p.x, 1.0 - p.y, p.z)
        } else {
            p
        };
        base + super::doors::turn(p, part.orient)
    };
    let dir = |n: Vec3| {
        let n = if flip { Vec3::new(n.x, -n.y, n.z) } else { n };
        super::doors::turn(n + 0.5, part.orient) - 0.5
    };
    let (e, t) = (1.0 + EAVE, EAVE_THICK);
    let v = Vec3::new;
    let mut add = |pts: &[Vec3], out: Vec3| {
        let (p, o) = (pts.iter().map(|p| put(*p)).collect::<Vec<_>>(), dir(out));
        for k in 1..p.len() - 1 {
            tri(q, [p[0], p[k], p[k + 1]], o);
        }
    };
    add(
        &[
            v(0.0, 1.0, 0.0),
            v(1.0, 1.0, 0.0),
            v(1.0, -EAVE, e),
            v(0.0, -EAVE, e),
        ],
        Vec3::new(0.0, 1.0, 1.0),
    );
    add(
        &[
            v(0.0, 0.0, 0.0),
            v(1.0, 0.0, 0.0),
            v(1.0, 0.0, 1.0),
            v(0.0, 0.0, 1.0),
        ],
        Vec3::NEG_Y,
    );
    add(
        &[
            v(0.0, 0.0, 0.0),
            v(1.0, 0.0, 0.0),
            v(1.0, 1.0, 0.0),
            v(0.0, 1.0, 0.0),
        ],
        Vec3::NEG_Z,
    );
    // Низ свеса и его торец.
    add(
        &[
            v(0.0, 0.0, 1.0),
            v(1.0, 0.0, 1.0),
            v(1.0, -EAVE - t, e),
            v(0.0, -EAVE - t, e),
        ],
        Vec3::new(0.0, -1.0, -0.6),
    );
    add(
        &[
            v(0.0, -EAVE - t, e),
            v(1.0, -EAVE - t, e),
            v(1.0, -EAVE, e),
            v(0.0, -EAVE, e),
        ],
        Vec3::Z,
    );
    for x in [0.0, 1.0] {
        let n = if x == 0.0 { Vec3::NEG_X } else { Vec3::X };
        add(&[v(x, 0.0, 0.0), v(x, 0.0, 1.0), v(x, 1.0, 0.0)], n);
        add(&[v(x, 0.0, 1.0), v(x, -EAVE - t, e), v(x, -EAVE, e)], n);
    }
}

/// Меш одной крыши; начало — середина клетки.
pub fn roof_mesh(part: Part) -> Mesh {
    let mut q = Quads::default();
    roof(&mut q, Vec3::splat(-0.5), part);
    q.mesh()
}

// ---------- Модели в мире ----------

#[derive(Resource)]
struct FurnitureAssets {
    meshes: HashMap<Block, Handle<Mesh>>,
    glow: Handle<Mesh>,
    /// Лампа на полу: без цепи, с дужкой, и её пламя.
    stand: Handle<Mesh>,
    stand_glow: Handle<Mesh>,
    mat: Handle<StandardMaterial>,
    /// Гладкая мебель и фонарь: шейдер построек, узор дерева, ткани, камня или металла
    /// по виду материала вершин (правки 2026-12-11: «сделай нормальную текстуру»).
    smooth: Handle<crate::structures::StructureMat>,
    hot: Handle<StandardMaterial>,
}

#[derive(Component)]
struct Piece {
    cell: IVec3,
    part: Part,
    age: f32,
}

pub fn plugin(app: &mut App) {
    app.add_systems(Startup, setup)
        .add_systems(Update, (sync, animate).chain());
}

/// Ось модели в клетке: у висящей лампы — точка подвеса, у остального — середина пола.
fn pivot(block: Block) -> Vec3 {
    if block == Block::Lamp {
        Vec3::new(0.5, 1.0, 0.5)
    } else {
        Vec3::new(0.5, 0.0, 0.5)
    }
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut smats: ResMut<Assets<crate::structures::StructureMat>>,
) {
    let mut list = HashMap::default();
    // Фонарь в мире — гладкий (этап B правок 2026-12-10), кубики только в руке и на значке.
    list.insert(Block::Lamp, meshes.add(super::smooth_parts::lamp(-pivot(Block::Lamp) * CELL, CELL / N as f32, true)));
    let unit = CELL / N as f32;
    let floor = -Vec3::new(0.5, 0.0, 0.5) * CELL - Vec3::Y * STAND_DROP * unit;
    let stand = meshes.add(super::smooth_parts::lamp(floor, unit, false));
    let stand_glow = meshes.add(super::smooth_parts::lamp_glow(floor, unit));
    // Стулья, столы, пуфики, тумбы — гладкие модели «как рыба» (`furniture_smooth`).
    for block in Block::ALL {
        if let Some(l) = look(block) {
            list.insert(block, meshes.add(super::furniture_smooth::mesh(l)));
        }
    }
    let glow = meshes.add(super::smooth_parts::lamp_glow(-pivot(Block::Lamp) * CELL, CELL / N as f32));
    commands.insert_resource(FurnitureAssets {
        meshes: list,
        glow,
        stand,
        stand_glow,
        mat: mats.add(StandardMaterial {
            perceptual_roughness: 0.95,
            reflectance: 0.1,
            ..default()
        }),
        smooth: crate::structures::new_material(&mut smats),
        // Пламя ярче белого: его подхватывает блум (`structures::GLOW`).
        hot: mats.add(StandardMaterial {
            base_color: Color::linear_rgb(crate::structures::GLOW * 0.6, crate::structures::GLOW * 0.6, crate::structures::GLOW * 0.6),
            unlit: true,
            ..default()
        }),
    });
}

fn place(cell: IVec3, part: Part, sway: Quat) -> Transform {
    let rot = Quat::from_rotation_y(f32::from(part.orient & 3) * FRAC_PI_2);
    let pivot = if standing(part) { Vec3::new(0.5, 0.0, 0.5) } else { pivot(part.block) };
    let at = grid::world_center(cell) + rot * ((pivot - 0.5) * CELL);
    Transform::from_translation(at).with_rotation(rot * sway)
}

/// Модели ровно там, где мебель в сетке.
fn sync(
    mut commands: Commands,
    assets: Res<FurnitureAssets>,
    q: Query<(Entity, &Piece)>,
    mut seen: Local<Option<u32>>,
) {
    let rev = grid::with(|g| g.revision);
    if rev == *seen {
        return;
    }
    *seen = rev;
    let mut want: HashMap<IVec3, Part> =
        grid::with(|g| g.models().filter(|m| m.1.block.furniture()).collect()).unwrap_or_default();
    for (e, p) in &q {
        if want.get(&p.cell) == Some(&p.part) {
            want.remove(&p.cell);
        } else {
            commands.entity(e).despawn();
        }
    }
    for (cell, part) in want {
        let mut e = commands.spawn((
            Piece {
                cell,
                part,
                age: 0.0,
            },
            Mesh3d(if standing(part) { assets.stand.clone() } else { assets.meshes[&part.block].clone() }),
            place(cell, part, Quat::IDENTITY).with_scale(Vec3::splat(0.85)),
            Visibility::Visible,
        ));
        if look(part.block).is_some() || part.block == Block::Lamp {
            e.insert(MeshMaterial3d(assets.smooth.clone()));
        } else {
            e.insert(MeshMaterial3d(assets.mat.clone()));
        }
        if part.block == Block::Lamp && !standing(part) {
            e.insert(crate::qol::lamp_swing::Swing::new(CELL * 9.0 / 16.0));
        }
        if part.block == Block::Lamp {
            e.with_children(|c| {
                let stand = standing(part);
                c.spawn((
                    Mesh3d(if stand { assets.stand_glow.clone() } else { assets.glow.clone() }),
                    MeshMaterial3d(assets.hot.clone()),
                    NotShadowCaster,
                ));
                let y = if stand { (7.4 - STAND_DROP) / 16.0 } else { -8.6 / 16.0 };
                c.spawn((
                    LightSource::new(crate::qol::torch::PLACED),
                    Transform::from_xyz(0.0, CELL * y, 0.0),
                ));
            });
        }
    }
}

/// Выскакивание при установке. Лампы качает `qol::lamp_swing` от касания головой
/// (раньше было постоянное лёгкое качание, а от удара — ничего).
fn animate(time: Res<Time>, mut q: Query<(&mut Piece, &mut Transform)>) {
    for (mut p, mut tf) in &mut q {
        if p.age >= POP {
            continue;
        }
        p.age += time.delta_secs();
        let k = 1.0 - (1.0 - (p.age / POP).min(1.0)).powi(3);
        let rot = tf.rotation;
        *tf = place(p.cell, p.part, Quat::IDENTITY).with_scale(Vec3::splat(0.85 + 0.15 * k));
        if p.part.block == Block::Lamp {
            tf.rotation = rot;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::building::grid::Grid;
    use crate::building::{colliders, shapes};

    #[test]
    fn furniture_boxes_turn_with_the_piece() {
        for block in [Block::Chair, Block::Table, Block::Lamp] {
            for rot in 0..4u16 {
                let p = Part {
                    block,
                    mask: shapes::FULL,
                    orient: rot,
                };
                let list = boxes(p);
                assert!(!list.is_empty());
                for (lo, hi) in &list {
                    assert!(
                        lo.cmpge(Vec3::ZERO).all()
                            && hi.cmple(Vec3::ONE).all()
                            && lo.cmplt(*hi).all(),
                        "{block:?} {rot}"
                    );
                }
            }
            // Спинка стула — у дальней от игрока стороны (игрок смотрит на −Z, стоит на +Z).
            let back = boxes(Part {
                block: Block::Chair,
                mask: shapes::FULL,
                orient: 0,
            })[1];
            assert!((back.0.z + back.1.z) * 0.5 < 0.3);
        }
        let mut g = Grid::default();
        g.add(
            IVec3::ZERO,
            Part {
                block: Block::Table,
                mask: shapes::FULL,
                orient: 1,
            },
        );
        // Стол держит тело столешницей, но в клетке не полный куб.
        let top = colliders::floor_at(&g, Vec3::new(0.5, 0.0, 0.5), 0.0, 1.2).unwrap();
        assert!((top - 15.0 / 16.0).abs() < 1e-4);
        assert!(
            g.ray(Vec3::new(0.5, 0.3, 3.0), Vec3::NEG_Z, 5.0).is_none(),
            "между ножками пусто"
        );
        assert_eq!(g.models().count(), 1);
    }

    #[test]
    fn roof_mesh_is_closed_and_turns() {
        for orient in 0..8u16 {
            let p = Part {
                block: Block::Roof,
                mask: shapes::stairs((orient & 3) as u8, orient & 4 != 0),
                orient,
            };
            let mut q = Quads::default();
            roof(&mut q, Vec3::ZERO, p);
            q.check();
            // Высокая стенка — там же, где у лестницы задняя половина; свес — с другой стороны.
            let half = shapes::boxes(p.mask)
                .into_iter()
                .find(|b| (b.1 - b.0).x < 0.6 || (b.1 - b.0).z < 0.6)
                .unwrap();
            let back = ((half.0 + half.1) * 0.5 - 0.5).with_y(0.0).normalize();
            let along = |v: &[f32; 3]| (Vec3::from(*v) - 0.5).dot(back);
            let wall: Vec<f32> = q
                .pos
                .iter()
                .filter(|v| (along(v) - 0.5).abs() < 1e-4)
                .map(|v| v[1])
                .collect();
            assert!(
                wall.iter().any(|y| y.abs() < 1e-4) && wall.iter().any(|y| (y - 1.0).abs() < 1e-4),
                "{orient}"
            );
            let eave = q.pos.iter().map(along).fold(f32::MAX, f32::min);
            assert!((eave + 0.5 + EAVE).abs() < 1e-4, "{orient}");
        }
    }
}
