//! Общие животные (docs/WORLD_SYNC.md, этап D): улитки, хомячки, пчёлы и Кевин.
//!
//! Устройство:
//! - Ведёт хост: появление вокруг всех игроков, ИИ, пропадание (`critters::Shared` — где остальные игроки;
//!   пишется здесь каждый кадр). У гостя свои улитки и хомячки не появляются и не думают (`critters::simulate`).
//! - Хост раз в `EVERY` собирает для каждого гостя `CritterFrame`: животные ближе `VIEW` к гостю (новые —
//!   `CritterNew` с видом и внешностью `critters::Look`), ушедшие дальше `VIEW + 10` или пропавшие — `gone`,
//!   положения (`CritterPose`, сжатые) — только изменившиеся, но не реже `KEEP`. Номер животного живёт,
//!   пока живёт сущность у хоста.
//! - Гость копит пришедшее (`Remote` с буфером положений), пока мир не готов. Потом собирает модели
//!   (`critters::NetSpawn` → модуль вида ставит `NetCritter`) и каждый кадр ставит их на `DELAY` позади, между
//!   двумя точками, как фигуры игроков. Анимацию досчитывает модуль вида (`NetAnim`, скорость в `Walker`).
//! - Удар гостя (`CritterHit` у гостя) → `Msg::CritterHit` хосту. Добыча и урон — у того, кто бил: у гостя
//!   улитка пропадает, панцирь роняет на землю хост (один, даже если били двое); хомячок убивает ударившего у него
//!   же, а у хоста прячется (`hamster::scare`).
//! - Пчёлы: хост шлёт рои вокруг своих домов (чанки грузятся только у хоста); злые летят к ближайшему игроку,
//!   укус гостю засчитывает сам гость (`bees::net_sting`). Дальние от хоста рои гость ведёт сам (`bees`).
//! - Кевин один на Дюны, у хоста охотится за ближайшим к голове игроком в Дюнах (`Pose::vib` гостя); гостю идёт голова (`KevinPose`), путь тела гость тянет сам.
//!   Пока Кевин хоста приходит, свой `think` у гостя стоит (`Shared::kevin_remote`). Бросок рядом с гостем
//!   (голова над песком ближе `KEVIN_KILL`) убивает гостя у него же.
//! - Птицы — только для красоты в небе (`qol::birds`), у каждого свои.
//!
//! Проверка без рук: `DREAMORE_NET_CRITTERS=<сек>` — хост через столько секунд вызывает улиток и хомячков у
//! первого гостя, оба раз в 2 с пишут в журнал `CRIT` положения одних и тех же номеров;
//! `DREAMORE_NET_CRITTER_HIT=<сек>` — гость бьёт ближайшую улитку хоста.

use super::Peers;
use super::transport::{Client, Server};
use super::wire::{CritterFrame, CritterNew, CritterPose, KevinPose, Msg};
use crate::critters::bees::Bee;
use crate::critters::hamster::Hamster;
use crate::critters::{Critter, CritterHit, CritterSummon, Kind, Look, NetAnim, NetCritter, NetKind, NetSpawn, Shared, Walker};
use crate::dunes::kevin::Kevin;
use crate::player::Player;
use bevy::ecs::message::{MessageCursor, Messages};
use bevy::prelude::*;
use std::collections::{HashMap, HashSet, VecDeque};

/// Как часто слать гостям, с.
const EVERY: f64 = 0.1;
/// Гостю — животные ближе, м (дальше `VIEW + 10` — пропадают у него).
const VIEW: f32 = 90.0;
/// Неизменное положение повторяется не реже, с.
const KEEP: f64 = 1.0;
/// Показ у гостя отстаёт: при 10 пакетах в секунду есть две точки для плавности.
pub const DELAY: f64 = 0.22;
/// Ближе стольких метров пропавшая у хоста улитка сплющивается на глазах, дальше просто исчезает.
const SQUASH_NEAR: f32 = 15.0;
/// Больше записей в одном кадре не принимаем.
const MAX_LIST: usize = 4096;
/// Модель не собралась за это время — попросить снова, с.
const RESPAWN_ASK: f64 = 1.0;
/// Кевин хоста не приходил дольше — у гостя снова свой, с.
const KEVIN_QUIET: f64 = 1.0;
/// Бросок Кевина хоста убивает гостя, если голова над песком ближе, м.
const KEVIN_KILL: f32 = 3.6;

/// Номер вида в сети (`CritterNew::kind`): только в конец.
pub fn kind_code(k: NetKind) -> u8 {
    match k {
        NetKind::Snail => 0,
        NetKind::Hamster => 1,
        NetKind::Bee => 2,
    }
}

