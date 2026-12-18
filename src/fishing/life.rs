//! Живые рыбы: иногда появляются стайками в больших и глубоких водоёмах вокруг игрока,
//! плавают, обходят мель и уплывают от игрока. Поплавок рядом с ними клюёт быстрее.

use super::Fishing;
use super::species::{Rarity, Species, pick, pick_bottom};
use crate::drops::{Aiming, Interact, ray_hit};
use crate::hands::models::{FISH_CELLS, VS};
use crate::inventory::{Gain, Inventory, Item, Notice};
use crate::nature::models::Rng;
use crate::player::{Player, PlayerCamera};
use crate::water::WATER_Y;
use crate::world::terrain;
use bevy::light::NotShadowCaster;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;

const MAX_FISH: usize = 30;
/// Где появляются (от игрока) и где пропадают.
const SPAWN_MIN: f32 = 8.0;
const SPAWN_MAX: f32 = 55.0;
const DESPAWN: f32 = 75.0;
/// Минимальная глубина, где водятся.
const MIN_DEPTH: f32 = 1.8;

#[derive(Component)]
pub struct LiveFish {
    pub species: Species,
    heading: f32,
    speed: f32,
    phase: f32,
    target_y: f32,
    seed: f32,
}

#[derive(Component)]
struct FishModel;

#[derive(Resource)]
pub(super) struct FishAssets {
    pub(super) meshes: HashMap<Species, Handle<Mesh>>,
    pub(super) mat: Handle<StandardMaterial>,
    glow: Handle<StandardMaterial>,
}

pub struct LifePlugin;

impl Plugin for LifePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup)
            .add_systems(Update, (spawn, swim.run_if(crate::sky::ticking)).chain())
            .add_systems(
                Update,
                (
                    (spawn_bottom, crawl.run_if(crate::sky::ticking)).chain().run_if(crate::menu::playing),
                    aim_bottom.in_set(Aiming),
                    take_bottom.after(Aiming).run_if(crate::menu::playing),
                    show_command,
                    summon_living,
                ),
            );
    }
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let meshes = Species::ALL
        .into_iter()
        .map(|s| (s, meshes.add(crate::hands::models::item(Item::Fish(s)))))
        .collect();
    commands.insert_resource(FishAssets {
        meshes,
        mat: materials.add(StandardMaterial {
            perceptual_roughness: 0.4,
            reflectance: 0.4,
            ..default()
        }),
        glow: materials.add(StandardMaterial {
            emissive: LinearRgba::rgb(0.6, 0.6, 0.8),
            perceptual_roughness: 0.3,
            ..default()
        }),
    });
}

/// Модель рыбы вдоль +Y (нос), спина +X: поворачиваем носом вперёд (−Z), спиной вверх.
fn model_rotation() -> Quat {
    Quat::from_mat3(&Mat3::from_cols(Vec3::Y, Vec3::NEG_Z, Vec3::NEG_X))
}

fn depth_at(p: Vec2) -> f32 {
    WATER_Y - terrain::surface_y(p.x, p.y)
}

