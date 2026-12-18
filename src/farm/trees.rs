//! Саженцы и компост (Update 6.1, этап 4).
//!
//! - Саженец своего вида (пальма, клён) падает со срубленного дерева (`mining::strike`). ПКМ по земле — посадить:
//!   пальму в траву или песок, клён в траву; не у построек, не в воде, не вплотную к деревьям и камням (`why_not`).
//! - Растёт сам, днём и ночью, четыре вида: росток, два молодых деревца, взрослое. Взрослое ставит
//!   `nature::plant::spawn_grown` — обычное дерево: рубится, держит игрока, рисуется на карте. Если место занято
//!   (стройка, игрок), последний шаг ждёт.
//! - Молодое выкапывается на E, саженец возвращается. Срубили взрослое — клетка пустая.
//! - Компост (`Item::Compost`) на ПКМ продвигает посев или деревце на часть стадии; взрослым дерево от него
//!   сразу не становится.
//! - Деревья — чистые данные (`Trees`): растут и там, где чанк выгружен. Сеть как у грядок: правду знает хост,
//!   гость просит (`Change::TreeAsk`), хост рассылает клетку (`Change::Tree`).
//! - Сохранение: строки `tree x z вид рост`.
//!
//! Проверка: `/tree row` — все виды и стадии перед игроком, `/tree grow` — всё выросло, `/tree clear`.

use super::{Act, Farm, Hands, blocked, center, looked_cell, refuse_on, right_click as farm_click, roll};
use crate::building::ghost::{GhostAssets, GhostMaterial};
use crate::drops::{Aiming, Interact, ray_hit};
use crate::inventory::{DropItem, Gain, Inventory, InventoryUi, Item, Stack};
use crate::nature::{NatureKit, Obstacles, Solid, plant};
use crate::net::wire::Change;
use crate::player::{MouseCaptured, Player, PlayerCamera};
use crate::structures::geo::{Geo, Rgb, mix, shade};
use crate::world::stream::Stream;
use crate::world::terrain;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::prelude::*;
use std::collections::{HashMap, HashSet};
use std::f32::consts::{PI, TAU};

const MAX_TREES: usize = 5000;
/// Между посаженными деревьями не меньше, м.
const APART: f32 = 2.5;
/// До стволов и камней мира не меньше, м.
const CLEAR: f32 = 1.3;
/// Ближе — появляется, дальше — пропадает (молодые), м.
const SHOW: f32 = 110.0;
const HIDE: f32 = 130.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Tree {
    maple: bool,
    /// Рост 0..=1; 1 — взрослое.
    grow: f32,
    /// Высота земли, когда деревце увидели впервые.
    y: Option<f32>,
}

impl Tree {
    /// Сколько секунд игры растёт.
    fn secs(self) -> f32 {
        if self.maple { 1800.0 } else { 1200.0 }
    }

    fn stage(self) -> u8 {
        if self.grow >= 1.0 { 3 } else { (self.grow * 3.0) as u8 }
    }

    fn item(self) -> Item {
        sapling(self.maple)
    }
}

pub fn sapling(maple: bool) -> Item {
    if maple { Item::MapleSapling } else { Item::PalmSapling }
}

fn kind_of(item: Item) -> Option<bool> {
    match item {
        Item::PalmSapling => Some(false),
        Item::MapleSapling => Some(true),
        _ => None,
    }
}

