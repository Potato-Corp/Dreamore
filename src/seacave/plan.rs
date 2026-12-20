//! Подводные туннели: где они, какие ходы и объём камня (плотность > 0 — камень).
//!
//! Система — коробка `HALF`×2 м по X и Z под глубоким морем. В ней плотность сначала равна
//! высоте дна над точкой (выше дна вода), потом в неё вырезаются ходы: провалы от дна вниз,
//! извилистые ходы к большому гроту, ветки с тупиковыми гротами и нижний грот.

use bevy::math::{IVec2, IVec3, Vec2, Vec3, Vec3Swizzles};
use std::collections::HashSet;

use crate::water::WATER_Y;
use crate::world::terrain;

/// Точек от центра до края по X и Z.
pub const HALF: i32 = 36;
/// Сколько систем в мире (от, до включительно).
const COUNT: (u32, u32) = (2, 4);
/// Ближе к лагерю и друг к другу не ставим.
const FROM_CAMP: f32 = 170.0;
const APART: f32 = 380.0;
/// Дно над всей коробкой глубже уровня моря хотя бы на столько.
const MIN_DEPTH: f32 = 2.5;
/// В центре море глубже этого.
const CENTRE_DEPTH: f32 = 4.5;
/// Ниже этого всё считается шахтой (карта, свет, растения), туннели выше.
const FLOOR: i32 = crate::camp::mine::MINE_TOP as i32 + 1;
/// Камня под самым нижним дном коробки не меньше (иначе ходам негде пройти).
const ROOM: f32 = 8.5;
/// Ходы не ближе стольких метров к стенкам коробки.
const MARGIN: f32 = 5.0;
/// И не ближе стольких к её низу.
const LOW: f32 = 1.5;
/// Потолок обычного хода не ближе этого к дну моря.
const ROOF: f32 = 2.2;
/// Край провала: дно объёма поднято на `LIP` м ближе `LIP_FULL` к убранной клетке и
/// плавно опускается к `LIP_TO`.
const LIP: f32 = 0.24;
const LIP_FULL: f32 = 1.0;
const LIP_TO: f32 = 1.8;
/// Шероховатость стен хода сужает его не больше чем на столько, м.
const NARROW: f32 = 0.15;
/// Вне объёма — камень.
const OUTSIDE: f32 = 3.0;

/// Отрезок хода: от `a` до `b`, радиусы на концах.
#[derive(Clone, Copy, Debug)]
pub struct Seg {
    pub a: Vec3,
    pub b: Vec3,
    pub ra: f32,
    pub rb: f32,
}

/// Грот: центр и полуоси (по горизонтали, по высоте).
#[derive(Clone, Copy, Debug)]
pub struct Grotto {
    pub c: Vec3,
    pub r: f32,
    pub h: f32,
}

/// Воздушный карман: над `level` в круге `r` от центра и ниже `top` — воздух.
#[derive(Clone, Copy, Debug)]
pub struct Pocket {
    pub c: Vec2,
    pub r: f32,
    pub level: f32,
    pub top: f32,
}

impl Pocket {
    pub fn covers(&self, p: Vec3) -> bool {
        p.xz().distance_squared(self.c) < self.r * self.r && p.y < self.top && p.y > self.level - 8.0
    }
}

/// Одна система туннелей.
#[derive(Clone)]
pub struct Cave {
    /// Узел сетки (0,0,0) в мире (целые метры).
    pub lo: IVec3,
    /// Точек по осям.
    pub n: IVec3,
    d: Vec<f32>,
    /// Дно моря (как его создала природа) в каждом столбце (i, k).
    bed: Vec<f32>,
    /// Клетки рельефа (по нижнему углу), которые убраны: там провал.
    pub holes: HashSet<IVec2>,
    /// Столбцы рядом с провалом: там рисуем и дно (кромку провала).
    rim: Vec<bool>,
    /// Центр провала на дне (для команд и карты).
    pub entrances: Vec<Vec3>,
    /// Осевые линии ходов (для флоры и течений).
    pub segs: Vec<Seg>,
    pub grottos: Vec<Grotto>,
    /// Воздушные карманы под сводами тупиковых гротов.
    pub pockets: Vec<Pocket>,
    /// Течения: отрезок хода и скорость вдоль него (от `a` к `b`, со знаком), м/с.
    pub flows: Vec<(Seg, f32)>,
}

impl Cave {
    /// Копия камня как объём шахты (для плит на стенах, `camp::mine::slabs_on`).
    pub fn to_volume(&self) -> crate::camp::mine::Volume {
        let mut v = crate::camp::mine::Volume::solid_block(self.lo.as_vec3(), self.n);
        for j in 0..self.n.y {
            for k in 0..self.n.z {
                for i in 0..self.n.x {
                    v.set(i, j, k, self.d[self.idx(i, j, k)]);
                }
            }
        }
        v
    }

    pub fn centre(&self) -> Vec2 {
        Vec2::new((self.lo.x + HALF) as f32, (self.lo.z + HALF) as f32)
    }

    pub fn top(&self) -> f32 {
        (self.lo.y + self.n.y - 1) as f32
    }

