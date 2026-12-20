//! Грядки и посевы (Update 6.1, этап 3).
//!
//! - Грядка занимает клетку 1×1 м вокруг узла рельефа. Коса на ПКМ вспахивает траву (`till`), семена и клубни
//!   на ПКМ сажаются, бутылочка с водой на ПКМ поливает 3×3 грядки. Созревшее — E или удар косой.
//! - Влага: открытая вода не дальше `NEAR_WATER` м или полив (`WATER_SECS`; ведро поливает 5×5). Сухая грядка не
//!   растёт, но и не гибнет; пшеница неприхотлива и без воды растёт медленно (`Crop::dry_speed`). Дождя пока нет.
//! - Свет (правка 2026-12-17): днём солнце, ночью — горящая лампа, факел или костёр не дальше `LIGHT_R` м.
//!   В темноте ничего не растёт (`sun_secs`).
//! - Отказы («уже посажено», «не созрело») на экран не выводятся (просьба 2026-12-17); причина — для тестов и сети.
//! - Рост — чистые данные (`Farm`), поэтому идёт и там, где чанк выгружен. Часы — игровое время (`DayCycle`):
//!   сон в кровати и `/tick` подгоняют рост вместе с ночью.
//! - Сеть: правду знает хост. Гость шлёт просьбу (`Ask` → `Change::FarmAsk`), хост выполняет её, рассылает
//!   состояние клетки (`Change::Plot`), а урожай или возврат семян отдаёт просившему (`Change::FarmGive`).
//!   Двое не соберут один куст: второй просьбе хост откажет.
//! - Сохранение: строки `farm x z культура рост полив` (`save_lines`), в старых мирах их нет.
//! - Грядку портит копание под ней и поставленный на неё блок или станция; посаженное выпадает семенем.
//! - Вид (сплошная почва с неровным краем — `cover`, четыре стадии каждой культуры, призрак посева) — `look.rs`.
//!
//! Проверка: `/farm field` — поле всех культур и стадий перед игроком, `/farm grow` — всё созрело, `/farm clear`.

pub mod look;
pub mod trees;

use crate::drops::{Aiming, Interact, ray_hit};
use crate::inventory::{DropItem, Gain, Inventory, InventoryUi, Item, Stack};
use crate::nature::Obstacles;
use crate::net::wire::Change;
use crate::player::{MouseCaptured, PlayerCamera};
use crate::world::terrain::{self, Ground};
use bevy::prelude::*;
use std::collections::{HashMap, HashSet};
use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, Ordering};

/// Вода ближе этого увлажняет грядку сама, м. Трава начинается за пляжем, метрах в 12–16 от моря.
const NEAR_WATER: i32 = 20;
/// На сколько хватает полива, с игрового времени.
const WATER_SECS: f32 = 900.0;
/// Лампа, факел или костёр ближе этого светят посевам, м.
const LIGHT_R: f32 = 6.0;
/// Докуда достаёт рука, м.
const REACH: f32 = 3.6;
/// Больше грядок в мире не бывает (защита от мусора в сохранении и сети).
const MAX_PLOTS: usize = 20_000;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Crop {
    Potato,
    Wheat,
    Carrot,
    Radish,
}

impl Crop {
    pub const ALL: [Crop; 4] = [Crop::Potato, Crop::Wheat, Crop::Carrot, Crop::Radish];

    pub fn id(self) -> &'static str {
        match self {
            Crop::Potato => "potato",
            Crop::Wheat => "wheat",
            Crop::Carrot => "carrot",
            Crop::Radish => "radish",
        }
    }

    pub fn from_id(id: &str) -> Option<Crop> {
        Crop::ALL.into_iter().find(|c| c.id() == id)
    }

    /// Что сажают: клубень, корнеплод или семена.
    pub fn seed(self) -> Item {
        match self {
            Crop::Potato => Item::Potato,
            Crop::Wheat => Item::WheatSeeds,
            Crop::Carrot => Item::Carrot,
            Crop::Radish => Item::RadishSeeds,
        }
    }

    pub fn from_seed(item: Item) -> Option<Crop> {
        Crop::ALL.into_iter().find(|c| c.seed() == item)
    }

    /// Что вырастает.
    pub fn fruit(self) -> Item {
        match self {
            Crop::Potato => Item::Potato,
            Crop::Wheat => Item::Wheat,
            Crop::Carrot => Item::Carrot,
            Crop::Radish => Item::Radish,
        }
    }

    /// Сколько растёт на влажной земле, с (игровые сутки — 1800).
    pub fn secs(self) -> f32 {
        match self {
            Crop::Radish => 480.0,
            Crop::Wheat => 720.0,
            Crop::Carrot => 840.0,
            Crop::Potato => 1020.0,
        }
    }

    /// Скорость роста на сухой земле: пшеница терпит, остальные ждут воды.
    pub fn dry_speed(self) -> f32 {
        if self == Crop::Wheat { 0.4 } else { 0.0 }
    }

    /// Урожай: `roll` — случайное число, `extra` — удача косы.
    fn harvest(self, roll: u32, extra: u32) -> Vec<(Item, u32)> {
        let (a, b) = (roll & 0xff, roll >> 8 & 0xff);
        match self {
            // Одну штуку придётся посадить обратно.
            Crop::Potato => vec![(Item::Potato, 2 + a % 3 + extra)],
            Crop::Carrot => vec![(Item::Carrot, 2 + a % 2 + extra)],
            Crop::Wheat => vec![(Item::Wheat, 1 + a % 3 + extra), (Item::WheatSeeds, 1 + b % 2)],
            Crop::Radish => vec![(Item::Radish, 1 + a % 2 + extra), (Item::RadishSeeds, 1 + b % 2)],
        }
    }
}

/// Стадий вида у культуры, последняя — созрела.
pub const STAGES: u8 = 4;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Plot {
    pub crop: Option<Crop>,
    /// Рост 0..=1.
    pub grow: f32,
    /// Сколько ещё держится полив, с.
    moist: f32,
    /// Рядом открытая вода; `None` — ещё не искали.
    near: Option<bool>,
    /// Высота земли, когда грядку увидели впервые: изменилась — под ней копали.
    y: Option<f32>,
}

impl Plot {
    pub fn wet(&self) -> bool {
        self.moist > 0.0 || self.near == Some(true)
    }

    pub fn ripe(&self) -> bool {
        self.crop.is_some() && self.grow >= 1.0
    }

    pub fn stage(&self) -> u8 {
        ((self.grow * (STAGES - 1) as f32 + 1e-4) as u8).min(STAGES - 1)
    }

