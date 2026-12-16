//! Янтарная вода (Prerelease, этап D): брызги из-под ног, когда идёшь по речке или пруду,
//! и рыбы, которые плавают в прудах рядом с игроком. Круги на воде и всплеск при прыжке —
//! шейдер воды и `splash.rs`, как у моря (правки 2026-12-12c, этап D: пластиковые кольца
//! лежали поверх воды и не были похожи на волны).

use crate::player::Player;
use crate::structures::geo::Geo;
use crate::world::brooks;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;

/// Рыбы ставятся в прудах ближе этого и убираются дальше `FISH_FAR`, м.
const FISH_NEAR: f32 = 60.0;
const FISH_FAR: f32 = 80.0;
const DROP_LIFE: f32 = 0.6;

#[derive(Resource)]
struct FxAssets {
    drop: Handle<Mesh>,
    fish: [Handle<Mesh>; 2],
    drop_mat: Handle<StandardMaterial>,
    fish_mat: Handle<StandardMaterial>,
}

#[derive(Component)]
struct Drop {
    vel: Vec3,
    age: f32,
    floor: f32,
}

/// Рыба пруда: номер пруда, круг (центр, радиус, глубина), фаза и скорость.
#[derive(Component)]
struct PondFish {
    pond: usize,
    centre: Vec2,
    radius: f32,
    y: f32,
    level: f32,
    phase: f32,
    speed: f32,
}

/// Пруды, где сейчас плавают рыбы.
#[derive(Resource, Default)]
struct Stocked(Vec<usize>);

/// Рыба: гладкое тело-капля, хвост и спинной плавник. Нос на −Z.
fn fish_geo(body: [f32; 3], fin: [f32; 3]) -> Geo {
    let mut g = Geo::default();
    g.blob(Vec3::ZERO, Vec3::new(0.07, 0.09, 0.22), body, 0.0, 1);
    g.tube(Vec3::new(0.0, 0.0, 0.17), Vec3::new(0.0, 0.0, 0.33), 0.05, 0.11, 6, fin, Some(fin));
    g.tube(Vec3::new(0.0, 0.07, -0.05), Vec3::new(0.0, 0.12, 0.08), 0.03, 0.01, 5, fin, None);
    g
}

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>) {
    commands.insert_resource(FxAssets {
        drop: meshes.add(Sphere::new(1.0).mesh().ico(1).unwrap_or_else(|_| Sphere::new(1.0).mesh().uv(8, 6))),
        fish: [
            meshes.add(fish_geo([0.62, 0.14, 0.05], [0.40, 0.08, 0.04]).build()),
            meshes.add(fish_geo([0.97, 0.95, 0.88], [0.90, 0.40, 0.12]).build()),
        ],
        drop_mat: mats.add(StandardMaterial { base_color: Color::srgba(0.55, 0.92, 0.88, 0.85), alpha_mode: AlphaMode::Blend, unlit: true, ..default() }),
        fish_mat: mats.add(StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.4, ..default() }),
    });
}

/// Шаги по янтарной воде: из-под ног брызги и расходятся круги.
fn wade(
    mut commands: Commands,
    time: Res<Time>,
    assets: Res<FxAssets>,
    player: Query<(&Player, &Transform)>,
    mut acc: Local<f32>,
    mut seed: Local<u32>,
) {
    let Ok((p, tf)) = player.single() else { return };
    let feet = tf.translation;
    let Some(level) = brooks::level_at(feet.x, feet.z) else { return };
    let deep = level - feet.y;
    let speed = p.velocity.xz().length();
    if !(0.02..1.3).contains(&deep) || speed < 0.8 {
        *acc = 0.0;
        return;
    }
    // Чем быстрее идёшь, тем чаще шаг.
    *acc += time.delta_secs() * speed * 0.7;
    if *acc < 1.0 {
        return;
    }
    *acc = 0.0;
    let mut rnd = || {
        *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (*seed >> 8) as f32 / (1u32 << 24) as f32
    };
    let at = feet.with_y(level + 0.02);
    crate::sound::play_every(crate::sound::SfxId::SplashSmall, 0.8);
    let fwd = p.velocity.with_y(0.0).normalize_or_zero();
    for _ in 0..7 {
        let side = Vec3::new(rnd() - 0.5, 0.0, rnd() - 0.5);
        let vel = fwd * (0.6 + rnd() * 0.8) + side * 1.4 + Vec3::Y * (1.2 + rnd() * 1.3);
        commands.spawn((
            Drop { vel, age: 0.0, floor: level },
            Mesh3d(assets.drop.clone()),
            MeshMaterial3d(assets.drop_mat.clone()),
            Transform::from_translation(at + side * 0.2).with_scale(Vec3::splat(0.025 + rnd() * 0.015)),
            NotShadowCaster,
        ));
    }
}

