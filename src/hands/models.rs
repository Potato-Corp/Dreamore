//! Пиксельные модели руки и предметов из кубиков (см. voxel.rs).
//! Предмет: хват в начале координат, рукоять вдоль +Y, бьющая сторона вперёд (−Z), бок — X.
//! Рукоять 2×2 клетки вокруг хвата: клетки x и z от −1 до 0.
//! Рука в стиле R6: один прямой блок от плеча (начало координат) вдоль −Z, кулак на конце.

mod element_smooth;
mod element_vox;
pub mod tool_shapes;

use super::geo::{Rgb, mix};
use super::voxel::Vox;
use crate::inventory::Item;
use crate::nature::models::Builder;
use bevy::prelude::*;

/// Размер «пикселя» предмета в метрах.
pub const VS: f32 = 0.02;

// Цвета под референс пользователя (картинка с топором, 2026-11-19): тёплое золотистое дерево,
// светлая сталь, у инструментов тёмная пиксельная обводка (`Vox::outline`).
const WOOD: Rgb = [0.80, 0.53, 0.22];
const WOOD_LIGHT: Rgb = [0.96, 0.72, 0.34];
const WOOD_DARK: Rgb = [0.58, 0.35, 0.13];
const LEATHER: Rgb = [0.36, 0.24, 0.17];
const LEATHER_DARK: Rgb = [0.24, 0.16, 0.11];
const STEEL: Rgb = [0.74, 0.77, 0.81];
const STEEL_DARK: Rgb = [0.50, 0.53, 0.58];
const STEEL_EDGE: Rgb = [0.97, 0.98, 1.0];
/// Кольца и гнёзда: тёмное железо.
const GOLD: Rgb = [0.30, 0.29, 0.29];
const GOLD_DARK: Rgb = [0.20, 0.19, 0.19];
const GEM: Rgb = [0.25, 0.95, 1.0];
/// Камень посоха земли.
const EARTH: Rgb = [0.42, 0.30, 0.18];
const EARTH_LIGHT: Rgb = [0.58, 0.44, 0.27];
const EARTH_GLOW: Rgb = [0.55, 0.90, 0.35];
const WICKER: Rgb = [0.90, 0.68, 0.38];
const WICKER_DARK: Rgb = [0.62, 0.42, 0.21];
pub const SKIN: Rgb = [0.92, 0.67, 0.50];
pub const SKIN_DARK: Rgb = [0.70, 0.46, 0.33];
const SKIN_DARK2: Rgb = [0.85, 0.60, 0.44];
const SKIN_LIGHT: Rgb = [0.97, 0.75, 0.59];
const NAIL: Rgb = [0.99, 0.86, 0.80];
pub const SHIRT: Rgb = [0.20, 0.40, 0.66];
pub const SHIRT_LIGHT: Rgb = [0.36, 0.58, 0.84];

fn v(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3::new(x, y, z)
}

fn iv(x: i32, y: i32, z: i32) -> IVec3 {
    IVec3::new(x, y, z)
}

/// Рукоять 2×2 от `y0` до `y1`: светлая полоса блика спереди, сзади основной цвет
/// с редкими тёмными волокнами (вместе с обводкой — как рукоять спрайта).
fn handle(m: &mut Vox, y0: i32, y1: i32) {
    m.block(iv(-1, y0, -1), iv(0, y1, 0), |p| {
        if p.z == -1 {
            if (p.y * 5).rem_euclid(11) == 0 { WOOD } else { WOOD_LIGHT }
        } else if (p.y * 3 + 1).rem_euclid(7) == 0 {
            WOOD_DARK
        } else {
            WOOD
        }
    });
}

/// Кожаная обмотка: полосы двух цветов по диагонали.
fn wrap(m: &mut Vox, y0: i32, y1: i32) {
    m.block(iv(-1, y0, -1), iv(0, y1, 0), |p| {
        if (p.y + p.x + p.z).rem_euclid(3) == 0 {
            LEATHER_DARK
        } else {
            LEATHER
        }
    });
}

/// Кольцо 4×4 вокруг рукояти.
fn ring(m: &mut Vox, y: i32, c: Rgb) {
    m.block(iv(-2, y, -2), iv(1, y, 1), |_| c);
}

fn steel_at(t: f32) -> Rgb {
    if t < 0.5 {
        mix(STEEL_DARK, STEEL, t * 2.0)
    } else {
        mix(STEEL, STEEL_EDGE, (t - 0.5) * 1.6)
    }
}

/// Модель предмета в руке (инструменты стальные, удочка деревянная).
pub fn item(item: Item) -> Mesh {
    item_with(item, crate::inventory::Mods::legacy(item).parts)
}

/// Модель с частями с наковальни: лезвие и рукоять цвета своего материала.
pub fn item_with(item: Item, parts: [u8; 3]) -> Mesh {
    crate::bucket::mesh(item, parts).or_else(|| element_smooth::mesh(item)).unwrap_or_else(|| mesh_of(&item_vox(item, parts)))
}

/// Меш клеток предмета.
pub fn mesh_of(m: &Vox) -> Mesh {
    let mut b = Builder::default();
    m.build(&mut b, VS, Vec3::ZERO, 0.08);
    b.build()
}

