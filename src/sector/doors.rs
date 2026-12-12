//! Распашные двери (просьба 2026-12-04): в проёмах между ходами и комнатами сектора
//! (`layout::doorways`) и в главном корпусе Velora (вход, служебная дверь к люку).
//! E — открыть или закрыть, створки плавно поворачиваются. Твёрдые сами створки (просьба
//! 2026-12-05), а не проём: каждая — цепочка мелких коробок вдоль полотна, они идут за
//! поворотом (реестр вещей построек, `structures::collide::set_prop`).
//!
//! Двери ставятся, когда игрок ближе `SHOW`, и не сохраняются: заново все закрыты.

use super::layout;
use crate::drops::{Aiming, Interact};
use crate::player::{Player, PlayerCamera};
use crate::structures::geo::{Geo, Rgb, shade};
use crate::structures::hq;
use crate::structures::sites::{self, Kind};
use bevy::prelude::*;
use std::collections::HashMap;

const SHOW: f32 = 70.0;
const HIDE: f32 = 90.0;
/// На сколько открывается створка, рад.
const SWING: f32 = 1.75;
/// Открытие и закрытие, секунды.
const SECS: f32 = 0.9;
/// Ключи коробок дверей в реестре вещей (не пересекаются с вещами построек).
const KEY_BASE: u64 = 0xD0_0000_0000_0000;

/// Дверь в мире: края проёма (по полу), высота, куда открывается.
#[derive(Clone, Copy, Debug)]
pub struct Spec {
    pub a: Vec3,
    pub b: Vec3,
    pub h: f32,
    pub swing: Vec3,
    pub key: u64,
    /// Вид: корпус Velora — белые створки со стеклом; сектор — стальные с полосой.
    pub clean: bool,
}

#[derive(Component)]
pub struct Door {
    spec: Spec,
    /// 0 — закрыта, 1 — открыта.
    open: f32,
    want: bool,
    /// Коробки створок уже стоят в реестре.
    placed: bool,
}

/// Створка: петля, направление «закрыто» и в какую сторону поворачивается.
#[derive(Component)]
struct Leaf {
    closed_yaw: f32,
    sign: f32,
    /// Ширина створки и её номер в двери.
    w: f32,
    n: u64,
}

/// Наибольшее число коробок на створку.
const SEGS: u64 = 32;
/// Длина одной коробки вдоль створки, м.
const SEG: f32 = 0.2;

/// Ключ коробки `seg` створки `leaf` двери `key` (биты 36–47 у ключей дверей свободны).
fn seg_key(key: u64, leaf: u64, seg: u64) -> u64 {
    key | ((1 + leaf * SEGS + seg) << 36)
}

/// Убрать все коробки двери.
fn clear_boxes(key: u64) {
    for leaf in 0..2 {
        for seg in 0..SEGS {
            crate::structures::collide::set_prop(seg_key(key, leaf, seg), None);
        }
    }
}

/// Коробки створки: петля `hinge`, полотно вдоль `dir`, ширина `w`, высота `h`.
fn leaf_boxes(hinge: Vec3, dir: Vec3, w: f32, h: f32) -> Vec<(Vec3, Vec3)> {
    let n = ((w / SEG).ceil() as u64).clamp(1, SEGS);
    let len = w / n as f32;
    let t = 0.05;
    let half = Vec3::new(dir.x.abs() * len * 0.5 + t, 0.0, dir.z.abs() * len * 0.5 + t);
    (0..n)
        .map(|i| {
            let c = hinge + dir * (len * (i as f32 + 0.5));
            (c - half, c + half + Vec3::Y * h)
        })
        .collect()
}

#[derive(Resource, Default)]
struct Doors {
    sig: Option<(u32, u32, Vec3)>,
    specs: Vec<Spec>,
    spawned: HashMap<u64, Entity>,
    meshes: HashMap<(i32, i32, bool), Handle<Mesh>>,
    mat: Option<Handle<crate::structures::StructureMat>>,
    glass: Option<Handle<crate::structures::WindowMat>>,
}

pub struct DoorsPlugin;

impl Plugin for DoorsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Doors>().add_systems(
            Update,
            (sync, aim.in_set(Aiming), toggle.run_if(crate::menu::playing).run_if(crate::chat::chat_closed).after(Aiming), animate).chain(),
        );
    }
}

