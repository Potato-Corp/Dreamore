//! Хомячки (Prerelease Part 3, п. 1.2): джунгарики-пасхалки, родня Лимона и Ананаса (DESIGN §14.10, §17.4).
//!
//! - Появление: раз в `ROLL_SECS` бросок у случайной точки вокруг игрока (`super::spawn_spot`): только в траве
//!   (`grass_cover`), не в Дюнах, шанс `group_chance` выше в Янтарном лесу. Обычно 2–3 рядом (`group_size`).
//! - Раскраски `Coat`: классическая, сапфировая, мандариновая, золотистая (как Лимон), белая (как Ананас).
//! - Модель гладкая (`Geo`): тело и голова — два меша, голова отдельным дочерним объектом (кивки, принюхивание).
//! - Поведение `State`: стоит, перебегает, принюхивается, умывается (садится), сидит столбиком и смотрит по
//!   сторонам, спит клубком или блинчиком (проснётся, если подойти вплотную). Игрок ближе `SCARE` — бежит
//!   в самую густую траву в стороне от игрока и прячется: приседает и замирает, пока игрок не уйдёт.
//!   Без травы рядом — отбегает и замирает. Никогда не идёт к игроку и не наносит урона.
//! - Удар по хомячку (`CritterHit`) — игрок мгновенно погибает (`DamageCause::Hamster`, обычный терминал
//!   смерти со своей первой строкой). Хомячок цел и просто прячется.
//! - `/critter hamster [n]` — рядом с игроком, раскраски вперемешку.
//! - Сеть (`net::sync_critters`): хост пугает хомячков любым игроком (ближайшим); удар гостя приходит хосту
//!   (`scare`). У гостя хомячки хоста (`NetCritter`) не думают: `puppet` досчитывает шаги, присед и посадку по
//!   присланному состоянию (`NetAnim` = номер в `State::ALL`). Внешность — `look_pack` (раскраска и фаза).

use super::{Critter, CritterHit, CritterSummon, Kind, Look, NetAnim, NetCritter, NetKind, NetSpawn, Shared, Walker, can_stand, count_near, near_spot, spawn_spot, walk};
use crate::nature::models::Rng;
use crate::nature::{GrassCuts, Obstacles};
use crate::player::Player;
use crate::structures::geo::{Geo, Rgb, mix, shade};
use crate::survival::{Damage, DamageCause};
use crate::world::terrain;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use std::f32::consts::{PI, TAU};

// ---------- Числа ----------

/// Раз во столько секунд бросок на появление группы.
const ROLL_SECS: f32 = 2.5;
/// Шанс группы за бросок: обычная трава и середина Янтарного леса.
const CHANCE_DREAM: f32 = 0.3;
const CHANCE_AMBER: f32 = 0.5;
/// Больше стольких вокруг игрока сами не появляются (`/critter` не ограничен).
const MAX_ALIVE: usize = 9;
/// Где трава реже этого, не появляются; гуще этого — можно спрятаться.
const SPAWN_COVER: f32 = 0.35;
const HIDE_COVER: f32 = 0.5;
/// Радиус для прицела и обхода препятствий, м.
const RADIUS: f32 = 0.26;
/// Модель в метрах как у настоящего джунгарика (~11 см); в игре крупнее, чтобы не казались бобами (просьба 2026-12-11).
/// Ещё крупнее: 2026-12-12 (×1.35), 2026-12-16 (×1.6: в траве их не было видно).
const SIZE: (f32, f32) = (4.2, 4.7);
/// Голова крупнее тела (просьба 2026-12-11).
const HEAD_SCALE: f32 = 1.35;
/// Скорости, м/с.
const DASH_SPEED: f32 = 0.8;
const FLEE_SPEED: f32 = 1.9;
/// Поворот не быстрее, рад/с (спокойно и в бегстве): без разворотов на месте.
const TURN_CALM: f32 = 4.0;
const TURN_FLEE: f32 = 6.5;
/// Разгон и торможение (доля в секунду).
const ACCEL: f32 = 4.5;
/// Игрок ближе — убегают; спрятанный срывается, только если игрок совсем рядом; дальше `SAFE` — успокаиваются.
const SCARE: f32 = 4.5;
const BOLT: f32 = 1.3;
/// Спящий просыпается, только если подойти вплотную.
const WAKE: f32 = 1.6;
const SAFE: f32 = 8.0;
/// Как далеко ищут траву, чтобы спрятаться, м.
const HIDE_SEARCH: f32 = 6.0;

// ---------- Раскраски ----------

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Coat {
    /// Серо-коричневый с тёмной полосой по спине.
    Classic,
    /// Серо-голубой с сизой полосой.
    Sapphire,
    /// Рыжевато-кремовый.
    Mandarin,
    /// Золотистый, как Лимон.
    Golden,
    /// Белый, как Ананас.
    White,
}

/// Цвета шерсти: спина, живот, полоса, уши.
struct Palette {
    back: Rgb,
    belly: Rgb,
    stripe: Rgb,
    ear: Rgb,
}

impl Coat {
    pub const ALL: [Coat; 5] = [Coat::Classic, Coat::Sapphire, Coat::Mandarin, Coat::Golden, Coat::White];
    /// Доли раскрасок при появлении (в сумме 1).
    const WEIGHTS: [f32; 5] = [0.34, 0.2, 0.16, 0.15, 0.15];

    /// Раскраска по случайному числу 0..1.
    pub fn pick(r: f32) -> Coat {
        let mut acc = 0.0;
        for (c, w) in Coat::ALL.into_iter().zip(Coat::WEIGHTS) {
            acc += w;
            if r < acc {
                return c;
            }
        }
        Coat::White
    }

    fn palette(self) -> Palette {
        match self {
            Coat::Classic => Palette { back: [0.50, 0.44, 0.38], belly: [0.93, 0.91, 0.86], stripe: [0.18, 0.15, 0.13], ear: [0.40, 0.34, 0.30] },
            Coat::Sapphire => Palette { back: [0.56, 0.58, 0.65], belly: [0.93, 0.93, 0.95], stripe: [0.28, 0.29, 0.37], ear: [0.48, 0.48, 0.55] },
            Coat::Mandarin => Palette { back: [0.86, 0.62, 0.40], belly: [0.97, 0.93, 0.86], stripe: [0.60, 0.38, 0.22], ear: [0.78, 0.55, 0.38] },
            Coat::Golden => Palette { back: [0.95, 0.78, 0.38], belly: [0.99, 0.95, 0.82], stripe: [0.80, 0.58, 0.24], ear: [0.90, 0.70, 0.40] },
            Coat::White => Palette { back: [0.96, 0.95, 0.92], belly: [0.99, 0.99, 0.97], stripe: [0.90, 0.89, 0.86], ear: [0.92, 0.84, 0.82] },
        }
    }
}

