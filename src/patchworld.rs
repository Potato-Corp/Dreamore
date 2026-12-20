//! Мир патча (Prerelease Patch, этап F): отдельный мир в списке миров, где собрано всё, что
//! исправил патч. Ровная платформа, как у тестового мира, а на ней «окна» — вырезанные куски
//! настоящего мира с зерном 1 (`SOURCE`): Янтарный Лес с прудом и речками, Дюны со штабом,
//! кусок острова с пальмами.
//!
//! Как устроено. Мир сохраняется с особым зерном `SEED`, но `terrain::world_seed()` для него
//! отдаёт `SOURCE`: вся генерация (лагерь, шахта, речки, клёны) — как в мире 1. Рельеф, цвет,
//! биомы и природа спрашивают `at(x, z)`:
//! - вне окон — платформа на `PLATFORM_Y`, природы нет;
//! - в окне — та же функция считается в настоящих координатах (`real`: x + shift) на время
//!   вызова (флаг потока `REAL`, вложенные вызовы уже не пересчитывают координаты), высота
//!   опускается на `lift`, у краёв окна рельеф плавно сходит к платформе (`MARGIN`).
//!
//! Кэши, собранные из рельефа (лагерь, постройки), строятся всегда вне `REAL` (`outside`),
//! речки — всегда в `REAL` (`brooks::with`).

use bevy::prelude::*;
use std::cell::Cell;

/// Зерно сохранения мира патча (случайное зерно в него не попадёт: `random_seed` даёт другие).
pub const SEED: u32 = 0x9A7C_4F01;
/// Из какого мира взяты куски (решение пользователя 2026-12-09).
pub const SOURCE: u32 = 1;
/// Номер сборки: поднять — мир пересоздастся у пользователя.
pub const VERSION: u32 = 26;
/// Id папки сохранения.
pub const SAVE_ID: &str = "patch";
/// Высота платформы (как у тестового мира: море на 14,6 под ней).
pub const PLATFORM_Y: f32 = 18.0;
/// Ширина полосы у края окна, где рельеф сходит к платформе, м.
const MARGIN: f32 = 20.0;

pub fn name() -> String {
    format!("Test World (v{VERSION})")
}

/// Открыт ли сейчас мир патча.
pub fn active() -> bool {
    crate::world::terrain::stored_seed() == SEED
}

/// Кусок настоящего мира на платформе.
#[derive(Clone, Copy, Debug)]
pub struct Window {
    #[allow(dead_code)]
    pub name: &'static str,
    /// Угол на платформе (меньшие x и z) и размер, м. Кратны чанку (32 м).
    pub min: IVec2,
    pub size: IVec2,
    /// Настоящая точка = точка платформы + `shift`. Кратно чанку.
    pub shift: IVec2,
    /// На сколько опустить настоящий рельеф: края окна поближе к платформе, но самое низкое
/// место окна выше 16 м — иначе там появится море (14,6).
    pub lift: f32,
}

impl Window {
    pub fn max(&self) -> IVec2 {
        self.min + self.size
    }
    pub fn center(&self) -> Vec2 {
        (self.min.as_vec2() + self.max().as_vec2()) * 0.5
    }
    fn contains(&self, x: f32, z: f32) -> bool {
        x >= self.min.x as f32 && z >= self.min.y as f32 && x < self.max().x as f32 && z < self.max().y as f32
    }
    /// 0 на краю окна, 1 глубже `MARGIN`.
    fn edge(&self, x: f32, z: f32) -> f32 {
        let d = (x - self.min.x as f32).min(self.max().x as f32 - x).min(z - self.min.y as f32).min(self.max().y as f32 - z);
        let t = (d / MARGIN).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }
}

/// Окна (x — восток, z — юг; лагерь и спавн у 0 0, ствол шахты у z = −17).
pub const WINDOWS: [Window; 3] = [
    // Пруд у (−158, −617) мира 1, в него впадают две речки.
    Window { name: "Янтарный Лес", min: IVec2::new(-160, 64), size: IVec2::new(128, 128), shift: IVec2::new(-96, -736), lift: 10.5 },
    // Ровные Дюны у (−1550, 0).
    Window { name: "Дюны", min: IVec2::new(32, 64), size: IVec2::new(128, 128), shift: IVec2::new(-1632, -128), lift: 4.0 },
    // Холм острова с пальмами.
    Window { name: "Остров", min: IVec2::new(192, 64), size: IVec2::new(96, 128), shift: IVec2::new(-32, -128), lift: 0.0 },
];

thread_local! {
    /// Сейчас считаем в настоящих координатах мира 1 (внутри `real`).
    static REAL: Cell<bool> = const { Cell::new(false) };
}

/// Окно, в которое попала точка платформы.
#[derive(Clone, Copy, Debug)]
pub struct Spot {
    pub dx: i32,
    pub dz: i32,
    pub lift: f32,
    /// 0 у края окна, 1 внутри.
    pub edge: f32,
}

/// Что в точке.
#[derive(Clone, Copy, Debug)]
pub enum At {
    /// Обычный мир (или уже считаем в настоящих координатах).
    Normal,
    Platform,
    Window(Spot),
}

/// Мир патча и считаем в координатах платформы (не внутри `real`).
pub fn mapping() -> bool {
    active() && !REAL.with(Cell::get)
}

pub fn at(x: f32, z: f32) -> At {
    if !mapping() {
        return At::Normal;
    }
    match WINDOWS.iter().find(|w| w.contains(x, z)) {
        Some(w) => At::Window(Spot { dx: w.shift.x, dz: w.shift.y, lift: w.lift, edge: w.edge(x, z) }),
        None => At::Platform,
    }
}

/// Считает `f` в настоящих координатах мира 1.
pub fn real<R>(f: impl FnOnce() -> R) -> R {
    let was = REAL.with(|r| r.replace(true));
    let out = f();
    REAL.with(|r| r.set(was));
    out
}

/// Считает `f` в координатах платформы (кэши лагеря и построек).
pub fn outside<R>(f: impl FnOnce() -> R) -> R {
    let was = REAL.with(|r| r.replace(false));
    let out = f();
    REAL.with(|r| r.set(was));
    out
}

/// Насколько опущен рельеф в точке (для сравнения высоты с морем и пляжем).
pub fn lift(x: f32, z: f32) -> f32 {
    match at(x, z) {
        At::Window(s) => s.lift,
        _ => 0.0,
    }
}

/// Точка платформы вне окон (или на самом краю окна): там ни травы, ни природы.
pub fn bare(x: f32, z: f32) -> bool {
    match at(x, z) {
        At::Normal => false,
        At::Platform => true,
        At::Window(s) => s.edge < 0.6,
    }
}

