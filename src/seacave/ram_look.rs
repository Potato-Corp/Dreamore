//! Вид рыбы-тарана и её гнезда (гладкие модели, без вокселей) и следы в воде:
//! пузыри, кольцо от рывка, муть от удара о стену, ударная волна от гибели.
//! Рыба гнётся волной от головы к хвосту и машет грудными плавниками: вершины меша
//! пересчитываются каждый кадр (`FishRig`), у каждой рыбы свой меш.

use bevy::asset::RenderAssetUsages;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

type Rgb = [f32; 3];

pub const BEIGE: Rgb = [0.86, 0.76, 0.60];
pub const BELLY: Rgb = [0.96, 0.91, 0.80];
pub const RED: Rgb = [0.78, 0.20, 0.14];
pub const DARK_RED: Rgb = [0.48, 0.10, 0.08];
const EYE: Rgb = [0.04, 0.03, 0.03];
const IRIS: Rgb = [0.98, 0.82, 0.40];
pub const NEST_RED: Rgb = [0.80, 0.22, 0.10];
pub const NEST_ORANGE: Rgb = [1.0, 0.56, 0.18];

/// Радиус кольца гнезда и длина лепестка, м.
pub const NEST_R: f32 = 0.5;
/// Во сколько раз гнездо больше своей модели: рыба с тараном (~1,8 м) лежит в нём целиком.
pub const NEST_SCALE: f32 = 2.2;
pub const PETAL_LEN: f32 = 0.92;

/// Части рыбы: тело и хвост гнутся волной, плавники ещё и машут.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    Body,
    FinL,
    FinR,
}

#[derive(Default)]
struct Build {
    pos: Vec<Vec3>,
    col: Vec<[f32; 4]>,
    part: Vec<Part>,
    idx: Vec<u32>,
}

fn lin(c: Rgb) -> [f32; 4] {
    let l = Color::srgb(c[0], c[1], c[2]).to_linear();
    [l.red, l.green, l.blue, 1.0]
}

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

impl Build {
    /// Сетка `nu`×`nv` вершин из функции (u, v) → (точка, цвет), треугольники между соседями.
    fn grid(&mut self, nu: usize, nv: usize, part: Part, wrap_v: bool, f: impl Fn(f32, f32) -> (Vec3, Rgb)) {
        let base = self.pos.len() as u32;
        let cols = if wrap_v { nv } else { nv + 1 };
        for i in 0..=nu {
            for j in 0..cols {
                let (p, c) = f(i as f32 / nu as f32, j as f32 / nv as f32);
                self.pos.push(p);
                self.col.push(lin(c));
                self.part.push(part);
            }
        }
        for i in 0..nu as u32 {
            for j in 0..nv as u32 {
                let j1 = if wrap_v { (j + 1) % nv as u32 } else { j + 1 };
                let a = base + i * cols as u32 + j;
                let b = base + i * cols as u32 + j1;
                let c = base + (i + 1) * cols as u32 + j;
                let d = base + (i + 1) * cols as u32 + j1;
                self.idx.extend_from_slice(&[a, c, b, b, c, d]);
            }
        }
    }

    fn mesh(&self) -> Mesh {
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.pos.iter().map(|p| p.to_array()).collect::<Vec<_>>())
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.col.clone())
            .with_inserted_indices(Indices::U32(self.idx.clone()))
            .with_computed_smooth_normals()
    }
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Тело: от носа (z = −0,62) до хвостового стебля (z = 0,45). Полуширина и полувысота по длине.
const Z0: f32 = -0.62;
const Z1: f32 = 0.45;
const PROFILE: [(f32, f32, f32); 8] =
    [(0.0, 0.0, 0.0), (0.03, 0.10, 0.12), (0.10, 0.17, 0.21), (0.28, 0.21, 0.27), (0.50, 0.195, 0.245), (0.72, 0.13, 0.16), (0.90, 0.07, 0.085), (1.0, 0.045, 0.06)];

/// Таран по длине: (z, радиус). Начало утоплено в голову, конец закрывает площадку.
const RAM: [(f32, f32); 13] = [
    (-0.42, 0.10),
    (-0.60, 0.092),
    (-0.665, 0.108),
    (-0.71, 0.088),
    (-0.75, 0.086),
    (-0.79, 0.104),
    (-0.83, 0.092),
    (-0.88, 0.13),
    (-0.92, 0.165),
    (-0.96, 0.175),
    (-0.99, 0.155),
    (-1.01, 0.10),
    (-1.02, 0.0),
];
/// Таран чуть выше оси тела: продолжает линию лба.
const RAM_Y: f32 = 0.03;
/// Где кончается таран (нос рыбы), м от центра.
pub const RAM_TIP: f32 = 1.02;
const BONE: Rgb = [0.90, 0.84, 0.70];

fn profile(t: f32) -> (f32, f32) {
    for w in PROFILE.windows(2) {
        let ((t0, w0, h0), (t1, w1, h1)) = (w[0], w[1]);
        if t <= t1 {
            let k = (t - t0) / (t1 - t0);
            // Нос круглый (корень), дальше плавно.
            let k = if t0 == 0.0 { k.sqrt() } else { smooth(k) };
            return (w0 + (w1 - w0) * k, h0 + (h1 - h0) * k);
        }
    }
    (PROFILE[7].1, PROFILE[7].2)
}

fn body_point(t: f32, a: f32) -> Vec3 {
    let (w, h) = profile(t);
    let s = a.sin();
    // Брюхо чуть площе спины.
    let y = h * s * if s < 0.0 { 0.85 } else { 1.0 };
    Vec3::new(w * a.cos(), y, Z0 + (Z1 - Z0) * t)
}

