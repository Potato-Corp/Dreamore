//! Светящаяся флора туннелей: грибы, гроздья шариков, нити и пятна мха на стенах.
//! Всё одной сеткой на систему (материал без освещения, цвет вершин), рядом с крупными
//! пятнами — слабые точечные огни того же цвета: они и освещают стены.

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use super::plan::{Cave, Rng};

/// Что растёт.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Mushroom,
    Bulbs,
    Strands,
    Moss,
    /// Мозговой коралл: не светится, из него идут пузырьки.
    Coral,
    /// Фонарики: стебель с висящими светящимися шарами (на своде — просто свисают).
    Lantern,
    /// Веера: плоские листья со светящимися жилками, растут на стенах.
    Fan,
}

/// Одно растение: где, нормаль поверхности, цвет (номер в `GLOW`), размер.
#[derive(Clone, Copy, Debug)]
pub struct Glow {
    pub at: Vec3,
    pub n: Vec3,
    pub kind: Kind,
    pub hue: usize,
    pub size: f32,
}

/// Цвета свечения: бирюза, фиолетовый, салатовый, голубой.
pub const GLOW: [[f32; 3]; 4] = [[0.30, 1.0, 0.88], [0.95, 0.40, 1.0], [0.62, 1.0, 0.36], [0.40, 0.66, 1.0]];

fn gradient(c: &Cave, q: Vec3) -> Vec3 {
    let e = 0.2;
    Vec3::new(
        c.density(q + Vec3::X * e) - c.density(q - Vec3::X * e),
        c.density(q + Vec3::Y * e) - c.density(q - Vec3::Y * e),
        c.density(q + Vec3::Z * e) - c.density(q - Vec3::Z * e),
    )
}

/// Луч из воды до стены: точка на поверхности и нормаль к воде.
pub fn hit_wall(c: &Cave, from: Vec3, dir: Vec3) -> Option<(Vec3, Vec3)> {
    if c.density(from) > -0.2 {
        return None;
    }
    let mut t = 0.0;
    while t < 7.0 {
        let p = from + dir * t;
        if c.density(p) > 0.0 {
            let (mut lo, mut hi) = (t - 0.2, t);
            for _ in 0..6 {
                let m = (lo + hi) * 0.5;
                if c.density(from + dir * m) > 0.0 { hi = m } else { lo = m }
            }
            let at = from + dir * lo;
            let n = -gradient(c, at).normalize_or(-dir);
            return Some((at, n));
        }
        t += 0.2;
    }
    None
}

/// Где растёт гнездо: пол, свод или стена.
#[derive(Clone, Copy, PartialEq)]
enum Spot {
    Floor,
    Roof,
    Wall,
}

/// Гнездо: какие виды (с весами) и куда смотрит.
fn theme(roll: f32) -> (Spot, &'static [(Kind, f32)]) {
    use Kind::*;
    match roll {
        x if x < 0.24 => (Spot::Floor, &[(Mushroom, 0.8), (Moss, 0.2)]),
        x if x < 0.40 => (Spot::Floor, &[(Coral, 0.65), (Strands, 0.2), (Moss, 0.15)]),
        x if x < 0.55 => (Spot::Roof, &[(Lantern, 0.75), (Moss, 0.25)]),
        x if x < 0.70 => (Spot::Wall, &[(Fan, 0.7), (Moss, 0.3)]),
        x if x < 0.82 => (Spot::Floor, &[(Lantern, 0.5), (Bulbs, 0.3), (Moss, 0.2)]),
        x if x < 0.92 => (Spot::Floor, &[(Strands, 0.7), (Bulbs, 0.3)]),
        _ => (Spot::Wall, &[(Moss, 0.6), (Bulbs, 0.4)]),
    }
}