/// Клетки модели предмета.
pub fn item_vox(item: Item, parts: [u8; 3]) -> Vox {
    use crate::inventory::mods::{BLADE, HANDLE, Material, is_steel, recolor, top_pattern};
    let mut m = Vox::default();
    match item {
        // Дерево и три верхних материала — свой силуэт.
        _ if item.upgradable() && tool_shapes::build(&mut m, item, parts[BLADE]) => {}
        Item::Pickaxe => pickaxe(&mut m),
        Item::Hammer => hammer(&mut m),
        Item::Axe => axe(&mut m),
        Item::Scythe => scythe(&mut m),
        Item::Sword => sword(&mut m),
        Item::Shovel => shovel(&mut m),
        Item::EarthStaff => staff(&mut m),
        Item::FishingRod => rod(&mut m),
        Item::FishBasket => basket(&mut m),
        Item::Wood | Item::MapleWood => {
            // Полено поперёк кулака: кора полосами, светлые торцы с кольцом. Клён — серая кора, рыжий срез.
            let maple = item == Item::MapleWood;
            let (end, bark, groove) = if maple {
                ([0.92, 0.62, 0.38], [0.44, 0.33, 0.25], [0.28, 0.20, 0.15])
            } else {
                ([0.88, 0.70, 0.46], [0.52, 0.33, 0.18], [0.36, 0.22, 0.12])
            };
            m.capsule(v(0.0, 1.0, 5.5), v(0.0, 1.0, -5.5), 2.6, |t, p| {
                if !(0.02..=0.98).contains(&t) {
                    if (p.x * p.x + (p.y - 1) * (p.y - 1)) <= 1 {
                        WOOD
                    } else {
                        end
                    }
                } else if (p.z + p.x).rem_euclid(3) == 0 {
                    groove
                } else {
                    bark
                }
            });
        }
        Item::Stone | Item::Blackstone | Item::Dirt | Item::Sand => {
            // Комок: камень серый, земля бурая, песок светлый; крапинки тёмные.
            let (dark, light) = match item {
                Item::Stone => ([0.50, 0.52, 0.60], [0.62, 0.64, 0.72]),
                Item::Blackstone => ([0.14, 0.14, 0.17], [0.24, 0.24, 0.29]),
                Item::Dirt => ([0.34, 0.22, 0.13], [0.48, 0.32, 0.19]),
                _ => ([0.80, 0.66, 0.42], [0.95, 0.83, 0.56]),
            };
            for (c, r) in [
                (v(0.0, 1.5, 0.0), 2.8),
                (v(1.2, 2.5, -1.0), 2.0),
                (v(-1.0, 3.0, 0.8), 1.8),
            ] {
                m.capsule(c, c, r, |_, p| {
                    if (p.x + p.y * 2 + p.z).rem_euclid(4) == 0 {
                        dark
                    } else {
                        light
                    }
                });
            }
        }
        Item::Fish(s) => fish(&mut m, s),
        Item::Fiber | Item::AmberGrass => {
            let (dark, light) = if item == Item::Fiber { ([0.28, 0.56, 0.20], [0.62, 0.92, 0.36]) } else { ([0.62, 0.30, 0.08], [1.0, 0.72, 0.30]) };
            for k in -3i32..=3 {
                let top = v(k as f32 * 1.6, 11.0 + (k % 2).abs() as f32, -0.5);
                m.capsule(v(0.0, -3.0, -0.5), top, 0.5, |t, _| {
                    mix(dark, light, t)
                });
            }
            m.block(iv(-1, 0, -1), iv(0, 1, 0), |_| WICKER);
        }
        // Рисуется гладкая модель (`element_smooth`), это запас.
        Item::Reed => {
            for k in -1i32..=1 {
                let x = k as f32 * 1.4;
                m.capsule(v(0.0, -3.0, -0.5), v(x, 12.0, -0.5), 0.5, |_, _| [0.45, 0.60, 0.24]);
                m.capsule(v(x * 0.8, 8.0, -0.5), v(x * 0.95, 10.5, -0.5), 1.0, |_, _| [0.42, 0.24, 0.10]);
            }
        }
        Item::Rope => {
            // Моток: кольца верёвки с перевязью.
            for k in 0..3 {
                let r = 4.5 - k as f32 * 0.4;
                let z = k as f32 * 1.2 - 1.2;
                for a in 0..28 {
                    let t = a as f32 / 28.0 * std::f32::consts::TAU;
                    let c = v(t.cos() * r, 3.0 + t.sin() * r, z);
                    m.capsule(c, c, 0.9, |_, p| if (p.x + p.y).rem_euclid(3) == 0 { WICKER_DARK } else { WICKER });
                }
            }
            m.block(iv(-1, -2, -2), iv(0, 0, 1), |_| WICKER_DARK);
        }
        Item::Glass => {
            m.block(iv(-4, -1, -1), iv(3, 9, 0), |p| {
                if p.x == -4 || p.x == 3 || p.y == -1 || p.y == 9 {
                    [0.62, 0.88, 0.92]
                } else if p.x - p.y == -4 || p.x - p.y == -2 {
                    [0.95, 1.0, 1.0]
                } else {
                    [0.72, 0.94, 0.98]
                }
            });
        }
        Item::Brick => {
            m.block(iv(-5, 0, -3), iv(4, 4, 2), |p| {
                let k = if (p.x + p.z * 3).rem_euclid(5) == 0 { 0.85 } else { 1.0 };
                let c = if p.y == 4 { [0.70, 0.70, 0.72] } else { [0.56, 0.56, 0.59] };
                [c[0] * k, c[1] * k, c[2] * k]
            });
        }
        Item::Charcoal => {
            for (c, r) in [(v(0.0, 1.5, 0.0), 2.6), (v(1.5, 2.6, -1.0), 1.9), (v(-1.4, 2.8, 0.9), 1.7)] {
                m.capsule(c, c, r, |_, p| {
                    if (p.x + p.y * 2 + p.z).rem_euclid(5) == 0 {
                        [0.32, 0.30, 0.30]
                    } else {
                        [0.13, 0.12, 0.12]
                    }
                });
            }
        }
        Item::CookedFish => {
            // Румяная рыба на палочке.
            m.capsule(v(0.0, 2.0, 5.0), v(0.0, 2.0, -5.0), 2.4, |t, p| {
                if (p.z + p.y).rem_euclid(3) == 0 {
                    [0.52, 0.26, 0.10]
                } else {
                    mix([0.86, 0.52, 0.22], [0.70, 0.38, 0.14], t)
                }
            });
            m.block(iv(-1, 0, 5), iv(0, 4, 7), |_| [0.62, 0.34, 0.14]);
            m.block(iv(0, -8, -1), iv(0, 0, -1), |_| WOOD_LIGHT);
        }
        Item::Cooked(s) => {
            // Та же рыба на палочке, подрумяненная в цвет своего вида.
            let c = s.info().colors[0];
            m.capsule(v(0.0, 2.0, 5.0), v(0.0, 2.0, -5.0), 2.4, |t, p| {
                let brown = if (p.z + p.y).rem_euclid(3) == 0 { [0.52, 0.26, 0.10] } else { mix([0.86, 0.52, 0.22], [0.70, 0.38, 0.14], t) };
                mix(brown, c, 0.28)
            });
            m.block(iv(-1, 0, 5), iv(0, 4, 7), |_| mix([0.62, 0.34, 0.14], c, 0.28));
            m.block(iv(0, -8, -1), iv(0, 0, -1), |_| WOOD_LIGHT);
        }
        Item::Carrot => {
            m.capsule(v(0.0, -4.0, 0.0), v(0.0, 4.0, 0.0), 0.9, |_, _| [0.92, 0.46, 0.12]);
            m.capsule(v(0.0, 0.0, 0.0), v(0.0, 5.0, 0.0), 1.7, |_, p| if p.y.rem_euclid(3) == 0 { [0.80, 0.36, 0.08] } else { [0.98, 0.54, 0.16] });
            for k in -1..=1 {
                m.capsule(v(k as f32 * 0.8, 6.0, 0.0), v(k as f32 * 2.0, 10.0, 0.0), 0.7, |_, _| [0.34, 0.66, 0.22]);
            }
        }
        Item::Potato | Item::BakedPotato => {
            let (c, dot) = if item == Item::Potato { ([0.76, 0.60, 0.36], [0.60, 0.44, 0.24]) } else { ([0.66, 0.42, 0.18], [0.42, 0.24, 0.10]) };
            m.capsule(v(-1.6, 2.0, 0.0), v(1.8, 2.8, 0.0), 2.7, |_, p| if (p.x * 3 + p.y * 5 + p.z * 7).rem_euclid(9) == 0 { dot } else { c });
            if item == Item::BakedPotato {
                m.block(iv(-2, 5, -1), iv(1, 5, 0), |_| [0.98, 0.88, 0.50]);
            }
        }
        Item::Acorn | Item::RoastedAcorn => {
            // Жёлудь: орех и шапочка с хвостиком.
            let nut = if item == Item::Acorn { [0.78, 0.52, 0.22] } else { [0.52, 0.30, 0.12] };
            m.capsule(v(0.0, 1.6, 0.0), v(0.0, 3.2, 0.0), 2.0, |_, p| if (p.x + p.z).rem_euclid(5) == 0 { [nut[0] * 0.85, nut[1] * 0.85, nut[2] * 0.85] } else { nut });
            m.block(iv(-2, 4, -2), iv(2, 5, 2), |p| if (p.x + p.z + p.y).rem_euclid(2) == 0 { [0.46, 0.32, 0.18] } else { [0.36, 0.24, 0.13] });
            m.block(iv(0, 6, 0), iv(0, 7, 0), |_| [0.30, 0.20, 0.10]);
        }
        Item::Apple => {
            m.capsule(v(0.0, 2.4, 0.0), v(0.0, 3.0, 0.0), 2.9, |_, q| if q.x > 1 && q.y > 3 { [0.98, 0.42, 0.36] } else if (q.x + q.z).rem_euclid(4) == 0 { [0.66, 0.08, 0.10] } else { [0.82, 0.14, 0.14] });
            m.block(iv(0, 5, 0), iv(0, 7, 0), |_| [0.36, 0.24, 0.12]);
            m.block(iv(1, 6, 0), iv(2, 7, 0), |_| [0.40, 0.68, 0.26]);
        }
        Item::Berries => {
            for (k, p) in [v(-1.8, 1.0, 0.0), v(1.6, 0.6, 0.6), v(0.2, 3.0, -0.4), v(0.0, 0.4, -2.0)].into_iter().enumerate() {
                m.capsule(p, p, 1.5, |_, q| if q.y as f32 > p.y { [0.98, 0.34, 0.34] } else { [0.78 - 0.04 * k as f32, 0.10, 0.16] });
            }
            m.block(iv(0, 4, 0), iv(0, 6, 0), |_| [0.30, 0.56, 0.20]);
            m.block(iv(1, 5, 0), iv(2, 6, 0), |_| [0.40, 0.68, 0.26]);
        }
        Item::BerryPie => {
            // Корж, ягоды и решётка из теста.
            for (y, r) in [(0, 4.6f32), (1, 5.2), (2, 5.4)] {
                m.block(iv(-6, y, -6), iv(5, y, 5), |p| if p.y == 2 { [0.78, 0.14, 0.20] } else { [0.82, 0.58, 0.28] });
                let keep = move |p: IVec3| p.y != y || (p.as_vec3() + Vec3::new(0.5, 0.0, 0.5)).xz().length() <= r;
                m = m.retain(keep);
            }
            m.recolor(|p, c| {
                let d = (p.as_vec3() + Vec3::new(0.5, 0.0, 0.5)).xz().length();
                if p.y == 2 && (d > 4.4 || p.x.rem_euclid(4) == 0 || p.z.rem_euclid(4) == 0) { [0.94, 0.72, 0.40] } else { c }
            });
        }
        Item::DebugStick => {
            // Тёмный шест с кольцами и светящимся камнем на конце.
            m.block(iv(0, -6, 0), iv(0, 10, 0), |p| if p.y % 4 == 0 { [0.46, 0.40, 0.62] } else { [0.20, 0.18, 0.26] });
            m.capsule(v(0.0, 12.0, 0.0), v(0.0, 12.0, 0.0), 1.8, |_, p| if p.y > 12 { [0.86, 0.78, 1.0] } else { [0.60, 0.48, 0.95] });
        }
        Item::HoneyBottle => {
            m.capsule(v(0.0, 0.5, 0.0), v(0.0, 4.0, 0.0), 2.6, |_, p| {
                if p.x == -2 { [1.0, 0.88, 0.48] } else if p.y < 5 { [0.95, 0.62, 0.12] } else { [0.80, 0.92, 0.92] }
            });
            m.block(iv(-1, 6, -1), iv(0, 8, 0), |_| [0.80, 0.95, 0.97]);
            m.block(iv(-1, 9, -1), iv(0, 10, 0), |_| [0.62, 0.42, 0.21]);
        }
        Item::Bottle | Item::WaterBottle => {
            let water = item == Item::WaterBottle;
            m.capsule(v(0.0, 0.5, 0.0), v(0.0, 4.0, 0.0), 2.6, |_, p| {
                if water && p.y < 4 {
                    if p.x == -2 { [0.62, 0.86, 1.0] } else { [0.22, 0.56, 0.95] }
                } else if p.x == -2 {
                    [0.98, 1.0, 1.0]
                } else {
                    [0.74, 0.92, 0.95]
                }
            });
            m.block(iv(-1, 6, -1), iv(0, 8, 0), |_| [0.80, 0.95, 0.97]);
            m.block(iv(-1, 9, -1), iv(0, 10, 0), |_| [0.62, 0.42, 0.21]);
        }
        // Рисуется гладкая модель (`bucket::mesh`), это запас.
        Item::Bucket | Item::WaterBucket | Item::HamsterBucket | Item::SulfurBucket => {
            m.capsule(v(0.0, 0.0, 0.0), v(0.0, 6.0, 0.0), 4.0, |_, _| STEEL);
        }
        Item::Flower(s) => {
            let (petal, heart) = (s.petal(), s.heart());
            m.block(iv(0, 0, 0), iv(0, 7, 0), |_| [0.24, 0.48, 0.16]);
            m.block(iv(1, 3, 0), iv(2, 3, 0), |_| [0.28, 0.56, 0.20]);
            m.capsule(v(0.0, 9.0, 0.0), v(0.0, 9.0, 0.0), 2.6, |_, p| if p.x == 0 && p.z == 0 { heart } else { petal });
        }
        Item::Dye(_) | Item::BrownDye => {
            let c = if let Item::Dye(s) = item { s.dye_color() } else { crate::building::furniture::BROWN };
            m.capsule(v(0.0, 0.5, 0.0), v(0.0, 2.5, 0.0), 2.6, |_, p| if p.y < 3 { if p.x == -2 { [c[0] * 1.1, c[1] * 1.1, c[2] * 1.1] } else { c } } else { [0.74, 0.92, 0.95] });
            m.block(iv(-1, 5, -1), iv(0, 6, 0), |_| [0.62, 0.42, 0.21]);
        }
        Item::Lamp => crate::camp::models::lantern_item(&mut m),
        Item::Torch => crate::qol::torch::item_vox(&mut m),
        Item::Block(b) => m = crate::building::blocks::vox(b),
        Item::Campfire => crate::qol::campfire::vox(&mut m, iv(0, -2, 0)),
        Item::Barrel => {
            m.capsule(v(0.0, -3.0, 0.0), v(0.0, 3.0, 0.0), 3.6, |_, p| if p.y.abs() == 2 { [0.52, 0.31, 0.18] } else if p.x.rem_euclid(3) == 0 { [0.46, 0.32, 0.20] } else { [0.58, 0.42, 0.27] });
        }
        Item::Tent => {
            for y in 0..6 {
                let w = 6 - y;
                m.block(iv(-w, y, -4), iv(w, y, 4), |p| if p.z == -4 && p.x.abs() < 2 && p.y < 4 { [0.30, 0.24, 0.16] } else if (p.x + p.y) % 2 == 0 { [0.82, 0.75, 0.58] } else { [0.72, 0.65, 0.50] });
            }
        }
        Item::ChestCart => {
            m.block(iv(-4, 0, -5), iv(4, 4, 5), |p| if p.y == 4 { [0.30, 0.28, 0.27] } else { [0.42, 0.36, 0.33] });
            m.block(iv(-3, 5, -4), iv(3, 8, 4), |p| if p.z.abs() == 2 && p.y < 8 { [0.30, 0.30, 0.33] } else if p.y == 8 { [0.66, 0.46, 0.28] } else { [0.58, 0.40, 0.24] });
            for z in [-3, 3] {
                for x in [-5, 5] {
                    m.block(iv(x, -2, z - 1), iv(x, -1, z + 1), |_| [0.22, 0.22, 0.24]);
                }
            }
        }
        Item::Bed => {
            // Рама, матрас, синий плед и подушка у изголовья.
            m.block(iv(-4, -3, -7), iv(4, -2, 7), |_| [0.45, 0.30, 0.18]);
            m.block(iv(-4, -1, -7), iv(4, 0, 7), |p| if p.z > 3 { [0.88, 0.86, 0.80] } else if (p.x + p.z) % 2 == 0 { [0.30, 0.38, 0.62] } else { [0.42, 0.52, 0.74] });
            m.block(iv(-4, 1, 6), iv(4, 3, 7), |_| [0.34, 0.23, 0.15]);
        }
        Item::Minecart => {
            m.block(iv(-4, 0, -5), iv(4, 4, 5), |p| if p.y == 4 { [0.30, 0.28, 0.27] } else if (p.x + p.z) % 3 == 0 { [0.52, 0.31, 0.18] } else { [0.42, 0.36, 0.33] });
            for z in [-3, 3] {
                for x in [-5, 5] {
                    m.block(iv(x, -2, z - 1), iv(x, -1, z + 1), |_| [0.22, 0.22, 0.24]);
                }
            }
        }
        Item::Workbench => crate::craft::models::workbench(&mut m, iv(-9, -4, -5)),
        Item::Furnace => {
            crate::craft::models::furnace(&mut m, iv(-8, -4, -8));
            crate::craft::models::fire(&mut m, 0, iv(-8, -4, -8));
        }
        Item::Anvil => crate::craft::models::anvil(&mut m, iv(3, -4, 0)),
        Item::IronHook | Item::GoldHook => {
            let (c, hi) = if item == Item::GoldHook { ([0.95, 0.72, 0.18], [1.0, 0.9, 0.5]) } else { ([0.60, 0.62, 0.68], [0.88, 0.90, 0.94]) };
            m.block(iv(0, 0, -1), iv(1, 9, 0), |p| if p.x == 0 { hi } else { c });
            m.block(iv(0, 9, -1), iv(3, 11, 0), |p| if p.y == 11 { hi } else { c });
            m.block(iv(1, 10, -1), iv(2, 10, 0), |_| [0.1, 0.1, 0.12]);
            m.block(iv(-5, -2, -1), iv(1, -1, 0), |_| c);
            m.block(iv(-6, -1, -1), iv(-5, 3, 0), |p| if p.x == -6 { hi } else { c });
            m.block(iv(-4, 2, -1), iv(-4, 3, 0), |_| hi);
        }
        Item::Chest => crate::camp::models::chest(&mut m, iv(0, -3, 0)),
        Item::Support => {
            // Две стойки и балка.
            for x in [-7, 6] {
                m.block(iv(x, -6, -1), iv(x + 1, 12, 0), |p| if p.y % 6 == 0 { WOOD_DARK } else { WOOD });
            }
            m.block(iv(-7, 11, -1), iv(7, 12, 0), |_| WOOD_LIGHT);
        }
        // Гладкие модели — в `element_smooth`; клетки нужны анимации еды и обводке.
        Item::Radish => {
            m.capsule(v(0.0, 1.4, 0.0), v(0.0, 1.8, 0.0), 2.5, |_, p| if p.y < 0 { [0.96, 0.82, 0.86] } else { [0.90, 0.16, 0.36] });
            for k in -1..=1 {
                m.capsule(v(k as f32 * 0.6, 4.5, 0.0), v(k as f32 * 2.0, 8.5, 0.0), 0.7, |_, _| [0.34, 0.62, 0.22]);
            }
        }
        // Рисуются гладкие модели (`element_smooth`), это запас.
        Item::WheatSeeds | Item::RadishSeeds | Item::PalmSapling | Item::MapleSapling | Item::Compost => {
            let c = if item == Item::WheatSeeds { [0.90, 0.72, 0.36] } else { [0.62, 0.34, 0.24] };
            m.capsule(v(-1.0, 1.0, 0.0), v(1.0, 1.0, 0.0), 2.0, |_, _| c);
        }
        Item::Wheat => {
            for k in -2..=2 {
                m.block(iv(k, 0, 0), iv(k, 9, 0), |_| WICKER_DARK);
                m.block(iv(k, 10, 0), iv(k, 13, 0), |_| WICKER);
            }
        }
        Item::Flint => {
            m.capsule(v(-2.0, 1.0, 0.0), v(2.0, 4.0, 0.0), 2.2, |_, p| if (p.x + p.y) % 3 == 0 { [0.42, 0.42, 0.46] } else { [0.24, 0.24, 0.28] });
        }
        Item::Kelp => {
            m.block(iv(0, -2, 0), iv(0, 12, 0), |_| [0.26, 0.40, 0.14]);
            for k in 0..4 {
                let (y, s) = (k * 3 + 1, if k % 2 == 0 { 1 } else { -1 });
                for x in 1..=4 {
                    m.block(iv(x * s, y + x / 2, 0), iv(x * s, y + 1 + x / 2, 0), |_| [0.38, 0.52, 0.18]);
                }
            }
        }
        Item::SnailShell => {
            // Раковина-спираль в плоскости XY: витки от середины наружу, тёмные полосы по росту.
            let at = |k: usize| {
                let a = k as f32 * 0.42;
                let r = 4.4 * (-0.135 * (10.5 - a)).exp();
                (v(r * a.cos(), 4.4 + r * a.sin(), 0.0), (0.58 * r).max(0.7))
            };
            for k in 0..25 {
                let ((p0, r0), (p1, _)) = (at(k), at(k + 1));
                m.capsule(p0, p1, r0, move |_, q| {
                    if k % 4 == 3 {
                        [0.46, 0.28, 0.16]
                    } else if q.z > 0 && q.y > 4 {
                        [0.98, 0.86, 0.66]
                    } else {
                        [0.86, 0.62, 0.38]
                    }
                });
            }
        }
        Item::SilicaScale => {
            // Пластина-щиток острием вниз, края загнуты назад.
            for (y, w) in [(0, 0), (1, 1), (2, 2), (3, 3), (4, 3), (5, 4), (6, 4), (7, 3)] {
                m.block(iv(-w, y, 0), iv(w, y, 0), |p| if p.x.abs() == 2 && p.y > 1 { [0.80, 0.70, 0.50] } else if p.y >= 6 { [0.98, 0.94, 0.84] } else { [0.91, 0.84, 0.68] });
                if w >= 3 {
                    m.block(iv(-w, y, -1), iv(-w, y, -1), |_| [0.72, 0.62, 0.44]);
                    m.block(iv(w, y, -1), iv(w, y, -1), |_| [0.72, 0.62, 0.44]);
                }
            }
        }
        Item::Element(n) => element_vox::build(&mut m, n),
        Item::Slag => {
            m.capsule(v(-0.8, 1.6, 0.0), v(0.9, 1.8, 0.4), 2.0, |_, p| if (p.x + p.z).rem_euclid(3) == 0 { [0.30, 0.28, 0.27] } else { [0.18, 0.17, 0.17] });
        }
        Item::Irradiator => {
            m.block(iv(-4, 0, -3), iv(4, 6, 3), |p| if p.z == 3 && (1..=3).contains(&p.y) && p.x != 0 { [0.10, 0.10, 0.10] } else { [0.88, 0.82, 0.66] });
            m.block(iv(-2, 7, -1), iv(2, 9, 1), |p| if p.z == 1 { [0.20, 0.85, 0.40] } else { [0.88, 0.82, 0.66] });
        }
        Item::TradingMachine => {
            m.block(iv(-3, 0, -2), iv(3, 9, 2), |p| {
                if p.z == 2 && (5..=8).contains(&p.y) && p.x.abs() <= 2 { [0.20, 0.85, 0.40] } else if p.z == 2 && p.y == 2 && p.x < 1 { [0.10, 0.10, 0.10] } else { [0.88, 0.82, 0.66] }
            });
            m.block(iv(-2, 10, -1), iv(2, 10, 0), |_| [0.30, 1.0, 0.50]);
        }
        Item::RecordPlayer => {
            const W: Rgb = [0.46, 0.27, 0.15];
            const G: Rgb = [0.96, 0.74, 0.28];
            m.block(iv(-4, 0, -4), iv(4, 3, 4), |p| if p.y == 3 && p.x.abs() + p.z.abs() < 6 { [0.08, 0.08, 0.09] } else if p.y == 0 { [0.28, 0.16, 0.09] } else { W });
            m.capsule(v(3.0, 4.0, -3.0), v(1.0, 8.0, -2.0), 0.9, |_, _| G);
            m.capsule(v(1.0, 8.5, -1.5), v(-1.0, 10.0, 1.0), 2.4, |_, _| G);
        }
        Item::Record(n) => {
            let lab = crate::records::label(n);
            let rim = crate::records::rim(n);
            let groove = crate::structures::geo::shade(rim, if rim.iter().sum::<f32>() < 0.5 { 2.2 } else { 0.75 });
            m.block(iv(-5, 0, -5), iv(5, 0, 5), |p| {
                let d = p.x * p.x + p.z * p.z;
                if d <= 1 { lab[0] } else if d <= 4 { lab[1] } else if d <= 8 { lab[2] } else if d % 6 == 0 { groove } else { rim }
            });
            let keep = m.retain(|p| p.y != 0 || p.x * p.x + p.z * p.z <= 27);
            m = keep;
        }
        Item::Noob => {
            // Нуб: жёлтые голова и руки, синий торс, зелёные ноги, лицо спереди (−Z).
            const NSKIN: Rgb = [0.96, 0.80, 0.19];
            const NTORSO: Rgb = [0.0, 0.33, 0.75];
            const NLEGS: Rgb = [0.0, 0.65, 0.31];
            const NFACE: Rgb = [0.08, 0.07, 0.06];
            m.block(iv(-5, 0, -2), iv(-1, 9, 2), |_| NLEGS);
            m.block(iv(0, 0, -2), iv(4, 9, 2), |_| NLEGS);
            m.block(iv(-5, 10, -2), iv(4, 19, 2), |_| NTORSO);
            m.block(iv(-10, 10, -2), iv(-6, 19, 2), |_| NSKIN);
            m.block(iv(5, 10, -2), iv(9, 19, 2), |_| NSKIN);
            m.block(iv(-3, 20, -3), iv(2, 25, 2), |p| {
                let eye = p.z == -3 && (p.x == -2 || p.x == 1) && (23..=24).contains(&p.y);
                let smile = p.z == -3 && ((p.y == 21 && (-1..=0).contains(&p.x)) || (p.y == 22 && (p.x == -2 || p.x == 1)));
                if eye || smile { NFACE } else { NSKIN }
            });
        }
        Item::Picture => {
            // Картина: тонкая рамка, внутри светлый холст с красной кепкой и синими волосами.
            m.block(iv(-6, 0, -1), iv(5, 13, 0), |p| {
                let edge = p.x <= -5 || p.x >= 4 || p.y <= 1 || p.y >= 12;
                if edge {
                    if p.y >= 12 { [0.86, 0.60, 0.26] } else { [0.62, 0.38, 0.14] }
                } else if p.z == -1 && (7..=9).contains(&p.y) && (-2..=2).contains(&p.x) {
                    [0.86, 0.12, 0.16]
                } else if p.z == -1 && (5..=6).contains(&p.y) && (-3..=0).contains(&p.x) {
                    [0.20, 0.70, 0.95]
                } else {
                    [0.96, 0.93, 0.86]
                }
            });
        }
        // Настоящие модели — гладкие (`element_smooth`), здесь запасные клетки.
        Item::Projector => m.block(iv(-3, 0, -3), iv(3, 2, 3), |p| if p.y == 2 && p.x.abs() < 2 && p.z.abs() < 2 { [0.16, 0.95, 0.38] } else { [0.10, 0.11, 0.13] }),
        Item::SeaHeart | Item::SeaEye => m.capsule(v(0.0, 3.0, 0.0), v(0.0, 3.0, 0.0), 3.4, |_, _| if item == Item::SeaEye { [1.0, 0.66, 0.2] } else { [0.2, 0.9, 0.85] }),
        Item::Coin => {
            m.capsule(v(0.0, 2.0, 0.0), v(0.0, 2.0, 0.0), 1.6, |_, p| if p.y > 2 { [1.0, 0.86, 0.42] } else { [0.86, 0.64, 0.22] });
        }
        Item::Pearl => {
            m.capsule(v(0.0, 2.0, 0.0), v(0.0, 2.0, 0.0), 2.4, |_, p| if p.y > 2 { [0.98, 0.96, 1.0] } else { [0.86, 0.80, 0.90] });
        }
        Item::Bread => {
            m.block(iv(-5, 0, -3), iv(4, 3, 2), |p| if p.y == 3 { [0.86, 0.58, 0.28] } else { [0.74, 0.46, 0.20] });
        }
        Item::IronIngot | Item::GoldIngot => {
            let (c, top) = if item == Item::GoldIngot {
                ([0.95, 0.72, 0.18], [1.0, 0.9, 0.5])
            } else {
                ([0.62, 0.64, 0.68], [0.85, 0.87, 0.9])
            };
            m.block(iv(-5, 0, -2), iv(4, 3, 2), |p| if p.y == 3 { top } else { c });
        }
        Item::Ore(o) => {
            use crate::camp::ore::Mineral as M;
            let c = o.color();
            let light = [(c[0] * 1.35).min(1.0), (c[1] * 1.35).min(1.0), (c[2] * 1.35).min(1.0)];
            let dark = [c[0] * 0.6, c[1] * 0.6, c[2] * 0.6];
            match o {
                M::Galena => {
                    // Кубы лесенкой: верх светлый, рёбра блестят.
                    for (a, s) in [(iv(-3, 0, -3), 5), (iv(1, 0, -1), 3), (iv(-1, 0, 1), 3), (iv(-2, 4, -2), 3)] {
                        m.block(a, a + IVec3::splat(s), move |p| if p.y == a.y + s { light } else if p.x == a.x || p.z == a.z + s { c } else { dark });
                    }
                    return m;
                }
                M::Aragonite => {
                    for k in 0..16 {
                        let f = (k as f32 + 0.5) / 16.0;
                        let (lean, a) = (f.sqrt() * 1.4, k as f32 * 2.4);
                        let d = v(a.cos() * lean.sin(), lean.cos(), a.sin() * lean.sin());
                        m.capsule(v(0.0, 1.0, 0.0), v(0.0, 1.0, 0.0) + d * (7.0 - 2.0 * f), 0.55, |t, _| if t > 0.6 { [1.0, 0.95, 0.9] } else if k % 3 == 0 { light } else { c });
                    }
                    return m;
                }
                M::Torbernite => {
                    for (k, (x, z, w)) in [(0, 0, 4), (1, -1, 3), (-1, 0, 4), (0, 1, 3), (1, 0, 2)].into_iter().enumerate() {
                        let y = k as i32 * 2;
                        m.block(iv(x - w, y, z - w), iv(x + w, y, z + w), |_| if k % 2 == 0 { c } else { light });
                        m.block(iv(x - w + 1, y + 1, z - w + 1), iv(x + w - 1, y + 1, z + w - 1), |_| dark);
                    }
                    return m;
                }
                M::Scheelite => {
                    for (at, r) in [(iv(-1, 5, 0), 4i32), (iv(4, 2, 1), 2), (iv(-3, 2, 3), 2)] {
                        let h = r + r / 2;
                        for y in -h..=h {

                            let w = r - y.abs() * r / h;
                            m.block(at + iv(-w, y, -w), at + iv(w, y, w), |p| if (p.x - at.x) + (p.z - at.z) < 0 && y >= 0 { light } else if y < 0 { dark } else { c });
                        }
                    }
                    return m;
                }
                _ => {}
            }
            for (p, r) in [(v(0.0, 1.5, 0.0), 2.6), (v(1.6, 2.8, -0.8), 1.8), (v(-1.3, 2.9, 1.0), 1.6)] {
                m.capsule(p, p, r, |_, q| if (q.x + q.y * 2 + q.z).rem_euclid(4) == 0 { light } else { c });
            }
        }
    }
    if item.upgradable() {
        if let Some(base) = Material::of(parts[BLADE]).tint() {
            m.recolor(|p, c| if is_steel(c) { top_pattern(parts[BLADE], p, c).unwrap_or_else(|| recolor(c, base)) } else { c });
        }
        // Рукоять — только место хвата, палка остаётся деревянной.
        if parts[HANDLE] > 0 {
            let base = part_color(parts[HANDLE]);
            // Панцирь улитки: косые тёмные завитки по хвату, как полосы на раковине.
            let shell = Material::of(parts[HANDLE]) == Material::SnailShell;
            m.recolor(|p, c| {
                let grip = c == LEATHER || c == LEATHER_DARK;
                let stick = (-5..=3).contains(&p.y) && (c == WOOD || c == WOOD_LIGHT || c == WOOD_DARK) && p.z >= -2;
                if !(grip || stick) {
                    c
                } else if shell && (p.y * 2 + p.x - p.z).rem_euclid(5) == 0 {
                    [0.46, 0.28, 0.16]
                } else {
                    recolor(c.map(|v| v * 0.6 + 0.35), base)
                }
            });
        }
        if item == Item::Shovel && made_shaft(parts) {
            shovel_shaft(&mut m, parts);
        }
    } else if item == Item::FishingRod {
        tint_rod(&mut m, parts);
    }
    // Обводка по силуэту: у плоских инструментов — в их плоскости (меч лежит в XY, остальные в YZ).
    match item {
        Item::Pickaxe | Item::Hammer | Item::Axe | Item::Scythe => m.outline(IVec3::X),
        Item::Shovel => m.outline(IVec3::Z),
        Item::Sword => m.outline(IVec3::Z),
        _ => {}
    }
    m
}