/// Сколько в группе по случайному числу 0..1: изредка один, обычно двое-трое.
pub fn group_size(r: f32) -> usize {
    if r < 0.15 {
        1
    } else if r < 0.65 {
        2
    } else {
        3
    }
}

/// Шанс группы за бросок: в Дюнах никогда, в Янтарном лесу (`amber` — его вес 0..1) чаще.
pub fn group_chance(amber: f32, dunes: bool) -> f32 {
    if dunes { 0.0 } else { CHANCE_DREAM + (CHANCE_AMBER - CHANCE_DREAM) * amber.clamp(0.0, 1.0) }
}

/// Густота травы как в `nature::grass_chunk`: доля клеток с пучком (0 — травы нет).
pub fn tuft_chance(density: f32, edge: f32) -> f32 {
    let edge = edge.clamp(0.0, 1.0);
    let edge = 0.15 + 0.85 * edge * edge * (3.0 - 2.0 * edge);
    (density * 1.6 + 0.35).min(1.0) * edge
}

/// Густота травы в точке мира (те же правила, что у `nature::grass_chunk`, со скошенными кругами).
fn grass_cover(p: Vec2, cuts: &GrassCuts) -> f32 {
    let (x, z) = (p.x, p.y);
    if crate::testworld::active()
        || crate::patchworld::bare(x, z)
        || crate::camp::layout::no_grass(x, z)
        || crate::structures::sites::no_grass(x, z)
        || terrain::ground_at(x, z) != terrain::Ground::Grass
    {
        return 0.0;
    }
    let chunk = crate::nature::grass_chunk_of(Vec3::new(x, 0.0, z));
    if cuts.0.get(&chunk).is_some_and(|c| c.iter().any(|c| p.distance(c.xy()) < c.z + RADIUS)) {
        return 0.0;
    }
    tuft_chance(terrain::fbm(x * 0.06, z * 0.06, 2, 66), terrain::above_beach(x, z) / 1.8)
}

// ---------- Модель ----------

/// Эллипсоид с цветом по направлению от центра (единичный вектор до растяжения).
fn ellipsoid(g: &mut Geo, c: Vec3, r: Vec3, (nu, nv): (usize, usize), col: impl Fn(Vec3) -> Rgb) {
    g.surface(nu, nv, true, |u, v| {
        let th = u * TAU;
        let ph = (v - 0.5) * PI;
        let d = Vec3::new(ph.cos() * th.cos(), ph.sin(), ph.cos() * th.sin());
        (c + d * r, shade(col(d), 0.9 + 0.1 * d.y))
    });
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Сборщик без узора построек: альфа цвета вершин 1 (материал обычный, непрозрачный).
fn geo() -> Geo {
    let mut g = Geo::default();
    g.kind = Some(8);
    g
}

const PINK: Rgb = [0.93, 0.62, 0.62];
const EYE: Rgb = [0.04, 0.03, 0.04];
/// Шея: точка поворота головы в осях тела.
const NECK: Vec3 = Vec3::new(0.0, 0.042, -0.028);
/// Задняя точка, на которую садится при умывании.
const HAUNCH: Vec3 = Vec3::new(0.0, 0.0, 0.045);

/// Тело: круглое, носом в −Z, низ на y = 0. Полоса по спине, светлый живот, лапки, хвостик.
fn body_geo(coat: Coat) -> Geo {
    let p = coat.palette();
    let mut g = geo();
    ellipsoid(&mut g, Vec3::new(0.0, 0.034, 0.006), Vec3::new(0.034, 0.031, 0.047), (16, 11), |d| {
        let stripe = (1.0 - d.x.abs() / 0.16).clamp(0.0, 1.0) * smooth(0.15, 0.45, d.y);
        let belly = smooth(-0.05, -0.4, d.y);
        mix(mix(p.back, p.stripe, stripe * 0.9), p.belly, belly)
    });
    ellipsoid(&mut g, Vec3::new(0.0, 0.024, 0.052), Vec3::splat(0.005), (6, 5), |_| p.back);
    g
}

/// Лапки: где стоят в покое (в осях корня, низ на y = 0). Передние уже и ближе к середине.
pub const PAWS: [Vec3; 4] = [
    Vec3::new(-0.015, 0.0, -0.024),
    Vec3::new(0.015, 0.0, -0.024),
    Vec3::new(-0.019, 0.0, 0.028),
    Vec3::new(0.019, 0.0, 0.028),
];

/// Лапка: короткая ножка цвета шерсти уходит вверх в тело, внизу розовая ступня. Низ на y = 0.
fn paw_geo(coat: Coat) -> Geo {
    let p = coat.palette();
    let mut g = geo();
    ellipsoid(&mut g, Vec3::new(0.0, 0.013, 0.0), Vec3::new(0.0085, 0.013, 0.0095), (8, 7), |d| mix(p.back, p.belly, smooth(0.2, -0.4, d.y)));
    ellipsoid(&mut g, Vec3::new(0.0, 0.003, -0.003), Vec3::new(0.0075, 0.0035, 0.0095), (8, 6), |_| PINK);
    g
}

/// Лапки на ходу: диагональные пары шагают вместе (как у настоящих), шаг по `phase`.
/// Сидя (умывается) передние подняты к мордочке, присев — поджаты.
pub fn paws(phase: f32, speed: f32, sit: f32, crouch: f32) -> [Transform; 4] {
    let sit = sit.min(1.0);
    let go = (speed / DASH_SPEED).clamp(0.0, 1.6);
    let stride = 0.011 * go.min(1.0) + 0.006 * (go - 1.0).max(0.0);
    let lift = 0.007 * go.min(1.0);
    std::array::from_fn(|i| {
        // 0 ЛП, 1 ПП, 2 ЛЗ, 3 ПЗ; пары: ЛП+ПЗ и ПП+ЛЗ.
        let off = if i == 0 || i == 3 { 0.0 } else { 0.5 };
        let a = (phase + off) * TAU;
        let mut at = PAWS[i] + Vec3::new(0.0, a.cos().max(0.0) * lift, -a.sin() * stride);
        let front = i < 2;
        if front {
            // Сел: передние лапки к груди.
            at = at.lerp(Vec3::new(PAWS[i].x * 0.8, 0.042, -0.016), sit);
        } else {
            at.z += 0.01 * sit;
        }
        at.y -= 0.004 * crouch;
        let tilt = if front { -0.9 * sit } else { 0.0 } + (-a.sin() * 0.35 * go.min(1.0));
        Transform::from_translation(at).with_rotation(Quat::from_rotation_x(tilt)).with_scale(Vec3::new(1.0, 1.0 - 0.3 * crouch, 1.0))
    })
}

/// Голова в осях шеи (`NECK`): мордочка, нос, глазки, ушки.
fn head_geo(coat: Coat) -> Geo {
    let p = coat.palette();
    let mut g = geo();
    ellipsoid(&mut g, Vec3::new(0.0, 0.004, -0.02), Vec3::new(0.027, 0.025, 0.029), (14, 10), |d| {
        let stripe = (1.0 - d.x.abs() / 0.14).clamp(0.0, 1.0) * smooth(0.4, 0.8, d.y) * smooth(-0.2, 0.4, d.z);
        let light = smooth(-0.1, -0.4, d.y).max(smooth(-0.55, -0.85, d.z) * smooth(0.3, 0.0, d.y));
        mix(mix(p.back, p.stripe, stripe * 0.6), p.belly, light)
    });
    ellipsoid(&mut g, Vec3::new(0.0, -0.002, -0.049), Vec3::new(0.0055, 0.0045, 0.004), (8, 6), |_| PINK);
    for s in [-1.0f32, 1.0] {
        ellipsoid(&mut g, Vec3::new(s * 0.0165, 0.010, -0.039), Vec3::splat(0.0058), (8, 6), |_| EYE);
        let ear = Transform::from_translation(Vec3::new(s * 0.017, 0.026, -0.012)).with_rotation(Quat::from_rotation_z(-s * 0.35));
        g.at(ear, |g| {
            ellipsoid(g, Vec3::ZERO, Vec3::new(0.009, 0.0095, 0.0035), (8, 6), |_| p.ear);
            ellipsoid(g, Vec3::new(0.0, 0.0005, -0.0024), Vec3::new(0.006, 0.0065, 0.0015), (8, 6), |_| PINK);
        });
    }
    g
}

/// Закрытые веки поверх глаз (в осях головы): цвета шерсти, с тёмной щёлкой.
fn lids_geo(coat: Coat) -> Geo {
    let p = coat.palette();
    let mut g = geo();
    for s in [-1.0f32, 1.0] {
        ellipsoid(&mut g, Vec3::new(s * 0.0168, 0.010, -0.0395), Vec3::splat(0.0068), (10, 8), |d| if d.y.abs() < 0.16 { mix(p.back, EYE, 0.8) } else { shade(p.back, 0.95) });
    }
    g
}

type CoatMeshes = (Coat, Handle<Mesh>, Handle<Mesh>, Handle<Mesh>, Handle<Mesh>);

#[derive(Resource)]
struct HamsterAssets {
    /// Раскраска: тело, голова, лапка, веки.
    meshes: Vec<CoatMeshes>,
    mat: Handle<StandardMaterial>,
}

impl HamsterAssets {
    fn meshes(&self, coat: Coat) -> [Handle<Mesh>; 4] {
        let (_, b, h, p, l) = self.meshes.iter().find(|(c, ..)| *c == coat).unwrap_or(&self.meshes[0]);
        [b, h, p, l].map(Handle::clone)
    }
}

#[derive(Resource)]
struct HamRng(Rng);

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let list = Coat::ALL
        .into_iter()
        .map(|c| (c, meshes.add(body_geo(c).build()), meshes.add(head_geo(c).build()), meshes.add(paw_geo(c).build()), meshes.add(lids_geo(c).build())))
        .collect();
    let mat = materials.add(StandardMaterial { perceptual_roughness: 0.85, reflectance: 0.2, ..default() });
    commands.insert_resource(HamsterAssets { meshes: list, mat });
    let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(7, |d| d.as_nanos() as u64);
    commands.insert_resource(HamRng(Rng::new(seed)));
}