#[allow(clippy::too_many_arguments)]
fn spawn(
    mut commands: Commands,
    time: Res<Time>,
    assets: Res<FishAssets>,
    sky: Res<crate::sky::SkyState>,
    player: Query<&Transform, With<Player>>,
    fish: Query<(Entity, &Transform), With<LiveFish>>,
    mut rng: Local<Option<Rng>>,
    mut cooldown: Local<f32>,
) {
    let Ok(p) = player.single() else {
        return;
    };
    let rng = rng.get_or_insert_with(|| Rng::new(0xF1_54 ^ terrain::world_seed() as u64));
    // Далеко уплывшие пропадают.
    for (e, tf) in &fish {
        if tf.translation.xz().distance(p.translation.xz()) > DESPAWN {
            commands.entity(e).despawn();
        }
    }
    *cooldown -= time.delta_secs();
    if *cooldown > 0.0 || fish.iter().count() >= MAX_FISH {
        return;
    }
    *cooldown = 0.7;
    // Стайка появляется «иногда»: не каждый раз находится подходящее глубокое место.
    for _ in 0..4 {
        let a = rng.range(0.0, std::f32::consts::TAU);
        let d = rng.range(SPAWN_MIN, SPAWN_MAX);
        let at = p.translation.xz() + Vec2::from_angle(a) * d;
        let depth = depth_at(at);
        if depth < MIN_DEPTH || rng.next() > 0.5 {
            continue;
        }
        let (s, _) = pick(depth, sky.day < 0.3, None, rng.next(), 0.5);
        let n = match s.info().rarity {
            Rarity::Common => rng.range(3.0, 7.0) as usize,
            Rarity::Uncommon => rng.range(2.0, 4.0) as usize,
            _ => 1,
        };
        let heading = rng.range(0.0, std::f32::consts::TAU);
        for _ in 0..n {
            let q = at + Vec2::new(rng.range(-1.5, 1.5), rng.range(-1.5, 1.5));
            let floor = terrain::surface_y(q.x, q.y);
            if WATER_Y - floor < 1.0 {
                continue;
            }
            let y = rng.range(floor + 0.5, WATER_Y - 0.5);
            put_fish(&mut commands, &assets, rng, s, Vec3::new(q.x, y, q.y), heading);
        }
        break;
    }
}

/// Одна живая рыба в точке `at`, курс около `heading`.
fn put_fish(commands: &mut Commands, assets: &FishAssets, rng: &mut Rng, s: Species, at: Vec3, heading: f32) {
    let info = s.info();
    let scale = info.length / (FISH_CELLS * VS) * rng.range(0.8, 1.2);
    commands
        .spawn((
            crate::map::MapMob { hostile: false },
            LiveFish {
                species: s,
                heading: heading + rng.range(-0.3, 0.3),
                speed: rng.range(0.7, 1.4),
                phase: rng.range(0.0, 6.0),
                target_y: at.y,
                seed: rng.range(0.0, 100.0),
            },
            Transform::from_translation(at).with_scale(Vec3::splat(scale)),
            Visibility::Visible,
        ))
        .with_children(|c| {
            c.spawn((
                FishModel,
                Mesh3d(assets.meshes[&s].clone()),
                MeshMaterial3d(if info.glow { assets.glow.clone() } else { assets.mat.clone() }),
                Transform::from_translation(Vec3::Z * FISH_CELLS * VS * 0.5).with_rotation(model_rotation()),
                NotShadowCaster,
            ));
        });
}

/// /summon living <рыба> — живая рыба в паре метров перед глазами (id или русское название).
fn summon_living(
    mut commands: Commands,
    time: Res<Time>,
    mut cmds: MessageReader<crate::chat::ChatCommand>,
    mut chat: ResMut<crate::chat::ChatState>,
    assets: Res<FishAssets>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
) {
    let now = time.elapsed_secs();
    for crate::chat::ChatCommand(c) in cmds.read() {
        let mut w = c.split_whitespace();
        if w.next() != Some("summon") || w.next() != Some("living") {
            continue;
        }
        let name = w.collect::<Vec<_>>().join(" ").to_lowercase();
        // Улитки, хомячки, пчёлы, птицы, Кевин — у своих модулей (`critters::SUMMON_NAMES`).
        if name.split_whitespace().next().is_some_and(|n| crate::critters::SUMMON_NAMES.contains(&n) || n == "bees") {
            continue;
        }
        if crate::seacave::ram::is_ram(name.trim_end_matches(" pass")) {
            continue;
        }
        let Some(s) = Species::ALL.into_iter().find(|s| s.info().id == name || s.info().name.to_lowercase() == name) else {
            chat.reply(format!("Нет такого существа: {name}. Есть: {}, ram и рыбы (Tab — подсказка). Пример: /summon living hamster 3", crate::critters::SUMMON_NAMES.join(", ")), now);
            continue;
        };
        let Ok(cam) = camera.single() else { continue };
        let f = cam.forward().as_vec3();
        let mut rng = Rng::new((now * 1000.0) as u64);
        put_fish(&mut commands, &assets, &mut rng, s, cam.translation() + f * 2.0, f.x.atan2(f.z));
        chat.reply(format!("Призвана рыба: {}", s.info().name), now);
    }
}

