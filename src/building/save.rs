//! Строки сохранения: `x y z вид маска поворот`, чанк за чанком.

use super::blocks::Block;
use super::grid::{self, CELL, Grid, Part};
use bevy::prelude::*;
use std::collections::BTreeMap;

fn write(g: &Grid) -> Vec<String> {
    let mut out = Vec::new();
    for key in g.chunk_keys() {
        let mut cells: Vec<_> = g.chunk(key).collect();
        cells.sort_by_key(|(c, _)| (c.y, c.z, c.x));
        for (c, state) in cells {
            for p in state.parts.iter().filter(|p| !p.second()) {
                out.push(format!("{} {} {} {} {} {}", c.x, c.y, c.z, p.block.id(), p.mask, p.orient));
            }
        }
    }
    // Свободные блоки: угол в 1/`grid::FREE` клетки.
    for f in g.all_free() {
        out.push(format!("free {} {} {} {} {} {}", f.at.x, f.at.y, f.at.z, f.part.block.id(), f.part.mask, f.part.orient));
    }
    // Предметы на пьедесталах и в рамках — после самих подставок.
    for (c, s) in g.all_shown() {
        out.push(format!("show {} {} {} {}", c.x, c.y, c.z, crate::save::stack_text(&s)));
    }
    out
}

/// Непонятные и наложившиеся строки пропускаются.
fn read(g: &mut Grid, lines: &[String]) {
    for l in lines {
        let w: Vec<&str> = l.split_whitespace().collect();
        if let ["show", x, y, z, rest @ ..] = &w[..]
            && let (Ok(x), Ok(y), Ok(z), Some(stack)) = (x.parse(), y.parse(), z.parse(), crate::save::stack_from(rest))
        {
            g.show(IVec3::new(x, y, z), Some(stack));
            continue;
        }
        if let ["free", x, y, z, id, mask, orient] = w[..]
            && let (Ok(x), Ok(y), Ok(z), Ok(mask), Ok(orient)) = (x.parse(), y.parse(), z.parse(), mask.parse(), orient.parse())
            && let Some(block) = Block::from_id(id)
        {
            g.add_free(grid::Free { at: IVec3::new(x, y, z), part: Part { block, mask, orient } });
            continue;
        }
        if let [x, y, z, id, mask, orient] = w[..]
            && let (Ok(x), Ok(y), Ok(z), Ok(mask), Ok(orient)) = (x.parse(), y.parse(), z.parse(), mask.parse(), orient.parse())
            && let Some(block) = Block::from_id(id)
        {
            g.add(IVec3::new(x, y, z), Part { block, mask, orient });
        }
    }
}

pub fn lines() -> Vec<String> {
    let mut out = grid::with(write).unwrap_or_default();
    if !out.is_empty() {
        out.insert(0, header());
    }
    out
}

/// Первая строка нового сохранения: сторона клетки. `read` её пропускает.
fn header() -> String {
    format!("cell {CELL}")
}

/// Постройки с клеткой 1 м: каждая связная группа целиком переезжает на ближайшее место новой сетки.
fn migrate(old: &Grid, g: &mut Grid) {
    let mut left: BTreeMap<[i32; 3], Vec<Part>> = BTreeMap::new();
    for key in old.chunk_keys() {
        left.extend(old.chunk(key).map(|(c, s)| (c.to_array(), s.parts.clone())));
    }
    while let Some((first, parts)) = left.pop_first() {
        let mut group = vec![(IVec3::from(first), parts)];
        let mut k = 0;
        while k < group.len() {
            for i in 0..27 {
                let n = group[k].0 + IVec3::new(i % 3, i / 3 % 3, i / 9) - 1;
                if let Some(p) = left.remove(&n.to_array()) {
                    group.push((n, p));
                }
            }
            k += 1;
        }
        let lo = group.iter().fold(IVec3::MAX, |m, c| m.min(c.0)).as_vec3();
        let hi = group.iter().fold(IVec3::MIN, |m, c| m.max(c.0)).as_vec3() + 1.0;
        // По бокам держится середина, по высоте — низ.
        let keep = Vec3::new((lo.x + hi.x) * 0.5, lo.y, (lo.z + hi.z) * 0.5);
        let mut shift = (keep / CELL - keep).round().as_ivec3();
        while group.iter().any(|(c, _)| g.mask(*c + shift) != 0) {
            shift.y += 1;
        }
        for (c, parts) in group {
            for p in parts {
                g.add(c + shift, p);
            }
        }
    }
}

