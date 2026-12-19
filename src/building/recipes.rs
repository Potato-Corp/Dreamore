//! Рецепты сетки 3×3 слесарного стола и стекольной печи: таблица и чистые функции.
//! `shape` — рецепт с рисунком (где угодно в сетке, можно зеркально), пустой — без порядка.

use super::blocks::Block;
use crate::camp::ore::Mineral;
use crate::inventory::{Inventory, Item, Stack};
use crate::nature::flowers::Species as Bloom;

pub const CELLS: usize = 9;
pub type Cells = [Option<Stack>; CELLS];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Ing {
    pub item: Item,
    /// Не тратится и не изнашивается (топор у очищенного бревна).
    pub keep: bool,
}

#[derive(Debug)]
pub struct Recipe {
    pub at: Block,
    pub out: Item,
    pub count: u32,
    /// Строки рисунка: цифра — номер в `needs`, пробел — пусто.
    pub shape: &'static [&'static str],
    /// У рецепта без рисунка — по одному на клетку.
    pub needs: &'static [Ing],
}

const STAIRS: &[&str] = &["0  ", "00 ", "000"];
const SLAB: &[&str] = &["000"];
const PILLAR: &[&str] = &["0", "0"];
const SQUARE: &[&str] = &["00", "00"];
const DOOR: &[&str] = &["00", "00", "00"];
const TRAPDOOR: &[&str] = &["000", "000"];
const CORNER: &[&str] = &["0 ", "00"];
const CHAIR: &[&str] = &["0  ", "000", "0 0"];
const TABLE: &[&str] = &["000", "0 0", "0 0"];
/// Пуфик: солома сверху, доска снизу. Тумба: каменная столешница на ножке.
const POUF: &[&str] = &["00", "11"];
const TUMBA: &[&str] = &["000", " 0 "];
const ANY: &[&str] = &[];
/// Углы крыши (внешний — как лесенка, внутренний — вверх ногами) и конёк.
const HIP: &[&str] = &["0 ", "00"];
const VALLEY: &[&str] = &["00", "0 "];
const ARCH: &[&str] = &["000", "0 0"];
const COLUMN: &[&str] = &["0", "0", "0"];
const BRIDGE: &[&str] = &["0 0", "000"];
const PEDESTAL: &[&str] = &["000", " 0 ", "000"];
const FRAME: &[&str] = &["000", "010", "000"];
const ON_TOP: &[&str] = &["0", "1"];
/// Из одного минерала и каменного блока.
pub const GEM_YIELD: u32 = 4;
pub const STAIRS_YIELD: u32 = 4;
pub const SLAB_YIELD: u32 = 6;
pub const PILLAR_YIELD: u32 = 8;
pub const BRICKS_YIELD: u32 = 4;
pub const PLANKS_YIELD: u32 = 4;
pub const PANE_YIELD: u32 = 16;
pub const CURVED_YIELD: u32 = 2;
pub const DOOR_YIELD: u32 = 3;
pub const TRAPDOOR_YIELD: u32 = 2;
pub const CHAIR_YIELD: u32 = 2;
pub const POUF_YIELD: u32 = 2;
pub const ROOF_YIELD: u32 = 4;

const fn one(item: Item) -> Ing {
    Ing { item, keep: false }
}
const WOOD: &[Ing] = &[one(Item::Wood)];
const ROCK: &[Ing] = &[one(Item::Stone)];
const STONE: &[Ing] = &[one(Item::Block(Block::Stone))];
const BRICKS: &[Ing] = &[one(Item::Block(Block::Bricks))];
const LOG: &[Ing] = &[one(Item::Block(Block::PalmLog))];
const STRIPPED: &[Ing] = &[one(Item::Block(Block::StrippedLog))];
const LOG_AND_AXE: &[Ing] = &[one(Item::Block(Block::PalmLog)), Ing { item: Item::Axe, keep: true }];
const PLANKS: &[Ing] = &[one(Item::Block(Block::Planks))];

const MAPLE_WOOD: &[Ing] = &[one(Item::MapleWood)];
const MAPLE_LOG: &[Ing] = &[one(Item::Block(Block::MapleLog))];
const MAPLE: &[Ing] = &[one(Item::Block(Block::MaplePlanks))];
const BLACK_ROCK: &[Ing] = &[one(Item::Blackstone)];
const BLACK: &[Ing] = &[one(Item::Block(Block::Blackstone))];
const BLACK_BRICKS: &[Ing] = &[one(Item::Block(Block::BlackBricks))];