    fn idx(&self, i: i32, j: i32, k: i32) -> usize {
        ((j * self.n.z + k) * self.n.x + i) as usize
    }

    fn in_points(&self, i: i32, j: i32, k: i32) -> bool {
        i >= 0 && j >= 0 && k >= 0 && i < self.n.x && j < self.n.y && k < self.n.z
    }

    /// Плотность в узле. Над коробкой — вода (иначе у её верха тело упиралось бы
    /// в невидимый «камень»), сбоку и снизу — камень.
    pub fn at(&self, i: i32, j: i32, k: i32) -> f32 {
        if self.in_points(i, j, k) {
            self.d[self.idx(i, j, k)]
        } else if j >= self.n.y {
            -OUTSIDE
        } else {
            OUTSIDE
        }
    }

    /// Дно моря в столбце (за краем — ближайший столбец).
    pub fn bed_col(&self, i: i32, k: i32) -> f32 {
        let i = i.clamp(0, self.n.x - 1);
        let k = k.clamp(0, self.n.z - 1);
        self.bed[(k * self.n.x + i) as usize]
    }

    /// Дно моря под точкой мира (билинейно).
    pub fn bed_at(&self, x: f32, z: f32) -> f32 {
        let fx = x - self.lo.x as f32;
        let fz = z - self.lo.z as f32;
        let (i, k) = (fx.floor() as i32, fz.floor() as i32);
        let (tx, tz) = (fx - i as f32, fz - k as f32);
        let a = self.bed_col(i, k) + (self.bed_col(i + 1, k) - self.bed_col(i, k)) * tx;
        let b = self.bed_col(i, k + 1) + (self.bed_col(i + 1, k + 1) - self.bed_col(i, k + 1)) * tx;
        a + (b - a) * tz
    }

    pub fn rim_col(&self, i: i32, k: i32) -> bool {
        i >= 0 && k >= 0 && i < self.n.x && k < self.n.z && self.rim[(k * self.n.x + i) as usize]
    }

    /// Точка внутри коробки (с запасом в метр от боков и низа).
    pub fn contains(&self, p: Vec3) -> bool {
        let f = p - self.lo.as_vec3();
        f.x > 1.0 && f.z > 1.0 && f.y > 1.0 && f.x < (self.n.x - 2) as f32 && f.z < (self.n.z - 2) as f32 && p.y < self.top()
    }

    /// Плотность в точке мира (трилинейно).
    pub fn density(&self, p: Vec3) -> f32 {
        let f = p - self.lo.as_vec3();
        let b = f.floor();
        let (i, j, k) = (b.x as i32, b.y as i32, b.z as i32);
        if j >= self.n.y {
            return -OUTSIDE;
        }
        if i < -1 || j < -1 || k < -1 || i >= self.n.x || k >= self.n.z {
            return OUTSIDE;
        }
        let t = f - b;
        let l = |a: f32, b: f32, t: f32| a + (b - a) * t;
        let x00 = l(self.at(i, j, k), self.at(i + 1, j, k), t.x);
        let x10 = l(self.at(i, j + 1, k), self.at(i + 1, j + 1, k), t.x);
        let x01 = l(self.at(i, j, k + 1), self.at(i + 1, j, k + 1), t.x);
        let x11 = l(self.at(i, j + 1, k + 1), self.at(i + 1, j + 1, k + 1), t.x);
        l(l(x00, x10, t.y), l(x01, x11, t.y), t.z)
    }

    /// Где над точкой камень (свод) или дно моря, не выше 12 м: до сюда всплывают пузырьки.
    pub fn ceiling_above(&self, p: Vec3) -> f32 {
        let mut y = p.y + 0.2;
        while y < p.y + 12.0 {
            if self.density(Vec3::new(p.x, y, p.z)) > 0.0 {
                return y;
            }
            y += 0.1;
        }
        y.min(WATER_Y - 0.1)
    }

    /// Насколько точка под дном моря (0 — на дне или выше).
    pub fn under_bed(&self, p: Vec3) -> f32 {
        (self.bed_at(p.x, p.z) - p.y).max(0.0)
    }