    /// Прошло `dt` секунд игры, из них `lit` — при свете.
    fn advance(&mut self, dt: f32, lit: f32) {
        // Полив мог кончиться посреди долгого шага (сон): влажная и сухая части считаются отдельно.
        let wet = if self.near == Some(true) { dt } else { dt.min(self.moist) };
        self.moist = (self.moist - dt).max(0.0);
        if let Some(c) = self.crop {
            let light = (lit / dt.max(1e-6)).clamp(0.0, 1.0);
            self.grow = (self.grow + (wet + (dt - wet) * c.dry_speed()) * light / c.secs()).min(1.0);
        }
    }
}

/// Что игрок делает с клеткой.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act {
    Till,
    Plant(Crop),
    /// Собрать; сколько лишнего даёт удача косы.
    Harvest(u32),
    /// Полить клетки не дальше стольких (бутылочка — 1, ведро — 2).
    Water(i32),
    /// Удобрить компостом: посев подрастает на часть стадии.
    Compost,
}

/// Просьба гостя хосту.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Ask {
    cell: IVec2,
    act: Act,
}

#[derive(Resource, Default)]
pub struct Farm {
    plots: HashMap<IVec2, Plot>,
    /// Изменились для сети (шлёт только хост).
    dirty: HashSet<IVec2>,
    /// Изменился вид.
    look: HashSet<IVec2>,
    asks: Vec<Ask>,
    /// Игровые часы прошлого шага.
    clock: Option<f32>,
}

/// Вспаханные клетки: здесь не растёт трава (читает `nature::grass_chunk` из фоновых задач).
static TILLED: RwLock<Option<HashSet<IVec2>>> = RwLock::new(None);
static ANY: AtomicBool = AtomicBool::new(false);

/// Где `cover` больше этого — вскопано.
const SOIL: f32 = 0.55;

/// Насколько точка вскопана (0 — нет, в середине поля около 2): клетки сливаются в одно пятно со скруглёнными неровными краями
/// (раньше грядки были квадратами). Одинаково для почвы и для травы вокруг.
fn cover(p: Vec2, has: impl Fn(IVec2) -> bool) -> f32 {
    let wob = |k: u32| terrain::fbm(p.x * 1.7, p.y * 1.7, 2, k) - 0.5;
    let q = p + Vec2::new(wob(4412), wob(4413)) * 0.42;
    let c = q.round().as_ivec2();
    let mut sum = 0.0;
    for dz in -1..=1 {
        for dx in -1..=1 {
            let n = c + IVec2::new(dx, dz);
            if has(n) {
                // Круглая капля: вместе капли сливаются, одна остаётся круглой.
                sum += (1.0 - q.distance_squared(n.as_vec2()) / (1.25 * 1.25)).max(0.0).powi(2);
            }
        }
    }
    sum
}

/// Точка на грядке (с небольшим запасом: пучок травы шире точки).
pub fn tilled(x: f32, z: f32) -> bool {
    if !ANY.load(Ordering::Relaxed) {
        return false;
    }
    let Ok(g) = TILLED.read() else { return false };
    let Some(set) = g.as_ref() else { return false };
    cover(Vec2::new(x, z), |c| set.contains(&c)) > SOIL - 0.16
}

fn with_tilled(f: impl FnOnce(&mut HashSet<IVec2>)) {
    if let Ok(mut g) = TILLED.write() {
        let set = g.get_or_insert_with(HashSet::new);
        f(set);
        ANY.store(!set.is_empty(), Ordering::Relaxed);
    }
}

/// Чанки травы, которые задевает клетка.
fn grass_chunks(cell: IVec2) -> Vec<IVec2> {
    let mut out = Vec::new();
    for d in [Vec2::new(-1.0, -1.0), Vec2::new(1.0, -1.0), Vec2::new(-1.0, 1.0), Vec2::new(1.0, 1.0)] {
        let p = cell.as_vec2() + d;
        let c = crate::nature::grass_chunk_of(Vec3::new(p.x, 0.0, p.y));
        if !out.contains(&c) {
            out.push(c);
        }
    }
    out
}

fn center(cell: IVec2) -> Vec3 {
    let p = cell.as_vec2();
    Vec3::new(p.x, terrain::surface_y(p.x, p.y), p.y)
}

/// Почему клетку нельзя вспахать (`None` — можно). Только по земле: что стоит сверху, знает `blocked`.
fn refuse(cell: IVec2) -> Option<&'static str> {
    refuse_on(cell, false)
}

/// То же; `sand` — песок годится (пальмам).
fn refuse_on(cell: IVec2, sand: bool) -> Option<&'static str> {
    let p = cell.as_vec2();
    let (x, z) = (p.x, p.y);
    if crate::camp::mine::open_cell(cell.x, cell.y)
        || crate::camp::layout::no_dig(x, z)
        || crate::camp::layout::no_grass(x, z)
        || crate::structures::sites::no_grass(x, z)
    {
        return Some("Здесь грядку не сделать");
    }
    if terrain::dug_depth(cell.x, cell.y) > 1.5 {
        return Some("Слишком глубоко: нужна земля у поверхности");
    }
    match terrain::ground_at(x, z) {
        Ground::Grass if terrain::dune_weight(x, z) < 0.5 => {}
        Ground::Sand if sand && terrain::dune_weight(x, z) < 0.5 => {}
        Ground::Sand => return Some("Песок не вспахать: нужна трава"),
        Ground::Underwater => return Some("Под водой ничего не вырастет"),
        _ => return Some("Слишком круто для грядки"),
    }
    (crate::critters::slope(p) > 0.7).then_some("Слишком круто для грядки")
}

/// На клетке что-то стоит: блок, дерево, камень, станция.
fn blocked(cell: IVec2, obstacles: Option<&Obstacles>) -> bool {
    let c = center(cell);
    let up = c + Vec3::Y * 0.2;
    if crate::building::grid::solid(up) || crate::building::grid::door_at(up) {
        return true;
    }
    obstacles.is_some_and(|o| {
        o.push_out_at(c.xz(), 0.35, c.y + 0.05).distance(c.xz()) > 1e-3 || o.rock_top_at(c.xz(), Some(c.y)).is_some_and(|t| t > c.y)
    })
}

/// Есть ли открытая вода не дальше `NEAR_WATER` м.
fn water_near(cell: IVec2) -> bool {
    let p = cell.as_vec2();
    (1..=NEAR_WATER).any(|r| {
        let n = 8 + r * 2;
        (0..n).any(|k| {
            let q = p + Vec2::from_angle(k as f32 / n as f32 * std::f32::consts::TAU) * r as f32;
            crate::water::surface_level(q.x, q.y).is_some()
        })
    })
}

