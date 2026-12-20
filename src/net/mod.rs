//! Мультиплеер (Prerelease Part 4, docs/archive/PRERELEASE_PART4_EN.md).
//!
//! Устройство:
//! - `wire` — сообщения и кадры (RON), `transport` — TCP на потоках std (Bevy 0.20.1 слишком свежий для
//!   готовых сетевых библиотек, а одного TCP-порта хватает и для локальной сети, и для туннеля playit).
//! - Хост главный: мир есть только у него. Гость при входе получает зерно и текст сохранения без личного
//!   хоста (`save::guest_snapshot`), кладёт его в папку `save::NET_ID` и грузит обычной командой `Load`.
//!   Личное гостя (инвентарь, здоровье, карта) остаётся у гостя и на хост не уходит.
//! - Каждый шлёт своё положение 20 раз в секунду; хост пересылает всем. `Peers` хранит игроков
//!   (у хоста номер 0) с буфером положений: показ идёт на `DELAY` позади, между двумя точками.
//! - Задержка: хост раз в секунду пингует каждого, гость — хоста; хост рассылает таблицу задержек.
//! - Хост шлёт время суток раз в 5 с. Чат: `SayChat` → в сеть, `NetChat` ← из сети (по порядку хоста).
//! - Сеть привязана к миру: хост сменил мир или вышел в меню — сервер закрыт; гость вышел из копии
//!   мира — соединение закрыто. Хост пропал — гость возвращается в меню с причиной.
//! - Общий мир (`world_sync`): раскопки, рубка, разбитые камни и шахта — разницей раз в 0,1 с через хоста.
//!   Пока НЕ синхронизируется: постройки, сундуки, предметы на земле, животные, лифт и крепи.
//! - Тело: в `Pose` кроме положения и взгляда — присед и режим (земля, воздух, вода); остальную позу
//!   каждый собирает сам (`body`, `avatar`).
//! - Что делает игрок (`visible`): в `Pose` предмет в руке, пауза и счётчик ударов; у получателя —
//!   предмет в руке фигуры, взмах, шаги и значок паузы над головой.
//!
//! - Команды с правами (`ops`): гость только просит хоста (`Msg::Cmd`), хост проверяет оператора и
//!   раздаёт выполнение (`Msg::Exec`). Операторы и `/console` хранятся в описании мира (`save::Meta`).
//!
//! Команды: `/lan [порт|stop]`, `/join <адрес>`, `/leave`, `/net`. Переменные: `DREAMORE_NICK`,
//! `DREAMORE_PORT`, `DREAMORE_JOIN=<адрес>` (подключиться сразу из меню). Для проверок:
//! `DREAMORE_HOST=1` (открыть для сети, как только откроется свой мир), `DREAMORE_NET_EXIT=<сек>`
//! (раз в 2 с писать в журнал игроков и их положения, через столько секунд выйти).
//!
//! Для меню: `discovery` — поиск миров в локальной сети (UDP-объявления хоста, `LanWorlds`),
//! `playit` — агент playit.gg, адрес туннеля и честная проверка туннеля (`Msg::Probe`).

pub mod avatar;
pub mod avatar_mesh;
pub mod body;
pub mod deaths;
pub mod face;
pub mod discovery;
pub mod look;
pub mod playerlist;
pub mod playit;
pub mod push;
pub mod rebuild;
pub mod pvp;
pub mod nameplate;
pub mod ops;
pub mod srv;
pub mod sync_drops;
pub mod skin_editor;
pub mod sync_critters;
pub mod transport;
pub mod visible;
pub mod wire;
pub mod world_sync;

use crate::chat::{ChatCommand, ChatState};
use crate::player::Player;
use crate::save::{self, NET_ID, Slot};
use bevy::ecs::message::Messages;
use bevy::prelude::*;
use std::collections::{BTreeMap, HashMap, VecDeque};
use transport::{Client, Event, Server};
use wire::{Msg, PeerInfo, Pose};

/// Сколько игроков, кроме хоста.
pub const MAX_GUESTS: usize = 7;
/// Положение — столько раз в секунду.
const POSE_HZ: f64 = 20.0;
const PING_EVERY: f64 = 1.0;
const PINGS_EVERY: f64 = 2.0;
const TIME_EVERY: f64 = 5.0;
/// Тишина дольше — соединение считается мёртвым.
const SILENCE: f64 = 15.0;
/// Соединение с тем же ником, что и новый вход, молчит дольше — это прежний заход того же игрока.
/// Пинг идёт раз в секунду, а загрузка мира у гостя может подвесить его на 2–3 с: меньше 5 с
/// выкинуло бы живого игрока с тем же ником (у двух ПК часто одно имя Windows).
const STALE: f64 = 5.0;
/// Сколько ждать `Hello` от нового соединения и `Welcome` от хоста.
const HELLO_WAIT: f64 = 10.0;
const WELCOME_WAIT: f64 = 60.0;
/// Показ чужих игроков отстаёт на столько секунд: между пакетами есть две точки для плавности.
pub const DELAY: f64 = 0.12;

pub struct NetPlugin;

impl Plugin for NetPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Net>()
            .insert_resource(look::MySkin(look::load_skin()))
            .insert_resource(look::MyFace(look::load_face()))
            .add_plugins(face::FacePlugin)
            .init_resource::<world_sync::Synced>()
            .init_resource::<Peers>()
            .add_message::<NetChat>()
            .add_message::<SayChat>()
            .add_message::<ops::AskCommand>()
            .add_message::<pvp::PlayerHit>()
            .add_systems(Startup, join_from_env)
            .add_systems(Update, (commands, tick.after(crate::camp::underground::OreSpawn).after(crate::world::stream::stream_chunks), show_chat).chain())
            .add_systems(Update, ops::chat_players)
            .add_plugins((avatar::AvatarPlugin, playerlist::PlayerListPlugin, discovery::DiscoveryPlugin, playit::PlayitPlugin, visible::VisiblePlugin))
            .add_plugins((sync_drops::SyncDropsPlugin, push::PushPlugin, nameplate::NameplatePlugin, pvp::PvpPlugin, deaths::DeathsPlugin))
            .add_plugins(skin_editor::SkinEditorPlugin);
    }
}

/// Ник этого игрока: `DREAMORE_NICK`, иначе файл `nickname.txt` в папке данных, иначе имя
/// учётной записи Windows, и только потом «Игрок». Раньше без файла все были «Игрок», «Игрок 2»…
/// и в списке по TAB нельзя было понять, кто есть кто.
pub fn my_nick() -> String {
    let filled = |v: String| (!v.trim().is_empty()).then_some(v);
    let raw = std::env::var("DREAMORE_NICK")
        .ok()
        .and_then(filled)
        .or_else(|| std::fs::read_to_string(save::root().join("nickname.txt")).ok().and_then(filled))
        .or_else(|| std::env::var("USERNAME").ok().and_then(filled))
        .unwrap_or_default();
    wire::clean_nick(&raw)
}

/// Порт для хоста: `DREAMORE_PORT` или `wire::DEFAULT_PORT`.
pub fn host_port() -> u16 {
    std::env::var("DREAMORE_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(wire::DEFAULT_PORT)
}

/// Что сейчас с сетью — для меню и списка игроков.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum Status {
    #[default]
    Off,
    /// Хост: мир открыт на порту.
    Hosting { port: u16 },
    /// Гость: идёт подключение (до получения мира).
    Joining { addr: String },
    /// Гость: в мире хоста.
    Guest { addr: String },
    /// Последняя ошибка или причина отключения (для меню), сеть выключена.
    Failed(String),
}