// ---------- Поведение ----------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Idle,
    Dash,
    Sniff,
    /// Сел и умывается.
    Groom,
    Flee,
    /// Присел в траве и замер.
    Hide,
    /// Отбежал, а травы нет: замер на месте.
    Freeze,
    /// Сидит на попе и смотрит по сторонам.
    Sit,
    /// Спит, свернувшись в кружочек.
    Ball,
    /// Спит блинчиком: распластался на земле.
    Flat,
}

impl State {
    /// Порядок для сети (`NetAnim`): только в конец.
    pub const ALL: [State; 10] =
        [State::Idle, State::Dash, State::Sniff, State::Groom, State::Flee, State::Hide, State::Freeze, State::Sit, State::Ball, State::Flat];

    /// Спит: не замечает игрока, пока тот не подойдёт вплотную.
    pub fn asleep(self) -> bool {
        matches!(self, State::Ball | State::Flat)
    }

    pub fn index(self) -> u8 {
        State::ALL.iter().position(|s| *s == self).unwrap_or(0) as u8
    }

    pub fn from_index(i: u8) -> State {
        State::ALL.get(i as usize).copied().unwrap_or(State::Idle)
    }
}

/// Внешность в одно число (`Look`): раскраска и фаза (`seed` 0..10, 10 бит).
pub fn look_pack(coat: Coat, seed: f32) -> u32 {
    let c = Coat::ALL.iter().position(|x| *x == coat).unwrap_or(0) as u32;
    let s = ((seed / 10.0).clamp(0.0, 1.0) * 1023.0).round() as u32;
    c | s << 3
}

pub fn look_unpack(look: u32) -> (Coat, f32) {
    let coat = Coat::ALL[((look & 7) as usize).min(Coat::ALL.len() - 1)];
    (coat, (look >> 3 & 1023) as f32 / 1023.0 * 10.0)
}

#[derive(Component, Debug)]
pub struct Hamster {
    pub state: State,
    timer: f32,
    /// Секунды в текущем состоянии.
    t: f32,
    /// Ход шагов (подпрыгивание на бегу).
    phase: f32,
    target: Vec2,
    seed: f32,
    /// Плавные доли позы 0..1: присел (прячется) и сел (умывается).
    crouch: f32,
    sit: f32,
    /// Доли поз сна 0..1: клубок и блинчик.
    curl: f32,
    flat: f32,
}

#[derive(Component, Clone, Copy)]
enum Part {
    Body,
    Head,
    /// Веки: видны, только когда спит.
    Lids,
    Paw(usize),
}