const ROOF: &[Ing] = &[one(Item::Block(Block::Roof))];
const TILES: &[Ing] = &[one(Item::Block(Block::TileRoof))];
const CLAY: &[Ing] = &[one(Item::Brick)];
const FRAMED: &[Ing] = &[one(Item::Wood), one(Item::Fiber)];
const STATUE: &[Ing] = &[one(Item::Noob), one(Item::Block(Block::StoneSlab))];

/// Минерал и каменный блок.
macro_rules! gem {
    ($m:ident) => {
        &[one(Item::Ore(Mineral::$m)), one(Item::Block(Block::Stone))]
    };
}
const HAY: &[Ing] = &[one(Item::Wheat)];
const POUF_NEEDS: &[Ing] = &[one(Item::Wheat), one(Item::Block(Block::Planks))];

/// Перекраска: пуфик или тумба + краситель (уголь, камень, ягоды, водоросли, морковь, цветочные красители).
macro_rules! dye {
    ($from:expr, $dye:expr) => {
        &[one(Item::Block($from)), one($dye)]
    };
}
const LAMP: &[Ing] = &[one(Item::Torch), one(Item::Block(Block::Pane)), one(Item::Block(Block::Planks))];

const PURE: &[Ing] = &[one(Item::Glass)];
const GLASS: &[Ing] = &[one(Item::Block(Block::Glass))];

const fn kiln(out: Block, count: u32, shape: &'static [&'static str], needs: &'static [Ing]) -> Recipe {
    Recipe { at: Block::Kiln, out: Item::Block(out), count, shape, needs }
}

const fn lock(out: Block, count: u32, shape: &'static [&'static str], needs: &'static [Ing]) -> Recipe {
    Recipe { at: Block::Locksmith, out: Item::Block(out), count, shape, needs }
}

