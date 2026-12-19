//! Финал «The Last Sector» (DESIGN §15.1): прочитаны все терминалы сектора и окно закрыто —
//! экран темнеет, печатается `TWILIGHT — EXPERIMENT COMPLETED` / `PLAYER_1 — STATUS UNKNOWN`,
//! затем титры в стиле терминала (Prerelease Update Part 2, этап 4): зелёный моноширинный текст
//! с мерцанием ЭЛТ (`ui_flicker::Terminal`), строки развёртки, прокрутка
//! рывками 15 раз в секунду. Потом финальная сцена: значок, надпись DREAMORE и DEMO плавно появляются
//! маленькими, на `BOOM` резко вырастают, из них вылетают символы-звёздочки; всё медленно качается
//! на ±3,5° и плывёт. Через `ASK` — `CONTINUE? (Y/N)` как в терминале смерти:
//! N — в главное меню, Y — дальше по миру в режиме наблюдателя. Один раз на мир (`SectorState::ended`).
//!
//! Время финала идёт по позиции песни титров (`AudioSink::position`), поэтому моменты ниже точны
//! относительно начала песни: под них пишется музыка (таблица — `docs/CREDITS_TIMING.md`).
//! Нет песни или она кончилась — время идёт по часам. Пропуск — кружок слева снизу (пробел, Enter, Esc, Shift,
//! Ctrl, ЛКМ, ПКМ: нажатие +30 %, удержание плавно), полный — к логотипу за 0,6 с до дропа.
//! Пока идёт финал, все остальные звуки игры заглушены (`hush`). Повтор — `/sector ending`.

use super::SectorState;
use crate::books::Books;
use bevy::asset::RenderAssetUsages;
use bevy::audio::AudioSink;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

// ---- Таймлайн, секунды от начала финала (= от начала песни) ----
/// Экран темнеет.
const DARK: f32 = 1.5;
/// Печать первой и второй строки.
const LINE1: f32 = 2.0;
const LINE2: f32 = 4.6;
/// Строки гаснут.
const LINES_OFF: f32 = 8.2;
/// Титры: с этого момента текст выезжает снизу и за `ROLL_SECS` полностью уходит вверх.
pub const CREDITS_FROM: f32 = 9.0;
pub const ROLL_SECS: f32 = BOOM - 3.0 - CREDITS_FROM;
/// Финальная сцена: значок, надпись, DEMO появляются по очереди за `FADE` секунд.
pub const FINAL: f32 = BOOM - 3.0;
pub const TITLE_IN: f32 = FINAL + 0.6;
pub const DEMO_IN: f32 = FINAL + 1.2;
const FADE: f32 = 1.2;
/// Резкое увеличение и вылет частиц: первый удар баса в песне титров (1:05.06, замер по `credits.ogg`).
/// От него отсчитано всё остальное: появление логотипа за 3 с до удара, конец прокрутки там же.
pub const BOOM: f32 = 65.05;
/// Вопрос CONTINUE? (Y/N).
pub const ASK: f32 = BOOM + 12.0;

/// Шаги прокрутки в секунду: «низкочастотная» прокрутка, как у старого терминала.
const STEP_HZ: f32 = 15.0;
/// Размер до и после удара, длительность рывка и отскока.
const SMALL: f32 = 0.55;
const OVERSHOOT: f32 = 1.08;
const SNAP: f32 = 0.12;
const SETTLE: f32 = 0.5;
/// Покачивание (градусы, период) и дрейф (px, периоды по x и y).
const SWAY_DEG: f32 = 3.5;
const SWAY_PERIOD: f32 = 7.3;
const DRIFT: Vec2 = Vec2::new(16.0, 10.0);
const DRIFT_PERIOD: Vec2 = Vec2::new(9.1, 6.4);
/// Частицы: залп при ударе и потом редкие, по `TRICKLE` в секунду.
const BURST: u32 = 120;
const TRICKLE: f32 = 5.0;

/// Пропуск титров кружком: клавиши и кнопки мыши, доля за нажатие, за секунду удержания,
/// сколько уходит в секунду без нажатий; куда перематывает (логотип уже виден, до дропа 0,6 с).
const SKIP_KEYS: [KeyCode; 7] =
    [KeyCode::Space, KeyCode::Enter, KeyCode::Escape, KeyCode::ShiftLeft, KeyCode::ShiftRight, KeyCode::ControlLeft, KeyCode::ControlRight];
const SKIP_MOUSE: [MouseButton; 2] = [MouseButton::Left, MouseButton::Right];
const SKIP_PRESS: f32 = 0.15;
const SKIP_HOLD: f32 = 0.45;
const SKIP_DRAIN: f32 = 0.22;
pub const SKIP_TO: f32 = BOOM - 0.6;
/// Кружок: размер (px); при нажатии дёргается — толчок размера и дрожь (px), затухает за `SKIP_TWITCH_SECS`.
const SKIP_SIZE: f32 = 64.0;
const SKIP_PUNCH: f32 = 0.2;
const SKIP_SHAKE: f32 = 4.0;
const SKIP_TWITCH_SECS: f32 = 0.25;
/// Картинки разделов: шевелятся `ART_FPS` раз в секунду, сдвиг (px) и наклон (градусы).
const ART_FPS: f32 = 5.0;
const ART_DRIFT: Vec2 = Vec2::new(7.0, 5.0);
const ART_DEG: f32 = 2.5;
/// Буквы в секунду.
const TYPE: f32 = 14.0;

const TOP: &str = "TWILIGHT — EXPERIMENT COMPLETED";
const BOTTOM: &str = "PLAYER_1 — STATUS UNKNOWN";

/// Блок титров: заголовок раздела, строки и картинка сбоку (`credits_art`), едет вместе с текстом.
struct Block {
    head: &'static str,
    lines: &'static [&'static str],
    art: &'static str,
    /// Картинка справа (иначе слева).
    right: bool,
}

use super::credits_art as art;

const BLOCKS: &[Block] = &[
    Block { head: "> ИДЕЯ, ДИЗАЙН, СЮЖЕТ", lines: &["Pixel Potato"], art: art::CRYSTAL, right: false },
    Block { head: "> КОД И ГРАФИКА", lines: &["Pixel Potato", "Claude (Anthropic)"], art: art::PICKAXE, right: true },
    Block {
        head: "> МУЗЫКА",
        lines: &["Треки биомов — Pixel Potato", "Пластинки — Pixel Potato", "Титры — Pixel Potato", "Меню — Pixel Potato", "It's Raining Tacos — Parry Gripp"],
        art: art::RECORD,
        right: false,
    },
    Block { head: "> ТАБЛИЦА ЛАРБАДОРА", lines: &["только настоящие минералы", "(пока что)"], art: art::TABLE, right: true },
    Block {
        head: "> ОТСЫЛКИ",
        lines: &["Картина: Boyfriend —", "Friday Night Funkin' (The Funkin' Crew)", "Нубы в ящике — Roblox"],
        art: art::FISH,
        right: false,
    },
    Block { head: "> ДВИЖОК", lines: &["Bevy", "Rust"], art: art::MINECART, right: true },
    Block { head: "> ОТДЕЛЬНОЕ СПАСИБО", lines: &["всем, кто дошёл до сектора"], art: art::PALM, right: false },
];

/// Картинки разделов: шрифт (% высоты экрана) и ширина места под картинку с каждой стороны.
const ART_FONT: f32 = 1.45;
const ART_SLOT: f32 = 22.0;

/// Финал идёт (для курсора: `player::cursor_capture` отпускает мышь; `music` глушит музыку биома).
static PLAYING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn playing() -> bool {
    PLAYING.load(std::sync::atomic::Ordering::Relaxed)
}

/// Музыка титров: первый mp3/ogg из `assets/music/credits/` (нет файла — тишина).
#[derive(Component)]
pub(super) struct EndMusic;

