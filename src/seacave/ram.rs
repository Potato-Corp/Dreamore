//! Рыба-таран (этап C, docs/archive/UNDERWATER_TUNNELS.md): в одном зале каждой системы гнездо
//! из оранжево-красных лепестков. Игрок подплыл — гнездо раскрывается, бежево-красная рыба
//! поднимается, висит и целится, потом кидается по прямой костяным тараном вперёд.
//! Попала — урон и отброс, рыба тормозит, разворачивается к игроку и кидается снова.
//! Промахнулась — бьётся о стену, оглушена и снова целится. Пока игрок рядом, она в гнездо
//! не возвращается. Увернулся дважды — на третьем промахе разбивается о стену насмерть.
//! Ушёл далеко — рыба плывёт в гнездо и закрывается. В гнезде место под находку (`NestFind`).
//! Свой вид, от Subnautica взята только идея поведения.

use std::collections::HashSet;

use bevy::light::NotShadowCaster;
use bevy::prelude::*;

use super::plan::{Cave, Rng};
use super::ram_look::{self, FishRig, FxAssets, FxSeed, Pose, Spawner};
use super::{caves, flora};
use crate::camera_shake::CameraShake;
use crate::player::{Player, PlayerCamera};
use crate::survival::{Damage, DamageCause};
use crate::world::terrain;

/// С какого расстояния (м) гнездо замечает игрока.
pub const WAKE: f32 = 10.0;
/// Дальше этого рыба теряет игрока и прячется.
pub const FORGET: f32 = 26.0;
/// Сколько раскрывается гнездо и поднимается рыба, с.
const OPEN_T: f32 = 1.2;
/// Сколько висит и целится перед броском, с (последние `TELL_T` — подаётся назад).
pub const AIM_T: f32 = 1.5;
const TELL_T: f32 = 0.45;
/// После попадания: сколько тормозит и разворачивается, с.
const RECOVER_T: f32 = 0.75;
/// Прицел перед повторным броском (без подъёма из гнезда), с.
const REAIM_T: f32 = 0.85;
/// Скорость броска и возвращения, м/с.
pub const SPEED: f32 = 14.0;
const BACK_SPEED: f32 = 5.0;
/// Оглушение после удара о стену, с.
const STUN_T: f32 = 1.4;
/// Бросок не длиннее этого, м.
const MAX_RUN: f32 = 40.0;
/// Высота, на которой рыба висит над гнездом, м.
const HOVER: f32 = 2.6;
/// Нос (лоб тарана) впереди центра рыбы, м.
const NOSE: f32 = ram_look::RAM_TIP;
/// Урон за попадание и сила отброса.
pub const HURT: f32 = 20.0;
const KNOCK: f32 = 9.0;
/// Сколько раз надо увернуться, чтобы следующий промах стал последним.
pub const DODGES_TO_BREAK: u8 = 2;

/// Что делает рыба.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    /// В закрытом гнезде.
    Sleep,
    /// Гнездо раскрывается, рыба поднимается (прошло секунд).
    Wake(f32),
    /// Висит и целится.
    Aim(f32),
    /// Летит по прямой.
    Charge { dir: Vec3, run: f32 },
    /// Попала: по инерции проносится дальше, тормозит и разворачивается к игроку.
    Recover { t: f32, vel: Vec3 },
    /// Ударилась о стену.
    Stunned(f32),
    /// Плывёт на место над гнездом.
    Back,
    /// Опускается в гнездо, оно закрывается.
    Close(f32),
    /// Разбилась.
    Broken,
}

/// Состояние рыбы без Bevy: его гоняют тесты.
#[derive(Clone, Copy, Debug)]
pub struct Ram {
    pub phase: Phase,
    pub pos: Vec3,
    /// Куда смотрит нос.
    pub facing: Vec3,
    /// Место в гнезде и над ним.
    pub home: Vec3,
    pub hover: Vec3,
    /// Сколько раз игрок увернулся.
    pub dodges: u8,
    /// Живёт в гнезде (призванная командой — нет: в «гнезде» её видно).
    pub nested: bool,
}

/// Что случилось за шаг.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    None,
    /// Попала в игрока, летела в сторону `dir`.
    Hit(Vec3),
    /// Ударилась о стену, жива.
    Bump,
    /// Разбилась о стену.
    Crash,
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Расстояние от точки до тела игрока (отрезок от щиколоток до макушки).
fn to_body(p: Vec3, feet: Vec3) -> f32 {
    let a = feet + Vec3::Y * 0.25;
    let b = feet + Vec3::Y * 1.55;
    let t = ((p - a).dot(b - a) / (b - a).length_squared()).clamp(0.0, 1.0);
    p.distance(a + (b - a) * t)
}

/// Центр тела игрока: туда целится рыба.
fn chest(feet: Vec3) -> Vec3 {
    feet + Vec3::Y * 1.0
}

