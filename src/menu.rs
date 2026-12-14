//! Главное меню и пауза. Фон меню — настоящий мир: камера стоит на воде и смотрит на остров,
//! сверху заголовок DREAMORE, слева снизу кнопки-«пилюли», справа карточки последнего мира и управления.
//! Esc в игре — пауза (продолжить, сохранить, настройки, сеть, в главное меню, выйти).
//! Мультиплеер (Part 4): «Сторонние миры» в главном меню (`Screen::Remote`: локальная сеть или адрес),
//! страница «Сетевая игра» внутри паузы (`NetUi::pause_page`: открыть мир, playit.gg, закрыть),
//! ник — Настройки → Мультиплеер. Меню только кладёт просьбы в `net::Request`, сеть живёт в `net`.

use crate::chat::ChatState;
use crate::style::{Fonts, horizontal, vertical};
use crate::inventory::InventoryUi;
use crate::pixel::PixelSize;
use crate::player::{MouseCaptured, Player, PlayerCamera};
use crate::save::{self, Cmd, Command, Meta, NewWorld, Settings, Slot};
use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use crate::water::WATER_Y;
use crate::world::terrain;
use bevy::image::{ImageLoaderSettings, ImageSampler};
use bevy::prelude::*;
use bevy::ui::RelativeCursorPosition;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};

/// Какой экран сейчас: меню или игра.
#[derive(Resource, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Screen {
    Main,
    Worlds,
    /// Создание мира: название, зерно, вода, время, стартовые вещи.
    Create,
    Settings,
    Playing,
    Pause,
    /// «Сторонние миры»: подключиться к чужому миру.
    Remote,
}

/// Условие для систем игры: работают только во время игры.
/// Клик, которым вернулись в игру (кнопка «Продолжить» или клик по окну после Esc), не должен
/// доходить до игры: иначе кирка копала, топор рубил. Пока ЛКМ зажата с меню — она «не нажата».
fn swallow_resume_click(screen: Res<Screen>, mut mouse: ResMut<ButtonInput<MouseButton>>, mut guard: Local<bool>) {
    if *screen != Screen::Playing {
        *guard = true;
        return;
    }
    if *guard {
        if mouse.pressed(MouseButton::Left) || mouse.just_pressed(MouseButton::Left) {
            mouse.reset(MouseButton::Left);
        } else {
            *guard = false;
        }
    }
}

pub fn playing(screen: Res<Screen>, death: Option<Res<crate::death_system::DeathState>>) -> bool {
    // Пока игрок умирает (до конца пробуждения), игра стоит: ни ввода, ни движения.
    *screen == Screen::Playing && !death.is_some_and(|d| d.input_blocked())
}

/// Экран игры, даже пока игрок умирает (рука и захват мыши).
pub fn in_world(screen: Res<Screen>) -> bool {
    *screen == Screen::Playing
}

/// Перестроить меню (список миров изменился, поменялась настройка).
#[derive(Resource, Default)]
pub struct MenuDirty(pub bool);

/// Строка-сообщение в окне паузы («Игра сохранена»).
#[derive(Resource, Default)]
pub struct MenuMsg(pub String);

/// Откуда открыли настройки (из меню или из паузы).
#[derive(Resource)]
pub struct Prev(pub Screen);

/// Поля окна создания мира и какое поле сейчас печатается.
#[derive(Resource, Default)]
struct Form {
    world: NewWorld,
    focus: Option<Field>,
}

#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
enum Field {
    Name,
    Seed,
    /// Адрес чужого мира («Сторонние миры»).
    Address,
    /// Ник (Настройки → Мультиплеер).
    Nick,
    /// Адрес туннеля playit.gg (пауза → Сетевая игра).
    Playit,
}

/// Состояние сетевых окон меню.
#[derive(Resource)]
struct NetUi {
    /// В паузе открыта страница «Сетевая игра».
    pause_page: bool,
    /// «Сторонние миры»: true — локальная сеть, false — по адресу.
    local: bool,
    /// Хост выбрал playit.gg (показать его шаги).
    playit_mode: bool,
    address: String,
    nick: String,
    playit: String,
    /// Почему не запустился агент playit.
    playit_error: Option<String>,
}

impl Default for NetUi {
    fn default() -> Self {
        let read = |name: &str| std::fs::read_to_string(save::root().join(name)).map(|t| t.trim().to_string()).unwrap_or_default();
        // Для снимков: DREAMORE_NETPAGE=1 — страница «Сетевая игра» в паузе, =playit — с шагами playit.
        let page = std::env::var("DREAMORE_NETPAGE").ok();
        Self { pause_page: page.is_some(), local: true, playit_mode: page.as_deref() == Some("playit"), address: read("last_address.txt"), nick: read("nickname.txt"), playit: crate::net::playit::load_address(), playit_error: None }
    }
}

/// Записать маленький текстовый файл настроек сети (пустой текст — удалить файл).
fn store_text(name: &str, text: &str) {
    let path = save::root().join(name);
    let text = text.trim();
    let _ = if text.is_empty() { std::fs::remove_file(path) } else { std::fs::write(path, text) };
}

/// Мир, который ждёт второго нажатия «Удалить».
#[derive(Resource, Default)]
struct Confirm(Option<String>);

#[derive(Resource)]
struct MenuAssets {
    fonts: Fonts,
    title: Handle<Image>,
    /// Надпись DEMO под логотипом.
    demo: Handle<Image>,
    /// Картинки режимов: выживание, креатив, хардкор.
    modes: [Handle<Image>; 3],
}

#[derive(Component)]
struct MenuRoot;

#[derive(Component)]
struct Pill;

#[derive(Component, Clone, PartialEq, Debug)]
enum Act {
    Play,
    Continue,
    Settings,
    Quit,
    Back,
    NewWorld,
    Load(String),
    Delete(String),
    Resume,
    SaveNow,
    ToTitle,
    Sens(i32),
    Shake(i32),
    Sound(i32),
    /// Общая громкость и музыка.
    Master(i32),
    Music(i32),
    /// Размер пикселя −/+.
    Pixel(i32),
    Vsync,
    InvertY,
    /// Субтитры звуков.
    Subtitles,
    /// Язык интерфейса.
    Lang(crate::lang::Lang),
    /// Индикатор взаимодействия: true — экранный, false — над предметом.
    PromptScreen(bool),
    /// Раздел настроек: 0 графика, 1 звук, 2 управление, 3 разное.
    Tab(u8),
    /// Переназначить клавишу: 0 обмен рук, 1 вторая рука.
    Rebind(u8),
    AutoSave,
    AutoReplace,
    Fullscreen,
    Discord,
    /// Окно скина (`net::skin_editor`) — по значку «Твой цвет».
    Skin,
    /// Окно выбора лица — кнопка «:)» слева от значка.
    Face,
    Arm,
    DeathEsc,
    /// Миникарта: 0 вкл, 1 форма, 2 поворот, 3 размер.
    Minimap(u8),
    Focus(Field),
    Mode(crate::rules::Mode),
    Bonus,
    Difficulty(u8),
    Cheats,
    WorldKind(u8),
    Water(u8),
    StartTime(u8),
    Kit(u8),
    Create,
    /// Тестовый мир (`testworld`).
    TestWorld,
    /// Мир патча (`patchworld`).
    PatchWorld,
    /// Открыть «Сторонние миры».
    Remote,
    /// «Сторонние миры»: true — локальная сеть, false — по адресу.
    RemoteTab(bool),
    /// Подключиться по введённому адресу.
    JoinAddress,
    /// Подключиться к найденному в локальной сети миру.
    JoinLan(String),
    /// Отменить подключение.
    CancelJoin,
    /// Пауза: страница «Сетевая игра» (true — открыть, false — назад к паузе).
    NetPage(bool),
    /// Открыть мир для сети: false — локальная сеть, true — через playit.gg.
    Host(bool),
    /// Закрыть мир для сети / отключиться.
    StopNet,
    /// Вставить текст из буфера обмена в поле.
    Paste(Field),
    /// playit.gg: открыть страницу загрузки, запустить агент, проверить туннель.
    PlayitDownload,
    PlayitLaunch,
    PlayitCheck,
}

const PILL_BORDER: Color = Color::srgba(0.70, 0.93, 1.0, 0.95);

pub struct MenuPlugin;

impl Plugin for MenuPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MenuDirty>()
            .init_resource::<MenuMsg>()
            .init_resource::<Confirm>()
            .init_resource::<Form>()
            .init_resource::<SettingsScroll>()
            .init_resource::<NetUi>()
            // DREAMORE_TAB=0..3 — сразу открыть раздел настроек (для снимков).
            .insert_resource(SettingsUi { tab: std::env::var("DREAMORE_TAB").ok().and_then(|v| v.parse().ok()).unwrap_or(0u8).min(4), rebind: None })
            .insert_resource(Prev(Screen::Main))
            .add_systems(Startup, setup)
            .add_systems(
                Update,
                (focus_pause, rebind_key, esc_key, typing, clicks, lan_search, swallow_resume_click, hover, rebuild, settings_wheel, menu_camera, free_cursor, apply_pixel).chain(),
            )
            .add_systems(PreUpdate, swallow_resume_click.after(bevy::input::InputSystems));
    }
}

fn setup(
    mut commands: Commands,
    fonts: Res<Fonts>,
    assets: Res<AssetServer>,
    screen: Res<Screen>,
    mut cycle: ResMut<crate::sky::DayCycle>,
    mut images: ResMut<Assets<Image>>,
) {
    let modes = std::array::from_fn(|k| images.add(mode_art(k)));
    let title = assets
        .load_builder()
        .with_settings(|s: &mut ImageLoaderSettings| {
            s.sampler = ImageSampler::linear();
        })
        .load("title.png");
    let demo = assets.load("demo.png");
    commands.insert_resource(MenuAssets {
        fonts: fonts.clone(),
        title,
        demo,
        modes,
    });
    // Меню на фоне дневного моря.
    if *screen == Screen::Main {
        cycle.time = 520.0;
    }
}

// ---------- Кнопки и клавиши ----------

