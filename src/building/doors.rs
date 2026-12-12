//! Двери и люки: занимают клетки целиком (`FULL`), а бьют, открывают и держат тело по тонкому полотну.
//! Вид сетки: перёд — +Z, поворот `orient & 3` как у станций. Полотно двери — у ближней к игроку грани,
//! петли люка — у дальней. Модель — отдельная сущность с началом в оси петель.

use super::DoorSound;
use super::blocks::{Block, Form};
use super::grid::{self, CELL, Part};
use crate::drops::{Aiming, Interact};
use crate::hands::voxel::Vox;
use crate::inventory::{InventoryUi, Notice};
use crate::player::{Player, PlayerCamera};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use std::f32::consts::FRAC_PI_2;

/// Бит поворота: открыто.
pub const OPEN: u16 = 8;
/// Бит поворота: петли двери справа, люк в верхней половине клетки.
pub const FAR: u16 = 16;
/// Кубиков на клетку и толщина полотна в кубиках.
const N: i32 = 16;
const THICK: i32 = 3;
const T: f32 = THICK as f32 / N as f32;
const DOOR_SECS: f32 = 0.25;
const TRAP_SECS: f32 = 0.2;
const POP: f32 = 0.12;

pub fn is_open(part: Part) -> bool {
    part.block.hinged() && part.orient & OPEN != 0
}

/// Повернуть точку клетки вокруг её середины на четверти (как `Quat::from_rotation_y`).
pub(super) fn turn(p: Vec3, rot: u16) -> Vec3 {
    (0..rot & 3).fold(p, |p, _| Vec3::new(p.z, p.y, 1.0 - p.x))
}

/// Полотно в клетке 0..1 (у двери — в каждой из двух клеток).
pub fn panel(part: Part) -> (Vec3, Vec3) {
    let (open, far) = (part.orient & OPEN != 0, part.orient & FAR != 0);
    let (lo, hi) = match (part.block.form(), open, far) {
        (Form::Door, false, _) => (Vec3::new(0.0, 0.0, 1.0 - T), Vec3::ONE),
        (Form::Door, true, false) => (Vec3::ZERO, Vec3::new(T, 1.0, 1.0)),
        (Form::Door, true, true) => (Vec3::new(1.0 - T, 0.0, 0.0), Vec3::ONE),
        (_, true, _) => (Vec3::ZERO, Vec3::new(1.0, 1.0, T)),
        (_, false, false) => (Vec3::ZERO, Vec3::new(1.0, T, 1.0)),
        (_, false, true) => (Vec3::new(0.0, 1.0 - T, 0.0), Vec3::ONE),
    };
    let (a, b) = (turn(lo, part.orient), turn(hi, part.orient));
    (a.min(b), a.max(b))
}

/// Поворот при установке: `at` — точка прицела в клетке, `rot` — куда смотрит игрок.
pub fn orient(form: Form, normal: Vec3, at: Vec3, rot: u16) -> u16 {
    let far = match form {
        Form::Door => {
            let right = Quat::from_rotation_y(f32::from(rot) * FRAC_PI_2) * Vec3::X;
            (at - 0.5).dot(right) > 0.0
        }
        _ if normal.y.abs() > 0.5 => normal.y < 0.0,
        _ => at.y >= 0.5,
    };
    rot | if far { FAR } else { 0 }
}

type Rgb = [f32; 3];
const FRAME: Rgb = [0.47, 0.31, 0.17];
const MAPLE_FRAME: Rgb = [0.52, 0.25, 0.15];
const IRON: Rgb = [0.38, 0.39, 0.44];
const SHINE: Rgb = [0.62, 0.64, 0.70];
const BRASS: Rgb = [0.85, 0.66, 0.24];

/// Дерево полотна: пальма или клён.
fn wood(block: Block) -> bool {
    block.base() == Block::MaplePlanks
}

/// Доска: волокна вдоль, светлая кромка, тёмная щель.
fn board(across: i32, along: i32, maple: bool) -> Rgb {
    let k = across.rem_euclid(4);
    let h = super::blocks::noise(across, along / 3, 21);
    if maple {
        let c = super::blocks::MAPLE_PLANKS;
        return match k {
            3 => c[0],
            _ if h < 0.22 => c[1],
            0 => c[2],
            _ => c[3],
        };
    }
    match k {
        3 => [0.42, 0.28, 0.15],
        _ if h < 0.22 => [0.62, 0.43, 0.24],
        0 => [0.86, 0.67, 0.42],
        _ => [0.76, 0.56, 0.33],
    }
}