#[allow(clippy::type_complexity)]
/// Плавание: курс плавно гуляет, перед мелью рыба разворачивается, от игрока уплывает быстрее.
fn swim(
    time: Res<Time>,
    player: Query<&Transform, (With<Player>, Without<LiveFish>)>,
    mut fish: Query<(&mut LiveFish, &mut Transform, &Children)>,
    mut models: Query<&mut Transform, (With<FishModel>, Without<LiveFish>, Without<Player>)>,
) {
    let Ok(p) = player.single() else {
        return;
    };
    let dt = time.delta_secs().min(0.05);
    let t = time.elapsed_secs();
    for (mut f, mut tf, children) in &mut fish {
        let mut speed = f.speed;
        let pos = tf.translation;
        // Испугалась игрока: курс от него, быстрее.
        let away = pos - p.translation;
        if away.length() < 4.0 && p.translation.y < WATER_Y + 0.5 {
            let want = (-away.x).atan2(-away.z);
            f.heading = turn_to(f.heading, want, 4.0 * dt);
            speed *= 2.8;
        } else {
            // Блуждание: плавный шум по времени.
            let wander = (t * 0.37 + f.seed).sin() + (t * 0.71 + f.seed * 1.3).sin() * 0.5;
            f.heading += wander * 0.5 * dt;
        }
        let dir = Vec3::new(-f.heading.sin(), 0.0, -f.heading.cos());
        // Впереди мель — поворачиваем.
        let ahead = pos.xz() + dir.xz() * 2.5;
        if depth_at(ahead) < 1.2 {
            f.heading += 2.5 * dt;
            speed *= 0.6;
        }
        f.phase += dt * (5.0 + speed * 5.0);
        let floor = terrain::surface_y(pos.x, pos.z);
        if (t * 0.2 + f.seed).sin() > 0.98 {
            f.target_y = floor + 0.4 + (WATER_Y - 0.4 - floor - 0.4).max(0.0) * (0.5 + 0.5 * (f.seed + t).sin());
        }
        let ty = f.target_y.clamp(floor + 0.3, WATER_Y - 0.3);
        let mut next = pos + dir * speed * dt;
        next.y += (ty - pos.y) * (1.0 - (-1.5 * dt).exp());
        next.y = next.y.clamp(floor + 0.2, WATER_Y - 0.25);
        tf.translation = next;
        tf.rotation = Quat::from_rotation_y(f.heading);
        // Хвост виляет: модель покачивается вокруг вертикали.
        let wiggle = (f.phase).sin() * 0.22;
        for c in children.iter() {
            if let Ok(mut m) = models.get_mut(c) {
                m.rotation = Quat::from_rotation_y(wiggle) * model_rotation();
            }
        }
    }
}

// ---------- Донные животные ----------

const MAX_BOTTOM: usize = 16;
const BOTTOM_MIN: f32 = 10.0;
const BOTTOM_MAX: f32 = 40.0;
const BOTTOM_AWAY: f32 = 55.0;
/// Пауза между появлениями, с.
const BOTTOM_EVERY: f32 = 4.0;
/// Дальше этого ползающие замирают.
const CRAWL_DIST: f32 = 30.0;

/// Ёж, звезда, краб… сидит или ползает по дну, берётся на E.
#[derive(Component)]
struct Bottom {
    species: Species,
    heading: f32,
    seed: f32,
    mass: f32,
}

/// Точка на дне и поворот: низ по уклону, перёд по курсу.
fn floor_pose(p: Vec2, heading: f32) -> (Vec3, Quat) {
    let h = |x: f32, z: f32| terrain::surface_y(x, z);
    let e = 0.25;
    let n = Vec3::new(h(p.x - e, p.y) - h(p.x + e, p.y), 2.0 * e, h(p.x, p.y - e) - h(p.x, p.y + e)).normalize_or(Vec3::Y);
    (Vec3::new(p.x, h(p.x, p.y), p.y), Quat::from_rotation_arc(Vec3::Y, n) * Quat::from_rotation_y(heading))
}

