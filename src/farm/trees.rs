//! Саженцы и компост (Update 6.1, этап 4).
//!
//! - Саженец своего вида (пальма, клён) падает со срубленного дерева (`mining::strike`). ПКМ по земле — посадить
//!   почти где угодно: трава, песок, тропинки, склоны до 45°. Нельзя в воде, на камне, внутри построек, под
//!   блоками и впритык к стволам и камням (`why_not`); клик туда говорит почему.
//! - Растёт сам, днём и ночью, четыре вида: росток, саженец, молодое дерево, взрослое. Внутри стадии размер
//!   растёт плавно (`size`). Взгляд показывает стадию, процент и сколько осталось (`note`). Взрослое ставит
//!   `nature::plant::spawn_grown` — обычное дерево: рубится, держит игрока, рисуется на карте. Если место занято
//!   (стройка, игрок), последний шаг ждёт.
//! - Молодое выкапывается на E, саженец возвращается. Срубили взрослое — клетка пустая.
//! - Компост (`Item::Compost`) на ПКМ продвигает посев или деревце на часть стадии; взрослым дерево от него
//!   сразу не становится.
//! - Деревья — чистые данные (`Trees`): растут и там, где чанк выгружен. Сеть как у грядок: правду знает хост,
//!   гость просит (`Change::TreeAsk`), хост рассылает клетку (`Change::Tree`).
//! - Сохранение: строки `tree x z вид рост`.
//!
//! Проверка: `/tree row` — все виды и стадии перед игроком, `/tree young` — начало и конец каждой молодой стадии, `/tree grow` — всё выросло, `/tree clear`.

use super::{Act, Farm, Hands, blocked, center, looked_cell, right_click as farm_click, roll};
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
const APART: f32 = 1.5;
/// До стволов и камней мира не меньше, м.
const CLEAR: f32 = 0.6;
/// Круче дерево не держится (подъём на метр).
const STEEP: f32 = 1.0;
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

    /// Насколько пройдена своя стадия, 0..1.
    fn part(self) -> f32 {
        (self.grow * 3.0 - f32::from(self.stage())).clamp(0.0, 1.0)
    }

    /// Размер модели своей стадии: растёт понемногу, к концу стадии почти догоняет следующую.
    fn size(self) -> f32 {
        let (a, b) = match self.stage() {
            0 => (0.75, 1.15),
            1 => (0.80, 1.14),
            _ => (0.36, 0.56),
        };
        a + (b - a) * self.part()
    }

    /// Имя стадии.
    fn name(self) -> &'static str {
        match (self.stage(), self.maple) {
            (0, true) => "Росток клёна",
            (0, false) => "Росток пальмы",
            (1, true) => "Саженец клёна",
            (1, false) => "Саженец пальмы",
            (_, true) => "Молодой клён",
            (_, false) => "Молодая пальма",
        }
    }

    /// Подпись под взглядом: стадия, процент, сколько ещё расти.
    fn note(self) -> String {
        let head = format!("стадия {} из 4, {} %", self.stage() + 1, (self.grow * 100.0) as u32);
        if self.grow >= 0.999 {
            return format!("{head}, ждёт свободного места");
        }
        let left = (1.0 - self.grow) * self.secs();
        if left < 60.0 { format!("{head}, осталось меньше минуты") } else { format!("{head}, осталось {} мин", (left / 60.0).ceil() as u32) }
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
    /// Листва саженца или молодого дерева у точки `feet`: середина, радиус, полувысота (для шороха, `sound`).
    /// Росток мал, взрослое дерево — обычный `nature::Solid`.
    pub fn leaves_at(&self, feet: Vec3) -> Option<(Vec3, f32, f32)> {
        let here = feet.xz().round().as_ivec2();
        (0..49).find_map(|i| {
            let cell = here + IVec2::new(i % 7 - 3, i / 7 - 3);
            let t = self.map.get(&cell)?;
            // Высота середины, радиус и полувысота листвы при размере 1 (`young_geo`; взрослое — около 6 м).
            let (lift, r, half) = match t.stage() {
                1 => (1.15, 0.6, 0.6),
                2 => (5.2, 2.2, 1.6),
                _ => return None,
            };
            let k = t.size();
            let c = cell.as_vec2().extend(0.0).xzy() + Vec3::Y * (t.y? + lift * k);
            (feet.xz().distance(c.xz()) < r * k + 0.3).then_some((c, r * k, half * k))
        })
    }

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

/// Почему тут нельзя посадить (`None` — можно). Запрет только там, где дереву правда не вырасти.
fn why_not(cell: IVec2, trees: &Trees, farm: &Farm, obstacles: Option<&Obstacles>) -> Option<&'static str> {
    let p = cell.as_vec2();
    let c = center(cell);
    if terrain::ground_at(p.x, p.y) == terrain::Ground::Underwater || crate::water::surface_level(p.x, p.y).is_some_and(|w| w > c.y) {
        return Some("В воде дерево не вырастет");
    }
    // Шахтный ствол, пол беседки, внутри домов.
    if crate::camp::mine::open_cell(cell.x, cell.y) || crate::camp::layout::no_dig(p.x, p.y) || crate::structures::sites::no_grass(p.x, p.y) {
        return Some("Здесь дереву не место");
    }
    if crate::critters::slope(p) > STEEP {
        return Some("Слишком круто для дерева");
    }
    if trees.near(cell, APART) || trees.map.len() >= MAX_TREES {
        return Some("Слишком близко к другому дереву");
    }
    if farm.plots.contains_key(&cell) {
        return Some("Здесь грядка");
    }
    if blocked(cell, obstacles) || obstacles.is_some_and(|o| o.push_out_at(c.xz(), CLEAR, c.y + 0.05).distance(c.xz()) > 1e-3) {
        return Some("Здесь что-то мешает");
    }
    (!room(cell)).then_some("Сверху блоки: дереву не хватит места")
}

