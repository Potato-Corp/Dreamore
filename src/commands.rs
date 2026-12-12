//! Команды чата: список, разбор аргументов и подсказки. Здесь только чистые функции, выполняет `chat`.

use crate::inventory::Item;
use crate::rules::Mode;
use crate::sky::{CYCLE_SECS, DAY_SECS, NIGHT_SECS};
use bevy::prelude::Vec3;

/// Имя игрока: пока он в мире один.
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
    cmd("effect", "<give|clear> <player> [effect] [seconds]", "наложить или снять эффект"),
    cmd("gamemode", "<mode>", "режим игры"),
    cmd("give", "<player> <item> [count]", "выдать предмет"),
    free("help", "", "список команд"),
    free("join", "<адрес>", "подключиться к миру по сети"),
    later("kick", "<player>", "выгнать"),
    later("kill", "<target>", "убить"),
    free("lan", "[port|stop]", "открыть мир для сети или закрыть"),
    free("leave", "", "отключиться от сети"),
    cmd("locate", "<biome|structure> <name>", "найти биом или постройку"),
    free("net", "", "сеть и игроки с задержкой"),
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
const PLAYERS: &[&str] = &[PLAYER, "@s", "@p", "@a", "@r"];
const TARGETS: &[&str] = &[PLAYER, "@s", "@p", "@a", "@r", "@e"];

pub fn find(name: &str) -> Option<&'static Command> {
    COMMANDS.iter().find(|c| c.name.eq_ignore_ascii_case(name))
}

// ---------- разбор ----------

/// Кому: пока любой выбор, в который попадает игрок, — это он сам.
pub fn target(t: &str) -> Result<(), String> {
    let ok = TARGETS.iter().any(|p| p.eq_ignore_ascii_case(t));
    if ok { Ok(()) } else { Err(format!("Игрок не найден: {t}")) }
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

pub fn gamemode(args: &[&str]) -> Result<Mode, String> {
    let [m] = args else { return Err(usage("gamemode")) };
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

/// Что можно написать следующим словом.
fn options(name: &str, prev: &[&str]) -> Vec<&'static str> {
    let list = |l: &[&'static str]| l.to_vec();
    match (name, prev) {
        ("give", []) => list(TARGETS),
        ("give", [_]) => Item::all().into_iter().map(Item::id).collect(),
        ("give", [_, _]) => list(&["1", "16", "64", "128"]),
        ("gamemode", []) => MODES.iter().map(|m| m.0).collect(),
        ("time", []) => list(&["set", "query"]),
        ("time", ["set"]) => TIMES.iter().map(|t| t.0).collect(),
        ("tick", []) => list(&["run", "step", "freeze", "unfreeze"]),
        ("tick", ["run"]) => list(&["1d", "2d", "30sec"]),
        ("tick", ["step"]) => list(&["1d", "2d", "3d"]),
        ("weather", []) => list(WEATHER),
        ("summon", []) => list(&["nugget", "living"]),
        ("summon", ["nugget"]) => crate::camp::ore::Mineral::ALL.into_iter().map(|m| m.id()).collect(),
        ("summon", ["living"]) => crate::critters::SUMMON_NAMES
            .into_iter()
            .chain(crate::fishing::species::Species::ALL.into_iter().map(|s| s.info().id))
            .chain(["ram"])
            .collect(),
        ("locate", []) => list(&["biome", "structure"]),
        ("locate", ["biome"]) => list(crate::locate::BIOMES),
        ("locate", ["structure"]) => list(crate::locate::STRUCTURES),
        ("effect", []) => list(&["give", "clear"]),
        ("effect", [_]) => list(PLAYERS),
        ("effect", [_, _]) => list(crate::effects::EFFECT_IDS),
        ("effect", ["give", _, _]) => list(&["30", "60", "300"]),
        ("place", []) => crate::structures::sites::Kind::ALL.into_iter().map(|k| k.id()).chain(["workbench", "furnace"]).collect(),
        ("place", ["abandoned_mine"]) => list(&["1", "2"]),
        ("locate", ["structure", "abandoned_mine"]) => list(&["1", "2"]),
        ("kick" | "ban", []) => list(PLAYERS),
        ("kill", []) => list(TARGETS),
        ("tp", []) => [PLAYERS, &["~ ~ ~"]].concat(),
        ("tp", [who]) if target(who).is_ok() => [&["~ ~ ~"], PLAYERS].concat(),
        _ => vec![],
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct Hints {
    /// С какого байта строки заменять.
    pub from: usize,
    pub list: Vec<&'static str>,
}

/// Подсказки для последнего слова строки `/...`. Сначала те, что начинаются так же, потом с ним внутри.
pub fn hints(input: &str) -> Hints {
    let Some(body) = input.strip_prefix('/') else {
        return Hints::default();
    };
    let from = input.rfind(' ').map_or(1, |i| i + 1);
    let word = input[from..].to_lowercase();
    let all = if from == 1 {
        COMMANDS.iter().map(|c| c.name).collect()
    } else {
        let mut prev = body[..from - 1].split_whitespace();
        let name = prev.next().unwrap_or_default().to_lowercase();
        let prev: Vec<String> = prev.map(str::to_lowercase).collect();
        options(&name, &prev.iter().map(String::as_str).collect::<Vec<_>>())
    };
    let low = |s: &str| s.to_lowercase();
    let mut list: Vec<_> = all.iter().copied().filter(|s| low(s).starts_with(&word)).collect();
    list.extend(all.iter().copied().filter(|s| !low(s).starts_with(&word) && low(s).contains(&word)));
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

    #[test]
    fn hints_follow_the_words() {
        let all = hints("/");
        assert_eq!((all.from, all.list.len()), (1, COMMANDS.len()));
        assert_eq!(hints("/gi").list, ["give"]);
        assert!(hints("/give ").list.contains(&"@s"));
        assert_eq!(hints("/give @").list, ["@s", "@p", "@a", "@r", "@e"]);
        let items = hints("/give @s tor");
        assert_eq!((items.from, items.list[0]), (9, "torch"));
        assert!(hints("/give @s fish").list.contains(&"cookedfish"));
        assert_eq!(hints("/time set mid").list, ["midnight"]);
        assert_eq!(hints("/tick step ").list, ["1d", "2d", "3d"]);
        assert!(hints("/nosuch ").list.is_empty() && hints("привет").list.is_empty());
    }

    #[test]
    fn commands_are_sorted_and_lowercase() {
        assert!(COMMANDS.windows(2).all(|w| w[0].name < w[1].name));
        assert!(find("LAN").is_some());
    }
}
