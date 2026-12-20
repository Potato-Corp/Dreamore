//! Команды чата: список, разбор аргументов и подсказки. Здесь только чистые функции, выполняет `chat`.
//!
//! В сети команды с правами выполняет не сам игрок, а хост (`net::ops`): он проверяет права оператора,
//! раскрывает выбор игроков (`resolve`) и раздаёт команду тем, к кому она относится, с `@s` вместо игрока.
//! Ник с пробелами в команде пишется через `_` (`nick_word`).

use crate::inventory::Item;
use crate::rules::Mode;
use crate::sky::{CYCLE_SECS, DAY_SECS, NIGHT_SECS};
use bevy::prelude::Vec3;

/// Старое имя игрока в одиночной игре: по-прежнему означает «я».
pub const PLAYER: &str = "Player";

pub struct Command {
    pub name: &'static str,
    /// Как писать аргументы.
    pub args: &'static str,
    pub help: &'static str,
    /// Есть в списке и подсказках, но ещё не работает.
    pub future: bool,
    /// Работает и без читов.
    pub free: bool,
}

const fn cmd(name: &'static str, args: &'static str, help: &'static str) -> Command {
    Command { name, args, help, future: false, free: false }
}

const fn free(name: &'static str, args: &'static str, help: &'static str) -> Command {
    Command { name, args, help, future: false, free: true }
}

const fn later(name: &'static str, args: &'static str, help: &'static str) -> Command {
    Command { name, args, help, future: true, free: true }
}

/// Все команды игрока по алфавиту. Отладочные сюда не входят (см. `chat::DEBUG_HELP`).
pub const COMMANDS: &[Command] = &[
    later("ban", "<player>", "забанить"),
    free("clear", "", "очистить чат"),
    cmd("console", "<player|general>", "кто видит команды операторов: только автор или все"),
    cmd("deop", "<player>", "снять права оператора"),
    cmd("effect", "<give|clear> <player> [effect] [seconds]", "наложить или снять эффект"),
    cmd("gamemode", "<mode> [player]", "режим игры"),
    cmd("gamerule", "[rule] [value]", "правила мира: без имени — все, с именем — значение"),
    cmd("give", "<player> <item> [count]", "выдать предмет"),
    free("help", "", "список команд"),
    free("join", "<адрес>", "подключиться к миру по сети"),
    later("kick", "<player>", "выгнать"),
    cmd("kill", "[player]", "убить: без имени — себя"),
    free("lan", "[port|stop]", "открыть мир для сети или закрыть"),
    free("leave", "", "отключиться от сети"),
    cmd("locate", "<biome|structure> <name>", "найти биом или постройку"),
    free("net", "", "сеть и игроки с задержкой"),
    cmd("op", "<player>", "выдать права оператора (команды в сетевой игре)"),
    cmd("place", "<structure> [variant]", "поставить постройку перед собой"),
    free("pos", "", "где я"),
    free("seed", "", "зерно мира"),
    cmd("summon", "<nugget|living> <name>", "призвать кристалл или существо: snail, hamster, bee, hive, birds, kevin, ram, рыбы"),
    cmd("tick", "<run|step|freeze|unfreeze> [time]", "ход времени мира"),
    cmd("time", "<set|query> [time]", "время суток"),
    cmd("tp", "[player] [x y z]", "телепорт; без координат — к последним из чата"),
    later("weather", "<type>", "погода"),
];

/// Время суток по имени, секунды от рассвета.
pub const TIMES: &[(&str, f32)] = &[
    ("sunrise", 15.0),
    ("morning", DAY_SECS * 0.15),
    ("day", DAY_SECS * 0.3),
    ("noon", DAY_SECS * 0.5),
    ("evening", DAY_SECS * 0.85),
    ("sunset", DAY_SECS - 40.0),
    ("night", DAY_SECS + NIGHT_SECS * 0.2),
    ("midnight", DAY_SECS + NIGHT_SECS * 0.5),
];

