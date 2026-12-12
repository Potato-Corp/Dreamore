//! Модели верстака и печи из кубиков-«пикселей» (как предметы в руке, см. hands/voxel.rs).
//! Печь по референсу (docs/refs/5.png): высокий блок из неровных серых булыжников со светлыми
//! кромками, тёмными швами и топкой с огнём спереди. Перёд модели смотрит в +Z.

use crate::hands::geo::Rgb;
use crate::hands::voxel::Vox;
use crate::nature::models::Builder;
use bevy::prelude::*;

/// Размер кубика у поставленных в мир построек, м.
pub const CELL: f32 = 0.07;

/// Размер печи в кубиках.
pub const FURNACE: IVec3 = IVec3::new(16, 22, 16);
/// Размер верстака в кубиках.
pub const BENCH: IVec3 = IVec3::new(18, 12, 11);
/// Размер наковальни в кубиках (рог торчит ещё дальше по −X).
pub const ANVIL: IVec3 = IVec3::new(14, 11, 8);

/// Топка: окно спереди (x, y) и глубина.
const MOUTH_X: (i32, i32) = (5, 10);
const MOUTH_Y: (i32, i32) = (7, 13);
const MOUTH_DEPTH: i32 = 6;

fn hash(a: i32, b: i32, c: i32) -> u32 {
    let mut h = (a as u32).wrapping_mul(0x8da6_b343) ^ (b as u32).wrapping_mul(0xd816_3841) ^ (c as u32).wrapping_mul(0xcb1a_b31f);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^ (h >> 15)
}

fn unit(h: u32) -> f32 {
    (h & 0xffff) as f32 / 65535.0
}

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

fn scale(c: Rgb, k: f32) -> Rgb {
    [c[0] * k, c[1] * k, c[2] * k]
}

/// Внутри ли топки (вырез спереди).
fn in_mouth(p: IVec3) -> bool {
    (MOUTH_X.0..=MOUTH_X.1).contains(&p.x)
        && (MOUTH_Y.0..=MOUTH_Y.1).contains(&p.y)
        && p.z > FURNACE.z - 1 - MOUTH_DEPTH
}

