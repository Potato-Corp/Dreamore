//! Торговый автомат (Plot Update, этап D): бежевый компьютер с чёрно-зелёным терминалом.
//! Продажа руд за доллары по плавающим ценам и покупка бустов на время: скорость, удача, Haste.
//!
//! Рынок — чистые функции (`price`, `trend`, `demand`) от часов рынка `Market::clock`
//! (секунды игры в этом мире) и того, сколько недавно продано (`Market::sold`, рассасывается).
//! Бусты действуют по всему миру через `speed()`, `luck()`, `haste()` (атомики, чтобы не
//! протаскивать ресурс в системы движения и ударов).

use crate::books::Books;
use crate::camp::ore::Mineral;
use crate::chat::ChatCommand;
use crate::inventory::ui::PanelRoot;
use crate::inventory::{Inventory, InventoryUi, Item, ItemIcons, Stack};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::ui::RelativeCursorPosition;
use std::sync::atomic::{AtomicU32, Ordering};

// ---------- рынок ----------

/// Длина рыночного «дня»: за это время цены переходят к новым.
pub const EPOCH: f32 = 150.0;
/// Сколько долларов стоит одна монетка (цены минералов в `Mineral::price_range` — в долларах).
pub const DOLLARS_PER_COIN: f32 = 20.0;
/// Продажа одного кристалла сбивает цену на эту долю, проданное рассасывается за `SOLD_FADE` с на штуку.
const SOLD_HIT: f32 = 0.04;
const SOLD_FADE: f32 = 20.0;

fn hash(a: u64, b: u64) -> u64 {
    let mut x = a.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ b.wrapping_add(0x632B_E59B_D9B4_E019);
    x ^= x >> 31;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 29;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 32)
}

fn unit(h: u64) -> f32 {
    (h >> 40) as f32 / (1u64 << 24) as f32
}

fn index(m: Mineral) -> u64 {
    Mineral::ALL.iter().position(|x| *x == m).unwrap_or(0) as u64
}

/// Минерал, на который в этот рыночный день спрос (цена ×1,8).
pub fn demand(epoch: u64) -> Mineral {
    Mineral::ALL[(hash(epoch, 77) % Mineral::ALL.len() as u64) as usize]
}

/// Множитель цены минерала в рыночный день `epoch`: 0,6..1,5, у минерала спроса ×1,8.
pub fn trend(m: Mineral, epoch: u64) -> f32 {
    let k = 0.6 + 0.9 * unit(hash(index(m) + 1, epoch));
    if demand(epoch) == m { k * 1.8 } else { k }
}

/// Базовая цена в долларах: середина ценового диапазона минерала.
pub fn base(m: Mineral) -> f32 {
    m.price_range().map_or(DOLLARS_PER_COIN, |(lo, hi)| (lo + hi) as f32 * 0.5)
}

/// Цена одного кристалла в долларах сейчас (не меньше 1). Между днями — плавный переход.
pub fn price(m: Mineral, clock: f32, sold: f32) -> u32 {
    let t = (clock / EPOCH).max(0.0);
    let e = t.floor() as u64;
    let f = t.fract();
    let s = f * f * (3.0 - 2.0 * f);
    let k = trend(m, e) * (1.0 - s) + trend(m, e + 1) * s;
    let glut = 1.0 / (1.0 + SOLD_HIT * sold.max(0.0));
    (base(m) * k * glut).round().max(1.0) as u32
}

// ---------- бусты ----------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Boost {
    Speed,
    Luck,
    Haste,
}

impl Boost {
    pub const ALL: [Boost; 3] = [Boost::Speed, Boost::Luck, Boost::Haste];

    pub fn name(self) -> &'static str {
        match self {
            Boost::Speed => "СКОРОСТЬ",
            Boost::Luck => "УДАЧА",
            Boost::Haste => "HASTE",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Boost::Speed => "+35% к бегу, ходьбе и плаванию",
            Boost::Luck => "40% шанс поднять два кристалла вместо одного",
            Boost::Haste => "удары и добыча на 40% быстрее",
        }
    }

    /// Цена в долларах за `BOOST_SECS`.
    pub fn cost(self) -> u32 {
        match self {
            Boost::Speed => 240,
            Boost::Luck => 500,
            Boost::Haste => 360,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Boost::Speed => "speed",
            Boost::Luck => "luck",
            Boost::Haste => "haste",
        }
    }

    fn from_id(s: &str) -> Option<Boost> {
        Boost::ALL.into_iter().find(|b| b.id() == s)
    }
}

/// Одна покупка буста: столько секунд, копятся не больше `BOOST_MAX`.
pub const BOOST_SECS: f32 = 180.0;
pub const BOOST_MAX: f32 = 900.0;

const SPEED_K: f32 = 1.35;
const LUCK_K: f32 = 0.4;
const HASTE_K: f32 = 1.4;

