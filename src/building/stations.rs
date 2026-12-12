//! Слесарный стол и стекольная печь: две клетки сетки рядом (главная и вторая), модель — отдельная сущность.
//! Занятость, столкновения, удары и сохранение — общие с блоками, см. `Part::mate` и `Grid::add`.

use super::blocks::Block;
use super::grid::{self, CELL, Part};
use crate::drops::{Aiming, Interact};
use crate::hands::voxel::Vox;
use crate::inventory::{ChestView, Inventory, InventoryUi};
use crate::nature::models::Builder;
use crate::player::PlayerCamera;
use crate::qol::light_sources::{LightProfile, LightSource};
use bevy::light::NotShadowCaster;
use bevy::platform::collections::HashSet;
use bevy::prelude::*;

/// Размер модели в кубиках: две клетки на одну на одну.
pub const SIZE: IVec3 = IVec3::new(26, 13, 13);
/// Сторона кубика, м.
const VOXEL: f32 = CELL * 2.0 / SIZE.x as f32;
/// Жерло печи: половина ширины, низ, верх, глубина.
const MOUTH: (i32, i32, i32, i32) = (5, 2, 8, 7);
const GLOW: LightProfile = LightProfile { color: Color::srgb(1.0, 0.55, 0.22), radius: 4.5, intensity: 12_000.0, flicker: 0.4 };
/// Станция «выскакивает» на месте столько секунд.
const POP: f32 = 0.12;

type Rgb = [f32; 3];

fn noise(p: IVec3) -> f32 {
    let mut h = (p.x as u32).wrapping_mul(0x8da6_b343) ^ (p.y as u32).wrapping_mul(0xd816_3841) ^ (p.z as u32).wrapping_mul(0xcb1a_b31f);
    h = (h ^ (h >> 13)).wrapping_mul(0x5bd1_e995);
    ((h ^ (h >> 15)) & 0xffff) as f32 / 65535.0
}

fn dim(c: Rgb, k: f32) -> Rgb {
    c.map(|v| v * k)
}

/// Стол: толстая столешница, тумба с ящиками, ноги, тиски и инструменты. Перёд — +Z.
fn locksmith(m: &mut Vox) {
    let s = SIZE;
    let wood: Rgb = [0.56, 0.38, 0.22];
    let dark: Rgb = [0.36, 0.23, 0.13];
    let iron: Rgb = [0.42, 0.44, 0.49];
    let shine: Rgb = [0.72, 0.74, 0.79];
    m.block(IVec3::new(0, 11, 0), IVec3::new(s.x - 1, 12, s.z - 1), |p| {
        let edge = p.y == 12 && (p.x == 0 || p.z == 0 || p.x == s.x - 1 || p.z == s.z - 1);
        if edge {
            [0.74, 0.54, 0.33]
        } else if p.z % 4 == 3 {
            dark
        } else {
            dim(wood, 0.95 + 0.2 * noise(IVec3::new(p.x / 4, 0, p.z / 4)))
        }
    });
    // Ноги, нижняя полка, тумба с тремя ящиками.
    for (x, z) in [(1, 1), (1, s.z - 3), (s.x - 3, 1), (s.x - 3, s.z - 3)] {
        m.block(IVec3::new(x, 0, z), IVec3::new(x + 1, 10, z + 1), |p| dim(dark, if p.y % 4 == 0 { 0.85 } else { 1.0 }));
    }
    m.block(IVec3::new(3, 2, 2), IVec3::new(14, 2, s.z - 3), |p| if p.z % 4 == 3 { dark } else { dim(wood, 0.8) });
    m.block(IVec3::new(15, 1, 1), IVec3::new(s.x - 2, 10, s.z - 2), |p| {
        let front = p.z == s.z - 2;
        let seam = (p.y - 1) % 3 == 0 || p.x == 15 || p.x == s.x - 2;
        if front && !seam && p.y % 3 == 0 && (18..=21).contains(&p.x) {
            shine
        } else if seam {
            dark
        } else {
            dim(wood, 0.82)
        }
    });
    // Железные уголки столешницы.
    for x in [0, s.x - 1] {
        m.block(IVec3::new(x, 11, s.z - 3), IVec3::new(x, 12, s.z - 1), |_| iron);
    }
    // Ящик с обрезками на полке.
    m.block(IVec3::new(5, 3, 4), IVec3::new(10, 5, 9), |p| if p.y == 5 && p.x > 5 && p.x < 10 && p.z > 4 && p.z < 9 { shine } else { dim(wood, 0.65) });
    // Тиски: основание, две губки, винт с рукоятью.
    m.block(IVec3::new(3, 13, 6), IVec3::new(8, 13, 10), |_| dim(iron, 0.8));
    m.block(IVec3::new(3, 14, 7), IVec3::new(8, 15, 8), |_| iron);
    m.block(IVec3::new(3, 14, 10), IVec3::new(8, 15, 11), |p| if p.y == 15 { shine } else { iron });
    m.block(IVec3::new(5, 14, 12), IVec3::new(6, 14, 13), |_| dim(iron, 0.9));
    m.block(IVec3::new(3, 14, 14), IVec3::new(8, 14, 14), |_| shine);
    // Молоток, напильник, замок.
    m.block(IVec3::new(12, 13, 3), IVec3::new(17, 13, 3), |_| [0.70, 0.50, 0.30]);
    m.block(IVec3::new(18, 13, 2), IVec3::new(19, 14, 4), |_| iron);
    m.block(IVec3::new(13, 13, 8), IVec3::new(19, 13, 8), |p| if p.x % 2 == 0 { shine } else { iron });
    m.block(IVec3::new(20, 13, 8), IVec3::new(22, 13, 8), |_| [0.52, 0.22, 0.13]);
    m.block(IVec3::new(22, 13, 3), IVec3::new(24, 13, 5), |_| [0.80, 0.62, 0.22]);
}

