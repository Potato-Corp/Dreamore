//! Руки от первого лица: правая рука R6 (один прямой блок, не гнётся) с предметом из выбранной
//! клетки хотбара. Пустая клетка — руки на экране нет.
//!
//! Рука вращается только в плече, предмет сидит в кулаке жёстко. Взмах — ключевые позы плеча,
//! между ними сглаженная кривая (Катмулл—Ром), сверху пружины: у руки есть инерция и мягкий перелёт.
//! H — быстрый осмотр предмета с двух сторон. Сверху: шаги, бег, плавание, прыжок, отставание за мышью.
//!
//! Рука рисуется только камерой игрока (слой воды), чтобы не попадать в отражения.
//! Тело R6 (body.rs) наоборот видно только в отражениях.

mod body;
pub mod inspect_fx;
pub(crate) mod geo;
pub mod models;
pub mod swing;
pub(crate) mod voxel;

use crate::chat::ChatState;
use crate::inventory::{Inventory, InventoryUi, Item, Tool};
use crate::player::{Player, PlayerCamera};
use crate::water::WATER_LAYER;
use bevy::camera::visibility::RenderLayers;
use bevy::light::NotShadowCaster;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};

/// Плечо относительно камеры и направление руки от плеча к кулаку.
const SHOULDER: Vec3 = Vec3::new(0.31, -0.37, 0.0);
const ARM_DIR: Vec3 = Vec3::new(-0.10, 0.17, -0.50);
const INSPECT_SECS: f32 = 1.7;

#[derive(Component)]
struct ViewRoot;

#[derive(Component)]
pub(crate) struct HeldModel;

/// Невидимое запястье: вся траектория удара (swing.rs). У инструментов с клипами — ПЛЕЧО
/// (ArmPivot из viewmodel/clip.rs). Его дочерний `ToolPivot`, а в нём `HeldModel`.
#[derive(Component)]
struct HandPivot;

/// Точка хвата (ToolPivot): у клипов здесь кулак, вокруг него крутится инструмент.
#[derive(Component)]
struct ToolPivot;

/// Как модель инструмента с клипами сидит в ToolPivot: точка хвата — в начале координат.
pub fn swing_base(item: Item, anim: Option<&crate::viewmodel::ToolAnim>) -> Transform {
    let scale = hold(item).1;
    // Меч в модели лежит плашмя к глазам: поворачиваем кромкой вперёд, как лезвия.
    let turn = if item == Item::Sword { Quat::from_rotation_y(std::f32::consts::FRAC_PI_2) } else { Quat::IDENTITY };
    let lift = anim.and_then(|a| a.pivot).unwrap_or(pivot_lift(item));
    let grip = anim.map_or(Vec3::ZERO, |a| crate::viewmodel::clip::v3(a.grip));
    Transform::from_translation(Vec3::Y * lift * models::VS * scale + grip)
        .with_rotation(turn)
        .with_scale(Vec3::splat(scale))
}

/// Голова инструмента (центр верхних 15% модели) в осях ToolPivot.
pub fn tool_head(item: Item, anim: Option<&crate::viewmodel::ToolAnim>) -> Vec3 {
    use bevy::mesh::VertexAttributeValues;
    let mesh = models::item(item);
    let Some(VertexAttributeValues::Float32x3(pts)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION) else {
        return Vec3::Y * 0.4;
    };
    let base = swing_base(item, anim);
    let local: Vec<Vec3> = pts.iter().map(|p| base.transform_point(Vec3::from_array(*p))).collect();
    let (lo, hi) = local.iter().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.y), b.max(p.y)));
    let top: Vec<Vec3> = local.iter().copied().filter(|p| p.y > hi - (hi - lo) * 0.15).collect();
    top.iter().copied().sum::<Vec3>() / top.len().max(1) as f32
}

/// Точка в осях камеры руки → экран: (0, 0) — прицел, ±1 — края (кадр 16:9).
#[cfg(test)]
pub fn to_screen(p: Vec3, fov_deg: f32) -> Vec2 {
    to_screen_aspect(p, fov_deg, 16.0 / 9.0)
}

/// То же для кадра с отношением сторон `aspect` (ширина / высота).
pub fn to_screen_aspect(p: Vec3, fov_deg: f32, aspect: f32) -> Vec2 {
    let t = (fov_deg * 0.5).to_radians().tan();
    let z = (-p.z).max(0.02);
    Vec2::new(p.x / z / (t * aspect), p.y / z / t)
}

/// Инструменты с процедурными ударами из swing.rs.
fn swing_tool(item: Item) -> bool {
    matches!(item.tool(), Some(Tool::Pickaxe | Tool::Hammer | Tool::Axe | Tool::Sword | Tool::Scythe | Tool::Shovel))
}

/// На сколько клеток модели (вверх от хвата) поднять предмет, чтобы запястье было
/// в основании рукояти.
pub(crate) fn pivot_lift(item: Item) -> f32 {
    match item {
        Item::Pickaxe => 10.0,
        Item::Hammer => 10.0,
        Item::Axe => 11.0,
        Item::Scythe => 8.0,
        Item::Sword => 4.0,
        Item::Shovel => 12.0,
        _ => 0.0,
    }
}

/// Куда смотрит взгляд игрока (пишет mining): топор по пальме бьёт по-другому.
#[derive(Resource, Default)]
pub struct AimTarget(pub Option<crate::nature::Kind>);

/// Блок руки. Виден только с настройкой «Показывать руку».
#[derive(Component)]
struct ArmModel;

/// Рука по настройке: без неё из угла экрана торчит только инструмент (как у референса).
fn arm_visibility(
    settings: Res<crate::save::Settings>,
    inv: Res<Inventory>,
    mut arm: Query<&mut Visibility, With<ArmModel>>,
) {
    // У инструментов с новыми ударами рук нет вовсе: виден только предмет.
    let want = if settings.show_arm && !inv.held().is_some_and(swing_tool) {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    for mut v in &mut arm {
        v.set_if_neq(want);
    }
}

#[derive(Resource)]
pub(crate) struct HandAssets {
    tools: HashMap<Item, (Handle<Mesh>, Transform)>,
    arm: Handle<Mesh>,
    material: Handle<StandardMaterial>,
    /// Удочка по частям: ручка катушки и звенья удилища (основа — в `tools`).
    rod_crank: Handle<Mesh>,
    rod_segs: Vec<Handle<Mesh>>,
    /// Минерал в руке — модель самородка (`HeldGem`), у `HeldModel` пустышка: по её мешу видно, какой минерал.
    gems: HashMap<AssetId<Mesh>, crate::camp::ore::Mineral>,
    /// Так же — жемчужины (`structures::pearls`).
    pearls: HashMap<AssetId<Mesh>, Item>,
}

/// Минерал в руке: та же модель, что у выпавшего самородка (`underground::GemLook`), рядом с `HeldModel`.
#[derive(Component)]
struct HeldGem;

/// Жемчужина в руке: крутится и покачивается сама (`pearls::spin`).
#[derive(Component)]
struct HeldPearl;

#[allow(clippy::type_complexity)]
fn held_pearl(
    mut commands: Commands,
    assets: Res<HandAssets>,
    held: Query<(&Mesh3d, &Transform, &Visibility, &RenderLayers), (With<HeldModel>, Without<HeldPearl>)>,
    mut q: Query<(Entity, &mut Transform, &mut Visibility, Option<&crate::structures::pearls::PearlLook>), With<HeldPearl>>,
) {
    let (Ok((mesh, tf, vis, layer)), Ok((e, mut ptf, mut pvis, look))) = (held.single(), q.single_mut()) else {
        return;
    };
    let want = assets.pearls.get(&mesh.0.id()).copied();
    if look.map(|l| l.item) != want {
        match want {
            Some(item) => {
                commands.entity(e).insert(crate::structures::pearls::PearlLook { item, r: 0.055, layer: Some(layer.clone()) });
            }
            None => {
                commands.entity(e).remove::<crate::structures::pearls::PearlLook>().despawn_children();
            }
        }
    }
    // Висит над ладонью: место от руки, поворот свой.
    ptf.translation = tf.translation + GEM_LIFT * 1.15;
    pvis.set_if_neq(*vis);
}

/// Насколько минерал в руке меньше самородка.
const GEM_IN_HAND: f32 = 0.5;
/// Подъём минерала над кулаком (иначе его закрывает хотбар).
const GEM_LIFT: Vec3 = Vec3::new(0.0, 0.13, 0.0);

impl HandAssets {
    pub(crate) fn material(&self) -> Handle<StandardMaterial> {
        self.material.clone()
    }

    /// Обычный меш предмета.
    pub(crate) fn mesh(&self, item: Item) -> Handle<Mesh> {
        self.tools[&item].0.clone()
    }
}

/// Звено удилища (номер снизу) — гнётся к рыбе при натяжении.
#[derive(Component)]
struct RodSeg(usize);

/// Ручка катушки — сама крутится, когда рыбу подматывают.
#[derive(Component)]
struct RodCrank;

/// Поза руки: плечо (наклон вверх, поворот влево, крен), поворот руки вокруг своей оси
/// (+ показывает внешнюю сторону), сдвиг плеча в метрах и поворот предмета в кулаке вокруг
/// рукояти (+ разворачивает кромку влево) — для боковых ударов кромкой.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
struct Pose([f32; 11]);

impl Pose {
    const REST: Pose = Pose([0.0; 11]);

    fn new(rot: [f32; 3], twist: f32, push: [f32; 3]) -> Pose {
        Pose([
            rot[0], rot[1], rot[2], twist, push[0], push[1], push[2], 0.0, 0.0, 0.0, 0.0,
        ])
    }

    /// Поворот инструмента вокруг кулака в осях камеры: крен (+ — остриё влево, по часовой
    /// против), наклон (+ — остриё к глазам, назад; − — от глаз, вперёд-вниз), поворот (+ — влево).
    fn tool(mut self, roll: f32, pitch: f32, yaw: f32) -> Pose {
        self.0[8] = roll;
        self.0[9] = pitch;
        self.0[10] = yaw;
        self
    }

    fn tool_rotation(&self) -> Quat {
        Quat::from_rotation_y(self.0[10]) * Quat::from_rotation_x(self.0[9]) * Quat::from_rotation_z(self.0[8])
    }

    fn grip(&self) -> Quat {
        Quat::from_rotation_y(self.0[7])
    }

    fn add(self, o: Pose) -> Pose {
        Pose(std::array::from_fn(|i| self.0[i] + o.0[i]))
    }

    fn scale(self, k: f32) -> Pose {
        Pose(self.0.map(|v| v * k))
    }

    fn rotation(&self) -> Quat {
        Quat::from_euler(EulerRot::YXZ, self.0[1], self.0[0], self.0[2])
            * rest_frame()
            * Quat::from_rotation_z(self.0[3])
    }

    fn push(&self) -> Vec3 {
        Vec3::new(self.0[4], self.0[5], self.0[6])
    }
}

/// Оси руки в покое: −Z вдоль руки к кулаку, Y — верх руки.
fn rest_frame() -> Quat {
    let z = -ARM_DIR.normalize();
    let y = (Vec3::Y - z * z.y).normalize();
    Quat::from_mat3(&Mat3::from_cols(y.cross(z), y, z))
}

/// Как набирается скорость на участке до ключевой позы.
#[derive(Clone, Copy)]
enum Ease {
    /// Плавно разогнаться и затормозить (замах, возврат).
    InOut,
    /// Разгон с ускорением (удар).
    In,
    /// Резко и потом мягко (отдача, проводка).
    Out,
}

impl Ease {
    fn apply(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Ease::InOut => t * t * (3.0 - 2.0 * t),
            Ease::In => t * t,
            Ease::Out => 1.0 - (1.0 - t) * (1.0 - t),
        }
    }
}

type Key = (f32, Pose, Ease);


/// Поза с поворотом инструмента в кулаке вокруг рукояти (+ — кромка влево).
fn with_grip(mut pose: Pose, grip: f32) -> Pose {
    pose.0[7] = grip;
    pose
}