static SPEED: AtomicU32 = AtomicU32::new(0x3F80_0000);
static LUCK: AtomicU32 = AtomicU32::new(0);
static HASTE: AtomicU32 = AtomicU32::new(0x3F80_0000);
static LUCK_ROLL: AtomicU32 = AtomicU32::new(1);

/// Множитель скорости игрока (1 — без буста).
pub fn speed() -> f32 {
    f32::from_bits(SPEED.load(Ordering::Relaxed))
}

/// Шанс двойного кристалла (0 — без буста).
pub fn luck() -> f32 {
    f32::from_bits(LUCK.load(Ordering::Relaxed))
}

/// Множитель скорости ударов (1 — без буста).
pub fn haste() -> f32 {
    f32::from_bits(HASTE.load(Ordering::Relaxed))
}

/// Сколько кристаллов дать за поднятый: 2 при удаче.
pub fn lucky_count() -> u32 {
    let l = luck();
    if l <= 0.0 {
        return 1;
    }
    let n = LUCK_ROLL.fetch_add(1, Ordering::Relaxed) as u64;
    if unit(hash(n, 991)) < l { 2 } else { 1 }
}

#[derive(Resource, Default)]
pub struct Market {
    /// Часы рынка: секунды игры в этом мире.
    pub clock: f32,
    /// Недавно продано по минералам (рассасывается).
    pub sold: HashMap<Mineral, f32>,
    /// Осталось секунд у бустов (по `Boost::ALL`).
    pub boosts: [f32; 3],
    /// Строка ответа терминала.
    line: String,
    /// Лист списка продажи.
    page: usize,
    /// Деньги игрока в долларах (продажа руд, покупка бустов). Видны под чатом.
    pub money: u32,
}

impl Market {
    pub fn price(&self, m: Mineral) -> u32 {
        price(m, self.clock, self.sold.get(&m).copied().unwrap_or(0.0))
    }

    fn epoch(&self) -> u64 {
        (self.clock / EPOCH).max(0.0) as u64
    }

    /// Добавить буст на `BOOST_SECS` (false — уже максимум).
    pub fn buy(&mut self, b: Boost) -> bool {
        let t = &mut self.boosts[b as usize];
        if *t + BOOST_SECS > BOOST_MAX + 1.0 {
            return false;
        }
        *t += BOOST_SECS;
        true
    }
}

pub fn save_lines(world: &World) -> Vec<String> {
    let m = world.resource::<Market>();
    let mut v = vec![format!("clock {:.1}", m.clock), format!("money {}", m.money)];
    for b in Boost::ALL {
        let t = m.boosts[b as usize];
        if t > 0.0 {
            v.push(format!("boost {} {t:.1}", b.id()));
        }
    }
    let mut sold: Vec<_> = m.sold.iter().filter(|(_, n)| **n > 0.05).collect();
    sold.sort_by_key(|(m, _)| m.id());
    for (min, n) in sold {
        v.push(format!("sold {} {n:.2}", min.id()));
    }
    v
}

fn parse(lines: &[String]) -> Market {
    let mut m = Market::default();
    for l in lines {
        let w: Vec<&str> = l.split_whitespace().collect();
        match w.as_slice() {
            ["clock", t] => m.clock = t.parse().unwrap_or(0.0),
            ["money", n] => m.money = n.parse().unwrap_or(0),
            ["boost", id, t] => {
                if let (Some(b), Ok(t)) = (Boost::from_id(id), t.parse::<f32>()) {
                    m.boosts[b as usize] = t.clamp(0.0, BOOST_MAX);
                }
            }
            ["sold", id, n] => {
                if let (Some(min), Ok(n)) = (Mineral::ALL.into_iter().find(|x| x.id() == *id), n.parse::<f32>()) {
                    m.sold.insert(min, n);
                }
            }
            _ => {}
        }
    }
    m
}

pub fn load(world: &mut World, lines: &[String]) {
    *world.resource_mut::<Market>() = parse(lines);
}

/// Новый мир: рынок с нуля, бустов нет.
pub fn reset(world: &mut World) {
    *world.resource_mut::<Market>() = Market::default();
}

// ---------- модель ----------

// ---------- счётчик денег под чатом ----------

#[derive(Component)]
pub struct MoneyHud;

