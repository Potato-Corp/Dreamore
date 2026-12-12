//! Что можно взять: камешки, ламинария (поштучно), жемчуг из устриц. Камешки и стебли — записи чанка
//! без сущностей и коллайдеров: под прицелом проверяются только клетки сетки рядом с игроком.

use super::data::*;
use super::decor_mesh::{Geo, UwMats, place};
use super::placement::{Inst, Kind, rng};
use super::{Changes, Chunks, UwPiece};
use crate::drops::{Interact, REACH, ray_hit};
use crate::inventory::{DropItem, Gain, Inventory, Item, Stack};
use crate::nature::models::Rng;
use crate::player::PlayerCamera;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;

/// Сущность-заглушка: цель `Interact` для предметов без своей сущности.
#[derive(Component)]
pub struct AimProxy;

/// Предмет дна под прицелом.
#[derive(Resource, Default)]
pub struct Aimed(pub Option<(IVec2, Inst)>);

#[derive(Resource)]
pub struct Dice(pub Rng);

impl Default for Dice {
    fn default() -> Self {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64);
        Dice(rng(&[t]))
    }
}

pub fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>) {
    commands.spawn((AimProxy, Transform::default(), Visibility::Hidden));
    let half = |up: f32| {
        // Створка: петля в нуле, раскрыта к −Z.
        let mut g = Geo::default();
        let c = [0.36, 0.34, 0.40];
        let rows = |k: usize| (0.05 + 0.27 * (k as f32 / 4.0 * std::f32::consts::PI).sin(), -0.1 * k as f32);
        for k in 0..4 {
            let ((w0, z0), (w1, z1)) = (rows(k), rows(k + 1));
            for s in [-1.0f32, 1.0] {
                let h = |z: f32| up * 0.13 * (1.0 - (z + 0.2).powi(2) / 0.05).max(0.05);
                let ridge = if k % 2 == 0 { c } else { [0.46, 0.42, 0.48] };
                let q = [Vec3::new(0.0, h(z0), z0), Vec3::new(w0 * s, 0.0, z0), Vec3::new(w1 * s, 0.0, z1), Vec3::new(0.0, h(z1), z1)];
                g.quad(q, Vec3::new(0.0, -up, -0.2), ridge);
                // Перламутр внутри.
                let q = q.map(|p| p - Vec3::Y * up * 0.012);
                g.quad(q, Vec3::new(0.0, up, -0.2), [0.90, 0.82, 0.90]);
            }
        }
        g.build(0.0).0
    };
    let mut pearl = Geo { glow: 0.45, ..default() };
    pearl.ball(Vec3::ZERO, Vec3::splat(0.055), 5, 7, -1.0, |d| if d.y > 0.4 { [1.0, 0.98, 1.0] } else { [0.88, 0.82, 0.92] });
    commands.insert_resource(OysterMeshes { top: meshes.add(half(1.0)), bottom: meshes.add(half(-1.0)), pearl: meshes.add(pearl.build(0.0).0) });
}

// ---------- камешки и ламинария ----------

fn hit(cam: &GlobalTransform, i: &Inst) -> Option<f32> {
    match i.kind {
        Kind::Pebble => ray_hit(cam, i.pos + Vec3::Y * 0.05, 0.2),
        Kind::Kelp => {
            let n = (i.size / 0.3).ceil() as usize;
            (0..=n).filter_map(|k| ray_hit(cam, i.pos + Vec3::Y * (k as f32 * 0.3).min(i.size), 0.26)).reduce(f32::min)
        }
        _ => None,
    }
}

