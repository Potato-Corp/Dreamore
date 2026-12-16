//! Миникарта, карта мира и метки (референс: Xaero's Minimap и World Map).
//!
//! Устройство (Bevy 0.20.1):
//! - Мир — не кубы: поверхность это сетка высот 1 м (`world::terrain`, чанки 32x32, весь мир 512x512 в
//!   памяти), шахта — объём плотности 97x97 точек с тремя этажами (`camp::mine`). Поэтому «верхний блок»
//!   колонки — узел рельефа с его цветом (`node_color`, `dug_color`) и то, что над ним стоит (`Features`:
//!   пальмы, камни, кусты, постройки; беседка и вышка лифта по `camp::layout`).
//! - Слой `Layer::Mine(f)` — этаж `mine::level_of`, всё выше `MINE_TOP` — `Surface`. Ключ чанка включает слой,
//!   поэтому шахта поверхность не трогает.
//! - `MapData` (data.rs): чанки 32x32, пиксель на колонку, маска открытого, номер изменения `rev`.
//!   Цвет сразу в RGB565: сохранение возвращает его точно.
//!
//! Поток данных:
//! - `reveal`: раз в 0,25 с, если игрок сменил колонку или срез, неоткрытые колонки круга → `ColumnQueue`.
//! - Изменения: рельеф — `GroundChanged` и сверка узлов с зеркалом `dug`; шахта — `mine::take_edits`
//!   (правка объёма пишет туда свои границы); объекты — `Added/Removed` у `Solid` и `craft::Placed`.
//!   В очередь идут только открытые колонки и их соседи.
//! - `recompute`: очередь → `WorldSampler` → `MapData::write`, бюджет на кадр. Пусто — ничего не делает.
//! - Виды (minimap_ui, worldmap_ui): `View` по сетке пикселей; `compose_view` только если вид сменился
//!   или у видимого чанка новый `rev`. `MapStats` считает колонки и пиксели.
//!
//! Ввод: `gate` в PreUpdate внутри `InputSystems` ведёт свою копию клавиш (`MapInput`) и, пока открыта
//! карта или окно метки, очищает игровые клавиши, мышь и колесо: ни одна система игры их не видит.
//! Курсор освобождает `player::cursor_capture`, как для инвентаря (`MapUi::busy`).
//!
//! Другие игроки сети — `players.rs`: головы их цвета на обеих картах, скрытие по расстоянию с запасом.
//!
//! Клавиши: M — карта, B — метка здесь, «,» и «.» — масштаб миникарты. Отладка: F8 — открыть всё, Shift+F8 — метка.
//! Сохранение: строки `map` и `waypoint` в world.txt (RON), читает и пишет `save.rs`.

pub mod compose;
pub mod data;
mod minimap_ui;
mod players;
pub(crate) use minimap_ui::MiniFrame;
pub use minimap_ui::night_k;
pub use minimap_ui::below_caption;
pub mod waypoints;
mod worldmap_ui;

use crate::camp::mine;
use crate::chat::{ChatCommand, ChatState};
use crate::craft::Placed;
use crate::death_system::DeathState;
use crate::inventory::InventoryUi;
use crate::menu::Screen;
use crate::nature::{Body, Kind as SolidKind, Solid};
use crate::player::Player;
use crate::save::Settings;
use crate::style::Fonts;
use crate::world::{CHUNK, GroundChanged, terrain};
use bevy::asset::RenderAssetUsages;
use bevy::ecs::message::MessageCursor;
use bevy::image::ImageSampler;
use bevy::input::ButtonState;
use bevy::input::InputSystems;
use bevy::input::keyboard::{KeyboardFocusLost, KeyboardInput, keyboard_input_system};
use bevy::input::mouse::{
    AccumulatedMouseMotion, AccumulatedMouseScroll, MouseButtonInput, MouseScrollUnit, MouseWheel, accumulate_mouse_motion_system,
    accumulate_mouse_scroll_system, mouse_button_input_system,
};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::window::PrimaryWindow;
use data::{ColumnQueue, Features, Layer, MapData, WorldSampler};
use std::collections::{HashMap, HashSet};
use waypoints::{Modal, Waypoints};

/// Моб на карте мира: точка (злой — красная, мирный — зелёная).
#[derive(Component, Clone, Copy, Debug)]
pub struct MapMob {
    pub hostile: bool,
}

/// Ниже паузы (30) и экрана смерти, выше инвентаря и чата.
const Z_MAP: i32 = 22;
const Z_MODAL: i32 = 24;
// Светлее прежнего почти чёрного (просьба 2026-12-04): сине-серые панели, бирюзовые рамки.
const DARK: Color = Color::srgb(0.13, 0.18, 0.22);
const FIELD: Color = Color::srgb(0.19, 0.25, 0.30);
const LINE: Color = Color::srgb(0.45, 0.60, 0.64);
/// Море за открытой частью карты.
const OCEAN: Color = Color::srgb(0.12, 0.26, 0.34);
const GRAY: Color = Color::srgb(0.62, 0.64, 0.66);
const ACCENT: Color = Color::srgb(0.2, 1.0, 0.4);

