//! Где стоят постройки: всё из зерна мира, как речки (`world::brooks`) и подводные туннели.
//! Сохранять места не нужно: с тем же зерном они встают туда же, а после выгрузки чанка
//! постройка ставится заново на то же место (одна на место, без копий).
//!
//! Места выбираются по рельефу «без построек» (`terrain::raw_height`), потом площадка
//! выравнивается (`flatten` в `terrain::natural_height`), деревья и камни на ней не растут.

use crate::world::{brooks, terrain};
use bevy::prelude::*;
use std::collections::HashMap;
use std::f32::consts::FRAC_PI_2;
use std::sync::RwLock;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Kind {
    Well,
    Mine,
    Camp,
    Tower,
    Cabin,
    Bridge,
    Storage,
    Outpost,
    /// Главный корпус Velora: один на мир, далеко, с люком в технический сектор.
    Hq,
    /// Подводные руины (6.2): на глубоком дне у архипелага (`sunken.rs`).
    Ruins,
    /// Брошенная торговая лодка (6.2): одна на мир, на мели у берега (`boat.rs`).
    Boat,
    /// Подземная крепость (6.2): одна на мир, снаружи только ворота (`fort.rs`).
    Fort,
    /// Царь-Древо (6.2): одно на мир, святилище (`king.rs`).
    King,
}

impl Kind {
    pub const ALL: [Kind; 13] =
        [Kind::Well, Kind::Mine, Kind::Camp, Kind::Tower, Kind::Cabin, Kind::Bridge, Kind::Storage, Kind::Outpost, Kind::Hq, Kind::Ruins, Kind::Boat, Kind::Fort, Kind::King];

    /// Стоит в море: площадка ниже воды, место ищется отдельно (`sea_sites`).
    pub fn at_sea(self) -> bool {
        matches!(self, Kind::Ruins | Kind::Boat)
    }

    /// Появилась в 6.2: место ищется после остальных, номер с `SEA_ID`, прежнего не сдвигает.
    pub fn late(self) -> bool {
        self.at_sea() || matches!(self, Kind::Fort | Kind::King)
    }

    /// Имя для /locate.
    pub fn id(self) -> &'static str {
        match self {
            Kind::Well => "old_well",
            Kind::Mine => "abandoned_mine",
            Kind::Camp => "abandoned_camp",
            Kind::Tower => "observation_tower",
            Kind::Cabin => "abandoned_cabin",
            Kind::Bridge => "old_bridge",
            Kind::Storage => "mining_storage",
            Kind::Outpost => "velora_center",
            Kind::Hq => "velora_hq",
            Kind::Ruins => "sunken_ruins",
            Kind::Boat => "trading_boat",
            Kind::Fort => "underground_fortress",
            Kind::King => "king_tree",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Kind::Well => "Старый колодец",
            Kind::Mine => "Заброшенная шахта",
            Kind::Camp => "Заброшенный лагерь",
            Kind::Tower => "Смотровая вышка",
            Kind::Cabin => "Заброшенная хижина",
            Kind::Bridge => "Старый мост",
            Kind::Storage => "Склад шахтёров",
            Kind::Outpost => "Velora Center",
            Kind::Hq => "Главный корпус Velora",
            Kind::Ruins => "Подводные руины",
            Kind::Boat => "Брошенная торговая лодка",
            Kind::Fort => "Подземная крепость",
            Kind::King => "Царь-Древо",
        }
    }

    pub fn from_id(s: &str) -> Option<Kind> {
        // Старое имя станции (до 2026-12-04) тоже понимаем.
        let s = if s == "velora_outpost" { "velora_center" } else { s };
        Kind::ALL.into_iter().find(|k| k.id() == s)
    }

    /// Половины площадки (в осях постройки) и её центр.
    pub fn pad(self) -> (Vec2, Vec2) {
        match self {
            Kind::Well => (Vec2::ZERO, Vec2::splat(2.5)),
            Kind::Mine => (Vec2::new(0.0, -4.5), Vec2::new(5.0, 4.5)),
            Kind::Camp => (Vec2::ZERO, Vec2::splat(8.0)),
            Kind::Tower => (Vec2::ZERO, Vec2::splat(3.5)),
            Kind::Cabin => (Vec2::new(0.0, -0.8), Vec2::new(5.8, 5.0)),
            Kind::Bridge => (Vec2::ZERO, Vec2::ZERO),
            Kind::Storage => (Vec2::ZERO, Vec2::new(7.0, 5.5)),
            Kind::Outpost => (Vec2::new(0.0, -3.3), Vec2::new(11.5, 7.2)),
            Kind::Hq => (Vec2::new(0.0, 3.0), Vec2::new(22.0, 19.0)),
            Kind::Ruins => (Vec2::ZERO, Vec2::splat(8.0)),
            Kind::Boat => (Vec2::new(0.0, 0.5), Vec2::new(3.6, 7.0)),
            // От мощёной площадки у ворот до земли над началом хода.
            Kind::Fort => (Vec2::new(0.0, 3.5), Vec2::new(5.5, 12.5)),
            Kind::King => (Vec2::ZERO, Vec2::splat(10.0)),
        }
    }

    /// Сколько вариантов у постройки (`Site::variant`): другое расположение и детали.
    /// Площадка для выбора места в мире: у Velora Center — старая, маленькая, чтобы постройки
    /// в уже созданных мирах не сдвинулись после того, как станцию увеличили.
    fn place_pad(self) -> (Vec2, Vec2) {
        match self {
            Kind::Outpost => (Vec2::ZERO, Vec2::new(9.0, 7.5)),
            // Изба выросла 2026-12-10: место выбирается по старой площадке (старые миры не сдвигаются).
            Kind::Cabin => (Vec2::new(0.0, 0.5), Vec2::new(4.5, 4.5)),
            k => k.pad(),
        }
    }

    pub fn variants(self) -> u8 {
        match self {
            Kind::Mine | Kind::Bridge => 2,
            Kind::Hq | Kind::Boat | Kind::Fort | Kind::King => 1,
            _ => 3,
        }
    }

    /// Насколько может гулять высота площадки до выравнивания, м.
    fn slope(self) -> f32 {
        match self {
            Kind::Well => 1.4,
            Kind::Tower => 1.6,
            Kind::Cabin => 1.6,
            Kind::Camp => 1.8,
            Kind::Storage => 2.0,
            Kind::Mine => 2.0,
            Kind::Outpost => 2.2,
            Kind::Hq => 5.0,
            Kind::Bridge => 9.0,
            Kind::Ruins => 3.4,
            Kind::Boat => 3.0,
            Kind::Fort => 3.4,
            Kind::King => 4.0,
        }
    }

    /// Радиус постройки для расстояний между ними.
    fn radius(self) -> f32 {
        match self {
            Kind::Well => 6.0,
            Kind::Mine => 30.0,
            Kind::Camp => 13.0,
            Kind::Tower => 8.0,
            Kind::Cabin => 9.0,
            Kind::Bridge => 12.0,
            Kind::Storage => 11.0,
            Kind::Outpost => 14.0,
            Kind::Hq => 32.0,
            Kind::Ruins => 14.0,
            Kind::Boat => 12.0,
            Kind::Fort => 16.0,
            Kind::King => 32.0,
        }
    }
}

