//! Иконки инструментов из силуэтов модели (`hands::models::tool_shapes`): рукоять из левого нижнего угла,
//! голова вверху справа, обводка в один пиксель — как у нарисованных железных (`tools/make_tool_icons.py`).

use crate::hands::models::tool_shapes::{color, corners, head, sample};
use crate::inventory::Item;
use crate::inventory::mods::{Material, is_steel, recolor, top_pattern};
use bevy::prelude::*;

const N: i32 = 24;
const OUTLINE: [f32; 3] = [0.035, 0.039, 0.051];
/// Рукоять: светлая и тёмная сторона; у меча — кожа.
const STICK: [[f32; 3]; 2] = [[0.48, 0.28, 0.16], [0.31, 0.18, 0.10]];
const GRIP: [[f32; 3]; 2] = [[0.36, 0.24, 0.17], [0.22, 0.14, 0.10]];
/// Гарда меча, как на картинке железного.
const GUARD: [f32; 3] = [0.90, 0.56, 0.10];

/// Иконка инструмента из материала; `None` — форма железная: её картинку перекрашивает `ui::tinted`.
pub fn icon(item: Item, level: u8) -> Option<Image> {
    let m = Material::of(level);
    let parts = head(item, m)?;
    let base = m.tint()?;
    // Вдоль рукояти — вправо вверх, вперёд — влево вверх (y экрана вниз).
    let k = std::f32::consts::FRAC_1_SQRT_2;
    let (up, fwd) = (Vec2::new(k, -k), Vec2::new(-k, -k));
    let low = match item {
        Item::Sword => -9.0,
        Item::Scythe => -5.0,
        _ => -6.0,
    };
    let to = |p: Vec2| fwd * p.x + up * p.y;
    let (lo, hi) = corners(&parts).map(to).chain([to(Vec2::new(0.0, low))]).fold((Vec2::MAX, Vec2::MIN), |(a, b), p| (a.min(p), b.max(p)));
    // По пикселю с каждой стороны — обводке.
    let size = ((hi - lo).max_element() / (N - 2) as f32).max(1.0);
    let mid = (lo + hi) * 0.5;
    let mut px: Vec<Option<[f32; 3]>> = Vec::with_capacity((N * N) as usize);
    for y in 0..N {
        for x in 0..N {
            let q = (Vec2::new(x as f32, y as f32) + 0.5 - N as f32 * 0.5) * size + mid;
            let p = Vec2::new(q.dot(fwd), q.dot(up));
            px.push(if let Some((tone, _)) = sample(&parts, p) {
                let c = color(&parts, item, p, size, tone);
                Some(if is_steel(c) { top_pattern(level, IVec3::new(x, y, 0), c).unwrap_or_else(|| recolor(c, base)) } else { GUARD })
            } else if p.x.abs() < 1.6 * size && p.y > low && p.y < 21.0 {
                let set = if item == Item::Sword { GRIP } else { STICK };
                Some(set[usize::from(p.x < 0.0)])
            } else {
                None
            });
        }
    }
    let at = |x: i32, y: i32| (0..N).contains(&x) && (0..N).contains(&y) && px[(y * N + x) as usize].is_some();
    let mut data = Vec::with_capacity((N * N * 4) as usize);
    for y in 0..N {
        for x in 0..N {
            let c = px[(y * N + x) as usize].or_else(|| [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|d| at(x + d.0, y + d.1)).then_some(OUTLINE));
            let a = if c.is_some() { 255 } else { 0 };
            let c = c.unwrap_or_default().map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
            data.extend([c[0], c[1], c[2], a]);
        }
    }
    Some(super::to_image(data))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOOLS: [Item; 6] = [Item::Pickaxe, Item::Axe, Item::Hammer, Item::Scythe, Item::Sword, Item::Shovel];

    /// Сырой лист 240×144 RGBA для просмотра: `cargo test tool_icon_sheet -- --ignored` → `shots/tool_sheet.raw`.
    #[test]
    #[ignore]
    fn tool_icon_sheet() {
        let (w, h) = (10 * N, 6 * N);
        let mut out = vec![90u8; (w * h * 4) as usize];
        for (r, item) in TOOLS.into_iter().enumerate() {
            for (c, m) in Material::BLADES.into_iter().enumerate() {
                let Some(img) = icon(item, m.level()) else { continue };
                let d = img.data.unwrap();
                for y in 0..N {
                    for x in 0..N {
                        let s = ((y * N + x) * 4) as usize;
                        let t = (((r as i32 * N + y) * w + c as i32 * N + x) * 4) as usize;
                        if d[s + 3] > 0 {
                            out[t..t + 4].copy_from_slice(&d[s..s + 4]);
                        }
                    }
                }
            }
        }
        std::fs::write("shots/tool_sheet.raw", out).unwrap();
    }

    #[test]
    fn icons_are_filled_and_differ() {
        for item in TOOLS {
            let mut seen = std::collections::HashSet::new();
            for m in Material::BLADES.into_iter().filter(|m| crate::hands::models::tool_shapes::own_shape(*m)) {
                let d = icon(item, m.level()).unwrap().data.unwrap();
                let mask: Vec<bool> = d.chunks(4).map(|p| p[3] > 0).collect();
                assert!(mask.iter().filter(|p| **p).count() > 90, "{item:?} {m:?}");
                assert!(seen.insert(mask), "{item:?} {m:?}: силуэт повторяется");
            }
        }
    }
}