pub fn aim(
    cam: Query<&GlobalTransform, With<PlayerCamera>>,
    chunks: Res<Chunks>,
    changes: Res<Changes>,
    proxy: Query<Entity, With<AimProxy>>,
    mut aimed: ResMut<Aimed>,
    mut interact: ResMut<Interact>,
    inv: Res<Inventory>,
) {
    if aimed.0.is_some() {
        aimed.0 = None;
    }
    let (Ok(cam), Ok(proxy)) = (cam.single(), proxy.single()) else { return };
    if cam.translation().y > crate::water::WATER_Y + 3.5 {
        return;
    }
    let mut best: Option<(f32, IVec2, Inst)> = None;
    chunks.near(cam.translation(), REACH + 0.5, |chunk, i| {
        if matches!(i.kind, Kind::Pebble | Kind::Kelp)
            && let Some(d) = hit(cam, i)
            && best.is_none_or(|b| d < b.0)
            && !changes.is_removed(chunk, i.id)
        {
            best = Some((d, chunk, *i));
        }
    });
    if let Some((d, chunk, i)) = best {
        let text = if i.kind == Kind::Kelp && inv.held() == Some(Item::Sword) { "[ЛКМ] Срезать ламинарию" } else if i.kind == Kind::Kelp { "Ламинария: нужен меч" } else { "[E] Подобрать камешек" };
        interact.offer(proxy, d, text.into());
        aimed.0 = Some((chunk, i));
    }
}

/// В инвентарь, а что не влезло — на землю.
pub fn give(sim: &mut Inventory, gain: &mut MessageWriter<Gain>, drop: &mut MessageWriter<DropItem>, item: Item, count: u32, at: Vec3) {
    let left = sim.add(item, count);
    if count > left {
        gain.write(Gain { item, count: count - left, at, wear: 0, mods: None });
    }
    if left > 0 {
        drop.write(DropItem { stack: Stack::new(item, left), at: Some((at + Vec3::Y * 0.4, Vec3::Y)), calm: true });
    }
}

pub fn copy(inv: &Inventory) -> Inventory {
    inv.copy()
}

#[allow(clippy::too_many_arguments)]
pub fn act(
    keys: Res<ButtonInput<KeyCode>>,
    interact: Res<Interact>,
    proxy: Query<(), With<AimProxy>>,
    aimed: Res<Aimed>,
    inv: Res<Inventory>,
    mut dice: ResMut<Dice>,
    mut changes: ResMut<Changes>,
    mut chunks: ResMut<Chunks>,
    mut gain: MessageWriter<Gain>,
    mut drop: MessageWriter<DropItem>,
    (mut strikes, mut used): (MessageReader<crate::hands::Strike>, MessageWriter<crate::inventory::ToolUsed>),
) {
    let slash = strikes.read().any(|s| s.tool == crate::inventory::Tool::Sword);
    let Some((chunk, i)) = aimed.0 else { return };
    // Ламинарию берёт только меч, камешки — рукой.
    if i.kind == Kind::Kelp {
        if !slash {
            return;
        }
        used.write(crate::inventory::ToolUsed { tool: crate::inventory::Tool::Sword });
    } else if !keys.just_pressed(KeyCode::KeyE) {
        return;
    }
    if i.kind != Kind::Kelp && !interact.target.is_some_and(|t| proxy.contains(t)) {
        return;
    }
    let r = &mut dice.0;
    let (item, time) = match i.kind {
        Kind::Kelp => (Item::Kelp, KELP_REGROW),
        _ if r.next() < FLINT_CHANCE => (Item::Flint, PEBBLE_REGROW),
        _ => (Item::Stone, PEBBLE_REGROW),
    };
    let count = if r.next() < 0.4 { 2 } else { 1 };
    changes.remove(chunk, i.id, time);
    chunks.mark(chunk);
    give(&mut copy(&inv), &mut gain, &mut drop, item, count, i.pos + Vec3::Y * 0.2);
}

// ---------- устрицы ----------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shell {
    Closed,
    Opening,
    Open,
    Closing,
}

/// Цикл створок: чистая логика.
#[derive(Clone, Copy, Debug)]
pub struct Cycle {
    pub state: Shell,
    pub left: f32,
}

impl Cycle {
    fn enter(state: Shell, r: &mut Rng) -> Self {
        let left = match state {
            Shell::Closed => r.range(OYSTER_CLOSED.0, OYSTER_CLOSED.1),
            Shell::Opening => OYSTER_OPENING,
            Shell::Open => r.range(OYSTER_OPEN.0, OYSTER_OPEN.1),
            Shell::Closing => OYSTER_CLOSING,
        };
        Cycle { state, left }
    }

