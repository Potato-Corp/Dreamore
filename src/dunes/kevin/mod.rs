//! Кевин, песчаный левиафан (docs/archive/KEVIN.md). Тело и цепочка (`body`, `model`), подземный ИИ (`ai`),
//! следы на песке, извержения, воронки и тень (`surface_fx`), бросок (`attack`), гул и тряска камеры.
//!
//! Бросок: конец кружения (`ai::Events::attack`) → `begin_attack` выбирает B (20–30 м от игрока, на
//! песке в зоне, не у построек, 60 % сзади или сбоку) → голову ведёт `attack::Attack`, мозг ждёт →
//! после нырка остывание. Убивает шар пасти при падении или удар ближе 3,6 м; 4–12 м — отброс, до
//! 8 м ещё 10 % здоровья и 1 с без урона от падения. Касание тела — толчок и 5 %.
//!
//! Где живёт: один Кевин на Дюны. Пока игрок вне зоны, Кевина нет (ничего не считается). Игрок
//! вошёл — Кевин появляется глубоко под песком в 140–240 м от него и бродит рядом, не выходя из зоны
//! (поводок `ai::leash`: 30 м от границы). Игрок ушёл из зоны — Кевин теряет интерес и пропадает,
//! когда атмосфера зоны погаснет.
//!
//! Сеть (`net::sync_critters`): Кевина ведёт хост (охотится он за хостом), гостю идут голова, пасть и хлыст,
//! и пока они идут, у гостя `think` стоит (`critters::kevin_local`). Хост не в Дюнах — у гостя свой Кевин.
//!
//! Видимость: тело рисуется, только если какая-то его часть может быть над песком (голова выше
//! песка или прошла под ним меньше длины тела). Целиком под песком — скрыто, сегменты не считаются.

pub mod ai;
pub mod attack;
pub mod body;
pub mod model;
mod sand_fx;
pub mod surface_fx;
pub mod tuning;

use super::seismo::Vibration;
use super::zone::{self, DeadZone, ZoneSystems};
use super::{DunesAudio, DunesSound};
use crate::camera_shake::{CameraShake, Rumble};
use crate::death_system::DeathState;
use crate::menu::Screen;
use crate::hud::Vitals;
use crate::player::{Exertion, Player};
use crate::survival::{Damage, DamageCause};
use crate::world::terrain;
use ai::{Brain, Head, Senses, State};
use bevy::prelude::*;
use tuning as k;

/// Что Кевин сообщает интерфейсу: сила гула у игрока (0..1) и идёт ли атака.
#[derive(Resource, Default, Debug, Clone, Copy, PartialEq)]
pub struct KevinSignal {
    pub rumble: f32,
    pub attacking: bool,
}

/// Отладочное демо: Кевин плавает вокруг `center` и выныривает дугами.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Demo {
    pub center: Vec2,
}

#[derive(Resource, Debug, Clone)]
pub struct Kevin {
    /// Кевин сейчас есть (игрок в зоне или демо).
    pub active: bool,
    pub head: Head,
    pub path: body::PathBuf,
    pub brain: Brain,
    /// Хлыст вбок после резких поворотов, м.
    pub whip: f32,
    /// Время Кевина (с замедлением), с.
    pub t: f32,
    /// Раскрытие пасти 0..1 (этап 4).
    pub mouth: f32,
    pub demo: Option<Demo>,
    /// Сколько метров голова прошла под песком без перерыва.
    pub under_run: f32,
    /// Замедление (отладка 0,25x).
    pub time_scale: f32,
    /// Секунд с последнего возрождения игрока.
    pub since_respawn: f32,
    /// Есть ли постройки рядом с игроком (пересчёт 4 раза в секунду).
    built_near: bool,
    built_timer: f32,
    /// Идёт бросок.
    pub attack: Option<attack::Attack>,
    /// Этот бросок уже убил или задел игрока.
    struck: bool,
    /// До следующего толчка телом, с.
    body_cd: f32,
    /// Отладка: Кевин не ранит.
    pub god: bool,
    /// До дальнего показа, с (отсчёт, пока Кевин спит).
    pub ambient_in: f32,
    /// Бросок ударил в эту точку и выпала чешуя (забирает `think`).
    scale_at: Option<Vec3>,
    /// До следующей проверки «Кевина видно», с.
    sight_cd: f32,
    /// Точки тела (для касаний), без выделений в кадре.
    pts: Box<[Vec3; body::SAMPLES]>,
}

impl Default for Kevin {
    fn default() -> Self {
        Self {
            active: false,
            head: Head::default(),
            path: body::PathBuf::default(),
            brain: Brain::default(),
            whip: 0.0,
            t: 0.0,
            mouth: 0.0,
            demo: None,
            under_run: 1000.0,
            time_scale: 1.0,
            since_respawn: 1000.0,
            built_near: false,
            built_timer: 0.0,
            attack: None,
            struck: false,
            body_cd: 0.0,
            god: false,
            ambient_in: 0.0,
            scale_at: None,
            sight_cd: 0.0,
            pts: Box::new([Vec3::ZERO; body::SAMPLES]),
        }
    }
}

