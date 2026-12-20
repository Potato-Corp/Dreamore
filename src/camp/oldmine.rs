//! Заброшенные шахты построек (docs/archive/STRUCTURES_FEEDBACK.md, этап B второго отзыва): ходы
//! в объёме породы, как шахта лагеря — плиты на стенах, выступы руды, крепи с лампами,
//! стены и пол копаются киркой. Объём свой у каждой шахты, в осях постройки
//! (`Site::to_local`, y — от площадки). Всё выше `mine::MINE_TOP`: остальная игра
//! не путает эти ходы с шахтой лагеря.

use super::mine::{self, VOXEL, Volume};
use super::ore::Mineral;
use crate::structures::sites::{self, FLOOR_GAP, Kind, LIFT_SHAFT, OldTunnel, SHAFT_HALF, Site, TRENCH_LEN};
use crate::world::terrain;
use bevy::prelude::*;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};

/// Камень под полом ходов и над ним в объёме, м.
const BELOW: f32 = 3.0;
const ABOVE: f32 = 4.0;
/// Камень вокруг ходов, м.
const MARGIN: f32 = 3.0;
/// Объём начинается чуть раньше конца траншеи: ход открыт в неё (портал).
const START_Z: f32 = 8.5;
/// Земли над сводом не меньше, м, иначе необязательный ход здесь не прорезается.
const ROOF_SOIL: f32 = 1.3;
/// Ближе к поверхности кирка не копает, м.
const KEEP_SOIL: f32 = 1.2;
/// Радиус шара, который вынимает кирка, м (как в шахте лагеря).
pub const DIG_R: f32 = 1.0;
/// Номера выступов руды: `ORE_BASE` + постройка × 100 + номер.
pub const ORE_BASE: u32 = 400_000;

/// Одна шахта: место и камень.
pub struct Old {
    pub site: Site,
    pub v: Volume,
}

type Cache = Option<(u32, HashMap<u32, Arc<Old>>)>;
static OLD: RwLock<Cache> = RwLock::new(None);
static PRISTINE: RwLock<Cache> = RwLock::new(None);
static MINES: RwLock<Option<(u32, Vec<Site>)>> = RwLock::new(None);
/// Раскопки игрока: (мир, [(постройка, центр в её осях, радиус)]).
type DigList = (u32, Vec<(u32, Vec3, f32)>);
static DIGS: Mutex<DigList> = Mutex::new((0, Vec::new()));

/// Пол ходов в осях постройки.
pub fn floor() -> f32 {
    -sites::MINE_DROP
}

/// Угол объёма и число узлов (оси постройки). У шахты с лифтом объём глубже на её этажи.
fn grid(site: &Site) -> (Vec3, IVec3) {
    let (lo, hi) = sites::old_tunnels_rect();
    let lo = Vec2::new((lo.x - MARGIN).floor(), START_Z);
    let hi = hi + Vec2::splat(MARGIN);
    let below = BELOW + (site.mine_floors() - 1) as f32 * FLOOR_GAP;
    let o = Vec3::new(lo.x, floor() - below, lo.y);
    let n = IVec3::new(((hi.x - lo.x) / VOXEL).ceil() as i32 + 1, ((below + ABOVE) / VOXEL).round() as i32 + 1, ((hi.y - lo.y) / VOXEL).ceil() as i32 + 1);
    (o, n)
}

/// Верх объёма (оси постройки).
fn top(site: &Site) -> f32 {
    let (o, n) = grid(site);
    o.y + (n.y - 1) as f32 * VOXEL
}

/// Шахта с лифтом.
pub fn has_lift(site: &Site) -> bool {
    site.mine_floors() > 1
}

/// Пол этажа `k` (оси постройки): 0 — верхний.
pub fn level_floor(k: usize) -> f32 {
    floor() - k as f32 * FLOOR_GAP
}

/// Ствол лифта: от пола нижнего этажа до свода зала.
fn shaft_sdf(q: Vec3, site: &Site) -> f32 {
    if !has_lift(site) {
        return 9.0;
    }
    let lo = level_floor(site.mine_floors() - 1);
    let hi = floor() + 3.0;
    let d = (q.xz() - LIFT_SHAFT).abs() - Vec2::splat(SHAFT_HALF);
    let dy = (lo - q.y).max(q.y - hi);
    let dx = d.x.max(d.y);
    Vec3::new(d.x.max(0.0), dy.max(0.0), d.y.max(0.0)).length() + dx.max(dy).min(0.0)
}

