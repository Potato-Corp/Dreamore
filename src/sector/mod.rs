//! Технический сектор Velora Center (docs/ENDING_SECTOR.md): прототип локации обычной
//! концовки. Сюжета и концовки здесь нет — только место, терминалы-заглушки и вход-выход.
//!
//! Где: отдельное подземное пространство глубоко под главным корпусом Velora (`anchor`,
//! постройка `Kind::Hq`, `structures/hq.rs`: одна на мир, далеко, обычно в Дюнах),
//! ниже шахты лагеря и всех ходов, поэтому не пересекается ни с чем. Пол сектора на
//! `anchor().y`, планировка в `layout`, геометрия в `build`, окно терминала в `terminal`.
//!
//! Вход: люк в полу служебного зала главного корпуса, рядом лампа: красная — заперт,
//! зелёная — открыт (таблица Ларбадора заполнена или `/sector open`). E — катсцена (`ride`):
//! штурвал поворачивается, пар, экран темнеет, игрок внизу в лифтовой. Выход: постоять в
//! клети лифта или E по пульту — обратно к люку.
//! После заполнения таблицы стрелка `/locate` ведёт к ближайшему люку (один раз).
//!
//! Связь с остальной игрой: пол — `camp::mine::terrain_ground`, стены — `collide` (здесь)
//! из `player::movement`, мебель — коробки построек (`structures::collide`). Свет шахты
//! (`camp::underground`) сектор не трогает: у него свой туман и рассеянный свет (`ambience`).

pub mod build;
pub mod doors;
pub mod layout;
pub mod ending;
mod credits_art;
pub mod ride;
pub mod secret;
mod tacos;
pub mod terminal;

use crate::books::Books;
use crate::drops::{Aiming, Interact};
use crate::inventory::{Inventory, InventoryUi, Notice};
use crate::larbador::Larbador;
use crate::player::{Player, PlayerCamera};
use crate::structures::geo::Box3;
use crate::structures::sites::{self, Kind};
use bevy::pbr::{DistanceFog, FogFalloff};
use bevy::prelude::*;
use std::sync::RwLock;

/// Пол сектора по высоте мира: глубже шахты лагеря и всех ходов.
pub const FLOOR_Y: f32 = -240.0;
/// Где сектор, если в мире нет Velora Center (тестовые миры).
const FALLBACK: Vec2 = Vec2::new(900.0, 900.0);
/// Номер коробок сектора в реестре столкновений построек.
const COLLIDE_ID: u32 = 0x5EC7_0000;
/// Ближе этого (по прямой до опоры) сектор стоит в мире, дальше убирается.
const SHOW: f32 = 140.0;
/// С какого расстояния жмут E по люку, терминалу и пульту.
const REACH: f32 = 2.6;
/// Сколько секунд экран чёрный при спуске и подъёме (затем светлеет, `SleepFade`).
const FADE: f32 = 2.2;

pub struct SectorPlugin;

impl Plugin for SectorPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((doors::DoorsPlugin, ride::RidePlugin))
            .init_resource::<SectorState>()
            .init_resource::<SceneCache>()
            .init_resource::<terminal::SkipTyping>()
            .init_resource::<ending::Ending>()
            .init_resource::<secret::Secret>()
            .add_systems(Startup, spawn_targets)
            .add_systems(
                Update,
                (
                    scene,
                    aim.in_set(Aiming),
                    use_key.run_if(crate::menu::playing).run_if(crate::chat::chat_closed).after(Aiming),
                    guide.run_if(crate::menu::playing),
                    command,
                    screens,
                    flicker,
                    hatch_lamp,
                    auto_enter.run_if(crate::menu::playing),
                    tacos::play.run_if(crate::menu::playing),
                    tacos::stop.run_if(not(crate::menu::playing)),
                    (terminal::spawn_ui, terminal::window_input, terminal::draw_window).chain(),
                    (ending::spawn, ending::trigger, secret::spawn, secret::input, ending::run, secret::collect, secret::draw, ending::final_scene, ending::motion, ending::panels, ending::skip_and_art, ending::music, ending::film).chain(),
                ),
            )
            .add_systems(PostUpdate, ambience)
            .add_systems(Last, ending::hush);
    }
}

// ---------- состояние и сохранение ----------