impl Kevin {
    /// Голова под песком (верх головы ниже поверхности).
    pub fn head_underground(&self) -> bool {
        self.head.pos.y + k::RADIUS_HEAD * 1.2 < terrain::surface_y(self.head.pos.x, self.head.pos.z)
    }

    /// Рисовать ли тело: хоть что-то может торчать из песка.
    pub fn visible(&self) -> bool {
        self.active && self.under_run < k::SEGMENTS as f32 * k::SEG_SPACING + k::SEG_SPACING * 2.0
    }

    /// Поставить Кевина в точку `at` (по горизонтали) на глубину, головой по `dir`.
    pub fn place(&mut self, at: Vec2, depth: f32, dir: Vec2) {
        self.attack = None;
        let y = terrain::surface_y(at.x, at.y) - depth;
        self.head = Head { pos: Vec3::new(at.x, y, at.y), ..default() };
        self.head.face(Vec3::new(dir.x, 0.0, dir.y));
        self.path.reset(self.head.pos, -self.head.dir());
        self.under_run = 1000.0;
        self.whip = 0.0;
    }
}

/// Системы Кевина (после зоны и вибрации, до позы тела, следов и камеры).
#[derive(SystemSet, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct KevinSystems;

/// Есть ли постройки в радиусе `r` от точки.
pub fn built_near(p: Vec3, r: f32) -> bool {
    use crate::building::grid;
    grid::with(|g| {
        let c = grid::cell_of(p);
        let n = (r / grid::CELL).ceil() as i32;
        for x in -n..=n {
            for y in -n..=n {
                for z in -n..=n {
                    let cell = c + IVec3::new(x, y, z);
                    if g.mask(cell) != 0 && grid::world_center(cell).distance(p) <= r + grid::CELL {
                        return true;
                    }
                }
            }
        }
        false
    })
    .unwrap_or(false)
}

fn silence(signal: &mut KevinSignal, shake: &mut CameraShake, audio: &mut DunesAudio) {
    shake.set_rumble(Rumble::Kevin, 0.0, 0.0);
    if *signal != KevinSignal::default() {
        *signal = KevinSignal::default();
    }
    if audio.rumble != 0.0 {
        audio.rumble = 0.0;
    }
}

/// Куда смотрит игрок (по земле).
fn player_facing(p: &Player) -> Vec2 {
    (Quat::from_rotation_y(p.yaw) * Vec3::NEG_Z).xz().normalize_or(Vec2::Y)
}

/// Можно ли вынырнуть в точке: песок зоны, не у границы и стены, не у построек.
pub fn breach_ok(q: Vec2) -> bool {
    let half = crate::world::world_half_size() - k::LEASH_WALL * 0.5;
    q.x.abs() < half
        && q.y.abs() < half
        && zone::depth(q.x, q.y) >= k::BORDER_SAFE
        && terrain::ground_at(q.x, q.y) == terrain::Ground::Sand
        && !built_near(Vec3::new(q.x, terrain::surface_y(q.x, q.y), q.y), k::BUILT_SAFE)
        && !crate::structures::king::peaceful(Vec3::new(q.x, terrain::surface_y(q.x, q.y), q.y))
}

/// Начать бросок по игроку в `ppos`. Нет точки для выныривания — `false` (остаётся остывание).
fn begin_attack(kv: &mut Kevin, ppos: Vec3, facing: Vec2, side: Option<bool>) -> bool {
    let roll = kv.brain.roll();
    let behind = side.unwrap_or(roll < k::BREACH_BEHIND_SHARE);
    let dist = k::BREACH_DIST.0 + kv.brain.roll() * (k::BREACH_DIST.1 - k::BREACH_DIST.0);
    let Some(b) = attack::pick_breach(ppos, facing, kv.head.pos, behind, dist, breach_ok) else {
        info!("Кевин: некуда вынырнуть, бросок отменён");
        return false;
    };
    kv.attack = Some(attack::Attack::new(kv.head.pos, kv.head.dir() * kv.head.speed, b, ppos));
    kv.brain.begin_attack();
    kv.struck = false;
    true
}