/// Раз в столько секунд открывается новое вокруг игрока.
const REVEAL_SECS: f32 = 0.25;

/// Что открыто.
#[derive(Resource, Default)]
pub struct MapUi {
    pub open: bool,
    pub modal: Option<Modal>,
    /// Окно метки открылось в этом кадре: нажатие, которым его открыли, не ему.
    just_opened: bool,
    /// Открыт список меток на карте мира.
    pub list: bool,
}

impl MapUi {
    /// Карта или окно метки: мышь свободна, управление игроком стоит.
    pub fn busy(&self) -> bool {
        self.open || self.modal.is_some()
    }

    pub fn close(&mut self) {
        self.open = false;
        self.modal = None;
        self.list = false;
    }
}

/// Своя копия ввода: идёт всегда, даже когда игре он закрыт.
#[derive(Resource, Default)]
pub struct MapInput {
    pub keys: ButtonInput<KeyCode>,
    pub mouse: ButtonInput<MouseButton>,
    /// Щелчки колеса за кадр.
    pub wheel: f32,
    /// Нажатия с буквами за кадр (с повторами).
    pub typed: Vec<KeyboardInput>,
    pub cursor: Option<Vec2>,
    /// Клавиши, нажатые при открытой карте: до отпускания игра их не увидит.
    swallow: HashSet<KeyCode>,
}

/// Сколько посчитано: за последний кадр и всего.
#[derive(Resource, Default, Debug)]
pub struct MapStats {
    pub columns: u64,
    pub pixels: u64,
    last: (u64, u64),
    frame: (u64, u64),
}

/// Стрелки игрока на картах.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
enum Arrow {
    Mini,
    World,
}

/// Сторона стрелки, пикселей рисунка, и сколько у неё поворотов.
const ARROW: u32 = 14;
const TURNS: usize = 32;

#[derive(Resource)]
struct Arrows(Vec<Handle<Image>>);

/// Кадр стрелки для yaw (0 — вверх, плюс — против часовой).
fn arrow_frame(yaw: f32) -> usize {
    let t = std::f32::consts::TAU;
    ((yaw.rem_euclid(t) / t * TURNS as f32).round() as usize) % TURNS
}

/// Белая стрелка с тёмной обводкой, повёрнутая против часовой.
fn arrow_image(frame: usize) -> Image {
    let a = frame as f32 / TURNS as f32 * std::f32::consts::TAU;
    let (s, c) = a.sin_cos();
    let n = ARROW as i32;
    let inside = |x: i32, y: i32| {
        let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5) - ARROW as f32 * 0.5;
        // В оси стрелки: вверх — нос.
        let q = Vec2::new(p.x * c - p.y * s, p.x * s + p.y * c);
        // Треугольник от носа (0,−5,5) с вырезом снизу.
        let w = (q.y + 5.5) * 0.45;
        q.y >= -5.5 && q.x.abs() <= w && q.y <= 4.5 - (4.0 - q.x.abs()).max(0.0) * 0.55
    };
    let mut px = vec![[0u8; 4]; (n * n) as usize];
    for y in 0..n {
        for x in 0..n {
            px[(y * n + x) as usize] = if inside(x, y) {
                [255; 4]
            } else if [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|(i, j)| inside(x + i, y + j)) {
                [0x10, 0x10, 0x10, 255]
            } else {
                [0; 4]
            };
        }
    }
    map_image(UVec2::splat(ARROW), px.concat())
}

