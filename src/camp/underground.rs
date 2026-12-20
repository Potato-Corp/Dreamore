//! Шахта в игре: камень объёмом (`mine::Volume`, стены — куски меша `mine::chunk_mesh`),
//! крепи и факелы по всем ходам, рудоносные камни в стенах, самородки с физикой, копание
//! киркой в любую сторону, обвалы без крепи, темнота и туман под землёй.

use super::mine::{self, HEIGHT, MINE_TOP};
use super::models;
use super::ore::Mineral;
use super::CampPiece;
use crate::drops::{Aiming, Interact, ray_hit};
use crate::inventory::{Gain, Item, Notice};
use crate::item_physics::ItemBody;
use crate::mining::ChunkBroken;
use crate::nature::models::Rng;
use crate::nature::{Body, Kind, Obstacles, Solid};
use crate::player::{Player, PlayerCamera, ViewKick};
use bevy::light::NotShadowCaster;
use bevy::pbr::{DistanceFog, FogFalloff};
use bevy::prelude::*;
use crate::pixel::PixelSettings;
use crate::pixel_material::{Axis, MaterialDef, PixelMat, PixelMaterials};
use std::collections::{HashMap, HashSet};

/// Корень всех объектов шахты: прячется, пока игрок наверху.
#[derive(Component)]
pub struct MineRoot;

/// Корень одного этажа (дочерний `MineRoot`): дальние этажи не рисуются.
#[derive(Component)]
pub(super) struct FloorRoot {
    floor: usize,
    /// Виден, если камера не дальше стольких метров от границы этажа.
    margin: f32,
}

/// Рудный камень на суше (не в шахте).
#[derive(Component)]
struct SurfaceOre;

/// Только что поставленный выступ: где он (суша, туннели).
type NewOre = (Entity, &'static OreRock, Has<SurfaceOre>, Has<SeaOre>, Option<&'static OreSpots>);
/// Выбитый выступ: камень, место, столкновение, где он.
type BrokenOre = (&'static OreRock, &'static Transform, Option<&'static Solid>, Has<SurfaceOre>, Has<SeaOre>);

/// Выступ из песчаника в подводных туннелях (`seacave::ores`).
#[derive(Component)]
struct SeaOre;

/// Выступы в камне туннелей и заброшенных шахт, ещё держатся.
type LooseOres<'w, 's> = Query<'w, 's, (Entity, &'static Transform), (With<SeaOre>, With<Solid>)>;

/// Кусок стен шахты (меш из объёма).
#[derive(Component)]
struct MineChunk;

/// Рудоносный камень: номер в плане и минерал.
#[derive(Component)]
pub struct OreRock {
    pub idx: u32,
    pub mineral: Mineral,
}

/// Самородок на полу: катится, светится, берётся на E.
#[derive(Component)]
pub struct Nugget {
    pub mineral: Mineral,
    /// Размер 0..1: от него масштаб модели и цена (`Mineral::price`).
    pub size: f32,
}

/// Искра-звёздочка «+» у кристалла (дочерняя узла или самородка): вспыхивает, мерцает,
/// чуть всплывает и гаснет, по кругу со своим сдвигом.
#[derive(Component)]
struct Twinkle {
    base: Vec3,
    phase: f32,
    period: f32,
    size: f32,
}

/// Свет факела шахты (`atmosphere` гасит такие факелы порывом ветра).
#[derive(Component)]
pub struct TorchLight {
    phase: f32,
}

/// Факел шахты на стене: `into` — в стену. Стену выкопали — факел падает предметом (`wall_torches`).
#[derive(Component)]
pub(super) struct WallTorch {
    into: Vec3,
    /// Опору уже видели в этой игре. Нет — стену выкопали раньше (копание из сохранения): факел
    /// просто не появляется, без предмета, иначе каждая загрузка давала бы новый факел.
    held: bool,
}

/// Лампа шахты (факел, свечение руды): яркость по умолчанию; дальние гасит `light_budget`.
#[derive(Component)]
pub struct MineLight {
    pub base: f32,
}

/// Удар киркой по камню шахты: куда пришёлся и откуда смотрел игрок (шлёт `mining::strike`).
#[derive(Message, Clone, Copy, Debug)]
pub struct MineDig {
    pub at: Vec3,
    pub dir: Vec3,
    /// Молот: ход 3×3 вперёд на уровне ног, а не шар.
    pub big: bool,
    /// Удача лезвия: лишний камень.
    pub lucky: bool,
}

/// Молот пробил кусок хода: пол в начале выемки и направление (для автокрепи).
#[derive(Message, Clone, Copy, Debug)]
pub struct HammerDug {
    pub floor: Vec3,
    pub dir: Vec3,
}

/// Ход молота: столб такого радиуса с ровным полом на уровне пола под игроком (`mine::dig` с r < 0).
/// Раньше были 9 шаров: на полу оставались бугры, игрок вставал на них, и ход полз вверх.
const HAMMER_R: f32 = 1.7;
/// Молот сам ставит крепь из инвентаря, если ближайшая дальше (как в готовых ходах — 3 м).
const AUTO_SUPPORT_STEP: f32 = 3.0;

/// Докопались до точки жилы: на стене появляется выступ.
#[derive(Message, Clone, Copy, Debug)]
struct VeinOpened {
    idx: u32,
    wall: Vec3,
    rot: Quat,
}

/// Какие точки жил открыла выемка (шар кирки или ход молота, `r < 0`). Зависит только от камня
/// и порядка выемок: при загрузке те же `ops` открывают те же точки.
fn open_veins(veins: &[mine::VeinSpot], open: &mut HashMap<u32, Vec3>, at: Vec3, r: f32) -> Vec<VeinOpened> {
    let (center, reach) = if r < 0.0 { (at + Vec3::Y * 1.6, VEIN_HAMMER) } else { (at, VEIN_PICK) };
    let mut out = Vec::new();
    for (i, v) in veins.iter().enumerate() {
        let idx = i as u32;
        if v.at.distance(center) > reach || open.contains_key(&idx) {
            continue;
        }
        let plan = mine::OrePlan { at: v.at, anchor: center, yaw: idx as f32 * 1.7, scale: v.scale, mineral: v.mineral };
        // Нет ровной стены за точкой или место занято — попробуем на следующей выемке.
        let Some((wall, rot)) = mine::ore_wall(&plan, v.scale * ORE_SCALE) else {
            continue;
        };
        if open.values().any(|p| p.distance(wall) < VEIN_GAP) {
            continue;
        }
        open.insert(idx, wall);
        out.push(VeinOpened { idx, wall, rot });
    }
    out
}

/// Выступу не на чем держаться (камень за ним выкопан) и есть куда падать.
fn ore_loose(tf: &Transform) -> bool {
    let out = tf.rotation * Vec3::Y;
    // Выступ, ещё вросший в камень, остаётся на стене; выкопали камень за ним — падает
    // на пол и встаёт ровно (раньше падал боком и висел).
    if mine::solid(tf.translation - out * 0.12) {
        return false;
    }
    let g = mine::ground(tf.translation + Vec3::Y * 0.6) - 0.05;
    tf.translation.y - g > 0.1 || out.y < 0.7
}

/// Радиус шара, который вынимает один удар кирки, м.
const DIG_R: f32 = 1.0;
/// Радиус обвала: столько камня засыпает выкопанное без крепи.
const COLLAPSE_R: f32 = 2.4;
/// Обвал начинается через столько секунд после того, как выкопали без крепи.
const COLLAPSE_SECS: f32 = 5.0;
/// Радиус зала у лифта, где потолок не обваливается.
const LIFT_HALL: f32 = 7.0;
/// Номера выступов жил (`OreRock::idx`, сохранение) идут отсюда.
const VEIN_BASE: u32 = 100_000;
/// Номера редких выступов шахты: `EXTRA_BASE` + место в `Mineral::extra_plan`.
const EXTRA_BASE: u32 = 150_000;
/// Номера рудных камней на суше: `SURFACE_BASE` + номер клетки.
const SURFACE_BASE: u32 = 200_000;
/// Клетка расстановки рудных камней на суше, м, и шанс камня в ней.
const SURFACE_STEP: f32 = 44.0;
const SURFACE_CHANCE: f32 = 0.45;
/// Точка жилы открывается, если до неё от середины выемки не больше: кирка и молот, м.
const VEIN_PICK: f32 = DIG_R + 0.9;
const VEIN_HAMMER: f32 = HAMMER_R + 0.9;
/// Выступы жил не ближе друг к другу, м.
const VEIN_GAP: f32 = 0.6;
/// Свет под сводом пещеры по этажам.
const CAVE_LIGHT: [f32; mine::FLOORS] = [400_000.0, 330_000.0, 270_000.0, 220_000.0, 175_000.0, 140_000.0, 110_000.0];
/// Насколько вглубь от стен готовых ходов и пещер можно копать без крепи, м.
const NATURAL_HOLD: f32 = 2.2;
/// Яркость камня по этажам. Потом цвет будет зависеть от биома.
/// Плавно темнее сверху вниз.
const ROCK_SHADE: [f32; mine::FLOORS] = [0.82, 0.75, 0.68, 0.6, 0.52, 0.44, 0.36];
/// Свет факела: на первом этаже их вдвое больше, зато каждый короче (бюджет света тот же).
const TORCH: [f32; mine::FLOORS] = [60_000.0, 54_000.0, 48_000.0, 41_000.0, 34_000.0, 27_000.0, 21_000.0];
const TORCH_RANGE: [f32; mine::FLOORS] = [11.0; mine::FLOORS];
const NUGGET_R: f32 = 0.12;
/// Во сколько раз модели минералов крупнее исходных: самородки, выброшенные и в руке
/// (просьба 2026-12-04: «все наггетсы больше»). Шарик физики самородка растёт вместе с ними.
pub const GEM_SIZE: f32 = 1.5;

/// Состояние шахты в этом мире.
#[derive(Resource)]
pub struct MineState {
    /// Что сделал игрок (для сохранения): центр, радиус, засыпано ли (обвал).
    pub ops: Vec<(Vec3, f32, bool)>,
    chunks: HashMap<IVec3, Entity>,
    /// Плиты стен по кускам (свой меш и материал).
    slabs: HashMap<IVec3, Entity>,
    dirty: HashSet<IVec3>,
    natural_supports: Vec<Vec3>,
    /// Где трещит потолок: точка, сколько осталось, когда сыпать пыль.
    collapse: Vec<(Vec3, f32, f32)>,
    /// Камень по этажам (чем глубже, тем темнее).
    back_mat: [Handle<PixelMat>; mine::FLOORS],
    slab_mat: [Handle<PixelMat>; mine::FLOORS],
    /// То же в серных зонах (свои куски меша).
    back_sulfur: [Handle<PixelMat>; mine::FLOORS],
    slab_sulfur: [Handle<PixelMat>; mine::FLOORS],
    chunks_sulfur: HashMap<IVec3, Entity>,
    slabs_sulfur: HashMap<IVec3, Entity>,
    /// Корни этажей, сверху вниз.
    roots: [Entity; mine::FLOORS],
    /// Корни стен: у соседних этажей видны всегда, иначе сквозь границу этажей видно небо.
    rock: [Entity; mine::FLOORS],
    /// Готовые ходы и пещеры: их стены и свод держатся сами.
    tunnels: Vec<mine::Tunnel>,
    /// Рудные камни суши: выбитые (номера) и стоящие сейчас по загруженным чанкам.
    /// Ставятся и убираются вместе с чанками мира (`stream_surface_ores`).
    surface_gone: HashSet<u32>,
    surface_live: HashMap<IVec2, Vec<u32>>,
    surface_root: Entity,
    /// Выступы подводных туннелей: какие системы уже поставлены и номера стоящих выступов.
    /// Выбитые попадают в `surface_gone` (сохраняются вместе с рудой суши).
    sea_done: HashSet<usize>,
    sea_live: Vec<u32>,
    /// Заброшенные шахты построек, чьи выступы уже поставлены (`camp::oldmine`).
    old_done: HashSet<u32>,
    ores_total: u32,
    /// Номера поставленных редких выступов (`extra_ores`).
    extra: Vec<u32>,
    /// Точки жил и те, что уже открыты (номер → место выступа на стене).
    veins: Vec<mine::VeinSpot>,
    vein_open: HashMap<u32, Vec3>,
    /// Камня за удар копится дробно.
    stone_bank: f32,
}

impl MineState {
    pub(crate) fn root_at(&self, y: f32) -> Entity {
        self.roots[mine::level_of(y)]
    }
}

/// Сохраняемое состояние шахты.
pub struct MineSnapshot {
    pub ops: Vec<(Vec3, f32, bool)>,
    pub ore_gone: Vec<u32>,
    pub ore_masks: Vec<(u32, u32)>,
}

pub fn snapshot(world: &mut World) -> MineSnapshot {
    let (ops, total, open, surface, gone) = match world.get_resource::<MineState>() {
        Some(s) => (s.ops.clone(), s.ores_total, s.vein_open.keys().copied().collect(), s.surface_live.values().flatten().chain(&s.sea_live).chain(&s.extra).copied().collect::<Vec<u32>>(), s.surface_gone.clone()),
        None => (Vec::new(), 0, Vec::new(), Vec::new(), HashSet::new()),
    };
    let mut alive = HashSet::new();
    // Выступы руды целые или выбиты (кусков у них нет).
    let ore_masks = Vec::new();
    for o in world.query::<&OreRock>().iter(world) {
        alive.insert(o.idx);
    }
    // Выбитые выступы плана и выбитые точки открытых жил.
    let mut ore_gone: Vec<u32> = (0..total).chain(open.into_iter().map(|i: u32| VEIN_BASE + i)).chain(surface).filter(|i| !alive.contains(i)).chain(gone).collect();
    ore_gone.dedup();
    ore_gone.sort_unstable();
    MineSnapshot { ops, ore_gone, ore_masks }
}

/// Загруженное состояние шахты: применяется, как только шахта построена.
#[derive(Resource, Default)]
pub struct PendingMine {
    pub ops: Vec<(Vec3, f32, bool)>,
    pub ore_gone: Vec<u32>,
}

/// Призмы, бугор и точки искр самородка.
type NuggetModel = (Handle<Mesh>, Handle<Mesh>, Vec<Vec3>);
/// Вариант рудного узла: призмы и точки искр.
type NodeModel = (Handle<Mesh>, Vec<Vec3>);

#[derive(Resource)]
pub(crate) struct NuggetAssets {
    /// Самородок: призмы, бугор, точки искр (gems::cluster, малый).
    nugget: HashMap<Mineral, NuggetModel>,
    /// Рудные узлы: несколько вариантов на минерал (призмы, точки искр).
    node: HashMap<Mineral, Vec<NodeModel>>,
    /// Материал призм минерала (crystal_shader.wesl).
    crystal: HashMap<Mineral, Handle<super::mine_fx::CrystalMaterial>>,
    /// Бугор под кристаллами самородка (матовый, цвет вершин).
    mound: Handle<StandardMaterial>,
    /// Искра-звёздочка «+» (всегда лицом к камере).
    star: Handle<Mesh>,
    star_mat: Handle<StandardMaterial>,
    /// Минералы со своей моделью с витрины (`crystal::Crystals`), а не призмами на бугре.
    showcase: HashSet<Mineral>,
}

/// Вид кристалла минерала в crystals.ron: свой или по id.
pub fn gem_kind(m: Mineral) -> &'static str {
    crystal_kind(m).unwrap_or(m.id())
}

/// Модель минерала одна на всех: самородок, выброшенный предмет, минерал в руке.
/// Дочерние модели строит `dress_gems` (заново, когда компонент меняется).
#[derive(Component, Clone, PartialEq)]
pub struct GemLook {
    pub mineral: Mineral,
    /// Слой камеры руки: модель в руке не видна миру и не отбрасывает тень.
    pub layer: Option<bevy::camera::visibility::RenderLayers>,
    /// Множитель размера (1 — самородок).
    pub scale: f32,
}

/// Корень построенной модели (его и убирают при смене вида).
#[derive(Component)]
struct GemPart;

/// Размер витринной друзы относительно самородка.
const SHOWCASE_K: f32 = 0.42;

fn dress_gems(
    mut cr: crate::crystal::Crystals,
    assets: Option<Res<NuggetAssets>>,
    looks: Query<(Entity, &GemLook, Option<&Children>), Changed<GemLook>>,
    parts: Query<(), With<GemPart>>,
) {
    let Some(a) = assets else { return };
    for (e, look, children) in &looks {
        for c in children.into_iter().flatten() {
            if parts.contains(*c) {
                cr.commands.entity(*c).despawn();
            }
        }
        let m = look.mineral;
        let scale = look.scale * GEM_SIZE;
        let down = Vec3::Y * -NUGGET_R * scale;
        let part = if a.showcase.contains(&m) {
            let seed = 7 + m as u32 * 13;
            let tf = Transform::from_translation(down).with_scale(Vec3::splat(SHOWCASE_K * scale));
            let root = cr.spawn_ex(gem_kind(m), seed, tf, crate::crystal::Env::Outdoor, true, false, None);
            if look.layer.is_some() {
                // В руке искры витрины не нужны: они считаются для камеры мира.
                cr.commands.entity(root).remove::<crate::crystal::CrystalCluster>();
            }
            root
        } else {
            let (crystal, mound, _) = &a.nugget[&m];
            cr.commands
                .spawn((Transform::from_scale(Vec3::splat(scale)), Visibility::Inherited))
                .with_children(|c| {
                    c.spawn((Mesh3d(crystal.clone()), MeshMaterial3d(a.crystal[&m].clone())));
                    c.spawn((Mesh3d(mound.clone()), MeshMaterial3d(a.mound.clone())));
                })
                .id()
        };
        cr.commands.entity(part).insert(GemPart);
        cr.commands.entity(e).add_child(part);
    }
}

/// Модели в руке — на слой камеры руки и без теней (детей строят позже, поэтому каждый кадр).
fn gem_layers(
    mut commands: Commands,
    looks: Query<(Entity, &GemLook)>,
    children: Query<&Children>,
    plain: Query<(), (With<Mesh3d>, Without<bevy::camera::visibility::RenderLayers>)>,
) {
    for (e, look) in &looks {
        let Some(layer) = &look.layer else { continue };
        for d in children.iter_descendants(e) {
            if plain.contains(d) {
                commands.entity(d).insert((layer.clone(), NotShadowCaster));
            }
        }
    }
}

pub struct UndergroundPlugin;

/// Системы, которые ставят руду: номер записан сразу, а сам камень появляется, только когда применятся команды.
/// Кто снимает `snapshot` (сеть, сохранение), идёт после них: иначе только что поставленная руда считалась
/// выбитой и пропадала у других игроков (найдено 2026-12-20).
#[derive(SystemSet, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct OreSpawn;

impl Plugin for UndergroundPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(super::mine_fx::MineFxPlugin)
            .add_message::<MineDig>()
            .add_message::<HammerDug>()
            .add_message::<VeinOpened>()
            .add_systems(Startup, nugget_assets)
            .add_systems(
                Update,
                (
                    (apply_pending, apply_digs, spawn_veins, fall_ores, auto_support, collapse, remesh).chain().in_set(OreSpawn),
                    stream_surface_ores.after(crate::world::stream::stream_chunks).in_set(OreSpawn),
                    stream_sea_ores.in_set(OreSpawn),
                    drop_loose_sea_ores.before(ore_drops),
                    stream_old_ores.in_set(OreSpawn),
                    drop_loose_old_ores.before(ore_drops),
                    summon_cmd,
                    ore_drops,
                    dress_ores,
                    twinkles,
                    miner_lamp,
                    nugget_turn,
                    (dress_gems, gem_layers).chain(),
                    aim_nuggets.in_set(Aiming),
                    pickup_nuggets.after(Aiming).run_if(crate::menu::playing),
                    (torches, mine_flames, wall_torches.run_if(crate::menu::playing)),
                    light_budget,
                    (show_root, super::mine_far::cull).chain(),
                    mine_cmd,
                    (rockfall_start, rockfall_drop).chain().run_if(crate::menu::playing),
                ),
            )
            .add_systems(PreUpdate, super::mine_far::spawn_shell)
            .add_systems(PostUpdate, ambience);
    }
}

