//! Подводные туннели (docs/archive/UNDERWATER_TUNNELS.md): 2–4 системы затопленных ходов под дном
//! моря. Вход — провалы в дне (клетки рельефа над ними убраны, как над стволом лифта).
//! Внутри всё залито водой: плаваем, тратим кислород. Камень — свой объём плотности
//! на систему (`plan`), стены — surface nets (`mesh`). Всё выше `MINE_TOP`, чтобы
//! остальная игра не считала туннели шахтой.

pub mod plan;
pub mod flora;
pub mod mesh;
pub mod ores;
pub mod ram;
pub mod ram_look;

use std::sync::{Arc, Mutex, RwLock};

use bevy::light::NotShadowCaster;
use bevy::pbr::{DistanceFog, FogFalloff};
use bevy::prelude::*;

use crate::player::{Player, PlayerCamera};
use crate::world::terrain;
use plan::Cave;

static CAVES: RwLock<Option<(u32, Arc<Vec<Cave>>)>> = RwLock::new(None);
/// Системы без раскопок: по ним расставлены растения и руда (иначе после раскопок
/// лучи расстановки нашли бы другие стены, и всё сдвинулось бы).
static PRISTINE: RwLock<Option<(u32, Arc<Vec<Cave>>)>> = RwLock::new(None);
/// Растения каждой системы (по `PRISTINE`).
static FLORA: RwLock<Option<(u32, Arc<Vec<Vec<flora::Glow>>>)>> = RwLock::new(None);
/// Раскопки игрока (центр, радиус) по порядку — для мира с зерном `.0`.
static DIGS: Mutex<(u32, Vec<(Vec3, f32)>)> = Mutex::new((0, Vec::new()));
/// Растёт, когда раскопки заменены целиком (загрузка): стены надо поставить заново.
static DIGS_REV: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Системы туннелей текущего мира (строятся при первом обращении, с раскопками).
pub fn caves() -> Arc<Vec<Cave>> {
    let seed = terrain::world_seed();
    if let Some((s, c)) = &*CAVES.read().unwrap()
        && *s == seed
    {
        return c.clone();
    }
    let mut all: Vec<Cave> = pristine().as_ref().clone();
    if let Ok(d) = DIGS.lock()
        && d.0 == seed
    {
        for (at, r) in &d.1 {
            if let Some(c) = all.iter_mut().find(|c| c.contains(*at)) {
                c.carve(*at, *r);
            }
        }
    }
    let c = Arc::new(all);
    *CAVES.write().unwrap() = Some((seed, c.clone()));
    c
}

/// Системы текущего мира без раскопок игрока.
pub fn pristine() -> Arc<Vec<Cave>> {
    let seed = terrain::world_seed();
    if let Some((s, c)) = &*PRISTINE.read().unwrap()
        && *s == seed
    {
        return c.clone();
    }
    let c = Arc::new(plan::generate(seed));
    *PRISTINE.write().unwrap() = Some((seed, c.clone()));
    c
}

/// Все растения по системам, как их расставил генератор (и выкопанные тоже).
pub fn all_glows() -> Arc<Vec<Vec<flora::Glow>>> {
    let seed = terrain::world_seed();
    if let Some((s, g)) = &*FLORA.read().unwrap()
        && *s == seed
    {
        return g.clone();
    }
    let g = Arc::new(pristine().iter().map(|c| flora::place(c, seed)).collect::<Vec<_>>());
    *FLORA.write().unwrap() = Some((seed, g.clone()));
    g
}

/// Держится ли растение или выступ с основанием в `at` (наружу `n`) за камень.
/// Выкопали камень под ним — пропадает.
pub fn attached(c: &Cave, at: Vec3, n: Vec3) -> bool {
    c.density(at - n * 0.3) > -0.1
}

/// Раскопки текущего мира — для сохранения.
pub fn digs() -> Vec<(Vec3, f32)> {
    DIGS.lock().ok().filter(|d| d.0 == terrain::world_seed()).map(|d| d.1.clone()).unwrap_or_default()
}

