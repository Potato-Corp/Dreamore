//! Правила мира (режим, сложность, читы, тип): выбираются при создании, хранятся в `Meta`
//! (строка `rules` сохранения). Здесь же всё, что от них зависит и не живёт в других модулях:
//! хардкор (питьё и бутылочка), креатив (полёт) и присед на Ctrl со спрятанным интерфейсом.
//!
//! `/gamerule` (`GAMERULES`): читы и сложность из `Rules` плюс `GameRules` (урон по своим, ход суток),
//! хранится в `Meta::game` (строки `gamerule <имя> <значение>`). В сети меняет только хост (`net::ops`),
//! рассылает всем `Msg::GameRules`.

use crate::chat::chat_closed;
use crate::drops::{Aiming, Interact};
use crate::hud::Vitals;
use crate::inventory::{Gain, Inventory, InventoryUi, Item, Notice, inventory_closed};
use crate::menu::Screen;
use crate::player::{MouseCaptured, Player, PlayerCamera};
use crate::save::Slot;
use crate::water::WATER_Y;
use bevy::prelude::*;
use bevy::ui::IsDefaultUiCamera;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Mode {
    #[default]
    Survival,
    Creative,
    Hardcore,
    /// Летающая камера (player_0): сквозь всё, ничего не трогает. Только командой /gamemode.
    Spectator,
}

impl Mode {
    /// Что выбирают при создании мира.
    pub const ALL: [Mode; 3] = [Mode::Survival, Mode::Creative, Mode::Hardcore];

    pub fn name(self) -> &'static str {
        match self {
            Mode::Survival => "Выживание",
            Mode::Creative => "Креатив",
            Mode::Hardcore => "Хардкор",
            Mode::Spectator => "Наблюдатель",
        }
    }
}

/// Правила одного мира.
#[derive(Resource, Clone, Copy, PartialEq, Eq, Debug)]
pub struct Rules {
    pub mode: Mode,
    /// 0 легко, 1 средне, 2 сложно.
    pub difficulty: u8,
    pub cheats: bool,
    /// 0 обычный (все биомы), 1 островной. Остальные биомы ещё не построены.
    pub kind: u8,
    pub bonus: bool,
}

/// Правила `/gamerule`, которых нет в `Rules`.
#[derive(Resource, Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub struct GameRules {
    /// Игроки ранят друг друга ударами.
    pub friendly_fire: bool,
    /// Солнце движется (выкл. — время суток стоит, а жизнь мира идёт).
    pub daylight: bool,
    /// Сообщения о смерти в сети (`net::deaths`): стиль или выключены.
    #[serde(default)]
    pub deaths: DeathStyle,
}

/// Стиль сообщений о смерти (`/gamerule deathMessages`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum DeathStyle {
    Off,
    /// Редкие тревожные строки в духе снов Dreamore.
    Serious,
    #[default]
    Normal,
    /// Обычные, но иногда с шуткой.
    Funny,
}

impl DeathStyle {
    pub const ALL: [DeathStyle; 4] = [DeathStyle::Off, DeathStyle::Serious, DeathStyle::Normal, DeathStyle::Funny];
    pub const WORDS: [&'static str; 4] = ["off", "serious", "normal", "funny"];

    pub fn word(self) -> &'static str {
        Self::WORDS[self as usize]
    }

    /// Слово или номер 0–3, без учёта регистра.
    pub fn from_word(w: &str) -> Option<Self> {
        let w = w.to_lowercase();
        Self::WORDS.iter().position(|x| *x == w).or_else(|| w.parse::<usize>().ok().filter(|n| *n < 4)).map(|i| Self::ALL[i])
    }
}

impl Default for GameRules {
    fn default() -> Self {
        GameRules { friendly_fire: true, daylight: true, deaths: DeathStyle::Normal }
    }
}

/// Все правила `/gamerule`: имя и что значит.
pub const GAMERULES: &[(&str, &str)] = &[
    ("allowCheats", "команды с читами (true/false)"),
    ("deathMessages", "сообщения о смерти: off, serious, normal, funny"),
    ("difficulty", "сложность: easy, normal, hard"),
    ("doDaylightCycle", "солнце движется (true/false)"),
    ("friendlyFire", "игроки ранят друг друга (true/false)"),
];