/// Сколько саженцев падает со срубленного дерева: обычно один, иногда два или ни одного.
pub fn from_felled(roll: f32) -> u32 {
    if roll < 0.2 { 2 } else { u32::from(roll < 0.85) }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Do {
    Plant(bool),
    Dig,
    Compost,
    /// Взрослое срублено (у гостя это видит он сам).
    Felled,
}

#[derive(Resource, Default)]
pub struct Trees {
    map: HashMap<IVec2, Tree>,
    dirty: HashSet<IVec2>,
    asks: Vec<(IVec2, Do)>,
    /// Взрослые деревья, которые стоят в мире.
    live: HashMap<IVec2, Entity>,
    clock: Option<f32>,
}

impl Trees {
    fn near(&self, cell: IVec2, r: f32) -> bool {
        self.map.keys().any(|c| c.as_vec2().distance(cell.as_vec2()) < r)
    }

    /// Деревце, на которое смотрят: ближайшее к точке взгляда на земле.
    fn young_at(&self, p: Vec2) -> Option<IVec2> {
        self.map
            .iter()
            .filter(|(c, t)| t.grow < 1.0 && c.as_vec2().distance(p) < 0.9)
            .min_by(|a, b| a.0.as_vec2().distance(p).total_cmp(&b.0.as_vec2().distance(p)))
            .map(|(c, _)| *c)
    }

    /// Выполнить (одиночная игра и хост). Место для посадки проверяет `why_not`.
    fn act(&mut self, cell: IVec2, act: Do, roll: u32) -> Result<Vec<(Item, u32)>, &'static str> {
        let out = match act {
            Do::Plant(maple) => {
                if self.map.len() >= MAX_TREES || self.near(cell, APART) {
                    return Err("Слишком близко к другому дереву");
                }
                self.map.insert(cell, Tree { maple, grow: 0.0, y: None });
                Vec::new()
            }
            Do::Dig => {
                let t = self.map.get(&cell).copied().filter(|t| t.grow < 1.0).ok_or("Тут нет саженца")?;
                self.map.remove(&cell);
                vec![(t.item(), 1)]
            }
            Do::Compost => {
                let t = self.map.get_mut(&cell).filter(|t| t.grow < 0.999).ok_or("Тут нечему расти")?;
                // Последний шаг — за обычным ростом: он проверит, свободно ли место.
                t.grow = (t.grow + 0.08 + 0.07 * (roll % 101) as f32 / 100.0).min(0.999);
                Vec::new()
            }
            Do::Felled => {
                self.map.get(&cell).filter(|t| t.grow >= 1.0).ok_or("Тут нет дерева")?;
                self.map.remove(&cell);
                Vec::new()
            }
        };
        self.dirty.insert(cell);
        Ok(out)
    }

    fn refund(act: Do) -> Vec<(Item, u32)> {
        match act {
            Do::Plant(m) => vec![(sapling(m), 1)],
            Do::Compost => vec![(Item::Compost, 1)],
            _ => Vec::new(),
        }
    }
}

/// Почему тут нельзя посадить (`None` — можно).
fn why_not(cell: IVec2, maple: bool, trees: &Trees, farm: &Farm, obstacles: Option<&Obstacles>) -> Option<&'static str> {
    let p = cell.as_vec2();
    if let Some(why) = refuse_on(cell, !maple) {
        return Some(why);
    }
    if crate::camp::layout::keep_clear(p.x, p.y) || crate::structures::sites::keep_clear(p.x, p.y) || crate::water::surface_level(p.x, p.y).is_some() {
        return Some("Здесь дереву не место");
    }
    if trees.near(cell, APART) || trees.map.len() >= MAX_TREES {
        return Some("Слишком близко к другому дереву");
    }
    if farm.plots.contains_key(&cell) || blocked(cell, obstacles) {
        return Some("Здесь что-то мешает");
    }
    let c = center(cell);
    obstacles.is_some_and(|o| o.push_out_at(c.xz(), CLEAR, c.y + 0.05).distance(c.xz()) > 1e-3).then_some("Слишком близко к другому дереву")
}

/// Хватает ли места взрослому дереву: над ростком нет блоков.
fn room(cell: IVec2) -> bool {
    let c = center(cell);
    let free = |q: Vec3| !crate::building::grid::solid(q) && !crate::building::grid::door_at(q);
    (0..6).all(|k| {
        let up = c + Vec3::Y * (0.3 + 0.9 * k as f32);
        [Vec3::ZERO, Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z].iter().all(|d| free(up + *d * 0.6))
    })
}

pub fn plugin(app: &mut App) {
    app.init_resource::<Trees>()
        .add_systems(Startup, setup)
        .add_systems(PreUpdate, right_click.after(bevy::input::InputSystems).before(farm_click).run_if(crate::menu::playing))
        .add_systems(
            Update,
            (
                grow.run_if(crate::menu::playing),
                sync.run_if(crate::menu::in_world).after(crate::world::stream::unload_chunks),
                ghost,
                aim.in_set(Aiming),
                dig.after(Aiming).run_if(crate::menu::playing),
                command,
            ),
        );
}

