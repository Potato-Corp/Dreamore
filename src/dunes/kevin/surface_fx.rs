//! Песок вокруг Кевина: бугор и борозда над ним, извержения, воронки, волны, тень удара
//! (переделано 2026-12-15: без кубиков и плиток, всё гладкое). Летящий песок и пыль — `sand_fx`.
//!
//! - Всё, что лежит на песке, — настоящие сетки в материале рельефа (`TerrainMat`, цвет и UV как
//!   у бархана), поэтому сливаются с ним. Данные рельефа не меняются, края сеток уходят под песок.
//! - Поднятый песок темнее (сырой, из глубины): в полдень песок почти белый, и без этого ничего не видно.
//! - Бугор над головой: купол с комьями; комья стоят на месте, а купол едет сквозь них —
//!   песок вспучивается, а не скользит целиком.
//! - Борозда: вал за бугром по пройденному пути, оседает за `TRAIL_LIFE` с.
//! - Воронка: вал по краю настоящий, а яма — только нормали и тёмный мокрый песок (вглубь рельефа
//!   сетка уйти не может). Заплывает за 20 с.
//! - Волны: кольца-валы по песку; от бугра слабые, от извержения и удара сильные.
//! - Тень у T: мягкое тёмное пятно, растёт с 30 % до 100 % и темнеет, пока Кевин падает;
//!   вокруг T сверху сыплется песок.
//!
//! Сетки обновляются 30 раз в секунду, пока что-то двигается. Рамка отсечения им не нужна
//! (`NoFrustumCulling`): точки двигаются.

use super::attack::Phase;
use super::body::Seg;
use super::model;
use super::sand_fx::{self, Ground, Sand};
use super::tuning as k;
use super::Kevin;
use crate::player::{Player, PlayerCamera};
use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use std::f32::consts::TAU;

/// UV рельефа: столько метров на повтор текстуры (как в world/mod.rs).
const TERRAIN_TEXTURE_METERS: f32 = 2.0;
/// На сколько край сетки уходит под песок, м.
const SINK: f32 = 0.06;
/// Круглые сетки: точек по кругу; колец у воронки, волны и тени.
const SEG: usize = 40;
const CRATER_RINGS: usize = 13;
const WAVE_RINGS: usize = 6;
const SHADOW_RINGS: usize = 8;
/// Точек поперёк борозды.
const TRAIL_ACROSS: usize = 7;

/// Высота купола в доле `MOUND_HEIGHT`: u вдоль (−1 хвост … 1 нос), v поперёк.
pub fn dome(u: f32, v: f32) -> f32 {
    // Нос чуть круче и выше хвоста.
    let u = if u > 0.0 { u * 1.15 } else { u };
    let d = (u * u + v * v).min(1.0);
    (1.0 - d) * (1.0 - d) * (1.0 + 0.5 * d)
}

/// Воронка на расстоянии `r` (доля радиуса), `f` — сколько её осталось (1 … 0):
/// (высота вала в долях, наклон ямы внутрь, яркость песка).
pub fn crater_shape(r: f32, f: f32) -> (f32, f32, f32) {
    let rim = (-((r - 0.74) / 0.15).powi(2)).exp();
    let bowl = if r < 0.70 { (r / 0.70 * std::f32::consts::PI).sin().max(0.0) } else { 0.0 };
    let dark = 0.62 * (1.0 - ((r - 0.15) / 0.60).clamp(0.0, 1.0));
    (rim * f, bowl * f, 1.0 - dark * f)
}

/// Тень удара: размер (доля полного радиуса) и темнота по доле падения.
pub fn shadow_look(fall: f32) -> (f32, f32) {
    let f = fall.clamp(0.0, 1.0);
    (k::SHADOW_START + (1.0 - k::SHADOW_START) * f, 0.35 + 0.5 * f)
}

#[derive(Component, Clone, Copy, PartialEq, Debug)]
enum Part {
    Mound,
    Trail,
    Wave(usize),
    Crater(usize),
    Shadow,
    Grains,
    Dust,
}

/// Волна; `life` 0 — свободное место.
#[derive(Clone, Copy, Default)]
struct Wave {
    age: f32,
    life: f32,
    center: Vec2,
    radius: f32,
    height: f32,
}

