//! Модели природы, собранные кодом: пальмы, кусты, камни, трава.
//! Гранёные поверхности (плоская заливка треугольника), листья и трава — пиксельные текстуры с прозрачностью.
//! Во второй UV вершин растительности пишется, как она качается и приминается (см. foliage.wesl).

use crate::sky::linear;
use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::mesh::{PrimitiveTopology, VertexAttributeValues};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use std::f32::consts::{PI, TAU};

/// Простой генератор случайных чисел: одинаковый мир при каждом запуске.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(
            seed.wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407)
                | 1,
        )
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

/// Сборщик меша из отдельных треугольников.
#[derive(Default)]
pub struct Builder {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    colors: Vec<[f32; 4]>,
}

impl Builder {
    /// Треугольник одного цвета с плоской нормалью: гранёный вид.
    pub fn flat(&mut self, a: Vec3, b: Vec3, c: Vec3, color: [f32; 3]) {
        self.flat_uv(a, b, c, color, [[0.0, 0.0]; 3]);
    }

    pub fn flat_uv(&mut self, a: Vec3, b: Vec3, c: Vec3, color: [f32; 3], uv: [[f32; 2]; 3]) {
        let n = (b - a).cross(c - a).normalize_or(Vec3::Y);
        let col = linear(color);
        for (p, t) in [a, b, c].into_iter().zip(uv) {
            self.positions.push(p.to_array());
            self.normals.push(n.to_array());
            self.uvs.push(t);
            self.colors.push(col);
        }
    }

    /// Вершина с текстурой (листья, трава).
    pub fn vertex(&mut self, p: Vec3, n: Vec3, uv: [f32; 2], color: [f32; 3]) {
        self.positions.push(p.to_array());
        self.normals.push(n.to_array());
        self.uvs.push(uv);
        self.colors.push(linear(color));
    }

    pub fn is_empty(&self) -> bool {
        self.positions.is_empty()
    }

    pub fn build(self) -> Mesh {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uvs)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colors)
    }

    /// Меш растительности: `f(позиция, uv)` даёт (качание на ветру в метрах, сила приминания).
    /// Развёртка по плоскости грани: рисунок одного размера в метрах на любых комьях (`scale` — повторов на метр).
    pub fn planar_uv(&mut self, scale: f32) {
        for ((p, n), uv) in self.positions.iter().zip(&self.normals).zip(&mut self.uvs) {
            let a = n.map(f32::abs);
            let (u, v) = if a[1] >= a[0] && a[1] >= a[2] {
                (p[0], p[2])
            } else if a[0] >= a[2] {
                (p[2], p[1])
            } else {
                (p[0], p[1])
            };
            *uv = [u * scale, v * scale];
        }
    }

    pub fn build_sway(self, f: impl Fn(Vec3, [f32; 2]) -> [f32; 2]) -> Mesh {
        let sway: Vec<[f32; 2]> = self
            .positions
            .iter()
            .zip(&self.uvs)
            .map(|(p, uv)| f(Vec3::from_array(*p), *uv))
            .collect();
        with_final_aabb(self.build().with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, sway))
    }
}