fn in_mouth(p: IVec3) -> bool {
    let (half, lo, hi, depth) = MOUTH;
    let dx = (2 * p.x + 1 - SIZE.x).abs() / 2;
    // Арка: верхние углы срезаны.
    let w = match hi - p.y {
        0 => half - 3,
        1 => half - 1,
        _ => half,
    };
    p.y >= lo && p.y <= hi && dx < w && p.z > SIZE.z - 1 - depth
}

/// Печь: кирпичная кладка, арка с жерлом, труба, стекло на крыше. Перёд — +Z.
fn kiln(m: &mut Vox) {
    let s = SIZE;
    let brick = |p: IVec3, along: i32| -> Rgb {
        let row = p.y / 3;
        let k = along + row % 2 * 3;
        if p.y % 3 == 2 || k % 6 == 5 {
            [0.33, 0.28, 0.27]
        } else {
            dim([0.64, 0.33, 0.24], 0.82 + 0.34 * noise(IVec3::new(k / 6, row, 5)))
        }
    };
    m.block(IVec3::ZERO, s - 1, |p| {
        if p.y == s.y - 1 {
            brick(IVec3::new(0, p.x, 0), p.z)
        } else {
            brick(p, if p.x == 0 || p.x == s.x - 1 { p.z } else { p.x })
        }
    });
    let body = m.retain(|p| !in_mouth(p));
    *m = body;
    // Каменная арка и копоть внутри.
    let rim = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::new(1, -1, 0), IVec3::new(-1, -1, 0)];
    for x in 0..s.x {
        for y in 0..s.y - 1 {
            let p = IVec3::new(x, y, s.z - 1);
            if !in_mouth(p) && rim.iter().any(|d| in_mouth(p + *d)) {
                m.set(p, if (x + y) % 3 == 0 { [0.48, 0.49, 0.52] } else { [0.60, 0.61, 0.64] });
            }
            for z in s.z - 1 - MOUTH.3..s.z - 1 {
                let p = IVec3::new(x, y, z);
                if !in_mouth(p) && grid::DIRS.iter().any(|d| in_mouth(p + *d)) {
                    m.set(p, dim([0.22, 0.16, 0.14], 0.8 + 0.4 * noise(p)));
                }
            }
        }
    }
    // Труба сзади и готовое стекло на крыше.
    m.block(IVec3::new(18, s.y, 1), IVec3::new(22, s.y + 4, 5), |p| if p.y == s.y + 4 { [0.50, 0.50, 0.53] } else { brick(p, p.x + p.z) });
    let hole = m.retain(|p| p.y <= s.y + 1 || !((19..=21).contains(&p.x) && (2..=4).contains(&p.z)));
    *m = hole;
    for (x, h, c) in [(4, 2, [0.55, 0.86, 0.80]), (8, 3, [0.62, 0.88, 0.95])] {
        m.block(IVec3::new(x, s.y, 7), IVec3::new(x + 1, s.y + h, 8), |p| if p.x == x && p.y > s.y { [0.88, 0.99, 0.98] } else { c });
    }
}

