//! Общий мир, этап C (docs/WORLD_SYNC.md): предметы на земле и корзины с рыбой.
//!
//! Устройство:
//! - У каждого лежащего предмета сетевой номер `NetDrop` (у корзины — `NetBasket`): старшие 32 бита —
//!   номер игрока, у которого он появился (у хоста 0), младшие — его счётчик. Номера не пересекаются.
//! - Хост главный. Раз в `EVERY` каждый ищет у себя новое: предмет без номера — свой (выброшен,
//!   выпал из добычи, после смерти…), получает номер и уходит в сеть (`DropEv::New`, корзина — `Basket`).
//!   Пришедшее из сети ставится через `NetSpawnDrop`/`NetSpawnBasket` уже с номером: обратно не уходит.
//! - Летит и катится предмет у каждого сам. Место поправляет тот, кто его двигал (выбросил, держит,
//!   пнул своим телом): пока держит — раз в `EVERY`, отпустил — место и скорость, лёг — итог (`Move`).
//! - Подобрать: гость не берёт сам (`drops::pickup` кладёт просьбу в `Ask`), а просит хоста (`Take`).
//!   Хост отдаёт сколько есть ровно одному (`Got`), всем — `Count` или `Gone`. Хост берёт сам, как без
//!   сети, и рассылает итог. Всё идёт по порядку через хоста, поэтому двоим одно не достаётся.
//! - Корзины: поставить — как предмет. Улов гость добавляет разницей (`AddFish`), хост рассылает всё
//!   содержимое (`Fish`); своя ещё не учтённая разница при этом сохраняется. Забрать улов или пустую
//!   корзину гость просит (`TakeFish`), хост отдаёт одному.
//! - Новый гость получает от хоста `Reset` и весь список. В снимке мира (`save::guest_snapshot`)
//!   предметов и корзин нет. Пока мир гостя грузится, пришедшее копится.
//! - Пропал у себя сам (истёк срок, забрал Облучатель) — `Gone` остальным.
//!
//! Не синхронизируется: точная траектория (у каждого своя физика, сходятся по итоговому месту),
//! толчки чужим телом. Облучатель гостя забирает предмет у себя, не спрашивая хоста.

use super::transport::{Client, Server};
use super::wire::Msg;
use crate::drops::Dropped;
use crate::fishing::species::Species;
use crate::fishing::{Basket, SpawnBasket};
use crate::inventory::{DropItem, Gain, Item, Stack};
use crate::item_physics::ItemBody;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// Как часто искать изменения, с.
const EVERY: f64 = 0.1;
/// Сдвинулся дальше — новое место уходит в сеть, м.
const MOVED: f32 = 0.08;
/// Лежавший предмет поехал, а свои ноги ближе этого — значит, пнул сам, м.
const KICK_R: f32 = 1.6;
/// Повтор просьбы о том же предмете — не чаще, с.
const ASK_AGAIN: f32 = 1.0;
/// Пришедшее не появилось за это время — забыть, с.
const SPAWN_WAIT: f64 = 5.0;
/// Больше событий в одном сообщении не принимаем.
pub const MAX_EVENTS: usize = 5_000;

/// Улов в сети: id вида (`Species::info().id`) и сколько.
pub type Catch = Vec<(String, u32)>;

/// Событие предметов на земле и корзин. Стопка — строкой `save::stack_text`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum DropEv {
    /// Хост → новому гостю: забыть всё общее, дальше придёт весь список.
    Reset,
    /// Появился предмет: где, с какой скоростью, спокойный ли (брошен на Q).
    New { id: u64, stack: String, at: [f32; 3], vel: [f32; 3], calm: bool },
    /// Новое место (и скорость, если ещё летит).
    Move { id: u64, at: [f32; 3], vel: [f32; 3] },
    /// Хост → всем: в стопке осталось столько.
    Count { id: u64, n: u32 },
    /// Предмета больше нет.
    Gone(u64),
    /// Гость → хосту: хочу взять столько.
    Take { id: u64, n: u32 },
    /// Хост → одному гостю: тебе досталось.
    Got { id: u64, stack: String },
    /// Поставлена корзина (или она есть, в списке для нового гостя).
    Basket { id: u64, at: [f32; 3], yaw: f32, fish: Catch },
    /// Хост → всем: всё содержимое корзины.
    Fish { id: u64, fish: Catch },
    /// Гость → хосту: положил в корзину столько.
    AddFish { id: u64, fish: Catch },
    /// Гость → хосту: хочу забрать улов (`whole` — саму пустую корзину).
    TakeFish { id: u64, fish: Catch, whole: bool },
    /// Хост → одному гостю: тебе досталось из корзины (`basket` — сама корзина).
    GotFish { id: u64, fish: Catch, basket: bool },
    BasketGone(u64),
}

/// Сетевой номер лежащего предмета.
#[derive(Component, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct NetDrop(pub u64);

/// Сетевой номер корзины.
#[derive(Component, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct NetBasket(pub u64);

/// Поставить пришедший из сети предмет (`drops::spawn_drops`) сразу с номером.
#[derive(Message, Clone, Copy, Debug)]
pub struct NetSpawnDrop {
    pub drop: DropItem,
    pub id: u64,
}

/// Поставить пришедшую корзину (`fishing::restore_baskets`) сразу с номером.
#[derive(Message, Clone, Debug)]
pub struct NetSpawnBasket {
    pub basket: SpawnBasket,
    pub id: u64,
}

/// Улов у себя: вид и сколько.
type Fishes = Vec<(Species, u32)>;

/// Просьбы гостя: `drops::pickup` и `fishing::use_basket` не берут общее сами, а кладут сюда.
#[derive(Resource, Default)]
pub struct Ask {
    /// Гость в общем мире: брать только через хоста.
    pub remote: bool,
    drops: Vec<(u64, u32)>,
    fish: Vec<(u64, Fishes, bool)>,
    last: HashMap<u64, f32>,
}

impl Ask {
    /// Взять `n` из предмета `id` (повтор той же просьбы — не чаще `ASK_AGAIN`).
    pub fn take(&mut self, id: u64, n: u32, now: f32) {
        if n == 0 || self.last.get(&id).is_some_and(|t| now >= *t && now - t < ASK_AGAIN) {
            return;
        }
        if self.last.len() > 512 {
            self.last.clear();
        }
        self.last.insert(id, now);
        self.drops.push((id, n));
    }

    /// Забрать из корзины `want` (или саму пустую корзину — `whole`).
    pub fn fish(&mut self, id: u64, want: Vec<(Species, u32)>, whole: bool) {
        self.fish.push((id, want, whole));
    }
}

/// Что известно о предмете в сети.
#[derive(Clone)]
struct Known {
    stack: Stack,
    calm: bool,
    /// Последнее место, ушедшее в сеть или пришедшее из неё.
    at: Vec3,
    count: u32,
    /// Двигал сам: итоговое место шлю я.
    mine: bool,
    held: bool,
    /// Лежал спокойно при прошлой проверке.
    rest: bool,
    /// Сущность уже была (иначе ждём, пока поставится).
    seen: bool,
    since: f64,
    /// Место, пришедшее до того, как предмет поставился.
    fix: Option<(Vec3, Vec3)>,
}

