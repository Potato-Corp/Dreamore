//! Проекторы: капсула на трёх лапах с зелёной линзой. E — над ней раскрывается голограмма-терминал: тёмный фон,
//! обводка и узоры по краям, внутри по буквам печатается текст (пиксели шрифта Monocraft, `holo_font.txt`,
//! делает `tools/holo_font.py`). E ещё раз — следующая запись или выключить. Забирают капсулу киркой (`hit`).
//!
//! - Панель всегда смотрит на игрока и держит один размер на экране (`place_panel`): подойдёшь вплотную — она
//!   отодвигается под взгляд, а не уходит за край.
//! - Откуда текст — `Source`: капсула на своём месте в руинах и крепости (записи AyuField, просьба 2026-12-20)
//!   или поставленная игроком. Что в капсуле — три байта в частях предмета (`Mods::parts`): нули — пустая,
//!   `[запись, сколько, 0]` — записи AyuField, с третьим байтом — номер своего текста в `Texts`
//!   (сохраняется с миром, по сети — `Change::HoloText`).
//! - Свой текст пишут при установке (`Editor`) и только в пустую капсулу: из каталога креатива или с верстака.
//!   Забранная хранит то, что в ней было, и ставится сразу с этим текстом (просьба 2026-12-20). Прочитанное попадает в КПК, вкладка «Записи».
//! - Забранная с места капсула помечается в `Stocked` (`TAKEN`).
//!
//! Записи AyuField говорит недописанная строка кода из ядра TWILIGHT (DESIGN §14–16), поэтому у неё нигде нет
//! знака в конце. Тексты — `underwater::data::SITE_NOTES`, номера с `FIRST`.

use super::Stocked;
use super::geo::Geo;
use super::models::Model;
use super::sites::{self, Kind, Site};
use crate::drops::{Interact, ray_hit};
use crate::inventory::{CHEST_SLOTS, Gain, Inventory, Item, Mods, Notice, Stack};
use crate::player::PlayerCamera;
use crate::sound::{SfxId, play_at};
use crate::underwater::{Changes, data::note_text};
use bevy::asset::RenderAssetUsages;
use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, MeshVertexBufferLayoutRef, PrimitiveTopology};
use bevy::pbr::{ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, BlendComponent, BlendFactor, BlendOperation, RenderPipelineDescriptor, SpecializedMeshPipelineError};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

/// Записи: четыре на руины и последняя — в крепости.
pub const FIRST: u8 = 110;
const RUINS: usize = 4;
pub const LAST: u8 = FIRST + RUINS as u8;
/// Метка в `Stocked`: капсулу с этого места забрали.
pub const TAKEN: u32 = 1 << 30;

/// Сторона пикселя буквы, м (при размере 1). Шаг буквы и строки в пикселях.
const PX: f32 = 0.027;
const STEP: f32 = 6.0;
const LINE: f32 = 10.5;
/// Пустая строка ниже обычной.
const GAP: f32 = 0.5;
/// Поле от текста до края панели, пикселей; уже этого панель не бывает.
const PAD: f32 = 15.0;
const MIN_W: f32 = 104.0;
/// Букв в ряду и рядов: столько влезает в свою голограмму.
const COLS: usize = 28;
const ROWS: usize = 12;
/// Точек картинки игры на пиксель буквы (если панель влезает в экран).
const SHARP: f32 = 2.0;
/// Дальше этого панель больше не растёт, а мельчает; дальше `FAR` гаснет.
const GROW: f32 = 5.0;
const SPEED: f32 = 26.0;
const FAR: f32 = 11.0;
/// Линза над полом и низ панели над линзой, м.
const LENS: f32 = 0.21;
const LIFT: f32 = 0.42;
/// Шар вокруг капсулы для прицела кирки: в него же упирается удар, чтобы не копать пол под ней.
pub const MIDDLE: Vec3 = Vec3::new(0.0, LENS * 0.8, 0.0);
pub const RADIUS: f32 = 0.35;
/// Сдвиг глубины: голограмма как будто почти вдвое ближе, поэтому колонна или камень рядом с ней буквы не закрывают.
const IN_FRONT: f32 = 6_000_000.0;
const GREEN: [f32; 3] = [0.06, 1.0, 0.30];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Source {
    /// На своём месте в постройке.
    Site { site: u32, kind: Kind },
    /// Поставлена игроком: что внутри (`Mods::parts`).
    Placed([u8; 3]),
}

#[derive(Component)]
pub struct Projector(pub Source);

/// Тексты, которые написали игроки: номер → текст.
#[derive(Resource, Default)]
pub struct Texts(pub HashMap<u32, String>);

/// Свои новые тексты для других игроков (забирает `world_sync::collect`).
static OUTBOX: std::sync::Mutex<Vec<(u32, String)>> = std::sync::Mutex::new(Vec::new());

pub fn take_outbox() -> Vec<(u32, String)> {
    OUTBOX.lock().map(|mut v| std::mem::take(&mut *v)).unwrap_or_default()
}

/// Открытая голограмма.
#[derive(Component)]
pub struct Hologram {
    from: Entity,
    page: usize,
    text: Vec<Vec<char>>,
    t: f32,
    /// Сколько букв и какой сбой уже нарисованы.
    drawn: (usize, u32),
    closing: f32,
    /// Размер панели в пикселях буквы.
    size: Vec2,
    /// Куда панель уже доехала.
    at: Option<Vec3>,
}

/// Луч от линзы к панели.
#[derive(Component)]
pub struct Beam(Entity);

/// Какие записи показывает проектор: их четыре на все руины мира, сколько бы руин ни было
/// (если меньше четырёх — последние показывают по две и больше).
pub fn pages(list: &[Site], site: u32, kind: Kind) -> Vec<u8> {
    if kind == Kind::Fort {
        return vec![LAST];
    }
    let ruins: Vec<u32> = list.iter().filter(|s| s.kind == Kind::Ruins).map(|s| s.id).collect();
    let Some(i) = ruins.iter().position(|r| *r == site) else { return vec![FIRST] };
    let out: Vec<u8> = (0..RUINS).filter(|r| (*r).min(ruins.len() - 1) == i).map(|r| FIRST + r as u8).collect();
    // Руин больше четырёх (поставлены командой): записи идут по кругу.
    if out.is_empty() { vec![FIRST + (i % RUINS) as u8] } else { out }
}

/// Номер своего текста в частях предмета: третий байт не ноль.
fn text_id(parts: [u8; 3]) -> Option<u32> {
    (parts[2] != 0).then(|| u32::from_le_bytes([parts[0], parts[1], parts[2], 0]))
}

fn text_parts(id: u32) -> [u8; 3] {
    let [a, b, c, _] = id.to_le_bytes();
    [a, b, c]
}

/// Записи AyuField в капсуле.
fn note_pages(parts: [u8; 3]) -> Vec<u8> {
    if parts[2] != 0 || !(FIRST..=LAST).contains(&parts[0]) { Vec::new() } else { (parts[0]..=LAST).take(parts[1].max(1) as usize).collect() }
}

