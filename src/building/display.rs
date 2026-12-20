//! Что стоит на пьедестале и висит в рамке (Update 6.2, этап 3): любой предмет, одна штука.
//! E с предметом в руке — поставить, E ещё раз — забрать. Стопка хранится в сетке (`Grid::shown`),
//! со всем износом и улучшениями: сохранение — строка `show`, сеть — `grid::Op::Show`.
//! Сломанная подставка отдаёт предмет тому, кто сломал (`breaking`).

use super::blocks::Block;
use super::decor::{FRAME_BACK, PEDESTAL_TOP};
use super::grid::{self, CELL, Part};
use crate::camp::underground::{GEM_SIZE, GemLook};
use crate::drops::{Aiming, Interact};
use crate::inventory::{Gain, Inventory, InventoryUi, Item, Stack};
use crate::player::PlayerCamera;
use bevy::light::NotShadowCaster;
use bevy::mesh::VertexAttributeValues;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use std::f32::consts::FRAC_PI_2;

/// Самая длинная сторона предмета, м.
const ON_PEDESTAL: f32 = 0.42;
const IN_FRAME: f32 = 0.5;
/// Покачивание на пьедестале, как у надписи в титрах (`sector::ending::sway_at`): наклон, сдвиг и периоды, с.
const SWAY: f32 = 0.09;
const SWAY_PERIOD: f32 = 5.0;
const DRIFT: f32 = 0.02;
/// Полных оборотов в секунду.
const TURN: f32 = 0.12;
const DRIFT_PERIOD: f32 = 6.4;
/// Дальше этого предмет не качается, м.
const SWAY_FAR: f32 = 24.0;
/// Предмет в рамке не толще этого, м: целиком внутри рамы, сбоку не торчит.
const FRAME_ROOM: f32 = 0.05;

/// Подставка в мире; предмет — её дочерняя модель.
#[derive(Component)]
struct Stand {
    cell: IVec3,
    part: Part,
    shown: Option<Stack>,
}

/// Предмет на пьедестале крутится на полный круг и покачивается вокруг этого места; второе — свой сдвиг по времени.
#[derive(Component)]
struct Swaying(Vec3, f32);

/// Меш, середина и размеры.
type Shape = (Handle<Mesh>, Vec3, Vec3);

#[derive(Resource, Default)]
struct DisplayAssets {
    meshes: HashMap<(Item, [u8; 3]), Shape>,
    mat: Handle<StandardMaterial>,
}

pub fn plugin(app: &mut App) {
    app.init_resource::<DisplayAssets>().add_systems(Startup, setup).add_systems(
        Update,
        (
            (sync, sway).chain(),
            offer.in_set(Aiming),
            swap.run_if(crate::menu::playing).run_if(crate::rules::not_spectator).after(Aiming).after(crate::inventory::toggle).before(sync),
        ),
    );
}

fn setup(mut assets: ResMut<DisplayAssets>, mut mats: ResMut<Assets<StandardMaterial>>) {
    assets.mat = mats.add(StandardMaterial { perceptual_roughness: 0.9, reflectance: 0.2, ..default() });
}

pub fn holds(block: Block) -> bool {
    matches!(block, Block::Pedestal | Block::Frame)
}

fn shape(assets: &mut DisplayAssets, meshes: &mut Assets<Mesh>, s: &Stack) -> Shape {
    assets
        .meshes
        .entry((s.item, s.mods.parts))
        .or_insert_with(|| {
            let mesh = crate::hands::models::item_with(s.item, s.mods.parts);
            let (mut lo, mut hi) = (Vec3::MAX, Vec3::MIN);
            if let Some(VertexAttributeValues::Float32x3(v)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION) {
                for p in v {
                    lo = lo.min(Vec3::from(*p));
                    hi = hi.max(Vec3::from(*p));
                }
            }
            if lo.x > hi.x {
                (lo, hi) = (Vec3::splat(-0.1), Vec3::splat(0.1));
            }
            (meshes.add(mesh), (lo + hi) * 0.5, (hi - lo).max(Vec3::splat(1e-3)))
        })
        .clone()
}