/// Воронка; `life` 0 — свободное место.
#[derive(Clone, Copy, Default)]
struct Crater {
    age: f32,
    life: f32,
    radius: f32,
    center: Vec2,
    redraw: f32,
}

#[derive(Clone, Copy)]
struct TrailPoint {
    p: Vec2,
    side: Vec2,
    age: f32,
    /// Здесь вал прерывается: голова выныривала.
    cut: bool,
}

#[derive(Resource, Default)]
struct Wake {
    sand: Sand,
    ground: Ground,
    waves: [Wave; k::WAVES],
    craters: [Crater; k::CRATERS],
    trail: Vec<TrailPoint>,
    cut: bool,
    acc: f32,
    wave_acc: f32,
    grain_acc: f32,
    dust_acc: f32,
    debris_acc: f32,
    /// Голова была под песком в прошлом кадре (для извержения при нырке и выныривании).
    was_under: bool,
    /// Песок с тела: сколько ещё сыплется, с какой силой, накопитель.
    pour: f32,
    pour_strength: f32,
    pour_acc: f32,
    /// Что-то рисовалось: погасить, когда всё кончится.
    busy: bool,
}

/// Треугольники сетки `nu`×`nv` (лицом вверх); `ring` — по u замкнута.
fn grid_mesh(nu: usize, nv: usize, ring: bool) -> Mesh {
    let mut idx = Vec::new();
    let (nu, nv) = (nu as u32, nv as u32);
    for v in 0..nv - 1 {
        for u in 0..if ring { nu } else { nu - 1 } {
            let (a, b) = (v * nu + u, v * nu + (u + 1) % nu);
            let (c, d) = (a + nu, b + nu);
            idx.extend_from_slice(&[a, b, d, a, d, c]);
        }
    }
    let n = (nu * nv) as usize;
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0f32; 3]; n])
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 1.0, 0.0]; n])
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0f32; 2]; n])
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vec![[1.0f32; 4]; n])
        .with_inserted_indices(Indices::U32(idx))
}

/// Точка сетки на песке: место, насколько выше песка, уклон поверх рельефа (куда растёт высота), яркость.
#[derive(Clone, Copy)]
struct Vert {
    p: Vec2,
    h: f32,
    slope: Vec2,
    light: f32,
}

/// Пишет точки на песке в сетку материала рельефа.
fn write_on_sand(m: &mut Mesh, g: &mut Ground, verts: &[Vert]) {
    let n = verts.len();
    let (mut pos, mut nor, mut uv, mut col) = (Vec::with_capacity(n), Vec::with_capacity(n), Vec::with_capacity(n), Vec::with_capacity(n));
    for v in verts {
        pos.push([v.p.x, g.y(v.p) + v.h, v.p.y]);
        let base = g.normal(v.p);
        // Уклон складывается с уклоном бархана.
        let s = Vec2::new(-base.x / base.y, -base.z / base.y) + v.slope;
        nor.push(Vec3::new(-s.x, 1.0, -s.y).normalize().to_array());
        uv.push([v.p.x / TERRAIN_TEXTURE_METERS, v.p.y / TERRAIN_TEXTURE_METERS]);
        let c = g.color(v.p) * v.light;
        col.push([c.x, c.y, c.z, 1.0]);
    }
    m.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
    m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, nor);
    m.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
    m.insert_attribute(Mesh::ATTRIBUTE_COLOR, col);
}

/// Комья песка: 0..1, стоят на месте в мире.
fn lumps(p: Vec2) -> f32 {
    crate::world::terrain::fbm(p.x * 1.1, p.y * 1.1, 2, 733)
}