/// Что игрок сделал в секторе (сохраняется строками `sector`).
#[derive(Resource, Default, Clone, Debug, PartialEq)]
pub struct SectorState {
    /// Прочитанные терминалы.
    pub read: [bool; terminal::INFO.len()],
    /// Был в секторе.
    pub visited: bool,
    /// Люк открыт командой (без заполненной таблицы).
    pub unlocked: bool,
    /// Стрелка к люку уже показана.
    pub guided: bool,
    /// Финал с титрами уже показан (`ending`).
    pub ended: bool,
    /// Куда вернуться наверх: ноги и yaw (у люка, через который спустились).
    pub back: Option<(Vec3, f32)>,
}

pub fn save_lines(world: &World) -> Vec<String> {
    let st = world.resource::<SectorState>();
    let mut v = Vec::new();
    for (flag, name) in [(st.visited, "visited"), (st.unlocked, "unlocked"), (st.guided, "guided"), (st.ended, "ended")] {
        if flag {
            v.push(name.to_string());
        }
    }
    for (i, r) in st.read.iter().enumerate() {
        if *r {
            v.push(format!("read {i}"));
        }
    }
    if let Some((p, yaw)) = st.back {
        v.push(format!("back {} {} {} {yaw}", p.x, p.y, p.z));
    }
    v
}

pub fn parse(lines: &[String]) -> SectorState {
    let mut st = SectorState::default();
    for l in lines {
        let w: Vec<&str> = l.split_whitespace().collect();
        match w.as_slice() {
            ["visited"] => st.visited = true,
            ["unlocked"] => st.unlocked = true,
            ["guided"] => st.guided = true,
            ["ended"] => st.ended = true,
            ["read", n] => {
                if let Some(r) = n.parse::<usize>().ok().and_then(|n| st.read.get_mut(n)) {
                    *r = true;
                }
            }
            ["back", x, y, z, yaw] => {
                if let (Ok(x), Ok(y), Ok(z), Ok(yaw)) = (x.parse(), y.parse(), z.parse(), yaw.parse()) {
                    st.back = Some((Vec3::new(x, y, z), yaw));
                }
            }
            _ => {}
        }
    }
    st
}

pub fn load(world: &mut World, lines: &[String]) {
    *world.resource_mut::<SectorState>() = parse(lines);
}

/// Новый мир: всё сначала.
pub fn reset(world: &mut World) {
    *world.resource_mut::<SectorState>() = SectorState::default();
}

// ---------- где сектор ----------

/// (зерно мира, ревизия построек, опора).
static ANCHOR: RwLock<Option<(u32, u32, Vec3)>> = RwLock::new(None);

/// Опора сектора: под главным корпусом Velora, пол на `FLOOR_Y`.
pub fn anchor() -> Vec3 {
    let seed = crate::world::terrain::world_seed();
    let rev = sites::revision();
    if let Ok(g) = ANCHOR.read()
        && let Some((s, r, a)) = *g
        && s == seed
        && r == rev
    {
        return a;
    }
    let at = sites::all().into_iter().filter(|s| s.kind == Kind::Hq).min_by_key(|s| s.id).map_or(FALLBACK, |s| s.pos);
    let a = Vec3::new(at.x, FLOOR_Y, at.y);
    if let Ok(mut g) = ANCHOR.write() {
        *g = Some((seed, rev, a));
    }
    a
}

/// Точка в секторе (ноги или глаза).
pub fn inside(p: Vec3) -> bool {
    // Быстрый отказ для всего, что на поверхности и в шахте.
    if p.y > FLOOR_Y + 20.0 || p.y < FLOOR_Y - 10.0 {
        return false;
    }
    let l = p - anchor();
    layout::room_at(l.xz()).is_some()
}

/// Пол под точкой в секторе.
pub fn ground(p: Vec3) -> Option<f32> {
    inside(p).then_some(FLOOR_Y)
}

/// Шаг тела в секторе: за стены не выйти, вдоль стены скользим.
pub fn collide(from: Vec3, to: Vec3, r: f32) -> Vec3 {
    let a = anchor();
    let ok = |p: Vec3| layout::walkable((p - a).xz(), r);
    if ok(to) || !ok(from) {
        return to;
    }
    for q in [Vec3::new(to.x, to.y, from.z), Vec3::new(from.x, to.y, to.z)] {
        if ok(q) {
            return q;
        }
    }
    from.with_y(to.y)
}

/// Люк главного корпуса: середина и точка перед ним (куда встать, выйдя наверх) с yaw.
fn hatches() -> Vec<(Vec3, Vec3, f32)> {
    sites::all()
        .into_iter()
        .filter(|s| s.kind == Kind::Hq)
        .map(|s| {
            let rot = s.rot();
            let at = s.origin() + rot * crate::structures::hq::HATCH;
            let front = s.origin() + rot * crate::structures::hq::HATCH_FRONT;
            // Стоя у люка, смотрим от него (к центру холла).
            let away = (rot * Vec3::Z).xz();
            (at, front, (-away.x).atan2(-away.y))
        })
        .collect()
}

