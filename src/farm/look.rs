//! Вид грядок: почва с бороздами по настоящему рельефу и посевы — готовые гладкие модели, по нескольку
//! вариантов на культуру и стадию. Почва соседних клеток — одно пятно с неровным краем (`super::cover`):
//! меш у клетки свой, но квадратики сетки делятся между клетками без щелей и наложений (`owner`).

use super::{Crop, Farm, SOIL, STAGES, center, cover};
use crate::building::ghost::{GhostAssets, GhostMaterial};
use crate::player::Player;
use crate::structures::geo::{Geo, Rgb, mix, shade};
use crate::world::terrain;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::prelude::*;
use std::collections::{HashMap, HashSet};
use std::f32::consts::{PI, TAU};

/// Ближе — появляется, дальше — пропадает, м.
const SHOW: f32 = 90.0;
const HIDE: f32 = 110.0;
/// Борозд на грядке, высота почвы и гребня над ней, м.
const ROWS: usize = 3;
const LIFT: f32 = 0.035;
const RIDGE: f32 = 0.075;
/// Делений сетки почвы на метр и на сколько делений она выходит за клетку.
const GRID: i32 = 14;
const OUT: i32 = 7;
/// Вариантов модели одной стадии.
const VARIANTS: usize = 3;

/// Грядка в мире (клетка).
#[derive(Component)]
pub struct PlotView(pub IVec2);

#[derive(Resource)]
struct Kit {
    soil: Handle<StandardMaterial>,
    wet: Handle<StandardMaterial>,
    plant: Handle<StandardMaterial>,
    crops: HashMap<(Crop, u8), Vec<Handle<Mesh>>>,
    ghosts: HashMap<Crop, Handle<Mesh>>,
}

/// Призрак посева на грядке под взглядом.
#[derive(Component)]
struct SeedGhost;

pub fn plugin(app: &mut App) {
    app.add_systems(Startup, setup).add_systems(Update, (sync, seed_ghost));
}

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>) {
    let mut crops = HashMap::new();
    for c in Crop::ALL {
        for s in 0..STAGES {
            let list: Vec<Handle<Mesh>> = (0..VARIANTS).map(|v| meshes.add(crop_geo(c, s, v as u32).build())).collect();
            crops.insert((c, s), list);
        }
    }
    let soil = mats.add(StandardMaterial { perceptual_roughness: 0.95, reflectance: 0.05, ..default() });
    // Влажная земля темнее и чуть блестит.
    let wet = mats.add(StandardMaterial { base_color: Color::srgb(0.66, 0.62, 0.62), perceptual_roughness: 0.55, reflectance: 0.35, ..default() });
    let plant = mats.add(StandardMaterial { perceptual_roughness: 0.8, reflectance: 0.15, double_sided: true, cull_mode: None, ..default() });
    let ghosts = Crop::ALL.into_iter().map(|c| (c, meshes.add(ghost_mesh(c)))).collect();
    commands.spawn((SeedGhost, Mesh3d::default(), MeshMaterial3d::<GhostMaterial>::default(), Transform::default(), Visibility::Hidden, NotShadowCaster, NotShadowReceiver));
    commands.insert_resource(Kit { soil, wet, plant, crops, ghosts });
}

/// Выросшие растения для призрака: шейдеру призрака нужны края граней, у листьев их нет.
fn ghost_mesh(c: Crop) -> Mesh {
    let mut m = crop_geo(c, STAGES - 1, 0).build();
    let n = m.count_vertices();
    m.insert_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.3f32, 0.3]; n]);
    m.insert_attribute(Mesh::ATTRIBUTE_COLOR, vec![[0.0f32; 4]; n]);
    m
}

/// Поворот посевов по склону.
fn lie(cell: IVec2) -> Quat {
    let p = cell.as_vec2();
    let y = |dx: f32, dz: f32| terrain::surface_y(p.x + dx, p.y + dz);
    let n = Vec3::new(y(-0.4, 0.0) - y(0.4, 0.0), 0.8, y(0.0, -0.4) - y(0.0, 0.4)).normalize_or(Vec3::Y);
    Quat::from_rotation_arc(Vec3::Y, n)
}

