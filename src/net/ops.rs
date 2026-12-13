//! Права и команды в сети (Prerelease 4.2, этап 4, docs/PRERELEASE_PART4_2_EN.md §3.1–3.3).
//!
//! - Права решает только хост. Гость шлёт `Msg::Cmd`, хост смотрит, оператор ли он (`is_op`), и сам
//!   раскрывает выбор игроков по своим данным (`commands::resolve`). Выполнение — `Msg::Exec` тем,
//!   кого команда касается, с `@s` вместо игрока. Без `Exec` команду с правами гость у себя не
//!   выполняет (`chat::run_command` отдаёт её сюда).
//! - Хост — оператор всегда. Остальные — по нику из `Meta::ops` (переживает перезаход и перезапуск).
//! - Где выполняется команда — `commands::Scope`: время — у хоста (ответ уходит автору через
//!   `ChatState::outbox`), /give /effect /gamemode /tp — у выбранных, прочее с правами — у автора.
//! - Читы мира по-прежнему нужны: в мире без читов оператор может только /op, /deop, /console.
//! - `/console general` — команды операторов видят все («[ник: /команда]»), `player` — только автор.
//! - `/gamerule` — тоже права оператора (и без читов): меняет `Meta` хоста, рассылает `Msg::GameRules`.
//!
//! Ограничения: аккаунтов нет, оператор узнаётся по нику — гость с ником оператора, пока того нет
//! в мире, получит его права. Изменённая игра гостя может выполнять команды у себя и без хоста
//! (вещи гостя живут у гостя), но на мир и других игроков через хоста без прав не влияет.

use super::transport::Server;
use super::wire::Msg;
use super::{Peers, my_nick, say};
use crate::chat::ChatState;
use crate::commands::{self, Scope, Someone, nick_word, same_nick};
use crate::player::Player;
use crate::save::Slot;
use bevy::ecs::message::Messages;
use bevy::prelude::*;

/// Команда с правами от своего чата (без `/`): решает хост, без сети — свой мир.
#[derive(Message, Clone, Debug)]
pub struct AskCommand(pub String);

/// Без сети: права операторов в своём мире (/op заранее, /console).
pub fn offline_tick(world: &mut World) {
    let asked: Vec<AskCommand> = world.resource_mut::<Messages<AskCommand>>().drain().collect();
    for AskCommand(text) in asked {
        run(world, None, 0, &text);
    }
    flush(world, None);
}

/// Выполнить команду игрока `from` (у хоста 0) и ответить ему.
pub fn run(world: &mut World, server: Option<&Server>, from: u32, text: &str) {
    let lines = execute(world, server, from, text);
    tell(world, server, from, lines);
}

/// Ответы на команды, выполненные у хоста за другого игрока, — ему (`ChatState::outbox`).
pub fn flush(world: &mut World, server: Option<&Server>) {
    let out = std::mem::take(&mut world.resource_mut::<ChatState>().outbox);
    for (to, line) in out {
        tell(world, server, to, vec![line]);
    }
}

/// Строки в чат игрока `to`: свой — сразу, другому — сообщением.
fn tell(world: &mut World, server: Option<&Server>, to: u32, lines: Vec<String>) {
    if lines.is_empty() {
        return;
    }
    let me = world.resource::<Peers>().me.unwrap_or(0);
    match server {
        Some(s) if to != me => s.send(to, &Msg::Reply { lines }),
        _ => lines.into_iter().for_each(|l| say(world, l)),
    }
}

/// Ник игрока `id`. Без сети — свой.
fn nick_of(world: &World, id: u32) -> String {
    let peers = world.resource::<Peers>();
    if peers.list.is_empty() {
        return my_nick();
    }
    peers.nick(id).unwrap_or("?").to_string()
}

fn op_key(nick: &str) -> String {
    nick_word(nick).to_lowercase()
}

/// Оператор ли игрок `id`: хост всегда, остальные — по нику из описания мира.
pub fn is_op(world: &World, id: u32) -> bool {
    if id == 0 {
        return true;
    }
    let Some(nick) = world.resource::<Peers>().nick(id) else { return false };
    let key = op_key(nick);
    world.resource::<Slot>().0.as_ref().is_some_and(|m| m.ops.contains(&key))
}

