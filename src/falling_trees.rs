//! Редко вдали падает дерево (Prerelease Part 3, раздел 3.1): атмосфера, без объяснений.
//!
//! - Кто падает: настоящая пальма или клён из мира (`nature::Solid` с `Kind::Palm`) в 45–125 м от
//!   игрока, сбоку от взгляда — между 24° и 46° от середины по горизонтали («краем глаза»: в кадре,
//!   кадр по ширине ±53°, но не в центре), не за холмом (луч по рельефу). Иногда с ним соседнее
//!   дерево в 3–10 м, чуть позже и почти туда же.
//! - Не трогаем: лагерь (|x|,|z| < 70 м), места у пирса, тропинки и построек мира (`keep_clear` вокруг
//!   всей длины падения), постройки игрока (сетка `building::grid` и станции `craft::Placed`) ближе 30 м.
//! - Когда: только на поверхности, днём, в игре (не меню, не смерть, не титры, не снимки). Первое — не
//!   раньше 20–40 минут игры, дальше раз в 40–90 минут; часы идут, только пока событие возможно.
//!   Нет подходящего дерева — новая попытка через 20 с.
//! - Анимация: дерево целиком (своя модель) поворачивается вокруг основания ствола как стержень на
//!   шарнире: θ'' = 3g/(2L)·sin θ — сначала едва клонится, потом всё быстрее. Угол касания земли
//!   считается по рельефу (`land_angle`); на касании отскок (ω·−0,22) и пара затухающих подпрыгиваний.
//!   Глухой удар — `SfxId::Fall`, тихо и с задержкой звука (343 м/с).
//! - Сохранение: как у срубленного. С началом падения у дерева снимаются `PlanIdx`, `Solid` и
//!   препятствие: `stream::nature_state` и выгрузка чанка записывают ключ в срубленное, после
//!   загрузки дерева нет. Лежащее дерево — только картинка до выгрузки чанка (`ChunkOf`).
//! - Отладка: `/event tree` — уронить сейчас (без ожидания; если сбоку нет дерева — любое впереди).

use crate::nature::{Body, Kind, Obstacles, PlanIdx, Solid};
use crate::nature::models::Rng;
use crate::player::PlayerCamera;
use crate::world::ChunkOf;
use crate::world::terrain;
use bevy::prelude::*;

/// Дальность, м (туман кончается на 230 м, на 120 м дерево ещё хорошо видно).
const NEAR: f32 = 45.0;
const FAR: f32 = 125.0;
/// Угол от середины взгляда по горизонтали, градусы: «краем глаза».
const CONE_IN: f32 = 24.0;
const CONE_OUT: f32 = 46.0;
/// Для `/event tree`, если сбоку ничего нет: впереди.
const FORCED_OUT: f32 = 50.0;
/// Секунды игры до первого падения и между падениями.
const FIRST: (f32, f32) = (1200.0, 2400.0);
const WAIT: (f32, f32) = (2400.0, 5400.0);
const RETRY: f32 = 20.0;
/// Шанс, что падает и соседнее дерево, и где его искать, м.
const PAIR_CHANCE: f32 = 0.4;
const PAIR_DIST: (f32, f32) = (3.0, 10.0);
/// Лагерь в начале координат (у него `REACH` 48 м) и постройки игрока.
const CAMP_CLEAR: f32 = 70.0;
const BUILD_CLEAR: f32 = 30.0;
/// Ускорение свободного падения, начальный наклон и толчок.
const G: f32 = 9.81;
const START_TILT: f32 = 0.035;
const START_SPIN: f32 = 0.06;
/// Отскок от земли: доля скорости, сколько раз, когда успокоилось.
const BOUNCE: f32 = 0.22;
const MAX_BOUNCES: u32 = 3;
const SETTLE_SPIN: f32 = 0.12;
/// Звук: откуда играть (тише, чем у игрока) и скорость звука.
const THUD_AT: f32 = 20.0;
const SOUND_SPEED: f32 = 343.0;

/// Угол наклона дерева от вертикали: стержень на шарнире у основания.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fall {
    pub theta: f32,
    pub omega: f32,
    /// Угол, на котором крона касается земли.
    pub land: f32,
    /// 3g/(2L).
    k: f32,
    pub bounces: u32,
    pub done: bool,
}