/// Косой рубящий удар (топор, меч): из левого верхнего угла широко в правый нижний.
/// Замах быстрый и зависает наверху, удар разгоняется, после него проводка и мягкий возврат.
/// Инструмент поворачивается в кулаке кромкой по ходу удара (иначе бьёт плашмя).
/// `dir` = 1 — слева сверху вправо вниз; −1 — зеркально. `heavy` 0..1 — тяжелее и шире.
fn slash(dir: f32, heavy: f32, grip: f32) -> Vec<Key> {
    let p = Pose::new;
    let h = heavy;
    let m = |pose: Pose| {
        // Зеркало: поворот влево ↔ вправо, крен и сдвиг по X меняют знак.
        let mut q = pose;
        if dir < 0.0 {
            for i in [1, 2, 3, 4, 7, 8, 10] {
                q.0[i] = -q.0[i];
            }
        }
        q
    };
    // Рука справа от центра: зеркальный удар (справа налево) чуть сдвинут, чтобы не уйти за край.
    let shift = if dir < 0.0 { Pose::new([0.0, 0.0, 0.0], 0.0, [-0.08, 0.0, 0.0]) } else { Pose::REST };
    vec![
        // Замах: вверх-влево, остриё заваливается назад за голову.
        (0.28, m(with_grip(p([0.15 + 0.03 * h, 0.20, 0.10], -0.10, [-0.16, 0.14, 0.02]), grip).tool(1.0, 0.35, 0.20)).add(shift), Ease::Out),
        // Короткое зависание наверху.
        (0.36, m(with_grip(p([0.17 + 0.03 * h, 0.21, 0.11], -0.11, [-0.17, 0.15, 0.03]), grip).tool(1.05, 0.40, 0.22)).add(shift), Ease::InOut),
        // Удар наискось через центр экрана вниз-вправо, с разгоном.
        (0.52, m(with_grip(p([-0.03 - 0.02 * h, -0.12, -0.10], 0.10, [0.06, -0.05, -0.08]), grip).tool(-0.65, -0.18, -0.10)).add(shift), Ease::In),
        // Проводка: по инерции чуть дальше и тормозит.
        (0.64, m(with_grip(p([-0.06 - 0.02 * h, -0.15, -0.12], 0.12, [0.08, -0.07, -0.06]), grip * 0.8).tool(-0.78, -0.22, -0.12)).add(shift), Ease::Out),
        (1.0, Pose::REST, Ease::InOut),
    ]
}

/// Поворот инструмента в кулаке при косом ударе: кромка смотрит по ходу удара.
const GRIP_SLASH: f32 = -1.1;

/// Кирка: замах высоко над головой, удар сверху вниз-вперёд остриём, отскок от камня.
fn pick_swing() -> Vec<Key> {
    let p = Pose::new;
    vec![
        (0.30, p([0.22, 0.06, 0.0], -0.05, [-0.08, 0.10, 0.06]).tool(0.10, 0.60, 0.0), Ease::Out),
        (0.38, p([0.24, 0.06, 0.0], -0.05, [-0.08, 0.11, 0.07]).tool(0.10, 0.65, 0.0), Ease::InOut),
        (0.50, p([-0.02, 0.08, 0.02], 0.05, [-0.06, -0.04, -0.10]).tool(0.0, -0.28, 0.0), Ease::In),
        // Отскок: остриё упёрлось и чуть подпрыгнуло назад.
        (0.60, p([0.01, 0.07, 0.02], 0.04, [-0.06, -0.02, -0.08]).tool(0.0, -0.12, 0.0), Ease::Out),
        (1.0, Pose::REST, Ease::InOut),
    ]
}

/// Коса: замах вправо-назад, широкий мах справа налево у самой земли, как косят траву.
fn scythe_swing() -> Vec<Key> {
    // По рисунку пользователя: коса поднимается снизу-слева вверх (лезвие наверху, смотрит влево),
    // потом рушится вперёд-вниз — лезвие уходит к земле перед игроком, как крюком.
    let p = Pose::new;
    vec![
        (0.28, p([0.18, 0.12, 0.04], 0.0, [-0.05, 0.10, 0.05]).tool(0.30, 0.45, 0.10), Ease::Out),
        (0.36, p([0.20, 0.13, 0.04], 0.0, [-0.05, 0.11, 0.06]).tool(0.32, 0.50, 0.10), Ease::InOut),
        (0.52, p([-0.04, 0.06, 0.0], 0.0, [-0.04, -0.04, -0.12]).tool(-0.15, -0.85, -0.05), Ease::In),
        (0.64, p([-0.06, 0.05, 0.0], 0.0, [-0.04, -0.06, -0.10]).tool(-0.20, -0.95, -0.05), Ease::Out),
        (1.0, Pose::REST, Ease::InOut),
    ]
}

/// Сколько разных ударов чередует инструмент: топор и меч бьют то слева, то справа.
fn variants(tool: Tool) -> usize {
    match tool {
        Tool::Axe | Tool::Sword => 2,
        _ => 1,
    }
}

/// Ключевые позы взмаха (доля времени, поза, как к ней прийти) и длительность.
/// Положительный наклон поднимает руку, отрицательный опускает; поворот + — влево.
/// `variant` — номер варианта удара (см. `variants`), 0 — основной.
fn swing(tool: Tool, variant: usize) -> (Vec<Key>, f32) {
    let p = Pose::new;
    let secs = 1.0 / tool.stats().swings_per_sec;
    let keys = match tool {
        Tool::Axe | Tool::Sword => {
            let heavy = if tool == Tool::Axe { 1.0 } else { 0.0 };
            let dir = if variant.is_multiple_of(variants(tool)) { 1.0 } else { -1.0 };
            // У меча клинок повёрнут иначе, чем лезвие топора: ещё четверть оборота,
            // чтобы бил кромкой, а не плашмя.
            let grip = if tool == Tool::Axe { GRIP_SLASH } else { GRIP_SLASH + std::f32::consts::FRAC_PI_2 };
            slash(dir, heavy, grip)
        }
        Tool::Pickaxe | Tool::Hammer | Tool::Shovel | Tool::Staff => pick_swing(),
        Tool::Scythe => scythe_swing(),
        // Удочка: удилище далеко за плечо и хлёсткий заброс вперёд.
        Tool::Rod => vec![
            (
                0.36,
                p([1.0, 0.0, 0.0], 0.0, [0.0, 0.06, 0.06]),
                Ease::InOut,
            ),
            (
                0.52,
                p([-0.40, 0.04, 0.0], 0.0, [0.0, -0.02, -0.10]),
                Ease::In,
            ),
            (
                0.68,
                p([-0.30, 0.03, 0.0], 0.0, [0.0, -0.01, -0.07]),
                Ease::Out,
            ),
            (1.0, Pose::REST, Ease::InOut),
        ],
        // Корзина: приподнять и показать.
        Tool::Basket => vec![
            (
                0.40,
                p([0.30, 0.25, 0.10], 0.2, [-0.05, 0.05, -0.04]),
                Ease::InOut,
            ),
            (
                0.65,
                p([0.27, 0.22, 0.09], 0.18, [-0.05, 0.045, -0.04]),
                Ease::Out,
            ),
            (1.0, Pose::REST, Ease::InOut),
        ],
    };
    let secs = match tool {
        Tool::Rod => 1.0,
        Tool::Basket => 0.9,
        _ => secs,
    };
    (keys, secs)
}

/// Осмотр (H): рука к центру, сначала внутренняя сторона, потом внешняя, обратно.
/// Бросок из-за плеча: хлёсткий выброс вперёд-вниз и плавный возврат. `k` — сила (0..1).
fn throw_keys(k: f32) -> Vec<Key> {
    let p = Pose::new;
    vec![
        (
            0.22,
            p([-0.75 * k, -0.06, 0.08], -0.1, [0.0, -0.01, -0.20 * k]),
            Ease::Out,
        ),
        (
            0.48,
            p([-0.55 * k, -0.04, 0.05], -0.05, [0.0, -0.03, -0.12 * k]),
            Ease::InOut,
        ),
        (1.0, Pose::REST, Ease::InOut),
    ]
}

fn inspect() -> Vec<Key> {
    let p = Pose::new;
    let (rot, push) = ([0.22, 0.28, 0.0], [-0.06, 0.04, -0.02]);
    vec![
        (0.20, p(rot, -1.0, push), Ease::InOut),
        (0.40, p(rot, -0.9, push), Ease::InOut),
        (0.62, p(rot, 1.1, push), Ease::InOut),
        (0.82, p(rot, 1.0, push), Ease::InOut),
        (1.0, Pose::REST, Ease::InOut),
    ]
}

/// Поза в момент `s` (0..1): плавная кривая Катмулла—Рома через ключевые позы
/// (движение дугой, без углов), скорость на участке задаёт `Ease`.
fn sample(keys: &[Key], s: f32) -> Pose {
    let mut pts: Vec<(f32, Pose)> = vec![(0.0, Pose::REST)];
    pts.extend(keys.iter().map(|&(t, p, _)| (t, p)));
    for i in 0..keys.len() {
        let (t0, t1) = (pts[i].0, pts[i + 1].0);
        if s <= t1 {
            let u = keys[i].2.apply((s - t0) / (t1 - t0).max(1e-4));
            let p0 = pts[i.saturating_sub(1)].1;
            let (p1, p2) = (pts[i].1, pts[i + 1].1);
            let p3 = pts[(i + 2).min(pts.len() - 1)].1;
            let (u2, u3) = (u * u, u * u * u);
            return Pose(std::array::from_fn(|k| {
                let (a, b, c, d) = (p0.0[k], p1.0[k], p2.0[k], p3.0[k]);
                0.5 * (2.0 * b + (c - a) * u + (2.0 * a - 5.0 * b + 4.0 * c - d) * u2 + (3.0 * b - a - 3.0 * c + d) * u3)
            }));
        }
    }
    Pose::REST
}

/// Как предмет сидит в кулаке: куда смотрит рукоять (`up`) и бьющая сторона (`front`), в осях руки
/// (−Z вдоль руки вперёд, Y вверх, X вправо). Рукоять поперёк кулака, чуть наклонена вперёд.
/// Куда смотрит кромка: вперёд и чуть вправо. Инструмент держится справа от центра экрана,
/// и из-за перспективы строго «вперёд» выглядит как «влево»; поправка это компенсирует.
const FORWARD: Vec3 = Vec3::new(0.35, 0.0, -1.0);

/// Куда смотрит остриё инструмента в покое, в осях камеры (X вправо, Y вверх, −Z вперёд):
/// вверх и от глаз, чуть вправо — на экране инструмент стоит прямо и уходит вдаль,
/// а не заваливается к центру из-за перспективы.
const TOOL_UP_CAM: Vec3 = Vec3::new(0.80, 0.62, -0.60);

fn rest_rotation(item: Item) -> Quat {
    if matches!(
        item.tool(),
        Some(Tool::Pickaxe | Tool::Hammer | Tool::Axe | Tool::Sword | Tool::Scythe)
    ) {
        let to_arm = rest_frame().inverse();
        let y = (to_arm * TOOL_UP_CAM).normalize();
        // Кромка (бьющая сторона) — вперёд-вниз, по ходу удара.
        let front = to_arm * Vec3::new(0.0, -0.3, -1.0);
        let z = -(front - y * front.dot(y)).normalize();
        return Quat::from_mat3(&Mat3::from_cols(y.cross(z), y, z));
    }
    let (up, front) = match item.tool() {
        // Меч: кромка вперёд, по ходу удара.
        Some(Tool::Sword) => (Vec3::new(0.0, 1.0, -0.55), FORWARD),
        Some(Tool::Rod) => (Vec3::new(0.0, 1.0, -0.9), Vec3::new(0.0, 0.0, -1.0)),
        Some(Tool::Basket) => return Quat::from_rotation_y(-0.4),
        // Рыба лежит в ладони носом вперёд, боком к глазам.
        None if matches!(item, Item::Fish(_)) => {
            (Vec3::new(-0.15, 0.45, -1.0), Vec3::new(1.0, 0.3, 0.0))
        }
        // Ведро наклонено к глазам: видно, что внутри.
        None if matches!(item, Item::Bucket | Item::WaterBucket | Item::HamsterBucket | Item::SulfurBucket) => (Vec3::new(0.0, 1.0, -0.04), Vec3::new(0.0, 0.0, -1.0)),
        None => (Vec3::new(0.0, 1.0, -0.3), Vec3::new(0.0, 0.0, -1.0)),
        // Коса: лезвие вперёд, кромка снизу — мах вперёд-вниз идёт кромкой.
        Some(Tool::Scythe) => (Vec3::new(0.0, 1.0, -0.45), FORWARD),
        // Кирка и топор: остриё (кромка) строго вперёд, по ходу удара.
        Some(_) => (Vec3::new(0.0, 1.0, -0.75), FORWARD),
    };
    let y = up.normalize();
    let z = -(front - y * front.dot(y)).normalize();
    Quat::from_mat3(&Mat3::from_cols(y.cross(z), y, z))
}