#[derive(Clone)]
struct KnownBasket {
    at: Vec3,
    yaw: f32,
    fish: Vec<(Species, u32)>,
    seen: bool,
    since: f64,
}

/// Кому слать.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum To {
    All,
    One(u32),
    Except(u32),
}

pub type Posts = Vec<(To, Vec<DropEv>)>;

fn post(out: &mut Posts, to: To, ev: DropEv) {
    match out.last_mut() {
        Some((t, evs)) if *t == to => evs.push(ev),
        _ => out.push((to, vec![ev])),
    }
}

#[derive(Resource, Default)]
pub struct DropSync {
    ready: bool,
    host: bool,
    me: u32,
    counter: u32,
    next: f64,
    drops: HashMap<u64, Known>,
    baskets: HashMap<u64, KnownBasket>,
    /// Пришло, пока свой мир ещё не готов.
    pending: Vec<DropEv>,
    /// Хост: кому уже ушёл весь список.
    welcomed: HashSet<u32>,
    /// Для проверок: когда пошла синхронизация (у хоста — когда зашёл первый гость).
    started: Option<f64>,
    /// Для журнала: сколько досталось по просьбам и своим подбором (стопок, штук).
    got: (u32, u32),
}

impl DropSync {
    fn new_id(&mut self) -> u64 {
        self.counter += 1;
        ((self.me as u64) << 32) | self.counter as u64
    }
}

pub struct SyncDropsPlugin;

impl Plugin for SyncDropsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<DropSync>().init_resource::<Ask>().add_message::<NetSpawnDrop>().add_message::<NetSpawnBasket>();
    }
}

/// Сеть выключена или сменился мир: всё забыть.
pub fn reset(world: &mut World) {
    *world.resource_mut::<DropSync>() = DropSync::default();
    *world.resource_mut::<Ask>() = Ask::default();
}

// ---------- Крючки для `net` ----------

pub fn host_tick(world: &mut World, server: &Server, now: f64) {
    let out = step(world, now, true);
    send_host(server, out);
}

pub fn guest_tick(world: &mut World, client: &Client, now: f64) {
    for (_, evs) in step(world, now, false) {
        client.send(&Msg::Drops(evs));
    }
}

pub fn host_msg(world: &mut World, server: &Server, from: u32, evs: Vec<DropEv>, now: f64) {
    if evs.len() <= MAX_EVENTS {
        let out = from_guest(world, from, evs, now);
        send_host(server, out);
    }
}

pub fn guest_msg(world: &mut World, evs: Vec<DropEv>, now: f64) {
    if evs.len() <= MAX_EVENTS {
        from_host(world, evs, now);
    }
}

fn send_host(server: &Server, out: Posts) {
    for (to, evs) in out {
        let m = Msg::Drops(evs);
        match to {
            To::All => server.broadcast(&m, None),
            To::One(id) => server.send(id, &m),
            To::Except(id) => server.broadcast(&m, Some(id)),
        }
    }
}

// ---------- Своё: поиск изменений ----------

fn can_start(world: &World, host: bool) -> bool {
    matches!(*world.resource::<crate::menu::Screen>(), crate::menu::Screen::Playing | crate::menu::Screen::Pause)
        && (host || world.resource::<super::Peers>().me.is_some())
}

fn start(world: &mut World, host: bool, now: f64) {
    let me = if host { 0 } else { world.resource::<super::Peers>().me.unwrap_or(0) };
    let old: Vec<Entity> = world
        .query_filtered::<Entity, Or<(With<Dropped>, With<Basket>)>>()
        .iter(world)
        .collect();
    for e in old {
        if host {
            // Номера прошлой сессии не считаются: всё своё получит новые.
            world.entity_mut(e).remove::<(NetDrop, NetBasket)>();
        } else if let Ok(ent) = world.get_entity_mut(e) {
            // У гостя общее придёт от хоста списком.
            ent.despawn();
        }
    }
    let pending = {
        let mut s = world.resource_mut::<DropSync>();
        s.ready = true;
        s.host = host;
        s.me = me;
        if !host {
            s.started = Some(now);
        }
        std::mem::take(&mut s.pending)
    };
    *world.resource_mut::<Ask>() = Ask { remote: !host, ..default() };
    if !pending.is_empty() {
        from_host(world, pending, now);
    }
}

/// Свои изменения (и у хоста — список новым гостям). Ничего, если свой мир ещё не готов.
pub fn step(world: &mut World, now: f64, host: bool) -> Posts {
    let mut out = Posts::new();
    if !world.resource::<DropSync>().ready {
        if !can_start(world, host) {
            return out;
        }
        start(world, host, now);
    }
    if host {
        welcome(world, now, &mut out);
    } else {
        asks(world, &mut out);
    }
    {
        let mut s = world.resource_mut::<DropSync>();
        if now < s.next {
            return out;
        }
        s.next = now + EVERY;
    }
    scan_drops(world, now, &mut out);
    scan_baskets(world, now, &mut out);
    out
}

/// Хост: новым гостям — `Reset` и всё, что лежит.
fn welcome(world: &mut World, now: f64, out: &mut Posts) {
    let peers: Vec<u32> = world.resource::<super::Peers>().list.keys().copied().filter(|id| *id != 0).collect();
    let fresh: Vec<u32> = {
        let mut s = world.resource_mut::<DropSync>();
        s.welcomed.retain(|id| peers.contains(id));
        peers.into_iter().filter(|id| !s.welcomed.contains(id)).collect()
    };
    if fresh.is_empty() {
        return;
    }
    let here: HashMap<u64, Vec3> = world.query::<(&NetDrop, &Transform)>().iter(world).map(|(n, tf)| (n.0, tf.translation)).collect();
    let mut s = world.resource_mut::<DropSync>();
    s.started.get_or_insert(now);
    let mut list = vec![DropEv::Reset];
    let mut ids: Vec<&u64> = s.drops.keys().collect();
    ids.sort();
    for id in ids {
        let k = &s.drops[id];
        let at = here.get(id).copied().unwrap_or(k.at);
        let stack = Stack { count: k.count, ..k.stack };
        list.push(DropEv::New { id: *id, stack: crate::save::stack_text(&stack), at: at.to_array(), vel: [0.0; 3], calm: k.calm });
    }
    let mut ids: Vec<&u64> = s.baskets.keys().collect();
    ids.sort();
    for id in ids {
        let b = &s.baskets[id];
        list.push(DropEv::Basket { id: *id, at: b.at.to_array(), yaw: b.yaw, fish: catch_out(&b.fish) });
    }
    for id in fresh {
        s.welcomed.insert(id);
        out.push((To::One(id), list.clone()));
    }
}