impl Fall {
    pub fn new(height: f32, land: f32) -> Self {
        let len = if height.is_finite() { height.max(4.0) } else { 8.0 };
        let land = if land.is_finite() { land.clamp(0.9, 1.75) } else { 1.5 };
        Self { theta: START_TILT, omega: START_SPIN, land, k: 1.5 * G / len, bounces: 0, done: false }
    }

    /// Шаг времени. `true` — в этот шаг дерево впервые ударилось о землю.
    pub fn step(&mut self, dt: f32) -> bool {
        if self.done || !dt.is_finite() || dt <= 0.0 {
            return false;
        }
        let mut hit = false;
        let n = (dt / (1.0 / 240.0)).ceil().clamp(1.0, 64.0) as u32;
        let h = dt.min(0.25) / n as f32;
        for _ in 0..n {
            self.omega += self.k * self.theta.sin() * h;
            // Лёгкое сопротивление воздуха и кроны.
            self.omega *= 1.0 - 0.15 * h;
            self.theta += self.omega * h;
            if self.theta >= self.land {
                self.theta = self.land;
                if self.bounces == 0 {
                    hit = true;
                }
                self.bounces += 1;
                if self.bounces > MAX_BOUNCES || self.omega.abs() * BOUNCE < SETTLE_SPIN {
                    self.omega = 0.0;
                    self.done = true;
                    break;
                }
                self.omega = -self.omega * BOUNCE;
            }
        }
        if !self.theta.is_finite() || !self.omega.is_finite() {
            *self = Self { theta: self.land, omega: 0.0, done: true, ..*self };
        }
        hit
    }
}

/// Угол от вертикали, на котором падающее по `dir` дерево высотой `height` с основанием `base`
/// ляжет на землю `ground(x, z)`: первая точка ствола или кроны, коснувшаяся рельефа.
pub fn land_angle(base: Vec3, dir: Vec3, height: f32, ground: impl Fn(f32, f32) -> f32) -> f32 {
    let dir = Vec3::new(dir.x, 0.0, dir.z).normalize_or(Vec3::X);
    let mut theta = 0.3f32;
    while theta < 1.75 {
        let touches = [0.45f32, 0.7, 0.9, 1.0].iter().any(|&s| {
            let r = height * s;
            let p = base + dir * (r * theta.sin()) + Vec3::Y * (r * theta.cos());
            // Крона толще ствола: верх ложится раньше.
            p.y <= ground(p.x, p.z) + 0.15 + s * 0.6
        });
        if touches {
            return theta.clamp(0.9, 1.75);
        }
        theta += 0.02;
    }
    1.75
}

/// Горизонтальный угол (градусы) между взглядом и направлением на точку, и расстояние.
pub fn view_angle(eye: Vec3, forward: Vec3, at: Vec3) -> Option<(f32, f32)> {
    let f = Vec2::new(forward.x, forward.z).try_normalize()?;
    let d = at.xz() - eye.xz();
    let dist = d.length();
    let to = d.try_normalize()?;
    Some((f.dot(to).clamp(-1.0, 1.0).acos().to_degrees(), dist))
}

/// Дерево видно краем глаза: в кадре, но не в середине, и на нужном расстоянии.
pub fn peripheral(eye: Vec3, forward: Vec3, at: Vec3) -> bool {
    view_angle(eye, forward, at).is_some_and(|(a, d)| (CONE_IN..=CONE_OUT).contains(&a) && (NEAR..=FAR).contains(&d))
}

/// Рельеф не закрывает точку `to` от глаз.
pub fn line_clear(eye: Vec3, to: Vec3, ground: impl Fn(f32, f32) -> f32) -> bool {
    (1..24).all(|i| {
        let p = eye.lerp(to, i as f32 / 24.0);
        ground(p.x, p.z) < p.y - 0.3
    })
}

/// Падающее дерево. `wait` — пауза перед началом (второе дерево), `thud` — через сколько удар.
#[derive(Component)]
struct Falling {
    fall: Fall,
    rest: Quat,
    axis: Vec3,
    wait: f32,
    thud: Option<f32>,
    at: Vec3,
}

#[derive(Resource)]
pub struct FallingTrees {
    left: f32,
    rng: Rng,
    forced: bool,
}

impl Default for FallingTrees {
    fn default() -> Self {
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(7, |d| d.as_nanos() as u64);
        let mut rng = Rng::new(seed);
        Self { left: rng.range(FIRST.0, FIRST.1), rng, forced: false }
    }
}