/// Новый рецепт — новая строка.
pub const RECIPES: &[Recipe] = &[
    lock(Block::Stone, 1, ANY, ROCK),
    lock(Block::StoneStairs, STAIRS_YIELD, STAIRS, STONE),
    lock(Block::StoneSlab, SLAB_YIELD, SLAB, STONE),
    lock(Block::StonePillar, PILLAR_YIELD, PILLAR, STONE),
    lock(Block::Bricks, BRICKS_YIELD, SQUARE, STONE),
    lock(Block::BrickStairs, STAIRS_YIELD, STAIRS, BRICKS),
    lock(Block::BrickSlab, SLAB_YIELD, SLAB, BRICKS),
    lock(Block::BrickPillar, PILLAR_YIELD, PILLAR, BRICKS),
    lock(Block::PalmLog, 1, ANY, WOOD),
    lock(Block::Planks, PLANKS_YIELD, ANY, LOG),
    lock(Block::PlankStairs, STAIRS_YIELD, STAIRS, PLANKS),
    lock(Block::PlankSlab, SLAB_YIELD, SLAB, PLANKS),
    lock(Block::PlankPillar, PILLAR_YIELD, PILLAR, PLANKS),
    lock(Block::StrippedLog, 1, ANY, LOG_AND_AXE),
    lock(Block::Planks, PLANKS_YIELD, ANY, STRIPPED),
    lock(Block::Door, DOOR_YIELD, DOOR, PLANKS),
    lock(Block::Trapdoor, TRAPDOOR_YIELD, TRAPDOOR, PLANKS),
    lock(Block::Chair, CHAIR_YIELD, CHAIR, PLANKS),
    lock(Block::Table, 1, TABLE, PLANKS),
    lock(Block::Lamp, 1, ANY, LAMP),
    lock(Block::Roof, ROOF_YIELD, SLAB, HAY),
    kiln(Block::Glass, 1, ANY, PURE),
    kiln(Block::Pane, PANE_YIELD, TRAPDOOR, GLASS),
    kiln(Block::Curved, CURVED_YIELD, CORNER, GLASS),
    // Янтарный Лес: клён и чернит.
    lock(Block::MapleLog, 1, ANY, MAPLE_WOOD),
    lock(Block::MaplePlanks, PLANKS_YIELD, ANY, MAPLE_LOG),
    lock(Block::MapleStairs, STAIRS_YIELD, STAIRS, MAPLE),
    lock(Block::MapleSlab, SLAB_YIELD, SLAB, MAPLE),
    lock(Block::MaplePillar, PILLAR_YIELD, PILLAR, MAPLE),
    lock(Block::MapleDoor, DOOR_YIELD, DOOR, MAPLE),
    lock(Block::MapleTrapdoor, TRAPDOOR_YIELD, TRAPDOOR, MAPLE),
    lock(Block::Blackstone, 1, ANY, BLACK_ROCK),
    lock(Block::BlackStairs, STAIRS_YIELD, STAIRS, BLACK),
    lock(Block::BlackSlab, SLAB_YIELD, SLAB, BLACK),
    lock(Block::BlackPillar, PILLAR_YIELD, PILLAR, BLACK),
    lock(Block::BlackBricks, BRICKS_YIELD, SQUARE, BLACK),
    lock(Block::BlackBrickStairs, STAIRS_YIELD, STAIRS, BLACK_BRICKS),
    lock(Block::BlackBrickSlab, SLAB_YIELD, SLAB, BLACK_BRICKS),
    lock(Block::BlackBrickPillar, PILLAR_YIELD, PILLAR, BLACK_BRICKS),
    // Мебель (Prerelease Update Part 2): клён, пуфики и тумбы, перекраска.
    lock(Block::MapleChair, CHAIR_YIELD, CHAIR, MAPLE),
    lock(Block::MapleTable, 1, TABLE, MAPLE),
    lock(Block::Pouf, POUF_YIELD, POUF, POUF_NEEDS),
    lock(Block::Tumba, 1, TUMBA, ROCK),
    lock(Block::PoufBlack, 1, ANY, dye!(Block::Pouf, Item::Charcoal)),
    lock(Block::PoufGrey, 1, ANY, dye!(Block::Pouf, Item::Stone)),
    lock(Block::PoufRed, 1, ANY, dye!(Block::Pouf, Item::Berries)),
    lock(Block::PoufGreen, 1, ANY, dye!(Block::Pouf, Item::Kelp)),
    lock(Block::PoufOrange, 1, ANY, dye!(Block::Pouf, Item::Carrot)),
    lock(Block::TumbaBlack, 1, ANY, dye!(Block::Tumba, Item::Charcoal)),
    lock(Block::TumbaGrey, 1, ANY, dye!(Block::Tumba, Item::Stone)),
    lock(Block::TumbaRed, 1, ANY, dye!(Block::Tumba, Item::Berries)),
    lock(Block::TumbaGreen, 1, ANY, dye!(Block::Tumba, Item::Kelp)),
    lock(Block::TumbaOrange, 1, ANY, dye!(Block::Tumba, Item::Carrot)),
    // Цветочные красители (правки 2026-12-12): жёлтый, синий, розовый, красный; белый отмывает обратно.
    lock(Block::PoufYellow, 1, ANY, dye!(Block::Pouf, Item::Dye(Bloom::Buttercup))),
    lock(Block::PoufBlue, 1, ANY, dye!(Block::Pouf, Item::Dye(Bloom::Cornflower))),
    lock(Block::PoufPink, 1, ANY, dye!(Block::Pouf, Item::Dye(Bloom::Clover))),
    lock(Block::PoufRed, 1, ANY, dye!(Block::Pouf, Item::Dye(Bloom::Poppy))),
    lock(Block::TumbaYellow, 1, ANY, dye!(Block::Tumba, Item::Dye(Bloom::Buttercup))),
    lock(Block::TumbaBlue, 1, ANY, dye!(Block::Tumba, Item::Dye(Bloom::Cornflower))),
    lock(Block::TumbaPink, 1, ANY, dye!(Block::Tumba, Item::Dye(Bloom::Clover))),
    lock(Block::TumbaRed, 1, ANY, dye!(Block::Tumba, Item::Dye(Bloom::Poppy))),
    lock(Block::Pouf, 1, ANY, dye!(Block::PoufBlack, Item::Dye(Bloom::Daisy))),
    lock(Block::Pouf, 1, ANY, dye!(Block::PoufGrey, Item::Dye(Bloom::Daisy))),
    lock(Block::Pouf, 1, ANY, dye!(Block::PoufRed, Item::Dye(Bloom::Daisy))),
    lock(Block::Pouf, 1, ANY, dye!(Block::PoufGreen, Item::Dye(Bloom::Daisy))),
    lock(Block::Pouf, 1, ANY, dye!(Block::PoufOrange, Item::Dye(Bloom::Daisy))),
    lock(Block::Pouf, 1, ANY, dye!(Block::PoufYellow, Item::Dye(Bloom::Daisy))),
    lock(Block::Pouf, 1, ANY, dye!(Block::PoufBlue, Item::Dye(Bloom::Daisy))),
    lock(Block::Pouf, 1, ANY, dye!(Block::PoufPink, Item::Dye(Bloom::Daisy))),
    lock(Block::Tumba, 1, ANY, dye!(Block::TumbaBlack, Item::Dye(Bloom::Daisy))),
    lock(Block::Tumba, 1, ANY, dye!(Block::TumbaGrey, Item::Dye(Bloom::Daisy))),
    lock(Block::Tumba, 1, ANY, dye!(Block::TumbaRed, Item::Dye(Bloom::Daisy))),
    lock(Block::Tumba, 1, ANY, dye!(Block::TumbaGreen, Item::Dye(Bloom::Daisy))),
    lock(Block::Tumba, 1, ANY, dye!(Block::TumbaOrange, Item::Dye(Bloom::Daisy))),
    lock(Block::Tumba, 1, ANY, dye!(Block::TumbaYellow, Item::Dye(Bloom::Daisy))),
    lock(Block::Tumba, 1, ANY, dye!(Block::TumbaBlue, Item::Dye(Bloom::Daisy))),
    lock(Block::Tumba, 1, ANY, dye!(Block::TumbaPink, Item::Dye(Bloom::Daisy))),
    // Коричневый — из камыша.
    lock(Block::PoufBrown, 1, ANY, dye!(Block::Pouf, Item::BrownDye)),
    lock(Block::TumbaBrown, 1, ANY, dye!(Block::Tumba, Item::BrownDye)),
    lock(Block::Pouf, 1, ANY, dye!(Block::PoufBrown, Item::Dye(Bloom::Daisy))),
    lock(Block::Tumba, 1, ANY, dye!(Block::TumbaBrown, Item::Dye(Bloom::Daisy))),
    // Update 6.2, этап 3: крыши, арки, колонны, мосты, декор, блоки из минералов.
    lock(Block::TileRoof, ROOF_YIELD, SLAB, CLAY),
    lock(Block::TileOuter, 3, HIP, TILES),
    lock(Block::TileInner, 3, VALLEY, TILES),
    lock(Block::TileRidge, 3, SLAB, TILES),
    lock(Block::ThatchOuter, 3, HIP, ROOF),
    lock(Block::ThatchInner, 3, VALLEY, ROOF),
    lock(Block::ThatchRidge, 3, SLAB, ROOF),
    lock(Block::StoneArch, 5, ARCH, STONE),
    lock(Block::BrickArch, 5, ARCH, BRICKS),
    lock(Block::BlackArch, 5, ARCH, BLACK),
    lock(Block::StoneColumn, 6, COLUMN, STONE),
    lock(Block::BlackColumn, 6, COLUMN, BLACK),
    lock(Block::MapleColumn, 6, COLUMN, MAPLE),
    lock(Block::Bridge, 5, BRIDGE, PLANKS),
    lock(Block::StoneBridge, 5, BRIDGE, STONE),
    lock(Block::Pedestal, 2, PEDESTAL, STONE),
    lock(Block::Frame, 2, FRAME, FRAMED),
    lock(Block::NoobStatue, 1, ON_TOP, STATUE),
    lock(Block::RubyBlock, GEM_YIELD, ANY, gem!(Ruby)),
    lock(Block::RubyTile, SLAB_YIELD, SLAB, &[one(Item::Block(Block::RubyBlock))]),
    lock(Block::EmeraldBlock, GEM_YIELD, ANY, gem!(Emerald)),
    lock(Block::EmeraldTile, SLAB_YIELD, SLAB, &[one(Item::Block(Block::EmeraldBlock))]),
    lock(Block::TanzaniteBlock, GEM_YIELD, ANY, gem!(Tanzanite)),
    lock(Block::TanzaniteTile, SLAB_YIELD, SLAB, &[one(Item::Block(Block::TanzaniteBlock))]),
    lock(Block::BenitoiteBlock, GEM_YIELD, ANY, gem!(Benitoite)),
    lock(Block::BenitoiteTile, SLAB_YIELD, SLAB, &[one(Item::Block(Block::BenitoiteBlock))]),
    lock(Block::PainiteBlock, GEM_YIELD, ANY, gem!(Painite)),
    lock(Block::PainiteTile, SLAB_YIELD, SLAB, &[one(Item::Block(Block::PainiteBlock))]),
    lock(Block::LapisBlock, GEM_YIELD, ANY, gem!(Lapis)),
    lock(Block::LapisTile, SLAB_YIELD, SLAB, &[one(Item::Block(Block::LapisBlock))]),
    lock(Block::AmethystBlock, GEM_YIELD, ANY, gem!(Amethyst)),
    lock(Block::AmethystTile, SLAB_YIELD, SLAB, &[one(Item::Block(Block::AmethystBlock))]),
    lock(Block::AmberBlock, GEM_YIELD, ANY, gem!(Amber)),
    lock(Block::AmberTile, SLAB_YIELD, SLAB, &[one(Item::Block(Block::AmberBlock))]),
];

