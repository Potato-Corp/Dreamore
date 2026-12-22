//! Витрина флоры 6.3 для снимков: `/uw garden` ставит все виды (`Kind::FLORA`) рядами перед игроком
//! на дно, по 4 варианта; `/uw garden <вид>` (branch, brain, plate, fan, tube, soft, rock, kelp) — один
//! вид, 8 вариантов; `/uw garden lily` — три кувшинки на воде; `/uw garden off` — убрать. Только сборка с фичей `dev`.

use super::decor_mesh::{self, UwMats};
use super::placement::{Inst, Kind};
use super::UwPiece;
use crate::chat::ChatCommand;
use crate::player::PlayerCamera;
use crate::world::terrain;
use bevy::camera::visibility::NoAutoAabb;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;

#[derive(Component)]
pub struct GardenPiece;

pub fn command(
    mut commands: Commands,
    mut cmds: MessageReader<ChatCommand>,
    cam: Query<&GlobalTransform, With<PlayerCamera>>,
    old: Query<Entity, With<GardenPiece>>,
    mats: Res<UwMats>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    if !crate::DEV {
        return;
    }
    let Some(arg) = cmds.read().filter_map(|c| c.0.trim().strip_prefix("uw garden").map(|s| s.trim().to_string())).last() else { return };
    for e in &old {
        commands.entity(e).despawn();
    }
    if arg == "off" {
        return;
    }
    let Ok(tf) = cam.single() else { return };
    let tf = tf.compute_transform();
    if arg == "lily" {
        // Кувшинки: лист, розовая, белая — на воде в 2–3 м перед камерой.
        let fwd = (tf.rotation * Vec3::NEG_Z).with_y(0.0).normalize_or(Vec3::NEG_Z);
        for (k, c) in [None, Some([1.0, 0.72, 0.86]), Some([0.98, 0.97, 0.92])].into_iter().enumerate() {
            let at = tf.translation + fwd * 1.6 + fwd.cross(Vec3::Y) * (k as f32 - 1.0) * 1.1;
            commands.spawn((
                UwPiece,
                GardenPiece,
                Mesh3d(meshes.add(super::flora::lily_mesh(c))),
                MeshMaterial3d(mats.0[0].clone()),
                Transform::from_translation(at.with_y(crate::water::WATER_Y + 0.12)).with_rotation(Quat::from_rotation_y(k as f32 * 2.0)),
                NotShadowCaster,
            ));
        }
        return;
    }
    let kinds: Vec<Kind> = Kind::FLORA.iter().copied().filter(|k| arg.is_empty() || k.palette_key() == arg).collect();
    let per = if kinds.len() == 1 { 8 } else { 4 };
    let fwd = (tf.rotation * Vec3::NEG_Z).with_y(0.0).normalize_or(Vec3::NEG_Z);
    let right = fwd.cross(Vec3::Y);
    let origin = tf.translation;
    let mut list = Vec::new();
    for (row, kind) in kinds.iter().enumerate() {
        for v in 0..per {
            let off = fwd * (3.0 + row as f32 * 2.6) + right * ((v as f32 - (per as f32 - 1.0) / 2.0) * 2.4);
            let (x, z) = (origin.x + off.x, origin.z + off.z);
            let y = terrain::surface_y(x, z);
            let size = match kind {
                Kind::Kelp => 2.0 + v as f32 * 0.6,
                Kind::Rock => 0.9 + 0.15 * (v % 3) as f32,
                _ => 0.8 + 0.12 * (v % 4) as f32,
            };
            list.push(Inst { id: 0, kind: *kind, variant: v as u32 * 977 + 13, pos: Vec3::new(x, y, z), normal: Vec3::Y, yaw: v as f32 * 1.3, size });
        }
    }
    let (decor, kelp) = decor_mesh::chunk_meshes(&list, origin, |_| true);
    for (g, mode) in [(decor, 0), (kelp, 1)] {
        if g.is_empty() {
            continue;
        }
        let (mesh, aabb) = g.build(1.0);
        commands.spawn((
            UwPiece,
            GardenPiece,
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(mats.0[mode].clone()),
            Transform::from_translation(origin),
            Visibility::Inherited,
            aabb,
            NoAutoAabb,
            NotShadowCaster,
        ));
    }
    info!("витрина флоры: {} шт. перед {origin}", list.len());
}