fn map_image(size: UVec2, data: Vec<u8>) -> Image {
    let mut img = Image::new(
        Extent3d { width: size.x, height: size.y, depth_or_array_layers: 1 },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    img.sampler = ImageSampler::nearest();
    img
}

// ---------- Кирпичики интерфейса ----------

fn rect_node(r: Rect) -> Node {
    Node {
        position_type: PositionType::Absolute,
        left: Val::Px(r.min.x),
        top: Val::Px(r.min.y),
        width: Val::Px(r.width()),
        height: Val::Px(r.height()),
        ..default()
    }
}

fn boxed(p: &mut ChildSpawnerCommands, r: Rect, bg: Color, border: Color) {
    p.spawn((Node { border: UiRect::all(Val::Px(2.0)), border_radius: BorderRadius::all(Val::Px(5.0)), ..rect_node(r) }, BackgroundColor(bg), BorderColor::all(border), Pickable::IGNORE));
}

fn label(p: &mut ChildSpawnerCommands, fonts: &Fonts, at: Vec2, size: f32, text: &str, color: Color) {
    let node = Node { position_type: PositionType::Absolute, left: Val::Px(at.x), top: Val::Px(at.y), ..default() };
    p.spawn((Text::new(text), fonts.text(size), TextLayout { linebreak: LineBreak::NoWrap, ..default() }, TextColor(color), node, Pickable::IGNORE));
}

fn picture(p: &mut ChildSpawnerCommands, r: Rect, img: Handle<Image>) {
    p.spawn((rect_node(r), ImageNode::new(img), Pickable::IGNORE));
}

// ---------- Плагин ----------

/// Средний цвет текстуры земли.
#[derive(Resource)]
struct GroundTint([f32; 3]);

/// Что карта помнит о мире, чтобы находить изменения.
#[derive(Resource, Default)]
struct Watch {
    /// Зеркало выкопанного: узел и глубина.
    dug: HashMap<IVec2, f32>,
    /// Где открывали в прошлый раз: слой, колонка, срез.
    last: Option<(Layer, IVec2, i32)>,
    timer: f32,
    slices: [f32; mine::FLOORS],
}

pub struct MapPlugin;

impl Plugin for MapPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MapUi>()
            .init_resource::<MapInput>()
            .init_resource::<MapStats>()
            .init_resource::<MapData>()
            .init_resource::<ColumnQueue>()
            .init_resource::<Features>()
            .init_resource::<Waypoints>()
            .init_resource::<waypoints::Icons>()
            .init_resource::<waypoints::ModalView>()
            .init_resource::<minimap_ui::MiniView>()
            .init_resource::<worldmap_ui::WorldView>()
            .insert_resource(Watch { slices: std::array::from_fn(|f| data::slice_top(mine::level_y(f))), ..default() })
            .add_systems(Startup, (setup, minimap_ui::spawn, worldmap_ui::spawn))
            .add_systems(
                PreUpdate,
                gate.in_set(InputSystems)
                    .after(keyboard_input_system)
                    .after(mouse_button_input_system)
                    .after(accumulate_mouse_motion_system)
                    .after(accumulate_mouse_scroll_system),
            )
            .add_systems(
                Update,
                (
                    (guard, waypoints::modal_input, hotkeys, commands_in, worldmap_ui::input).chain(),
                    (waypoints::on_death, watch_solids, watch_ground, reveal, recompute).chain(),
                    (minimap_ui::layout, minimap_ui::draw, minimap_ui::draw_peers, worldmap_ui::draw, worldmap_ui::draw_peers, worldmap_ui::compass, worldmap_ui::panel, waypoints::modal_draw, waypoints::modal_anim, count).chain(),
                )
                    .chain(),
            );
        #[cfg(debug_assertions)]
        app.add_systems(Update, debug_keys);
    }
}

fn setup(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    commands.insert_resource(Arrows((0..TURNS).map(|i| images.add(arrow_image(i))).collect()));
    commands.insert_resource(GroundTint(data::average(&crate::world::detail_texture())));
}

// ---------- Ввод ----------