/// Клетки рисунка со сдвигом в угол: чего ждёт каждая из девяти. `None` — не влезло.
fn layout(r: &Recipe, dx: usize, dy: usize, mirror: bool) -> Option<[Option<Ing>; CELLS]> {
    let w = r.shape.iter().map(|s| s.len()).max().unwrap_or(0);
    if w + dx > 3 || r.shape.len() + dy > 3 {
        return None;
    }
    let mut out = [None; CELLS];
    for (y, row) in r.shape.iter().enumerate() {
        for (x, c) in row.bytes().enumerate() {
            if c.is_ascii_digit() {
                let x = if mirror { w - 1 - x } else { x };
                out[(y + dy) * 3 + x + dx] = Some(r.needs[(c - b'0') as usize]);
            }
        }
    }
    Some(out)
}

/// Чего ждёт каждая клетка, если рецепт подходит.
fn fit(r: &Recipe, cells: &Cells) -> Option<[Option<Ing>; CELLS]> {
    if r.shape.is_empty() {
        let mut left: Vec<Ing> = r.needs.to_vec();
        let mut out = [None; CELLS];
        for (c, o) in cells.iter().zip(&mut out) {
            let Some(c) = c else { continue };
            let k = left.iter().position(|i| i.item == c.item)?;
            *o = Some(left.swap_remove(k));
        }
        return left.is_empty().then_some(out);
    }
    for mirror in [false, true] {
        for i in 0..CELLS {
            let Some(want) = layout(r, i % 3, i / 3, mirror) else { continue };
            if want.iter().zip(cells).all(|(w, c)| w.map(|i| i.item) == c.map(|c| c.item)) {
                return Some(want);
            }
        }
    }
    None
}