/// Высота почвы над землёй по вскопанности `cov`: гребни вдоль X слегка петляют, край сходит в землю.
fn soil_lift(p: Vec2, cov: f32) -> f32 {
    let bend = (terrain::fbm(p.x * 0.9, p.y * 0.9, 2, 4414) - 0.5) * 0.16;
    let wave = 0.5 + 0.5 * ((p.y + bend) * ROWS as f32 * TAU).cos();
    let lump = (terrain::fbm(p.x * 5.0, p.y * 5.0, 2, 4415) - 0.5) * 0.05;
    let k = ((cov - SOIL) / 0.18).clamp(0.0, 1.0);
    let k = k * k * (3.0 - 2.0 * k);
    -0.05 + (LIFT + 0.05 + RIDGE * wave + lump) * k
}

/// Середина гребня `row` по ширине клетки (−0,5..0,5) — туда и сажают.
fn ridge(row: usize) -> f32 {
    (row as f32 - (ROWS / 2) as f32) / ROWS as f32
}

/// Чей квадратик сетки с серединой `p`: ближайшей вскопанной клетки (при равенстве — меньшей).
fn owner(p: Vec2, has: &impl Fn(IVec2) -> bool) -> Option<IVec2> {
    let c = p.round().as_ivec2();
    (-1..=1)
        .flat_map(|dz| (-1..=1).map(move |dx| c + IVec2::new(dx, dz)))
        .filter(|n| has(*n))
        .min_by(|a, b| {
            let d = |n: &IVec2| (n.as_vec2().distance_squared(p) * 1e4).round();
            d(a).total_cmp(&d(b)).then((a.x, a.y).cmp(&(b.x, b.y)))
        })
}

/// Почва клетки в осях её середины.
fn soil_geo(cell: IVec2, has: impl Fn(IVec2) -> bool) -> Geo {
    let mut g = Geo::default();
    g.kind = Some(0);
    let c = center(cell);
    let n = (GRID + OUT * 2 + 1) as usize;
    // Вершина сетки в мире: общая для всех клеток.
    let at = |i: usize, j: usize| cell.as_vec2() - 0.5 + (Vec2::new(i as f32, j as f32) - OUT as f32) / GRID as f32;
    let cov: Vec<f32> = (0..n * n).map(|k| cover(at(k % n, k / n), &has)).collect();
    let height = |p: Vec2, cov: f32| terrain::surface_y(p.x, p.y) + soil_lift(p, cov);
    let keep = |i: usize, j: usize| {
        [(0, 0), (1, 0), (0, 1), (1, 1)].iter().any(|(a, b)| cov[(j + b) * n + i + a] > SOIL) && owner(at(i, j) + 0.5 / GRID as f32, &has) == Some(cell)
    };
    g.field(n, n, keep, |i, j| {
        let p = at(i, j);
        let k = cov[j * n + i];
        let y = height(p, k);
        const D: f32 = 0.05;
        let slope = |d: Vec2| height(p + d, cover(p + d, &has)) - height(p - d, cover(p - d, &has));
        let normal = Vec3::new(-slope(Vec2::X * D), 2.0 * D, -slope(Vec2::Y * D)).normalize_or(Vec3::Y);
        (Vec3::new(p.x - c.x, y - c.y, p.y - c.z), normal, soil_color(p, soil_lift(p, k)))
    });
    // Комья и камешки поверх.
    let mut d = Dice((cell.x as u32).wrapping_mul(0x8da6_b343) ^ (cell.y as u32).wrapping_mul(0xd816_3841) | 1);
    for k in 0..16 {
        let p = cell.as_vec2() + Vec2::new(d.range(-0.6, 0.6), d.range(-0.6, 0.6));
        let cov = cover(p, &has);
        if cov < SOIL + 0.05 || owner(p, &has) != Some(cell) {
            continue;
        }
        let r = d.range(0.016, 0.045);
        let col = if k % 8 == 0 { [0.52, 0.48, 0.43] } else { shade(soil_color(p, LIFT + RIDGE), d.range(0.75, 1.1)) };
        let at = Vec3::new(p.x - c.x, height(p, cov) - c.y + r * 0.25, p.y - c.z);
        ball(&mut g, at, Vec3::new(r * d.range(0.9, 1.4), r * 0.75, r), (7, 5), |_| col);
    }
    g
}