pub const MODES: &[(&str, Mode)] = &[("creative", Mode::Creative), ("survival", Mode::Survival), ("hardcore", Mode::Hardcore), ("player_0", Mode::Spectator)];

const WEATHER: &[&str] = &["clear", "rain", "thunder", "snowfall", "aurora", "meteor_rain", "foggy"];

/// Выбор игроков вместо ника и что он значит (видно в подсказках).
pub const SELECTORS: &[(&str, &str)] = &[
    ("@s", "ты сам"),
    ("@p", "ближайший другой игрок (один в мире — ты)"),
    ("@a", "все игроки"),
    ("@e", "все игроки (существа командами не выбираются)"),
    ("@r", "случайный игрок"),
];

pub fn find(name: &str) -> Option<&'static Command> {
    COMMANDS.iter().find(|c| c.name.eq_ignore_ascii_case(name))
}

/// Где команда выполняется в сетевой игре.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// У себя, без прав: /help, /pos, /lan…
    Local,
    /// Права операторов: решает хост (и без сети — свой мир).
    Admin,
    /// Общее для мира (время): выполняет хост.
    Host,
    /// Про игроков (`target_arg`): хост раздаёт каждому выбранному.
    Players,
    /// Остальное с правами: выполняет тот, кто ввёл, когда хост разрешил.
    Sender,
}

pub fn scope(name: &str) -> Scope {
    match name.to_lowercase().as_str() {
        "op" | "deop" | "console" | "gamerule" => Scope::Admin,
        "time" | "tick" | "speed" | "weather" => Scope::Host,
        "give" | "effect" | "gamemode" | "kill" | "tp" => Scope::Players,
        n if find(n).is_some_and(|c| c.free) => Scope::Local,
        _ => Scope::Sender,
    }
}

/// Номер аргумента с игроком (`/tp` разбирает `net::ops` сам). `None` — команда только про себя.
pub fn target_arg(name: &str, args: &[&str]) -> Option<usize> {
    match name.to_lowercase().as_str() {
        "give" => Some(0),
        "effect" => Some(1),
        "kill" if !args.is_empty() => Some(0),
        "gamemode" if args.len() >= 2 => Some(1),
        _ => None,
    }
}

// ---------- разбор ----------

/// Ник в команде: пробелы — `_`, иначе слова разъедутся по аргументам.
pub fn nick_word(nick: &str) -> String {
    nick.replace(' ', "_")
}

/// Слово команды называет этого игрока (без учёта регистра, `_` вместо пробелов).
pub fn same_nick(word: &str, nick: &str) -> bool {
    nick_word(nick).to_lowercase() == word.to_lowercase()
}

/// Выбор вида `@x` из списка или ошибка.
pub fn selector(t: &str) -> Result<&'static str, String> {
    SELECTORS.iter().find(|s| s.0.eq_ignore_ascii_case(t)).map(|s| s.0).ok_or_else(|| format!("Неизвестный выбор игроков: {t}. Можно: @s, @p, @a, @e, @r"))
}

/// Кому, когда команда выполняется у себя: выбор, свой ник или старое `Player` — это сам игрок.
/// Других игроков сюда не приводят: в сети хост заменяет их на `@s` у каждого выбранного.
pub fn target(t: &str) -> Result<(), String> {
    if t.starts_with('@') {
        return selector(t).map(|_| ());
    }
    if t.eq_ignore_ascii_case(PLAYER) || same_nick(t, &crate::net::my_nick()) { Ok(()) } else { Err(format!("Игрок не найден: {t}")) }
}

/// Игрок в мире для `resolve`: номер, ник и где он (если известно).
#[derive(Clone, Debug)]
pub struct Someone {
    pub id: u32,
    pub nick: String,
    pub at: Option<Vec3>,
}