fn song() -> Option<String> {
    let dir = crate::assets_dir().join("music").join("credits");
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let n = e.file_name().into_string().ok()?;
            let ext = n.rsplit('.').next()?.to_ascii_lowercase();
            (ext == "mp3" || ext == "ogg").then(|| format!("music/credits/{n}"))
        })
        .collect();
    v.sort();
    v.into_iter().next()
}

/// Песня загружается заранее, чтобы начаться в тот же кадр, что и финал.
/// Вторая — «The Final Breath»: играет по кругу, если песня титров кончилась, а игрок всё ещё не выбрал Y/N.
#[derive(Resource)]
pub(super) struct EndSong(Option<Handle<AudioSource>>, Option<Handle<AudioSource>>);

/// Музыка ожидания ответа (`assets/music/credits_wait/final_breath.mp3`).
#[derive(Component)]
pub(super) struct EndWait;

/// Включает и выключает музыку титров вместе с финалом. Один раз, без повтора: картинка идёт по ней.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn music(
    mut commands: Commands,
    mut end: ResMut<Ending>,
    song: Option<Res<EndSong>>,
    settings: Res<crate::save::Settings>,
    q: Query<Entity, With<EndMusic>>,
    main: Query<&AudioSink, With<EndMusic>>,
    wait: Query<Entity, With<EndWait>>,
    mut wait_sink: Query<(Entity, &mut AudioSink), (With<EndWait>, Without<EndMusic>)>,
    sources: Res<Assets<AudioSource>>,
    time: Res<Time>,
    mut wait_len: Local<Option<std::sync::Arc<std::sync::Mutex<Option<f32>>>>>,
    mut gap: Local<f32>,
) {
    PLAYING.store(end.t.is_some(), std::sync::atomic::Ordering::Relaxed);
    match (end.t.is_some(), q.is_empty()) {
        (true, true) if !end.started => {
            end.started = true;
            end.lost_sync = true;
            // Съёмка ролика (`film`): песни нет, время по шагу кадра.
            if let Some(h) = song.as_ref().and_then(|s| s.0.clone()).filter(|_| film_dir().is_none()) {
                // Финал начат не с нуля (DREAMORE_ENDING=сек): песня с той же секунды.
                let from = end.t.unwrap_or(0.0);
                end.lost_sync = false;
                end.offset = from;
                let vol = bevy::audio::Volume::Linear(settings.music_volume());
                let start = std::time::Duration::from_secs_f32(from);
                commands.spawn((EndMusic, AudioPlayer::new(h), PlaybackSettings::ONCE.with_volume(vol).with_start_position(start)));
            }
        }
        (false, _) => {
            end.started = false;
            end.restart = false;
            for e in q.iter().chain(&wait) {
                commands.entity(e).despawn();
            }
        }
        _ => {}
    }
    // Пропуск: песня запускается заново с `SKIP_TO` (перемотка ogg в rodio не работает).
    if end.restart {
        end.restart = false;
        for e in &q {
            commands.entity(e).despawn();
        }
        if let Some(h) = song.as_ref().and_then(|s| s.0.clone()) {
            end.offset = SKIP_TO;
            let vol = bevy::audio::Volume::Linear(settings.music_volume());
            let start = std::time::Duration::from_secs_f32(SKIP_TO);
            commands.spawn((EndMusic, AudioPlayer::new(h), PlaybackSettings::ONCE.with_volume(vol).with_start_position(start)));
        }
    }
    // Ждём ответа, а песня титров доиграла — включается «The Final Breath» по кругу:
    // каждый круг медленно нарастает с тишины и затихает к концу, между кругами пауза `WAIT_GAP`.
    let done = main.single().is_ok_and(|s| s.empty()) || (end.started && q.is_empty() && main.is_empty());
    let Some(h) = song.and_then(|s| s.1.clone()) else { return };
    if wait_len.is_none() && let Some(src) = sources.get(&h) {
        *wait_len = Some(song_len(src));
    }
    let len = wait_len.as_ref().and_then(|l| *l.lock().unwrap());
    for (e, mut s) in &mut wait_sink {
        if s.empty() {
            commands.entity(e).despawn();
            *gap = 0.0;
            continue;
        }
        let pos = s.position().as_secs_f32();
        let fade = (pos / WAIT_FADE_IN).min(1.0) * len.map_or(1.0, |l| ((l - pos) / WAIT_FADE_OUT).clamp(0.0, 1.0));
        s.set_volume(bevy::audio::Volume::Linear(settings.music_volume() * fade * fade));
    }
    *gap += time.delta_secs();
    if end.ask.is_some() && done && wait.is_empty() && *gap >= WAIT_GAP {
        commands.spawn((EndWait, AudioPlayer::new(h), PlaybackSettings::ONCE.with_volume(bevy::audio::Volume::Linear(0.0))));
    }
}

/// «The Final Breath»: нарастание с начала, затихание к концу (с) и пауза между кругами.
const WAIT_FADE_IN: f32 = 6.0;
const WAIT_FADE_OUT: f32 = 8.0;
const WAIT_GAP: f32 = 1.5;

/// Длина песни в секундах: из заголовка файла, а если её там нет — подсчётом в отдельном потоке.
fn song_len(src: &AudioSource) -> std::sync::Arc<std::sync::Mutex<Option<f32>>> {
    use bevy::audio::{Decodable, Source};
    let out = std::sync::Arc::new(std::sync::Mutex::new(None));
    let dec = src.decoder();
    if let Some(d) = dec.total_duration() {
        *out.lock().unwrap() = Some(d.as_secs_f32());
        return out;
    }
    let res = out.clone();
    std::thread::spawn(move || {
        let per_sec = dec.channels().get() as f32 * dec.sample_rate().get() as f32;
        let n = dec.count() as f32;
        *res.lock().unwrap() = Some(n / per_sec);
    });
    out
}

/// Звук, заглушённый на время финала (`hush`).
#[derive(Component)]
pub(super) struct Hushed;

/// Пока идёт финал, слышна только песня титров: все остальные звуки (КПК, шаги, окружение,
/// пластинки) глушатся, а после финала возвращаются с той громкостью, которую им успели задать.
/// Идёт в `Last`, после того как Bevy создал новые проигрыватели в этом кадре.
#[allow(clippy::type_complexity)]
pub(super) fn hush(
    mut commands: Commands,
    mut sinks: Query<(Entity, &mut AudioSink, Has<Hushed>), (Without<EndMusic>, Without<EndWait>)>,
    mut spatial: Query<(Entity, &mut bevy::audio::SpatialAudioSink, Has<Hushed>), (Without<EndMusic>, Without<EndWait>)>,
) {
    let on = playing();
    for (e, mut s, hushed) in &mut sinks {
        if on && !hushed {
            s.mute();
            commands.entity(e).try_insert(Hushed);
        } else if !on && hushed {
            s.unmute();
            commands.entity(e).try_remove::<Hushed>();
        }
    }
    for (e, mut s, hushed) in &mut spatial {
        if on && !hushed {
            s.mute();
            commands.entity(e).try_insert(Hushed);
        } else if !on && hushed {
            s.unmute();
            commands.entity(e).try_remove::<Hushed>();
        }
    }
}

/// Съёмка финала для ролика (только `dev`): `DREAMORE_ENDING_FILM=папка`, вместе с `DREAMORE_ENDING=сек`.
/// Время идёт ровно 1/60 с за кадр (`TimeUpdateStrategy`), каждый кадр — `f00000.png`; песня не играет,
/// её накладывает ffmpeg с той же секунды (`scripts/ending_film.ps1`). `DREAMORE_ENDING_FILM_TO=сек` — конец.
pub(super) fn film_dir() -> Option<String> {
    if !crate::DEV {
        return None;
    }
    std::env::var("DREAMORE_ENDING_FILM").ok()
}

