//! Меши Кевина: сегменты тела, голова, лепестки челюстей, пасть. Всё строится кодом, плоские грани,
//! пиксельная поверхность `KevinMat` (шейдер kevin_pixel.wesl): узор в координатах тела, свет полосами.
//!
//! Оси меша: вперёд (к голове) — −Z, верх (спина) — +Y. Сегмент i стоит на пути в `i * SEG_SPACING`
//! за головой. Он тянется на `SEG_FRONT` шага вперёд (воротник с костяной кромкой) и на `SEG_BACK`
//! назад, сужаясь, — хвост сегмента уходит под воротник следующего, поэтому на изгибах нет щелей.
//! Цвет вершины: r — тон палитры / 3, g — крапинки. Тона тела: 0 щели, 1 охра, 2 корка и брюхо, 3 кость.
//! Тона пасти: 0 чёрная глубина, 1 тёмный пурпур, 2 красно-пурпурный, 3 кость (зубы).

use super::tuning as k;
use crate::pixel::PixelSettings;
use crate::pixel_material::{Axis, MaterialDef, Pattern, PixelMaterials};
use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, TAU};

/// Та же раскладка, что у `PixelSurface`, но свой шейдер (узор едет с телом).
#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub struct KevinSurface {
    #[uniform(100)]
    pub u: crate::pixel_material::SurfaceUniform,
}

impl MaterialExtension for KevinSurface {
    fn fragment_shader() -> ShaderRef {
        "shaders/kevin_pixel.wesl".into()
    }
}

pub type KevinMat = ExtendedMaterial<StandardMaterial, KevinSurface>;

pub const BODY_TONES: [&str; 4] = ["#8a6a3e", "#c9a46a", "#d8bd88", "#e8ddc0"];
pub const THROAT_TONES: [&str; 4] = ["#030102", "#240a1c", "#5a1834", "#e8ddc0"];

fn material(pm: &mut PixelMaterials, settings: &PixelSettings, mats: &mut Assets<KevinMat>, name: &str, tones: [&str; 4]) -> Handle<KevinMat> {
    if !pm.has(name) {
        pm.define(
            name,
            MaterialDef {
                pattern: Pattern::Flat,
                tones: tones.iter().map(|t| t.to_string()).collect(),
                freq: 1.0,
                density: Some(k::BODY_TEXELS),
                edge: None,
                edge_threshold: 0.3,
                fog_color: Some("#a8dcf0".into()),
                fog: true,
                light: 1.0,
                variant: 0,
            },
        );
    }
    let mut u = pm.uniform(settings, name, Axis::Y);
    // Кевин огромный и виден издалека: туман как у рельефа и неба (sky), а не ближний пиксельный.
    u.c.x = crate::sky::FOG_START;
    u.c.y = crate::sky::FOG_END;
    let h = crate::sky::HORIZON_COLOR.to_linear();
    u.fog_color = Vec4::new(h.red, h.green, h.blue, 1.0);
    mats.add(KevinMat {
        base: StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 1.0, metallic: 0.0, reflectance: 0.0, ..default() },
        extension: KevinSurface { u },
    })
}

/// Материалы тела и пасти.
pub fn materials(pm: &mut PixelMaterials, settings: &PixelSettings, mats: &mut Assets<KevinMat>) -> (Handle<KevinMat>, Handle<KevinMat>) {
    (material(pm, settings, mats, "kevin_body", BODY_TONES), material(pm, settings, mats, "kevin_throat", THROAT_TONES))
}

/// Целочисленный хеш в 0..1 (разброс пластин, корка).
pub fn hash(a: u32, b: u32) -> f32 {
    let mut h = a.wrapping_mul(0x9e37_79b1) ^ b.wrapping_mul(0x85eb_ca6b) ^ 0x27d4_eb2f;
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    (h & 0xff_ffff) as f32 / 16_777_216.0
}

