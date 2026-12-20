//! Секретные жемчужины древнего народа (просьба 2026-12-20): «Сердце моря» в чаше ротонды подводных руин и
//! «Глаз Морей» на столе архива крепости. Светятся, берутся рубиновой киркой или лучше, по одной на место
//! (метка `TAKEN` в `Stocked`: сохраняется и расходится по сети). Что они делают — решим потом.
//!
//! Вид везде один — `PearlLook`: в мире, на земле, на пьедестале и в руке (`held`: сама крутится и
//! покачивается, как на подставке).

use super::geo::{Geo, Rgb, mix};
use super::Stocked;
use crate::hands::Strike;
use crate::inventory::mods::{BLADE, Material as Level};
use crate::inventory::{Gain, Inventory, Item, Notice, Tool};
use crate::player::PlayerCamera;
use bevy::camera::visibility::RenderLayers;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use std::f32::consts::{PI, TAU};

/// Метка в `Stocked`: жемчужину с этого места забрали.
pub const TAKEN: u32 = 1 << 29;
const HITS: u8 = 5;

/// Жемчужина на своём месте.
#[derive(Component)]
pub struct Pearl {
    pub item: Item,
    pub site: u32,
    hp: u8,
}

/// Модель жемчужины радиуса `r`, дочерние строит `dress`. `layer` — слой камеры руки.
#[derive(Component, Clone, PartialEq)]
pub struct PearlLook {
    pub item: Item,
    pub r: f32,
    pub layer: Option<RenderLayers>,
}

#[derive(Component)]
pub struct Spin(f32);

#[derive(Resource)]
pub struct PearlAssets {
    mesh: [Handle<Mesh>; 2],
    mat: Handle<StandardMaterial>,
    /// В руке тусклее: у самых глаз полный свет съедал рисунок.
    hand: Handle<StandardMaterial>,
}

pub fn is_pearl(item: Item) -> bool {
    matches!(item, Item::SeaHeart | Item::SeaEye)
}

pub fn light(item: Item) -> Color {
    if item == Item::SeaEye { Color::srgb(1.0, 0.66, 0.30) } else { Color::srgb(0.35, 1.0, 0.92) }
}

/// Шар радиуса 1: у Сердца перламутровые завитки, у Глаза — радужка и щель зрачка.
pub fn ball(item: Item) -> Geo {
    let heart = |n: Vec3| -> Rgb {
        let a = n.z.atan2(n.x);
        let w = (n.y * 5.0 + 1.4 * (a * 2.0 + n.y * 2.5).sin() + a).sin();
        let deep = mix([0.04, 0.34, 0.46], [0.16, 0.92, 0.86], 0.5 + 0.5 * w);
        mix(deep, [0.92, 1.0, 0.98], ((w - 0.72) * 4.0).clamp(0.0, 0.9))
    };
    let eye = |n: Vec3| -> Rgb {
        let swirl = (n.y * 6.0 + 1.2 * (n.x * 5.0 + n.z * 3.0).sin()).sin();
        let skin = mix([0.95, 0.44, 0.08], [1.0, 0.74, 0.24], 0.5 + 0.5 * swirl);
        if n.z < 0.45 {
            return skin;
        }
        // Радужка с лучами, в ней вертикальная щель.
        let q = n.xy();
        let (d, a) = (q.length(), q.y.atan2(q.x));
        if q.x.abs() < 0.2 * (1.0 - (q.y / 0.56).powi(2)).max(0.0).sqrt() && q.y.abs() < 0.56 {
            [0.10, 0.02, 0.01]
        } else if d < 0.66 {
            mix([1.0, 0.92, 0.46], [1.0, 0.50, 0.08], (d / 0.66).powi(2) * (0.75 + 0.25 * (a * 14.0).sin()))
        } else if d < 0.75 {
            [0.52, 0.14, 0.03]
        } else {
            skin
        }
    };
    let mut g = Geo::default();
    g.surface(49, 29, true, |u, v| {
        let (a, b) = (u * TAU, (v - 0.5) * PI);
        let n = Vec3::new(a.cos() * b.cos(), b.sin(), a.sin() * b.cos());
        (n, if item == Item::SeaEye { eye(n) } else { heart(n) })
    });
    g
}