/// Поза для отрисовки: (тело, голова) в осях корня.
pub fn pose(state: State, t: f32, phase: f32, speed: f32, crouch: f32, sit: f32, seed: f32) -> (Transform, Transform) {
    // На ходу тело подпрыгивает дважды за шаг (каждая пара лап), качается с боку на бок и кивает.
    let go = (speed / DASH_SPEED).clamp(0.0, 1.5);
    let bounce = (phase * TAU * 2.0).sin().abs() * 0.0045 * go;
    let sway = (phase * TAU).sin() * 0.07 * go.min(1.0);
    let nod = (phase * TAU * 2.0).cos() * 0.05 * go.min(1.0);
    let breathe = (t * 5.0 + seed).sin() * 0.002;
    // Больше 1 — сидит столбиком (`State::Sit`).
    let sit_rot = Quat::from_rotation_x(sit * 0.65) * Quat::from_rotation_z(sway) * Quat::from_rotation_x(nod);
    let mut body = Transform::from_translation(HAUNCH + sit_rot * -HAUNCH + Vec3::Y * (bounce + 0.006 - crouch * 0.016)).with_rotation(sit_rot);
    body.scale = Vec3::new(1.0 + 0.12 * crouch + breathe, 1.0 - 0.25 * crouch + breathe, 1.0 + 0.05 * crouch);
    let (pitch, yaw) = match state {
        State::Sniff => (0.12 + 0.16 * (t * 15.0).sin() * (t * 2.1 + seed).sin().abs(), 0.3 * (t * 1.7 + seed).sin()),
        State::Groom => (-0.35 + 0.18 * (t * 11.0).sin(), 0.12 * (t * 5.5).sin()),
        State::Idle => (0.05 * (t * 1.3).sin(), 0.45 * (t * 0.8 + seed).sin()),
        // Тело стоит столбиком, голова смотрит вперёд; повернётся, замрёт и повернётся обратно.
        State::Sit => (-0.85 + 0.06 * (t * 1.1 + seed).sin(), (1.7 * (t * 0.75 + seed).sin()).clamp(-1.0, 1.0) * 0.95),
        State::Ball | State::Flat => (0.0, 0.0),
        State::Hide => (-0.15, 0.0),
        State::Freeze => (0.1, 0.0),
        State::Dash | State::Flee => (-0.05 - nod * 0.8, 0.0),
    };
    let neck = Transform::from_translation(NECK).with_rotation(Quat::from_rotation_y(yaw) * Quat::from_rotation_x(pitch)).with_scale(Vec3::splat(HEAD_SCALE));
    (body, body * neck)
}

impl Hamster {
    fn pose(&self, speed: f32) -> (Transform, Transform) {
        let (mut body, mut head) = pose(self.state, self.t, self.phase, speed, self.crouch, self.sit, self.seed);
        for (k, flat) in [(self.curl, false), (self.flat, true)] {
            if k > 1e-3 {
                let (b, h) = sleep_pose(flat, self.t, self.seed);
                (body, head) = (blend(body, b, k), blend(head, h, k));
            }
        }
        (body, head)
    }
}

/// Между двумя позами по доле `k`.
fn blend(a: Transform, b: Transform, k: f32) -> Transform {
    Transform { translation: a.translation.lerp(b.translation, k), rotation: a.rotation.slerp(b.rotation, k), scale: a.scale.lerp(b.scale, k) }
}

/// Позы сна (тело, голова) в осях корня: клубок — почти круглый, нос к хвосту; блинчик — плоский,
/// подбородок на земле. Дышит медленно и заметно.
fn sleep_pose(flat: bool, t: f32, seed: f32) -> (Transform, Transform) {
    let breathe = (t * 1.6 + seed).sin();
    let head = Vec3::splat(HEAD_SCALE);
    if flat {
        let body = Transform::from_xyz(0.0, -0.010, 0.0).with_scale(Vec3::new(1.40 + 0.03 * breathe, 0.60 + 0.035 * breathe, 1.10));
        (body, Transform::from_xyz(0.0, 0.019, -0.028).with_rotation(Quat::from_rotation_x(-0.05)).with_scale(head * Vec3::new(1.02, 0.68, 0.95)))
    } else {
        let body = Transform::from_xyz(0.0, -0.006, 0.0).with_scale(Vec3::new(1.26 + 0.02 * breathe, 0.98 + 0.035 * breathe, 0.84));
        (body, Transform::from_xyz(0.004, 0.027, -0.024).with_rotation(Quat::from_rotation_y(-2.1) * Quat::from_rotation_x(-0.25)).with_scale(head * 0.86))
    }
}

/// Лапка во сне: в клубке спрятана под телом, у блинчика раскинута в сторону.
fn sleep_paw(i: usize, flat: bool) -> Transform {
    let p = PAWS[i];
    if flat {
        Transform::from_translation(Vec3::new(p.x.signum() * 0.040, 0.0, p.z * 1.2)).with_rotation(Quat::from_rotation_y(-p.x.signum() * p.z.signum() * -0.6)).with_scale(Vec3::new(1.0, 0.45, 1.25))
    } else {
        Transform::from_translation(p * 0.4 + Vec3::Y * 0.012).with_scale(Vec3::splat(0.35))
    }
}

/// Направление `heading` (как у `Walker`) на вектор по земле.
fn heading_to(v: Vec2) -> f32 {
    (-v.x).atan2(-v.y)
}

fn wrap(a: f32) -> f32 {
    (a + PI).rem_euclid(TAU) - PI
}

/// Повернуть к точке: желаемый поворот в рад/с, не быстрее `max` (плавно, без разворота на месте).
/// Возвращает, насколько ещё не довернул (рад).
fn steer(w: &mut Walker, from: Vec2, to: Vec2, max: f32) -> f32 {
    let d = to - from;
    if d.length_squared() <= 1e-6 {
        return 0.0;
    }
    let diff = wrap(heading_to(d) - w.heading);
    w.turn = (diff * 5.0).clamp(-max, max);
    diff
}

/// Что вокруг: препятствия и скошенная трава.
struct Env<'a> {
    obstacles: &'a Obstacles,
    cuts: &'a GrassCuts,
}

impl Env<'_> {
    fn cover(&self, p: Vec2) -> f32 {
        grass_cover(p, self.cuts)
    }
}

/// Куда бежать от игрока: самая густая трава в его стороне, иначе просто прочь.
fn flee_target(rng: &mut Rng, at: Vec2, player: Vec2, env: &Env) -> Vec2 {
    let away = (at - player).try_normalize().unwrap_or_else(|| Vec2::from_angle(rng.range(0.0, TAU)));
    let mut best: Option<(f32, Vec2)> = None;
    for _ in 0..14 {
        let dir = Vec2::from_angle(rng.range(-1.2, 1.2)).rotate(away);
        let d = rng.range(1.5, HIDE_SEARCH);
        let p = at + dir * d;
        if !can_stand(p, RADIUS, env.obstacles) {
            continue;
        }
        let score = env.cover(p) - 0.04 * d;
        if best.is_none_or(|(s, _)| score > s) {
            best = Some((score, p));
        }
    }
    match best {
        Some((_, p)) if env.cover(p) >= HIDE_COVER => p,
        _ => at + away * 4.0,
    }
}