fn pickaxe(m: &mut Vox) {
    handle(m, -12, 19);
    // Гнездо головы с золотыми кольцами.
    m.block(iv(-2, 17, -2), iv(1, 22, 1), |p| {
        if p.y == 17 || p.y == 22 {
            GOLD
        } else {
            STEEL_DARK
        }
    });
    // Две изогнутые лопасти, к кончикам тоньше и светлее, нижний ряд — кромка.
    for dir in [-1i32, 1] {
        for u in 2..=12 {
            let f = u as f32 / 12.0;
            let mid = 20.0 - 5.0 * f * f;
            let half = 2.0 * (1.0 - f) + 0.6;
            let (lo, hi) = ((mid - half).round() as i32, (mid + half).round() as i32);
            for y in lo..=hi {
                let c = if y == lo { STEEL_EDGE } else { steel_at(f) };
                for x in -1..=0 {
                    m.set(iv(x, y, dir * u - (dir < 0) as i32), c);
                }
            }
        }
    }
}

/// Лопата: прямая рукоять с Т-ручкой внизу, кольцо и ковш продолжением рукояти вверх.
/// Ковш в плоскости XY (широкий по X), края загнуты назад (+Z) — вогнутая сторона вперёд (−Z).
fn shovel(m: &mut Vox) {
    handle(m, -14, 18);
    // Т-ручка.
    m.block(iv(-4, -16, -1), iv(3, -15, 0), |p| if p.x.abs() <= 1 { WOOD_DARK } else { WOOD });
    // Кольцо-гнездо.
    m.block(iv(-2, 17, -2), iv(1, 20, 1), |p| if p.y == 17 { GOLD } else { STEEL_DARK });
    for y in 21..=36 {
        let f = (y - 21) as f32 / 15.0;
        // Ширина: ровно, к концу сужается в тупое остриё.
        let half = if f < 0.7 { 5.0 } else { 5.0 - (f - 0.7) / 0.3 * 3.5 };
        let half = half.round() as i32;
        for x in -half..half {
            let side = x == -half || x == half - 1;
            let z = if side { 1 } else { 0 };
            let c = if y >= 35 || side && f > 0.6 {
                STEEL_EDGE
            } else {
                steel_at(0.35 + f * 0.5)
            };
            m.set(iv(x, y, z), c);
            if side {
                m.set(iv(x, y, 0), c);
            }
        }
    }
}