/// Раскопки из сохранения мира `seed`: туннели строятся заново уже с ними.
pub fn set_digs(seed: u32, ops: Vec<(Vec3, f32)>) {
    if let Ok(mut d) = DIGS.lock() {
        *d = (seed, ops);
    }
    *CAVES.write().unwrap() = None;
    DIGS_REV.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// Кирка в туннелях: вынуть шар камня. `Some((система, объём, куски))`, если камень был.
pub fn dig(center: Vec3, r: f32) -> Option<(usize, f32, Vec<IVec3>)> {
    let seed = terrain::world_seed();
    caves();
    let mut guard = CAVES.write().unwrap();
    let (_, arc) = guard.as_mut()?;
    let idx = arc.iter().position(|c| c.contains(center))?;
    // Читатели держат копии Arc недолго; если держат — меняем свою копию.
    let (got, chunks) = Arc::make_mut(arc)[idx].carve(center, r);
    if got <= 0.0 {
        return None;
    }
    if let Ok(mut d) = DIGS.lock() {
        if d.0 != seed {
            *d = (seed, Vec::new());
        }
        d.1.push((center, r));
    }
    Some((idx, got, chunks))
}

fn with_cave<R>(p: Vec3, f: impl FnOnce(&Cave) -> R) -> Option<R> {
    let all = caves();
    all.iter().find(|c| c.contains(p)).map(f)
}

/// Точка в коробке какой-то системы (над дном до верха коробки тоже).
pub fn inside(p: Vec3) -> bool {
    caves().iter().any(|c| c.contains(p))
}

/// Насколько точка под дном моря внутри системы (0 — снаружи или над дном).
pub fn under_bed(p: Vec3) -> f32 {
    with_cave(p, |c| c.under_bed(p)).unwrap_or(0.0)
}

/// Уровень воды кармана над точкой (`None` — не в кармане).
pub fn pocket_level(p: Vec3) -> Option<f32> {
    with_cave(p, |c| c.pockets.iter().find(|k| k.covers(p)).map(|k| k.level)).flatten()
}

/// Течение в точке, м/с (ноль — нет). Сильнее посередине хода, к стенам слабеет.
pub fn current(p: Vec3) -> Vec3 {
    with_cave(p, |c| {
        let mut best = Vec3::ZERO;
        for (s, v) in &c.flows {
            let ab = s.b - s.a;
            let t = ((p - s.a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
            let r = s.ra + (s.rb - s.ra) * t;
            let d = (p - (s.a + ab * t)).length() / (r + 0.5);
            if d < 1.0 {
                let w = 1.0 - d * d;
                let f = ab.normalize_or_zero() * *v * w;
                if f.length_squared() > best.length_squared() {
                    best = f;
                }
            }
        }
        best
    })
    .unwrap_or(Vec3::ZERO)
}

/// Камень с запасом: на такой глубине в плотности уже твёрдо (ноги и стены).
const SKIN: f32 = 0.1;

/// Точка глубоко в камне туннелей (тело игрока туда не заходит, только наблюдатель).
pub fn deep_in_rock(p: Vec3) -> bool {
    with_cave(p, |c| c.density(p) > 0.6).unwrap_or(false)
}

pub fn solid(p: Vec3) -> bool {
    with_cave(p, |c| c.density(p) > -SKIN).unwrap_or(false)
}

/// Пол под точкой: от колен вниз до первого камня после воды. `None` — не в туннелях.
pub fn ground(p: Vec3) -> Option<f32> {
    with_cave(p, |c| {
        let step = 0.1;
        let mut y = p.y + 0.55;
        let mut water = false;
        for _ in 0..260 {
            let s = c.density(Vec3::new(p.x, y, p.z)) > -SKIN;
            if !s {
                water = true;
            } else if water {
                let (mut lo, mut hi) = (y, y + step);
                for _ in 0..6 {
                    let m = (lo + hi) * 0.5;
                    if c.density(Vec3::new(p.x, m, p.z)) > -SKIN { lo = m } else { hi = m }
                }
                return lo;
            }
            y -= step;
        }
        if water { y } else { p.y }
    })
}

/// Камень над точкой не дальше 6 м (иначе `p.y + 6`). `None` — не в туннелях.
pub fn ceiling(p: Vec3) -> Option<f32> {
    with_cave(p, |c| {
        let mut y = p.y + 0.3;
        while y < p.y + 6.0 {
            if c.density(Vec3::new(p.x, y, p.z)) > -SKIN {
                return y;
            }
            y += 0.1;
        }
        p.y + 6.0
    })
}

fn gradient(c: &Cave, q: Vec3) -> Vec3 {
    let e = 0.25;
    Vec3::new(
        c.density(q + Vec3::X * e) - c.density(q - Vec3::X * e),
        c.density(q + Vec3::Y * e) - c.density(q - Vec3::Y * e),
        c.density(q + Vec3::Z * e) - c.density(q - Vec3::Z * e),
    ) / (2.0 * e)
}

/// Выталкивает тело радиуса `r` (ноги в `pos`) из камня по нормали стены (в объёме: туннели
/// круглые, и у свода стена наклонная). Толчок не больше глубины захода и 0,15 м за шаг.
/// Раньше толкало только вбок и делило на малый наклон: у свода тело швыряло вбок до 1,6 м
/// за кадр, и проплыть вперёд было нельзя (второй отзыв, этап C).
pub fn collide(pos: Vec3, r: f32) -> Vec3 {
    with_cave(pos, |c| {
        let mut p = pos;
        for _ in 0..3 {
            let mut best: Option<(f32, Vec3)> = None;
            for h in [0.4, 1.0, 1.6] {
                let q = p + Vec3::Y * h;
                let pen = c.density(q) + SKIN + r;
                if pen > 0.0 && best.is_none_or(|(b, _)| pen > b) {
                    best = Some((pen, gradient(c, q)));
                }
            }
            let Some((pen, g)) = best else { break };
            let Some(n) = g.try_normalize() else { break };
            let push = pen.min(0.15) + 0.002;
            // Пол и свод держат `ground`/`ceiling`: по вертикали толкаем только вниз от свода.
            let d = n * push;
            p -= Vec3::new(d.x, d.y.max(0.0), d.z);
        }
        p
    })
    .unwrap_or(pos)
}

/// Убрана ли клетка рельефа (провал в дне).
pub fn hole_cell(x: i32, z: i32) -> bool {
    let all = caves();
    all.iter().any(|c| {
        let f = IVec2::new(x - c.lo.x, z - c.lo.z);
        f.x >= 0 && f.y >= 0 && f.x < c.n.x && f.y < c.n.z && c.holes.contains(&IVec2::new(x, z))
    })
}

/// Рядом с провалом (ближе `r` м): здесь не ставим водоросли, камни и прочее на дно.
pub fn near_hole(p: Vec2, r: f32) -> bool {
    let all = caves();
    all.iter().any(|c| {
        c.centre().distance(p) < plan::HALF as f32 * 1.5 + r
            && c.holes.iter().any(|h| (h.as_vec2() + Vec2::splat(0.5)).distance(p) < r + 0.8)
    })
}

pub struct SeaCavePlugin;

impl Plugin for SeaCavePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(ram::RamPlugin)
            .init_resource::<Spawned>()
            .add_message::<SeaDig>()
            .add_message::<SeaDug>()
            .add_systems(Update, (sync, show_near, pulse, specks, bubbles, apply_digs.after(sync)))
            .add_systems(PostUpdate, ambience);
    }
}

/// Огни флоры не ближе этого друг к другу, м.
pub const LIGHT_APART: f32 = 5.0;
/// Сила и дальность огня флоры.
const LIGHT_POWER: f32 = 300_000.0;
const LIGHT_RANGE: f32 = 18.0;
/// Дальше этого от системы её не рисуем (сверху провал всё равно не виден в тумане).
const SHOW_FROM: f32 = 140.0;

/// Корень одной системы: стены, флора и огни — его дети. Второе — номер системы.
#[derive(Component)]
struct CaveRoot(Vec2, usize);

/// Кусок стен: номер системы и кусок сетки (`mesh::CHUNK`).
#[derive(Component)]
struct WallChunk(usize, IVec3);

/// Растения системы (меши, пузырьковые кораллы, огни): пересобираются, когда
/// под каким-то растением выкопали камень.
#[derive(Component)]
struct FloraPart(usize);

/// Материалы стен и растений: для того, что пересобирается после раскопок.
#[derive(Resource)]
struct RockMat(Handle<StandardMaterial>, Handle<FoliageMaterial>, Handle<FoliageMaterial>);

/// Камень стен глубже кромки: как в шахте (тёмная основа и плиты поверх).
#[derive(Resource, Clone)]
struct StoneMats(Handle<crate::pixel_material::PixelMat>, Handle<crate::pixel_material::PixelMat>);

/// Что нужно, чтобы сделать каменные материалы стен.
type StoneParams<'w, 's> = (
    ResMut<'w, crate::pixel_material::PixelMaterials>,
    ResMut<'w, Assets<crate::pixel_material::PixelMat>>,
    Res<'w, crate::pixel::PixelSettings>,
    Local<'s, Option<StoneMats>>,
);

/// Стены куска `ch`: песок кромки (материал рельефа), камень и плиты (как в шахте).
#[allow(clippy::too_many_arguments)]
fn spawn_walls(commands: &mut Commands, meshes: &mut Assets<Mesh>, sand: &Handle<StandardMaterial>, stone: &StoneMats, c: &Cave, vol: &crate::camp::mine::Volume, ci: usize, ch: IVec3, root: Entity) {
    if let Some(me) = mesh::chunk_mesh(c, ch, false) {
        commands.spawn((WallChunk(ci, ch), Mesh3d(meshes.add(me)), MeshMaterial3d(sand.clone()), Transform::IDENTITY, NotShadowCaster, ChildOf(root)));
    }
    if let Some(me) = mesh::chunk_mesh(c, ch, true) {
        commands.spawn((WallChunk(ci, ch), Mesh3d(meshes.add(me)), MeshMaterial3d(stone.0.clone()), Transform::IDENTITY, NotShadowCaster, ChildOf(root)));
    }
    if let Some(me) = crate::camp::mine::slabs_on(vol, ch, |p| c.bed_at(p.x, p.z) - p.y >= mesh::DEEP + 0.4) {
        commands.spawn((WallChunk(ci, ch), Mesh3d(meshes.add(me)), MeshMaterial3d(stone.1.clone()), Transform::IDENTITY, NotShadowCaster, ChildOf(root)));
    }
}

/// Камень туннелей вынут: выступы руды рядом проверяют, держатся ли они (`camp::underground`).
#[derive(Message, Clone, Copy)]
pub struct SeaDug {
    pub at: Vec3,
}

/// Удар киркой по камню туннелей (`mining::strike`).
#[derive(Message, Clone, Copy)]
pub struct SeaDig {
    pub at: Vec3,
    pub dir: Vec3,
    pub lucky: bool,
    /// Раскопка другого игрока (мультиплеер): `at` — уже центр шара, без добычи и искр.
    pub remote: bool,
}

/// Радиус шара, который вынимает кирка, м (как в шахте).
const DIG_R: f32 = 1.0;

/// Огонь флоры: мерцает сам по себе.
#[derive(Component)]
struct GlowLight {
    phase: f32,
}

#[derive(Resource, Default)]
struct Spawned(Option<(u32, u32)>);

/// Материалы: камень, свечение, гладь кармана, кораллы (освещаются, цвет вершин).
/// Растения колышутся шейдером травы (`foliage.wesl`, ветка «под водой»).
type FoliageMaterial = crate::nature::FoliageMaterial;
type Mats = (Handle<StandardMaterial>, Handle<FoliageMaterial>, Handle<StandardMaterial>, Handle<FoliageMaterial>);

/// Коралл, из макушки которого идут пузырьки до свода (`top`).
#[derive(Component)]
struct Vent {
    top: f32,
    next: f32,
}

/// Пузырёк коралла: всплывает, покачиваясь, у свода лопается.
#[derive(Component)]
struct CoralBubble {
    top: f32,
    phase: f32,
    speed: f32,
}

/// Стены текущего мира: при смене мира старые убираем, новые ставим.
#[allow(clippy::too_many_arguments)]
fn sync(
    mut commands: Commands,
    mut spawned: ResMut<Spawned>,
    old: Query<Entity, With<CaveRoot>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut sway_mats: ResMut<Assets<FoliageMaterial>>,
    terrain_mat: Option<Res<crate::world::TerrainMat>>,
    mut mat: Local<Option<Mats>>,
    (mut pm, mut pa, settings, mut stone): StoneParams,
) {
    let seed = terrain::world_seed();
    let rev = DIGS_REV.load(std::sync::atomic::Ordering::Relaxed);
    if spawned.0 == Some((seed, rev)) {
        return;
    }
    // Материал как у рельефа (кромка провала не отличается от дна), только двусторонний.
    let Some(base) = terrain_mat.and_then(|t| mats.get(&t.0).cloned()) else { return };
    for e in &old {
        commands.entity(e).despawn();
    }
    let (rock, glow, pool, coral) = mat
        .get_or_insert_with(|| {
            let rock = mats.add(StandardMaterial { double_sided: true, cull_mode: None, ..base });
            let glow = sway_mats.add(crate::nature::foliage(StandardMaterial { unlit: true, double_sided: true, cull_mode: None, ..default() }));
            // Гладь кармана: полупрозрачная, чуть светится отражённой флорой.
            let pool = mats.add(StandardMaterial {
                base_color: Color::srgba(0.10, 0.45, 0.50, 0.55),
                emissive: LinearRgba::rgb(0.02, 0.10, 0.11),
                alpha_mode: AlphaMode::Blend,
                perceptual_roughness: 0.15,
                reflectance: 0.6,
                double_sided: true,
                cull_mode: None,
                ..default()
            });
            let coral = sway_mats.add(crate::nature::foliage(StandardMaterial { perceptual_roughness: 0.8, double_sided: true, cull_mode: None, ..default() }));
            (rock, glow, pool, coral)
        })
        .clone();
    commands.insert_resource(RockMat(rock.clone(), glow.clone(), coral.clone()));
    let stone = stone
        .get_or_insert_with(|| {
            let back = crate::camp::underground::floor_material(&mut pm, &mut pa, &settings, "rock_back", 0);
            let slab = crate::camp::underground::floor_material(&mut pm, &mut pa, &settings, "rock_mine", 0);
            for h in [&back, &slab] {
                if let Some(mut m) = pa.get_mut(h) {
                    m.base.cull_mode = None;
                    m.base.double_sided = true;
                }
            }
            StoneMats(back, slab)
        })
        .clone();
    commands.insert_resource(stone.clone());
    let glows_all = all_glows();
    let all = caves();
    for (ci, c) in all.iter().enumerate() {
        let root = commands.spawn((CaveRoot(c.centre(), ci), Transform::IDENTITY, Visibility::Hidden)).id();
        let cc = mesh::chunk_counts(c);
        let vol = c.to_volume();
        for j in 0..cc.y {
            for k in 0..cc.z {
                for i in 0..cc.x {
                    spawn_walls(&mut commands, &mut meshes, &rock, &stone, c, &vol, ci, IVec3::new(i, j, k), root);
                }
            }
        }
        spawn_flora(&mut commands, &mut meshes, (&glow, &coral), c, ci, &glows_all[ci], seed, root);
        for k in &c.pockets {
            commands.spawn((
                Mesh3d(meshes.add(Circle::new(k.r))),
                MeshMaterial3d(pool.clone()),
                Transform::from_xyz(k.c.x, k.level, k.c.y).with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)),
                NotShadowCaster,
                ChildOf(root),
            ));
        }
    }
    info!("подводные туннели: {} систем", all.len());
    spawned.0 = Some((seed, rev));
}

