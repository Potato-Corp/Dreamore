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
/// «Без сетки»: ближе этого к блоку — прилипает к нему по сетке, клеток (0,15 м).
const SNAP: f32 = 0.15 / CELL;
/// Сколько клеток своего моста вперёд просматривает новая деталь.
const BRIDGE_AHEAD: usize = 5;
/// Ближе к краю настила, чем это от середины (клеток), — деталь встаёт сбоку.
const BRIDGE_EDGE: f32 = 0.28;
/// Как ставить блок (G с блоком в руке): по одному в клетку или без сетки
/// (площадку 4×4 и куб 2×2×2 пользователь убрал 2026-12-19).
#[derive(Resource, Default, Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Mode {
    #[default]
    Single,
    Free,
}

impl Mode {
    fn next(self) -> Self {
        match self {
            Mode::Single => Mode::Free,
            Mode::Free => Mode::Single,
        }
    }

    /// Надпись у прицела.
    pub fn label(self) -> &'static str {
        match self {
            Mode::Single => "[G] Сетка 1×1",
            Mode::Free => "[G] Без сетки",
        }
    }

    /// Режим для блока: модели, двери, тонкое и гнутое стекло ставятся только по одному в клетку.
    pub fn for_block(self, block: Block) -> Mode {
        if block.modeled() || block.thin() || block.form() == Form::Lamp { Mode::Single } else { self }
    }
}

/// Куда встанет одна часть: в клетку или свободно.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Placing {
    Cell(IVec3, Part),
    Free(grid::Free),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Why {
    Taken,
    Buried,
    Floating,
    NoFloor,
    NoCeiling,
    NoWall,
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
            Why::NoWall => "Рамку вешают на стену",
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
    /// Без сетки: угол блока (`grid::Free::at`); `cell` тогда — клетка его середины.
    pub free: Option<IVec3>,
}

impl Target {
    #[cfg(test)]
    pub fn single(cell: IVec3, part: Part, verdict: Result<(), Why>, fill: f32) -> Self {
        Target { cell, part, verdict, fill, free: None }
    }

    /// Что встанет по клику.
    fn placing(&self) -> Placing {
        match self.free {
            Some(at) => Placing::Free(grid::Free { at, part: self.part }),
            None => Placing::Cell(self.cell, self.part),
        }
    }
}

/// Что под прицелом у блока в руке.
#[derive(Resource, Default, PartialEq)]
pub struct Aim {
    pub target: Option<Target>,
    /// Клетка инвентаря, из которой ставим.
    hand: usize,
    /// Вместо части — метка точки гнутого стекла.
    pub mark: bool,
    /// Режим для блока в руке (`None` — блока в руке нет) и выбран ли он сам (`false` — блок умеет только по сетке).
    pub mode: Option<(Mode, bool)>,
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
    /// Попали в свободный блок.
    free: Option<grid::Free>,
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
        return Some(Look { point: o + dir * t, normal, block: None, free: None });
    }
    wall.map(|h| Look { point: h.point, normal: h.normal, block: Some(h.cell), free: h.free.map(|at| grid::Free { at, part: h.part }) })
}

/// Без сетки: блок встаёт на точку прицела гранью к поверхности. Грань блока по сетке и всё ближе `SNAP`
/// к такому блоку — по сетке; рядом со свободным блоком — вплотную по его шагу.
fn free_aimed(g: &Grid, look: Look, block: Block, facing: Vec3, turns: u16) -> Placing {
    if look.block.is_some() && look.free.is_none() {
        let (cell, part) = aimed(g, look, block, facing, turns);
        return Placing::Cell(cell, part);
    }
    let k = look.normal.abs().max_position();
    let s = look.normal[k].signum();
    let mut axis = Vec3::ZERO;
    axis[k] = s;
    // Сторона к поверхности: плита ложится, столб прижимается, сбоку — нижняя половина.
    let (mask, orient) = block.pose(axis, Vec3::new(0.5, 0.25, 0.5) - axis * 0.45, facing, turns);
    let part = Part { block, mask, orient };
    let bounds = part.boxes().into_iter().fold((Vec3::ONE, Vec3::ZERO), |(lo, hi), b| (lo.min(b.0), hi.max(b.1)));
    let (lo, hi) = bounds;
    let mut corner = look.point - (lo + hi) * 0.5;
    corner[k] = look.point[k] - if s > 0.0 { lo[k] } else { hi[k] };
    if let Some(f) = look.free {
        // По шагу соседа поперёк грани; по нормали угол уже вплотную.
        let rel = (corner - f.corner()).round();
        for j in (0..3).filter(|j| *j != k) {
            corner[j] = f.corner()[j] + rel[j];
        }
    } else {
        let (a, b) = (corner + lo - SNAP, corner + hi + SNAP);
        let touches = |l: Vec3, h: Vec3| l.cmplt(b).all() && h.cmpgt(a).all();
        if super::colliders::cell_boxes(g, a, b, Part::boxes).iter().any(|x| touches(x.0, x.1)) {
            let cell = corner.round().as_ivec3();
            return Placing::Cell(cell, g.linked(cell, part));
        }
        if let Some(f) = g.free_near(a, b).find(|f| f.boxes().iter().any(|x| touches(x.0, x.1))) {
            corner = f.corner() + (corner - f.corner()).round();
        }
    }
    let at = grid::Free::snap(corner);
    if grid::Free::on_grid(at) {
        let cell = at.div_euclid(IVec3::splat(grid::FREE));
        return Placing::Cell(cell, g.linked(cell, part));
    }
    Placing::Free(grid::Free { at, part })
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
    if block.form() == Form::Bridge {
        return bridge_aimed(g, look, block, facing, turns);
    }
    let cell = target_cell(look);
    let part = make(cell);
    // В клетке самого блока не поместилось (блок на плиту) — встаёт в следующую по нормали.
    if look.block == Some(cell) && !g.fits(cell, part.mask) {
        let next = cell + look.normal.round().as_ivec3();
        return (next, make(next));
    }
    (cell, part)
}