/// Куда смотрит игрок с саженцем: земля, если её не закрывает блок постройки.
fn planting_cell(cam: &GlobalTransform) -> Option<IVec2> {
    let (o, dir) = (cam.translation(), cam.forward().as_vec3());
    let (cell, q) = looked_cell(o, dir)?;
    let wall = crate::building::grid::ray(o, dir, q.distance(o)).is_some_and(|h| h.t < q.distance(o) - 0.1);
    (!wall).then_some(cell)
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
                fatten,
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
    (mut sparkle, mut notice): (MessageWriter<crate::mining::top_hit::Sparkle>, ResMut<crate::inventory::Notice>),
) {
    if !mouse.just_pressed(MouseButton::Right) || !captured.0 || ui.open || chat.open || dead.input_blocked() || rules.spectator() {
        return;
    }
    let Some(item) = inv.held() else { return };
    let kind = kind_of(item);
    if kind.is_none() && item != Item::Compost {
        return;
    }
    let Ok(cam) = camera.single() else { return };
    let sel = inv.selected;
    if let Some(maple) = kind {
        let Some(cell) = planting_cell(cam) else { return };
        if let Some(why) = why_not(cell, &trees, &hands.farm, Some(&obstacles)) {
            notice.0 = Some(why.into());
        } else if request(&mut trees, &mut hands, cell, Do::Plant(maple)) {
            mouse.clear_just_pressed(MouseButton::Right);
            if !rules.creative() {
                inv.use_one(sel);
            }
            crate::sound::play_at(crate::sound::SfxId::PickDirt, center(cell));
        }
        return;
    }
    let Some((cell, at)) = looked_cell(cam.translation(), cam.forward().as_vec3()) else { return };
    // Компост: деревце под взглядом, иначе посев.
    let (spot, done) = match trees.young_at(at.xz()) {
        Some(c) => (c, request(&mut trees, &mut hands, c, Do::Compost)),
        None => (cell, hands.request(cell, Act::Compost)),
    };
    if done {
        mouse.clear_just_pressed(MouseButton::Right);
        if !rules.creative() {
            inv.use_one(sel);
        }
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
    if time.elapsed_secs() < *next {
        return;
    }
    *next = time.elapsed_secs() + super::STEP;
    let Some(was) = trees.clock.replace(cycle.time) else { return };
    let dt = (cycle.time - was).rem_euclid(crate::sky::CYCLE_SECS);
    // Сутки остановлены правилом мира: деревья растут по обычным часам.
    let dt = if dt == 0.0 { super::STEP } else { dt };
    if net.is_guest() {
        // Хост шлёт только смену стадии; между ними гость считает рост сам (размер и подпись), стадию не меняет.
        for t in trees.map.values_mut().filter(|t| t.grow < 1.0) {
            let top = f32::from(t.stage() + 1) / 3.0 - 0.001;
            t.grow = (t.grow + dt / t.secs()).min(top.max(t.grow));
        }
        return;
    }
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

/// Деревце в мире: клетка, стадия и размер самой модели (на него умножается `Tree::size`).
#[derive(Component)]
struct TreeView(IVec2, u8, f32);

/// Выращенное игроком взрослое дерево: само не падает (`falling_trees`).
#[derive(Component)]
pub struct Grown;

#[derive(Resource)]
struct Kit {
    mat: Handle<StandardMaterial>,
    /// Росток и саженец пальмы и клёна (`[стадия][клён]`), призраки ростков.
    young: [[Handle<Mesh>; 2]; 2],
    ghost: [Handle<Mesh>; 2],
}

#[derive(Component)]
struct TreeGhost;

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>) {
    let mat = mats.add(StandardMaterial { perceptual_roughness: 0.8, reflectance: 0.15, double_sided: true, cull_mode: None, ..default() });
    let young = [[false, true].map(|m| meshes.add(sprout_geo(m).build())), [false, true].map(|m| meshes.add(young_geo(m).build()))];
    let ghost = [false, true].map(|m| {
        let mut g = sprout_geo(m).build();
        let n = g.count_vertices();
        g.insert_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.3f32, 0.3]; n]);
        g.insert_attribute(Mesh::ATTRIBUTE_COLOR, vec![[0.0f32; 4]; n]);
        meshes.add(g)
    });
    commands.insert_resource(Kit { mat, young, ghost });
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

