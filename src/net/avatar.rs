//! Фигуры других игроков (Part 4, §2.1; тело — docs/PLAYER_BODY_ANIM_EN.md): гладкий округлый
//! человечек, как пластиковая фигурка с референса пользователя (2026-12-12): толстое тело, голова-шар
//! без лица почти без шеи, толстые руки и ноги. Цвет, металличность и шероховатость — по нику
//! (`look::look_for`), материал один на ник.
//!
//! Скелет (`Rig`): таз → поясница → грудь → шея → голова; бедро → колено; плечо → локоть. Тело — одна
//! гладкая сетка со скиннингом на этих суставах (`avatar_mesh`): без швов и складок на сгибах. Углы суставов каждый кадр считает
//! `body::solve` по `Peer::pose` (с задержкой `DELAY`, плавно) через `body::Motion`: по сети идут только
//! положение, взгляд, присед и режим. Сменился ник у номера — фигура пересоздаётся с новым видом.
//!
//! Что делает игрок (`visible`): предмет в правой кисти (меш из `hands::models`, по размеру фигуры),
//! взмах правой рукой при каждом ударе, шаги — звук, когда нога фигуры встаёт на землю.
//!
//! Реакции (Prerelease 4.2, этап 7): сменился `Pose::hurt` — фигура вздрагивает (`body`) и на миг
//! светится красным (`FLASH`); `Pose::dead` — падает на колени, заваливается назад, светлеет и
//! уменьшается до нуля (растворяется, без крови и ран), после возрождения появляется заново.

use super::avatar_mesh::{self as shape, FOREARM_LEN, FOREARM_R};
use super::body::{self, Body, Motion, Seen, SIDES};
use bevy::camera::visibility::DynamicSkinnedMeshBounds;
use bevy::mesh::skinning::{SkinnedMesh, SkinnedMeshInverseBindposes};
use crate::inventory::Item;
use crate::sound::SfxId;
use super::look::look_for;
use super::wire::Mode;
use super::Peers;
use bevy::prelude::*;
use std::collections::HashMap;

pub struct AvatarPlugin;

impl Plugin for AvatarPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup).add_systems(Update, sync.after(super::tick));
    }
}

/// Предмет в руке фигуры: код из `Pose::held` и кисть (узел на локте, в нём меш предмета).
#[derive(Clone, Copy)]
struct Held {
    code: u32,
    wrist: Entity,
}

/// Что делает фигура (этап V): предмет, взмах, фаза шага в прошлом кадре (для звука шагов).
#[derive(Default)]
struct Acts {
    held: Option<Held>,
    /// Последний увиденный счётчик ударов.
    swing: u8,
    /// Доля идущего взмаха; `None` — не машет.
    swing_k: Option<f32>,
    phase: f32,
    /// Последний увиденный счётчик ударов и сколько ещё светиться красным, с.
    hurt: u8,
    flash: f32,
    /// Смерть: сколько секунд идёт, где и куда лицом упал.
    dead_t: Option<f32>,
    dead_at: Vec3,
    dead_yaw: f32,
}

/// Вспышка удара, с, и её цвет (свечение материала).
const FLASH: f32 = 0.22;
const FLASH_COLOR: LinearRgba = LinearRgba::rgb(0.9, 0.08, 0.05);
/// Смерть: на колени до `KNEEL`, заваливается до `TOPPLE`, растворяется с `FADE_FROM` до `GONE`.
const KNEEL: f32 = 0.35;
const TOPPLE: f32 = 1.0;
const FADE_FROM: f32 = 1.6;
const GONE: f32 = 2.5;

/// Поза смерти на момент `t`: (присед 0..1, наклон назад рад, размер 0..1, свечение 0..1).
pub fn death_pose(t: f32) -> (f32, f32, f32, f32) {
    let s = |a: f32, b: f32| {
        let x = ((t - a) / (b - a)).clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    };
    let crouch = s(0.0, KNEEL);
    let back = 1.35 * s(KNEEL * 0.6, TOPPLE);
    let fade = s(FADE_FROM, GONE);
    (crouch, back, 1.0 - fade, fade.min(1.0 - fade) * 2.0)
}

/// Кисть правой руки: на столько ниже локтя (почти конец предплечья).
const HAND_DOWN: f32 = FOREARM_LEN + FOREARM_R * 0.4;

