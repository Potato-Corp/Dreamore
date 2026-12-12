//! Птицы в небе: только для красоты (промпт — docs/archive/QOL.md, раздел 6).
//!
//! Стая — одна сущность с мешем на 7 квадратов; строй, покачивание и взмахи считает шейдер
//! `birds.wesl`, процессор лишь двигает стаю. Погоды в игре пока нет.

use crate::camp::mine;
use crate::player::PlayerCamera;
use crate::sky::SkyState;
use crate::water::{Underwater, WATER_Y};
use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;

const WAIT: (f32, f32) = (60.0, 180.0);
const CROSS: (f32, f32) = (20.0, 40.0);
const MAX_BIRDS: usize = 7;
/// Половина пути стаи, м.
const HALF_PATH: f32 = 72.0;
/// Середина пути: в стороне от игрока и над ним, м.
const ASIDE: (f32, f32) = (58.0, 78.0);
const ABOVE: (f32, f32) = (24.0, 38.0);
/// Появление и исчезновение, с.
const FADE: f32 = 2.5;
/// Крючок чириканья, пока выключен.
const CHIRPS: bool = false;

/// Вид: размах крыльев в метрах, взмахов в секунду, цвет.
const SPECIES: [(f32, f32, [f32; 3]); 3] = [(4.8, 1.3, [0.22, 0.25, 0.33]), (3.6, 2.2, [0.12, 0.13, 0.18]), (5.6, 0.8, [0.30, 0.26, 0.27])];

struct Rng(u64);

impl Rng {
    fn range(&mut self, (a, b): (f32, f32)) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        a + (b - a) * ((self.0 >> 40) as f32 / (1u64 << 24) as f32)
    }
}

/// Когда лететь следующей стае. Время идёт, только пока птиц вообще можно увидеть.
struct Schedule {
    left: f32,
    rng: Rng,
}

impl Schedule {
    fn new(seed: u64) -> Self {
        let mut rng = Rng(seed | 1);
        Self { left: rng.range(WAIT), rng }
    }

    fn tick(&mut self, dt: f32, allowed: bool, alive: bool) -> bool {
        if !allowed || alive {
            return false;
        }
        self.left -= dt;
        if self.left > 0.0 {
            return false;
        }
        self.left = self.rng.range(WAIT);
        true
    }
}

/// Полёт стаи.
#[derive(Clone, Copy, Debug)]
struct Flight {
    mid: Vec3,
    dir: Vec3,
    secs: f32,
    t: f32,
    count: usize,
    species: usize,
    v_shape: bool,
    seed: f32,
}

impl Flight {
    /// Стая пересекает то, куда смотрит игрок.
    fn new(rng: &mut Rng, eye: Vec3, look: Vec3) -> Self {
        let yaw = look.x.atan2(look.z) + rng.range((-0.5, 0.5));
        let toward = Vec3::new(yaw.sin(), 0.0, yaw.cos());
        let side = if rng.range((0.0, 1.0)) < 0.5 { 1.0 } else { -1.0 };
        let turn = rng.range((-0.25, 0.25));
        Self {
            mid: eye + toward * rng.range(ASIDE) + Vec3::Y * rng.range(ABOVE),
            dir: Quat::from_rotation_y(turn) * toward.cross(Vec3::Y) * side,
            secs: rng.range(CROSS),
            t: 0.0,
            count: 2 + (rng.range((0.0, 6.0)) as usize).min(MAX_BIRDS - 2),
            species: (rng.range((0.0, 3.0)) as usize).min(2),
            v_shape: rng.range((0.0, 1.0)) < 0.6,
            seed: rng.range((0.0, 100.0)),
        }
    }

    fn pos(&self) -> Vec3 {
        self.mid + self.dir * HALF_PATH * (self.t / self.secs * 2.0 - 1.0)
    }

    fn alpha(&self) -> f32 {
        (self.t / FADE).min((self.secs - self.t) / FADE).clamp(0.0, 1.0)
    }
}