/// Во сколько раз росток крупнее чертежа ниже (с размером 1 был по колено и терялся в траве).
const SPROUT: f32 = 1.75;

/// Росток в метрах, земля на y = 0: пальма — проросший кокос, клён — прутик с рыжими листьями.
pub fn sprout_geo(maple: bool) -> Geo {
    let mut g = Geo::default();
    g.at(Transform::from_scale(Vec3::splat(SPROUT)), |g| g.kind = draw_sprout(g, maple));
    g
}

/// Росток для руки и значка: размер чертежа.
pub fn item_geo(maple: bool) -> Geo {
    let mut g = Geo::default();
    g.kind = draw_sprout(&mut g, maple);
    g
}

/// Саженец: уже маленькое дерево в рост игрока. Пальма — пучок длинных перистых листьев на пеньке,
/// клён — тонкий стволик с ветками и рыжими шапками листвы.
pub fn young_geo(maple: bool) -> Geo {
    let mut g = Geo::default();
    g.kind = Some(0);
    if maple {
        let bark: Rgb = [0.46, 0.33, 0.24];
        let (mid, top) = (Vec3::new(0.05, 0.80, -0.02), Vec3::new(0.01, 1.50, 0.03));
        g.tube(Vec3::Y * -0.06, mid, 0.045, 0.034, 9, bark, None);
        g.tube(mid, top, 0.034, 0.016, 9, shade(bark, 1.06), None);
        let tones: [Rgb; 3] = [[0.97, 0.60, 0.18], [0.89, 0.42, 0.12], [0.78, 0.27, 0.10]];
        // Ветки и крона: на каждой ветке крупный комок и два поменьше, соседние перекрываются.
        for k in 0..7u32 {
            let a = k as f32 * 2.4 + 0.4;
            let h = 0.78 + 0.11 * k as f32;
            let from = if h < mid.y { mid * (h / mid.y) } else { mid.lerp(top, (h - mid.y) / (top.y - mid.y)) };
            let out = Vec3::new(a.cos(), 0.0, a.sin());
            let end = from + (out + Vec3::Y * 0.85) * (0.31 - 0.026 * k as f32);
            g.tube(from, end, 0.015, 0.008, 6, bark, None);
            let r = 0.19 - 0.008 * k as f32;
            let c = tones[k as usize % 3];
            g.blob(end, Vec3::new(r, r * 0.74, r), c, 0.20, k + 3);
            for s in [-1.0f32, 1.0] {
                let side = out.cross(Vec3::Y) * s;
                let at = end + side * r * 0.85 + Vec3::Y * r * (0.25 * s - 0.12) - out * r * 0.2;
                g.blob(at, Vec3::new(r * 0.68, r * 0.52, r * 0.68), shade(c, 0.93 + 0.08 * s), 0.22, k * 5 + 17);
            }
        }
        g.blob(top + Vec3::Y * 0.03, Vec3::new(0.20, 0.18, 0.20), tones[0], 0.20, 11);
        g.blob(top + Vec3::new(0.10, 0.14, -0.05), Vec3::new(0.12, 0.10, 0.12), shade(tones[0], 1.05), 0.2, 23);
        return g;
    }
    let husk: Rgb = [0.62, 0.46, 0.28];
    // Пенёк из колец: будущий ствол.
    for k in 0..5 {
        let y = k as f32 * 0.11;
        g.lathe(Vec3::Y * (y - 0.05), &[(0.0, 0.0), (0.125 - 0.012 * k as f32, 0.0), (0.140 - 0.014 * k as f32, 0.07), (0.105 - 0.010 * k as f32, 0.12), (0.0, 0.12)], 14, |i| shade(husk, if i == 2 { 1.08 } else { 0.82 }));
    }
    for k in 0..9u32 {
        let a = k as f32 * 2.4;
        // Внутренние листья стоят, наружные клонятся к земле.
        let lift = 1.12 - 0.11 * k as f32;
        let out = Vec3::new(a.cos(), 0.0, a.sin()) * (0.45 + 0.06 * k as f32);
        frond(&mut g, Vec3::Y * 0.48, out + Vec3::Y * lift, 0.20, mix([0.24, 0.54, 0.17], [0.47, 0.72, 0.25], (k % 4) as f32 / 3.0));
    }
    g
}