/// Точёная рукоять вместо палки (Update 6.2, этап 5): у лопаты с перекованной рукоятью и у лопат
/// с тремя верхними лезвиями. Обычная лопата с деревянной рукоятью остаётся прежней.
fn made_shaft(parts: [u8; 3]) -> bool {
    use crate::inventory::mods::{BLADE, HANDLE, Material};
    parts[HANDLE] > 0 || matches!(Material::of(parts[BLADE]), Material::Tanzanite | Material::Benitoite | Material::Painite)
}

/// Рукоять лопаты фабричного вида: гладкое лакированное древко, муфты, рифлёный хват и D-образная ручка
/// из материала рукояти (у деревянной — из тёмной стали с кожей).
fn shovel_shaft(m: &mut Vox, parts: [u8; 3]) {
    use crate::inventory::mods::{HANDLE, Material, recolor, top_pattern};
    const LACQUER: [Rgb; 3] = [[0.62, 0.34, 0.16], [0.46, 0.24, 0.11], [0.33, 0.16, 0.08]];
    let level = parts[HANDLE];
    let plain = level == 0;
    let shell = Material::of(level) == Material::SnailShell;
    // `l` — светлота клетки материала.
    let mat = |p: IVec3, l: f32| -> Rgb {
        if plain {
            [0.42 * l + 0.04, 0.44 * l + 0.04, 0.50 * l + 0.04]
        } else if shell && (p.y * 2 + p.x - p.z).rem_euclid(5) == 0 {
            [0.46, 0.28, 0.16]
        } else {
            top_pattern(level, p, [l.min(0.9); 3]).unwrap_or_else(|| recolor([l; 3], part_color(level)))
        }
    };
    *m = m.retain(|p| p.y > 15);
    // Древко: ровный блик по одному ребру, тень по другому — без сучков и волокон.
    m.block(iv(-1, -11, -1), iv(0, 15, 0), |p| LACQUER[(p.x + 1 + p.z + 1) as usize]);
    // Муфта у ковша и две тонкие вокруг хвата.
    m.block(iv(-2, 11, -2), iv(1, 15, 1), |p| mat(p, if p.y == 11 || p.y == 15 { 0.92 } else { 0.55 }));
    for y in [-7, 5] {
        m.block(iv(-2, y, -2), iv(1, y, 1), |p| mat(p, 0.85));
    }
    // Хват: поперечные рёбра.
    m.block(iv(-1, -6, -1), iv(0, 4, 0), |p| match (plain, p.y.rem_euclid(2) == 0) {
        (true, true) => LEATHER_DARK,
        (true, false) => LEATHER,
        (false, rib) => mat(p, if rib { 0.42 } else { 0.72 }),
    });
    // D-ручка: развилка, две дужки и перекладина.
    m.block(iv(-2, -12, -1), iv(1, -11, 0), |p| mat(p, 0.6));
    for (y, x) in [(-13, 2), (-14, 3), (-15, 4), (-16, 4), (-17, 4)] {
        for x in [-x - 1, -x, x - 1, x] {
            m.block(iv(x, y, -1), iv(x, y, 0), |p| mat(p, 0.6));
        }
    }
    m.block(iv(-5, -19, -1), iv(4, -18, 0), |p| match p.x {
        -5 | 4 => mat(p, 0.85),
        _ if (p.x + 20) % 3 == 0 => LACQUER[2],
        _ => LACQUER[(p.z + 1) as usize],
    });
}

