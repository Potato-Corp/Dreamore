//! Пиксельная заставка при запуске игры (задание пользователя 2026-11-28).
//!
//! Поверх главного меню — сетка квадратных клеток (маленькая картинка, клетка = тексель,
//! растянута с фильтром Nearest). 1 с чёрной тишины, потом звук `assets/audio/intro.mp3`, и
//! клетки: чёрные → по одной становятся белыми → белые по одной исчезают, открывая меню.
//! Длина картинки после тишины (S) = длина звука, зажатая в 1,4–3,0 с. Музыка меню начинается
//! через 0,5 с после конца звука (`MusicGate`, её читает `music::menu_music`).
//! Любая клавиша или клик после 0,4 с — пропуск: остаток сжимается в растворение за 0,25 с.
//! Только при запуске в меню, не при выходе из мира. Отключающей настройки нет (убрана по просьбе 2026-12-08).
//! Отладка (только debug-сборка): F12 — показать заставку ещё раз поверх текущего экрана.
//!
//! Логика — чистые функции (`frame`, `Cells`, `Timeline`) с тестами внизу файла.

use crate::save::{Launch, Start};
use bevy::asset::{LoadState, RenderAssetUsages};
use bevy::audio::{AudioSink, AudioSinkPlayback, Decodable, PlaybackMode, Source, Volume};

/// Громкость звука заставки (1 — как в файле; пользователь попросил громче).
const INTRO_GAIN: f32 = 3.0;
use bevy::image::{ImageSampler, ImageSamplerDescriptor};
use bevy::input::InputSystems;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::ui::FocusPolicy;
use bevy::window::PrimaryWindow;

// ---------- Расклад по времени (все числа здесь) ----------

/// Чёрная тишина в начале, секунды.
pub const SILENCE: f32 = 1.0;
/// Длина картинки после тишины: длина звука, зажатая в эти пределы.
pub const S_MIN: f32 = 1.4;
pub const S_MAX: f32 = 3.0;
/// Длина картинки, если звука нет.
pub const S_FALLBACK: f32 = 2.0;
/// Музыка меню начинается через столько секунд после конца звука (и после пропуска).
pub const MUSIC_DELAY_AFTER_SOUND: f32 = 0.5;
/// Пропуск разрешён с этого времени от запуска.
pub const SKIP_AFTER: f32 = 0.4;
/// Растворение после пропуска, секунды.
pub const SKIP_SECS: f32 = 0.25;
/// Звук заставки затихает после пропуска.
pub const SOUND_FADE_OUT: f32 = 0.2;
/// Сколько ещё ждать загрузки звука после тишины, прежде чем играть без него.
const LOAD_WAIT: f32 = 3.0;
/// Доли S: конец чёрного, конец переворота в белое, конец белого.
const BLACK_END: f32 = 0.25;
const FLIP_END: f32 = 0.40;
const WHITE_END: f32 = 0.55;
/// Шаги размера клетки в белом (16 → 8 → 4) и крошка (2) в растворении.
const WHITE_TO_8: f32 = 0.45;
const WHITE_TO_4: f32 = 0.50;
const CRUMBLE_AT: f32 = 0.75;
/// Размер клетки в точках экрана при высоте окна 1080, по уровням.
const CELL_1080: [f32; 4] = [16.0, 8.0, 4.0, 2.0];
/// Доля перестановки в пороге (остальное — матрица Байера 4×4).
const NOISE_SHARE: f32 = 0.7;
const SEED: u64 = 0x0D2E_A30E;
const SOUND_PATH: &str = "audio/intro.mp3";

const BLACK: [u8; 4] = [0, 0, 0, 255];
const WHITE: [u8; 4] = [255, 255, 255, 255];
const CLEAR: [u8; 4] = [0, 0, 0, 0];

/// Что показывает заставка в этот момент.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Phase {
    Silence,
    Black,
    /// Чёрные клетки становятся белыми, прогресс 0–1.
    Flip(f32),
    White,
    /// Белые клетки исчезают, прогресс 0–1.
    Dissolve(f32),
    Done,
}

fn ease_in_quad(x: f32) -> f32 {
    x * x
}

fn ease_in_out_cubic(x: f32) -> f32 {
    if x < 0.5 { 4.0 * x * x * x } else { 1.0 - (-2.0 * x + 2.0).powi(3) / 2.0 }
}