struct HostSide {
    server: Server,
    /// Мир, который открыт для сети.
    world_id: String,
    /// Соединения без `Hello`: когда открылись.
    fresh: HashMap<u32, f64>,
    /// Когда от игрока было последнее сообщение.
    heard: HashMap<u32, f64>,
}

struct GuestSide {
    client: Client,
    addr: String,
    since: f64,
    heard: f64,
    welcomed: bool,
    /// Копия мира хоста уже была открыта: выход из неё = отключение.
    entered: bool,
}

enum Link {
    Off,
    Host(HostSide),
    Guest(GuestSide),
}

#[derive(Resource)]
pub struct Net {
    link: Link,
    pub status: Status,
    /// Таймеры (по реальному времени).
    next_pose: f64,
    next_ping: f64,
    next_pings: f64,
    next_time: f64,
    /// Свой режим «в воздухе» с запаздыванием выхода (`my_pose`).
    air: bool,
}

impl Default for Net {
    fn default() -> Self {
        Self { link: Link::Off, status: Status::Off, next_pose: 0.0, next_ping: 0.0, next_pings: 0.0, next_time: 0.0, air: false }
    }
}

impl Net {
    /// Играем в чужом мире: правду о мире знает хост.
    pub fn is_guest(&self) -> bool {
        matches!(self.link, Link::Guest(_))
    }

    pub fn active(&self) -> bool {
        !matches!(self.link, Link::Off)
    }
}

/// Другой игрок (или сам игрок — `Peers::me`).
#[derive(Clone, Debug, Default)]
pub struct Peer {
    pub nick: String,
    /// Свой скин (`look::Skin`), `None` — вид по нику.
    pub skin: Option<look::Skin>,
    /// Выбранное лицо (`face`).
    pub face: u8,
    /// Задержка до хоста, мс. `None` — ещё не измерена.
    pub ping_ms: Option<u32>,
    /// Пришедшие положения: (момент снятия по своим часам, положение).
    track: VecDeque<(f64, Pose)>,
    /// Часы отправителя → свои: сдвиг, разброс прихода и задержка показа (`Clock`).
    clock: Option<Clock>,
}

/// Перевод часов отправителя в свои. Сдвиг — самый быстрый приход (меньше всего ждал в сети),
/// медленно отпускается вверх, если путь стал длиннее. Разброс прихода решает, насколько показ
/// отстаёт: в LAN около `DELAY`, через туннель с рывками — больше, чтобы буфер не пустел.
#[derive(Clone, Copy, Debug)]
struct Clock {
    offset: f64,
    jitter: f64,
    delay: f64,
}

/// Пределы задержки показа и сколько можно продолжать движение, когда положения перестали приходить.
const DELAY_MAX: f64 = 0.4;
const AHEAD_MAX: f64 = 0.15;

impl Clock {
    /// Учесть приход снимка, снятого в `sent` (часы отправителя), в момент `now`.
    fn hear(&mut self, sent: f64, now: f64) {
        let o = now - sent;
        if o < self.offset {
            // Пришло быстрее прежнего: сдвиг вниз почти сразу (но не рывком из-за одного пакета).
            self.offset += (o - self.offset) * 0.5;
        } else {
            self.offset += (o - self.offset) * 0.002;
        }
        let late = (o - self.offset).max(0.0);
        self.jitter += (late - self.jitter) * 0.05;
        let want = (DELAY + 2.0 * self.jitter).min(DELAY_MAX);
        self.delay += (want - self.delay) * 0.05;
    }
}

impl Peer {
    /// Вид фигуры: по нику, цвета — из скина, если он есть.
    pub fn look(&self) -> look::Look {
        look::look_for(&self.nick).with_skin(self.skin)
    }

    fn push(&mut self, now: f64, pose: Pose) {
        let at = if pose.t > 0.0 {
            let c = self.clock.get_or_insert(Clock { offset: now - pose.t, jitter: 0.0, delay: DELAY });
            c.hear(pose.t, now);
            pose.t + c.offset
        } else {
            now
        };
        // Повтор или старый снимок, пришедший позже нового, — не назад во времени.
        if self.track.back().is_some_and(|(last, _)| at <= *last) {
            return;
        }
        self.track.push_back((at, pose));
        while self.track.len() > 32 {
            self.track.pop_front();
        }
    }

    fn delay(&self) -> f64 {
        self.clock.map_or(DELAY, |c| c.delay)
    }

    /// Положение для показа в момент `now` (реальное время): на задержку назад, между двумя точками.
    /// Новых точек нет (рывок сети) — движение чуть продолжается по последней скорости, не замирает.
    pub fn pose(&self, now: f64) -> Option<Pose> {
        sample_ahead(&self.track, now - self.delay())
    }

    /// Скорость (м/с) в момент показа — по отрезку между снимками, без дрожания кадров.
    pub fn velocity(&self, now: f64) -> Option<[f32; 3]> {
        velocity(&self.track, now - self.delay())
    }
}

/// Скорость на отрезке, где лежит `t` (после последней точки — последнего отрезка).
pub fn velocity(track: &VecDeque<(f64, Pose)>, t: f64) -> Option<[f32; 3]> {
    if track.len() < 2 {
        return None;
    }
    let i = track.iter().position(|(ti, _)| *ti > t).unwrap_or(track.len() - 1).max(1);
    let ((ta, a), (tb, b)) = (track[i - 1], track[i]);
    let dt = (tb - ta) as f32;
    // Большая дыра или телепорт — скорость не по ним.
    if dt <= 1e-3 || dt > 0.5 {
        return Some([0.0; 3]);
    }
    let v = [(b.pos[0] - a.pos[0]) / dt, (b.pos[1] - a.pos[1]) / dt, (b.pos[2] - a.pos[2]) / dt];
    Some(if v.iter().any(|x| x.abs() > 60.0) { [0.0; 3] } else { v })
}

/// Как `sample`, но за последней точкой — ещё до `AHEAD_MAX` с по последней скорости.
pub fn sample_ahead(track: &VecDeque<(f64, Pose)>, t: f64) -> Option<Pose> {
    let mut p = sample(track, t)?;
    let last = track.back()?.0;
    if t > last
        && let Some(v) = velocity(track, last)
    {
        let ahead = (t - last).min(AHEAD_MAX) as f32;
        for (x, vx) in p.pos.iter_mut().zip(v) {
            *x += vx * ahead;
        }
    }
    Some(p)
}

/// Плавное положение по буферу: между соседними точками — линейно (поворот — по короткой дуге),
/// до первой — первая, после последней — последняя (без угадывания вперёд).
pub fn sample(track: &VecDeque<(f64, Pose)>, t: f64) -> Option<Pose> {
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
    Some(Pose {
        pos: [lerp(a.pos[0], b.pos[0]), lerp(a.pos[1], b.pos[1]), lerp(a.pos[2], b.pos[2])],
        yaw: a.yaw + turn * k,
        pitch: lerp(a.pitch, b.pitch),
        crouch: lerp(a.crouch, b.crouch),
        // Режим, предмет, пауза и счётчик взмахов не смешиваются: берутся у ближней точки.
        ..if k < 0.5 { a } else { b }
    })
}

/// Все игроки в сети, включая себя. Пусто, когда сеть выключена.
#[derive(Resource, Default)]
pub struct Peers {
    /// Свой номер (у хоста 0).
    pub me: Option<u32>,
    pub list: BTreeMap<u32, Peer>,
}

impl Peers {
    /// Другие игроки (без себя).
    pub fn others(&self) -> impl Iterator<Item = (u32, &Peer)> {
        self.list.iter().filter(move |(id, _)| Some(**id) != self.me).map(|(id, p)| (*id, p))
    }

