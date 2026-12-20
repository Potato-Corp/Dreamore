//! Цветы (Prerelease Part 3, п. 1.3): полянки в траве, над ними кружат пчёлы (`critters::bees`).
//!
//! - Где: сетка `CELL` м, в клетке с шансом `PATCH_CHANCE` одна полянка (`patch_at`, по хешу клетки и зерна
//!   мира — всегда одинаково). Только в траве (`bloom_ground`: те же запреты, что у травы и хомячков),
//!   не в Дюнах, в Янтарном лесу чаще.
//! - Полянка — один меш из `FLOWERS` цветов (гладкие: стебель-трубка, листья и лепестки-эллипсоиды).
//!   Виды `Species`: ромашка, лютик, василёк, мак, розовый клевер; на полянке 1–2 вида.
//! - Появляются ближе `SHOW` м от игрока, пропадают дальше `HIDE`. В сохранение не пишутся.
//! - Клетка без полянки (правки 2026-12-12c, этап E): с шансом `LONE_CHANCE` в ней растут одиночные цветы
//!   (`LONE` штук разных видов по всей клетке, `lone_at`) — та же сущность `FlowerPatch`, без пчёл.
//! - `BeeHome` на полянке: верхушки цветов — точки, над которыми кружат пчёлы. Своего роя у полянок
//!   больше нет: пчёлы есть только там, где есть улей (`critters::bees`, рой улья летает к цветам рядом).
//!   Свой рой — только у полянки из `/bees`.
//! - `/bees` (в `critters::bees`) ставит полянку перед игроком через `ForcedPatch`.
//! - Коса и меч срезают цветы тем же ударом, что косит траву (`CutGrass`): цветок в круге покоса
//!   пропадает с полянки и падает в инвентарь (`Item::Flower`). Срезанное помнится до выхода из игры
//!   (`Picked`), пустая полянка исчезает, её пчёлы улетают.

use crate::critters::BeeHome;
use crate::nature::models::Rng;
use crate::player::Player;
use crate::structures::geo::{Geo, Rgb, mix, shade};
use crate::world::terrain;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use std::f32::consts::{PI, TAU};

/// Клетка сетки полянок, м.
const CELL: f32 = 22.0;
/// Шанс полянки в клетке: обычная трава и середина Янтарного леса.
const PATCH_CHANCE: f32 = 0.32;
const PATCH_CHANCE_AMBER: f32 = 0.55;
/// Клетка без полянки: шанс одиночных цветов и сколько их.
const LONE_CHANCE: f32 = 0.75;
const LONE: (usize, usize) = (2, 7);
/// Сколько цветов и в каком радиусе.
const FLOWERS: (usize, usize) = (10, 20);
const SPREAD: f32 = 1.9;
/// Головка крупнее настоящей: трава в игре до 0,86 м, а экран пиксельный (иначе цветов не видно).
const HEAD_SCALE: f32 = 2.2;
/// Ближе — появляются, дальше — пропадают, м.
const SHOW: f32 = 75.0;
const HIDE: f32 = 95.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Species {
    Daisy,
    Buttercup,
    Cornflower,
    Poppy,
    Clover,
}

impl Species {
    pub const ALL: [Species; 5] = [Species::Daisy, Species::Buttercup, Species::Cornflower, Species::Poppy, Species::Clover];

    pub fn pick(r: f32) -> Species {
        Species::ALL[((r * Species::ALL.len() as f32) as usize).min(Species::ALL.len() - 1)]
    }