/// Дверь: рама, доски, окошко крестом, железные петли, ручка. Петли слева, у `right` — справа.
fn door(right: bool, maple: bool) -> Vox {
    let frame = if maple { MAPLE_FRAME } else { FRAME };
    let mut m = Vox::default();
    let mut set = |x: i32, y: i32, z: i32, c: Rgb| m.set(IVec3::new(if right { N - 1 - x } else { x }, y, z), c);
    for x in 0..N {
        for y in 0..N * 2 {
            let window = (4..12).contains(&x) && (20..28).contains(&y);
            let bar = x == 7 || x == 8 || y == 23 || y == 24;
            if window && !bar {
                continue;
            }
            let rim = !(2..N - 2).contains(&x) || !(2..N * 2 - 2).contains(&y) || (15..17).contains(&y);
            let near_window = (3..13).contains(&x) && (19..29).contains(&y);
            // Перемычки окна тоньше полотна.
            let depth = if window { 1..2 } else { 0..THICK };
            for z in depth {
                let hinge = x < 6 && [5, 6, 29, 30].contains(&y) && z != 1;
                let c = if hinge {
                    if x == 4 || x == 1 { SHINE } else { IRON }
                } else if near_window || rim {
                    frame.map(|v| v * if (x + y) % 5 == 0 { 0.88 } else { 1.0 })
                } else {
                    board(x, y, maple)
                };
                set(x, y, z, c);
            }
        }
    }
    for z in [-1, THICK] {
        for y in 12..15 {
            set(13, y, z, if y == 14 { [1.0, 0.86, 0.48] } else { BRASS });
        }
    }
    m
}

/// Люк: доски поперёк петель, рама, две железные полосы, кольцо. Петли — у z = 0.
fn trapdoor(maple: bool) -> Vox {
    let frame = if maple { MAPLE_FRAME } else { FRAME };
    let mut m = Vox::default();
    m.block(IVec3::ZERO, IVec3::new(N - 1, THICK - 1, N - 1), |p| {
        let rim = p.x == 0 || p.z == 0 || p.x == N - 1 || p.z == N - 1;
        let strap = (p.x == 3 || p.x == 12) && p.z < 13 && p.y != 1;
        if strap {
            if p.z % 4 == 1 { SHINE } else { IRON }
        } else if rim {
            frame
        } else {
            board(p.x, p.z, maple)
        }
    });
    for y in [THICK, -1] {
        for x in 6..=9 {
            for z in 10..13 {
                if z != 11 || x == 6 || x == 9 {
                    m.set(IVec3::new(x, y, z), BRASS);
                }
            }
        }
    }
    m
}

/// Модель для иконки и руки (угол в нуле).
pub fn model(block: Block) -> Vox {
    if block.form() == Form::Door { door(false, wood(block)) } else { trapdoor(wood(block)) }
}

/// Ось петель в клетке (0..1) при нулевом повороте.
fn pivot(form: Form, far: bool) -> Vec3 {
    let h = T * 0.5;
    match (form, far) {
        (Form::Door, false) => Vec3::new(h, 0.0, 1.0 - h),
        (Form::Door, true) => Vec3::new(1.0 - h, 0.0, 1.0 - h),
        (_, false) => Vec3::new(0.5, h, h),
        (_, true) => Vec3::new(0.5, 1.0 - h, h),
    }
}

/// Где угол модели в клетке: полотно двери прижато к +Z, верхний люк — к потолку.
fn corner(form: Form, far: bool) -> Vec3 {
    match (form, far) {
        (Form::Door, _) => Vec3::Z * (1.0 - T),
        (_, true) => Vec3::Y * (1.0 - T),
        _ => Vec3::ZERO,
    }
}

/// Место модели: `k` — насколько открыта (0..1).
fn pose(cell: IVec3, part: Part, k: f32) -> Transform {
    let (form, far) = (part.block.form(), part.orient & FAR != 0);
    let a = k * FRAC_PI_2;
    let swing = match (form, far) {
        (Form::Door, false) => Quat::from_rotation_y(a),
        (Form::Door, true) => Quat::from_rotation_y(-a),
        (_, false) => Quat::from_rotation_x(-a),
        (_, true) => Quat::from_rotation_x(a),
    };
    let rot = Quat::from_rotation_y(f32::from(part.orient & 3) * FRAC_PI_2);
    let at = grid::world_center(cell) + rot * ((pivot(form, far) - 0.5) * CELL);
    Transform::from_translation(at).with_rotation(rot * swing)
}