fn mound_verts(c: Vec2, yaw: f32, out: &mut Vec<Vert>) {
    out.clear();
    let (nx, nz) = k::MOUND_GRID;
    let fwd = Vec2::new(yaw.sin(), yaw.cos());
    let side = fwd.perp();
    let (hl, hw) = (k::MOUND_LEN * 0.5, k::MOUND_WIDTH * 0.5);
    for iz in 0..nz {
        for ix in 0..nx {
            let u = ix as f32 / (nx - 1) as f32 * 2.0 - 1.0;
            let v = 1.0 - iz as f32 / (nz - 1) as f32 * 2.0;
            // Чуть впереди головы — нос бугра над ней.
            let p = c + fwd * (u * hl + 0.8) + side * (v * hw);
            let lump = 0.75 + 0.5 * lumps(p);
            let d = dome(u, v);
            let h = k::MOUND_HEIGHT * d * lump - SINK * (1.0 - d);
            let e = 0.05;
            let du = (dome(u + e, v) - dome(u - e, v)) / (2.0 * e * hl) * k::MOUND_HEIGHT * lump;
            let dv = (dome(u, v + e) - dome(u, v - e)) / (2.0 * e * hw) * k::MOUND_HEIGHT * lump;
            out.push(Vert { p, h, slope: fwd * du + side * dv, light: 1.0 - d.sqrt() * (0.22 + 0.5 * (1.25 - lump)) });
        }
    }
}

fn trail_verts(trail: &[TrailPoint], out: &mut Vec<Vert>) {
    out.clear();
    for i in 0..k::TRAIL_POINTS {
        // Лишние точки сжаты в последнюю.
        let t = trail[i.min(trail.len() - 1)];
        let end = i == 0 || i + 1 >= trail.len() || t.cut || trail.get(i + 1).is_some_and(|n| n.cut);
        let f = (1.0 - t.age / k::TRAIL_LIFE).clamp(0.0, 1.0);
        for j in 0..TRAIL_ACROSS {
            let v = j as f32 / (TRAIL_ACROSS - 1) as f32 * 2.0 - 1.0;
            let p = t.p + t.side * v * k::TRAIL_WIDTH * 0.5;
            let bump = (1.0 - v * v).powi(2);
            let top = if end { 0.0 } else { k::TRAIL_HEIGHT * f * (0.6 + 0.8 * lumps(p)) };
            let slope = t.side * (-4.0 * v * (1.0 - v * v)) * top / (k::TRAIL_WIDTH * 0.5);
            out.push(Vert { p, h: if end { -SINK } else { top * bump - SINK * (1.0 - f * bump) }, slope, light: 1.0 - f * bump * (0.18 + 0.45 * (1.0 - lumps(p))) });
        }
    }
}

fn wave_verts(w: &Wave, out: &mut Vec<Vert>) {
    out.clear();
    let t = (w.age / w.life).clamp(0.0, 1.0);
    let r0 = 1.2 + (w.radius - 1.2) * (1.0 - (1.0 - t) * (1.0 - t));
    let width = 0.9 + 0.9 * t;
    let h = w.height * (1.0 - t).powf(1.3) * (t / 0.08).min(1.0);
    for j in 0..WAVE_RINGS {
        // x поперёк вала, −1..1.
        let x = j as f32 / (WAVE_RINGS - 1) as f32 * 2.0 - 1.0;
        let bump = (1.0 - x * x).powi(2);
        for i in 0..SEG {
            let a = i as f32 / SEG as f32 * TAU;
            let d = Vec2::from_angle(a);
            let wob = 1.0 + 0.05 * (a * 3.0 + w.center.x).sin();
            let p = w.center + d * (r0 * wob + x * width);
            out.push(Vert { p, h: h * bump - SINK * (1.0 - bump), slope: d * (-4.0 * x * (1.0 - x * x)) * h / width, light: 1.0 - 0.35 * bump * (1.0 - t) });
        }
    }
}