fn execute(world: &mut World, server: Option<&Server>, from: u32, text: &str) -> Vec<String> {
    let parts: Vec<&str> = text.split_whitespace().collect();
    let Some((&name, args)) = parts.split_first() else { return vec![] };
    let name = name.to_lowercase();
    if !is_op(world, from) {
        return vec![format!("Нужны права оператора: их выдаёт хост командой /op {}", nick_word(&nick_of(world, from)))];
    }
    let scope = commands::scope(&name);
    if scope != Scope::Admin && !(world.resource::<crate::rules::Rules>().cheats || crate::shot::offscreen()) {
        return vec!["В этом мире читы выключены".into()];
    }
    announce(world, server, from, text);
    match scope {
        Scope::Admin => admin(world, server, from, &name, args),
        Scope::Host => {
            grant(world, server, 0, text, from);
            vec![]
        }
        Scope::Players if name == "tp" => tp(world, server, from, args),
        Scope::Players => players(world, server, from, &name, args),
        Scope::Sender | Scope::Local => {
            grant(world, server, from, text, from);
            vec![]
        }
    }
}

/// `/console general`: остальные видят, какую команду ввёл оператор.
fn announce(world: &mut World, server: Option<&Server>, from: u32, text: &str) {
    let all = world.resource::<Slot>().0.as_ref().is_some_and(|m| m.console_all);
    if !all || server.is_none() {
        return;
    }
    let line = format!("[{}: /{text}]", nick_of(world, from));
    let others: Vec<u32> = world.resource::<Peers>().list.keys().copied().filter(|id| *id != from).collect();
    for id in others {
        tell(world, server, id, vec![line.clone()]);
    }
}

/// Выполнить `cmd` у игрока `to` с правами, `from` — кто ввёл.
fn grant(world: &mut World, server: Option<&Server>, to: u32, cmd: &str, from: u32) {
    let by = nick_of(world, from);
    let me = world.resource::<Peers>().me.unwrap_or(0);
    match server {
        Some(s) if to != me => s.send(to, &Msg::Exec { text: cmd.to_string(), by }),
        _ => {
            // У себя за другого (время мира): ответ уйдёт автору.
            let back = (from != me).then_some(from);
            world.resource_mut::<ChatState>().granted.push((cmd.to_string(), by, back));
        }
    }
}

/// Все игроки с положениями (своё — по камере игрока). Без сети — только сам.
fn everyone(world: &mut World) -> Vec<Someone> {
    let mine = world.query_filtered::<&Transform, With<Player>>().iter(world).next().map(|t| t.translation);
    let peers = world.resource::<Peers>();
    if peers.list.is_empty() {
        return vec![Someone { id: 0, nick: my_nick(), at: mine }];
    }
    let me = peers.me;
    peers
        .list
        .iter()
        .map(|(id, p)| {
            let at = if Some(*id) == me { mine } else { p.track.back().map(|(_, s)| Vec3::from(s.pos)) };
            Someone { id: *id, nick: p.nick.clone(), at }
        })
        .collect()
}

fn roll() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos() as u64 ^ d.as_secs())
}

/// «Готово: /give → Bob, Ann» автору, если команда ушла не только ему.
fn done(world: &World, from: u32, name: &str, ids: &[u32]) -> Vec<String> {
    if ids == [from] {
        return vec![];
    }
    let names: Vec<String> = ids.iter().map(|id| nick_of(world, *id)).collect();
    vec![format!("Готово: /{name} → {}", names.join(", "))]
}

/// /give, /effect, /gamemode: игрок в аргументе → каждому выбранному своя команда с `@s`.
fn players(world: &mut World, server: Option<&Server>, from: u32, name: &str, args: &[&str]) -> Vec<String> {
    let Some(i) = commands::target_arg(name, args).filter(|i| *i < args.len()) else {
        // Без игрока (или неполная) — у автора: он и увидит, чего не хватает.
        grant(world, server, from, &[&[name], args].concat().join(" "), from);
        return vec![];
    };
    let all = everyone(world);
    let ids = match commands::resolve(args[i], from, &all, roll()) {
        Ok(ids) => ids,
        Err(e) => return vec![e],
    };
    let mut mine = args.to_vec();
    mine[i] = "@s";
    // Ошибка в аргументах — автору, а не выбранным.
    let bad = match name {
        "give" => commands::give(&mine).err(),
        "effect" => commands::effect(&mine).err(),
        "gamemode" => commands::gamemode(&mine).err(),
        _ => None,
    };
    if let Some(e) = bad {
        return vec![e];
    }
    let cmd = format!("{name} {}", mine.join(" "));
    for id in &ids {
        grant(world, server, *id, &cmd, from);
    }
    done(world, from, name, &ids)
}