/// Посох земли: длинное древко, кольцо, развилка и земляной камень с зелёными прожилками.
fn staff(m: &mut Vox) {
    handle(m, -14, 30);
    ring(m, 28, GOLD);
    // Развилка держит камень с двух сторон.
    for x in [-2, 1] {
        m.block(iv(x, 30, -1), iv(x, 35, 0), |p| if p.y >= 34 { WOOD_LIGHT } else { WOOD_DARK });
    }
    m.capsule(v(0.0, 34.0, 0.0), v(0.0, 36.0, 0.0), 2.3, |_, q| {
        if (q.x + q.y * 2 + q.z).rem_euclid(4) == 0 { EARTH_GLOW } else if q.y > 35 { EARTH_LIGHT } else { EARTH }
    });
}

/// Молот проходчика: длинная рукоять, тяжёлый стальной боёк поперёк (вперёд и назад),
/// светлые бьющие торцы, золотое кольцо.
fn hammer(m: &mut Vox) {
    handle(m, -13, 20);
    m.block(iv(-2, 17, -2), iv(1, 17, 1), |_| GOLD);
    m.block(iv(-3, 18, -7), iv(2, 24, 6), |p| {
        if p.z == -7 || p.z == 6 {
            STEEL_EDGE
        } else if p.y == 24 || p.x == 2 {
            STEEL
        } else if p.y == 18 || p.x == -3 {
            STEEL_DARK
        } else {
            steel_at(0.45)
        }
    });
}

fn axe(m: &mut Vox) {
    handle(m, -13, 22);
    m.block(iv(-2, 16, -2), iv(1, 22, 1), |p| {
        if p.y == 16 { GOLD } else { STEEL_DARK }
    });
    // Обух сзади.
    m.block(iv(-1, 18, 2), iv(0, 21, 3), |_| STEEL_DARK);
    // Бородатое лезвие вперёд: расширяется книзу, кромка светлая.
    for d in 1..=8 {
        let z = -2 - d;
        let top = 22 + (d as f32 * 0.25) as i32;
        let bottom = 17 - (d as f32 * d as f32 * 0.09) as i32;
        for y in bottom..=top {
            let c = if d >= 7 {
                STEEL_EDGE
            } else {
                steel_at(d as f32 / 8.0)
            };
            for x in -1..=0 {
                m.set(iv(x, y, z), c);
            }
        }
    }
}

fn scythe(m: &mut Vox) {
    m.block(iv(-1, -26, -1), iv(0, 24, 0), |p| {
        if p.y.rem_euclid(5) == 0 {
            WOOD_LIGHT
        } else {
            WOOD
        }
    });
    wrap(m, -4, 3);
    // Боковая ручка.
    m.block(iv(-1, -12, -6), iv(0, -11, -2), |_| WOOD_DARK);
    m.block(iv(-1, -12, -7), iv(0, -11, -7), |_| GOLD);
    ring(m, 23, GOLD);
    // Серп торчит от рукояти вперёд (−Z): спинка сверху, острая кромка снизу, к концу загибается вниз.
    // Удар вперёд-вниз идёт кромкой.
    for u in 1..=26 {
        let f = u as f32 / 26.0;
        let spine = (24.0 - 7.0 * f * f).round() as i32;
        let h = (4.0 * (1.0 - f) + 1.0).round() as i32;
        for y in spine - h..=spine {
            let c = if y == spine - h {
                STEEL_EDGE
            } else if y == spine {
                STEEL_DARK
            } else {
                STEEL
            };
            for x in -1..=0 {
                m.set(iv(x, y, -u), c);
            }
        }
    }
}

fn sword(m: &mut Vox) {
    // Навершие с камнем, рукоять в коже.
    m.block(iv(-2, -10, -2), iv(1, -8, 1), |_| GOLD);
    m.set(iv(0, -9, -3), GEM);
    m.set(iv(-1, -9, 2), GEM);
    wrap(m, -7, 2);
    // Гарда с загнутыми к клинку концами и камнем.
    m.block(iv(-6, 3, -1), iv(5, 4, 0), |_| GOLD);
    m.block(iv(-6, 5, -1), iv(-6, 5, 0), |_| GOLD_DARK);
    m.block(iv(5, 5, -1), iv(5, 5, 0), |_| GOLD_DARK);
    m.set(iv(-1, 4, -2), GEM);
    m.set(iv(0, 4, 1), GEM);
    // Клинок плашмя в XY: светлые кромки, тёмный дол, к острию сужается.
    for y in 5..=32 {
        let w = if y < 27 { 2 } else { (2 - (y - 27) / 2).max(0) };
        for x in -w..w.max(1) {
            let c = if x == -w || x == w - 1 {
                STEEL_EDGE
            } else if y < 26 {
                STEEL_DARK
            } else {
                STEEL
            };
            m.set(iv(x, y, -1), c);
            m.set(iv(x, y, 0), c);
        }
    }
}

/// Границы звеньев удилища по высоте (клетки): снизу вверх, у каждого звена точка изгиба внизу.
pub const ROD_BANDS: [i32; 6] = [5, 14, 24, 33, 42, 51];
/// Ось катушки (клетки): ручка крутится вокруг оси X через эту точку.
pub const REEL_AXIS: Vec3 = Vec3::new(4.0, -1.5, 0.0);

/// Удочка по частям для изгиба: основа (рукоять и катушка), ручка катушки (вершины от оси
/// катушки) и 5 звеньев удилища (вершины от низа своего звена).
pub fn rod_parts(parts: [u8; 3]) -> (Mesh, Mesh, Vec<Mesh>) {
    let mut m = Vox::default();
    rod(&mut m);
    tint_rod(&mut m, parts);
    let mesh = |v: Vox, offset: Vec3| {
        let mut b = Builder::default();
        v.build(&mut b, VS, offset, 0.08);
        b.build()
    };
    let crank = |p: IVec3| p.x >= 4;
    let base = mesh(m.retain(|p| p.y < ROD_BANDS[0] && !crank(p)), Vec3::ZERO);
    let handle = mesh(m.retain(crank), -REEL_AXIS * VS);
    let segs = ROD_BANDS
        .windows(2)
        .map(|w| mesh(m.retain(|p| p.y >= w[0] && p.y < w[1] && !crank(p)), Vec3::new(0.0, -(w[0] as f32) * VS, 0.0)))
        .collect();
    (base, handle, segs)
}