/// Окно, целиком покрывающее чанк `c`, и его сдвиг в чанках.
pub fn chunk_shift(c: IVec2) -> Option<IVec2> {
    let chunk = crate::world::CHUNK;
    let p = (c * chunk).as_vec2() + Vec2::splat(chunk as f32 * 0.5);
    WINDOWS.iter().find(|w| w.contains(p.x, p.y)).map(|w| w.shift / chunk)
}

/// Из настоящих координат на платформу: точка, если она попадает в окно (внутрь `MARGIN`).
pub fn from_real(p: Vec2) -> Option<(Vec2, f32)> {
    WINDOWS.iter().find_map(|w| {
        let q = p - w.shift.as_vec2();
        (w.contains(q.x, q.y) && w.edge(q.x, q.y) >= 1.0).then_some((q, w.lift))
    })
}

/// Цвет платформы: серые плитки, как у тестового мира.
pub fn color(x: i32, z: i32) -> [f32; 3] {
    crate::testworld::color(x, z)
}

/// Природа окон в области `area` платформы: план настоящего мира, перенесённый на платформу.
/// Только то, что стоит глубже `MARGIN` (у края рельеф уже не настоящий).
pub fn plan_area(area: crate::nature::Area) -> Vec<crate::nature::Placed> {
    let mut out = Vec::new();
    for w in WINDOWS {
        let lo = (w.min.as_vec2() + Vec2::splat(MARGIN)).max(area.min);
        let hi = (w.max().as_vec2() - Vec2::splat(MARGIN)).min(area.max);
        if lo.x >= hi.x || lo.y >= hi.y {
            continue;
        }
        let shift = w.shift.as_vec2();
        let got = real(|| crate::nature::plan_area(crate::nature::Area { min: lo + shift, max: hi + shift }));
        out.extend(got.into_iter().map(|mut p| {
            p.pos -= Vec3::new(shift.x, w.lift, shift.y);
            p
        }));
    }
    out
}

// ---------- Что стоит на платформе ----------

use crate::craft::SpawnPlaced;
use crate::inventory::{CHEST_SLOTS, Item, Stack};
use crate::structures::sites::{Kind, Site};

/// Постройки: все хижины рядом к северу от шахты, главный корпус Velora — в окне Дюн.
pub fn sites() -> Vec<Site> {
    let mut out = Vec::new();
    let n = Kind::Cabin.variants();
    for v in 1..=n {
        let x = (v as f32 - (n as f32 + 1.0) * 0.5) * 40.0;
        out.push(Site { id: 0, kind: Kind::Cabin, pos: Vec2::new(x, -70.0).round(), turn: 0, level: PLATFORM_Y, span: 0.0, seed: ((v as u64 - 1) << 33) | 0x9A7C });
    }
    // Высота рельефа в середине окна Дюн (числом: рельеф сам спрашивает список построек).
    out.push(Site { id: 0, kind: Kind::Hq, pos: WINDOWS[1].center(), turn: 0, level: HQ_LEVEL, span: 0.0, seed: 0x9A7C });
    // v20 (Update 6.2): руины трёх видов и лодка — посуху, за хижинами, входом к спавну.
    for (k, x) in [-60.0f32, -22.0, 16.0].into_iter().enumerate() {
        out.push(Site { id: 0, kind: Kind::Ruins, pos: Vec2::new(x, -112.0), turn: 2, level: PLATFORM_Y, span: 0.0, seed: ((k as u64) << 33) | 0x9A7C });
    }
    out.push(Site { id: 0, kind: Kind::Boat, pos: Vec2::new(52.0, -112.0), turn: 0, level: PLATFORM_Y, span: 0.0, seed: 0x9A7C });
    // v21: подземная крепость, вход к востоку от лодки, залы уходят на север.
    out.push(Site { id: 0, kind: Kind::Fort, pos: Vec2::new(112.0, -62.0), turn: 2, level: PLATFORM_Y, span: 0.0, seed: 0x9A7C });
    // v24: Царь-Древо к западу от хижин, плитой к спавну.
    out.push(Site { id: 0, kind: Kind::King, pos: Vec2::new(-122.0, -50.0), turn: 3, level: PLATFORM_Y, span: 0.0, seed: 0x9A7C });
    out
}

/// Рельеф в середине окна Дюн (тест `patch_world_is_a_platform…` сверяет).
const HQ_LEVEL: f32 = 19.43;

/// Станции рядом со спавном: (предмет, x, z).
const STATIONS: [(Item, f32, f32); 8] = [
    (Item::Workbench, 10.0, 14.0),
    (Item::Furnace, 14.0, 14.0),
    (Item::Anvil, 18.0, 14.0),
    (Item::Chest, 22.0, 14.0),
    (Item::Lamp, 26.0, 14.0),
    (Item::Torch, 29.0, 14.0),
    (Item::Campfire, 32.0, 14.0),
    (Item::Support, 36.0, 14.0),
];

/// Сундук с новыми вещами патча.
fn chest() -> [Option<Stack>; CHEST_SLOTS] {
    let mut s = [None; CHEST_SLOTS];
    let things: [(Item, u32); 18] = [
        (Item::Picture, 4),
        (Item::Noob, 2),
        // Prerelease Update Part 3: панцири улиток для рукоятей и вставок на наковальне.
        (Item::SnailShell, 8),
        (Item::Lamp, 4),
        (Item::Torch, 16),
        (Item::Ore(crate::camp::ore::Mineral::Iron), 8),
        (Item::Workbench, 1),
        (Item::Furnace, 1),
        (Item::Anvil, 1),
        (Item::Chest, 2),
        (Item::Bed, 1),
        (Item::Block(crate::building::blocks::Block::Planks), 64),
        (Item::Block(crate::building::blocks::Block::Door), 2),
        (Item::Wood, 32),
        (Item::MapleWood, 16),
        (Item::Stone, 32),
        // Prerelease Update Part 2: слесарный стол для мебели и пшеница на пуфики.
        (Item::Block(crate::building::blocks::Block::Locksmith), 1),
        (Item::Wheat, 8),
    ];
    for (k, (item, n)) in things.into_iter().enumerate().take(CHEST_SLOTS) {
        s[k] = Some(Stack::new(item, n));
    }
    s
}