/// Цвет почвы: сырая тёмная земля в бороздах, подсохшие гребни, тёплые и холодные пятна.
fn soil_color(p: Vec2, lift: f32) -> Rgb {
    let top = ((lift - LIFT) / RIDGE).clamp(0.0, 1.0);
    let big = terrain::fbm(p.x * 0.7, p.y * 0.7, 2, 4416);
    let fine = terrain::fbm(p.x * 9.0, p.y * 9.0, 2, 4417);
    let c = mix([0.17, 0.105, 0.065], [0.37, 0.245, 0.15], (top * 0.65 + (fine - 0.5) * 0.9 + 0.12).clamp(0.0, 1.0));
    mix(c, [0.31, 0.17, 0.10], big * 0.35)
}

/// Простые случайные числа варианта.
struct Dice(u32);

impl Dice {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 8) as f32 / 16_777_216.0
    }

    fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.next()
    }
}

fn ball(g: &mut Geo, c: Vec3, r: Vec3, (nu, nv): (usize, usize), col: impl Fn(Vec3) -> Rgb) {
    g.surface(nu, nv, true, |u, v| {
        // Не до самого полюса: там нормаль вырождается и остаётся чёрная точка.
        let (th, ph) = (u * TAU, (v - 0.5) * PI * 0.97);
        let d = Vec3::new(ph.cos() * th.cos(), ph.sin(), ph.cos() * th.sin());
        (c + d * r, shade(col(d), 0.86 + 0.14 * d.y))
    });
}

/// Лист-лодочка от `from` в сторону `dir` длиной `len`, к концу опускается.
fn leaf(g: &mut Geo, from: Vec3, dir: Vec3, (len, width): (f32, f32), droop: f32, c: Rgb) {
    let side = dir.cross(Vec3::Y).normalize_or(Vec3::X);
    g.surface(5, 3, true, |u, v| {
        let w = (u * PI).sin().max(0.12) * width;
        let k = (v - 0.5) * 2.0;
        let p = from + dir * len * u - Vec3::Y * droop * len * u * u + side * w * k * 0.5 + Vec3::Y * k.abs() * w * 0.18;
        (p, shade(c, 0.82 + 0.25 * u - 0.10 * (1.0 - k.abs())))
    });
}

/// Модель посева в осях середины клетки (земля на y = 0).
fn crop_geo(crop: Crop, stage: u8, variant: u32) -> Geo {
    let mut g = Geo::default();
    g.kind = Some(0);
    let mut d = Dice(0x51ED ^ (variant * 977 + stage as u32 * 131 + crop as u32 * 7919));
    let k = stage as f32 / (STAGES - 1) as f32;
    let per_row = match crop {
        Crop::Wheat => 4,
        Crop::Potato => 2,
        Crop::Carrot | Crop::Radish => 3,
    };
    for row in 0..ROWS {
        for i in 0..per_row {
            // Не по линейке: через ряд со сдвигом и вразброс.
            let shift = (row % 2) as f32 * 0.3 / per_row as f32 - 0.15 / per_row as f32;
            let x = ((i as f32 + 0.5) / per_row as f32 - 0.5) * 0.9 + shift + d.range(-0.06, 0.06);
            let at = Vec3::new(x, LIFT + RIDGE * 0.6, ridge(row) * 0.94 + d.range(-0.04, 0.04));
            let turn = Quat::from_rotation_y(d.range(0.0, TAU));
            let size = Vec3::splat(d.range(0.86, 1.12));
            g.at(Transform::from_translation(at).with_rotation(turn).with_scale(size), |g| match crop {
                Crop::Wheat => wheat(g, stage, k, &mut d),
                Crop::Potato => potato(g, stage, k, &mut d),
                Crop::Carrot => carrot(g, stage, k, &mut d),
                Crop::Radish => radish(g, stage, k, &mut d),
            });
        }
    }
    g
}

