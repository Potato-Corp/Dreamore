//! Где что стоит в стартовом лагере. Чистые функции от зерна мира: их зовёт рельеф
//! (`terrain::natural_height` выравнивает площадку), природа (не растёт на тропинке)
//! и сам лагерь. Беседка и вход в шахту всегда на одном месте, стога и изгибы
//! тропинки меняются от мира к миру.

use crate::world::terrain;
use bevy::math::Vec2;
use std::sync::RwLock;

/// Центр беседки.
pub const GAZEBO: Vec2 = Vec2::new(0.0, 0.0);
/// Полуширина пола беседки, м.
pub const GAZEBO_HALF: f32 = 6.0;
/// Центр вышки с лифтом.
pub const MINE: Vec2 = Vec2::new(0.0, -17.0);
/// Полуширина площадки лифта.
pub const LIFT_HALF: f32 = 1.3;
/// Высота пола беседки над площадкой, м (по нему ходят, сквозь него не копают).
pub const DECK: f32 = 0.2;

/// Над полом беседки ли точка.
pub fn on_deck(x: f32, z: f32) -> bool {
    let d = (Vec2::new(x, z) - GAZEBO).abs();
    d.x.max(d.y) < GAZEBO_HALF
}

/// Здесь нельзя копать и насыпать: пол беседки, настил и ствол шахты.
pub fn no_dig(x: f32, z: f32) -> bool {
    let m = (Vec2::new(x, z) - MINE).abs();
    let g = (Vec2::new(x, z) - GAZEBO).abs();
    g.x.max(g.y) < GAZEBO_HALF + 1.2 || m.x.max(m.y) < HOLE_HALF as f32 + 1.2 || crate::structures::sites::no_dig(x, z)
}

/// Полуширина ствола шахты (внутри обшивки), м: в нём ездит клетка.
pub const SHAFT_HALF: f32 = 1.25;
/// Полуширина дыры в земле над стволом (её закрывает дощатый настил вокруг).
pub const HOLE_HALF: i32 = 2;

/// Клетка рельефа (x..x+1, z..z+1), вырезанная под ствол.
pub fn shaft_cell(x: i32, z: i32) -> bool {
    let (cx, cz) = (MINE.x as i32, MINE.y as i32);
    x >= cx - HOLE_HALF && x < cx + HOLE_HALF && z >= cz - HOLE_HALF && z < cz + HOLE_HALF
}

/// Точка над стволом (внутри обшивки).
pub fn in_shaft(x: f32, z: f32) -> bool {
    (x - MINE.x).abs() < SHAFT_HALF && (z - MINE.y).abs() < SHAFT_HALF
}

/// Дальше этого от центра лагерь рельеф не трогает (быстрый отсев).
const REACH: f32 = 48.0;
/// Ширина выравнивания вокруг построек, м.
const BLEND: f32 = 9.0;

#[derive(Clone, Debug)]
pub struct Layout {
    seed: u32,
    /// Высота площадки лагеря.
    pub level: f32,
    /// Центр стоянки со стогами.
    pub hay: Vec2,
    /// Куда смотрит стоянка (угол поворота вокруг вертикали).
    pub hay_yaw: f32,
    /// Две тропинки ломаными: к шахте и к стогам.
    pub paths: [Vec<Vec2>; 2],
    /// Стороны беседки с проходом: 0 −Z, 1 +X, 2 +Z, 3 −X.
    pub doors: Vec<usize>,
    /// Пирс: точка на берегу и направление в море (`None` — берега поблизости нет).
    pub pier: Option<(Vec2, Vec2)>,
}

static CACHE: RwLock<Option<Layout>> = RwLock::new(None);

fn hash(a: u32, b: u32) -> f32 {
    let mut h = a.wrapping_mul(0x9E37_79B9) ^ b.wrapping_mul(0x85EB_CA6B) ^ 0x27d4_eb2f;
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    (h & 0xffff) as f32 / 65535.0
}