/// Растения системы `ci`, кроме тех, под которыми выкопан камень.
#[allow(clippy::too_many_arguments)]
fn spawn_flora(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    (glow, coral): (&Handle<FoliageMaterial>, &Handle<FoliageMaterial>),
    c: &Cave,
    ci: usize,
    all: &[flora::Glow],
    seed: u32,
    root: Entity,
) {
    let keep: Vec<bool> = all.iter().map(|g| attached(c, g.at, g.n)).collect();
    let glows: Vec<flora::Glow> = all.iter().zip(&keep).filter(|(_, k)| **k).map(|(g, _)| *g).collect();
    let (glow_mesh, coral_mesh) = flora::mesh(all, seed, |i| keep[i]);
    if let Some(me) = glow_mesh {
        commands.spawn((FloraPart(ci), Mesh3d(meshes.add(me)), MeshMaterial3d(glow.clone()), Transform::IDENTITY, NotShadowCaster, ChildOf(root)));
    }
    if let Some(me) = coral_mesh {
        commands.spawn((FloraPart(ci), Mesh3d(meshes.add(me)), MeshMaterial3d(coral.clone()), Transform::IDENTITY, NotShadowCaster, ChildOf(root)));
    }
    for (i, g) in glows.iter().filter(|g| g.kind == flora::Kind::Coral).enumerate() {
        let at = flora::coral_top(g);
        let top = c.ceiling_above(at);
        commands.spawn((FloraPart(ci), Vent { top, next: i as f32 * 0.37 % 2.0 }, Transform::from_translation(at), Visibility::Inherited, ChildOf(root)));
    }
    for (i, (at, hue)) in flora::lights(&glows, LIGHT_APART).into_iter().enumerate() {
        let [r, g, b] = flora::GLOW[hue];
        commands.spawn((
            FloraPart(ci),
            GlowLight { phase: i as f32 * 1.7 },
            PointLight { color: Color::srgb(r, g, b), intensity: LIGHT_POWER, range: LIGHT_RANGE, shadow_maps_enabled: false, ..default() },
            Transform::from_translation(at),
            ChildOf(root),
        ));
    }
}