#[derive(Resource)]
struct DoorAssets {
    /// (дверь ли, `FAR`, клён ли).
    meshes: HashMap<(bool, bool, bool), Handle<Mesh>>,
    mat: Handle<StandardMaterial>,
}

/// Полотно в мире.
#[derive(Component)]
struct Leaf {
    cell: IVec3,
    part: Part,
    /// Насколько открыто сейчас, 0..1.
    k: f32,
    age: f32,
}

pub fn plugin(app: &mut App) {
    app.add_systems(Startup, setup).add_systems(
        Update,
        (
            (sync, swing).chain(),
            offer.in_set(Aiming),
            use_door
                .run_if(crate::menu::playing)
                .run_if(crate::rules::not_spectator)
                .after(Aiming)
                .after(crate::inventory::toggle)
                .before(sync),
        ),
    );
}

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>) {
    let mut list = HashMap::default();
    for form in [Form::Door, Form::Trapdoor] {
        for (far, maple) in [(false, false), (true, false), (false, true), (true, true)] {
            // В мире — гладкие доски и рама (этап B правок 2026-12-10); кубики только в руке и на значке.
            let at = (corner(form, far) - pivot(form, far)) * CELL;
            let frame = if maple { MAPLE_FRAME } else { FRAME };
            let boards = if maple { [super::blocks::MAPLE_PLANKS[3], super::blocks::MAPLE_PLANKS[1]] } else { [[0.76, 0.56, 0.33], [0.62, 0.43, 0.24]] };
            let mesh = if form == Form::Door { super::smooth_parts::door(at, CELL / N as f32, far, frame, boards) } else { super::smooth_parts::trapdoor(at, CELL / N as f32, frame, boards) };
            list.insert((form == Form::Door, far, maple), meshes.add(mesh));
        }
    }
    let mat = mats.add(StandardMaterial { perceptual_roughness: 0.95, reflectance: 0.1, ..default() });
    commands.insert_resource(DoorAssets { meshes: list, mat });
}

/// Модели ровно там, где двери в сетке; открытость приходит из сетки.
fn sync(mut commands: Commands, assets: Res<DoorAssets>, mut q: Query<(Entity, &mut Leaf)>, mut seen: Local<Option<u32>>) {
    let rev = grid::with(|g| g.revision);
    if rev == *seen {
        return;
    }
    *seen = rev;
    let mut want: HashMap<IVec3, Part> = grid::with(|g| g.models().filter(|m| m.1.block.hinged()).collect()).unwrap_or_default();
    for (e, mut l) in &mut q {
        let same = |p: &Part| p.block == l.part.block && (p.orient ^ l.part.orient) & !OPEN == 0;
        match want.get(&l.cell).copied().filter(same) {
            Some(p) => {
                want.remove(&l.cell);
                l.part = p;
            }
            None => commands.entity(e).despawn(),
        }
    }
    for (cell, part) in want {
        let k = f32::from(u8::from(is_open(part)));
        let mesh = assets.meshes[&(part.block.form() == Form::Door, part.orient & FAR != 0, wood(part.block))].clone();
        commands.spawn((
            Leaf { cell, part, k, age: 0.0 },
            Mesh3d(mesh),
            MeshMaterial3d(assets.mat.clone()),
            pose(cell, part, k).with_scale(Vec3::splat(0.85)),
            Visibility::Visible,
        ));
    }
}

fn swing(time: Res<Time>, mut q: Query<(&mut Leaf, &mut Transform)>) {
    for (mut l, mut tf) in &mut q {
        let goal = f32::from(u8::from(is_open(l.part)));
        if l.k == goal && l.age >= POP {
            continue;
        }
        let secs = if l.part.block.form() == Form::Door { DOOR_SECS } else { TRAP_SECS };
        let step = time.delta_secs() / secs;
        l.k += (goal - l.k).clamp(-step, step);
        l.age += time.delta_secs();
        let k = l.k * l.k * (3.0 - 2.0 * l.k);
        let pop = 1.0 - (1.0 - (l.age / POP).min(1.0)).powi(3);
        *tf = pose(l.cell, l.part, k).with_scale(Vec3::splat(0.85 + 0.15 * pop));
    }
}