#[allow(clippy::too_many_arguments)]
fn clicks(
    mouse: Res<ButtonInput<MouseButton>>,
    q: Query<(&RelativeCursorPosition, &Act)>,
    mut screen: ResMut<Screen>,
    mut prev: ResMut<Prev>,
    mut cmd: ResMut<Cmd>,
    mut settings: ResMut<Settings>,
    mut confirm: ResMut<Confirm>,
    mut dirty: ResMut<MenuDirty>,
    mut msg: ResMut<MenuMsg>,
    mut captured: ResMut<MouseCaptured>,
    mut form: ResMut<Form>,
    mut window: Query<&mut Window, With<PrimaryWindow>>,
    mut ui: ResMut<SettingsUi>,
    mut scroll: ResMut<SettingsScroll>,
    (mut net_ui, mut req, mut clip, mut probe): (ResMut<NetUi>, ResMut<crate::net::Request>, Option<ResMut<bevy::clipboard::Clipboard>>, MessageWriter<crate::net::playit::ProbePlayit>),
) {
    // Окно скина поверх меню забирает клики себе.
    if !mouse.just_pressed(MouseButton::Left) || crate::net::skin_editor::is_open() {
        return;
    }
    // Клик мимо, пока клавиша ждёт нажатия, — отмена.
    if ui.rebind.is_some() && !q.iter().any(|(c, a)| c.cursor_over() && matches!(a, Act::Rebind(_))) {
        ui.rebind = None;
        dirty.0 = true;
    }
    // Клик мимо поля ввода снимает с него фокус.
    if form.focus.is_some() && !q.iter().any(|(c, a)| c.cursor_over() && matches!(a, Act::Focus(_) | Act::Paste(_))) {
        form.focus = None;
        dirty.0 = true;
    }
    // Одна кнопка за клик: кнопки перестраиваются после него.
    if let Some((_, act)) = q.iter().find(|(c, _)| c.cursor_over()) {
        match act {
            Act::Play => *screen = Screen::Worlds,
            Act::Remote => {
                *screen = Screen::Remote;
                form.focus = (!net_ui.local).then_some(Field::Address);
            }
            Act::RemoteTab(local) => {
                net_ui.local = *local;
                form.focus = (!local).then_some(Field::Address);
                dirty.0 = true;
            }
            Act::JoinAddress => {
                let addr = net_ui.address.trim().to_string();
                if !addr.is_empty() {
                    store_text("last_address.txt", &addr);
                    req.0.push(crate::net::Req::Join(addr));
                    form.focus = None;
                }
                dirty.0 = true;
            }
            Act::JoinLan(addr) => {
                req.0.push(crate::net::Req::Join(addr.clone()));
                dirty.0 = true;
            }
            Act::CancelJoin | Act::StopNet => {
                req.0.push(crate::net::Req::Leave);
                net_ui.playit_mode = false;
                dirty.0 = true;
            }
            Act::NetPage(open) => {
                net_ui.pause_page = *open;
                form.focus = None;
                dirty.0 = true;
            }
            Act::Host(playit) => {
                req.0.push(crate::net::Req::Host(crate::net::host_port()));
                net_ui.playit_mode = *playit;
                dirty.0 = true;
            }
            Act::PlayitDownload => crate::net::playit::open_download_page(),
            Act::PlayitLaunch => {
                net_ui.playit_error = crate::net::playit::launch_agent().err();
                dirty.0 = true;
            }
            Act::PlayitCheck => {
                form.focus = None;
                probe.write(crate::net::playit::ProbePlayit(net_ui.playit.trim().to_string()));
                dirty.0 = true;
            }
            Act::Paste(field) => {
                if let Some(Ok(text)) = clip.as_mut().and_then(|c| c.fetch_text().poll_result()) {
                    let line: String = text.lines().next().unwrap_or("").trim().chars().filter(|c| !c.is_control()).take(80).collect();
                    match field {
                        Field::Address => net_ui.address = line,
                        Field::Playit => net_ui.playit = line,
                        _ => {}
                    }
                }
                form.focus = Some(*field);
                dirty.0 = true;
            }
            Act::Continue => {
                if let Some(id) = save::last_id() {
                    cmd.0 = Some(Command::Load(id));
                }
            }
            Act::Settings => {
                prev.0 = *screen;
                *screen = Screen::Settings;
            }
            Act::Quit => cmd.0 = Some(Command::Quit),
            Act::Back => {
                *screen = if *screen == Screen::Settings && prev.0 == Screen::Pause {
                    Screen::Pause
                } else if *screen == Screen::Create {
                    Screen::Worlds
                } else {
                    Screen::Main
                };
                confirm.0 = None;
            }
            Act::NewWorld => {
                form.world = NewWorld {
                    name: Meta::numbered(0).name,
                    water: 1,
                    start: 1,
                    rules: crate::rules::Rules { cheats: false, ..default() },
                    ..default()
                };
                form.focus = Some(Field::Name);
                *screen = Screen::Create;
            }
            Act::Focus(f) => {
                form.focus = Some(*f);
                dirty.0 = true;
            }
            Act::Mode(m) => {
                let r = &mut form.world.rules;
                // Читы по умолчанию: в креативе есть, в хардкоре нет.
                if r.mode != *m {
                    r.mode = *m;
                    r.cheats = r.creative();
                    r.bonus = !r.hardcore();
                    if r.hardcore() {
                        r.difficulty = r.difficulty.max(1);
                    }
                }
                form.world.kit = u8::from(!form.world.rules.bonus);
                dirty.0 = true;
            }
            Act::Bonus => {
                form.world.rules.bonus = !form.world.rules.bonus;
                dirty.0 = true;
            }
            Act::Difficulty(d) => {
                form.world.rules.difficulty = *d;
                dirty.0 = true;
            }
            Act::Cheats => {
                form.world.rules.cheats = !form.world.rules.cheats;
                dirty.0 = true;
            }
            Act::WorldKind(k) => {
                form.world.rules.kind = *k;
                dirty.0 = true;
            }
            Act::Water(k) => {
                form.world.water = *k;
                dirty.0 = true;
            }
            Act::StartTime(k) => {
                form.world.start = *k;
                dirty.0 = true;
            }
            Act::Kit(k) => {
                form.world.kit = *k;
                dirty.0 = true;
            }
            Act::Create => cmd.0 = Some(Command::Create(form.world.clone())),
            Act::TestWorld => cmd.0 = Some(Command::Test),
            Act::PatchWorld => cmd.0 = Some(Command::Patch),
            Act::Load(id) => cmd.0 = Some(Command::Load(id.clone())),
            Act::Delete(id) => {
                if confirm.0.as_deref() == Some(id.as_str()) {
                    cmd.0 = Some(Command::Delete(id.clone()));
                    confirm.0 = None;
                } else {
                    confirm.0 = Some(id.clone());
                    dirty.0 = true;
                }
            }
            Act::Resume => {
                *screen = Screen::Playing;
                captured.0 = true;
            }
            Act::SaveNow => cmd.0 = Some(Command::SaveNow),
            Act::ToTitle => cmd.0 = Some(Command::ToTitle),
            Act::Tab(t) => {
                if ui.tab != *t {
                    ui.tab = *t;
                    ui.rebind = None;
                    scroll.0 = 0.0;
                    dirty.0 = true;
                }
            }
            Act::Rebind(k) => {
                ui.rebind = if ui.rebind == Some(*k) { None } else { Some(*k) };
                dirty.0 = true;
            }
            Act::Master(d) => {
                settings.master = (settings.master as i32 + d * 10).clamp(0, 100) as u32;
                settings.store();
                dirty.0 = true;
            }
            Act::Music(d) => {
                settings.music = (settings.music as i32 + d * 10).clamp(0, 100) as u32;
                settings.store();
                dirty.0 = true;
            }
            Act::Pixel(d) => {
                settings.pixel = (settings.pixel as i32 + d).clamp(1, 4) as u32;
                settings.store();
                dirty.0 = true;
            }
            Act::Vsync => {
                settings.vsync = !settings.vsync;
                if let Ok(mut w) = window.single_mut() {
                    w.present_mode = if settings.vsync { bevy::window::PresentMode::AutoVsync } else { bevy::window::PresentMode::AutoNoVsync };
                }
                settings.store();
                dirty.0 = true;
            }
            Act::InvertY => {
                settings.invert_y = !settings.invert_y;
                settings.store();
                dirty.0 = true;
            }
            Act::Lang(l) => {
                settings.lang = *l;
                crate::lang::set(*l);
                settings.store();
                dirty.0 = true;
            }
            Act::Subtitles => {
                settings.subtitles = !settings.subtitles;
                settings.store();
                dirty.0 = true;
            }
            Act::PromptScreen(on) => {
                settings.prompt_screen = *on;
                settings.store();
                dirty.0 = true;
            }
            Act::Sound(d) => {
                settings.sound = (settings.sound as i32 + d * 10).clamp(0, 100) as u32;
                settings.store();
                dirty.0 = true;
            }
            Act::Shake(d) => {
                settings.camera_shake = (settings.camera_shake as i32 + d * 10).clamp(0, 100) as u32;
                settings.store();
                dirty.0 = true;
            }
            Act::Sens(d) => {
                settings.sensitivity = (settings.sensitivity + *d as f32 * 0.1).clamp(0.2, 4.0);
                settings.sensitivity = (settings.sensitivity * 10.0).round() / 10.0;
                settings.store();
                dirty.0 = true;
            }
            Act::Fullscreen => {
                let full = settings.window != crate::save::WindowState::Fullscreen;
                if let Ok(mut w) = window.single_mut() {
                    crate::window_mode::set_fullscreen(&mut w, full);
                }
                settings.window = if full { crate::save::WindowState::Fullscreen } else { crate::save::WindowState::Windowed };
                settings.store();
                dirty.0 = true;
            }
            Act::Skin => crate::net::skin_editor::request_open(),
            Act::Face => crate::net::skin_editor::request_faces(),
            Act::Discord => {
                settings.discord = !settings.discord;
                settings.store();
                dirty.0 = true;
            }
            Act::AutoReplace => {
                settings.auto_replace = !settings.auto_replace;
                settings.store();
                dirty.0 = true;
            }
            Act::AutoSave => {
                settings.autosave = !settings.autosave;
                settings.store();
                dirty.0 = true;
            }
            Act::DeathEsc => {
                settings.death_esc_quits = !settings.death_esc_quits;
                settings.store();
                dirty.0 = true;
            }
            Act::Minimap(k) => {
                match k {
                    0 => settings.minimap_enabled = !settings.minimap_enabled,
                    1 => settings.minimap_round = !settings.minimap_round,
                    2 => settings.minimap_rotate = !settings.minimap_rotate,
                    _ => settings.minimap_scale = (settings.minimap_scale + 1) % 5,
                }
                settings.store();
                dirty.0 = true;
            }
            Act::Arm => {
                settings.show_arm = !settings.show_arm;
                settings.store();
                dirty.0 = true;
            }
        }
        if *act != Act::SaveNow {
            msg.0.clear();
        }
    }
}

/// Esc: в игре — пауза, в паузе — обратно в игру, в подменю — назад.
/// Окно потеряло фокус (Win, Alt+Tab, клик в другое окно) — открыть меню паузы, как по Esc.
fn focus_pause(
    mut focus: MessageReader<bevy::window::WindowFocused>,
    mut screen: ResMut<Screen>,
    mut msg: ResMut<MenuMsg>,
    death: Res<crate::death_system::DeathState>,
) {
    let lost = focus.read().any(|f| !f.focused);
    if lost && !death.blocks_pause() && *screen == Screen::Playing && !crate::shot::offscreen() {
        msg.0.clear();
        *screen = Screen::Pause;
    }
}

/// Если в прошлом кадре был открыт чат или инвентарь, Esc закрыл их, а не открывает паузу.
#[allow(clippy::too_many_arguments)]
fn esc_key(
    keys: Res<ButtonInput<KeyCode>>,
    chat: Res<ChatState>,
    inv: Res<InventoryUi>,
    mut screen: ResMut<Screen>,
    prev: Res<Prev>,
    mut captured: ResMut<MouseCaptured>,
    mut msg: ResMut<MenuMsg>,
    death: Res<crate::death_system::DeathState>,
    mut was_open: Local<bool>,
    mut net_ui: ResMut<NetUi>,
) {
    let blocked = *was_open || chat.open || inv.open;
    *was_open = chat.open || inv.open;
    // В титрах финала Esc — пропуск титров, а не пауза.
    // Esc в окне скина закрывает только его.
    if !keys.just_pressed(KeyCode::Escape) || crate::shot::active() || crate::sector::ending::playing() || crate::net::skin_editor::is_open() {
        return;
    }
    match *screen {
        Screen::Playing if !blocked && !death.blocks_pause() => {
            msg.0.clear();
            *screen = Screen::Pause;
        }
        Screen::Pause if net_ui.pause_page => net_ui.pause_page = false,
        Screen::Pause => {
            *screen = Screen::Playing;
            captured.0 = true;
        }
        Screen::Settings if prev.0 == Screen::Pause => *screen = Screen::Pause,
        Screen::Create => *screen = Screen::Worlds,
        Screen::Worlds | Screen::Settings | Screen::Remote => *screen = Screen::Main,
        _ => {}
    }
}

/// Переназначение клавиши: следующая нажатая буква. Esc — отмена (и не закрывает настройки).
fn rebind_key(
    mut keys_in: MessageReader<KeyboardInput>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    screen: Res<Screen>,
    mut ui: ResMut<SettingsUi>,
    mut settings: ResMut<Settings>,
    mut dirty: ResMut<MenuDirty>,
) {
    let events: Vec<KeyboardInput> = keys_in.read().cloned().collect();
    let Some(which) = ui.rebind else {
        return;
    };
    if *screen != Screen::Settings {
        ui.rebind = None;
        return;
    }
    for ev in events {
        if ev.state != ButtonState::Pressed {
            continue;
        }
        if ev.key_code == KeyCode::Escape {
            keys.clear_just_pressed(KeyCode::Escape);
            ui.rebind = None;
            dirty.0 = true;
            return;
        }
        // Только буквы: так клавиша пишется в файл настроек.
        // Буквы, занятые другими действиями, пропускаются: окно ждёт другую.
        let Some(code) = crate::qol::offhand::key_from(&crate::qol::offhand::key_letter(ev.key_code)).filter(|k| crate::qol::offhand::bindable(*k)) else {
            continue;
        };
        let (mine, other) = if which == 0 { (settings.key_swap, settings.key_offuse) } else { (settings.key_offuse, settings.key_swap) };
        // Занята второй настройкой — поменять местами.
        let other = if other == code { mine } else { other };
        if which == 0 {
            (settings.key_swap, settings.key_offuse) = (code, other);
        } else {
            (settings.key_offuse, settings.key_swap) = (code, other);
        }
        settings.store();
        ui.rebind = None;
        dirty.0 = true;
        return;
    }
}