impl Ram {
    pub fn new(home: Vec3) -> Self {
        Ram {
            phase: Phase::Sleep,
            pos: home,
            facing: Vec3::NEG_Z,
            home,
            hover: home + Vec3::Y * HOVER,
            dodges: 0,
            nested: true,
        }
    }

    /// Насколько раскрыто гнездо, 0..1.
    pub fn open(&self) -> f32 {
        match self.phase {
            Phase::Sleep => 0.0,
            Phase::Wake(t) => smooth(t / OPEN_T),
            Phase::Close(t) => 1.0 - smooth(t / OPEN_T),
            _ => 1.0,
        }
    }

    /// Рыбу видно (в закрытом гнезде её нет).
    pub fn visible(&self) -> bool {
        match self.phase {
            Phase::Broken => false,
            Phase::Sleep => !self.nested,
            _ => true,
        }
    }

    /// Насколько сильно подаётся назад перед броском, 0..1.
    pub fn tell(&self) -> f32 {
        match self.phase {
            Phase::Aim(t) => ((t - (AIM_T - TELL_T)) / TELL_T).clamp(0.0, 1.0),
            _ => 0.0,
        }
    }

    fn turn_to(&mut self, want: Vec3, rate: f32) {
        let want = want.normalize_or_zero();
        if want != Vec3::ZERO {
            self.facing = self
                .facing
                .lerp(want, rate.clamp(0.0, 1.0))
                .normalize_or(want);
        }
    }

    /// Следующая атака: игрок рядом — короткий прицел и бросок, нет — домой.
    fn again(&self, near: Option<Vec3>) -> Phase {
        if near.is_some() {
            Phase::Aim(AIM_T - REAIM_T)
        } else {
            Phase::Back
        }
    }

    /// Шаг на `dt` секунд. `feet` — ноги игрока, если он в этой системе туннелей под дном.
    /// `solid` — камень в точке.
    pub fn step(&mut self, dt: f32, feet: Option<Vec3>, solid: &impl Fn(Vec3) -> bool) -> Event {
        let near = feet.filter(|f| chest(*f).distance(self.home) < FORGET);
        match self.phase {
            Phase::Sleep => {
                self.pos = self.home;
                if near.is_some_and(|f| chest(f).distance(self.home) < WAKE) {
                    self.phase = Phase::Wake(0.0);
                }
            }
            Phase::Wake(t) => {
                let t = t + dt;
                self.pos = self.home.lerp(self.hover, smooth(t / OPEN_T));
                if let Some(f) = near {
                    self.turn_to(chest(f) - self.pos, 3.0 * dt);
                }
                self.phase = if t >= OPEN_T {
                    Phase::Aim(0.0)
                } else {
                    Phase::Wake(t)
                };
            }
            Phase::Aim(t) => {
                let Some(f) = near else {
                    self.phase = Phase::Back;
                    return Event::None;
                };
                let t = t + dt;
                self.turn_to(chest(f) - self.pos, 6.0 * dt);
                // Висит на месте, чуть отходит назад от игрока, если тот вплотную.
                let to = chest(f) - self.pos;
                if to.length() < 2.5 && !solid(self.pos - to.normalize_or_zero() * (NOSE + 0.6)) {
                    self.pos -= to.normalize_or_zero() * 1.5 * dt;
                }
                if t >= AIM_T {
                    // Цель берётся в момент броска: кто сдвинулся вбок, тот увернулся.
                    let dir = (chest(f) - self.pos).normalize_or(self.facing);
                    self.facing = dir;
                    self.phase = Phase::Charge { dir, run: 0.0 };
                } else {
                    self.phase = Phase::Aim(t);
                }
            }
            Phase::Charge { dir, run } => {
                // Мелкими шагами, чтобы не проскочить ни игрока, ни стену.
                let total = SPEED * dt;
                let n = (total / 0.1).ceil().max(1.0) as i32;
                let d = total / n as f32;
                let mut run = run;
                for _ in 0..n {
                    self.pos += dir * d;
                    run += d;
                    let nose = self.pos + dir * NOSE;
                    if let Some(f) = feet
                        && (to_body(nose, f) < 0.55 || to_body(self.pos, f) < 0.55)
                    {
                        self.phase = Phase::Recover { t: 0.0, vel: dir * SPEED * 0.45 };
                        return Event::Hit(dir);
                    }
                    if solid(nose) {
                        self.pos -= dir * 0.3;
                        if self.dodges >= DODGES_TO_BREAK {
                            self.phase = Phase::Broken;
                            return Event::Crash;
                        }
                        self.dodges += 1;
                        self.phase = Phase::Stunned(0.0);
                        return Event::Bump;
                    }
                    if run > MAX_RUN {
                        self.dodges += 1;
                        self.phase = Phase::Recover { t: 0.0, vel: dir * SPEED * 0.3 };
                        return Event::None;
                    }
                }
                self.phase = Phase::Charge { dir, run };
            }
            Phase::Recover { t, vel } => {
                let t = t + dt;
                let next = self.pos + vel * dt;
                if !solid(next + vel.normalize_or_zero() * NOSE) {
                    self.pos = next;
                }
                let vel = vel * (1.0 - 4.0 * dt).max(0.0);
                if let Some(f) = near {
                    self.turn_to(chest(f) - self.pos, 5.0 * dt);
                }
                self.phase = if t < RECOVER_T {
                    Phase::Recover { t, vel }
                } else {
                    self.again(near)
                };
            }
            Phase::Stunned(t) => {
                let t = t + dt;
                if !solid(self.pos - self.facing * 0.6) {
                    self.pos -= self.facing * 0.4 * dt;
                }
                self.phase = if t >= STUN_T {
                    self.again(near)
                } else {
                    Phase::Stunned(t)
                };
            }
            Phase::Back => {
                // Игрок ушёл — назад в гнездо. Вернулся, пока плывёт, — снова атакует.
                if let Some(f) = near
                    && chest(f).distance(self.pos) < WAKE
                {
                    self.phase = self.again(near);
                    return Event::None;
                }
                let to = self.hover - self.pos;
                if to.length() < 0.3 {
                    self.phase = Phase::Close(0.0);
                } else {
                    self.turn_to(to, 4.0 * dt);
                    self.pos += to.normalize() * (BACK_SPEED * dt).min(to.length());
                }
            }
            Phase::Close(t) => {
                let t = t + dt;
                self.pos = self.hover.lerp(self.home, smooth(t / OPEN_T));
                self.phase = if t >= OPEN_T {
                    Phase::Sleep
                } else {
                    Phase::Close(t)
                };
            }
            Phase::Broken => {}
        }
        Event::None
    }
}