pub fn find<'a>(list: &'a [Recipe], at: Block, cells: &Cells) -> Option<&'a Recipe> {
    list.iter().find(|r| r.at == at && fit(r, cells).is_some())
}

/// Что лежит в клетке результата.
pub fn result(list: &[Recipe], at: Block, cells: &Cells) -> Option<Stack> {
    find(list, at, cells).map(|r| Stack::new(r.out, r.count))
}

/// Забрать один набор: тратит по одной штуке из клетки, кроме `keep`.
pub fn craft(list: &[Recipe], at: Block, cells: &mut Cells) -> Option<Stack> {
    let r = find(list, at, cells)?;
    let want = fit(r, cells)?;
    for (c, w) in cells.iter_mut().zip(want) {
        let (Some(s), Some(w)) = (c.as_mut(), w) else { continue };
        if !w.keep {
            s.count -= 1;
            if s.count == 0 {
                *c = None;
            }
        }
    }
    Some(Stack::new(r.out, r.count))
}

/// Shift+клик: сколько хватит материала и места.
pub fn craft_all(list: &[Recipe], at: Block, cells: &mut Cells, inv: &mut Inventory) -> u32 {
    let Some(first) = result(list, at, cells) else { return 0 };
    let mut made = 0;
    // Рецепт только из `keep` не должен крутиться вечно.
    while made < 512 && result(list, at, cells) == Some(first) {
        let mut probe = inv.copy();
        if probe.add_stack(first) > 0 {
            break;
        }
        inv.slots = probe.slots;
        craft(list, at, cells);
        made += 1;
    }
    made
}