/// Кого выбирает слово `t` для игрока `me` (хост, по всем игрокам `all`). `roll` — для `@r`.
/// Ник не путается с выбором: выбор всегда начинается с `@`, а `@` в нике не бывает слова целиком.
pub fn resolve(t: &str, me: u32, all: &[Someone], roll: u64) -> Result<Vec<u32>, String> {
    if !t.starts_with('@') {
        return all.iter().find(|p| same_nick(t, &p.nick)).map(|p| vec![p.id]).ok_or_else(|| format!("Игрока нет в мире: {t}"));
    }
    match selector(t)? {
        "@s" => Ok(vec![me]),
        "@a" | "@e" => {
            let ids: Vec<u32> = all.iter().map(|p| p.id).collect();
            if ids.is_empty() { Err("В мире нет игроков".into()) } else { Ok(ids) }
        }
        "@r" if !all.is_empty() => Ok(vec![all[(roll % all.len() as u64) as usize].id]),
        "@r" => Err("В мире нет игроков".into()),
        _ => {
            // @p: ближайший другой; один в мире — сам.
            let others: Vec<&Someone> = all.iter().filter(|p| p.id != me).collect();
            if others.is_empty() {
                return Ok(vec![me]);
            }
            let here = all.iter().find(|p| p.id == me).and_then(|p| p.at).ok_or("Неизвестно, где ты: ближайшего не найти")?;
            others
                .iter()
                .filter_map(|p| Some((p.id, p.at?.distance_squared(here))))
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(id, _)| vec![id])
                .ok_or_else(|| "Другие игроки ещё не появились в мире".into())
        }
    }
}

/// `/give <кому> <предмет> [сколько]`.
pub fn give(args: &[&str]) -> Result<(Item, u32), String> {
    let (who, item, n) = match args {
        [w, i] => (*w, *i, "1"),
        [w, i, n] => (*w, *i, *n),
        _ => return Err(usage("give")),
    };
    target(who)?;
    let item = Item::from_id(&item.to_lowercase()).ok_or_else(|| format!("Неизвестный предмет: {item}"))?;
    match n.parse() {
        Ok(n @ 1..=9999) => Ok((item, n)),
        _ => Err(format!("Неверное количество: {n} (1-9999)")),
    }
}

/// `/gamemode <режим> [кто]`.
pub fn gamemode(args: &[&str]) -> Result<Mode, String> {
    let m = match args {
        [m] => m,
        [m, who] => {
            target(who)?;
            m
        }
        _ => return Err(usage("gamemode")),
    };
    MODES.iter().find(|x| x.0.eq_ignore_ascii_case(m)).map(|x| x.1).ok_or_else(|| format!("Неизвестный режим: {m}"))
}

#[derive(Debug, PartialEq)]
pub enum TimeCmd {
    Set(f32),
    Query,
}

pub fn time(args: &[&str]) -> Result<TimeCmd, String> {
    match args {
        ["query"] => Ok(TimeCmd::Query),
        ["set", t] => {
            let named = TIMES.iter().find(|x| x.0.eq_ignore_ascii_case(t)).map(|x| x.1);
            let secs = named.or_else(|| number(t).filter(|s| (0.0..CYCLE_SECS).contains(s)));
            secs.map(TimeCmd::Set).ok_or_else(|| format!("Неизвестное время: {t}"))
        }
        _ => Err(usage("time")),
    }
}

#[derive(Debug, PartialEq)]
pub enum TickCmd {
    Run(f32),
    Step(f32),
    Freeze,
    Unfreeze,
}

/// Самый длинный `/tick run` и `step`, суток.
const MAX_DAYS: f32 = 100.0;

pub fn tick(args: &[&str]) -> Result<TickCmd, String> {
    match args {
        ["freeze"] => Ok(TickCmd::Freeze),
        ["unfreeze"] => Ok(TickCmd::Unfreeze),
        ["run", t] => span(t).map(TickCmd::Run),
        ["step", t] => span(t).map(TickCmd::Step),
        _ => Err(usage("tick")),
    }
}

