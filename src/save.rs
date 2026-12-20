//! Сохранения. Каждый мир — папка `%APPDATA%\Dreamore\saves\<id>\world.txt` (обычный текст «ключ значение»).
//! В файле: зерно мира, время игры, позиция игрока, инвентарь, выкопанный рельеф, срубленное и
//! разбитое, корзины с уловом, предметы на земле и коллекция рыб. Мир целиком воссоздаётся из зерна,
//! поэтому хранится только то, что игрок изменил.
//! Папку данных можно сменить переменной DREAMORE_DATA (для проверок).

use crate::drops::Dropped;
use crate::fishing::species::Species;
use crate::fishing::{Basket, Fishing, SpawnBasket};
use crate::inventory::{DropItem, Inventory, Item, Notice, SLOTS, Stack};
use crate::menu::{MenuDirty, MenuMsg, Screen};
use crate::nature::NatureEdits;
use crate::player::{MouseCaptured, Player, PlayerCamera};
use crate::sky::DayCycle;
use crate::world::{GroundChanged, chunks_of_node, terrain};
use bevy::ecs::message::Messages;
use bevy::prelude::*;
use std::fs;
use std::path::PathBuf;

/// Как запущена игра: от этого зависят стартовый экран и откуда брать зерно.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Start {
    /// Главное меню (по умолчанию).
    Menu,
    /// Сразу играть в этот сохранённый мир (после перезапуска из меню).
    Load(String),
    /// Сразу играть в новый мир (после перезапуска из меню).
    New,
    /// Режим снимков: без меню и без сохранений.
    Shot,
}

#[derive(Resource, Clone, Debug)]
pub struct Launch {
    pub start: Start,
    /// Зерно, если оно уже известно (иначе `world::pick_seed`).
    pub seed: Option<u32>,
}

impl Launch {
    pub fn from_env() -> Self {
        let env_seed = std::env::var("DREAMORE_SEED")
            .ok()
            .and_then(|s| crate::world::seed_from_text(&s));
        if let Ok(id) = std::env::var("DREAMORE_WORLD")
            && let Some(meta) = read_meta(&id)
        {
            return Self {
                start: Start::Load(id),
                seed: env_seed.or(Some(meta.seed)),
            };
        }
        if std::env::var_os("DREAMORE_NEW").is_some() {
            return Self {
                start: Start::New,
                seed: env_seed,
            };
        }
        // Снимки без мира из сохранения — без меню и без записи.
        if crate::shot::active() {
            return Self {
                start: Start::Shot,
                seed: env_seed,
            };
        }
        // Фон меню — всегда мир `MENU_SEED`; свой мир строится при входе (около секунды).
        let seed = env_seed.or(Some(crate::menu::MENU_SEED));
        Self {
            start: Start::Menu,
            seed,
        }
    }
}

// ---------- Папки ----------

pub fn root() -> PathBuf {
    if let Some(p) = std::env::var_os("DREAMORE_DATA") {
        return PathBuf::from(p);
    }
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Dreamore")
}

fn saves_dir() -> PathBuf {
    root().join("saves")
}

fn world_file(id: &str) -> PathBuf {
    saves_dir().join(id).join("world.txt")
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

// ---------- Описание мира ----------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Meta {
    pub id: String,
    pub name: String,
    pub seed: u32,
    pub created: u64,
    pub saved: u64,
    pub playtime: f32,
    pub rules: crate::rules::Rules,
    /// Стартовый набор мира (0 все, 1 основной, 2 пусто): его же получает гость при первом входе.
    /// `None` — старое сохранение без строки `kit`, см. `Meta::kit`.
    pub kit: Option<u8>,
    /// Операторы мира (`net::ops`): ники в виде слова команды, строчными. Хост — оператор всегда.
    pub ops: Vec<String>,
    /// `/console general`: команды операторов видят все игроки, а не только автор.
    pub console_all: bool,
    /// Правила `/gamerule`, которых нет в `rules`.
    pub game: crate::rules::GameRules,
}

impl Meta {
    /// Набор мира; у старых сохранений — по правилу бонусного лута, как в окне создания.
    pub fn kit(&self) -> u8 {
        self.kit.unwrap_or(u8::from(!self.rules.bonus)).min(2)
    }

    /// Новый мир с этим зерном; название из DREAMORE_NAME или «Мир N» с первым свободным номером.
    pub fn fresh(seed: u32) -> Self {
        let mut m = Self::numbered(seed);
        if let Ok(name) = std::env::var("DREAMORE_NAME")
            && !name.trim().is_empty()
        {
            m.name = name.trim().chars().take(32).collect();
        }
        m
    }

    /// Следующее свободное «Мир N».
    pub fn numbered(seed: u32) -> Self {
        let taken: Vec<u32> = list()
            .iter()
            .filter_map(|m| m.name.strip_prefix("Мир ")?.trim().parse().ok())
            .collect();
        let n = taken.into_iter().max().unwrap_or(0) + 1;
        let now = now_secs();
        Self {
            id: format!("w{now}"),
            name: format!("Мир {n}"),
            seed,
            created: now,
            saved: now,
            playtime: 0.0,
            rules: default(),
            kit: None,
            ops: Vec::new(),
            console_all: false,
            game: default(),
        }
    }
}

/// Читает ключ и значение каждой строки.
fn pairs(text: &str) -> impl Iterator<Item = (&str, &str)> {
    text.lines()
        .filter_map(|l| l.split_once(' ').or(Some((l, ""))))
        .map(|(k, v)| (k.trim(), v.trim()))
        .filter(|(k, _)| !k.is_empty())
}

fn meta_from(text: &str, id: &str) -> Option<Meta> {
    let mut m = Meta {
        id: id.to_string(),
        ..default()
    };
    let mut seed = None;
    for (k, v) in pairs(text) {
        match k {
            "name" => m.name = v.to_string(),
            "seed" => seed = v.parse().ok(),
            "created" => m.created = v.parse().unwrap_or(0),
            "saved" => m.saved = v.parse().unwrap_or(0),
            "playtime" => m.playtime = v.parse().unwrap_or(0.0),
            "rules" => m.rules = crate::rules::Rules::from_text(v),
            "kit" => m.kit = v.parse::<u8>().ok().map(|k| k.min(2)),
            "op" if !v.is_empty() && !m.ops.iter().any(|o| o == v) => m.ops.push(v.to_string()),
            "console" => m.console_all = v == "general",
            "gamerule" => {
                if let Some((name, value)) = v.split_once(' ') {
                    let mut rules = m.rules;
                    let _ = crate::rules::set_rule(name, value.trim(), &mut rules, &mut m.game);
                }
            }
            _ => {}
        }
    }
    m.seed = seed?;
    if m.name.is_empty() {
        m.name = id.to_string();
    }
    Some(m)
}

pub fn read_meta(id: &str) -> Option<Meta> {
    let text = fs::read_to_string(world_file(id)).ok()?;
    meta_from(&text, id)
}

/// Все миры, свежие сверху.
pub fn list() -> Vec<Meta> {
    let mut out: Vec<Meta> = fs::read_dir(saves_dir())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| read_meta(&e.file_name().to_string_lossy()))
        // Копия чужого мира (сеть) — не свой мир.
        .filter(|m| m.id != NET_ID)
        .collect();
    out.sort_by_key(|m| std::cmp::Reverse(m.saved));
    out
}

/// Что найдено в мире (строки `seen`) и открытые клетки таблицы Ларбадора: для прогресса в меню.
pub fn found_in(id: &str) -> (Vec<Item>, Vec<u8>) {
    let text = fs::read_to_string(world_file(id)).unwrap_or_default();
    let (mut items, mut cells) = (Vec::new(), Vec::new());
    for (k, v) in pairs(&text) {
        match k {
            "seen" => items.extend(v.split_whitespace().filter_map(Item::from_id)),
            "larbador" => cells.extend(v.parse::<u8>().ok()),
            _ => {}
        }
    }
    (items, cells)
}

pub fn delete(id: &str) {
    if id.is_empty() || id.contains(['/', '\\', '.']) {
        return;
    }
    let _ = fs::remove_dir_all(saves_dir().join(id));
}

/// Текст сохранения с другим названием (и датой создания, если дана): остальное не трогается.
fn renamed(text: &str, name: &str, created: Option<u64>) -> String {
    let mut named = false;
    let mut out: Vec<String> = text
        .lines()
        .map(|l| match l.split_once(' ').map_or(l, |p| p.0) {
            "name" if !named => {
                named = true;
                format!("name {name}")
            }
            "created" => created.map_or(l.to_string(), |c| format!("created {c}")),
            _ => l.to_string(),
        })
        .collect();
    if !named {
        out.push(format!("name {name}"));
    }
    out.join("\n") + "\n"
}

fn safe_id(id: &str) -> bool {
    !id.is_empty() && !id.contains(['/', '\\', '.'])
}

/// Переименовать мир. Пустое название — оставить старое.
pub fn rename(id: &str, name: &str) {
    let name: String = name.trim().chars().filter(|c| !c.is_control()).take(32).collect();
    if !safe_id(id) || name.is_empty() {
        return;
    }
    if let Ok(text) = fs::read_to_string(world_file(id))
        && let Err(e) = write_file(id, &renamed(&text, &name, None))
    {
        error!("мир {id} не переименован: {e}");
    }
}

