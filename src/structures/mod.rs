//! Постройки мира (Structures Update): старый колодец, заброшенная шахта, лагерь, вышка,
//! хижина, мост, склад шахтёров, станция Velora, руины на дне моря (`sunken.rs`), лодка (`boat.rs`).
//!
//! Места — от зерна мира (`sites.rs`), модели — кодом из гладких частей (`models.rs`, `geo.rs`).
//! Постройка ставится, когда её чанк подгружен (`world::stream`), и убирается вместе с ним;
//! одна на место, при новой подгрузке встаёт туда же. Сохраняется только, какие сундуки
//! построек уже выданы (`stocked`): сами сундуки дальше живут как обычные (`craft::SpawnPlaced`).

pub mod boat;
pub mod cabin;
pub mod collide;
pub mod fort;
pub mod geo;
pub mod holo;
pub mod hq;
pub mod king;
pub mod models;
pub mod pearls;
pub mod props;
pub mod reads;
pub mod rune_ui;
pub mod runes;
pub mod sdoor;
pub mod sites;
pub mod sunken;

use crate::craft::SpawnPlaced;
use crate::drops::{Aiming, Interact};
use crate::inventory::{CHEST_SLOTS, Inventory, Item, Notice, Stack};
use crate::player::{Player, PlayerCamera};
use crate::world::CHUNK;
use crate::world::stream::Stream;
use bevy::pbr::{ExtendedMaterial, Material, MaterialExtension, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;
use sites::{Kind, Site};
use std::collections::{HashMap, HashSet};
use std::f32::consts::FRAC_PI_2;

/// Ставится ближе этого к игроку (дальше туман), убирается дальше `HIDE`.
const SHOW: f32 = 250.0;
const HIDE: f32 = 300.0;

pub struct StructuresPlugin;

/// Узор материала поверх цвета вершин (structure_surface.wesl): дерево, ткань, металл, камень, верёвка.
#[derive(Asset, AsBindGroup, TypePath, Clone, Debug, Default)]
pub struct StructureSurface {
    /// x: дизеринг света в ходах шахты (0 — нет, 1 — полный), yzw: начало ходов — направление вглубь
    /// (x, z мира) и сдвиг; снаружи этой плоскости дизеринга нет. Ставит `mine_dither`.
    #[uniform(100)]
    pub mine: Vec4,
}

impl MaterialExtension for StructureSurface {
    fn fragment_shader() -> ShaderRef {
        "shaders/structure_surface.wesl".into()
    }
}

pub type StructureMat = ExtendedMaterial<StandardMaterial, StructureSurface>;

/// Стекло окон (window.wesl), по образцу воды: прозрачное (видно сцену за ним) или с
/// нарисованной комнатой за ним (окна сплошных блоков), отражение неба, солнечный блик.
/// Режим — вид материала вершины: `Geo::kind` 0 — прозрачное, 1 — комната, 2 — комната с картиной.
#[derive(ShaderType, Clone, Default, Debug)]
pub struct WindowUniform {
    pub sun: Vec4,
    pub sky: Vec4,
    pub top: Vec4,
    pub horizon: Vec4,
    pub fog_color: Vec4,
}

#[derive(Asset, AsBindGroup, TypePath, Clone, Debug, Default)]
pub struct WindowMaterial {
    #[uniform(0)]
    pub uniform: WindowUniform,
    /// Картина в рамке для комнат режима 2 (`assets/textures/posters/picture.png`).
    #[texture(1)]
    #[sampler(2)]
    picture: Option<Handle<Image>>,
}

impl Material for WindowMaterial {
    fn fragment_shader() -> ShaderRef {
        "shaders/window.wesl".into()
    }
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Opaque
    }
    /// Как вода: стекло само смешивает то, что за ним, с отражением.
    fn reads_view_transmission_texture(&self) -> bool {
        true
    }
    fn enable_prepass() -> bool {
        false
    }
    fn enable_shadows() -> bool {
        false
    }
    fn specialize(
        _pipeline: &bevy::pbr::MaterialPipeline,
        descriptor: &mut bevy::render::render_resource::RenderPipelineDescriptor,
        _layout: &bevy::mesh::MeshVertexBufferLayoutRef,
        _key: bevy::pbr::MaterialPipelineKey<Self>,
    ) -> Result<(), bevy::render::render_resource::SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

pub type WindowMat = WindowMaterial;

/// Во сколько раз светящиеся части ярче белого (для bloom камеры).
pub const GLOW: f32 = 6.0;

/// Материал окон (цвет стекла — цвет вершин, режим — вид материала).
pub fn new_window_material(wmats: &mut Assets<WindowMaterial>) -> Handle<WindowMaterial> {
    wmats.add(WindowMaterial::default())
}

/// Солнце, небо и туман для стёкол (как у воды в `water::update_material`).
fn window_uniform(
    state: Res<crate::sky::SkyState>,
    camera: Query<&bevy::pbr::DistanceFog, With<PlayerCamera>>,
    mut wmats: ResMut<Assets<WindowMaterial>>,
    assets: Res<AssetServer>,
    mut picture: Local<Option<Handle<Image>>>,
) {
    let picture = picture.get_or_insert_with(|| assets.load("textures/posters/picture.png")).clone();
    let lin = |c: [f32; 3]| crate::sky::srgb(c).to_linear().to_vec4();
    let (mut fog_color, mut start, mut end) = (lin(state.horizon), crate::sky::FOG_START, crate::sky::FOG_END);
    if let Ok(fog) = camera.single() {
        fog_color = fog.color.to_linear().to_vec4();
        if let bevy::pbr::FogFalloff::Linear { start: a, end: b } = fog.falloff {
            (start, end) = (a, b);
        }
    }
    let (dir, k) = if state.sun_height > -0.05 { (state.sun_dir, 0.3 + 0.7 * state.day) } else { (state.moon_dir, 0.25 * state.stars) };
    let k = k * state.light().1 * (1.0 - 0.6 * state.overcast);
    let u = WindowUniform { sun: dir.extend(k), sky: Vec4::new(state.day, start, end, 0.0), top: lin(state.top), horizon: lin(state.horizon), fog_color };
    for (_, m) in wmats.iter_mut() {
        m.uniform = u.clone();
        if m.picture.is_none() {
            m.picture = Some(picture.clone());
        }
    }
}

impl Plugin for StructuresPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((MaterialPlugin::<StructureMat>::default(), MaterialPlugin::<WindowMat>::default(), MaterialPlugin::<holo::HoloMat>::default()))
            .add_systems(PostUpdate, window_uniform)
            .init_resource::<Spawned>()
            .init_resource::<Stocked>()
            .init_resource::<sdoor::DoorsOpen>()
            .init_resource::<props::BrokenProps>()
            .init_resource::<props::Ride>()
            .init_resource::<props::CartSparks>()
            .init_resource::<props::CartFeel>()
            .init_resource::<props::SleepFade>()
            .init_resource::<props::PlacedProps>()
            .init_resource::<props::BedSpawn>()
            .init_resource::<props::PropAssets>()
            .init_resource::<props::BarrelStores>()
            .add_systems(
                Update,
                (
                    sync,
                    // До загрузки сохранения метки «уже выдано» пустые: вещи построек вставали бы второй раз.
                    stock.after(sync).run_if(crate::menu::playing).run_if(crate::save::world_ready),
                    flicker,
                    (veil, fort::show),
                    aim_well.in_set(Aiming),
                    throw_coin.run_if(crate::menu::playing).run_if(crate::chat::chat_closed).run_if(crate::inventory::inventory_closed).after(Aiming),
                    falling_coins,
                    props::aim.in_set(Aiming),
                    props::hit.run_if(crate::menu::playing),
                    props::push.run_if(crate::menu::playing),
                    props::roll.run_if(crate::menu::playing).after(crate::player::PlayerSystems::Move),
                    (mine_dither, hearth_fire),
                    props::wobble,
                    props::sleep.run_if(crate::menu::playing).after(Aiming),
                    props::sleep_fade,
                    props::show_placed,
                    props::open_barrel.run_if(crate::menu::playing).after(Aiming),
                    props::keep_barrels,
                    props::place.run_if(crate::menu::playing).run_if(crate::chat::chat_closed),
                    place_cmd,
                ),
            )
            .add_systems(Update, props::sparks.after(props::roll).after(props::ride))
            .add_systems(Update, (reads::command, reads::aim.in_set(Aiming), reads::act.run_if(crate::menu::playing).run_if(crate::chat::chat_closed).run_if(crate::inventory::inventory_closed).after(Aiming)))
            .init_resource::<holo::Texts>()
            .init_resource::<holo::Editor>()
            .add_systems(PreUpdate, holo::type_text.after(bevy::input::InputSystems))
            .add_systems(Update, (holo::finish.run_if(crate::menu::playing), holo::draw_editor))
            .add_systems(Startup, (holo::setup, king::setup, pearls::setup))
            .add_systems(Update, (rune_ui::open, rune_ui::animate).chain())
            .add_systems(Update, (pearls::dress, pearls::spin, pearls::vanish, pearls::hand_light, pearls::hit.run_if(crate::menu::playing)))
            .add_systems(Update, (king::dress, king::breathe, king::spores.run_if(crate::menu::in_world), king::alive.run_if(crate::menu::in_world)))
            .add_systems(
                Update,
                (
                    holo::aim.in_set(Aiming),
                    holo::act.run_if(crate::menu::playing).run_if(crate::inventory::inventory_closed).after(Aiming),
                    holo::run.after(holo::act),
                    holo::dress,
                    holo::blink,
                    holo::vanish,
                    holo::hit.run_if(crate::menu::playing),
                ),
            )
            .add_systems(Update, props::bed_grass)
            .add_systems(Update, (sdoor::aim.in_set(Aiming), sdoor::toggle.run_if(crate::menu::playing).after(Aiming), sdoor::swing))
            .add_systems(
                Update,
                props::ride
                    .run_if(crate::menu::playing)
                    .after(Aiming)
                    .after(crate::player::PlayerSystems::Move)
                    .before(crate::player::PlayerSystems::Camera),
            );
    }
}