/// Длина картинки после тишины по длине звука.
pub fn visual_len(sound: Option<f32>) -> f32 {
    sound.map_or(S_FALLBACK, |s| s.clamp(S_MIN, S_MAX))
}

/// Фаза и уровень размера клетки (индекс в `CELL_1080`) в момент `t` от запуска без пропуска.
pub fn frame(t: f32, s: f32) -> (Phase, usize) {
    if t < SILENCE {
        return (Phase::Silence, 0);
    }
    let u = (t - SILENCE) / s;
    if u < BLACK_END {
        (Phase::Black, 0)
    } else if u < FLIP_END {
        (Phase::Flip(ease_in_quad((u - BLACK_END) / (FLIP_END - BLACK_END))), 0)
    } else if u < WHITE_END {
        let level = if u < WHITE_TO_8 { 0 } else if u < WHITE_TO_4 { 1 } else { 2 };
        (Phase::White, level)
    } else if u < 1.0 {
        let p = ease_in_out_cubic((u - WHITE_END) / (1.0 - WHITE_END));
        (Phase::Dissolve(p), if u < CRUMBLE_AT { 2 } else { 3 })
    } else {
        (Phase::Done, 3)
    }
}

/// Пропуск: когда нажали, с какого прогресса растворения и на каком размере клетки.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Skip {
    pub at: f32,
    pub from: f32,
    pub level: usize,
}

/// Время заставки: всё, что нужно, чтобы по `t` сказать, что на экране и когда музыка.
#[derive(Clone, Debug, PartialEq)]
pub struct Timeline {
    /// Секунды от запуска (пока ждём загрузки звука, стоит на `SILENCE`).
    pub t: f32,
    /// Длина картинки после тишины; `None` — звук ещё не начат.
    pub s: Option<f32>,
    /// Длина самого звука (без зажима); `None` — звука нет.
    pub sound: Option<f32>,
    pub skip: Option<Skip>,
}

impl Default for Timeline {
    fn default() -> Self {
        Self { t: 0.0, s: None, sound: None, skip: None }
    }
}

impl Timeline {
    /// Звук начат (или его нет): с этого момента идут фазы картинки.
    pub fn start(&mut self, sound: Option<f32>) {
        self.t = self.t.max(SILENCE);
        self.sound = sound;
        self.s = Some(visual_len(sound));
    }

    pub fn now(&self) -> (Phase, usize) {
        if let Some(k) = self.skip {
            let v = (self.t - k.at) / SKIP_SECS;
            if v >= 1.0 {
                return (Phase::Done, k.level);
            }
            return (Phase::Dissolve(k.from + (1.0 - k.from) * ease_in_out_cubic(v.max(0.0))), k.level);
        }
        match self.s {
            Some(s) => frame(self.t, s),
            None => (Phase::Silence, 0),
        }
    }

    /// Нажали клавишу или кнопку мыши. Возвращает true, если это стало пропуском.
    pub fn press(&mut self) -> bool {
        if self.skip.is_some() || self.t < SKIP_AFTER || self.now().0 == Phase::Done {
            return false;
        }
        let (phase, level) = self.now();
        let from = if let Phase::Dissolve(p) = phase { p } else { 0.0 };
        self.skip = Some(Skip { at: self.t, from, level });
        true
    }

    /// Когда начинается музыка меню (секунды от запуска); `None` — пока неизвестно.
    pub fn music_at(&self) -> Option<f32> {
        let normal = self.s.map(|s| match self.sound {
            Some(len) => SILENCE + len + MUSIC_DELAY_AFTER_SOUND,
            None => SILENCE + s + MUSIC_DELAY_AFTER_SOUND,
        });
        let skipped = self.skip.map(|k| k.at + MUSIC_DELAY_AFTER_SOUND);
        match (normal, skipped) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }
}

// ---------- Сетка клеток ----------

/// Размер клетки в физических точках при этой высоте окна.
pub fn cell_px(level: usize, window_h: u32) -> u32 {
    ((CELL_1080[level.min(3)] * window_h as f32 / 1080.0).round() as u32).max(1)
}

/// Сетка (ширина, высота в клетках, клетка в точках) для окна w×h физических точек.
pub fn grid(level: usize, w: u32, h: u32) -> (u32, u32, u32) {
    let px = cell_px(level, h);
    (w.div_ceil(px).max(1), h.div_ceil(px).max(1), px)
}

fn splitmix(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

const BAYER: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];