/// Название копии: «Мир 1 (2)», «Мир 1 (3)»…; копия копии считается от того же мира.
fn copy_name(name: &str, taken: &[String]) -> String {
    let base = name
        .strip_suffix(')')
        .and_then(|s| s.rsplit_once(" ("))
        .filter(|(b, n)| !b.is_empty() && !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
        .map_or(name, |p| p.0);
    (2u32..)
        .map(|n| {
            let tail = format!(" ({n})");
            let head: String = base.chars().take(32 - tail.chars().count()).collect();
            format!("{}{tail}", head.trim_end())
        })
        .find(|n| !taken.contains(n))
        .unwrap_or_default()
}

/// Скопировать мир целиком под новым номером.
pub fn duplicate(id: &str) {
    if !safe_id(id) {
        return;
    }
    let (Ok(text), Some(meta)) = (fs::read_to_string(world_file(id)), read_meta(id)) else {
        return;
    };
    let taken: Vec<String> = list().into_iter().map(|m| m.name).collect();
    let now = now_secs();
    // Две копии за одну секунду не должны попасть в одну папку.
    let Some(new) = (now..).map(|n| format!("w{n}")).find(|n| !saves_dir().join(n).exists()) else {
        return;
    };
    if let Err(e) = write_file(&new, &renamed(&text, &copy_name(&meta.name, &taken), Some(now))) {
        error!("мир {id} не скопирован: {e}");
    }
}

/// Версия стартовых вещей лагеря (см. `SaveData::camp`).
pub const CAMP_VERSION: u8 = 2;

// ---------- Содержимое сохранения ----------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BasketData {
    pub at: Vec3,
    pub yaw: f32,
    pub fish: Vec<(Species, u32)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SaveData {
    pub meta: Meta,
    pub time: f32,
    pub player: (Vec3, f32, f32),
    /// Клетка, предмет, количество, износ.
    pub slots: Vec<(usize, Stack)>,
    pub off: Option<Stack>,
    pub selected: usize,
    pub dug: Vec<(i32, i32, f32)>,
    /// Узлы, которые поменяла лопата (их склоны — трава или песок, а не земля).
    pub shaped: Vec<(i32, i32)>,
    /// Старые сохранения: номера срубленного в плане на весь мир 512 м (при загрузке переводятся в ключи).
    pub removed: Vec<u32>,
    /// Срубленное и разбитое по ключам плана (`nature::plan_key`).
    pub gone: Vec<u64>,
    /// Глыбы с отбитыми кусками по ключам плана: ключ и маска оставшихся кусков.
    pub masks: Vec<(u64, u32)>,
    pub baskets: Vec<BasketData>,
    pub drops: Vec<(Vec3, Stack)>,
    pub log: Vec<(Species, f32)>,
    /// Поставленные верстаки и печи: предмет, точка, поворот.
    pub placed: Vec<(Item, Vec3, f32)>,
    /// Большие глыбы с отбитыми кусками: номер в плане и маска оставшихся кусков.
    pub pieces: Vec<(u32, u32)>,
    /// Вещи в сундуках: номер постройки в `placed`, клетка, стопка.
    pub chests: Vec<(usize, usize, Stack)>,
    /// Костры: номер постройки в `placed`, когда догорит (по часам `time`, может быть за концом суток), решётка.
    pub fires: Vec<(usize, f32, crate::qol::campfire::Fire)>,
    /// Остаток жара в печах: номер постройки в `placed`, сколько.
    pub heat: Vec<(usize, u32)>,
    /// Версия стартовых вещей лагеря: 0 — не выданы, 1 — старые (с вещами в беседке), 2 — нынешние.
    pub camp: u8,
    /// Шахта: что выкопал игрок и где был обвал (центр, радиус, засыпано), по порядку;
    /// разбитые рудные камни; отбитые куски рудных камней. Старые сохранения (шахта из клеток,
    /// без строки `minever 2`) шахту не переносят: ходы стали другими.
    pub mine_ops: Vec<(Vec3, f32, bool)>,
    /// Раскопки в подводных туннелях (центр, радиус).
    pub sea_digs: Vec<(Vec3, f32)>,
    /// Раскопки в заброшенных шахтах построек (постройка, центр в её осях, радиус).
    pub old_digs: Vec<(u32, Vec3, f32)>,
    pub ore_gone: Vec<u32>,
    pub ore_masks: Vec<(u32, u32)>,
    /// Скошенные стога сена (номера 0 и 1).
    pub hay_gone: Vec<u8>,
    /// Здоровье, голод, кислород (старые сохранения — полные).
    pub vitals: Option<(f32, f32, f32)>,
    pub thirst: Option<f32>,
    /// Опыт игрока (`level`), в старых сохранениях нет — ноль.
    pub xp: u32,
    /// Выданные награды бестиария рыб (`fishing::finds`), биты; в старых сохранениях нет — ноль.
    pub fish_reward: u8,
    /// Маяки мест смерти, до которых ещё не дошли.
    pub beacon: Vec<Vec3>,
    /// Что игрок находил (бестиарии и рецепты) и спрятано ли окно крафта.
    pub seen: Vec<Item>,
    pub craft_hidden: bool,
    /// Закреплённые рецепты.
    pub pins: Vec<Item>,
    /// Открытая карта и метки (в старых сохранениях нет — пусто).
    pub map: Vec<crate::map::data::ChunkSave>,
    pub waypoints: Vec<crate::map::waypoints::Waypoint>,
    /// Изменения подводного мира (`underwater::Changes`), в старых сохранениях нет.
    pub underwater: Vec<String>,
    /// Части построек (`building::save`), в старых сохранениях нет.
    pub building: Vec<String>,
    /// Флаги мёртвой зоны и Кевина (`dunes::save_lines`), в старых сохранениях нет.
    pub dunes: Vec<String>,
    /// Подобранный янтарь (`amber::save_lines`), в старых сохранениях нет.
    pub amber: Vec<String>,
    /// Записи КПК (`pda::save_lines`), в старых сохранениях нет.
    pub pda: Vec<String>,
    /// Открытые клетки таблицы Ларбадора (`larbador::save_lines`), в старых сохранениях нет.
    pub larbador: Vec<String>,
    /// Рынок и бусты торгового автомата (`shop::save_lines`), в старых сохранениях нет.
    pub shop: Vec<String>,
    /// Технический сектор: прочитанные терминалы, люк (`sector::save_lines`), в старых сохранениях нет.
    pub sector: Vec<String>,
    /// Грядки и посевы (`farm::save_lines`), в старых сохранениях нет.
    pub farm: Vec<String>,
    /// Посаженные деревья (`farm::trees::save_lines`).
    pub trees: Vec<String>,
    /// Выданные сундуки построек мира (`structures::save_lines`), в старых сохранениях нет.
    pub structures: Vec<String>,
}

fn species_of(id: &str) -> Option<Species> {
    Species::ALL.into_iter().find(|s| s.info().id == id)
}

/// Стопка строкой: `id количество износ m2,0,1 имя`.
pub(crate) fn stack_text(s: &Stack) -> String {
    format!("{} {} {} {}", s.item.id(), s.count, s.wear, s.mods.to_text())
}

/// Обратно: слова с id. Износа и улучшений в старых сохранениях нет.
pub(crate) fn stack_from(words: &[&str]) -> Option<Stack> {
    let (item, n) = (Item::from_id(words.first()?)?, words.get(1)?.parse::<u32>().ok()?);
    if n == 0 {
        return None;
    }
    let wear = words.get(2).and_then(|w| w.parse::<u16>().ok()).unwrap_or(0);
    let mods = crate::inventory::Mods::from_words(item, words.get(3..).unwrap_or(&[]));
    // Пластинки раньше стакались до 16: не теряем их, лишнее разложит `records::unstack`.
    let cap = if matches!(item, Item::Record(_)) { 16 } else { item.max_stack() };
    let mut s = Stack { mods, ..Stack::new(item, n.min(cap)) };
    s.wear = s.max_wear().map_or(0, |m| wear.min(m.saturating_sub(1)));
    Some(s)
}

impl SaveData {
    pub fn to_text(&self) -> String {
        use std::fmt::Write;
        let m = &self.meta;
        let mut s = String::new();
        let _ = writeln!(s, "dreamore-save 1");
        let _ = writeln!(s, "name {}", m.name.replace('\n', " "));
        let _ = writeln!(s, "seed {}", m.seed);
        let _ = writeln!(s, "created {}", m.created);
        let _ = writeln!(s, "saved {}", m.saved);
        let _ = writeln!(s, "playtime {}", m.playtime);
        let _ = writeln!(s, "rules {}", m.rules.to_text());
        if let Some(k) = m.kit {
            let _ = writeln!(s, "kit {k}");
        }
        for op in &m.ops {
            let _ = writeln!(s, "op {}", op.replace('\n', " "));
        }
        if m.console_all {
            let _ = writeln!(s, "console general");
        }
        let _ = writeln!(s, "gamerule friendlyFire {}", m.game.friendly_fire);
        let _ = writeln!(s, "gamerule doDaylightCycle {}", m.game.daylight);
        let _ = writeln!(s, "gamerule deathMessages {}", m.game.deaths.word());
        let _ = writeln!(s, "time {}", self.time);
        let (p, yaw, pitch) = self.player;
        let _ = writeln!(s, "player {} {} {} {} {}", p.x, p.y, p.z, yaw, pitch);
        let _ = writeln!(s, "selected {}", self.selected);
        for (i, st) in &self.slots {
            let _ = writeln!(s, "slot {i} {}", stack_text(st));
        }
        if let Some(st) = &self.off {
            let _ = writeln!(s, "offhand {}", stack_text(st));
        }
        for (x, z, d) in &self.dug {
            let _ = writeln!(s, "dig {x} {z} {d}");
        }
        for (x, z) in &self.shaped {
            let _ = writeln!(s, "shape {x} {z}");
        }
        for r in &self.removed {
            let _ = writeln!(s, "removed {r}");
        }
        for k in &self.gone {
            let _ = writeln!(s, "gone {k}");
        }
        for (k, m) in &self.masks {
            let _ = writeln!(s, "rockmask {k} {m}");
        }
        for b in &self.baskets {
            let _ = writeln!(s, "basket {} {} {} {}", b.at.x, b.at.y, b.at.z, b.yaw);
            for (sp, n) in &b.fish {
                let _ = writeln!(s, "bfish {} {n}", sp.info().id);
            }
        }
        for (p, st) in &self.drops {
            let _ = writeln!(s, "drop {} {} {} {}", p.x, p.y, p.z, stack_text(st));
        }
        for (sp, mass) in &self.log {
            let _ = writeln!(s, "log {} {mass}", sp.info().id);
        }
        for (i, m) in &self.pieces {
            let _ = writeln!(s, "chunks {i} {m}");
        }
        for (k, (item, p, yaw)) in self.placed.iter().enumerate() {
            let _ = writeln!(s, "placed {} {} {} {} {yaw}", item.id(), p.x, p.y, p.z);
            for (_, i, st) in self.chests.iter().filter(|c| c.0 == k) {
                let _ = writeln!(s, "cslot {i} {}", stack_text(st));
            }
            for (_, n) in self.heat.iter().filter(|h| h.0 == k) {
                let _ = writeln!(s, "heat {n}");
            }
            for (_, end, f) in self.fires.iter().filter(|f| f.0 == k) {
                let _ = writeln!(s, "fire {end}");
                for (i, st) in f.slots.iter().enumerate() {
                    if let Some(st) = st {
                        let _ = writeln!(s, "fslot {i} {} {}", f.cook[i], stack_text(st));
                    }
                }
            }
        }
        if self.camp > 0 {
            let _ = writeln!(s, "camp {}", self.camp);
        }
        let _ = writeln!(s, "minever 4");
        for (p, r, fill) in &self.mine_ops {
            let _ = writeln!(s, "minedig {:.3} {:.3} {:.3} {:.3} {}", p.x, p.y, p.z, r, *fill as u8);
        }
        for (p, r) in &self.sea_digs {
            let _ = writeln!(s, "seadig {:.3} {:.3} {:.3} {:.3}", p.x, p.y, p.z, r);
        }
        for (id, p, r) in &self.old_digs {
            let _ = writeln!(s, "olddig {id} {:.3} {:.3} {:.3} {:.3}", p.x, p.y, p.z, r);
        }
        for i in &self.ore_gone {
            let _ = writeln!(s, "oregone {i}");
        }
        for (i, m) in &self.ore_masks {
            let _ = writeln!(s, "oremask {i} {m}");
        }
        for k in &self.hay_gone {
            let _ = writeln!(s, "haygone {k}");
        }
        if let Some((h, f, o)) = self.vitals {
            let _ = writeln!(s, "vitals {h} {f} {o}");
        }
        if let Some(t) = self.thirst {
            let _ = writeln!(s, "thirst {t}");
        }
        for b in &self.beacon {
            let _ = writeln!(s, "beacon {} {} {}", b.x, b.y, b.z);
        }
        for i in &self.seen {
            let _ = writeln!(s, "seen {}", i.id());
        }
        for i in &self.pins {
            let _ = writeln!(s, "pin {}", i.id());
        }
        if self.craft_hidden {
            let _ = writeln!(s, "crafthidden 1");
        }
        for c in &self.map {
            if let Ok(t) = ron::to_string(c) {
                let _ = writeln!(s, "map {t}");
            }
        }
        for w in &self.waypoints {
            if let Ok(t) = ron::to_string(w) {
                let _ = writeln!(s, "waypoint {t}");
            }
        }
        for l in &self.underwater {
            let _ = writeln!(s, "uw {l}");
        }
        for l in &self.building {
            let _ = writeln!(s, "part {l}");
        }
        for l in &self.dunes {
            let _ = writeln!(s, "dunes {l}");
        }
        for l in &self.pda {
            let _ = writeln!(s, "pda {l}");
        }
        for l in &self.larbador {
            let _ = writeln!(s, "larbador {l}");
        }
        if self.xp > 0 {
            let _ = writeln!(s, "xp {}", self.xp);
        }
        if self.fish_reward > 0 {
            let _ = writeln!(s, "fishreward {}", self.fish_reward);
        }
        for l in &self.shop {
            let _ = writeln!(s, "shop {l}");
        }
        for l in &self.sector {
            let _ = writeln!(s, "sector {l}");
        }
        for l in &self.farm {
            let _ = writeln!(s, "farm {l}");
        }
        for l in &self.trees {
            let _ = writeln!(s, "tree {l}");
        }
        for l in &self.amber {
            let _ = writeln!(s, "amber {l}");
        }
        for l in &self.structures {
            let _ = writeln!(s, "structures {l}");
        }
        s
    }

    pub fn from_text(text: &str, id: &str) -> Option<Self> {
        let mut d = SaveData {
            meta: meta_from(text, id)?,
            ..default()
        };
        let nums = |v: &str| -> Vec<f32> { v.split_whitespace().filter_map(|x| x.parse().ok()).collect() };
        let mut mine_ver = 1;
        for (k, v) in pairs(text) {
            let parts: Vec<&str> = v.split_whitespace().collect();
            match k {
                "time" => d.time = v.parse().unwrap_or(0.0),
                "player" => {
                    if let [x, y, z, yaw, pitch] = nums(v)[..] {
                        d.player = (Vec3::new(x, y, z), yaw, pitch);
                    }
                }
                "selected" => d.selected = v.parse().unwrap_or(0),
                "offhand" => d.off = stack_from(&parts).filter(|s| !s.item.two_handed()),
                "slot" => {
                    if let Some(Ok(i)) = parts.first().map(|i| i.parse::<usize>())
                        && i < SLOTS
                        && let Some(st) = stack_from(&parts[1..])
                    {
                        d.slots.push((i, st));
                    }
                }
                "dig" => {
                    if let [x, z, depth] = parts[..]
                        && let (Ok(x), Ok(z), Ok(depth)) = (x.parse(), z.parse(), depth.parse())
                    {
                        d.dug.push((x, z, depth));
                    }
                }
                "shape" => {
                    if let [x, z] = parts[..]
                        && let (Ok(x), Ok(z)) = (x.parse(), z.parse())
                    {
                        d.shaped.push((x, z));
                    }
                }
                "removed" => d.removed.extend(v.parse::<u32>()),
                "gone" => d.gone.extend(v.parse::<u64>()),
                "rockmask" => {
                    if let [k, m] = parts[..]
                        && let (Ok(k), Ok(m)) = (k.parse(), m.parse())
                    {
                        d.masks.push((k, m));
                    }
                }
                // Старые «pieces» (камни из 3 кусков) не читаем: камни теперь из многих глыб.
                "chunks" => {
                    if let [i, m] = parts[..]
                        && let (Ok(i), Ok(m)) = (i.parse(), m.parse())
                    {
                        d.pieces.push((i, m));
                    }
                }
                "part" => d.building.push(v.to_string()),
                "placed" => {
                    if let [id, x, y, z, yaw] = parts[..]
                        && let Some(item) = Item::from_id(id).filter(|i| i.placeable())
                        && let (Ok(x), Ok(y), Ok(z), Ok(yaw)) = (x.parse(), y.parse(), z.parse(), yaw.parse())
                    {
                        d.placed.push((item, Vec3::new(x, y, z), yaw));
                    }
                }
                "cslot" => {
                    if let Some(Ok(i)) = parts.first().map(|i| i.parse::<usize>())
                        && i < crate::inventory::CHEST_SLOTS
                        && !d.placed.is_empty()
                        && let Some(st) = stack_from(&parts[1..])
                    {
                        d.chests.push((d.placed.len() - 1, i, st));
                    }
                }
                "heat" => {
                    if let (Ok(n), false) = (v.parse::<u32>(), d.placed.is_empty()) {
                        d.heat.push((d.placed.len() - 1, n.min(8)));
                    }
                }
                "fire" => {
                    if let (Ok(end), false) = (v.parse::<f32>(), d.placed.is_empty()) {
                        d.fires.push((d.placed.len() - 1, end, default()));
                    }
                }
                "fslot" => {
                    if let [i, cook, ..] = parts[..]
                        && let (Ok(i), Ok(cook)) = (i.parse::<usize>(), cook.parse::<f32>())
                        && i < crate::inventory::FIRE_SLOTS
                        && let Some((_, _, f)) = d.fires.last_mut()
                        && let Some(st) = stack_from(&parts[2..])
                    {
                        f.slots[i] = Some(Stack { count: 1, ..st });
                        f.cook[i] = cook;
                    }
                }
                "camp" => d.camp = v.trim().parse().unwrap_or(1),
                "minever" => mine_ver = v.trim().parse().unwrap_or(1),
                "minedig" => {
                    if let [x, y, z, r, f] = parts[..]
                        && let (Ok(x), Ok(y), Ok(z), Ok(r)) = (x.parse(), y.parse(), z.parse(), r.parse())
                    {
                        d.mine_ops.push((Vec3::new(x, y, z), r, f == "1"));
                    }
                }
                "seadig" => {
                    if let [x, y, z, r] = parts[..]
                        && let (Ok(x), Ok(y), Ok(z), Ok(r)) = (x.parse(), y.parse(), z.parse(), r.parse())
                    {
                        d.sea_digs.push((Vec3::new(x, y, z), r));
                    }
                }
                "olddig" => {
                    if let [id, x, y, z, r] = parts[..]
                        && let (Ok(id), Ok(x), Ok(y), Ok(z), Ok(r)) = (id.parse(), x.parse(), y.parse(), z.parse(), r.parse())
                    {
                        d.old_digs.push((id, Vec3::new(x, y, z), r));
                    }
                }
                "oregone" => d.ore_gone.extend(v.parse::<u32>()),
                "haygone" => d.hay_gone.extend(v.parse::<u8>()),
                "thirst" => d.thirst = v.parse().ok(),
                "xp" => d.xp = v.parse().unwrap_or(0),
                "fishreward" => d.fish_reward = v.parse().unwrap_or(0),
                "vitals" => {
                    if let [h, f, o] = nums(v)[..] {
                        d.vitals = Some((h, f, o));
                    }
                }
                "beacon" => {
                    if let [x, y, z] = nums(v)[..] {
                        d.beacon.push(Vec3::new(x, y, z));
                    }
                }
                "seen" => d.seen.extend(Item::from_id(v)),
                "pin" => d.pins.extend(Item::from_id(v)),
                "crafthidden" => d.craft_hidden = v == "1",
                "map" => d.map.extend(ron::from_str::<crate::map::data::ChunkSave>(v)),
                "waypoint" => d.waypoints.extend(ron::from_str::<crate::map::waypoints::Waypoint>(v)),
                "uw" => d.underwater.push(v.to_string()),
                "dunes" => d.dunes.push(v.to_string()),
                "pda" => d.pda.push(v.to_string()),
                "larbador" => d.larbador.push(v.to_string()),
                "shop" => d.shop.push(v.to_string()),
                "sector" => d.sector.push(v.to_string()),
                "amber" => d.amber.push(v.to_string()),
                "farm" => d.farm.push(v.to_string()),
                "tree" => d.trees.push(v.to_string()),
                "structures" => d.structures.push(v.to_string()),
                "oremask" => {
                    if let [i, m] = parts[..]
                        && let (Ok(i), Ok(m)) = (i.parse(), m.parse())
                    {
                        d.ore_masks.push((i, m));
                    }
                }
                "basket" => {
                    if let [x, y, z, yaw] = nums(v)[..] {
                        d.baskets.push(BasketData {
                            at: Vec3::new(x, y, z),
                            yaw,
                            fish: Vec::new(),
                        });
                    }
                }
                "bfish" => {
                    if let [id, n] = parts[..]
                        && let (Some(sp), Ok(n), Some(b)) = (species_of(id), n.parse::<u32>(), d.baskets.last_mut())
                    {
                        b.fish.push((sp, n));
                    }
                }
                "drop" => {
                    if parts.len() >= 5
                        && let [x, y, z] = nums(&parts[..3].join(" "))[..]
                        && let Some(st) = stack_from(&parts[3..])
                    {
                        d.drops.push((Vec3::new(x, y, z), st));
                    }
                }
                "log" => {
                    if let [id, mass] = parts[..]
                        && let (Some(sp), Ok(mass)) = (species_of(id), mass.parse())
                    {
                        d.log.push((sp, mass));
                    }
                }
                _ => {}
            }
        }
        // Шахта из клеток (до объёма): номера рудных камней теперь другие.
        if mine_ver < 2 {
            d.ore_gone.clear();
            d.ore_masks.clear();
        }
        // Пещеры (2026-11-24): номера руды другие, ходы и раскопки прежние.
        if mine_ver < 4 {
            d.ore_gone.clear();
            d.ore_masks.clear();
        }
        // Шахта по сетке (2026-11-21): ходы и руда другие — старые раскопки не переносим.
        if mine_ver < 3 {
            d.mine_ops.clear();
            d.ore_gone.clear();
            d.ore_masks.clear();
        }
        Some(d)
    }
}

/// Пишет файл сначала во временный, потом переименовывает: сбой посреди записи не портит сохранение.
fn write_file(id: &str, text: &str) -> std::io::Result<()> {
    let path = world_file(id);
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, text)?;
    fs::rename(&tmp, &path)
}