/// Гость: просьбы из `Ask` — хосту.
fn asks(world: &mut World, out: &mut Posts) {
    let (drops, fish) = {
        let mut a = world.resource_mut::<Ask>();
        (std::mem::take(&mut a.drops), std::mem::take(&mut a.fish))
    };
    let s = world.resource::<DropSync>();
    for (id, n) in drops {
        if s.drops.contains_key(&id) {
            post(out, To::All, DropEv::Take { id, n });
        }
    }
    for (id, want, whole) in fish {
        if s.baskets.contains_key(&id) {
            post(out, To::All, DropEv::TakeFish { id, fish: catch_out(&want), whole });
        }
    }
}

fn feet(world: &mut World) -> Option<Vec3> {
    world.query_filtered::<&Transform, With<crate::player::Player>>().iter(world).next().map(|t| t.translation)
}

type DropRow = (Entity, Option<u64>, Stack, bool, Vec3, Vec3, bool, bool);

fn scan_drops(world: &mut World, now: f64, out: &mut Posts) {
    let feet = feet(world);
    let rows: Vec<DropRow> = world
        .query::<(Entity, &Dropped, &Transform, &ItemBody, Option<&NetDrop>)>()
        .iter(world)
        .map(|(e, d, tf, b, n)| {
            let settled = b.resting || (b.floating && b.vel.length() < 0.3);
            (e, n.map(|n| n.0), d.stack, d.calm, tf.translation, b.vel, b.held, settled)
        })
        .collect();
    let host = world.resource::<DropSync>().host;
    let mut present: HashSet<u64> = HashSet::new();
    let mut kill: Vec<Entity> = Vec::new();
    // Что поменять у самих предметов: количество (гость) и место, пришедшее до появления.
    let mut set_count: Vec<(Entity, u32)> = Vec::new();
    let mut fixes: Vec<(Entity, Vec3, Vec3)> = Vec::new();
    let mut tag: Vec<(Entity, u64)> = Vec::new();
    {
        let mut s = world.resource_mut::<DropSync>();
        for (e, id, stack, calm, pos, vel, held, settled) in rows {
            let Some(id) = id else {
                // Своё новое.
                let id = s.new_id();
                tag.push((e, id));
                present.insert(id);
                s.drops.insert(id, Known { stack, calm, at: pos, count: stack.count, mine: true, held, rest: settled, seen: true, since: now, fix: None });
                post(out, To::All, DropEv::New { id, stack: crate::save::stack_text(&stack), at: pos.to_array(), vel: vel.to_array(), calm });
                continue;
            };
            // Убранное или двойник (пришло дважды, пока ставилось).
            if !present.insert(id) {
                kill.push(e);
                continue;
            }
            let Some(k) = s.drops.get_mut(&id) else {
                kill.push(e);
                continue;
            };
            k.seen = true;
            if let Some((at, v)) = k.fix.take() {
                fixes.push((e, at, v));
                k.at = at;
                k.held = held;
                continue;
            }
            if stack.count != k.count {
                if host {
                    k.count = stack.count;
                    post(out, To::All, DropEv::Count { id, n: stack.count });
                } else {
                    set_count.push((e, k.count));
                }
            }
            let moved = pos.distance(k.at) > MOVED;
            if held {
                k.mine = true;
                if moved {
                    k.at = pos;
                    post(out, To::All, DropEv::Move { id, at: pos.to_array(), vel: [0.0; 3] });
                }
            } else if k.held {
                // Отпустил или бросил: место и скорость, дальше долетит у всех.
                k.at = pos;
                post(out, To::All, DropEv::Move { id, at: pos.to_array(), vel: vel.to_array() });
            } else if k.mine {
                if settled {
                    if moved {
                        k.at = pos;
                        post(out, To::All, DropEv::Move { id, at: pos.to_array(), vel: [0.0; 3] });
                    }
                    k.mine = false;
                }
            } else if k.rest && moved && !settled && feet.is_some_and(|f| f.distance(pos) < KICK_R) {
                k.mine = true;
            }
            k.held = held;
            k.rest = settled;
        }
        let gone: Vec<(u64, bool)> = s
            .drops
            .iter()
            .filter(|(id, k)| !present.contains(id) && (k.seen || now - k.since > SPAWN_WAIT))
            .map(|(id, k)| (*id, k.seen))
            .collect();
        for (id, seen) in gone {
            s.drops.remove(&id);
            if seen {
                post(out, To::All, DropEv::Gone(id));
            }
        }
    }
    for (e, id) in tag {
        world.entity_mut(e).insert(NetDrop(id));
    }
    for e in kill {
        if let Ok(ent) = world.get_entity_mut(e) {
            ent.despawn();
        }
    }
    for (e, n) in set_count {
        if let Some(mut d) = world.get_mut::<Dropped>(e) {
            d.stack.count = n;
        }
    }
    for (e, at, vel) in fixes {
        place(world, e, at, vel);
    }
}

fn scan_baskets(world: &mut World, now: f64, out: &mut Posts) {
    let rows: Vec<(Entity, Option<u64>, Fishes, Vec3, f32)> = world
        .query::<(Entity, &Basket, &Transform, Option<&NetBasket>)>()
        .iter(world)
        .map(|(e, b, tf, n)| (e, n.map(|n| n.0), b.fish.clone(), tf.translation, tf.rotation.to_euler(EulerRot::YXZ).0))
        .collect();
    let host = world.resource::<DropSync>().host;
    let mut present: HashSet<u64> = HashSet::new();
    let mut kill = Vec::new();
    let mut tag = Vec::new();
    {
        let mut s = world.resource_mut::<DropSync>();
        for (e, id, fish, at, yaw) in rows {
            let Some(id) = id else {
                let id = s.new_id();
                tag.push((e, id));
                present.insert(id);
                post(out, To::All, DropEv::Basket { id, at: at.to_array(), yaw, fish: catch_out(&fish) });
                s.baskets.insert(id, KnownBasket { at, yaw, fish, seen: true, since: now });
                continue;
            };
            if !present.insert(id) {
                kill.push(e);
                continue;
            }
            let Some(k) = s.baskets.get_mut(&id) else {
                kill.push(e);
                continue;
            };
            k.seen = true;
            k.at = at;
            if fish == k.fish {
                continue;
            }
            if host {
                post(out, To::All, DropEv::Fish { id, fish: catch_out(&fish) });
            } else {
                // Гость только добавляет (берёт через хоста): шлёт прибавку.
                let add = catch_diff(&fish, &k.fish);
                if !add.is_empty() {
                    post(out, To::All, DropEv::AddFish { id, fish: catch_out(&add) });
                }
            }
            k.fish = fish;
        }
        let gone: Vec<(u64, bool)> = s
            .baskets
            .iter()
            .filter(|(id, k)| !present.contains(id) && (k.seen || now - k.since > SPAWN_WAIT))
            .map(|(id, k)| (*id, k.seen))
            .collect();
        for (id, seen) in gone {
            s.baskets.remove(&id);
            if seen {
                post(out, To::All, DropEv::BasketGone(id));
            }
        }
    }
    for (e, id) in tag {
        world.entity_mut(e).insert(NetBasket(id));
    }
    for e in kill {
        if let Ok(ent) = world.get_entity_mut(e) {
            ent.despawn();
        }
    }
}