/// Что в капсуле: части предмета, который получит взявший.
fn parts_of(src: Source) -> [u8; 3] {
    match src {
        Source::Placed(p) => p,
        Source::Site { site, kind } => {
            let p = pages(&sites::all(), site, kind);
            [p[0], p.len() as u8, 0]
        }
    }
}

/// Строки текста под ширину голограммы: длинное переносится по словам.
fn wrap(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for l in text.lines() {
        let mut cur = String::new();
        for w in l.split(' ') {
            let mut w: Vec<char> = w.chars().collect();
            if !cur.is_empty() && cur.chars().count() + 1 + w.len() > COLS {
                out.push(std::mem::take(&mut cur));
            } else if !cur.is_empty() {
                cur.push(' ');
            }
            while w.len() > COLS {
                out.push(w.drain(..COLS).collect());
            }
            cur.extend(w);
        }
        out.push(cur);
    }
    out
}

/// Страницы капсулы: строки на языке игры.
fn texts(parts: [u8; 3], own: &Texts) -> Vec<Vec<Vec<char>>> {
    if let Some(id) = text_id(parts) {
        let text = own.0.get(&id).map_or("...", |t| t.as_str());
        return vec![wrap(text).iter().take(ROWS).map(|l| l.chars().collect()).collect()];
    }
    note_pages(parts).into_iter().map(|n| crate::lang::tr(note_text(n).unwrap_or_default()).lines().map(|l| l.chars().collect()).collect()).collect()
}

/// Место проектора в постройке: точка на полу.
pub fn body(m: &mut Model, at: Vec3) {
    m.holos.push(at);
}

/// Капсула: диск, три лапы и кольцо под линзу, низ на нуле.
pub fn capsule() -> Geo {
    let mut g = Geo::default();
    let black = [0.10, 0.11, 0.13];
    g.kind = Some(6);
    for k in 0..3 {
        let a = k as f32 * std::f32::consts::TAU / 3.0 + 0.4;
        let u = Vec3::new(a.cos(), 0.0, a.sin());
        g.tube(u * 0.24, u * 0.14 + Vec3::Y * 0.12, 0.022, 0.03, 8, black, Some(black));
    }
    g.lathe(Vec3::Y * 0.1, &[(0.0, -0.02), (0.13, -0.02), (0.19, 0.02), (0.2, 0.06), (0.17, 0.1), (0.11, 0.115), (0.1, 0.1), (0.0, 0.1)], 24, |k| if k == 3 { [0.30, 0.34, 0.36] } else { black });
    g
}

/// Капсула с линзой одним мешем: в руке, на земле и на пьедестале.
pub fn item_geo() -> Geo {
    let mut g = capsule();
    g.blob(Vec3::Y * LENS, Vec3::new(0.085, 0.045, 0.085), [0.16, 0.95, 0.38], 0.0, 0);
    g
}

/// Материал голограммы: непрозрачность не перекрывает ту, что уже в картинке, а складывается с ней. По сумме больше
/// единицы `near_pixels.wesl` узнаёт голограмму и не склеивает её пиксели в крупные блоки (у неё нет своей глубины,
/// блок выбирался по полу за ней, и буквы рвались).
#[derive(Asset, AsBindGroup, TypePath, Clone, Debug, Default)]
pub struct Sharp {}

impl MaterialExtension for Sharp {
    fn specialize(_: &MaterialExtensionPipeline, descriptor: &mut RenderPipelineDescriptor, _: &MeshVertexBufferLayoutRef, _: MaterialExtensionKey<Self>) -> Result<(), SpecializedMeshPipelineError> {
        for b in descriptor.fragment.iter_mut().flat_map(|f| f.targets.iter_mut()).flatten().filter_map(|t| t.blend.as_mut()) {
            b.alpha = BlendComponent { src_factor: BlendFactor::One, dst_factor: BlendFactor::One, operation: BlendOperation::Add };
        }
        Ok(())
    }
}

pub type HoloMat = ExtendedMaterial<StandardMaterial, Sharp>;

#[derive(Resource)]
pub struct HoloAssets {
    mat: Handle<HoloMat>,
    lens: Handle<Mesh>,
    body: Handle<Mesh>,
    body_mat: Handle<super::StructureMat>,
    beam: Handle<Mesh>,
}

pub fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<HoloMat>>, mut smats: ResMut<Assets<super::StructureMat>>) {
    let mut g = Geo::default();
    g.blob(Vec3::ZERO, Vec3::new(0.085, 0.045, 0.085), [1.0, 1.0, 1.0], 0.0, 0);
    commands.insert_resource(HoloAssets {
        // Цвет и плотность — в вершинах; туман не гасит.
        mat: mats.add(HoloMat { base: StandardMaterial { unlit: true, alpha_mode: AlphaMode::Blend, cull_mode: None, fog_enabled: false, depth_bias: IN_FRONT, ..default() }, extension: Sharp {} }),
        lens: meshes.add(g.build()),
        body: meshes.add(capsule().build()),
        body_mat: super::new_material(&mut smats),
        beam: meshes.add(beam()),
    });
}

/// Мигание линзы: короткая вспышка раз в несколько секунд.
#[derive(Component)]
pub struct Lens(f32);

/// Новый проектор получает линзу со своим материалом, а стоящий в постройке — и корпус.
pub fn dress(mut commands: Commands, assets: Res<HoloAssets>, mut mats: ResMut<Assets<StandardMaterial>>, q: Query<(Entity, &Projector), Added<Projector>>) {
    for (e, p) in &q {
        let mat = mats.add(StandardMaterial { base_color: Color::linear_rgb(0.02, 0.12, 0.05), unlit: true, ..default() });
        let phase = (e.index_u32() % 40) as f32 * 0.1;
        commands.entity(e).with_child((Lens(phase), Mesh3d(assets.lens.clone()), MeshMaterial3d(mat), Transform::from_xyz(0.0, LENS, 0.0), NotShadowCaster));
        if matches!(p.0, Source::Site { .. }) {
            commands.entity(e).with_child((Mesh3d(assets.body.clone()), MeshMaterial3d(assets.body_mat.clone())));
        }
    }
}

/// Забранные с места исчезают (и забранные другим игроком).
pub fn vanish(mut commands: Commands, stocked: Res<Stocked>, q: Query<(Entity, &Projector)>) {
    for (e, p) in &q {
        if let Source::Site { site, .. } = p.0
            && stocked.0.contains(&(site | TAKEN))
        {
            commands.entity(e).despawn();
        }
    }
}