fn wheat(g: &mut Geo, stage: u8, k: f32, d: &mut Dice) {
    let (green, gold): (Rgb, Rgb) = ([0.36, 0.62, 0.18], [0.90, 0.70, 0.26]);
    let c = mix(green, gold, if stage == 3 { 1.0 } else { k * 0.25 });
    let h = [0.10, 0.34, 0.62, 0.74][stage as usize];
    for s in 0..if stage == 0 { 2 } else { 3 } {
        let a = s as f32 * 2.1 + d.range(-0.3, 0.3);
        let out = Vec3::new(a.cos(), 0.0, a.sin());
        let tall = h * d.range(0.88, 1.08);
        let lean = out * tall * if stage == 3 { 0.20 } else { 0.12 };
        let mid = Vec3::Y * tall * 0.55 + lean * 0.35;
        let top = Vec3::Y * tall + lean;
        g.tube(out * 0.012, mid, 0.011, 0.009, 5, shade(c, 0.85), None);
        g.tube(mid, top, 0.009, 0.006, 5, c, None);
        if stage >= 1 {
            leaf(g, mid * 0.7, (out.cross(Vec3::Y) + Vec3::Y * 0.8).normalize(), (tall * 0.42, 0.035), 0.5, shade(c, 0.95));
        }
        if stage >= 2 {
            // Колос: зёрна одно над другим и ость.
            let dir = (top - mid).normalize();
            let len = if stage == 3 { 0.17 } else { 0.11 };
            let grain: Rgb = if stage == 3 { [0.96, 0.78, 0.34] } else { [0.56, 0.72, 0.28] };
            for j in 0..5 {
                let t = j as f32 / 4.0;
                let w = 0.026 * (1.0 - 0.45 * t);
                ball(g, top + dir * len * t, Vec3::new(w, 0.028, w), (6, 5), |n| shade(grain, 0.85 + 0.2 * n.y));
            }
            g.tube(top + dir * len, top + dir * (len + 0.06), 0.004, 0.001, 3, shade(grain, 0.9), None);
        }
    }
}

fn potato(g: &mut Geo, stage: u8, k: f32, d: &mut Dice) {
    let c = mix([0.22, 0.48, 0.16], [0.56, 0.60, 0.22], if stage == 3 { 0.6 } else { 0.0 });
    let h = 0.07 + 0.30 * k;
    let n = [3, 5, 8, 8][stage as usize];
    g.tube(Vec3::ZERO, Vec3::Y * h * 0.7, 0.014, 0.008, 5, shade(c, 0.8), None);
    for i in 0..n {
        let a = i as f32 * 2.4 + d.range(-0.2, 0.2);
        let y = h * (0.25 + 0.65 * i as f32 / n as f32);
        let dir = Vec3::new(a.cos(), 0.55, a.sin()).normalize();
        leaf(g, Vec3::Y * y, dir, ((0.06 + 0.13 * k) * d.range(0.9, 1.15), 0.035 + 0.06 * k), 0.55, c);
    }
    if stage == 2 {
        // Цветёт.
        for i in 0..3 {
            let a = i as f32 * 2.1;
            let at = Vec3::new(a.cos() * 0.05, h * 0.95, a.sin() * 0.05);
            for p in 0..5 {
                let b = p as f32 / 5.0 * TAU;
                ball(g, at + Vec3::new(b.cos(), 0.0, b.sin()) * 0.014, Vec3::new(0.012, 0.005, 0.012), (6, 4), |_| [0.95, 0.92, 0.98]);
            }
            ball(g, at + Vec3::Y * 0.005, Vec3::splat(0.008), (6, 4), |_| [0.98, 0.80, 0.22]);
        }
    }
    if stage == 3 {
        // Созрела: ботва желтеет, клубни показались из земли.
        for i in 0..2 {
            let a = i as f32 * 2.6 + 0.4;
            let at = Vec3::new(a.cos() * 0.10, -0.005, a.sin() * 0.06);
            ball(g, at, Vec3::new(0.055, 0.042, 0.045), (9, 7), |n| if n.x * n.z > 0.2 { [0.66, 0.50, 0.28] } else { [0.80, 0.64, 0.38] });
        }
    }
}

