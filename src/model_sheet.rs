//! Листы всех моделей для поиска видимых ошибок (просьба 2026-12-17: «посмотри каждую модель снимками»).
//! Рисует процессором, без окна: каждая модель спереди-сверху и сзади-снизу. Изнанка (в игре там дыра) —
//! ярко-розовая. Заодно ищет куски, висящие отдельно.
//!
//! `cargo test model_sheets -- --ignored --nocapture` → `shots/models_<n>.raw` и `shots/models.txt`,
//! потом `python tools/model_sheets.py`.

use crate::inventory::Item;
use crate::inventory::mods::{Material, Mods};
use bevy::mesh::{Indices, VertexAttributeValues};
use bevy::prelude::*;
use std::collections::HashSet;
use std::fmt::Write;

const TILE: usize = 150;
const COLS: usize = 6;
const ROWS: usize = 6;

type Tri = ([Vec3; 3], Vec3);

fn tris(m: &Mesh) -> Vec<Tri> {
    let Some(VertexAttributeValues::Float32x3(p)) = m.attribute(Mesh::ATTRIBUTE_POSITION) else { return vec![] };
    let col = |i: usize| match m.attribute(Mesh::ATTRIBUTE_COLOR) {
        Some(VertexAttributeValues::Float32x4(c)) => Vec3::new(c[i][0], c[i][1], c[i][2]),
        _ => Vec3::splat(0.6),
    };
    let idx: Vec<usize> = match m.indices() {
        Some(Indices::U32(i)) => i.iter().map(|i| *i as usize).collect(),
        Some(Indices::U16(i)) => i.iter().map(|i| *i as usize).collect(),
        None => (0..p.len()).collect(),
    };
    idx.chunks(3).map(|t| ([0, 1, 2].map(|k| Vec3::from(p[t[k]])), (col(t[0]) + col(t[1]) + col(t[2])) / 3.0)).collect()
}

/// Все модели: имя и меш.
fn all() -> Vec<(String, Mesh)> {
    let mut v: Vec<(String, Mesh)> = Vec::new();
    for it in Item::all() {
        // Минералы рисует `GemLook`, рыбу — иконка с толщиной: они не из этого списка.
        if matches!(it, Item::Ore(_)) {
            continue;
        }
        v.push((it.name().to_string(), crate::hands::models::item(it)));
    }
    for it in [Item::Pickaxe, Item::Axe, Item::Hammer, Item::Scythe, Item::Sword, Item::Shovel] {
        for m in Material::BLADES {
            let parts = Mods { parts: [m.level(), m.level(), 0], ..Mods::legacy(it) }.parts;
            v.push((format!("{it:?} {m:?}"), crate::hands::models::item_with(it, parts)));
        }
    }
    for (b, h) in [(2, 0), (2, 2), (2, 3), (2, 5), (2, 10), (7, 0), (7, 7), (8, 0), (8, 8), (9, 0), (9, 9)] {
        v.push((format!("Shovel лезвие {b} рукоять {h}"), crate::hands::models::item_with(Item::Shovel, [b, h, 0])));
    }
    v.extend(world());
    v
}