pub fn kind_of(code: u8) -> Option<NetKind> {
    match code {
        0 => Some(NetKind::Snail),
        1 => Some(NetKind::Hamster),
        2 => Some(NetKind::Bee),
        _ => None,
    }
}

/// Сжать положение: см, мрад (YXZ), см/с.
pub fn pack(id: u32, tf: &Transform, speed: f32, anim: u8) -> CritterPose {
    let t = tf.translation;
    let (y, x, z) = tf.rotation.to_euler(EulerRot::YXZ);
    let cm = |v: f32| (v * 100.0).round().clamp(i32::MIN as f32, i32::MAX as f32) as i32;
    let mrad = |a: f32| (a * 1000.0).round().clamp(-32_000.0, 32_000.0) as i16;
    CritterPose { id, p: [cm(t.x), cm(t.y), cm(t.z)], r: [mrad(y), mrad(x), mrad(z)], s: (speed * 100.0).round().clamp(-32_000.0, 32_000.0) as i16, a: anim }
}

/// Разжать: место, поворот, скорость.
pub fn unpack(p: &CritterPose) -> (Vec3, Quat, f32) {
    let pos = Vec3::new(p.p[0] as f32, p.p[1] as f32, p.p[2] as f32) / 100.0;
    let r = |i: usize| p.r[i] as f32 / 1000.0;
    (pos, Quat::from_euler(EulerRot::YXZ, r(0), r(1), r(2)), p.s as f32 / 100.0)
}

/// Показ в момент `t`: между соседними точками (поворот — по короткой дуге), до первой — первая,
/// после последней — последняя. Состояние — у ближней точки.
pub fn sample(track: &VecDeque<(f64, CritterPose)>, t: f64) -> Option<(Vec3, Quat, f32, u8)> {
    let (first, last) = (track.front()?, track.back()?);
    let one = |p: &CritterPose| {
        let (a, b, c) = unpack(p);
        (a, b, c, p.a)
    };
    if t <= first.0 {
        return Some(one(&first.1));
    }
    if t >= last.0 {
        return Some(one(&last.1));
    }
    let i = track.iter().position(|(ti, _)| *ti > t)?;
    let ((ta, a), (tb, b)) = (track[i - 1], track[i]);
    let k = if tb > ta { ((t - ta) / (tb - ta)) as f32 } else { 1.0 };
    let (pa, ra, sa) = unpack(&a);
    let (pb, rb, sb) = unpack(&b);
    Some((pa.lerp(pb, k), ra.slerp(rb, k), sa + (sb - sa) * k, if k < 0.5 { a.a } else { b.a }))
}

/// Пришедший кадр годится: размеры разумные, числа конечные.
pub fn frame_ok(f: &CritterFrame) -> bool {
    f.new.len() <= MAX_LIST
        && f.gone.len() <= MAX_LIST
        && f.poses.len() <= MAX_LIST
        && f.new.iter().all(|n| n.scale.is_finite() && n.scale > 0.0 && n.scale < 100.0 && kind_of(n.kind).is_some())
        && f.kevin.is_none_or(|k| k.p.iter().chain([&k.yaw, &k.pitch, &k.speed, &k.mouth, &k.whip]).all(|v| v.is_finite() && v.abs() < 100_000.0))
}

// ---------- Хост ----------

/// Животное хоста в этом такте.
#[derive(Clone, Copy, Debug)]
pub struct Item {
    pub kind: u8,
    pub look: u32,
    pub scale: f32,
    pub pose: CritterPose,
    pub at: Vec3,
}

/// Что уже знает один гость: номер → (последнее посланное положение, когда).
#[derive(Default, Debug)]
pub struct Seen {
    known: HashMap<u32, (CritterPose, f64)>,
}

/// Кадр для гостя в точке `at` (без Кевина). `items` — все животные хоста по номерам.
pub fn frame_for(seen: &mut Seen, items: &HashMap<u32, Item>, at: Vec3, now: f64) -> CritterFrame {
    let mut f = CritterFrame::default();
    let near = |it: &Item, r: f32| it.at.xz().distance(at.xz()) < r;
    // Ушли или пропали.
    let gone: Vec<u32> = seen.known.keys().copied().filter(|id| items.get(id).is_none_or(|it| !near(it, VIEW + 10.0))).collect();
    for id in gone {
        seen.known.remove(&id);
        f.gone.push(id);
    }
    let mut ids: Vec<&u32> = items.keys().collect();
    ids.sort();
    for id in ids {
        let it = &items[id];
        match seen.known.get_mut(id) {
            Some((last, when)) => {
                if *last != it.pose || now - *when >= KEEP {
                    *last = it.pose;
                    *when = now;
                    f.poses.push(it.pose);
                }
            }
            None if near(it, VIEW) => {
                seen.known.insert(*id, (it.pose, now));
                f.new.push(CritterNew { kind: it.kind, look: it.look, scale: it.scale, pose: it.pose });
            }
            None => {}
        }
    }
    f
}