const DIFFICULTY: [&str; 3] = ["easy", "normal", "hard"];

/// Да или нет: true/false, 1/0, t/f, y/n (и yes/no, on/off), без учёта регистра.
pub fn parse_bool(v: &str) -> Option<bool> {
    match v.to_lowercase().as_str() {
        "true" | "1" | "t" | "y" | "yes" | "on" => Some(true),
        "false" | "0" | "f" | "n" | "no" | "off" => Some(false),
        _ => None,
    }
}

/// Имя правила как в списке (без учёта регистра).
pub fn rule_name(name: &str) -> Option<&'static str> {
    GAMERULES.iter().find(|r| r.0.eq_ignore_ascii_case(name)).map(|r| r.0)
}

/// Значение правила словами.
pub fn rule_value(name: &str, rules: &Rules, game: &GameRules) -> Option<String> {
    Some(match rule_name(name)? {
        "allowCheats" => rules.cheats.to_string(),
        "difficulty" => DIFFICULTY[rules.difficulty.min(2) as usize].to_string(),
        "doDaylightCycle" => game.daylight.to_string(),
        "deathMessages" => game.deaths.word().to_string(),
        _ => game.friendly_fire.to_string(),
    })
}

/// Поставить правило. Ответ — новое значение словами, ошибка — что не так.
pub fn set_rule(name: &str, value: &str, rules: &mut Rules, game: &mut GameRules) -> Result<String, String> {
    let Some(name) = rule_name(name) else {
        return Err(format!("Нет правила {name}. Есть: {}", GAMERULES.iter().map(|r| r.0).collect::<Vec<_>>().join(", ")));
    };
    let flag = || parse_bool(value).ok_or_else(|| format!("{name}: нужно true или false (1/0, t/f, y/n), а не {value}"));
    match name {
        "allowCheats" => rules.cheats = flag()?,
        "difficulty" => {
            let low = value.to_lowercase();
            let d = DIFFICULTY.iter().position(|d| *d == low).or_else(|| low.parse::<usize>().ok().filter(|d| *d < 3));
            rules.difficulty = d.ok_or_else(|| format!("difficulty: easy, normal или hard (0, 1, 2), а не {value}"))? as u8;
        }
        "doDaylightCycle" => game.daylight = flag()?,
        "deathMessages" => game.deaths = DeathStyle::from_word(value).ok_or_else(|| format!("deathMessages: off, serious, normal или funny, а не {value}"))?,
        _ => game.friendly_fire = flag()?,
    }
    Ok(rule_value(name, rules, game).unwrap_or_default())
}

/// Подсказки значений правила.
pub fn rule_values(name: &str) -> &'static [&'static str] {
    match rule_name(name) {
        Some("difficulty") => &DIFFICULTY,
        Some("deathMessages") => &DeathStyle::WORDS,
        Some(_) => &["true", "false"],
        None => &[],
    }
}

impl Default for Rules {
    /// Старые сохранения: прежние правила.
    fn default() -> Self {
        Rules { mode: Mode::Survival, difficulty: 1, cheats: true, kind: 0, bonus: true }
    }
}

impl Rules {
    pub fn to_text(self) -> String {
        format!("{} {} {} {} {}", self.mode as u8, self.difficulty, self.cheats as u8, self.kind, self.bonus as u8)
    }

    pub fn from_text(t: &str) -> Self {
        let n: Vec<u8> = t.split_whitespace().filter_map(|v| v.parse().ok()).collect();
        let [mode, difficulty, cheats, kind, bonus] = n[..] else {
            return Self::default();
        };
        Rules { mode: if mode == 3 { Mode::Spectator } else { Mode::ALL[mode.min(2) as usize] }, difficulty: difficulty.min(2), cheats: cheats != 0, kind: kind.min(1), bonus: bonus != 0 }
    }

