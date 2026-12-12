//! Всплески и круги на воде.
//! Прыжок или падение в воду: пиксельный всплеск из кубиков 1/8 м (столб с белой верхушкой
//! и белая корона), анимация по кадрам, плюс брызги-кубики.
//! Круги на воде рисует шейдер воды (`WaterRipples`), поэтому они не вылезают на берег.

use crate::player::Player;
use crate::sky::SkyState;
use crate::water::{WATER_LAYER, WATER_Y, WaterRipples};
use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::RenderLayers;
use bevy::mesh::PrimitiveTopology;
use bevy::prelude::*;
use std::collections::HashMap;

/// С какой скорости падения появляется всплеск.
const SPLASH_MIN_SPEED: f32 = 4.0;
const FRAME_TIME: f32 = 0.09;
const RIPPLE_EVERY: f32 = 0.35;
const DROP_GRAVITY: f32 = 20.0;
/// Размер «пикселя» всплеска в метрах.
const VOXEL: f32 = 0.125;

const BLUE: [f32; 3] = [0.20, 0.52, 0.95];
const LIGHT: [f32; 3] = [0.55, 0.82, 1.0];
const WHITE: [f32; 3] = [1.0, 1.0, 1.0];

/// Кадры всплеска: (высота столба, радиус короны, высота короны) в кубиках.
const FRAMES: [(i32, i32, i32); 9] = [
    (3, 3, 1),
    (7, 4, 2),
    (11, 5, 3),
    (14, 6, 3),
    (15, 7, 3),
    (13, 8, 2),
    (9, 9, 2),
    (5, 9, 1),
    (2, 10, 1),
];

/// Кадры всплесков предметов: (высота столба, радиус короны, высота короны, толщина столба).
const ITEM_FRAMES: [&[(i32, i32, i32, f32)]; 6] = [
    // Пушинка: только корона-колечко.
    &[(1, 1, 1, 0.8), (2, 2, 1, 0.6), (1, 2, 1, 0.5), (0, 3, 1, 0.0)],
    // Лёгкий: короткий хлюп.
    &[(2, 2, 1, 1.2), (4, 2, 2, 1.2), (6, 3, 2, 1.0), (4, 4, 1, 1.0), (1, 4, 1, 1.0)],
    // Средний: столбик и корона.
    &[(3, 2, 1, 1.8), (6, 3, 2, 1.8), (9, 4, 3, 1.6), (10, 5, 3, 1.4), (7, 6, 2, 1.2), (3, 6, 1, 1.0)],
    // Тяжёлый: широкая чаша, потом высокий столб — как от игрока, но шире.
    &[(2, 4, 3, 3.0), (4, 5, 5, 3.0), (8, 6, 6, 2.8), (13, 7, 5, 2.6), (17, 8, 4, 2.4), (15, 9, 3, 2.2), (10, 10, 2, 2.0), (5, 11, 1, 1.6), (2, 12, 1, 1.0)],
    // Очень тяжёлый (верстак, сундук, печь): воронка шире, столб выше и дольше.
    &[(2, 5, 4, 3.6), (5, 6, 6, 3.6), (10, 8, 7, 3.4), (16, 9, 7, 3.2), (21, 10, 6, 3.0), (23, 11, 5, 2.8), (19, 12, 4, 2.6), (13, 13, 3, 2.2), (7, 14, 2, 1.8), (3, 15, 1, 1.2)],
    // Самый тяжёлый (наковальня): огромная чаша и столб воды выше игрока.
    &[(3, 6, 5, 4.4), (6, 8, 8, 4.4), (12, 10, 9, 4.2), (19, 11, 9, 4.0), (26, 12, 8, 3.8), (30, 13, 7, 3.6), (28, 14, 6, 3.4), (22, 15, 5, 3.0), (15, 16, 4, 2.6), (8, 17, 2, 2.0), (3, 18, 1, 1.4)],
];
/// Сколько брызг, их скорость и круг на воде — по весу.
const ITEM_DROPS: [(usize, f32, f32); 6] = [(3, 0.35, 0.3), (7, 0.55, 0.6), (12, 0.85, 1.0), (24, 1.35, 2.0), (36, 1.6, 2.8), (52, 1.9, 3.8)];