/// Плоские треугольники с цветом-тоном.
#[derive(Default)]
pub struct Buf {
    pub pos: Vec<[f32; 3]>,
    nor: Vec<[f32; 3]>,
    uv: Vec<[f32; 2]>,
    col: Vec<[f32; 4]>,
}

impl Buf {
    /// Треугольник против часовой стрелки, если смотреть снаружи.
    pub fn tri(&mut self, a: Vec3, b: Vec3, c: Vec3, uv: [Vec2; 3], tone: u32, speck: f32) {
        let n = (b - a).cross(c - a).normalize_or_zero();
        if n == Vec3::ZERO {
            return;
        }
        let col = [tone as f32 / 3.0, speck, 0.0, 1.0];
        for (p, t) in [a, b, c].into_iter().zip(uv) {
            self.pos.push(p.to_array());
            self.nor.push(n.to_array());
            self.uv.push(t.to_array());
            self.col.push(col);
        }
    }

    /// Четырёхугольник a-b-c-d по кругу.
    pub fn quad(&mut self, q: [Vec3; 4], uv: [Vec2; 4], tone: u32, speck: f32) {
        self.tri(q[0], q[1], q[2], [uv[0], uv[1], uv[2]], tone, speck);
        self.tri(q[0], q[2], q[3], [uv[0], uv[2], uv[3]], tone, speck);
    }

    /// Шип-пирамида: основание вокруг `at` в плоскости, перпендикулярной `dir`, вершина `at + dir`.
    pub fn spike(&mut self, at: Vec3, dir: Vec3, base: f32, side: Vec3, tone: u32) {
        let up = dir.normalize();
        let s = (side - up * side.dot(up)).normalize_or(up.any_orthonormal_vector()) * base;
        let t = up.cross(s);
        let tip = at + dir;
        let pts = [at + s, at + t, at - s, at - t];
        for i in 0..4 {
            let (a, b) = (pts[i], pts[(i + 1) % 4]);
            self.tri(a, b, tip, [Vec2::ZERO, Vec2::X * base, Vec2::Y * dir.length()], tone, 0.15);
        }
    }

    pub fn mesh(self) -> Mesh {
        let n = self.pos.len() as u32;
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.pos)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.nor)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uv)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.col)
            .with_inserted_indices(Indices::U32((0..n).collect()))
    }
}

/// Радиус тела у сегмента `i` (воротник головы, утолщение на трети, кончик хвоста).
pub fn radius(i: usize) -> f32 {
    let t = i as f32 / (k::SEGMENTS - 1) as f32;
    if t <= k::BULGE_AT {
        let u = t / k::BULGE_AT;
        k::RADIUS_HEAD + (k::RADIUS_BULGE - k::RADIUS_HEAD) * (u * (2.0 - u))
    } else {
        let u = (t - k::BULGE_AT) / (1.0 - k::BULGE_AT);
        k::RADIUS_BULGE + (k::RADIUS_TAIL - k::RADIUS_BULGE) * u.powf(1.3)
    }
}

/// Кольцо профиля: где по оси (доли шага), во сколько раз шире радиуса, тон.
struct Ring {
    z: f32,
    r: f32,
    tone: u32,
}

fn ring_point(angle: f32, r: f32, z: f32) -> Vec3 {
    // angle 0 — спина (+Y), по часовой, если смотреть с головы.
    Vec3::new(angle.sin() * r, angle.cos() * r, z)
}

