//! Летящий песок и пыль Кевина (переделано 2026-12-15, просьба «частицы и эффекты Кевина переделать»;
//! раньше — пул сущностей-кубиков).
//!
//! - Песчинки (`Grain`): мягкие капельки, вытянутые по ходу полёта; летят дугой и гаснут на песке.
//! - Пыль (`Puff`): полупрозрачные клубы с рваным краем, растут, тормозят о воздух, уходят по ветру.
//! - Струя (`Jet`): доля секунды выбрасывает песчинки одним пучком — извержение из струй, а не ровный шар.
//!
//! Всё это простые списки, без сущностей: каждый кадр из них пишутся две сетки (песчинки и пыль)
//! лицом к игроку. Нормаль вверх, материал со светом: песок в воздухе того же тона, что бархан, и
//! темнеет ночью сам. Материал `Blend` не пишет глубину (тени в углах по нему не дрожат).
//!
//! `Ground` — кэш высот и цветов узлов рельефа: высота в `terrain` каждый раз считается шумом.

use super::tuning as k;
use crate::world::terrain;
use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use std::f32::consts::TAU;

/// Ветер, который сносит пыль, м/с.
const WIND: Vec3 = Vec3::new(0.9, 0.0, 0.35);
/// Пиксель картинки (360 строк) на расстоянии 1 м: мельче этого песчинка мерцала бы.
const PIXEL: f32 = 0.0038;

/// Высоты и цвета узлов рельефа рядом с Кевином.
#[derive(Default)]
pub struct Ground {
    h: HashMap<(i32, i32), f32>,
    c: HashMap<(i32, i32), [f32; 3]>,
    age: f32,
}

impl Ground {
    /// Раз в несколько секунд кэш сбрасывается: песок могли копать, Кевин уплыл.
    pub fn tick(&mut self, dt: f32) {
        self.age += dt;
        if self.age > 6.0 {
            *self = Self::default();
        }
    }

    fn node(&mut self, x: i32, z: i32) -> f32 {
        *self.h.entry((x, z)).or_insert_with(|| terrain::node_height(x, z))
    }

    /// Как `terrain::surface_y` (те же треугольники).
    pub fn y(&mut self, p: Vec2) -> f32 {
        let (o, f) = (p.floor(), p - p.floor());
        let (x, z) = (o.x as i32, o.y as i32);
        let (a, d) = (self.node(x, z), self.node(x + 1, z + 1));
        if f.x >= f.y {
            let b = self.node(x + 1, z);
            a + (b - a) * f.x + (d - b) * f.y
        } else {
            let c = self.node(x, z + 1);
            a + (d - c) * f.x + (c - a) * f.y
        }
    }

    pub fn normal(&mut self, p: Vec2) -> Vec3 {
        let dx = self.y(p + Vec2::X) - self.y(p - Vec2::X);
        let dz = self.y(p + Vec2::Y) - self.y(p - Vec2::Y);
        Vec3::new(-dx, 2.0, -dz).normalize()
    }

    fn node_color(&mut self, x: i32, z: i32) -> Vec3 {
        let h = self.node(x, z);
        let c = *self.c.entry((x, z)).or_insert_with(|| {
            let c = terrain::node_color(x, z, h, 1.0);
            let l = Color::srgb(c[0], c[1], c[2]).to_linear();
            [l.red, l.green, l.blue]
        });
        Vec3::from(c)
    }