// ---------- Пришедшее ----------

/// Хост: события гостя `from`. Возвращает, что разослать.
pub fn from_guest(world: &mut World, from: u32, evs: Vec<DropEv>, now: f64) -> Posts {
    let mut out = Posts::new();
    if !world.resource::<DropSync>().ready {
        return out;
    }
    let own = |id: u64| id >> 32 == from as u64;
    for ev in evs {
        match ev {
            DropEv::New { id, ref stack, at, vel, calm } => {
                if own(id) && !world.resource::<DropSync>().drops.contains_key(&id) && vec_ok(at) && vec_ok(vel) && let Some(st) = stack_in(stack) {
                    spawn_drop(world, id, st, at, vel, calm, now);
                    post(&mut out, To::Except(from), ev);
                }
            }
            DropEv::Move { id, at, vel } => {
                if vec_ok(at) && vec_ok(vel) && move_drop(world, id, at, vel) {
                    post(&mut out, To::Except(from), ev);
                }
            }
            DropEv::Gone(id) => {
                if remove_drop(world, id) {
                    post(&mut out, To::Except(from), ev);
                }
            }
            DropEv::Take { id, n } => grant(world, from, id, n, &mut out),
            DropEv::Basket { id, at, yaw, ref fish } => {
                if own(id) && !world.resource::<DropSync>().baskets.contains_key(&id) && vec_ok(at) && yaw.is_finite() {
                    let fish = catch_in(fish);
                    spawn_basket(world, id, Vec3::from(at), yaw, fish, now);
                    post(&mut out, To::Except(from), ev);
                }
            }
            DropEv::AddFish { id, fish } => {
                // Своё изменение корзины хост разошлёт всем целиком при следующей проверке.
                if let Some(e) = basket_entity(world, id)
                    && let Some(mut b) = world.get_mut::<Basket>(e)
                {
                    for (sp, n) in catch_in(&fish) {
                        add_fish(&mut b.fish, sp, n);
                    }
                }
            }
            DropEv::TakeFish { id, fish, whole } => grant_fish(world, from, id, catch_in(&fish), whole, &mut out),
            // Остальное гость хосту не шлёт.
            _ => {}
        }
    }
    out
}

/// Гость: события хоста (пока свой мир грузится — отложить).
pub fn from_host(world: &mut World, evs: Vec<DropEv>, now: f64) {
    if !world.resource::<DropSync>().ready {
        world.resource_mut::<DropSync>().pending.extend(evs);
        return;
    }
    for ev in evs {
        match ev {
            DropEv::Reset => {
                let old: Vec<Entity> = world
                    .query_filtered::<Entity, Or<(With<NetDrop>, With<NetBasket>)>>()
                    .iter(world)
                    .collect();
                for e in old {
                    world.despawn(e);
                }
                let mut s = world.resource_mut::<DropSync>();
                s.drops.clear();
                s.baskets.clear();
            }
            DropEv::New { id, stack, at, vel, calm } => {
                if !world.resource::<DropSync>().drops.contains_key(&id) && vec_ok(at) && vec_ok(vel) && let Some(st) = stack_in(&stack) {
                    spawn_drop(world, id, st, at, vel, calm, now);
                }
            }
            DropEv::Move { id, at, vel } => {
                if vec_ok(at) && vec_ok(vel) {
                    move_drop(world, id, at, vel);
                }
            }
            DropEv::Count { id, n } => {
                if let Some(k) = world.resource_mut::<DropSync>().drops.get_mut(&id) {
                    k.count = n;
                }
                if let Some(e) = drop_entity(world, id)
                    && let Some(mut d) = world.get_mut::<Dropped>(e)
                {
                    d.stack.count = n;
                }
            }
            DropEv::Gone(id) => {
                remove_drop(world, id);
            }
            DropEv::Got { id, stack } => {
                if let Some(st) = stack_in(&stack) {
                    let at = drop_entity(world, id).and_then(|e| world.get::<Transform>(e).map(|t| t.translation));
                    let at = at.or_else(|| feet(world)).unwrap_or_default();
                    world.write_message(Gain { item: st.item, count: st.count, at, wear: st.wear, mods: Some(st.mods) });
                    let mut s = world.resource_mut::<DropSync>();
                    s.got.0 += 1;
                    s.got.1 += st.count;
                }
            }
            DropEv::Basket { id, at, yaw, fish } => {
                if !world.resource::<DropSync>().baskets.contains_key(&id) && vec_ok(at) && yaw.is_finite() {
                    spawn_basket(world, id, Vec3::from(at), yaw, catch_in(&fish), now);
                }
            }
            DropEv::Fish { id, fish } => set_fish(world, id, catch_in(&fish)),
            DropEv::BasketGone(id) => remove_basket(world, id),
            DropEv::GotFish { id, fish, basket } => {
                let at = basket_entity(world, id).and_then(|e| world.get::<Transform>(e).map(|t| t.translation + Vec3::Y * 0.3));
                let at = at.or_else(|| feet(world)).unwrap_or_default();
                if basket {
                    world.write_message(Gain { item: Item::FishBasket, count: 1, at, wear: 0, mods: None });
                    remove_basket(world, id);
                }
                for (sp, n) in catch_in(&fish) {
                    world.write_message(Gain { item: Item::Fish(sp), count: n, at, wear: 0, mods: None });
                    let mut s = world.resource_mut::<DropSync>();
                    s.got.0 += 1;
                    s.got.1 += n;
                }
            }
            DropEv::Take { .. } | DropEv::AddFish { .. } | DropEv::TakeFish { .. } => {}
        }
    }
}

/// Хост отдаёт гостю `from` сколько есть (не больше `n`): ему — `Got`, всем — остаток.
fn grant(world: &mut World, from: u32, id: u64, n: u32, out: &mut Posts) {
    let Some(e) = drop_entity(world, id) else {
        // Уже подобран (или ещё не поставился): пусть гость его уберёт.
        if !world.resource::<DropSync>().drops.contains_key(&id) {
            post(out, To::One(from), DropEv::Gone(id));
        }
        return;
    };
    let Some(mut d) = world.get_mut::<Dropped>(e) else {
        return;
    };
    let take = n.min(d.stack.count);
    if take == 0 {
        return;
    }
    let got = Stack { count: take, ..d.stack };
    d.stack.count -= take;
    let left = d.stack.count;
    post(out, To::One(from), DropEv::Got { id, stack: crate::save::stack_text(&got) });
    if left == 0 {
        world.despawn(e);
        world.resource_mut::<DropSync>().drops.remove(&id);
        post(out, To::All, DropEv::Gone(id));
    } else {
        if let Some(k) = world.resource_mut::<DropSync>().drops.get_mut(&id) {
            k.count = left;
        }
        post(out, To::All, DropEv::Count { id, n: left });
    }
}