/// Промежуток игрового времени: `1d` — сутки, `5min`, `30sec`.
fn span(t: &str) -> Result<f32, String> {
    let low = t.to_lowercase();
    let cut = low.find(|c: char| c.is_alphabetic()).unwrap_or(low.len());
    let unit = match &low[cut..] {
        "d" => Some(CYCLE_SECS),
        "min" | "m" => Some(60.0),
        "sec" | "s" => Some(1.0),
        _ => None,
    };
    let secs = unit.zip(number(&low[..cut])).map(|(u, n)| u * n);
    secs.filter(|s| *s > 0.0 && *s <= MAX_DAYS * CYCLE_SECS).ok_or_else(|| format!("Неверное время: {t} (пример: 1d, 5min, 30sec)"))
}

fn number(t: &str) -> Option<f32> {
    t.replace(',', ".").parse().ok().filter(|n: &f32| n.is_finite())
}

/// `/tp [кто] x y z`, `~` — от себя; имя игрока вместо координат — к нему. `None` вместо y — по земле.
pub fn tp(args: &[&str], me: Vec3) -> Result<(f32, Option<f32>, f32), String> {
    let rest = match args {
        [who, r @ ..] if target(who).is_ok() => r,
        all => all,
    };
    let axis = |t: &str, base: f32| match t.strip_prefix('~') {
        Some("") => Ok(base),
        Some(d) => number(d).map(|d| base + d).ok_or_else(|| format!("Неверная координата: {t}")),
        None => number(t).ok_or_else(|| format!("Неверная координата: {t}")),
    };
    match rest {
        [x, y, z] => Ok((axis(x, me.x)?, Some(axis(y, me.y)?), axis(z, me.z)?)),
        [x, z] => Ok((axis(x, me.x)?, None, axis(z, me.z)?)),
        [who] if target(who).is_ok() => Ok((me.x, Some(me.y), me.z)),
        [] if args.len() == 1 => Ok((me.x, Some(me.y), me.z)),
        _ => Err(usage("tp")),
    }
}

/// Координаты в тексте сообщения: первые три числа подряд («встретимся на -49 350 34»,
/// «Шахта: 12 30 -7, 40 м»). Запятая между числами — разделитель, дробная часть через точку.
pub fn coords_in(text: &str) -> Option<Vec3> {
    let mut run: Vec<f32> = Vec::new();
    for w in text.split(|c: char| c.is_whitespace() || c == ',' || c == ';' || c == ':') {
        let w = w.trim_matches(|c: char| matches!(c, '(' | ')' | '[' | ']' | '"' | '«' | '»' | '!' | '?'));
        let w = w.strip_suffix('.').unwrap_or(w);
        if w.is_empty() {
            continue;
        }
        match w.parse::<f32>().ok().filter(|n| n.is_finite()) {
            Some(n) => {
                run.push(n);
                if run.len() == 3 {
                    return Some(Vec3::new(run[0], run[1], run[2]));
                }
            }
            None => run.clear(),
        }
    }
    None
}

/// /tp без координат: самое новое из последних трёх сообщений чата, где есть координаты
/// (решение пользователя 2026-12-04). `lines` — по порядку, новые в конце.
pub fn coords_from_chat<'a>(lines: impl DoubleEndedIterator<Item = &'a str>) -> Option<Vec3> {
    lines.rev().take(3).find_map(coords_in)
}