/// Печать в поле окна создания мира: буквы, Backspace, Tab — следующее поле, Enter — создать.
#[allow(clippy::too_many_arguments)]
fn typing(
    mut keys: MessageReader<KeyboardInput>,
    screen: Res<Screen>,
    mut form: ResMut<Form>,
    mut dirty: ResMut<MenuDirty>,
    mut cmd: ResMut<Cmd>,
    mut net_ui: ResMut<NetUi>,
    mut req: ResMut<crate::net::Request>,
    (held, mut clip): (Res<ButtonInput<KeyCode>>, Option<ResMut<bevy::clipboard::Clipboard>>),
) {
    let events: Vec<KeyboardInput> = keys.read().cloned().collect();
    if !matches!(*screen, Screen::Create | Screen::Remote | Screen::Settings | Screen::Pause) {
        return;
    }
    let ctrl = held.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    for ev in events {
        if ev.state != ButtonState::Pressed {
            continue;
        }
        let Some(field) = form.focus else {
            if ev.logical_key == Key::Enter && *screen == Screen::Create {
                cmd.0 = Some(Command::Create(form.world.clone()));
            }
            continue;
        };
        let net_field = matches!(field, Field::Address | Field::Nick | Field::Playit);
        let ui = &mut *net_ui;
        let (text, max) = match field {
            Field::Name => (&mut form.world.name, 32),
            Field::Seed => (&mut form.world.seed, 20),
            Field::Address => (&mut ui.address, 80),
            Field::Nick => (&mut ui.nick, crate::net::wire::MAX_NICK),
            Field::Playit => (&mut ui.playit, 80),
        };
        // Ctrl+V — по месту клавиши, при любой раскладке.
        if ctrl {
            if ev.key_code == KeyCode::KeyV
                && let Some(Ok(t)) = clip.as_mut().and_then(|c| c.fetch_text().poll_result())
            {
                for c in t.lines().next().unwrap_or("").trim().chars().filter(|c| !c.is_control()) {
                    if text.chars().count() < max {
                        text.push(c);
                    }
                }
                dirty.0 = true;
            }
            continue;
        }
        if net_field && ev.logical_key == Key::Enter {
            match field {
                Field::Address if !ui.address.trim().is_empty() => {
                    store_text("last_address.txt", &ui.address);
                    req.0.push(crate::net::Req::Join(ui.address.trim().to_string()));
                }
                _ => {}
            }
            form.focus = None;
            dirty.0 = true;
            continue;
        }
        if net_field && ev.logical_key == Key::Tab {
            continue;
        }
        match &ev.logical_key {
            Key::Character(s) => {
                for c in s.chars().filter(|c| !c.is_control()) {
                    if text.chars().count() < max {
                        text.push(c);
                    }
                }
            }
            Key::Space if text.chars().count() < max => text.push(' '),
            Key::Backspace => {
                text.pop();
            }
            Key::Escape if net_field => {
                form.focus = None;
            }
            Key::Tab => form.focus = Some(if field == Field::Name { Field::Seed } else { Field::Name }),
            Key::Enter => {
                cmd.0 = Some(Command::Create(form.world.clone()));
            }
            _ => continue,
        }
        if field == Field::Nick {
            store_text("nickname.txt", &ui.nick);
        }
        dirty.0 = true;
    }
}

/// Кнопка под мышью светлее, чуть крупнее и выезжает вправо.
type HoverQuery<'a> = (Entity, &'a RelativeCursorPosition, &'a mut BackgroundGradient, &'a mut UiTransform, Has<Chosen>);

fn hover(
    mut q: Query<HoverQuery, With<Pill>>,
    mut was: Local<bevy::platform::collections::HashSet<Entity>>,
) {
    for (e, c, mut bg, mut tf, chosen) in &mut q {
        let on = c.cursor_over();
        if on == was.contains(&e) {
            continue;
        }
        if on {
            was.insert(e);
        } else {
            was.remove(&e);
        }
        *bg = if chosen && !on { chosen_bg() } else { pill_bg(on) };
        *tf = UiTransform {
            translation: Val2::px(if on { 8.0 } else { 0.0 }, 0.0),
            scale: Vec2::splat(if on { 1.03 } else { 1.0 }),
            ..default()
        };
    }
}

/// Мышь свободна, пока открыто меню или пауза.
fn free_cursor(screen: Res<Screen>, mut cursor: Query<&mut CursorOptions, With<PrimaryWindow>>) {
    if *screen == Screen::Playing || crate::shot::active() {
        return;
    }
    if let Ok(mut c) = cursor.single_mut()
        && (c.grab_mode != CursorGrabMode::None || !c.visible)
    {
        c.grab_mode = CursorGrabMode::None;
        c.visible = true;
    }
}

/// Размер пикселя из настроек — в пиксельный рендер (картинка подстроится сама).
/// /pixel N в чате — то же на ходу (проверка смены размера картинки).
fn apply_pixel(
    mut cmds: MessageReader<crate::chat::ChatCommand>,
    mut settings: ResMut<Settings>,
    mut px: ResMut<PixelSize>,
) {
    for c in cmds.read() {
        if let Some(n) = c.0.strip_prefix("pixel ").and_then(|v| v.trim().parse::<u32>().ok()) {
            settings.pixel = n.clamp(1, 4);
        }
    }
    if px.0 != settings.pixel {
        px.0 = settings.pixel;
    }
}

// ---------- Камера меню ----------

/// Точка на воде, откуда виден остров: глубокая вода, между ней и центром острова в основном море.
fn find_pose() -> (Vec3, f32) {
    let center = Vec2::new(0.5, 0.5);
    // Только настоящее море: ямы ниже уровня воды, отрезанные косой, сухие (вода туда не льётся).
    let depth = |p: Vec2| {
        if crate::water::is_sea(p.x, p.y) { WATER_Y - terrain::surface_y(p.x, p.y) } else { -1.0 }
    };
    // Оценка точки: сначала глубокая вода с сушей вдали, потом любая вода; суша — в самом конце.
    let mut best: Option<(f32, Vec2)> = None;
    for r in [70.0, 85.0, 100.0, 60.0, 120.0, 50.0, 140.0, 165.0, 190.0, 215.0, 40.0] {
        // Хорошая точка на более близком кольце — берём её, как раньше.
        if best.is_some_and(|(s, _)| s >= 2.0) {
            break;
        }
        for k in 0..32 {
            let a = k as f32 / 32.0 * std::f32::consts::TAU;
            let p = center + Vec2::from_angle(a) * r;
            if p.abs().max_element() > 230.0 {
                continue;
            }
            let dp = depth(p);
            // Доля моря на пути к острову: хочется воды на переднем плане и суши вдали.
            let water = (1..20)
                .filter(|i| depth(p.lerp(center, *i as f32 / 20.0)) > 0.0)
                .count() as f32
                / 19.0;
            let score = if dp >= 2.5 && water > 0.5 && water < 0.95 {
                2.0 + water
            } else if dp >= 1.2 {
                1.0 + dp.min(5.0) / 10.0
            } else {
                dp.min(0.0) / 100.0
            };
            if best.is_none_or(|(s, _)| score > s) {
                best = Some((score, p));
            }
        }
    }
    let p = best.map(|b| b.1).unwrap_or(center + Vec2::new(0.0, 60.0));
    let d = center - p;
    // Камера никогда не уходит под землю: на суше встаём на поверхность.
    let y = (WATER_Y - 1.0).max(terrain::surface_y(p.x, p.y) + 0.1);
    (Vec3::new(p.x, y, p.y), (-d.x).atan2(-d.y))
}

fn menu_camera(
    time: Res<Time>,
    screen: Res<Screen>,
    prev: Res<Prev>,
    mut pose: Local<Option<(u32, Vec3, f32)>>,
    mut player: Query<(&mut Player, &mut Transform), Without<PlayerCamera>>,
    mut camera: Query<&mut Transform, With<PlayerCamera>>,
) {
    // Настройки из паузы — мы всё ещё в мире: игрока не трогаем.
    let in_world = *screen == Screen::Settings && prev.0 == Screen::Pause;
    if in_world || matches!(*screen, Screen::Playing | Screen::Pause) {
        return;
    }
    // Вид запоминается для своего мира: после смены мира ищем заново.
    let seed = terrain::world_seed();
    if pose.is_none_or(|p| p.0 != seed) {
        let (at, yaw) = find_pose();
        info!(
            "вид меню: {at:?}, yaw {:.0}°, глубина {:.1} м",
            yaw.to_degrees(),
            WATER_Y - terrain::surface_y(at.x, at.z)
        );
        *pose = Some((seed, at, yaw));
    }
    let Some((_, at, yaw0)) = *pose else {
        return;
    };
    let (Ok((mut p, mut tf)), Ok(mut ctf)) = (player.single_mut(), camera.single_mut()) else {
        return;
    };
    let t = time.elapsed_secs();
    p.velocity = Vec3::ZERO;
    // Медленно осматриваемся и покачиваемся на волне.
    p.yaw = yaw0 + (t * 0.05).sin() * 0.22;
    p.pitch = -0.06 + (t * 0.4).sin() * 0.01;
    tf.translation = at + Vec3::Y * (t * 0.9).sin() * 0.05;
    tf.rotation = Quat::from_rotation_y(p.yaw);
    ctf.rotation = Quat::from_rotation_x(p.pitch);
}

// ---------- Построение экранов ----------

/// Сетевое для перестройки меню.
type NetView<'w, 's> = (
    Res<'w, crate::net::Net>,
    Res<'w, crate::net::Peers>,
    Res<'w, NetUi>,
    Local<'s, String>,
    Res<'w, crate::net::discovery::LanWorlds>,
    Res<'w, crate::net::playit::PlayitCheck>,
);

#[allow(clippy::too_many_arguments)]
fn rebuild(
    mut commands: Commands,
    screen: Res<Screen>,
    mut dirty: ResMut<MenuDirty>,
    assets: Option<Res<MenuAssets>>,
    settings: Res<Settings>,
    confirm: Res<Confirm>,
    form: Res<Form>,
    msg: Res<MenuMsg>,
    slot: Res<Slot>,
    roots: Query<Entity, With<MenuRoot>>,
    scroll: Res<SettingsScroll>,
    ui: Res<SettingsUi>,
    mut last: Local<Option<Screen>>,
    mut last_msg: Local<String>,
    (net, peers, net_ui, mut last_net, lan, check): NetView,
    my_skin: Res<crate::net::look::MySkin>,
) {
    let Some(assets) = assets else {
        return;
    };
    // Сетевые окна перестраиваются, когда меняется сеть.
    let net_now = if matches!(*screen, Screen::Main | Screen::Remote | Screen::Pause) {
        let lan: Vec<_> = lan.found.iter().map(|w| (&w.addr, &w.nick, &w.world, w.version_ok)).collect();
        let agent = net_ui.pause_page && net_ui.playit_mode && crate::net::playit::agent_running_cached();
        format!("{:?}|{}|{}|{lan:?}|{:?}|{:?}|{agent}", net.status, peers.list.len(), net_ui.pause_page, check.state, net_ui.playit_error)
    } else {
        String::new()
    };
    let changed = *last != Some(*screen) || dirty.0 || *last_msg != msg.0 || *last_net != net_now;
    if !changed {
        return;
    }
    *last_net = net_now;
    *last = Some(*screen);
    dirty.0 = false;
    last_msg.clone_from(&msg.0);
    for e in &roots {
        commands.entity(e).despawn();
    }
    let f = &assets.fonts;
    match *screen {
        Screen::Playing => {}
        Screen::Main => main_screen(&mut commands, &assets, &net.status),
        Screen::Remote => remote_screen(&mut commands, f, &net.status, &net_ui, form.focus, &lan),
        Screen::Worlds => worlds_screen(&mut commands, f, confirm.0.as_deref()),
        Screen::Create => create_screen(&mut commands, &assets, &form),
        Screen::Settings => settings_screen(&mut commands, f, &settings, scroll.0, &ui, &net_ui, form.focus, my_skin.0),
        Screen::Pause if net_ui.pause_page => net_page(&mut commands, f, &net.status, &peers, &net_ui, form.focus, &check),
        Screen::Pause => pause_screen(&mut commands, f, &msg.0, slot.0.as_ref(), &net.status),
    }
}