    /// Случайная фаза при появлении.
    pub fn random(r: &mut Rng) -> Self {
        let state = if r.next() < 0.6 { Shell::Closed } else { Shell::Open };
        let mut c = Self::enter(state, r);
        c.left *= r.next();
        c
    }

    pub fn step(&mut self, dt: f32, r: &mut Rng) {
        self.left -= dt;
        while self.left <= 0.0 {
            let over = self.left;
            *self = Self::enter(
                match self.state {
                    Shell::Closed => Shell::Opening,
                    Shell::Opening => Shell::Open,
                    Shell::Open => Shell::Closing,
                    Shell::Closing => Shell::Closed,
                },
                r,
            );
            self.left += over;
        }
    }

    pub fn shut(&mut self) {
        *self = Cycle { state: Shell::Closing, left: OYSTER_CLOSING };
    }

    /// Насколько раскрыта, 0..1, с плавным началом и концом.
    pub fn openness(&self) -> f32 {
        let t = match self.state {
            Shell::Closed => 0.0,
            Shell::Open => 1.0,
            Shell::Opening => 1.0 - self.left / OYSTER_OPENING,
            Shell::Closing => self.left / OYSTER_CLOSING,
        };
        t * t * (3.0 - 2.0 * t)
    }
}

#[derive(Component)]
pub struct Oyster {
    chunk: IVec2,
    id: u32,
    cycle: Cycle,
    lid: Entity,
    pearl: Entity,
}

#[derive(Resource)]
pub struct OysterMeshes {
    top: Handle<Mesh>,
    bottom: Handle<Mesh>,
    pearl: Handle<Mesh>,
}

#[allow(clippy::too_many_arguments)]
pub fn stream_oysters(
    mut commands: Commands,
    time: Res<Time>,
    cam: Query<&GlobalTransform, With<PlayerCamera>>,
    chunks: Res<Chunks>,
    meshes: Res<OysterMeshes>,
    mats: Res<UwMats>,
    alive: Query<(Entity, &Oyster, &Transform)>,
    mut dice: ResMut<Dice>,
    mut wait: Local<f32>,
) {
    *wait -= time.delta_secs();
    let Ok(cam) = cam.single() else { return };
    if *wait > 0.0 {
        return;
    }
    *wait = 0.5;
    let eye = cam.translation();
    let mut count = 0;
    for (e, o, tf) in &alive {
        if tf.translation.distance(eye) > OYSTER_DIST + 4.0 || !chunks.has(o.chunk, o.id) {
            commands.entity(e).despawn();
        } else {
            count += 1;
        }
    }
    let mut near: Vec<(f32, IVec2, Inst)> = Vec::new();
    chunks.near(eye, OYSTER_DIST, |c, i| {
        let d = i.pos.distance(eye);
        if i.kind == Kind::Oyster && d < OYSTER_DIST && !alive.iter().any(|(_, o, _)| o.chunk == c && o.id == i.id) {
            near.push((d, c, *i));
        }
    });
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (_, chunk, i) in near.into_iter().take(OYSTER_CAP.saturating_sub(count)) {
        let part = |m: &Handle<Mesh>| (Mesh3d(m.clone()), MeshMaterial3d(mats.0[0].clone()), NotShadowCaster);
        let bottom = commands.spawn((part(&meshes.bottom), Transform::default())).id();
        let lid = commands.spawn((part(&meshes.top), Transform::default())).id();
        let pearl = commands.spawn((part(&meshes.pearl), Transform::from_xyz(0.0, 0.0, -0.2), Visibility::Hidden)).id();
        commands
            .spawn((
                UwPiece,
                Oyster { chunk, id: i.id, cycle: Cycle::random(&mut dice.0), lid, pearl },
                Transform::from_translation(i.pos + i.normal * 0.1 * i.size).with_rotation(place(&i)).with_scale(Vec3::splat(i.size)),
                Visibility::Visible,
            ))
            .add_children(&[bottom, lid, pearl]);
    }
}

