//! Экран терминала (Prerelease 5, этап 4): лёгкое размытие и свечение букв, чуть выпуклое
//! стекло, мелкое зерно без сетки, глубина экрана в корпусе, свет экрана на рамку и
//! привыкание глаз к яркому экрану в темноте.
//!
//! Как устроено:
//! - Один полноэкранный проход `TermFx` (шейдер `term_screen.wesl`) на камере интерфейса,
//!   сразу после рисования интерфейса (`ui_pass`). Компонент висит на камере только пока
//!   открыт терминал и пока гаснет после закрытия — в остальное время прохода нет.
//! - Где экран: чёрный экран окна помечен `CrtScreen` (терминалы сектора, Облучатель,
//!   автомат, КПК, таблица Ларбадора), у терминала смерти — всё окно (`DeathState::terminal_secs`).
//! - Привыкание (`adapt`): сначала экран слепит (ярче, ореол, чуть мягче), за ~1 с
//!   глаза привыкают, а всё вокруг экрана немного темнеет. Вспышек нет: всё — плавные экспоненты.

use crate::death_system::DeathState;
use bevy::core_pipeline::Core2d;
use bevy::core_pipeline::fullscreen_material::{FullscreenMaterial, FullscreenMaterialPlugin};
use bevy::ecs::schedule::ScheduleConfigs;
use bevy::ecs::system::BoxedSystem;
use bevy::prelude::*;
use bevy::render::extract_component::ExtractComponent;
use bevy::render::render_resource::ShaderType;
use bevy::render::RenderApp;
use bevy::shader::ShaderRef;
use bevy::ui::IsDefaultUiCamera;

// ---------- Все настройки ----------

/// Размытие букв: доля мягкой картинки (0 — чётко).
const BLUR: f32 = 0.30;
/// Выпуклость стекла: сдвиг в углах в долях половины экрана.
const BULGE: f32 = 0.012;
/// Сила зерна (±, в долях яркости).
const GRAIN: f32 = 0.045;
/// Тень от корпуса по краям экрана и затемнение углов.
const DEPTH: f32 = 0.55;
/// Свечение букв (ореол) и свет экрана на корпус вокруг.
const HALO: f32 = 0.38;
const SPILL: f32 = 0.16;
/// Полосы развёртки: сила.
const SCAN: f32 = 0.05;

/// Привыкание: насколько экран ярче в первый миг и за сколько это проходит, с.
const GLARE: f32 = 0.32;
const GLARE_SECS: f32 = 0.55;
/// Ореол в первый миг (добавка к `HALO`, в разах).
const GLARE_HALO: f32 = 1.3;
/// Добавочная мягкость в первый миг (меньше — чтобы текст сразу читался).
const GLARE_BLUR: f32 = 0.22;
/// Вокруг экрана темнеет на столько, за столько секунд.
const SURROUND_DIM: f32 = 0.24;
const SURROUND_SECS: f32 = 1.1;
/// После закрытия эффект гаснет за столько секунд.
const FADE_OUT: f32 = 0.35;
/// Терминал смерти: эффект набирает силу за столько секунд (как проявляется рамка).
const DEATH_BOOT: f32 = 0.4;

/// Чёрный экран окна-терминала. `glow` — цвет его света (по цвету текста).
#[derive(Component, Clone, Copy)]
pub struct CrtScreen {
    pub glow: Color,
}

impl Default for CrtScreen {
    fn default() -> Self {
        CrtScreen { glow: crate::death_system::GREEN }
    }
}

/// Поля совпадают со `struct Term` в `term_screen.wesl`.
#[derive(Component, ExtractComponent, Clone, Copy, ShaderType, Default, Debug)]
#[extract_app(RenderApp)]
pub struct TermFx {
    /// Экран в точках окна: левый верх и правый низ.
    rect: Vec4,
    /// Цвет света экрана (линейный), w — сила света на корпус.
    glow: Vec4,
    /// x: размытие, y: выпуклость, z: зерно, w: глубина.
    look: Vec4,
    /// x: яркость экрана, y: ореол, z: темнее вокруг, w: время, с.
    adapt: Vec4,
    /// x: масштаб (высота окна / 1080), y: общая сила 0..1, z: полосы, w: 1 — экран на всё окно, 2 — он синий.
    extra: Vec4,
}

impl FullscreenMaterial for TermFx {
    fn fragment_shader() -> ShaderRef {
        "shaders/term_screen.wesl".into()
    }

    fn schedule() -> impl bevy::ecs::schedule::ScheduleLabel + Clone {
        Core2d
    }

    // После рисования интерфейса: эффект ложится на буквы экрана.
    fn schedule_configs(system: ScheduleConfigs<BoxedSystem>) -> ScheduleConfigs<BoxedSystem> {
        system.after(bevy::ui_render::render_pass::ui_pass).before(bevy::core_pipeline::upscaling::upscaling)
    }
}

/// Какой экран сейчас открыт и сколько.
#[derive(Resource, Default)]
struct Adapt {
    /// Секунды с открытия.
    t: f32,
    /// Общая сила 0..1 (растёт сразу, гаснет за `FADE_OUT`).
    on: f32,
    last: Option<Shown>,
}

#[derive(Clone, Copy, PartialEq)]
struct Shown {
    rect: Vec4,
    glow: Color,
    full: bool,
    /// Синий экран загрузки: зерно в цвет фона.
    blue: bool,
}