pub(super) fn film(mut commands: Commands, end: Res<Ending>, mut n: Local<Option<u32>>, mut exit: MessageWriter<AppExit>) {
    use bevy::render::view::screenshot::{Screenshot, save_to_disk};
    let Some(dir) = film_dir() else { return };
    let Some(t) = end.t else { return };
    let to: f32 = std::env::var("DREAMORE_ENDING_FILM_TO").ok().and_then(|v| v.parse().ok()).unwrap_or(80.0);
    let Some(k) = n.as_mut() else {
        // Первый кадр финала: дальше время по шагу кадра, а не по часам.
        commands.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(std::time::Duration::from_secs_f64(1.0 / 60.0)));
        let _ = std::fs::create_dir_all(&dir);
        info!("FILM финал с {t:.2} с в {dir}");
        *n = Some(0);
        return;
    };
    if *k == 0 {
        // Отсюда ffmpeg берёт секунду песни для звука.
        info!("FILM START {t:.4}");
    }
    commands.spawn(Screenshot::primary_window()).observe(save_to_disk(format!("{dir}/f{k:05}.png")));
    *k += 1;
    if t >= to {
        info!("FILM готово: {k} кадров, до {t:.2} с");
        exit.write(AppExit::Success);
    }
}

/// Идёт финал: секунды с начала.
#[derive(Resource, Default)]
pub struct Ending {
    pub t: Option<f32>,
    /// Титры кончились: ждём Y или N (секунды с появления вопроса).
    pub ask: Option<f32>,
    /// Песня запущена в этом показе.
    started: bool,
    /// Время больше не берётся из песни (её нет, кончилась или не перемоталась).
    lost_sync: bool,
    /// Песню надо запустить заново с `SKIP_TO`; с какой секунды песни начат текущий проигрыватель.
    restart: bool,
    offset: f32,
    /// Заполнение кружка пропуска (0..1) и секунды с последнего нажатия (для подпрыгивания).
    pub skip: f32,
    pub bump: f32,
    /// Сколько частиц уже выпущено.
    sparks: u32,
}

/// Строка вопроса (прячется, пока идут титры).
#[derive(Component)]
pub(super) struct EndAsk;
/// Мигающий курсор `_` в конце вопроса.
#[derive(Component)]
pub(super) struct EndCaret;
/// Буква-ответ: true — Y, false — N. Под курсором увеличивается, клик — ответ.
#[derive(Component)]
pub(super) struct EndKey(bool);

/// Зелёный терминала смерти, тусклый для картинок и красный для PLAYER_1.
const GREEN: Color = crate::death_system::GREEN;
const DIM: Color = Color::srgb(0.24, 0.82, 0.40);
const PALE: Color = Color::srgb(0.80, 1.0, 0.84);
/// Строки титров: ярче зелёного терминала смерти (просьба «поярче» 2026-12-10).
const BRIGHT: Color = Color::srgb(0.36, 1.0, 0.52);
/// Свечение Y и N под курсором.
const GLOW_Y: Color = Color::srgb(0.35, 1.0, 0.48);
const GLOW_N: Color = Color::srgb(1.0, 0.30, 0.26);
const LIT_Y: Color = Color::srgb(0.80, 1.0, 0.84);
const LIT_N: Color = Color::srgb(1.0, 0.66, 0.62);
/// Надпись DREAMORE DEMO под курсором: во столько раз больше и скорость.
const WORD_HOVER: f32 = 1.12;
/// Насколько значок отстаёт от надписи после появления вопроса (с) и за сколько отставание набирается.
const ICON_LAG: f32 = 0.35;
const LAG_RAMP: f32 = 1.5;
const RED: Color = Color::srgb(0.95, 0.22, 0.20);
/// Увеличение буквы под курсором и скорость.
const HOVER_SCALE: f32 = 1.35;
const HOVER_SPEED: f32 = 12.0;

#[derive(Component)]
pub(super) struct EndRoot;
#[derive(Component)]
pub(super) struct EndLine(u8);
#[derive(Component)]
pub(super) struct EndRoll;
/// Строка состояния сверху: `> credits.log [#####.....] 47%`.
#[derive(Component)]
pub(super) struct EndHeader;
/// Группа финальной сцены (качается и плывёт целиком).
#[derive(Component)]
pub(super) struct EndFinal;
/// Части финальной сцены: 0 — значок, 1 — надпись, 2 — DEMO.
#[derive(Component)]
pub(super) struct EndPart(u8);
/// Значок D: после вопроса качается с небольшим отставанием от надписи.
#[derive(Component)]
pub(super) struct EndIcon;
/// Надпись DREAMORE с DEMO: увеличивается под курсором.
#[derive(Component)]
pub(super) struct EndWord;
/// Копия буквы Y (true) или N для свечения и её прозрачность при полном свечении.
#[derive(Component)]
pub(super) struct EndGlow(bool, f32);
/// Сама буква Y (true) или N.
#[derive(Component)]
pub(super) struct EndKeyText(bool);
/// Надпись CONTINUE?: растёт и чуть светится под курсором, клик ничего не делает.
#[derive(Component)]
pub(super) struct EndContinue;
/// Копия CONTINUE? для свечения (прозрачность при полном свечении) и сама надпись.
#[derive(Component)]
pub(super) struct EndContGlow(f32);
#[derive(Component)]
pub(super) struct EndContText;
/// Кружок пропуска: картинка-наклейка, перерисовывается каждый кадр (`skip_label`).
#[derive(Component)]
pub(super) struct EndSkip(Handle<Image>);
/// Картинка раздела (номер — для своей фазы покачивания).
#[derive(Component)]
pub(super) struct EndArt(u8);
/// Рамка с волной по бокам титров (0 — слева, 1 — справа): картинка из символов разной плотности.
#[derive(Component)]
pub(super) struct EndPanel(u8);
/// Слой частиц.
#[derive(Component)]
pub(super) struct EndSparks;
#[derive(Component)]
pub(super) struct Spark {
    born: f32,
    life: f32,
    from: Vec2,
    vel: Vec2,
    spin: f32,
}

fn typed(s: &str, t: f32) -> String {
    s.chars().take((t.max(0.0) * TYPE) as usize).collect()
}

fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

fn hash(a: u32) -> f32 {
    let mut x = a.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x & 0xFFFF) as f32 / 65535.0
}

/// Размер группы в момент `t`: мелко до удара, рывок с перелётом, потом спокойно 1.
pub fn scale_at(t: f32) -> f32 {
    let u = t - BOOM;
    if u < 0.0 {
        SMALL
    } else if u < SNAP {
        let k = 1.0 - (1.0 - u / SNAP).powi(3);
        SMALL + (OVERSHOOT - SMALL) * k
    } else {
        OVERSHOOT + (1.0 - OVERSHOOT) * smooth((u - SNAP) / (SETTLE - SNAP))
    }
}

/// Сдвиг (px) и наклон (градусы) группы: плавно, без скачков, с плавным началом.
fn sway_at(t: f32) -> (Vec2, f32) {
    let u = (t - FINAL).max(0.0);
    let ramp = smooth(u / 2.0);
    let tau = std::f32::consts::TAU;
    let off = Vec2::new((u * tau / DRIFT_PERIOD.x).sin() * DRIFT.x, (u * tau / DRIFT_PERIOD.y).sin() * DRIFT.y) * ramp;
    (off, (u * tau / SWAY_PERIOD).sin() * SWAY_DEG * ramp)
}

/// Доля пройденной прокрутки (0..1) рывками `STEP_HZ` раз в секунду.
pub fn roll_at(t: f32) -> f32 {
    if t >= FINAL {
        return 1.0;
    }
    let u = ((t - CREDITS_FROM).max(0.0) * STEP_HZ).floor() / STEP_HZ;
    (u / ROLL_SECS).min(1.0)
}

/// Рамки по бокам: размер сетки символов, шрифт (% высоты экрана), отступ сверху, кадров волны в секунду.
const PANEL_COLS: usize = 26;
const PANEL_ROWS: usize = 44;
const PANEL_FONT: f32 = 1.6;
const PANEL_TOP: f32 = 9.0;
const PANEL_FPS: f32 = 10.0;
/// Символы от пустого к самому плотному, как у программ «картинка в символы».
const RAMP: &[u8] = b" .:-=+*#%@";

