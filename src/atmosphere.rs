//! Случайные события атмосферы (Prerelease Part 3, п. 2.2 «Жуткий шум»): страх без скримеров, редко
//! и без объяснений.
//!
//! - В шахте: жуткий шум и сразу (через `GUST_AT`) порыв ветра вдоль хода: направление — самое
//!   длинное свободное (`wind_dir`), путь ветра по середине хода с поворотами и спусками
//!   (`trace`, `Flow`). Звук, лёгкая тряска, по пути летят клубы пыли и дыма (`wind_puffs`).
//!   Пламя факела клонится вдоль хода у факела (`flame_pose`, поворот вокруг основания пламени),
//!   сжимается и гаснет, когда до него доходит ветер. Через `DARK_SECS` (+ разброс)
//!   факелы по одному загораются. Сообщений в чат нет (просьба пользователя 2026-12-11).
//!   Факел в руке не гаснет, только приседает на полторы секунды (`Gust::held`): игрок прикрывает
//!   его рукой, и в полной темноте при налобном фонаре игра не превращается в поиск стены наощупь.
//! - На поверхности: только шум, в разы реже.
//!
//! Расписание (`Scheduler`) идёт по своим часам `Clock`: они стоят в меню, паузе, при смерти и
//! пробуждении, в титрах и в техническом секторе. Первые `GRACE` секунды игры событий нет, между
//! событиями не меньше `GAP`; дальше раз в `CHECK` секунд бросок со средним сроком `MINE_MEAN`
//! в шахте и `SURFACE_MEAN` наверху.
//!
//! Где игрок: `underground` — ниже `mine::MINE_TOP` (шахта лагеря) или в ходах заброшенных шахт
//! (`oldmine::darkness`), кроме технического сектора — так же темноту выбирает `underground::ambience`.
//!
//! Факелы: поставленные игроком (`craft::Placed` с `Item::Torch`, свет — `LightSource.power`) и факелы
//! шахты (`underground::TorchLight`, яркость — `MineLight.base`). На корень факела вешается `Snuffed`
//! с прежними значениями света и видимостью пламени; по окончании они ставятся обратно ровно такими
//! же (негоревший остаётся негоревшим), компонент снимается. В сохранение ничего не пишется: факелы
//! шахты строятся из плана, у поставленных в файле только место и поворот.
//!
//! Отладка: `/event wind` — событие шахты прямо сейчас, `/event noise` — только шум, `/event` — состояние.

use bevy::camera::primitives::Aabb;
use bevy::light::NotShadowCaster;

use crate::camp::underground::{MineLight, TorchLight};
use crate::craft::Placed;
use crate::inventory::Item;
use crate::player::PlayerCamera;
use crate::qol::light_sources::LightSource;
use crate::sound::{Sfx, SfxId};
use bevy::prelude::*;
use std::sync::Arc;

/// Без событий первые столько секунд игры в сессии.
const GRACE: f32 = 10.0 * 60.0;
/// Не меньше стольких секунд между событиями.
const GAP: f32 = 20.0 * 60.0;
/// Бросок раз в столько секунд.
const CHECK: f32 = 10.0;
/// Средний срок до события в шахте (после `GAP`), с.
const MINE_MEAN: f32 = 25.0 * 60.0;
/// Наверху — в пять раз реже.
const SURFACE_MEAN: f32 = 125.0 * 60.0;

/// Шум звучит на таком расстоянии от игрока, с той стороны, откуда дует (стрелка в субтитрах), м.
const NOISE_DIST: f32 = 3.0;
/// Порыв ветра почти сразу за шумом: они вместе (просьба пользователя 2026-12-11), с.
const GUST_AT: f32 = 0.3;
/// Тряска камеры от порыва (травма 0..1, сила — её квадрат).
const GUST_SHAKE: f32 = 0.2;
/// Гаснут факелы не дальше, м.
const SNUFF_RADIUS: f32 = 40.0;
/// Ветер идёт по ходу со скоростью, м/с (облака и гаснущие факелы).
const GUST_SPEED: f32 = 10.0;
/// Пламя клонится по ветру за `LEAN_SECS`, через `BLOW_SECS` после прихода ветра гаснет.
const LEAN_SECS: f32 = 0.3;
const BLOW_SECS: f32 = 0.7;
/// Наклон пламени по ветру, рад.
const LEAN: f32 = 1.2;
/// Облака ветра: сколько за порыв и за сколько секунд; рождаются в первых `PUFF_LEAD` м пути.
const PUFFS: usize = 60;
const PUFF_SECS: f32 = 1.4;
const PUFF_LEAD: f32 = 2.0;
/// Цвет пыли (тусклый, шахта тёмная).
const DUST: [f32; 3] = [0.55, 0.52, 0.47];
/// Путь ветра: шаг, сколько метров против ветра от игрока и по ветру.
const TRACE_STEP: f32 = 0.75;
const BACK_TRACE: f32 = 8.0;
const FWD_TRACE: f32 = 32.0;
/// Факел темно столько секунд, плюс разброс `DARK_JITTER`.
const DARK_SECS: f32 = 10.0;
const DARK_JITTER: f32 = 4.0;
/// Свет гаснет и разгорается за столько секунд.
const OUT_SECS: f32 = 0.25;
const BACK_SECS: f32 = 0.8;
/// Факел в руке приседает на столько секунд и до такой доли яркости.
const HELD_SECS: f32 = 1.6;
const HELD_LOW: f32 = 0.35;