/// Своё действие: сразу или просьба хосту. `true` — принято.
fn request(trees: &mut Trees, hands: &mut Hands, cell: IVec2, act: Do) -> bool {
    if hands.net.is_guest() {
        trees.asks.push((cell, act));
        return true;
    }
    let Ok(list) = trees.act(cell, act, roll(cell, hands.time.elapsed_secs())) else { return false };
    for (item, count) in list {
        hands.gain.write(Gain { item, count, at: center(cell) + Vec3::Y * 0.3, wear: 0, mods: None });
    }
    true
}

/// ПКМ с саженцем или компостом.
#[allow(clippy::too_many_arguments)]
fn right_click(
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    captured: Res<MouseCaptured>,
    (ui, chat): (Res<InventoryUi>, Res<crate::chat::ChatState>),
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    mut inv: ResMut<Inventory>,
    mut hands: Hands,
    mut trees: ResMut<Trees>,
    obstacles: Res<Obstacles>,
    (dead, rules): (Res<crate::death_system::DeathState>, Res<crate::rules::Rules>),
    mut sparkle: MessageWriter<crate::mining::top_hit::Sparkle>,
) {
    if !mouse.just_pressed(MouseButton::Right) || !captured.0 || ui.open || chat.open || dead.input_blocked() || rules.spectator() {
        return;
    }
    let Some(item) = inv.held() else { return };
    let kind = kind_of(item);
    if kind.is_none() && item != Item::Compost {
        return;
    }
    let Some((cell, at)) = camera.single().ok().and_then(|c| looked_cell(c.translation(), c.forward().as_vec3())) else { return };
    let sel = inv.selected;
    if let Some(maple) = kind {
        if why_not(cell, maple, &trees, &hands.farm, Some(&obstacles)).is_none() && request(&mut trees, &mut hands, cell, Do::Plant(maple)) {
            mouse.clear_just_pressed(MouseButton::Right);
            inv.use_one(sel);
            crate::sound::play_at(crate::sound::SfxId::PickDirt, center(cell));
        }
        return;
    }
    // Компост: деревце под взглядом, иначе посев.
    let (spot, done) = match trees.young_at(at.xz()) {
        Some(c) => (c, request(&mut trees, &mut hands, c, Do::Compost)),
        None => (cell, hands.request(cell, Act::Compost)),
    };
    if done {
        mouse.clear_just_pressed(MouseButton::Right);
        inv.use_one(sel);
        sparkle.write(crate::mining::top_hit::Sparkle(center(spot) + Vec3::Y * 0.15));
        crate::sound::play_at(crate::sound::SfxId::Leaves, center(spot));
    }
}

/// Раз в секунду: рост, испорченная земля под молодыми.
#[allow(clippy::too_many_arguments)]
fn grow(
    time: Res<Time>,
    cycle: Res<crate::sky::DayCycle>,
    net: Res<crate::net::Net>,
    mut trees: ResMut<Trees>,
    mut next: Local<f32>,
    placed: Query<&Transform, With<crate::craft::Placed>>,
    player: Query<&Transform, (With<Player>, Without<crate::craft::Placed>)>,
    mut drop: MessageWriter<DropItem>,
) {
    if trees.map.is_empty() {
        if trees.clock.is_some() {
            trees.clock = None;
        }
        return;
    }
    if net.is_guest() || time.elapsed_secs() < *next {
        return;
    }
    *next = time.elapsed_secs() + super::STEP;
    let Some(was) = trees.clock.replace(cycle.time) else { return };
    let dt = (cycle.time - was).rem_euclid(crate::sky::CYCLE_SECS);
    // Сутки остановлены правилом мира: деревья растут по обычным часам.
    let dt = if dt == 0.0 { super::STEP } else { dt };
    let stations: HashSet<IVec2> = placed.iter().map(|tf| tf.translation.xz().round().as_ivec2()).collect();
    let me = player.single().map(|t| t.translation.xz()).ok();
    let (mut spoiled, mut changed) = (Vec::new(), Vec::new());
    for (c, t) in trees.map.iter_mut().filter(|(_, t)| t.grow < 1.0) {
        let y = terrain::node_height(c.x, c.y);
        if (y - *t.y.get_or_insert(y)).abs() > 0.3 || stations.contains(c) || blocked(*c, None) {
            spoiled.push(*c);
            continue;
        }
        let before = t.stage();
        t.grow += dt / t.secs();
        if t.grow >= 1.0 {
            let busy = me.is_some_and(|m| m.distance(c.as_vec2()) < 1.2) || !room(*c);
            t.grow = if busy { 0.999 } else { 1.0 };
        }
        if t.stage() != before {
            changed.push(*c);
        }
    }
    trees.dirty.extend(changed);
    for c in spoiled {
        if let Some(t) = trees.map.remove(&c) {
            trees.dirty.insert(c);
            drop.write(DropItem { stack: Stack::new(t.item(), 1), at: Some((center(c) + Vec3::Y * 0.4, Vec3::Y)), calm: true });
        }
    }
}