/// Одна постройка.
#[derive(Clone, Copy, Debug)]
pub struct Site {
    pub id: u32,
    pub kind: Kind,
    /// Центр (целые метры: дыра шахты совпадает с клетками рельефа).
    pub pos: Vec2,
    /// Поворот четвертями круга: коробки столкновений остаются вдоль осей.
    pub turn: u8,
    /// Высота площадки (у моста — верх настила у берегов, у шахты — площадка у входа).
    pub level: f32,
    /// Мост: ширина воды между берегами, м.
    pub span: f32,
    pub seed: u64,
}

/// Шахта: насколько пол ходов ниже площадки, ход у входа (открытая траншея с пандусом).
pub const MINE_DROP: f32 = 4.5;
pub const TRENCH_HALF: f32 = 2.0;
pub const TRENCH_LEN: f32 = 10.0;

/// Ход шахты: прямоугольник (в осях постройки, x0, z0, x1, z1) и высота свода над полом.
#[derive(Clone, Copy, Debug)]
pub struct Drift {
    pub lo: Vec2,
    pub hi: Vec2,
    pub height: f32,
}

const fn drift(x0: f32, z0: f32, x1: f32, z1: f32, h: f32) -> Drift {
    Drift { lo: Vec2::new(x0, z0), hi: Vec2::new(x1, z1), height: h }
}

/// Прежние ходы-коробки заброшенной шахты: по ним выбирается место (над ними земля выше
/// свода, `fits`), чтобы шахты в старых мирах остались на своих местах.
pub const DRIFTS: [Drift; 5] = [
    // Главный ход от портала.
    drift(-1.6, 9.0, 1.6, 33.5, 3.0),
    // Зал.
    drift(-4.5, 32.0, 4.5, 41.0, 3.6),
    // Восточный штрек.
    drift(3.5, 35.0, 17.0, 38.2, 2.9),
    // Западный штрек, в конце завал.
    drift(-13.0, 35.0, -3.5, 38.2, 2.9),
    // Северный тупик.
    drift(-1.6, 40.0, 1.6, 52.0, 2.9),
];

/// Ход заброшенной шахты в объёме камня (`camp::oldmine`): отрезок по полу (оси постройки),
/// полуширина и высота свода. Ровный пол, отвесные стены, плоский свод, концы скруглены.
#[derive(Clone, Copy, Debug)]
pub struct OldTunnel {
    pub a: Vec2,
    pub b: Vec2,
    pub w: f32,
    pub h: f32,
    /// Ход всегда есть (над ним земля проверена при выборе места, `fits`). Остальные
    /// прорезаются только там, где над сводом хватает земли.
    pub sure: bool,
    /// Пол хода относительно верхнего этажа (нижние этажи шахты с лифтом — ниже на `FLOOR_GAP`).
    pub y: f32,
}

const fn tun(ax: f32, az: f32, bx: f32, bz: f32, w: f32, h: f32, sure: bool) -> OldTunnel {
    OldTunnel { a: Vec2::new(ax, az), b: Vec2::new(bx, bz), w, h, sure, y: 0.0 }
}

/// Ход нижнего этажа `k` шахты с лифтом (всегда прорезан: глубоко под землёй).
const fn low(k: u8, ax: f32, az: f32, bx: f32, bz: f32, w: f32, h: f32) -> OldTunnel {
    OldTunnel { a: Vec2::new(ax, az), b: Vec2::new(bx, bz), w, h, sure: true, y: -(k as f32) * FLOOR_GAP }
}

/// Шахта с лифтом (вариант 2 заброшенной шахты, просьба 2026-12-04): ствол в углу зала,
/// от 2 до 4 этажей. Этажи — свои «биомы»: янтарный, серный, ледяной.
pub const LIFT_SHAFT: Vec2 = Vec2::new(-3.0, 41.5);
/// Полуширина ствола, м.
pub const SHAFT_HALF: f32 = 1.2;
/// Между полами этажей, м.
pub const FLOOR_GAP: f32 = 6.0;

/// Ходы нижних этажей (этаж 1 — под верхним).
pub const LOWER_TUNNELS: [OldTunnel; 15] = [
    // Этаж 1, янтарный: площадка у ствола, ход на юг и камера на востоке, ход на северо-запад.
    low(1, -3.0, 41.5, -3.0, 41.5, 2.6, 3.0),
    low(1, -3.0, 41.5, -3.0, 26.0, 1.6, 3.0),
    low(1, -3.0, 26.0, 9.0, 26.0, 1.6, 3.0),
    low(1, 9.0, 26.0, 9.0, 21.5, 3.0, 3.4),
    low(1, -3.0, 41.5, -11.0, 49.0, 1.5, 2.9),
    // Этаж 2, серный: на восток и север, камера в конце; ход на юго-запад.
    low(2, -3.0, 41.5, -3.0, 41.5, 2.6, 3.0),
    low(2, -3.0, 41.5, 10.0, 41.5, 1.6, 3.0),
    low(2, 10.0, 41.5, 10.0, 53.0, 1.6, 3.0),
    low(2, 10.0, 53.0, 13.0, 56.0, 3.0, 3.4),
    low(2, -3.0, 41.5, -10.0, 24.0, 1.5, 2.9),
    // Этаж 3, ледяной: на север к большой камере, на юго-восток.
    low(3, -3.0, 41.5, -3.0, 41.5, 2.6, 3.0),
    low(3, -3.0, 41.5, -3.0, 55.0, 1.6, 3.0),
    low(3, -3.0, 55.0, 4.0, 56.5, 3.2, 3.6),
    low(3, -3.0, 41.5, 8.0, 34.0, 1.5, 3.0),
    low(3, 8.0, 34.0, 14.0, 20.0, 1.5, 3.0),
];

/// Ходы заброшенной шахты (этап B второго отзыва: как шахта лагеря, в объёме породы).
pub const OLD_TUNNELS: [OldTunnel; 8] = [
    // Главный ход от портала.
    tun(0.0, 7.0, 0.0, 33.0, 1.7, 3.0, true),
    // Зал.
    tun(0.0, 34.0, 0.0, 39.0, 4.5, 3.6, true),
    // Восточный штрек (колея до вагонетки с сундуком).
    tun(3.0, 36.6, 15.6, 36.6, 1.6, 2.9, true),
    // Западный штрек, в конце завал.
    tun(-3.0, 36.6, -11.6, 36.6, 1.6, 2.9, true),
    // Северный ход.
    tun(0.0, 40.0, 0.0, 50.0, 1.6, 2.9, true),
    // Поворот на северо-восток и рудная камера в конце.
    tun(0.0, 50.0, 5.0, 55.0, 1.5, 2.8, false),
    tun(6.5, 56.5, 8.5, 57.5, 2.8, 3.3, false),
    // Боковой ход из западного штрека на север.
    tun(-7.0, 37.0, -8.5, 46.0, 1.4, 2.7, false),
];