/// Середина стороны беседки `side` (чуть снаружи).
pub fn door_point(side: usize) -> Vec2 {
    let d = GAZEBO_HALF + 0.3;
    GAZEBO
        + match side {
            0 => Vec2::new(0.0, -d),
            1 => Vec2::new(d, 0.0),
            2 => Vec2::new(0.0, d),
            _ => Vec2::new(-d, 0.0),
        }
}

/// Плавная кривая от `a` к `b` через смещённую вбок середину, с мелкой «дрожью» тропинки.
fn bezier(a: Vec2, b: Vec2, bend: f32, seed: u32) -> Vec<Vec2> {
    let dir = (b - a).normalize_or(Vec2::Y);
    let side = dir.perp();
    let c = (a + b) * 0.5 + side * bend;
    let n = 18;
    (0..=n)
        .map(|i| {
            let t = i as f32 / n as f32;
            let p = a * (1.0 - t) * (1.0 - t) + c * 2.0 * t * (1.0 - t) + b * t * t;
            // Концы точно у построек, середина виляет.
            let wiggle = (hash(seed, i as u32) - 0.5) * 0.7 * (t * (1.0 - t) * 4.0);
            p + side * wiggle
        })
        .collect()
}

/// Пирс: длина, полуширина дорожки, площадка на конце (длина и полуширина), м.
pub const PIER_LEN: f32 = 20.0;
pub const PIER_HALF: f32 = 1.125;
pub const PIER_HEAD: f32 = 4.0;
pub const PIER_HEAD_HALF: f32 = 3.5;
/// Настил выше воды на столько: волны его не заливают.
pub const PIER_Y: f32 = crate::water::WATER_Y + 0.8;

/// Ближайший к беседке берег, за которым сразу глубоко и море тянется дальше.
fn find_pier(hay: Vec2) -> Option<(Vec2, Vec2)> {
    // Сначала хороший берег; если такого нет — любой, где конец пирса над водой.
    pier_spot(hay, 36, 1.3).or_else(|| pier_spot(hay, 22, 0.6)).or_else(|| pier_spot(hay, 20, 0.2))
}

fn pier_spot(hay: Vec2, far: i32, depth: f32) -> Option<(Vec2, Vec2)> {
    let h = |p: Vec2| terrain::raw_height(p.x.round() as i32, p.y.round() as i32);
    let mut best: Option<(f32, Vec2, Vec2)> = None;
    for k in 0..72 {
        let dir = Vec2::from_angle(k as f32 / 72.0 * std::f32::consts::TAU);
        // Все места по лучу, где берег опускается до настила: первый пруд может не подойти.
        for r in 26..215 {
            let r = r as f32;
            if best.is_some_and(|b| r >= b.0) {
                break;
            }
            let start = GAZEBO + dir * (r - 1.0);
            if start.abs().max_element() > 225.0 {
                break;
            }
            let y = h(start);
            let on_land = y > PIER_Y - 0.4 && y < PIER_Y + 0.9 && h(start + dir) < PIER_Y + 0.3;
            let clear = start.distance(hay) > 14.0 && start.distance(MINE) > 14.0;
            if on_land
                && clear
                && (8..=far).step_by(2).all(|s| h(start + dir * s as f32) < crate::water::WATER_Y - if s >= 14 { depth } else { 0.2 })
            {
                best = Some((r, start, dir));
            }
        }
    }
    best.map(|b| (b.1, b.2))
}

/// Точка в осях пирса: вдоль от берега и вбок.
fn pier_local(l: &Layout, p: Vec2) -> Option<Vec2> {
    l.pier.map(|(a, d)| Vec2::new((p - a).dot(d), (p - a).dot(d.perp())))
}

/// Над настилом пирса ли точка.
pub fn on_pier(x: f32, z: f32) -> bool {
    with(|l| {
        pier_local(l, Vec2::new(x, z)).is_some_and(|q| {
            (0.0..=PIER_LEN).contains(&q.x) && q.y.abs() <= if q.x > PIER_LEN - PIER_HEAD { PIER_HEAD_HALF } else { PIER_HALF }
        })
    })
}