#[derive(Default)]
struct HostState {
    /// Сущность → номер (номер живёт вместе с сущностью).
    ids: HashMap<Entity, u32>,
    next_id: u32,
    guests: HashMap<u32, Seen>,
    next: f64,
}

// ---------- Гость ----------

/// Животное хоста у гостя.
struct Remote {
    kind: NetKind,
    look: u32,
    scale: f32,
    track: VecDeque<(f64, CritterPose)>,
    /// Когда просили собрать модель (0 — ещё не просили).
    asked: f64,
    entity: Option<Entity>,
    yaw: f32,
}

impl Remote {
    fn push(&mut self, now: f64, p: CritterPose) {
        // После паузы (стояло, положения не слались) — повторить старое, чтобы движение началось вовремя.
        if let Some(&(t, last)) = self.track.back()
            && now - t > EVERY * 2.5
        {
            self.track.push_back((now - EVERY, last));
        }
        self.track.push_back((now, p));
        while self.track.len() > 24 {
            self.track.pop_front();
        }
    }
}

#[derive(Default)]
struct GuestState {
    herd: HashMap<u32, Remote>,
    /// Убитые гостем: положения не принимать, пока хост не пришлёт `gone`.
    killed: HashSet<u32>,
    by_entity: HashMap<Entity, u32>,
    hits: Option<MessageCursor<CritterHit>>,
    kevin: VecDeque<(f64, KevinPose)>,
    kevin_heard: f64,
    /// Кевин хоста уже стоит в своём ресурсе.
    kevin_on: bool,
    kevin_struck: bool,
}

/// Всё сетевое о животных.
#[derive(Resource, Default)]
pub struct CritterSync {
    host: HostState,
    guest: GuestState,
    log_next: f64,
    test_done: (bool, bool),
}

fn state(world: &mut World) -> Mut<'_, CritterSync> {
    world.get_resource_or_insert_with(CritterSync::default)
}

fn ready(world: &World) -> bool {
    matches!(*world.resource::<crate::menu::Screen>(), crate::menu::Screen::Playing | crate::menu::Screen::Pause)
}

/// Сеть выключена: забыть всё, животные хоста у гостя пропадают, Кевин хоста тоже.
pub fn reset(world: &mut World) {
    let kevin_on = world.get_resource::<CritterSync>().is_some_and(|s| s.guest.kevin_on);
    if world.get_resource::<CritterSync>().is_some() {
        *world.resource_mut::<CritterSync>() = CritterSync::default();
    }
    let proxies: Vec<Entity> = world.query_filtered::<Entity, With<NetCritter>>().iter(world).collect();
    for e in proxies {
        let _ = world.try_despawn(e);
    }
    if kevin_on {
        crate::dunes::kevin::reset(world);
    }
    if world.get_resource::<Shared>().is_some() {
        *world.resource_mut::<Shared>() = Shared::default();
    }
}

fn my_pos(world: &mut World) -> Option<Vec3> {
    world.query_filtered::<&Transform, With<Player>>().iter(world).next().map(|t| t.translation)
}