// ---------- Вид ----------

/// Деревце в мире: клетка и стадия.
#[derive(Component)]
struct TreeView(IVec2, u8);

/// Выращенное игроком взрослое дерево: само не падает (`falling_trees`).
#[derive(Component)]
pub struct Grown;

#[derive(Resource)]
struct Kit {
    mat: Handle<StandardMaterial>,
    /// Росток пальмы и клёна и их призраки.
    sprout: [Handle<Mesh>; 2],
    ghost: [Handle<Mesh>; 2],
}

#[derive(Component)]
struct TreeGhost;

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>) {
    let mat = mats.add(StandardMaterial { perceptual_roughness: 0.8, reflectance: 0.15, double_sided: true, cull_mode: None, ..default() });
    let sprout = [false, true].map(|m| meshes.add(sprout_geo(m).build()));
    let ghost = [false, true].map(|m| {
        let mut g = sprout_geo(m).build();
        let n = g.count_vertices();
        g.insert_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.3f32, 0.3]; n]);
        g.insert_attribute(Mesh::ATTRIBUTE_COLOR, vec![[0.0f32; 4]; n]);
        meshes.add(g)
    });
    commands.insert_resource(Kit { mat, sprout, ghost });
    commands.spawn((TreeGhost, Mesh3d::default(), MeshMaterial3d::<GhostMaterial>::default(), Transform::default(), Visibility::Hidden, NotShadowCaster, NotShadowReceiver));
}

/// Лист-лодочка: от `from` к `from + to`, дугой вверх на `arch`, ширина `w`.
fn blade(g: &mut Geo, from: Vec3, to: Vec3, arch: f32, w: f32, c: Rgb) {
    let side = to.cross(Vec3::Y).normalize_or(Vec3::X);
    g.surface(7, 3, true, |u, v| {
        let k = (v - 0.5) * 2.0;
        let half = (u * PI).sin().max(0.06) * w * 0.5;
        let p = from + to * u + Vec3::Y * arch * 4.0 * u * (1.0 - u) + side * half * k + Vec3::Y * k.abs() * half * 0.35;
        (p, shade(c, 0.80 + 0.30 * u - 0.10 * (1.0 - k.abs())))
    });
}

fn ball(g: &mut Geo, c: Vec3, r: Vec3, col: impl Fn(Vec3) -> Rgb) {
    g.surface(12, 9, true, |u, v| {
        let (th, ph) = (u * TAU, (v - 0.5) * PI * 0.97);
        let d = Vec3::new(ph.cos() * th.cos(), ph.sin(), ph.cos() * th.sin());
        (c + d * r, shade(col(d), 0.86 + 0.14 * d.y))
    });
}

/// Росток в метрах, земля на y = 0: пальма — проросший кокос, клён — прутик с рыжими листьями.
pub fn sprout_geo(maple: bool) -> Geo {
    let mut g = Geo::default();
    g.kind = Some(0);
    if maple {
        let bark: Rgb = [0.40, 0.28, 0.20];
        let tip = Vec3::new(0.02, 0.46, 0.01);
        g.tube(Vec3::Y * -0.04, tip, 0.016, 0.008, 6, bark, Some(bark));
        for k in 0..7 {
            let a = k as f32 * 2.4;
            let t = 0.36 + 0.10 * k as f32;
            let from = tip * t.min(0.98);
            let out = Vec3::new(a.cos(), 0.35, a.sin()) * 0.11;
            g.tube(from, from + out, 0.006, 0.004, 4, bark, None);
            let c = mix([0.93, 0.48, 0.14], [0.82, 0.22, 0.12], (k % 3) as f32 * 0.5);
            // Лист из трёх лопастей.
            for s in [-0.75f32, 0.0, 0.75] {
                let d = Quat::from_rotation_y(s) * Vec3::new(a.cos(), -0.1, a.sin());
                blade(&mut g, from + out * 0.9, d * if s == 0.0 { 0.12 } else { 0.09 }, 0.012, 0.05, c);
            }
        }
        return g;
    }
    let husk: Rgb = [0.46, 0.31, 0.18];
    ball(&mut g, Vec3::new(0.0, 0.045, 0.0), Vec3::new(0.12, 0.10, 0.10), |d| if (d.z * 9.0).sin() > 0.5 { [0.36, 0.24, 0.14] } else { husk });
    g.tube(Vec3::new(0.0, 0.10, 0.0), Vec3::new(0.0, 0.22, 0.0), 0.022, 0.014, 6, [0.56, 0.66, 0.30], None);
    for k in 0..5 {
        let a = k as f32 * TAU / 5.0 + 0.3;
        let up = if k % 2 == 0 { 0.26 } else { 0.18 };
        blade(&mut g, Vec3::Y * 0.19, Vec3::new(a.cos() * 0.24, up, a.sin() * 0.24), 0.05, 0.075, mix([0.26, 0.56, 0.18], [0.46, 0.72, 0.26], k as f32 / 4.0));
    }
    g
}