// ---------- Настройки ----------

#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// Множитель чувствительности мыши.
    pub sensitivity: f32,
    pub autosave: bool,
    /// Размер игрового пикселя в точках экрана (1–4).
    pub pixel: u32,
    /// Показывать руку от первого лица. По умолчанию нет: как у референса, торчит только инструмент.
    pub show_arm: bool,
    /// Esc на экране смерти — выход в меню.
    pub death_esc_quits: bool,
    /// Миникарта: включена, круглая, поворачивается за взглядом, точек на блок, размер (0 — сам).
    pub minimap_enabled: bool,
    pub minimap_round: bool,
    pub minimap_rotate: bool,
    pub minimap_zoom: f32,
    pub minimap_scale: u32,
    /// Автозамена кончившегося в руке (`qol::auto_replace`).
    pub auto_replace: bool,
    /// Обмен рук и использование второй руки.
    pub key_swap: KeyCode,
    pub key_offuse: KeyCode,
    /// Тряска камеры, проценты 0–100 (0 — совсем нет, и при падении тоже).
    pub camera_shake: u32,
    /// Как окно было закрыто в прошлый раз: оконное, развёрнутое или полноэкранное (`window_mode`).
    pub window: WindowState,
    /// Статус в Discord (`discord.rs`).
    pub discord: bool,
    /// Громкость звуков (`sound.rs`), проценты 0–100.
    pub sound: u32,
    /// Общая громкость и громкость музыки (с пластинками), проценты 0–100.
    pub master: u32,
    pub music: u32,
    /// Вертикальная синхронизация.
    pub vsync: bool,
    /// Мышь вверх — взгляд вниз.
    pub invert_y: bool,
    /// Субтитры звуков в правом нижнем углу (`subtitles.rs`). По умолчанию выключены.
    pub subtitles: bool,
    /// Значок «E»: true — экранный (на объекте, растёт при приближении), false — над объектом.
    pub prompt_screen: bool,
    /// Язык интерфейса (`lang`). По умолчанию зависит от сборки.
    pub lang: crate::lang::Lang,
    /// Живой интерфейс: наклоны кнопок и бегущие градиенты (`ui_fx`). По умолчанию включён.
    pub ui_motion: bool,
    /// Свет и тени (`light_fx`).
    pub light: crate::light_fx::Quality,
    /// Предел кадров в секунду (`frame_cap`), 0 — без предела.
    pub fps_limit: u32,
    /// FPS Reducer (`frame_cap`): меньше кадров, когда игрок отошёл или свернул окно.
    pub fps_reducer: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            sensitivity: 1.0,
            autosave: true,
            pixel: 2,
            show_arm: false,
            death_esc_quits: true,
            minimap_enabled: true,
            minimap_round: false,
            minimap_rotate: false,
            minimap_zoom: 1.0,
            minimap_scale: 0,
            auto_replace: true,
            key_swap: KeyCode::KeyF,
            key_offuse: KeyCode::KeyR,
            camera_shake: 100,
            window: WindowState::Windowed,
            discord: true,
            sound: 80,
            master: 100,
            music: 100,
            vsync: true,
            invert_y: false,
            subtitles: false,
            prompt_screen: true,
            lang: crate::lang::Lang::default_for_build(),
            ui_motion: true,
            light: crate::light_fx::Quality::High,
            fps_limit: 0,
            fps_reducer: false,
        }
    }
}

