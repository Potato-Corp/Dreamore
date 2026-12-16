//! Пиксельный рендер (PixelRenderPlugin): три прохода.
//!
//! 1. 3D-камера рисует сцену в маленькую картинку (`PixelTarget`, по умолчанию 270 строк):
//!    без сглаживания (Msaa::Off, без TAA/FXAA/SMAA), без HDR и bloom, ближайший сэмплер.
//! 2. Камера экрана (слой 1) растягивает картинку на окно квадратом с ближайшим сэмплером.
//!    При `integer_scale` каждый пиксель картинки — ровно k×k физических точек окна.
//! 3. Камера интерфейса рисует UI поверх в полном разрешении окна.
//!
//! Все настройки — в `PixelSettings`, читаются из `assets/config/pixel.ron` и перечитываются на ходу.
//! F1–F7 переключают отладочные режимы (см. `debug_keys`), F3 листает разрешение 180/270/360.

use bevy::camera::visibility::RenderLayers;
use bevy::camera::{ClearColorConfig, RenderTarget};
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, TextureFormat};
use bevy::shader::ShaderRef;
use bevy::sprite_render::{Material2d, Material2dPlugin};
use bevy::ui::IsDefaultUiCamera;
use bevy::window::PrimaryWindow;
use serde::Deserialize;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::SystemTime;

/// Размер картинки при запуске (до того, как окно известно).
const START_W: u32 = 480;
const START_H: u32 = 270;
/// Разрешения, которые листает F3.
const HEIGHTS: [u32; 4] = [180, 270, 360, 540];

static W: AtomicU32 = AtomicU32::new(START_W);
static H: AtomicU32 = AtomicU32::new(START_H);
/// Фильтр контуров поверх пиксельной картинки (выключен; /pixelfx включает для сравнения).
static FX_ON: AtomicBool = AtomicBool::new(false);

/// Текущий размер картинки, в которую рисует 3D-камера.
pub fn size() -> UVec2 {
    UVec2::new(W.load(Ordering::Relaxed), H.load(Ordering::Relaxed))
}

/// Все ручки пиксельного облика. Значения по умолчанию совпадают с `assets/config/pixel.ron`.
#[derive(Resource, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct PixelSettings {
    /// Строк внутренней картинки (180..360). Ширина — по пропорциям окна.
    pub internal_height: u32,
    /// Целый масштаб без полос (высота подбирается ближе к internal_height),
    /// иначе ровно internal_height строк, дробный масштаб и чёрные полосы по краям.
    pub integer_scale: bool,
    /// Текселей на метр мира (этап 2).
    pub texel_density: f32,
    pub dither_strength: f32,
    pub light_bands: u32,
    pub palette_strength: f32,
    pub fog_start: f32,
    pub fog_end: f32,
    pub texel_snap: bool,
    pub dither: bool,
    pub light_banding: bool,
    pub sparkles: bool,
    pub fog: bool,
    pub fly_speed: f32,
}

impl Default for PixelSettings {
    fn default() -> Self {
        Self {
            internal_height: 360,
            integer_scale: true,
            texel_density: 16.0,
            dither_strength: 0.35,
            light_bands: 4,
            palette_strength: 1.0,
            fog_start: 18.0,
            fog_end: 25.0,
            texel_snap: true,
            dither: true,
            light_banding: true,
            sparkles: true,
            fog: true,
            fly_speed: 1.0,
        }
    }
}

const CONFIG: &str = "config/pixel.ron";

impl PixelSettings {
    /// Читает настройки из файла; при ошибке пишет её в лог и берёт значения по умолчанию.
    pub fn load() -> Self {
        let path = crate::assets_dir().join(CONFIG);
        match std::fs::read_to_string(&path) {
            Ok(text) => match ron::from_str::<PixelSettings>(&text) {
                Ok(s) => s,
                Err(e) => {
                    warn!("{}: {e}", path.display());
                    Self::default()
                }
            },
            Err(e) => {
                warn!("{}: {e}", path.display());
                Self::default()
            }
        }
    }
}

/// «Размер пикселя» из настроек (1–4): строк картинки `by_size`, 2 — обычный вид.
#[derive(Resource, Clone, Copy, PartialEq, Eq, Debug)]
pub struct PixelSize(pub u32);

/// Строк картинки для размера пикселя: на экране 1080 это 2, 3, 4 и 6 точек на пиксель.
fn by_size(n: u32) -> u32 {
    [540, 360, 270, 180][(n.clamp(1, 4) - 1) as usize]
}

fn follow_size(size: Res<PixelSize>, mut s: ResMut<PixelSettings>) {
    if size.is_changed() {
        s.internal_height = by_size(size.0);
    }
}