fn crater_verts(c: &Crater, out: &mut Vec<Vert>) {
    out.clear();
    let t = (c.age / c.life).clamp(0.0, 1.0);
    let f = (c.age / 0.25).min(1.0) * (1.0 - t).powf(1.2);
    let tall = k::CRATER_RIM * c.radius / k::CRATER_RADIUS;
    for j in 0..CRATER_RINGS {
        let r = (j as f32 / (CRATER_RINGS - 1) as f32).powf(0.85) * 1.12;
        for i in 0..SEG {
            let a = i as f32 / SEG as f32 * TAU;
            let d = Vec2::from_angle(a);
            // Край неровный.
            let edge = 0.93 + 0.09 * (a * 3.0 + c.center.x).sin() * (a * 5.0 + 1.3).cos();
            let p = c.center + d * r * edge * c.radius;
            let (rim, bowl, light) = crater_shape(r, f);
            let e = 0.02;
            let dr = (crater_shape(r + e, f).0 - crater_shape(r - e, f).0) / (2.0 * e * c.radius) * tall;
            // Внутри сетка чуть над песком, снаружи и в конце жизни — под ним.
            let lift = if r < 1.05 { 0.05 * f.sqrt() - SINK * (1.0 - f).powi(6) } else { -SINK };
            let lump = 0.8 + 0.4 * lumps(p);
            out.push(Vert { p, h: rim * tall * lump + lift, slope: d * (dr * lump + bowl * 0.85), light });
        }
    }
}

/// Тень: цвет в материале, прозрачность в цвете вершин.
fn write_shadow(m: &mut Mesh, g: &mut Ground, c: Vec2, radius: f32, dark: f32) {
    let n = SEG * SHADOW_RINGS;
    let (mut pos, mut col) = (Vec::with_capacity(n), Vec::with_capacity(n));
    for j in 0..SHADOW_RINGS {
        let r = j as f32 / (SHADOW_RINGS - 1) as f32;
        for i in 0..SEG {
            let d = Vec2::from_angle(i as f32 / SEG as f32 * TAU);
            let p = c + Vec2::new(d.x * 1.12, d.y) * r * radius;
            pos.push([p.x, g.y(p) + 0.10, p.y]);
            col.push([1.0, 1.0, 1.0, dark * (1.0 - r * r).powf(0.7)]);
        }
    }
    m.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
    m.insert_attribute(Mesh::ATTRIBUTE_COLOR, col);
}

fn spawn(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    terrain_mat: Option<Res<crate::world::TerrainMat>>,
) {
    let Some(terrain_mat) = terrain_mat else {
        return;
    };
    let ground = &terrain_mat.0;
    // Тень не зависит от солнца.
    let shade = mats.add(StandardMaterial { base_color: Color::srgb(0.07, 0.05, 0.04), unlit: true, alpha_mode: AlphaMode::Blend, cull_mode: None, ..default() });
    // Нормаль вверх у обеих сторон (без double_sided): песок в воздухе освещён как бархан.
    // Гораздо темнее песка: он в полдень ярче белого, и пыль его тона на нём не видна, а комья светились.
    let mut soft = |tex: Image, tint: Color| {
        mats.add(StandardMaterial {
            base_color: tint,
            base_color_texture: Some(images.add(tex)),
            alpha_mode: AlphaMode::Blend,
            perceptual_roughness: 1.0,
            reflectance: 0.0,
            cull_mode: None,
            ..default()
        })
    };
    let mut parts = vec![
        (Part::Mound, grid_mesh(k::MOUND_GRID.0, k::MOUND_GRID.1, false), ground.clone()),
        (Part::Trail, grid_mesh(TRAIL_ACROSS, k::TRAIL_POINTS, false), ground.clone()),
        (Part::Shadow, grid_mesh(SEG, SHADOW_RINGS, true), shade),
        (Part::Grains, sand_fx::empty_mesh(), soft(sand_fx::grain_texture(), Color::linear_rgb(0.34, 0.31, 0.28))),
        (Part::Dust, sand_fx::empty_mesh(), soft(sand_fx::dust_texture(), Color::linear_rgb(0.16, 0.17, 0.20))),
    ];
    parts.extend((0..k::WAVES).map(|i| (Part::Wave(i), grid_mesh(SEG, WAVE_RINGS, true), ground.clone())));
    parts.extend((0..k::CRATERS).map(|i| (Part::Crater(i), grid_mesh(SEG, CRATER_RINGS, true), ground.clone())));
    for (part, mesh, mat) in parts {
        commands.spawn((part, Mesh3d(meshes.add(mesh)), MeshMaterial3d(mat), Transform::default(), Visibility::Hidden, NotShadowCaster, NoFrustumCulling));
    }
    commands.insert_resource(Wake { was_under: true, cut: true, ..default() });
}