/// Хранит части меша рыбы для анимации.
#[derive(Clone)]
pub struct FishShape {
    base: Vec<Vec3>,
    part: Vec<Part>,
    /// Где плавники крепятся к телу (левый, правый).
    fin_root: [Vec3; 2],
    pub mesh: Mesh,
}

pub fn fish_shape() -> FishShape {
    let mut b = Build::default();
    // Тело: красная таранная плита на лбу, полосы на спине, светлое брюхо.
    b.grid(26, 18, Part::Body, true, |t, v| {
        let a = v * std::f32::consts::TAU;
        let p = body_point(t, a);
        let up = a.sin();
        let stripe = ((t * 7.0).fract() < 0.38 && (0.22..0.85).contains(&t)) as u8 as f32 * smooth((up - 0.25) / 0.3);
        let mut c = mix(BEIGE, BELLY, smooth((-up - 0.2) / 0.4));
        c = mix(c, RED, stripe);
        // Плита на лбу: тёмно-красная с красными бугорками.
        let plate = smooth((0.15 - t) / 0.05) * smooth((up + 0.55) / 0.3);
        let bump = (((a * 5.0).sin() * (t * 60.0).sin()) > 0.3) as u8 as f32;
        c = mix(c, mix(DARK_RED, RED, bump), plate);
        (p, c)
    });
    // Таран: костяной стержень из лба с двумя кольцами-обручами, на конце тяжёлая плоская
    // «наковальня» в тёмно-красных рубцах. Гладкое тело вращения, вершины по таблице (z, r).
    b.grid((RAM.len() - 1) * 3, 16, Part::Body, true, |u, v| {
        let f = u * (RAM.len() - 1) as f32;
        let i = (f.floor() as usize).min(RAM.len() - 2);
        let k = smooth(f - i as f32);
        let (z0, r0) = RAM[i];
        let (z1, r1) = RAM[i + 1];
        let (z, r) = (z0 + (z1 - z0) * k, r0 + (r1 - r0) * k);
        let a = v * std::f32::consts::TAU;
        let p = Vec3::new(r * a.cos(), RAM_Y + r * 1.1 * a.sin(), z);
        // Обручи и площадка красные, стержень костяной; на площадке бугры-рубцы.
        let ring = [-0.665, -0.79].iter().map(|c| smooth(1.0 - (z - c).abs() / 0.03)).fold(0.0, f32::max);
        let cap = smooth((-0.86 - z) / 0.06);
        let scar = (((a * 4.0).sin() * (r * 70.0).sin()) > 0.45) as u8 as f32;
        let mut c = mix(BONE, BELLY, smooth((-a.sin() - 0.3) / 0.5));
        c = mix(c, RED, ring);
        c = mix(c, mix(RED, DARK_RED, scar), cap);
        (p, c)
    });
    // Хвост вилкой: середина короче, лопасти длиннее, к краю красный.
    b.grid(8, 10, Part::Body, false, |u, v| {
        let v = v * 2.0 - 1.0;
        let z = Z1 - 0.03 + u * 0.36 * (0.5 + 0.5 * v.abs().powf(0.8));
        let y = v * (0.05 + 0.27 * u);
        let edge = smooth((u - 0.6) / 0.3).max(smooth((v.abs() - 0.75) / 0.2));
        (Vec3::new(0.0, y, z), mix(BEIGE, RED, edge))
    });
    // Спинной плавник парусом.
    b.grid(10, 4, Part::Body, false, |u, v| {
        let t = 0.30 + u * 0.42;
        let (_, h) = profile(t);
        let top = 0.15 * (std::f32::consts::PI * u).sin() * (1.0 - 0.35 * u);
        let p = Vec3::new(0.0, h - 0.02 + v * top, Z0 + (Z1 - Z0) * t + v * 0.05);
        (p, mix(BEIGE, RED, smooth((v - 0.5) / 0.4)))
    });
    // Грудные плавники: лист назад и вбок.
    let t = 0.27;
    let (w, h) = profile(t);
    let root_z = Z0 + (Z1 - Z0) * t;
    let mut roots = [Vec3::ZERO; 2];
    for (k, side) in [(0, -1.0f32), (1, 1.0)] {
        let root = Vec3::new(side * w * 0.92, -h * 0.35, root_z);
        roots[k] = root;
        let part = if side < 0.0 { Part::FinL } else { Part::FinR };
        b.grid(6, 4, part, false, move |u, v| {
            let width = 0.07 * (std::f32::consts::PI * u.powf(0.7)).sin() + 0.01;
            let along = Vec3::new(side * 0.55, -0.35, 0.75).normalize() * (u * 0.24);
            let across = Vec3::new(0.0, 1.0, -0.4).normalize() * ((v - 0.5) * 2.0 * width);
            (root + along + across, mix(BEIGE, RED, smooth((u - 0.55) / 0.35)))
        });
    }
    // Глаза: шарики, тёмный зрачок наружу, золотистая радужка.
    for side in [-1.0f32, 1.0] {
        let t = 0.11;
        let (w, h) = profile(t);
        let c = Vec3::new(side * w * 0.88, h * 0.28, Z0 + (Z1 - Z0) * t);
        let out = Vec3::new(side, 0.15, -0.35).normalize();
        b.grid(8, 10, Part::Body, true, move |u, v| {
            let th = u * std::f32::consts::PI;
            let ph = v * std::f32::consts::TAU;
            let d = Vec3::new(th.sin() * ph.cos(), th.cos(), th.sin() * ph.sin());
            let k = d.dot(out);
            let col = if k > 0.82 { EYE } else if k > 0.45 { IRIS } else { BEIGE };
            (c + d * 0.042, col)
        });
    }
    let mesh = b.mesh();
    FishShape { base: b.pos, part: b.part, fin_root: roots, mesh }
}