    /// Вынуть шар камня (кирка). Не трогает край коробки и камень ближе `KEEP_UNDER_BED`
    /// к дну моря: иначе в дне открылась бы дыра, которую рельеф не знает.
    /// Возвращает вынутый объём (м³) и куски меша (`mesh::CHUNK`), которые надо перестроить.
    pub fn carve(&mut self, center: Vec3, r: f32) -> (f32, Vec<IVec3>) {
        let lo = (center - Vec3::splat(r + 1.0)).floor().as_ivec3() - self.lo;
        let hi = (center + Vec3::splat(r + 1.0)).ceil().as_ivec3() - self.lo;
        let counts = super::mesh::chunk_counts(self);
        let mut chunks = HashSet::new();
        let mut flipped = 0u32;
        for j in lo.y.max(EDGE)..=hi.y.min(self.n.y - 1 - EDGE) {
            for k in lo.z.max(EDGE)..=hi.z.min(self.n.z - 1 - EDGE) {
                for i in lo.x.max(EDGE)..=hi.x.min(self.n.x - 1 - EDGE) {
                    let p = (self.lo + IVec3::new(i, j, k)).as_vec3();
                    if p.y > self.bed_col(i, k) - KEEP_UNDER_BED {
                        continue;
                    }
                    let rough = (hash3(i, j, k, 9) % 1000) as f32 / 1000.0 * 0.3 - 0.15;
                    let s = p.distance(center) - r + rough;
                    let id = self.idx(i, j, k);
                    let old = self.d[id];
                    let new = old.min(s);
                    if (new - old).abs() < 1e-4 {
                        continue;
                    }
                    self.d[id] = new;
                    if (old > 0.0) != (new > 0.0) {
                        flipped += 1;
                    }
                    // От точки зависят вершины соседних клеток: куски на шаг вокруг.
                    for dj in -1..=1 {
                        for dk in -1..=1 {
                            for di in -1..=1 {
                                let c = (IVec3::new(i + di, j + dj, k + dk).max(IVec3::ZERO)) / super::mesh::CHUNK;
                                if c.cmplt(counts).all() {
                                    chunks.insert(c);
                                }
                            }
                        }
                    }
                }
            }
        }
        (flipped as f32, chunks.into_iter().collect())
    }
}

/// Сколько точек сетки у края коробки кирка не трогает (там меш обрывается).
const EDGE: i32 = 3;
/// Сколько камня оставить под дном моря, м.
pub const KEEP_UNDER_BED: f32 = 1.5;

// ---------- Случайность ----------

pub struct Rng(u64);

impl Rng {
    pub fn new(s: u64) -> Self {
        Rng(s.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03)
    }
    pub fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
    pub fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.next()
    }
}

pub fn hash3(i: i32, j: i32, k: i32, s: u32) -> u32 {
    let mut h = (i as u32).wrapping_mul(0x8DA6_B343) ^ (j as u32).wrapping_mul(0xD816_3841) ^ (k as u32).wrapping_mul(0xCB1A_B31F) ^ s.wrapping_mul(0x1656_67B1);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h ^ (h >> 12)
}

fn noise3(p: Vec3, s: u32) -> f32 {
    let b = p.floor();
    let t = p - b;
    let t = t * t * (Vec3::splat(3.0) - 2.0 * t);
    let (i, j, k) = (b.x as i32, b.y as i32, b.z as i32);
    let h = |a: i32, b2: i32, c: i32| (hash3(i + a, j + b2, k + c, s) % 10_000) as f32 / 10_000.0;
    let l = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let x00 = l(h(0, 0, 0), h(1, 0, 0), t.x);
    let x10 = l(h(0, 1, 0), h(1, 1, 0), t.x);
    let x01 = l(h(0, 0, 1), h(1, 0, 1), t.x);
    let x11 = l(h(0, 1, 1), h(1, 1, 1), t.x);
    l(l(x00, x10, t.y), l(x01, x11, t.y), t.z) * 2.0 - 1.0
}

// ---------- Где ставить ----------

/// Центры систем для зерна мира.
pub fn sites(seed: u32) -> Vec<IVec2> {
    let mut r = Rng::new(seed as u64 ^ 0x5EA_CA7E);
    let want = COUNT.0 + (r.next() * (COUNT.1 - COUNT.0 + 1) as f32) as u32;
    let camp = crate::camp::layout::MINE;
    let mut out: Vec<IVec2> = Vec::new();
    for _ in 0..2500 {
        if out.len() as u32 >= want {
            break;
        }
        let a = r.range(0.0, std::f32::consts::TAU);
        let dist = r.range(FROM_CAMP, 1350.0);
        let c = (Vec2::from_angle(a) * dist).round().as_ivec2();
        if c.as_vec2().distance(camp) < FROM_CAMP || out.iter().any(|o| o.as_vec2().distance(c.as_vec2()) < APART) {
            continue;
        }
        // Без руин на дне: они появились позже и туннели старых миров сдвигать не должны.
        let height = |x: i32, z: i32| crate::structures::sites::without_sea(|| terrain::natural_height(x, z));
        if WATER_Y - height(c.x, c.y) < CENTRE_DEPTH {
            continue;
        }
        let fits = |h: f32| h < WATER_Y - MIN_DEPTH && h > FLOOR as f32 + ROOM;
        let deep = (-HALF..=HALF).step_by(6).all(|dx| (-HALF..=HALF).step_by(6).all(|dz| fits(height(c.x + dx, c.y + dz))));
        if deep && crate::water::is_sea(c.x as f32, c.y as f32) {
            out.push(c);
        }
    }
    out
}

// ---------- Ходы ----------

/// Ограничить точку хода: внутри коробки и не выше `ROOF` под дном.
fn keep(p: Vec3, r: f32, c: Vec2, bed: &dyn Fn(f32, f32) -> f32, bottom: f32) -> Vec3 {
    let lim = HALF as f32 - MARGIN - r;
    let x = p.x.clamp(c.x - lim, c.x + lim);
    let z = p.z.clamp(c.y - lim, c.y + lim);
    let y = p.y.min(bed(x, z) - r - ROOF).max(bottom + LOW + r);
    Vec3::new(x, y, z)
}