/// Птиц можно пустить: день, игрок наверху и не под водой.
fn allowed(sky: &SkyState, eye: Vec3, under: bool) -> bool {
    sky.day > 0.6 && sky.sun_height > 0.0 && eye.y > WATER_Y - 1.0 && !under
}

#[derive(Asset, AsBindGroup, TypePath, Clone, Debug, Default)]
pub struct BirdMaterial {
    /// Цвет и видимость (0..1).
    #[uniform(0)]
    color: Vec4,
    /// Направление (x, z), клин или волна, зерно.
    #[uniform(1)]
    flight: Vec4,
    /// Сколько птиц, размах, взмахов в секунду.
    #[uniform(2)]
    look: Vec4,
    /// Цвет дымки.
    #[uniform(3)]
    haze: Vec4,
}

impl Material for BirdMaterial {
    fn vertex_shader() -> ShaderRef {
        "shaders/birds.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/birds.wesl".into()
    }
    fn enable_prepass() -> bool {
        false
    }
    fn enable_shadows() -> bool {
        false
    }
}

#[derive(Component)]
struct Flock;

#[derive(Resource)]
struct Birds {
    schedule: Schedule,
    flight: Option<Flight>,
    mat: Handle<BirdMaterial>,
    /// Стая по команде /birds.
    forced: bool,
}

/// В вершине: угол квадрата (x, y) и номер птицы (z).
fn mesh() -> Mesh {
    let (mut pos, mut uv, mut idx) = (Vec::new(), Vec::new(), Vec::new());
    for i in 0..MAX_BIRDS {
        let b = pos.len() as u32;
        for (x, y) in [(0.0, 1.0), (1.0, 1.0), (1.0, 0.0), (0.0, 0.0)] {
            pos.push([x - 0.5, 0.5 - y, i as f32]);
            uv.push([x, y]);
        }
        idx.extend([b, b + 1, b + 2, b, b + 2, b + 3]);
    }
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_indices(Indices::U32(idx))
}

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<BirdMaterial>>) {
    let mat = mats.add(BirdMaterial::default());
    commands.spawn((Flock, Mesh3d(meshes.add(mesh())), MeshMaterial3d(mat.clone()), Transform::default(), Visibility::Hidden, NotShadowCaster, NoFrustumCulling));
    let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64);
    commands.insert_resource(Birds { schedule: Schedule::new(seed), flight: None, mat, forced: false });
}

/// Отладка: /birds — пустить стаю сейчас (Numpad 0–9 почти весь занят).
fn debug_cmd(mut cmds: MessageReader<crate::chat::ChatCommand>, mut birds: ResMut<Birds>) {
    if cmds.read().any(|c| c.0.trim() == "birds" || crate::critters::summon_living(&c.0).is_some_and(|(n, _)| n == "birds")) {
        birds.forced = true;
    }
}