/// Деньги на экране игры: «$ 12 500» под окном чата (узел создаёт `chat::spawn_ui`).
/// Число догоняет новое значение плавно.
fn money_hud(
    market: Res<Market>,
    screen: Res<crate::menu::Screen>,
    mut q: Query<(&mut Text, &mut Visibility), With<MoneyHud>>,
    time: Res<Time>,
    mut shown: Local<Option<f32>>,
) {
    let Ok((mut t, mut v)) = q.single_mut() else { return };
    let show = *screen == crate::menu::Screen::Playing;
    v.set_if_neq(if show { Visibility::Inherited } else { Visibility::Hidden });
    let goal = market.money as f32;
    let cur = shown.get_or_insert(goal);
    *cur += (goal - *cur) * (time.delta_secs() * 8.0).min(1.0);
    if (goal - *cur).abs() < 1.0 {
        *cur = goal;
    }
    let want = format!("$ {}", group(cur.round() as u32));
    if t.0 != want {
        t.0 = want;
    }
}

/// Мелкая серая строка над деньгами.
#[derive(Component)]
pub struct InfoHud;

/// Компас из символов: окно ±90° курса, 5 клеток по 45°, буквы N, E, S, W там, где эти
/// стороны света (просьба 2026-12-04: не только север).
/// `heading` — курс по часовой от севера (−Z), градусы.
pub fn compass_text(heading: f32) -> String {
    let mut cells = ["-"; 5];
    for (side, name) in [(0.0f32, "N"), (90.0, "E"), (180.0, "S"), (270.0, "W")] {
        // Где сторона относительно взгляда: правее — положительно.
        let rel = (side - heading + 540.0).rem_euclid(360.0) - 180.0;
        let k = (rel / 45.0).round() as i32 + 2;
        if (0..5).contains(&k) {
            cells[k as usize] = name;
        }
    }
    format!("( {} )", cells.join(" "))
}

fn info_hud(
    screen: Res<crate::menu::Screen>,
    real: Res<Time<Real>>,
    player: Query<&crate::player::Player>,
    mut q: Query<(&mut Text, &mut Visibility), With<InfoHud>>,
    mut fps: Local<(f32, f32, u32)>,
) {
    let Ok((mut t, mut v)) = q.single_mut() else { return };
    let show = *screen == crate::menu::Screen::Playing;
    v.set_if_neq(if show { Visibility::Inherited } else { Visibility::Hidden });
    let dt = real.delta_secs().max(1e-4);
    // Сглаженный FPS, число меняется раз в 0,25 с (иначе мельтешит).
    fps.0 += (1.0 / dt - fps.0) * (dt * 4.0).min(1.0);
    fps.1 -= dt;
    if fps.1 <= 0.0 {
        fps.1 = 0.25;
        fps.2 = fps.0.round() as u32;
    }
    let heading = player.single().map_or(0.0, |p| -p.yaw.to_degrees());
    let want = format!("{}FPS   {}   Pixel Potato", fps.2, compass_text(heading));
    if t.0 != want {
        t.0 = want;
    }
}

/// 1250000 → «1 250 000».
fn group(n: u32) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

// ---------- плагин ----------

pub struct ShopPlugin;

impl Plugin for ShopPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Market>().add_systems(
            Update,
            (commands_in, tick.run_if(crate::menu::playing), spawn_ui, window_input, draw_window, fx, money_hud, info_hud).chain(),
        );
    }
}

/// Эффекты (просьба 2026-12-04): продажа — монеты фонтаном из лотка, покупка ускорения —
/// монеты втягиваются в щель и вверх идут искры цвета буста.
#[allow(clippy::too_many_arguments)]
fn fx(
    mut commands: Commands,
    m: Res<Market>,
    books: Res<crate::books::Books>,
    machines: Query<&GlobalTransform>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut assets: Local<crate::irradiator::MoteAssets>,
    mut last: Local<String>,
    mut seed: Local<u32>,
) {
    use crate::irradiator::Mote;
    if *last == m.line {
        return;
    }
    *last = m.line.clone();
    let Some(gt) = books.shop.and_then(|e| machines.get(e).ok()) else { return };
    let a = gt.affine();
    let fwd = a.transform_vector3(Vec3::Z).normalize_or_zero();
    let tray = a.transform_point3(crate::cabinet::tray());
    let slot = a.transform_point3(crate::cabinet::slot());
    let mut rnd = || {
        *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (*seed >> 8) as f32 / (1u32 << 24) as f32
    };
    if m.line.starts_with("ПРОДАНО") {
        for _ in 0..26 {
            let dir = (fwd + Vec3::new(rnd() - 0.5, 0.6 + rnd(), rnd() - 0.5)).normalize_or(fwd);
            let gold = if rnd() < 0.3 { [1.0, 0.95, 0.6] } else { [1.0, 0.78, 0.25] };
            assets.spawn(&mut commands, &mut meshes, &mut mats, tray + fwd * 0.05, gold, Mote { vel: dir * (1.5 + rnd() * 1.5), age: 0.0, life: 0.8 + rnd() * 0.4, size: 0.035, pull: None, rise: -2.5 });
        }
    } else if m.line.starts_with("КУПЛЕНО") {
        let tint = if m.line.contains(Boost::Speed.name()) {
            [0.4, 0.8, 1.0]
        } else if m.line.contains(Boost::Luck.name()) {
            [0.4, 1.0, 0.5]
        } else {
            [1.0, 0.85, 0.3]
        };
        for _ in 0..10 {
            let from = slot + fwd * (0.4 + rnd() * 0.3) + Vec3::new(rnd() - 0.5, rnd() - 0.5, rnd() - 0.5) * 0.3;
            assets.spawn(&mut commands, &mut meshes, &mut mats, from, [1.0, 0.8, 0.3], Mote { vel: Vec3::ZERO, age: 0.0, life: 0.5, size: 0.03, pull: Some(slot), rise: 0.0 });
        }
        let top = a.transform_point3(Vec3::new(0.0, crate::cabinet::HEIGHT + 0.2, 0.0));
        for _ in 0..24 {
            let off = Vec3::new(rnd() - 0.5, 0.0, rnd() - 0.5) * 0.5;
            assets.spawn(&mut commands, &mut meshes, &mut mats, top + off, tint, Mote { vel: off + Vec3::Y * (0.5 + rnd()), age: 0.0, life: 0.9 + rnd() * 0.5, size: 0.03, pull: None, rise: 1.2 });
        }
    }
}