fn start_flee(h: &mut Hamster, rng: &mut Rng, at: Vec2, player: Vec2, env: &Env) {
    h.state = State::Flee;
    h.t = 0.0;
    h.timer = 4.0;
    h.target = flee_target(rng, at, player, env);
}

/// Следующее спокойное занятие.
fn next_calm(h: &mut Hamster, w: &mut Walker, rng: &mut Rng, at: Vec2, env: &Env) {
    let r = rng.next();
    h.t = 0.0;
    let (state, time) = if r < 0.42 {
        // Перебежка: из трёх направлений — туда, где трава гуще.
        let mut best = (f32::MIN, w.heading);
        for _ in 0..3 {
            let hd = w.heading + rng.range(-1.3, 1.3);
            let c = env.cover(at + Vec2::new(-hd.sin(), -hd.cos()) * 0.8);
            if c > best.0 {
                best = (c, hd);
            }
        }
        h.target = at + Vec2::new(-best.1.sin(), -best.1.cos()) * 2.0;
        (State::Dash, rng.range(0.6, 1.5))
    } else if r < 0.60 {
        (State::Sniff, rng.range(1.0, 2.5))
    } else if r < 0.70 {
        (State::Groom, rng.range(1.5, 3.0))
    } else if r < 0.82 {
        (State::Sit, rng.range(4.0, 9.0))
    } else if r < 0.88 {
        (State::Ball, rng.range(14.0, 35.0))
    } else if r < 0.94 {
        (State::Flat, rng.range(12.0, 30.0))
    } else {
        (State::Idle, rng.range(0.6, 2.0))
    };
    h.state = state;
    h.timer = time;
}

/// Один шаг решения: состояние, скорость и поворот. Движение — `walk`.
fn think(h: &mut Hamster, w: &mut Walker, rng: &mut Rng, at: Vec2, player: Option<Vec2>, dt: f32, env: &Env) {
    h.t += dt;
    h.timer -= dt;
    let d = player.map_or(f32::MAX, |p| p.distance(at));
    let pl = player.unwrap_or(at);
    let mut want = 0.0;
    let mut diff = 0.0;
    w.turn = 0.0;
    match h.state {
        State::Hide => {
            if d < BOLT {
                start_flee(h, rng, at, pl, env);
            } else if d < SAFE {
                h.timer = h.timer.max(rng.range(3.0, 6.0));
            } else if h.timer <= 0.0 {
                next_calm(h, w, rng, at, env);
            }
        }
        State::Flee => {
            diff = steer(w, at, h.target, TURN_FLEE);
            want = FLEE_SPEED;
            if w.blocked {
                start_flee(h, rng, at, pl, env);
                w.heading += rng.range(-2.0, 2.0);
            } else if at.distance(h.target) < 0.2 || h.timer <= 0.0 {
                h.t = 0.0;
                h.state = if env.cover(at) >= HIDE_COVER { State::Hide } else { State::Freeze };
                h.timer = rng.range(2.0, 4.0);
                want = 0.0;
            }
        }
        State::Freeze => {
            if d < BOLT {
                start_flee(h, rng, at, pl, env);
            } else if h.timer <= 0.0 {
                next_calm(h, w, rng, at, env);
            }
        }
        State::Ball | State::Flat => {
            if d < WAKE {
                start_flee(h, rng, at, pl, env);
            } else if h.timer <= 0.0 {
                // Проснулся — сначала сел и осмотрелся.
                h.t = 0.0;
                h.state = State::Sit;
                h.timer = rng.range(2.0, 4.0);
            }
        }
        State::Idle | State::Dash | State::Sniff | State::Groom | State::Sit => {
            if d < SCARE {
                start_flee(h, rng, at, pl, env);
                diff = steer(w, at, h.target, TURN_FLEE);
                want = FLEE_SPEED;
            } else {
                if h.state == State::Dash {
                    diff = steer(w, at, h.target, TURN_CALM);
                    want = DASH_SPEED;
                    if w.blocked {
                        // Упёрся: новая перебежка в сторону, развернётся по дуге.
                        h.target = at + Vec2::from_angle(rng.range(0.0, TAU)) * 2.0;
                        h.timer = h.timer.max(0.6);
                    }
                }
                if h.timer <= 0.0 {
                    next_calm(h, w, rng, at, env);
                }
            }
        }
    }
    // Пока не развернулся, бежит медленнее (поворот по дуге, а не на месте); разгон и торможение плавные.
    let want = want * diff.cos().max(0.3);
    w.speed += (want - w.speed) * (1.0 - (-ACCEL * dt).exp());
    if want == 0.0 && w.speed < 0.02 {
        w.speed = 0.0;
    }
}

fn behave(
    time: Res<Time>,
    mut rng: ResMut<HamRng>,
    obstacles: Res<Obstacles>,
    cuts: Res<GrassCuts>,
    shared: Res<Shared>,
    player: Query<&Transform, (With<Player>, Without<Hamster>)>,
    mut q: Query<(&mut Hamster, &mut Walker, &mut Transform), Without<NetCritter>>,
) {
    let dt = time.delta_secs().min(0.1);
    if dt <= 0.0 {
        return;
    }
    // Пугает любой игрок: ближайший к хомячку.
    let players = shared.players(player.single().ok().map(|t| t.translation));
    let env = Env { obstacles: &obstacles, cuts: &cuts };
    for (mut h, mut w, mut tf) in &mut q {
        let at = tf.translation.xz();
        let player = super::nearest(&players, tf.translation).map(|p| p.xz());
        think(&mut h, &mut w, &mut rng.0, at, player, dt, &env);
        let before = tf.rotation;
        walk(&mut tf, &mut w, RADIUS, dt, &obstacles);
        // Наклон по склону догоняет плавно (курс уже плавный: поворот ограничен в `steer`).
        tf.rotation = before.slerp(tf.rotation, 1.0 - (-12.0 * dt).exp());
        // Шаг по пройденному пути: ~0,09 м на шаг у взрослого размера, лапы не скользят.
        h.phase += dt * w.speed / (0.032 * tf.scale.x);
        h.settle(dt);
    }
}

impl Hamster {
    /// Плавные присед и посадка за состоянием.
    fn settle(&mut self, dt: f32) {
        let k = (dt * 8.0).min(1.0);
        self.crouch += (f32::from(u8::from(self.state == State::Hide)) - self.crouch) * k;
        let sit = match self.state {
            State::Groom => 1.0,
            State::Sit => 1.45,
            _ => 0.0,
        };
        self.sit += (sit - self.sit) * k;
        // Укладывается не спеша, вскакивает быстро.
        for (v, on) in [(&mut self.curl, self.state == State::Ball), (&mut self.flat, self.state == State::Flat)] {
            let rate = if on { 2.5 } else { 9.0 };
            *v += (f32::from(u8::from(on)) - *v) * (dt * rate).min(1.0);
        }
    }
}