/// Растения системы (от зерна мира и места). Растут гнёздами: через 5–9 м по ходу
/// одно гнездо одного вида и цвета, между ними голый камень. В залах гнёзд больше.
pub fn place(c: &Cave, seed: u32) -> Vec<Glow> {
    let mut r = Rng::new(seed as u64 ^ (c.lo.x as u64) << 24 ^ (c.lo.z as u64 & 0xFFFF) ^ 0x6100);
    let mut out: Vec<Glow> = Vec::new();
    let hue_at = |p: Vec3| ((p.x * 0.07).sin() * 1.3 + (p.z * 0.06 + 1.7).cos() * 1.3 + 2.6).floor().clamp(0.0, 3.0) as usize;
    let dir = |r: &mut Rng, spot: Spot| {
        let a = r.range(0.0, std::f32::consts::TAU);
        let y = match spot {
            Spot::Floor => -r.range(0.6, 1.0),
            Spot::Roof => r.range(0.6, 1.0),
            Spot::Wall => r.range(-0.3, 0.3),
        };
        Vec3::new(a.cos(), y, a.sin()).normalize()
    };
    let fits = |spot: Spot, n: Vec3| match spot {
        Spot::Floor => n.y > 0.5,
        Spot::Roof => n.y < -0.4,
        Spot::Wall => n.y.abs() < 0.6,
    };
    let cluster = |r: &mut Rng, centre: Vec3, out: &mut Vec<Glow>| {
        let (spot, kinds) = theme(r.next());
        let mut hue = hue_at(centre);
        if r.next() < 0.3 {
            hue = (hue + 1 + (r.next() * 3.0) as usize) % 4;
        }
        let want = 2 + (r.next() * 3.0) as usize;
        let mut got = 0;
        for _ in 0..want * 4 {
            if got >= want {
                break;
            }
            let from = centre + Vec3::new(r.range(-1.3, 1.3), r.range(-0.4, 0.4), r.range(-1.3, 1.3));
            let Some((at, n)) = hit_wall(c, from, dir(r, spot)) else { continue };
            if !fits(spot, n) || c.under_bed(at) < 1.2 || out.iter().any(|g| g.at.distance_squared(at) < 0.9) {
                continue;
            }
            let mut roll = r.next();
            let kind = kinds.iter().find(|(_, w)| { roll -= w; roll < 0.0 }).map_or(kinds[0].0, |k| k.0);
            let size = if kind == Kind::Coral { r.range(0.9, 1.6) } else { r.range(1.3, 2.3) };
            out.push(Glow { at, n, kind, hue, size });
            got += 1;
        }
    };
    for s in &c.segs {
        let len = s.a.distance(s.b);
        let mut t = r.range(0.0, 3.0);
        while t < len {
            cluster(&mut r, s.a.lerp(s.b, t / len), &mut out);
            t += r.range(9.0, 15.0);
        }
    }
    for g in &c.grottos {
        let n = (g.r * g.r * 0.12).max(2.0) as i32;
        for _ in 0..n {
            let a = r.range(0.0, std::f32::consts::TAU);
            let at = g.c + Vec3::new(a.cos(), 0.0, a.sin()) * g.r * r.range(0.1, 0.65) + Vec3::Y * r.range(-0.2, 0.3) * g.h;
            cluster(&mut r, at, &mut out);
        }
    }
    out
}

/// Где поставить огни: не ближе `apart` друг к другу, у крупных растений (не мох).
pub fn lights(glows: &[Glow], apart: f32) -> Vec<(Vec3, usize)> {
    let mut out: Vec<(Vec3, usize)> = Vec::new();
    for g in glows.iter().filter(|g| !matches!(g.kind, Kind::Moss | Kind::Coral)) {
        if out.iter().all(|(p, _)| p.distance_squared(g.at) > apart * apart) {
            out.push((g.at + g.n * 1.0, g.hue));
        }
    }
    out
}

#[derive(Default)]
struct Buf {
    pos: Vec<[f32; 3]>,
    nrm: Vec<[f32; 3]>,
    col: Vec<[f32; 4]>,
    /// Второй UV для шейдера колыхания (foliage.wesl): x — размах, y — метка «под водой».
    sw: Vec<[f32; 2]>,
}

type Rgb = [f32; 3];

impl Buf {
    fn tri(&mut self, a: Vec3, b: Vec3, c: Vec3, ca: Rgb, cb: Rgb, cc: Rgb) {
        let n = (b - a).cross(c - a).normalize_or(Vec3::Y);
        self.tri_n([a, b, c], [n, n, n], [ca, cb, cc]);
    }