/// Середины ящиков с нубами на крышах главных корпусов.
pub(super) fn noob_crates() -> Vec<Vec3> {
    sites::all().into_iter().filter(|s| s.kind == Kind::Hq).map(|s| s.origin() + s.rot() * (crate::structures::hq::NOOB_CRATE + Vec3::Y * 0.7)).collect()
}

/// Точка внутри главного корпуса (любого этажа или верхнего блока).
pub(super) fn in_hq(p: Vec3) -> bool {
    sites::all().into_iter().filter(|s| s.kind == Kind::Hq).any(|s| crate::structures::hq::indoors(s.rot().inverse() * (p - s.origin())))
}

// ---------- сцена ----------

#[derive(Resource, Default)]
struct SceneCache {
    built: Option<Built>,
    root: Option<Entity>,
    /// Опора, под которой стоит сцена.
    at: Option<Vec3>,
}

/// Яркость светящегося в секторе (ярче белого — для bloom).
const G: f32 = crate::structures::GLOW;

struct Built {
    body: Handle<Mesh>,
    glow: Handle<Mesh>,
    screen: Handle<Mesh>,
    body_mat: Handle<crate::structures::StructureMat>,
    glow_mat: Handle<StandardMaterial>,
    lamp_mesh: Handle<Mesh>,
    solids: Vec<Box3>,
    lights: Vec<build::Lamp>,
    screens: Vec<build::Screen>,
    /// Материалы экранов: [терминал] → (новый, прочитан).
    screen_mats: Vec<(Handle<StandardMaterial>, Handle<StandardMaterial>)>,
    lamp_mat: Handle<StandardMaterial>,
}

#[derive(Component)]
struct SectorRoot;

/// Экран терминала `.0` (на него наводятся и жмут E).
#[derive(Component)]
pub struct TermScreen(pub usize);

/// Мигающий огонёк «не прочитано» над экраном терминала.
#[derive(Component)]
struct NewLamp(usize);

/// Пульт лифта в лифтовой.
#[derive(Component)]
struct LiftPanel;

/// Цель E «люк» (одна на все люки, сама в мире не видна).
#[derive(Component)]
struct HatchTarget;

#[derive(Component)]
struct Flicker {
    base: f32,
    phase: f32,
}

/// Цель для E: терминал склада главного корпуса (T-06).
#[derive(Component)]
struct HqTermTarget;

/// Цель E: ящик с нубами на крыше главного корпуса.
#[derive(Component)]
struct NoobCrateTarget;

/// Номер терминала склада в `terminal::INFO`.
const HQ_TERM: usize = layout::TERMINALS.len();

fn spawn_targets(mut commands: Commands) {
    commands.spawn((HatchTarget, Transform::default()));
    commands.spawn((HqTermTarget, Transform::default()));
    commands.spawn((NoobCrateTarget, Transform::default()));
}

/// Экраны терминалов складов главных корпусов (в мире).
fn hq_terminals() -> Vec<Vec3> {
    sites::all().into_iter().filter(|s| s.kind == Kind::Hq).map(|s| s.origin() + s.rot() * crate::structures::hq::TERMINAL).collect()
}

fn flat_quad(half: Vec2) -> Mesh {
    let mut g = crate::structures::geo::Geo::default();
    g.surface(2, 2, false, |u, v| (Vec3::new(-half.x + 2.0 * half.x * u, -half.y + 2.0 * half.y * v, 0.0), [1.0, 1.0, 1.0]));
    g.build()
}