/// Сдвиг и размер предмета: корзина стоит на кулаке, меньше.
fn hold(item: Item) -> (Vec3, f32) {
    match item.tool() {
        Some(Tool::Basket) => (Vec3::new(0.0, 0.0, 0.0), 0.6),
        // Инструменты крупнее (пользователь: «как две точечки на экране»).
        Some(Tool::Rod) => (Vec3::ZERO, 0.55),
        Some(_) => (Vec3::ZERO, 0.8),
        None if matches!(item, Item::Fish(_)) => (Vec3::new(0.0, 0.02, 0.0), 0.5),
        // Постройки в руке — маленькой копией.
        None if item == Item::Torch => (Vec3::new(0.0, 0.03, 0.0), 0.6),
        None if item.station() && item != Item::Torch => (Vec3::new(0.0, 0.02, 0.0), 0.38),
        None if matches!(item, Item::Bucket | Item::WaterBucket | Item::HamsterBucket | Item::SulfurBucket) => (Vec3::new(0.0, -0.015, 0.0), 0.9),
        None if matches!(item, Item::Glass | Item::Brick) => (Vec3::ZERO, 0.6),
        None if matches!(item, Item::Block(_)) => (Vec3::new(0.0, 0.03, 0.0), 0.45),
        None => (Vec3::ZERO, 1.0),
    }
}

/// Зеркальная копия меша (лево — право): вместе с отражённой позой даёт точное отражение главной руки.
pub(crate) fn mirrored(mesh: Mesh) -> Mesh {
    let n = mesh.count_vertices() as u32;
    let mut idx: Vec<u32> = mesh.indices().map_or_else(|| (0..n).collect(), |i| i.iter().map(|v| v as u32).collect());
    // Отражение выворачивает треугольники: обходим их в обратную сторону.
    for t in idx.as_chunks_mut::<3>().0 {
        t.swap(1, 2);
    }
    let mut m = mesh.transformed_by(Transform::from_scale(Vec3::new(-1.0, 1.0, 1.0)));
    m.insert_indices(bevy::mesh::Indices::U32(idx));
    m
}

/// Поза предмета во второй руке (оси камеры): покой главной руки, отражённый влево.
pub(crate) fn offhand_pose(item: Item, assets: &HandAssets, lib: &crate::viewmodel::AnimLibrary, cfg: &swing::ToolAnimationConfig) -> Transform {
    // Та же цепочка, что в `animate` для покоя: плечо → запястье → хват → предмет.
    let arm = Transform::from_translation(SHOULDER).with_rotation(Pose::REST.rotation());
    let back = Pose::REST.rotation().inverse();
    let base = assets.tools[&item].1;
    let right = match item.tool().filter(|_| swing_tool(item)) {
        None => arm * base,
        Some(tool) => match lib.get(tool).filter(|_| tool != Tool::Shovel) {
            Some(anim) => {
                let rig = anim.rest.pose();
                let pivot = Transform::from_translation(back * (rig.arm_pos - SHOULDER)).with_rotation(back * rig.arm_rot);
                let grip = Transform::from_translation(rig.tool_pos).with_rotation(rig.tool_rot);
                let mut model = swing_base(item, Some(anim));
                model.scale *= rig.scale;
                arm * pivot * grip * model
            }
            None => {
                let s = swing::Sampled::of(idle_pose(cfg, tool));
                arm * Transform::from_translation(back * (cfg.base - SHOULDER + s.pos)).with_rotation(back * s.rot) * base
            }
        },
    };
    let (t, r) = (right.translation, right.rotation);
    Transform { translation: Vec3::new(-t.x, t.y, t.z), rotation: Quat::from_xyzw(r.x, -r.y, -r.z, r.w), scale: right.scale }
}

/// Пружина: тянется к цели с инерцией. `freq` — частота (быстрота), `damp` < 1 — с перелётом.
#[derive(Clone, Copy, Default)]
struct Spring {
    x: f32,
    v: f32,
}

impl Spring {
    fn step(&mut self, target: f32, freq: f32, damp: f32, dt: f32) {
        let w = freq * std::f32::consts::TAU;
        // Мелкие шаги, чтобы жёсткая пружина не разлеталась на низком FPS.
        let n = (dt / 0.004).ceil().max(1.0);
        let h = dt / n;
        for _ in 0..n as usize {
            let a = w * w * (target - self.x) - 2.0 * damp * w * self.v;
            self.v += a * h;
            self.x += self.v * h;
        }
    }
}

/// Рука коротко толкает вперёд (поставил блок).
#[derive(Resource, Default)]
pub struct UsePush(pub bool);

/// Удар модуля `viewmodel_anim` начался: до попадания (`Strike`) столько секунд. Нужен сети (`net::visible`).
#[derive(Message, Clone, Copy, Debug)]
pub struct SwingBegan {
    pub impact_in: f32,
}

/// Удар инструментом дошёл до цели (середина взмаха): по нему считается добыча.
#[derive(Message, Clone, Copy, Debug)]
pub struct Strike {
    pub tool: Tool,
}

#[derive(Default)]
struct HandState {
    /// Какой предмет сейчас показан.
    shown: Option<Option<Item>>,
    /// Рука убрана вниз (при смене предмета): пружина от 0 (в кадре) до 1 (за кадром).
    away: Spring,
    /// Идущая анимация (взмах или осмотр) и её доля 0..1.
    anim: Option<f32>,
    inspecting: bool,
    keys: Vec<Key>,
    anim_secs: f32,
    pose: [Spring; 11],
    /// Когда во взмахе удар (доля 0..1); `None` — уже был или не взмах.
    impact: Option<f32>,
    /// Какой вариант удара следующий.
    variant: usize,
    bob_phase: f32,
    bob_amount: f32,
    sprint: f32,
    swim: f32,
    land: Spring,
    was_ground: bool,
    last_vy: f32,
    sway: Vec2,
    last_look: Vec2,
    time: f32,
    /// Сколько держали Q в прошлом кадре (бросок — когда отпустили).
    charge: f32,
    /// Идущий процедурный удар (swing.rs).
    run: Option<SwingRun>,
    /// Последняя показанная поза запястья (для плавного начала нового удара).
    tool_pose: swing::Sampled,
    last_swing: f32,
    /// Хлыст: пружины доворота предмета (ось-угол в осях камеры) и прошлый поворот запястья.
    lag: [Spring; 3],
    prev_rot: Option<Quat>,
    /// Удары по клипам из assets/animations с «живостью» (viewmodel/feel.rs).
    drv: crate::viewmodel::feel::Driver,
    /// Кликнули в конце удара: следующий сразу за ним.
    queued: bool,
    seed: u32,
    /// Последние увиденные счётчики забросов и срывов рыбалки.
    rod_casts: u32,
    rod_snaps: u32,
    /// Какой вариант осмотра (H) был в прошлый раз: следующий — другой.
    last_inspect: Option<String>,
    /// Модуль viewmodel_anim: бег в прошлом кадре, здоровье, идёт ли терраформинг посохом.
    vm_sprint: bool,
    vm_health: f32,
    vm_tf: bool,
}

#[derive(Clone, Copy)]
struct SwingRun {
    spec: swing::SwingSpec,
    t: f32,
    struck: bool,
    /// Прошлая поза в начале удара: разница гасится за `blend_secs`.
    carry: swing::Sampled,
}

impl Default for swing::Sampled {
    fn default() -> Self {
        swing::Sampled { pos: Vec3::ZERO, rot: Quat::IDENTITY, whip: 0.0 }
    }
}

/// Поза покоя инструмента.
fn idle_pose(cfg: &swing::ToolAnimationConfig, tool: Tool) -> swing::ToolPose {
    match tool {
        Tool::Scythe => cfg.scythe.idle,
        Tool::Axe => cfg.axe.idle,
        Tool::Sword => cfg.sword.idle,
        Tool::Shovel => cfg.shovel.idle,
        _ => cfg.pickaxe.idle,
    }
}

/// Рука занята (леска заброшена, идёт мини-игра): ЛКМ не начинает взмах.
#[derive(Resource, Default)]
pub struct HandLock(pub bool);

/// Сбросить руку (взмах, осмотр) и показать её заново: ставит death_system при возрождении.
#[derive(Resource, Default)]
pub struct HandsReset(pub bool);

/// Где кончик удочки в мире (если удочка в руке и видна).
#[derive(Resource, Default)]
pub struct RodTip(pub Option<Vec3>);

/// Тест: заморозить позу в доле `f` (0..1), без пружин, чтобы снять снимком (/pose).
/// Второе поле: 0 — основной удар, 1 и 2 — боковые удары, 3 — осмотр.
#[derive(Resource, Default)]
pub struct PosePreview(pub Option<f32>, pub u8);

/// Когда рука пишет свои Transform.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct HandAnimate;

pub struct HandsPlugin;

impl Plugin for HandsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PosePreview>()
            .add_message::<Strike>()
            .add_message::<SwingBegan>()
            .init_resource::<HandLock>()
            .init_resource::<UsePush>()
            .init_resource::<HeldVariants>()
            .init_resource::<HandsReset>()
            .init_resource::<inspect_fx::InspectFx>()
            .init_resource::<inspect_fx::InspectRequest>()
            .init_resource::<RodTip>()
            .init_resource::<swing::ToolAnimationConfig>()
            .init_resource::<AimTarget>()
            .add_systems(PostUpdate, rod_tip.after(TransformSystems::Propagate))
            .add_systems(Startup, setup)
            .add_systems(
                Update,
                (
                    (
                        inspect_fx::chat,
                        spawn_view,
                        // Рука — после движения и взгляда игрока, до камеры (она читает доворот за
                        // взмахом) и до пересчёта Transform: рука идёт за камерой в том же кадре.
                        animate.run_if(crate::menu::in_world).in_set(HandAnimate).after(crate::player::PlayerSystems::Move).before(crate::player::PlayerSystems::Camera),
                        hide_outside_world.run_if(not(crate::menu::in_world)),
                        rod_rig,
                        tint_held,
                        held_gem,
                        held_pearl,
                        inspect_fx::sync,
                    )
                        .chain(),
                    arm_visibility,
                    body::spawn,
                    body::animate,
                ),
            );
    }
}