/// Как сейчас гнётся рыба.
#[derive(Clone, Copy, Default)]
pub struct Pose {
    /// Фаза волны, рад.
    pub phase: f32,
    /// Размах волны на хвосте, м.
    pub amp: f32,
    /// Взмах плавников, рад.
    pub flap: f32,
}

/// Новые точки рыбы: волна по телу (голова почти стоит, хвост ходит сильнее всего),
/// плавники поворачиваются у корня.
pub fn bend(shape: &FishShape, pose: Pose) -> Vec<[f32; 3]> {
    let wave = |z: f32| {
        let env = smooth((z + 0.3) / 1.0).powf(1.3);
        pose.amp * env * (6.0 * z - pose.phase).sin() - pose.amp * 0.12 * pose.phase.sin()
    };
    shape
        .base
        .iter()
        .zip(&shape.part)
        .map(|(p, part)| {
            let mut q = *p;
            match part {
                Part::Body => {}
                Part::FinL | Part::FinR => {
                    let (root, s) = if *part == Part::FinL { (shape.fin_root[0], -1.0) } else { (shape.fin_root[1], 1.0) };
                    q = root + Quat::from_rotation_z(s * pose.flap) * (q - root);
                }
            }
            q.x += wave(q.z);
            q.to_array()
        })
        .collect()
}

/// Меш рыбы на экране и её форма: каждый кадр вершины из `bend`.
#[derive(Component)]
pub struct FishRig {
    pub shape: std::sync::Arc<FishShape>,
    pub mesh: Handle<Mesh>,
}

pub fn apply_pose(meshes: &mut Assets<Mesh>, rig: &FishRig, pose: Pose) {
    if let Some(mut m) = meshes.get_mut(&rig.mesh) {
        m.insert_attribute(Mesh::ATTRIBUTE_POSITION, bend(&rig.shape, pose));
        m.compute_smooth_normals();
    }
}

// ---------- Гнездо ----------

/// Чаша: бугристое кольцо, внутри ямка.
pub fn bowl_mesh() -> Mesh {
    let mut b = Build::default();
    const PROF: [(f32, f32); 7] = [(0.0, 0.04), (0.25, 0.05), (0.42, 0.12), (0.52, 0.19), (0.62, 0.17), (0.72, 0.07), (0.78, 0.0)];
    b.grid(6, 32, Part::Body, true, |u, v| {
        let i = ((u * 6.0).round() as usize).min(6);
        let (r, y) = PROF[i];
        let a = v * std::f32::consts::TAU;
        let bump = if (2..=5).contains(&i) { 0.025 * (a * 7.0).sin() * (a * 3.0 + 1.0).cos() } else { 0.0 };
        let p = Vec3::new(a.sin() * r, y + bump, a.cos() * r);
        let glow = (((a * 5.0).sin() + (r * 9.0).cos()) * 0.5 + 0.5).powf(2.0);
        (p, mix(mix(DARK_RED, NEST_RED, smooth(r / 0.5)), NEST_ORANGE, glow * 0.6))
    });
    b.mesh()
}

/// Трубка по ломаной `pts` (радиус от `r0` к `r1`, цвет от `c0` к `c1`).
fn tube_path(b: &mut Build, pts: &[Vec3], r0: f32, r1: f32, c0: Rgb, c1: Rgb) {
    let n = pts.len() - 1;
    b.grid(n, 8, Part::Body, true, |u, v| {
        let i = ((u * n as f32).round() as usize).min(n);
        let p = pts[i];
        let ax = (pts[(i + 1).min(n)] - pts[i.saturating_sub(1)]).normalize_or(Vec3::Y);
        let side = if ax.y.abs() > 0.9 { Vec3::X } else { Vec3::Y }.cross(ax).normalize();
        let up = ax.cross(side);
        let a = v * std::f32::consts::TAU;
        let r = r0 + (r1 - r0) * u;
        (p + (side * a.cos() + up * a.sin()) * r, mix(c0, c1, u))
    });
}

/// Сплюснутый бугристый камешек.
fn pebble(b: &mut Build, c: Vec3, size: Vec3, turn: f32, col: Rgb, seed: f32) {
    let rot = Quat::from_rotation_y(turn);
    b.grid(6, 10, Part::Body, true, |u, v| {
        let lat = (u - 0.5) * std::f32::consts::PI;
        let lon = v * std::f32::consts::TAU;
        let bump = 1.0 + 0.12 * (lon * 3.0 + seed).sin() * (lat * 2.0 + seed * 0.7).cos();
        let d = Vec3::new(lat.cos() * lon.cos(), lat.sin(), lat.cos() * lon.sin()) * size * bump;
        let shade = 0.8 + 0.25 * (u - 0.3).max(0.0);
        (c + rot * d, col.map(|x| (x * shade).min(1.0)))
    });
}

/// Створка ракушки: веер с рёбрышками, выпуклый.
fn shell(b: &mut Build, c: Vec3, r: f32, turn: f32, tilt: f32, col: Rgb) {
    let rot = Quat::from_rotation_y(turn) * Quat::from_rotation_x(tilt);
    b.grid(5, 12, Part::Body, false, |u, v| {
        let a = (v - 0.5) * 2.4;
        let rib = 1.0 + 0.06 * (v * 9.0 * std::f32::consts::TAU).cos();
        let d = Vec3::new(a.sin() * u * r, (1.0 - u * u) * r * 0.35 * rib, a.cos() * u * r);
        (c + rot * d, mix(col, BELLY, (1.0 - u) * 0.6))
    });
}