/// Ставит и убирает деревья, замечает срубленные взрослые.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn sync(
    mut commands: Commands,
    mut trees: ResMut<Trees>,
    kit: Res<Kit>,
    nature: Option<Res<NatureKit>>,
    stream: Res<Stream>,
    net: Res<crate::net::Net>,
    mut obstacles: ResMut<Obstacles>,
    player: Query<&Transform, With<Player>>,
    views: Query<(Entity, &TreeView, Option<&Solid>, &Transform)>,
) {
    let (Some(nature), Ok(p)) = (nature, player.single()) else { return };
    if trees.map.is_empty() && trees.live.is_empty() && views.is_empty() {
        return;
    }
    let at = p.translation.xz();
    let chunk = |c: IVec2| c.div_euclid(IVec2::splat(crate::world::CHUNK));
    // Взрослое пропало при загруженном чанке — его срубили.
    let lost: Vec<IVec2> = trees.live.iter().filter(|(_, e)| !views.contains(**e)).map(|(c, _)| *c).collect();
    for c in lost {
        trees.live.remove(&c);
        if stream.loaded(chunk(c)) && trees.act(c, Do::Felled, 0).is_ok() && net.is_guest() {
            trees.dirty.remove(&c);
            trees.asks.push((c, Do::Felled));
        }
    }
    let mut have = HashSet::new();
    for (e, v, solid, tf) in &views {
        let keep = trees.map.get(&v.0).is_some_and(|t| t.stage() == v.1) && (v.1 == 3 || v.0.as_vec2().distance(at) < HIDE);
        if keep && have.insert(v.0) {
            continue;
        }
        if let Some(id) = solid.and_then(|s| s.obstacle) {
            obstacles.remove(id, tf.translation.xz());
        }
        trees.live.remove(&v.0);
        commands.entity(e).despawn();
    }
    let mut new = Vec::new();
    for (&c, t) in trees.map.iter().filter(|(c, _)| !have.contains(*c)) {
        let stage = t.stage();
        if stage == 3 {
            if stream.loaded(chunk(c))
                && let Some(e) = plant::spawn_grown(&mut commands, &nature, &mut obstacles, chunk(c), &plant::placed(c, t.maple))
            {
                commands.entity(e).insert((TreeView(c, 3), Grown));
                new.push((c, e));
            }
            continue;
        }
        if c.as_vec2().distance(at) > SHOW {
            continue;
        }
        if stage == 0 {
            let turn = Quat::from_rotation_y((roll(c, 1.0) % 628) as f32 / 100.0);
            commands.spawn((TreeView(c, 0), Mesh3d(kit.sprout[usize::from(t.maple)].clone()), MeshMaterial3d(kit.mat.clone()), Transform::from_translation(center(c)).with_rotation(turn)));
        } else {
            let e = plant::spawn_young(&mut commands, &nature, &plant::placed(c, t.maple), [0.2, 0.45][stage as usize - 1]);
            commands.entity(e).insert(TreeView(c, stage));
        }
    }
    trees.live.extend(new);
}