impl Wake {
    /// Новая волна на место самой старой.
    fn wave(&mut self, center: Vec2, radius: f32, height: f32, life: f32) {
        if let Some(w) = self.waves.iter_mut().max_by(|a, b| (a.age - a.life).total_cmp(&(b.age - b.life))) {
            *w = Wave { age: 0.0, life, center, radius, height };
        }
    }

    /// Голова пересекла песок: извержение, воронка, волна.
    fn cross(&mut self, kevin: &Kevin, at: Vec2, under: bool) {
        let (strength, slam) = match kevin.attack.as_ref().map(|a| a.phase) {
            Some(Phase::Rise) => (k::ERUPT_BREACH, false),
            Some(Phase::Dive) => (k::ERUPT_SLAM, true),
            _ => (k::ERUPT_ARC, under),
        };
        let fwd = kevin.head.dir().xz().normalize_or(Vec2::Y);
        let y = self.ground.y(at);
        self.sand.erupt(Vec3::new(at.x, y, at.y), strength, fwd, slam);
        if under {
            crate::sound::play_at(crate::sound::SfxId::KevinBurrow, kevin.head.pos);
        } else {
            self.pour = k::POUR_SECS;
            self.pour_strength = strength.min(1.2);
        }
        self.cut = true;
        if let Some(c) = self.craters.iter_mut().max_by(|a, b| (a.age - a.life).total_cmp(&(b.age - b.life))) {
            *c = Crater { age: 0.0, life: k::CRATER_LIFE * strength.min(1.0), radius: k::CRATER_RADIUS * strength.sqrt(), center: at, redraw: 0.0 };
        }
        self.wave(at, k::WAVE_ERUPT_RADIUS * strength.sqrt(), k::WAVE_ERUPT_HEIGHT * strength, 1.5);
    }

    /// Песок сыплется с тела там, где оно выходит из песка (сегменты невысоко над землёй).
    fn pour(&mut self, dt: f32, segs: &Query<(&Seg, &GlobalTransform)>) {
        let left = self.pour / k::POUR_SECS;
        self.pour = (self.pour - dt).max(0.0);
        self.pour_acc += dt * k::POUR_RATE * self.pour_strength * left;
        if self.pour_acc < 1.0 {
            return;
        }
        let mut pts: Vec<(Vec3, f32)> = Vec::with_capacity(k::SEGMENTS);
        for (s, g) in segs {
            let c = g.translation();
            let h = c.y - self.ground.y(c.xz());
            if (0.3..14.0).contains(&h) {
                pts.push((c, model::radius(s.0)));
            }
        }
        if pts.is_empty() {
            self.pour_acc = 0.0;
            return;
        }
        let s = &mut self.sand;
        while self.pour_acc >= 1.0 {
            self.pour_acc -= 1.0;
            let (c, r) = pts[((s.rand() * pts.len() as f32) as usize).min(pts.len() - 1)];
            let a = s.rand() * TAU;
            let side = Vec3::new(a.cos(), s.range(-0.5, 0.5), a.sin()).normalize();
            if s.rand() < 0.10 {
                s.puff(c + side * r * 0.8, side * 0.6 - Vec3::Y * 1.5, (1.2, 3.6), 1.5, 0.45, 0.8, 0.0);
            } else {
                // Ручейками: несколько песчинок подряд из одного места.
                let v = side * s.range(0.2, 1.1) - Vec3::Y * 0.5;
                for i in 0..3 {
                    let size = s.range(0.08, 0.24);
                    s.grain(c + side * r * 0.95 - Vec3::Y * i as f32 * 0.22, v, size);
                }
            }
        }
    }