/// Минерал в руке: модель самородка там же, где была бы модель руки.
#[allow(clippy::type_complexity)]
fn held_gem(
    mut commands: Commands,
    assets: Res<HandAssets>,
    held: Query<(&Mesh3d, &Transform, &Visibility, &bevy::camera::visibility::RenderLayers), (With<HeldModel>, Without<HeldGem>)>,
    mut gem: Query<(Entity, &mut Transform, &mut Visibility, Option<&crate::camp::underground::GemLook>), With<HeldGem>>,
) {
    let (Ok((mesh, tf, vis, layer)), Ok((e, mut gtf, mut gvis, look))) = (held.single(), gem.single_mut()) else {
        return;
    };
    let want = assets.gems.get(&mesh.0.id()).copied();
    if look.map(|l| l.mineral) != want {
        match want {
            Some(m) => {
                commands.entity(e).insert(crate::camp::underground::GemLook { mineral: m, layer: Some(layer.clone()), scale: GEM_IN_HAND });
            }
            None => {
                commands.entity(e).remove::<crate::camp::underground::GemLook>().despawn_children();
            }
        }
    }
    // Положение и поворот — как у модели руки (анимации, еда), размер свой.
    gtf.translation = tf.translation + GEM_LIFT;
    gtf.rotation = tf.rotation * Quat::from_rotation_x(0.5);
    gvis.set_if_neq(*vis);
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let tools = Item::all()
        .into_iter()
        .map(|item| {
            let (offset, scale) = hold(item);
            let tf = if swing_tool(item) {
                // Положение и поворот задаёт запястье (HandPivot), здесь только подъём над ним.
                // Меч в модели лежит плашмя к глазам: поворачиваем кромкой вперёд, как лезвия.
                swing_base(item, None)
            } else {
                Transform::from_translation(models::fist() + offset)
                    .with_rotation(rest_rotation(item))
                    .with_scale(Vec3::splat(scale))
            };
            // Минерал рисует `HeldGem`, фонарь, факел и цветок — `qol::held_light`; у модели руки — невидимая крошка.
            let mesh = match item {
                Item::Ore(_) | Item::Lamp | Item::Torch | Item::Flower(_) | Item::SeaHeart | Item::SeaEye => Mesh::from(Cuboid::new(1e-4, 1e-4, 1e-4)),
                _ => models::item(item),
            };
            (item, (meshes.add(mesh), tf))
        })
        .collect::<HashMap<_, _>>();
    let gems = tools
        .iter()
        .filter_map(|(item, (mesh, _))| match item {
            Item::Ore(m) => Some((mesh.id(), *m)),
            _ => None,
        })
        .collect();
    let pearls = tools.iter().filter(|(i, _)| crate::structures::pearls::is_pearl(**i)).map(|(i, (mesh, _))| (mesh.id(), *i)).collect();
    // Удочка в руке — основа без удилища и ручки: их рисуют звенья (`rod_rig`).
    let (rod_base, rod_crank, rod_segs) = models::rod_parts([0; 3]);
    let mut tools = tools;
    if let Some(entry) = tools.get_mut(&Item::FishingRod) {
        entry.0 = meshes.add(rod_base);
    }
    let material = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        perceptual_roughness: 0.6,
        reflectance: 0.3,
        ..default()
    });
    commands.insert_resource(HandAssets {
        tools,
        arm: meshes.add(models::arm()),
        material,
        rod_crank: meshes.add(rod_crank),
        rod_segs: rod_segs.into_iter().map(|m| meshes.add(m)).collect(),
        gems,
        pearls,
    });
}

/// Как только появилась камера игрока, вешаем на неё руку: плечо → блок руки и предмет в кулаке.
fn spawn_view(
    mut commands: Commands,
    assets: Res<HandAssets>,
    lib: Res<crate::viewmodel::AnimLibrary>,
    camera: Query<Entity, Added<PlayerCamera>>,
) {
    for cam in &camera {
        // Своя камера руки видит только свой слой; без неё — слой воды камеры мира.
        let layer = RenderLayers::layer(if lib.common.own_camera { crate::viewmodel::VIEWMODEL_LAYER } else { WATER_LAYER });
        let part = |mesh: Handle<Mesh>| {
            (
                Mesh3d(mesh),
                MeshMaterial3d(assets.material.clone()),
                Transform::IDENTITY,
                NotShadowCaster,
                layer.clone(),
            )
        };
        commands.entity(cam).with_children(|c| {
            c.spawn((
                ViewRoot,
                Transform::from_translation(SHOULDER),
                Visibility::Hidden,
            ))
            .with_children(|root| {
                root.spawn((ArmModel, part(assets.arm.clone())));
                root.spawn((HandPivot, Transform::IDENTITY, Visibility::Inherited))
                    .with_children(|pivot| {
                        pivot.spawn((ToolPivot, Transform::IDENTITY, Visibility::Inherited)).with_children(|pivot| {
                        pivot.spawn((HeldGem, Transform::IDENTITY, Visibility::Inherited, layer.clone()));
                        pivot.spawn((HeldPearl, Transform::IDENTITY, Visibility::Inherited));
                        pivot.spawn((HeldModel, part(Handle::default()))).with_children(|held| {
                            // Удочка: ручка катушки и цепочка звеньев (каждое — дочернее предыдущего).
                            held.spawn((RodCrank, part(assets.rod_crank.clone()), Visibility::Hidden))
                                .insert(Transform::from_translation(models::REEL_AXIS * models::VS));
                            let mut parent = held.spawn((
                                RodSeg(0),
                                part(assets.rod_segs[0].clone()),
                                Visibility::Hidden,
                            ));
                            parent.insert(Transform::from_xyz(0.0, models::ROD_BANDS[0] as f32 * models::VS, 0.0));
                            fn chain(p: &mut ChildSpawnerCommands, i: usize, assets: &HandAssets, layer: &RenderLayers) {
                                if i >= assets.rod_segs.len() {
                                    return;
                                }
                                let dy = (models::ROD_BANDS[i] - models::ROD_BANDS[i - 1]) as f32 * models::VS;
                                p.spawn((
                                    RodSeg(i),
                                    Mesh3d(assets.rod_segs[i].clone()),
                                    MeshMaterial3d(assets.material.clone()),
                                    Transform::from_xyz(0.0, dy, 0.0),
                                    NotShadowCaster,
                                    layer.clone(),
                                    Visibility::Inherited,
                                ))
                                .with_children(|c| chain(c, i + 1, assets, layer));
                            }
                            parent.with_children(|c| chain(c, 1, &assets, &layer));
                        });
                        });
                    });
            });
        });
    }
}

/// Кончик удочки: верхняя клетка удилища в мировых координатах.
fn rod_tip(
    inv: Res<Inventory>,
    held: Query<(&GlobalTransform, &InheritedVisibility), With<HeldModel>>,
    cam: Query<&GlobalTransform, With<PlayerCamera>>,
    segs: Query<(&RodSeg, &GlobalTransform)>,
    lib: Res<crate::viewmodel::AnimLibrary>,
    mut tip: ResMut<RodTip>,
) {
    let want = if inv.held() == Some(Item::FishingRod)
        && let Ok((g, vis)) = held.single()
        && vis.get()
        && let Ok(cam) = cam.single()
    {
        // Удочку рисует камера руки со своим углом обзора: переводим в точку мира на том же месте экрана.
        // Кончик — на верхнем звене (оно гнётся).
        let last = models::ROD_BANDS.len() - 2;
        let p = match segs.iter().find(|(s, _)| s.0 == last) {
            Some((_, sg)) => sg.transform_point(Vec3::new(-0.5, 50.5 - models::ROD_BANDS[last] as f32, -0.5) * models::VS),
            None => g.transform_point(Vec3::new(-0.5, 50.5, -0.5) * models::VS),
        };
        Some(crate::viewmodel::to_world_view(p, cam, &lib))
    } else {
        None
    };
    if tip.0 != want {
        tip.0 = want;
    }
}