impl Settings {
    /// Множитель громкости звуков с учётом общей (0..1).
    pub fn sfx_volume(&self) -> f32 {
        self.sound as f32 / 100.0 * self.master as f32 / 100.0
    }

    /// Множитель громкости музыки и пластинок с учётом общей (0..1).
    pub fn music_volume(&self) -> f32 {
        self.music as f32 / 100.0 * self.master as f32 / 100.0
    }

    pub fn load() -> Self {
        let s = fs::read_to_string(root().join("settings.txt")).map_or_else(|_| Self::default(), |t| Self::from_text(&t, crate::ui_fx::system_motion()));
        crate::lang::set(s.lang);
        s
    }

    /// Настройки из текста файла. `effects` — включены ли «Эффекты анимации» Windows (нужно старым файлам).
    fn from_text(text: &str, effects: bool) -> Self {
        let mut s = Self::default();
        {
            for (k, v) in pairs(text) {
                match k {
                    "sensitivity" => s.sensitivity = v.parse().unwrap_or(1.0f32).clamp(0.2, 4.0),
                    "autosave" => s.autosave = v != "0",
                    "pixel" => s.pixel = v.parse().unwrap_or(2u32).clamp(1, 4),
                    "arm" => s.show_arm = v == "1",
                    "death_esc" => s.death_esc_quits = v != "0",
                    "minimap" => s.minimap_enabled = v != "0",
                    "minimap_round" => s.minimap_round = v == "1",
                    "minimap_rotate" => s.minimap_rotate = v == "1",
                    "minimap_zoom" => s.minimap_zoom = v.parse().unwrap_or(1.0f32).clamp(0.5, 4.0),
                    "minimap_scale" => s.minimap_scale = v.parse().unwrap_or(0u32).min(4),
                    "auto_replace" => s.auto_replace = v != "0",
                    "key_swap" => s.key_swap = crate::qol::offhand::key_from(v).filter(|k| crate::qol::offhand::bindable(*k)).unwrap_or(s.key_swap),
                    // «intro» — бывшая настройка заставки (убрана по просьбе): старые файлы просто её пропускают.
                    "window" => s.window = WindowState::from_word(v),
                    "discord" => s.discord = v != "0",
                    "sound" => s.sound = v.parse().unwrap_or(80u32).min(100),
                    "camera_shake" => s.camera_shake = v.parse().unwrap_or(100u32).min(100),
                    "master" => s.master = v.parse().unwrap_or(100u32).min(100),
                    "music" => s.music = v.parse().unwrap_or(100u32).min(100),
                    "vsync" => s.vsync = v != "0",
                    "invert_y" => s.invert_y = v == "1",
                    "subtitles" => s.subtitles = v == "1",
                    "prompt_screen" => s.prompt_screen = v != "0",
                    "live_ui" => s.ui_motion = v != "0",
                    // До 0.9.6 начальное значение бралось из «Эффектов анимации» Windows и записывалось как
                    // выбор игрока. Выключено при выключенных эффектах — это не выбор, а то самое значение.
                    "ui_motion" => s.ui_motion = v != "0" || !effects,
                    "fps_reducer" => s.fps_reducer = v == "1",
                    "fps_limit" => s.fps_limit = crate::frame_cap::nearest(v.parse().unwrap_or(0u32)),
                    "light" => s.light = crate::light_fx::Quality::from_word(v).unwrap_or(s.light),
                    "lang" => s.lang = crate::lang::Lang::from_word(v).unwrap_or(s.lang),
                    "key_offuse" => s.key_offuse = crate::qol::offhand::key_from(v).filter(|k| crate::qol::offhand::bindable(*k)).unwrap_or(s.key_offuse),
                    _ => {}
                }
            }
        }
        s
    }

    pub fn store(&self) {
        let _ = fs::create_dir_all(root());
        let _ = fs::write(root().join("settings.txt"), self.to_text());
    }

    fn to_text(self) -> String {
        format!(
            "sensitivity {}\nautosave {}\npixel {}\narm {}\ndeath_esc {}\nminimap {}\nminimap_round {}\nminimap_rotate {}\nminimap_zoom {}\nminimap_scale {}\nauto_replace {}\nkey_swap {}\nkey_offuse {}\ncamera_shake {}\nwindow {}\ndiscord {}\nsound {}\nmaster {}\nmusic {}\nvsync {}\ninvert_y {}\nsubtitles {}\nprompt_screen {}\nlang {}\nlive_ui {}\nlight {}\nfps_limit {}\nfps_reducer {}\n",
            self.sensitivity,
            u8::from(self.autosave),
            self.pixel,
            u8::from(self.show_arm),
            u8::from(self.death_esc_quits),
            u8::from(self.minimap_enabled),
            u8::from(self.minimap_round),
            u8::from(self.minimap_rotate),
            self.minimap_zoom,
            self.minimap_scale,
            u8::from(self.auto_replace),
            crate::qol::offhand::key_letter(self.key_swap),
            crate::qol::offhand::key_letter(self.key_offuse),
            self.camera_shake,
            self.window.word(),
            u8::from(self.discord),
            self.sound,
            self.master,
            self.music,
            u8::from(self.vsync),
            u8::from(self.invert_y),
            u8::from(self.subtitles),
            u8::from(self.prompt_screen),
            self.lang.word(),
            u8::from(self.ui_motion),
            self.light.word(),
            self.fps_limit,
            u8::from(self.fps_reducer)
        )
    }
}

/// Состояние окна между запусками.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowState {
    Windowed,
    Maximized,
    Fullscreen,
}

impl WindowState {
    pub fn word(self) -> &'static str {
        match self {
            Self::Windowed => "windowed",
            Self::Maximized => "maximized",
            Self::Fullscreen => "fullscreen",
        }
    }

    pub fn from_word(v: &str) -> Self {
        match v {
            "maximized" => Self::Maximized,
            "fullscreen" => Self::Fullscreen,
            _ => Self::Windowed,
        }
    }
}

// ---------- Ресурсы и системы ----------

/// Текущий мир: `None` — сохранять некуда (режим снимков, меню).
#[derive(Resource, Default)]
pub struct Slot(pub Option<Meta>);

#[derive(Resource, Default)]
pub struct SaveFlag(pub bool);

/// Загрузить это сохранение, когда мир будет готов.
#[derive(Resource, Default)]
pub struct PendingLoad(pub Option<String>);

/// Настройки нового мира из окна создания.
#[derive(Clone, Debug, PartialEq)]
pub struct NewWorld {
    pub name: String,
    /// Пусто — случайное зерно.
    pub seed: String,
    /// 0 — мало воды, 1 — норма, 2 — много.
    pub water: u8,
    /// 0 утро, 1 день, 2 вечер, 3 ночь.
    pub start: u8,
    /// 0 все инструменты, 1 кирка, топор и удочка, 2 пусто.
    pub kit: u8,
    pub rules: crate::rules::Rules,
    /// Тестовый мир (`testworld`): своё зерно и папка `test`.
    pub test: bool,
    /// Мир патча (`patchworld`): своё зерно и папка `patch`.
    pub patch: bool,
}

impl Default for NewWorld {
    fn default() -> Self {
        Self {
            name: String::new(),
            seed: String::new(),
            water: 1,
            start: 1,
            kit: 0,
            rules: default(),
            test: false,
            patch: false,
        }
    }
}

/// Время суток для начала: утро, день, вечер, ночь (секунды от рассвета).
pub const START_TIMES: [f32; 4] = [90.0, 520.0, 1080.0, 1450.0];

/// Что бывает в бонусном луте: предмет и сколько (от, до).
const BONUS: [(Item, u32, u32); 15] = [
    (Item::Wood, 8, 24),
    (Item::Stone, 6, 16),
    (Item::Bread, 2, 4),
    (Item::Berries, 4, 8),
    (Item::Carrot, 2, 5),
    (Item::BakedPotato, 2, 4),
    (Item::Rope, 2, 5),
    (Item::Fiber, 6, 12),
    (Item::Charcoal, 3, 6),
    (Item::Glass, 1, 3),
    (Item::Lamp, 1, 1),
    (Item::FishingRod, 1, 1),
    (Item::Sword, 1, 1),
    (Item::Scythe, 1, 1),
    (Item::Shovel, 1, 1),
];

/// Бонусный лут: от 2 до 5 разных вещей.
fn bonus_loot(r: &mut crate::nature::models::Rng) -> Vec<(Item, u32)> {
    let mut pool = BONUS.to_vec();
    let n = 2 + (r.next() * 4.0) as usize;
    (0..n.min(5))
        .map(|_| {
            let k = (r.next() * pool.len() as f32) as usize % pool.len();
            let (item, lo, hi) = pool.swap_remove(k);
            (item, lo + (r.next() * (hi - lo + 1) as f32) as u32)
        })
        .collect()
}

/// С чем появляется игрок в новом мире (применяется один раз при первом запуске мира).
#[derive(Resource, Clone, Copy, Debug)]
pub struct NewWorldStart {
    pub time: f32,
    pub kit: u8,
}

impl NewWorldStart {
    pub fn from_env() -> Self {
        let num = |k: &str| std::env::var(k).ok().and_then(|v| v.parse::<u8>().ok());
        Self {
            time: START_TIMES[num("DREAMORE_START").unwrap_or(1).min(3) as usize],
            kit: num("DREAMORE_KIT").unwrap_or(0).min(2),
        }
    }
}

/// Тяжёлые команды меню, которым нужен весь мир.
#[derive(Clone, Debug)]
pub enum Command {
    Load(String),
    /// Тестовый мир: открыть или (если от старой версии) пересоздать (`testworld`).
    Test,
    /// Мир патча: открыть или (если от старой версии) пересоздать (`patchworld`).
    Patch,
    Create(NewWorld),
    Delete(String),
    SaveNow,
    ToTitle,
    Quit,
}

#[derive(Resource, Default)]
pub struct Cmd(pub Option<Command>);

/// Раз в столько секунд автосохранение.
const AUTOSAVE_SECS: f32 = 120.0;

pub struct SavePlugin;

