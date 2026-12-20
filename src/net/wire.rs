//! Протокол: сообщения и их упаковка. Кадр = длина (4 байта, little-endian) + сообщение в RON (UTF-8).
//! Меняешь сообщения — подними `VERSION`: клиент другой версии получает `Reject`.

use serde::{Deserialize, Serialize};
use std::io::{self, Read};

/// Версия протокола. Разные версии друг к другу не подключаются.
pub const VERSION: u32 = 24;
/// Порт по умолчанию (TCP).
pub const DEFAULT_PORT: u16 = 47_310;
/// Больше кадр не бывает: снимок мира с раскопками — единицы мегабайт.
pub const MAX_FRAME: usize = 64 << 20;
/// Длина ника и сообщения чата в символах.
pub const MAX_NICK: usize = 16;
pub const MAX_CHAT: usize = 200;

/// Игрок в сети: номер (у хоста 0) и ник.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PeerInfo {
    pub id: u32,
    pub nick: String,
    /// Свой скин игрока (`look::Skin`), `None` — вид по нику.
    #[serde(default)]
    pub skin: Option<super::look::Skin>,
    /// Выбранное лицо (`face`).
    #[serde(default)]
    pub face: u8,
}

/// Положение игрока: ступни, поворот головы, присед и режим движения. Из этого и сглаженной
/// скорости у получателя собирается вся поза тела (`body`), кости по сети не идут.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
pub struct Pose {
    pub pos: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    /// Присед 0..1 (`rules::Crouch::k`, уже плавный).
    #[serde(default)]
    pub crouch: f32,
    #[serde(default)]
    pub mode: Mode,
    /// Предмет в руке: код `visible::held_code` (хэш id предмета), 0 — рука пустая.
    #[serde(default)]
    pub held: u32,
    /// Материалы частей этого предмета (`Mods::parts`): без них деревянная коса у всех была железной.
    #[serde(default)]
    pub parts: [u8; 3],
    /// Игрок в паузе (Esc или настройки): над ним значок паузы.
    #[serde(default)]
    pub paused: bool,
    /// Счётчик ударов (по кругу): сменился — фигура машет рукой.
    #[serde(default)]
    pub swing: u8,
    /// Вибрация шагов по песку (`dunes::seismo::Vibration::value`): по ней Кевин хоста слышит гостя.
    #[serde(default)]
    pub vib: f32,
    /// Часы отправителя (с) в момент снимка: получатель раскладывает положения по времени снятия,
    /// а не прихода (TCP приносит их пачками). 0 — старый клиент, тогда по времени прихода.
    #[serde(default)]
    pub t: f64,
    /// Летит в креативе (`rules::Fly`): фигура наклоняется по ходу полёта.
    #[serde(default)]
    pub fly: bool,
    /// Счётчик заметных ударов по игроку (по кругу): сменился — фигура вздрагивает и мигает.
    #[serde(default)]
    pub hurt: u8,
    /// Игрок умер (до возрождения): фигура падает и растворяется.
    #[serde(default)]
    pub dead: bool,
    /// Поплавок в воде или в полёте (Update 6.1, этап 5): другие видят поплавок и леску. `None` — смотан.
    #[serde(default)]
    pub bobber: Option<[f32; 3]>,
    /// Натяжение лески 0..1 (рыба на крючке): поплавок притоплен, леска прямее.
    #[serde(default)]
    pub tug: f32,
}