/// Новый мир или другое сохранение: отсчёт заново (`regen::regenerate`).
pub fn reset(world: &mut World) {
    world.insert_resource(FallingTrees::default());
}

fn debug_cmd(mut cmds: MessageReader<crate::chat::ChatCommand>, mut state: ResMut<FallingTrees>) {
    for c in cmds.read() {
        let parts: Vec<&str> = c.0.split_whitespace().collect();
        if parts.first() != Some(&"event") {
            continue;
        }
        // Остальное (`/event wind|noise`, состояние) — у `atmosphere`.
        if parts.get(1) == Some(&"tree") {
            state.forced = true;
        }
    }
}

/// В меню отсчёт до первого падения начинается заново.
fn menu_reset(screen: Res<crate::menu::Screen>, mut state: ResMut<FallingTrees>) {
    use crate::menu::Screen;
    if matches!(*screen, Screen::Main | Screen::Worlds | Screen::Create) && screen.is_changed() {
        let s = &mut *state;
        s.left = s.rng.range(FIRST.0, FIRST.1);
    }
}

/// Рядом постройки игрока.
fn near_build(at: Vec3, placed: &Query<&Transform, With<crate::craft::Placed>>) -> bool {
    use crate::building::grid;
    if placed.iter().any(|t| t.translation.xz().distance(at.xz()) < BUILD_CLEAR) {
        return true;
    }
    let half = grid::CHUNK as f32 * grid::CELL * 0.5;
    grid::with(|g| {
        g.chunk_keys().iter().any(|k| {
            let c = (k.as_vec3() * grid::CHUNK as f32) * grid::CELL + Vec3::splat(half);
            c.xz().distance(at.xz()) < BUILD_CLEAR + half * 1.42
        })
    })
    .unwrap_or(false)
}

/// Дерево можно ронять по `dir`: не лагерь, не пирс и тропинки, не постройки.
fn safe_spot(at: Vec3, dir: Vec3, height: f32, placed: &Query<&Transform, With<crate::craft::Placed>>) -> bool {
    if at.x.abs() < CAMP_CLEAR && at.z.abs() < CAMP_CLEAR {
        return false;
    }
    let clear = |p: Vec3| crate::camp::layout::keep_clear(p.x, p.z) || crate::structures::sites::keep_clear(p.x, p.z);
    if (0..=6).any(|i| clear(at + dir * (height + 2.0) * i as f32 / 6.0)) {
        return false;
    }
    !near_build(at, placed)
}

type Trees<'w, 's> = Query<'w, 's, (Entity, &'static Transform, &'static Solid), (With<PlanIdx>, With<ChunkOf>, Without<Falling>, Without<crate::farm::trees::Grown>)>;