/// Вес (кг) -> вид всплеска.
pub fn tier(kg: f32) -> u8 {
    match kg {
        k if k < 0.6 => 0,
        k if k < 2.5 => 1,
        k if k < 15.0 => 2,
        k if k < 60.0 => 3,
        k if k < 110.0 => 4,
        // Наковальня (120 кг) — самый сильный всплеск.
        _ => 5,
    }
}

#[derive(Component)]
struct Splash {
    age: f32,
    frames: Vec<Handle<Mesh>>,
    frame_time: f32,
}

#[derive(Component)]
struct Drop {
    velocity: Vec3,
}

/// Запросы всплеска со стороны (например, из режима снимков): (точка, сила).
#[derive(Resource, Default)]
pub struct SplashRequests(pub Vec<(Vec3, f32)>, /* всплески предметов */ pub Vec<(Vec3, u8)>);

#[derive(Resource)]
struct SplashAssets {
    frames: Vec<Handle<Mesh>>,
    /// Всплески предметов по весу: пушинка, лёгкий, средний, тяжёлый.
    items: Vec<Vec<Handle<Mesh>>>,
    drop: Handle<Mesh>,
}

pub struct SplashPlugin;

impl Plugin for SplashPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SplashRequests>()
            .add_systems(Startup, setup)
            .add_systems(Update, (detect, animate_splash, animate_drops));
    }
}

fn hash(x: i32, y: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(374_761_393) ^ (y as u32).wrapping_mul(668_265_263);
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    ((h ^ (h >> 16)) & 0xffff) as f32 / 65535.0
}