/// Часы рынка идут, проданное рассасывается, бусты тают и раздаются атомикам.
fn tick(time: Res<Time>, mut m: ResMut<Market>) {
    let dt = time.delta_secs().min(0.25);
    m.clock += dt;
    for n in m.sold.values_mut() {
        *n = (*n - dt / SOLD_FADE).max(0.0);
    }
    m.sold.retain(|_, n| *n > 0.0);
    for t in &mut m.boosts {
        *t = (*t - dt).max(0.0);
    }
    let on = |b: Boost| m.boosts[b as usize] > 0.0;
    SPEED.store((if on(Boost::Speed) { SPEED_K } else { 1.0 }).to_bits(), Ordering::Relaxed);
    LUCK.store((if on(Boost::Luck) { LUCK_K } else { 0.0 }).to_bits(), Ordering::Relaxed);
    HASTE.store((if on(Boost::Haste) { HASTE_K } else { 1.0 }).to_bits(), Ordering::Relaxed);
}

/// Забрать из инвентаря `n` штук предмета (сколько было). Возвращает, сколько забрано.
fn take(inv: &mut Inventory, item: Item, mut n: u32) -> u32 {
    let mut got = 0;
    for s in inv.slots.iter_mut().rev() {
        if n == 0 {
            break;
        }
        if let Some(st) = s
            && st.item == item
        {
            let k = st.count.min(n);
            st.count -= k;
            n -= k;
            got += k;
            if st.count == 0 {
                *s = None;
            }
        }
    }
    got
}

/// Руды в инвентаре: минерал и сколько, по порядку `Mineral::ALL`.
fn ores(inv: &Inventory) -> Vec<(Mineral, u32)> {
    let mut v: Vec<(Mineral, u32)> = Vec::new();
    for s in inv.slots.iter().flatten() {
        if let Item::Ore(m) = s.item {
            match v.iter_mut().find(|(x, _)| *x == m) {
                Some(e) => e.1 += s.count,
                None => v.push((m, s.count)),
            }
        }
    }
    v.sort_by_key(|(m, _)| index(*m));
    v
}

fn sell(m: &mut Market, inv: &mut Inventory, min: Mineral, n: u32) -> u32 {
    let mut earned = 0;
    let mut sold = 0;
    for _ in 0..n {
        if take(inv, Item::Ore(min), 1) == 0 {
            break;
        }
        earned += m.price(min);
        m.money = m.money.saturating_add(m.price(min));
        *m.sold.entry(min).or_insert(0.0) += 1.0;
        sold += 1;
    }
    m.line = if sold > 0 { format!("ПРОДАНО: {} x{sold} → +${earned}", min.name()) } else { "НЕЧЕГО ПРОДАВАТЬ".into() };
    earned
}

fn buy(m: &mut Market, b: Boost) {
    if m.money < b.cost() {
        m.line = format!("НЕ ХВАТАЕТ ДЕНЕГ: НУЖНО ${}", b.cost());
        return;
    }
    if !m.buy(b) {
        m.line = format!("{}: УЖЕ МАКСИМУМ {} МИН", b.name(), (BOOST_MAX / 60.0) as u32);
        return;
    }
    m.money -= b.cost();
    m.line = format!("КУПЛЕНО: {} +{} МИН", b.name(), (BOOST_SECS / 60.0) as u32);
}