/// Хост отдаёт гостю улов из корзины (или саму пустую корзину).
fn grant_fish(world: &mut World, from: u32, id: u64, want: Vec<(Species, u32)>, whole: bool, out: &mut Posts) {
    let Some(e) = basket_entity(world, id) else {
        if !world.resource::<DropSync>().baskets.contains_key(&id) {
            post(out, To::One(from), DropEv::BasketGone(id));
        }
        return;
    };
    let Some(mut b) = world.get_mut::<Basket>(e) else {
        return;
    };
    if whole {
        // Пока шла просьба, в корзину положили рыбу — не отдаём.
        if b.fish.is_empty() {
            world.despawn(e);
            world.resource_mut::<DropSync>().baskets.remove(&id);
            post(out, To::One(from), DropEv::GotFish { id, fish: Vec::new(), basket: true });
            post(out, To::All, DropEv::BasketGone(id));
        }
        return;
    }
    let mut got = Vec::new();
    for (sp, n) in want {
        if let Some(f) = b.fish.iter_mut().find(|f| f.0 == sp) {
            let t = n.min(f.1);
            f.1 -= t;
            if t > 0 {
                got.push((sp, t));
            }
        }
    }
    b.fish.retain(|f| f.1 > 0);
    if !got.is_empty() {
        post(out, To::One(from), DropEv::GotFish { id, fish: catch_out(&got), basket: false });
    }
}

fn drop_entity(world: &mut World, id: u64) -> Option<Entity> {
    world.query::<(Entity, &NetDrop)>().iter(world).find(|(_, n)| n.0 == id).map(|(e, _)| e)
}

fn basket_entity(world: &mut World, id: u64) -> Option<Entity> {
    world.query::<(Entity, &NetBasket)>().iter(world).find(|(_, n)| n.0 == id).map(|(e, _)| e)
}

fn spawn_drop(world: &mut World, id: u64, stack: Stack, at: [f32; 3], vel: [f32; 3], calm: bool, now: f64) {
    let (at, vel) = (Vec3::from(at), Vec3::from(vel));
    world.resource_mut::<DropSync>().drops.insert(id, Known { stack, calm, at, count: stack.count, mine: false, held: false, rest: false, seen: false, since: now, fix: None });
    world.write_message(NetSpawnDrop { drop: DropItem { stack, at: Some((at, vel)), calm }, id });
}

fn spawn_basket(world: &mut World, id: u64, at: Vec3, yaw: f32, fish: Vec<(Species, u32)>, now: f64) {
    world.resource_mut::<DropSync>().baskets.insert(id, KnownBasket { at, yaw, fish: fish.clone(), seen: false, since: now });
    world.write_message(NetSpawnBasket { basket: SpawnBasket { at, yaw, fish }, id });
}

/// Чужое место предмета. Свой в руке не трогаем. `false` — такого предмета нет.
fn move_drop(world: &mut World, id: u64, at: [f32; 3], vel: [f32; 3]) -> bool {
    let (at, vel) = (Vec3::from(at), Vec3::from(vel));
    let e = drop_entity(world, id);
    let held = e.and_then(|e| world.get::<ItemBody>(e)).is_some_and(|b| b.held);
    let mut s = world.resource_mut::<DropSync>();
    let Some(k) = s.drops.get_mut(&id) else {
        return false;
    };
    if held {
        return true;
    }
    k.at = at;
    k.mine = false;
    k.rest = false;
    match e {
        Some(e) => place(world, e, at, vel),
        None => k.fix = Some((at, vel)),
    }
    true
}

fn place(world: &mut World, e: Entity, at: Vec3, vel: Vec3) {
    if let Some(mut tf) = world.get_mut::<Transform>(e) {
        tf.translation = at;
    }
    if let Some(mut b) = world.get_mut::<ItemBody>(e) {
        b.vel = vel;
        b.resting = false;
    }
}

/// Убрать предмет у себя. `false` — его и не было.
fn remove_drop(world: &mut World, id: u64) -> bool {
    let known = world.resource_mut::<DropSync>().drops.remove(&id).is_some();
    let hit: Vec<Entity> = world.query::<(Entity, &NetDrop)>().iter(world).filter(|(_, n)| n.0 == id).map(|(e, _)| e).collect();
    let found = !hit.is_empty();
    for e in hit {
        world.despawn(e);
    }
    known || found
}

fn remove_basket(world: &mut World, id: u64) {
    world.resource_mut::<DropSync>().baskets.remove(&id);
    let hit: Vec<Entity> = world.query::<(Entity, &NetBasket)>().iter(world).filter(|(_, n)| n.0 == id).map(|(e, _)| e).collect();
    for e in hit {
        world.despawn(e);
    }
}

/// Гость: всё содержимое корзины от хоста плюс своя ещё не учтённая прибавка.
fn set_fish(world: &mut World, id: u64, remote: Vec<(Species, u32)>) {
    let e = basket_entity(world, id);
    let local = e.and_then(|e| world.get::<Basket>(e)).map(|b| b.fish.clone());
    let mut s = world.resource_mut::<DropSync>();
    let Some(k) = s.baskets.get_mut(&id) else {
        return;
    };
    let mut fish = remote.clone();
    if let Some(local) = &local {
        for (sp, n) in catch_diff(local, &k.fish) {
            add_fish(&mut fish, sp, n);
        }
    }
    k.fish = remote;
    if let Some(e) = e
        && let Some(mut b) = world.get_mut::<Basket>(e)
    {
        b.fish = fish;
    }
}

fn add_fish(fish: &mut Vec<(Species, u32)>, sp: Species, n: u32) {
    match fish.iter_mut().find(|f| f.0 == sp) {
        Some(f) => f.1 += n,
        None => fish.push((sp, n)),
    }
}

/// Сколько каждого вида в `now` больше, чем в `before`.
fn catch_diff(now: &[(Species, u32)], before: &[(Species, u32)]) -> Vec<(Species, u32)> {
    now.iter()
        .filter_map(|&(sp, n)| {
            let was = before.iter().find(|f| f.0 == sp).map_or(0, |f| f.1);
            (n > was).then_some((sp, n - was))
        })
        .collect()
}

fn catch_out(fish: &[(Species, u32)]) -> Catch {
    fish.iter().map(|(sp, n)| (sp.info().id.to_string(), *n)).collect()
}

/// Улов из сети: неизвестные виды и нули выбрасываются, повторы складываются.
fn catch_in(fish: &Catch) -> Vec<(Species, u32)> {
    let mut out = Vec::new();
    for (id, n) in fish.iter().take(Species::ALL.len()) {
        if let Some(sp) = Species::ALL.into_iter().find(|s| s.info().id == id)
            && *n > 0
        {
            add_fish(&mut out, sp, (*n).min(10_000));
        }
    }
    out
}

