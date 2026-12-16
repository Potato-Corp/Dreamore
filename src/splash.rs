//! Всплески и круги на воде (переделано 2026-12-15 по образцу рыбы у поплавка: мелкие капли и круги,
//! без столба из кубиков). Всплеск — корона гладких капель, следом струйка из середины, водяная
//! пыль и несколько кругов друг за другом; сила — от скорости прыжка или веса предмета.
//! Круги на воде рисует шейдер воды (`WaterRipples`), поэтому они не вылезают на берег.

use crate::player::Player;
use crate::sky::SkyState;
use crate::water::{WATER_LAYER, WATER_Y, WaterRipples};
use bevy::camera::visibility::RenderLayers;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;

/// С какой скорости падения появляется всплеск.
const SPLASH_MIN_SPEED: f32 = 4.0;
const RIPPLE_EVERY: f32 = 0.35;
const DROP_GRAVITY: f32 = 12.0;

/// Сила всплеска предмета по весу (`tier`): пушинка … наковальня. Игрок — около 1.
const ITEM_POWER: [f32; 6] = [0.06, 0.16, 0.34, 0.75, 1.2, 1.8];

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

/// Капля: ждёт `wait`, летит дугой и гаснет в воде.
#[derive(Component)]
struct Drop {
    velocity: Vec3,
    wait: f32,
    size: f32,
}

/// Круг, который разойдётся позже: (где, сила, через сколько).
#[derive(Resource, Default)]
struct LateRings(Vec<(Vec2, f32, f32)>);

/// Запросы всплеска со стороны (например, из режима снимков): (точка, сила).
#[derive(Resource, Default)]
pub struct SplashRequests(pub Vec<(Vec3, f32)>, /* всплески предметов */ pub Vec<(Vec3, u8)>);

#[derive(Resource)]
struct SplashAssets {
    drop: Handle<Mesh>,
    white: Handle<StandardMaterial>,
    blue: Handle<StandardMaterial>,
    /// Освещённость, с которой сейчас покрашены капли.
    light: f32,
}

pub struct SplashPlugin;

impl Plugin for SplashPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SplashRequests>()
            .init_resource::<LateRings>()
            .add_systems(Startup, setup)
            .add_systems(Update, (detect, animate_drops, late_rings));
    }
}

/// Случайное 0..1: номер капли и зерно всплеска.
fn rnd(i: usize, seed: f32) -> f32 {
    ((i as f32 * 12.9898 + seed * 78.233).sin() * 43_758.547).rem_euclid(1.0)
}

/// Капли всплеска силы `power`: (скорость, задержка, размер, белая ли).
fn drops(power: f32, seed: f32) -> Vec<(Vec3, f32, f32, bool)> {
    let k = power.sqrt();
    let mut out = Vec::new();
    // Корона: наклонное кольцо капель, часть летит выше и дальше.
    let n = (5.0 + 26.0 * k) as usize;
    for i in 0..n {
        let a = (i as f32 + rnd(i, seed)) / n as f32 * std::f32::consts::TAU;
        let r = rnd(i, seed + 1.7);
        let side = (0.7 + 1.1 * r) * (0.35 + 0.75 * k);
        let up = (1.3 + 2.3 * k) * (0.55 + 0.6 * rnd(i, seed + 3.1));
        out.push((Vec3::new(a.cos() * side, up, a.sin() * side), 0.0, (0.018 + 0.026 * k) * (0.55 + 0.8 * r), i % 3 != 0));
    }
    // Струйка: вода смыкается и выстреливает вверх из середины. Нижние капли крупнее.
    let n = (9.0 * power) as usize;
    for i in 0..n {
        let f = i as f32 / n.max(1) as f32;
        let lean = Vec3::new(rnd(i, seed + 5.0) - 0.5, 0.0, rnd(i, seed + 6.0) - 0.5) * 0.35;
        out.push((lean + Vec3::Y * (1.6 + 3.3 * k * f), 0.13 + 0.05 * k, (0.085 - 0.05 * f) * k.min(1.2), i % 2 == 0));
    }
    // Водяная пыль.
    for i in 0..(22.0 * power) as usize {
        let a = rnd(i, seed + 8.0) * std::f32::consts::TAU;
        let side = 2.2 * k * rnd(i, seed + 9.0);
        out.push((Vec3::new(a.cos() * side, (1.0 + 3.2 * k) * rnd(i, seed + 10.0), a.sin() * side), 0.0, 0.016, true));
    }
    out
}

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let drop = Sphere::new(1.0).mesh().ico(1).unwrap_or_else(|_| Cuboid::new(1.0, 1.0, 1.0).into());
    let mut mat = || materials.add(StandardMaterial { unlit: true, ..default() });
    let (white, blue) = (mat(), mat());
    commands.insert_resource(SplashAssets { drop: meshes.add(drop), white, blue, light: -1.0 });
}

