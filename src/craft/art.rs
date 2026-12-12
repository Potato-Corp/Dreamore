//! Иллюстрированные фоны окон станций (глобальная переделка визуала, в духе мода Colourful
//! Containers): фон рисует сам стол или ящик станции, клетки и списки остаются на своих местах.
//!
//! - Верстак (окно крафта, когда рядом верстак): дубовая столешница с железными уголками,
//!   на ней пергамент-чертёж под списком рецептов (сетка, роза ветров, загнутые углы),
//!   по краям нарисованы молоток и пила.
//! - Печь (окно крафта у печи): тёсаный камень и сланец, сажа к середине, угли у пода;
//!   над списком шкала огня и каменная стрелка хода плавки (`Gauge`).
//! - Сундук (окно инвентаря с открытым сундуком): тёмные дубовые доски, кованые полосы
//!   с заклёпками, шов крышки под клетками сундука, серебряная застёжка с замочной скважиной
//!   по центру верхнего края.
//!
//! Картинка рисуется под точный размер окна (пиксель рисунка = `skin::PX` точек, фильтр —
//! ближайший пиксель) и перерисовывается, только когда меняется размер или станция.

use super::ui::CraftList;
use super::{Furnace, Near, SMELT_SECS};
use crate::inventory::skin::PX;
use crate::inventory::{ChestView, InventoryUi};
use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::ui::UiGlobalTransform;

type Rgba = [u8; 4];

const fn hex(c: u32) -> Rgba {
    [(c >> 16) as u8, (c >> 8) as u8, c as u8, 255]
}

const INK: Rgba = hex(0x121014);

/// Какое окно украшает фон.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Slot {
    Inventory,
    Craft,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Workbench,
    Furnace,
    Chest,
    Anvil,
    Locksmith,
    Kiln,
}

/// Фон станции: ребёнок окна сразу после обычной плашки, на всю рамку.
#[derive(Component)]
pub(crate) struct StationArt {
    slot: Slot,
    drawn: Option<(Kind, u32, u32, [i32; 4])>,
    /// Какой скин сейчас вставлен (станция, версия skins.ron); `None` — рисунок кодом.
    skinned: Option<(Kind, u32)>,
}

/// Узел фона станции (сначала скрыт).
pub(crate) fn node(slot: Slot) -> impl Bundle {
    (
        StationArt { slot, drawn: None, skinned: None },
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(0.0),
            top: Val::Px(0.0),
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            ..default()
        },
        ImageNode::default(),
        Visibility::Hidden,
    )
}

/// Часть окна с клетками сундука (ставит inventory::ui): по ней рисуется шов крышки.
#[derive(Component)]
pub(crate) struct ChestRows;

// ---------- Холст ----------

struct Cv {
    w: i32,
    h: i32,
    px: Vec<Rgba>,
}

impl Cv {
    fn new(w: i32, h: i32, c: Rgba) -> Self {
        Self { w, h, px: vec![c; (w * h) as usize] }
    }

    fn set(&mut self, x: i32, y: i32, c: Rgba) {
        if x >= 0 && y >= 0 && x < self.w && y < self.h {
            self.px[(y * self.w + x) as usize] = c;
        }
    }

    fn get(&self, x: i32, y: i32) -> Rgba {
        if x >= 0 && y >= 0 && x < self.w && y < self.h { self.px[(y * self.w + x) as usize] } else { [0, 0, 0, 0] }
    }

    /// Пиксели, которые ещё пустые рядом с нарисованными `fill`, — тёмный контур.
    fn outline_of(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, mask: &[(i32, i32)]) {
        let set: std::collections::HashSet<(i32, i32)> = mask.iter().copied().collect();
        for y in y0 - 1..=y1 {
            for x in x0 - 1..=x1 {
                if set.contains(&(x, y)) {
                    continue;
                }
                if [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|(dx, dy)| set.contains(&(x + dx, y + dy))) {
                    self.set(x, y, INK);
                }
            }
        }
    }

    fn image(&self) -> Image {
        let p = PX as i32;
        let (sw, sh) = (self.w * p, self.h * p);
        let mut data = Vec::with_capacity((sw * sh * 4) as usize);
        for y in 0..sh {
            for x in 0..sw {
                data.extend_from_slice(&self.get(x / p, y / p));
            }
        }
        let mut img = Image::new(
            Extent3d { width: sw as u32, height: sh as u32, depth_or_array_layers: 1 },
            TextureDimension::D2,
            data,
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::default(),
        );
        img.sampler = ImageSampler::nearest();
        img
    }
}

fn noise(x: i32, y: i32, k: i32) -> i32 {
    let mut v = (x as u32).wrapping_mul(374_761_393) ^ (y as u32).wrapping_mul(668_265_263) ^ (k as u32).wrapping_mul(2_246_822_519);
    v = (v ^ (v >> 13)).wrapping_mul(1_274_126_177);
    ((v ^ (v >> 16)) % 100) as i32
}

