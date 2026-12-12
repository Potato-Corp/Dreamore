//! Пиксельный облик хотбара и окон (глобальная переделка, 2026-11-21): тёмное потёртое железо
//! и дуб. Картинки рисуются кодом пикселями по PX точек, фильтр — ближайший пиксель.

use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

/// Сколько точек экрана в одном пикселе рисунка.
pub const PX: u32 = 2;
/// Клетка — 28 пикселей рисунка (56 точек).
pub const CELL: u32 = 28;

type Rgba = [u8; 4];

/// Вид клетки.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum CellLook {
    Normal,
    Hover,
    Selected,
}

/// Цвет из 0xRRGGBB, непрозрачный.
const fn hex(c: u32) -> Rgba {
    [(c >> 16) as u8, (c >> 8) as u8, c as u8, 255]
}

/// Картинка размером `w`×`h` пикселей рисунка, каждый — квадрат PX×PX.
fn paint(w: u32, h: u32, f: impl Fn(i32, i32) -> Rgba) -> Image {
    let (sw, sh) = (w * PX, h * PX);
    let mut data = Vec::with_capacity((sw * sh * 4) as usize);
    for y in 0..sh {
        for x in 0..sw {
            data.extend_from_slice(&f((x / PX) as i32, (y / PX) as i32));
        }
    }
    let mut img = Image::new(
        Extent3d {
            width: sw,
            height: sh,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    img.sampler = ImageSampler::nearest();
    img
}

/// Псевдослучайное число 0..100 для пикселя (одинаковое при каждом рисовании).
fn noise(x: i32, y: i32, k: i32) -> i32 {
    let mut v = (x as u32).wrapping_mul(374_761_393) ^ (y as u32).wrapping_mul(668_265_263) ^ (k as u32).wrapping_mul(2_246_822_519);
    v = (v ^ (v >> 13)).wrapping_mul(1_274_126_177);
    ((v ^ (v >> 16)) % 100) as i32
}

/// Светлее (k > 0) или темнее (k < 0) на k по каждому каналу.
fn lift(mut c: Rgba, k: i32) -> Rgba {
    for ch in c.iter_mut().take(3) {
        *ch = (*ch as i32 + k).clamp(0, 255) as u8;
    }
    c
}

/// Расстояние до края (0 — крайний пиксель); `None` — срезанный угловой пиксель.
fn depth(x: i32, y: i32, w: i32, h: i32) -> Option<i32> {
    let (dx, dy) = (x.min(w - 1 - x), y.min(h - 1 - y));
    if dx == 0 && dy == 0 {
        return None;
    }
    Some(dx.min(dy))
}

const AMBER: Rgba = hex(0xf59e0b);
const AMBER_HI: Rgba = hex(0xfcd34d);
const AMBER_LO: Rgba = hex(0xb45309);
/// Светлая рамка выбранной клетки.
const FRAME_HI: Rgba = hex(0xfff6dc);
const FRAME: Rgba = hex(0xe4d6b0);
const FRAME_LO: Rgba = hex(0x8f8467);

/// Клетка хотбара и рюкзака: тёмное железо. Рамка 2 px: внешняя фаска #4a4f59 (сверху-слева
/// светлее), внутренняя #2c3038; внутри угольно-сланцевая заливка #1c1e24 с тенью #111217
/// сверху и слева и редкими потёртостями. У выбранной — янтарные уголки-скобы #f59e0b.
pub fn cell(look: CellLook) -> Image {
    let n = CELL as i32;
    let up = match look {
        CellLook::Normal => 0,
        CellLook::Hover => 14,
        CellLook::Selected => 8,
    };
    paint(CELL, CELL, |x, y| {
        let Some(d) = depth(x, y, n, n) else {
            return [0, 0, 0, 0];
        };
        let lit = x + y < n;
        if look == CellLook::Selected {
            // Выбранная: светлая рамка (свет сверху-слева), янтарные уголки-скобы поверх.
            let (dx, dy) = (x.min(n - 1 - x), y.min(n - 1 - y));
            if d <= 1 && dx < 4 && dy < 4 {
                return if d == 0 { if lit { AMBER_HI } else { AMBER } } else { AMBER_LO };
            }
            match d {
                0 => return if lit { FRAME_HI } else { FRAME },
                1 => return FRAME_LO,
                _ => {}
            }
        }
        match d {
            0 => lift(if lit { hex(0x5b616c) } else { hex(0x3c4049) }, up),
            1 => lift(hex(0x2c3038), up / 2),
            _ => {
                // Вдавленная ячейка: тень внутри сверху и слева, светлый край снизу и справа.
                if y == 2 || x == 2 || (y == 3 && x > 2) {
                    return hex(0x111217);
                }
                if y == n - 3 || x == n - 3 {
                    return lift(hex(0x2a2d35), up / 2);
                }
                let c = lift(hex(0x1c1e24), up / 2);
                match noise(x, y, 5) {
                    0..3 => lift(c, 5),
                    97.. => lift(c, -4),
                    _ => c,
                }
            }
        }
    })
}

/// Доска дуба для середины плашки: горизонтальные доски по 5 пикселей, швы, волокна.
fn oak(x: i32, y: i32) -> Rgba {
    let row = y.rem_euclid(20) / 5;
    let ry = y.rem_euclid(5);
    if ry == 4 {
        return hex(0x2e1a0c);
    }
    let base = if row % 2 == 0 { hex(0x4f2c16) } else { hex(0x55301a) };
    // Волокна: прерывистые светлые и тёмные черты вдоль доски.
    let g = noise(x / 3, y, row);
    if ry == 0 {
        return lift(base, 10);
    }
    match g {
        0..14 => hex(0x6b3e21),
        90.. => lift(base, -10),
        _ => base,
    }
}

/// Плашка хотбара и окон (режется на 9 частей, середина и края повторяются плиткой — пиксели
/// остаются квадратными): чёрный контур #121014, железная рама #4a4f59 с заклёпками,
/// внутри дубовые доски.
pub fn plate() -> Image {
    let n = 32;
    paint(n as u32, n as u32, |x, y| {
        let Some(d) = depth(x, y, n, n) else {
            return [0, 0, 0, 0];
        };
        let lit = x + y < n;
        let corner = (x == 3 || x == n - 4) && (y == 3 || y == n - 4);
        match d {
            0 => hex(0x121014),
            1 => if lit { hex(0x646b78) } else { hex(0x3b4048) },
            2 | 3 => {
                if corner {
                    return hex(0x1e2024);
                }
                if (x == 2 || x == n - 3) && (y == 2 || y == n - 3) {
                    return hex(0x646b78);
                }
                if noise(x, y, 9) < 6 { hex(0x434852) } else { hex(0x4a4f59) }
            }
            4 => hex(0x2c3038),
            5 => if lit { hex(0x22130a) } else { lift(oak(x, y), 8) },
            _ => oak(x, y),
        }
    })
}

/// Края плашки, которые не повторяются, в точках экрана.
pub const PLATE_BORDER: f32 = (6 * PX) as f32;

/// Кнопка: железная пластина, верх светлее; при наведении янтарная рамка.
pub fn button(hover: bool) -> Image {
    let n = 16;
    paint(n as u32, n as u32, |x, y| {
        let Some(d) = depth(x, y, n, n) else {
            return [0, 0, 0, 0];
        };
        let lit = x + y < n;
        match d {
            0 => hex(0x121014),
            1 => {
                if hover {
                    if lit { AMBER_HI } else { AMBER }
                } else if lit {
                    hex(0x7a8290)
                } else {
                    hex(0x2c3038)
                }
            }
            _ if y <= 5 => if hover { hex(0x5b616c) } else { hex(0x4a4f59) },
            _ => if hover { hex(0x4a4f59) } else { hex(0x3b4048) },
        }
    })
}

/// Обложка книги: кожа цвета `c` с тёмным краем, золотые уголки.
pub fn book_cover(c: u32) -> Image {
    let n = 24;
    let base = hex(c);
    paint(n as u32, n as u32, |x, y| {
        let Some(d) = depth(x, y, n, n) else {
            return [0, 0, 0, 0];
        };
        let (dx, dy) = (x.min(n - 1 - x), y.min(n - 1 - y));
        let lit = x + y < n;
        match d {
            0 => hex(0x120c10),
            _ if dx < 6 && dy < 6 && dx + dy < 8 => if lit { AMBER_HI } else { AMBER_LO },
            1 => lift(base, if lit { 40 } else { -45 }),
            _ => lift(base, if noise(x, y, 4) < 15 { -42 } else { -30 }),
        }
    })
}

/// Страница: пергамент с крапинками и тенью по краю.
pub fn paper() -> Image {
    let n = 32;
    paint(n as u32, n as u32, |x, y| {
        let Some(d) = depth(x, y, n, n) else {
            return [0, 0, 0, 0];
        };
        let c = hex(0xecd9ae);
        match d {
            0 => hex(0x6b4a26),
            1 => hex(0xc9ab74),
            _ => match noise(x, y, 7) {
                0..3 => lift(c, -10),
                97.. => lift(c, 8),
                _ => c,
            },
        }
    })
}

/// Клетка на странице; выбранная — с янтарной рамкой.
pub fn paper_cell(on: bool) -> Image {
    let n = CELL as i32;
    paint(CELL, CELL, |x, y| {
        let Some(d) = depth(x, y, n, n) else {
            return [0, 0, 0, 0];
        };
        match d {
            0 => if on { AMBER_LO } else { hex(0x8a6a3c) },
            1 => if on { AMBER } else { hex(0xb8965c) },
            2 if x + y < n => hex(0xb99c68),
            _ => hex(if on { 0xf3e2b8 } else { 0xd3ba86 }),
        }
    })
}

/// Режет картинку плашки или кнопки на 9 частей, середину и края повторяет плиткой.
pub fn sliced(image: Handle<Image>) -> ImageNode {
    ImageNode::new(image).with_mode(bevy::ui::widget::NodeImageMode::Sliced(TextureSlicer {
        border: BorderRect::all(PLATE_BORDER),
        center_scale_mode: SliceScaleMode::Tile { stretch_value: 1.0 },
        sides_scale_mode: SliceScaleMode::Tile { stretch_value: 1.0 },
        max_corner_scale: 1.0,
    }))
}

/// Все картинки облика, загруженные один раз.
#[derive(Resource, Clone)]
pub struct Skin {
    pub normal: Handle<Image>,
    pub hover: Handle<Image>,
    pub selected: Handle<Image>,
    pub plate: Handle<Image>,
    pub button: Handle<Image>,
}

impl Skin {
    pub fn new(images: &mut Assets<Image>) -> Self {
        Self {
            normal: images.add(cell(CellLook::Normal)),
            hover: images.add(cell(CellLook::Hover)),
            selected: images.add(cell(CellLook::Selected)),
            plate: images.add(plate()),
            button: images.add(button(false)),
        }
    }

    pub fn cell(&self, look: CellLook) -> Handle<Image> {
        match look {
            CellLook::Normal => self.normal.clone(),
            CellLook::Hover => self.hover.clone(),
            CellLook::Selected => self.selected.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selected_cell_has_light_frame_amber_corners_and_clear_corner_pixel() {
        let img = cell(CellLook::Selected);
        let d = img.data.as_ref().unwrap();
        let w = (CELL * PX) as usize;
        let at = |x: usize, y: usize| &d[(y * w + x) * 4..(y * w + x) * 4 + 4];
        assert_eq!(at(0, 0)[3], 0, "угол прозрачный");
        assert_eq!(at(2 * PX as usize, 0), &AMBER_HI, "янтарный уголок");
        assert_eq!(at(w / 2, 0), &FRAME_HI, "середина рамки — светлая");
    }
}