/// Рамка ходов заброшенной шахты (оси постройки), без запаса.
pub fn old_tunnels_rect() -> (Vec2, Vec2) {
    let (mut lo, mut hi) = (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN));
    for t in OLD_TUNNELS {
        lo = lo.min(t.a.min(t.b) - Vec2::splat(t.w));
        hi = hi.max(t.a.max(t.b) + Vec2::splat(t.w));
    }
    (lo, hi)
}

const BLEND: f32 = 6.0;
/// Ячейка поиска мест, м.
const CELL: f32 = 32.0;

impl Site {
    pub fn rot(&self) -> Quat {
        Quat::from_rotation_y(self.turn as f32 * FRAC_PI_2)
    }

    pub fn to_world(self, l: Vec2) -> Vec2 {
        self.pos + (self.rot() * Vec3::new(l.x, 0.0, l.y)).xz()
    }

    pub fn to_local(self, w: Vec2) -> Vec2 {
        let d = w - self.pos;
        (self.rot().inverse() * Vec3::new(d.x, 0.0, d.y)).xz()
    }

    /// Вариант постройки, с 1 (`/locate structure abandoned_mine 2`, `/place old_well 3`).
    pub fn variant(&self) -> u8 {
        1 + ((self.seed >> 33) % self.kind.variants() as u64) as u8
    }

    /// Этажей у заброшенной шахты: у шахты с лифтом (вариант 2) от 2 до 4, у прочих 1.
    pub fn mine_floors(&self) -> usize {
        if self.kind == Kind::Mine && self.variant() == 2 { 2 + ((self.seed >> 8) % 3) as usize } else { 1 }
    }

    /// Все ходы шахты: верхний этаж и нижние, сколько их есть.
    pub fn old_tunnels(&self) -> Vec<OldTunnel> {
        let n = self.mine_floors() as f32;
        OLD_TUNNELS.iter().chain(LOWER_TUNNELS.iter().filter(|t| -t.y / FLOOR_GAP < n - 0.5)).copied().collect()
    }

    pub fn origin(&self) -> Vec3 {
        Vec3::new(self.pos.x, self.level, self.pos.y)
    }

    /// Выровненные площадки: центр, половины (в осях постройки), высота.
    pub fn pads(&self) -> Vec<(Vec2, Vec2, f32)> {
        match self.kind {
            Kind::Bridge => {
                let x = self.span * 0.5 + 1.25;
                vec![(Vec2::new(x, 0.0), Vec2::new(1.25, 1.6), self.level), (Vec2::new(-x, 0.0), Vec2::new(1.25, 1.6), self.level)]
            }
            k => {
                let (c, h) = k.pad();
                vec![(c, h, self.level)]
            }
        }
    }

    /// Пол ходов шахты.
    pub fn mine_floor(&self) -> f32 {
        self.level - MINE_DROP
    }

    /// Пол траншеи у входа: от площадки вниз к порталу.
    pub fn trench_floor(&self, z: f32) -> f32 {
        self.level - MINE_DROP * (z / TRENCH_LEN).clamp(0.0, 1.0)
    }

    /// Рамка всего, на что постройка влияет (мир), с запасом.
    pub fn reach(&self) -> (Vec2, Vec2) {
        let mut pts: Vec<Vec2> = Vec::new();
        for (c, h, _) in self.pads() {
            let e = h + Vec2::splat(BLEND + 2.0);
            pts.push(c - e);
            pts.push(c + e);
        }
        if self.kind == Kind::Mine {
            let (lo, hi) = old_tunnels_rect();
            pts.push(lo - Vec2::splat(4.0));
            pts.push(hi + Vec2::splat(4.0));
        }
        if self.kind == Kind::Fort {
            let (lo, hi) = super::fort::rect();
            pts.push(lo - Vec2::splat(5.0));
            pts.push(hi + Vec2::splat(5.0));
        }
        if self.kind == Kind::King {
            pts.push(Vec2::splat(-super::king::GARDEN - 1.0));
            pts.push(Vec2::splat(super::king::GARDEN + 1.0));
        }
        let (mut lo, mut hi) = (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN));
        for p in pts {
            let w = self.to_world(p);
            lo = lo.min(w);
            hi = hi.max(w);
        }
        (lo, hi)
    }
}

/// Насколько точка вне прямоугольника (0 внутри).
fn outside(p: Vec2, c: Vec2, h: Vec2) -> f32 {
    ((p - c).abs() - h).max(Vec2::ZERO).length()
}