/// Каменная печь. `shift` — сдвиг всех кубиков (центровка для руки).
pub fn furnace(m: &mut Vox, shift: IVec3) {
    let size = FURNACE;
    // Булыжники: точки-центры по сетке с разбросом, каждый кубик принадлежит ближайшему.
    let mut seeds = Vec::new();
    // Крупные булыжники, как на референсе: 3 в ширину, 4 ряда в высоту.
    for gy in 0..4 {
        for gx in 0..3 {
            for gz in 0..3 {
                let h = hash(gx, gy, gz);
                let p = Vec3::new(
                    (gx as f32 + 0.15 + 0.7 * unit(h)) * size.x as f32 / 3.0,
                    (gy as f32 + 0.15 + 0.7 * unit(h >> 7)) * size.y as f32 / 4.0,
                    (gz as f32 + 0.15 + 0.7 * unit(h >> 14)) * size.z as f32 / 3.0,
                );
                seeds.push(p);
            }
        }
    }
    // Масштаб по высоте: булыжники шире, чем выше.
    let metric = |a: Vec3, b: Vec3| ((a - b) * Vec3::new(1.0, 1.2, 1.0)).length();
    let owner = |p: IVec3| -> (usize, f32) {
        let c = p.as_vec3() + Vec3::splat(0.5);
        let (mut best, mut d1, mut d2) = (0, f32::MAX, f32::MAX);
        for (i, s) in seeds.iter().enumerate() {
            let d = metric(c, *s);
            if d < d1 {
                d2 = d1;
                d1 = d;
                best = i;
            } else if d < d2 {
                d2 = d;
            }
        }
        (best, d2 - d1)
    };
    let stone_color = |id: usize| -> Rgb {
        let h = hash(id as i32, 77, 3);
        let base = 0.54 + 0.16 * unit(h);
        // Чуть тёплые и чуть холодные булыжники вперемешку.
        let warm = (unit(h >> 9) - 0.5) * 0.06;
        [base + warm, base, base - warm + 0.02]
    };
    let mortar: Rgb = [0.32, 0.31, 0.33];
    for x in 0..size.x {
        for y in 0..size.y {
            for z in 0..size.z {
                let p = IVec3::new(x, y, z);
                if in_mouth(p) {
                    continue;
                }
                // Скруглённые верхние углы: кладка неровная.
                let edge_x = x == 0 || x == size.x - 1;
                let edge_z = z == 0 || z == size.z - 1;
                if y == size.y - 1 && (edge_x || edge_z) && hash(x, y, z).is_multiple_of(3) {
                    continue;
                }
                if edge_x && edge_z && hash(x, y, z + 9).is_multiple_of(4) {
                    continue;
                }
                let (id, gap) = owner(p);
                let c = if gap < 0.75 {
                    mortar
                } else {
                    let base = stone_color(id);
                    // Светлая кромка сверху булыжника, тень снизу — как у референса.
                    let above = owner(p + IVec3::Y);
                    let below = owner(p - IVec3::Y);
                    if above.0 != id || above.1 < 0.75 {
                        mix(base, [0.86, 0.85, 0.83], 0.55)
                    } else if below.0 != id || below.1 < 0.75 {
                        scale(base, 0.8)
                    } else {
                        base
                    }
                };
                m.set(p + shift, c);
            }
        }
    }
    // Выступающие булыжники: некоторые торчат на кубик наружу, силуэт неровный.
    for x in 0..size.x {
        for y in 1..size.y - 1 {
            for (z, dz) in [(size.z - 1, 1), (0, -1)] {
                let p = IVec3::new(x, y, z);
                let (id, gap) = owner(p);
                if !in_mouth(p) && gap > 1.6 && hash(id as i32, 5, 5).is_multiple_of(3) {
                    m.set(p + IVec3::new(0, 0, dz) + shift, mix(stone_color(id), [0.86, 0.85, 0.83], 0.2));
                }
            }
        }
    }
    for z in 0..size.z {
        for y in 1..size.y - 1 {
            for (x, dx) in [(size.x - 1, 1), (0, -1)] {
                let p = IVec3::new(x, y, z);
                let (id, gap) = owner(p);
                if gap > 1.6 && hash(id as i32, 6, 6).is_multiple_of(3) {
                    m.set(p + IVec3::new(dx, 0, 0) + shift, mix(stone_color(id), [0.86, 0.85, 0.83], 0.2));
                }
            }
        }
    }
    // Стенки топки закопчённые, в глубине раскалённые угли.
    let back = FURNACE.z - 1 - MOUTH_DEPTH;
    for x in MOUTH_X.0 - 1..=MOUTH_X.1 + 1 {
        for y in MOUTH_Y.0 - 1..=MOUTH_Y.1 + 1 {
            for z in back..FURNACE.z {
                let p = IVec3::new(x, y, z);
                if in_mouth(p) {
                    continue;
                }
                let soot = 0.16 + 0.06 * unit(hash(x, y, z));
                m.set(p + shift, [soot, soot * 0.92, soot * 0.88]);
            }
        }
    }
    for x in MOUTH_X.0..=MOUTH_X.1 {
        for z in back + 1..FURNACE.z - 1 {
            let glow = unit(hash(x, 1, z));
            m.set(IVec3::new(x, MOUTH_Y.0 - 1, z) + shift, mix([0.55, 0.12, 0.04], [1.0, 0.45, 0.10], glow));
        }
    }
}

/// Огонь в топке, кадр `frame` (языки разной высоты). Отдельный светящийся меш.
pub fn fire(m: &mut Vox, frame: u32, shift: IVec3) {
    let back = FURNACE.z - 1 - MOUTH_DEPTH;
    for x in MOUTH_X.0..=MOUTH_X.1 {
        let k = x - MOUTH_X.0;
        // Высота языка: в середине выше, меняется от кадра.
        let mid = 1.0 - ((k as f32 - 2.5) / 3.0).abs();
        let h = 2 + (mid * 3.0) as i32 + (hash(x, frame as i32, 4) % 3) as i32;
        for dy in 0..h.min(MOUTH_Y.1 - MOUTH_Y.0) {
            let t = dy as f32 / h as f32;
            let c: Rgb = if t < 0.35 {
                [1.0, 0.95, 0.55]
            } else if t < 0.7 {
                [1.0, 0.70, 0.18]
            } else {
                [0.95, 0.36, 0.08]
            };
            for z in back + 2..back + 4 {
                // Язык сужается к верху: крайние столбцы ниже.
                if (k == 0 || k == 5) && t > 0.5 {
                    continue;
                }
                m.set(IVec3::new(x, MOUTH_Y.0 + dy, z) + shift, c);
            }
        }
    }
}

