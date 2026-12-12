//! Горячие источники: трещина на дне (в меше чанка) и столб пузырей (вершинный шейдер, режим 2).
//! Голова внутри столба — кислород восполняется (`InPlume`, его читает `survival::tick`).

use super::data::*;
use super::decor_mesh::{Geo, UwMats, place};
use super::placement::{Inst, rng};
use super::{Chunks, UwPiece};
use crate::hud::Vitals;
use crate::inventory::Notice;
use crate::player::PlayerCamera;
use crate::survival::SurvivalConfig;
use crate::water::{Underwater, WATER_Y};
use bevy::camera::primitives::Aabb;
use bevy::camera::visibility::NoAutoAabb;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use std::f32::consts::TAU;

/// Сколько кислорода в секунду даёт столб пузырей прямо сейчас (0 — игрок не в столбе).
#[derive(Resource, Default)]
pub struct InPlume(pub f32);

/// Голова в столбе пузырей (звук появится позже: крючок).
#[derive(Message)]
pub struct PlumeEntered;

#[derive(Component)]
pub struct Plume;

/// Общий меш столба: высота задаётся масштабом.
#[derive(Resource)]
pub struct PlumeMesh(Handle<Mesh>);

/// Трещина: звезда из тёмных щелей с тёплой кромкой.
pub fn crack(g: &mut Geo, i: &Inst, at: Vec3) {
    let q = place(i);
    let mut r = rng(&[i.pos.x.to_bits() as u64, i.pos.z.to_bits() as u64]);
    let up = q * Vec3::Y;
    let at = at + up * 0.03;
    for k in 0..6 {
        let a = k as f32 / 6.0 * TAU + r.range(-0.3, 0.3);
        let dir = q * Vec3::new(a.cos(), 0.0, a.sin());
        let side = up.cross(dir);
        let len = r.range(0.6, 1.2);
        let (w, mid) = (r.range(0.09, 0.16), at + dir * len * 0.5 + side * r.range(-0.12, 0.12));
        let end = at + dir * len;
        for (lift, wide, color, glow) in [(0.0, 1.9, [1.0, 0.42, 0.12], 0.6), (0.02, 1.0, [0.07, 0.05, 0.06], 0.0)] {
            g.glow = glow;
            g.tag = [0.0, 0.2];
            let (o, w) = (up * lift, w * wide);
            g.quad([at + o - side * w, at + o + side * w, mid + o + side * w * 0.7, mid + o - side * w * 0.7], at - up, color);
            g.tri([mid + o - side * w * 0.7, mid + o + side * w * 0.7, end + o], at - up, color);
        }
        g.glow = 0.0;
        // Валик камней вокруг.
        let stone = at + dir * len * 1.05 + side * r.range(-0.2, 0.2);
        let s = r.range(0.1, 0.22);
        g.ball(stone, Vec3::new(s, s * 0.7, s), 4, 5, -0.3, |d| if d.y > 0.3 { [0.30, 0.28, 0.30] } else { [0.20, 0.18, 0.20] });
    }
    g.tag = [0.0; 2];
}

pub fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>) {
    let mut g = Geo::default();
    let mut r = rng(&[31337]);
    for _ in 0..34 {
        let off = Vec2::from_angle(r.range(0.0, TAU)) * r.next().sqrt() * 0.85;
        let (phase, size, speed) = (r.next(), r.range(0.07, 0.2), r.range(1.1, 2.0));
        for [u, v] in [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 0.0], [1.0, 1.0], [0.0, 1.0]] {
            g.vertex(Vec3::new(off.x, 0.0, off.y), Vec3::Y, [u, v], [phase, size], [0.55, 0.82, 0.95, speed]);
        }
    }
    commands.insert_resource(PlumeMesh(meshes.add(g.build(0.0).0)));
}

/// Высота столба над дном.
pub fn plume_height(y: f32) -> f32 {
    (WATER_Y - 0.1 - y).clamp(0.5, VENT_HEIGHT)
}