/// Плавное приближение с частотой `rate` (не зависит от FPS).
fn follow(v: f32, target: f32, rate: f32, dt: f32) -> f32 {
    v + (target - v) * (1.0 - (-rate * dt).exp())
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn animate(
    time: Res<Time>,
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    inv: Res<Inventory>,
    inv_ui: Res<InventoryUi>,
    chat: Res<ChatState>,
    assets: Res<HandAssets>,
    preview: Res<PosePreview>,
    cursor: Query<&CursorOptions, With<PrimaryWindow>>,
    player: Query<&Player>,
    mut root: Query<(&mut Transform, &mut Visibility), (With<ViewRoot>, Without<HeldModel>, Without<HandPivot>, Without<ToolPivot>)>,
    mut held: Query<(&mut Mesh3d, &mut Transform), (With<HeldModel>, Without<ViewRoot>, Without<HandPivot>, Without<ToolPivot>)>,
    (lock, charge, cfg, aim, lib, aim_hit, anim_preview, fishing, carry): (
        Res<HandLock>,
        Res<crate::drops::Charge>,
        Res<swing::ToolAnimationConfig>,
        Res<AimTarget>,
        Res<crate::viewmodel::AnimLibrary>,
        Res<crate::viewmodel::AimHit>,
        Res<crate::viewmodel::AnimPreview>,
        Res<crate::fishing::Fishing>,
        Res<crate::item_physics::Carry>,
    ),
    (mut pivot, mut tpivot, mut kick, mut fx, mut inspect_req, mut arm_q, (mut animator, calib, mut landed, (vitals, mut reset, mut use_push, death, mut eat, foe))): (
        Query<&mut Transform, (With<HandPivot>, Without<ViewRoot>, Without<HeldModel>, Without<ToolPivot>)>,
        Query<&mut Transform, (With<ToolPivot>, Without<ViewRoot>, Without<HeldModel>, Without<HandPivot>)>,
        ResMut<crate::player::ViewKick>,
        ResMut<inspect_fx::InspectFx>,
        ResMut<inspect_fx::InspectRequest>,
        Query<&mut Transform, (With<ArmModel>, Without<ViewRoot>, Without<HeldModel>, Without<HandPivot>, Without<ToolPivot>)>,
        (
            ResMut<crate::viewmodel::bridge::Animator>,
            Res<crate::viewmodel::bridge::GripCalib>,
            MessageReader<crate::viewmodel::bridge::StrikeLanded>,
            (Res<crate::hud::Vitals>, ResMut<HandsReset>, ResMut<UsePush>, Res<crate::death_system::DeathState>, ResMut<crate::viewmodel::eating::Eating>, Option<Res<crate::net::pvp::PlayerAim>>),
        ),
    ),
    (mut strikes, mut started, mut impacts, mut sounds, mut began): (
        MessageWriter<Strike>,
        MessageWriter<crate::viewmodel::ToolSwingStarted>,
        MessageWriter<crate::viewmodel::ToolImpact>,
        MessageWriter<crate::viewmodel::ToolSound>,
        MessageWriter<SwingBegan>,
    ),
    mut st: Local<HandState>,
) {
    let (Ok((mut root_tf, mut root_vis)), Ok((mut held_mesh, mut held_tf)), Ok(p), Ok(mut pivot_tf), Ok(mut tpivot_tf), Ok(mut arm_tf)) =
        (root.single_mut(), held.single_mut(), player.single(), pivot.single_mut(), tpivot.single_mut(), arm_q.single_mut())
    else {
        return;
    };
    let animator = &mut animator.0;
    // Обычная ссылка вместо Local: поля можно занимать по отдельности.
    let st: &mut HandState = &mut st;
    let dt = time.delta_secs().min(0.05);
    st.time += dt;
    *fx = inspect_fx::InspectFx::default();
    let eat: &mut crate::viewmodel::eating::Eating = &mut eat;
    let want = eat.test.or(inv.held());
    // После возрождения (death_system): рука заново, как при первом показе, без старого взмаха.
    if reset.0 {
        reset.0 = false;
        animator.cancel(0.0);
        eat.reset();
        st.shown = None;
        st.inspecting = false;
    }

    // Смена предмета: рука уходит вниз, за кадром меняется предмет, рука возвращается.
    // Пустая клетка — руки нет совсем.
    if st.shown != Some(want) {
        animator.cancel(0.15);
        st.anim = None;
        st.impact = None;
        st.run = None;
        st.drv.run = None;
        st.queued = false;
        st.prev_rot = None;
        st.lag = Default::default();
        let first = st.shown.is_none();
        let hidden = st.shown == Some(None);
        if first || hidden || (st.away.x > 0.85 && !eat.finishing()) {
            // Отладочный показ еды начинается со смены предмета: его не сбрасываем.
            let test = eat.test;
            eat.reset();
            eat.test = test;
            st.shown = Some(want);
            if let Some(item) = want {
                let (mesh, tf) = &assets.tools[&item];
                held_mesh.0 = mesh.clone();
                *held_tf = *tf;
                // Из пустой руки или при запуске новая рука поднимается снизу.
                if first || hidden {
                    st.away.x = 1.0;
                    st.away.v = 0.0;
                }
            }
        }
    }
    // Съел штуку: рука уходит вниз, за кадром берёт следующую.
    if eat.refill && !eat.active() && st.away.x > 0.85 {
        eat.reset();
    }
    let target_away = if st.shown != Some(want) || want.is_none() || carry.0.is_some() || eat.refill || crate::picture::viewing() {
        // Несёт предмет с земли — инструмент опущен.
        1.0
    } else {
        0.0
    };
    // Опускается быстро, поднимается упруго с лёгким перелётом.
    let (freq, damp) = if target_away > 0.5 {
        (3.2, 1.0)
    } else {
        (2.2, 0.62)
    };
    st.away.step(target_away, freq, damp, dt);
    // Смерть: рука опускается и прячется, после возрождения поднимается снизу (death_system).
    let raise = death.viewmodel_raise();
    let visible = raise > 0.0 && st.shown.flatten().is_some() && !(want.is_none() && st.away.x > 0.95);
    *root_vis = if visible {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    if !visible {
        animator.reset();
        if eat.active() || eat.refill {
            eat.reset();
        }
        st.vm_tf = false;
    }
    let Some(item) = st.shown.flatten() else {
        return;
    };

    let playing = cursor
        .single()
        .is_ok_and(|c| c.grab_mode != CursorGrabMode::None)
        && !inv_ui.open
        && !chat.open
        && !death.input_blocked();
    // Темп у всех инструментов один: рукоять с наковальни прибавляет силу, а не скорость.
    let quick = if item.upgradable() { crate::inventory::mods::SWING } else { 1.0 } * crate::shop::haste();
    eat.hand_ready = st.shown == Some(want) && st.away.x < 0.2 && (st.anim.is_none() || st.inspecting);
    if eat.active() && st.inspecting {
        st.anim = None;
        st.inspecting = false;
    }
    // Пока ест, ни ударов, ни осмотра.
    let ready_hand = playing && st.away.x < 0.2 && !lock.0 && !eat.active();
    // Инструменты с клипами из assets/animations (лопата — по-старому, swing.rs).
    let clip_anim = item.tool().filter(|t| *t != Tool::Shovel).and_then(|t| lib.get(t));
    // Осмотр на H по клипам (меч, топор, молот): assets/animations/inspect/*.ron.
    let inspect_info = clip_anim.and_then(|a| a.inspect.as_ref());
    let inspecting_clip = st.drv.run.as_ref().is_some_and(|r| r.clip.starts_with("inspect"));

    // ---- Модуль viewmodel_anim (viewmodel/bridge.rs): удары, осмотры, подъём посоха. ----
    use crate::viewmodel::bridge;
    let vt = bridge::anim_tool(item);
    for l in landed.read() {
        animator.hit(l.0);
    }
    // Прерывания: начало бега, прыжок, урон, смерть.
    let sprint_now = keys.pressed(KeyCode::ShiftLeft) && keys.pressed(KeyCode::KeyW);
    if keys.just_pressed(KeyCode::Space) || (sprint_now && !st.vm_sprint) || vitals.health < st.vm_health - 1e-3 || vitals.health <= 0.0 {
        animator.cancel(0.15);
    }
    st.vm_sprint = sprint_now;
    st.vm_health = vitals.health;
    // Посох земли: терраформинг идёт, пока зажата ЛКМ (mining::terraform).
    let tf_on = item == Item::EarthStaff && ready_hand && mouse.pressed(MouseButton::Left);
    if tf_on != st.vm_tf {
        animator.set_terraforming(tf_on);
        st.vm_tf = tf_on;
    }
    // Коса на ПКМ — тот же замах, но он вспахивает (`farm`).
    let tilling = item == Item::Scythe && mouse.pressed(MouseButton::Right) && !mouse.pressed(MouseButton::Left);
    let button = if tilling { MouseButton::Right } else { MouseButton::Left };
    if let Some(t) = vt
        && ready_hand
        && !anim_preview.active
        && (mouse.just_pressed(button) || (mouse.pressed(button) && !animator.is_active()))
        && animator.attack(t, if foe.is_some_and(|f| f.0.is_some()) { crate::viewmodel::viewmodel_anim::Target::Creature } else { bridge::target_of(&aim_hit) })
    {
        crate::farm::set_tilling(tilling);
        // Прежний клип уступает руку (мягко).
        if let (Some(anim), true) = (clip_anim, st.drv.run.is_some()) {
            st.drv.cancel(anim, 0.15);
        }
        st.queued = false;
    }
    let h_ok = ready_hand || (std::env::var_os("DREAMORE_SHOT").is_some() && st.away.x < 0.2);
    if let Some(t) = vt
        && keys.just_pressed(KeyCode::KeyH)
        && h_ok
        && animator.inspect(t)
        && let (Some(anim), true) = (clip_anim, st.drv.run.is_some())
    {
        st.drv.cancel(anim, 0.15);
    }
    // Пока модуль ведёт руку, прежняя система своих ударов и осмотров не начинает.
    let module_busy = animator.is_active();
    let vm_out = if let Some(t) = bridge::cleave_still() {
        crate::viewmodel::viewmodel_anim::AnimOutput {
            pose: Some(crate::viewmodel::viewmodel_anim::cleave_pose(t)),
            weight: 1.0,
            additive_pos: Vec3::ZERO,
            additive_rot: Quat::IDENTITY,
            events: Vec::new(),
        }
    } else if bridge::gripcal() {
        crate::viewmodel::viewmodel_anim::AnimOutput {
            pose: Some(crate::viewmodel::viewmodel_anim::GripPose {
                pos: Vec3::new(0.0, 0.0, -1.0),
                tool_rot: Quat::IDENTITY,
                hand_rot: Quat::IDENTITY,
            }),
            weight: 1.0,
            additive_pos: Vec3::ZERO,
            additive_rot: Quat::IDENTITY,
            events: Vec::new(),
        }
    } else {
        let inspecting = animator.current_clip().is_some_and(|c| format!("{c:?}").contains("inspect"));
        animator.update(time.delta_secs() * if inspecting { 1.0 } else { quick })
    };
    if let Some(impact) = animator.take_started() {
        began.write(SwingBegan { impact_in: impact / quick.max(0.1) });
    }
    if let Some(tool) = item.tool() {
        for ev in &vm_out.events {
            match ev {
                crate::viewmodel::viewmodel_anim::AnimEvent::Swing => {
                    let clip = animator.current_clip().map(|c| format!("{c:?}")).unwrap_or_default();
                    started.write(crate::viewmodel::ToolSwingStarted { tool, variation: 0, clip });
                    sounds.write(crate::viewmodel::ToolSound { tool, name: "whoosh".into() });
                }
                // Проверка попадания — в этот момент (mining::strike), а не по клику.
                crate::viewmodel::viewmodel_anim::AnimEvent::Impact => {
                    strikes.write(Strike { tool });
                    impacts.write(crate::viewmodel::ToolImpact {
                        tool,
                        target_kind: aim_hit.kind,
                        hit_point: aim_hit.point,
                        normal: aim_hit.normal,
                        shape: clip_anim.map_or_else(Default::default, |a| a.hit),
                    });
                }
                crate::viewmodel::viewmodel_anim::AnimEvent::End => {}
            }
        }
    }
    let vm = VmApply { out: &vm_out, calib: calib.0.get(&item).copied(), tool: vt };
    // Клик по клипу: начать, перебить (после доли `cancel`) или поставить в очередь (буфер).
    let mut clip_start = false;
    if clip_anim.is_some() && !anim_preview.active && !module_busy {
        let press = mouse.just_pressed(MouseButton::Left) && ready_hand;
        match st.drv.run.as_ref() {
            None => clip_start = mouse.pressed(MouseButton::Left) && ready_hand && (st.anim.is_none() || st.inspecting),
            Some(run) => {
                // Клик после попадания встаёт в очередь; зажатая кнопка бьёт подряд. Следующий удар
                // начинается с доли `cancel` (на возврате прошлого), не дожидаясь покоя.
                let f = run.frac();
                let clip = item.tool().and_then(|t| lib.clip(t, &run.clip));
                let cancel = clip.map_or(1.0, |c| c.cancel);
                let impact = clip.and_then(|c| c.impact()).unwrap_or(0.5);
                if press && f > impact.min(1.0 - lib.common.buffer) {
                    st.queued = true;
                }
                let held = mouse.pressed(MouseButton::Left) && ready_hand;
                let from = clip.and_then(|c| c.recover).unwrap_or(cancel);
                if f >= from && !run.stopped(&lib.common) && (st.queued || held) {
                    clip_start = true;
                }
                // Удар перебивает осмотр сразу (Driver подхватит руку из текущей позы).
                if inspecting_clip && press {
                    clip_start = true;
                }
            }
        }
    }
    if let (Some(anim), Some(info)) = (clip_anim, inspect_info)
        && !anim_preview.active
        && !clip_start
    {
        // Бег, прыжок, открытое окно — осмотр плавно прерывается.
        let moving = keys.just_pressed(KeyCode::Space) || (keys.pressed(KeyCode::ShiftLeft) && keys.pressed(KeyCode::KeyW));
        // В снимке (DREAMORE_SHOT) мышь не захвачена и «рука не готова» — осмотр всё равно играет.
        let hand_ok = ready_hand || (std::env::var_os("DREAMORE_SHOT").is_some() && st.away.x < 0.2);
        if inspecting_clip && (moving || !hand_ok) {
            st.drv.cancel(anim, info.cancel_blend);
        } else if (keys.just_pressed(KeyCode::KeyH) || inspect_req.0.is_some()) && hand_ok && st.run.is_none() && !module_busy {
            let asked = inspect_req.0.take().flatten().filter(|n| info.variants.contains(n));
            if inspecting_clip && asked.is_none() {
                // Второе H — мягко опустить.
                st.drv.cancel(anim, 0.3);
            } else if st.drv.run.is_none() && !info.variants.is_empty() {
                st.seed = st.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let pool: Vec<&String> = info.variants.iter().filter(|v| Some(*v) != st.last_inspect.as_ref()).collect();
                let pool = if pool.is_empty() { info.variants.iter().collect() } else { pool };
                let name = asked.unwrap_or_else(|| pool[(st.seed >> 8) as usize % pool.len()].clone());
                st.drv.start_inspect(anim, &name, &lib.common);
                st.last_inspect = Some(name);
                st.anim = None;
                st.inspecting = false;
            }
        }
    }
    // Взмах на ЛКМ, зажатая кнопка повторяет. Ресурсы в руке не машут. Новый взмах можно начать
    // на возврате прошлого или посреди осмотра — пружины подхватят руку без рывка.
    let ready = if swing_tool(item) {
        // Новый удар можно начать на возврате прошлого (после импакта) или посреди осмотра.
        match &st.run {
            None => mouse.pressed(MouseButton::Left) && (st.anim.is_none() || st.inspecting),
            Some(r) => r.t > r.spec.phases[2] && mouse.just_pressed(MouseButton::Left),
        }
    } else {
        match st.anim {
            None => mouse.pressed(MouseButton::Left),
            Some(s) => (st.inspecting || s > 0.6) && mouse.just_pressed(MouseButton::Left),
        }
    };
    let ready = ready && !module_busy;
    // Перезарядка: не чаще `swings_per_sec` ударов в секунду, как ни кликай.
    let cooled = item
        .tool()
        .is_none_or(|t| st.time - st.last_swing >= 1.0 / (t.stats().swings_per_sec * quick));
    if let Some(tool) = item.tool()
        && ready
        && ready_hand
        && cooled
        && swing_tool(item)
        && clip_anim.is_none()
        // Лопата-терраформер не машет: землю меняет зажатая ЛКМ (mining::terraform).
        && tool != Tool::Shovel
    {
        let on_palm = aim.0 == Some(crate::nature::Kind::Palm);
        let spec = match tool {
            Tool::Scythe => cfg.scythe,
            Tool::Shovel => cfg.shovel,
            // По пальме — отдельный удар сверху-вперёд в ствол (Oxide).
            Tool::Axe if on_palm => cfg.axe_chop,
            Tool::Axe => cfg.axe,
            Tool::Sword => cfg.sword,
            _ => cfg.pickaxe,
        };
        let carry = st.tool_pose;
        st.run = Some(SwingRun { spec, t: 0.0, struck: false, carry });
        if st.inspecting {
            st.anim = None;
            st.inspecting = false;
        }
        st.last_swing = st.time;
    } else if let Some(tool) = item.tool()
        && ready
        && ready_hand
        && clip_anim.is_none()
        // Удочкой управляет рыбалка (заряд, заброс, катушка), посохом — терраформер.
        && tool != Tool::Rod
        && tool != Tool::Shovel
        && tool != Tool::Staff
    {
        let (k, secs) = swing(tool, st.variant);
        // Удар — в конце разгона (вторая ключевая поза), чуть раньше, чтобы совпало с отдачей.
        // Удар — в конце разгона (ключ с Ease::In), чуть раньше, чтобы совпало с отдачей.
        st.impact = k.iter().find(|key| matches!(key.2, Ease::In)).map(|key| key.0 - 0.03);
        st.variant += 1;
        st.keys = k;
        st.anim_secs = secs;
        st.anim = Some(0.0);
        st.inspecting = false;
    } else if keys.just_pressed(KeyCode::KeyH)
        && !module_busy
        && inspect_info.is_none()
        && ready_hand
        && (st.anim.is_none() || st.inspecting)
        && st.run.is_none()
        && st.drv.run.is_none()
    {
        st.impact = None;
        st.keys = inspect();
        st.anim_secs = INSPECT_SECS;
        st.anim = Some(0.0);
        st.inspecting = true;
    }
    // Поставил блок или ударил рукой: короткий толчок вперёд.
    if std::mem::take(&mut use_push.0) && item.tool().is_none() && (st.anim.is_none() || st.inspecting) {
        st.keys = throw_keys(0.4);
        st.anim_secs = 0.26;
        st.anim = Some(0.0);
        st.impact = None;
        st.inspecting = false;
    }
    // Бросок: Q отпустили — рука резко выбрасывается вперёд (сильнее после долгого заряда).
    let tap = crate::drops::TAP_SECS;
    let full = crate::drops::FULL_CHARGE;
    if st.charge > 0.0 && charge.0 == 0.0 && st.away.x < 0.5 {
        let strong = st.charge >= tap;
        let k = if strong {
            0.6 + 0.4 * ((st.charge - tap) / (full - tap)).clamp(0.0, 1.0)
        } else {
            0.35
        };
        st.keys = throw_keys(k);
        st.anim_secs = if strong { 0.5 } else { 0.4 };
        st.anim = Some(0.0);
        st.impact = None;
        st.inspecting = false;
    }
    st.charge = charge.0;
    // Заряд: рука заводится назад за плечо и чуть дрожит на полном.
    let power = ((charge.0 - tap) / (full - tap)).clamp(0.0, 1.0);
    let wind = if charge.0 > tap {
        let shake = if power >= 1.0 {
            (st.time * 40.0).sin() * 0.015
        } else {
            0.0
        };
        Pose::new([1.15 + shake, 0.12, -0.12], 0.15, [0.04, 0.07, 0.13])
            .scale(power * power * (3.0 - 2.0 * power))
    } else {
        Pose::REST
    };
    // Удочка: поза от фазы рыбалки (заряд за плечо, ожидание, вываживание, показ улова) и толчки
    // пружинам на забросе и срыве.
    let rod = if item == Item::FishingRod { rod_pose(&fishing, st.time) } else { Pose::REST };
    if item == Item::FishingRod {
        if fishing.casts != st.rod_casts {
            st.rod_casts = fishing.casts;
            // Хлёсткий заброс вперёд.
            st.pose[0].v -= 9.0;
            st.pose[5].v -= 0.6;
        }
        if fishing.snaps != st.rod_snaps {
            st.rod_snaps = fishing.snaps;
            // Леска лопнула / рыба ушла: удилище отскакивает вверх.
            st.pose[0].v += 6.0;
        }
    } else {
        st.rod_casts = fishing.casts;
        st.rod_snaps = fishing.snaps;
    }
    let mut target = Pose::REST;
    if let Some(s) = st.anim {
        let s = s + dt / st.anim_secs;
        target = sample(&st.keys, s.min(1.0));
        st.anim = (s < 1.0).then_some(s);
        if let Some(i) = st.impact
            && s >= i
            && let Some(tool) = item.tool()
        {
            st.impact = None;
            strikes.write(Strike { tool });
            // Отдача в руку: короткий толчок назад-вверх, пружины его гасят.
            st.pose[0].v += 1.6;
            st.pose[6].v += 0.5;
        }
    }
    let swinging = st.anim.is_some() && !st.inspecting;
    let busy = st.anim.is_some() || st.run.is_some() || st.drv.run.is_some();

    // Движение тела.
    let speed = p.velocity.xz().length();
    let grounded = p.on_ground && !p.swimming;
    let walking = if grounded {
        (speed / 5.0).min(1.4)
    } else {
        0.0
    };
    st.bob_amount = follow(st.bob_amount, walking, 6.0, dt);
    st.bob_phase += dt * (3.4 + speed * 1.15);
    let sprinting = if grounded && speed > 6.5 && !busy {
        1.0
    } else {
        0.0
    };
    st.sprint = follow(st.sprint, sprinting, 6.0, dt);
    st.swim = follow(st.swim, if p.swimming { 1.0 } else { 0.0 }, 3.0, dt);
    // Приземление: рука по инерции проседает (толчок в пружину) и пружинит обратно.
    if p.on_ground && !st.was_ground && st.last_vy < -3.0 {
        st.land.v -= (-st.last_vy).min(14.0) * 0.06;
    }
    st.was_ground = p.on_ground;
    st.last_vy = p.velocity.y;
    st.land.step(0.0, 3.0, 0.45, dt);

    let phase = st.bob_phase;
    let layers = lib.common.layers;
    let bob = st.bob_amount * (1.0 + st.sprint * 0.5) * layers.bob;
    let breathe = (st.time * 1.6).sin() * layers.breathe;
    // Взгляд: рука догоняет прицел с задержкой и наклоняется в сторону поворота.
    let rate = if dt > 0.0 && st.time > 0.2 {
        Vec2::new(p.yaw - st.last_look.x, p.pitch - st.last_look.y) / dt
    } else {
        Vec2::ZERO
    };
    st.last_look = Vec2::new(p.yaw, p.pitch);
    let look = (rate * 0.03 * layers.sway).clamp(Vec2::splat(-0.22), Vec2::splat(0.22));
    let sway = st.sway;
    st.sway = sway + (look - sway) * (1.0 - (-14.0 * dt).exp());
    // Прыжок: тело уходит вверх — рука по инерции проседает; падение — приподнимается.
    let fall = if !p.on_ground && !p.swimming {
        (-p.velocity.y * 0.007).clamp(-0.07, 0.07)
    } else {
        0.0
    };

    let body = Pose::new(
        [
            -(phase.cos().abs() - 0.5) * 0.06 * bob + breathe * 0.012 - st.sway.y * 0.8 + fall,
            phase.sin() * 0.04 * bob - st.sway.x * 0.9,
            phase.sin() * 0.03 * bob + st.sway.x * 1.0,
        ],
        st.sway.x * 0.3,
        [
            phase.sin() * 0.012 * bob,
            -(phase.cos().abs()) * 0.012 * bob,
            0.0,
        ],
    );
    // Бег: рука опускается и уходит к центру; плавание: ниже и плавно гребёт.
    let sprint = Pose::new([-0.45, 0.25, 0.15], 0.3, [0.02, -0.04, 0.03]).scale(st.sprint);
    let stroke = (st.time * 2.4).sin();
    let swim = Pose::new(
        [-0.40 + stroke * 0.07, stroke * 0.05, 0.0],
        0.0,
        [0.0, -0.05, 0.02],
    )
    .scale(st.swim);
    let land = Pose::new(
        [st.land.x * 1.6 * layers.land, 0.0, 0.0],
        0.0,
        [0.0, st.land.x * 0.4 * layers.land, 0.0],
    );
    let away = Pose::new([-1.1, 0.2, 0.3], 0.3, [0.0, -0.18, 0.05]).scale(st.away.x);
    // Пока идёт удар, покачивания слабее: не прячут клип (накладываются на плечо после клипа).
    let body = if st.drv.run.is_some() { body.scale(layers.during_swing) } else { body };
    let target = target
        .add(body)
        .add(sprint)
        .add(swim)
        .add(land)
        .add(away)
        .add(wind)
        .add(rod);

    // Пружины мягкие и почти без перелёта: движение плавное, но удар всё равно хлёсткий.
    let (freq, damp) = if swinging {
        (13.0, 0.8)
    } else {
        (4.0, 0.68)
    };
    for (i, s) in st.pose.iter_mut().enumerate() {
        s.step(target.0[i], freq, damp, dt);
    }
    if let Some(f) = preview.0 {
        let keys = match (preview.1, item.tool()) {
            (3, _) => Some(inspect()),
            // У процедурных ударов плечо стоит на месте: позу задаёт запястье (ниже).
            (_, Some(_)) if swing_tool(item) => Some(vec![]),
            (v, Some(tool)) => Some(swing(tool, v as usize).0),
            _ => None,
        };
        if let Some(keys) = keys {
            let pose = sample(&keys, f).add(away);
            for (i, s) in st.pose.iter_mut().enumerate() {
                *s = Spring {
                    x: pose.0[i],
                    v: 0.0,
                };
            }
        }
    }
    let pose = Pose(st.pose.map(|s| s.x));
    // Анимации как до переделки (пользователь вернул): поворот от плеча, полный замах.
    // Рука при этом скрыта настройкой, виден только инструмент.
    root_tf.translation = SHOULDER + pose.push();
    root_tf.rotation = pose.rotation();
    // Поворот инструмента в осях камеры вокруг кулака: переводим в оси руки.
    let arm = root_tf.rotation;
    let Some(tool) = item.tool().filter(|_| swing_tool(item)) else {
        *pivot_tf = Transform::IDENTITY;
        *tpivot_tf = Transform::IDENTITY;
        kick.follow = Vec2::ZERO;
        held_tf.rotation = arm.inverse() * pose.tool_rotation() * arm * assets.tools[&item].1.rotation * pose.grip();
        // Сдвиг и размер — заново каждый кадр (модуль ниже переписывает весь Transform).
        held_tf.translation = assets.tools[&item].1.translation;
        held_tf.scale = assets.tools[&item].1.scale;
        vm.apply(&root_tf, &pivot_tf, &tpivot_tf, &mut held_tf, &mut arm_tf);
        // Еда (viewmodel/eating.rs): та же цепочка — в оси камеры, смешать, обратно.
        if eat.active() {
            let mut view = *root_tf * *held_tf;
            let mut arm = *root_tf * *arm_tf;
            let rest_arm = Transform::from_translation(SHOULDER).with_rotation(Pose::REST.rotation());
            eat.apply(time.delta_secs().min(0.05), &mut view, &mut arm, rest_arm, rest_arm.transform_point(models::fist()));
            let back = root_tf.compute_affine().inverse();
            *held_tf = Transform::from_matrix(Mat4::from(back * view.compute_affine()));
            *arm_tf = Transform::from_matrix(Mat4::from(back * arm.compute_affine()));
        } else {
            eat.out = Default::default();
        }
        lower_view(&mut root_tf, raise);
        return;
    };
    eat.out = Default::default();

    // Клипы (assets/animations): плечо и хват, см. viewmodel/clip.rs; «живость» — viewmodel/feel.rs.
    if let Some(anim) = clip_anim {
        let on_tree = aim.0 == Some(crate::nature::Kind::Palm);
        if clip_start {
            start_clip(st, anim, on_tree, aim_hit.normal, &lib.common);
        }
        // Твёрдость цели под прицелом: от неё хитстоп, отдача, «вязнет»; воздух — 0.
        let hard = if aim_hit.point.is_some() { crate::viewmodel::feel::hardness(aim_hit.kind).max(0.2) } else { 0.0 };
        let head = tool_head(item, Some(anim));
        let variation = st.drv.run.as_ref().map_or(0, |r| r.variation);
        let clip_name = st.drv.run.as_ref().map(|r| r.clip.clone()).unwrap_or_default();
        let frame = st.drv.step(if inspecting_clip { dt } else { dt * quick }, anim, &lib.common, hard, head);
        for ev in frame.events {
            match ev {
                crate::viewmodel::ClipEvent::SwingStart => {
                    started.write(crate::viewmodel::ToolSwingStarted { tool, variation, clip: clip_name.clone() });
                }
                crate::viewmodel::ClipEvent::ImpactFrame => {
                    strikes.write(Strike { tool });
                    impacts.write(crate::viewmodel::ToolImpact {
                        tool,
                        target_kind: aim_hit.kind,
                        hit_point: aim_hit.point,
                        normal: aim_hit.normal,
                        shape: anim.hit,
                    });
                }
                crate::viewmodel::ClipEvent::SwingEnd => {}
                crate::viewmodel::ClipEvent::Sound(name) => {
                    sounds.write(crate::viewmodel::ToolSound { tool, name });
                }
            }
        }
        let mut rig = frame.rig;
        let mut body_shift = frame.body;
        kick.follow = frame.camera;
        // Осмотр: глаза следят за клинком (наклон камеры), блик по клинку, шлейф на быстрых оборотах.
        *fx = inspect_fx::InspectFx { head, ..Default::default() };
        if let Some(run) = st.drv.run.as_ref().filter(|r| r.clip.starts_with("inspect"))
            && let (Some(c), Some(info)) = (anim.clips.get(&run.clip), anim.inspect.as_ref())
        {
            let f = run.frac();
            if let Some((a, b)) = c.look {
                let u = ((f - a) / (b - a).max(1e-3)).clamp(0.0, 1.0);
                let ramp = |x: f32| x * x * (3.0 - 2.0 * x);
                let w = ramp((u / 0.25).min(1.0)) * ramp(((1.0 - u) / 0.25).min(1.0));
                kick.follow.y += info.camera_pitch.to_radians() * w;
            }
            if let Some((a, b)) = c.glint {
                let u = (f - a) / (b - a).max(1e-3);
                if (0.0..=1.0).contains(&u) {
                    let steps = inspect_fx::GLINT_STEPS;
                    let s = (u * steps).floor() / steps;
                    fx.glint = Some(info.glint_from + (1.02 - info.glint_from) * s);
                    // Искра у кончика: вспыхивает, когда блик дошёл до конца.
                    fx.sparkle = ((u - 0.75) / 0.25).clamp(0.0, 1.0);
                } else if u > 1.0 && u < 1.35 {
                    fx.sparkle = 1.0 - (u - 1.0) / 0.35;
                }
            }
            fx.fast = info.afterimage && frame.tool_speed > info.afterimage_speed;
        }
        // Удар кончился: следующий, если кликнули под конец или держат кнопку.
        if st.drv.run.is_none() && (st.queued || (mouse.pressed(MouseButton::Left) && ready_hand)) && !anim_preview.active && !module_busy {
            start_clip(st, anim, on_tree, aim_hit.normal, &lib.common);
        }
        // Превью (/anim, плёнка кадров): готовая поза или поза клипа в доле, без событий.
        if anim_preview.active {
            if let Some(r) = anim_preview.rig {
                rig = r;
            } else if let Some(c) = anim_preview.clip.as_ref().and_then(|n| anim.clips.get(n)) {
                rig = c.sample(anim_preview.t.min(1.0), &anim.rest, anim.amplitude);
            }
            body_shift = Vec3::ZERO;
            kick.follow = Vec2::ZERO;
            st.drv.run = None;
        }

        // Плечо — дочернее ViewRoot (там покачивания): из осей камеры в оси ViewRoot в покое.
        let rest = Pose::REST.rotation().inverse();
        pivot_tf.translation = rest * (rig.arm_pos + body_shift - SHOULDER);
        pivot_tf.rotation = rest * rig.arm_rot;
        tpivot_tf.translation = rig.tool_pos;
        tpivot_tf.rotation = rig.tool_rot;
        let mut base = swing_base(item, Some(anim));
        base.scale *= rig.scale;
        *held_tf = base;
        vm.apply(&root_tf, &pivot_tf, &tpivot_tf, &mut held_tf, &mut arm_tf);
    lower_view(&mut root_tf, raise);
        return;
    }
    *tpivot_tf = Transform::IDENTITY;
    kick.follow = Vec2::ZERO;

    // Процедурный удар (лопата, swing.rs): поза запястья в осях камеры.
    let mut tool_pose = swing::Sampled::of(idle_pose(&cfg, tool));
    let mut lag_amount = 0.03;
    let mut whip = Vec2::ZERO;
    if let Some(r) = st.run.as_mut() {
        r.t += dt * quick / r.spec.secs;
        if !r.struck && r.t >= r.spec.impact {
            r.struck = true;
            strikes.write(Strike { tool });
        }
        let k = (1.0 - r.t * r.spec.secs / cfg.blend_secs).clamp(0.0, 1.0);
        let k = k * k;
        let s = r.spec.sample(r.t);
        let idle0 = swing::Sampled::of(r.spec.idle);
        tool_pose = swing::Sampled {
            pos: s.pos + (r.carry.pos - idle0.pos) * k,
            rot: s.rot.slerp(r.carry.rot, k),
            whip: s.whip,
        };
        whip = r.spec.whip * s.whip;
        lag_amount = r.spec.wrist_lag;
        if r.t >= 1.0 {
            st.run = None;
        }
    }
    if let Some(f) = preview.0 {
        let spec = match (tool, preview.1) {
            (Tool::Axe, 4) => cfg.axe_chop,
            (Tool::Axe, _) => cfg.axe,
            (Tool::Sword, _) => cfg.sword,
            (Tool::Scythe, _) => cfg.scythe,
            (Tool::Shovel, _) => cfg.shovel,
            _ => cfg.pickaxe,
        };
        tool_pose = spec.sample(f);
        whip = spec.whip * tool_pose.whip;
        st.prev_rot = None;
        st.lag = Default::default();
    }
    st.tool_pose = tool_pose;
    // Запястье — дочернее плеча (ViewRoot): переводим из осей камеры в оси плеча в покое,
    // а покачивание, отставание за мышью и уход вниз плечо добавляет само.
    let rest = Pose::REST.rotation().inverse();
    let rot_cam = tool_pose.rot;
    pivot_tf.translation = rest * (cfg.base - SHOULDER + tool_pose.pos);
    pivot_tf.rotation = rest * rot_cam;

    // Хлыст: предмет доворачивается против вращения запястья и догоняет его пружиной.
    let omega = match st.prev_rot {
        Some(prev) if dt > 0.0 => (rot_cam * prev.inverse()).to_scaled_axis() / dt,
        _ => Vec3::ZERO,
    };
    st.prev_rot = Some(rot_cam);
    let target = (-omega * lag_amount).clamp_length_max(cfg.lag_max);
    for i in 0..3 {
        st.lag[i].step(target[i], cfg.lag_freq, cfg.lag_damp, dt);
    }
    let lag = Vec3::new(st.lag[0].x, st.lag[1].x, st.lag[2].x).clamp_length_max(cfg.lag_max);
    // Хлёсткий доворот кисти (в осях запястья).
    let wq = Quat::from_euler(EulerRot::YXZ, whip.x.to_radians(), whip.y.to_radians(), 0.0);
    let lq = Quat::from_scaled_axis(rot_cam.inverse() * lag) * wq;
    let base = assets.tools[&item].1;
    held_tf.translation = lq * base.translation;
    held_tf.rotation = lq * base.rotation;
    held_tf.scale = base.scale;
    vm.apply(&root_tf, &pivot_tf, &tpivot_tf, &mut held_tf, &mut arm_tf);
    lower_view(&mut root_tf, raise);
}

/// Рука и предмет целиком вниз с наклоном (`raise`: 1 — на месте, 0 — за кадром).
fn lower_view(root: &mut Transform, raise: f32) {
    if raise < 1.0 {
        root.translation.y -= 0.35 * (1.0 - raise);
        root.rotation = Quat::from_rotation_x(-0.5 * (1.0 - raise)) * root.rotation;
    }
}

/// Итог кадра с модулем viewmodel_anim: прежняя поза (покой, покачивания, старые клипы) смешивается
/// с позой модуля по весу, сверху добавка. Пишет только предмет и блок руки, в той же системе.
struct VmApply<'a> {
    out: &'a crate::viewmodel::viewmodel_anim::AnimOutput,
    calib: Option<crate::viewmodel::bridge::Calib>,
    tool: Option<crate::viewmodel::viewmodel_anim::Tool>,
}

impl VmApply<'_> {
    fn apply(&self, root: &Transform, pivot: &Transform, tpivot: &Transform, held: &mut Transform, arm: &mut Transform) {
        use crate::viewmodel::{bridge, viewmodel_anim as va};
        let out = self.out;
        let idle = out.pose.is_none() && out.additive_pos.length_squared() < 1e-12 && out.additive_rot.w.abs() > 1.0 - 1e-9;
        if idle {
            *arm = Transform::IDENTITY;
            return;
        }
        // Предмет: из цепочки ViewRoot -> плечо -> хват -> модель в оси камеры и обратно.
        let parent = *root * *pivot * *tpivot;
        let existing = parent * *held;
        let module = out.pose.as_ref().zip(self.calib.as_ref()).map(|(p, c)| bridge::module_tool(p, c));
        let fin = bridge::blend(existing, module, out);
        *held = Transform::from_matrix(Mat4::from(parent.compute_affine().inverse() * fin.compute_affine()));
        // Рука: кулак в точку хвата, поворот hand_rot (без вращения инструмента в осмотре) —
        // разница с позой покоя модуля, применённая к руке в покое вокруг кулака.
        let rest_arm = Transform::from_translation(SHOULDER).with_rotation(Pose::REST.rotation());
        let fist0 = rest_arm.transform_point(models::fist());
        let module_arm = out.pose.as_ref().zip(self.tool.and_then(va::rest_channels)).map(|(p, rc)| {
            let h0 = va::channels_to_pose(&rc).hand_rot;
            Transform::from_translation(p.pos)
                * Transform::from_rotation(p.hand_rot * h0.inverse())
                * Transform::from_translation(-fist0)
                * rest_arm
        });
        let fa = bridge::blend(*root, module_arm, out);
        *arm = Transform::from_matrix(Mat4::from(root.compute_affine().inverse() * fa.compute_affine()));
    }
}