/// Перистый лист пальмы: дуга-стебель и пары узких листочков, к концу короче.
fn frond(g: &mut Geo, from: Vec3, to: Vec3, sag: f32, c: Rgb) {
    let at = |u: f32| from + to * u + Vec3::Y * (sag * 4.0 * u * (1.0 - u) - sag * 1.6 * u * u);
    let pts: Vec<Vec3> = (0..=8).map(|k| at(k as f32 / 8.0)).collect();
    g.rope(&pts, 0.011, shade(c, 0.78));
    let side = to.cross(Vec3::Y).normalize_or(Vec3::X);
    for k in 1..=9 {
        let u = 0.12 + 0.088 * k as f32;
        let len = 0.36 * (1.0 - (u - 0.35).abs() * 1.05).max(0.22);
        let ahead = (at(u + 0.05) - at(u - 0.05)).normalize_or(Vec3::Y);
        for s in [-1.0f32, 1.0] {
            blade(g, at(u), (side * s * 0.82 + ahead * 0.62 - Vec3::Y * 0.28) * len, 0.02, 0.07, shade(c, 0.94 + 0.06 * s));
        }
    }
    blade(g, at(0.95), (at(1.0) - at(0.85)).normalize_or(Vec3::Y) * 0.16, 0.01, 0.05, c);
}