#[allow(clippy::too_many_arguments)]
fn scene(
    mut commands: Commands,
    mut cache: ResMut<SceneCache>,
    st: Res<SectorState>,
    player: Query<&Transform, With<Player>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut smats: ResMut<Assets<crate::structures::StructureMat>>,
) {
    let Ok(ptf) = player.single() else { return };
    let a = anchor();
    let near = ptf.translation.distance(a) < SHOW;
    // Опора сменилась (новый мир) или игрок ушёл — убрать.
    if let Some(root) = cache.root
        && (!near || cache.at != Some(a))
    {
        if let Ok(mut e) = commands.get_entity(root) {
            e.despawn();
        }
        cache.root = None;
        cache.at = None;
    }
    if !near || cache.root.is_some() {
        return;
    }
    if cache.built.is_none() {
        let s = build::build();
        let solids = s.body.solids.clone();
        let screen_mats = terminal::INFO
            .iter()
            .map(|i| {
                let c = i.screen;
                let new = mats.add(StandardMaterial { base_color: (Color::srgb(c[0] * 0.55, c[1] * 0.55, c[2] * 0.55).to_linear() * G).into(), unlit: true, ..default() });
                let read = mats.add(StandardMaterial { base_color: Color::srgb(c[0] * 0.2, c[1] * 0.2, c[2] * 0.2), unlit: true, ..default() });
                (new, read)
            })
            .collect();
        cache.built = Some(Built {
            body: meshes.add(s.body.build()),
            glow: meshes.add(s.glow.build()),
            screen: meshes.add(flat_quad(Vec2::ONE)),
            body_mat: crate::structures::new_material(&mut smats),
            glow_mat: mats.add(StandardMaterial { base_color: Color::linear_rgb(G, G, G), unlit: true, ..default() }),
            lamp_mesh: meshes.add(Sphere::new(0.035).mesh().ico(2).unwrap_or_else(|_| Sphere::new(0.035).mesh().uv(8, 6))),
            lamp_mat: mats.add(StandardMaterial { base_color: (Color::srgb(1.0, 0.7, 0.15).to_linear() * G).into(), unlit: true, ..default() }),
            solids,
            lights: s.lights,
            screens: s.screens,
            screen_mats,
        });
    }
    let Some(b) = cache.built.as_ref() else { return };
    // Коробки мебели — в реестр построек (в осях мира).
    crate::structures::collide::register(COLLIDE_ID, b.solids.iter().map(|(lo, hi)| (*lo + a, *hi + a)).collect());
    let root = commands
        .spawn((SectorRoot, Transform::from_translation(a), Visibility::default()))
        .with_children(|p| {
            p.spawn((Mesh3d(b.body.clone()), MeshMaterial3d(b.body_mat.clone())));
            p.spawn((Mesh3d(b.glow.clone()), MeshMaterial3d(b.glow_mat.clone()), bevy::light::NotShadowCaster));
            for (i, l) in b.lights.iter().enumerate() {
                let mut e = p.spawn((PointLight { color: l.color, intensity: l.power, range: l.range, shadow_maps_enabled: false, ..default() }, Transform::from_translation(l.at)));
                if l.flicker {
                    e.insert(Flicker { base: l.power, phase: i as f32 * 2.3 });
                }
            }
            for (i, sc) in b.screens.iter().enumerate() {
                let mat = if st.read[i] { b.screen_mats[i].1.clone() } else { b.screen_mats[i].0.clone() };
                p.spawn((
                    TermScreen(i),
                    Mesh3d(b.screen.clone()),
                    MeshMaterial3d(mat),
                    Transform::from_translation(sc.center + sc.rot * Vec3::Z * 0.004).with_rotation(sc.rot).with_scale(sc.half.extend(1.0)),
                    bevy::light::NotShadowCaster,
                ));
                p.spawn((
                    NewLamp(i),
                    Mesh3d(b.lamp_mesh.clone()),
                    MeshMaterial3d(b.lamp_mat.clone()),
                    Transform::from_translation(sc.center + sc.rot * Vec3::new(sc.half.x - 0.03, sc.half.y + 0.08, 0.03)),
                    if st.read[i] { Visibility::Hidden } else { Visibility::Inherited },
                    bevy::light::NotShadowCaster,
                ));
            }
            p.spawn((LiftPanel, Transform::from_translation(layout::LIFT_PANEL)));
        })
        .id();
    cache.root = Some(root);
    cache.at = Some(a);
}

/// Прочитан — экран тускнеет, огонёк гаснет; не прочитан — огонёк мигает.
fn screens(
    time: Res<Time>,
    st: Res<SectorState>,
    cache: Res<SceneCache>,
    mut q: Query<(&TermScreen, &mut MeshMaterial3d<StandardMaterial>)>,
    mut lamps: Query<(&NewLamp, &mut Visibility)>,
) {
    let Some(b) = cache.built.as_ref() else { return };
    if st.is_changed() || cache.is_changed() {
        for (s, mut m) in &mut q {
            let want = if st.read[s.0] { &b.screen_mats[s.0].1 } else { &b.screen_mats[s.0].0 };
            if m.0 != *want {
                m.0 = want.clone();
            }
        }
    }
    let on = (time.elapsed_secs() * 1.6).fract() < 0.55;
    for (l, mut v) in &mut lamps {
        let want = if !st.read[l.0] && on { Visibility::Inherited } else { Visibility::Hidden };
        v.set_if_neq(want);
    }
}