/// Меш сегмента `i`. `variant` сдвигает пластины по кругу.
pub fn segment(i: usize) -> Mesh {
    let r = radius(i);
    let l = k::SEG_SPACING;
    let sides = k::SEG_SIDES;
    let variant = i % k::SEG_VARIANTS;
    let head = i == 0;
    let tail = i == k::SEGMENTS - 1;
    let collar = if head { 1.14 } else { 1.06 };
    let mut rings = vec![
        Ring { z: -k::SEG_FRONT * l, r: collar * 0.97, tone: 3 },
        Ring { z: -k::SEG_FRONT * l * 0.72, r: collar, tone: 3 },
        Ring { z: -k::SEG_FRONT * l * 0.35, r: 1.02, tone: 1 },
        Ring { z: l * 0.30, r: 0.97, tone: 1 },
        Ring { z: l * 0.55, r: 0.90, tone: 0 },
        Ring { z: k::SEG_BACK * l, r: 0.85, tone: 0 },
    ];
    if tail {
        // Тупой ребристый кончик.
        rings.pop();
        rings.extend([
            Ring { z: l * 0.75, r: 0.82, tone: 3 },
            Ring { z: l * 1.0, r: 0.70, tone: 1 },
            Ring { z: l * 1.2, r: 0.62, tone: 3 },
            Ring { z: l * 1.4, r: 0.46, tone: 1 },
            Ring { z: l * 1.55, r: 0.40, tone: 3 },
            Ring { z: l * 1.7, r: 0.22, tone: 1 },
        ]);
    }
    let shift = variant as f32 / k::SEG_VARIANTS as f32 * TAU / sides as f32;
    let seed = i as u32 * 131;
    // Точки колец: у пластин чуть разный радиус, чтобы не выглядело штампованным.
    let pt = |ri: usize, s: usize| -> Vec3 {
        let ring = &rings[ri];
        let a = shift + s as f32 / sides as f32 * TAU;
        let jitter = 1.0 + (hash(seed + ri as u32, s as u32 % sides as u32) - 0.5) * 0.06;
        ring_point(a, r * ring.r * jitter, ring.z)
    };
    let mut b = Buf::default();
    let circ = TAU * r / sides as f32;
    for ri in 0..rings.len() - 1 {
        for s in 0..sides {
            let q = [pt(ri, s), pt(ri, s + 1), pt(ri + 1, s + 1), pt(ri + 1, s)];
            let tone_base = rings[ri].tone.min(rings[ri + 1].tone.max(rings[ri].tone));
            let mid = (q[0] + q[2]) * 0.5;
            let up = mid.y / (r * 1.1);
            let mut tone = if rings[ri].tone == 3 && rings[ri + 1].tone == 3 { 3 } else { tone_base };
            let mut speck = 0.25;
            if tone == 1 {
                if up < -0.4 {
                    // Светлое брюхо.
                    tone = 2;
                    speck = 0.1;
                } else if up > 0.2 && hash(seed + 7, (ri * sides + s) as u32) < 0.22 {
                    // Пятна песчаной корки.
                    tone = 2;
                    speck = 0.9;
                }
            }
            let (z0, z1) = (rings[ri].z, rings[ri + 1].z);
            let u0 = s as f32 * circ;
            let uv = [Vec2::new(u0, z0), Vec2::new(u0 + circ, z0), Vec2::new(u0 + circ, z1), Vec2::new(u0, z1)];
            // Обход против часовой снаружи: s растёт по часовой с головы, z — к хвосту.
            b.quad([q[0], q[3], q[2], q[1]], [uv[0], uv[3], uv[2], uv[1]], tone, speck);
        }
    }
    // Спереди кольцо внутрь (в щели между воротником и предыдущим сегментом не видно пустоты).
    let inner = if head { 0.72 } else { 0.8 };
    for s in 0..sides {
        let a0 = pt(0, s);
        let a1 = pt(0, s + 1);
        let c0 = Vec3::new(a0.x * inner, a0.y * inner, a0.z + 0.02);
        let c1 = Vec3::new(a1.x * inner, a1.y * inner, a1.z + 0.02);
        b.quad([a0, a1, c1, c0], [Vec2::ZERO, Vec2::X, Vec2::ONE, Vec2::Y], if head { 1 } else { 0 }, 0.2);
    }
    if tail {
        let last = rings.len() - 1;
        let tip = Vec3::new(0.0, 0.0, rings[last].z + l * 0.12);
        for s in 0..sides {
            b.tri(pt(last, s + 1), pt(last, s), tip, [Vec2::ZERO, Vec2::X, Vec2::Y], 0, 0.3);
        }
    }
    // Голова: венец из костяных рогов вокруг воротника, смотрят вперёд и наружу (между лепестками).
    if head {
        for n in 0..8 {
            let a = n as f32 / 8.0 * TAU + TAU / 16.0 * (n % 2) as f32;
            let at = ring_point(a, r * collar * 0.98, -k::SEG_FRONT * l * 0.7);
            let radial = Vec3::new(a.sin(), a.cos(), 0.0);
            let size = r * if n % 2 == 0 { 0.55 } else { 0.38 };
            b.spike(at, (radial * 0.75 - Vec3::Z).normalize() * size, r * 0.13, Vec3::Z, 3);
        }
    }
    // Ряд коротких костяных шипов по хребту (на голове нет).
    if !head {
        let h = r * (0.34 + hash(seed, 99) * 0.08);
        let at = Vec3::new(0.0, r * 1.0, -l * 0.05);
        b.spike(at, Vec3::new(0.0, h, h * 0.45), r * 0.16, Vec3::X, 3);
    }
    b.mesh()
}