fn animate_fx(mut commands: Commands, time: Res<Time>, mut drops: Query<(Entity, &mut Drop, &mut Transform)>) {
    let dt = time.delta_secs().min(1.0 / 30.0);
    for (e, mut d, mut tf) in &mut drops {
        d.age += dt;
        d.vel.y -= 9.8 * dt;
        tf.translation += d.vel * dt;
        if d.age >= DROP_LIFE || (d.vel.y < 0.0 && tf.translation.y < d.floor) {
            commands.entity(e).despawn();
        }
    }
}

/// Рыбы в прудах рядом с игроком: 3–5 на пруд, плавают кругами под водой.
fn stock(mut commands: Commands, assets: Res<FxAssets>, player: Query<&Transform, With<Player>>, fish: Query<(Entity, &PondFish)>, mut stocked: ResMut<Stocked>) {
    let Ok(tf) = player.single() else { return };
    let me = tf.translation.xz();
    let ponds = brooks::pond_list();
    // Далёкие пруды — без рыб.
    let far: Vec<usize> = stocked.0.iter().copied().filter(|i| ponds.get(*i).is_none_or(|p| p.0.distance(me) > FISH_FAR)).collect();
    if !far.is_empty() {
        for (e, f) in &fish {
            if far.contains(&f.pond) {
                commands.entity(e).despawn();
            }
        }
        stocked.0.retain(|i| !far.contains(i));
    }
    for (i, (c, r, level, depth)) in ponds.iter().enumerate() {
        if stocked.0.contains(&i) || c.distance(me) > FISH_NEAR || *depth < 0.5 {
            continue;
        }
        stocked.0.push(i);
        let n = 3 + (i * 7 + 3) % 3;
        for k in 0..n {
            let h = ((i * 31 + k * 17) % 100) as f32 / 100.0;
            commands.spawn((
                PondFish { pond: i, centre: *c, radius: (r * (0.25 + 0.35 * h)).max(0.8), y: level - (0.38 + 0.25 * h).min(depth - 0.2), level: *level, phase: h * std::f32::consts::TAU + k as f32, speed: 0.35 + 0.3 * h },
                Mesh3d(assets.fish[k % 2].clone()),
                MeshMaterial3d(assets.fish_mat.clone()),
                Transform::from_translation(c.extend(*level).xzy()).with_scale(Vec3::splat(1.4)),
                NotShadowCaster,
            ));
        }
    }
}

fn swim(time: Res<Time>, mut q: Query<(&PondFish, &mut Transform)>) {
    let t = time.elapsed_secs();
    for (f, mut tf) in &mut q {
        // По кругу, радиус «дышит» — путь не идеальный круг; хвост виляет поворотом.
        let a = f.phase + t * f.speed / f.radius;
        let r = f.radius * (1.0 + 0.18 * (t * 0.3 + f.phase).sin());
        let at = f.centre + Vec2::new(a.cos(), a.sin()) * r;
        let dir = Vec2::new(-a.sin(), a.cos());
        // Над мелким дном рыба поднимается, но спина всегда под водой.
        let bed = crate::world::terrain::surface_y(at.x, at.y) + 0.16;
        let y = (f.y + 0.04 * (t * 1.1 + f.phase).sin()).max(bed).min(f.level - 0.28);
        tf.translation = Vec3::new(at.x, y, at.y);
        let yaw = (-dir.x).atan2(-dir.y);
        tf.rotation = Quat::from_rotation_y(yaw + 0.18 * (t * 7.0 + f.phase).sin());
    }
}

pub fn plugin(app: &mut App) {
    app.init_resource::<Stocked>().add_systems(Startup, setup).add_systems(Update, (wade, animate_fx, stock, swim).run_if(resource_exists::<FxAssets>));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn models_build() {
        assert!(!fish_geo([1.0; 3], [0.5; 3]).is_empty());
    }
}