/// Старые лампы иногда моргают.
fn flicker(time: Res<Time>, mut q: Query<(&Flicker, &mut PointLight)>) {
    let t = time.elapsed_secs();
    for (f, mut l) in &mut q {
        let x = t * 1.3 + f.phase;
        let off = (x * 7.1).sin() * (x * 2.3).sin() > 0.82;
        let want = if off { f.base * 0.08 } else { f.base * (0.9 + 0.1 * (x * 13.0).sin()) };
        if (l.intensity - want).abs() > 1.0 {
            l.intensity = want;
        }
    }
}

// ---------- E: люк, терминалы, лифт ----------

/// Насколько луч взгляда проходит мимо точки (None — точка сзади или далеко).
fn ray_hit(cam: &GlobalTransform, p: Vec3, radius: f32) -> Option<f32> {
    let eye = cam.translation();
    let f = cam.forward().as_vec3();
    let d = p - eye;
    let t = d.dot(f);
    if t <= 0.0 || t > REACH + radius {
        return None;
    }
    ((eye + f * t).distance(p) < radius).then_some(t)
}

fn open(st: &SectorState, t: &Larbador) -> bool {
    t.complete() || st.unlocked
}

#[allow(clippy::too_many_arguments)]
fn aim(
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    hatch: Query<Entity, With<HatchTarget>>,
    hq_term: Query<Entity, With<HqTermTarget>>,
    noob_crate: Query<Entity, With<NoobCrateTarget>>,
    terms: Query<(Entity, &TermScreen, &GlobalTransform)>,
    lift: Query<(Entity, &GlobalTransform), With<LiftPanel>>,
    st: Res<SectorState>,
    table: Res<Larbador>,
    mut interact: ResMut<Interact>,
) {
    let Ok(cam) = camera.single() else { return };
    let eye = cam.translation();
    if inside(eye) {
        for (e, s, gt) in &terms {
            if let Some(t) = ray_hit(cam, gt.translation(), 0.5) {
                let info = &terminal::INFO[s.0];
                let mark = if st.read[s.0] { " (прочитан)" } else { " · новый" };
                interact.offer(e, t, format!("[E] Терминал {}{mark}", info.code));
            }
        }
        if let Ok((e, gt)) = lift.single()
            && let Some(t) = ray_hit(cam, gt.translation(), 0.4)
        {
            interact.offer(e, t, "[E] Лифт наверх".into());
        }
        return;
    }
    // Наверху: терминал склада главного корпуса.
    if let Ok(e) = hq_term.single() {
        for at in hq_terminals() {
            if at.distance(eye) < 4.0
                && let Some(t) = ray_hit(cam, at, 0.45)
            {
                let mark = if st.read[HQ_TERM] { " (прочитан)" } else { " · новый" };
                interact.offer(e, t, format!("[E] Терминал {}{mark}", terminal::INFO[HQ_TERM].code));
            }
        }
    }
    // Наверху: ящик с нубами на крыше.
    if let Ok(e) = noob_crate.single() {
        for at in noob_crates() {
            if at.distance(eye) < 4.5
                && let Some(t) = ray_hit(cam, at, 1.2)
            {
                interact.offer(e, t, "[E] Достать нуба".into());
            }
        }
    }
    // Наверху: люк ближайшего Velora Center.
    let Ok(e) = hatch.single() else { return };
    if eye.y < crate::camp::mine::MINE_TOP {
        return;
    }
    for (at, _, _) in hatches() {
        if at.distance(eye) > 5.0 {
            continue;
        }
        if let Some(t) = ray_hit(cam, at, 1.0) {
            let prompt = if open(&st, &table) { "[E] Спуститься в технический сектор" } else { "Люк заперт. Красная лампа горит" };
            interact.offer(e, t, prompt.into());
        }
    }
}

/// Перенести игрока: ноги в `at`, взгляд по `yaw`, экран сначала чёрный.
fn teleport(p: &mut Player, tf: &mut Transform, at: Vec3, yaw: f32, fade: &mut crate::structures::props::SleepFade) {
    tf.translation = at;
    p.reset_motion();
    p.yaw = yaw;
    p.pitch = 0.0;
    tf.rotation = Quat::from_rotation_y(yaw);
    fade.0 = FADE;
}

/// Где появиться внизу.
fn arrival() -> (Vec3, f32) {
    (anchor() + layout::ARRIVE + Vec3::Y * 0.05, layout::ARRIVE_YAW)
}

