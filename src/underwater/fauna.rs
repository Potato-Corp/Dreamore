//! Рыбы: стаи вокруг плавающего якоря (упрощённые boids). Хвостом виляет вершинный шейдер (режим 3).
//! Каждый шаг проверяется вода впереди, а место вне воды невозможно: позиция возвращается к прежней.
//! Рыбы рыбалки (`fishing::life`) живут отдельно: от них зависит клёв.

use super::data::*;
use super::decor_mesh::{Geo, UwMats};
use super::placement::band_weight;
use super::{Stats, UwPiece};
use crate::nature::Obstacles;
use crate::nature::models::Rng;
use crate::player::PlayerCamera;
use crate::water::{WATER_Y, is_sea};
use crate::world::terrain;
use bevy::light::NotShadowCaster;
use bevy::mesh::MeshTag;
use bevy::prelude::*;
use std::f32::consts::TAU;

/// Вода глазами рыбы: где можно плыть по высоте над точкой (`None` — воды нет).
pub trait Sea {
    fn span(&self, x: f32, z: f32) -> Option<(f32, f32)>;

    fn fits(&self, p: Vec3) -> bool {
        self.span(p.x, p.z).is_some_and(|(lo, hi)| p.y >= lo && p.y <= hi)
    }
}

struct World<'a>(&'a Obstacles);

impl Sea for World<'_> {
    fn span(&self, x: f32, z: f32) -> Option<(f32, f32)> {
        let half = crate::world::world_half_size();
        if x.abs() >= half || z.abs() >= half || !is_sea(x, z) {
            return None;
        }
        // Камень на дне — тоже дно.
        let floor = terrain::surface_y(x, z).max(self.0.rock_top(Vec2::new(x, z)).unwrap_or(f32::MIN));
        let (lo, hi) = (floor + FISH_FLOOR, WATER_Y - FISH_TOP);
        (lo < hi).then_some((lo, hi))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Fish {
    pub pos: Vec3,
    pub vel: Vec3,
    wander: f32,
    entity: Entity,
}

pub struct Shoal {
    kind: usize,
    anchor: Vec3,
    heading: f32,
    pub fish: Vec<Fish>,
    lag: f32,
}

#[derive(Resource, Default)]
pub struct Shoals {
    list: Vec<Shoal>,
    wait: f32,
}

impl Shoals {
    pub fn count(&self) -> usize {
        self.list.iter().map(|s| s.fish.len()).sum()
    }
    pub fn clear(&mut self) {
        self.list.clear();
    }
}

/// Меши видов: номер вида в `FISH` (реестр видов мира).
#[derive(Resource)]
pub struct FishMeshes(Vec<Handle<Mesh>>);

/// Рыба носом в −Z, длина 1; в uv_b.x — вес хвоста.
fn fish_mesh(s: &FishSpecies) -> Mesh {
    let mut g = Geo { glow: if s.glow > 0.0 { 0.12 } else { 0.0 }, ..default() };
    let [back, belly, fin] = s.color;
    // Сечения: (z, полувысота, полуширина).
    let cuts = [(-0.5, 0.02, 0.02), (-0.36, 0.30, 0.45), (-0.12, 0.5, 0.6), (0.12, 0.42, 0.45), (0.32, 0.14, 0.16)];
    let ring = |(z, h, w): (f32, f32, f32), k: usize| {
        let a = k as f32 / 6.0 * TAU;
        Vec3::new(a.cos() * w * 0.2, a.sin() * h * s.tall, z)
    };
    for i in 0..cuts.len() - 1 {
        let (a, b) = (cuts[i], cuts[i + 1]);
        let mid = Vec3::new(0.0, 0.0, (a.0 + b.0) / 2.0);
        for k in 0..6 {
            let stripe = s.stripes && i % 2 == 1;
            let c = if stripe { fin } else if k < 3 { back } else { belly };
            let glow = g.glow;
            if stripe && s.glow > 0.0 {
                g.glow = s.glow;
            }
            g.quad([ring(a, k), ring(a, k + 1), ring(b, k + 1), ring(b, k)], mid, c);
            g.glow = glow;
        }
    }
    if s.glow > 0.0 {
        g.glow = s.glow;
    }
    let t = s.tall;
    for up in [1.0f32, -1.0] {
        // Хвост и плавники.
        g.tri([Vec3::new(0.0, 0.0, 0.28), Vec3::new(0.0, up * 0.34 * t.max(0.4), 0.5), Vec3::new(0.0, up * 0.04, 0.42)], Vec3::X * -1.0, fin);
        g.tri([Vec3::new(0.0, up * 0.46 * t, -0.15), Vec3::new(0.0, up * 0.75 * t, 0.12), Vec3::new(0.0, up * 0.36 * t, 0.15)], Vec3::X * -1.0, fin);
        // Глаз.
        let eye = Vec3::new(up * 0.085, 0.08 * t, -0.36);
        g.glow = 0.0;
        g.cuboid(eye, Vec3::splat(0.022), Quat::IDENTITY, [0.05, 0.05, 0.08]);
        g.glow = if s.glow > 0.0 { s.glow } else { 0.0 };
    }
    g.weigh(|p| [((p.z + 0.35) / 0.85).clamp(0.0, 1.0), 0.0]);
    g.build(0.0).0
}

pub fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>) {
    commands.insert_resource(FishMeshes(FISH.iter().map(|s| meshes.add(fish_mesh(s))).collect()));
    for s in &FISH {
        debug!("рыба мира: {} ({})", s.id(), s.name());
    }
}