/// Цвет части из материала (железо — сталь).
fn part_color(level: u8) -> Rgb {
    crate::inventory::mods::Material::of(level).tint().unwrap_or([0.66, 0.70, 0.76])
}

/// Камень выше золота (пирит … пейнит): у удочки свой вид, как у топовых инструментов.
fn rod_gem(level: u8) -> bool {
    use crate::inventory::mods::Material;
    let m = Material::of(level);
    level > 0 && m.blade_ok() && m.rank() > Material::Gold.rank()
}

/// Ствол и вставки (кольца) удочки — цвета своего материала. Выше золота (пользователь 2026-12-18:
/// «текстуру другую и вид, как у инструментов»): ствол гранёный, у бенитоита и пейнита их рисунок со
/// свечением; у танзанита и выше у основания друза; крюк выше золота — кристалл-навершие рукояти.
fn tint_rod(m: &mut Vox, parts: [u8; 3]) {
    use crate::inventory::mods::{HOOK, INSERT, Material, SHAFT, recolor, top_pattern};
    let (shaft, insert, hook) = (parts[SHAFT], parts[INSERT], parts[HOOK]);
    let paint = |l: u8, p: IVec3, c: Rgb| top_pattern(l, p, c).unwrap_or_else(|| recolor(c, part_color(l)));
    let gem = rod_gem(shaft);
    m.recolor(|p, c| {
        if shaft > 0 && c == WOOD_LIGHT && p.y >= 5 {
            if gem {
                // Косые светлые грани по спирали вокруг ствола.
                let facet = (p.y + 2 * p.x - p.z).rem_euclid(4) == 0;
                paint(shaft, p, if facet { [0.95; 3] } else { [0.7; 3] })
            } else {
                recolor([0.7; 3], part_color(shaft))
            }
        } else if insert > 0 && c == GOLD {
            part_color(insert)
        } else {
            c
        }
    });
    if gem && tool_shapes::own_shape(Material::of(shaft)) {
        // Друза у основания ствола: четыре косых кристалла вверх-наружу.
        for (x, y, z, dx, dz) in [(1, 6, 0, 1, 0), (-2, 7, -1, -1, 0), (0, 8, 1, 0, 1), (-1, 9, -2, 0, -1)] {
            for k in 0..3 {
                let p = iv(x + dx * k, y + k, z + dz * k);
                m.set(p, paint(shaft, p, if k == 2 { [0.98; 3] } else { [0.62; 3] }));
            }
        }
    }
    if rod_gem(hook) {
        // Тёмный торец рукояти становится камнем крюка, под ним остриё.
        for (y, r) in [(-10, 2), (-11, 2), (-12, 1), (-13, 1)] {
            m.block(iv(-r, y, -r), iv(r - 1, y, r - 1), |p| {
                let light = y == -13 || p.x + p.z < -1;
                paint(hook, p, if light { [0.95; 3] } else { [0.6; 3] })
            });
        }
    }
}

fn rod(m: &mut Vox) {
    // Пробковая рукоять с крапинками, резиновый торец.
    m.block(iv(-1, -9, -1), iv(0, 3, 0), |p| {
        if (p.y * 7 + p.x * 3 + p.z).rem_euclid(5) == 0 {
            [0.70, 0.52, 0.32]
        } else {
            [0.88, 0.70, 0.48]
        }
    });
    ring(m, -10, [0.18, 0.16, 0.18]);
    ring(m, 4, GOLD);
    // Удилище: снизу толще, к кончику в одну клетку.
    m.block(iv(-1, 5, -1), iv(0, 24, 0), |_| WOOD_LIGHT);
    m.block(iv(-1, 25, -1), iv(-1, 50, -1), |_| WOOD_LIGHT);
    for g in [14, 26, 36, 44, 50] {
        m.set(iv(if g < 25 { 1 } else { 0 }, g, -1), GOLD);
    }
    // Катушка с ручкой и красной шишечкой.
    m.block(iv(1, -3, -2), iv(3, -1, 1), |p| {
        if p.x == 2 {
            [0.95, 0.97, 1.0]
        } else {
            STEEL_DARK
        }
    });
    m.block(iv(4, -2, 1), iv(4, -2, 2), |_| STEEL);
    m.set(iv(5, -2, 2), [0.95, 0.22, 0.20]);
}

/// Длина модели рыбы в клетках (от хвоста до носа), вдоль +Y.
pub const FISH_CELLS: f32 = 26.0;

/// Рыба: хвост внизу у кулака, нос вверх (+Y), спина в +X, бока смотрят в ±Z.
fn fish(m: &mut Vox, s: crate::fishing::species::Species) {
    use crate::fishing::species::Body as B;
    let info = s.info();
    if s.animal() || info.body == B::Seahorse {
        return sea_animal(m, s);
    }
    let [back, belly, fin, mark] = info.colors.map(crate::fishing::species::vivid);
    let len = FISH_CELLS as i32;
    let tail = 6;
    // Половина высоты тела по доле длины t (0 — у хвоста, 1 — нос).
    let (h_max, nose) = match info.body {
        B::Slim => (4.5, 0),
        B::Tall => (7.5, 0),
        B::Round => (8.0, 0),
        B::Sword => (4.0, 7),
        B::Flat => (10.0, 0),
        B::Eel => (2.2, 0),
        _ => (5.0, 0),
    };
    let body_end = len - nose;
    for y in tail..body_end {
        let t = (y - tail) as f32 / (body_end - tail) as f32;
        let prof = match info.body {
            B::Round => (1.0 - (2.0 * t - 1.0).powi(2)).max(0.0).sqrt(),
            B::Eel => 1.0 - 0.3 * (1.0 - t),
            _ => (t * std::f32::consts::PI).sin().max(0.0).powf(0.7) * (0.6 + 0.4 * t),
        };
        let h = (h_max * prof).max(1.0);
        // Толщина: скат плоский, круглый иглобрюх толстый.
        let w = match info.body {
            B::Flat => 1,
            B::Round => (h * 0.6).max(1.0) as i32,
            _ => (h * 0.35).max(1.0) as i32,
        };
        let hi = h.round() as i32;
        for x in -hi..=hi {
            for z in -w..w {
                let up = x as f32 / h;
                let mut c = if up > 0.25 {
                    back
                } else if up < -0.3 {
                    belly
                } else {
                    super::geo::mix(back, belly, 0.5)
                };
                if info.stripes && (y / 3) % 2 == 0 && up > -0.5 {
                    c = mark;
                }
                // Крапинки и пятна узора у тех, у кого нет полос.
                if !info.stripes && (x * 5 + y * 3 + z).rem_euclid(11) == 0 && up > 0.0 {
                    c = mark;
                }
                m.set(iv(x, y, z), c);
            }
        }
        // Спинной плавник посередине тела, у ската — «крылья» уже есть.
        if (0.3..0.7).contains(&t) && info.body != B::Flat {
            let top = hi + 1 + (2.0 * (1.0 - (2.0 * t - 1.0).abs())) as i32;
            for x in hi + 1..=top {
                m.set(iv(x, y, -1), fin);
            }
        }
        // Брюшной плавник.
        if (0.45..0.6).contains(&t) && info.body != B::Flat {
            m.set(iv(-hi - 1, y, -1), fin);
        }
    }
    // Нос-меч.
    for y in body_end..len {
        m.set(iv(0, y, -1), mark);
    }
    // Глаз с бликом с обеих сторон.
    let ey = body_end - 3;
    let ex = ((h_max * 0.25) as i32).max(1);
    let wz = |y: i32| {
        (-6..6).filter(|z| m.has(iv(ex, y, *z))).min().unwrap_or(-1) - 1
    };
    let (zf, zb) = (wz(ey), -wz(ey) - 1);
    for z in [zf, zb] {
        m.set(iv(ex, ey, z), [0.05, 0.05, 0.08]);
        m.set(iv(ex + 1, ey, z), [1.0, 1.0, 1.0]);
    }
    // Хвост: раздвоенный веер (у угря короткий).
    let spread = if info.body == B::Eel { 0.45 } else { 1.1 };
    for y in 0..tail {
        let k = ((tail - y) as f32 * spread) as i32 + 1;
        for x in -k..=k {
            if y < 2 && x.abs() < k / 2 && info.body != B::Eel {
                continue;
            }
            m.set(iv(x, y, -1), fin);
        }
    }
}

