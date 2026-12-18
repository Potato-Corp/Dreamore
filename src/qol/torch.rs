//! Факел: на полу, на стене шахты и в руке.

use super::light_sources::{LightProfile, LightSource};
use crate::camp::mine;
use crate::craft::{Placed, PlacedAssets};
use crate::hands::HeldModel;
use crate::hands::models::VS;
use crate::hands::geo::Rgb;
use crate::hands::voxel::Vox;
use crate::inventory::{DropItem, Inventory, Item, Stack};
use crate::player::PlayerCamera;
use bevy::camera::visibility::RenderLayers;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;

pub const TORCH_CRAFT_YIELD: u32 = 4;
/// Прибавка к повороту настенного факела в `SpawnPlaced` и в сохранении.
pub const WALL_YAW: f32 = 100.0;
/// Наклон настенного факела от стены.
const TILT: f32 = 0.45;
const REACH: f32 = 4.0;
const CELL: f32 = 0.055;
/// Высота палки в клетках; выше — пламя.
const STICK: i32 = 11;
const FRAMES: usize = 4;
const FRAME_SECS: f32 = 0.125;
/// Кадр живого огня поставленного факела: 16 кадров по 0,06 с, цикл ~1 с.
const FIRE_SECS: f32 = 0.06;
/// Два факела в руках — один свет, ярче на столько.
const BOTH_HANDS: f32 = 1.15;

pub const PLACED: LightProfile = LightProfile { color: Color::srgb(1.0, 0.667, 0.314), radius: 8.0, intensity: 40_000.0, flicker: 1.0 };
const HELD: LightProfile = LightProfile { color: Color::srgb(1.0, 0.667, 0.314), radius: 7.0, intensity: 50_000.0, flicker: 1.0 };

/// Яркость света в руках. `off` — что во второй руке; двуручное в главной её прячет (решает вызывающий).
fn held_power(main: Option<Item>, off: Option<Item>) -> f32 {
    match (main == Some(Item::Torch), off == Some(Item::Torch)) {
        (true, true) => BOTH_HANDS,
        (false, false) => 0.0,
        _ => 1.0,
    }
}

// ---------- модель ----------

fn stick(m: &mut Vox, shift: IVec3) {
    m.block(IVec3::new(-1, 0, -1) + shift, IVec3::new(0, STICK - 1, 0) + shift, |p| {
        let y = p.y - shift.y;
        if y >= STICK - 3 {
            // Обмотка с углём.
            if (p.x + y) % 2 == 0 { [0.13, 0.12, 0.13] } else { [0.24, 0.19, 0.15] }
        } else if (p.x + p.z + y) % 3 == 0 {
            [0.40, 0.26, 0.14]
        } else {
            [0.52, 0.34, 0.18]
        }
    });
}

fn flame(m: &mut Vox, frame: usize, shift: IVec3) {
    const CORE: Rgb = [1.0, 0.95, 0.62];
    const MID: Rgb = [1.0, 0.72, 0.24];
    const RIM: Rgb = [0.98, 0.42, 0.10];
    // Верх языка качается от кадра к кадру.
    let lean = [0, 1, 0, -1][frame];
    let tall = [5, 4, 6, 5][frame];
    for y in 0..tall {
        let (lo, hi) = if y == 0 || y >= tall - 2 { (-1, 0) } else { (-2, 1) };
        let dx = if y >= tall - 2 { lean } else { 0 };
        m.block(IVec3::new(lo + dx, y + STICK, lo) + shift, IVec3::new(hi + dx, y + STICK, hi) + shift, |p| {
            let q = p - shift;
            let edge = q.x == lo + dx || q.x == hi + dx;
            if y >= tall - 1 || (edge && y > 2) { RIM } else if edge || y >= tall - 2 { MID } else { CORE }
        });
    }
    // Искорка — не в каждом кадре.
    if frame % 2 == 1 {
        m.set(IVec3::new(-lean, STICK + tall + 1, 0) + shift, MID);
    }
}

/// Факел в руке и в иконке.
pub fn item_vox(m: &mut Vox) {
    stick(m, HAND);
}

/// Клетки руки: хват у нижней трети палки.
const HAND: IVec3 = IVec3::new(0, -3, 0);