/// `/effect give <кто> <эффект> [секунды]`, `/effect clear <кто> [эффект]`.
#[derive(Debug, PartialEq)]
pub enum EffectCmd {
    Give(&'static str, f32),
    Clear(Option<&'static str>),
}

pub fn effect(args: &[&str]) -> Result<EffectCmd, String> {
    let known = |id: &str| crate::effects::EFFECT_IDS.iter().copied().find(|e| e.eq_ignore_ascii_case(id)).ok_or_else(|| format!("Неизвестный эффект: {id}. Можно: {}", crate::effects::EFFECT_IDS.join(", ")));
    match args {
        ["give", who, id] => {
            target(who)?;
            Ok(EffectCmd::Give(known(id)?, 60.0))
        }
        ["give", who, id, secs] => {
            target(who)?;
            let s = number(secs).filter(|s| *s > 0.0 && *s <= 86_400.0).ok_or_else(|| format!("Неверное время: {secs}"))?;
            Ok(EffectCmd::Give(known(id)?, s))
        }
        ["clear", who] => target(who).map(|_| EffectCmd::Clear(None)),
        ["clear", who, id] => {
            target(who)?;
            Ok(EffectCmd::Clear(Some(known(id)?)))
        }
        _ => Err(usage("effect")),
    }
}

pub fn usage(name: &str) -> String {
    let c = find(name).map(|c| c.args).unwrap_or_default();
    format!("Неполная команда: /{name} {c}")
}

// ---------- подсказки ----------

/// Подсказка: что вставить и пояснение (у выбора игроков).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hint {
    pub text: String,
    pub note: &'static str,
}

impl From<&str> for Hint {
    fn from(s: &str) -> Self {
        Hint { text: s.to_string(), note: "" }
    }
}

/// Игроки для подсказок: ники тех, кто сейчас в мире, потом выбор с пояснениями.
fn who(nicks: &[String]) -> Vec<Hint> {
    let names = nicks.iter().map(|n| Hint { text: nick_word(n), note: "" });
    names.chain(SELECTORS.iter().map(|(s, note)| Hint { text: s.to_string(), note })).collect()
}

/// Слово — игрок: ник из списка, выбор или старое `Player`.
fn is_who(w: &str, nicks: &[String]) -> bool {
    w.starts_with('@') || w.eq_ignore_ascii_case(PLAYER) || nicks.iter().any(|n| same_nick(w, n))
}

/// Что можно написать следующим словом.
fn options(name: &str, prev: &[&str], nicks: &[String]) -> Vec<Hint> {
    let plain = |v: Vec<&str>| -> Vec<Hint> { v.into_iter().map(Hint::from).collect() };
    let list = |l: &[&str]| -> Vec<Hint> { l.iter().copied().map(Hint::from).collect() };
    match (name, prev) {
        ("give", []) => who(nicks),
        ("give", [_]) => plain(Item::all().into_iter().map(Item::id).collect()),
        ("give", [_, _]) => list(&["1", "16", "64", "128"]),
        ("gamemode", []) => plain(MODES.iter().map(|m| m.0).collect()),
        ("gamemode", [_]) => who(nicks),
        ("op" | "deop", []) => who(nicks),
        ("console", []) => list(&["player", "general"]),
        ("gamerule", []) => crate::rules::GAMERULES.iter().map(|(n, note)| Hint { text: n.to_string(), note }).collect(),
        ("gamerule", [rule]) => list(crate::rules::rule_values(rule)),
        ("time", []) => list(&["set", "query"]),
        ("time", ["set"]) => plain(TIMES.iter().map(|t| t.0).collect()),
        ("tick", []) => list(&["run", "step", "freeze", "unfreeze"]),
        ("tick", ["run"]) => list(&["1d", "2d", "30sec"]),
        ("tick", ["step"]) => list(&["1d", "2d", "3d"]),
        ("weather", []) => list(WEATHER),
        ("summon", []) => list(&["nugget", "living"]),
        ("summon", ["nugget"]) => plain(crate::camp::ore::Mineral::ALL.into_iter().map(|m| m.id()).collect()),
        ("summon", ["living"]) => plain(
            crate::critters::SUMMON_NAMES
                .into_iter()
                .chain(crate::fishing::species::Species::ALL.into_iter().map(|s| s.info().id))
                .chain(["ram"])
                .collect(),
        ),
        ("locate", []) => list(&["biome", "structure"]),
        ("locate", ["biome"]) => list(crate::locate::BIOMES),
        ("locate", ["structure"]) => list(crate::locate::STRUCTURES),
        ("effect", []) => list(&["give", "clear"]),
        ("effect", [_]) => who(nicks),
        ("effect", [_, _]) => list(crate::effects::EFFECT_IDS),
        ("effect", ["give", _, _]) => list(&["30", "60", "300"]),
        ("place", []) => plain(crate::structures::sites::Kind::ALL.into_iter().map(|k| k.id()).chain(["workbench", "furnace"]).collect()),
        ("place", ["abandoned_mine"]) => list(&["1", "2"]),
        ("locate", ["structure", "abandoned_mine"]) => list(&["1", "2"]),
        ("kick" | "ban" | "kill", []) => who(nicks),
        ("tp", []) => [who(nicks), list(&["~ ~ ~"])].concat(),
        ("tp", [w]) if is_who(w, nicks) => [list(&["~ ~ ~"]), who(nicks)].concat(),
        _ => vec![],
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct Hints {
    /// С какого байта строки заменять.
    pub from: usize,
    pub list: Vec<Hint>,
}

/// Подсказки для последнего слова строки `/...`. Сначала те, что начинаются так же, потом с ним внутри.
/// `nicks` — кто сейчас в мире (в одиночной игре — свой ник).
pub fn hints(input: &str, nicks: &[String]) -> Hints {
    let Some(body) = input.strip_prefix('/') else {
        return Hints::default();
    };
    let from = input.rfind(' ').map_or(1, |i| i + 1);
    let word = input[from..].to_lowercase();
    let all: Vec<Hint> = if from == 1 {
        COMMANDS.iter().map(|c| Hint::from(c.name)).collect()
    } else {
        let mut prev = body[..from - 1].split_whitespace();
        let name = prev.next().unwrap_or_default().to_lowercase();
        let prev: Vec<String> = prev.map(str::to_lowercase).collect();
        options(&name, &prev.iter().map(String::as_str).collect::<Vec<_>>(), nicks)
    };
    let low = |h: &Hint| h.text.to_lowercase();
    let (mut list, rest): (Vec<Hint>, Vec<Hint>) = all.into_iter().partition(|h| low(h).starts_with(&word));
    list.extend(rest.into_iter().filter(|h| low(h).contains(&word)));
    Hints { from, list }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn give_wants_player_and_real_item() {
        assert_eq!(give(&["@s", "wood", "64"]), Ok((Item::Wood, 64)));
        assert_eq!(give(&["player", "CAMPFIRE"]), Ok((Item::Campfire, 1)));
        assert!(give(&["@s", "nosuch"]).unwrap_err().contains("nosuch"));
        assert!(give(&["wood", "5"]).unwrap_err().contains("wood"), "без игрока нельзя");
        assert!(give(&["@s"]).is_err() && give(&["@s", "wood", "0"]).is_err() && give(&["@s", "wood", "x"]).is_err());
    }

    #[test]
    fn times_and_modes() {
        assert_eq!(time(&["set", "Midnight"]), Ok(TimeCmd::Set(1500.0)));
        assert_eq!(time(&["set", "600"]), Ok(TimeCmd::Set(600.0)));
        assert!(time(&["set", "lunch"]).is_err() && time(&["night"]).is_err() && time(&["set", "9999"]).is_err());
        assert!(TIMES.windows(2).all(|w| w[0].1 < w[1].1));
        assert_eq!(gamemode(&["player_0"]), Ok(Mode::Spectator));
        assert!(gamemode(&["god"]).is_err());
    }

    #[test]
    fn tick_spans() {
        assert_eq!(tick(&["run", "2d"]), Ok(TickCmd::Run(3600.0)));
        assert_eq!(tick(&["run", "30sec"]), Ok(TickCmd::Run(30.0)));
        assert_eq!(tick(&["step", "0.5d"]), Ok(TickCmd::Step(900.0)));
        assert_eq!(tick(&["freeze"]), Ok(TickCmd::Freeze));
        for bad in ["d", "-1d", "5", "1y", "999d", "день"] {
            assert!(tick(&["step", bad]).is_err(), "{bad}");
        }
    }

    #[test]
    fn tp_relative() {
        let me = Vec3::new(10.0, 20.0, 30.0);
        assert_eq!(tp(&["~", "~5", "~-1"], me), Ok((10.0, Some(25.0), 29.0)));
        assert_eq!(tp(&["@s", "0", "0", "0"], me), Ok((0.0, Some(0.0), 0.0)));
        assert_eq!(tp(&["1", "2"], me), Ok((1.0, None, 2.0)));
        assert!(tp(&["a", "b", "c"], me).is_err());
    }

    #[test]
    fn coords_are_read_from_chat() {
        assert_eq!(coords_in("Привет, встретимся на -49 350 34"), Some(Vec3::new(-49.0, 350.0, 34.0)));
        assert_eq!(coords_in("Шахта: 12 30 -7, 40 м. Метка на карте"), Some(Vec3::new(12.0, 30.0, -7.0)));
        assert_eq!(coords_in("Ты здесь: 1.5 2.0 -3.25"), Some(Vec3::new(1.5, 2.0, -3.25)));
        assert_eq!(coords_in("у меня 2 яблока и 3 груши"), None);
        let chat = ["Ты: 1 2 3", "Ты: старое 4 5 6", "Ты: новое 7 8 9", "Ты: привет"];
        assert_eq!(coords_from_chat(chat.iter().copied()), Some(Vec3::new(7.0, 8.0, 9.0)));
        let chat = ["Ты: 1 2 3", "a", "b", "c"];
        assert_eq!(coords_from_chat(chat.iter().copied()), None, "только последние три сообщения");
    }

    #[test]
    fn effect_args() {
        assert_eq!(effect(&["give", "@s", "nausea"]), Ok(EffectCmd::Give("nausea", 60.0)));
        assert_eq!(effect(&["give", "Player", "SPEED", "30"]), Ok(EffectCmd::Give("speed", 30.0)));
        assert_eq!(effect(&["clear", "@s"]), Ok(EffectCmd::Clear(None)));
        assert_eq!(effect(&["clear", "@s", "luck"]), Ok(EffectCmd::Clear(Some("luck"))));
        assert!(effect(&["give", "@s", "fly"]).is_err() && effect(&["give", "nobody", "speed"]).is_err() && effect(&["nausea"]).is_err());
    }

    fn texts(h: &Hints) -> Vec<&str> {
        h.list.iter().map(|h| h.text.as_str()).collect()
    }

    #[test]
    fn hints_follow_the_words() {
        let me = ["Сергей".to_string()];
        let all = hints("/", &me);
        assert_eq!((all.from, all.list.len()), (1, COMMANDS.len()));
        assert_eq!(texts(&hints("/gi", &me)), ["give"]);
        assert!(texts(&hints("/give ", &me)).contains(&"@s"));
        assert_eq!(texts(&hints("/give @", &me)), ["@s", "@p", "@a", "@e", "@r"]);
        let items = hints("/give @s tor", &me);
        assert_eq!((items.from, items.list[0].text.as_str()), (9, "torch"));
        assert!(texts(&hints("/give @s fish", &me)).contains(&"cookedfish"));
        assert_eq!(texts(&hints("/time set mid", &me)), ["midnight"]);
        assert_eq!(texts(&hints("/tick step ", &me)), ["1d", "2d", "3d"]);
        assert!(hints("/nosuch ", &me).list.is_empty() && hints("привет", &me).list.is_empty());
    }

    #[test]
    fn hints_show_real_nicks_and_explain_selectors() {
        let nicks = ["Bob".to_string(), "Ann Lee".to_string()];
        let all = hints("/give ", &nicks);
        let h = texts(&all);
        assert_eq!(&h[..2], ["Bob", "Ann_Lee"], "ники тех, кто в мире, а не «Player»");
        assert!(!h.contains(&PLAYER));
        let p = hints("/give @p", &nicks);
        assert!(p.list[0].note.contains("ближайший"), "у выбора есть пояснение");
        assert_eq!(texts(&hints("/op b", &nicks)), ["Bob"]);
        assert_eq!(texts(&hints("/tp ann_lee ", &nicks))[0], "~ ~ ~", "ник с пробелом узнаётся");
        assert_eq!(texts(&hints("/console ", &nicks)), ["player", "general"]);
        assert_eq!(texts(&hints("/gamerule fr", &nicks)), ["friendlyFire"]);
        assert_eq!(texts(&hints("/gamerule friendlyfire ", &nicks)), ["true", "false"]);
        // Ушёл — пропал из подсказок.
        assert!(!texts(&hints("/give ", &nicks[..1])).contains(&"Ann_Lee"));
    }

    fn someone(id: u32, nick: &str, x: f32) -> Someone {
        Someone { id, nick: nick.into(), at: Some(Vec3::new(x, 0.0, 0.0)) }
    }

    #[test]
    fn selectors_resolve_on_the_host() {
        let all = [someone(0, "Host", 0.0), someone(3, "Bob", 50.0), someone(5, "Ann Lee", 10.0)];
        assert_eq!(resolve("@s", 3, &all, 0), Ok(vec![3]));
        assert_eq!(resolve("@a", 3, &all, 0), Ok(vec![0, 3, 5]));
        assert_eq!(resolve("@E", 3, &all, 0), Ok(vec![0, 3, 5]));
        assert_eq!(resolve("@p", 0, &all, 0), Ok(vec![5]), "ближайший другой");
        assert_eq!(resolve("@p", 3, &all, 0), Ok(vec![5]));
        assert_eq!(resolve("@r", 0, &all, 4), Ok(vec![3]));
        assert_eq!(resolve("bob", 0, &all, 0), Ok(vec![3]));
        assert_eq!(resolve("ann_lee", 0, &all, 0), Ok(vec![5]));
        assert!(resolve("Carl", 0, &all, 0).unwrap_err().contains("Carl"));
        assert!(resolve("@x", 0, &all, 0).unwrap_err().contains("@x"));
        // Один в мире: @p — сам. Пусто — понятная ошибка.
        assert_eq!(resolve("@p", 0, &all[..1], 0), Ok(vec![0]));
        assert!(resolve("@a", 0, &[], 0).is_err() && resolve("@r", 0, &[], 0).is_err());
        // Другие есть, но ещё без положения.
        let fresh = [someone(0, "Host", 0.0), Someone { id: 1, nick: "New".into(), at: None }];
        assert!(resolve("@p", 0, &fresh, 0).is_err());
    }

    #[test]
    fn scopes_and_target_args() {
        assert_eq!(scope("OP"), Scope::Admin);
        assert_eq!(scope("time"), Scope::Host);
        assert_eq!(scope("give"), Scope::Players);
        assert_eq!(scope("help"), Scope::Local);
        assert_eq!(scope("summon"), Scope::Sender);
        assert_eq!(scope("vein"), Scope::Sender, "отладочные — тоже с правами");
        assert_eq!(target_arg("give", &["Bob", "wood"]), Some(0));
        assert_eq!(target_arg("effect", &["give", "Bob", "speed"]), Some(1));
        assert_eq!((target_arg("gamemode", &["creative"]), target_arg("gamemode", &["creative", "Bob"])), (None, Some(1)));
        assert_eq!((target_arg("kill", &[]), target_arg("kill", &["Bob"])), (None, Some(0)));
        assert_eq!(gamemode(&["creative", "@s"]), Ok(Mode::Creative));
        assert!(gamemode(&["creative", "@x"]).is_err());
    }

    #[test]
    fn commands_are_sorted_and_lowercase() {
        assert!(COMMANDS.windows(2).all(|w| w[0].name < w[1].name));
        assert!(find("LAN").is_some());
    }
}
