//! Пиксельные иконки предметов 24x24 под референс (docs/ART.md), нарисованные кодом: предметы
//! по диагонали, у каждого материала четыре оттенка, свет слева сверху, тонкий тёмный контур,
//! цвета приглушены. У металла и самоцветов есть кадры блика (`glint_frames`).

mod element_art;
pub mod tool_art;

use super::items::Item;
use crate::fishing::species::{Body as FishBody, Species};
use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

/// Стиль иконок: 1 — как у референса (docs/ART.md): четыре оттенка, тонкий тёмный контур,
/// приглушённые «настоящие» цвета. Остальные (2 — мультяшный, 3 — мягкий) оставлены в коде.
const STYLE: u8 = 1;

fn style() -> u8 {
    STYLE
}

/// Насколько приглушать цвета к серому (референс: металл серый, дерево коричневое, без кислотности).
const MUTE: f32 = 0.28;

/// Сторона иконки в пикселях: 24, в клетке ровно x2. Рисуется в координатах 0..32.
const N: i32 = 24;
const S: f32 = 32.0 / N as f32;
type Rgb = [f32; 3];
/// Оттенки материала: блик, свет, основной, тень.
type Ramp = [Rgb; 4];

/// Оттенки по одному цвету (цветы и краски): блик, свет, основной, тень.
fn bloom_ramp(c: Rgb) -> Ramp {
    let k = |c: Rgb, f: f32| [c[0] * f, c[1] * f, c[2] * f];
    let lift = |c: Rgb, t: f32| [c[0] + (1.0 - c[0]) * t, c[1] + (1.0 - c[1]) * t, c[2] + (1.0 - c[2]) * t];
    [lift(c, 0.5), lift(c, 0.15), k(c, 0.85), k(c, 0.55)]
}

/// Золотистое дерево, как у инструментов в руке (референс с топором, 2026-11-19).
const WOOD: Ramp = [
    [1.00, 0.82, 0.46],
    [0.98, 0.70, 0.30],
    [0.82, 0.52, 0.18],
    [0.56, 0.32, 0.10],
];
const STEEL: Ramp = [
    [0.90, 0.91, 0.92],
    [0.70, 0.72, 0.74],
    [0.52, 0.54, 0.57],
    [0.34, 0.35, 0.38],
];
/// Обмотка и кольца у инструментов: тёмное железо (у референса без золота).
const GOLD: Ramp = [
    [0.62, 0.60, 0.58],
    [0.46, 0.44, 0.42],
    [0.34, 0.32, 0.31],
    [0.22, 0.21, 0.20],
];
const LEATHER: Ramp = [
    [0.90, 0.40, 0.28],
    [0.72, 0.24, 0.16],
    [0.54, 0.15, 0.10],
    [0.36, 0.08, 0.06],
];
const GEM: Ramp = [
    [0.85, 1.0, 1.0],
    [0.40, 0.96, 1.0],
    [0.16, 0.72, 0.90],
    [0.08, 0.45, 0.65],
];
const STRAW: Ramp = [
    [0.99, 0.86, 0.58],
    [0.92, 0.72, 0.42],
    [0.76, 0.55, 0.29],
    [0.56, 0.38, 0.18],
];
const CORK: Ramp = [
    [0.98, 0.84, 0.62],
    [0.90, 0.72, 0.50],
    [0.76, 0.58, 0.38],
    [0.56, 0.40, 0.25],
];
const BARK: Ramp = [
    [0.66, 0.46, 0.28],
    [0.54, 0.36, 0.20],
    [0.42, 0.27, 0.15],
    [0.30, 0.18, 0.10],
];
const STONE: Ramp = [
    [0.88, 0.89, 0.93],
    [0.70, 0.72, 0.78],
    [0.56, 0.58, 0.65],
    [0.40, 0.41, 0.48],
];
const GRASS: Ramp = [
    [0.78, 0.98, 0.50],
    [0.50, 0.84, 0.32],
    [0.32, 0.64, 0.22],
    [0.20, 0.44, 0.15],
];
const GOLD_BAR: Ramp = [
    [1.0, 0.97, 0.70],
    [1.0, 0.85, 0.30],
    [0.88, 0.64, 0.12],
    [0.60, 0.40, 0.06],
];
const LIME: Ramp = [
    [0.92, 1.0, 0.55],
    [0.70, 0.96, 0.30],
    [0.46, 0.80, 0.18],
    [0.28, 0.58, 0.12],
];
const RED: Ramp = [
    [1.0, 0.60, 0.55],
    [0.95, 0.28, 0.24],
    [0.72, 0.14, 0.14],
    [0.48, 0.08, 0.08],
];
const DIRT: Ramp = [
    [0.72, 0.52, 0.34],
    [0.58, 0.40, 0.25],
    [0.45, 0.30, 0.18],
    [0.31, 0.20, 0.12],
];
/// Раковина улитки: кремовый, карамель, коричневые швы.
const SHELL: Ramp = [
    [1.0, 0.93, 0.80],
    [0.94, 0.76, 0.52],
    [0.76, 0.50, 0.28],
    [0.42, 0.24, 0.12],
];
const SAND: Ramp = [
    [1.0, 0.96, 0.78],
    [0.98, 0.87, 0.60],
    [0.88, 0.74, 0.46],
    [0.70, 0.56, 0.32],
];
const COAL: Ramp = [
    [0.42, 0.40, 0.40],
    [0.24, 0.23, 0.23],
    [0.15, 0.14, 0.14],
    [0.08, 0.08, 0.08],
];
const FIRE: Ramp = [
    [1.0, 0.96, 0.60],
    [1.0, 0.76, 0.24],
    [0.96, 0.46, 0.12],
    [0.70, 0.22, 0.06],
];
const LINE: Ramp = [
    [1.0, 1.0, 1.0],
    [0.95, 0.97, 1.0],
    [0.85, 0.88, 0.94],
    [0.70, 0.74, 0.82],
];

#[derive(Clone, Copy)]
struct Px {
    ramp: Ramp,
    /// Сдвиг оттенка: −1 светлее, +1 темнее (полосы, узоры).
    bias: i32,
}

impl Px {
    /// Блестит ли материал (металл, самоцвет): по нему бежит блик и вспыхивают искры.
    fn shiny(&self) -> bool {
        self.ramp == STEEL || self.ramp == GEM
    }
}

/// Кадров в анимации блика (потом иконка стоит обычной).
pub const GLINT_FRAMES: usize = 10;

fn v(x: f32, y: f32) -> Vec2 {
    Vec2::new(x, y)
}

/// Вдоль рукояти (снизу слева вверх вправо) и поперёк неё (вверх влево).
const ALONG: Vec2 = Vec2::new(
    std::f32::consts::FRAC_1_SQRT_2,
    -std::f32::consts::FRAC_1_SQRT_2,
);
const ACROSS: Vec2 = Vec2::new(
    -std::f32::consts::FRAC_1_SQRT_2,
    -std::f32::consts::FRAC_1_SQRT_2,
);

fn hash(x: i32, y: i32) -> u32 {
    let h = (x as u32).wrapping_mul(0x9e37_79b1) ^ (y as u32).wrapping_mul(0x85eb_ca77);
    (h ^ (h >> 15)).wrapping_mul(0x2c1b_3c6d) >> 16
}

struct Canvas {
    px: [[Option<Px>; N as usize]; N as usize],
}

impl Canvas {
    fn new() -> Self {
        Self {
            px: [[None; N as usize]; N as usize],
        }
    }

    fn put(&mut self, x: i32, y: i32, ramp: &Ramp, bias: i32) {
        // Край оставляем под контур.
        if (1..N - 1).contains(&x) && (1..N - 1).contains(&y) {
            self.px[y as usize][x as usize] = Some(Px { ramp: *ramp, bias });
        }
    }

    /// Закрасить пиксели, центры которых подходят под условие; `bias` по точке.
    fn fill(&mut self, ramp: &Ramp, mut f: impl FnMut(Vec2) -> Option<i32>) {
        for y in 0..N {
            for x in 0..N {
                if let Some(b) = f(v((x as f32 + 0.5) * S, (y as f32 + 0.5) * S)) {
                    self.put(x, y, ramp, b);
                }
            }
        }
    }

    /// Толстая линия от `a` до `b`, толщина меняется от `wa` до `wb`; `bias` по доле пути и сдвигу поперёк.
    fn stroke(
        &mut self,
        a: Vec2,
        b: Vec2,
        wa: f32,
        wb: f32,
        ramp: &Ramp,
        bias: impl Fn(f32, f32) -> i32,
    ) {
        let ab = b - a;
        let len2 = ab.length_squared().max(1e-4);
        let side = ab.perp().normalize_or_zero();
        self.fill(ramp, |p| {
            let t = ((p - a).dot(ab) / len2).clamp(0.0, 1.0);
            // Тоньше пикселя линия рвётся.
            let w = (wa + (wb - wa) * t).max(S * 1.05);
            let d = p - (a + ab * t);
            (d.length() <= w / 2.0).then(|| bias(t, d.dot(side)))
        });
    }

