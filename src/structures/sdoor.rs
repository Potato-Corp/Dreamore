//! Двери построек (изба): гладкое полотно из досок на петлях, E открывает и закрывает.
//! Закрытая держит тело (коробка в `collide::set_prop`), открытая не мешает.
//! Открытые двери помнятся до смены мира (не сохраняются: после загрузки все закрыты).

use super::collide;
use super::geo::{Box3, Geo, shade};
use super::models::palette::{IRON, WOOD, WOOD_DARK};
use crate::drops::Interact;
use crate::player::{Player, PlayerCamera};
use bevy::prelude::*;
use std::collections::HashSet;
use std::f32::consts::FRAC_PI_2;

/// Толщина полотна.
const T: f32 = 0.07;
const SECS: f32 = 0.3;

#[derive(Component)]
pub struct SDoor {
    pub key: u64,
    /// Коробка закрытой двери в мире.
    pub closed: Box3,
    /// Поворот закрытой двери (в осях постройки) и текущий угол открытия 0..1.
    pub yaw: f32,
    pub size: Vec2,
    pub t: f32,
}

/// Какие двери открыты (ключи).
#[derive(Resource, Default)]
pub struct DoorsOpen(pub HashSet<u64>);

/// Ключ двери: место и номер (не пересекается с вещами `props::key`, у них номера меньше 1000).
pub fn key(site: u32, idx: usize) -> u64 {
    super::props::key(site, 1000 + idx)
}

/// Полотно: начало в оси петель внизу, вдоль +x, толщина по z.
pub fn mesh(size: Vec2) -> Mesh {
    let mut g = Geo::default();
    let n = 4;
    let w = size.x / n as f32;
    for k in 0..n {
        let c = shade(WOOD, [0.92, 1.0, 0.95, 0.88][k % 4]);
        g.rbox_ex(Vec3::new(w * (k as f32 + 0.5), size.y * 0.5, 0.0), Vec3::new(w * 0.5 - 0.004, size.y * 0.5, T * 0.5), 0.02, move |_, n| shade(c, 0.88 + 0.12 * n.z.abs()), 0.0, None);
    }
    // Поперечины с обеих сторон и раскос.
    for y in [0.3, size.y - 0.3] {
        for s in [-1.0f32, 1.0] {
            g.rbox_ex(Vec3::new(size.x * 0.5, y, s * (T * 0.5 + 0.02)), Vec3::new(size.x * 0.5 - 0.04, 0.07, 0.02), 0.012, |_, _| WOOD_DARK, 0.0, None);
        }
    }
    // Ручка с обеих сторон.
    for s in [-1.0f32, 1.0] {
        g.log(Vec3::new(size.x - 0.14, 0.95, s * (T * 0.5 + 0.06)), Vec3::new(size.x - 0.14, 1.15, s * (T * 0.5 + 0.06)), 0.018, IRON);
    }
    g.build()
}

fn ray_box(o: Vec3, d: Vec3, lo: Vec3, hi: Vec3) -> Option<f32> {
    let (mut t0, mut t1) = (0.0f32, f32::MAX);
    for k in 0..3 {
        if d[k].abs() < 1e-6 {
            if o[k] < lo[k] || o[k] > hi[k] {
                return None;
            }
            continue;
        }
        let (a, b) = ((lo[k] - o[k]) / d[k], (hi[k] - o[k]) / d[k]);
        t0 = t0.max(a.min(b));
        t1 = t1.min(a.max(b));
    }
    (t0 <= t1).then_some(t0)
}

/// Коробка полотна в мире сейчас (по углам повёрнутого полотна).
fn world_box(door: &SDoor, gt: &GlobalTransform) -> Box3 {
    let mut lo = Vec3::splat(f32::MAX);
    let mut hi = Vec3::splat(f32::MIN);
    for x in [0.0, door.size.x] {
        for y in [0.0, door.size.y] {
            for z in [-T * 0.5, T * 0.5] {
                let p = gt.transform_point(Vec3::new(x, y, z));
                lo = lo.min(p);
                hi = hi.max(p);
            }
        }
    }
    (lo, hi)
}

pub fn aim(camera: Query<&GlobalTransform, With<PlayerCamera>>, doors: Query<(Entity, &SDoor, &GlobalTransform)>, open: Res<DoorsOpen>, mut interact: ResMut<Interact>) {
    let Ok(cam) = camera.single() else { return };
    let (o, d) = (cam.translation(), cam.forward().as_vec3());
    let best = doors
        .iter()
        .filter_map(|(e, door, gt)| {
            let (lo, hi) = world_box(door, gt);
            ray_box(o, d, lo - Vec3::splat(0.05), hi + Vec3::splat(0.05)).filter(|t| *t < crate::drops::REACH + 0.3).map(|t| (e, t, door.key))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1));
    if let Some((e, t, key)) = best {
        interact.offer(e, t, if open.0.contains(&key) { "[E] Закрыть дверь".into() } else { "[E] Открыть дверь".into() });
    }
}

#[allow(clippy::too_many_arguments)]
pub fn toggle(
    keys: Res<ButtonInput<KeyCode>>,
    chat: Res<crate::chat::ChatState>,
    ui: Res<crate::inventory::InventoryUi>,
    interact: Res<Interact>,
    doors: Query<&SDoor>,
    player: Query<&Transform, With<Player>>,
    mut open: ResMut<DoorsOpen>,
) {
    if !keys.just_pressed(KeyCode::KeyE) || ui.open || chat.open {
        return;
    }
    let Some(e) = interact.target else { return };
    let Ok(door) = doors.get(e) else { return };
    if open.0.remove(&door.key) {
        // Не закрывать дверь на стоящего в проёме (застрял бы в коробке).
        if let Ok(p) = player.single() {
            let (lo, hi) = door.closed;
            let f = p.translation;
            if f.x > lo.x - 0.35 && f.x < hi.x + 0.35 && f.z > lo.z - 0.35 && f.z < hi.z + 0.35 && f.y < hi.y && f.y + 1.9 > lo.y {
                open.0.insert(door.key);
                return;
            }
        }
        collide::set_prop(door.key, Some(door.closed));
    } else {
        open.0.insert(door.key);
        collide::set_prop(door.key, None);
    }
}

/// Плавный поворот полотна внутрь на 90°.
pub fn swing(time: Res<Time>, open: Res<DoorsOpen>, mut q: Query<(&mut SDoor, &mut Transform)>) {
    for (mut door, mut tf) in &mut q {
        let target = if open.0.contains(&door.key) { 1.0 } else { 0.0 };
        let step = time.delta_secs() / SECS;
        let t = if door.t < target { (door.t + step).min(target) } else { (door.t - step).max(target) };
        if t != door.t || tf.is_added() {
            door.t = t;
            let e = t * t * (3.0 - 2.0 * t);
            tf.rotation = Quat::from_rotation_y(door.yaw - e * FRAC_PI_2);
        }
    }
}