/// Кадр рамки с волной: высокая рамка открытая снизу, кривые стенки «от руки», внутри у верха волна.
/// Яркость клетки — по расстоянию до ближайшей линии, символ — по яркости.
pub fn panel_art(frame: u32, mirror: bool) -> String {
    let ph = frame as f32 * 0.55;
    let top = 1.5;
    let wob = |y: f32, s: f32| 0.45 * (y * 0.23 + s).sin() + 0.25 * (y * 0.61 + s * 2.3).sin();
    let mut out = String::with_capacity((PANEL_COLS + 1) * PANEL_ROWS);
    for row in 0..PANEL_ROWS {
        let y = row as f32 + 0.5;
        for col in 0..PANEL_COLS {
            let c = if mirror { PANEL_COLS - 1 - col } else { col } as f32 + 0.5;
            let left = 2.0 + wob(y, 0.7);
            let right = PANEL_COLS as f32 - 2.5 + wob(y, 2.9);
            // Верх рамки чуть наклонён вверх вправо, стенки идут вниз до края.
            let top_y = top + (1.0 - c / PANEL_COLS as f32) * 0.8;
            // Стенки — толщина по ширине клетки, верх и волна — по высоте строки (иначе линия рвётся).
            let mut b: f32 = 0.0;
            if y >= top_y - 0.5 {
                b = b.max(1.0 - (c - left).abs() / 1.3).max(1.0 - (c - right).abs() / 1.3);
            }
            if c > left - 0.5 && c < right + 0.5 {
                b = b.max(1.0 - (y - top_y).abs() / 0.9);
            }
            // Волна внутри у верха: два слоя синуса, бегут по кадрам.
            if c > left + 1.2 && c < right - 1.2 {
                let wy = top + 6.0 + 0.75 * (c * 0.36 - ph).sin() + 0.25 * (c * 0.9 + ph * 1.6).sin();
                b = b.max(1.0 - (y - wy).abs() / 1.2);
            }
            let b = b.clamp(0.0, 1.0);
            out.push(RAMP[(b * (RAMP.len() - 1) as f32).round() as usize] as char);
        }
        if row + 1 < PANEL_ROWS {
            out.push('\n');
        }
    }
    out
}

/// Рамки едут в титрах вместе с текстом; пока титры идут, волна меняется `PANEL_FPS` раз в секунду.
pub(super) fn panels(end: Res<Ending>, mut q: Query<(&EndPanel, &mut Text)>) {
    let Some(t) = end.t.filter(|t| (CREDITS_FROM..FINAL).contains(t)) else { return };
    let frame = ((t - CREDITS_FROM) * PANEL_FPS) as u32;
    for (p, mut txt) in &mut q {
        let s = panel_art(frame + p.0 as u32 * 7, p.0 == 1);
        if txt.0 != s {
            txt.0 = s;
        }
    }
}

/// Кружок пропуска (виден, пока можно пропустить) и покачивание картинок разделов рывками `ART_FPS`.
#[allow(clippy::type_complexity)]
pub(super) fn skip_and_art(
    end: Res<Ending>,
    time: Res<Time>,
    mut images: ResMut<Assets<Image>>,
    mut skip: Query<(&EndSkip, &mut Node, &mut UiTransform), Without<EndArt>>,
    mut arts: Query<(&EndArt, &mut UiTransform), Without<EndSkip>>,
) {
    let t = end.t.unwrap_or(0.0);
    let on = end.t.is_some() && end.ask.is_none() && t < SKIP_TO;
    if let Ok((label, mut n, mut tf)) = skip.single_mut() {
        let d = if on { Display::Flex } else { Display::None };
        if n.display != d {
            n.display = d;
        }
        // Дёрганье: толчок размера и дрожь в стороны, быстро затухают.
        let k = if end.skip > 0.0 { (1.0 - end.bump / SKIP_TWITCH_SECS).max(0.0) } else { 0.0 };
        let k = k * k;
        let jitter = Vec2::new((end.bump * 90.0).sin(), (end.bump * 70.0 + 1.3).cos()) * SKIP_SHAKE * k;
        tf.scale = Vec2::splat(1.0 + SKIP_PUNCH * k);
        tf.translation = Val2::px(jitter.x.round(), jitter.y.round());
        if on && let Some(mut img) = images.get_mut(&label.0) {
            img.data = Some(skip_label_pixels(end.skip, time.elapsed_secs()));
        }
    }
    // Картинки: как логотип — наклон и дрейф, но рывками 5 раз в секунду, у каждой своя фаза.
    let q = (t * ART_FPS).floor() / ART_FPS;
    let tau = std::f32::consts::TAU;
    for (a, mut tf) in &mut arts {
        let ph = a.0 as f32 * 1.7;
        let off = Vec2::new((q * tau / 4.3 + ph).sin(), (q * tau / 3.1 + ph * 0.6).sin()) * ART_DRIFT;
        // Титры не идут — картинки стоят: лишняя правка будила раскладку всего интерфейса (`ui_idle`).
        let rotation = Rot2::degrees((q * tau / 5.2 + ph).sin() * ART_DEG);
        tf.set_if_neq(UiTransform { translation: Val2::px(off.x.round(), off.y.round()), rotation, ..*tf });
    }
}

/// Наклейка пластинки для кружка пропуска: размер в пикселях картинки.
const LABEL_PX: u32 = 128;

fn skip_label(fill: f32, t: f32) -> Image {
    let size = Extent3d { width: LABEL_PX, height: LABEL_PX, depth_or_array_layers: 1 };
    Image::new(size, TextureDimension::D2, skip_label_pixels(fill, t), TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::default())
}

/// Кадр кружка: кольцо с дыркой посередине, как у здоровья и голода (`hud::ring_image`), но круглое.
/// Заливка идёт от низа по часовой стрелке, от тёмно-зелёного к яркому, на конце светлая кромка.
pub fn skip_label_pixels(fill: f32, _t: f32) -> Vec<u8> {
    let n = LABEL_PX as usize;
    let mut out = vec![0u8; n * n * 4];
    let rgb = |c: Color| {
        let a = c.to_srgba().to_f32_array();
        [a[0], a[1], a[2]]
    };
    let (green, pale, dim) = (rgb(GREEN), rgb(PALE), rgb(DIM));
    let dark = [green[0] * 0.35, green[1] * 0.35, green[2] * 0.35];
    let half = n as f32 / 2.0;
    let (r_out, r_in) = (half - 1.5, half * 0.56);
    let frac = fill.clamp(0.0, 1.0);
    let cov = |edge: f32, r: f32| (edge - r + 0.5).clamp(0.0, 1.0);
    for py in 0..n {
        for px in 0..n {
            let x = px as f32 + 0.5 - half;
            let y = py as f32 + 0.5 - half;
            let r = (x * x + y * y).sqrt();
            // Внутри кольца: между дыркой и внешним краем, со сглаживанием в пиксель.
            let alpha = cov(r_out + 1.0, r) * (1.0 - cov(r_in - 1.0, r));
            if alpha <= 0.0 {
                continue;
            }
            // Доля по кругу от низа по часовой (y вниз) и покрытие заливкой со сглаженным концом.
            let f = ((x.atan2(-y) + std::f32::consts::PI + std::f32::consts::TAU) % std::f32::consts::TAU) / std::f32::consts::TAU;
            let arc = (frac - f) * std::f32::consts::TAU * r;
            let on = if frac <= 0.0 { 0.0 } else if frac >= 1.0 { 1.0 } else { (arc + 0.5).clamp(0.0, 1.0) };
            let t = (f / frac.max(0.02)).clamp(0.0, 1.0);
            let mut c = [0.0; 3];
            for i in 0..3 {
                let fillc = dark[i] + (green[i] - dark[i]) * t.powf(0.8);
                // Светлая кромка на самом конце заливки.
                let tip = if frac < 1.0 { (1.0 - arc / 3.0).clamp(0.0, 1.0) * on } else { 0.0 };
                let fc = fillc + (pale[i] - fillc) * tip * 0.7;
                c[i] = 0.03 + (fc - 0.03) * on;
            }
            // Кайма по внешнему и внутреннему краю.
            let edge = cov(r_out, r) * (1.0 - cov(r_in, r));
            for i in 0..3 {
                c[i] = dim[i] * 0.55 + (c[i] - dim[i] * 0.55) * edge;
            }
            let o = (py * n + px) * 4;
            for i in 0..3 {
                out[o + i] = (c[i].clamp(0.0, 1.0) * 255.0) as u8;
            }
            out[o + 3] = (alpha * 255.0) as u8;
        }
    }
    out
}