/// Поставленный факел в мире — гладкая палка (этап B правок 2026-12-10), в руке — кубики.
pub fn stick_mesh() -> Mesh {
    crate::camp::smooth::torch_stick(STICK as f32 * CELL, 2.0 * CELL)
}

#[derive(Resource)]
struct TorchAssets {
    /// Живой огонь поставленного факела (`camp::smooth::torch_fire`), кадры подряд.
    placed: [Handle<Mesh>; crate::camp::smooth::FIRE_FRAMES],
    held: [Handle<Mesh>; FRAMES],
    /// Огонь в мире: прозрачный, чтобы не писать глубину (тени в углах от пламени дрожали бы).
    mat: Handle<StandardMaterial>,
    held_mat: Handle<StandardMaterial>,
    /// Светящееся стекло выброшенного фонаря.
    ball: Handle<Mesh>,
    glass: Handle<StandardMaterial>,
}

/// Выброшенный фонарь светит ровнее и слабее факела.
const DROPPED_LAMP: LightProfile = LightProfile { color: Color::srgb(1.0, 0.72, 0.40), radius: 6.0, intensity: 25_000.0, flicker: 0.25 };

/// Огонь выброшенного факела или фонаря (пламя или стекло): в воде прячется.
#[derive(Component)]
struct DropFire;

/// Пламя: кадры меняются сами.
#[derive(Component)]
struct Flame {
    held: bool,
    /// Во второй руке.
    off: bool,
    phase: f32,
}

#[derive(Component)]
struct HeldLight;

/// Факел уже получил пламя и свет.
#[derive(Component)]
struct Lit;

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let mut make = |size: f32, shift: IVec3| {
        std::array::from_fn(|f| {
            let mut m = Vox::default();
            flame(&mut m, f, shift);
            meshes.add(crate::camp::models::build(&m, size, 0.0))
        })
    };
    let held = make(VS, HAND);
    commands.insert_resource(TorchAssets {
        placed: std::array::from_fn(|f| meshes.add(crate::camp::smooth::torch_flame(f, STICK as f32 * CELL, CELL))),
        held,
        mat: materials.add(StandardMaterial { base_color: Color::WHITE, unlit: true, alpha_mode: AlphaMode::Blend, ..default() }),
        held_mat: materials.add(StandardMaterial { base_color: Color::WHITE, unlit: true, ..default() }),
        ball: meshes.add(Sphere::new(1.0).mesh().ico(2).unwrap_or_else(|_| Cuboid::new(1.6, 1.6, 1.6).into())),
        glass: materials.add(StandardMaterial { base_color: Color::srgb(1.0, 0.80, 0.45), emissive: LinearRgba::rgb(6.0, 3.6, 1.4), unlit: true, ..default() }),
    });
}

/// Выброшенный факел и фонарь: пламя (или светящееся стекло) и настоящий свет.
fn dropped_lights(mut commands: Commands, assets: Res<TorchAssets>, new: Query<(Entity, &crate::drops::DropGlow), Added<crate::drops::DropGlow>>) {
    for (e, g) in &new {
        commands.entity(e).with_children(|c| {
            if g.lamp {
                c.spawn((DropFire, Mesh3d(assets.ball.clone()), MeshMaterial3d(assets.glass.clone()), NotShadowCaster, Transform::from_scale(Vec3::splat((g.size * 0.45).max(0.02)))));
                c.spawn((LightSource::new(DROPPED_LAMP), Transform::from_xyz(0.0, 0.05, 0.0)));
            } else {
                c.spawn((
                    DropFire,
                    Flame { held: false, off: false, phase: e.index_u32() as f32 * 0.37 },
                    Mesh3d(assets.placed[0].clone()),
                    MeshMaterial3d(assets.mat.clone()),
                    NotShadowCaster,
                    Transform::from_xyz(0.0, -(STICK as f32) * CELL, 0.0),
                ));
                c.spawn((LightSource::new(PLACED), Transform::from_xyz(0.0, 0.15, 0.0)));
            }
        });
    }
}