fn lift(mut c: Rgba, k: i32) -> Rgba {
    for ch in c.iter_mut().take(3) {
        *ch = (*ch as i32 + k).clamp(0, 255) as u8;
    }
    c
}

fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    std::array::from_fn(|i| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t).round() as u8)
}

/// Порог упорядоченного дизеринга 4×4 (0..1) — плавные переходы пикселями, без размытия.
fn bayer(x: i32, y: i32) -> f32 {
    const M: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];
    (M[y.rem_euclid(4) as usize][x.rem_euclid(4) as usize] as f32 + 0.5) / 16.0
}

/// Цвета досок: две основы, волокно, шов, светлая верхняя кромка доски.
struct Wood {
    a: Rgba,
    b: Rgba,
    grain: Rgba,
    seam: Rgba,
    hi: Rgba,
}

#[allow(clippy::too_many_arguments)]
/// Горизонтальные доски высотой `ph` со стыками в разных местах и волокнами.
fn planks(cv: &mut Cv, x0: i32, y0: i32, x1: i32, y1: i32, ph: i32, w: &Wood, seed: i32) {
    for y in y0..y1 {
        let row = (y - y0) / ph;
        let ry = (y - y0) % ph;
        for x in x0..x1 {
            // Стыки досок: каждые ~50 пикселей, у каждого ряда свой сдвиг.
            let off = noise(row, 7, seed) * 2;
            let jx = (x - x0 + off).rem_euclid(56);
            let c = if ry == ph - 1 || jx == 0 {
                w.seam
            } else if ry == 0 || jx == 1 {
                w.hi
            } else {
                let base = if row % 2 == 0 { w.a } else { w.b };
                // Волокна — прерывистые черты вдоль доски, чуть волнистые.
                let wave = ((x as f32 * 0.21 + row as f32 * 1.7).sin() * 1.2) as i32;
                if noise((x + off) / 5, y + wave, seed + row) < 13 {
                    w.grain
                } else if noise(x, y, seed + 99) < 4 {
                    lift(base, 8)
                } else {
                    base
                }
            };
            cv.set(x, y, c);
        }
    }
}

/// Рамка окна: тёмный контур и фаска (сверху-слева светлее).
fn bevel(cv: &mut Cv, lit: Rgba, dark: Rgba) {
    let (w, h) = (cv.w, cv.h);
    for y in 0..h {
        for x in 0..w {
            let d = x.min(y).min(w - 1 - x).min(h - 1 - y);
            if d == 0 {
                let corner = (x == 0 || x == w - 1) && (y == 0 || y == h - 1);
                cv.set(x, y, if corner { [0, 0, 0, 0] } else { INK });
            } else if d == 1 {
                cv.set(x, y, if x + y < w.min(h) || (y == 1 && x < w - 2) || (x == 1 && y < h - 2) { lit } else { dark });
            }
        }
    }
}

/// Заклёпка 2×2: тёмная с бликом.
fn rivet(cv: &mut Cv, x: i32, y: i32) {
    cv.set(x, y, hex(0x646b78));
    cv.set(x + 1, y, hex(0x1e2024));
    cv.set(x, y + 1, hex(0x1e2024));
    cv.set(x + 1, y + 1, hex(0x121316));
}

// ---------- Верстак ----------

fn workbench(w: i32, h: i32, list: [i32; 4]) -> Cv {
    let mut cv = Cv::new(w, h, hex(0x8c5832));
    let oak = Wood { a: hex(0x8c5832), b: hex(0x845230), grain: hex(0x6e4223), seam: hex(0x4d2c15), hi: hex(0xa06a3e) };
    planks(&mut cv, 0, 0, w, h, 11, &oak, 3);
    bevel(&mut cv, hex(0xa87447), hex(0x4d2c15));
    // Пергамент-чертёж под списком рецептов.
    let [lx0, ly0, lx1, ly1] = list;
    parchment(&mut cv, (lx0 - 4).max(4), (ly0 - 4).max(4), (lx1 + 4).min(w - 4), (ly1 + 3).min(h - 6));
    // Кованые уголки.
    for (cx, cy, sx, sy) in [(2, 2, 1, 1), (w - 3, 2, -1, 1), (2, h - 3, 1, -1), (w - 3, h - 3, -1, -1)] {
        for t in 0..12 {
            for k in 0..3 {
                cv.set(cx + sx * t, cy + sy * k, if k == 0 { hex(0x555b66) } else { hex(0x3a3e47) });
                cv.set(cx + sx * k, cy + sy * t, if k == 0 { hex(0x555b66) } else { hex(0x3a3e47) });
            }
        }
        rivet(&mut cv, cx + sx * 8 - (sx < 0) as i32, cy + sy - (sy < 0) as i32);
        rivet(&mut cv, cx + sx - (sx < 0) as i32, cy + sy * 8 - (sy < 0) as i32);
    }
    // Молоток справа внизу, пила слева внизу — лежат на столе, заходят на край чертежа.
    hammer(&mut cv, w - 30, h - 20);
    saw(&mut cv, 6, h - 15);
    cv
}