/// Хост, каждый кадр: где гости, номера животных, кадры гостям.
pub fn host_tick(world: &mut World, server: &Server, now: f64) {
    let (guests, vibs): (Vec<(u32, Vec3)>, Vec<f32>) = {
        let peers = world.resource::<Peers>();
        peers.others().filter_map(|(id, p)| p.pose(now).map(|q| ((id, Vec3::from(q.pos)), q.vib))).unzip()
    };
    {
        let mut sh = world.resource_mut::<Shared>();
        sh.guest = false;
        sh.host = None;
        sh.kevin_remote = false;
        sh.others = guests.iter().map(|g| g.1).collect();
        sh.others_vib = vibs;
    }
    test_host(world, now, &guests);
    if !ready(world) {
        return;
    }
    {
        let mut s = state(world);
        if now < s.host.next {
            return;
        }
        s.host.next = now + EVERY;
    }
    let mut q = world.query_filtered::<(Entity, &Transform, &Look, Option<&Critter>, Option<&Walker>, Option<&Hamster>, Option<&Bee>), Without<NetCritter>>();
    let list: Vec<(Entity, Transform, u32, NetKind, f32, u8)> = q
        .iter(world)
        .filter_map(|(e, tf, look, c, w, h, b)| {
            let (kind, anim) = match (c.map(|c| c.kind), h, b) {
                (Some(Kind::Snail), _, _) => (NetKind::Snail, 0),
                (Some(Kind::Hamster), Some(h), _) => (NetKind::Hamster, h.state.index()),
                (None, _, Some(b)) => (NetKind::Bee, b.mood.index()),
                _ => return None,
            };
            Some((e, *tf, look.0, kind, w.map_or(0.0, |w| w.speed), anim))
        })
        .collect();
    let kevin = {
        let kv = world.resource::<Kevin>();
        kv.active.then(|| KevinPose {
            p: kv.head.pos.to_array(),
            yaw: kv.head.yaw,
            pitch: kv.head.pitch,
            speed: kv.head.speed,
            mouth: kv.mouth,
            whip: kv.whip,
            attack: kv.attack.is_some(),
        })
    };
    let mut s = state(world);
    let h = &mut s.host;
    let alive: HashSet<Entity> = list.iter().map(|l| l.0).collect();
    h.ids.retain(|e, _| alive.contains(e));
    let mut items = HashMap::new();
    for (e, tf, look, kind, speed, anim) in list {
        let id = *h.ids.entry(e).or_insert_with(|| {
            h.next_id += 1;
            h.next_id
        });
        items.insert(id, Item { kind: kind_code(kind), look, scale: tf.scale.x, pose: pack(id, &tf, speed, anim), at: tf.translation });
    }
    h.guests.retain(|id, _| guests.iter().any(|g| g.0 == *id));
    for (gid, at) in guests {
        let seen = h.guests.entry(gid).or_default();
        let mut f = frame_for(seen, &items, at, now);
        f.kevin = kevin;
        if f.new.is_empty() && f.gone.is_empty() && f.poses.is_empty() && f.kevin.is_none() {
            continue;
        }
        server.send(gid, &Msg::Critters(f));
    }
}

/// Хост: сообщение гостя о животных.
pub fn host_msg(world: &mut World, from: u32, msg: Msg) {
    let Msg::CritterHit { id } = msg else { return };
    let entity = state(world).host.ids.iter().find(|(_, i)| **i == id).map(|(e, _)| *e);
    let Some(e) = entity else { return };
    let kind = world.get::<Critter>(e).map(|c| c.kind);
    match kind {
        Some(Kind::Snail) => {
            info!("CRIT гость #{from} убил улитку #{id}");
            // Как свой удар: панцирь падает на землю (общий предмет), улитка пропадает.
            world.write_message(CritterHit { entity: e, kind: Kind::Snail });
        }
        Some(Kind::Hamster) => {
            info!("CRIT гость #{from} замахнулся на хомячка #{id}");
            if let Some(mut h) = world.get_mut::<Hamster>(e) {
                crate::critters::hamster::scare(&mut h);
            }
        }
        None => {}
    }
}

/// Хост: гость унёс хомячка с этим номером в ведре.
pub fn host_take(world: &mut World, id: u32) {
    let entity = state(world).host.ids.iter().find(|(_, i)| **i == id).map(|(e, _)| *e);
    if let Some(e) = entity.filter(|e| world.get::<Critter>(*e).is_some_and(|c| c.kind == Kind::Hamster)) {
        let _ = world.try_despawn(e);
    }
}

// ---------- Гость ----------

/// Гость сам унёс хомячка: больше его не показывать, пока хост не подтвердит.
pub fn guest_take(world: &mut World, id: u32) {
    let mut s = state(world);
    s.guest.herd.remove(&id);
    s.guest.killed.insert(id);
}

/// Гость: кадр от хоста (копится, пока мир не готов).
pub fn guest_msg(world: &mut World, msg: Msg, now: f64) {
    let Msg::Critters(f) = msg else { return };
    if !frame_ok(&f) {
        return;
    }
    let mut s = state(world);
    let g = &mut s.guest;
    for id in f.gone {
        g.herd.remove(&id);
        g.killed.remove(&id);
    }
    for n in f.new {
        let Some(kind) = kind_of(n.kind) else { continue };
        if g.killed.contains(&n.pose.id) {
            continue;
        }
        let r = g.herd.entry(n.pose.id).or_insert(Remote { kind, look: n.look, scale: n.scale, track: VecDeque::new(), asked: 0.0, entity: None, yaw: 0.0 });
        r.push(now, n.pose);
    }
    for p in f.poses {
        if let Some(r) = g.herd.get_mut(&p.id) {
            r.push(now, p);
        }
    }
    if let Some(k) = f.kevin {
        g.kevin.push_back((now, k));
        while g.kevin.len() > 24 {
            g.kevin.pop_front();
        }
        g.kevin_heard = now;
    }
}

