//! Топливо печи. Отдельной клетки топлива у печи нет: рецепт сам берёт его из инвентаря (`Need::Fuel`),
//! а несгоревший остаток (уголь жарче, чем нужно на одну плавку) остаётся в печи — `Furnace::heat`.
//! Считаем в половинках полена, чтобы хватало целых чисел. Костёр по-прежнему топят только дровами.

use crate::camp::ore::Mineral;
use crate::craft::Furnace;
use crate::inventory::{Inventory, Item};
use bevy::prelude::*;

/// Полено: одна плавка.
pub const LOG: u32 = 2;
pub const COAL: Item = Item::Ore(Mineral::Coal);

/// Сначала сгорает то, что жарче.
const ORDER: [Item; 4] = [COAL, Item::Charcoal, Item::Wood, Item::MapleWood];

/// Сколько жара в предмете.
pub fn value(item: Item) -> Option<u32> {
    match item {
        Item::Wood | Item::MapleWood => Some(LOG),
        COAL => Some(2 * LOG),
        // Из 3 поленьев выходит 2 угля: жара столько же.
        Item::Charcoal => Some(3 * LOG / 2),
        _ => None,
    }
}

/// Строка карточки предмета.
pub fn tooltip(item: Item) -> Option<String> {
    value(item).map(|v| format!("Топливо: {}", v as f32 / LOG as f32))
}

/// На сколько плавок хватит.
pub fn smelts(inv: &Inventory, heat: u32) -> u32 {
    let all: u32 = inv.slots.iter().chain([&inv.off]).flatten().filter_map(|s| value(s.item).map(|v| v * s.count)).sum();
    (all + heat) / LOG
}

/// Сжечь на `n` плавок (хватает — проверено раньше).
pub fn burn(inv: &mut Inventory, heat: &mut u32, n: u32) {
    while *heat < n * LOG {
        let Some(item) = ORDER.into_iter().find(|i| inv.slots.iter().chain([&inv.off]).flatten().any(|s| s.item == *i)) else {
            return;
        };
        let Inventory { slots, off, .. } = inv;
        // С конца: рюкзак раньше хотбара, вторая рука последней.
        if let Some(cell) = slots.iter_mut().rev().chain([off]).find(|s| s.is_some_and(|s| s.item == item)) {
            crate::drops::take(cell, false);
        }
        *heat += value(item).unwrap_or(LOG);
    }
    *heat -= n * LOG;
}

/// Жар печей из сохранения.
#[derive(Resource, Default)]
pub struct SavedHeat(pub Vec<(Vec3, u32)>);

fn restore(mut saved: ResMut<SavedHeat>, mut q: Query<(&mut Furnace, &Transform), Added<Furnace>>) {
    for (mut f, tf) in &mut q {
        if let Some(i) = saved.0.iter().position(|s| s.0.distance(tf.translation) < 0.02) {
            f.heat = saved.0.swap_remove(i).1;
        }
    }
}

pub struct FuelPlugin;

impl Plugin for FuelPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SavedHeat>().add_systems(Update, restore);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::Stack;

    #[test]
    fn coal_is_two_logs_and_rest_stays() {
        assert_eq!(value(COAL), Some(2 * value(Item::Wood).unwrap()));
        let mut inv = Inventory::empty();
        inv.slots[0] = Some(Stack::new(COAL, 1));
        inv.slots[1] = Some(Stack::new(Item::Wood, 1));
        assert_eq!(smelts(&inv, 0), 3);
        let mut heat = 0;
        burn(&mut inv, &mut heat, 1);
        assert_eq!((inv.slots[0], heat, smelts(&inv, heat)), (None, LOG, 2), "второй половины угля хватит ещё раз");
        burn(&mut inv, &mut heat, 1);
        assert!(inv.slots[1].is_some() && heat == 0);
        burn(&mut inv, &mut heat, 1);
        assert_eq!((inv.slots[1], heat), (None, 0));
    }
}
