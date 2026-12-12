//! Следы на объектах: крестик-метка и трещины с дырами от ударов.
//! Всё это пиксельные картинки 16x16 на тонких «наклейках», которые лежат прямо на
//! поверхности: на стволе наклейка изогнута по его радиусу, на камне плоская по грани.

use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use std::collections::HashMap;

/// Сколько стадий у трещины: две трещины, потом дыра, потом глубокая дыра.
pub const STAGES: usize = 4;
/// Больше стольких ромбов на одном объекте не бывает: самый старый пропадает.
const MAX_RHOMBS: usize = 30;
/// Размер наклейки трещины, м.
pub const SCAR_SIZE: f32 = 0.30;
/// Размер крестика, м.
pub const CROSS_SIZE: f32 = 0.40;

/// Из чего объект: от этого цвет трещин.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Stuff {
    Wood,
    Stone,
}

/// Трещина на объекте `owner`.
#[derive(Component)]
pub struct Scar {
    pub owner: Entity,
    pub pos: Vec3,
    pub born: f32,
}

#[derive(Resource)]
pub struct MarkAssets {
    /// Крестик краской по камню.
    pub cross: Handle<StandardMaterial>,
    /// Тот же крестик на стволе: с шейдером ветра, качается вместе с корой.
    pub cross_sway: Handle<crate::nature::FoliageMaterial>,
    pub scars: HashMap<(Stuff, usize), Handle<StandardMaterial>>,
    /// Наклейки по радиусу изгиба (в сантиметрах; 0 — плоская) и размеру.
    meshes: HashMap<(u32, u32), Handle<Mesh>>,
}

impl MarkAssets {
    pub fn new(
        images: &mut Assets<Image>,
        materials: &mut Assets<StandardMaterial>,
        foliage: &mut Assets<crate::nature::FoliageMaterial>,
    ) -> Self {
        let decal = |images: &mut Assets<Image>, img: Image, glow: f32| StandardMaterial {
            base_color_texture: Some(images.add(img)),
            alpha_mode: AlphaMode::Mask(0.5),
            perceptual_roughness: 1.0,
            reflectance: 0.0,
            // Чуть светится, чтобы крестик было видно и в тени, но он оставался краской.
            emissive: LinearRgba::rgb(glow, glow * 0.1, glow * 0.08),
            depth_bias: 40.0,
            ..default()
        };
        let cross_paint = decal(images, cross_texture(), 0.35);
        let cross = materials.add(cross_paint.clone());
        let cross_sway = foliage.add(crate::nature::foliage(cross_paint));
        let mut scars = HashMap::new();
        for stuff in [Stuff::Wood, Stuff::Stone] {
            for stage in 0..STAGES {
                let m = decal(images, scar_texture(stuff, stage), 0.0);
                scars.insert((stuff, stage), materials.add(m));
            }
        }
        Self {
            cross,
            cross_sway,
            scars,
            meshes: HashMap::new(),
        }
    }

    /// Наклейка размером `size`, изогнутая по цилиндру радиуса `bend` (None — плоская).
    pub fn mesh(&mut self, meshes: &mut Assets<Mesh>, size: f32, bend: Option<f32>) -> Handle<Mesh> {
        let key = (bend.map_or(0, |r| (r * 100.0).round().max(1.0) as u32), (size * 100.0) as u32);
        self.meshes
            .entry(key)
            .or_insert_with(|| meshes.add(decal_mesh(size, bend.map(|_| key.0 as f32 / 100.0))))
            .clone()
    }
}