    /// Бугор плывёт: песок осыпается с боков, за ним пыль, борозда и слабые волны.
    fn swim(&mut self, dt: f32, c: Vec2, yaw: f32, speed: f32) {
        let pace = (speed / k::SPEED_TRACKING).clamp(0.3, 1.2);
        let fwd = Vec2::new(yaw.sin(), yaw.cos());
        let side = fwd.perp();
        self.grain_acc += dt * k::WAKE_GRAIN_RATE * pace;
        while self.grain_acc >= 1.0 {
            self.grain_acc -= 1.0;
            let s = &mut self.sand;
            // С носа и боков, как вода от лодки.
            let sign = if s.rand() < 0.5 { -1.0 } else { 1.0 };
            let along = s.range(-0.15, 0.5) * k::MOUND_LEN;
            let p = c + fwd * along + side * sign * k::MOUND_WIDTH * s.range(0.12, 0.42);
            let v = side * sign * s.range(0.8, 2.6) * pace + fwd * s.range(0.5, 2.5);
            let (up, size) = (s.range(1.2, 4.2) * pace, s.range(0.07, 0.20));
            let y = self.ground.y(p) + 0.25;
            self.sand.grain(Vec3::new(p.x, y, p.y), Vec3::new(v.x, up, v.y), size);
        }
        self.dust_acc += dt * k::WAKE_DUST_RATE * pace;
        while self.dust_acc >= 1.0 {
            self.dust_acc -= 1.0;
            let s = &mut self.sand;
            let across = s.range(-0.5, 0.5);
            let p = c - fwd * s.range(0.0, 2.5) + side * across * k::MOUND_WIDTH;
            let v = side * across * 2.0 + fwd;
            let (end, life) = (s.range(2.6, 4.4), s.range(1.3, 2.4));
            let y = self.ground.y(p) + 0.4;
            self.sand.puff(Vec3::new(p.x, y, p.y), Vec3::new(v.x, 0.5, v.y), (1.0, end), life, 0.55, 1.2, 0.0);
        }
        self.wave_acc += dt;
        if self.wave_acc >= k::WAVE_EVERY {
            self.wave_acc = 0.0;
            self.wave(c, k::WAVE_RADIUS, k::WAVE_HEIGHT, k::WAVE_LIFE);
        }
        // Хвост бугра оставляет борозду.
        let p = c - fwd * k::MOUND_LEN * 0.3;
        if self.cut || self.trail.last().is_none_or(|t| t.p.distance(p) > k::TRAIL_STEP) {
            if self.trail.len() >= k::TRAIL_POINTS {
                self.trail.remove(0);
            }
            self.trail.push(TrailPoint { p, side, age: 0.0, cut: self.cut });
            self.cut = false;
        }
    }
}

/// Виден ли след сейчас и где голова.
fn wake_at(kevin: &Kevin, player: Vec3) -> Option<(Vec2, f32)> {
    let h = kevin.head.pos;
    let on = kevin.active && kevin.head_underground() && kevin.head.speed > 1.0 && h.xz().distance(player.xz()) < k::WAKE_RANGE;
    on.then_some((h.xz(), kevin.head.yaw))
}