/// Шаг стаи. `threat` — откуда уплывать. Чистая логика, проверяется тестом.
pub fn step(shoal: &mut Shoal, sea: &dyn Sea, threat: Option<Vec3>, dt: f32, time: f32, r: &mut Rng) {
    let s = &FISH[shoal.kind];
    // Якорь гуляет внутри воды, перед мелью разворачивается.
    shoal.heading += (r.next() - 0.5) * 1.6 * dt;
    let dir = Vec3::new(shoal.heading.sin(), 0.0, shoal.heading.cos());
    let next = shoal.anchor + dir * s.speed * 0.5 * dt;
    let ahead = shoal.anchor + dir * 2.5;
    if let (Some((lo, hi)), true) = (sea.span(next.x, next.z), sea.span(ahead.x, ahead.z).is_some_and(|(lo, hi)| hi - lo > 0.4)) {
        let y = (next.y + (time * 0.13 + shoal.heading).sin() * 0.15 * dt).clamp(lo, hi);
        shoal.anchor = Vec3::new(next.x, y, next.z);
    } else {
        shoal.heading += 2.2 * dt;
    }
    let n = shoal.fish.len();
    let mean = shoal.fish.iter().map(|f| f.vel).sum::<Vec3>() / n.max(1) as f32;
    for k in 0..n {
        let f = shoal.fish[k];
        let to = shoal.anchor - f.pos;
        let mut steer = to * 0.45 + (mean - f.vel) * 0.5;
        for (j, o) in shoal.fish.iter().enumerate() {
            let v = f.pos - o.pos;
            let d = v.length();
            let want = s.size * 1.9;
            if j != k && d < want {
                steer += v.normalize_or(Vec3::X) * (want - d) / want * 3.0;
            }
        }
        let w = f.wander + (r.next() - 0.5) * 6.0 * dt;
        steer += Vec3::new(w.sin(), (time * 0.7 + w).sin() * 0.25, w.cos()) * 0.5;
        let mut fast = s.speed;
        if let Some(t) = threat {
            let away = f.pos - t;
            if away.length() < FISH_FLEE {
                steer += away.normalize_or(Vec3::X) * 7.0;
                fast *= 2.4;
            }
        }
        // Впереди не вода — отворачиваем к якорю и по высоте.
        let look = f.pos + f.vel.normalize_or(Vec3::Z) * 0.8;
        if !sea.fits(look) {
            match sea.span(look.x, look.z) {
                Some((lo, hi)) => steer.y += ((lo + hi) / 2.0 - f.pos.y) * 6.0,
                None => steer += to.normalize_or(Vec3::Z) * 6.0 - f.vel * 2.0,
            }
        }
        let mut vel = f.vel + steer * dt * 1.6;
        vel.y *= 1.0 - (1.5 * dt).min(1.0);
        vel = vel.clamp_length(s.speed * 0.35, fast);
        let next = f.pos + vel * dt;
        let f = &mut shoal.fish[k];
        f.wander = w;
        // Жёсткая гарантия: новое место — вода, иначе остаёмся на последнем хорошем.
        if sea.fits(next) {
            f.pos = next;
            f.vel = vel;
        } else if let Some((lo, hi)) = sea.span(next.x, next.z) {
            f.pos = Vec3::new(next.x, next.y.clamp(lo, hi), next.z);
            f.vel = Vec3::new(vel.x, -vel.y * 0.3, vel.z);
        } else {
            f.vel = Vec3::new(-vel.x, vel.y, -vel.z);
            // Насыпали дно под рыбой: поднимаем, пока есть вода.
            if let Some((lo, hi)) = sea.span(f.pos.x, f.pos.z) {
                f.pos.y = f.pos.y.clamp(lo, hi);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn update(
    mut commands: Commands,
    time: Res<Time>,
    cam: Query<&GlobalTransform, With<PlayerCamera>>,
    obstacles: Res<Obstacles>,
    (meshes, mats): (Res<FishMeshes>, Res<UwMats>),
    mut shoals: ResMut<Shoals>,
    mut tfs: Query<&mut Transform, With<MeshTag>>,
    mut dice: ResMut<super::interact::Dice>,
    mut frame: Local<u32>,
    mut stats: ResMut<Stats>,
) {
    let Ok(cam) = cam.single() else { return };
    let eye = cam.translation();
    let sea = World(&obstacles);
    let (dt, now) = (time.delta_secs(), time.elapsed_secs());
    *frame = frame.wrapping_add(1);
    let r = &mut dice.0;

    shoals.list.retain(|s| {
        // Далеко или воды больше нет (выкопали, насыпали) — пропадает.
        let keep = s.anchor.distance(eye) < FISH_DESPAWN;
        if !keep {
            for f in &s.fish {
                commands.entity(f.entity).despawn();
            }
        }
        keep
    });
    for (k, s) in shoals.list.iter_mut().enumerate() {
        s.fish.retain(|f| {
            let wet = sea.span(f.pos.x, f.pos.z).is_some();
            if !wet {
                commands.entity(f.entity).despawn();
            }
            wet
        });
        s.lag += dt;
        let far = s.anchor.distance(eye) > FISH_FAR;
        if far && !(*frame + k as u32).is_multiple_of(4) {
            continue;
        }
        let d = std::mem::take(&mut s.lag).min(0.12);
        step(s, &sea, Some(eye), d, now, r);
        let size = FISH[s.kind].size;
        for f in &s.fish {
            if let Ok(mut tf) = tfs.get_mut(f.entity) {
                let look = Vec3::new(f.vel.x, f.vel.y * 0.5, f.vel.z).normalize_or(Vec3::NEG_Z);
                let rot = Transform::default().looking_to(look, Vec3::Y).rotation;
                tf.translation = f.pos;
                tf.rotation = tf.rotation.slerp(rot, (d * 7.0).min(1.0));
                tf.scale = Vec3::splat(size);
            }
        }
    }
    shoals.list.retain(|s| !s.fish.is_empty());
    let alive = shoals.count();
    stats.fish = alive;

    shoals.wait -= dt;
    if shoals.wait > 0.0 || alive + 4 > FISH_CAP {
        return;
    }
    shoals.wait = 0.8;
    let kind = [0, 0, 1, 1, 2][(r.next() * 5.0) as usize % 5];
    let s = &FISH[kind];
    let at = eye.xz() + Vec2::from_angle(r.range(0.0, TAU)) * r.range(FISH_SPAWN.0, FISH_SPAWN.1);
    let Some((lo, hi)) = sea.span(at.x, at.y) else { return };
    if r.next() > band_weight(hi - lo + FISH_FLOOR + FISH_TOP, at.x, at.y, terrain::world_seed(), &s.bands) {
        return;
    }
    let anchor = Vec3::new(at.x, r.range(lo, hi), at.y);
    let n = (s.school.0 + (r.next() * (s.school.1 - s.school.0 + 1) as f32) as u32).min(s.school.1);
    let mut shoal = Shoal { kind, anchor, heading: r.range(0.0, TAU), fish: Vec::new(), lag: 0.0 };
    for k in 0..n.min((FISH_CAP - alive) as u32) {
        let p = anchor + Vec3::new(r.range(-1.0, 1.0), r.range(-0.4, 0.4), r.range(-1.0, 1.0)) * s.size * 4.0;
        if !sea.fits(p) {
            continue;
        }
        let vel = Vec3::new(shoal.heading.sin(), 0.0, shoal.heading.cos()) * s.speed;
        let entity = commands
            .spawn((
                UwPiece,
                Mesh3d(meshes.0[kind].clone()),
                MeshMaterial3d(mats.0[3].clone()),
                MeshTag::new((r.next() * 100_000.0) as u32 + k),
                Transform::from_translation(p).looking_to(vel, Vec3::Y).with_scale(Vec3::splat(s.size)),
                NotShadowCaster,
            ))
            .id();
        shoal.fish.push(Fish { pos: p, vel, wander: r.range(0.0, TAU), entity });
    }
    if !shoal.fish.is_empty() {
        shoals.list.push(shoal);
    }
}

/// Для тестов: стая без мира.
#[cfg(test)]
fn test_shoal(kind: usize, sea: &dyn Sea, anchor: Vec3, r: &mut Rng) -> Shoal {
    let mut s = Shoal { kind, anchor, heading: 0.0, fish: Vec::new(), lag: 0.0 };
    for _ in 0..FISH[kind].school.1 {
        let p = anchor + Vec3::new(r.range(-0.5, 0.5), 0.0, r.range(-0.5, 0.5));
        if sea.fits(p) {
            s.fish.push(Fish { pos: p, vel: Vec3::X, wander: r.next(), entity: Entity::PLACEHOLDER });
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::super::placement::rng;
    use super::*;

    /// Неровный водоём с островом и стенкой.
    struct Pool;
    impl Sea for Pool {
        fn span(&self, x: f32, z: f32) -> Option<(f32, f32)> {
            let island = Vec2::new(x - 4.0, z).length() < 1.5;
            if x.abs() > 9.0 || z.abs() > 7.0 || island {
                return None;
            }
            let lo = (x * 0.7).sin() + (z * 0.5).cos() * 0.8;
            (lo < 3.0).then_some((lo, 3.0))
        }
    }

    #[test]
    fn fish_never_leave_water() {
        for kind in 0..FISH.len() {
            let mut r = rng(&[kind as u64]);
            let mut s = test_shoal(kind, &Pool, Vec3::new(-2.0, 2.5, 0.0), &mut r);
            assert!(!s.fish.is_empty());
            for k in 0..10_000 {
                let t = k as f32 * 0.05;
                // Игрок гоняет стаю по водоёму.
                let threat = Vec3::new((t * 0.3).sin() * 8.0, 2.0, (t * 0.21).cos() * 6.0);
                step(&mut s, &Pool, Some(threat), 0.05, t, &mut r);
                for f in &s.fish {
                    assert!(Pool.fits(f.pos) && f.pos.is_finite(), "шаг {k}: {:?}", f.pos);
                }
                assert!(Pool.span(s.anchor.x, s.anchor.z).is_some());
            }
        }
    }

    #[test]
    fn ids_are_stable() {
        let ids: Vec<&str> = FISH.iter().map(FishSpecies::id).collect();
        assert_eq!(ids, ["sardine", "angelfish", "moonfish"]);
    }
}