impl Plugin for SavePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SaveFlag>()
            .init_resource::<PendingLoad>()
            .init_resource::<Cmd>()
            // DREAMORE_TEST=1: сразу «Тестовый мир», как кнопка в меню (пересоберёт, если устарел).
            .add_systems(Startup, |mut cmd: ResMut<Cmd>| {
                if !crate::DEV {
                    return;
                }
                if std::env::var_os("DREAMORE_TEST").is_some() {
                    cmd.0 = Some(Command::Test);
                }
                // DREAMORE_PATCH=1: сразу «Мир патча».
                if std::env::var_os("DREAMORE_PATCH").is_some() {
                    cmd.0 = Some(Command::Patch);
                }
            })
            .init_resource::<Fresh>()
            .init_resource::<Busy>()
            .add_systems(
                Update,
                (
                    new_world_cmd,
                    new_world_start,
                    tick,
                    load_system,
                    apply_cmd,
                    close_hook,
                    save_system.after(crate::camp::underground::OreSpawn).after(crate::world::stream::stream_chunks),
                )
                    .chain(),
            )
            .add_systems(Last, (exit_hook, save_system).chain());
    }
}

/// Считает время игры и запускает автосохранение.
fn tick(
    time: Res<Time>,
    screen: Res<Screen>,
    settings: Res<Settings>,
    mut slot: ResMut<Slot>,
    mut flag: ResMut<SaveFlag>,
    mut timer: Local<f32>,
) {
    if *screen != Screen::Playing {
        return;
    }
    let Some(m) = slot.0.as_mut() else {
        return;
    };
    let dt = time.delta_secs();
    m.playtime += dt;
    *timer += dt;
    if *timer >= AUTOSAVE_SECS {
        *timer = 0.0;
        if settings.autosave {
            flag.0 = true;
        }
    }
}

/// Мир игрока на месте: не грузится сохранение, не строится новый мир (терминал создания) и
/// стартовый набор уже выдан. До этого инвентарь чужой (прошлого мира или `Inventory::starter`),
/// и находки, рецепты и записи КПК по нему считать нельзя.
pub fn world_ready(pending: Res<PendingLoad>, start: Option<Res<NewWorldStart>>, death: Res<crate::death_system::DeathState>) -> bool {
    pending.0.is_none() && start.is_none() && !death.booting()
}

/// Первый кадр нового мира: время суток и стартовые вещи из настроек создания.
#[allow(clippy::too_many_arguments)]
fn new_world_start(
    mut commands: Commands,
    start: Option<Res<NewWorldStart>>,
    mut cycle: ResMut<DayCycle>,
    mut inv: ResMut<Inventory>,
    obstacles: Res<crate::nature::Obstacles>,
    mut player: Query<(&mut Player, &mut Transform)>,
    mut kit: MessageWriter<crate::camp::CampKit>,
    (mut vitals, mut beacon): (ResMut<crate::hud::Vitals>, ResMut<crate::death_system::BeaconSpot>),
    (mut seen, mut pda): (ResMut<crate::books::Discovered>, ResMut<crate::pda::Pda>),
) {
    let Some(start) = start else {
        return;
    };
    cycle.time = start.time;
    // Новый мир: всё полное, маяка нет.
    *vitals = crate::hud::Vitals::default();
    beacon.clear();
    // Появляемся на суше, не в воде, не в камне и не в пальме.
    let at = crate::player::find_spawn(&obstacles);
    for (mut p, mut tf) in &mut player {
        p.velocity = Vec3::ZERO;
        tf.translation = at;
    }
    inv.off = None;
    inv.spent.clear();
    inv.slots = [None; SLOTS];
    for (item, n) in kit_items(start.kit, now_nanos()) {
        inv.add(item, n);
    }
    inv.selected = 0;
    // Стартовые вещи игрок не добывал: они найдены, но записи КПК про них («Первая кирка»)
    // открываются молча и прочитанными, без пачки уведомлений при первом входе.
    let given: Vec<Item> = inv.slots.iter().flatten().map(|s| s.item).collect();
    seen.0.extend(given.iter().copied());
    pda.absorb_kit(&given);
    kit.write(crate::camp::CampKit);
    commands.remove_resource::<NewWorldStart>();
}

fn now_nanos() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64)
}

/// Стартовые вещи набора: 0 — кирка, топор и бонусный лут (случайный по `salt`), 1 — кирка и топор,
/// 2 — ничего. Одно место и для создателя мира, и для гостя сети.
pub fn kit_items(kit: u8, salt: u64) -> Vec<(Item, u32)> {
    let mut out = Vec::new();
    if kit < 2 {
        out.push((Item::Pickaxe, 1));
        out.push((Item::Axe, 1));
    }
    if kit == 0 {
        out.extend(bonus_loot(&mut crate::underwater::dice(salt)));
    }
    out
}

/// /newworld [зерно]: то же, что «Создать» в меню (для проверок).
fn new_world_cmd(mut cmds: MessageReader<crate::chat::ChatCommand>, mut cmd: ResMut<Cmd>) {
    for c in cmds.read() {
        if let Some(rest) = c.0.strip_prefix("newworld") {
            cmd.0 = Some(Command::Create(NewWorld {
                seed: rest.trim().to_string(),
                ..default()
            }));
        }
    }
}

fn exit_hook(mut exits: MessageReader<AppExit>, mut flag: ResMut<SaveFlag>) {
    if exits.read().next().is_some() {
        flag.0 = true;
    }
}

/// Крестик окна (Alt+F4): сохранить в этом же кадре. До выхода через `AppExit` дело
/// не доходило: окно закрывалось раньше, и мир откатывался к последнему автосохранению.
fn close_hook(mut closes: MessageReader<bevy::window::WindowCloseRequested>, mut flag: ResMut<SaveFlag>) {
    if closes.read().next().is_some() {
        flag.0 = true;
    }
}

fn save_system(world: &mut World) {
    if std::mem::take(&mut world.resource_mut::<SaveFlag>().0) {
        save_now(world, true);
    }
}

/// Собирает состояние мира и пишет файл. `notify` — показать «Игра сохранена».
pub fn save_now(world: &mut World, notify: bool) -> bool {
    if !matches!(*world.resource::<Screen>(), Screen::Playing | Screen::Pause) {
        return false;
    }
    let Some(mut meta) = world.resource::<Slot>().0.clone() else {
        return false;
    };
    meta.saved = now_secs();
    let data = gather(world, meta);
    let ok = write_file(&data.meta.id, &data.to_text()).is_ok();
    if ok {
        world.resource_mut::<Slot>().0 = Some(data.meta);
    }
    if notify {
        world.resource_mut::<Notice>().0 = Some(if ok { "Игра сохранена" } else { "Не удалось сохранить" }.into());
        world.resource_mut::<MenuMsg>().0 = if ok { "Игра сохранена" } else { "Не удалось сохранить" }.into();
    }
    ok
}

fn gather(world: &mut World, meta: Meta) -> SaveData {
    let time = world.resource::<DayCycle>().time;
    let mut player = (Vec3::ZERO, 0.0, 0.0);
    for (p, tf) in world.query::<(&Player, &Transform)>().iter(world) {
        player = (tf.translation, p.yaw, p.pitch);
    }
    let inv = world.resource::<Inventory>();
    // Вещи на открытой наковальне и у курсора — тоже в инвентарь.
    let mut bag = inv.copy();
    let view = world.resource::<crate::inventory::ChestView>();
    let spare = view.anvil[..2].iter().chain(&view.bench[..9]).flatten().copied();
    for st in spare.chain(world.resource::<crate::inventory::InventoryUi>().cursor) {
        bag.add_stack(st);
    }
    let slots = bag
        .slots
        .iter()
        .enumerate()
        .filter_map(|(i, s)| s.map(|s| (i, s)))
        .collect();
    let (selected, off) = (inv.selected, inv.off);
    // Срубленное и разбитое: по ключам плана, и в загруженных чанках, и в выгруженных.
    let (gone, masks) = crate::world::stream::nature_state(world);
    let baskets = world
        .query::<(&Basket, &Transform)>()
        .iter(world)
        .map(|(b, tf)| BasketData {
            at: tf.translation,
            yaw: tf.rotation.to_euler(EulerRot::YXZ).0,
            fish: b.fish.clone(),
        })
        .collect();
    let drops = world
        .query::<(&Dropped, &Transform)>()
        .iter(world)
        .map(|(d, tf)| (tf.translation, d.stack))
        .collect();
    let log = world
        .resource::<Fishing>()
        .log
        .iter()
        .map(|(s, m)| (*s, *m))
        .collect();
    let mut placed = Vec::new();
    let mut chests = Vec::new();
    let mut fires = Vec::new();
    let mut heat = Vec::new();
    for (p, tf, store, fire, oven, chamber, table) in world
        .query::<(&crate::craft::Placed, &Transform, Option<&crate::craft::ChestStore>, Option<&crate::qol::campfire::Campfire>, Option<&crate::craft::Furnace>, Option<&crate::irradiator::Chamber>, Option<&crate::records::Turntable>)>()
        .iter(world)
    {
        if let Some(st) = store {
            for (i, s) in st.0.iter().enumerate() {
                if let Some(s) = s {
                    chests.push((placed.len(), i, *s));
                }
            }
        }
        // Камера Облучателя — как первые две клетки сундука.
        for (i, s) in chamber.iter().flat_map(|c| c.slots.iter().enumerate()) {
            if let Some(s) = s {
                chests.push((placed.len(), i, *s));
            }
        }
        // Пластинка в проигрывателе — как первая клетка сундука.
        if let Some(n) = table.and_then(|t| t.disc) {
            chests.push((placed.len(), 0, crate::inventory::Stack::new(Item::Record(n), 1)));
        }
        if let Some(f) = oven.filter(|f| f.heat > 0) {
            heat.push((placed.len(), f.heat));
        }
        if let Some(c) = fire {
            fires.push((placed.len(), time + c.fire.fuel, crate::qol::campfire::Fire { fuel: 0.0, ..c.fire.clone() }));
        }
        let yaw = crate::craft::saved_yaw(p.item, tf.rotation);
        placed.push((p.item, tf.translation, yaw));
    }
    let mine = crate::camp::underground::snapshot(world);
    let alive_hay: Vec<u8> = world.query::<&crate::camp::Haystack>().iter(world).map(|h| h.k).collect();
    let lamp = world.query::<&crate::camp::CampLamp>().iter(world).next().is_some();
    let hay_gone = (0..2u8).filter(|k| !alive_hay.contains(k)).chain((!lamp).then_some(crate::camp::LAMP_GONE)).collect();
    let v = *world.resource::<crate::hud::Vitals>();
    let vitals = Some((v.health, v.hunger, v.oxygen));
    let thirst = Some(v.thirst);
    let xp = crate::level::total(world);
    let fish_reward = world.resource::<Fishing>().rewards;
    let beacon = crate::death_system::saved_beacon(world);
    let mut seen: Vec<Item> = world.resource::<crate::books::Discovered>().0.iter().copied().collect();
    seen.sort_by_key(|i| i.id());
    let craft_hidden = world.resource::<crate::books::Books>().craft_hidden;
    let pins = world.resource::<crate::craft::pins::Pins>().0.clone();
    let map = world.resource::<crate::map::data::MapData>().to_save();
    let waypoints = world.resource::<crate::map::waypoints::Waypoints>().0.clone();
    let underwater = crate::underwater::save_lines(world);
    SaveData {
        dunes: crate::dunes::save_lines(world),
        amber: crate::amber::save_lines(world),
        farm: crate::farm::save_lines(world),
        trees: crate::farm::trees::save_lines(world),
        pda: crate::pda::save_lines(world),
        larbador: crate::larbador::save_lines(world),
        shop: crate::shop::save_lines(world),
        sector: crate::sector::save_lines(world),
        structures: crate::structures::save_lines(world),
        building: crate::building::save::lines(),
        underwater,
        map,
        waypoints,
        seen,
        craft_hidden,
        pins,
        vitals,
        thirst,
        xp,
        fish_reward,
        beacon,
        chests,
        fires,
        heat,
        hay_gone,
        camp: CAMP_VERSION,
        mine_ops: mine.ops,
        sea_digs: crate::seacave::digs(),
        old_digs: crate::camp::oldmine::digs(),
        ore_gone: mine.ore_gone,
        ore_masks: mine.ore_masks,
        placed,
        pieces: Vec::new(),
        meta,
        time,
        player,
        slots,
        off,
        selected,
        dug: terrain::dug_snapshot(),
        shaped: terrain::shaped_snapshot(),
        removed: Vec::new(),
        gone,
        masks,
        baskets,
        drops,
        log,
    }
}

