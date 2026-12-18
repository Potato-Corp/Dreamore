//! Свой курсор Dreamore: гладкая синяя стрелка (правка пользователя 2026-12-15, раньше была пиксельной).
//! Синий контур, внутри медленно течёт сине-голубой градиент. Над кнопкой он за `HOVER_SECS`
//! переходит в оранжево-фиолетовый, после кнопки так же медленно возвращается; при нажатии темнеет.
//!
//! Это настоящий курсор системы (`CursorIcon::Custom`), а не узел интерфейса: он не отстаёт от мыши
//! и попадает точно при любом размере окна, игра только меняет ему картинку. Переходы — заранее
//! нарисованные кадры (`HOVER_STEPS` × `PRESS_STEPS` × `PHASES`), размер — по масштабу экрана.
//! В самой игре (инвентарь, станции, чат) он тот же, но из крупных пикселей, как кнопки меню (`pixel_frame`).
//! В терминале смерти и создания мира курсор другой: крупные пиксели, цвет сообщений терминала с тёмно-зелёным контуром.
//!
//! На предупреждении об эпилепсии — те же крупные пиксели, но красные. Под пиксельной заставкой курсор
//! спрятан и появляется вместе с меню (`intro::covering`).
//!
//! Захват и видимость мыши остаются у `player::cursor_capture`, `menu::free_cursor` и остальных.
//!
//! Что нажимается: узлы с `Clickable` (его требуют компоненты кнопок) и с `Interaction`.

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::ui::RelativeCursorPosition;
use bevy::window::{CursorIcon, CursorOptions, CustomCursor, CustomCursorImage, PrimaryWindow};

/// Узел, который можно нажать: над ним курсор меняется.
#[derive(Component, Default, Clone, Copy)]
pub struct Clickable;

const HOVER_STEPS: usize = 10;
const PRESS_STEPS: usize = 3;
/// Кадров в круге градиента и сколько длится круг, с.
const PHASES: usize = 24;
const FRAMES: usize = HOVER_STEPS * PRESS_STEPS * PHASES;
const FLOW_SECS: f32 = 3.2;
/// Полный переход, с.
const HOVER_SECS: f32 = 0.8;
const PRESS_SECS: f32 = 0.07;

/// Стрелка в своих единицах (высота около 23), кончик в нуле.
const ARROW: [Vec2; 7] = [
    Vec2::new(0.0, 0.0),
    Vec2::new(0.0, 18.5),
    Vec2::new(4.6, 14.6),
    Vec2::new(7.9, 21.8),
    Vec2::new(11.3, 20.3),
    Vec2::new(8.1, 13.2),
    Vec2::new(14.0, 12.8),
];
/// Толщина контура наружу и скругление углов.
const EDGE: f32 = 1.5;
/// Поле вокруг стрелки и сторона картинки, те же единицы.
const PAD: f32 = 3.0;
const SIDE: f32 = 28.0;

/// Расстояние до края стрелки: внутри меньше нуля.
fn distance(p: Vec2) -> f32 {
    let (mut d, mut inside) = (f32::MAX, false);
    for i in 0..ARROW.len() {
        let (a, b) = (ARROW[i], ARROW[(i + 1) % ARROW.len()]);
        let (e, w) = (b - a, p - a);
        d = d.min((w - e * (w.dot(e) / e.length_squared()).clamp(0.0, 1.0)).length());
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / e.y * e.x {
            inside = !inside;
        }
    }
    if inside { -d } else { d }
}

/// Форма курсора в точках экрана: доля тела и доля вместе с контуром. Одна на все кадры.
fn shape(side: u32) -> Vec<[f32; 2]> {
    let unit = SIDE / side as f32;
    let cover = |d: f32| (0.5 - d / unit).clamp(0.0, 1.0);
    (0..side * side)
        .map(|i| {
            let d = distance((Vec2::new((i % side) as f32, (i / side) as f32) + 0.5) * unit - PAD);
            [cover(d + 0.4), cover(d - EDGE)]
        })
        .collect()
}

/// Курсор терминала: `O` — контур, `#` — заливка. Кончик в левом верхнем углу.
const TERM: [&str; 11] = [
    "O.......",
    "OO......",
    "O#O.....",
    "O##O....",
    "O###O...",
    "O####O..",
    "O#####O.",
    "O###OOOO",
    "O#O##O..",
    "OO.O##O.",
    "O...OO..",
];

/// Картинка курсора крупными пикселями: клетка — `cell` точек экрана, контур и заливка.
fn term_frame(cell: u32, rim: [u8; 4], fill: [u8; 4]) -> Image {
    let side = cell * TERM.len() as u32;
    let data = (0..side * side)
        .flat_map(|i| match TERM[(i / side / cell) as usize].as_bytes().get((i % side / cell) as usize) {
            Some(b'O') => rim,
            Some(b'#') => fill,
            _ => [0; 4],
        })
        .collect();
    Image::new(Extent3d { width: side, height: side, depth_or_array_layers: 1 }, TextureDimension::D2, data, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::MAIN_WORLD)
}