/// Высота площадки лифта (оси постройки) у каждой шахты: (мир, id → y).
static LIFT_Y: Mutex<(u32, Vec<(u32, f32)>)> = Mutex::new((0, Vec::new()));

/// Где сейчас площадка лифта шахты (оси постройки). Сначала — на верхнем этаже.
pub fn lift_y(id: u32) -> f32 {
    let seed = terrain::world_seed();
    LIFT_Y.lock().ok().and_then(|g| if g.0 == seed { g.1.iter().find(|(i, _)| *i == id).map(|(_, y)| *y) } else { None }).unwrap_or(floor())
}

pub fn set_lift_y(id: u32, y: f32) {
    let seed = terrain::world_seed();
    if let Ok(mut g) = LIFT_Y.lock() {
        if g.0 != seed {
            *g = (seed, Vec::new());
        }
        match g.1.iter_mut().find(|(i, _)| *i == id) {
            Some(e) => e.1 = y,
            None => g.1.push((id, y)),
        }
    }
}

/// Точка над площадкой лифта (оси постройки).
pub fn in_shaft(l: Vec3) -> bool {
    (l.xz() - LIFT_SHAFT).abs().max_element() < SHAFT_HALF - 0.05
}

/// Шахта с лифтом рядом с точкой мира и точка в её осях.
pub fn lift_near(p: Vec3, r: f32) -> Option<(Site, Vec3)> {
    mines().into_iter().filter(has_lift).find_map(|s| {
        let l = local(&s, p);
        ((l.xz() - LIFT_SHAFT).length() < r && l.y > level_floor(s.mine_floors() - 1) - 1.0 && l.y < floor() + 3.5).then_some((s, l))
    })
}

pub fn local(site: &Site, p: Vec3) -> Vec3 {
    let l = site.to_local(p.xz());
    Vec3::new(l.x, p.y - site.level, l.y)
}

pub fn world(site: &Site, l: Vec3) -> Vec3 {
    site.origin() + site.rot() * l
}

/// Земля над точкой (оси постройки, высота от площадки).
fn soil(site: &Site, l: Vec2) -> f32 {
    let w = site.to_world(l);
    terrain::natural_height(w.x.round() as i32, w.y.round() as i32) - site.level
}