/// В воде выброшенный огонь гаснет и больше не загорается.
fn douse(
    mut glows: Query<(&mut crate::drops::DropGlow, &GlobalTransform, &Children)>,
    mut lights: Query<&mut LightSource>,
    mut fire: Query<&mut Visibility, With<DropFire>>,
) {
    for (mut g, tf, kids) in &mut glows {
        if g.out || crate::water::depth_at(tf.translation()) <= 0.0 {
            continue;
        }
        g.out = true;
        for c in kids.iter() {
            if let Ok(mut l) = lights.get_mut(c) {
                l.power = 0.0;
            }
            if let Ok(mut v) = fire.get_mut(c) {
                *v = Visibility::Hidden;
            }
        }
    }
}

/// Поворот постройки: у настенного факела `yaw` больше `WALL_YAW`.
pub fn rotation(yaw: f32) -> Quat {
    if yaw > WALL_YAW * 0.5 { Quat::from_rotation_y(yaw - WALL_YAW) * Quat::from_rotation_x(TILT) } else { Quat::from_rotation_y(yaw) }
}

/// Поворот для сохранения (обратное к `rotation`).
pub fn saved_yaw(rot: Quat) -> f32 {
    let (yaw, pitch, _) = rot.to_euler(EulerRot::YXZ);
    if pitch > TILT * 0.5 { yaw + WALL_YAW } else { yaw }
}

// ---------- где поставить ----------

/// Пол или стена по нормали: `Some(None)` — пол, `Some(Some(поворот))` — стена, `None` — потолок.
fn face(n: Vec3) -> Option<Option<f32>> {
    if n.y > 0.6 {
        Some(None)
    } else if n.y < -0.6 {
        None
    } else {
        Some(Some(n.x.atan2(n.z) + WALL_YAW))
    }
}

/// Нормаль камня шахты: куда от точки воздух.
pub(crate) fn rock_normal(q: Vec3) -> Vec3 {
    let mut n = Vec3::ZERO;
    for x in -1..=1 {
        for y in -1..=1 {
            for z in -1..=1 {
                let d = Vec3::new(x as f32, y as f32, z as f32).normalize_or_zero();
                if !mine::solid(q + d * 0.35) {
                    n += d;
                }
            }
        }
    }
    n.normalize_or(Vec3::Y)
}

/// Место под факел по взгляду: точка и поворот для `SpawnPlaced`.
pub fn spot(cam: &GlobalTransform) -> Result<(Vec3, f32), &'static str> {
    let (o, dir) = (cam.translation(), cam.forward().as_vec3());
    let mut t = 0.3;
    while t < REACH {
        let q = o + dir * t;
        t += 0.03;
        let under = mine::inside(q) && !crate::camp::layout::in_shaft(q.x, q.z);
        if under {
            if !mine::solid(q) {
                continue;
            }
            return match face(rock_normal(q)) {
                None => Err("На потолок факел не ставится"),
                Some(None) => {
                    let g = mine::ground(q + Vec3::Y * 0.4);
                    Ok((q.with_y(g - 0.04), 0.0))
                }
                Some(Some(yaw)) => {
                    let out = Quat::from_rotation_y(yaw - WALL_YAW) * Vec3::Z;
                    Ok((q + out * 0.02, yaw))
                }
            };
        }
        let g = mine::ground(q);
        if q.y < g {
            return if o.y > mine::MINE_TOP && g < crate::water::WATER_Y + 0.05 { Err("Факел — только на суше") } else { Ok((q.with_y(g - 0.04), 0.0)) };
        }
    }
    Err("Слишком далеко")
}

// ---------- системы ----------

/// Новому факелу — пламя и свет.
fn light_up(mut commands: Commands, assets: Res<TorchAssets>, q: Query<(Entity, &Placed, &Transform), Without<Lit>>) {
    for (e, p, tf) in &q {
        if p.item != Item::Torch {
            continue;
        }
        commands.entity(e).insert(Lit).with_children(|c| {
            c.spawn((
                Flame { held: false, off: false, phase: tf.translation.x * 3.1 + tf.translation.z },
                Mesh3d(assets.placed[0].clone()),
                MeshMaterial3d(assets.mat.clone()),
                NotShadowCaster,
            ));
            c.spawn((LightSource::new(PLACED), Transform::from_xyz(0.0, (STICK + 3) as f32 * CELL + 0.35, 0.0)));
        });
    }
}