/// Чертёж ростка; возвращает вид материала.
fn draw_sprout(g: &mut Geo, maple: bool) -> Option<u8> {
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
                blade(g, from + out * 0.9, d * if s == 0.0 { 0.15 } else { 0.115 }, 0.014, 0.075, c);
            }
        }
        return g.kind;
    }
    let husk: Rgb = [0.46, 0.31, 0.18];
    ball(g, Vec3::new(0.0, 0.045, 0.0), Vec3::new(0.12, 0.10, 0.10), |d| if (d.z * 9.0).sin() > 0.5 { [0.36, 0.24, 0.14] } else { husk });
    g.tube(Vec3::new(0.0, 0.10, 0.0), Vec3::new(0.0, 0.22, 0.0), 0.022, 0.014, 6, [0.56, 0.66, 0.30], None);
    for k in 0..5 {
        let a = k as f32 * TAU / 5.0 + 0.3;
        let up = if k % 2 == 0 { 0.26 } else { 0.18 };
        blade(g, Vec3::Y * 0.19, Vec3::new(a.cos() * 0.24, up, a.sin() * 0.24), 0.05, 0.075, mix([0.26, 0.56, 0.18], [0.46, 0.72, 0.26], k as f32 / 4.0));
    }
    g.kind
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
                commands.entity(e).insert((TreeView(c, 3, 1.0), Grown));
                new.push((c, e));
            }
            continue;
        }
        if c.as_vec2().distance(at) > SHOW {
            continue;
        }
        if stage < 2 {
            let tf = Transform::from_translation(center(c)).with_rotation(turn_of(c)).with_scale(Vec3::splat(t.size()));
            commands.spawn((TreeView(c, stage, 1.0), Mesh3d(kit.young[usize::from(stage)][usize::from(t.maple)].clone()), MeshMaterial3d(kit.mat.clone()), tf));
        } else {
            // Молодое дерево — то же, что вырастет, но меньше.
            let p = plant::placed(c, t.maple);
            let e = plant::spawn_young(&mut commands, &nature, &p, t.size());
            commands.entity(e).insert(TreeView(c, stage, p.scale));
        }
    }
    trees.live.extend(new);
}

/// Поворот деревца в клетке: у призрака, ростка и саженца один и тот же.
fn turn_of(c: IVec2) -> Quat {
    Quat::from_rotation_y((roll(c, 1.0) % 628) as f32 / 100.0)
}

/// Деревца растут на глазах: размер модели догоняет `Tree::size` (раз в полсекунды, только видимые).
fn fatten(time: Res<Time>, trees: Res<Trees>, mut q: Query<(&TreeView, &mut Transform)>, mut next: Local<f32>) {
    if time.elapsed_secs() < *next {
        return;
    }
    *next = time.elapsed_secs() + 0.5;
    for (v, mut tf) in q.iter_mut().filter(|(v, _)| v.1 < 3) {
        let Some(t) = trees.map.get(&v.0).filter(|t| t.stage() == v.1) else { continue };
        let want = t.size() * v.2;
        if (tf.scale.x - want).abs() > 0.002 {
            tf.scale = Vec3::splat(want);
        }
    }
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
        Some((maple, planting_cell(cam)?))
    });
    let Some((maple, cell)) = spot.flatten() else {
        vis.set_if_neq(Visibility::Hidden);
        return;
    };
    let want = &kit.ghost[usize::from(maple)];
    if mesh.0 != *want {
        mesh.0 = want.clone();
    }
    let look = if why_not(cell, &trees, &farm, Some(&obstacles)).is_none() { &ghosts.good } else { &ghosts.bad };
    if mat.0 != *look {
        mat.0 = look.clone();
    }
    // Ровно тот росток, который появится: место, поворот, размер.
    let first = Tree { maple, grow: 0.0, y: None }.size();
    tf.set_if_neq(Transform::from_translation(center(cell)).with_rotation(turn_of(cell)).with_scale(Vec3::splat(first * 1.03)));
    vis.set_if_neq(Visibility::Visible);
}