fn offer(camera: Query<&GlobalTransform, With<PlayerCamera>>, q: Query<(Entity, &Leaf)>, mut interact: ResMut<Interact>) {
    if q.is_empty() {
        return;
    }
    let Ok(cam) = camera.single() else { return };
    let Some(hit) = grid::ray(cam.translation(), cam.forward().as_vec3(), crate::drops::REACH).filter(|h| h.part.block.hinged()) else {
        return;
    };
    let master = hit.part.master(hit.cell);
    if let Some((e, l)) = q.iter().find(|(_, l)| l.cell == master) {
        interact.offer(e, hit.t, format!("[ПКМ] {}: {}", l.part.block.name(), if is_open(hit.part) { "закрыть" } else { "открыть" }));
    }
}

/// Закроется ли полотно прямо на игроке (`feet` в метрах).
fn blocks_player(cell: IVec3, part: Part, feet: Vec3) -> bool {
    let shut = Part { orient: part.orient & !OPEN, ..part };
    shut.cells(cell).any(|c| super::placement::box_hits_player(c, panel(shut), feet / CELL))
}

#[allow(clippy::too_many_arguments)]
fn use_door(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    interact: Res<Interact>,
    chat: Res<crate::chat::ChatState>,
    ui: Res<InventoryUi>,
    q: Query<&Leaf>,
    player: Query<&Transform, With<Player>>,
    mut notice: ResMut<Notice>,
    mut sound: MessageWriter<DoorSound>,
    mut was_open: Local<bool>,
) {
    // E, который закрыл окно, дверь не трогает.
    let before = std::mem::replace(&mut *was_open, ui.open);
    // ПКМ открывает (с Shift ПКМ ставит блок на дверь), E тоже работает.
    let rmb = mouse.just_pressed(MouseButton::Right) && !shift(&keys);
    if !(keys.just_pressed(KeyCode::KeyE) || rmb) || before || ui.open || chat.open {
        return;
    }
    let Some(l) = interact.target.and_then(|e| q.get(e).ok()) else { return };
    if is_open(l.part) && player.single().is_ok_and(|p| blocks_player(l.cell, l.part, p.translation)) {
        notice.0 = Some("Ты стоишь в проёме".into());
        return;
    }
    if let Some(part) = grid::with_mut(|g| g.toggle(l.cell)).flatten() {
        sound.write(DoorSound { open: is_open(part), block: part.block, at: grid::world_center(l.cell) });
    }
}

/// Зажат ли Shift: тогда ПКМ по двери ставит блок, а не открывает.
pub fn shift(keys: &ButtonInput<KeyCode>) -> bool {
    keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight])
}

/// Смотрит ли камера прямо на дверь или люк (ПКМ без Shift тогда открывает их).
pub fn aimed(cam: &GlobalTransform) -> bool {
    grid::ray(cam.translation(), cam.forward().as_vec3(), crate::drops::REACH).is_some_and(|h| h.part.block.hinged())
}