/// Гость: хомячок хоста движется по сети; здесь шаги, присед и посадка по присланному состоянию.
fn puppet(time: Res<Time>, mut q: Query<(&mut Hamster, &Walker, &Transform, &NetAnim), With<NetCritter>>) {
    let dt = time.delta_secs().min(0.1);
    for (mut h, w, tf, anim) in &mut q {
        let state = State::from_index(anim.0);
        if state != h.state {
            h.state = state;
            h.t = 0.0;
        }
        h.t += dt;
        h.phase += dt * w.speed / (0.032 * tf.scale.x);
        h.settle(dt);
    }
}

/// Гость: хомячок хоста.
fn net_spawn(mut commands: Commands, mut msgs: MessageReader<NetSpawn>, assets: Res<HamsterAssets>) {
    for m in msgs.read().filter(|m| m.kind == NetKind::Hamster) {
        let (coat, seed) = look_unpack(m.look);
        let heading = m.rot.to_euler(EulerRot::YXZ).0;
        let e = build(&mut commands, &assets, coat, seed, m.at, heading, m.scale, 1.0);
        commands.entity(e).insert((NetCritter(m.id), NetAnim::default(), Transform::from_translation(m.at).with_rotation(m.rot).with_scale(Vec3::splat(m.scale))));
    }
}

/// Через сколько секунд спокойный хомячок может пискнуть сам, и с какого расстояния его слышно, м.
const CHAT_GAP: (f32, f32) = (9.0, 26.0);
const CHAT_RANGE: f32 = 9.0;

/// Писк: испугался и побежал — сразу, спокойный рядом — изредка. По состоянию, поэтому и у гостя в сети.
/// Прошлое состояние и время следующего писка — у каждого свои.
#[allow(clippy::type_complexity)]
fn squeak(
    time: Res<Time>,
    player: Query<&Transform, With<Player>>,
    q: Query<(Entity, &Hamster, &Transform), Without<Player>>,
    mut known: Local<std::collections::HashMap<Entity, (State, f32)>>,
    mut rng: Local<Option<Rng>>,
    mut last: Local<f32>,
) {
    let now = time.elapsed_secs();
    let rng = rng.get_or_insert_with(|| Rng::new(0x5175));
    let Ok(me) = player.single() else { return };
    known.retain(|e, _| q.contains(*e));
    for (e, h, tf) in &q {
        let (was, next) = known.entry(e).or_insert_with(|| (h.state, now + rng.range(1.0, CHAT_GAP.1)));
        let near = tf.translation.distance(me.translation);
        // Разбуженный или вспугнутый; новый испуг на бегу — не новый писк.
        let scared = h.state != *was && matches!(h.state, State::Flee);
        let chat = now >= *next && !h.state.asleep() && h.state != State::Hide && near < CHAT_RANGE;
        *was = h.state;
        // Стайка пугается разом: писк не чаще раза в 0,15 с, иначе визг.
        if (scared || chat) && now - *last > 0.15 {
            *last = now;
            crate::sound::play_at(crate::sound::SfxId::Hamster, tf.translation);
        }
        if scared || now >= *next {
            *next = now + rng.range(CHAT_GAP.0, CHAT_GAP.1);
        }
    }
}

fn animate(roots: Query<(&Hamster, &Walker)>, mut parts: Query<(&Part, &ChildOf, &mut Transform)>) {
    for (part, parent, mut tf) in &mut parts {
        let Ok((h, w)) = roots.get(parent.parent()) else { continue };
        let (body, head) = h.pose(w.speed);
        *tf = match part {
            Part::Body => body,
            Part::Head => head,
            Part::Lids => head.with_scale(head.scale * (h.curl + h.flat).clamp(0.0, 1.0).max(0.01)),
            Part::Paw(i) => {
                let p = paws(h.phase, w.speed, h.sit, h.crouch)[*i];
                blend(blend(p, sleep_paw(*i, false), h.curl), sleep_paw(*i, true), h.flat)
            }
        };
    }
}

fn spawn_one(commands: &mut Commands, assets: &HamsterAssets, rng: &mut Rng, at: Vec3, coat: Coat) {
    let heading = rng.range(0.0, TAU);
    let timer = rng.range(0.3, 1.5);
    let seed = rng.range(0.0, 10.0);
    let scale = rng.range(SIZE.0, SIZE.1);
    build(commands, assets, coat, seed, at, heading, scale, timer);
}

#[allow(clippy::too_many_arguments)]
fn build(commands: &mut Commands, assets: &HamsterAssets, coat: Coat, seed: f32, at: Vec3, heading: f32, scale: f32, timer: f32) -> Entity {
    let [body, head, paw, lids] = assets.meshes(coat);
    let ham = Hamster { state: State::Idle, timer, t: 0.0, phase: 0.0, target: at.xz(), seed, crouch: 0.0, sit: 0.0, curl: 0.0, flat: 0.0 };
    let (body_tf, head_tf) = ham.pose(0.0);
    let root = commands
        .spawn((
            Critter { kind: Kind::Hamster, radius: RADIUS },
            Look(look_pack(coat, seed)),
            Walker::new(heading),
            ham,
            Transform::from_translation(at).with_rotation(Quat::from_rotation_y(heading)).with_scale(Vec3::splat(scale)),
            Visibility::default(),
        ))
        .id();
    for (part, mesh, tf) in [(Part::Body, body, body_tf), (Part::Head, head, head_tf), (Part::Lids, lids, head_tf.with_scale(Vec3::splat(0.01)))] {
        commands.spawn((part, Mesh3d(mesh), MeshMaterial3d(assets.mat.clone()), tf, Visibility::Inherited, NotShadowCaster, ChildOf(root)));
    }
    for (i, tf) in paws(0.0, 0.0, 0.0, 0.0).into_iter().enumerate() {
        commands.spawn((Part::Paw(i), Mesh3d(paw.clone()), MeshMaterial3d(assets.mat.clone()), tf, Visibility::Inherited, NotShadowCaster, ChildOf(root)));
    }
    root
}