/// Раскалённое нутро печи: светящийся меш.
fn embers(m: &mut Vox) {
    let back = SIZE.z - MOUTH.3;
    for x in 0..SIZE.x {
        for y in MOUTH.1..=MOUTH.2 {
            let p = IVec3::new(x, y, back);
            if in_mouth(p) {
                let k = (y - MOUTH.1) as f32 / (MOUTH.2 - MOUTH.1) as f32 + (noise(p) - 0.5) * 0.5;
                m.set(p, if k < 0.25 { [1.0, 0.92, 0.55] } else if k < 0.65 { [1.0, 0.62, 0.18] } else { [0.85, 0.30, 0.08] });
            }
            if y == MOUTH.1 {
                for z in back..SIZE.z - 1 {
                    let p = IVec3::new(x, y, z);
                    if in_mouth(p) && noise(p) > 0.35 {
                        m.set(p, if noise(p) > 0.75 { [1.0, 0.75, 0.25] } else { [0.80, 0.28, 0.08] });
                    }
                }
            }
        }
    }
}

/// Модель станции (угол в нуле), с жаром — для иконки и руки.
pub fn model(block: Block) -> Vox {
    let mut m = Vox::default();
    if block == Block::Kiln {
        kiln(&mut m);
        embers(&mut m);
    } else {
        locksmith(&mut m);
    }
    m
}

/// Середина основания в нуле.
/// Угол гладкой модели станции (как сдвиг у кубиковой в `mesh`).
const SMOOTH_AT: Vec3 = Vec3::new(-(SIZE.x / 2) as f32 * VOXEL, 0.0, -CELL * 0.5);

#[allow(dead_code)]
fn mesh(m: &Vox, noise: f32) -> Mesh {
    let mut b = Builder::default();
    m.shifted(IVec3::new(-SIZE.x / 2, 0, 0)).build(&mut b, VOXEL, Vec3::new(0.0, 0.0, -CELL * 0.5), noise);
    b.build()
}

#[derive(Resource)]
struct StationAssets {
    body: [Handle<Mesh>; 2],
    glow: Handle<Mesh>,
    mat: Handle<StandardMaterial>,
    hot: Handle<StandardMaterial>,
}

/// Модель станции в мире.
#[derive(Component)]
pub struct Station {
    cell: IVec3,
    part: Part,
    age: f32,
}

pub fn plugin(app: &mut App) {
    app.add_systems(Startup, setup).add_systems(
        Update,
        (
            (sync, pop).chain(),
            offer.in_set(Aiming),
            open.after(Aiming).after(crate::inventory::toggle).run_if(crate::menu::playing),
            flicker,
            command,
        ),
    );
}

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>) {
    let (mut lock, mut oven, mut fire) = (Vox::default(), Vox::default(), Vox::default());
    locksmith(&mut lock);
    kiln(&mut oven);
    embers(&mut fire);
    commands.insert_resource(StationAssets {
        // В мире — гладкие модели (этап B правок 2026-12-10); кубики `lock`/`oven`/`fire` проверяет тест.
        body: [meshes.add(super::smooth_parts::locksmith(SMOOTH_AT, VOXEL)), meshes.add(super::smooth_parts::kiln(SMOOTH_AT, VOXEL))],
        glow: meshes.add(super::smooth_parts::kiln_embers(SMOOTH_AT, VOXEL)),
        mat: mats.add(StandardMaterial { perceptual_roughness: 0.95, reflectance: 0.1, ..default() }),
        hot: mats.add(StandardMaterial { unlit: true, ..default() }),
    });
}