/// Извилистый ход от `a` к `b`: шаги по 2,5 м, змейкой (направление к цели качается
/// по синусу до ~65°), заодно плавно вверх-вниз. У цели змейка затухает.
#[allow(clippy::too_many_arguments)]
fn wander(r: &mut Rng, a: Vec3, b: Vec3, rad: (f32, f32), c: Vec2, bed: &dyn Fn(f32, f32) -> f32, bottom: f32, out: &mut Vec<Seg>) {
    let mut p = a;
    let mut ra = r.range(rad.0, rad.1);
    let mut phase = r.range(0.0, std::f32::consts::TAU);
    let amp = r.range(0.75, 1.15);
    let freq = r.range(0.32, 0.5);
    let mut vphase = r.range(0.0, std::f32::consts::TAU);
    for _ in 0..70 {
        let to = b - p;
        if to.length() < 3.0 {
            out.push(Seg { a: p, b, ra, rb: ra });
            return;
        }
        phase += freq + r.range(-0.08, 0.08);
        vphase += 0.35;
        let settle = (to.length() / 9.0).min(1.0);
        let turn = phase.sin() * amp * settle;
        let flat = to.with_y(0.0).normalize_or(Vec3::X);
        let (s, co) = turn.sin_cos();
        let dir = Vec3::new(flat.x * co - flat.z * s, 0.0, flat.x * s + flat.z * co);
        let climb = ((to.y / to.length()).clamp(-0.45, 0.45) + vphase.sin() * 0.2 * settle).clamp(-0.5, 0.5);
        let step = 2.5;
        let rb = r.range(rad.0, rad.1);
        let q = keep(p + dir * step * (1.0 - climb.abs()) + Vec3::Y * climb * step, rb, c, bed, bottom);
        out.push(Seg { a: p, b: q, ra, rb });
        p = q;
        ra = rb;
    }
    out.push(Seg { a: p, b, ra, rb: ra });
}

/// Расстояние от точки до отрезка и доля вдоль него.
fn seg_dist(p: Vec3, a: Vec3, b: Vec3) -> (f32, f32) {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
    ((p - (a + ab * t)).length(), t)
}

