//! Частицы воздуха и воды вокруг игрока (Update 5, этап 6): днём пыльца, ночью светлячки, в море взвесь.
//!
//! Состояния у частиц нет: место — чистая функция времени, завёрнутая в коробку вокруг камеры, поэтому
//! они ниоткуда не вылетают и не пропадают на ходу (у края коробки размер сходит к нулю). Смена вида —
//! через ноль: старые гаснут, потом проступают новые. В Дюнах, под землёй и на «низком» свете их нет.

use crate::player::PlayerCamera;
use crate::sky::SkyState;
use crate::water::{Underwater, WATER_Y};
use crate::world::terrain;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use std::f32::consts::TAU;

const COUNT: usize = 150;
/// Светлячков меньше: они яркие.
const FIREFLIES: usize = 110;
/// Половина коробки вокруг камеры, м: по горизонтали и по вертикали (в воде).
const REACH: f32 = 11.0;
/// Дальше этого частица не мельчает: иначе она меньше пикселя картинки и мигает.
const KEEP: f32 = 4.0;
const REACH_Y: f32 = 5.0;
/// Секунд на проявление и угасание.
const FADE: f32 = 2.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Pollen,
    Firefly,
    Plankton,
}

impl Kind {
    fn radius(self) -> f32 {
        match self {
            Kind::Pollen => 0.024,
            Kind::Firefly => 0.038,
            Kind::Plankton => 0.024,
        }
    }

    fn count(self) -> usize {
        if self == Kind::Firefly { FIREFLIES } else { COUNT }
    }
}

#[derive(Component)]
struct Mote(usize);

#[derive(Resource)]
struct MoteMats([Handle<StandardMaterial>; 3]);

/// Какие частицы здесь уместны.
fn wanted(eye: Vec3, day: f32, underwater: bool) -> Option<Kind> {
    if underwater {
        return (!crate::seacave::inside(eye) && day > 0.15).then_some(Kind::Plankton);
    }
    if eye.y < crate::camp::mine::MINE_TOP || terrain::biome_at(eye.x, eye.z) == terrain::Biome::Dunes || crate::sector::in_hq(eye) || crate::structures::king::peaceful(eye) {
        return None;
    }
    if day > 0.55 {
        Some(Kind::Pollen)
    } else if day < 0.12 {
        Some(Kind::Firefly)
    } else {
        None
    }
}

fn hash(i: usize, k: f32) -> f32 {
    ((i as f32 * 12.9898 + k * 78.233).sin() * 43758.547).fract().abs()
}

/// Завернуть `v` в −r..r.
fn wrap(v: f32, r: f32) -> f32 {
    (v + r).rem_euclid(2.0 * r) - r
}

/// Место частицы `i` в момент `t` и её доля размера. Высота над землёй — `up`, в воде — от камеры.
fn place(kind: Kind, i: usize, t: f32, eye: Vec3) -> (Vec3, f32) {
    let h = |k: f32| hash(i, k);
    let (slow, sway) = match kind {
        Kind::Pollen => (0.16, 0.35),
        Kind::Firefly => (0.10, 1.1),
        Kind::Plankton => (0.07, 0.25),
    };
    let w = |k: f32| (t * (0.25 + 0.35 * h(k)) + h(k + 1.0) * TAU).sin() * sway;
    let x = wrap(h(1.0) * 2.0 * REACH + t * slow + w(2.0) - eye.x, REACH);
    let z = wrap(h(4.0) * 2.0 * REACH + t * slow * 0.6 + w(5.0) - eye.z, REACH);
    let edge = 1.0 - ((x * x + z * z).sqrt() / REACH).powi(3).min(1.0);
    if kind == Kind::Plankton {
        let y = wrap(h(7.0) * 2.0 * REACH_Y - t * 0.05 + w(8.0) - eye.y, REACH_Y);
        return (Vec3::new(eye.x + x, eye.y + y, eye.z + z), edge * (1.0 - (y.abs() / REACH_Y).powi(3)));
    }
    // Над землёй: светлячки ниже, у травы.
    let top = if kind == Kind::Firefly { 1.5 } else { 3.2 };
    let up = 0.35 + (0.5 + 0.5 * (t * 0.11 * (0.6 + h(9.0)) + h(10.0) * TAU).sin()) * top;
    // Светлячок мигает: долгая тьма, мягкая вспышка.
    let glow = if kind == Kind::Firefly { (t * (0.5 + 0.5 * h(11.0)) + h(12.0) * TAU).sin().max(0.0).sqrt() } else { 1.0 };
    (Vec3::new(eye.x + x, up, eye.z + z), edge * glow)
}

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    // Blend: не пишут глубину, иначе вокруг каждой дрожали бы тени в углах (`near_pixels`).
    let mut mat = |c: LinearRgba| materials.add(StandardMaterial { base_color: c.into(), unlit: true, alpha_mode: AlphaMode::Blend, ..default() });
    let mats = [mat(LinearRgba::new(1.0, 0.92, 0.62, 0.6)), mat(LinearRgba::new(1.9, 3.8, 0.25, 1.0)), mat(LinearRgba::new(0.62, 0.95, 0.92, 0.4))];
    let Ok(ball) = Sphere::new(1.0).mesh().ico(1) else {
        return;
    };
    let ball = meshes.add(ball);
    for i in 0..COUNT {
        commands.spawn((Mote(i), Mesh3d(ball.clone()), MeshMaterial3d(mats[0].clone()), Transform::from_scale(Vec3::ZERO), Visibility::Hidden, NotShadowCaster));
    }
    commands.insert_resource(MoteMats(mats));
}