/// Верстак: столешница из досок, четыре ноги с перекладиной, на столе молоток и пила.
pub fn workbench(m: &mut Vox, shift: IVec3) {
    let s = BENCH;
    let plank = |z: i32, x: i32| -> Rgb {
        let row = z / 3;
        let base: Rgb = if row % 2 == 0 { [0.62, 0.42, 0.25] } else { [0.56, 0.37, 0.22] };
        // Волокна вдоль доски.
        if hash(x / 3, row, 1).is_multiple_of(5) { scale(base, 0.86) } else { base }
    };
    for x in 0..s.x {
        for z in 0..s.z {
            for y in s.y - 2..s.y {
                let seam = z % 3 == 2;
                let c = if seam && y == s.y - 1 {
                    [0.34, 0.22, 0.13]
                } else if y == s.y - 1 {
                    mix(plank(z, x), [0.82, 0.62, 0.40], 0.25)
                } else {
                    scale(plank(z, x), 0.8)
                };
                m.set(IVec3::new(x, y, z) + shift, c);
            }
        }
    }
    let leg: Rgb = [0.40, 0.26, 0.15];
    for (lx, lz) in [(1, 1), (s.x - 3, 1), (1, s.z - 3), (s.x - 3, s.z - 3)] {
        m.block(IVec3::new(lx, 0, lz) + shift, IVec3::new(lx + 1, s.y - 3, lz + 1) + shift, |p| {
            if p.y % 4 == 0 { scale(leg, 0.85) } else { leg }
        });
    }
    // Перекладины снизу.
    m.block(IVec3::new(2, 3, 1) + shift, IVec3::new(s.x - 3, 3, 1) + shift, |_| scale(leg, 0.9));
    m.block(IVec3::new(2, 3, s.z - 2) + shift, IVec3::new(s.x - 3, 3, s.z - 2) + shift, |_| scale(leg, 0.9));
    // Молоток: рукоять и каменная голова.
    m.block(IVec3::new(3, s.y, 3) + shift, IVec3::new(8, s.y, 3) + shift, |_| [0.70, 0.50, 0.30]);
    m.block(IVec3::new(8, s.y, 2) + shift, IVec3::new(9, s.y + 1, 4) + shift, |_| [0.52, 0.53, 0.56]);
    // Пила: серое полотно с зубцами и ручка.
    m.block(IVec3::new(11, s.y, 6) + shift, IVec3::new(16, s.y, 7) + shift, |p| {
        if p.z == 7 + shift.z && p.x % 2 == 0 { [0.42, 0.43, 0.46] } else { [0.68, 0.69, 0.72] }
    });
    m.block(IVec3::new(10, s.y, 6) + shift, IVec3::new(10, s.y + 1, 7) + shift, |_| [0.45, 0.20, 0.12]);
    // Обрезок доски.
    m.block(IVec3::new(4, s.y, 7) + shift, IVec3::new(7, s.y, 9) + shift, |_| [0.74, 0.54, 0.33]);
}

/// Наковальня: широкая пята, узкая шейка, тяжёлый верх с гладкой площадкой и конусный рог (−X).
/// `shift` — куда ставится середина основания.
pub fn anvil(m: &mut Vox, shift: IVec3) {
    let iron: Rgb = [0.30, 0.31, 0.34];
    let worn = |p: IVec3, k: f32| -> Rgb {
        let n = unit(hash(p.x - shift.x, p.y - shift.y, p.z - shift.z));
        scale(iron, k * (0.9 + 0.2 * n))
    };
    // Половины ширины (x) и глубины (z) по рядам снизу вверх.
    let rows: [(i32, i32); 11] = [(6, 4), (6, 4), (5, 3), (3, 2), (2, 2), (2, 2), (3, 2), (6, 3), (7, 4), (7, 4), (7, 4)];
    for (y, (hx, hz)) in rows.into_iter().enumerate() {
        let y = y as i32;
        for x in -hx..hx {
            for z in -hz..hz {
                let p = IVec3::new(x, y, z) + shift;
                let edge = x == -hx || x == hx - 1 || z == -hz || z == hz - 1;
                let c = if y == 10 {
                    // Площадка светлая, натёртая молотом, по краю блик.
                    if edge { [0.66, 0.68, 0.72] } else { worn(p, 1.55) }
                } else if y == 8 || y == 1 {
                    worn(p, 1.2)
                } else if y < 6 && y > 2 {
                    worn(p, 0.75)
                } else {
                    worn(p, 1.0)
                };
                m.set(p, c);
            }
        }
    }
    // Квадратная дырка в площадке у пяты.
    m.block(IVec3::new(4, 10, -1) + shift, IVec3::new(5, 10, 0) + shift, |_| [0.08, 0.08, 0.10]);
    // Рог: конус от торца влево, кончик чуть задран.
    for k in 0..8 {
        let r = 3.1 * (1.0 - k as f32 / 8.0) + 0.35;
        let cy = 8.2 + k as f32 * 0.17;
        for y in 5..=10 {
            for z in -4..4 {
                let d = Vec2::new(y as f32 + 0.5 - cy - 0.3, z as f32 + 0.5);
                if d.length() <= r {
                    let p = IVec3::new(-8 - k, y, z) + shift;
                    let c = if d.x > r * 0.45 { [0.60, 0.62, 0.66] } else { worn(p, if d.x < 0.0 { 0.85 } else { 1.15 }) };
                    m.set(p, c);
                }
            }
        }
    }
}