/// Порог каждой клетки в [0, 1): перестановка по зерну 70/30 с Байером 4×4, потом
/// перенумерация по возрастанию — пороги снова ровно k/n (равномерно), порядок пиксельный.
pub fn thresholds(gw: u32, gh: u32, seed: u64) -> Vec<f32> {
    let n = (gw * gh) as usize;
    let mut perm: Vec<u32> = (0..n as u32).collect();
    let mut rng = seed ^ ((gw as u64) << 32 | gh as u64);
    for i in (1..n).rev() {
        let j = (splitmix(&mut rng) % (i as u64 + 1)) as usize;
        perm.swap(i, j);
    }
    let mixed: Vec<f32> = (0..n)
        .map(|i| {
            let (x, y) = (i % gw as usize, i / gw as usize);
            NOISE_SHARE * perm[i] as f32 / n as f32 + (1.0 - NOISE_SHARE) * BAYER[y % 4][x % 4] as f32 / 16.0
        })
        .collect();
    let mut order: Vec<u32> = (0..n as u32).collect();
    order.sort_by(|&a, &b| mixed[a as usize].total_cmp(&mixed[b as usize]).then(a.cmp(&b)));
    let mut out = vec![0.0; n];
    for (rank, &i) in order.iter().enumerate() {
        out[i as usize] = rank as f32 / n as f32;
    }
    out
}

/// Состояния клеток: 0 чёрная, 1 белая, 2 прозрачная. Клетка только идёт вперёд.
#[derive(Clone, Debug, Default)]
pub struct Cells {
    pub gw: u32,
    pub gh: u32,
    pub px: u32,
    pub thr: Vec<f32>,
    pub state: Vec<u8>,
}

impl Cells {
    /// Новая сетка (смена шага или размера окна). Клетка берёт состояние той старой, что под её
    /// центром: при измельчении прозрачное не становится снова белым.
    pub fn resize(&mut self, gw: u32, gh: u32, px: u32) -> bool {
        if (gw, gh, px) == (self.gw, self.gh, self.px) {
            return false;
        }
        let mut state = vec![0u8; (gw * gh) as usize];
        if !self.state.is_empty() {
            for y in 0..gh {
                for x in 0..gw {
                    let ox = ((x * px + px / 2) / self.px).min(self.gw - 1);
                    let oy = ((y * px + px / 2) / self.px).min(self.gh - 1);
                    state[(y * gw + x) as usize] = self.state[(oy * self.gw + ox) as usize];
                }
            }
        }
        *self = Cells { gw, gh, px, thr: thresholds(gw, gh, SEED), state };
        true
    }

    /// Применить фазу. Возвращает true, если что-то изменилось.
    pub fn advance(&mut self, phase: Phase) -> bool {
        let (goal, p) = match phase {
            Phase::Silence | Phase::Black => return false,
            Phase::Flip(p) => (1, p),
            Phase::White => (1, 2.0),
            Phase::Dissolve(p) => (2, p),
            Phase::Done => (2, 2.0),
        };
        let mut changed = false;
        for (s, &t) in self.state.iter_mut().zip(&self.thr) {
            if *s < goal && t < p {
                *s = goal;
                changed = true;
            }
        }
        changed
    }

    #[cfg(test)]
    pub fn all(&self, v: u8) -> bool {
        self.state.iter().all(|&s| s == v)
    }

    /// Записать клетки в RGBA-байты (буфер уже нужного размера).
    fn paint(&self, data: &mut [u8]) {
        for (px, &s) in data.as_chunks_mut::<4>().0.iter_mut().zip(&self.state) {
            *px = match s {
                0 => BLACK,
                1 => WHITE,
                _ => CLEAR,
            };
        }
    }
}

// ---------- Bevy ----------

/// Держит музыку меню, пока идёт заставка. Читает `music::menu_music`.
#[derive(Resource, Default)]
pub struct MusicGate {
    pub hold: bool,
}

#[derive(Resource)]
pub struct Intro {
    line: Timeline,
    cells: Cells,
    image: Handle<Image>,
    sound: Handle<AudioSource>,
    /// Слой заставки ещё на экране (ввод меню закрыт).
    active: bool,
    /// Сколько ждём загрузки звука после тишины.
    waited: f32,
    /// Громкость звука после пропуска (1 → 0 за `SOUND_FADE_OUT`).
    fade: f32,
    warned: bool,
}