    /// Ничто не ранит и не тратится (креатив и наблюдатель).
    pub fn creative(&self) -> bool {
        matches!(self.mode, Mode::Creative | Mode::Spectator)
    }

    pub fn spectator(&self) -> bool {
        self.mode == Mode::Spectator
    }

    pub fn hardcore(&self) -> bool {
        self.mode == Mode::Hardcore
    }

    /// Во сколько раз сильнее урон и быстрее голод с жаждой.
    pub fn harm(&self) -> f32 {
        [0.6, 1.0, 1.5][self.difficulty.min(2) as usize]
    }
}

/// Игрок присел (Ctrl): 0..1, глаза ниже, интерфейс спрятан.
#[derive(Resource, Default)]
pub struct Crouch {
    pub on: bool,
    pub k: f32,
}

/// На сколько опускаются глаза, м.
pub const CROUCH_DROP: f32 = 0.65;

/// Полёт в креативе (двойной пробел).
#[derive(Resource, Default)]
pub struct Fly(pub bool);

/// Правила открытого мира — из его описания.
fn sync(slot: Res<Slot>, (mut rules, mut game_rules): (ResMut<Rules>, ResMut<GameRules>), mut fly: ResMut<Fly>, mut cycle: ResMut<crate::sky::DayCycle>, mut world: Local<Option<String>>) {
    if !slot.is_changed() {
        return;
    }
    let id = slot.0.as_ref().map(|m| m.id.clone());
    if *world != id {
        *world = id;
        cycle.reset_flow();
    }
    // Без мира (снимки) правила не трогаем: их могла сменить команда.
    if slot.0.is_none() && crate::shot::active() {
        return;
    }
    let want = slot.0.as_ref().map(|m| m.rules).unwrap_or_default();
    if *rules != want {
        // Читы и сложность (/gamerule) не сбрасывают полёт: режим тот же.
        if rules.mode != want.mode {
            fly.0 = false;
        }
        *rules = want;
    }
    let game = slot.0.as_ref().map(|m| m.game).unwrap_or_default();
    game_rules.set_if_neq(game);
    cycle.halt = !game.daylight;
}

#[allow(clippy::too_many_arguments)]
fn crouch(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    screen: Res<Screen>,
    chat: Res<crate::chat::ChatState>,
    ui: Res<InventoryUi>,
    map: Res<crate::map::MapUi>,
    death: Res<crate::death_system::DeathState>,
    fly: Res<Fly>,
    player: Query<&Player>,
    mut state: ResMut<Crouch>,
    mut cams: Query<&mut Camera, With<IsDefaultUiCamera>>,
) {
    let free = *screen == Screen::Playing && !chat.open && !ui.open && !ui.typing && !map.busy() && death.alive() && !fly.0;
    let swims = player.single().is_ok_and(|p| p.swimming);
    // В воде Ctrl — вниз, там не приседают.
    let on = free && !swims && keys.pressed(KeyCode::ControlLeft);
    if state.on != on {
        state.on = on;
        for mut c in &mut cams {
            c.is_active = !on;
        }
    }
    let to = if on { 1.0 } else { 0.0 };
    state.k += (to - state.k) * (1.0 - (-12.0 * time.delta_secs()).exp());
}

pub fn not_spectator(rules: Res<Rules>) -> bool {
    !rules.spectator()
}

/// Наблюдатель ничего не трогает: кнопки действий до игры не доходят.
fn ghost_input(
    rules: Res<Rules>,
    screen: Res<Screen>,
    captured: Res<MouseCaptured>,
    ui: Res<InventoryUi>,
    settings: Res<crate::save::Settings>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
) {
    use KeyCode::*;
    if !rules.spectator() || *screen != Screen::Playing || !captured.0 || ui.open {
        return;
    }
    mouse.reset_all();
    let digits = [Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9];
    let acts = [KeyE, KeyQ, KeyF, KeyG, KeyH, KeyR, KeyY, KeyC, Tab, settings.key_swap, settings.key_offuse];
    for k in digits.into_iter().chain(acts) {
        keys.reset(k);
    }
}