/// Первый кадр мира: станции и сундук. Один раз на мир (признак в `structures::Stocked`).
fn furnish(
    mut stocked: ResMut<crate::structures::Stocked>,
    screen: Res<crate::menu::Screen>,
    mut place: MessageWriter<SpawnPlaced>,
    mut fires: ResMut<crate::qol::campfire::SavedFires>,
) {
    const MARK: u32 = 0x9A7C_0000;
    if !active() || *screen != crate::menu::Screen::Playing || !stocked.0.insert(MARK) {
        return;
    }
    for (item, x, z) in STATIONS {
        let store = (item == Item::Chest).then(chest);
        place.write(SpawnPlaced { item, at: Vec3::new(x, PLATFORM_Y - 0.06, z), yaw: std::f32::consts::PI, store });
    }
    // Ряд проигрывателей Part 2, в каждом своя пластинка, и сундук со всеми пластинками рядом.
    for n in 0..crate::records::RECORDS.len() {
        let mut inside = [None; CHEST_SLOTS];
        inside[0] = Some(Stack::new(Item::Record(n as u8), 1));
        // Дальше седьмой ряд упёрся бы в костёр: новые — к востоку, перед сундуком.
        let side = if n < 7 { -1.2 * n as f32 } else { 1.2 * (n - 6) as f32 };
        let at = Vec3::new(RECORDS_AT.x + side, PLATFORM_Y - 0.06, RECORDS_AT.y);
        place.write(SpawnPlaced { item: Item::RecordPlayer, at, yaw: std::f32::consts::PI, store: Some(inside) });
    }
    let mut records = [None; CHEST_SLOTS];
    records[0] = Some(Stack::new(Item::RecordPlayer, 1));
    for n in 0..crate::records::RECORDS.len() {
        records[n + 1] = Some(Stack::new(Item::Record(n as u8), 1));
    }
    place.write(SpawnPlaced { item: Item::Chest, at: Vec3::new(RECORDS_AT.x + 3.0, PLATFORM_Y - 0.06, RECORDS_AT.y), yaw: std::f32::consts::PI, store: Some(records) });
    // Мебель Part 2 рядами к западу от спавна (клетка 0,9 м, платформа ровно по 20-й клетке).
    crate::building::placement::furniture_rows(FURNITURE_CELL);
    // v12 (Part 3, этап 5): Облучатель и сундуки со всеми элементами таблицы Ларбадора.
    place.write(SpawnPlaced { item: Item::Irradiator, at: Vec3::new(IRRADIATOR_AT.x, PLATFORM_Y - 0.06, IRRADIATOR_AT.y), yaw: std::f32::consts::PI, store: None });
    for (k, store) in crate::testworld::element_chests().into_iter().enumerate() {
        let at = Vec3::new(IRRADIATOR_AT.x + 3.0 + k as f32 * 2.0, PLATFORM_Y - 0.06, IRRADIATOR_AT.y);
        place.write(SpawnPlaced { item: Item::Chest, at, yaw: std::f32::consts::PI, store: Some(store) });
    }
    // v13 (Update 5): костёр горит, второй погас, печь, лампа у верстака и сундук для проверки.
    for (k, (item, x)) in UPDATE5.into_iter().enumerate() {
        let at = Vec3::new(x, PLATFORM_Y - 0.06, UPDATE5_Z);
        if k == 0 {
            let fuel = crate::qol::campfire::CAMPFIRE_MAX_BURN;
            fires.0.push((at, crate::qol::campfire::Fire { fuel, ..default() }));
        }
        let store = (item == Item::Chest).then(update5_chest);
        place.write(SpawnPlaced { item, at, yaw: std::f32::consts::PI, store });
    }
    // v16 (Update 6.1): наковальня и сундук со всем для посевов, саженцев, рыбалки и высших уровней.
    let pi = std::f32::consts::PI;
    place.write(SpawnPlaced { item: Item::Anvil, at: Vec3::new(6.0, PLATFORM_Y - 0.06, UPDATE61_Z), yaw: pi, store: None });
    place.write(SpawnPlaced { item: Item::Chest, at: Vec3::new(9.0, PLATFORM_Y - 0.06, UPDATE61_Z), yaw: pi, store: Some(update61_chest()) });
    // v17 (Update 6.2): сундук с новыми блоками.
    place.write(SpawnPlaced { item: Item::Chest, at: Vec3::new(12.0, PLATFORM_Y - 0.06, UPDATE61_Z), yaw: pi, store: Some(update62_chest()) });
    place.write(SpawnPlaced { item: Item::Chest, at: Vec3::new(15.0, PLATFORM_Y - 0.06, UPDATE61_Z), yaw: pi, store: Some(update62_extra()) });
    place.write(SpawnPlaced { item: Item::Chest, at: Vec3::new(18.0, PLATFORM_Y - 0.06, UPDATE61_Z), yaw: pi, store: Some(update62_tools()) });
    crate::building::placement::decor_show(DECOR_CELL);
    // Гладкие фонарь, дверь, люк и станции этапа B (v9).
    crate::building::placement::smooth_row(FURNITURE_CELL + IVec3::new(0, 0, 8));
}

/// Площадка Update 5: (предмет, x), все на `UPDATE5_Z`. Первый — горящий костёр.
const UPDATE5: [(Item, f32); 6] =
    [(Item::Campfire, 6.0), (Item::Campfire, 10.0), (Item::Furnace, 14.0), (Item::Lamp, 18.0), (Item::Workbench, 20.0), (Item::Chest, 24.0)];
const UPDATE5_Z: f32 = 28.0;

/// Чем проверять Update 5: дрова и уголь в огонь, вещи разного веса — бросать в пруд.
fn update5_chest() -> [Option<Stack>; CHEST_SLOTS] {
    let mut s = [None; CHEST_SLOTS];
    use crate::building::blocks::Block;
    let things: [(Item, u32); 20] = [
        (Item::Wood, 64),
        (Item::Charcoal, 16),
        (Item::Potato, 8),
        (Item::Campfire, 2),
        (Item::Fiber, 16),
        (Item::Stone, 32),
        (Item::Workbench, 1),
        (Item::Furnace, 1),
        (Item::Anvil, 1),
        // v14: камыш, оранжевая трава, коричневый краситель и что ими красить; картина для осмотра.
        (Item::Scythe, 1),
        (Item::Axe, 1),
        (Item::Reed, 16),
        (Item::AmberGrass, 16),
        (Item::BrownDye, 4),
        (Item::Block(Block::Locksmith), 1),
        (Item::Block(Block::Pouf), 4),
        (Item::Block(Block::Tumba), 2),
        (Item::Block(Block::PoufBrown), 1),
        (Item::Block(Block::TumbaBrown), 1),
        (Item::Picture, 1),
    ];
    for (k, (item, n)) in things.into_iter().enumerate().take(CHEST_SLOTS) {
        s[k] = Some(Stack::new(item, n));
    }
    s
}