/// Поза плеча с удочкой от фазы рыбалки (смещение от покоя).
fn rod_pose(f: &crate::fishing::Fishing, time: f32) -> Pose {
    use crate::fishing::Phase;
    match f.phase {
        Phase::Charging => {
            let k = f.charge * f.charge * (3.0 - 2.0 * f.charge);
            let shake = if f.charge >= 1.0 { (time * 40.0).sin() * 0.015 } else { 0.0 };
            Pose::new([0.55 + shake, 0.16, -0.10], 0.10, [0.02, 0.05, 0.08]).scale(k)
        }
        Phase::Waiting => Pose::new([0.12 + (time * 1.3).sin() * 0.02, 0.0, 0.0], 0.0, [0.0, 0.0, 0.0]),
        Phase::Bite => Pose::new([0.10 + (time * 47.0).sin() * 0.03, 0.0, (time * 31.0).sin() * 0.02], 0.0, [0.0, -0.01, 0.0]),
        Phase::Game | Phase::Reeling => {
            let g = f.game;
            let shake = (time * 37.0).sin() * 0.01 * (1.0 + g.tension * 2.0);
            // Пока катушка подматывает, удилище плавно уходит вверх-назад: рыбу тянет на себя.
            let lift = if f.phase == Phase::Reeling { g.progress * (2.0 - g.progress) * 0.3 } else { 0.0 };
            Pose::new(
                [0.38 + lift + shake - g.pull * 0.12, -g.pull_dir * g.pull * 0.12, g.pull_dir * g.pull * 0.08],
                0.0,
                [-0.03, 0.03 + lift * 0.1, 0.02 + lift * 0.08],
            )
        }
        Phase::Caught => Pose::new([0.8, 0.05, 0.0], 0.1, [-0.02, 0.06, 0.02]),
        _ => Pose::REST,
    }
}