fn stack_in(text: &str) -> Option<Stack> {
    let words: Vec<&str> = text.split_whitespace().collect();
    crate::save::stack_from(&words)
}

fn vec_ok(v: [f32; 3]) -> bool {
    v.iter().all(|x| x.is_finite() && x.abs() < 100_000.0)
}

// ---------- Проверка без рук ----------

/// `DREAMORE_NET_DROPS=<сек>`: через столько секунд после начала (у хоста — после входа первого гостя)
/// хост бросает 5 кремней и ставит корзину с 2 рыбами, гость бросает 3 кремня. Ещё через 8 с хост
/// подбирает своим подбором предметы гостя, а гость просит у хоста всё (и улов из корзин).
/// Раз в 2 с — журнал `NET DROPS …`.
pub fn test_drops(world: &mut World, now: f64) {
    use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
    static STAGE: AtomicU32 = AtomicU32::new(0);
    static LOGGED: AtomicU64 = AtomicU64::new(0);
    let Some(after) = std::env::var("DREAMORE_NET_DROPS").ok().and_then(|s| s.parse::<f64>().ok()) else {
        return;
    };
    let (host, Some(t0)) = ({
        let s = world.resource::<DropSync>();
        (s.host, if s.ready { s.started } else { None })
    }) else {
        return;
    };
    let t = now - t0;
    let Some(me) = world.query_filtered::<&Transform, With<crate::player::Player>>().iter(world).next().copied() else {
        return;
    };
    let fwd = me.forward().as_vec3().with_y(0.0).normalize_or(Vec3::NEG_Z);
    if t > after && STAGE.load(Ordering::Relaxed) == 0 {
        STAGE.store(1, Ordering::Relaxed);
        let n = if host { 5 } else { 3 };
        world.write_message(DropItem { stack: Stack::new(Item::Flint, n), at: Some((me.translation + fwd * 2.5 + Vec3::Y, fwd * 1.5 + Vec3::Y)), calm: true });
        if host {
            let p = me.translation + fwd.cross(Vec3::Y) * 2.5;
            let ground = crate::world::terrain::surface_y(p.x, p.z);
            world.write_message(SpawnBasket { at: p.with_y(ground), yaw: 0.0, fish: vec![(Species::ALL[0], 2)] });
        }
        info!("NET DROPS бросил {n} кремня");
    }
    if t > after + 8.0 && STAGE.load(Ordering::Relaxed) == 1 {
        STAGE.store(2, Ordering::Relaxed);
        let drops: Vec<(Entity, u64, Stack, Vec3)> = world.query::<(Entity, &NetDrop, &Dropped, &Transform)>().iter(world).map(|(e, n, d, tf)| (e, n.0, d.stack, tf.translation)).collect();
        if host {
            // Как `drops::pickup`: в инвентарь и убрать.
            for (e, id, st, at) in drops.into_iter().filter(|d| d.1 >> 32 != 0) {
                world.write_message(Gain { item: st.item, count: st.count, at, wear: st.wear, mods: Some(st.mods) });
                world.despawn(e);
                let mut s = world.resource_mut::<DropSync>();
                s.got.0 += 1;
                s.got.1 += st.count;
                info!("NET DROPS хост подобрал {id:x} x{}", st.count);
            }
        } else {
            let baskets: Vec<(u64, Vec<(Species, u32)>)> = world.query::<(&NetBasket, &Basket)>().iter(world).map(|(n, b)| (n.0, b.fish.clone())).collect();
            let mut ask = world.resource_mut::<Ask>();
            for (_, id, st, _) in drops {
                ask.take(id, st.count, now as f32);
            }
            for (id, fish) in baskets {
                ask.fish(id, fish, false);
            }
            info!("NET DROPS гость просит всё");
        }
    }
    if t > after - 2.0 && now as u64 / 2 != LOGGED.load(Ordering::Relaxed) {
        LOGGED.store(now as u64 / 2, Ordering::Relaxed);
        let mut drops: Vec<String> = world
            .query::<(&NetDrop, &Dropped, &Transform)>()
            .iter(world)
            .map(|(n, d, tf)| format!("{:x} {}x{} at ({:.2} {:.2} {:.2})", n.0, d.stack.item.id(), d.stack.count, tf.translation.x, tf.translation.y, tf.translation.z))
            .collect();
        drops.sort();
        let baskets: Vec<String> = world.query::<(&NetBasket, &Basket)>().iter(world).map(|(n, b)| format!("{:x} fish {}", n.0, b.count())).collect();
        let untagged = world.query_filtered::<(), (With<Dropped>, Without<NetDrop>)>().iter(world).count();
        let s = world.resource::<DropSync>();
        info!("NET DROPS t={t:.0} drops {} [{}] baskets [{}] untagged {untagged} got {} stacks {} items", drops.len(), drops.join(" | "), baskets.join(" | "), s.got.0, s.got.1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::message::Messages;

    fn world(screen: crate::menu::Screen, me: u32, peers: &[u32]) -> World {
        let mut w = World::new();
        w.insert_resource(screen);
        w.init_resource::<DropSync>();
        w.init_resource::<Ask>();
        let mut p = super::super::Peers { me: Some(me), ..default() };
        for id in peers {
            p.list.insert(*id, default());
        }
        w.insert_resource(p);
        w.init_resource::<Messages<NetSpawnDrop>>();
        w.init_resource::<Messages<NetSpawnBasket>>();
        w.init_resource::<Messages<DropItem>>();
        w.init_resource::<Messages<SpawnBasket>>();
        w.init_resource::<Messages<Gain>>();
        w
    }

    fn host() -> World {
        world(crate::menu::Screen::Playing, 0, &[0])
    }

    fn guest(me: u32) -> World {
        world(crate::menu::Screen::Playing, me, &[0, me])
    }

    /// Гость `id` заходит: хост шлёт ему список, гость начинает.
    fn join(h: &mut World, id: u32, now: f64) -> World {
        h.resource_mut::<super::super::Peers>().list.insert(id, default());
        let mut g = guest(id);
        let out = step(h, now, true);
        deliver(out, &mut [(id, &mut g)], now);
        assert!(step(&mut g, now, false).is_empty());
        g
    }

    /// Что сделали бы `drops::spawn_drops` и `fishing::restore_baskets`.
    fn pump(w: &mut World) {
        let net: Vec<NetSpawnDrop> = w.resource_mut::<Messages<NetSpawnDrop>>().drain().collect();
        let own: Vec<DropItem> = w.resource_mut::<Messages<DropItem>>().drain().collect();
        for (m, id) in own.into_iter().map(|m| (m, None)).chain(net.into_iter().map(|n| (n.drop, Some(n.id)))) {
            let (at, vel) = m.at.unwrap();
            let e = w.spawn((Dropped::new(m.stack, m.calm), ItemBody::new(vel, 0.2, 0.2), Transform::from_translation(at))).id();
            if let Some(id) = id {
                w.entity_mut(e).insert(NetDrop(id));
            }
        }
        let net: Vec<NetSpawnBasket> = w.resource_mut::<Messages<NetSpawnBasket>>().drain().collect();
        let own: Vec<SpawnBasket> = w.resource_mut::<Messages<SpawnBasket>>().drain().collect();
        for (m, id) in own.into_iter().map(|m| (m, None)).chain(net.into_iter().map(|n| (n.basket, Some(n.id)))) {
            let e = w.spawn((Basket { fish: m.fish }, Transform::from_translation(m.at))).id();
            if let Some(id) = id {
                w.entity_mut(e).insert(NetBasket(id));
            }
        }
    }

    /// Разослать с хоста: `guests` — (номер, мир).
    fn deliver(out: Posts, guests: &mut [(u32, &mut World)], now: f64) {
        for (to, evs) in out {
            for (id, w) in guests.iter_mut() {
                let hit = match to {
                    To::All => true,
                    To::One(x) => x == *id,
                    To::Except(x) => x != *id,
                };
                if hit {
                    from_host(w, evs.clone(), now);
                    pump(w);
                }
            }
        }
    }

    /// Гость → хост, ответ хоста — всем гостям.
    fn up(from: u32, out: Posts, h: &mut World, guests: &mut [(u32, &mut World)], now: f64) {
        for (_, evs) in out {
            let back = from_guest(h, from, evs, now);
            pump(h);
            deliver(back, guests, now);
        }
    }

    fn drops(w: &mut World) -> Vec<(u64, u32, Vec3)> {
        let mut v: Vec<(u64, u32, Vec3)> = w.query::<(&NetDrop, &Dropped, &Transform)>().iter(w).map(|(n, d, tf)| (n.0, d.stack.count, tf.translation)).collect();
        v.sort_by_key(|d| d.0);
        v
    }

    fn gained(w: &mut World) -> u32 {
        w.resource_mut::<Messages<Gain>>().drain().map(|g| g.count).sum()
    }

    fn rest(w: &mut World) {
        for mut b in w.query::<&mut ItemBody>().iter_mut(w) {
            b.resting = true;
            b.vel = Vec3::ZERO;
        }
    }

    fn flint(n: u32, at: Vec3) -> DropItem {
        DropItem { stack: Stack::new(Item::Flint, n), at: Some((at, Vec3::Y)), calm: true }
    }

    /// Хост и гость 1 готовы, гость получил пустой список.
    fn pair() -> (World, World) {
        let mut h = host();
        assert!(step(&mut h, 0.0, true).is_empty());
        let g = join(&mut h, 1, 0.0);
        (h, g)
    }

    #[test]
    fn drop_appears_for_everyone_without_echo() {
        let (mut h, mut g) = pair();
        h.write_message(flint(5, Vec3::new(1.0, 2.0, 3.0)));
        pump(&mut h);
        let out = step(&mut h, 1.0, true);
        assert!(matches!(&out[..], [(To::All, evs)] if matches!(evs[..], [DropEv::New { id: 1, calm: true, .. }])), "{out:?}");
        deliver(out, &mut [(1, &mut g)], 1.0);
        assert_eq!(drops(&mut g), vec![(1, 5, Vec3::new(1.0, 2.0, 3.0))]);
        assert!(step(&mut g, 1.0, false).is_empty(), "пришедшее обратно не уходит");
        assert!(step(&mut h, 2.0, true).is_empty());
        // Гость выбросил своё: номер с его номером, хост ставит и шлёт остальным, но не ему.
        g.write_message(flint(3, Vec3::new(5.0, 2.0, 0.0)));
        pump(&mut g);
        let out = step(&mut g, 3.0, false);
        let mut g2 = join(&mut h, 2, 2.5);
        up(1, out, &mut h, &mut [(1, &mut g), (2, &mut g2)], 3.0);
        let ids: Vec<u64> = drops(&mut h).iter().map(|d| d.0).collect();
        assert_eq!(ids, vec![1, (1 << 32) | 1]);
        assert_eq!(drops(&mut g).len(), 2, "у гостя не задвоилось");
        assert_eq!(drops(&mut g2).len(), 2, "новый гость получил оба");
        assert!(step(&mut h, 4.0, true).is_empty(), "хост не шлёт пришедшее обратно");
        // Чужие номера гость присылать не может.
        let fake = vec![(To::All, vec![DropEv::New { id: 7, stack: "flint 1 0".into(), at: [0.0; 3], vel: [0.0; 3], calm: true }])];
        up(1, fake, &mut h, &mut [(1, &mut g)], 4.0);
        assert_eq!(drops(&mut h).len(), 2);
    }

    #[test]
    fn only_one_player_gets_a_drop() {
        let (mut h, mut g) = pair();
        let mut g2 = join(&mut h, 2, 0.1);
        h.write_message(flint(5, Vec3::ZERO));
        pump(&mut h);
        let out = step(&mut h, 1.0, true);
        deliver(out, &mut [(1, &mut g), (2, &mut g2)], 1.0);
        // Оба гостя хотят всё сразу: хост отдаёт первому, второму — «уже нет».
        g.resource_mut::<Ask>().take(1, 5, 1.0);
        g2.resource_mut::<Ask>().take(1, 5, 1.0);
        let a = step(&mut g, 1.05, false);
        let b = step(&mut g2, 1.05, false);
        up(1, a, &mut h, &mut [(1, &mut g), (2, &mut g2)], 1.1);
        up(2, b, &mut h, &mut [(1, &mut g), (2, &mut g2)], 1.1);
        assert_eq!(gained(&mut g), 5);
        assert_eq!(gained(&mut g2), 0);
        assert!(drops(&mut h).is_empty() && drops(&mut g).is_empty() && drops(&mut g2).is_empty());
        assert!(step(&mut h, 2.0, true).is_empty(), "убранное хостом уже разослано");
    }

    #[test]
    fn host_pickup_wins_over_late_request_and_partial_take_leaves_rest() {
        let (mut h, mut g) = pair();
        h.write_message(flint(5, Vec3::ZERO));
        h.write_message(flint(4, Vec3::X * 3.0));
        pump(&mut h);
        deliver(step(&mut h, 1.0, true), &mut [(1, &mut g)], 1.0);
        // Гость просит предмет 1, а хост в это время подбирает его сам.
        g.resource_mut::<Ask>().take(1, 5, 1.0);
        let ask = step(&mut g, 1.05, false);
        let e = drop_entity(&mut h, 1).unwrap();
        h.despawn(e);
        let out = step(&mut h, 1.2, true);
        assert!(matches!(&out[..], [(To::All, evs)] if evs[..] == [DropEv::Gone(1)]));
        up(1, ask, &mut h, &mut [(1, &mut g)], 1.25);
        deliver(out, &mut [(1, &mut g)], 1.3);
        assert_eq!(gained(&mut g), 0, "хост успел первым");
        assert_eq!(drops(&mut g).len(), 1);
        // Влезло только 3 из 4: остаток лежит у обоих.
        g.resource_mut::<Ask>().take(2, 3, 2.0);
        g.resource_mut::<Ask>().take(2, 3, 2.1);
        let ask = step(&mut g, 2.1, false);
        assert_eq!(ask.iter().map(|p| p.1.len()).sum::<usize>(), 1, "повтор просьбы не уходит");
        up(1, ask, &mut h, &mut [(1, &mut g)], 2.2);
        assert_eq!(gained(&mut g), 3);
        assert_eq!(drops(&mut h)[0].1, 1);
        assert_eq!(drops(&mut g)[0].1, 1);
        assert!(step(&mut h, 3.0, true).is_empty(), "остаток уже разослан");
    }

    #[test]
    fn settled_position_comes_from_the_one_who_threw() {
        let (mut h, mut g) = pair();
        g.write_message(flint(2, Vec3::new(0.0, 5.0, 0.0)));
        pump(&mut g);
        up(1, step(&mut g, 1.0, false), &mut h, &mut [(1, &mut g)], 1.0);
        // У каждого своя физика: легли в разных местах.
        for (w, x) in [(&mut h, 4.0), (&mut g, 3.0)] {
            for mut tf in w.query_filtered::<&mut Transform, With<Dropped>>().iter_mut(w) {
                tf.translation = Vec3::new(x, 0.5, 0.0);
            }
            rest(w);
        }
        assert!(step(&mut h, 2.0, true).is_empty(), "не своё — место не шлёт");
        let out = step(&mut g, 2.0, false);
        up(1, out, &mut h, &mut [(1, &mut g)], 2.0);
        assert_eq!(drops(&mut h)[0].2, Vec3::new(3.0, 0.5, 0.0), "хост поправлен по гостю");
        rest(&mut h);
        assert!(step(&mut h, 3.0, true).is_empty() && step(&mut g, 3.0, false).is_empty(), "дальше тихо");
    }

    #[test]
    fn guest_buffers_until_its_world_is_ready() {
        let mut h = host();
        h.resource_mut::<super::super::Peers>().list.insert(1, default());
        let mut g = world(crate::menu::Screen::Main, 1, &[0, 1]);
        h.write_message(flint(5, Vec3::ZERO));
        pump(&mut h);
        let out = step(&mut h, 0.0, true);
        deliver(out, &mut [(1, &mut g)], 0.0);
        assert!(drops(&mut g).is_empty(), "мир ещё грузится");
        // Из снимка ничего не должно остаться: у гостя всё общее от хоста.
        g.spawn((Dropped::new(Stack::new(Item::Flint, 9), true), ItemBody::new(Vec3::ZERO, 0.2, 0.2), Transform::default()));
        *g.resource_mut::<crate::menu::Screen>() = crate::menu::Screen::Playing;
        assert!(step(&mut g, 1.0, false).is_empty());
        pump(&mut g);
        assert!(step(&mut g, 1.5, false).is_empty());
        assert_eq!(drops(&mut g), vec![(1, 5, Vec3::ZERO)]);
        assert_eq!(g.query::<&Dropped>().iter(&g).count(), 1);
    }

    #[test]
    fn baskets_share_placement_catch_and_take() {
        let (mut h, mut g) = pair();
        let sp = Species::ALL[0];
        let sp2 = Species::ALL[1];
        h.write_message(SpawnBasket { at: Vec3::ONE, yaw: 0.5, fish: vec![(sp, 2)] });
        pump(&mut h);
        deliver(step(&mut h, 1.0, true), &mut [(1, &mut g)], 1.0);
        let gb = basket_entity(&mut g, 1).expect("у гостя корзина есть");
        assert!(step(&mut g, 1.0, false).is_empty());
        // Гость поймал рыбу в корзину, а хост в то же время — свою; от хоста пришло раньше.
        add_fish(&mut g.get_mut::<Basket>(gb).unwrap().fish, sp2, 1);
        let hb = basket_entity(&mut h, 1).unwrap();
        add_fish(&mut h.get_mut::<Basket>(hb).unwrap().fish, sp, 1);
        let from_h = step(&mut h, 2.0, true);
        deliver(from_h, &mut [(1, &mut g)], 2.0);
        assert_eq!(g.get::<Basket>(gb).unwrap().fish, vec![(sp, 3), (sp2, 1)], "своя прибавка не потерялась");
        let from_g = step(&mut g, 2.0, false);
        assert!(matches!(&from_g[..], [(_, evs)] if matches!(&evs[..], [DropEv::AddFish { .. }])), "{from_g:?}");
        up(1, from_g, &mut h, &mut [(1, &mut g)], 2.1);
        deliver(step(&mut h, 3.0, true), &mut [(1, &mut g)], 3.0);
        assert_eq!(h.get::<Basket>(hb).unwrap().fish, vec![(sp, 3), (sp2, 1)]);
        assert_eq!(g.get::<Basket>(gb).unwrap().fish, vec![(sp, 3), (sp2, 1)]);
        assert!(step(&mut g, 4.0, false).is_empty(), "эхо");
        // Гость забирает улов, потом пустую корзину.
        g.resource_mut::<Ask>().fish(1, vec![(sp, 3), (sp2, 1)], false);
        up(1, step(&mut g, 5.0, false), &mut h, &mut [(1, &mut g)], 5.0);
        assert_eq!(gained(&mut g), 4);
        deliver(step(&mut h, 6.0, true), &mut [(1, &mut g)], 6.0);
        assert!(g.get::<Basket>(gb).unwrap().fish.is_empty());
        g.resource_mut::<Ask>().fish(1, Vec::new(), true);
        up(1, step(&mut g, 7.0, false), &mut h, &mut [(1, &mut g)], 7.0);
        assert_eq!(gained(&mut g), 1, "сама корзина");
        assert!(basket_entity(&mut h, 1).is_none() && basket_entity(&mut g, 1).is_none());
        assert!(step(&mut h, 8.0, true).is_empty());
    }

    #[test]
    fn drops_message_round_trips() {
        let m = Msg::Drops(vec![
            DropEv::Reset,
            DropEv::New { id: u64::MAX, stack: "flint 3 0".into(), at: [1.0, 2.0, 3.0], vel: [0.0, 1.5, 0.0], calm: true },
            DropEv::Take { id: 1 << 32, n: 4 },
            DropEv::Fish { id: 2, fish: vec![("cod".into(), 2)] },
            DropEv::GotFish { id: 2, fish: Vec::new(), basket: true },
        ]);
        let mut buf = Vec::new();
        super::super::wire::write_msg(&mut buf, &m).unwrap();
        assert_eq!(super::super::wire::read_msg(&mut &buf[..]).unwrap(), m);
        assert_eq!(stack_in("flint 3 0"), Some(Stack::new(Item::Flint, 3)));
        assert_eq!(stack_in("nonsense 1"), None);
        assert!(catch_in(&vec![("nope".into(), 3), (Species::ALL[0].info().id.into(), 0)]).is_empty());
    }
}