/// Все терминалы сектора прочитаны (склад корпуса не обязателен).
pub fn all_read(st: &SectorState) -> bool {
    st.read[..super::layout::TERMINALS.len()].iter().all(|r| *r)
}

/// Запуск: окно последнего терминала закрыто.
pub(super) fn trigger(books: Res<Books>, mut st: ResMut<SectorState>, mut end: ResMut<Ending>, mut was_open: Local<bool>) {
    let open = books.terminal.is_some();
    if *was_open && !open && !st.ended && all_read(&st) {
        st.ended = true;
        end.t = Some(0.0);
    }
    *was_open = open;
}

/// Строки развёртки ЭЛТ: 2 прозрачные строки, 1 тёмная, повторяются по экрану.
fn scanlines() -> Image {
    let size = Extent3d { width: 1, height: 3, depth_or_array_layers: 1 };
    let data = vec![0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 45];
    let mut img = Image::new(size, TextureDimension::D2, data, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::default());
    img.sampler = bevy::image::ImageSampler::nearest();
    img
}

#[allow(clippy::too_many_arguments)]
pub(super) fn spawn(
    mut commands: Commands,
    done: Query<(), With<EndRoot>>,
    fonts: Res<crate::style::Fonts>,
    term: Option<Res<crate::death_system::TermFont>>,
    assets: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
) {
    let Some(term) = term else { return };
    if !done.is_empty() {
        return;
    }
    let wait = crate::assets_dir().join("music/credits_wait/final_breath.mp3").exists().then(|| assets.load::<AudioSource>("music/credits_wait/final_breath.mp3"));
    commands.insert_resource(EndSong(song().map(|f| assets.load::<AudioSource>(f)), wait));
    let mono = |size: f32| TextFont { font: fonts.body.clone().into(), font_size: size.into(), ..default() };
    commands
        .spawn((
            EndRoot,
            Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), display: Display::None, overflow: Overflow::clip(), ..default() },
            BackgroundColor(Color::BLACK),
            GlobalZIndex(900),
        ))
        .with_children(|r| {
            r.spawn((
                crate::ui_flicker::Terminal,
                Node {
                    position_type: PositionType::Absolute,
                    width: Val::Percent(100.0),
                    height: Val::Percent(100.0),
                    flex_direction: FlexDirection::Column,
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    row_gap: Val::Px(18.0),
                    ..default()
                },
            ))
            .with_children(|c| {
                c.spawn((EndLine(0), Text::new(""), fonts.text(34.0), TextColor(GREEN)));
                c.spawn((EndLine(1), Text::new(""), fonts.text(26.0), TextColor(RED)));
            });
            // Титры: строки по центру, всё едет вверх рывками.
            r.spawn((
                EndRoll,
                crate::ui_flicker::Terminal,
                Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), top: Val::Percent(100.0), flex_direction: FlexDirection::Column, align_items: AlignItems::Center, row_gap: Val::Px(70.0), ..default() },
            ))
            .with_children(|c| {
                // Заголовок между двумя рамками с волнами (рисунок пользователя 2026-12-10):
                // рамки едут вверх вместе с текстом, волна внутри шевелится `PANEL_FPS` раз в секунду.
                c.spawn(Node { width: Val::Percent(100.0), justify_content: JustifyContent::SpaceBetween, align_items: AlignItems::FlexStart, padding: UiRect::horizontal(Val::Vw(3.0)), ..default() }).with_children(|top| {
                    let panel = |top: &mut ChildSpawnerCommands, side: u8| {
                        top.spawn((
                            EndPanel(side),
                            Text::new(panel_art(0, side == 1)),
                            TextFont { font: fonts.body.clone().into(), font_size: bevy::text::FontSize::Vh(PANEL_FONT), ..default() },
                            TextColor(DIM),
                            Pickable::IGNORE,
                        ));
                    };
                    panel(top, 0);
                    top.spawn(Node { flex_direction: FlexDirection::Column, align_items: AlignItems::Center, row_gap: Val::Px(10.0), margin: UiRect::top(Val::Vh(PANEL_TOP)), ..default() }).with_children(|h| {
                        h.spawn((Text::new("C:\\VELORA\\TWILIGHT> credits --all"), mono(20.0), TextColor(DIM)));
                        h.spawn((Text::new("D R E A M O R E"), mono(58.0), TextColor(BRIGHT)));
                        h.spawn((Text::new("=".repeat(34)), mono(22.0), TextColor(DIM)));
                    });
                    panel(top, 1);
                });
                // Разделы: картинка слева или справа от текста, место под неё с обеих сторон одинаковое,
                // чтобы текст оставался по центру экрана.
                let art_font = TextFont { font: fonts.body.clone().into(), font_size: bevy::text::FontSize::Vh(ART_FONT), ..default() };
                let slot = |justify: JustifyContent| Node { width: Val::Vw(ART_SLOT), flex_shrink: 0.0, justify_content: justify, ..default() };
                for (i, b) in BLOCKS.iter().enumerate() {
                    c.spawn(Node { width: Val::Percent(100.0), justify_content: JustifyContent::Center, align_items: AlignItems::Center, column_gap: Val::Vw(2.5), ..default() }).with_children(|row| {
                        row.spawn(slot(JustifyContent::FlexEnd)).with_children(|s| {
                            if !b.right {
                                s.spawn((EndArt(i as u8), UiTransform::default(), Text::new(art::clean(b.art)), art_font.clone(), TextColor(DIM), Pickable::IGNORE));
                            }
                        });
                        row.spawn(Node { flex_direction: FlexDirection::Column, align_items: AlignItems::Center, row_gap: Val::Px(8.0), max_width: Val::Vw(40.0), ..default() }).with_children(|col| {
                            col.spawn((Text::new(b.head), mono(20.0), TextColor(DIM)));
                            for l in b.lines {
                                col.spawn((Text::new(*l), mono(26.0), TextColor(BRIGHT), TextLayout::justify(Justify::Center)));
                            }
                        });
                        row.spawn(slot(JustifyContent::FlexStart)).with_children(|s| {
                            if b.right {
                                s.spawn((EndArt(i as u8), UiTransform::default(), Text::new(art::clean(b.art)), art_font.clone(), TextColor(DIM), Pickable::IGNORE));
                            }
                        });
                    });
                }
                c.spawn(Node { flex_direction: FlexDirection::Column, align_items: AlignItems::Center, row_gap: Val::Px(14.0), ..default() }).with_children(|h| {
                    h.spawn((Text::new("Спасибо, что играл."), mono(34.0), TextColor(PALE)));
                    h.spawn((Text::new("TWILIGHT продолжает работу."), mono(20.0), TextColor(DIM)));
                    h.spawn((Text::new("> _"), mono(20.0), TextColor(DIM)));
                });
            });
            // Кружок пропуска слева снизу: наклейка пластинки, снизу заливается зелёной жидкостью.
            let label = images.add(skip_label(0.0, 0.0));
            r.spawn((
                EndSkip(label.clone()),
                ImageNode::new(label),
                UiTransform::default(),
                Pickable::IGNORE,
                Node { position_type: PositionType::Absolute, left: Val::Px(28.0), bottom: Val::Px(28.0), width: Val::Px(SKIP_SIZE), height: Val::Px(SKIP_SIZE), display: Display::None, ..default() },
            ));
            // Строка состояния сверху слева, пока едут титры.
            r.spawn((
                EndHeader,
                crate::ui_flicker::Terminal,
                Node { position_type: PositionType::Absolute, left: Val::Px(28.0), top: Val::Px(20.0), display: Display::None, ..default() },
            ))
            .with_children(|h| {
                h.spawn((Text::new(""), mono(16.0), TextColor(DIM)));
            });
            // Финальная сцена: группа по центру, чуть выше середины.
            r.spawn(Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                padding: UiRect::bottom(Val::Percent(8.0)),
                ..default()
            })
            .with_children(|c| {
                c.spawn((EndFinal, UiTransform::default(), Node { flex_direction: FlexDirection::Column, align_items: AlignItems::Center, display: Display::None, ..default() })).with_children(|g| {
                    g.spawn((EndIcon, Interaction::default(), UiTransform::default(), EndPart(0), ImageNode::new(assets.load("icon.png")).with_color(Color::NONE), Node { width: Val::Vh(20.0), height: Val::Vh(20.0), margin: UiRect::bottom(Val::Vh(1.5)), ..default() }));
                    // Надпись и DEMO вместе: качаются и увеличиваются под курсором.
                    g.spawn((EndWord, Interaction::default(), UiTransform::default(), Node { flex_direction: FlexDirection::Column, align_items: AlignItems::Center, ..default() })).with_children(|w| {
                        w.spawn((EndPart(1), ImageNode::new(assets.load("title.png")).with_color(Color::NONE), Node { width: Val::Vw(52.0), aspect_ratio: Some(1818.0 / 516.0), ..default() }));
                        w.spawn((
                            EndPart(2),
                            ImageNode::new(assets.load("demo.png")).with_color(Color::NONE),
                            Node { width: Val::Vw(11.4), aspect_ratio: Some(348.0 / 168.0), margin: UiRect::top(Val::Vw(-5.3)), ..default() },
                        ));
                    });
                });
            });
            r.spawn((EndSparks, Pickable::IGNORE, Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() }));
            // Вопрос — в нижней части экрана, над ним остаются значок и надпись.
            r.spawn((Pickable::IGNORE, Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), flex_direction: FlexDirection::Column, justify_content: JustifyContent::FlexEnd, align_items: AlignItems::Center, padding: UiRect::bottom(Val::Percent(7.0)), ..default() }))
                .with_children(|c| {
                    let tf = TextFont { font: term.0.clone().into(), font_size: 30.0.into(), ..default() };
                    // Буква-ответ: под ней копии со сдвигом в 3 кольца — свечение по форме буквы.
                    let key = |row: &mut ChildSpawnerCommands, yes: bool, tf: &TextFont| {
                        let s = if yes { "Y" } else { "N" };
                        row.spawn((EndKey(yes), Interaction::default(), UiTransform::default(), Node::default())).with_children(|k| {
                            for (ring, (rad, alpha)) in [(4.5, 0.10), (3.0, 0.20), (2.0, 0.34), (1.0, 0.55)].into_iter().enumerate() {
                                for i in 0..12 {
                                    let d = Vec2::from_angle(i as f32 / 12.0 * std::f32::consts::TAU + ring as f32 * 0.26) * rad;
                                    k.spawn((
                                        EndGlow(yes, alpha),
                                        Text::new(s),
                                        tf.clone(),
                                        TextColor(Color::NONE),
                                        Pickable::IGNORE,
                                        Node { position_type: PositionType::Absolute, left: Val::Px(d.x), top: Val::Px(d.y), ..default() },
                                    ));
                                }
                            }
                            k.spawn((EndKeyText(yes), Text::new(s), tf.clone(), TextColor(GREEN), Pickable::IGNORE));
                        });
                    };
                    c.spawn((EndAsk, Node { align_items: AlignItems::Center, display: Display::None, ..default() })).with_children(|row| {
                        // CONTINUE? тоже растёт под курсором, но ничего не делает.
                        // Свечение как у Y: копии надписи кольцами, видны под курсором.
                        row.spawn((EndContinue, Interaction::default(), UiTransform::default(), Node::default())).with_children(|w| {
                            for (ring, (rad, alpha)) in [(3.0, 0.08), (2.0, 0.16), (1.0, 0.30)].into_iter().enumerate() {
                                for i in 0..12 {
                                    let d = Vec2::from_angle(i as f32 / 12.0 * std::f32::consts::TAU + ring as f32 * 0.26) * rad;
                                    w.spawn((
                                        EndContGlow(alpha),
                                        Text::new("CONTINUE?"),
                                        tf.clone(),
                                        TextColor(Color::NONE),
                                        Pickable::IGNORE,
                                        Node { position_type: PositionType::Absolute, left: Val::Px(d.x), top: Val::Px(d.y), ..default() },
                                    ));
                                }
                            }
                            w.spawn((EndContText, Text::new("CONTINUE?"), tf.clone(), TextColor(GREEN), Pickable::IGNORE));
                        });
                        row.spawn((Text::new(" ( "), tf.clone(), TextColor(GREEN)));
                        key(row, true, &tf);
                        row.spawn((Text::new(" / "), tf.clone(), TextColor(GREEN)));
                        key(row, false, &tf);
                        row.spawn((Text::new(" ) "), tf.clone(), TextColor(GREEN)));
                        row.spawn((EndCaret, Text::new("_"), tf.clone(), TextColor(GREEN)));
                    });
                });
            // Развёртка поверх всего, еле видно.
            r.spawn((
                ImageNode { image: images.add(scanlines()), image_mode: bevy::ui::widget::NodeImageMode::Tiled { tile_x: true, tile_y: true, stretch_value: 1.0 }, ..default() },
                Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() },
                Pickable::IGNORE,
            ));
        });
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub(super) fn run(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mut end: ResMut<Ending>,
    mut ask: Query<&mut Node, (With<EndAsk>, Without<EndRoot>, Without<EndRoll>)>,
    mut caret: Query<&mut Visibility, With<EndCaret>>,
    keys_ui: Query<(&EndKey, &Interaction)>,
    mut rules: ResMut<crate::rules::Rules>,
    mut slot: ResMut<crate::save::Slot>,
    mut cmd: ResMut<crate::save::Cmd>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut root: Query<(&mut Node, &mut BackgroundColor), (With<EndRoot>, Without<EndRoll>)>,
    mut lines: Query<(&EndLine, &mut Text)>,
    mut roll: Query<(&mut Node, &ComputedNode), (With<EndRoll>, Without<EndRoot>)>,
    sink: Query<&AudioSink, With<EndMusic>>,
    windows: Query<&Window>,
    mut secret: ResMut<super::secret::Secret>,
) {
    let Ok((mut node, mut bg)) = root.single_mut() else { return };
    let Some(t) = end.t else {
        if node.display != Display::None {
            node.display = Display::None;
        }
        return;
    };
    // Время по песне, пока она играет; иначе по часам.
    let mut t = t + time.delta_secs();
    if !end.lost_sync
        && let Ok(s) = sink.single()
    {
        if s.empty() {
            end.lost_sync = true;
        } else if !s.is_paused() {
            t = end.offset + s.position().as_secs_f32();
        }
    }
    end.t = Some(t);
    node.display = Display::Flex;
    // Вопрос после титров: Y — наблюдатель, N — главное меню.
    if let Some(a) = end.ask {
        let a = a + time.delta_secs();
        end.ask = Some(a);
        for mut n in &mut ask {
            n.display = Display::Flex;
        }
        let blink = if ((a * 2.0) as u32).is_multiple_of(2) { Visibility::Inherited } else { Visibility::Hidden };
        for mut v in &mut caret {
            v.set_if_neq(blink);
        }
        let mut clicked = None;
        for (key, inter) in &keys_ui {
            if *inter == Interaction::Pressed {
                clicked = Some(key.0);
            }
        }
        for (_, mut txt) in &mut lines {
            txt.0.clear();
        }
        // Открыта секретная страница КПК: Y/N ждут, пока её закроют.
        if secret.open() {
            return;
        }
        let yes = keys.just_pressed(KeyCode::KeyY) || clicked == Some(true);
        let no = keys.just_pressed(KeyCode::KeyN) || clicked == Some(false);
        if a > 0.4 && (yes || no) {
            end.t = None;
            end.ask = None;
            for mut n in &mut ask {
                n.display = Display::None;
            }
            node.display = Display::None;
            if yes {
                // Секрет Y: сообщение Бретта и обзор мира, потом наблюдатель.
                secret.show_review();
                rules.mode = crate::rules::Mode::Spectator;
                if let Some(m) = slot.0.as_mut() {
                    m.rules.mode = rules.mode;
                }
            } else {
                cmd.0 = Some(crate::save::Command::ToTitle);
            }
        }
        return;
    }
    // Пропуск: кружок слева снизу. Нажатие клавиши пропуска — рывок на `SKIP_PRESS`, удержание —
    // плавно `SKIP_HOLD` в секунду, без нажатий медленно пустеет. Полный — к логотипу прямо перед
    // дропом (и песню туда же): логотип маленький, потом удар и рост.
    let dt = time.delta_secs();
    if t < SKIP_TO {
        let pressed = keys.any_just_pressed(SKIP_KEYS) || mouse.any_just_pressed(SKIP_MOUSE);
        let held = keys.any_pressed(SKIP_KEYS) || mouse.any_pressed(SKIP_MOUSE);
        if pressed {
            end.skip += SKIP_PRESS;
            end.bump = 0.0;
        } else if held {
            end.skip += SKIP_HOLD * dt;
        } else {
            end.skip -= SKIP_DRAIN * dt;
        }
        end.skip = end.skip.clamp(0.0, 1.0);
        end.bump += dt;
    }
    if end.skip >= 1.0 && t < SKIP_TO {
        end.skip = 0.0;
        t = SKIP_TO;
        end.t = Some(t);
        end.restart = !end.lost_sync;
    }
    if t >= SKIP_TO {
        end.skip = 0.0;
    }
    if t >= ASK {
        end.ask = Some(0.0);
    }
    bg.0 = Color::srgba(0.0, 0.0, 0.0, (t / DARK).min(1.0));
    let show = t < LINES_OFF;
    for (l, mut txt) in &mut lines {
        let s = match (l.0, show) {
            (0, true) => typed(TOP, t - LINE1),
            (1, true) => typed(BOTTOM, t - LINE2),
            _ => String::new(),
        };
        if txt.0 != s {
            txt.0 = s;
        }
    }
    let screen_h = windows.single().map(|w| w.height()).unwrap_or(720.0);
    if let Ok((mut rn, rc)) = roll.single_mut() {
        let roll_h = rc.size().y * rc.inverse_scale_factor();
        let top = Val::Px((screen_h - roll_at(t) * (screen_h + roll_h)).round());
        if rn.top != top {
            rn.top = top;
        }
    }
}