fn load_system(world: &mut World) {
    let Some(id) = world.resource_mut::<PendingLoad>().0.take() else {
        return;
    };
    let Some(data) = fs::read_to_string(world_file(&id))
        .ok()
        .and_then(|t| SaveData::from_text(&t, &id))
    else {
        world.resource_mut::<Notice>().0 = Some("Сохранение повреждено".into());
        return;
    };
    apply(world, data);
}

/// Номера построек, которые стоят ровно в другой такой же: до 2026-12-15 станции мира патча и
/// тестового мира при каждом входе ставились заново (19 костров в одной точке). Руками так не
/// поставить. Сундук с другим содержимым — не двойник, его не трогаем.
fn twins(d: &SaveData) -> std::collections::HashSet<usize> {
    let inside = |k: usize| d.chests.iter().filter(move |c| c.0 == k).map(|c| (c.1, c.2));
    let mut seen: std::collections::HashMap<(String, [i32; 3]), Vec<usize>> = default();
    let mut out = std::collections::HashSet::new();
    for (k, (item, at, _)) in d.placed.iter().enumerate() {
        let key = (item.id().to_string(), (*at * 100.0).round().as_ivec3().to_array());
        let same = seen.entry(key).or_default();
        if same.iter().any(|&j| inside(j).eq(inside(k))) {
            out.insert(k);
        } else {
            same.push(k);
        }
    }
    out
}

fn apply(world: &mut World, d: SaveData) {
    let twins = twins(&d);
    if !twins.is_empty() {
        info!("убрано двойников: {}", twins.len());
    }
    world.resource_mut::<DayCycle>().time = d.time;
    // Игрок.
    let (pos, yaw, pitch) = d.player;
    for (mut p, mut tf) in world.query::<(&mut Player, &mut Transform)>().iter_mut(world) {
        p.velocity = Vec3::ZERO;
        p.yaw = yaw;
        p.pitch = pitch;
        tf.translation = pos;
        tf.rotation = Quat::from_rotation_y(yaw);
    }
    for mut tf in world
        .query_filtered::<&mut Transform, With<PlayerCamera>>()
        .iter_mut(world)
    {
        tf.rotation = Quat::from_rotation_x(pitch);
    }
    // Инвентарь.
    {
        let mut inv = world.resource_mut::<Inventory>();
        inv.slots = [None; SLOTS];
        inv.off = d.off;
        inv.spent.clear();
        for (i, st) in &d.slots {
            inv.slots[*i] = Some(*st);
        }
        inv.selected = d.selected.min(crate::inventory::HOTBAR - 1);
    }
    *world.resource_mut::<crate::inventory::ChestView>() = default();
    world.resource_mut::<crate::inventory::InventoryUi>().cursor = None;
    // Найденное: из сохранения плюс то, что лежит у игрока (в старых сохранениях строк `seen` нет).
    {
        let mut seen = world.resource_mut::<crate::books::Discovered>();
        seen.0.clear();
        seen.0.extend(d.seen.iter().copied());
        seen.0.extend(d.slots.iter().map(|s| s.1.item));
        seen.0.extend(d.chests.iter().map(|c| c.2.item));
        seen.0.extend(d.placed.iter().map(|p| p.0));
        seen.0.extend(d.log.iter().map(|l| Item::Fish(l.0)));
        let mut books = world.resource_mut::<crate::books::Books>();
        *books = default();
        books.craft_hidden = d.craft_hidden;
    }
    world.resource_mut::<crate::craft::pins::Pins>().0 = d.pins.clone();
    // Коллекция рыб.
    {
        let mut f = world.resource_mut::<Fishing>();
        f.log.clear();
        for (s, m) in &d.log {
            f.log.insert(*s, *m);
        }
        f.rewards = d.fish_reward;
    }
    // Выкопанное: возвращаем и просим пересобрать рельеф.
    if !d.dug.is_empty() {
        terrain::load_dug(&d.dug);
        terrain::load_shaped(&d.shaped);
        let mut chunks = Vec::new();
        for (x, z, _) in &d.dug {
            chunks_of_node(*x, *z, &mut chunks);
        }
        world.resource_mut::<Messages<GroundChanged>>().write(GroundChanged(chunks));
    }
    // Срубленное и разбитое: ключи плана. Старые номера (план на весь мир 512 м) переводим в ключи.
    {
        let mut edits = NatureEdits::default();
        edits.removed.extend(d.gone.iter().copied());
        edits.masks.extend(d.masks.iter().copied().filter(|(_, m)| *m != 0));
        if !d.removed.is_empty() || !d.pieces.is_empty() {
            let legacy = crate::nature::legacy_plan();
            let key = |i: u32| legacy.get(i as usize).map(|p| p.key);
            edits.removed.extend(d.removed.iter().filter_map(|&i| key(i)));
            edits.masks.extend(d.pieces.iter().filter(|(_, m)| *m != 0).filter_map(|&(i, m)| Some((key(i)?, m))));
        }
        *world.resource_mut::<NatureEdits>() = edits;
        // Уже подгруженные чанки построены без этих правок: строим заново.
        crate::world::stream::reset(world);
    }
    // Корзины и предметы на земле появятся через сообщения.
    for b in d.baskets {
        world.resource_mut::<Messages<SpawnBasket>>().write(SpawnBasket {
            at: b.at,
            yaw: b.yaw,
            fish: b.fish,
        });
    }
    world.resource_mut::<crate::qol::fuel::SavedHeat>().0 = d.heat.iter().filter_map(|(k, n)| Some((d.placed.get(*k)?.1, *n))).collect();
    world.resource_mut::<crate::qol::campfire::SavedFires>().0 = d
        .fires
        .iter()
        .filter(|f| !twins.contains(&f.0))
        .filter_map(|(k, end, f)| Some((d.placed.get(*k)?.1, f.clone().restored(*end, d.time, d.time))))
        .collect();
    for (k, (item, at, yaw)) in d.placed.into_iter().enumerate() {
        if twins.contains(&k) {
            continue;
        }
        // Старые стартовые вещи из беседки убираем: теперь их надо сделать самому.
        // Что лежало в сундуке, высыпается на пол.
        let old_kit = d.camp == 1
            && matches!(item, Item::Workbench | Item::Furnace | Item::Chest)
            && crate::camp::layout::on_deck(at.x, at.z);
        if old_kit {
            for (_, _, st) in d.chests.iter().filter(|c| c.0 == k) {
                world.resource_mut::<Messages<DropItem>>().write(DropItem {
                    stack: *st,
                    at: Some((at + Vec3::Y * 0.6, Vec3::ZERO)),
                    calm: true,
                });
            }
            continue;
        }
        let store = matches!(item, Item::Chest | Item::RecordPlayer | Item::Irradiator | Item::Projector).then(|| {
            let mut slots = [None; crate::inventory::CHEST_SLOTS];
            for (_, i, st) in d.chests.iter().filter(|c| c.0 == k) {
                slots[*i] = Some(*st);
            }
            slots
        });
        world
            .resource_mut::<Messages<crate::craft::SpawnPlaced>>()
            .write(crate::craft::SpawnPlaced { item, at, yaw, store });
    }
    if d.camp == 0 {
        world.resource_mut::<Messages<crate::camp::CampKit>>().write(crate::camp::CampKit);
    }
    crate::camp::remove_haystacks(world, &d.hay_gone);
    {
        let mut v = world.resource_mut::<crate::hud::Vitals>();
        v.thirst = d.thirst.unwrap_or(v.max_thirst);
        v.stamina = v.max_stamina;
        let (h, f, o) = d.vitals.unwrap_or((v.max_health, v.max_hunger, v.max_oxygen));
        // Сохранились мёртвым (выход во время смерти) — появляемся живым.
        v.health = if h <= 0.0 { v.max_health } else { h.min(v.max_health) };
        v.hunger = f.clamp(0.0, v.max_hunger);
        v.oxygen = o.clamp(0.0, v.max_oxygen);
    }
    let beacon = !d.beacon.is_empty();
    crate::death_system::restore_beacon(world, d.beacon);
    crate::map::load(world, d.map, d.waypoints, beacon);
    crate::underwater::load(world, &d.underwater);
    crate::dunes::load(world, &d.dunes);
    crate::pda::load(world, &d.pda);
    crate::larbador::load(world, &d.larbador);
    crate::shop::load(world, &d.shop);
    crate::level::load(world, d.xp);
    crate::sector::load(world, &d.sector);
    crate::amber::load(world, &d.amber);
    crate::farm::load(world, &d.farm);
    crate::farm::trees::load(world, &d.trees);
    crate::structures::load(world, &d.structures);
    crate::building::reset(world);
    crate::building::save::load(&d.building);
    // Трава внутри загруженных построек пропадает.
    let grass: Vec<IVec2> = crate::building::grid::with(|g| {
        let mut v: Vec<IVec2> = Vec::new();
        // Чанк построек (14,4 м) меньше чанка травы (32 м): хватает четырёх углов.
        let side = crate::building::grid::CHUNK as f32 * crate::building::grid::CELL;
        for key in g.chunk_keys() {
            let lo = key.as_vec3() * side;
            for (dx, dz) in [(0.0, 0.0), (side, 0.0), (0.0, side), (side, side)] {
                let c = crate::nature::grass_chunk_of(lo + Vec3::new(dx, 0.0, dz));
                if !v.contains(&c) {
                    v.push(c);
                }
            }
        }
        v
    })
    .unwrap_or_default();
    world.resource_mut::<Messages<crate::nature::RegrowGrass>>().write(crate::nature::RegrowGrass(grass));
    crate::seacave::set_digs(d.meta.seed, d.sea_digs);
    crate::camp::oldmine::set_digs(d.meta.seed, d.old_digs);
    world.insert_resource(crate::camp::underground::PendingMine {
        ops: d.mine_ops,
        ore_gone: d.ore_gone,
    });
    for (p, stack) in d.drops {
        world.resource_mut::<Messages<DropItem>>().write(DropItem {
            stack,
            at: Some((p, Vec3::ZERO)),
            calm: true,
        });
    }
    world.resource_mut::<Slot>().0 = Some(d.meta);
}

fn exit(world: &mut World) {
    world.resource_mut::<Messages<AppExit>>().write(AppExit::Success);
}

/// Выполняет команды меню (нужен весь мир).
/// Мир ещё не трогали с запуска (фон меню): его можно загрузить без пересоздания.
#[derive(Resource)]
pub struct Fresh(pub bool);

impl Default for Fresh {
    fn default() -> Self {
        Self(true)
    }
}

/// Команда, которая ждёт пару кадров, чтобы на экране успела появиться надпись «Создаём мир…».
#[derive(Resource, Default)]
pub struct Busy(pub Option<(u8, Command)>);