    pub fn nick(&self, id: u32) -> Option<&str> {
        self.list.get(&id).map(|p| p.nick.as_str())
    }
}

/// Сообщение чата из сети (и своё, когда хост разослал его всем).
#[derive(Message, Clone, Debug)]
pub struct NetChat {
    /// Номер отправителя (для цвета ника в чате этапа 3).
    #[allow(dead_code)]
    pub id: u32,
    pub nick: String,
    pub text: String,
}

/// Отправить сообщение в чат сети. Без сети не делает ничего.
#[derive(Message, Clone, Debug)]
pub struct SayChat(pub String);

// ---------- Команды ----------

/// Что попросили сделать с сетью (из команд и меню).
/// Меню и команды кладут сюда просьбы, `tick` выполняет их в том же кадре.
#[derive(Resource, Default)]
pub struct Request(pub Vec<Req>);

pub enum Req {
    Host(u16),
    Stop,
    Join(String),
    Leave,
}

fn join_from_env(mut commands: Commands) {
    let mut req = Request::default();
    if let Ok(addr) = std::env::var("DREAMORE_JOIN") {
        req.0.push(Req::Join(addr));
    }
    commands.insert_resource(req);
}

fn commands(mut cmds: MessageReader<ChatCommand>, mut chat: ResMut<ChatState>, mut req: ResMut<Request>, net: Res<Net>, peers: Res<Peers>, time: Res<Time>) {
    let now = time.elapsed_secs();
    for c in cmds.read() {
        let parts: Vec<&str> = c.0.split_whitespace().collect();
        match parts.as_slice() {
            ["lan", "stop"] => req.0.push(Req::Stop),
            ["lan"] => req.0.push(Req::Host(host_port())),
            ["lan", p] => match p.parse::<u16>() {
                Ok(p) if p > 0 => req.0.push(Req::Host(p)),
                _ => chat.reply("Порт — число от 1 до 65535", now),
            },
            ["join", addr] => req.0.push(Req::Join(addr.to_string())),
            ["join", ..] => chat.reply("/join <адрес>, например /join 192.168.1.5", now),
            ["leave"] => req.0.push(Req::Leave),
            ["net"] => {
                chat.reply(status_text(&net.status), now);
                for (id, p) in &peers.list {
                    let ping = p.ping_ms.map_or("?".into(), |ms| ms.to_string());
                    let me = if Some(*id) == peers.me { " (ты)" } else { "" };
                    chat.reply(format!("  #{id} {}{me} — {ping} мс", p.nick), now);
                }
            }
            _ => {}
        }
    }
}

/// Состояние сети словами.
pub fn status_text(s: &Status) -> String {
    match s {
        Status::Off => "Сеть выключена".into(),
        Status::Hosting { port } => {
            let ips = lan_addresses();
            let list = if ips.is_empty() { "адрес не найден".into() } else { ips.iter().map(|ip| format!("{ip}:{port}")).collect::<Vec<_>>().join(", ") };
            format!("Мир открыт для сети: {list}")
        }
        Status::Joining { addr } => format!("Подключение к {addr}…"),
        Status::Guest { addr } => format!("В мире {addr}"),
        Status::Failed(why) => why.clone(),
    }
}

/// Адреса этого компьютера в локальной сети (для показа хосту).
/// Без запросов наружу: UDP-сокет «соединяется» с частным адресом, пакетов не шлёт.
pub fn lan_addresses() -> Vec<std::net::IpAddr> {
    let probe = |target: &str| {
        let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
        s.connect(target).ok()?;
        let ip = s.local_addr().ok()?.ip();
        (!ip.is_unspecified() && !ip.is_loopback()).then_some(ip)
    };
    let mut out: Vec<_> = ["192.168.0.1:9", "10.0.0.1:9", "172.16.0.1:9"].into_iter().filter_map(probe).collect();
    out.dedup();
    out
}

/// Сообщения сети — строкой «ник: текст» в обычный чат.
fn show_chat(mut msgs: MessageReader<NetChat>, mut chat: ResMut<ChatState>, time: Res<Time>) {
    for m in msgs.read() {
        chat.reply(format!("{}: {}", m.nick, m.text), time.elapsed_secs());
    }
}

// ---------- Главный цикл ----------

fn real_now(world: &World) -> f64 {
    world.resource::<Time<Real>>().elapsed_secs_f64()
}

fn say(world: &mut World, text: impl Into<String>) {
    let now = world.resource::<Time>().elapsed_secs();
    world.resource_mut::<ChatState>().reply(text, now);
}

/// Строка чата своим цветом (вход, выход).
fn say_tint(world: &mut World, text: impl Into<String>, color: Color) {
    let now = world.resource::<Time>().elapsed_secs();
    world.resource_mut::<ChatState>().tinted(text, now, color);
}

fn notice(world: &mut World, text: impl Into<String>) {
    world.resource_mut::<crate::inventory::Notice>().0 = Some(text.into());
}

fn current_world(world: &World) -> Option<String> {
    world.resource::<Slot>().0.as_ref().map(|m| m.id.clone())
}

fn my_pose(world: &mut World, now: f64) -> Option<Pose> {
    let crouch = world.resource::<crate::rules::Crouch>().k;
    let fly = world.resource::<crate::rules::Fly>().0;
    let mut q = world.query::<(&Player, &Transform)>();
    let (p, tf) = q.iter(world).next()?;
    let t = tf.translation;
    // Мелкие ступеньки (на миг без земли, почти без вертикальной скорости) прыжком не считаются.
    // Прыжок уже начался — «в воздухе» до касания земли: на вершине прыжка скорость почти 0, и раньше
    // фигура на миг «приземлялась» в воздухе.
    let (swimming, on_ground, vy, yaw, pitch) = (p.swimming, p.on_ground, p.velocity.y, p.yaw, p.pitch);
    let mut net = world.resource_mut::<Net>();
    net.air = !swimming && !on_ground && (net.air || vy.abs() > 1.5);
    let mode = if swimming {
        wire::Mode::Swim
    } else if fly || net.air {
        wire::Mode::Air
    } else {
        wire::Mode::Ground
    };
    let mut pose = Pose { pos: [t.x, t.y, t.z], yaw, pitch, crouch: crouch.clamp(0.0, 1.0), mode, t: now, fly: fly && !swimming, ..default() };
    visible::fill(world, &mut pose);
    Some(pose)
}

/// Всё сетевое за кадр: просьбы, входящие сообщения, отправка по таймерам. Нужен весь мир
/// (снимок для гостя, загрузка мира хоста), поэтому система исключительная.
fn tick(world: &mut World) {
    test_hooks(world);
    let reqs = std::mem::take(&mut world.resource_mut::<Request>().0);
    for r in reqs {
        handle_request(world, r);
    }
    let link = std::mem::replace(&mut world.resource_mut::<Net>().link, Link::Off);
    let link = match link {
        Link::Off => {
            ops::offline_tick(world);
            Link::Off
        }
        Link::Host(h) => host_tick(world, h),
        Link::Guest(g) => guest_tick(world, g),
    };
    world.resource_mut::<Net>().link = link;
    // Чат без сети никуда не уходит.
    if !world.resource::<Net>().active() {
        world.resource_mut::<Messages<SayChat>>().clear();
    }
}

