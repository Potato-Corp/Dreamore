//! Фигуры других игроков (Part 4, §2.1; тело — docs/PLAYER_BODY_ANIM_EN.md): гладкий округлый
//! человечек, как пластиковая фигурка с референса пользователя (2026-12-12): толстое тело, голова-шар
//! без лица почти без шеи, толстые руки и ноги. Цвет, металличность и шероховатость — по нику
//! (`look::look_for`), цвета — свой скин, если он есть (`Peer::look`). Цвета в вершинах: у каждого
//! ника своя копия сетки (`paint`, доля второго цвета на руках и ногах — `second_share`) и свой
//! материал; сменился скин — фигура пересоздаётся. `spawn_rig` и `paint` берёт и окно скина.
//!
//! Скелет (`Rig`): таз → поясница → грудь → шея → голова; бедро → колено; плечо → локоть. Тело — одна
//! гладкая сетка со скиннингом на этих суставах (`avatar_mesh`): без швов и складок на сгибах. Углы суставов каждый кадр считает
//! `body::solve` по `Peer::pose` (с задержкой `DELAY`, плавно) через `body::Motion`: по сети идут только
//! положение, взгляд, присед и режим. Сменился ник у номера — фигура пересоздаётся с новым видом.
//!
//! Что делает игрок (`visible`): предмет в правой кисти (меш из `hands::models`, по размеру фигуры),
//! взмах правой рукой при каждом ударе, шаги — звук, когда нога фигуры встаёт на землю.
//!
//! Лицо (Prerelease 4.3, этап 2): наклейка `face` на суставе шеи, выражение — `face::want` по
//! выбранному лицу, удару, смерти и месту (Дюны), смена морганием `face::FaceAnim`.
//!
//! Реакции (Prerelease 4.2, этап 7): сменился `Pose::hurt` — фигура вздрагивает (`body`) и на миг
//! светится красным (`FLASH`); `Pose::dead` — падает на колени, заваливается назад, светлеет и
//! уменьшается до нуля (растворяется, без крови и ран), после возрождения появляется заново.
//! Умер под водой — тело всплывает (`item_physics::body_rises`), качается на поверхности и тает там.
//! По сети идёт только «мёртв» и место: вода у всех одна, поэтому и путь тела одинаковый.

use super::avatar_mesh::{self as shape, FOREARM_LEN, FOREARM_R};
use super::body::{self, Body, Motion, Seen, SIDES};
use bevy::camera::visibility::DynamicSkinnedMeshBounds;
use bevy::mesh::skinning::{SkinnedMesh, SkinnedMeshInverseBindposes};
use crate::inventory::Item;
use crate::sound::SfxId;
use super::look::{BodyMat, Look};
use super::wire::Mode;
use super::Peers;
use bevy::prelude::*;
use std::collections::HashMap;

pub struct AvatarPlugin;

impl Plugin for AvatarPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<BodyMat>::default()).add_systems(Startup, setup).add_systems(Update, (sync.after(super::tick), super::rebuild::play).chain());
    }
}

/// Предмет в руке фигуры: код из `Pose::held` и кисть (узел на локте, в нём меш предмета).
#[derive(Clone, Copy)]
struct Held {
    code: u32,
    parts: [u8; 3],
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
    /// Был на ногах в прошлом кадре: оторвался вверх — звук прыжка.
    ground: bool,
    /// Последний увиденный счётчик ударов и сколько ещё светиться красным, с.
    hurt: u8,
    flash: f32,
    /// Смерть: сколько секунд идёт, где и куда лицом упал.
    dead_t: Option<f32>,
    dead_at: Vec3,
    dead_yaw: f32,
    drown: Option<Drown>,
    /// Собирается из пикселей (`rebuild`): сколько секунд.
    born: Option<f32>,
    face: Option<super::face::FaceAnim>,
}

/// Тело в воде: скорость, сколько секунд всего и сколько уже у поверхности.
#[derive(Clone, Copy, Default)]
struct Drown {
    vel: Vec3,
    age: f32,
    top: f32,
}