pub fn blink(time: Res<Time>, holo: Query<&Hologram>, lens: Query<(&Lens, &ChildOf, &MeshMaterial3d<StandardMaterial>, &ViewVisibility)>, mut mats: ResMut<Assets<StandardMaterial>>) {
    for (l, parent, mat, seen) in &lens {
        if !seen.get() {
            continue;
        }
        let on = holo.iter().any(|h| h.from == parent.parent());
        let flash = (time.elapsed_secs() + l.0).rem_euclid(4.2) < 0.16;
        let want = if on { 5.0 } else if flash { 2.2 } else { 0.12 };
        let want = Color::linear_rgb(GREEN[0] * want, GREEN[1] * want, GREEN[2] * want);
        if mats.get(&mat.0).is_some_and(|m| m.base_color != want)
            && let Some(mut m) = mats.get_mut(&mat.0)
        {
            m.base_color = want;
        }
    }
}

pub fn aim(cam: Query<&GlobalTransform, With<PlayerCamera>>, q: Query<(Entity, &GlobalTransform), With<Projector>>, holo: Query<&Hologram>, mut interact: ResMut<Interact>) {
    let Ok(cam) = cam.single() else { return };
    for (e, tf) in &q {
        let at = tf.translation() + MIDDLE;
        if let Some(d) = ray_hit(cam, at, RADIUS) {
            let on = holo.iter().any(|h| h.from == e);
            interact.offer_at(e, d, if on { "[E] Дальше" } else { "[E] Коснуться линзы" }.into(), at);
        }
    }
}