/// Размер предмета в руке фигуры (самая длинная сторона, м): инструменты как настоящие,
/// постройки — маленькой копией, как в руке от первого лица.
fn held_size(item: Item) -> f32 {
    use crate::inventory::Tool;
    match item.tool() {
        Some(Tool::Rod) => 1.1,
        Some(Tool::Basket) => 0.35,
        Some(_) => 0.75,
        None if item.station() => 0.32,
        None => 0.24,
    }
}

/// Меш предмета и его масштаб в руке фигуры (по рамке меша).
fn held_mesh(item: Item) -> (Mesh, f32) {
    use bevy::mesh::VertexAttributeValues;
    let mesh = crate::hands::models::item(item);
    let ext = match mesh.attribute(Mesh::ATTRIBUTE_POSITION) {
        Some(VertexAttributeValues::Float32x3(pts)) if !pts.is_empty() => {
            let (lo, hi) = pts.iter().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), p| (lo.min(Vec3::from(*p)), hi.max(Vec3::from(*p))));
            (hi - lo).max_element()
        }
        _ => 0.0,
    };
    let scale = if ext > 1e-3 { held_size(item) / ext } else { 1.0 };
    (mesh, scale)
}

/// Снимки: `DREAMORE_NET_DUMMY_SWING_K` — взмах подставных фигур застыл на этой доле.
fn frozen_swing() -> Option<f32> {
    static K: std::sync::OnceLock<Option<f32>> = std::sync::OnceLock::new();
    *K.get_or_init(|| {
        if !crate::DEV {
            return None;
        }
        std::env::var_os("DREAMORE_NET_DUMMIES")?;
        std::env::var("DREAMORE_NET_DUMMY_SWING_K").ok()?.parse().ok()
    })
}

/// Предмет в руке: сменился код — старая кисть с мешем убирается, новая ставится на локоть.
fn update_held(commands: &mut Commands, acts: &mut Acts, code: u32, elbow: Entity, assets: &mut AvatarAssets, meshes: &mut Assets<Mesh>) {
    if acts.held.map(|h| h.code) == Some(code) || (acts.held.is_none() && code == 0) {
        return;
    }
    if let Some(h) = acts.held.take() {
        commands.entity(h.wrist).despawn();
    }
    let Some(item) = super::visible::held_item(code) else {
        return;
    };
    let (mesh, scale) = assets.items.entry(item).or_insert_with(|| {
        let (m, s) = held_mesh(item);
        (meshes.add(m), s)
    });
    let wrist = commands
        .spawn((Transform::from_xyz(0.03, -HAND_DOWN, 0.0), Visibility::default(), ChildOf(elbow)))
        .id();
    commands.spawn((Mesh3d(mesh.clone()), MeshMaterial3d(assets.item_mat.clone()), Transform::from_scale(Vec3::splat(*scale)), ChildOf(wrist)));
    acts.held = Some(Held { code, wrist });
}

/// Фигура игрока с номером.
#[derive(Component)]
pub struct Avatar {
    pub id: u32,
    nick: String,
    motion: Motion,
    rig: Rig,
    acts: Acts,
    mat: Handle<StandardMaterial>,
}

/// Суставы фигуры. Ноги и руки: [левая, правая].
#[derive(Clone, Copy)]
struct Rig {
    pelvis: Entity,
    waist: Entity,
    chest: Entity,
    neck: Entity,
    hips: [Entity; 2],
    knees: [Entity; 2],
    shoulders: [Entity; 2],
    elbows: [Entity; 2],
}

#[derive(Resource)]
struct AvatarAssets {
    /// Цельное тело (`avatar_mesh`) и обратные позы привязки его суставов.
    body: Handle<Mesh>,
    binds: Handle<SkinnedMeshInverseBindposes>,
    /// Материал по нику.
    mats: HashMap<String, Handle<StandardMaterial>>,
    /// Предметы в руке: меш и масштаб; материал один (цвета в вершинах, как у предметов на земле).
    items: HashMap<Item, (Handle<Mesh>, f32)>,
    item_mat: Handle<StandardMaterial>,
}