/// Пламя на факеле в руке и свет от руки.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn held(
    mut commands: Commands,
    assets: Res<TorchAssets>,
    inv: Res<Inventory>,
    cam: Query<Entity, With<PlayerCamera>>,
    model: Query<(Entity, &RenderLayers, Has<super::offhand::OffModel>), Or<(With<HeldModel>, With<super::offhand::OffModel>)>>,
    mut light: Query<&mut LightSource, With<HeldLight>>,
    mut flames: Query<(&Flame, &mut Visibility)>,
    gust: Option<Res<crate::atmosphere::Gust>>,
) {
    // Порыв ветра в шахте (`atmosphere`): факел в руке приседает, но не гаснет.
    let power = held_power(inv.held(), inv.off_active().map(|s| s.item)) * gust.map_or(1.0, |g| g.held);
    match light.single_mut() {
        Ok(mut l) => {
            if l.power != power {
                l.power = power;
            }
        }
        Err(_) => {
            if let Ok(cam) = cam.single() {
                commands.entity(cam).with_child((HeldLight, LightSource::own(HELD), Transform::from_xyz(0.35, -0.05, -0.45)));
            }
        }
    }
    let off_item = inv.off_active().map(|s| s.item);
    let mut found = [false; 2];
    for (f, mut v) in flames.iter_mut().filter(|f| f.0.held) {
        found[usize::from(f.off)] = true;
        let on = if f.off { off_item } else { inv.held() } == Some(Item::Torch);
        v.set_if_neq(if on { Visibility::Inherited } else { Visibility::Hidden });
    }
    for (e, layer, off) in &model {
        // В главной руке пламя рисует `held_light` (объёмный факел), здесь — только во второй.
        if found[usize::from(off)] || !off {
            continue;
        }
        commands.entity(e).with_child((
            Flame { held: true, off, phase: if off { 1.7 } else { 0.0 } },
            Mesh3d(assets.held[0].clone()),
            MeshMaterial3d(assets.held_mat.clone()),
            NotShadowCaster,
            layer.clone(),
            Visibility::Hidden,
        ));
    }
}

fn animate(time: Res<Time>, assets: Res<TorchAssets>, mut q: Query<(&Flame, &ViewVisibility, &mut Mesh3d, &mut Transform)>) {
    let t = time.elapsed_secs();
    for (f, seen, mut mesh, mut tf) in &mut q {
        // Невидимый огонь не трогаем (см. `underground::mine_flames`).
        if !seen.get() {
            continue;
        }
        let (list, secs) = if f.held { (&assets.held[..], FRAME_SECS) } else { (&assets.placed[..], FIRE_SECS) };
        let frame = ((t / secs + f.phase * 4.0) as i64).rem_euclid(list.len() as i64) as usize;
        if mesh.0 != list[frame] {
            mesh.0 = list[frame].clone();
        }
        if f.held {
            // Пламя чуть ведёт из стороны в сторону, поворот вокруг верха палки.
            let rot = Quat::from_rotation_z(0.07 * (t * 2.3).sin() + 0.03 * (t * 5.1).sin());
            let top = Vec3::Y * (STICK + HAND.y) as f32 * VS;
            *tf = Transform::from_translation(top - rot * top).with_rotation(rot);
        }
    }
}

/// Стену за факелом выкопали — факел падает предметом; пол опустился — опускается.
fn unsupported(
    mut commands: Commands,
    time: Res<Time>,
    mut next: Local<f32>,
    cam: Query<&GlobalTransform, With<PlayerCamera>>,
    mut q: Query<(Entity, &Placed, &mut Transform)>,
    mut obstacles: ResMut<crate::nature::Obstacles>,
    mut drop: MessageWriter<DropItem>,
) {
    if time.elapsed_secs() < *next {
        return;
    }
    *next = time.elapsed_secs() + 0.5;
    let Ok(cam) = cam.single() else { return };
    for (e, p, mut tf) in &mut q {
        if p.item != Item::Torch || tf.translation.distance(cam.translation()) > 10.0 {
            continue;
        }
        let at = tf.translation;
        let yaw = saved_yaw(tf.rotation);
        if yaw > WALL_YAW * 0.5 {
            let into = Quat::from_rotation_y(yaw - WALL_YAW) * Vec3::NEG_Z;
            if ![0.1, 0.3].iter().any(|d| mine::solid(at + into * *d)) {
                crate::craft::remove_placed(&mut commands, &mut obstacles, e, p, at);
                drop.write(DropItem { stack: Stack::new(Item::Torch, 1), at: Some((at - into * 0.3, Vec3::ZERO)), calm: true });
            }
        } else {
            let g = mine::ground(at + Vec3::Y * 0.3) - 0.04;
            if g < at.y - 0.08 {
                tf.translation.y = g;
            }
        }
    }
}