/// Записывает в меш готовую рамку. Иначе Bevy пересчитывает её по всем вершинам каждый раз,
/// когда меняется материал меша (у травы и воды это каждый кадр, под водой съедало ~7 мс).
/// Только для мешей, которые потом не правят по месту, а собирают заново.
pub fn with_final_aabb(mut mesh: Mesh) -> Mesh {
    if let Some(VertexAttributeValues::Float32x3(p)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        && !p.is_empty()
    {
        let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
        for v in p {
            let v = Vec3::from_array(*v);
            lo = lo.min(v);
            hi = hi.max(v);
        }
        mesh.final_aabb = Some(bevy::shape::Aabb3d::new((lo + hi) / 2.0, (hi - lo) / 2.0));
    }
    mesh
}

/// Икосфера: вершины и треугольники, чтобы мять её в камни и кусты.
pub(super) fn ico(subdivisions: u32) -> (Vec<Vec3>, Vec<[usize; 3]>) {
    let m = Sphere::new(1.0).mesh().ico(subdivisions).expect("икосфера");
    let Some(VertexAttributeValues::Float32x3(pos)) = m.attribute(Mesh::ATTRIBUTE_POSITION) else {
        panic!("у икосферы нет позиций");
    };
    let verts = pos.iter().map(|p| Vec3::from_array(*p)).collect();
    let idx: Vec<usize> = m.indices().map(|i| i.iter().collect()).unwrap_or_default();
    let tris = idx.as_chunks::<3>().0.to_vec();
    (verts, tris)
}

/// Гранёный комок: смятая икосфера, цвет каждой грани по её наклону к свету.
/// `uv` — UV углов каждого треугольника (для рёбер камней).
#[allow(clippy::too_many_arguments)]
pub(super) fn blob(
    b: &mut Builder,
    rng: &mut Rng,
    subdivisions: u32,
    center: Vec3,
    scale: Vec3,
    roughness: f32,
    flatten_below: Option<f32>,
    uv: [[f32; 2]; 3],
    palette: impl Fn(f32, f32) -> [f32; 3],
) {
    let (verts, tris) = ico(subdivisions);
    let moved: Vec<Vec3> = verts
        .iter()
        .map(|v| {
            let mut p = center + *v * scale * (1.0 + rng.range(-roughness, roughness));
            if let Some(floor) = flatten_below
                && p.y < floor
            {
                p.y = floor + (p.y - floor) * 0.2;
            }
            p
        })
        .collect();
    let light = Vec3::new(0.35, 1.0, 0.25).normalize();
    for t in tris {
        let (a, bb, c) = (moved[t[0]], moved[t[1]], moved[t[2]]);
        let n = (bb - a).cross(c - a).normalize_or(Vec3::Y);
        b.flat_uv(a, bb, c, palette(n.dot(light), n.y), uv);
    }
}

/// Сужающаяся труба из колец (стволы). `path(t)` — центр на высоте t (0..1).
fn tube(
    b: &mut Builder,
    path: impl Fn(f32) -> Vec3,
    r0: f32,
    r1: f32,
    rings: usize,
    sides: usize,
    color: impl Fn(usize, usize) -> [f32; 3],
) {
    for i in 0..rings {
        let (t0, t1) = (i as f32 / rings as f32, (i + 1) as f32 / rings as f32);
        let (c0, c1) = (path(t0), path(t1));
        let (ra, rb) = (r0 + (r1 - r0) * t0, r0 + (r1 - r0) * t1);
        for s in 0..sides {
            let col = color(i, s);
            let (a0, a1) = (
                s as f32 / sides as f32 * TAU,
                (s + 1) as f32 / sides as f32 * TAU,
            );
            let ring = |c: Vec3, r: f32, a: f32| c + Vec3::new(a.cos() * r, 0.0, a.sin() * r);
            let (p00, p01) = (ring(c0, ra, a0), ring(c0, ra, a1));
            // Верх кольца чуть шире: ступенька, как на настоящем стволе пальмы.
            let (p10, p11) = (ring(c1, rb * (1.0 + PALM_STEP), a0), ring(c1, rb * (1.0 + PALM_STEP), a1));
            // Кора: по кругу текстура повторяется BARK_REPEAT раз, по высоте — одна на кольцо
            // (верхняя половина картинки; нижняя белая — для кокосов и полочек).
            let (u0, u1) = (
                s as f32 / sides as f32 * BARK_REPEAT,
                (s + 1) as f32 / sides as f32 * BARK_REPEAT,
            );
            b.flat_uv(p00, p10, p11, col, [[u0, 0.5], [u0, 0.0], [u1, 0.0]]);
            b.flat_uv(p00, p11, p01, col, [[u0, 0.5], [u1, 0.0], [u1, 0.5]]);
            // Полочка ступеньки сверху кольца, чтобы между кольцами не было щели.
            if i + 1 < rings {
                let (q0, q1) = (ring(c1, rb, a0), ring(c1, rb, a1));
                let dark = [col[0] * 0.62, col[1] * 0.58, col[2] * 0.55];
                let w = [WHITE_UV; 3];
                b.flat_uv(p10, q0, q1, dark, w);
                b.flat_uv(p10, q1, p11, dark, w);
                b.flat_uv(p10, q1, q0, dark, w);
                b.flat_uv(p10, p11, q1, dark, w);
            }
        }
    }
}

// ---------- Пальма ----------

pub struct Palm {
    pub trunk: Mesh,
    pub leaves: Mesh,
    /// Насколько верхушка ствола отклонена вбок и высота ствола (для ударов топором).
    pub lean: Vec3,
    pub height: f32,
}

/// Насколько качается верхушка пальмы на ветру, м.
pub const PALM_TOP_SWAY: f32 = 0.45;
/// Радиус ствола внизу и у верхушки, м (при масштабе 1).
pub const PALM_R0: f32 = 0.34;
pub const PALM_R1: f32 = 0.14;

/// Насколько верх сегмента ствола шире низа.
pub const PALM_STEP: f32 = 0.14;

/// Сколько сегментов у ствола высотой `height` (без масштаба).
pub fn palm_rings(height: f32) -> f32 {
    (height / 0.85).round().max(6.0)
}

pub fn palm(rng: &mut Rng) -> Palm {
    let height = rng.range(5.5, 9.0);
    let lean = rng.range(0.6, 2.6);
    let lean_dir = Vec2::from_angle(rng.range(0.0, TAU));
    let path = move |t: f32| {
        let side = lean_dir * lean * t * t;
        Vec3::new(side.x, t * height, side.y)
    };
    let mut trunk = Builder::default();
    // Ствол как у настоящей пальмы: крупные сегменты-ступеньки, внизу светлее и желтее,
    // к верхушке тоньше и коричневее. Рисунок коры — в текстуре `palm_bark_texture`.
    let rings = palm_rings(height) as usize;
    tube(&mut trunk, path, PALM_R0, PALM_R1, rings, 8, |i, _| {
        let t = i as f32 / rings as f32;
        // Светлый бежевый ствол как у референса (картинка 3), к верхушке чуть темнее.
        let bottom = [0.97, 0.76, 0.48];
        let top = [0.88, 0.64, 0.40];
        let k = t.powf(0.8);
        let light = 1.0;
        [
            (bottom[0] + (top[0] - bottom[0]) * k) * light,
            (bottom[1] + (top[1] - bottom[1]) * k) * light,
            (bottom[2] + (top[2] - bottom[2]) * k) * light,
        ]
    });
    let top = path(1.0);
    // Кокосы гроздью под листьями.
    let nuts = rng.range(2.0, 5.0) as usize;
    for k in 0..nuts {
        let a = k as f32 / nuts as f32 * TAU + rng.range(0.0, 0.6);
        let at = top + Vec3::new(a.cos() * 0.22, -0.25 - rng.range(0.0, 0.15), a.sin() * 0.22);
        let green = rng.next() > 0.5;
        blob(
            &mut trunk,
            rng,
            1,
            at,
            Vec3::splat(0.17),
            0.08,
            None,
            [WHITE_UV; 3],
            move |l, _| match (green, l > 0.2) {
                (true, true) => [0.48, 0.58, 0.20],
                (true, false) => [0.34, 0.42, 0.14],
                (false, true) => [0.50, 0.34, 0.16],
                (false, false) => [0.36, 0.24, 0.11],
            },
        );
    }
    blob(
        &mut trunk,
        rng,
        1,
        top,
        Vec3::splat(0.3),
        0.15,
        None,
        [WHITE_UV; 3],
        |_, _| [0.45, 0.38, 0.18],
    );

    let mut leaves = Builder::default();
    let count = rng.range(10.0, 14.0) as usize;
    for i in 0..count {
        let angle = i as f32 / count as f32 * TAU + rng.range(-0.15, 0.15);
        let dir = Vec3::new(angle.cos(), 0.0, angle.sin());
        let side = Vec3::new(-dir.z, 0.0, dir.x);
        let length = rng.range(3.0, 4.4);
        // Верхние листья торчат вверх, нижние свисают.
        let rise = rng.range(0.2, 1.3);
        let droop = rng.range(1.0, 2.2);
        let twist = rng.range(-0.3, 0.3);
        let segs = 7;
        let point =
            |s: f32| top + dir * s * length + Vec3::Y * (rise * s - droop * s * s) * length * 0.5;
        for k in 0..segs {
            let (s0, s1) = (k as f32 / segs as f32, (k + 1) as f32 / segs as f32);
            // max(0): sin(PI) чуть меньше нуля, и дробная степень дала бы NaN.
            let w = |s: f32| (PI * s).sin().max(0.0).powf(0.6) * 0.62 + 0.05;
            let tilt = |s: f32| (side + Vec3::Y * twist).normalize() * w(s);
            let (p0, p1) = (point(s0), point(s1));
            let (l0, r0) = (p0 - tilt(s0), p0 + tilt(s0));
            let (l1, r1) = (p1 - tilt(s1), p1 + tilt(s1));
            let n = (p1 - p0).cross(r0 - l0).normalize_or(Vec3::Y);
            let n = if n.y < 0.0 { -n } else { n };
            let c = [1.0, 1.0, 1.0];
            for (p, uv) in [
                (l0, [s0, 0.0]),
                (r0, [s0, 1.0]),
                (r1, [s1, 1.0]),
                (l0, [s0, 0.0]),
                (r1, [s1, 1.0]),
                (l1, [s1, 0.0]),
            ] {
                leaves.vertex(p, n, uv, c);
            }
        }
    }
    // Ствол гнётся сильнее к верхушке, листья качаются вместе с верхушкой и сверху ещё сами.
    Palm {
        trunk: trunk
            .build_sway(move |p, _| [PALM_TOP_SWAY * (p.y / height).clamp(0.0, 1.0).powi(2), 0.0]),
        leaves: leaves.build_sway(|_, uv| [PALM_TOP_SWAY + 0.35 * uv[0] * uv[0], 0.0]),
        lean: Vec3::new(lean_dir.x * lean, 0.0, lean_dir.y * lean),
        height,
    }
}

/// Сколько раз кора повторяется по кругу ствола.
const BARK_REPEAT: f32 = 1.5;
/// Точка белой половины текстуры коры: для частей ствола без рисунка (кокосы, полочки).
pub(super) const WHITE_UV: [f32; 2] = [0.5, 0.8];

/// Кора пальмы 16x32: верхняя половина — рисунок одного сегмента (ряд 0 — верх сегмента),
/// нижняя белая. Цвет даёт вершина, текстура только светлее/темнее, слегка тёплая.
/// Светлая кромка сверху, вертикальные волокна и пятна, тёмный шов внизу.
pub fn palm_bark_texture() -> Image {
    const S: u32 = 32;
    let (w, h) = (S, S * 2);
    let mut px = vec![[255u8; 4]; (w * h) as usize];
    let hash = |x: u32, y: u32, k: u32| {
        let mut v = x.wrapping_mul(374_761_393) ^ y.wrapping_mul(668_265_263) ^ k.wrapping_mul(2_246_822_519);
        v = (v ^ (v >> 13)).wrapping_mul(1_274_126_177);
        (v ^ (v >> 16)) % 100
    };
    // Светлота 1 — белый (цвет ствола как есть), к 0 — насыщенный тёмно-коричневый.
    let shade = |l: f32| {
        let l = l.clamp(0.0, 1.0);
        let dark = [0.42, 0.24, 0.12];
        let c = [0, 1, 2].map(|i| dark[i] + (1.0 - dark[i]) * l);
        [(255.0 * c[0]) as u8, (255.0 * c[1]) as u8, (255.0 * c[2]) as u8, 255]
    };
    // Как у референса: сегмент светлый сверху, книзу темнеет к коричневому шву,
    // по нему тёмные пиксельные крапины, у шва рваные тёмные пятна.
    for x in 0..w {
        for y in 0..S {
            let t = y as f32 / S as f32;
            let mut l = if y <= 1 {
                1.0
            } else if t < 0.55 {
                0.9
            } else {
                // Книзу сегмента ступеньками темнее.
                0.9 - ((t - 0.55) / 0.45 * 4.0).floor() * 0.1
            };
            // Крапины 1–2 пикселя.
            let spot = hash(x, y, 4);
            if spot < 6 && y > 2 {
                l = 0.25;
            } else if spot < 10 && y > 2 {
                l -= 0.25;
            }
            // Рваный край шва: тёмные пятна заходят вверх неровно.
            let ragged = 3 + hash(x / 2, 0, 7) % 4;
            if y >= S - ragged {
                l = if y >= S - 2 { 0.1 } else { 0.35 };
            }
            px[(y * w + x) as usize] = shade(l);
        }
    }
    let mut image = pixel_image(w, h, px.into_iter().flatten().collect());
    image.sampler = ImageSampler::Descriptor(bevy::image::ImageSamplerDescriptor {
        address_mode_u: bevy::image::ImageAddressMode::Repeat,
        ..bevy::image::ImageSamplerDescriptor::nearest()
    });
    image
}

/// Пиксельный лист пальмы 32x16: жилка, густые листочки, светлее к жилке, темнее к краю.
pub fn palm_leaf_texture() -> Image {
    let (w, h) = (32u32, 16u32);
    let mut data = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let u = (x as f32 + 0.5) / w as f32;
            let off = (y as f32 + 0.5 - h as f32 / 2.0).abs();
            let half = (PI * u).sin().max(0.0).powf(0.6) * 7.8;
            // Узкие косые прорези между листочками, как у настоящей пальмы.
            let gap = (x as i32 + off as i32) % 5 == 0 && off > 1.5;
            // Спокойный зелёный без неона (референс): жилка чуть светлее, к краю темнее.
            let px: [u8; 4] = if off < 0.8 {
                [128, 150, 62, 255]
            } else if off <= half && !gap {
                let k = off / half.max(0.001);
                if k < 0.35 {
                    [84, 162, 52, 255]
                } else if k < 0.75 {
                    [62, 138, 44, 255]
                } else {
                    [42, 108, 36, 255]
                }
            } else {
                [0, 0, 0, 0]
            };
            data.extend_from_slice(&px);
        }
    }
    pixel_image(w, h, data)
}