/// Собрать систему с центром `c`.
pub fn build(seed: u32, c: IVec2) -> Cave {
    let mut r = Rng::new((seed as u64) << 20 ^ (c.x as u64 & 0xFFFF) << 8 ^ c.y as u64 & 0xFFFF ^ 0xCA7E);
    let n_xz = HALF * 2 + 1;
    let (lo_x, lo_z) = (c.x - HALF, c.y - HALF);
    let mut bed = Vec::with_capacity((n_xz * n_xz) as usize);
    for k in 0..n_xz {
        for i in 0..n_xz {
            bed.push(terrain::natural_height(lo_x + i, lo_z + k));
        }
    }
    let (mut bmin, mut bmax) = (f32::MAX, f32::MIN);
    for b in &bed {
        bmin = bmin.min(*b);
        bmax = bmax.max(*b);
    }
    let top = bmax.ceil() as i32 + 3;
    let bottom = FLOOR;
    let lo = IVec3::new(lo_x, bottom, lo_z);
    let n = IVec3::new(n_xz, top - bottom + 1, n_xz);
    let bed_fn = |x: f32, z: f32| {
        let i = ((x - lo_x as f32).round() as i32).clamp(0, n_xz - 1);
        let k = ((z - lo_z as f32).round() as i32).clamp(0, n_xz - 1);
        bed[(k * n_xz + i) as usize]
    };
    let cf = c.as_vec2();
    let bottom_f = bottom as f32;

    let mut segs: Vec<Seg> = Vec::new();
    let mut grottos: Vec<Grotto> = Vec::new();
    let mut entrances = Vec::new();
    let mut pockets: Vec<Pocket> = Vec::new();
    let mut flows: Vec<(Seg, f32)> = Vec::new();

    // Большой грот в середине: открытая пещера, широкий зал.
    let gr = r.range(8.5, 10.5);
    let gh = r.range(4.0, 5.0);
    let g0 = Vec3::new(cf.x + r.range(-6.0, 6.0), 0.0, cf.y + r.range(-6.0, 6.0));
    // Свод не ближе ROOF к дну, пол не ниже низа коробки: при мелком камне грот ниже ростом.
    let over = bed_fn(g0.x, g0.z).min(bmin + 2.0);
    let room = over - ROOF - (bottom_f + LOW);
    let gh = gh.min((room - 0.5) / (1.0 + 1.0 / 1.5));
    let g0 = g0.with_y((over - ROOF - gh - r.range(0.0, 1.5)).max(bottom_f + LOW + gh / 1.5));
    grottos.push(Grotto { c: g0, r: gr, h: gh });

    // Провалы: 2–3 по кругу, у каждого колодец вниз и ход к гроту.
    let holes = 2 + (r.next() * 2.0) as usize;
    let a0 = r.range(0.0, std::f32::consts::TAU);
    for h in 0..holes {
        let a = a0 + h as f32 * std::f32::consts::TAU / holes as f32 + r.range(-0.4, 0.4);
        let d = r.range(14.0, HALF as f32 - MARGIN - 6.0);
        let (x, z) = (cf.x + a.cos() * d, cf.y + a.sin() * d);
        let surf = bed_fn(x, z);
        entrances.push(Vec3::new(x, surf, z));
        // Колодец: широкая воронка у дна, ниже уже, чуть наискось к середине.
        let inward = (cf - Vec2::new(x, z)).normalize_or(Vec2::X);
        let drop = r.range(6.0, 8.0);
        let mid = Vec3::new(x + inward.x * 1.5, surf - drop * 0.5, z + inward.y * 1.5);
        let low = Vec3::new(x + inward.x * 3.0, surf - drop, z + inward.y * 3.0);
        let low = low.with_y(low.y.max(bottom_f + LOW + 2.5));
        segs.push(Seg { a: Vec3::new(x, surf + 2.0, z), b: mid, ra: 3.4, rb: 2.4 });
        segs.push(Seg { a: mid, b: low, ra: 2.4, rb: 2.3 });
        let side = (g0 - low).with_y(0.0).normalize_or(Vec3::X);
        let at = g0 - side * gr * 0.6;
        let first = segs.len();
        wander(&mut r, low, at, (1.9, 2.5), cf, &bed_fn, bottom_f, &mut segs);
        // Течение в этом ходе: в первом всегда, в остальных через раз; к гроту или от него.
        if h == 0 || r.next() < 0.5 {
            // Слабое (второй отзыв: течение мешало плыть вперёд): заметно, но не сносит.
            let v = r.range(0.35, 0.6) * if r.next() < 0.5 { 1.0 } else { -1.0 };
            flows.extend(segs[first..].iter().map(|s| (*s, v)));
        }
    }

    // Ветки с тупиковыми гротами (там потом воздушные карманы).
    let branches = 2 + (r.next() * 2.0) as usize;
    for b in 0..branches {
        let a = r.range(0.0, std::f32::consts::TAU);
        let from = g0 + Vec3::new(a.cos(), 0.0, a.sin()) * gr * 0.7;
        // Первая ветка ведёт во второй зал (без кармана), остальные — в тупиковые гроты.
        let hall = b == 0;
        let len = if hall { r.range(16.0, 22.0) } else { r.range(14.0, 22.0) };
        let mut to = keep(from + Vec3::new(a.cos() * len, r.range(-2.0, 2.5), a.sin() * len), 3.5, cf, &bed_fn, bottom_f);
        if hall {
            // Зал шире: по бокам отступ на его радиус, по высоте как обычный грот.
            let lim = HALF as f32 - MARGIN - 7.5;
            to.x = to.x.clamp(cf.x - lim, cf.x + lim);
            to.z = to.z.clamp(cf.y - lim, cf.y + lim);
            to = keep(to, 3.5, cf, &bed_fn, bottom_f);
            wander(&mut r, from, to, (1.9, 2.4), cf, &bed_fn, bottom_f, &mut segs);
            let over = bed_fn(to.x, to.z) - ROOF - to.y;
            let h = r.range(3.0, 4.0).min(over.max(2.4));
            grottos.push(Grotto { c: to, r: r.range(6.5, 7.5), h });
            continue;
        }
        // Ход входит в грот снизу: так он целиком под водой кармана.
        wander(&mut r, from, to - Vec3::Y * 1.4, (1.7, 2.2), cf, &bed_fn, bottom_f, &mut segs);
        let g = Grotto { c: to, r: r.range(3.2, 4.2), h: r.range(2.6, 3.2) };
        grottos.push(g);
        if pockets.is_empty() || r.next() < 0.5 {
            pockets.push(Pocket { c: to.xz(), r: g.r + 0.6, level: to.y + 0.6, top: to.y + g.h + 1.0 });
        }
    }

    // Нижний грот: ход вниз из большого.
    let down = keep(g0 + Vec3::new(r.range(-10.0, 10.0), -r.range(8.0, 11.0), r.range(-10.0, 10.0)), 5.0, cf, &bed_fn, bottom_f);
    if g0.y - down.y > 4.0 {
        wander(&mut r, g0 - Vec3::Y * gh * 0.4, down, (1.9, 2.3), cf, &bed_fn, bottom_f, &mut segs);
        grottos.push(Grotto { c: down, r: r.range(4.5, 5.5), h: r.range(3.0, 3.6) });
    }

    // ---------- Плотность ----------
    let mut dens = vec![0.0f32; (n.x * n.y * n.z) as usize];
    let idx = |i: i32, j: i32, k: i32| ((j * n.z + k) * n.x + i) as usize;
    for j in 0..n.y {
        let y = (bottom + j) as f32;
        for k in 0..n.z {
            for i in 0..n.x {
                dens[idx(i, j, k)] = (bed[(k * n.x + i) as usize] - 0.1 - y).clamp(-OUTSIDE, OUTSIDE);
            }
        }
    }
    let rough = |p: Vec3| noise3(p * 0.35, seed ^ 0x51) * 0.55 + noise3(p * 0.9, seed ^ 0x52) * 0.2;
    // Шероховатость сужает ход не больше чем на `NARROW` м: иначе в узких местах не проплыть.
    let mut carve = |lo_w: Vec3, hi_w: Vec3, narrow: f32, sdf: &dyn Fn(Vec3) -> f32| {
        let a = (lo_w - lo.as_vec3()).floor().as_ivec3().max(IVec3::ZERO);
        let b = (hi_w - lo.as_vec3()).ceil().as_ivec3().min(n - IVec3::ONE);
        for j in a.y..=b.y {
            for k in a.z..=b.z {
                for i in a.x..=b.x {
                    let p = lo.as_vec3() + IVec3::new(i, j, k).as_vec3();
                    let d = sdf(p) + rough(p).min(narrow);
                    let e = &mut dens[idx(i, j, k)];
                    *e = e.min(d);
                }
            }
        }
    };
    for s in &segs {
        let rr = s.ra.max(s.rb) + 1.0;
        let lo_w = s.a.min(s.b) - Vec3::splat(rr);
        let hi_w = s.a.max(s.b) + Vec3::splat(rr);
        let s = *s;
        carve(lo_w, hi_w, NARROW, &|p| {
            let (d, t) = seg_dist(p, s.a, s.b);
            // Пол ходов чуть площе: низ круга срезан.
            let rad = s.ra + (s.rb - s.ra) * t;
            d - rad
        });
    }
    for g in &grottos {
        let g = *g;
        let ext = Vec3::new(g.r + 1.0, g.h + 1.0, g.r + 1.0);
        carve(g.c - ext, g.c + ext, f32::MAX, &|p| {
            let q = (p - g.c) / Vec3::new(g.r, g.h, g.r);
            // Пол грота ровнее купола.
            let q = if q.y < 0.0 { q * Vec3::new(1.0, 1.5, 1.0) } else { q };
            (q.length() - 1.0) * g.r.min(g.h * 1.4)
        });
    }

    // Колонны в залах: от пола до свода, в середине тоньше. Не у центра (там точка /cave grotto).
    for g in grottos.iter().filter(|g| g.r >= 6.0) {
        let count = 1 + (r.next() * 3.0) as usize;
        let mut placed: Vec<Vec2> = Vec::new();
        for _ in 0..count * 6 {
            if placed.len() >= count {
                break;
            }
            let a = r.range(0.0, std::f32::consts::TAU);
            let at = g.c.xz() + Vec2::from_angle(a) * g.r * r.range(0.35, 0.6);
            if placed.iter().any(|p| p.distance(at) < 3.5) {
                continue;
            }
            placed.push(at);
            let base = r.range(0.55, 0.9);
            let (y0, y1) = (g.c.y - g.h - 1.0, g.c.y + g.h + 1.0);
            let a_i = (Vec3::new(at.x - 2.5, y0, at.y - 2.5) - lo.as_vec3()).floor().as_ivec3().max(IVec3::ZERO);
            let b_i = (Vec3::new(at.x + 2.5, y1, at.y + 2.5) - lo.as_vec3()).ceil().as_ivec3().min(n - IVec3::ONE);
            for j in a_i.y..=b_i.y {
                for k in a_i.z..=b_i.z {
                    for i in a_i.x..=b_i.x {
                        let p = lo.as_vec3() + IVec3::new(i, j, k).as_vec3();
                        let t = ((p.y - g.c.y) / g.h).clamp(-1.0, 1.0);
                        let rad = base * (1.0 + 1.2 * t * t);
                        let d = rad - p.xz().distance(at);
                        let e = &mut dens[idx(i, j, k)];
                        *e = e.max(d.min(OUTSIDE));
                    }
                }
            }
        }
    }

    // ---------- Провалы в рельефе ----------
    let cave_density = |p: Vec3, d: &Vec<f32>| {
        let f = p - lo.as_vec3();
        let b = f.floor();
        let (i, j, k) = (b.x as i32, b.y as i32, b.z as i32);
        let at = |i: i32, j: i32, k: i32| {
            if i >= 0 && j >= 0 && k >= 0 && i < n.x && j < n.y && k < n.z { d[idx(i, j, k)] } else { OUTSIDE }
        };
        let t = f - b;
        let l = |a: f32, b: f32, t: f32| a + (b - a) * t;
        let x00 = l(at(i, j, k), at(i + 1, j, k), t.x);
        let x10 = l(at(i, j + 1, k), at(i + 1, j + 1, k), t.x);
        let x01 = l(at(i, j, k + 1), at(i + 1, j, k + 1), t.x);
        let x11 = l(at(i, j + 1, k + 1), at(i + 1, j + 1, k + 1), t.x);
        l(l(x00, x10, t.y), l(x01, x11, t.y), t.z)
    };
    let mut holes = HashSet::new();
    for k in 0..n.z - 1 {
        for i in 0..n.x - 1 {
            // Убираем клетку, если воронка хоть где-то в ней ниже рельефа (углы, середины
            // сторон, центр): иначе край клетки ступенькой нависает над воронкой.
            let open = (0..=2).any(|a| {
                (0..=2).any(|b| {
                    let (fa, fb) = (a as f32 * 0.5, b as f32 * 0.5);
                    let (x, z) = ((lo_x + i) as f32 + fa, (lo_z + k) as f32 + fb);
                    let y = bed[(k * n.x + i) as usize] * (1.0 - fa) * (1.0 - fb)
                        + bed[(k * n.x + i + 1) as usize] * fa * (1.0 - fb)
                        + bed[((k + 1) * n.x + i) as usize] * (1.0 - fa) * fb
                        + bed[((k + 1) * n.x + i + 1) as usize] * fa * fb;
                    cave_density(Vec3::new(x, y - 0.3, z), &dens) < 0.0
                })
            });
            if open {
                holes.insert(IVec2::new(lo_x + i, lo_z + k));
            }
        }
    }
    // Круглый край: вокруг убранных клеток дно из объёма чуть выше рельефа и закрывает его
    // кругами, поэтому край провала скруглён, а не ступеньками по клеткам.
    // Круг у входа накрывает все его клетки (до дальнего угла); клетки вдали от входов
    // (ход случайно вышел к дну) — кругами вокруг каждой клетки.
    let mut rings: Vec<(Vec2, f32)> = entrances.iter().map(|e| (e.xz(), 0.0f32)).collect();
    let mut loose: Vec<Vec2> = Vec::new();
    for h in &holes {
        let mid = h.as_vec2() + Vec2::splat(0.5);
        match rings.iter_mut().filter(|(c, _)| c.distance(mid) < 9.0).min_by(|a, b| a.0.distance(mid).total_cmp(&b.0.distance(mid))) {
            Some(ring) => ring.1 = ring.1.max(ring.0.distance(mid) + 0.75),
            None => loose.push(mid),
        }
    }
    for k in 0..n.z {
        for i in 0..n.x {
            let p = Vec2::new((lo_x + i) as f32, (lo_z + k) as f32);
            // Насколько точка внутри круга: 0 — на границе полного подъёма, больше — снаружи.
            let out = rings
                .iter()
                .filter(|(_, r)| *r > 0.0)
                .map(|(c, r)| c.distance(p) - r)
                .chain(loose.iter().map(|c| c.distance(p) - 0.75))
                .fold(f32::MAX, f32::min);
            let w = 1.0 - (out / (LIP_TO - LIP_FULL)).clamp(0.0, 1.0);
            if w <= 0.0 {
                continue;
            }
            let w = w * w * (3.0 - 2.0 * w);
            let b = bed[(k * n.x + i) as usize];
            for j in 0..n.y {
                let base = (b - 0.1 - (bottom + j) as f32).clamp(-OUTSIDE, OUTSIDE);
                let e = &mut dens[idx(i, j, k)];
                // Только нетронутый камень и вода над ним, ходы не трогаем.
                if (*e - base).abs() < 1e-4 {
                    *e = (base + LIP * w).clamp(-OUTSIDE, OUTSIDE);
                }
            }
        }
    }

    // Кромка: до 3 м от провала.
    let mut rim = vec![false; (n.x * n.z) as usize];
    for h in &holes {
        let (hi, hk) = (h.x - lo_x, h.y - lo_z);
        for dk in -3..=4 {
            for di in -3..=4 {
                let (i, k) = (hi + di, hk + dk);
                if i >= 0 && k >= 0 && i < n.x && k < n.z {
                    rim[(k * n.x + i) as usize] = true;
                }
            }
        }
    }

    Cave { lo, n, d: dens, bed, holes, rim, entrances, segs, grottos, pockets, flows }
}