/// Update 6.2, этап 3: минералы, кирпич и столы для новых блоков, готовые мосты, колонны, рамки, статуя.
pub fn update62_chest() -> [Option<Stack>; CHEST_SLOTS] {
    use crate::building::blocks::Block;
    use crate::camp::ore::Mineral;
    let mut s = [None; CHEST_SLOTS];
    let things: [(Item, u32); 18] = [
        (Item::Block(Block::Locksmith), 1),
        (Item::Block(Block::Stone), 64),
        (Item::Block(Block::Planks), 64),
        (Item::Brick, 32),
        (Item::Block(Block::TileRoof), 32),
        (Item::Block(Block::TileOuter), 8),
        (Item::Block(Block::TileInner), 8),
        (Item::Block(Block::TileRidge), 8),
        (Item::Block(Block::StoneColumn), 16),
        (Item::Block(Block::StoneArch), 8),
        (Item::Block(Block::Bridge), 16),
        (Item::Block(Block::StoneBridge), 16),
        (Item::Block(Block::Pedestal), 4),
        (Item::Block(Block::Frame), 4),
        (Item::Noob, 2),
        (Item::Ore(Mineral::Ruby), 4),
        (Item::Ore(Mineral::Emerald), 4),
        (Item::Ore(Mineral::Tanzanite), 4),
    ];
    for (k, (item, n)) in things.into_iter().enumerate().take(CHEST_SLOTS) {
        s[k] = Some(Stack::new(item, n));
    }
    s
}

/// Второй сундук Update 6.2: блоки из минералов, меторий с шестом отладки, бутылочки для мёда, серное облако.
pub fn update62_extra() -> [Option<Stack>; CHEST_SLOTS] {
    use crate::building::blocks::{Block, GEMS};
    let mut s = [None; CHEST_SLOTS];
    let things = [(Item::DebugStick, 1), (Item::Block(Block::Meteor), 64), (Item::Bottle, 8), (Item::HoneyBottle, 2), (Item::SulfurBucket, 1), (Item::SulfurBucket, 1)];
    let all = things.into_iter().chain(GEMS.map(|g| (Item::Block(g.1), 16)));
    for (slot, (item, n)) in s.iter_mut().zip(all) {
        *slot = Some(Stack::new(item, n));
    }
    s
}

/// Третий сундук Update 6.2 (этапы 4–6): бенитоитовые инструменты, лопаты с перекованной рукоятью, саженцы, жемчуг.
pub fn update62_tools() -> [Option<Stack>; CHEST_SLOTS] {
    use crate::inventory::mods::{BLADE, HANDLE, Material};
    let mut s = [None; CHEST_SLOTS];
    let made = |item: Item, blade: Material, handle: Material| {
        let mut st = Stack::new(item, 1);
        st.mods.parts[BLADE] = blade.level();
        st.mods.parts[HANDLE] = handle.level();
        st
    };
    use Material::{Benitoite, Gold, Iron, Painite, Tanzanite, Wood};
    let tools = [
        made(Item::Pickaxe, Benitoite, Iron),
        made(Item::Axe, Benitoite, Iron),
        made(Item::Sword, Benitoite, Gold),
        made(Item::Scythe, Benitoite, Iron),
        made(Item::Shovel, Benitoite, Wood),
        made(Item::Shovel, Tanzanite, Gold),
        made(Item::Shovel, Painite, Iron),
    ];
    let things = [(Item::PalmSapling, 8), (Item::MapleSapling, 8), (Item::Compost, 16), (Item::Pearl, 4), (Item::Torch, 32), (Item::Lamp, 4)];
    let all = tools.into_iter().chain(things.map(|(i, n)| Stack::new(i, n)));
    for (slot, st) in s.iter_mut().zip(all) {
        *slot = Some(st);
    }
    s
}

/// Ряд Update 6.1 (наковальня и сундук) — на 4 м севернее площадки Update 5.
const UPDATE61_Z: f32 = 32.0;

/// Чем проверять Update 6.1: косой вспахать, посадить, полить, удобрить; саженцы; удочка;
/// камни выше золота — на наковальню (лезвие, крюк, ствол).
pub fn update61_chest() -> [Option<Stack>; CHEST_SLOTS] {
    use crate::camp::ore::Mineral;
    let mut s = [None; CHEST_SLOTS];
    let things: [(Item, u32); 18] = [
        (Item::Scythe, 1),
        (Item::WheatSeeds, 16),
        (Item::RadishSeeds, 16),
        (Item::Potato, 8),
        (Item::Carrot, 8),
        (Item::WaterBottle, 2),
        (Item::Compost, 8),
        (Item::PalmSapling, 4),
        (Item::MapleSapling, 4),
        (Item::FishingRod, 1),
        (Item::Pickaxe, 1),
        (Item::IronIngot, 8),
        (Item::GoldIngot, 4),
        (Item::Ore(Mineral::Ruby), 4),
        (Item::Ore(Mineral::Tanzanite), 4),
        (Item::Ore(Mineral::Benitoite), 4),
        (Item::Ore(Mineral::Painite), 4),
        (Item::Torch, 8),
    ];
    for (k, (item, n)) in things.into_iter().enumerate() {
        s[k] = Some(Stack::new(item, n));
    }
    s
}

/// Облучатель (x, z), сундуки с элементами — восточнее.
const IRRADIATOR_AT: Vec2 = Vec2::new(62.0, 14.0);

/// Первый проигрыватель (x, z), остальные через 1,2 м к западу; сундук с пластинками на 3 м восточнее.
const RECORDS_AT: Vec2 = Vec2::new(41.0, 14.0);

/// Угол площадки с мебелью, клетки построек: x −34..−22, z 11..17 (−30,6..−19,8 м; 9,9..15,3 м).
/// Пол рядов — на платформе (клетка 20), а не вровень с ней: вровень обе поверхности мерцали.
const FURNITURE_CELL: IVec3 = IVec3::new(-34, 21, 11);
/// Площадка с новыми и декоративными блоками (Update 6.2) к югу от сундука с ними.
const DECOR_CELL: IVec3 = IVec3::new(2, 21, 42);

// ---------- Таблички ----------

/// Табличка: подойди и посмотри на неё — внизу экрана список, что исправлено.
#[derive(Component)]
pub struct Sign(pub usize);

struct SignText {
    at: Vec2,
    title: &'static str,
    lines: &'static [&'static str],
}