/// Квадрат в плоскости XY лицом к +Z. С изгибом края загибаются назад (−Z) по цилиндру
/// с осью Y, так что наклейка ложится на ствол, а не торчит над ним.
fn decal_mesh(size: f32, bend: Option<f32>) -> Mesh {
    const SEG: usize = 8;
    let h = size / 2.0;
    let mut pos = Vec::new();
    let mut nrm = Vec::new();
    let mut uv = Vec::new();
    for i in 0..=SEG {
        let u = i as f32 / SEG as f32;
        let x = -h + size * u;
        let (p, n) = match bend {
            Some(r) => {
                let a = x / r;
                (Vec2::new(r * a.sin(), r * (a.cos() - 1.0)), Vec3::new(a.sin(), 0.0, a.cos()))
            }
            None => (Vec2::new(x, 0.0), Vec3::Z),
        };
        for (y, v) in [(-h, 1.0), (h, 0.0)] {
            pos.push([p.x, y, p.y]);
            nrm.push(n.to_array());
            uv.push([u, v]);
        }
    }
    let mut idx = Vec::new();
    for i in 0..SEG as u32 {
        let a = i * 2;
        idx.extend_from_slice(&[a, a + 2, a + 1, a + 1, a + 2, a + 3]);
    }
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nrm)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_indices(Indices::U32(idx))
}

/// Наклейка на ствол в осях дерева: вешать дочерней к дереву с `Transform::IDENTITY`, тогда
/// она вздрагивает от ударов вместе с деревом. `at` — где наклейка стоит в мире, `tree` —
/// трансформ дерева в покое. `sway(мировая точка)` — на сколько метров точка качается на ветру,
/// как во втором UV ствола: с материалом `FoliageMaterial` наклейка качается ровно как кора.
pub fn trunk_decal(size: f32, bend: Option<f32>, at: &Transform, tree: &Transform, sway: impl Fn(Vec3) -> f32) -> Mesh {
    let mut mesh = decal_mesh(size, bend);
    let world = at.compute_affine();
    let to_local = tree.compute_affine().inverse() * world;
    let mut swing = Vec::new();
    if let Some(bevy::mesh::VertexAttributeValues::Float32x3(ps)) = mesh.attribute_mut(Mesh::ATTRIBUTE_POSITION) {
        for p in ps.iter_mut() {
            let v = Vec3::from_array(*p);
            swing.push([sway(world.transform_point3(v)), 0.0]);
            *p = to_local.transform_point3(v).to_array();
        }
    }
    if let Some(bevy::mesh::VertexAttributeValues::Float32x3(ns)) = mesh.attribute_mut(Mesh::ATTRIBUTE_NORMAL) {
        for n in ns.iter_mut() {
            *n = to_local.transform_vector3(Vec3::from_array(*n)).normalize_or(Vec3::Z).to_array();
        }
    }
    mesh.with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, swing)
}