/// Где предмет от середины пола клетки (до поворота подставки): у пьедестала — его середина, у рамки — задник.
fn spot(block: Block) -> Vec3 {
    if block == Block::Frame { Vec3::new(0.0, CELL * 0.5, -CELL * 0.5 + FRAME_BACK) } else { Vec3::Y * (PEDESTAL_TOP + ON_PEDESTAL * 0.5 + 0.03) }
}

fn sync(mut commands: Commands, mut assets: ResMut<DisplayAssets>, mut meshes: ResMut<Assets<Mesh>>, q: Query<(Entity, &Stand)>, mut seen: Local<Option<u32>>) {
    let rev = grid::with(|g| g.revision);
    if rev == *seen {
        return;
    }
    *seen = rev;
    let mut want: HashMap<IVec3, (Part, Option<Stack>)> =
        grid::with(|g| g.models().filter(|m| holds(m.1.block)).map(|(c, p)| (c, (p, g.shown(c)))).collect()).unwrap_or_default();
    for (e, s) in &q {
        if want.get(&s.cell) == Some(&(s.part, s.shown)) {
            want.remove(&s.cell);
        } else {
            commands.entity(e).despawn();
        }
    }
    for (cell, (part, shown)) in want {
        let rot = Quat::from_rotation_y(f32::from(part.orient & 3) * FRAC_PI_2);
        let floor = grid::world_center(cell) - Vec3::Y * CELL * 0.5;
        let mut e = commands.spawn((Stand { cell, part, shown }, Transform::from_translation(floor + rot * spot(part.block)).with_rotation(rot), Visibility::Visible));
        let Some(stack) = shown else { continue };
        let phase = (cell.x * 7 + cell.z * 13) as f32 * 0.37;
        let frame = part.block == Block::Frame;
        let size = if frame { IN_FRAME } else { ON_PEDESTAL };
        // Минерал — настоящим кристаллом, как на земле.
        if let Item::Ore(mineral) = stack.item {
            let at = if frame { Transform::from_xyz(0.0, 0.05, FRAME_ROOM * 0.5).with_scale(Vec3::new(1.0, 1.0, 0.12)) } else { Transform::from_xyz(0.0, 0.12 * GEM_SIZE - ON_PEDESTAL * 0.5 - 0.02, 0.0) };
            e.with_children(|c| {
                let mut g = c.spawn((GemLook { mineral, layer: None, scale: 1.0 }, at, Visibility::Inherited));
                if !frame {
                    g.insert(Swaying(at.translation, phase));
                }
            });
            continue;
        }
        if crate::structures::pearls::is_pearl(stack.item) {
            let at = if frame { Transform::from_xyz(0.0, 0.0, FRAME_ROOM * 0.5).with_scale(Vec3::new(1.0, 1.0, 0.12)) } else { Transform::IDENTITY };
            e.with_child((crate::structures::pearls::PearlLook { item: stack.item, r: size * 0.36, layer: None }, at, Visibility::Inherited));
            continue;
        }
        let (mesh, center, ext) = shape(&mut assets, &mut meshes, &stack);
        let k = size / ext.max_element();
        // Лезвие меча и кирка сделаны ребром к себе: показываем широкой стороной.
        let side = if ext.z > ext.x { Quat::from_rotation_y(FRAC_PI_2) } else { Quat::IDENTITY };
        let mat = assets.mat.clone();
        e.with_children(|c| {
            let mut pivot = c.spawn((Transform::IDENTITY, Visibility::Inherited));
            if !frame {
                pivot.insert(Swaying(Vec3::ZERO, phase));
            }
            pivot.with_children(|c| {
                // В рамке предмет сплющен и прижат к заднику.
                let thin = if frame { (FRAME_ROOM / (ext.x.min(ext.z) * k)).min(1.0) } else { 1.0 };
                let flat = if ext.z > ext.x { Vec3::new(thin, 1.0, 1.0) } else { Vec3::new(1.0, 1.0, thin) };
                let out = if frame { ext.x.min(ext.z) * k * thin * 0.5 } else { 0.0 };
                let scale = flat * k;
                let mut m = c.spawn((Mesh3d(mesh), MeshMaterial3d(mat), Transform::from_translation(side * (-center * scale) + Vec3::Z * out).with_rotation(side).with_scale(scale)));
                if frame {
                    m.insert(NotShadowCaster);
                }
            });
        });
    }
}

