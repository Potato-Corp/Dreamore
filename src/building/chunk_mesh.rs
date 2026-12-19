//! Меши построек: один на (чанк, материал), пересборка по флагу с бюджетом на кадр.

use super::grid::{self, Grid};
use super::shapes::{self, Quads};
use super::blocks::{self, Block};
use super::glass;
use crate::pixel::PixelSettings;
use crate::pixel_material::{Axis, PixelMat, PixelMaterials};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use std::time::{Duration, Instant};

/// Сколько времени за кадр можно тратить на пересборку (один чанк строится всегда).
const BUDGET: Duration = Duration::from_micros(1500);
/// На сколько стенки уходят в землю под блоком, чтобы на неровном не было щели.
const SKIRT: f32 = 0.3;

type Key = (&'static str, Axis);

/// Сущности мешей и самая долгая пересборка за кадр (для отчёта).
#[derive(Resource, Default)]
pub struct Chunks {
    list: HashMap<IVec3, Vec<Entity>>,
    pub worst: Duration,
}

pub fn plugin(app: &mut App) {
    app.init_resource::<Chunks>().add_systems(Startup, define).add_systems(PostUpdate, rebuild.before(bevy::transform::TransformSystems::Propagate));
}

fn define(mut mats: ResMut<PixelMaterials>) {
    for (name, def) in blocks::materials() {
        mats.define(name, def);
    }
}

pub fn reset(world: &mut World) {
    let old: Vec<Entity> = world.resource_mut::<Chunks>().list.drain().flat_map(|(_, v)| v).collect();
    for e in old {
        if let Ok(e) = world.get_entity_mut(e) {
            e.despawn();
        }
    }
}

/// Грани чанка по материалам, координаты — от угла чанка.
fn build(g: &Grid, key: IVec3, ground: impl Fn(Vec3) -> bool) -> HashMap<Key, Quads> {
    let mut out: HashMap<Key, Quads> = HashMap::default();
    let origin = key * grid::CHUNK;
    for (cell, state) in g.chunk(key) {
        let base = (*cell - origin).as_vec3();
        for p in state.parts.iter().filter(|p| !p.block.modeled() && !p.second()) {
            let q = out.entry(p.block.material(p.orient)).or_default();
            if p.block.thin() {
                glass::build(q, base, *p);
                continue;
            }
            if p.block.sloped() {
                super::slopes::build(q, base, *p);
                continue;
            }
            let see = p.block == Block::Glass;
            for f in shapes::faces(p.mask, g.cover(*cell, see), true, |d| g.cover(*cell + d, see)) {
                let start = q.uv.len();
                q.quad(base + f.at, f.u, f.v, f.n.as_vec3());
                if see && p.mask == shapes::FULL {
                    // Стекло соединяется: у края, за которым такое же стекло той же стены, рамы нет
                    // (window.wesl, режим 3: +20·(1 + биты) по uv.x). Правки 2026-12-12c.
                    let bits = glass_joins(g, *cell, f.u, f.v, f.n);
                    for uv in &mut q.uv[start..] {
                        uv[0] += 20.0 * f32::from(1 + bits);
                    }
                }
            }
            if see {
                continue;
            }
            skirt(q, g, *cell, base, p.mask, &ground);
        }
    }
    // Свободные блоки — все свои грани, соседей не прячут.
    for f in g.free_in(key) {
        let (p, base) = (f.part, f.corner() - origin.as_vec3());
        let q = out.entry(p.block.material(p.orient)).or_default();
        if p.block.sloped() {
            super::slopes::build(q, base, p);
            continue;
        }
        let start = q.uv.len();
        for face in shapes::faces(p.mask, p.mask, true, |_| 0) {
            q.quad(base + face.at, face.u, face.v, face.n.as_vec3());
        }
        // Стекло — с рамой по всем краям (window.wesl, режим 3).
        if p.block == Block::Glass && p.mask == shapes::FULL {
            for uv in &mut q.uv[start..] {
                uv[0] += 20.0;
            }
        }
    }
    out
}

/// Края грани полного стекла, за которыми соседнее стекло с открытой той же стороной:
/// бит 1 — край u = 0, 2 — u = 1, 4 — v = 0, 8 — v = 1.
fn glass_joins(g: &Grid, cell: IVec3, u: Vec3, v: Vec3, n: IVec3) -> u16 {
    let glass = |c: IVec3| g.cell(c).is_some_and(|s| s.parts.iter().any(|p| p.block == Block::Glass && p.mask == shapes::FULL));
    let mut bits = 0;
    for (k, d) in [-u, u, -v, v].into_iter().enumerate() {
        let d = d.normalize_or_zero().round().as_ivec3();
        let next = cell + d;
        if glass(next) && !glass(next + n) {
            bits |= 1 << k;
        }
    }
    bits
}

/// Юбка: боковые стенки нижних октантов продолжаются в землю, если под клеткой пусто и земля близко.
fn skirt(q: &mut Quads, g: &Grid, cell: IVec3, base: Vec3, mask: u8, ground: &impl Fn(Vec3) -> bool) {
    if mask & shapes::SLAB_LOW == 0 || g.mask(cell - IVec3::Y) != 0 {
        return;
    }
    let c = cell.as_vec3();
    let corners = [(0.05, 0.05), (0.95, 0.05), (0.05, 0.95), (0.95, 0.95)];
    let gap = |(x, z): (f32, f32)| !ground(c + Vec3::new(x, 0.0, z)) && ground(c + Vec3::new(x, -SKIRT, z));
    if !corners.into_iter().any(gap) {
        return;
    }
    let low = mask & shapes::SLAB_LOW;
    for f in shapes::faces(low, low, true, |_| 0) {
        if f.n.y != 0 || f.at.y > 0.0 {
            continue;
        }
        // У боковой грани одна сторона горизонтальная, другая — вверх: её и опускаем.
        let (u, v) = if f.u.y > 0.0 { (Vec3::Y * SKIRT, f.v) } else { (f.u, Vec3::Y * SKIRT) };
        q.quad(base + f.at - Vec3::Y * SKIRT, u, v, f.n.as_vec3());
    }
}

fn rebuild(
    mut commands: Commands,
    mut chunks: ResMut<Chunks>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut pixel: ResMut<PixelMaterials>,
    mut mats: ResMut<Assets<PixelMat>>,
    settings: Res<PixelSettings>,
    clear: Res<glass::GlassAsset>,
) {
    // Быстрый выход без записи: `with` отсекает мир без построек, но последнюю снятую надо убрать.
    let dirty: Vec<IVec3> = match grid::with(|g| g.dirty.iter().copied().collect()) {
        Some(d) => d,
        None if !chunks.list.is_empty() => chunks.list.keys().copied().collect(),
        None => return,
    };
    if dirty.is_empty() {
        return;
    }
    let start = Instant::now();
    for key in dirty {
        let parts = grid::with_mut(|g| {
            g.dirty.remove(&key);
            build(g, key, grid::terrain_solid_cells)
        })
        .unwrap_or_default();
        for e in chunks.list.remove(&key).unwrap_or_default() {
            commands.entity(e).despawn();
        }
        let at = Transform::from_translation((key * grid::CHUNK).as_vec3() * grid::CELL).with_scale(Vec3::splat(grid::CELL));
        let made: Vec<Entity> = parts
            .into_iter()
            .filter(|(_, q)| !q.idx.is_empty())
            .map(|((name, axis), q)| {
                if name == glass::NAME {
                    return commands.spawn((Mesh3d(meshes.add(glass::colored(q.mesh()))), MeshMaterial3d(clear.0.clone()), at, Visibility::Visible, bevy::light::NotShadowCaster)).id();
                }
                let mat = pixel.get(&mut mats, &settings, name, axis);
                commands.spawn((Mesh3d(meshes.add(q.mesh())), MeshMaterial3d(mat), at, Visibility::Visible)).id()
            })
            .collect();
        if !made.is_empty() {
            chunks.list.insert(key, made);
        }
        if start.elapsed() > BUDGET {
            break;
        }
    }
    let took = start.elapsed();
    if took > chunks.worst {
        chunks.worst = took;
        info!("постройки: самая долгая пересборка {:.2} мс", took.as_secs_f32() * 1000.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::building::grid::Part;

    fn part(block: Block) -> Part {
        Part { block, mask: shapes::FULL, orient: 1 }
    }

    fn quads(g: &Grid) -> usize {
        g.chunk_keys().into_iter().flat_map(|k| build(g, k, |_| false)).map(|(_, q)| q.idx.len() / 6).sum()
    }

    #[test]
    fn no_faces_between_touching_blocks() {
        let mut g = Grid::default();
        g.add(IVec3::new(15, 0, 0), part(Block::Stone));
        assert_eq!(quads(&g), 6);
        // Сосед из другого чанка и другого материала — общей грани всё равно нет.
        g.add(IVec3::new(16, 0, 0), part(Block::Bricks));
        assert_eq!(quads(&g), 10);
        assert!(g.dirty.contains(&IVec3::ZERO) && g.dirty.contains(&IVec3::X));
        g.remove(IVec3::new(15, 0, 0), 0);
        assert_eq!(quads(&g), 6);
        // Куб 3×3×3 — только наружные грани.
        let mut g = Grid::default();
        for i in 0..27 {
            g.add(IVec3::new(i % 3, i / 3 % 3, i / 9), part(Block::Stone));
        }
        assert_eq!(quads(&g), 54);
    }

    #[test]
    fn glass_hides_glass_but_not_stone() {
        let mut g = Grid::default();
        g.add(IVec3::ZERO, part(Block::Glass));
        g.add(IVec3::X, part(Block::Glass));
        assert_eq!(quads(&g), 10);
        // Камень за стеклом виден целиком, грань стекла у камня не нужна.
        g.add(IVec3::X * 2, part(Block::Stone));
        assert_eq!(quads(&g), 9 + 6);
        // Гнутое стекло через границу чанков строится один раз.
        let mut g = Grid::default();
        let (c, p) = crate::building::curved_glass::from_points(IVec3::new(14, 0, 0), IVec3::new(17, 0, 2), false).unwrap();
        assert!(g.add(c, p));
        let mut q = Quads::default();
        glass::build(&mut q, Vec3::ZERO, p);
        assert_eq!(quads(&g), q.idx.len() / 6);
    }

    #[test]
    fn skirt_only_over_a_gap() {
        let mut g = Grid::default();
        g.add(IVec3::new(0, 5, 0), part(Block::Stone));
        let n = |h: f32| build(&g, IVec3::ZERO, |p| p.y < h).values().map(|q| q.idx.len() / 6).sum::<usize>();
        assert_eq!(n(4.8), 14, "щель 0,2 м");
        assert_eq!(n(5.3), 6, "уже в земле");
        assert_eq!(n(4.0), 6, "земля далеко");
    }

    #[test]
    fn full_chunk_builds_fast_enough() {
        let mut g = Grid::default();
        for i in 0..16 * 16 * 16 {
            let c = IVec3::new(i % 16, i / 16 % 16, i / 256);
            if (c.x + c.y + c.z) % 2 == 0 {
                g.add(c, part(Block::Stone));
            }
        }
        let t = Instant::now();
        assert_eq!(quads(&g), 2048 * 6);
        println!("шахматный чанк: {:?}", t.elapsed());
    }
}