/// Снимки без второго окна: `DREAMORE_NET_DUMMIES="ник,ник,…"` ставит фигуры этих игроков перед
/// камерой (каждая ходит по своему кругу) и даёт им разные задержки для полосок TAB.
/// Работает только без настоящей сети.
fn dummies(world: &mut World, now: f64) {
    if !crate::DEV {
        return;
    }
    let Ok(list) = std::env::var("DREAMORE_NET_DUMMIES") else {
        return;
    };
    if world.resource::<Net>().active() || *world.resource::<crate::menu::Screen>() != crate::menu::Screen::Playing {
        return;
    }
    let Some(me) = my_pose(world, 0.0) else {
        return;
    };
    let mut peers = world.resource_mut::<Peers>();
    if peers.list.is_empty() {
        peers.me = Some(0);
        peers.list.insert(0, Peer { nick: my_nick(), ping_ms: Some(0), ..default() });
        let pings = [Some(35), Some(170), Some(420), None];
        for (i, nick) in list.split(',').map(wire::clean_nick).enumerate() {
            let id = i as u32 + 1;
            // `DREAMORE_NET_DUMMY_SKIN="оттенок,яркость,оттенок2"` — всем один скин (снимки двух цветов).
            let skin = std::env::var("DREAMORE_NET_DUMMY_SKIN").ok().and_then(|v| skin_editor::parse_skin(&v));
            // Лица по очереди, `DREAMORE_NET_DUMMY_FACE=<n>` — всем одно.
            let face = std::env::var("DREAMORE_NET_DUMMY_FACE").ok().and_then(|v| v.parse().ok()).unwrap_or(i as u8 + 1);
            peers.list.insert(id, Peer { nick, skin, face: face::clamp(face), ping_ms: pings[i % pings.len()], ..default() });
        }
    }
    // Центр кругов — 3,5 м перед игроком (`DREAMORE_NET_DUMMIES_AT` — другое расстояние), каждый кадр:
    // в снимке поза ставится не сразу.
    let at = std::env::var("DREAMORE_NET_DUMMIES_AT").ok().and_then(|v| v.parse().ok()).unwrap_or(3.5);
    let centre = Vec3::from(me.pos) + Vec3::new(-me.yaw.sin(), 0.0, -me.yaw.cos()) * at;
    let count = peers.list.len().saturating_sub(1).max(1) as f32;
    for (id, p) in peers.list.iter_mut().filter(|(id, _)| **id != 0) {
        // Кто-то стоит на месте лицом к камере, остальные ходят.
        let k = (*id - 1) as f32;
        let x = (k - (count - 1.0) * 0.5) * 1.8;
        let t = now as f32 * 0.6 + k;
        // `DREAMORE_NET_DUMMY_TURN` (градусы) — повернуть стоящих, например боком к камере.
        let turn: f32 = std::env::var("DREAMORE_NET_DUMMY_TURN").ok().and_then(|v| v.parse().ok()).unwrap_or(0.0);
        let face = me.yaw + std::f32::consts::PI + turn.to_radians();
        // По номеру: 1 — смотрит вверх-вниз и по сторонам, 2 — ходит, 3 — приседает, 4 — бежит,
        // 6 — стоит ровно, остальные — ходят вприсядку.
        let (mut pitch, mut crouch, mut yaw, mut off, mut spin) = (0.0, 0.0, face, Vec3::new(x, 0.0, 0.0), 0.0);
        // `DREAMORE_NET_DUMMY_ROLE=N` — все делают то же, что номер N (снимок одного движения крупно).
        let role = std::env::var("DREAMORE_NET_DUMMY_ROLE").ok().and_then(|v| v.parse().ok()).unwrap_or(*id);
        match role {
            1 => {
                pitch = (t * 1.2).sin() * 1.2;
                yaw = face + (t * 0.5).sin() * 0.9;
            }
            3 => crouch = ((t * 0.9).sin() * 0.5 + 0.5).powf(0.7),
            // Стоит ровно, смотрит прямо (снимки предмета в руке и взмаха).
            6 => {}
            2 => spin = 1.0,
            4 => spin = 3.0,
            _ => {
                spin = 0.6;
                crouch = 1.0;
            }
        }
        if spin > 0.0 {
            let r = 0.7 + spin * 0.5;
            let a = t * spin;
            off = Vec3::new(x + a.cos() * r, 0.0, a.sin() * r);
            yaw = -a + std::f32::consts::PI;
            pitch = -0.2;
        }
        let pos = centre + off;
        let pos = pos.with_y(crate::player::stand_y(pos.x, pos.z));
        let (held, paused, swing) = visible::dummy_extras(*id, now);
        // `DREAMORE_NET_DUMMY_PARTS=<n>` — материал лезвия и рукояти (`Material`) у всех.
        let blade = std::env::var("DREAMORE_NET_DUMMY_PARTS").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
        // `DREAMORE_NET_DUMMY_BACK=<сек>` — через сколько возрождаются.
        let back = std::env::var("DREAMORE_NET_DUMMY_BACK").ok().and_then(|v| v.parse::<f64>().ok()).unwrap_or(f64::MAX);
        // `DREAMORE_NET_DUMMY_DEAD=<сек>` — фигуры умирают в этот момент (снимки падения и всплытия).
        let dead = std::env::var("DREAMORE_NET_DUMMY_DEAD").ok().and_then(|v| v.parse::<f64>().ok());
        p.push(now, Pose { pos: pos.into(), yaw, pitch, crouch, mode: wire::Mode::Ground, held, parts: [blade, blade, 0], paused, swing, vib: 0.0, t: 0.0, dead: dead.is_some_and(|d| now > d && now < d + back), ..default() });
    }
}

/// Проверки без рук: `DREAMORE_HOST`, `DREAMORE_NET_EXIT`, `DREAMORE_NET_DUMMIES` (с `_AT`, `_ROLE`, `_TURN`,
/// `_HELD`, `_PAUSED`, `_SWING` — `visible::dummy_extras`).
fn test_hooks(world: &mut World) {
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    static HOSTED: AtomicBool = AtomicBool::new(false);
    static LOGGED: AtomicU64 = AtomicU64::new(0);
    let now = real_now(world);
    if std::env::var_os("DREAMORE_HOST").is_some()
        && !HOSTED.load(Ordering::Relaxed)
        && *world.resource::<crate::menu::Screen>() == crate::menu::Screen::Playing
        && current_world(world).is_some_and(|id| id != NET_ID)
    {
        HOSTED.store(true, Ordering::Relaxed);
        world.resource_mut::<Request>().0.push(Req::Host(host_port()));
    }
    dummies(world, now);
    script(world, now);
    world_sync::test_edit(world, now);
    sync_drops::test_drops(world, now);
    let Some(exit) = std::env::var("DREAMORE_NET_EXIT").ok().and_then(|s| s.parse::<f64>().ok()) else {
        return;
    };
    if now as u64 / 2 != LOGGED.load(Ordering::Relaxed) {
        LOGGED.store(now as u64 / 2, Ordering::Relaxed);
        let me = my_pose(world, 0.0).map(|p| p.pos);
        let peers = world.resource::<Peers>();
        let list: Vec<String> = peers
            .list
            .iter()
            .map(|(id, p)| format!("#{id} {} ping {:?} at {:?}", p.nick, p.ping_ms, p.pose(now).map(|q| q.pos)))
            .collect();
        info!("NET t={now:.0} {:?} world {:?} me {me:?} | {} | {}", world.resource::<Net>().status, current_world(world), list.join(" | "), world_sync::summary(world));
    }
    if now > exit {
        world.write_message(AppExit::Success);
    }
}

