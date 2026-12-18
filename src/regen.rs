//! Пересоздание мира прямо в игре, без перезапуска окна: новый мир или другое сохранение.
//! Рельеф, вода и природа строятся из зерна, поэтому меняем зерно, убираем всё, что от него
//! зависит, и строим заново: природу и край мира — заново, рельеф и воду — пересборкой сеток.

use crate::drops::Dropped;
use crate::fishing::{Basket, Fishing, LiveFish};
use crate::inventory::Inventory;
use crate::mining::Cross;
use crate::nature::{CoralChunk, GrassChunk, Obstacles, Solid, spawn_nature};
use crate::world::edge::{EdgePiece, build_edge};
use crate::world::{CHUNK, WORLD_RADIUS, terrain};
use bevy::ecs::system::RunSystemOnce;
use bevy::prelude::*;

/// Все чанки мира (для пересборки рельефа и воды).
fn all_chunks() -> Vec<IVec2> {
    let mut v = Vec::new();
    for z in -WORLD_RADIUS..WORLD_RADIUS {
        for x in -WORLD_RADIUS..WORLD_RADIUS {
            v.push(IVec2::new(x, z));
        }
    }
    v
}

fn despawn_all<F: bevy::ecs::query::QueryFilter>(world: &mut World) {
    let list: Vec<Entity> = world.query_filtered::<Entity, F>().iter(world).collect();
    for e in list {
        if let Ok(ent) = world.get_entity_mut(e) {
            ent.despawn();
        }
    }
}

/// Строит мир из зерна `seed` на месте текущего. Инвентарь — стартовый, рыбалка сброшена.
pub fn regenerate(world: &mut World, seed: u32) {
    let started = std::time::Instant::now();
    terrain::set_world_seed(seed);
    crate::camp::layout::forget();
    crate::structures::sites::forget();
    terrain::reset_dig();
    crate::world::stream::reset(world);
    *world.resource_mut::<crate::nature::NatureEdits>() = crate::nature::NatureEdits::default();
    despawn_all::<With<Solid>>(world);
    despawn_all::<With<GrassChunk>>(world);
    despawn_all::<With<CoralChunk>>(world);
    despawn_all::<With<EdgePiece>>(world);
    despawn_all::<With<Dropped>>(world);
    despawn_all::<With<Basket>>(world);
    despawn_all::<With<crate::craft::Placed>>(world);
    despawn_all::<With<LiveFish>>(world);
    despawn_all::<With<Cross>>(world);
    despawn_all::<With<crate::camp::CampPiece>>(world);
    despawn_all::<With<crate::camp::underground::Nugget>>(world);
    *world.resource_mut::<Obstacles>() = Obstacles::default();
    if let Err(e) = world.run_system_once(spawn_nature) {
        error!("природа не построилась: {e:?}");
    }
    if let Err(e) = world.run_system_once(crate::camp::build_camp) {
        error!("лагерь не построился: {e:?}");
    }
    if let Err(e) = world.run_system_once(crate::camp::underground::build) {
        error!("шахта не построилась: {e:?}");
    }
    if let Err(e) = world.run_system_once(build_edge) {
        error!("край мира не построился: {e:?}");
    }
    // Рельеф и вода чанков строятся заново подгрузкой (`stream::reset` выше).
    *world.resource_mut::<Fishing>() = Fishing::default();
    *world.resource_mut::<Inventory>() = Inventory::starter();
    crate::building::reset(world);
    crate::map::reset(world);
    crate::underwater::reset(world);
    crate::dunes::reset(world);
    crate::pda::reset(world);
    crate::larbador::reset(world);
    crate::sector::reset(world);
    crate::shop::reset(world);
    crate::level::load(world, 0);
    crate::amber::reset(world);
    crate::farm::reset(world);
    crate::farm::trees::reset(world);
    crate::structures::reset(world);
    crate::falling_trees::reset(world);
    info!(
        "мир {seed} построен за {:.1} с ({} чанков по {CHUNK} м)",
        started.elapsed().as_secs_f32(),
        all_chunks().len()
    );
}