/// Куда встанет часть моста. Прицел на перила или край настила — сбоку от него, иначе — впереди по взгляду.
/// Повёрнут как сосед — продолжает мост или расширяет его (перила между ними пропадают);
/// `turns` 1 и 2 — ось выбрана клавишей R (вдоль Z и вдоль X): так от моста отходят ветки.
fn bridge_aimed(g: &Grid, look: Look, block: Block, facing: Vec3, turns: u16) -> (IVec3, Part) {
    let part = |c: IVec3, axis: u16| (c, g.linked(c, Part { block, mask: shapes::FULL, orient: axis }));
    let chosen = turns.checked_sub(1);
    let near = look.block.and_then(|c| Some((c, g.cell(c)?.parts.iter().copied().find(|p| p.block.form() == Form::Bridge)?)));
    let Some((mut c, old)) = near else {
        return part(target_cell(look), chosen.unwrap_or(blocks::quarter(facing) & 1));
    };
    let axis = old.orient & 1;
    let lateral = if axis == 0 { Vec3::X } else { Vec3::Z };
    let off = (look.point - c.as_vec3() - 0.5).dot(lateral);
    let side = (lateral * off.signum()).as_ivec3();
    if off.abs() > BRIDGE_EDGE && !g.has_form(c + side, Form::Bridge) {
        c += side;
    } else {
        let step = if facing.x.abs() > facing.z.abs() { IVec3::X * facing.x.signum() as i32 } else { IVec3::Z * facing.z.signum() as i32 };
        for _ in 0..BRIDGE_AHEAD {
            if !g.has_form(c, Form::Bridge) {
                break;
            }
            c += step;
        }
    }
    part(c, chosen.unwrap_or(axis))
}

/// Вердикт без игрока и предметов мира: занятость, земля, опора.
fn check(g: &Grid, cell: IVec3, part: Part, solid: impl Fn(Vec3) -> bool) -> (Result<(), Why>, f32) {
    // У станции правила проверяются в обеих клетках.
    let fill = part.cells(cell).map(|c| grid::fill(c, part.mask, &solid)).fold(0.0, f32::max);
    let held = |c: IVec3| {
        g.mask(c) != 0 || grid::DIRS.iter().any(|d| g.mask(c + *d) != 0) || g.free_hits(c.as_vec3() - 0.05, c.as_vec3() + 1.05) || grid::touches_terrain(c, &solid)
    };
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
    } else if part.block.form() == Form::Frame && !frame_wall(g, cell, part, &solid) {
        Err(Why::NoWall)
    } else {
        Ok(())
    };
    (verdict, fill)
}

/// Стена за рамкой: грань блока или земля (шахта) вплотную.
fn frame_wall(g: &Grid, cell: IVec3, part: Part, solid: impl Fn(Vec3) -> bool) -> bool {
    let back = super::decor::world_side(IVec3::NEG_Z, part.orient);
    let wall = cell.as_vec3() + 0.5 + back.as_vec3() * 0.75;
    g.cover(cell + back, true).count_ones() >= 4 || g.free_hits(wall - 0.1, wall + 0.1) || solid(wall)
}

/// Опора под дверью: верх блока или земля у самого низа (щель — как у юбки).
fn door_floor(g: &Grid, cell: IVec3, solid: impl Fn(Vec3) -> bool) -> bool {
    let spots = [(0.5, 0.5), (0.1, 0.1), (0.9, 0.1), (0.1, 0.9), (0.9, 0.9)];
    g.cover(cell - IVec3::Y, true) & shapes::SLAB_HIGH != 0 || g.has_form(cell - IVec3::Y, Form::Column) || spots.into_iter().any(|(x, z)| solid(cell.as_vec3() + Vec3::new(x, -0.28, z)))
}