/// Что за событие.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// Жуткий шум без последствий (поверхность).
    Noise,
    /// Шум, порыв ветра, факелы гаснут (шахта).
    Wind,
}

/// Где игрок для расписания.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// Меню, пауза, смерть, титры, технический сектор: часы стоят.
    Away,
    Surface,
    Mine,
}

/// Под землёй (шахта лагеря или ходы заброшенных шахт), не в техническом секторе.
pub fn underground(p: Vec3) -> bool {
    !crate::sector::inside(p) && (p.y < crate::camp::mine::MINE_TOP || crate::camp::oldmine::darkness(p) > 0.5)
}

/// Расписание событий: чистая логика, проверяется тестами.
#[derive(Resource, Debug, Clone)]
pub struct Scheduler {
    /// Секунд игры в этой сессии.
    played: f32,
    /// Секунд с прошлого события.
    since: f32,
    /// Накоплено до следующего броска.
    tick: f32,
    rng: u32,
}

impl Scheduler {
    fn new(seed: u32) -> Self {
        Self { played: 0.0, since: GAP, tick: 0.0, rng: seed.max(1) }
    }

    /// 0..1.
    fn roll(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        (self.rng % 1_000_000) as f32 / 1_000_000.0
    }

    /// Прошло `dt` секунд там, где игрок. Событие — если выпало.
    pub fn step(&mut self, dt: f32, place: Place) -> Option<Event> {
        if place == Place::Away {
            return None;
        }
        self.played += dt;
        self.since += dt;
        self.tick += dt;
        if self.tick < CHECK {
            return None;
        }
        self.tick -= CHECK;
        if self.played < GRACE || self.since < GAP {
            return None;
        }
        let (mean, event) = if place == Place::Mine { (MINE_MEAN, Event::Wind) } else { (SURFACE_MEAN, Event::Noise) };
        if self.roll() < CHECK / mean {
            self.since = 0.0;
            return Some(event);
        }
        None
    }

    /// Событие вызвали вручную: отсчёт промежутка заново.
    fn forced(&mut self) {
        self.since = 0.0;
    }
}

impl Default for Scheduler {
    fn default() -> Self {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos() ^ d.as_secs() as u32).unwrap_or(0x5EED);
        Self::new(t)
    }
}

/// Часы событий: идут только в игре (пауза события тоже останавливает).
#[derive(Resource, Default)]
struct Clock(f32);

/// Яркость факела в руке (`qol::torch::held`): 1 обычно, меньше — в порыв ветра.
#[derive(Resource)]
pub struct Gust {
    pub held: f32,
}

impl Default for Gust {
    fn default() -> Self {
        Self { held: 1.0 }
    }
}

/// Идущее событие.
#[derive(Resource, Default)]
struct Running(Option<Live>);

struct Live {
    event: Event,
    /// Начало по `Clock`.
    start: f32,
    /// Откуда шум.
    from: Vec3,
    /// Куда дует ветер (по горизонтали, единичный).
    dir: Vec3,
    /// Путь ветра по ходу (`flow_through`).
    flow: Arc<Flow>,
    /// Сколько облаков уже пущено.
    puffs: usize,
    noise_done: bool,
    gust_done: bool,
}

/// Факел погашен порывом: прежний свет и пламя, когда погас и когда вернётся (по `Clock`).
#[derive(Component, Debug)]
struct Snuffed {
    /// Ветер дошёл до факела: пламя клонится.
    arrive: f32,
    out: f32,
    back: f32,
    lights: Vec<(Entity, Lamp, f32)>,
    flames: Vec<Flame>,
}

/// Пламя погашенного факела: прежние видимость и место, основание пламени и ось наклона по ветру
/// (в осях самого пламени).
#[derive(Debug, Clone, Copy)]
struct Flame {
    e: Entity,
    vis: Visibility,
    tf: Transform,
    pivot: Vec3,
    axis: Vec3,
}

/// Наклон пламени по ветру (0..1) и его размер (0..1) в момент `now`: до ветра ровно, потом
/// клонится за `LEAN_SECS`, с `out` сжимается за `OUT_SECS`, с `back` снова растёт прямым.
fn flame_pose(now: f32, arrive: f32, out: f32, back: f32) -> (f32, f32) {
    if now < arrive {
        return (0.0, 1.0);
    }
    if now >= back {
        return (0.0, ((now - back) / BACK_SECS).clamp(0.0, 1.0));
    }
    let k = ((now - arrive) / LEAN_SECS).clamp(0.0, 1.0);
    let lean = k * k * (3.0 - 2.0 * k);
    let size = if now < out { 1.0 } else { (1.0 - (now - out) / OUT_SECS).max(0.0) };
    (lean, size)
}