/// Все двери текущего мира.
fn specs() -> Vec<Spec> {
    let mut out = Vec::new();
    let a = super::anchor();
    for (i, d) in layout::doorways().into_iter().enumerate() {
        out.push(Spec {
            a: a + Vec3::new(d.a.x, 0.0, d.a.y),
            b: a + Vec3::new(d.b.x, 0.0, d.b.y),
            h: d.h - 0.005,
            swing: Vec3::new(d.swing.x, 0.0, d.swing.y),
            key: KEY_BASE + i as u64,
            clean: false,
        });
    }
    for s in sites::all().into_iter().filter(|s| s.kind == Kind::Hq) {
        let rot = s.rot();
        let w = |l: Vec3| s.origin() + rot * l;
        // Вход (створки внутрь холла, к −z) и дверь в служебный зал (к люку, −z).
        let list = [
            (Vec3::new(-hq::DOOR_HALF, hq::FLOOR, hq::HZ), Vec3::new(hq::DOOR_HALF, hq::FLOOR, hq::HZ), hq::DOOR_TOP - hq::FLOOR),
            (Vec3::new(-hq::PART_DOOR, hq::FLOOR, hq::PART_Z), Vec3::new(hq::PART_DOOR, hq::FLOOR, hq::PART_Z), hq::PART_TOP - hq::FLOOR),
        ];
        for (k, (l0, l1, h)) in list.into_iter().enumerate() {
            out.push(Spec { a: w(l0), b: w(l1), h: h - 0.005, swing: rot * Vec3::NEG_Z, key: KEY_BASE + 0x1000 + s.id as u64 * 4 + k as u64, clean: true });
        }
    }
    out
}

/// Окно створки: середина и половины (вертикальное, со скруглёнными углами).
fn window_of(w: f32, h: f32) -> (Vec3, Vec2) {
    let half = Vec2::new((w * 0.3).min(0.34), (h * 0.17).min(0.5));
    (Vec3::new(w * 0.5, (h * 0.64).min(1.62), 0.0), half)
}

/// Створка шириной `w`, высотой `h`: петля в начале координат, створка вдоль +x.
/// Во всю ширину и высоту проёма (с нахлёстом 1 см): щелей, сквозь которые видно свет, нет.
fn leaf_mesh(w: f32, h: f32, clean: bool) -> Mesh {
    let mut g = Geo::default();
    g.kind = Some(6);
    let body: Rgb = if clean { [0.86, 0.88, 0.86] } else { [0.40, 0.47, 0.45] };
    let stripe: Rgb = if clean { [0.16, 0.60, 0.60] } else { [0.70, 0.58, 0.20] };
    // Полотно из четырёх частей вокруг окна: в окне настоящий проём под прозрачное стекло.
    let (win, half) = window_of(w, h);
    let (x0, x1, y0, y1) = (win.x - half.x, win.x + half.x, win.y - half.y, win.y + half.y);
    let color = |y: f32| if (y - 1.0).abs() < 0.07 { stripe } else if y < 0.25 { shade(body, 0.75) } else { body };
    for (a, b) in [
        (Vec2::new(-0.01, 0.0), Vec2::new(w + 0.01, y0)),
        (Vec2::new(-0.01, y1), Vec2::new(w + 0.01, h)),
        (Vec2::new(-0.01, y0 - 0.01), Vec2::new(x0, y1 + 0.01)),
        (Vec2::new(x1, y0 - 0.01), Vec2::new(w + 0.01, y1 + 0.01)),
    ] {
        let c = ((a + b) * 0.5).extend(0.0);
        let hh = ((b - a) * 0.5).extend(0.035);
        g.rbox_ex(c, hh, 0.006, |p, _| color(p.y + c.y), 0.0, None);
    }
    // Тёмная рамка вокруг стекла с обеих сторон.
    let frame: Rgb = [0.30, 0.32, 0.34];
    for z in [-0.04f32, 0.04] {
        for (c, hh) in [
            (Vec3::new(win.x, y0 - 0.02, z), Vec3::new(half.x + 0.04, 0.02, 0.008)),
            (Vec3::new(win.x, y1 + 0.02, z), Vec3::new(half.x + 0.04, 0.02, 0.008)),
            (Vec3::new(x0 - 0.02, win.y, z), Vec3::new(0.02, half.y, 0.008)),
            (Vec3::new(x1 + 0.02, win.y, z), Vec3::new(0.02, half.y, 0.008)),
        ] {
            g.beam(c, hh, frame);
        }
    }
    for s in [-1.0f32, 1.0] {
        let hand = Vec3::new(w - 0.14, 1.05, s * 0.06);
        g.tube(hand + Vec3::Y * 0.12, hand - Vec3::Y * 0.12, 0.018, 0.018, 6, [0.30, 0.32, 0.34], None);
    }
    g.build()
}