/// Отладка: Numpad 7 или /torch — факелы и уголь; /torch берёт факел в руку (для снимков).
#[cfg(debug_assertions)]
fn debug_keys(keys: Res<ButtonInput<KeyCode>>, mut cmds: MessageReader<crate::chat::ChatCommand>, mut inv: ResMut<Inventory>) {
    let mut cmd = false;
    for c in cmds.read() {
        let c = c.0.trim();
        cmd |= c == "torch";
        // /hold <id>: взять в руку предмет из хотбара (для снимков).
        // /hold <id> <уровень>: инструмент с таким лезвием и рукоятью.
        if let Some((id, tier)) = c.strip_prefix("hold ").and_then(|r| r.split_once(' '))
            && let (Some(item), Ok(tier)) = (Item::from_id(id), tier.trim().parse::<u8>())
        {
            let mut s = crate::inventory::Stack::new(item, 1);
            s.mods.parts = [tier, tier, 0];
            let sel = inv.selected;
            inv.slots[sel] = Some(s);
        }
        if let Some(id) = c.strip_prefix("hold ")
            && let Some(item) = Item::all().into_iter().find(|i| i.id() == id.trim())
        {
            if !inv.slots[..crate::inventory::HOTBAR].iter().any(|s| s.is_some_and(|s| s.item == item)) {
                inv.add(item, 1);
            }
            if let Some(i) = inv.slots[..crate::inventory::HOTBAR].iter().position(|s| s.is_some_and(|s| s.item == item)) {
                inv.selected = i;
            }
        }
    }
    if cmd || keys.just_pressed(KeyCode::Numpad7) {
        inv.add(Item::Torch, 16);
        inv.add(Item::Ore(crate::camp::ore::Mineral::Coal), 8);
    }
    if cmd && let Some(i) = inv.slots[..crate::inventory::HOTBAR].iter().position(|s| s.is_some_and(|s| s.item == Item::Torch)) {
        inv.selected = i;
    }
}

pub struct TorchPlugin;

impl Plugin for TorchPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup).add_systems(Update, (light_up, held, animate, unsupported, dropped_lights, douse).run_if(resource_exists::<PlacedAssets>));
        #[cfg(debug_assertions)]
        app.add_systems(Update, debug_keys);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recipe_yields_four() {
        let r = crate::craft::RECIPES.iter().find(|r| r.out == Item::Torch).unwrap();
        assert_eq!((r.count, TORCH_CRAFT_YIELD), (4, 4));
    }

    #[test]
    fn hands_make_one_light() {
        let t = Some(Item::Torch);
        assert_eq!(held_power(None, Some(Item::Wood)), 0.0);
        assert_eq!(held_power(t, None), 1.0);
        assert_eq!(held_power(Some(Item::Pickaxe), t), 1.0);
        assert_eq!(held_power(t, t), 1.15);
    }

    #[test]
    fn floor_wall_and_ceiling() {
        assert_eq!(face(Vec3::Y), Some(None));
        assert_eq!(face(Vec3::NEG_Y), None);
        let yaw = face(Vec3::X).unwrap().unwrap();
        let out = Quat::from_rotation_y(yaw - WALL_YAW) * Vec3::Z;
        assert!(out.distance(Vec3::X) < 1e-3);
        // Палка отходит от стены.
        assert!((rotation(yaw) * Vec3::Y).x > 0.3);
    }

    #[test]
    fn yaw_survives_saving() {
        for y in [-3.0, -1.2, 0.0, 2.0, WALL_YAW - 3.0, WALL_YAW, WALL_YAW + 2.5] {
            assert!((saved_yaw(rotation(y)) - y).abs() < 1e-3, "{y}");
        }
    }
}