/// Проверки двумя окнами: `DREAMORE_NET_SCRIPT="20:/gamerule deathMessages funny;30:/hurt kill fall"` —
/// строки чата, как будто игрок их отправил, через столько секунд от запуска (только в мире).
fn script(world: &mut World, now: f64) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static DONE: AtomicUsize = AtomicUsize::new(0);
    if !crate::DEV || *world.resource::<crate::menu::Screen>() != crate::menu::Screen::Playing {
        return;
    }
    let Ok(list) = std::env::var("DREAMORE_NET_SCRIPT") else { return };
    let steps: Vec<(f64, &str)> = list.split(';').filter_map(|s| s.split_once(':')).filter_map(|(t, c)| Some((t.trim().parse().ok()?, c.trim()))).collect();
    let i = DONE.load(Ordering::Relaxed);
    if let Some((at, line)) = steps.get(i)
        && now >= *at
    {
        DONE.store(i + 1, Ordering::Relaxed);
        info!("SCRIPT {line}");
        world.resource_mut::<ChatState>().pending.push(line.to_string());
    }
}

fn handle_request(world: &mut World, r: Req) {
    match r {
        Req::Host(port) => {
            if world.resource::<Net>().active() {
                say(world, "Сеть уже работает: сначала /lan stop или /leave");
                return;
            }
            let Some(world_id) = current_world(world).filter(|id| id != NET_ID) else {
                say(world, "Открыть для сети можно только свой мир");
                return;
            };
            // DREAMORE_BIND=127.0.0.1 — только этот компьютер (проверки без окна брандмауэра).
            let bind = std::env::var("DREAMORE_BIND").unwrap_or_else(|_| "0.0.0.0".into());
            match Server::start(&bind, port) {
                Ok(server) => {
                    let port = server.port;
                    let skin = world.resource::<look::MySkin>().0;
                    let face = world.resource::<look::MyFace>().0;
                    let mut peers = world.resource_mut::<Peers>();
                    peers.me = Some(0);
                    peers.list.clear();
                    peers.list.insert(0, Peer { nick: my_nick(), skin, face, ping_ms: Some(0), ..default() });
                    let mut net = world.resource_mut::<Net>();
                    net.link = Link::Host(HostSide { server, world_id, fresh: default(), heard: default() });
                    net.status = Status::Hosting { port };
                    let text = status_text(&net.status);
                    say(world, text);
                }
                Err(e) => {
                    let why = if e.kind() == std::io::ErrorKind::AddrInUse { format!("Порт {port} занят другой программой") } else { format!("Не удалось открыть порт {port}: {e}") };
                    say(world, why.clone());
                    world.resource_mut::<Net>().status = Status::Failed(why);
                }
            }
        }
        Req::Join(addr) => {
            if world.resource::<Net>().active() {
                say(world, "Сеть уже работает: сначала /lan stop или /leave");
                return;
            }
            let addr = addr.trim().to_string();
            let now = real_now(world);
            let mut net = world.resource_mut::<Net>();
            net.link = Link::Guest(GuestSide { client: Client::connect(&addr), addr: addr.clone(), since: now, heard: now, welcomed: false, entered: false });
            net.status = Status::Joining { addr: addr.clone() };
            say(world, format!("Подключение к {}…", wire::with_port(&addr)));
        }
        Req::Stop | Req::Leave => shut(world, None),
    }
}

/// Выключить сеть. `why` — причина для игрока (иначе выключил сам).
fn shut(world: &mut World, why: Option<String>) {
    let link = std::mem::replace(&mut world.resource_mut::<Net>().link, Link::Off);
    let was_guest_inside = match &link {
        Link::Host(h) => {
            h.server.broadcast(&Msg::Bye, None);
            h.server.stop();
            false
        }
        Link::Guest(g) => {
            g.client.send(&Msg::Bye);
            g.client.close();
            g.entered || g.welcomed
        }
        Link::Off => false,
    };
    let host = matches!(link, Link::Host(_));
    drop(link);
    world_sync::reset(world);
    sync_drops::reset(world);
    sync_critters::reset(world);
    *world.resource_mut::<Peers>() = Peers::default();
    world.resource_mut::<Net>().status = why.clone().map_or(Status::Off, Status::Failed);
    match (&why, host) {
        (Some(w), _) => {
            say(world, w.clone());
            notice(world, w.clone());
        }
        (None, true) => say(world, "Мир закрыт для сети"),
        (None, false) => say(world, "Отключено"),
    }
    // Гость в копии мира хоста — в меню (своё личное сохранится в копию).
    if was_guest_inside && current_world(world).as_deref() == Some(NET_ID) {
        world.resource_mut::<save::Cmd>().0 = Some(save::Command::ToTitle);
    }
}

fn host_tick(world: &mut World, mut h: HostSide) -> Link {
    let now = real_now(world);
    // Хост ушёл из открытого мира — сеть закрыта.
    if current_world(world).as_deref() != Some(h.world_id.as_str()) {
        world.resource_mut::<Net>().link = Link::Host(h);
        shut(world, None);
        return std::mem::replace(&mut world.resource_mut::<Net>().link, Link::Off);
    }
    for e in h.server.poll() {
        match e {
            Event::Connected(id) => {
                h.fresh.insert(id, now);
            }
            Event::Closed(id, _) => {
                h.fresh.remove(&id);
                h.heard.remove(&id);
                drop_peer(world, &h, id, false);
            }
            Event::Msg(id, msg) => {
                if h.heard.contains_key(&id) {
                    h.heard.insert(id, now);
                }
                host_msg(world, &mut h, id, msg, now);
            }
        }
    }
    // Молчуны и не представившиеся.
    let late: Vec<u32> = h.fresh.iter().filter(|(_, t)| now - **t > HELLO_WAIT).map(|(id, _)| *id).collect();
    for id in late {
        h.fresh.remove(&id);
        h.server.kick(id);
    }
    let silent: Vec<u32> = h.heard.iter().filter(|(_, t)| now - **t > SILENCE).map(|(id, _)| *id).collect();
    for id in silent {
        h.heard.remove(&id);
        h.server.kick(id);
        drop_peer(world, &h, id, false);
    }
    // Свой чат — всем и себе.
    let said: Vec<SayChat> = world.resource_mut::<Messages<SayChat>>().drain().collect();
    for SayChat(text) in said {
        if let Some(text) = wire::clean_chat(&text) {
            let nick = world.resource::<Peers>().nick(0).unwrap_or_default().to_string();
            h.server.broadcast(&Msg::Chat { id: 0, text: text.clone() }, None);
            world.write_message(NetChat { id: 0, nick, text });
        }
    }
    let mut net = world.resource_mut::<Net>();
    let (pose_due, ping_due, pings_due, time_due) = timers(&mut net, now);
    if pose_due && let Some(pose) = my_pose(world, now) {
        h.server.broadcast(&Msg::State { id: 0, pose }, None);
    }
    if ping_due {
        h.server.broadcast(&Msg::Ping { t: (now * 1000.0) as u64 }, None);
    }
    if let Some(skin) = skin_changed(world) {
        h.server.broadcast(&Msg::Skin { id: 0, skin }, None);
    }
    if let Some(face) = face_changed(world) {
        h.server.broadcast(&Msg::Face { id: 0, face }, None);
    }
    if pings_due {
        let table = world.resource::<Peers>().list.iter().filter_map(|(id, p)| Some((*id, p.ping_ms?))).collect();
        h.server.broadcast(&Msg::Pings(table), None);
    }
    if time_due {
        let t = world.resource::<crate::sky::DayCycle>().time;
        h.server.broadcast(&Msg::Time { t }, None);
    }
    let changes = world_sync::collect(world, now);
    if !changes.is_empty() {
        h.server.broadcast(&Msg::World(changes), None);
    }
    sync_drops::host_tick(world, &h.server, now);
    sync_critters::host_tick(world, &h.server, now);
    let asked: Vec<ops::AskCommand> = world.resource_mut::<Messages<ops::AskCommand>>().drain().collect();
    for ops::AskCommand(text) in asked {
        ops::run(world, Some(&h.server), 0, &text);
    }
    ops::flush(world, Some(&h.server));
    let hits: Vec<pvp::PlayerHit> = world.resource_mut::<Messages<pvp::PlayerHit>>().drain().collect();
    for hit in hits {
        pvp::host_hit(world, &h.server, 0, hit.target, hit.amount);
    }
    let died: Vec<deaths::MyDeath> = world.resource_mut::<Messages<deaths::MyDeath>>().drain().collect();
    for d in died {
        deaths::host_died(world, &h.server, 0, d.cause, d.by);
    }
    Link::Host(h)
}

