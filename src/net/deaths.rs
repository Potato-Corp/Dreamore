//! Сообщения о смерти и вход/выход игроков в чате (Prerelease 4.2, этап 6).
//!
//! - Умер — сам игрок узнаёт первым (`death_system::PlayerDied`). Причина — последний урон
//!   (`survival::LastHit`), убийца — последний ударивший игрок (`pvp::LastAttacker`, не старше `BY_FOR`).
//!   Причины нет (команда, `/kill`) — «Unknown», придумывать её нельзя.
//! - Решает хост (`host_died`): одна смерть игрока не чаще `GAP` с (без повторов), стиль — правило мира
//!   `deathMessages` (`rules::DeathStyle`), выкл. — ничего. Хост рассылает `Msg::Death` со случайным
//!   `roll`, и все показывают одну и ту же строку.
//! - Строка собирается по-русски (`text`), язык игрока делает автоперевод чата (`lang`, шаблоны `{}` в
//!   `en.txt`): каждый видит её на своём языке, а выбор строки у всех один.
//! - Стили: Serious — тревожные строки снов, Normal — просто что случилось, Funny — обычные, но через
//!   раз шутка (`FUNNY_EVERY`).
//! - Цвета строк чата: вход `JOIN`, выход `LEAVE`, смерть `DEATH`.
//! - Без сети ничего не пишет: в одиночной игре смерть показывает терминал.

use super::{Net, Peers, transport::Server, wire::Msg};
use crate::rules::DeathStyle;
use crate::survival::{DamageCause, LastHit};
use bevy::prelude::*;
use std::collections::HashMap;

pub const JOIN: Color = Color::srgb(0.47, 0.95, 0.52);
pub const LEAVE: Color = Color::srgb(1.0, 0.66, 0.36);
pub const DEATH: Color = Color::srgb(0.96, 0.46, 0.46);

/// Хост: смерть одного игрока не чаще, с.
const GAP: f64 = 3.0;
/// Удар игрока старше — убийцей не считается.
const BY_FOR: f64 = 15.0;
/// Funny: шутка, когда `roll / 7 % FUNNY_EVERY == 0`.
const FUNNY_EVERY: u32 = 2;

/// От чего умер, как идёт по сети.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Cause {
    Unknown,
    Fall,
    CaveIn,
    Hunger,
    Drown,
    Sulfur,
    Kevin,
    RamFish,
    Bee,
    Hamster,
    Player,
    Creature,
}

impl Cause {
    const ALL: [Cause; 12] = [
        Cause::Unknown,
        Cause::Fall,
        Cause::CaveIn,
        Cause::Hunger,
        Cause::Drown,
        Cause::Sulfur,
        Cause::Kevin,
        Cause::RamFish,
        Cause::Bee,
        Cause::Hamster,
        Cause::Player,
        Cause::Creature,
    ];

    pub fn from_code(c: u8) -> Cause {
        Self::ALL.get(c as usize).copied().unwrap_or(Cause::Unknown)
    }

    pub fn from_damage(c: Option<DamageCause>) -> Cause {
        match c {
            Some(DamageCause::Fall) => Cause::Fall,
            Some(DamageCause::CaveIn) => Cause::CaveIn,
            Some(DamageCause::Starvation) => Cause::Hunger,
            Some(DamageCause::Suffocation) => Cause::Drown,
            Some(DamageCause::Sulfur) => Cause::Sulfur,
            Some(DamageCause::Kevin) => Cause::Kevin,
            Some(DamageCause::RamFish) => Cause::RamFish,
            Some(DamageCause::Bee) => Cause::Bee,
            Some(DamageCause::Hamster) => Cause::Hamster,
            Some(DamageCause::Player) => Cause::Player,
            Some(DamageCause::OneShot) => Cause::Creature,
            Some(DamageCause::Other) | None => Cause::Unknown,
        }
    }
}

