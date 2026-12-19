//! Главное меню и пауза. Фон меню — настоящий мир с зерном `MENU_SEED`: камера над водой (`VIEWS`),
//! сверху заголовок DREAMORE, слева снизу кнопки-«пилюли», справа карточки последнего мира и управления.
//! Esc в игре — пауза (продолжить, сохранить, настройки, сеть, в главное меню, выйти).
//! Мультиплеер (Part 4): «Сторонние миры» в главном меню (`Screen::Remote`: локальная сеть или адрес),
//! страница «Сетевая игра» внутри паузы (`NetUi::pause_page`: открыть мир, playit.gg, закрыть),
//! ник — Настройки → Мультиплеер. Меню только кладёт просьбы в `net::Request`, сеть живёт в `net`.

#[path = "menu_note.rs"]
mod note;
#[path = "menu_progress.rs"]
mod progress;
#[path = "menu_vanish.rs"]
mod vanish;

use crate::chat::ChatState;
use crate::style::{Fonts, gradient, horizontal, vertical};
use crate::ui_fade::Fade;
use progress::{last_world, progress_of, progress_screen};
use vanish::{Gone, WorldRow};
use crate::ui_fx::{Depth, FxButton, FxTitle, Look, Tone};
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
    /// «Прогрессия»: последний мир и что в нём найдено.
    Progress,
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
    /// Мир, который переименовывают, и новое название.
    rename: Option<(String, String)>,
    /// Когда сменили режим: цвета окна меняются со вспышкой.
    flash: Option<std::time::Instant>,
}

impl Form {
    /// Записать новое название (пустое — оставить старое).
    fn finish_rename(&mut self) {
        if let Some((id, name)) = self.rename.take() {
            save::rename(&id, &name);
            self.focus = None;
        }
    }
}

#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Field {
    Name,
    Seed,
    /// Новое название мира в списке.
    Rename,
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

/// Мир, который ждёт второго нажатия (корзина стала галочкой; двойной клик тоже удаляет); удалённые
/// миры, чьи строки ещё рассыпаются (их может быть несколько сразу).
#[derive(Resource, Default)]
struct Confirm(Option<String>, Vec<Gone>);

#[derive(Resource)]
struct MenuAssets {
    fonts: Fonts,
    title: Handle<Image>,
    /// Надпись DEMO под логотипом.
    demo: Handle<Image>,
    /// Значок игры для угла меню (`assets/icon.png`, уменьшен).
    icon: Handle<Image>,
    /// Картинки режимов: выживание, креатив, хардкор.
    modes: [Handle<Image>; 3],
}

#[derive(Component)]
struct MenuRoot;