impl Farm {
    fn touch(&mut self, cell: IVec2) {
        self.dirty.insert(cell);
        self.look.insert(cell);
    }

    /// Соседние грядки тоже перерисовать: края почвы сходятся.
    fn touch_around(&mut self, cell: IVec2) {
        self.touch(cell);
        for dz in -2..=2 {
            for dx in -2..=2 {
                self.look.insert(cell + IVec2::new(dx, dz));
            }
        }
    }

    fn put(&mut self, cell: IVec2, p: Plot) {
        if self.plots.insert(cell, p).is_none() {
            with_tilled(|s| {
                s.insert(cell);
            });
            self.touch_around(cell);
        } else {
            self.touch(cell);
        }
    }

    fn remove(&mut self, cell: IVec2) -> Option<Plot> {
        let p = self.plots.remove(&cell)?;
        with_tilled(|s| {
            s.remove(&cell);
        });
        self.touch_around(cell);
        Some(p)
    }

    /// Выполнить действие (одиночная игра и хост). `Ok` — что получает игрок.
    fn act(&mut self, cell: IVec2, act: Act, roll: u32) -> Result<Vec<(Item, u32)>, &'static str> {
        match act {
            Act::Till => {
                if self.plots.contains_key(&cell) {
                    return Err("Здесь уже вспахано");
                }
                if let Some(why) = refuse(cell) {
                    return Err(why);
                }
                if self.plots.len() >= MAX_PLOTS {
                    return Err("Здесь грядку не сделать");
                }
                self.put(cell, Plot::default());
                Ok(Vec::new())
            }
            Act::Plant(crop) => {
                let p = self.plots.get_mut(&cell).ok_or("Сначала вспаши землю косой (ПКМ)")?;
                if p.crop.is_some() {
                    return Err("Здесь уже посажено");
                }
                (p.crop, p.grow) = (Some(crop), 0.0);
                self.touch(cell);
                Ok(Vec::new())
            }
            Act::Harvest(extra) => {
                let p = self.plots.get_mut(&cell).filter(|p| p.ripe()).ok_or("Ещё не созрело")?;
                let crop = p.crop.take().ok_or("Ещё не созрело")?;
                p.grow = 0.0;
                self.touch(cell);
                Ok(crop.harvest(roll, extra.min(3)))
            }
            Act::Water(r) => {
                let mut any = false;
                let r = r.clamp(1, 2);
                for dz in -r..=r {
                    for dx in -r..=r {
                        let c = cell + IVec2::new(dx, dz);
                        if let Some(p) = self.plots.get_mut(&c) {
                            p.moist = WATER_SECS;
                            any = true;
                            self.touch(c);
                        }
                    }
                }
                if any { Ok(Vec::new()) } else { Err("Поливать можно только грядки") }
            }
            Act::Compost => {
                let p = self.plots.get_mut(&cell).filter(|p| p.crop.is_some() && !p.ripe()).ok_or("Тут нечему расти")?;
                p.grow = (p.grow + 0.12 + 0.10 * (roll % 101) as f32 / 100.0).min(1.0);
                self.touch(cell);
                Ok(Vec::new())
            }
        }
    }

    /// Что вернуть, если хост отказал.
    fn refund(act: Act) -> Vec<(Item, u32)> {
        match act {
            Act::Plant(c) => vec![(c.seed(), 1)],
            Act::Compost => vec![(Item::Compost, 1)],
            _ => Vec::new(),
        }
    }
}

/// Сколько из `dt` секунд после `from` (часы суток) светило солнце.
fn sun_secs(from: f32, dt: f32) -> f32 {
    use crate::sky::{CYCLE_SECS, DAY_SECS};
    let upto = |t: f32| (t / CYCLE_SECS).floor() * DAY_SECS + t.rem_euclid(CYCLE_SECS).min(DAY_SECS);
    upto(from + dt) - upto(from)
}

/// Случайное число действия.
fn roll(cell: IVec2, time: f32) -> u32 {
    let mut h = (cell.x as u32).wrapping_mul(0x8da6_b343) ^ (cell.y as u32).wrapping_mul(0xd816_3841) ^ time.to_bits().wrapping_mul(0x9E37_79B9);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^ h >> 15
}

/// Опыт за собранный куст.
const XP: u32 = 2;

pub struct FarmPlugin;

impl Plugin for FarmPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Farm>()
            .add_message::<TillHit>()
            .add_plugins((look::plugin, trees::plugin))
            .add_systems(PreUpdate, right_click.after(bevy::input::InputSystems).run_if(crate::menu::playing))
            .add_systems(
                Update,
                (
                    grow.run_if(crate::menu::playing),
                    aim.in_set(Aiming),
                    (till, pick, mow).chain().after(Aiming).run_if(crate::menu::playing),
                    command,
                ),
            );
    }
}

/// Коса ударила в землю на ПКМ (пишет `mining::strike` в момент удара).
#[derive(Message, Clone, Copy)]
pub struct TillHit {
    pub origin: Vec3,
    pub dir: Vec3,
}

/// Замах косой начат правой кнопкой: удар вспашет, а не скосит (ставит `hands`).
static TILLING: AtomicBool = AtomicBool::new(false);

pub fn set_tilling(on: bool) {
    TILLING.store(on, Ordering::Relaxed);
}

/// Забрать признак: следующий удар снова обычный.
pub fn take_tilling() -> bool {
    TILLING.swap(false, Ordering::Relaxed)
}

/// Клетка, в которую упирается взгляд, и точка на земле.
fn looked_cell(origin: Vec3, dir: Vec3) -> Option<(IVec2, Vec3)> {
    let q = crate::mining::ground_point(origin, dir, REACH)?;
    // Из шахты и ствола лифта поверхность не достать.
    let above = origin.y > crate::camp::mine::MINE_TOP && origin.y > terrain::surface_y(origin.x, origin.z);
    above.then(|| (q.xz().round().as_ivec2(), q))
}

/// Всё, чем мир отвечает на действие игрока.
#[derive(bevy::ecs::system::SystemParam)]
struct Hands<'w> {
    farm: ResMut<'w, Farm>,
    net: Res<'w, crate::net::Net>,
    time: Res<'w, Time>,
    gain: MessageWriter<'w, Gain>,
}