/// Модели с улучшенными частями: строятся, когда понадобились.
#[derive(Resource, Default)]
struct HeldVariants {
    tools: HashMap<(Item, [u8; 3]), Handle<Mesh>>,
    rods: HashMap<[u8; 3], Vec<Handle<Mesh>>>,
}

/// Инструмент в руке — с лезвием и рукоятью своего материала (после `animate`, который ставит обычный).
fn tint_held(
    inv: Res<Inventory>,
    assets: Res<HandAssets>,
    mut cache: ResMut<HeldVariants>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut held: Query<&mut Mesh3d, (With<HeldModel>, Without<RodSeg>)>,
    mut segs: Query<(&RodSeg, &mut Mesh3d), Without<HeldModel>>,
) {
    let Some(st) = inv.held_stack().filter(|s| s.item.noun().is_some() || s.item == Item::HamsterBucket) else {
        return;
    };
    let (item, parts) = (st.item, st.mods.parts);
    let rod = item == Item::FishingRod;
    let base = assets.tools[&item].0.clone();
    if parts != crate::inventory::Mods::legacy(item).parts && !cache.tools.contains_key(&(item, parts)) {
        let mesh = if rod {
            let (mesh, _, s) = models::rod_parts(parts);
            let s = s.into_iter().map(|m| meshes.add(m)).collect();
            cache.rods.insert(parts, s);
            mesh
        } else {
            models::item_with(item, parts)
        };
        cache.tools.insert((item, parts), meshes.add(mesh));
    }
    let want = cache.tools.get(&(item, parts)).unwrap_or(&base);
    if let Ok(mut m) = held.single_mut() {
        // Пока рука ещё держит прошлый предмет, его модель не трогаем.
        let mine = m.0 == base || cache.tools.iter().any(|((i, _), h)| *i == item && *h == m.0);
        if mine && m.0 != *want {
            m.0 = want.clone();
        }
    }
    if rod {
        let list = cache.rods.get(&parts).unwrap_or(&assets.rod_segs);
        for (s, mut m) in &mut segs {
            if m.0 != list[s.0] {
                m.0 = list[s.0].clone();
            }
        }
    }
}