/// Саженец в руке: где и каким встанет. Нельзя — красный.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn ghost(
    trees: Res<Trees>,
    farm: Res<Farm>,
    kit: Res<Kit>,
    inv: Res<Inventory>,
    captured: Res<MouseCaptured>,
    (ui, chat, rules): (Res<InventoryUi>, Res<crate::chat::ChatState>, Res<crate::rules::Rules>),
    (ghosts, obstacles): (Option<Res<GhostAssets>>, Res<Obstacles>),
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    mut ghost: Query<(&mut Mesh3d, &mut MeshMaterial3d<GhostMaterial>, &mut Transform, &mut Visibility), With<TreeGhost>>,
) {
    let (Ok((mut mesh, mut mat, mut tf, mut vis)), Some(ghosts)) = (ghost.single_mut(), ghosts) else { return };
    let spot = ((captured.0 && !chat.open || crate::shot::active()) && !ui.open && !rules.spectator()).then(|| {
        let maple = kind_of(inv.held()?)?;
        let cam = camera.single().ok()?;
        Some((maple, looked_cell(cam.translation(), cam.forward().as_vec3())?.0))
    });
    let Some((maple, cell)) = spot.flatten() else {
        vis.set_if_neq(Visibility::Hidden);
        return;
    };
    let want = &kit.ghost[usize::from(maple)];
    if mesh.0 != *want {
        mesh.0 = want.clone();
    }
    let look = if why_not(cell, maple, &trees, &farm, Some(&obstacles)).is_none() { &ghosts.good } else { &ghosts.bad };
    if mat.0 != *look {
        mat.0 = look.clone();
    }
    tf.set_if_neq(Transform::from_translation(center(cell)).with_scale(Vec3::splat(1.04)));
    vis.set_if_neq(Visibility::Visible);
}

fn aim(camera: Query<&GlobalTransform, With<PlayerCamera>>, trees: Res<Trees>, q: Query<(Entity, &TreeView)>, mut interact: ResMut<Interact>) {
    let Ok(cam) = camera.single() else { return };
    for (e, v) in q.iter().filter(|(_, v)| v.1 < 3) {
        let Some(t) = trees.map.get(&v.0) else { continue };
        let at = center(v.0) + Vec3::Y * 0.25;
        if let Some(d) = ray_hit(cam, at, 0.35) {
            interact.offer_item(e, d, t.item(), 1, at);
            if interact.target == Some(e) {
                interact.note = Some("Выкопать".into());
            }
        }
    }
}

/// E по молодому деревцу: саженец возвращается.
fn dig(keys: Res<ButtonInput<KeyCode>>, chat: Res<crate::chat::ChatState>, interact: Res<Interact>, q: Query<&TreeView>, mut trees: ResMut<Trees>, mut hands: Hands) {
    if chat.open || !keys.just_pressed(KeyCode::KeyE) {
        return;
    }
    if let Some(v) = interact.target.and_then(|e| q.get(e).ok())
        && request(&mut trees, &mut hands, v.0, Do::Dig)
    {
        crate::sound::play_at(crate::sound::SfxId::PickDirt, center(v.0));
    }
}

// ---------- Сеть ----------

/// Хост — клетки, гость — просьбы.
pub fn collect(world: &mut World) -> Vec<Change> {
    let guest = world.resource::<crate::net::Net>().is_guest();
    let mut trees = world.resource_mut::<Trees>();
    if trees.dirty.is_empty() && trees.asks.is_empty() {
        return Vec::new();
    }
    let trees = &mut *trees;
    let dirty = std::mem::take(&mut trees.dirty);
    let asks = std::mem::take(&mut trees.asks);
    if guest {
        return asks
            .into_iter()
            .map(|(c, a)| {
                let (act, maple) = match a {
                    Do::Plant(m) => (0, m),
                    Do::Dig => (1, false),
                    Do::Compost => (2, false),
                    Do::Felled => (3, false),
                };
                Change::TreeAsk { cell: c.to_array(), act, maple }
            })
            .collect();
    }
    dirty.into_iter().map(|c| Change::Tree { cell: c.to_array(), state: trees.map.get(&c).map(|t| (t.maple, t.grow)) }).collect()
}

pub fn synced(world: &mut World) {
    let mut trees = world.resource_mut::<Trees>();
    trees.dirty.clear();
    trees.asks.clear();
}