/// Морские животные и конёк в тех же осях, что рыба: перёд +Y, спина +X, низ у x = 0.
fn sea_animal(m: &mut Vox, s: crate::fishing::species::Species) {
    use crate::fishing::species::Body as B;
    let info = s.info();
    let [back, belly, fin, mark] = info.colors.map(crate::fishing::species::vivid);
    const EYE: Rgb = [0.05, 0.05, 0.08];
    // Полосы поперёк тела каждые 2 клетки.
    let band = move |p: IVec3| if info.stripes && (p.y / 2) % 2 == 0 { mark } else if p.x <= 0 { belly } else { back };
    // Пара глаз на стебельках.
    let eyes = |m: &mut Vox, x: i32, y: i32, z: i32| {
        for k in [-z - 1, z] {
            m.block(iv(x, y, k), iv(x + 1, y, k), |_| back);
            m.set(iv(x + 2, y, k), EYE);
        }
    };
    match info.body {
        B::Urchin => {
            m.capsule(v(4.5, 13.0, 0.0), v(4.5, 13.0, 0.0), 5.0, |_, p| if (p.x + p.y * 3 + p.z * 5).rem_euclid(5) == 0 { belly } else { back });
            for k in 0..40 {
                // Иглы равномерно по сфере (спираль Фибоначчи).
                let up = 1.0 - (k as f32 + 0.5) / 20.0;
                let (r, a) = ((1.0 - up * up).sqrt(), k as f32 * 2.399_963);
                let d = v(up, r * a.cos(), r * a.sin());
                m.capsule(v(4.5, 13.0, 0.0) + d * 4.0, v(4.5, 13.0, 0.0) + d * 11.0, 0.8, |t, _| if t > 0.75 { fin } else { mark });
            }
        }
        B::Star => {
            for k in 0..5 {
                let a = k as f32 / 5.0 * std::f32::consts::TAU;
                let tip = v(0.5, 13.0 + a.cos() * 11.0, a.sin() * 11.0);
                for q in 0..=10 {
                    let t = q as f32 / 10.0;
                    let at = v(1.0, 13.0, 0.0).lerp(tip, t);
                    m.capsule(at, at, 2.8 - 1.7 * t, |_, p| if p.x >= 2 && (p.y * 2 + p.z * 3).rem_euclid(5) == 0 { mark } else if p.x < 0 { belly } else { back });
                }
            }
        }
        B::Shrimp => {
            // Дуга тела: хвост вниз, голова вперёд.
            let arc = |t: f32| v(1.5 + 5.5 * (t * 3.0).sin(), 3.0 + 18.0 * t, 0.0);
            for k in 0..20 {
                let t = k as f32 / 19.0;
                m.capsule(arc(t), arc(t), 1.2 + 1.6 * t, |_, p| band(p));
            }
            m.block(iv(-1, 0, -4), iv(0, 3, 3), |_| fin);
            for k in 0..5 {
                for z in [-2, 1] {
                    // До самого тела: оно выгнуто дугой, и короткие ножки висели рядом.
                    let body = arc((8.0 + k as f32 * 2.0 - 3.0) / 18.0).x as i32;
                    m.block(iv(0, 8 + k * 2, z), iv(body, 8 + k * 2, z), |_| fin);
                }
            }
            for z in [-2.0, 1.0] {
                m.capsule(v(4.0, 21.0, z), v(10.0, 27.0, z * 3.0), 0.5, |_, _| fin);
            }
            eyes(m, 4, 22, 1);
        }
        B::Shell => {
            // Две створки веером.
            for y in 3..=20 {
                let t = (y - 3) as f32 / 17.0;
                let w = (8.0 * (t * 2.6).sin().max(0.15)).round() as i32;
                let hgt = (4.0 * (t * 3.0).sin().max(0.1)).round() as i32;
                for z in -w..w {
                    let k = 1.0 - (z as f32 / (w as f32 + 0.5)).powi(2);
                    let top = (hgt as f32 * k).round() as i32;
                    for x in 0..=top {
                        let rib = if info.stripes && (z * 10 / (w + 1)).rem_euclid(4) == 0 { mark } else { back };
                        m.set(iv(x + 1, y, z), if x == 0 { belly } else { rib });
                        m.set(iv(-x, y, z), if x == 0 { belly } else { rib });
                    }
                }
            }
        }
        B::Crab => {
            for q in -4..=4 {
                let at = v(4.0, 12.0, q as f32);
                m.capsule(at, at, 4.0 - (q as f32).abs() * 0.25, |_, p| if p.x < 3 { belly } else if (p.y * 3 + p.z * 5).rem_euclid(11) == 0 { mark } else { back });
            }
            for side in [-1.0f32, 1.0] {
                for k in 0..4 {
                    let y = 8.0 + k as f32 * 2.2;
                    // Начало — под панцирем, иначе крайние ножки висят отдельно.
                    m.capsule(v(3.5, 10.5 + k as f32 * 1.1, side * 4.0), v(5.0, y + (k as f32 - 1.5) * 1.2, side * 10.0), 0.8, |_, _| fin);
                    m.capsule(v(5.0, y + (k as f32 - 1.5) * 1.2, side * 10.0), v(0.0, y + (k as f32 - 1.5) * 2.0, side * 12.5), 0.6, |_, _| mark);
                }
                // Клешни вперёд.
                m.capsule(v(3.5, 15.0, side * 6.0), v(4.0, 19.0, side * 8.0), 1.2, |_, _| fin);
                m.capsule(v(4.5, 20.0, side * 7.5), v(5.0, 23.0, side * 6.0), 1.9, |_, _| back);
                m.capsule(v(4.0, 23.0, side * 7.5), v(4.0, 26.0, side * 6.5), 0.8, |_, _| mark);
                m.capsule(v(5.0, 23.0, side * 5.0), v(5.0, 26.0, side * 4.5), 0.8, |_, _| mark);
            }
            eyes(m, 6, 16, 1);
        }
        B::Hermit => {
            // Спираль раковины кольцами.
            for k in 0..60 {
                let t = k as f32 / 59.0;
                let (a, r) = (t * 8.0 + 1.0, 5.0 * t);
                let at = v(6.5 + a.sin() * r, 10.0 - a.cos() * r, 0.0);
                m.capsule(at, at, 1.2 + 2.6 * t, |_, p| if info.stripes && (k / 4) % 2 == 0 { mark } else if p.x < 4 { belly } else { back });
            }
            if s == crate::fishing::species::Species::Nautilus {
                for z in [-3.0, -1.0, 1.0, 3.0] {
                    m.capsule(v(4.0, 15.0, z * 0.6), v(2.5, 25.0, z * 1.4), 0.7, |_, _| fin);
                }
                m.set(iv(6, 16, -4), EYE);
                m.set(iv(6, 16, 3), EYE);
            } else {
                m.capsule(v(2.5, 14.0, 0.0), v(3.0, 20.0, 0.0), 2.4, |_, _| fin);
                for side in [-1.0f32, 1.0] {
                    for k in 0..3 {
                        m.capsule(v(2.5, 14.0 + k as f32 * 2.0, side * 2.0), v(0.0, 15.0 + k as f32 * 3.0, side * 7.0), 0.7, |_, _| fin);
                    }
                    m.capsule(v(2.5, 20.0, side * 2.5), v(3.0, 25.0, side * 3.5), 1.4, |_, _| fin);
                }
                eyes(m, 5, 20, 1);
            }
        }
        B::Lobster => {
            m.capsule(v(3.5, 10.0, 0.0), v(3.5, 17.0, 0.0), 3.2, |_, p| if p.x < 2 { belly } else { back });
            for k in 0..5 {
                m.capsule(v(2.8, 2.5 + k as f32 * 1.8, 0.0), v(2.8, 2.5 + k as f32 * 1.8, 0.0), 1.8 + 0.25 * k as f32, |_, p| band(p));
            }
            m.block(iv(1, 0, -4), iv(2, 1, 3), |_| fin);
            for side in [-1.0f32, 1.0] {
                for k in 0..4 {
                    let y = 9.0 + k as f32 * 2.2;
                    m.capsule(v(2.5, y, side * 3.0), v(0.0, y + 0.5, side * 7.5), 0.6, |_, _| fin);
                }
                m.capsule(v(3.0, 17.0, side * 3.0), v(3.0, 20.0, side * 6.0), 1.1, |_, _| fin);
                if s == crate::fishing::species::Species::Crayfish {
                    // Лангуст: вместо клешней длинные толстые усы.
                    m.capsule(v(4.0, 18.0, side * 2.5), v(9.0, 27.0, side * 8.0), 0.8, |t, _| if t > 0.5 { mark } else { fin });
                } else {
                    m.capsule(v(3.0, 20.0, side * 6.0), v(3.0, 24.0, side * 5.5), 2.0, |_, p| if p.x < 2 { belly } else { back });
                    m.capsule(v(3.0, 24.0, side * 7.0), v(3.0, 27.0, side * 6.0), 0.8, |_, _| fin);
                    m.capsule(v(3.0, 24.0, side * 4.5), v(3.0, 27.0, side * 4.0), 0.8, |_, _| fin);
                }
                m.capsule(v(4.0, 19.0, side * 1.2), v(9.0, 22.0, side * 2.5), 0.5, |_, _| fin);
            }
            eyes(m, 5, 18, 1);
        }
        B::Cucumber => {
            m.capsule(v(3.0, 4.0, 0.0), v(3.0, 22.0, 0.0), 3.4, |_, p| if p.x < 1 { belly } else { back });
            for k in 0..14 {
                let a = (k % 4) as f32 * 0.9 - 1.35;
                let at = v(3.0 + a.cos() * 3.6, 5.0 + k as f32 * 1.25, a.sin() * 3.6);
                m.capsule(at, at, 0.8, |_, _| mark);
            }
            for k in 0..6 {
                let a = k as f32 * 1.05;
                m.capsule(v(3.0, 25.0, 0.0), v(3.0 + a.sin() * 2.4, 27.0, a.cos() * 2.4), 0.6, |_, _| fin);
            }
        }
        B::Octopus => {
            m.capsule(v(6.0, 8.0, 0.0), v(8.0, 5.0, 0.0), 4.8, |_, p| if (p.x * 3 + p.y * 5 + p.z * 7).rem_euclid(13) == 0 { mark } else { back });
            for k in 0..8 {
                let a = k as f32 / 8.0 * std::f32::consts::TAU + 0.2;
                let (dy, dz) = (a.cos(), a.sin());
                let mut last = v(3.0, 12.0 + dy * 2.0, dz * 2.5);
                for q in 1..=5 {
                    let t = q as f32 / 5.0;
                    let bend = (t * 5.0 + k as f32).sin() * 1.2;
                    let next = v(2.6 * (1.0 - t) + 0.6 * (t * 3.0).sin(), 12.0 + dy * (2.0 + 10.0 * t) - dz * bend, dz * (2.0 + 10.0 * t) + dy * bend);
                    m.capsule(last, next, 1.4 - 0.8 * t, |_, p| if p.x < 0 { belly } else if q % 2 == 0 { fin } else { back });
                    last = next;
                }
            }
            for z in [-4, 3] {
                m.block(iv(7, 11, z), iv(8, 11, z), |_| [0.95, 0.9, 0.7]);
                m.set(iv(7, 12, z), EYE);
            }
        }
        B::Squid => {
            for y in 10..=26 {
                let t = (y - 10) as f32 / 16.0;
                let at = v(0.0, y as f32, 0.0);
                m.capsule(at, at, 3.2 * (1.0 - t * t).sqrt().max(0.2), |_, p| if (p.x * 5 + p.y * 3 + p.z).rem_euclid(9) == 0 { mark } else if p.x < -1 { belly } else { back });
            }
            for y in 20..=26 {
                let w = 7 - (y - 21i32).abs();
                m.block(iv(0, y, -w), iv(0, y, w - 1), |_| fin);
            }
            for k in 0..8 {
                let a = k as f32 / 8.0 * std::f32::consts::TAU;
                m.capsule(v(a.sin() * 1.6, 9.0, a.cos() * 1.6), v(a.sin() * 3.6, if k % 4 == 0 { 0.0 } else { 3.0 }, a.cos() * 3.6), 0.7, |_, _| fin);
            }
            for z in [-4, 3] {
                m.set(iv(0, 10, z), [1.0, 1.0, 1.0]);
                m.set(iv(0, 9, z), EYE);
            }
        }
        B::Jelly => {
            // Купол сверху (+X), щупальца вниз.
            m.capsule(v(6.0, 13.0, 0.0), v(6.0, 13.0, 0.0), 8.0, |_, p| if p.x < 5 { mark } else if (p.y + p.z).rem_euclid(5) == 0 { belly } else { back });
            *m = m.retain(|p| p.x >= 4);
            for k in 0..9 {
                let a = k as f32 * 2.4;
                let r = 1.5 + 4.5 * ((k * 5 % 9) as f32 / 9.0);
                let foot = v(4.0, 13.0 + a.cos() * r, a.sin() * r);
                m.capsule(foot, foot + v(-8.0 - (k % 3) as f32 * 2.0, (k as f32).sin() * 2.0, (k as f32).cos() * 2.0), 0.7, |t, _| if t > 0.5 { fin } else { mark });
            }
        }
        _ => {
            // Морской конёк: стоит столбиком, хвост закручен, рыльце вперёд.
            for k in 0..26 {
                let t = k as f32 / 25.0;
                let at = if t < 0.4 {
                    let a = t / 0.4 * 4.5;
                    v(-7.0 - a.sin() * 2.4, 13.0 + a.cos() * 2.4, 0.0)
                } else {
                    let u = (t - 0.4) / 0.6;
                    v(-8.0 + 17.0 * u, 11.5 - 2.5 * (u * 3.1).sin(), 0.0)
                };
                m.capsule(at, at, 1.0 + 2.2 * (t * t * 3.0).sin().max(0.0), |_, p| if p.x.rem_euclid(3) == 0 { mark } else if p.y > 12 { belly } else { back });
            }
            m.capsule(v(10.0, 13.0, 0.0), v(9.5, 19.0, 0.0), 1.2, |_, _| back);
            m.block(iv(11, 10, -1), iv(13, 11, 0), |_| fin);
            m.block(iv(-1, 4, -1), iv(4, 6, 0), |_| fin);
            for z in [-3, 2] {
                m.set(iv(10, 14, z), EYE);
            }
            for z in [-2, 1] {
                m.set(iv(10, 14, z), EYE);
            }
        }
    }
}