/// /tp: `[кто] x y z`, `<кто>` (себя к нему), `<кто> <к кому>`. Координаты с `~` — от каждого.
fn tp(world: &mut World, server: Option<&Server>, from: u32, args: &[&str]) -> Vec<String> {
    let all = everyone(world);
    let is_who = |w: &str| w.starts_with('@') || all.iter().any(|p| same_nick(w, &p.nick));
    let find = |w: &str| commands::resolve(w, from, &all, roll());
    // Куда: ровно один игрок, который уже в мире.
    let spot = |w: &str| -> Result<Vec3, String> {
        match find(w)?.as_slice() {
            [id] => all.iter().find(|p| p.id == *id).and_then(|p| p.at).ok_or_else(|| "Игрок ещё не появился в мире".into()),
            _ => Err("Телепорт к игроку: нужен один игрок".into()),
        }
    };
    let to_spot = |at: Vec3| format!("tp @s {:.2} {:.2} {:.2}", at.x, at.y, at.z);
    let (ids, cmd) = match args {
        // Без игрока и к самому себе — у автора, как раньше (координаты из чата).
        [] => (vec![from], "tp".to_string()),
        [w] if is_who(w) => match find(w) {
            Ok(ids) if ids == [from] => (ids, "tp @s".to_string()),
            Ok(_) => match spot(w) {
                Ok(at) => (vec![from], to_spot(at)),
                Err(e) => return vec![e],
            },
            Err(e) => return vec![e],
        },
        [w, dest] if is_who(w) && is_who(dest) => match (find(w), spot(dest)) {
            (Ok(ids), Ok(at)) => (ids, to_spot(at)),
            (Err(e), _) | (_, Err(e)) => return vec![e],
        },
        [w, rest @ ..] if is_who(w) => {
            if let Err(e) = commands::tp(&[&["@s"], rest].concat(), Vec3::ZERO) {
                return vec![e];
            }
            match find(w) {
                Ok(ids) => (ids, format!("tp @s {}", rest.join(" "))),
                Err(e) => return vec![e],
            }
        }
        coords => {
            if let Err(e) = commands::tp(coords, Vec3::ZERO) {
                return vec![e];
            }
            (vec![from], format!("tp {}", coords.join(" ")))
        }
    };
    for id in &ids {
        grant(world, server, *id, &cmd, from);
    }
    done(world, from, "tp", &ids)
}