/// Угол петли лепестка `n` (0..4) вокруг оси, от спины. Лепестки по диагоналям.
pub fn petal_angle(n: usize) -> f32 {
    FRAC_PI_4 + n as f32 * FRAC_PI_2
}

/// Где петля лепестка `n` в осях головы.
pub fn petal_hinge(n: usize) -> Vec3 {
    ring_point(petal_angle(n), k::RADIUS_HEAD * 1.06, -k::SEG_FRONT * k::SEG_SPACING)
}

/// Ось петли (касательная к воротнику): поворот вокруг неё на −угол раскрывает лепесток наружу.
pub fn petal_axis(n: usize) -> Vec3 {
    let a = petal_angle(n);
    Vec3::new(a.cos(), -a.sin(), 0.0)
}

/// Лепесток челюсти в осях петли: угловатая броневая клешня. У основания на четверть круга, к концу
/// сужается в острый загнутый внутрь коготь, поэтому даже сведённые лепестки не дают гладкого
/// купола: между ними клинья тьмы с зубами (пользователь: прежняя тупая голова выглядела неприлично).
/// По внутренним краям — загнутые костяные зубы.
pub fn petal(n: usize) -> Mesh {
    let hinge = petal_hinge(n);
    let center = petal_angle(n);
    let rim = k::RADIUS_HEAD * 1.06;
    let len = k::PETAL_LEN;
    let cols = 4;
    let rows = 4;
    let thick = 0.28;
    // Точка поверхности конуса: v 0 у воротника … 1 у кончика, u −1..1 поперёк лепестка.
    let surf = |u: f32, v: f32, inset: f32| -> Vec3 {
        // Ширина: у основания четверть круга, к концу коготь (1/4 ширины).
        let a = center + u * FRAC_PI_4 * 0.97 * (1.0 - 0.75 * v);
        // Профиль: прямой клин к оси, у самого конца коготь загибается внутрь.
        let hook = ((v - 0.75) / 0.25).max(0.0);
        let rr = rim * (1.0 - v * 0.62 - hook * hook * 0.18) - inset * (1.0 - 0.6 * v);
        let z = -k::SEG_FRONT * k::SEG_SPACING - len * v + hook * hook * 0.4;
        ring_point(a, rr.max(0.05), z) - hinge
    };
    let mut b = Buf::default();
    let grid = |c: usize, r: usize| (c as f32 / cols as f32 * 2.0 - 1.0, r as f32 / rows as f32);
    for r in 0..rows {
        for c in 0..cols {
            let (u0, v0) = grid(c, r);
            let (u1, v1) = grid(c + 1, r + 1);
            let uv = [Vec2::new(u0 * 2.0, v0 * len), Vec2::new(u1 * 2.0, v0 * len), Vec2::new(u1 * 2.0, v1 * len), Vec2::new(u0 * 2.0, v1 * len)];
            // Снаружи: охра, костяной гребень посередине и кромка у кончика.
            let ridge = c == cols / 2 - 1 || c == cols / 2;
            let tone = if r == rows - 1 || (ridge && r % 2 == 0) { 3 } else { 1 };
            let o = [surf(u0, v0, 0.0), surf(u1, v0, 0.0), surf(u1, v1, 0.0), surf(u0, v1, 0.0)];
            b.quad([o[0], o[3], o[2], o[1]], [uv[0], uv[3], uv[2], uv[1]], tone, 0.3);
            // Изнанка — тёмная.
            let i = [surf(u0, v0, thick), surf(u1, v0, thick), surf(u1, v1, thick), surf(u0, v1, thick)];
            b.quad(i, uv, 0, 0.2);
        }
    }
    // Боковые кромки и торец у кончика (толщина пластины).
    for r in 0..rows {
        let (v0, v1) = (r as f32 / rows as f32, (r + 1) as f32 / rows as f32);
        for u in [-1.0f32, 1.0] {
            let q = [surf(u, v0, 0.0), surf(u, v1, 0.0), surf(u, v1, thick), surf(u, v0, thick)];
            let q = if u > 0.0 { q } else { [q[0], q[3], q[2], q[1]] };
            b.quad(q, [Vec2::ZERO, Vec2::X, Vec2::ONE, Vec2::Y], 3, 0.1);
        }
    }
    for c in 0..cols {
        let (u0, _) = grid(c, 0);
        let (u1, _) = grid(c + 1, 0);
        let q = [surf(u0, 1.0, 0.0), surf(u1, 1.0, 0.0), surf(u1, 1.0, thick), surf(u0, 1.0, thick)];
        b.quad([q[0], q[3], q[2], q[1]], [Vec2::ZERO, Vec2::Y, Vec2::ONE, Vec2::X], 3, 0.1);
    }
    // Загнутые зубы вдоль внутренних (боковых) краёв: смотрят внутрь и к пасти.
    for u in [-0.93f32, 0.93] {
        for t in 0..4 {
            let v = 0.18 + t as f32 * 0.2;
            let at = surf(u, v, thick * 0.9);
            let inward = (surf(u, v, thick * 0.9 + 1.0) - at).normalize();
            let size = 0.55 - t as f32 * 0.08;
            let dir = (inward + Vec3::Z * 0.45).normalize() * size;
            b.spike(at, dir, 0.11, Vec3::Z, 3);
        }
    }
    b.mesh()
}