/// Строка состояния, финальная сцена и частицы.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub(super) fn final_scene(
    mut commands: Commands,
    mut end: ResMut<Ending>,
    fonts: Res<crate::style::Fonts>,
    mut header: Query<(&mut Node, &Children), (With<EndHeader>, Without<EndFinal>, Without<Spark>)>,
    mut texts: Query<&mut Text>,
    mut group: Query<(&mut Node, &mut UiTransform), (With<EndFinal>, Without<EndHeader>, Without<Spark>)>,
    mut parts: Query<(&EndPart, &mut ImageNode)>,
    layer: Query<Entity, With<EndSparks>>,
    mut sparks: Query<(Entity, &Spark, &mut Node, &mut TextColor, &mut UiTransform), (Without<EndFinal>, Without<EndHeader>, Without<EndIcon>, Without<EndWord>)>,
    windows: Query<&Window>,
) {
    let Some(t) = end.t else {
        for (e, ..) in &sparks {
            commands.entity(e).despawn();
        }
        end.sparks = 0;
        return;
    };
    // Строка состояния: процент прокрутки.
    if let Ok((mut n, kids)) = header.single_mut() {
        let on = (CREDITS_FROM..FINAL).contains(&t);
        let d = if on { Display::Flex } else { Display::None };
        if n.display != d {
            n.display = d;
        }
        if on && let Some(mut txt) = kids.first().and_then(|k| texts.get_mut(*k).ok()) {
            let p = roll_at(t);
            let bar = (p * 20.0) as usize;
            let s = format!("> credits.log [{}{}] {:>3}%", "#".repeat(bar), ".".repeat(20 - bar), (p * 100.0) as u32);
            if txt.0 != s {
                txt.0 = s;
            }
        }
    }
    let Ok((mut gn, mut tf)) = group.single_mut() else { return };
    let on = t >= FINAL;
    let d = if on { Display::Flex } else { Display::None };
    if gn.display != d {
        gn.display = d;
    }
    if !on {
        return;
    }
    tf.scale = Vec2::splat(scale_at(t));
    for (p, mut img) in &mut parts {
        let from = [FINAL, TITLE_IN, DEMO_IN][p.0 as usize];
        let c = Color::WHITE.with_alpha(smooth((t - from) / FADE));
        if img.color != c {
            img.color = c;
        }
    }
    // Частицы: залп в момент удара, потом редкие.
    let (w, h) = windows.single().map(|w| (w.width(), w.height())).unwrap_or((1280.0, 720.0));
    let center = Vec2::new(w * 0.5, h * 0.46);
    if t >= BOOM
        && let Ok(layer) = layer.single()
    {
        let want = BURST + ((t - BOOM) * TRICKLE) as u32;
        while end.sparks < want {
            let i = end.sparks;
            end.sparks += 1;
            let r = |k: u32| hash(i.wrapping_mul(7).wrapping_add(k * 1013));
            let burst = i < BURST;
            let born = if burst { BOOM + r(1) * 0.08 } else { BOOM + (i - BURST) as f32 / TRICKLE };
            let dir = Vec2::from_angle(r(2) * std::f32::consts::TAU);
            let from = center + dir * Vec2::new(w * 0.24, h * 0.2) * (0.25 + 0.75 * r(3));
            let speed = if burst { 260.0 + 620.0 * r(4) } else { 70.0 + 120.0 * r(4) };
            let glyph = ["*", "+", "·", "*", "✦", "★", "x", "°"][(r(5) * 8.0) as usize % 8];
            let size = if burst { 16.0 + 22.0 * r(6) } else { 12.0 + 12.0 * r(6) };
            let color = [GREEN, PALE, Color::WHITE, Color::srgb(1.0, 0.72, 0.28)][(r(7) * 4.0) as usize % 4];
            let font = if matches!(glyph, "✦" | "★") { fonts.symbol.clone() } else { fonts.body.clone() };
            commands.entity(layer).with_child((
                Spark { born, life: if burst { 1.6 + 1.6 * r(8) } else { 2.5 + 1.5 * r(8) }, from, vel: dir * speed, spin: (r(9) - 0.5) * 540.0 },
                Text::new(glyph),
                TextFont { font: font.into(), font_size: size.into(), ..default() },
                TextColor(color.with_alpha(0.0)),
                Pickable::IGNORE,
                UiTransform::default(),
                Node { position_type: PositionType::Absolute, left: Val::Px(from.x), top: Val::Px(from.y), ..default() },
            ));
        }
    }
    for (e, s, mut n, mut c, mut st) in &mut sparks {
        let age = t - s.born;
        if age > s.life {
            commands.entity(e).despawn();
            continue;
        }
        let age = age.max(0.0);
        // Быстрый вылет с торможением.
        let p = s.from + s.vel * (1.0 - (-age * 1.4).exp()) / 1.4;
        n.left = Val::Px(p.x);
        n.top = Val::Px(p.y);
        st.rotation = Rot2::degrees(s.spin * age);
        let a = if t < s.born { 0.0 } else { 1.0 - (age / s.life).powi(2) };
        c.0 = c.0.with_alpha(a);
    }
}