fn open(commands: &mut Commands, meshes: &mut Assets<Mesh>, assets: &HoloAssets, from: Entity, lens: Vec3, page: usize, text: Vec<Vec<char>>) {
    let size = panel(&text);
    let h = commands
        .spawn((
            Hologram { from, page, text, t: 0.0, drawn: (usize::MAX, 0), closing: 0.0, size, at: None },
            Mesh3d(meshes.add(mesh(&[], size, 0, 0, 0.0))),
            MeshMaterial3d(assets.mat.clone()),
            Transform::from_translation(lens).with_scale(Vec3::splat(0.01)),
            NotShadowCaster,
            bevy::light::NotShadowReceiver,
            bevy::camera::visibility::NoFrustumCulling,
        ))
        .id();
    commands.spawn((Beam(h), Mesh3d(assets.beam.clone()), MeshMaterial3d(assets.mat.clone()), Transform::from_translation(lens).with_scale(Vec3::splat(0.01)), NotShadowCaster, bevy::camera::visibility::NoFrustumCulling)).with_child((
        PointLight { color: Color::srgb(0.3, 1.0, 0.5), intensity: 30_000.0, range: 8.0, shadow_maps_enabled: false, ..default() },
        Transform::from_xyz(0.0, 0.6, 0.0),
    ));
    play_at(SfxId::Eerie, lens);
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn act(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    interact: Res<Interact>,
    projectors: Query<(Entity, &Projector, &GlobalTransform)>,
    mut holo: Query<(Entity, &mut Hologram)>,
    assets: Res<HoloAssets>,
    mut meshes: ResMut<Assets<Mesh>>,
    (mut changes, own, mut pda): (ResMut<Changes>, Res<Texts>, ResMut<crate::pda::Pda>),
    mut cmds: MessageReader<crate::chat::ChatCommand>,
    cam: Query<&GlobalTransform, With<PlayerCamera>>,
) {
    // /holo — включить ближайший проектор сразу (для снимков).
    let forced = cmds.read().filter(|c| c.0.trim() == "holo").count() > 0;
    let target = if forced {
        let Ok(cam) = cam.single() else { return };
        projectors.iter().min_by(|a, b| a.2.translation().distance_squared(cam.translation()).total_cmp(&b.2.translation().distance_squared(cam.translation())))
    } else if keys.just_pressed(KeyCode::KeyE) {
        interact.target.and_then(|t| projectors.get(t).ok())
    } else {
        None
    };
    let Some((e, p, tf)) = target else { return };
    let parts = parts_of(p.0);
    let lens = tf.translation() + Vec3::Y * LENS;
    let list = texts(parts, &own);
    let mut page = Some(0);
    for (he, mut h) in &mut holo {
        if h.from == e && h.closing == 0.0 {
            // Ещё печатается — показать целиком, иначе дальше по записям.
            if h.shown() < h.len() {
                h.t = 1e3;
                return;
            }
            page = Some(h.page + 1).filter(|n| *n < list.len());
        }
        if page.is_some() {
            commands.entity(he).despawn();
        } else {
            h.closing = 0.001;
        }
    }
    let Some((n, text)) = page.and_then(|n| Some((n, list.get(n)?.clone()))) else { return };
    open(&mut commands, &mut meshes, &assets, e, lens, n, text);
    if let Some(note) = note_pages(parts).get(n) {
        changes.notes.insert(*note);
    } else if let Some((id, t)) = text_id(parts).and_then(|id| Some((id, own.0.get(&id)?))) {
        pda.keep_record(&format!("holo_{id}"), "Голограмма", t);
    }
}

/// Кирка разбивает крепление: капсула уходит в инвентарь с тем текстом, который в ней был.
#[allow(clippy::too_many_arguments)]
pub fn hit(
    mut commands: Commands,
    mut strikes: MessageReader<crate::hands::Strike>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    projectors: Query<(Entity, &Projector, &GlobalTransform, Option<&crate::craft::Placed>)>,
    rules: Res<crate::rules::Rules>,
    mut stocked: ResMut<Stocked>,
    mut obstacles: ResMut<crate::nature::Obstacles>,
    mut gain: MessageWriter<Gain>,
    mut notice: ResMut<Notice>,
    mut landed: MessageWriter<crate::viewmodel::bridge::StrikeLanded>,
    (mut debris, mut materials, time): (ResMut<crate::mining::debris::DebrisAssets>, ResMut<Assets<StandardMaterial>>, Res<Time>),
) {
    let Ok(cam) = camera.single() else {
        strikes.clear();
        return;
    };
    let mut gone = HashSet::new();
    for s in strikes.read() {
        let aimed = projectors
            .iter()
            .filter(|q| !gone.contains(&q.0))
            .filter_map(|q| ray_hit(cam, q.2.translation() + MIDDLE, RADIUS).map(|d| (d, q)))
            .min_by(|a, b| a.0.total_cmp(&b.0));
        let Some((dist, (e, p, tf, placed))) = aimed else { continue };
        // За стеной из блоков.
        if crate::building::grid::ray(cam.translation(), cam.forward().as_vec3(), dist - RADIUS).is_some() {
            continue;
        }
        landed.write(crate::viewmodel::bridge::StrikeLanded(crate::viewmodel::viewmodel_anim::Material::Rock));
        let at = tf.translation() + Vec3::Y * LENS;
        if !rules.creative() && s.tool != crate::inventory::Tool::Pickaxe {
            notice.0 = Some("Капсулу снимает кирка".into());
            continue;
        }
        match (p.0, placed) {
            (Source::Site { site, .. }, _) => {
                if !stocked.0.insert(site | TAKEN) {
                    continue;
                }
                commands.entity(e).despawn();
            }
            (_, Some(pl)) => crate::craft::remove_placed(&mut commands, &mut obstacles, e, pl, tf.translation()),
            _ => continue,
        }
        gone.insert(e);
        let mut rng = crate::mining::debris::Rng(0x4010_11AB ^ (time.elapsed_secs() * 1000.0) as u64);
        debris.burst(
            &mut commands,
            &mut materials,
            &mut rng,
            crate::mining::debris::Burst {
                at,
                spread: Vec3::splat(0.12),
                count: 12,
                colors: vec![[0.10, 0.11, 0.13], [0.30, 0.34, 0.36], [0.16, 0.95, 0.38]],
                size: (0.02, 0.05),
                speed: 1.5,
                up: 1.8,
                push: -cam.forward().as_vec3(),
                life: 1.0,
            },
        );
        play_at(SfxId::CrystalLight, at);
        gain.write(Gain { item: Item::Projector, count: 1, at, wear: 0, mods: Some(Mods { parts: parts_of(p.0), name: None }) });
    }
}

impl Hologram {
    fn len(&self) -> usize {
        self.text.iter().map(Vec::len).sum()
    }

    fn shown(&self) -> usize {
        ((self.t * SPEED) as usize).min(self.len())
    }
}

/// Где панель и какого она размера: `size` — в пикселях буквы, `tan` — полвысоты кадра на метр, `rows` — строк в картинке.
/// Вдали висит над линзой. Вблизи её место тянется под взгляд, чтобы текст не уходил за край экрана.
fn place_panel(lens: Vec3, cam: Vec3, fwd: Vec3, size: Vec2, tan: f32, aspect: f32, rows: f32) -> (Vec3, f32) {
    let m = size * PX;
    // Метров на метр расстояния: чёткий размер букв, но не больше экрана.
    let k = (2.0 * tan / rows * SHARP / PX).min(2.0 * tan * 0.80 / m.y).min(2.0 * tan * aspect * 0.66 / m.x);
    let away = lens.distance(cam);
    let s = k * away.clamp(1.3, GROW);
    let home = lens + Vec3::Y * (LIFT * s.min(1.0) + m.y * s * 0.5);
    let dir = (home - cam).normalize_or(fwd);
    let dist = home.distance(cam).max(1.3);
    let near = 1.0 - ((away - 4.2) / 1.8).clamp(0.0, 1.0);
    let a = dir.angle_between(fwd);
    // Отвернулся — не преследует.
    let dir = if near > 0.0 && a > 0.05 && a < 1.3 { Quat::IDENTITY.slerp(Quat::from_rotation_arc(dir, fwd), near * (1.0 - 0.05 / a)) * dir } else { dir };
    let at = cam + dir * dist;
    (at, k * dist.clamp(1.3, GROW))
}

/// Печать, дрожь, поворот к игроку; ушёл далеко или линза пропала — гаснет.
#[allow(clippy::type_complexity)]
pub fn run(
    mut commands: Commands,
    time: Res<Time>,
    cam: Query<(&GlobalTransform, &Projection), With<PlayerCamera>>,
    from: Query<&GlobalTransform, With<Projector>>,
    mut q: Query<(Entity, &mut Hologram, &mut Transform, &Mesh3d), Without<Beam>>,
    mut beams: Query<(Entity, &Beam, &mut Transform), Without<Hologram>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let Ok((cam, proj)) = cam.single() else { return };
    let (fov, aspect) = if let Projection::Perspective(p) = proj { (p.fov, p.aspect_ratio) } else { (1.2, 1.78) };
    let dt = time.delta_secs();
    for (e, mut h, mut tf, m) in &mut q {
        let Some(lens) = from.get(h.from).ok().map(|t| t.translation() + Vec3::Y * LENS).filter(|_| h.closing <= 0.18) else {
            commands.entity(e).despawn();
            continue;
        };
        if lens.distance(cam.translation()) > FAR && h.closing == 0.0 {
            h.closing = 0.001;
        }
        let was = h.shown();
        h.t += dt;
        if h.closing > 0.0 {
            h.closing += dt;
        }
        let (want, size) = place_panel(lens, cam.translation(), cam.forward().as_vec3(), h.size, (fov * 0.5).tan(), aspect, crate::pixel::size().y.max(1) as f32);
        let at = h.at.map_or(want, |p| p.lerp(want, 1.0 - (-16.0 * dt).exp()));
        h.at = Some(at);
        // Раскрывается из линии и сжимается в неё, как выключенный кинескоп.
        let grow = 1.0 - (1.0 - (h.t / 0.28).min(1.0)).powi(3);
        let shut = (1.0 - h.closing / 0.18).clamp(0.02, 1.0);
        *tf = Transform::from_translation(at).looking_to(at - cam.translation(), Vec3::Y).with_scale(Vec3::new(size * (0.4 + 0.6 * grow), size * (grow * shut).max(0.02), size));
        let low = at - tf.rotation * Vec3::Y * h.size.y * PX * 0.5 * tf.scale.y;
        for (_, _, mut b) in beams.iter_mut().filter(|b| b.1.0 == e) {
            // Вблизи панель опускается на саму линзу: луч лёг бы поверх текста.
            if low.y < lens.y + 0.04 {
                b.scale = Vec3::splat(1e-4);
                continue;
            }
            let up = (low - lens).normalize_or(Vec3::Y);
            let right = tf.rotation * Vec3::X;
            let z = right.cross(up).normalize_or(Vec3::Z);
            *b = Transform::from_translation(lens).with_rotation(Quat::from_mat3(&Mat3::from_cols(up.cross(z), up, z))).with_scale(Vec3::new(h.size.x * PX * 0.5 * tf.scale.x, low.distance(lens).max(0.01), 1.0));
        }
        let n = h.shown();
        if n > was && n % 3 == 0 {
            play_at(SfxId::PdaText, lens);
        }
        let beat = (h.t * 7.0) as u32;
        if h.drawn != (n, beat) {
            h.drawn = (n, beat);
            if let Some(mut mesh_) = meshes.get_mut(&m.0) {
                *mesh_ = mesh(&h.text, h.size, n, beat, h.t);
            }
        }
    }
    for (e, b, _) in &beams {
        if !q.contains(b.0) {
            commands.entity(e).despawn();
        }
    }
}

fn font() -> &'static HashMap<char, [u8; 13]> {
    static F: OnceLock<HashMap<char, [u8; 13]>> = OnceLock::new();
    F.get_or_init(|| {
        include_str!("../../assets/config/holo_font.txt")
            .lines()
            .filter_map(|l| {
                let (c, rows) = l.split_once(' ')?;
                let c = char::from_u32(u32::from_str_radix(c, 16).ok()?)?;
                let mut out = [0u8; 13];
                for (i, r) in out.iter_mut().enumerate() {
                    *r = u8::from_str_radix(rows.get(i * 2..i * 2 + 2)?, 16).ok()?;
                }
                Some((c, out))
            })
            .collect()
    })
}