/// Картинка, в которую рисует 3D-камера игрока.
#[derive(Resource)]
pub struct PixelTarget(pub Handle<Image>);

/// Картинка отражений воды (половина размера основной): меняется вместе с ней.
#[derive(Resource)]
pub struct ReflectionTarget(pub Handle<Image>);

/// Показывать ли панель отладки всё время (в showcase — да; в игре — 3 с после F-клавиши).
#[derive(Resource, Default)]
pub struct DebugOverlay {
    pub always: bool,
    shown_until: f32,
}

impl DebugOverlay {
    pub fn always() -> Self {
        Self { always: true, shown_until: 0.0 }
    }
}

#[derive(Component)]
struct PixelScreen;

#[derive(Component)]
struct OverlayText;

/// Экран с пиксельным фильтром (`assets/shaders/pixel.wesl`): контуры и кромки по перепадам яркости.
#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct PixelMaterial {
    /// x: сила (0 — без фильтра), y: порог перепада, z: уровни цвета, w: сила светлой кромки.
    #[uniform(0)]
    pub params: Vec4,
    #[texture(1)]
    #[sampler(2)]
    pub screen: Handle<Image>,
    /// Дизеринг: x — сила 0..1, y — уровни цвета (`set_dither`).
    #[uniform(3)]
    pub dither: Vec4,
}

/// Сила дизеринга (биты f32), её ставят подводные туннели.
static DITHER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// Уровней цвета при дизеринге.
const DITHER_LEVELS: f32 = 9.0;

/// Включить дизеринг экрана с силой `k` (0 — выключен).
pub fn set_dither(k: f32) {
    DITHER.store(k.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
}

impl Material2d for PixelMaterial {
    fn fragment_shader() -> ShaderRef {
        "shaders/pixel.wesl".into()
    }
}

/// Настройки фильтра по умолчанию.
pub const FILTER: Vec4 = Vec4::new(1.0, 0.04, 14.0, 0.65);

pub struct PixelPlugin;

impl Plugin for PixelPlugin {
    fn build(&self, app: &mut App) {
        // PreStartup: игрок берёт картинку при создании камеры в Startup.
        app.add_plugins(Material2dPlugin::<PixelMaterial>::default())
            .insert_resource(PixelSettings::load())
            .init_resource::<DebugOverlay>()
            .add_systems(PreStartup, setup_target)
            .add_systems(Startup, setup_screen)
            .add_systems(Update, (reload_settings, follow_size, debug_keys, fit_screen, overlay).chain())
            .add_systems(Update, filter_cmd.run_if(on_message::<crate::chat::ChatCommand>));
    }
}

fn setup_target(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let image = target_image(START_W, START_H, ImageSampler::nearest());
    commands.insert_resource(PixelTarget(images.add(image)));
}

fn setup_screen(
    mut commands: Commands,
    target: Res<PixelTarget>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<PixelMaterial>>,
) {
    // Проход 2: только экран (слой 1). Чёрный фон — полосы по краям, если масштаб не целый.
    commands.spawn((
        Camera2d,
        // order 1 — камера руки (viewmodel), она рисует в ту же картинку после мира.
        Camera { order: 2, clear_color: ClearColorConfig::Custom(Color::BLACK), ..default() },
        RenderLayers::layer(1),
    ));
    // Проход 3: интерфейс в полном разрешении окна поверх всего.
    commands.spawn((
        Camera2d,
        Camera { order: 3, clear_color: ClearColorConfig::None, ..default() },
        RenderLayers::none(),
        IsDefaultUiCamera,
    ));
    commands.spawn((
        Mesh2d(meshes.add(Rectangle::new(1.0, 1.0))),
        MeshMaterial2d(mats.add(PixelMaterial { params: FILTER, screen: target.0.clone(), dither: Vec4::new(0.0, DITHER_LEVELS, 0.0, 0.0) })),
        Transform::from_scale(Vec3::new(START_W as f32, START_H as f32, 1.0)),
        RenderLayers::layer(1),
        PixelScreen,
    ));
    commands.spawn((
        Text::new(""),
        TextFont { font_size: 16.0.into(), ..default() },
        TextColor(Color::srgb(0.85, 1.0, 0.85)),
        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.6)),
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(8.0),
            top: Val::Px(8.0),
            padding: UiRect::all(Val::Px(4.0)),
            ..default()
        },
        Visibility::Hidden,
        GlobalZIndex(1000),
        OverlayText,
    ));
}

/// /pixelfx — включить или выключить пиксельный фильтр (сравнить).
fn filter_cmd(mut cmds: MessageReader<crate::chat::ChatCommand>) {
    for c in cmds.read() {
        if c.0.trim() == "pixelfx" {
            FX_ON.store(!FX_ON.load(Ordering::Relaxed), Ordering::Relaxed);
        }
    }
}