    /// Треугольник с нормалью в каждой вершине: гладкие тела без граней (второй отзыв:
    /// флора «из квадратиков и кубиков»).
    fn tri_n(&mut self, p: [Vec3; 3], n: [Vec3; 3], c: [Rgb; 3]) {
        for k in 0..3 {
            let lin = Color::srgb(c[k][0], c[k][1], c[k][2]).to_linear();
            self.pos.push(p[k].to_array());
            self.nrm.push(n[k].to_array());
            self.col.push([lin.red, lin.green, lin.blue, 1.0]);
            self.sw.push([0.0, 0.0]);
        }
    }

    /// Колыхание вершин с `from` растения `g`: у основания стоят, к кончику качаются сильнее.
    fn sway_from(&mut self, from: usize, g: &Glow) {
        let reach = if g.kind == Kind::Moss { 0.015 } else { 0.11 };
        for k in from..self.pos.len() {
            let h = (Vec3::from(self.pos[k]) - g.at).dot(g.n).max(0.0);
            let t = (h / (0.9 * g.size)).clamp(0.0, 1.0);
            self.sw[k] = [t.powf(1.6) * reach * g.size, 0.001];
        }
    }

    /// Труба от `a` до `b` (радиусы `ra`, `rb`), цвет плавно от `ca` к `cb`.
    #[allow(clippy::too_many_arguments)]
    fn tube(&mut self, a: Vec3, b: Vec3, ra: f32, rb: f32, sides: usize, ca: Rgb, cb: Rgb) {
        // Не меньше 8 граней: 4–5 выглядели квадратными палочками.
        let sides = sides.max(8);
        let ax = (b - a).normalize_or(Vec3::Y);
        let u = if ax.y.abs() > 0.9 { Vec3::X } else { Vec3::Y }.cross(ax).normalize();
        let v = ax.cross(u);
        let dir = |k: usize| {
            let t = k as f32 / sides as f32 * std::f32::consts::TAU;
            u * t.cos() + v * t.sin()
        };
        for k in 0..sides {
            let (d0, d1) = (dir(k), dir(k + 1));
            let (a0, a1) = (a + d0 * ra, a + d1 * ra);
            let (b0, b1) = (b + d0 * rb, b + d1 * rb);
            self.tri_n([a0, a1, b1], [d0, d1, d1], [ca, ca, cb]);
            self.tri_n([a0, b1, b0], [d0, d1, d0], [ca, cb, cb]);
        }
    }

    /// Купол шляпки: центр основания `o`, ось `up`, радиус и высота; снизу тёмная пластинка.
    #[allow(clippy::too_many_arguments)]
    fn dome(&mut self, o: Vec3, up: Vec3, r: f32, h: f32, top: Rgb, edge: Rgb, under: Rgb) {
        let u = if up.y.abs() > 0.9 { Vec3::X } else { Vec3::Y }.cross(up).normalize();
        let v = up.cross(u);
        const S: usize = 14;
        const R: usize = 5;
        let pt = |ring: usize, k: usize| {
            let phi = ring as f32 / R as f32 * std::f32::consts::FRAC_PI_2;
            let t = k as f32 / S as f32 * std::f32::consts::TAU;
            o + (u * t.cos() + v * t.sin()) * r * phi.cos() + up * h * phi.sin()
        };
        // Нормаль эллипсоида шляпки.
        let nr = |p: Vec3| {
            let d = p - o;
            let (a, y) = (d - up * d.dot(up), d.dot(up));
            (a / (r * r) + up * y / (h * h).max(1e-6)).normalize_or(up)
        };
        let mix = |ring: usize| -> Rgb {
            let f = ring as f32 / R as f32;
            std::array::from_fn(|i| edge[i] + (top[i] - edge[i]) * f)
        };
        for ring in 0..R {
            for k in 0..S {
                let (a, b) = (pt(ring, k), pt(ring, k + 1));
                let (c, d) = (pt(ring + 1, k + 1), pt(ring + 1, k));
                self.tri_n([a, b, c], [nr(a), nr(b), nr(c)], [mix(ring), mix(ring), mix(ring + 1)]);
                if ring + 1 < R {
                    self.tri_n([a, c, d], [nr(a), nr(c), nr(d)], [mix(ring), mix(ring + 1), mix(ring + 1)]);
                }
            }
        }
        for k in 0..S {
            self.tri(o + up * 0.01, pt(0, k + 1), pt(0, k), under, under, under);
        }
    }