/// Удар киркой по стене туннеля: вынуть шар, дать камень, перестроить задетые куски стен.
#[allow(clippy::too_many_arguments)]
fn apply_digs(
    mut commands: Commands,
    time: Res<Time>,
    mut digs: MessageReader<SeaDig>,
    mut meshes: ResMut<Assets<Mesh>>,
    walls: Query<(Entity, &WallChunk)>,
    stone: Option<Res<StoneMats>>,
    roots: Query<(Entity, &CaveRoot)>,
    rock: Option<Res<RockMat>>,
    mut debris: ResMut<crate::mining::debris::DebrisAssets>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut gain: MessageWriter<crate::inventory::Gain>,
    mut used: MessageWriter<crate::inventory::ToolUsed>,
    mut notice: ResMut<crate::inventory::Notice>,
    mut bank: Local<f32>,
    (parts, mut dug): (Query<(Entity, &FloraPart)>, MessageWriter<SeaDug>),
) {
    let mut rng = crate::mining::debris::Rng(0x5EA_D16 ^ (time.elapsed_secs() * 1000.0) as u64);
    for d in digs.read() {
        if !d.remote {
            debris.sparks(&mut commands, &mut materials, &mut rng, d.at, -d.dir, 3);
        }
        // Шар чуть дальше точки попадания: выемка идёт вглубь камня.
        let before = caves();
        let center = if d.remote { d.at } else { d.at + d.dir * (DIG_R * 0.45) };
        let Some((ci, got, chunks)) = dig(center, DIG_R) else {
            if !d.remote {
                notice.0 = Some("Ближе к дну моря не копнуть: там держит свод".into());
            }
            continue;
        };
        if !d.remote {
            crate::net::world_sync::note_cave_dig(false, center);
        }
        let all = caves();
        let cave = &all[ci];
        dug.write(SeaDug { at: center });
        // Растения, под которыми только что выкопали камень, пропадают: система пересобирает свои.
        let glows = all_glows();
        let lost = glows[ci].iter().any(|g| g.at.distance(center) < DIG_R + 1.5 && attached(&before[ci], g.at, g.n) && !attached(cave, g.at, g.n));
        drop(before);
        if lost
            && let (Some(mats), Some((root, _))) = (&rock, roots.iter().find(|(_, r)| r.1 == ci))
        {
            for (e, p) in &parts {
                if p.0 == ci {
                    commands.entity(e).despawn();
                }
            }
            spawn_flora(&mut commands, &mut meshes, (&mats.1, &mats.2), cave, ci, &glows[ci], terrain::world_seed(), root);
        }
        if let (Some(rock), Some(stone), Some((root, _))) = (&rock, &stone, roots.iter().find(|(_, r)| r.1 == ci)) {
            let vol = cave.to_volume();
            for ch in chunks {
                for (e, w) in &walls {
                    if w.0 == ci && w.1 == ch {
                        commands.entity(e).despawn();
                    }
                }
                spawn_walls(&mut commands, &mut meshes, &rock.0, stone, cave, &vol, ci, ch, root);
            }
        }
        if d.remote {
            continue;
        }
        used.write(crate::inventory::ToolUsed { tool: crate::inventory::Tool::Pickaxe });
        *bank += got * 0.6;
        let n = bank.floor();
        if n >= 1.0 {
            *bank -= n;
            gain.write(crate::inventory::Gain {
                item: crate::inventory::Item::Stone,
                count: (n as u32).min(3) + u32::from(d.lucky),
                at: d.at,
                wear: 0,
                mods: None,
            });
        }
        debris.burst(
            &mut commands,
            &mut materials,
            &mut rng,
            crate::mining::debris::Burst {
                at: d.at - d.dir * 0.1,
                spread: Vec3::splat(0.25),
                count: 10,
                colors: vec![[0.55, 0.52, 0.46], [0.42, 0.44, 0.46], [0.66, 0.62, 0.54]],
                size: (0.06, 0.16),
                speed: 1.6,
                up: 0.8,
                push: -d.dir * 0.8,
                life: 1.6,
            },
        );
    }
}

