//! Находки на крючке (Update 6.1, этап 5): иногда вместо рыбы клюёт не рыба — водоросль, коряга,
//! бутылочка, кремень, жемчужина, а изредка чужой старый крюк. Вытаскиваются той же планкой, только
//! лёгкой (`challenge`): находка не сопротивляется. В лесных прудах — своё: камыш, трава, жёлуди.
//! Награды за бестиарий рыб — `Milestone` (25/50/75/100 %), выдаются один раз, номер в сохранении.

use super::species::{Challenge, Species};
use crate::inventory::Item;

/// Доля поклёвок, где вместо рыбы находка: на глубине чуть чаще, удача вставок прибавляет немного.
pub fn chance(depth: f32, luck: f32) -> f32 {
    let deep = if depth > 4.0 { 0.04 } else { 0.0 };
    ((0.10 + deep) * luck.max(1.0).sqrt()).min(0.25)
}

/// (предмет, сколько от и до, вес). Жемчуг и крюки — редкость.
const SEA: [(Item, u32, u32, f32); 7] = [
    (Item::Kelp, 1, 3, 30.0),
    (Item::Wood, 1, 2, 18.0),
    (Item::Bottle, 1, 1, 12.0),
    (Item::Flint, 1, 2, 10.0),
    (Item::Pearl, 1, 1, 4.0),
    (Item::IronHook, 1, 1, 3.0),
    (Item::GoldHook, 1, 1, 0.8),
];

const POND: [(Item, u32, u32, f32); 5] = [
    (Item::Reed, 1, 3, 30.0),
    (Item::AmberGrass, 1, 3, 20.0),
    (Item::Acorn, 1, 2, 15.0),
    (Item::Wood, 1, 1, 15.0),
    (Item::Bottle, 1, 1, 8.0),
];

/// Что за находка. Глубже и ночью жемчуг и крюки попадаются чаще. `roll`, `roll2` — 0..1.
pub fn pick(depth: f32, night: bool, amber: bool, roll: f32, roll2: f32) -> (Item, u32) {
    let table: &[(Item, u32, u32, f32)] = if amber { &POND } else { &SEA };
    let boost = |i: Item| match i {
        Item::Pearl | Item::IronHook | Item::GoldHook => {
            (if depth > 4.0 { 2.0 } else { 1.0 }) * if night { 1.5 } else { 1.0 }
        }
        _ => 1.0,
    };
    let total: f32 = table.iter().map(|t| t.3 * boost(t.0)).sum();
    let mut x = roll.clamp(0.0, 0.9999) * total;
    let &(item, lo, hi, _) = table
        .iter()
        .find(|t| {
            x -= t.3 * boost(t.0);
            x < 0.0
        })
        .unwrap_or(&table[0]);
    let n = lo + ((hi - lo + 1) as f32 * roll2.clamp(0.0, 0.9999)) as u32;
    (item, n)
}

/// Находка не дерётся: стрелка медленная, зелёная шире, зона стоит.
pub fn challenge() -> Challenge {
    Challenge { speed: 0.55, green: 0.16, yellow: 0.3, drift: 0.0 }
}

/// Награда за долю пойманных видов рыб.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Milestone {
    /// Сколько процентов бестиария.
    pub pct: u32,
    pub gifts: &'static [(Item, u32)],
    pub xp: u32,
}

pub const MILESTONES: [Milestone; 4] = [
    // Пользователь 2026-12-18: «награду поскромнее, а то какие 3 пейнита» — по одной вещи, без пейнита.
    Milestone { pct: 25, gifts: &[(Item::Pearl, 1)], xp: 30 },
    Milestone { pct: 50, gifts: &[(Item::GoldHook, 1)], xp: 60 },
    Milestone { pct: 75, gifts: &[(Item::Ore(crate::camp::ore::Mineral::Ruby), 1)], xp: 100 },
    // 100 %: ещё и «Мастер-рыболов» — удача на редких рыб и находки навсегда +10 % (`MASTER_LUCK`).
    Milestone { pct: 100, gifts: &[(Item::Ore(crate::camp::ore::Mineral::Tanzanite), 1)], xp: 200 },
];

/// Удача «Мастера-рыболова» (весь бестиарий).
pub const MASTER_LUCK: f32 = 1.10;

/// Сколько видов нужно для награды с таким процентом (округление вверх, 100 % — все).
pub fn need(pct: u32) -> usize {
    (Species::ALL.len() * pct as usize).div_ceil(100)
}

/// Какие награды положены при `caught` видах, если выданы те, что в битах `given`. Новые биты — второе.
pub fn due(caught: usize, given: u8) -> (Vec<Milestone>, u8) {
    let mut bits = given;
    let mut out = Vec::new();
    for (i, m) in MILESTONES.iter().enumerate() {
        if given & (1 << i) == 0 && caught >= need(m.pct) {
            bits |= 1 << i;
            out.push(*m);
        }
    }
    (out, bits)
}

/// Весь бестиарий выдан (последний бит).
pub fn master(given: u8) -> bool {
    given & (1 << (MILESTONES.len() - 1)) != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_are_rare_and_tables_reachable() {
        assert!(chance(1.0, 1.0) >= 0.09 && chance(10.0, 2.4) <= 0.25);
        let mut seen = std::collections::HashSet::new();
        for i in 0..400 {
            let r = i as f32 / 400.0;
            let (it, n) = pick(6.0, true, false, r, 0.99);
            assert!(n >= 1 && n <= 3);
            seen.insert(it);
        }
        assert_eq!(seen.len(), SEA.len(), "каждая морская находка выпадает");
        let (pond, _) = pick(1.0, false, true, 0.0, 0.0);
        assert_eq!(pond, Item::Reed);
        for t in SEA.iter().chain(POND.iter()) {
            assert!(Item::all().contains(&t.0), "{:?} есть в списке предметов", t.0);
        }
    }

    #[test]
    fn milestones_given_once_in_order() {
        let (none, b0) = due(0, 0);
        assert!(none.is_empty() && b0 == 0);
        let quarter = need(25);
        let (got, b1) = due(quarter, 0);
        assert_eq!(got.iter().map(|m| m.pct).collect::<Vec<_>>(), vec![25]);
        assert!(due(quarter, b1).0.is_empty(), "второй раз не выдаётся");
        // Старое сохранение с полным бестиарием: всё сразу.
        let (all, b2) = due(Species::ALL.len(), 0);
        assert_eq!(all.len(), 4);
        assert!(master(b2) && !master(b1));
        assert_eq!(need(100), Species::ALL.len());
    }
}