impl Hands<'_> {
    /// Своё действие: сразу (хост, одиночная игра) или просьба хосту. `true` — принято.
    fn request(&mut self, cell: IVec2, act: Act) -> bool {
        if self.net.is_guest() {
            // То, что и так видно, проверяем у себя: не гонять отказы по сети.
            let have = self.farm.plots.get(&cell);
            let bad = match act {
                Act::Till => have.map(|_| "Здесь уже вспахано").or_else(|| refuse(cell)),
                Act::Plant(_) if have.is_none() => Some("Сначала вспаши землю косой (ПКМ)"),
                Act::Plant(_) => have.filter(|p| p.crop.is_some()).map(|_| "Здесь уже посажено"),
                Act::Harvest(_) => have.is_none_or(|p| !p.ripe()).then_some("Ещё не созрело"),
                Act::Water(_) => None,
                Act::Compost => have.is_none_or(|p| p.crop.is_none() || p.ripe()).then_some("Тут нечему расти"),
            };
            if bad.is_some() {
                return false;
            }
            self.farm.asks.push(Ask { cell, act });
            return true;
        }
        match self.farm.act(cell, act, roll(cell, self.time.elapsed_secs())) {
            Ok(list) => {
                let at = center(cell) + Vec3::Y * 0.3;
                if matches!(act, Act::Harvest(_)) {
                    crate::level::earn(XP);
                }
                for (item, count) in list {
                    self.gain.write(Gain { item, count, at, wear: 0, mods: None });
                }
                true
            }
            Err(_) => false,
        }
    }
}

/// ПКМ с семенами, бутылочкой или ведром воды по грядке. Идёт до остальных систем: картошку и морковь
/// на ПКМ едят, воду пьют, поэтому сработавший клик здесь и кончается.
#[allow(clippy::too_many_arguments)]
fn right_click(
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    captured: Res<MouseCaptured>,
    (ui, chat): (Res<InventoryUi>, Res<crate::chat::ChatState>),
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    mut inv: ResMut<Inventory>,
    mut hands: Hands,
    dead: Res<crate::death_system::DeathState>,
    rules: Res<crate::rules::Rules>,
) {
    if !mouse.just_pressed(MouseButton::Right) || !captured.0 || ui.open || chat.open || dead.input_blocked() || rules.spectator() {
        return;
    }
    let Some(item) = inv.held() else { return };
    let crop = Crop::from_seed(item);
    // Чем поливают: докуда достаёт и что остаётся в руке.
    let water = match item {
        Item::WaterBottle => Some((1, Item::Bottle)),
        Item::WaterBucket => Some((2, Item::Bucket)),
        _ => None,
    };
    if crop.is_none() && water.is_none() {
        return;
    }
    let Some((cell, _)) = camera.single().ok().and_then(|c| looked_cell(c.translation(), c.forward().as_vec3())) else {
        return;
    };
    if !hands.farm.plots.contains_key(&cell) {
        // Мимо грядки: съедобное едят как обычно, ведро выливают (`bucket`).
        return;
    }
    mouse.clear_just_pressed(MouseButton::Right);
    let sel = inv.selected;
    if let Some(crop) = crop {
        if hands.request(cell, Act::Plant(crop)) {
            if !rules.creative() {
                inv.use_one(sel);
            }
            crate::sound::play_at(crate::sound::SfxId::PickDirt, center(cell));
        }
    } else if let Some((r, empty)) = water
        && hands.request(cell, Act::Water(r))
    {
        inv.use_one(sel);
        hands.gain.write(Gain { item: empty, count: 1, at: center(cell) + Vec3::Y * 0.4, wear: 0, mods: None });
        crate::sound::play_at(crate::sound::SfxId::SplashSmall, center(cell));
    }
}

/// Удар косой на ПКМ: вспахать клетку под взглядом.
#[allow(clippy::too_many_arguments)]
fn till(
    mut commands: Commands,
    mut hits: MessageReader<TillHit>,
    mut hands: Hands,
    obstacles: Res<Obstacles>,
    mut used: MessageWriter<crate::inventory::ToolUsed>,
    mut debris: ResMut<crate::mining::debris::DebrisAssets>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut regrow: MessageWriter<crate::nature::RegrowGrass>,
) {
    for h in hits.read() {
        let Some((cell, q)) = looked_cell(h.origin, h.dir) else { continue };
        if blocked(cell, Some(&obstacles)) {
            continue;
        }
        if !hands.request(cell, Act::Till) {
            continue;
        }
        regrow.write(crate::nature::RegrowGrass(grass_chunks(cell)));
        used.write(crate::inventory::ToolUsed { tool: crate::inventory::Tool::Scythe });
        crate::sound::play_at(crate::sound::SfxId::PickDirt, q);
        let mut rng = crate::mining::debris::Rng(u64::from(roll(cell, hands.time.elapsed_secs())) | 1);
        debris.burst(
            &mut commands,
            &mut materials,
            &mut rng,
            crate::mining::debris::Burst {
                at: center(cell) + Vec3::Y * 0.1,
                spread: Vec3::new(0.4, 0.05, 0.4),
                count: 10,
                colors: vec![[0.42, 0.28, 0.17], [0.32, 0.21, 0.13], [0.36, 0.60, 0.20]],
                size: (0.05, 0.12),
                speed: 1.6,
                up: 2.6,
                push: -h.dir.with_y(0.0),
                life: 1.2,
            },
        );
    }
}

fn aim(camera: Query<&GlobalTransform, With<PlayerCamera>>, farm: Res<Farm>, q: Query<(Entity, &look::PlotView)>, mut interact: ResMut<Interact>) {
    let Ok(cam) = camera.single() else { return };
    for (e, v) in &q {
        let Some(p) = farm.plots.get(&v.0).filter(|p| p.ripe()) else { continue };
        let Some(crop) = p.crop else { continue };
        let at = center(v.0) + Vec3::Y * 0.3;
        if let Some(d) = ray_hit(cam, at, 0.5) {
            interact.offer_item(e, d, crop.fruit(), 1, at);
            if interact.target == Some(e) {
                interact.note = Some("Собрать".into());
            }
        }
    }
}

/// E по созревшему.
fn pick(keys: Res<ButtonInput<KeyCode>>, chat: Res<crate::chat::ChatState>, interact: Res<Interact>, q: Query<&look::PlotView>, mut hands: Hands) {
    if chat.open || !keys.just_pressed(KeyCode::KeyE) {
        return;
    }
    if let Some(v) = interact.target.and_then(|e| q.get(e).ok())
        && hands.request(v.0, Act::Harvest(0))
    {
        crate::sound::play_at(crate::sound::SfxId::Leaves, center(v.0));
    }
}