// ---------- Где гнездо ----------

/// Место гнезда в системе: на полу самого большого зала без кармана, в стороне от колонн
/// и растений, с водой над ним на 3 м. `None` — подходящего места нет.
pub fn nest_spot(c: &Cave, seed: u32) -> Option<Vec3> {
    let glows = flora::place(c, seed);
    let mut halls: Vec<_> = c
        .grottos
        .iter()
        .filter(|g| !c.pockets.iter().any(|k| k.c.distance(g.c.xz()) < k.r + 1.0))
        .collect();
    halls.sort_by(|a, b| b.r.total_cmp(&a.r));
    let open = |p: Vec3| c.density(p) < -0.2;
    // Сначала строго, потом (если залы тесные) уже и прямо среди растений.
    for (ring, plants) in [(2.4, 2.2), (1.6, 0.0)] {
        for g in &halls {
            for f in [0.35, 0.5, 0.2, 0.0, 0.6] {
                for k in 0..8 {
                    let a = k as f32 * std::f32::consts::TAU / 8.0 + seed as f32 * 0.1;
                    let mut p = g.c + Vec3::new(a.cos(), 0.0, a.sin()) * g.r * f;
                    if !open(p) {
                        continue;
                    }
                    // Пол: вниз до камня.
                    let mut y = p.y;
                    while y > p.y - 15.0 && open(Vec3::new(p.x, y, p.z)) {
                        y -= 0.1;
                    }
                    if open(Vec3::new(p.x, y, p.z)) {
                        continue;
                    }
                    p.y = y + 0.1;
                    if c.under_bed(p) < 3.8 {
                        continue;
                    }
                    // Над гнездом свободно (рыба висит, лепестки раскрываются), под кольцом — камень.
                    let clear = [1.0, 2.0, 3.0, 3.6].iter().all(|&h| {
                        (0..8).all(|i| {
                            let b = i as f32 * std::f32::consts::TAU / 8.0;
                            open(p + Vec3::new(b.cos() * ring, h, b.sin() * ring))
                        }) && open(p + Vec3::Y * h)
                    });
                    let floor = (0..6).all(|i| {
                        let b = i as f32 * std::f32::consts::TAU / 6.0;
                        !open(p + Vec3::new(b.cos() * 1.1, -0.4, b.sin() * 1.1))
                    });
                    if clear && floor && !glows.iter().any(|g| g.at.distance(p) < plants) {
                        return Some(p);
                    }
                }
            }
        }
    }
    None
}

// ---------- Модели ----------

// ---------- Bevy ----------

/// Лепестков в гнезде.
const PETALS: usize = 7;

#[derive(Resource)]
struct RamAssets {
    fish: std::sync::Arc<ram_look::FishShape>,
    bowl: Handle<Mesh>,
    petal: Handle<Mesh>,
    mat: Handle<StandardMaterial>,
    petal_mat: Handle<StandardMaterial>,
    /// Обод, камешки и прочее вокруг гнезда: не светятся, цвет вершин.
    parts_mat: Handle<StandardMaterial>,
    /// Куски разбитой рыбы: бежевые и красные.
    shard_mats: [Handle<StandardMaterial>; 2],
}