// ---------- Куст ----------

pub fn bush(rng: &mut Rng) -> Mesh {
    let mut b = Builder::default();
    let blobs = rng.range(2.0, 4.0) as usize;
    for _ in 0..blobs {
        let off = Vec3::new(
            rng.range(-0.5, 0.5),
            rng.range(0.2, 0.5),
            rng.range(-0.5, 0.5),
        );
        let r = rng.range(0.5, 0.85);
        // Граней 180 на ком (просьба 2026-12-16, было 80). Прежний комок тратит те же случайные числа:
        // камни и прочее после кустов в старых мирах не меняются.
        blob(&mut Builder::default(), rng, 1, off, Vec3::ONE, 0.2, None, [[0.0; 2]; 3], |_, _| [0.0; 3]);
        let mut own = Rng::new((off.x * 1e5) as i64 as u64 ^ ((r * 1e6) as u64) << 20);
        blob(
            &mut b,
            &mut own,
            2,
            off,
            Vec3::new(r, r * 0.8, r),
            0.13,
            Some(0.0),
            [[0.0; 2]; 3],
            |light, _| {
                if light > 0.45 {
                    [0.45, 0.78, 0.26]
                } else if light > -0.05 {
                    [0.30, 0.60, 0.19]
                } else {
                    [0.18, 0.40, 0.13]
                }
            },
        );
    }
    b.build_sway(|p, _| [0.08 * p.y.clamp(0.0, 1.5), 0.0])
}