pub fn load(lines: &[String]) {
    grid::with_mut(|g| {
        if lines.iter().any(|l| *l == header()) {
            read(g, lines);
        } else {
            let mut old = Grid::default();
            read(&mut old, lines);
            migrate(&old, g);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::building::shapes;

    /// Предмет на пьедестале переживает сохранение с износом и второй раз не ставится поверх.
    #[test]
    fn displayed_items_round_trip() {
        use crate::inventory::{Item, Stack};
        let mut g = Grid::default();
        let c = IVec3::new(-3, 7, 20);
        let axe = Stack { wear: 9, ..Stack::new(Item::Axe, 1) };
        assert_eq!(g.show(c, Some(axe)), None);
        assert_eq!(g.shown(c), None, "без подставки некуда");
        g.add(c, Part { block: Block::Pedestal, mask: shapes::FULL, orient: 2 });
        g.show(c, Some(axe));
        assert_eq!(g.show(c, Some(Stack::new(Item::Stone, 1))), Some(axe));
        let lines = write(&g);
        let mut back = Grid::default();
        read(&mut back, &lines);
        assert_eq!((back.shown(c), write(&back)), (Some(axe), lines));
        back.remove(c, 0);
        assert!(back.shown(c).is_none() && back.all_shown().is_empty());
    }

    #[test]
    fn round_trip_with_shared_cells() {
        let mut g = Grid::default();
        for (k, block) in Block::ALL.into_iter().filter(|b| !b.modeled() && !b.thin()).enumerate() {
            let k = k as i32;
            g.add(IVec3::new(k * 20 - 30, -5 + k, 7 - k * 9), Part { block, mask: shapes::FULL, orient: k as u16 });
            g.add(IVec3::new(k, 40, 0), Part { block, mask: shapes::pillar(1), orient: 0 });
            g.add(IVec3::new(k, 40, 0), Part { block, mask: shapes::pillar(2), orient: 0 });
        }
        for (k, block) in [Block::Locksmith, Block::Kiln].into_iter().enumerate() {
            for rot in 0..4u16 {
                assert!(g.add(IVec3::new(k as i32 * 10, 60, i32::from(rot) * 10), Part { block, mask: shapes::FULL, orient: rot }));
            }
        }
        for (k, block) in [Block::Door, Block::Trapdoor, Block::MapleDoor, Block::MapleTrapdoor].into_iter().enumerate() {
            for orient in [0, 1, 8, 10, 16, 19, 24, 27] {
                assert!(g.add(IVec3::new(k as i32 * 10, 70, i32::from(orient) * 3), Part { block, mask: shapes::FULL, orient }));
            }
        }
        for orient in 0..64u16 {
            assert!(g.add(IVec3::new(i32::from(orient % 8) * 12, 100, i32::from(orient / 8) * 12), Part { block: Block::Curved, mask: shapes::FULL, orient }));
        }
        for (x, z) in [(0, 0), (1, 0), (1, 1), (9, 9)] {
            assert!(g.add(IVec3::new(x, 120, z), Part { block: Block::Pane, mask: shapes::FULL, orient: 16 }));
        }
        for (k, block) in [Block::Chair, Block::Table, Block::Lamp].into_iter().enumerate() {
            for rot in 0..4u16 {
                assert!(g.add(IVec3::new(k as i32 * 3, 130, i32::from(rot) * 3), Part { block, mask: shapes::FULL, orient: rot }));
            }
        }
        let lines = write(&g);
        let plain = Block::ALL.iter().filter(|b| !b.modeled() && !b.thin()).count();
        assert_eq!(lines.len(), plain * 3 + 8 + 32 + 64 + 4 + 12);
        let mut back = Grid::default();
        read(&mut back, &lines);
        assert_eq!(write(&back), lines);
        assert_eq!(back.models().count(), 8 + 32 + 12);
    }

    #[test]
    fn free_blocks_round_trip_and_collide() {
        let mut g = Grid::default();
        let stone = Part { block: Block::Stone, mask: shapes::FULL, orient: 1 };
        let a = grid::Free { at: IVec3::new(-33, 321, 70), part: stone };
        let b = grid::Free { at: IVec3::new(-33 + 64, 321, 70), part: Part { block: Block::BrickStairs, mask: shapes::stairs(1, false), orient: 1 } };
        assert!(g.add_free(a) && g.add_free(b), "вплотную можно");
        assert!(!g.add_free(grid::Free { at: a.at + IVec3::X * 10, part: stone }), "внутрь нельзя");
        g.add(IVec3::new(4, 4, 4), stone);
        let lines = write(&g);
        assert_eq!(lines.len(), 3);
        let mut back = Grid::default();
        read(&mut back, &lines);
        assert_eq!(write(&back), lines);
        assert_eq!(back.all_free(), g.all_free());
        // Луч попадает в свободный блок и знает его угол; снять — по углу.
        let o = a.corner() + Vec3::new(0.5, 0.5, 4.0);
        let hit = back.ray(o, Vec3::NEG_Z, 6.0).unwrap();
        assert_eq!(hit.free, Some(a.at));
        assert!((hit.t - (4.0 - 1.0)).abs() < 1e-4);
        // Тело на нём стоит: верх блока — пол.
        let top = super::super::colliders::floor_at(&back, a.corner() + Vec3::new(0.5, 3.0, 0.5), 0.1, 3.0 + a.corner().y).unwrap();
        assert!((top - (a.corner().y + 1.0)).abs() < 1e-4);
        assert_eq!(back.remove_free(a.at), Some(a));
        assert!(back.ray(o, Vec3::NEG_Z, 6.0).is_none());
        // Клетка, задевающая свободный блок, занята.
        assert!(!back.fits_part(grid::cell_of(b.corner() + 0.5), stone));
    }

    #[test]
    fn metre_grid_moves_whole_groups() {
        let mut old = Grid::default();
        for x in -18..-14 {
            for y in 17..20 {
                old.add(IVec3::new(x, y, -4), Part { block: Block::Stone, mask: shapes::FULL, orient: 1 });
            }
        }
        old.add(IVec3::new(-12, 17, -4), Part { block: Block::Bricks, mask: shapes::FULL, orient: 1 });
        let mut g = Grid::default();
        migrate(&old, &mut g);
        let cells: Vec<IVec3> = g.chunk_keys().into_iter().flat_map(|k| g.chunk(k).map(|c| *c.0).collect::<Vec<_>>()).collect();
        assert_eq!(cells.len(), 13);
        let low = cells.iter().map(|c| c.y).min().unwrap() as f32 * CELL;
        assert!((low - 17.0).abs() <= 0.5 * CELL, "{low}");
    }

    #[test]
    fn broken_and_overlapping_lines_are_skipped() {
        let mut g = Grid::default();
        let l = ["1 2 3 stoneblock 255 1", "1 2 3 stonebricks 255 1", "мусор", "1 2 4 nosuch 255 0", "1 2 5 palmlog 0 0"].map(String::from);
        read(&mut g, &l);
        assert_eq!(write(&g), vec!["1 2 3 stoneblock 255 1"]);
        read(&mut g, &[]);
    }
}
