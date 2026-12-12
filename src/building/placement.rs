//! Куда встанет блок, можно ли, и сама установка.

use super::blocks::{self, Block, Form};
use super::grid::{self, CELL, Grid, MAX_TERRAIN_FILL, Part};
use super::{BuildSound, curved_glass, glass, shapes};
use crate::inventory::{Inventory, InventoryUi, Item, Notice, OFF, Stack};
use crate::mining::debris::{Burst, DebrisAssets, Rng};
use crate::nature::{Kind, Solid};
use crate::player::{MouseCaptured, Player, PlayerCamera, ViewKick};
use bevy::camera::primitives::Aabb;
use bevy::prelude::*;

/// Как далеко достаёт рука (как у станций), м.
pub const REACH: f32 = 4.5;
/// Зажатая кнопка ставит следующий блок не чаще, с.
const REPEAT: f32 = 0.18;
/// Блок «выскакивает» на месте столько секунд.
/// Появление блока: вырастает из `POP_FROM` и опускается с `POP_DROP` м, с лёгкой пружиной.
const POP: f32 = 0.24;
const POP_FROM: f32 = 0.4;
const POP_DROP: f32 = 0.35;
/// Отступ от земли по нормали до точки, чья клетка и есть цель (клеток).
const TERRAIN_OFFSET: f32 = 0.25;
/// Тело игрока для проверки «не в себя», м.
const BODY: Vec2 = Vec2::new(0.28, 1.75);
/// Земля под прицелом могла поменяться: вердикт живёт столько секунд.
const VERDICT_SECS: f32 = 0.25;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Why {
    Taken,
    Buried,
    Floating,
    NoFloor,
    NoCeiling,
    Player,
    Object,
    Area,
    Leg,
}