/// Красные гладкие ягоды на поверхности куста (качаются вместе с ним).
pub fn berries(bush: &Mesh, seed: u64) -> Mesh {
    let mut b = Builder::default();
    let mut rng = Rng::new(seed * 31 + 7);
    rng.next();
    let pts = bush.attribute(Mesh::ATTRIBUTE_POSITION).and_then(VertexAttributeValues::as_float3).unwrap_or(&[]);
    let nrm = bush.attribute(Mesh::ATTRIBUTE_NORMAL).and_then(VertexAttributeValues::as_float3).unwrap_or(&[]);
    let mut put: Vec<Vec3> = Vec::new();
    for _ in 0..260 {
        if put.len() >= 16 || pts.is_empty() {
            break;
        }
        let k = (rng.next() * (pts.len() / 3) as f32) as usize * 3;
        if k + 2 >= pts.len() {
            continue;
        }
        let (a, c, d) = (Vec3::from(pts[k]), Vec3::from(pts[k + 1]), Vec3::from(pts[k + 2]));
        let (u, w) = (rng.range(0.15, 0.5), rng.range(0.15, 0.45));
        let n = Vec3::from(nrm[k]);
        let at = a + (c - a) * u + (d - a) * w + n * 0.03;
        if at.y < 0.2 || n.y < -0.2 || put.iter().any(|q| q.distance(at) < 0.16) {
            continue;
        }
        put.push(at);
        // Гладкий шарик с мягкими нормалями (как рыба): блик даёт глянцевый материал,
        // пиксели — общий фильтр экрана. Чуть приплюснут, сверху светлее.
        let r = rng.range(0.045, 0.06);
        let tint = rng.range(0.0, 1.0);
        let (rings, segs) = (6, 10);
        let pt = |i: usize, j: usize| {
            let th = i as f32 / rings as f32 * std::f32::consts::PI;
            let ph = j as f32 / segs as f32 * std::f32::consts::TAU;
            let n = Vec3::new(th.sin() * ph.cos(), th.cos(), th.sin() * ph.sin());
            let p = at + Vec3::new(n.x, n.y * 0.88, n.z) * r;
            let up = n.y * 0.5 + 0.5;
            let col = [0.62 + 0.30 * up + 0.06 * tint, 0.05 + 0.16 * up * up, 0.10 + 0.08 * up];
            (p, n, col)
        };
        for i in 0..rings {
            for j in 0..segs {
                let q = [pt(i, j), pt(i + 1, j), pt(i + 1, j + 1), pt(i, j + 1)];
                for t in [[0, 2, 1], [0, 3, 2]] {
                    for k in t {
                        let (p, n, c) = q[k];
                        b.vertex(p, n, [0.0, 0.0], c);
                    }
                }
            }
        }
    }
    b.build_sway(|p, _| [0.08 * p.y.clamp(0.0, 1.5), 0.0])
}

// ---------- Камень ----------

/// Строк в текстуре рёбер: по одной на каждое сочетание «какие из трёх сторон треугольника — рёбра».
const EDGE_ROWS: u32 = 8;

/// Окраска камня. Цвет вершины — цвет светлой кромки; текстура затемняет середину грани.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RockColor {
    Gray,
    Basalt,
    Sandstone,
    /// Серый с зелёным мхом сверху: только для камней в траве.
    Mossy,
    /// Чернит: камни Янтарного Леса.
    Black,
}

fn rock_palette(color: RockColor) -> impl Fn(f32, f32) -> [f32; 3] {
    move |light, up| {
        let (top, lit, shade) = match color {
            RockColor::Gray => ([0.80, 0.81, 0.86], [0.62, 0.63, 0.70], [0.44, 0.45, 0.52]),
            RockColor::Basalt => ([0.68, 0.68, 0.74], [0.52, 0.52, 0.58], [0.36, 0.36, 0.42]),
            RockColor::Sandstone => ([0.95, 0.84, 0.66], [0.80, 0.66, 0.48], [0.58, 0.46, 0.34]),
            RockColor::Mossy => ([0.55, 0.82, 0.38], [0.60, 0.62, 0.66], [0.42, 0.44, 0.50]),
            RockColor::Black => ([0.36, 0.36, 0.42], [0.25, 0.25, 0.30], [0.16, 0.16, 0.20]),
        };
        if up > 0.6 {
            top
        } else if light > 0.1 {
            lit
        } else {
            shade
        }
    }
}

/// Форма камня.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RockShape {
    /// Угловатый валун со сколами.
    Boulder,
    /// Высокий столб с косыми срезами.
    Pillar,
    /// Слоистые плиты друг на друге.
    Slab,
    /// Острая глыба с торчащими углами.
    Jagged,
    /// Кучка колотых обломков.
    Pile,
    /// Несколько наклонных острых осколков, торчащих из земли.
    Shard,
    /// Грубый блок с рублеными гранями.
    Block,
    /// Крупная угловатая глыба с большими гранями, как у референса.
    Crag,
}

#[allow(dead_code)]
pub struct Rock {
    pub mesh: Mesh,
    /// Полуоси эллипсоида вокруг камня: по ним считается, где у камня верх (на него можно встать).
    pub radii: Vec3,
    /// Отдельные куски (центр, полуоси, поворот) в координатах камня.
    pub parts: Vec<(Vec3, Vec3, Quat)>,
}

/// Как сколоть кусок камня.
struct Chip {
    center: Vec3,
    scale: Vec3,
    rot: Quat,
    /// Дробление икосферы: 0 — крупные грани, 1 — помельче.
    sub: u32,
    /// Случайная неровность вершин.
    rough: f32,
    /// Сколько косых сколов и как глубоко они режут (0 — по центру, 1 — едва касаются).
    cuts: usize,
    cut_depth: (f32, f32),
    /// Доля вершин, вытянутых наружу острыми углами, и насколько.
    spikes: (f32, f32),
    /// Срезы почти вдоль осей: кусок становится блоком.
    blocky: bool,
}

impl Default for Chip {
    fn default() -> Self {
        Self {
            center: Vec3::ZERO,
            scale: Vec3::ONE,
            rot: Quat::IDENTITY,
            sub: 1,
            rough: 0.1,
            cuts: 6,
            cut_depth: (0.55, 0.85),
            spikes: (0.0, 0.0),
            blocky: false,
        }
    }
}

/// Заготовка камня: общие вершины и треугольники, пока без цвета.
#[derive(Default)]
struct Stone {
    verts: Vec<Vec3>,
    tris: Vec<[usize; 3]>,
    /// Куски камня (центр, полуоси, поворот): по ним считаются удары и на них можно встать.
    parts: Vec<(Vec3, Vec3, Quat)>,
    /// Треугольники каждого куска (по порядку `parts`): из них собирается камень без отбитых кусков.
    ranges: Vec<std::ops::Range<usize>>,
}