/// Меш из кубиков размера `size`.
pub fn build(m: &Vox, size: f32, noise: f32) -> Mesh {
    let mut b = Builder::default();
    m.build(&mut b, size, Vec3::ZERO, noise);
    b.build()
}

/// Меш поставленной в мир постройки: центр основания в нуле.
pub fn placed(item: crate::inventory::Item) -> Mesh {
    match item {
        crate::inventory::Item::Irradiator => return crate::cabinet::mesh(crate::cabinet::Kind::Irradiator),
        crate::inventory::Item::TradingMachine => return crate::cabinet::mesh(crate::cabinet::Kind::Shop),
        crate::inventory::Item::RecordPlayer => return crate::records::body(),
        _ => {}
    }
    // В мире — гладкие модели (п. 12 Prerelease Patch), кубики остаются для руки и значков.
    // Печь — снова кубиковая (правки 2026-12-11: «верни предыдущую, где она была из кубиков»).
    match item {
        crate::inventory::Item::Furnace => {
            let mut m = Vox::default();
            furnace(&mut m, IVec3::new(-FURNACE.x / 2, 0, -FURNACE.z / 2));
            plain(build(&m, CELL, 0.06))
        }
        crate::inventory::Item::Anvil => super::smooth::anvil(),
        _ => super::smooth::workbench(),
    }
}

/// Огонь печи в мире, кадр `frame`.
pub fn placed_fire(frame: u32) -> Mesh {
    let mut m = Vox::default();
    fire(&mut m, frame, IVec3::new(-FURNACE.x / 2, 0, -FURNACE.z / 2));
    build(&m, CELL, 0.0)
}

/// Кубиковый меш под шейдером построек: вид материала 0 (без узора), цвет кубиков как есть.
fn plain(mut mesh: Mesh) -> Mesh {
    if let Some(bevy::mesh::VertexAttributeValues::Float32x4(c)) = mesh.attribute_mut(Mesh::ATTRIBUTE_COLOR) {
        for v in c.iter_mut() {
            v[3] = 0.0;
        }
    }
    mesh
}

/// Точка в глубине топки (там свет: он освещает топку изнутри, а не переднюю стену).
pub fn chamber_local() -> Vec3 {
    let back = (FURNACE.z - 1 - MOUTH_DEPTH) as f32;
    Vec3::new(
        (MOUTH_X.0 + MOUTH_X.1 + 1) as f32 / 2.0 - FURNACE.x as f32 / 2.0,
        MOUTH_Y.0 as f32 + 2.5,
        back + 2.0 - FURNACE.z as f32 / 2.0,
    ) * CELL
}

/// Где в мире (относительно основания) находится топка — оттуда летят искры.
pub fn mouth_local() -> Vec3 {
    let c = Vec3::new(
        (MOUTH_X.0 + MOUTH_X.1 + 1) as f32 / 2.0 - FURNACE.x as f32 / 2.0,
        MOUTH_Y.0 as f32 + 2.0,
        FURNACE.z as f32 / 2.0,
    );
    c * CELL
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn furnace_has_open_mouth_and_fire_inside_it() {
        let mut m = Vox::default();
        furnace(&mut m, IVec3::ZERO);
        let front = IVec3::new((MOUTH_X.0 + MOUTH_X.1) / 2, (MOUTH_Y.0 + MOUTH_Y.1) / 2, FURNACE.z - 1);
        assert!(!m.has(front), "в топку видно снаружи");
        assert!(m.has(IVec3::new(0, 0, 0)) || m.has(IVec3::new(1, 0, 1)));
        let mut f = Vox::default();
        fire(&mut f, 0, IVec3::ZERO);
        let back = FURNACE.z - 1 - MOUTH_DEPTH;
        assert!(f.has(IVec3::new(MOUTH_X.0 + 2, MOUTH_Y.0, back + 2)));
    }
}