impl Why {
    fn text(self) -> &'static str {
        match self {
            Why::Taken => "Место занято",
            Why::Buried => "Здесь почти всё занято землёй",
            Why::Floating => "Не к чему прикрепить",
            Why::NoFloor => "Нужна опора снизу",
            Why::NoCeiling => "Лампу вешают под блок или ставят на пол",
            Why::Player => "Ты стоишь на этом месте",
            Why::Object => "Здесь что-то мешает",
            Why::Leg => "Угол гнутого стекла: от 1 до 4 блоков в каждую сторону",
            Why::Area => "Здесь строить нельзя",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Target {
    pub cell: IVec3,
    pub part: Part,
    pub verdict: Result<(), Why>,
    /// Доля земли (для отладки).
    pub fill: f32,
}

/// Что под прицелом у блока в руке.
#[derive(Resource, Default, PartialEq)]
pub struct Aim {
    pub target: Option<Target>,
    /// Клетка инвентаря, из которой ставим.
    hand: usize,
    /// Вместо части — метка точки гнутого стекла.
    pub mark: bool,
}

/// Гнутое стекло: первая точка поставлена; ЛКМ её отменяет.
#[derive(Resource, Default)]
pub struct CurveTool {
    first: Option<IVec3>,
    mute: bool,
}

impl CurveTool {
    /// ЛКМ занята отменой.
    pub fn busy(&self) -> bool {
        self.first.is_some() || self.mute
    }

    /// Первая точка уже стоит.
    pub fn started(&self) -> bool {
        self.first.is_some()
    }
}

/// Печатать цель и вердикт (/build info, в отладочной сборке ещё Numpad *).
#[derive(Resource, Default)]
pub struct Verbose(bool);

/// Луч во что-то твёрдое (в клетках): точка и нормаль; у блока ещё и его клетка.
#[derive(Clone, Copy, Debug)]
struct Look {
    point: Vec3,
    normal: Vec3,
    block: Option<IVec3>,
}

/// Первая твёрдая точка по лучу (шаг 0,05 клетки, потом деление пополам) и нормаль по соседним точкам.
fn terrain_hit(o: Vec3, dir: Vec3, reach: f32, solid: impl Fn(Vec3) -> bool) -> Option<(f32, Vec3)> {
    let mut t = 0.1;
    while t <= reach {
        if solid(o + dir * t) {
            let (mut a, mut b) = (t - 0.05, t);
            for _ in 0..5 {
                let m = (a + b) * 0.5;
                if solid(o + dir * m) { b = m } else { a = m }
            }
            let p = o + dir * b;
            let mut n = Vec3::ZERO;
            for i in 0..27 {
                let d = Vec3::new((i % 3) as f32 - 1.0, (i / 3 % 3) as f32 - 1.0, (i / 9) as f32 - 1.0);
                let d = d.normalize_or_zero();
                if d != Vec3::ZERO && !solid(p + d * 0.3) {
                    n += d;
                }
            }
            return Some((b, n.normalize_or(-dir)));
        }
        t += 0.05;
    }
    None
}

/// Клетка для части: у блока — сразу за гранью, у земли — с отступом по нормали.
fn target_cell(look: Look) -> IVec3 {
    grid::cell_of(look.point + look.normal * if look.block.is_some() { 0.01 } else { TERRAIN_OFFSET })
}

fn look(g: &Grid, o: Vec3, dir: Vec3, solid: impl Fn(Vec3) -> bool) -> Option<Look> {
    let reach = REACH / CELL;
    let wall = g.ray(o, dir, reach);
    let limit = wall.map_or(reach, |h| h.t);
    if let Some((t, normal)) = terrain_hit(o, dir, limit, solid) {
        return Some(Look { point: o + dir * t, normal, block: None });
    }
    wall.map(|h| Look { point: h.point, normal: h.normal, block: Some(h.cell) })
}

/// Часть в клетке цели: половина, четверть и поворот — по точке прицела.
fn aimed(g: &Grid, look: Look, block: Block, facing: Vec3, turns: u16) -> (IVec3, Part) {
    // У земли половину решает сама точка, а не отступ: плита не повисает над склоном.
    let touch = look.point + look.normal * if look.block.is_some() { 0.01 } else { 0.1 };
    let make = |cell: IVec3| {
        let at = (touch - cell.as_vec3()).clamp(Vec3::ZERO, Vec3::splat(0.999));
        let (mut mask, orient) = block.pose(look.normal, at, facing, turns);
        // Над плитой или под ней столб становится половинкой.
        let free = mask & !g.mask(cell);
        if block.form() == Form::Pillar && free != 0 {
            mask = free;
        }
        g.linked(cell, Part { block, mask, orient })
    };
    let cell = target_cell(look);
    let part = make(cell);
    // В клетке самого блока не поместилось (блок на плиту) — встаёт в следующую по нормали.
    if look.block == Some(cell) && !g.fits(cell, part.mask) {
        let next = cell + look.normal.round().as_ivec3();
        return (next, make(next));
    }
    (cell, part)
}

/// Вердикт без игрока и предметов мира: занятость, земля, опора.
fn check(g: &Grid, cell: IVec3, part: Part, solid: impl Fn(Vec3) -> bool) -> (Result<(), Why>, f32) {
    // У станции правила проверяются в обеих клетках.
    let fill = part.cells(cell).map(|c| grid::fill(c, part.mask, &solid)).fold(0.0, f32::max);
    let held = |c: IVec3| g.mask(c) != 0 || grid::DIRS.iter().any(|d| g.mask(c + *d) != 0) || grid::touches_terrain(c, &solid);
    let verdict = if !g.fits_part(cell, part) {
        Err(Why::Taken)
    } else if fill > MAX_TERRAIN_FILL {
        Err(Why::Buried)
    } else if !part.cells(cell).any(held) {
        Err(Why::Floating)
    } else if matches!(part.block.form(), Form::Door | Form::Furniture) && !door_floor(g, cell, &solid) {
        Err(Why::NoFloor)
    } else if part.block.form() == Form::Lamp && part.orient & super::furniture::LAMP_STAND != 0 && !door_floor(g, cell, &solid) {
        Err(Why::NoFloor)
    } else if part.block.form() == Form::Lamp && part.orient & super::furniture::LAMP_STAND == 0 && !lamp_ceiling(g, cell, &solid) {
        Err(Why::NoCeiling)
    } else {
        Ok(())
    };
    (verdict, fill)
}

/// Опора под дверью: верх блока или земля у самого низа (щель — как у юбки).
fn door_floor(g: &Grid, cell: IVec3, solid: impl Fn(Vec3) -> bool) -> bool {
    let spots = [(0.5, 0.5), (0.1, 0.1), (0.9, 0.1), (0.1, 0.9), (0.9, 0.9)];
    g.cover(cell - IVec3::Y, true) & shapes::SLAB_HIGH != 0 || spots.into_iter().any(|(x, z)| solid(cell.as_vec3() + Vec3::new(x, -0.28, z)))
}

/// Опора над лампой: низ блока или земля (потолок шахты) у самого верха.
fn lamp_ceiling(g: &Grid, cell: IVec3, solid: impl Fn(Vec3) -> bool) -> bool {
    let top = (cell.as_vec3() + Vec3::new(0.5, 1.0, 0.5)) * CELL;
    // Под крышей беседки тоже можно повесить.
    let gazebo = crate::camp::gazebo_ceiling(top).is_some_and(|c| c >= top.y - 0.05 && c - top.y < 0.45);
    g.cover(cell + IVec3::Y, true) & shapes::SLAB_LOW != 0 || solid(cell.as_vec3() + Vec3::new(0.5, 1.2, 0.5)) || gazebo
}

/// Пересекает ли часть коробку.
fn part_hits(cell: IVec3, mask: u8, lo: Vec3, hi: Vec3) -> bool {
    let base = cell.as_vec3();
    shapes::boxes(mask).into_iter().any(|(a, b)| (base + a).cmplt(hi).all() && (base + b).cmpgt(lo).all())
}

fn hits_player(cell: IVec3, mask: u8, feet: Vec3) -> bool {
    shapes::boxes(mask).into_iter().any(|b| box_hits_player(cell, b, feet))
}

/// Задевает ли коробка клетки игрока (`feet` в клетках).
pub fn box_hits_player(cell: IVec3, (lo, hi): (Vec3, Vec3), feet: Vec3) -> bool {
    let body = BODY / CELL;
    let r = Vec3::new(body.x, 0.0, body.x);
    let base = cell.as_vec3();
    (base + lo).cmplt(feet + r + Vec3::Y * body.y).all() && (base + hi).cmpgt(feet - r + Vec3::Y * 0.02).all()
}

/// Где строить нельзя совсем: край мира, пол беседки и место под её крышей, ствол лифта.
/// Вплотную к беседке снаружи — можно: так её расширяют блоками. В беседке можно мебель, лампы
/// и станции, остальные блоки — нет (правки 2026-12-12c).
fn allowed(cell: IVec3, block: Block) -> bool {
    let c = grid::world_center(cell);
    let edge = crate::world::world_half_size() - 1.0;
    // Мебель в беседке — только целиком над полом, не на краю и не в крыше.
    let on_deck = (c.xz() - crate::camp::layout::GAZEBO).abs().max_element() < crate::camp::layout::GAZEBO_HALF - CELL * 0.5;
    let inside = matches!(block.form(), Form::Furniture | Form::Lamp | Form::Station) && on_deck && !in_roof_or_hole(c);
    let camp = c.y > crate::camp::mine::MINE_TOP && in_gazebo_or_hole(c) && !inside;
    let lift = crate::camp::layout::in_shaft(c.x, c.z) || crate::camp::mine::in_cage(c);
    c.x.abs() < edge && c.z.abs() < edge && !camp && !lift
}

/// Клетка с центром `c` задевает пол беседки, упирается в свес её крыши или стоит у ямы шахты.
fn in_gazebo_or_hole(c: Vec3) -> bool {
    use crate::camp::layout::{GAZEBO, GAZEBO_HALF};
    let half = CELL * 0.5 - 0.02;
    let g = (c.xz() - GAZEBO).abs().max_element();
    g < GAZEBO_HALF + half || in_roof_or_hole(c)
}

/// Клетка упирается в крышу беседки (или выходит за край пола под свесом) или стоит у ямы шахты.
fn in_roof_or_hole(c: Vec3) -> bool {
    use crate::camp::layout::{GAZEBO, GAZEBO_HALF, HOLE_HALF, MINE};
    let half = CELL * 0.5 - 0.02;
    let g = (c.xz() - GAZEBO).abs().max_element();
    // Под свесом крыши — только пока верх блока ниже её изнанки.
    let roof = g < GAZEBO_HALF + crate::camp::ROOF_OVERHANG + half && {
        let off = (c.xz() - GAZEBO).clamp(Vec2::splat(-GAZEBO_HALF - crate::camp::ROOF_OVERHANG), Vec2::splat(GAZEBO_HALF + crate::camp::ROOF_OVERHANG));
        c.y + half > crate::camp::layout::get().level + crate::camp::roof_height(off)
    };
    let hole = (c.xz() - MINE).abs().max_element() < HOLE_HALF as f32 + 1.2;
    roof || hole
}

pub fn plugin(app: &mut App) {
    app.init_resource::<Aim>().init_resource::<CurveTool>().init_resource::<Verbose>().add_systems(
        Update,
        (
            find.after(crate::player::PlayerSystems::Camera),
            place.after(find).run_if(crate::menu::playing).run_if(crate::rules::not_spectator),
            pops,
            command,
        ),
    );
}

type Things<'w, 's> = Query<'w, 's, (&'static Transform, &'static Aabb), With<crate::craft::Placed>>;

/// Кэш цели: пока не поменялись клетка, часть и мир, 64 замера не повторяются.
#[derive(Default)]
pub struct Cache {
    key: Option<(IVec3, Part, u32, u32)>,
    age: f32,
    verdict: Option<(Result<(), Why>, f32)>,
    item: Option<Item>,
    turns: u16,
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn find(
    (time, keys, settings): (Res<Time>, Res<ButtonInput<KeyCode>>, Res<crate::save::Settings>),
    (captured, ui, chat, inv): (Res<MouseCaptured>, Res<InventoryUi>, Res<crate::chat::ChatState>, Res<Inventory>),
    (screen, rules, death): (Res<crate::menu::Screen>, Res<crate::rules::Rules>, Res<crate::hud::Vitals>),
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    player: Query<&Transform, (With<Player>, Without<Solid>)>,
    solids: Query<(&Solid, &Transform), Without<Player>>,
    things: Things,
    mut aim: ResMut<Aim>,
    (mut cache, verbose, carry): (Local<Cache>, Res<Verbose>, Res<crate::item_physics::Carry>),
    (mut tool, mouse, obstacles): (ResMut<CurveTool>, Res<ButtonInput<MouseButton>>, Res<crate::nature::Obstacles>),
) {
    let off = keys.pressed(settings.key_offuse) && inv.off_active().is_some_and(|s| blocks::of(s.item).is_some());
    let (hand, held) = if off { (OFF, inv.off_active().map(|s| s.item)) } else { (inv.selected, inv.held()) };
    let open = *screen == crate::menu::Screen::Playing && (captured.0 && !ui.open && !chat.open || crate::shot::active()) && !rules.spectator() && death.health > 0.0 && carry.0.is_none();
    let block = held.and_then(blocks::of).filter(|_| open);
    let curve = |s: Option<Item>| s == Some(Item::Block(Block::Curved));
    tool.mute &= mouse.pressed(MouseButton::Left);
    if tool.first.is_some() {
        if mouse.just_pressed(MouseButton::Left) {
            tool.mute = true;
        }
        if tool.mute || !open || !curve(inv.held()) && !curve(inv.off_active().map(|s| s.item)) {
            tool.first = None;
        }
    }
    if cache.item != held {
        cache.item = held;
        cache.turns = 0;
    }
    if block.is_some() && keys.just_pressed(KeyCode::KeyV) {
        cache.turns = (cache.turns + 1) % 12;
    }
    let (Some(block), Ok(cam), Ok(me)) = (block, camera.single(), player.single()) else {
        aim.set_if_neq(Aim { target: None, hand, mark: false });
        return;
    };
    let (eye, dir) = (cam.translation(), cam.forward().as_vec3());
    // Дальше всё в клетках.
    let o = eye / CELL;
    // Камни считаются землёй, пальмы и кусты мешают.
    let near: Vec<(&Solid, &Transform)> =
        solids.iter().filter(|(s, tf)| tf.translation.distance(eye) < REACH + 1.5 + s.body.reach()).collect();
    let solid = |p: Vec3| {
        let p = p * CELL;
        // Пол беседки, её стол и стул, стога — тоже опора: на них ставят (правки 2026-12-12c).
        grid::terrain_solid(p) || near.iter().any(|(s, tf)| s.kind == Kind::Rock && s.body.contains(tf, p)) || obstacles.furniture_at(p) || crate::camp::in_gazebo_deck(p)
    };
    let empty = Grid::default();
    let seen = grid::with(|g| look(g, o, dir, solid)).unwrap_or_else(|| look(&empty, o, dir, solid));
    let Some(seen) = seen else {
        aim.set_if_neq(Aim { target: None, hand, mark: false });
        return;
    };
    let (cell, mut part) = grid::with(|g| aimed(g, seen, block, dir, cache.turns)).unwrap_or_else(|| aimed(&empty, seen, block, dir, cache.turns));
    // Лампа: прицел на пол или верх блока — стоит, иначе висит.
    if block == Block::Lamp && seen.normal.y > 0.5 {
        part.orient |= super::furniture::LAMP_STAND;
    }
    let (mut cell, mut part, mut mark, mut short) = (cell, part, false, false);
    if block == Block::Curved {
        let made = tool.first.map(|a| curved_glass::from_points(a, cell.with_y(a.y), cache.turns % 2 == 1));
        short = made == Some(None);
        match made.flatten() {
            Some(m) => (cell, part) = m,
            None => {
                (mark, part) = (true, Part { block: Block::Glass, mask: shapes::FULL, orient: 1 });
                if let Some(a) = tool.first {
                    cell.y = a.y;
                }
            }
        }
    }
    let mask = part.mask;
    let key = (cell, part, grid::with(|g| g.revision).unwrap_or(0), crate::camp::mine::revision());
    cache.age += time.delta_secs();
    let fresh = cache.key == Some(key) && cache.age < VERDICT_SECS;
    let (mut verdict, fill) = match cache.verdict {
        Some(v) if fresh => v,
        _ => {
            let (mut verdict, fill) = grid::with(|g| check(g, cell, part, solid)).unwrap_or_else(|| check(&empty, cell, part, solid));
            if verdict.is_ok() {
                if !part.cells(cell).all(|c| allowed(c, block)) {
                    verdict = Err(Why::Area);
                } else if part.cells(cell).any(|cell| grid::fill(cell, mask, |p| near.iter().any(|(s, tf)| s.kind != Kind::Rock && s.body.contains(tf, p * CELL))) > 0.0)
                    || things.iter().any(|(tf, b)| {
                        let half = (tf.rotation * Vec3::from(b.half_extents)).abs().max(Vec3::splat(0.05)) * 0.9;
                        let c = tf.transform_point(b.center.into());
                        part.cells(cell).any(|cell| part_hits(cell, mask, (c - half) / CELL, (c + half) / CELL))
                    })
                {
                    verdict = Err(Why::Object);
                }
            }
            if verbose.0 && cache.key != Some(key) {
                info!("постройка: клетка {cell}, земли {:.0} %, {verdict:?}", fill * 100.0);
            }
            cache.key = Some(key);
            cache.age = 0.0;
            cache.verdict = Some((verdict, fill));
            (verdict, fill)
        }
    };
    if short {
        verdict = Err(Why::Leg);
    }
    let touches = |(c, p): (IVec3, Part)| match p.block.boxed() {
        true => p.boxes().into_iter().any(|b| box_hits_player(c, b, me.translation / CELL)),
        false => hits_player(c, mask, me.translation / CELL),
    };
    if verdict.is_ok() && !mark && part.pieces(cell).into_iter().any(touches) {
        verdict = Err(Why::Player);
    }
    aim.set_if_neq(Aim { target: Some(Target { cell, part, verdict, fill }), hand, mark });
}

/// Выскакивающий блок: показан отдельно, пока не попадёт в общий меш.
#[derive(Component)]
struct Pop {
    t: f32,
    at: Vec3,
    keys: Vec<IVec3>,
    sent: bool,
}

type Held<'a> = Local<'a, (f32, Option<IVec3>)>;

/// ПКМ (или клавиша второй руки) ставит блок; зажатая — следующий, но только в новую клетку.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn place(
    (time, mouse, keys, settings): (Res<Time>, Res<ButtonInput<MouseButton>>, Res<ButtonInput<KeyCode>>, Res<crate::save::Settings>),
    mut aim: ResMut<Aim>,
    mut inv: ResMut<Inventory>,
    mut notice: ResMut<Notice>,
    mut last: Held,
    mut fx: PlaceFx,
    items: Query<&mut Transform, With<crate::item_physics::ItemBody>>,
    mut tool: ResMut<CurveTool>,
    cam: Query<&GlobalTransform, With<crate::player::PlayerCamera>>,
) {
    let off = aim.hand == OFF;
    // ПКМ по двери или люку открывает их; поставить блок на них — с Shift.
    if !off && !super::doors::shift(&keys) && cam.single().is_ok_and(super::doors::aimed) {
        last.1 = None;
        return;
    }
    let (now, held) = if off {
        (keys.just_pressed(settings.key_offuse), keys.pressed(settings.key_offuse))
    } else {
        (mouse.just_pressed(MouseButton::Right), mouse.pressed(MouseButton::Right))
    };
    last.0 += time.delta_secs();
    if !held {
        last.1 = None;
        return;
    }
    let Some(t) = aim.target else { return };
    if !(now || last.0 >= REPEAT && last.1.is_some_and(|c| c != t.cell)) {
        return;
    }
    if let Err(why) = t.verdict {
        if now {
            notice.0 = Some(why.text().into());
        }
        return;
    }
    if aim.mark {
        if now {
            tool.first = Some(t.cell);
            notice.0 = Some("Первая точка. ПКМ — вторая, V — другой угол, ЛКМ — отмена".into());
        }
        return;
    }
    if !put(&mut fx, items, t) {
        return;
    }
    tool.first = None;
    inv.use_one(aim.hand);
    *last = (0.0, Some(t.cell));
    // Призрак в занятой клетке не мелькает: следующий кадр найдёт новую цель.
    aim.target = None;
}

/// Всё, что нужно для самой установки.
#[derive(bevy::ecs::system::SystemParam)]
struct PlaceFx<'w, 's> {
    commands: Commands<'w, 's>,
    time: Res<'w, Time>,
    meshes: ResMut<'w, Assets<Mesh>>,
    pixel: ResMut<'w, crate::pixel_material::PixelMaterials>,
    mats: ResMut<'w, Assets<crate::pixel_material::PixelMat>>,
    settings: Res<'w, crate::pixel::PixelSettings>,
    debris: ResMut<'w, DebrisAssets>,
    dust: ResMut<'w, Assets<StandardMaterial>>,
    kick: ResMut<'w, ViewKick>,
    push: ResMut<'w, crate::hands::UsePush>,
    clear: Res<'w, glass::GlassAsset>,
    sound: MessageWriter<'w, BuildSound>,
}

fn put(fx: &mut PlaceFx, mut items: Query<&mut Transform, With<crate::item_physics::ItemBody>>, t: Target) -> bool {
    // Меш чанка пересоберётся, когда блок допрыгнет на место.
    let keys = grid::with_mut(|g| {
        let before = g.dirty.clone();
        if !g.add(t.cell, t.part) {
            return None;
        }
        // Отдельная модель — не в общем меше, прятать нечего.
        if t.part.block.modeled() {
            return Some(Vec::new());
        }
        let now = std::mem::replace(&mut g.dirty, before);
        Some(now.into_iter().filter(|k| !g.dirty.contains(k)).collect::<Vec<_>>())
    })
    .flatten();
    let Some(keys) = keys else { return false };
    let center = grid::world_center(t.cell);
    if !t.part.block.modeled() {
        let (name, axis) = t.part.block.material(t.part.orient);
        let mesh = if t.part.block.thin() {
            glass::mesh(t.part)
        } else if t.part.block.form() == Form::Roof {
            super::furniture::roof_mesh(t.part)
        } else {
            shapes::part_mesh(t.part.mask)
        };
        let tf = Transform::from_translation(center + Vec3::Y * POP_DROP).with_scale(Vec3::splat(POP_FROM * CELL));
        let mut e = fx.commands.spawn((Pop { t: 0.0, at: center, keys, sent: false }, Mesh3d(fx.meshes.add(mesh)), tf));
        if name == glass::NAME {
            e.insert((MeshMaterial3d(fx.clear.0.clone()), bevy::light::NotShadowCaster));
        } else {
            e.insert(MeshMaterial3d(fx.pixel.get(&mut fx.mats, &fx.settings, name, axis)));
        }
    }
    // Лежавшее на этом месте — наверх, а не внутрь блока.
    for mut tf in &mut items {
        if t.part.cells(t.cell).any(|c| c == grid::world_cell(tf.translation)) {
            tf.translation.y = (t.cell.y + 1) as f32 * CELL + 0.2;
        }
    }
    let mut rng = Rng(0x51AB_77C1 ^ ((fx.time.elapsed_secs() * 1000.0) as u64) << 8);
    fx.debris.burst(
        &mut fx.commands,
        &mut fx.dust,
        &mut rng,
        Burst {
            at: center - Vec3::Y * 0.4,
            spread: Vec3::new(0.5, 0.05, 0.5),
            count: 12,
            colors: t.part.block.colors(),
            size: (0.03, 0.07),
            speed: 1.6,
            up: 1.4,
            push: Vec3::ZERO,
            life: 0.7,
        },
    );
    // Пыль от нижних рёбер: по три пылинки с каждой стороны, наружу.
    let colors = t.part.block.colors();
    for side in [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z] {
        fx.debris.flakes(&mut fx.commands, &mut fx.dust, &mut rng, center - Vec3::Y * 0.45 + side * 0.5, side + Vec3::Y * 0.3, &colors, 3, (0.015, 0.03));
    }
    fx.kick.power = fx.kick.power.max(0.12);
    fx.push.0 = true;
    fx.sound.write(BuildSound { placed: true, block: t.part.block, at: center });
    true
}

/// Плавный рост с небольшим перелётом (ease-out-back): 0 → ~1,06 → 1.
fn pop_curve(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0) - 1.0;
    let c = 1.3;
    1.0 + (c + 1.0) * t * t * t + c * t * t
}

fn pops(mut commands: Commands, time: Res<Time>, mut q: Query<(Entity, &mut Pop, &mut Transform)>) {
    for (e, mut p, mut tf) in &mut q {
        p.t += time.delta_secs();
        let k = pop_curve(p.t / POP);
        tf.scale = Vec3::splat((POP_FROM + (1.0 - POP_FROM) * k) * CELL);
        // Опускается без пружины: ease-out, к концу точно на месте.
        let fall = 1.0 - (1.0 - (p.t / POP).min(1.0)).powi(3);
        tf.translation = p.at + Vec3::Y * POP_DROP * (1.0 - fall);
        if p.t >= POP && !p.sent {
            p.sent = true;
            grid::with_mut(|g| g.dirty.extend(p.keys.iter().copied()));
        } else if p.sent && grid::with(|g| p.keys.iter().all(|k| !g.dirty.contains(k))).unwrap_or(true) {
            commands.entity(e).despawn();
        }
    }
}

/// `/build give|test|clear|info|here|toggle|first x y z|set x y z id`; в отладочной сборке Numpad +, −, *.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn command(
    mut cmds: MessageReader<crate::chat::ChatCommand>,
    keys: Res<ButtonInput<KeyCode>>,
    mut inv: ResMut<Inventory>,
    (mut verbose, mut notice, mut tool): (ResMut<Verbose>, ResMut<Notice>, ResMut<CurveTool>),
    player: Query<&Transform, (With<Player>, Without<crate::item_physics::ItemBody>)>,
    aim: Res<Aim>,
    mut fx: PlaceFx,
    items: Query<&mut Transform, With<crate::item_physics::ItemBody>>,
    chunks: Res<super::chunk_mesh::Chunks>,
) {
    let mut todo: Vec<String> = cmds.read().filter_map(|c| c.0.trim().strip_prefix("build").map(|s| s.trim().to_string())).collect();
    if cfg!(debug_assertions) {
        for (k, name) in [(KeyCode::NumpadAdd, "give"), (KeyCode::NumpadSubtract, "test"), (KeyCode::NumpadMultiply, "info")] {
            if keys.just_pressed(k) {
                todo.push(name.into());
            }
        }
    }
    if todo.is_empty() {
        return;
    }
    let mut items = Some(items);
    for c in todo {
        match c.as_str() {
            "test" => {
                if let Ok(tf) = player.single() {
                    let at = grid::world_cell(tf.translation + tf.forward() * 6.0);
                    info!("пробный домик в клетке {at}");
                    test_house(at);
                }
            }
            // Вся мебель рядами на каменной площадке (для снимков): `build furniture x y z`.
            c if c.starts_with("furniture ") => {
                let w: Vec<i32> = c.split_whitespace().filter_map(|v| v.parse().ok()).collect();
                if let [x, y, z] = w[..] {
                    furniture_rows(IVec3::new(x, y, z));
                }
            }
            // Домик в заданной клетке (для снимков с другой точки).
            c if c.starts_with("test ") => {
                let w: Vec<i32> = c.split_whitespace().filter_map(|v| v.parse().ok()).collect();
                if let [x, y, z] = w[..] {
                    test_house(IVec3::new(x, y, z));
                }
            }
            "here" => {
                if let (Some(t), Some(items)) = (aim.target.filter(|t| t.verdict.is_ok() && !aim.mark), items.take()) {
                    put(&mut fx, items, t);
                }
            }
            "clear" => {
                grid::with_mut(|g| {
                    let keys = g.chunk_keys();
                    g.clear();
                    g.dirty.extend(keys);
                });
            }
            "info" => {
                verbose.0 = !verbose.0;
                let worst = chunks.worst.as_secs_f32() * 1000.0;
                info!("постройки: самая долгая пересборка {worst:.2} мс, цель {:?}", aim.target);
                notice.0 = Some(format!("Отладка построек: {}, пересборка до {worst:.2} мс", if verbose.0 { "вкл" } else { "выкл" }));
            }
            "toggle" => super::doors::toggle_all(),
            // `stations::command`.
            c if c.starts_with("open") => {}
            // Первая точка гнутого стекла (для снимков).
            c if c.starts_with("first ") => {
                let w: Vec<i32> = c.split_whitespace().filter_map(|v| v.parse().ok()).collect();
                if let [x, y, z] = w[..] {
                    tool.first = Some(IVec3::new(x, y, z));
                }
            }
            c if c.starts_with("set ") => {
                let w: Vec<&str> = c.split_whitespace().collect();
                if let [_, x, y, z, id] = w[..]
                    && let (Ok(x), Ok(y), Ok(z), Some(block)) = (x.parse(), y.parse(), z.parse(), Block::from_id(id))
                {
                    grid::with_mut(|g| g.add(IVec3::new(x, y, z), Part { block, mask: shapes::FULL, orient: 1 }));
                }
            }
            _ => {
                for b in Block::ALL {
                    inv.add_stack(Stack::new(Item::Block(b), 64));
                }
            }
        }
    }
}