const SIGNS: [SignText; 27] = [
    SignText {
        at: Vec2::new(5.0, 10.0),
        title: "Test World",
        lines: &[
            "Новое из Update 6.2: к северу за хижинами руины и лодка, к северо-востоку вход в подземную крепость.",
            "Сундуки Update 6.2 — к югу, за площадкой с кострами (там же новое из Update 5).",
            "Ещё здесь то, что исправил Prerelease Patch, и новое из Update Part 2 и 3.",
            "Рядом станции и сундук с новыми вещами, к западу мебель, у беседки лифт в шахту, к северу хижины.",
            "К югу куски мира с ключом 1: Янтарный Лес, Дюны со штабом Velora и остров.",
        ],
    },
    SignText {
        at: Vec2::new(23.0, 10.5),
        title: "Станции и вещи",
        lines: &[
            "Сундук, верстак, печь и наковальня теперь гладкие.",
            "Поставь станцию из сундука: призрак бирюзовый, «слишком близко» больше нет.",
            "Печь только плавит. «Сортировать» сортирует и открытый сундук.",
            "F в инвентаре: предмет во вторую руку и обратно. Лампа во второй руке объёмная и ярче.",
            "В сундуке картины (новая вкладка «Артефакты»), нуб, лампы и рыжая железная руда.",
        ],
    },
    SignText {
        at: Vec2::new(-7.0, -11.0),
        title: "Шахта",
        lines: &[
            "Клетка лифта гладкая, на панели стрелки по направлению и шкала ствола.",
            "Руды по этажам: редкие только глубже. Рудные камни — кучи глыб с кристаллами.",
            "Серные реки перестраиваются после копания. Факелы падают без опоры.",
            "В шахте больше FPS: поверхность под землёй не рисуется.",
            "Над шахтой можно копать вниз: яма откроется в шахту.",
        ],
    },
    SignText {
        at: Vec2::new(0.0, -52.0),
        title: "Хижины",
        lines: &["Без щелей: цоколь, рамы окон по рядам брёвен, кровля на стенах.", "Лут в сундуках разложен по случайным клеткам."],
    },
    SignText {
        at: Vec2::new(-96.0, 58.0),
        title: "Янтарный Лес",
        lines: &[
            "Вода бирюзовая и ровная, волны и блики рисует шейдер, на дне растения.",
            "Кора клёна в духе пальм. Листва шуршит, когда заходишь в крону.",
            "В пруду плавают рыбы. Крестик на стволе качается вместе с деревом.",
        ],
    },
    SignText {
        at: Vec2::new(96.0, 58.0),
        title: "Дюны",
        lines: &[
            "Кевин показывается через 3–6 секунд после входа в Дюны.",
            "Главный корпус Velora теперь в глубине Дюн. На его складе картина в рамке.",
            "/locate: метка исчезает на месте, луч идёт вверх и виден до 300 м.",
        ],
    },
    SignText {
        at: Vec2::new(240.0, 58.0),
        title: "Остров",
        lines: &[
            "Крестик на дереве качается вместе с ним от удара и ветра.",
            "За удар по крестику 2 древесины, за промах 0.",
            "Новые звуки: кирка, топор, трава, кусты, шаги, всплески.",
        ],
    },
    SignText {
        at: Vec2::new(-25.0, 7.5),
        title: "Мебель (Update Part 2)",
        lines: &[
            "Стулья, столы, пуфики и круглые тумбы — гладкие, с пиксельным шейдером.",
            "Дерево — пальма или клён, пуфики и тумбы в 10 цветах.",
            "Крафт на слесарном столе (он в сундуке): пуфик = 2 пшеницы + 2 доски, тумба = 4 камня.",
            "Покраска: белый пуфик или тумба + уголь, камень, ягоды, водоросли или морковь.",
        ],
    },
    SignText {
        at: Vec2::new(42.5, 10.5),
        title: "Проигрыватель (Update Part 2)",
        lines: &[
            "Ящик, золотая труба, диск и тонарм: игла едет от края пластинки к середине.",
            "E с пластинкой в руке — поставить, E — стоп или играть, Shift+E — достать.",
            "Пока играет пластинка, музыка биома молчит, потом возвращается сама.",
            "Новая в Update 6.2 — оранжевая «Built By Hand», крайняя у сундука.",
            "Пластинки лежат в сундуках построек. Крафт на верстаке: 10 древесины, 2 золота, 2 железа, верёвка.",
        ],
    },
    SignText {
        at: Vec2::new(14.0, 10.0),
        title: "Титры (Update Part 2)",
        lines: &[
            "Титры теперь как терминал: зелёный текст, мерцание, ASCII-картинки по бокам.",
            "В конце значок, DREAMORE и DEMO: появляются, резко вырастают, разлетаются звёздочки.",
            "Картинка идёт точно по песне титров. Посмотреть: /sector ending.",
        ],
    },
    SignText {
        at: Vec2::new(32.5, 10.5),
        title: "Субтитры (Update Part 3)",
        lines: &[
            "Настройки → Звук → Субтитры. По умолчанию выключены.",
            "Подписи к звукам в правом нижнем углу, поверх всего интерфейса.",
            "Стрелка < или > показывает, с какой стороны звук. Звук кончился — строка медленно гаснет.",
        ],
    },
    SignText {
        at: Vec2::new(52.5, 10.5),
        title: "Улитки и хомячки (Update Part 3)",
        lines: &[
            "Улитки трёх размеров медленно ползут по траве и оставляют едва заметный след.",
            "Удар по улитке — панцирь (в сундуке 8 штук): рукоять или вставка на наковальне, между железом и золотом.",
            "Хомячки редкие, чаще в Янтарном лесу, по 2–3, прячутся в траве. Не бей их.",
            "Здесь травы нет, поэтому хомячки сами не появляются: /critter hamster 3 или /critter snail 3.",
        ],
    },
    SignText {
        at: Vec2::new(64.5, 10.5),
        title: "Облучатель (Update Part 3)",
        lines: &[
            "У элементов таблицы Ларбадора теперь свои иконки и модели по описаниям, а не одинаковые ампулы.",
            "Камень с синим отливом, ступенчатый висмут, натёки, жеода, семечко с корнями, пушистые тайные клетки.",
            "Ампулами остались Сомниум (сонный туман) и Корониум — он «пойман в банку».",
            "В двух сундуках рядом — все 26 элементов и цветы. Рецепты и таблица не менялись.",
        ],
    },
    SignText {
        at: Vec2::new(74.5, 10.5),
        title: "Пчёлы и цветы (Update Part 3)",
        lines: &[
            "Пчёлы летают между цветами и ульями на деревьях. Улей можно срубить топором.",
            "Цветы режутся косой или мечом, из них — красители для пуфиков и тумб.",
            "Здесь деревьев и травы нет: /bees — полянка с пчёлами, /bees hive — улей на ближайшее дерево.",
        ],
    },
    SignText {
        at: Vec2::new(8.0, 24.5),
        title: "Огонь (Update 5)",
        lines: &[
            "Первый костёр горит: языки пламени вспыхивают вразнобой, сверху мягкий дым.",
            "Второй погас: у него теперь есть тень. Зажечь — E с древесиной в руке.",
            "Печь из острых камней, внутри живое пламя: положи топливо и что-нибудь на плавку.",
        ],
    },
    SignText {
        at: Vec2::new(21.0, 24.5),
        title: "Картинка и свет (Update 5)",
        lines: &[
            "Пиксели вблизи и на руках крупнее, вдали мельче. Тени в углах и под предметами темнее.",
            "Зум — держи Z, колесо меняет силу.",
            "Звёзды не дрожат при повороте камеры. Комету вызывает /sky comet (ночью).",
            "В сундуке дрова, уголь и вещи разного веса — их интересно бросать в пруд.",
        ],
    },
    SignText {
        at: Vec2::new(-9.0, 10.0),
        title: "Меню и терминалы (Update 5)",
        lines: &[
            "Курсор гладкий и синий, на кнопках переливается в оранжево-фиолетовый. Виден и при командной строке.",
            "В Esc-меню музыка стихает, потом продолжается с того же места.",
            "Смерть: отчёт терминала слева внизу (/death drown). Луч маяка закрывают стены.",
        ],
    },
    SignText {
        at: Vec2::new(-56.0, 106.0),
        title: "Вода (Update 5)",
        lines: &[
            "Вода поднимается и опускается, кромка ходит по берегу. Пена рваная, без белой обводки.",
            "Прыгни с берега или брось вещь: капли, струйка и круги, чем тяжелее, тем сильнее.",
        ],
    },
    SignText {
        at: Vec2::new(80.0, 58.0),
        title: "Марево (Update 5)",
        lines: &[
            "Днём в Дюнах воздух вдали дрожит, над песком бегут светлые волны. Ночью марева нет.",
        ],
    },
    SignText {
        at: Vec2::new(112.0, 58.0),
        title: "Кевин (Update 5)",
        lines: &[
            "Песок бьёт струями, по земле катится вал пыли, с тела сыплются ручейки.",
            "За бугром тянется борозда, от ударов по песку идут волны, остаётся воронка с валом.",
            "Позвать: /kevin near — проплывёт рядом, /kevin god и /kevin attack front — бросок без урона.",
        ],
    },
    SignText {
        at: Vec2::new(31.0, 24.5),
        title: "Трава и камыш (Update 5)",
        lines: &[
            "В Янтарном Лесу своя трава, с неё падает оранжевая: три пучка — верёвка. Траву косит и топор.",
            "Камыш у воды срезается косой: три — верёвка, два — коричневый краситель (верстак).",
            "Листва клёнов из мелких граней, крутые склоны холмов больше не лысые.",
            "Всё для проверки — в сундуке у кострищ слева.",
        ],
    },
    SignText {
        at: Vec2::new(-18.0, 10.0),
        title: "Кнопки и картина (Update 5)",
        lines: &[
            "Создание мира: кнопки в цвет режима — золотые, закатные, красные. Пиксели бегут по краю при наклоне.",
            "Возьми картину из сундука и нажми I: она полетает перед лицом и сама вернётся.",
        ],
    },
    SignText {
        at: Vec2::new(20.0, 29.5),
        title: "Инструменты и саженцы (Update 6.2)",
        lines: &[
            "В сундуке бенитоитовые инструменты с новым узором и лопаты с кованой рукоятью.",
            "Саженцы и компост: сажать в Янтарном Лесу или на острове, у ростка четыре стадии. Быстро вырастить: /tree young.",
            "Новые звуки: прыжок, ветер при падении, пчёлы, хомяк, листва.",
        ],
    },
    SignText {
        at: Vec2::new(-22.0, -99.0),
        title: "Подводные руины (Update 6.2)",
        lines: &[
            "Три вида посуху: кольцо-врата, лестница в никуда, ротонда. Вход смотрит сюда.",
            "На плитах светятся знаки: E — прочитать, запись останется в КПК. У каждых руин сундук.",
            "Под водой их ищи в обычном мире: /locate structure sunken_ruins.",
            "Секрет: в каждых руинах и в крепости спрятан проектор с зелёной линзой. Он изредка мигает.",
        ],
    },
    SignText {
        at: Vec2::new(60.0, -101.0),
        title: "Торговая лодка (Update 6.2)",
        lines: &[
            "Вход через пробоину в правом борту, дальше трюм, лестница, палуба и рубка.",
            "В рубке книга торговца (E) и сундук, второй сундук в трюме.",
            "В обычном мире она на мели: /locate structure trading_boat.",
        ],
    },
    SignText {
        at: Vec2::new(107.0, -55.0),
        title: "Подземная крепость (Update 6.2)",
        lines: &[
            "За кольцом ступени вниз: прихожая, провал с мостами, зал кольца, архив и жилой зал.",
            "Сорвался в провал — вдоль стены есть лестница наверх, на дне сундук.",
            "Западный мост рухнул: в жилой зал ведёт ход из зала кольца. Проверь факелы и блоки внутри.",
        ],
    },
    SignText {
        at: Vec2::new(-84.0, -44.0),
        title: "Царь-Древо (Update 6.2)",
        lines: &[
            "Два на мир. В круге 44 м от ствола здоровье понемногу растёт, даже у голодного.",
            "Приходи ночью: крона, нити, трава и грибы горят. У корней плита с надписью (E).",
            "Копать и пахать в саду нельзя. В обычном мире: /locate structure king_tree.",
        ],
    },
];