/// Лист пергамента: неровный край, тёмная кайма, загнутые углы, тень на столе,
/// бледная сетка чертежа, пунктирная рамка и роза ветров чернилами.
fn parchment(cv: &mut Cv, x0: i32, y0: i32, x1: i32, y1: i32) {
    if x1 - x0 < 16 || y1 - y0 < 16 {
        return;
    }
    let paper = hex(0xd6be96);
    let edge = hex(0xa88b60);
    let curl = hex(0x785c38);
    let grid = hex(0xc6aa7e);
    let ink = hex(0x8a6d45);
    // Тень под листом.
    for y in y0 + 2..y1 + 2 {
        for x in x0 + 2..x1 + 2 {
            let p = cv.get(x, y);
            cv.set(x, y, mix(p, hex(0x2a170b), 0.55));
        }
    }
    let curl_n = 6;
    for y in y0..y1 {
        for x in x0..x1 {
            let (dx0, dy0, dx1, dy1) = (x - x0, y - y0, x1 - 1 - x, y1 - 1 - y);
            // Неровный край: местами край «съеден» на пиксель.
            let d = dx0.min(dy0).min(dx1).min(dy1);
            if d == 0 && noise(x, y, 17) < 22 {
                continue;
            }
            // Загнутые углы: правый нижний и левый верхний.
            if dx1 + dy1 < curl_n {
                if dx1 + dy1 < curl_n - 2 {
                    continue;
                }
                cv.set(x, y, curl);
                continue;
            }
            if dx0 + dy0 < curl_n - 1 {
                if dx0 + dy0 < curl_n - 3 {
                    continue;
                }
                cv.set(x, y, curl);
                continue;
            }
            let mut c = if noise(x, y, 23) < 6 { lift(paper, -10) } else if noise(x, y, 29) < 4 { lift(paper, 8) } else { paper };
            if d <= 1 {
                c = edge;
            } else if (dx0 % 8 == 0 || dy0 % 8 == 0) && noise(x, y, 31) < 70 {
                c = grid;
            }
            cv.set(x, y, c);
        }
    }
    // Загиб: светлая изнанка уголка.
    for k in 0..curl_n - 2 {
        for j in 0..curl_n - 2 - k {
            cv.set(x1 - 1 - k, y1 - 1 - (curl_n - 3) + j, hex(0xe8d6b4));
        }
    }
    // Пунктирная рамка чертежа и роза ветров в правом верхнем углу листа.
    for x in x0 + 4..x1 - 4 {
        if x % 3 != 0 {
            cv.set(x, y0 + 4, ink);
            cv.set(x, y1 - 5, ink);
        }
    }
    for y in y0 + 4..y1 - 4 {
        if y % 3 != 0 {
            cv.set(x0 + 4, y, ink);
            cv.set(x1 - 5, y, ink);
        }
    }
    let (rx, ry) = (x1 - 13, y0 + 12);
    for k in -5..=5 {
        cv.set(rx + k, ry, ink);
        cv.set(rx, ry + k, ink);
    }
    for k in 1..=2 {
        for (sx, sy) in [(1, 1), (-1, 1), (1, -1), (-1, -1)] {
            cv.set(rx + sx * k, ry + sy * k, ink);
        }
    }
    cv.set(rx, ry - 7, ink);
    cv.set(rx - 1, ry - 8, ink);
    cv.set(rx + 1, ry - 8, ink);
    cv.set(rx, ry - 9, ink);
}

/// Молоток: деревянная ручка по диагонали, железная голова.
fn hammer(cv: &mut Cv, x: i32, y: i32) {
    let mut mask = Vec::new();
    // Ручка: из (x, y+16) к (x+14, y+2).
    for t in 0..14 {
        for k in 0..2 {
            let (px, py) = (x + t + k, y + 16 - t);
            cv.set(px, py, if k == 0 { hex(0xc28a4f) } else { hex(0x8a5a2e) });
            mask.push((px, py));
        }
    }
    // Голова поперёк конца ручки.
    let (hx, hy) = (x + 13, y + 3);
    for t in -4..=4 {
        for k in 0..3 {
            let (px, py) = (hx + t + k, hy + t - k + 1);
            let c = if k == 0 { hex(0x94a3b8) } else if k == 2 { hex(0x334155) } else { hex(0x64748b) };
            cv.set(px, py, c);
            mask.push((px, py));
        }
    }
    // Боёк светлее.
    for k in 0..3 {
        cv.set(hx + 4 + k, hy + 5 - k, hex(0xcbd5e1));
    }
    cv.outline_of(x - 6, y - 6, x + 26, y + 22, &mask);
}