/// Покачивание значка и надписи, увеличение надписи под курсором, Y/N под курсором.
/// Значок и надпись качаются одинаково, но после появления вопроса значок отстаёт на `ICON_LAG`.
#[allow(clippy::type_complexity)]
pub(super) fn motion(
    time: Res<Time>,
    end: Res<Ending>,
    mut icon: Query<(&mut UiTransform, &Interaction), (With<EndIcon>, Without<EndWord>, Without<EndKey>, Without<EndContinue>)>,
    mut word: Query<(&mut UiTransform, &Interaction), (With<EndWord>, Without<EndIcon>, Without<EndKey>, Without<EndContinue>)>,
    mut cont: Query<(&mut UiTransform, &Interaction, &mut Node, &ComputedNode), (With<EndContinue>, Without<EndIcon>, Without<EndWord>, Without<EndKey>)>,
    mut keys: Query<(&EndKey, &Interaction, &mut UiTransform, &mut Node, &ComputedNode), (Without<EndIcon>, Without<EndWord>)>,
    mut glow: Query<(&EndGlow, &mut TextColor), Without<EndKeyText>>,
    mut letters: Query<(&EndKeyText, &mut TextColor), Without<EndGlow>>,
    mut cont_glow: Query<(Option<&EndContGlow>, &mut TextColor), (Or<(With<EndContGlow>, With<EndContText>)>, Without<EndGlow>, Without<EndKeyText>)>,
) {
    let Some(t) = end.t else { return };
    if t < FINAL {
        return;
    }
    let k = 1.0 - (-HOVER_SPEED * time.delta_secs()).exp();
    // Для снимков: DREAMORE_HOVER=y|n|word — как будто курсор там.
    let fake = std::env::var("DREAMORE_HOVER").unwrap_or_default();
    let sway = |tf: &mut UiTransform, at: f32| {
        let (off, deg) = sway_at(at);
        tf.rotation = Rot2::degrees(deg);
        tf.translation = Val2::px(off.x, off.y);
    };
    let lag = end.ask.map_or(0.0, |a| ICON_LAG * smooth(a / LAG_RAMP));
    for (mut tf, inter) in &mut icon {
        sway(&mut tf, t - lag);
        let target = if *inter == Interaction::None && fake != "icon" { 1.0 } else { WORD_HOVER };
        tf.scale = Vec2::splat(tf.scale.x + (target - tf.scale.x) * k);
    }
    // CONTINUE?: растёт, а соседняя скобка отъезжает (поле справа по росту надписи).
    for (mut tf, inter, mut node, cn) in &mut cont {
        let over = *inter != Interaction::None || fake == "continue";
        let target = if over && end.ask.is_some() { WORD_HOVER } else { 1.0 };
        let sc = tf.scale.x + (target - tf.scale.x) * k;
        tf.scale = Vec2::splat(sc);
        let m = Val::Px(((sc - 1.0) * cn.size().x * cn.inverse_scale_factor() * 0.5).max(0.0).round());
        if node.margin.left != m {
            node.margin.left = m;
            node.margin.right = m;
        }
        // Свечение слабее, чем у Y: по росту надписи.
        let h = ((sc - 1.0) / (WORD_HOVER - 1.0)).clamp(0.0, 1.0);
        for (g, mut c) in &mut cont_glow {
            let want = match g {
                Some(g) => GLOW_Y.with_alpha(g.0 * h),
                None => GREEN.mix(&LIT_Y, h * 0.6),
            };
            if c.0 != want {
                c.0 = want;
            }
        }
    }
    for (mut tf, inter) in &mut word {
        sway(&mut tf, t);
        let target = if *inter == Interaction::None && fake != "word" { 1.0 } else { WORD_HOVER };
        tf.scale = Vec2::splat(tf.scale.x + (target - tf.scale.x) * k);
    }
    // Y/N: буква растёт, соседние скобки и слеш отъезжают (поля по росту буквы), включается свечение.
    let mut lit = [0.0f32; 2];
    for (key, inter, mut tf, mut node, cn) in &mut keys {
        let over = *inter != Interaction::None || fake == if key.0 { "y" } else { "n" };
        let target = if !over || end.ask.is_none() { 1.0 } else { HOVER_SCALE };
        let sc = tf.scale.x + (target - tf.scale.x) * k;
        tf.scale = Vec2::splat(sc);
        let w = cn.size().x * cn.inverse_scale_factor();
        let m = Val::Px(((sc - 1.0) * w * 0.5).max(0.0).round());
        if node.margin.left != m {
            node.margin.left = m;
            node.margin.right = m;
        }
        lit[key.0 as usize] = ((sc - 1.0) / (HOVER_SCALE - 1.0)).clamp(0.0, 1.0);
    }
    for (g, mut c) in &mut glow {
        let col = if g.0 { GLOW_Y } else { GLOW_N };
        let want = col.with_alpha(g.1 * lit[g.0 as usize]);
        if c.0 != want {
            c.0 = want;
        }
    }
    for (l, mut c) in &mut letters {
        let h = lit[l.0 as usize];
        let to = if l.0 { LIT_Y } else { LIT_N };
        let want = GREEN.mix(&to, h);
        if c.0 != want {
            c.0 = want;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ending_needs_all_sector_terminals() {
        let mut st = SectorState::default();
        assert!(!all_read(&st));
        for i in 0..super::super::layout::TERMINALS.len() {
            st.read[i] = true;
        }
        assert!(all_read(&st), "склад корпуса не нужен");
        assert_eq!(typed(TOP, 100.0), TOP);
        assert_eq!(typed(TOP, -1.0), "");
    }

    #[test]
    fn panel_art_is_a_full_grid() {
        for f in [0, 5, 99] {
            let a = panel_art(f, f == 5);
            assert_eq!(a.lines().count(), PANEL_ROWS);
            assert!(a.lines().all(|l| l.chars().count() == PANEL_COLS));
            assert!(a.contains('@') && a.contains(' '));
        }
        assert_ne!(panel_art(0, false), panel_art(1, false), "волна движется");
    }

    /// Кадры кружка пропуска в файлы для осмотра: `cargo test dump_skip_label -- --ignored`.
    #[test]
    #[ignore]
    fn dump_skip_label() {
        for (i, f) in [0.0, 0.3, 0.6, 1.0].into_iter().enumerate() {
            std::fs::write(format!("shots/skip_label_{i}.rgba"), skip_label_pixels(f, 1.0)).unwrap();
        }
    }

    #[test]
    fn credits_timeline() {
        // Прокрутка рывками: внутри шага не двигается, к FINAL доходит до конца.
        assert_eq!(roll_at(CREDITS_FROM), 0.0);
        assert_eq!(roll_at(CREDITS_FROM + 0.01), roll_at(CREDITS_FROM + 0.06));
        assert!(roll_at(CREDITS_FROM + 0.07) > 0.0);
        assert_eq!(roll_at(FINAL), 1.0);
        // Удар: мелко до, рывок за SNAP, перелёт и возврат к 1.
        assert_eq!(scale_at(BOOM - 0.01), SMALL);
        assert!(scale_at(BOOM + SNAP) > 1.05);
        assert!((scale_at(BOOM + 1.0) - 1.0).abs() < 1e-6);
        // Покачивание не больше 3,5°, без скачков.
        let mut prev = sway_at(FINAL).1;
        for i in 0..3000 {
            let (_, d) = sway_at(FINAL + i as f32 / 60.0);
            assert!(d.abs() <= SWAY_DEG + 1e-4 && (d - prev).abs() < 0.1);
            prev = d;
        }
        assert!(BOOM < ASK && ASK - FINAL > 10.0);
    }
}