/// Раз в секунду смотрит, не изменился ли файл настроек, и перечитывает его.
fn reload_settings(
    time: Res<Time>,
    mut settings: ResMut<PixelSettings>,
    mut next_check: Local<f32>,
    mut stamp: Local<Option<SystemTime>>,
) {
    if time.elapsed_secs() < *next_check {
        return;
    }
    *next_check = time.elapsed_secs() + 1.0;
    let path = crate::assets_dir().join(CONFIG);
    let Ok(modified) = std::fs::metadata(&path).and_then(|m| m.modified()) else {
        return;
    };
    if stamp.is_none() {
        *stamp = Some(modified);
        return;
    }
    if *stamp != Some(modified) {
        *stamp = Some(modified);
        let fresh = PixelSettings::load();
        if fresh != *settings {
            info!("pixel.ron перечитан");
            *settings = fresh;
        }
    }
}

/// F1 снап текселей, F2 дизеринг, F3 разрешение, F4 полосы света, F5 искры, F6 туман,
/// F7 скорость свободной камеры.
fn debug_keys(
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
    mut s: ResMut<PixelSettings>,
    mut overlay: ResMut<DebugOverlay>,
) {
    let mut any = true;
    if keys.just_pressed(KeyCode::F1) {
        s.texel_snap = !s.texel_snap;
    } else if keys.just_pressed(KeyCode::F2) {
        s.dither = !s.dither;
    } else if keys.just_pressed(KeyCode::F3) {
        let i = HEIGHTS.iter().position(|&h| h == s.internal_height).map_or(1, |i| i + 1);
        s.internal_height = HEIGHTS[i % HEIGHTS.len()];
    } else if keys.just_pressed(KeyCode::F4) {
        s.light_banding = !s.light_banding;
    } else if keys.just_pressed(KeyCode::F5) {
        s.sparkles = !s.sparkles;
    } else if keys.just_pressed(KeyCode::F6) {
        s.fog = !s.fog;
    } else if keys.just_pressed(KeyCode::F7) {
        s.fly_speed = match s.fly_speed {
            v if v < 0.7 => 1.0,
            v if v < 1.5 => 2.5,
            _ => 0.5,
        };
    } else {
        any = false;
    }
    if any {
        overlay.shown_until = time.elapsed_secs() + 3.0;
    }
}

fn overlay(
    s: Res<PixelSettings>,
    o: Res<DebugOverlay>,
    time: Res<Time>,
    mut text: Query<(&mut Text, &mut Visibility), With<OverlayText>>,
) {
    let Ok((mut t, mut vis)) = text.single_mut() else {
        return;
    };
    let show = o.always || time.elapsed_secs() < o.shown_until;
    let want = if show { Visibility::Inherited } else { Visibility::Hidden };
    if *vis != want {
        *vis = want;
    }
    if !show {
        return;
    }
    let on = |b: bool| if b { "on" } else { "off" };
    let px = size();
    let line = format!(
        "F1 snap {}  F2 dither {}  F3 {}x{}  F4 bands {}  F5 sparkles {}  F6 fog {}  F7 speed {}",
        on(s.texel_snap),
        on(s.dither),
        px.x,
        px.y,
        on(s.light_banding),
        on(s.sparkles),
        on(s.fog),
        s.fly_speed
    );
    if t.0 != line {
        t.0 = line;
    }
}

/// Размер картинки и раскладка экрана для окна `phys` (физические точки).
/// Возвращает размер картинки, сколько физических точек на её пиксель и сдвиг левого нижнего
/// угла картинки от левого нижнего угла окна (в физических точках, при целом масштабе целый).
pub fn layout(phys: Vec2, s: &PixelSettings) -> (UVec2, f32, Vec2) {
    let target = s.internal_height.clamp(90, 1080) as f32;
    if s.integer_scale {
        // k×k точек на пиксель; картинка покрывает окно целиком, лишнее (< 2k точек) за краем.
        let k = (phys.y / target).round().max(1.0);
        let even = |v: f32| ((v / k).ceil() as u32 + 1) & !1;
        let size = UVec2::new(even(phys.x).max(2), even(phys.y).max(2));
        let over = size.as_vec2() * k - phys;
        (size, k, -(over / 2.0).floor())
    } else {
        let h = target as u32 & !1;
        let w = ((phys.x / phys.y * target).round() as u32).max(2) & !1;
        let size = UVec2::new(w, h);
        let k = (phys.x / w as f32).min(phys.y / h as f32);
        let off = (phys - size.as_vec2() * k) / 2.0;
        (size, k, off)
    }
}

