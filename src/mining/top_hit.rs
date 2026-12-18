//! Вспышка удара у трёх верхних материалов (просьба 2026-12-17): танзанит, бенитоит, пейнит.
//! Попал — на поверхности на миг раскрывается светящаяся звезда, от неё веером летят осколки того же
//! цвета, место озаряет короткий свет. По воздуху ничего нет. Светится через bloom, кубиков и шаров нет.

use super::debris::Rng;
use crate::inventory::mods::{BLADE, Material};
use crate::viewmodel::ToolImpact;
use bevy::asset::RenderAssetUsages;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use std::f32::consts::TAU;

/// Вид вспышки: цвет осколков, цвет сердцевины, лучей в звезде, осколков, размер звезды, м.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Look {
    color: [f32; 3],
    core: [f32; 3],
    rays: usize,
    shards: usize,
    size: f32,
}

pub fn look(m: Material) -> Option<Look> {
    Some(match m {
        Material::Tanzanite => Look { color: [1.7, 0.5, 4.2], core: [3.2, 2.0, 5.0], rays: 4, shards: 9, size: 0.26 },
        Material::Benitoite => Look { color: [0.3, 1.5, 5.0], core: [1.8, 3.8, 5.5], rays: 3, shards: 12, size: 0.30 },
        Material::Painite => Look { color: [5.0, 0.9, 0.12], core: [6.0, 3.0, 0.8], rays: 6, shards: 16, size: 0.36 },
        _ => return None,
    })
}

/// Звезда живёт столько секунд, свет — тоже.
const STAR_SECS: f32 = 0.20;

#[derive(Component)]
pub struct Star {
    age: f32,
    size: f32,
}

#[derive(Component)]
pub struct Shard {
    vel: Vec3,
    spin: Vec3,
    age: f32,
    life: f32,
    size: f32,
}

#[derive(Component)]
pub struct Flash {
    age: f32,
    power: f32,
}

/// Готовится при запуске: у только что созданного материала первые кадры белые, а вся вспышка — 0,2 с.
#[derive(Resource)]
pub struct FlashAssets {
    shard: Handle<Mesh>,
    /// Искры компоста.
    green: Handle<StandardMaterial>,
    /// Уровень лезвия, звезда, материал осколков и сердцевины.
    kinds: Vec<(u8, Handle<Mesh>, Handle<StandardMaterial>, Handle<StandardMaterial>)>,
}

pub fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>) {
    let mut glow = |c: [f32; 3]| mats.add(StandardMaterial { base_color: Color::linear_rgb(c[0], c[1], c[2]), unlit: true, double_sided: true, cull_mode: None, ..default() });
    let kinds = Material::BLADES.into_iter().filter_map(|m| look(m).map(|l| (m.level(), meshes.add(star_mesh(l.rays)), glow(l.color), glow(l.core)))).collect();
    let green = glow([0.5, 2.6, 0.35]);
    commands.insert_resource(FlashAssets { shard: meshes.add(shard_mesh()), green, kinds });
}

/// Крошки у камеры, слишком мелкие, чтобы их увидеть: видеокарта готовит шейдеры осколков, искр и комьев
/// при входе в мир. Без этого первый удар после запуска давал белые куски.
pub fn warm(mut commands: Commands, cams: Query<Entity, Added<crate::player::PlayerCamera>>, assets: Res<FlashAssets>, mut mats: ResMut<Assets<StandardMaterial>>) {
    let Some(flash) = assets.kinds.first().map(|k| k.2.clone()) else { return };
    for cam in &cams {
        let clod = mats.add(StandardMaterial { perceptual_roughness: 0.9, reflectance: 0.05, ..default() });
        let spark = mats.add(StandardMaterial { unlit: true, alpha_mode: AlphaMode::Blend, ..default() });
        commands.entity(cam).with_children(|c| {
            for m in [flash.clone(), clod, spark] {
                c.spawn((
                    Mesh3d(assets.shard.clone()),
                    MeshMaterial3d(m),
                    Transform::from_xyz(0.0, 0.0, -1.0).with_scale(Vec3::splat(1e-5)),
                    bevy::camera::visibility::NoFrustumCulling,
                    NotShadowCaster,
                ));
            }
        });
    }
}