/// Коса срезает всё созревшее в круге покоса (удача лезвия даёт лишнее). Незрелое не трогает.
fn mow(mut cuts: MessageReader<crate::nature::CutGrass>, mut hands: Hands) {
    for c in cuts.read() {
        if (c.r - crate::nature::SCYTHE_CUT).abs() > 1e-3 {
            continue;
        }
        let ripe: Vec<IVec2> = hands.farm.plots.iter().filter(|(k, p)| p.ripe() && k.as_vec2().distance(c.at) < c.r).map(|(k, _)| *k).collect();
        for cell in ripe {
            hands.request(cell, Act::Harvest(c.extra));
        }
    }
}

/// Раз в столько секунд считается рост и проверяется, цела ли земля.
const STEP: f32 = 1.0;

/// Рост (только хост и одиночная игра), влага, испорченные грядки.
#[allow(clippy::too_many_arguments)]
fn grow(
    time: Res<Time>,
    cycle: Res<crate::sky::DayCycle>,
    net: Res<crate::net::Net>,
    mut farm: ResMut<Farm>,
    mut next: Local<f32>,
    mut dug: MessageReader<crate::world::GroundChanged>,
    placed: Query<(&Transform, &crate::craft::Placed)>,
    lights: Query<(&crate::qol::light_sources::LightSource, &GlobalTransform)>,
    mut drop: MessageWriter<DropItem>,
    mut regrow: MessageWriter<crate::nature::RegrowGrass>,
) {
    let chunks: HashSet<IVec2> = dug.read().flat_map(|d| d.0.iter().copied()).collect();
    if farm.plots.is_empty() {
        farm.clock = None;
        return;
    }
    let guest = net.is_guest();
    // Земля рядом изменилась: вид по новому рельефу, вода могла прийти или уйти.
    if !chunks.is_empty() {
        let size = crate::world::CHUNK as f32;
        let close = |c: &IVec2| chunks.iter().any(|k| (c.as_vec2() / size - k.as_vec2() - 0.5).abs().max_element() < 1.2);
        let near: Vec<IVec2> = farm.plots.keys().copied().filter(close).collect();
        for c in near {
            farm.look.insert(c);
            if !guest && let Some(p) = farm.plots.get_mut(&c) {
                // Пока ищем заново, прежний ответ не забываем: иначе грядка мигнула бы сухой.
                p.near = p.near.filter(|n| *n && water_near(c)).map(|_| true);
            }
        }
    }
    // Поиск воды дорогой: по одной грядке за кадр.
    if let Some(c) = farm.plots.iter().find(|(_, p)| p.near.is_none()).map(|(c, _)| *c) {
        let found = water_near(c);
        if let Some(p) = farm.plots.get_mut(&c) {
            let was = p.wet();
            p.near = Some(found);
            if p.wet() != was {
                farm.touch(c);
            }
        }
    }
    if guest || time.elapsed_secs() < *next {
        return;
    }
    *next = time.elapsed_secs() + STEP;
    let Some(was) = farm.clock.replace(cycle.time) else { return };
    // Часы суток идут по кругу; шаг назад — это следующие сутки.
    let dt = (cycle.time - was).rem_euclid(crate::sky::CYCLE_SECS);
    // Сутки остановлены правилом мира (`doDaylightCycle`): посевы растут по обычным часам.
    let dt = if dt == 0.0 { STEP } else { dt };
    let stations: HashSet<IVec2> = placed.iter().map(|(tf, _)| tf.translation.xz().round().as_ivec2()).collect();
    let sun = if dt == STEP { if was < crate::sky::DAY_SECS { dt } else { 0.0 } } else { sun_secs(was, dt) };
    // Лампы нужны только тогда, когда солнце светило не всё время.
    let lamps: Vec<Vec3> = if sun >= dt {
        Vec::new()
    } else {
        let hung = placed.iter().filter(|(_, p)| p.item == Item::Lamp).map(|(tf, _)| tf.translation);
        lights.iter().filter(|(l, _)| l.power > 0.0 && !l.own).map(|(_, tf)| tf.translation()).chain(hung).collect()
    };
    let (mut spoiled, mut changed) = (Vec::new(), Vec::new());
    for (c, p) in farm.plots.iter_mut() {
        let y = terrain::node_height(c.x, c.y);
        let moved = (y - *p.y.get_or_insert(y)).abs() > 0.05;
        if moved || stations.contains(c) || blocked(*c, None) {
            spoiled.push(*c);
            continue;
        }
        let before = (p.stage(), p.wet());
        let lit = if lamps.iter().any(|l| l.distance(Vec3::new(c.x as f32, y, c.y as f32)) < LIGHT_R) { dt } else { sun };
        p.advance(dt, lit);
        if (p.stage(), p.wet()) != before {
            changed.push(*c);
        }
    }
    for c in changed {
        farm.touch(c);
    }
    for c in spoiled {
        if let Some(Plot { crop: Some(crop), .. }) = farm.remove(c) {
            drop.write(DropItem { stack: Stack::new(crop.seed(), 1), at: Some((center(c) + Vec3::Y * 0.4, Vec3::Y)), calm: true });
        }
        regrow.write(crate::nature::RegrowGrass(grass_chunks(c)));
    }
}

// ---------- Сеть ----------

/// Изменения для сети: хост — клетки, гость — просьбы.
pub fn collect(world: &mut World) -> Vec<Change> {
    let guest = world.resource::<crate::net::Net>().is_guest();
    let mut farm = world.resource_mut::<Farm>();
    if farm.dirty.is_empty() && farm.asks.is_empty() {
        return Vec::new();
    }
    let farm = &mut *farm;
    let dirty = std::mem::take(&mut farm.dirty);
    let asks = std::mem::take(&mut farm.asks);
    if guest {
        return asks.into_iter().map(ask_change).collect();
    }
    let state = |p: &Plot| (p.crop.map_or("", Crop::id).to_string(), p.grow, p.wet());
    dirty.into_iter().map(|c| Change::Plot { cell: c.to_array(), state: farm.plots.get(&c).map(state) }).collect()
}

/// Начало синхронизации: всё, что есть, у всех уже одинаково.
pub fn synced(world: &mut World) {
    let mut farm = world.resource_mut::<Farm>();
    farm.dirty.clear();
    farm.asks.clear();
}

fn ask_change(a: Ask) -> Change {
    let (act, crop, extra) = match a.act {
        Act::Till => (0, "", 0),
        Act::Plant(c) => (1, c.id(), 0),
        Act::Harvest(n) => (2, "", n),
        Act::Water(r) => (3, "", r as u32),
        Act::Compost => (4, "", 0),
    };
    Change::FarmAsk { cell: a.cell.to_array(), act, crop: crop.into(), extra }
}