/// Пустая картинка-цель для камеры.
fn target_image(w: u32, h: u32, sampler: ImageSampler) -> Image {
    let mut image = Image::new_target_texture(w, h, TextureFormat::Bgra8UnormSrgb, None);
    image.sampler = sampler;
    image
}

#[allow(clippy::too_many_arguments)]
fn fit_screen(
    window: Query<&Window, With<PrimaryWindow>>,
    settings: Res<PixelSettings>,
    mut target: ResMut<PixelTarget>,
    reflection: Option<ResMut<ReflectionTarget>>,
    mut images: ResMut<Assets<Image>>,
    mut screen: Query<(&mut Transform, &MeshMaterial2d<PixelMaterial>), With<PixelScreen>>,
    mut mats: ResMut<Assets<PixelMaterial>>,
    mut cameras: Query<(&mut RenderTarget, &mut Projection)>,
) {
    let (Ok(window), Ok((mut tf, mat))) = (window.single(), screen.single_mut()) else {
        return;
    };
    let phys = Vec2::new(window.physical_width() as f32, window.physical_height() as f32);
    if phys.x < 2.0 || phys.y < 2.0 {
        return;
    }
    let strength = if FX_ON.load(Ordering::Relaxed) { FILTER.x } else { 0.0 };
    let dither = f32::from_bits(DITHER.load(Ordering::Relaxed));
    if mats.get(&mat.0).is_some_and(|m| m.params.x != strength || (m.dither.x - dither).abs() > 1e-3)
        && let Some(mut m) = mats.get_mut(&mat.0)
    {
        m.params.x = strength;
        m.dither.x = dither;
    }
    let (want, k, off) = layout(phys, &settings);
    if want != size() {
        // Новые картинки нужного размера; камеры и экран переключаем на них.
        // (Менять размер старой на месте нельзя: камера продолжала рисовать в прежнюю текстуру.)
        let main = images.add(target_image(want.x, want.y, ImageSampler::nearest()));
        let old_main = std::mem::replace(&mut target.0, main.clone());
        let mut refl_swap = None;
        if let Some(mut r) = reflection {
            let new = images.add(target_image(want.x / 2, want.y / 2, ImageSampler::linear()));
            refl_swap = Some((std::mem::replace(&mut r.0, new.clone()), new));
        }
        for (mut rt, mut proj) in &mut cameras {
            // Иначе Bevy пересчитает размер камеры кадром позже других, размеры глубины у камер одной
            // картинки разойдутся, и рендер закроет игру (вылет при разворачивании окна).
            proj.set_changed();
            if let RenderTarget::Image(t) = rt.as_mut() {
                if t.handle == old_main {
                    t.handle = main.clone();
                } else if let Some((old, new)) = &refl_swap
                    && t.handle == *old
                {
                    t.handle = new.clone();
                }
            }
        }
        if let Some(mut m) = mats.get_mut(&mat.0) {
            m.screen = main;
        }
        W.store(want.x, Ordering::Relaxed);
        H.store(want.y, Ordering::Relaxed);
        info!("пиксельная картинка {}x{}, {k} точек на пиксель", want.x, want.y);
    }
    // Камера экрана меряет в логических точках, центр окна — 0.
    let sf = window.scale_factor();
    let quad = want.as_vec2() * k;
    let center = off + quad / 2.0 - phys / 2.0;
    tf.scale = (quad / sf).extend(1.0);
    tf.translation = (center / sf).extend(0.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(h: u32, integer: bool) -> PixelSettings {
        PixelSettings { internal_height: h, integer_scale: integer, ..default() }
    }

    #[test]
    fn integer_scale_covers_window_with_whole_pixels() {
        let (size, k, off) = layout(Vec2::new(1920.0, 1080.0), &s(270, true));
        assert_eq!((size, k), (UVec2::new(480, 270), 4.0));
        assert!(off.x <= 0.0 && off.y <= 0.0 && off.fract() == Vec2::ZERO);
        let (size, k, _) = layout(Vec2::new(1280.0, 720.0), &s(270, true));
        assert_eq!((size.y, k), (240, 3.0));
        // Картинка всегда закрывает окно целиком.
        for (w, h) in [(1366.0, 768.0), (1001.0, 607.0), (2560.0, 1440.0)] {
            let (size, k, off) = layout(Vec2::new(w, h), &s(270, true));
            assert!(size.x as f32 * k + off.x >= w && size.y as f32 * k + off.y >= h);
        }
    }

    #[test]
    fn fractional_scale_keeps_exact_height_and_letterboxes() {
        let (size, k, off) = layout(Vec2::new(1280.0, 720.0), &s(270, false));
        assert_eq!(size, UVec2::new(480, 270));
        assert!((k - 720.0 / 270.0).abs() < 1e-4 && off.x.abs() < 1e-3);
    }
}