/// Голова внутри столба?
pub fn inside(vent: Vec3, head: Vec3) -> bool {
    let up = head.y - vent.y;
    head.xz().distance(vent.xz()) <= VENT_RADIUS && up >= -0.2 && up <= plume_height(vent.y) + 0.3
}

/// Скорость восполнения: не меньше 2,5 трат и не дольше 8 с на полную шкалу.
pub fn refill_rate(drain: f32, max: f32) -> f32 {
    (drain * VENT_REFILL_X).max(max / VENT_FULL_SECS)
}

/// Раз в полсекунды: столбы пузырей появляются и пропадают по расстоянию.
#[allow(clippy::too_many_arguments)]
pub fn stream(
    mut commands: Commands,
    time: Res<Time>,
    chunks: Res<Chunks>,
    mesh: Res<PlumeMesh>,
    mats: Res<UwMats>,
    cam: Query<&GlobalTransform, With<PlayerCamera>>,
    plumes: Query<(Entity, &Transform), With<Plume>>,
    mut wait: Local<f32>,
) {
    *wait -= time.delta_secs();
    let Ok(cam) = cam.single() else { return };
    if *wait > 0.0 {
        return;
    }
    *wait = 0.5;
    let eye = cam.translation();
    let near: Vec<Vec3> = chunks.vents().filter(|v| v.distance(eye) < VENT_VISIBLE).collect();
    for (e, tf) in &plumes {
        if !near.contains(&tf.translation) {
            commands.entity(e).despawn();
        }
    }
    for v in near {
        if plumes.iter().any(|(_, tf)| tf.translation == v) {
            continue;
        }
        commands.spawn((
            UwPiece,
            Plume,
            Mesh3d(mesh.0.clone()),
            MeshMaterial3d(mats.0[2].clone()),
            Transform::from_translation(v).with_scale(Vec3::new(1.0, plume_height(v.y), 1.0)),
            Aabb::from_min_max(Vec3::new(-1.3, 0.0, -1.3), Vec3::new(1.3, 1.1, 1.3)),
            NoAutoAabb,
            NotShadowCaster,
        ));
    }
}

#[allow(clippy::too_many_arguments)]
pub fn breathe(
    plumes: Query<&Transform, With<Plume>>,
    cam: Query<&GlobalTransform, With<PlayerCamera>>,
    water: Res<Underwater>,
    cfg: Res<SurvivalConfig>,
    v: Res<Vitals>,
    mut plume: ResMut<InPlume>,
    mut notice: ResMut<Notice>,
    mut entered: MessageWriter<PlumeEntered>,
) {
    let Ok(cam) = cam.single() else { return };
    let head = cam.translation();
    let on = water.active() && plumes.iter().any(|t| t.translation.distance(head) < VENT_ACTIVE && inside(t.translation, head));
    let rate = if on { refill_rate(cfg.oxygen_drain_per_sec, v.max_oxygen) } else { 0.0 };
    if plume.0 != rate {
        if plume.0 == 0.0 {
            notice.0 = Some("Пузыри: можно дышать".into());
            entered.write(PlumeEntered);
        }
        plume.0 = rate;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refill_beats_drain_and_fills_in_eight_seconds() {
        assert_eq!(refill_rate(2.5, 100.0), 12.5);
        assert_eq!(refill_rate(10.0, 100.0), 25.0);
        assert!((100.0 / refill_rate(2.5, 100.0) - VENT_FULL_SECS).abs() < 1e-4);
    }

    #[test]
    fn plume_is_a_column_to_the_surface() {
        let v = Vec3::new(0.0, WATER_Y - 6.0, 0.0);
        assert!(inside(v, v + Vec3::Y * 3.0) && inside(v, v + Vec3::Y * 5.9));
        assert!(!inside(v, v + Vec3::new(1.5, 3.0, 0.0)) && !inside(v, v - Vec3::Y));
        assert!(plume_height(v.y) <= 6.0);
    }
}