/// Ножовка: стальное полотно с зубьями снизу и деревянная ручка-петля.
fn saw(cv: &mut Cv, x: i32, y: i32) {
    let mut mask = Vec::new();
    // Полотно сужается к концу.
    for t in 0..20 {
        let top = y + 1 + t / 7;
        for py in top..y + 7 {
            let c = if py == top { hex(0xe2e8f0) } else if py == y + 6 { if (t % 2) == 0 { hex(0x64748b) } else { hex(0x94a3b8) } } else { hex(0xcbd5e1) };
            cv.set(x + 8 + t, py, c);
            mask.push((x + 8 + t, py));
        }
        // Зубья.
        if t % 2 == 0 {
            cv.set(x + 8 + t, y + 7, hex(0x64748b));
            mask.push((x + 8 + t, y + 7));
        }
    }
    // Ручка: деревянная петля.
    for py in y..y + 9 {
        for px in x..x + 9 {
            let inside = px > x + 2 && px < x + 6 && py > y + 2 && py < y + 6;
            if inside {
                continue;
            }
            let c = if px == x || py == y { hex(0xc28a4f) } else if px == x + 8 || py == y + 8 { hex(0x6b442a) } else { hex(0x8c5d3c) };
            cv.set(px, py, c);
            mask.push((px, py));
        }
    }
    cv.outline_of(x - 1, y - 1, x + 30, y + 10, &mask);
}

// ---------- Печь ----------

fn furnace(w: i32, h: i32) -> Cv {
    let mut cv = Cv::new(w, h, hex(0x23262b));
    let stones = [hex(0x4b5059), hex(0x363a42), hex(0x43474f), hex(0x3d4149)];
    // Ряды камня: обычные 9 пикселей, местами тонкие плитки сланца 5.
    let mut y = 0;
    let mut row = 0;
    while y < h {
        let slate = noise(row, 3, 41) < 25;
        let rh = if slate { 5 } else { 9 };
        let mut x = -(noise(row, 1, 43) % 12);
        let mut k = 0;
        while x < w {
            let bw = if slate { 18 + noise(row, k, 47) % 14 } else { 11 + noise(row, k, 45) % 9 };
            let base = if slate { hex(0x2f3238) } else { stones[(noise(row, k, 49) % 4) as usize] };
            let cracked = !slate && noise(row, k, 51) < 18;
            for yy in y..(y + rh).min(h) {
                for xx in x.max(0)..(x + bw).min(w) {
                    let (ix, iy) = (xx - x, yy - y);
                    let c = if ix == bw - 1 || iy == rh - 1 {
                        hex(0x23262b) // раствор
                    } else if iy == 0 {
                        lift(base, 14)
                    } else if ix == 0 {
                        lift(base, 7)
                    } else if iy == rh - 2 {
                        lift(base, -9)
                    } else if cracked && ix == (iy * 2 + 2 + noise(row, k, 53) % 5) && iy > 1 {
                        hex(0x23262b) // трещина
                    } else if noise(xx, yy, 55) < 6 {
                        lift(base, -6)
                    } else {
                        base
                    };
                    cv.set(xx, yy, c);
                }
            }
            x += bw;
            k += 1;
        }
        y += rh;
        row += 1;
    }
    // Сажа к середине — пиксельным дизерингом.
    let (cx, cy) = (w as f32 * 0.5, h as f32 * 0.58);
    let r = (w.min(h) as f32) * 0.55;
    for yy in 0..h {
        for xx in 0..w {
            let d = ((xx as f32 - cx).powi(2) + ((yy as f32 - cy) * 1.3).powi(2)).sqrt() / r;
            let f = (1.0 - d).clamp(0.0, 1.0) * 0.9;
            if f > bayer(xx, yy) {
                let c = cv.get(xx, yy);
                cv.set(xx, yy, mix(c, hex(0x141517), 0.55));
            }
        }
    }
    // Под: зола и угли, над ними отсвет.
    let bed = 9;
    for yy in h - bed..h {
        for xx in 0..w {
            let n = noise(xx, yy, 61);
            let c = if n < 4 {
                hex(0xfacc15)
            } else if n < 13 {
                hex(0xea580c)
            } else if n < 20 {
                hex(0x9a3412)
            } else if n < 45 {
                hex(0x3f3f46)
            } else {
                hex(0x27272a)
            };
            cv.set(xx, yy, c);
        }
    }
    for yy in h - bed - 10..h - bed {
        let f = 1.0 - (h - bed - yy) as f32 / 10.0;
        for xx in 0..w {
            if f * 0.8 > bayer(xx, yy) {
                let c = cv.get(xx, yy);
                cv.set(xx, yy, mix(c, hex(0x7c2d12), 0.5));
            }
        }
    }
    bevel(&mut cv, hex(0x5a606b), hex(0x23262b));
    cv
}