/// /place <постройка> [вариант]: поставить перед собой (вход к игроку), рельеф выравнивается.
fn place_cmd(
    time: Res<Time>,
    mut cmds: MessageReader<crate::chat::ChatCommand>,
    player: Query<&Transform, With<Player>>,
    mut chat: ResMut<crate::chat::ChatState>,
    mut ground: MessageWriter<crate::world::GroundChanged>,
) {
    for crate::chat::ChatCommand(c) in cmds.read() {
        let w: Vec<&str> = c.split_whitespace().collect();
        let (id, variant) = match w.as_slice() {
            ["place", id] => (*id, None),
            ["place", id, v] => (*id, v.parse::<u8>().ok()),
            _ => continue,
        };
        let Some(kind) = Kind::from_id(id) else { continue };
        let Ok(p) = player.single() else { continue };
        if variant.is_some_and(|v| v == 0 || v > kind.variants()) {
            chat.reply(format!("У {} вариантов: {}", kind.title(), kind.variants()), time.elapsed_secs());
            continue;
        }
        let fwd = (p.rotation * Vec3::NEG_Z).xz().normalize_or(Vec2::NEG_Y);
        let (c, h) = kind.pad();
        let dist = h.length() + c.length() + 4.0 + if kind == Kind::Bridge { 6.0 } else { 0.0 };
        // Поворот четвертями: «перед» постройки (−z в её осях) смотрит на игрока.
        let ang = (-fwd).x.atan2(-(-fwd).y);
        let turn = ((ang / FRAC_PI_2).round() as i32).rem_euclid(4) as u8;
        let site = sites::place(kind, variant, p.translation.xz() + fwd * dist, turn);
        let (lo, hi) = site.reach();
        let mut chunks = Vec::new();
        for z in (lo.y.floor() as i32..=hi.y.ceil() as i32).step_by(8) {
            for x in (lo.x.floor() as i32..=hi.x.ceil() as i32).step_by(8) {
                crate::world::chunks_of_node(x, z, &mut chunks);
            }
        }
        ground.write(crate::world::GroundChanged(chunks));
        chat.reply(format!("Поставлено: {} (вариант {}) у {:.0} {:.0} {:.0}", kind.title(), site.variant(), site.pos.x, site.level, site.pos.y), time.elapsed_secs());
    }
}

/// Корень поставленной постройки.
#[derive(Component)]
pub struct StructureRoot(pub Kind);

/// Материал построек: свет StandardMaterial и узор по материалу.
pub fn new_material(smats: &mut Assets<StructureMat>) -> Handle<StructureMat> {
    smats.add(ExtendedMaterial {
        base: StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.9, reflectance: 0.12, double_sided: true, cull_mode: None, ..default() },
        extension: StructureSurface::default(),
    })
}

/// Темнота в проходе шахты: видна, пока игрок снаружи (в траншее или на поверхности).
#[derive(Component)]
struct Veil(Site);

fn veil(player: Query<&Transform, With<Player>>, mut q: Query<(&Veil, &mut Visibility)>) {
    let Ok(p) = player.single() else { return };
    for (v, mut vis) in &mut q {
        let l = v.0.to_local(p.translation.xz());
        let inside = l.y > sites::TRENCH_LEN + 0.2 && p.translation.y < v.0.level - 1.0;
        let want = if inside { Visibility::Hidden } else { Visibility::Inherited };
        if *vis != want {
            *vis = want;
        }
    }
}

/// Огонь фонаря, слегка мерцает.
#[derive(Component)]
struct Flicker {
    base: f32,
    phase: f32,
}

/// Монетка летит в колодец.
#[derive(Component)]
struct FallingCoin {
    vel: Vec3,
    /// Середина колодца у земли и низ ведра (если висит).
    well: Vec3,
    bucket: Option<Vec3>,
    /// Уже в стволе: стенки держат.
    inside: bool,
    /// Лежит в ведре: сколько секунд.
    rest: Option<f32>,
}

/// Чем кончился шаг монетки.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum CoinStep {
    Fly,
    /// Звякнула о край или бок ведра.
    Clang,
    Bucket,
    Water,
}

/// Ведро: верх, внутренний и внешний радиус (с запасом на монетку).
const BUCKET_TOP: f32 = 0.31;
const BUCKET_IN: f32 = 0.125;
const BUCKET_OUT: f32 = 0.2;
/// Радиус ствола для монетки.
const WELL_IN: f32 = 0.62;
const COIN_G: f32 = 9.8;

/// Шаг полёта: ведро, стенки, вода.
fn coin_step(c: &mut FallingCoin, pos: &mut Vec3, dt: f32) -> CoinStep {
    let old = *pos;
    c.vel.y -= COIN_G * dt;
    *pos += c.vel * dt;
    let mut out = CoinStep::Fly;
    if let Some(b) = c.bucket {
        let top = b.y + BUCKET_TOP;
        let flat = |p: Vec3| p.xz() - b.xz();
        let (was, now) = (flat(old).length(), flat(*pos).length());
        if old.y >= top && pos.y < top && now >= BUCKET_IN && now < BUCKET_OUT {
            // В край: подскок и в сторону от середины ведра.
            let away = flat(*pos).normalize_or(Vec2::X) * 0.7;
            pos.y = top;
            c.vel = Vec3::new(c.vel.x * 0.3 + away.x, c.vel.y.abs() * 0.4 + 0.5, c.vel.z * 0.3 + away.y);
            out = CoinStep::Clang;
        } else if pos.y < top && pos.y > b.y - 0.02 {
            if now < BUCKET_IN || was < BUCKET_IN {
                // Внутри ведра: стенки держат, дно ловит.
                let f = flat(*pos).clamp_length_max(BUCKET_IN - 0.03);
                pos.x = b.x + f.x;
                pos.z = b.z + f.y;
                c.vel.x *= 0.8;
                c.vel.z *= 0.8;
                if pos.y <= b.y + 0.055 {
                    pos.y = b.y + 0.055;
                    return CoinStep::Bucket;
                }
            } else if now < BUCKET_OUT {
                // Сбоку о стенку.
                let n = flat(*pos).normalize_or(Vec2::X);
                pos.x = b.x + n.x * BUCKET_OUT;
                pos.z = b.z + n.y * BUCKET_OUT;
                let v = c.vel.xz();
                let v = v - n * (v.dot(n).min(0.0) * 1.5);
                (c.vel.x, c.vel.z) = (v.x, v.y);
            }
        }
    }
    // Стенки ствола.
    let off = pos.xz() - c.well.xz();
    if pos.y < c.well.y + 1.0 {
        c.inside |= off.length() < WELL_IN;
        if c.inside && off.length() > WELL_IN {
            let n = off.normalize_or(Vec2::X);
            pos.x = c.well.x + n.x * WELL_IN;
            pos.z = c.well.z + n.y * WELL_IN;
            let v = c.vel.xz();
            let v = v - n * (v.dot(n).max(0.0) * 1.4);
            (c.vel.x, c.vel.z) = (v.x, v.y);
        }
    }
    if pos.y < c.well.y + models::WELL_WATER {
        return CoinStep::Water;
    }
    out
}

/// Скорость броска: за `T` секунд монетка прилетает в точку над стволом.
fn coin_throw(from: Vec3, to: Vec3) -> Vec3 {
    const T: f32 = 0.45;
    (to - from) / T + Vec3::Y * COIN_G * T * 0.5
}