/// Срез плоскостью: всё, что за ней, прижимается к ней. Так получается плоский скол.
fn cut(points: &mut [Vec3], n: Vec3, d: f32) {
    for p in points {
        let over = p.dot(n) - d;
        if over > 0.0 {
            *p -= n * over;
        }
    }
}

impl Stone {
    /// Кусок камня: икосфера, острые углы, затем срезы плоскостями — плоские сколы с острыми рёбрами.
    fn chip(&mut self, rng: &mut Rng, c: Chip) {
        self.parts.push((c.center, c.scale * 0.9, c.rot));
        let (verts, tris) = ico(c.sub);
        let mut moved: Vec<Vec3> = verts
            .iter()
            .map(|v| {
                let mut p = *v * (1.0 + rng.range(-c.rough, c.rough));
                if rng.next() < c.spikes.0 {
                    p *= 1.0 + c.spikes.1 * rng.range(0.5, 1.0);
                }
                p
            })
            .collect();
        if c.blocky {
            for axis in [Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::Z, Vec3::NEG_Z] {
                let wobble = Vec3::new(
                    rng.range(-0.12, 0.12),
                    rng.range(-0.12, 0.12),
                    rng.range(-0.12, 0.12),
                );
                cut(
                    &mut moved,
                    (axis + wobble).normalize(),
                    rng.range(0.55, 0.7),
                );
            }
        }
        for _ in 0..c.cuts {
            // Сколы чаще сбоку и сверху: снизу камень в земле.
            let n = Vec3::new(
                rng.range(-1.0, 1.0),
                rng.range(-0.3, 1.0),
                rng.range(-1.0, 1.0),
            )
            .normalize_or(Vec3::Y);
            cut(&mut moved, n, rng.range(c.cut_depth.0, c.cut_depth.1));
        }
        let base = self.verts.len();
        self.verts
            .extend(moved.iter().map(|p| c.center + c.rot * (*p * c.scale)));
        let first = self.tris.len();
        self.tris
            .extend(tris.iter().map(|t| [t[0] + base, t[1] + base, t[2] + base]));
        self.ranges.push(first..self.tris.len());
    }


    /// В меш: плоские грани, цвет по наклону, светлая кромка только там, где грани сходятся под углом.
    fn build(&self, palette: impl Fn(f32, f32) -> [f32; 3]) -> Mesh {
        let normals: Vec<Vec3> = self
            .tris
            .iter()
            .map(|t| {
                let (a, b, c) = (self.verts[t[0]], self.verts[t[1]], self.verts[t[2]]);
                let n = (b - a).cross(c - a);
                // Треугольник, схлопнутый срезом, не рисуем.
                if n.length_squared() < 1e-8 {
                    Vec3::ZERO
                } else {
                    n.normalize()
                }
            })
            .collect();
        // Сторона треугольника → треугольники с этой стороной.
        let mut sides: std::collections::HashMap<(usize, usize), Vec<usize>> =
            std::collections::HashMap::new();
        for (i, t) in self.tris.iter().enumerate() {
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                sides.entry((a.min(b), a.max(b))).or_default().push(i);
            }
        }
        let light = Vec3::new(0.35, 1.0, 0.25).normalize();
        let mut b = Builder::default();
        for (i, t) in self.tris.iter().enumerate() {
            let n = normals[i];
            if n == Vec3::ZERO {
                continue;
            }
            // Сторона — ребро, если соседняя грань повёрнута заметно иначе.
            let sharp = |a: usize, c: usize| -> u32 {
                let flat = sides[&(a.min(c), a.max(c))]
                    .iter()
                    .any(|&j| j != i && normals[j] != Vec3::ZERO && normals[j].dot(n) > 0.97);
                u32::from(!flat)
            };
            // Биты: сторона 0-1 (v = 0), 0-2 (u = 0), 1-2 (u + v = 1).
            let row = sharp(t[0], t[1]) | (sharp(t[0], t[2]) << 1) | (sharp(t[1], t[2]) << 2);
            let v = |y: f32| (row as f32 + 0.04 + y * 0.92) / EDGE_ROWS as f32;
            let uv = [[0.0, v(0.0)], [1.0, v(0.0)], [0.0, v(1.0)]];
            let (pa, pb, pc) = (self.verts[t[0]], self.verts[t[1]], self.verts[t[2]]);
            b.flat_uv(pa, pb, pc, palette(n.dot(light), n.y), uv);
        }
        b.build()
    }
}