/// Таймеры отправки: что пора слать в этом кадре.
fn timers(net: &mut Net, now: f64) -> (bool, bool, bool, bool) {
    let due = |next: &mut f64, every: f64| {
        if now >= *next {
            // Без догоняющих пачек после паузы.
            *next = (*next + every).max(now);
            true
        } else {
            false
        }
    };
    (due(&mut net.next_pose, 1.0 / POSE_HZ), due(&mut net.next_ping, PING_EVERY), due(&mut net.next_pings, PINGS_EVERY), due(&mut net.next_time, TIME_EVERY))
}

/// Убрать игрока. `quiet` — без строки в чат (он тут же вернётся: переподключение).
fn drop_peer(world: &mut World, h: &HostSide, id: u32, quiet: bool) {
    if let Some(p) = world.resource_mut::<Peers>().list.remove(&id) {
        h.server.broadcast(&Msg::Left { id, quiet }, None);
        if !quiet {
            say_tint(world, format!("{} вышел из мира", p.nick), deaths::LEAVE);
        }
    }
}

/// Свой скин сменился с прошлой отправки: записать в свою строку `Peers` и вернуть, что слать.
/// Редактор меняет `MySkin` только когда ползунок отпущен, так что сообщений немного.
fn skin_changed(world: &mut World) -> Option<Option<look::Skin>> {
    let skin = world.resource::<look::MySkin>().0;
    let mut peers = world.resource_mut::<Peers>();
    let me = peers.me?;
    let p = peers.list.get_mut(&me)?;
    (p.skin != skin).then(|| {
        p.skin = skin;
        skin
    })
}

/// Своё лицо сменилось с прошлой отправки (как `skin_changed`).
fn face_changed(world: &mut World) -> Option<u8> {
    let face = world.resource::<look::MyFace>().0;
    let mut peers = world.resource_mut::<Peers>();
    let me = peers.me?;
    let p = peers.list.get_mut(&me)?;
    (p.face != face).then(|| {
        p.face = face;
        face
    })
}

fn host_msg(world: &mut World, h: &mut HostSide, id: u32, msg: Msg, now: f64) {
    let joined = world.resource::<Peers>().list.contains_key(&id);
    match msg {
        Msg::Hello { version, nick, skin, face } if h.fresh.remove(&id).is_some() => {
            let skin = skin.map(look::Skin::clamped);
            let face = face::clamp(face);
            let reject = |h: &HostSide, reason: &str| {
                h.server.send(id, &Msg::Reject { reason: reason.into() });
                h.server.kick(id);
            };
            if version != wire::VERSION {
                let side = if version < wire::VERSION { "у тебя старая версия игры" } else { "у хоста старая версия игры" };
                return reject(h, &format!("Другая версия: {side}"));
            }
            if world.resource::<Peers>().list.len() > MAX_GUESTS {
                return reject(h, "В мире нет мест");
            }
            let Some((seed, text)) = save::guest_snapshot(world) else {
                return reject(h, "Мир хоста сейчас не открыт");
            };
            // Переподключение: прежнее соединение с тем же ником уже молчит (живое шлёт положение
            // 20 раз в секунду) — оно убирается сразу, а не через 15 с тишины. Иначе в списке
            // висели «Bob» и новый «Bob 2».
            let wanted = wire::clean_nick(&nick).to_lowercase();
            let stale: Vec<u32> = world
                .resource::<Peers>()
                .list
                .iter()
                .filter(|(pid, p)| **pid != 0 && p.nick.to_lowercase() == wanted && h.heard.get(pid).is_none_or(|t| now - t > STALE))
                .map(|(pid, _)| *pid)
                .collect();
            let rejoin = !stale.is_empty();
            for old in stale {
                h.server.kick(old);
                h.heard.remove(&old);
                drop_peer(world, h, old, true);
            }
            let peers = world.resource::<Peers>();
            let taken: Vec<&str> = peers.list.values().map(|p| p.nick.as_str()).collect();
            let nick = wire::unique_nick(&wire::clean_nick(&nick), &taken);
            let players = peers.list.iter().map(|(id, p)| PeerInfo { id: *id, nick: p.nick.clone(), skin: p.skin, face: p.face }).collect();
            let host_pose = my_pose(world, 0.0).unwrap_or_default();
            h.server.send(id, &Msg::Welcome { you: id, nick: nick.clone(), seed, world: text, players, host_pose });
            let info = PeerInfo { id, nick: nick.clone(), skin, face };
            h.server.broadcast(&if rejoin { Msg::Rejoined(info) } else { Msg::Joined(info) }, Some(id));
            h.heard.insert(id, now);
            world.resource_mut::<Peers>().list.insert(id, Peer { nick: nick.clone(), skin, face, ..default() });
            // Клетка лифта у гостя сначала наверху: сказать, где она на самом деле.
            let stop = world.resource::<crate::camp::Ride>().stop as u8;
            if stop > 0 {
                h.server.send(id, &Msg::World(vec![wire::Change::Lift(stop)]));
            }
            say_tint(world, format!("{nick} {}", if rejoin { "снова в мире" } else { "зашёл в мир" }), deaths::JOIN);
            if ops::is_op(world, id) {
                h.server.send(id, &Msg::Reply { lines: vec!["Ты оператор этого мира: команды с правами работают".into()] });
            }
        }
        // Проверка туннеля: ответить и закрыть, игроком не считается.
        Msg::Probe { nonce } if h.fresh.remove(&id).is_some() => playit::answer_probe(&h.server, id, nonce),
        _ if !joined => {}
        Msg::State { pose, .. } if pose_ok(&pose) => {
            if let Some(p) = world.resource_mut::<Peers>().list.get_mut(&id) {
                p.push(now, pose);
            }
            h.server.broadcast(&Msg::State { id, pose }, Some(id));
        }
        Msg::Skin { skin, .. } => {
            let skin = skin.map(look::Skin::clamped);
            if let Some(p) = world.resource_mut::<Peers>().list.get_mut(&id) {
                p.skin = skin;
            }
            h.server.broadcast(&Msg::Skin { id, skin }, Some(id));
        }
        Msg::Face { face, .. } => {
            let face = face::clamp(face);
            if let Some(p) = world.resource_mut::<Peers>().list.get_mut(&id) {
                p.face = face;
            }
            h.server.broadcast(&Msg::Face { id, face }, Some(id));
        }
        Msg::Ping { t } => h.server.send(id, &Msg::Pong { t }),
        Msg::Pong { t } => {
            if let Some(p) = world.resource_mut::<Peers>().list.get_mut(&id) {
                p.ping_ms = Some(smooth_ping(p.ping_ms, now, t));
            }
        }
        Msg::Chat { text, .. } => {
            if let Some(text) = wire::clean_chat(&text) {
                h.server.broadcast(&Msg::Chat { id, text: text.clone() }, None);
                let nick = world.resource::<Peers>().nick(id).unwrap_or_default().to_string();
                world.write_message(NetChat { id, nick, text });
            }
        }
        Msg::World(changes) if h.heard.contains_key(&id) && world_sync::changes_ok(&changes) => {
            let (pass, back) = world_sync::apply_from_guest(world, changes);
            if !pass.is_empty() {
                h.server.broadcast(&Msg::World(pass), Some(id));
            }
            if !back.is_empty() {
                h.server.send(id, &Msg::World(back));
            }
        }
        Msg::Drops(evs) if h.heard.contains_key(&id) => sync_drops::host_msg(world, &h.server, id, evs, now),
        m @ Msg::CritterHit { .. } => sync_critters::host_msg(world, id, m),
        Msg::Cmd { text } => {
            if let Some(text) = wire::clean_chat(&text) {
                ops::run(world, Some(&h.server), id, &text);
            }
        }
        Msg::Hit { target, amount } => pvp::host_hit(world, &h.server, id, target, amount),
        Msg::Died { cause, by } => deaths::host_died(world, &h.server, id, cause, by),
        Msg::Bye => {
            h.heard.remove(&id);
            h.server.kick(id);
            drop_peer(world, h, id, false);
        }
        // Остальное гость хосту не шлёт.
        _ => {}
    }
}