/// Заставка закрывает экран: курсор под ней спрятан.
pub fn covering(intro: Option<&Intro>) -> bool {
    intro.is_some_and(|i| i.active)
}

#[derive(Component)]
struct IntroRoot;

#[derive(Component)]
struct IntroImage;

#[derive(Component)]
struct IntroSound;

pub struct IntroPlugin;

impl Plugin for IntroPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MusicGate>()
            .add_systems(Startup, setup)
            .add_systems(PreUpdate, swallow_input.after(InputSystems).before(bevy::ui::UiSystems::Focus))
            .add_systems(Update, (show_window, tick).chain());
        #[cfg(debug_assertions)]
        app.add_systems(Update, debug_replay);
    }
}

fn black_image(images: &mut Assets<Image>, w: u32, h: u32) -> Handle<Image> {
    let mut img = Image::new_fill(
        Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        TextureDimension::D2,
        &BLACK,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor::nearest());
    images.add(img)
}

fn setup(
    mut commands: Commands,
    launch: Res<Launch>,
    assets: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
    mut gate: ResMut<MusicGate>,
) {
    let shot = std::env::var_os("DREAMORE_SHOT").is_some() || std::env::var_os("DREAMORE_NO_INTRO").is_some();
    // Первый запуск: сначала предупреждение об эпилепсии (`warning`), заставку запустит оно.
    if crate::warning::needed(&launch) {
        return;
    }
    if launch.start != Start::Menu || shot {
        gate.hold = false;
        return;
    }
    start(&mut commands, &assets, &mut images, &mut gate);
}

/// Запустить заставку (после предупреждения об эпилепсии).
pub fn play(commands: &mut Commands, assets: &AssetServer, images: &mut Assets<Image>, gate: &mut MusicGate) {
    start(commands, assets, images, gate);
}

fn start(commands: &mut Commands, assets: &AssetServer, images: &mut Assets<Image>, gate: &mut MusicGate) {
    gate.hold = true;
    let image = black_image(images, 1, 1);
    let sound = if crate::assets_dir().join(SOUND_PATH).is_file() { assets.load(SOUND_PATH) } else { Handle::default() };
    commands
        .spawn((
            IntroRoot,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                overflow: Overflow::clip(),
                ..default()
            },
            BackgroundColor(Color::BLACK),
            GlobalZIndex(i32::MAX - 1),
            FocusPolicy::Block,
        ))
        .with_children(|p| {
            p.spawn((IntroImage, Node { position_type: PositionType::Absolute, ..default() }, ImageNode::new(image.clone())));
        });
    commands.insert_resource(Intro {
        line: Timeline::default(),
        cells: Cells::default(),
        image,
        sound,
        active: true,
        waited: 0.0,
        fade: 1.0,
        warned: false,
    });
}

/// Сколько кадров отрисовать в скрытом окне, прежде чем его показать.
const HIDDEN_FRAMES: u32 = 4;
/// Сколько кадров окно минимум показано системе, но спрятано от экрана (DWM cloak).
const CLOAKED_FRAMES: u32 = 10;
/// Столько кадров подряд все шейдеры должны быть собраны, прежде чем снять плащ.
const READY_FRAMES: u32 = 4;
/// Дольше под плащом не держать, даже если что-то ещё собирается.
const CLOAK_MAX_SECS: f32 = 8.0;

/// Окно создаётся скрытым (main.rs). Потом оно показывается системе «под плащом» (`window_mode::cloak`):
/// Windows считает его открытым, игра рисует в него настоящие кадры, разворачивает его, если так
/// закрыли в прошлый раз, — а на экране его ещё нет. Только после этого плащ снимается.
/// Иначе иногда (медленные первые кадры, смена размера при показе) на экран попадали буферы,
/// в которые ещё ничего не нарисовано: чёрное со случайными линиями.
fn show_window(
    _main_thread: bevy::ecs::system::NonSendMarker,
    settings: Res<crate::save::Settings>,
    time: Res<Time<Real>>,
    mut window: Query<(Entity, &mut Window), With<PrimaryWindow>>,
    mut frames: Local<u32>,
    mut ready: Local<u32>,
    mut cloaked: Local<f32>,
) {
    let Ok((e, mut w)) = window.single_mut() else { return };
    if crate::window_mode::shown() {
        return;
    }
    *frames += 1;
    if *frames == HIDDEN_FRAMES + 1 {
        crate::window_mode::cloak(e, true);
        w.visible = true;
        w.focused = true;
        if settings.window == crate::save::WindowState::Maximized {
            w.set_maximized(true);
        }
    }
    if *frames <= HIDDEN_FRAMES + 1 {
        return;
    }
    // Под плащом: ждём, пока соберутся все шейдеры (иначе на экране сначала заливка, потом
    // растянутое пустое небо, и только потом интерфейс) — и ещё пару кадров после этого.
    *cloaked += time.delta_secs();
    *ready = if crate::window_mode::pipelines_ready() { *ready + 1 } else { 0 };
    if *frames > HIDDEN_FRAMES + CLOAKED_FRAMES && *ready >= READY_FRAMES || *cloaked > CLOAK_MAX_SECS {
        crate::window_mode::cloak(e, false);
        crate::window_mode::mark_shown();
        info!("окно показано: кадр {}, под плащом {:.2} с", *frames, *cloaked);
    }
}

