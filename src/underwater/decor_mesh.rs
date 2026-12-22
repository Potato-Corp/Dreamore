//! Материал подводного мира и сборка одного меша на чанк из списка предметов.

use super::config::{MAX_PALETTES, cfg};
use super::placement::{Inst, Kind};
use crate::nature::models::Rng;
use crate::pixel::PixelSettings;
use crate::sky::linear;
use bevy::asset::RenderAssetUsages;
use bevy::camera::primitives::Aabb;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;
use std::f32::consts::{PI, TAU};

// ---------- материал ----------

#[derive(Clone, Debug, ShaderType)]
pub struct UwUniform {
    pub a: Vec4,
    pub b: Vec4,
    /// Каустики: размер ячейки, скорость, сила, уровень воды.
    pub c: Vec4,
    /// Вид флоры: ступеней света, ободок, множитель плотности текселей, глубина затухания каустик.
    pub d: Vec4,
    /// Качание ламинарии и мягких кораллов (`Sway`): скорость, размах, вторая волна, течение.
    pub e: Vec4,
    pub f: Vec4,
    /// Палитры `underwater_flora.ron` по 4 цвета: основа, тень, блик, акцент (линейные).
    pub pal: [Vec4; MAX_PALETTES * 4],
}

impl Default for UwUniform {
    fn default() -> Self {
        Self { a: Vec4::ZERO, b: Vec4::ZERO, c: Vec4::ZERO, d: Vec4::ZERO, e: Vec4::ZERO, f: Vec4::ZERO, pal: [Vec4::ZERO; MAX_PALETTES * 4] }
    }
}

#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub struct UwSurface {
    #[uniform(100)]
    pub u: UwUniform,
}

impl MaterialExtension for UwSurface {
    fn vertex_shader() -> ShaderRef {
        "shaders/underwater.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/underwater.wesl".into()
    }
    /// Вершины двигает шейдер: в prepass они бы стояли.
    fn enable_prepass() -> bool {
        false
    }
    fn enable_shadows() -> bool {
        false
    }
}

pub type UwMaterial = ExtendedMaterial<StandardMaterial, UwSurface>;

/// Материалы: декор, ламинария, пузыри, рыбы (номер — режим шейдера).
#[derive(Resource)]
pub struct UwMats(pub [Handle<UwMaterial>; 4]);

/// `night` — 0 днём, 1 ночью: светящаяся флора ярче, ламинария мерцает (просьба 2026-12-04).
fn uniform(s: &PixelSettings, mode: usize, night: f32) -> UwUniform {
    let flags = (s.texel_snap as u32) | ((s.light_banding as u32) << 1) | ((s.dither as u32) << 3);
    let f = cfg();
    let (l, k) = (f.look, f.look.caustics);
    UwUniform {
        a: Vec4::new(s.texel_density, s.light_bands as f32, s.dither_strength, flags as f32),
        b: Vec4::new(mode as f32, 0.8, 0.6, night),
        c: Vec4::new(k.size, k.speed, k.strength, crate::water::WATER_Y),
        d: Vec4::new(l.bands.clamp(2, 4) as f32, l.rim, l.texel_scale, k.depth),
        e: Vec4::new(f.kelp_sway.speed, f.kelp_sway.amplitude, f.kelp_sway.wave, f.kelp_sway.current),
        f: Vec4::new(f.soft_coral_sway.speed, f.soft_coral_sway.amplitude, f.soft_coral_sway.wave, f.soft_coral_sway.current),
        pal: f.palette_table(),
    }
}

pub fn setup(mut commands: Commands, s: Res<PixelSettings>, mut mats: ResMut<Assets<UwMaterial>>) {
    commands.insert_resource(UwMats(std::array::from_fn(|mode| {
        mats.add(UwMaterial {
            base: StandardMaterial { perceptual_roughness: 1.0, reflectance: 0.0, cull_mode: None, ..default() },
            extension: UwSurface { u: uniform(&s, mode, 0.0) },
        })
    })));
}

/// Ручки пиксельного облика (pixel.ron, F1/F2…) действуют и на дно.
/// Ночь меняет материал ступенями по 0,1 (материал, меняющийся каждый кадр, дорог: Bevy
/// пересчитывает рамки всех мешей с ним).
pub fn sync(
    s: Res<PixelSettings>,
    h: Res<UwMats>,
    cycle: Res<crate::sky::DayCycle>,
    flora: Res<super::config::Flora>,
    mut night: Local<Option<f32>>,
    mut mats: ResMut<Assets<UwMaterial>>,
) {
    let k = (crate::map::night_k(cycle.time) * 10.0).round() / 10.0;
    if !s.is_changed() && !flora.is_changed() && *night == Some(k) {
        return;
    }
    *night = Some(k);
    for (mode, h) in h.0.iter().enumerate() {
        if let Some(mut m) = mats.get_mut(h) {
            m.extension.u = uniform(&s, mode, k);
        }
    }
}