/// Стекло окна створки (материал `WindowMat`, цвет — оттенок стекла).
fn glass_mesh(w: f32, h: f32) -> Mesh {
    let mut g = Geo::default();
    g.kind = Some(0);
    let (win, half) = window_of(w, h);
    g.rbox_ex(win, Vec3::new(half.x + 0.005, half.y + 0.005, 0.012), 0.01, |_, _| [0.55, 0.78, 0.86], 0.0, None);
    g.build()
}

/// Поворот по y, при котором +x смотрит в `dir`.
fn yaw_of(dir: Vec3) -> f32 {
    (-dir.z).atan2(dir.x)
}

#[allow(clippy::too_many_arguments)]
fn sync(
    mut commands: Commands,
    mut doors: ResMut<Doors>,
    player: Query<&Transform, With<Player>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut wmats: ResMut<Assets<crate::structures::WindowMat>>,
    mut smats: ResMut<Assets<crate::structures::StructureMat>>,
) {
    let Ok(ptf) = player.single() else { return };
    let me = ptf.translation;
    let sig = (crate::world::terrain::world_seed(), sites::revision(), super::anchor());
    if doors.sig != Some(sig) {
        for (key, e) in doors.spawned.drain() {
            clear_boxes(key);
            if let Ok(mut ec) = commands.get_entity(e) {
                ec.despawn();
            }
        }
        doors.specs = specs();
        doors.sig = Some(sig);
    }
    let gone: Vec<u64> = doors
        .spawned
        .iter()
        .filter(|(k, _)| doors.specs.iter().find(|s| s.key == **k).is_none_or(|s| s.a.distance(me) > HIDE))
        .map(|(k, _)| *k)
        .collect();
    for k in gone {
        if let Some(e) = doors.spawned.remove(&k) {
            clear_boxes(k);
            if let Ok(mut ec) = commands.get_entity(e) {
                ec.despawn();
            }
        }
    }
    if doors.mat.is_none() {
        doors.mat = Some(crate::structures::new_material(&mut smats));
        doors.glass = Some(crate::structures::new_window_material(&mut wmats));
    }
    let (mat, glass) = (doors.mat.clone().unwrap_or_default(), doors.glass.clone().unwrap_or_default());
    let todo: Vec<Spec> = doors.specs.iter().filter(|s| s.a.distance(me) < SHOW && !doors.spawned.contains_key(&s.key)).copied().collect();
    for s in todo {
        let width = s.a.distance(s.b);
        let dir = (s.b - s.a) / width.max(1e-4);
        // Широкий проём — две створки от краёв, узкий — одна.
        let leaves: Vec<(Vec3, Vec3, f32)> = if width > 1.7 { vec![(s.a, dir, width * 0.5), (s.b, -dir, width * 0.5)] } else { vec![(s.a, dir, width)] };
        let mut kids = Vec::new();
        for (n, (hinge, d, w)) in leaves.into_iter().enumerate() {
            let key = ((w * 100.0) as i32, (s.h * 100.0) as i32, s.clean);
            let mesh = doors.meshes.entry(key).or_insert_with(|| meshes.add(leaf_mesh(w, s.h, s.clean))).clone();
            let gkey = (key.0, key.1 + 100_000, key.2);
            let gmesh = doors.meshes.entry(gkey).or_insert_with(|| meshes.add(glass_mesh(w, s.h))).clone();
            // Куда поворачивать: створка должна уйти в сторону `swing`.
            let sign = if d.cross(s.swing).y > 0.0 { 1.0 } else { -1.0 };
            let closed_yaw = yaw_of(d);
            kids.push(
                commands
                    .spawn((Leaf { closed_yaw, sign, w, n: n as u64 }, Transform::from_translation(hinge).with_rotation(Quat::from_rotation_y(closed_yaw)), Visibility::default()))
                    .with_children(|c| {
                        c.spawn((Mesh3d(mesh), MeshMaterial3d(mat.clone())));
                        c.spawn((Mesh3d(gmesh), MeshMaterial3d(glass.clone()), bevy::light::NotShadowCaster));
                    })
                    .id(),
            );
        }
        let e = commands.spawn((Door { spec: s, open: 0.0, want: false, placed: false }, Transform::default(), Visibility::default())).add_children(&kids).id();
        doors.spawned.insert(s.key, e);
    }
}