    /// Шарик (12×8 граней, гладкий): ярче сверху, к низу темнее.
    fn ball(&mut self, o: Vec3, r: f32, c: Rgb) {
        const S: usize = 12;
        const R: usize = 8;
        let pt = |ring: usize, k: usize| {
            let phi = ring as f32 / R as f32 * std::f32::consts::PI - std::f32::consts::FRAC_PI_2;
            let t = k as f32 / S as f32 * std::f32::consts::TAU;
            o + Vec3::new(t.cos() * phi.cos(), phi.sin(), t.sin() * phi.cos()) * r
        };
        let shade = |ring: usize| -> Rgb { c.map(|v| v * (0.65 + 0.35 * ring as f32 / R as f32)) };
        for ring in 0..R {
            for k in 0..S {
                let (a, b) = (pt(ring, k), pt(ring, k + 1));
                let (cc, d) = (pt(ring + 1, k + 1), pt(ring + 1, k));
                let n = |p: Vec3| (p - o).normalize_or(Vec3::Y);
                self.tri_n([a, cc, b], [n(a), n(cc), n(b)], [shade(ring), shade(ring + 1), shade(ring)]);
                self.tri_n([a, d, cc], [n(a), n(d), n(cc)], [shade(ring), shade(ring + 1), shade(ring + 1)]);
            }
        }
    }

    /// Круглое пятно на камне: середина яркая, к краю гаснет в цвет камня.
    fn disc(&mut self, o: Vec3, n: Vec3, r: f32, mid: Rgb, rim: Rgb) {
        let u = if n.y.abs() > 0.9 { Vec3::X } else { Vec3::Y }.cross(n).normalize();
        let v = n.cross(u);
        // Край чуть волнистый и прижат к камню: пятно, а не многоугольник.
        const S: usize = 18;
        let edge = |k: usize| {
            let t = k as f32 / S as f32 * std::f32::consts::TAU;
            o + (u * t.cos() + v * t.sin()) * r * (1.0 + 0.08 * (t * 3.0 + r * 40.0).sin()) - n * 0.02
        };
        for k in 0..S {
            let (a, b) = (edge(k), edge(k + 1));
            self.tri_n([o, b, a], [n, n, n], [mid, rim, rim]);
        }
    }
}

fn dim(c: Rgb, k: f32) -> Rgb {
    c.map(|v| v * k)
}

fn whiten(c: Rgb, k: f32) -> Rgb {
    c.map(|v| v + (1.0 - v) * k)
}

/// Изогнутый стебель: точки от основания вверх, наклон растёт к верху.
fn bend(base: Vec3, up: Vec3, lean: Vec3, len: f32, steps: usize) -> Vec<Vec3> {
    (0..=steps)
        .map(|k| {
            let t = k as f32 / steps as f32;
            base + up * len * t + lean * len * t * t
        })
        .collect()
}

/// Цвета кораллов (не светятся): розовый, охра, сиреневый, серо-зелёный.
const CORAL: [Rgb; 4] = [[0.86, 0.46, 0.52], [0.86, 0.66, 0.36], [0.62, 0.50, 0.82], [0.48, 0.68, 0.56]];

/// Точка, откуда из коралла идут пузырьки (макушка).
pub fn coral_top(g: &Glow) -> Vec3 {
    g.at + g.n * 0.24 * g.size
}

/// Сетки всех растений системы: светящиеся (без освещения) и кораллы (с освещением).
/// `keep(i)` — рисовать ли растение `i` (номер в полном списке: от него форма, чтобы
/// соседи не менялись, когда одно пропадает).
pub fn mesh(glows: &[Glow], seed: u32, keep: impl Fn(usize) -> bool) -> (Option<Mesh>, Option<Mesh>) {
    let mut b = Buf::default();
    let mut lit = Buf::default();
    let rock = [0.10, 0.13, 0.15];
    for (i, g) in glows.iter().enumerate() {
        if !keep(i) {
            continue;
        }
        let (from_b, from_lit) = (b.pos.len(), lit.pos.len());
        mesh_one(&mut b, &mut lit, g, i, seed, rock);
        b.sway_from(from_b, g);
        lit.sway_from(from_lit, g);
    }
    let build = |b: Buf| {
        if b.pos.is_empty() {
            return None;
        }
        let idx: Vec<u32> = (0..b.pos.len() as u32).collect();
        Some(
            Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
                .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, b.pos)
                .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, b.nrm)
                .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, b.col)
                // Шейдер колыхания читает UV_1; UV_0 нужен ему для пары (иначе шейдер не собирается).
                .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0f32, 0.0]; b.sw.len()])
                .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, b.sw)
                .with_inserted_indices(Indices::U32(idx)),
        )
    };
    (build(b), build(lit))
}