fn carrot(g: &mut Geo, stage: u8, k: f32, d: &mut Dice) {
    let c: Rgb = mix([0.34, 0.66, 0.22], [0.26, 0.56, 0.18], k);
    let h = 0.08 + 0.24 * k;
    for i in 0..[2, 4, 6, 7][stage as usize] {
        let a = i as f32 * 2.4 + d.range(-0.2, 0.2);
        let out = Vec3::new(a.cos(), 0.0, a.sin());
        let top = Vec3::Y * h * d.range(0.85, 1.1) + out * h * 0.38;
        g.tube(out * 0.006, top, 0.007, 0.004, 4, shade(c, 0.85), None);
        // Перистый лист: мелкие листочки парами вдоль черешка.
        let side = out.cross(Vec3::Y);
        for j in 1..=if stage == 0 { 1 } else { 3 } {
            let p = top * (0.45 + 0.18 * j as f32);
            for s in [-1.0, 1.0] {
                leaf(g, p, (side * s + out * 0.5 + Vec3::Y * 0.5).normalize(), (0.035 + 0.035 * k, 0.018), 0.3, c);
            }
        }
    }
    if stage >= 2 {
        let r = if stage == 3 { 0.036 } else { 0.020 };
        ball(g, Vec3::Y * 0.004, Vec3::new(r, r * 0.9, r), (9, 6), |_| [0.98, 0.50, 0.14]);
    }
}

fn radish(g: &mut Geo, stage: u8, k: f32, d: &mut Dice) {
    let c: Rgb = [0.34, 0.64, 0.24];
    for i in 0..[2, 4, 5, 6][stage as usize] {
        let a = i as f32 * 2.4 + d.range(-0.2, 0.2);
        let dir = Vec3::new(a.cos(), 1.1, a.sin()).normalize();
        leaf(g, Vec3::ZERO, dir, ((0.07 + 0.15 * k) * d.range(0.9, 1.1), 0.03 + 0.05 * k), 0.45, shade(c, d.range(0.9, 1.1)));
    }
    if stage >= 2 {
        let r = if stage == 3 { 0.048 } else { 0.026 };
        ball(g, Vec3::Y * r * 0.25, Vec3::splat(r), (10, 8), |n| mix([0.80, 0.12, 0.28], [0.95, 0.30, 0.46], n.y * 0.5 + 0.5));
    }
}

/// Ставит и обновляет грядки рядом с игроком.
#[allow(clippy::too_many_arguments)]
fn sync(
    mut commands: Commands,
    time: Res<Time>,
    mut farm: ResMut<Farm>,
    kit: Res<Kit>,
    mut meshes: ResMut<Assets<Mesh>>,
    player: Query<&Transform, With<Player>>,
    views: Query<(Entity, &PlotView)>,
    mut next: Local<f32>,
) {
    let due = time.elapsed_secs() >= *next;
    if farm.look.is_empty() && !due {
        return;
    }
    let Ok(p) = player.single() else { return };
    let at = p.translation.xz();
    let changed = std::mem::take(&mut farm.bypass_change_detection().look);
    if due {
        *next = time.elapsed_secs() + 0.5;
    }
    let mut have = HashSet::new();
    for (e, v) in &views {
        if !farm.plots.contains_key(&v.0) || changed.contains(&v.0) || v.0.as_vec2().distance(at) > HIDE {
            commands.entity(e).despawn();
        } else {
            have.insert(v.0);
        }
    }
    for (&cell, plot) in &farm.plots {
        if have.contains(&cell) || cell.as_vec2().distance(at) > SHOW {
            continue;
        }
        let mat = if plot.wet() { &kit.wet } else { &kit.soil };
        let mut e = commands.spawn((
            PlotView(cell),
            Mesh3d(meshes.add(soil_geo(cell, |c| farm.plots.contains_key(&c)).build())),
            MeshMaterial3d(mat.clone()),
            Transform::from_translation(center(cell)),
            NotShadowCaster,
        ));
        if let Some(list) = plot.crop.and_then(|c| kit.crops.get(&(c, plot.stage()))) {
            let h = (cell.x as u32).wrapping_mul(0x8da6_b343) ^ (cell.y as u32).wrapping_mul(0xd816_3841);
            // Гребни у всех грядок идут вдоль X, поэтому поворот — только на пол-оборота.
            let turn = if h >> 9 & 1 == 0 { 0.0 } else { PI };
            e.with_child((
                Mesh3d(list[(h >> 4) as usize % list.len()].clone()),
                MeshMaterial3d(kit.plant.clone()),
                Transform::from_rotation(lie(cell) * Quat::from_rotation_y(turn)),
                NotShadowCaster,
            ));
        }
    }
}