/// Пасть внутри воротника: глотка уходит назад и темнеет до чёрного, три кольца зубов внутрь.
/// В осях головы (как сегмент 0).
pub fn throat() -> Mesh {
    let r0 = k::RADIUS_HEAD * 0.74;
    let front = -k::SEG_FRONT * k::SEG_SPACING + 0.03;
    let sides = 12;
    let rings = [(front, 1.0, 2u32), (front + 0.9, 0.88, 2), (front + 1.8, 0.7, 1), (front + 2.8, 0.48, 1), (front + 3.6, 0.3, 0)];
    let mut b = Buf::default();
    let pt = |ri: usize, s: usize| {
        let (z, f, _) = rings[ri];
        ring_point(s as f32 / sides as f32 * TAU, r0 * f, z)
    };
    for ri in 0..rings.len() - 1 {
        for s in 0..sides {
            // Видна изнутри (нормали к оси).
            let q = [pt(ri, s), pt(ri, s + 1), pt(ri + 1, s + 1), pt(ri + 1, s)];
            b.quad(q, [Vec2::ZERO, Vec2::X, Vec2::ONE, Vec2::Y], rings[ri].2.min(rings[ri + 1].2), 0.25);
        }
    }
    // Чёрное дно.
    let last = rings.len() - 1;
    let end = Vec3::new(0.0, 0.0, rings[last].0 + 0.3);
    for s in 0..sides {
        b.tri(pt(last, s), pt(last, s + 1), end, [Vec2::ZERO, Vec2::X, Vec2::Y], 0, 0.0);
    }
    // Три кольца костяных зубов, острием к оси и чуть вглубь.
    for (ring, (zoff, count, size)) in [(0.25f32, 12usize, 0.7f32), (1.2, 10, 0.55), (2.2, 8, 0.42)].into_iter().enumerate() {
        let z = front + zoff;
        let f = 1.0 - zoff / 3.6 * 0.6;
        for t in 0..count {
            let a = (t as f32 + ring as f32 * 0.5) / count as f32 * TAU;
            let at = ring_point(a, r0 * f * 0.98, z);
            let dir = (-Vec3::new(at.x, at.y, 0.0).normalize() + Vec3::Z * 0.35).normalize() * size;
            b.spike(at, dir, size * 0.22, Vec3::Z, 3);
        }
    }
    b.mesh()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn body_tapers_with_bulge() {
        assert!((radius(0) - k::RADIUS_HEAD).abs() < 1e-4);
        assert!((radius(k::SEGMENTS - 1) - k::RADIUS_TAIL).abs() < 1e-4);
        let bulge = ((k::SEGMENTS - 1) as f32 * k::BULGE_AT).round() as usize;
        assert!(radius(bulge) > radius(0) && radius(bulge) > radius(bulge + 10));
        for i in bulge..k::SEGMENTS - 1 {
            assert!(radius(i + 1) <= radius(i));
        }
    }

    #[test]
    fn segment_tail_hides_under_next_collar() {
        // Конец сегмента i (на SEG_BACK шага) уже, чем начало воротника следующего, и заходит под него.
        for i in 0..k::SEGMENTS - 1 {
            assert!(radius(i) * 0.85 * 1.03 < radius(i + 1), "сегмент {i}");
        }
    }

    #[test]
    fn petal_opens_outward() {
        for n in 0..4 {
            let hinge = petal_hinge(n);
            let tip = Vec3::new(0.0, 0.0, hinge.z - k::PETAL_LEN) - hinge;
            let open = Quat::from_axis_angle(petal_axis(n), -0.6) * tip + hinge;
            assert!(open.xy().length() > (tip + hinge).xy().length() + 1.0, "лепесток {n}");
        }
    }

    #[test]
    fn meshes_have_no_bad_normals() {
        for m in [segment(0), segment(5), segment(k::SEGMENTS - 1), petal(1), throat()] {
            let n = m.attribute(Mesh::ATTRIBUTE_NORMAL).unwrap().as_float3().unwrap();
            assert!(!n.is_empty());
            assert!(n.iter().all(|v| (Vec3::from_array(*v).length() - 1.0).abs() < 1e-3));
        }
    }

    #[test]
    fn throat_faces_point_inward() {
        let m = throat();
        let p = m.attribute(Mesh::ATTRIBUTE_POSITION).unwrap().as_float3().unwrap();
        let n = m.attribute(Mesh::ATTRIBUTE_NORMAL).unwrap().as_float3().unwrap();
        // Первые грани — трубка глотки: нормали к оси.
        let inward = p.iter().zip(n).take(12 * 4 * 6).filter(|(p, n)| Vec3::from_array(**n).xy().dot(Vec3::from_array(**p).xy()) < 0.0).count();
        assert!(inward > 12 * 4 * 6 * 9 / 10, "{inward}");
    }

    #[test]
    fn segment_faces_point_outward() {
        // Нормали боковых граней смотрят от оси.
        let m = segment(10);
        let p = m.attribute(Mesh::ATTRIBUTE_POSITION).unwrap().as_float3().unwrap();
        let n = m.attribute(Mesh::ATTRIBUTE_NORMAL).unwrap().as_float3().unwrap();
        let mut out = 0;
        let mut side = 0;
        for (p, n) in p.iter().zip(n) {
            let (p, n) = (Vec3::from_array(*p), Vec3::from_array(*n));
            if n.z.abs() < 0.5 && p.xy().length() > radius(10) * 0.8 {
                side += 1;
                out += (n.xy().dot(p.xy()) > 0.0) as u32;
            }
        }
        assert!(side > 100 && out as f32 > side as f32 * 0.97, "{out}/{side}");
    }
}