fn aim(camera: Query<&GlobalTransform, With<PlayerCamera>>, q: Query<(Entity, &Door)>, mut interact: ResMut<Interact>) {
    let Ok(cam) = camera.single() else { return };
    let eye = cam.translation();
    let f = cam.forward().as_vec3();
    for (e, d) in &q {
        let c = (d.spec.a + d.spec.b) * 0.5 + Vec3::Y * 1.2;
        if c.distance(eye) > 4.5 {
            continue;
        }
        let t = (c - eye).dot(f);
        let half = d.spec.a.distance(d.spec.b) * 0.5;
        if t <= 0.0 || t > 3.2 || (eye + f * t).distance(c) > half.max(0.6) {
            continue;
        }
        interact.offer(e, t, if d.want { "[E] Закрыть дверь".into() } else { "[E] Открыть дверь".into() });
    }
}

fn toggle(keys: Res<ButtonInput<KeyCode>>, ui: Res<crate::inventory::InventoryUi>, interact: Res<Interact>, mut q: Query<&mut Door>) {
    if !keys.just_pressed(KeyCode::KeyE) || ui.open {
        return;
    }
    if let Some(e) = interact.target
        && let Ok(mut d) = q.get_mut(e)
    {
        d.want = !d.want;
    }
}

fn animate(time: Res<Time>, mut q: Query<(&mut Door, &Children)>, mut leaves: Query<(&Leaf, &mut Transform)>) {
    let dt = time.delta_secs();
    for (mut d, kids) in &mut q {
        let target = if d.want { 1.0 } else { 0.0 };
        let was = d.open;
        let step = dt / SECS;
        d.open = if d.open < target { (d.open + step).min(target) } else { (d.open - step).max(target) };
        if d.open == was && d.placed {
            continue;
        }
        d.placed = true;
        let k = d.open * d.open * (3.0 - 2.0 * d.open);
        for c in kids.iter() {
            if let Ok((l, mut tf)) = leaves.get_mut(c) {
                tf.rotation = Quat::from_rotation_y(l.closed_yaw + l.sign * SWING * k);
                // Коробки идут за створкой: держит полотно, а не проём.
                let dir = tf.rotation * Vec3::X;
                let boxes = leaf_boxes(tf.translation, dir, l.w, d.spec.h);
                for seg in 0..SEGS {
                    crate::structures::collide::set_prop(seg_key(d.spec.key, l.n, seg), boxes.get(seg as usize).copied());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Створка, повёрнутая на `SWING`, уходит в сторону `swing`.
    #[test]
    fn leaves_swing_into_the_room() {
        for (d, swing) in [(Vec3::X, Vec3::Z), (Vec3::X, Vec3::NEG_Z), (Vec3::Z, Vec3::X), (Vec3::NEG_Z, Vec3::NEG_X)] {
            let sign = if d.cross(swing).y > 0.0 { 1.0 } else { -1.0 };
            let open = Quat::from_rotation_y(yaw_of(d) + sign * SWING) * Vec3::X;
            assert!(open.dot(swing) > 0.5, "{d} {swing} -> {open}");
            let closed = Quat::from_rotation_y(yaw_of(d)) * Vec3::X;
            assert!(closed.distance(d) < 1e-4);
        }
    }

    /// Коробки закрытой створки закрывают полотно без щелей и не выходят за него.
    #[test]
    fn leaf_boxes_cover_the_leaf() {
        let b = leaf_boxes(Vec3::ZERO, Vec3::X, 0.9, 2.1);
        assert_eq!(b.len(), 5);
        assert!(b[0].0.x <= 0.0 && b.last().unwrap().1.x >= 0.9 && b.last().unwrap().1.x < 0.96);
        for w in b.windows(2) {
            assert!(w[0].1.x >= w[1].0.x - 1e-4);
        }
        // Открытая на 90°: коробки уходят вдоль z.
        let o = leaf_boxes(Vec3::ZERO, Vec3::Z, 0.9, 2.1);
        assert!(o.iter().all(|(lo, hi)| lo.x > -0.06 && hi.x < 0.06));
        assert_ne!(seg_key(KEY_BASE, 0, 0), seg_key(KEY_BASE, 1, 0));
    }
}