/// Вся мебель с видом (`furniture::look`) по 6 в ряд через клетку, на каменном полу, лицом к +Z.
pub(crate) fn furniture_rows(at: IVec3) {
    let all: Vec<Block> = Block::ALL.into_iter().filter(|b| super::furniture::look(*b).is_some()).collect();
    grid::with_mut(|g| {
        for x in -1..12 {
            for z in -1..6 {
                g.add(at + IVec3::new(x, -1, z), Part { block: Block::Stone, mask: shapes::FULL, orient: 1 });
            }
        }
        for (k, block) in all.into_iter().enumerate() {
            let cell = at + IVec3::new((k % 6) as i32 * 2, 0, (k / 6) as i32 * 2);
            g.add(cell, Part { block, mask: shapes::FULL, orient: 0 });
        }
    });
}

/// Ряд гладких моделей этапа B (правки 2026-12-10) для снимков в мире патча: фонарь, дверь, люк,
/// слесарный стол и стекольная печь на каменном полу, через 3 клетки.
pub(crate) fn smooth_row(at: IVec3) {
    grid::with_mut(|g| {
        for x in -1..16 {
            for z in -1..3 {
                g.add(at + IVec3::new(x, -1, z), Part { block: Block::Stone, mask: shapes::FULL, orient: 1 });
            }
        }
        for (k, block) in [Block::Lamp, Block::Door, Block::Trapdoor, Block::Locksmith, Block::Kiln].into_iter().enumerate() {
            let y = if block == Block::Lamp { 1 } else { 0 };
            g.add(at + IVec3::new(k as i32 * 3, y, 0), Part { block, mask: shapes::FULL, orient: 0 });
        }
    });
}