fn tfont(f: &Fonts, size: f32) -> TextFont {
    f.text(size)
}

fn shadow() -> TextShadow {
    TextShadow {
        offset: Vec2::new(2.0, 3.0),
        color: Color::srgba(0.0, 0.04, 0.16, 0.85),
    }
}

fn text(b: &mut ChildSpawnerCommands, f: &Fonts, s: impl Into<String>, size: f32, color: Color) {
    b.spawn((Text::new(crate::lang::tr(&s.into())), tfont(f, size), TextColor(color), shadow()));
}

/// Градиент кнопки: светлый верх, насыщенная середина, глубокий низ. Под мышью — светлее.
fn pill_bg(hover: bool) -> BackgroundGradient {
    if hover {
        vertical(&[
            Color::srgb(0.72, 0.95, 1.0),
            Color::srgb(0.26, 0.68, 1.0),
            Color::srgb(0.08, 0.36, 0.90),
        ])
    } else {
        vertical(&[
            Color::srgba(0.42, 0.80, 1.0, 0.95),
            Color::srgba(0.10, 0.46, 0.96, 0.92),
            Color::srgba(0.04, 0.20, 0.62, 0.92),
        ])
    }
}

/// Фон карточек и окон.
fn card_bg() -> BackgroundGradient {
    vertical(&[
        Color::srgba(0.16, 0.54, 1.0, 0.88),
        Color::srgba(0.06, 0.32, 0.82, 0.88),
        Color::srgba(0.03, 0.17, 0.52, 0.92),
    ])
}

/// Фон строк внутри окон: тёмное стекло.
fn row_bg() -> BackgroundGradient {
    horizontal(&[
        Color::srgba(0.01, 0.05, 0.16, 0.62),
        Color::srgba(0.02, 0.10, 0.28, 0.45),
    ])
}

const NAVY: Color = Color::srgb(0.02, 0.07, 0.22);

/// Блик сверху кнопки: полупрозрачная белая полоса, тающая книзу.
fn gloss(b: &mut ChildSpawnerCommands, radius: f32) {
    b.spawn((
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(radius * 0.5),
            right: Val::Px(radius * 0.5),
            top: Val::Px(3.0),
            height: Val::Percent(42.0),
            border_radius: BorderRadius::all(Val::Px(radius)),
            ..default()
        },
        vertical(&[Color::srgba(1.0, 1.0, 1.0, 0.42), Color::srgba(1.0, 1.0, 1.0, 0.0)]),
    ));
}

/// Значок в кружке кнопки.
fn icon_of(act: &Act) -> &'static str {
    match act {
        Act::Play | Act::Continue | Act::Resume => "▶",
        Act::Settings => "⚙",
        Act::Quit => "✕",
        Act::Back | Act::NetPage(false) => "↩",
        Act::Remote | Act::JoinAddress | Act::NetPage(true) | Act::Host(_) => "▶",
        Act::StopNet | Act::CancelJoin => "✕",
        Act::NewWorld | Act::Create => "✚",
        Act::SaveNow => "✔",
        Act::ToTitle => "⌂",
        _ => "•",
    }
}

/// Большая кнопка-пилюля: градиент, белая кромка, тёмная обводка, блик, кружок со значком и надпись.
fn pill(b: &mut ChildSpawnerCommands, f: &Fonts, label: &str, act: Act, width: f32) {
    let icon = icon_of(&act);
    b.spawn((
        Pill,
        act,
        RelativeCursorPosition::default(),
        Node {
            width: Val::Px(width),
            height: Val::Px(62.0),
            align_items: AlignItems::Center,
            padding: UiRect::left(Val::Px(6.0)),
            column_gap: Val::Px(16.0),
            border: UiRect::all(Val::Px(3.0)),
            border_radius: BorderRadius::all(Val::Px(31.0)),
            ..default()
        },
        pill_bg(false),
        BorderColor::all(Color::srgba(0.85, 0.97, 1.0, 0.95)),
        Outline::new(Val::Px(2.5), Val::Px(0.0), NAVY),
        UiTransform::default(),
    ))
    .with_children(|p| {
        gloss(p, 28.0);
        p.spawn((
            Node {
                width: Val::Px(46.0),
                height: Val::Px(46.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                border: UiRect::all(Val::Px(3.0)),
                border_radius: BorderRadius::all(Val::Percent(50.0)),
                ..default()
            },
            vertical(&[Color::srgb(0.62, 0.97, 1.0), Color::srgb(0.06, 0.36, 0.86)]),
            BorderColor::all(Color::WHITE),
            Outline::new(Val::Px(1.5), Val::Px(0.0), NAVY),
        ))
        .with_children(|c| {
            c.spawn((
                Text::new(icon),
                TextFont {
                    font: f.symbol.clone().into(),
                    font_size: 22.0.into(),
                    ..default()
                },
                TextColor(Color::WHITE),
                shadow(),
            ));
        });
        p.spawn((Text::new(crate::lang::tr(label)), tfont(f, 28.0), TextColor(Color::WHITE), shadow()));
    });
}

/// Маленькая кнопка без кружка.
fn small(b: &mut ChildSpawnerCommands, f: &Fonts, label: &str, act: Act, width: f32) {
    b.spawn((
        Pill,
        act,
        RelativeCursorPosition::default(),
        Node {
            width: Val::Px(width),
            height: Val::Px(42.0),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            border: UiRect::all(Val::Px(2.0)),
            border_radius: BorderRadius::all(Val::Px(21.0)),
            ..default()
        },
        pill_bg(false),
        BorderColor::all(Color::srgba(0.85, 0.97, 1.0, 0.95)),
        Outline::new(Val::Px(2.0), Val::Px(0.0), NAVY),
        UiTransform::default(),
    ))
    .with_children(|p| {
        gloss(p, 18.0);
        p.spawn((Text::new(crate::lang::tr(label)), tfont(f, 19.0), TextColor(Color::WHITE), shadow()));
    });
}

/// Золотой фон выбранного варианта.
fn chosen_bg() -> BackgroundGradient {
    vertical(&[Color::srgb(1.0, 0.92, 0.55), Color::srgb(0.98, 0.70, 0.18), Color::srgb(0.78, 0.44, 0.06)])
}

/// Кнопка-вариант: выбранная золотая.
fn choice(b: &mut ChildSpawnerCommands, f: &Fonts, label: &str, act: Act, width: f32, on: bool) {
    let mut e = b.spawn((
        Pill,
        act,
        RelativeCursorPosition::default(),
        Node {
            width: Val::Px(width),
            height: Val::Px(38.0),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            border: UiRect::all(Val::Px(2.0)),
            border_radius: BorderRadius::all(Val::Px(19.0)),
            ..default()
        },
        if on { chosen_bg() } else { pill_bg(false) },
        BorderColor::all(if on { Color::srgb(1.0, 0.97, 0.80) } else { Color::srgba(0.85, 0.97, 1.0, 0.95) }),
        Outline::new(Val::Px(2.0), Val::Px(0.0), NAVY),
        UiTransform::default(),
    ));
    if on {
        e.insert(Chosen);
    }
    e.with_children(|p| {
        gloss(p, 16.0);
        p.spawn((Text::new(crate::lang::tr(label)), tfont(f, 18.0), TextColor(Color::WHITE), shadow()));
    });
}

fn full<'a>(commands: &'a mut Commands, dim: f32) -> EntityCommands<'a> {
    commands.spawn((
        MenuRoot,
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        BackgroundColor(Color::srgba(0.0, 0.03, 0.1, dim)),
        GlobalZIndex(30),
    ))
}

fn panel_node(width: f32) -> (Node, BackgroundGradient, BorderColor, Outline) {
    (
        Node {
            width: Val::Px(width),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            row_gap: Val::Px(14.0),
            padding: UiRect::all(Val::Px(26.0)),
            border: UiRect::all(Val::Px(3.0)),
            border_radius: BorderRadius::all(Val::Px(22.0)),
            ..default()
        },
        card_bg(),
        BorderColor::all(PILL_BORDER),
        Outline::new(Val::Px(2.5), Val::Px(0.0), NAVY),
    )
}

/// «1 ч 20 мин», «12 мин».
fn playtime(secs: f32) -> String {
    let m = (secs / 60.0) as u32;
    if m >= 60 {
        format!("{} ч {} мин", m / 60, m % 60)
    } else {
        format!("{m} мин")
    }
}

/// «5 мин назад», «вчера», «3 дн. назад».
fn ago(saved: u64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(saved);
    let s = now.saturating_sub(saved);
    match s {
        0..60 => "только что".into(),
        60..3600 => format!("{} мин назад", s / 60),
        3600..86400 => format!("{} ч назад", s / 3600),
        86400..172800 => "вчера".into(),
        _ => format!("{} дн. назад", s / 86400),
    }
}

fn main_screen(commands: &mut Commands, assets: &MenuAssets, net: &crate::net::Status) {
    let f = &assets.fonts;
    let last = save::last_id().and_then(|id| save::read_meta(&id));
    commands
        .spawn((
            MenuRoot,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
            GlobalZIndex(30),
        ))
        .with_children(|root| {
            // Лёгкое затемнение снизу, чтобы кнопки читались на ярком море.
            root.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(0.0),
                    bottom: Val::Px(0.0),
                    width: Val::Percent(100.0),
                    height: Val::Percent(48.0),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.0, 0.04, 0.14, 0.28)),
            ));
            // Заголовок.
            root.spawn(Node {
                position_type: PositionType::Absolute,
                top: Val::Percent(4.0),
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                ..default()
            })
            .with_children(|row| {
                row.spawn((
                    ImageNode::new(assets.title.clone()),
                    Node {
                        width: Val::Vw(64.0),
                        aspect_ratio: Some(1818.0 / 516.0),
                        ..default()
                    },
                ));
                // DEMO под логотипом (`assets/demo.png`, рисует `tools/demo_title.py`, со своим отражением, как у логотипа), поверх отражения логотипа.
                row.spawn((
                    ImageNode::new(assets.demo.clone()),
                    Node {
                        width: Val::Vw(14.0),
                        aspect_ratio: Some(348.0 / 168.0),
                        margin: UiRect::top(Val::Vw(-6.5)),
                        ..default()
                    },
                ));
            });
            // Кнопки слева снизу.
            root.spawn(Node {
                position_type: PositionType::Absolute,
                left: Val::Percent(14.0),
                bottom: Val::Percent(8.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(14.0),
                ..default()
            })
            .with_children(|col| {
                pill(col, f, "Играть", Act::Play, 340.0);
                pill(col, f, "Сторонние миры", Act::Remote, 340.0);
                pill(col, f, "Настройки", Act::Settings, 340.0);
                pill(col, f, "Выход", Act::Quit, 340.0);
                // Почему отключило от чужого мира (хост закрыл мир, пропала связь).
                if let crate::net::Status::Failed(why) = net {
                    text(col, f, why.clone(), 16.0, FAIL);
                }
            });
            // Карточки справа.
            root.spawn(Node {
                position_type: PositionType::Absolute,
                right: Val::Percent(8.0),
                bottom: Val::Percent(8.0),
                width: Val::Px(470.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(14.0),
                ..default()
            })
            .with_children(|col| {
                let (_, bg, border, outline) = panel_node(470.0);
                col.spawn((
                    Node {
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(8.0),
                        padding: UiRect::all(Val::Px(18.0)),
                        border: UiRect::all(Val::Px(3.0)),
                        border_radius: BorderRadius::all(Val::Px(18.0)),
                        ..default()
                    },
                    bg,
                    border,
                    outline,
                ))
                .with_children(|c| match &last {
                    Some(m) => {
                        text(c, f, m.name.clone(), 24.0, Color::WHITE);
                        text(
                            c,
                            f,
                            format!("Время игры: {} · сохранено {}", playtime(m.playtime), ago(m.saved)),
                            16.0,
                            Color::srgb(0.85, 0.94, 1.0),
                        );
                        c.spawn(Node {
                            margin: UiRect::top(Val::Px(6.0)),
                            ..default()
                        })
                        .with_children(|r| small(r, f, "Продолжить", Act::Continue, 200.0));
                    }
                    None => {
                        text(c, f, "Добро пожаловать!", 28.0, Color::WHITE);
                        text(
                            c,
                            f,
                            "Миров пока нет. Нажми «Играть» и создай первый.",
                            16.0,
                            Color::srgb(0.85, 0.94, 1.0),
                        );
                    }
                });
                progress_card(col, f);
            });
            // Версия в углу.
            root.spawn((
                Text::new(concat!("Dreamore v", env!("CARGO_PKG_VERSION"))),
                tfont(f, 16.0),
                TextColor(Color::srgba(1.0, 1.0, 1.0, 0.75)),
                shadow(),
                Node {
                    position_type: PositionType::Absolute,
                    right: Val::Px(16.0),
                    top: Val::Px(12.0),
                    ..default()
                },
            ));
            // Автор музыки меню (music.rs).
            root.spawn((
                Text::new("Музыка: Creo — Marine Snow"),
                tfont(f, 14.0),
                TextColor(Color::srgba(1.0, 1.0, 1.0, 0.6)),
                shadow(),
                Node {
                    position_type: PositionType::Absolute,
                    right: Val::Px(16.0),
                    bottom: Val::Px(10.0),
                    ..default()
                },
            ));
        });
}