#[allow(clippy::too_many_arguments)]
fn update(
    time: Res<Time>,
    kevin: Res<Kevin>,
    wake: Option<ResMut<Wake>>,
    player: Query<&Transform, (With<Player>, Without<Part>)>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut parts: Query<(&Part, &Mesh3d, &mut Visibility, &mut Transform)>,
    segs: Query<(&Seg, &GlobalTransform)>,
    mut verts: Local<Vec<Vert>>,
) {
    let (Some(mut wake), Ok(ptf)) = (wake, player.single()) else {
        return;
    };
    let wake = &mut *wake;
    let eye = camera.single().map_or(ptf.translation, |c| c.translation());
    let dt = time.delta_secs() * kevin.time_scale;
    let head = kevin.head.pos;
    let near = kevin.active && head.xz().distance(ptf.translation.xz()) < k::WAKE_RANGE * 2.5;
    // Ни Кевина рядом, ни оставшихся следов — делать нечего.
    if !near && !wake.busy {
        wake.was_under = true;
        return;
    }
    wake.ground.tick(dt);
    let under = head.y < wake.ground.y(head.xz());
    let crossed = near && under != wake.was_under;
    wake.was_under = under;
    if crossed {
        wake.cross(&kevin, head.xz(), under);
    }
    if wake.pour > 0.0 && kevin.visible() {
        wake.pour(dt, &segs);
    } else {
        wake.pour = 0.0;
    }

    // Песок сверху вокруг T, пока Кевин зависает и падает.
    let falling = kevin.attack.as_ref().and_then(|a| Some((a.target?, a.fall_progress()?)));
    if let Some((t, _)) = falling {
        wake.debris_acc += dt * k::DEBRIS_RATE;
        while wake.debris_acc >= 1.0 {
            wake.debris_acc -= 1.0;
            let s = &mut wake.sand;
            let p = t.xz() + Vec2::from_angle(s.rand() * TAU) * k::DEBRIS_RADIUS * s.rand().sqrt();
            let (up, size) = (s.range(7.0, 16.0), s.range(0.08, 0.22));
            let y = wake.ground.y(p) + up;
            wake.sand.grain(Vec3::new(p.x, y, p.y), Vec3::new(0.0, -2.0, 0.0), size);
        }
    }
    let at = wake_at(&kevin, ptf.translation);
    match at {
        Some((c, yaw)) => wake.swim(dt, c, yaw, kevin.head.speed),
        None => wake.cut = true,
    }
    wake.sand.step(dt, &mut wake.ground);
    for t in &mut wake.trail {
        t.age += dt;
    }
    wake.trail.retain(|t| t.age < k::TRAIL_LIFE);
    for w in &mut wake.waves {
        w.age += dt;
    }
    for c in &mut wake.craters {
        c.age += dt;
        c.redraw -= dt;
    }
    wake.busy = at.is_some()
        || falling.is_some()
        || wake.sand.alive()
        || !wake.trail.is_empty()
        || wake.waves.iter().any(|w| w.age < w.life)
        || wake.craters.iter().any(|c| c.age < c.life);

    // Летящее — каждый кадр, лежащее на песке — 30 раз в секунду.
    wake.acc += time.delta_secs();
    let slow = wake.acc >= 1.0 / k::WAKE_HZ || !wake.busy || crossed;
    if slow {
        wake.acc = 0.0;
    }
    for (part, mesh, mut vis, mut tf) in &mut parts {
        // Что рисовать: сетка на песке (точки в `verts`), своя сетка или ничего.
        let on_sand = match *part {
            Part::Grains | Part::Dust => {
                let grains = *part == Part::Grains;
                let (n, sum) = if grains {
                    (wake.sand.grains.len(), wake.sand.grains.iter().map(|g| g.p).sum::<Vec3>())
                } else {
                    (wake.sand.puffs.len(), wake.sand.puffs.iter().map(|p| p.p).sum::<Vec3>())
                };
                let mut shown = false;
                if n > 0 {
                    // Вершины — от середины облака: так оно верно сортируется с другими прозрачными.
                    let origin = sum / n as f32;
                    tf.translation = origin;
                    let tone = wake.ground.color(origin.xz());
                    if let Some(mut m) = meshes.get_mut(&mesh.0) {
                        let write = if grains { sand_fx::write_grains } else { sand_fx::write_dust };
                        shown = write(&mut m, &wake.sand, origin, eye, tone);
                    }
                }
                vis.set_if_neq(if shown { Visibility::Inherited } else { Visibility::Hidden });
                continue;
            }
            _ if !slow => continue,
            Part::Shadow => {
                if let Some((t, f)) = falling
                    && let Some(mut m) = meshes.get_mut(&mesh.0)
                {
                    let (scale, dark) = shadow_look(f);
                    write_shadow(&mut m, &mut wake.ground, t.xz(), k::SHADOW_RADIUS * scale, dark);
                }
                vis.set_if_neq(if falling.is_some() { Visibility::Inherited } else { Visibility::Hidden });
                continue;
            }
            Part::Mound => {
                if let Some((c, yaw)) = at {
                    mound_verts(c, yaw, &mut verts);
                }
                at.is_some()
            }
            Part::Trail => {
                let on = wake.trail.len() > 2;
                if on {
                    trail_verts(&wake.trail, &mut verts);
                }
                on
            }
            Part::Wave(i) => {
                let w = &wake.waves[i];
                let on = w.age < w.life;
                if on {
                    wave_verts(w, &mut verts);
                }
                on
            }
            Part::Crater(i) => {
                let c = &mut wake.craters[i];
                let on = c.age < c.life;
                if on {
                    if c.redraw > 0.0 {
                        continue;
                    }
                    // Сначала воронка раскрывается, потом заплывает медленно.
                    c.redraw = if c.age < 0.4 { 0.0 } else { 0.25 };
                    crater_verts(c, &mut verts);
                }
                on
            }
        };
        if on_sand && let Some(mut m) = meshes.get_mut(&mesh.0) {
            write_on_sand(&mut m, &mut wake.ground, &verts);
        }
        vis.set_if_neq(if on_sand { Visibility::Inherited } else { Visibility::Hidden });
    }
}