// ---------- Слесарный стол и стекольная печь ----------

/// Тёмный дуб в железной рамке с заклёпками.
fn locksmith(w: i32, h: i32) -> Cv {
    let mut cv = Cv::new(w, h, hex(0x5c3b24));
    let oak = Wood { a: hex(0x644127), b: hex(0x5c3b24), grain: hex(0x4a2e1a), seam: hex(0x2f1c10), hi: hex(0x7a5232) };
    planks(&mut cv, 0, 0, w, h, 14, &oak, 8);
    for y in 0..h {
        for x in 0..w {
            let d = x.min(y).min(w - 1 - x).min(h - 1 - y);
            if d < 8 {
                let c = match d {
                    2 => hex(0x7c828e),
                    6 => hex(0x3a3e47),
                    7 => INK,
                    _ => hex(0x555b66),
                };
                cv.set(x, y, if noise(x, y, 71) < 5 { lift(c, -8) } else { c });
            }
        }
    }
    for x in (4..w - 5).step_by(24) {
        rivet(&mut cv, x, 4);
        rivet(&mut cv, x, h - 5);
    }
    for y in (28..h - 17).step_by(24) {
        rivet(&mut cv, 4, y);
        rivet(&mut cv, w - 5, y);
    }
    bevel(&mut cv, hex(0x7c828e), hex(0x23262b));
    cv
}

/// Кирпич со стеклянной зелёной каймой.
fn kiln(w: i32, h: i32) -> Cv {
    let mut cv = Cv::new(w, h, hex(0x3a2a28));
    for y in 0..h {
        for x in 0..w {
            let (row, fy) = (y / 8, y % 8);
            let k = x + row % 2 * 9;
            let (brick, fx) = (k / 18, k % 18);
            let base = lift(hex(0x6a3a2e), noise(row, brick, 73) % 18 - 9);
            let c = if fy == 7 || fx == 17 {
                hex(0x33282a)
            } else if fy == 0 || fx == 0 {
                lift(base, 12)
            } else if noise(x, y, 75) < 6 {
                lift(base, -10)
            } else {
                base
            };
            let d = x.min(y).min(w - 1 - x).min(h - 1 - y);
            let glass = match d {
                2 | 6 => Some(hex(0x1f4f46)),
                3..=5 if (x + y) % 26 < 4 => Some(hex(0xc8f7e4)),
                3 => Some(hex(0x7fd8bd)),
                4 | 5 => Some(hex(0x4fa890)),
                _ => None,
            };
            cv.set(x, y, glass.unwrap_or(c));
        }
    }
    bevel(&mut cv, hex(0x8fe3c8), hex(0x1f4f46));
    cv
}

// ---------- Сундук ----------

fn chest(w: i32, h: i32, seam: i32) -> Cv {
    let mut cv = Cv::new(w, h, hex(0x6b3e21));
    let oak = Wood { a: hex(0x6b3e21), b: hex(0x613820), grain: hex(0x4f2c16), seam: hex(0x2e1a0c), hi: hex(0x7d4a28) };
    planks(&mut cv, 0, 0, w, h, 9, &oak, 7);
    let band = |cv: &mut Cv, x0: i32, y0: i32, x1: i32, y1: i32, horizontal: bool| {
        for y in y0..y1 {
            for x in x0..x1 {
                let (a, b) = if horizontal { (y - y0, y1 - 1 - y) } else { (x - x0, x1 - 1 - x) };
                let c = if a == 0 { hex(0x646b78) } else if b == 0 { hex(0x2a2e35) } else if noise(x, y, 71) < 5 { hex(0x343840) } else { hex(0x3b4048) };
                cv.set(x, y, c);
            }
        }
        // Заклёпки вдоль полосы.
        if horizontal {
            let mut x = x0 + 5;
            while x < x1 - 5 {
                rivet(cv, x, (y0 + y1) / 2 - 1);
                x += 14;
            }
        } else {
            let mut y = y0 + 5;
            while y < y1 - 5 {
                rivet(cv, (x0 + x1) / 2 - 1, y);
                y += 14;
            }
        }
    };
    // Вертикальные полосы, затем рама и шов крышки поверх.
    for fx in [0.2f32, 0.8] {
        let x = (w as f32 * fx) as i32 - 3;
        band(&mut cv, x, 0, x + 6, h, false);
    }
    band(&mut cv, 0, 0, w, 6, true);
    band(&mut cv, 0, h - 6, w, h, true);
    band(&mut cv, 0, 0, 6, h, false);
    band(&mut cv, w - 6, 0, w, h, false);
    if seam > 8 && seam < h - 8 {
        band(&mut cv, 6, seam - 3, w - 6, seam + 3, true);
        for x in 6..w - 6 {
            cv.set(x, seam + 3, INK);
        }
    }
    bevel(&mut cv, hex(0x7a8290), hex(0x23262b));
    // Застёжка по центру верхнего края: серебряная пластина со скважиной и ушком.
    let (cx, top) = (w / 2, 0);
    let mut mask = Vec::new();
    for y in top..top + 15 {
        let half = if y < top + 11 { 6 } else { 6 - (y - top - 10) };
        for x in cx - half..cx + half {
            let c = if x == cx - half || y == top { hex(0xf1f5f9) } else if x == cx + half - 1 || y == top + 14 { hex(0x64748b) } else { hex(0xcbd5e1) };
            cv.set(x, y, c);
            mask.push((x, y));
        }
    }
    // Замочная скважина.
    for (dx, dy) in [(-1, 5), (0, 5), (-1, 6), (0, 6), (-2, 6), (1, 6), (-1, 7), (0, 7), (-1, 8), (0, 8), (-1, 9), (0, 9)] {
        cv.set(cx + dx, top + dy, INK);
    }
    // Заклёпки пластины.
    for (dx, dy) in [(-4, 2), (3, 2)] {
        cv.set(cx + dx, top + dy, hex(0x64748b));
    }
    cv.outline_of(cx - 8, top, cx + 8, top + 16, &mask);
    cv
}