/// Середина основания и поворот модели.
fn place(cell: IVec3, part: Part) -> Transform {
    let mate = part.mate(cell).map_or(cell, |m| m.0);
    let mid = (grid::world_center(cell) + grid::world_center(mate)) * 0.5 - Vec3::Y * CELL * 0.5;
    Transform::from_translation(mid).with_rotation(Quat::from_rotation_y(f32::from(part.orient & 3) * std::f32::consts::FRAC_PI_2))
}

/// Модели ровно там, где станции в сетке.
fn sync(mut commands: Commands, assets: Res<StationAssets>, q: Query<(Entity, &Station)>, mut seen: Local<Option<u32>>) {
    // Без построек (`None`) моделей тоже нет.
    let rev = grid::with(|g| g.revision);
    if rev == *seen {
        return;
    }
    *seen = rev;
    let want: Vec<(IVec3, Part)> = grid::with(|g| g.models().filter(|m| m.1.block.station()).collect()).unwrap_or_default();
    let mut have = HashSet::new();
    for (e, s) in &q {
        if want.contains(&(s.cell, s.part)) {
            have.insert(s.cell);
        } else {
            commands.entity(e).despawn();
        }
    }
    for (cell, part) in want.into_iter().filter(|w| !have.contains(&w.0)) {
        let oven = part.block == Block::Kiln;
        let mut e = commands.spawn((
            Station { cell, part, age: 0.0 },
            Mesh3d(assets.body[usize::from(oven)].clone()),
            MeshMaterial3d(assets.mat.clone()),
            place(cell, part).with_scale(Vec3::splat(0.85)),
            Visibility::Visible,
        ));
        if oven {
            e.with_children(|c| {
                c.spawn((Mesh3d(assets.glow.clone()), MeshMaterial3d(assets.hot.clone()), NotShadowCaster));
                c.spawn((LightSource::new(GLOW), Transform::from_xyz(0.0, CELL * 0.45, CELL * 0.7)));
            });
        }
    }
}

fn pop(time: Res<Time>, mut q: Query<(&mut Station, &mut Transform)>) {
    for (mut s, mut tf) in &mut q {
        if s.age < POP {
            s.age += time.delta_secs();
            let k = 1.0 - (1.0 - (s.age / POP).min(1.0)).powi(3);
            tf.scale = Vec3::splat(0.85 + 0.15 * k);
        }
    }
}

/// Мягкое мерцание жерла ступеньками.
fn flicker(time: Res<Time>, assets: Res<StationAssets>, mut mats: ResMut<Assets<StandardMaterial>>, mut last: Local<u32>, q: Query<(), With<Station>>) {
    let step = (time.elapsed_secs() * 7.0) as u32;
    if q.is_empty() || *last == step {
        return;
    }
    *last = step;
    if let Some(mut m) = mats.get_mut(&assets.hot) {
        let k = 0.86 + 0.14 * noise(IVec3::new(step as i32, 3, 9));
        m.base_color = Color::linear_rgb(k, k, k);
    }
}

fn offer(camera: Query<&GlobalTransform, With<PlayerCamera>>, q: Query<(Entity, &Station)>, mut interact: ResMut<Interact>) {
    let Ok(cam) = camera.single() else { return };
    if q.is_empty() {
        return;
    }
    let Some(hit) = grid::ray(cam.translation(), cam.forward().as_vec3(), crate::drops::REACH).filter(|h| h.part.block.station()) else {
        return;
    };
    let master = hit.part.master(hit.cell);
    if let Some((e, s)) = q.iter().find(|(_, s)| s.cell == master) {
        interact.offer(e, hit.t, format!("[E] {} — крафт", s.part.block.name()));
    }
}