/// Гость, каждый кадр в мире хоста: где остальные, модели животных, их положения, удары — хосту.
pub fn guest_tick(world: &mut World, client: &Client, now: f64) {
    let (others, host) = {
        let peers = world.resource::<Peers>();
        let others: Vec<Vec3> = peers.others().filter_map(|(_, p)| Some(Vec3::from(p.pose(now)?.pos))).collect();
        let host = peers.list.get(&0).and_then(|p| p.pose(now)).map(|p| Vec3::from(p.pos));
        (others, host)
    };
    let kevin_remote = now - state(world).guest.kevin_heard < KEVIN_QUIET;
    {
        let mut sh = world.resource_mut::<Shared>();
        sh.guest = true;
        sh.others = others;
        sh.host = host;
        sh.kevin_remote = kevin_remote;
    }
    if !ready(world) {
        return;
    }
    // Удары своего игрока по животным хоста.
    let hits: Vec<Entity> = {
        let mut cursor = state(world).guest.hits.take().unwrap_or_else(|| world.resource::<Messages<CritterHit>>().get_cursor_current());
        let msgs = world.resource::<Messages<CritterHit>>();
        let list = cursor.read(msgs).map(|h| h.entity).collect();
        state(world).guest.hits = Some(cursor);
        list
    };
    // Свои улитки и хомячки (остались из своего мира) у гостя не живут: животных ведёт хост.
    let own: Vec<Entity> = world.query_filtered::<Entity, (With<Critter>, Without<NetCritter>)>().iter(world).collect();
    for e in own {
        let _ = world.try_despawn(e);
    }
    let found: Vec<(Entity, u32)> = world.query::<(Entity, &NetCritter)>().iter(world).map(|(e, n)| (e, n.0)).collect();
    let mut s = state(world);
    let g = &mut s.guest;
    let mut sent = HashSet::new();
    for e in hits {
        let Some(&id) = g.by_entity.get(&e) else { continue };
        if !sent.insert(id) {
            continue;
        }
        client.send(&Msg::CritterHit { id });
        // Улитка у гостя уже пропала (панцирь уронит хост): больше не показывать.
        if g.herd.get(&id).is_some_and(|r| r.kind == NetKind::Snail) {
            g.herd.remove(&id);
            g.killed.insert(id);
        }
        info!("CRIT удар по #{id} отправлен хосту");
    }
    // Свести модели с тем, что прислал хост.
    for r in g.herd.values_mut() {
        r.entity = None;
    }
    let mut extra = Vec::new();
    g.by_entity.clear();
    for (e, id) in found {
        match g.herd.get_mut(&id) {
            Some(r) if r.entity.is_none() => {
                r.entity = Some(e);
                g.by_entity.insert(e, id);
            }
            _ => extra.push(e),
        }
    }
    let mut spawn = Vec::new();
    let mut place = Vec::new();
    for (id, r) in &mut g.herd {
        let Some((at, rot, speed, anim)) = sample(&r.track, now - DELAY) else { continue };
        match r.entity {
            None if r.asked == 0.0 || now - r.asked > RESPAWN_ASK => {
                r.asked = now;
                spawn.push(NetSpawn { id: *id, kind: r.kind, look: r.look, scale: r.scale, at, rot });
            }
            None => {}
            Some(e) => {
                let yaw = rot.to_euler(EulerRot::YXZ).0;
                let turn = (yaw - r.yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
                r.yaw = yaw;
                place.push((e, at, rot, speed, anim, turn));
            }
        }
    }

    // Улитка пропала рядом с игроком — её раздавил кто-то другой (далёких хост просто перестаёт слать).
    let me = my_pos(world);
    for e in extra {
        let snail = world.get::<Critter>(e).is_some_and(|c| c.kind == Kind::Snail);
        match world.get::<Transform>(e).copied() {
            Some(tf) if snail && me.is_some_and(|m| m.distance(tf.translation) < SQUASH_NEAR) => {
                crate::critters::snail::squash(&mut world.commands().entity(e), &tf);
            }
            _ => {
                let _ = world.try_despawn(e);
            }
        }
    }
    world.flush();
    for m in spawn {
        world.write_message(m);
    }
    let dt = world.resource::<Time>().delta_secs().max(1e-3);
    for (e, at, rot, speed, anim, turn) in place {
        if let Some(mut tf) = world.get_mut::<Transform>(e) {
            tf.translation = at;
            tf.rotation = rot;
        }
        if let Some(mut w) = world.get_mut::<Walker>(e) {
            w.speed = speed;
            w.turn += ((turn / dt).clamp(-2.0, 2.0) - w.turn) * 0.2;
            w.heading = rot.to_euler(EulerRot::YXZ).0;
        }
        if let Some(mut a) = world.get_mut::<NetAnim>(e)
            && a.0 != anim
        {
            a.0 = anim;
        }
    }
    guest_kevin(world, now, kevin_remote);
    test_guest(world, now);
}

/// Гость: Кевин хоста в своём ресурсе (голова по сети, путь тела — свой).
fn guest_kevin(world: &mut World, now: f64, remote: bool) {
    let (on, pose) = {
        let s = state(world);
        (s.guest.kevin_on, sample_kevin(&s.guest.kevin, now - DELAY))
    };
    if !remote {
        if on {
            crate::dunes::kevin::reset(world);
            let mut s = state(world);
            s.guest.kevin_on = false;
            s.guest.kevin.clear();
        }
        return;
    }
    let Some(k) = pose else { return };
    let dt = world.resource::<Time>().delta_secs();
    let me = my_pos(world);
    let alive = world.resource::<crate::death_system::DeathState>().alive();
    let mut kv = world.resource_mut::<Kevin>();
    let head = Vec3::from(k.p);
    if !on {
        *kv = Kevin::default();
        let ground = crate::world::terrain::surface_y(head.x, head.z);
        kv.place(head.xz(), ground - head.y, Vec2::new(k.yaw.sin(), k.yaw.cos()));
    }
    let step = head.distance(kv.head.pos);
    kv.active = true;
    kv.head.pos = head;
    kv.head.yaw = k.yaw;
    kv.head.pitch = k.pitch;
    kv.head.speed = k.speed;
    kv.path.push(head);
    kv.under_run = if kv.head_underground() { kv.under_run + step } else { 0.0 };
    kv.mouth = k.mouth;
    kv.whip = k.whip;
    kv.t = (kv.t + dt) % 10_000.0;
    let above = !kv.head_underground();
    let mut s = state(world);
    s.guest.kevin_on = true;
    let kill = k.attack && above && alive && me.is_some_and(|m| m.distance(head) < KEVIN_KILL || (m + Vec3::Y).distance(head) < KEVIN_KILL);
    if !k.attack {
        s.guest.kevin_struck = false;
    } else if kill && !s.guest.kevin_struck {
        s.guest.kevin_struck = true;

        info!("CRIT Кевин хоста задел гостя");
        world.write_message(crate::survival::Damage::kill(crate::survival::DamageCause::Kevin));
    }
}

/// Голова Кевина в момент `t`, между двумя точками.
pub fn sample_kevin(track: &VecDeque<(f64, KevinPose)>, t: f64) -> Option<KevinPose> {
    let (first, last) = (track.front()?, track.back()?);
    if t <= first.0 {
        return Some(first.1);
    }
    if t >= last.0 {
        return Some(last.1);
    }
    let i = track.iter().position(|(ti, _)| *ti > t)?;
    let ((ta, a), (tb, b)) = (track[i - 1], track[i]);
    let k = if tb > ta { ((t - ta) / (tb - ta)) as f32 } else { 1.0 };
    let lerp = |x: f32, y: f32| x + (y - x) * k;
    let turn = (b.yaw - a.yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
    Some(KevinPose {
        p: [lerp(a.p[0], b.p[0]), lerp(a.p[1], b.p[1]), lerp(a.p[2], b.p[2])],
        yaw: a.yaw + turn * k,
        pitch: lerp(a.pitch, b.pitch),
        speed: lerp(a.speed, b.speed),
        mouth: lerp(a.mouth, b.mouth),
        whip: lerp(a.whip, b.whip),
        attack: if k < 0.5 { a.attack } else { b.attack },
    })
}

// ---------- Проверка без рук ----------

fn env_secs(name: &str) -> Option<f64> {
    std::env::var(name).ok().and_then(|s| s.parse().ok())
}

fn wall_ms() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis())
}