/// Дальний показ: дуга поперёк взгляда в 90–160 м, безвредно. Нет места — `false`.
fn begin_ambient(kv: &mut Kevin, ppos: Vec3, facing: Vec2) -> bool {
    for _ in 0..16 {
        let ang = (kv.brain.roll() * 2.0 - 1.0) * k::AMBIENT_VIEW_DEG.to_radians();
        let dist = k::AMBIENT_DIST.0 + kv.brain.roll() * (k::AMBIENT_DIST.1 - k::AMBIENT_DIST.0);
        let dir = Vec2::from_angle(ang).rotate(facing);
        let mid = ppos.xz() + dir * dist;
        let across = if kv.brain.roll() < 0.5 { dir.perp() } else { -dir.perp() };
        let b = mid - across * (k::AMBIENT_SPAN * 0.5);
        let goal = mid + across * (k::AMBIENT_SPAN * 0.5);
        if !(breach_ok(b) && breach_ok(goal) && breach_ok(b - across * 25.0)) {
            continue;
        }
        kv.place(b - across * 25.0, k::DEPTH_DORMANT, across);
        let goal = Vec3::new(goal.x, terrain::surface_y(goal.x, goal.y), goal.y);
        let mut a = attack::Attack::new(kv.head.pos, Vec3::new(across.x, 0.0, across.y) * k::APPROACH_SPEED, b, goal);
        a.ambient = Some(goal);
        kv.attack = Some(a);
        kv.brain.begin_attack();
        kv.struck = false;
        return true;
    }
    false
}

/// Сколько ждать следующего дальнего показа.
fn ambient_wait(brain: &mut Brain, seen: bool) -> f32 {
    let r = if seen { k::AMBIENT_EVERY } else { k::AMBIENT_FIRST };
    r.0 + brain.roll() * (r.1 - r.0)
}

/// Выпадет ли чешуя при этом броске (`roll` 0..1).
pub fn scale_drops(roll: f32) -> bool {
    roll < k::SCALE_DROP_CHANCE
}

/// Голова видна игроку: над песком, недалеко и почти по взгляду.
fn in_sight(head: Vec3, ppos: Vec3, facing: Vec2) -> bool {
    let d = head.xz() - ppos.xz();
    d.length() < k::SIGHT_DIST && d.normalize_or(facing).dot(facing) > k::SIGHT_DEG.to_radians().cos()
}

/// Затухание силы с расстоянием: 1 ближе `r.0`, 0 дальше `r.1`.
fn falloff(d: f32, r: (f32, f32)) -> f32 {
    smoothstep(r.1, r.0, d)
}

/// Что бросок может сделать с игроком в этом кадре.
struct Strike<'a, 'd, 's> {
    p: &'a mut Player,
    feet: Vec3,
    alive: bool,
    max_health: f32,
    damage: &'a mut MessageWriter<'d, Damage>,
    ex: &'a mut Exertion,
    shake: &'a mut CameraShake,
    sounds: &'a mut MessageWriter<'s, DunesSound>,
}

impl Strike<'_, '_, '_> {
    /// Толкнуть игрока со скоростью `push` (вверх — не меньше `push.y`).
    fn push(&mut self, push: Vec3, immune: f32) {
        self.p.velocity.x = push.x;
        self.p.velocity.z = push.z;
        self.p.velocity.y = self.p.velocity.y.max(push.y);
        self.p.on_ground = false;
        self.ex.fall_immune = self.ex.fall_immune.max(immune);
    }
}

/// Шаг броска: голова, путь, пасть, попадания, звук и тряска.
fn attack_step(kv: &mut Kevin, st: &mut Strike, dt: f32) {
    let Some(att) = kv.attack.as_mut() else {
        return;
    };
    let ambient = att.ambient.is_some();
    let (goal, goal_vel) = att.ambient.map_or((st.feet, st.p.velocity), |g| (g, Vec3::ZERO));
    let e = att.step(goal, goal_vel, dt);
    kv.head.pos = att.pos;
    kv.head.face(att.dir);
    kv.head.speed = att.vel.length();
    kv.head.yaw_rate = 0.0;
    kv.head.pitch_rate = 0.0;
    kv.path.push(att.pos);
    // Дрожь челюстей сразу после вершины.
    let since = att.clock - att.lock_at;
    let tremble = if att.target.is_some() && since < k::TREMBLE_SECS { (since * std::f32::consts::TAU * k::TREMBLE_HZ).sin() * k::TREMBLE_AMP } else { 0.0 };
    kv.mouth = (att.mouth + tremble).clamp(0.0, 1.0);
    let hurt_ok = st.alive && !kv.god && !kv.struck && !ambient;
    if e.breach {
        st.sounds.write(DunesSound::BreachRoar);
        st.sounds.write(DunesSound::SandPour);
        st.shake.impulse(k::BREACH_TRAUMA * falloff(att.b.distance(st.feet), k::BREACH_TRAUMA_RANGE));
    }
    if e.lock {
        st.sounds.write(DunesSound::JawOpen);
        st.sounds.write(DunesSound::JawTremble);
    }
    let mut struck = kv.struck;
    if att.phase == attack::Phase::Fall && hurt_ok && attack::mouth_hits(att.mouth_center(), st.feet) {
        struck = true;
        st.damage.write(Damage::kill(DamageCause::Kevin));
        info!("Кевин: пасть поймала игрока");
    }
    if e.impact {
        let t = att.target.unwrap_or(att.pos);
        st.sounds.write(DunesSound::SlamBoom);
        st.sounds.write(DunesSound::Dive);
        st.shake.impulse(k::SLAM_TRAUMA * falloff(t.distance(st.feet), k::SLAM_TRAUMA_RANGE));
        if !ambient && scale_drops(kv.brain.roll()) {
            kv.scale_at = Some(t);
        }
        if st.alive && !kv.god && !struck && !ambient {
            match attack::impact_hit(t, st.feet) {
                attack::Hit::Kill => {
                    struck = true;
                    st.damage.write(Damage::kill(DamageCause::Kevin));
                    info!("Кевин: удар в T, игрок убит");
                }
                attack::Hit::Near { push, hurt } => {
                    struck = true;
                    st.push(push, k::FALL_IMMUNE_SECS);
                    if hurt > 0.0 {
                        st.damage.write(Damage { amount: hurt * st.max_health, cause: DamageCause::Kevin });
                    }
                    st.shake.kick(push, st.p.yaw);
                    st.sounds.write(DunesSound::NearMissWhoosh);
                    info!("Кевин: промах, отброс {:.1} м/с, урон {:.0} %", push.xz().length(), hurt * 100.0);
                }
                attack::Hit::Miss => {}
            }
        }
    }
    let done = e.done.then_some(att.vel);
    kv.struck = struck;
    kv.under_run = if kv.head_underground() { kv.under_run + kv.head.speed * dt } else { 0.0 };
    if let Some(vel) = done {
        kv.attack = None;
        kv.head.face(vel);
        kv.head.speed = vel.length();
        kv.brain.start_cooldown(st.feet);
    }
}