/// Звенья удилища: гнутся к поплавку с натяжением (сильнее к кончику), ручка катушки крутится.
#[allow(clippy::type_complexity)]
fn rod_rig(
    inv: Res<Inventory>,
    fishing: Res<crate::fishing::Fishing>,
    cfg: Res<crate::fishing::FishingConfig>,
    held: Query<&GlobalTransform, With<HeldModel>>,
    mut segs: Query<(&RodSeg, &mut Transform, &mut Visibility), Without<RodCrank>>,
    mut crank: Query<(&mut Transform, &mut Visibility), (With<RodCrank>, Without<RodSeg>)>,
) {
    let on = inv.held() == Some(Item::FishingRod);
    let vis = if on { Visibility::Inherited } else { Visibility::Hidden };
    for (s, _, mut v) in &mut segs {
        if s.0 == 0 {
            v.set_if_neq(vis);
        }
    }
    if let Ok((mut tf, mut v)) = crank.single_mut() {
        v.set_if_neq(vis);
        tf.rotation = Quat::from_rotation_x(-fishing.game.spin);
    }
    if !on {
        return;
    }
    // Ось изгиба в осях модели: удилище (+Y) клонится к поплавку.
    let tension = fishing.tension() + fishing.game.pull * 0.25;
    let axis = held
        .single()
        .ok()
        .map(|g| {
            let dir = g.affine().inverse().transform_vector3(fishing.bobber() - g.translation()).normalize_or(Vec3::NEG_Z);
            Vec3::Y.cross(dir).normalize_or(Vec3::X)
        })
        .unwrap_or(Vec3::X);
    // Доли изгиба по звеньям: у кончика больше.
    const SHARE: [f32; 5] = [0.06, 0.12, 0.2, 0.28, 0.34];
    let total = cfg.max_bend.to_radians() * tension.clamp(0.0, 1.2);
    for (s, mut tf, _) in &mut segs {
        let a = SHARE.get(s.0).copied().unwrap_or(0.0) * total;
        tf.rotation = Quat::from_axis_angle(axis, a);
    }
}

/// Начать клип: вариант по политике предмета (по дереву — свой список). Разброс, усталость и
/// плавный переход из текущей позы — в `feel::Driver`.
fn start_clip(st: &mut HandState, anim: &crate::viewmodel::ToolAnim, on_tree: bool, normal: Option<Vec3>, common: &crate::viewmodel::Common) {
    st.seed = st.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    let roll = (st.seed >> 8) as f32 / (1u32 << 24) as f32;
    // Долго не били (`reset_after`) — чередование с начала: снова слева направо.
    if anim.reset_after > 0.0 && st.drv.run.is_none() && st.drv.since_end > anim.reset_after {
        st.drv.count = 0;
    }
    let Some(name) = anim.choose(on_tree, st.drv.count, normal, roll) else {
        return;
    };
    st.drv.start(anim, &name, common);
    st.queued = false;
    st.anim = None;
    st.inspecting = false;
    st.last_swing = st.time;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Где на экране голова инструмента (центр верхних 15% модели) в позе `pose`:
    /// координаты NDC, (0, 0) — прицел, x вправо, y вверх.
    fn head_on_screen(item: Item, pose: swing::Sampled) -> Vec2 {
        use bevy::mesh::VertexAttributeValues;
        let mesh = models::item(item);
        let Some(VertexAttributeValues::Float32x3(pts)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION) else {
            panic!("нет вершин");
        };
        let scale = hold(item).1;
        let turn = if item == Item::Sword { Quat::from_rotation_y(std::f32::consts::FRAC_PI_2) } else { Quat::IDENTITY };
        let lift = Vec3::Y * pivot_lift(item) * models::VS * scale;
        let local: Vec<Vec3> = pts.iter().map(|p| lift + turn * (Vec3::from_array(*p) * scale)).collect();
        let (lo, hi) = local.iter().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.y), b.max(p.y)));
        let top: Vec<Vec3> = local.iter().copied().filter(|p| p.y > hi - (hi - lo) * 0.15).collect();
        let head = top.iter().copied().sum::<Vec3>() / top.len() as f32;
        let cfg = swing::ToolAnimationConfig::default();
        let cam = cfg.base + pose.pos + pose.rot * head;
        let t = (crate::player::FOV_DEGREES * 0.5).to_radians().tan();
        Vec2::new(cam.x / -cam.z / (t * 16.0 / 9.0), cam.y / -cam.z / t)
    }

    #[test]
    fn punchy_swings_stay_in_frame() {
        let cfg = swing::ToolAnimationConfig::default();
        for (item, spec) in [
            (Item::Sword, cfg.sword),
            (Item::Axe, cfg.axe),
            (Item::Pickaxe, cfg.pickaxe),
            (Item::Scythe, cfg.scythe),
            (Item::Shovel, cfg.shovel),
        ] {
            let at = |t: f32| head_on_screen(item, spec.sample(t));
            let path: Vec<String> = (0..=10)
                .map(|i| {
                    let p = at(i as f32 * 0.1);
                    format!("{:.1}:({:.2},{:.2})", i as f32 * 0.1, p.x, p.y)
                })
                .collect();
            println!("{item:?}: {}", path.join(" "));
            for i in 0..=50 {
                let p = at(i as f32 / 50.0);
                assert!(p.x.abs() < 1.1 && p.y.abs() < 1.1, "{item:?} за кадром {i}: {p:?}");
            }
        }
    }

    /// Путь клипа по экрану: (t, хват, голова) в координатах экрана (прицел — 0, края — ±1).
    fn clip_path(item: Item, anim: &crate::viewmodel::ToolAnim, clip: &str, n: usize) -> Vec<(f32, Vec2, Vec2)> {
        let lib = crate::viewmodel::AnimLibrary::embedded();
        let head = tool_head(item, Some(anim));
        (0..=n)
            .map(|i| {
                let t = i as f32 / n as f32;
                let p = anim.pose(clip, t);
                (t, to_screen(p.to_camera(Vec3::ZERO), lib.common.fov), to_screen(p.to_camera(head), lib.common.fov))
            })
            .collect()
    }

    /// Все клипы: печать пути головы и хвата (для подбора поз), голова не улетает далеко за кадр.
    #[test]
    fn clip_paths_print() {
        let lib = crate::viewmodel::AnimLibrary::embedded();
        for (item, tool) in [(Item::Axe, Tool::Axe), (Item::Sword, Tool::Sword), (Item::Scythe, Tool::Scythe), (Item::Pickaxe, Tool::Pickaxe)] {
            let anim = lib.get(tool).expect("клипы");
            println!("{item:?} голова в осях хвата: {:?}", tool_head(item, Some(anim)));
            for name in anim.clip_names() {
                let path = clip_path(item, anim, &name, 20);
                let s: Vec<String> = path.iter().step_by(2).map(|(t, g, h)| format!("{t:.1}: g({:.2},{:.2}) h({:.2},{:.2})", g.x, g.y, h.x, h.y)).collect();
                println!("  {name}:\n    {}", s.join("\n    "));
            }
        }
    }

    // Геометрия взмахов и плавность — src/viewmodel/tests.rs.

    #[test]
    fn spring_settles_on_target() {
        let mut s = Spring::default();
        for _ in 0..300 {
            s.step(1.0, 4.0, 0.5, 1.0 / 60.0);
        }
        assert!((s.x - 1.0).abs() < 1e-3);
        // Огромный шаг кадра не разгоняет пружину до бесконечности.
        let mut s = Spring::default();
        s.step(1.0, 7.5, 0.55, 0.05);
        assert!(s.x.is_finite() && s.x.abs() < 2.0);
    }

    #[test]
    fn animations_start_and_end_at_rest() {
        let mut all: Vec<Vec<Key>> = [
            Tool::Pickaxe,
            Tool::Axe,
            Tool::Sword,
            Tool::Scythe,
            Tool::Rod,
            Tool::Basket,
        ]
        .into_iter()
        .flat_map(|t| {
            (0..2).map(move |v| {
                let (keys, secs) = swing(t, v);
                assert!(secs > 0.2);
                keys
            })
        })
        .collect();
        all.push(inspect());
        for keys in all {
            assert!(sample(&keys, 0.0) == Pose::REST);
            assert!(sample(&keys, 1.0).0.iter().all(|v| v.abs() < 1e-4));
            // Кривая проходит через ключевые позы.
            for &(t, pose, _) in &keys {
                let got = sample(&keys, t);
                assert!(
                    got.0.iter().zip(pose.0).all(|(a, b)| (a - b).abs() < 1e-4),
                    "{got:?} != {pose:?}"
                );
            }
        }
    }
}

/// Вне мира (главное меню после выхода из игры, его фон — тот же мир) рука с предметом не
/// видна: `animate` там не работает и оставил бы её как была (кирка на весь экран меню).
fn hide_outside_world(mut root: Query<&mut Visibility, With<ViewRoot>>) {
    for mut v in &mut root {
        v.set_if_neq(Visibility::Hidden);
    }
}