#[allow(clippy::too_many_arguments)]
fn commands_in(
    mut cmds: MessageReader<ChatCommand>,
    mut books: ResMut<Books>,
    mut ui: ResMut<InventoryUi>,
    mut inv: ResMut<Inventory>,
    mut market: ResMut<Market>,
    shops: Query<(Entity, &GlobalTransform, &crate::craft::Placed)>,
    player: Query<&Transform, With<crate::player::Player>>,
    mut spawn: MessageWriter<crate::craft::SpawnPlaced>,
) {
    for ChatCommand(c) in cmds.read() {
        let Some(arg) = c.strip_prefix("shop") else {
            continue;
        };
        let words: Vec<&str> = arg.split_whitespace().collect();
        let me = player.single().copied().unwrap_or_default();
        match words.as_slice() {
            ["place", rest @ ..] => {
                let mut f = me.forward().as_vec3();
                f.y = 0.0;
                let mut at = me.translation + f.normalize_or_zero() * 2.5;
                if let [x, z, deg @ ..] = rest
                    && let (Ok(x), Ok(z)) = (x.parse::<f32>(), z.parse::<f32>())
                {
                    at = Vec3::new(x, 100.0, z);
                    let a = deg.first().and_then(|d| d.parse::<f32>().ok()).unwrap_or(0.0).to_radians();
                    f = -Vec3::new(a.sin(), 0.0, a.cos());
                }
                let ground = crate::camp::mine::ground(at + Vec3::Y);
                spawn.write(crate::craft::SpawnPlaced { item: Item::TradingMachine, at: Vec3::new(at.x, ground - 0.06, at.z), yaw: (-f.x).atan2(-f.z), store: None });
            }
            ["money" | "coins", n] => {
                market.money = market.money.saturating_add(n.parse().unwrap_or(0));
            }
            ["boost", id] => {
                if let Some(b) = Boost::from_id(id) {
                    market.buy(b);
                }
            }
            ["clear"] => market.boosts = [0.0; 3],
            // Перемотать рынок на n рыночных дней (проверка плавающих цен).
            ["day", n] => market.clock += n.parse::<f32>().unwrap_or(1.0) * EPOCH,
            _ => {
                let nearest = shops
                    .iter()
                    .filter(|(_, _, p)| p.item == Item::TradingMachine)
                    .min_by(|a, b| a.1.translation().distance(me.translation).total_cmp(&b.1.translation().distance(me.translation)));
                if let Some((e, _, _)) = nearest {
                    books.page = None;
                    books.close_overlay();
                    books.shop = Some(e);
                    crate::inventory::set_open(&mut ui, &mut inv, true);
                }
            }
        }
    }
}

// ---------- терминал ----------

const GREEN: Color = Color::srgb(41.0 / 255.0, 204.0 / 255.0, 82.0 / 255.0);
const BRIGHT: Color = Color::srgb(0.2, 1.0, 0.4);
const DIM: Color = Color::srgb(0.10, 0.45, 0.20);
const BLACK: Color = Color::srgb(5.0 / 255.0, 8.0 / 255.0, 5.0 / 255.0);
const BEIGE: Color = Color::srgb_u8(0xd9, 0xcb, 0xa3);
const BEIGE_DARK: Color = Color::srgb_u8(0x8f, 0x7f, 0x5a);
const INK: Color = Color::srgb_u8(0x3b, 0x31, 0x22);
const GOLD: Color = Color::srgb(1.0, 0.82, 0.30);
const RED: Color = Color::srgb(1.0, 0.40, 0.30);
/// Строк продажи на листе.
const PER_PAGE: usize = 8;

#[derive(Component)]
#[require(crate::ui_flicker::Terminal)]
struct ShopRoot;
#[derive(Component)]
#[require(crate::cursor::Clickable)]
struct ShopClose;
#[derive(Component, Clone, Copy, PartialEq)]
#[require(crate::cursor::Clickable)]
enum ShopButton {
    Sell(Mineral, bool),
    SellAll,
    Buy(Boost),
    Page(i32),
}
#[derive(Component)]
struct SellList;
#[derive(Component)]
struct BoostList;
#[derive(Component)]
struct CoinsText;
#[derive(Component)]
struct LineText;
#[derive(Component)]
struct NewsText;

fn text(fonts: &crate::style::Fonts, s: &str, size: f32, color: Color) -> impl Bundle {
    (Text::new(s), fonts.text(size), TextColor(color))
}

fn button(p: &mut ChildSpawnerCommands, fonts: &crate::style::Fonts, b: ShopButton, label: &str) {
    p.spawn((
        b,
        RelativeCursorPosition::default(),
        Node { padding: UiRect::axes(Val::Px(10.0), Val::Px(3.0)), border: UiRect::all(Val::Px(1.0)), ..default() },
        BorderColor::all(GREEN),
        BackgroundColor(Color::NONE),
    ))
    .with_children(|c| {
        c.spawn(text(fonts, label, 14.0, GREEN));
    });
}