/// Что показано сейчас и насколько проявилось.
#[derive(Default)]
struct Shown {
    kind: Option<Kind>,
    amount: f32,
}

#[allow(clippy::too_many_arguments)]
fn drift(
    time: Res<Time>,
    sky: Res<SkyState>,
    under: Res<Underwater>,
    settings: Res<crate::save::Settings>,
    mats: Option<Res<MoteMats>>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    mut s: Local<Shown>,
    mut q: Query<(&Mote, &mut Transform, &mut Visibility, &mut MeshMaterial3d<StandardMaterial>)>,
) {
    let (Some(mats), Ok(cam)) = (mats, camera.single()) else {
        return;
    };
    let eye = cam.translation();
    let on = crate::light_fx::quality(Some(&settings)) > crate::light_fx::Quality::Low;
    let want = on.then(|| wanted(eye, sky.day, under.active())).flatten();
    // Нырок и выход из воды — сразу: взвесь в воздухе не нужна.
    let wet = |k: Option<Kind>| k == Some(Kind::Plankton);
    if s.kind.is_some() && wet(s.kind) != under.active() {
        s.amount = 0.0;
    }
    let dt = time.delta_secs() / FADE;
    let was = s.amount;
    if s.kind == want && want.is_some() {
        s.amount = (s.amount + dt).min(1.0);
    } else {
        s.amount = (s.amount - dt).max(0.0);
        if s.amount <= 0.0 {
            s.kind = want;
        }
    }
    let Some(kind) = s.kind.filter(|_| s.amount > 0.0) else {
        if was > 0.0 {
            q.iter_mut().for_each(|(_, _, mut v, _)| *v = Visibility::Hidden);
        }
        return;
    };
    let t = time.elapsed_secs();
    for (m, mut tf, mut vis, mut mat) in &mut q {
        let (mut at, mut k) = place(kind, m.0, t, eye);
        if m.0 >= kind.count() {
            k = 0.0;
        } else if kind == Kind::Plankton {
            if at.y > WATER_Y - 0.15 {
                k = 0.0;
            }
        } else {
            let ground = terrain::surface_y(at.x, at.z);
            at.y += ground;
            if ground < WATER_Y {
                k = 0.0;
            }
        }
        // У самых глаз пылинка была бы кляксой на весь экран.
        k *= s.amount * ((at.distance(eye) - 1.2) / 1.8).clamp(0.0, 1.0);
        vis.set_if_neq(if k > 0.02 { Visibility::Visible } else { Visibility::Hidden });
        if k > 0.02 {
            *tf = Transform::from_translation(at).with_scale(Vec3::splat(kind.radius() * k * (at.distance(eye) / KEEP).max(1.0)));
            let h = &mats.0[kind as usize];
            if mat.0 != *h {
                mat.0 = h.clone();
            }
        }
    }
}

pub struct MotesPlugin;

impl Plugin for MotesPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup).add_systems(Update, drift.run_if(crate::menu::in_world));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn motes_stay_around_the_camera_and_do_not_jump() {
        for kind in [Kind::Pollen, Kind::Firefly, Kind::Plankton] {
            for i in 0..COUNT {
                let mut eye = Vec3::new(40.0, 12.0, -70.0);
                let mut last: Option<(Vec3, f32)> = None;
                for f in 0..600 {
                    eye.x += 0.08;
                    let (p, k) = place(kind, i, f as f32 / 60.0, eye);
                    assert!((p.x - eye.x).abs() <= REACH + 1e-3 && (p.z - eye.z).abs() <= REACH + 1e-3);
                    assert!((0.0..=1.0).contains(&k));
                    if let Some((q, kq)) = last {
                        // Перескок на другую сторону коробки — только пока частицы не видно.
                        assert!(p.distance(q) < 0.2 || (k < 0.05 && kq < 0.05), "{kind:?} {i}: {q} -> {p}, {kq} {k}");
                    }
                    last = Some((p, k));
                }
            }
        }
    }
}