// ---------- Обновление ----------

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub(super) fn update(
    mut commands: Commands,
    ui: Res<InventoryUi>,
    near: Res<Near>,
    chest_view: Res<ChestView>,
    skin: Option<Res<crate::ui_skin::UiSkin>>,
    mut images: ResMut<Assets<Image>>,
    mut q: Query<(Entity, &mut StationArt, &ComputedNode, &UiGlobalTransform, &mut ImageNode, &mut Visibility, Option<&Children>)>,
    list: Query<(&ComputedNode, &UiGlobalTransform), (With<CraftList>, Without<StationArt>)>,
    rows: Query<(&ComputedNode, &UiGlobalTransform), (With<ChestRows>, Without<StationArt>)>,
    parts: Query<(), With<crate::ui_skin::SkinPart>>,
    mut pads: Query<&mut Node, (With<crate::ui_skin::SkinPad>, Without<super::ui::CraftPanel>)>,
    mut panel: Query<&mut Node, (With<super::ui::CraftPanel>, Without<crate::ui_skin::SkinPad>)>,
) {
    if !ui.open {
        return;
    }
    for (entity, mut art, node, gt, mut img, mut vis, kids) in &mut q {
        let kind = match art.slot {
            Slot::Inventory if chest_view.anvil_open.is_some() => Some(Kind::Anvil),
            Slot::Inventory if let Some(b) = chest_view.bench_open => Some(if b == crate::building::blocks::Block::Kiln { Kind::Kiln } else { Kind::Locksmith }),
            Slot::Inventory => chest_view.open.is_some().then_some(Kind::Chest),
            Slot::Craft if near.workbench => Some(Kind::Workbench),
            Slot::Craft if near.furnace.is_some() => Some(Kind::Furnace),
            Slot::Craft => None,
        };
        // Печь: снизу место под угли и огонь, чтобы список их не закрывал.
        if art.slot == Slot::Craft
            && let Ok(mut p) = panel.single_mut()
        {
            let want = if kind == Some(Kind::Furnace) && skin.is_some() { Val::Px(64.0) } else { Val::Px(20.0) };
            if p.padding.bottom != want {
                p.padding.bottom = want;
            }
        }
        let Some(kind) = kind else {
            vis.set_if_neq(Visibility::Hidden);
            art.drawn = None;
            if art.skinned.take().is_some() {
                for c in kids.into_iter().flatten() {
                    if parts.contains(*c) {
                        commands.entity(*c).despawn();
                    }
                }
            }
            continue;
        };
        // Скин из assets/ui: рамка на 9 частей, украшения, подложка, огонь.
        // Стол и стекольная печь рисуются кодом.
        let file = skin.as_deref().and_then(|skin| {
            let f = &skin.file;
            let st = match kind {
                Kind::Workbench => &f.workbench,
                Kind::Furnace => &f.furnace,
                Kind::Chest => &f.chest,
                Kind::Anvil => &f.anvil,
                Kind::Locksmith | Kind::Kiln => return None,
            };
            Some((skin, st))
        });
        if file.is_none() && art.skinned.take().is_some() {
            for c in kids.into_iter().flatten() {
                if parts.contains(*c) {
                    commands.entity(*c).despawn();
                }
            }
        }
        if let Some((skin, st)) = file {
            if art.skinned != Some((kind, skin.version)) {
                for c in kids.into_iter().flatten() {
                    if parts.contains(*c) {
                        commands.entity(*c).despawn();
                    }
                }
                *img = skin.sliced(&st.panel);
                commands.entity(entity).with_children(|p| crate::ui_skin::spawn_parts(p, st, skin));
                art.skinned = Some((kind, skin.version));
                art.drawn = None;
            }
            // Подложка верстака — под списком рецептов (с запасом 6 точек).
            if kind == Kind::Workbench
                && let Ok((c, t)) = list.single()
            {
                let s = node.inverse_scale_factor();
                let lo = (t.translation - c.size() * 0.5 - (gt.translation - node.size() * 0.5)) * s;
                let size = c.size() * s;
                for mut pn in &mut pads {
                    let (l, tp, w, h) = (Val::Px(lo.x - 6.0), Val::Px(lo.y - 6.0), Val::Px(size.x + 12.0), Val::Px(size.y + 12.0));
                    if pn.left != l || pn.top != tp || pn.width != w || pn.height != h {
                        pn.left = l;
                        pn.top = tp;
                        pn.width = w;
                        pn.height = h;
                    }
                }
            }
            vis.set_if_neq(Visibility::Inherited);
            continue;
        }
        let size = node.size();
        // Пиксель рисунка в физических точках экрана.
        let unit = PX as f32 / node.inverse_scale_factor();
        if size.x < unit * 20.0 || size.y < unit * 20.0 {
            continue;
        }
        let (w, h) = ((size.x / unit).round() as u32, (size.y / unit).round() as u32);
        let top_left = gt.translation - size * 0.5;
        let to_art = |c: &ComputedNode, t: &UiGlobalTransform| {
            let lo = (t.translation - c.size() * 0.5 - top_left) / unit;
            let hi = (t.translation + c.size() * 0.5 - top_left) / unit;
            [lo.x.round() as i32, lo.y.round() as i32, hi.x.round() as i32, hi.y.round() as i32]
        };
        let mark = match kind {
            Kind::Workbench => list.single().map(|(c, t)| to_art(c, t)).unwrap_or([8, 30, w as i32 - 8, h as i32 - 8]),
            // Шов — под клетками сундука, посередине отступа.
            Kind::Chest => rows.single().map(|(c, t)| {
                let r = to_art(c, t);
                [0, r[3] + 3, 0, 0]
            }).unwrap_or([0; 4]),
            _ => [0; 4],
        };
        let key = (kind, w, h, mark);
        if art.drawn != Some(key) {
            let cv = match kind {
                Kind::Workbench => workbench(w as i32, h as i32, mark),
                Kind::Furnace | Kind::Anvil => furnace(w as i32, h as i32),
                Kind::Locksmith => locksmith(w as i32, h as i32),
                Kind::Kiln => kiln(w as i32, h as i32),
                Kind::Chest => chest(w as i32, h as i32, mark[1]),
            };
            *img = ImageNode::new(images.add(cv.image()));
            art.drawn = Some(key);
        }
        vis.set_if_neq(Visibility::Inherited);
    }
}