fn worlds_screen(commands: &mut Commands, f: &Fonts, confirm: Option<&str>) {
    // Мир патча — своя строка сверху (создаётся при первом входе), в общем списке его нет.
    let worlds: Vec<Meta> = save::list().into_iter().filter(|m| m.id != crate::patchworld::SAVE_ID).collect();
    full(commands, 0.35).with_children(|root| {
        root.spawn(panel_node(760.0)).with_children(|p| {
            text(p, f, "Миры", 34.0, Color::WHITE);
            // Мир патча — только в сборке для разработки (`dev`), игрокам он не нужен.
            if crate::DEV {
            p.spawn((
                Node {
                    width: Val::Percent(100.0),
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Center,
                    padding: UiRect::axes(Val::Px(16.0), Val::Px(10.0)),
                    border_radius: BorderRadius::all(Val::Px(14.0)),
                    ..default()
                },
                row_bg(),
            ))
            .with_children(|row| {
                row.spawn(Node { flex_direction: FlexDirection::Column, ..default() }).with_children(|c| {
                    text(c, f, "Мир патча", 22.0, Color::WHITE);
                    text(c, f, "Всё, что исправил Prerelease Patch · куски мира с ключом 1", 14.0, Color::srgb(0.8, 0.9, 1.0));
                });
                row.spawn(Node { column_gap: Val::Px(10.0), ..default() }).with_children(|b| {
                    small(b, f, "Играть", Act::PatchWorld, 120.0);
                });
            });
            }
            if worlds.is_empty() {
                text(p, f, "Пока ни одного мира", 18.0, Color::srgb(0.85, 0.94, 1.0));
            }
            for m in worlds.iter().take(6) {
                p.spawn((
                    Node {
                        width: Val::Percent(100.0),
                        justify_content: JustifyContent::SpaceBetween,
                        align_items: AlignItems::Center,
                        padding: UiRect::axes(Val::Px(16.0), Val::Px(10.0)),
                        border_radius: BorderRadius::all(Val::Px(14.0)),
                        ..default()
                    },
                    row_bg(),
                ))
                .with_children(|row| {
                    row.spawn(Node {
                        flex_direction: FlexDirection::Column,
                        ..default()
                    })
                    .with_children(|c| {
                        text(c, f, m.name.clone(), 22.0, Color::WHITE);
                        text(
                            c,
                            f,
                            format!("{} · {} · зерно {}", playtime(m.playtime), ago(m.saved), m.seed),
                            14.0,
                            Color::srgb(0.8, 0.9, 1.0),
                        );
                    });
                    row.spawn(Node {
                        column_gap: Val::Px(10.0),
                        ..default()
                    })
                    .with_children(|b| {
                        small(b, f, "Играть", Act::Load(m.id.clone()), 120.0);
                        let del = if confirm == Some(m.id.as_str()) {
                            "Точно?"
                        } else {
                            "Удалить"
                        };
                        small(b, f, del, Act::Delete(m.id.clone()), 120.0);
                    });
                });
            }
            p.spawn(Node {
                column_gap: Val::Px(14.0),
                margin: UiRect::top(Val::Px(8.0)),
                ..default()
            })
            .with_children(|b| {
                pill(b, f, "Новый мир", Act::NewWorld, 300.0);
                // Тестовый мир только в отладочной сборке, в релизе (демо) его нет.
                if cfg!(debug_assertions) {
                    pill(b, f, "Тестовый мир", Act::TestWorld, 300.0);
                }
                pill(b, f, "Назад", Act::Back, 220.0);
            });
        });
    });
}

/// Строка окна создания: подпись слева, справа поле или кнопка.
fn form_row(p: &mut ChildSpawnerCommands, f: &Fonts, label: &str, right: impl FnOnce(&mut ChildSpawnerCommands)) {
    p.spawn((
        Node {
            width: Val::Percent(100.0),
            justify_content: JustifyContent::SpaceBetween,
            align_items: AlignItems::Center,
            padding: UiRect::axes(Val::Px(16.0), Val::Px(8.0)),
            border_radius: BorderRadius::all(Val::Px(14.0)),
            ..default()
        },
        row_bg(),
    ))
    .with_children(|r| {
        text(r, f, label, 20.0, Color::WHITE);
        right(r);
    });
}

/// Поле ввода: светлая рамка, когда в него печатают.
fn input(b: &mut ChildSpawnerCommands, f: &Fonts, value: &str, hint: &str, field: Field, focused: bool, width: f32) {
    let shown = if value.is_empty() && !focused {
        crate::lang::tr(hint)
    } else if focused {
        format!("{value}|")
    } else {
        value.to_string()
    };
    let color = if value.is_empty() && !focused {
        Color::srgba(0.8, 0.9, 1.0, 0.55)
    } else {
        Color::WHITE
    };
    b.spawn((
        Act::Focus(field),
        RelativeCursorPosition::default(),
        Node {
            width: Val::Px(width),
            height: Val::Px(42.0),
            align_items: AlignItems::Center,
            padding: UiRect::horizontal(Val::Px(14.0)),
            border: UiRect::all(Val::Px(if focused { 3.0 } else { 2.0 })),
            border_radius: BorderRadius::all(Val::Px(10.0)),
            ..default()
        },
        vertical(&[Color::srgba(0.01, 0.06, 0.20, 0.85), Color::srgba(0.04, 0.16, 0.42, 0.85)]),
        BorderColor::all(if focused { Color::WHITE } else { PILL_BORDER }),
        Outline::new(Val::Px(if focused { 2.0 } else { 0.0 }), Val::Px(1.0), Color::srgba(0.5, 0.9, 1.0, 0.8)),
        UiTransform::default(),
    ))
    .with_children(|c| {
        c.spawn((Text::new(shown), tfont(f, 19.0), TextColor(color)));
    });
}

/// Прогресс мира: доля найденных рыб, минералов, предметов и выпитого времени.
struct Progress {
    name: String,
    /// (подпись, найдено, всего)
    parts: [(&'static str, usize, usize); 3],
    total: f32,
}

/// Самый прокачанный мир: у кого больше всего найдено.
fn best_progress() -> Option<Progress> {
    use crate::inventory::Item;
    let all = Item::all();
    let count = |f: &dyn Fn(&Item) -> bool, list: &[Item]| list.iter().filter(|i| f(i)).count();
    let fish = |i: &Item| matches!(i, Item::Fish(_));
    let ore = |i: &Item| matches!(i, Item::Ore(_));
    let rest = |i: &Item| !matches!(i, Item::Fish(_) | Item::Ore(_));
    save::list()
        .into_iter()
        .map(|m| {
            let mut seen = save::seen_items(&m.id);
            seen.sort_by_key(|i| i.id());
            seen.dedup();
            let parts = [
                ("Рыбы", count(&fish, &seen), count(&fish, &all)),
                ("Минералы", count(&ore, &seen), count(&ore, &all)),
                ("Предметы", count(&rest, &seen), count(&rest, &all)),
            ];
            let total = parts.iter().map(|p| p.1 as f32 / p.2.max(1) as f32).sum::<f32>() / 3.0;
            Progress { name: m.name, parts, total }
        })
        .max_by(|a, b| a.total.total_cmp(&b.total))
}

/// Координатная прямая: ось со стрелкой, деления, подписи и точка прогресса.
fn number_line(p: &mut ChildSpawnerCommands, f: &Fonts, k: f32, color: Color, big: bool) {
    let h = if big { 64.0 } else { 18.0 };
    let y = if big { 26.0 } else { 8.0 };
    p.spawn(Node { width: Val::Percent(100.0), height: Val::Px(h), ..default() }).with_children(|r| {
        let abs = |left: Val, top: f32, w: Val, h: f32| Node { position_type: PositionType::Absolute, left, top: Val::Px(top), width: w, height: Val::Px(h), ..default() };
        // Ось и пройденная часть.
        r.spawn((abs(Val::Percent(0.0), y, Val::Percent(96.0), 4.0), BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.55))));
        r.spawn((abs(Val::Percent(0.0), y, Val::Percent(92.0 * k), 4.0), BackgroundColor(color)));
        if big {
            // Стрелка на конце ступеньками.
            for s in 0..4 {
                let hh = 14.0 - 4.0 * s as f32;
                r.spawn((abs(Val::Percent(96.0 + s as f32 * 0.8), y + 2.0 - hh * 0.5, Val::Percent(0.8), hh.max(3.0)), BackgroundColor(Color::WHITE)));
            }
        }
        let ticks = if big { 10 } else { 4 };
        for t in 0..=ticks {
            let at = t as f32 / ticks as f32;
            let major = !big || t % 5 == 0;
            let len = if major { 14.0 } else { 8.0 };
            r.spawn((
                abs(Val::Percent(92.0 * at), y + 2.0 - len * 0.5, Val::Px(2.0), len),
                BackgroundColor(if at <= k + 1e-3 { color } else { Color::srgba(1.0, 1.0, 1.0, 0.6) }),
            ));
            if big && major {
                r.spawn((
                    Text::new(format!("{}%", t * 10)),
                    tfont(f, 13.0),
                    TextColor(Color::srgb(0.85, 0.94, 1.0)),
                    Node { position_type: PositionType::Absolute, left: Val::Percent(92.0 * at), top: Val::Px(y + 14.0), ..default() },
                ));
            }
        }
        // Точка на прямой.
        let d = if big { 18.0 } else { 10.0 };
        let mut dot = abs(Val::Percent(92.0 * k), y + 2.0 - d * 0.5, Val::Px(d), d);
        dot.margin = UiRect::left(Val::Px(-d * 0.5));
        dot.border = UiRect::all(Val::Px(2.0));
        dot.border_radius = BorderRadius::all(Val::Percent(50.0));
        r.spawn((dot, BackgroundColor(color), BorderColor::all(Color::WHITE)));
    });
}