/// Строки таблички; у шахты — ещё этаж серной пещеры этого мира.
fn sign_lines(i: usize) -> Vec<String> {
    let mut out: Vec<String> = SIGNS[i].lines.iter().map(|l| l.to_string()).collect();
    if i == 2
        && let Some(z) = crate::camp::mine::zones().first()
    {
        let floor = (1.0 + (-18.0 - z.center.y) / 16.0).round().max(1.0) as i32;
        out.insert(3, format!("Серная пещера — этаж {floor}."));
    }
    out
}

/// Модель таблички: столбик и доска с бирюзовой каймой.
fn sign_mesh() -> Mesh {
    use crate::structures::geo::Geo;
    let mut g = Geo::default();
    let wood = [0.55, 0.38, 0.22];
    let board = [0.80, 0.66, 0.46];
    let trim = [0.20, 0.72, 0.70];
    g.log(Vec3::new(0.0, -0.3, 0.0), Vec3::new(0.0, 1.15, 0.0), 0.06, wood);
    g.rbox_ex(Vec3::new(0.0, 1.25, 0.0), Vec3::new(0.62, 0.36, 0.06), 0.04, move |_, _| trim, 0.0, None);
    g.rbox_ex(Vec3::new(0.0, 1.25, 0.0), Vec3::new(0.56, 0.30, 0.075), 0.03, move |_, _| board, 0.0, None);
    g.build()
}