/// Выполняет команды меню (нужен весь мир).
fn apply_cmd(world: &mut World) {
    // Отложенная тяжёлая команда: сначала показали надпись, потом строим.
    // Вход и выход ждут полного затемнения экрана загрузки, а не числа кадров.
    let fading = world.resource::<crate::loading::Loading>().fading_in();
    let delayed = match world.resource_mut::<Busy>().0.take() {
        Some((0, c)) if !fading => Some(c),
        Some((n, c)) => {
            world.resource_mut::<Busy>().0 = Some((n.saturating_sub(1), c));
            return;
        }
        None => None,
    };
    let now = delayed.is_some();
    let Some(mut cmd) = delayed.or_else(|| world.resource_mut::<Cmd>().0.take()) else {
        return;
    };
    if let Command::Test = cmd {
        let id = crate::testworld::SAVE_ID;
        cmd = if read_meta(id).is_some_and(|m| m.name == crate::testworld::name()) {
            Command::Load(id.to_string())
        } else {
            delete(id);
            let mut rules = crate::rules::Rules { mode: crate::rules::Mode::Creative, ..default() };
            rules.cheats = true;
            Command::Create(NewWorld { name: crate::testworld::name(), seed: String::new(), start: 1, kit: 0, rules, test: true, ..default() })
        };
    }
    if let Command::Patch = cmd {
        let id = crate::patchworld::SAVE_ID;
        cmd = if read_meta(id).is_some_and(|m| m.name == crate::patchworld::name()) {
            Command::Load(id.to_string())
        } else {
            delete(id);
            let mut rules = crate::rules::Rules { mode: crate::rules::Mode::Creative, ..default() };
            rules.cheats = true;
            Command::Create(NewWorld { name: crate::patchworld::name(), seed: String::new(), start: 1, kit: 0, rules, patch: true, ..default() })
        };
    }
    // Вход в мир и выход в меню — через экран загрузки (`loading`): сначала плавное затемнение,
    // потом сама команда, потом экран ждёт, пока мир вокруг не построится.
    if !now && matches!(cmd, Command::Load(_) | Command::ToTitle) && world.resource_mut::<crate::loading::Loading>().begin(&cmd) {
        world.resource_mut::<Busy>().0 = Some((0, cmd));
        return;
    }
    // Пересоздание мира занимает секунду-две: даём кадрам показать надпись.
    let heavy = match &cmd {
        Command::Create(_) => true,
        Command::Load(id) => {
            !(world.resource::<Fresh>().0 && read_meta(id).is_some_and(|m| m.seed == terrain::world_seed()))
        }
        _ => false,
    };
    if heavy && !now {
        // Новый мир: сразу терминал (он закрывает весь экран), строим под его первую строку.
        let wait = if matches!(cmd, Command::Create(_)) {
            world.resource_mut::<crate::death_system::DeathState>().begin_boot();
            *world.resource_mut::<Screen>() = Screen::Playing;
            90
        } else {
            3
        };
        world.resource_mut::<Busy>().0 = Some((wait, cmd));
        return;
    }
    match cmd {
        Command::Load(id) => {
            let Some(meta) = read_meta(&id) else {
                return;
            };
            if heavy {
                crate::regen::regenerate(world, meta.seed);
            }
            world.resource_mut::<Slot>().0 = Some(meta);
            world.resource_mut::<PendingLoad>().0 = Some(id);
            enter_play(world);
        }
        Command::Create(opts) => {
            let seed = if opts.test {
                crate::testworld::TEST_SEED
            } else if opts.patch {
                crate::patchworld::SEED
            } else {
                crate::world::seed_from_text(&opts.seed).unwrap_or_else(|| crate::world::random_seed(crate::world::water_option(opts.water)))
            };
            crate::regen::regenerate(world, seed);
            // Бестиарии и рекорды у нового мира пустые.
            world.resource_mut::<crate::books::Discovered>().0.clear();
            *world.resource_mut::<crate::books::Books>() = default();
            world.resource_mut::<Fishing>().log.clear();
            world.resource_mut::<Fishing>().rewards = 0;
            // КПК нового мира пустой: прошлые записи и очередь уведомлений не переезжают.
            *world.resource_mut::<crate::pda::Pda>() = default();
            let mut meta = Meta::numbered(seed);
            if opts.test {
                meta.id = crate::testworld::SAVE_ID.to_string();
            }
            if opts.patch {
                meta.id = crate::patchworld::SAVE_ID.to_string();
            }
            meta.rules = opts.rules;
            meta.kit = Some(opts.kit.min(2));
            let name = opts.name.trim();
            if !name.is_empty() {
                meta.name = name.chars().take(32).collect();
            }
            world.resource_mut::<Slot>().0 = Some(meta);
            world.insert_resource(NewWorldStart {
                time: START_TIMES[opts.start.min(3) as usize],
                kit: opts.kit.min(2),
            });
            world.resource_mut::<crate::death_system::DeathState>().boot_ready();
            enter_play(world);
            world.resource_mut::<SaveFlag>().0 = true;
        }
        Command::Delete(id) => {
            delete(&id);
            world.resource_mut::<MenuDirty>().0 = true;
        }
        Command::SaveNow => {
            save_now(world, true);
            world.resource_mut::<MenuDirty>().0 = true;
        }
        Command::ToTitle => {
            // В меню без перезапуска: мир сохранён и закрыт, фоном строится мир меню.
            save_now(world, false);
            world.resource_mut::<Slot>().0 = None;
            crate::regen::regenerate(world, crate::menu::MENU_SEED);
            *world.resource_mut::<Screen>() = Screen::Main;
            world.resource_mut::<MenuDirty>().0 = true;
        }
        Command::Quit => {
            save_now(world, false);
            exit(world);
        }
        // Уже заменена на Load или Create выше.
        Command::Test | Command::Patch => {}
    }
}

// ---------- Сеть: копия мира хоста у гостя ----------

/// Папка, куда гость кладёт мир хоста. В списке миров её нет.
pub const NET_ID: &str = "net-guest";

/// Личное игрока: у хоста вычищается перед отправкой, у гостя остаётся своё.
fn take_personal(to: &mut SaveData, from: SaveData) {
    to.player = from.player;
    to.slots = from.slots;
    to.off = from.off;
    to.selected = from.selected;
    to.vitals = from.vitals;
    to.thirst = from.thirst;
    to.xp = from.xp;
    to.fish_reward = from.fish_reward;
    to.beacon = from.beacon;
    to.seen = from.seen;
    to.craft_hidden = from.craft_hidden;
    to.pins = from.pins;
    to.map = from.map;
    to.waypoints = from.waypoints;
    to.pda = from.pda;
    to.log = from.log;
    // Кровать возрождения тоже своя: гость возрождался у кровати хоста (правки 2026-12-19).
    to.structures.retain(|l| !l.trim().starts_with("bedspawn "));
    to.structures.extend(from.structures.into_iter().filter(|l| l.trim().starts_with("bedspawn ")));
}

/// Хост: сохранение текущего мира без личного хоста (инвентарь, карта, находки, КПК) — для гостя.
/// `None`, если мир не открыт.
pub fn guest_snapshot(world: &mut World) -> Option<(u32, String)> {
    if !matches!(*world.resource::<Screen>(), Screen::Playing | Screen::Pause) {
        return None;
    }
    let meta = world.resource::<Slot>().0.clone()?;
    let mut d = gather(world, meta);
    take_personal(&mut d, SaveData::default());
    // Предметы на земле и корзины гость получит от хоста с сетевыми номерами (`net::sync_drops`).
    d.drops.clear();
    d.baskets.clear();
    Some((d.meta.seed, d.to_text()))
}

/// Гость: мир хоста плюс своё личное из прошлого захода в этот же мир (то же зерно и дата создания).
/// Впервые — стартовый набор этого мира (как у хоста при создании), полное здоровье, точка `spawn`.
/// Повторный вход возвращает прошлые вещи, набор второй раз не выдаётся.
pub fn guest_world(host_text: &str, prev: Option<SaveData>, spawn: Vec3, yaw: f32) -> Option<SaveData> {
    guest_world_salted(host_text, prev, spawn, yaw, now_nanos())
}

fn guest_world_salted(host_text: &str, prev: Option<SaveData>, spawn: Vec3, yaw: f32, salt: u64) -> Option<SaveData> {
    let mut d = SaveData::from_text(host_text, NET_ID)?;
    d.meta.id = NET_ID.to_string();
    match prev.filter(|p| p.meta.seed == d.meta.seed && p.meta.created == d.meta.created) {
        Some(p) => take_personal(&mut d, p),
        None => {
            d.player = (spawn, yaw, 0.0);
            // Раскладка как у `Inventory::add`, только по пустому инвентарю: каждая вещь — своя клетка.
            let mut inv = Inventory::empty();
            for (item, n) in kit_items(d.meta.kit(), salt) {
                inv.add(item, n);
            }
            d.slots = inv.slots.iter().enumerate().filter_map(|(i, s)| Some((i, (*s)?))).collect();
            d.off = None;
            d.selected = 0;
            // Стартовые вещи считаются найденными, как у создателя мира.
            d.seen = d.slots.iter().map(|(_, s)| s.item).collect();
        }
    }
    Some(d)
}

/// Гость получил мир: свой текущий мир сохраняется, копия хоста пишется в `NET_ID` и загружается
/// обычной командой `Load` (через экран загрузки).
pub fn enter_guest_world(world: &mut World, host_text: &str, spawn: Vec3, yaw: f32) -> bool {
    // Сначала свой мир (если это прошлая копия хоста — её личное попадёт в `prev`).
    save_now(world, false);
    let prev = fs::read_to_string(world_file(NET_ID)).ok().and_then(|t| SaveData::from_text(&t, NET_ID));
    let Some(d) = guest_world(host_text, prev, spawn, yaw) else {
        return false;
    };
    if write_file(NET_ID, &d.to_text()).is_err() {
        return false;
    }
    // Мир уже открыт (`Fresh` неверен) — пусть грузится заново, даже с тем же зерном.
    world.resource_mut::<Slot>().0 = None;
    world.resource_mut::<Cmd>().0 = Some(Command::Load(NET_ID.to_string()));
    true
}

fn enter_play(world: &mut World) {
    world.resource_mut::<Fresh>().0 = false;
    *world.resource_mut::<Screen>() = Screen::Playing;
    world.resource_mut::<MouseCaptured>().0 = true;
}


#[cfg(test)]
mod tests {
    use super::*;

    /// Предел FPS и «Живой интерфейс» переживают перезапуск; старый файл читается бережно.
    #[test]
    fn settings_survive_restart_and_old_files() {
        assert!(Settings::default().ui_motion, "новому игроку — включён");
        let s = Settings { fps_limit: 144, ui_motion: false, vsync: false, ..default() };
        for effects in [true, false] {
            let r = Settings::from_text(&s.to_text(), effects);
            assert_eq!((r.fps_limit, r.ui_motion, r.vsync), (144, false, false), "выбор игрока не трогаем");
        }
        let old = |v: &str, effects| Settings::from_text(&format!("vsync 1\nui_motion {v}\n"), effects);
        assert!(!old("0", true).ui_motion, "выключил сам");
        assert!(old("0", false).ui_motion, "выключено вслед за Windows, а не игроком");
        assert!(old("1", true).ui_motion && old("1", false).ui_motion);
        assert_eq!(old("1", true).fps_limit, 0);
    }

    #[test]
    fn renamed_world_keeps_everything_else() {
        let text = "dreamore-save 1\nname Мир 1\nseed 7\ncreated 5\nsaved 9\nseen rope\nwaypoint (name: \"дом\")\n";
        let new = renamed(text, "Мой остров", Some(42));
        assert_eq!(new, text.replace("name Мир 1", "name Мой остров").replace("created 5", "created 42"));
        assert_eq!(meta_from(&new, "w1").unwrap().name, "Мой остров");
        assert!(renamed(text, "А", None).contains("created 5"));
    }