/// Сдвиг и наклон в момент `t`.
fn sway_at(t: f32) -> (f32, f32) {
    let tau = std::f32::consts::TAU;
    ((t * tau / DRIFT_PERIOD).sin() * DRIFT, (t * tau / SWAY_PERIOD).sin() * SWAY)
}

fn sway(time: Res<Time>, cam: Query<&GlobalTransform, With<PlayerCamera>>, mut q: Query<(&Swaying, &mut Transform, &GlobalTransform)>) {
    let Ok(cam) = cam.single() else { return };
    for (s, mut tf, at) in &mut q {
        if at.translation().distance_squared(cam.translation()) < SWAY_FAR * SWAY_FAR {
            let (x, tilt) = sway_at(time.elapsed_secs() + s.1);
            tf.translation = s.0 + Vec3::X * x;
            tf.rotation = Quat::from_rotation_z(tilt) * Quat::from_rotation_y((time.elapsed_secs() * TURN + s.1).fract() * std::f32::consts::TAU);
        }
    }
}

fn offer(camera: Query<&GlobalTransform, With<PlayerCamera>>, q: Query<(Entity, &Stand, &Transform)>, inv: Res<Inventory>, mut interact: ResMut<Interact>) {
    if q.is_empty() {
        return;
    }
    let Ok(cam) = camera.single() else { return };
    let Some(hit) = grid::ray(cam.translation(), cam.forward().as_vec3(), crate::drops::REACH).filter(|h| holds(h.part.block)) else {
        return;
    };
    let Some((e, s, tf)) = q.iter().find(|(_, s, _)| s.cell == hit.cell) else { return };
    // Значок «E» — только когда нажатие что-то сделает, и держится он за сам предмет, а не за прицел.
    let text = match (&s.shown, inv.held()) {
        (Some(_), _) => "[E] Забрать предмет",
        (None, Some(_)) => "[E] Поставить предмет",
        (None, None) => return,
    };
    let at = if s.part.block == Block::Pedestal && s.shown.is_none() { tf.translation - Vec3::Y * ON_PEDESTAL * 0.4 } else { tf.translation };
    interact.offer_at(e, hit.t, text.into(), at);
}

#[allow(clippy::too_many_arguments)]
fn swap(
    keys: Res<ButtonInput<KeyCode>>,
    (interact, chat, ui): (Res<Interact>, Res<crate::chat::ChatState>, Res<InventoryUi>),
    q: Query<&Stand>,
    mut inv: ResMut<Inventory>,
    mut gain: MessageWriter<Gain>,
    mut was_open: Local<bool>,
) {
    // E, который закрыл окно, подставку не трогает.
    let before = std::mem::replace(&mut *was_open, ui.open);
    if !keys.just_pressed(KeyCode::KeyE) || before || ui.open || chat.open {
        return;
    }
    let Some(s) = interact.target.and_then(|e| q.get(e).ok()) else { return };
    let (cell, hand) = (s.cell, inv.selected);
    // Сетка решает, есть ли предмет: моделька могла отстать на кадр.
    if let Some(old) = grid::with_mut(|g| g.show(cell, None)).flatten() {
        gain.write(gain_of(old, grid::world_center(cell)));
        return;
    }
    let Some(stack) = inv.slots[hand] else { return };
    let one = Stack { count: 1, ..stack };
    if grid::with_mut(|g| {
        g.show(cell, Some(one));
        g.shown(cell) == Some(one)
    })
    .unwrap_or(false) {
        crate::drops::take(&mut inv.slots[hand], false);
    }
}

/// Предмет с подставки — в инвентарь, со своим износом и улучшениями.
pub fn gain_of(s: Stack, at: Vec3) -> Gain {
    Gain { item: s.item, count: s.count, at, wear: s.wear, mods: Some(s.mods) }
}