fn burst(commands: &mut Commands, assets: &SplashAssets, ripples: &mut WaterRipples, late: &mut LateRings, at: Vec3, power: f32) {
    for (velocity, wait, size, white) in drops(power, at.x * 3.1 + at.z * 1.7) {
        commands.spawn((
            Drop { velocity, wait, size },
            Mesh3d(assets.drop.clone()),
            MeshMaterial3d(if white { assets.white.clone() } else { assets.blue.clone() }),
            Transform::from_translation(at + Vec3::new(velocity.x, 0.0, velocity.z) * 0.08).with_scale(Vec3::ZERO),
            NotShadowCaster,
            RenderLayers::layer(WATER_LAYER),
        ));
    }
    // Круги один за другим, как от рыбы; каждый слабее.
    let ring = 0.3 + 1.1 * power;
    ripples.add(at.xz(), ring);
    late.0.push((at.xz(), ring * 0.6, 0.22));
    if power > 0.1 {
        late.0.push((at.xz(), ring * 0.4, 0.5));
    }
}

fn late_rings(time: Res<Time>, mut late: ResMut<LateRings>, mut ripples: ResMut<WaterRipples>) {
    if late.0.is_empty() {
        return;
    }
    let dt = time.delta_secs();
    late.0.retain_mut(|(at, strength, wait)| {
        *wait -= dt;
        if *wait <= 0.0 {
            ripples.add(*at, *strength);
        }
        *wait > 0.0
    });
}

/// Следит за ногами игрока: пересекли поверхность на скорости — всплеск,
/// идёт по воде — круги.
#[allow(clippy::too_many_arguments)]
fn detect(
    mut commands: Commands,
    time: Res<Time>,
    sky: Res<SkyState>,
    mut assets: ResMut<SplashAssets>,
    mut late: ResMut<LateRings>,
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
    todo.extend(std::mem::take(&mut requests.1).into_iter().map(|(at, t)| (at, ITEM_POWER[(t as usize).min(ITEM_POWER.len() - 1)])));
    // Ночью капли темнее: материал без освещения. Красим, только когда есть что рисовать.
    if !todo.is_empty() && (assets.light - light).abs() > 0.02 {
        assets.light = light;
        for (h, c) in [(&assets.white, [0.93, 0.98, 1.0]), (&assets.blue, [0.55, 0.82, 0.97])] {
            if let Some(mut m) = materials.get_mut(h) {
                m.base_color = Color::srgb(c[0] * light, c[1] * light, c[2] * light);
            }
        }
    }
    for (at, power) in todo {
        burst(&mut commands, &assets, &mut ripples, &mut late, at, power);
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

fn animate_drops(mut commands: Commands, time: Res<Time>, mut drops: Query<(Entity, &mut Drop, &mut Transform)>) {
    let dt = time.delta_secs();
    for (e, mut d, mut tf) in &mut drops {
        if d.wait > 0.0 {
            d.wait -= dt;
            continue;
        }
        d.velocity.y -= DROP_GRAVITY * dt;
        tf.translation += d.velocity * dt;
        // Капля вытянута по ходу полёта.
        let v = d.velocity.length();
        tf.rotation = Quat::from_rotation_arc(Vec3::Y, d.velocity.normalize_or(Vec3::Y));
        tf.scale = Vec3::new(1.0, 1.0 + (v * 0.22).min(1.1), 1.0) * d.size;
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
    fn heavier_means_bigger_splash() {
        assert_eq!(tier(Item::Fiber.mass()), 0);
        assert_eq!(tier(Item::Workbench.mass()), 3);
        assert_eq!(tier(Item::Furnace.mass()), 4);
        assert_eq!(tier(Item::Anvil.mass()), 5);
        let top = |p: f32| drops(p, 1.0).iter().map(|d| d.0.y).fold(0.0, f32::max);
        for w in ITEM_POWER.windows(2) {
            assert!(drops(w[0], 1.0).len() < drops(w[1], 1.0).len() && top(w[0]) < top(w[1]));
        }
        // Не слишком много сущностей даже у наковальни.
        assert!(drops(ITEM_POWER[5], 1.0).len() < 110);
    }
}
