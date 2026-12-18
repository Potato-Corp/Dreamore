//! Общий вид интерфейса: шрифты Windows (Segoe UI) и градиенты для кнопок, карточек и полосок.

use bevy::prelude::*;

/// Шрифты интерфейса, все встроены в exe.
#[derive(Resource, Clone)]
pub struct Fonts {
    /// Обычный текст (Segoe UI Semibold).
    pub body: Handle<Font>,
    /// Кнопки и подписи (Segoe UI Bold).
    pub bold: Handle<Font>,
    /// Заголовки (Segoe UI Black).
    pub black: Handle<Font>,
    /// Значки ▶ ⚙ ★ ✕ (`SYMBOL_FONT`).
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

/// Значки меню: свой шрифт (`tools/make_symbols.py`), встроен в exe. Раньше брался `seguisym.ttf` из
/// `C:/Windows/Fonts`: где файла нет, вместо значков были белые квадраты.
// Корзина — свой знак шрифта.
pub const BIN: &str = "\u{e000}";
const SYMBOL_FONT: &[u8] = include_bytes!("../assets/fonts/DreamoreSymbols.ttf");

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
        symbol: fonts.add(Font::from_bytes(SYMBOL_FONT.to_vec())),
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

#[cfg(test)]
mod tests {
    /// Все значки меню есть во встроенном шрифте: иначе на экране белый квадрат.
    #[test]
    fn every_menu_icon_is_in_the_symbol_font() {
        let data = super::SYMBOL_FONT;
        let u16_at = |i: usize| u16::from_be_bytes([data[i], data[i + 1]]) as usize;
        let u32_at = |i: usize| (u16_at(i) << 16) | u16_at(i + 2);
        let cmap = (0..u16_at(4)).map(|k| 12 + k * 16).find(|r| &data[*r..r + 4] == b"cmap").map(|r| u32_at(r + 8)).expect("cmap");
        // Таблица Windows Unicode, формат 4: отрезки кодов.
        let sub = (0..u16_at(cmap + 2)).map(|k| cmap + 4 + k * 8).find(|r| (u16_at(*r), u16_at(r + 2)) == (3, 1)).map(|r| cmap + u32_at(r + 4)).expect("таблица 3, 1");
        assert_eq!(u16_at(sub), 4);
        let n = u16_at(sub + 6) / 2;
        let has = |c: usize| (0..n).any(|k| (u16_at(sub + 16 + n * 2 + k * 2)..=u16_at(sub + 14 + k * 2)).contains(&c));
        for c in "▶⚙✕✚✔⌂★•✎⧉✦→".chars().chain(super::BIN.chars()) {
            assert!(has(c as usize), "нет {c:?}");
        }
        assert!(!has('Ж' as usize));
    }
}