/// Таблички ставятся при каждом входе в мир патча и убираются в другом мире.
fn signs(
    mut commands: Commands,
    screen: Res<crate::menu::Screen>,
    have: Query<Entity, With<Sign>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut cache: Local<Option<(Handle<Mesh>, Handle<StandardMaterial>)>>,
) {
    if !active() {
        for e in &have {
            commands.entity(e).despawn();
        }
        return;
    }
    if *screen != crate::menu::Screen::Playing || !have.is_empty() {
        return;
    }
    let (mesh, mat) = cache
        .get_or_insert_with(|| (meshes.add(sign_mesh()), mats.add(StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.9, ..default() })))
        .clone();
    for (i, s) in SIGNS.iter().enumerate() {
        let y = crate::world::terrain::surface_y(s.at.x, s.at.y);
        // Доской к спавну (к 0 0): её видно, когда идёшь от лагеря.
        let to = -s.at;
        let yaw = to.x.atan2(to.y);
        commands.spawn((Sign(i), Mesh3d(mesh.clone()), MeshMaterial3d(mat.clone()), Transform::from_xyz(s.at.x, y, s.at.y).with_rotation(Quat::from_rotation_y(yaw))));
    }
}

#[derive(Component)]
struct SignPanel;
#[derive(Component)]
struct SignTitle;
#[derive(Component)]
struct SignBody;