/// Место пламени: повёрнуто на `angle` и сжато до `size` вокруг своего основания.
fn blown(f: &Flame, angle: f32, size: f32) -> Transform {
    let rot = Quat::from_axis_angle(f.axis, angle);
    let local = f.pivot - rot * (f.pivot * size);
    Transform { translation: f.tf.translation + f.tf.rotation * (f.tf.scale * local), rotation: f.tf.rotation * rot, scale: f.tf.scale * size }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lamp {
    /// `LightSource.power`.
    Qol,
    /// `MineLight.base`.
    Mine,
}

/// Доля света факела в момент `now`: 1 → 0 за `OUT_SECS` с `out`, темно до `back`, 0 → 1 за `BACK_SECS`.
fn light_factor(now: f32, out: f32, back: f32) -> f32 {
    if now < out {
        1.0
    } else if now < back {
        (1.0 - (now - out) / OUT_SECS).max(0.0)
    } else {
        ((now - back) / BACK_SECS).min(1.0)
    }
}

/// Факел в руке через `t` секунд после порыва.
fn held_factor(t: f32) -> f32 {
    if !(0.0..HELD_SECS).contains(&t) {
        return 1.0;
    }
    let dip = (std::f32::consts::PI * t / HELD_SECS).sin();
    1.0 - (1.0 - HELD_LOW) * dip * (0.85 + 0.15 * (t * 37.0).sin())
}

/// Свет (сущность, вид, прежняя яркость) и пламя одного факела.
type Captured = (Vec<(Entity, Lamp, f32)>, Vec<Flame>);
/// Меши детей факела: видимость, место, мир, рамка (основание пламени).
type FlameMeshes<'w, 's> = Query<'w, 's, (&'static Visibility, &'static Transform, &'static GlobalTransform, Option<&'static Aabb>), With<Mesh3d>>;

/// Запомнить свет и пламя факела (дети корня). Свет — `LightSource` или `MineLight`, пламя — меш.
/// `dir` — куда дует ветер в мире.
fn capture(kids: Option<&Children>, qol: &Query<&mut LightSource>, mine: &Query<&mut MineLight>, meshes: &FlameMeshes, dir: Vec3) -> Captured {
    let (mut lights, mut flames) = (Vec::new(), Vec::new());
    for c in kids.into_iter().flat_map(|k| k.iter()) {
        if let Ok(l) = qol.get(c) {
            lights.push((c, Lamp::Qol, l.power));
        } else if let Ok(l) = mine.get(c) {
            lights.push((c, Lamp::Mine, l.base));
        } else if let Ok((v, tf, gt, aabb)) = meshes.get(c) {
            let pivot = aabb.map_or(Vec3::Y * 0.47, |a| Vec3::new(a.center.x, a.center.y - a.half_extents.y, a.center.z));
            let d = gt.rotation().inverse() * dir;
            let axis = Vec3::Y.cross(d - Vec3::Y * d.y).try_normalize().unwrap_or(Vec3::X);
            flames.push(Flame { e: c, vis: *v, tf: *tf, pivot, axis });
        }
    }
    (lights, flames)
}

/// Свет и пламя погашенных факелов; по окончании — ровно прежние значения.
fn relight(
    mut commands: Commands,
    clock: Res<Clock>,
    roots: Query<(Entity, &Snuffed)>,
    mut qol: Query<&mut LightSource>,
    mut mine: Query<&mut MineLight>,
    mut meshes: Query<(&mut Visibility, &mut Transform), With<Mesh3d>>,
) {
    let now = clock.0;
    for (root, s) in &roots {
        let done = now >= s.back + BACK_SECS;
        let (lean, size) = flame_pose(now, s.arrive, s.out, s.back);
        // Пламя легло по ветру — света меньше; дальше гаснет и разгорается как раньше.
        let dim = if now < s.back { 1.0 - 0.4 * lean } else { 1.0 };
        let k = if done { 1.0 } else { light_factor(now, s.out, s.back) * dim };
        for &(e, lamp, saved) in &s.lights {
            match lamp {
                Lamp::Qol => {
                    if let Ok(mut l) = qol.get_mut(e) {
                        l.power = saved * k;
                    }
                }
                Lamp::Mine => {
                    if let Ok(mut l) = mine.get_mut(e) {
                        l.base = saved * k;
                    }
                }
            }
        }
        let dark = size <= 0.001 && now < s.back;
        for f in &s.flames {
            if let Ok((mut v, mut tf)) = meshes.get_mut(f.e) {
                v.set_if_neq(if dark { Visibility::Hidden } else { f.vis });
                // Лёгкое дрожание на ветру.
                let angle = lean * LEAN * (1.0 + 0.08 * (now * 23.0 + f.pivot.x * 7.0).sin());
                *tf = if done { f.tf } else { blown(f, angle, size.max(0.001)) };
            }
        }
        if done && let Ok(mut c) = commands.get_entity(root) {
            c.remove::<Snuffed>();
        }
    }
}

/// Где игрок для расписания.
fn place_of(screen: &crate::menu::Screen, alive: bool, cam: Option<Vec3>) -> Place {
    let Some(p) = cam else { return Place::Away };
    if *screen != crate::menu::Screen::Playing || !alive || crate::sector::ending::playing() || crate::sector::inside(p) || crate::structures::fort::inside(p) {
        return Place::Away;
    }
    if underground(p) { Place::Mine } else { Place::Surface }
}

#[allow(clippy::too_many_arguments)]
fn schedule(
    time: Res<Time>,
    screen: Res<crate::menu::Screen>,
    death: Option<Res<crate::death_system::DeathState>>,
    cam: Query<&GlobalTransform, With<PlayerCamera>>,
    mut sched: ResMut<Scheduler>,
    mut clock: ResMut<Clock>,
    mut running: ResMut<Running>,
    mut cmds: MessageReader<crate::chat::ChatCommand>,
    mut chat: ResMut<crate::chat::ChatState>,
) {
    let here = cam.single().ok().map(|t| t.translation());
    let place = place_of(&screen, death.is_none_or(|d| d.alive()), here);
    // Вышли из мира — событие забыто (факелы пересоздаются с миром).
    if matches!(*screen, crate::menu::Screen::Main | crate::menu::Screen::Worlds | crate::menu::Screen::Create) {
        running.0 = None;
    }
    let dt = time.delta_secs();
    if place != Place::Away {
        clock.0 += dt;
    }
    let mut start = sched.step(dt, place);
    for c in cmds.read() {
        let mut w = c.0.split_whitespace();
        if w.next() != Some("event") {
            continue;
        }
        let now = time.elapsed_secs();
        match w.next() {
            Some("wind") => start = Some(Event::Wind),
            Some("noise") => start = Some(Event::Noise),
            // `/event tree` — падающие деревья (`falling_trees`).
            Some("tree") => continue,
            _ => {
                let wait = (GRACE - sched.played).max(GAP - sched.since).max(0.0);
                let busy = if running.0.is_some() { ", идёт событие" } else { "" };
                chat.reply(format!("События: {place:?}, игра {:.0} с, с прошлого {:.0} с, бросать можно через {wait:.0} с{busy}. /event wind|noise|tree", sched.played, sched.since), now);
                continue;
            }
        }
        // Без сообщения в чат: событие должно казаться настоящим.
        sched.forced();
    }
    let (Some(event), Some(p)) = (start, here) else { return };
    if running.0.is_some() {
        return;
    }
    let r = sched.roll();
    let dir = if event == Event::Wind {
        wind_dir(p, r)
    } else {
        let a = r * std::f32::consts::TAU;
        Vec3::new(a.cos(), 0.0, a.sin())
    };
    let flow = Arc::new(if event == Event::Wind { flow_through(p, dir) } else { Flow::default() });
    running.0 = Some(Live { event, start: clock.0, from: p - dir * NOISE_DIST, dir, flow, puffs: 0, noise_done: false, gust_done: false });
}

/// Камень ли в точке: в шахте лагеря или в ходах заброшенных шахт.
fn blocked(p: Vec3) -> bool {
    if p.y < crate::camp::mine::MINE_TOP { crate::camp::mine::solid(p) } else { crate::camp::oldmine::solid(p) }
}

/// Куда дует: вдоль самого длинного свободного направления от игрока (ход шахты), к игроку.
fn wind_dir(p: Vec3, r: f32) -> Vec3 {
    let free = |d: Vec3| {
        let mut k = 0.5;
        while k < 14.0 && !blocked(p + d * k) {
            k += 0.5;
        }
        k
    };
    let mut best = (0.0, Vec3::X);
    for i in 0..16 {
        let a = (i as f32 + r) / 16.0 * std::f32::consts::TAU;
        let d = Vec3::new(a.cos(), 0.0, a.sin());
        let f = free(d);
        if f > best.0 {
            best = (f, d);
        }
    }
    -best.1
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn play(
    mut commands: Commands,
    clock: Res<Clock>,
    mut running: ResMut<Running>,
    mut sched: ResMut<Scheduler>,
    mut gust: ResMut<Gust>,
    mut sfx: MessageWriter<Sfx>,
    mut shake: Option<ResMut<crate::camera_shake::CameraShake>>,
    cam: Query<&GlobalTransform, With<PlayerCamera>>,
    placed: Query<(Entity, &Placed, &GlobalTransform), Without<Snuffed>>,
    mine_torches: Query<&ChildOf, With<TorchLight>>,
    roots: Query<(&GlobalTransform, Has<Snuffed>)>,
    kids: Query<&Children>,
    (qol, mine, meshes): (Query<&mut LightSource>, Query<&mut MineLight>, FlameMeshes),
) {
    let Some(live) = running.0.as_mut() else {
        gust.held = 1.0;
        return;
    };
    let t = clock.0 - live.start;
    if !live.noise_done {
        live.noise_done = true;
        sfx.write(Sfx { id: SfxId::Eerie, at: Some(live.from) });
    }
    if live.event == Event::Noise {
        running.0 = None;
        return;
    }
    gust.held = held_factor(t - GUST_AT);
    if t >= GUST_AT && !live.gust_done {
        live.gust_done = true;
        sfx.write(Sfx::here(SfxId::Gust));
        if let Some(s) = shake.as_mut() {
            s.impulse(GUST_SHAKE);
        }
        if let Ok(cam) = cam.single() {
            let me = cam.translation();
            let mut list: Vec<Entity> = placed.iter().filter(|(_, p, _)| p.item == Item::Torch).map(|(e, _, _)| e).collect();
            list.extend(mine_torches.iter().map(|c| c.parent()));
            list.sort_unstable();
            list.dedup();
            for root in list {
                let Ok((tf, snuffed)) = roots.get(root) else { continue };
                let at = tf.translation();
                let d = at.distance(me);
                // Уже погашенный не трогаем: иначе запомнился бы потухший свет.
                if snuffed || d > SNUFF_RADIUS || !underground(at) {
                    continue;
                }
                // Ветер идёт по пути хода от его начала: факел гаснет, когда до него доходят облака,
                // пламя клонится вдоль хода у самого факела. Вдали от пути — по прямой.
                let me_s = live.flow.nearest(me).map_or(0.0, |n| n.0);
                let (at_s, wind) = match live.flow.nearest(at) {
                    Some((s, dist, tan)) if dist < 5.0 => (s, tan),
                    _ => (me_s + (at - me).dot(live.dir), live.dir),
                };
                let (lights, flames) = capture(kids.get(root).ok(), &qol, &mine, &meshes, wind);
                let arrive = clock.0 + (at_s - PUFF_LEAD).max(0.0) / GUST_SPEED;
                let out = arrive + BLOW_SECS;
                let back = out + DARK_SECS + sched.roll() * DARK_JITTER;
                commands.entity(root).insert(Snuffed { arrive, out, back, lights, flames });
            }
        }
    }
    if t > GUST_AT + HELD_SECS {
        gust.held = 1.0;
        running.0 = None;
    }
}

/// Ход, по которому идёт ветер: точки по середине хода (`trace`) и путь от начала до каждой.
#[derive(Debug, Default)]
struct Flow {
    pts: Vec<Vec3>,
    s: Vec<f32>,
}

impl Flow {
    fn new(pts: Vec<Vec3>) -> Self {
        let mut s = vec![0.0];
        for w in pts.windows(2) {
            s.push(s[s.len() - 1] + w[0].distance(w[1]));
        }
        Self { pts, s }
    }

    fn len(&self) -> f32 {
        self.s.last().copied().unwrap_or(0.0)
    }

    /// Точка и направление ветра на пути `d` от начала.
    fn at(&self, d: f32) -> (Vec3, Vec3) {
        if self.pts.len() < 2 {
            return (self.pts.first().copied().unwrap_or_default(), Vec3::X);
        }
        let d = d.clamp(0.0, self.len());
        let i = self.s.partition_point(|&x| x <= d).clamp(1, self.pts.len() - 1);
        let (a, b) = (self.pts[i - 1], self.pts[i]);
        let k = ((d - self.s[i - 1]) / (self.s[i] - self.s[i - 1]).max(1e-4)).clamp(0.0, 1.0);
        (a.lerp(b, k), (b - a).try_normalize().unwrap_or(Vec3::X))
    }

    /// Ближайшее к `p` место пути: путь от начала, расстояние до него, направление ветра там.
    fn nearest(&self, p: Vec3) -> Option<(f32, f32, Vec3)> {
        (1..self.pts.len())
            .map(|i| {
                let (a, b) = (self.pts[i - 1], self.pts[i]);
                let ab = b - a;
                let k = ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
                (self.s[i - 1] + (self.s[i] - self.s[i - 1]) * k, (a + ab * k).distance(p), ab.try_normalize().unwrap_or(Vec3::X))
            })
            .min_by(|x, y| x.1.total_cmp(&y.1))
    }
}

/// Свободно ли от `p` в сторону `d`: до камня, но не дальше `max`, м.
fn free_along(p: Vec3, d: Vec3, max: f32) -> f32 {
    let mut k = 0.25;
    while k < max && !blocked(p + d * k) {
        k += 0.25;
    }
    k
}

/// Середина хода от `start` в сторону `heading` на `len` метров: на каждом шаге выбирается самое
/// свободное направление в конусе ±60° (и ±25° вверх-вниз — спуски), путь плавно поворачивает и
/// держится середины хода по ширине и высоте. В тупике обрывается.
fn trace(start: Vec3, heading: Vec3, len: f32) -> Vec<Vec3> {
    let mut p = start;
    let mut h = heading.try_normalize().unwrap_or(Vec3::X);
    let mut pts = vec![p];
    let mut walked = 0.0;
    while walked < len {
        let side = Vec3::Y.cross(h).try_normalize().unwrap_or(Vec3::X);
        let mut best = (f32::MIN, h);
        for yaw in [-60.0f32, -40.0, -20.0, 0.0, 20.0, 40.0, 60.0] {
            for pitch in [-25.0f32, 0.0, 25.0] {
                let d = Quat::from_rotation_y(yaw.to_radians()) * (Quat::from_axis_angle(side, pitch.to_radians()) * h);
                let score = free_along(p, d, 6.0) - (yaw.abs() + pitch.abs() * 0.5) / 60.0 * 0.8;
                if score > best.0 {
                    best = (score, d);
                }
            }
        }
        if best.0 < 1.0 {
            break;
        }
        h = (h * 0.4 + best.1 * 0.6).try_normalize().unwrap_or(h);
        p += h * TRACE_STEP;
        let side = Vec3::Y.cross(h).try_normalize().unwrap_or(Vec3::X);
        p += side * (free_along(p, side, 4.0) - free_along(p, -side, 4.0)) * 0.5 * 0.35;
        p.y += (free_along(p, Vec3::Y, 4.0) - free_along(p, -Vec3::Y, 4.0)) * 0.5 * 0.35;
        if blocked(p) {
            break;
        }
        pts.push(p);
        walked += TRACE_STEP;
    }
    pts
}

/// Путь ветра через игрока: `BACK_TRACE` м против ветра и `FWD_TRACE` по ветру.
fn flow_through(p: Vec3, dir: Vec3) -> Flow {
    let mut pts: Vec<Vec3> = trace(p, -dir, BACK_TRACE).into_iter().rev().collect();
    pts.extend(trace(p, dir, FWD_TRACE).into_iter().skip(1));
    Flow::new(pts)
}

fn smooth01(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Клуб пыли и дыма, несомый ветром по ходу: место на пути `s`, смещение от середины хода
/// (`u` вбок, `v` вверх), всегда лицом к камере, крутится, раздувается и тает.
#[derive(Component)]
struct WindPuff {
    flow: Arc<Flow>,
    s: f32,
    speed: f32,
    u: f32,
    v: f32,
    age: f32,
    life: f32,
    size: f32,
    spin: f32,
    turn: f32,
    alpha: f32,
}

/// Облака ветра (просьба пользователя 2026-12-11: «дымом и ветром, пылью, облаком… подстраиваться
/// под повороты»): клубы из картинок дыма спуска в сектор (`sector::ride::smoke_image`) летят по
/// пути `Flow` вдоль хода, на поворотах поворачивают вместе с ним, жмутся к стенам и полу.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn wind_puffs(
    mut commands: Commands,
    time: Res<Time>,
    clock: Res<Clock>,
    mut running: ResMut<Running>,
    cam: Query<&GlobalTransform, With<PlayerCamera>>,
    mut cache: Local<Option<(Handle<Mesh>, Vec<Handle<Image>>)>>,
    mut rng: Local<u32>,
    (mut meshes, mut mats, mut images): (ResMut<Assets<Mesh>>, ResMut<Assets<StandardMaterial>>, ResMut<Assets<Image>>),
    mut q: Query<(Entity, &mut WindPuff, &mut Transform, &MeshMaterial3d<StandardMaterial>)>,
) {
    let dt = if clock.is_changed() { time.delta_secs() } else { 0.0 };
    let eye = cam.single().ok().map(|c| c.translation());
    for (e, mut pf, mut tf, mat) in &mut q {
        pf.age += dt;
        pf.s += pf.speed * dt;
        if pf.age >= pf.life || pf.s >= pf.flow.len() {
            mats.remove(&mat.0);
            commands.entity(e).despawn();
            continue;
        }
        let (c, tan) = pf.flow.at(pf.s);
        let side = Vec3::Y.cross(tan).try_normalize().unwrap_or(Vec3::X);
        let up = tan.cross(side).try_normalize().unwrap_or(Vec3::Y);
        let mut p = c + side * pf.u + up * pf.v;
        if blocked(p) {
            // Ход сузился — клуб прижимается к середине.
            pf.u *= 0.6;
            pf.v *= 0.6;
            p = c + side * pf.u + up * pf.v;
        }
        p += up * 0.12 * (pf.age * 3.0 + pf.turn).sin();
        tf.translation = p;
        pf.turn += pf.spin * dt;
        let k = pf.age / pf.life;
        tf.scale = Vec3::splat(pf.size * (0.5 + 0.8 * smooth01(k * 2.0) + 0.4 * k));
        if let Some(eye) = eye {
            let to = (eye - p).try_normalize().unwrap_or(Vec3::Z);
            tf.rotation = Transform::IDENTITY.looking_to(-to, Vec3::Y).rotation * Quat::from_rotation_z(pf.turn);
        }
        if let Some(mut m) = mats.get_mut(&mat.0) {
            let a = pf.alpha * smooth01(k * 5.0) * (1.0 - smooth01((k - 0.45) / 0.55));
            m.base_color = Color::srgba(DUST[0], DUST[1], DUST[2], a);
        }
    }
    let Some(live) = running.0.as_mut().filter(|l| l.event == Event::Wind) else { return };
    let t = clock.0 - live.start - GUST_AT;
    if t < 0.0 || live.flow.len() < 2.0 {
        return;
    }
    let (mesh, imgs) = cache
        .get_or_insert_with(|| {
            let kinds = crate::sector::ride::SMOKE_KINDS as u32;
            (meshes.add(Rectangle::new(1.0, 1.0)), (0..kinds).map(|v| images.add(crate::sector::ride::smoke_image(v))).collect())
        })
        .clone();
    if *rng == 0 {
        *rng = (live.start.to_bits() ^ 0x9E37_79B9) | 1;
    }
    let mut rnd = |a: f32, b: f32| {
        *rng ^= *rng << 13;
        *rng ^= *rng >> 17;
        *rng ^= *rng << 5;
        a + (b - a) * ((*rng % 10_000) as f32 / 10_000.0)
    };
    let want = ((t / PUFF_SECS).min(1.0) * PUFFS as f32) as usize;
    while live.puffs < want {
        live.puffs += 1;
        // Треть — низкая пыль у пола, остальное — клубы по стенам и своду.
        let floor = rnd(0.0, 1.0) < 0.35;
        let sign = if rnd(0.0, 1.0) < 0.5 { -1.0 } else { 1.0 };
        let (u, v, size, alpha) = if floor {
            (sign * rnd(0.0, 1.0), rnd(-1.3, -0.9), rnd(0.45, 0.8), rnd(0.30, 0.45))
        } else {
            (sign * rnd(0.4, 1.2), rnd(-0.8, 0.7), rnd(0.7, 1.4), rnd(0.18, 0.32))
        };
        let mat = mats.add(StandardMaterial {
            base_color: Color::srgba(DUST[0], DUST[1], DUST[2], 0.0),
            base_color_texture: Some(imgs[(rnd(0.0, 1.0) * imgs.len() as f32) as usize % imgs.len()].clone()),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            double_sided: true,
            cull_mode: None,
            ..default()
        });
        let s = rnd(0.0, PUFF_LEAD);
        commands.spawn((
            WindPuff {
                flow: live.flow.clone(),
                s,
                speed: GUST_SPEED * rnd(0.85, 1.15),
                u,
                v,
                age: 0.0,
                life: rnd(2.4, 3.8),
                size,
                spin: rnd(-1.2, 1.2),
                turn: rnd(0.0, std::f32::consts::TAU),
                alpha,
            },
            Mesh3d(mesh.clone()),
            MeshMaterial3d(mat),
            Transform::from_translation(live.flow.at(s).0).with_scale(Vec3::splat(0.05)),
            NotShadowCaster,
        ));
    }
}

pub struct AtmospherePlugin;

impl Plugin for AtmospherePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Scheduler>()
            .init_resource::<Clock>()
            .init_resource::<Gust>()
            .init_resource::<Running>()
            .add_systems(Update, (schedule, play, wind_puffs, relight).chain());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    /// Часы игры в одном месте: события и их времена.
    fn run(s: &mut Scheduler, secs: f32, place: Place) -> Vec<(f32, Event)> {
        let mut out = Vec::new();
        let mut t = 0.0;
        while t < secs {
            t += 0.5;
            if let Some(e) = s.step(0.5, place) {
                out.push((s.played, e));
            }
        }
        out
    }

    #[test]
    fn atmosphere_grace_and_gap() {
        for seed in 1..40 {
            let mut s = Scheduler::new(seed * 7919);
            let ev = run(&mut s, 20.0 * 3600.0, Place::Mine);
            assert!(ev.iter().all(|(t, _)| *t >= GRACE), "в первые минуты событий нет");
            assert!(ev.windows(2).all(|w| w[1].0 - w[0].0 >= GAP), "промежуток не меньше GAP");
            assert!(ev.iter().all(|(_, e)| *e == Event::Wind));
        }
    }

    #[test]
    fn atmosphere_rarity() {
        let hours = 200.0;
        let mut mine = Scheduler::new(12345);
        let mut surface = Scheduler::new(12345);
        let m = run(&mut mine, hours * 3600.0, Place::Mine).len() as f32 / hours;
        let s = run(&mut surface, hours * 3600.0, Place::Surface);
        assert!(s.iter().all(|(_, e)| *e == Event::Noise));
        let s = s.len() as f32 / hours;
        // В шахте около 1,3 в час (GAP 20 мин + в среднем 25), наверху около 0,4.
        assert!((1.0..1.7).contains(&m), "в шахте {m} в час");
        assert!((0.25..0.6).contains(&s), "наверху {s} в час");
        assert!(m > s * 2.5, "наверху заметно реже: {m} / {s}");
    }

    #[test]
    fn atmosphere_away_stops_the_clock() {
        let mut s = Scheduler::new(99);
        assert!(run(&mut s, 10.0 * 3600.0, Place::Away).is_empty());
        assert_eq!(s.played, 0.0);
    }

    #[test]
    fn atmosphere_light_curve() {
        assert_eq!(light_factor(0.0, 1.0, 11.0), 1.0);
        assert_eq!(light_factor(1.0 + OUT_SECS, 1.0, 11.0), 0.0);
        assert_eq!(light_factor(10.9, 1.0, 11.0), 0.0);
        assert!(light_factor(11.0 + BACK_SECS * 0.5, 1.0, 11.0) > 0.4);
        assert_eq!(light_factor(11.0 + BACK_SECS, 1.0, 11.0), 1.0);
        assert_eq!(held_factor(-1.0), 1.0);
        assert!(held_factor(HELD_SECS * 0.5) < 0.6 && held_factor(HELD_SECS * 0.5) >= HELD_LOW);
        assert_eq!(held_factor(HELD_SECS + 0.1), 1.0);
    }

    /// Погасить корень `root` в мире теста (как `play`).
    fn snuff(world: &mut World, root: Entity, out: f32, back: f32) {
        world
            .run_system_once(move |mut commands: Commands, kids: Query<&Children>, qol: Query<&mut LightSource>, mine: Query<&mut MineLight>, meshes: FlameMeshes| {
                let (lights, flames) = capture(kids.get(root).ok(), &qol, &mine, &meshes, Vec3::X);
                commands.entity(root).insert(Snuffed { arrive: out - BLOW_SECS, out, back, lights, flames });
            })
            .unwrap();
    }

    fn at(world: &mut World, t: f32) {
        world.resource_mut::<Clock>().0 = t;
        world.run_system_once(relight).unwrap();
    }

    #[test]
    fn atmosphere_torches_come_back_exactly() {
        let mut world = World::new();
        world.init_resource::<Clock>();
        let lit = world.spawn(LightSource::new(crate::qol::torch::PLACED)).id();
        let mut unlit_src = LightSource::new(crate::qol::torch::PLACED);
        unlit_src.power = 0.0;
        let unlit = world.spawn(unlit_src).id();
        let mine = world.spawn(MineLight { base: 700.0 }).id();
        let flame_tf = Transform::from_xyz(0.1, 0.2, 0.0);
        let flame = world.spawn((Mesh3d::default(), Visibility::Inherited, flame_tf)).id();
        let hidden = world.spawn((Mesh3d::default(), Visibility::Hidden)).id();
        let root = world.spawn(Transform::default()).add_children(&[lit, unlit, mine, flame, hidden]).id();
        snuff(&mut world, root, 1.0, 11.0);

        // Ветер дошёл: пламя легло по ветру (+X), свет тусклее, но горит.
        at(&mut world, 1.0 - BLOW_SECS + LEAN_SECS + 0.05);
        let tf = *world.get::<Transform>(flame).unwrap();
        assert!(tf.is_finite() && (tf.rotation * Vec3::Y).x > 0.5, "пламя клонится по ветру: {tf:?}");
        assert!(world.get::<LightSource>(lit).unwrap().power > 0.4);
        assert_eq!(world.get::<Visibility>(flame), Some(&Visibility::Inherited));

        at(&mut world, 5.0);
        assert_eq!(world.get::<LightSource>(lit).unwrap().power, 0.0);
        assert_eq!(world.get::<MineLight>(mine).unwrap().base, 0.0);
        assert_eq!(world.get::<Visibility>(flame), Some(&Visibility::Hidden));

        // Второй порыв, пока факел темный, не запоминает погашенное (в `play` такие пропускаются).
        assert!(world.get::<Snuffed>(root).is_some());

        at(&mut world, 11.0 + BACK_SECS + 0.01);
        assert!(world.get::<Snuffed>(root).is_none());
        assert_eq!(world.get::<LightSource>(lit).unwrap().power, 1.0);
        assert_eq!(world.get::<LightSource>(unlit).unwrap().power, 0.0, "негоревший остался негоревшим");
        assert_eq!(world.get::<MineLight>(mine).unwrap().base, 700.0);
        assert_eq!(world.get::<Visibility>(flame), Some(&Visibility::Inherited));
        assert_eq!(world.get::<Transform>(flame), Some(&flame_tf), "пламя на прежнем месте");
        assert_eq!(world.get::<Visibility>(hidden), Some(&Visibility::Hidden));
    }

    #[test]
    fn atmosphere_flow_follows_turns() {
        // Ход с поворотом на 90°: 10 м на восток, потом 10 м на юг.
        let mut pts: Vec<Vec3> = (0..=10).map(|i| Vec3::new(i as f32, 0.0, 0.0)).collect();
        pts.extend((1..=10).map(|i| Vec3::new(10.0, 0.0, i as f32)));
        let f = Flow::new(pts);
        assert!((f.len() - 20.0).abs() < 1e-4);
        let (p, d) = f.at(15.0);
        assert!(p.distance(Vec3::new(10.0, 0.0, 5.0)) < 1e-4 && d.distance(Vec3::Z) < 1e-4, "после поворота дует на юг");
        let (s, dist, tan) = f.nearest(Vec3::new(9.0, 1.0, 7.0)).unwrap();
        assert!((s - 17.0).abs() < 1e-3 && (dist - 2f32.sqrt()).abs() < 1e-3 && tan.distance(Vec3::Z) < 1e-4);
        assert_eq!(Flow::default().at(3.0).0, Vec3::ZERO);
        assert!(Flow::default().nearest(Vec3::ONE).is_none());
    }

    /// Путь ветра в настоящей шахте: из ходов у крепей идёт по ходам, ни одна точка не в камне,
    /// в среднем путь длинный (поворачивает вместе с ходом, а не упирается в стену).
    #[test]
    fn atmosphere_trace_stays_in_tunnels() {
        use crate::camp::mine;
        let _g = mine::volume_lock();
        let plan = mine::plan(0);
        mine::set_volume(mine::generate(&plan));
        let mut lens = Vec::new();
        for (i, s) in plan.supports.iter().step_by(23).take(16).enumerate() {
            let start = s.at.with_y(mine::ground(s.at + Vec3::Y * 0.3) + 1.6);
            if blocked(start) {
                continue;
            }
            let dir = wind_dir(start, i as f32 * 0.37 % 1.0);
            let f = flow_through(start, dir);
            assert!(f.pts.iter().all(|p| !blocked(*p) && p.is_finite()));
            // Шаги ровные, без скачков сквозь стены.
            assert!(f.pts.windows(2).all(|w| w[0].distance(w[1]) < 1.6));
            lens.push(f.len());
        }
        let mean = lens.iter().sum::<f32>() / lens.len().max(1) as f32;
        println!("путей {}, длины {lens:?}", lens.len());
        assert!(lens.len() >= 8 && mean > 20.0, "средняя длина {mean}");
    }

    #[test]
    fn atmosphere_flame_pose() {
        assert_eq!(flame_pose(0.0, 1.0, 1.7, 12.0), (0.0, 1.0));
        let (lean, size) = flame_pose(1.0 + LEAN_SECS, 1.0, 1.7, 12.0);
        assert!((lean - 1.0).abs() < 1e-4 && size == 1.0);
        assert_eq!(flame_pose(1.7 + OUT_SECS, 1.0, 1.7, 12.0).1, 0.0);
        assert_eq!(flame_pose(12.0 + BACK_SECS, 1.0, 1.7, 12.0), (0.0, 1.0));
        let f = Flame { e: Entity::PLACEHOLDER, vis: Visibility::Inherited, tf: Transform::default(), pivot: Vec3::Y * 0.47, axis: Vec3::Z };
        let t = blown(&f, LEAN, 0.001);
        assert!(t.is_finite());
        // Основание пламени остаётся на месте.
        assert!((t.transform_point(f.pivot) - f.pivot).length() < 1e-4);
    }
}