fn noise(a: u32, b: u32) -> f32 {
    let h = (a.wrapping_mul(0x9E37_79B1) ^ b.wrapping_mul(0x85EB_CA77)).wrapping_mul(0xC2B2_AE3D);
    ((h ^ (h >> 15)) & 0xFFFF) as f32 / 65535.0
}

/// Высота строки текста в пикселях.
fn tall(l: &[char]) -> f32 {
    LINE * if l.is_empty() { GAP } else { 1.0 }
}

/// Размер панели под текст, пикселей буквы.
fn panel(text: &[Vec<char>]) -> Vec2 {
    let cols = text.iter().map(Vec::len).max().unwrap_or(0) as f32;
    Vec2::new((cols * STEP).max(MIN_W - 2.0 * PAD) + 2.0 * PAD, text.iter().map(|l| tall(l)).sum::<f32>() + 2.0 * PAD + 2.0)
}

/// Точки и треугольники голограммы: рисуются по порядку, поздние — поверх.
#[derive(Default)]
struct Sheet {
    pos: Vec<[f32; 3]>,
    col: Vec<[f32; 4]>,
    idx: Vec<u32>,
}

impl Sheet {
    /// Четырёхугольник: углы в пикселях, цвет с яркостью `k`, плотность по углам.
    fn quad(&mut self, p: [Vec2; 4], c: [f32; 3], k: f32, a: [f32; 4]) {
        let b = self.pos.len() as u32;
        for (p, a) in p.into_iter().zip(a) {
            self.pos.push([p.x * PX, p.y * PX, 0.0]);
            self.col.push([c[0] * k, c[1] * k, c[2] * k, a]);
        }
        self.idx.extend([b, b + 1, b + 2, b, b + 2, b + 3]);
    }

    /// Прямоугольник по двум углам в любом порядке.
    fn rect(&mut self, a: Vec2, b: Vec2, c: [f32; 3], k: f32, alpha: f32) {
        let (lo, hi) = (a.min(b), a.max(b));
        self.quad([lo, Vec2::new(hi.x, lo.y), hi, Vec2::new(lo.x, hi.y)], c, k, [alpha; 4]);
    }

    fn build(self) -> Mesh {
        let n = self.pos.len();
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.pos)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, 1.0]; n])
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.col)
            .with_inserted_indices(Indices::U32(self.idx))
    }
}

/// Луч: веер от линзы (начало) к нижнему краю панели (y = 1, x от −1 до 1), к верху тает.
fn beam() -> Mesh {
    let mut s = Sheet::default();
    let v = |x: f32, y: f32| Vec2::new(x, y) / PX;
    s.quad([v(-0.03, 0.0), v(0.03, 0.0), v(1.0, 1.0), v(-1.0, 1.0)], GREEN, 1.4, [0.34, 0.34, 0.05, 0.05]);
    for k in 0..5 {
        let x = -0.84 + k as f32 * 0.42;
        s.quad([v(-0.01, 0.0), v(0.01, 0.0), v(x + 0.05, 1.0), v(x - 0.05, 1.0)], GREEN, 1.8, [0.4, 0.4, 0.06, 0.06]);
    }
    s.build()
}

/// Меш панели: фон, узоры, обводка и первые `shown` букв. Лицом в +Z, начало — середина.
fn mesh(text: &[Vec<char>], size: Vec2, shown: usize, beat: u32, t: f32) -> Mesh {
    let mut s = Sheet::default();
    let v = Vec2::new;
    let (hw, hh) = ((size.x * 0.5).round(), (size.y * 0.5).round());
    const CUT: f32 = 8.0;
    let dark = [0.0, 0.030, 0.014];
    let flick = 0.92 + 0.08 * noise(beat, 7);
    let sides = [-1.0f32, 1.0];
    // Фон со срезанными углами.
    s.rect(v(-hw + CUT, -hh), v(hw - CUT, hh), dark, 1.0, 0.88);
    for x in sides {
        s.quad([v(x * (hw - CUT), -hh), v(x * hw, -hh + CUT), v(x * hw, hh - CUT), v(x * (hw - CUT), hh)], dark, 1.0, [0.88; 4]);
    }
    // Строки развёртки и бегущая светлая полоса.
    let mut y = -hh + 3.0;
    while y < hh - 2.0 {
        s.rect(v(-hw + 3.0, y), v(hw - 3.0, y + 1.0), GREEN, 0.5, 0.055);
        y += 3.0;
    }
    let run = hh - 4.0 - (t * 22.0).rem_euclid(size.y - 16.0);
    s.quad([v(-hw + 3.0, run - 8.0), v(hw - 3.0, run - 8.0), v(hw - 3.0, run), v(-hw + 3.0, run)], GREEN, 0.8, [0.0, 0.0, 0.10, 0.10]);
    // Обводка: толстая линия по краю, тонкая внутри.
    for (i, w, k) in [(0.0f32, 1.8f32, 1.7f32), (4.0, 0.9, 0.7)] {
        let (x, y, c) = (hw - i, hh - i, CUT - i * 0.4);
        for q in sides {
            s.rect(v(-x + c, q * y - w * 0.5), v(x - c, q * y + w * 0.5), GREEN, k * flick, 0.95);
            s.rect(v(q * x - w * 0.5, -y + c), v(q * x + w * 0.5, y - c), GREEN, k * flick, 0.95);
            for r in sides {
                let (a, b) = (v(q * (x - c), r * y), v(q * x, r * (y - c)));
                let n = (b - a).perp().normalize_or(Vec2::X) * w * 0.5;
                s.quad([a - n, b - n, b + n, a + n], GREEN, k * flick, [0.95; 4]);
            }
        }
    }
    // Углы: скобки и точка.
    for x in sides {
        for y in sides {
            let q = v(x, y);
            let at = |a: f32, b: f32| q * v(hw - 7.5 - a, hh - 7.5 - b);
            s.rect(at(0.0, 0.0), at(9.0, 1.2), GREEN, 1.3 * flick, 0.95);
            s.rect(at(0.0, 0.0), at(1.2, 9.0), GREEN, 1.3 * flick, 0.95);
            s.rect(at(3.0, 3.0), at(5.0, 5.0), GREEN, 1.7 * flick, 0.95);
        }
    }
    // Меандр сверху и снизу: ступеньки от середины к углам, по ним пробегает свет.
    let half = ((hw - 22.0) / 10.0).floor().max(1.0) as i32;
    for k in -half..half {
        let x = k as f32 * 10.0;
        let hot = 0.55 + 1.1 * (1.0 - ((t * 9.0 - k as f32).rem_euclid(24.0) / 4.0).min(1.0));
        for q in sides {
            for (x0, x1, a, b) in [(0.0, 6.0, 0.0, 1.0), (5.0, 6.0, 0.0, 3.4), (2.0, 6.0, 2.4, 3.4), (8.0, 9.0, 0.0, 1.0)] {
                s.rect(v(x + x0, q * (hh - 9.0 + a)), v(x + x1, q * (hh - 9.0 + b)), GREEN, hot * flick, 0.85);
            }
        }
    }
    // Бока: засечки, длина дрожит, как уровень сигнала.
    let n = ((hh - 22.0) / 5.0).floor().max(0.0) as i32;
    for k in -n..=n {
        let len = 1.5 + 3.5 * noise(beat / 2, (k + 60) as u32);
        for q in sides {
            s.rect(v(q * (hw - 7.0), k as f32 * 5.0 - 0.5), v(q * (hw - 7.0 - len), k as f32 * 5.0 + 0.5), GREEN, 0.8 * flick, 0.7);
        }
    }
    letters(&mut s, text, v(-hw + PAD, hh - PAD), shown, beat);
    s.build()
}