fn give(cell: [i32; 2], list: Vec<(Item, u32)>, note: &str) -> Change {
    Change::FarmGive { cell, items: list.into_iter().map(|(i, n)| (i.id().to_string(), n)).collect(), note: note.into() }
}

/// Хост: просьба гостя. Ответ — что отдать ему (урожай, возврат) и что сказать.
pub fn host_ask(world: &mut World, cell: [i32; 2], act: u8, crop: &str, extra: u32) -> Option<Change> {
    let act = match act {
        0 => Act::Till,
        1 => Act::Plant(Crop::from_id(crop)?),
        2 => Act::Harvest(extra),
        3 => Act::Water(extra.min(2) as i32),
        4 => Act::Compost,
        _ => return None,
    };
    let c = IVec2::from(cell);
    if act == Act::Till && blocked(c, world.get_resource::<Obstacles>()) {
        return Some(give(cell, Vec::new(), "Здесь что-то мешает"));
    }
    let r = roll(c, world.resource::<Time>().elapsed_secs());
    let done = world.resource_mut::<Farm>().act(c, act, r);
    if act == Act::Till && done.is_ok() {
        world.write_message(crate::nature::RegrowGrass(grass_chunks(c)));
    }
    match done {
        Ok(list) if list.is_empty() => None,
        Ok(list) => Some(give(cell, list, "")),
        Err(why) => Some(give(cell, Farm::refund(act), why)),
    }
}

/// Гость: состояние клетки от хоста.
pub fn remote_plot(world: &mut World, cell: [i32; 2], state: Option<(String, f32, bool)>) {
    if !world.resource::<crate::net::Net>().is_guest() {
        return;
    }
    let c = IVec2::from(cell);
    let mut farm = world.resource_mut::<Farm>();
    let have = farm.plots.contains_key(&c);
    let fresh = have != state.is_some();
    match state {
        Some((crop, grow, wet)) if have || farm.plots.len() < MAX_PLOTS => {
            farm.put(c, Plot { crop: Crop::from_id(&crop), grow: grow.clamp(0.0, 1.0), moist: 0.0, near: Some(wet), y: None });
        }
        Some(_) => {}
        None => {
            farm.remove(c);
        }
    }
    if fresh {
        world.write_message(crate::nature::RegrowGrass(grass_chunks(c)));
    }
}

/// Гость: урожай или возврат семян от хоста.
pub fn remote_give(world: &mut World, cell: [i32; 2], items: &[(String, u32)], note: &str) {
    let at = center(IVec2::from(cell)) + Vec3::Y * 0.3;
    for (id, n) in items.iter().take(4) {
        if let Some(item) = Item::from_id(id) {
            world.write_message(Gain { item, count: (*n).min(16), at, wear: 0, mods: None });
        }
    }
    // Записка — отказ: это вернулись семена, а не урожай.
    if note.is_empty() && !items.is_empty() {
        crate::level::earn(XP);
    }
}

// ---------- Сохранение ----------

pub fn save_lines(world: &World) -> Vec<String> {
    let mut v: Vec<(IVec2, Plot)> = world.resource::<Farm>().plots.iter().map(|(c, p)| (*c, *p)).collect();
    v.sort_by_key(|(c, _)| (c.x, c.y));
    v.into_iter().map(|(c, p)| format!("{} {} {} {:.4} {:.0}", c.x, c.y, p.crop.map_or("-", Crop::id), p.grow, p.moist)).collect()
}

fn parse(line: &str) -> Option<(IVec2, Plot)> {
    let w: Vec<&str> = line.split_whitespace().collect();
    let [x, z, crop, grow, moist] = w[..] else { return None };
    let num = |s: &str, hi: f32| s.parse::<f32>().ok().filter(|v| v.is_finite()).map(|v| v.clamp(0.0, hi));
    Some((IVec2::new(x.parse().ok()?, z.parse().ok()?), Plot { crop: Crop::from_id(crop), grow: num(grow, 1.0)?, moist: num(moist, WATER_SECS)?, near: None, y: None }))
}

pub fn load(world: &mut World, lines: &[String]) {
    reset(world);
    let mut farm = world.resource_mut::<Farm>();
    for (c, p) in lines.iter().filter_map(|l| parse(l)).take(MAX_PLOTS) {
        farm.put(c, p);
    }
    farm.dirty.clear();
    // Чанки с травой могли построиться раньше.
    let mut chunks: Vec<IVec2> = farm.plots.keys().flat_map(|c| grass_chunks(*c)).collect();
    chunks.sort_by_key(|c| (c.x, c.y));
    chunks.dedup();
    if !chunks.is_empty() {
        world.write_message(crate::nature::RegrowGrass(chunks));
    }
}

/// Новый мир: грядок нет. Старые модели уберёт `look`: их клеток больше нет.
pub fn reset(world: &mut World) {
    *world.resource_mut::<Farm>() = Farm::default();
    with_tilled(HashSet::clear);
}

// ---------- Проверка ----------

