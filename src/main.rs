// В релизе без чёрного окна консоли (запуск с ярлыка).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

/// Сборка для разработки (фича `dev`, по умолчанию включена): отладочные команды, тестовый мир
/// и мир патча, подставные игроки. Для игроков: `cargo build --release --no-default-features`.
pub const DEV: bool = cfg!(feature = "dev");

mod amber;
mod atmosphere;
mod anvil;
mod books;
mod bucket;
mod building;
mod cabinet;
mod camera_shake;
mod camp;
mod chat;
mod commands;
mod craft;
mod death_system;
mod discord;
mod crystal;
mod cursor;
mod damage_fx;
mod drops;
mod dunes;
mod fishing;
mod hands;
mod effects;
mod falling_trees;
mod hud;
mod intro;
mod warning;
mod icon_atlas;
mod inventory;
mod locate;
mod map;
mod item_physics;
mod menu;
mod music;
mod critters;
mod mining;
mod motes;
mod nature;
mod irradiator;
mod lang;
mod light_fx;
mod farm;
mod level;
mod shop;
mod larbador;
mod pda;
mod par;
mod tour;
mod picture;
mod pick;
mod pixel;
mod pixel_near;
mod pixel_material;
mod player;
mod qol;
mod regen;
mod records;
mod rules;
mod save;
mod seacave;
mod shot;
mod sound;
mod subtitles;
mod showcase;
mod sky;
mod splash;
mod station_view;
mod style;
mod survival;
mod term_fx;
mod ui_flicker;
mod ui_idle;
mod ui_fade;
mod ui_fx;
mod ui_skin;
mod underwater;
mod viewmodel;
mod water;
mod water_fx;
mod window_mode;
mod loading;
mod net;
mod os_keys;
mod film;
mod frame_cap;
mod world;
mod structures;
mod sector;
mod patchworld;
mod testworld;
#[cfg(test)]
mod wiki_export;
#[cfg(test)]
mod model_sheet;

use bevy::prelude::*;
use bevy::window::{PresentMode, WindowResolution};