/// Меш из кубиков: рисуются только грани, не прикрытые соседями. Грани затенены по-разному,
/// как в пиксель-арте: верх светлый, бока темнее.
fn voxel_mesh(voxels: &HashMap<IVec3, [f32; 3]>) -> Mesh {
    const FACES: [([i32; 3], [[f32; 3]; 4], f32); 6] = [
        (
            [0, 1, 0],
            [[0., 1., 0.], [0., 1., 1.], [1., 1., 1.], [1., 1., 0.]],
            1.0,
        ),
        (
            [0, -1, 0],
            [[0., 0., 0.], [1., 0., 0.], [1., 0., 1.], [0., 0., 1.]],
            0.6,
        ),
        (
            [1, 0, 0],
            [[1., 0., 0.], [1., 1., 0.], [1., 1., 1.], [1., 0., 1.]],
            0.88,
        ),
        (
            [-1, 0, 0],
            [[0., 0., 0.], [0., 0., 1.], [0., 1., 1.], [0., 1., 0.]],
            0.88,
        ),
        (
            [0, 0, 1],
            [[0., 0., 1.], [1., 0., 1.], [1., 1., 1.], [0., 1., 1.]],
            0.76,
        ),
        (
            [0, 0, -1],
            [[0., 0., 0.], [0., 1., 0.], [1., 1., 0.], [1., 0., 0.]],
            0.76,
        ),
    ];
    let mut positions = Vec::new();
    let mut colors = Vec::new();
    for (pos, color) in voxels {
        for (normal, corners, shade) in FACES {
            if voxels.contains_key(&(*pos + IVec3::from_array(normal))) {
                continue;
            }
            let c = Color::srgb(color[0] * shade, color[1] * shade, color[2] * shade)
                .to_linear()
                .to_f32_array();
            let v = |i: usize| {
                let k = corners[i];
                [
                    (pos.x as f32 + k[0] - 0.5) * VOXEL,
                    (pos.y as f32 + k[1]) * VOXEL,
                    (pos.z as f32 + k[2] - 0.5) * VOXEL,
                ]
            };
            for i in [0, 1, 2, 0, 2, 3] {
                positions.push(v(i));
                colors.push(c);
            }
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
}

/// Один кадр всплеска: столб, сужающийся кверху, с белой верхушкой, и корона зубцов вокруг.
fn splash_frame(height: i32, crown_r: i32, crown_h: i32, thick: f32) -> Mesh {
    let mut voxels = HashMap::new();
    for y in 0..height {
        let frac = y as f32 / height.max(1) as f32;
        let r = thick * (1.0 - frac * 0.75);
        for z in -3..=3 {
            for x in -3..=3 {
                let d = ((x * x + z * z) as f32).sqrt();
                if d > r {
                    continue;
                }
                let color = if frac > 0.7 || y == height - 1 {
                    WHITE
                } else if d > r - 1.0 {
                    LIGHT
                } else {
                    BLUE
                };
                voxels.insert(IVec3::new(x, y, z), color);
            }
        }
    }
    // Корона: зубцы разной высоты по кругу, верх белый.
    let teeth = 8 + crown_r * 2;
    for i in 0..teeth {
        let a = i as f32 / teeth as f32 * std::f32::consts::TAU;
        let x = (a.cos() * crown_r as f32).round() as i32;
        let z = (a.sin() * crown_r as f32).round() as i32;
        let h = ((crown_h as f32) * (0.5 + hash(i, crown_r)))
            .round()
            .max(1.0) as i32;
        for y in 0..h {
            let color = if y == h - 1 { WHITE } else { BLUE };
            voxels.insert(IVec3::new(x, y, z), color);
        }
    }
    voxel_mesh(&voxels)
}

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>) {
    let frames = FRAMES
        .iter()
        .map(|&(h, r, ch)| meshes.add(splash_frame(h, r, ch, 2.6)))
        .collect();
    let items = ITEM_FRAMES.iter().map(|f| f.iter().map(|&(h, r, ch, w)| meshes.add(splash_frame(h, r, ch, w))).collect()).collect();
    let mut drop = HashMap::new();
    drop.insert(IVec3::ZERO, WHITE);
    commands.insert_resource(SplashAssets {
        frames,
        items,
        drop: meshes.add(voxel_mesh(&drop)),
    });
}

fn unlit(light: f32) -> StandardMaterial {
    StandardMaterial {
        base_color: Color::srgb(light, light, light),
        unlit: true,
        ..default()
    }
}

/// Следит за ногами игрока: пересекли поверхность на скорости — всплеск,
/// идёт по воде — круги.
#[allow(clippy::too_many_arguments)]
fn detect(
    mut commands: Commands,
    time: Res<Time>,
    sky: Res<SkyState>,
    assets: Res<SplashAssets>,
    mut ripples: ResMut<WaterRipples>,
    mut requests: ResMut<SplashRequests>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    player: Query<(&Player, &Transform)>,
    mut state: Local<(Option<f32>, f32)>,
) {
    let Ok((p, tf)) = player.single() else {
        return;
    };
    let (prev_feet, ripple_timer) = &mut *state;
    // Без воды в этой клетке (яма на суше) ни всплесков, ни кругов. Вода — море или
    // речка и пруд Янтарного леса (правки 2026-12-12c, этап D: «у воды НЕТ всплеска»);
    // высота ног считается от её уровня, так `prev > 0 && feet <= 0` — вход в воду.
    let level = crate::water::surface_level(tf.translation.x, tf.translation.z);
    let feet = level.map_or(50.0, |l| tf.translation.y - l);
    let level = level.unwrap_or(WATER_Y);
    let light = 0.2 + 0.8 * sky.day;
    let at = Vec3::new(tf.translation.x, level - 0.1, tf.translation.z);

    // Всплеск: ноги только что ушли под воду, и падали быстро.
    let mut todo = std::mem::take(&mut requests.0);
    if let Some(prev) = *prev_feet
        && prev > 0.0
        && feet <= 0.0
        && -p.velocity.y > SPLASH_MIN_SPEED
    {
        todo.push((at, (-p.velocity.y / 12.0).clamp(0.7, 1.4)));
    }
    for (at, strength) in todo {
        let mat = materials.add(unlit(light));
        commands.spawn((
            Splash { age: 0.0, frames: assets.frames.clone(), frame_time: FRAME_TIME },
            Mesh3d(assets.frames[0].clone()),
            MeshMaterial3d(mat.clone()),
            Transform::from_translation(at).with_scale(Vec3::splat(strength)),
            RenderLayers::layer(WATER_LAYER),
        ));
        let count = (10.0 * strength) as usize + 6;
        for i in 0..count {
            let a = i as f32 / count as f32 * std::f32::consts::TAU + feet * 13.0;
            let out = 1.2 + (i % 3) as f32 * 0.8;
            let up = 4.0 + (i % 4) as f32 * 1.2;
            commands.spawn((
                Drop {
                    velocity: Vec3::new(a.cos() * out, up, a.sin() * out) * strength,
                },
                Mesh3d(assets.drop.clone()),
                MeshMaterial3d(mat.clone()),
                Transform::from_translation(at + Vec3::Y * 0.4),
                RenderLayers::layer(WATER_LAYER),
            ));
        }
        ripples.add(at.xz(), 1.5 * strength);
    }
    for (at, tier) in std::mem::take(&mut requests.1) {
        let tier = (tier as usize).min(ITEM_FRAMES.len() - 1);
        let (count, speed, ring) = ITEM_DROPS[tier];
        let mat = materials.add(unlit(light));
        commands.spawn((
            Splash { age: 0.0, frames: assets.items[tier].clone(), frame_time: [0.06, 0.07, 0.08, 0.1, 0.105, 0.11][tier] },
            Mesh3d(assets.items[tier][0].clone()),
            MeshMaterial3d(mat.clone()),
            Transform::from_translation(at).with_scale(Vec3::splat([0.55, 0.7, 0.9, 1.25, 1.5, 1.8][tier])),
            RenderLayers::layer(WATER_LAYER),
        ));
        for i in 0..count {
            let a = (i as f32 + hash(i as i32, (at.x * 31.0) as i32)) / count as f32 * std::f32::consts::TAU;
            let up = 3.0 + 3.0 * hash(i as i32, (at.z * 17.0) as i32);
            commands.spawn((
                Drop { velocity: Vec3::new(a.cos() * 1.3, up, a.sin() * 1.3) * speed },
                Mesh3d(assets.drop.clone()),
                MeshMaterial3d(mat.clone()),
                Transform::from_translation(at + Vec3::Y * 0.2).with_scale(Vec3::splat([0.4, 0.5, 0.75, 1.0, 1.15, 1.3][tier])),
                RenderLayers::layer(WATER_LAYER),
            ));
        }
        ripples.add(at.xz(), ring);
    }
    *prev_feet = Some(feet);

    // Круги: ноги в воде, голова над водой (или у самой поверхности), игрок движется.
    let head = feet + 1.8;
    let wading = feet < 0.0 && head > -0.3;
    let moving = Vec2::new(p.velocity.x, p.velocity.z).length() > 1.0;
    *ripple_timer -= time.delta_secs();
    if wading && moving && *ripple_timer <= 0.0 {
        *ripple_timer = RIPPLE_EVERY;
        ripples.add(at.xz(), 0.5);
    }
}

fn animate_splash(
    mut commands: Commands,
    time: Res<Time>,
    mut splashes: Query<(Entity, &mut Splash, &mut Mesh3d)>,
) {
    for (e, mut s, mut mesh) in &mut splashes {
        s.age += time.delta_secs();
        let frame = (s.age / s.frame_time) as usize;
        match s.frames.get(frame) {
            Some(h) => {
                if mesh.0 != *h {
                    mesh.0 = h.clone();
                }
            }
            None => commands.entity(e).despawn(),
        }
    }
}

fn animate_drops(
    mut commands: Commands,
    time: Res<Time>,
    mut drops: Query<(Entity, &mut Drop, &mut Transform)>,
) {
    let dt = time.delta_secs();
    for (e, mut d, mut tf) in &mut drops {
        d.velocity.y -= DROP_GRAVITY * dt;
        tf.translation += d.velocity * dt;
        let q = tf.translation;
        // Капля ушла под воду (море, пруд, речка) или в землю у берега.
        let under = crate::water::depth_at(q) > 0.0 || crate::water::surface_level(q.x, q.z).is_some_and(|l| q.y < l);
        if d.velocity.y < 0.0 && (under || q.y < crate::world::terrain::surface_y(q.x, q.z) || q.y < -200.0) {
            commands.entity(e).despawn();
        }
    }
}

#[cfg(test)]
mod tier_tests {
    use super::*;
    use crate::inventory::Item;

    #[test]
    fn six_splashes_and_the_anvil_is_the_biggest() {
        assert_eq!(ITEM_FRAMES.len(), ITEM_DROPS.len());
        assert_eq!(tier(Item::Fiber.mass()), 0);
        assert_eq!(tier(Item::Workbench.mass()), 3);
        assert_eq!(tier(Item::Furnace.mass()), 4);
        assert_eq!(tier(Item::Anvil.mass()), 5);
    }
}