/// Лента водоросли: из точки вверх, волной.
fn ribbon(b: &mut Build, base: Vec3, len: f32, turn: f32, col: Rgb, phase: f32) {
    let rot = Quat::from_rotation_y(turn);
    b.grid(8, 2, Part::Body, false, |u, v| {
        let w = 0.05 * (1.0 - u * 0.6);
        let sway = (u * 5.0 + phase).sin() * 0.08 * u;
        let p = Vec3::new((v - 0.5) * 2.0 * w + sway, u * len, sway * 0.5 + 0.12 * u * u);
        (base + rot * p, mix(col, col.map(|x| x * 1.35), u))
    });
}

/// Гнездо рыбы-тарана из многих частей (второй отзыв: «одна фигура»): плетёный обод
/// из веток и стеблей, камешки вокруг, створки ракушек, обглоданные косточки, ленты
/// водорослей и кладка яиц на краю чаши. В осях гнезда (радиус чаши `NEST_R`).
pub fn nest_parts_mesh(seed: u64) -> Mesh {
    let mut b = Build::default();
    let mut r = super::plan::Rng::new(seed ^ 0x4E57);
    let tau = std::f32::consts::TAU;
    const TWIG: Rgb = [0.66, 0.50, 0.33];
    const ALGAE: Rgb = [0.55, 0.24, 0.14];
    // Обод: ветки дугами вокруг чаши, внахлёст, то выше, то ниже.
    for k in 0..12 {
        let a0 = k as f32 / 12.0 * tau + r.range(-0.2, 0.2);
        let span = r.range(0.9, 1.5);
        let rad = NEST_R * r.range(0.95, 1.25);
        let h = r.range(0.06, 0.2);
        let ph = r.range(0.0, tau);
        let pts: Vec<Vec3> = (0..=8)
            .map(|i| {
                let t = i as f32 / 8.0;
                let a = a0 + span * t;
                Vec3::new(a.sin() * rad, h + 0.05 * (t * 9.0 + ph).sin(), a.cos() * rad)
            })
            .collect();
        let c = if k % 3 == 0 { ALGAE } else { TWIG };
        tube_path(&mut b, &pts, r.range(0.035, 0.05), 0.02, c, c.map(|x| (x * 1.25).min(1.0)));
    }
    // Торчащие наружу прутья.
    for _ in 0..7 {
        let a = r.range(0.0, tau);
        let from = Vec3::new(a.sin(), 0.0, a.cos()) * NEST_R * 0.9 + Vec3::Y * r.range(0.05, 0.15);
        let out = Vec3::new(a.sin(), r.range(0.1, 0.5), a.cos()).normalize();
        let len = r.range(0.25, 0.45);
        let bendv = Vec3::new(r.range(-0.1, 0.1), r.range(0.0, 0.08), r.range(-0.1, 0.1));
        let pts: Vec<Vec3> = (0..=4).map(|i| {
            let t = i as f32 / 4.0;
            from + out * len * t + bendv * t * t
        }).collect();
        tube_path(&mut b, &pts, 0.026, 0.01, TWIG, TWIG.map(|x| (x * 1.3).min(1.0)));
    }
    // Камешки вокруг основания.
    for _ in 0..14 {
        let a = r.range(0.0, tau);
        let d = NEST_R * r.range(1.15, 1.6);
        let sz = r.range(0.08, 0.14);
        let grey = r.range(0.62, 0.85);
        let col = [grey, grey * 0.93, grey * 0.82];
        pebble(&mut b, Vec3::new(a.sin() * d, sz * 0.4, a.cos() * d), Vec3::new(sz * r.range(1.0, 1.5), sz * 0.6, sz), r.range(0.0, tau), col, r.range(0.0, 9.0));
    }
    // Створки ракушек на ободе и рядом.
    for k in 0..5 {
        let a = r.range(0.0, tau);
        let d = NEST_R * r.range(0.9, 1.4);
        let col = if k % 2 == 0 { [0.92, 0.70, 0.66] } else { [0.95, 0.86, 0.70] };
        shell(&mut b, Vec3::new(a.sin() * d, 0.05 + r.range(0.0, 0.1), a.cos() * d), r.range(0.09, 0.14), r.range(0.0, tau), r.range(-0.5, 0.3), col);
    }
    // Обглоданные косточки: хребет с рёбрышками.
    for _ in 0..2 {
        let a = r.range(0.0, tau);
        let c = Vec3::new(a.sin(), 0.0, a.cos()) * NEST_R * r.range(1.2, 1.5) + Vec3::Y * 0.03;
        let dir = Vec3::new(a.cos(), 0.0, -a.sin());
        let len = r.range(0.25, 0.35);
        tube_path(&mut b, &[c - dir * len * 0.5, c, c + dir * len * 0.5], 0.014, 0.01, BONE, BONE);
        for i in 0..5 {
            let at = c + dir * len * (i as f32 / 4.0 - 0.5) * 0.8;
            for s in [-1.0f32, 1.0] {
                let side = Vec3::Y.cross(dir) * s;
                tube_path(&mut b, &[at, at + side * 0.05 + Vec3::Y * 0.03, at + side * 0.09], 0.007, 0.004, BONE, BONE);
            }
        }
    }
    // Ленты водорослей из обода.
    for _ in 0..6 {
        let a = r.range(0.0, tau);
        let base = Vec3::new(a.sin(), 0.0, a.cos()) * NEST_R * r.range(0.95, 1.2) + Vec3::Y * 0.1;
        ribbon(&mut b, base, r.range(0.35, 0.6), a + r.range(-0.6, 0.6), [0.30, 0.44, 0.22], r.range(0.0, tau));
    }
    // Кладка: блестящие яйца на краю чаши.
    let a = r.range(0.0, tau);
    for k in 0..5 {
        let aa = a + k as f32 * 0.32;
        let c = Vec3::new(aa.sin(), 0.0, aa.cos()) * NEST_R * 0.62 + Vec3::Y * 0.17;
        pebble(&mut b, c, Vec3::new(0.05, 0.065, 0.05), aa, [1.0, 0.80, 0.55], k as f32);
    }
    b.mesh()
}