/// Рисуем только систему рядом с игроком (огни далёких не считаются вовсе).
fn show_near(player: Query<&Transform, With<Player>>, mut roots: Query<(&CaveRoot, &mut Visibility)>) {
    let Ok(p) = player.single() else { return };
    for (r, mut v) in &mut roots {
        let want = if r.0.distance(p.translation.xz()) < SHOW_FROM { Visibility::Inherited } else { Visibility::Hidden };
        v.set_if_neq(want);
    }
}

/// Пузырьки из кораллов: каждый коралл рядом с игроком выпускает пузырёк раз в 0,4–1,2 с.
#[allow(clippy::too_many_arguments)]
fn bubbles(
    mut commands: Commands,
    time: Res<Time>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    mut vents: Query<(&mut Vent, &Transform, &InheritedVisibility)>,
    mut list: Query<(Entity, &CoralBubble, &mut Transform), Without<Vent>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut res: Local<Option<(Handle<Mesh>, Handle<StandardMaterial>)>>,
) {
    let Ok(cam) = camera.single() else { return };
    let eye = cam.translation();
    let now = time.elapsed_secs();
    let dt = time.delta_secs();
    let (mesh, mat) = res
        .get_or_insert_with(|| {
            (
                meshes.add(Sphere::new(1.0).mesh().ico(1).unwrap()),
                mats.add(StandardMaterial { base_color: Color::srgba(0.85, 0.97, 1.0, 0.55), emissive: LinearRgba::rgb(0.15, 0.25, 0.28), alpha_mode: AlphaMode::Blend, ..default() }),
            )
        })
        .clone();
    for (mut v, tf, vis) in &mut vents {
        if !vis.get() || tf.translation.distance_squared(eye) > 30.0 * 30.0 || now < v.next {
            continue;
        }
        let h = plan::hash3((now * 10.0) as i32, tf.translation.x as i32, tf.translation.z as i32, 0xB0B);
        let f = (h % 1000) as f32 / 1000.0;
        v.next = now + 0.4 + f * 0.8;
        let size = 0.025 + f * 0.035;
        commands.spawn((
            CoralBubble { top: v.top, phase: f * 6.0, speed: 0.5 + f * 0.4 },
            Mesh3d(mesh.clone()),
            MeshMaterial3d(mat.clone()),
            Transform::from_translation(tf.translation + Vec3::new(f - 0.5, 0.0, 0.5 - f) * 0.15).with_scale(Vec3::splat(size)),
            NotShadowCaster,
        ));
    }
    for (e, b, mut tf) in &mut list {
        let wob = Vec3::new((now * 3.0 + b.phase).sin(), 0.0, (now * 2.6 + b.phase).cos()) * 0.12;
        let flow = current(tf.translation) * 0.6;
        tf.translation += (Vec3::Y * b.speed + wob + flow) * dt;
        // Поднимаясь, пузырёк чуть растёт.
        tf.scale *= 1.0 + 0.08 * dt;
        if tf.translation.y > b.top - 0.05 || tf.translation.distance_squared(eye) > 40.0 * 40.0 {
            commands.entity(e).despawn();
        }
    }
}