fn put_bottom(commands: &mut Commands, assets: &FishAssets, rng: &mut Rng, s: Species, p: Vec2) {
    let heading = rng.range(0.0, std::f32::consts::TAU);
    let (at, rot) = floor_pose(p, heading);
    let info = s.info();
    let (lo, hi) = info.mass;
    let big = rng.next().powi(2);
    let scale = info.length / (FISH_CELLS * VS) * (0.85 + 0.35 * big);
    commands
        .spawn((
            crate::map::MapMob { hostile: false },
            Bottom { species: s, heading, seed: rng.range(0.0, 100.0), mass: ((lo + (hi - lo) * big) * 100.0).round().max(1.0) / 100.0 },
            Transform::from_translation(at).with_rotation(rot).with_scale(Vec3::splat(scale)),
            Visibility::Visible,
        ))
        .with_children(|c| {
            c.spawn((
                Mesh3d(assets.meshes[&s].clone()),
                MeshMaterial3d(assets.mat.clone()),
                Transform::from_translation(Vec3::Z * FISH_CELLS * VS * 0.5).with_rotation(model_rotation()),
                NotShadowCaster,
            ));
        });
}

#[allow(clippy::too_many_arguments)]
fn spawn_bottom(
    mut commands: Commands,
    time: Res<Time>,
    assets: Res<FishAssets>,
    sky: Res<crate::sky::SkyState>,
    player: Query<&Transform, With<Player>>,
    live: Query<(Entity, &Transform), With<Bottom>>,
    mut rng: Local<Option<Rng>>,
    mut wait: Local<f32>,
) {
    let Ok(p) = player.single() else {
        return;
    };
    let mut count = 0;
    for (e, tf) in &live {
        if tf.translation.xz().distance(p.translation.xz()) > BOTTOM_AWAY {
            commands.entity(e).despawn();
        } else {
            count += 1;
        }
    }
    *wait -= time.delta_secs();
    if *wait > 0.0 || count >= MAX_BOTTOM {
        return;
    }
    // В новом месте дно заселяется быстро, дальше — по одному.
    *wait = if count < MAX_BOTTOM / 2 { 0.3 } else { BOTTOM_EVERY };
    let rng = rng.get_or_insert_with(|| Rng::new(0xB0_77 ^ terrain::world_seed() as u64));
    for _ in 0..6 {
        let at = p.translation.xz() + Vec2::from_angle(rng.range(0.0, std::f32::consts::TAU)) * rng.range(BOTTOM_MIN, BOTTOM_MAX);
        let depth = depth_at(at);
        if depth < 0.4 {
            continue;
        }
        if let Some(s) = pick_bottom(depth, sky.day < 0.3, rng.next()) {
            put_bottom(&mut commands, &assets, rng, s, at);
            break;
        }
    }
}

/// Крабы и раки ползают: курс гуляет, на мель не выходят, часто останавливаются.
fn crawl(time: Res<Time>, player: Query<&Transform, (With<Player>, Without<Bottom>)>, mut q: Query<(&mut Bottom, &mut Transform)>) {
    let Ok(p) = player.single() else {
        return;
    };
    let dt = time.delta_secs().min(0.05);
    let t = time.elapsed_secs();
    for (mut b, mut tf) in &mut q {
        let Some((speed, sideways)) = b.species.crawl() else {
            continue;
        };
        if tf.translation.distance(p.translation) > CRAWL_DIST || (t * 0.5 + b.seed).sin() < -0.1 {
            continue;
        }
        b.heading += (t * 0.4 + b.seed * 1.7).sin() * 0.6 * dt;
        let a = if sideways { b.heading + std::f32::consts::FRAC_PI_2 } else { b.heading };
        let next = tf.translation.xz() + Vec2::new(-a.sin(), -a.cos()) * speed * dt;
        if depth_at(next) < b.species.info().depth.max(0.35) * 0.8 {
            b.heading += 2.5 * dt;
            continue;
        }
        let (at, rot) = floor_pose(next, b.heading);
        tf.translation = at;
        tf.rotation = rot;
    }
}