#[allow(clippy::too_many_arguments)]
fn spawn(
    mut commands: Commands,
    time: Res<Time>,
    mut clock: Local<f32>,
    mut rng: ResMut<HamRng>,
    assets: Res<HamsterAssets>,
    obstacles: Res<Obstacles>,
    cuts: Res<GrassCuts>,
    shared: Res<Shared>,
    player: Query<&Transform, With<Player>>,
    critters: Query<(&Critter, &Transform)>,
) {
    *clock -= time.delta_secs();
    if *clock > 0.0 {
        return;
    }
    *clock = ROLL_SECS;
    let Ok(p) = player.single() else { return };
    let rng = &mut rng.0;
    // В сети — вокруг случайного игрока.
    let Some(p) = super::spawn_center(rng, &shared.players(Some(p.translation))) else { return };
    // Игрок в шахте или пещере — наверху никого не появляем.
    if p.y < terrain::surface_y(p.x, p.z) - 6.0 || count_near(&critters, Kind::Hamster, p) >= MAX_ALIVE {
        return;
    }
    let Some(spot) = spawn_spot(rng, p, RADIUS, &obstacles, 6) else { return };
    let (x, z) = (spot.x, spot.z);
    let chance = group_chance(terrain::amber_weight(x, z), terrain::biome_at(x, z) == terrain::Biome::Dunes);
    if rng.next() >= chance || grass_cover(spot.xz(), &cuts) < SPAWN_COVER {
        return;
    }
    let coat = Coat::pick(rng.next());
    spawn_one(&mut commands, &assets, rng, spot, coat);
    for _ in 1..group_size(rng.next()) {
        if let Some(at) = near_spot(rng, spot.xz(), 0.7, RADIUS, &obstacles) {
            let coat = Coat::pick(rng.next());
            spawn_one(&mut commands, &assets, rng, at, coat);
        }
    }
}

fn summon(mut commands: Commands, mut msgs: MessageReader<CritterSummon>, mut rng: ResMut<HamRng>, assets: Res<HamsterAssets>, obstacles: Res<Obstacles>) {
    let rng = &mut rng.0;
    for m in msgs.read().filter(|m| m.kind == Kind::Hamster) {
        let first = (rng.next() * Coat::ALL.len() as f32) as usize;
        for i in 0..m.count {
            if let Some(at) = near_spot(rng, m.at.xz(), 1.0, RADIUS, &obstacles) {
                spawn_one(&mut commands, &assets, rng, at, Coat::ALL[(first + i) % Coat::ALL.len()]);
            }
        }
    }
}

/// Замахнулся на хомячка — мгновенная смерть. Хомячок цел и прячется.
fn hit(mut hits: MessageReader<CritterHit>, mut q: Query<&mut Hamster>, mut damage: MessageWriter<Damage>) {
    for h in hits.read().filter(|h| h.kind == Kind::Hamster) {
        damage.write(Damage::kill(DamageCause::Hamster));
        if let Ok(mut ham) = q.get_mut(h.entity) {
            scare(&mut ham);
        }
    }
}

/// По хомячку замахнулись: прячется (и у хоста, когда замахнулся гость).
pub fn scare(ham: &mut Hamster) {
    ham.state = State::Hide;
    ham.t = 0.0;
    ham.timer = 6.0;
}

/// Отладка: `/critter pose sit|ball|flat` — все хомячки рядом на минуту в этой позе (для снимков).
fn pose_command(mut cmds: MessageReader<crate::chat::ChatCommand>, mut q: Query<&mut Hamster, Without<NetCritter>>) {
    for c in cmds.read() {
        let state = match c.0.trim().strip_prefix("critter pose ") {
            Some("sit") => State::Sit,
            Some("ball") => State::Ball,
            Some("flat") => State::Flat,
            _ => continue,
        };
        for mut h in &mut q {
            (h.state, h.t, h.timer) = (state, 0.0, 60.0);
        }
    }
}

/// Выпустить хомячка этой раскраски (из ведра, `crate::bucket`).
#[derive(Message, Clone, Copy)]
pub struct HamsterPut {
    pub at: Vec3,
    pub coat: Coat,
}

fn put(mut commands: Commands, mut msgs: MessageReader<HamsterPut>, mut rng: ResMut<HamRng>, assets: Res<HamsterAssets>) {
    for m in msgs.read() {
        spawn_one(&mut commands, &assets, &mut rng.0, m.at, m.coat);
    }
}

/// Хомячок выглядывает из ведра (м, хват в нуле): сидит столбиком, лапки на краю.
pub fn bucket_mesh(coat: Coat) -> Mesh {
    let k = 1.75;
    // Лицом к тому, кто держит, и чуть вбок.
    let base = Transform::from_xyz(0.0, 0.075, 0.0).with_rotation(Quat::from_rotation_y(PI * 0.86)).with_scale(Vec3::splat(k));
    let part = |g: Geo, tf: Transform| g.build().transformed_by(base * tf);
    let mut m = part(body_geo(coat), Transform::from_xyz(0.0, 0.020, 0.0).with_rotation(Quat::from_rotation_x(0.9)));
    let head = Transform::from_xyz(0.0, 0.066, -0.008).with_scale(Vec3::splat(HEAD_SCALE * 0.9));
    let paws = [-1.0f32, 1.0].map(|s| part(paw_geo(coat), Transform::from_xyz(s * 0.019, 0.036, -0.044).with_rotation(Quat::from_rotation_x(-0.5))));
    for p in [part(head_geo(coat), head)].iter().chain(&paws) {
        let _ = m.merge(p);
    }
    m
}

pub struct HamsterPlugin;

impl Plugin for HamsterPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<HamsterPut>().add_systems(Startup, setup).add_systems(
            Update,
            (
                spawn.run_if(crate::menu::playing).run_if(super::simulate),
                summon,
                put,
                hit,
                net_spawn,
                pose_command,
                (behave.run_if(super::simulate), puppet, animate, squeak).chain().run_if(crate::sky::ticking),
            ),
        );
    }
}