/// Гнёзда текущего мира и разбитые рыбы (до перезапуска игры).
#[derive(Resource, Default)]
struct Nests {
    seed: Option<u32>,
    dead: HashSet<usize>,
}

/// Гнездо: насколько раскрыто.
#[derive(Component)]
pub struct Nest {
    open: f32,
}

/// Свет гнезда.
#[derive(Component)]
struct NestLight;

/// Лепесток гнезда: угол по кругу.
#[derive(Component)]
struct Petal(f32);

/// Место под будущую находку в гнезде (пока пусто).
#[derive(Component)]
pub struct NestFind;

/// Рыба-таран. `nest` — гнездо (призванная командой живёт без гнезда).
#[derive(Component)]
pub struct RamFish {
    pub ram: Ram,
    nest: Option<Entity>,
    cave: Option<usize>,
    wiggle: f32,
    /// Взмах плавников, рад (фаза).
    flap: f32,
}

/// Осколок разбитой рыбы.
#[derive(Component)]
struct Shard {
    vel: Vec3,
    spin: Vec3,
    age: f32,
}

pub struct RamPlugin;

impl Plugin for RamPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Nests>()
            .init_resource::<FxSeed>()
            .add_systems(Startup, setup)
            .add_systems(
                Update,
                (sync, think, (show_fish, show_nests, shards, ram_look::update_fx), summon, fx_command).chain(),
            );
    }
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    let fx = ram_look::fx_assets(&mut meshes, &mut mats, &mut images);
    commands.insert_resource(fx);
    commands.insert_resource(RamAssets {
        fish: std::sync::Arc::new(ram_look::fish_shape()),
        bowl: meshes.add(ram_look::bowl_mesh()),
        petal: meshes.add(ram_look::petal_mesh()),
        mat: mats.add(StandardMaterial {
            perceptual_roughness: 0.55,
            double_sided: true,
            cull_mode: None,
            ..default()
        }),
        // Гнездо светится само: его видно в тёмном зале издалека.
        petal_mat: mats.add(StandardMaterial {
            emissive: LinearRgba::rgb(1.1, 0.34, 0.07),
            perceptual_roughness: 0.5,
            double_sided: true,
            cull_mode: None,
            ..default()
        }),
        parts_mat: mats.add(StandardMaterial { perceptual_roughness: 0.85, double_sided: true, cull_mode: None, ..default() }),
        shard_mats: [
            mats.add(StandardMaterial { base_color: Color::srgb(0.86, 0.76, 0.60), perceptual_roughness: 0.6, ..default() }),
            mats.add(StandardMaterial { base_color: Color::srgb(0.78, 0.20, 0.14), perceptual_roughness: 0.6, ..default() }),
        ],
    });
}

/// Поворот лепестка: `a` — угол по кругу, `open` 0 — сомкнут над чашей, 1 — раскрыт наружу.
fn petal_rotation(a: f32, open: f32) -> Quat {
    let tilt = 1.05 + (-0.95 - 1.05) * open;
    Quat::from_rotation_y(a) * Quat::from_rotation_x(-tilt)
}

fn spawn_fish(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    a: &RamAssets,
    ram: Ram,
    nest: Option<Entity>,
    cave: Option<usize>,
) {
    // У каждой рыбы свой меш: его вершины гнутся каждый кадр.
    let mesh = meshes.add(a.fish.mesh.clone());
    commands
        .spawn((
            RamFish {
                ram,
                nest,
                cave,
                wiggle: 0.0,
                flap: 0.0,
            },
            FishRig { shape: a.fish.clone(), mesh: mesh.clone() },
            crate::map::MapMob { hostile: true },
            Transform::from_translation(ram.pos),
            if ram.visible() {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            },
        ))
        .with_children(|c| {
            c.spawn((
                Mesh3d(mesh),
                MeshMaterial3d(a.mat.clone()),
                Transform::IDENTITY,
                NotShadowCaster,
                // Рамку меша Bevy не пересчитывает, а хвост выходит за неё.
                bevy::camera::visibility::NoFrustumCulling,
            ));
        });
}

/// Всё, что принадлежит гнёздам прошлого мира.
type OldParts = Or<(With<Nest>, With<RamFish>, With<Shard>)>;