#[derive(Component, Clone, PartialEq, Debug)]
#[require(crate::cursor::Clickable)]
pub enum Act {
    Play,
    Settings,
    Quit,
    Back,
    NewWorld,
    Load(String),
    Delete(String),
    /// Переименовать мир: карандаш, второй раз (уже галочка) — записать.
    Rename(String),
    /// Скопировать мир.
    Copy(String),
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
    FpsReducer,
    FpsLimit(i32),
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
    /// Открыть «Прогрессию».
    Progress,
    /// Живой интерфейс: наклоны и бегущий градиент.
    Motion,
    /// Качество света и теней.
    Light(crate::light_fx::Quality),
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
            .insert_resource(SettingsUi { tab: std::env::var("DREAMORE_TAB").ok().and_then(|v| v.parse().ok()).unwrap_or(0u8).min(4), rebind: None, was: None })
            .insert_resource(Prev(Screen::Main))
            .add_systems(Startup, setup)
            .add_systems(
                Update,
                (focus_pause, rebind_key, esc_key, pause_closes_windows, typing, clicks, lan_search, swallow_resume_click, (vanish::vanish, vanish::bins).chain(), rebuild, (note::note, flash, progress::run_intro, progress::hover_cells).chain(), fit_panel, settings_wheel, menu_camera, free_cursor, apply_pixel).chain(),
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
) {
    // Порядок — как в `Mode::ALL`. Рисует `tools/mode_cards.py`.
    let modes = ["survival", "creative", "hardcore"].map(|name| assets.load(format!("ui/mode_{name}.png")));
    // Наклонённые картинки и уменьшенный значок без сглаживания рябят.
    let smooth = |path: &'static str| {
        assets
            .load_builder()
            .with_settings(|s: &mut ImageLoaderSettings| {
                s.sampler = ImageSampler::linear();
            })
            .load(path)
    };
    let (title, demo, icon) = (smooth("title.png"), smooth("demo.png"), smooth("ui/menu_icon.png"));
    commands.insert_resource(MenuAssets {
        fonts: fonts.clone(),
        title,
        demo,
        icon,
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
    mut armed: Local<Option<(Screen, Act)>>,
) {
    // Окно скина поверх меню забирает клики себе.
    if crate::net::skin_editor::is_open() {
        *armed = None;
        return;
    }
    // Кнопка срабатывает, когда мышь отпустили над ней же: видно нажатие, и можно передумать,
    // уведя мышь. Сравниваются действия, а не узлы: меню между этим могло перестроиться.
    if mouse.just_released(MouseButton::Left) {
        let was = armed.take();
        let now = q.iter().find(|(c, _)| c.cursor_over()).map(|(_, a)| a.clone());
        let Some(act) = now.filter(|a| was == Some((*screen, a.clone()))) else {
            return;
        };
        fire(&act, &mut screen, &mut prev, &mut cmd, &mut settings, &mut confirm, &mut dirty, &mut msg, &mut captured, &mut form, &mut window, &mut ui, &mut scroll, &mut net_ui, &mut req, &mut clip, &mut probe);
        return;
    }
    if !mouse.just_pressed(MouseButton::Left) {
        return;
    }
    *armed = q.iter().find(|(c, _)| c.cursor_over()).map(|(_, a)| (*screen, a.clone()));
    // Клик мимо, пока клавиша ждёт нажатия, — отмена.
    if ui.rebind.is_some() && !q.iter().any(|(c, a)| c.cursor_over() && matches!(a, Act::Rebind(_))) {
        ui.rebind = None;
        dirty.0 = true;
    }
    // Клик мимо галочки — мир остаётся.
    if confirm.0.is_some() && !q.iter().any(|(c, a)| c.cursor_over() && matches!(a, Act::Delete(_))) {
        confirm.0 = None;
        dirty.0 = true;
    }
    // Клик мимо названия мира записывает его (по галочке — запишет сама кнопка).
    if form.rename.is_some() && !q.iter().any(|(c, a)| c.cursor_over() && (*a == Act::Focus(Field::Rename) || matches!(a, Act::Rename(id) if form.rename.as_ref().is_some_and(|r| r.0 == *id)))) {
        form.finish_rename();
        dirty.0 = true;
    }
    // Клик мимо поля ввода снимает с него фокус.
    if form.rename.is_none() && form.focus.is_some() && !q.iter().any(|(c, a)| c.cursor_over() && matches!(a, Act::Focus(_) | Act::Paste(_))) {
        form.focus = None;
        dirty.0 = true;
    }
}

/// Действие кнопки.
#[allow(clippy::too_many_arguments)]
fn fire(
    act: &Act,
    screen: &mut Screen,
    prev: &mut Prev,
    cmd: &mut Cmd,
    settings: &mut Settings,
    confirm: &mut Confirm,
    dirty: &mut MenuDirty,
    msg: &mut MenuMsg,
    captured: &mut MouseCaptured,
    form: &mut Form,
    window: &mut Query<&mut Window, With<PrimaryWindow>>,
    ui: &mut SettingsUi,
    scroll: &mut SettingsScroll,
    net_ui: &mut NetUi,
    req: &mut crate::net::Request,
    clip: &mut Option<ResMut<bevy::clipboard::Clipboard>>,
    probe: &mut MessageWriter<crate::net::playit::ProbePlayit>,
) {
    {
        match act {
            Act::Play => *screen = Screen::Worlds,
            Act::Progress => *screen = Screen::Progress,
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
                    form.flash = settings.ui_motion.then(std::time::Instant::now);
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
                match &confirm.0 {
                    Some(old) if old == id => {
                        cmd.0 = Some(Command::Delete(id.clone()));
                        if settings.ui_motion {
                            confirm.1.push(Gone::new(id.clone()));
                        }
                        confirm.0 = None;
                    }
                    _ => {
                        confirm.0 = Some(id.clone());
                        dirty.0 = true;
                    }
                }
            }
            Act::Rename(id) => {
                if form.rename.as_ref().is_some_and(|r| r.0 == *id) {
                    form.finish_rename();
                } else if let Some(m) = save::read_meta(id) {
                    form.rename = Some((id.clone(), m.name));
                    form.focus = Some(Field::Rename);
                }
                dirty.0 = true;
            }
            Act::Copy(id) => {
                save::duplicate(id);
                dirty.0 = true;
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
            Act::FpsReducer => {
                settings.fps_reducer = !settings.fps_reducer;
                settings.store();
                dirty.0 = true;
            }
            Act::FpsLimit(d) => {
                settings.fps_limit = crate::frame_cap::step(settings.fps_limit, *d);
                settings.store();
                dirty.0 = true;
            }
            Act::Motion => {
                settings.ui_motion = !settings.ui_motion;
                settings.store();
                dirty.0 = true;
            }
            Act::Light(q) => {
                settings.light = *q;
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

/// Пауза открылась — всё, что было открыто в игре (инвентарь, КПК, станции, карта, окно лифта, чат),
/// закрывается: меню паузы ни на что не ложится (правка 2026-12-16).
fn pause_closes_windows(
    screen: Res<Screen>,
    mut inv_ui: ResMut<InventoryUi>,
    mut inv: ResMut<crate::inventory::Inventory>,
    mut books: ResMut<crate::books::Books>,
    mut map: ResMut<crate::map::MapUi>,
    mut lift: ResMut<crate::camp::lift_panel::LiftPanel>,
    mut chat: ResMut<ChatState>,
) {
    if *screen != Screen::Pause {
        return;
    }
    if inv_ui.open {
        crate::inventory::set_open(&mut inv_ui, &mut inv, false);
    }
    inv_ui.vanish();
    if books.page.is_some() || books.overlay() {
        books.page = None;
        books.close_overlay();
    }
    if map.busy() {
        map.close();
    }
    if lift.open {
        lift.open = false;
    }
    if chat.open && !crate::shot::active() {
        chat.open = false;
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
    (mut form, mut dirty): (ResMut<Form>, ResMut<MenuDirty>),
) {
    let blocked = *was_open || chat.open || inv.open;
    *was_open = chat.open || inv.open;
    // В титрах финала Esc — пропуск титров, а не пауза.
    // Esc в окне скина закрывает только его.
    if !keys.just_pressed(KeyCode::Escape) || crate::shot::active() || crate::sector::ending::playing() || crate::net::skin_editor::is_open() {
        return;
    }
    // Esc, пока печатают название мира, — оставить старое.
    if form.rename.take().is_some() {
        form.focus = None;
        dirty.0 = true;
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
        Screen::Worlds | Screen::Settings | Screen::Remote | Screen::Progress => *screen = Screen::Main,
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
    if !matches!(*screen, Screen::Create | Screen::Worlds | Screen::Remote | Screen::Settings | Screen::Pause) {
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
            Field::Rename => match form.rename.as_mut() {
                Some(r) => (&mut r.1, 32),
                None => continue,
            },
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
        if field == Field::Rename && ev.logical_key == Key::Enter {
            form.finish_rename();
            dirty.0 = true;
            continue;
        }
        if (net_field || field == Field::Rename) && ev.logical_key == Key::Tab {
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

/// Окно, которое на маленьком экране ужимается целиком: `0` — размер, под который оно свёрстано.
#[derive(Component)]
struct FitPanel(Vec2);

fn fit_panel(window: Query<&Window, With<PrimaryWindow>>, mut q: Query<(&FitPanel, &mut UiTransform)>) {
    let Ok(w) = window.single() else {
        return;
    };
    for (fit, mut tf) in &mut q {
        let k = (w.width() / fit.0.x).min(w.height() / fit.0.y).clamp(0.4, 1.0);
        if (tf.scale.x - k).abs() > 1e-3 {
            tf.scale = Vec2::splat(k);
        }
    }
}

/// Мышь свободна, пока открыто меню или пауза.
fn free_cursor(screen: Res<Screen>, intro: Option<Res<crate::intro::Intro>>, mut cursor: Query<&mut CursorOptions, With<PrimaryWindow>>) {
    if *screen == Screen::Playing || crate::shot::active() {
        return;
    }
    // Под пиксельной заставкой курсора нет, он появляется вместе с меню.
    let show = !crate::intro::covering(intro.as_deref());
    if let Ok(mut c) = cursor.single_mut()
        && (c.grab_mode != CursorGrabMode::None || c.visible != show)
    {
        c.grab_mode = CursorGrabMode::None;
        c.visible = show;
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

/// Мир за меню: всегда один и тот же.
pub const MENU_SEED: u32 = 1;

/// Виды в этом мире: глаза (x, высота, z) и куда смотреть, градусы. Камера над водой, вода и перед
/// ней, деревья не ближе 16 м (проверяет `menu_views_are_clear`, новые ищет `menu_spots`).
/// Каждый вход в меню — следующий вид, первый после запуска случайный.
const VIEWS: [(&str, Vec3, f32); 2] = [
    ("пальмовый остров", Vec3::new(-116.0, 17.6, 140.0), 270.0),
    ("Янтарный Лес", Vec3::new(-712.0, 40.3, -556.0), 202.0),
];

/// С какого вида начать: `DREAMORE_MENU=0|1` или случайно.
fn first_view() -> usize {
    let env = std::env::var("DREAMORE_MENU").ok().and_then(|v| v.parse::<usize>().ok());
    env.unwrap_or_else(|| std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as usize)) % VIEWS.len()
}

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

#[allow(clippy::too_many_arguments)]
fn menu_camera(
    time: Res<Time>,
    screen: Res<Screen>,
    prev: Res<Prev>,
    mut pose: Local<Option<(u32, Vec3, f32)>>,
    mut player: Query<(&mut Player, &mut Transform), Without<PlayerCamera>>,
    mut camera: Query<&mut Transform, With<PlayerCamera>>,
    mut menu_sky: ResMut<crate::sky::MenuSky>,
    mut view: Local<Option<usize>>,
) {
    // Настройки из паузы — мы всё ещё в мире: игрока не трогаем.
    let in_world = *screen == Screen::Settings && prev.0 == Screen::Pause;
    let menu = !in_world && !matches!(*screen, Screen::Playing | Screen::Pause);
    menu_sky.set_if_changed(menu);
    if !menu {
        // Вышли в мир: в следующий раз — другой вид.
        if *screen == Screen::Playing {
            *pose = None;
        }
        return;
    }
    // Вид запоминается для своего мира: после смены мира ищем заново.
    let seed = terrain::world_seed();
    if pose.is_none_or(|p| p.0 != seed) {
        let (at, yaw) = if seed == MENU_SEED {
            let i = view.map_or_else(first_view, |i| (i + 1) % VIEWS.len());
            *view = Some(i);
            let (_, eye, yaw) = VIEWS[i];
            (eye - Vec3::Y * crate::player::EYE, yaw.to_radians())
        } else {
            find_pose()
        };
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
    // Медленно осматриваемся и чуть покачиваемся.
    p.yaw = yaw0 + (t * 0.05).sin() * 0.10;
    p.pitch = 0.02 + (t * 0.4).sin() * 0.01;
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
    slot: Res<Slot>,
    roots: Query<Entity, With<MenuRoot>>,
    scroll: Res<SettingsScroll>,
    mut ui: ResMut<SettingsUi>,
    mut last: Local<Option<Screen>>,
    (net, peers, net_ui, mut last_net, lan, check): NetView,
    (my_skin, icons, children, fades, mut last_page): (Res<crate::net::look::MySkin>, Option<Res<crate::inventory::ui::ItemIcons>>, Query<&Children>, Query<&Fade>, Local<(u8, bool, bool)>),
) {
    let Some(assets) = assets else {
        return;
    };
    // Удалённый мир ещё рассыпается: окно перестроится, когда место под ним схлопнется.
    if !confirm.1.is_empty() && *screen == Screen::Worlds && *last == Some(Screen::Worlds) {
        return;
    }
    // Сетевые окна перестраиваются, когда меняется сеть.
    let net_now = if matches!(*screen, Screen::Main | Screen::Remote | Screen::Pause) {
        let lan: Vec<_> = lan.found.iter().map(|w| (&w.addr, &w.nick, &w.world, w.version_ok)).collect();
        let agent = net_ui.pause_page && net_ui.playit_mode && crate::net::playit::agent_running_cached();
        format!("{:?}|{}|{}|{lan:?}|{:?}|{:?}|{agent}", net.status, peers.list.len(), net_ui.pause_page, check.state, net_ui.playit_error)
    } else {
        String::new()
    };
    let changed = *last != Some(*screen) || dirty.0 || *last_net != net_now;
    if !changed {
        return;
    }
    *last_net = net_now;
    let moved = last.is_some_and(|l| l != *screen);
    *last = Some(*screen);
    dirty.0 = false;
    let page = (ui.tab, net_ui.pause_page, net_ui.local);
    let turned = *last_page != page;
    // «Сетевая игра» в паузе: затемнение за окном одно на оба окна и не меняется, перетекают только сами
    // окна. Раньше два затемнения складывались, и за окном мелькало чёрное (правка 2026-12-16).
    let swap = settings.ui_motion && !moved && last_page.1 != page.1;
    *last_page = page;
    // Новый экран — старое окно тает само; поменялась мелочь — просто перестроить.
    // Раздел настроек — то же окно: оно стоит на месте, проступает только список (раньше старое
    // окно таяло поверх нового, и фон на миг гас).
    let tab = turned && !moved && *screen == Screen::Settings;
    let smooth = settings.ui_motion && moved;
    // С чем сравнивать настройки: от этого зависит надпись кнопки внизу.
    if *screen != Screen::Settings {
        ui.was = None;
    } else if moved || ui.was.is_none() {
        ui.was = Some((*settings, net_ui.nick.clone(), my_skin.0));
    }
    let mut panel_seen = 1.0f32;
    let mut seen = 1.0;
    for e in &roots {
        let t = fades.get(e).map_or(1.0, |f| f.t);
        if !smooth && !swap {
            seen = t;
            panel_seen = children.get(e).ok().and_then(|c| c.iter().find_map(|k| fades.get(k).ok())).map_or(1.0, |f| f.t);
            commands.entity(e).despawn();
            continue;
        }
        for k in std::iter::once(e).chain(children.iter_descendants(e)) {
            commands.entity(k).remove::<(MenuRoot, Act, SettingsList, crate::cursor::Clickable)>();
        }
        // Поверх нового окна: вкладки меняются без провала яркости.
        commands.entity(e).insert((Fade::hide(t), GlobalZIndex(31)));
        if swap {
            commands.entity(e).insert(BackgroundColor(Color::NONE));
            panel_seen = 0.0;
        }
    }
    let f = &assets.fonts;
    match *screen {
        Screen::Playing => {}
        Screen::Main => main_screen(&mut commands, &assets, &net.status),
        Screen::Progress => {
            let now = last_world().map(|m| {
                let (seen, cells) = save::found_in(&m.id);
                progress_of(m, seen, cells)
            });
            progress_screen(&mut commands, f, now, icons.as_deref());
        }
        Screen::Remote => remote_screen(&mut commands, f, &net.status, &net_ui, form.focus, &lan),
        Screen::Worlds => worlds_screen(&mut commands, f, confirm.0.as_deref(), form.rename.as_ref(), scroll.0),
        Screen::Create => create_screen(&mut commands, &assets, &form),
        Screen::Settings => settings_screen(&mut commands, f, &settings, scroll.0, &ui, &net_ui, form.focus, my_skin.0),
        Screen::Pause if net_ui.pause_page => net_page(&mut commands, f, &net.status, &peers, &net_ui, form.focus, &check),
        Screen::Pause => pause_screen(&mut commands, f, slot.0.as_ref(), &net.status),
    }
    if tab && settings.ui_motion && seen >= 1.0 {
        commands.queue(|world: &mut World| {
            let list: Vec<Entity> = world.query_filtered::<Entity, With<SettingsList>>().iter(world).collect();
            for e in list {
                world.entity_mut(e).insert(Fade::show(0.0));
            }
        });
    }
    if panel_seen < 1.0 && *screen == Screen::Pause {
        commands.queue(move |world: &mut World| {
            let panels: Vec<Entity> = world.query_filtered::<&Children, With<MenuRoot>>().iter(world).flat_map(|c| c.iter()).collect();
            for e in panels {
                world.entity_mut(e).insert(Fade::show(panel_seen));
            }
        });
    }
    // Окно проступает; вкладка того же окна сразу на месте, а старая тает над ней.
    let from = if smooth && moved { 0.0 } else { seen };
    if from < 1.0 && *screen != Screen::Playing {
        commands.queue(move |world: &mut World| {
            let new: Vec<Entity> = world.query_filtered::<Entity, With<MenuRoot>>().iter(world).collect();
            for e in new {
                world.entity_mut(e).insert(Fade::show(from));
            }
        });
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

/// Фон карточек и окон: глубокий индиго с закатным краем, как небо в сумерках.
fn card_bg() -> BackgroundGradient {
    gradient(
        2.6,
        &[
            Color::srgba(0.15, 0.22, 0.56, 0.90),
            Color::srgba(0.11, 0.12, 0.38, 0.92),
            Color::srgba(0.20, 0.09, 0.33, 0.94),
        ],
    )
}

/// Мягкая тень: окно или кнопка приподняты над фоном.
fn lift(blur: f32, alpha: f32) -> BoxShadow {
    BoxShadow::new(Color::srgba(0.02, 0.02, 0.12, alpha), Val::Px(0.0), Val::Px(blur * 0.35), Val::Px(0.0), Val::Px(blur))
}

/// Тонкая светлая кромка окон.
const RIM: Color = Color::srgba(0.72, 0.80, 1.0, 0.30);

/// Фон строк внутри окон: тёмное стекло.
fn row_bg() -> BackgroundGradient {
    horizontal(&[
        Color::srgba(0.02, 0.03, 0.15, 0.55),
        Color::srgba(0.05, 0.05, 0.22, 0.38),
    ])
}

/// Значок в кружке кнопки.
fn icon_of(act: &Act) -> &'static str {
    match act {
        Act::Play | Act::Resume => "▶",
        Act::Settings => "⚙",
        Act::Quit => "✕",
        Act::Remote | Act::JoinAddress | Act::NetPage(true) | Act::Host(_) => "▶",
        Act::StopNet | Act::CancelJoin => "✕",
        Act::NewWorld | Act::Create => "✚",
        Act::SaveNow => "✔",
        Act::ToTitle => "⌂",
        Act::Progress => "★",
        _ => "•",
    }
}

/// Кнопка с откликом на мышь: ключ — действие, по нему наведение переживает перестройку меню.
fn fx(act: &Act, look: Look, grow: f32, depth: Depth) -> FxButton {
    FxButton::new(look, format!("{act:?}"), grow, depth)
}

/// Надпись по букве: на наклонённой кнопке каждая буква стоит на своём месте в перспективе, ближние
/// крупнее. Шрифт моноширинный, шаг букв — 0,55 размера.
fn letters(b: &mut ChildSpawnerCommands, f: &Fonts, s: &str, size: f32, look: Look) {
    let font = tfont(f, size);
    let step = (size * 0.92).round().max(11.0) * 0.55;
    b.spawn(Node::default()).with_children(|row| {
        for c in s.chars() {
            row.spawn(Node { width: Val::Px(step), justify_content: JustifyContent::Center, ..default() })
                // Надпись уже переведена: отдельные буквы переводить нельзя.
                .with_children(|l| {
                    l.spawn((Text::new(c.to_string()), crate::lang::Verbatim, font.clone(), ink(look)));
                });
        }
    });
}

/// Цвет и тень надписи: на тёплых кнопках синяя тень делает буквы грязными.
fn ink(look: Look) -> (TextColor, TextShadow) {
    let shade = match look {
        // На жёлтом белые буквы без плотной тени теряются.
        Look::Warm(Tone::Gold) | Look::Chosen(Tone::Gold) => Color::srgba(0.28, 0.10, 0.0, 0.95),
        Look::Warm(_) | Look::Chosen(_) => Color::srgba(0.30, 0.04, 0.20, 0.75),
        Look::Dim(_) => Color::srgba(0.10, 0.02, 0.04, 0.75),
        _ => Color::srgba(0.02, 0.02, 0.14, 0.70),
    };
    (TextColor(Color::WHITE), TextShadow { offset: Vec2::new(0.0, 2.0), color: shade })
}

/// Большая кнопка: пластина, которая наклоняется за мышью, значок и надпись. Главное действие тёплое.
fn pill(b: &mut ChildSpawnerCommands, f: &Fonts, label: &str, act: Act, width: f32) {
    pill_tone(b, f, label, act, width, None, None);
}

/// Большая кнопка в цвет режима (`tone`), без него — обычная.
fn pill_tone(b: &mut ChildSpawnerCommands, f: &Fonts, label: &str, act: Act, width: f32, tone: Option<Tone>, lit: Option<std::time::Instant>) {
    let icon = icon_of(&act);
    let main = matches!(act, Act::Play | Act::Create | Act::NewWorld | Act::Resume);
    let look = if main { Look::Warm(tone.unwrap_or(Tone::Sunset)) } else { tone.map_or(Look::Calm, Look::Dim) };
    b.spawn((
        fx(&act, look, 0.03, Depth::BUTTON),
        act,
        Node {
            width: Val::Px(width),
            height: Val::Px(60.0),
            align_items: AlignItems::Center,
            padding: UiRect::left(Val::Px(10.0)),
            column_gap: Val::Px(14.0),
            border_radius: BorderRadius::all(Val::Px(20.0)),
            ..default()
        },
    ))
    .with_children(|p| {
        p.spawn((
            Node {
                width: Val::Px(40.0),
                height: Val::Px(40.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                border_radius: BorderRadius::all(Val::Px(13.0)),
                ..default()
            },
            BackgroundColor(Color::srgba(1.0, 1.0, 1.0, if main { 0.22 } else { 0.11 })),
        ))
        .with_children(|c| {
            c.spawn((
                Text::new(icon),
                TextFont {
                    font: f.symbol.clone().into(),
                    font_size: 20.0.into(),
                    ..default()
                },
                TextColor(Color::WHITE),
            ));
        });
        letters(p, f, &crate::lang::tr(label), 27.0, look);
        if let (Some(at), Some(tone)) = (lit, tone) {
            glare(p, at, tone, 0.45, 20.0);
        }
    });
}

/// Кнопка выхода из окна: большая, без значка (правка 2026-12-16).
fn return_button(b: &mut ChildSpawnerCommands, f: &Fonts, label: &str, act: Act, width: f32, look: Look) {
    let mut fx = fx(&act, look, 0.03, Depth::BUTTON);
    // «Вернуться» ↔ «Применить»: тёплый цвет вырастает из середины, как у переключателей.
    fx.group = Some((fx.key.clone(), Look::Calm));
    b.spawn((
        fx,
        act,
        Node { width: Val::Px(width), height: Val::Px(60.0), justify_content: JustifyContent::Center, align_items: AlignItems::Center, border_radius: BorderRadius::all(Val::Px(20.0)), ..default() },
    ))
    .with_children(|p| letters(p, f, &crate::lang::tr(label), 27.0, look));
}

/// Кнопка с одной надписью. `rest` — вид невыбранного варианта, если это вариант выбора.
fn plain(b: &mut ChildSpawnerCommands, f: &Fonts, label: &str, act: Act, look: Look, rest: Option<Look>, (width, height, size): (f32, f32, f32), lit: Option<(std::time::Instant, Tone)>) {
    // Все розово-золотые кнопки наклоняются за мышью, синие мелкие — нет.
    let mut fx = fx(&act, look, 0.05, if matches!(look, Look::Chosen(_)) { Depth::SMALL } else { Depth::FLAT });
    // Вариант выбора: между вариантами одного действия выделение переезжает (`ui_fx::Slide`).
    fx.group = rest.map(|r| {
        // Клавиши — отдельные строки, а не варианты одного выбора.
        let end = if matches!(act, Act::Rebind(_)) { None } else { fx.key.find('(') };
        (fx.key[..end.unwrap_or(fx.key.len())].to_string(), r)
    });
    b.spawn((
        fx,
        act,
        Node {
            width: Val::Px(width),
            height: Val::Px(height),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            border_radius: BorderRadius::all(Val::Px(height * 0.34)),
            ..default()
        },
    ))
    .with_children(|p| {
        if matches!(look, Look::Chosen(_)) {
            letters(p, f, &crate::lang::tr(label), size, look);
        } else {
            p.spawn((Text::new(crate::lang::tr(label)), tfont(f, size), ink(look)));
        }
        if let Some((at, tone)) = lit {
            glare(p, at, tone, 0.45, height * 0.34);
        }
    });
}

/// Маленькая кнопка.
fn small(b: &mut ChildSpawnerCommands, f: &Fonts, label: &str, act: Act, width: f32) {
    plain(b, f, label, act, Look::Calm, None, (width, 42.0, 19.0), None);
}

/// Кнопка-вариант: выбранная золотая.
fn choice(b: &mut ChildSpawnerCommands, f: &Fonts, label: &str, act: Act, width: f32, on: bool) {
    plain(b, f, label, act, if on { Look::Chosen(Tone::Sunset) } else { Look::Calm }, Some(Look::Calm), (width, 38.0, 18.0), None);
}

/// Кнопка-вариант в цвет режима: выбранная яркая и живая, остальные тёмные того же цвета.
fn choice_tone(b: &mut ChildSpawnerCommands, f: &Fonts, label: &str, act: Act, width: f32, on: bool, tone: Tone, flash: Option<std::time::Instant>) {
    // Вспыхивают только выбранные варианты (правка 2026-12-16: не всё окно).
    plain(b, f, label, act, if on { Look::Chosen(tone) } else { Look::Dim(tone) }, Some(Look::Dim(tone)), (width, 38.0, 18.0), flash.filter(|_| on).map(|at| (at, tone)));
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

fn panel_node(width: f32) -> (Node, BackgroundGradient, BorderColor, BoxShadow) {
    (
        Node {
            width: Val::Px(width),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            row_gap: Val::Px(14.0),
            padding: UiRect::all(Val::Px(26.0)),
            border: UiRect::all(Val::Px(1.5)),
            border_radius: BorderRadius::all(Val::Px(24.0)),
            ..default()
        },
        card_bg(),
        BorderColor::all(RIM),
        lift(44.0, 0.55),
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
                    height: Val::Percent(70.0),
                    ..default()
                },
                vertical(&[Color::srgba(0.03, 0.03, 0.16, 0.0), Color::srgba(0.03, 0.03, 0.16, 0.16), Color::srgba(0.05, 0.02, 0.17, 0.50)]),
            ));
            // Одна колонка: логотип сверху, кнопки посередине оставшегося места.
            root.spawn(Node {
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                ..default()
            })
            .with_children(|col| {
                // Ширина логотипа — от окна, но не больше, чем позволяет высота.
                let wide = |k: f32| (Val::Vw(k), Val::Vh(k * 16.0 / 9.0));
                let (w, max) = wide(41.0);
                col.spawn((
                    FxTitle { image: assets.title.clone(), mirror: 0.665, cell: 6.0, key: "title", gold: true },
                    Node { width: w, max_width: max, aspect_ratio: Some(1818.0 / 516.0), margin: UiRect::top(Val::Vh(1.5)), flex_shrink: 0.0, ..default() },
                ));
                // DEMO под логотипом (`assets/demo.png`, рисует `tools/demo_title.py`, со своим отражением, как у логотипа), поверх отражения логотипа.
                let (w, max) = wide(9.0);
                col.spawn((
                    FxTitle { image: assets.demo.clone(), mirror: DEMO_MIRROR, cell: 6.0, key: "demo", gold: false },
                    Node { width: w, max_width: max, aspect_ratio: Some(348.0 / 168.0), margin: UiRect::top(Val::Vh(-7.4)), flex_shrink: 0.0, ..default() },
                ));
                col.spawn(Node { flex_grow: 1.0, flex_direction: FlexDirection::Column, justify_content: JustifyContent::Center, align_items: AlignItems::Center, row_gap: Val::Px(14.0), padding: UiRect::bottom(Val::Vh(4.0)), ..default() })
                    .with_children(|list| {
                        pill(list, f, "Играть", Act::Play, 340.0);
                        pill(list, f, "Сторонние миры", Act::Remote, 340.0);
                        pill(list, f, "Прогрессия", Act::Progress, 340.0);
                        pill(list, f, "Настройки", Act::Settings, 340.0);
                        pill(list, f, "Выход", Act::Quit, 340.0);
                        // Почему отключило от чужого мира (хост закрыл мир, пропала связь).
                        if let crate::net::Status::Failed(why) = net {
                            text(list, f, why.clone(), 16.0, FAIL);
                        }
                    });
            });
            // Значок игры в углу.
            root.spawn((
                ImageNode::new(assets.icon.clone()),
                Node { position_type: PositionType::Absolute, right: Val::Px(18.0), bottom: Val::Px(16.0), width: Val::Px(72.0), height: Val::Px(72.0), ..default() },
            ));
            // Версия в углу.
            root.spawn((
                Text::new(concat!("Dreamore v", "0.9.6.2-beta.1")),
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
                Text::new("Музыка: Pixel Potato — Marine Snow"),
                tfont(f, 9.0),
                TextColor(Color::srgba(1.0, 1.0, 1.0, 0.42)),
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(8.0),
                    bottom: Val::Px(3.0),
                    ..default()
                },
            ));
        });
}

/// Квадратная кнопка-значок (карандаш, копия, корзина).
fn icon_button(b: &mut ChildSpawnerCommands, f: &Fonts, icon: &str, act: Act, look: Look) {
    b.spawn((
        fx(&act, look, 0.06, Depth::FLAT),
        act,
        Node { width: Val::Px(42.0), height: Val::Px(42.0), flex_shrink: 0.0, justify_content: JustifyContent::Center, align_items: AlignItems::Center, border_radius: BorderRadius::all(Val::Px(14.0)), ..default() },
    ))
    .with_children(|p| {
        p.spawn((Text::new(icon), crate::lang::Verbatim, TextFont { font: f.symbol.clone().into(), font_size: 20.0.into(), ..default() }, ink(look)));
    });
}

fn worlds_screen(commands: &mut Commands, f: &Fonts, confirm: Option<&str>, rename: Option<&(String, String)>, scroll: f32) {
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
                    text(c, f, "Test World", 22.0, Color::WHITE);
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
            // Список листается колесом, как настройки: копий может стать много.
            p.spawn((
                SettingsList,
                RelativeCursorPosition::default(),
                ScrollPosition(Vec2::new(0.0, scroll)),
                Node { width: Val::Percent(100.0), max_height: Val::Vh(52.0), flex_direction: FlexDirection::Column, row_gap: Val::Px(12.0), overflow: Overflow::scroll_y(), ..default() },
            ))
            .with_children(|p| {
            for m in &worlds {
                let typed = rename.filter(|r| r.0 == m.id);
                p.spawn((
                    WorldRow(m.id.clone()),
                    Node {
                        width: Val::Percent(100.0),
                        flex_shrink: 0.0,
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
                        if let Some((_, name)) = typed {
                            input(c, f, name, "", Field::Rename, true, 380.0);
                            return;
                        }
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
                        // Тестовый мир узнают по названию: переименованный пересоздался бы заново.
                        if m.id != crate::testworld::SAVE_ID {
                            let (icon, look) = if typed.is_some() { ("✔", Look::Chosen(Tone::Gold)) } else { ("✎", Look::Calm) };
                            icon_button(b, f, icon, Act::Rename(m.id.clone()), look);
                        }
                        icon_button(b, f, "⧉", Act::Copy(m.id.clone()), Look::Calm);
                        let (icon, look) = if confirm == Some(m.id.as_str()) { ("✔", Look::Chosen(Tone::Red)) } else { (crate::style::BIN, Look::Calm) };
                        icon_button(b, f, icon, Act::Delete(m.id.clone()), look);
                    });
                });
            }
            });
            p.spawn(Node {
                column_gap: Val::Px(14.0),
                margin: UiRect::top(Val::Px(8.0)),
                ..default()
            })
            .with_children(|b| {
                pill(b, f, "Новый мир", Act::NewWorld, 245.0);
                // Тестовый мир только в отладочной сборке, в релизе (демо) его нет.
                if cfg!(debug_assertions) {
                    pill(b, f, "Тестовый мир", Act::TestWorld, 250.0);
                }
                return_button(b, f, "Вернуться", Act::Back, 180.0, Look::Calm);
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
        BorderColor::all(if focused { Color::srgb(1.0, 0.84, 0.52) } else { RIM }),
        Outline::new(Val::Px(if focused { 2.0 } else { 0.0 }), Val::Px(1.0), Color::srgba(1.0, 0.72, 0.36, 0.45)),
        UiTransform::default(),
    ))
    .with_children(|c| {
        c.spawn((Text::new(shown), tfont(f, 19.0), TextColor(color)));
    });
}

fn create_screen(commands: &mut Commands, assets: &MenuAssets, form: &Form) {
    use crate::rules::Mode;
    let f = &assets.fonts;
    let w = &form.world;
    let r = w.rules;
    let soft = Color::srgb(0.85, 0.94, 1.0);
    // Все кнопки экрана — в цвет выбранного режима.
    let tone = match r.mode {
        Mode::Survival => Tone::Gold,
        Mode::Creative | Mode::Spectator => Tone::Sunset,
        Mode::Hardcore => Tone::Red,
    };
    full(commands, 0.35).with_children(|root| {
        let mut panel = panel_node(1210.0);
        panel.0.max_width = Val::Percent(98.0);
        panel.0.max_height = Val::Percent(96.0);
        panel.0.padding = UiRect::all(Val::Px(20.0));
        panel.0.row_gap = Val::Px(12.0);
        root.spawn((panel, FitPanel(Vec2::new(1234.0, 715.0)))).with_children(|p| {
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
                            mode_card(row, f, assets.modes[k].clone(), mode, r.mode == mode, form.flash.filter(|_| r.mode == mode).map(|at| (at, tone)));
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
                                choice_tone(b, f, name, act.clone(), width, *on, tone, form.flash);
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
                pill_tone(b, f, "Создать", Act::Create, 280.0, Some(tone), form.flash);
                return_button(b, f, "Вернуться", Act::Back, 220.0, Look::Dim(tone));
            });
        });
    });
}

/// Вспышка при смене режима, только на кнопках: цвета под ней уже новые, а свет в их тон гаснет.
#[derive(Component)]
struct Glare {
    at: std::time::Instant,
    color: Color,
    peak: f32,
}

const GLARE_SECS: f32 = 0.55;

impl Glare {
    fn now(&self) -> Color {
        let left = (1.0 - self.at.elapsed().as_secs_f32() / GLARE_SECS).max(0.0);
        self.color.with_alpha(self.peak * left * left)
    }
}

/// Свет поверх родителя целиком; окно между этим может перестроиться — начало хранит `Form::flash`.
fn glare(p: &mut ChildSpawnerCommands, at: std::time::Instant, tone: Tone, peak: f32, radius: f32) {
    let color = match tone {
        Tone::Sunset => Color::srgb(1.0, 0.62, 0.72),
        Tone::Gold => Color::srgb(1.0, 0.84, 0.45),
        Tone::Red => Color::srgb(1.0, 0.42, 0.38),
    };
    let g = Glare { at, color, peak };
    if g.now().alpha() <= 0.0 {
        return;
    }
    let edge = Val::Px(0.0);
    p.spawn((
        BackgroundColor(g.now()),
        g,
        ZIndex(5),
        Node { position_type: PositionType::Absolute, left: edge, right: edge, top: edge, bottom: edge, border_radius: BorderRadius::all(Val::Px(radius)), ..default() },
    ));
}

fn flash(mut commands: Commands, mut q: Query<(Entity, &Glare, &mut BackgroundColor)>) {
    for (e, g, mut c) in &mut q {
        c.0 = g.now();
        if c.0.alpha() <= 0.0 {
            commands.entity(e).despawn();
        }
    }
}

/// Размер карточки режима и её рисунка (92×124 точки рисунка, 2:1).
const CARD: Vec2 = Vec2::new(184.0, 322.0);
const CARD_ART: f32 = 248.0;

/// Карточка режима: рисунок, который тает в подпись, название и пара слов. Выбранная — в золотой
/// рамке, остальные приглушены. Рисунок, рамку и наклон рисует `ui_button.wesl`.
fn mode_card(row: &mut ChildSpawnerCommands, f: &Fonts, art: Handle<Image>, mode: crate::rules::Mode, on: bool, lit: Option<(std::time::Instant, Tone)>) {
    use crate::rules::Mode;
    let (about, low) = match mode {
        Mode::Creative => ("Полёт и всё под рукой", Color::srgb(0.30, 0.17, 0.44)),
        Mode::Hardcore => ("Жажда, усталость и никаких поблажек", Color::srgb(0.17, 0.04, 0.13)),
        _ => ("Добывай, строй и доживи до утра", Color::srgb(0.22, 0.13, 0.30)),
    };
    let act = Act::Mode(mode);
    let mut plate = fx(&act, Look::Card(low), 0.035, Depth::CARD);
    plate.art = Some((art, CARD_ART / CARD.y, on));
    row.spawn((
        plate,
        act,
        Node { width: Val::Px(CARD.x), height: Val::Px(CARD.y), border_radius: BorderRadius::all(Val::Px(18.0)), ..default() },
    ))
    .with_children(|card| {
        card.spawn(Node {
            position_type: PositionType::Absolute,
            top: Val::Px(CARD_ART - 22.0),
            width: Val::Percent(100.0),
            padding: UiRect::horizontal(Val::Px(12.0)),
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(4.0),
            ..default()
        })
        .with_children(|c| {
            text(c, f, mode.name(), 23.0, if on { Color::srgb(1.0, 0.88, 0.56) } else { Color::WHITE });
            text(c, f, about, 14.0, Color::srgba(0.92, 0.92, 1.0, 0.86));
        });
        if let Some((at, tone)) = lit {
            glare(card, at, tone, 0.55, 18.0);
        }
    });
}

/// Открытый раздел настроек и клавиша, которая ждёт нажатия.
#[derive(Resource, Default)]
struct SettingsUi {
    tab: u8,
    rebind: Option<u8>,
    /// Настройки, ник и цвета фигуры, какими они были при открытии окна.
    was: Option<(Settings, String, Option<crate::net::look::Skin>)>,
}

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
                            note(l, "Обычный размер — 2. Меньше — мельче и чётче, больше — крупнее.");
                            setting_row(l, f, "Свет и тени", |b| {
                                for q in crate::light_fx::Quality::ALL {
                                    choice(b, f, q.name(), Act::Light(q), 112.0, s.light == q);
                                }
                            });
                            note(l, "Среднее добавляет тени в углах и под предметами. Высокое — ещё чёткие тени и тень от ближайшей лампы.");
                            toggle(l, "Вертикальная синхронизация", s.vsync, Act::Vsync);
                            note(l, "Убирает разрывы картинки. Выключи, если игра кажется медленной на отклик.");
                            plus_minus(l, if s.fps_limit == 0 { "Предел FPS: нет".to_string() } else { format!("Предел FPS: {}", s.fps_limit) }, Act::FpsLimit(-1), Act::FpsLimit(1));
                            note(l, "При включённой синхронизации кадров всё равно не больше, чем показывает монитор.");
                            toggle(l, "FPS Reducer", s.fps_reducer, Act::FpsReducer);
                            note(l, "Свернул окно или минуту ничего не трогаешь — игра рисует 15 кадров. Вернулся — сразу полная скорость.");
                            toggle(l, "Живой интерфейс", s.ui_motion, Act::Motion);
                            note(l, "Кнопки наклоняются за мышью, градиенты движутся. Выключи, если движение мешает.");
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
                                ("Z", "приблизить, колесо — сила"),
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
            // Настройки действуют сразу; надпись говорит, поменялось ли что-то с открытия окна.
            let changed = ui.was.as_ref().is_some_and(|(was, nick, look)| was != s || *nick != net_ui.nick || *look != skin);
            return_button(p, f, if changed { "Применить" } else { "Вернуться" }, Act::Back, 260.0, if changed { Look::Chosen(Tone::Sunset) } else { Look::Calm });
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
    if !matches!(*screen, Screen::Settings | Screen::Worlds) || crate::net::skin_editor::is_open() {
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

fn pause_screen(commands: &mut Commands, f: &Fonts, slot: Option<&Meta>, net: &crate::net::Status) {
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
            note::slot(p, f);
        });
    });
}

/// С какой доли высоты у надписи DEMO начинается отражение.
const DEMO_MIRROR: f32 = 0.655;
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
            p.spawn(Node { margin: UiRect::top(Val::Px(8.0)), ..default() }).with_children(|b| return_button(b, f, "Вернуться", Act::Back, 220.0, Look::Calm));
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
                        return_button(b, f, "Вернуться", Act::NetPage(false), 220.0, Look::Calm);
                    });
                }
                _ => {
                    text(p, f, "Друзья зайдут в этот мир, пока он открыт. Твои вещи и прогресс остаются у тебя.", 16.0, DIM);
                    pill(p, f, "Открыть для локальной сети", Act::Host(false), 460.0);
                    pill(p, f, "Открыть через playit.gg", Act::Host(true), 460.0);
                    if let Status::Failed(why) = net {
                        text(p, f, why.clone(), 18.0, FAIL);
                    }
                    return_button(p, f, "Вернуться", Act::NetPage(false), 220.0, Look::Calm);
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

/// Снимки экранов меню без окна и без игры: интерфейс рисуется в картинку.
/// `cargo test menu_sheet -- --ignored` → `shots/menu_sheet_*.png`. Мышь подставная.
#[cfg(test)]
mod sheet {
    use super::*;
    use bevy::camera::RenderTarget;
    use bevy::render::render_resource::TextureFormat;
    use bevy::render::view::screenshot::{Screenshot, save_to_disk};

    /// Подставная мышь в точках картинки.
    #[derive(Resource)]
    struct Mouse(Vec2);

    fn fake_mouse(at: Res<Mouse>, mut q: Query<(&mut RelativeCursorPosition, &ComputedNode, &UiGlobalTransform)>) {
        for (mut r, node, tf) in &mut q {
            let n = (at.0 - tf.translation) / node.size().max(Vec2::ONE);
            *r = RelativeCursorPosition { cursor_over: n.abs().max_element() <= 0.5, normalized: Some(n) };
        }
    }

    /// Мир, где найдена каждая третья вещь.
    fn sample() -> progress::Progress {
        let seen = crate::inventory::Item::all().into_iter().step_by(3).collect();
        progress_of(Meta { name: "Мир 1".into(), playtime: 5000.0, ..default() }, seen, vec![1, 2, 3, 3, 200])
    }

    /// Смена экрана и вкладки: старое окно тает без действий, новое одно и работает.
    #[test]
    fn menu_screens_crossfade() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(std::time::Duration::from_millis(16)))
            .init_asset::<crate::ui_fx::ButtonMaterial>()
            .init_asset::<crate::ui_fx::TitleMaterial>()
            .insert_resource(Screen::Main)
            .insert_resource(Settings { ui_motion: true, ..default() })
            .insert_resource(SettingsUi::default())
            .insert_resource(NetUi { pause_page: false, local: true, playit_mode: false, address: String::new(), nick: String::new(), playit: String::new(), playit_error: None })
            .insert_resource(MenuAssets { fonts: Fonts { body: default(), bold: default(), black: default(), symbol: default() }, title: default(), demo: default(), icon: default(), modes: default() })
            .insert_resource(Slot(None))
            .init_resource::<MenuDirty>()
            .init_resource::<MenuMsg>()
            .init_resource::<Confirm>()
            .init_resource::<Form>()
            .init_resource::<SettingsScroll>()
            .init_resource::<crate::net::Net>()
            .init_resource::<crate::net::Peers>()
            .init_resource::<crate::net::discovery::LanWorlds>()
            .init_resource::<crate::net::playit::PlayitCheck>()
            .init_resource::<crate::net::look::MySkin>()
            .add_systems(Update, rebuild)
            .add_plugins(crate::ui_fade::UiFadePlugin);
        let count = |app: &mut App| {
            let w = app.world_mut();
            let roots = w.query_filtered::<(), With<MenuRoot>>().iter(w).count();
            let fading = w.query::<&Fade>().iter(w).count();
            let play = w.query::<&Act>().iter(w).filter(|a| **a == Act::Play).count();
            let lists = w.query_filtered::<(), With<SettingsList>>().iter(w).count();
            (roots, fading, play, lists)
        };
        app.update();
        assert_eq!(count(&mut app), (1, 0, 1, 0), "первый экран сразу");
        *app.world_mut().resource_mut::<Screen>() = Screen::Settings;
        app.update();
        assert_eq!(count(&mut app), (1, 2, 0, 1), "старое тает и не нажимается, новое проступает");
        app.world_mut().resource_mut::<MenuDirty>().0 = true;
        app.update();
        assert_eq!(count(&mut app), (1, 2, 0, 1), "перестройка посреди перехода его не обрывает");
        for _ in 0..30 {
            app.update();
        }
        assert_eq!(count(&mut app), (1, 0, 0, 1));
        app.world_mut().resource_mut::<SettingsUi>().tab = 1;
        app.world_mut().resource_mut::<MenuDirty>().0 = true;
        app.update();
        assert_eq!(count(&mut app), (1, 1, 0, 1), "вкладка: окно на месте, проступает только список");
        for _ in 0..30 {
            app.update();
        }
        // Пауза → «Сетевая игра»: затемнение за окном одно, а не два друг на друге.
        *app.world_mut().resource_mut::<Screen>() = Screen::Pause;
        for _ in 0..30 {
            app.update();
        }
        app.world_mut().resource_mut::<NetUi>().pause_page = true;
        app.world_mut().resource_mut::<MenuDirty>().0 = true;
        for _ in 0..4 {
            app.update();
            let w = app.world_mut();
            let dim: f32 = w.query_filtered::<&BackgroundColor, (With<Node>, Without<ChildOf>)>().iter(w).map(|c| c.0.alpha()).sum();
            assert!((dim - 0.55).abs() < 1e-3, "за окном не темнеет: {dim}");
        }
        *app.world_mut().resource_mut::<Screen>() = Screen::Playing;
        for _ in 0..30 {
            app.update();
        }
        assert_eq!(count(&mut app), (0, 0, 0, 0), "в игре окон не осталось");
        app.world_mut().resource_mut::<Settings>().ui_motion = false;
        *app.world_mut().resource_mut::<Screen>() = Screen::Pause;
        app.update();
        assert_eq!(count(&mut app).1, 0, "выключенная анимация — без переходов");
    }

    #[test]
    fn progress_counts_bestiaries() {
        let p = sample();
        assert_eq!(p.table, (3, crate::larbador::CELLS as usize), "повторы и лишние номера не в счёт");
        assert!(p.fish.len() > 10 && p.ore.len() > 10 && p.total > 0.2 && p.total < 0.5);
        let all = progress_of(Meta::default(), crate::inventory::Item::all(), vec![]);
        assert_eq!((all.fish.len(), all.ore.len(), all.total), (crate::fishing::species::Species::ALL.len(), crate::camp::ore::Mineral::ALL.len(), 1.0));
    }

    /// Меню без окна игры: картинка 1280×720, мышь ставит `Mouse`.
    fn sheet_app() -> (App, Handle<Image>) {
        let mut app = App::new();
        app.add_plugins(
            DefaultPlugins
                .build()
                .disable::<bevy::winit::WinitPlugin>()
                .set(WindowPlugin { primary_window: None, exit_condition: bevy::window::ExitCondition::DontExit, ..default() })
                .set(ImagePlugin::default_nearest())
                .set(AssetPlugin { file_path: crate::assets_dir().to_string_lossy().into_owned(), ..default() }),
        );
        app.add_plugins((crate::style::StylePlugin, crate::ui_fx::UiFxPlugin, crate::ui_fade::UiFadePlugin));
        app.insert_resource(Mouse(Vec2::ZERO)).insert_resource(Screen::Main).insert_resource(crate::sky::DayCycle { time: 0.0, speed: 1.0, frozen: false, halt: false, run: 0.0, step: 0.0, dt: 0.0 });
        app.insert_resource(Settings { ui_motion: true, ..default() }).add_systems(Update, (progress::run_intro, progress::hover_cells).chain());
        app.add_systems(Startup, setup).add_systems(PreUpdate, fake_mouse.after(bevy::ui::UiSystems::Focus));
        app.finish();
        app.cleanup();
        let target = app.world_mut().resource_mut::<Assets<Image>>().add(Image::new_target_texture(1280, 720, TextureFormat::Bgra8UnormSrgb, None));
        app.world_mut().spawn((Camera2d, Camera { clear_color: ClearColorConfig::Custom(Color::srgb(0.30, 0.62, 0.80)), ..default() }, RenderTarget::Image(target.clone().into()), IsDefaultUiCamera));
        app.update();
        (app, target)
    }

    /// Анимации меню по кадрам: `shots/motion_<что>_<мс>.png`. Список миров берётся из `DREAMORE_DATA`.
    /// cargo test menu_motion -- --ignored --test-threads=1
    #[test]
    #[ignore]
    fn menu_motion() {
        let (mut app, target) = sheet_app();
        app.init_resource::<Confirm>().init_resource::<MenuDirty>().add_systems(Update, vanish::vanish);
        fn show(app: &mut App, draw: impl Fn(&mut Commands, &MenuAssets)) {
            let old: Vec<Entity> = app.world_mut().query_filtered::<Entity, With<MenuRoot>>().iter(app.world()).collect();
            for e in old {
                app.world_mut().despawn(e);
            }
            app.world_mut().resource_scope(|world, a: Mut<MenuAssets>| {
                draw(&mut world.commands(), &a);
                world.flush();
            });
        }
        let run = |app: &mut App, name: &str, secs: f32, at: &[u32]| {
            let start = std::time::Instant::now();
            let mut next = at.iter().peekable();
            while start.elapsed().as_secs_f32() < secs {
                if let Some(ms) = next.peek()
                    && start.elapsed().as_millis() as u32 >= **ms
                {
                    app.world_mut().spawn(Screenshot::image(target.clone())).observe(save_to_disk(format!("shots/motion_{name}_{ms:04}.png")));
                    next.next();
                }
                app.update();
                std::thread::sleep(std::time::Duration::from_millis(8));
            }
        };
        let settings = |q: crate::light_fx::Quality, vsync: bool| {
            move |c: &mut Commands, a: &MenuAssets| settings_screen(c, &a.fonts, &Settings { light: q, vsync, ..default() }, 0.0, &SettingsUi::default(), &NetUi::default(), None, None)
        };
        use crate::light_fx::Quality;
        app.world_mut().resource_mut::<Mouse>().0 = Vec2::new(5.0, 5.0);
        show(&mut app, settings(Quality::ALL[0], true));
        run(&mut app, "x", 1.0, &[]);
        show(&mut app, settings(Quality::ALL[2], false));
        run(&mut app, "slide", 1.5, &[0, 120, 220, 320, 420, 700]);
        *app.world_mut().resource_mut::<Screen>() = Screen::Worlds;
        show(&mut app, |c, a| worlds_screen(c, &a.fonts, None, None, 0.0));
        run(&mut app, "x", 0.6, &[]);
        let id = app.world_mut().query::<&WorldRow>().iter(app.world()).next().expect("нужен мир в DREAMORE_DATA").0.clone();
        app.world_mut().resource_mut::<Confirm>().1.push(Gone::new(id));
        run(&mut app, "vanish", 2.0, &[0, 200, 400, 600, 800, 1000]);
        app.init_resource::<MenuMsg>().add_systems(Update, (note::note, flash));
        *app.world_mut().resource_mut::<Screen>() = Screen::Pause;
        show(&mut app, |c, a| pause_screen(c, &a.fonts, None, &crate::net::Status::Off));
        run(&mut app, "x", 0.5, &[]);
        app.world_mut().resource_mut::<MenuMsg>().0 = "Игра сохранена".into();
        run(&mut app, "note", 3.4, &[150, 380, 520, 1200, 2280, 2600]);
        show(&mut app, |c, a| create_screen(c, a, &Form { world: NewWorld { water: 1, start: 1, rules: crate::rules::Rules { mode: crate::rules::Mode::Hardcore, ..default() }, ..default() }, flash: Some(std::time::Instant::now()), ..default() }));
        run(&mut app, "flash", 1.0, &[0, 150, 300, 700]);
        assert!(app.world().resource::<Confirm>().1.is_empty() && app.world().resource::<MenuDirty>().0, "после анимации окно перестраивается");
    }

    /// Два мира удалены друг за другом, второй — пока рассыпается первый: `shots/motion_two_<мс>.png`.
    /// Нужны хотя бы два мира в `DREAMORE_DATA` (только копия!).
    #[test]
    #[ignore]
    fn menu_two_deletes() {
        let (mut app, target) = sheet_app();
        app.init_resource::<Confirm>().init_resource::<MenuDirty>().add_systems(Update, (vanish::vanish, vanish::bins).chain());
        app.world_mut().resource_mut::<Mouse>().0 = Vec2::new(5.0, 5.0);
        *app.world_mut().resource_mut::<Screen>() = Screen::Worlds;
        app.world_mut().resource_scope(|world, a: Mut<MenuAssets>| {
            worlds_screen(&mut world.commands(), &a.fonts, None, None, 0.0);
            world.flush();
        });
        for _ in 0..40 {
            app.update();
            std::thread::sleep(std::time::Duration::from_millis(8));
        }
        let ids: Vec<String> = app.world_mut().query::<&WorldRow>().iter(app.world()).map(|r| r.0.clone()).collect();
        assert!(ids.len() >= 2, "нужны два мира");
        app.world_mut().resource_mut::<Confirm>().1.push(Gone::new(ids[0].clone()));
        let start = std::time::Instant::now();
        let mut shots = [100u32, 500, 900, 1300, 1700, 2300].iter().peekable();
        let (mut asked, mut second, mut worst) = (false, false, 0.0f32);
        while start.elapsed().as_secs_f32() < 3.2 {
            let ms = start.elapsed().as_millis() as u32;
            if !asked && ms > 400 {
                asked = true;
                app.world_mut().resource_mut::<Confirm>().0 = Some(ids[1].clone());
            }
            if !second && ms > 700 {
                second = true;
                let mut c = app.world_mut().resource_mut::<Confirm>();
                c.0 = None;
                c.1.push(Gone::new(ids[1].clone()));
            }
            if shots.peek().is_some_and(|s| ms >= **s) {
                let at = shots.next().unwrap();
                app.world_mut().spawn(Screenshot::image(target.clone())).observe(save_to_disk(format!("shots/motion_two_{at:04}.png")));
            }
            let t = std::time::Instant::now();
            app.update();
            let took = t.elapsed().as_secs_f32() * 1000.0;
            if took > 25.0 {
                println!("{ms} мс: кадр {took:.0} мс");
            }
            worst = worst.max(took);
            std::thread::sleep(std::time::Duration::from_millis(8));
        }
        println!("самый долгий кадр {worst:.0} мс");
        assert!(app.world().resource::<Confirm>().1.is_empty() && app.world().resource::<MenuDirty>().0);
    }

    #[test]
    #[ignore]
    fn menu_sheet() {
        fn form_for(mode: crate::rules::Mode) -> Form {
            let mut world = NewWorld { water: 1, start: 1, ..default() };
            world.rules.mode = mode;
            Form { world, ..default() }
        }
        let (mut app, target) = sheet_app();
        type Draw = fn(&mut Commands, &MenuAssets);
        let shots: [(&str, Vec2, Draw); 11] = [
            ("progress", Vec2::new(0.0, 0.0), |c, a| progress_screen(c, &a.fonts, Some(sample()), None)),
            ("main", Vec2::new(785.0, 305.0), |c, a| main_screen(c, a, &crate::net::Status::Off)),
            // Посреди перехода: всё окно видно одинаково наполовину.
            ("fade", Vec2::ZERO, |c, a| main_screen(c, a, &crate::net::Status::Off)),
            ("title", Vec2::new(380.0, 40.0), |c, a| main_screen(c, a, &crate::net::Status::Off)),
            ("create", Vec2::new(425.0, 535.0), |c, a| create_screen(c, a, &Form { world: NewWorld { water: 1, start: 1, ..default() }, focus: Some(Field::Name), ..default() })),
            ("creative", Vec2::new(1150.0, 200.0), |c, a| create_screen(c, a, &form_for(crate::rules::Mode::Creative))),
            ("hardcore", Vec2::new(425.0, 665.0), |c, a| create_screen(c, a, &form_for(crate::rules::Mode::Hardcore))),
            ("worlds", Vec2::ZERO, |c, a| worlds_screen(c, &a.fonts, None, None, 0.0)),
            ("worlds_edit", Vec2::ZERO, |c, a| {
                let ids: Vec<String> = save::list().into_iter().map(|m| m.id).filter(|i| i != crate::patchworld::SAVE_ID).collect();
                let rename = ids.first().map(|i| (i.clone(), "Новое имя".to_string()));
                worlds_screen(c, &a.fonts, ids.get(1).map(String::as_str), rename.as_ref(), 0.0);
            }),
            ("settings", Vec2::new(1070.0, 430.0), |c, a| settings_screen(c, &a.fonts, &Settings::default(), 0.0, &SettingsUi::default(), &NetUi::default(), None, None)),
            ("pause", Vec2::ZERO, |c, a| pause_screen(c, &a.fonts, None, &crate::net::Status::Off)),
        ];
        for (name, mouse, draw) in shots {
            let path = format!("shots/menu_sheet_{name}.png");
            let _ = std::fs::remove_file(&path);
            app.world_mut().resource_mut::<Mouse>().0 = mouse;
            let old: Vec<Entity> = app.world_mut().query_filtered::<Entity, With<MenuRoot>>().iter(app.world()).collect();
            for e in old {
                app.world_mut().despawn(e);
            }
            app.world_mut().resource_scope(|world, a: Mut<MenuAssets>| {
                draw(&mut world.commands(), &a);
                world.flush();
            });
            for k in 0..90 {
                if name == "fade" && k > 60 {
                    let root = app.world_mut().query_filtered::<Entity, With<MenuRoot>>().single(app.world()).unwrap();
                    app.world_mut().entity_mut(root).insert(Fade::show(0.4));
                }
                app.update();
                std::thread::sleep(std::time::Duration::from_millis(12));
            }
            app.world_mut().spawn(Screenshot::image(target.clone())).observe(save_to_disk(path.clone()));
            for _ in 0..60 {
                if name == "fade" {
                    let root = app.world_mut().query_filtered::<Entity, With<MenuRoot>>().single(app.world()).unwrap();
                    app.world_mut().entity_mut(root).insert(Fade::show(0.4));
                }
                app.update();
                std::thread::sleep(std::time::Duration::from_millis(12));
            }
            assert!(std::path::Path::new(&path).exists(), "{path}");
        }
    }

    #[test]
    fn menu_views_are_clear() {
        let _g = terrain::lock_seed(MENU_SEED);
        for (name, eye, yaw) in VIEWS {
            let at = eye.xz();
            let level = crate::water::surface_level(at.x, at.y).unwrap_or_else(|| panic!("{name}: под камерой нет воды"));
            assert!((1.5..5.0).contains(&(eye.y - level)), "{name}: камера в {} м над водой", eye.y - level);
            let a = yaw.to_radians();
            let d = Vec2::new(-a.sin(), -a.cos());
            for i in 0..8 {
                let q = at + d * i as f32 * 2.0;
                assert!(terrain::surface_y(q.x, q.y) < eye.y - 1.0, "{name}: земля перед камерой");
            }
            let trees = crate::nature::plan_area(crate::nature::Area { min: at - 70.0, max: at + 70.0 });
            let ahead = |p: &crate::nature::Placed| (p.pos.xz() - at).normalize_or_zero().dot(d) > 0.5;
            let trees: Vec<_> = trees.into_iter().filter(|p| p.kind == crate::nature::Kind::Palm).filter(ahead).collect();
            assert!(trees.len() > 10 && trees.iter().all(|t| t.pos.xz().distance(at) > 14.0), "{name}: деревья закрывают вид");
        }
        // Другие тесты рассчитывают на обычное зерно.
        terrain::set_world_seed(0);
    }

    /// Поиск видов для меню: `cargo test menu_spots -- --ignored --nocapture`. Точки над водой,
    /// перед которыми вода, а деревья не ближе 16 м.
    #[test]
    #[ignore]
    fn menu_spots() {
        use crate::nature::Kind;
        let _g = terrain::lock_seed(1);
        let (f, n) = terrain::amber_forests();
        println!("леса: {:?}", &f[..n]);
        let wet = |x: f32, z: f32| crate::water::surface_level(x, z).filter(|w| w - terrain::surface_y(x, z) > 0.6);
        for (name, amber, lo, hi) in [("пальмы", false, 40i32, 260i32), ("янтарный", true, 70, 1300)] {
            let mut found: Vec<(f32, Vec3, f32)> = Vec::new();
            let step = if amber { 12 } else { 8 };
            for z in (-hi..=hi).step_by(step) {
                for x in (-hi..=hi).step_by(step) {
                    let (fx, fz) = (x as f32, z as f32);
                    if x.abs().max(z.abs()) < lo || amber && terrain::amber_weight(fx, fz) < 0.3 && terrain::amber_weight(fx * 0.95, fz * 0.95) < 0.3 {
                        continue;
                    }
                    let Some(level) = wet(fx, fz) else { continue };
                    let at = Vec2::new(fx, fz);
                    let trees: Vec<Vec2> = crate::nature::plan_area(crate::nature::Area { min: at - 70.0, max: at + 70.0 }).into_iter().filter(|p| p.kind == Kind::Palm).map(|p| p.pos.xz()).collect();
                    if trees.len() < 12 || trees.iter().any(|t| t.distance(at) < 9.0) {
                        continue;
                    }
                    for k in 0..16 {
                        let a = k as f32 / 16.0 * std::f32::consts::TAU;
                        let d = Vec2::new(-a.sin(), -a.cos());
                        let cos = |t: &Vec2| (*t - at).normalize().dot(d);
                        if (1..6).any(|i| { let q = at + d * i as f32 * 2.5; wet(q.x, q.y).is_none() }) || trees.iter().any(|t| cos(t) > 0.5 && t.distance(at) < 16.0) {
                            continue;
                        }
                        let score: f32 = trees.iter().filter(|t| cos(t) > 0.65).filter(|t| !amber || terrain::amber_weight(t.x, t.y) > 0.6).map(|t| 1.0 - t.distance(at) / 90.0).sum();
                        found.push((score, Vec3::new(fx, level, fz), a.to_degrees()));
                    }
                }
            }
            found.sort_by(|a, b| b.0.total_cmp(&a.0));
            let mut shown: Vec<Vec3> = Vec::new();
            for (s, p, yaw) in found {
                if shown.len() < 6 && shown.iter().all(|q| q.distance(p) > 45.0) {
                    println!("{name}: {:.0},{:.1},{:.0} yaw {yaw:.0} счёт {s:.1} море {}", p.x, p.y, p.z, crate::water::is_sea(p.x, p.z));
                    shown.push(p);
                }
            }
        }
    }
}