/// Задержка по ответу на пинг: сглаженно, чтобы полоски не дёргались.
fn smooth_ping(old: Option<u32>, now: f64, sent_ms: u64) -> u32 {
    let rtt = ((now * 1000.0) as u64).saturating_sub(sent_ms).min(60_000) as f32;
    match old {
        Some(o) => (o as f32 * 0.7 + rtt * 0.3).round() as u32,
        None => rtt.round() as u32,
    }
}

/// Положение без NaN и в разумных пределах (мир 3,3 км).
fn pose_ok(p: &Pose) -> bool {
    p.pos.iter().chain([&p.yaw, &p.pitch, &p.crouch]).all(|v| v.is_finite() && v.abs() < 100_000.0) && p.t.is_finite() && p.t >= 0.0
}

fn guest_tick(world: &mut World, mut g: GuestSide) -> Link {
    let now = real_now(world);
    let here = current_world(world);
    if here.as_deref() == Some(NET_ID) {
        g.entered = true;
    } else if g.entered {
        // Игрок сам вышел из мира хоста (в меню или в свой мир).
        world.resource_mut::<Net>().link = Link::Guest(g);
        shut(world, None);
        return std::mem::replace(&mut world.resource_mut::<Net>().link, Link::Off);
    }
    let mut fail: Option<String> = None;
    for e in g.client.poll() {
        match e {
            Event::Connected(_) => {
                g.heard = now;
                let skin = world.resource::<look::MySkin>().0;
                let face = world.resource::<look::MyFace>().0;
                g.client.send(&Msg::Hello { version: wire::VERSION, nick: my_nick(), skin, face });
            }
            Event::Closed(_, why) => {
                fail = Some(if g.welcomed { "Связь с хостом потеряна".into() } else { transport::explain(&why) });
                break;
            }
            Event::Msg(_, msg) => {
                g.heard = now;
                if let Err(why) = guest_msg(world, &mut g, msg, now) {
                    fail = Some(why);
                    break;
                }
            }
        }
    }
    if fail.is_none() && !g.welcomed && now - g.since > WELCOME_WAIT {
        fail = Some("Хост не прислал мир".into());
    }
    if fail.is_none() && g.welcomed && now - g.heard > SILENCE {
        fail = Some("Хост не отвечает".into());
    }
    if let Some(why) = fail {
        world.resource_mut::<Net>().link = Link::Guest(g);
        shut(world, Some(why));
        return std::mem::replace(&mut world.resource_mut::<Net>().link, Link::Off);
    }
    if g.welcomed {
        let said: Vec<SayChat> = world.resource_mut::<Messages<SayChat>>().drain().collect();
        for SayChat(text) in said {
            if let Some(text) = wire::clean_chat(&text) {
                g.client.send(&Msg::Chat { id: 0, text });
            }
        }
        let mut net = world.resource_mut::<Net>();
        let (pose_due, ping_due, _, _) = timers(&mut net, now);
        // Пока мир хоста грузится, своего положения в нём ещё нет.
        if pose_due && g.entered && let Some(pose) = my_pose(world, now) {
            g.client.send(&Msg::State { id: 0, pose });
        }
        if ping_due {
            g.client.send(&Msg::Ping { t: (now * 1000.0) as u64 });
        }
        if g.welcomed && let Some(skin) = skin_changed(world) {
            g.client.send(&Msg::Skin { id: 0, skin });
        }
        if g.welcomed && let Some(face) = face_changed(world) {
            g.client.send(&Msg::Face { id: 0, face });
        }
        if g.entered {
            let changes = world_sync::collect(world, now);
            if !changes.is_empty() {
                g.client.send(&Msg::World(changes));
            }
            sync_drops::guest_tick(world, &g.client, now);
            sync_critters::guest_tick(world, &g.client, now);
        }
    }
    let asked: Vec<ops::AskCommand> = world.resource_mut::<Messages<ops::AskCommand>>().drain().collect();
    for ops::AskCommand(text) in asked {
        if g.welcomed {
            g.client.send(&Msg::Cmd { text });
        } else {
            say(world, "Подожди: идёт подключение к миру");
        }
    }
    let hits: Vec<pvp::PlayerHit> = world.resource_mut::<Messages<pvp::PlayerHit>>().drain().collect();
    for hit in hits {
        if g.welcomed {
            g.client.send(&Msg::Hit { target: hit.target, amount: hit.amount });
        }
    }
    let died: Vec<deaths::MyDeath> = world.resource_mut::<Messages<deaths::MyDeath>>().drain().collect();
    for d in died {
        if g.welcomed {
            g.client.send(&Msg::Died { cause: d.cause, by: d.by });
        }
    }
    Link::Guest(g)
}