fn hash(c: IVec2, k: u32) -> u32 {
    let mut h = (c.x as u32).wrapping_mul(0x8da6_b343) ^ (c.y as u32).wrapping_mul(0xd816_3841) ^ k.wrapping_mul(0xcb1a_b31f);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^ (h >> 15)
}

/// Выступы шахты не ближе друг к другу, м.
const ORE_APART: f32 = 1.5;

/// Камень не перегораживает ход: от его вершины до противоположной стены (за вычетом
/// камня, уже стоящего напротив) остаётся проход шире игрока. Иначе в узких ходах два
/// камня с разных стен оставляли щель, через которую не пройти. `tips` — стоящие камни:
/// точка на стене и насколько торчит.
fn leaves_pass(wall: Vec3, out: Vec3, s: f32, tips: &[(Vec3, f32)]) -> bool {
    let tip = wall + out * ORE_STICK * s;
    let mut free = 0.0;
    while free < 6.0 && !mine::solid(tip + out * free) {
        free += 0.1;
    }
    let across = tip + out * free;
    let other = tips.iter().filter(|(q, _)| q.distance(across) < 2.5 + 0.5).map(|(_, k)| *k).fold(0.0, f32::max);
    free - other >= MIN_PASS
}

/// Места редких выступов (`Mineral::extra_plan`): номер, минерал, этаж, место на стене. Зависит только
/// от зерна и нетронутой шахты, поэтому у всех игроков сети одинаково.
fn extra_ores(plan: &mine::Plan, seed: u32, tips: &mut Vec<(Vec3, f32)>) -> Vec<(u32, Mineral, usize, Transform)> {
    let floors: Vec<Vec<&mine::Tunnel>> = (0..mine::FLOORS).map(|f| plan.tunnels.iter().filter(|t| mine::level_of(t.a.y) == f && (t.a.y - t.b.y).abs() < 0.5).collect()).collect();
    let mut out = Vec::new();
    for (k, (floor, mineral)) in Mineral::extra_plan().into_iter().enumerate() {
        let list = &floors[floor];
        if list.is_empty() {
            continue;
        }
        let mut rng = Rng::new(0x57_0E_A6E ^ ((seed as u64) << 10) ^ (k as u64).wrapping_mul(0x9E37_79B9));
        let (scale, yaw) = (rng.range(0.95, 1.3), rng.range(0.0, std::f32::consts::TAU));
        let spot = (0..200).find_map(|_| {
            let t = list[(rng.next() * list.len() as f32) as usize % list.len()];
            let along = (t.b - t.a).with_y(0.0);
            // Из хода — в боковую стену, из зала — в любую сторону.
            let dir = if along.length() > 1.0 {
                let side = along.normalize().cross(Vec3::Y);
                if rng.next() < 0.5 { side } else { -side }
            } else {
                let a = rng.range(0.0, std::f32::consts::TAU);
                Vec3::new(a.cos(), 0.0, a.sin())
            };
            let anchor = t.a.lerp(t.b, rng.next()) + Vec3::Y * rng.range(0.4, 1.9);
            let from_lift = anchor.xz().distance(Vec2::new(super::layout::MINE.x, super::layout::MINE.y));
            if from_lift < LIFT_HALL || mine::solid(anchor) || mine::in_sulfur(anchor) {
                return None;
            }
            let o = mine::OrePlan { at: anchor + dir * (t.w + 3.0), anchor, yaw, scale, mineral };
            let s = scale * ORE_SCALE;
            let (wall, rot) = mine::ore_wall(&o, s)?;
            let free = !near_support(&plan.supports, wall) && tips.iter().all(|(q, _)| q.distance(wall) >= ORE_APART) && leaves_pass(wall, -dir, s, tips);
            free.then_some((wall, rot, s))
        });
        if let Some((wall, rot, s)) = spot {
            tips.push((wall, ORE_STICK * s));
            out.push((EXTRA_BASE + k as u32, mineral, floor, Transform::from_translation(wall).with_rotation(rot).with_scale(Vec3::splat(s))));
        }
    }
    out
}

/// Точка в плоскости какой-нибудь крепи (там столбы и балка).
fn near_support(supports: &[mine::SupportPlan], p: Vec3) -> bool {
    supports.iter().any(|s| {
        let local = Quat::from_rotation_y(s.yaw).inverse() * (p - s.at);
        local.z.abs() < 0.55 && local.x.abs() < 3.5 && local.y.abs() < 4.0
    })
}

/// Строит шахту текущего мира.
#[allow(clippy::too_many_arguments)]
/// Минерал → вид кристалла (crystals.ron). `None` — руда вкраплениями в камне (уголь, металлы).
/// Пирит — модель по рисунку пользователя (`gems.rs`), её не меняем.
pub fn crystal_kind(m: Mineral) -> Option<&'static str> {
    match m {
        Mineral::Lapis => Some("lapis"),
        Mineral::Ruby => Some("ruby"),
        Mineral::Emerald => Some("emerald"),
        Mineral::Tanzanite => Some("tanzanite"),
        Mineral::Silver => Some("silver"),
        _ => None,
    }
}

/// Цвет `#rrggbb` темнее: каналы умножены на `k`.
fn shade(c: &str, k: f32) -> String {
    let v = u32::from_str_radix(c.trim_start_matches('#'), 16).unwrap_or(0xff00ff);
    let f = |s: u32| (((v >> s) & 255) as f32 * k) as u8;
    format!("#{:02x}{:02x}{:02x}", f(16), f(8), f(0))
}

/// Камень шахты `name`, затемнённый под этаж.
pub(crate) fn floor_material(pm: &mut PixelMaterials, pa: &mut Assets<PixelMat>, s: &PixelSettings, name: &str, floor: usize) -> Handle<PixelMat> {
    let own = format!("{name}_{floor}");
    if !pm.has(&own)
        && let Some(d) = pm.config.materials.get(name).cloned()
    {
        let k = ROCK_SHADE[floor.min(mine::FLOORS - 1)];
        let tones = d.tones.iter().map(|t| shade(t, k)).collect();
        let edge = d.edge.as_ref().map(|e| shade(e, k));
        pm.define(&own, MaterialDef { tones, edge, ..d });
    }
    pm.get(pa, s, &own, Axis::X)
}

/// Цвет `#rrggbb` в тёмный серо-салатовый той же яркости (стены Серных Пещер).
fn sulfur_tone(c: &str, k: f32) -> String {
    let v = u32::from_str_radix(c.trim_start_matches('#'), 16).unwrap_or(0xff00ff);
    let ch = |s: u32| ((v >> s) & 255) as f32 / 255.0;
    let l = 0.3 * ch(16) + 0.59 * ch(8) + 0.11 * ch(0);
    let f = |t: f32| ((l * t * k).clamp(0.0, 1.0) * 255.0) as u8;
    format!("#{:02x}{:02x}{:02x}", f(0.80), f(0.98), f(0.52))
}

/// Камень шахты `name` в серной зоне этажа.
fn sulfur_material(pm: &mut PixelMaterials, pa: &mut Assets<PixelMat>, s: &PixelSettings, name: &str, floor: usize) -> Handle<PixelMat> {
    let own = format!("{name}_sulfur_{floor}");
    if !pm.has(&own)
        && let Some(d) = pm.config.materials.get(name).cloned()
    {
        let k = ROCK_SHADE[floor.min(mine::FLOORS - 1)] * 0.9;
        let tones = d.tones.iter().map(|t| sulfur_tone(t, k)).collect();
        let edge = d.edge.as_ref().map(|e| sulfur_tone(e, k));
        pm.define(&own, MaterialDef { tones, edge, ..d });
    }
    pm.get(pa, s, &own, Axis::X)
}

/// Размер рудного камня шахты относительно плана: такие же крупные, как на суше.
const ORE_SCALE: f32 = 3.8;
/// На сколько рудный камень (меш `outcrop_rock`, высота 0,3) торчит из стены на единицу масштаба.
const ORE_STICK: f32 = 0.3;
/// Самый узкий проход, который оставляют рудные камни, м (игрок ~0,7 м в ширину).
const MIN_PASS: f32 = 1.5;
/// В больших пещерах из оставленных `ore_keep` мест ставится только такая доля.
const CAVE_KEEP: f32 = 0.3;

/// Номер клетки рудных камней суши. В старом мире (512 м, клетки -5..5) номера прежние,
/// чтобы старые сохранения помнили выбитое; дальше — свои номера с 1000.
fn surface_key(cx: i32, cz: i32) -> u32 {
    const OLD: i32 = 5;
    if (-OLD..OLD).contains(&cx) && (-OLD..OLD).contains(&cz) {
        ((cz + OLD) * OLD * 2 + cx + OLD) as u32
    } else {
        (1000 + (cz + 64) * 128 + cx + 64) as u32
    }
}

/// Рудные камни на суше в чанке: (номер клетки, минерал, место). Зависит только от зерна.
fn surface_ores(seed: u32, chunk: IVec2) -> Vec<(u32, Mineral, Transform)> {
    use crate::world::terrain::{Ground, ground_at, surface_y};
    let n = ((crate::world::world_half_size() - 10.0) / SURFACE_STEP) as i32;
    let area = crate::nature::Area::chunk(chunk);
    let lo = (area.min / SURFACE_STEP).floor().as_ivec2().max(IVec2::splat(-n));
    let hi = ((area.max - 0.001) / SURFACE_STEP).floor().as_ivec2().min(IVec2::splat(n - 1));
    let mut out = Vec::new();
    for cz in lo.y..=hi.y {
        for cx in lo.x..=hi.x {
            let mut rng = Rng::new(0x50FA_CE01 ^ hash(IVec2::new(cx, cz), seed) as u64);
            if rng.next() >= SURFACE_CHANCE {
                continue;
            }
            let mineral = Mineral::pick_at(rng.next(), 0);
            let (yaw, scale) = (rng.range(0.0, std::f32::consts::TAU), rng.range(2.4, 3.2));
            // Несколько попыток найти в клетке сухое свободное место.
            let spot = (0..6).find_map(|_| {
                let x = (cx as f32 + 0.1 + rng.next() * 0.8) * SURFACE_STEP;
                let z = (cz as f32 + 0.1 + rng.next() * 0.8) * SURFACE_STEP;
                let at = Vec2::new(x, z);
                let dry = matches!(ground_at(x, z), Ground::Grass | Ground::Cliff);
                let camp = at.distance(super::layout::GAZEBO) < 34.0;
                let near = crate::nature::Area { min: at - 3.5, max: at + 3.5 };
                let clear = dry && !camp && !crate::nature::plan_area(near).iter().any(|o| o.pos.xz().distance_squared(at) < 9.0);
                (dry && !camp && clear).then_some(at)
            });
            // Камень принадлежит чанку, в котором стоит (клетка шире чанка).
            let Some(at) = spot.filter(|at| area.min.cmple(*at).all() && area.max.cmpgt(*at).all()) else {
                continue;
            };
            // Основание по самому низкому краю: на склоне камень не висит.
            let r = 0.22 * scale;
            let y = [(0.0, 0.0), (r, 0.0), (-r, 0.0), (0.0, r), (0.0, -r)]
                .iter()
                .map(|(a, b)| surface_y(at.x + a, at.y + b))
                .fold(f32::MAX, f32::min);
            let tf = Transform::from_xyz(at.x, y - 0.1 * scale, at.y).with_rotation(Quat::from_rotation_y(yaw)).with_scale(Vec3::splat(scale));
            out.push((surface_key(cx, cz), mineral, tf));
        }
    }
    out
}

/// Ставит рудные камни суши в только что загруженных чанках и запоминает выбитые.
/// Выгружает их сама подгрузка мира (`ChunkOf`).
#[allow(clippy::too_many_arguments)]
fn stream_surface_ores(
    mut commands: Commands,
    stream: Res<crate::world::stream::Stream>,
    state: Option<ResMut<MineState>>,
    alive: Query<&OreRock, With<SurfaceOre>>,
    mut meshes: ResMut<Assets<Mesh>>,
    kit: Option<Res<crate::nature::NatureKit>>,
    mut obstacles: ResMut<Obstacles>,
    pending: Option<Res<PendingMine>>,
) {
    // Пока не применено сохранение, неизвестно, что уже выбито.
    let (Some(mut state), None, Some(kit)) = (state, pending, kit) else {
        return;
    };
    let state = &mut *state;
    if state.surface_root == Entity::PLACEHOLDER {
        return;
    }
    // Чанк ещё загружен, а камня нет — выбили. Чанк выгружен — камни ушли вместе с ним.
    let here: HashSet<u32> = alive.iter().map(|o| o.idx).collect();
    let gone = &mut state.surface_gone;
    state.surface_live.retain(|c, ids| {
        if !stream.loaded(*c) {
            return false;
        }
        gone.extend(ids.iter().copied().filter(|i| !here.contains(i)));
        ids.retain(|i| here.contains(i));
        true
    });
    let seed = crate::world::terrain::world_seed();
    // За кадр не больше нескольких новых чанков: у каждого поиск места по плану природы.
    let fresh: Vec<IVec2> = stream.loaded_chunks().filter(|c| !state.surface_live.contains_key(c)).take(6).collect();
    for c in fresh {
        let mut ids = Vec::new();
        for (k, mineral, tf) in surface_ores(seed, c) {
            let idx = SURFACE_BASE + k;
            if state.surface_gone.contains(&idx) {
                continue;
            }
            let black = crate::world::terrain::amber_weight(tf.translation.x, tf.translation.z) > 0.5;
            let e = spawn_surface_ore(&mut commands, &mut meshes, &mut obstacles, state.surface_root, idx, mineral, kit.rock_material(), tf, black);
            commands.entity(e).insert((SurfaceOre, crate::world::ChunkOf(c)));
            ids.push(idx);
        }
        state.surface_live.insert(c, ids);
    }
}

/// Ставит выступы подводных туннелей, когда игрок подплыл к системе ближе 150 м,
/// и запоминает выбитые (как руду суши).
#[allow(clippy::too_many_arguments)]
fn stream_sea_ores(
    mut commands: Commands,
    state: Option<ResMut<MineState>>,
    pending: Option<Res<PendingMine>>,
    player: Query<&Transform, With<Player>>,
    alive: Query<&OreRock, With<SeaOre>>,
    mut meshes: ResMut<Assets<Mesh>>,
    kit: Option<Res<crate::nature::NatureKit>>,
    mut obstacles: ResMut<Obstacles>,
) {
    let (Some(mut state), None, Ok(p)) = (state, pending, player.single()) else {
        return;
    };
    let state = &mut *state;
    if state.surface_root == Entity::PLACEHOLDER {
        return;
    }
    let here: HashSet<u32> = alive.iter().map(|o| o.idx).collect();
    let gone = &mut state.surface_gone;
    state.sea_live.retain(|i| {
        let keep = here.contains(i);
        if !keep {
            gone.insert(*i);
        }
        keep
    });
    let seed = crate::world::terrain::world_seed();
    // Места по системам без раскопок; выступ, под которым выкопан камень, не ставится.
    let caves = crate::seacave::pristine();
    let dug = crate::seacave::caves();
    for (no, c) in caves.iter().enumerate() {
        if state.sea_done.contains(&no) || c.centre().distance(p.translation.xz()) > 150.0 {
            continue;
        }
        state.sea_done.insert(no);
        // Камень с вкраплениями минерала, как выступы в шахте (а не песчаник).
        for (idx, mineral, tf) in crate::seacave::ores::spots(c, no, seed) {
            let mat = kit.as_ref().map(|k| k.rock_material()).unwrap_or_default();
            if state.surface_gone.contains(&idx) {
                continue;
            }
            if !crate::seacave::attached(&dug[no], tf.translation, tf.rotation * Vec3::Y) {
                state.surface_gone.insert(idx);
                continue;
            }
            let e = spawn_ore(&mut commands, &mut meshes, &mut obstacles, state.surface_root, idx, mineral, mat, 0, tf);
            commands.entity(e).insert(SeaOre);
            state.sea_live.push(idx);
        }
    }
}