/// Сколько тело качается у поверхности до того, как растает, и предел на всё всплытие, с.
const AFLOAT: f32 = 3.0;
const DROWN_MAX: f32 = 16.0;
/// Первые секунды в сети фигуры появляются без сборки: эти игроки уже были в мире.
const JOIN_QUIET: f64 = 3.0;
/// Насколько ниже поверхности плавает тело.
const DRAFT: f32 = 0.2;

impl Rig {
    /// Суставы в порядке `avatar_mesh::JOINTS` (как в `SkinnedMesh`).
    fn joints(&self) -> [Entity; shape::JOINTS] {
        let ([h0, h1], [k0, k1], [s0, s1], [e0, e1]) = (self.hips, self.knees, self.shoulders, self.elbows);
        [self.pelvis, self.waist, self.chest, self.neck, h0, h1, k0, k1, s0, s1, e0, e1]
    }
}

impl Drown {
    /// Всплыть на шаг. Истина — пора таять.
    fn step(&mut self, at: &mut Vec3, dt: f32) -> bool {
        self.age += dt;
        crate::item_physics::body_rises(at, &mut self.vel, DRAFT, dt);
        if crate::water::depth_at(*at) < DRAFT + 0.3 {
            self.top += dt;
        }
        self.top > AFLOAT || self.age > DROWN_MAX
    }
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

/// Размер предмета в руке фигуры (самая длинная сторона, м): инструменты как настоящие (коса — почти в рост),
/// постройки — маленькой копией, как в руке от первого лица.
fn held_size(item: Item) -> f32 {
    use crate::inventory::Tool;
    match item.tool() {
        Some(Tool::Rod) => 1.1,
        Some(Tool::Basket) => 0.35,
        Some(Tool::Scythe) => 1.25,
        Some(_) => 0.75,
        None if item.station() => 0.32,
        None => 0.24,
    }
}

/// Меш предмета и его масштаб в руке фигуры (по рамке меша).
/// Третье — самая высокая точка меша (у удочки — кончик), в координатах меша.
fn held_mesh(item: Item, parts: [u8; 3]) -> (Mesh, f32, Vec3) {
    use bevy::mesh::VertexAttributeValues;
    let mesh = crate::hands::models::item_with(item, parts);
    let (ext, top) = match mesh.attribute(Mesh::ATTRIBUTE_POSITION) {
        Some(VertexAttributeValues::Float32x3(pts)) if !pts.is_empty() => {
            let (lo, hi) = pts.iter().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), p| (lo.min(Vec3::from(*p)), hi.max(Vec3::from(*p))));
            let top = pts.iter().map(|p| Vec3::from(*p)).max_by(|a, b| a.y.total_cmp(&b.y)).unwrap_or(Vec3::ZERO);
            ((hi - lo).max_element(), top)
        }
        _ => (0.0, Vec3::ZERO),
    };
    let scale = if ext > 1e-3 { held_size(item) / ext } else { 1.0 };
    (mesh, scale, top)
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
#[allow(clippy::too_many_arguments)]
fn update_held(commands: &mut Commands, id: u32, acts: &mut Acts, (code, parts): (u32, [u8; 3]), elbow: Entity, assets: &mut AvatarAssets, meshes: &mut Assets<Mesh>) {
    if acts.held.is_some_and(|h| (h.code, h.parts) == (code, parts)) || (acts.held.is_none() && code == 0) {
        return;
    }
    if let Some(h) = acts.held.take() {
        commands.entity(h.wrist).despawn();
    }
    let Some(item) = super::visible::held_item(code) else {
        return;
    };
    let (mesh, scale, top) = assets.items.entry((item, parts)).or_insert_with(|| {
        let (m, s, top) = held_mesh(item, parts);
        (meshes.add(m), s, top)
    });
    let wrist = commands
        .spawn((Transform::from_xyz(0.03, -HAND_DOWN, 0.0), Visibility::default(), ChildOf(elbow)))
        .id();
    let held = commands.spawn((Mesh3d(mesh.clone()), MeshMaterial3d(assets.item_mat.clone()), Transform::from_scale(Vec3::splat(*scale)), ChildOf(wrist))).id();
    // Кончик удочки: отсюда идёт леска к поплавку (`fishing::remote`).
    if item == Item::FishingRod {
        commands.spawn((RodTipMark(id), Transform::from_translation(*top), ChildOf(held)));
    }
    acts.held = Some(Held { code, parts, wrist });
}