    /// Цвет песка (линейный), плавно между узлами — как у рельефа.
    pub fn color(&mut self, p: Vec2) -> Vec3 {
        let (o, f) = (p.floor(), p - p.floor());
        let (x, z) = (o.x as i32, o.y as i32);
        let a = self.node_color(x, z).lerp(self.node_color(x + 1, z), f.x);
        let b = self.node_color(x, z + 1).lerp(self.node_color(x + 1, z + 1), f.x);
        a.lerp(b, f.y)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Grain {
    pub p: Vec3,
    pub v: Vec3,
    size: f32,
    /// Яркость: глубинный песок темнее.
    shade: f32,
    age: f32,
    /// Высота песка под ней и через сколько её перепроверить.
    floor: f32,
    check: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Puff {
    pub p: Vec3,
    v: Vec3,
    /// Размер в начале и в конце, м.
    size: (f32, f32),
    life: f32,
    alpha: f32,
    /// Сопротивление воздуха, 1/с.
    drag: f32,
    /// Появится через столько секунд.
    wait: f32,
    age: f32,
    rot: f32,
    spin: f32,
    kind: u8,
    floor: f32,
    check: f32,
}

impl Puff {
    /// Размер и непрозрачность сейчас: быстро разбухает, потом медленно растёт и тает.
    fn look(&self) -> (f32, f32) {
        let t = (self.age / self.life).clamp(0.0, 1.0);
        let grow = 1.0 - (1.0 - t).powi(3);
        let a = (t / 0.08).min(1.0) * (1.0 - t).powf(1.4);
        (self.size.0 + (self.size.1 - self.size.0) * grow, self.alpha * a)
    }
}

#[derive(Clone, Copy, Debug)]
struct Jet {
    p: Vec3,
    v: Vec3,
    left: f32,
    secs: f32,
    rate: f32,
    acc: f32,
}

pub struct Sand {
    pub grains: Vec<Grain>,
    pub puffs: Vec<Puff>,
    jets: Vec<Jet>,
    rng: u32,
}

impl Default for Sand {
    fn default() -> Self {
        Self { grains: Vec::new(), puffs: Vec::new(), jets: Vec::new(), rng: 0x51ed_270b }
    }
}

impl Sand {
    pub fn rand(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        (self.rng >> 8) as f32 / (1u32 << 24) as f32
    }

    pub fn range(&mut self, a: f32, b: f32) -> f32 {
        a + self.rand() * (b - a)
    }

    pub fn alive(&self) -> bool {
        !self.grains.is_empty() || !self.puffs.is_empty() || !self.jets.is_empty()
    }

    pub fn grain(&mut self, p: Vec3, v: Vec3, size: f32) {
        if self.grains.len() < k::MAX_GRAINS {
            let shade = self.range(0.50, 0.98);
            self.grains.push(Grain { p, v, size, shade, age: 0.0, floor: f32::MIN, check: 0.0 });
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn puff(&mut self, p: Vec3, v: Vec3, size: (f32, f32), life: f32, alpha: f32, drag: f32, wait: f32) {
        if self.puffs.len() < k::MAX_PUFFS {
            let (rot, spin, kind) = (self.range(0.0, TAU), self.range(-0.35, 0.35), (self.rand() * 4.0) as u8 % 4);
            self.puffs.push(Puff { p, v, size, life, alpha, drag, wait, age: 0.0, rot, spin, kind, floor: f32::MIN, check: 0.0 });
        }
    }

    /// Извержение силы `s` в точке песка `at`; `fwd` — куда плыла голова, `slam` — удар сверху:
    /// струи ниже и шире, пыльный вал сильнее.
    pub fn erupt(&mut self, at: Vec3, s: f32, fwd: Vec2, slam: bool) {
        let lift = s.sqrt();
        let fwd = Vec3::new(fwd.x, 0.0, fwd.y);
        let ray = |a: f32| Vec3::new(a.cos(), 0.0, a.sin());
        // Струи по кругу вокруг головы, все разные.
        let n = (k::ERUPT_JETS * s) as usize;
        for i in 0..n {
            let d = ray((i as f32 + self.rand()) / n as f32 * TAU);
            let tall = self.rand().powf(1.3);
            let (up, out) = if slam { (6.0 + 9.0 * tall, self.range(5.0, 10.0)) } else { (7.0 + 13.0 * tall, self.range(1.8, 5.0)) };
            let secs = self.range(0.16, 0.42);
            let rate = self.range(0.6, 1.3) * k::ERUPT_JET_RATE;
            let p = at + d * k::RADIUS_HEAD * self.range(0.75, 1.15);
            self.jets.push(Jet { p, v: (d * out + Vec3::Y * up) * lift + fwd * 1.5, left: secs, secs, rate, acc: 0.0 });
        }
        // Низкая корона: песок, вытолкнутый в стороны.
        for _ in 0..(k::ERUPT_CROWN * s) as usize {
            let d = ray(self.rand() * TAU);
            let v = d * self.range(3.0, 9.5) * lift + Vec3::Y * self.range(1.5, 6.5) * lift + fwd;
            let (from, size) = (self.range(0.8, 1.3), self.range(0.12, 0.45));
            self.grain(at + d * k::RADIUS_HEAD * from + Vec3::Y * 0.15, v, size);
        }
        // Пыльный вал по песку: катится наружу и быстро тормозит.
        let n = (k::ERUPT_RING * s) as usize;
        for i in 0..n {
            let d = ray((i as f32 + self.rand()) / n as f32 * TAU);
            let speed = self.range(10.0, 20.0) * lift * if slam { 1.4 } else { 1.0 };
            let size = (self.range(1.8, 3.0) * lift, self.range(6.0, 9.0) * lift);
            let life = self.range(1.5, 2.6);
            self.puff(at + d * k::RADIUS_HEAD * 0.8 + Vec3::Y * 0.5, d * speed + Vec3::Y * 0.7, size, life, 0.95, 2.3, 0.0);
        }
        // Столб пыли за струями.
        for _ in 0..(k::ERUPT_COLUMN * s) as usize {
            let d = ray(self.rand() * TAU);
            let up = self.range(4.0, 24.0) * lift * if slam { 0.6 } else { 1.0 };
            let size = (self.range(2.2, 3.6) * lift, self.range(6.0, 10.0) * lift);
            let (life, wait) = (self.range(1.8, 3.2), self.rand() * 0.2);
            let (from, out) = (self.range(0.3, 2.2), self.range(0.6, 2.4));
            self.puff(at + d * from + Vec3::Y * 0.8, d * out + Vec3::Y * up + fwd, size, life, 0.92, 1.3, wait);
        }
        // Дымка, которая ещё долго висит над местом.
        for _ in 0..(k::ERUPT_HAZE * s) as usize {
            let d = ray(self.rand() * TAU) * self.range(1.0, 5.0) * lift;
            let (life, wait, up) = (self.range(3.5, 5.5), self.range(0.3, 0.9), self.range(0.8, 2.6));
            self.puff(at + d + Vec3::Y * up, Vec3::Y * 0.25, (4.0 * lift, 10.0 * lift), life, 0.38, 0.8, wait);
        }
    }

    pub fn step(&mut self, dt: f32, ground: &mut Ground) {
        let mut jets = std::mem::take(&mut self.jets);
        for j in &mut jets {
            j.left -= dt;
            let f = (j.left / j.secs).clamp(0.0, 1.0);
            j.acc += j.rate * dt * (0.4 + 0.6 * f);
            while j.acc >= 1.0 {
                j.acc -= 1.0;
                // Струя слабеет к концу; верх пучка плотнее.
                let power = (0.45 + 0.55 * f) * self.range(0.72, 1.04);
                let loose = Vec3::new(self.rand() - 0.5, self.rand() - 0.5, self.rand() - 0.5) * 1.5;
                let (back, size) = (self.rand() * dt, self.range(0.14, 0.55));
                self.grain(j.p + loose * 0.22 + j.v * back, j.v * power + loose, size);
            }
        }
        jets.retain(|j| j.left > 0.0);
        self.jets = jets;

        self.grains.retain_mut(|g| {
            g.age += dt;
            g.v.y -= 9.8 * dt;
            g.v *= 1.0 - 0.12 * dt;
            g.p += g.v * dt;
            g.check -= dt;
            if g.check <= 0.0 {
                g.check = 0.12;
                g.floor = ground.y(g.p.xz());
            }
            g.age < 6.0 && !(g.v.y < 0.0 && g.p.y < g.floor)
        });
        self.puffs.retain_mut(|p| {
            if p.wait > 0.0 {
                p.wait -= dt;
                return true;
            }
            p.age += dt;
            p.v *= (-p.drag * dt).exp();
            p.p += (p.v + WIND * (p.age / p.life).min(1.0)) * dt;
            p.rot += p.spin * dt;
            p.check -= dt;
            if p.check <= 0.0 {
                p.check = 0.2;
                p.floor = ground.y(p.p.xz());
            }
            // Клуб лежит на песке, а не режется им пополам.
            p.p.y = p.p.y.max(p.floor + p.look().0 * 0.26);
            p.age < p.life
        });
    }
}

/// Вершины одной из двух сеток.
#[derive(Default)]
struct Quads {
    pos: Vec<[f32; 3]>,
    uv: Vec<[f32; 2]>,
    col: Vec<[f32; 4]>,
}

impl Quads {
    /// Четырёхугольник; `uv` — угол и сторона клетки картинки, `low` — высота песка:
    /// углы ниже неё почти прозрачны, иначе на песке видна резкая линия.
    fn quad(&mut self, c: Vec3, right: Vec3, up: Vec3, uv: (Vec2, f32), col: [f32; 4], low: f32) {
        let (o, s) = uv;
        for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            let p = c + right * x + up * y;
            self.pos.push(p.to_array());
            self.uv.push([o.x + (x * 0.5 + 0.5) * s, o.y + (0.5 - y * 0.5) * s]);
            let a = if p.y < low { 0.35 } else { 1.0 };
            // Верх клуба на свету, низ в тени (по миру, а не по повёрнутой картинке).
            let l = if low > f32::MIN { 0.85 + 0.35 * ((p.y - c.y) / up.length().max(0.01)).clamp(-1.0, 1.0) } else { 1.0 };
            self.col.push([col[0] * l, col[1] * l, col[2] * l, col[3] * a]);
        }
    }

    /// Пишет сетку; `false` — рисовать нечего.
    fn write(self, m: &mut Mesh) -> bool {
        let n = self.pos.len();
        if n == 0 {
            return false;
        }
        let mut idx = Vec::with_capacity(n / 4 * 6);
        for q in 0..(n / 4) as u32 {
            let a = q * 4;
            idx.extend_from_slice(&[a, a + 1, a + 2, a, a + 2, a + 3]);
        }
        m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 1.0, 0.0]; n]);
        m.insert_attribute(Mesh::ATTRIBUTE_POSITION, self.pos);
        m.insert_attribute(Mesh::ATTRIBUTE_UV_0, self.uv);
        m.insert_attribute(Mesh::ATTRIBUTE_COLOR, self.col);
        m.insert_indices(Indices::U32(idx));
        true
    }
}

/// Сетка-заготовка с нужными полями.
pub fn empty_mesh() -> Mesh {
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0f32; 3]; 3])
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 1.0, 0.0]; 3])
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0f32; 2]; 3])
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vec![[1.0f32; 4]; 3])
        .with_inserted_indices(Indices::U32(vec![0, 1, 2]))
}