/// /op, /deop, /console.
fn admin(world: &mut World, server: Option<&Server>, from: u32, name: &str, args: &[&str]) -> Vec<String> {
    match (name, args) {
        ("console", []) => {
            let all = world.resource::<Slot>().0.as_ref().is_some_and(|m| m.console_all);
            vec![if all { "Сейчас /console general: команды операторов видят все" } else { "Сейчас /console player: ответ видит только автор команды" }.into()]
        }
        ("console", [m]) => {
            let all = match m.to_lowercase().as_str() {
                "player" => false,
                "general" => true,
                _ => return vec![commands::usage("console")],
            };
            let Some(meta) = world.resource_mut::<Slot>().into_inner().0.as_mut() else { return vec!["Мир не открыт".into()] };
            meta.console_all = all;
            vec![if all { "Команды операторов теперь видят все игроки" } else { "Ответ команды теперь видит только её автор" }.into()]
        }
        ("gamerule", []) => {
            let (rules, game) = current_rules(world);
            let mut out = vec!["Правила мира:".to_string()];
            out.extend(crate::rules::GAMERULES.iter().map(|(n, note)| format!("  {n} = {} — {note}", crate::rules::rule_value(n, &rules, &game).unwrap_or_default())));
            out
        }
        ("gamerule", [rule]) => {
            let (rules, game) = current_rules(world);
            match crate::rules::rule_value(rule, &rules, &game) {
                Some(v) => vec![format!("{} = {v}", crate::rules::rule_name(rule).unwrap_or(rule))],
                None => vec![format!("Нет правила {rule}. /gamerule — список")],
            }
        }
        ("gamerule", [rule, value]) => {
            let Some(meta) = world.resource_mut::<Slot>().into_inner().0.as_mut() else { return vec!["Мир не открыт".into()] };
            let (mut rules, mut game) = (meta.rules, meta.game);
            let v = match crate::rules::set_rule(rule, value, &mut rules, &mut game) {
                Ok(v) => v,
                Err(e) => return vec![e],
            };
            meta.rules.cheats = rules.cheats;
            meta.rules.difficulty = rules.difficulty;
            meta.game = game;
            if let Some(s) = server {
                s.broadcast(&Msg::GameRules { cheats: rules.cheats, difficulty: rules.difficulty, game }, None);
            }
            // Правило касается всех: остальным — строка в чат.
            let line = format!("Правило {} = {v}", crate::rules::rule_name(rule).unwrap_or(rule));
            let others: Vec<u32> = world.resource::<Peers>().list.keys().copied().filter(|id| *id != from).collect();
            for id in others {
                tell(world, server, id, vec![line.clone()]);
            }
            vec![line]
        }
        ("op" | "deop", [w]) => {
            let all = everyone(world);
            // Выбор или ник того, кто в мире, — по нику; иначе слово как ник (права можно выдать заранее).
            let nicks: Vec<String> = if w.starts_with('@') || all.iter().any(|p| same_nick(w, &p.nick)) {
                match commands::resolve(w, from, &all, roll()) {
                    Ok(ids) => ids.iter().filter_map(|id| all.iter().find(|p| p.id == *id)).map(|p| p.nick.clone()).collect(),
                    Err(e) => return vec![e],
                }
            } else {
                vec![w.to_string()]
            };
            nicks.iter().flat_map(|n| set_op(world, server, name == "op", n)).collect()
        }
        _ => vec![commands::usage(name)],
    }
}

/// Правила открытого мира (без мира — по умолчанию).
fn current_rules(world: &World) -> (crate::rules::Rules, crate::rules::GameRules) {
    world.resource::<Slot>().0.as_ref().map(|m| (m.rules, m.game)).unwrap_or_default()
}

/// Выдать или снять права одному нику; сам игрок узнаёт об этом, если он в мире.
fn set_op(world: &mut World, server: Option<&Server>, on: bool, nick: &str) -> Vec<String> {
    let key = op_key(nick);
    let host = nick_of(world, 0);
    if op_key(&host) == key {
        return vec![if on { format!("{host} — хост, он оператор всегда") } else { "Хоста нельзя лишить прав".into() }];
    }
    let Some(meta) = world.resource_mut::<Slot>().into_inner().0.as_mut() else { return vec!["Мир не открыт".into()] };
    let had = meta.ops.contains(&key);
    match (on, had) {
        (true, true) => return vec![format!("{nick} уже оператор")],
        (false, false) => return vec![format!("{nick} не оператор")],
        (true, false) => meta.ops.push(key.clone()),
        (false, true) => meta.ops.retain(|o| *o != key),
    }
    let target = world.resource::<Peers>().list.iter().find(|(_, p)| op_key(&p.nick) == key).map(|(id, _)| *id);
    if let Some(id) = target {
        let note = if on { "Ты теперь оператор: команды с правами работают" } else { "Права оператора сняты" };
        tell(world, server, id, vec![note.into()]);
    }
    vec![if on { format!("{nick} теперь оператор") } else { format!("{nick} больше не оператор") }]
}

/// Ники для подсказок чата: кто сейчас в мире (сначала другие), без сети — свой.
pub fn chat_players(peers: Res<Peers>, mut chat: ResMut<ChatState>, time: Res<Time<Real>>, mut next: Local<f64>) {
    if !chat.open {
        return;
    }
    let list = if peers.list.is_empty() {
        // Свой ник читается из файла: не чаще раза в секунду.
        let now = time.elapsed_secs_f64();
        if now < *next {
            return;
        }
        *next = now + 1.0;
        vec![my_nick()]
    } else {
        let others = peers.others().map(|(_, p)| p.nick.clone());
        others.chain(peers.me.and_then(|me| peers.nick(me)).map(str::to_string)).collect()
    };
    chat.set_players(list);
}