/// Новый мир — новые гнёзда.
fn sync(
    mut commands: Commands,
    mut nests: ResMut<Nests>,
    assets: Option<Res<RamAssets>>,
    old: Query<Entity, OldParts>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let seed = terrain::world_seed();
    let Some(a) = assets else { return };
    if nests.seed == Some(seed) {
        return;
    }
    for e in &old {
        commands.entity(e).despawn();
    }
    if nests.seed.is_some() {
        nests.dead.clear();
    }
    nests.seed = Some(seed);
    for (no, c) in super::pristine().iter().enumerate() {
        let Some(at) = nest_spot(c, seed) else {
            continue;
        };
        let mut rng = Rng::new(seed as u64 ^ (no as u64) << 8 ^ 0x4A_77);
        let turn = rng.range(0.0, std::f32::consts::TAU);
        let nest = commands
            .spawn((
                Nest { open: 0.0 },
                Transform::from_translation(at)
                    .with_rotation(Quat::from_rotation_y(turn))
                    .with_scale(Vec3::splat(ram_look::NEST_SCALE)),
                Visibility::Inherited,
            ))
            .with_children(|n| {
                n.spawn((
                    Mesh3d(a.bowl.clone()),
                    MeshMaterial3d(a.petal_mat.clone()),
                    Transform::IDENTITY,
                    NotShadowCaster,
                ));
                // Обод из веток, камешки, ракушки, косточки, водоросли и яйца вокруг чаши.
                n.spawn((
                    Mesh3d(meshes.add(ram_look::nest_parts_mesh(seed as u64 ^ no as u64))),
                    MeshMaterial3d(a.parts_mat.clone()),
                    Transform::IDENTITY,
                    NotShadowCaster,
                ));
                // Тёплый свет из гнезда: ярче, когда оно раскрыто (`show_nests`).
                n.spawn((
                    NestLight,
                    PointLight { color: Color::srgb(1.0, 0.55, 0.25), intensity: 60_000.0, range: 7.0, shadow_maps_enabled: false, ..default() },
                    Transform::from_xyz(0.0, 0.45, 0.0),
                ));
                for i in 0..PETALS {
                    let ang = i as f32 * std::f32::consts::TAU / PETALS as f32;
                    let base =
                        Vec3::new(ang.sin(), 0.0, ang.cos()) * ram_look::NEST_R + Vec3::Y * 0.12;
                    n.spawn((
                        Petal(ang),
                        Mesh3d(a.petal.clone()),
                        MeshMaterial3d(a.petal_mat.clone()),
                        Transform::from_translation(base).with_rotation(petal_rotation(ang, 0.0)),
                        NotShadowCaster,
                    ));
                }
                n.spawn((
                    NestFind,
                    Transform::from_xyz(0.0, 0.25, 0.0),
                    Visibility::Inherited,
                ));
            })
            .id();
        if !nests.dead.contains(&no) {
            spawn_fish(
                &mut commands,
                &mut meshes,
                &a,
                Ram::new(at + Vec3::Y * 0.42),
                Some(nest),
                Some(no),
            );
        }
    }
}

