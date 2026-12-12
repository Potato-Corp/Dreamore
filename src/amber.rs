//! Янтарь в траве Янтарного Леса (docs/archive/AMBER_SULFUR.md, этап 3): маленькие и большие
//! камушки лежат в траве, наведи прицел — видно цену (зависит от размера), E — подобрать.
//! В клетке 2–5 камушков. Где лежит янтарь, решает зерно мира и номер клетки `CELL`, поэтому хранится только
//! подобранное (строки `amber cx cz k` в сохранении). Камушки ставятся вокруг игрока
//! и убираются, когда он уходит.

use crate::camp::ore::Mineral;
use crate::drops::{Aiming, Interact, ray_hit};
use crate::inventory::{Gain, Item};
use crate::player::{Player, PlayerCamera};
use crate::world::terrain::{self, Biome};
use bevy::prelude::*;
use std::collections::{HashMap, HashSet};

mod brookfx;
mod leaves;

/// Клетка расстановки, м: в каждой 0–2 камушка.
const CELL: f32 = 24.0;
/// Ставим камушки в клетках ближе стольких клеток от игрока, убираем дальше `FAR`.
const NEAR: i32 = 3;
const FAR: i32 = 4;
/// Доля крупных камушков.
const BIG_SHARE: f32 = 0.3;

#[derive(Component)]
struct Pebble {
    cell: IVec2,
    k: u8,
    size: f32,
}

/// Подобранное (клетка, номер в клетке) и что стоит сейчас.
#[derive(Resource, Default)]
pub struct AmberField {
    taken: HashSet<(i32, i32, u8)>,
    live: HashMap<IVec2, Vec<Entity>>,
    last: Option<IVec2>,
}

#[derive(Resource)]
struct PebbleAssets {
    mesh: Handle<Mesh>,
    mat: Handle<StandardMaterial>,
}

pub struct AmberPlugin;

impl Plugin for AmberPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((leaves::plugin, brookfx::plugin));
        app.init_resource::<AmberField>()
            .add_systems(Startup, setup)
            .add_systems(Update, (stream, aim.in_set(Aiming), pickup.after(Aiming).run_if(crate::menu::playing)));
    }
}

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let mut mesh = Sphere::new(1.0).mesh().ico(1).unwrap_or_else(|_| Sphere::new(1.0).mesh().uv(8, 6));
    mesh.duplicate_vertices();
    mesh.compute_flat_normals();
    let mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.95, 0.52, 0.10),
        // Лёгкое свечение (просьба 2026-12-04): видно в траве и в сумерках.
        emissive: LinearRgba::rgb(1.5, 0.62, 0.08),
        perceptual_roughness: 0.25,
        reflectance: 0.6,
        ..default()
    });
    commands.insert_resource(PebbleAssets { mesh: meshes.add(mesh), mat });
}

fn hash(a: i32, b: i32, k: u32) -> u32 {
    let mut h = (a as u32).wrapping_mul(0x8da6_b343) ^ (b as u32).wrapping_mul(0xd816_3841) ^ k.wrapping_mul(0x9E37_79B9) ^ terrain::world_seed().wrapping_mul(0x27d4_eb2d);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^ (h >> 15)
}

fn unit(h: u32) -> f32 {
    (h % 10_000) as f32 / 10_000.0
}

/// Камушки клетки: место (на земле), размер 0..1. Только в глубине леса и на суше.
pub fn spots(cell: IVec2) -> Vec<(u8, Vec3, f32)> {
    let roll = unit(hash(cell.x, cell.y, 1));
    // Больше янтаря (просьба пользователя 2026-12-03): 2–5 камушков в клетке вместо 0–2.
    // Номера k прежние, поэтому подобранное в старых сохранениях остаётся подобранным.
    let n = if roll < 0.3 { 2 } else if roll < 0.65 { 3 } else if roll < 0.9 { 4 } else { 5 };
    let mut out = Vec::new();
    for k in 0..n as u8 {
        let h = |s: u32| unit(hash(cell.x, cell.y, 10 + s + k as u32 * 7));
        let x = (cell.x as f32 + 0.1 + 0.8 * h(0)) * CELL;
        let z = (cell.y as f32 + 0.1 + 0.8 * h(1)) * CELL;
        if terrain::biome_at(x, z) != Biome::Amber || terrain::amber_weight(x, z) < 0.7 || crate::camp::layout::keep_clear(x, z) || crate::structures::sites::keep_clear(x, z) {
            continue;
        }
        let y = terrain::surface_y(x, z);
        if y < crate::water::WATER_Y + 0.3 || crate::world::brooks::shore(x, z) > 0.0 {
            continue;
        }
        let size = if h(2) < BIG_SHARE { 0.65 + 0.35 * h(3) } else { 0.4 * h(3) };
        out.push((k, Vec3::new(x, y, z), size));
    }
    out
}

/// Радиус камушка, м.
fn radius(size: f32) -> f32 {
    0.07 + 0.11 * size
}