/// Цельное тело: сетка `avatar_mesh` со скиннингом (суставы, веса) и рамкой для отсечения.
fn body_mesh() -> Mesh {
    use bevy::asset::RenderAssetUsages;
    use bevy::mesh::{Indices, PrimitiveTopology, VertexAttributeValues};
    let m = shape::build();
    let mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD | RenderAssetUsages::MAIN_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, m.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, m.normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_JOINT_INDEX, VertexAttributeValues::Uint16x4(m.joints))
        .with_inserted_attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT, m.weights)
        .with_inserted_indices(Indices::U32(m.indices));
    match mesh.clone().with_generated_skinned_mesh_bounds() {
        Ok(m) => m,
        Err(e) => {
            warn!("avatar: рамка скиннинга не построена: {e:?}");
            mesh
        }
    }
}

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>, mut binds: ResMut<Assets<SkinnedMeshInverseBindposes>>) {
    let inverse: Vec<Mat4> = shape::binds().iter().map(|m| m.inverse()).collect();
    let assets = AvatarAssets {
        body: meshes.add(body_mesh()),
        binds: binds.add(inverse),
        mats: HashMap::new(),
        items: HashMap::new(),
        item_mat: materials.add(StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.6, reflectance: 0.3, ..default() }),
    };
    commands.insert_resource(assets);
}

/// Что видно у игрока сейчас — вход для `body::Motion`. Скорость — по снимкам сети (`vel`).
fn seen(p: &super::wire::Pose, vel: Option<[f32; 3]>) -> Seen {
    Seen { pos: p.pos, yaw: p.yaw, pitch: p.pitch, crouch: p.crouch, air: p.mode == Mode::Air, swim: p.mode == Mode::Swim, vel, fly: p.fly, hurt: p.hurt }
}

/// Поставить суставы фигуры в позу `b`.
fn apply(rig: &Rig, b: &Body, joints: &mut Query<&mut Transform, Without<Avatar>>) {
    let mut set = |e: Entity, f: &dyn Fn(&mut Transform)| {
        if let Ok(mut t) = joints.get_mut(e) {
            f(&mut t);
        }
    };
    set(rig.pelvis, &|t| {
        t.translation.y = b.pelvis_y;
        t.rotation = Quat::from_rotation_z(b.pelvis_roll) * Quat::from_rotation_x(b.pelvis);
    });
    set(rig.waist, &|t| t.rotation = Quat::from_rotation_x(b.waist));
    set(rig.chest, &|t| t.rotation = Quat::from_rotation_y(b.chest_yaw) * Quat::from_rotation_x(b.chest));
    // Шея и голова одним суставом с суммой углов: голова сидит почти без шеи.
    set(rig.neck, &|t| t.rotation = Quat::from_rotation_y(b.neck_yaw + b.head_yaw) * Quat::from_rotation_x(b.neck + b.head));
    for i in 0..2 {
        let (l, a) = (b.legs[i], b.arms[i]);
        set(rig.hips[i], &|t| t.rotation = Quat::from_rotation_z(l.hip_z) * Quat::from_rotation_x(l.hip));
        set(rig.knees[i], &|t| t.rotation = Quat::from_rotation_x(l.knee));
        set(rig.shoulders[i], &|t| t.rotation = Quat::from_rotation_z(a.out) * Quat::from_rotation_x(a.shoulder));
        set(rig.elbows[i], &|t| t.rotation = Quat::from_rotation_x(a.elbow));
    }
}