/// Касание тела над песком: толчок и 5 % здоровья, не чаще раза в 0,5 с.
fn body_contact(kv: &mut Kevin, st: &mut Strike, dt: f32) {
    kv.body_cd = (kv.body_cd - dt).max(0.0);
    if !kv.visible() || !st.alive || kv.god || kv.body_cd > 0.0 {
        return;
    }
    if kv.head.pos.distance(st.feet) > k::SEGMENTS as f32 * k::SEG_SPACING + 10.0 {
        return;
    }
    let head = kv.head.pos;
    kv.path.place(head, &mut kv.pts);
    for i in 0..k::SEGMENTS {
        let c = kv.pts[i * 2];
        let r = model::radius(i);
        if c.y + r * 0.5 < terrain::surface_y(c.x, c.z) {
            continue;
        }
        if let Some(push) = attack::body_touch(c, r, st.feet) {
            kv.body_cd = k::BODY_HIT_COOLDOWN;
            st.push(push, k::FALL_IMMUNE_SECS * 0.5);
            st.damage.write(Damage { amount: k::BODY_HURT_SHARE * st.max_health, cause: DamageCause::Kevin });
            st.shake.impulse(0.25);
            return;
        }
    }
}

/// Скорость чужой цели (мультиплеер) неизвестна: считаем, что она идёт шагом.
const REMOTE_SPEED: f32 = 3.0;