fn spawn_ui(mut commands: Commands, root: Query<Entity, With<PanelRoot>>, done: Query<(), With<ShopRoot>>, fonts: Res<crate::style::Fonts>) {
    let (Ok(root), true) = (root.single(), done.is_empty()) else {
        return;
    };
    commands.entity(root).with_children(|r| {
        r.spawn((
            ShopRoot,
            Node {
                width: Val::Px(920.0),
                height: Val::Px(540.0),
                padding: UiRect::all(Val::Px(14.0)),
                border: UiRect::all(Val::Px(6.0)),
                flex_direction: FlexDirection::Column,
                display: Display::None,
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(BEIGE),
            BorderColor::all(BEIGE_DARK),
        ))
        .with_children(|b| {
            b.spawn(Node { justify_content: JustifyContent::SpaceBetween, align_items: AlignItems::Center, margin: UiRect::bottom(Val::Px(10.0)), ..default() })
                .with_children(|h| {
                    h.spawn(Node { align_items: AlignItems::Center, column_gap: Val::Px(10.0), ..default() }).with_children(|l| {
                        l.spawn((Node { width: Val::Px(10.0), height: Val::Px(10.0), ..default() }, BackgroundColor(GOLD)));
                        l.spawn(text(&fonts, "VELORA  TRADE-O-MAT TM-86", 18.0, INK));
                    });
                    h.spawn((
                        ShopClose,
                        RelativeCursorPosition::default(),
                        Node { padding: UiRect::axes(Val::Px(16.0), Val::Px(5.0)), border: UiRect::all(Val::Px(2.0)), ..default() },
                        BackgroundColor(BEIGE_DARK),
                        BorderColor::all(INK),
                    ))
                    .with_children(|c| {
                        c.spawn(text(&fonts, "Назад", 16.0, Color::WHITE));
                    });
                });
            b.spawn((
                Node {
                    flex_grow: 1.0,
                    column_gap: Val::Px(16.0),
                    padding: UiRect::all(Val::Px(12.0)),
                    border: UiRect::all(Val::Px(3.0)),
                    overflow: Overflow::clip(),
                    ..default()
                },
                BackgroundColor(BLACK), crate::term_fx::CrtScreen::default(),
                BorderColor::all(Color::srgb_u8(0x3a, 0x35, 0x28)),
            ))
            .with_children(|s| {
                // Слева — продажа руд.
                s.spawn((
                    Node {
                        width: Val::Px(500.0),
                        flex_shrink: 0.0,
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(8.0),
                        padding: UiRect::right(Val::Px(14.0)),
                        border: UiRect::right(Val::Px(1.0)),
                        ..default()
                    },
                    BorderColor::all(DIM),
                ))
                .with_children(|l| {
                    l.spawn(Node { column_gap: Val::Px(8.0), align_items: AlignItems::Center, ..default() }).with_children(|t| {
                        t.spawn(text(&fonts, "> ПРОДАЖА РУД", 18.0, BRIGHT));
                        button(t, &fonts, ShopButton::Page(-1), "<");
                        button(t, &fonts, ShopButton::Page(1), ">");
                        button(t, &fonts, ShopButton::SellAll, "ПРОДАТЬ ВСЁ");
                    });
                    l.spawn((NewsText, text(&fonts, "", 13.0, DIM)));
                    l.spawn((SellList, Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(5.0), ..default() }));
                });
                // Справа — монеты и бусты.
                s.spawn(Node { flex_grow: 1.0, flex_direction: FlexDirection::Column, row_gap: Val::Px(10.0), ..default() }).with_children(|r| {
                    r.spawn((CoinsText, text(&fonts, "", 18.0, GOLD)));
                    r.spawn(text(&fonts, "> УСИЛЕНИЯ", 18.0, BRIGHT));
                    r.spawn(text(&fonts, &format!("Каждое на {} мин, можно копить до {} мин.", (BOOST_SECS / 60.0) as u32, (BOOST_MAX / 60.0) as u32), 13.0, DIM));
                    r.spawn((BoostList, Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(10.0), ..default() }));
                    r.spawn((LineText, text(&fonts, "", 15.0, GREEN)));
                });
            });
        });
    });
}