// ---------- сборщик ----------

/// Чем помечены вершины: свечение (a цвета) и пара для шейдера (uv_b).
#[derive(Default)]
pub struct Geo {
    pub(super) p: Vec<[f32; 3]>,
    pub(super) n: Vec<[f32; 3]>,
    pub(super) uv: Vec<[f32; 2]>,
    pub(super) data: Vec<[f32; 2]>,
    pub(super) c: Vec<[f32; 4]>,
    pub(super) idx: Vec<u32>,
    pub glow: f32,
    pub tag: [f32; 2],
}

impl Geo {
    pub fn is_empty(&self) -> bool {
        self.p.is_empty()
    }

    pub fn len(&self) -> usize {
        self.p.len()
    }

    /// Вершина и её номер в списке треугольников (по три подряд — треугольник, как раньше).
    pub fn vertex(&mut self, p: Vec3, n: Vec3, uv: [f32; 2], data: [f32; 2], color: [f32; 4]) {
        let k = self.raw(p, n, uv, data, color);
        self.idx.push(k);
    }

    /// Вершина без треугольника (общие вершины гладких форм, см. shape.rs).
    pub fn raw(&mut self, p: Vec3, n: Vec3, uv: [f32; 2], data: [f32; 2], color: [f32; 4]) -> u32 {
        self.p.push(p.to_array());
        self.n.push(n.to_array());
        self.uv.push(uv);
        self.data.push(data);
        self.c.push(color);
        (self.p.len() - 1) as u32
    }

    pub fn index(&mut self, t: [u32; 3]) {
        self.idx.extend(t);
    }

    /// Плоский треугольник, нормаль — от точки `inside`.
    pub fn tri(&mut self, t: [Vec3; 3], inside: Vec3, color: [f32; 3]) {
        let mut n = (t[1] - t[0]).cross(t[2] - t[0]).normalize_or(Vec3::Y);
        if n.dot((t[0] + t[1] + t[2]) / 3.0 - inside) < 0.0 {
            n = -n;
        }
        let c = linear(color);
        let (glow, tag) = (self.glow, self.tag);
        for p in t {
            self.vertex(p, n, [0.0; 2], tag, [c[0], c[1], c[2], glow]);
        }
    }

    pub fn quad(&mut self, q: [Vec3; 4], inside: Vec3, color: [f32; 3]) {
        self.tri([q[0], q[1], q[2]], inside, color);
        self.tri([q[0], q[2], q[3]], inside, color);
    }

    /// Сужающаяся труба с крышкой.
    #[allow(clippy::too_many_arguments)]
    pub fn tube(&mut self, a: Vec3, b: Vec3, ra: f32, rb: f32, sides: usize, color: [f32; 3], cap: [f32; 3]) {
        let dir = (b - a).normalize_or(Vec3::Y);
        let (u, w) = dir.any_orthonormal_pair();
        let ring = |c: Vec3, r: f32, k: usize| {
            let t = k as f32 / sides as f32 * TAU;
            c + (u * t.cos() + w * t.sin()) * r
        };
        let mid = (a + b) / 2.0;
        for k in 0..sides {
            self.quad([ring(a, ra, k), ring(a, ra, k + 1), ring(b, rb, k + 1), ring(b, rb, k)], mid, color);
            self.tri([ring(b, rb, k), ring(b, rb, k + 1), b], mid, cap);
        }
    }

    /// Гранёный эллипсоид; `bottom` — нижняя часть срезана.
    pub fn ball(&mut self, at: Vec3, r: Vec3, rings: usize, sides: usize, bottom: f32, color: impl Fn(Vec3) -> [f32; 3]) {
        let pt = |i: usize, k: usize| {
            let v = -PI / 2.0 + PI * i as f32 / rings as f32;
            let h = k as f32 / sides as f32 * TAU;
            let q = Vec3::new(v.cos() * h.cos(), v.sin(), v.cos() * h.sin());
            at + (q * r).max(Vec3::new(f32::MIN, bottom * r.y, f32::MIN))
        };
        for i in 0..rings {
            for k in 0..sides {
                let q = [pt(i, k), pt(i, k + 1), pt(i + 1, k + 1), pt(i + 1, k)];
                let m = (q[0] + q[1] + q[2] + q[3]) / 4.0;
                self.quad(q, at, color((m - at) / r));
            }
        }
    }