/// Выступы руды заброшенных шахт построек (`camp::oldmine::ore_spots`): ставятся, когда игрок
/// ближе 120 м; выбитые запоминаются, как руда суши.
#[allow(clippy::too_many_arguments)]
fn stream_old_ores(
    mut commands: Commands,
    state: Option<ResMut<MineState>>,
    pending: Option<Res<PendingMine>>,
    player: Query<&Transform, With<Player>>,
    mut meshes: ResMut<Assets<Mesh>>,
    kit: Option<Res<crate::nature::NatureKit>>,
    mut obstacles: ResMut<Obstacles>,
) {
    let (Some(mut state), None, Ok(p)) = (state, pending, player.single()) else {
        return;
    };
    let state = &mut *state;
    if state.surface_root == Entity::PLACEHOLDER {
        return;
    }
    let near = crate::structures::sites::nearest(crate::structures::sites::Kind::Mine, p.translation.xz());
    let Some(site) = near.filter(|s| s.pos.distance(p.translation.xz()) < 120.0 && !state.old_done.contains(&s.id)) else {
        return;
    };
    state.old_done.insert(site.id);
    for (idx, mineral, tf) in crate::camp::oldmine::ore_spots(site.id) {
        if state.surface_gone.contains(&idx) {
            continue;
        }
        if !crate::camp::oldmine::attached(tf.translation, tf.rotation * Vec3::Y) {
            state.surface_gone.insert(idx);
            continue;
        }
        let mat = kit.as_ref().map(|k| k.rock_material()).unwrap_or_default();
        let e = spawn_ore(&mut commands, &mut meshes, &mut obstacles, state.surface_root, idx, mineral, mat, 0, tf);
        commands.entity(e).insert(SeaOre);
        state.sea_live.push(idx);
    }
}

/// Под выступом в заброшенной шахте выкопали камень: он отваливается, кристалл выпадает.
fn drop_loose_old_ores(mut dug: MessageReader<crate::camp::oldmine::OldDug>, ores: LooseOres, mut broken: MessageWriter<ChunkBroken>, mut commands: Commands) {
    for d in dug.read() {
        for (e, tf) in &ores {
            let up = tf.rotation * Vec3::Y;
            if tf.translation.distance(d.at) < 3.0 && !crate::camp::oldmine::attached(tf.translation, up) {
                commands.entity(e).remove::<Solid>();
                broken.write(ChunkBroken { owner: e, at: tf.translation + up * 0.2, ore: true, lucky: false });
            }
        }
    }
}

/// Под выступом руды в туннелях выкопали камень: он отваливается, кристалл выпадает
/// (как от удара киркой, `ore_drops`).
fn drop_loose_sea_ores(mut dug: MessageReader<crate::seacave::SeaDug>, ores: LooseOres, mut broken: MessageWriter<ChunkBroken>, mut commands: Commands) {
    for d in dug.read() {
        let caves = crate::seacave::caves();
        let Some(c) = caves.iter().find(|c| c.contains(d.at)) else { continue };
        for (e, tf) in &ores {
            let up = tf.rotation * Vec3::Y;
            if tf.translation.distance(d.at) < 3.0 && !crate::seacave::attached(c, tf.translation, up) {
                commands.entity(e).remove::<Solid>();
                broken.write(ChunkBroken { owner: e, at: tf.translation + up * 0.2, ore: true, lucky: false });
            }
        }
    }
}

/// Минерал по имени из чата: id (`optical_calcite`) или русское название, без регистра.
pub fn mineral_by_name(name: &str) -> Option<Mineral> {
    let n = name.to_lowercase();
    Mineral::ALL.into_iter().find(|m| m.id() == n || m.name().to_lowercase() == n)
}