/// Поведение рыб: урон и отброс игроку, тряска, осколки.
#[allow(clippy::too_many_arguments)]
fn think(
    mut commands: Commands,
    time: Res<Time>,
    assets: Option<Res<RamAssets>>,
    mut nests: ResMut<Nests>,
    mut player: Query<(&Transform, &mut Player)>,
    mut fish: Query<(Entity, &mut RamFish)>,
    mut nest_q: Query<&mut Nest>,
    mut damage: MessageWriter<Damage>,
    mut shake: ResMut<CameraShake>,
    (fx, mut seed, mut mats): (Option<Res<FxAssets>>, ResMut<FxSeed>, ResMut<Assets<StandardMaterial>>),
    rules: Res<crate::rules::Rules>,
) {
    let (Some(a), Some(fx)) = (assets, fx) else { return };
    let mut sp = Spawner { commands: &mut commands, a: &fx, mats: &mut mats, seed: &mut seed };
    let Ok((ptf, mut p)) = player.single_mut() else {
        return;
    };
    let dt = time.delta_secs().min(0.05);
    let feet = ptf.translation;
    let all = caves();
    for (e, mut f) in &mut fish {
        // Игрок считается, только если он в той же системе под дном (призванная видит везде).
        // Наблюдателя рыба не видит (второй отзыв, этап D).
        let seen = !rules.spectator() && match f.cave {
            Some(no) => all
                .get(no)
                .is_some_and(|c| c.contains(chest(feet)) && c.under_bed(chest(feet)) > 0.5),
            None => true,
        };
        let cave = f.cave.and_then(|no| all.get(no));
        // Призванная без гнезда: камень туннелей или земля под ней.
        let solid = |q: Vec3| match cave {
            Some(c) => c.density(q) > 0.0,
            None => {
                super::solid(q)
                    || (!super::inside(q)
                        && q.y < terrain::node_height(q.x.round() as i32, q.z.round() as i32))
            }
        };
        let was_aiming = matches!(f.ram.phase, Phase::Aim(_));
        let ev = f.ram.step(dt, seen.then_some(feet), &solid);
        let tail = f.ram.pos - f.ram.facing * 0.7;
        if was_aiming && matches!(f.ram.phase, Phase::Charge { .. }) {
            sp.dash(tail, f.ram.facing);
        } else if matches!(f.ram.phase, Phase::Charge { .. }) {
            // Пузырьковый след за хвостом во время броска.
            sp.trail(tail, f.ram.facing);
        }
        let (wave, flap) = match f.ram.phase {
            Phase::Charge { .. } => (24.0, 3.0),
            Phase::Recover { .. } => (14.0, 6.0),
            Phase::Aim(_) => (9.0, 7.0),
            Phase::Stunned(_) => (5.0, 2.0),
            Phase::Back => (11.0, 6.0),
            _ => (6.0, 4.0),
        };
        f.wiggle += dt * wave;
        f.flap += dt * flap;
        match ev {
            Event::Hit(dir) => {
                sp.hit(f.ram.pos + dir * NOSE, dir);
                damage.write(Damage {
                    amount: HURT,
                    cause: DamageCause::RamFish,
                });
                p.velocity += dir * KNOCK + Vec3::Y * 2.0;
                shake.impulse(0.55);
            }
            Event::Bump => {
                crate::sound::play_at(crate::sound::SfxId::RamThud, f.ram.pos);
                sp.bump(f.ram.pos + f.ram.facing * (NOSE + 0.3), f.ram.facing);
                if f.ram.pos.distance(feet) < 15.0 {
                    shake.impulse(0.15);
                }
            }
            Event::Crash => {
                crate::sound::play_at(crate::sound::SfxId::RamThud, f.ram.pos);
                shake.impulse(0.25);
                sp.crash(f.ram.pos + f.ram.facing * NOSE, f.ram.facing);
                // Куски: гладкие комки бежевого и красного, разлетаются и тонут.
                for i in 0..12 {
                    let k = i as f32;
                    let dir = Vec3::new((k * 2.3).sin(), (k * 1.7).cos() * 0.6 + 0.3, (k * 3.1).cos());
                    let r = 0.05 + 0.04 * ((k * 0.37) % 1.0);
                    sp.commands.spawn((
                        Shard { vel: dir * 2.5 - f.ram.facing * 1.5, spin: Vec3::new(k, 2.0 * k, 1.0) * 0.7, age: 0.0 },
                        Mesh3d(fx.chunk.clone()),
                        MeshMaterial3d(a.shard_mats[i % 2].clone()),
                        Transform::from_translation(f.ram.pos + dir * 0.2).with_scale(Vec3::new(r, r * 0.7, r * 1.2)),
                        NotShadowCaster,
                    ));
                }
                if let Some(no) = f.cave {
                    nests.dead.insert(no);
                }
                sp.commands.entity(e).despawn();
            }
            Event::None => {}
        }
        if let Some(n) = f.nest
            && let Ok(mut nest) = nest_q.get_mut(n)
        {
            nest.open = if f.ram.phase == Phase::Broken {
                1.0
            } else {
                f.ram.open()
            };
        }
    }
}

/// Рыба на экране: нос по `facing`, тело гнётся волной, плавники машут. Перед броском
/// подаётся назад и дрожит, в броске почти прямая и бьёт хвостом часто, оглушённая
/// кувыркается и вяло виляет.
fn show_fish(time: Res<Time>, mut meshes: ResMut<Assets<Mesh>>, mut fish: Query<(&RamFish, &FishRig, &mut Transform, &mut Visibility)>) {
    let t = time.elapsed_secs();
    for (f, rig, mut tf, mut vis) in &mut fish {
        let shown = f.ram.visible();
        vis.set_if_neq(if shown { Visibility::Inherited } else { Visibility::Hidden });
        if !shown {
            continue;
        }
        let tell = f.ram.tell();
        let shiver = Vec3::new((t * 61.0).sin(), (t * 47.0).cos(), 0.0) * 0.03 * tell;
        // Висит — чуть покачивается вверх-вниз.
        let bob = if matches!(f.ram.phase, Phase::Aim(_) | Phase::Back) { Vec3::Y * (t * 2.1).sin() * 0.05 } else { Vec3::ZERO };
        tf.translation = f.ram.pos - f.ram.facing * 0.35 * tell + shiver + bob;
        let up = if f.ram.facing.y.abs() > 0.95 { Vec3::Z } else { Vec3::Y };
        // Модель смотрит носом в −Z, как `look_to`.
        tf.look_to(f.ram.facing, up);
        let (amp, flap) = match f.ram.phase {
            Phase::Charge { .. } => (0.035, 0.15),
            Phase::Recover { .. } => (0.09, 0.5),
            Phase::Aim(_) => (0.04 * (1.0 - tell) + 0.015, 0.45),
            Phase::Stunned(_) => (0.12, 0.2),
            Phase::Back => (0.08, 0.5),
            Phase::Wake(_) | Phase::Close(_) => (0.06, 0.6),
            _ => (0.05, 0.35),
        };
        if let Phase::Stunned(s) = f.ram.phase {
            tf.rotate_local_z((s * 9.0).sin() * 0.5 * (1.0 - s / STUN_T));
        }
        ram_look::apply_pose(&mut meshes, rig, Pose { phase: f.wiggle, amp, flap: f.flap.sin() * flap });
    }
}