/// Открыть или закрыть всё (`/build toggle`, для снимков).
pub fn toggle_all() {
    grid::with_mut(|g| {
        let all: Vec<IVec3> = g.models().filter(|m| m.1.block.hinged()).map(|m| m.0).collect();
        for c in all {
            g.toggle(c);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::building::grid::Grid;
    use crate::building::{colliders, shapes};

    fn part(block: Block, orient: u16) -> Part {
        Part { block, mask: shapes::FULL, orient }
    }

    const ORIENTS: [u16; 8] = [0, 1, 2, 3, FAR, FAR | 1, FAR | 2, FAR | 3];

    #[test]
    fn door_takes_two_cells_and_toggles_both() {
        let c = IVec3::new(15, 15, 0);
        let up = c + IVec3::Y;
        for o in ORIENTS {
            let p = part(Block::Door, o);
            let mut g = Grid::default();
            assert!(g.add(c, p));
            assert_eq!((g.mask(c), g.mask(up)), (shapes::FULL, shapes::FULL));
            assert_eq!(g.cover(c, true), 0, "соседние грани видны");
            assert!(!g.fits(c, shapes::pillar(0)));
            for (hit, open) in [(c, true), (up, false)] {
                let now = g.toggle(hit).unwrap();
                assert_eq!(is_open(now), open);
                let both = [c, up].map(|c| g.cell(c).unwrap().parts[0]);
                assert!(both.iter().all(|p| is_open(*p) == open) && both[1].mate(up) == Some((c, both[0])));
                assert_eq!(g.models().collect::<Vec<_>>(), vec![(c, both[0])]);
            }
            // Ломается с любой половины и открытой, и закрытой.
            for hit in [c, up] {
                g.toggle(c);
                assert!(g.remove(hit, 3).is_some() && g.is_empty() && g.models().next().is_none());
                assert!(g.add(c, p));
            }
        }
        let mut g = Grid::default();
        g.add(up, part(Block::Stone, 1));
        assert!(!g.add(c, part(Block::Door, 0)) && g.mask(c) == 0);
        assert!(g.add(c, part(Block::Trapdoor, 0)) && is_open(g.toggle(c).unwrap()));
        assert!(g.toggle(up).is_none(), "камень не открывается");
        assert!(g.remove(c, 0).is_some() && g.models().next().is_none());
    }

    /// Нарисованное полотно совпадает с тем, по которому бьют.
    #[test]
    fn model_lies_exactly_on_its_panel() {
        let c = IVec3::new(-2, 4, 3);
        for block in [Block::Door, Block::Trapdoor] {
            for o in ORIENTS {
                for open in [0, OPEN] {
                    let p = part(block, o | open);
                    let (form, far) = (block.form(), o & FAR != 0);
                    let tf = pose(c, p, f32::from(u8::from(open != 0)));
                    let from = (corner(form, far) - pivot(form, far)) * CELL;
                    let size = if form == Form::Door { Vec3::new(1.0, 1.0, T) } else { Vec3::new(1.0, T, 1.0) };
                    let ends = [from, from + size * CELL].map(|v| tf.transform_point(v) / CELL - c.as_vec3());
                    let (lo, hi) = panel(p);
                    assert!(ends[0].min(ends[1]).distance(lo) < 1e-4 && ends[0].max(ends[1]).distance(hi) < 1e-4, "{p:?} {ends:?} {lo} {hi}");
                }
            }
        }
    }

    #[test]
    fn hinge_and_half_follow_the_aim() {
        for (rot, look) in [Vec3::NEG_Z, Vec3::NEG_X, Vec3::Z, Vec3::X].into_iter().enumerate() {
            let right = look.cross(Vec3::Y);
            for (side, far) in [(1.0, FAR), (-1.0, 0)] {
                let at = Vec3::new(0.5, 0.0, 0.5) + right * 0.3 * side;
                let o = Block::Door.pose(Vec3::Y, at, look, 0);
                assert_eq!(o, (shapes::FULL, rot as u16 | far));
                // Закрытая — у ближней грани, открытая — у стороны петель.
                let mid = |o: u16| {
                    let (lo, hi) = panel(part(Block::Door, o));
                    (lo + hi) * 0.5 - 0.5
                };
                assert!(mid(o.1).dot(look) < -0.3 && mid(o.1 | OPEN).dot(right) * side > 0.3);
            }
            let trap = |n, y| Block::Trapdoor.pose(n, Vec3::new(0.5, y, 0.5), look, 0).1 & FAR != 0;
            assert_eq!([trap(Vec3::Y, 0.9), trap(Vec3::NEG_Y, 0.1), trap(-look, 0.2), trap(-look, 0.8)], [false, true, false, true]);
        }
    }

    #[test]
    fn open_door_lets_through_but_can_be_hit() {
        // Игрок смотрит на −Z, дверь в клетке (0,0,0).
        let mut g = Grid::default();
        g.add(IVec3::ZERO, part(Block::Door, 0));
        let body = |g: &Grid| colliders::near(g, Vec3::ZERO, Vec3::new(0.99, 1.99, 0.99)).len();
        assert_eq!(body(&g), 2);
        let ray = |g: &Grid, x: f32| g.ray(Vec3::new(x, 0.5, 3.0), Vec3::NEG_Z, 5.0);
        assert!((ray(&g, 0.5).unwrap().t - 2.0).abs() < 1e-4);
        g.toggle(IVec3::ZERO);
        assert!(body(&g) == 0 && ray(&g, 0.5).is_none());
        assert!(ray(&g, 0.1).is_some(), "по открытому полотну попасть можно");
        let feet = Vec3::new(0.5, 0.0, 0.9) * CELL;
        assert!(blocks_player(IVec3::ZERO, part(Block::Door, OPEN), feet));
        assert!(!blocks_player(IVec3::ZERO, part(Block::Door, OPEN), feet + Vec3::Z * 2.0));
    }
}
