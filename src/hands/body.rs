//! Тело игрока в стиле R6: голова, туловище, две руки и две ноги — по одному блоку на часть.
//! Своей камерой игрок тело не видит (от первого лица только рука), тело видно в отражениях воды.

use super::geo::Rgb;
use super::models::{SHIRT, SHIRT_LIGHT, SKIN};
use super::voxel::Vox;
use crate::nature::models::Builder;
use crate::player::Player;
use crate::water::BODY_LAYER;
use bevy::camera::visibility::RenderLayers;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;

/// Клетка тела: блок R6 «1 шпилька» = 5 клеток = 0,33 м.
const BV: f32 = 0.066;
const PANTS: Rgb = [0.22, 0.24, 0.32];
const SHOES: Rgb = [0.14, 0.12, 0.12];
const EYES: Rgb = [0.08, 0.08, 0.10];

#[derive(Component, Clone, Copy, PartialEq)]
pub enum Limb {
    LeftArm,
    RightArm,
    LeftLeg,
    RightLeg,
    Head,
}

/// Блок `w×h×d` клеток. `top` — точка крепления сверху по центру (рука, нога, туловище),
/// иначе снизу (голова).
fn block(w: i32, h: i32, d: i32, top: bool, color: impl Fn(IVec3) -> Rgb) -> Mesh {
    let mut m = Vox::default();
    m.block(IVec3::ZERO, IVec3::new(w - 1, h - 1, d - 1), color);
    let mut b = Builder::default();
    let y = if top { -h as f32 } else { 0.0 };
    m.build(
        &mut b,
        BV,
        Vec3::new(-w as f32 / 2.0, y, -d as f32 / 2.0) * BV,
        0.10,
    );
    b.build()
}

pub fn spawn(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    player: Query<Entity, Added<Player>>,
) {
    let Ok(player) = player.single() else {
        return;
    };
    let mat = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        perceptual_roughness: 0.8,
        ..default()
    });
    let arm = |m: &mut Assets<Mesh>| {
        m.add(block(5, 10, 5, true, |p| {
            if p.y >= 6 {
                SHIRT
            } else if p.y == 5 {
                SHIRT_LIGHT
            } else {
                SKIN
            }
        }))
    };
    let leg = meshes.add(block(
        5,
        10,
        5,
        true,
        |p| if p.y == 0 { SHOES } else { PANTS },
    ));
    let torso = meshes.add(block(10, 10, 5, true, |p| {
        if p.y == 0 {
            PANTS
        } else if (p.x == 4 || p.x == 5) && p.y > 5 {
            SHIRT_LIGHT
        } else {
            SHIRT
        }
    }));
    // Лицо смотрит в −Z (клетки z = 0): глаза и улыбка.
    let head = meshes.add(block(6, 6, 6, false, |p| {
        let face = p.z == 0;
        let side = p.x == 1 || p.x == 4;
        let eye = p.y == 3 && side;
        let smile = (p.y == 1 && (p.x == 2 || p.x == 3)) || (p.y == 2 && side);
        if face && (eye || smile) {
            EYES
        } else if p.y == 5 {
            [0.30, 0.18, 0.10]
        } else {
            SKIN
        }
    }));
    let (left_arm, right_arm) = (arm(&mut meshes), arm(&mut meshes));
    let layer = RenderLayers::layer(BODY_LAYER);
    let part = |mesh: Handle<Mesh>, at: Vec3| {
        (
            Mesh3d(mesh),
            MeshMaterial3d(mat.clone()),
            Transform::from_translation(at),
            NotShadowCaster,
            layer.clone(),
        )
    };
    let u = 5.0 * BV;
    commands.entity(player).with_children(|p| {
        p.spawn(part(torso, Vec3::new(0.0, 4.0 * u, 0.0)));
        p.spawn((Limb::Head, part(head, Vec3::new(0.0, 4.0 * u, 0.0))));
        p.spawn((
            Limb::LeftArm,
            part(left_arm, Vec3::new(-1.5 * u, 4.0 * u, 0.0)),
        ));
        p.spawn((
            Limb::RightArm,
            part(right_arm, Vec3::new(1.5 * u, 4.0 * u, 0.0)),
        ));
        p.spawn((
            Limb::LeftLeg,
            part(leg.clone(), Vec3::new(-0.5 * u, 2.0 * u, 0.0)),
        ));
        p.spawn((Limb::RightLeg, part(leg, Vec3::new(0.5 * u, 2.0 * u, 0.0))));
    });
}

/// Шаг: ноги и руки качаются навстречу друг другу, в воде ноги быстро болтаются.
pub fn animate(
    time: Res<Time>,
    player: Query<&Player>,
    mut limbs: Query<(&Limb, &mut Transform)>,
    mut phase: Local<f32>,
    mut amount: Local<f32>,
) {
    let Ok(p) = player.single() else {
        return;
    };
    let dt = time.delta_secs().min(0.05);
    let speed = p.velocity.xz().length();
    let target = if p.swimming {
        0.5
    } else if p.on_ground {
        (speed / 5.0).min(1.3)
    } else {
        0.3
    };
    *amount += (target - *amount) * (1.0 - (-8.0 * dt).exp());
    *phase += dt * if p.swimming { 9.0 } else { 2.0 + speed * 1.3 };
    let s = phase.sin() * 0.75 * *amount;
    for (limb, mut tf) in &mut limbs {
        tf.rotation = match limb {
            Limb::LeftLeg => Quat::from_rotation_x(s),
            Limb::RightLeg => Quat::from_rotation_x(-s),
            Limb::LeftArm => Quat::from_rotation_x(-s * 0.8),
            Limb::RightArm => Quat::from_rotation_x(s * 0.8),
            Limb::Head => Quat::from_rotation_x(p.pitch * 0.6),
        };
    }
}