    /// Предмет-цветок: id и имя.
    pub fn id(self) -> &'static str {
        match self {
            Species::Daisy => "daisy",
            Species::Buttercup => "buttercup",
            Species::Cornflower => "cornflower",
            Species::Poppy => "poppy",
            Species::Clover => "clover",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Species::Daisy => "Ромашка",
            Species::Buttercup => "Лютик",
            Species::Cornflower => "Василёк",
            Species::Poppy => "Мак",
            Species::Clover => "Клевер",
        }
    }

    /// Краситель из этого цветка: id, имя, цвет (линейный, как у мебели).
    pub fn dye_id(self) -> &'static str {
        match self {
            Species::Daisy => "dye_white",
            Species::Buttercup => "dye_yellow",
            Species::Cornflower => "dye_blue",
            Species::Poppy => "dye_red",
            Species::Clover => "dye_pink",
        }
    }

    pub fn dye_name(self) -> &'static str {
        match self {
            Species::Daisy => "Белый краситель",
            Species::Buttercup => "Жёлтый краситель",
            Species::Cornflower => "Синий краситель",
            Species::Poppy => "Красный краситель",
            Species::Clover => "Розовый краситель",
        }
    }

    pub fn dye_color(self) -> Rgb {
        match self {
            Species::Daisy => [0.94, 0.94, 0.91],
            Species::Buttercup => [0.96, 0.78, 0.16],
            Species::Cornflower => [0.25, 0.40, 0.88],
            Species::Poppy => [0.82, 0.15, 0.13],
            Species::Clover => [0.92, 0.52, 0.72],
        }
    }

    /// Цвет лепестков (для иконки и модели в руке).
    pub fn petal(self) -> Rgb {
        look(self).petal
    }

    pub fn heart(self) -> Rgb {
        look(self).heart
    }
}

/// Один цветок полянки: точка у земли (в мире), высота стебля, наклон, вид.
#[derive(Clone, Copy, Debug)]
pub struct Flower {
    pub at: Vec3,
    pub height: f32,
    pub tilt: Vec2,
    pub yaw: f32,
    pub species: Species,
}

impl Flower {
    /// Верхушка (середина головки) в мире.
    pub fn top(&self) -> Vec3 {
        self.at + Vec3::new(self.tilt.x, 1.0, self.tilt.y).normalize() * self.height
    }
}

/// Полянка из плана: середина, цветы, есть ли пчёлы.
#[derive(Clone, Debug)]
pub struct Patch {
    pub center: Vec3,
    pub flowers: Vec<Flower>,
    pub bees: bool,
    /// Одиночные цветы по клетке (`lone_at`), а не полянка. Читают тесты и `print_flower_spots`.
    #[cfg_attr(not(test), allow(dead_code))]
    pub lone: bool,
}