fn main() {
    if std::env::var_os("DREAMORE_SHOWCASE").is_some() {
        run_showcase();
        return;
    }
    log_crashes();
    let launch = save::Launch::from_env();
    let seed = match launch.seed {
        Some(s) => {
            world::terrain::set_world_seed(s);
            s
        }
        None => world::pick_seed(),
    };
    let settings = save::Settings::load();
    println!("Dreamore: зерно мира {seed}, запуск {:?}, язык {:?}", launch.start, settings.lang);
    let screen = match &launch.start {
        save::Start::Menu => menu::Screen::Main,
        // Для снимков меню: DREAMORE_SCREEN=main|worlds|settings|credits|pause|remote.
        save::Start::Shot => match std::env::var("DREAMORE_SCREEN").as_deref() {
            Ok("main") => menu::Screen::Main,
            Ok("worlds") => menu::Screen::Worlds,
            Ok("create") => menu::Screen::Create,
            Ok("settings") => menu::Screen::Settings,
            Ok("pause") => menu::Screen::Pause,
            Ok("remote") => menu::Screen::Remote,
            Ok("progress") => menu::Screen::Progress,
            _ => menu::Screen::Playing,
        },
        _ => menu::Screen::Playing,
    };
    let (slot, pending, flag) = match &launch.start {
        save::Start::Load(id) => (save::read_meta(id), Some(id.clone()), false),
        save::Start::New => (Some(save::Meta { kit: Some(save::NewWorldStart::from_env().kit), ..save::Meta::fresh(seed) }), None, true),
        _ => (None, None, false),
    };
    let mut app = App::new();
    // Ошибка в команде или системе (например, предмет уже исчез) — в лог, а не вылет.
    app.set_error_handler(bevy::ecs::error::warn);
    if launch.start == save::Start::New {
        app.insert_resource(save::NewWorldStart::from_env());
    }
    app.insert_resource(screen)
        .insert_resource(settings)
        .insert_resource(pixel::PixelSize(settings.pixel))
        .insert_resource(save::Slot(slot))
        .insert_resource(save::PendingLoad(pending))
        .insert_resource(save::SaveFlag(flag))
        .insert_resource(launch.clone())
        .add_plugins(
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        title: "Dreamore".into(),
                        resolution: {
                            // Для снимков можно задать размер окна: DREAMORE_WINDOW_SIZE=1920x1080.
                            let (w, h) = std::env::var("DREAMORE_WINDOW_SIZE")
                                .ok()
                                .and_then(|s| {
                                    let (w, h) = s.split_once('x')?;
                                    Some((w.parse().ok()?, h.parse().ok()?))
                                })
                                .unwrap_or((1280, 720));
                            WindowResolution::new(w, h)
                        },
                        present_mode: if std::env::var_os("DREAMORE_NOVSYNC").is_some() || !settings.vsync { PresentMode::AutoNoVsync } else { PresentMode::AutoVsync },
                        // Снимки: окно за краем экрана и без фокуса, курсор не трогаем.
                        position: if shot::offscreen() {
                            WindowPosition::At(IVec2::new(-6000, 0))
                        } else {
                            WindowPosition::Automatic
                        },
                        focused: !shot::offscreen(),
                        // Без значка на панели задач: снимок ничем не мигает.
                        skip_taskbar: shot::offscreen(),
                        // Как окно закрыли в прошлый раз (`window_mode`).
                        mode: window_mode::initial(&settings),
                        // Окно появляется, когда готовы первые кадры (`intro::show_window`): иначе
                        // Windows сначала показывает чёрный мусор с полосами.
                        visible: shot::offscreen(),
                        ..default()
                    }),
                    ..default()
                })
                .set(ImagePlugin::default_nearest())
                .set(par::pools())
                .set(AssetPlugin {
                    file_path: find_assets(),
                    ..default()
                }),
        )
        .add_plugins((pixel_near::NearPixelsPlugin, light_fx::LightFxPlugin))
        .add_plugins((
            pixel::PixelPlugin,
            world::WorldPlugin,
            nature::NaturePlugin,
            sky::SkyPlugin,
            player::PlayerPlugin,
            water::WaterPlugin,
            water_fx::WaterFxPlugin,
            splash::SplashPlugin,
            shot::ShotPlugin,
            chat::ChatPlugin,
            inventory::InventoryPlugin,
            hands::HandsPlugin,
            mining::MiningPlugin,
        ))
        .add_plugins((style::StylePlugin, lang::LangPlugin, ui_fx::UiFxPlugin, ui_fade::UiFadePlugin, cursor::CursorPlugin))
        .add_plugins(craft::CraftPlugin)
        .add_plugins((drops::DropsPlugin, item_physics::ItemPhysicsPlugin, fishing::FishingPlugin, save::SavePlugin, menu::MenuPlugin))
        .add_plugins((music::MusicPlugin, sound::SoundPlugin, subtitles::SubtitlesPlugin, damage_fx::DamageFxPlugin, motes::MotesPlugin))
        .add_plugins((survival::SurvivalPlugin, death_system::DeathPlugin))
        .add_plugins((camp::CampPlugin, picture::PicturePlugin, ui_idle::UiIdlePlugin))
        .add_plugins((viewmodel::ViewmodelAnimPlugin, icon_atlas::IconAtlasPlugin, ui_skin::UiSkinPlugin, hud::HudPlugin, effects::EffectsPlugin, anvil::AnvilPlugin, books::BooksPlugin, records::RecordsPlugin))
        .add_plugins((pixel_material::PixelMaterialPlugin, crystal::CrystalPlugin))
        .add_plugins((rules::RulesPlugin, pick::PickPlugin, qol::QolPlugin))
        .add_plugins(map::MapPlugin)
        .add_plugins(os_keys::OsKeysPlugin)
        .add_plugins((pda::PdaPlugin, tour::TourPlugin))
        .add_plugins(larbador::LarbadorPlugin)
        .add_plugins(irradiator::IrradiatorPlugin)
        .add_plugins(discord::DiscordPlugin)
        .add_plugins(net::NetPlugin)
        .add_plugins(shop::ShopPlugin)
        .add_plugins(level::LevelPlugin)
        .add_plugins(farm::FarmPlugin)
        .add_plugins(bucket::BucketPlugin)
        .add_plugins(station_view::StationViewPlugin)
        .add_plugins(critters::CrittersPlugin)
        .add_plugins(sector::SectorPlugin)
        .add_plugins(term_fx::TermFxPlugin)
        .add_plugins(ui_flicker::UiFlickerPlugin)
        .add_plugins(falling_trees::FallingTreesPlugin)
        .add_plugins(atmosphere::AtmospherePlugin)
        .add_plugins(building::BuildingPlugin)
        .add_plugins(underwater::UnderwaterContentPlugin)
        .add_plugins(dunes::DunesPlugin)
        .add_plugins((intro::IntroPlugin, warning::WarningPlugin))
        .add_plugins((amber::AmberPlugin, camp::sulfur::SulfurPlugin, locate::LocatePlugin, seacave::SeaCavePlugin, structures::StructuresPlugin, testworld::TestWorldPlugin, patchworld::PatchWorldPlugin))
        .add_plugins((window_mode::WindowModePlugin, film::FilmPlugin, frame_cap::FrameCapPlugin, loading::LoadingPlugin))
        .add_systems(Update, window_icon)
        .run();
}