pub fn rock(rng: &mut Rng, shape: RockShape, color: RockColor) -> Rock {
    let mut s = Stone::default();
    let radii = match shape {
        RockShape::Boulder => {
            let r = Vec3::new(
                rng.range(1.0, 1.6),
                rng.range(0.8, 1.2),
                rng.range(1.0, 1.6),
            );
            s.chip(
                rng,
                Chip {
                    scale: r,
                    cuts: 7,
                    ..default()
                },
            );
            if rng.next() > 0.4 {
                let center = Vec3::new(rng.range(-0.9, 0.9), -0.2, rng.range(-0.9, 0.9)) * r;
                s.chip(
                    rng,
                    Chip {
                        center,
                        scale: r * 0.5,
                        sub: 0,
                        cuts: 3,
                        ..default()
                    },
                );
            }
            r
        }
        RockShape::Pillar => {
            let r = Vec3::new(
                rng.range(0.6, 0.9),
                rng.range(1.8, 2.8),
                rng.range(0.6, 0.9),
            );
            let rot = Quat::from_rotation_z(rng.range(-0.15, 0.15))
                * Quat::from_rotation_x(rng.range(-0.15, 0.15));
            s.chip(
                rng,
                Chip {
                    scale: r,
                    rot,
                    cuts: 6,
                    cut_depth: (0.6, 0.8),
                    ..default()
                },
            );
            // Обломок у подножия.
            let center = Vec3::new(r.x * 1.3, -r.y * 0.55, rng.range(-0.4, 0.4));
            s.chip(
                rng,
                Chip {
                    center,
                    scale: Vec3::splat(0.5),
                    sub: 0,
                    cuts: 3,
                    ..default()
                },
            );
            r
        }
        RockShape::Slab => {
            // Слои: каждая плита чуть меньше и сдвинута, как у осадочной породы.
            let r = Vec3::new(
                rng.range(1.6, 2.4),
                rng.range(0.3, 0.45),
                rng.range(1.2, 1.8),
            );
            let layers = rng.range(2.0, 4.0) as usize;
            let mut y = 0.0;
            for k in 0..layers {
                let shrink = 1.0 - k as f32 * 0.22;
                let center = Vec3::new(rng.range(-0.3, 0.3), y, rng.range(-0.3, 0.3));
                let rot = Quat::from_rotation_y(rng.range(-0.4, 0.4))
                    * Quat::from_rotation_z(rng.range(-0.06, 0.06));
                let scale = Vec3::new(r.x * shrink, r.y, r.z * shrink);
                s.chip(
                    rng,
                    Chip {
                        center,
                        scale,
                        rot,
                        cuts: 6,
                        cut_depth: (0.5, 0.75),
                        ..default()
                    },
                );
                y += r.y * 1.4;
            }
            Vec3::new(r.x, r.y + y * 0.6, r.z)
        }
        RockShape::Jagged => {
            let r = Vec3::new(
                rng.range(1.0, 1.5),
                rng.range(1.0, 1.6),
                rng.range(1.0, 1.5),
            );
            s.chip(
                rng,
                Chip {
                    scale: r,
                    sub: 0,
                    rough: 0.2,
                    cuts: 3,
                    spikes: (0.45, 0.6),
                    ..default()
                },
            );
            let center = Vec3::new(r.x * 0.6, r.y * 0.25, 0.0);
            s.chip(
                rng,
                Chip {
                    center,
                    scale: r * 0.6,
                    sub: 0,
                    rough: 0.2,
                    cuts: 2,
                    spikes: (0.5, 0.7),
                    ..default()
                },
            );
            r * Vec3::new(1.2, 1.0, 1.0)
        }
        RockShape::Pile => {
            let n = rng.range(3.0, 6.0) as usize;
            for k in 0..n {
                let a = k as f32 / n as f32 * TAU + rng.range(-0.4, 0.4);
                let d = if k == 0 { 0.0 } else { rng.range(0.7, 1.2) };
                let r = if k == 0 {
                    rng.range(0.8, 1.0)
                } else {
                    rng.range(0.4, 0.7)
                };
                let center = Vec3::new(a.cos() * d, -0.2 + r * 0.2, a.sin() * d);
                let rot = Quat::from_rotation_y(rng.range(0.0, TAU));
                s.chip(
                    rng,
                    Chip {
                        center,
                        scale: Vec3::new(r, r * 0.8, r),
                        rot,
                        sub: 0,
                        cuts: 4,
                        ..default()
                    },
                );
            }
            Vec3::new(1.5, 0.8, 1.5)
        }
        RockShape::Shard => {
            // Осколки: вытянутые и наклонённые в разные стороны, самый большой в середине.
            let n = rng.range(2.0, 5.0) as usize;
            let mut top: f32 = 0.0;
            for k in 0..n {
                let h = if k == 0 {
                    rng.range(1.8, 2.6)
                } else {
                    rng.range(0.8, 1.6)
                };
                let w = rng.range(0.3, 0.5);
                let a = rng.range(0.0, TAU);
                let d = if k == 0 { 0.0 } else { rng.range(0.4, 0.9) };
                let center = Vec3::new(a.cos() * d, 0.0, a.sin() * d);
                let tilt = if k == 0 {
                    rng.range(0.0, 0.2)
                } else {
                    rng.range(0.25, 0.6)
                };
                let away = Vec3::new(-a.sin(), 0.0, a.cos());
                let rot =
                    Quat::from_axis_angle(away, -tilt) * Quat::from_rotation_y(rng.range(0.0, TAU));
                let scale = Vec3::new(w, h, w);
                s.chip(
                    rng,
                    Chip {
                        center,
                        scale,
                        rot,
                        sub: 0,
                        rough: 0.15,
                        cuts: 2,
                        cut_depth: (0.6, 0.9),
                        ..default()
                    },
                );
                top = top.max(h);
            }
            Vec3::new(0.6, top * 0.8, 0.6)
        }
        RockShape::Block => {
            let r = Vec3::new(
                rng.range(1.0, 1.5),
                rng.range(0.8, 1.3),
                rng.range(1.0, 1.5),
            ) * 1.4;
            let rot = Quat::from_rotation_y(rng.range(0.0, TAU))
                * Quat::from_rotation_z(rng.range(-0.12, 0.12));
            s.chip(
                rng,
                Chip {
                    scale: r,
                    rot,
                    rough: 0.04,
                    cuts: 2,
                    cut_depth: (0.6, 0.75),
                    blocky: true,
                    ..default()
                },
            );
            r * 0.65
        }
        RockShape::Crag => {
            // Как у референса: крупная тёмная угловатая глыба с большими плоскими гранями,
            // рядом одна-две глыбы поменьше.
            let r = Vec3::new(
                rng.range(1.3, 2.0),
                rng.range(1.1, 1.7),
                rng.range(1.2, 1.8),
            );
            let rot = Quat::from_rotation_z(rng.range(-0.2, 0.2))
                * Quat::from_rotation_x(rng.range(-0.15, 0.15));
            s.chip(
                rng,
                Chip {
                    scale: r,
                    rot,
                    sub: 0,
                    rough: 0.12,
                    cuts: 6,
                    cut_depth: (0.45, 0.75),
                    spikes: (0.2, 0.25),
                    ..default()
                },
            );
            let extra = if rng.next() > 0.5 { 2 } else { 1 };
            for _ in 0..extra {
                let a = rng.range(0.0, TAU);
                let k = rng.range(0.35, 0.55);
                let center = Vec3::new(a.cos() * r.x * 1.05, -r.y * (1.0 - k) * 0.7, a.sin() * r.z * 1.05);
                let rot = Quat::from_rotation_y(rng.range(0.0, TAU));
                s.chip(
                    rng,
                    Chip {
                        center,
                        scale: r * k,
                        rot,
                        sub: 0,
                        rough: 0.12,
                        cuts: 4,
                        cut_depth: (0.45, 0.75),
                        ..default()
                    },
                );
            }
            r * 1.1
        }
    };
    let parts = s.parts.clone();
    Rock {
        mesh: s.build(rock_palette(color)),
        radii: radii * 0.92,
        parts,
    }
}





// ---------- Кораллы ----------

/// Яркие сказочные цвета кораллов.
const CORAL_COLORS: [[f32; 3]; 6] = [
    [1.00, 0.45, 0.60],
    [1.00, 0.60, 0.30],
    [0.72, 0.48, 0.98],
    [1.00, 0.86, 0.38],
    [0.42, 0.88, 0.92],
    [0.95, 0.35, 0.40],
];