#[allow(clippy::type_complexity)]
pub fn animate_oysters(
    time: Res<Time>,
    changes: Res<Changes>,
    mut dice: ResMut<Dice>,
    mut oysters: Query<&mut Oyster>,
    mut parts: Query<(&mut Transform, &mut Visibility), Without<Oyster>>,
) {
    let dt = time.delta_secs();
    for mut o in &mut oysters {
        o.cycle.step(dt, &mut dice.0);
        let k = o.cycle.openness();
        let rot = Quat::from_rotation_x(0.06 + k * 0.85);
        if let Ok((mut tf, _)) = parts.get_mut(o.lid)
            && tf.rotation != rot
        {
            tf.rotation = rot;
        }
        let show = k > 0.02 && !changes.oysters.contains_key(&(o.chunk, o.id));
        if let Ok((_, mut vis)) = parts.get_mut(o.pearl) {
            vis.set_if_neq(if show { Visibility::Inherited } else { Visibility::Hidden });
        }
    }
}

pub fn aim_oysters(cam: Query<&GlobalTransform, With<PlayerCamera>>, changes: Res<Changes>, oysters: Query<(Entity, &Oyster, &Transform)>, mut interact: ResMut<Interact>) {
    let Ok(cam) = cam.single() else { return };
    for (e, o, tf) in &oysters {
        if let Some(d) = ray_hit(cam, tf.transform_point(Vec3::new(0.0, 0.05, -0.2)), 0.34) {
            let text = match (o.cycle.state, changes.oysters.contains_key(&(o.chunk, o.id))) {
                (Shell::Open | Shell::Opening, false) => "[E] Взять жемчужину",
                (Shell::Open | Shell::Opening, true) => "Устрица пустая",
                _ => "Устрица закрыта",
            };
            interact.offer(e, d, text.into());
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn open_oyster(
    keys: Res<ButtonInput<KeyCode>>,
    interact: Res<Interact>,
    inv: Res<Inventory>,
    mut oysters: Query<(&mut Oyster, &Transform)>,
    mut changes: ResMut<Changes>,
    mut gain: MessageWriter<Gain>,
    mut drop: MessageWriter<DropItem>,
) {
    if !keys.just_pressed(KeyCode::KeyE) {
        return;
    }
    let Some((mut o, tf)) = interact.target.and_then(|t| oysters.get_mut(t).ok()) else { return };
    let key = (o.chunk, o.id);
    if !matches!(o.cycle.state, Shell::Open | Shell::Opening) || changes.oysters.contains_key(&key) {
        return;
    }
    o.cycle.shut();
    let until = changes.clock + PEARL_REGROW;
    changes.oysters.insert(key, until);
    give(&mut copy(&inv), &mut gain, &mut drop, Item::Pearl, 1, tf.translation + Vec3::Y * 0.1);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oyster_cycle_keeps_its_timings() {
        let mut r = rng(&[4]);
        let mut c = Cycle::enter(Shell::Closed, &mut r);
        let dt = 0.01;
        let (mut last, mut secs) = (c.state, 0.0);
        let mut seen = Vec::new();
        for _ in 0..20_000 {
            c.step(dt, &mut r);
            secs += dt;
            assert!((0.0..=1.0).contains(&c.openness()));
            if c.state != last {
                seen.push((last, secs));
                last = c.state;
                secs = 0.0;
            }
        }
        for (k, (s, t)) in seen.iter().enumerate().skip(1) {
            let (lo, hi, prev) = match s {
                Shell::Closed => (OYSTER_CLOSED.0, OYSTER_CLOSED.1, Shell::Closing),
                Shell::Opening => (OYSTER_OPENING, OYSTER_OPENING, Shell::Closed),
                Shell::Open => (OYSTER_OPEN.0, OYSTER_OPEN.1, Shell::Opening),
                Shell::Closing => (OYSTER_CLOSING, OYSTER_CLOSING, Shell::Open),
            };
            assert!(*t > lo - 0.03 && *t < hi + 0.03, "{s:?} {t}");
            assert_eq!(seen[k - 1].0, prev);
        }
        assert!(seen.len() > 20);
        c.shut();
        assert_eq!(c.state, Shell::Closing);
        c.step(OYSTER_CLOSING + 0.01, &mut r);
        assert_eq!((c.state, c.openness()), (Shell::Closed, 0.0));
    }
}