fn aim_bottom(camera: Query<&GlobalTransform, With<PlayerCamera>>, q: Query<(Entity, &Bottom, &Transform)>, mut interact: ResMut<Interact>) {
    let Ok(cam) = camera.single() else {
        return;
    };
    for (e, b, tf) in &q {
        let r = (b.species.info().length * 0.5).max(0.18);
        if let Some(d) = ray_hit(cam, tf.translation + Vec3::Y * r * 0.5, r) {
            interact.offer_item(e, d, Item::Fish(b.species), 1, tf.translation);
            if interact.target == Some(e) {
                interact.note = Some(format!("{:.2} кг", b.mass));
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn take_bottom(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    interact: Res<Interact>,
    chat: Res<crate::chat::ChatState>,
    inv: Res<Inventory>,
    q: Query<(&Bottom, &Transform)>,
    mut f: ResMut<Fishing>,
    mut gain: MessageWriter<Gain>,
    mut notice: ResMut<Notice>,
) {
    if chat.open || !keys.just_pressed(KeyCode::KeyE) {
        return;
    }
    let Some((e, (b, tf))) = interact.target.and_then(|e| q.get(e).ok().map(|x| (e, x))) else {
        return;
    };
    let item = Item::Fish(b.species);
    if inv.room_left(item, 1) > 0 {
        notice.0 = Some("Нет места в рюкзаке".into());
        return;
    }
    let best = f.log.entry(b.species).or_insert(0.0);
    *best = best.max(b.mass);
    f.recheck();
    gain.write(Gain { item, count: 1, at: tf.translation, wear: 0, mods: None });
    commands.entity(e).despawn();
}

/// `/seabed` — все донные животные рядами на дне перед игроком (посмотреть, как выглядят).
fn show_command(
    mut commands: Commands,
    mut cmds: MessageReader<crate::chat::ChatCommand>,
    assets: Res<FishAssets>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
) {
    for crate::chat::ChatCommand(c) in cmds.read() {
        let (Some(_), Ok(cam)) = (c.strip_prefix("seabed"), camera.single()) else {
            continue;
        };
        let f = cam.forward().as_vec3().xz().normalize_or(Vec2::NEG_Y);
        let side = Vec2::new(-f.y, f.x);
        let mut rng = Rng::new(7);
        for (i, s) in Species::ALL.into_iter().filter(|s| s.animal()).enumerate() {
            let at = cam.translation().xz() + f * (1.6 + (i / 6) as f32 * 0.8) + side * ((i % 6) as f32 - 2.5) * 0.6;
            put_bottom(&mut commands, &assets, &mut rng, s, at);
        }
    }
}

fn turn_to(from: f32, to: f32, max: f32) -> f32 {
    let d = (to - from + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
    from + d.clamp(-max, max)
}

#[cfg(test)]
mod survey {
    use super::*;

    /// Сколько на карте воды глубже 1, 1,8 и 3 м (для настройки появления рыб).
    #[test]
    #[ignore]
    fn depth_stats() {
        let (mut n, mut d1, mut d18, mut d3, mut max) = (0, 0, 0, 0, 0.0f32);
        for z in (-250..250).step_by(4) {
            for x in (-250..250).step_by(4) {
                let d = depth_at(Vec2::new(x as f32, z as f32));
                n += 1;
                if d > 1.0 { d1 += 1; }
                if d > 1.8 { d18 += 1; }
                if d > 3.0 { d3 += 1; }
                max = max.max(d);
            }
        }
        eprintln!("точек {n}: >1м {d1}, >1.8м {d18}, >3м {d3}, макс {max:.1}");
    }
}