    fn disc(&mut self, c: Vec2, r: f32, ramp: &Ramp) {
        let r = r.max(S * 0.75);
        self.fill(ramp, |p| (p.distance(c) <= r).then_some(0));
    }

    /// Выпуклый или невыпуклый многоугольник (правило чёт-нечет).
    fn poly(&mut self, pts: &[Vec2], ramp: &Ramp, bias: impl Fn(Vec2) -> i32) {
        self.fill(ramp, |p| {
            let mut inside = false;
            for i in 0..pts.len() {
                let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
                if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x)
                {
                    inside = !inside;
                }
            }
            inside.then(|| bias(p))
        });
    }

    fn get(&self, x: i32, y: i32) -> Option<Px> {
        if (0..N).contains(&x) && (0..N).contains(&y) {
            self.px[y as usize][x as usize]
        } else {
            None
        }
    }

    /// Свет, тень и контур, приглушённые к серому.
    fn pixels(&self) -> Vec<u8> {
        let mut data = match style() {
            1 => self.shade_classic(),
            3 => self.shade_soft(),
            _ => self.shade_cartoon(),
        };
        for p in data.chunks_mut(4) {
            let l = 0.3 * p[0] as f32 + 0.59 * p[1] as f32 + 0.11 * p[2] as f32;
            for c in &mut p[..3] {
                *c = (*c as f32 + (l - *c as f32) * MUTE) as u8;
            }
        }
        data
    }

    /// Кадр блика `k` из `GLINT_FRAMES`: светлая полоса бежит по металлу из левого нижнего угла
    /// в правый верхний, в середине на металле вспыхивают и гаснут искорки-крестики.
    fn glint(&self, base: &[u8], k: usize, seed: u32) -> Vec<u8> {
        let mut data = base.to_vec();
        let t = k as f32 / (GLINT_FRAMES - 1) as f32;
        let span = 2.0 * N as f32;
        let pos = -4.0 + t * (span + 8.0);
        let shiny: Vec<(i32, i32)> = (0..N)
            .flat_map(|y| (0..N).map(move |x| (x, y)))
            .filter(|&(x, y)| self.get(x, y).is_some_and(|p| p.shiny()))
            .collect();
        let lift = |data: &mut Vec<u8>, x: i32, y: i32, k: f32| {
            if !(0..N).contains(&x) || !(0..N).contains(&y) {
                return;
            }
            let i = ((y * N + x) * 4) as usize;
            for c in &mut data[i..i + 3] {
                *c = (*c as f32 + (255.0 - *c as f32) * k) as u8;
            }
            data[i + 3] = data[i + 3].max((255.0 * k) as u8);
        };
        // Полоса: x + (N - y) — расстояние от левого нижнего угла.
        for &(x, y) in &shiny {
            let d = (x + (N - 1 - y)) as f32 - pos;
            if d.abs() < 2.5 {
                lift(&mut data, x, y, if d.abs() < 1.0 { 0.75 } else { 0.4 });
            }
        }
        // Искорки: 1–2 точки на металле, растут к середине анимации и гаснут.
        if !shiny.is_empty() {
            let size = (1.0 - (t * 2.0 - 1.0).abs()) * 2.4;
            let n = if shiny.len() > 40 { 2 } else { 1 };
            for s in 0..n {
                let (x, y) = shiny[(hash(seed as i32, s) as usize) % shiny.len()];
                if size > 0.3 {
                    lift(&mut data, x, y, 1.0);
                }
                for r in 1..=(size as i32) {
                    let k = if r == 1 { 0.9 } else { 0.55 };
                    for (dx, dy) in [(r, 0), (-r, 0), (0, r), (0, -r)] {
                        lift(&mut data, x + dx, y + dy, k);
                    }
                }
            }
        }
        data
    }

    fn any_shiny(&self) -> bool {
        self.px.iter().flatten().flatten().any(|p| p.shiny())
    }

    fn finish(self) -> Image {
        to_image(self.pixels())
    }
}

