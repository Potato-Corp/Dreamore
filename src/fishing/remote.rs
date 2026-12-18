//! Поплавки и лески других игроков (Update 6.1, этап 5). По сети идут только точка поплавка и
//! натяжение (`net::wire::Pose::bobber`, `tug`), остальное — здесь: поплавок плавно догоняет точку,
//! качается на воде и притапливается при натяжении, леска провисает от кончика удочки фигуры
//! (`net::avatar::RodTipMark`) к поплавку. Нет кончика (фигура далеко или без удочки) — только поплавок.

use crate::net::Peers;
use crate::net::avatar::RodTipMark;
use crate::player::PlayerCamera;
use bevy::light::NotShadowCaster;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;

/// Звеньев лески у чужой удочки (своя — 16).
const SEGS: usize = 10;

pub struct RemotePlugin;

impl Plugin for RemotePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PostUpdate, draw.after(TransformSystems::Propagate));
    }
}

/// Части поплавка (меш, материал, высота) и звено лески — из `fishing::setup`.
#[derive(Resource)]
pub struct Parts {
    pub bobber: Vec<(Handle<Mesh>, Handle<StandardMaterial>, f32)>,
    pub seg: Handle<Mesh>,
    pub line: Handle<StandardMaterial>,
}

/// Чужой поплавок игрока с номером и его леска.
#[derive(Component)]
struct OtherBobber {
    id: u32,
    segs: [Entity; SEGS],
    /// Сглаженная точка (без покачивания).
    at: Vec3,
}

/// Точка на леске от `a` к `b` с провисом `sag` (доля длины), как у своей (`draw_line`).
pub fn sagged(a: Vec3, b: Vec3, sag: f32, k: f32) -> Vec3 {
    let s = sag * a.distance(b);
    a.lerp(b, k) - Vec3::Y * s * 4.0 * k * (1.0 - k) * (1.0 + 0.3 * (k - 0.5))
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn draw(
    mut commands: Commands,
    peers: Option<Res<Peers>>,
    parts: Option<Res<Parts>>,
    real: Res<Time<Real>>,
    time: Res<Time>,
    tips: Query<(&RodTipMark, &GlobalTransform)>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    mut bobbers: Query<(Entity, &mut OtherBobber, &mut Transform)>,
    mut segs: Query<&mut Transform, Without<OtherBobber>>,
) {
    let (Some(peers), Some(parts)) = (peers, parts) else {
        return;
    };
    let now = real.elapsed_secs_f64();
    let t = time.elapsed_secs();
    let dt = time.delta_secs().min(0.05);
    // Чьи поплавки сейчас в воде: номер → (точка, натяжение).
    let want: HashMap<u32, (Vec3, f32)> = peers
        .others()
        .filter_map(|(id, p)| {
            let pose = p.pose(now)?;
            Some((id, (Vec3::from_array(pose.bobber?), pose.tug)))
        })
        .collect();
    let tip: HashMap<u32, Vec3> = tips.iter().map(|(m, g)| (m.0, g.translation())).collect();
    let eye = camera.single().map(|c| c.translation()).ok();
    let px_per_m = 2.0 * (crate::player::FOV_DEGREES.to_radians() * 0.5).tan() / crate::pixel::size().y.max(1) as f32;
    let mut have = Vec::new();
    for (e, mut b, mut tf) in &mut bobbers {
        let Some(&(to, tug)) = want.get(&b.id) else {
            for s in b.segs {
                commands.entity(s).despawn();
            }
            commands.entity(e).despawn();
            continue;
        };
        have.push(b.id);
        // Догоняет присланную точку (она приходит рывками), на воде качается, при натяжении притоплен.
        let mut p = b.at.lerp(to, 1.0 - (-10.0 * dt).exp());
        if p.distance(to) > 6.0 {
            p = to;
        }
        b.at = p;
        let shown = p + Vec3::Y * ((t * 2.4 + b.id as f32).sin() * 0.025 - tug * 0.12);
        let line_end = shown + Vec3::Y * 0.06;
        let start = tip.get(&b.id).copied();
        for (i, s) in b.segs.iter().enumerate() {
            let Ok(mut stf) = segs.get_mut(*s) else { continue };
            let Some(a) = start else {
                stf.scale = Vec3::ZERO;
                continue;
            };
            let sag = 0.12 * (1.0 - tug).max(0.0);
            let (p0, p1) = (sagged(a, line_end, sag, i as f32 / SEGS as f32), sagged(a, line_end, sag, (i + 1) as f32 / SEGS as f32));
            let mid = (p0 + p1) / 2.0;
            let w = eye.map_or(0.012, |eye| (0.012f32).max(mid.distance(eye) * px_per_m * 1.05));
            let up = if (p1 - p0).normalize_or(Vec3::Y).y.abs() > 0.99 { Vec3::X } else { Vec3::Y };
            *stf = Transform::from_translation(mid).looking_at(p1, up).with_scale(Vec3::new(w, w, p0.distance(p1).max(0.001)));
        }
        tf.translation = shown;
    }
    for (&id, &(to, _)) in &want {
        if have.contains(&id) {
            continue;
        }
        let segs: [Entity; SEGS] = std::array::from_fn(|_| {
            commands
                .spawn((Mesh3d(parts.seg.clone()), MeshMaterial3d(parts.line.clone()), Transform::from_scale(Vec3::ZERO), NotShadowCaster))
                .id()
        });
        commands
            .spawn((OtherBobber { id, segs, at: to }, Transform::from_translation(to), Visibility::Inherited))
            .with_children(|c| {
                for (mesh, mat, y) in parts.bobber.iter().cloned() {
                    c.spawn((Mesh3d(mesh), MeshMaterial3d(mat), Transform::from_xyz(0.0, y, 0.0), NotShadowCaster));
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_ends_meet_and_sags_down() {
        let (a, b) = (Vec3::new(0.0, 2.0, 0.0), Vec3::new(10.0, 0.0, 0.0));
        assert!(sagged(a, b, 0.12, 0.0).distance(a) < 1e-5 && sagged(a, b, 0.12, 1.0).distance(b) < 1e-5);
        assert!(sagged(a, b, 0.12, 0.5).y < a.lerp(b, 0.5).y);
        assert_eq!(sagged(a, b, 0.0, 0.5), a.lerp(b, 0.5));
    }
}