/// Наклейка, спроецированная на меш `mesh` объекта с трансформом `tf`: квадрат `size` (м)
/// с центром в мировой точке `pos`, смотрит вдоль мировой нормали `normal`. Треугольники
/// объекта обрезаются по квадрату — наклейка ложится на грани и загибается через углы.
/// Результат в осях объекта: вешать дочерним с `Transform::IDENTITY`.
pub fn project(mesh: &Mesh, tf: &Transform, pos: Vec3, normal: Vec3, size: f32, spin: f32) -> Mesh {
    let scale = tf.scale.x.max(1e-3);
    let inv = tf.compute_affine().inverse();
    let c = inv.transform_point3(pos);
    let n = (tf.rotation.inverse() * normal).normalize_or(Vec3::Y);
    let up = if n.y.abs() > 0.9 { Vec3::Z } else { Vec3::Y };
    let u0 = up.cross(n).normalize();
    let v0 = n.cross(u0);
    let (sa, ca) = (spin * std::f32::consts::TAU).sin_cos();
    let (u, v) = (u0 * ca + v0 * sa, v0 * ca - u0 * sa);
    let h = size / 2.0 / scale;
    let lift = 0.006 / scale;
    let (mut pos_out, mut nrm, mut uv, mut idx) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let Some(bevy::mesh::VertexAttributeValues::Float32x3(p)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION) else {
        return empty_mesh();
    };
    let tris: Vec<[usize; 3]> = match mesh.indices() {
        Some(Indices::U32(i)) => i.chunks(3).map(|t| [t[0] as usize, t[1] as usize, t[2] as usize]).collect(),
        Some(Indices::U16(i)) => i.chunks(3).map(|t| [t[0] as usize, t[1] as usize, t[2] as usize]).collect(),
        None => (0..p.len() / 3).map(|k| [k * 3, k * 3 + 1, k * 3 + 2]).collect(),
    };
    for t in tris {
        let a = t.map(|i| Vec3::from(p[i]));
        let tn = (a[1] - a[0]).cross(a[2] - a[0]).normalize_or_zero();
        // Только грани, смотрящие в сторону наклейки, и не дальше её глубины.
        if tn.dot(n) < 0.45 || a.iter().all(|q| (q - c).dot(n).abs() > h * 0.5) {
            continue;
        }
        // Координаты в плоскости наклейки и обрезка многоугольника по квадрату.
        let mut poly: Vec<(Vec3, Vec2)> = a.iter().map(|&q| (q, Vec2::new((q - c).dot(u), (q - c).dot(v)))).collect();
        for (axis, sign) in [(0, 1.0f32), (0, -1.0), (1, 1.0), (1, -1.0)] {
            let inside = |e: &Vec2| sign * e[axis] <= h;
            let mut out = Vec::new();
            for k in 0..poly.len() {
                let (p1, p2) = (poly[k], poly[(k + 1) % poly.len()]);
                let (i1, i2) = (inside(&p1.1), inside(&p2.1));
                if i1 {
                    out.push(p1);
                }
                if i1 != i2 {
                    let d1 = sign * p1.1[axis] - h;
                    let d2 = sign * p2.1[axis] - h;
                    let f = d1 / (d1 - d2);
                    out.push((p1.0.lerp(p2.0, f), p1.1.lerp(p2.1, f)));
                }
            }
            poly = out;
            if poly.len() < 3 {
                break;
            }
        }
        // Куски далеко за гранью (глыбы позади) или перед ней — не та поверхность: наклейка
        // на них висела бы в воздухе.
        if poly.len() < 3
            || poly.iter().any(|(q, _)| {
                let d = (*q - c).dot(n);
                d < -h * 0.8 || d > h * 0.4
            })
        {
            continue;
        }
        let start = pos_out.len() as u32;
        for (q, e) in &poly {
            pos_out.push((*q + tn * lift).to_array());
            nrm.push(tn.to_array());
            uv.push([e.x / (2.0 * h) + 0.5, 0.5 - e.y / (2.0 * h)]);
        }
        for k in 1..poly.len() as u32 - 1 {
            idx.extend_from_slice(&[start, start + k, start + k + 1]);
        }
    }
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos_out)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nrm)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_indices(Indices::U32(idx))
}

fn empty_mesh() -> Mesh {
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, Vec::<[f32; 3]>::new())
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, Vec::<[f32; 3]>::new())
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, Vec::<[f32; 2]>::new())
        .with_inserted_indices(Indices::U32(Vec::new()))
}