/// Раз в 2 с — положения животных (до 6 с наименьшими номерами) с настенным временем.
fn log_herd(world: &mut World, now: f64, side: &str) {
    if env_secs("DREAMORE_NET_CRITTERS").is_none() {
        return;
    }
    {
        let mut s = state(world);
        if now < s.log_next {
            return;
        }
        s.log_next = now + 2.0;
    }
    let mut list: Vec<(u32, Vec3)> = if side == "host" {
        let ids = state(world).host.ids.clone();
        let mut q = world.query::<&Transform>();
        ids.iter().filter_map(|(e, id)| Some((*id, q.get(world, *e).ok()?.translation))).collect()
    } else {
        world.query::<(&NetCritter, &Transform)>().iter(world).map(|(n, tf)| (n.0, tf.translation)).collect()
    };
    list.sort_by_key(|l| l.0);
    let n = list.len();
    let text: Vec<String> = list.iter().take(6).map(|(id, p)| format!("#{id} ({:.2} {:.2} {:.2})", p.x, p.y, p.z)).collect();
    info!("CRIT {side} wall={} t={now:.1} count={n} | {}", wall_ms(), text.join(" | "));
}

/// Хост: `DREAMORE_NET_CRITTERS=<сек>` — улитки и хомячки у первого гостя.
fn test_host(world: &mut World, now: f64, guests: &[(u32, Vec3)]) {
    log_herd(world, now, "host");
    let Some(at) = env_secs("DREAMORE_NET_CRITTERS") else { return };
    if now < at || state(world).test_done.0 || !ready(world) {
        return;
    }
    let Some(&(_, g)) = guests.first() else { return };
    state(world).test_done.0 = true;
    for (kind, dx) in [(Kind::Snail, 4.0), (Kind::Hamster, -6.0)] {
        world.write_message(CritterSummon { kind, count: 3, at: g + Vec3::new(dx, 0.0, 3.0) });
    }
    info!("CRIT host: вызвал улиток и хомячков у гостя {:.1} {:.1} {:.1}", g.x, g.y, g.z);
}