/// Лепестки следуют за раскрытием гнезда.
fn show_nests(time: Res<Time>, nests: Query<(&Nest, &Children)>, mut petals: Query<(&Petal, &mut Transform)>, mut lights: Query<&mut PointLight, With<NestLight>>) {
    let t = time.elapsed_secs();
    for (n, kids) in &nests {
        for k in kids.iter() {
            if let Ok((p, mut tf)) = petals.get_mut(k) {
                // Лепестки чуть дышат и в покое.
                let breath = 0.04 * (t * 1.3 + p.0 * 2.0).sin();
                tf.rotation = petal_rotation(p.0, (n.open + breath).clamp(-0.05, 1.05));
            }
            if let Ok(mut l) = lights.get_mut(k) {
                l.intensity = 60_000.0 + 140_000.0 * n.open;
            }
        }
    }
}

/// Осколки медленно тонут, крутятся и через 5 с исчезают.
fn shards(
    mut commands: Commands,
    time: Res<Time>,
    mut q: Query<(Entity, &mut Shard, &mut Transform)>,
) {
    let dt = time.delta_secs().min(0.05);
    for (e, mut s, mut tf) in &mut q {
        s.age += dt;
        s.vel = s.vel * (1.0 - 1.5 * dt) + Vec3::NEG_Y * 1.2 * dt;
        tf.translation += s.vel * dt;
        if super::solid(tf.translation) {
            tf.translation -= s.vel * dt;
            s.vel = Vec3::ZERO;
        }
        let spin = s.spin * dt * (1.0 - s.age / 5.0).max(0.0);
        tf.rotate(Quat::from_euler(EulerRot::XYZ, spin.x, spin.y, spin.z));
        if s.age > 5.0 {
            commands.entity(e).despawn();
        }
    }
}

/// /summon living ram (или «таран») — рыба-таран без гнезда в 4 м перед глазами, сразу целится.
fn summon(
    mut commands: Commands,
    time: Res<Time>,
    assets: Option<Res<RamAssets>>,
    mut cmds: MessageReader<crate::chat::ChatCommand>,
    mut chat: ResMut<crate::chat::ChatState>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let now = time.elapsed_secs();
    for crate::chat::ChatCommand(c) in cmds.read() {
        let w: Vec<&str> = c.split_whitespace().collect();
        // «pass» в конце — проплывает поперёк взгляда (для снимков сбоку).
        let pass = w.last() == Some(&"pass");
        let name_end = if pass { w.len() - 1 } else { w.len() };
        if w.len() < 3 || w[0] != "summon" || w[1] != "living" || !is_ram(&w[2..name_end].join(" ")) {
            continue;
        }
        let (Some(a), Ok(cam)) = (assets.as_ref(), camera.single()) else {
            continue;
        };
        let f = cam.forward().as_vec3();
        let at = cam.translation() + f * 4.0;
        let mut ram = Ram::new(at);
        ram.hover = at;
        ram.facing = -f;
        ram.phase = Phase::Aim(0.0);
        ram.nested = false;
        if pass {
            let right = cam.right().as_vec3();
            ram.pos = at - right * 3.0;
            ram.hover = at + right * 6.0;
            ram.facing = right;
            ram.phase = Phase::Back;
        }
        spawn_fish(&mut commands, &mut meshes, a, ram, None, None);
        chat.reply("Призвана рыба-таран: увернись два раза".to_string(), now);
    }
}

/// /fx bump|crash|hit|dash|silt|foam — эффект воды в 3 м перед глазами (для снимков).
fn fx_command(
    mut commands: Commands,
    mut cmds: MessageReader<crate::chat::ChatCommand>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    fx: Option<Res<FxAssets>>,
    mut seed: ResMut<FxSeed>,
    mut mats: ResMut<Assets<StandardMaterial>>,
) {
    let (Some(fx), Ok(cam)) = (fx, camera.single()) else {
        cmds.clear();
        return;
    };
    for crate::chat::ChatCommand(c) in cmds.read() {
        let w: Vec<&str> = c.split_whitespace().collect();
        if w.len() != 2 || w[0] != "fx" {
            continue;
        }
        let f = cam.forward().as_vec3();
        let at = cam.translation() + f * 3.0;
        let mut sp = Spawner { commands: &mut commands, a: &fx, mats: &mut mats, seed: &mut seed };
        match w[1] {
            "bump" => sp.bump(at, -f),
            "crash" => sp.crash(at, -f),
            "hit" => sp.hit(at, -f),
            "dash" => sp.dash(at, f),
            "silt" => sp.silt(at, 1, Vec3::ZERO, 1.0),
            "foam" => sp.foam(at, 1.0, Vec3::ZERO),
            _ => {}
        }
    }
}