/// Сторона клетки курсора терминала, точек экрана.
fn term_cell(sf: f32) -> u32 {
    ((sf * 3.5).round() as u32).clamp(3, 8)
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    crate::sky::mix3(a, b, t)
}

/// Картинка курсора (sRGB): `h` — наведение, `p` — нажатие, `flow` — где градиент, всё 0..1.
fn frame(shape: &[[f32; 2]], side: u32, h: f32, p: f32, flow: f32) -> Image {
    let edge = mix(mix([0.05, 0.16, 0.62], [0.30, 0.07, 0.42], h), [0.02, 0.04, 0.16], 0.4 * p);
    let mut data = Vec::with_capacity(shape.len() * 4);
    for (i, [body, all]) in shape.iter().enumerate() {
        let i = i as u32;
        let at = ((i % side) as f32 * 0.6 + (i / side) as f32) / side as f32;
        let t = 0.5 + 0.5 * ((at * 0.85 - flow) * std::f32::consts::TAU).sin();
        let cold = mix([0.10, 0.36, 0.98], [0.42, 0.92, 1.0], t);
        let warm = mix([0.60, 0.20, 0.86], [1.0, 0.60, 0.14], t);
        let inner = mix(mix(cold, warm, h), [0.08, 0.06, 0.24], 0.3 * p);
        let c = mix(edge, inner, *body);
        data.extend([c[0], c[1], c[2], *all].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8));
    }
    Image::new(Extent3d { width: side, height: side, depth_or_array_layers: 1 }, TextureDimension::D2, data, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::MAIN_WORLD)
}

/// Сторона картинки игрового курсора: в полтора раза больше, чем в меню (просьба 2026-12-16).
fn pixel_side(side: u32) -> u32 {
    side * 3 / 2
}

/// Сторона клетки пиксельного курсора, точек экрана.
fn pixel_cell(sf: f32) -> u32 {
    ((sf * 3.0).round() as u32).max(3)
}

/// Тот же курсор клетками `cell`: контур в одну клетку, цвет ступенями с шахматкой Байера, как в
/// `ui_button.wesl`. Сетка стоит от кончика, поэтому он ровно в точке клика.
fn pixel_frame(side: u32, cell: u32, h: f32, p: f32, flow: f32) -> Image {
    const BAYER: [f32; 16] = [0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0];
    let unit = SIDE / side as f32;
    let spot = (PAD / unit).round() as i32;
    let step = cell as f32 * unit;
    let edge = mix(mix([0.05, 0.16, 0.62], [0.30, 0.07, 0.42], h), [0.02, 0.04, 0.16], 0.4 * p);
    let solid = |c: IVec2| distance((c.as_vec2() + 0.5) * step) < step * 0.15;
    let mut data = Vec::with_capacity((side * side * 4) as usize);
    for i in 0..side * side {
        let at = IVec2::new((i % side) as i32 - spot, (i / side) as i32 - spot);
        let c = IVec2::new(at.x.div_euclid(cell as i32), at.y.div_euclid(cell as i32));
        if !solid(c) {
            data.extend([0; 4]);
            continue;
        }
        let rim = [IVec2::X, IVec2::Y, IVec2::NEG_X, IVec2::NEG_Y].into_iter().any(|d| !solid(c + d));
        let color = if rim {
            edge
        } else {
            let q = (c.as_vec2() + 0.5) * step / SIDE;
            let t = 0.5 + 0.5 * (((q.x * 0.6 + q.y) * 0.85 - flow) * std::f32::consts::TAU).sin();
            let t = ((t * 5.0 + (BAYER[((c.y & 3) * 4 + (c.x & 3)) as usize] + 0.5) / 16.0).floor() / 5.0).min(1.0);
            let cold = mix([0.10, 0.36, 0.98], [0.42, 0.92, 1.0], t);
            let warm = mix([0.60, 0.20, 0.86], [1.0, 0.60, 0.14], t);
            mix(mix(cold, warm, h), [0.08, 0.06, 0.24], 0.3 * p)
        };
        data.extend(color.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8));
        data.push(255);
    }
    Image::new(Extent3d { width: side, height: side, depth_or_array_layers: 1 }, TextureDimension::D2, data, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::MAIN_WORLD)
}

/// Сторона картинки, точек экрана, при масштабе Windows `sf`.
fn side_px(sf: f32) -> u32 {
    ((SIDE * sf * 1.25) as u32).clamp(32, 96)
}