/// Строки: (обычные, тревожные, шутки). Первый `{}` — кто умер, второй — кто ударил (только `Player`).
fn pools(c: Cause) -> (&'static [&'static str], &'static [&'static str], &'static [&'static str]) {
    match c {
        Cause::Unknown => (
            &["{} умирает"],
            &["{} растворяется во сне", "Сигнал от {} больше не приходит"],
            &["{} решает, что на сегодня хватит", "{} выходит из чата жизни"],
        ),
        Cause::Fall => (
            &["{} разбивается при падении"],
            &["Земля поднимается навстречу {}", "{} падает и больше не просыпается"],
            &["{} проверяет гравитацию. Работает", "{} забывает, что не умеет летать"],
        ),
        Cause::CaveIn => (
            &["{} попадает под обвал"],
            &["Камень закрывает {} от света", "Шахта забирает {} себе"],
            &["{} находит слишком много камня сразу", "Шахта обнимает {} слишком крепко"],
        ),
        Cause::Hunger => (
            &["{} умирает от голода"],
            &["Пустота внутри {} становится тише всего", "{} засыпает и больше не видит снов"],
            &["{} забывает пообедать. Навсегда", "{} садится на слишком строгую диету"],
        ),
        Cause::Drown => (
            &["{} задыхается"],
            &["Последний вдох {} остаётся под водой", "Тишина заполняет лёгкие {}"],
            &["{} пытается дышать водой", "{} не успевает отрастить жабры"],
        ),
        Cause::Sulfur => (
            &["{} задыхается в серном ручье"],
            &["Жёлтый туман укрывает {}", "Сера запоминает {}"],
            &["{} принимает серную ванну", "{} пахнет тухлыми яйцами. Уже не важно"],
        ),
        Cause::Kevin => (
            &["Кевин съедает {}"],
            &["Песок шевелится, и {} больше нет", "Дюны поглощают {}"],
            &["{} знакомится с Кевином поближе", "Кевин благодарит {} за обед"],
        ),
        Cause::RamFish => (
            &["Рыба-таран добивает {}"],
            &["Что-то в темноте туннеля находит {}", "Вода смыкается над {}"],
            &["{} проигрывает спор с рыбой", "Рыба-таран не уступает дорогу {}"],
        ),
        Cause::Bee => (
            &["Пчёлы зажаливают {}"],
            &["Гул улья — последнее, что слышит {}", "Пчёлы уносят сон {}"],
            &["{} узнаёт, зачем пчёлам жало", "{} выбирает не тот цветок"],
        ),
        Cause::Hamster => (
            &["{} зря трогает хомячка"],
            &["Маленькие глаза смотрят, как исчезает {}", "{} нарушает договор с хомячками"],
            &["Хомячок 1, {} 0", "{} недооценивает хомячка"],
        ),
        Cause::Player => (
            &["{} падает от руки {}"],
            &["Сон {} обрывает {}", "{} больше не видит снов. Последним был {}"],
            &["{} получает урок от {}", "{} не успевает договориться с {}"],
        ),
        Cause::Creature => (
            &["{} погибает от существа"],
            &["Что-то находит {} раньше", "Сон {} заканчивается чужими шагами"],
            &["{} слишком громко ходит", "Кто-то съедает {} целиком"],
        ),
    }
}

/// Строка о смерти по-русски (её переводит автоперевод чата). Удар игрока без известного
/// убийцы — как неизвестная причина: не выдумываем.
pub fn text(style: DeathStyle, cause: Cause, victim: &str, killer: Option<&str>, roll: u32) -> Option<String> {
    let cause = if cause == Cause::Player && killer.is_none() { Cause::Unknown } else { cause };
    let (normal, serious, funny) = pools(cause);
    let pool = match style {
        DeathStyle::Off => return None,
        DeathStyle::Normal => normal,
        DeathStyle::Serious => serious,
        DeathStyle::Funny if (roll / 7).is_multiple_of(FUNNY_EVERY) => funny,
        DeathStyle::Funny => normal,
    };
    let line = pool[roll as usize % pool.len()];
    let mut out = line.replacen("{}", victim, 1);
    if let Some(k) = killer {
        out = out.replacen("{}", k, 1);
    }
    Some(out)
}

pub struct DeathsPlugin;

impl Plugin for DeathsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<HostDeaths>()
            .add_message::<MyDeath>()
            .add_systems(Update, report.after(crate::survival::SurvivalSystems));
    }
}

/// Своя смерть для сети: хост засчитывает сразу, гость шлёт хосту (`net::tick`).
#[derive(Message, Clone, Copy, Debug)]
pub struct MyDeath {
    pub cause: u8,
    pub by: Option<u32>,
}

/// Хост: когда последний раз засчитана смерть каждого игрока (реальное время).
#[derive(Resource, Default)]
struct HostDeaths(HashMap<u32, f64>);

fn report(
    mut died: MessageReader<crate::death_system::PlayerDied>,
    net: Res<Net>,
    last: Res<LastHit>,
    attacker: Res<super::pvp::LastAttacker>,
    time: Res<Time<Real>>,
    mut out: MessageWriter<MyDeath>,
) {
    if died.read().count() == 0 || !net.active() {
        return;
    }
    let cause = Cause::from_damage(last.0);
    let now = time.elapsed_secs_f64();
    let by = attacker.0.filter(|(_, t)| now - t < BY_FOR).map(|(id, _)| id).filter(|_| cause == Cause::Player);
    out.write(MyDeath { cause: cause as u8, by });
}