/// Песчинки: вершины относительно `origin`, глаз в `eye`, `tone` — цвет песка.
pub fn write_grains(m: &mut Mesh, sand: &Sand, origin: Vec3, eye: Vec3, tone: Vec3) -> bool {
    let mut q = Quads::default();
    for g in &sand.grains {
        let to = eye - g.p;
        let dist = to.length().max(0.01);
        let view = to / dist;
        let speed = g.v.length();
        let along = (g.v - view * g.v.dot(view)).normalize_or(Vec3::Y);
        let side = along.cross(view).normalize_or(Vec3::X);
        // Вдали не тоньше пикселя, зато прозрачнее;
        let want = g.size * 0.5;
        // и вблизи не шире нескольких пикселей: песчинка у самых глаз — не шар.
        let half = want.min(dist * PIXEL * 2.6).max(dist * PIXEL * 0.5);
        let a = (want / half).min(1.0).powf(0.6) * (g.age / 0.05).min(1.0);
        let c = tone * g.shade;
        q.quad(g.p - origin, side * half, along * half * (1.0 + (speed * 0.16).min(2.2)), (Vec2::ZERO, 1.0), [c.x, c.y, c.z, a], f32::MIN);
    }
    q.write(m)
}

/// Клубы пыли, дальние первыми.
pub fn write_dust(m: &mut Mesh, sand: &Sand, origin: Vec3, eye: Vec3, tone: Vec3) -> bool {
    let mut order: Vec<(f32, &Puff)> = sand.puffs.iter().filter(|p| p.wait <= 0.0).map(|p| (p.p.distance_squared(eye), p)).collect();
    order.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut q = Quads::default();
    let c = tone;
    for (d2, p) in order {
        let dist = d2.sqrt().max(0.01);
        let view = (eye - p.p) / dist;
        let right = Vec3::Y.cross(view).normalize_or(Vec3::X);
        let up = view.cross(right);
        let (s, r) = p.rot.sin_cos();
        let (size, alpha) = p.look();
        let half = size * 0.5;
        // У самых глаз клуб прозрачный: не белая стена во весь экран.
        let near = ((dist - 0.8) / (half + 2.0)).clamp(0.0, 1.0);
        let uv = (Vec2::new((p.kind % 2) as f32, (p.kind / 2) as f32) * 0.5, 0.5);
        q.quad(p.p - origin, (right * r + up * s) * half, (up * r - right * s) * half, uv, [c.x, c.y, c.z, alpha * near], p.floor - origin.y);
    }
    q.write(m)
}