/// Все системы мира.
pub fn generate(seed: u32) -> Vec<Cave> {
    sites(seed).into_iter().map(|c| build(seed, c)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore]
    fn print_caves() {
        for seed in [0u32, 1, 2, 3, 7, 12345, 777, 4242] {
            let _g = terrain::lock_seed(seed);
            let t = std::time::Instant::now();
            let caves = generate(seed);
            println!("seed {seed}: {} систем за {:?}", caves.len(), t.elapsed());
            for c in &caves {
                println!("  центр {:?} lo.y {} n {:?} провалов {} клеток-дыр {} гротов {} входы {:?}", c.centre(), c.lo.y, c.n, c.entrances.len(), c.holes.len(), c.grottos.len(), c.entrances);
                println!("    карманы {:?} течений {} гроты {:?}", c.pockets.iter().map(|p| (p.c, p.level, p.top)).collect::<Vec<_>>(), c.flows.len(), c.grottos.iter().map(|g| (g.c, g.r, g.h)).collect::<Vec<_>>());
            }
        }
    }

    #[test]
    fn caves_exist_and_open_to_sea() {
        let _g = terrain::lock_seed(12345);
        let caves = generate(12345);
        assert!(!caves.is_empty(), "на зерне 12345 нет подводных туннелей");
        for c in &caves {
            assert!(!c.holes.is_empty(), "у системы {:?} нет провала в дне", c.centre());
            // Убраны только клетки над воронками, а не весь квадрат (было: все 72x72).
            let all = ((c.n.x - 1) * (c.n.z - 1)) as usize;
            assert!(c.holes.len() < all / 10, "у системы {:?} убрано {} клеток дна из {all}", c.centre(), c.holes.len());
            // Под каждым входом вода, а в гроте — тоже вода (вырезан).
            assert!(!c.pockets.is_empty() && !c.flows.is_empty(), "у системы {:?} нет кармана или течения", c.centre());
            for p in &c.pockets {
                let air = Vec3::new(p.c.x, p.level + 0.8, p.c.y);
                assert!(c.density(air) < -0.3, "в кармане {air:?} камень вместо воздуха");
                assert!(c.under_bed(air) > 2.0, "карман {air:?} у самого дна моря");
            }
            for g in &c.grottos {
                assert!(c.density(g.c) < 0.0, "грот {:?} не вырезан", g.c);
                assert!(c.under_bed(g.c) > 3.0, "грот {:?} не под дном", g.c);
            }
        }
    }

    /// От каждого провала можно доплыть до большого грота: заливка по воде (плотность < 0).
    #[test]
    fn every_entrance_reaches_the_grotto() {
        let _g = terrain::lock_seed(12345);
        for c in generate(12345) {
            let g = c.grottos[0].c;
            let start = (g - c.lo.as_vec3()).round().as_ivec3();
            let mut seen = HashSet::new();
            let mut stack = vec![start];
            while let Some(p) = stack.pop() {
                if !c.in_points(p.x, p.y, p.z) || c.at(p.x, p.y, p.z) >= -0.3 || !seen.insert(p) {
                    continue;
                }
                for d in [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z] {
                    stack.push(p + d);
                }
            }
            for e in &c.entrances {
                let p = (*e - c.lo.as_vec3()).round().as_ivec3() + IVec3::NEG_Y * 2;
                let near = (-1..=1).any(|dy| seen.contains(&(p + IVec3::Y * dy)));
                assert!(near, "от входа {e:?} не доплыть до грота");
            }
        }
    }
}