/// Как игрок движется: от этого поза ног и рук.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Ground,
    /// Прыжок, падение, полёт в креативе.
    Air,
    Swim,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum Msg {
    /// Клиент → хост, первым сообщением.
    Hello {
        version: u32,
        nick: String,
        #[serde(default)]
        skin: Option<super::look::Skin>,
        #[serde(default)]
        face: u8,
    },
    /// Хост → клиент: твой номер и ник (хост мог добавить цифру к повтору), зерно и снимок мира
    /// (текст сохранения без личных вещей хоста), кто уже в мире, где хост.
    Welcome { you: u32, nick: String, seed: u32, world: String, players: Vec<PeerInfo>, host_pose: Pose },
    /// Хост → клиент: не пустили, причина для игрока.
    Reject { reason: String },
    Joined(PeerInfo),
    /// Хост → всем: тот же игрок вернулся (переподключение): прежний заход убран тихо (`Left` с `quiet`).
    Rejoined(PeerInfo),
    /// Игрок вышел. `quiet` — без строки в чат (переподключение, сразу придёт `Rejoined`).
    Left {
        id: u32,
        #[serde(default)]
        quiet: bool,
    },
    /// Положение. Клиент шлёт своё (id хост подменяет на настоящий), хост рассылает всех.
    State { id: u32, pose: Pose },
    /// Замер задержки: отвечают `Pong` с тем же числом.
    Ping { t: u64 },
    Pong { t: u64 },
    /// Хост → всем: задержка каждого игрока до хоста в мс (у хоста 0). Нет в списке — неизвестна.
    Pings(Vec<(u32, u32)>),
    /// Хост → всем: время суток (`DayCycle::time`).
    Time { t: f32 },
    /// Чат. Клиент шлёт свой текст (id подменяется), хост рассылает всем по порядку.
    Chat { id: u32, text: String },
    /// Вежливый выход.
    Bye,
    /// Проверка туннеля (`playit`): первым сообщением нового соединения вместо `Hello`.
    /// Хост отвечает `ProbeOk` с тем же числом и закрывает соединение; игроком это не считается.
    Probe { nonce: u64 },
    ProbeOk { nonce: u64 },
    /// Изменения мира (`world_sync`). Клиент шлёт свои, хост применяет и рассылает остальным.
    World(Vec<Change>),
    /// Предметы на земле и корзины (`sync_drops`): гость шлёт своё и просьбы, хост — итог.
    Drops(Vec<super::sync_drops::DropEv>),
    /// Хост → гость: животные рядом с ним (`sync_critters`) — новые, пропавшие, положения, Кевин.
    Critters(CritterFrame),
    /// Гость → хост: ударил животное с этим номером (`sync_critters`).
    CritterHit { id: u32 },
    /// Гость → хост: команда с правами (без `/`). Хост проверяет права сам (`ops`).
    Cmd { text: String },
    /// Хост → игрок: выполни у себя (права проверены, игрок заменён на `@s`), `by` — кто ввёл.
    Exec { text: String, by: String },
    /// Хост → игрок: строки в его чат (ответ на команду, права).
    Reply { lines: Vec<String> },
    /// Хост → всем: правила мира после `/gamerule` (режим игры у каждого свой и не входит).
    GameRules { cheats: bool, difficulty: u8, game: crate::rules::GameRules },
    /// Игрок → хост: ударил игрока `target` (`pvp`). Хост проверяет `friendlyFire`.
    Hit { target: u32, amount: f32 },
    /// Хост → игрок: тебя ударил `by` (`pvp`).
    Hurt { by: u32, amount: f32 },
    /// Игрок → хост: я умер (`deaths::Cause` числом, кто ударил последним — если игрок).
    Died { cause: u8, by: Option<u32> },
    /// Хост → всем: сообщение о смерти (`deaths`). Текст собирает каждый на своём языке по `roll`.
    Death { victim: u32, cause: u8, by: Option<u32>, style: u8, roll: u32 },
    /// Скин сменился (`skin_editor`). Клиент шлёт свой (id подменяется), хост рассылает остальным.
    Skin { id: u32, skin: Option<super::look::Skin> },
    /// Лицо сменилось (`face`), так же, как `Skin`.
    Face { id: u32, face: u8 },
}

/// Животные для одного гостя за такт (`sync_critters`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct CritterFrame {
    pub new: Vec<CritterNew>,
    pub gone: Vec<u32>,
    pub poses: Vec<CritterPose>,
    /// Кевин хоста, пока он есть.
    pub kevin: Option<KevinPose>,
}

/// Новое животное: вид (`sync_critters::kind_code`), внешность (`critters::Look`), масштаб и где оно.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct CritterNew {
    pub kind: u8,
    pub look: u32,
    pub scale: f32,
    pub pose: CritterPose,
}

/// Положение животного, сжато: место в см, поворот (рыскание, тангаж, крен) в мрад, скорость в см/с,
/// состояние для анимации (`critters::NetAnim`).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct CritterPose {
    pub id: u32,
    pub p: [i32; 3],
    pub r: [i16; 3],
    pub s: i16,
    pub a: u8,
}