#[allow(clippy::too_many_arguments)]
fn think(
    time: Res<Time>,
    (screen, death, zone, vitals, shared): (Res<Screen>, Res<DeathState>, Res<DeadZone>, Res<Vitals>, Res<crate::critters::Shared>),
    flags: Res<super::DunesFlags>,
    vib: Res<Vibration>,
    mut player: Query<(&mut Player, &Transform)>,
    mut kevin: ResMut<Kevin>,
    (mut signal, mut shake, mut audio, mut ex): (ResMut<KevinSignal>, ResMut<CameraShake>, ResMut<DunesAudio>, ResMut<Exertion>),
    mut sounds: MessageWriter<DunesSound>,
    mut banners: MessageWriter<super::banner::BannerRequest>,
    mut damage: MessageWriter<Damage>,
    mut drops: MessageWriter<crate::inventory::DropItem>,
    mut was_alive: Local<bool>,
) {
    let (Ok((mut p, ptf)), true) = (player.single_mut(), *screen == Screen::Playing) else {
        silence(&mut signal, &mut shake, &mut audio);
        return;
    };
    let dt = time.delta_secs() * kevin.time_scale;
    let kv = &mut *kevin;
    kv.t = (kv.t + dt) % 10_000.0;
    let alive = death.alive();
    if alive && !*was_alive {
        kv.since_respawn = 0.0;
    }
    if !alive && *was_alive {
        kv.brain.on_death();
    }
    *was_alive = alive;
    kv.since_respawn += time.delta_secs();
    let me = ptf.translation;
    let my_facing = player_facing(&p);
    // Мультиплеер (хост в Дюнах): цель — ближайший к голове игрок в Дюнах. Чужую цель Кевин только
    // ловит: урон гостю засчитывает сам гость (`net::sync_critters`), свой игрок от этого не страдает.
    let other = (!shared.guest && zone.inside && kv.active)
        .then(|| {
            let head = kv.head.pos.xz();
            shared
                .others
                .iter()
                .copied()
                .zip(shared.others_vib.iter().copied().chain(std::iter::repeat(0.0)))
                .filter(|(o, _)| zone::depth(o.x, o.z) > 0.0 && o.xz().distance(head) < me.xz().distance(head))
                .min_by(|a, b| a.0.xz().distance(head).total_cmp(&b.0.xz().distance(head)))
        })
        .flatten();
    let remote = other.is_some();
    let ppos = other.map_or(me, |o| o.0);
    let remote_vib = other.map_or(0.0, |o| o.1);
    let facing = if remote { (kv.head.pos.xz() - ppos.xz()).normalize_or(my_facing) } else { my_facing };
    // Скорость чужого игрока неизвестна: считаем, что он идёт шагом (Кевин его слышит).
    let player_speed = if remote { REMOTE_SPEED } else { p.velocity.xz().length() };
    let hunt_alive = alive || remote;
    let strike_alive = alive && !remote;
    let real_dt = time.delta_secs();
    let max_health = vitals.max_health;
    let mut strike = |kv: &mut Kevin, shake: &mut CameraShake, f: &mut dyn FnMut(&mut Kevin, &mut Strike)| {
        let mut st = Strike { p: &mut p, feet: ppos, alive: strike_alive, max_health, damage: &mut damage, ex: &mut ex, shake, sounds: &mut sounds };
        f(kv, &mut st);
        body_contact(kv, &mut st, real_dt);
    };

    // Демо: плавает вокруг точки перед игроком и часто выныривает дугой, мозг не охотится.
    if let Some(d) = kv.demo {
        if kv.attack.is_some() {
            strike(kv, &mut shake, &mut |kv, st| attack_step(kv, st, dt));
        } else {
            let order = kv.brain.demo_order(d.center, kv.head.pos, dt);
            move_head(kv, order, dt);
            strike(kv, &mut shake, &mut |_, _| {});
        }
        silence(&mut signal, &mut shake, &mut audio);
        return;
    }

    // Появиться, когда игрок в зоне; пропасть, когда зона погасла.
    if !kv.active {
        if !zone.inside {
            silence(&mut signal, &mut shake, &mut audio);
            return;
        }
        kv.brain.seed(ppos.x.to_bits() ^ ppos.z.to_bits().rotate_left(13));
        let at = kv.brain.spawn_point(ppos);
        let dir = (ppos.xz() - at).perp();
        kv.place(at, k::DEPTH_DORMANT, dir);
        kv.brain.state = State::Dormant;
        kv.active = true;
        // При входе в Дюны — скоро, даже если Кевина уже видели.
        kv.ambient_in = ambient_wait(&mut kv.brain, false);
    } else if !zone.inside && zone.fade <= 0.0 && kv.attack.is_none() {
        kv.active = false;
        kv.brain = Brain::default();
        silence(&mut signal, &mut shake, &mut audio);
        return;
    }

    kv.built_timer -= dt;
    if kv.built_timer <= 0.0 {
        kv.built_timer = 0.25;
        kv.built_near = built_near(ppos, k::BUILT_SAFE);
    }
    // Дальний показ: пока спит, иногда выныривает вдалеке у игрока на виду.
    if kv.attack.is_none() && kv.brain.state == State::Dormant && hunt_alive {
        kv.ambient_in -= dt;
        if kv.ambient_in <= 0.0 {
            kv.ambient_in = ambient_wait(&mut kv.brain, true);
            if begin_ambient(kv, ppos, facing) {
                info!("Кевин: дальний показ");
            }
        }
    }
    if kv.attack.is_some() {
        strike(kv, &mut shake, &mut |kv, st| attack_step(kv, st, dt));
    } else {
        let s = Senses {
            player: ppos,
            player_speed,
            vibration: if remote { remote_vib } else { vib.value },
            quiet: if remote { 0.0 } else { vib.quiet_secs },
            on_sand: vib.on_sand || remote,
            in_zone: zone.inside,
            zone_depth: zone::depth(ppos.x, ppos.z),
            alive: hunt_alive,
            since_respawn: kv.since_respawn,
            built_near: kv.built_near,
        };
        let ev = kv.brain.step(&s, kv.head.pos, dt);
        if ev.tracking_started {
            banners.write(super::banner::BannerRequest(super::banner::BannerKind::Tracking));
            shake.impulse(k::TRACK_TRAUMA);
        }
        let tracking = ev.tracking_started;
        if ev.attack && begin_attack(kv, ppos, facing, None) {
            strike(kv, &mut shake, &mut |kv, st| {
                if tracking {
                    st.sounds.write(DunesSound::TrackingStart);
                }
                attack_step(kv, st, dt);
            });
        } else {
            let order = kv.brain.order(&s);
            move_head(kv, order, dt);
            strike(kv, &mut shake, &mut |_, st| {
                if tracking {
                    st.sounds.write(DunesSound::TrackingStart);
                }
            });
        }
    }

    // Награда за удар: чешуя в точке удара.
    if let Some(t) = kv.scale_at.take() {
        let stack = crate::inventory::Stack::new(crate::inventory::Item::SilicaScale, 1);
        drops.write(crate::inventory::DropItem { stack, at: Some((t + Vec3::Y * 0.6, Vec3::Y * 2.0)), calm: false });
        info!("Кевин: выпала чешуя");
    }
    // Первая встреча: голова над песком на виду (баннер сам следит, что раз на сохранение).
    kv.sight_cd -= real_dt;
    if !flags.kevin_seen && kv.sight_cd <= 0.0 && kv.visible() && !kv.head_underground() && in_sight(kv.head.pos, me, my_facing) {
        kv.sight_cd = 1.0;
        banners.write(super::banner::BannerRequest(super::banner::BannerKind::FirstSight));
    }

    // Гул: сила по расстоянию до головы (по горизонтали), пока Кевин ползёт под песком.
    let dist = kv.head.pos.xz().distance(me.xz());
    let moving = (kv.head.speed / k::SPEED_TRACKING).clamp(0.3, 1.0);
    let amp = if alive && kv.head_underground() { smoothstep(k::RUMBLE_FAR, k::RUMBLE_NEAR, dist) * moving } else { 0.0 };
    let sway = if dist < k::SWAY_NEAR { amp } else { 0.0 };
    shake.set_rumble(Rumble::Kevin, amp, sway);
    let sig = KevinSignal { rumble: amp, attacking: kv.attack.is_some() };
    if *signal != sig {
        *signal = sig;
    }
    if (audio.rumble - amp).abs() > 0.01 {
        audio.rumble = amp;
    }
}