fn command(
    mut cmds: MessageReader<crate::chat::ChatCommand>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    mut farm: ResMut<Farm>,
    mut regrow: MessageWriter<crate::nature::RegrowGrass>,
) {
    for crate::chat::ChatCommand(c) in cmds.read() {
        let (Some(arg), true) = (c.strip_prefix("farm "), crate::DEV) else { continue };
        let mut chunks = Vec::new();
        let all: Vec<IVec2> = farm.plots.keys().copied().collect();
        match arg.trim() {
            // Следующий удар косой вспашет: `/hold scythe`, `/farm till`, `/hit 1`.
            "till" => set_tilling(true),
            "grow" => {
                for c in all {
                    if let Some(p) = farm.plots.get_mut(&c) {
                        p.grow = 1.0;
                    }
                    farm.touch(c);
                }
            }
            "clear" => {
                for c in all {
                    farm.remove(c);
                    chunks.extend(grass_chunks(c));
                }
            }
            "field" => {
                let Ok(cam) = camera.single() else { continue };
                let f = cam.forward().as_vec3().with_y(0.0).normalize_or(Vec3::NEG_Z);
                let side = f.cross(Vec3::Y);
                // Ряды — культуры, слева направо — пустая грядка и четыре стадии; дальний ряд сухой.
                for (r, crop) in Crop::ALL.into_iter().enumerate() {
                    for k in 0..5 {
                        let p = cam.translation() + f * (2.0 + r as f32) + side * (k as f32 - 2.0);
                        let cell = p.xz().round().as_ivec2();
                        if refuse(cell).is_some() {
                            continue;
                        }
                        let grow = (k as f32 - 1.0) / (STAGES - 1) as f32;
                        let moist = if r == 3 { 0.0 } else { WATER_SECS };
                        farm.put(cell, Plot { crop: (k > 0).then_some(crop), grow: grow.max(0.0), moist, near: Some(false), y: None });
                        chunks.extend(grass_chunks(cell));
                    }
                }
            }
            _ => {}
        }
        chunks.sort_by_key(|c| (c.x, c.y));
        chunks.dedup();
        regrow.write(crate::nature::RegrowGrass(chunks));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn farm_with(cell: IVec2, p: Plot) -> Farm {
        let mut f = Farm::default();
        f.plots.insert(cell, p);
        f
    }

    #[test]
    fn crops_need_water_and_time() {
        let wet = |crop| Plot { crop: Some(crop), near: Some(true), ..default() };
        for c in Crop::ALL {
            let mut p = wet(c);
            p.advance(c.secs() * 0.5, c.secs() * 0.5);
            assert!((p.grow - 0.5).abs() < 1e-3 && !p.ripe());
            p.advance(c.secs(), c.secs());
            assert!(p.ripe() && p.grow == 1.0 && p.stage() == STAGES - 1);
            let mut dry = Plot { near: Some(false), ..wet(c) };
            dry.advance(c.secs(), c.secs());
            assert!((dry.grow - c.dry_speed()).abs() < 1e-5, "{c:?} на сухой земле");
        }
        // Полив кончился посреди долгого шага: выросло ровно за влажное время.
        let mut p = Plot { crop: Some(Crop::Potato), near: Some(false), moist: 102.0, ..default() };
        p.advance(5000.0, 5000.0);
        assert!((p.grow - 0.1).abs() < 1e-3 && !p.wet());
    }

    /// В темноте не растёт; ночь, проспанная целиком, роста не даёт, с лампой — даёт.
    #[test]
    fn crops_need_light() {
        use crate::sky::{CYCLE_SECS, DAY_SECS};
        let night = CYCLE_SECS - DAY_SECS;
        assert_eq!(sun_secs(DAY_SECS, night), 0.0);
        assert!((sun_secs(DAY_SECS - 100.0, night + 150.0) - 150.0).abs() < 0.01);
        assert!((sun_secs(10.0, 50.0) - 50.0).abs() < 0.01);
        let mut p = Plot { crop: Some(Crop::Radish), near: Some(true), ..default() };
        p.advance(night, sun_secs(DAY_SECS, night));
        assert_eq!(p.grow, 0.0);
        p.advance(48.0, 48.0);
        assert!((p.grow - 0.1).abs() < 1e-3);
    }

    /// Пятно почвы: одиночная грядка круглее клетки, соседние сливаются, вдали земли нет.
    #[test]
    fn soil_is_a_blob_not_a_square() {
        let one = |c: IVec2| c == IVec2::ZERO;
        let (mut corner, mut side) = (0, 0);
        for i in 0..20 {
            // Разный край — разный шум, поэтому смотрим много клеток.
            let o = IVec2::new(i * 17, -i * 11);
            let has = |c: IVec2| one(c - o);
            assert!(cover(o.as_vec2(), has) > SOIL);
            corner += usize::from(cover(o.as_vec2() + 0.62, has) > SOIL);
            side += usize::from(cover(o.as_vec2() + Vec2::X * 0.55, has) > SOIL);
            let pair = |c: IVec2| one(c - o) || one(c - o - IVec2::X);
            assert!(cover(o.as_vec2() + Vec2::X * 0.5, pair) > SOIL + 0.1, "между соседями щели нет");
            assert!(cover(o.as_vec2() + Vec2::X * 1.3, has) < SOIL);
        }
        assert!(corner < side, "углы срезаны: {corner} {side}");
    }

    #[test]
    fn plant_water_harvest_cycle() {
        let c = IVec2::new(3, -4);
        let mut f = farm_with(c, Plot::default());
        assert!(f.act(c + IVec2::X, Act::Plant(Crop::Wheat), 0).is_err(), "без грядки не сажают");
        assert!(f.act(c, Act::Plant(Crop::Wheat), 0).is_ok());
        assert!(f.act(c, Act::Plant(Crop::Radish), 0).is_err(), "занято");
        assert!(f.act(c, Act::Harvest(0), 0).is_err(), "не созрело");
        assert!(f.act(c + IVec2::new(2, 2), Act::Water(1), 0).is_err(), "бутылочка так далеко не достаёт");
        assert!(f.act(c + IVec2::new(2, 2), Act::Water(2), 0).is_ok(), "а ведро — да");
        assert!(f.act(c + IVec2::new(1, 1), Act::Water(1), 0).is_ok(), "полив достаёт до соседней клетки");
        assert!(f.plots[&c].wet());
        assert!(f.act(c + IVec2::new(5, 0), Act::Water(2), 0).is_err());
        f.plots.get_mut(&c).unwrap().grow = 1.0;
        let got = f.act(c, Act::Harvest(1), 7).unwrap();
        assert!(got.iter().any(|(i, n)| *i == Item::Wheat && *n >= 2) && got.iter().any(|(i, _)| *i == Item::WheatSeeds));
        // Второй раз то же не собрать, грядка осталась.
        assert!(f.act(c, Act::Harvest(0), 7).is_err());
        assert!(f.plots.contains_key(&c));
    }

    /// Посев окупается, но не бесконечной горой: в среднем не больше трёх штук с куста.
    #[test]
    fn yields_are_modest_and_replant() {
        for c in Crop::ALL {
            let (mut fruit, mut seed) = (0, 0);
            for r in 0..4096u32 {
                let list = c.harvest(r.wrapping_mul(2_654_435_761) >> 4, 0);
                fruit += list.iter().filter(|(i, _)| *i == c.fruit()).map(|x| x.1).sum::<u32>();
                seed += list.iter().filter(|(i, _)| *i == c.seed()).map(|x| x.1).sum::<u32>();
            }
            let (fruit, seed) = (fruit as f32 / 4096.0, seed as f32 / 4096.0);
            assert!((1.4..=3.1).contains(&fruit) && seed >= 1.0, "{c:?}: {fruit} {seed}");
        }
    }

    #[test]
    fn seeds_and_ids_match() {
        for c in Crop::ALL {
            assert_eq!(Crop::from_id(c.id()), Some(c));
            assert_eq!(Crop::from_seed(c.seed()), Some(c));
            assert!(Item::from_id(c.seed().id()) == Some(c.seed()) && Item::from_id(c.fruit().id()) == Some(c.fruit()));
        }
        assert_eq!(Crop::from_seed(Item::Stone), None);
    }

    #[test]
    fn saved_lines_round_trip_and_skip_garbage() {
        let _s = terrain::lock_seed(0);
        let mut w = World::new();
        w.init_resource::<Farm>();
        w.init_resource::<bevy::ecs::message::Messages<crate::nature::RegrowGrass>>();
        let lines: Vec<String> = ["5 -7 carrot 0.5000 120", "6 -7 - 0.0000 0", "мусор", "1 2 wheat NaN 0", "8 8 wheat 9 99999"].map(String::from).to_vec();
        load(&mut w, &lines);
        assert_eq!(save_lines(&w), ["5 -7 carrot 0.5000 120", "6 -7 - 0.0000 0", "8 8 wheat 1.0000 900"]);
        assert!(tilled(5.3, -7.2) && !tilled(5.0, -9.0));
        reset(&mut w);
        assert!(save_lines(&w).is_empty() && !tilled(5.0, -7.0));
    }

    #[test]
    fn only_flat_grass_can_be_tilled() {
        let _s = terrain::lock_seed(0);
        crate::water::refresh_sea();
        let (mut ok, mut no) = (0, 0);
        for z in (-200..200).step_by(7) {
            for x in (-200..200).step_by(7) {
                if refuse(IVec2::new(x, z)).is_none() {
                    ok += 1;
                    assert_eq!(terrain::ground_at(x as f32, z as f32), Ground::Grass);
                } else {
                    no += 1;
                }
            }
        }
        assert!(ok > 100 && no > 100, "{ok} {no}");
        assert!(refuse(IVec2::ZERO).is_some(), "в беседке грядок нет");
    }

    /// Клик семенами по грядке: сажает и тратит одну штуку; сытная морковь при этом не съедается,
    /// мимо грядки клик остаётся еде. Полив возвращает пустую бутылочку.
    #[test]
    fn right_click_plants_and_waters() {
        let _s = terrain::lock_seed(0);
        let mut app = App::new();
        app.insert_resource(MouseCaptured(true))
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<InventoryUi>()
            .init_resource::<crate::chat::ChatState>()
            .init_resource::<crate::death_system::DeathState>()
            .init_resource::<crate::rules::Rules>()
            .init_resource::<crate::net::Net>()
            .init_resource::<Time>()
            .init_resource::<Farm>()
            .add_message::<Gain>()
            .insert_resource(Inventory::empty())
            .add_systems(Update, right_click);
        let cell = IVec2::new(-120, -110);
        app.world_mut().resource_mut::<Farm>().put(cell, Plot::default());
        // Смотрим на грядку сверху.
        let eye = center(cell) + Vec3::new(0.0, 1.7, 0.6);
        let look = Transform::from_translation(eye).looking_at(center(cell), Vec3::Y);
        let cam = app.world_mut().spawn((PlayerCamera, GlobalTransform::from(look))).id();
        let mut click = |app: &mut App, item: Item, n: u32| {
            app.world_mut().resource_mut::<Inventory>().slots[0] = Some(Stack::new(item, n));
            let mut m = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
            m.reset_all();
            m.press(MouseButton::Right);
            app.update();
            let eaten = !app.world().resource::<ButtonInput<MouseButton>>().just_pressed(MouseButton::Right);
            (eaten, app.world().resource::<Inventory>().slots[0].map_or(0, |s| s.count))
        };
        assert_eq!(click(&mut app, Item::Carrot, 5), (true, 4));
        assert_eq!(app.world().resource::<Farm>().plots[&cell].crop, Some(Crop::Carrot));
        assert_eq!(click(&mut app, Item::WheatSeeds, 5), (true, 5), "занято: семена целы");
        assert_eq!(click(&mut app, Item::WaterBottle, 1), (true, 0));
        assert!(app.world().resource::<Farm>().plots[&cell].moist > 0.0);
        let aside = look.with_translation(eye + Vec3::X * 3.0);
        *app.world_mut().get_mut::<GlobalTransform>(cam).unwrap() = aside.into();
        assert_eq!(click(&mut app, Item::Carrot, 5), (false, 5), "мимо грядки морковь едят");
        with_tilled(HashSet::clear);
    }

    /// Ровные поля без деревьев для снимков: `cargo test print_fields -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn print_fields() {
        let _s = terrain::lock_seed(0);
        crate::water::refresh_sea();
        for z in (-150..150).step_by(5) {
            for x in (-150..150).step_by(5) {
                let cells = || (-5..=5).flat_map(move |i| (-5..=5).map(move |j| IVec2::new(x + i, z + j)));
                let (lo, hi) = cells().fold((f32::MAX, f32::MIN), |(a, b), c| (a.min(center(c).y), b.max(center(c).y)));
                let at = Vec2::new(x as f32, z as f32);
                let area = crate::nature::Area { min: at - 7.0, max: at + 7.0 };
                if hi - lo < 1.2 && cells().all(|c| refuse(c).is_none()) && crate::nature::plan_area(area).is_empty() {
                    println!("поле {x},{:.1},{z} вода рядом: {}", lo, water_near(IVec2::new(x, z)));
                }
            }
        }
    }

    /// Хост выполняет просьбы гостя; отказ возвращает семена, урожай получает один.
    #[test]
    fn host_answers_guest() {
        let mut w = World::new();
        w.init_resource::<Farm>();
        w.init_resource::<Time>();
        let c = [40, 41];
        w.resource_mut::<Farm>().plots.insert(IVec2::from(c), Plot::default());
        assert_eq!(host_ask(&mut w, c, 1, "carrot", 0), None);
        let back = host_ask(&mut w, c, 1, "radish", 0).expect("отказ");
        assert!(matches!(&back, Change::FarmGive { items, note, .. } if items[..] == [("radish_seeds".to_string(), 1)] && !note.is_empty()));
        assert!(matches!(host_ask(&mut w, c, 2, "", 0), Some(Change::FarmGive { items, .. }) if items.is_empty()));
        w.resource_mut::<Farm>().plots.get_mut(&IVec2::from(c)).unwrap().grow = 1.0;
        let got = host_ask(&mut w, c, 2, "", 99).expect("урожай");
        assert!(matches!(&got, Change::FarmGive { items, note, .. } if items[0].0 == "carrot" && items[0].1 <= 6 && note.is_empty()));
        assert!(matches!(host_ask(&mut w, c, 2, "", 0), Some(Change::FarmGive { items, .. }) if items.is_empty()), "второму — отказ");
        assert_eq!(host_ask(&mut w, c, 9, "", 0), None);
    }
}