#[allow(clippy::too_many_arguments)]
fn schedule(
    time: Res<Time>,
    sky: Res<crate::sky::SkyState>,
    under: Res<crate::water::Underwater>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    trees: Trees,
    falling: Query<&Falling>,
    placed: Query<&Transform, With<crate::craft::Placed>>,
    mut state: ResMut<FallingTrees>,
    mut obstacles: ResMut<Obstacles>,
    mut commands: Commands,
) {
    let Ok(cam) = camera.single() else {
        return;
    };
    let eye = cam.translation();
    let forward = cam.forward().as_vec3();
    let forced = std::mem::take(&mut state.forced);
    let surface = eye.y > crate::camp::mine::MINE_TOP + 4.0 && !under.active();
    let allowed = surface && sky.day > 0.35 && !crate::sector::ending::playing() && !crate::shot::active() && !falling.iter().any(|f| !f.fall.done);
    if !forced {
        if !allowed {
            return;
        }
        state.left -= time.delta_secs();
        if state.left > 0.0 {
            return;
        }
    }
    let s = &mut *state;
    // Кандидаты: сбоку от взгляда; для отладки, если сбоку нет, — впереди.
    let pick = |ok: &dyn Fn(Vec3) -> bool| {
        let mut best: Vec<(Entity, Vec3, f32)> = Vec::new();
        for (e, tf, sd) in &trees {
            let (Kind::Palm, Body::Trunk { height, .. }) = (sd.kind, sd.body) else {
                continue;
            };
            let at = tf.translation;
            if !ok(at) || at.y < crate::water::WATER_Y {
                continue;
            }
            if !line_clear(eye, at + Vec3::Y * height * 0.6, terrain::surface_y) {
                continue;
            }
            best.push((e, at, height));
        }
        best
    };
    let mut list = pick(&|at| peripheral(eye, forward, at));
    if forced && list.is_empty() {
        list = pick(&|at| view_angle(eye, forward, at).is_some_and(|(a, d)| a <= FORCED_OUT && (NEAR..=FAR).contains(&d)));
    }
    // Случайный порядок, первое подходящее место.
    let mut chosen = None;
    for _ in 0..list.len().min(12) {
        let i = (s.rng.next() * list.len() as f32) as usize % list.len();
        let (e, at, height) = list.swap_remove(i);
        // Падает поперёк взгляда (так видно силуэт), ±35°.
        let to = (at - eye).xz().normalize_or(Vec2::X);
        let side = if s.rng.next() < 0.5 { 1.0 } else { -1.0 };
        let perp = Vec2::new(-to.y, to.x) * side;
        let dir2 = Vec2::from_angle(s.rng.range(-0.6, 0.6)).rotate(perp);
        let dir = Vec3::new(dir2.x, 0.0, dir2.y);
        if safe_spot(at, dir, height, &placed) {
            chosen = Some((e, at, height, dir));
            break;
        }
    }
    let Some((e, at, height, dir)) = chosen else {
        s.left = RETRY;
        if forced {
            info!("/event tree: нет дерева в {NEAR:.0}–{FAR:.0} м");
        }
        return;
    };
    s.left = s.rng.range(WAIT.0, WAIT.1);
    let mut start = |e: Entity, at: Vec3, height: f32, dir: Vec3, wait: f32, obstacles: &mut Obstacles, tf: &Transform, sd: &Solid| {
        if let Some(id) = sd.obstacle {
            obstacles.remove(id, at.xz());
        }
        let land = land_angle(at, dir, height, terrain::surface_y);
        let delay = at.distance(eye) / SOUND_SPEED;
        commands.entity(e).remove::<(Solid, PlanIdx)>().insert(Falling {
            fall: Fall::new(height, land),
            rest: tf.rotation,
            axis: Vec3::Y.cross(dir).normalize_or(Vec3::X),
            wait,
            thud: Some(delay),
            at,
        });
    };
    let Ok((_, tf, sd)) = trees.get(e) else {
        return;
    };
    start(e, at, height, dir, 0.0, &mut obstacles, tf, sd);
    debug!("падает дерево в {:.0} м", at.distance(eye));
    // Соседнее дерево.
    if s.rng.next() < PAIR_CHANCE {
        let near = trees.iter().find(|(o, tf, sd)| {
            let d = tf.translation.xz().distance(at.xz());
            *o != e && sd.kind == Kind::Palm && (PAIR_DIST.0..=PAIR_DIST.1).contains(&d)
        });
        if let Some((o, tf2, sd2)) = near
            && let Body::Trunk { height: h2, .. } = sd2.body
        {
            let dir2 = Quat::from_rotation_y(s.rng.range(-0.35, 0.35)) * dir;
            if safe_spot(tf2.translation, dir2, h2, &placed) {
                let wait = s.rng.range(0.4, 1.4);
                start(o, tf2.translation, h2, dir2, wait, &mut obstacles, tf2, sd2);
            }
        }
    }
}

fn animate(time: Res<Time>, camera: Query<&GlobalTransform, With<PlayerCamera>>, mut q: Query<(&mut Falling, &mut Transform)>) {
    let dt = time.delta_secs();
    let eye = camera.single().map(|c| c.translation()).ok();
    for (mut f, mut tf) in &mut q {
        if f.wait > 0.0 {
            f.wait -= dt;
            continue;
        }
        if let Some(t) = f.thud
            && f.fall.bounces > 0
        {
            f.thud = Some(t - dt);
            if t - dt <= 0.0 {
                f.thud = None;
                // Тихий удар издалека: звук ставится по пути к дереву, ближе края слышимости.
                if let Some(eye) = eye {
                    let to = (f.at - eye).normalize_or(Vec3::X);
                    crate::sound::play_at(crate::sound::SfxId::Fall, eye + to * THUD_AT);
                }
            }
        }
        if f.fall.done {
            continue;
        }
        f.fall.step(dt);
        tf.rotation = Quat::from_axis_angle(f.axis, f.fall.theta) * f.rest;
    }
}

pub struct FallingTreesPlugin;