/// Куда выйти наверх: к люку, через который спускались, иначе к люку над сектором.
fn exit_point(st: &SectorState) -> (Vec3, f32) {
    if let Some(b) = st.back {
        return b;
    }
    let a = anchor();
    hatches()
        .into_iter()
        .min_by(|x, y| x.0.xz().distance(a.xz()).total_cmp(&y.0.xz().distance(a.xz())))
        .map(|(_, front, yaw)| (front + Vec3::Y * 0.05, yaw))
        .unwrap_or_else(|| {
            let g = crate::world::terrain::surface_y(a.x, a.z);
            (Vec3::new(a.x, g + 0.1, a.z), 0.0)
        })
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn use_key(
    keys: Res<ButtonInput<KeyCode>>,
    interact: Res<Interact>,
    hatch: Query<(), With<HatchTarget>>,
    hq_term: Query<(), With<HqTermTarget>>,
    noob_crate: Query<(), With<NoobCrateTarget>>,
    terms: Query<&TermScreen>,
    lift: Query<(), With<LiftPanel>>,
    table: Res<Larbador>,
    mut st: ResMut<SectorState>,
    mut player: Query<(&mut Player, &mut Transform)>,
    mut fade: ResMut<crate::structures::props::SleepFade>,
    mut notice: ResMut<Notice>,
    mut books: ResMut<Books>,
    mut ui: ResMut<InventoryUi>,
    mut inv: ResMut<Inventory>,
    mut descent: ResMut<ride::Descent>,
) {
    if !keys.just_pressed(KeyCode::KeyE) || ui.open || descent.t.is_some() {
        return;
    }
    let Some(e) = interact.target else { return };
    if hatch.contains(e) {
        if !open(&st, &table) {
            notice.0 = Some("Люк заперт. Красная лампа горит".into());
            return;
        }
        let Ok((mut p, tf)) = player.single_mut() else { return };
        // Выйти — к этому же люку.
        let here = tf.translation;
        if let Some((at, front, yaw)) = hatches().into_iter().min_by(|a, b| a.0.distance(here).total_cmp(&b.0.distance(here))) {
            st.back = Some((front + Vec3::Y * 0.05, yaw));
            // Катсцена: штурвал, пар, затемнение; вниз переносит `ride::descend`.
            p.reset_motion();
            descent.start(here, at);
        }
    } else if let Some(i) = terms.get(e).map(|t| t.0).ok().or(hq_term.contains(e).then_some(HQ_TERM)) {
        st.read[i] = true;
        books.page = None;
        books.close_overlay();
        books.terminal = Some(i as u8);
        crate::inventory::set_open(&mut ui, &mut inv, true);
    } else if noob_crate.contains(e) {
        notice.0 = Some(if inv.add(crate::inventory::Item::Noob, 1) == 0 { "Ты достал нуба из ящика" } else { "Инвентарь полон" }.into());
    } else if lift.contains(e) {
        let Ok((mut p, mut tf)) = player.single_mut() else { return };
        let (at, yaw) = exit_point(&st);
        teleport(&mut p, &mut tf, at, yaw, &mut fade);
    }
}

/// Таблица заполнена — один раз стрелка `/locate` к ближайшему люку и подсказка.
fn guide(
    table: Res<Larbador>,
    mut st: ResMut<SectorState>,
    player: Query<&Transform, With<Player>>,
    mut target: ResMut<crate::locate::LocateTarget>,
    mut points: ResMut<crate::map::waypoints::Waypoints>,
    mut notice: ResMut<Notice>,
) {
    if st.guided || st.visited || !table.complete() {
        return;
    }
    let Ok(ptf) = player.single() else { return };
    let me = ptf.translation;
    let Some((at, _, _)) = hatches().into_iter().min_by(|a, b| a.0.distance(me).total_cmp(&b.0.distance(me))) else {
        return;
    };
    target.guide(&mut points, "velora_hq", at);
    st.guided = true;
    notice.0 = Some("Люк в главном корпусе Velora открыт".into());
}

/// Лампа у люка: красная — заперт, зелёная — открыт. Стоит, пока корпус рядом.
#[derive(Component)]
struct HatchLamp(Vec3);

/// Шар лампы и два материала: красный, зелёный.
type LampAssets = (Handle<Mesh>, Handle<StandardMaterial>, Handle<StandardMaterial>);

#[allow(clippy::too_many_arguments)]
fn hatch_lamp(
    mut commands: Commands,
    st: Res<SectorState>,
    table: Res<Larbador>,
    player: Query<&Transform, With<Player>>,
    mut lamps: Query<(Entity, &HatchLamp, &mut MeshMaterial3d<StandardMaterial>, &Children)>,
    mut lights: Query<&mut PointLight>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut cache: Local<Option<LampAssets>>,
) {
    let Ok(ptf) = player.single() else { return };
    let me = ptf.translation;
    let (mesh, red, green) = cache
        .get_or_insert_with(|| {
            (
                meshes.add(Sphere::new(0.12).mesh().uv(12, 8)),
                mats.add(StandardMaterial { base_color: (Color::srgb(1.0, 0.12, 0.08).to_linear() * G).into(), unlit: true, ..default() }),
                mats.add(StandardMaterial { base_color: (Color::srgb(0.2, 1.0, 0.35).to_linear() * G).into(), unlit: true, ..default() }),
            )
        })
        .clone();
    let is_open = open(&st, &table);
    let wanted: Vec<Vec3> = sites::all()
        .into_iter()
        .filter(|s| s.kind == Kind::Hq)
        .map(|s| s.origin() + s.rot() * crate::structures::hq::HATCH_LAMP)
        .filter(|p| p.distance(me) < 200.0)
        .collect();
    for (e, l, mut m, kids) in &mut lamps {
        if !wanted.iter().any(|p| p.distance(l.0) < 0.01) {
            commands.entity(e).despawn();
            continue;
        }
        let want = if is_open { &green } else { &red };
        if m.0 != *want {
            m.0 = want.clone();
            for k in kids.iter() {
                if let Ok(mut pl) = lights.get_mut(k) {
                    pl.color = if is_open { Color::srgb(0.2, 1.0, 0.35) } else { Color::srgb(1.0, 0.15, 0.1) };
                }
            }
        }
    }
    for p in wanted {
        if lamps.iter().any(|(_, l, _, _)| l.0.distance(p) < 0.01) {
            continue;
        }
        let c = if is_open { Color::srgb(0.2, 1.0, 0.35) } else { Color::srgb(1.0, 0.15, 0.1) };
        commands
            .spawn((HatchLamp(p), Mesh3d(mesh.clone()), MeshMaterial3d(if is_open { green.clone() } else { red.clone() }), Transform::from_translation(p), bevy::light::NotShadowCaster))
            .with_child((PointLight { color: c, intensity: 6_000.0, range: 7.0, shadow_maps_enabled: false, ..default() }, Transform::default()));
    }
}

/// `DREAMORE_SECTOR=1`: после загрузки мира сразу в сектор, `DREAMORE_SECTOR=hq` — ко входу
/// главного корпуса; люк открыт (проверка пользователем, `scripts/sector.ps1`).
fn auto_enter(
    mut done: Local<u32>,
    mut st: ResMut<SectorState>,
    mut player: Query<(&mut Player, &mut Transform)>,
    mut fade: ResMut<crate::structures::props::SleepFade>,
    mut notice: ResMut<Notice>,
    mut rules: ResMut<crate::rules::Rules>,
    mut slot: ResMut<crate::save::Slot>,
    mut end: ResMut<ending::Ending>,
) {
    let Some(mode) = std::env::var("DREAMORE_SECTOR").ok() else { return };
    if *done > 90 {
        return;
    }
    *done += 1;
    // Чуть подождать: мир ставит игрока на точку появления в первые кадры.
    if *done != 90 {
        return;
    }
    let Ok((mut p, mut tf)) = player.single_mut() else { return };
    st.unlocked = true;
    // Режим наблюдателя (player_0) для осмотра: DREAMORE_SPECTATOR.
    let spectator = std::env::var_os("DREAMORE_SPECTATOR").is_some();
    if spectator {
        rules.mode = crate::rules::Mode::Spectator;
    }
    // Сразу финал с титрами: DREAMORE_ENDING (`scripts\sector.ps1 -Ending`).
    // Значение — с какой секунды финала начать (для ролика: DREAMORE_ENDING=56), иначе с начала.
    if let Ok(v) = std::env::var("DREAMORE_ENDING") {
        end.t = Some(v.parse::<f32>().unwrap_or(0.0).max(0.0));
    }
    // Креатив для проверки: DREAMORE_CREATIVE.
    if std::env::var_os("DREAMORE_CREATIVE").is_some() {
        rules.mode = crate::rules::Mode::Creative;
    }
    // В описание мира тоже: иначе `rules::sync` при следующем изменении слота вернёт выживание.
    if let Some(m) = slot.0.as_mut()
        && m.rules.mode != rules.mode
    {
        m.rules.mode = rules.mode;
    }
    if mode == "hq"
        && let Some(s) = sites::all().into_iter().find(|s| s.kind == Kind::Hq)
    {
        // Перед входом, лицом к дверям.
        // Наблюдатель — подальше и повыше, чтобы видеть здание целиком.
        let off = if spectator { Vec3::new(4.0, 6.0, crate::structures::hq::HZ + 24.0) } else { Vec3::new(0.0, 0.05, crate::structures::hq::HZ + 7.0) };
        let at = s.origin() + s.rot() * off;
        let f = (s.rot() * Vec3::NEG_Z).xz();
        teleport(&mut p, &mut tf, at, (-f.x).atan2(-f.y), &mut fade);
        notice.0 = Some("Главный корпус Velora (проверка)".into());
        return;
    }
    let (at, yaw) = arrival();
    teleport(&mut p, &mut tf, at, yaw, &mut fade);
    st.visited = true;
    notice.0 = Some("Технический сектор Velora (проверка)".into());
}

// ---------- свет и туман ----------

/// В секторе: ни солнца, ни неба; тёмно-зелёный туман подальше, чем в шахте (зал большой).
fn ambience(
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    mut fog: Query<&mut DistanceFog, With<PlayerCamera>>,
    mut clear: ResMut<ClearColor>,
    mut ambient: ResMut<GlobalAmbientLight>,
    mut sun: Query<&mut DirectionalLight>,
) {
    let Ok(cam) = camera.single() else { return };
    if !inside(cam.translation()) {
        return;
    }
    let dark = Color::srgb(0.004, 0.012, 0.009);
    if clear.0 != dark {
        clear.0 = dark;
    }
    for mut f in &mut fog {
        f.color = dark;
        f.falloff = FogFalloff::Linear { start: 12.0, end: 58.0 };
    }
    ambient.brightness = 150.0;
    ambient.color = Color::srgb(0.75, 0.9, 0.85);
    for mut l in &mut sun {
        l.illuminance = 0.0;
    }
}

// ---------- команды ----------

/// /sector — спуститься сразу, /sector up — наверх, /sector open — открыть люк без таблицы,
/// /sector reset — забыть прочитанное, /sector hatch — встать к ближайшему люку.
#[allow(clippy::too_many_arguments)]
fn command(
    mut cmds: MessageReader<crate::chat::ChatCommand>,
    mut st: ResMut<SectorState>,
    mut player: Query<(&mut Player, &mut Transform)>,
    mut fade: ResMut<crate::structures::props::SleepFade>,
    mut notice: ResMut<Notice>,
    mut end: ResMut<ending::Ending>,
) {
    for c in cmds.read() {
        let w: Vec<&str> = c.0.split_whitespace().collect();
        if w.first() != Some(&"sector") {
            continue;
        }
        let Ok((mut p, mut tf)) = player.single_mut() else { continue };
        match w.get(1).copied() {
            None | Some("go") => {
                let (at, yaw) = arrival();
                teleport(&mut p, &mut tf, at, yaw, &mut fade);
                st.visited = true;
                notice.0 = Some("Технический сектор Velora".into());
            }
            Some("up") => {
                let (at, yaw) = exit_point(&st);
                teleport(&mut p, &mut tf, at, yaw, &mut fade);
            }
            Some("open") => {
                st.unlocked = true;
                notice.0 = Some("Люк в главном корпусе Velora открыт (проверка)".into());
            }
            Some("reset") => {
                *st = SectorState::default();
                notice.0 = Some("Сектор: всё сброшено".into());
            }
            Some("ending") => end.t = Some(0.0),
            Some("hatch") => {
                let here = tf.translation;
                if let Some((_, front, yaw)) = hatches().into_iter().min_by(|a, b| a.0.distance(here).total_cmp(&b.0.distance(here))) {
                    teleport(&mut p, &mut tf, front + Vec3::Y * 0.05, yaw + std::f32::consts::PI, &mut fade);
                }
            }
            _ => notice.0 = Some("/sector [up|open|reset|hatch|ending]".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_roundtrip() {
        let mut st = SectorState { visited: true, guided: true, back: Some((Vec3::new(1.5, 2.0, -3.25), 0.5)), ..default() };
        st.read[2] = true;
        st.read[5] = true;
        let world = {
            let mut w = World::new();
            w.insert_resource(st.clone());
            w
        };
        assert_eq!(parse(&save_lines(&world)), st);
    }

    #[test]
    fn sector_is_far_below_everything() {
        // Ниже самого нижнего этажа шахты и выше нет ничего на этой глубине.
        assert!(FLOOR_Y + 20.0 < crate::camp::mine::level_y(crate::camp::mine::FLOORS - 1) - 30.0);
        assert!(!inside(Vec3::new(0.0, 10.0, 0.0)));
    }
}
