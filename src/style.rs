//! Общий вид интерфейса: шрифты Windows (Segoe UI) и градиенты для кнопок, карточек и полосок.

use bevy::prelude::*;

/// Шрифты интерфейса. Если файла нет (не Windows), берётся Consolas или встроенный.
#[derive(Resource, Clone)]
pub struct Fonts {
    /// Обычный текст (Segoe UI Semibold).
    pub body: Handle<Font>,
    /// Кнопки и подписи (Segoe UI Bold).
    pub bold: Handle<Font>,
    /// Заголовки (Segoe UI Black).
    pub black: Handle<Font>,
    /// Значки ▶ ⚙ ★ ✕ (Segoe UI Symbol).
    pub symbol: Handle<Font>,
}

impl Fonts {
    /// Шрифт по размеру: крупное — Black, среднее — Bold, мелкое — Semibold.
    pub fn for_size(&self, size: f32) -> Handle<Font> {
        if size >= 28.0 {
            self.black.clone()
        } else if size >= 19.0 {
            self.bold.clone()
        } else {
            self.body.clone()
        }
    }

    pub fn text(&self, size: f32) -> TextFont {
        pixel_text(self.for_size(size), size)
    }
}

/// Шрифт игры: моноширинный и широкий, поэтому чуть мельче прежнего пиксельного.
pub fn pixel_text(font: Handle<Font>, size: f32) -> TextFont {
    let size = (size * 0.92).round().max(11.0);
    TextFont {
        font: font.into(),
        font_size: size.into(),
        ..default()
    }
}

/// Шрифт игры: Syne Mono (OFL) с дорисованной кириллицей (`tools/make_font.py`), встроен в exe.
/// Терминалы (экран смерти) — Sixtyfour, он в `death_system`.
pub const GAME_FONT: &[u8] = include_bytes!("../assets/fonts/DreamoreMono.ttf");

fn windows_font(fonts: &mut Assets<Font>, file: &str) -> Handle<Font> {
    for f in [file, "consola.ttf"] {
        if let Ok(bytes) = std::fs::read(format!("C:/Windows/Fonts/{f}")) {
            return fonts.add(Font::from_bytes(bytes));
        }
    }
    Handle::default()
}

pub struct StylePlugin;

impl Plugin for StylePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PreStartup, load_fonts);
    }
}

fn load_fonts(mut commands: Commands, mut fonts: ResMut<Assets<Font>>) {
    let pixel = fonts.add(Font::from_bytes(GAME_FONT.to_vec()));
    commands.insert_resource(Fonts {
        body: pixel.clone(),
        bold: pixel.clone(),
        black: pixel,
        symbol: windows_font(&mut fonts, "seguisym.ttf"),
    });
}

/// Линейный градиент по точкам цвета, равномерно. `angle` — как в `LinearGradient` (0 — вверх).
pub fn gradient(angle: f32, colors: &[Color]) -> BackgroundGradient {
    BackgroundGradient(vec![Gradient::from(LinearGradient::new(
        angle,
        colors.iter().map(|c| ColorStop::auto(*c)).collect(),
    ))])
}

/// Сверху вниз.
pub fn vertical(colors: &[Color]) -> BackgroundGradient {
    gradient(LinearGradient::TO_BOTTOM, colors)
}

/// Слева направо.
pub fn horizontal(colors: &[Color]) -> BackgroundGradient {
    gradient(LinearGradient::TO_RIGHT, colors)
}
