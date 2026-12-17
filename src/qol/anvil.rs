//! Ковка на наковальне тратит голод. Анимации ударов у неё нет: голод уходит, когда забирают готовое.
//! Переименование бесплатное.

use crate::anvil::Mode;
use crate::hud::Vitals;
use crate::inventory::Stack;

/// Доля голода за ковку и за каждый уровень материала, %.
const BASE: f32 = 3.0;
const PER_TIER: f32 = 1.0;

/// Цена в процентах полного голода.
pub fn cost(mode: Mode, out: &Stack) -> f32 {
    match mode {
        Mode::Rod(Some(p)) | Mode::Tool(Some(p)) => BASE + PER_TIER * crate::inventory::mods::Material::of(out.mods.parts[p]).rank(),
        Mode::Repair => BASE,
        _ => 0.0,
    }
}

pub fn afford(v: &Vitals, cost: f32) -> bool {
    v.hunger >= v.max_hunger * cost / 100.0
}

/// Потратить. До нуля не доводит: от самой ковки голодать не начинают.
pub fn pay(v: &mut Vitals, cost: f32) {
    let floor = v.hunger.min(1.0);
    v.hunger = (v.hunger - v.max_hunger * cost / 100.0).max(floor);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::Item;
    use crate::inventory::mods::BLADE;

    #[test]
    fn cost_grows_with_tier() {
        let mut s = Stack::new(Item::Pickaxe, 1);
        for tier in 0..9 {
            s.mods.parts[BLADE] = tier;
            assert_eq!(cost(Mode::Tool(Some(BLADE)), &s), 3.0 + f32::from(tier));
        }
        assert_eq!(cost(Mode::Rename, &s), 0.0);
    }

    #[test]
    fn blocked_when_hungry_and_never_zero() {
        let mut v = Vitals { hunger: 4.0, ..Default::default() };
        assert!(afford(&v, 4.0) && !afford(&v, 5.0));
        pay(&mut v, 4.0);
        assert_eq!(v.hunger, 1.0);
        v.hunger = 50.0;
        pay(&mut v, 4.0);
        assert_eq!(v.hunger, 46.0);
        v.hunger = 0.0;
        pay(&mut v, 0.0);
        assert_eq!(v.hunger, 0.0);
    }
}