impl Plugin for FallingTreesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<FallingTrees>().add_systems(
            Update,
            (debug_cmd, menu_reset, schedule.run_if(crate::menu::playing), animate).chain(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peripheral_cone_and_distance() {
        let eye = Vec3::new(0.0, 10.0, 0.0);
        let fwd = Vec3::NEG_Z;
        let at = |deg: f32, d: f32| {
            let a = deg.to_radians();
            Vec3::new(a.sin() * d, 5.0, -a.cos() * d)
        };
        assert!(!peripheral(eye, fwd, at(0.0, 80.0)), "в центре взгляда — нет");
        assert!(!peripheral(eye, fwd, at(10.0, 80.0)));
        assert!(peripheral(eye, fwd, at(35.0, 80.0)));
        assert!(peripheral(eye, fwd, at(-35.0, 80.0)), "с любой стороны");
        assert!(!peripheral(eye, fwd, at(70.0, 80.0)), "вне кадра — нет");
        assert!(!peripheral(eye, fwd, at(180.0, 80.0)), "сзади — нет");
        assert!(!peripheral(eye, fwd, at(35.0, 20.0)), "близко — нет");
        assert!(!peripheral(eye, fwd, at(35.0, 200.0)), "далеко — нет");
        // Взгляд вверх-вниз не мешает: считается по горизонтали.
        assert!(peripheral(eye, Vec3::new(0.0, -0.8, -0.6), at(35.0, 80.0)));
        // Взгляд строго вверх: направления нет.
        assert!(!peripheral(eye, Vec3::Y, at(35.0, 80.0)));
    }

    #[test]
    fn hill_hides_tree() {
        let eye = Vec3::new(0.0, 10.0, 0.0);
        let tree = Vec3::new(0.0, 8.0, -80.0);
        assert!(line_clear(eye, tree, |_, _| 0.0));
        assert!(!line_clear(eye, tree, |_, z| if (-50.0..-30.0).contains(&z) { 30.0 } else { 0.0 }));
    }

    #[test]
    fn fall_curve_accelerates_lands_and_stays_finite() {
        for height in [3.0, 6.0, 9.0, 14.0, 0.0, f32::NAN] {
            for land in [0.9, 1.4, 1.57, 1.75, f32::NAN, -3.0] {
                let mut f = Fall::new(height, land);
                let mut t = 0.0;
                let mut hits = 0;
                let mut prev_omega = f.omega;
                let mut accelerating = true;
                while !f.done && t < 20.0 {
                    if f.step(1.0 / 60.0) {
                        hits += 1;
                    }
                    assert!(f.theta.is_finite() && f.omega.is_finite());
                    assert!(f.theta <= f.land + 1e-5 && f.theta >= 0.0);
                    if f.bounces == 0 {
                        accelerating &= f.omega >= prev_omega - 1e-4;
                        prev_omega = f.omega;
                    }
                    t += 1.0 / 60.0;
                }
                assert!(f.done, "h {height} land {land}: не упало за 20 с");
                assert_eq!(hits, 1);
                assert!(accelerating, "до удара всё быстрее");
                assert!((f.theta - f.land).abs() < 1e-5);
                // Не мгновенно и не вечно: дерево клонится заметно, но за несколько секунд.
                assert!((1.2..8.0).contains(&t), "h {height}: {t} с");
            }
        }
    }

    #[test]
    fn odd_time_steps_are_safe() {
        let mut f = Fall::new(8.0, 1.5);
        for dt in [0.0, -1.0, f32::NAN, f32::INFINITY, 5.0, 1e-7] {
            f.step(dt);
            assert!(f.theta.is_finite() && f.omega.is_finite());
        }
    }

    #[test]
    fn land_angle_follows_slope() {
        let base = Vec3::ZERO;
        let flat = land_angle(base, Vec3::X, 10.0, |_, _| 0.0);
        let down = land_angle(base, Vec3::X, 10.0, |x, _| -0.5 * x);
        let up = land_angle(base, Vec3::X, 10.0, |x, _| 0.5 * x);
        assert!((1.2..1.6).contains(&flat), "{flat}");
        assert!(down > flat && up < flat, "{up} {flat} {down}");
        for a in [flat, down, up, land_angle(base, Vec3::ZERO, f32::NAN, |_, _| 0.0)] {
            assert!(a.is_finite() && (0.9..=1.75).contains(&a));
        }
    }
}
