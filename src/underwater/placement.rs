//! Что где лежит на дне: чистая функция от (зерно, чанк, рельеф). Решения — по хешу,
//! у каждого предмета постоянный номер (правило, пятно, место в пятне).

use super::data::*;
use crate::nature::models::Rng;
use crate::world::CHUNK;
use bevy::prelude::*;
use std::f32::consts::{FRAC_PI_4, TAU};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Kind {
    Starfish,
    Shell,
    Pebble,
    Kelp,
    Coral,
    Oyster,
    Vent,
    Grass,
    Anemone,
    Sponge,
    Fan,
    Bulb,
    Plate,
    Jelly,
    /// Объёмный куст водорослей, толстая колонна и кувшинка на воде.
    Weed,
    Tower,
    Lily,
    // Update 6.3: кораллы шести видов и камни-основы кластеров (`coral.rs`, `rock.rs`).
    CoralBranch,
    CoralBrain,
    CoralPlate,
    CoralFan,
    CoralTube,
    CoralSoft,
    Rock,
}

impl Kind {
    /// Виды флоры 6.3 (для витрины `/uw garden` и проверок).
    pub const FLORA: [Kind; 8] = [Kind::CoralBranch, Kind::CoralBrain, Kind::CoralPlate, Kind::CoralFan, Kind::CoralTube, Kind::CoralSoft, Kind::Rock, Kind::Kelp];

    /// Имя вида в `kind_palettes` настроек.
    pub fn palette_key(self) -> &'static str {
        match self {
            Kind::CoralBranch => "branch",
            Kind::CoralBrain => "brain",
            Kind::CoralPlate => "plate",
            Kind::CoralFan => "fan",
            Kind::CoralTube => "tube",
            Kind::CoralSoft => "soft",
            Kind::Rock => "rock",
            _ => "kelp",
        }
    }
}

/// Кластер зарослей: камни, кораллы, по краю ламинария, в просветах трава. Хранится в `FloraMap`
/// для будущих рыб (поиск пути): вне кластеров — открытая вода над песком.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Cluster {
    pub center: Vec2,
    pub radius: f32,
    /// Дно в центре и верх самых высоких растений.
    pub floor: f32,
    pub top: f32,
}

/// Один предмет дна. `size`: масштаб; у ламинарии — высота стебля в метрах.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Inst {
    pub id: u32,
    pub kind: Kind,
    pub variant: u32,
    pub pos: Vec3,
    pub normal: Vec3,
    pub yaw: f32,
    pub size: f32,
}

/// Дно глазами расстановки (в тестах — выдуманное).
pub struct Seabed<'a> {
    pub seed: u32,
    /// Высота природного дна.
    pub height: &'a dyn Fn(f32, f32) -> f32,
    /// Высота воды над точкой; `None` — воды нет или дно перекопано.
    pub water: &'a dyn Fn(f32, f32) -> Option<f32>,
    /// Нет камня, навеса и постройки в радиусе.
    pub free: &'a dyn Fn(Vec3, f32) -> bool,
    /// Чужие площадки (обломки): центр и радиус.
    pub avoid: &'a [(Vec2, f32)],
}