/// Пирс с запасом `pad` (ничего не растёт).
pub fn near_pier(x: f32, z: f32, pad: f32) -> bool {
    with(|l| {
        pier_local(l, Vec2::new(x, z)).is_some_and(|q| {
            (-pad..=PIER_LEN + pad).contains(&q.x) && q.y.abs() <= pad + if q.x > PIER_LEN - PIER_HEAD - pad { PIER_HEAD_HALF } else { PIER_HALF }
        })
    })
}

fn build(seed: u32) -> Layout {
    let level = terrain::raw_height(0, 0);
    // Стога — в стороне от шахты: угол от направления на шахту 70..290°.
    let angle = (70.0 + 220.0 * hash(seed, 1)).to_radians();
    let dist = 14.0 + 3.0 * hash(seed, 2);
    let hay = GAZEBO + Vec2::new(angle.sin(), -angle.cos()) * dist;
    let hay_yaw = hash(seed, 3) * std::f32::consts::TAU;
    // Проход к стогам — со стороны беседки, ближней к ним.
    let to_hay = hay - GAZEBO;
    let hay_side = if to_hay.x.abs() > to_hay.y.abs() {
        if to_hay.x > 0.0 { 1 } else { 3 }
    } else if to_hay.y > 0.0 {
        2
    } else {
        0
    };
    let mut doors = vec![0];
    if hay_side != 0 {
        doors.push(hay_side);
    }
    let bend = |k: u32| (hash(seed, k) - 0.5) * 6.0;
    let mine_path = bezier(door_point(0), MINE + Vec2::new(0.0, LIFT_HALF + 0.9), bend(4), seed ^ 0x51);
    let start = door_point(hay_side);
    let end = hay - to_hay.normalize_or(Vec2::Y) * 3.2;
    let hay_path = bezier(start, end, bend(5), seed ^ 0xA7);
    Layout {
        seed,
        level,
        hay,
        hay_yaw,
        paths: [mine_path, hay_path],
        doors,
        pier: find_pier(hay),
    }
}

/// Забыть планировку: мир патча и мир 1 видят одно зерно, а лагерь у них разный.
pub fn forget() {
    if let Ok(mut g) = CACHE.write() {
        *g = None;
    }
}

/// Планировка лагеря для текущего зерна (считается один раз на мир).
pub fn get() -> Layout {
    let seed = terrain::world_seed();
    if let Ok(g) = CACHE.read()
        && let Some(l) = g.as_ref()
        && l.seed == seed
    {
        return l.clone();
    }
    let l = crate::patchworld::outside(|| build(seed));
    if let Ok(mut g) = CACHE.write() {
        *g = Some(l.clone());
    }
    l
}

/// То же без копии: функция `f` получает ссылку (для частых вызовов из рельефа).
fn with<R>(f: impl FnOnce(&Layout) -> R) -> R {
    let seed = terrain::world_seed();
    if let Ok(g) = CACHE.read()
        && let Some(l) = g.as_ref()
        && l.seed == seed
    {
        return f(l);
    }
    f(&get())
}