/// Огни флоры медленно «дышат».
fn pulse(time: Res<Time>, mut lights: Query<(&GlowLight, &mut PointLight)>) {
    let t = time.elapsed_secs();
    for (g, mut l) in &mut lights {
        l.intensity = LIGHT_POWER * (0.8 + 0.2 * (t * 0.9 + g.phase).sin());
    }
}

/// Муть: пылинки висят в воде вокруг глаз под дном и медленно плывут.
#[derive(Component)]
struct Speck(Vec3);

const SPECKS: usize = 70;
const SPECK_BOX: f32 = 6.0;

fn specks(
    mut commands: Commands,
    time: Res<Time>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    mut list: Query<(&mut Speck, &mut Transform, &mut Visibility)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut made: Local<bool>,
) {
    let Ok(cam) = camera.single() else { return };
    let eye = cam.translation();
    let on = under_bed(eye) > 0.8;
    if !*made {
        if !on {
            return;
        }
        *made = true;
        let mesh = meshes.add(Sphere::new(0.028).mesh().ico(1).unwrap_or_else(|_| Cuboid::new(0.05, 0.05, 0.05).into()));
        let mat = mats.add(StandardMaterial { base_color: Color::srgba(0.75, 0.95, 0.9, 0.85), alpha_mode: AlphaMode::Blend, unlit: true, ..default() });
        let mut r = plan::Rng::new(0x5BEC);
        for _ in 0..SPECKS {
            let off = Vec3::new(r.range(-1.0, 1.0), r.range(-1.0, 1.0), r.range(-1.0, 1.0)) * SPECK_BOX;
            let drift = Vec3::new(r.range(-0.08, 0.08), r.range(-0.02, 0.06), r.range(-0.08, 0.08));
            commands.spawn((Speck(drift), Mesh3d(mesh.clone()), MeshMaterial3d(mat.clone()), Transform::from_translation(eye + off), NotShadowCaster));
        }
        return;
    }
    let dt = time.delta_secs();
    for (s, mut tf, mut vis) in &mut list {
        vis.set_if_neq(if on { Visibility::Inherited } else { Visibility::Hidden });
        if !on {
            continue;
        }
        // В течении муть несёт вместе с водой и вытягивает чёрточками.
        let flow = current(tf.translation);
        tf.translation += (s.0 + flow) * dt;
        let k = flow.length();
        if k > 0.1 {
            tf.rotation = Quat::from_rotation_arc(Vec3::Z, flow / k);
            tf.scale = Vec3::new(1.0, 1.0, 1.0 + k * 3.0);
        } else {
            tf.scale = Vec3::ONE;
        }
        // Ушла из коробки вокруг глаз — появляется с другой стороны.
        let d = tf.translation - eye;
        let w = |v: f32| if v > SPECK_BOX { v - 2.0 * SPECK_BOX } else if v < -SPECK_BOX { v + 2.0 * SPECK_BOX } else { v };
        tf.translation = eye + Vec3::new(w(d.x), w(d.y), w(d.z));
    }
}