/// Пока заставка на экране: нажатие — пропуск, а сам ввод до меню не доходит.
fn swallow_input(intro: Option<ResMut<Intro>>, mut keys: ResMut<ButtonInput<KeyCode>>, mut mouse: ResMut<ButtonInput<MouseButton>>) {
    let Some(mut intro) = intro else { return };
    if !intro.active {
        return;
    }
    if keys.get_just_pressed().next().is_some() || mouse.get_just_pressed().next().is_some() {
        intro.line.press();
    }
    keys.reset_all();
    mouse.reset_all();
}

/// Длина звука в секундах: сначала из заголовка, иначе пересчётом отсчётов.
fn sound_secs(src: &AudioSource) -> Option<f32> {
    let src = src.clone();
    std::panic::catch_unwind(move || {
        let dec = src.decoder();
        if let Some(d) = dec.total_duration() {
            return Some(d.as_secs_f32());
        }
        let per_sec = dec.sample_rate().get() as f32 * dec.channels().get() as f32;
        let n = dec.count();
        (per_sec > 0.0 && n > 0).then(|| n as f32 / per_sec)
    })
    .ok()
    .flatten()
}

#[allow(clippy::too_many_arguments)]
fn tick(
    mut commands: Commands,
    time: Res<Time<Real>>,
    intro: Option<ResMut<Intro>>,
    sources: Res<Assets<AudioSource>>,
    assets: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
    mut gate: ResMut<MusicGate>,
    window: Query<&Window, With<PrimaryWindow>>,
    roots: Query<Entity, With<IntroRoot>>,
    mut node: Query<(&mut Node, &mut ImageNode), With<IntroImage>>,
    mut sound: Query<(Entity, Option<&mut AudioSink>), With<IntroSound>>,
) {
    let Some(mut intro) = intro else { return };
    let intro = &mut *intro;
    // Пока окно не на экране (скрыто или под плащом), тишина не идёт: её должно быть видно целиком.
    if !crate::window_mode::shown() || window.single().is_ok_and(|w| !w.visible) {
        return;
    }
    // Первые кадры после запуска бывают длинными (шейдеры): тишина не должна проскочить.
    let dt = time.delta_secs().min(0.05);
    intro.line.t += dt;

    // Звук начинается после тишины, когда загрузился (или не загрузился).
    if intro.line.s.is_none() && intro.line.t >= SILENCE {
        if intro.line.skip.is_some() {
            intro.line.start(None);
            intro.line.sound = None;
        } else {
            let state = assets.get_load_state(&intro.sound);
            let ready = sources.get(&intro.sound);
            if let Some(src) = ready {
                let len = sound_secs(src);
                if len.is_none() && !intro.warned {
                    warn!("заставка: не удалось узнать длину {SOUND_PATH}, считаю 2 с");
                }
                intro.line.start(Some(len.unwrap_or(S_FALLBACK)));
                commands.spawn((
                    IntroSound,
                    AudioPlayer::new(intro.sound.clone()),
                    PlaybackSettings { mode: PlaybackMode::Despawn, volume: Volume::Linear(INTRO_GAIN), ..default() },
                ));
            } else {
                let failed = intro.sound == Handle::default() || matches!(state, Some(LoadState::Failed(_)));
                intro.waited += dt;
                if failed || intro.waited > LOAD_WAIT {
                    if !intro.warned {
                        warn!("заставка: звук {SOUND_PATH} не найден или не загрузился, играю без звука");
                        intro.warned = true;
                    }
                    intro.line.start(None);
                } else {
                    intro.line.t = SILENCE;
                }
            }
        }
    }

    // Пропуск: звук затихает и пропадает.
    if intro.line.skip.is_some() && intro.fade > 0.0 {
        intro.fade = (intro.fade - dt / SOUND_FADE_OUT).max(0.0);
        for (e, sink) in &mut sound {
            if intro.fade <= 0.0 {
                commands.entity(e).despawn();
            } else if let Some(mut sink) = sink {
                sink.set_volume(Volume::Linear(intro.fade * INTRO_GAIN));
            }
        }
    }

    // Музыка меню.
    if gate.hold && intro.line.music_at().is_some_and(|m| intro.line.t >= m) {
        gate.hold = false;
    }

    if !intro.active {
        if !gate.hold {
            commands.remove_resource::<Intro>();
        }
        return;
    }

    let (phase, level) = intro.line.now();
    if phase == Phase::Done {
        intro.active = false;
        for e in &roots {
            commands.entity(e).despawn();
        }
        return;
    }
    let Ok(win) = window.single() else { return };
    let (w, h) = (win.physical_width().max(1), win.physical_height().max(1));
    let (gw, gh, px) = grid(level, w, h);
    let resized = intro.cells.resize(gw, gh, px);
    let changed = intro.cells.advance(phase);
    if resized {
        intro.image = black_image(&mut images, gw, gh);
        if let Ok((mut n, mut img)) = node.single_mut() {
            let scale = win.scale_factor();
            n.width = Val::Px((gw * px) as f32 / scale);
            n.height = Val::Px((gh * px) as f32 / scale);
            img.image = intro.image.clone();
        }
        for e in &roots {
            commands.entity(e).insert(BackgroundColor(Color::NONE));
        }
    }
    if (resized || changed)
        && let Some(mut img) = images.get_mut(&intro.image)
        && let Some(data) = img.data.as_mut()
    {
        intro.cells.paint(data);
    }
}