fn world() -> Vec<(String, Mesh)> {
    use crate::building::{blocks::Block, furniture, furniture_smooth, smooth_parts};
    let mut v: Vec<(String, Mesh)> = Vec::new();
    for it in [Item::Irradiator, Item::TradingMachine, Item::RecordPlayer, Item::Furnace, Item::Anvil, Item::Workbench] {
        v.push((format!("мир {}", it.name()), crate::craft::models::placed(it)));
    }
    let mut seen = HashSet::new();
    for b in Block::ALL {
        if let Some(l) = furniture::look(b)
            && seen.insert(std::mem::discriminant(&l))
        {
            v.push((format!("мебель {b:?}"), furniture_smooth::mesh(l, 0)));
        }
    }
    let u = 1.0 / 16.0;
    v.push(("мир лампа".into(), smooth_parts::lamp(Vec3::ZERO, u, true)));
    v.push(("мир лампа на полу".into(), smooth_parts::lamp(Vec3::ZERO, u, false)));
    v.push(("мир слесарный".into(), smooth_parts::locksmith(Vec3::ZERO, u)));
    v.push(("мир обжиг".into(), smooth_parts::kiln(Vec3::ZERO, u)));
    let w = [0.5, 0.33, 0.2];
    v.push(("мир дверь".into(), smooth_parts::door(Vec3::ZERO, u, false, w, [w; 2])));
    v.push(("мир люк".into(), smooth_parts::trapdoor(Vec3::ZERO, u, w, [w; 2])));
    {
        use crate::camp::models as c;
        v.push(("стог".into(), c::haystack(1)));
        v.push(("беседка".into(), c::gazebo(&[])));
        v.push(("причал".into(), c::pier()));
        v.push(("копёр".into(), c::headframe(40, true)));
        v.push(("крепь".into(), c::support(2.6, 1.2)));
        v.push(("факел".into(), c::torch(true)));
        v.push(("сундук".into(), c::chest_mesh()));
    }
    v.push(("костёр".into(), crate::qol::campfire::mesh()));
    for (n, g) in crate::critters::sheet() {
        v.push((n, g.build()));
    }
    for (n, g) in crate::structures::props::sheet() {
        v.push((n, g.build()));
    }
    for s in crate::farm::look::sheet().into_iter().chain(crate::farm::trees::sheet()) {
        v.push(s);
    }
    for b in [false, true] {
        v.push((format!("кувшинка {b}"), crate::underwater::flora::lily_mesh(b.then_some([0.95, 0.6, 0.8]))));
    }
    let mut rng = crate::nature::models::Rng::new(7);
    let bush = crate::nature::models::bush(&mut rng);
    v.push(("ягоды".into(), crate::nature::models::berries(&bush, 7)));
    v.push(("куст".into(), bush));
    v
}

/// Куски, не касающиеся самого большого: сколько их и зазор грубо (в клетках размера/90).
fn loose(t: &[Tri], size: f32) -> Vec<usize> {
    let h = size / 90.0;
    let mut cells: HashSet<IVec3> = HashSet::new();
    for (p, _) in t {
        let n = ((p[1] - p[0]).length().max((p[2] - p[0]).length()).max((p[2] - p[1]).length()) / h * 1.5).ceil().max(1.0) as i32;
        for i in 0..=n {
            for j in 0..=n - i {
                let (a, b) = (i as f32 / n as f32, j as f32 / n as f32);
                cells.insert(((p[0] + (p[1] - p[0]) * a + (p[2] - p[0]) * b) / h).floor().as_ivec3());
            }
        }
    }
    let mut out = Vec::new();
    while let Some(&s) = cells.iter().next() {
        let (mut q, mut n) = (vec![s], 0);
        cells.remove(&s);
        while let Some(c) = q.pop() {
            n += 1;
            for k in 0..27 {
                let d = c + IVec3::new(k % 3 - 1, k / 3 % 3 - 1, k / 9 - 1);
                if cells.remove(&d) {
                    q.push(d);
                }
            }
        }
        out.push(n);
    }
    out.sort_unstable_by(|a, b| b.cmp(a));
    out
}

