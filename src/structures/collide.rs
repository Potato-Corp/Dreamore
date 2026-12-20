//! Столкновения тела с постройками: коробки вдоль осей (стены, ступени, полы, перила)
//! и ходы заброшенной шахты (внутри хода тело не выходит за его стены и свод).

use super::geo::Box3;
use super::sites;
use bevy::prelude::*;
use std::collections::HashMap;
use std::sync::RwLock;

/// На какую ступеньку шагают без прыжка (как у построек игрока).
pub const STEP: f32 = 0.55;
const AIR_STEP: f32 = 0.06;

/// Коробки поставленных построек: номер места → (рамка всех коробок, коробки).
type Registry = HashMap<u32, (Box3, Vec<Box3>)>;
static BOXES: RwLock<Option<Registry>> = RwLock::new(None);
/// Коробки отдельных вещей (бочки, ящики, вагонетки): двигаются и пропадают.
static PROPS: RwLock<Option<HashMap<u64, Box3>>> = RwLock::new(None);

pub fn set_prop(key: u64, b: Option<Box3>) {
    if let Ok(mut g) = PROPS.write() {
        let map = g.get_or_insert_with(HashMap::new);
        match b {
            Some(b) => {
                map.insert(key, b);
            }
            None => {
                map.remove(&key);
            }
        }
    }
}

/// Коробка задевает что-то из построек или чужих вещей (кроме `skip`).
pub fn overlaps(lo: Vec3, hi: Vec3, skip: u64) -> bool {
    let hit = |b: &Box3| b.0.x < hi.x && b.1.x > lo.x && b.0.y < hi.y && b.1.y > lo.y && b.0.z < hi.z && b.1.z > lo.z;
    let props = PROPS.read().ok().is_some_and(|g| g.as_ref().is_some_and(|m| m.iter().any(|(k, b)| *k != skip && hit(b))));
    props || BOXES.read().ok().is_some_and(|g| g.as_ref().is_some_and(|m| m.values().any(|(r, list)| hit(r) && list.iter().any(hit))))
}

pub fn register(id: u32, boxes: Vec<Box3>) {
    if boxes.is_empty() {
        return;
    }
    let mut lo = Vec3::splat(f32::MAX);
    let mut hi = Vec3::splat(f32::MIN);
    for b in &boxes {
        lo = lo.min(b.0);
        hi = hi.max(b.1);
    }
    if let Ok(mut g) = BOXES.write() {
        g.get_or_insert_with(HashMap::new).insert(id, ((lo, hi), boxes));
    }
}

/// Новый мир: коробки старых построек больше не действуют.
pub fn clear() {
    if let Ok(mut g) = BOXES.write() {
        *g = None;
    }
    if let Ok(mut g) = PROPS.write() {
        *g = None;
    }
}

fn near(lo: Vec3, hi: Vec3) -> Vec<Box3> {
    let Ok(g) = BOXES.read() else { return Vec::new() };
    let empty = HashMap::new();
    let map = g.as_ref().unwrap_or(&empty);
    let hit = |b: &Box3| b.0.x <= hi.x && b.1.x >= lo.x && b.0.y <= hi.y && b.1.y >= lo.y && b.0.z <= hi.z && b.1.z >= lo.z;
    let mut out: Vec<Box3> = map.values().filter(|(r, _)| hit(r)).flat_map(|(_, list)| list.iter().filter(|b| hit(b)).copied()).collect();
    // Крыша беседки лагеря (считается по раскладке лагеря, не стирается `clear`).
    if hi.y > crate::camp::mine::MINE_TOP {
        out.extend(crate::camp::roof_boxes().into_iter().filter(|b| hit(b)));
    }
    if let Ok(p) = PROPS.read()
        && let Some(m) = p.as_ref()
    {
        out.extend(m.values().filter(|b| hit(b)).copied());
    }
    out
}

fn closest(b: &Box3, p: Vec2) -> Vec2 {
    p.clamp(b.0.xz(), b.1.xz())
}

fn under(b: &Box3, p: Vec2, r: f32) -> bool {
    closest(b, p).distance_squared(p) <= r * r
}

/// Итог шага тела.
pub struct Moved {
    pub pos: Vec3,
    /// Верх постройки под ногами.
    pub floor: Option<f32>,
    /// Упёрся головой.
    pub bumped: bool,
}