pub fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>) {
    commands.insert_resource(PearlAssets {
        mesh: [Item::SeaHeart, Item::SeaEye].map(|i| meshes.add(ball(i).build())),
        // Ярче порога bloom, но с видным рисунком.
        mat: mats.add(StandardMaterial { base_color: Color::linear_rgb(3.0, 3.0, 3.0), unlit: true, ..default() }),
        hand: mats.add(StandardMaterial { base_color: Color::linear_rgb(1.15, 1.15, 1.15), unlit: true, ..default() }),
    });
}

pub fn at(item: Item, site: u32) -> Pearl {
    Pearl { item, site, hp: HITS }
}

/// Корень модели, построенной `dress`.
#[derive(Component)]
pub struct Part;

#[allow(clippy::type_complexity)]
pub fn dress(mut commands: Commands, assets: Option<Res<PearlAssets>>, looks: Query<(Entity, &PearlLook, Option<&Children>, &GlobalTransform), Changed<PearlLook>>, parts: Query<(), With<Part>>) {
    let Some(a) = assets else { return };
    for (e, l, children, at) in &looks {
        for c in children.into_iter().flatten().filter(|c| parts.contains(**c)) {
            commands.entity(*c).despawn();
        }
        let phase = at.translation().x * 1.7;
        let mut p = commands.spawn((Part, Spin(phase), Mesh3d(a.mesh[usize::from(l.item == Item::SeaEye)].clone()), MeshMaterial3d(if l.layer.is_some() { a.hand.clone() } else { a.mat.clone() }), Transform::from_scale(Vec3::splat(l.r)), NotShadowCaster));
        if let Some(layer) = &l.layer {
            p.insert(layer.clone());
        }
        let p = p.id();
        commands.entity(e).add_child(p);
    }
}

/// Крутится и чуть покачивается.
pub fn spin(time: Res<Time>, mut q: Query<(&Spin, &mut Transform, &ViewVisibility)>) {
    let t = time.elapsed_secs();
    for (s, mut tf, seen) in &mut q {
        if seen.get() {
            tf.rotation = Quat::from_rotation_z(0.16 * (t * 1.1 + s.0).sin()) * Quat::from_rotation_y((t * 0.75 + s.0).rem_euclid(TAU));
            tf.translation.y = 0.12 * tf.scale.y * (t * 1.5 + s.0).sin();
        }
    }
}

/// Забранные исчезают (и забранные другим игроком).
pub fn vanish(mut commands: Commands, stocked: Res<Stocked>, q: Query<(Entity, &Pearl)>) {
    for (e, p) in &q {
        if stocked.0.contains(&(p.site | TAKEN)) {
            commands.entity(e).despawn();
        }
    }
}

/// Берёт ли кирка с таким лезвием.
pub fn strong(level: u8) -> bool {
    Level::of(level).rank() >= Level::Ruby.rank()
}