    #[test]
    fn copies_get_free_names() {
        let taken = ["Мир 1".to_string(), "Мир 1 (2)".to_string()];
        assert_eq!(copy_name("Мир 1", &taken), "Мир 1 (3)");
        assert_eq!(copy_name("Мир 1 (2)", &taken), "Мир 1 (3)");
        assert_eq!(copy_name("Дом (мой)", &taken), "Дом (мой) (2)");
        assert!(copy_name(&"я".repeat(32), &taken).chars().count() <= 32);
    }

    #[test]
    fn stacked_twins_are_dropped_but_different_chests_stay() {
        let at = Vec3::new(26.0, 17.94, 14.0);
        let coin = Stack::new(Item::Coin, 3);
        let d = SaveData {
            placed: vec![(Item::Campfire, at, 0.0), (Item::Campfire, at, 0.0), (Item::Campfire, at + Vec3::X, 0.0), (Item::Chest, at, 0.0), (Item::Chest, at, 0.0), (Item::Chest, at, 0.0)],
            chests: vec![(3, 0, coin), (4, 0, coin), (5, 1, coin)],
            ..default()
        };
        let mut t: Vec<usize> = twins(&d).into_iter().collect();
        t.sort();
        assert_eq!(t, [1, 4]);
    }

    #[test]
    fn bonus_loot_is_varied_and_sane() {
        let mut kinds = std::collections::HashSet::new();
        for k in 0..200 {
            let l = bonus_loot(&mut crate::underwater::dice(k));
            assert!((2..=5).contains(&l.len()));
            let mut ids: Vec<_> = l.iter().map(|i| i.0.id()).collect();
            ids.sort();
            ids.dedup();
            assert_eq!(ids.len(), l.len(), "вещи не повторяются");
            for (i, n) in l {
                let b = BONUS.iter().find(|b| b.0 == i).expect("из списка");
                assert!((b.1..=b.2).contains(&n));
                kinds.insert(i);
            }
        }
        assert_eq!(kinds.len(), BONUS.len());
    }

    #[test]
    fn guest_keeps_own_things_only_in_same_world() {
        let host = sample();
        let mut sent = host.clone();
        take_personal(&mut sent, SaveData::default());
        assert!(sent.slots.is_empty() && sent.map.is_empty() && sent.off.is_none(), "личное хоста не уходит");
        let text = sent.to_text();
        let spawn = Vec3::new(5.0, 20.0, 5.0);
        let fresh = guest_world(&text, None, spawn, 1.0).unwrap();
        assert_eq!(fresh.meta.id, NET_ID);
        assert_eq!(fresh.player.0, spawn);
        // Первый вход: набор мира (у образца «основной» — кирка и топор), как у хоста при создании.
        let items: Vec<Item> = fresh.slots.iter().map(|(_, s)| s.item).collect();
        assert_eq!(items, vec![Item::Pickaxe, Item::Axe]);
        assert_eq!((fresh.dug.clone(), fresh.gone.clone(), fresh.meta.seed), (host.dug.clone(), host.gone.clone(), host.meta.seed), "мир хоста");
        // Второй заход в тот же мир: своё остаётся.
        let mut prev = fresh.clone();
        prev.slots = host.slots.clone();
        prev.player.0 = Vec3::ONE;
        let again = guest_world(&text, Some(prev.clone()), spawn, 0.0).unwrap();
        assert_eq!(again.slots, host.slots);
        assert_eq!(again.player.0, Vec3::ONE);
        // Повторный вход набор не повторяет: вещи ровно прошлые, без добавки.
        let mut emptied = prev.clone();
        emptied.slots.clear();
        assert!(guest_world(&text, Some(emptied), spawn, 0.0).unwrap().slots.is_empty());
        // Другой мир — всё с нуля, снова со стартовым набором.
        prev.meta.created += 1;
        assert_eq!(guest_world(&text, Some(prev), spawn, 0.0).unwrap().slots.len(), 2);
    }

    #[test]
    fn guest_gets_the_world_kit() {
        let mut host = sample();
        take_personal(&mut host, SaveData::default());
        let spawn = Vec3::ZERO;
        for (kit, min, max) in [(0u8, 4usize, 7usize), (1, 2, 2), (2, 0, 0)] {
            host.meta.kit = Some(kit);
            let d = guest_world_salted(&host.to_text(), None, spawn, 0.0, 7).unwrap();
            assert!((min..=max).contains(&d.slots.len()), "набор {kit}: {} вещей", d.slots.len());
            assert_eq!(d.meta.kit(), kit, "набор доезжает до гостя в тексте мира");
            if kit < 2 {
                assert!(d.slots.iter().any(|(_, s)| s.item == Item::Pickaxe) && d.slots.iter().any(|(_, s)| s.item == Item::Axe));
            }
        }
        // Старое сохранение без строки kit: по бонусному луту.
        host.meta.kit = None;
        host.meta.rules.bonus = false;
        assert_eq!(meta_from(&host.to_text(), "x").unwrap().kit(), 1);
        host.meta.rules.bonus = true;
        assert_eq!(meta_from(&host.to_text(), "x").unwrap().kit(), 0);
    }

    fn sample() -> SaveData {
        SaveData {
            building: vec!["1 2 3 stonebricks 255 1".into()],
            meta: Meta {
                id: "w1".into(),
                name: "Мир 7".into(),
                seed: 424242,
                created: 100,
                saved: 200,
                playtime: 123.5,
                rules: crate::rules::Rules { mode: crate::rules::Mode::Hardcore, ..default() },
                kit: Some(1),
                ops: vec!["bob".into(), "ann_lee".into()],
                console_all: true,
                game: crate::rules::GameRules { friendly_fire: false, daylight: false, deaths: crate::rules::DeathStyle::Funny },
            },
            time: 640.25,
            player: (Vec3::new(1.5, 17.25, -3.0), 0.7, -0.2),
            slots: vec![
                (0, Stack { wear: 37, mods: crate::inventory::Mods { parts: [5, 2, 0], name: crate::inventory::mods::Label::new("Моя кирка") }, ..Stack::new(Item::Pickaxe, 1) }),
                (7, Stack::new(Item::Wood, 128)),
                (12, Stack::new(Item::Fish(Species::GoldenCarp), 3)),
            ],
            off: Some(Stack::new(Item::Torch, 3)),
            selected: 4,
            dug: vec![(10, -4, 1.5), (11, -4, 0.75)],
            shaped: vec![(11, -4)],
            removed: vec![3, 8, 99],
            gone: vec![crate::nature::plan_key(11, -3, 7), 5],
            masks: vec![(crate::nature::plan_key(77, 2, -1), 0b1011)],
            baskets: vec![BasketData {
                at: Vec3::new(5.0, 15.0, 6.0),
                yaw: 1.25,
                fish: vec![(Species::Tuna, 2), (Species::Sardine, 5)],
            }],
            drops: vec![(Vec3::new(2.0, 16.0, 2.5), Stack { wear: 9, ..Stack::new(Item::Hammer, 1) })],
            log: vec![(Species::Tuna, 31.5)],
            placed: vec![
                (Item::Furnace, Vec3::new(3.0, 15.5, -2.0), 0.5),
                (Item::Chest, Vec3::new(1.0, 15.5, 2.0), 0.0),
                (Item::Campfire, Vec3::new(4.0, 15.5, 2.0), 0.0),
            ],
            heat: vec![(0, 2)],
            fires: vec![(
                2,
                1990.5,
                crate::qol::campfire::Fire { fuel: 0.0, slots: [None, Some(Stack::new(Item::Fish(Species::Tuna), 1)), None, None], cook: [0.0, 12.5, 0.0, 0.0] },
            )],
            pieces: vec![(120, 0b101), (121, 1)],
            chests: vec![(1, 0, Stack::new(Item::CookedFish, 2)), (1, 5, Stack::new(Item::Ore(crate::camp::ore::Mineral::Gold), 3))],
            camp: CAMP_VERSION,
            mine_ops: vec![(Vec3::new(1.5, -18.25, -16.0), 0.95, false), (Vec3::new(2.0, -17.5, -15.0), 2.0, true)],
            sea_digs: vec![(Vec3::new(400.5, -3.25, 120.0), 1.0)],
            old_digs: vec![(3, Vec3::new(1.5, -3.25, 20.0), 1.0)],
            ore_gone: vec![2],
            ore_masks: vec![(3, 0b1011)],
            hay_gone: vec![1],
            vitals: Some((55.5, 40.0, 100.0)),
            thirst: Some(33.0),
            farm: vec!["5 -7 carrot 0.5000 120".into()],
            trees: vec!["3 -4 maple 0.5000".into()],
            xp: 345,
            fish_reward: 5,
            beacon: vec![Vec3::new(1.5, -20.0, 3.25)],
            seen: vec![Item::Wood, Item::Fish(Species::Tuna)],
            craft_hidden: true,
            pins: vec![Item::Chest, Item::Furnace],
            underwater: vec!["c 5".into(), "r -2 3 7 55.5".into()],
            dunes: vec!["visited".into(), "seen".into()],
            amber: vec!["3 -5 1".into()],
            pda: vec!["r welcome".into(), "u welcome".into()],
            larbador: vec!["3".into(), "25".into()],
            shop: vec!["clock 12.5".into(), "boost luck 90.0".into()],
            sector: vec!["visited".into(), "read 3".into()],
            structures: vec!["stocked 4".into(), "stocked 11".into()],
            map: vec![crate::map::data::ChunkSave { l: crate::map::data::Layer::Mine(1), x: -2, z: 3, d: "AAb+/9".into() }],
            waypoints: vec![crate::map::waypoints::Waypoint {
                id: 4,
                name: "Клад \"у моря\"".into(),
                pos: Vec3::new(1.5, -20.25, 7.0),
                layer: crate::map::data::Layer::Surface,
                color: [255, 59, 48],
                icon: crate::map::waypoints::IconId::Star,
                visible: false,
                kind: crate::map::waypoints::Kind::Manual,
            }],
        }
    }

    #[test]
    fn save_roundtrip() {
        let d = sample();
        let back = SaveData::from_text(&d.to_text(), "w1").expect("читается");
        assert_eq!(back, d);
    }

    #[test]
    fn old_save_has_empty_offhand() {
        let text: String = sample().to_text().lines().filter(|l| !l.starts_with("offhand")).map(|l| format!("{l}
")).collect();
        assert_eq!(SaveData::from_text(&text, "w1").expect("читается").off, None);
    }

    #[test]
    fn broken_lines_are_skipped() {
        let mut text = sample().to_text();
        text.push_str("slot 99 wood 5\nslot x y z\ndig a b c\nbfish tuna 3\nмусор\nlog nofish 1\n");
        let back = SaveData::from_text(&text, "w1").expect("читается");
        assert_eq!(back.slots.len(), 3);
        assert_eq!(back.dug.len(), 2);
        assert_eq!(back.shaped, vec![(11, -4)]);
    }

    #[test]
    fn missing_seed_is_not_a_save() {
        assert!(SaveData::from_text("name x\n", "w1").is_none());
    }

    #[test]
    fn stack_is_clamped_to_max() {
        let text = "seed 1\nslot 0 wood 5000\nslot 1 pickaxe 9\n";
        let d = SaveData::from_text(text, "w").unwrap();
        assert_eq!(d.slots[0].1.count, 128);
        assert_eq!(d.slots[1].1.count, 1);
    }
}