/// Под дном темно: солнце гаснет, туман сине-чёрный и ближе.
fn ambience(
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    mut fog: Query<&mut DistanceFog, With<PlayerCamera>>,
    mut ambient: ResMut<GlobalAmbientLight>,
    mut sun: Query<&mut DirectionalLight>,
    mut overlay: Query<&mut BackgroundColor, With<crate::water::UnderwaterOverlay>>,
) {
    let Ok(cam) = camera.single() else {
        return;
    };
    let u = ((under_bed(cam.translation()) - 0.5) / 4.0).clamp(0.0, 1.0);
    // Пиксельный дизеринг экрана в туннелях (pixel.wesl), снаружи выключен.
    crate::pixel::set_dither(u);
    if u <= 0.0 {
        return;
    }
    for mut l in &mut sun {
        l.illuminance *= 1.0 - 0.9 * u;
    }
    ambient.brightness += (800.0 - ambient.brightness) * u;
    ambient.color = ambient.color.mix(&Color::srgb(0.85, 0.92, 1.0), u);
    // Синяя заливка моря в тёмных ходах лишняя: почти убираем, туман почти чёрный.
    for mut bg in &mut overlay {
        let a = bg.0.alpha();
        bg.0 = bg.0.mix(&Color::srgb(0.02, 0.08, 0.08), u).with_alpha(a * (1.0 - 0.85 * u));
    }
    for mut f in &mut fog {
        f.color = f.color.mix(&Color::srgb(0.01, 0.025, 0.03), u);
        if let FogFalloff::Linear { start, end } = &mut f.falloff {
            *start *= 1.0 - u;
            *end += (48.0 - *end) * u;
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    /// Кирка вынимает камень в стене хода, но не у дна моря; раскопки переживают
    /// пересборку туннелей (как при загрузке сохранения).
    #[test]
    fn pickaxe_carves_wall_and_survives_rebuild() {
        let _g = terrain::lock_seed(12345);
        set_digs(terrain::world_seed(), Vec::new());
        let all = caves();
        let c = &all[0];
        // Точка в камне у хода: от середины первого отрезка вбок, пока не камень.
        // Самый глубокий ход: у дна моря копать нельзя.
        let s = *c.segs.iter().max_by(|a, b| c.under_bed((a.a + a.b) * 0.5).total_cmp(&c.under_bed((b.a + b.b) * 0.5))).unwrap();
        let mid = (s.a + s.b) * 0.5;
        let side = (s.b - s.a).cross(Vec3::Y).normalize();
        let mut q = mid;
        while !solid(q) {
            q += side * 0.1;
        }
        let at = q + side * 0.5;
        assert!(solid(at), "в стене камень");
        let (_, got, chunks) = dig(at, 1.0).expect("кирка вынимает камень");
        assert!(got > 0.0 && !chunks.is_empty());
        assert!(!solid(at), "после удара там вода");
        assert_eq!(digs().len(), 1);
        // Пересборка с теми же раскопками.
        set_digs(terrain::world_seed(), digs());
        assert!(!solid(at), "раскопка восстановилась");
        // У дна моря не копается.
        let e = c.entrances[0];
        let near_bed = Vec3::new(e.x + 4.0, c.bed_at(e.x + 4.0, e.z) - 0.6, e.z);
        let before = solid(near_bed);
        let _ = dig(near_bed, 1.0);
        assert_eq!(solid(near_bed), before, "под самым дном не копается");
        set_digs(terrain::world_seed(), Vec::new());
    }

    /// Нетронутые растения и выступы руды держатся за камень; выкопали камень под
    /// растением — оно больше не держится.
    #[test]
    #[ignore]
    fn print_wall_flora_pose() {
        let _g = terrain::lock_seed(0);
        let all = pristine();
        for (ci, g) in all_glows().iter().enumerate().flat_map(|(ci, v)| v.iter().map(move |g| (ci, *g))) {
            let c = &all[ci];
            let eye = g.at + g.n * 2.2;
            if g.n.y.abs() > 0.4 || c.under_bed(g.at) < 3.0 || c.density(eye) > -0.5 || g.kind == flora::Kind::Moss {
                continue;
            }
            let mut t = c.clone();
            if t.carve(g.at - g.n * 0.6, 1.0).0 <= 0.0 || attached(&t, g.at, g.n) {
                continue;
            }
            let d = -g.n;
            let yaw = (-d.x).atan2(-d.z).to_degrees();
            let pitch = d.y.asin().to_degrees();
            println!("POSE {:.2},{:.2},{:.2},{:.0},{:.0}", eye.x, eye.y, eye.z, yaw, pitch);
            return;
        }
    }

    #[test]
    fn flora_and_ores_fall_off_when_dug_under() {
        let _g = terrain::lock_seed(12345);
        set_digs(terrain::world_seed(), Vec::new());
        let all = caves();
        let glows = all_glows();
        for (ci, c) in all.iter().enumerate() {
            for g in &glows[ci] {
                assert!(attached(c, g.at, g.n), "растение {:?} висит в воде без раскопок", g.at);
            }
            for (_, _, tf) in ores::spots(&pristine()[ci], ci, terrain::world_seed()) {
                assert!(attached(c, tf.translation, tf.rotation * Vec3::Y), "выступ {:?} висит без раскопок", tf.translation);
            }
        }
        // Растение глубже 2,5 м под дном: копаем прямо под ним.
        let (ci, g) = glows
            .iter()
            .enumerate()
            .flat_map(|(ci, v)| v.iter().map(move |g| (ci, *g)))
            .find(|(ci, g)| all[*ci].under_bed(g.at) > 3.0 && all[*ci].clone().carve(g.at - g.n * 0.6, 1.0).0 > 0.0)
            .expect("есть растение, под которым копается");
        drop(all);
        assert!(dig(g.at - g.n * 0.6, 1.0).is_some());
        assert!(!attached(&caves()[ci], g.at, g.n), "после раскопки растение не держится");
        set_digs(terrain::world_seed(), Vec::new());
    }

    /// От поверхности моря до дна колодца над провалом: стены не толкают, свод не давит,
    /// пол ниже ног. Раньше над коробкой был «камень», и у её верха тело отбрасывало вбок.
    #[test]
    fn swim_down_into_every_hole() {
        let _g = terrain::lock_seed(12345);
        for c in caves().iter() {
            for e in &c.entrances {
                let mut y = crate::water::WATER_Y - 1.4;
                // До середины колодца (ниже он уходит вбок к ходу).
                while y > e.y - 3.0 {
                    let p = Vec3::new(e.x, y, e.z);
                    let push = collide(p, 0.3) - p;
                    assert!(push.length() < 0.05, "у входа {e:?} на высоте {y:.1} толкает на {push:?}");
                    let roof = ceiling(p).unwrap_or(p.y + 6.0);
                    assert!(roof > p.y + 2.2, "у входа {e:?} на высоте {y:.1} свод {roof:.1}");
                    assert!(crate::camp::mine::terrain_ground(p) < p.y - 0.5, "у входа {e:?} на высоте {y:.1} пол под ногами");
                    y -= 0.25;
                }
            }
        }
    }
}