/// Контур и заливка курсоров крупными пикселями: терминал, он же над буквой, предупреждение, он же над кнопкой.
fn special() -> [([u8; 4], [u8; 4]); 4] {
    let green = [6, 64, 22, 255];
    let red = [74, 0, 0, 255];
    [
        (green, crate::death_system::GREEN.to_srgba().to_u8_array()),
        (green, crate::death_system::BRIGHT.to_srgba().to_u8_array()),
        (red, crate::warning::RED.to_srgba().to_u8_array()),
        (red, [255, 96, 80, 255]),
    ]
}

/// Нарисованные кадры и где сейчас анимация.
#[derive(Default)]
struct Art {
    side: u32,
    frames: Vec<CursorIcon>,
    hover: f32,
    press: f32,
    flow: f32,
    shown: Option<usize>,
}

fn toward(v: f32, on: bool, step: f32) -> f32 {
    if on { (v + step).min(1.0) } else { (v - step).max(0.0) }
}

fn index(h: f32, p: f32, flow: f32) -> usize {
    let (h, p) = ((h * (HOVER_STEPS - 1) as f32).round() as usize, (p * (PRESS_STEPS - 1) as f32).round() as usize);
    (h * PRESS_STEPS + p) * PHASES + (flow * PHASES as f32) as usize % PHASES
}

/// Состояние кадра `i`: наведение, нажатие, фаза.
fn state(i: usize) -> (f32, f32, f32) {
    let (hp, f) = (i / PHASES, i % PHASES);
    ((hp / PRESS_STEPS) as f32 / (HOVER_STEPS - 1) as f32, (hp % PRESS_STEPS) as f32 / (PRESS_STEPS - 1) as f32, f as f32 / PHASES as f32)
}

// `Interaction` устарел в Bevy, но на нём сделаны титры.
#[allow(clippy::type_complexity, clippy::too_many_arguments, deprecated)]
fn animate(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mouse: Res<ButtonInput<MouseButton>>,
    window: Query<(Entity, &Window, &CursorOptions), With<PrimaryWindow>>,
    nodes: Query<(&RelativeCursorPosition, &InheritedVisibility), With<Clickable>>,
    plain: Query<(&Interaction, &InheritedVisibility)>,
    (death, screen, warning): (Res<crate::death_system::DeathState>, Res<crate::menu::Screen>, Option<Res<crate::warning::Pending>>),
    mut images: ResMut<Assets<Image>>,
    mut art: Local<Art>,
) {
    let Ok((e, w, options)) = window.single() else {
        return;
    };
    // Мышь спрятана (идёт игра) или это снимок без курсора — делать нечего.
    if !options.visible || crate::shot::offscreen() {
        return;
    }
    let side = side_px(w.scale_factor());
    if art.side != side {
        let big = pixel_side(side);
        let shape = shape(side);
        // Сначала гладкие кадры меню, за ними такие же пиксельные для игры.
        let cell = pixel_cell(w.scale_factor());
        art.frames = (0..FRAMES * 2)
            .map(|i| {
                let (h, p, flow) = state(i % FRAMES);
                let handle = images.add(if i < FRAMES { frame(&shape, side, h, p, flow) } else { pixel_frame(big, cell, h, p, flow) });
                let spot = (PAD / SIDE * if i < FRAMES { side } else { big } as f32).round() as u16;
                CursorIcon::Custom(CustomCursor::Image(CustomCursorImage { handle, hotspot: (spot, spot), ..default() }))
            })
            .collect();
        // Кадры терминала (цвет его сообщений, над буквой — яркий) и предупреждения — в конце, после обычных.
        for (rim, fill) in special() {
            let handle = images.add(term_frame(term_cell(w.scale_factor()), rim, fill));
            art.frames.push(CursorIcon::Custom(CustomCursor::Image(CustomCursorImage { handle, hotspot: (0, 0), ..default() })));
        }
        art.side = side;
        art.shown = None;
    }
    let over = nodes.iter().any(|(at, vis)| vis.get() && at.cursor_over) || plain.iter().any(|(i, vis)| vis.get() && *i != Interaction::None);
    let dt = time.delta_secs();
    art.hover = toward(art.hover, over, dt / HOVER_SECS);
    art.press = toward(art.press, mouse.pressed(MouseButton::Left), dt / PRESS_SECS);
    art.flow = (art.flow + dt / FLOW_SECS).fract();
    let i = if warning.is_some() {
        FRAMES * 2 + 2 + usize::from(over)
    } else if death.hide_hud() {
        FRAMES * 2 + usize::from(over)
    } else {
        index(art.hover, art.press, art.flow) + if *screen == crate::menu::Screen::Playing { FRAMES } else { 0 }
    };
    if art.shown != Some(i) {
        art.shown = Some(i);
        commands.entity(e).insert(art.frames[i].clone());
    }
}