/// Ход тела радиуса `r` и роста `h` из `from` в `to`.
pub fn step(from: Vec3, to: Vec3, r: f32, h: f32, on_ground: bool) -> Moved {
    let mut pos = to;
    let mut bumped = false;
    // Ходы шахты: из прохода в стену не выйти, свод держит голову.
    // Ходы в камне держит сам камень (`camp::oldmine`, player::movement): здесь только траншея.
    if let Some((site, floor, roof)) = sites::mine_space(from)
        && floor < site.level - 0.5
        && site.to_local(from.xz()).y <= sites::TRENCH_LEN + 0.5
    {
        let ok = |p: Vec2| sites::mine_walkable(&site, site.to_local(p), r);
        if ok(from.xz()) && !ok(pos.xz()) {
            let tries = [Vec2::new(pos.x, from.z), Vec2::new(from.x, pos.z)];
            let q = tries.into_iter().find(|q| ok(*q)).unwrap_or(from.xz());
            pos.x = q.x;
            pos.z = q.y;
        }
        if pos.y + h > roof {
            pos.y = (roof - h).min(pos.y).max(floor);
            bumped = true;
        }
    }
    let step = if on_ground { STEP } else { AIR_STEP };
    let reach = Vec3::new(r + 0.6, 0.0, r + 0.6);
    let boxes = near(from.min(pos) - reach - Vec3::Y * 4.0, from.max(pos) + reach + Vec3::Y * (h + 0.5));
    if boxes.is_empty() {
        return Moved { pos, floor: None, bumped };
    }
    let feet = from.y;
    let wall = |b: &Box3| b.1.y > feet + step && b.0.y < feet + h;
    // По горизонтали — мелкими шагами, выталкивая из стен.
    let delta = pos.xz() - from.xz();
    let n = (delta.length() / 0.2).ceil().max(1.0);
    let mut p = from.xz();
    for _ in 0..n as usize {
        let old = p;
        let mut q = p + delta / n;
        for _ in 0..3 {
            for b in boxes.iter().filter(|b| wall(b)) {
                let c = closest(b, q);
                let d = q - c;
                if d.length_squared() >= r * r {
                    continue;
                }
                q = if d.length_squared() > 1e-8 {
                    c + d.normalize() * r
                } else {
                    let (lo, hi) = (b.0.xz() - Vec2::splat(r), b.1.xz() + Vec2::splat(r));
                    let out = [Vec2::new(lo.x, q.y), Vec2::new(hi.x, q.y), Vec2::new(q.x, lo.y), Vec2::new(q.x, hi.y)];
                    out.into_iter().min_by(|a, b| a.distance(q).total_cmp(&b.distance(q))).unwrap_or(q)
                };
            }
        }
        let stuck = |q: Vec2| boxes.iter().any(|b| wall(b) && closest(b, q).distance(q) < r - 0.02);
        if stuck(q) && !stuck(old) {
            break;
        }
        p = q;
    }
    pos.x = p.x;
    pos.z = p.y;
    // Потолок: самый низкий низ коробки над головой.
    let ceiling = boxes.iter().filter(|b| b.0.y >= feet + h - 0.4 && under(b, pos.xz(), r * 0.9)).map(|b| b.0.y).reduce(f32::min);
    if let Some(c) = ceiling
        && pos.y + h > c
    {
        pos.y = (c - h).min(pos.y);
        bumped = true;
    }
    // Пол: самый высокий верх под ногами, на который можно встать.
    let floor = boxes.iter().filter(|b| b.1.y <= feet.max(pos.y) + step && b.1.y > feet - 4.0 && under(b, pos.xz(), r * 0.8)).map(|b| b.1.y).reduce(f32::max);
    Moved { pos, floor, bumped }
}

/// Над точкой крыша постройки (низ коробки не выше `up` м над ней): внутри здания — ветра и песка нет.
pub fn covered(p: Vec3, up: f32) -> bool {
    let Ok(g) = BOXES.read() else { return false };
    let Some(map) = g.as_ref() else { return false };
    let above = |b: &Box3| p.x > b.0.x && p.x < b.1.x && p.z > b.0.z && p.z < b.1.z && b.1.y > p.y && b.0.y < p.y + up;
    map.values().any(|(r, list)| above(r) && list.iter().any(|b| above(b) && b.0.y > p.y))
}

/// Ближайшая коробка на луче: расстояние и вещь ли это (бочка, кровать — не стена).
/// Луч, начатый внутри коробки, её не видит.
pub fn ray(o: Vec3, d: Vec3, reach: f32) -> Option<(f32, bool)> {
    let end = o + d * reach;
    let hit = |b: &Box3| {
        let (a, c) = ((b.0 - o) / d, (b.1 - o) / d);
        let (t0, t1) = (a.min(c).max_element(), a.max(c).min_element());
        (t0 > 0.0 && t0 <= t1 && t0 <= reach).then_some(t0)
    };
    let t = near(o.min(end), o.max(end)).iter().filter_map(hit).reduce(f32::min)?;
    let prop = PROPS.read().ok().and_then(|g| g.as_ref().map(|m| m.values().filter_map(hit).any(|p| p <= t + 1e-3))).unwrap_or(false);
    Some((t, prop))
}

/// Точка внутри коробки постройки или вещи (с запасом `r` по бокам): для брошенных предметов.
pub fn solid_at(p: Vec3, r: f32) -> bool {
    let e = Vec3::new(r, 0.0, r);
    near(p - e, p + e).iter().any(|b| p.y > b.0.y && p.y < b.1.y && p.x > b.0.x - r && p.x < b.1.x + r && p.z > b.0.z - r && p.z < b.1.z + r)
}

/// Верх коробки под предметом (его низ на `bottom`), на который он ляжет.
pub fn top_under(p: Vec3, r: f32, bottom: f32) -> Option<f32> {
    let e = Vec3::new(r, 3.0, r);
    near(p - e, p + e)
        .iter()
        .filter(|b| p.x > b.0.x - r && p.x < b.1.x + r && p.z > b.0.z - r && p.z < b.1.z + r && b.1.y <= bottom + 0.3)
        .map(|b| b.1.y)
        .reduce(f32::max)
}