fn mix(mut h: u64) -> u64 {
    h = (h ^ (h >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    h ^ (h >> 31)
}

pub fn hash(parts: &[u64]) -> u64 {
    parts.iter().fold(0x9E37_79B9_7F4A_7C15, |h, p| mix(h ^ p.wrapping_add(1).wrapping_mul(0x9E37_79B9_7F4A_7C15)))
}

pub fn rng(parts: &[u64]) -> Rng {
    Rng::new(hash(parts))
}

fn key(v: i32) -> u64 {
    v as u32 as u64
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Плавный шум 0..1 (свой, чтобы зависел от переданного зерна).
pub fn noise(x: f32, z: f32, seed: u32, salt: u64) -> f32 {
    let (x0, z0) = (x.floor(), z.floor());
    let (fx, fz) = (smooth(0.0, 1.0, x - x0), smooth(0.0, 1.0, z - z0));
    let at = |dx: i32, dz: i32| (hash(&[seed as u64, salt, key(x0 as i32 + dx), key(z0 as i32 + dz)]) >> 40) as f32 / (1u64 << 24) as f32;
    let a = at(0, 0) + (at(1, 0) - at(0, 0)) * fx;
    let b = at(0, 1) + (at(1, 1) - at(0, 1)) * fx;
    a + (b - a) * fz
}

/// Доли полос на глубине (сумма 1): мелко, средне, глубоко.
pub fn bands(depth: f32, jitter: f32) -> [f32; 3] {
    let d = depth + jitter;
    let shallow = 1.0 - smooth(SHALLOW_END - BAND_BLEND, SHALLOW_END + BAND_BLEND, d);
    let deep = smooth(DEEP_START - BAND_BLEND, DEEP_START + BAND_BLEND, d);
    [shallow, (1.0 - shallow - deep).max(0.0), deep]
}

/// Насколько глубина подходит полосам `want`.
pub fn band_weight(depth: f32, x: f32, z: f32, seed: u32, want: &[f32; 3]) -> f32 {
    let j = (noise(x * 0.07, z * 0.07, seed, 900) * 2.0 - 1.0) * BAND_JITTER;
    let b = bands(depth, j);
    b[0] * want[0] + b[1] * want[1] + b[2] * want[2]
}

/// Точка дна: высота, нормаль, уклон (м/м).
fn ground(s: &Seabed, x: f32, z: f32) -> (f32, Vec3, f32) {
    let e = 0.6;
    let dx = ((s.height)(x + e, z) - (s.height)(x - e, z)) / (2.0 * e);
    let dz = ((s.height)(x, z + e) - (s.height)(x, z - e)) / (2.0 * e);
    ((s.height)(x, z), Vec3::new(-dx, 1.0, -dz).normalize(), (dx * dx + dz * dz).sqrt())
}

/// Подходит ли точка: вода нужной высоты, не круто, не в камне, не у постройки, не в обломках.
fn fits(s: &Seabed, x: f32, z: f32, radius: f32, height: f32, slope: f32) -> Option<(Vec3, Vec3, f32)> {
    let top = (s.water)(x, z)?;
    let (y, n, steep) = ground(s, x, z);
    let at = Vec3::new(x, y, z);
    let ok = top - y >= height && steep <= slope && s.avoid.iter().all(|(c, r)| c.distance(at.xz()) > r + radius) && (s.free)(at, radius) && !crate::seacave::near_hole(at.xz(), radius + 1.0);
    ok.then_some((at, n, top - y))
}

type K2<'a> = (usize, &'a Rule);

pub fn chunk_instances(s: &Seabed, chunk: IVec2) -> Vec<Inst> {
    chunk_content(s, chunk).0
}

/// Предметы чанка и кластеры флоры, задевающие его (для `FloraMap`).
pub fn chunk_content(s: &Seabed, chunk: IVec2) -> (Vec<Inst>, Vec<Cluster>) {
    let mut out: Vec<(Inst, f32)> = Vec::new();
    let size = CHUNK as f32;
    let org = chunk.as_vec2() * size;
    let base = [s.seed as u64, key(chunk.x), key(chunk.y)];
    // Источник: в середине чанка, поэтому соседние не ближе VENT_SPACING.
    let mut r = rng(&[base[0], base[1], base[2], 77]);
    if r.next() < VENT_CHANCE {
        let m = VENT_SPACING / 2.0;
        for _ in 0..10 {
            let (x, z) = (org.x + r.range(m, size - m), org.y + r.range(m, size - m));
            if let Some((pos, normal, depth)) = fits(s, x, z, 1.2, DEEP_START - BAND_BLEND, 0.35)
                && band_weight(depth, x, z, s.seed, &[0.0, 0.0, 1.0]) > 0.5
            {
                let yaw = r.range(0.0, TAU);
                out.push((Inst { id: 0xFF_0000, kind: Kind::Vent, variant: 0, pos, normal, yaw, size: 1.0 }, 1.4));
                break;
            }
        }
    }
    // Кластеры флоры 6.3 занимают место раньше мелочи.
    let clusters = flora(s, chunk, &mut out);
    // Крупные водоросли занимают место раньше травы и мелочи; номера правил при этом прежние.
    let big = |k: &K2| matches!(k.1.kind, Kind::Weed | Kind::Tower);
    let order = RULES.iter().enumerate().take(2).chain(RULES.iter().enumerate().filter(big)).chain(RULES.iter().enumerate().skip(2).filter(|k| !big(k)));
    for (k, rule) in order {
        let salt = 100 + k as u64;
        for p in 0..rule.patches {
            let mut r = rng(&[base[0], base[1], base[2], salt, p as u64]);
            let (cx, cz) = (org.x + r.next() * size, org.y + r.next() * size);
            if noise(cx * 0.05, cz * 0.05, s.seed, salt) < rule.need {
                continue;
            }
            let Some(top) = (s.water)(cx, cz) else { continue };
            if r.next() >= band_weight(top - (s.height)(cx, cz), cx, cz, s.seed, &rule.bands) {
                continue;
            }
            let (lo, hi) = rule.members;
            let n = (lo + (r.next() * (hi - lo + 1) as f32) as u32).min(hi);
            for m in 0..n {
                let mut r = rng(&[base[0], base[1], base[2], salt, p as u64, m as u64 + 1]);
                let off = Vec2::from_angle(r.range(0.0, TAU)) * r.next().sqrt() * rule.spread;
                let (x, z) = (cx + off.x, cz + off.y);
                // Целиком внутри чанка: соседний чанк проверять не надо.
                let e = rule.radius;
                if x - org.x < e || z - org.y < e || org.x + size - x < e || org.y + size - z < e {
                    continue;
                }
                let Some((pos, normal, depth)) = fits(s, x, z, rule.radius, rule.height, rule.slope) else { continue };
                if band_weight(depth, x, z, s.seed, &rule.bands) < 0.1 || out.iter().any(|(o, or)| o.pos.xz().distance(pos.xz()) < or + rule.radius) {
                    continue;
                }
                let size = match rule.kind {
                    // Верхушка всегда под водой.
                    Kind::Kelp => r.range(2.0, 6.0).min(depth - 0.4),
                    Kind::Coral => r.range(0.7, 1.5),
                    // Медуза: высота над дном.
                    Kind::Jelly => r.range(1.2, 4.5).min(depth - 1.0),
                    Kind::Weed => r.range(1.0, 2.6).min(depth - 0.3),
                    Kind::Tower => r.range(2.5, 7.0).min(depth - 0.5),
                    Kind::Grass => r.range(0.45, 1.1),
                    Kind::Sponge | Kind::Fan | Kind::Bulb | Kind::Plate => r.range(0.9, 2.1),
                    _ => r.range(0.7, 1.3),
                };
                let variant = (r.next() * 4096.0) as u32;
                let yaw = r.range(0.0, TAU);
                out.push((Inst { id: (k as u32) << 16 | p << 8 | m, kind: rule.kind, variant, pos, normal, yaw, size }, rule.radius));
            }
        }
    }
    (out.into_iter().map(|(i, _)| i).collect(), clusters)
}

// ---------- флора 6.3: кластеры ----------

/// Номера предметов флоры: `FLORA_ID | клетка << 8 | номер`. Старые правила — ниже 16 << 16.
pub const FLORA_ID: u32 = 16 << 16;

/// Доля зоны глубины (lo..hi) с плавными краями.
pub fn zone(depth: f32, range: (f32, f32), blend: f32) -> f32 {
    smooth(range.0 - blend, range.0 + blend, depth) * (1.0 - smooth(range.1 - blend, range.1 + blend, depth))
}

/// Кластер клетки сетки `cell` (шаг `cluster_spacing`): центр, радиус. Отступ от края клетки
/// `радиус + коридор/2`, поэтому между соседями всегда песок шириной не меньше коридора.
fn cluster_at(s: &Seabed, cell: IVec2) -> Option<Cluster> {
    let f = super::config::cfg();
    let step = f.cluster_spacing;
    let mut r = rng(&[s.seed as u64, f.seed_salt, key(cell.x), key(cell.y), 1]);
    let org = cell.as_vec2() * step;
    // Шум делает заросли гуще в одних местах и реже в других.
    let dense = noise(org.x * 0.02, org.y * 0.02, s.seed, f.seed_salt + 3);
    if r.next() > f.cluster_chance * (0.55 + 0.9 * dense) {
        return None;
    }
    let radius = r.range(f.cluster_radius.0, f.cluster_radius.1).min(step / 2.0 - f.corridor_width / 2.0).max(1.0);
    let m = radius + f.corridor_width / 2.0;
    let c = org + Vec2::new(r.range(m, (step - m).max(m)), r.range(m, (step - m).max(m)));
    let top = (s.water)(c.x, c.y)?;
    let floor = (s.height)(c.x, c.y);
    let depth = top - floor;
    if depth < f.shore_clear_depth || r.next() > zone(depth, f.coral_depth, f.depth_blend) {
        return None;
    }
    // Кластер целиком в воде и не на постройках/обломках: проверка по кругу.
    let ok = (0..8).all(|k| {
        let d = Vec2::from_angle(k as f32 * FRAC_PI_4) * radius;
        (s.water)(c.x + d.x, c.y + d.y).is_some_and(|t| t - (s.height)(c.x + d.x, c.y + d.y) > f.shore_clear_depth)
    }) && s.avoid.iter().all(|(a, ar)| a.distance(c) > ar + radius);
    ok.then_some(Cluster { center: c, radius, floor, top: floor + depth.min(radius + 1.5) })
}

/// Кластеры, задевающие чанк, и их предметы, лежащие в чанке.
fn flora(s: &Seabed, chunk: IVec2, out: &mut Vec<(Inst, f32)>) -> Vec<Cluster> {
    let f = super::config::cfg();
    let size = CHUNK as f32;
    let org = chunk.as_vec2() * size;
    let step = f.cluster_spacing;
    let lo = ((org - step) / step).floor().as_ivec2();
    let hi = ((org + size + step) / step).floor().as_ivec2();
    let inside = |p: Vec2| p.x >= org.x && p.y >= org.y && p.x < org.x + size && p.y < org.y + size;
    let free_at = |out: &Vec<(Inst, f32)>, p: Vec3, r: f32| !out.iter().any(|(o, or)| o.pos.xz().distance(p.xz()) < (or + r) * 0.7);
    let mut clusters = Vec::new();
    for cz in lo.y..=hi.y {
        for cx in lo.x..=hi.x {
            let cell = IVec2::new(cx, cz);
            let Some(cl) = cluster_at(s, cell) else { continue };
            if cl.center.clamp(org, org + size).distance(cl.center) > cl.radius + 2.0 {
                continue;
            }
            clusters.push(cl);
            let local = ((cz - lo.y) * 8 + (cx - lo.x)) as u32 & 0xFF;
            let mut r = rng(&[s.seed as u64, f.seed_salt, key(cx), key(cz), 2]);
            let mut member = 0u32;
            let mut push = |out: &mut Vec<(Inst, f32)>, kind: Kind, at: Vec2, size: f32, radius: f32, r: &mut crate::nature::models::Rng| {
                member += 1;
                let id = FLORA_ID | local << 8 | (member & 0xFF);
                let variant = (r.next() * 4096.0) as u32;
                let yaw = r.range(0.0, TAU);
                if !inside(at) {
                    return None;
                }
                let (pos, normal, depth) = fits(s, at.x, at.y, radius * 0.5, 0.3, 1.1)?;
                if !free_at(out, pos, radius) {
                    return None;
                }
                let size = if kind == Kind::Kelp { size.min(depth - 0.4) } else { size };
                if size <= 0.3 {
                    return None;
                }
                out.push((Inst { id, kind, variant, pos, normal, yaw, size }, radius));
                Some(pos)
            };
            // Камни у центра: на них и вокруг растут кораллы.
            let rocks = r.range(f.rocks_per_cluster.0 as f32, f.rocks_per_cluster.1 as f32 + 0.99) as u32;
            let mut stones: Vec<(Vec2, f32)> = Vec::new();
            for _ in 0..rocks {
                let at = cl.center + Vec2::from_angle(r.range(0.0, TAU)) * r.next().sqrt() * cl.radius * 0.45;
                let sz = r.range(0.8, 1.5);
                push(out, Kind::Rock, at, sz, 0.8 * sz, &mut r);
                stones.push((at, 0.8 * sz));
            }
            // Кораллы: половина вплотную к камням (будто растут на них), остальные по кругу.
            let w = f.coral_weights;
            let total: f32 = w.iter().sum::<f32>().max(1e-3);
            let kinds = [Kind::CoralBranch, Kind::CoralBrain, Kind::CoralPlate, Kind::CoralFan, Kind::CoralTube, Kind::CoralSoft];
            let n = r.range(f.coral_per_cluster.0 as f32, f.coral_per_cluster.1 as f32 + 0.99) as u32;
            for k in 0..n {
                let mut pick = r.next() * total;
                let kind = kinds.iter().zip(w).find(|(_, wk)| { pick -= wk; pick <= 0.0 }).map_or(Kind::CoralBranch, |(k, _)| *k);
                let at = match stones.get(k as usize % stones.len().max(1)).filter(|_| k % 2 == 0) {
                    Some((c, sr)) => *c + Vec2::from_angle(r.range(0.0, TAU)) * sr * r.range(0.7, 1.15),
                    None => cl.center + Vec2::from_angle(r.range(0.0, TAU)) * r.next().sqrt() * cl.radius * 0.9,
                };
                let sz = r.range(f.coral_size.0, f.coral_size.1);
                push(out, kind, at, sz, 0.35 * sz, &mut r);
            }
            // Ламинария пучками по краю кластера.
            let tufts = r.range(f.kelp_tufts_per_cluster.0 as f32, f.kelp_tufts_per_cluster.1 as f32 + 0.99) as u32;
            for _ in 0..tufts {
                let at = cl.center + Vec2::from_angle(r.range(0.0, TAU)) * cl.radius * r.range(0.85, 1.15);
                let Some(top) = (s.water)(at.x, at.y) else { continue };
                if r.next() > zone(top - (s.height)(at.x, at.y), f.kelp_depth, f.depth_blend) {
                    continue;
                }
                let h = r.range(f.kelp_height.0, f.kelp_height.1);
                push(out, Kind::Kelp, at, h, 0.3, &mut r);
            }
        }
    }
    // Одиночные заросли ламинарии на глубине, вне кластеров (по 1–3 пучка).
    let mut r = rng(&[s.seed as u64, f.seed_salt, key(chunk.x), key(chunk.y), 3]);
    let mut member = 0u32;
    for _ in 0..f.deep_kelp_per_chunk {
        let c = org + Vec2::new(r.next(), r.next()) * size;
        let n = 1 + (r.next() * 3.0) as u32;
        for _ in 0..n {
            member += 1;
            let at = c + Vec2::from_angle(r.range(0.0, TAU)) * r.range(0.0, 1.2);
            let (h, variant, yaw) = (r.range(f.kelp_height.0, f.kelp_height.1), (r.next() * 4096.0) as u32, r.range(0.0, TAU));
            if !inside(at) || clusters.iter().any(|k| k.center.distance(at) < k.radius + f.corridor_width * 0.5) {
                continue;
            }
            let Some((pos, normal, depth)) = fits(s, at.x, at.y, 0.15, 0.3, 1.0) else { continue };
            // Глубже середины зоны ламинарии — гуще.
            let deep = zone(depth, (f.kelp_depth.0 + 1.5, f.kelp_depth.1), f.depth_blend);
            if r.next() > deep || !free_at(out, pos, 0.3) {
                continue;
            }
            let id = FLORA_ID | 0xF0 << 8 | (member & 0xFF);
            out.push((Inst { id, kind: Kind::Kelp, variant, pos, normal, yaw, size: h.min(depth - 0.4) }, 0.3));
        }
    }
    out.retain(|(i, _)| i.kind != Kind::Kelp || i.size > 0.3);
    clusters
}

/// Место обломков области: самое глубокое из ровных среди случайных точек.
pub fn wreck_site(s: &Seabed, region: IVec2) -> Option<Vec3> {
    let mut r = rng(&[s.seed as u64, key(region.x), key(region.y), 500]);
    if r.next() > WRECK_CHANCE {
        return None;
    }
    let side = (WRECK_REGION * CHUNK) as f32;
    let org = region.as_vec2() * side;
    let mut best: Option<(f32, Vec3)> = None;
    for _ in 0..80 {
        let m = WRECK_RADIUS + 2.0;
        let (x, z) = (org.x + r.range(m, side - m), org.y + r.range(m, side - m));
        let Some((pos, _, depth)) = fits(s, x, z, 2.5, DEEP_START, 0.3) else { continue };
        // Площадка целиком под водой и без обрывов.
        let flat = (0..8).all(|k| {
            let d = Vec2::from_angle(k as f32 * FRAC_PI_4) * (WRECK_RADIUS - 1.5);
            (s.water)(x + d.x, z + d.y).is_some() && ((s.height)(x + d.x, z + d.y) - pos.y).abs() < 1.6
        });
        if flat && best.is_none_or(|(b, _)| depth > b) {
            best = Some((depth, pos));
        }
    }
    best.map(|b| b.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOP: f32 = 20.0;

    fn run(seed: u32, depth: f32, water: bool, free: bool, slope: f32) -> Vec<Inst> {
        let h = move |x: f32, _z: f32| TOP - depth + x * slope;
        let w = move |_: f32, _: f32| water.then_some(TOP);
        let f = move |_: Vec3, _: f32| free;
        let s = Seabed { seed, height: &h, water: &w, free: &f, avoid: &[] };
        (0..8).flat_map(|x| chunk_instances(&s, IVec2::new(x, 0))).collect()
    }

    #[test]
    fn placement_is_deterministic() {
        let a = run(5, 2.0, true, true, 0.0);
        assert!(a.len() > 20, "{}", a.len());
        assert_eq!(a, run(5, 2.0, true, true, 0.0));
        assert_ne!(a, run(6, 2.0, true, true, 0.0));
        // Номера в чанке не повторяются.
        let h = |_: f32, _: f32| TOP - 6.0;
        let w = |_: f32, _: f32| Some(TOP);
        let s = Seabed { seed: 5, height: &h, water: &w, free: &|_, _| true, avoid: &[] };
        let l = chunk_instances(&s, IVec2::ZERO);
        let ids: std::collections::HashSet<u32> = l.iter().map(|i| i.id).collect();
        assert_eq!(ids.len(), l.len());
    }

    #[test]
    fn bands_select_and_blend() {
        assert_eq!(bands(0.5, 0.0), [1.0, 0.0, 0.0]);
        assert_eq!(bands(7.5, 0.0), [0.0, 0.0, 1.0]);
        let b = bands(SHALLOW_END, 0.0);
        assert!(b[0] > 0.3 && b[1] > 0.3);
        for d in 0..80 {
            assert!((bands(d as f32 * 0.1, 0.0).iter().sum::<f32>() - 1.0).abs() < 1e-5);
        }
        let has = |l: &[Inst], k| l.iter().any(|i| i.kind == k);
        let coral = |l: &[Inst]| l.iter().any(|i| Kind::FLORA[..6].contains(&i.kind));
        let (shallow, mid, deep) = (run(5, 1.2, true, true, 0.0), run(5, 3.9, true, true, 0.0), run(5, 7.5, true, true, 0.0));
        assert!(has(&shallow, Kind::Starfish) && !coral(&shallow) && !has(&shallow, Kind::Kelp) && !has(&shallow, Kind::Rock));
        assert!(has(&mid, Kind::Kelp) && coral(&mid) && has(&mid, Kind::Rock));
        assert!(has(&deep, Kind::Kelp) && has(&deep, Kind::Vent) && !has(&deep, Kind::Starfish));
        assert!(mid.iter().filter(|i| i.kind == Kind::Kelp).all(|i| i.size <= 3.9 - 0.39));
        // Старые примитивные виды больше не ставятся.
        for old in [Kind::Coral, Kind::Grass, Kind::Anemone, Kind::Sponge, Kind::Fan, Kind::Bulb, Kind::Plate, Kind::Weed, Kind::Tower] {
            assert!(!has(&mid, old) && !has(&deep, old), "{old:?}");
        }
    }

    #[test]
    fn bad_places_are_rejected() {
        assert!(run(5, 2.0, false, true, 0.0).is_empty(), "без воды");
        assert!(run(5, 2.0, true, false, 0.0).is_empty(), "камень, навес или постройка");
        assert!(run(5, 400.0, true, true, 1.5).is_empty(), "круто");
        let h = |_: f32, _: f32| TOP - 2.0;
        let w = |_: f32, _: f32| Some(TOP);
        // Рядом с постройкой пусто, дальше растёт.
        let build = Vec3::new(16.0, 18.0, 16.0);
        let free = |p: Vec3, r: f32| p.distance(build) > BUILD_CLEAR + r;
        for c in 0..20 {
            let s = Seabed { seed: c, height: &h, water: &w, free: &free, avoid: &[(Vec2::new(5.0, 5.0), 4.0)] };
            for i in chunk_instances(&s, IVec2::ZERO) {
                assert!(i.pos.distance(build) > BUILD_CLEAR && i.pos.xz().distance(Vec2::splat(5.0)) > 4.0);
            }
        }
    }

    #[test]
    fn clusters_keep_sand_corridors_and_agree_across_chunks() {
        let f = crate::underwater::config::cfg();
        let h = |_: f32, _: f32| TOP - 3.9;
        let w = |_: f32, _: f32| Some(TOP);
        let s = Seabed { seed: 11, height: &h, water: &w, free: &|_, _| true, avoid: &[] };
        let mut all: Vec<Cluster> = Vec::new();
        let mut items = Vec::new();
        for k in 0..16 {
            let (list, cl) = chunk_content(&s, IVec2::new(k % 4, k / 4));
            items.extend(list);
            for c in cl {
                // Тот же кластер из соседнего чанка — точно такой же.
                match all.iter().find(|a| a.center.distance(c.center) < 0.01) {
                    Some(a) => assert_eq!(*a, c),
                    None => all.push(c),
                }
            }
        }
        assert!(all.len() > 8, "{}", all.len());
        for (i, a) in all.iter().enumerate() {
            for b in &all[..i] {
                let gap = a.center.distance(b.center) - a.radius - b.radius;
                assert!(gap >= f.corridor_width - 0.01, "песок между кластерами {gap}");
            }
        }
        // Номера флоры не повторяются в чанке, кораллы и камни — внутри своего кластера.
        let mut seen = std::collections::HashSet::new();
        for i in &items {
            let c = (i.pos.xz() / CHUNK as f32).floor().as_ivec2();
            assert!(seen.insert((c, i.id)), "{i:?}");
            if i.id >= FLORA_ID && i.kind != Kind::Kelp {
                assert!(all.iter().any(|k| k.center.distance(i.pos.xz()) <= k.radius * 1.3), "{i:?}");
            }
        }
    }

    #[test]
    fn vents_keep_distance_and_wrecks_need_depth() {
        let h = |_: f32, _: f32| TOP - 7.0;
        let w = |_: f32, _: f32| Some(TOP);
        let s = Seabed { seed: 9, height: &h, water: &w, free: &|_, _| true, avoid: &[] };
        let v: Vec<Vec3> = (0..36)
            .flat_map(|k| chunk_instances(&s, IVec2::new(k % 6, k / 6)))
            .filter(|i| i.kind == Kind::Vent)
            .map(|i| i.pos)
            .collect();
        assert!(v.len() > 5);
        for (i, a) in v.iter().enumerate() {
            assert!(v[..i].iter().all(|b| a.distance(*b) >= VENT_SPACING - 0.01));
        }
        assert!((0..10).any(|k| wreck_site(&s, IVec2::new(k, 0)).is_some()));
        let h = |_: f32, _: f32| TOP - 2.0;
        let s = Seabed { height: &h, ..s };
        assert!((0..10).all(|k| wreck_site(&s, IVec2::new(k, 0)).is_none()));
    }
}