/// Первые `shown` букв текста, `from` — левый верхний угол.
fn letters(s: &mut Sheet, text: &[Vec<char>], from: Vec2, shown: usize, beat: u32) {
    let glyphs = font();
    let keys: Vec<char> = "#%&?/01<>=+".chars().collect();
    let mut k = 0usize;
    let mut y0 = from.y;
    for (row, line) in text.iter().enumerate() {
        // Изредка строка сдвигается на пиксель-другой.
        let slip = if noise(beat, row as u32 + 50) > 0.975 { (noise(beat, 3) * 5.0).floor() - 2.0 } else { 0.0 };
        for (i, c) in line.iter().enumerate() {
            k += 1;
            if k > shown {
                return;
            }
            let fresh = shown - k < 2 && shown < usize::MAX;
            let r = noise(beat, k as u32 * 13 + 1);
            let c = if *c != ' ' && (r > 0.998 || (fresh && r > 0.6)) { keys[(r * 977.0) as usize % keys.len()] } else { *c };
            let Some(bits) = glyphs.get(&c) else { continue };
            let x0 = from.x + i as f32 * STEP + slip;
            // Почти белая зелень: на тёмном фоне читается и без свечения, которое буквы размывало.
            let bright = if fresh { 2.6 } else { 1.0 };
            for (j, bits) in bits.iter().enumerate() {
                // Соседние точки ряда — одной полоской: меньше вершин и нет щелей.
                let mut x = 0;
                while x < 8 {
                    if bits >> (7 - x) & 1 == 0 {
                        x += 1;
                        continue;
                    }
                    let start = x;
                    while x < 8 && bits >> (7 - x) & 1 == 1 {
                        x += 1;
                    }
                    s.rect(Vec2::new(x0 + start as f32, y0 - (j as f32 + 1.15)), Vec2::new(x0 + x as f32, y0 - j as f32), [0.50, 1.0, 0.62], bright, 1.0);
                }
            }
        }
        y0 -= tall(line);
    }
}

// ---------- свой текст ----------

/// Куда и из какой клетки ставится капсула, пока пишут текст.
#[derive(Clone, Copy)]
struct Spot {
    at: Vec3,
    yaw: f32,
    hand: usize,
}

/// Окно «что будет в голограмме».
#[derive(Resource, Default)]
pub struct Editor {
    open: Option<Spot>,
    text: String,
    /// Готово: поставить с этим текстом.
    done: Option<(Spot, String)>,
    /// Клавиши, которыми закрыли окно: до отпускания игра их не видит.
    swallow: HashSet<KeyCode>,
}

impl Editor {
    /// Открыть для пустой капсулы.
    pub fn begin(&mut self, at: Vec3, yaw: f32, hand: usize) {
        self.text.clear();
        self.open = Some(Spot { at, yaw, hand });
    }

    fn push(&mut self, s: &str) {
        for c in s.chars() {
            // Только буквы, которые есть в шрифте голограммы; пробелы и переводы строк — можно.
            if c != '\n' && c != ' ' && !font().contains_key(&c) {
                continue;
            }
            self.text.push(c);
            if wrap(&self.text).len() + usize::from(self.text.ends_with('\n')) > ROWS {
                self.text.pop();
            }
        }
    }
}

/// Текст пишут только в пустую капсулу; с записями AyuField или уже написанным она ставится сразу.
pub fn needs_text(parts: [u8; 3]) -> bool {
    note_pages(parts).is_empty() && text_id(parts).is_none()
}

/// Содержимое поставленной капсулы для сохранения и сети.
pub fn store(parts: [u8; 3]) -> [Option<Stack>; CHEST_SLOTS] {
    let mut s = [None; CHEST_SLOTS];
    s[0] = Some(Stack { mods: Mods { parts, name: None }, ..Stack::new(Item::Projector, 1) });
    s
}

pub fn from_store(s: Option<[Option<Stack>; CHEST_SLOTS]>) -> Projector {
    Projector(Source::Placed(s.and_then(|s| s[0]).map_or([0; 3], |s| s.mods.parts)))
}

/// Пока пишут, игра не видит ни клавиш, ни мыши (как у записки).
#[allow(clippy::too_many_arguments)]
pub fn type_text(
    mut events: MessageReader<KeyboardInput>,
    mut ed: ResMut<Editor>,
    screen: Res<crate::menu::Screen>,
    death: Res<crate::death_system::DeathState>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    mut motion: ResMut<AccumulatedMouseMotion>,
    mut scroll: ResMut<AccumulatedMouseScroll>,
) {
    if ed.open.is_none() && ed.swallow.is_empty() {
        events.clear();
        return;
    }
    let was = ed.open.is_some();
    let shift = |k: &KeyCode| matches!(k, KeyCode::ShiftLeft | KeyCode::ShiftRight);
    let shifted = keys.get_pressed().any(shift);
    for e in events.read() {
        if e.state == ButtonState::Released {
            ed.swallow.remove(&e.key_code);
            continue;
        }
        let Some(spot) = ed.open else { continue };
        match &e.logical_key {
            Key::Enter if shifted => ed.push("\n"),
            Key::Enter => {
                let text = ed.text.trim_end().to_string();
                if !text.is_empty() {
                    ed.done = Some((spot, text));
                    ed.open = None;
                    ed.swallow.insert(e.key_code);
                }
            }
            Key::Escape => {
                ed.open = None;
                ed.swallow.insert(e.key_code);
            }
            Key::Backspace => {
                ed.text.pop();
            }
            Key::Space => ed.push(" "),
            Key::Character(s) => ed.push(s),
            _ => {}
        }
    }
    if *screen != crate::menu::Screen::Playing || !death.alive() {
        ed.open = None;
    }
    if was {
        // Shift остаётся нажатым: по нему здесь же переносят строку.
        for k in keys.get_pressed().copied().filter(|k| !shift(k)).collect::<Vec<_>>() {
            keys.reset(k);
        }
        mouse.reset_all();
        motion.delta = Vec2::ZERO;
        scroll.delta = Vec2::ZERO;
    }
    for k in &ed.swallow {
        keys.reset(*k);
    }
}