/// Голова Кевина (`dunes::kevin::ai::Head`), пасть, хлыст и идёт ли бросок.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
pub struct KevinPose {
    pub p: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub speed: f32,
    pub mouth: f32,
    pub whip: f32,
    pub attack: bool,
}

/// Одно изменение общего мира. Шлётся итог (глубина, маска), а не удар: повтор безвреден.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum Change {
    /// Узел рельефа: глубина от природной высоты (минус — насыпь), от лопаты ли.
    Ground { x: i32, z: i32, depth: f32, shaped: bool },
    /// Срублено или разбито: ключ плана природы (`nature::plan_key`).
    Gone(u64),
    /// Глыба с отбитыми кусками: ключ плана и маска оставшихся.
    Mask(u64, u32),
    /// Шахта: раскопка или обвал (центр, радиус, засыпано).
    Mine { at: [f32; 3], r: f32, fill: bool },
    /// Выбитый рудный камень (номер `OreRock::idx`).
    Ore(u32),
    /// Постройка из блоков: действие с сеткой (`building::grid::Op`). `op`: 0 — поставить часть
    /// (`block`, `mask`, `orient`), 1 — снять (октант в `mask`), 2 — открыть или закрыть дверь.
    Build { op: u8, cell: [i32; 3], block: String, mask: u8, orient: u16 },
    /// Станция (`craft::Placed`: верстак, печь, сундук, факел, крепь…) появилась: предмет, точка, поворот,
    /// содержимое (клетка и стопка строкой `save::stack_text`).
    Place { item: String, at: [f32; 3], yaw: f32, store: Vec<(u8, String)> },
    /// Станцию убрали (ищется по предмету и точке).
    Unplace { item: String, at: [f32; 3] },
    /// Поменялись клетки сундука (камеры Облучателя): клетка, что было, что стало (стопка строкой).
    /// Хост принимает клетку гостя, только если у него там лежит то же «что было» (иначе `StoreUndo`).
    Store { item: String, at: [f32; 3], slots: Vec<(u8, Option<String>, Option<String>)> },
    /// Хост → гостю: его правка клетки не принята (кто-то успел раньше). Гость кладёт в клетку `now`
    /// и возвращает себе разницу: отдаёт `was` (взятое), получает обратно `tried` (положенное).
    StoreUndo { item: String, at: [f32; 3], slot: u8, was: Option<String>, tried: Option<String>, now: Option<String> },
    /// Подводный туннель (`cave: false`) или заброшенная шахта (`true`): вынут шар камня с центром `at`.
    Cave { old: bool, at: [f32; 3] },
    /// Скошен стог (номер `camp::Haystack::k`, `camp::LAMP_GONE` — фонарь лагеря снят).
    Hay(u8),
    /// Сундуки этой постройки уже выданы (`structures::Stocked`): у другого игрока второй раз не появятся.
    Stocked(u32),
    /// Лифт шахты едет на остановку (0 — поверхность).
    Lift(u8),
    /// Проигрыватель в точке `at`: какая пластинка стоит и играет ли.
    Table { at: [f32; 3], disc: Option<u8>, play: bool },
    /// Костёр в точке `at`: топливо (с) и что на решётке (клетка, стопка строкой).
    Fire { at: [f32; 3], fuel: f32, slots: Vec<(u8, String)> },
    /// Печь в точке `at` плавит (огонь и свет) или нет.
    Oven { at: [f32; 3], lit: bool },
    /// Скошена трава в круге (x, z, радиус).
    Grass([f32; 3]),
    /// Хост → всем: грядка в клетке (культура или пусто, рост 0..1, влажная ли); `None` — грядки нет.
    Plot { cell: [i32; 2], state: Option<(String, f32, bool)> },
    /// Гость → хосту: вспахать (0), посадить `crop` (1), собрать (2, `extra` — удача косы), полить (3), удобрить (4).
    FarmAsk { cell: [i32; 2], act: u8, crop: String, extra: u32 },
    /// Хост → всем: посаженное дерево в клетке (клён ли, рост 0..1); `None` — его нет.
    Tree { cell: [i32; 2], state: Option<(bool, f32)> },
    /// Гость → хосту: посадить (0), выкопать (1), удобрить (2), срубил взрослое (3). Ответ — `FarmGive`.
    TreeAsk { cell: [i32; 2], act: u8, maple: bool },
    /// Хост → просившему: урожай или возврат семян при отказе (`note` — почему).
    FarmGive { cell: [i32; 2], items: Vec<(String, u32)>, note: String },
    /// Гость → хосту: посадил в ведро хомячка с этим номером (`bucket`).
    HamTake { id: u32 },
    /// Гость → хосту: выпустил хомячка раскраски `coat` (номер в `Coat::ALL`).
    HamPut { at: [f32; 3], coat: u8 },
    /// Серное облако из ведра.
    Cloud { at: [f32; 3] },
    /// Текст голограммы, которую написал игрок (`structures::holo::Texts`).
    HoloText { id: u32, text: String },
}

