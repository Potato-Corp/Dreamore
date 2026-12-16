//! Креатив: колесо мыши (нажатие) берёт то, на что смотришь.

use bevy::camera::primitives::Aabb;
use bevy::prelude::*;

use crate::camp::underground::OreRock;
use crate::drops::{Aiming, Interact};
use crate::inventory::{HOTBAR, Inventory, Item, Notice, Stack, inventory_closed};
use crate::mining::{Hit, REACH, trace};
use crate::nature::{BerryBush, Body, Kind, Solid};
use crate::player::PlayerCamera;
use crate::world::terrain::{Ground, ground_at};

/// Кладёт предмет в руку: уже есть в хотбаре — выбирает его, есть в рюкзаке — меняет местами,
/// нет — выдаёт полную стопку. `false` — нет места.
fn pick_into(inv: &mut Inventory, item: Item) -> bool {
    let has = |s: &Option<Stack>| s.is_some_and(|s| s.item == item);
    if let Some(i) = inv.slots[..HOTBAR].iter().position(has) {
        inv.selected = i;
        return true;
    }
    let free = if inv.slots[inv.selected].is_none() { Some(inv.selected) } else { inv.slots[..HOTBAR].iter().position(Option::is_none) };
    let to = free.unwrap_or(inv.selected);
    if let Some(i) = (HOTBAR..inv.slots.len()).find(|i| has(&inv.slots[*i])) {
        inv.slots.swap(i, to);
    } else {
        // Хотбар полон: что было в руке, уходит в рюкзак.
        if inv.slots[to].is_some() {
            let Some(bag) = (HOTBAR..inv.slots.len()).find(|i| inv.slots[*i].is_none()) else {
                return false;
            };
            inv.slots.swap(bag, to);
        }
        inv.slots[to] = Some(Stack::new(item, item.max_stack()));
    }
    inv.selected = to;
    true
}

type Solids<'w, 's> = Query<'w, 's, (Entity, &'static Solid, &'static Transform, Option<&'static OreRock>, Has<BerryBush>)>;
type Stations<'w, 's> = Query<'w, 's, (&'static crate::craft::Placed, &'static Transform, &'static Aabb)>;

#[allow(clippy::too_many_arguments)]
fn pick(
    mouse: Res<ButtonInput<MouseButton>>,
    captured: Res<crate::player::MouseCaptured>,
    rules: Res<crate::rules::Rules>,
    (chat, lock): (Res<crate::chat::ChatState>, Res<crate::hands::HandLock>),
    interact: Res<Interact>,
    sea: Res<crate::underwater::interact::Aimed>,
    oysters: Query<(), With<crate::underwater::interact::Oyster>>,
    cam: Query<&GlobalTransform, With<PlayerCamera>>,
    solids: Solids,
    stations: Stations,
    mut inv: ResMut<Inventory>,
    mut notice: ResMut<Notice>,
) {
    if !mouse.just_pressed(MouseButton::Middle) || !rules.creative() || !captured.0 || chat.open || lock.0 {
        return;
    }
    let Ok(cam) = cam.single() else { return };
    let (o, dir) = (cam.translation(), cam.forward().as_vec3());
    let near: Vec<(Entity, Transform, Body)> =
        solids.iter().filter(|s| s.2.translation.distance(o) < REACH + s.1.body.reach()).map(|s| (s.0, *s.2, s.1.body)).collect();
    let hit = trace(o, dir, &near);
    let wall = match hit {
        Some(Hit::Solid(_, q) | Hit::Ground(q)) => q.distance(o),
        None => f32::MAX,
    };
    let station = stations
        .iter()
        .filter_map(|(p, tf, b)| crate::craft::box_hit(cam, tf, b).map(|d| (d, p.item)))
        .filter(|s| s.0 < wall + 0.1)
        .min_by(|a, b| a.0.total_cmp(&b.0));
    let block = crate::building::grid::ray(o, dir, REACH).filter(|h| h.t < wall + crate::building::BEHIND);
    let item = if let Some((item, ..)) = interact.item.filter(|_| interact.target.is_some()) {
        Some(item)
    } else if let Some((_, item)) = station {
        Some(item)
    } else if let Some(h) = block {
        Some(Item::Block(h.part.block))
    } else if let Some((_, i)) = sea.0 {
        Some(if i.kind == crate::underwater::placement::Kind::Kelp { Item::Kelp } else { Item::Flint })
    } else if interact.target.is_some_and(|t| oysters.contains(t)) {
        Some(Item::Pearl)
    } else {
        match hit {
            Some(Hit::Solid(e, _)) => solids.get(e).ok().map(|(_, s, _, ore, berry)| match (s.kind, ore) {
                (_, Some(ore)) => Item::Ore(ore.mineral),
                (Kind::Palm, _) => Item::Wood,
                (Kind::Rock, _) => Item::Stone,
                (Kind::Bush, _) if berry => Item::Berries,
                (Kind::Bush, _) => Item::Fiber,
            }),
            Some(Hit::Ground(q)) if crate::camp::mine::inside(q) => Some(Item::Stone),
            Some(Hit::Ground(q)) => Some(match ground_at(q.x, q.z) {
                Ground::Sand | Ground::Underwater => Item::Sand,
                Ground::Cliff if crate::world::terrain::natural_ground(q.x.round() as i32, q.z.round() as i32) == Ground::Grass => Item::Dirt,
                Ground::Cliff => Item::Stone,
                Ground::Grass => Item::Dirt,
            }),
            None => None,
        }
    };
    if let Some(item) = item
        && !pick_into(&mut inv, item)
    {
        notice.0 = Some("Нет места в инвентаре".into());
    }
}

pub struct PickPlugin;

impl Plugin for PickPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, pick.after(Aiming).run_if(crate::menu::playing).run_if(inventory_closed));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_select_swap_or_give() {
        let mut inv = Inventory::empty();
        inv.slots[3] = Some(Stack::new(Item::Wood, 2));
        assert!(pick_into(&mut inv, Item::Wood) && inv.selected == 3);
        inv.slots[HOTBAR + 1] = Some(Stack::new(Item::Sand, 5));
        assert!(pick_into(&mut inv, Item::Sand) && inv.held_stack().unwrap().count == 5);
        assert!(inv.slots[HOTBAR + 1].is_none());
        for s in &mut inv.slots[..HOTBAR] {
            s.get_or_insert(Stack::new(Item::Rope, 1));
        }
        inv.selected = 8;
        assert!(pick_into(&mut inv, Item::Dirt) && inv.held() == Some(Item::Dirt));
        assert_eq!(inv.slots[HOTBAR].unwrap().item, Item::Rope);
    }
}
