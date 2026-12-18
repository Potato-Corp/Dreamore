//! Купол неба: большая сфера вокруг камеры, цвет вершин от горизонта к зениту.

use super::{DOME_RADIUS, SkyState, linear, mix3};
use crate::player::PlayerCamera;
use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::Face;

const RINGS: usize = 24;
const SEGMENTS: usize = 48;

/// Всё, что висит на небе и должно ехать вместе с камерой.
#[derive(Component)]
pub struct FollowCamera;

#[derive(Resource)]
pub struct SkyDome {
    mesh: Handle<Mesh>,
    dirs: Vec<Vec3>,
}

pub fn sky_material(color: Color) -> StandardMaterial {
    StandardMaterial {
        base_color: color,
        unlit: true,
        fog_enabled: false,
        cull_mode: None::<Face>,
        ..default()
    }
}

pub fn spawn(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut dirs = Vec::new();
    // Кольца от чуть ниже горизонта до зенита.
    for r in 0..=RINGS {
        let elev = -0.3 + (r as f32 / RINGS as f32) * (std::f32::consts::FRAC_PI_2 + 0.3);
        for s in 0..=SEGMENTS {
            let az = s as f32 / SEGMENTS as f32 * std::f32::consts::TAU;
            dirs.push(Vec3::new(
                elev.cos() * az.cos(),
                elev.sin(),
                elev.cos() * az.sin(),
            ));
        }
    }
    let row = SEGMENTS as u32 + 1;
    let mut indices = Vec::new();
    for r in 0..RINGS as u32 {
        for s in 0..SEGMENTS as u32 {
            let a = r * row + s;
            let b = a + row;
            indices.extend_from_slice(&[a, b, a + 1, a + 1, b, b + 1]);
        }
    }
    let positions: Vec<[f32; 3]> = dirs.iter().map(|d| (*d * DOME_RADIUS).to_array()).collect();
    let colors = vec![[1.0f32; 4]; dirs.len()];
    let mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_inserted_indices(Indices::U32(indices));
    let handle = meshes.add(mesh);

    commands.spawn((
        Mesh3d(handle.clone()),
        MeshMaterial3d(materials.add(sky_material(Color::WHITE))),
        Transform::default(),
        FollowCamera,
        bevy::light::NotShadowCaster,
    ));
    commands.insert_resource(SkyDome { mesh: handle, dirs });
}

/// От чего зависит цвет неба: горизонт, зенит, солнце, сила свечения.
type Paint = [f32; 10];

/// Меньшей разницы на небе не видно (шаг цвета экрана — 0,004).
const PAINT_STEP: f32 = 0.0015;

/// Небо стало другим настолько, что это видно. Меш трогать каждый кадр нельзя: любая правка меша
/// заставляет Bevy в этом кадре заново обойти все объекты мира (рамки, шейдеры каждого материала) —
/// так было до 2026-12-17 и стоило заметной доли кадра.
fn repaint(old: Option<&Paint>, new: &Paint) -> bool {
    old.is_none_or(|o| o.iter().zip(new).any(|(a, b)| (a - b).abs() > PAINT_STEP))
}

pub fn recolor(state: Res<SkyState>, dome: Res<SkyDome>, mut meshes: ResMut<Assets<Mesh>>, mut last: Local<Option<Paint>>) {
    // Свечение вокруг солнца: сильное на закате, слабое днём.
    let glow_strength = state.sunset * 0.8 + state.day * 0.35 * (1.0 - 0.7 * state.overcast);
    let ([a, b, c], [d, e, f], s) = (state.horizon, state.top, state.sun_dir);
    let paint = [a, b, c, d, e, f, s.x, s.y, s.z, glow_strength];
    if !repaint(last.as_ref(), &paint) {
        return;
    }
    let Some(mut mesh) = meshes.get_mut(&dome.mesh) else {
        return;
    };
    *last = Some(paint);
    let glow_color = [1.0, 0.86, 0.62];
    let colors: Vec<[f32; 4]> = dome
        .dirs
        .iter()
        .map(|d| {
            let up = d.y.max(0.0).powf(0.45);
            let mut c = mix3(state.horizon, state.top, up);
            if d.y < 0.0 {
                // Ниже горизонта чуть темнее, чтобы край мира не светился.
                c = mix3(c, [c[0] * 0.75, c[1] * 0.8, c[2] * 0.85], -d.y * 4.0);
            }
            let glow = d.dot(state.sun_dir).max(0.0).powf(6.0) * glow_strength;
            linear(mix3(c, glow_color, glow))
        })
        .collect();
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
}

pub fn follow_camera(
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    mut sky: Query<&mut Transform, With<FollowCamera>>,
) {
    let Ok(cam) = camera.single() else {
        return;
    };
    let pos = cam.translation();
    for mut tf in &mut sky {
        tf.translation = pos;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn still_sky_is_not_repainted() {
        let p: Paint = [0.5; 10];
        assert!(repaint(None, &p));
        assert!(!repaint(Some(&p), &p));
        let mut q = p;
        q[3] += PAINT_STEP * 0.5;
        assert!(!repaint(Some(&p), &q), "мелочь не считается");
        q[3] += PAINT_STEP;
        assert!(repaint(Some(&p), &q), "медленная смена накапливается от прошлой покраски");
    }
}