struct Cached {
    body: Handle<Mesh>,
    glow: Option<Handle<Mesh>>,
    glass: Option<Handle<Mesh>>,
    veil: Option<Handle<Mesh>>,
    props: Vec<(models::PropSpec, Handle<Mesh>, Vec3)>,
    lights: Vec<(Vec3, Color, f32)>,
    fires: Vec<(Vec3, f32)>,
    chests: Vec<models::ChestSpec>,
    placed: Vec<(Item, Vec3, f32)>,
    beds: Vec<(Vec3, Vec3)>,
    reads: Vec<(Vec3, u8, &'static str)>,
    holos: Vec<Vec3>,
    pearls: Vec<(Vec3, Item, f32)>,
    /// Внутренность крепости: меш, свечение, огни.
    #[allow(clippy::type_complexity)]
    inner: Option<(Handle<Mesh>, Handle<Mesh>, Vec<(Vec3, Color, f32)>)>,
    /// Двери: полотно, ось петель, поворот, размер.
    doors: Vec<(Handle<Mesh>, Vec3, f32, Vec2)>,
}

#[derive(Resource, Default)]
struct Spawned {
    seed: u32,
    map: HashMap<u32, Entity>,
    /// Отдельные вещи поставленных построек.
    props: HashMap<u32, Vec<Entity>>,
    cache: HashMap<u32, Cached>,
    mats: Option<(Handle<StructureMat>, Handle<StandardMaterial>)>,
    veil_mat: Option<Handle<StandardMaterial>>,
    window_mat: Option<Handle<WindowMat>>,
    coin: Option<Handle<Mesh>>,
}

/// Метка в `Stocked`: обычные постройки места (костёр) уже поставлены.
const PLACED_BIT: u32 = 1 << 31;

/// Места, чьи сундуки уже выданы (сохраняется).
#[derive(Resource, Default)]
pub struct Stocked(pub HashSet<u32>);

fn chunk_of(p: Vec2) -> IVec2 {
    (p / CHUNK as f32).floor().as_ivec2()
}

/// Перевести точку и поворот из осей постройки в мир.
fn to_world(site: &Site, local: Vec3) -> Vec3 {
    site.origin() + site.rot() * local
}

/// Остальное для `sync`: сломанные вещи, вещи, запасы бочек.
type SyncExtra<'w, 's> = (Res<'w, props::BrokenProps>, Query<'w, 's, &'static props::Prop>, ResMut<'w, props::BarrelStores>);

#[allow(clippy::too_many_arguments)]
fn sync(
    mut commands: Commands,
    mut sp: ResMut<Spawned>,
    stream: Res<Stream>,
    player: Query<&Transform, With<Player>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut smats: ResMut<Assets<StructureMat>>,
    mut wmats: ResMut<Assets<WindowMat>>,
    (broken, prop_q, mut stores): SyncExtra,
    mut doors_open: ResMut<sdoor::DoorsOpen>,
) {
    let seed = crate::world::terrain::world_seed();
    if sp.seed != seed {
        // Новый мир: старые постройки и их коробки убрать.
        for (_, e) in sp.map.drain() {
            if let Ok(mut ec) = commands.get_entity(e) {
                ec.despawn();
            }
        }
        for (_, list) in sp.props.drain() {
            props::despawn(&mut commands, &list, &prop_q);
        }
        sp.cache.clear();
        collide::clear();
        for k in doors_open.0.drain() {
            collide::set_prop(k, None);
        }
        sp.seed = seed;
    }
    let Ok(ptf) = player.single() else { return };
    let at = ptf.translation.xz();
    let list = sites::all();
    // Убрать далёкие и те, чей чанк выгружен.
    let gone: Vec<u32> = sp
        .map
        .keys()
        .copied()
        .filter(|id| sites::by_id(&list, *id).is_none_or(|s| s.pos.distance(at) > HIDE || !stream.loaded(chunk_of(s.pos))))
        .collect();
    for id in gone {
        if let Some(e) = sp.map.remove(&id)
            && let Ok(mut ec) = commands.get_entity(e)
        {
            ec.despawn();
        }
        if let Some(list) = sp.props.remove(&id) {
            props::despawn(&mut commands, &list, &prop_q);
        }
    }
    // Поставить ближайшую недостающую (по одной за кадр: модель строится заметное время).
    let Some(site) = list
        .iter()
        .filter(|s| !sp.map.contains_key(&s.id) && s.pos.distance(at) < SHOW && stream.loaded(chunk_of(s.pos)))
        .min_by(|a, b| a.pos.distance_squared(at).total_cmp(&b.pos.distance_squared(at)))
        .copied()
    else {
        return;
    };
    if sp.mats.is_none() {
        let body = new_material(&mut smats);
        // Ярче белого (HDR): так их подхватывает bloom камеры, остальное — нет.
        let glow = mats.add(StandardMaterial { base_color: Color::linear_rgb(GLOW, GLOW, GLOW), unlit: true, ..default() });
        sp.mats = Some((body, glow));
    }
    if let std::collections::hash_map::Entry::Vacant(slot) = sp.cache.entry(site.id) {
        let m = models::build(&site);
        // Коробки — в мир (поворот четвертями: остаются вдоль осей).
        let boxes = m
            .body
            .solids
            .iter()
            .map(|(lo, hi)| {
                let (a, b) = (to_world(&site, *lo), to_world(&site, *hi));
                (a.min(b), a.max(b))
            })
            .collect();
        collide::register(site.id, boxes);
        let glow = (!m.glow.is_empty()).then(|| meshes.add(m.glow.build()));
        let glass = (!m.glass.is_empty()).then(|| meshes.add(m.glass.build()));
        let veil = (!m.veil.is_empty()).then(|| meshes.add(m.veil.build()));
        let props = m
            .props
            .iter()
            .enumerate()
            .map(|(i, spec)| {
                let (g, half) = models::prop_geo(spec, site.seed ^ (i as u64 + 7).wrapping_mul(0x2545_F491));
                (spec.clone(), meshes.add(g.build()), half)
            })
            .collect();
        let doors = m.doors.iter().map(|(at, yaw, size)| (meshes.add(sdoor::mesh(*size)), *at, *yaw, *size)).collect();
        let inner = m.inner.map(|i| (meshes.add(i.body.build()), meshes.add(i.glow.build()), i.lights));
        slot.insert(Cached { inner, holos: m.holos, pearls: m.pearls, body: meshes.add(m.body.build()), glow, glass, veil, props, lights: m.lights, fires: m.fires, chests: m.chests, placed: m.placed, beds: m.beds, reads: m.reads, doors });
    }
    let (body_mat, glow_mat) = sp.mats.clone().expect("материалы есть");
    let veil_mat = sp
        .veil_mat
        .get_or_insert_with(|| {
            mats.add(StandardMaterial {
                base_color: Color::srgba(0.0, 0.0, 0.0, 0.32),
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            })
        })
        .clone();
    let window_mat = sp.window_mat.get_or_insert_with(|| new_window_material(&mut wmats)).clone();
    // Шахта с лифтом: площадка в стволе (её высоту двигает `camp::oldlift`).
    let cage = (site.mine_floors() > 1).then(|| meshes.add(models::lift_cage().build()));
    let c = &sp.cache[&site.id];
    let root = commands
        .spawn((StructureRoot(site.kind), Transform::from_translation(site.origin()).with_rotation(site.rot()), Visibility::default()))
        .with_children(|p| {
            p.spawn((Mesh3d(c.body.clone()), MeshMaterial3d(body_mat.clone())));
            if let Some(mesh) = &cage {
                let s = sites::LIFT_SHAFT;
                p.spawn((Mesh3d(mesh.clone()), MeshMaterial3d(body_mat.clone()), Transform::from_xyz(s.x, crate::camp::oldmine::lift_y(site.id), s.y), crate::camp::oldlift::OldCage(site.id)));
            }
            if let Some(g) = &c.glow {
                p.spawn((Mesh3d(g.clone()), MeshMaterial3d(glow_mat.clone()), bevy::light::NotShadowCaster));
            }
            if let Some(g) = &c.glass {
                p.spawn((Mesh3d(g.clone()), MeshMaterial3d(window_mat.clone()), bevy::light::NotShadowCaster));
            }
            if let Some(v) = &c.veil {
                p.spawn((Mesh3d(v.clone()), MeshMaterial3d(veil_mat.clone()), bevy::light::NotShadowCaster, bevy::light::NotShadowReceiver, Veil(site)));
            }
            for (at, half) in &c.beds {
                p.spawn((props::Bed { half: *half }, Transform::from_translation(*at), Visibility::default()));
            }
            if let Some((body, glow, lights)) = &c.inner {
                p.spawn((fort::Inner(site), Transform::default(), Visibility::Hidden)).with_children(|p| {
                    p.spawn((Mesh3d(body.clone()), MeshMaterial3d(body_mat.clone()), bevy::light::NotShadowCaster));
                    p.spawn((Mesh3d(glow.clone()), MeshMaterial3d(glow_mat.clone()), bevy::light::NotShadowCaster));
                    for (i, (at, color, k)) in lights.iter().enumerate() {
                        let base = 26_000.0 * k;
                        // Сильный свет и достаёт дальше.
                        let range = 10.0 + k * 1.6;
                        p.spawn((PointLight { color: *color, intensity: base, range, shadow_maps_enabled: false, ..default() }, Transform::from_translation(*at), Flicker { base, phase: i as f32 * 1.7 }));
                    }
                });
            }
            for at in &c.holos {
                p.spawn((holo::Projector(holo::Source::Site { site: site.id, kind: site.kind }), Transform::from_translation(*at), Visibility::default()));
            }
            for (at, item, r) in &c.pearls {
                p.spawn((pearls::at(*item, site.id), pearls::PearlLook { item: *item, r: *r, layer: None }, Transform::from_translation(*at), Visibility::default())).with_child((
                    PointLight { color: pearls::light(*item), intensity: 52_000.0, range: 11.0, shadow_maps_enabled: false, ..default() },
                    Transform::from_xyz(0.0, *r + 0.35, 0.0),
                ));
            }
            for (at, note, prompt) in &c.reads {
                p.spawn((reads::Read { note: *note, prompt }, Transform::from_translation(*at)));
            }
            for (i, (mesh, at, yaw, size)) in c.doors.iter().enumerate() {
                let key = sdoor::key(site.id, i);
                let rot = Quat::from_rotation_y(*yaw);
                let (a, b) = (to_world(&site, *at + rot * Vec3::new(0.0, 0.0, -0.05)), to_world(&site, *at + rot * Vec3::new(size.x, size.y, 0.05)));
                let closed = (a.min(b), a.max(b));
                let is_open = doors_open.0.contains(&key);
                collide::set_prop(key, (!is_open).then_some(closed));
                p.spawn((
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(body_mat.clone()),
                    Transform::from_translation(*at).with_rotation(Quat::from_rotation_y(*yaw - if is_open { std::f32::consts::FRAC_PI_2 } else { 0.0 })),
                    sdoor::SDoor { key, closed, yaw: *yaw, size: *size, t: if is_open { 1.0 } else { 0.0 } },
                ));
            }
            for (i, (at, s)) in c.fires.iter().enumerate() {
                p.spawn((
                    HearthFire(i as f32 * 2.3 + site.id as f32),
                    Mesh3d(Handle::default()),
                    MeshMaterial3d(glow_mat.clone()),
                    Transform::from_translation(*at).with_scale(Vec3::splat(*s)),
                    bevy::light::NotShadowCaster,
                ));
            }
            for (i, (at, color, k)) in c.lights.iter().enumerate() {
                let base = 16_000.0 * k;
                p.spawn((
                    PointLight { color: *color, intensity: base, range: 10.0, shadow_maps_enabled: false, ..default() },
                    Transform::from_translation(*at),
                    Flicker { base, phase: i as f32 * 1.7 + site.id as f32 },
                ));
            }
        })
        .id();
    if site.kind == Kind::Mine {
        commands.entity(root).insert(crate::camp::oldmine::OldMineRoot(site.id));
    }
    sp.map.insert(site.id, root);
    let list = props::spawn(&mut commands, &site, &sp.cache[&site.id].props, &body_mat, &broken, &mut stores);
    sp.props.insert(site.id, list);
}

/// Сундуки построек выдаются один раз за мир, когда постройка впервые появилась в игре.
fn stock(sp: Res<Spawned>, mut stocked: ResMut<Stocked>, mut place: MessageWriter<SpawnPlaced>) {
    let list = sites::all();
    for id in sp.map.keys() {
        let (Some(c), Some(site)) = (sp.cache.get(id), sites::by_id(&list, *id)) else { continue };
        // Костёр и прочее — своим ключом: в старых мирах сундуки уже выданы, а костра ещё не было.
        if !c.placed.is_empty() && stocked.0.insert(*id | PLACED_BIT) {
            for (item, local, yaw) in &c.placed {
                place.write(SpawnPlaced { item: *item, at: to_world(site, *local), yaw: site.turn as f32 * FRAC_PI_2 + yaw, store: None });
            }
        }
        if c.chests.is_empty() || !stocked.0.insert(*id) {
            continue;
        }
        for (k, (local, yaw, pool)) in c.chests.iter().enumerate() {
            let seed = site.seed ^ (k as u64 + 1).wrapping_mul(0x9E37_79B9) ^ crate::world::terrain::world_seed() as u64;
            let mut slots = roll_loot(pool, seed);
            // Иногда — пластинка для проигрывателя (Prerelease Update Part 2).
            crate::records::maybe_add(&mut slots, seed);
            place.write(SpawnPlaced { item: Item::Chest, at: to_world(site, *local), yaw: site.turn as f32 * FRAC_PI_2 + yaw, store: Some(slots) });
        }
    }
}

/// Случайный лут: каждый предмет из набора с шансом 60% (монетка 85%), 1..=макс штук,
/// в случайных свободных ячейках. Хотя бы два предмета.
pub(crate) fn roll_loot(pool: &[(Item, u32)], seed: u64) -> [Option<Stack>; CHEST_SLOTS] {
    let mut d = geo::Dice::new(seed);
    let mut slots: [Option<Stack>; CHEST_SLOTS] = [None; CHEST_SLOTS];
    let mut picked: Vec<(Item, u32)> = Vec::new();
    for (item, max) in pool {
        let chance = if *item == Item::Coin { 0.85 } else { 0.6 };
        if d.next() < chance {
            picked.push((*item, 1 + (d.next() * *max as f32) as u32 % (*max).max(1)));
        }
    }
    for (item, max) in pool {
        if picked.len() >= 2 {
            break;
        }
        if !picked.iter().any(|(p, _)| p == item) {
            picked.push((*item, (*max).max(1)));
        }
    }
    scatter_into(&mut slots, picked.into_iter().map(|(item, n)| Stack::new(item, n)), &mut d);
    slots
}

/// Раскладывает вещи по случайным свободным клеткам сундука (а не подряд с первой).
pub(crate) fn scatter(stacks: impl IntoIterator<Item = Stack>, seed: u64) -> [Option<Stack>; CHEST_SLOTS] {
    let mut slots = [None; CHEST_SLOTS];
    scatter_into(&mut slots, stacks, &mut geo::Dice::new(seed));
    slots
}

fn scatter_into(slots: &mut [Option<Stack>; CHEST_SLOTS], stacks: impl IntoIterator<Item = Stack>, d: &mut geo::Dice) {
    for st in stacks {
        let free: Vec<usize> = (0..CHEST_SLOTS).filter(|i| slots[*i].is_none()).collect();
        if free.is_empty() {
            break;
        }
        let at = free[(d.next() * free.len() as f32) as usize % free.len()];
        slots[at] = Some(st);
    }
}

/// В ходах заброшенной шахты свет на постройках (крепи, рельсы) ступенями с дизерингом,
/// как у камня шахты. Материал меняется только при заметной разнице (иначе Bevy каждый кадр
/// перепроверяет все объекты с ним).
fn mine_dither(camera: Query<&GlobalTransform, With<PlayerCamera>>, mut smats: ResMut<Assets<StructureMat>>) {
    let Ok(cam) = camera.single() else { return };
    let want = (crate::camp::oldmine::darkness(cam.translation()) * 10.0).round() / 10.0;
    let gate = if want > 0.0 { crate::camp::oldmine::portal(cam.translation()) } else { Vec3::ZERO };
    let want = gate.extend(want).wxyz();
    let ids: Vec<_> = smats.iter().filter(|(_, m)| m.extension.mine.distance(want) > 0.01).map(|(id, _)| id).collect();
    for id in ids {
        if let Some(mut m) = smats.get_mut(id) {
            m.extension.mine = want;
        }
    }
}

/// Язык огня в камине, у каждого своя фаза.
#[derive(Component)]
struct HearthFire(f32);

/// Огонь в камине: кадры живого огня, как у факелов шахты. Меняется только тот, что на экране.
fn hearth_fire(time: Res<Time>, mut frames: Local<Vec<Handle<Mesh>>>, mut meshes: ResMut<Assets<Mesh>>, mut q: Query<(&HearthFire, &ViewVisibility, &mut Mesh3d)>) {
    if q.is_empty() {
        return;
    }
    if frames.is_empty() {
        *frames = (0..crate::camp::smooth::FIRE_FRAMES).map(|f| meshes.add(crate::camp::smooth::torch_fire(f, Vec3::ZERO, 0.1, 0.42))).collect();
    }
    let t = time.elapsed_secs();
    for (f, seen, mut mesh) in &mut q {
        // Первый меш ставится и невидимому: без него у огня нет границ и он не станет видимым.
        if !seen.get() && mesh.0 != Handle::default() {
            continue;
        }
        let k = ((t / 0.07 + f.0 * 4.0) as i64).rem_euclid(frames.len() as i64) as usize;
        if mesh.0 != frames[k] {
            mesh.0 = frames[k].clone();
        }
    }
}

fn flicker(time: Res<Time>, mut q: Query<(&Flicker, &mut PointLight)>) {
    let t = time.elapsed_secs();
    for (f, mut l) in &mut q {
        let k = 0.85 + 0.1 * (t * 7.3 + f.phase).sin() + 0.05 * (t * 13.1 + f.phase * 2.0).sin();
        l.intensity = f.base * k;
    }
}

fn has_coin(inv: &Inventory) -> Option<usize> {
    inv.slots.iter().position(|s| s.is_some_and(|s| s.item == Item::Coin))
}

/// Прицел на колодец: можно бросить монетку.
fn aim_well(camera: Query<&GlobalTransform, With<PlayerCamera>>, wells: Query<(Entity, &StructureRoot, &Transform)>, inv: Res<Inventory>, mut interact: ResMut<Interact>) {
    let Ok(cam) = camera.single() else { return };
    for (e, root, tf) in &wells {
        if root.0 != Kind::Well {
            continue;
        }
        let mouth = tf.translation + Vec3::Y * 0.95;
        let to = mouth - cam.translation();
        let fwd = cam.forward().as_vec3();
        let t = to.dot(fwd);
        // Подсказка только с монеткой в инвентаре, без монетки колодец молчит.
        if t > 0.0 && t < 3.5 && (to - fwd * t).length() < 0.9 && has_coin(&inv).is_some() {
            interact.offer_at(e, t, "[E] Бросить монетку в колодец".into(), mouth);
        }
    }
}

/// E у колодца: монетка летит вниз, может звякнуть о ведро или остаться в нём (`falling_coins`).
#[allow(clippy::too_many_arguments)]
fn throw_coin(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    interact: Res<Interact>,
    wells: Query<(&StructureRoot, &Transform)>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    mut inv: ResMut<Inventory>,
    mut sp: ResMut<Spawned>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut rng: Local<Option<crate::nature::models::Rng>>,
) {
    if !keys.just_pressed(KeyCode::KeyE) {
        return;
    }
    let Some(target) = interact.target else { return };
    let Ok((root, tf)) = wells.get(target) else { return };
    if root.0 != Kind::Well {
        return;
    }
    let Some(slot) = has_coin(&inv) else { return };
    inv.use_one(slot);
    let Ok(cam) = camera.single() else { return };
    let mesh = sp
        .coin
        .get_or_insert_with(|| {
            let mut g = geo::Geo::default();
            g.lathe(Vec3::ZERO, &[(0.0, -0.012), (0.07, -0.012), (0.075, 0.0), (0.07, 0.012), (0.0, 0.012)], 14, |_| [0.98, 0.78, 0.30]);
            meshes.add(g.build())
        })
        .clone();
    let Some((body, _)) = sp.mats.clone() else { return };
    let from = cam.translation() + cam.forward().as_vec3() * 0.5 - Vec3::Y * 0.2;
    let well = tf.translation;
    let site = sites::all().into_iter().filter(|s| s.kind == Kind::Well).min_by(|a, b| a.pos.distance_squared(well.xz()).total_cmp(&b.pos.distance_squared(well.xz())));
    let bucket = site.and_then(|s| models::well_bucket(&s)).map(|b| tf.transform_point(b));
    // Куда попадёт — случай: мимо ведра, в край или внутрь.
    let rng = rng.get_or_insert_with(|| {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(7, |d| d.as_nanos() as u64);
        crate::nature::models::Rng::new(now)
    });
    let to = well + Vec3::Y * 1.08 + coin_aim(rng.next(), rng.next());
    commands.spawn((
        Mesh3d(mesh),
        MeshMaterial3d(body),
        Transform::from_translation(from),
        FallingCoin { vel: coin_throw(from, to), well, bucket, inside: false, rest: None },
    ));
}

/// Точка броска вокруг середины ствола по двум случайным числам 0..1.
fn coin_aim(a: f32, r: f32) -> Vec3 {
    let d = Vec2::from_angle(a * std::f32::consts::TAU) * r.sqrt() * 0.32;
    Vec3::new(d.x, 0.0, d.y)
}

/// Сколько монетка лежит в ведре, с.
const COIN_REST: f32 = 120.0;

fn falling_coins(mut commands: Commands, time: Res<Time>, mut notice: ResMut<Notice>, mut q: Query<(Entity, &mut FallingCoin, &mut Transform)>) {
    use crate::sound::{SfxId, play_at};
    for (e, mut c, mut tf) in &mut q {
        if let Some(t) = &mut c.rest {
            *t += time.delta_secs();
            if *t > COIN_REST {
                commands.entity(e).despawn();
            }
            continue;
        }
        // Мелкими шагами: на редком кадре монетка не проскочит сквозь ведро.
        let dt = time.delta_secs().min(0.1);
        let n = (dt / 0.005).ceil().max(1.0);
        for _ in 0..n as usize {
            match coin_step(&mut c, &mut tf.translation, dt / n) {
                CoinStep::Fly => {}
                CoinStep::Clang => play_at(SfxId::CrystalLight, tf.translation),
                CoinStep::Bucket => {
                    play_at(SfxId::CrystalLight, tf.translation);
                    notice.0 = Some("Монетка упала в ведро".into());
                    tf.rotation = Quat::from_rotation_z(0.15);
                    c.rest = Some(0.0);
                    break;
                }
                CoinStep::Water => {
                    play_at(SfxId::ItemSplash, tf.translation);
                    notice.0 = Some("Монетка упала".into());
                    commands.entity(e).despawn();
                    break;
                }
            }
        }
        if c.rest.is_none() {
            tf.rotate_local_x(dt * 14.0);
            tf.rotate_local_y(dt * 5.0);
        }
    }
}

/// Строки сохранения: какие сундуки построек уже выданы.
pub fn save_lines(world: &World) -> Vec<String> {
    let mut ids: Vec<u32> = world.resource::<Stocked>().0.iter().copied().collect();
    ids.sort_unstable();
    let mut out: Vec<String> = ids.into_iter().map(|i| format!("stocked {i}")).collect();
    out.extend(sites::placed_lines());
    out.extend(props::save_lines(world));
    out.extend(holo::save_lines(world));
    // Сделанные деревянные инструменты (открывают каменные) — тоже здесь, чтобы не менять формат.
    out.extend(crate::craft::log_lines(world));
    out
}

pub fn load(world: &mut World, lines: &[String]) {
    let set = lines.iter().filter_map(|l| l.trim().strip_prefix("stocked ")).filter_map(|v| v.trim().parse().ok()).collect();
    world.resource_mut::<Stocked>().0 = set;
    holo::load(world, lines);
    sites::load_placed(crate::world::terrain::world_seed(), lines);
    props::load(world, lines);
    crate::craft::load_log(world, lines);
}

/// Новый мир: сундуки построек снова полные.
pub fn reset(world: &mut World) {
    sites::load_placed(crate::world::terrain::world_seed(), &[]);
    world.resource_mut::<Stocked>().0.clear();
    holo::load(world, &[]);
    world.resource_mut::<props::BrokenProps>().0.clear();
    world.resource_mut::<props::Ride>().0 = None;
    props::reset(world);
    world.resource_mut::<crate::craft::CraftLog>().0.clear();
}

/// Для /locate: ближайшая постройка по имени — точка у её подножья (снаружи, на земле); с вариантом (`/locate structure abandoned_mine 2`): `Some(v)` — только такие.
pub fn locate_variant(name: &str, variant: Option<u8>, from: Vec2) -> Option<Result<Vec3, String>> {
    let kind = Kind::from_id(name)?;
    let site = sites::nearest_where(kind, from, |s| variant.is_none_or(|v| s.variant() == v));
    Some(site.map(|s| foot(&s, from)).ok_or_else(|| match variant {
        Some(v) => format!("{} (вариант {v}) в этом мире нет", kind.title()),
        None => format!("{} в этом мире нет", kind.title()),
    }))
}

/// Подножье постройки: за краем площадки на 2,5 м в сторону игрока (у шахты — со стороны
/// входа, у моста — у ближнего берега), на земле, не внутри коробок столкновений.
pub fn foot(s: &Site, from: Vec2) -> Vec3 {
    let ground = |p: Vec2| crate::world::terrain::surface_y(p.x, p.y).max(crate::water::WATER_Y);
    if s.kind == Kind::Bridge {
        let x = s.span * 0.5 + 4.0;
        let ends = [s.to_world(Vec2::new(x, 0.0)), s.to_world(Vec2::new(-x, 0.0))];
        let p = if ends[0].distance_squared(from) < ends[1].distance_squared(from) { ends[0] } else { ends[1] };
        return Vec3::new(p.x, ground(p) + 0.1, p.y);
    }
    let (c, h) = s.kind.pad();
    let local = s.to_local(from) - c;
    let dir = if matches!(s.kind, Kind::Mine | Kind::Fort) { Vec2::NEG_Y } else { local.normalize_or(Vec2::NEG_Y) };
    // Луч из центра площадки до её края.
    let t = (h.x / dir.x.abs().max(1e-4)).min(h.y / dir.y.abs().max(1e-4));
    let mut out = t + 2.5;
    for _ in 0..12 {
        let p = s.to_world(c + dir * out);
        let y = ground(p);
        if !collide::solid_at(Vec3::new(p.x, y + 0.9, p.y), 0.4) {
            return Vec3::new(p.x, y + 0.1, p.y);
        }
        out += 1.5;
    }
    let p = s.to_world(c + dir * out);
    Vec3::new(p.x, ground(p) + 0.1, p.y)
}

#[cfg(test)]
pub fn names() -> impl Iterator<Item = &'static str> {
    Kind::ALL.into_iter().map(Kind::id)
}

#[cfg(test)]
mod tests {
    use super::sites::{self, DRIFTS, Kind};
    use super::*;
    use crate::world::terrain;