#[allow(clippy::too_many_arguments)]
fn gate(
    mut input: ResMut<MapInput>,
    (ui, screen): (Res<MapUi>, Res<Screen>),
    (mut keys_in, mut lost, mut buttons): (MessageReader<KeyboardInput>, MessageReader<KeyboardFocusLost>, MessageReader<MouseButtonInput>),
    mut wheel: ResMut<Messages<MouseWheel>>,
    mut wheel_at: Local<MessageCursor<MouseWheel>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    (mut motion, mut scroll): (ResMut<AccumulatedMouseMotion>, ResMut<AccumulatedMouseScroll>),
    mini: Res<minimap_ui::MiniView>,
    window: Query<&Window, With<PrimaryWindow>>,
) {
    let i = &mut *input;
    i.keys.clear();
    i.mouse.clear();
    i.typed.clear();
    for e in keys_in.read() {
        match e.state {
            ButtonState::Pressed => {
                i.keys.press(e.key_code);
                i.typed.push(e.clone());
            }
            ButtonState::Released => i.keys.release(e.key_code),
        }
    }
    // Клавиши, которые съела программа ввода (вьетнамский Telex, Unikey): их видит только свой хук
    // (`os_keys`). Повтор уже известного нажатия ничего не меняет.
    for (k, down) in crate::os_keys::drain() {
        if down {
            i.keys.press(k);
            keys.press(k);
        } else {
            i.keys.release(k);
            keys.release(k);
        }
    }
    if lost.read().count() > 0 {
        i.keys.release_all();
        i.mouse.release_all();
        // И в игре: нажатие из очереди хука могло прийти уже после того, как Bevy всё отпустил.
        keys.release_all();
    }
    for e in buttons.read() {
        match e.state {
            ButtonState::Pressed => i.mouse.press(e.button),
            ButtonState::Released => i.mouse.release(e.button),
        }
    }
    i.wheel = wheel_at
        .read(&wheel)
        .map(|w| match w.unit {
            MouseScrollUnit::Line => w.y,
            MouseScrollUnit::Pixel => w.y / 40.0,
        })
        .sum();
    i.cursor = window.single().ok().and_then(|w| w.cursor_position());
    if *screen != Screen::Playing {
        i.swallow.clear();
        return;
    }
    if ui.busy() {
        i.swallow = i.keys.get_pressed().copied().collect();
        keys.reset_all();
        mouse.reset_all();
        motion.delta = Vec2::ZERO;
        scroll.delta = Vec2::ZERO;
        wheel.clear();
        return;
    }
    // Страховка от залипания: клавиша, которую игра считает зажатой, а на самом деле её уже
    // отпустили (`i.keys` — копия по настоящим событиям клавиатуры), отпускается.
    let ghost: Vec<KeyCode> = keys.get_pressed().filter(|k| !i.keys.pressed(**k)).copied().collect();
    for k in ghost {
        keys.release(k);
    }
    // Карту закрыли, а клавиша ещё зажата: её повторы игра не видит (Esc не откроет паузу).
    // Клавиши ходьбы продолжают работать без нового нажатия.
    let held: Vec<KeyCode> = i.swallow.drain().collect();
    for k in held {
        if !i.keys.pressed(k) {
            continue;
        }
        if matches!(k, KeyCode::KeyW | KeyCode::KeyA | KeyCode::KeyS | KeyCode::KeyD | KeyCode::ShiftLeft) {
            keys.press(k);
            keys.clear_just_pressed(k);
        } else {
            keys.reset(k);
            i.swallow.insert(k);
        }
    }
    // Кнопки масштаба миникарты: щелчок по ним инвентарю не нужен.
    if let (Some(b), Some(c)) = (mini.buttons, i.cursor)
        && i.mouse.just_pressed(MouseButton::Left)
        && b.iter().any(|r| r.contains(c))
    {
        mouse.reset(MouseButton::Left);
    }
}