/// Шаг головы: руль, путь, сколько прошла под песком, пасть, хлыст.
fn move_head(kv: &mut Kevin, order: ai::Order, dt: f32) {
    let step = kv.head.speed * dt;
    kv.head.steer(order, dt);
    kv.path.push(kv.head.pos);
    kv.under_run = if kv.head_underground() { kv.under_run + step } else { 0.0 };
    // Над песком пасть приоткрыта.
    let above = kv.head.pos.y > terrain::surface_y(kv.head.pos.x, kv.head.pos.z);
    let want = if above { k::MOUTH_ABOVE } else { 0.0 };
    kv.mouth += (want - kv.mouth).clamp(-1.5 * dt, 1.5 * dt);
    update_whip(kv, dt);
}

/// Хлыст: копится от резких поворотов, затухает.
fn update_whip(kv: &mut Kevin, dt: f32) {
    let kick = (kv.head.yaw_rate.abs() - k::TURN_RATE_DEG.to_radians() * 0.5).max(0.0) * k::WHIP_GAIN;
    kv.whip = (kv.whip + kick * dt).min(k::WHIP_MAX);
    kv.whip = (kv.whip - k::WHIP_DECAY * dt * kv.whip.max(0.2)).max(0.0);
}

/// Плавный переход: 0 при `x` у `from`, 1 у `to` (from может быть больше to).
pub fn smoothstep(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Новый мир: Кевина нет.
pub fn reset(world: &mut World) {
    *world.resource_mut::<Kevin>() = Kevin::default();
}

// ---------- Отладка ----------

#[cfg(debug_assertions)]
#[derive(Resource, Default)]
struct DebugView {
    gizmo: bool,
}

#[cfg(debug_assertions)]
#[allow(clippy::too_many_arguments)]
fn debug_keys(
    keys: Res<ButtonInput<KeyCode>>,
    mut cmds: MessageReader<crate::chat::ChatCommand>,
    player: Query<&Transform, With<Player>>,
    (time, zone): (Res<Time>, Res<DeadZone>),
    mut vib: ResMut<Vibration>,
    mut kevin: ResMut<Kevin>,
    mut view: ResMut<DebugView>,
    mut chat: ResMut<crate::chat::ChatState>,
) {
    let now = time.elapsed_secs();
    let mut reply = |t: &str| {
        info!("{t}");
        chat.reply(t.to_string(), now);
    };
    let alt = keys.any_pressed([KeyCode::AltLeft, KeyCode::AltRight]);
    let mut act = None;
    let mut arg: Option<String> = None;
    for c in cmds.read() {
        let mut w = c.0.split_whitespace();
        if w.next() == Some("kevin") {
            act = w.next().map(str::to_string);
            arg = w.next().map(str::to_string);
        }
        // `/summon living kevin` — проплыть под песком рядом (только в Дюнах).
        if crate::critters::summon_living(&c.0).is_some_and(|(n, _)| n == "kevin") {
            act = Some("near".to_string());
        }
    }
    if alt {
        for (key, name) in [
            (KeyCode::Digit2, "demo"),
            (KeyCode::Digit3, "track"),
            (KeyCode::Digit4, "slow"),
            (KeyCode::Digit5, "gizmo"),
            (KeyCode::Digit6, "near"),
            (KeyCode::Digit7, "attack"),
            (KeyCode::Digit8, "god"),
            (KeyCode::Digit9, "ambient"),
        ] {
            if keys.just_pressed(key) {
                act = Some(name.to_string());
            }
        }
    }
    let (Some(act), Ok(ptf)) = (act, player.single()) else {
        return;
    };
    match act.as_str() {
        "demo" => {
            if kevin.demo.take().is_some() {
                kevin.active = false;
                reply("Кевин: демо выключено");
            } else {
                let fwd = ptf.forward().xz().normalize_or(Vec2::Y);
                let center = ptf.translation.xz() + fwd * 45.0;
                let at = center + fwd.perp() * 25.0;
                kevin.place(at, k::DEPTH_MIN, -fwd);
                kevin.head.speed = k::ARC_SPEED;
                kevin.brain.wander = center;
                kevin.brain.arcing = true;
                kevin.demo = Some(Demo { center });
                kevin.active = true;
                reply("Кевин: демо — плавает перед тобой и выныривает дугами (Alt+2 — выкл)");
            }
        }
        "ambient" => {
            if !zone.inside {
                reply("Кевин живёт только в Дюнах: сначала Alt+1");
            } else {
                kevin.demo = None;
                kevin.active = true;
                let facing = ptf.forward().xz().normalize_or(Vec2::Y);
                if begin_ambient(&mut kevin, ptf.translation, facing) {
                    reply("Кевин: дальний показ — смотри вперёд (Alt+9)");
                } else {
                    reply("Кевин: впереди нет песка для показа, повернись");
                }
            }
        }
        "track" => {
            if !zone.inside {
                reply("Кевин живёт только в Дюнах: сначала Alt+1");
            } else {
                // Появиться в 70 м и сразу идти к игроку; вибрация как от бега, чтобы след не потерялся сразу.
                kevin.demo = None;
                let fwd = ptf.forward().xz().normalize_or(Vec2::Y);
                let at = ai::leash(ptf.translation.xz() + fwd * 70.0);
                kevin.place(at, k::DEPTH_MIN, ptf.translation.xz() - at);
                kevin.active = true;
                kevin.brain.state = State::Tracking;
                kevin.brain.timer = 0.0;
                kevin.brain.last_seen = ptf.translation;
                kevin.brain.cooldown = 0.0;
                vib.value = vib.value.max(k::VIB_TRACK_AT);
                vib.quiet_secs = 0.0;
                reply("Кевин идёт к тебе под песком. Беги по песку! Замрёшь на 4 с — потеряет след");
            }
        }
        "near" => {
            // Проплыть под песком в 25 м перед игроком поперёк взгляда (посмотреть на след).
            if kevin.active {
                kevin.demo = None;
                let fwd = ptf.forward().xz().normalize_or(Vec2::Y);
                let at = ptf.translation.xz() + fwd * 28.0 - fwd.perp() * 14.0;
                kevin.place(at, k::DEPTH_MIN, fwd.perp());
                kevin.head.speed = k::SPEED_CIRCLING;
                kevin.brain.state = State::Lost;
                kevin.brain.timer = 0.0;
                kevin.brain.wander = at + fwd.perp() * 90.0;
                kevin.brain.last_seen = Vec3::new(kevin.brain.wander.x, 0.0, kevin.brain.wander.y);
                reply("Кевин: проплывает под песком перед тобой");
            } else {
                reply("Кевин живёт только в Дюнах: сначала /dunes");
            }
        }
        "attack" => {
            // Бросок прямо сейчас: Кевин под песком в 20 м сбоку (если его нет — появляется там).
            if !zone.inside {
                reply("Кевин живёт только в Дюнах: сначала Alt+1");
            } else {
                kevin.demo = None;
                if kevin.attack.is_none() {
                    let fwd = ptf.forward().xz().normalize_or(Vec2::Y);
                    // «front» — голова далеко впереди, тогда B выбирается прямо перед игроком.
                    let front = arg.as_deref() == Some("front");
                    let at = ptf.translation.xz() + if front { fwd * 50.0 } else { fwd.perp() * 20.0 };
                    kevin.place(at, k::DEPTH_MIN, fwd);
                    kevin.head.speed = k::SPEED_CIRCLING;
                    kevin.active = true;
                    let facing = fwd;
                    let side = front.then_some(false);
                    if begin_attack(&mut kevin, ptf.translation, facing, side) {
                        reply(if kevin.god { "Кевин: бросок! (бессмертие вкл)" } else { "Кевин: бросок! Смотри на тень и уходи вбок" });
                    } else {
                        reply("Кевин: некуда вынырнуть (нужен песок вокруг, без построек)");
                    }
                }
            }
        }
        "god" => {
            kevin.god = !kevin.god;
            reply(if kevin.god { "Кевин не ранит (Alt+8 — выкл)" } else { "Кевин снова ранит" });
        }
        "slow" => {
            kevin.time_scale = if kevin.time_scale < 1.0 { 1.0 } else { k::SLOW_SCALE };
            reply(&format!("Кевин: время x{}", kevin.time_scale));
        }
        "gizmo" => view.gizmo = !view.gizmo,
        _ => {}
    }
}

#[cfg(debug_assertions)]
fn debug_gizmos(view: Res<DebugView>, kevin: Res<Kevin>, vib: Res<Vibration>, player: Query<&Transform, With<Player>>, mut gizmos: Gizmos, mut last: Local<Option<State>>) {
    if !view.gizmo || !kevin.active {
        return;
    }
    if *last != Some(kevin.brain.state) {
        *last = Some(kevin.brain.state);
        info!("Кевин: {:?}, вибрация {:.2}", kevin.brain.state, vib.value);
    }
    let col = match kevin.brain.state {
        State::Dormant => Color::srgb(0.3, 0.8, 0.4),
        State::Tracking => Color::srgb(1.0, 0.7, 0.0),
        State::Lost => Color::srgb(0.6, 0.6, 0.6),
        State::Circling => Color::srgb(1.0, 0.3, 0.2),
        State::Attack => Color::srgb(1.0, 0.0, 0.6),
        State::Cooldown => Color::srgb(0.3, 0.5, 1.0),
    };
    if let Some(a) = &kevin.attack {
        let flat = |c: Vec3| Isometry3d::new(c + Vec3::Y * 0.2, Quat::from_rotation_x(std::f32::consts::FRAC_PI_2));
        gizmos.sphere(Isometry3d::from_translation(a.b), 1.0, Color::srgb(1.0, 0.6, 0.0));
        gizmos.sphere(Isometry3d::from_translation(a.apex), 1.0, Color::srgb(1.0, 1.0, 1.0));
        if let Some(t) = a.target {
            gizmos.circle(flat(t), k::KILL_RADIUS, Color::srgb(1.0, 0.0, 0.0));
            gizmos.circle(flat(t), k::NEAR_HURT_RADIUS, Color::srgb(1.0, 0.5, 0.0));
            gizmos.circle(flat(t), k::NEAR_RADIUS, Color::srgb(1.0, 1.0, 0.0));
        }
        if a.phase == attack::Phase::Fall {
            gizmos.sphere(Isometry3d::from_translation(a.mouth_center()), k::MOUTH_KILL_RADIUS, Color::srgb(1.0, 0.0, 0.0));
        }
    }
    gizmos.linestrip(kevin.path.iter_back().take(400), col);
    let h = kevin.head.pos;
    let top = Vec3::new(h.x, terrain::surface_y(h.x, h.z) + 0.3, h.z);
    gizmos.line(h, top, col);
    gizmos.sphere(Isometry3d::from_translation(top), 1.0, col);
    if let Ok(p) = player.single() {
        // Вибрация — жёлтый столбик рядом с игроком (1,5 = 3 м).
        let base = p.translation + Vec3::X;
        gizmos.line(base, base + Vec3::Y * vib.value * 2.0, Color::srgb(1.0, 1.0, 0.2));
        if kevin.brain.state == State::Circling {
            gizmos.circle(Isometry3d::new(p.translation, Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)), k::CIRCLE_RADIUS, col);
        }
    }
}