fn hash_rng(cx: i32, cz: i32) -> Rng {
    let h = (cx as i64 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (cz as i64 as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
        ^ 0x0F10_3E25_u64.wrapping_mul(0x1656_67B1_9E37_79F9)
        ^ (terrain::world_seed() as u64).wrapping_mul(0xD6E8_FEB8_6659_FD93);
    Rng::new(h)
}

/// Земля, где растут цветы: трава, не вода, не лагерь и постройки, не Дюны. Высота земли.
pub fn bloom_ground(p: Vec2) -> Option<f32> {
    let (x, z) = (p.x, p.y);
    if crate::testworld::active()
        || crate::patchworld::bare(x, z)
        || crate::camp::layout::no_grass(x, z)
        || crate::structures::sites::no_grass(x, z)
        || terrain::ground_at(x, z) != terrain::Ground::Grass
        || terrain::biome_at(x, z) == terrain::Biome::Dunes
        || terrain::above_beach(x, z) < 0.6
        || crate::critters::slope(p) > 0.6
    {
        return None;
    }
    crate::critters::ground(p)
}

/// Цветы вокруг `center` (одинаковые для одного `rng`).
/// `strict` — только там, где растёт трава (`bloom_ground`); иначе (команда) — на любой сухой земле.
fn bloom(rng: &mut Rng, center: Vec2, strict: bool) -> Vec<Flower> {
    let a = Species::pick(rng.next());
    let b = if rng.next() < 0.45 { Species::pick(rng.next()) } else { a };
    let n = FLOWERS.0 + (rng.next() * (FLOWERS.1 - FLOWERS.0) as f32) as usize;
    let mut out = Vec::with_capacity(n);
    for _ in 0..n * 2 {
        if out.len() >= n {
            break;
        }
        // Гуще к середине.
        let d = SPREAD * rng.next().sqrt();
        let p = center + Vec2::from_angle(rng.range(0.0, TAU)) * d;
        let y = if strict { bloom_ground(p) } else { crate::critters::ground(p) };
        let Some(y) = y else { continue };
        let species = if rng.next() < 0.6 { a } else { b };
        out.push(Flower {
            at: Vec3::new(p.x, y - 0.02, p.y),
            height: rng.range(0.78, 1.08),
            tilt: Vec2::new(rng.range(-0.18, 0.18), rng.range(-0.18, 0.18)),
            yaw: rng.range(0.0, TAU),
            species,
        });
    }
    out
}

/// Полянка в клетке сетки, если она там есть.
pub fn patch_at(cell: IVec2) -> Option<Patch> {
    let mut rng = hash_rng(cell.x, cell.y);
    let center = Vec2::new((cell.x as f32 + rng.range(0.2, 0.8)) * CELL, (cell.y as f32 + rng.range(0.2, 0.8)) * CELL);
    let roll = rng.next();
    let amber = terrain::amber_weight(center.x, center.y).clamp(0.0, 1.0);
    if roll >= PATCH_CHANCE + (PATCH_CHANCE_AMBER - PATCH_CHANCE) * amber {
        return lone_at(cell, &mut rng);
    }
    let cy = bloom_ground(center)?;
    // Номер больше не нужен (рой только у ульев), но число из `rng` берём, чтобы цветы не сдвинулись.
    let _ = rng.next();
    let flowers = bloom(&mut rng, center, true);
    (flowers.len() >= 4).then(|| Patch { center: Vec3::new(center.x, cy, center.y), flowers, bees: false, lone: false })
}

/// Одиночные цветы по клетке без полянки: разные виды, без пчёл.
fn lone_at(cell: IVec2, rng: &mut Rng) -> Option<Patch> {
    if rng.next() >= LONE_CHANCE {
        return None;
    }
    let n = LONE.0 + (rng.next() * (LONE.1 - LONE.0 + 1) as f32) as usize;
    let mut flowers = Vec::with_capacity(n);
    for _ in 0..n {
        let p = (cell.as_vec2() + Vec2::new(rng.range(0.05, 0.95), rng.range(0.05, 0.95))) * CELL;
        let species = Species::pick(rng.next());
        let (height, tilt, yaw) = (rng.range(0.78, 1.08), Vec2::new(rng.range(-0.18, 0.18), rng.range(-0.18, 0.18)), rng.range(0.0, TAU));
        if let Some(y) = bloom_ground(p) {
            flowers.push(Flower { at: Vec3::new(p.x, y - 0.02, p.y), height, tilt, yaw, species });
        }
    }
    let first = *flowers.first()?;
    let mid = (cell.as_vec2() + 0.5) * CELL;
    Some(Patch { center: Vec3::new(mid.x, first.at.y, mid.y), flowers, bees: false, lone: true })
}

// ---------- Модель ----------

fn ellipsoid(g: &mut Geo, c: Vec3, r: Vec3, (nu, nv): (usize, usize), col: impl Fn(Vec3) -> Rgb) {
    g.surface(nu, nv, true, |u, v| {
        let th = u * TAU;
        let ph = (v - 0.5) * PI;
        let d = Vec3::new(ph.cos() * th.cos(), ph.sin(), ph.cos() * th.sin());
        (c + d * r, shade(col(d), 0.88 + 0.12 * d.y))
    });
}

const STEM: Rgb = [0.24, 0.48, 0.16];
const LEAF: Rgb = [0.28, 0.56, 0.20];

/// Лепестки, середина и размер головки вида.
struct Look {
    petal: Rgb,
    tip: Rgb,
    heart: Rgb,
    count: usize,
    /// Длина и ширина лепестка, м.
    size: (f32, f32),
    /// Подъём лепестков (0 — плоско, больше — чашечкой).
    cup: f32,
    heart_r: f32,
}

fn look(s: Species) -> Look {
    match s {
        Species::Daisy => Look { petal: [0.96, 0.96, 0.92], tip: [0.92, 0.88, 0.90], heart: [0.98, 0.78, 0.12], count: 12, size: (0.042, 0.011), cup: 0.12, heart_r: 0.016 },
        Species::Buttercup => Look { petal: [1.0, 0.84, 0.10], tip: [1.0, 0.92, 0.35], heart: [0.80, 0.62, 0.08], count: 5, size: (0.026, 0.019), cup: 0.75, heart_r: 0.009 },
        Species::Cornflower => Look { petal: [0.28, 0.42, 0.95], tip: [0.45, 0.62, 1.0], heart: [0.30, 0.20, 0.55], count: 9, size: (0.030, 0.010), cup: 0.35, heart_r: 0.011 },
        Species::Poppy => Look { petal: [0.92, 0.14, 0.10], tip: [0.98, 0.30, 0.18], heart: [0.10, 0.08, 0.08], count: 4, size: (0.036, 0.030), cup: 0.55, heart_r: 0.010 },
        Species::Clover => Look { petal: [0.92, 0.52, 0.72], tip: [0.98, 0.78, 0.88], heart: [0.80, 0.40, 0.62], count: 14, size: (0.016, 0.006), cup: 1.1, heart_r: 0.017 },
    }
}

/// Один цветок в осях: основание стебля в нуле, стебель вверх по `dir`.
fn flower_geo(g: &mut Geo, f: &Flower) {
    flower_geo_scaled(g, f, HEAD_SCALE);
}

/// То же с размером головки `head_scale`.
fn flower_geo_scaled(g: &mut Geo, f: &Flower, head_scale: f32) {
    let l = look(f.species);
    let dir = Vec3::new(f.tilt.x, 1.0, f.tilt.y).normalize();
    let top = dir * f.height;
    // Стебель чуть изогнут: середина отклонена меньше верхушки.
    let mid = Vec3::Y * f.height * 0.5 + (dir - Vec3::Y) * f.height * 0.2;
    g.tube(Vec3::ZERO, mid, 0.011, 0.009, 5, STEM, None);
    g.tube(mid, top, 0.009, 0.007, 5, STEM, None);
    // Два листа внизу.
    for (k, h) in [(0.0f32, 0.18f32), (PI, 0.32)] {
        let a = f.yaw + k;
        let out = Vec3::new(a.cos(), 0.0, a.sin());
        let c = Vec3::Y * f.height * h + out * 0.06;
        let rot = Quat::from_rotation_arc(Vec3::X, (out + Vec3::Y * 0.5).normalize());
        g.at(Transform::from_translation(c).with_rotation(rot), |g| {
            ellipsoid(g, Vec3::ZERO, Vec3::new(0.07, 0.006, 0.02), (8, 5), |_| LEAF);
        });
    }
    // Головка смотрит вдоль стебля.
    let head = Transform::from_translation(top).with_rotation(Quat::from_rotation_arc(Vec3::Y, dir) * Quat::from_rotation_y(f.yaw)).with_scale(Vec3::splat(head_scale));
    g.at(head, |g| {
        if f.species == Species::Clover {
            // Клевер — шарик из мелких лепестков.
            ellipsoid(g, Vec3::Y * 0.01, Vec3::new(0.018, 0.020, 0.018), (9, 7), |d| mix(l.heart, l.tip, (d.y * 0.5 + 0.5).powf(1.5)));
            return;
        }
        for i in 0..l.count {
            let a = i as f32 / l.count as f32 * TAU;
            let out = Vec3::new(a.cos(), 0.0, a.sin());
            let along = (out + Vec3::Y * l.cup).normalize();
            let rot = Quat::from_rotation_arc(Vec3::X, along);
            g.at(Transform::from_translation(along * (l.size.0 * 0.85 + l.heart_r * 0.4)).with_rotation(rot), |g| {
                ellipsoid(g, Vec3::ZERO, Vec3::new(l.size.0, 0.0035, l.size.1), (7, 5), |d| mix(l.petal, l.tip, (d.x * 0.5 + 0.5).powi(2)));
            });
        }
        ellipsoid(g, Vec3::Y * 0.004, Vec3::new(l.heart_r, l.heart_r * 0.6, l.heart_r), (8, 6), |d| shade(l.heart, 0.85 + 0.15 * d.y));
    });
}

/// Цветок в руке и на земле (правки 2026-12-12c: «менее пиксельным»): прямой стебель ~17 см
/// от нуля вверх, головка помельче, чем на полянке. Альфа вершин — как у полянки (вид 8 не важен).
pub fn held_geo(s: Species) -> Geo {
    let mut g = Geo::default();
    g.kind = Some(0);
    let f = Flower { at: Vec3::ZERO, height: 0.17, tilt: Vec2::new(0.06, 0.0), yaw: 0.6, species: s };
    g.at(Transform::from_scale(Vec3::splat(1.0)), |g| flower_geo_scaled(g, &f, 1.25));
    g
}

/// Меш полянки для мира: в UV1 — качание на ветру и приминание под ногами (`foliage.wesl`), у земли ноль.
fn patch_mesh(p: &Patch) -> Mesh {
    let mut g = Geo::default();
    let mut sway: Vec<[f32; 2]> = Vec::new();
    for f in &p.flowers {
        let base = f.at - p.center;
        g.at(Transform::from_translation(base), |g| flower_geo(g, f));
        let from = sway.len();
        sway.extend(g.points().skip(from).map(|q| {
            let h = (q.y - base.y).max(0.0);
            [0.07 * h * h, (h * 1.15).clamp(0.002, 1.6)]
        }));
    }
    g.build().with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, sway)
}

/// Меш полянки в осях её середины.
#[cfg(test)]
pub fn patch_geo(p: &Patch) -> Geo {
    let mut g = Geo::default();
    g.kind = Some(8);
    for f in &p.flowers {
        g.at(Transform::from_translation(f.at - p.center), |g| flower_geo(g, f));
    }
    g
}

// ---------- В мире ----------

/// Полянка в мире. `cell` — клетка сетки (`None` — поставлена командой).
/// `flowers` — оставшиеся цветы, `idx` — их номера в плане полянки (для `Picked`).
#[derive(Component)]
pub struct FlowerPatch {
    pub cell: Option<IVec2>,
    center: Vec3,
    flowers: Vec<Flower>,
    idx: Vec<usize>,
}

/// Срезанные цветы: клетка полянки → номера цветов. До выхода из игры.
#[derive(Resource, Default)]
struct Picked(std::collections::HashMap<IVec2, std::collections::HashSet<usize>>);

/// `/bees`: поставить полянку здесь.
#[derive(Message, Clone, Copy, Debug)]
pub struct ForcedPatch(pub Vec2);

#[derive(Resource)]
struct FlowerMat(Handle<super::FoliageMaterial>);

fn setup(mut commands: Commands, mut materials: ResMut<Assets<super::FoliageMaterial>>, mut wind: ResMut<super::WindDriven>) {
    let mat = materials.add(super::foliage(StandardMaterial { perceptual_roughness: 0.8, reflectance: 0.15, double_sided: true, cull_mode: None, ..default() }));
    wind.1.push(mat.clone());
    commands.insert_resource(FlowerMat(mat));
}

/// Номера цветов полянки, которые сейчас видны: не срезаны и не под блоками.
fn growing(p: &Patch, gone: Option<&std::collections::HashSet<usize>>) -> Vec<usize> {
    (0..p.flowers.len())
        .filter(|i| gone.is_none_or(|g| !g.contains(i)))
        .filter(|&i| !super::built_over(p.flowers[i].at, 0.12, p.flowers[i].height + 0.1))
        .collect()
}

fn spawn_patch(commands: &mut Commands, meshes: &mut Assets<Mesh>, mat: &FlowerMat, mut p: Patch, cell: Option<IVec2>, picked: &Picked) {
    let gone = cell.and_then(|c| picked.0.get(&c));
    let idx = growing(&p, gone);
    p.flowers = idx.iter().map(|&i| p.flowers[i]).collect();
    if p.flowers.is_empty() {
        return;
    }
    let mesh = meshes.add(patch_mesh(&p));
    let spots = p.flowers.iter().map(|f| f.top()).collect();
    commands.spawn((
        FlowerPatch { cell, center: p.center, flowers: p.flowers.clone(), idx },
        BeeHome { spots, bees: p.bees, hive: false },
        Mesh3d(mesh),
        MeshMaterial3d(mat.0.clone()),
        Transform::from_translation(p.center),
        Visibility::default(),
        NotShadowCaster,
    ));
}

/// Раз в полсекунды: появляются ближние полянки, пропадают дальние.
#[allow(clippy::too_many_arguments)]
fn stream(
    mut commands: Commands,
    time: Res<Time>,
    mut clock: Local<f32>,
    mut meshes: ResMut<Assets<Mesh>>,
    mat: Res<FlowerMat>,
    player: Query<&Transform, With<Player>>,
    (patches, mut built): (Query<(Entity, &FlowerPatch, &Transform)>, (MessageReader<super::RegrowGrass>, MessageReader<crate::building::BuildSound>)),
    mut forced: MessageReader<ForcedPatch>,
    picked: Res<Picked>,
) {
    for f in forced.read() {
        let mut rng = Rng::new(time.elapsed().as_nanos() as u64);
        let flowers = bloom(&mut rng, f.0, false);
        if let Some(first) = flowers.first() {
            let center = Vec3::new(f.0.x, first.at.y, f.0.y);
            spawn_patch(&mut commands, &mut meshes, &mat, Patch { center, flowers, bees: true, lone: false }, None, &picked);
        }
    }
    // Рядом строили: полянка собирается заново — без цветов под блоками, а после сноса они возвращаются.
    let mut again = std::collections::HashSet::new();
    let own: Vec<IVec2> = built.1.read().map(|b| super::grass_chunk_of(b.at)).collect();
    let chunks: Vec<IVec2> = built.0.read().flat_map(|m| m.0.iter().copied()).chain(own).collect();
    if !chunks.is_empty() {
        for (e, fp, tf) in &patches {
            let near = chunks.iter().any(|c| {
                let lo = (*c * crate::world::CHUNK).as_vec2();
                let q = tf.translation.xz();
                q.distance(q.clamp(lo, lo + crate::world::CHUNK as f32)) < SPREAD + 1.0
            });
            // Трогаем, только если набор видных цветов поменялся: иначе пчёлы улетали бы от каждого блока рядом.
            let Some(cell) = fp.cell.filter(|_| near) else { continue };
            let Some(plan) = patch_at(cell) else { continue };
            if growing(&plan, picked.0.get(&cell)) != fp.idx && again.insert(e) {
                commands.entity(e).despawn();
            }
        }
    }
    *clock -= time.delta_secs();
    if *clock > 0.0 && again.is_empty() {
        return;
    }
    *clock = 0.5;
    let Ok(p) = player.single() else { return };
    let at = p.translation.xz();
    let mut have = std::collections::HashSet::new();
    for (e, fp, tf) in patches.iter().filter(|p| !again.contains(&p.0)) {
        if tf.translation.xz().distance(at) > HIDE {
            commands.entity(e).despawn();
        } else if let Some(c) = fp.cell {
            have.insert(c);
        }
    }
    // Под землёй (шахта, пещеры) наверху не появляются: их всё равно не видно.
    if p.translation.y < terrain::surface_y(at.x, at.y) - 6.0 {
        return;
    }
    let r = (SHOW / CELL).ceil() as i32 + 1;
    let c0 = (at / CELL).floor().as_ivec2();
    for dz in -r..=r {
        for dx in -r..=r {
            let cell = c0 + IVec2::new(dx, dz);
            if have.contains(&cell) {
                continue;
            }
            // Самая дальняя точка клетки тоже может быть ближе SHOW, поэтому смотрим по середине с запасом.
            let mid = (cell.as_vec2() + 0.5) * CELL;
            if mid.distance(at) > SHOW + CELL * 0.5 {
                continue;
            }
            if let Some(patch) = patch_at(cell)
                && patch.center.xz().distance(at) <= SHOW
            {
                spawn_patch(&mut commands, &mut meshes, &mat, patch, Some(cell), &picked);
            }
        }
    }
}

/// Цветы в круге покоса (`at`, `r`) — номера в `flowers`.
pub fn in_cut(flowers: &[Flower], at: Vec2, r: f32) -> Vec<usize> {
    (0..flowers.len()).filter(|&i| flowers[i].at.xz().distance(at) < r + 0.2).collect()
}

/// Коса или меч задели полянку: срезанные цветы — в инвентарь, полянка пересобирается.
fn harvest(
    mut commands: Commands,
    mut cuts: MessageReader<crate::nature::CutGrass>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut picked: ResMut<Picked>,
    mut patches: Query<(Entity, &mut FlowerPatch, &mut BeeHome, &mut Mesh3d)>,
    mut gain: MessageWriter<crate::inventory::Gain>,
) {
    for c in cuts.read() {
        for (e, mut fp, mut home, mut mesh) in &mut patches {
            if fp.center.xz().distance(c.at) > c.r + SPREAD + 0.5 {
                continue;
            }
            let hit = in_cut(&fp.flowers, c.at, c.r);
            if hit.is_empty() {
                continue;
            }
            for &i in hit.iter().rev() {
                let f = fp.flowers.remove(i);
                let n = fp.idx.remove(i);
                if let Some(cell) = fp.cell {
                    picked.0.entry(cell).or_default().insert(n);
                }
                gain.write(crate::inventory::Gain { item: crate::inventory::Item::Flower(f.species), count: 1, at: f.top(), wear: 0, mods: None });
            }
            if fp.flowers.is_empty() {
                commands.entity(e).despawn();
                continue;
            }
            let p = Patch { center: fp.center, flowers: fp.flowers.clone(), bees: home.bees, lone: false };
            mesh.0 = meshes.add(patch_mesh(&p));
            home.spots = p.flowers.iter().map(|f| f.top()).collect();
        }
    }
}

/// Вышли в меню — полянки пропадают (в новом мире свои).
fn leave_world(mut commands: Commands, screen: Res<crate::menu::Screen>, q: Query<Entity, With<FlowerPatch>>, mut picked: ResMut<Picked>) {
    if matches!(*screen, crate::menu::Screen::Main | crate::menu::Screen::Worlds | crate::menu::Screen::Create) {
        picked.0.clear();
        for e in &q {
            commands.entity(e).despawn();
        }
    }
}

pub struct FlowersPlugin;

impl Plugin for FlowersPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<ForcedPatch>()
            .init_resource::<Picked>()
            .add_systems(Startup, setup)
            .add_systems(Update, (stream.run_if(crate::menu::playing), harvest, leave_world));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn species_pick_covers_all() {
        for (i, s) in Species::ALL.iter().enumerate() {
            assert_eq!(Species::pick((i as f32 + 0.5) / Species::ALL.len() as f32), *s);
        }
        assert_eq!(Species::pick(1.0), Species::Clover);
    }

    #[test]
    fn every_species_builds_without_nan() {
        for s in Species::ALL {
            let f = Flower { at: Vec3::ZERO, height: 0.9, tilt: Vec2::new(0.1, -0.15), yaw: 1.0, species: s };
            let p = Patch { center: Vec3::ZERO, flowers: vec![f], bees: false, lone: false };
            let g = patch_geo(&p);
            assert!(g.verts() > 50, "{s:?}");
            for (tri, _) in g.triangles() {
                assert!(tri.iter().all(|v| v.is_finite()), "{s:?}");
            }
            assert!(f.top().y > 0.7);
        }
    }

    /// Полянки у лагеря (для снимков): `cargo test print_flower_spots -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn print_flower_spots() {
        let _lock = terrain::lock_seed(0);
        let mut n = 0;
        for z in -8..8 {
            for x in -8..8 {
                if let Some(p) = patch_at(IVec2::new(x, z))
                    && !p.lone
                    && n < 8
                {
                    n += 1;
                    println!("полянка {:.1},{:.1},{:.1} цветов {}", p.center.x, p.center.y, p.center.z, p.flowers.len());
                }
            }
        }
    }

    #[test]
    fn cut_takes_only_flowers_in_circle() {
        let f = |x: f32| Flower { at: Vec3::new(x, 0.0, 0.0), height: 0.9, tilt: Vec2::ZERO, yaw: 0.0, species: Species::Poppy };
        let list = [f(0.0), f(0.5), f(1.5), f(3.0)];
        assert_eq!(in_cut(&list, Vec2::ZERO, 1.2), vec![0, 1]);
        assert_eq!(in_cut(&list, Vec2::new(3.0, 0.0), 0.7), vec![3]);
        assert!(in_cut(&list, Vec2::new(10.0, 0.0), 1.2).is_empty());
    }

    #[test]
    fn patches_exist_and_repeat() {
        let _lock = terrain::lock_seed(0);
        let (mut found, mut lone) = (0, 0);
        for z in -20..20 {
            for x in -20..20 {
                let a = patch_at(IVec2::new(x, z));
                let b = patch_at(IVec2::new(x, z));
                assert_eq!(a.is_some(), b.is_some());
                if let (Some(a), Some(b)) = (a, b) {
                    assert_eq!(a.lone, b.lone);
                    assert!(!a.bees, "свой рой только у ульев");
                    if a.lone {
                        lone += 1;
                        assert!(a.flowers.len() <= LONE.1);
                        continue;
                    }
                    found += 1;
                    assert_eq!(a.flowers.len(), b.flowers.len());
                    assert_eq!(a.center, b.center);
                    assert!(a.flowers.iter().all(|f| f.at.xz().distance(a.center.xz()) <= SPREAD + 1e-3));
                }
            }
        }
        assert!(found > 20, "полянок слишком мало: {found}");
        assert!(lone > 20, "одиночных цветов слишком мало: {lone}");
    }
}