fn progress_card(col: &mut ChildSpawnerCommands, f: &Fonts) {
    col.spawn((
        Node {
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(5.0),
            padding: UiRect::all(Val::Px(18.0)),
            border: UiRect::all(Val::Px(3.0)),
            border_radius: BorderRadius::all(Val::Px(18.0)),
            ..default()
        },
        card_bg(),
        BorderColor::all(PILL_BORDER),
        Outline::new(Val::Px(2.5), Val::Px(0.0), NAVY),
    ))
    .with_children(|c| {
        let Some(p) = best_progress() else {
            text(c, f, "Здесь появится прогресс твоего лучшего мира", 15.0, Color::srgb(0.85, 0.94, 1.0));
            number_line(c, f, 0.0, Color::srgb(1.0, 0.82, 0.30), true);
            return;
        };
        text(c, f, format!("Прогресс: {} · {:.0}%", p.name, p.total * 100.0), 16.0, Color::srgb(0.85, 0.94, 1.0));
        number_line(c, f, p.total.clamp(0.0, 1.0), Color::srgb(1.0, 0.82, 0.30), true);
        let colors = [Color::srgb(0.45, 0.92, 1.0), Color::srgb(0.85, 0.60, 1.0), Color::srgb(0.55, 1.0, 0.60)];
        for ((name, have, all), color) in p.parts.into_iter().zip(colors) {
            c.spawn(Node { width: Val::Percent(100.0), align_items: AlignItems::Center, column_gap: Val::Px(10.0), ..default() }).with_children(|row| {
                row.spawn(Node { width: Val::Px(170.0), flex_shrink: 0.0, ..default() }).with_children(|l| text(l, f, format!("{name}: {have}/{all}"), 15.0, Color::srgb(0.92, 0.97, 1.0)));
                row.spawn(Node { flex_grow: 1.0, ..default() }).with_children(|l| number_line(l, f, have as f32 / all.max(1) as f32, color, false));
            });
        }
    });
}

/// Пиксельная картинка режима 48x48: 0 полянка с солнцем, 1 море с солнцем, 2 пещера бладстоуна.
/// Сторона картинки режима в пикселях (показывается 1:1).
const MODE_ART: i32 = 160;