    /// Места построек для снимков (зерно 0): `cargo test print_sites -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn print_sites() {
        // DREAMORE_SEED — зерно мира пользователя (по умолчанию 0).
        let seed = std::env::var("DREAMORE_SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(0);
        let _seed = terrain::lock_seed(seed);
        let mut v = sites::all();
        if seed != 0 {
            for s in v.iter().filter(|s| s.kind == sites::Kind::Mine) {
                println!("MINE {:.0} {:.1} {:.0} turn={}", s.pos.x, s.level, s.pos.y, s.turn);
            }
        }
        v.sort_by(|a, b| a.pos.length().total_cmp(&b.pos.length()));
        let mut seen = std::collections::HashSet::new();
        for s in v {
            if seen.insert(s.kind) {
                println!("SITE {} {:.0} {:.1} {:.0} turn={} span={:.1}", s.kind.id(), s.pos.x, s.level, s.pos.y, s.turn, s.span);
                if s.kind == sites::Kind::Mine {
                    for l in [Vec2::new(0.0, 2.0), Vec2::new(0.0, 14.0), Vec2::new(0.0, 30.0), Vec2::new(0.0, 36.0)] {
                        let w = s.to_world(l);
                        println!("MINE local {l} -> {:.1} {:.1} floor {:.1}", w.x, w.y, s.mine_floor());
                    }
                }
            }
        }
    }