/// Геометрия одного растения: светящиеся части в `b`, освещаемые (кораллы) в `lit`.
fn mesh_one(b: &mut Buf, lit: &mut Buf, g: &Glow, i: usize, seed: u32, rock: Rgb) {
    {
        let mut r = Rng::new(seed as u64 ^ (i as u64).wrapping_mul(0x9E37) ^ 0x77);
        let up = g.n;
        let side = if up.y.abs() > 0.9 { Vec3::X } else { Vec3::Y }.cross(up).normalize();
        let fwd = up.cross(side);
        let c = GLOW[g.hue];
        let s = g.size;
        // Растения тянутся к воде и немного вверх, даже на стене.
        let grow = (up + Vec3::Y * 0.6).normalize_or(up);
        let spot = |r: &mut Rng, k: f32| side * r.range(-k, k) * s + fwd * r.range(-k, k) * s;
        match g.kind {
            Kind::Mushroom => {
                // Семья грибов: один большой посередине, вокруг 2–6 мелких разного роста.
                let n = 3 + (r.next() * 5.0) as usize;
                for m in 0..n {
                    let big = if m == 0 { 1.4 } else { r.range(0.35, 0.8) };
                    let base = g.at + spot(&mut r, 0.3) - up * 0.04;
                    let h = r.range(0.25, 0.45) * s * big;
                    let lean = (side * r.range(-0.25, 0.25) + fwd * r.range(-0.25, 0.25)) * 0.6;
                    let pts = bend(base, grow, lean, h, 3);
                    for w in pts.windows(2) {
                        b.tube(w[0], w[1], 0.035 * s * big, 0.028 * s * big, 5, dim(c, 0.35), whiten(dim(c, 0.6), 0.2));
                    }
                    let tip = pts[3];
                    let axis = (pts[3] - pts[2]).normalize_or(grow);
                    let cr = r.range(0.12, 0.2) * s * big;
                    b.dome(tip - axis * cr * 0.15, axis, cr, cr * 0.65, whiten(c, 0.35), c, dim(c, 0.45));
                }
            }
            Kind::Bulbs => {
                // Гроздь светящихся ягод на тонких изогнутых стебельках.
                let n = 4 + (r.next() * 4.0) as usize;
                for _ in 0..n {
                    let base = g.at + spot(&mut r, 0.22) - up * 0.03;
                    let len = r.range(0.12, 0.35) * s;
                    let lean = (side * r.range(-0.7, 0.7) + fwd * r.range(-0.7, 0.7)) * 0.5;
                    let pts = bend(base, grow, lean, len, 3);
                    for w in pts.windows(2) {
                        b.tube(w[0], w[1], 0.014 * s, 0.01 * s, 4, dim(c, 0.3), dim(c, 0.55));
                    }
                    b.ball(pts[3], r.range(0.05, 0.1) * s, whiten(c, 0.15));
                }
            }
            Kind::Strands => {
                // Пучок мягких нитей: тонкие, изогнутые в одну сторону, к кончику ярче, на конце капля.
                let n = 5 + (r.next() * 5.0) as usize;
                let sway = (side * r.range(-1.0, 1.0) + fwd * r.range(-1.0, 1.0)).normalize_or(side) * r.range(0.2, 0.5);
                for _ in 0..n {
                    let base = g.at + spot(&mut r, 0.18) - up * 0.04;
                    let len = r.range(0.5, 1.1) * s;
                    let lean = sway + side * r.range(-0.2, 0.2) + fwd * r.range(-0.2, 0.2);
                    let pts = bend(base, grow, lean, len, 5);
                    let steps = (pts.len() - 1) as f32;
                    let rad = |t: f32| 0.022 * s * (1.0 - t * 0.7);
                    for (k, w) in pts.windows(2).enumerate() {
                        let (t0, t1) = (k as f32 / steps, (k + 1) as f32 / steps);
                        b.tube(w[0], w[1], rad(t0), rad(t1), 4, dim(c, 0.3 + 0.6 * t0), dim(c, 0.3 + 0.6 * t1));
                    }
                    b.ball(pts[5], 0.03 * s, whiten(c, 0.4));
                }
            }
            Kind::Moss => {
                // Светящийся лишайник: круглые пятна разного размера, середина ярче, край в цвет камня.
                let n = 3 + (r.next() * 4.0) as usize;
                for _ in 0..n {
                    let o = g.at + spot(&mut r, 0.4) + up * 0.03;
                    let rad = r.range(0.1, 0.28) * s;
                    let k = r.range(0.6, 0.9);
                    b.disc(o, up, rad, dim(c, k), rock);
                }
            }
            Kind::Coral => {
                // Мозговой коралл: приплюснутый купол, по нему извилистые борозды.
                let base = CORAL[g.hue];
                let groove = dim(base, 0.45);
                let rad = 0.3 * s;
                let ph = r.range(0.0, 6.0);
                const S: usize = 28;
                const R: usize = 10;
                let pt = |ring: usize, k: usize| -> (Vec3, f32) {
                    let phi = ring as f32 / R as f32 * std::f32::consts::FRAC_PI_2;
                    let t = k as f32 / S as f32 * std::f32::consts::TAU;
                    let f = (t * 7.0 + (phi * 6.0 + t * 2.0 + ph).sin() * 2.5 + phi * 9.0).sin();
                    let rr = rad * (1.0 + 0.06 * f);
                    let o = g.at - up * 0.05 + (side * t.cos() + fwd * t.sin()) * rr * phi.cos() + up * rr * 0.75 * phi.sin();
                    (o, f)
                };
                let col = |f: f32| -> Rgb { std::array::from_fn(|i| groove[i] + (base[i] - groove[i]) * (f * 0.5 + 0.5)) };
                for ring in 0..R {
                    for k in 0..S {
                        let (a, fa) = pt(ring, k);
                        let (bb, fb) = pt(ring, k + 1);
                        let (cc, fc) = pt(ring + 1, k + 1);
                        let (d, fd) = pt(ring + 1, k);
                        let c0 = g.at - up * 0.05;
                        let nn = |p: Vec3| ((p - c0) - up * (p - c0).dot(up) * 0.25).normalize_or(up);
                        lit.tri_n([a, bb, cc], [nn(a), nn(bb), nn(cc)], [col(fa), col(fb), col(fc)]);
                        if ring + 1 < R {
                            lit.tri_n([a, cc, d], [nn(a), nn(cc), nn(d)], [col(fa), col(fc), col(fd)]);
                        }
                    }
                }
            }
            Kind::Lantern => {
                let bright = whiten(c, 0.3);
                if up.y < -0.4 {
                    // На своде: 2–4 нити свисают вниз, по нити бусина, внизу большой шар.
                    let n = 2 + (r.next() * 3.0) as usize;
                    for _ in 0..n {
                        let base = g.at + spot(&mut r, 0.3) + up * 0.03;
                        let len = r.range(0.35, 0.8) * s;
                        let lean = (side * r.range(-0.15, 0.15) + fwd * r.range(-0.15, 0.15)) * 0.5;
                        let pts = bend(base, Vec3::NEG_Y, lean, len, 4);
                        for w in pts.windows(2) {
                            b.tube(w[0], w[1], 0.012 * s, 0.01 * s, 4, dim(c, 0.3), dim(c, 0.5));
                        }
                        b.ball(pts[2], 0.03 * s, dim(c, 0.8));
                        b.ball(pts[4] - Vec3::Y * 0.05 * s, r.range(0.06, 0.09) * s, bright);
                    }
                } else {
                    // На полу: 1–3 стебля загнуты крючком, с крючка висит шар под шляпкой.
                    let n = 1 + (r.next() * 3.0) as usize;
                    for m in 0..n {
                        let big = if m == 0 { 1.0 } else { r.range(0.6, 0.85) };
                        let base = g.at + spot(&mut r, 0.35) - up * 0.04;
                        let h = r.range(0.45, 0.65) * s * big;
                        let away = (side * r.range(-1.0, 1.0) + fwd * r.range(-1.0, 1.0)).with_y(0.0).normalize_or(Vec3::X);
                        let pts = bend(base, Vec3::Y, away * 0.12, h, 4);
                        for w in pts.windows(2) {
                            b.tube(w[0], w[1], 0.03 * s * big, 0.02 * s * big, 5, dim(c, 0.25), dim(c, 0.45));
                        }
                        let top = pts[4];
                        let hook = top + away * 0.16 * s * big + Vec3::Y * 0.05 * s * big;
                        let tip = hook + away * 0.06 * s * big - Vec3::Y * 0.1 * s * big;
                        b.tube(top, hook, 0.02 * s * big, 0.017 * s * big, 5, dim(c, 0.45), dim(c, 0.5));
                        b.tube(hook, tip, 0.017 * s * big, 0.013 * s * big, 5, dim(c, 0.5), dim(c, 0.55));
                        let rr = 0.075 * s * big;
                        let ball = tip - Vec3::Y * rr * 1.1;
                        b.ball(ball, rr, bright);
                        b.dome(ball + Vec3::Y * rr * 0.55, Vec3::Y, rr * 1.15, rr * 0.6, dim(c, 0.5), dim(c, 0.35), dim(c, 0.6));
                    }
                }
            }
            Kind::Fan => {
                // Веер: 3–5 плоских листьев из одной точки, жилка посередине яркая, края тусклые.
                let n = 3 + (r.next() * 3.0) as usize;
                let out = (grow * 0.55 + up * 0.45).normalize_or(up);
                let across = out.cross(up).normalize_or(side);
                for k in 0..n {
                    let ang = (k as f32 / (n - 1).max(1) as f32 - 0.5) * 1.5 + r.range(-0.12, 0.12);
                    let d = (out * ang.cos() + across * ang.sin()).normalize_or(out);
                    let wv = d.cross(up).normalize_or(side);
                    // Лист — гладкий овал, выгнутый дугой: 6 поясов вдоль, жилка посередине.
                    let len = r.range(0.2, 0.34) * s;
                    let base = g.at + up * 0.03;
                    let w = len * 0.3;
                    let (cb, ct, ce, cm) = (dim(c, 0.3), whiten(c, 0.2), dim(c, 0.12), dim(c, 0.75));
                    const L: usize = 6;
                    let spine = |t: f32| base + d * len * t + up * 0.12 * s * (t * std::f32::consts::PI).sin() * 0.6;
                    let half = |t: f32| w * (t * std::f32::consts::PI).sin().powf(0.7);
                    let mix = |a: Rgb, bb: Rgb, t: f32| -> Rgb { std::array::from_fn(|i| a[i] + (bb[i] - a[i]) * t) };
                    for q in 0..L {
                        let (t0, t1) = (q as f32 / L as f32, (q + 1) as f32 / L as f32);
                        let (m0, m1) = (spine(t0), spine(t1));
                        let (h0, h1) = (half(t0), half(t1));
                        // Края листа чуть загнуты вниз.
                        let (l0, l1) = (m0 + wv * h0 - up * h0 * 0.25, m1 + wv * h1 - up * h1 * 0.25);
                        let (r0, r1) = (m0 - wv * h0 - up * h0 * 0.25, m1 - wv * h1 - up * h1 * 0.25);
                        let (cm0, cm1) = (mix(cb, cm, (t0 * 2.0).min(1.0)), if t1 > 0.9 { ct } else { cm });
                        b.tri(m0, l0, l1, cm0, ce, ce);
                        b.tri(m0, l1, m1, cm0, ce, cm1);
                        b.tri(m0, r1, r0, cm0, ce, ce);
                        b.tri(m0, m1, r1, cm0, cm1, ce);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::terrain;

    #[test]
    fn tunnels_glow() {
        let _g = terrain::lock_seed(12345);
        for c in super::super::plan::generate(12345) {
            let g = place(&c, 12345);
            let l = lights(&g, super::super::LIGHT_APART);
            assert!(g.len() > 60, "мало растений: {}", g.len());
            for k in [Kind::Coral, Kind::Lantern, Kind::Fan, Kind::Mushroom] {
                assert!(g.iter().any(|p| p.kind == k), "нет вида {k:?}");
            }
            assert!(l.len() >= 6, "мало огней: {}", l.len());
            // Растения на камне, не в воде посреди хода.
            for p in &g {
                assert!(c.density(p.at - p.n * 0.15) > -0.3, "растение висит в воде: {:?}", p.at);
            }
        }
    }
}