fn solid(pos: Vec<Vec3>, idx: Vec<u32>) -> Mesh {
    let n = pos.len();
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; n])
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0, 0.0]; n])
        .with_inserted_indices(Indices::U32(idx))
}

/// Вытянутый осколок вдоль Z.
fn shard_mesh() -> Mesh {
    let p = vec![Vec3::Z, Vec3::NEG_Z * 0.6, Vec3::X * 0.28, Vec3::Y * 0.28, Vec3::NEG_X * 0.28, Vec3::NEG_Y * 0.28];
    let mut i = Vec::new();
    for k in 0..4u32 {
        let (a, b) = (2 + k, 2 + (k + 1) % 4);
        i.extend([0, a, b, 1, b, a]);
    }
    solid(p, i)
}

/// Острая звезда в плоскости XY: длинные лучи через один с короткими.
fn star_mesh(rays: usize) -> Mesh {
    let n = rays * 4;
    let mut p = vec![Vec3::ZERO];
    for k in 0..n {
        let r = match k % 4 {
            0 => 1.0,
            2 => 0.5,
            _ => 0.16,
        };
        let a = k as f32 / n as f32 * TAU;
        p.push(Vec3::new(a.cos() * r, a.sin() * r, 0.0));
    }
    solid(p, (0..n as u32).flat_map(|k| [0, 1 + k, 1 + (k + 1) % n as u32]).collect())
}

pub fn on_impact(
    mut commands: Commands,
    mut impacts: MessageReader<ToolImpact>,
    inv: Res<crate::inventory::Inventory>,
    cam: Query<&GlobalTransform, With<crate::player::PlayerCamera>>,
    assets: Res<FlashAssets>,
    time: Res<Time>,
) {
    for ev in impacts.read() {
        let Some(st) = inv.held_stack().filter(|s| s.item.upgradable()) else { continue };
        let level = st.mods.parts[BLADE];
        let (Some(look), Ok(cam)) = (look(Material::of(level)), cam.single()) else { continue };
        let (eye, dir) = (cam.translation(), cam.forward().as_vec3());
        // Блок постройки ближе цели: бьём по нему.
        let wall = crate::building::grid::ray(eye, dir, super::REACH).map(|h| eye + dir * h.t);
        let hit = match (wall, ev.hit_point) {
            (Some(w), Some(q)) if w.distance(eye) > q.distance(eye) => Some((q, ev.normal.unwrap_or(-dir))),
            (Some(w), _) => Some((w, -dir)),
            (None, q) => q.map(|q| (q, ev.normal.unwrap_or(-dir))),
        };
        let Some((at, n)) = hit else { continue };
        let shard = assets.shard.clone();
        let Some((_, star, color, core)) = assets.kinds.iter().find(|k| k.0 == level).cloned() else { continue };
        // Звезда смотрит на игрока и чуть приподнята к нему: в камень и землю не тонет.
        let face = (eye - at).normalize_or(-dir);
        let at = at + face * 0.06;
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15 ^ (time.elapsed_secs_f64() * 1000.0) as u64 ^ ((at.x * 97.0) as i64 as u64));
        let turn = Transform::from_translation(at).looking_to(-face, Vec3::Y).rotation * Quat::from_rotation_z(rng.next() * TAU);
        for (mat, k, lift) in [(color.clone(), 1.0, 0.0), (core, 0.5, 0.012)] {
            commands.spawn((
                Star { age: 0.0, size: look.size * k },
                Mesh3d(star.clone()),
                MeshMaterial3d(mat),
                Transform::from_translation(at + face * lift).with_rotation(turn).with_scale(Vec3::splat(0.01)),
                NotShadowCaster,
            ));
        }
        let c = look.color.map(|v| v / 5.0);
        let power = 28_000.0 * look.size / 0.36;
        commands.spawn((
            Flash { age: 0.0, power },
            PointLight { color: Color::linear_rgb(c[0], c[1], c[2]), intensity: power, range: 5.0, shadow_maps_enabled: false, ..default() },
            Transform::from_translation(at + face * 0.25),
        ));
        for _ in 0..look.shards {
            let d = (n.normalize_or(face) * 0.7 + face * 0.3 + Vec3::new(rng.sym(), rng.range(-0.3, 1.0), rng.sym())).normalize_or(face);
            let size = rng.range(0.025, 0.055);
            commands.spawn((
                Shard { vel: d * rng.range(2.2, 5.0), spin: Vec3::new(rng.sym(), rng.sym(), rng.sym()) * 9.0, age: 0.0, life: rng.range(0.30, 0.60), size },
                Mesh3d(shard.clone()),
                MeshMaterial3d(color.clone()),
                Transform::from_translation(at).looking_to(d, Vec3::Y).with_scale(Vec3::splat(size)),
                NotShadowCaster,
            ));
        }
    }
}