/// Модели для просмотра (`model_sheet`).
#[cfg(test)]
pub fn sheet() -> Vec<(String, Geo)> {
    let c = Coat::Classic;
    vec![("хомяк тело".into(), body_geo(c)), ("хомяк голова".into(), head_geo(c)), ("хомяк лапа".into(), paw_geo(c))]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coats_follow_weights_and_cover_all() {
        assert!((Coat::WEIGHTS.iter().sum::<f32>() - 1.0).abs() < 1e-5);
        let mut seen = std::collections::HashMap::new();
        for i in 0..1000 {
            *seen.entry(Coat::pick(i as f32 / 1000.0)).or_insert(0) += 1;
        }
        for (c, w) in Coat::ALL.into_iter().zip(Coat::WEIGHTS) {
            let n = seen[&c] as f32 / 1000.0;
            assert!((n - w).abs() < 0.01, "{c:?}: {n}");
        }
        assert_eq!(Coat::pick(0.0), Coat::Classic);
        assert_eq!(Coat::pick(0.9999), Coat::White);
        assert_eq!(Coat::pick(1.0), Coat::White);
    }

    #[test]
    fn groups_are_mostly_two_or_three() {
        let sizes: Vec<usize> = (0..100).map(|i| group_size(i as f32 / 100.0)).collect();
        assert!(sizes.iter().all(|n| (1..=3).contains(n)));
        let ones = sizes.iter().filter(|&&n| n == 1).count();
        assert!(ones > 0 && ones < 25, "один изредка: {ones}");
    }

    #[test]
    fn amber_forest_is_likelier_and_dunes_never() {
        assert_eq!(group_chance(1.0, true), 0.0);
        assert_eq!(group_chance(0.0, true), 0.0);
        let (dream, amber) = (group_chance(0.0, false), group_chance(1.0, false));
        assert!(dream >= 0.2 && amber < 1.0, "должны встречаться (просьба 2026-12-16)");
        assert!(amber > dream * 1.5);
        assert!(group_chance(0.5, false) > dream && group_chance(0.5, false) < amber);
        assert_eq!(group_chance(3.0, false), amber);
    }

    #[test]
    fn grass_cover_matches_nature_rule() {
        assert_eq!(tuft_chance(1.0, 1.0), 1.0);
        assert!(tuft_chance(0.0, 0.0) < 0.06, "у песка трава почти пропадает");
        assert!(tuft_chance(0.5, 1.0) > tuft_chance(0.1, 1.0));
    }

    #[test]
    fn models_are_small_round_and_finite() {
        for c in Coat::ALL {
            for (geo, name) in [(body_geo(c), "тело"), (head_geo(c), "голова")] {
                let tris = geo.triangles();
                assert!(!tris.is_empty());
                let mut lo = Vec3::MAX;
                let mut hi = Vec3::MIN;
                for (t, col) in &tris {
                    assert!(col.iter().all(|v| v.is_finite()), "{c:?} {name}");
                    for p in t {
                        assert!(p.is_finite(), "{c:?} {name}");
                        lo = lo.min(*p);
                        hi = hi.max(*p);
                    }
                }
                if name == "тело" {
                    let size = hi - lo;
                    assert!(size.z > 0.09 && size.z < 0.12, "длина {size}");
                    assert!(size.y < 0.07 && lo.y > -0.002, "низ на земле {lo}");
                }
            }
            // Нос на голове: весь хомячок 10–13 см до масштаба 0.82–0.95.
            let front = head_geo(c).triangles().iter().flat_map(|(t, _)| t.iter()).map(|p| (NECK + *p).z).fold(f32::MAX, f32::min);
            assert!(front > -0.085 && front < -0.07, "нос {front}");
        }
        let _ = body_geo(Coat::Golden).build();
    }

    #[test]
    fn paws_step_in_diagonal_pairs_and_touch_body() {
        // Стоит: лапки на месте; идёт: пары ЛП+ПЗ и ПП+ЛЗ в противофазе.
        let rest = paws(0.3, 0.0, 0.0, 0.0);
        for (p, r) in rest.iter().zip(PAWS) {
            assert!(p.translation.distance(r) < 1e-5);
        }
        let a = paws(0.0, DASH_SPEED, 0.0, 0.0);
        assert!((a[0].translation.y - a[3].translation.y).abs() < 1e-5);
        assert!(a[0].translation.y > a[1].translation.y + 0.004, "пары в противофазе");
        // Верх лапки уходит в тело (тело снизу на ~0.01 над землёй у лап).
        let top = paw_geo(Coat::Classic).triangles().iter().flat_map(|(t, _)| t.iter().map(|v| v.y)).fold(0.0f32, f32::max);
        assert!(top > 0.02, "лапка короткая: {top}");
        for s in [0.0, 1.0] {
            for p in paws(0.37, FLEE_SPEED, s, 1.0 - s) {
                assert!(p.translation.is_finite() && p.rotation.is_finite());
            }
        }
    }

    #[test]
    fn poses_are_finite_and_hiding_is_lower() {
        for s in State::ALL {
            for i in 0..50 {
                let t = i as f32 * 0.137;
                let (b, h) = pose(s, t, t * 3.0, if i % 2 == 0 { 0.0 } else { FLEE_SPEED }, 0.5, 0.5, 1.0);
                assert!(b.translation.is_finite() && b.rotation.is_finite() && b.scale.is_finite());
                assert!(h.translation.is_finite() && h.rotation.is_finite() && b.scale.min_element() > 0.5);
            }
        }
        let (stand, _) = pose(State::Idle, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        let (hidden, _) = pose(State::Hide, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0);
        assert!(hidden.translation.y < stand.translation.y - 0.01);
        assert!(hidden.scale.y < 0.8);
        // Сел умываться: нос выше, зад на месте.
        let (sat, _) = pose(State::Groom, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0);
        assert!(sat.transform_point(Vec3::new(0.0, 0.03, -0.04)).y > 0.05);
        assert!(sat.transform_point(HAUNCH).distance(HAUNCH + Vec3::Y * 0.006) < 1e-4, "зад на месте (тело на лапках на 6 мм выше)");
    }

    #[test]
    fn sleep_poses_lie_on_the_ground() {
        let span = |g: &Geo, tf: Transform| {
            g.triangles().iter().flat_map(|(t, _)| t.iter()).map(|p| tf.transform_point(*p)).fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(a, b), p| (a.min(p), b.max(p)))
        };
        let stand = span(&body_geo(Coat::Classic), pose(State::Idle, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0).0);
        for flat in [false, true] {
            for k in 0..20 {
                let (b, h) = sleep_pose(flat, k as f32 * 0.4, 0.0);
                for (lo, _) in [span(&body_geo(Coat::Classic), b), span(&head_geo(Coat::Classic), h)] {
                    assert!((-0.012..0.004).contains(&lo.y), "спит на земле (блинчик {flat}): {lo}");
                }
                let (lo, hi) = span(&body_geo(Coat::Classic), b);
                let size = hi - lo;
                if flat {
                    assert!(size.y < (stand.1.y - stand.0.y) * 0.75, "блинчик плоский: {size}");
                } else {
                    assert!((size.x / size.z - 1.0).abs() < 0.25, "клубок круглый: {size}");
                }
            }
        }
        assert!(State::ALL.len() < 256 && State::from_index(State::Flat.index()) == State::Flat);
    }

    #[test]
    fn headings_match_walker() {
        for a in [0.0f32, 0.7, -2.0, 3.0] {
            let mut w = Walker::new(a);
            let f = w.forward();
            assert!(wrap(heading_to(f) - a).abs() < 1e-4);
            steer(&mut w, Vec2::ZERO, f, TURN_CALM);
            assert!(w.turn.abs() < 1e-3, "уже смотрит туда");
        }
    }
}