fn image(n: usize, px: Vec<u8>) -> Image {
    let mut img = Image::new(
        Extent3d { width: n as u32, height: n as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        px,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    img.sampler = ImageSampler::linear();
    img
}

/// Мягкая капелька 16×16.
pub fn grain_texture() -> Image {
    let n = 16;
    let mut px = Vec::with_capacity(n * n * 4);
    for y in 0..n {
        for x in 0..n {
            let p = (Vec2::new(x as f32, y as f32) + 0.5) / n as f32 * 2.0 - 1.0;
            let a = ((1.0 - p.length()) * 5.0).clamp(0.0, 1.0);
            px.extend_from_slice(&[255, 255, 255, (a * 255.0) as u8]);
        }
    }
    image(n, px)
}

/// Четыре разных клуба пыли, 2×2 по 64 пикселя: край рваный, внутри комковатый.
pub fn dust_texture() -> Image {
    let cell = 64usize;
    let n = cell * 2;
    let mut px = vec![255u8; n * n * 4];
    for y in 0..n {
        for x in 0..n {
            let kind = (x / cell + y / cell * 2) as f32;
            let p = (Vec2::new((x % cell) as f32, (y % cell) as f32) + 0.5) / cell as f32 * 2.0 - 1.0;
            let q = p * 2.1 + Vec2::splat(20.0 + kind * 31.0);
            let lump = terrain::fbm(q.x, q.y, 4, 911);
            let r = p.length() + (0.5 - lump) * 0.95;
            let a = ((0.82 - r) / 0.62).clamp(0.0, 1.0);
            // К краю клетки — ровно ноль, чтобы не было видно квадрата.
            let edge = ((1.0 - p.length()) / 0.18).clamp(0.0, 1.0);
            let l = 0.72 + 0.28 * ((lump - 0.3) * 2.2).clamp(0.0, 1.0);
            let i = (y * n + x) * 4;
            let v = (l * 255.0) as u8;
            px[i..i + 4].copy_from_slice(&[v, v, v, (a * a * (3.0 - 2.0 * a) * edge * 255.0) as u8]);
        }
    }
    image(n, px)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ground_cache_matches_terrain() {
        let _seed = terrain::lock_seed(12345);
        let mut g = Ground::default();
        for i in 0..200 {
            let p = Vec2::new(60.0 + i as f32 * 0.37, -80.0 + i as f32 * 0.83);
            assert!((g.y(p) - terrain::surface_y(p.x, p.y)).abs() < 1e-3, "{p}");
        }
    }

    #[test]
    fn strongest_eruption_fits_and_ends() {
        let _seed = terrain::lock_seed(12345);
        let (mut s, mut g) = (Sand::default(), Ground::default());
        let at = Vec3::new(40.0, g.y(Vec2::new(40.0, 40.0)), 40.0);
        s.erupt(at, k::ERUPT_SLAM, Vec2::Y, true);
        let (mut grains, mut puffs) = (0, 0);
        for i in 0..(60 * 12) {
            s.step(1.0 / 60.0, &mut g);
            grains = grains.max(s.grains.len());
            puffs = puffs.max(s.puffs.len());
            assert!(s.grains.iter().all(|g| g.p.is_finite()) && s.puffs.iter().all(|p| p.p.is_finite()), "{i}");
        }
        println!("песчинок {grains}, клубов {puffs}");
        // Предел не забит до отказа: хватает и на песок с тела, и на след.
        assert!(grains > 250 && grains < k::MAX_GRAINS, "{grains}");
        assert!(puffs > 40 && puffs < k::MAX_PUFFS, "{puffs}");
        // Через 12 с ничего не осталось.
        assert!(!s.alive());
    }

    #[test]
    fn dust_texture_is_dense_inside_and_clear_at_the_border() {
        let img = dust_texture();
        let px = img.data.as_ref().expect("пиксели");
        let alpha = |x: usize, y: usize| px[(y * 128 + x) * 4 + 3] as u32;
        for (cx, cy) in [(0, 0), (64, 0), (0, 64), (64, 64)] {
            let mid: u32 = (0..16).flat_map(|y| (0..16).map(move |x| (x, y))).map(|(x, y)| alpha(cx + 24 + x, cy + 24 + y)).sum::<u32>() / 256;
            println!("середина {mid}");
            assert!(mid > 150, "клуб {cx},{cy}: {mid}");
            assert!((0..64).all(|i| alpha(cx + i, cy) < 12 && alpha(cx, cy + i) < 12 && alpha(cx + 63, cy + i) < 12));
        }
    }

    #[test]
    fn puff_grows_and_fades() {
        let mut s = Sand::default();
        s.puff(Vec3::ZERO, Vec3::ZERO, (1.0, 4.0), 2.0, 0.5, 1.0, 0.0);
        let at = |age: f32| Puff { age, ..s.puffs[0] }.look();
        assert_eq!(at(0.0).1, 0.0);
        assert!(at(0.3).1 > 0.3 && at(1.5).1 < at(0.5).1 && at(2.0).1 < 1e-4);
        assert!(at(0.2).0 < at(1.0).0 && (at(2.0).0 - 4.0).abs() < 1e-4);
    }

    #[test]
    fn meshes_have_matching_vertices() {
        let (mut s, mut m) = (Sand::default(), empty_mesh());
        let eye = Vec3::new(0.0, 2.0, 20.0);
        assert!(!write_dust(&mut m, &s, Vec3::ZERO, eye, Vec3::ONE));
        s.erupt(Vec3::ZERO, 1.0, Vec2::Y, false);
        assert!(write_grains(&mut m, &s, Vec3::ZERO, eye, Vec3::ONE));
        assert_eq!(m.count_vertices(), s.grains.len() * 4);
        assert!(write_dust(&mut m, &s, Vec3::ZERO, eye, Vec3::ONE));
        assert_eq!(m.count_vertices(), s.puffs.iter().filter(|p| p.wait <= 0.0).count() * 4);
    }
}