#[allow(clippy::too_many_arguments)]
fn fly(
    time: Res<Time>,
    screen: Res<crate::menu::Screen>,
    cycle: Res<crate::sky::DayCycle>,
    sky: Res<SkyState>,
    under: Res<Underwater>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    mut birds: ResMut<Birds>,
    mut mats: ResMut<Assets<BirdMaterial>>,
    mut flock: Query<(&mut Transform, &mut Visibility), With<Flock>>,
    mut sounds: MessageWriter<crate::ui_skin::UiSound>,
    dead_zone: Res<crate::dunes::zone::DeadZone>,
) {
    use crate::menu::Screen;
    let (Ok(cam), Ok((mut tf, mut vis))) = (camera.single(), flock.single_mut()) else {
        return;
    };
    let eye = cam.translation();
    let b = &mut *birds;
    // Пауза и главное меню.
    if *screen != Screen::Playing {
        if matches!(*screen, Screen::Main | Screen::Worlds | Screen::Create) {
            b.flight = None;
            vis.set_if_neq(Visibility::Hidden);
        }
        return;
    }
    let dt = if cycle.frozen && cycle.run <= 0.0 { 0.0 } else { time.delta_secs() };
    // В мёртвой зоне Дюн фауны нет.
    let ok = allowed(&sky, eye, under.active()) && dead_zone.fauna_allowed();
    let forced = std::mem::take(&mut b.forced) && b.flight.is_none();
    if b.schedule.tick(dt, ok, b.flight.is_some()) || forced {
        let f = Flight::new(&mut b.schedule.rng, eye, cam.forward().as_vec3());
        debug!("птицы: стая из {}, вид {}, {:.0} с", f.count, f.species, f.secs);
        if CHIRPS {
            sounds.write(crate::ui_skin::UiSound("chirp"));
        }
        b.flight = Some(f);
        crate::sound::play_here(crate::sound::SfxId::Birds);
    }
    if let Some(f) = &mut b.flight {
        // Ещё раз кричат на середине пролёта.
        if f.t < f.secs * 0.5 && f.t + dt >= f.secs * 0.5 {
            crate::sound::play_here(crate::sound::SfxId::Birds);
        }
        f.t += dt;
        if f.t >= f.secs || eye.y < mine::MINE_TOP {
            b.flight = None;
        }
    }
    let Some(f) = b.flight else {
        vis.set_if_neq(Visibility::Hidden);
        return;
    };
    vis.set_if_neq(Visibility::Inherited);
    tf.translation = f.pos();
    if let Some(mut m) = mats.get_mut(&b.mat) {
        let (span, flap, color) = SPECIES[f.species];
        let lin = |c: [f32; 3]| Vec4::from_array(crate::sky::linear(c));
        // К вечеру силуэты темнеют вместе с небом.
        let dim = 0.35 + 0.65 * sky.day;
        m.color = (lin(color) * dim).truncate().extend(f.alpha());
        m.flight = Vec4::new(f.dir.x, f.dir.z, f32::from(u8::from(f.v_shape)), f.seed);
        m.look = Vec4::new(f.count as f32, span, flap, 0.0);
        m.haze = lin(crate::sky::mix3(sky.horizon, sky.top, 0.4));
    }
}

pub struct BirdsPlugin;

impl Plugin for BirdsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<BirdMaterial>::default()).add_systems(Startup, setup).add_systems(Update, (debug_cmd, fly).chain());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sky::{DAY_SECS, sky_state};

    #[test]
    fn interval_bounds_and_one_flock() {
        let mut s = Schedule::new(77);
        let mut waits = Vec::new();
        let mut t = 0.0;
        for _ in 0..60_000 {
            t += 0.5;
            if s.tick(0.5, true, false) {
                waits.push(t);
                t = 0.0;
            }
        }
        assert!(waits.len() > 100);
        assert!(waits.iter().all(|w| (WAIT.0 - 0.5..=WAIT.1 + 0.5).contains(w)));
        // Пока стая летит или нельзя, новой нет.
        assert!((0..10_000).all(|_| !s.tick(1.0, true, true)));
        assert!((0..10_000).all(|_| !s.tick(1.0, false, false)));
    }

    #[test]
    fn only_by_day_on_the_surface() {
        let up = Vec3::new(0.0, WATER_Y + 4.0, 0.0);
        let noon = sky_state(DAY_SECS * 0.5);
        assert!(allowed(&noon, up, false));
        assert!(!allowed(&noon, up, true));
        assert!(!allowed(&noon, Vec3::Y * (mine::MINE_TOP - 2.0), false));
        assert!(!allowed(&sky_state(DAY_SECS + 300.0), up, false));
    }

    #[test]
    fn flights_stay_high_and_far() {
        let mut rng = Rng(12345);
        for _ in 0..500 {
            let mut f = Flight::new(&mut rng, Vec3::ZERO, Vec3::NEG_Z);
            assert!((2..=MAX_BIRDS).contains(&f.count) && f.species < SPECIES.len());
            assert!((CROSS.0..=CROSS.1).contains(&f.secs));
            assert!(f.mid.z < 0.0, "середина пути перед игроком");
            for k in 0..=20 {
                f.t = f.secs * k as f32 / 20.0;
                let d = f.pos().length();
                assert!((60.0..=125.0).contains(&d), "{d}");
            }
            assert!(f.alpha() < 1e-4);
        }
    }
}