#[allow(clippy::too_many_arguments)]
fn window_input(
    mouse: Res<ButtonInput<MouseButton>>,
    mut books: ResMut<Books>,
    mut market: ResMut<Market>,
    mut inv: ResMut<Inventory>,
    shops: Query<(), With<crate::craft::Placed>>,
    buttons: Query<(&ShopButton, &RelativeCursorPosition)>,
    close: Query<&RelativeCursorPosition, With<ShopClose>>,
) {
    let Some(e) = books.shop else {
        return;
    };
    if shops.get(e).is_err() {
        books.shop = None;
        return;
    }
    if !mouse.just_pressed(MouseButton::Left) {
        return;
    }
    if close.iter().any(|c| c.cursor_over()) {
        books.shop = None;
        return;
    }
    let Some((b, _)) = buttons.iter().find(|(_, c)| c.cursor_over()) else {
        return;
    };
    match *b {
        ShopButton::Sell(m, all) => {
            let n = if all { u32::MAX } else { 1 };
            sell(&mut market, &mut inv, m, n);
        }
        ShopButton::SellAll => {
            let mut total = 0;
            let mut kinds = 0;
            for (m, n) in ores(&inv) {
                total += sell(&mut market, &mut inv, m, n);
                kinds += 1;
            }
            market.line = if kinds > 0 { format!("ПРОДАНО ВСЁ ({kinds} ВИД.) → +${total}") } else { "НЕЧЕГО ПРОДАВАТЬ".into() };
        }
        ShopButton::Buy(boost) => buy(&mut market, boost),
        ShopButton::Page(d) => market.page = (market.page as i32 + d).max(0) as usize,
    }
}