/// Панель внизу экрана с текстом таблички, на которую смотрит игрок (ближе 4 м).
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn sign_panel(
    mut commands: Commands,
    fonts: Option<Res<crate::style::Fonts>>,
    screen: Res<crate::menu::Screen>,
    ui: Res<crate::inventory::InventoryUi>,
    camera: Query<&GlobalTransform, With<crate::player::PlayerCamera>>,
    signs: Query<(&Sign, &GlobalTransform)>,
    mut panel: Query<&mut Visibility, With<SignPanel>>,
    mut texts: ParamSet<(Query<&mut Text, With<SignTitle>>, Query<&mut Text, With<SignBody>>)>,
    mut shown: Local<Option<usize>>,
) {
    let Ok(mut vis) = panel.single_mut() else {
        let Some(f) = fonts else { return };
        commands
            .spawn((
                SignPanel,
                Node { position_type: PositionType::Absolute, bottom: Val::Percent(27.0), width: Val::Percent(100.0), justify_content: JustifyContent::Center, ..default() },
                Visibility::Hidden,
                GlobalZIndex(5),
            ))
            .with_children(|p| {
                p.spawn((
                    Node {
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(4.0),
                        max_width: Val::Px(760.0),
                        padding: UiRect::axes(Val::Px(20.0), Val::Px(12.0)),
                        border_radius: BorderRadius::all(Val::Px(12.0)),
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.03, 0.08, 0.12, 0.78)),
                ))
                .with_children(|b| {
                    b.spawn((SignTitle, Text::new(""), f.text(22.0), TextColor(Color::srgb(0.55, 0.95, 0.90))));
                    b.spawn((SignBody, Text::new(""), f.text(17.0), TextColor(Color::WHITE)));
                });
            });
        return;
    };
    let target = (|| {
        if *screen != crate::menu::Screen::Playing || ui.open {
            return None;
        }
        let cam = camera.single().ok()?;
        let (eye, fwd) = (cam.translation(), cam.forward());
        signs
            .iter()
            .filter_map(|(s, tf)| {
                let to = tf.translation() + Vec3::Y * 1.25 - eye;
                let d = to.length();
                (d < 4.0 && to.normalize_or_zero().dot(*fwd) > 0.6).then_some((s.0, d))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    })();
    vis.set_if_neq(if target.is_some() { Visibility::Inherited } else { Visibility::Hidden });
    let Some(i) = target else {
        *shown = None;
        return;
    };
    if *shown == Some(i) {
        return;
    }
    *shown = Some(i);
    if let Ok(mut t) = texts.p0().single_mut() {
        t.0 = SIGNS[i].title.to_string();
    }
    if let Ok(mut t) = texts.p1().single_mut() {
        t.0 = sign_lines(i).iter().map(|l| format!("• {l}")).collect::<Vec<_>>().join("\n");
    }
}

pub struct PatchWorldPlugin;

impl Plugin for PatchWorldPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (furnish.run_if(crate::save::world_ready), signs, sign_panel));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{brooks, terrain};

    fn range(c: Vec2, half: i32) -> (f32, f32) {
        let (mut lo, mut hi) = (f32::MAX, f32::MIN);
        for z in (-half..=half).step_by(4) {
            for x in (-half..=half).step_by(4) {
                let h = terrain::raw_height(c.x as i32 + x, c.y as i32 + z);
                lo = lo.min(h);
                hi = hi.max(h);
            }
        }
        (lo, hi)
    }

    /// Средняя высота настоящего рельефа по краю окна.
    fn border(w: &Window) -> f32 {
        let (mut sum, mut n) = (0.0, 0.0);
        for i in 0..=32 {
            let t = i as f32 / 32.0;
            for (x, z) in [(t, 0.0), (t, 1.0), (0.0, t), (1.0, t)] {
                let p = w.min.as_vec2() + w.size.as_vec2() * Vec2::new(x, z) + w.shift.as_vec2();
                sum += terrain::raw_height(p.x as i32, p.y as i32);
                n += 1.0;
            }
        }
        sum / n
    }

    /// Карта воды у пруда: уровень воды и глубина по узлам сетки.
    /// cargo test print_patch_water -- --ignored --nocapture
    /// Площадки с блоками лежат на ровной платформе, а не вровень с ней (иначе мерцание), и не лезут в окна.
    #[test]
    fn block_floors_lie_on_the_platform() {
        use crate::building::grid::CELL;
        for (cell, w, d) in [(FURNITURE_CELL, 16, 11), (DECOR_CELL, 23, 13)] {
            assert!(((cell.y - 1) as f32 * CELL - PLATFORM_Y).abs() < 0.01, "{cell}");
            for (x, z) in [(-1, -1), (w, -1), (-1, d), (w, d)] {
                let p = (cell + IVec3::new(x, 0, z)).as_vec3() * CELL;
                assert!(WINDOWS.iter().all(|o| !o.contains(p.x, p.z)), "{p}");
            }
        }
    }

    #[test]
    #[ignore]
    fn print_patch_water() {
        let _g = terrain::lock_seed(SEED);
        for (what, deep) in [("уровень", false), ("глубина", true)] {
            println!("{what}");
            for z in 100..136 {
                let row: String = (-90..-44)
                    .map(|x| match brooks::level_at(x as f32, z as f32) {
                        Some(l) if deep => format!("{:5.2}", l - terrain::node_height(x, z)),
                        Some(l) => format!("{l:5.1}"),
                        None => "    .".into(),
                    })
                    .collect();
                println!("{z:4} {row}");
            }
        }
    }

    /// Пруды мира патча для снимков: cargo test print_patch_ponds -- --ignored --nocapture
    #[test]
    #[ignore]
    fn print_patch_ponds() {
        let _g = terrain::lock_seed(SEED);
        for (c, r, l, d) in brooks::pond_list() {
            println!("POND {:.1} {:.1} r={r:.1} level={l:.2} depth={d:.2}", c.x, c.y);
        }
        for (p, d, l, k) in brooks::river_samples().into_iter().step_by(4) {
            println!("RIVER {k} {:.1} {:.1} dir {:.2} {:.2} level={l:.2}", p.x, p.y, d.x, d.y);
        }
    }

    #[test]
    fn patch_world_is_a_platform_with_real_pieces_of_world_one() {
        let _g = terrain::lock_seed(SEED);
        assert_eq!(terrain::world_seed(), SOURCE);
        assert!(active());
        // Платформа ровная.
        assert_eq!(terrain::raw_height(40, -30), PLATFORM_Y);
        assert_eq!(terrain::biome_at(40.0, -30.0), terrain::Biome::Dream);
        // В глубине окна — настоящий рельеф мира 1, опущенный на `lift`.
        for w in WINDOWS {
            let c = w.center();
            let (x, z) = (c.x as i32, c.y as i32);
            let real = real(|| terrain::raw_height(x + w.shift.x, z + w.shift.y));
            assert!((terrain::raw_height(x, z) - (real - w.lift)).abs() < 1e-4, "{}", w.name);
            // Края окна сходятся с платформой.
            assert_eq!(terrain::raw_height(w.min.x, z), PLATFORM_Y, "{}", w.name);
        }
        // Нигде в окнах не ниже 16 м: моря там быть не должно.
        for w in WINDOWS {
            for z in (w.min.y..w.max().y).step_by(2) {
                for x in (w.min.x..w.max().x).step_by(2) {
                    assert!(terrain::raw_height(x, z) > 16.0, "{} {x} {z}", w.name);
                    assert!(!crate::water::is_sea(x as f32, z as f32), "{} {x} {z}", w.name);
                }
            }
        }
        assert_eq!(terrain::biome_at(WINDOWS[0].center().x, WINDOWS[0].center().y), terrain::Biome::Amber);
        assert_eq!(terrain::biome_at(WINDOWS[1].center().x, WINDOWS[1].center().y), terrain::Biome::Dunes);
        // В лесу пруд с водой ниже кромки и рыбами (пруды в координатах платформы).
        let ponds = brooks::pond_list();
        assert!(!ponds.is_empty());
        for (c, _, level, _) in &ponds {
            assert!(WINDOWS[0].contains(c.x, c.y));
            assert_eq!(brooks::level_at(c.x, c.y), Some(*level));
            assert!(terrain::node_height(c.x as i32, c.y as i32) < level - 0.3);
        }
        // Клёны и прочая природа стоят на земле окна, на платформе ничего нет.
        let area = crate::nature::Area { min: WINDOWS[0].min.as_vec2(), max: WINDOWS[0].max().as_vec2() };
        let plan = crate::nature::plan_area(area);
        assert!(plan.iter().filter(|p| p.kind == crate::nature::Kind::Palm).count() > 3);
        for p in &plan {
            assert!((p.pos.y - terrain::surface_y(p.pos.x, p.pos.z)).abs() < 1.2, "{:?} {} ground {}", p.kind, p.pos, terrain::surface_y(p.pos.x, p.pos.z));
        }
        assert!(crate::nature::plan_area(crate::nature::Area { min: Vec2::new(40.0, -60.0), max: Vec2::new(72.0, -28.0) }).is_empty());
        // Таблички стоят на сухом месте.
        for s in &SIGNS {
            assert!(brooks::level_at(s.at.x, s.at.y).is_none(), "{} в воде", s.title);
        }
        // Хижины на платформе, штаб — в Дюнах.
        let hq = sites().into_iter().find(|s| s.kind == Kind::Hq).unwrap();
        assert_eq!(terrain::biome_at(hq.pos.x, hq.pos.y), terrain::Biome::Dunes);
        let c = WINDOWS[1].center();
        let w = WINDOWS[1];
        let h = real(|| terrain::raw_height(c.x as i32 + w.shift.x, c.y as i32 + w.shift.y)) - w.lift;
        assert!((HQ_LEVEL - h).abs() < 0.05, "HQ_LEVEL = {h:.2}");
    }

    /// cargo test explore_seed1 -- --ignored --nocapture
    #[test]
    #[ignore]
    fn explore_seed1() {
        let _g = terrain::lock_seed(1);
        for w in WINDOWS {
            let c = w.center() + w.shift.as_vec2();
            let (lo, hi) = range(c, w.size.x.max(w.size.y) / 2);
            println!("WINDOW {} border {:.1} range {lo:.1}..{hi:.1} lift now {}", w.name, border(&w), w.lift);
        }
        for (x, z) in [(150, 150), (-150, 150), (150, -150), (-150, -150), (200, 0), (0, 200), (-200, 0), (240, 100), (100, 240), (-240, 100)] {
            let c = Vec2::new(x as f32, z as f32);
            let (lo, hi) = range(c, 48);
            println!("ISLAND {x} {z} box {lo:.1}..{hi:.1} sea {}", crate::water::WATER_Y);
        }
        let _ = brooks::pond_list();
    }
}