/// Предмет в руке фигуры: меш, масштаб и самая высокая точка меша (кончик удочки).
type HeldLook = (Handle<Mesh>, f32, Vec3);

/// Кончик удочки в руке фигуры игрока с этим номером.
#[derive(Component)]
pub struct RodTipMark(pub u32);

/// Фигура игрока с номером.
#[derive(Component)]
pub struct Avatar {
    pub id: u32,
    nick: String,
    look: Look,
    motion: Motion,
    rig: Rig,
    acts: Acts,
    mat: Handle<BodyMat>,
}

/// Суставы фигуры. Ноги и руки: [левая, правая].
#[derive(Clone, Copy)]
pub struct Rig {
    pelvis: Entity,
    waist: Entity,
    chest: Entity,
    neck: Entity,
    hips: [Entity; 2],
    knees: [Entity; 2],
    shoulders: [Entity; 2],
    elbows: [Entity; 2],
    /// Наклейка лица (дочерняя шее).
    pub face: Entity,
}

#[derive(Resource)]
pub struct AvatarAssets {
    /// Цельное тело (`avatar_mesh`) без цветов и обратные позы привязки его суставов.
    pub body: Handle<Mesh>,
    binds: Handle<SkinnedMeshInverseBindposes>,
    /// Доля второго цвета в каждой вершине `body`.
    pub share: Vec<f32>,
    /// По нику: вид, раскрашенная сетка и материал.
    looks: HashMap<String, (Look, Handle<Mesh>, Handle<BodyMat>)>,
    /// Предметы в руке: меш и масштаб; материал один (цвета в вершинах, как у предметов на земле).
    items: HashMap<(Item, [u8; 3]), HeldLook>,
    item_mat: Handle<StandardMaterial>,
}

/// Цельное тело: сетка `avatar_mesh` со скиннингом (суставы, веса) и рамкой для отсечения.
fn body_mesh() -> (Mesh, Vec<f32>) {
    use bevy::asset::RenderAssetUsages;
    use bevy::mesh::{Indices, PrimitiveTopology, VertexAttributeValues};
    let m = shape::build();
    let share = m.joints.iter().zip(&m.weights).map(|(j, w)| second_share(j, w)).collect();
    let mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD | RenderAssetUsages::MAIN_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, m.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, m.normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_JOINT_INDEX, VertexAttributeValues::Uint16x4(m.joints))
        .with_inserted_attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT, m.weights)
        .with_inserted_indices(Indices::U32(m.indices));
    let mesh = match mesh.clone().with_generated_skinned_mesh_bounds() {
        Ok(m) => m,
        Err(e) => {
            warn!("avatar: рамка скиннинга не построена: {e:?}");
            mesh
        }
    };
    (mesh, share)
}