fn inside(p: Vec2, lo: Vec2, hi: Vec2) -> bool {
    p.x >= lo.x && p.x <= hi.x && p.y >= lo.y && p.y <= hi.y
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub struct Sites {
    seed: u32,
    pub list: Vec<Site>,
    cells: HashMap<IVec2, Vec<u16>>,
}

static DATA: RwLock<Option<Sites>> = RwLock::new(None);

/// Номера построек в море начинаются отсюда, а не по порядку: номера прочих (и поставленных
/// командой) в старых мирах не сдвигаются — по ним записано, какие сундуки уже выданы.
pub const SEA_ID: u32 = 1000;

thread_local! {
    /// Пока ищутся места в море: рельеф с площадками только сухопутных построек.
    static LAND: std::cell::RefCell<Option<Sites>> = const { std::cell::RefCell::new(None) };
    /// Рельеф без площадок в море (`without_sea`).
    static DRY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Считает `f` по рельефу без руин и лодки: подводные туннели выбирают места по нему и поэтому
/// в старых мирах остаются там же.
pub fn without_sea<R>(f: impl FnOnce() -> R) -> R {
    let was = DRY.with(|d| d.replace(true));
    let out = f();
    DRY.with(|d| d.set(was));
    out
}

/// Постройки, поставленные командой /place: (зерно мира, место). Добавляются в конец списка,
/// поэтому номера природных построек не сдвигаются. Сохраняются строками `placedsite`.
static PLACED: RwLock<Vec<(u32, Site)>> = RwLock::new(Vec::new());
static REVISION: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Меняется при каждой /place: кэши, собранные по списку построек, пересобираются.
pub fn revision() -> u32 {
    REVISION.load(std::sync::atomic::Ordering::Relaxed)
}

/// Забыть список построек (мир патча и мир 1 видят одно зерно).
pub fn forget() {
    changed();
}

fn changed() {
    REVISION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if let Ok(mut g) = DATA.write() {
        *g = None;
    }
}

/// /place <постройка> [вариант]: поставить постройку с центром в `pos`, площадка на высоте земли
/// в центре. Возвращает место (для перестройки рельефа вокруг).
pub fn place(kind: Kind, variant: Option<u8>, pos: Vec2, turn: u8) -> Site {
    let seed = terrain::world_seed();
    let n = PLACED.read().map(|l| l.len()).unwrap_or(0) as u64;
    let v = variant.unwrap_or(1 + (n % kind.variants() as u64) as u8).clamp(1, kind.variants());
    let pos = pos.round();
    let low = match kind {
        Kind::Ruins => f32::MIN,
        Kind::Boat => crate::water::WATER_Y - BOAT_SINK,
        _ => crate::water::WATER_Y + 0.4,
    };
    let level = terrain::raw_height(pos.x as i32, pos.y as i32).max(low);
    let site = Site { id: 0, kind, pos, turn: turn % 4, level, span: if kind == Kind::Bridge { 8.0 } else { 0.0 }, seed: ((v as u64 - 1) << 33) | (0xA11 + n) };
    if let Ok(mut l) = PLACED.write() {
        l.push((seed, site));
    }
    changed();
    site
}

/// Строки сохранения поставленных построек этого мира.
pub fn placed_lines() -> Vec<String> {
    let seed = terrain::world_seed();
    PLACED
        .read()
        .map(|l| {
            l.iter()
                .filter(|(s, _)| *s == seed)
                .map(|(_, p)| format!("placedsite {} {} {} {} {} {} {}", p.kind.id(), p.pos.x, p.pos.y, p.turn, p.level, p.span, p.seed))
                .collect()
        })
        .unwrap_or_default()
}

/// Поставленные постройки из сохранения (пусто — новый мир).
pub fn load_placed(seed: u32, lines: &[String]) {
    let list: Vec<(u32, Site)> = lines
        .iter()
        .filter_map(|l| {
            let w: Vec<&str> = l.strip_prefix("placedsite ")?.split_whitespace().collect();
            let [k, x, z, t, lv, sp, sd] = w[..] else { return None };
            let site = Site { id: 0, kind: Kind::from_id(k)?, pos: Vec2::new(x.parse().ok()?, z.parse().ok()?), turn: t.parse().ok()?, level: lv.parse().ok()?, span: sp.parse().ok()?, seed: sd.parse().ok()? };
            Some((seed, site))
        })
        .collect();
    if let Ok(mut l) = PLACED.write() {
        *l = list;
    }
    changed();
}

/// Вызывает `f` с постройками этого мира (строятся один раз на зерно).
pub fn with<R>(f: impl Fn(&Sites) -> R) -> R {
    if let Some(r) = LAND.with(|l| l.borrow().as_ref().map(&f)) {
        return r;
    }
    let seed = terrain::world_seed();
    if let Ok(g) = DATA.read()
        && let Some(s) = g.as_ref().filter(|s| s.seed == seed)
    {
        return f(s);
    }
    let s = crate::patchworld::outside(|| build(seed));
    let r = f(&s);
    if let Ok(mut g) = DATA.write() {
        *g = Some(s);
    }
    r
}

pub fn all() -> Vec<Site> {
    with(|s| s.list.clone())
}

/// Постройка по номеру (у морских номер — не место в списке).
pub fn by_id(list: &[Site], id: u32) -> Option<&Site> {
    list.get(id as usize).filter(|s| s.id == id).or_else(|| list.iter().find(|s| s.id == id))
}

impl Sites {
    fn near(&self, p: Vec2) -> impl Iterator<Item = &Site> {
        let c = (p / CELL).floor().as_ivec2();
        self.cells.get(&c).into_iter().flatten().map(|&i| &self.list[i as usize])
    }
}

/// Лагерь в центре мира: ближе этого (плюс радиус постройки) не строим.
const CAMP_KEEP: f32 = 42.0;

/// Сколько точек проверки на площадке по стороне.
const PROBE: usize = 5;

/// Высоты площадки (по рельефу без построек): мин, макс, среднее. `None` — у воды.
fn probe(s: &Site, c: Vec2, h: Vec2) -> Option<(f32, f32, f32)> {
    let (mut lo, mut hi, mut sum) = (f32::MAX, f32::MIN, 0.0);
    for j in 0..PROBE {
        for i in 0..PROBE {
            let t = Vec2::new(i as f32, j as f32) / (PROBE - 1) as f32 * 2.0 - Vec2::ONE;
            let w = s.to_world(c + t * (h + Vec2::splat(1.0)));
            let y = terrain::raw_height(w.x.round() as i32, w.y.round() as i32);
            if brooks::level_at(w.x, w.y).is_some() {
                return None;
            }
            lo = lo.min(y);
            hi = hi.max(y);
            sum += y;
        }
    }
    Some((lo, hi, sum / (PROBE * PROBE) as f32))
}

/// Подходит ли место; если да — высота площадки.
fn fits(s: &Site, placed: &[Site]) -> Option<f32> {
    let kind = s.kind;
    let lim = crate::world::world_half_size() - 120.0;
    // Лагерь (беседка, вышка, стога, пирс) — в радиусе ~40 м: дальше можно строить.
    if s.pos.x.abs() > lim || s.pos.y.abs() > lim || s.pos.length() < CAMP_KEEP + kind.radius() {
        return None;
    }
    if crate::camp::layout::near_pier(s.pos.x, s.pos.y, kind.radius() + 6.0) {
        return None;
    }
    let biome = terrain::biome_at(s.pos.x, s.pos.y);
    let dunes_ok = matches!(kind, Kind::Mine | Kind::Storage | Kind::Outpost | Kind::Tower | Kind::Hq);
    if biome == terrain::Biome::Dunes && !dunes_ok {
        return None;
    }
    // Мёртвая зона у самой стены: там Кевин, не строим (кроме главного корпуса: он нарочно в глубине Дюн).
    if kind != Kind::Hq && terrain::dune_weight(s.pos.x, s.pos.y) > 0.95 {
        return None;
    }
    for o in placed {
        if o.pos.distance(s.pos) < kind.radius() + o.kind.radius() + 25.0 {
            return None;
        }
    }
    let center = terrain::raw_height(s.pos.x.round() as i32, s.pos.y.round() as i32);
    let dry = crate::water::WATER_Y + if kind == Kind::Mine { MINE_DROP + 1.6 } else { 1.4 };
    if center < dry {
        return None;
    }
    let (c, h) = kind.place_pad();
    let (lo, hi, mean) = probe(s, c, h)?;
    if lo < dry || hi - lo > kind.slope() {
        return None;
    }
    if kind == Kind::Tower {
        // Вышка — на возвышенности: выше всего вокруг.
        let mut ring = 0.0;
        for k in 0..12 {
            let w = s.pos + Vec2::from_angle(k as f32 / 12.0 * std::f32::consts::TAU) * 38.0;
            ring += terrain::raw_height(w.x as i32, w.y as i32);
        }
        if mean < ring / 12.0 + 1.6 {
            return None;
        }
    }
    if kind == Kind::Mine {
        // Над ходами земля должна быть выше свода, и под ней нет воды.
        let need = mean - MINE_DROP + 3.6 + 0.9;
        for d in DRIFTS {
            let n = ((d.hi - d.lo) / 2.5).ceil().as_uvec2();
            for j in 0..=n.y {
                for i in 0..=n.x {
                    let l = d.lo - Vec2::ONE + (d.hi - d.lo + Vec2::splat(2.0)) * Vec2::new(i as f32 / n.x.max(1) as f32, j as f32 / n.y.max(1) as f32);
                    if l.y < TRENCH_LEN + 1.0 {
                        continue;
                    }
                    let w = s.to_world(l);
                    if terrain::raw_height(w.x.round() as i32, w.y.round() as i32) < need || brooks::level_at(w.x, w.y).is_some() {
                        return None;
                    }
                }
            }
        }
    }
    Some(mean)
}

/// Места мостов вдоль речек.
fn bridges(seed: u32, out: &mut Vec<Site>) {
    let mut per_river: HashMap<usize, u32> = HashMap::new();
    for (i, (p, dir, level, river)) in brooks::river_samples().into_iter().enumerate() {
        if i % 3 != 0 || per_river.get(&river).copied().unwrap_or(0) >= 1 || out.len() >= 7 {
            continue;
        }
        // Мост поперёк течения, но вдоль одной из осей.
        let axis = if dir.x.abs() > dir.y.abs() { Vec2::Y } else { Vec2::X };
        if dir.normalize_or_zero().dot(axis).abs() > 0.45 {
            continue;
        }
        let bank = |sign: f32| -> Option<f32> {
            let mut t = 0.5;
            while t < 10.0 {
                let w = p + axis * sign * t;
                let y = terrain::raw_height(w.x.round() as i32, w.y.round() as i32);
                if brooks::level_at(w.x, w.y).is_none() && y > level + 0.45 {
                    return Some(t);
                }
                t += 0.5;
            }
            None
        };
        let (Some(a), Some(b)) = (bank(1.0), bank(-1.0)) else { continue };
        let span = a + b;
        if !(3.5..=15.0).contains(&span) {
            continue;
        }
        let center = (p + axis * (a - b) * 0.5).round();
        let h = |sign: f32| {
            let w = center + axis * sign * (span * 0.5 + 1.5);
            terrain::raw_height(w.x.round() as i32, w.y.round() as i32)
        };
        let (h1, h2) = (h(1.0), h(-1.0));
        if (h1 - h2).abs() > 1.6 || h1.max(h2) > level + 3.2 {
            continue;
        }
        let site = Site {
            id: 0,
            kind: Kind::Bridge,
            pos: center,
            turn: if axis == Vec2::X { 0 } else { 1 },
            level: h1.max(h2).max(level + 0.9) + 0.12,
            span: span + 1.0,
            seed: seed as u64 ^ (i as u64 * 0x9E37),
        };
        if out.iter().any(|o| o.pos.distance(site.pos) < o.kind.radius() + 40.0) {
            continue;
        }
        *per_river.entry(river).or_default() += 1;
        out.push(site);
    }
}

fn build(seed: u32) -> Sites {
    brooks::old_banks(|| build_sites(seed))
}

fn build_sites(seed: u32) -> Sites {
    let mut list: Vec<Site> = Vec::new();
    if seed == crate::testworld::TEST_SEED {
        list = crate::testworld::sites();
        return index(seed, list, Vec::new());
    }
    if crate::patchworld::active() {
        return index(seed, crate::patchworld::sites(), Vec::new());
    }
    bridges(seed, &mut list);
    let mut rng = crate::nature::models::Rng::new(seed as u64 ^ 0x0571_70C7_00E5_u64);
    // Сколько каждого (дальние редкие — первыми, чтобы им хватило места).
    // Сколько каждого — случайно в пределах (просьба 2026-12-04: шанс и место случайные,
    // постройка может оказаться прямо у лагеря, а может далеко).
    let plan: [(Kind, (u32, u32), f32, f32); 6] = [
        (Kind::Outpost, (1, 4), 300.0, 1400.0),
        (Kind::Mine, (2, 5), 0.0, 1280.0),
        (Kind::Tower, (2, 7), 0.0, 1200.0),
        (Kind::Cabin, (3, 8), 0.0, 1200.0),
        (Kind::Camp, (3, 8), 0.0, 1200.0),
        (Kind::Well, (4, 10), 0.0, 1120.0),
    ];
    for (kind, (lo, hi), r0, r1) in plan {
        let want = lo + (rng.next() * (hi - lo + 1) as f32) as u32;
        let mut got = 0;
        for _ in 0..900 {
            if got >= want.min(hi) {
                break;
            }
            let a = rng.next() * std::f32::consts::TAU;
            let r = r0 + (r1 - r0) * rng.next();
            let pos = (Vec2::from_angle(a) * r).round();
            let turn = (rng.next() * 4.0) as u8 % 4;
            let mut s = Site { id: 0, kind, pos, turn, level: 0.0, span: 0.0, seed: (rng.next() * 1e7) as u64 };
            let Some(level) = fits(&s, &list) else { continue };
            s.level = level;
            list.push(s);
            got += 1;
            if kind == Kind::Mine {
                // Склад шахтёров — рядом с площадкой у входа.
                for side in [-1.0, 1.0] {
                    let pos = s.to_world(Vec2::new(side * 15.0, -6.0)).round();
                    let mut st = Site { id: 0, kind: Kind::Storage, pos, turn: s.turn, level: 0.0, span: 0.0, seed: s.seed ^ 77 };
                    let others: Vec<Site> = list.iter().filter(|o| o.pos != s.pos).copied().collect();
                    if let Some(l) = fits(&st, &others) {
                        st.level = l;
                        list.push(st);
                        break;
                    }
                }
            }
        }
    }
    // Главный корпус — последним и своим потоком случая: прежние постройки не сдвигаются.
    headquarters(seed, &mut list);
    // Море — самым последним, своим потоком случая и со своими номерами.
    LAND.with(|l| *l.borrow_mut() = Some(index(seed, list.clone(), Vec::new())));
    let sea = sea_sites(seed, &list);
    LAND.with(|l| *l.borrow_mut() = None);
    // Маски моря у лодки могли посчитаться ещё без неё.
    let chunks: Vec<IVec2> = sea.iter().map(|s| (s.pos / crate::world::CHUNK as f32).floor().as_ivec2()).collect();
    crate::water::forget_sea(&chunks);
    index(seed, list, sea)
}

/// Лодка на мели: площадка под ней настолько ниже воды, м.
pub const BOAT_SINK: f32 = 0.9;
/// Руины: дно глубже этого, м (их верх не выше 7 м над площадкой).
const RUINS_DEPTH: f32 = 8.2;
/// Сколько руин в мире: от и до.
const RUINS_COUNT: (u32, u32) = (2, 4);

/// Руины на глубоком дне и одна лодка на мели.
fn sea_sites(seed: u32, land: &[Site]) -> Vec<Site> {
    use crate::water::WATER_Y;
    let mut rng = crate::nature::models::Rng::new(seed as u64 ^ 0x05EA_2012_u64);
    let mut out: Vec<Site> = Vec::new();
    let caves = crate::seacave::plan::sites(seed);
    let raw = |p: Vec2| terrain::raw_height(p.x.round() as i32, p.y.round() as i32);
    let sea = |p: Vec2| terrain::coarse_height(p.x.round() as i32, p.y.round() as i32) < WATER_Y + 0.5;
    let free = |p: Vec2, kind: Kind, out: &[Site]| {
        p.length() > CAMP_KEEP + kind.radius() + 20.0
            && !crate::camp::layout::near_pier(p.x, p.y, kind.radius() + 8.0)
            && caves.iter().all(|c| c.as_vec2().distance(p) > crate::seacave::plan::HALF as f32 * 1.42 + kind.radius() + 8.0)
            && land.iter().all(|o| o.pos.distance(p) > kind.radius() + o.kind.radius() + 25.0)
            && out.iter().all(|o| o.pos.distance(p) > if o.kind == kind { 140.0 } else { 60.0 })
    };
    let want = RUINS_COUNT.0 + (rng.next() * (RUINS_COUNT.1 - RUINS_COUNT.0 + 1) as f32) as u32;
    let first = (rng.next() * 3.0) as u64 % 3;
    for k in 0..want.min(RUINS_COUNT.1) {
        for _ in 0..2500 {
            let pos = (Vec2::from_angle(rng.next() * std::f32::consts::TAU) * (130.0 + 820.0 * rng.next())).round();
            let turn = (rng.next() * 4.0) as u8 % 4;
            let salt = (rng.next() * 1e7) as u64;
            if raw(pos) > WATER_Y - RUINS_DEPTH || !sea(pos) || !free(pos, Kind::Ruins, &out) {
                continue;
            }
            // Виды руин идут по кругу: в одном мире они разные.
            let mut s = Site { id: 0, kind: Kind::Ruins, pos, turn, level: 0.0, span: 0.0, seed: (((first + k as u64) % 3) << 33) | salt };
            let (c, h) = Kind::Ruins.pad();
            let Some((lo, hi, mean)) = probe(&s, c, h) else { continue };
            if hi - lo > Kind::Ruins.slope() || mean > WATER_Y - RUINS_DEPTH {
                continue;
            }
            s.level = mean;
            out.push(s);
            break;
        }
    }
    for _ in 0..12000 {
        let pos = (Vec2::from_angle(rng.next() * std::f32::consts::TAU) * (90.0 + 760.0 * rng.next())).round();
        let salt = (rng.next() * 1e7) as u64;
        let y = raw(pos);
        if !(WATER_Y - 1.7..=WATER_Y - 0.4).contains(&y) || !sea(pos) || !free(pos, Kind::Boat, &out) {
            continue;
        }
        // Нос (−z) на берегу, за кормой открытая вода.
        let Some(turn) = (0..4u8).find(|t| {
            let ahead = (Quat::from_rotation_y(*t as f32 * FRAC_PI_2) * Vec3::NEG_Z).xz();
            (9..=13).step_by(2).any(|d| raw(pos + ahead * d as f32) > WATER_Y + 0.25) && raw(pos - ahead * 14.0) < WATER_Y - 1.6 && raw(pos - ahead * 22.0) < WATER_Y - 1.6
        }) else {
            continue;
        };
        let s = Site { id: 0, kind: Kind::Boat, pos, turn, level: WATER_Y - BOAT_SINK, span: 0.0, seed: salt };
        let (c, h) = Kind::Boat.pad();
        let Some((lo, hi, _)) = probe(&s, c, h) else { continue };
        if hi - lo > Kind::Boat.slope() || hi > WATER_Y + 0.9 {
            continue;
        }
        out.push(s);
        break;
    }
    out.extend(fortress(seed, land, &out, &caves));
    king_trees(seed, land, &mut out, &caves);
    out
}

/// Царь-Древа: сухая и не слишком крутая земля вдали от лагеря и всего остального. Последними, своим потоком случая.
/// Первое встаёт туда же, где стояло, когда было одно; второе ищется дальше тем же потоком, далеко от первого.
fn king_trees(seed: u32, land: &[Site], late: &mut Vec<Site>, caves: &[IVec2]) {
    use super::king::ROOM as GARDEN;
    use crate::water::WATER_Y;
    let mut rng = crate::nature::models::Rng::new(seed as u64 ^ 0x4B16_73EE_u64);
    let mut from = 0;
    let raw = |p: Vec2| terrain::raw_height(p.x.round() as i32, p.y.round() as i32);
    for n in 0..60000 {
        let i = n - from;
        if i >= 30000 {
            return;
        }
        let pos = (Vec2::from_angle(rng.next() * std::f32::consts::TAU) * (280.0 + 900.0 * rng.next())).round();
        let turn = (rng.next() * 4.0) as u8 % 4;
        let salt = (rng.next() * 1e7) as u64;
        // Выше пляжа, на траве; не нашлось — где угодно на суше.
        let high = if i < 15000 { 5.2 } else { 2.5 };
        if raw(pos) < WATER_Y + high || terrain::dune_weight(pos.x, pos.y) > 0.0 {
            continue;
        }
        let far = |o: &Site| {
            let d = o.pos.distance(pos);
            match o.kind {
                Kind::Mine => d > GARDEN + 62.0,
                // Залы крепости тянутся от ворот почти на сотню метров.
                Kind::Fort => d > GARDEN + 18.0 && o.to_world(Vec2::new(0.0, 48.0)).distance(pos) > GARDEN + 52.0,
                // Второе Древо — в другом конце мира, а если негде, то хотя бы не в виду первого.
                Kind::King => d > if i < 15000 { 700.0 } else { 320.0 },
                k => d > GARDEN + k.radius() + 6.0,
            }
        };
        if !land.iter().chain(late.iter()).all(far) || !caves.iter().all(|c| c.as_vec2().distance(pos) > crate::seacave::plan::HALF as f32 * 1.42 + GARDEN) {
            continue;
        }
        let mut s = Site { id: 0, kind: Kind::King, pos, turn, level: 0.0, span: 0.0, seed: salt };
        let (c, h) = Kind::King.pad();
        let Some((lo, hi, mean)) = probe(&s, c, h) else { continue };
        let soft = if i < 15000 { 1.0 } else { 1.8 };
        if hi - lo > Kind::King.slope() * soft || lo < WATER_Y + 1.4 || mean < WATER_Y + 2.0 {
            continue;
        }
        // Вокруг — тоже земля, без обрывов и моря в саду.
        let around = (0..16).all(|k| {
            let y = raw(pos + Vec2::from_angle(k as f32 / 16.0 * std::f32::consts::TAU) * 24.0);
            y > WATER_Y + high - 1.5 && (y - mean).abs() < 5.0 * soft
        });
        if !around {
            continue;
        }
        s.level = mean;
        // Второе нашлось — готово.
        if late.iter().any(|o| o.kind == Kind::King) {
            late.push(s);
            return;
        }
        late.push(s);
        from = n + 1;
    }
}

/// Подземная крепость: ровная площадка для ворот и земля над всеми сводами. Чем дальше попытка, тем
/// мягче требования к уклону у ворот (площадка всё равно выравнивается).
fn fortress(seed: u32, land: &[Site], sea: &[Site], caves: &[IVec2]) -> Option<Site> {
    use crate::water::WATER_Y;
    use super::fort;
    let mut rng = crate::nature::models::Rng::new(seed as u64 ^ 0xF027_2012_u64);
    let probes = fort::roof_probes();
    let raw = |p: Vec2| terrain::raw_height(p.x.round() as i32, p.y.round() as i32);
    for i in 0..30000 {
        let pos = (Vec2::from_angle(rng.next() * std::f32::consts::TAU) * (170.0 + 1080.0 * rng.next())).round();
        let turn = (rng.next() * 4.0) as u8 % 4;
        let salt = (rng.next() * 1e7) as u64;
        if raw(pos) < WATER_Y + 2.0 || terrain::biome_at(pos.x, pos.y) == terrain::Biome::Dunes {
            continue;
        }
        let mut s = Site { id: 0, kind: Kind::Fort, pos, turn, level: 0.0, span: 0.0, seed: salt };
        // Расстояния — от ворот и от середины залов.
        let mid = s.to_world(Vec2::new(0.0, 48.0));
        let far = |p: Vec2, r: f32| p.distance(pos) > 18.0 + r && p.distance(mid) > 52.0 + r;
        let clear = mid.length() > 130.0
            && land.iter().all(|o| far(o.pos, if o.kind == Kind::Mine { 60.0 } else { o.kind.radius() + 6.0 }))
            && sea.iter().all(|o| far(o.pos, o.kind.radius() + 6.0))
            && caves.iter().all(|c| far(c.as_vec2(), crate::seacave::plan::HALF as f32 * 1.42 + 4.0));
        if !clear {
            continue;
        }
        let (c, h) = Kind::Fort.pad();
        let Some((lo, hi, mean)) = probe(&s, c, h) else { continue };
        let slope = Kind::Fort.slope() * if i < 15000 { 1.0 } else { 1.6 };
        if hi - lo > slope || lo < WATER_Y + 1.2 || mean < WATER_Y + 2.0 {
            continue;
        }
        if probes.iter().any(|(l, roof)| raw(s.to_world(*l)) < mean + roof + fort::COVER) {
            continue;
        }
        s.level = mean;
        return Some(s);
    }
    None
}

/// Главный корпус Velora: один, в глубине Дюн (просьба 2026-12-08: путь к нему длинный и опасный,
/// через Кевина). Сначала ищем глубоко (`HQ_DEPTH`), не вышло — ближе к кромке Дюн, в самом
/// крайнем случае — где угодно далеко от лагеря. Вход смотрит к центру мира.
fn headquarters(seed: u32, list: &mut Vec<Site>) {
    let mut rng = crate::nature::models::Rng::new(seed as u64 ^ 0x4E1A_C0DE_0001_u64);
    let half = crate::world::world_half_size();
    for i in 0..4000 {
        let pos = if i < 3000 {
            // Точка в квадрате мира, принимается только на нужной глубине Дюн.
            let (lo, hi) = if i < 2000 { HQ_DEPTH } else { (terrain::DUNES_FROM + terrain::DUNES_BLEND, HQ_DEPTH.1) };
            let p = Vec2::new(rng.next() * 2.0 - 1.0, rng.next() * 2.0 - 1.0) * (half - HQ_WALL);
            let d = terrain::edge_dist(p.x, p.y);
            if d < lo || d > hi.min(half - HQ_WALL) {
                continue;
            }
            p.round()
        } else {
            let a = rng.next() * std::f32::consts::TAU;
            (Vec2::from_angle(a) * (900.0 + 600.0 * rng.next())).round()
        };
        let home = -pos.normalize_or(Vec2::Y);
        let turn = (0..4u8)
            .max_by(|x, y| {
                let f = |t: u8| (Quat::from_rotation_y(t as f32 * FRAC_PI_2) * Vec3::Z).xz().dot(home);
                f(*x).total_cmp(&f(*y))
            })
            .unwrap_or(0);
        let mut s = Site { id: 0, kind: Kind::Hq, pos, turn, level: 0.0, span: 0.0, seed: (rng.next() * 1e7) as u64 };
        if let Some(level) = fits(&s, list) {
            s.level = level;
            list.push(s);
            return;
        }
    }
}

/// Глубина главного корпуса в Дюнах (`terrain::edge_dist`, м): от и до.
const HQ_DEPTH: (f32, f32) = (terrain::DUNES_FROM + 150.0, terrain::DUNES_FROM + 260.0);
/// Не ближе этого к стене мира, м.
const HQ_WALL: f32 = 70.0;

/// Номера и сетка поиска (поставленные командой — в конце).
fn index(seed: u32, mut list: Vec<Site>, sea: Vec<Site>) -> Sites {
    if let Ok(l) = PLACED.read() {
        list.extend(l.iter().filter(|(s, _)| *s == seed).map(|(_, p)| *p));
    }
    for (i, s) in list.iter_mut().enumerate() {
        s.id = i as u32;
    }
    list.extend(sea.into_iter().enumerate().map(|(i, s)| Site { id: SEA_ID + i as u32, ..s }));
    let mut cells: HashMap<IVec2, Vec<u16>> = HashMap::new();
    for (i, s) in list.iter().enumerate() {
        let (lo, hi) = s.reach();
        let (a, b) = ((lo / CELL).floor().as_ivec2(), (hi / CELL).floor().as_ivec2());
        for z in a.y..=b.y {
            for x in a.x..=b.x {
                cells.entry(IVec2::new(x, z)).or_default().push(i as u16);
            }
        }
    }
    Sites { seed, list, cells }
}

/// Рельеф с площадками построек.
pub fn flatten(x: f32, z: f32, h: f32) -> f32 {
    with(|s| {
        let p = Vec2::new(x, z);
        // Если площадки рядом, верх у ближней (иначе соседка подмывает край чужой).
        let mut best: Option<(f32, f32)> = None;
        for site in s.near(p) {
            if site.kind.late() && DRY.with(|d| d.get()) {
                continue;
            }
            let l = site.to_local(p);
            for (c, half, level) in site.pads() {
                let d = outside(l, c, half);
                if d >= BLEND {
                    continue;
                }
                // У моста в воде рельеф не трогаем: русло остаётся.
                if site.kind == Kind::Bridge && d > 0.0 && brooks::level_at(x, z).is_some() {
                    continue;
                }
                let w = 1.0 - smooth(d / BLEND);
                if best.is_none_or(|(bw, _)| w > bw) {
                    best = Some((w, level));
                }
            }
        }
        best.map_or(h, |(w, level)| h + (level - h) * w)
    })
}

/// Площадка и шахта: деревья, кусты и камни здесь не растут.
pub fn keep_clear(x: f32, z: f32) -> bool {
    with(|s| {
        let p = Vec2::new(x, z);
        s.near(p).any(|site| {
            let l = site.to_local(p);
            let pad = site.pads().iter().any(|(c, h, _)| outside(l, *c, *h) < 2.0);
            let trench = site.kind == Kind::Mine && inside(l, Vec2::new(-TRENCH_HALF - 2.0, -1.0), Vec2::new(TRENCH_HALF + 2.0, TRENCH_LEN + 2.0));
            let bridge = site.kind == Kind::Bridge && inside(l, Vec2::new(-site.span * 0.5 - 3.0, -2.5), Vec2::new(site.span * 0.5 + 3.0, 2.5));
            let crown = site.kind == Kind::King && l.length() < super::king::CLEAR;
            pad || trench || bridge || crown
        })
    })
}

/// Внутри домов, палаток и траншеи трава не растёт.
pub fn no_grass(x: f32, z: f32) -> bool {
    with(|s| {
        let p = Vec2::new(x, z);
        s.near(p).any(|site| {
            let l = site.to_local(p);
            let r = |lo: Vec2, hi: Vec2| inside(l, lo, hi);
            match site.kind {
                Kind::Mine => r(Vec2::new(-TRENCH_HALF - 0.6, -0.4), Vec2::new(TRENCH_HALF + 0.6, TRENCH_LEN + 0.6)),
                // По наружным стенам с трубой и крыльцом: старые размеры оставляли траву в избе у стен.
                Kind::Cabin => r(Vec2::new(-5.4, -4.6), Vec2::new(5.4, 3.6)),
                Kind::Storage => r(Vec2::new(-4.4, -2.0), Vec2::new(4.4, 3.0)),
                Kind::Outpost => r(Vec2::new(-11.5, -10.3), Vec2::new(11.5, 3.7)),
                Kind::Hq => r(Vec2::new(-11.6, -9.6), Vec2::new(11.6, 16.6)),
                Kind::Tower => r(Vec2::new(-2.6, -2.6), Vec2::new(2.6, 2.6)),
                Kind::Well => l.length() < 1.75,
                Kind::Boat => r(Vec2::new(-3.0, -7.6), Vec2::new(3.0, 7.6)),
                Kind::Ruins => l.length() < 6.6,
                Kind::King => l.length() < 10.0,
                Kind::Fort => r(Vec2::new(-2.8, -0.4), Vec2::new(2.8, super::fort::TRENCH + 0.9)) || l.distance(Vec2::new(0.0, -4.3)) < 4.7,
                _ => false,
            }
        })
    })
}

/// Клетка рельефа вырезана (траншея у входа в шахту).
pub fn hole_cell(x: i32, z: i32) -> bool {
    with(|s| {
        let p = Vec2::new(x as f32 + 0.5, z as f32 + 0.5);
        s.near(p).any(|site| match site.kind {
            Kind::Mine => {
                let l = site.to_local(p);
                l.x.abs() < TRENCH_HALF && l.y > 0.0 && l.y < TRENCH_LEN
            }
            Kind::Fort => {
                let l = site.to_local(p);
                l.x.abs() < 2.0 && l.y > 0.0 && l.y < super::fort::TRENCH
            }
            // Под стволом колодца земли нет: виден тёмный ствол и вода.
            Kind::Well => p.distance(site.pos) < 0.8,
            _ => false,
        })
    })
}

/// Здесь не копают: постройки стоят на своей земле.
pub fn no_dig(x: f32, z: f32) -> bool {
    with(|s| {
        let p = Vec2::new(x, z);
        s.near(p).any(|site| {
            let l = site.to_local(p);
            let pad = site.pads().iter().any(|(c, h, _)| outside(l, *c, *h) < 1.0);
            let (tlo, thi) = old_tunnels_rect();
            let mine = site.kind == Kind::Mine && (inside(l, Vec2::new(-TRENCH_HALF - 1.0, -1.0), Vec2::new(TRENCH_HALF + 1.0, TRENCH_LEN + 1.0)) || inside(l, tlo - Vec2::splat(3.0), thi + Vec2::splat(3.0)));
            let fort = site.kind == Kind::Fort && super::fort::roofed(l);
            let king = site.kind == Kind::King && l.length() < super::king::GARDEN + 0.5;
            pad || mine || fort || king
        })
    })
}

/// Шахта под точкой: (постройка, пол, свод). Траншея без свода (`f32::MAX`).
pub fn mine_space(p: Vec3) -> Option<(Site, f32, f32)> {
    with(|s| {
        for site in s.near(p.xz()) {
            if site.kind != Kind::Mine {
                continue;
            }
            let l = site.to_local(p.xz());
            if l.x.abs() <= TRENCH_HALF && l.y >= 0.0 && l.y <= TRENCH_LEN && p.y < site.level + 1.5 {
                let f = site.trench_floor(l.y);
                // В конце траншеи уже свод портала.
                let roof = if l.y > TRENCH_LEN - 1.0 { site.mine_floor() + DRIFTS[0].height } else { f32::MAX };
                return Some((*site, f, roof));
            }
            // Ходы в камне (`camp::oldmine`): пол и свод по объёму.
            if l.y > TRENCH_LEN
                && let Some(f) = crate::camp::oldmine::ground(p)
            {
                let roof = crate::camp::oldmine::ceiling(p).unwrap_or(f + 3.0);
                return Some((*site, f, roof));
            }
        }
        None
    })
}

/// Можно ли стоять телом радиуса `r` в точке шахты (в своих осях): траншея или воздух ходов
/// на высоте пояса (`camp::oldmine`).
pub fn mine_walkable(site: &Site, l: Vec2, r: f32) -> bool {
    let trench = l.x.abs() <= TRENCH_HALF - 0.2 - r && l.y >= -20.0 && l.y <= TRENCH_LEN + 0.5;
    if trench {
        return true;
    }
    let y = site.mine_floor() + 1.0;
    [Vec2::ZERO, Vec2::X, Vec2::NEG_X, Vec2::Y, Vec2::NEG_Y].iter().all(|d| {
        let w = site.to_world(l + *d * r);
        !crate::camp::oldmine::solid(Vec3::new(w.x, y, w.y))
    })
}

/// Постройка вида `kind`, чья рамка накрывает точку: быстрый поиск по ячейкам.
pub fn nearest_near(kind: Kind, p: Vec2) -> Option<Site> {
    with(|s| s.near(p).find(|x| x.kind == kind).copied())
}

/// Ближайшая постройка вида `kind`.
pub fn nearest_where(kind: Kind, from: Vec2, ok: impl Fn(&Site) -> bool) -> Option<Site> {
    with(|s| s.list.iter().filter(|x| x.kind == kind && ok(x)).min_by(|a, b| a.pos.distance_squared(from).total_cmp(&b.pos.distance_squared(from))).copied())
}

pub fn nearest(kind: Kind, from: Vec2) -> Option<Site> {
    with(|s| s.list.iter().filter(|x| x.kind == kind).min_by(|a, b| a.pos.distance_squared(from).total_cmp(&b.pos.distance_squared(from))).copied())
}