pub fn plugin(app: &mut App) {
    app.add_systems(Update, (spawn.run_if(not(resource_exists::<Wake>)), update.after(super::KevinSystems)).run_if(crate::menu::in_world));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dome_is_zero_at_edges_and_peaks_inside() {
        for i in 0..=10 {
            let t = i as f32 / 10.0 * 2.0 - 1.0;
            assert!(dome(1.0, t) < 0.05 && dome(-1.0, t) < 0.05 && dome(t, 1.0) < 0.05 && dome(t, -1.0) < 1e-4);
        }
        assert!((dome(0.0, 0.0) - 1.0).abs() < 1e-4);
    }

    #[test]
    fn crater_has_a_rim_and_fades_to_flat_sand() {
        let (rim, _, _) = crater_shape(0.74, 1.0);
        assert!(rim > 0.9 && crater_shape(0.0, 1.0).0 < 0.01 && crater_shape(1.12, 1.0).0 < 0.01);
        // Яма темнее, стенка смотрит внутрь.
        assert!(crater_shape(0.1, 1.0).2 < 0.7 && crater_shape(0.35, 1.0).1 > 0.9);
        assert_eq!(crater_shape(0.3, 0.0), (0.0, 0.0, 1.0));
    }

    #[test]
    fn shadow_grows_and_darkens_while_falling() {
        let (s0, d0) = shadow_look(0.0);
        let (s1, d1) = shadow_look(1.0);
        assert!((s0 - k::SHADOW_START).abs() < 1e-5 && (s1 - 1.0).abs() < 1e-5);
        assert!(d1 > d0 && d1 <= 1.0);
    }

    /// Число точек совпадает с сеткой, треугольники смотрят вверх, нет NaN.
    #[test]
    fn surfaces_fit_their_grids_and_face_up() {
        let _seed = crate::world::terrain::lock_seed(12345);
        let mut g = Ground::default();
        let mut v = Vec::new();
        let c = Vec2::new(50.0, 50.0);
        let mut check = |mut m: Mesh, v: &[Vert], name: &str| {
            assert_eq!(m.count_vertices(), v.len(), "{name}");
            write_on_sand(&mut m, &mut g, v);
            let Some(bevy::mesh::VertexAttributeValues::Float32x3(p)) = m.attribute(Mesh::ATTRIBUTE_POSITION) else { panic!() };
            assert!(p.iter().flatten().all(|x| x.is_finite()), "{name}");
            let Some(Indices::U32(idx)) = m.indices() else { panic!() };
            let up: f32 = idx
                .chunks(3)
                .map(|t| {
                    let q = |i: usize| Vec3::from(p[t[i] as usize]);
                    (q(1) - q(0)).cross(q(2) - q(0)).y
                })
                .sum();
            assert!(up > 0.0, "{name}: смотрит вниз");
        };
        mound_verts(c, 0.6, &mut v);
        check(grid_mesh(k::MOUND_GRID.0, k::MOUND_GRID.1, false), &v, "бугор");
        let trail: Vec<_> = (0..10).map(|i| TrailPoint { p: c + Vec2::Y * i as f32, side: Vec2::Y.perp(), age: 1.0, cut: false }).collect();
        trail_verts(&trail, &mut v);
        check(grid_mesh(TRAIL_ACROSS, k::TRAIL_POINTS, false), &v, "борозда");
        wave_verts(&Wave { age: 0.4, life: 1.4, center: c, radius: 6.0, height: 0.2 }, &mut v);
        check(grid_mesh(SEG, WAVE_RINGS, true), &v, "волна");
        crater_verts(&Crater { age: 1.0, life: 20.0, radius: 5.0, center: c, redraw: 0.0 }, &mut v);
        check(grid_mesh(SEG, CRATER_RINGS, true), &v, "воронка");
    }
}