/// Привыкание глаз через `t` секунд после открытия: (яркость, ореол, мягкость, темнее вокруг).
fn adaptation(t: f32) -> (f32, f32, f32, f32) {
    let glare = (-t.max(0.0) / GLARE_SECS).exp();
    let dim = SURROUND_DIM * (1.0 - (-t.max(0.0) / SURROUND_SECS).exp());
    (1.0 + GLARE * glare, 1.0 + GLARE_HALO * glare, BLUR + GLARE_BLUR * glare, dim)
}

/// Открытый экран: терминал смерти на всё окно или самый большой видимый `CrtScreen`.
fn shown(death: &DeathState, loading: f32, size: Vec2, screens: &Query<(&CrtScreen, &ComputedNode, &UiGlobalTransform, &InheritedVisibility)>) -> Option<(Shown, f32)> {
    if let Some(u) = death.terminal_secs() {
        let s = Shown { rect: Vec4::new(0.0, 0.0, size.x, size.y), glow: crate::death_system::GREEN, full: true, blue: false };
        return Some((s, (u / DEATH_BOOT).clamp(0.0, 1.0)));
    }
    // «Сохраняем мир…» и «Загружаем мир…»: сила — насколько экран уже закрыт пикселями.
    if loading > 0.0 {
        return Some((Shown { rect: Vec4::new(0.0, 0.0, size.x, size.y), glow: crate::loading::GLOW, full: true, blue: true }, loading * loading));
    }
    screens
        .iter()
        .filter(|(_, n, _, v)| v.get() && n.size().x > 8.0 && n.size().y > 8.0)
        .max_by(|a, b| (a.1.size().x * a.1.size().y).total_cmp(&(b.1.size().x * b.1.size().y)))
        .map(|(c, n, tf, _)| {
            let half = n.size() * 0.5;
            let at = tf.translation;
            (Shown { rect: Vec4::new(at.x - half.x, at.y - half.y, at.x + half.x, at.y + half.y), glow: c.glow, full: false, blue: false }, 1.0)
        })
}

#[allow(clippy::type_complexity)]
fn drive(
    mut commands: Commands,
    time: Res<Time<Real>>,
    (death, loading): (Res<DeathState>, Res<crate::loading::Loading>),
    mut adapt: ResMut<Adapt>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    screens: Query<(&CrtScreen, &ComputedNode, &UiGlobalTransform, &InheritedVisibility)>,
    cams: Query<(Entity, Option<&TermFx>), With<IsDefaultUiCamera>>,
) {
    let Ok((cam, fx)) = cams.single() else {
        return;
    };
    let size = windows.single().map_or(Vec2::new(1920.0, 1080.0), |w| w.physical_size().as_vec2());
    let dt = time.delta_secs().min(0.1);
    let now = shown(&death, loading.alpha(), size, &screens);
    match now {
        Some((s, boot)) => {
            // Только что открыли (или почти погасший снова открыли) — глаза привыкают заново.
            if adapt.last.is_none() || adapt.on < 0.5 {
                adapt.t = 0.0;
            }
            adapt.on = if s.full { boot } else { 1.0 };
            adapt.last = Some(s);
            adapt.t += dt;
        }
        None => {
            adapt.on = (adapt.on - dt / FADE_OUT).max(0.0);
            adapt.t += dt;
            if adapt.on <= 0.0 {
                adapt.last = None;
            }
        }
    }
    let Some(s) = adapt.last else {
        if fx.is_some() {
            commands.entity(cam).remove::<TermFx>();
        }
        return;
    };
    let (bright, halo, blur, dim) = adaptation(adapt.t);
    let g = s.glow.to_linear();
    let want = TermFx {
        rect: s.rect,
        glow: Vec4::new(g.red, g.green, g.blue, SPILL),
        look: Vec4::new(blur, BULGE, GRAIN, DEPTH),
        adapt: Vec4::new(bright, HALO * halo, if s.full { 0.0 } else { dim }, time.elapsed_secs_wrapped()),
        extra: Vec4::new(size.y / 1080.0, adapt.on, SCAN, s.full as u8 as f32 + s.blue as u8 as f32),
    };
    commands.entity(cam).insert(want);
}

pub struct TermFxPlugin;

impl Plugin for TermFxPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(FullscreenMaterialPlugin::<TermFx>::default())
            .init_resource::<Adapt>()
            .add_systems(PostUpdate, drive.after(bevy::ui::UiSystems::Layout));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eyes_adapt_smoothly() {
        let (b0, h0, s0, d0) = adaptation(0.0);
        assert!(b0 > 1.0 && h0 > 1.0 && s0 > BLUR && d0 == 0.0);
        // Без скачков: за кадр меняется мало.
        let mut prev = adaptation(0.0);
        for i in 1..300 {
            let a = adaptation(i as f32 / 60.0);
            assert!((a.0 - prev.0).abs() < 0.02 && (a.3 - prev.3).abs() < 0.01);
            prev = a;
        }
        // Через 3 с глаза привыкли: яркость обычная, вокруг темнее.
        let (b, _, s, d) = adaptation(3.0);
        assert!((b - 1.0).abs() < 0.01 && (s - BLUR).abs() < 0.01 && d > SURROUND_DIM * 0.9);
        // Мягкость не мешает читать.
        assert!(s0 < 0.6);
    }
}