/// Расстояние со знаком до хода (меньше нуля — внутри).
fn tunnel_sdf(q: Vec3, t: &OldTunnel) -> f32 {
    let ab = t.b - t.a;
    let s = if ab.length_squared() > 1e-6 { ((q.xz() - t.a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
    let side = (q.xz() - (t.a + ab * s)).length();
    let v = q.y - floor() - t.y;
    let dx = side - t.w;
    let dy = (-v).max(v - t.h);
    Vec2::new(dx.max(0.0), dy.max(0.0)).length() + dx.max(dy).min(0.0)
}

/// Прорезан ли ход над этой точкой (необязательные — только под толстой землёй).
fn open_here(site: &Site, t: &OldTunnel, l: Vec2) -> bool {
    t.sure || soil(site, l) >= floor() + t.h + ROOF_SOIL
}

/// Камень шахты без раскопок.
pub fn pristine_volume(site: &Site) -> Volume {
    let (o, n) = grid(site);
    let mut v = Volume::solid_block(o, n);
    let tunnels = site.old_tunnels();
    let amp = super::mine_gen::params().wall_noise;
    for k in 0..n.z {
        for i in 0..n.x {
            let col = Vec2::new(o.x + i as f32 * VOXEL, o.z + k as f32 * VOXEL);
            let open: Vec<&OldTunnel> = tunnels.iter().filter(|t| open_here(site, t, col)).collect();
            for j in 0..n.y {
                let p = o + IVec3::new(i, j, k).as_vec3() * VOXEL;
                let mut d = open.iter().map(|t| tunnel_sdf(p, t)).fold(3.0f32, f32::min).min(shaft_sdf(p, site));
                if d.abs() <= 2.5 {
                    // Стены чуть неровные, пол ровный (как в шахте лагеря).
                    let fy = tunnels.iter().map(|t| floor() + t.y).filter(|y| *y <= p.y + 0.5).fold(floor() - 99.0, f32::max);
                    let f = ((p.y - fy - 0.3) / 0.8).clamp(0.1, 1.0);
                    let s = site.id.wrapping_mul(7);
                    let nz = (mine::noise3(p * 0.3, 11 + s) - 0.5) * 2.0 * amp + (mine::noise3(p * 0.9, 12 + s) - 0.5) * amp * 0.4;
                    d += nz * f + 0.037;
                }
                // Края объёма — камень (кроме стороны портала).
                if i == 0 || i == n.x - 1 || j == 0 || j == n.y - 1 || k == n.z - 1 {
                    d = d.max(0.5);
                }
                v.set(i, j, k, d);
            }
        }
    }
    v
}

/// Не трогать узел: у портала и у самой поверхности.
fn keep_node(site: &Site, p: Vec3) -> bool {
    p.z < TRENCH_LEN + 0.6 || p.y > soil(site, p.xz()) - KEEP_SOIL
}

fn mines() -> Vec<Site> {
    // Поставленные командой /place шахты добавляются к списку: ключ меняется вместе с ним.
    let seed = terrain::world_seed() ^ (sites::revision() << 24);
    if let Ok(g) = MINES.read()
        && let Some((s, l)) = g.as_ref()
        && *s == seed
    {
        return l.clone();
    }
    let list: Vec<Site> = sites::all().into_iter().filter(|s| s.kind == Kind::Mine).collect();
    if let Ok(mut g) = MINES.write() {
        *g = Some((seed, list.clone()));
    }
    list
}

fn cached(lock: &RwLock<Cache>, id: u32, with_digs: bool) -> Option<Arc<Old>> {
    let seed = terrain::world_seed();
    if let Ok(g) = lock.read()
        && let Some((s, m)) = g.as_ref()
        && *s == seed
        && let Some(o) = m.get(&id)
    {
        return Some(o.clone());
    }
    let site = mines().into_iter().find(|s| s.id == id)?;
    let mut v = pristine_volume(&site);
    if with_digs {
        let digs = DIGS.lock().ok()?;
        if digs.0 == seed {
            for (sid, c, r) in &digs.1 {
                if *sid == id {
                    v.carve(*c, *r, false, 1, |p| keep_node(&site, p));
                }
            }
        }
    }
    let old = Arc::new(Old { site, v });
    if let Ok(mut g) = lock.write() {
        if g.as_ref().is_none_or(|(s, _)| *s != seed) {
            *g = Some((seed, HashMap::new()));
        }
        if let Some((_, m)) = g.as_mut() {
            m.insert(id, old.clone());
        }
    }
    Some(old)
}

/// Шахта с раскопками.
pub fn get(id: u32) -> Option<Arc<Old>> {
    cached(&OLD, id, true)
}

/// Шахта без раскопок (по ней расставлены руда и крепи).
pub fn pristine(id: u32) -> Option<Arc<Old>> {
    cached(&PRISTINE, id, false)
}

/// Шахта, в ходах (или камне) которой точка мира. Выше уровня земли и в траншее — нет.
fn at(p: Vec3) -> Option<Arc<Old>> {
    for site in mines() {
        if site.pos.distance_squared(p.xz()) > 90.0 * 90.0 {
            continue;
        }
        let (o, n) = grid(&site);
        let hi = o + (n - IVec3::ONE).as_vec3() * VOXEL;
        let l = local(&site, p);
        if l.x > o.x && l.x < hi.x && l.z > TRENCH_LEN && l.z < hi.z && l.y > o.y && l.y < top(&site) && p.y < terrain::surface_y(p.x, p.z) - 0.3 {
            return get(site.id);
        }
    }
    None
}

/// Точка в объёме какой-нибудь заброшенной шахты.
pub fn inside(p: Vec3) -> bool {
    at(p).is_some()
}

/// Камень ли в точке; вне шахт — да.
pub fn solid(p: Vec3) -> bool {
    at(p).is_none_or(|m| m.v.density(local(&m.site, p)) > -mine::SKIN)
}

/// Пол под точкой в ходах шахты.
pub fn ground(p: Vec3) -> Option<f32> {
    let m = at(p)?;
    let l = local(&m.site, p);
    // Площадка лифта в стволе: стоим на ней, пока не ниже её.
    if has_lift(&m.site) && in_shaft(l) {
        let py = lift_y(m.site.id);
        if l.y > py - 0.5 {
            return Some(py + m.site.level);
        }
    }
    // В самом камне (не в ходе) — не наша забота.
    if m.v.density(l + Vec3::Y * 0.3) > 0.0 && m.v.density(l + Vec3::Y * 1.0) > 0.0 {
        return None;
    }
    Some(floor_at(&m.v, l) + m.site.level)
}

/// Пол под точкой (оси постройки): первый камень под коленями. Граница — нулевая плотность,
/// как у видимой поверхности (у шахты лагеря пол с запасом `SKIN`, тут предметы и рельсы
/// стоят на ровном полу ходов, и тело висело бы над ним).
pub fn floor_at(v: &Volume, p: Vec3) -> f32 {
    let mut y = p.y + 0.55;
    let mut air = false;
    for _ in 0..120 {
        if v.density(p.with_y(y)) <= 0.0 {
            air = true;
        } else if air {
            let (mut lo, mut hi) = (y, y + 0.1);
            for _ in 0..6 {
                let m = (lo + hi) * 0.5;
                if v.density(p.with_y(m)) > 0.0 { lo = m } else { hi = m }
            }
            return lo;
        }
        y -= 0.1;
    }
    if air { y } else { p.y }
}

/// Свод над точкой (не дальше 6 м).
pub fn ceiling(p: Vec3) -> Option<f32> {
    let m = at(p)?;
    m.v.ceiling_over(local(&m.site, p), 6.0).map(|y| y + m.site.level)
}

/// Выталкивает тело радиуса `r` (ноги в `pos`) из стен.
pub fn collide(pos: Vec3, r: f32) -> Vec3 {
    let Some(m) = at(pos) else { return pos };
    let l = local(&m.site, pos);
    let out = m.v.collide(l, r);
    world(&m.site, out)
}

/// Как `mine::collide_step`: стена останавливает или уводит вбок, но не отбрасывает назад.
pub fn collide_step(from: Vec3, pos: Vec3, r: f32) -> Vec3 {
    let out = collide(pos, r);
    let step = (pos - from).xz();
    if step.length_squared() < 1e-8 || (out - from).xz().dot(step) >= 0.0 {
        return out;
    }
    if collide(from, r).xz().distance(from.xz()) > 0.01 {
        return out;
    }
    // Стена против шага: идём только вдоль неё (иначе по диагонали тело прилипало к стене).
    // На бугре стены касательная тоже упирается: тогда половина её или шаг по одной оси.
    let n = (out - pos).xz().normalize_or_zero();
    let along = step - n * step.dot(n);
    for t in [along, along * 0.5, Vec2::new(step.x, 0.0), Vec2::new(0.0, step.y)] {
        if t.length_squared() < 1e-6 {
            continue;
        }
        let q = collide(Vec3::new(from.x + t.x, pos.y, from.z + t.y), r);
        if (q - from).xz().dot(step) > 1e-5 {
            return q;
        }
    }
    out.with_x(from.x).with_z(from.z)
}

/// Как `mine::can_stand`: на новой высоте пола тело не упирается в стену. Иначе у стены ноги
/// «влезают» на скруглённый низ стены, а стена отталкивает тело назад — камера трясётся.
pub fn can_stand(from: Vec3, pos: Vec3, feet: f32, floor: f32, r: f32, step_up: f32) -> bool {
    if floor > feet + step_up {
        return false;
    }
    // Любой подъём проверяем: у стены пол растёт по миллиметрам, и уже на 3 мм выше
    // стена отбрасывала тело на 15 см назад.
    if floor <= feet + 0.0005 {
        return true;
    }
    let lifted = collide(pos.with_y(floor), r);
    let step = (pos - from).xz().normalize_or_zero();
    (lifted - pos).xz().dot(step) > -0.002
}

/// Шаг у стены: если встать на `pos` нельзя (`can_stand`), пробуем только вдоль стены,
/// иначе стоим на месте. `ground` — пол под точкой. Возвращает новое место (y как у `pos`).
pub fn step_along(from: Vec3, pos: Vec3, feet: f32, r: f32, step_up: f32, ground: impl Fn(Vec3) -> f32) -> Vec3 {
    let g = ground(pos.with_y(feet));
    if can_stand(from, pos, feet, g, r, step_up) {
        return pos;
    }
    let n = (collide(pos.with_y(g), r) - pos).xz().normalize_or_zero();
    let step = (pos - from).xz();
    let along = step - n * step.dot(n);
    if n != Vec2::ZERO && along.length_squared() > 1e-6 {
        let q = Vec3::new(from.x + along.x, pos.y, from.z + along.y);
        if can_stand(from, q, feet, ground(q.with_y(feet)), r, step_up) {
            return q;
        }
    }
    Vec3::new(from.x, pos.y, from.z)
}

/// Насколько темно в точке: 0 снаружи и в траншее, 1 в ходах (плавно за первые метры от портала).
pub fn darkness(p: Vec3) -> f32 {
    let mut best: f32 = 0.0;
    for site in mines() {
        if site.pos.distance_squared(p.xz()) > 90.0 * 90.0 {
            continue;
        }
        let (o, n) = grid(&site);
        let hi = o + (n - IVec3::ONE).as_vec3() * VOXEL;
        let l = local(&site, p);
        if l.x > o.x && l.x < hi.x && l.z < hi.z && l.y > o.y && l.y < floor() + 4.0 {
            best = best.max(((l.z - TRENCH_LEN + 0.5) / 4.0).clamp(0.0, 1.0));
        }
    }
    best
}

/// Плоскость начала ходов ближайшей шахты: (направление вглубь x, z, сдвиг). `dot(xz, dir) - сдвиг` —
/// сколько метров от портала вглубь (меньше нуля — улица).
pub fn portal(p: Vec3) -> Vec3 {
    let Some(site) = mines().into_iter().min_by(|a, b| a.pos.distance_squared(p.xz()).total_cmp(&b.pos.distance_squared(p.xz()))) else {
        return Vec3::ZERO;
    };
    let dir = (site.rot() * Vec3::Z).xz();
    Vec3::new(dir.x, dir.y, dir.dot(site.pos) + TRENCH_LEN - 0.5)
}

/// Держится ли выступ (точка на стене, `up` — наружу из камня) за камень.
pub fn attached(p: Vec3, up: Vec3) -> bool {
    let Some(m) = at(p).or_else(|| at(p - up * 0.3)) else { return true };
    let l = local(&m.site, p);
    let n = m.site.rot().inverse() * up;
    m.v.density(l - n * 0.3) > -0.1
}

/// Вынуть шар камня (центр в мире). Возвращает (постройка, вынутый объём, задетые куски).
pub fn dig(center: Vec3, r: f32) -> Option<(u32, f32, Vec<IVec3>)> {
    let m = at(center)?;
    let site = m.site;
    let l = local(&site, center);
    let mut v = m.v.clone();
    let (got, chunks) = v.carve(l, r, false, 1, |p| keep_node(&site, p));
    if got <= 0.0 && chunks.is_empty() {
        return None;
    }
    let seed = terrain::world_seed();
    if let Ok(mut d) = DIGS.lock() {
        if d.0 != seed {
            *d = (seed, Vec::new());
        }
        d.1.push((site.id, l, r));
    }
    if let Ok(mut g) = OLD.write()
        && let Some((s, map)) = g.as_mut()
        && *s == seed
    {
        map.insert(site.id, Arc::new(Old { site, v }));
    }
    Some((site.id, got, chunks))
}

/// Раскопки текущего мира — для сохранения.
pub fn digs() -> Vec<(u32, Vec3, f32)> {
    let seed = terrain::world_seed();
    DIGS.lock().map(|d| if d.0 == seed { d.1.clone() } else { Vec::new() }).unwrap_or_default()
}

/// Раскопки из сохранения (камень пересоберётся при обращении).
pub fn set_digs(seed: u32, list: Vec<(u32, Vec3, f32)>) {
    if let Ok(mut d) = DIGS.lock() {
        *d = (seed, list);
    }
    if let Ok(mut g) = OLD.write() {
        *g = None;
    }
}

/// Выступы руды шахты: номер, минерал, место в мире (ось Y — из камня наружу).
pub fn ore_spots(id: u32) -> Vec<(u32, Mineral, Transform)> {
    let Some(m) = pristine(id) else { return Vec::new() };
    let site = m.site;
    let mut r = crate::seacave::plan::Rng::new(site.seed ^ 0x01D_0E5);
    let mut out: Vec<(u32, Mineral, Transform)> = Vec::new();
    let mut k = 0u32;
    for t in site.old_tunnels().iter() {
        let level = (-t.y / FLOOR_GAP).round() as usize;
        let len = t.a.distance(t.b);
        let along = (t.b - t.a).normalize_or(Vec2::Y);
        let side = along.perp();
        let steps = ((len / 3.2).floor() as i32).max(1);
        for s in 0..=steps {
            k += 1;
            if r.next() > 0.5 {
                continue;
            }
            // Между крепями (они через 3 м от начала хода).
            let c = t.a + along * (s as f32 * 3.2 + 0.8).min(len);
            let wall = if r.next() < 0.5 { side } else { -side };
            let y = floor() + t.y + r.range(0.3, 1.7);
            let from = Vec3::new(c.x, y, c.y);
            if m.v.density(from) > -0.2 {
                continue;
            }
            let dir = Vec3::new(wall.x, 0.0, wall.y);
            let mut d = 0.2;
            while d < t.w + 2.0 && m.v.density(from + dir * d) <= 0.0 {
                d += 0.05;
            }
            if d >= t.w + 2.0 || from.z < TRENCH_LEN + 2.0 {
                continue;
            }
            let hit = from + dir * d;
            let n = (-m.v.grad(hit)).normalize_or(-dir);
            if n.y.abs() > 0.5 || out.iter().any(|(_, _, tf)| tf.translation.distance(world(&site, hit)) < 2.2) {
                continue;
            }
            let sc = r.range(1.4, 1.9);
            let rot = Quat::from_rotation_arc(Vec3::Y, n) * Quat::from_rotation_y(r.range(0.0, std::f32::consts::TAU));
            let tf = Transform::from_translation(world(&site, hit - n * 0.06 * sc)).with_rotation(site.rot() * rot).with_scale(Vec3::splat(sc));
            out.push((ORE_BASE + site.id * 100 + k, Mineral::pick_at(r.next(), level.min(2)), tf));
        }
    }
    out
}

/// Корень постройки-шахты (ставит `structures::sync`): к нему цепляются стены.
#[derive(Component)]
pub struct OldMineRoot(pub u32);

/// Стены уже поставлены.
#[derive(Component)]
struct Rocked;

/// Кусок стен: шахта, кусок, плиты (иначе сплошной камень).
#[derive(Component)]
struct OldRock(u32, IVec3);

/// Удар киркой по камню заброшенной шахты (`mining::strike`).
#[derive(Message, Clone, Copy)]
pub struct OldDig {
    pub at: Vec3,
    pub dir: Vec3,
    pub lucky: bool,
    /// Раскопка другого игрока (мультиплеер): `at` — уже центр шара, без добычи и искр.
    pub remote: bool,
}

/// Камень вынут: выступы руды рядом проверяют, держатся ли они (`camp::underground`).
#[derive(Message, Clone, Copy)]
pub struct OldDug {
    pub at: Vec3,
}

#[derive(Resource)]
struct RockMats(Handle<crate::pixel_material::PixelMat>, Handle<crate::pixel_material::PixelMat>);

pub struct OldMinePlugin;

impl Plugin for OldMinePlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<OldDig>().add_message::<OldDug>().add_systems(Update, (attach, apply_digs));
    }
}

fn rock_mats(
    mats: &mut Option<Res<RockMats>>,
    commands: &mut Commands,
    pm: &mut crate::pixel_material::PixelMaterials,
    pa: &mut Assets<crate::pixel_material::PixelMat>,
    settings: &crate::pixel::PixelSettings,
) -> (Handle<crate::pixel_material::PixelMat>, Handle<crate::pixel_material::PixelMat>) {
    if let Some(m) = mats {
        return (m.0.clone(), m.1.clone());
    }
    let back = super::underground::floor_material(pm, pa, settings, "rock_back", 0);
    let slab = super::underground::floor_material(pm, pa, settings, "rock_mine", 0);
    for h in [&back, &slab] {
        if let Some(mut m) = pa.get_mut(h) {
            m.base.cull_mode = None;
            m.base.double_sided = true;
        }
    }
    commands.insert_resource(RockMats(back.clone(), slab.clone()));
    (back, slab)
}

fn spawn_chunk(commands: &mut Commands, meshes: &mut Assets<Mesh>, id: u32, c: IVec3, root: Entity, v: &Volume, mats: &(Handle<crate::pixel_material::PixelMat>, Handle<crate::pixel_material::PixelMat>)) {
    let [shell, slabs] = mine::volume_meshes(v, c);
    for (mesh, slab) in [(shell, false), (slabs, true)] {
        if let Some(m) = mesh {
            let mat = if slab { mats.1.clone() } else { mats.0.clone() };
            commands.spawn((OldRock(id, c), Mesh3d(meshes.add(m)), MeshMaterial3d(mat), Transform::IDENTITY, ChildOf(root)));
        }
    }
}

/// Поставить стены у появившейся шахты.
#[allow(clippy::too_many_arguments)]
fn attach(
    mut commands: Commands,
    roots: Query<(Entity, &OldMineRoot), Without<Rocked>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: Option<Res<RockMats>>,
    (mut pm, mut pa, settings): (ResMut<crate::pixel_material::PixelMaterials>, ResMut<Assets<crate::pixel_material::PixelMat>>, Res<crate::pixel::PixelSettings>),
) {
    for (root, r) in &roots {
        commands.entity(root).insert(Rocked);
        let Some(m) = get(r.0) else { continue };
        let pair = rock_mats(&mut mats, &mut commands, &mut pm, &mut pa, &settings);
        let n = m.v.chunks();
        for cz in 0..n.z {
            for cy in 0..n.y {
                for cx in 0..n.x {
                    spawn_chunk(&mut commands, &mut meshes, r.0, IVec3::new(cx, cy, cz), root, &m.v, &pair);
                }
            }
        }
    }
}

/// Удар киркой: вынуть шар, дать камень, перестроить задетые куски стен.
#[allow(clippy::too_many_arguments)]
fn apply_digs(
    mut commands: Commands,
    time: Res<Time>,
    mut digs: MessageReader<OldDig>,
    mut meshes: ResMut<Assets<Mesh>>,
    walls: Query<(Entity, &OldRock)>,
    roots: Query<(Entity, &OldMineRoot)>,
    mats: Option<Res<RockMats>>,
    mut debris: ResMut<crate::mining::debris::DebrisAssets>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    (mut gain, mut used, mut dug): (MessageWriter<crate::inventory::Gain>, MessageWriter<crate::inventory::ToolUsed>, MessageWriter<OldDug>),
    mut notice: ResMut<crate::inventory::Notice>,
    mut bank: Local<f32>,
) {
    let mut rng = crate::mining::debris::Rng(0x01D_D16 ^ (time.elapsed_secs() * 1000.0) as u64);
    for d in digs.read() {
        if !d.remote {
            debris.sparks(&mut commands, &mut materials, &mut rng, d.at, -d.dir, 3);
        }
        let center = if d.remote { d.at } else { d.at + d.dir * (DIG_R * 0.45) };
        let Some((id, got, chunks)) = dig(center, DIG_R) else {
            if !d.remote {
                notice.0 = Some("Здесь не копнуть: держит свод".into());
            }
            continue;
        };
        if !d.remote {
            crate::net::world_sync::note_cave_dig(true, center);
        }
        dug.write(OldDug { at: center });
        if let (Some(m), Some(mats), Some((root, _))) = (get(id), &mats, roots.iter().find(|(_, r)| r.0 == id)) {
            for c in chunks {
                for (e, w) in &walls {
                    if w.0 == id && w.1 == c {
                        commands.entity(e).despawn();
                    }
                }
                spawn_chunk(&mut commands, &mut meshes, id, c, root, &m.v, &(mats.0.clone(), mats.1.clone()));
            }
        }
        if d.remote {
            continue;
        }
        used.write(crate::inventory::ToolUsed { tool: crate::inventory::Tool::Pickaxe });
        *bank += got * 0.6;
        let n = bank.floor();
        if n >= 1.0 {
            *bank -= n;
            gain.write(crate::inventory::Gain { item: crate::inventory::Item::Stone, count: (n as u32).min(3) + u32::from(d.lucky), at: d.at, wear: 0, mods: None });
        }
        debris.burst(
            &mut commands,
            &mut materials,
            &mut rng,
            crate::mining::debris::Burst {
                at: d.at - d.dir * 0.1,
                spread: Vec3::splat(0.25),
                count: 10,
                colors: vec![[0.55, 0.55, 0.56], [0.42, 0.44, 0.46], [0.66, 0.66, 0.66]],
                size: (0.06, 0.16),
                speed: 1.6,
                up: 0.8,
                push: -d.dir * 0.8,
                life: 1.6,
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn site() -> Option<Site> {
        mines().into_iter().next()
    }

    /// Ходы связаны: от портала пешком до зала и до конца восточного штрека; над сводом камень.
    #[test]
    fn tunnels_are_open_and_roofed() {
        let Some(s) = site() else { return };
        let m = pristine(s.id).expect("шахта");
        let air = |l: Vec3| m.v.density(l) < -mine::SKIN;
        for z in [11.0, 20.0, 30.0, 36.5] {
            assert!(air(Vec3::new(0.0, floor() + 1.2, z)), "нет хода на z {z}");
        }
        assert!(air(Vec3::new(13.6, floor() + 1.2, 36.6)), "восточный штрек закрыт");
        assert!(!air(Vec3::new(0.0, floor() + 4.0, 20.0)), "над ходом нет камня");
        assert!(!air(Vec3::new(4.0, floor() + 1.2, 20.0)), "сбоку хода нет камня");
        // Пол ровный: под колеёй.
        let g = floor_at(&m.v, Vec3::new(0.0, floor() + 1.0, 25.0));
        assert!((g - floor()).abs() < 0.2, "пол {g}");
    }

    /// Кирка вынимает камень стены, у портала — нет.
    #[test]
    fn pickaxe_digs_walls_but_not_portal() {
        let Some(s) = site() else { return };
        let wall = world(&s, Vec3::new(1.9, floor() + 1.2, 22.0));
        assert!(inside(wall), "стена не в шахте");
        let got = dig(wall, DIG_R).map(|d| d.1).unwrap_or(0.0);
        assert!(got > 0.0, "стена не копается");
        let portal = world(&s, Vec3::new(0.0, floor() + 1.2, 9.5));
        assert!(!inside(portal), "траншея считается шахтой");
    }

    /// Бег в стену хода не трясёт камеру: нет рывков назад и скачков вверх-вниз.
    #[test]
    fn running_into_walls_does_not_jitter() {
        let _seed = terrain::lock_seed(0);
        let Some(s) = site() else { return };
        let start = world(&s, Vec3::new(0.0, floor() + 0.5, 22.0));
        for d in [Vec3::X, Vec3::NEG_X, Vec3::new(0.7, 0.0, 0.7), Vec3::new(-0.7, 0.0, 0.7), Vec3::new(0.95, 0.0, -0.3)] {
            let dir = s.rot() * d.normalize();
            let mut pos = start.with_y(ground(start).expect("пол"));
            let mut track = Vec::new();
            for _ in 0..300 {
                let feet = pos.y;
                let next = collide_step(pos, pos + dir * 0.08, 0.3);
                let mut next = step_along(pos, next, feet, 0.3, 0.45, |q| ground(q).unwrap_or(feet));
                next.y = ground(next.with_y(feet)).unwrap_or(feet);
                pos = next;
                track.push(pos);
            }
            let back = track.windows(2).map(|w| -(w[1] - w[0]).dot(dir)).fold(0.0f32, f32::max);
            let jump = track
                .windows(3)
                .filter(|w| {
                    let a = w[1].y - w[0].y;
                    let b = w[2].y - w[1].y;
                    a * b < 0.0 && a.abs() > 0.02 && b.abs() > 0.02
                })
                .count();
            let went = (pos - start).dot(dir);
            let side = dir.cross(Vec3::Y);
            let flips = track
                .windows(3)
                .filter(|w| {
                    let a = (w[1] - w[0]).dot(side);
                    let b = (w[2] - w[1]).dot(side);
                    a * b < 0.0 && a.abs() > 0.01 && b.abs() > 0.01
                })
                .count();
            assert!(flips < 10, "туда-сюда {d:?}: {flips}");
            println!("{d:?}: назад {back:.3}, вверх-вниз {jump}, прошёл {went:.2}, конец {}", local(&s, pos));
            // Вдоль хода по диагонали тело скользит по стене, а не прилипает сразу
            // (на бугре у низа стены может упереться, как в угол).
            if d.z.abs() > 0.5 {
                assert!(went > 1.5, "прилип к стене {d:?}: {went}");
            }
            assert!(back < 0.02 && jump < 10, "дрожь {d:?}: назад {back}, вверх-вниз {jump}");
        }
    }
}