/// Гость: `DREAMORE_NET_CRITTER_HIT=<сек>` — удар по ближайшей улитке хоста (как удар игрока).
fn test_guest(world: &mut World, now: f64) {
    log_herd(world, now, "guest");
    let Some(at) = env_secs("DREAMORE_NET_CRITTER_HIT") else { return };
    if now < at || state(world).test_done.1 {
        return;
    }
    let Some(me) = my_pos(world) else { return };
    let best = world
        .query_filtered::<(Entity, &Critter, &Transform), With<NetCritter>>()
        .iter(world)
        .filter(|(_, c, _)| c.kind == Kind::Snail)
        .min_by(|a, b| a.2.translation.distance(me).total_cmp(&b.2.translation.distance(me)))
        .map(|(e, _, _)| e);
    let Some(e) = best else { return };
    state(world).test_done.1 = true;
    info!("CRIT guest: бью улитку {e:?}");
    world.write_message(CritterHit { entity: e, kind: Kind::Snail });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tf(x: f32, yaw: f32) -> Transform {
        Transform::from_xyz(x, 1.0, -2.0).with_rotation(Quat::from_rotation_y(yaw))
    }

    #[test]
    fn pose_survives_packing() {
        let t = tf(123.456, 2.5).with_rotation(Quat::from_euler(EulerRot::YXZ, -3.0, 0.3, -0.2));
        let p = pack(7, &t, 1.234, 3);
        let (pos, rot, speed) = unpack(&p);
        assert!(pos.distance(t.translation) < 0.01);
        assert!(rot.angle_between(t.rotation) < 0.003);
        assert!((speed - 1.23).abs() < 0.011);
        assert_eq!((p.id, p.a), (7, 3));
        // Через RON — то же самое.
        let f = CritterFrame { new: vec![CritterNew { kind: 1, look: 99, scale: 2.7, pose: p }], gone: vec![3], poses: vec![p], kevin: Some(KevinPose::default()) };
        let back = super::super::wire::read_msg(&mut &super::super::wire::encode(&Msg::Critters(f.clone()))[..]).unwrap();
        assert_eq!(back, Msg::Critters(f));
    }

    #[test]
    fn sample_interpolates_and_turns_short_way() {
        let mut track = VecDeque::new();
        track.push_back((1.0, pack(1, &tf(0.0, 3.0), 0.0, 0)));
        track.push_back((2.0, pack(1, &tf(2.0, -3.0), 1.0, 5)));
        let (p, r, s, a) = sample(&track, 1.5).unwrap();
        assert!((p.x - 1.0).abs() < 0.01 && (s - 0.5).abs() < 0.01 && a == 5);
        // Между 3 и −3 рад — через π, а не через ноль.
        assert!(r.angle_between(Quat::from_rotation_y(std::f32::consts::PI)) < 0.01);
        assert_eq!(sample(&track, 0.0).unwrap().3, 0);
        assert!((sample(&track, 9.0).unwrap().0.x - 2.0).abs() < 0.01);
        assert!(sample(&VecDeque::new(), 1.0).is_none());
    }

    #[test]
    fn guest_gets_near_ones_then_moves_and_losses() {
        let item = |id: u32, x: f32| Item { kind: 0, look: 5, scale: 2.0, pose: pack(id, &tf(x, 0.0), 0.0, 0), at: Vec3::new(x, 0.0, 0.0) };
        let mut items: HashMap<u32, Item> = [(1, item(1, 10.0)), (2, item(2, 500.0))].into();
        let mut seen = Seen::default();
        let f = frame_for(&mut seen, &items, Vec3::ZERO, 0.0);
        assert_eq!(f.new.iter().map(|n| n.pose.id).collect::<Vec<_>>(), vec![1], "дальнее не шлётся");
        assert!(f.poses.is_empty() && f.gone.is_empty());
        // Не сдвинулось — молчим до `KEEP`, потом повтор.
        assert!(frame_for(&mut seen, &items, Vec3::ZERO, 0.1).poses.is_empty());
        assert_eq!(frame_for(&mut seen, &items, Vec3::ZERO, 1.2).poses.len(), 1);
        items.insert(1, item(1, 11.0));
        assert_eq!(frame_for(&mut seen, &items, Vec3::ZERO, 1.3).poses.len(), 1);
        // Чуть дальше `VIEW` — ещё видно (без дрожания на границе), сильно дальше — пропало.
        items.insert(1, item(1, VIEW + 5.0));
        assert!(frame_for(&mut seen, &items, Vec3::ZERO, 1.4).gone.is_empty());
        items.insert(1, item(1, VIEW + 20.0));
        assert_eq!(frame_for(&mut seen, &items, Vec3::ZERO, 1.5).gone, vec![1]);
        // Пропало у хоста.
        items.insert(1, item(1, 1.0));
        frame_for(&mut seen, &items, Vec3::ZERO, 1.6);
        items.remove(&1);
        assert_eq!(frame_for(&mut seen, &items, Vec3::ZERO, 1.7).gone, vec![1]);
    }

    #[test]
    fn bad_frames_are_refused() {
        let p = pack(1, &tf(0.0, 0.0), 0.0, 0);
        let good = CritterFrame { new: vec![CritterNew { kind: 2, look: 0, scale: 2.0, pose: p }], ..default() };
        assert!(frame_ok(&good));
        let mut bad = good.clone();
        bad.new[0].scale = f32::NAN;
        assert!(!frame_ok(&bad));
        let mut bad = good.clone();
        bad.new[0].kind = 99;
        assert!(!frame_ok(&bad));
        let bad = CritterFrame { kevin: Some(KevinPose { yaw: f32::INFINITY, ..default() }), ..default() };
        assert!(!frame_ok(&bad));
        for k in [NetKind::Snail, NetKind::Hamster, NetKind::Bee] {
            assert_eq!(kind_of(kind_code(k)), Some(k));
        }
    }

    #[test]
    fn kevin_head_is_interpolated() {
        let mut track = VecDeque::new();
        track.push_back((0.0, KevinPose { p: [0.0, -5.0, 0.0], yaw: 0.1, attack: false, ..default() }));
        track.push_back((1.0, KevinPose { p: [10.0, -5.0, 0.0], yaw: 0.3, attack: true, ..default() }));
        let k = sample_kevin(&track, 0.25).unwrap();
        assert!((k.p[0] - 2.5).abs() < 1e-4 && (k.yaw - 0.15).abs() < 1e-4 && !k.attack);
        assert!(sample_kevin(&track, 0.9).unwrap().attack);
    }

    #[test]
    fn looks_round_trip() {
        use crate::critters::{bees, hamster, snail};
        let l = snail::look_pack(2, 1, snail::Size::Large, 4.0);
        let (b, s, size, seed) = snail::look_unpack(l, 3, 3);
        assert_eq!((b, s, size), (2, 1, snail::Size::Large));
        assert!((seed - 4.0).abs() < 0.01);
        let (coat, seed) = hamster::look_unpack(hamster::look_pack(hamster::Coat::Golden, 7.3));
        assert_eq!(coat, hamster::Coat::Golden);
        assert!((seed - 7.3).abs() < 0.01);
        assert!((bees::look_unpack(bees::look_pack(33.0)) - 33.0).abs() < 0.05);
        for st in hamster::State::ALL {
            assert_eq!(hamster::State::from_index(st.index()), st);
        }
        for m in bees::Mood::ALL {
            assert_eq!(bees::Mood::from_index(m.index()), m);
        }
    }
}