/// Текст готов: записать его и поставить капсулу.
pub fn finish(mut ed: ResMut<Editor>, mut own: ResMut<Texts>, mut inv: ResMut<Inventory>, rules: Res<crate::rules::Rules>, mut notice: ResMut<Notice>, mut place: MessageWriter<crate::craft::SpawnPlaced>, time: Res<Time>) {
    if ed.done.is_none() {
        return;
    }
    let Some((spot, text)) = ed.done.take() else { return };
    let slot = if spot.hand == crate::inventory::OFF { inv.off_active() } else { inv.slots.get(spot.hand).copied().flatten() };
    let Some(_) = slot.filter(|s| s.item == Item::Projector && needs_text(s.mods.parts)) else {
        notice.0 = Some("Капсулы в руке уже нет".into());
        return;
    };
    let mut h = 0x811C_9DC5u32 ^ time.elapsed().as_nanos() as u32;
    for b in text.bytes() {
        h = (h ^ b as u32).wrapping_mul(0x0100_0193);
    }
    let id = loop {
        h = h.wrapping_mul(0x9E37_79B1).rotate_left(13) ^ 0x5A17;
        // Третий байт не ноль: по нему свой текст отличается от записей.
        let id = (h & 0x00FF_FFFF) | 0x0001_0000;
        if !own.0.contains_key(&id) {
            break id;
        }
    };
    if let Ok(mut v) = OUTBOX.lock() {
        v.push((id, text.clone()));
    }
    own.0.insert(id, text);
    if !rules.creative() {
        inv.use_one(spot.hand);
    }
    place.write(crate::craft::SpawnPlaced { item: Item::Projector, at: spot.at, yaw: spot.yaw, store: Some(store(text_parts(id))) });
}

#[derive(Component)]
pub struct EditRoot;
#[derive(Component)]
pub struct EditText;
#[derive(Component)]
pub struct EditCount;

#[allow(clippy::type_complexity)]
pub fn draw_editor(
    mut commands: Commands,
    time: Res<Time>,
    ed: Res<Editor>,
    fonts: Res<crate::style::Fonts>,
    root: Query<Entity, With<EditRoot>>,
    mut text: Query<&mut Text, (With<EditText>, Without<EditCount>)>,
    mut count: Query<&mut Text, (With<EditCount>, Without<EditText>)>,
) {
    if ed.open.is_none() {
        for e in &root {
            commands.entity(e).despawn();
        }
        return;
    }
    if root.is_empty() {
        let green = Color::srgb(0.35, 1.0, 0.55);
        let dim = Color::srgb(0.25, 0.60, 0.36);
        commands
            .spawn((EditRoot, Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), align_items: AlignItems::Center, justify_content: JustifyContent::Center, ..default() }, GlobalZIndex(60)))
            .with_children(|c| {
                c.spawn((
                    Node { width: Val::Px(560.0), padding: UiRect::all(Val::Px(7.0)), border: UiRect::all(Val::Px(2.0)), ..default() },
                    BackgroundColor(Color::srgba(0.0, 0.05, 0.025, 0.94)),
                    BorderColor::all(green),
                ))
                .with_children(|c| {
                    c.spawn((Node { width: Val::Percent(100.0), padding: UiRect::all(Val::Px(18.0)), border: UiRect::all(Val::Px(1.0)), flex_direction: FlexDirection::Column, row_gap: Val::Px(12.0), ..default() }, BorderColor::all(dim))).with_children(|p| {
                        p.spawn(Node { justify_content: JustifyContent::SpaceBetween, ..default() }).with_children(|h| {
                            h.spawn((Text::new("ЧТО БУДЕТ В ГОЛОГРАММЕ"), fonts.text(17.0), TextColor(green)));
                            h.spawn((EditCount, Text::new(""), crate::lang::Verbatim, fonts.text(15.0), TextColor(dim)));
                        });
                        p.spawn(Node { min_height: Val::Px(300.0), ..default() }).with_child((EditText, Text::new(""), crate::lang::Verbatim, fonts.text(19.0), TextColor(Color::srgb(0.75, 1.0, 0.82))));
                        p.spawn((Text::new("Enter — поставить, Shift+Enter — новая строка, Esc — отмена"), fonts.text(14.0), TextColor(dim)));
                    });
                });
            });
        return;
    }
    let mut lines = wrap(&ed.text);
    if ed.text.ends_with('\n') || lines.is_empty() {
        lines.push(String::new());
    }
    let n = lines.len();
    let mut s = lines.join("\n");
    s.push(if ((time.elapsed_secs() * 2.0) as u32).is_multiple_of(2) { '_' } else { ' ' });
    if let Ok(mut t) = text.single_mut()
        && t.0 != s
    {
        t.0 = s;
    }
    let want = format!("{n} / {ROWS}");
    if let Ok(mut t) = count.single_mut()
        && t.0 != want
    {
        t.0 = want;
    }
}

// ---------- сохранение ----------

pub fn escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\n', "\\n")
}

pub fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
        } else if let Some(c) = it.next() {
            out.push(if c == 'n' { '\n' } else { c });
        }
    }
    out
}

pub fn save_lines(world: &World) -> Vec<String> {
    let mut v: Vec<String> = world.get_resource::<Texts>().map_or(Vec::new(), |t| t.0.iter().map(|(id, s)| format!("holotext {id} {}", escape(s))).collect());
    v.sort();
    v
}

pub fn load(world: &mut World, lines: &[String]) {
    let map = lines.iter().filter_map(|l| l.trim().strip_prefix("holotext ")?.split_once(' ')).filter_map(|(id, s)| Some((id.parse().ok()?, unescape(s)))).collect();
    take_outbox();
    world.insert_resource(Texts(map));
}