/// Плетёная корзина: стенки рядами со сдвигом, тёмное дно, обод и кожаный ремень.
fn basket(m: &mut Vox) {
    for y in 1..=10 {
        let r = 5.0 + y as f32 * 0.15;
        for x in -7..=7 {
            for z in -7..=7 {
                let d = ((x as f32 + 0.5).powi(2) + (z as f32 + 0.5).powi(2)).sqrt();
                let p = iv(x, y, z);
                if y == 1 && d <= r {
                    m.set(p, [0.36, 0.23, 0.12]);
                } else if (r - 1.0..=r).contains(&d) {
                    let rim = y == 10;
                    let c = if rim {
                        WICKER_DARK
                    } else if (x + z + y).rem_euclid(2) == 0 {
                        WICKER
                    } else {
                        mix(WICKER, WICKER_DARK, 0.4)
                    };
                    m.set(p, c);
                }
            }
        }
    }
    // Ремень дугой без щелей: в каждом столбце от соседа до своей высоты, толщина 2.
    let arc = |x: i32| {
        let f = (x as f32 + 0.5) / 6.0;
        10 + ((1.0 - f * f).max(0.0).sqrt() * 5.0).round() as i32
    };
    for x in -6..=5 {
        let lo = arc(x).min(arc(if x < 0 { x - 1 } else { x + 1 }));
        for y in lo.min(arc(x))..=arc(x) + 1 {
            for z in -1..=0 {
                m.set(iv(x, y, z), if x.abs() >= 5 { GOLD } else { LEATHER });
            }
        }
    }
}

/// Длина руки в клетках (сечение 6×6).
pub const ARM_LEN: i32 = 28;

/// Центр кулака относительно плеча (в метрах, в осях руки).
pub fn fist() -> Vec3 {
    Vec3::new(0.0, 0.0, -(ARM_LEN as f32 - 2.5) * VS)
}

/// Рука R6 одним прямым блоком, но с деталями: рукав с закатанным отворотом, предплечье,
/// запястье чуть уже, кулак: пальцы рядами обхватывают рукоять, большой палец сверху с ногтем.
pub fn arm() -> Mesh {
    let mut m = Vox::default();
    let z = |k: i32| -k;
    // Рукав и отворот.
    m.block(iv(-3, -3, z(11)), iv(2, 2, z(1)), |p| {
        if (p.x + p.y).rem_euclid(5) == 0 {
            SHIRT_LIGHT
        } else {
            SHIRT
        }
    });
    m.block(iv(-4, -4, z(13)), iv(3, 3, z(12)), |p| {
        if p.z == z(13) { SHIRT } else { SHIRT_LIGHT }
    });
    // Предплечье: сверху чуть темнее (загар), снизу светлее.
    m.block(iv(-3, -3, z(19)), iv(2, 2, z(14)), |p| {
        if p.y == 2 { SKIN_DARK2 } else { SKIN }
    });
    // Запястье уже.
    m.block(iv(-2, -3, z(21)), iv(1, 1, z(20)), |p| {
        if p.y == 1 { SKIN_DARK2 } else { SKIN }
    });
    // Кулак: ряды пальцев с тёмными щелями спереди и с внутренней стороны, костяшки сверху.
    m.block(iv(-3, -3, z(28)), iv(2, 2, z(22)), |p| {
        let front = p.z <= z(26);
        let seam = p.y == 1 || p.y == -1;
        if front && seam && (p.z == z(28) || p.x == -3) {
            SKIN_DARK
        } else if p.y == 2 && p.z <= z(27) {
            SKIN_LIGHT
        } else {
            SKIN
        }
    });
    // Большой палец ложится сверху поперёк рукояти, на кончике ноготь.
    m.block(iv(-4, 1, z(24)), iv(-4, 2, z(22)), |_| SKIN);
    m.block(iv(-4, 3, z(26)), iv(-1, 3, z(25)), |p| {
        if p.x == -1 { NAIL } else { SKIN }
    });
    let mut b = Builder::default();
    m.build(&mut b, VS, Vec3::ZERO, 0.09);
    b.build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::mesh::VertexAttributeValues;

    /// Удочки по материалам, вид сбоку (сырой RGB): `cargo test rod_sheet -- --ignored` → `shots/rod_sheet.raw`.
    #[test]
    #[ignore]
    fn rod_sheet() {
        let looks: [[u8; 3]; 7] = [[0, 0, 0], [3, 3, 3], [4, 4, 4], [5, 5, 5], [7, 7, 7], [8, 8, 8], [9, 9, 9]];
        let (cw, ch, s) = (16, 76, 4);
        let (w, h) = (cw * looks.len() as i32 * s, ch * s);
        let mut out = vec![70u8; (w * h * 3) as usize];
        for (n, parts) in looks.into_iter().enumerate() {
            let mut m = Vox::default();
            rod(&mut m);
            tint_rod(&mut m, parts);
            let (lo, hi) = m.bounds();
            for y in lo.y..=hi.y {
                for x in lo.x..=hi.x {
                    // Ближняя к зрителю клетка (смотрим с −Z).
                    let Some(c) = (lo.z..=hi.z).find_map(|z| m.get(iv(x, y, z))) else { continue };
                    let (px, py) = (n as i32 * cw + x + 6, 62 - y);
                    for dy in 0..s {
                        for dx in 0..s {
                            let i = (((py * s + dy) * w + px * s + dx) * 3) as usize;
                            out[i..i + 3].copy_from_slice(&c.map(|v| (v.clamp(0.0, 1.0) * 255.0) as u8));
                        }
                    }
                }
            }
        }
        std::fs::write("shots/rod_sheet.raw", out).unwrap();
    }

    /// Новая рукоять — один кусок с ковшом; обычная лопата не изменилась.
    #[test]
    fn made_shovel_shaft_is_attached_and_default_is_kept() {
        use crate::inventory::mods::Material;
        for blade in Material::BLADES {
            for shaft in Material::ALL {
                let parts = [blade.level(), shaft.level(), 0];
                let v = item_vox(Item::Shovel, parts);
                assert_eq!(v.connected(Vec3::ZERO).len(), v.len(), "{blade:?} {shaft:?}");
                assert_eq!(v.bounds().0.y < -18, made_shaft(parts), "{blade:?} {shaft:?}");
            }
        }
        assert!(!made_shaft([Material::Iron.level(), 0, 0]));
    }

    #[test]
    fn top_rod_looks_differ() {
        let cells = |parts: [u8; 3]| {
            let mut m = Vox::default();
            rod(&mut m);
            tint_rod(&mut m, parts);
            m
        };
        let gold = cells([3, 3, 3]);
        let painite = cells([9, 9, 9]);
        // Друза и навершие добавляют клетки, остриё навершия — ниже рукояти.
        assert!(painite.len() > gold.len());
        assert!(painite.bounds().0.y < gold.bounds().0.y);
        // Верх удилища на месте: кончик лески считается от него.
        assert_eq!(painite.bounds().1.y, gold.bounds().1.y);
    }

    #[test]
    fn models_have_no_nan() {
        let mut meshes: Vec<Mesh> = Item::all().into_iter().map(item).collect();
        meshes.push(arm());
        for m in meshes {
            for attr in [Mesh::ATTRIBUTE_POSITION, Mesh::ATTRIBUTE_NORMAL] {
                let Some(VertexAttributeValues::Float32x3(v)) = m.attribute(attr) else {
                    panic!("нет атрибута");
                };
                assert!(!v.is_empty());
                assert!(v.iter().flatten().all(|x| x.is_finite()));
            }
        }
    }
}