    /// Выгрузка моделей в текст для просмотра без игры: `cargo test dump_models -- --ignored`.
    #[test]
    #[ignore]
    fn dump_models() {
        let _seed = terrain::lock_seed(12345);
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/structures_dump");
        std::fs::create_dir_all(&dir).unwrap();
        let mut seen = std::collections::HashSet::new();
        for s in sites::all() {
            if !seen.insert(s.kind) {
                continue;
            }
            let m = models::build(&s);
            let mut out = String::new();
            for (geo, glow) in [(&m.body, 0), (&m.glow, 1)] {
                for (t, c) in geo.triangles() {
                    for p in t {
                        out.push_str(&format!("{} {} {} ", p.x, p.y, p.z));
                    }
                    out.push_str(&format!("{} {} {} {glow}
", c[0], c[1], c[2]));
                }
            }
            std::fs::write(dir.join(format!("{}.txt", s.kind.id())), out).unwrap();
        }
    }

    /// Вещи (кровать, вагонетка с сундуком) для просмотра: `cargo test dump_props -- --ignored`,
    /// потом `python target/structures_dump/render.py prop_bed`.
    #[test]
    #[ignore]
    fn dump_props() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/structures_dump");
        std::fs::create_dir_all(&dir).unwrap();
        for (kind, name) in [(models::PropKind::Bed, "prop_bed"), (models::PropKind::ChestCart, "prop_chestcart")] {
            let spec = models::PropSpec { kind, at: Vec3::ZERO, yaw: 0.0, size: Vec3::ZERO, ore: None, track: None };
            let (g, _) = models::prop_geo(&spec, 7);
            let mut out = String::new();
            for (t, c) in g.triangles() {
                for p in t {
                    out.push_str(&format!("{} {} {} ", p.x, p.y, p.z));
                }
                out.push_str(&format!("{} {} {} 0
", c[0], c[1], c[2]));
            }
            std::fs::write(dir.join(format!("{name}.txt")), out).unwrap();
        }
    }

    #[test]
    fn locate_knows_every_structure() {
        for n in names() {
            assert!(crate::locate::STRUCTURES.contains(&n), "{n} нет в /locate");
        }
    }

    #[test]
    fn sites_are_stable_spread_and_on_dry_flat_land() {
        let _seed = terrain::lock_seed(12345);
        let a = sites::all();
        let b = sites::all();
        assert_eq!(a.len(), b.len());
        for (x, y) in a.iter().zip(&b) {
            assert_eq!(x.pos, y.pos);
            assert_eq!(x.kind, y.kind);
        }
        for k in [Kind::Well, Kind::Mine, Kind::Camp, Kind::Tower, Kind::Cabin, Kind::Outpost, Kind::Hq] {
            assert!(a.iter().any(|s| s.kind == k), "нет ни одного {k:?}");
        }
        println!("построек: {}", a.len());
        for k in Kind::ALL {
            println!("{k:?}: {}", a.iter().filter(|s| s.kind == k).count());
        }
        for (i, s) in a.iter().enumerate() {
            for o in &a[i + 1..] {
                let pair = matches!((s.kind, o.kind), (Kind::Mine, Kind::Storage) | (Kind::Storage, Kind::Mine));
                assert!(s.pos.distance(o.pos) > if pair { 12.0 } else { 20.0 }, "{:?} и {:?} слишком близко", s.kind, o.kind);
            }
            if s.kind == Kind::Fort {
                continue;
            }
            if s.kind.at_sea() {
                assert!(s.level < crate::water::WATER_Y, "{:?} не в воде", s.kind);
            } else {
                assert!(s.level > crate::water::WATER_Y + 0.5, "{:?} у воды", s.kind);
            }
            // Площадка ровная после выравнивания.
            for (c, h, level) in s.pads() {
                let probes: &[Vec2] = if s.kind == Kind::Bridge { &[Vec2::ZERO] } else { &[Vec2::ZERO, Vec2::new(0.6, 0.6), Vec2::new(-0.6, 0.5), Vec2::new(0.5, -0.6)] };
                for &t in probes {
                    let w = s.to_world(c + h * t);
                    let y = terrain::natural_height(w.x.round() as i32, w.y.round() as i32);
                    assert!((y - level).abs() < 0.05, "{:?}: площадка {y} при уровне {level}", s.kind);
                }
            }
        }
    }

    #[test]
    fn models_build_with_finite_geometry_and_colliders() {
        let _seed = terrain::lock_seed(12345);
        let mut seen = std::collections::HashSet::new();
        for s in sites::all() {
            if !seen.insert(s.kind) {
                continue;
            }
            let m = models::build(&s);
            assert!(!m.body.is_empty(), "{:?} пустой", s.kind);
            let mesh = m.body.build();
            let Some(bevy::mesh::VertexAttributeValues::Float32x3(p)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION) else { panic!() };
            assert!(p.iter().all(|v| v.iter().all(|x| x.is_finite())), "{:?}: NaN в меше", s.kind);
            println!("{:?}: {} вершин", s.kind, p.len());
        }
    }

    /// Тело шагает к цели по коробкам постройки (как в player::movement, упрощённо).
    fn walk(mut pos: Vec3, dir: Vec2, steps: usize, ground: impl Fn(Vec3) -> f32) -> Vec3 {
        let mut on = true;
        for _ in 0..steps {
            let to = pos + Vec3::new(dir.x, 0.0, dir.y) * 0.06 - Vec3::Y * 0.05;
            let mut m = collide::step(pos, to, 0.3, 1.75, on);
            if crate::camp::oldmine::inside(pos) {
                m.pos = crate::camp::oldmine::collide_step(pos, m.pos, 0.3);
            }
            let mut g = ground(m.pos);
            if let Some(f) = m.floor {
                g = g.max(f);
            }
            pos = m.pos;
            on = pos.y <= g + 0.35;
            if on {
                pos.y = g;
            }
        }
        pos
    }

    /// Как в игре: гравитация, шаг на ступеньку только стоя, кадр 1/60.
    fn walk_fall(mut pos: Vec3, dir: Vec2, frames: usize) -> Vec3 {
        let (mut on, mut vy) = (true, 0.0f32);
        let dt = 1.0 / 60.0;
        for _ in 0..frames {
            vy -= 25.0 * dt;
            let to = pos + Vec3::new(dir.x, 0.0, dir.y) * 4.0 * dt + Vec3::Y * vy * dt;
            let m = collide::step(pos, to, 0.3, 1.75, on);
            pos = m.pos;
            let g = m.floor.unwrap_or(0.0).max(0.0);
            if pos.y <= g || (on && g - pos.y <= collide::STEP && g > pos.y) {
                pos.y = g;
                vy = 0.0;
                on = true;
            } else {
                on = pos.y - g < 0.02;
            }
        }
        pos
    }

    #[test]
    fn tower_up_and_down_with_gravity() {
        let site = sites::Site { id: 9001, kind: Kind::Tower, pos: Vec2::ZERO, turn: 0, level: 0.0, span: 0.0, seed: 1 };
        let m = models::build(&site);
        collide::register(9001, m.body.solids.clone());
        let mut route = vec![];
        let mut p = Vec3::new(-1.9, 0.0, -1.5);
        for (dir, frames) in [(Vec2::X, 60), (Vec2::X, 20), (Vec2::Y, 15), (Vec2::NEG_X, 60), (Vec2::NEG_X, 20), (Vec2::NEG_Y, 15), (Vec2::X, 60), (Vec2::X, 20), (Vec2::Y, 30)] {
            p = walk_fall(p, dir, frames);
            route.push(p);
        }
        assert!(p.y > 8.0, "наверх не поднялся: {route:?}");
        // Назад: на край проёма и вниз.
        let mut back = vec![];
        for (dir, frames) in [(Vec2::NEG_Y, 30), (Vec2::NEG_X, 60), (Vec2::NEG_X, 25), (Vec2::Y, 15), (Vec2::X, 60), (Vec2::X, 25), (Vec2::NEG_Y, 15), (Vec2::NEG_X, 70), (Vec2::NEG_X, 20)] {
            p = walk_fall(p, dir, frames);
            back.push(p);
        }
        // С середины второго пролёта вбок на первый не упасть: перила.
        let q = walk_fall(Vec3::new(1.7, 2.7, -0.5), Vec2::NEG_X, 35);
        let q2 = walk_fall(q, Vec2::NEG_Y, 40);
        collide::register(9001, vec![(Vec3::splat(-1e6), Vec3::splat(-1e6 + 0.1))]);
        assert!(p.y < 0.1, "вниз не спустился: {back:?}");
        assert!(q.y > 3.0 && q2.z > -1.0 && q2.y > 3.0, "перила между пролётами не держат: {q} -> {q2}");
    }

    #[test]
    fn mine_cart_track_runs_through_open_passages_and_barrels_block() {
        let _seed = terrain::lock_seed(12345);
        let Some(site) = sites::all().into_iter().find(|s| s.kind == Kind::Mine) else { panic!("шахты нет") };
        let m = models::build(&site);
        let track = m.props.iter().find_map(|p| p.track.clone()).expect("у вагонетки есть колея");
        for w in track.windows(2) {
            for k in 0..=10 {
                let p = w[0].lerp(w[1], k as f32 / 10.0);
                let w = to_world(&site, p);
                assert!(sites::mine_walkable(&site, site.to_local(w.xz()), 0.6), "колея в стене: {p}");
            }
        }
        assert!(m.props.iter().any(|p| p.kind == models::PropKind::ChestCart));
        assert!(props::CHEST_CART_LOOT.iter().any(|(i, _)| *i == Item::Apple), "в вагонетке нет яблока");
        // Коробка бочки держит тело.
        props::spawn_box_for_test(77, (Vec3::new(-0.35, 0.0, 2.0 - 0.35), Vec3::new(0.35, 0.95, 2.35)));
        let p = walk_fall(Vec3::new(0.0, 0.0, 0.0), Vec2::Y, 90);
        collide::set_prop(77, None);
        assert!(p.z < 2.0 - 0.3 - 0.3, "прошёл сквозь бочку: {p}");
    }

    #[test]
    fn chest_loot_is_random_but_never_empty() {
        let pool = [(Item::Coin, 3), (Item::Rope, 3), (Item::Bread, 2), (Item::Torch, 2)];
        let rolls: Vec<_> = (0..40u64).map(|s| roll_loot(&pool, s)).collect();
        for r in &rolls {
            let n = r.iter().flatten().count();
            assert!(n >= 2, "мало лута: {r:?}");
            assert!(r.iter().flatten().all(|s| pool.iter().any(|(i, m)| *i == s.item && s.count >= 1 && s.count <= *m)));
        }
        let first_slots: std::collections::HashSet<_> = rolls.iter().map(|r| r.iter().position(|s| s.is_some())).collect();
        assert!(first_slots.len() > 3, "слоты не случайные");
    }

    /// Монетка не проходит сквозь ведро: то в нём, то отскакивает, то мимо — и всегда куда-то падает.
    #[test]
    fn coin_never_passes_through_the_bucket() {
        use super::{BUCKET_IN, BUCKET_OUT, BUCKET_TOP, CoinStep, FallingCoin, coin_aim, coin_step, coin_throw};
        let (mut inside, mut clang, mut water) = (0, 0, 0);
        let bucket = Vec3::new(0.1, 0.58, 0.11);
        for k in 0..900 {
            let (a, r) = ((k % 30) as f32 / 30.0, (k / 30) as f32 / 30.0);
            let side = Vec2::from_angle(k as f32) * 1.5;
            let from = Vec3::new(side.x, 1.5, side.y);
            let mut pos = from;
            let mut c = FallingCoin { vel: coin_throw(from, Vec3::Y * 1.08 + coin_aim(a, r)), well: Vec3::ZERO, bucket: Some(bucket), inside: false, rest: None };
            let mut end = CoinStep::Fly;
            for _ in 0..2000 {
                let was = pos;
                end = coin_step(&mut c, &mut pos, 0.005);
                let flat = (pos - bucket).xz().length();
                // В стенке ведра (между внутренним и внешним радиусом, ниже края) монетки не бывает.
                assert!(pos.y >= bucket.y + BUCKET_TOP || pos.y < bucket.y || !(BUCKET_IN + 0.01..BUCKET_OUT - 0.01).contains(&flat), "{was} -> {pos}");
                // Сквозь дно ведра тоже не проходит.
                assert!(!(flat < BUCKET_IN && was.y >= bucket.y && pos.y < bucket.y), "сквозь дно: {was} -> {pos}");
                match end {
                    CoinStep::Clang => clang += 1,
                    CoinStep::Fly => {}
                    _ => break,
                }
            }
            match end {
                CoinStep::Bucket => inside += 1,
                CoinStep::Water => water += 1,
                e => panic!("не упала: {e:?} {pos}"),
            }
        }
        eprintln!("в ведро {inside}, о край {clang}, в воду {water}");
        assert!(inside > 60 && clang > 60 && water > 300);
    }

    /// Номера построек записаны в сохранениях (открытые сундуки): правка рельефа не должна их двигать.
    #[test]
    fn old_worlds_keep_their_sites() {
        let _seed = terrain::lock_seed(12345);
        let (first, hq) = sites::all().into_iter().fold((None, None), |(o, h), s| match s.kind {
            Kind::Outpost if o.is_none() => (Some(s), h),
            Kind::Hq => (o, Some(s)),
            _ => (o, h),
        });
        assert_eq!(first.map(|s| (s.id, s.pos)), Some((3, Vec2::new(134.0, 358.0))));
        assert!(sites::all().iter().filter(|s| s.kind.late()).all(|s| s.id >= sites::SEA_ID));
        assert_eq!(hq.map(|s| (s.id, s.pos)), Some((27, Vec2::new(-294.0, 1543.0))));
    }

    /// Руины и лодка: есть в каждом мире, под водой (лодка на мели), не на туннелях, номера свои.
    #[test]
    fn sea_sites_exist_in_every_world() {
        use crate::water::WATER_Y;
        for seed in [0u32, 1, 7, 12345, 1545077405, 99] {
            let _seed = terrain::lock_seed(seed);
            let t = std::time::Instant::now();
            let all = sites::all();
            let took = t.elapsed();
            let ruins: Vec<_> = all.iter().filter(|s| s.kind == Kind::Ruins).collect();
            let boats: Vec<_> = all.iter().filter(|s| s.kind == Kind::Boat).collect();
            println!("зерно {seed}: руин {}, {:?}, лодка {:?}, {took:?}", ruins.len(), ruins.iter().map(|s| (s.pos, s.level, s.variant())).collect::<Vec<_>>(), boats.first().map(|s| (s.pos, s.turn)));
            assert!((2..=4).contains(&ruins.len()) && boats.len() == 1, "зерно {seed}");
            let caves = crate::seacave::plan::sites(seed);
            for s in &ruins {
                assert!(s.level <= WATER_Y - 8.0 && crate::water::is_sea(s.pos.x, s.pos.y));
                assert!(caves.iter().all(|c| c.as_vec2().distance(s.pos) > 60.0));
            }
            assert!(crate::water::is_sea(boats[0].pos.x, boats[0].pos.y), "лодка не в воде");
            for (i, s) in all.iter().enumerate() {
                assert_eq!(s.id, if s.kind.late() { s.id.max(sites::SEA_ID) } else { i as u32 });
                assert_eq!(sites::by_id(&all, s.id).map(|x| x.pos), Some(s.pos));
            }
        }
    }

    /// В лодку входят через пробоину, по лестнице — на палубу и в рубку; сквозь целый борт не пройти.
    #[test]
    fn boat_is_walkable_from_the_hole_to_the_cabin() {
        let site = sites::Site { id: 9200, kind: Kind::Boat, pos: Vec2::ZERO, turn: 0, level: 0.0, span: 0.0, seed: 5 };
        let m = models::build(&site);
        collide::register(9200, m.body.solids.clone());
        let start = Vec3::new(4.0, 0.0, -2.45);
        let hold = walk_fall(start, Vec2::NEG_X, 60);
        let deck = walk_fall(hold, Vec2::Y, 82);
        // Из-за крена дверь рубки правее люка.
        let cabin = walk_fall(walk_fall(deck, Vec2::X, 8), Vec2::Y, 40);
        // Целый борт правее пробоины и левый борт.
        let wall = walk_fall(Vec3::new(4.5, 0.0, 1.0), Vec2::NEG_X, 120);
        let left = walk_fall(hold, Vec2::NEG_X, 120);
        collide::register(9200, vec![(Vec3::splat(-1e6), Vec3::splat(-1e6 + 0.1))]);
        assert!(hold.x.abs() < 0.3 && hold.y > 0.2, "в трюм не вошёл: {hold}");
        assert!(deck.y > 2.4 && deck.z > 2.4, "на палубу не поднялся: {hold} -> {deck}");
        assert!(cabin.y > 2.2 && cabin.z > 4.2, "в рубку не вошёл: {deck} -> {cabin}");
        assert!(wall.x > 2.0, "прошёл сквозь борт: {wall}");
        assert!(left.x > -2.9, "вышел сквозь левый борт: {left}");
    }

    /// Сундуки и надписи руин и лодки не замурованы, руины не торчат из воды.
    #[test]
    fn sea_chests_are_free_and_ruins_stay_low() {
        for (kind, v) in [(Kind::Ruins, 0u64), (Kind::Ruins, 1), (Kind::Ruins, 2), (Kind::Boat, 0)] {
            let site = sites::Site { id: 9300, kind, pos: Vec2::ZERO, turn: 0, level: 0.0, span: 0.0, seed: (v << 33) | 7 };
            let m = models::build(&site);
            assert!(!m.chests.is_empty() && !m.reads.is_empty());
            for (at, _, loot) in &m.chests {
                let (lo, hi) = (*at + Vec3::new(-0.32, 0.18, -0.26), *at + Vec3::new(0.32, 0.6, 0.26));
                let hit = m.body.solids.iter().find(|b| b.0.cmplt(hi).all() && b.1.cmpgt(lo).all());
                assert!(hit.is_none(), "{kind:?} {v}: сундук {at} в коробке {hit:?}");
                assert!(loot.len() >= 4);
                // Под ним есть опора.
                assert!(at.y < 0.05 || m.body.solids.iter().any(|b| b.0.x <= at.x && b.1.x >= at.x && b.0.z <= at.z && b.1.z >= at.z && (b.1.y - at.y).abs() < 0.2), "{kind:?} {v}: сундук {at} висит");
            }
            for (_, n, _) in &m.reads {
                assert!(crate::underwater::data::note_text(*n).is_some() && crate::pda::entries().iter().any(|e| e.when == crate::pda::When::Wreck(*n)), "записка {n}");
            }
            if kind == Kind::Ruins {
                let top = m.body.solids.iter().map(|b| b.1.y).fold(0.0f32, f32::max);
                assert!(top < 7.4, "вид {v}: верх {top}");
            }
        }
    }

    /// Крыши держат тело: сверху не провалиться, снизу не пролететь (обычным прыжком и полётом креатива).
    #[test]
    fn roofs_are_solid_from_both_sides() {
        for (kind, variant_seed, at) in [(Kind::Tower, 1u64, Vec2::new(0.6, 0.4)), (Kind::Cabin, 0, Vec2::new(-1.0, 1.5)), (Kind::Cabin, 0, Vec2::new(2.0, -1.2)), (Kind::Storage, 0, Vec2::new(0.5, 0.5))] {
            let site = sites::Site { id: 9100, kind, pos: Vec2::ZERO, turn: 0, level: 0.0, span: 0.0, seed: variant_seed };
            let m = models::build(&site);
            let top = m.body.solids.iter().filter(|b| b.0.x < at.x && b.1.x > at.x && b.0.z < at.y && b.1.z > at.y).map(|b| b.1.y).fold(0.0f32, f32::max);
            assert!(top > 2.4, "{kind:?}: крыши нет ({top})");
            collide::register(9100, m.body.solids.clone());
            for speed in [3.0f32, 12.0, 25.0] {
                // Сверху вниз.
                let mut p = Vec3::new(at.x, top + 3.0, at.y);
                for _ in 0..240 {
                    let s = collide::step(p, p - Vec3::Y * speed / 60.0, 0.3, 1.75, false);
                    p = s.pos;
                    if let Some(f) = s.floor.filter(|f| p.y <= *f) {
                        p.y = f;
                        break;
                    }
                }
                assert!(p.y > top - 0.5, "{kind:?}: провалился сквозь крышу при {speed}: {p}, верх {top}");
                // Снизу вверх.
                let low = m.body.solids.iter().filter(|b| b.0.x < at.x && b.1.x > at.x && b.0.z < at.y && b.1.z > at.y && b.1.y > top - 0.6).map(|b| b.0.y).fold(f32::MAX, f32::min);
                let mut p = Vec3::new(at.x, low - 2.0, at.y);
                for _ in 0..120 {
                    p = collide::step(p, p + Vec3::Y * speed / 60.0, 0.3, 1.75, false).pos;
                }
                assert!(p.y + 1.75 < top + 0.05, "{kind:?}: вылетел сквозь крышу при {speed}: {p}, верх {top}");
            }
            collide::register(9100, vec![(Vec3::splat(-1e6), Vec3::splat(-1e6 + 0.1))]);
        }
    }

    #[test]
    fn well_blocks_the_body() {
        let _seed = terrain::lock_seed(0);
        let Some(site) = sites::all().into_iter().find(|s| s.kind == Kind::Well) else { panic!("колодца нет") };
        let m = models::build(&site);
        let boxes = m.body.solids.iter().map(|(lo, hi)| {
            let (a, b) = (to_world(&site, *lo), to_world(&site, *hi));
            (a.min(b), a.max(b))
        }).collect();
        collide::register(site.id, boxes);
        let ground = |p: Vec3| crate::camp::mine::terrain_ground(p);
        for dir in [Vec2::X, Vec2::NEG_X, Vec2::Y, Vec2::NEG_Y] {
            let s = site.pos - dir * 4.0;
            let start = Vec3::new(s.x, ground(Vec3::new(s.x, site.level + 2.0, s.y)), s.y);
            let p = walk(start, dir, 150, ground);
            assert!(p.xz().distance(site.pos) > 1.2, "прошёл сквозь колодец по {dir}: {p}, уровень {}", site.level);
        }
        collide::register(site.id, vec![(Vec3::splat(-1e6), Vec3::splat(-1e6 + 0.1))]);
    }

    #[test]
    fn tower_stairs_lead_to_the_platform() {
        let site = sites::Site { id: 9000, kind: Kind::Tower, pos: Vec2::ZERO, turn: 0, level: 0.0, span: 0.0, seed: 1 };
        let m = models::build(&site);
        collide::register(9000, m.body.solids.clone());
        let flat = |_: Vec3| 0.0;
        // Первый пролёт вверх по +x, площадка, второй обратно, третий снова по +x.
        let p = walk(Vec3::new(-1.9, 0.0, -1.5), Vec2::X, 75, flat);
        assert!(p.y > 2.6, "первый пролёт: {p}");
        let p = walk(p.with_z(-1.5), Vec2::Y, 18, flat);
        let p = walk(p, Vec2::NEG_X, 90, flat);
        assert!(p.y > 5.3, "второй пролёт: {p}");
        let p = walk(p, Vec2::NEG_Y, 18, flat);
        let p = walk(p, Vec2::X, 90, flat);
        assert!(p.y > 8.0, "третий пролёт: {p}");
        // По площадке к перилам: дальше не пускают.
        let p = walk(p, Vec2::Y, 120, flat);
        assert!(p.z < 2.2 && p.y > 8.0, "перила: {p}");
        collide::register(9000, vec![(Vec3::splat(-1e6), Vec3::splat(-1e6 + 0.1))]);
    }

    #[test]
    fn abandoned_mine_is_walkable_from_the_pad_to_the_hall() {
        let _seed = terrain::lock_seed(12345);
        let Some(site) = sites::all().into_iter().find(|s| s.kind == Kind::Mine) else { panic!("шахты нет") };
        let ground = |p: Vec3| crate::camp::mine::terrain_ground(p);
        let start = site.to_world(Vec2::new(0.0, -3.0));
        let start = Vec3::new(start.x, site.level, start.y);
        let fwd = site.to_world(Vec2::Y) - site.pos;
        let p = walk(start, fwd, 700, ground);
        let l = site.to_local(p.xz());
        assert!(l.y > 32.0 && (p.y - site.mine_floor()).abs() < 0.15, "до зала не дошёл: {l} на {}", p.y);
        // В стену не выйти.
        let side = site.to_world(Vec2::X) - site.pos;
        let q = walk(p, side, 400, ground);
        let lq = site.to_local(q.xz());
        assert!(lq.x < 4.6, "вышел в камень: {lq}");
        // Над ходами земля выше свода.
        for d in DRIFTS {
            let c = site.to_world((d.lo + d.hi) * 0.5);
            assert!(terrain::surface_y(c.x, c.y) > site.mine_floor() + d.height, "над ходом нет земли");
        }
        assert!(sites::hole_cell(site.to_world(Vec2::new(0.0, 5.0)).x.floor() as i32, site.to_world(Vec2::new(0.0, 5.0)).y.floor() as i32));
    }
}