/// /summon nugget <минерал> — самородок перед глазами (/summon living — в `fishing::life`).
fn summon_cmd(
    mut commands: Commands,
    time: Res<Time>,
    mut cmds: MessageReader<crate::chat::ChatCommand>,
    mut chat: ResMut<crate::chat::ChatState>,
    assets: Option<Res<NuggetAssets>>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
) {
    let now = time.elapsed_secs();
    for c in cmds.read() {
        let mut w = c.0.split_whitespace();
        if w.next() != Some("summon") {
            continue;
        }
        let what = w.next();
        let name: Vec<&str> = w.collect();
        match what {
            Some("nugget") => {
                let (Some(a), Ok(cam)) = (assets.as_ref(), camera.single()) else { continue };
                let Some(m) = mineral_by_name(&name.join("_")).or_else(|| mineral_by_name(&name.join(" "))) else {
                    chat.reply(format!("Нет такого минерала: {}. Пример: /summon nugget aragonite", name.join(" ")), now);
                    continue;
                };
                let f = cam.forward().as_vec3();
                let at = cam.translation() + f * 1.2;
                let size = ((now * 13.7).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
                spawn_nugget(&mut commands, a, m, at, f * 1.5 + Vec3::Y, 0.0, size);
                chat.reply(format!("Призван самородок: {}", m.name()), now);
            }
            Some("living") => {}
            _ => chat.reply("Как писать: /summon nugget <минерал> или /summon living <существо>".to_string(), now),
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn build(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    (mut pm, mut pa, settings): (ResMut<PixelMaterials>, ResMut<Assets<PixelMat>>, Res<PixelSettings>),
    kit: Option<Res<crate::nature::NatureKit>>,
    mut obstacles: ResMut<Obstacles>,
    mut smats: ResMut<Assets<crate::structures::StructureMat>>,
) {
    let seed = crate::world::terrain::world_seed();
    super::mine_gen::set_params(super::mine_gen::MineGenParams::load());
    let plan = mine::plan(seed);
    mine::set_zones(plan.sulfur.clone());
    mine::set_entries(plan.entries.clone());
    mine::set_volume(mine::generate(&plan));
    let (wood, _) = super::camp_materials(&mut materials);
    // Пламя не пишет глубину (см. `qol::campfire`).
    let fire = materials.add(StandardMaterial { base_color: Color::WHITE, emissive: LinearRgba::rgb(3.0, 1.9, 0.7), unlit: true, alpha_mode: AlphaMode::Blend, ..default() });
    // Гладкие факелы, рама лифта, настил и люк (этап B правок 2026-12-10) — шейдер построек.
    let smat = crate::structures::new_material(&mut smats);
    // Стены: тёмный сплошной камень (зазоры между плитами) и светлые плиты поверх.
    let mut stone = |name: &str| -> [Handle<PixelMat>; mine::FLOORS] { std::array::from_fn(|f| floor_material(&mut pm, &mut pa, &settings, name, f)) };
    let (back_mat, slab_mat) = (stone("rock_back"), stone("rock_mine"));
    let mut sulfur = |name: &str| -> [Handle<PixelMat>; mine::FLOORS] { std::array::from_fn(|f| sulfur_material(&mut pm, &mut pa, &settings, name, f)) };
    let (back_sulfur, slab_sulfur) = (sulfur("rock_back"), sulfur("rock_mine"));
    // Сколы оболочки местами повёрнуты к камню: рисуем обе стороны, иначе в стенах дыры в небо.
    for h in back_mat.iter().chain(&slab_mat).chain(&back_sulfur).chain(&slab_sulfur) {
        if let Some(mut m) = pa.get_mut(h) {
            m.base.cull_mode = None;
            m.base.double_sided = true;
        }
    }
    let root = commands
        .spawn((CampPiece, MineRoot, Transform::IDENTITY, Visibility::Hidden))
        .id();
    let roots: [Entity; mine::FLOORS] =
        std::array::from_fn(|f| commands.spawn((FloorRoot { floor: f, margin: 6.0 }, Transform::IDENTITY, Visibility::Inherited, ChildOf(root))).id());
    let rock: [Entity; mine::FLOORS] =
        std::array::from_fn(|f| commands.spawn((FloorRoot { floor: f, margin: mine::GAP }, Transform::IDENTITY, Visibility::Inherited, ChildOf(root))).id());
    let mut state = MineState {
        ops: Vec::new(),
        chunks: HashMap::new(),
        slabs: HashMap::new(),
        dirty: HashSet::new(),
        natural_supports: plan.supports.iter().map(|s| s.at).collect(),
        collapse: Vec::new(),
        back_mat,
        slab_mat,
        back_sulfur,
        slab_sulfur,
        chunks_sulfur: HashMap::new(),
        slabs_sulfur: HashMap::new(),
        roots,
        rock,
        tunnels: plan.tunnels.clone(),
        surface_gone: HashSet::new(),
        surface_live: HashMap::new(),
        surface_root: Entity::PLACEHOLDER,
        sea_done: HashSet::new(),
        old_done: HashSet::new(),
        sea_live: Vec::new(),
        ores_total: plan.ores.len() as u32,
        extra: Vec::new(),
        veins: plan.veins.clone(),
        vein_open: HashMap::new(),
        stone_bank: 0.0,
    };
    let n = mine::chunk_counts();
    for y in 0..n.y {
        for z in 0..n.z {
            for x in 0..n.x {
                state.dirty.insert(IVec3::new(x, y, z));
            }
        }
    }
    remesh_now(&mut commands, &mut meshes, &mut state);

    // Крепь «столб-балка-столб» (промпт: брус ~0,3 м, лёгкий наклон, иногда раскос),
    // дерево — пиксельный материал timber_mine с волокнами вдоль бруса.
    let post_y = pm.get(&mut pa, &settings, "timber_mine", Axis::Y);
    let wood_x = pm.get(&mut pa, &settings, "timber_mine", Axis::X);
    let wood_z = pm.get(&mut pa, &settings, "timber_mine", Axis::Z);
    // Брёвна крепи — гладкие цилиндры (не бруски-кубы): `unit` вдоль Y, `unit_x` вдоль X.
    let unit = meshes.add(Cylinder::new(0.5, 1.0).mesh().resolution(14));
    let unit_x = meshes.add(Cylinder::new(0.5, 1.0).mesh().resolution(14).build().rotated_by(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2)));
    let torch = meshes.add(models::torch(false));
    let flame = meshes.add(models::torch(true));
    let mut kept: Vec<Vec3> = Vec::new();
    for s in &plan.supports {
        let ground = mine::ground(s.at + Vec3::Y * 0.3);
        let at = s.at.with_y(ground - 0.05);
        let rot = Quat::from_rotation_y(s.yaw);
        let ceil = mine::ceiling(at + Vec3::Y * 0.4);
        let height = ceil - ground;
        let wall = |dir: Vec3| {
            let mut d = 0.3;
            while d < 3.2 && !mine::solid(at + Vec3::Y * 1.4 + dir * d) {
                d += 0.05;
            }
            d
        };
        let side = rot * Vec3::X;
        let gap = POST_W * 0.5 + mine::SKIN + 0.04;
        let (wl, wr) = (wall(-side), wall(side));
        let (left, right) = (wl - gap, wr - gap);
        if !(2.2..=HEIGHT + 1.6).contains(&height) || left < 0.9 || right < 0.9 || left > 3.0 || right > 3.0 {
            continue;
        }
        // Свод неровный: балка встаёт под самую низкую точку над ней и чуть заходит в камень
        // (`ceiling` находит камень на `SKIN` раньше его поверхности), концы — в стены.
        let low = (0..=8u32)
            .map(|k| -left + (left + right) * k as f32 / 8.0)
            .map(|x| mine::ceiling(at + side * x + Vec3::Y * 0.4))
            .fold(ceil, f32::min);
        let height = (low - ground + 0.12).max(2.2);
        // Крепь должна держать свод (замечание пользователя 2026-12-11: «крепи, которые ничего
        // не держат»): над балкой нет высокой пустоты, а концы балки на её высоте уходят в камень.
        // Стены мерятся на 1,4 м, а ход кверху бывает шире — тогда балка висела в воздухе.
        if !holds_roof(at, side, (left, right), (wl, wr), low, height) {
            continue;
        }
        if kept.iter().any(|k| (k.xz() - s.at.xz()).length() < 2.8 && (k.y - s.at.y).abs() < 3.0) {
            continue;
        }
        kept.push(s.at);
        let post_h = height - BEAM_W;
        let mid = (wr - wl) * 0.5;
        let span = wl + wr + 0.2 - POST_W;
        // Балка вдоль локальной оси X: в мире это X или Z — по ней и волокна.
        let beam_mat = if side.x.abs() > side.z.abs() { wood_x.clone() } else { wood_z.clone() };
        let h = hash(IVec2::new((s.at.x * 10.0) as i32, (s.at.z * 10.0) as i32), 3);
        let tilt = |k: u32| (((h >> k) % 100) as f32 / 100.0 - 0.5) * 0.06;
        commands
            .spawn((Transform::from_translation(at).with_rotation(rot), Visibility::Inherited, ChildOf(state.root_at(at.y + 1.0))))
            .with_children(|p| {
                for (i, x) in [-left, right].into_iter().enumerate() {
                    // Пол под каждым столбом свой: столб уходит в него, а не висит над ямкой.
                    let foot = (mine::ground(at + side * x + Vec3::Y * 0.6) - at.y - 0.08).min(0.0);
                    let len = post_h - foot;
                    p.spawn((
                        Mesh3d(unit.clone()),
                        MeshMaterial3d(post_y.clone()),
                        Transform::from_xyz(x, foot + len * 0.5, 0.0)
                            .with_rotation(Quat::from_rotation_z(tilt(i as u32 * 7)) * Quat::from_rotation_y(tilt(i as u32 * 7 + 3)))
                            .with_scale(Vec3::new(POST_W, len, POST_W)),
                    ));
                }
                p.spawn((
                    Mesh3d(unit_x.clone()),
                    MeshMaterial3d(beam_mat.clone()),
                    Transform::from_xyz(mid, post_h + BEAM_W * 0.5, 0.0)
                        .with_rotation(Quat::from_rotation_z(tilt(20) * 0.5))
                        .with_scale(Vec3::new(span + POST_W, BEAM_W, BEAM_W)),
                ));
                // Раскос у одного столба, факел — у другого (напротив раскоса).
                let brace_x = if h & 1 == 0 { -left } else { right };
                if s.brace {
                    // Раскос: от столба на 1 м ниже балки к балке в 0,95 м от столба. Концы
                    // заходят в столб и в балку, чтобы не было щели при наклоне балки.
                    let x0 = brace_x;
                    let inward = -x0.signum();
                    let a = Vec3::new(x0 + inward * POST_W * 0.1, post_h - 1.0, 0.0);
                    let b = Vec3::new(x0 + inward * 0.95, post_h + BEAM_W * 0.4, 0.0);
                    let len = a.distance(b);
                    p.spawn((
                        Mesh3d(unit.clone()),
                        MeshMaterial3d(post_y.clone()),
                        Transform::from_translation((a + b) * 0.5)
                            .with_rotation(Quat::from_rotation_arc(Vec3::Y, (b - a) / len))
                            .with_scale(Vec3::new(POST_W * 0.55, len, POST_W * 0.55)),
                    ));
                }
                if s.torch {
                    let sgn = if s.brace {
                        -brace_x.signum()
                    } else if hash(IVec2::new(s.at.x as i32, s.at.z as i32), 9).is_multiple_of(2) {
                        -1.0
                    } else {
                        1.0
                    };
                    // Держатель (−Z модели) повёрнут к столбу и заходит в него; верх наклонён в ход.
                    // Столб чуть наклонён: берётся его ось на высоте факела, а не низ.
                    let i = u32::from(sgn > 0.0);
                    let px = if sgn < 0.0 { -left } else { right };
                    let foot = (mine::ground(at + side * px + Vec3::Y * 0.6) - at.y - 0.08).min(0.0);
                    let center = foot + (post_h - foot) * 0.5;
                    let post_at = px - tilt(i * 7).tan() * (TORCH_Y - center);
                    let x = post_at - sgn * (POST_W * 0.5 + TORCH_PLATE - TORCH_SINK);
                    p.spawn((
                        Mesh3d(torch.clone()),
                        MeshMaterial3d(smat.clone()),
                        Transform::from_xyz(x, TORCH_Y, 0.0).with_rotation(Quat::from_rotation_z(sgn * 0.35) * Quat::from_rotation_y(-sgn * std::f32::consts::FRAC_PI_2)),
                    ))
                    .with_children(|t| {
                        t.spawn((MineFlame(s.at.x * 3.1 + s.at.z), Mesh3d(flame.clone()), MeshMaterial3d(fire.clone()), NotShadowCaster));
                        t.spawn((
                            TorchLight { phase: s.at.x * 3.1 + s.at.z },
                            MineLight { base: TORCH[mine::level_of(s.at.y + 0.5).min(mine::FLOORS - 1)] },
                            PointLight {
                                color: Color::srgb(1.0, 0.62, 0.28),
                                intensity: TORCH[mine::level_of(s.at.y + 0.5).min(mine::FLOORS - 1)],
                                range: TORCH_RANGE[mine::level_of(s.at.y + 0.5).min(mine::FLOORS - 1)],
                                shadow_maps_enabled: false,
                                ..default()
                            },
                            Transform::from_xyz(0.0, 0.75, 0.0),
                        ));
                    });
                }
            });
    }
    // Большие залы: столб посередине, наверху расходится четырьмя подкосами под свод.
    for c in &plan.posts {
        let ground = mine::ground(*c + Vec3::Y * 0.3);
        let at = c.with_y(ground - 0.05);
        // Свод должен реально найтись: иначе столб обрывается в воздухе.
        let Some(ceil) = mine::ceiling_hit(at + Vec3::Y * 0.4, 8.0) else { continue };
        let height = ceil - ground;
        if !(2.2..=8.0).contains(&height) {
            continue;
        }
        kept.push(*c);
        // Верх уходит в камень: видимый свод над столбом выше, чем граница плотности.
        let post_h = height + 0.6;
        let w = POST_W * 1.2;
        commands
            .spawn((Transform::from_translation(at), Visibility::Inherited, ChildOf(state.root_at(at.y + 1.0))))
            .with_children(|p| {
                p.spawn((
                    Mesh3d(unit.clone()),
                    MeshMaterial3d(post_y.clone()),
                    Transform::from_xyz(0.0, post_h * 0.5, 0.0).with_scale(Vec3::new(w, post_h, w)),
                ));
                for k in 0..4 {
                    let dir = Quat::from_rotation_y(k as f32 * std::f32::consts::FRAC_PI_2 + 0.4) * Vec3::X;
                    // От столба на 1,2 м ниже свода — к своду в 1,4 м от столба (конец в камне).
                    let a = dir * w * 0.2 + Vec3::Y * (height - 1.2);
                    let reach = 1.4;
                    // Конец подкоса — в настоящем своде; не дотягивается — подкоса нет.
                    let Some(hit) = mine::ceiling_hit(at + dir * reach + Vec3::Y * (height - 1.4), 2.6) else { continue };
                    let b = dir * reach + Vec3::Y * (hit - at.y + 0.4);
                    let len = a.distance(b);
                    p.spawn((
                        Mesh3d(unit.clone()),
                        MeshMaterial3d(post_y.clone()),
                        Transform::from_translation((a + b) * 0.5)
                            .with_rotation(Quat::from_rotation_arc(Vec3::Y, (b - a) / len))
                            .with_scale(Vec3::new(POST_W * 0.7, len, POST_W * 0.7)),
                    ));
                }
            });
    }
    info!("шахта: крепей {} из {}, рельсовых путей {}", kept.len(), plan.supports.len(), plan.rails.len());
    state.natural_supports = kept;
    // Рельсы и шпалы: два меша на этаж (железо и дерево).
    let rail_mat = pm.get(&mut pa, &settings, "rail", Axis::Z);
    let mut segs = Vec::new();
    for (f, r) in roots.iter().enumerate() {
        let (iron, sleepers) = rails_meshes(&plan, f, &mut segs);
        commands.spawn((Mesh3d(meshes.add(iron)), MeshMaterial3d(rail_mat.clone()), ChildOf(*r)));
        commands.spawn((Mesh3d(meshes.add(sleepers)), MeshMaterial3d(wood_x.clone()), ChildOf(*r)));
    }
    mine::set_rails(segs);
    mine::set_rail_lines(plan.rails.clone());

    // Руда: каменный выступ из стены (или свода), кристаллы на нём ставит `dress_ores`.
    // Ломаешь выступ — выпадает только кристалл (идея пользователя).
    let (mut put, mut no_wall, mut by_support) = (0, 0, 0);
    // Вершины поставленных камней (точка, насколько торчит): проход между ними должен остаться.
    let mut tips: Vec<(Vec3, f32)> = Vec::new();
    let mut narrow = 0;
    let keep = super::mine_gen::params().ore_keep;
    // Руда серных зон идёт в конце плана.
    let first_zone_ore = plan.zone_ore_start as u32;
    for (i, o) in plan.ores.iter().enumerate() {
        let s = o.scale * ORE_SCALE;
        // Прореживаем здесь, а не в плане: номера руды в сохранениях не сдвигаются.
        if (hash(IVec2::new(i as i32, 11), seed) % 1000) as f32 >= keep * 1000.0 {
            continue;
        }
        let in_cave = plan.caves.iter().any(|c| (c.y - o.anchor.y).abs() < 6.0 && c.xz().distance(o.anchor.xz()) < 10.0);
        if in_cave && (hash(IVec2::new(i as i32, 12), seed) % 1000) as f32 >= CAVE_KEEP * 1000.0 {
            continue;
        }
        let floor = mine::level_of(o.anchor.y);
        // Прежняя руда там, где теперь серная зона, не ставится (у зоны своя, она в конце плана).
        if (i as u32) < first_zone_ore && mine::in_sulfur(o.anchor) {
            continue;
        }
        let Some((wall, rot)) = mine::ore_wall(o, s) else {
            no_wall += 1;
            continue;
        };
        if near_support(&plan.supports, wall) {
            by_support += 1;
            continue;
        }
        // Не друг в друге (в пещерах их много).
        if tips.iter().any(|(q, _)| q.distance(wall) < ORE_APART) {
            continue;
        }
        let out = -(o.at - o.anchor).normalize_or(Vec3::X);
        if !leaves_pass(wall, out, s, &tips) {
            narrow += 1;
            continue;
        }
        tips.push((wall, ORE_STICK * s));
        put += 1;
        if put <= 8 {
            debug!("руда шахты {} {wall} из {}", o.mineral.name(), o.anchor);
        }
        let mat = kit.as_ref().map(|k| k.rock_material()).unwrap_or_default();
        let tf = Transform::from_translation(wall).with_rotation(rot).with_scale(Vec3::splat(s));
        spawn_ore(&mut commands, &mut meshes, &mut obstacles, state.roots[floor], i as u32, o.mineral, mat, floor, tf);
    }
    // Редкие минералы — после всей прежней руды: её места и номера не меняются.
    for (idx, mineral, floor, tf) in extra_ores(&plan, seed, &mut tips) {
        let mat = kit.as_ref().map(|k| k.rock_material()).unwrap_or_default();
        spawn_ore(&mut commands, &mut meshes, &mut obstacles, state.roots[floor], idx, mineral, mat, floor, tf);
        state.extra.push(idx);
        debug!("редкий выступ {} {} {}", mineral.id(), tf.translation, tf.rotation * Vec3::Y);
    }
    info!("шахта: редких выступов {} из {}", state.extra.len(), Mineral::extra_plan().len());

    // Факелы на полу: в зале лифта (на этажах с лифтом) и по кругу в пещерах. Чем глубже,
    // тем их меньше и они слабее (`TORCH`): свет плавно гаснет сверху вниз.
    let mut spots: Vec<(Vec3, usize)> = Vec::new();
    for f in 0..mine::LIFT_FLOORS {
        let l = mine::level_y(f);
        let n = 4 - f.min(2);
        spots.extend((0..n).map(|k| Vec2::from_angle(0.785 + k as f32 * std::f32::consts::TAU / n as f32) * 3.4).map(|d| (Vec3::new(super::layout::MINE.x + d.x, l + 1.0, super::layout::MINE.y + d.y), f)));
    }
    for c in &plan.caves {
        let f = mine::level_of(c.y);
        let n = 5usize.saturating_sub(f).max(1);
        spots.extend((0..n).map(|k| Vec2::from_angle(k as f32 * std::f32::consts::TAU / n as f32 + 0.3) * 4.6).map(|d| (*c + Vec3::new(d.x, 1.2, d.y), f)));
    }
    // Факел висит на ближайшей стене (держатель к камню, верх наклонён в проход), а не
    // стоит на полу или рельсах (просьба 2026-12-04). Нет стены в 5 м — факела нет.
    let mut hung: Vec<Vec3> = Vec::new();
    for (q, f) in spots.into_iter().filter(|(q, _)| !mine::solid(*q)) {
        let eye = q.with_y(mine::ground(q) + 1.7);
        let Some((d, dist)) = (0..16)
            .map(|k| Vec2::from_angle(k as f32 * std::f32::consts::TAU / 16.0))
            .map(|d| Vec3::new(d.x, 0.0, d.y))
            .filter_map(|d| {
                let mut t = 0.3;
                while t < 5.0 {
                    if mine::solid(eye + d * t) {
                        return Some((d, t));
                    }
                    t += 0.05;
                }
                None
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
        else {
            continue;
        };
        // Камень начинается на `SKIN` дальше найденной точки: держатель заходит в него.
        let at = eye + d * (dist + mine::SKIN - 0.12);
        if hung.iter().any(|h| h.distance(at) < 2.0) {
            continue;
        }
        hung.push(at);
        let rot = Quat::from_axis_angle(d.cross(Vec3::Y).normalize(), 0.35) * Quat::from_rotation_arc(Vec3::NEG_Z, d);
        let power = TORCH[f.min(mine::FLOORS - 1)];
        commands
            .spawn((WallTorch { into: d, held: false }, Mesh3d(torch.clone()), MeshMaterial3d(smat.clone()), Transform::from_translation(at).with_rotation(rot).with_scale(Vec3::splat(1.5)), ChildOf(roots[f.min(mine::FLOORS - 1)])))
            .with_children(|t| {
                t.spawn((MineFlame(at.x * 3.1 + at.z), Mesh3d(flame.clone()), MeshMaterial3d(fire.clone()), NotShadowCaster));
                t.spawn((
                    TorchLight { phase: at.x * 3.1 + at.z },
                    MineLight { base: power },
                    PointLight { color: Color::srgb(1.0, 0.62, 0.28), intensity: power, range: TORCH_RANGE[0], shadow_maps_enabled: false, ..default() },
                    Transform::from_xyz(0.0, 0.9, 0.0),
                ));
            });
    }
    info!("шахта: руды {put} из {}, нет стены {no_wall}, у крепи {by_support}, загородили бы ход {narrow}", plan.ores.len());
    // Пещеры: слабый холодный свет под сводом, чтобы был виден размер.
    for c in &plan.caves {
        commands.spawn((
            MineLight { base: CAVE_LIGHT[mine::level_of(c.y).min(mine::FLOORS - 1)] },
            PointLight { color: Color::srgb(0.62, 0.78, 1.0), intensity: CAVE_LIGHT[mine::level_of(c.y).min(mine::FLOORS - 1)], range: 22.0, shadow_maps_enabled: false, ..default() },
            Transform::from_translation(*c + Vec3::Y * 5.5),
            Visibility::Inherited,
            ChildOf(state.root_at(c.y)),
        ));
        info!("пещера {c}");
    }
    // Серные зоны: тусклый жёлто-зелёный свет над ямой и в главной пещере.
    for z in &plan.sulfur {
        let f = mine::level_of(z.center.y);
        for (at, k) in [(z.center + Vec3::Y * 4.5, 0.6), (z.pit + Vec3::Y * 3.0, 0.8)] {
            let base = CAVE_LIGHT[f.min(mine::FLOORS - 1)] * k;
            commands.spawn((
                MineLight { base },
                PointLight { color: Color::srgb(0.78, 1.0, 0.42), intensity: base, range: 18.0, shadow_maps_enabled: false, ..default() },
                Transform::from_translation(at),
                Visibility::Inherited,
                ChildOf(state.root_at(at.y)),
            ));
        }
        info!("серная зона {} (этаж {})", z.center, f + 1);
    }
    // Зал лифта на каждом этаже: рама, настил вокруг ствола и люк (кроме нижнего), обшивка выше.
    let lc = super::layout::MINE;
    let frame = meshes.add(models::headframe((HEIGHT / models::VOX) as i32, false));
    let collar = meshes.add(models::collar(super::layout::SHAFT_HALF, super::layout::HOLE_HALF as f32 + 0.3));
    for (f, r) in roots.iter().enumerate().take(mine::LIFT_FLOORS) {
        let l = mine::level_y(f);
        let mut parts = vec![(frame.clone(), l - 0.1)];
        if f > 0 {
            let lining = models::shaft(l + HEIGHT - 0.25, mine::level_y(f - 1) - 0.25, super::layout::SHAFT_HALF);
            commands.spawn((Mesh3d(meshes.add(lining)), MeshMaterial3d(wood.clone()), Transform::from_xyz(lc.x, 0.0, lc.y), ChildOf(*r)));
        }
        if f + 1 < mine::LIFT_FLOORS {
            parts.push((collar.clone(), l - models::VOX + 0.04));
            super::spawn_hatch(&mut commands, &mut meshes, &smat, *r, l);
        }
        for (mesh, y) in parts {
            commands.spawn((Mesh3d(mesh), MeshMaterial3d(smat.clone()), Transform::from_xyz(lc.x, y, lc.y), ChildOf(*r)));
        }
    }
    // Рудные камни на суше ставит подгрузка по чанкам (`stream_surface_ores`), сюда — их корень.
    state.surface_root = commands.spawn((CampPiece, Transform::IDENTITY, Visibility::Inherited)).id();
    commands.insert_resource(state);
}

/// Брус крепи: толщина столба и балки, м.
const POST_W: f32 = 0.3;
const BEAM_W: f32 = 0.3;
/// Факел на столбе крепи: высота над полом, на сколько пластина держателя отстоит от оси
/// палки к столбу (с наклоном факела 0,35 рад) и на сколько она заходит в столб, м.
const TORCH_Y: f32 = 1.6;
const TORCH_PLATE: f32 = 0.058;
const TORCH_SINK: f32 = 0.03;
/// Над балкой крепи свод не выше стольких метров, иначе крепь ничего не держит.
const ROOF_GAP: f32 = 0.8;

/// Держит ли крепь свод: `at` — середина у пола, `side` — ось балки, `inner` — расстояние до
/// столбов, `walls` — до стен на 1,4 м, `low` — самая низкая точка свода над балкой, `height` —
/// от `at` до верха балки. Над балкой между столбами нет пустоты выше `ROOF_GAP`, оба конца
/// балки на её высоте в камне (с запасом в 25 см внутрь и 35 см наружу).
fn holds_roof(at: Vec3, side: Vec3, inner: (f32, f32), walls: (f32, f32), low: f32, height: f32) -> bool {
    let (left, right) = inner;
    let gap = (1..8u32)
        .map(|k| -left + (left + right) * k as f32 / 8.0)
        .map(|x| mine::ceiling(at + side * x + Vec3::Y * 0.4) - low)
        .fold(0.0f32, f32::max);
    if gap > ROOF_GAP {
        return false;
    }
    let beam = at + Vec3::Y * (height - BEAM_W * 0.5);
    let end_in_rock = |dir: Vec3, wall: f32| (0..=6).any(|k| mine::solid(beam + dir * (wall - 0.25 + k as f32 * 0.1)));
    end_in_rock(-side, walls.0) && end_in_rock(side, walls.1)
}

/// Коробка в меш: центр, три полуоси (уже повёрнутые), цвет.
fn push_box(b: &mut crate::nature::models::Builder, c: Vec3, ax: [Vec3; 3], rgb: [f32; 3]) {
    let corner = |s: [f32; 3]| c + ax[0] * s[0] + ax[1] * s[1] + ax[2] * s[2];
    let faces: [([f32; 3], [f32; 3], [f32; 3]); 6] = [
        ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
        ([-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
        ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]),
        ([0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        ([0.0, 0.0, -1.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]),
    ];
    let add = |a: [f32; 3], b2: [f32; 3]| [a[0] + b2[0], a[1] + b2[1], a[2] + b2[2]];
    let neg = |a: [f32; 3]| [-a[0], -a[1], -a[2]];
    for (n, u, v) in faces {
        let p = [
            corner(add(add(n, neg(u)), neg(v))),
            corner(add(add(n, u), neg(v))),
            corner(add(add(n, u), v)),
            corner(add(add(n, neg(u)), v)),
        ];
        let normal = ax[0].normalize() * n[0] + ax[1].normalize() * n[1] + ax[2].normalize() * n[2];
        let (p0, p1, p2, p3) = if (p[1] - p[0]).cross(p[2] - p[0]).dot(normal) >= 0.0 {
            (p[0], p[1], p[2], p[3])
        } else {
            (p[0], p[3], p[2], p[1])
        };
        b.flat(p0, p1, p2, rgb);
        b.flat(p0, p2, p3, rgb);
    }
}

/// Рельсы (2 нитки) и шпалы через 0,8 м по осям путей этажа, по полу объёма; отрезки — в `segs`.
fn rails_meshes(plan: &mine::Plan, floor: usize, segs: &mut Vec<(Vec3, Vec3)>) -> (Mesh, Mesh) {
    let mut iron = crate::nature::models::Builder::default();
    let mut wood = crate::nature::models::Builder::default();
    let white = [1.0, 1.0, 1.0];
    let g = |p: Vec3| p.with_y(mine::ground(p + Vec3::Y * 0.6) + 0.02);
    for line in plan.rails.iter().filter(|l| l.first().is_some_and(|p| mine::level_of(p.y) == floor)) {
        let pts: Vec<Vec3> = line.iter().map(|p| g(*p)).collect();
        segs.extend(pts.windows(2).map(|w| (w[0], w[1])));
        let mut carry = 0.4f32;
        for w in pts.windows(2) {
            let (a, b) = (w[0], w[1]);
            let len = a.distance(b);
            if len < 0.01 {
                continue;
            }
            let dir = (b - a) / len;
            let side = Vec3::new(-dir.z, 0.0, dir.x).normalize_or(Vec3::X);
            for k in [-0.45f32, 0.45] {
                let c = (a + b) * 0.5 + side * k + Vec3::Y * 0.13;
                push_box(&mut iron, c, [side * 0.04, Vec3::Y * 0.05, dir * (len * 0.5 + 0.03)], white);
            }
            let mut t = carry;
            while t < len {
                let p = a + dir * t;
                push_box(&mut wood, p + Vec3::Y * 0.04, [side * 0.7, Vec3::Y * 0.035, dir * 0.12], white);
                t += 0.8;
            }
            carry = t - len;
        }
        // Тупик пути: брус поперёк в конце.
        if let [.., a, b] = pts.as_slice() {
            let dir = (*b - *a).normalize_or(Vec3::X);
            let side = Vec3::new(-dir.z, 0.0, dir.x);
            push_box(&mut wood, *b + dir * 0.15 + Vec3::Y * 0.2, [side * 0.75, Vec3::Y * 0.15, dir * 0.15], white);
        }
    }
    (iron.build(), wood.build())
}

/// Кристаллы на рудных выступах (свой SystemParam `Crystals` — поэтому отдельной системой).
fn dress_ores(
    mut commands: Commands,
    assets: Option<Res<NuggetAssets>>,
    mut cr: crate::crystal::Crystals,
    q: Query<NewOre, Added<OreRock>>,
) {
    for (e, o, surface, sea, spots) in &q {
        let env = || if surface { crate::crystal::Env::Outdoor } else { crate::crystal::Env::Mine };
        let h = hash(IVec2::new(o.idx as i32, 3), 5);
        // Камень суши: кристаллы торчат из верхних глыб (свои модели витрины или призмы минерала).
        if let Some(OreSpots(list)) = spots {
            let own = assets.as_ref().is_some_and(|a| a.showcase.contains(&o.mineral));
            let kind = crystal_kind(o.mineral).or(own.then(|| gem_kind(o.mineral)));
            // Выступ шахты меньше камня суши по меркам мира: кристаллы мельче, чтобы торчали из глыб, а не накрывали их.
            let ks = if surface { 1.0 } else { 0.45 };
            for (k, (p, rot)) in list.iter().enumerate() {
                let k = k as u32;
                let tf = Transform::from_translation(*p).with_rotation(*rot * Quat::from_rotation_y(k as f32 * 2.1));
                if let Some(kind) = kind {
                    let c = cr.spawn_ex(kind, h + k * 7, tf.with_scale(Vec3::splat(if k == 0 { 0.8 } else { 0.6 } * ks)), env(), false, false, None);
                    cr.commands.entity(c).insert(ChildOf(e));
                } else if let Some(a) = assets.as_ref()
                    && let (Some(variants), Some(mat)) = (a.node.get(&o.mineral), a.crystal.get(&o.mineral))
                {
                    let (mesh, sparks) = &variants[(h + k) as usize % variants.len()];
                    commands.entity(e).with_children(|c| {
                        c.spawn((Mesh3d(mesh.clone()), MeshMaterial3d(mat.clone()), tf.with_scale(Vec3::splat(if k == 0 { 0.75 } else { 0.55 } * ks))))
                            .with_children(|n| spawn_twinkles(n, a.as_ref(), sparks, h + k, 0.06));
                    });
                }
            }
            if !surface {
                // Под землёй: слабая цветная лампа, иначе руду в темноте не заметить.
                let c = o.mineral.color();
                commands.entity(e).with_child((
                    MineLight { base: 700.0 },
                    PointLight { color: Color::srgb(c[0], c[1], c[2]), intensity: 700.0, range: 2.8, shadow_maps_enabled: false, ..default() },
                    Transform::from_xyz(0.0, 0.6, 0.0),
                ));
            }
            continue;
        }
        let light_c = {
            let c = o.mineral.color();
            Color::srgb(c[0], c[1], c[2])
        };
        // В туннелях на выступе — кристалл самого минерала (своя друза витрины, если есть).
        let own = sea && assets.as_ref().is_some_and(|a| a.showcase.contains(&o.mineral));
        if let Some(kind) = crystal_kind(o.mineral).or(own.then(|| gem_kind(o.mineral))) {
            // Бугор с друзой или жила из 3 мелких кристаллов (как в витрине, вариант 0 и 2).
            let mut kids = Vec::new();
            if h % 3 == 2 {
                for k in 0..3u32 {
                    let off = Vec3::new((k as f32 - 1.0) * 0.16, 0.2, (k as f32 - 1.0) * 0.07);
                    let tf = Transform::from_translation(off).with_rotation(Quat::from_rotation_x((k as f32 - 1.0) * 0.3)).with_scale(Vec3::splat(0.6));
                    kids.push(cr.spawn_ex(kind, h + k * 7, tf, env(), false, false, None));
                }
            } else {
                let tf = Transform::from_xyz(0.0, 0.24, 0.0).with_rotation(Quat::from_rotation_x(0.25)).with_scale(Vec3::splat(1.1));
                kids.push(cr.spawn_ex(kind, h, tf, env(), false, false, None));
            }
            for k in kids {
                cr.commands.entity(k).insert(ChildOf(e));
            }
        } else if (o.mineral == Mineral::Pyrite || sea)
            && let Some(a) = assets.as_ref()
            && let (Some(variants), Some(mat)) = (a.node.get(&o.mineral), a.crystal.get(&o.mineral))
        {
            let (mesh, sparks) = &variants[h as usize % variants.len()];
            commands.entity(e).with_children(|c| {
                c.spawn((
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(mat.clone()),
                    Transform::from_xyz(0.0, 0.12, 0.0).with_rotation(Quat::from_rotation_y((h % 628) as f32 / 100.0)).with_scale(Vec3::splat(0.8)),
                ))
                .with_children(|n| spawn_twinkles(n, a.as_ref(), sparks, h, 0.06));
            });
        }
        if surface {
            continue;
        }
        // Слабая цветная лампа выступа: кристалл (или жила угля и металла) подсвечивает камень
        // вокруг — иначе руду без кристаллов в темноте не заметить.
        commands.entity(e).with_child((
            MineLight { base: 700.0 },
            PointLight { color: light_c, intensity: 700.0, range: 2.8, shadow_maps_enabled: false, ..default() },
            Transform::from_xyz(0.0, 0.6, 0.0),
        ));
    }
}

/// Искры у точек `at` (оси модели), со сдвигом по времени, чтобы вспыхивали вразнобой.
fn spawn_twinkles(c: &mut ChildSpawnerCommands, a: &NuggetAssets, at: &[Vec3], h: u32, size: f32) {
    for (k, p) in at.iter().enumerate() {
        let j = ((h >> (k * 4)) % 16) as f32 / 16.0;
        // Чуть в сторону от кончика (не на одной линии).
        let side = Vec3::new((j - 0.5) * 0.06, (j * 7.0).fract() * 0.03, ((j * 3.0).fract() - 0.5) * 0.06);
        c.spawn((
            Twinkle { base: *p + side, phase: k as f32 * 0.71 + j * 2.3, period: 1.6 + j * 1.3, size },
            Mesh3d(a.star.clone()),
            MeshMaterial3d(a.star_mat.clone()),
            Transform::from_translation(*p + side).with_scale(Vec3::ZERO),
            NotShadowCaster,
        ));
    }
}

/// Звёздочка «+» в плоскости XY: две тонкие планки и ромбик в середине.
fn star_mesh() -> Mesh {
    let mut b = crate::nature::models::Builder::default();
    let w = [1.0, 1.0, 1.0];
    let quad = |b: &mut crate::nature::models::Builder, x: f32, y: f32| {
        let (p0, p1, p2, p3) = (Vec3::new(-x, -y, 0.0), Vec3::new(x, -y, 0.0), Vec3::new(x, y, 0.0), Vec3::new(-x, y, 0.0));
        b.flat(p0, p1, p2, w);
        b.flat(p0, p2, p3, w);
    };
    quad(&mut b, 0.5, 0.09);
    quad(&mut b, 0.09, 0.5);
    let d = 0.2;
    b.flat(Vec3::new(-d, 0.0, 0.0), Vec3::new(0.0, -d, 0.0), Vec3::new(d, 0.0, 0.0), w);
    b.flat(Vec3::new(-d, 0.0, 0.0), Vec3::new(d, 0.0, 0.0), Vec3::new(0.0, d, 0.0), w);
    b.build()
}

/// Цикл искры: вспышка (рост и спад), мерцание, подъём на 6 см, потом пауза.
/// Лицом к камере в мировых осях, хотя искра — дочерняя повёрнутого узла.
/// Дальше этого искр на кристаллах нет, м.
const TWINKLE_FAR: f32 = 40.0;

fn twinkles(
    time: Res<Time>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    parents: Query<&GlobalTransform, Without<Twinkle>>,
    mut q: Query<(&Twinkle, &ChildOf, &ViewVisibility, &mut Transform)>,
) {
    let Ok(cam) = camera.single() else {
        return;
    };
    let now = time.elapsed_secs();
    let face = cam.compute_transform().rotation;
    for (s, parent, seen, mut tf) in &mut q {
        if !seen.get() {
            continue;
        }
        let Ok(pg) = parents.get(parent.parent()) else {
            continue;
        };
        // Искры шахты с поверхности не видны, а далёкие — меньше пикселя: гаснут и не двигаются.
        let at = pg.translation();
        if at.distance_squared(cam.translation()) > TWINKLE_FAR * TWINKLE_FAR || (at.y < mine::MINE_TOP) != (cam.translation().y < mine::MINE_TOP) {
            if tf.scale != Vec3::ZERO {
                tf.scale = Vec3::ZERO;
            }
            continue;
        }
        let (pscale, prot, _) = pg.to_scale_rotation_translation();
        let life = 0.9;
        let t = (now + s.phase).rem_euclid(s.period);
        if t > life {
            if tf.scale != Vec3::ZERO {
                tf.scale = Vec3::ZERO;
            }
            continue;
        }
        let k = t / life;
        let pop = (k * std::f32::consts::PI).sin();
        let twinkle = 0.7 + 0.3 * (t * 26.0 + s.phase).sin();
        tf.translation = s.base + Vec3::Y * (k * 0.06 / pscale.y.max(0.01));
        tf.rotation = prot.inverse() * face * Quat::from_rotation_z(t * 1.4);
        tf.scale = Vec3::splat(s.size * pop * twinkle) / pscale.max(Vec3::splat(0.01));
    }
}

/// Лампа шахтёра: короткий резкий свет от игрока, только под землёй.
#[derive(Component)]
struct MinerLamp;

fn miner_lamp(
    mut commands: Commands,
    camera: Query<(Entity, &GlobalTransform), With<PlayerCamera>>,
    mut lamp: Query<&mut PointLight, With<MinerLamp>>,
) {
    let Ok((cam, tf)) = camera.single() else {
        return;
    };
    let u = dark_blend(tf.translation());
    match lamp.single_mut() {
        // Глубже фонарь слабее.
        Ok(mut l) => {
            l.intensity = 60_000.0 * u * (1.0 - 0.2 * depth(tf.translation().y));
            // На поверхности фонарь не горит, а его тени всё равно стоили шести проходов по миру за кадр.
            let shadows = u > 0.0;
            if l.shadow_maps_enabled != shadows {
                l.shadow_maps_enabled = shadows;
            }
        }
        Err(_) => {
            commands.entity(cam).with_children(|c| {
                c.spawn((
                    MinerLamp,
                    PointLight {
                        // Тёплый налобный фонарь с коротким лучом (промпт: warm, short range).
                        color: Color::srgb(1.0, 0.86, 0.66),
                        intensity: 0.0,
                        range: 9.0,
                        radius: 0.0,
                        // Жёсткие тени от лампы: за выступами глыб — чёрные провалы.
                        shadow_maps_enabled: true,
                        ..default()
                    },
                    // Сбоку и выше глаз: тени ложатся заметно, а не прячутся за предметами.
                    Transform::from_xyz(0.45, 0.35, 0.05),
                ));
            });
        }
    }
}

/// Пересобрать грязные куски стен.
fn remesh_now(commands: &mut Commands, meshes: &mut Assets<Mesh>, state: &mut MineState) {
    let dirty: Vec<IVec3> = state.dirty.drain().collect();
    for (c, [shell, slabs, shell_s, slabs_s]) in crate::par::map(dirty, |c| (c, mine::chunk_mesh(c))) {
        // Слой кусков — один этаж (см. `mine::GAP`).
        let floor = mine::level_of(mine::Y_LO + (c.y * mine::CHUNK) as f32 + 1.0);
        let root = state.rock[floor];
        let (bm, sm, bs, ss) = (state.back_mat[floor].clone(), state.slab_mat[floor].clone(), state.back_sulfur[floor].clone(), state.slab_sulfur[floor].clone());
        for (mesh, map, mat) in [(shell, &mut state.chunks, bm), (slabs, &mut state.slabs, sm), (shell_s, &mut state.chunks_sulfur, bs), (slabs_s, &mut state.slabs_sulfur, ss)] {
            match (mesh, map.get(&c).copied()) {
                (Some(m), Some(e)) => {
                    commands.entity(e).insert(Mesh3d(meshes.add(m)));
                }
                (Some(m), None) => {
                    let e = commands.spawn((MineChunk, Mesh3d(meshes.add(m)), MeshMaterial3d(mat), ChildOf(root))).id();
                    map.insert(c, e);
                }
                (None, Some(e)) => {
                    commands.entity(e).despawn();
                    map.remove(&c);
                }
                (None, None) => {}
            }
        }
    }
}

fn remesh(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, state: Option<ResMut<MineState>>) {
    if let Some(mut state) = state {
        // Яма с поверхности открылась в шахту: верх объёма над ней теперь воздух.
        let opened = mine::take_open_chunks();
        state.dirty.extend(opened);
        if state.dirty.is_empty() {
            return;
        }
        remesh_now(&mut commands, &mut meshes, &mut state);
    }
}

/// Держит ли крепь (из плана или поставленная игроком) потолок в точке.
fn supported(state: &MineState, placed: &[Vec3], p: Vec3) -> bool {
    // Зал у лифта держит рама лифта: обвал там засыпал клетку.
    if (p.xz() - super::layout::MINE).length() < LIFT_HALL {
        return true;
    }
    // Удар по стене готового хода или пещеры: свод держится, трещит только прорытое вглубь.
    if state.tunnels.iter().any(|t| mine::tunnel_sdf(p, t) < NATURAL_HOLD) {
        return true;
    }
    let near = |s: &Vec3| (s.xz() - p.xz()).length() <= mine::SUPPORT_REACH && (s.y - p.y).abs() < 5.0;
    state.natural_supports.iter().any(near) || placed.iter().any(near)
}

/// Молот пробил ход: если ближайшая крепь дальше 3 м и в инвентаре есть крепь — ставим её
/// поперёк хода на пол выемки.
fn auto_support(
    mut dug: MessageReader<HammerDug>,
    state: Option<Res<MineState>>,
    placed: Query<(&crate::craft::Placed, &Transform)>,
    mut inv: ResMut<crate::inventory::Inventory>,
    mut spawn: MessageWriter<crate::craft::SpawnPlaced>,
    mut notice: ResMut<Notice>,
) {
    let Some(state) = state else {
        dug.clear();
        return;
    };
    let mut supports = placed_supports(&placed);
    for d in dug.read() {
        let at = d.floor + d.dir * 0.6;
        let near = |s: &Vec3| (s.xz() - at.xz()).length() < AUTO_SUPPORT_STEP && (s.y - at.y).abs() < 3.0;
        if (at.xz() - super::layout::MINE).length() < LIFT_HALL || state.natural_supports.iter().any(near) || supports.iter().any(near) {
            continue;
        }
        let Some(slot) = inv.slots.iter().position(|s| s.is_some_and(|s| s.item == Item::Support)) else {
            notice.0 = Some("Нет крепи в инвентаре: молот ставит её сам каждые 3 м".into());
            continue;
        };
        inv.use_one(slot);
        let floor = mine::ground(at + Vec3::Y * 1.2);
        let at = Vec3::new(at.x, floor - 0.06, at.z);
        spawn.write(crate::craft::SpawnPlaced { item: Item::Support, at, yaw: d.dir.x.atan2(d.dir.z), store: None });
        supports.push(at);
        notice.0 = Some("Туннель стабилизирован".into());
    }
}

fn placed_supports(q: &Query<(&crate::craft::Placed, &Transform)>) -> Vec<Vec3> {
    q.iter()
        .filter(|(p, tf)| p.item == Item::Support && tf.translation.y < MINE_TOP)
        .map(|(_, tf)| tf.translation)
        .collect()
}

fn apply_pending(
    mut commands: Commands,
    pending: Option<Res<PendingMine>>,
    state: Option<ResMut<MineState>>,
    ores: Query<(Entity, &OreRock, &Solid, &Transform)>,
    mut obstacles: ResMut<Obstacles>,
    mut opened: MessageWriter<VeinOpened>,
) {
    let (Some(p), Some(mut state)) = (pending, state) else {
        return;
    };
    let gone: HashSet<u32> = p.ore_gone.iter().copied().collect();
    let state = &mut *state;
    // Выбитые рудные камни суши: не появятся и при подгрузке их чанков.
    state.surface_gone.extend(p.ore_gone.iter().copied().filter(|i| *i >= SURFACE_BASE));
    // Выбитые точки жил больше не появятся (место — далеко внизу, чужим выступам не мешает).
    for i in &p.ore_gone {
        if let Some(k) = i.checked_sub(VEIN_BASE).filter(|k| (*k as usize) < state.veins.len()) {
            state.vein_open.insert(k, Vec3::NEG_Y * 1000.0);
        }
    }
    for &(at, r, fill) in &p.ops {
        let chunks = if fill { mine::fill(at, r) } else { mine::dig(at, r).1 };
        state.dirty.extend(chunks);
        state.ops.push((at, r, fill));
        if !fill {
            opened.write_batch(open_veins(&state.veins, &mut state.vein_open, at, r));
        }
    }
    for (e, o, sd, tf) in &ores {
        if gone.contains(&o.idx) {
            if let Some(id) = sd.obstacle {
                obstacles.remove(id, tf.translation.xz());
            }
            commands.entity(e).despawn();
        } else if (EXTRA_BASE..SURFACE_BASE).contains(&o.idx) && ore_loose(tf) {
            // Старый мир: стену за новым выступом выкопали раньше, чем он появился.
            commands.entity(e).insert(FallingOre { speed: 0.0, from: tf.translation.y });
        }
    }
    commands.remove_resource::<PendingMine>();
}

/// Мультиплеер: раскопка или обвал другого игрока (как при загрузке, но сразу).
pub fn remote_op(world: &mut World, at: Vec3, r: f32, fill: bool) {
    let Some(mut state) = world.get_resource_mut::<MineState>() else {
        return;
    };
    let state = &mut *state;
    let chunks = if fill { mine::fill(at, r) } else { mine::dig(at, r).1 };
    state.dirty.extend(chunks);
    state.ops.push((at, r, fill));
    let opened = if fill { Vec::new() } else { open_veins(&state.veins, &mut state.vein_open, at, r) };
    for o in opened {
        world.write_message(o);
    }
}

/// Мультиплеер: рудный камень выбит другим игроком (кристалл достался ему).
pub fn remote_ore_gone(world: &mut World, idx: u32) {
    let Some(mut state) = world.get_resource_mut::<MineState>() else {
        return;
    };
    if idx >= SURFACE_BASE {
        state.surface_gone.insert(idx);
    }
    if let Some(k) = idx.checked_sub(VEIN_BASE).filter(|k| (*k as usize) < state.veins.len()) {
        state.vein_open.insert(k, Vec3::NEG_Y * 1000.0);
    }
    let hit: Vec<(Entity, Option<u32>, Vec2)> = world
        .query::<(Entity, &OreRock, Option<&Solid>, &Transform)>()
        .iter(world)
        .filter(|(_, o, _, _)| o.idx == idx)
        .map(|(e, _, sd, tf)| (e, sd.and_then(|s| s.obstacle), tf.translation.xz()))
        .collect();
    for (e, obstacle, at) in hit {
        if let Some(id) = obstacle {
            world.resource_mut::<Obstacles>().remove(id, at);
        }
        if let Ok(ent) = world.get_entity_mut(e) {
            ent.despawn();
        }
    }
}

/// Ставит выступы открытых точек жил (кристаллы на них — `dress_ores`, как у обычных).
fn spawn_veins(
    mut commands: Commands,
    mut opened: MessageReader<VeinOpened>,
    state: Option<Res<MineState>>,
    mut meshes: ResMut<Assets<Mesh>>,
    kit: Option<Res<crate::nature::NatureKit>>,
    mut obstacles: ResMut<Obstacles>,
) {
    let Some(state) = state else {
        opened.clear();
        return;
    };
    for o in opened.read() {
        // Сообщение от прошлого мира: такой точки уже нет.
        let Some(v) = state.veins.get(o.idx as usize).filter(|_| state.vein_open.contains_key(&o.idx)) else {
            continue;
        };
        let mat = kit.as_ref().map(|k| k.rock_material()).unwrap_or_default();
        let tf = Transform::from_translation(o.wall).with_rotation(o.rot).with_scale(Vec3::splat(v.scale * ORE_SCALE));
        let e = spawn_ore(&mut commands, &mut meshes, &mut obstacles, state.root_at(o.wall.y), VEIN_BASE + o.idx, v.mineral, mat, mine::level_of(o.wall.y), tf);
        // После загрузки: камень за выступом выкопали позже.
        if ore_loose(&tf) {
            commands.entity(e).insert(FallingOre { speed: 0.0, from: tf.translation.y });
        }
    }
}

/// Коллизия глыбы: охват по осям мира с учётом масштаба и поворота, плюс немного на тело игрока.
fn ore_collision(obstacles: &mut Obstacles, id: u32, tf: &Transform) {
    let s = tf.scale.x;
    let m = Mat3::from_quat(tf.rotation);
    let local = Vec3::new(0.25, 0.22, 0.23) * s;
    let r = m.x_axis.abs() * local.x + m.y_axis.abs() * local.y + m.z_axis.abs() * local.z;
    // Не больше самой длинной полуоси: у повёрнутого камня охват выходит с запасом.
    let r = r.min(Vec3::splat(0.25 * s)) + Vec3::new(ORE_BODY, 0.0, ORE_BODY);
    let at = Transform::from_translation(tf.translation + tf.rotation * Vec3::Y * 0.1 * s);
    crate::nature::add_part(obstacles, id, &at, &(Vec3::ZERO, r, Quat::IDENTITY));
}

/// Запас на тело игрока вокруг рудного камня, м.
const ORE_BODY: f32 = 0.18;

/// Где на рудном камне суши торчат кристаллы: точка и поворот в осях камня.
#[derive(Component, Clone)]
struct OreSpots(Vec<(Vec3, Quat)>);

/// Полуширина рудного камня суши в осях сущности (масштаб сущности 2,4–3,2).
const SURFACE_ROCK: f32 = 0.3;

/// Рудный камень суши (просьба 2026-12-04): точно такая же куча угловатых глыб, как большие
/// камни на поверхности (`nature::rocks`, тот же материал), с пятнами цвета минерала на части
/// глыб и кристаллами, торчащими из верхних глыб наружу.
#[allow(clippy::too_many_arguments)]
fn spawn_surface_ore(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    obstacles: &mut Obstacles,
    root: Entity,
    idx: u32,
    mineral: Mineral,
    mat: Handle<StandardMaterial>,
    tf: Transform,
    black: bool,
) -> Entity {
    let color = if black { crate::nature::models::RockColor::Black } else { crate::nature::models::RockColor::Gray };
    let (mesh, spots) = ore_heap(idx, mineral, color, 1.0, SURFACE_ROCK);
    let radii = Vec3::new(0.3, 0.22, 0.3) * tf.scale.x;
    let id = obstacles.add_boulders(&[]);
    surface_ore_collision(obstacles, id, &tf);
    commands
        .spawn((
            OreRock { idx, mineral },
            crate::nature::OreOutcrop,
            OreSpots(spots),
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(mat),
            tf,
            Solid {
                kind: Kind::Rock,
                body: Body::Ellipsoid { radii, parts: Default::default() },
                obstacle: Some(id),
                hp: 5.0,
                max_hp: 5.0,
                color: 1,
            },
            ChildOf(root),
        ))
        .id()
}

/// Куча глыб рудного камня (как камни поверхности) радиусом `radius`, основание на y = 0,
/// часть глыб в цвете минерала, `shade` затемняет (этажи шахты). Возвращает и места кристаллов.
fn ore_heap(idx: u32, mineral: Mineral, color: crate::nature::models::RockColor, shade: f32, radius: f32) -> (Mesh, Vec<(Vec3, Quat)>) {
    use crate::nature::rocks;
    let mut rng = Rng::new(0x0E5C_0CC5 ^ (idx ^ crate::world::terrain::world_seed()) as u64);
    let mut rock = rocks::chunk_rock(&mut rng, color, false);
    let c = mineral.color();
    for (i, ch) in rock.chunks.iter_mut().enumerate() {
        if i % 2 == 1 {
            ch.tint = Some(c);
        }
    }
    let (lo, hi) = rock.chunks.iter().fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(l, h), ch| {
        let r = ch.half.max_element();
        (l.min(ch.center - r), h.max(ch.center + r))
    });
    let k = radius / ((hi.x - lo.x).max(hi.z - lo.z) * 0.5).max(0.1);
    let mesh = rocks::mesh(&rock, rock.full_mask()).scaled_by(Vec3::splat(k));
    // Кристаллы: на самых высоких глыбах, разнесённых друг от друга, смотрят наружу и вверх.
    let mut order: Vec<usize> = (0..rock.chunks.len()).collect();
    order.sort_by(|a, b| {
        let t = |i: usize| rock.chunks[i].center.y + rock.chunks[i].half.y;
        t(*b).total_cmp(&t(*a))
    });
    let mut spots: Vec<(Vec3, Quat)> = Vec::new();
    for i in order {
        let ch = &rock.chunks[i];
        let p = (ch.center + Vec3::Y * ch.half.y * 0.75) * k;
        if spots.iter().any(|(q, _)| q.xz().distance(p.xz()) < radius * 0.55) {
            continue;
        }
        let out = ch.center.with_y(0.0).normalize_or(Vec3::X);
        let dir = (out * if spots.is_empty() { 0.3 } else { 0.9 } + Vec3::Y).normalize();
        spots.push((p, Quat::from_rotation_arc(Vec3::Y, dir)));
        if spots.len() >= 2 + (idx % 3) as usize {
            break;
        }
    }
    let mut mesh = mesh;
    if shade < 1.0 {
        // Цвет вершин линейный: тень sRGB `shade` ≈ shade^2.2.
        let k = shade.powf(2.2);
        if let Some(bevy::mesh::VertexAttributeValues::Float32x4(cols)) = mesh.attribute_mut(Mesh::ATTRIBUTE_COLOR) {
            for c in cols.iter_mut() {
                // Глыбы руды темнеют меньше: жилу видно и на нижних этажах.
                let ore = (c[0] - c[2]).abs() + (c[1] - c[2]).abs() > 0.08;
                let k = if ore { k.sqrt() } else { k };
                c[0] *= k;
                c[1] *= k;
                c[2] *= k;
            }
        }
    }
    (mesh, spots)
}

/// Коллизия рудного камня суши: невысокий купол по размеру кучи глыб.
fn surface_ore_collision(obstacles: &mut Obstacles, id: u32, tf: &Transform) {
    let s = tf.scale.x;
    let r = Vec3::new(SURFACE_ROCK, 0.2, SURFACE_ROCK) * s + Vec3::new(ORE_BODY, 0.0, ORE_BODY);
    let at = Transform::from_translation(tf.translation + Vec3::Y * 0.14 * s);
    crate::nature::add_part(obstacles, id, &at, &(Vec3::ZERO, r, Quat::IDENTITY));
}

/// Рудный выступ на стене: камень, столкновение, прочность.
#[allow(clippy::too_many_arguments)]
pub(super) fn spawn_ore(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    obstacles: &mut Obstacles,
    root: Entity,
    idx: u32,
    mineral: Mineral,
    mat: Handle<StandardMaterial>,
    floor: usize,
    tf: Transform,
) -> Entity {
    // Та же куча глыб, что у камней поверхности (задание 2026-12-08: не серые плиты), с кристаллами
    // в верхних глыбах (`OreSpots`, `dress_ores`); на нижних этажах темнее.
    let shade = if floor == 0 { 0.82 } else { ROCK_SHADE[floor.min(mine::FLOORS - 1)] };
    let color = if floor >= 4 { crate::nature::models::RockColor::Basalt } else { crate::nature::models::RockColor::Gray };
    let (heap, spots) = ore_heap(idx, mineral, color, shade, 0.34);
    let mesh = meshes.add(heap);
    let radii = Vec3::new(0.24, 0.2, 0.22) * tf.scale.x;
    let id = obstacles.add_boulders(&[]);
    ore_collision(obstacles, id, &tf);
    commands
        .spawn((
            OreRock { idx, mineral },
            crate::nature::OreOutcrop,
            OreSpots(spots),
            Mesh3d(mesh.clone()),
            MeshMaterial3d(mat.clone()),
            tf,
            Solid {
                kind: Kind::Rock,
                body: Body::Ellipsoid { radii, parts: Default::default() },
                obstacle: Some(id),
                hp: 4.0,
                max_hp: 4.0,
                color: 1,
            },
            ChildOf(root),
        ))
        // Вторая половина глыбы смотрит в стену: основание не висит на неровном камне.
        .with_child((Mesh3d(mesh), MeshMaterial3d(mat), Transform::from_rotation(Quat::from_rotation_x(std::f32::consts::PI)).with_scale(Vec3::new(0.94, 0.5, 0.94))))
        .id()
}

type PlayerTf<'w, 's> = Query<'w, 's, &'static Transform, (With<Player>, Without<OreRock>)>;
type OreQuery<'w, 's> = Query<'w, 's, (Entity, &'static Transform), (With<OreRock>, Without<FallingOre>)>;

/// Рудный камень без опоры падает.
#[derive(Component)]
struct FallingOre {
    speed: f32,
    from: f32,
}

const ORE_GRAVITY: f32 = 18.0;
/// Упал с такой высоты (м) и выше — разбивается и даёт кристалл.
const ORE_BREAK: f32 = 1.5;

/// Шаг падения: (новая высота, скорость, долетел).
fn fall_step(y: f32, speed: f32, ground: f32, dt: f32) -> (f32, f32, bool) {
    let speed = speed + ORE_GRAVITY * dt;
    let y = y - speed * dt;
    if y <= ground { (ground, 0.0, true) } else { (y, speed, false) }
}

/// Падение рудных камней: летят вниз, на лету встают ровно; с высоты разбиваются о пол.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn fall_ores(
    mut commands: Commands,
    time: Res<Time>,
    mut q: Query<(Entity, &mut FallingOre, &mut Transform, Option<&Solid>)>,
    mut obstacles: ResMut<Obstacles>,
    mut debris: ResMut<crate::mining::debris::DebrisAssets>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut broken: MessageWriter<ChunkBroken>,
) {
    let dt = time.delta_secs().min(1.0 / 30.0);
    for (e, mut f, mut tf, sd) in &mut q {
        let (yaw, _, _) = tf.rotation.to_euler(EulerRot::YXZ);
        let up = Quat::from_rotation_y(yaw);
        tf.rotation = tf.rotation.slerp(up, 1.0 - (-6.0 * dt).exp());
        let ground = mine::ground(tf.translation + Vec3::Y * 0.6) - 0.05;
        let (y, speed, landed) = fall_step(tf.translation.y, f.speed, ground, dt);
        tf.translation.y = y;
        f.speed = speed;
        if !landed {
            continue;
        }
        tf.rotation = up;
        commands.entity(e).remove::<FallingOre>();
        let height = f.from - y;
        if height > 0.3 {
            crate::sound::play_at(crate::sound::SfxId::LedgeFall, tf.translation);
        }
        let smash = height >= ORE_BREAK && sd.is_some();
        if let Some(id) = sd.and_then(|s| s.obstacle) {
            obstacles.remove(id, tf.translation.xz());
            if !smash {
                // Камень встал ровно на новом месте: коллизия заново.
                ore_collision(&mut obstacles, id, &tf);
            }
        }
        if height > 0.3 {
            let mut rng = crate::mining::debris::Rng(0x0FA1_1000 ^ (time.elapsed_secs() * 1000.0) as u64);
            debris.burst(
                &mut commands,
                &mut materials,
                &mut rng,
                crate::mining::debris::Burst {
                    at: tf.translation + Vec3::Y * 0.15,
                    spread: Vec3::splat(0.2),
                    count: if smash { 22 } else { 6 },
                    colors: vec![[0.62, 0.62, 0.66], [0.48, 0.48, 0.52], [0.74, 0.72, 0.70]],
                    size: (0.06, 0.18),
                    speed: 3.0,
                    up: 2.5,
                    push: Vec3::ZERO,
                    life: 2.0,
                },
            );
        }
        if smash {
            // Кристалл роняет `ore_drops`, как из выбитого киркой.
            commands.entity(e).remove::<Solid>();
            broken.write(ChunkBroken { owner: e, at: tf.translation + Vec3::Y * 0.2, ore: true, lucky: false });
        }
    }
}

/// Удар киркой по камню шахты: вынуть шар, дать камень, пыль. Без крепи рядом — потолок трещит.
#[allow(clippy::too_many_arguments)]
fn apply_digs(
    mut commands: Commands,
    time: Res<Time>,
    mut digs: MessageReader<MineDig>,
    state: Option<ResMut<MineState>>,
    placed: Query<(&crate::craft::Placed, &Transform)>,
    mut debris: ResMut<crate::mining::debris::DebrisAssets>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut gain: MessageWriter<Gain>,
    mut used: MessageWriter<crate::inventory::ToolUsed>,
    mut notice: ResMut<Notice>,
    (ores, player, mut hammer_dug, mut opened): (OreQuery, PlayerTf, MessageWriter<HammerDug>, MessageWriter<VeinOpened>),
) {
    let Some(mut state) = state else {
        digs.clear();
        return;
    };
    let supports = placed_supports(&placed);
    let mut rng = crate::mining::debris::Rng(0x51ED_2701 ^ (time.elapsed_secs() * 1000.0) as u64);
    for d in digs.read() {
        // Шар чуть дальше точки попадания: выемка идёт вглубь камня, а не к лицу.
        let mut center = d.at + d.dir * (DIG_R * 0.45);
        // Вниз за удар не глубже 0,85 м ниже ног: из такой ямки можно выпрыгнуть
        // (прыжок ~1,2 м). Раньше яма выходила ~1,4 м, и игрок в ней застревал.
        let mut shallow = false;
        if let Ok(ptf) = player.single() {
            let lowest = ptf.translation.y - 0.85 + DIG_R;
            if center.y < lowest {
                center.y = lowest;
                shallow = true;
            }
        }
        let mut vein_at = (center, DIG_R);
        let (got, chunks) = if d.big {
            // Молот: ход 3×3 вперёд, пол — на уровне ног (не вниз и не вверх).
            let f = d.dir.with_y(0.0).normalize_or(Vec3::NEG_Z);
            // Пол хода = пол под игроком (плотность там −SKIN): ход не лезет ни вверх, ни вниз.
            let feet = player.single().map_or(d.at.y - 1.6, |p| mine::ground(p.translation + Vec3::Y * 0.5));
            let c = d.at.with_y(feet - mine::SKIN) + f * 0.8;
            center = c + Vec3::Y * 1.6;
            let (got, chunks) = mine::dig(c, -HAMMER_R);
            vein_at = (c, -HAMMER_R);
            if got > 0.0 {
                state.ops.push((c, -HAMMER_R, false));
                hammer_dug.write(HammerDug { floor: c.with_y(feet) - f * 0.6, dir: f });
            }
            (got, chunks)
        } else {
            mine::dig(center, DIG_R)
        };
        debris.sparks(&mut commands, &mut materials, &mut rng, d.at, -d.dir, 3);
        if got <= 0.0 {
            notice.0 = Some(if shallow { "Глубже отсюда не копнуть: отойди и копай впереди" } else { "Дальше коренная порода" }.into());
            continue;
        }
        state.dirty.extend(chunks);
        if !d.big {
            state.ops.push((center, DIG_R, false));
        }
        {
            let state = &mut *state;
            let fresh = open_veins(&state.veins, &mut state.vein_open, vein_at.0, vein_at.1);
            // Первая точка жилы — сказать, что нашли.
            let of = |i: u32| state.veins[i as usize];
            let found = fresh.iter().map(|o| of(o.idx)).find(|v| {
                let seen = state.vein_open.keys().filter(|k| of(**k).vein == v.vein).count();
                seen == fresh.iter().filter(|o| of(o.idx).vein == v.vein).count()
            });
            if let Some(v) = found {
                notice.0 = Some(format!("Жила: {}", v.mineral.name()));
            }
            opened.write_batch(fresh);
        }
        // Рудные камни рядом: если под ними выкопали пол — падают (`fall_ores`).
        for (e, tf) in &ores {
            if tf.translation.distance(center) > 3.5 {
                continue;
            }
            if ore_loose(tf) {
                commands.entity(e).insert(FallingOre { speed: 0.0, from: tf.translation.y });
            }
        }
        used.write(crate::inventory::ToolUsed { tool: crate::inventory::Tool::Pickaxe });
        state.stone_bank += got * 0.6;
        let n = state.stone_bank.floor();
        if n >= 1.0 {
            state.stone_bank -= n;
            gain.write(Gain { item: Item::Stone, count: (n as u32).min(3) + u32::from(d.lucky), at: d.at, wear: 0, mods: None });
        }
        debris.burst(
            &mut commands,
            &mut materials,
            &mut rng,
            crate::mining::debris::Burst {
                at: d.at - d.dir * 0.1,
                spread: Vec3::splat(0.25),
                count: 10,
                colors: vec![[0.62, 0.62, 0.66], [0.48, 0.48, 0.52], [0.74, 0.72, 0.70]],
                size: (0.06, 0.16),
                speed: 2.2,
                up: 2.0,
                push: -d.dir * 1.2,
                life: 1.4,
            },
        );
        if !supported(&state, &supports, center) && !state.collapse.iter().any(|k| k.0.distance(center) < 2.5) {
            // Глубже потолок держится меньше.
            state.collapse.push((center, COLLAPSE_SECS - depth(center.y), 0.0));
            notice.0 = Some("Потолок трещит! Поставь крепь рядом (верстак: 4 дерева + верёвка)".into());
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn collapse(
    mut commands: Commands,
    time: Res<Time>,
    state: Option<ResMut<MineState>>,
    placed: Query<(&crate::craft::Placed, &Transform)>,
    player: Query<&Transform, (With<Player>, Without<crate::craft::Placed>)>,
    mut debris: ResMut<crate::mining::debris::DebrisAssets>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut kick: ResMut<ViewKick>,
    mut notice: ResMut<Notice>,
    mut damage: MessageWriter<crate::survival::Damage>,
) {
    let Some(mut state) = state else {
        return;
    };
    if state.collapse.is_empty() {
        return;
    }
    let dt = time.delta_secs();
    let supports = placed_supports(&placed);
    let mut rng = crate::mining::debris::Rng(0x2545_F491_4F6C_DD1D ^ (time.elapsed_secs() * 1000.0) as u64);
    let dust = vec![[0.42, 0.38, 0.34], [0.30, 0.27, 0.25]];
    let list = std::mem::take(&mut state.collapse);
    for (c, left, puff) in list {
        if supported(&state, &supports, c) {
            notice.0 = Some("Крепь держит потолок".into());
            continue;
        }
        let top = Vec3::new(c.x, mine::ceiling(c) - 0.1, c.z);
        let left = left - dt;
        let mut puff = puff - dt;
        if puff <= 0.0 {
            puff = 0.35;
            debris.burst(
                &mut commands,
                &mut materials,
                &mut rng,
                crate::mining::debris::Burst {
                    at: top,
                    spread: Vec3::new(0.8, 0.05, 0.8),
                    count: 6,
                    colors: dust.clone(),
                    size: (0.04, 0.1),
                    speed: 0.4,
                    up: -0.5,
                    push: Vec3::ZERO,
                    life: 1.4,
                },
            );
            kick.power = kick.power.max(0.15);
        }
        if left > 0.0 {
            state.collapse.push((c, left, puff));
            continue;
        }
        // Обвал: выкопанное снова засыпает камнем.
        // Глубже засыпает больше (радиус хранится в сохранении).
        crate::sound::play_at(crate::sound::SfxId::CaveIn, c);
        let r = COLLAPSE_R + 0.3 * depth(c.y);
        let chunks = mine::fill(c, r);
        state.dirty.extend(chunks);
        state.ops.push((c, r, true));
        debris.burst(
            &mut commands,
            &mut materials,
            &mut rng,
            crate::mining::debris::Burst {
                at: c,
                spread: Vec3::new(0.9, 0.9, 0.9),
                count: 40,
                colors: dust.clone(),
                size: (0.1, 0.3),
                speed: 3.0,
                up: 0.5,
                push: Vec3::ZERO,
                life: 2.5,
            },
        );
        kick.power = 1.0;
        notice.0 = Some("Обвал! Без крепи новые ходы не держатся".into());
        // Игрока засыпало — раздавило: мгновенная смерть (death_system), возрождение у беседки.
        if let Ok(ptf) = player.single()
            && (mine::solid(ptf.translation + Vec3::Y * 0.9) || mine::density(ptf.translation + Vec3::Y * 1.62) > -0.25)
        {
            damage.write(crate::survival::Damage::kill(crate::survival::DamageCause::CaveIn));
        }
    }
}

// ---------- Камнепады ----------

/// Камень со свода: сначала сыплется пыль, потом падает. Под крепью и у лифта безопасно.
#[derive(Component)]
struct FallingRock {
    /// Сколько ещё сыплется пыль до падения.
    warn: f32,
    puff: f32,
    speed: f32,
}

/// Этажи со второго: раз в столько секунд (от, до) и урон камня.
const ROCKFALL: [((f32, f32), f32); 2] = [((45.0, 80.0), 18.0), ((22.0, 45.0), 30.0)];
const ROCKFALL_WARN: f32 = 1.6;
/// Ближе к крепи камни не падают, м.
const ROCKFALL_SAFE: f32 = 0.9;

#[allow(clippy::too_many_arguments)]
fn rockfall_start(
    mut commands: Commands,
    time: Res<Time>,
    state: Option<Res<MineState>>,
    player: Query<&Transform, With<Player>>,
    placed: Query<(&crate::craft::Placed, &Transform)>,
    mut cmds: MessageReader<crate::chat::ChatCommand>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut notice: ResMut<Notice>,
    mut next: Local<f32>,
) {
    // /rockfall — уронить камень сейчас (для проверок).
    let force = cmds.read().filter(|c| c.0.trim() == "rockfall").count() > 0;
    let (Some(state), Ok(ptf)) = (state, player.single()) else {
        return;
    };
    let me = ptf.translation;
    let floor = mine::level_of(me.y);
    if !mine::inside(me) || floor == 0 || (me.xz() - super::layout::MINE).length() < LIFT_HALL {
        // Отсчёт — только пока игрок в опасном месте.
        *next = next.max(10.0);
        if !force || !mine::inside(me) {
            return;
        }
    }
    let ((lo, hi), _) = ROCKFALL[floor.saturating_sub(1).min(1)];
    let mut rng = Rng::new((time.elapsed_secs() * 4001.0) as u64 ^ 0x0F0C);
    *next -= time.delta_secs();
    if *next > 0.0 && !force {
        return;
    }
    let supports = placed_supports(&placed);
    let safe = |p: Vec3| state.natural_supports.iter().chain(&supports).any(|s| s.xz().distance(p.xz()) < ROCKFALL_SAFE && (s.y - p.y).abs() < 5.0);
    // Рядом с игроком, обычно чуть впереди или сбоку; под сводом должен быть воздух.
    let spot = (0..12).find_map(|_| {
        let a = rng.range(0.0, std::f32::consts::TAU);
        let p = me + Vec3::new(a.cos(), 0.0, a.sin()) * rng.range(0.3, 2.2) + Vec3::Y * 0.9;
        let top = mine::ceiling(p);
        (!mine::solid(p) && mine::solid(p.with_y(top + 0.1)) && !safe(p)).then_some(p.with_y(top - 0.15))
    });
    *next = if spot.is_some() { rng.range(lo, hi) } else { 3.0 };
    let Some(at) = spot else {
        return;
    };
    notice.0 = Some("Сверху сыплются камни! Отойди или встань под крепь".into());
    let mesh = meshes.add(crate::crystal::outcrop_rock((at.x * 31.0) as i32 as u32 ^ 77, Vec3::new(0.5, 0.45, 0.5)));
    commands.spawn((
        FallingRock { warn: ROCKFALL_WARN, puff: 0.0, speed: 0.0 },
        Mesh3d(mesh),
        MeshMaterial3d(state.slab_mat[mine::level_of(at.y)].clone()),
        // Пока в своде: виден только низ.
        Transform::from_translation(at).with_scale(Vec3::splat(0.9)),
        ChildOf(state.root_at(at.y)),
    ));
}

#[allow(clippy::too_many_arguments)]
fn rockfall_drop(
    mut commands: Commands,
    time: Res<Time>,
    mut rocks: Query<(Entity, &mut FallingRock, &mut Transform), Without<Player>>,
    player: Query<&Transform, With<Player>>,
    mut debris: ResMut<crate::mining::debris::DebrisAssets>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut kick: ResMut<ViewKick>,
    mut damage: MessageWriter<crate::survival::Damage>,
) {
    let dt = time.delta_secs().min(1.0 / 30.0);
    let Ok(ptf) = player.single() else {
        return;
    };
    let mut rng = crate::mining::debris::Rng(0x0F0C_5EED ^ (time.elapsed_secs() * 1000.0) as u64);
    for (e, mut f, mut tf) in &mut rocks {
        let at = tf.translation;
        let mut puff = |count: usize, size: (f32, f32), speed: f32, colors: Vec<[f32; 3]>| {
            debris.burst(
                &mut commands,
                &mut materials,
                &mut rng,
                crate::mining::debris::Burst { at, spread: Vec3::splat(0.25), count, colors, size, speed, up: 0.3, push: Vec3::ZERO, life: 1.6 },
            );
        };
        if f.warn > 0.0 {
            f.warn -= dt;
            f.puff -= dt;
            if f.puff <= 0.0 {
                f.puff = 0.2;
                puff(4, (0.03, 0.08), 0.5, vec![[0.42, 0.38, 0.34], [0.30, 0.27, 0.25]]);
                kick.power = kick.power.max(0.05);
            }
            continue;
        }
        let ground = mine::ground(at) + 0.1;
        let (y, speed, landed) = fall_step(at.y, f.speed, ground, dt);
        tf.translation.y = y;
        tf.rotate_x(2.0 * dt);
        f.speed = speed;
        // Голова и плечи игрока на пути.
        let me = ptf.translation;
        let hit = me.xz().distance(at.xz()) < 0.75 && y < me.y + 1.7 && y > me.y - 0.3;
        if hit {
            let (_, amount) = ROCKFALL[mine::level_of(me.y).saturating_sub(1).min(1)];
            damage.write(crate::survival::Damage { amount, cause: crate::survival::DamageCause::CaveIn });
            kick.power = 1.0;
        }
        if hit || landed {
            puff(18, (0.08, 0.2), 2.6, vec![[0.62, 0.62, 0.66], [0.48, 0.48, 0.52], [0.74, 0.72, 0.70]]);
            if !hit {
                kick.power = kick.power.max(0.35);
            }
            commands.entity(e).despawn();
        }
    }
}

// ---------- Руда и самородки ----------

fn nugget_assets(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut crystal_mats: ResMut<Assets<super::mine_fx::CrystalMaterial>>,
    cm: Res<crate::crystal::CrystalMaterials>,
) {
    let showcase = Mineral::ALL.into_iter().filter(|m| cm.own_shape(gem_kind(*m))).collect();
    let mut nugget = HashMap::new();
    let mut node = HashMap::new();
    let mut crystal = HashMap::new();
    for m in Mineral::ALL {
        // Центр шарика физики самородка — на высоте NUGGET_R.
        let c = super::gems::cluster(m, false, 1);
        let down = Vec3::new(0.0, -NUGGET_R, 0.0);
        let sparks = c.sparks.iter().map(|p| *p + down).collect();
        nugget.insert(m, (meshes.add(c.crystal.translated_by(down)), meshes.add(c.mound.translated_by(down)), sparks));
        let variants = (0..3)
            .map(|v| {
                let c = super::gems::cluster(m, true, 10 + v);
                (meshes.add(c.crystal), c.sparks)
            })
            .collect();
        node.insert(m, variants);
        crystal.insert(m, crystal_mats.add(super::mine_fx::crystal(m)));
    }
    commands.insert_resource(NuggetAssets {
        nugget,
        node,
        crystal,
        mound: materials.add(super::mine_fx::rock()),
        star: meshes.add(star_mesh()),
        showcase,
        star_mat: materials.add(StandardMaterial {
            base_color: Color::WHITE,
            emissive: LinearRgba::rgb(4.0, 4.0, 4.0),
            unlit: true,
            cull_mode: None,
            double_sided: true,
            ..default()
        }),
    });
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn spawn_nugget(commands: &mut Commands, a: &NuggetAssets, m: Mineral, at: Vec3, vel: Vec3, phase: f32, size: f32) {
    let g = m.glow();
    let sparks: Vec<Vec3> = a.nugget[&m].2.iter().map(|p| *p * GEM_SIZE).collect();
    let own = a.showcase.contains(&m);
    commands
        .spawn((
            Nugget { mineral: m, size },
            ItemBody::new(vel, NUGGET_R * GEM_SIZE, 0.18),
            crate::item_physics::Tumble::lying(Vec3::splat(NUGGET_R * GEM_SIZE), true, Quat::from_rotation_y(phase)),
            GemLook { mineral: m, layer: None, scale: 1.0 },
            Transform::from_translation(at).with_scale(Vec3::splat(0.8 + 0.45 * size)),
            Visibility::Visible,
        ))
        .with_children(|c| {
            // У витринной модели свои искры (`crystal::CrystalCluster`).
            if !own {
                spawn_twinkles(c, a, &sparks, (phase * 1000.0) as u32, 0.04);
            }
            c.spawn((
                PointLight {
                    color: Color::srgb(g[0], g[1], g[2]),
                    intensity: 500.0,
                    range: 2.5,
                    shadow_maps_enabled: false,
                    ..default()
                },
                // Свет над кристаллом, а не внутри (иначе он засвечивает сам себя).
                Transform::from_xyz(0.0, 0.5, 0.0),
            ));
        });
}

/// Из рудоносной глыбы выпадает самородок (из глыбы с жилой — всегда, из пустой — редко).
fn ore_drops(
    mut commands: Commands,
    time: Res<Time>,
    mut msgs: MessageReader<ChunkBroken>,
    ores: Query<BrokenOre>,
    assets: Option<Res<NuggetAssets>>,
    mut obstacles: ResMut<Obstacles>,
    inv: Res<crate::inventory::Inventory>,
) {
    let Some(assets) = assets else {
        msgs.clear();
        return;
    };
    let mut rng = Rng::new((time.elapsed_secs() * 7919.0) as u64 ^ 0xABCD);
    for m in msgs.read() {
        let Ok((ore, tf, sd, surface, sea)) = ores.get(m.owner) else {
            continue;
        };
        if !m.ore {
            continue;
        }
        // Выбитый выступ: выпадает только кристалл (большой выступ — два), камень не даёт.
        let bounty = rng.next() < inv.held_mods().bounty();
        let n = 1 + (tf.scale.x > 1.7) as u32 + u32::from(m.lucky) + u32::from(bounty);
        crate::level::earn(crate::level::ORE[(ore.mineral.rarity() as usize).clamp(1, 5) - 1]);
        let out = tf.rotation * Vec3::Y;
        for _ in 0..n {
            let a = rng.range(0.0, std::f32::consts::TAU);
            let vel = out * rng.range(1.2, 2.0) + Vec3::new(a.cos() * 0.5, rng.range(1.5, 2.5), a.sin() * 0.5);
            let at = m.at + out * 0.35;
            let at = if surface || sea { at } else { mine::push_to_air(at) };
            spawn_nugget(&mut commands, &assets, ore.mineral, at, vel, rng.range(0.0, 6.0), rng.next());
        }
        if let Some(id) = sd.and_then(|s| s.obstacle) {
            obstacles.remove(id, tf.translation.xz());
        }
        commands.entity(m.owner).despawn();
    }
}

/// Самородок лежит на той стороне, на которую упал (только не вершинами вниз).
/// Движение — в `item_physics`.
fn nugget_turn(mut q: Query<(&crate::item_physics::Tumble, &mut Transform), With<Nugget>>) {
    for (t, mut tf) in &mut q {
        if tf.rotation != t.rot {
            tf.rotation = t.rot;
        }
    }
}

fn aim_nuggets(camera: Query<&GlobalTransform, With<PlayerCamera>>, q: Query<(Entity, &Nugget, &Transform)>, mut interact: ResMut<Interact>) {
    let Ok(cam) = camera.single() else {
        return;
    };
    for (e, n, tf) in &q {
        if let Some(d) = ray_hit(cam, tf.translation, 0.28) {
            interact.offer_item(e, d, Item::Ore(n.mineral), 1, tf.translation);
            if interact.target == Some(e) {
                interact.note = n.mineral.price(n.size).map(|p| format!("{p} $"));
            }
        }
    }
}

fn pickup_nuggets(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    interact: Res<Interact>,
    chat: Res<crate::chat::ChatState>,
    q: Query<(&Nugget, &Transform)>,
    mut gain: MessageWriter<Gain>,
) {
    if chat.open || !keys.just_pressed(KeyCode::KeyE) {
        return;
    }
    let Some(e) = interact.target else {
        return;
    };
    let Ok((n, tf)) = q.get(e) else {
        return;
    };
    gain.write(Gain { item: Item::Ore(n.mineral), count: crate::shop::lucky_count(), at: tf.translation, wear: 0, mods: None });
    commands.entity(e).despawn();
}

/// Камень за факелом шахты выкопали (кирка, молот, обвал) — факел не висит в воздухе, а падает
/// предметом, как факел игрока (`qol::torch::unsupported`). Проверка раз в полсекунды и только рядом.
fn wall_torches(
    mut commands: Commands,
    time: Res<Time>,
    mut next: Local<f32>,
    cam: Query<&GlobalTransform, With<PlayerCamera>>,
    mut q: Query<(Entity, &mut WallTorch, &GlobalTransform)>,
    mut drop: MessageWriter<crate::inventory::DropItem>,
) {
    if time.elapsed_secs() < *next {
        return;
    }
    *next = time.elapsed_secs() + 0.5;
    let Ok(cam) = cam.single() else { return };
    for (e, mut t, tf) in &mut q {
        let at = tf.translation();
        if at.distance(cam.translation()) > 14.0 {
            continue;
        }
        // Держатель заходит в камень на ~0,1 м: опора — камень чуть глубже по направлению в стену.
        if [0.05, 0.25, 0.45].iter().any(|d| mine::solid(at + t.into * *d)) {
            t.held = true;
            continue;
        }
        commands.entity(e).despawn();
        if t.held {
            drop.write(crate::inventory::DropItem {
                stack: crate::inventory::Stack::new(Item::Torch, 1),
                at: Some((at - t.into * 0.3, Vec3::ZERO)),
                calm: true,
            });
        }
    }
}

/// Огонь факела шахты: кадры живого огня (`smooth::torch_fire`), у каждого факела своя фаза. Меняется
/// только огонь, который сейчас на экране: смена меша дорогая (рамка, шейдер, отправка на видеокарту), а
/// факелов в шахте больше двухсот, и до 2026-12-17 все они горели каждый кадр, даже когда игрок наверху.
#[derive(Component)]
struct MineFlame(f32);

fn mine_flames(time: Res<Time>, mut frames: Local<Vec<Handle<Mesh>>>, mut meshes: ResMut<Assets<Mesh>>, mut q: Query<(&MineFlame, &ViewVisibility, &mut Mesh3d)>) {
    if frames.is_empty() {
        *frames = (0..super::smooth::FIRE_FRAMES).map(|f| meshes.add(super::smooth::torch_fire(f, Vec3::Y * 0.47, 0.075, 0.38))).collect();
    }
    let t = time.elapsed_secs();
    for (f, seen, mut mesh) in &mut q {
        if !seen.get() {
            continue;
        }
        let k = ((t / 0.06 + f.0 * 4.0) as i64).rem_euclid(frames.len() as i64) as usize;
        if mesh.0 != frames[k] {
            mesh.0 = frames[k].clone();
        }
    }
}

fn torches(time: Res<Time>, mut q: Query<(&TorchLight, &MineLight, &InheritedVisibility, &mut PointLight)>) {
    let t = time.elapsed_secs();
    for (l, m, seen, mut p) in &mut q {
        if !seen.get() {
            continue;
        }
        p.intensity = m.base * (0.85 + 0.1 * (t * 9.0 + l.phase).sin() + 0.05 * (t * 17.0 + l.phase * 1.3).sin());
    }
}

/// Бюджет ламп (этап 5): в шахте горят только `MAX_MINE_LIGHTS` ближайших к камере ламп
/// (факелы и свечение руды), остальные спрятаны — свет считается дешевле.
const MAX_MINE_LIGHTS: usize = 24;

fn light_budget(
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    mut lights: Query<(&GlobalTransform, &mut Visibility), With<MineLight>>,
    mut next: Local<f32>,
    time: Res<Time>,
) {
    if time.elapsed_secs() < *next {
        return;
    }
    *next = time.elapsed_secs() + 0.25;
    let Ok(cam) = camera.single() else {
        return;
    };
    let c = cam.translation();
    let mut all: Vec<(f32, Mut<Visibility>)> = lights.iter_mut().map(|(t, v)| (t.translation().distance_squared(c), v)).collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (i, (_, v)) in all.iter_mut().enumerate() {
        let want = if i < MAX_MINE_LIGHTS { Visibility::Inherited } else { Visibility::Hidden };
        if **v != want {
            **v = want;
        }
    }
}

/// Насколько глубоко: 0 — первый этаж и выше, 1 — второй, 2 — третий (плавно в стволе).
/// Ниже третьего растёт медленно (до 3 на седьмом): темнее и опаснее, но фонарь светит и обвал не мгновенный.
fn depth(y: f32) -> f32 {
    let d = ((mine::FLOOR_Y - y) / mine::GAP).clamp(0.0, (mine::FLOORS - 1) as f32);
    d.min(2.0) + (d - 2.0).max(0.0) * 0.25
}

/// Насколько камера «под землёй»: 0 наверху, 1 в шахте, в стволе плавно по глубине.
fn depth_blend(cam: Vec3) -> f32 {
    // У технического сектора свой свет и туман (`sector::ambience`).
    if crate::sector::inside(cam) {
        return 0.0;
    }
    if cam.y < MINE_TOP {
        return 1.0;
    }
    if super::layout::in_shaft(cam.x, cam.z) {
        let level = super::layout::get().level;
        return ((level + 1.0 - cam.y) / 7.0).clamp(0.0, 1.0);
    }
    0.0
}

/// Темнота вокруг камеры: шахта лагеря или ходы заброшенных шахт построек.
fn dark_blend(cam: Vec3) -> f32 {
    depth_blend(cam).max(super::oldmine::darkness(cam)).max(crate::structures::fort::darkness(cam))
}

/// Туман шахты на высоте `y`: где начинается и где полностью чёрный, м. Видно тем дальше, чем выше этаж.
pub(super) fn fog_range(y: f32) -> (f32, f32) {
    let light = floor_light(y);
    (2.5 + 1.5 * light, 10.0 + 7.0 * light)
}

/// Камера в шахте лагеря, где туман уже полный и чёрный (не ствол, не крепость, не технический сектор).
pub(super) fn dark_full(cam: Vec3) -> bool {
    cam.y < MINE_TOP && depth_blend(cam) >= 1.0 && !super::layout::in_shaft(cam.x, cam.z) && crate::structures::fort::darkness(cam) <= 0.0
}

/// Камера в шахте или в стволе (или лифт едет): шахта видна.
fn show_root(
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    ride: Res<super::Ride>,
    mut q: Query<&mut Visibility, With<MineRoot>>,
    mut floors: Query<(&FloorRoot, &mut Visibility), Without<MineRoot>>,
) {
    // Этаж виден, если камера в нём или рядом с его границей (`margin`), или у ствола лифта.
    if let Ok(cam) = camera.single() {
        let y = cam.translation().y;
        // У ствола видно весь колодец: люки и обшивка других этажей нужны.
        let shaft = cam.translation().xz().distance(super::layout::MINE) < 7.0;
        for (f, mut v) in &mut floors {
            let near = (shaft && f.floor < mine::LIFT_FLOORS) || (mine::level_of(y + f.margin)..=mine::level_of(y - f.margin)).contains(&f.floor);
            v.set_if_neq(if near { Visibility::Inherited } else { Visibility::Hidden });
        }
    }
    let below = camera.single().is_ok_and(|t| depth_blend(t.translation()) > 0.0);
    let want = if ride.active || below { Visibility::Inherited } else { Visibility::Hidden };
    for mut v in &mut q {
        v.set_if_neq(want);
    }
}

fn lerp_color(a: Color, b: Color, t: f32) -> Color {
    let (a, b) = (a.to_linear(), b.to_linear());
    Color::LinearRgba(LinearRgba::new(
        a.red + (b.red - a.red) * t,
        a.green + (b.green - a.green) * t,
        a.blue + (b.blue - a.blue) * t,
        1.0,
    ))
}

/// Свет этажа: 1 на первом, плавно к `DEEP_LIGHT` на последнем (и между этажами тоже плавно).
fn floor_light(y: f32) -> f32 {
    let d = ((mine::FLOOR_Y - y) / mine::GAP).clamp(0.0, (mine::FLOORS - 1) as f32) / (mine::FLOORS - 1) as f32;
    1.0 - d * (1.0 - DEEP_LIGHT)
}

/// Свет самого нижнего этажа относительно первого.
const DEEP_LIGHT: f32 = 0.3;

/// Рассеянный свет первого этажа.
const TOP_AMBIENT: f32 = 110.0;

/// Под землёй: нет солнца и неба, тёмный тёплый туман, слабый свет вокруг.
/// В стволе свет гаснет постепенно, пока лифт опускается.
fn ambience(
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    mut fog: Query<&mut DistanceFog, With<PlayerCamera>>,
    mut clear: ResMut<ClearColor>,
    mut ambient: ResMut<GlobalAmbientLight>,
    mut sun: Query<&mut DirectionalLight>,
) {
    let Ok(cam) = camera.single() else {
        return;
    };
    let u = dark_blend(cam.translation());
    if u <= 0.0 {
        return;
    }
    // В крепости залы большие и свой холодный свет: туман дальше, не чёрный.
    let fort = crate::structures::fort::darkness(cam.translation()) > 0.0;
    let dark = if fort { Color::srgb(0.012, 0.03, 0.034) } else { Color::BLACK };
    clear.0 = lerp_color(clear.0, dark, u);
    for mut f in &mut fog {
        f.color = lerp_color(f.color, dark, u);
        if fort {
            if u >= 1.0 {
                f.falloff = FogFalloff::Linear { start: 10.0, end: 46.0 };
            }
        } else if u >= 1.0 {
            let (start, end) = fog_range(cam.translation().y);
            f.falloff = FogFalloff::Linear { start, end };
        }
    }
    let light = floor_light(cam.translation().y);
    let glow = if fort { 175.0 } else { TOP_AMBIENT * light };
    ambient.brightness += (glow - ambient.brightness) * u;
    ambient.color = lerp_color(ambient.color, if fort { Color::srgb(0.66, 0.92, 0.95) } else { Color::srgb(1.0, 0.85, 0.7) }, u);
    for mut l in &mut sun {
        l.illuminance *= 1.0 - u;
    }
}

/// /mine — спуститься в шахту сразу (для проверок), /mine up — наверх.
fn mine_cmd(
    mut commands: Commands,
    mut cmds: MessageReader<crate::chat::ChatCommand>,
    mut player: Query<&mut Transform, With<Player>>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    assets: Option<Res<NuggetAssets>>,
    state: Option<Res<MineState>>,
    mut digs: MessageWriter<MineDig>,
) {
    for c in cmds.read() {
        let t = c.0.trim();
        // /vein — прокопать ход к ближайшей закрытой точке жилы (для проверок).
        if t == "vein"
            && let (Some(st), Ok(cam)) = (state.as_ref(), camera.single())
        {
            let eye = cam.translation();
            let near = st.veins.iter().enumerate().filter(|(i, _)| !st.vein_open.contains_key(&(*i as u32)));
            if let Some((_, v)) = near.min_by(|a, b| a.1.at.distance(eye).total_cmp(&b.1.at.distance(eye))) {
                let dir = (v.at - eye).normalize_or(Vec3::X);
                let n = ((v.at.distance(eye) - 2.15) / 0.7).max(0.0).ceil() as i32 + 2;
                info!("жила {} в {} от {eye}", v.mineral.name(), v.at);
                for k in 0..n {
                    digs.write(MineDig { at: eye + dir * (k as f32 * 0.7), dir, big: false, lucky: false });
                }
            }
            continue;
        }
        // /nuggets — все руды рядком перед собой (посмотреть, как выглядят).
        // /nuggets gems — только кристаллы по рисункам, крупно и ближе.
        if (t == "nuggets" || t == "nuggets gems")
            && let (Some(a), Ok(cam)) = (assets.as_ref(), camera.single())
        {
            let gems = t.ends_with("gems");
            let list: Vec<Mineral> = Mineral::ALL.into_iter().filter(|_| true).collect();
            let f = cam.forward().as_vec3().with_y(0.0).normalize_or(Vec3::NEG_Z);
            let side = f.cross(Vec3::Y);
            let (dist, step) = if gems { (1.15, 0.5) } else { (1.6, 0.4) };
            let base = cam.translation() + f * dist;
            let mid = (list.len() as f32 - 1.0) * 0.5;
            for (i, m) in list.into_iter().enumerate() {
                let at = base + side * (i as f32 - mid) * step;
                spawn_nugget(&mut commands, a, m, at.with_y(mine::ground(at) + 0.3), Vec3::ZERO, i as f32, 0.5);
            }
            continue;
        }
        // /mine 2 — сразу на этаж 2.
        let floor = t.strip_prefix("mine ").and_then(|s| s.parse::<usize>().ok()).filter(|f| (1..=mine::FLOORS).contains(f));
        if t != "mine" && t != "mine up" && floor.is_none() {
            continue;
        }
        let Ok(mut tf) = player.single_mut() else {
            continue;
        };
        if t != "mine up" {
            let f = floor.unwrap_or(1) - 1;
            tf.translation = if f < mine::LIFT_FLOORS {
                let p = super::layout::MINE + Vec2::new(0.0, 2.6);
                Vec3::new(p.x, mine::level_y(f) + 0.05, p.y)
            } else {
                mine::entry(f) + Vec3::Y * 0.05
            };
        } else {
            let p = super::layout::MINE + Vec2::new(0.0, 3.2);
            tf.translation = Vec3::new(p.x, crate::world::terrain::surface_y(p.x, p.y) + 0.05, p.y);
        }
    }
}

#[cfg(test)]
mod vein_tests {
    use super::*;

    /// Редкие выступы: почти все находят место, у одного зерна одинаковы, высшие материалы есть в каждом мире.
    #[test]
    fn extra_ores_find_places_in_every_world() {
        let _g = mine::volume_lock();
        for seed in [0u32, 7, 42, 31337, 1545077405, 2609376652] {
            let plan = mine::plan(seed);
            mine::set_volume(mine::generate(&plan));
            let run = || extra_ores(&plan, seed, &mut Vec::new());
            let (a, b) = (run(), run());
            let count = |m: Mineral| a.iter().filter(|o| o.1 == m).count();
            println!("зерно {seed}: {} из {}, бенитоит {}, пейнит {}", a.len(), Mineral::extra_plan().len(), count(Mineral::Benitoite), count(Mineral::Painite));
            assert!(a.len() * 10 >= Mineral::extra_plan().len() * 9, "{}", a.len());
            assert!(count(Mineral::Benitoite) >= 2 && count(Mineral::Painite) >= 2);
            assert_eq!(a.len(), b.len());
            let mut ids = HashSet::new();
            for (x, y) in a.iter().zip(&b) {
                assert!(x.0 == y.0 && x.3.translation == y.3.translation && ids.insert(x.0));
                assert!((EXTRA_BASE..SURFACE_BASE).contains(&x.0));
                assert_eq!(mine::level_of(x.3.translation.y), x.2);
                assert!(!ore_loose(&x.3), "выступ {:?} без опоры", x.1);
            }
            let kinds: HashSet<Mineral> = a.iter().map(|o| o.1).collect();
            assert!(kinds.len() >= 31, "видов {}", kinds.len());
        }
    }

    /// Копаем вперёд к точкам жил: выступы открываются на стене, повтор тех же выемок даёт то же.
    #[test]
    fn digging_opens_veins_and_replay_matches() {
        let _g = mine::volume_lock();
        let plan = mine::plan(7);
        let run = || {
            mine::set_volume(mine::generate(&plan));
            let mut open = HashMap::new();
            let mut tried = 0;
            for v in plan.veins.iter().step_by(6).take(20) {
                tried += 1;
                for k in 0..5 {
                    let at = v.at + Vec3::X * (4.0 - k as f32 * 0.7);
                    mine::dig(at, DIG_R);
                    for o in open_veins(&plan.veins, &mut open, at, DIG_R) {
                        assert!(mine::solid(o.wall - (o.rot * Vec3::Y) * 0.1), "выступ не в камне {o:?}");
                    }
                }
            }
            (open, tried)
        };
        let (a, tried) = run();
        println!("открыто {} точек, копали к {tried}", a.len());
        assert!(a.len() >= tried / 2, "открыто {} из {tried}", a.len());
        assert_eq!(a, run().0);
    }
}

#[cfg(test)]
mod surface_tests {
    use super::*;

    /// Руды по глубине (`Mineral::depth`): на 1-м этаже только уголь, железо и свинец, эпические с 4-го.
    #[test]
    fn ores_follow_depth() {
        for seed in [1, 7, 42, 3333] {
            let p = mine::plan(seed);
            let floors = p.ores.iter().map(|o| (mine::level_of(o.anchor.y), o.mineral)).chain(p.veins.iter().map(|v| (mine::level_of(v.at.y), v.mineral)));
            for (f, m) in floors {
                assert!(!(f == 0 && m.rarity() >= 3) && !(f < 3 && m.rarity() >= 4), "{seed}: {m:?} на этаже {f}");
            }
            assert!(p.ores.iter().any(|o| o.mineral.rarity() >= 4));
        }
    }

    #[test]
    fn surface_ores_are_rare_and_repeat() {
        let _seed = crate::world::terrain::lock_seed(7);
        let r = crate::world::terrain::LEGACY_HALF / crate::world::CHUNK;
        let all = |seed| -> Vec<(u32, Mineral, Transform)> {
            (-r..r).flat_map(|z| (-r..r).map(move |x| IVec2::new(x, z))).flat_map(|c| surface_ores(seed, c)).collect()
        };
        let a = all(7);
        let b = all(7);
        crate::world::terrain::set_world_seed(0);
        println!("руды на суше: {}", a.len());
        assert_eq!(a.len(), b.len());
        assert!((3..=60).contains(&a.len()), "{}", a.len());
        let ids: HashSet<u32> = a.iter().map(|o| o.0).collect();
        assert_eq!(ids.len(), a.len());
        for (x, y) in a.iter().zip(&b) {
            assert_eq!(x.2.translation, y.2.translation);
        }
    }
}

#[cfg(test)]
mod fall_tests {
    use super::*;

    #[test]
    fn ore_falls_with_time_and_stops_on_the_floor() {
        let (mut y, mut v, mut t) = (3.0, 0.0, 0.0);
        loop {
            let (ny, nv, landed) = fall_step(y, v, 0.0, 1.0 / 60.0);
            assert!(ny < y);
            (y, v) = (ny, nv);
            t += 1.0 / 60.0;
            if landed {
                break;
            }
        }
        // 3 м при 18 м/с² — около 0,58 с, а не мгновенно.
        assert!(y == 0.0 && (0.5..0.65).contains(&t), "{t}");
    }
}

#[cfg(test)]
mod extra_shots {
    use super::*;

    /// Где стоять для снимка редких выступов: `cargo test print_extra_ores -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn print_extra_ores() {
        let _g = mine::volume_lock();
        let plan = mine::plan(0);
        mine::set_volume(mine::generate(&plan));
        for (_, m, f, tf) in extra_ores(&plan, 0, &mut Vec::new()) {
            let out = (tf.rotation * Vec3::Y).with_y(0.0).normalize_or(Vec3::X);
            let eye = tf.translation + out * 2.2 + Vec3::Y * 0.3;
            let yaw = out.x.atan2(out.z).to_degrees();
            println!("{} этаж {}: {:.1},{:.1},{:.1},{:.0},-8", m.id(), f + 1, eye.x, eye.y, eye.z, yaw);
        }
    }
}