/// Опора над лампой: низ блока или земля (потолок шахты) у самого верха.
fn lamp_ceiling(g: &Grid, cell: IVec3, solid: impl Fn(Vec3) -> bool) -> bool {
    let top = (cell.as_vec3() + Vec3::new(0.5, 1.0, 0.5)) * CELL;
    // Под крышей беседки тоже можно повесить.
    let gazebo = crate::camp::gazebo_ceiling(top).is_some_and(|c| c >= top.y - 0.05 && c - top.y < 0.45);
    g.cover(cell + IVec3::Y, true) & shapes::SLAB_LOW != 0 || solid(cell.as_vec3() + Vec3::new(0.5, 1.2, 0.5)) || gazebo
}

/// Пересекает ли часть с углом `base` коробку.
fn part_hits(base: Vec3, mask: u8, lo: Vec3, hi: Vec3) -> bool {
    shapes::boxes(mask).into_iter().any(|(a, b)| (base + a).cmplt(hi).all() && (base + b).cmpgt(lo).all())
}

fn hits_player(base: Vec3, mask: u8, feet: Vec3) -> bool {
    shapes::boxes(mask).into_iter().any(|b| box_hits_player_at(base, b, feet))
}

/// Задевает ли коробка клетки игрока (`feet` в клетках).
pub fn box_hits_player(cell: IVec3, b: (Vec3, Vec3), feet: Vec3) -> bool {
    box_hits_player_at(cell.as_vec3(), b, feet)
}

/// То же от любого угла.
fn box_hits_player_at(base: Vec3, (lo, hi): (Vec3, Vec3), feet: Vec3) -> bool {
    let body = BODY / CELL;
    let r = Vec3::new(body.x, 0.0, body.x);
    (base + lo).cmplt(feet + r + Vec3::Y * body.y).all() && (base + hi).cmpgt(feet - r + Vec3::Y * 0.02).all()
}

/// Вердикт свободного блока: не внутрь блока, не в землю, не в запретное место. Опора не нужна.
fn check_free(g: &Grid, f: grid::Free, solid: impl Fn(Vec3) -> bool) -> (Result<(), Why>, f32) {
    let fill = grid::fill_at(f.corner(), f.part.mask, &solid);
    let verdict = if !g.fits_free(f) {
        Err(Why::Taken)
    } else if fill > MAX_TERRAIN_FILL {
        Err(Why::Buried)
    } else {
        Ok(())
    };
    (verdict, fill)
}