    /// Коробка с поворотом.
    pub fn cuboid(&mut self, at: Vec3, half: Vec3, rot: Quat, color: [f32; 3]) {
        for axis in 0..3 {
            for s in [-1.0f32, 1.0] {
                let mut n = Vec3::ZERO;
                n[axis] = s;
                let (mut u, mut w) = (Vec3::ZERO, Vec3::ZERO);
                u[(axis + 1) % 3] = 1.0;
                w[(axis + 2) % 3] = 1.0;
                let q = [n - u - w, n + u - w, n + u + w, n - u + w].map(|v| at + rot * (v * half));
                let k = if axis == 1 { if s > 0.0 { 1.1 } else { 0.7 } } else { 0.95 };
                self.quad(q, at, color.map(|c| (c * k).min(1.0)));
            }
        }
    }

    /// Меш и его рамка (с запасом на качание).
    pub fn build(self, pad: f32) -> (Mesh, Aabb) {
        let (mut lo, mut hi) = (Vec3::MAX, Vec3::MIN);
        for p in &self.p {
            lo = lo.min(Vec3::from_array(*p));
            hi = hi.max(Vec3::from_array(*p));
        }
        let mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.p)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.n)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uv)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, self.data)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.c)
            .with_inserted_indices(Indices::U32(self.idx));
        (mesh, Aabb::from_min_max(lo - pad, hi + pad))
    }
}

// ---------- мелочь на дне ----------

const STARS: [[f32; 3]; 5] = [[0.93, 0.42, 0.22], [0.86, 0.24, 0.30], [0.96, 0.72, 0.30], [0.62, 0.36, 0.78], [0.30, 0.50, 0.86]];
const SHELLS: [[f32; 3]; 4] = [[0.95, 0.86, 0.74], [0.94, 0.70, 0.66], [0.82, 0.76, 0.92], [0.80, 0.62, 0.42]];
const STONES: [[f32; 3]; 4] = [[0.52, 0.54, 0.60], [0.66, 0.62, 0.56], [0.40, 0.42, 0.48], [0.60, 0.50, 0.44]];

fn dark(c: [f32; 3], k: f32) -> [f32; 3] {
    c.map(|v| (v * k).min(1.0))
}

/// Поворот предмета: стоит на дне по нормали и повёрнут вокруг неё.
pub fn place(i: &Inst) -> Quat {
    Quat::from_rotation_arc(Vec3::Y, i.normal) * Quat::from_rotation_y(i.yaw)
}

fn starfish(g: &mut Geo, i: &Inst, at: Vec3) {
    let c = STARS[i.variant as usize % STARS.len()];
    let (q, r, inner, h) = (place(i), 0.17 * i.size, 0.065 * i.size, 0.05 * i.size);
    let pt = |k: usize| {
        let a = k as f32 / 10.0 * TAU;
        let rr = if k.is_multiple_of(2) { r } else { inner };
        at + q * Vec3::new(a.cos() * rr, 0.012, a.sin() * rr)
    };
    let top = at + q * Vec3::Y * h;
    for k in 0..10 {
        g.tri([pt(k), pt(k + 1), top], at - q * Vec3::Y * 0.1, if k % 2 == 0 { c } else { dark(c, 0.82) });
    }
}