/// E по станции — окно 3×3. Порядок с `toggle` — как в `craft::use_station`.
#[allow(clippy::too_many_arguments)]
fn open(
    keys: Res<ButtonInput<KeyCode>>,
    interact: Res<Interact>,
    chat: Res<crate::chat::ChatState>,
    q: Query<&Station>,
    mut ui: ResMut<InventoryUi>,
    mut inv: ResMut<Inventory>,
    mut chest: ResMut<ChestView>,
    mut books: ResMut<crate::books::Books>,
    mut was_open: Local<bool>,
) {
    let before = std::mem::replace(&mut *was_open, ui.open);
    if !keys.just_pressed(KeyCode::KeyE) || before || ui.open || chat.open {
        return;
    }
    let Some(s) = interact.target.and_then(|e| q.get(e).ok()) else { return };
    books.station = false;
    chest.bench_open = Some(s.part.block);
    crate::inventory::set_open(&mut ui, &mut inv, true);
}

/// `/build open locksmith|kiln` — окно станции (для снимков).
fn command(
    mut cmds: MessageReader<crate::chat::ChatCommand>,
    mut ui: ResMut<InventoryUi>,
    mut inv: ResMut<Inventory>,
    mut chest: ResMut<ChestView>,
) {
    for c in cmds.read() {
        let Some(block) = c.0.trim().strip_prefix("build open").and_then(|s| Block::from_id(s.trim())).filter(|b| b.station()) else {
            continue;
        };
        chest.bench_open = Some(block);
        crate::inventory::set_open(&mut ui, &mut inv, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::building::grid::Grid;
    use crate::building::shapes;

    #[test]
    fn two_cells_in_every_rotation() {
        for rot in 0..4u16 {
            for block in [Block::Locksmith, Block::Kiln] {
                let c = IVec3::new(15, 3, 0);
                let part = Part { block, mask: shapes::FULL, orient: rot };
                let (other, second) = part.mate(c).unwrap();
                assert_eq!((other - c).abs().element_sum(), 1);
                assert_eq!(second.mate(other), Some((c, part)));
                assert_eq!((part.master(c), second.master(other)), (c, c));
                let mut g = Grid::default();
                assert!(g.add(c, part));
                assert_eq!((g.mask(c), g.mask(other)), (shapes::FULL, shapes::FULL));
                assert!(!g.add(other, Part { block: Block::Stone, mask: shapes::SLAB_LOW, orient: 1 }));
                assert_eq!(g.models().collect::<Vec<_>>(), vec![(c, part)]);
                // Ломается с любой половины и целиком.
                for hit in [c, other] {
                    assert!(g.remove(hit, 5).is_some());
                    assert!(g.is_empty() && g.models().next().is_none());
                    assert!(g.add(c, part));
                }
                // Занята вторая клетка — не встаёт.
                let mut g = Grid::default();
                g.add(other, Part { block: Block::StoneSlab, mask: shapes::SLAB_HIGH, orient: 1 });
                assert!(!g.add(c, part) && g.mask(c) == 0);
                // Модель лежит ровно на своих клетках, перёд — к игроку.
                let tf = place(c, part);
                let half = Vec3::X * CELL * 0.5;
                let (a, b) = (tf.transform_point(-half), tf.transform_point(half));
                let cells = [a, b].map(|p| grid::world_cell(p + Vec3::Y * 0.1));
                assert!(cells.contains(&c) && cells.contains(&other));
                let look = [Vec3::NEG_Z, Vec3::NEG_X, Vec3::Z, Vec3::X][rot as usize];
                assert!((tf.rotation * Vec3::Z).dot(look) < -0.99);
                assert_eq!(block.pose(Vec3::Y, Vec3::ZERO, look, 0).1, rot);
            }
        }
    }

    #[test]
    fn model_fits_its_cells_and_mouth_is_open() {
        for b in [Block::Locksmith, Block::Kiln] {
            let (lo, hi) = model(b).bounds();
            assert!(lo == IVec3::ZERO && hi.x == SIZE.x - 1, "{lo} {hi}");
        }
        let mut m = Vox::default();
        kiln(&mut m);
        assert!(!m.has(IVec3::new(SIZE.x / 2, 5, SIZE.z - 1)) && m.has(IVec3::new(0, 5, SIZE.z - 1)));
    }
}