/// Где строить нельзя совсем: край мира, пол беседки и место под её крышей, ствол лифта.
/// Вплотную к беседке снаружи — можно: так её расширяют блоками. В беседке можно мебель, лампы
/// и станции, остальные блоки — нет (правки 2026-12-12c).
fn allowed(cell: IVec3, block: Block) -> bool {
    let c = grid::world_center(cell);
    let edge = crate::world::world_half_size() - 1.0;
    // Мебель в беседке — только целиком над полом, не на краю и не в крыше.
    let on_deck = (c.xz() - crate::camp::layout::GAZEBO).abs().max_element() < crate::camp::layout::GAZEBO_HALF - CELL * 0.5;
    let inside = (block.furniture() && !block.structural() || block.station()) && on_deck && !in_roof_or_hole(c);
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
    app.init_resource::<Aim>().init_resource::<Mode>().init_resource::<CurveTool>().init_resource::<Verbose>().add_systems(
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

/// Клетка, часть, ревизии сетки и шахты, угол свободного блока.
type CacheKey = (IVec3, Part, u32, u32, Option<IVec3>);

/// Кэш цели: пока не поменялись клетка, часть, режим и мир, замеры не повторяются.
#[derive(Default)]
pub struct Cache {
    key: Option<CacheKey>,
    age: f32,
    /// Вердикт, доля земли.
    verdict: Option<(Result<(), Why>, f32)>,
    item: Option<Item>,
    turns: u16,
}

/// Сетка мира, а без построек — пустая.
fn on<R>(empty: &Grid, f: impl Fn(&Grid) -> R) -> R {
    grid::with(&f).unwrap_or_else(|| f(empty))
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
    (mut aim, mut mode): (ResMut<Aim>, ResMut<Mode>),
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
    if block.is_some_and(|b| b.form() == Form::Bridge) {
        // Мост крутит и R (просьба пользователя), если R не занята блоком во второй руке.
        let r = keys.just_pressed(KeyCode::KeyR) && !inv.off_active().is_some_and(|s| blocks::of(s.item).is_some());
        if r || keys.just_pressed(KeyCode::KeyV) {
            // Поперёк того, что показывает призрак.
            cache.turns = 2 - aim.target.map_or(0, |t| t.part.orient & 1);
        }
    } else if block.is_some() && keys.just_pressed(KeyCode::KeyV) {
        cache.turns = (cache.turns + 1) % 12;
    }
    // G только меняет режим, ничего не ставит.
    if block.is_some() && keys.just_pressed(KeyCode::KeyG) {
        *mode = mode.next();
    }
    let shown = block.map(|b| (mode.for_block(b), mode.for_block(b) == *mode));
    let (Some(block), Ok(cam), Ok(me)) = (block, camera.single(), player.single()) else {
        aim.set_if_neq(Aim { target: None, hand, mark: false, mode: shown });
        return;
    };
    let chosen = mode.for_block(block);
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
    let Some(seen) = on(&empty, |g| look(g, o, dir, solid)) else {
        aim.set_if_neq(Aim { target: None, hand, mark: false, mode: shown });
        return;
    };
    let mut free = None;
    let (cell, mut part) = match chosen {
        Mode::Free => match on(&empty, |g| free_aimed(g, seen, block, dir, cache.turns)) {
            Placing::Cell(c, p) => (c, p),
            Placing::Free(f) => {
                free = Some(f.at);
                (grid::cell_of(f.corner() + 0.5), f.part)
            }
        },
        _ => on(&empty, |g| aimed(g, seen, block, dir, cache.turns)),
    };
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
    let key = (cell, part, grid::with(|g| g.revision).unwrap_or(0), crate::camp::mine::revision(), free);
    cache.age += time.delta_secs();
    let fresh = cache.key == Some(key) && cache.age < VERDICT_SECS;
    // Мешают пальмы, кусты и поставленные вещи (угол части в клетках).
    let objects = |base: Vec3| {
        grid::fill_at(base, mask, |p| near.iter().any(|(s, tf)| s.kind != Kind::Rock && s.body.contains(tf, p * CELL))) > 0.0
            || things.iter().any(|(tf, b)| {
                let half = (tf.rotation * Vec3::from(b.half_extents)).abs().max(Vec3::splat(0.05)) * 0.9;
                let c = tf.transform_point(b.center.into());
                part_hits(base, mask, (c - half) / CELL, (c + half) / CELL)
            })
    };
    let judge = |c: IVec3| {
        let (v, fill) = on(&empty, |g| check(g, c, part, solid));
        let v = if v.is_ok() && !part.cells(c).all(|c| allowed(c, block)) {
            Err(Why::Area)
        } else if v.is_ok() && part.cells(c).any(|c| objects(c.as_vec3())) {
            Err(Why::Object)
        } else {
            v
        };
        (v, fill)
    };
    let (mut verdict, fill) = match cache.verdict {
        Some(v) if fresh => v,
        _ => {
            let found = if let Some(at) = free {
                let f = grid::Free { at, part };
                let (mut v, fill) = on(&empty, |g| check_free(g, f, solid));
                if v.is_ok() && !allowed(cell, block) {
                    v = Err(Why::Area);
                } else if v.is_ok() && objects(f.corner()) {
                    v = Err(Why::Object);
                }
                (v, fill)
            } else {
                judge(cell)
            };
            if verbose.0 && cache.key != Some(key) {
                info!("постройка: клетка {cell}, свободно {free:?}, земли {:.0} %, {:?}", found.1 * 100.0, found.0);
            }
            cache.key = Some(key);
            cache.age = 0.0;
            cache.verdict = Some(found);
            found
        }
    };
    if short {
        verdict = Err(Why::Leg);
    }
    let feet = me.translation / CELL;
    let touches = |(c, p): (IVec3, Part)| match p.block.boxed() {
        true => p.boxes().into_iter().any(|b| box_hits_player(c, b, feet)),
        false => hits_player(c.as_vec3(), mask, feet),
    };
    if verdict.is_ok() && !mark {
        if let Some(at) = free {
            if hits_player(grid::Free { at, part }.corner(), mask, feet) {
                verdict = Err(Why::Player);
            }
        } else if part.pieces(cell).into_iter().any(touches) {
            verdict = Err(Why::Player);
        }
    }
    aim.set_if_neq(Aim { target: Some(Target { cell, part, verdict, fill, free }), hand, mark, mode: shown });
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
    (time, mouse, keys, settings, rules): (Res<Time>, Res<ButtonInput<MouseButton>>, Res<ButtonInput<KeyCode>>, Res<crate::save::Settings>, Res<crate::rules::Rules>),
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
    // В креативе блоки не кончаются.
    if !rules.creative() {
        inv.use_one(aim.hand);
    }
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

/// Поставить блок по цели: встал ли.
fn put(fx: &mut PlaceFx, mut items: Query<&mut Transform, With<crate::item_physics::ItemBody>>, t: Target) -> bool {
    let Some(center) = put_one(fx, t.placing()) else { return false };
    // Лежавшее на этом месте — наверх, а не внутрь блока.
    for mut tf in &mut items {
        let at = tf.translation / CELL;
        let inside = match t.placing() {
            Placing::Cell(cell, part) => part.cells(cell).any(|c| c == grid::cell_of(at)),
            Placing::Free(f) => (at - f.corner()).cmpge(Vec3::ZERO).all() && (at - f.corner()).cmplt(Vec3::ONE).all(),
        };
        if inside {
            tf.translation.y = (at.y.floor() + 1.0) * CELL + 0.2;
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

/// Одна часть: в сетку и выскакивающий меш, пока её чанк не пересоберётся. Середина в мире.
fn put_one(fx: &mut PlaceFx, p: Placing) -> Option<Vec3> {
    let part = match p {
        Placing::Cell(_, part) => part,
        Placing::Free(f) => f.part,
    };
    // Меш чанка пересоберётся, когда блок допрыгнет на место.
    let keys = grid::with_mut(|g| {
        let before = g.dirty.clone();
        let ok = match p {
            Placing::Cell(cell, part) => g.add(cell, part),
            Placing::Free(f) => g.add_free(f),
        };
        if !ok {
            return None;
        }
        // Отдельная модель — не в общем меше, прятать нечего.
        if part.block.modeled() {
            return Some(Vec::new());
        }
        let now = std::mem::replace(&mut g.dirty, before);
        Some(now.into_iter().filter(|k| !g.dirty.contains(k)).collect::<Vec<_>>())
    })
    .flatten()?;
    let center = match p {
        Placing::Cell(cell, _) => grid::world_center(cell),
        Placing::Free(f) => f.world_center(),
    };
    if !part.block.modeled() {
        let (name, axis) = part.block.material(part.orient);
        let mesh = if part.block.thin() {
            glass::mesh(part)
        } else if part.block.sloped() {
            super::slopes::mesh(part)
        } else {
            shapes::part_mesh(part.mask)
        };
        let tf = Transform::from_translation(center + Vec3::Y * POP_DROP).with_scale(Vec3::splat(POP_FROM * CELL));
        let mut e = fx.commands.spawn((Pop { t: 0.0, at: center, keys, sent: false }, Mesh3d(fx.meshes.add(mesh)), tf));
        if name == glass::NAME {
            e.insert((MeshMaterial3d(fx.clear.0.clone()), bevy::light::NotShadowCaster));
        } else {
            e.insert(MeshMaterial3d(fx.pixel.get(&mut fx.mats, &fx.settings, name, axis)));
        }
    }
    Some(center)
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

/// `/build give|test|clear|info|here|hit|toggle|mode single|free|first x y z|set x y z id`; в отладочной сборке Numpad +, −, *.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn command(
    mut cmds: MessageReader<crate::chat::ChatCommand>,
    keys: Res<ButtonInput<KeyCode>>,
    mut inv: ResMut<Inventory>,
    (mut verbose, mut notice, mut tool, mut mode): (ResMut<Verbose>, ResMut<Notice>, ResMut<CurveTool>, ResMut<Mode>),
    player: Query<&Transform, (With<Player>, Without<crate::item_physics::ItemBody>)>,
    aim: Res<Aim>,
    mut fx: PlaceFx,
    items: Query<&mut Transform, With<crate::item_physics::ItemBody>>,
    (chunks, mut blow): (Res<super::chunk_mesh::Chunks>, MessageWriter<super::breaking::Blow>),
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
            // Новые и декоративные блоки Update 6.2 (для снимков): `build decor x y z`.
            c if c.starts_with("decor ") => {
                let w: Vec<i32> = c.split_whitespace().filter_map(|v| v.parse().ok()).collect();
                if let [x, y, z] = w[..] {
                    decor_show(IVec3::new(x, y, z));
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
            // Удар киркой по блоку под прицелом (для проверок без рук).
            "hit" => {
                blow.write(super::breaking::Blow { tool: Some(crate::inventory::Tool::Pickaxe) });
            }
            // Режим постановки (для снимков): `build mode single|free`.
            c if c.starts_with("mode ") => {
                *mode = match c.trim_start_matches("mode ").trim() {
                    "free" => Mode::Free,
                    _ => Mode::Single,
                };
            }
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
    let all: Vec<Block> = Block::ALL.into_iter().filter(|b| super::furniture::look(*b).is_some_and(|l| !matches!(l, super::furniture::Look::Decor(_)))).collect();
    grid::with_mut(|g| {
        for x in -1..14 {
            for z in -1..7 {
                g.add(at + IVec3::new(x, -1, z), Part { block: Block::Meteor, mask: shapes::FULL, orient: 1 });
            }
        }
        for (k, block) in all.into_iter().enumerate() {
            let cell = at + IVec3::new((k % 7) as i32 * 2, 0, (k / 7) as i32 * 2);
            g.add(cell, Part { block, mask: shapes::FULL, orient: 0 });
        }
    });
}

/// Всё новое из Update 6.2 (этап 3) на каменной площадке 18 × 12, лицом к +Z: беседка на колоннах с арками
/// и черепичной крышей, соломенная крыша, мосты над провалом, блоки из минералов, пьедесталы, рамки, статуя.
pub(crate) fn decor_show(at: IVec3) {
    use crate::camp::ore::Mineral;
    let full = |block: Block, orient: u16| Part { block, mask: shapes::FULL, orient };
    let slope = |block: Block, rot: u16| Part { block, mask: super::slopes::mask(block.form(), rot as u8, false), orient: rot };
    grid::with_mut(|g| {
        let mut put = |x: i32, y: i32, z: i32, p: Part| {
            g.add(at + IVec3::new(x, y, z), p);
        };
        for x in 0..18 {
            for z in 0..12 {
                put(x, -1, z, full(Block::Meteor, 1));
            }
        }
        // Подъём на площадку с двух сторон.
        for x in 7..11 {
            put(x, -1, -1, Part { block: Block::StoneStairs, mask: shapes::stairs(2, false), orient: 2 });
            put(x, -1, 12, Part { block: Block::StoneStairs, mask: shapes::stairs(0, false), orient: 0 });
        }
        // Беседка: колонны по углам, между ними арки, сверху крыша с четырьмя углами и коньком.
        for (x, z, b) in [(0, 0, Block::StoneColumn), (3, 0, Block::StoneColumn), (0, 2, Block::BlackColumn), (3, 2, Block::MapleColumn)] {
            for y in 0..3 {
                put(x, y, z, full(b, 0));
            }
        }
        for (z, b) in [(0, Block::BlackArch), (2, Block::StoneArch)] {
            put(1, 2, z, slope(if z == 2 { Block::BrickArch } else { b }, 1));
            put(2, 2, z, slope(b, 3));
        }
        roof(&mut put, IVec3::new(0, 3, 0), [Block::TileRoof, Block::TileOuter, Block::TileRidge], &slope);
        // Соломенная крыша на земле: видно сверху; рядом внутренние углы обоих видов.
        roof(&mut put, IVec3::new(6, 0, 0), [Block::Roof, Block::ThatchOuter, Block::ThatchRidge], &slope);
        for (x, inner, straight) in [(11, Block::TileInner, Block::TileRoof), (14, Block::ThatchInner, Block::Roof)] {
            put(x, 0, 0, slope(inner, 0));
            put(x + 1, 0, 0, slope(straight, 0));
            put(x, 0, 1, slope(straight, 1));
        }
        // Минералы: сверху блоки, под ними плитка.
        for (k, g) in blocks::GEMS.into_iter().enumerate() {
            let x = 1 + k as i32 * 2;
            put(x, 0, 6, full(g.1, 1));
            put(x + 1, 0, 6, Part { block: g.2, mask: shapes::SLAB_LOW, orient: 1 });
        }
        // Подставки.
        for (k, b) in [Block::Pedestal, Block::Pedestal, Block::Pedestal, Block::NoobStatue].into_iter().enumerate() {
            put(1 + k as i32 * 2, 0, 9, full(b, 0));
        }
        for x in 10..14 {
            put(x, 0, 8, full(Block::Bricks, 1));
            put(x, 1, 8, full(Block::Bricks, 1));
        }
        for x in 10..13 {
            put(x, 1, 9, full(Block::Frame, 0));
        }
        // Мосты от края площадки в пустоту: деревянный с поворотом и каменный.
        for k in 0..5 {
            put(18 + k, 0, 2, full(Block::Bridge, 1));
            put(18 + k, 0, 8, full(Block::StoneBridge, 1));
        }
        for k in 0..3 {
            put(22, 0, 3 + k, full(Block::Bridge, 0));
        }
        // Второй ряд каменного начинается позже: у него с торца перила.
        for k in 2..5 {
            put(18 + k, 0, 9, full(Block::StoneBridge, 1));
        }
        let show = |g: &mut Grid, x: i32, y: i32, item: Item| g.show(at + IVec3::new(x, y, 9), Some(Stack::new(item, 1)));
        show(g, 1, 0, Item::Ore(Mineral::Ruby));
        show(g, 3, 0, Item::Noob);
        show(g, 5, 0, Item::Pickaxe);
        show(g, 10, 1, Item::Ore(Mineral::Emerald));
        show(g, 11, 1, Item::Pickaxe);
        show(g, 12, 1, Item::Bread);
    });
}

/// Крыша 4 × 3: четыре внешних угла, скаты и конёк над средним рядом (для снимков).
fn roof(put: &mut impl FnMut(i32, i32, i32, Part), at: IVec3, [straight, outer, ridge]: [Block; 3], slope: &impl Fn(Block, u16) -> Part) {
    let mut add = |x: i32, y: i32, z: i32, p: Part| put(at.x + x, at.y + y, at.z + z, p);
    // Высокая сторона — к середине: 0 — −Z, 1 — −X, 2 — +Z, 3 — +X; у угла — угол (−X −Z) и дальше по кругу.
    for k in 1..3 {
        add(k, 0, 0, slope(straight, 2));
        add(k, 0, 2, slope(straight, 0));
        add(k, 1, 1, slope(ridge, 0));
    }
    add(0, 0, 1, slope(straight, 3));
    add(3, 0, 1, slope(straight, 1));
    for (x, z, rot) in [(3, 2, 0), (3, 0, 1), (0, 0, 2), (0, 2, 3)] {
        add(x, 0, z, slope(outer, rot));
    }
}

/// Ряд гладких моделей этапа B (правки 2026-12-10) для снимков в мире патча: фонарь, дверь, люк,
/// слесарный стол и стекольная печь на каменном полу, через 3 клетки.
pub(crate) fn smooth_row(at: IVec3) {
    grid::with_mut(|g| {
        for x in -1..16 {
            for z in -1..3 {
                g.add(at + IVec3::new(x, -1, z), Part { block: Block::Meteor, mask: shapes::FULL, orient: 1 });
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

    /// Мост тянется вперёд по взгляду, даже если целиться в уже стоящий настил под ногами.
    #[test]
    fn bridge_grows_ahead_over_a_gap() {
        let mut g = Grid::default();
        let bridge = Part { block: Block::Bridge, mask: shapes::FULL, orient: 0 };
        g.add(IVec3::ZERO, bridge);
        let dir = Vec3::new(0.0, -0.9, -0.4).normalize();
        for k in 1..4 {
            let seen = look(&g, Vec3::new(0.5, 2.0, 0.9), dir, |_| false).unwrap();
            let (c, p) = aimed(&g, seen, Block::Bridge, dir, 0);
            assert_eq!(c, IVec3::NEG_Z * k);
            assert_eq!(check(&g, c, p, |_| false).0, Ok(()), "держится за соседа");
            assert!(g.add(c, p));
        }
    }

    /// Прицел на перила ставит деталь сбоку: вдоль моста — он шире и без перил посередине, поперёк (R) — ветка.
    #[test]
    fn bridge_widens_and_branches() {
        let seen = |g: &Grid| look(g, Vec3::new(0.5, 1.8, 0.5), Vec3::new(0.42, -1.2, 0.0).normalize(), |_| false).unwrap();
        for facing in [Vec3::NEG_Z, Vec3::X] {
            for (turns, axis) in [(0, 0), (1, 0), (2, 1)] {
                let mut g = Grid::default();
                for z in -1..2 {
                    g.add(IVec3::Z * z, Part { block: Block::Bridge, mask: shapes::FULL, orient: 0 });
                }
                let (c, p) = aimed(&g, seen(&g), Block::Bridge, facing, turns);
                assert_eq!((c, p.orient & 1), (IVec3::X, axis));
                assert!(g.add(c, p));
                let old = g.cell(IVec3::ZERO).unwrap().parts[0].orient;
                assert_eq!(crate::building::decor::rails(old), [true, false], "к новой детали перил нет");
                let new = g.cell(c).unwrap().parts[0].orient;
                let want = if axis == 0 { [false, true] } else { [true, true] };
                assert_eq!(crate::building::decor::rails(new), want);
            }
        }
    }

    /// Рамка висит лицом от стены и без стены не ставится.
    #[test]
    fn frame_needs_a_wall() {
        let mut g = Grid::default();
        g.add(IVec3::ZERO, Part { block: Block::Stone, mask: shapes::FULL, orient: 1 });
        for side in [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z] {
            let dir = -side.as_vec3();
            let seen = look(&g, Vec3::splat(0.5) + side.as_vec3() * 3.0, dir, |_| false).unwrap();
            let (c, p) = aimed(&g, seen, Block::Frame, dir, 0);
            assert_eq!((c, check(&g, c, p, |_| false).0), (side, Ok(())));
            let (lo, hi) = p.boxes()[0];
            assert!(((lo + hi) * 0.5 - 0.5).dot(side.as_vec3()) < -0.3, "прижата к стене");
        }
        // На верхней грани блока — стены позади нет.
        let seen = look(&g, Vec3::new(0.5, 3.0, 0.5), Vec3::NEG_Y, |_| false).unwrap();
        let (c, p) = aimed(&g, seen, Block::Frame, Vec3::new(0.0, -1.0, -0.1), 0);
        assert_eq!(check(&g, c, p, |_| false).0, Err(Why::NoWall));
    }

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
        assert!(hits_player(IVec3::new(0, 5, 0).as_vec3(), shapes::FULL, feet));
        assert!(hits_player(IVec3::new(0, 6, 0).as_vec3(), shapes::FULL, feet));
        assert!(!hits_player(IVec3::new(0, 4, 0).as_vec3(), shapes::FULL, feet), "под ногами можно");
        assert!(!hits_player(IVec3::new(0, 7, 0).as_vec3(), shapes::FULL, feet), "над головой можно");
        assert!(hits_player(IVec3::new(1, 5, 0).as_vec3(), shapes::FULL, Vec3::new(0.8, 5.0, 0.5)), "край тела");
        assert!(!hits_player(IVec3::new(0, 5, 0).as_vec3(), shapes::SLAB_LOW, feet + Vec3::Y * 0.5), "стою на месте плиты");
    }

    /// Куда встанет блок без сетки, глядя из `o` по `dir`.
    fn free_at(g: &Grid, o: Vec3, dir: Vec3, solid: impl Fn(Vec3) -> bool) -> Placing {
        let seen = look(g, o, dir.normalize(), solid).unwrap();
        free_aimed(g, seen, Block::Stone, dir, 0)
    }

    #[test]
    fn free_mode_sits_on_the_ground_and_snaps_to_blocks() {
        let g = Grid::default();
        // Ровная земля на 5,2: блок стоит на ней, по точке прицела, не по сетке.
        let Placing::Free(f) = free_at(&g, Vec3::new(0.3, 7.0, 0.3), Vec3::new(0.0, -1.0, 0.13), |p| p.y < 5.2) else { panic!() };
        let c = f.corner();
        assert!((c.y - 5.2).abs() < 0.03, "{c}");
        assert!((c.x + 0.2).abs() < 0.03, "по середине на прицеле: {c}");
        assert_eq!(check_free(&g, f, |p| p.y < 5.2).0, Ok(()));
        // В землю целиком — нельзя.
        assert_eq!(check_free(&g, f, |p| p.y < 7.0).0, Err(Why::Buried));
        // Грань блока по сетке — сразу по сетке рядом.
        let mut g = Grid::default();
        g.add(IVec3::new(3, 5, 0), part());
        assert_eq!(free_at(&g, Vec3::new(0.2, 5.6, 0.7), Vec3::X, |_| false), Placing::Cell(IVec3::new(2, 5, 0), part()));
        // Земля в 0,2 клетки от блока — прилипает по сетке.
        let near = free_at(&g, Vec3::new(2.4, 7.0, 0.4), Vec3::new(0.0, -1.0, 0.01), |p| p.y < 5.05);
        assert_eq!(near, Placing::Cell(IVec3::new(2, 5, 0), part()), "{near:?}");
        // Далеко от блоков — свободно.
        assert!(matches!(free_at(&g, Vec3::new(-3.4, 7.0, 0.4), Vec3::new(0.0, -1.0, 0.01), |p| p.y < 5.05), Placing::Free(_)));
    }

    #[test]
    fn free_blocks_stack_on_their_own_step() {
        let mut g = Grid::default();
        let first = grid::Free { at: IVec3::new(20, 64 * 5 + 13, 7), part: part() };
        assert!(g.add_free(first));
        // Сбоку по свободному блоку: вплотную, на его высоте и по его шагу.
        let Placing::Free(f) = free_at(&g, first.corner() + Vec3::new(3.0, 0.4, 0.6), Vec3::NEG_X, |_| false) else { panic!() };
        assert_eq!(f.at, first.at + IVec3::X * 64);
        assert!(g.add_free(f));
        // Сверху — ровно на нём.
        let Placing::Free(top) = free_at(&g, first.corner() + Vec3::new(0.6, 3.0, 0.3), Vec3::NEG_Y, |_| false) else { panic!() };
        assert_eq!(top.at, first.at + IVec3::Y * 64);
        // Внутрь уже стоящего — нельзя, ни свободным, ни в клетку.
        assert_eq!(check_free(&g, grid::Free { at: first.at + IVec3::splat(20), part: part() }, |_| false).0, Err(Why::Taken));
        assert_eq!(check(&g, grid::cell_of(first.corner() + 0.5), part(), |_| false).0, Err(Why::Taken));
    }

    #[test]
    fn modes_cycle_and_models_stay_on_the_grid() {
        assert_eq!(Mode::Single.next().next(), Mode::Single);
        assert_eq!(Mode::Free.for_block(Block::Stone), Mode::Free);
        for b in [Block::Door, Block::Pane, Block::Curved, Block::Lamp, Block::Locksmith] {
            assert_eq!(Mode::Free.for_block(b), Mode::Single, "{b:?}");
        }
    }
}