/// Куда целиться: точки по высоте деревца (м над землёй) и радиус вокруг них.
fn aim_points(t: Tree) -> (&'static [f32], f32) {
    match t.stage() {
        0 => (&[0.3, 0.6], 0.4),
        1 => (&[0.3, 0.8, 1.3], 0.45),
        _ => (&[0.4, 1.1, 1.8, 2.5], 0.45),
    }
}

/// Взгляд на молодое деревце: стадия, процент, остаток. Предмет в руке не важен.
fn aim(camera: Query<&GlobalTransform, With<PlayerCamera>>, trees: Res<Trees>, q: Query<(Entity, &TreeView)>, mut interact: ResMut<Interact>) {
    let Ok(cam) = camera.single() else { return };
    let eye = cam.translation().xz();
    for (e, v) in q.iter().filter(|(_, v)| v.1 < 3 && v.0.as_vec2().distance_squared(eye) < 64.0) {
        let Some(t) = trees.map.get(&v.0) else { continue };
        let (heights, r) = aim_points(*t);
        let base = center(v.0);
        let hit = heights.iter().filter_map(|h| Some((ray_hit(cam, base + Vec3::Y * *h, r)?, *h))).min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((d, h)) = hit {
            interact.offer_item(e, d, t.item(), 1, base + Vec3::Y * h);
            if interact.target == Some(e) {
                interact.name = Some(t.name().into());
                interact.note = Some(format!("{} · E — выкопать", t.note()));
            }
        }
    }
}