fn clock_str(t: f32) -> String {
    let s = t.ceil() as u32;
    format!("{}:{:02}", s / 60, s % 60)
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn draw_window(
    mut commands: Commands,
    books: Res<Books>,
    ui: Res<InventoryUi>,
    mut market: ResMut<Market>,
    inv: Res<Inventory>,
    icons: Option<Res<ItemIcons>>,
    fonts: Res<crate::style::Fonts>,
    mut root: Query<&mut Node, With<ShopRoot>>,
    mut texts: Query<(&mut Text, Has<CoinsText>, Has<LineText>), Or<(With<CoinsText>, With<LineText>, With<NewsText>)>>,
    lists: Query<(Entity, Has<SellList>), Or<(With<SellList>, With<BoostList>)>>,
    mut last: Local<Option<(Vec<(Mineral, u32, u32)>, usize, [u32; 3], u32)>>,
) {
    if ui.closing() {
        return;
    }
    let on = books.shop.is_some() && ui.open;
    for mut n in &mut root {
        let want = if on { Display::Flex } else { Display::None };
        if n.display != want {
            n.display = want;
        }
    }
    if !on {
        *last = None;
        return;
    }
    let have = ores(&inv);
    let pages = have.len().div_ceil(PER_PAGE).max(1);
    if market.page >= pages {
        market.page = pages - 1;
    }
    let money = market.money;
    let day = market.epoch();
    let hot = demand(day);
    for (mut t, is_coins, is_line) in &mut texts {
        let want = if is_coins {
            format!("СЧЁТ: ${money}")
        } else if is_line {
            market.line.clone()
        } else {
            format!("РЫНОК, ДЕНЬ {}. СПРОС: {} (x1.8). Цены меняются каждые {} с.", day + 1, hot.name(), EPOCH as u32)
        };
        if t.0 != want {
            t.0 = want;
        }
    }
    let rows: Vec<(Mineral, u32, u32)> = have.iter().map(|(m, n)| (*m, *n, market.price(*m))).collect();
    let boosts = market.boosts.map(|t| t.ceil() as u32);
    let sig = (rows.clone(), market.page, boosts, money);
    if last.as_ref() == Some(&sig) {
        return;
    }
    *last = Some(sig);
    for (list, is_sell) in &lists {
        commands.entity(list).despawn_children();
        if is_sell {
            let page = market.page;
            let clock = market.clock;
            commands.entity(list).with_children(|l| {
                if rows.is_empty() {
                    l.spawn(text(&fonts, "В инвентаре нет руд. Добудь кристаллы и возвращайся.", 14.0, DIM));
                    return;
                }
                for (m, n, p) in rows.iter().skip(page * PER_PAGE).take(PER_PAGE) {
                    let before = price(*m, clock - 30.0, market.sold.get(m).copied().unwrap_or(0.0));
                    let (arrow, col) = match p.cmp(&before) {
                        std::cmp::Ordering::Greater => ("▲", BRIGHT),
                        std::cmp::Ordering::Less => ("▼", RED),
                        std::cmp::Ordering::Equal => ("=", DIM),
                    };
                    l.spawn((
                        Node { align_items: AlignItems::Center, column_gap: Val::Px(8.0), padding: UiRect::axes(Val::Px(4.0), Val::Px(2.0)), border: UiRect::all(Val::Px(1.0)), ..default() },
                        BorderColor::all(if *m == hot { GOLD } else { DIM }),
                    ))
                    .with_children(|row| {
                        let st = Stack::new(Item::Ore(*m), 1);
                        let mut img = ImageNode::default();
                        if let Some(icons) = icons.as_ref() {
                            img.image = icons.of(&st).clone();
                        }
                        row.spawn((Node { width: Val::Px(30.0), height: Val::Px(30.0), ..default() }, img));
                        row.spawn((Node { width: Val::Px(170.0), ..default() }, children![text(&fonts, &format!("{} x{n}", m.name()), 14.0, GREEN)]));
                        row.spawn((Node { width: Val::Px(70.0), ..default() }, children![text(&fonts, &format!("{p} мон."), 14.0, GOLD)]));
                        row.spawn((Node { width: Val::Px(18.0), ..default() }, children![text(&fonts, arrow, 14.0, col)]));
                        button(row, &fonts, ShopButton::Sell(*m, false), "1");
                        button(row, &fonts, ShopButton::Sell(*m, true), "ВСЕ");
                    });
                }
                if pages > 1 {
                    l.spawn(text(&fonts, &format!("Лист {} из {pages}", page + 1), 13.0, DIM));
                }
            });
        } else {
            commands.entity(list).with_children(|l| {
                for b in Boost::ALL {
                    let left = market.boosts[b as usize];
                    l.spawn((
                        Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(3.0), padding: UiRect::all(Val::Px(6.0)), border: UiRect::all(Val::Px(1.0)), ..default() },
                        BorderColor::all(if left > 0.0 { BRIGHT } else { DIM }),
                    ))
                    .with_children(|c| {
                        c.spawn(Node { column_gap: Val::Px(10.0), align_items: AlignItems::Center, ..default() }).with_children(|h| {
                            h.spawn(text(&fonts, b.name(), 16.0, BRIGHT));
                            button(h, &fonts, ShopButton::Buy(b), &format!("КУПИТЬ ${}", b.cost()));
                        });
                        c.spawn(text(&fonts, b.about(), 13.0, GREEN));
                        if left > 0.0 {
                            c.spawn(text(&fonts, &format!("ДЕЙСТВУЕТ ЕЩЁ {}", clock_str(left)), 13.0, GOLD));
                        }
                    });
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prices_float_but_stay_in_range() {
        for m in Mineral::ALL {
            let b = base(m);
            let mut seen = std::collections::HashSet::new();
            for e in 0..40 {
                let p = price(m, e as f32 * EPOCH, 0.0);
                assert!(p >= 1);
                assert!(p as f32 <= (b * 1.5 * 1.8).round().max(1.0) + 0.5, "{m:?} {p}");
                seen.insert(p);
            }
            if b > 5.0 {
                assert!(seen.len() > 3, "цена {m:?} не плавает");
            }
        }
    }

    #[test]
    fn price_changes_smoothly() {
        let m = Mineral::Gold;
        let mut prev = price(m, 0.0, 0.0) as i32;
        for i in 1..600 {
            let p = price(m, i as f32 * 0.5, 0.0) as i32;
            assert!((p - prev).abs() <= 2, "скачок {prev} → {p}");
            prev = p;
        }
    }

    #[test]
    fn selling_lowers_price() {
        let m = Mineral::Pyrite;
        assert!(price(m, 10.0, 20.0) < price(m, 10.0, 0.0));
    }

    #[test]
    fn demand_is_pricier() {
        for e in 0..20 {
            let m = demand(e);
            assert!(trend(m, e) >= 0.6 * 1.8);
        }
    }

    #[test]
    fn boosts_stack_to_max() {
        let mut m = Market::default();
        for _ in 0..5 {
            assert!(m.buy(Boost::Luck));
        }
        assert!(!m.buy(Boost::Luck));
        assert_eq!(m.boosts[Boost::Luck as usize], BOOST_MAX);
    }

    #[test]
    fn sell_and_buy_move_items() {
        let mut inv = Inventory::empty();
        inv.add(Item::Ore(Mineral::Pyrite), 3);
        let mut m = Market::default();
        let got = sell(&mut m, &mut inv, Mineral::Pyrite, u32::MAX);
        assert!(got >= 3);
        assert!(ores(&inv).is_empty());
        assert_eq!(m.money, got);
        m.money = 1000;
        buy(&mut m, Boost::Haste);
        assert_eq!(m.money, 1000 - Boost::Haste.cost());
        assert!(m.boosts[Boost::Haste as usize] > 0.0);
        m.money = 0;
        buy(&mut m, Boost::Speed);
        assert_eq!(m.boosts[Boost::Speed as usize], 0.0);
    }

    #[test]
    fn save_round_trip() {
        let mut m = Market { clock: 321.5, ..default() };
        m.boosts[Boost::Speed as usize] = 100.0;
        m.sold.insert(Mineral::Ruby, 4.0);
        let mut w = World::new();
        w.insert_resource(m);
        let lines = save_lines(&w);
        let back = parse(&lines);
        assert!((back.clock - 321.5).abs() < 0.2);
        assert!((back.boosts[0] - 100.0).abs() < 0.2);
        assert!((back.sold[&Mineral::Ruby] - 4.0).abs() < 0.05);
    }
}