pub fn plugin(app: &mut App) {
    app.init_resource::<KevinSignal>()
        .init_resource::<Kevin>()
        .add_systems(
            Update,
            think.run_if(crate::critters::kevin_local).in_set(KevinSystems).after(ZoneSystems).after(super::seismo::SeismoSystems).before(crate::death_system::CameraOffsets),
        )
        .add_plugins((body::plugin, surface_fx::plugin));
    #[cfg(debug_assertions)]
    app.init_resource::<DebugView>().add_systems(Update, (debug_keys.before(KevinSystems), debug_gizmos.after(KevinSystems)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silica_scale_drops_about_35_percent() {
        let mut b = Brain::default();
        b.seed(7);
        let n = 20_000;
        let hits = (0..n).filter(|_| scale_drops(b.roll())).count();
        let rate = hits as f32 / n as f32;
        assert!((rate - k::SCALE_DROP_CHANCE).abs() < 0.02, "{rate}");
    }

    #[test]
    fn sight_needs_the_view_cone_and_distance() {
        let p = Vec3::ZERO;
        let f = Vec2::Y;
        assert!(in_sight(Vec3::new(10.0, 0.0, 100.0), p, f));
        assert!(!in_sight(Vec3::new(0.0, 0.0, -100.0), p, f), "сзади не видно");
        assert!(!in_sight(Vec3::new(0.0, 0.0, 300.0), p, f), "слишком далеко");
    }

    #[test]
    fn rumble_falls_off_with_distance() {
        assert_eq!(smoothstep(k::RUMBLE_FAR, k::RUMBLE_NEAR, 70.0), 0.0);
        assert_eq!(smoothstep(k::RUMBLE_FAR, k::RUMBLE_NEAR, 5.0), 1.0);
        let mid = smoothstep(k::RUMBLE_FAR, k::RUMBLE_NEAR, 30.0);
        assert!(mid > 0.2 && mid < 0.8);
    }
}