/// Смерть или уход с экрана игры закрывают карту.
/// Инвентарь или панель лифта поверх карты тоже её закрывают: два окна сразу ввод делят плохо.
fn guard(screen: Res<Screen>, death: Res<DeathState>, (inv, panel): (Res<InventoryUi>, Res<crate::camp::lift_panel::LiftPanel>), mut ui: ResMut<MapUi>) {
    if ui.busy() && (*screen != Screen::Playing || !death.alive() || inv.open || panel.open) {
        ui.close();
    }
    if ui.just_opened {
        ui.just_opened = false;
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn hotkeys(
    input: Res<MapInput>,
    (screen, death, chat, inv, panel): (Res<Screen>, Res<DeathState>, Res<ChatState>, Res<InventoryUi>, Res<crate::camp::lift_panel::LiftPanel>),
    mini: Res<minimap_ui::MiniView>,
    mut settings: ResMut<Settings>,
    mut ui: ResMut<MapUi>,
    mut world: ResMut<worldmap_ui::WorldView>,
    points: Res<Waypoints>,
    player: Query<&Transform, With<Player>>,
    mut modal_was: Local<bool>,
) {
    // Esc и Enter, которыми закрыли окно метки, карте не достаются.
    let modal = ui.modal.is_some() || *modal_was;
    *modal_was = ui.modal.is_some();
    if *screen != Screen::Playing || !death.alive() || chat.open || inv.typing || modal {
        return;
    }
    let k = &input.keys;
    // Закрыть карту можно всегда, что бы ни было открыто ещё (инвентарь, панель лифта) и даже
    // без игрока в мире: иначе карта оставалась открытой, а управление — заблокированным.
    if ui.open {
        if k.just_pressed(KeyCode::Escape) && ui.list {
            ui.list = false;
        } else if k.just_pressed(KeyCode::KeyM) || k.just_pressed(KeyCode::Escape) {
            ui.close();
        }
        if !ui.open || inv.open || panel.open {
            return;
        }
    }
    // Кнопки + и − работают и при открытом инвентаре.
    let mut zoom = 0;
    if let (Some(b), Some(c)) = (mini.buttons, input.cursor)
        && input.mouse.just_pressed(MouseButton::Left)
    {
        zoom = b[1].contains(c) as i32 - b[0].contains(c) as i32;
    }
    if !inv.open && !ui.open {
        zoom += k.just_pressed(KeyCode::Period) as i32 - k.just_pressed(KeyCode::Comma) as i32;
    }
    if zoom != 0 {
        let z = minimap_ui::step_zoom(settings.minimap_zoom, zoom);
        if z != settings.minimap_zoom {
            settings.minimap_zoom = z;
            settings.store();
        }
    }
    if inv.open || panel.open {
        return;
    }
    let Ok(tf) = player.single() else {
        return;
    };
    if ui.open {
        // Закрытие уже разобрано выше.
    } else if k.just_pressed(KeyCode::KeyM) {
        ui.open = true;
        world.open_at(tf.translation);
    } else if k.just_pressed(KeyCode::KeyB) {
        ui.modal = Some(Modal::create(&points, tf.translation, Layer::at(tf.translation)));
        ui.just_opened = true;
    }
}

/// /map open|close|all|new|stats|zoom <k>|layer <0-3>|round|rotate — проверки и снимки.
#[allow(clippy::too_many_arguments)]
fn commands_in(
    mut cmds: MessageReader<ChatCommand>,
    time: Res<Time>,
    mut chat: ResMut<ChatState>,
    mut settings: ResMut<Settings>,
    mut ui: ResMut<MapUi>,
    mut world: ResMut<worldmap_ui::WorldView>,
    mut map: ResMut<MapData>,
    mut queue: ResMut<ColumnQueue>,
    (points, stats): (Res<Waypoints>, Res<MapStats>),
    player: Query<&Transform, With<Player>>,
) {
    for ChatCommand(c) in cmds.read() {
        let parts: Vec<&str> = c.split_whitespace().collect();
        let (["map", rest @ ..], Ok(tf)) = (parts.as_slice(), player.single()) else {
            continue;
        };
        match rest {
            ["open"] => {
                ui.open = true;
                world.open_at(tf.translation);
            }
            ["close"] => ui.close(),
            ["list"] => {
                ui.open = true;
                world.open_at(tf.translation);
                ui.list = true;
            }
            ["all"] => reveal_all(&mut map, &mut queue, Layer::at(tf.translation)),
            ["new"] => ui.modal = Some(Modal::create(&points, tf.translation, Layer::at(tf.translation))),
            ["zoom", z] => world.set_zoom(z.parse().unwrap_or(1.0)),
            ["layer", n] => world.set_layer(match n.parse::<u8>().unwrap_or(0) {
                0 => Layer::Surface,
                f => Layer::Mine(f - 1),
            }),
            // Только на этот запуск: настройки из команды не сохраняются.
            ["round"] => settings.minimap_round = !settings.minimap_round,
            ["rotate"] => settings.minimap_rotate = !settings.minimap_rotate,
            _ => {
                let s = format!(
                    "Карта: за кадр {} колонок и {} пикселей, всего {} и {}; в очереди {}; чанков {} (~{} КБ)",
                    stats.frame.0,
                    stats.frame.1,
                    stats.columns,
                    stats.pixels,
                    queue.len(),
                    map.chunk_count(),
                    map.chunk_count() * (CHUNK * CHUNK * 4 + CHUNK * CHUNK / 8 + 48) as usize / 1024
                );
                info!("{s}");
                chat.reply(s, time.elapsed_secs());
            }
        }
    }
}

fn reveal_all(map: &mut MapData, queue: &mut ColumnQueue, layer: Layer) {
    let h = crate::world::world_half_size() as i32;
    for z in -h..h {
        for x in -h..h {
            let c = IVec2::new(x, z);
            if data::in_world(layer, c) && !map.explored(layer, c) {
                queue.push(map, layer, c);
            }
        }
    }
}

/// F8 — открыть весь слой, Shift+F8 — метка в случайном месте рядом (F11 — полноэкранный режим).
#[cfg(debug_assertions)]
fn debug_keys(
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
    mut map: ResMut<MapData>,
    mut queue: ResMut<ColumnQueue>,
    mut points: ResMut<Waypoints>,
    player: Query<&Transform, With<Player>>,
) {
    let Ok(tf) = player.single() else {
        return;
    };
    let layer = Layer::at(tf.translation);
    let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    if keys.just_pressed(KeyCode::F8) && !shift {
        reveal_all(&mut map, &mut queue, layer);
    }
    if keys.just_pressed(KeyCode::F8) && shift {
        let t = time.elapsed_secs() * 1234.567;
        let d = Vec3::new(t.sin(), 0.0, (t * 1.7).cos()) * 60.0;
        Modal::create(&points, tf.translation + d, layer).save(&mut points);
    }
}

// ---------- Изменения мира ----------

/// Деревья, камни, кусты и постройки появились или пропали.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn watch_solids(
    mut map: ResMut<MapData>,
    mut queue: ResMut<ColumnQueue>,
    mut features: ResMut<Features>,
    solids: Query<(Entity, &Solid, &Transform), Added<Solid>>,
    placed: Query<(Entity, &Placed, &Transform), Added<Placed>>,
    mut gone: RemovedComponents<Solid>,
    mut gone_placed: RemovedComponents<Placed>,
    mut unloaded: ResMut<crate::nature::Unloaded>,
) {
    let mut touched: Vec<IVec2> = Vec::new();
    for e in gone.read().chain(gone_placed.read()) {
        // Выгруженный чанк: объект не срублен, на открытой карте он остаётся нарисованным.
        if unloaded.0.remove(&e) {
            features.remove(e);
            continue;
        }
        touched.extend(features.remove(e));
    }
    for (e, s, tf) in &solids {
        let p = tf.translation;
        // Руда в шахте картой поверхности не считается.
        if p.y < mine::MINE_TOP {
            continue;
        }
        match (s.kind, s.body) {
            (_, Body::Trunk { lean, height, .. }) => {
                let crown = if s.color == crate::nature::MAPLE_COLOR { data::MAPLE } else { data::PALM };
                touched.extend(features.add(e, p.xz() + lean.xz(), 2.4, p.y + height, crown));
            }
            (SolidKind::Bush, Body::Sphere { lift, r }) => touched.extend(features.add(e, p.xz(), r, p.y + lift + r, data::BUSH)),
            (_, Body::Sphere { lift, r }) => touched.extend(features.add(e, p.xz(), r, p.y + lift + r, data::WOOD)),
            (_, Body::Ellipsoid { radii, .. }) => {
                let pal = crate::nature::ROCK_PALETTES[s.color.min(crate::nature::ROCK_PALETTES.len() - 1)];
                let c = std::array::from_fn(|i| (pal[0][i] + pal[1][i]) * 0.5);
                touched.extend(features.add(e, p.xz(), radii.x.max(radii.z), p.y + radii.y, c));
            }
        }
    }
    for (e, _, tf) in &placed {
        let p = tf.translation;
        if p.y > mine::MINE_TOP {
            touched.extend(features.add(e, p.xz(), 0.6, p.y + 1.0, data::WOOD));
        }
    }
    for c in touched {
        // И соседи: их затенение смотрит на эту колонку.
        for d in [IVec2::ZERO, IVec2::X, IVec2::NEG_X, IVec2::Y, IVec2::NEG_Y] {
            queue.push_changed(&mut map, Layer::Surface, c + d);
        }
    }
}

/// Рельеф и камень шахты поменялись: в очередь только изменённые колонки и соседи.
fn watch_ground(
    mut changed: MessageReader<GroundChanged>,
    mut map: ResMut<MapData>,
    mut queue: ResMut<ColumnQueue>,
    mut watch: ResMut<Watch>,
) {
    let chunks: HashSet<IVec2> = changed.read().flat_map(|c| c.0.iter().copied()).collect();
    for ch in chunks {
        for i in 0..CHUNK * CHUNK {
            let n = ch * CHUNK + IVec2::new(i % CHUNK, i / CHUNK);
            let now = terrain::dug_depth(n.x, n.y);
            let was = watch.dug.get(&n).copied().unwrap_or(0.0);
            if now == was {
                continue;
            }
            if now == 0.0 {
                watch.dug.remove(&n);
            } else {
                watch.dug.insert(n, now);
            }
            // Наклон и цвет ямы смотрят на соседние узлы.
            for d in data::circle(n, 2).filter(|d| (*d - n).abs().max_element() <= 1) {
                queue.push_changed(&mut map, Layer::Surface, d);
            }
        }
    }
    for (lo, hi) in mine::take_edits() {
        // Выемка могла задеть соседний этаж: проверяем слой по высоте каждого края.
        let floors = mine::level_of(hi.y)..=mine::level_of(lo.y);
        for f in floors {
            for z in lo.z.floor() as i32..=hi.z.ceil() as i32 {
                for x in lo.x.floor() as i32..=hi.x.ceil() as i32 {
                    queue.push_changed(&mut map, Layer::Mine(f as u8), IVec2::new(x, z));
                }
            }
        }
    }
}

/// Туман войны: новое вокруг игрока — в очередь.
#[allow(clippy::too_many_arguments)]
fn reveal(
    time: Res<Time>,
    screen: Res<Screen>,
    mut watch: ResMut<Watch>,
    mut map: ResMut<MapData>,
    mut queue: ResMut<ColumnQueue>,
    mut points: ResMut<Waypoints>,
    player: Query<&Transform, With<Player>>,
) {
    if *screen != Screen::Playing {
        return;
    }
    watch.timer -= time.delta_secs();
    if watch.timer > 0.0 {
        return;
    }
    watch.timer = REVEAL_SECS;
    let Ok(tf) = player.single() else {
        return;
    };
    let p = tf.translation;
    // В лифте карта не открывается: он проезжает чужие этажи.
    if mine::riding() || !p.is_finite() {
        return;
    }
    let layer = Layer::at(p);
    let slice = data::slice_top(p.y);
    let key = (layer, data::column(p.xz()), if layer == Layer::Surface { 0 } else { slice as i32 });
    // Метки: база и лифты, когда их колонка открылась. Сначала проверка без пометки «изменилось».
    if points.bypass_change_detection().ensure_auto(&map) {
        points.set_changed();
    }
    if watch.last == Some(key) {
        return;
    }
    let fresh_slice = match (watch.last, layer) {
        (Some((l, _, s)), Layer::Mine(_)) => l != layer || s != key.2,
        _ => true,
    };
    watch.last = Some(key);
    let r = match layer {
        Layer::Surface => data::REVEAL_SURFACE,
        Layer::Mine(f) => {
            watch.slices[f as usize] = slice;
            data::REVEAL_MINE
        }
    };
    let redraw = fresh_slice && layer != Layer::Surface;
    for c in data::circle(key.1, r) {
        // Новый срез (другая высота): открытое рядом тоже обновляется.
        if data::in_world(layer, c) && (redraw || !map.explored(layer, c)) {
            queue.push(&mut map, layer, c);
        }
    }
}

fn recompute(
    mut map: ResMut<MapData>,
    mut queue: ResMut<ColumnQueue>,
    features: Res<Features>,
    (watch, tint): (Res<Watch>, Res<GroundTint>),
    mut stats: ResMut<MapStats>,
) {
    if queue.len() == 0 {
        return;
    }
    let s = WorldSampler { features: &features, ground: tint.0, slices: watch.slices };
    stats.columns += queue.run(&mut map, &s, data::COLUMNS_PER_FRAME, data::TIME_PER_FRAME) as u64;
}

/// Сколько посчитано за кадр.
fn count(mut s: ResMut<MapStats>) {
    let now = (s.columns, s.pixels);
    let frame = (now.0 - s.last.0, now.1 - s.last.1);
    if s.last != now || s.frame != frame {
        s.last = now;
        s.frame = frame;
    }
}

// ---------- Мир сменился, сохранение ----------

/// Новый мир: карта и метки пустые.
pub fn reset(world: &mut World) {
    load(world, Vec::new(), Vec::new(), false);
}

/// Карта и метки из сохранения (в старых их нет — пусто). Вызывать после маяка смерти.
pub fn load(world: &mut World, chunks: Vec<data::ChunkSave>, list: Vec<waypoints::Waypoint>, beacon: bool) {
    world.resource_mut::<MapData>().replace(MapData::from_save(&chunks));
    world.resource_mut::<ColumnQueue>().clear();
    // Цвета поверхности пересчитываются понемногу: в старых сохранениях рельеф нарисован иначе.
    world.resource_scope(|world, mut map: Mut<MapData>| {
        let mut queue = world.resource_mut::<ColumnQueue>();
        for c in map.open_columns(Layer::Surface) {
            queue.push(&mut map, Layer::Surface, c);
        }
    });
    {
        let mut w = world.resource_mut::<Watch>();
        w.dug.clear();
        w.last = None;
    }
    // Правки камня от загрузки и прошлого мира карте не нужны.
    mine::take_edits();
    world.resource_mut::<MapUi>().close();
    let spot = world.resource::<crate::death_system::BeaconSpot>().0.filter(|_| beacon);
    let points = Waypoints::restore(list, spot);
    // Маяк загружается со случайным цветом: берём цвет метки, чтобы они совпадали.
    if let Some(mut s) = spot
        && let Some(d) = points.0.iter().find(|w| w.kind == waypoints::Kind::Death && w.pos.distance(s.pos) < 0.5)
    {
        s.color = Color::srgb_u8(d.color[0], d.color[1], d.color[2]);
        world.resource_mut::<crate::death_system::BeaconSpot>().0 = Some(s);
    }
    *world.resource_mut::<Waypoints>() = points;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrow_points_where_player_looks() {
        assert_eq!(arrow_frame(0.0), 0);
        assert_eq!(arrow_frame(std::f32::consts::FRAC_PI_2), TURNS / 4);
        assert_eq!(arrow_frame(-std::f32::consts::FRAC_PI_2), TURNS * 3 / 4);
        assert_eq!(arrow_frame(std::f32::consts::TAU - 0.01), 0);
        // У носа стрелка узкая, у хвоста широкая: сколько белого в полосе по направлению `dir`.
        let width = |f: usize, dir: Vec2, at: f32| {
            let d = arrow_image(f).data.unwrap();
            let white = |i: u32| d[i as usize * 4] == 255;
            (0..ARROW * ARROW)
                .filter(|i| white(*i))
                .map(|i| Vec2::new((i % ARROW) as f32 + 0.5, (i / ARROW) as f32 + 0.5) - ARROW as f32 * 0.5)
                .filter(|p| (p.dot(dir) - at).abs() < 0.6)
                .count()
        };
        for (f, dir) in [(0, Vec2::NEG_Y), (TURNS / 4, Vec2::NEG_X), (TURNS * 3 / 4, Vec2::X), (TURNS / 2, Vec2::Y)] {
            assert!((1..=2).contains(&width(f, dir, 3.5)), "{f}: {}", width(f, dir, 3.5));
            assert!(width(f, dir, -1.5) >= 5, "{f}: {}", width(f, dir, -1.5));
        }
    }

    /// Карта открыта — игра не видит ни клавиш, ни мыши, ни колеса; зажатый Esc после закрытия
    /// не открывает паузу, а зажатая W снова ведёт вперёд.
    #[test]
    fn open_map_hides_input_from_game() {
        let mut app = App::new();
        app.add_message::<KeyboardInput>()
            .add_message::<KeyboardFocusLost>()
            .add_message::<MouseButtonInput>()
            .add_message::<MouseWheel>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<bevy::input::keyboard::Key>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<AccumulatedMouseMotion>()
            .init_resource::<AccumulatedMouseScroll>()
            .init_resource::<MapInput>()
            .init_resource::<MapUi>()
            .init_resource::<minimap_ui::MiniView>()
            .insert_resource(Screen::Playing)
            .add_systems(PreUpdate, (keyboard_input_system, mouse_button_input_system, gate).chain());
        fn key(app: &mut App, k: KeyCode, state: ButtonState) {
            app.world_mut().write_message(KeyboardInput {
                key_code: k,
                logical_key: bevy::input::keyboard::Key::Space,
                state,
                text: None,
                repeat: false,
                window: Entity::PLACEHOLDER,
            });
        }
        let down = |app: &mut App, k| key(app, k, ButtonState::Pressed);
        let live = |app: &App, k| app.world().resource::<ButtonInput<KeyCode>>().pressed(k);
        // Закрыта: всё видно.
        down(&mut app, KeyCode::KeyW);
        app.update();
        assert!(live(&app, KeyCode::KeyW) && app.world().resource::<MapInput>().keys.pressed(KeyCode::KeyW));
        // Открыта: игре ничего, карте всё.
        app.world_mut().resource_mut::<MapUi>().open = true;
        down(&mut app, KeyCode::Escape);
        app.world_mut().write_message(MouseButtonInput { button: MouseButton::Left, state: ButtonState::Pressed, window: Entity::PLACEHOLDER });
        app.world_mut().write_message(MouseWheel { unit: MouseScrollUnit::Line, x: 0.0, y: 2.0, window: Entity::PLACEHOLDER, phase: bevy::input::touch::TouchPhase::Moved });
        app.update();
        assert!(!live(&app, KeyCode::Escape) && !live(&app, KeyCode::KeyW));
        assert!(!app.world().resource::<ButtonInput<MouseButton>>().pressed(MouseButton::Left));
        assert!(app.world().resource::<Messages<MouseWheel>>().is_empty());
        let i = app.world().resource::<MapInput>();
        assert!(i.keys.just_pressed(KeyCode::Escape) && i.mouse.just_pressed(MouseButton::Left) && i.wheel == 2.0);
        // Закрыли по Esc, он ещё зажат и повторяется.
        app.world_mut().resource_mut::<MapUi>().open = false;
        for _ in 0..3 {
            down(&mut app, KeyCode::Escape);
            app.update();
            let k = app.world().resource::<ButtonInput<KeyCode>>();
            assert!(!k.pressed(KeyCode::Escape) && !k.just_pressed(KeyCode::Escape));
            assert!(k.pressed(KeyCode::KeyW) && !k.just_pressed(KeyCode::KeyW));
        }
        // Отпустили и нажали снова — обычный Esc.
        key(&mut app, KeyCode::Escape, ButtonState::Released);
        app.update();
        down(&mut app, KeyCode::Escape);
        app.update();
        assert!(app.world().resource::<ButtonInput<KeyCode>>().just_pressed(KeyCode::Escape));
        // Залипшая клавиша: игра считает D зажатой, а настоящего нажатия не было — отпускается сама.
        app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::KeyD);
        app.update();
        assert!(!live(&app, KeyCode::KeyD), "клавиша без настоящего нажатия не держится");
        assert!(live(&app, KeyCode::KeyW), "настоящая зажатая W остаётся");
        // Потеря фокуса отпускает всё и в игре, и в копии карты.
        app.world_mut().write_message(KeyboardFocusLost);
        app.update();
        assert!(!live(&app, KeyCode::KeyW) && !app.world().resource::<MapInput>().keys.pressed(KeyCode::KeyW));
    }
}