/// Разложить один набор из инвентаря по пустой сетке. `false` — чего-то не хватает, ничего не меняется.
pub fn lay(r: &Recipe, cells: &mut Cells, inv: &mut Inventory) -> bool {
    let want = if r.shape.is_empty() {
        let mut w = [None; CELLS];
        for (o, i) in w.iter_mut().zip(r.needs) {
            *o = Some(*i);
        }
        w
    } else {
        let Some(w) = layout(r, 0, 0, false) else { return false };
        w
    };
    let mut probe = inv.copy();
    let mut out: Cells = [None; CELLS];
    for (o, w) in out.iter_mut().zip(want) {
        let Some(w) = w else { continue };
        let Some(s) = probe.slots.iter_mut().rev().find(|s| s.is_some_and(|s| s.item == w.item)) else { return false };
        *o = s.map(|s| Stack { count: 1, ..s });
        crate::drops::take(s, false);
    }
    inv.slots = probe.slots;
    *cells = out;
    true
}

/// «6 × Каменный блок».
pub fn needs_text(r: &Recipe) -> String {
    let n = |k: usize| if r.shape.is_empty() { 1 } else { r.shape.iter().flat_map(|s| s.bytes()).filter(|c| *c == b'0' + k as u8).count() };
    let list: Vec<String> = r.needs.iter().enumerate().map(|(k, i)| format!("{} × {}{}", n(k), i.item.name(), if i.keep { " (не тратится)" } else { "" })).collect();
    list.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: Block = Block::Locksmith;
    const S: Item = Item::Block(Block::Stone);

    fn grid(rows: [&str; 3], item: Item, count: u32) -> Cells {
        let mut c = [None; CELLS];
        for (i, b) in rows.concat().bytes().enumerate() {
            if b != b' ' {
                c[i] = Some(Stack::new(item, count));
            }
        }
        c
    }

    fn out(c: &Cells) -> Option<(Item, u32)> {
        result(RECIPES, AT, c).map(|s| (s.item, s.count))
    }

    #[test]
    fn shaped_anywhere_and_mirrored() {
        let stairs = Some((Item::Block(Block::StoneStairs), 4));
        assert_eq!(out(&grid(["x  ", "xx ", "xxx"], S, 1)), stairs);
        assert_eq!(out(&grid(["  x", " xx", "xxx"], S, 1)), stairs);
        assert_eq!(out(&grid(["xxx", "xx ", "x  "], S, 1)), None, "вверх ногами нельзя");
        for rows in [["xxx", "   ", "   "], ["   ", "   ", "xxx"]] {
            assert_eq!(out(&grid(rows, S, 2)), Some((Item::Block(Block::StoneSlab), 6)));
        }
        for rows in [["x  ", "x  ", "   "], ["   ", "  x", "  x"], ["   ", " x ", " x "]] {
            assert_eq!(out(&grid(rows, S, 1)), Some((Item::Block(Block::StonePillar), 8)));
        }
        assert_eq!(out(&grid(["   ", " xx", " xx"], S, 1)), Some((Item::Block(Block::Bricks), 4)));
        assert_eq!(out(&grid(["x x", "   ", "   "], S, 1)), None);
        assert_eq!(out(&[None; CELLS]), None);
        assert_eq!(result(RECIPES, Block::Kiln, &grid(["xxx", "   ", "   "], S, 1)), None);
    }

    #[test]
    fn shapeless_and_mixed() {
        assert_eq!(out(&grid(["   ", "   ", " x "], Item::Stone, 5)), Some((S, 1)));
        assert_eq!(out(&grid(["x  ", "   ", " x "], Item::Stone, 5)), None, "две клетки — другой рецепт");
        let mut mixed = grid(["xxx", "   ", "   "], S, 1);
        mixed[1] = Some(Stack::new(Item::Block(Block::Bricks), 1));
        assert_eq!(out(&mixed), None);
    }

    #[test]
    fn keep_leaves_the_axe_untouched() {
        const NEEDS: &[Ing] = &[one(S), Ing { item: Item::Axe, keep: true }];
        let list = [Recipe { at: AT, out: Item::Wood, count: 1, shape: ANY, needs: NEEDS }];
        let mut c = grid(["x  ", "   ", "   "], S, 2);
        let axe = Stack { wear: 7, ..Stack::new(Item::Axe, 1) };
        c[8] = Some(axe);
        assert!(craft(&list, AT, &mut c).is_some());
        assert_eq!((c[0].unwrap().count, c[8]), (1, Some(axe)));
        assert!(craft(&list, AT, &mut c).is_some());
        assert_eq!((c[0], c[8]), (None, Some(axe)));
        assert!(craft(&list, AT, &mut c).is_none());
    }

    #[test]
    fn stripped_log_keeps_the_axe_and_doors_craft() {
        let log = Item::Block(Block::PalmLog);
        let mut c = grid(["x  ", "   ", "   "], log, 3);
        assert_eq!(out(&c), Some((Item::Block(Block::Planks), 4)), "без топора — доски");
        let axe = Stack { wear: 9, ..Stack::new(Item::Axe, 1) };
        c[4] = Some(axe);
        let mut inv = Inventory::empty();
        assert_eq!(craft_all(RECIPES, AT, &mut c, &mut inv), 3);
        assert_eq!((c[0], c[4]), (None, Some(axe)));
        assert_eq!(inv.slots[0], Some(Stack::new(Item::Block(Block::StrippedLog), 3)));
        // Янтарный Лес: древесина клёна → бревно → доски, чернит → блок → кирпич.
        assert_eq!(out(&grid(["   ", " x ", "   "], Item::MapleWood, 1)), Some((Item::Block(Block::MapleLog), 1)));
        assert_eq!(out(&grid(["   ", " x ", "   "], Item::Block(Block::MapleLog), 1)), Some((Item::Block(Block::MaplePlanks), 4)));
        let maple = Item::Block(Block::MaplePlanks);
        assert_eq!(out(&grid([" xx", " xx", " xx"], maple, 1)), Some((Item::Block(Block::MapleDoor), 3)));
        assert_eq!(out(&grid(["   ", " x ", "   "], Item::Blackstone, 1)), Some((Item::Block(Block::Blackstone), 1)));
        assert_eq!(out(&grid(["   ", " xx", " xx"], Item::Block(Block::Blackstone), 1)), Some((Item::Block(Block::BlackBricks), 4)));
        // Чернит — не обычный камень у столешника.
        assert_ne!(out(&grid(["   ", " x ", "   "], Item::Blackstone, 1)), Some((Item::Block(Block::Stone), 1)));
        let planks = Item::Block(Block::Planks);
        assert_eq!(out(&grid([" xx", " xx", " xx"], planks, 1)), Some((Item::Block(Block::Door), 3)));
        assert_eq!(out(&grid(["   ", "xxx", "xxx"], planks, 1)), Some((Item::Block(Block::Trapdoor), 2)));
        assert_eq!(out(&grid(["x  ", "   ", "   "], Item::Block(Block::StrippedLog), 1)), Some((planks, 4)));
    }

    #[test]
    fn kiln_makes_glass() {
        let at = |c: &Cells| result(RECIPES, Block::Kiln, c).map(|s| (s.item, s.count));
        let g = Item::Block(Block::Glass);
        assert_eq!(at(&grid(["   ", " x ", "   "], Item::Glass, 1)), Some((g, 1)));
        assert_eq!(at(&grid(["xxx", "xxx", "   "], g, 1)), Some((Item::Block(Block::Pane), 16)));
        for rows in [["x  ", "xx ", "   "], ["   ", "  x", " xx"]] {
            assert_eq!(at(&grid(rows, g, 1)), Some((Item::Block(Block::Curved), 2)));
        }
        assert_eq!(out(&grid(["   ", " x ", "   "], Item::Glass, 1)), None, "у слесарного стола стекла нет");
    }

    #[test]
    fn shift_crafts_all_until_material_or_room_ends() {
        let mut inv = Inventory::empty();
        let mut c = grid(["xxx", "   ", "   "], S, 5);
        c[1].as_mut().unwrap().count = 3;
        assert_eq!(craft_all(RECIPES, AT, &mut c, &mut inv), 3);
        assert_eq!(inv.slots[0], Some(Stack::new(Item::Block(Block::StoneSlab), 18)));
        assert_eq!((c[0].unwrap().count, c[1]), (2, None));
        // Места на один набор: второй не делается и материал цел.
        let mut full = Inventory::empty();
        full.slots = [Some(Stack::new(Item::Dirt, 128)); crate::inventory::SLOTS];
        full.slots[0] = Some(Stack::new(Item::Block(Block::StoneSlab), 120));
        let mut c = grid(["xxx", "   ", "   "], S, 5);
        assert_eq!(craft_all(RECIPES, AT, &mut c, &mut full), 1);
        assert_eq!(c[0].unwrap().count, 4);
    }

    #[test]
    fn laying_takes_one_set_or_nothing() {
        for r in RECIPES {
            let mut inv = Inventory::empty();
            let mut c = [None; CELLS];
            assert!(!lay(r, &mut c, &mut inv));
            for i in r.needs {
                inv.add(i.item, 9);
            }
            assert!(lay(r, &mut c, &mut inv), "{r:?}");
            assert_eq!(result(RECIPES, r.at, &c), Some(Stack::new(r.out, r.count)), "рисунки не путаются");
            assert!(needs_text(r).contains(r.needs[0].item.name()));
        }
        let mut inv = Inventory::empty();
        inv.add(S, 5);
        let mut c = [None; CELLS];
        assert!(!lay(&RECIPES[1], &mut c, &mut inv));
        assert_eq!(inv.slots[0], Some(Stack::new(S, 5)));
    }

    #[test]
    fn furniture_crafts_and_dyes() {
        let mut c = [None; CELLS];
        c[0] = Some(Stack::new(Item::Wheat, 1));
        c[1] = Some(Stack::new(Item::Wheat, 1));
        c[3] = Some(Stack::new(Item::Block(Block::Planks), 1));
        c[4] = Some(Stack::new(Item::Block(Block::Planks), 1));
        assert_eq!(result(RECIPES, AT, &c), Some(Stack::new(Item::Block(Block::Pouf), POUF_YIELD)));
        let mut c = [None; CELLS];
        c[2] = Some(Stack::new(Item::Block(Block::Pouf), 1));
        c[7] = Some(Stack::new(Item::Charcoal, 1));
        assert_eq!(result(RECIPES, AT, &c), Some(Stack::new(Item::Block(Block::PoufBlack), 1)));
        c[2] = Some(Stack::new(Item::Block(Block::Tumba), 1));
        c[7] = Some(Stack::new(Item::Kelp, 1));
        assert_eq!(result(RECIPES, AT, &c), Some(Stack::new(Item::Block(Block::TumbaGreen), 1)));
        // Цветочные красители: в цвет и обратно в белый.
        c[2] = Some(Stack::new(Item::Block(Block::Pouf), 1));
        c[7] = Some(Stack::new(Item::Dye(Bloom::Buttercup), 1));
        assert_eq!(result(RECIPES, AT, &c), Some(Stack::new(Item::Block(Block::PoufYellow), 1)));
        c[2] = Some(Stack::new(Item::Block(Block::TumbaBlue), 1));
        c[7] = Some(Stack::new(Item::Dye(Bloom::Daisy), 1));
        assert_eq!(result(RECIPES, AT, &c), Some(Stack::new(Item::Block(Block::Tumba), 1)));
        let tumba = grid(["000", " 0 ", "   "], Item::Stone, 1);
        assert_eq!(result(RECIPES, AT, &tumba), Some(Stack::new(Item::Block(Block::Tumba), 1)));
        let chair = grid(["0  ", "000", "0 0"], Item::Block(Block::MaplePlanks), 1);
        assert_eq!(result(RECIPES, AT, &chair), Some(Stack::new(Item::Block(Block::MapleChair), CHAIR_YIELD)));
    }
}