/// Собрать фигуру: суставы — пустые узлы, на них натянута одна сетка тела.
fn spawn_rig(commands: &mut Commands, root: Entity, a: &AvatarAssets, mat: &Handle<StandardMaterial>) -> Rig {
    let mut joint = |parent: Entity, at: Vec3| commands.spawn((Transform::from_translation(at), Visibility::default(), ChildOf(parent))).id();
    let pelvis = joint(root, Vec3::Y * body::HIP_Y);
    let waist = joint(pelvis, Vec3::Y * body::WAIST_UP);
    let chest = joint(waist, Vec3::Y * body::CHEST_AT);
    // От груди: всё, что выше поясницы, минус сгиб груди.
    let above = |up: f32| up - body::WAIST_UP - body::CHEST_AT;
    let neck = joint(chest, Vec3::Y * above(body::NECK_UP));
    let mut hips = [root; 2];
    let mut knees = [root; 2];
    let mut shoulders = [root; 2];
    let mut elbows = [root; 2];
    for i in 0..2 {
        let side = SIDES[i];
        hips[i] = joint(pelvis, Vec3::X * side * body::HIP_X);
        knees[i] = joint(hips[i], Vec3::NEG_Y * body::THIGH);
        shoulders[i] = joint(chest, Vec3::new(side * body::SHOULDER_X, above(body::SHOULDER_UP), 0.0));
        elbows[i] = joint(shoulders[i], Vec3::NEG_Y * body::UPPER_ARM);
    }
    // Порядок — как `avatar_mesh::JOINTS`. Положение самой сетки не важно (её ведут суставы), но она
    // дочерняя корню — уходит вместе с фигурой.
    let mut joints = vec![pelvis, waist, chest, neck];
    joints.extend(hips);
    joints.extend(knees);
    joints.extend(shoulders);
    joints.extend(elbows);
    debug_assert_eq!(joints.len(), shape::JOINTS);
    commands.spawn((
        Mesh3d(a.body.clone()),
        MeshMaterial3d(mat.clone()),
        SkinnedMesh { inverse_bindposes: a.binds.clone(), joints },
        DynamicSkinnedMeshBounds,
        Transform::default(),
        Visibility::default(),
        ChildOf(root),
    ));
    Rig { pelvis, waist, chest, neck, hips, knees, shoulders, elbows }
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn sync(
    mut commands: Commands,
    peers: Res<Peers>,
    mut assets: ResMut<AvatarAssets>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut meshes: ResMut<Assets<Mesh>>,
    time: Res<Time<Real>>,
    mut bodies: Query<(Entity, &mut Avatar, &mut Transform)>,
    mut joints: Query<&mut Transform, Without<Avatar>>,
) {
    let now = time.elapsed_secs_f64();
    let dt = time.delta_secs();
    let mut have: HashMap<u32, Entity> = HashMap::new();
    for (e, mut a, mut tf) in &mut bodies {
        let peer = peers.others().find(|(id, p)| *id == a.id && p.nick == a.nick).map(|(_, p)| p);
        // Игрок ушёл, сменил ник или ещё ни разу не прислал положение — фигуры нет.
        let Some((pose, vel)) = peer.and_then(|p| Some((p.pose(now)?, p.velocity(now)))) else {
            commands.entity(e).despawn();
            continue;
        };
        have.insert(a.id, e);
        // Смерть: фигура остаётся там, где упала; возродился — заново, без шагов через полмира.
        let a = &mut *a;
        match (pose.dead, a.acts.dead_t) {
            (true, None) => {
                a.acts.dead_t = Some(0.0);
                a.acts.dead_at = tf.translation;
                a.acts.dead_yaw = a.motion.body_yaw;
            }
            (true, Some(t)) => a.acts.dead_t = Some(t + dt),
            (false, Some(_)) => {
                a.acts.dead_t = None;
                a.motion = Motion::new(&seen(&pose, None));
                tf.scale = Vec3::ONE;
                if let Some(mut m) = materials.get_mut(&a.mat) {
                    m.emissive = LinearRgba::BLACK;
                }
            }
            (false, None) => {}
        }
        let mut s = seen(&pose, vel);
        let dying = a.acts.dead_t.map(death_pose);
        if let Some((crouch, ..)) = dying {
            s = Seen { pos: a.acts.dead_at.into(), yaw: a.acts.dead_yaw, pitch: -0.6 * crouch, crouch, vel: Some([0.0; 3]), ..s };
        }
        let drive = a.motion.step(&s, dt);
        tf.translation = Vec3::from(s.pos);
        tf.rotation = Quat::from_rotation_y(a.motion.body_yaw);
        if let Some((_, back, size, glow)) = dying {
            // Заваливается назад вокруг ступней, потом светлеет и тает.
            tf.rotation *= Quat::from_rotation_x(back);
            tf.scale = Vec3::splat(size.max(0.001));
            if let Some(m) = materials.get(&a.mat)
                && m.emissive != LinearRgba::gray(0.55 * glow)
                && let Some(mut m) = materials.get_mut(&a.mat)
            {
                m.emissive = LinearRgba::gray(0.55 * glow);
            }
        }
        // Удар: короткая красная вспышка (материал трогается только пока она идёт).
        if pose.hurt != a.acts.hurt {
            a.acts.hurt = pose.hurt;
            if dying.is_none() {
                a.acts.flash = FLASH;
            }
        }
        if a.acts.flash > 0.0 {
            a.acts.flash = (a.acts.flash - dt).max(0.0);
            if let Some(mut m) = materials.get_mut(&a.mat) {
                m.emissive = FLASH_COLOR * (a.acts.flash / FLASH);
            }
        }
        let rig = a.rig;
        let mut b = body::solve(&drive);
        let acts = &mut a.acts;
        update_held(&mut commands, acts, pose.held, rig.elbows[1], &mut assets, &mut meshes);
        // Правая рука: держит предмет, при ударе машет.
        let mut wrist = body::HOLD_WRIST;
        if acts.held.is_some() {
            (b.arms[1], wrist) = body::hold_arm(b.arms[1]);
        }
        if pose.swing != acts.swing {
            acts.swing = pose.swing;
            acts.swing_k = Some(0.0);
        }
        let k = frozen_swing().or_else(|| {
            let k = acts.swing_k? + dt / body::SWING_SECS;
            acts.swing_k = (k < 1.0).then_some(k);
            acts.swing_k
        });
        if let Some(k) = k {
            let lean;
            (b.arms[1], wrist, lean) = body::swing_arm(b.arms[1], wrist, k);
            b.chest -= lean;
        }
        apply(&rig, &b, &mut joints);
        if let Some(h) = acts.held
            && let Ok(mut t) = joints.get_mut(h.wrist)
        {
            t.rotation = Quat::from_rotation_x(wrist);
        }
        // Нога встала на землю — шаг (тише вдали). В воздухе и в воде шагов нет.
        if body::footfall(acts.phase, drive.phase) && drive.speed > 0.8 && drive.air < 0.3 && drive.swim < 0.3 {
            crate::sound::play_at(SfxId::Step, tf.translation);
        }
        acts.phase = drive.phase;
    }
    for (id, p) in peers.others() {
        if have.contains_key(&id) {
            continue;
        }
        let Some(pose) = p.pose(now) else {
            continue;
        };
        let mat = assets.mats.entry(p.nick.clone()).or_insert_with(|| materials.add(look_for(&p.nick).material())).clone();
        let motion = Motion::new(&seen(&pose, None));
        let acts = Acts { swing: pose.swing, hurt: pose.hurt, ..default() };
        let root = commands
            .spawn((
                Name::new(format!("avatar {}", p.nick)),
                Transform::from_translation(Vec3::from(pose.pos)).with_rotation(Quat::from_rotation_y(motion.body_yaw)),
                Visibility::default(),
            ))
            .id();
        let rig = spawn_rig(&mut commands, root, &assets, &mat);
        commands.entity(root).insert(Avatar { id, nick: p.nick.clone(), motion, rig, acts, mat });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use body::Drive;
    use shape::{BELLY_LEN, BELLY_R, BELLY_UP, CHEST_LEN, CHEST_R, CHEST_UP, HEAD_R};

    #[test]
    fn death_kneels_topples_then_dissolves() {
        let (c0, b0, s0, g0) = death_pose(0.0);
        assert!(c0 == 0.0 && b0 == 0.0 && s0 == 1.0 && g0 == 0.0);
        let (c1, b1, s1, _) = death_pose(TOPPLE);
        assert!(c1 > 0.99 && b1 > 1.3 && s1 == 1.0);
        let (_, _, sm, gm) = death_pose((FADE_FROM + GONE) * 0.5);
        assert!(sm < 0.9 && sm > 0.1 && gm > 0.5, "{sm} {gm}");
        let (_, _, s2, g2) = death_pose(GONE + 1.0);
        assert!(s2 == 0.0 && g2 == 0.0);
    }

    #[test]
    fn figure_stands_on_ground() {
        // Низ голени у земли, макушка около 1,8 м, кисть не ниже середины бедра.
        let foot = body::HIP_Y - body::THIGH - body::SHIN;
        assert!(foot.abs() < 0.05, "низ ноги {foot}");
        let top = body::HIP_Y + body::NECK_UP + body::HEAD_UP + HEAD_R;
        assert!((1.7..1.9).contains(&top), "макушка {top}");
        let hand = body::HIP_Y + body::SHOULDER_UP - body::UPPER_ARM - FOREARM_LEN - FOREARM_R;
        assert!(hand > 0.5, "кисть {hand}");
        // Стоя ноги чуть согнуты, а не вытянуты в струну.
        let b = body::solve(&Drive { ahead: 1.0, ..Default::default() });
        assert!(b.legs[0].knee < -0.1);
    }

    #[test]
    fn parts_overlap_at_joints() {
        // Живот доходит до груди, грудь — до головы: на сгибах нет щелей.
        let belly_top = BELLY_UP + BELLY_LEN * 0.5 + BELLY_R;
        let chest_bottom = body::WAIST_UP + CHEST_UP - CHEST_LEN * 0.5 - CHEST_R;
        assert!(belly_top > body::WAIST_UP + 0.1 && chest_bottom < body::WAIST_UP - 0.1, "{belly_top} {chest_bottom}");
        let chest_top = body::WAIST_UP + CHEST_UP + CHEST_LEN * 0.5 + CHEST_R;
        assert!(chest_top > body::NECK_UP + body::HEAD_UP - HEAD_R, "грудь {chest_top}");
    }
}