/// Лепесток: от основания вверх (+Y), внутренняя сторона к −Z, края и кончик загнуты внутрь
/// и светлее.
pub fn petal_mesh() -> Mesh {
    let mut b = Build::default();
    b.grid(10, 6, Part::Body, false, |u, v| {
        let s = v * 2.0 - 1.0;
        let width = 0.2 * (std::f32::consts::PI * u.powf(0.75)).sin() + 0.02;
        let x = s * width;
        let y = u * PETAL_LEN;
        let z = -0.08 * s * s - 0.16 * u * u;
        let c = mix(NEST_RED, NEST_ORANGE, smooth((u - 0.45) / 0.45).max(smooth((s.abs() - 0.6) / 0.35)));
        (Vec3::new(x, y, z), c)
    });
    b.mesh()
}

// ---------- Следы в воде ----------
//
// Как в настоящей воде, а не шариками: всё мягкое — плоские картинки лицом к камере
// с нарисованной кодом текстурой. Пузырь — прозрачный с ярким ободком и бликом, всплывает
// виляя и сплющиваясь, лопается у потолка. Муть — рваное облако ила, медленно расползается.
// Пена — облачко мелких пузырьков от рывка и удара. Крошка — камешки, тонут.

const BUBBLE_TEX: u32 = 32;
const CLOUD_TEX: u32 = 48;

fn tex(n: u32, f: impl Fn(f32, f32) -> [f32; 4]) -> Image {
    let mut data = Vec::with_capacity((n * n * 4) as usize);
    for y in 0..n {
        for x in 0..n {
            // −1..1, y вверх.
            let u = (x as f32 + 0.5) / n as f32 * 2.0 - 1.0;
            let v = 1.0 - (y as f32 + 0.5) / n as f32 * 2.0;
            let c = f(u, v);
            data.extend(c.iter().map(|k| (k.clamp(0.0, 1.0) * 255.0).round() as u8));
        }
    }
    let mut img = Image::new(
        Extent3d { width: n, height: n, depth_or_array_layers: 1 },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    // Сглаженно: вблизи облако растягивается на пол-экрана, ближайший тексел давал квадраты.
    img.sampler = bevy::image::ImageSampler::linear();
    img
}

/// Пузырь: почти прозрачная середина, светлее снизу (преломление), яркий ободок, блик слева сверху.
fn bubble_image() -> Image {
    tex(BUBBLE_TEX, |u, v| {
        let d = (u * u + v * v).sqrt();
        if d > 1.0 {
            return [1.0, 1.0, 1.0, 0.0];
        }
        let rim = smooth((d - 0.62) / 0.3) * (1.0 - smooth((d - 0.93) / 0.07));
        let low = smooth((-v - 0.1) / 0.8) * 0.3;
        let spot = 1.0 - smooth(((u + 0.36).powi(2) + (v - 0.38).powi(2)).sqrt() / 0.2);
        let a = (0.08 + low + rim * 0.85).max(spot);
        [0.85 + 0.15 * spot, 0.95 + 0.05 * spot, 1.0, a]
    })
}

fn hash2(x: i32, y: i32, s: u32) -> f32 {
    hash((x as u32).wrapping_mul(73_856_093) ^ (y as u32).wrapping_mul(19_349_663) ^ s.wrapping_mul(83_492_791))
}

/// Гладкий шум по клеткам, несколько октав.
fn fbm(u: f32, v: f32, s: u32) -> f32 {
    let mut sum = 0.0;
    let mut amp = 0.5;
    let mut f = 2.5;
    for o in 0..4 {
        let (x, y) = (u * f + 17.0, v * f + 31.0);
        let (ix, iy) = (x.floor() as i32, y.floor() as i32);
        let (fx, fy) = (smooth(x - ix as f32), smooth(y - iy as f32));
        let so = s + o * 101;
        let a = hash2(ix, iy, so) + (hash2(ix + 1, iy, so) - hash2(ix, iy, so)) * fx;
        let b = hash2(ix, iy + 1, so) + (hash2(ix + 1, iy + 1, so) - hash2(ix, iy + 1, so)) * fx;
        sum += amp * (a + (b - a) * fy);
        amp *= 0.5;
        f *= 2.0;
    }
    sum / 0.9375
}

/// Облако ила: рваные клочья, плотнее к середине, края растрёпаны шумом.
fn silt_image(s: u32) -> Image {
    tex(CLOUD_TEX, |u, v| {
        let d = (u * u + v * v).sqrt();
        let n = fbm(u, v, s);
        let fall = (1.0 - smooth((d - 0.15 + (n - 0.5) * 0.7) / 0.75)).max(0.0);
        let a = smooth((n - 0.32) / 0.45) * fall;
        // Светлые гребни и тёмные провалы: облако объёмное.
        let shade = 0.8 + 0.35 * (n - 0.5);
        [shade, shade, shade, a * 0.9]
    })
}

/// Пена: облачко мелких пузырьков-колечек и белёсая дымка между ними.
fn foam_image() -> Image {
    let dots: Vec<(f32, f32, f32)> = (0..70)
        .map(|i| {
            let a = hash(i * 3 + 1) * std::f32::consts::TAU;
            let r = hash(i * 3 + 2).powf(0.7) * 0.85;
            (r * a.cos(), r * a.sin(), 0.035 + 0.06 * hash(i * 3 + 3).powi(2))
        })
        .collect();
    tex(CLOUD_TEX, |u, v| {
        let d = (u * u + v * v).sqrt();
        let haze = (1.0 - smooth(d / 0.95)) * (0.25 + 0.3 * fbm(u, v, 7)) * 0.7;
        let mut dot = 0.0f32;
        for &(x, y, r) in &dots {
            let k = ((u - x).powi(2) + (v - y).powi(2)).sqrt() / r;
            if k < 1.0 {
                // Колечко с плотной серединкой у самых мелких.
                let core = if r < 0.05 { 0.6 * (1.0 - k) } else { 0.0 };
                dot = dot.max(smooth((k - 0.45) / 0.35) * (1.0 - smooth((k - 0.85) / 0.15)) + core);
            }
        }
        [0.92, 0.97, 1.0, haze.max(dot * 0.95)]
    })
}

#[derive(Resource)]
pub struct FxAssets {
    quad: Handle<Mesh>,
    bubble: Handle<StandardMaterial>,
    silt: [Handle<Image>; 3],
    foam: Handle<Image>,
    grit: Handle<StandardMaterial>,
    pub chunk: Handle<Mesh>,
}

pub fn fx_assets(meshes: &mut Assets<Mesh>, mats: &mut Assets<StandardMaterial>, images: &mut Assets<Image>) -> FxAssets {
    let bubble = images.add(bubble_image());
    FxAssets {
        quad: meshes.add(Rectangle::new(1.0, 1.0)),
        bubble: mats.add(StandardMaterial {
            base_color: Color::srgba(0.80, 0.93, 1.0, 0.9),
            base_color_texture: Some(bubble),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            cull_mode: None,
            ..default()
        }),
        silt: [silt_image(11), silt_image(23), silt_image(37)].map(|i| images.add(i)),
        foam: images.add(foam_image()),
        grit: mats.add(StandardMaterial { base_color: Color::srgb(0.30, 0.26, 0.22), perceptual_roughness: 0.9, ..default() }),
        chunk: meshes.add(Sphere::new(1.0).mesh().ico(1).unwrap()),
    }
}

#[derive(Clone, Copy, PartialEq)]
enum FxKind {
    /// Всплывает, виляя и сплющиваясь, лопается у потолка.
    Bubble,
    /// Облако ила: расползается, поворачивается и тает.
    Silt,
    /// Облачко пены: быстро раздувается и тает.
    Foam,
    /// Каменная крошка: тонет.
    Grit,
    /// Вспышка света при гибели.
    Flash,
}

#[derive(Component)]
pub struct Fx {
    vel: Vec3,
    age: f32,
    life: f32,
    size: f32,
    kind: FxKind,
    phase: f32,
    alpha: f32,
    /// Поворот картинки и его скорость, рад и рад/с.
    roll: f32,
    spin: f32,
}

impl Fx {
    fn new(kind: FxKind, vel: Vec3, life: f32, size: f32, alpha: f32, k: u32) -> Self {
        Fx { vel, age: 0.0, life, size, kind, phase: hash(k + 11) * 6.0, alpha, roll: hash(k + 13) * 6.3, spin: (hash(k + 17) - 0.5) * 0.8 }
    }
}

/// Случайное число 0..1 из счётчика (для разброса без генератора).
fn hash(k: u32) -> f32 {
    let mut h = k.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    (h & 0xFFFF) as f32 / 65535.0
}

fn rand_dir(k: u32) -> Vec3 {
    let a = hash(k) * std::f32::consts::TAU;
    let y = hash(k + 7) * 2.0 - 1.0;
    let r = (1.0 - y * y).sqrt();
    Vec3::new(r * a.cos(), y, r * a.sin())
}

/// Генератор следов: счётчик для разброса.
#[derive(Resource, Default)]
pub struct FxSeed(pub u32);

pub struct Spawner<'a, 'w, 's> {
    pub commands: &'a mut Commands<'w, 's>,
    pub a: &'a FxAssets,
    pub mats: &'a mut Assets<StandardMaterial>,
    pub seed: &'a mut FxSeed,
}