#[allow(clippy::too_many_arguments)]
pub fn hit(
    mut commands: Commands,
    mut strikes: MessageReader<Strike>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    mut pearls: Query<(&mut Pearl, &GlobalTransform)>,
    inv: Res<Inventory>,
    rules: Res<crate::rules::Rules>,
    mut stocked: ResMut<Stocked>,
    mut gain: MessageWriter<Gain>,
    mut notice: ResMut<Notice>,
    mut landed: MessageWriter<crate::viewmodel::bridge::StrikeLanded>,
    (mut debris, mut materials, time): (ResMut<crate::mining::debris::DebrisAssets>, ResMut<Assets<StandardMaterial>>, Res<Time>),
) {
    let Ok(cam) = camera.single() else {
        strikes.clear();
        return;
    };
    for s in strikes.read() {
        let aimed = pearls.iter_mut().filter_map(|(p, tf)| crate::drops::ray_hit(cam, tf.translation(), 0.42).map(|d| (d, p, tf.translation()))).min_by(|a, b| a.0.total_cmp(&b.0));
        let Some((_, mut p, at)) = aimed else { continue };
        landed.write(crate::viewmodel::bridge::StrikeLanded(crate::viewmodel::viewmodel_anim::Material::Rock));
        let blade = inv.held_stack().map_or(0, |s| s.mods.parts[BLADE]);
        if !rules.creative() && (s.tool != Tool::Pickaxe || !strong(blade)) {
            notice.0 = Some("Не поддаётся. Нужна рубиновая кирка или лучше".into());
            crate::sound::play_at(crate::sound::SfxId::CrystalLight, at);
            continue;
        }
        p.hp = if rules.creative() { 0 } else { p.hp.saturating_sub(1) };
        let gone = p.hp == 0;
        let c = light(p.item).to_srgba();
        let mut rng = crate::mining::debris::Rng(0x5EA0_11AB ^ (time.elapsed_secs() * 1000.0) as u64);
        debris.burst(
            &mut commands,
            &mut materials,
            &mut rng,
            crate::mining::debris::Burst {
                at,
                spread: Vec3::splat(0.2),
                count: if gone { 22 } else { 6 },
                colors: vec![[c.red, c.green, c.blue], [0.95, 1.0, 0.98], [c.red * 0.6, c.green * 0.6, c.blue * 0.6]],
                size: (0.02, 0.06),
                speed: 1.8,
                up: 2.0,
                push: -cam.forward().as_vec3(),
                life: 1.2,
            },
        );
        crate::sound::play_at(if gone { crate::sound::SfxId::Eerie } else { crate::sound::SfxId::CrystalLight }, at);
        if gone && stocked.0.insert(p.site | TAKEN) {
            gain.write(Gain { item: p.item, count: 1, at, wear: 0, mods: None });
        }
    }
}

/// Свет жемчужины в руке.
#[derive(Component)]
pub struct HandLight;

pub fn hand_light(mut commands: Commands, inv: Res<Inventory>, cam: Query<Entity, With<PlayerCamera>>, mut q: Query<(&mut PointLight, &mut Visibility), With<HandLight>>) {
    let held = [inv.held(), inv.off_active().map(|s| s.item)].into_iter().flatten().find(|i| is_pearl(*i));
    let Ok((mut l, mut v)) = q.single_mut() else {
        if let (Some(_), Ok(cam)) = (held, cam.single()) {
            commands.entity(cam).with_child((HandLight, PointLight { intensity: 22_000.0, range: 12.0, shadow_maps_enabled: false, ..default() }, Transform::from_xyz(0.3, -0.1, -0.7), Visibility::Hidden));
        }
        return;
    };
    v.set_if_neq(if held.is_some() { Visibility::Inherited } else { Visibility::Hidden });
    if let Some(i) = held
        && l.color != light(i)
    {
        l.color = light(i);
    }
}

/// Места, где жемчужина есть (для проверок).
#[cfg(test)]
pub fn spots(site: &super::sites::Site) -> Vec<Item> {
    super::models::build(site).pearls.iter().map(|p| p.1).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::structures::sites::{Kind, Site};

    #[test]
    fn only_ruby_and_better_takes_a_pearl() {
        for m in [Level::Wood, Level::Stone, Level::Iron, Level::Gold, Level::Pyrite, Level::SnailShell] {
            assert!(!strong(m.level()), "{m:?}");
        }
        for m in [Level::Ruby, Level::Emerald, Level::Tanzanite, Level::Benitoite, Level::Painite] {
            assert!(strong(m.level()), "{m:?}");
        }
    }

    #[test]
    fn heart_lies_in_the_rotunda_and_eye_in_the_archive() {
        let site = |kind, v: u64| Site { id: 1, kind, pos: Vec2::ZERO, turn: 0, level: 0.0, span: 0.0, seed: (v << 33) | 7 };
        assert_eq!(spots(&site(Kind::Ruins, 2)), [Item::SeaHeart]);
        assert!(spots(&site(Kind::Ruins, 0)).is_empty());
        assert_eq!(spots(&site(Kind::Fort, 0)), [Item::SeaEye]);
    }
}