fn mode_art(kind: usize) -> Image {
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
    // Рисунок задан в клетках 48×48, считается в 160×160: края и зерно мельче.
    const N: i32 = MODE_ART;
    const S: f32 = 48.0 / N as f32;
    let hash = |x: i32, y: i32| {
        let h = (x as u32).wrapping_mul(374_761_393) ^ (y as u32).wrapping_mul(668_265_263);
        let h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
        ((h ^ (h >> 16)) & 1023) as f32 / 1023.0
    };
    let mut data = Vec::with_capacity((N * N * 4) as usize);
    for y in 0..N {
        for x in 0..N {
            let (fx, fy) = (x as f32 * S, y as f32 * S);
            let dist = |cx: f32, cy: f32| ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt();
            let cloud = |cx: f32, cy: f32| dist(cx, cy) < 3.6 || dist(cx + 4.0, cy + 1.0) < 2.8 || dist(cx - 4.0, cy + 1.0) < 2.6;
            let sun = |cx: f32, cy: f32, r: f32| {
                let d = dist(cx, cy);
                if d < r { Some([255, 236, 128]) } else if d < r + 1.6 { Some([255, 248, 200]) } else { None }
            };
            let c: [u8; 3] = match kind {
                0 => {
                    // Небо, солнце, два холма и трава с цветами.
                    let far = 27.0 + (fx * 0.16).sin() * 3.0;
                    let near = 33.0 + (fx * 0.11 + 2.0).sin() * 3.0;
                    if fy > near {
                        let r = hash(x, y);
                        let blade = hash(x, 7) * 2.0 + near;
                        if r > 0.985 { [255, 120, 140] } else if r > 0.97 { [255, 240, 150] } else if fy < blade + 1.0 { [150, 226, 84] } else if r > 0.6 { [92, 178, 58] } else { [74, 158, 50] }
                    } else if fy > far {
                        if hash(x, y) > 0.7 { [120, 196, 92] } else { [104, 182, 82] }
                    } else if let Some(s) = sun(36.0, 11.0, 5.0) {
                        s
                    } else if cloud(13.0, 11.0) {
                        [255, 255, 255]
                    } else if fy < 12.0 { [92, 178, 250] } else if fy < 24.0 { [124, 198, 255] } else { [164, 220, 255] }
                }
                1 => {
                    // Море до горизонта, солнце над водой, дорожка света.
                    let hz = 25.0;
                    if fy < hz {
                        if let Some(s) = sun(24.0, 17.0, 7.0) { s } else if cloud(9.0, 8.0) || cloud(40.0, 6.0) { [255, 244, 236] } else if fy < 8.0 { [96, 186, 250] } else if fy < 16.0 { [140, 210, 255] } else { [255, 224, 180] }
                    } else {
                        let d = fy - hz;
                        let path = (fx - 24.0).abs() < 2.0 + d * 0.35 && hash(x / 3, y) > 0.35;
                        let wave = (fx * 0.7 + fy.floor() * fy.floor() * 0.35).sin();
                        if path { [255, 240, 170] } else if wave > 0.75 { [120, 226, 240] } else if d < 6.0 { [42, 150, 220] } else if d < 14.0 { [28, 120, 200] } else { [20, 92, 172] }
                    }
                }
                _ => {
                    // Чёрный силуэт сводов, за ним красное зарево, серая дымка и активные кристаллы.
                    let top = 9.0 + (fx * 0.31).sin() * 3.0 + hash((fx / 2.0) as i32, 1) * 8.0 * (1.0 - (fx - 24.0).abs() / 34.0);
                    let bottom = 38.0 - (fx * 0.23 + 1.0).sin() * 2.5 - hash((fx / 2.0) as i32, 2) * 4.0;
                    let side = (fx - 24.0).abs() + hash((fy / 3.0) as i32, 4) * 4.0 > 21.0;
                    let crystal = [(15.0, 37.0, 4.0, 15.0), (21.0, 39.0, 5.0, 22.0), (28.0, 38.0, 4.0, 12.0), (33.0, 39.0, 3.0, 17.0)]
                        .iter()
                        .find_map(|(cx, base, w, h): &(f32, f32, f32, f32)| {
                            let t = (base - fy) / h;
                            let half = if t > 0.75 { w * 0.5 * (1.0 - t) / 0.25 } else { w * 0.5 };
                            ((0.0..1.0).contains(&t) && (fx - cx).abs() <= half).then_some((fx - cx) / half.max(0.1))
                        });
                    if let Some(s) = crystal {
                        if s < -0.3 { [255, 120, 100] } else if s < 0.35 { [226, 24, 32] } else { [128, 6, 18] }
                    } else if fy < top || fy > bottom || side {
                        if hash(x, y) > 0.93 { [34, 30, 34] } else { [12, 8, 12] }
                    } else {
                        let d = dist(24.0, 28.0);
                        let b = d + hash(x, y) * 2.0;
                        if b < 8.0 { [150, 34, 36] } else if b < 13.0 { [104, 30, 34] } else if b < 18.0 { [84, 72, 76] } else { [54, 50, 56] }
                    }
                }
            };
            data.extend_from_slice(&[c[0], c[1], c[2], 255]);
        }
    }
    let mut img = Image::new(
        Extent3d { width: N as u32, height: N as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        bevy::asset::RenderAssetUsages::default(),
    );
    img.sampler = ImageSampler::nearest();
    img
}

fn create_screen(commands: &mut Commands, assets: &MenuAssets, form: &Form) {
    use crate::rules::Mode;
    let f = &assets.fonts;
    let w = &form.world;
    let r = w.rules;
    let soft = Color::srgb(0.85, 0.94, 1.0);
    full(commands, 0.35).with_children(|root| {
        let mut panel = panel_node(1210.0);
        panel.0.max_width = Val::Percent(98.0);
        panel.0.max_height = Val::Percent(96.0);
        panel.0.padding = UiRect::all(Val::Px(20.0));
        panel.0.row_gap = Val::Px(12.0);
        root.spawn(panel).with_children(|p| {
            text(p, f, "Новый мир", 32.0, Color::WHITE);
            p.spawn(Node { width: Val::Percent(100.0), column_gap: Val::Px(18.0), align_items: AlignItems::Start, ..default() }).with_children(|cols| {
                // Слева: название, зерно и режим.
                cols.spawn(Node { width: Val::Px(580.0), flex_shrink: 0.0, flex_direction: FlexDirection::Column, row_gap: Val::Px(10.0), ..default() }).with_children(|c| {
                    form_row(c, f, "Название", |b| {
                        input(b, f, &w.name, "Мир", Field::Name, form.focus == Some(Field::Name), 340.0);
                    });
                    form_row(c, f, "Зерно мира", |b| {
                        input(b, f, &w.seed, "случайное", Field::Seed, form.focus == Some(Field::Seed), 340.0);
                    });
                    c.spawn(Node { width: Val::Percent(100.0), justify_content: JustifyContent::SpaceBetween, ..default() }).with_children(|row| {
                        for (k, mode) in Mode::ALL.into_iter().enumerate() {
                            let on = r.mode == mode;
                            row.spawn((
                                Act::Mode(mode),
                                RelativeCursorPosition::default(),
                                Node {
                                    flex_direction: FlexDirection::Column,
                                    align_items: AlignItems::Center,
                                    row_gap: Val::Px(6.0),
                                    padding: UiRect::all(Val::Px(6.0)),
                                    border: UiRect::all(Val::Px(4.0)),
                                    border_radius: BorderRadius::all(Val::Px(14.0)),
                                    ..default()
                                },
                                row_bg(),
                                BorderColor::all(if on { Color::srgb(1.0, 0.84, 0.32) } else { Color::srgba(0.7, 0.93, 1.0, 0.35) }),
                            ))
                            .with_children(|card| {
                                card.spawn((
                                    ImageNode::new(assets.modes[k].clone()).with_color(if on { Color::WHITE } else { Color::srgb(0.72, 0.76, 0.84) }),
                                    Node {
                                        width: Val::Px(MODE_ART as f32),
                                        height: Val::Px(MODE_ART as f32),
                                        border_radius: BorderRadius::all(Val::Px(8.0)),
                                        ..default()
                                    },
                                ));
                                text(card, f, mode.name(), 22.0, if on { Color::srgb(1.0, 0.90, 0.55) } else { Color::WHITE });
                            });
                        }
                    });
                    let hint = match r.mode {
                        Mode::Survival => "Голод, здоровье и кислород. Обычная игра.",
                        Mode::Creative => "Ничто не ранит, инструменты вечные, двойной пробел — полёт, колесо мыши — взять.",
                        Mode::Spectator => "",
                        Mode::Hardcore => "Ещё жажда и стамина: пей воду и береги силы.",
                    };
                    text(c, f, hint, 15.0, soft);
                });
                // Справа: сложность и остальные параметры.
                cols.spawn(Node { flex_grow: 1.0, flex_direction: FlexDirection::Column, row_gap: Val::Px(8.0), ..default() }).with_children(|c| {
                    let opt_row = |c: &mut ChildSpawnerCommands, label: &str, items: &[(&str, Act, bool)], width: f32| {
                        setting_row(c, f, label, |b| {
                            for (name, act, on) in items {
                                choice(b, f, name, act.clone(), width, *on);
                            }
                        });
                    };
                    let d = r.difficulty;
                    opt_row(c, "Сложность", &[("Лёгкая", Act::Difficulty(0), d == 0), ("Средняя", Act::Difficulty(1), d == 1), ("Сложная", Act::Difficulty(2), d == 2)], 104.0);
                    let level = [
                        "Урон, голод и жажда ×0,6: можно спокойно исследовать.",
                        "Обычный урон и голод.",
                        "Урон, голод и жажда ×1,5: еда и вода кончаются быстрее.",
                    ][d.min(2) as usize];
                    text(c, f, level, 15.0, soft);
                    opt_row(c, "Мир", &[("Обычный", Act::WorldKind(0), r.kind == 0), ("Островной", Act::WorldKind(1), r.kind == 1)], 130.0);
                    let wa = w.water;
                    opt_row(c, "Вода", &[("Мало", Act::Water(0), wa == 0), ("Норма", Act::Water(1), wa == 1), ("Много", Act::Water(2), wa == 2)], 96.0);
                    let st = w.start;
                    opt_row(
                        c,
                        "Начало",
                        &[("Утро", Act::StartTime(0), st == 0), ("День", Act::StartTime(1), st == 1), ("Вечер", Act::StartTime(2), st == 2), ("Ночь", Act::StartTime(3), st == 3)],
                        78.0,
                    );
                    let kit = w.kit;
                    opt_row(c, "Набор", &[("Все", Act::Kit(0), kit == 0), ("Основной", Act::Kit(1), kit == 1), ("Пусто", Act::Kit(2), kit == 2)], 104.0);
                    let kit_hint = ["Все инструменты с собой.", "Кирка, топор и удочка.", "Ничего: всё добывать самому."][kit.min(2) as usize];
                    text(c, f, kit_hint, 15.0, soft);
                    let yes = |v: bool| if v { "Вкл" } else { "Выкл" };
                    opt_row(c, "Бонусный лут в постройках", &[(yes(r.bonus), Act::Bonus, r.bonus)], 96.0);
                    opt_row(c, "Читы (команды чата)", &[(yes(r.cheats), Act::Cheats, r.cheats)], 96.0);
                    if !w.seed.trim().is_empty() {
                        text(c, f, "Зерно задано: количество воды берётся из него.", 14.0, Color::srgba(0.85, 0.94, 1.0, 0.7));
                    }
                });
            });
            p.spawn(Node { column_gap: Val::Px(14.0), ..default() }).with_children(|b| {
                pill(b, f, "Создать", Act::Create, 280.0);
                pill(b, f, "Назад", Act::Back, 220.0);
            });
        });
    });
}

/// Открытый раздел настроек и клавиша, которая ждёт нажатия.
#[derive(Resource, Default)]
struct SettingsUi {
    tab: u8,
    rebind: Option<u8>,
}

/// Кнопка выбранного варианта: золотая, наведение её не перекрашивает в синий насовсем.
#[derive(Component)]
struct Chosen;

/// Список настроек: прокручивается колесом, если окно ниже списка.
#[derive(Component)]
struct SettingsList;

/// Прокрутка списка настроек: окно перестраивается после каждого клика, место не теряется.
#[derive(Resource, Default)]
struct SettingsScroll(f32);

/// Строка настройки: подпись слева, кнопки справа.
fn setting_row(p: &mut ChildSpawnerCommands, f: &Fonts, label: impl Into<String>, buttons: impl FnOnce(&mut ChildSpawnerCommands)) {
    p.spawn((
        Node {
            width: Val::Percent(100.0),
            flex_shrink: 0.0,
            justify_content: JustifyContent::SpaceBetween,
            align_items: AlignItems::Center,
            column_gap: Val::Px(12.0),
            padding: UiRect::axes(Val::Px(16.0), Val::Px(10.0)),
            border_radius: BorderRadius::all(Val::Px(14.0)),
            ..default()
        },
        row_bg(),
    ))
    .with_children(|r| {
        text(r, f, label, 20.0, Color::WHITE);
        r.spawn(Node { column_gap: Val::Px(6.0), flex_shrink: 0.0, ..default() }).with_children(buttons);
    });
}

#[allow(clippy::too_many_arguments)]
fn settings_screen(commands: &mut Commands, f: &Fonts, s: &Settings, scroll: f32, ui: &SettingsUi, net_ui: &NetUi, focus: Option<Field>, skin: Option<crate::net::look::Skin>) {
    let on = |b: bool| if b { "Вкл" } else { "Выкл" };
    full(commands, 0.35).with_children(|root| {
        // Окно не выше экрана: слева разделы, справа прокручиваемый список, «Назад» внизу.
        let mut panel = panel_node(980.0);
        panel.0.max_width = Val::Percent(96.0);
        panel.0.height = Val::Px(640.0);
        panel.0.max_height = Val::Percent(94.0);
        panel.0.padding = UiRect::all(Val::Px(22.0));
        root.spawn(panel).with_children(|p| {
            text(p, f, "Настройки", 34.0, Color::WHITE);
            p.spawn(Node {
                width: Val::Percent(100.0),
                flex_grow: 1.0,
                flex_shrink: 1.0,
                min_height: Val::Px(0.0),
                column_gap: Val::Px(16.0),
                ..default()
            })
            .with_children(|body| {
                body.spawn((
                    Node {
                        width: Val::Px(220.0),
                        flex_shrink: 0.0,
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(10.0),
                        padding: UiRect::all(Val::Px(10.0)),
                        border_radius: BorderRadius::all(Val::Px(16.0)),
                        ..default()
                    },
                    row_bg(),
                ))
                .with_children(|tabs| {
                    for (k, name) in ["Графика", "Звук", "Управление", "Разное", "Мультиплеер"].into_iter().enumerate() {
                        choice(tabs, f, name, Act::Tab(k as u8), 200.0, ui.tab == k as u8);
                    }
                });
                body.spawn((
                    SettingsList,
                    Node {
                        flex_grow: 1.0,
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(10.0),
                        min_height: Val::Px(0.0),
                        overflow: Overflow::scroll_y(),
                        ..default()
                    },
                    ScrollPosition(Vec2::new(0.0, scroll)),
                    RelativeCursorPosition::default(),
                ))
                .with_children(|l| {
                    let toggle = |l: &mut ChildSpawnerCommands, label: &str, value: bool, act: Act| {
                        setting_row(l, f, label, |b| {
                            choice(b, f, on(value), act, 112.0, value);
                        });
                    };
                    let plus_minus = |l: &mut ChildSpawnerCommands, label: String, minus: Act, plus: Act| {
                        setting_row(l, f, label, |b| {
                            small(b, f, "−", minus, 56.0);
                            small(b, f, "+", plus, 56.0);
                        });
                    };
                    let note = |l: &mut ChildSpawnerCommands, t: &str| text(l, f, t, 14.0, Color::srgb(0.82, 0.92, 1.0));
                    match ui.tab {
                        0 => {
                            toggle(l, "Полноэкранный режим (F11)", s.window == crate::save::WindowState::Fullscreen, Act::Fullscreen);
                            plus_minus(l, format!("Размер пикселя: {}", s.pixel), Act::Pixel(-1), Act::Pixel(1));
                            note(l, "Сколько точек экрана занимает один пиксель игры. Меньше — чётче, но тяжелее для видеокарты.");
                            toggle(l, "Вертикальная синхронизация", s.vsync, Act::Vsync);
                            note(l, "Убирает разрывы картинки. Выключи, если игра кажется медленной на отклик.");
                            plus_minus(l, format!("Тряска камеры: {} %", s.camera_shake), Act::Shake(-1), Act::Shake(1));
                            toggle(l, "Показывать руку", s.show_arm, Act::Arm);
                            setting_row(l, f, "Индикатор взаимодействия", |b| {
                                choice(b, f, "Экранный", Act::PromptScreen(true), 130.0, s.prompt_screen);
                                choice(b, f, "Над предметом", Act::PromptScreen(false), 170.0, !s.prompt_screen);
                            });
                            note(l, "Экранный — значок E на самом предмете, растёт, когда подходишь ближе. Над предметом — значок над его верхом.");
                        }
                        1 => {
                            plus_minus(l, format!("Общая громкость: {} %", s.master), Act::Master(-1), Act::Master(1));
                            plus_minus(l, format!("Музыка и пластинки: {} %", s.music), Act::Music(-1), Act::Music(1));
                            plus_minus(l, format!("Звуки: {} %", s.sound), Act::Sound(-1), Act::Sound(1));
                            toggle(l, "Субтитры", s.subtitles, Act::Subtitles);
                            note(l, "Подписи к звукам в правом нижнем углу. Стрелка < или > — с какой стороны звук.");
                        }
                        2 => {
                            plus_minus(l, format!("Чувствительность мыши: {:.1}", s.sensitivity), Act::Sens(-1), Act::Sens(1));
                            toggle(l, "Инвертировать мышь по вертикали", s.invert_y, Act::InvertY);
                            for (k, label, key) in [(0u8, "Обмен рук", s.key_swap), (1, "Действие второй рукой", s.key_offuse)] {
                                setting_row(l, f, label, |b| {
                                    let wait = ui.rebind == Some(k);
                                    let shown = if wait { "Нажми букву…".to_string() } else { crate::qol::offhand::key_letter(key) };
                                    choice(b, f, &shown, Act::Rebind(k), if wait { 170.0 } else { 112.0 }, wait);
                                });
                            }
                            note(l, "Нажми на клавишу, потом на новую букву. Esc — отмена. Буквы из списка ниже заняты.");
                            for (key, what) in [
                                ("W A S D", "ходьба"),
                                ("Shift", "бег"),
                                ("Пробел", "прыжок, в воде — вверх"),
                                ("Ctrl", "присесть, в воде — вниз"),
                                ("E", "взять, открыть, использовать; инвентарь"),
                                ("Q / Ctrl+Q", "выбросить один / всю стопку"),
                                ("1–9", "ячейки хотбара"),
                                ("H", "осмотреть предмет в руке"),
                                ("V", "повернуть блок при стройке"),
                                ("G", "кирка: круглая или ровная яма"),
                                ("Y", "лопата: режим"),
                                ("L", "раскрыть список эффектов"),
                                ("M", "карта"),
                                ("B", "метка на карте"),
                                ("T, / или Enter", "чат (/ — сразу команда)"),
                                ("F11", "полный экран"),
                            ] {
                                l.spawn((
                                    Node {
                                        width: Val::Percent(100.0),
                                        flex_shrink: 0.0,
                                        column_gap: Val::Px(14.0),
                                        padding: UiRect::axes(Val::Px(16.0), Val::Px(6.0)),
                                        border_radius: BorderRadius::all(Val::Px(10.0)),
                                        ..default()
                                    },
                                    row_bg(),
                                ))
                                .with_children(|r| {
                                    r.spawn(Node { width: Val::Px(150.0), flex_shrink: 0.0, ..default() }).with_children(|k| text(k, f, key, 18.0, Color::srgb(1.0, 0.90, 0.55)));
                                    text(r, f, what, 18.0, Color::WHITE);
                                });
                            }
                        }
                        4 => {
                            setting_row(l, f, "Ник", |b| {
                                input(b, f, &net_ui.nick, "Игрок", Field::Nick, focus == Some(Field::Nick), 300.0);
                            });
                            let shown = if net_ui.nick.trim().is_empty() { crate::net::my_nick() } else { crate::net::wire::clean_nick(&net_ui.nick) };
                            note(l, &format!("Так тебя увидят другие: «{shown}». До {} символов. Пустой ник — имя учётной записи Windows. Если такой ник уже есть в мире, хост добавит цифру.", crate::net::wire::MAX_NICK));
                            note(l, "От ника зависят блеск и шероховатость твоей фигуры, а цвета — пока ты не выбрал свои. Новый ник действует со следующего подключения.");
                            setting_row(l, f, "Твой цвет", |b| {
                                b.spawn(Node { align_items: AlignItems::Center, column_gap: Val::Px(14.0), ..default() }).with_children(|b| {
                                // «:)» — окно лиц, значок — окно скина.
                                b.spawn((
                                    Act::Face,
                                    RelativeCursorPosition::default(),
                                    Node { width: Val::Px(40.0), height: Val::Px(40.0), justify_content: JustifyContent::Center, align_items: AlignItems::Center, border: UiRect::all(Val::Px(2.0)), border_radius: BorderRadius::MAX, ..default() },
                                    BackgroundColor(Color::srgba(0.10, 0.46, 0.96, 0.92)),
                                    BorderColor::all(Color::srgba(1.0, 1.0, 1.0, 0.7)),
                                ))
                                .with_children(|k| {
                                    k.spawn((Text::new(":)"), f.text(20.0), TextColor(Color::WHITE), crate::lang::Verbatim, Pickable::IGNORE));
                                });
                                b.spawn((Act::Skin, RelativeCursorPosition::default(), Node { padding: UiRect::all(Val::Px(3.0)), border_radius: BorderRadius::MAX, ..default() }))
                                    .with_children(|k| crate::net::playerlist::spawn_head_icon(k, crate::net::look::look_for(&shown).with_skin(skin).color(), 34.0));
                                });
                            });
                            note(l, "«:)» — выбрать лицо, значок — цвета фигуры.");
                        }
                        _ => {
                            toggle(l, "Автосохранение раз в 2 минуты", s.autosave, Act::AutoSave);
                            toggle(l, "Автозамена из рюкзака", s.auto_replace, Act::AutoReplace);
                            toggle(l, "Статус в Discord", s.discord, Act::Discord);
                            toggle(l, "Esc на экране смерти — выход в меню", s.death_esc_quits, Act::DeathEsc);
                            setting_row(l, f, "Язык / Language", |b| {
                                use crate::lang::Lang;
                                choice(b, f, "English", Act::Lang(Lang::En), 120.0, s.lang == Lang::En);
                                choice(b, f, "Русский", Act::Lang(Lang::Ru), 120.0, s.lang == Lang::Ru);
                            });
                            setting_row(l, f, "Миникарта", |b| {
                                let size = if s.minimap_scale == 0 { "Авто".to_string() } else { format!("x{}", s.minimap_scale) };
                                choice(b, f, on(s.minimap_enabled), Act::Minimap(0), 78.0, s.minimap_enabled);
                                small(b, f, if s.minimap_round { "Круг" } else { "Квадрат" }, Act::Minimap(1), 116.0);
                                small(b, f, if s.minimap_rotate { "Поворот" } else { "Север" }, Act::Minimap(2), 116.0);
                                small(b, f, &size, Act::Minimap(3), 88.0);
                            });
                        }
                    }
                });
            });
            pill(p, f, "Назад", Act::Back, 260.0);
        });
    });
}

/// Колесо над окном настроек листает список (и запоминает место для перестройки окна).
fn settings_wheel(
    screen: Res<Screen>,
    mut wheel: MessageReader<bevy::input::mouse::MouseWheel>,
    mut memory: ResMut<SettingsScroll>,
    mut list: Query<(&mut ScrollPosition, &ComputedNode), With<SettingsList>>,
) {
    let mut dy = 0.0;
    for ev in wheel.read() {
        dy -= match ev.unit {
            bevy::input::mouse::MouseScrollUnit::Line => ev.y * 48.0,
            bevy::input::mouse::MouseScrollUnit::Pixel => ev.y,
        };
    }
    if *screen != Screen::Settings || crate::net::skin_editor::is_open() {
        memory.0 = 0.0;
        return;
    }
    let Ok((mut pos, node)) = list.single_mut() else {
        return;
    };
    let scale = node.inverse_scale_factor();
    let max = ((node.content_size.y - node.size().y) * scale).max(0.0);
    let y = (pos.0.y + dy).clamp(0.0, max);
    if pos.0.y != y {
        pos.0.y = y;
    }
    memory.0 = y;
}

fn pause_screen(commands: &mut Commands, f: &Fonts, msg: &str, slot: Option<&Meta>, net: &crate::net::Status) {
    full(commands, 0.55).with_children(|root| {
        root.spawn(panel_node(440.0)).with_children(|p| {
            text(p, f, "Пауза", 34.0, Color::WHITE);
            if let Some(m) = slot {
                text(p, f, format!("{} · {}", m.name, playtime(m.playtime)), 16.0, Color::srgb(0.85, 0.94, 1.0));
            }
            pill(p, f, "Продолжить", Act::Resume, 360.0);
            pill(p, f, "Сохранить", Act::SaveNow, 360.0);
            pill(p, f, "Настройки", Act::Settings, 360.0);
            match net {
                crate::net::Status::Guest { addr } | crate::net::Status::Joining { addr } => {
                    text(p, f, format!("Ты в чужом мире: {addr}"), 16.0, Color::srgb(0.85, 0.94, 1.0));
                    pill(p, f, "Отключиться", Act::StopNet, 360.0);
                }
                crate::net::Status::Hosting { .. } => pill(p, f, "Сетевая игра · открыт", Act::NetPage(true), 360.0),
                // Копию чужого мира для сети не открыть.
                _ if slot.is_some_and(|m| m.id != save::NET_ID) => pill(p, f, "Открыть для сети", Act::NetPage(true), 360.0),
                _ => {}
            }
            pill(p, f, "В главное меню", Act::ToTitle, 360.0);
            pill(p, f, "Выйти из игры", Act::Quit, 360.0);
            if !msg.is_empty() {
                text(p, f, msg, 18.0, Color::srgb(0.6, 1.0, 0.6));
            }
        });
    });
}

const FAIL: Color = Color::srgb(1.0, 0.62, 0.55);
const DIM: Color = Color::srgb(0.85, 0.94, 1.0);

/// «Сторонние миры»: в локальной сети или по адресу, состояние подключения, отмена.
fn remote_screen(commands: &mut Commands, f: &Fonts, net: &crate::net::Status, ui: &NetUi, focus: Option<Field>, lan: &crate::net::discovery::LanWorlds) {
    use crate::net::Status;
    full(commands, 0.35).with_children(|root| {
        root.spawn(panel_node(760.0)).with_children(|p| {
            text(p, f, "Сторонние миры", 34.0, Color::WHITE);
            p.spawn(Node { column_gap: Val::Px(12.0), ..default() }).with_children(|b| {
                choice(b, f, "Подключиться локально", Act::RemoteTab(true), 320.0, ui.local);
                choice(b, f, "Подключиться по адресу", Act::RemoteTab(false), 320.0, !ui.local);
            });
            if let Status::Joining { addr } = net {
                form_row(p, f, &format!("Подключение к {addr}…"), |r| small(r, f, "Отмена", Act::CancelJoin, 140.0));
                text(p, f, "Хост отправляет мир — это может занять до минуты.", 16.0, DIM);
            } else if ui.local {
                lan_list(p, f, lan);
            } else {
                form_row(p, f, "Адрес", |r| {
                    r.spawn(Node { column_gap: Val::Px(8.0), align_items: AlignItems::Center, ..default() }).with_children(|r| {
                        input(r, f, &ui.address, "192.168.1.5 или адрес playit", Field::Address, focus == Some(Field::Address), 330.0);
                        small(r, f, "Вставить", Act::Paste(Field::Address), 120.0);
                    });
                });
                text(p, f, "Адрес даёт хост: в паузе → «Открыть для сети». Порт можно не писать, если он 47310.", 16.0, DIM);
                p.spawn(Node { margin: UiRect::top(Val::Px(4.0)), ..default() }).with_children(|b| pill(b, f, "Подключиться", Act::JoinAddress, 300.0));
            }
            if let Status::Failed(why) = net {
                text(p, f, why.clone(), 18.0, FAIL);
            }
            p.spawn(Node { margin: UiRect::top(Val::Px(8.0)), ..default() }).with_children(|b| pill(b, f, "Назад", Act::Back, 220.0));
        });
    });
}

/// Миры, найденные в локальной сети.
fn lan_list(p: &mut ChildSpawnerCommands, f: &Fonts, lan: &crate::net::discovery::LanWorlds) {
    for w in lan.found.iter().take(6) {
        form_row(p, f, &format!("{} · {}", w.world, w.nick), |r| {
            if w.version_ok {
                small(r, f, "Войти", Act::JoinLan(w.addr.clone()), 140.0);
            } else {
                text(r, f, "другая версия игры", 16.0, FAIL);
            }
        });
    }
    if lan.found.is_empty() {
        text(p, f, "Ищу миры в локальной сети…", 18.0, DIM);
        text(p, f, "Мир появится здесь, когда друг в той же сети откроет его через паузу.", 16.0, DIM);
    }
    if let Some(e) = &lan.error {
        text(p, f, e.clone(), 16.0, FAIL);
    }
}

/// Поиск миров в локальной сети идёт, только пока открыта вкладка «Подключиться локально».
fn lan_search(screen: Res<Screen>, ui: Res<NetUi>, mut lan: ResMut<crate::net::discovery::LanWorlds>) {
    let want = *screen == Screen::Remote && ui.local;
    if lan.listening != want {
        lan.listening = want;
    }
}

/// Пауза → «Сетевая игра»: открыть мир (локальная сеть или playit.gg), адреса, игроки, закрыть.
fn net_page(commands: &mut Commands, f: &Fonts, net: &crate::net::Status, peers: &crate::net::Peers, ui: &NetUi, focus: Option<Field>, check: &crate::net::playit::PlayitCheck) {
    use crate::net::Status;
    full(commands, 0.55).with_children(|root| {
        root.spawn(panel_node(680.0)).with_children(|p| {
            text(p, f, "Сетевая игра", 34.0, Color::WHITE);
            match net {
                Status::Hosting { port } => {
                    let others = peers.list.len().saturating_sub(1);
                    text(p, f, format!("Мир открыт · игроков в мире: {others}"), 20.0, Color::srgb(0.6, 1.0, 0.6));
                    let ips = crate::net::lan_addresses();
                    let list = if ips.is_empty() { "адрес не найден — нет локальной сети".to_string() } else { ips.iter().map(|ip| format!("{ip}:{port}")).collect::<Vec<_>>().join("   ") };
                    form_row(p, f, "Локальная сеть", |r| text(r, f, list, 20.0, Color::srgb(1.0, 0.90, 0.55)));
                    text(p, f, "Друзья в той же сети найдут мир сами: «Сторонние миры» → «Подключиться локально».", 16.0, DIM);
                    if ui.playit_mode {
                        playit_block(p, f, ui, focus, *port, check);
                    } else {
                        p.spawn(Node::default()).with_children(|b| small(b, f, "Ещё и через интернет (playit.gg)", Act::Host(true), 380.0));
                    }
                    p.spawn(Node { column_gap: Val::Px(14.0), margin: UiRect::top(Val::Px(6.0)), ..default() }).with_children(|b| {
                        pill(b, f, "Закрыть для сети", Act::StopNet, 300.0);
                        pill(b, f, "Назад", Act::NetPage(false), 220.0);
                    });
                }
                _ => {
                    text(p, f, "Друзья зайдут в этот мир, пока он открыт. Твои вещи и прогресс остаются у тебя.", 16.0, DIM);
                    pill(p, f, "Открыть для локальной сети", Act::Host(false), 460.0);
                    pill(p, f, "Открыть через playit.gg", Act::Host(true), 460.0);
                    if let Status::Failed(why) = net {
                        text(p, f, why.clone(), 18.0, FAIL);
                    }
                    pill(p, f, "Назад", Act::NetPage(false), 220.0);
                }
            }
        });
    });
}

/// Шаги playit.gg для хоста.
fn playit_block(p: &mut ChildSpawnerCommands, f: &Fonts, ui: &NetUi, focus: Option<Field>, port: u16, check: &crate::net::playit::PlayitCheck) {
    use crate::net::playit::{self, ProbeState};
    let (agent, act) = match playit::find_agent() {
        None => ("playit.gg не установлен", Some(("Скачать playit", Act::PlayitDownload))),
        Some(_) if playit::agent_running_cached() => ("playit.gg запущен", None),
        Some(_) => ("playit.gg установлен, но не запущен", Some(("Запустить playit", Act::PlayitLaunch))),
    };
    form_row(p, f, agent, |r| {
        if let Some((label, act)) = act {
            small(r, f, label, act, 210.0);
        }
    });
    if let Some(e) = &ui.playit_error {
        text(p, f, e.clone(), 16.0, FAIL);
    }
    text(p, f, format!("В playit.gg создай туннель TCP на локальный порт {port}, скопируй адрес туннеля и вставь сюда."), 16.0, DIM);
    form_row(p, f, "Адрес playit", |r| {
        r.spawn(Node { column_gap: Val::Px(8.0), align_items: AlignItems::Center, ..default() }).with_children(|r| {
            input(r, f, &ui.playit, "например abc.ply.gg:12345", Field::Playit, focus == Some(Field::Playit), 300.0);
            small(r, f, "Вставить", Act::Paste(Field::Playit), 120.0);
            small(r, f, "Проверить", Act::PlayitCheck, 130.0);
        });
    });
    match &check.state {
        ProbeState::Idle => {}
        ProbeState::Checking => text(p, f, "Проверяю туннель…", 18.0, DIM),
        ProbeState::Ok => text(p, f, format!("Туннель работает. Друзья подключаются по адресу {}", check.address), 18.0, Color::srgb(0.6, 1.0, 0.6)),
        ProbeState::Fail(why) => text(p, f, why.clone(), 18.0, FAIL),
    }
}