/// Хост: просьба гостя. Ответ — саженец или возврат потраченного.
pub fn host_ask(world: &mut World, cell: [i32; 2], act: u8, maple: bool) -> Option<Change> {
    let act = match act {
        0 => Do::Plant(maple),
        1 => Do::Dig,
        2 => Do::Compost,
        3 => Do::Felled,
        _ => return None,
    };
    let c = IVec2::from(cell);
    let why = matches!(act, Do::Plant(_)).then(|| why_not(c, maple, world.resource::<Trees>(), world.resource::<Farm>(), world.get_resource::<Obstacles>())).flatten();
    let r = roll(c, world.resource::<Time>().elapsed_secs());
    let done = match why {
        Some(w) => Err(w),
        None => world.resource_mut::<Trees>().act(c, act, r),
    };
    // Записка непустая: опыт за такую выдачу не начисляется.
    let (list, note) = match done {
        Ok(list) => (list, "саженец"),
        Err(w) => (Trees::refund(act), w),
    };
    (!list.is_empty()).then(|| super::give(cell, list, note))
}

/// Гость: клетка от хоста.
pub fn remote(world: &mut World, cell: [i32; 2], state: Option<(bool, f32)>) {
    if !world.resource::<crate::net::Net>().is_guest() {
        return;
    }
    let mut trees = world.resource_mut::<Trees>();
    let c = IVec2::from(cell);
    match state {
        Some((maple, grow)) if trees.map.contains_key(&c) || trees.map.len() < MAX_TREES => {
            trees.map.insert(c, Tree { maple, grow: grow.clamp(0.0, 1.0), y: None });
        }
        Some(_) => {}
        None => {
            trees.map.remove(&c);
        }
    }
}

// ---------- Сохранение ----------

pub fn save_lines(world: &World) -> Vec<String> {
    let mut v: Vec<(IVec2, Tree)> = world.resource::<Trees>().map.iter().map(|(c, t)| (*c, *t)).collect();
    v.sort_by_key(|(c, _)| (c.x, c.y));
    v.into_iter().map(|(c, t)| format!("{} {} {} {:.4}", c.x, c.y, if t.maple { "maple" } else { "palm" }, t.grow)).collect()
}

fn parse(line: &str) -> Option<(IVec2, Tree)> {
    let w: Vec<&str> = line.split_whitespace().collect();
    let [x, z, kind, grow] = w[..] else { return None };
    let maple = match kind {
        "maple" => true,
        "palm" => false,
        _ => return None,
    };
    let grow = grow.parse::<f32>().ok().filter(|g| g.is_finite())?.clamp(0.0, 1.0);
    Some((IVec2::new(x.parse().ok()?, z.parse().ok()?), Tree { maple, grow, y: None }))
}

pub fn load(world: &mut World, lines: &[String]) {
    reset(world);
    world.resource_mut::<Trees>().map.extend(lines.iter().filter_map(|l| parse(l)).take(MAX_TREES));
}

pub fn reset(world: &mut World) {
    *world.resource_mut::<Trees>() = Trees::default();
}

// ---------- Проверка ----------

fn command(mut cmds: MessageReader<crate::chat::ChatCommand>, camera: Query<&GlobalTransform, With<PlayerCamera>>, mut trees: ResMut<Trees>) {
    for crate::chat::ChatCommand(c) in cmds.read() {
        let (Some(arg), true) = (c.strip_prefix("tree "), crate::DEV) else { continue };
        let all: Vec<IVec2> = trees.map.keys().copied().collect();
        match arg.trim() {
            "grow" => trees.map.values_mut().for_each(|t| t.grow = 1.0),
            "clear" => trees.map.clear(),
            "row" => {
                let Ok(cam) = camera.single() else { continue };
                let f = cam.forward().as_vec3().with_y(0.0).normalize_or(Vec3::NEG_Z);
                let side = f.cross(Vec3::Y);
                for k in 0..8 {
                    let p = cam.translation() + f * (5.0 + 4.0 * (k / 4) as f32) + side * ((k % 4) as f32 - 1.5) * 3.0;
                    trees.map.insert(p.xz().round().as_ivec2(), Tree { maple: k >= 4, grow: (k % 4) as f32 / 3.0 + 0.001, y: None });
                }
            }
            _ => {}
        }
        let now: Vec<IVec2> = trees.map.keys().copied().collect();
        trees.dirty.extend(all.into_iter().chain(now));
    }
}