/// Доля второго цвета вершины: сколько её веса на суставах рук и ног (бёдра, колени, плечи,
/// локти), с мягкой, но узкой границей — как рукава и штанины.
pub fn second_share(joints: &[u16; 4], weights: &[f32; 4]) -> f32 {
    let limbs: f32 = joints.iter().zip(weights).filter(|(j, _)| (**j as usize) >= shape::HIPS[0]).map(|(_, w)| *w).sum();
    let x = ((limbs - 0.3) / 0.4).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Раскрасить сетку тела под вид: цвета вершин по `share`.
pub fn paint(mesh: &mut Mesh, share: &[f32], look: &Look) {
    let colors: Vec<[f32; 4]> = share.iter().map(|k| look.vertex_color(*k)).collect();
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
}

/// Своя раскрашенная копия тела под вид.
pub fn painted_body(meshes: &mut Assets<Mesh>, assets: &AvatarAssets, look: &Look) -> Handle<Mesh> {
    let mut mesh = meshes.get(&assets.body).cloned().unwrap_or_else(|| body_mesh().0);
    paint(&mut mesh, &assets.share, look);
    meshes.add(mesh)
}

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>, mut binds: ResMut<Assets<SkinnedMeshInverseBindposes>>) {
    let inverse: Vec<Mat4> = shape::binds().iter().map(|m| m.inverse()).collect();
    let (body, share) = body_mesh();
    let assets = AvatarAssets {
        body: meshes.add(body),
        binds: binds.add(inverse),
        share,
        looks: HashMap::new(),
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

/// Спокойная стойка (окно скина): та же поза, что у стоящего игрока в сети.
pub fn stand(rig: &Rig, joints: &mut Query<&mut Transform, Without<Avatar>>) {
    apply(rig, &body::solve(&body::Drive { ahead: 1.0, ..Default::default() }), joints);
}

/// Собрать фигуру: суставы — пустые узлы, на них натянута одна сетка тела `mesh`. `layer` — слой
/// отрисовки сетки (окно скина), `None` — обычный мир.
pub fn spawn_rig(
    commands: &mut Commands,
    root: Entity,
    a: &AvatarAssets,
    mesh: &Handle<Mesh>,
    mat: &Handle<BodyMat>,
    face: (Handle<Mesh>, Handle<StandardMaterial>),
    layer: Option<bevy::camera::visibility::RenderLayers>,
) -> Rig {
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
    let joints = Rig { pelvis, waist, chest, neck, hips, knees, shoulders, elbows, face: root }.joints().to_vec();
    let mut body = commands.spawn((
        Mesh3d(mesh.clone()),
        MeshMaterial3d(mat.clone()),
        SkinnedMesh { inverse_bindposes: a.binds.clone(), joints },
        DynamicSkinnedMeshBounds,
        Transform::default(),
        Visibility::default(),
        ChildOf(root),
    ));
    if let Some(layer) = layer.clone() {
        body.insert(layer);
    }
    // Лицо: центр головы — `HEAD_UP` над шеей (как в `avatar_mesh::parts`).
    let mut f = commands.spawn((
        Mesh3d(face.0),
        MeshMaterial3d(face.1),
        Transform::from_translation(Vec3::Y * body::HEAD_UP),
        Visibility::default(),
        bevy::light::NotShadowCaster,
        ChildOf(neck),
    ));
    if let Some(layer) = layer {
        f.insert(layer);
    }
    let face = f.id();
    Rig { pelvis, waist, chest, neck, hips, knees, shoulders, elbows, face }
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn sync(
    mut commands: Commands,
    peers: Res<Peers>,
    mut assets: ResMut<AvatarAssets>,
    (mut materials, mut body_mats): (ResMut<Assets<StandardMaterial>>, ResMut<Assets<BodyMat>>),
    mut meshes: ResMut<Assets<Mesh>>,
    (mut faces, mut images): (ResMut<super::face::FaceAssets>, ResMut<Assets<Image>>),
    time: Res<Time<Real>>,
    mut bodies: Query<(Entity, &mut Avatar, &mut Transform, &mut Visibility)>,
    mut joints: Query<&mut Transform, Without<Avatar>>,
    // Кого уже видели и когда появились первые игроки: сменил скин — сборки нет, вошёл новый — есть.
    (mut known, mut since): (Local<std::collections::HashSet<u32>>, Local<Option<f64>>),
) {
    known.retain(|id| peers.others().any(|(i, _)| i == *id));
    if peers.others().next().is_none() {
        *since = None;
    }
    let now = time.elapsed_secs_f64();
    let dt = time.delta_secs();
    let mut have: HashMap<u32, Entity> = HashMap::new();
    for (e, mut a, mut tf, mut vis) in &mut bodies {
        let peer = peers.others().find(|(id, p)| *id == a.id && p.nick == a.nick && p.look() == a.look).map(|(_, p)| p);
        // Игрок ушёл, сменил ник или скин или ещё ни разу не прислал положение — фигуры нет
        // (со сменой скина она тут же появится заново).
        let face_no = peer.map(|p| p.face).unwrap_or(0);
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
                a.acts.drown = (crate::water::depth_at(tf.translation + Vec3::Y * 0.9) > 0.0).then(Drown::default);
            }
            (true, Some(t)) => {
                let acts = &mut a.acts;
                let melt = acts.drown.as_mut().is_none_or(|d| d.step(&mut acts.dead_at, dt.min(0.1)));
                // Пока тело всплывает, таять рано.
                acts.dead_t = Some(if melt { t + dt } else { (t + dt).min(FADE_FROM) });
            }
            (false, Some(_)) => {
                a.acts.dead_t = None;
                a.acts.drown = None;
                a.acts.born = Some(0.0);
                if let Some((_, mesh, _)) = assets.looks.get(&a.nick) {
                    super::rebuild::start(&mut commands, &mut meshes, &assets.item_mat, (e, a.rig.joints()), mesh);
                }
                a.motion = Motion::new(&seen(&pose, None));
                tf.scale = Vec3::ONE;
                if let Some(mut m) = body_mats.get_mut(&a.mat) {
                    m.base.emissive = LinearRgba::BLACK;
                }
            }
            (false, None) => {}
        }
        let mut s = seen(&pose, vel);
        let dying = a.acts.dead_t.map(death_pose).map(|(crouch, back, size, glow)| {
            // В воде на колени не падают: тело сразу ложится на спину.
            (if a.acts.drown.is_some() { crouch * 0.25 } else { crouch }, back, size, glow)
        });
        if let Some((crouch, ..)) = dying {
            s = Seen { pos: a.acts.dead_at.into(), yaw: a.acts.dead_yaw, pitch: -0.6 * crouch, crouch, vel: Some([0.0; 3]), ..s };
        }
        let drive = a.motion.step(&s, dt);
        tf.translation = Vec3::from(s.pos);
        tf.rotation = Quat::from_rotation_y(a.motion.body_yaw);
        if let Some((_, back, size, glow)) = dying {
            // Заваливается назад вокруг ступней, потом светлеет и тает.
            tf.rotation *= Quat::from_rotation_x(back);
            if let Some(d) = a.acts.drown {
                // Вода покачивает.
                let sway = (d.age * 1.5).min(1.0) * 0.12;
                tf.rotation *= Quat::from_rotation_z((d.age * 1.3).sin() * sway) * Quat::from_rotation_x((d.age * 0.9).cos() * sway * 0.6);
            }
            tf.scale = Vec3::splat(size.max(0.001));
            if let Some(m) = body_mats.get(&a.mat)
                && m.base.emissive != LinearRgba::gray(0.55 * glow)
                && let Some(mut m) = body_mats.get_mut(&a.mat)
            {
                m.base.emissive = LinearRgba::gray(0.55 * glow);
            }
        }
        // Собирается из пикселей: самой фигуры сначала не видно. Прячется видимостью, а не размером:
        // пикселям нужны её настоящие суставы (`rebuild::posed`).
        let hide = dying.is_none() && a.acts.born.is_some_and(super::rebuild::hidden);
        vis.set_if_neq(if hide { Visibility::Hidden } else { Visibility::Inherited });
        if let Some(t) = a.acts.born {
            let t = t + dt.min(0.1);
            a.acts.born = (dying.is_none() && !super::rebuild::done(t)).then_some(t);
        }
        // Удар: короткая красная вспышка (материал трогается только пока она идёт).
        if pose.hurt != a.acts.hurt {
            a.acts.hurt = pose.hurt;
            if dying.is_none() {
                a.acts.flash = FLASH;
                if let Some(f) = a.acts.face.as_mut() {
                    f.hit();
                }
            }
        }
        if a.acts.flash > 0.0 {
            a.acts.flash = (a.acts.flash - dt).max(0.0);
            if let Some(mut m) = body_mats.get_mut(&a.mat) {
                m.base.emissive = FLASH_COLOR * (a.acts.flash / FLASH);
            }
        }
        let rig = a.rig;
        // Лицо: выражение по реакциям, смена — морганием.
        if let Some(anim) = a.acts.face.as_mut() {
            let want = super::face::want(face_no, dying.is_some(), anim.hurting(), tf.translation);
            let (swap, squash) = anim.step(want, dt);
            if let Some(key) = swap {
                commands.entity(rig.face).insert(MeshMaterial3d(faces.material(key, &mut images, &mut materials)));
            }
            if let Ok(mut t) = joints.get_mut(rig.face)
                && t.scale.y != squash
            {
                t.scale.y = squash;
            }
        }
        let mut b = body::solve(&drive);
        let acts = &mut a.acts;
        update_held(&mut commands, a.id, acts, (pose.held, pose.parts), rig.elbows[1], &mut assets, &mut meshes);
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
        // Прыгнул: только что стоял и летит вверх (падение с края и полёт в креативе — нет).
        let ground = !s.air && !s.swim;
        if acts.ground && s.air && !s.fly && s.vel.is_some_and(|v| v[1] > 2.0) {
            crate::sound::play_at(SfxId::Jump, tf.translation);
        }
        acts.ground = ground;
        acts.phase = drive.phase;
    }
    for (id, p) in peers.others() {
        if have.contains_key(&id) {
            continue;
        }
        let Some(pose) = p.pose(now) else {
            continue;
        };
        let look = p.look();
        let fresh = assets.looks.get(&p.nick).is_none_or(|(l, ..)| *l != look);
        if fresh {
            let mesh = painted_body(&mut meshes, &assets, &look);
            let mat = body_mats.add(look.material());
            if let Some((_, old_mesh, old_mat)) = assets.looks.insert(p.nick.clone(), (look, mesh, mat)) {
                meshes.remove(&old_mesh);
                body_mats.remove(&old_mat);
            }
        }
        let (_, mesh, mat) = assets.looks[&p.nick].clone();
        let motion = Motion::new(&seen(&pose, None));
        let key = super::face::want(p.face, false, false, Vec3::from(pose.pos));
        let acts = Acts { swing: pose.swing, hurt: pose.hurt, face: Some(super::face::FaceAnim::new(key)), ..default() };
        let face = (faces.mesh.clone(), faces.material(key, &mut images, &mut materials));
        let root = commands
            .spawn((
                Name::new(format!("avatar {}", p.nick)),
                Transform::from_translation(Vec3::from(pose.pos)).with_rotation(Quat::from_rotation_y(motion.body_yaw)),
                Visibility::default(),
            ))
            .id();
        let rig = spawn_rig(&mut commands, root, &assets, &mesh, &mat, face, None);
        // Новый игрок собирается из пикселей. Кто уже был в мире, когда вошёл я, — просто стоит.
        let from = *since.get_or_insert(now);
        let mut acts = acts;
        if known.insert(id) && now - from > JOIN_QUIET && !pose.dead {
            acts.born = Some(0.0);
            super::rebuild::start(&mut commands, &mut meshes, &assets.item_mat, (root, rig.joints()), &mesh);
        }
        commands.entity(root).insert(Avatar { id, nick: p.nick.clone(), look, motion, rig, acts, mat });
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
    fn drowned_body_floats_up_and_then_melts() {
        let _seed = crate::world::terrain::lock_seed(0);
        // Глубокое место моря.
        let (x, z) = (0..400)
            .map(|i| (0.0, i as f32 * 2.0))
            .find(|(x, z)| crate::world::terrain::surface_y(*x, *z) < crate::water::WATER_Y - 4.0 && crate::water::is_sea(*x, *z) && !crate::seacave::inside(Vec3::new(*x, crate::water::WATER_Y - 3.0, *z)))
            .expect("море");
        let mut at = Vec3::new(x, crate::water::WATER_Y - 3.0, z);
        let (mut d, mut t, mut last) = (Drown::default(), 0.0, at.y);
        while !d.step(&mut at, 1.0 / 60.0) {
            t += 1.0 / 60.0;
            assert!((at.y - last).abs() < 1.4 / 60.0, "без рывков");
            last = at.y;
        }
        assert!((at.y - (crate::water::WATER_Y - DRAFT)).abs() < 0.1, "{}", at.y);
        assert!(t > AFLOAT + 1.5 && t < 9.0, "{t}");
        assert!((at.xz() - Vec2::new(x, z)).length() < 1e-3);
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