// ---------- Шкалы печи ----------

/// Строка со шкалой огня и стрелкой хода плавки (видна у печи).
#[derive(Component)]
pub(super) struct Gauge;

#[derive(Component)]
pub(super) struct GaugeFlame;

#[derive(Component)]
pub(super) struct GaugeFill;

#[derive(Resource)]
pub(super) struct GaugeImages {
    /// 0 — потухший, дальше кадры пламени.
    flame: Vec<Handle<Image>>,
}

/// Пламя 14×14: контур, внутри зола (потухшее) или огонь снизу вверх #f97316 → #fef08a.
fn flame_image(lit: bool, frame: i32) -> Image {
    let mut cv = Cv::new(14, 14, [0, 0, 0, 0]);
    let mut mask = Vec::new();
    for y in 1..14 {
        for x in 1..13 {
            // Капля пламени: шире снизу, острый язык сверху (сдвигается по кадрам).
            let fy = y as f32 / 13.0;
            let sway = if lit { ((frame as f32 * 1.7 + fy * 3.0).sin()) * (1.0 - fy) * 1.2 } else { 0.0 };
            let cxf = 6.5 + sway;
            let half = 5.2 * fy.powf(0.7) * (1.0 - (fy - 0.82).max(0.0) * 3.0);
            if ((x as f32 + 0.5) - cxf).abs() > half || y < 2 {
                continue;
            }
            let c = if !lit {
                if noise(x, y, 81) < 20 { hex(0x3f3f46) } else { hex(0x27272a) }
            } else {
                let t = 1.0 - fy; // 0 внизу, 1 вверху
                let inner = ((x as f32 + 0.5) - cxf).abs() < half * 0.45 && fy > 0.45;
                if inner || t > 0.75 {
                    hex(0xfef08a)
                } else if t > 0.4 {
                    hex(0xfb923c)
                } else {
                    hex(0xf97316)
                }
            };
            cv.set(x, y, c);
            mask.push((x, y));
        }
    }
    cv.outline_of(0, 0, 14, 14, &mask);
    cv.image()
}