/// Гранёная четырёхсторонняя палочка от `a` до `b`, сужается от `r0` к `r1`.
fn prism(b: &mut Builder, a: Vec3, c: Vec3, r0: f32, r1: f32, color: [f32; 3], cap: bool) {
    let dir = (c - a).normalize_or(Vec3::Y);
    let side = dir.any_orthonormal_vector();
    let other = dir.cross(side);
    let ring = |p: Vec3, r: f32, k: usize| {
        let ang = k as f32 * TAU / 4.0 + PI / 4.0;
        p + (side * ang.cos() + other * ang.sin()) * r
    };
    let dark = [color[0] * 0.75, color[1] * 0.75, color[2] * 0.75];
    for k in 0..4 {
        let (p00, p01) = (ring(a, r0, k), ring(a, r0, k + 1));
        let (p10, p11) = (ring(c, r1, k), ring(c, r1, k + 1));
        let col = if k % 2 == 0 { color } else { dark };
        b.flat(p00, p11, p10, col);
        b.flat(p00, p01, p11, col);
        if cap {
            // Тёмная «дырка» сверху у трубок-губок.
            b.flat(
                c,
                p10,
                p11,
                [color[0] * 0.4, color[1] * 0.4, color[2] * 0.4],
            );
        }
    }
}

/// Ветвистый коралл: веточка раздваивается, ветки тянутся вверх.
#[allow(clippy::too_many_arguments)]
fn coral_branch(
    b: &mut Builder,
    rng: &mut Rng,
    from: Vec3,
    dir: Vec3,
    len: f32,
    r: f32,
    color: [f32; 3],
    depth: u32,
) {
    let to = from + dir * len;
    prism(b, from, to, r, r * 0.7, color, false);
    if depth == 0 {
        // Светлый кончик.
        let tip = [
            (color[0] + 0.3).min(1.0),
            (color[1] + 0.3).min(1.0),
            (color[2] + 0.3).min(1.0),
        ];
        prism(b, to, to + dir * r * 2.0, r * 0.7, r * 0.2, tip, false);
        return;
    }
    for _ in 0..2 {
        let turn = Vec3::new(rng.range(-0.8, 0.8), 0.0, rng.range(-0.8, 0.8));
        let next = (dir + turn + Vec3::Y * 0.6).normalize();
        let next_len = len * rng.range(0.6, 0.85);
        coral_branch(b, rng, to, next, next_len, r * 0.75, color, depth - 1);
    }
}

/// Маленький коралл у дна. `at` — точка на дне.
pub fn coral(b: &mut Builder, at: Vec3, rng: &mut Rng) {
    let color =
        CORAL_COLORS[(rng.next() * CORAL_COLORS.len() as f32) as usize % CORAL_COLORS.len()];
    let size = rng.range(0.7, 1.3);
    match (rng.next() * 3.0) as u32 {
        0 => {
            let stems = rng.range(1.0, 3.0) as usize;
            for _ in 0..stems {
                let dir = Vec3::new(rng.range(-0.4, 0.4), 1.0, rng.range(-0.4, 0.4)).normalize();
                coral_branch(b, rng, at, dir, 0.16 * size, 0.04 * size, color, 2);
            }
        }
        1 => {
            // Круглый «мозговой» коралл, полусфера на дне.
            let r = 0.22 * size;
            blob(
                b,
                rng,
                1,
                at,
                Vec3::new(r, r * 0.75, r),
                0.12,
                Some(at.y),
                [[0.0; 2]; 3],
                move |light, _| {
                    let k = if light > 0.4 {
                        1.0
                    } else if light > -0.1 {
                        0.8
                    } else {
                        0.6
                    };
                    [color[0] * k, color[1] * k, color[2] * k]
                },
            );
        }
        _ => {
            // Трубки-губки разной высоты.
            for _ in 0..rng.range(2.0, 5.0) as usize {
                let off = Vec3::new(rng.range(-0.12, 0.12), 0.0, rng.range(-0.12, 0.12)) * size;
                let h = rng.range(0.15, 0.4) * size;
                let tilt = Vec3::new(rng.range(-0.05, 0.05), h, rng.range(-0.05, 0.05));
                prism(
                    b,
                    at + off,
                    at + off + tilt,
                    0.05 * size,
                    0.06 * size,
                    color,
                    true,
                );
            }
        }
    }
}

// ---------- Трава ----------

/// Пучок травы: две скрещённые плоскости с пиксельной текстурой травинок.
/// `tall` — во сколько раз выше обычного (водоросли выше травы).
pub fn grass_tuft(b: &mut Builder, at: Vec3, rng: &mut Rng, color: [f32; 3], tall: f32) {
    let angle = rng.range(0.0, PI);
    let size = rng.range(0.55, 0.95);
    let height = size * rng.range(0.6, 0.9) * tall;
    let shade = rng.range(0.9, 1.15);
    let col = [color[0] * shade, color[1] * shade, color[2] * shade];
    for k in 0..2 {
        let a = angle + k as f32 * PI / 2.0;
        let d = Vec3::new(a.cos(), 0.0, a.sin()) * size * 0.5;
        let (l, r) = (at - d, at + d);
        let (lt, rt) = (l + Vec3::Y * height, r + Vec3::Y * height);
        // Нормаль вверх: трава освещается как земля, без тёмных изнанок.
        for (p, uv) in [
            (l, [GRASS_U.0, 1.0]),
            (r, [GRASS_U.1, 1.0]),
            (rt, [GRASS_U.1, 0.0]),
            (l, [GRASS_U.0, 1.0]),
            (rt, [GRASS_U.1, 0.0]),
            (lt, [GRASS_U.0, 0.0]),
        ] {
            b.vertex(p, Vec3::Y, uv, col);
        }
    }
}

/// Текстура травы — две картинки рядом: слева обычная, справа янтарная (границы по U с запасом
/// в полпикселя, чтобы сглаживание не тянуло соседнюю).
const GRASS_U: (f32, f32) = (0.004, 0.496);
const AMBER_U: (f32, f32) = (0.504, 0.996);

/// Пучок травы Янтарного Леса: выше и реже обычной, дугой, с пушистыми метёлками. Плоскости
/// расходятся кверху, к кончикам цвет светлеет до золотого, у корня — рыжий.
pub fn amber_tuft(b: &mut Builder, at: Vec3, rng: &mut Rng, color: [f32; 3]) {
    let angle = rng.range(0.0, PI);
    let size = rng.range(0.6, 1.0);
    let height = size * rng.range(0.65, 1.05);
    let shade = rng.range(0.9, 1.12);
    let root = [color[0] * 0.80 * shade, color[1] * 0.66 * shade, color[2] * 0.70 * shade];
    let tip = [(color[0] * 1.10 * shade).min(1.0), (color[1] * 1.14 * shade).min(1.0), (color[2] * 1.5 * shade).min(1.0)];
    for k in 0..2 {
        let a = angle + k as f32 * PI / 2.0;
        let d = Vec3::new(a.cos(), 0.0, a.sin()) * size * 0.5;
        let lean = Vec3::new(-a.sin(), 0.0, a.cos()) * size * rng.range(-0.22, 0.22);
        let (l, r) = (at - d, at + d);
        let up = Vec3::Y * height + lean;
        let (lt, rt) = (l - d * 0.15 + up, r + d * 0.15 + up);
        for (p, uv, c) in [
            (l, [AMBER_U.0, 1.0], root),
            (r, [AMBER_U.1, 1.0], root),
            (rt, [AMBER_U.1, 0.0], tip),
            (l, [AMBER_U.0, 1.0], root),
            (rt, [AMBER_U.1, 0.0], tip),
            (lt, [AMBER_U.0, 0.0], tip),
        ] {
            b.vertex(p, Vec3::Y, uv, c);
        }
    }
}