/// Компост сработал: зелёные искры поднимаются от земли в точке.
#[derive(Message, Clone, Copy)]
pub struct Sparkle(pub Vec3);

pub fn sparkle(mut commands: Commands, mut msgs: MessageReader<Sparkle>, assets: Res<FlashAssets>, time: Res<Time>) {
    for Sparkle(at) in msgs.read() {
        let mut rng = Rng(0x51ed_270b ^ (time.elapsed_secs_f64() * 1000.0) as u64 ^ ((at.x * 97.0) as i64 as u64) | 1);
        for _ in 0..18 {
            let from = *at + Vec3::new(rng.sym() * 0.35, rng.range(0.0, 0.25), rng.sym() * 0.35);
            let size = rng.range(0.018, 0.034);
            commands.spawn((
                Shard { vel: Vec3::new(rng.sym() * 0.3, rng.range(2.6, 4.0), rng.sym() * 0.3), spin: Vec3::new(0.0, rng.sym() * 8.0, 0.0), age: 0.0, life: rng.range(0.5, 1.0), size },
                Mesh3d(assets.shard.clone()),
                MeshMaterial3d(assets.green.clone()),
                Transform::from_translation(from).with_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)).with_scale(Vec3::splat(size)),
                NotShadowCaster,
            ));
        }
    }
}

/// Размер звезды: мгновенно раскрывается, потом лучи втягиваются.
fn bloom(t: f32) -> f32 {
    if t < 0.25 { (t / 0.25).sqrt() } else { (1.0 - (t - 0.25) / 0.75).max(0.0).powf(0.7) }
}

#[allow(clippy::type_complexity)]
pub fn update(
    mut commands: Commands,
    time: Res<Time>,
    mut stars: Query<(Entity, &mut Star, &mut Transform), (Without<Shard>, Without<Flash>)>,
    mut shards: Query<(Entity, &mut Shard, &mut Transform), (Without<Star>, Without<Flash>)>,
    mut lights: Query<(Entity, &mut Flash, &mut PointLight)>,
) {
    let dt = time.delta_secs().min(0.05);
    for (e, mut s, mut tf) in &mut stars {
        s.age += dt;
        if s.age >= STAR_SECS {
            commands.entity(e).despawn();
            continue;
        }
        tf.scale = Vec3::splat(s.size * bloom(s.age / STAR_SECS).max(0.01));
    }
    for (e, mut s, mut tf) in &mut shards {
        s.age += dt;
        if s.age >= s.life {
            commands.entity(e).despawn();
            continue;
        }
        s.vel.y -= 9.0 * dt;
        s.vel *= (-1.6 * dt).exp();
        tf.translation += s.vel * dt;
        let r = s.spin * dt;
        tf.rotate(Quat::from_euler(EulerRot::XYZ, r.x, r.y, r.z));
        tf.scale = Vec3::splat(s.size * (1.0 - s.age / s.life).sqrt());
    }
    for (e, mut f, mut l) in &mut lights {
        f.age += dt;
        if f.age >= STAR_SECS {
            commands.entity(e).despawn();
            continue;
        }
        l.intensity = f.power * (1.0 - f.age / STAR_SECS).powi(2);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Вспышка только у трёх верхних материалов, и у каждого своя.
    #[test]
    fn only_top_three_flash() {
        let all: Vec<Material> = Material::BLADES.into_iter().filter(|m| look(*m).is_some()).collect();
        assert_eq!(all, [Material::Tanzanite, Material::Benitoite, Material::Painite]);
        assert!(look(all[0]) != look(all[1]) && look(all[1]) != look(all[2]));
        assert!(bloom(0.0) == 0.0 && bloom(0.25) == 1.0 && bloom(1.0) == 0.0);
    }
}