pub fn encode(msg: &Msg) -> Vec<u8> {
    let body = ron::to_string(msg).unwrap_or_default();
    let mut out = Vec::with_capacity(body.len() + 4);
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(body.as_bytes());
    out
}

#[cfg(test)]
pub fn write_msg(w: &mut impl std::io::Write, msg: &Msg) -> io::Result<()> {
    w.write_all(&encode(msg))
}

/// Читает один кадр. Битый или слишком большой кадр — ошибка (соединение рвётся).
pub fn read_msg(r: &mut impl Read) -> io::Result<Msg> {
    let mut len = [0u8; 4];
    r.read_exact(&mut len)?;
    let len = u32::from_le_bytes(len) as usize;
    if len > MAX_FRAME {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "слишком большой кадр"));
    }
    let mut body = vec![0u8; len];
    r.read_exact(&mut body)?;
    let text = std::str::from_utf8(&body).map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "не UTF-8"))?;
    ron::from_str(text).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))
}

/// Ник для сети: без управляющих символов и краёв, не длиннее `MAX_NICK`. Пустой — «Игрок».
pub fn clean_nick(raw: &str) -> String {
    let s: String = raw.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let s: String = s.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(MAX_NICK).collect();
    if s.is_empty() { "Игрок".into() } else { s }
}

/// Текст чата: одна строка без управляющих символов, не длиннее `MAX_CHAT`. Пустой — `None`.
pub fn clean_chat(raw: &str) -> Option<String> {
    let s: String = raw.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let s: String = s.trim().chars().take(MAX_CHAT).collect();
    (!s.is_empty()).then_some(s)
}

/// Ник, которого ещё нет среди `taken`: к повтору добавляется « 2», « 3»… (без учёта регистра).
pub fn unique_nick(nick: &str, taken: &[&str]) -> String {
    let busy = |n: &str| taken.iter().any(|t| t.to_lowercase() == n.to_lowercase());
    if !busy(nick) {
        return nick.to_string();
    }
    (2..)
        .map(|k| {
            let tail = format!(" {k}");
            let head: String = nick.chars().take(MAX_NICK - tail.chars().count()).collect();
            head + &tail
        })
        .find(|n| !busy(n))
        .unwrap_or_default()
}