/// Качание травы: корни (uv.y = 1) стоят, кончики (uv.y = 0) гуляют и приминаются.
pub fn grass_sway(_p: Vec3, uv: [f32; 2]) -> [f32; 2] {
    let tip = 1.0 - uv[1];
    [0.12 * tip, tip]
}

/// Текстура 256x128: слева обычная трава, справа янтарная (`GRASS_U`, `AMBER_U`).
/// Сглаженная фильтрация, без крупных пиксельных ступенек.
pub fn grass_texture() -> Image {
    let size = 128usize;
    let (plain, amber) = (plain_blades(size), amber_blades(size));
    let mut px = Vec::with_capacity(size * size * 8);
    for y in 0..size {
        px.extend(plain[y * size..(y + 1) * size].iter().flatten());
        px.extend(amber[y * size..(y + 1) * size].iter().flatten());
    }
    let mut image = pixel_image(size as u32 * 2, size as u32, px);
    image.sampler = ImageSampler::linear();
    image
}

/// Травинка: корень `x0`, верх `top`, изгиб `bend`, ширина у корня `width` — в пикселях.
fn blade(px: &mut [[u8; 4]], size: usize, x0: f32, top: f32, bend: f32, width: f32, light: impl Fn(f32) -> f32) {
    let s = size as f32;
    for y in top.max(0.0) as usize..size {
        let k = (s - y as f32) / (s - top);
        let center = x0 + bend * k * k;
        let half = width * 0.5 * (1.0 - k).max(0.0).powf(0.8) + 0.35;
        for x in 0..size {
            let dx = (x as f32 + 0.5 - center).abs();
            if dx < half {
                // Середина травинки чуть светлее краёв.
                let l = (light(k) * (1.0 - 0.12 * (dx / half))).min(255.0) as u8;
                px[y * size + x] = [l, l, l, 255];
            }
        }
    }
}

/// Обычная трава: 26 гладких травинок, широкие у корня и острые на кончике, светлее к верху.
fn plain_blades(size: usize) -> Vec<[u8; 4]> {
    let s = size as f32;
    // Пустые пиксели светлые, а не чёрные: при сглаживании края травинок не темнеют.
    let mut px = vec![[200u8, 200, 200, 0]; size * size];
    let mut rng = Rng::new(17);
    let blades = 26;
    for i in 0..blades {
        let x0 = (i as f32 + 0.5) / blades as f32 * s + rng.range(-2.5, 2.5);
        let top = rng.range(0.02, 0.45) * s;
        let bend = rng.range(-18.0, 18.0);
        let width = rng.range(4.6, 7.0);
        let shade = rng.range(0.9, 1.0);
        blade(&mut px, size, x0, top, bend, width, |k| (185.0 + 70.0 * k) * shade);
    }
    px
}

/// Янтарная трава: низкая густая подушка, над ней тонкие дуги с пушистыми метёлками.
fn amber_blades(size: usize) -> Vec<[u8; 4]> {
    let s = size as f32;
    let mut px = vec![[200u8, 200, 200, 0]; size * size];
    let mut rng = Rng::new(43);
    for i in 0..17 {
        let x0 = (i as f32 + 0.5) / 17.0 * s + rng.range(-3.0, 3.0);
        // Расходятся от середины пучка.
        let out = (x0 / s - 0.5) * 34.0;
        let (top, bend) = (rng.range(0.40, 0.72) * s, (out + rng.range(-9.0, 9.0)).clamp(-x0, s - x0));
        let shade = rng.range(0.82, 0.98);
        blade(&mut px, size, x0, top, bend, rng.range(5.0, 7.5), |k| (165.0 + 60.0 * k) * shade);
    }
    for i in 0..7 {
        let x0 = (i as f32 + 0.5) / 7.0 * s * 0.6 + s * 0.2 + rng.range(-4.0, 4.0);
        let out = (x0 / s - 0.5) * 46.0 + rng.range(-8.0, 8.0);
        let top = rng.range(0.05, 0.26) * s;
        // Метёлка занимает верхние 34 % стебля, с местом до края картинки.
        let bend = out.clamp(8.0 - x0, s - 8.0 - x0);
        blade(&mut px, size, x0, top, bend, 3.4, |k| 175.0 + 45.0 * k);
        let turn = rng.range(0.0, 6.0);
        for y in top as usize..size {
            let k = (s - y as f32) / (s - top);
            if k < 0.66 {
                break;
            }
            let t = (k - 0.66) / 0.34;
            let center = x0 + bend * k * k;
            // Веретено с зубчиками: зёрнышки по бокам.
            let half = 4.6 * (t * PI).sin().max(0.0).powf(0.7) * (0.9 + 0.12 * (y as f32 * 1.3 + turn).sin()) + 0.4;
            for x in 0..size {
                let dx = (x as f32 + 0.5 - center).abs();
                if dx < half {
                    let l = (255.0 - 34.0 * (dx / half)) as u8;
                    px[y * size + x] = [l, l, l, 255];
                }
            }
        }
    }
    px
}

fn pixel_image(w: u32, h: u32, data: Vec<u8>) -> Image {
    let mut image = Image::new(
        Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    image.sampler = ImageSampler::nearest();
    image
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn models_have_no_nan() {
        let p = palm(&mut Rng::new(1));
        assert!(p.leaves.count_vertices() > 100);
        // Одна NaN-вершина ломает рамку меша, и он пропадает целиком.
        for mesh in [
            &p.trunk,
            &p.leaves,
            &bush(&mut Rng::new(3)),
            &rock(&mut Rng::new(4), RockShape::Jagged, RockColor::Mossy).mesh,
            &rock(&mut Rng::new(5), RockShape::Shard, RockColor::Gray).mesh,
            &rock(&mut Rng::new(6), RockShape::Block, RockColor::Basalt).mesh,
        ] {
            let Some(VertexAttributeValues::Float32x3(pos)) =
                mesh.attribute(Mesh::ATTRIBUTE_POSITION)
            else {
                panic!("нет позиций");
            };
            assert!(pos.iter().flatten().all(|v| v.is_finite()));
        }
    }
}