pub struct CursorPlugin;

impl Plugin for CursorPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, animate);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_tip_is_the_hotspot_and_nothing_is_cut() {
        for sf in [1.0, 1.25, 1.5, 2.0] {
            let side = side_px(sf);
            let m = shape(side);
            let at = |x: u32, y: u32| m[(y * side + x) as usize][1];
            let spot = (PAD / SIDE * side as f32).round() as u32;
            assert!(at(spot, spot) > 0.9, "кончик стрелки — в точке клика");
            for i in 0..side {
                assert_eq!([at(i, 0), at(0, i), at(i, side - 1), at(side - 1, i)], [0.0; 4]);
            }
        }
    }

    #[test]
    fn terminal_cursor_is_square_pixels() {
        for (y, row) in TERM.iter().enumerate() {
            assert_eq!(row.len(), TERM[0].len(), "строка {y}");
        }
        for sf in [1.0, 1.25, 1.5, 2.0] {
            let img = term_frame(term_cell(sf), special()[0].0, special()[0].1);
            assert!(img.width() <= 96);
            assert_eq!(img.data.unwrap()[3], 255, "кончик закрашен");
        }
    }

    #[test]
    fn pixel_cursor_tip_is_the_hotspot() {
        for sf in [1.0, 1.25, 1.5, 2.0] {
            let side = side_px(sf);
            let img = pixel_frame(side, pixel_cell(sf), 0.0, 0.0, 0.0).data.unwrap();
            let a = |x: u32, y: u32| img[((y * side + x) * 4 + 3) as usize];
            let spot = (PAD / SIDE * side as f32).round() as u32;
            assert_eq!(a(spot, spot), 255, "кончик закрашен при {sf}");
            assert!((0..side).all(|i| a(i, side - 1) == 0 && a(side - 1, i) == 0), "не обрезан при {sf}");
        }
    }

    /// `shots/cursor_red_*.png`: предупреждение, обычный и над кнопкой.
    #[test]
    #[ignore]
    fn red_cursor_sheet() {
        for (k, (rim, fill)) in special().into_iter().enumerate().skip(2) {
            term_frame(term_cell(1.0), rim, fill).try_into_dynamic().unwrap().save(format!("shots/cursor_red_{}.png", k - 2)).unwrap();
        }
    }

    /// `shots/cursor_pixel.png`: обычный и над кнопкой, крупно.
    #[test]
    #[ignore]
    fn pixel_cursor_sheet() {
        for (k, h) in [0.0, 1.0].into_iter().enumerate() {
            let img = pixel_frame(side_px(1.0), pixel_cell(1.0), h, 0.0, 0.2);
            img.try_into_dynamic().unwrap().save(format!("shots/cursor_pixel_{k}.png")).unwrap();
        }
    }

    #[test]
    fn states_round_trip() {
        for i in 0..HOVER_STEPS * PRESS_STEPS * PHASES {
            let (h, p, f) = state(i);
            assert_eq!(index(h, p, f + 1e-4), i);
        }
    }

    /// Кадры курсора крупно: `shots/cursor_sheet.png`.
    #[test]
    #[ignore]
    fn cursor_sheet() {
        let side = 160;
        let m = shape(side);
        let states = [(0.0, 0.0, 0.0), (0.0, 0.0, 0.5), (0.5, 0.0, 0.0), (1.0, 0.0, 0.0), (1.0, 0.0, 0.5), (1.0, 1.0, 0.0)];
        let w = side * (states.len() + 1) as u32;
        let mut out = vec![255u8; (w * side * 4) as usize];
        for (n, (h, p, f)) in states.into_iter().enumerate() {
            let img = frame(&m, side, h, p, f).data.unwrap();
            for (i, c) in img.chunks(4).enumerate() {
                let (x, y) = (i as u32 % side + n as u32 * side, i as u32 / side);
                let a = c[3] as f32 / 255.0;
                for j in 0..3 {
                    out[((y * w + x) * 4) as usize + j] = (c[j] as f32 * a + [56.0, 107.0, 153.0][j] * (1.0 - a)) as u8;
                }
            }
        }
        // Последним — курсор терминала.
        let term = term_frame(12, special()[0].0, special()[0].1).data.unwrap();
        for (i, c) in term.chunks(4).enumerate().filter(|(_, c)| c[3] > 0) {
            let (x, y) = (i as u32 % 132 + states.len() as u32 * side + 14, i as u32 / 132 + 14);
            out[((y * w + x) * 4) as usize..][..4].copy_from_slice(c);
        }
        let img = Image::new(Extent3d { width: w, height: side, depth_or_array_layers: 1 }, TextureDimension::D2, out, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::default());
        img.try_into_dynamic().unwrap().save("shots/cursor_sheet.png").unwrap();
    }
}