/// Пришедший по сети текст не длиннее, чем можно написать.
pub fn text_ok(s: &str) -> bool {
    s.len() <= COLS * ROWS * 4 && wrap(s).len() <= ROWS
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Четыре записи раздаются на любое число руин, каждая где-то есть; последняя — в крепости.
    #[test]
    fn every_record_can_be_found_in_any_world() {
        let site = |id, kind| Site { id, kind, pos: Vec2::ZERO, turn: 0, level: 0.0, span: 0.0, seed: 0 };
        for n in 1..=6u32 {
            let mut list: Vec<Site> = (0..n).map(|i| site(1000 + i, Kind::Ruins)).collect();
            list.push(site(1000 + n, Kind::Fort));
            let mut got: Vec<u8> = list.iter().flat_map(|s| pages(&list, s.id, s.kind)).collect();
            assert!(list.iter().all(|s| !pages(&list, s.id, s.kind).is_empty()));
            got.sort_unstable();
            got.dedup();
            assert_eq!(got, (FIRST..=LAST).collect::<Vec<_>>(), "руин {n}");
        }
    }

    /// Каждая буква записей есть в шрифте голограммы (и по-английски), строки не шире луча, есть запись КПК.
    #[test]
    fn records_have_glyphs_translations_and_pda_entries() {
        for note in FIRST..=LAST {
            let ru = note_text(note).expect("текст");
            let en = crate::lang::translate_for_test(ru);
            assert!(en != ru, "нет перевода {note}");
            for text in [ru, en.as_str()] {
                for l in text.lines() {
                    assert!(l.chars().count() <= 28, "длинно: {l}");
                    assert!(l.chars().all(|c| c == ' ' || font().contains_key(&c)), "нет буквы: {l}");
                }
                assert!(text.lines().count() <= ROWS && !text.contains('!'));
            }
            assert!(crate::pda::entries().iter().any(|e| e.when == crate::pda::When::Wreck(note)), "КПК {note}");
            let all: Vec<Vec<char>> = ru.lines().map(|l| l.chars().collect()).collect();
            assert!(mesh(&all, panel(&all), usize::MAX, 1, 5.0).count_vertices() > 400);
        }
    }

    /// Проектор есть в каждых руинах и в крепости и не замурован.
    #[test]
    fn projectors_stand_free() {
        for (kind, v) in [(Kind::Ruins, 0u64), (Kind::Ruins, 1), (Kind::Ruins, 2), (Kind::Fort, 0)] {
            let m = super::super::models::build(&Site { id: 1, kind, pos: Vec2::ZERO, turn: 0, level: 0.0, span: 0.0, seed: (v << 33) | 7 });
            assert_eq!(m.holos.len(), 1, "{kind:?} {v}");
            let at = m.holos[0] + Vec3::Y * LENS;
            let hit = m.body.solids.iter().find(|b| at.cmpgt(b.0).all() && (at + Vec3::Y * 0.05).cmplt(b.1).all());
            assert!(hit.is_none(), "{kind:?} {v}: {at} в {hit:?}");
            let foot = at.y - LENS;
            assert!(foot.abs() < 0.05 || kind == Kind::Fort || m.body.solids.iter().any(|b| b.0.x <= at.x && b.1.x >= at.x && b.0.z <= at.z && b.1.z >= at.z && (b.1.y - foot).abs() < 0.12), "{kind:?} {v}: висит {at}");
        }
    }

    /// Панель целиком в кадре с любого расстояния, даже вплотную к линзе, и буквы не мельче точки картинки.
    #[test]
    fn panel_always_fits_the_screen() {
        let (tan, aspect, rows) = ((75f32.to_radians() * 0.5).tan(), 16.0 / 9.0, 270.0);
        let text: Vec<Vec<char>> = (0..ROWS).map(|_| vec!['a'; COLS]).collect();
        let size = panel(&text);
        for d in [0.3f32, 0.8, 1.5, 2.2, 3.0, 3.8] {
            let (lens, cam) = (Vec3::new(0.0, 0.2, 0.0), Vec3::new(0.0, 1.7, d));
            let fwd = (lens - cam).normalize();
            let (at, s) = place_panel(lens, cam, fwd, size, tan, aspect, rows);
            let dist = at.distance(cam);
            let half = size * PX * s * 0.5 / dist;
            let off = (at - cam).normalize().angle_between(fwd).tan();
            assert!(off + half.y < tan * 1.06, "{d} м: сдвиг {off}, половина {}, кадр {tan}", half.y);
            assert!(PX * s / dist / (2.0 * tan / rows) > 1.0, "{d} м: мелко");
        }
    }

    /// Снимает только кирка, один раз и с тем, что в капсуле было.
    #[test]
    fn pickaxe_takes_the_capsule_with_its_text() {
        use crate::inventory::Tool;
        let _seed = crate::world::terrain::lock_seed(0);
        let mut app = App::new();
        app.add_plugins(AssetPlugin::default())
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .init_resource::<Time>()
            .init_resource::<crate::rules::Rules>()
            .init_resource::<Stocked>()
            .init_resource::<crate::nature::Obstacles>()
            .init_resource::<Notice>()
            .init_resource::<crate::mining::debris::DebrisAssets>()
            .add_message::<crate::hands::Strike>()
            .add_message::<Gain>()
            .add_message::<crate::viewmodel::bridge::StrikeLanded>()
            .add_systems(Update, hit);
        app.world_mut().spawn((PlayerCamera, GlobalTransform::from(Transform::from_xyz(0.0, 501.6, 1.0).looking_at(Vec3::Y * 500.0 + MIDDLE, Vec3::Y))));
        let src = Source::Site { site: 77, kind: Kind::Fort };
        let e = app.world_mut().spawn((Projector(src), GlobalTransform::from_xyz(0.0, 500.0, 0.0))).id();
        let gains = |app: &mut App| app.world_mut().resource_mut::<Messages<Gain>>().drain().map(|g| (g.item, g.mods.unwrap().parts)).collect::<Vec<_>>();
        app.world_mut().write_message(crate::hands::Strike { tool: Tool::Axe });
        app.update();
        assert!(gains(&mut app).is_empty() && app.world().get_entity(e).is_ok(), "топор не снимает");
        for _ in 0..2 {
            app.world_mut().write_message(crate::hands::Strike { tool: Tool::Pickaxe });
        }
        app.update();
        assert_eq!(gains(&mut app), vec![(Item::Projector, [LAST, 1, 0])]);
        assert!(app.world().get_entity(e).is_err() && app.world().resource::<Stocked>().0.contains(&(77 | TAKEN)));
        assert!(!needs_text([LAST, 1, 0]), "текст руин не переписать");
        assert!(crate::craft::RECIPES.iter().any(|r| r.out == Item::Projector && needs_text(r.stack().mods.parts)), "с верстака — пустая");
    }

    #[test]
    fn own_text_wraps_saves_and_keeps_its_number() {
        let lines = wrap("первая строка и ещё слова, которые не влезут\n\nконец");
        assert!(lines.len() == 4 && lines.iter().all(|l| l.chars().count() <= COLS) && lines[2].is_empty());
        assert_eq!(wrap(&"я".repeat(60)).len(), 3);
        for t in ["a\nb", "путь C:\\new\nline", ""] {
            assert_eq!(unescape(&escape(t)), t);
        }
        let parts = text_parts(0x12_3456);
        assert_eq!(text_id(parts), Some(0x12_3456));
        assert!(!needs_text(parts) && needs_text([0; 3]) && !needs_text([FIRST, 2, 0]));
        assert_eq!(note_pages([FIRST + 3, 4, 0]), vec![FIRST + 3, FIRST + 4]);
        // Части переживают строку сохранения (у инструментов они обрезаны лестницей материалов).
        let st = store(parts)[0].unwrap();
        let text = crate::save::stack_text(&st);
        assert_eq!(crate::save::stack_from(&text.split_whitespace().collect::<Vec<_>>()).unwrap().mods.parts, parts);
        let mut ed = Editor::default();
        ed.push(&"строка\n".repeat(40));
        assert!(text_ok(&ed.text));
    }
}