/// Плитка: `from` — откуда смотрим.
fn tile(t: &[Tri], from: Vec3, out: &mut [[u8; 3]]) {
    let f = -from.normalize();
    let right = f.cross(Vec3::Y).normalize();
    let up = right.cross(f);
    let q: Vec<([Vec3; 3], Vec3)> = t.iter().map(|(p, c)| (p.map(|p| Vec3::new(p.dot(right), p.dot(up), p.dot(f))), *c)).collect();
    let (lo, hi) = q.iter().flat_map(|t| t.0).fold((Vec3::MAX, Vec3::MIN), |(a, b), p| (a.min(p), b.max(p)));
    let k = (TILE as f32 - 8.0) / (hi - lo).truncate().max_element().max(1e-6);
    let mid = (lo + hi) * 0.5;
    let mut depth = vec![f32::MAX; TILE * TILE];
    let sun = Vec3::new(0.4, 0.8, -0.45).normalize();
    for ((p, c), (w, _)) in q.iter().zip(t) {
        let s = p.map(|p| Vec3::new((p.x - mid.x) * k + TILE as f32 * 0.5, TILE as f32 * 0.5 - (p.y - mid.y) * k, p.z));
        let area = (s[1] - s[0]).truncate().perp_dot((s[2] - s[0]).truncate());
        if area.abs() < 1e-6 {
            continue;
        }
        let n = (w[1] - w[0]).cross(w[2] - w[0]).normalize_or_zero();
        let back = n.dot(f) > 0.02;
        let l = 0.55 + 0.45 * n.dot(if from.y < 0.0 { -sun } else { sun }).max(0.0);
        let rgb = if back { [255, 0, 220] } else { (*c * l).to_array().map(|v| (v.clamp(0.0, 1.0).powf(0.8) * 255.0) as u8) };
        let (a, b) = s.iter().fold((Vec2::MAX, Vec2::MIN), |(a, b), p| (a.min(p.truncate()), b.max(p.truncate())));
        for y in a.y.floor().max(0.0) as usize..=(b.y.ceil().min(TILE as f32 - 1.0)) as usize {
            for x in a.x.floor().max(0.0) as usize..=(b.x.ceil().min(TILE as f32 - 1.0)) as usize {
                let o = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                let e = |i: usize, j: usize| (s[j].truncate() - s[i].truncate()).perp_dot(o - s[i].truncate()) / area;
                let (w0, w1, w2) = (e(1, 2), e(2, 0), e(0, 1));
                if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 {
                    continue;
                }
                let z = s[0].z * w0 + s[1].z * w1 + s[2].z * w2;
                let i = y * TILE + x;
                if z < depth[i] {
                    depth[i] = z;
                    out[i] = rgb;
                }
            }
        }
    }
}

#[test]
#[ignore]
fn model_sheets() {
    // `DREAMORE_SHEET=<часть имени>` — только эти модели.
    let only = std::env::var("DREAMORE_SHEET").unwrap_or_default();
    let mut list = all();
    list.retain(|(n, _)| n.contains(&only));
    let mut names = String::new();
    let (w, h) = (COLS * 2 * TILE, ROWS * TILE);
    for (n, page) in list.chunks(COLS * ROWS).enumerate() {
        let mut img = vec![[120u8, 150, 185]; w * h];
        for (i, (name, mesh)) in page.iter().enumerate() {
            let t = tris(mesh);
            let (lo, hi) = t.iter().flat_map(|t| t.0).fold((Vec3::MAX, Vec3::MIN), |(a, b), p| (a.min(p), b.max(p)));
            let islands = if t.is_empty() { vec![] } else { loose(&t, (hi - lo).max_element()) };
            writeln!(names, "{n}\t{i}\t{name}\t{islands:?}").unwrap();
            for (v, from) in [Vec3::new(0.55, 0.45, -1.0), Vec3::new(-0.6, -0.5, 1.0)].into_iter().enumerate() {
                let mut out = vec![[120u8, 150, 185]; TILE * TILE];
                tile(&t, from, &mut out);
                let (x0, y0) = ((i % COLS * 2 + v) * TILE, i / COLS * TILE);
                for y in 0..TILE {
                    img[(y0 + y) * w + x0..(y0 + y) * w + x0 + TILE].copy_from_slice(&out[y * TILE..(y + 1) * TILE]);
                }
            }
        }
        std::fs::write(format!("shots/models_{n}.raw"), img.concat()).unwrap();
    }
    std::fs::write("shots/models.txt", names).unwrap();
}
