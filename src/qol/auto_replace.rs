//! Автозамена: кончилось в руке — такое же из рюкзака встаёт на то же место.
//!
//! Кто тратит предмет (поломка, установка, еда), зовёт `Inventory::note_spent`. Ручной выброс
//! и перекладывание его не зовут, поэтому никогда не вызывают замену.

use crate::inventory::{HOTBAR, Inventory, Item, Notice, OFF, SLOTS};
use crate::save::Settings;
use bevy::prelude::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[allow(dead_code)]
pub enum AutoReplacePolicy {
    /// Инструмент с наибольшей оставшейся прочностью.
    HighestDurability,
    /// Первый по порядку клеток.
    First,
}

const POLICY: AutoReplacePolicy = AutoReplacePolicy::HighestDurability;

/// Клетка рюкзака, из которой взять замену.
fn find(inv: &Inventory, item: Item, policy: AutoReplacePolicy) -> Option<usize> {
    let mut fit = (HOTBAR..SLOTS).filter(|i| inv.slots[*i].is_some_and(|s| s.item == item));
    if item.max_wear().is_none() || policy == AutoReplacePolicy::First {
        return fit.next();
    }
    let left = |i: usize| inv.slots[i].and_then(|s| s.max_wear().map(|m| m.saturating_sub(s.wear))).unwrap_or(0);
    // При равной прочности — первый по порядку.
    fit.reduce(|best, i| if left(i) > left(best) { i } else { best })
}

/// Переносит замену в освободившуюся клетку. Клетка уже занята — ничего не делает.
fn replace(inv: &mut Inventory, slot: usize, item: Item) -> bool {
    let free = if slot == OFF { inv.off.is_none() } else { inv.slots[slot].is_none() };
    if !free || (slot == OFF && item.two_handed()) {
        return false;
    }
    let Some(from) = find(inv, item, POLICY) else { return false };
    let st = inv.slots[from].take();
    if slot == OFF {
        inv.off = st;
    } else {
        inv.slots[slot] = st;
    }
    true
}

/// Разбирает накопленные траты. `on` — настройка, `eating` — рука ещё доедает.
fn run(inv: &mut Inventory, on: bool, eating: bool) -> Vec<Item> {
    if eating || inv.spent.is_empty() {
        return Vec::new();
    }
    let spent = std::mem::take(&mut inv.spent);
    if !on {
        return Vec::new();
    }
    spent.into_iter().filter(|(slot, item)| replace(inv, *slot, *item)).map(|s| s.1).collect()
}

fn system(
    settings: Res<Settings>,
    eat: Res<crate::viewmodel::eating::Eating>,
    mut inv: ResMut<Inventory>,
    mut notice: ResMut<Notice>,
) {
    if inv.spent.is_empty() {
        return;
    }
    for item in run(&mut inv, settings.auto_replace, eat.active()) {
        // Конец стопки — молча, поломка — с сообщением.
        if item.max_wear().is_some() {
            notice.0 = Some(format!("Сломалось: {}. Взял такое же из рюкзака", item.name()));
        }
    }
}

pub struct AutoReplacePlugin;

impl Plugin for AutoReplacePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PostUpdate, system);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::Stack;

    fn worn(item: Item, wear: u16) -> Option<Stack> {
        Some(Stack { wear, ..Stack::new(item, 1) })
    }

    #[test]
    fn broken_tool_takes_the_most_durable() {
        let mut inv = Inventory::empty();
        inv.slots[HOTBAR] = worn(Item::Pickaxe, 30);
        inv.slots[HOTBAR + 2] = worn(Item::Pickaxe, 5);
        inv.slots[1] = worn(Item::Pickaxe, 0);
        inv.note_spent(0, Item::Pickaxe);
        assert_eq!(run(&mut inv, true, false), vec![Item::Pickaxe]);
        assert_eq!(inv.slots[0].unwrap().wear, 5);
        assert!(inv.slots[HOTBAR + 2].is_none() && inv.slots[1].is_some());
        assert_eq!(find(&inv, Item::Pickaxe, AutoReplacePolicy::First), Some(HOTBAR));
    }

    #[test]
    fn stack_end_takes_first_and_creates_nothing() {
        let mut inv = Inventory::empty();
        inv.slots[HOTBAR + 3] = Some(Stack::new(Item::Torch, 7));
        inv.slots[HOTBAR + 5] = Some(Stack::new(Item::Torch, 9));
        inv.slots[2] = Some(Stack::new(Item::Torch, 1));
        inv.selected = 2;
        assert!(inv.use_one(2));
        run(&mut inv, true, false);
        assert_eq!(inv.slots[2].unwrap().count, 7);
        assert_eq!(inv.slots.iter().flatten().map(|s| s.count).sum::<u32>(), 16);
    }

    #[test]
    fn offhand_is_refilled() {
        let mut inv = Inventory::empty();
        inv.off = Some(Stack::new(Item::Torch, 1));
        inv.slots[20] = Some(Stack::new(Item::Torch, 4));
        assert!(inv.use_one(OFF));
        run(&mut inv, true, false);
        assert_eq!(inv.off.unwrap().count, 4);
    }

    #[test]
    fn waits_for_eating_and_respects_toggle() {
        let mut inv = Inventory::empty();
        inv.slots[12] = Some(Stack::new(Item::Bread, 2));
        inv.note_spent(0, Item::Bread);
        assert!(run(&mut inv, true, true).is_empty() && inv.slots[0].is_none());
        assert_eq!(run(&mut inv, true, false).len(), 1);
        inv.slots[0] = None;
        inv.slots[12] = Some(Stack::new(Item::Bread, 2));
        inv.note_spent(0, Item::Bread);
        assert!(run(&mut inv, false, false).is_empty() && inv.slots[0].is_none() && inv.spent.is_empty());
    }

    #[test]
    fn manual_drop_and_missing_item_do_nothing() {
        let mut inv = Inventory::empty();
        inv.slots[0] = Some(Stack::new(Item::Wood, 1));
        inv.slots[15] = Some(Stack::new(Item::Wood, 5));
        crate::drops::take(&mut inv.slots[0], true);
        assert!(run(&mut inv, true, false).is_empty() && inv.slots[0].is_none());
        inv.note_spent(0, Item::Glass);
        assert!(run(&mut inv, true, false).is_empty());
        // Клетку успели занять — не трогаем.
        inv.slots[0] = Some(Stack::new(Item::Sand, 1));
        inv.note_spent(0, Item::Wood);
        assert!(run(&mut inv, true, false).is_empty());
    }
}