fn seg_dist(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

/// Расстояние до ближайшей тропинки.
fn path_dist(l: &Layout, p: Vec2) -> f32 {
    l.paths
        .iter()
        .flat_map(|path| path.windows(2).map(move |w| seg_dist(p, w[0], w[1])))
        .fold(f32::MAX, f32::min)
}

/// Расстояние до построек (0 и меньше — на самой постройке).
fn build_dist(l: &Layout, p: Vec2) -> f32 {
    let g = (p - GAZEBO).abs();
    let gazebo = g.x.max(g.y) - (GAZEBO_HALF + 1.0);
    let m = (p - MINE).abs();
    let mine = m.x.max(m.y) - (LIFT_HALF + 2.5);
    let hay = p.distance(l.hay) - 5.0;
    gazebo.min(mine).min(hay)
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Высота с учётом площадки лагеря: постройки и тропинка стоят ровно, вокруг плавный переход.
pub fn flatten(x: f32, z: f32, h: f32) -> f32 {
    if x.abs() > REACH || z.abs() > REACH {
        return h;
    }
    with(|l| {
        let p = Vec2::new(x, z);
        let d = build_dist(l, p).min(path_dist(l, p) - 1.2);
        let w = 1.0 - smooth(0.0, BLEND, d);
        h + (l.level - h) * w
    })
}

/// Насколько точка на тропинке (0..1): для цвета земли и травы.
pub fn path_weight(x: f32, z: f32) -> f32 {
    if x.abs() > REACH || z.abs() > REACH {
        return 0.0;
    }
    with(|l| {
        let p = Vec2::new(x, z);
        // Неровный край: ширина тропинки гуляет.
        let edge = 0.75 + 0.25 * terrain::fbm(x * 0.6, z * 0.6, 2, 301);
        1.0 - smooth(edge * 0.7, edge, path_dist(l, p))
    })
}

/// Здесь не растут пальмы, кусты и камни: постройки и тропинка с запасом.
pub fn keep_clear(x: f32, z: f32) -> bool {
    if near_pier(x, z, 1.6) {
        return true;
    }
    if x.abs() > REACH || z.abs() > REACH {
        return false;
    }
    with(|l| {
        let p = Vec2::new(x, z);
        build_dist(l, p) < 2.5 || path_dist(l, p) < 2.2
    })
}

/// Здесь нет травы: под полом беседки, у лифта, у стогов и на тропинке.
pub fn no_grass(x: f32, z: f32) -> bool {
    if near_pier(x, z, 0.2) {
        return true;
    }
    if x.abs() > REACH || z.abs() > REACH {
        return false;
    }
    let p = Vec2::new(x, z);
    let g = (p - GAZEBO).abs();
    let m = (p - MINE).abs();
    g.x.max(g.y) < GAZEBO_HALF + 0.2
        || m.x.max(m.y) < LIFT_HALF + 0.9
        || path_weight(x, z) > 0.35
        || with(|l| p.distance(l.hay) < 3.6)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Глобальное зерно в тестах не трогаем (другие тесты идут параллельно на зерне 0).

    /// Где стога и как повёрнуты (для снимков): `cargo test print_hay -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn print_hay() {
        let l = build(0);
        println!("hay {:?} yaw {} ground {}", l.hay, l.hay_yaw, terrain::raw_height(l.hay.x as i32, l.hay.y as i32));
    }

    #[test]
    fn hay_never_stands_on_mine_or_gazebo() {
        for seed in 0..200 {
            let l = build(seed);
            assert!(l.hay.distance(MINE) > 9.0, "зерно {seed}: стога у шахты");
            assert!(l.hay.distance(GAZEBO) > 9.0, "зерно {seed}: стога у беседки");
            assert!(l.doors.contains(&0));
        }
    }

    #[test]
    fn pier_starts_on_land_and_ends_over_deep_water() {
        let l = get();
        let (a, d) = l.pier.expect("на зерне 0 берег есть");
        let h = |s: f32| terrain::raw_height((a + d * s).x.round() as i32, (a + d * s).y.round() as i32);
        assert!(h(0.0) > PIER_Y - 0.4 && h(PIER_LEN) < crate::water::WATER_Y - 1.2);
        let end = a + d * (PIER_LEN - 1.0);
        assert!(on_pier(end.x, end.y) && !on_pier(a.x - d.x * 2.0, a.y - d.y * 2.0));
        println!("пирс {a} -> {d}");
    }

    #[test]
    fn camp_ground_is_flat_and_paths_differ_between_worlds() {
        let a = get();
        for (x, z) in [(0, 0), (2, -2), (0, -17), (1, -16)] {
            let h = terrain::natural_height(x, z);
            assert!((h - a.level).abs() < 0.05, "({x},{z}) {h} vs {}", a.level);
        }
        assert_ne!(build(3).paths[0][9], build(4).paths[0][9]);
    }
}