/// Наблюдателю не видны руки и подсказки.
fn ghost_view(rules: Res<Rules>, mut interact: ResMut<Interact>, mut cams: Query<&mut Camera, With<crate::viewmodel::ViewmodelCamera>>) {
    let on = !rules.spectator() && !crate::station_view::active();
    for mut c in &mut cams {
        if c.is_active != on {
            c.is_active = on;
        }
    }
    if !on {
        interact.clear();
    }
}

/// Двойной пробел в креативе — взлететь или приземлиться.
fn toggle_fly(time: Res<Time>, keys: Res<ButtonInput<KeyCode>>, rules: Res<Rules>, mut fly: ResMut<Fly>, mut last: Local<f32>) {
    if !rules.creative() {
        if fly.0 {
            fly.0 = false;
        }
        return;
    }
    if rules.spectator() {
        if !fly.0 {
            fly.0 = true;
        }
        return;
    }
    if keys.just_pressed(KeyCode::Space) {
        let now = time.elapsed_secs();
        if now - *last < 0.3 {
            fly.0 = !fly.0;
            *last = -1.0;
        } else {
            *last = now;
        }
    }
}

// ---------- питьё ----------

/// Сущность-цель подсказки «пить».
#[derive(Component)]
pub struct WaterSpot;

/// Глоток из водоёма утоляет столько.
const SIP: f32 = 22.0;
const REACH: f32 = 3.2;

/// Точка воды под взглядом: луч встретил поверхность моря раньше земли.
pub(crate) fn water_under(cam: &GlobalTransform) -> Option<(Vec3, f32)> {
    let (o, d) = (cam.translation(), cam.forward().as_vec3());
    if o.y < crate::camp::mine::MINE_TOP {
        return None;
    }
    if crate::water::depth_at(o) > 0.0 {
        return Some((o + d * 0.6, 0.6));
    }
    if d.y > -0.05 {
        return None;
    }
    let t = (WATER_Y - o.y) / d.y;
    let p = o + d * t;
    if t < REACH && crate::water::is_sea(p.x, p.z) && crate::world::terrain::surface_y(p.x, p.z) < WATER_Y {
        return Some((p, t));
    }
    brook_under(o, d)
}

/// Речка или пруд Янтарного Леса под взглядом: идём по лучу, пока не уткнулись в воду или землю.
fn brook_under(o: Vec3, d: Vec3) -> Option<(Vec3, f32)> {
    for i in 1..=24 {
        let t = i as f32 * REACH / 24.0;
        let p = o + d * t;
        let ground = crate::world::terrain::surface_y(p.x, p.z);
        if let Some(l) = crate::world::brooks::level_at(p.x, p.z).filter(|&l| p.y <= l && ground < l) {
            return Some((Vec3::new(p.x, l, p.z), t));
        }
        if p.y < ground {
            return None;
        }
    }
    None
}

fn setup(mut commands: Commands) {
    commands.spawn((WaterSpot, Transform::default(), Visibility::Hidden));
}