/// E по молодому деревцу: саженец возвращается. В руке может быть что угодно.
#[allow(clippy::too_many_arguments)]
fn dig(
    keys: Res<ButtonInput<KeyCode>>,
    (chat, ui, rules): (Res<crate::chat::ChatState>, Res<InventoryUi>, Res<crate::rules::Rules>),
    interact: Res<Interact>,
    q: Query<&TreeView>,
    mut trees: ResMut<Trees>,
    mut hands: Hands,
    mut was_open: Local<bool>,
) {
    // E, который закрыл окно, деревце не трогает.
    let before = std::mem::replace(&mut *was_open, ui.open);
    if before || ui.open || chat.open || rules.spectator() || !keys.just_pressed(KeyCode::KeyE) {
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
    let why = matches!(act, Do::Plant(_)).then(|| why_not(c, world.resource::<Trees>(), world.resource::<Farm>(), world.get_resource::<Obstacles>())).flatten();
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
            // `/tree one maple 46` — одно деревце в двух метрах, рост в процентах.
            s if s.starts_with("one ") => {
                let Ok(cam) = camera.single() else { continue };
                let w: Vec<&str> = s.split_whitespace().collect();
                let grow = w.get(2).and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0) / 100.0;
                let p = cam.translation() + cam.forward().as_vec3().with_y(0.0).normalize_or(Vec3::NEG_Z) * 2.2;
                trees.map.insert(p.xz().round().as_ivec2(), Tree { maple: w.get(1) == Some(&"maple"), grow: grow.clamp(0.0, 1.0), y: None });
            }
            // Все молодые виды: слева направо начало и конец каждой стадии, ближний ряд — пальма.
            "young" => {
                let Ok(cam) = camera.single() else { continue };
                let f = cam.forward().as_vec3().with_y(0.0).normalize_or(Vec3::NEG_Z);
                let side = f.cross(Vec3::Y);
                trees.map.clear();
                for k in 0..12 {
                    let (col, maple) = (k % 6, k >= 6);
                    let p = cam.translation() + f * if maple { 9.0 } else { 5.5 } + side * (col as f32 - 2.5) * 2.2;
                    let grow = (col / 2) as f32 / 3.0 + if col % 2 == 0 { 0.004 } else { 0.325 };
                    trees.map.insert(p.xz().round().as_ivec2(), Tree { maple, grow, y: None });
                }
            }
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
    [false, true]
        .into_iter()
        .flat_map(|m| {
            let who = if m { "клёна" } else { "пальмы" };
            [(format!("росток {who}"), sprout_geo(m).build()), (format!("саженец {who}"), young_geo(m).build())]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tree_is_planted_dug_and_felled() {
        let mut t = Trees::default();
        let c = IVec2::new(5, 5);
        assert!(t.act(c, Do::Plant(true), 0).is_ok());
        assert!(t.act(c + IVec2::X, Do::Plant(false), 0).is_err(), "вплотную нельзя");
        assert!(t.act(c + IVec2::X * 3, Do::Plant(false), 0).is_ok());
        assert!(t.act(c, Do::Felled, 0).is_err(), "росток не рубят");
        assert_eq!(t.act(c, Do::Dig, 0).unwrap(), vec![(Item::MapleSapling, 1)]);
        assert!(t.act(c, Do::Dig, 0).is_err(), "второй раз саженца нет");
        let c = c + IVec2::X * 3;
        t.map.get_mut(&c).unwrap().grow = 1.0;
        assert!(t.act(c, Do::Dig, 0).is_err() && t.act(c, Do::Compost, 0).is_err());
        assert!(t.act(c, Do::Felled, 0).is_ok() && t.map.is_empty());
    }

    /// Четыре стадии, каждая заметно выше прежней, внутри стадии размер только растёт, обратно не прыгает.
    #[test]
    fn stages_grow_step_by_step() {
        let tall = |g: Geo| {
            let m = g.build();
            let Some(bevy::mesh::VertexAttributeValues::Float32x3(p)) = m.attribute(Mesh::ATTRIBUTE_POSITION) else { panic!() };
            assert!(p.iter().flatten().all(|v| v.is_finite()));
            p.iter().map(|v| v[1]).fold(0.0, f32::max)
        };
        for maple in [false, true] {
            // Взрослые деревья обоих видов — от 5 м.
            let h = [tall(sprout_geo(maple)), tall(young_geo(maple)), 6.0];
            let at = |g: f32| {
                let t = Tree { maple, grow: g, y: None };
                (t.stage(), t.size() * h[usize::from(t.stage()).min(2)])
            };
            let mut last = at(0.0);
            println!("высоты {h:?}");
            assert!(last.1 > 0.5, "росток виден: {}", last.1);
            for k in 1..100 {
                let now = at(k as f32 / 100.0);
                assert!(now.1 >= last.1, "{maple} {k} %: {} после {}", now.1, last.1);
                last = now;
            }
            assert_eq!(last.0, 2);
            assert!(at(0.34).1 > 1.0 && at(0.67).1 > 2.0 && last.1 < 5.0);
        }
    }

    #[test]
    fn note_tells_stage_percent_and_time() {
        let t = |grow| Tree { maple: true, grow, y: None }.note();
        assert_eq!(t(0.0), "стадия 1 из 4, 0 %, осталось 30 мин");
        assert_eq!(t(0.5), "стадия 2 из 4, 50 %, осталось 15 мин");
        assert_eq!(t(0.98), "стадия 3 из 4, 98 %, осталось меньше минуты");
        assert_eq!(t(0.999), "стадия 3 из 4, 99 %, ждёт свободного места");
    }

    /// Сажать можно почти везде: из сухих пологих мест острова отказ — редкость.
    #[test]
    fn most_dry_land_takes_a_sapling() {
        let _s = terrain::lock_seed(0);
        let (trees, farm) = (Trees::default(), Farm::default());
        let (mut dry, mut ok) = (0, 0);
        for z in (-160..160).step_by(4) {
            for x in (-160..160).step_by(4) {
                let c = IVec2::new(x, z);
                let p = c.as_vec2();
                if terrain::ground_at(p.x, p.y) == terrain::Ground::Underwater || crate::critters::slope(p) > 0.8 {
                    assert!(terrain::ground_at(p.x, p.y) != terrain::Ground::Underwater || why_not(c, &trees, &farm, None).is_some(), "в воде нельзя");
                    continue;
                }
                dry += 1;
                ok += u32::from(why_not(c, &trees, &farm, None).is_none());
            }
        }
        assert!(dry > 500 && ok * 100 > dry * 95, "{ok} из {dry}");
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
        app.insert_resource(Kit { mat: default(), young: default(), ghost: default() });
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