fn stream(
    mut commands: Commands,
    mut field: ResMut<AmberField>,
    assets: Option<Res<PebbleAssets>>,
    player: Query<&Transform, With<Player>>,
) {
    let (Some(a), Ok(tf)) = (assets, player.single()) else {
        return;
    };
    let p = tf.translation;
    let here = (p.xz() / CELL).floor().as_ivec2();
    if field.last == Some(here) {
        return;
    }
    field.last = Some(here);
    // Под землёй (шахта) янтаря рядом нет.
    let keep = |c: IVec2| (c - here).abs().max_element() <= FAR && p.y > crate::camp::mine::MINE_TOP;
    let gone: Vec<IVec2> = field.live.keys().copied().filter(|c| !keep(*c)).collect();
    for c in gone {
        for e in field.live.remove(&c).unwrap_or_default() {
            commands.entity(e).try_despawn();
        }
    }
    if p.y < crate::camp::mine::MINE_TOP {
        return;
    }
    for dz in -NEAR..=NEAR {
        for dx in -NEAR..=NEAR {
            let c = here + IVec2::new(dx, dz);
            if field.live.contains_key(&c) {
                continue;
            }
            let mut list = Vec::new();
            for (k, at, size) in spots(c) {
                if field.taken.contains(&(c.x, c.y, k)) {
                    continue;
                }
                let r = radius(size);
                let h = hash(c.x, c.y, 40 + k as u32);
                let rot = Quat::from_euler(EulerRot::YXZ, unit(h) * std::f32::consts::TAU, unit(h >> 3) * 0.8, unit(h >> 6) * 0.8);
                let e = commands
                    .spawn((
                        Pebble { cell: c, k, size },
                        Mesh3d(a.mesh.clone()),
                        MeshMaterial3d(a.mat.clone()),
                        Transform::from_translation(at + Vec3::Y * r * 0.45).with_rotation(rot).with_scale(Vec3::new(r, r * 0.7, r * 0.85)),
                    ))
                    .id();
                list.push(e);
            }
            field.live.insert(c, list);
        }
    }
}

fn aim(camera: Query<&GlobalTransform, With<PlayerCamera>>, q: Query<(Entity, &Pebble, &Transform)>, mut interact: ResMut<Interact>) {
    let Ok(cam) = camera.single() else {
        return;
    };
    for (e, p, tf) in &q {
        if let Some(d) = ray_hit(cam, tf.translation, radius(p.size) + 0.08) {
            interact.offer_item(e, d, Item::Ore(Mineral::Amber), 1, tf.translation);
            if interact.target == Some(e) {
                interact.note = Mineral::Amber.price(p.size).map(|v| format!("{v} $"));
                interact.name = Some(if p.size > 0.5 { "Крупный янтарь" } else { "Маленький янтарь" }.into());
            }
        }
    }
}

fn pickup(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    interact: Res<Interact>,
    chat: Res<crate::chat::ChatState>,
    q: Query<(&Pebble, &Transform)>,
    mut field: ResMut<AmberField>,
    mut gain: MessageWriter<Gain>,
) {
    if chat.open || !keys.just_pressed(KeyCode::KeyE) {
        return;
    }
    let Some(e) = interact.target else {
        return;
    };
    let Ok((p, tf)) = q.get(e) else {
        return;
    };
    gain.write(Gain { item: Item::Ore(Mineral::Amber), count: crate::shop::lucky_count(), at: tf.translation, wear: 0, mods: None });
    field.taken.insert((p.cell.x, p.cell.y, p.k));
    if let Some(list) = field.live.get_mut(&p.cell) {
        list.retain(|x| *x != e);
    }
    commands.entity(e).despawn();
}

pub fn save_lines(world: &World) -> Vec<String> {
    let mut v: Vec<_> = world.resource::<AmberField>().taken.iter().copied().collect();
    v.sort();
    v.into_iter().map(|(x, z, k)| format!("{x} {z} {k}")).collect()
}

pub fn load(world: &mut World, lines: &[String]) {
    reset(world);
    let mut f = world.resource_mut::<AmberField>();
    for l in lines {
        let w: Vec<&str> = l.split_whitespace().collect();
        if let [x, z, k] = w[..]
            && let (Ok(x), Ok(z), Ok(k)) = (x.parse(), z.parse(), k.parse())
        {
            f.taken.insert((x, z, k));
        }
    }
}

/// Новый мир: всё снова лежит, камушки ставятся заново.
pub fn reset(world: &mut World) {
    let live: Vec<Entity> = world.resource_mut::<AmberField>().live.drain().flat_map(|(_, v)| v).collect();
    for e in live {
        if let Ok(e) = world.get_entity_mut(e) {
            e.despawn();
        }
    }
    *world.resource_mut::<AmberField>() = AmberField::default();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amber_lies_only_in_the_forest_and_has_both_sizes() {
        let _seed = terrain::lock_seed(12345);
        let (mut small, mut big) = (0, 0);
        let (ax, az) = terrain::amber_point(0, 300.0);
        let mid = IVec2::new((ax / 24.0) as i32, (az / 24.0) as i32);
        for z in -12..12 {
            for x in -12..12 {
                for (_, at, size) in spots(mid + IVec2::new(x, z)) {
                    assert_eq!(terrain::biome_at(at.x, at.z), Biome::Amber);
                    if size > 0.5 { big += 1 } else { small += 1 }
                }
            }
        }
        assert!(small > 20 && big > 5, "маленьких {small}, крупных {big}");
        // У лагеря янтаря нет.
        for z in -4..4 {
            for x in -4..4 {
                assert!(spots(IVec2::new(x, z)).is_empty());
            }
        }
        assert!(Mineral::Amber.price(1.0) > Mineral::Amber.price(0.0));
    }
}