fn guest_msg(world: &mut World, g: &mut GuestSide, msg: Msg, now: f64) -> Result<(), String> {
    match msg {
        Msg::Welcome { you, nick, seed: _, world: text, players, host_pose } if !g.welcomed => {
            let mut peers = Peers { me: Some(you), list: BTreeMap::new() };
            for p in players {
                peers.list.insert(p.id, Peer { nick: p.nick, skin: p.skin.map(look::Skin::clamped), face: face::clamp(p.face), ..default() });
            }
            let skin = world.resource::<look::MySkin>().0;
            let face = world.resource::<look::MyFace>().0;
            peers.list.insert(you, Peer { nick: nick.clone(), skin, face, ..default() });
            if let Some(h) = peers.list.get_mut(&0) {
                h.push(now, host_pose);
            }
            *world.resource_mut::<Peers>() = peers;
            // Встаём рядом с хостом, лицом к нему.
            let hp = Vec3::from(host_pose.pos);
            let spawn = hp + Vec3::new(1.2, 0.3, 0.0);
            let yaw = std::f32::consts::FRAC_PI_2;
            if !save::enter_guest_world(world, &text, spawn, yaw) {
                return Err("Мир хоста не удалось открыть".into());
            }
            g.welcomed = true;
            let addr = g.addr.clone();
            world.resource_mut::<Net>().status = Status::Guest { addr };
            say(world, format!("Ты в мире как {nick}"));
        }
        Msg::Reject { reason } => return Err(reason),
        Msg::Bye => return Err("Хост закрыл мир".into()),
        _ if !g.welcomed => {}
        Msg::Joined(info) | Msg::Rejoined(info) if world.resource::<Peers>().list.contains_key(&info.id) => {}
        Msg::Joined(info) => {
            say_tint(world, format!("{} зашёл в мир", info.nick), deaths::JOIN);
            world.resource_mut::<Peers>().list.insert(info.id, Peer { nick: info.nick, skin: info.skin.map(look::Skin::clamped), face: face::clamp(info.face), ..default() });
        }
        Msg::Rejoined(info) => {
            say_tint(world, format!("{} снова в мире", info.nick), deaths::JOIN);
            world.resource_mut::<Peers>().list.insert(info.id, Peer { nick: info.nick, skin: info.skin.map(look::Skin::clamped), face: face::clamp(info.face), ..default() });
        }
        Msg::Left { id, quiet } => {
            if let Some(p) = world.resource_mut::<Peers>().list.remove(&id)
                && !quiet
            {
                say_tint(world, format!("{} вышел из мира", p.nick), deaths::LEAVE);
            }
        }
        Msg::State { id, pose } if pose_ok(&pose) => {
            let mut peers = world.resource_mut::<Peers>();
            if Some(id) != peers.me
                && let Some(p) = peers.list.get_mut(&id)
            {
                p.push(now, pose);
            }
        }
        Msg::Skin { id, skin } => {
            let mut peers = world.resource_mut::<Peers>();
            if Some(id) != peers.me
                && let Some(p) = peers.list.get_mut(&id)
            {
                p.skin = skin.map(look::Skin::clamped);
            }
        }
        Msg::Face { id, face } => {
            let mut peers = world.resource_mut::<Peers>();
            if Some(id) != peers.me
                && let Some(p) = peers.list.get_mut(&id)
            {
                p.face = face::clamp(face);
            }
        }
        Msg::Ping { t } => g.client.send(&Msg::Pong { t }),
        Msg::Pong { t } => {
            let mut peers = world.resource_mut::<Peers>();
            if let Some(me) = peers.me
                && let Some(p) = peers.list.get_mut(&me)
            {
                p.ping_ms = Some(smooth_ping(p.ping_ms, now, t));
            }
        }
        Msg::Pings(table) => {
            let mut peers = world.resource_mut::<Peers>();
            let me = peers.me;
            for (id, ms) in table {
                // Свою задержку меряем сами.
                if Some(id) != me
                    && let Some(p) = peers.list.get_mut(&id)
                {
                    p.ping_ms = Some(ms);
                }
            }
        }
        Msg::Time { t } => {
            let mut cycle = world.resource_mut::<crate::sky::DayCycle>();
            let cyc = crate::sky::CYCLE_SECS;
            let diff = (t - cycle.time + cyc * 0.5).rem_euclid(cyc) - cyc * 0.5;
            // Мелкое расхождение не трогаем: небо не дёргается.
            if diff.abs() > 2.0 {
                cycle.time = t.rem_euclid(cyc);
            }
        }
        Msg::Chat { id, text } => {
            if let Some(text) = wire::clean_chat(&text) {
                let nick = world.resource::<Peers>().nick(id).unwrap_or("?").to_string();
                world.write_message(NetChat { id, nick, text });
            }
        }
        Msg::World(changes) if world_sync::changes_ok(&changes) => world_sync::apply(world, changes),
        Msg::Drops(evs) => sync_drops::guest_msg(world, evs, now),
        m @ Msg::Critters(_) => sync_critters::guest_msg(world, m, now),
        Msg::Exec { text, by } => world.resource_mut::<ChatState>().granted.push((text, by, None)),
        Msg::Reply { lines } => {
            for l in lines {
                say(world, l);
            }
        }
        Msg::GameRules { cheats, difficulty, game } => {
            if let Some(m) = world.resource_mut::<Slot>().into_inner().0.as_mut() {
                m.rules.cheats = cheats;
                m.rules.difficulty = difficulty.min(2);
                m.game = game;
            }
        }
        Msg::Hurt { by, amount } => pvp::hurt(world, by, amount),
        Msg::Death { victim, cause, by, style, roll } => deaths::show(world, victim, cause, by, style, roll),
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pose(x: f32, yaw: f32) -> Pose {
        Pose { pos: [x, 0.0, 0.0], yaw, ..default() }
    }

    #[test]
    fn sample_interpolates_between_points() {
        let mut t = VecDeque::new();
        assert!(sample(&t, 1.0).is_none());
        t.push_back((1.0, pose(0.0, 0.0)));
        t.push_back((1.1, pose(1.0, 0.0)));
        assert_eq!(sample(&t, 0.5).unwrap().pos[0], 0.0);
        assert!((sample(&t, 1.05).unwrap().pos[0] - 0.5).abs() < 1e-4);
        assert_eq!(sample(&t, 2.0).unwrap().pos[0], 1.0, "без угадывания вперёд");
    }

    #[test]
    fn bursty_arrival_plays_back_evenly() {
        // Отправитель снимает 20 раз в секунду и идёт 4 м/с, а TCP приносит снимки пачками по три.
        let mut p = Peer::default();
        for n in 0..60 {
            let sent = 100.0 + n as f64 * 0.05;
            let arrive = 7.0 + (n / 3 * 3 + 2) as f64 * 0.05 + 0.03;
            p.push(arrive, Pose { pos: [n as f32 * 0.2, 0.0, 0.0], t: sent, ..default() });
        }
        // Показ равномерный: за каждые 1/60 с одинаковый шаг, без рывков от пачек.
        let now0 = 7.0 + 2.0;
        let xs: Vec<f32> = (0..30).map(|i| p.pose(now0 + i as f64 / 60.0).unwrap().pos[0]).collect();
        for w in xs.windows(2) {
            let step = w[1] - w[0];
            assert!((step - 4.0 / 60.0).abs() < 0.01, "шаг {step}");
        }
        assert!((p.velocity(now0).unwrap()[0] - 4.0).abs() < 0.05, "{:?}", p.velocity(now0));
        // Задержка выросла от разброса, но в пределах.
        assert!(p.delay() > DELAY && p.delay() <= DELAY_MAX, "{}", p.delay());
    }

    #[test]
    fn gap_in_poses_continues_briefly_then_holds() {
        let mut t = VecDeque::new();
        t.push_back((0.0, pose(0.0, 0.0)));
        t.push_back((0.05, pose(0.2, 0.0)));
        // Сразу за последней точкой — по скорости 4 м/с, но не дальше `AHEAD_MAX`.
        assert!((sample_ahead(&t, 0.1).unwrap().pos[0] - 0.4).abs() < 1e-4);
        assert!((sample_ahead(&t, 5.0).unwrap().pos[0] - (0.2 + 4.0 * AHEAD_MAX as f32)).abs() < 1e-3);
        // Старый снимок после нового не уходит назад во времени.
        let mut p = Peer::default();
        p.push(1.0, Pose { t: 10.0, ..pose(1.0, 0.0) });
        p.push(1.1, Pose { t: 9.9, ..pose(0.5, 0.0) });
        assert_eq!(p.track.len(), 1);
    }

    #[test]
    fn sample_turns_the_short_way() {
        let mut t = VecDeque::new();
        t.push_back((0.0, pose(0.0, 3.0)));
        t.push_back((1.0, pose(0.0, -3.0)));
        let y = sample(&t, 0.5).unwrap().yaw;
        // Через π, а не через 0.
        assert!((y.rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI).abs() < 0.01, "{y}");
    }

    #[test]
    fn bad_poses_are_dropped() {
        assert!(pose_ok(&pose(10.0, 1.0)));
        assert!(!pose_ok(&pose(f32::NAN, 1.0)));
        assert!(!pose_ok(&pose(1e9, 1.0)));
    }

    #[test]
    fn ping_is_smoothed() {
        assert_eq!(smooth_ping(None, 1.1, 1000), 100);
        assert_eq!(smooth_ping(Some(100), 1.2, 1000), 130);
    }
}