fn image(px: &[[u8; 4]; 256]) -> Image {
    let mut img = Image::new(
        Extent3d {
            width: 16,
            height: 16,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        px.iter().flatten().copied().collect(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    img.sampler = ImageSampler::nearest();
    img
}

/// Мазок краски: крестик из двух диагоналей толщиной 3 пикселя с тёмной каймой,
/// светлой серединой и неровными концами, как нарисованный кистью.
pub fn cross_texture() -> Image {
    const RED: [u8; 4] = [226, 38, 30, 255];
    const LIGHT: [u8; 4] = [255, 92, 70, 255];
    const DARK: [u8; 4] = [128, 14, 14, 255];
    let mut px = [[0u8; 4]; 256];
    let core = |x: i32, y: i32| -> bool {
        // Расстояние до диагоналей; концы кисти обрезаны неровно.
        let d1 = (x - y).abs();
        let d2 = (x + y - 15).abs();
        let edge = x.min(y).min(15 - x).min(15 - y);
        let ragged = (x * 7 + y * 13) % 5 == 0;
        (d1 <= 1 || d2 <= 1) && (edge >= 2 || (edge == 1 && !ragged))
    };
    for y in 0..16 {
        for x in 0..16 {
            let i = (y * 16 + x) as usize;
            if core(x, y) {
                let mid = (x - y).abs() == 0 || (x + y - 15).abs() == 0;
                px[i] = if mid && (x + y) % 3 != 0 { LIGHT } else { RED };
                // Нижний край мазка темнее: краска с тенью.
                if !core(x, y + 1) {
                    px[i] = DARK;
                }
            } else if [(0, 1), (0, -1), (1, 0), (-1, 0)]
                .iter()
                .any(|(dx, dy)| (0..16).contains(&(x + dx)) && (0..16).contains(&(y + dy)) && core(x + dx, y + dy))
            {
                px[i] = DARK;
            }
        }
    }
    image(&px)
}

/// След удара — вытянутый поперёк одноцветный пиксельный ромб (зарубка): на дереве
/// тёмно-коричневый, на камне тёмно-серый. Каждый удар — новый ромб.
fn rhombus_texture(stuff: Stuff) -> Image {
    let color = match stuff {
        Stuff::Wood => [150, 100, 58, 255],
        Stuff::Stone => [52, 52, 60, 255],
    };
    let mut px = [[0u8; 4]; 256];
    for y in 0..16 {
        for x in 0..16 {
            // Ширина во всю наклейку, высота 6 пикселей.
            let d = (x as f32 - 7.5).abs() / 8.0 + (y as f32 - 7.5).abs() / 3.0;
            if d <= 1.0 {
                px[(y * 16 + x) as usize] = color;
            }
        }
    }
    image(&px)
}

/// След удара: пиксельный ромб (стадий больше нет, каждый удар — новый ромб).
pub fn scar_texture(stuff: Stuff, _stage: usize) -> Image {
    rhombus_texture(stuff)
}

/// Удар в точку `pos` с внешней нормалью `out`: углубить ближнюю трещину или сделать новую.
#[allow(clippy::too_many_arguments)]
pub fn hit(
    commands: &mut Commands,
    assets: &mut MarkAssets,
    meshes: &mut Assets<Mesh>,
    scars: &mut Query<(Entity, &mut Scar, &mut MeshMaterial3d<StandardMaterial>)>,
    owner: Entity,
    stuff: Stuff,
    pos: Vec3,
    out: Vec3,
    bend: Option<f32>,
    spin: f32,
    now: f32,
    surface: Option<(&Mesh, &Transform)>,
) {
    // Дерево: каждый удар — новый ромб чуть в стороне от точки удара, случайно.
    let (pos, out, max) = if stuff == Stuff::Wood {
        // `spin` бывает одинаковым у ударов подряд, поэтому подмешиваем время удара.
        let seed = spin * 91.7 + now * 37.3;
        let h = |k: f32| ((seed + k * 13.1).sin() * 43758.55).fract().abs();
        let turn = (h(1.0) - 0.5) * 0.35;
        let lift = (h(2.0) - 0.5) * 0.12;
        let r = bend.unwrap_or(0.0);
        let axis = pos - out * r;
        let out = Quat::from_rotation_y(turn) * out;
        (axis + out * r + Vec3::Y * lift, out, MAX_RHOMBS)
    } else {
        (pos, out, MAX_RHOMBS)
    };
    let mut mine: Vec<(Entity, f32, f32)> = Vec::new();
    for (e, s, _) in scars.iter() {
        if s.owner == owner {
            mine.push((e, s.pos.distance(pos), s.born));
        }
    }
    if mine.len() >= max
        && let Some(&(old, ..)) = mine.iter().min_by(|a, b| a.2.total_cmp(&b.2))
    {
        commands.entity(old).despawn();
    }
    let up = if out.y.abs() > 0.95 { Vec3::Z } else { Vec3::Y };
    // Поворот по своей оси, чтобы трещины не были одинаковыми (на стволе — только отражение).
    // Более новые ромбы чуть выше над корой, чтобы налезали поверх старых без мерцания.
    let lift = 0.004 + (mine.len() % MAX_RHOMBS) as f32 * 0.0004;
    let tf = Transform::from_translation(pos + out * lift).looking_to(-out, up);
    let tf = if bend.is_some() {
        tf.with_scale(Vec3::new(if spin > 0.5 { -1.0 } else { 1.0 }, 1.0, 1.0))
    } else {
        tf.with_rotation(tf.rotation * Quat::from_rotation_z(spin * std::f32::consts::TAU))
    };
    // На камне след проецируется на сами грани (через рёбра загибается) и висит на камне.
    if let Some((mesh, otf)) = surface {
        let decal = project(mesh, otf, pos, out, SCAR_SIZE * 0.9, spin);
        let id = commands
            .spawn((
                Scar { owner, pos, born: now },
                Mesh3d(meshes.add(decal)),
                MeshMaterial3d(assets.scars[&(stuff, 0)].clone()),
                Transform::IDENTITY,
                bevy::light::NotShadowCaster,
            ))
            .id();
        commands.entity(owner).add_child(id);
        return;
    }
    commands.spawn((
        Scar {
            owner,
            pos,
            born: now,
        },
        Mesh3d(assets.mesh(meshes, SCAR_SIZE * 0.9, bend.map(|r| r + lift - 0.004))),
        MeshMaterial3d(assets.scars[&(stuff, 0)].clone()),
        tf,
        bevy::light::NotShadowCaster,
    ));
}

/// От камня отлетел кусок — его трещины пропадают, иначе висят в воздухе на месте куска.
/// Какой кусок был под трещиной, не знаем, поэтому убираем все трещины этого камня.
pub fn drop_broken(
    mut commands: Commands,
    changed: Query<(Entity, &crate::nature::Pieces), Changed<crate::nature::Pieces>>,
    mut gone: RemovedComponents<crate::nature::Pieces>,
    mut last: Local<HashMap<Entity, u32>>,
    scars: Query<(Entity, &Scar)>,
) {
    for e in gone.read() {
        last.remove(&e);
    }
    let mut broken = Vec::new();
    for (e, p) in &changed {
        if last.insert(e, p.mask).is_some_and(|m| m != p.mask) {
            broken.push(e);
        }
    }
    if broken.is_empty() {
        return;
    }
    for (e, s) in &scars {
        if broken.contains(&s.owner) {
            commands.entity(e).despawn();
        }
    }
}

/// Трещины пропадают вместе с объектом.
pub fn cleanup(mut commands: Commands, scars: Query<(Entity, &Scar)>, alive: Query<()>) {
    for (e, s) in &scars {
        if alive.get(s.owner).is_err() {
            commands.entity(e).despawn();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn textures_have_paint_and_holes_grow() {
        let opaque = |img: &Image| img.data.as_ref().unwrap().chunks(4).filter(|p| p[3] > 0).count();
        assert!(opaque(&cross_texture()) > 40);
        assert!(opaque(&scar_texture(Stuff::Stone, 0)) > 40);
    }

    #[test]
    fn bent_decal_hugs_cylinder() {
        let m = decal_mesh(0.4, Some(0.2));
        let Some(bevy::mesh::VertexAttributeValues::Float32x3(p)) = m.attribute(Mesh::ATTRIBUTE_POSITION) else {
            panic!()
        };
        for v in p {
            // Все точки на окружности радиуса 0.2 с центром (0, −0.2) в плоскости XZ.
            let d = Vec2::new(v[0], v[2] + 0.2).length();
            assert!((d - 0.2).abs() < 1e-4);
        }
    }
}