impl Spawner<'_, '_, '_> {
    fn next(&mut self) -> u32 {
        self.seed.0 = self.seed.0.wrapping_add(13);
        self.seed.0
    }

    /// Своя картинка-облако со своей прозрачностью (тает отдельно от других).
    fn cloud(&mut self, fx: Fx, at: Vec3, tex: Handle<Image>, color: Color, lit: bool) {
        let mat = self.mats.add(StandardMaterial {
            base_color: color.with_alpha(fx.alpha),
            base_color_texture: Some(tex),
            alpha_mode: AlphaMode::Blend,
            unlit: !lit,
            perceptual_roughness: 1.0,
            reflectance: 0.0,
            cull_mode: None,
            double_sided: true,
            ..default()
        });
        let s = fx.size;
        self.commands.spawn((fx, Mesh3d(self.a.quad.clone()), MeshMaterial3d(mat), Transform::from_translation(at).with_scale(Vec3::splat(s)), NotShadowCaster, bevy::light::NotShadowReceiver));
    }

    pub fn bubbles(&mut self, at: Vec3, n: usize, spread: f32, speed: f32, push: Vec3) {
        for _ in 0..n {
            let k = self.next();
            let d = rand_dir(k);
            // Больше мелких, редко крупный.
            let size = 0.03 + 0.09 * hash(k + 3).powi(3);
            self.commands.spawn((
                Fx::new(FxKind::Bubble, d * speed * (0.3 + hash(k + 5)) + push, 1.5 + 2.0 * hash(k + 9), size, 1.0, k),
                Mesh3d(self.a.quad.clone()),
                MeshMaterial3d(self.a.bubble.clone()),
                Transform::from_translation(at + d * spread * hash(k + 1)).with_scale(Vec3::splat(size)),
                NotShadowCaster,
                bevy::light::NotShadowReceiver,
            ));
        }
    }

    /// Ил поднялся: `away` — куда в основном отбрасывает.
    pub fn silt(&mut self, at: Vec3, n: usize, away: Vec3, size: f32) {
        for _ in 0..n {
            let k = self.next();
            let d = (rand_dir(k) * 0.8 + away).normalize_or(Vec3::Y);
            let s = size * (0.6 + 0.8 * hash(k + 2));
            let fx = Fx::new(FxKind::Silt, d * (0.5 + 1.4 * hash(k + 4)), 3.0 + 2.5 * hash(k + 6), s, 0.95, k);
            let tex = self.a.silt[(k as usize / 13) % 3].clone();
            let tone = 0.85 + 0.25 * hash(k + 8);
            // Неосвещённое (у освещённых прозрачных картинок край текстуры пропадал — квадраты),
            // цвет приглушён под свет тоннелей.
            self.cloud(fx, at + d * 0.15 * s, tex, Color::srgb(0.66 * tone, 0.60 * tone, 0.48 * tone), false);
        }
    }

    /// Облачко пены (мелкие пузырьки) размером `size`, сносится по `drift`.
    pub fn foam(&mut self, at: Vec3, size: f32, drift: Vec3) {
        let k = self.next();
        let fx = Fx::new(FxKind::Foam, drift, 0.9 + 0.5 * hash(k + 3), size, 0.85, k);
        let tex = self.a.foam.clone();
        self.cloud(fx, at, tex, Color::srgb(0.85, 0.95, 1.0), false);
    }

    /// Каменная крошка от удара о стену.
    pub fn grit(&mut self, at: Vec3, n: usize, away: Vec3) {
        for _ in 0..n {
            let k = self.next();
            let d = (rand_dir(k) + away * 1.2).normalize_or(Vec3::Y);
            let size = 0.015 + 0.03 * hash(k + 2);
            self.commands.spawn((
                Fx::new(FxKind::Grit, d * (1.5 + 2.5 * hash(k + 4)), 2.0 + hash(k + 6), size, 1.0, k),
                Mesh3d(self.a.chunk.clone()),
                MeshMaterial3d(self.a.grit.clone()),
                Transform::from_translation(at + d * 0.1).with_scale(Vec3::new(size, size * 0.7, size * 1.2)),
                NotShadowCaster,
            ));
        }
    }

    pub fn flash(&mut self, at: Vec3) {
        let k = self.next();
        self.commands.spawn((
            Fx::new(FxKind::Flash, Vec3::ZERO, 0.6, 1.0, 1.0, k),
            PointLight { color: Color::srgb(1.0, 0.75, 0.5), intensity: 600_000.0, range: 12.0, shadow_maps_enabled: false, ..default() },
            Transform::from_translation(at),
        ));
    }

    /// След в броске: цепочка мелких пузырьков остаётся висеть позади, изредка пена.
    pub fn trail(&mut self, tail: Vec3, dir: Vec3) {
        self.bubbles(tail, 2, 0.12, 0.25, -dir * 0.3);
        if hash(self.next()) < 0.25 {
            self.foam(tail - dir * 0.2, 0.25, -dir * 0.4);
        }
    }

    /// Рывок: пена и пузыри из-под хвоста, немного мути.
    pub fn dash(&mut self, tail: Vec3, dir: Vec3) {
        self.foam(tail, 0.6, -dir * 1.2);
        self.bubbles(tail, 18, 0.25, 1.2, -dir * 1.8);
        self.silt(tail - Vec3::Y * 0.3, 2, -dir * 0.6, 0.6);
    }

    /// Попала в игрока.
    pub fn hit(&mut self, at: Vec3, dir: Vec3) {
        self.foam(at, 0.9, dir * 0.8);
        self.foam(at + dir * 0.3, 0.6, dir * 1.4);
        self.bubbles(at, 26, 0.3, 2.0, dir * 0.8);
    }

    /// Ударилась о стену: ил клубами вдоль стены, крошка, пена, пузыри.
    pub fn bump(&mut self, nose: Vec3, dir: Vec3) {
        self.silt(nose - dir * 0.2, 8, -dir * 0.7, 1.0);
        self.grit(nose, 10, -dir);
        self.foam(nose - dir * 0.2, 0.7, -dir * 0.5);
        self.bubbles(nose, 14, 0.3, 1.5, -dir);
    }

    /// Разбилась: вспышка, большое облако ила, пена, крошка, много пузырей.
    pub fn crash(&mut self, at: Vec3, dir: Vec3) {
        self.flash(at);
        self.foam(at, 1.4, -dir * 0.6);
        self.foam(at - dir * 0.4, 1.0, Vec3::Y * 0.5);
        self.silt(at - dir * 0.3, 14, -dir * 0.6, 1.4);
        self.grit(at, 18, -dir);
        self.bubbles(at, 50, 0.5, 3.0, Vec3::ZERO);
    }
}