/// Каменная стрелка 28×10: `fill` — залитая расплавом (иначе пустой желобок в камне).
fn arrow_image(fill: bool) -> Image {
    let mut cv = Cv::new(28, 10, [0, 0, 0, 0]);
    let mut mask = Vec::new();
    for y in 0..10 {
        for x in 0..28 {
            let shaft = x < 19 && (3..7).contains(&y);
            let head = x >= 19 && (y - 5i32).abs() as f32 + 0.5 <= (27 - x) as f32 * 0.62 + 0.5;
            if !(shaft || head) {
                continue;
            }
            let c = if fill {
                if y <= 3 || (head && y < 5) { hex(0xfdba74) } else if y >= 6 { hex(0xc2410c) } else { hex(0xf97316) }
            } else if y <= 3 || (head && y < 5) {
                hex(0x16181b)
            } else {
                hex(0x23262b)
            };
            cv.set(x, y, c);
            mask.push((x, y));
        }
    }
    if !fill {
        cv.outline_of(0, 0, 28, 10, &mask);
    }
    cv.image()
}

/// Строка шкал под строкой «Рядом: ...» окна крафта.
pub(super) fn spawn_gauge(p: &mut ChildSpawnerCommands, images: &mut Assets<Image>) -> GaugeImages {
    let flame: Vec<Handle<Image>> = std::iter::once(images.add(flame_image(false, 0)))
        .chain((0..4).map(|f| images.add(flame_image(true, f))))
        .collect();
    let u = PX as f32;
    p.spawn((
        Gauge,
        Node {
            column_gap: Val::Px(8.0),
            align_items: AlignItems::Center,
            display: Display::None,
            ..default()
        },
    ))
    .with_children(|g| {
        g.spawn((GaugeFlame, ImageNode::new(flame[0].clone()), Node { width: Val::Px(14.0 * u), height: Val::Px(14.0 * u), ..default() }));
        g.spawn((ImageNode::new(images.add(arrow_image(false))), Node { width: Val::Px(28.0 * u), height: Val::Px(10.0 * u), ..default() }))
            .with_children(|a| {
                a.spawn((
                    GaugeFill,
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(0.0),
                        top: Val::Px(0.0),
                        width: Val::Percent(0.0),
                        height: Val::Percent(100.0),
                        overflow: Overflow::clip(),
                        ..default()
                    },
                ))
                .with_children(|f| {
                    f.spawn((ImageNode::new(images.add(arrow_image(true))), Node { width: Val::Px(28.0 * u), height: Val::Px(10.0 * u), flex_shrink: 0.0, ..default() }));
                });
            });
    });
    GaugeImages { flame }
}

/// Шкалы печи: пламя горит, пока идёт плавка, стрелка заполняется по ходу текущей штуки.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub(super) fn gauge(
    time: Res<Time>,
    ui: Res<InventoryUi>,
    near: Res<Near>,
    furnaces: Query<&Furnace>,
    imgs: Option<Res<GaugeImages>>,
    mut row: Query<&mut Node, (With<Gauge>, Without<GaugeFill>)>,
    mut flame: Query<&mut ImageNode, With<GaugeFlame>>,
    mut fill: Query<&mut Node, (With<GaugeFill>, Without<Gauge>)>,
) {
    let Some(imgs) = imgs else {
        return;
    };
    if !ui.open {
        return;
    }
    let oven = near.furnace.and_then(|e| furnaces.get(e).ok());
    let show = oven.is_some() && !near.workbench;
    for mut n in &mut row {
        let want = if show { Display::Flex } else { Display::None };
        if n.display != want {
            n.display = want;
        }
    }
    let (working, progress) = oven.map_or((false, 0.0), |f| (!f.jobs.is_empty(), if f.jobs.is_empty() { 0.0 } else { (f.t / SMELT_SECS).clamp(0.0, 1.0) }));
    let frame = if working { 1 + (time.elapsed_secs() * 8.0) as usize % (imgs.flame.len() - 1) } else { 0 };
    for mut f in &mut flame {
        if f.image != imgs.flame[frame] {
            f.image = imgs.flame[frame].clone();
        }
    }
    for mut n in &mut fill {
        // Ступеньками по пикселю рисунка (28 шагов), без плавного размытия.
        let w = Val::Percent((progress * 28.0).floor() / 28.0 * 100.0);
        if n.width != w {
            n.width = w;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn station_art_fits_any_size() {
        for (w, h) in [(170, 200), (60, 40), (260, 230)] {
            let a = workbench(w, h, [10, 30, w - 10, h - 10]);
            assert_eq!(a.px.len(), (w * h) as usize);
            let f = furnace(w, h);
            assert_eq!(f.get(0, 0)[3], 0, "угол прозрачный");
            let c = chest(w, h, h / 2);
            // Застёжка по центру сверху светлая.
            assert!(c.get(w / 2, 3)[0] > 150);
        }
    }
}