/// Хост: игрок `victim` умер.
pub fn host_died(world: &mut World, server: &Server, victim: u32, cause: u8, by: Option<u32>) {
    let now = world.resource::<Time<Real>>().elapsed_secs_f64();
    let peers = world.resource::<Peers>();
    if !peers.list.contains_key(&victim) {
        return;
    }
    // Убийца — только живой игрок мира и не сам умерший.
    let by = by.filter(|b| *b != victim && peers.list.contains_key(b));
    let mut seen = world.resource_mut::<HostDeaths>();
    if seen.0.get(&victim).is_some_and(|t| now - t < GAP) {
        return;
    }
    seen.0.insert(victim, now);
    let style = world.resource::<crate::save::Slot>().0.as_ref().map_or(DeathStyle::Normal, |m| m.game.deaths);
    if style == DeathStyle::Off {
        return;
    }
    let roll = roll(now, victim);
    let msg = Msg::Death { victim, cause: Cause::from_code(cause) as u8, by, style: style as u8, roll };
    server.broadcast(&msg, None);
    show(world, victim, cause, by, style as u8, roll);
}

/// Случайное число без своего генератора: время и номер игрока, перемешанные.
fn roll(now: f64, victim: u32) -> u32 {
    let mut x = (now * 1000.0) as u64 ^ (u64::from(victim) << 32) ^ 0x9E37_79B9_7F4A_7C15;
    x ^= x >> 33;
    x = x.wrapping_mul(0xFF51_AFD7_ED55_8CCD);
    x ^= x >> 33;
    x as u32
}

/// Показать смерть в чате (у хоста и у каждого гостя по `Msg::Death`).
pub fn show(world: &mut World, victim: u32, cause: u8, by: Option<u32>, style: u8, roll: u32) {
    let peers = world.resource::<Peers>();
    let Some(name) = peers.nick(victim).map(str::to_string) else { return };
    let killer = by.and_then(|b| peers.nick(b)).map(str::to_string);
    let style = DeathStyle::ALL.get(style as usize).copied().unwrap_or_default();
    if let Some(line) = text(style, Cause::from_code(cause), &name, killer.as_deref(), roll) {
        let now = world.resource::<Time>().elapsed_secs();
        world.resource_mut::<crate::chat::ChatState>().tinted(line, now, DEATH);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_cause_has_lines_with_one_victim_slot() {
        for c in Cause::ALL {
            assert_eq!(Cause::from_code(c as u8), c);
            let (n, s, f) = pools(c);
            for line in n.iter().chain(s).chain(f) {
                let slots = line.matches("{}").count();
                assert_eq!(slots, if c == Cause::Player { 2 } else { 1 }, "{line}");
            }
        }
        assert_eq!(Cause::from_code(200), Cause::Unknown);
    }

    #[test]
    fn styles_pick_their_pools() {
        assert_eq!(text(DeathStyle::Off, Cause::Fall, "Bob", None, 0), None);
        assert_eq!(text(DeathStyle::Normal, Cause::Fall, "Bob", None, 5).unwrap(), "Bob разбивается при падении");
        let serious = text(DeathStyle::Serious, Cause::Fall, "Bob", None, 1).unwrap();
        assert!(pools(Cause::Fall).1.iter().any(|l| l.replacen("{}", "Bob", 1) == serious));
        // Funny: через раз шутка, иначе обычная строка.
        let joke = text(DeathStyle::Funny, Cause::Fall, "Bob", None, 0).unwrap();
        assert!(pools(Cause::Fall).2.iter().any(|l| l.replacen("{}", "Bob", 1) == joke));
        assert_eq!(text(DeathStyle::Funny, Cause::Fall, "Bob", None, 7).unwrap(), "Bob разбивается при падении");
    }

    #[test]
    fn player_kill_names_both_and_unknown_killer_is_not_invented() {
        assert_eq!(text(DeathStyle::Normal, Cause::Player, "Bob", Some("Ann"), 0).unwrap(), "Bob падает от руки Ann");
        assert_eq!(text(DeathStyle::Normal, Cause::Player, "Bob", None, 0).unwrap(), "Bob умирает");
        assert_eq!(Cause::from_damage(None), Cause::Unknown);
        assert_eq!(Cause::from_damage(Some(DamageCause::Other)), Cause::Unknown);
    }

    #[test]
    fn every_line_has_english() {
        for c in Cause::ALL {
            let (n, s, f) = pools(c);
            for line in n.iter().chain(s).chain(f) {
                let filled = line.replacen("{}", "Bob", 1).replacen("{}", "Ann", 1);
                assert!(crate::lang::has_en(&filled), "нет перевода: {line}");
            }
        }
        for l in ["Bob снова в мире", "Bob зашёл в мир", "Bob вышел из мира"] {
            assert!(crate::lang::has_en(l), "{l}");
        }
    }

    #[test]
    fn same_roll_same_line_and_rolls_vary() {
        assert_eq!(text(DeathStyle::Serious, Cause::Kevin, "A", None, 3), text(DeathStyle::Serious, Cause::Kevin, "A", None, 3));
        let rolls: std::collections::HashSet<u32> = (0..20).map(|i| roll(i as f64 * 0.37, 1) % 2).collect();
        assert_eq!(rolls.len(), 2);
    }
}