/// Картинки смотрят в камеру; пузыри всплывают и лопаются, ил расползается и тает,
/// крошка тонет, вспышка гаснет.
pub fn update_fx(
    mut commands: Commands,
    time: Res<Time>,
    cam: Query<&GlobalTransform, With<crate::player::PlayerCamera>>,
    mut q: Query<(Entity, &mut Fx, &mut Transform, Option<&MeshMaterial3d<StandardMaterial>>, Option<&mut PointLight>)>,
    mut mats: ResMut<Assets<StandardMaterial>>,
) {
    let dt = time.delta_secs().min(0.05);
    let (face, eye) = cam.single().map(|c| (c.compute_transform().rotation, c.translation())).unwrap_or_default();
    for (e, mut f, mut tf, mat, light) in &mut q {
        f.age += dt;
        let k = (f.age / f.life).clamp(0.0, 1.0);
        let gone = k >= 1.0 || (f.kind == FxKind::Bubble && super::solid(tf.translation + Vec3::Y * f.size * 0.5));
        if gone {
            if let Some(m) = mat
                && matches!(f.kind, FxKind::Silt | FxKind::Foam)
            {
                mats.remove(&m.0);
            }
            commands.entity(e).despawn();
            continue;
        }
        let fade = |mats: &mut Assets<StandardMaterial>, a: f32| {
            if let Some(m) = mat
                && let Some(mut m) = mats.get_mut(&m.0)
            {
                m.base_color.set_alpha(a);
            }
        };
        f.roll += f.spin * dt;
        let roll = f.roll;
        // У самого лица облака растворяются, пузыри исчезают: не закрывают экран.
        let near = smooth((tf.translation.distance(eye) - 0.4) / 1.4);
        match f.kind {
            FxKind::Bubble => {
                // Всплытие быстрее у крупных, виляние по спирали, сплющивание в такт.
                let lift = 1.6 + 14.0 * f.size;
                f.vel = f.vel * (1.0 - 3.0 * dt) + Vec3::Y * lift * dt;
                let w = f.age * (7.0 + 30.0 * f.size) + f.phase;
                let wob = Vec3::new(w.sin(), 0.0, (w * 0.8).cos()) * (0.1 + 1.5 * f.size);
                tf.translation += (f.vel + wob) * dt;
                let squash = 0.12 * (w * 1.7).sin();
                let pop = 1.0 - smooth((k - 0.9) / 0.1);
                let close = if tf.translation.distance(eye) < 0.45 { 0.0 } else { 1.0 };
                tf.scale = Vec3::new(1.0 + squash, 1.0 - squash, 1.0) * f.size * pop * close;
                tf.rotation = face;
            }
            FxKind::Silt => {
                f.vel = f.vel * (1.0 - 1.6 * dt) + Vec3::NEG_Y * 0.05 * dt;
                tf.translation += f.vel * dt;
                tf.scale = Vec3::splat(f.size * (1.0 + 1.6 * (1.0 - (1.0 - k).powi(2))));
                tf.rotation = face * Quat::from_rotation_z(roll);
                // Быстро густеет, долго тает.
                fade(&mut mats, f.alpha * near * smooth(k / 0.08) * (1.0 - k).powf(1.3));
            }
            FxKind::Foam => {
                f.vel = f.vel * (1.0 - 2.5 * dt) + Vec3::Y * 0.4 * dt;
                tf.translation += f.vel * dt;
                tf.scale = Vec3::splat(f.size * (0.5 + 1.0 * (1.0 - (1.0 - k).powi(3))));
                tf.rotation = face * Quat::from_rotation_z(roll);
                fade(&mut mats, f.alpha * near * (1.0 - k).powi(2));
            }
            FxKind::Grit => {
                f.vel = f.vel * (1.0 - 2.2 * dt) + Vec3::NEG_Y * 2.5 * dt;
                let next = tf.translation + f.vel * dt;
                if super::solid(next) {
                    f.vel = Vec3::ZERO;
                } else {
                    tf.translation = next;
                }
                let s = f.size * (1.0 - smooth((k - 0.8) / 0.2));
                tf.scale = Vec3::new(s, s * 0.7, s * 1.2);
                tf.rotate_local_x(dt * 6.0 * f.vel.length());
            }
            FxKind::Flash => {
                if let Some(mut l) = light {
                    l.intensity = 600_000.0 * (1.0 - k).powi(2);
                }
            }
        }
    }
}