/// F12 в debug-сборке: заставка ещё раз поверх текущего экрана.
#[cfg(debug_assertions)]
fn debug_replay(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    intro: Option<Res<Intro>>,
    assets: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
    mut gate: ResMut<MusicGate>,
    chat: Option<Res<crate::chat::ChatState>>,
) {
    if keys.just_pressed(KeyCode::F12) && intro.is_none() && !chat.is_some_and(|c| c.open) {
        start(&mut commands, &assets, &mut images, &mut gate);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(cells: &mut Cells, line: &Timeline) -> (Phase, usize) {
        let (phase, level) = line.now();
        let (gw, gh, px) = grid(level, 640, 360);
        cells.resize(gw, gh, px);
        cells.advance(phase);
        (phase, level)
    }

    #[test]
    fn phases_for_every_time() {
        let s = 2.0;
        assert_eq!(frame(0.0, s), (Phase::Silence, 0));
        assert_eq!(frame(0.99, s), (Phase::Silence, 0));
        assert_eq!(frame(1.0, s), (Phase::Black, 0));
        assert_eq!(frame(1.0 + 0.24 * s, s), (Phase::Black, 0));
        assert!(matches!(frame(1.0 + 0.30 * s, s), (Phase::Flip(p), 0) if p > 0.0 && p < 1.0));
        assert_eq!(frame(1.0 + 0.42 * s, s), (Phase::White, 0));
        assert_eq!(frame(1.0 + 0.47 * s, s), (Phase::White, 1));
        assert_eq!(frame(1.0 + 0.52 * s, s), (Phase::White, 2));
        assert!(matches!(frame(1.0 + 0.60 * s, s), (Phase::Dissolve(_), 2)));
        assert!(matches!(frame(1.0 + 0.80 * s, s), (Phase::Dissolve(_), 3)));
        assert_eq!(frame(1.0 + s, s).0, Phase::Done);
        // Каждый момент даёт фазу не раньше предыдущей.
        let rank = |p: Phase| match p {
            Phase::Silence => 0,
            Phase::Black => 1,
            Phase::Flip(_) => 2,
            Phase::White => 3,
            Phase::Dissolve(_) => 4,
            Phase::Done => 5,
        };
        let mut last = 0;
        for i in 0..400 {
            let r = rank(frame(i as f32 * 0.01, s).0);
            assert!(r >= last);
            last = r;
        }
    }

    #[test]
    fn s_is_clamped() {
        assert_eq!(visual_len(Some(0.5)), S_MIN);
        assert_eq!(visual_len(Some(4.3)), S_MAX);
        assert_eq!(visual_len(Some(2.2)), 2.2);
        assert_eq!(visual_len(None), S_FALLBACK);
    }

    #[test]
    fn thresholds_deterministic_and_uniform() {
        let a = thresholds(120, 68, SEED);
        assert_eq!(a, thresholds(120, 68, SEED));
        assert_ne!(a, thresholds(120, 68, SEED + 1));
        let n = a.len();
        let mut sorted = a.clone();
        sorted.sort_by(f32::total_cmp);
        for (k, v) in sorted.iter().enumerate() {
            assert_eq!(*v, k as f32 / n as f32);
        }
        assert!(a.iter().all(|&t| (0.0..1.0).contains(&t)));
    }

    #[test]
    fn white_then_transparent_and_monotonic() {
        let mut line = Timeline::default();
        line.start(Some(2.0));
        line.t = 0.0;
        let mut cells = Cells::default();
        let mut white_checked = false;
        let mut prev: Vec<u8> = Vec::new();
        let mut prev_dims = (0, 0);
        for i in 0..=320 {
            line.t = i as f32 * 0.01;
            let (phase, _) = run(&mut cells, &line);
            if (cells.gw, cells.gh) == prev_dims {
                assert!(cells.state.iter().zip(&prev).all(|(a, b)| a >= b), "клетка вернулась назад");
            }
            if !white_checked && line.t >= 1.0 + WHITE_END * 2.0 - 0.011 && phase == Phase::White {
                assert!(cells.all(1));
                white_checked = true;
            }
            prev = cells.state.clone();
            prev_dims = (cells.gw, cells.gh);
        }
        assert!(white_checked);
        assert!(cells.all(2));
    }

    #[test]
    fn music_after_sound_and_after_skip() {
        let mut line = Timeline::default();
        line.t = 1.0;
        line.start(Some(4.3));
        assert!((line.music_at().unwrap() - (1.0 + 4.3 + MUSIC_DELAY_AFTER_SOUND)).abs() < 1e-5);
        line.t = 2.0;
        assert!(line.press());
        assert!((line.music_at().unwrap() - 2.5).abs() < 1e-5);
        let mut none = Timeline::default();
        none.start(None);
        assert!((none.music_at().unwrap() - (1.0 + S_FALLBACK + 0.5)).abs() < 1e-5);
    }

    #[test]
    fn skip_ends_in_exactly_quarter_second() {
        for (at, started) in [(0.6, false), (1.9, true)] {
            let mut line = Timeline::default();
            line.t = at;
            if started {
                let t = line.t;
                line.start(Some(2.0));
                line.t = t;
            }
            assert!(line.press());
            line.t = at + SKIP_SECS - 0.001;
            assert!(matches!(line.now().0, Phase::Dissolve(_)));
            line.t = at + SKIP_SECS;
            assert_eq!(line.now().0, Phase::Done);
        }
        // До 0,4 с пропуска нет.
        let mut early = Timeline { t: 0.2, ..default() };
        assert!(!early.press());
    }

    #[test]
    fn skip_mid_dissolve_keeps_progress() {
        let mut line = Timeline::default();
        line.start(Some(2.0));
        line.t = 1.0 + 0.8 * 2.0;
        let Phase::Dissolve(p) = line.now().0 else { panic!() };
        assert!(line.press());
        let Phase::Dissolve(q) = line.now().0 else { panic!() };
        assert!((p - q).abs() < 1e-6);
    }

    #[test]
    fn grid_sizes() {
        assert_eq!(grid(0, 1920, 1080), (120, 68, 16));
        assert_eq!(grid(0, 1280, 720), (117, 66, 11));
        assert_eq!(grid(0, 2560, 1440), (122, 69, 21));
        assert_eq!(grid(3, 1920, 1080), (960, 540, 2));
        // Окно стало другим: сетка пересчитана, клетки снова квадратные и закрывают экран.
        let (gw, gh, px) = grid(0, 1000, 900);
        assert!(gw * px >= 1000 && gh * px >= 900 && px == 13);
        let mut cells = Cells::default();
        assert!(cells.resize(120, 68, 16));
        assert!(!cells.resize(120, 68, 16));
        assert!(cells.resize(gw, gh, px));
        assert_eq!(cells.state.len(), (gw * gh) as usize);
    }
}