/// Пробный домик: кирпичные стены с проёмом, брёвна по углам, крыша из досок, крыльцо, колонны, карниз.
fn test_house(at: IVec3) {
    grid::with_mut(|g| {
        for z in 0..6 {
            for x in 0..7 {
                let edge = x == 0 || x == 6 || z == 0 || z == 5;
                let corner = (x == 0 || x == 6) && (z == 0 || z == 5);
                let mut add = |y: i32, block: Block| {
                    let part = Part { block, mask: shapes::FULL, orient: 1 };
                    g.add(at + IVec3::new(x - 3, y, z - 3), part);
                };
                add(-1, Block::Stone);
                for y in 0..3 {
                    let door = x == 3 && y < 2;
                    let window = y == 1 && (z == 2 || z == 3);
                    if corner {
                        add(y, Block::PalmLog);
                    } else if edge && !door && !window {
                        add(y, Block::Bricks);
                    }
                }
                add(3, Block::Planks);
            }
        }
        let mut part = |x: i32, y: i32, z: i32, block: Block, mask: u8| {
            g.add(at + IVec3::new(x, y, z), Part { block, mask, orient: 0 });
        };
        // Дверной проём — на стороне z = −3; крыльцо перед ним.
        for x in -1..=1 {
            part(x, -1, -4, Block::Stone, shapes::FULL);
            part(x, -1, -5, Block::StoneStairs, shapes::stairs(2, false));
        }
        for (x, q) in [(-1, 0), (1, 1)] {
            for y in 0..3 {
                part(x, y, -4, Block::StonePillar, shapes::pillar(q));
            }
        }
        for x in -3..=3 {
            part(x, 3, -4, Block::PlankSlab, shapes::SLAB_LOW);
            part(x, 4, -3, Block::PlankStairs, shapes::stairs(2, false));
            part(x, 4, 2, Block::BrickStairs, shapes::stairs(0, false));
        }
        for z in -2..2 {
            part(-3, 4, z, Block::BrickSlab, shapes::SLAB_LOW);
            part(3, 4, z, Block::StoneSlab, shapes::SLAB_LOW);
        }
        for (k, b) in [Block::StonePillar, Block::BrickPillar, Block::PlankPillar].into_iter().enumerate() {
            part(5, 0, k as i32, b, shapes::pillar(k as u8));
            part(5, 0, k as i32, b, shapes::pillar(3));
        }
        // Стекло: окна домика, стенка из панелей углом, стеклянные блоки, гнутое стекло.
        for (x, z) in [(-3, -1), (-3, 0), (3, -1), (3, 0)] {
            g.add(at + IVec3::new(x, 1, z), Part { block: Block::Pane, mask: shapes::FULL, orient: glass::ALONG_Z });
        }
        for (x, z) in [(7, -5), (8, -5), (9, -5), (9, -4), (9, -3)] {
            g.add(at + IVec3::new(x, 0, z), Part { block: Block::Pane, mask: shapes::FULL, orient: 0 });
        }
        for (x, y) in [(7, 0), (8, 0), (7, 1), (8, 1), (9, 0), (9, 1)] {
            g.add(at + IVec3::new(x, y, 0), Part { block: Block::Glass, mask: shapes::FULL, orient: 1 });
        }
        for y in 0..2 {
            if let Some((c, p)) = curved_glass::from_points(at + IVec3::new(-10, y, -5), at + IVec3::new(-7, y, -2), true) {
                g.add(c, p);
            }
        }
        // Дверь в проёме (лицом к крыльцу), люки и очищенные брёвна рядом с домом.
        g.add(at + IVec3::new(0, 0, -3), Part { block: Block::Door, mask: shapes::FULL, orient: 2 });
        for (z, orient) in [(-5, 2), (-4, 1), (-3, super::doors::FAR | 2)] {
            g.add(at + IVec3::new(-5, 0, z), Part { block: Block::Trapdoor, mask: shapes::FULL, orient });
        }
        for (y, orient) in [(0, 1), (1, 0)] {
            g.add(at + IVec3::new(5, y, -4), Part { block: Block::StrippedLog, mask: shapes::FULL, orient });
        }
        // Мебель: стол со стульями и лампа внутри, ещё набор снаружи под навесом из соломенной крыши.
        for (x, z, block, orient) in [(0, 0, Block::Table, 0), (-1, 0, Block::Chair, 1), (1, 0, Block::Chair, 3), (6, 4, Block::Table, 0), (6, 5, Block::Chair, 0), (7, 4, Block::Chair, 1)] {
            g.add(at + IVec3::new(x, 0, z), Part { block, mask: shapes::FULL, orient });
        }
        g.add(at + IVec3::new(0, 2, 0), Part { block: Block::Lamp, mask: shapes::FULL, orient: 0 });
        g.add(at + IVec3::new(6, 2, 4), Part { block: Block::Lamp, mask: shapes::FULL, orient: 0 });
        g.add(at + IVec3::new(8, 0, 2), Part { block: Block::Lamp, mask: shapes::FULL, orient: super::furniture::LAMP_STAND });
        for x in 5..=8 {
            for (z, rot) in [(3, 2u8), (4, 2), (5, 0), (6, 0)] {
                let y = if z == 3 || z == 6 { 2 } else { 3 };
                g.add(at + IVec3::new(x, y, z), Part { block: Block::Roof, mask: shapes::stairs(rot, false), orient: u16::from(rot) });
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Беседку можно расширять: блок вплотную к полу снаружи ставится, на полу и в свес крыши — нет.
    #[test]
    fn blocks_go_next_to_gazebo_but_not_on_it() {
        use crate::camp::layout::{GAZEBO_HALF, get};
        let y = get().level + 0.5;
        let outside = Vec3::new(GAZEBO_HALF + CELL * 0.5 + 0.05, y, 0.0);
        assert!(!in_gazebo_or_hole(outside), "у края снаружи");
        assert!(in_gazebo_or_hole(Vec3::new(GAZEBO_HALF - 1.0, y, 0.0)), "на полу");
        assert!(in_gazebo_or_hole(Vec3::new(GAZEBO_HALF + 0.5, y + 6.0, 0.0)), "в крыше");
    }

    #[test]
    fn gazebo_takes_furniture_but_not_blocks() {
        use crate::camp::layout::{GAZEBO, get};
        let deck = Vec3::new(GAZEBO.x + 1.0, get().level + 0.6, GAZEBO.y + 1.0);
        let cell = grid::world_cell(deck);
        assert!(allowed(cell, Block::Table) && allowed(cell, Block::Lamp) && allowed(cell, Block::Locksmith));
        assert!(!allowed(cell, Block::Stone), "обычный блок в беседке нельзя");
    }

    #[test]
    fn pop_grows_overshoots_and_settles() {
        assert!(pop_curve(0.0).abs() < 1e-5);
        assert!((pop_curve(1.0) - 1.0).abs() < 1e-5);
        let peak = (0..=100).map(|i| pop_curve(i as f32 / 100.0)).fold(0.0, f32::max);
        assert!(peak > 1.02 && peak < 1.1, "{peak}");
    }

    #[test]
    fn door_needs_a_floor_and_room() {
        let g = Grid::default();
        let door = Part { block: Block::Door, mask: shapes::FULL, orient: 0 };
        let c = IVec3::new(0, 5, 0);
        assert_eq!(check(&g, c, door, |p| p.y < 4.9).0, Ok(()));
        // Только стена сбоку: люку хватает, двери нет.
        let wall = |p: Vec3| p.x > 1.05;
        assert_eq!(check(&g, c, door, wall).0, Err(Why::NoFloor));
        assert_eq!(check(&g, c, Part { block: Block::Trapdoor, ..door }, wall).0, Ok(()));
        for (under, want) in [(shapes::SLAB_HIGH, Ok(())), (shapes::SLAB_LOW, Err(Why::NoFloor))] {
            let mut g = Grid::default();
            g.add(c - IVec3::Y, Part { block: Block::StoneSlab, mask: under, orient: 1 });
            assert_eq!(check(&g, c, door, |_| false).0, want);
        }
        let mut g = Grid::default();
        g.add(c + IVec3::Y, Part { block: Block::StoneSlab, mask: shapes::SLAB_HIGH, orient: 1 });
        assert_eq!(check(&g, c, door, |p| p.y < 5.0).0, Err(Why::Taken));
    }

    #[test]
    fn station_checks_both_cells() {
        let g = Grid::default();
        let part = Part { block: Block::Kiln, mask: shapes::FULL, orient: 0 };
        let c = IVec3::new(0, 5, 0);
        assert_eq!(check(&g, c, part, |p| p.y < 5.0).0, Ok(()));
        // Вторая клетка (+X) в земле, первая чистая.
        assert_eq!(check(&g, c, part, |p| p.y < 5.0 || p.x > 1.05).0, Err(Why::Buried));
        assert_eq!(check(&g, c, part, |_| false).0, Err(Why::Floating));
        let mut g = Grid::default();
        g.add(IVec3::new(1, 5, 0), Part { block: Block::StoneSlab, mask: shapes::SLAB_LOW, orient: 1 });
        assert_eq!(check(&g, c, part, |p| p.y < 5.0).0, Err(Why::Taken));
        let turned = Part { orient: 2, ..part };
        assert_eq!(check(&g, c, turned, |p| p.y < 5.0).0, Ok(()));
    }

    fn part() -> Part {
        Part { block: Block::Stone, mask: shapes::FULL, orient: 1 }
    }

    fn at(g: &Grid, o: Vec3, dir: Vec3, solid: impl Fn(Vec3) -> bool) -> Option<IVec3> {
        look(g, o, dir.normalize(), solid).map(target_cell)
    }

    #[test]
    fn terrain_hits_pick_the_cell_by_the_normal() {
        let g = Grid::default();
        let eye = Vec3::new(0.5, 6.6, 0.5);
        let down = Vec3::new(0.3, -1.0, 0.1);
        // Ровная земля на 5,0: клетка над ней.
        assert_eq!(at(&g, eye, down, |p| p.y < 5.0).unwrap().y, 5);
        // 5,6 + 0,25 — та же клетка, наполовину в земле; 5,9 + 0,25 — следующая.
        assert_eq!(at(&g, eye, down, |p| p.y < 5.6).unwrap().y, 5);
        assert_eq!(at(&g, eye, down, |p| p.y < 5.9).unwrap().y, 6);
        // Отвесная стена: клетка перед ней, а не внутри.
        let c = at(&g, Vec3::new(0.5, 6.5, 0.5), Vec3::X, |p| p.x > 2.0).unwrap();
        assert_eq!(c, IVec3::new(1, 6, 0));
        // Склон 45°: нормаль смотрит вбок и вверх, клетка снаружи склона.
        let slope = |p: Vec3| p.y < 5.0 + (p.x - 2.0);
        let c = at(&g, Vec3::new(1.0, 6.5, 0.5), Vec3::new(1.0, -0.6, 0.0), slope).unwrap();
        assert!(check(&g, c, part(), slope).0.is_ok(), "{c}");
        // Небо и слишком далёкая земля.
        assert!(at(&g, eye, Vec3::Y, |p| p.y < 5.0).is_none());
        assert!(at(&g, eye + Vec3::Y * 8.0, Vec3::NEG_Y, |p| p.y < 5.0).is_none());
    }

    #[test]
    fn block_faces_pick_the_neighbour() {
        let mut g = Grid::default();
        let c = IVec3::new(2, 5, 0);
        g.add(c, part());
        let mid = c.as_vec3() + 0.5;
        for d in grid::DIRS {
            let cell = at(&g, mid + d.as_vec3() * 2.5, -d.as_vec3(), |_| false).unwrap();
            assert_eq!(cell, c + d);
            assert_eq!(check(&g, cell, part(), |_| false).0, Ok(()));
        }
        // Земля ближе блока — цель по земле.
        let cell = at(&g, Vec3::new(0.0, 5.5, 0.5), Vec3::X, |p| p.x > 1.2 && p.x < 1.5).unwrap();
        assert_eq!(cell.x, 0);
    }

    #[test]
    fn parts_share_cells_by_the_hit_point() {
        let mut g = Grid::default();
        let c = IVec3::new(0, 5, 0);
        let put = |g: &mut Grid, eye: Vec3, dir: Vec3, block: Block| {
            let (cell, p) = aimed(g, look(g, eye, dir, |p| p.y < 5.0).unwrap(), block, Vec3::X, 0);
            (g.add(cell, p), cell, p.mask)
        };
        let eye = Vec3::new(0.3, 8.0, 0.3);
        assert_eq!(put(&mut g, eye, Vec3::NEG_Y, Block::StoneSlab), (true, c, shapes::SLAB_LOW));
        // Столб над плитой — половинка, рядом вторая плита уже не влезает и встаёт этажом выше.
        assert_eq!(put(&mut g, eye, Vec3::NEG_Y, Block::BrickPillar), (true, c, shapes::pillar(0) & shapes::SLAB_HIGH));
        let side = Vec3::new(0.8, 8.0, 0.8);
        assert_eq!(put(&mut g, side, Vec3::NEG_Y, Block::StoneSlab), (true, c + IVec3::Y, shapes::SLAB_LOW));
        // Плита на плиту — в ту же клетку; полный блок на плиту — в следующую.
        let mut g = Grid::default();
        put(&mut g, eye, Vec3::NEG_Y, Block::StoneSlab);
        assert_eq!(put(&mut g, eye, Vec3::NEG_Y, Block::PlankSlab), (true, c, shapes::SLAB_HIGH));
        let mut g = Grid::default();
        put(&mut g, eye, Vec3::NEG_Y, Block::StoneSlab);
        assert_eq!(put(&mut g, eye, Vec3::NEG_Y, Block::Bricks), (true, c + IVec3::Y, shapes::FULL));
        // Четыре столба в клетке.
        let mut g = Grid::default();
        for (x, z) in [(0.3, 0.3), (0.7, 0.3), (0.3, 0.7), (0.7, 0.7)] {
            assert!(put(&mut g, Vec3::new(x, 8.0, z), Vec3::NEG_Y, Block::PlankPillar).0);
        }
        assert_eq!(g.mask(c), shapes::FULL);
        // Столб вплотную к стене.
        let mut g = Grid::default();
        g.add(c + IVec3::X, part());
        let hit = put(&mut g, Vec3::new(-1.0, 5.6, 0.2), Vec3::X, Block::StonePillar);
        assert_eq!(hit, (true, c, shapes::pillar(1)));
        // На ровной земле посреди клетки плита не повисает.
        let low = aimed(&Grid::default(), look(&Grid::default(), eye, Vec3::NEG_Y, |p| p.y < 5.35).unwrap(), Block::StoneSlab, Vec3::X, 0);
        assert_eq!((low.0, low.1.mask), (c, shapes::SLAB_LOW));
    }

    #[test]
    fn verdicts() {
        let mut g = Grid::default();
        let c = IVec3::new(0, 5, 0);
        assert_eq!(check(&g, c, part(), |p| p.y < 5.0).0, Ok(()));
        assert_eq!(check(&g, c, part(), |p| p.y < 5.7).0, Ok(()));
        assert_eq!(check(&g, c, part(), |p| p.y < 6.5).0, Err(Why::Buried));
        assert_eq!(check(&g, c, part(), |p| p.y < 2.0).0, Err(Why::Floating));
        g.add(c, part());
        assert_eq!(check(&g, c, part(), |p| p.y < 5.0).0, Err(Why::Taken));
        assert_eq!(check(&g, c + IVec3::X, part(), |_| false).0, Ok(()), "держится за соседа");
        assert_eq!(check(&g, c + IVec3::new(1, 1, 0), part(), |_| false).0, Err(Why::Floating), "по диагонали не держится");
    }

    #[test]
    fn player_body_blocks_placing() {
        let feet = Vec3::new(0.5, 5.0, 0.5);
        assert!(hits_player(IVec3::new(0, 5, 0), shapes::FULL, feet));
        assert!(hits_player(IVec3::new(0, 6, 0), shapes::FULL, feet));
        assert!(!hits_player(IVec3::new(0, 4, 0), shapes::FULL, feet), "под ногами можно");
        assert!(!hits_player(IVec3::new(0, 7, 0), shapes::FULL, feet), "над головой можно");
        assert!(hits_player(IVec3::new(1, 5, 0), shapes::FULL, Vec3::new(0.8, 5.0, 0.5)), "край тела");
        assert!(!hits_player(IVec3::new(0, 5, 0), shapes::SLAB_LOW, feet + Vec3::Y * 0.5), "стою на месте плиты");
    }
}