#[cfg(test)]
mod fx_tests {
    use super::*;

    /// Выгрузить картинки эффектов: `DREAMORE_FX_DUMP=папка cargo test dump_fx -- --ignored`.
    #[test]
    #[ignore]
    fn dump_fx() {
        let dir = std::env::var("DREAMORE_FX_DUMP").unwrap();
        for (name, img) in [("bubble", bubble_image()), ("silt", silt_image(11)), ("foam", foam_image())] {
            let n = img.width();
            let mut out = format!("P7
WIDTH {n}
HEIGHT {n}
DEPTH 4
MAXVAL 255
TUPLTYPE RGB_ALPHA
ENDHDR
").into_bytes();
            out.extend_from_slice(img.data.as_ref().unwrap());
            std::fs::write(format!("{dir}/{name}.pam"), out).unwrap();
        }
    }

    #[test]
    fn effect_pictures_are_soft_and_round() {
        let alpha = |img: &Image, x: u32, y: u32, n: u32| img.data.as_ref().unwrap()[((y * n + x) * 4 + 3) as usize];
        let b = bubble_image();
        let n = BUBBLE_TEX;
        assert_eq!(alpha(&b, 0, 0, n), 0, "угол пузыря должен быть прозрачным");
        assert!(alpha(&b, n / 2, n / 2, n) < 80, "середина пузыря почти прозрачная");
        let s = silt_image(11);
        assert_eq!(alpha(&s, 0, 0, CLOUD_TEX), 0, "у облака ила нет квадратных краёв");
        let f = foam_image();
        assert_eq!(alpha(&f, 0, 0, CLOUD_TEX), 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fish_bends_tail_more_than_head() {
        let s = fish_shape();
        let still = bend(&s, Pose::default());
        let moved = bend(&s, Pose { phase: 1.0, amp: 0.1, flap: 0.0 });
        let mut head = 0.0f32;
        let mut tail = 0.0f32;
        for (i, p) in s.base.iter().enumerate() {
            let dx = (moved[i][0] - still[i][0]).abs();
            if p.z < -0.45 {
                head = head.max(dx);
            }
            if p.z > 0.5 {
                tail = tail.max(dx);
            }
        }
        assert!(tail > 0.05 && head < 0.03, "хвост {tail}, голова {head}");
        assert!(still.iter().all(|p| p.iter().all(|v| v.is_finite())));
    }
}