/// Семена в руке: на пустой грядке под взглядом — что вырастет, на занятой — то же красным.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn seed_ghost(
    farm: Res<Farm>,
    kit: Res<Kit>,
    inv: Res<crate::inventory::Inventory>,
    captured: Res<crate::player::MouseCaptured>,
    (ui, chat): (Res<crate::inventory::InventoryUi>, Res<crate::chat::ChatState>),
    rules: Res<crate::rules::Rules>,
    ghosts: Option<Res<GhostAssets>>,
    camera: Query<&GlobalTransform, With<crate::player::PlayerCamera>>,
    mut ghost: Query<(&mut Mesh3d, &mut MeshMaterial3d<GhostMaterial>, &mut Transform, &mut Visibility), With<SeedGhost>>,
) {
    let (Ok((mut mesh, mut mat, mut tf, mut vis)), Some(ghosts)) = (ghost.single_mut(), ghosts) else { return };
    let spot = ((captured.0 && !chat.open || crate::shot::active()) && !ui.open && !rules.spectator()).then(|| {
        let crop = Crop::from_seed(inv.held()?)?;
        let cam = camera.single().ok()?;
        let (cell, _) = super::looked_cell(cam.translation(), cam.forward().as_vec3())?;
        Some((crop, cell, farm.plots.get(&cell)?.crop.is_none()))
    });
    let Some((crop, cell, free)) = spot.flatten() else {
        vis.set_if_neq(Visibility::Hidden);
        return;
    };
    let Some(want) = kit.ghosts.get(&crop) else { return };
    if mesh.0 != *want {
        mesh.0 = want.clone();
    }
    let look = if free { &ghosts.good } else { &ghosts.bad };
    if mat.0 != *look {
        mat.0 = look.clone();
    }
    // Чуть крупнее: на занятой грядке призрак не сливается с посевом.
    let at = Transform::from_translation(center(cell)).with_rotation(lie(cell)).with_scale(Vec3::splat(1.04));
    if *tf != at {
        *tf = at;
    }
    vis.set_if_neq(Visibility::Visible);
}

/// Модели для просмотра (`model_sheet`).
#[cfg(test)]
pub fn sheet() -> Vec<(String, Mesh)> {
    Crop::ALL.into_iter().flat_map(|c| (0..STAGES).map(move |s| (format!("{c:?} {s}"), crop_geo(c, s, 1).build()))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crop_models_are_sound_and_grow() {
        for c in Crop::ALL {
            let mut last = 0.0;
            for s in 0..STAGES {
                let mut top: f32 = 0.0;
                for v in 0..VARIANTS as u32 {
                    let tris = crop_geo(c, s, v).triangles();
                    assert!(!tris.is_empty() && tris.len() < 12_000, "{c:?} {s}: {}", tris.len());
                    for p in tris.iter().flat_map(|t| t.0) {
                        assert!(p.is_finite(), "{c:?} {s}: NaN");
                        assert!(p.x.abs() < 0.85 && p.z.abs() < 0.85, "{c:?} {s}: за клеткой {p}");
                        top = top.max(p.y);
                    }
                }
                assert!(top > last, "{c:?}: стадия {s} не выше прежней ({top} и {last})");
                last = top;
            }
        }
    }

    /// Соседние клетки делят почву без щелей и наложений: каждый квадратик ровно у одной.
    #[test]
    fn soil_of_neighbours_has_no_overlap() {
        let _s = terrain::lock_seed(0);
        let has = |c: IVec2| c == IVec2::new(-120, -110) || c == IVec2::new(-119, -110) || c == IVec2::new(-119, -109);
        let mut seen = HashSet::new();
        for cell in [IVec2::new(-120, -110), IVec2::new(-119, -110), IVec2::new(-119, -109)] {
            let geo = soil_geo(cell, has);
            let tris = geo.triangles();
            assert!(tris.len() > 200, "{}", tris.len());
            for (t, _) in &tris {
                assert!(t.iter().all(|p| p.is_finite()));
            }
            let c = center(cell);
            let n = GRID + OUT * 2;
            for k in 0..n * n {
                let p = cell.as_vec2() - 0.5 + (Vec2::new((k % n) as f32, (k / n) as f32) - OUT as f32 + 0.5) / GRID as f32;
                if cover(p, has) > SOIL && owner(p, &has) == Some(cell) {
                    assert!(seen.insert((p * 1000.0).round().as_ivec2()), "{p} дважды, {c}");
                }
            }
        }
    }
}