fn aim_water(
    rules: Res<Rules>,
    inv: Res<Inventory>,
    v: Res<Vitals>,
    cam: Query<&GlobalTransform, With<PlayerCamera>>,
    spot: Query<Entity, With<WaterSpot>>,
    mut interact: ResMut<Interact>,
) {
    let (Ok(cam), Ok(e)) = (cam.single(), spot.single()) else { return };
    let bottle = inv.held() == Some(Item::Bottle);
    let thirsty = rules.hardcore() && v.thirst < v.max_thirst - 1.0;
    if !bottle && !thirsty {
        return;
    }
    if let Some((_, t)) = water_under(cam) {
        // Под водой подсказка не мешает: там она только с бутылочкой.
        let under = crate::water::depth_at(cam.translation()) > 0.0;
        if bottle {
            interact.offer(e, t + 1.0, "[ПКМ] Набрать воды".into());
        } else if !under {
            interact.offer(e, t + 1.0, "[E] Попить".into());
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn drink(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    captured: Res<MouseCaptured>,
    interact: Res<Interact>,
    spot: Query<(), With<WaterSpot>>,
    cam: Query<&GlobalTransform, With<PlayerCamera>>,
    rules: Res<Rules>,
    mut inv: ResMut<Inventory>,
    mut v: ResMut<Vitals>,
    mut gain: MessageWriter<Gain>,
    mut ripples: ResMut<crate::water::WaterRipples>,
    (mut notice, honey): (ResMut<Notice>, Res<crate::critters::bees::Honey>),
) {
    if !captured.0 {
        return;
    }
    let Ok(cam) = cam.single() else { return };
    if mouse.just_pressed(MouseButton::Right) && inv.held() == Some(Item::Bottle) {
        // По улью — мёд (`critters::bees`).
        if honey.aim.is_some() {
            return;
        }
        match water_under(cam) {
            Some((at, _)) => {
                let k = inv.selected;
                inv.use_one(k);
                gain.write(Gain { item: Item::WaterBottle, count: 1, at, wear: 0, mods: None });
                ripples.add(at.xz(), 0.5);
            }
            None => notice.0 = Some("Наведи бутылочку на воду".into()),
        }
        return;
    }
    if keys.just_pressed(KeyCode::KeyE)
        && rules.hardcore()
        && interact.target.is_some_and(|t| spot.contains(t))
        && let Some((at, _)) = water_under(cam)
    {
        v.thirst = (v.thirst + SIP).min(v.max_thirst);
        ripples.add(at.xz(), 0.5);
    }
}

pub struct RulesPlugin;

impl Plugin for RulesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Rules>()
            .init_resource::<GameRules>()
            .init_resource::<Crouch>()
            .init_resource::<Fly>()
            .add_systems(Startup, setup)
            .add_systems(PreUpdate, ghost_input.after(bevy::input::InputSystems))
            .add_systems(Update, ghost_view.after(Aiming).before(crate::drops::prompt))
            .add_systems(
                Update,
                (
                    sync,
                    crouch,
                    toggle_fly.run_if(crate::menu::playing).run_if(chat_closed).run_if(inventory_closed),
                    aim_water.in_set(Aiming),
                    drink.run_if(crate::menu::playing).run_if(chat_closed).run_if(inventory_closed).after(Aiming),
                ),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_survive_a_round_trip() {
        let r = Rules { mode: Mode::Hardcore, difficulty: 2, cheats: false, kind: 1, bonus: false };
        assert_eq!(Rules::from_text(&r.to_text()), r);
        let r = Rules { mode: Mode::Spectator, ..r };
        assert_eq!(Rules::from_text(&r.to_text()), r);
        assert_eq!(Rules::from_text(""), Rules::default());
        assert_eq!(Rules::from_text("мусор"), Rules::default());
    }

    #[test]
    fn gamerules_parse_and_validate() {
        for (v, want) in [("true", true), ("F", false), ("1", true), ("0", false), ("t", true), ("n", false), ("Y", true)] {
            assert_eq!(parse_bool(v), Some(want), "{v}");
        }
        assert_eq!(parse_bool("maybe"), None);
        let (mut r, mut g) = (Rules::default(), GameRules::default());
        assert_eq!(set_rule("FRIENDLYFIRE", "f", &mut r, &mut g), Ok("false".into()));
        assert!(!g.friendly_fire);
        assert_eq!(set_rule("difficulty", "hard", &mut r, &mut g), Ok("hard".into()));
        assert_eq!(set_rule("difficulty", "0", &mut r, &mut g), Ok("easy".into()));
        assert_eq!(r.difficulty, 0);
        assert!(set_rule("difficulty", "9", &mut r, &mut g).is_err());
        assert!(set_rule("friendlyFire", "maybe", &mut r, &mut g).unwrap_err().contains("maybe"));
        assert!(set_rule("noSuch", "1", &mut r, &mut g).unwrap_err().contains("friendlyFire"));
        assert_eq!(set_rule("allowCheats", "n", &mut r, &mut g), Ok("false".into()));
        assert_eq!(rule_value("dodaylightcycle", &r, &g), Some("true".into()));
        assert_eq!(rule_values("difficulty"), ["easy", "normal", "hard"]);
    }
}
