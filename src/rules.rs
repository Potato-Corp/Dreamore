//! Правила мира (режим, сложность, читы, тип): выбираются при создании, хранятся в `Meta`
//! (строка `rules` сохранения). Здесь же всё, что от них зависит и не живёт в других модулях:
//! хардкор (питьё и бутылочка), креатив (полёт) и присед на Ctrl со спрятанным интерфейсом.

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
fn sync(slot: Res<Slot>, mut rules: ResMut<Rules>, mut fly: ResMut<Fly>, mut cycle: ResMut<crate::sky::DayCycle>, mut world: Local<Option<String>>) {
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
        *rules = want;
        fly.0 = false;
    }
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
struct WaterSpot;

/// Глоток из водоёма утоляет столько.
const SIP: f32 = 22.0;
const REACH: f32 = 3.2;

/// Точка воды под взглядом: луч встретил поверхность моря раньше земли.
fn water_under(cam: &GlobalTransform) -> Option<(Vec3, f32)> {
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
fn drink(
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
    mut notice: ResMut<Notice>,
) {
    if !captured.0 {
        return;
    }
    let Ok(cam) = cam.single() else { return };
    if mouse.just_pressed(MouseButton::Right) && inv.held() == Some(Item::Bottle) {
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
}