/// Имя тарана в /summon living.
pub fn is_ram(name: &str) -> bool {
    matches!(
        name.to_lowercase().as_str(),
        "ram" | "ramfish" | "таран" | "рыба-таран" | "рыба таран"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Зал-шар радиусом 9 м с центром в начале координат.
    fn room(p: Vec3) -> bool {
        p.length() > 9.0
    }

    fn woken(feet: Vec3) -> Ram {
        let mut r = Ram::new(Vec3::new(0.0, -6.0, 0.0));
        for _ in 0..200 {
            r.step(0.02, Some(feet), &room);
            if matches!(r.phase, Phase::Aim(_)) {
                break;
            }
        }
        assert!(
            matches!(r.phase, Phase::Aim(_)),
            "не проснулась: {:?}",
            r.phase
        );
        r
    }

    #[test]
    fn sleeps_until_player_comes() {
        let mut r = Ram::new(Vec3::new(0.0, -6.0, 0.0));
        for _ in 0..100 {
            r.step(0.02, Some(Vec3::new(30.0, -6.0, 0.0)), &room);
            r.step(0.02, None, &room);
        }
        assert_eq!(r.phase, Phase::Sleep);
        assert_eq!(r.open(), 0.0);
    }

    #[test]
    fn hits_a_player_who_stands_still() {
        let feet = Vec3::new(6.0, -4.0, 0.0);
        let mut r = woken(feet);
        let mut hit = false;
        for _ in 0..400 {
            if let Event::Hit(dir) = r.step(0.02, Some(feet), &room) {
                assert!(dir.x > 0.5, "летела не к игроку: {dir:?}");
                hit = true;
                break;
            }
        }
        assert!(hit, "не попала в стоящего игрока: {:?}", r.phase);
        assert_eq!(r.dodges, 0);
    }

    #[test]
    fn breaks_on_the_third_dodge() {
        // Игрок ждёт броска и в момент старта уходит вбок на 2 м.
        let mut feet = Vec3::new(5.0, -4.0, 0.0);
        let mut r = woken(feet);
        let mut bumps = 0;
        let mut crashed = false;
        let mut side = 1.0;
        for _ in 0..5000 {
            let was_aiming = matches!(r.phase, Phase::Aim(_));
            let ev = r.step(0.02, Some(feet), &room);
            if was_aiming && matches!(r.phase, Phase::Charge { .. }) {
                feet.z += 2.0 * side;
                side = -side;
            }
            match ev {
                Event::Hit(_) => panic!("попала в увернувшегося"),
                Event::Bump => bumps += 1,
                Event::Crash => {
                    crashed = true;
                    break;
                }
                Event::None => {}
            }
        }
        assert_eq!(bumps, 2, "до гибели должна дважды удариться и выжить");
        assert!(crashed, "на третий промах не разбилась: {:?}", r.phase);
        assert_eq!(r.phase, Phase::Broken);
    }

    #[test]
    fn keeps_attacking_after_a_hit() {
        // Стоит на месте: после попадания рыба не уходит в гнездо, а бьёт ещё раз.
        let feet = Vec3::new(5.0, -4.0, 0.0);
        let mut r = woken(feet);
        let mut hits = 0;
        for _ in 0..1500 {
            if let Event::Hit(_) = r.step(0.02, Some(feet), &room) {
                hits += 1;
                if hits == 2 {
                    break;
                }
            }
            assert!(
                !matches!(r.phase, Phase::Back | Phase::Close(_) | Phase::Sleep),
                "ушла в гнездо, хотя игрок рядом: {:?}",
                r.phase
            );
        }
        assert_eq!(hits, 2, "второй атаки не было: {:?}", r.phase);
    }

    #[test]
    fn hides_when_player_leaves() {
        let mut r = woken(Vec3::new(5.0, -4.0, 0.0));
        for _ in 0..1000 {
            r.step(0.02, None, &room);
        }
        assert_eq!(r.phase, Phase::Sleep);
    }

    /// Где гнёзда (для снимков): `cargo test print_nests -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn print_nests() {
        for seed in [0, 12345] {
            let _g = terrain::lock_seed(seed);
            for c in super::super::plan::generate(seed).iter() {
                println!("seed {seed}: {:?}", nest_spot(c, seed));
            }
        }
    }

    #[test]
    fn every_cave_has_a_nest() {
        let _g = terrain::lock_seed(12345);
        for (no, c) in super::super::plan::generate(12345).iter().enumerate() {
            let at = nest_spot(c, 12345)
                .unwrap_or_else(|| panic!("в системе {no} нет места для гнезда"));
            assert!(
                c.density(at + Vec3::Y * 2.2) < 0.0,
                "рыба висела бы в камне"
            );
            assert!(
                c.density(at - Vec3::Y * 0.4) > 0.0,
                "гнездо висит в воде: {at:?}"
            );
        }
    }

    #[test]
    fn ram_names() {
        assert!(is_ram("ram") && is_ram("Таран") && !is_ram("clownfish"));
    }
}