/// Вылет пишется в `%APPDATA%/Dreamore/crash.log`: у релиза консоли нет.
fn log_crashes() {
    let old = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        use std::io::Write;
        let when = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let trace = std::backtrace::Backtrace::force_capture();
        let _ = std::fs::create_dir_all(save::root());
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(save::root().join("crash.log")) {
            let _ = writeln!(f, "--- {when}
{info}
{trace}
");
        }
        old(info);
    }));
}

/// Значок окна (панель задач, заголовок): ставится один раз, когда окно создано.
/// Сцена-витрина пиксельного облика без игры (src/showcase.rs).
fn run_showcase() {
    let shots = std::env::var_os("DREAMORE_SHOWCASE_SHOTS").is_some();
    App::new()
        .add_plugins(
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        title: "Dreamore showcase".into(),
                        // Снимки в 1920x1080: картинка ровно 480x270, 4 точки на пиксель.
                        resolution: {
                            let (w, h) = std::env::var("DREAMORE_WINDOW_SIZE")
                                .ok()
                                .and_then(|s| {
                                    let (w, h) = s.split_once('x')?;
                                    Some((w.parse().ok()?, h.parse().ok()?))
                                })
                                .unwrap_or(if shots { (1920, 1080) } else { (1280, 720) });
                            WindowResolution::new(w, h)
                        },
                        // Съёмка не мешает человеку: окно за краем экрана и без фокуса.
                        position: if shots { WindowPosition::At(IVec2::new(-6000, 0)) } else { WindowPosition::Automatic },
                        focused: !shots,
                        skip_taskbar: shots,
                        ..default()
                    }),
                    ..default()
                })
                .set(ImagePlugin::default_nearest())
                .set(AssetPlugin { file_path: find_assets(), ..default() }),
        )
        .add_message::<chat::ChatCommand>()
        .add_plugins((pixel::PixelPlugin, pixel_material::PixelMaterialPlugin, crystal::CrystalPlugin, showcase::ShowcasePlugin))
        .run();
}

fn window_icon(
    mut done: Local<bool>,
    _main_thread: bevy::ecs::system::NonSendMarker,
    windows: Query<Entity, With<bevy::window::PrimaryWindow>>,
) {
    const ICON: &[u8] = include_bytes!("../assets/icon64.rgba");
    if *done {
        return;
    }
    let Ok(e) = windows.single() else {
        return;
    };
    bevy::winit::WINIT_WINDOWS.with_borrow(|ww| {
        if let Some(w) = ww.get_window(e) {
            w.set_window_icon(winit::window::Icon::from_rgba(ICON.to_vec(), 64, 64).ok());
            *done = true;
        }
    });
}

/// Папка assets: ищется вверх от exe, чтобы игра запускалась с ярлыка без BEVY_ASSET_ROOT.
/// Если задан BEVY_ASSET_ROOT или ничего не найдено, обычное поведение Bevy.
/// Папка assets на диске (та же, что у AssetPlugin).
pub fn assets_dir() -> std::path::PathBuf {
    let p = std::path::PathBuf::from(find_assets());
    match std::env::var_os("BEVY_ASSET_ROOT") {
        Some(root) if p.is_relative() => std::path::PathBuf::from(root).join(p),
        _ => p,
    }
}

fn find_assets() -> String {
    if std::env::var_os("BEVY_ASSET_ROOT").is_none()
        && let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe
            .ancestors()
            .skip(1)
            .find(|d| d.join("assets").join("shaders").is_dir())
    {
        return dir.join("assets").to_string_lossy().into_owned();
    }
    "assets".into()
}