/// Модели для просмотра (`model_sheet`).
#[cfg(test)]
pub fn sheet() -> Vec<(String, Mesh)> {
    [false, true].map(|m| (format!("росток {}", if m { "клёна" } else { "пальмы" }), sprout_geo(m).build())).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tree_is_planted_dug_and_felled() {
        let mut t = Trees::default();
        let c = IVec2::new(5, 5);
        assert!(t.act(c, Do::Plant(true), 0).is_ok());
        assert!(t.act(c + IVec2::X * 2, Do::Plant(false), 0).is_err(), "вплотную нельзя");
        assert!(t.act(c + IVec2::X * 3, Do::Plant(false), 0).is_ok());
        assert!(t.act(c, Do::Felled, 0).is_err(), "росток не рубят");
        assert_eq!(t.act(c, Do::Dig, 0).unwrap(), vec![(Item::MapleSapling, 1)]);
        assert!(t.act(c, Do::Dig, 0).is_err(), "второй раз саженца нет");
        let c = c + IVec2::X * 3;
        t.map.get_mut(&c).unwrap().grow = 1.0;
        assert!(t.act(c, Do::Dig, 0).is_err() && t.act(c, Do::Compost, 0).is_err());
        assert!(t.act(c, Do::Felled, 0).is_ok() && t.map.is_empty());
    }

    /// Компост помогает, но взрослым дерево не делает.
    #[test]
    fn compost_never_finishes_a_tree() {
        let mut t = Trees::default();
        let c = IVec2::ZERO;
        t.act(c, Do::Plant(false), 0).unwrap();
        let mut n = 0;
        while t.act(c, Do::Compost, 50).is_ok() {
            n += 1;
            assert!(t.map[&c].grow < 1.0 && n < 20);
        }
        assert!((7..=13).contains(&n), "{n} компоста на дерево");
        assert_eq!(t.map[&c].stage(), 2);
    }

    #[test]
    fn lines_survive_and_garbage_is_skipped() {
        let mut w = World::new();
        w.init_resource::<Trees>();
        let lines: Vec<String> = ["3 -4 maple 0.5000", "9 9 palm 1.0000"].map(String::from).into();
        load(&mut w, &lines);
        assert_eq!(save_lines(&w), lines);
        load(&mut w, &["1 1 oak 0.5".into(), "1 palm 2".into(), "2 2 palm NaN".into()]);
        assert!(save_lines(&w).is_empty());
    }

    #[test]
    fn felled_tree_usually_gives_a_sapling() {
        let n: u32 = (0..100).map(|k| from_felled(k as f32 / 100.0)).sum();
        assert!((90..=120).contains(&n), "{n} на 100 деревьев: лес не кончается и не множится без меры");
    }

    /// Взрослое дерево ставится в мир, срубленное освобождает клетку, а выгруженное с чанком — нет.
    #[test]
    fn felled_is_not_the_same_as_unloaded() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::asset::AssetPlugin::default())).init_asset::<Mesh>();
        app.init_resource::<Trees>().init_resource::<Stream>().init_resource::<Obstacles>().init_resource::<crate::net::Net>();
        app.insert_resource(NatureKit::for_test());
        app.insert_resource(Kit { mat: default(), sprout: default(), ghost: default() });
        app.add_systems(Update, sync);
        app.world_mut().spawn((Player::at_rest(), Transform::from_xyz(-120.0, 25.0, -110.0)));
        let _s = terrain::lock_seed(0);
        let cell = IVec2::new(-120, -110);
        let chunk = cell.div_euclid(IVec2::splat(crate::world::CHUNK));
        app.world_mut().resource_mut::<Stream>().mark(chunk, true);
        load(app.world_mut(), &["-120 -110 palm 1.0".to_string()]);
        app.update();
        app.update();
        let e = app.world().resource::<Trees>().live[&cell];
        // Чанк ушёл вместе с деревом: оно осталось в списке и вернётся.
        app.world_mut().resource_mut::<Stream>().mark(chunk, false);
        app.world_mut().entity_mut(e).despawn();
        app.update();
        assert_eq!(save_lines(app.world()).len(), 1);
        app.world_mut().resource_mut::<Stream>().mark(chunk, true);
        app.update();
        app.update();
        let e = app.world().resource::<Trees>().live[&cell];
        app.world_mut().entity_mut(e).despawn();
        app.update();
        assert!(save_lines(app.world()).is_empty(), "срублено");
        assert!(app.world().resource::<Trees>().dirty.contains(&cell));
    }
}