/// Адрес из строки игрока: `хост:порт` или просто `хост` (тогда порт по умолчанию).
pub fn with_port(addr: &str) -> String {
    let a = addr.trim();
    // IPv6 в скобках или «хост:порт» — порт уже есть.
    let has_port = match a.rsplit_once(':') {
        Some((h, p)) => p.parse::<u16>().is_ok() && (!h.contains(':') || h.ends_with(']')),
        None => false,
    };
    if has_port { a.to_string() } else { format!("{a}:{DEFAULT_PORT}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_round_trip() {
        let msgs = [
            Msg::Hello { version: VERSION, nick: "Сергей".into(), skin: Some(super::super::look::Skin { hue: 10.0, bright: 0.5, hue2: 220.0 }), face: 4 },
            Msg::Skin { id: 3, skin: None },
            Msg::Face { id: 3, face: 2 },
            Msg::Welcome {
                you: 3,
                nick: "a 2".into(),
                seed: 1545077405,
                world: "dreamore-save 1\nname Мир\n".into(),
                players: vec![PeerInfo { id: 0, nick: "host".into(), skin: None, face: 1 }],
                host_pose: Pose { pos: [1.0, 20.5, -3.25], yaw: 0.5, pitch: -0.1, crouch: 0.0, mode: Mode::Ground, ..Default::default() },
            },
            Msg::State { id: 1, pose: Pose { pos: [0.1, 0.2, 0.3], yaw: 1.0, pitch: 0.0, crouch: 0.75, mode: Mode::Swim, held: 12345, parts: [9, 0, 2], paused: true, swing: 7, vib: 0.25, t: 12.5, fly: true, hurt: 3, dead: true, bobber: Some([4.0, 1.5, -6.0]), tug: 0.5 } },
            Msg::Pings(vec![(0, 0), (1, 42)]),
            Msg::Chat { id: 1, text: "привет \"мир\"".into() },
            Msg::Bye,
            Msg::Probe { nonce: u64::MAX },
            Msg::ProbeOk { nonce: 7 },
            Msg::World(vec![Change::Ground { x: -3, z: 7, depth: 1.25, shaped: true }, Change::Gone(u64::MAX), Change::Mask(5, 0b101), Change::Mine { at: [1.0, -18.0, 2.5], r: -1.5, fill: false }, Change::Ore(200_001), Change::Tree { cell: [2, -3], state: Some((true, 0.5)) }, Change::TreeAsk { cell: [2, -3], act: 1, maple: false }, Change::Plot { cell: [4, -9], state: Some(("wheat".into(), 0.25, true)) }, Change::FarmAsk { cell: [4, -9], act: 1, crop: "radish".into(), extra: 0 }, Change::FarmGive { cell: [4, -9], items: vec![("wheat".into(), 3)], note: String::new() }, Change::HamTake { id: 7 }, Change::HamPut { at: [1.0, 2.0, 3.0], coat: 2 }, Change::Cloud { at: [0.5; 3] }, Change::Build { op: 0, cell: [1, -2, 3], block: "plank".into(), mask: 255, orient: 1 }, Change::Place { item: "chest".into(), at: [1.0, 2.0, 3.0], yaw: 0.5, store: vec![(3, "stone 4 0".into())] }]),
        ];
        let mut buf = Vec::new();
        for m in &msgs {
            write_msg(&mut buf, m).unwrap();
        }
        let mut r = &buf[..];
        for m in &msgs {
            assert_eq!(&read_msg(&mut r).unwrap(), m);
        }
        assert!(read_msg(&mut r).is_err(), "дальше пусто");
    }

    #[test]
    fn pose_without_body_fields_still_reads() {
        // Поля приседа и режима появились во 2-й версии: без них — стоит прямо, на земле.
        let p: Pose = ron::from_str("(pos: (1.0, 2.0, 3.0), yaw: 0.5, pitch: 0.1)").unwrap();
        assert_eq!(p.crouch, 0.0);
        assert_eq!(p.mode, Mode::Ground);
        // Предмет, пауза и взмахи (этап V): без них — пустая рука, в игре.
        assert_eq!((p.held, p.paused, p.swing), (0, false, 0));
    }

    #[test]
    fn bad_frames_are_errors() {
        let mut big = (MAX_FRAME as u32 + 1).to_le_bytes().to_vec();
        big.extend_from_slice(b"xx");
        assert!(read_msg(&mut &big[..]).is_err());
        let mut junk = 5u32.to_le_bytes().to_vec();
        junk.extend_from_slice(b"hello");
        assert!(read_msg(&mut &junk[..]).is_err());
    }

    #[test]
    fn nicks_and_chat_are_cleaned() {
        assert_eq!(clean_nick("  \n "), "Игрок");
        assert_eq!(clean_nick(" a\tb  c "), "a b c");
        assert_eq!(clean_nick("12345678901234567890").chars().count(), MAX_NICK);
        assert_eq!(clean_chat("  "), None);
        assert_eq!(clean_chat("hi\nthere").as_deref(), Some("hi there"));
        assert_eq!(unique_nick("Bob", &["bob"]), "Bob 2");
        assert_eq!(unique_nick("Bob", &["bob", "Bob 2"]), "Bob 3");
        assert_eq!(unique_nick("Ann", &["bob"]), "Ann");
        assert_eq!(unique_nick("1234567890123456", &["1234567890123456"]).chars().count(), MAX_NICK);
    }

    #[test]
    fn ports() {
        assert_eq!(with_port("192.168.1.5"), format!("192.168.1.5:{DEFAULT_PORT}"));
        assert_eq!(with_port(" abc.gl.at.ply.gg:12345 "), "abc.gl.at.ply.gg:12345");
        assert_eq!(with_port("[::1]:5000"), "[::1]:5000");
    }
}