fn shell(g: &mut Geo, i: &Inst, at: Vec3) {
    let c = SHELLS[i.variant as usize / 4 % SHELLS.len()];
    let (q, s) = (place(i), i.size);
    match i.variant % 3 {
        // Веер гребешка.
        0 => {
            let hinge = at + q * Vec3::new(0.0, 0.015, 0.0);
            let pt = |k: usize| {
                let a = 0.25 + (PI - 0.5) * k as f32 / 6.0;
                at + q * Vec3::new(a.cos() * 0.11 * s, 0.02 * s + 0.02 * (k % 2) as f32 * s, a.sin() * 0.12 * s)
            };
            let mid = |k: usize| hinge.lerp((pt(k) + pt(k + 1)) / 2.0, 0.5) + q * Vec3::Y * 0.035 * s;
            for k in 0..6 {
                let col = if k % 2 == 0 { c } else { dark(c, 0.8) };
                let below = at - q * Vec3::Y * 0.2;
                g.tri([hinge, pt(k), mid(k)], below, col);
                g.tri([hinge, mid(k), pt(k + 1)], below, col);
                g.tri([mid(k), pt(k), pt(k + 1)], below, dark(col, 0.92));
            }
        }
        // Витой рожок.
        1 => {
            let mut a = at + q * Vec3::new(-0.1 * s, 0.045 * s, 0.0);
            let mut r = 0.05 * s;
            for k in 0..4 {
                let b = a + q * Vec3::new(0.055 * s, -0.006 * s, 0.0);
                g.tube(a, b, r, r * 0.72, 5, if k % 2 == 0 { c } else { dark(c, 0.8) }, dark(c, 0.7));
                a = b;
                r *= 0.68;
            }
        }
        // Круглая ракушка.
        _ => g.ball(at, Vec3::new(0.08, 0.06, 0.07) * s, 4, 6, 0.0, |d| if (d.x * 9.0).sin() > 0.0 { c } else { dark(c, 0.8) }),
    }
}

/// Размер камешка (полуоси).
pub fn pebble_size(i: &Inst) -> Vec3 {
    let mut r = Rng::new(i.variant as u64 * 7919 + 3);
    r.next();
    Vec3::new(r.range(0.06, 0.12), r.range(0.04, 0.08), r.range(0.06, 0.11)) * i.size
}

fn pebble(g: &mut Geo, i: &Inst, at: Vec3) {
    let c = STONES[i.variant as usize % STONES.len()];
    let half = pebble_size(i);
    let from = g.len();
    g.ball(Vec3::ZERO, half, 4, 5, -0.5, |d| dark(c, 0.85 + 0.2 * d.y.max(0.0)));
    let q = place(i);
    g.transform(from, q, at + q * Vec3::Y * half.y * 0.3);
}

impl Geo {
    /// Пара uv_b всем вершинам по их месту.
    pub fn weigh(&mut self, f: impl Fn(Vec3) -> [f32; 2]) {
        for (d, p) in self.data.iter_mut().zip(&self.p) {
            *d = f(Vec3::from_array(*p));
        }
    }

    pub(super) fn transform(&mut self, from: usize, q: Quat, at: Vec3) {
        for k in from..self.p.len() {
            self.p[k] = (at + q * Vec3::from_array(self.p[k])).to_array();
            self.n[k] = (q * Vec3::from_array(self.n[k])).to_array();
        }
    }
}

/// Меши чанка: декор и ламинария, координаты от `origin`. `keep` — что ещё не собрано.
pub fn chunk_meshes(list: &[Inst], origin: Vec3, keep: impl Fn(&Inst) -> bool) -> (Geo, Geo) {
    let (mut decor, mut kelp) = (Geo::default(), Geo::default());
    for i in list.iter().filter(|i| keep(i)) {
        let at = i.pos - origin;
        decor.glow = 0.0;
        decor.tag = [0.0; 2];
        kelp.glow = 0.0;
        kelp.tag = [0.0; 2];
        match i.kind {
            Kind::Starfish => starfish(&mut decor, i, at),
            Kind::Shell => shell(&mut decor, i, at),
            Kind::Pebble => pebble(&mut decor, i, at),
            Kind::Coral => super::coral::build(&mut decor, i, at),
            Kind::Vent => super::vents::crack(&mut decor, i, at),
            Kind::Kelp => super::kelp::tuft(&mut kelp, i, at),
            Kind::Grass => super::flora::grass(&mut kelp, i, at),
            Kind::Anemone => super::flora::anemone(&mut kelp, i, at),
            Kind::Fan => super::flora::fan(&mut kelp, i, at),
            Kind::Bulb => super::flora::bulb(&mut kelp, i, at),
            Kind::Jelly => super::flora::jelly(&mut kelp, i, at),
            Kind::Sponge => super::flora::sponge(&mut decor, i, at),
            Kind::Plate => super::flora::plate(&mut decor, i, at),
            Kind::Weed => super::flora::weed(&mut kelp, i, at),
            Kind::Tower => super::flora::tower(&mut kelp, i, at),
            Kind::CoralBranch | Kind::CoralBrain | Kind::CoralPlate | Kind::CoralFan | Kind::CoralTube | Kind::CoralSoft => super::coral::species(&mut decor, i, at),
            Kind::Rock => super::rock::build(&mut decor, i, at),
            Kind::Lily => {}
            // Устрицы — отдельные сущности рядом с игроком.
            Kind::Oyster => {}
        }
    }
    (decor, kelp)
}