fn to_image(data: Vec<u8>) -> Image {
    {
        let mut image = Image::new(
            Extent3d {
                width: N as u32,
                height: N as u32,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            data,
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::default(),
        );
        image.sampler = ImageSampler::nearest();
        image
    }
}

impl Canvas {
    /// Мультяшный: плоский основной цвет, блик полосой сверху слева, тень снизу справа,
    /// почти чёрный контур и полупрозрачная тень предмета, сдвинутая вниз вправо.
    fn shade_cartoon(&self) -> Vec<u8> {
        let mut data = vec![0u8; (N * N * 4) as usize];
        let empty = |x: i32, y: i32| self.get(x, y).is_none();
        let set = |data: &mut Vec<u8>, x: i32, y: i32, c: Rgb, a: u8| {
            let i = ((y * N + x) * 4) as usize;
            for k in 0..3 {
                data[i + k] = (c[k].clamp(0.0, 1.0) * 255.0) as u8;
            }
            data[i + 3] = a;
        };
        for y in 0..N {
            for x in 0..N {
                match self.get(x, y) {
                    Some(p) => {
                        let tone = if empty(x, y - 1) || empty(x - 1, y) {
                            0
                        } else if empty(x, y + 1) || empty(x + 1, y) || empty(x + 1, y + 1) {
                            2
                        } else {
                            1
                        };
                        let c = p.ramp[(tone + p.bias.clamp(-1, 1)).clamp(0, 3) as usize];
                        set(&mut data, x, y, c, 255);
                    }
                    None => {
                        let edge = [(0, 1), (0, -1), (1, 0), (-1, 0)]
                            .iter()
                            .any(|(dx, dy)| self.get(x + dx, y + dy).is_some());
                        if edge {
                            set(&mut data, x, y, [0.07, 0.06, 0.10], 255);
                        } else if self.get(x - 2, y - 2).is_some() || self.get(x - 1, y - 2).is_some() {
                            set(&mut data, x, y, [0.0, 0.02, 0.08], 90);
                        }
                    }
                }
            }
        }
        data
    }

    /// Мягкий: плавный градиент сверху вниз по всей иконке, узоры чуть темнее,
    /// светлая полупрозрачная кромка вместо тёмного контура.
    fn shade_soft(&self) -> Vec<u8> {
        let mut data = vec![0u8; (N * N * 4) as usize];
        let mix = |a: Rgb, b: Rgb, t: f32| -> Rgb {
            [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
        };
        for y in 0..N {
            for x in 0..N {
                let i = ((y * N + x) * 4) as usize;
                let (c, a) = match self.get(x, y) {
                    Some(p) => {
                        let t = ((y as f32 - x as f32 * 0.35) / N as f32 + 0.15).clamp(0.0, 1.0);
                        let base = if t < 0.5 {
                            mix(p.ramp[0], p.ramp[1], t * 2.0)
                        } else {
                            mix(p.ramp[1], p.ramp[2], (t - 0.5) * 2.0)
                        };
                        let k = 1.0 - 0.1 * p.bias as f32;
                        ([base[0] * k, base[1] * k, base[2] * k], 255)
                    }
                    None => {
                        let near = [(0, 1), (0, -1), (1, 0), (-1, 0)]
                            .iter()
                            .find_map(|(dx, dy)| self.get(x + dx, y + dy));
                        match near {
                            Some(p) => (mix(p.ramp[0], [1.0, 1.0, 1.0], 0.6), 150),
                            None => continue,
                        }
                    }
                };
                for k in 0..3 {
                    data[i + k] = (c[k].clamp(0.0, 1.0) * 255.0) as u8;
                }
                data[i + 3] = a;
            }
        }
        data
    }

    /// Террария: четыре оттенка (блик, свет, основной, тень) и тёмный цветной контур.
    fn shade_classic(&self) -> Vec<u8> {
        let mut data = vec![0u8; (N * N * 4) as usize];
        let empty = |x: i32, y: i32| self.get(x, y).is_none();
        for y in 0..N {
            for x in 0..N {
                let c = match self.get(x, y) {
                    Some(p) => {
                        let (up, left, down, right) = (
                            empty(x, y - 1),
                            empty(x - 1, y),
                            empty(x, y + 1),
                            empty(x + 1, y),
                        );
                        let tone = if up && left {
                            0
                        } else if up || left {
                            1
                        } else if down || right {
                            3
                        } else {
                            2
                        };
                        Some(p.ramp[(tone + p.bias).clamp(0, 3) as usize])
                    }
                    None => {
                        // Контур — очень тёмный оттенок соседа.
                        [(0, 1), (0, -1), (1, 0), (-1, 0)]
                            .iter()
                            .find_map(|(dx, dy)| self.get(x + dx, y + dy))
                            .map(|p| p.ramp[3].map(|c| c * 0.38 + 0.03))
                    }
                };
                if let Some(c) = c {
                    let i = ((y * N + x) * 4) as usize;
                    for k in 0..3 {
                        data[i + k] = (c[k] * 255.0) as u8;
                    }
                    data[i + 3] = 255;
                }
            }
        }
        data
    }
}

/// Четыре оттенка из одного цвета: блик, свет, основной, тень.
fn ramp_of(c: Rgb) -> Ramp {
    let l = |k: f32| c.map(|v| v + (1.0 - v) * k);
    let d = |k: f32| c.map(|v| v * k);
    [l(0.45), c, d(0.75), d(0.5)]
}

/// Рыба боком, носом вправо: тело, хвост, плавники, полосы, глаз.
fn fish_icon(c: &mut Canvas, s: Species) {
    let info = s.info();
    let [back, belly, fin, mark] = info.colors.map(|c| ramp_of(crate::fishing::species::vivid(c)));
    let (cx, cy) = (17.0, 16.0);
    let (rx, ry) = match info.body {
        FishBody::Slim => (11.0, 5.5),
        FishBody::Tall => (9.0, 8.5),
        FishBody::Round => (8.5, 8.5),
        FishBody::Sword => (9.5, 5.0),
        FishBody::Flat => (8.0, 11.0),
        FishBody::Eel => (13.0, 3.2),
        _ => (8.5, 8.5),
    };
    let tail_x = cx - rx + 1.0;
    // Хвост.
    if info.body == FishBody::Flat {
        c.stroke(v(cx - 4.0, cy), v(2.5, cy + 3.0), 1.6, 1.0, &fin, |_, _| 0);
    } else {
        let spread = if info.body == FishBody::Eel { 3.0 } else { ry * 0.9 + 1.5 };
        c.poly(
            &[
                v(tail_x + 2.0, cy),
                v(tail_x - 6.5, cy - spread),
                v(tail_x - 4.0, cy),
                v(tail_x - 6.5, cy + spread),
            ],
            &fin,
            |p| if ((p.y as i32) % 3) == 0 { 1 } else { 0 },
        );
        // Спинной и брюшной плавники.
        c.poly(
            &[v(cx - rx * 0.4, cy - ry + 1.0), v(cx - rx * 0.1, cy - ry - 4.0), v(cx + rx * 0.35, cy - ry + 1.0)],
            &fin,
            |_| 0,
        );
        c.poly(
            &[v(cx - rx * 0.1, cy + ry - 1.0), v(cx, cy + ry + 3.0), v(cx + rx * 0.3, cy + ry - 1.0)],
            &fin,
            |_| 1,
        );
    }
    // Тело: спина сверху, брюхо снизу, полосы или крапинки.
    let inside = |p: Vec2| {
        let d = (p - v(cx, cy)) / v(rx, ry);
        if info.body == FishBody::Flat {
            d.x.abs() + d.y.abs() <= 1.0
        } else {
            d.length_squared() <= 1.0
        }
    };
    c.fill(&back, |p| (inside(p) && p.y < cy + ry * 0.15).then_some(0));
    c.fill(&belly, |p| (inside(p) && p.y >= cy + ry * 0.15).then_some(0));
    if info.stripes {
        c.fill(&mark, |p| {
            (inside(p) && ((p.x - cx + 40.0) as i32 / 3) % 2 == 0 && p.x < cx + rx * 0.6).then_some(0)
        });
    } else {
        c.fill(&mark, |p| {
            (inside(p) && p.y < cy && hash(p.x as i32, p.y as i32).is_multiple_of(9)).then_some(0)
        });
    }
    // Нос-меч и глаз.
    if info.body == FishBody::Sword {
        c.stroke(v(cx + rx - 1.0, cy - 1.0), v(30.5, cy - 3.0), 1.4, 1.0, &mark, |_, _| -1);
    }
    let eye = v(cx + rx * 0.55, cy - ry * 0.25);
    c.disc(eye, 1.4, &[[0.95, 0.95, 1.0]; 4]);
    c.put(eye.x as i32, eye.y as i32, &[[0.04, 0.04, 0.08]; 4], 0);
}

/// Рукоять по диагонали с полосами волокон.
fn handle(c: &mut Canvas, a: Vec2, b: Vec2, w: f32) {
    c.stroke(a, b, w, w, &WOOD, |t, _| {
        if ((t * 14.0) as i32) % 3 == 0 { -1 } else { 0 }
    });
}

pub fn icon(item: Item) -> Image {
    if let Item::Block(b) = item {
        return crate::building::blocks::icon(b);
    }
    draw(item).finish()
}

/// Кадры блика для блестящих предметов (металл, самоцвет); у остальных пусто.
pub fn glint_frames(item: Item) -> Vec<Image> {
    let c = draw(item);
    if !c.any_shiny() {
        return Vec::new();
    }
    let base = c.pixels();
    let seed = item.id().bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
    (0..GLINT_FRAMES)
        .map(|k| to_image(c.glint(&base, k, seed)))
        .collect()
}

fn draw(item: Item) -> Canvas {
    let mut c = Canvas::new();
    match item {
        Item::Pickaxe | Item::Hammer => {
            handle(&mut c, v(5.0, 27.0), v(21.0, 11.0), 3.2);
            c.disc(v(5.0, 27.0), 2.2, &GOLD);
            // Серп головы поперёк рукояти, концы загнуты к рукояти, кромка светлая.
            let center = v(21.5, 10.5);
            for i in 0..=40 {
                let t = i as f32 / 20.0 - 1.0;
                let p = center + (-ACROSS) * 12.0 * t + ALONG * 3.5 * (1.0 - t * t);
                let r = 2.6 * (1.0 - t.abs()) + 0.7;
                c.fill(&STEEL, |q| {
                    (q.distance(p) <= r).then_some(if t.abs() > 0.8 { -1 } else { 0 })
                });
            }
            c.disc(center + ALONG * 0.5, 2.6, &GOLD);
        }
        Item::Axe => {
            handle(&mut c, v(5.0, 28.0), v(22.0, 11.0), 3.2);
            c.disc(v(5.0, 28.0), 2.0, &GOLD);
            let top = v(19.5, 13.5);
            // Полотно влево вверх, расширяется к кромке.
            let blade = [
                top + ALONG * 2.5 + ACROSS * 1.0,
                top + ALONG * 6.5 + ACROSS * 9.5,
                top + ALONG * -4.0 + ACROSS * 9.5,
                top + ALONG * -1.5 + ACROSS * 1.0,
            ];
            c.poly(&blade, &STEEL, |p| {
                if (p - top).dot(ACROSS) > 8.0 { -2 } else { 0 }
            });
            // Обух.
            c.stroke(
                top + ALONG * 0.5,
                top - ACROSS * 4.0 + ALONG * 0.5,
                3.6,
                3.0,
                &STEEL,
                |_, _| 1,
            );
            c.disc(top + ALONG * 0.5, 2.0, &GOLD);
        }
        Item::Scythe => {
            handle(&mut c, v(6.0, 30.0), v(23.0, 6.0), 2.6);
            c.stroke(v(11.0, 21.0), v(15.0, 24.0), 2.2, 2.2, &WOOD, |_, _| 1);
            c.disc(v(23.0, 6.0), 2.0, &GOLD);
            // Длинное лезвие влево дугой, сужается к концу, нижняя кромка светлая.
            for i in 0..=40 {
                let t = i as f32 / 40.0;
                let p = v(
                    22.0 - 19.0 * t,
                    5.5 + 7.0 * t * t - 2.5 * (t * std::f32::consts::PI).sin(),
                );
                let r = 2.4 * (1.0 - t) + 0.6;
                c.fill(&STEEL, |q| {
                    (q.distance(p) <= r).then_some(if q.y > p.y + r * 0.4 { -2 } else { 0 })
                });
            }
        }
        Item::Shovel => {
            // Рукоять по диагонали, Т-ручка внизу, ковш вверх-вправо с тупым остриём.
            handle(&mut c, v(6.0, 27.0), v(18.0, 15.0), 2.8);
            c.stroke(v(3.0, 25.0), v(8.0, 30.0), 2.4, 2.4, &WOOD, |_, _| -1);
            let b = v(18.0, 15.0);
            let blade = [
                b + ACROSS * 4.5,
                b + ALONG * 8.0 + ACROSS * 4.5,
                b + ALONG * 12.5,
                b + ALONG * 8.0 - ACROSS * 4.5,
                b - ACROSS * 4.5,
            ];
            c.poly(&blade, &STEEL, |p| {
                if (p - b).dot(ALONG) > 9.5 { 1 } else if (p - b).dot(ACROSS).abs() > 3.4 { -1 } else { 0 }
            });
            c.disc(b, 2.2, &GOLD);
        }
        Item::Sword => {
            // Клинок: светлые кромки, тёмный дол, острый кончик.
            let (base, tip) = (v(11.0, 21.0), v(28.0, 4.0));
            let blade = [
                base + ACROSS * 2.3,
                tip - ALONG * 3.0 + ACROSS * 2.0,
                tip,
                tip - ALONG * 3.0 - ACROSS * 2.0,
                base - ACROSS * 2.3,
            ];
            c.poly(&blade, &STEEL, |p| {
                // Клинок светлее (минус — светлее): середина в блике, кромки светлой стали.
                let s = (p - base).dot(ACROSS).abs();
                if s < 1.2 { -1 } else { 0 }
            });
            // Гарда стальная, рукоять деревянная, как у остальных инструментов: тёмные
            // железо и кожа делали иконку меча заметно темнее соседей.
            c.stroke(v(6.0, 16.0), v(16.0, 26.0), 3.2, 3.2, &STEEL, |_, _| 0);
            c.disc(v(11.0, 21.0), 1.7, &GEM);
            c.stroke(v(9.5, 22.5), v(5.0, 27.0), 3.0, 3.0, &WOOD, |t, _| {
                if ((t * 8.0) as i32) % 2 == 0 { 0 } else { -1 }
            });
            c.disc(v(4.0, 28.0), 2.2, &GOLD);
        }
        Item::EarthStaff => {
            // Запасной рисунок (в игре берётся PNG earthstaff.png): древко и земляной камень.
            handle(&mut c, v(5.0, 28.0), v(20.0, 13.0), 2.8);
            c.disc(v(22.0, 10.0), 4.5, &GOLD);
        }
        Item::FishingRod => {
            c.stroke(v(4.0, 28.0), v(11.0, 21.0), 3.6, 3.4, &CORK, |t, s| {
                if hash((t * 20.0) as i32, s as i32).is_multiple_of(5) {
                    1
                } else {
                    0
                }
            });
            c.stroke(v(11.0, 21.0), v(27.0, 5.0), 2.4, 1.2, &WOOD, |t, _| {
                if ((t * 10.0) as i32) % 3 == 2 { 1 } else { -1 }
            });
            for t in [0.3f32, 0.6, 0.85] {
                c.disc(v(11.0, 21.0).lerp(v(27.0, 5.0), t), 1.3, &GOLD);
            }
            c.disc(v(10.5, 25.0), 2.6, &STEEL);
            c.disc(v(13.0, 26.5), 1.1, &RED);
            // Леска с поплавком.
            c.stroke(v(27.5, 5.0), v(27.5, 19.0), 1.0, 1.0, &LINE, |_, _| 0);
            c.disc(v(27.5, 21.0), 2.3, &RED);
            c.fill(&LINE, |p| {
                (p.distance(v(27.5, 21.0)) <= 2.3 && p.y > 21.5).then_some(0)
            });
        }
        Item::FishBasket => {
            // Ручка-дуга.
            for i in 0..=30 {
                let a = i as f32 / 30.0 * std::f32::consts::PI;
                let p = v(16.0 - a.cos() * 9.5, 13.0 - a.sin() * 9.0);
                c.fill(&LEATHER, |q| (q.distance(p) <= 1.4).then_some(0));
            }
            // Плетёный корпус, шире кверху, обод сверху.
            let body = [v(4.0, 13.0), v(28.0, 13.0), v(25.0, 29.0), v(7.0, 29.0)];
            c.poly(&body, &STRAW, |p| {
                if ((p.x as i32 / 2) + (p.y as i32 / 2)) % 2 == 0 {
                    0
                } else {
                    1
                }
            });
            c.stroke(v(4.0, 13.5), v(28.0, 13.5), 2.6, 2.6, &STRAW, |_, _| 1);
        }
        // У клёна и чернита свои PNG, здесь — запасной рисунок.
        Item::Wood | Item::MapleWood => {
            let (a, b) = (v(6.0, 25.0), v(23.0, 9.0));
            c.stroke(a, b, 10.0, 10.0, &BARK, |t, s| {
                if (((t * 17.0) as i32) + (s as i32)) % 4 == 0 {
                    1
                } else {
                    0
                }
            });
            c.disc(b, 4.8, &WOOD);
            c.fill(&WOOD, |p| {
                let d = p.distance(b);
                (d <= 4.4).then_some(if (2.0..3.0).contains(&d) || d < 1.0 {
                    1
                } else {
                    -1
                })
            });
        }
        Item::Stone | Item::Blackstone => {
            // Гранёный валун: светлая верхняя грань, средняя левая, тёмная правая, мох и блик.
            let all = [
                v(3.0, 24.0), v(5.0, 14.0), v(12.0, 6.5), v(22.0, 7.0),
                v(29.0, 15.0), v(28.0, 25.0), v(18.0, 29.0),
            ];
            c.poly(&all, &STONE, |_| 1);
            c.poly(&[v(5.0, 14.0), v(12.0, 6.5), v(22.0, 7.0), v(18.0, 15.0)], &STONE, |_| -1);
            c.poly(&[v(3.0, 24.0), v(5.0, 14.0), v(18.0, 15.0), v(13.0, 27.0)], &STONE, |_| 0);
            c.poly(&[v(22.0, 7.0), v(29.0, 15.0), v(28.0, 25.0), v(18.0, 29.0), v(13.0, 27.0), v(18.0, 15.0)], &STONE, |_| 1);
            // Мох сверху, трещина и блик.
            c.poly(&[v(8.0, 11.0), v(12.0, 7.5), v(18.0, 8.0), v(14.0, 11.5), v(11.0, 13.0)], &GRASS, |_| 0);
            c.stroke(v(19.0, 17.0), v(22.0, 23.0), 1.2, 1.0, &STONE, |_, _| 2);
            c.disc(v(10.0, 17.0), 1.3, &LINE);
            // Маленький камешек рядом.
            c.poly(&[v(24.0, 27.0), v(27.0, 23.0), v(31.0, 26.0), v(29.0, 30.0)], &STONE, |_| 0);
        }
        Item::Dirt => {
            // Комья земли кучкой, тёмные крапинки, пара травинок сверху.
            for (p, r) in [(v(16.0, 20.0), 10.0), (v(9.0, 23.0), 6.0), (v(23.0, 23.0), 6.5)] {
                c.disc(p, r, &DIRT);
            }
            c.fill(&DIRT, |p| {
                let inside = p.distance(v(16.0, 20.0)) <= 10.0
                    || p.distance(v(9.0, 23.0)) <= 6.0
                    || p.distance(v(23.0, 23.0)) <= 6.5;
                (inside && hash(p.x as i32 / 2, p.y as i32 / 2).is_multiple_of(5)).then_some(1)
            });
            c.stroke(v(14.0, 11.0), v(12.0, 6.0), 2.0, 2.0, &GRASS, |_, _| 0);
            c.stroke(v(17.0, 11.0), v(19.0, 5.0), 2.0, 2.0, &GRASS, |_, _| -1);
        }
        Item::Sand => {
            // Горка песка: светлая вершина, редкие тёмные песчинки.
            let pile = [v(3.0, 28.0), v(12.0, 12.0), v(18.0, 9.0), v(24.0, 13.0), v(30.0, 28.0)];
            c.poly(&pile, &SAND, |p| {
                if hash(p.x as i32 / 2, p.y as i32 / 2).is_multiple_of(6) {
                    1
                } else {
                    0
                }
            });
        }
        Item::Fish(s) => fish_icon(&mut c, s),        Item::Fiber | Item::AmberGrass => {
            // Сноп травы по диагонали (как предметы в Террарии): отдельные стебли двух оттенков,
            // вверху справа кончики расходятся веером, посередине соломенная перевязка,
            // внизу слева светлый ровный срез.
            let d = Vec2::new(std::f32::consts::FRAC_1_SQRT_2, -std::f32::consts::FRAC_1_SQRT_2);
            let n = Vec2::new(std::f32::consts::FRAC_1_SQRT_2, std::f32::consts::FRAC_1_SQRT_2);
            for i in -2..=2 {
                let o = i as f32;
                let ramp = if i % 2 == 0 { &LIME } else { &GRASS };
                let start = v(7.0, 25.0) + n * o * 1.3;
                let tie = v(14.5, 17.5) + n * o * 0.9;
                let end = v(26.5, 5.5) + n * o * 2.6 - d * o.abs() * 1.8;
                let bend = tie.lerp(end, 0.5) + n * o * 0.6;
                c.stroke(start, tie, 2.3, 2.3, ramp, |_, _| 1);
                c.stroke(tie, bend, 2.3, 1.9, ramp, |_, _| 0);
                c.stroke(bend, end, 1.9, 0.9, ramp, |t, _| if t > 0.5 { -1 } else { 0 });
                c.disc(start - d * 0.6, 1.0, &STRAW);
            }
            c.stroke(v(14.5, 17.5) - n * 4.6, v(14.5, 17.5) + n * 4.6, 2.4, 2.4, &STRAW, |_, s| if s > 0.0 { 1 } else { 0 });
        }
        // Настоящие иконки — в атласе (`assets/icons_src`), это запас.
        Item::WheatSeeds | Item::RadishSeeds | Item::Radish | Item::PalmSapling | Item::MapleSapling | Item::Compost => {
            c.disc(v(16.0, 18.0), if item == Item::Radish { 9.0 } else { 7.0 }, if item == Item::RadishSeeds { &GOLD_BAR } else { &STRAW });
        }
        Item::Reed => {
            // Рогоз: три стебля с коричневыми початками.
            for (x, top) in [(9.0, 9.0), (16.0, 5.0), (23.0, 10.0)] {
                c.stroke(v(16.0, 30.0), v(x, top), 2.0, 1.2, &GRASS, |_, _| 0);
                c.stroke(v(x, top + 1.0), v(x, top + 8.0), 4.0, 4.0, &GOLD_BAR, |_, s| if s > 0.0 { 2 } else { 1 });
            }
        }
        Item::Rope => {
            // Моток верёвки: три витка и хвостик.
            for (r, b) in [(11.0, 0), (8.0, 1), (5.0, 0)] {
                let n = 36;
                for k in 0..n {
                    let a0 = k as f32 / n as f32 * std::f32::consts::TAU;
                    let a1 = (k + 1) as f32 / n as f32 * std::f32::consts::TAU;
                    let p0 = v(16.0, 16.0) + Vec2::new(a0.cos(), a0.sin()) * r;
                    let p1 = v(16.0, 16.0) + Vec2::new(a1.cos(), a1.sin()) * r;
                    c.stroke(p0, p1, 3.0, 3.0, &STRAW, |_, _| if k % 3 == 0 { 1 } else { b });
                }
            }
            c.stroke(v(24.0, 24.0), v(30.0, 30.0), 3.0, 2.5, &STRAW, |_, _| 0);
        }
        Item::Workbench => {
            // Столешница, ноги, молоток сверху.
            c.poly(&[v(2.0, 12.0), v(30.0, 12.0), v(30.0, 17.0), v(2.0, 17.0)], &WOOD, |p| {
                if p.y < 13.5 { -1 } else if (p.x as i32) % 7 == 0 { 1 } else { 0 }
            });
            for x in [5.0, 25.0] {
                c.stroke(v(x, 17.0), v(x, 30.0), 3.5, 3.5, &BARK, |_, _| 1);
            }
            c.stroke(v(5.0, 24.0), v(25.0, 24.0), 2.0, 2.0, &BARK, |_, _| 2);
            c.stroke(v(9.0, 10.0), v(20.0, 6.0), 2.2, 2.2, &WOOD, |_, _| 0);
            c.poly(&[v(18.0, 3.0), v(23.0, 2.0), v(24.0, 8.0), v(19.0, 9.0)], &STONE, |_| 1);
        }
        Item::Furnace => {
            // Каменный блок из булыжников и огонь в топке.
            c.poly(&[v(5.0, 3.0), v(27.0, 3.0), v(28.0, 30.0), v(4.0, 30.0)], &STONE, |p| {
                let row = (p.y / 6.0) as i32;
                let col = ((p.x + row as f32 * 3.0) / 7.0) as i32;
                if (p.y % 6.0) < 1.2 || ((p.x + row as f32 * 3.0) % 7.0) < 1.0 {
                    2
                } else {
                    (hash(col, row) % 2) as i32
                }
            });
            c.poly(&[v(11.0, 13.0), v(21.0, 13.0), v(21.0, 23.0), v(11.0, 23.0)], &COAL, |_| 2);
            c.poly(&[v(12.0, 23.0), v(13.0, 17.0), v(16.0, 14.0), v(19.0, 17.0), v(20.0, 23.0)], &FIRE, |p| {
                if p.y > 20.0 { 0 } else { 1 }
            });
            c.disc(v(16.0, 20.5), 1.8, &FIRE);
        }
        Item::Glass => {
            c.poly(&[v(6.0, 4.0), v(26.0, 4.0), v(26.0, 28.0), v(6.0, 28.0)], &GEM, |p| {
                if p.x < 7.5 || p.x > 24.5 || p.y < 5.5 || p.y > 26.5 { 2 } else { 1 }
            });
            c.stroke(v(10.0, 14.0), v(16.0, 8.0), 1.6, 1.6, &LINE, |_, _| 0);
            c.stroke(v(11.0, 19.0), v(20.0, 10.0), 1.4, 1.4, &LINE, |_, _| 1);
        }
        Item::Brick => {
            for (y, dx) in [(18.0, 0.0), (9.0, 3.0)] {
                c.poly(&[v(4.0 + dx, y), v(24.0 + dx, y), v(28.0 + dx, y - 4.0), v(8.0 + dx, y - 4.0)], &STONE, |_| -1);
                c.poly(&[v(4.0 + dx, y), v(24.0 + dx, y), v(24.0 + dx, y + 8.0), v(4.0 + dx, y + 8.0)], &STONE, |_| 0);
                c.poly(&[v(24.0 + dx, y), v(28.0 + dx, y - 4.0), v(28.0 + dx, y + 4.0), v(24.0 + dx, y + 8.0)], &STONE, |_| 1);
            }
        }
        Item::Charcoal => {
            for (p, r) in [(v(13.0, 19.0), 8.0), (v(21.0, 21.0), 6.5), (v(17.0, 11.0), 5.5)] {
                c.disc(p, r, &COAL);
            }
            c.fill(&COAL, |p| {
                let inside = p.distance(v(13.0, 19.0)) <= 8.0 || p.distance(v(21.0, 21.0)) <= 6.5;
                (inside && hash(p.x as i32 / 2, p.y as i32 / 3).is_multiple_of(4)).then_some(-1)
            });
        }
        Item::Chest => {
            // Сундук: крышка, корпус, железные полосы и защёлка.
            c.poly(&[v(3.0, 9.0), v(29.0, 9.0), v(29.0, 15.0), v(3.0, 15.0)], &WOOD, |p| if p.y < 10.5 { -1 } else { 0 });
            c.poly(&[v(3.0, 15.0), v(29.0, 15.0), v(29.0, 29.0), v(3.0, 29.0)], &WOOD, |p| {
                if (p.y as i32) % 4 == 0 { 1 } else { 0 }
            });
            for x in [4.0, 12.0, 20.0, 28.0] {
                c.stroke(v(x, 9.0), v(x, 29.0), 1.6, 1.6, &STEEL, |_, _| 1);
            }
            c.poly(&[v(14.0, 13.0), v(18.0, 13.0), v(18.0, 19.0), v(14.0, 19.0)], &STEEL, |_| -1);
        }
        Item::Support => {
            for x in [7.0, 25.0] {
                c.stroke(v(x, 8.0), v(x, 30.0), 3.5, 3.5, &BARK, |_, _| 1);
            }
            c.poly(&[v(3.0, 4.0), v(29.0, 4.0), v(29.0, 9.0), v(3.0, 9.0)], &WOOD, |p| if p.y < 5.5 { -1 } else { 0 });
            c.stroke(v(10.0, 9.0), v(7.0, 14.0), 2.0, 2.0, &WOOD, |_, _| 1);
            c.stroke(v(22.0, 9.0), v(25.0, 14.0), 2.0, 2.0, &WOOD, |_, _| 1);
        }
        Item::Ore(o) => {
            let k = o.color();
            let lift = |m: f32| [(k[0] * m).min(1.0), (k[1] * m).min(1.0), (k[2] * m).min(1.0)];
            // У угля светлые блики, иначе он сливается с фоном.
            let ore: Ramp = if o == crate::camp::ore::Mineral::Coal {
                [[0.55, 0.55, 0.60], [0.30, 0.29, 0.32], [0.16, 0.15, 0.17], [0.08, 0.08, 0.09]]
            } else {
                [lift(1.45), lift(1.15), k, lift(0.62)]
            };
            // Кусок камня с кристаллами минерала.
            c.poly(&[v(5.0, 20.0), v(10.0, 13.0), v(20.0, 11.0), v(28.0, 17.0), v(26.0, 27.0), v(9.0, 28.0)], &STONE, |p| {
                if p.y < 15.0 { -1 } else if hash(p.x as i32 / 3, p.y as i32 / 3).is_multiple_of(3) { 1 } else { 0 }
            });
            for (a, b, w) in [(v(11.0, 22.0), v(14.0, 9.0), 3.6), (v(17.0, 21.0), v(21.0, 6.0), 4.2), (v(22.0, 23.0), v(26.0, 13.0), 3.0)] {
                c.stroke(a, b, w, 1.0, &ore, |t, s| if s < 0.0 { -1 } else if t > 0.7 { 0 } else { 1 });
            }
        }
        Item::Wheat => {
            for k in 0..5 {
                let x = 8.0 + k as f32 * 4.0;
                c.stroke(v(16.0, 30.0), v(x, 8.0), 1.4, 1.4, &STRAW, |_, _| 1);
                c.disc(v(x, 7.0), 2.4, &STRAW);
            }
            c.stroke(v(11.0, 22.0), v(21.0, 22.0), 2.0, 2.0, &WOOD, |_, _| 2);
        }
        Item::Flint => {
            c.poly(&[v(8.0, 26.0), v(5.0, 16.0), v(14.0, 5.0), v(25.0, 9.0), v(27.0, 20.0), v(18.0, 27.0)], &COAL, |p| {
                if p.x + p.y < 24.0 { -1 } else if p.x > 21.0 { 1 } else { 0 }
            });
            c.stroke(v(14.0, 6.0), v(17.0, 26.0), 1.4, 1.4, &STONE, |_, _| 1);
            c.stroke(v(16.0, 15.0), v(26.0, 19.0), 1.4, 1.4, &STONE, |_, _| 1);
        }
        Item::Kelp => {
            c.stroke(v(9.0, 29.0), v(21.0, 3.0), 2.6, 1.6, &GRASS, |_, _| 1);
            for k in 0..4 {
                let t = 0.15 + k as f32 * 0.22;
                let p = v(9.0 + 12.0 * t, 29.0 - 26.0 * t);
                let side = if k % 2 == 0 { v(8.0, -3.0) } else { v(-8.0, -5.0) };
                c.stroke(p, p + side, 4.6, 2.0, &GRASS, |_, s| if s < 0.0 { 0 } else { 1 });
            }
        }
        Item::SnailShell => {
            // Спираль раковины: доля пути между витками даёт тёмные швы и светлые бока.
            let o = v(16.0, 17.0);
            c.fill(&SHELL, |p| {
                let d = p - o;
                let r = d.length();
                if r > 12.0 {
                    return None;
                }
                let turn = ((r.max(0.5) / 12.0).ln() / 0.135 - d.y.atan2(d.x)) / std::f32::consts::TAU;
                let f = turn - turn.floor();
                Some(if f < 0.16 { 2 } else if f > 0.7 && d.x + d.y < 0.0 { -1 } else if d.x + d.y > 6.0 { 1 } else { 0 })
            });
        }
        Item::SilicaScale => {
            c.poly(&[v(6.0, 7.0), v(26.0, 7.0), v(27.0, 15.0), v(16.0, 29.0), v(5.0, 15.0)], &SAND, |p| if p.y < 11.0 { -1 } else if p.x > 19.0 { 1 } else { 0 });
            c.stroke(v(11.0, 10.0), v(16.0, 24.0), 1.2, 1.2, &SAND, |_, _| 1);
            c.stroke(v(21.0, 10.0), v(16.0, 24.0), 1.2, 1.2, &SAND, |_, _| 1);
        }
        // Рисунок из атласа (assets/icons_src); здесь запасной.
        Item::Barrel | Item::Tent | Item::Minecart | Item::ChestCart | Item::Bed => {
            c.poly(&[v(8.0, 8.0), v(24.0, 8.0), v(24.0, 26.0), v(8.0, 26.0)], &WOOD, |p| if p.y < 12.0 { -1 } else { 0 });
        }
        Item::Apple => {
            c.disc(v(16.0, 18.0), 9.5, &RED);
            c.fill(&RED, |p| {
                let d = p.distance(v(16.0, 18.0));
                (d <= 9.5).then(|| if p.distance(v(12.5, 14.5)) < 2.6 { -1 } else if d > 7.5 && p.x > 16.0 { 1 } else { 0 })
            });
            c.stroke(v(16.0, 10.0), v(18.0, 4.0), 1.2, 1.2, &WOOD, |_, _| 1);
            c.poly(&[v(18.0, 7.0), v(24.0, 4.0), v(22.0, 9.0)], &GRASS, |_| 0);
        }
        Item::Element(n) => element_art::draw(&mut c, n),
        Item::Slag => {
            c.poly(&[v(5.0, 22.0), v(9.0, 12.0), v(18.0, 9.0), v(27.0, 15.0), v(26.0, 26.0), v(10.0, 28.0)], &COAL, |p| {
                if p.y < 13.0 { -1 } else if hash(p.x as i32 / 2, p.y as i32 / 2).is_multiple_of(4) { 1 } else { 0 }
            });
        }
        Item::Irradiator => {
            let beige: Ramp = [[0.96, 0.92, 0.80], [0.88, 0.82, 0.66], [0.74, 0.67, 0.50], [0.48, 0.42, 0.30]];
            c.poly(&[v(5.0, 12.0), v(27.0, 12.0), v(27.0, 29.0), v(5.0, 29.0)], &beige, |p| if p.y < 14.0 { -1 } else { 0 });
            c.poly(&[v(9.0, 3.0), v(23.0, 3.0), v(23.0, 12.0), v(9.0, 12.0)], &beige, |_| 1);
            c.poly(&[v(11.0, 5.0), v(21.0, 5.0), v(21.0, 10.0), v(11.0, 10.0)], &GRASS, |_| 0);
            c.poly(&[v(8.0, 18.0), v(14.0, 18.0), v(14.0, 24.0), v(8.0, 24.0)], &COAL, |_| 2);
            c.poly(&[v(18.0, 18.0), v(24.0, 18.0), v(24.0, 24.0), v(18.0, 24.0)], &COAL, |_| 2);
        }
        Item::TradingMachine => {
            let beige: Ramp = [[0.96, 0.92, 0.80], [0.88, 0.82, 0.66], [0.74, 0.67, 0.50], [0.48, 0.42, 0.30]];
            c.poly(&[v(8.0, 3.0), v(24.0, 3.0), v(24.0, 29.0), v(8.0, 29.0)], &beige, |p| if p.x > 22.0 { -1 } else { 0 });
            c.poly(&[v(10.0, 5.0), v(22.0, 5.0), v(22.0, 7.0), v(10.0, 7.0)], &GRASS, |_| 1);
            c.poly(&[v(10.0, 10.0), v(22.0, 10.0), v(22.0, 17.0), v(10.0, 17.0)], &COAL, |_| 2);
            c.poly(&[v(11.0, 12.0), v(18.0, 12.0), v(18.0, 13.0), v(11.0, 13.0)], &GRASS, |_| 0);
            c.disc(v(19.0, 15.0), 1.5, &GOLD_BAR);
            c.poly(&[v(11.0, 22.0), v(18.0, 22.0), v(18.0, 26.0), v(11.0, 26.0)], &COAL, |_| 2);
            c.poly(&[v(20.0, 20.0), v(22.0, 20.0), v(22.0, 21.0), v(20.0, 21.0)], &COAL, |_| 2);
        }
        Item::RecordPlayer => {
            // Ящик, пластинка сверху и золотая труба-раструб.
            c.poly(&[v(4.0, 19.0), v(22.0, 19.0), v(22.0, 28.0), v(4.0, 28.0)], &WOOD, |p| if p.y < 21.0 { -1 } else if p.x > 20.0 { 1 } else { 0 });
            c.poly(&[v(7.0, 22.0), v(19.0, 22.0), v(19.0, 26.0), v(7.0, 26.0)], &WOOD, |_| 1);
            c.fill(&COAL, |p| (((p.x - 12.0) / 8.0).powi(2) + ((p.y - 17.5) / 2.4).powi(2) <= 1.0).then_some(1));
            c.fill(&RED, |p| (((p.x - 12.0) / 2.6).powi(2) + ((p.y - 17.5) / 0.9).powi(2) <= 1.0).then_some(0));
            c.stroke(v(19.0, 17.0), v(21.0, 11.0), 2.0, 2.0, &GOLD, |_, _| 0);
            c.fill(&GOLD, |p| {
                let (x, y) = (p.x - 21.0, p.y - 11.0);
                // Раструб вверх-вправо: треугольник-веер.
                (x > -1.0 && y < 1.0 && (x - y) < 12.0 && (x + 0.6 * -y) > -1.0 && (-y - 0.6 * x) > -1.0 && x * x + y * y < 90.0).then(|| if x > 4.0 && y < -4.0 { -1 } else { 0 })
            });
        }
        Item::Record(n) => {
            let lab = crate::records::label(n).map(ramp_of);
            let rim = crate::records::rim(n);
            let rim = if rim.iter().sum::<f32>() < 0.5 { COAL } else { ramp_of(rim) };
            c.disc(v(16.0, 16.0), 12.5, &rim);
            c.fill(&rim, |p| {
                let d = p.distance(v(16.0, 16.0));
                (d < 12.5 && d > 7.5 && (d as i32) % 3 == 0).then_some(-1)
            });
            c.disc(v(16.0, 16.0), 7.2, &lab[2]);
            c.disc(v(16.0, 16.0), 5.2, &lab[1]);
            c.disc(v(16.0, 16.0), 3.2, &lab[0]);
            c.disc(v(16.0, 16.0), 1.0, &COAL);
            c.fill(&LINE, |p| (p.distance(v(11.0, 11.0)) < 2.0).then_some(-2));
        }
        Item::Noob => {
            const NSKIN: Ramp = [[1.0, 0.95, 0.55], [1.0, 0.86, 0.30], [0.92, 0.72, 0.12], [0.66, 0.48, 0.06]];
            const NTORSO: Ramp = [[0.45, 0.70, 1.0], [0.20, 0.50, 0.92], [0.05, 0.34, 0.76], [0.02, 0.20, 0.50]];
            const NLEGS: Ramp = [[0.55, 0.95, 0.60], [0.25, 0.80, 0.42], [0.05, 0.62, 0.30], [0.02, 0.40, 0.18]];
            let r = |x0: f32, y0: f32, x1: f32, y1: f32| [v(x0, y0), v(x1, y0), v(x1, y1), v(x0, y1)];
            let side = |x1: f32| move |p: Vec2| if p.x > x1 - 1.5 { 1 } else { 0 };
            c.poly(&r(10.0, 21.0, 15.8, 30.0), &NLEGS, side(15.8));
            c.poly(&r(16.2, 21.0, 22.0, 30.0), &NLEGS, side(22.0));
            c.poly(&r(10.0, 12.0, 22.0, 21.0), &NTORSO, side(22.0));
            c.poly(&r(5.0, 12.0, 9.8, 21.0), &NSKIN, side(9.8));
            c.poly(&r(22.2, 12.0, 27.0, 21.0), &NSKIN, side(27.0));
            c.poly(&r(11.5, 2.0, 20.5, 11.8), &NSKIN, |p| if p.x > 19.0 { 1 } else if p.y < 3.5 { -1 } else { 0 });
            c.poly(&r(13.3, 4.6, 14.7, 7.4), &COAL, |_| 2);
            c.poly(&r(17.3, 4.6, 18.7, 7.4), &COAL, |_| 2);
            c.poly(&[v(13.0, 8.4), v(14.3, 9.7), v(17.7, 9.7), v(19.0, 8.4), v(19.0, 9.6), v(17.7, 10.8), v(14.3, 10.8), v(13.0, 9.6)], &COAL, |_| 2);
        }
        Item::Picture => {
            // Запасная иконка (основная — textures/icons/picture.png): рамка и холст.
            let r = |x0: f32, y0: f32, x1: f32, y1: f32| [v(x0, y0), v(x1, y0), v(x1, y1), v(x0, y1)];
            c.poly(&r(4.0, 4.0, 28.0, 28.0), &WOOD, |_| 1);
            c.poly(&r(7.0, 7.0, 25.0, 25.0), &SAND, |_| 0);
        }
        Item::Projector => {
            const LENS: Ramp = [[0.85, 1.0, 0.88], [0.35, 1.0, 0.55], [0.10, 0.75, 0.32], [0.04, 0.42, 0.18]];
            // Над диском — маленькая голограмма.
            c.poly(&[v(7.0, 3.0), v(25.0, 3.0), v(25.0, 14.0), v(7.0, 14.0)], &COAL, |_| 2);
            for (a, b) in [(v(7.0, 3.5), v(25.0, 3.5)), (v(7.0, 13.5), v(25.0, 13.5)), (v(7.5, 3.0), v(7.5, 14.0)), (v(24.5, 3.0), v(24.5, 14.0))] {
                c.stroke(a, b, 0.6, 0.6, &LENS, |_, _| 0);
            }
            for (y, x) in [(6.5, 21.0), (8.8, 17.0), (11.0, 20.0)] {
                c.stroke(v(10.0, y), v(x, y), 0.55, 0.55, &LENS, |_, _| -1);
            }
            for x in [6.0, 16.0, 26.0] {
                c.stroke(v(16.0 + (x - 16.0) * 0.6, 23.0), v(x, 29.0), 1.3, 1.0, &COAL, |_, _| 1);
            }
            c.poly(&[v(6.0, 21.5), v(10.0, 19.0), v(22.0, 19.0), v(26.0, 21.5), v(22.0, 25.0), v(10.0, 25.0)], &COAL, |p| if p.y < 21.0 { 0 } else { 1 });
            c.disc(v(16.0, 19.8), 2.8, &LENS);
        }
        Item::SeaHeart | Item::SeaEye => {
            const HEART: Ramp = [[0.92, 1.0, 0.98], [0.45, 1.0, 0.92], [0.12, 0.74, 0.72], [0.04, 0.38, 0.46]];
            const EYE: Ramp = [[1.0, 0.96, 0.62], [1.0, 0.78, 0.28], [0.96, 0.50, 0.10], [0.58, 0.20, 0.04]];
            let eye = item == Item::SeaEye;
            let ramp = if eye { &EYE } else { &HEART };
            c.disc(v(16.0, 16.0), 11.5, ramp);
            c.fill(ramp, |p| {
                let q = p - v(16.0, 16.0);
                let d = q.length();
                if d > 11.5 {
                    return None;
                }
                let swirl = (q.y * 0.75 + 1.6 * (q.x * 0.4).sin()).sin();
                Some(if q.distance(v(-4.0, -4.5)) < 2.2 { -1 } else if d > 10.0 { 2 } else if eye && (6.0..7.4).contains(&d) { 2 } else if !eye && swirl > 0.6 { -1 } else if swirl < -0.4 { 1 } else { 0 })
            });
            if eye {
                c.poly(&[v(16.0, 10.0), v(17.9, 16.0), v(16.0, 22.0), v(14.1, 16.0)], &COAL, |_| 2);
            }
        }
        Item::Coin => {
            c.disc(v(16.0, 16.0), 9.5, &GOLD_BAR);
            c.fill(&GOLD_BAR, |p| {
                let d = p.distance(v(16.0, 16.0));
                (d <= 9.5).then(|| if d > 7.5 { 1 } else if p.distance(v(13.0, 13.0)) < 3.0 { -1 } else { 0 })
            });
        }
        Item::Pearl => {
            c.disc(v(16.0, 16.0), 10.5, &LINE);
            c.fill(&LINE, |p| {
                let d = p.distance(v(16.0, 16.0));
                (d <= 10.5).then(|| if p.distance(v(12.5, 12.5)) < 4.0 { -1 } else if p.distance(v(13.0, 13.0)) > 11.0 { 2 } else { 1 })
            });
        }
        Item::Bread => {
            c.poly(&[v(3.0, 20.0), v(8.0, 11.0), v(24.0, 10.0), v(29.0, 18.0), v(27.0, 25.0), v(5.0, 25.0)], &WOOD, |p| {
                if p.y < 14.0 { -1 } else if p.y > 22.0 { 1 } else { 0 }
            });
            for x in [10.0, 16.0, 22.0] {
                c.stroke(v(x - 2.0, 15.0), v(x + 2.0, 12.0), 1.2, 1.2, &STRAW, |_, _| -1);
            }
        }
        Item::IronIngot | Item::GoldIngot | Item::Anvil | Item::IronHook | Item::GoldHook => {
            let ramp = if item == Item::GoldIngot { &GOLD_BAR } else { &STEEL };
            c.poly(&[v(4.0, 14.0), v(22.0, 14.0), v(28.0, 9.0), v(10.0, 9.0)], ramp, |_| -1);
            c.poly(&[v(4.0, 14.0), v(22.0, 14.0), v(22.0, 24.0), v(4.0, 24.0)], ramp, |_| 0);
            c.poly(&[v(22.0, 14.0), v(28.0, 9.0), v(28.0, 19.0), v(22.0, 24.0)], ramp, |_| 1);
        }
        Item::Carrot | Item::Potato | Item::BakedPotato | Item::Berries | Item::BerryPie | Item::Acorn | Item::RoastedAcorn => {
            c.disc(v(16.0, 16.0), 10.0, &GOLD_BAR);
        }
        Item::Bottle | Item::WaterBottle | Item::Bucket | Item::WaterBucket | Item::HamsterBucket | Item::SulfurBucket | Item::Lamp => {
            c.poly(&[v(8.0, 14.0), v(24.0, 14.0), v(24.0, 28.0), v(8.0, 28.0)], &GEM, |_| 0);
        }
        Item::Flower(s) => {
            // Стебель с листом и головка: лепестки кругом, середина.
            c.stroke(v(9.0, 30.0), v(18.0, 13.0), 2.0, 1.6, &GRASS, |_, _| 0);
            c.stroke(v(12.0, 24.0), v(6.0, 19.0), 3.4, 1.4, &GRASS, |_, d| if d < 0.0 { 0 } else { 1 });
            let o = v(19.0, 11.0);
            let petal = bloom_ramp(s.petal());
            if s == crate::nature::flowers::Species::Clover {
                c.fill(&petal, |p| (p.distance(o) < 6.5).then_some(if p.y < o.y - 2.0 { -1 } else if p.y > o.y + 2.0 { 1 } else { 0 }));
            } else {
                for k in 0..6 {
                    let a = k as f32 / 6.0 * std::f32::consts::TAU;
                    c.disc(o + v(a.cos(), a.sin()) * 4.6, 3.3, &petal);
                }
                c.disc(o, 2.6, &bloom_ramp(s.heart()));
            }
        }
        Item::HoneyBottle => {
            const HONEY: Ramp = [[1.0, 0.90, 0.50], [1.0, 0.72, 0.18], [0.90, 0.52, 0.08], [0.62, 0.32, 0.04]];
            c.poly(&[v(13.0, 8.0), v(19.0, 8.0), v(19.0, 13.0), v(24.0, 17.0), v(24.0, 28.0), v(8.0, 28.0), v(8.0, 17.0), v(13.0, 13.0)], &GEM, |p| if p.x < 11.0 { -1 } else { 0 });
            c.poly(&[v(9.5, 18.0), v(22.5, 18.0), v(22.5, 26.5), v(9.5, 26.5)], &HONEY, |p| if p.y < 20.0 || p.x < 11.5 { -1 } else if p.x > 20.0 { 1 } else { 0 });
            c.poly(&[v(13.0, 4.0), v(19.0, 4.0), v(19.0, 8.0), v(13.0, 8.0)], &CORK, |p| if p.y < 5.5 { -1 } else { 0 });
        }
        Item::DebugStick => {
            const ROD: Ramp = [[0.62, 0.56, 0.80], [0.40, 0.35, 0.54], [0.26, 0.23, 0.35], [0.14, 0.12, 0.20]];
            const TIP: Ramp = [[0.97, 0.92, 1.0], [0.80, 0.68, 1.0], [0.60, 0.46, 0.95], [0.38, 0.26, 0.70]];
            c.stroke(v(6.0, 28.0), v(23.0, 10.0), 3.0, 2.6, &ROD, |t, _| if (t * 7.0).fract() < 0.25 { -1 } else { 0 });
            c.disc(v(24.5, 8.0), 5.0, &TIP);
        }
        Item::Dye(_) | Item::BrownDye => {
            // Баночка с краской и пробкой.
            let paint = bloom_ramp(if let Item::Dye(s) = item { s.dye_color() } else { crate::building::furniture::BROWN });
            c.poly(&[v(8.0, 12.0), v(24.0, 12.0), v(25.0, 28.0), v(7.0, 28.0)], &GEM, |p| if p.x < 11.0 { -1 } else { 0 });
            c.poly(&[v(9.0, 17.0), v(23.0, 17.0), v(24.0, 27.0), v(8.0, 27.0)], &paint, |p| if p.y < 19.0 { -1 } else if p.x > 20.0 { 1 } else { 0 });
            c.poly(&[v(11.0, 6.0), v(21.0, 6.0), v(21.0, 12.0), v(11.0, 12.0)], &CORK, |p| if p.y < 8.0 { -1 } else { 0 });
        }
        Item::Torch => {
            c.stroke(v(9.0, 29.0), v(19.0, 14.0), 2.2, 2.2, &WOOD, |_, _| 0);
            c.disc(v(19.5, 13.0), 3.2, &COAL);
            c.poly(&[v(15.0, 12.0), v(18.0, 7.0), v(22.0, 2.0), v(25.0, 7.0), v(24.0, 12.0), v(19.5, 15.0)], &GOLD_BAR, |p| if p.y > 9.0 { -1 } else { 0 });
        }
        Item::Campfire => {
            // Дрова крест-накрест, огонь и камни.
            c.poly(&[v(8.0, 22.0), v(10.0, 12.0), v(13.0, 15.0), v(16.0, 3.0), v(20.0, 13.0), v(23.0, 10.0), v(24.0, 22.0)], &FIRE, |p| if p.y > 16.0 { 0 } else { 1 });
            c.stroke(v(5.0, 26.0), v(27.0, 19.0), 2.4, 2.4, &WOOD, |_, _| 0);
            c.stroke(v(27.0, 26.0), v(5.0, 19.0), 2.4, 2.4, &WOOD, |_, _| 1);
            for x in [5.0, 12.0, 20.0, 27.0] {
                c.disc(v(x, 27.0), 3.4, &STONE);
            }
        }
        // Своя иконка 24×24 (`building::blocks::icon`).
        Item::Block(_) => {}
        Item::CookedFish | Item::Cooked(_) => {
            // Румяная рыба на палочке.
            c.stroke(v(4.0, 29.0), v(26.0, 6.0), 2.0, 2.0, &WOOD, |_, _| 0);
            c.poly(
                &[v(5.0, 20.0), v(12.0, 13.0), v(20.0, 11.0), v(26.0, 14.0), v(22.0, 20.0), v(13.0, 23.0)],
                &DIRT,
                |p| if p.y < 15.0 { -1 } else if (p.x as i32 + p.y as i32) % 5 == 0 { 1 } else { 0 },
            );
            c.poly(&[v(25.0, 14.0), v(30.0, 9.0), v(30.0, 19.0)], &DIRT, |_| 1);
            c.disc(v(10.0, 16.0), 1.0, &COAL);
        }
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_item_has_a_visible_icon() {
        for item in Item::all() {
            let img = icon(item);
            let data = img.data.expect("данные иконки");
            let filled = data.chunks(4).filter(|p| p[3] > 0).count();
            assert!(filled > 30, "{item:?}: слишком пустая иконка ({filled})");
        }
    }

    #[test]
    fn metal_glints_and_wood_does_not() {
        let base = icon(Item::Pickaxe).data.expect("данные");
        let frames = glint_frames(Item::Pickaxe);
        assert_eq!(frames.len(), GLINT_FRAMES);
        let changed = frames
            .iter()
            .filter(|f| f.data.as_ref().expect("кадр") != &base)
            .count();
        assert!(changed >= GLINT_FRAMES - 2, "блик почти не виден: {changed}");
        assert!(glint_frames(Item::Wood).is_empty());
    }
}

#[cfg(test)]
mod dump {
    use super::*;

    /// Сохраняет все иконки сырыми RGBA в папку из `DREAMORE_ICONS` (для просмотра).
    #[test]
    #[ignore]
    fn dump_icons() {
        let dir = std::env::var("DREAMORE_ICONS").expect("DREAMORE_ICONS");
        for item in Item::all() {
            let data = icon(item).data.expect("данные");
            std::fs::write(format!("{dir}/{}.rgba", item.id()), data).expect("запись");
        }
    }

    /// Средняя яркость непрозрачных пикселей иконки (0..255).
    fn brightness(item: Item) -> f32 {
        let data = icon(item).data.expect("данные");
        let px: Vec<&[u8]> = data.chunks(4).filter(|p| p[3] > 0).collect();
        px.iter().map(|p| 0.3 * p[0] as f32 + 0.59 * p[1] as f32 + 0.11 * p[2] as f32).sum::<f32>() / px.len() as f32
    }

    #[test]
    fn sword_is_as_bright_as_other_tools() {
        let others = [Item::Pickaxe, Item::Axe, Item::Scythe, Item::Shovel];
        for i in others.iter().chain([Item::Sword].iter()) {
            println!("{i:?}: {:.1}", brightness(*i));
        }
        let avg = others.iter().map(|&i| brightness(i)).sum::<f32>() / others.len() as f32;
        let sword = brightness(Item::Sword);
        assert!((sword - avg).abs() < 8.0, "меч {sword:.1}, остальные {avg:.1}");
    }
}