#[cfg(test)]
mod reach {
    use super::*;

    /// Тело (ноги в p) помещается: радиус 0,3 + запас, высота 1,85.
    pub fn fits(c: &Cave, p: Vec3) -> bool {
        [0.05, 0.5, 1.0, 1.5, 1.85].iter().all(|h| c.density(p + Vec3::Y * *h) < -0.1 - 0.3)
    }

    /// Заливка по местам, где помещается тело, шаг 0,5 м. Возвращает, какие гроты достижимы
    /// от первого входа.
    pub fn reachable(c: &Cave) -> (Vec<bool>, usize) {
        let step = 0.5;
        let lo = c.lo.as_vec3();
        let key = |p: Vec3| ((p - lo) / step).round().as_ivec3();
        let pos = |k: IVec3| lo + k.as_vec3() * step;
        let e = c.entrances[0];
        let mut start = None;
        for dy in 0..40 {
            let p = Vec3::new(e.x, e.y - 1.0 - dy as f32 * 0.5, e.z);
            if fits(c, p) { start = Some(key(p)); break; }
        }
        let Some(start) = start else { return (vec![false; c.grottos.len()], 0) };
        let mut seen = HashSet::new();
        let mut stack = vec![start];
        while let Some(k) = stack.pop() {
            if seen.contains(&k) { continue; }
            let p = pos(k);
            if !c.contains(p) || p.y > c.bed_at(p.x, p.z) || !fits(c, p) { continue; }
            seen.insert(k);
            for d in [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z] {
                stack.push(k + d);
            }
        }
        let got = c.grottos.iter().map(|g| {
            (-8..=8).any(|dy| seen.contains(&key(g.c - Vec3::Y * (dy as f32 * 0.25 + 0.9))))
                || seen.iter().any(|k| { let p = pos(*k); (p.xz() - g.c.xz()).length() < g.r * 0.5 && (p.y - g.c.y).abs() < g.h })
        }).collect();
        (got, seen.len())
    }

    /// Тело проплывает от провала до каждого грота (раньше шероховатость перекрывала ходы).
    #[test]
    fn body_reaches_every_grotto() {
        for seed in [0u32, 2, 3, 12345, 4242] {
            let _g = terrain::lock_seed(seed);
            for c in generate(seed) {
                let (got, _) = reachable(&c);
                assert!(got.iter().all(|g| *g), "зерно {seed}, система {:?}: гроты {got:?}", c.centre());
            }
        }
    }

    #[test]
    #[ignore]
    fn print_reach() {
        for seed in [0u32, 1, 2, 3, 7, 12345, 777, 4242] {
            let _g = terrain::lock_seed(seed);
            for c in generate(seed) {
                let (got, n) = reachable(&c);
                println!("seed {seed} {:?}: гроты {:?} мест {n}", c.centre(), got);
            }
        }
    }
}
