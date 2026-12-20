//! Общий мир (docs/WORLD_SYNC.md, этапы A, B): раскопки, рубка, шахта, постройки, станции, сундуки.
//!
//! Устройство:
//! - Каждый игрок раз в `EVERY` сравнивает свой мир с тем, что уже ушло в сеть (`Synced`), и шлёт
//!   разницу (`wire::Change`): узлы рельефа (журнал `terrain::take_changed`), срубленное и маски
//!   глыб (`stream::nature_state`), шахту (новые записи `MineState::ops`, выбитые рудные камни),
//!   постройки из блоков (журнал действий `building::grid::Op`: поставить, снять, открыть дверь),
//!   станции `craft::Placed` (появилась, исчезла, поменялось содержимое сундука или камеры Облучателя;
//!   станция узнаётся по предмету и точке с точностью до сантиметра).
//! - Хост применяет присланное и рассылает остальным; гость, пока грузит мир хоста, копит присланное.
//! - Применённое сразу заносится в `Synced`, поэтому обратно в сеть не уходит. Шлётся итог (глубина,
//!   маска), а не удар: повтор и встречные правки безвредны.
//! - Начало (`start`) — когда свой мир открыт и шахта догрузилась: всё, что уже есть, считается
//!   разосланным (гостю оно пришло снимком, хост его и так видит).
//! - Добыча достаётся тому, кто бил: у других предмет просто исчезает из мира.
//!
//! Пока НЕ синхронизируется: подводные туннели и заброшенные шахты построек, скошенная трава и
//! стога, предметы, которые лопата сдвинула вместе с землёй, сами обвалы шахты (у каждого свои,
//! но засыпанное другим приходит как `Mine { fill: true }`).

use super::wire::Change;
use crate::building::grid::{self, Op, Part};
use crate::craft::{ChestStore, Placed, SpawnPlaced};
use crate::inventory::{CHEST_SLOTS, Item, Stack};
use crate::nature::{NatureEdits, Obstacles, Pieces, PlanIdx, Solid};
use crate::world::{GroundChanged, chunks_of_node, terrain};
use bevy::prelude::*;
use std::collections::{HashMap, HashSet};

/// Как часто искать изменения, с.
const EVERY: f64 = 0.1;
/// Больше изменений в одном сообщении не принимаем (защита от мусора).
pub const MAX_CHANGES: usize = 20_000;

/// Что уже разослано или пришло из сети.
#[derive(Resource, Default)]
pub struct Synced {
    ready: bool,
    gone: HashSet<u64>,
    masks: HashMap<u64, u32>,
    /// Сколько записей `MineState::ops` уже просмотрено.
    mine_seen: usize,
    /// Раскопки шахты от других: в `ops` они уже есть, слать их обратно не надо.
    mine_remote: Vec<(Vec3, f32, bool)>,
    ore_gone: HashSet<u32>,
    next: f64,
    /// Станции: ключ → содержимое.
    placed: HashMap<PlacedKey, Vec<(u8, String)>>,
    /// Станции от других, которые ещё ставятся (`SpawnPlaced` сработает в следующем кадре).
    spawning: HashSet<PlacedKey>,
    /// Скошенные стога и снятый фонарь лагеря.
    hay: HashSet<u8>,
    /// Постройки с выданными сундуками; содержимое бочек построек (`barrel_id` → клетки).
    stocked: HashSet<u32>,
    barrels: HashMap<String, Vec<(u8, String)>>,
    /// Остановка лифта, о которой все знают.
    lift: usize,
    /// Проигрыватели, костры, печи: что о них знают все.
    tables: HashMap<PlacedKey, (Option<u8>, bool)>,
    fires: HashMap<PlacedKey, (f32, Vec<(u8, String)>)>,
    ovens: HashMap<PlacedKey, bool>,
    /// Покос: сколько кругов в каждом чанке уже просмотрено; круги от других (обратно не слать).
    grass_seen: HashMap<IVec2, usize>,
    grass_remote: HashSet<[u32; 3]>,
    /// Пришло, пока свой мир ещё не готов.
    pending: Vec<Change>,
}

/// Свои раскопки в подводных туннелях и заброшенных шахтах (их пишут `seacave`/`oldmine`).
static CAVE_DIGS: std::sync::Mutex<Vec<(bool, Vec3)>> = std::sync::Mutex::new(Vec::new());

/// Имя бочки постройки в `Change::Store` вместо предмета: у обоих игроков она с одним ключом.
fn barrel_id(key: u64, cart: bool) -> String {
    format!("#{}{key}", if cart { "cart" } else { "barrel" })
}

fn barrel_key(item: &str) -> Option<(u64, bool)> {
    let s = item.strip_prefix('#')?;
    match s.strip_prefix("cart") {
        Some(k) => Some((k.parse().ok()?, true)),
        None => Some((s.strip_prefix("barrel")?.parse().ok()?, false)),
    }
}

fn slot_list(slots: &[Option<Stack>]) -> Vec<(u8, String)> {
    slots.iter().enumerate().filter_map(|(i, s)| Some((i as u8, crate::save::stack_text(s.as_ref()?)))).collect()
}

/// Бочки подгруженных построек сейчас; сломанная — пустая (вещи достались тому, кто сломал).
fn barrels_now(world: &mut World) -> HashMap<String, Vec<(u8, String)>> {
    let mut out: HashMap<String, Vec<(u8, String)>> = world
        .query::<(&crate::structures::props::Prop, &ChestStore)>()
        .iter(world)
        .filter_map(|(p, s)| Some((barrel_id(p.key, p.shared()?), slot_list(&s.0))))
        .collect();
    if let Some(broken) = world.get_resource::<crate::structures::props::BrokenProps>() {
        for id in world.resource::<Synced>().barrels.keys() {
            if barrel_key(id).is_some_and(|(k, _)| broken.0.contains(&k)) {
                out.insert(id.clone(), Vec::new());
            }
        }
    }
    out
}

fn stocked_now(world: &World) -> HashSet<u32> {
    world.get_resource::<crate::structures::Stocked>().map(|s| s.0.clone()).unwrap_or_default()
}

/// Своя раскопка в туннеле (`old` — заброшенная шахта): уйдёт другим со следующим `collect`.
pub fn note_cave_dig(old: bool, at: Vec3) {
    if let Ok(mut v) = CAVE_DIGS.lock() {
        v.push((old, at));
    }
}

/// Состояние проигрывателей, костров и печей.
type Stations = (HashMap<PlacedKey, (Option<u8>, bool)>, HashMap<PlacedKey, (f32, Vec<(u8, String)>)>, HashMap<PlacedKey, bool>);

fn stations_now(world: &mut World) -> Stations {
    let (mut tables, mut fires, mut ovens) = (HashMap::new(), HashMap::new(), HashMap::new());
    for (p, tf, t, c, f) in world
        .query::<(&Placed, &Transform, Option<&crate::records::Turntable>, Option<&crate::qol::campfire::Campfire>, Option<&crate::craft::Furnace>)>()
        .iter(world)
    {
        let key = placed_key(p.item.id(), tf.translation);
        if let Some(t) = t {
            tables.insert(key.clone(), (t.disc, t.playing()));
        }
        if let Some(c) = c {
            let slots = c.fire.slots.iter().enumerate().filter_map(|(i, s)| Some((i as u8, crate::save::stack_text(s.as_ref()?)))).collect();
            fires.insert(key.clone(), (c.fire.fuel, slots));
        }
        if let Some(f) = f {
            ovens.insert(key, !f.jobs.is_empty());
        }
    }
    (tables, fires, ovens)
}

fn hay_gone(world: &mut World) -> HashSet<u8> {
    let alive: Vec<u8> = world.query::<&crate::camp::Haystack>().iter(world).map(|h| h.k).collect();
    let lamp = world.query::<&crate::camp::CampLamp>().iter(world).next().is_some();
    (0..2u8).filter(|k| !alive.contains(k)).chain((!lamp).then_some(crate::camp::LAMP_GONE)).collect()
}

/// Станция узнаётся по предмету и точке (сантиметры).
type PlacedKey = (String, [i32; 3]);

fn placed_key(item: &str, at: Vec3) -> PlacedKey {
    (item.to_string(), (at * 100.0).round().as_ivec3().to_array())
}

/// Все станции сейчас: ключ → (точка, поворот, содержимое).
/// Станция сейчас: точка, поворот, содержимое.
type PlacedNow = (Vec3, f32, Vec<(u8, String)>);

fn placed_now(world: &mut World) -> HashMap<PlacedKey, PlacedNow> {
    let mut out = HashMap::new();
    for (p, tf, store, chamber) in world
        .query::<(&Placed, &Transform, Option<&ChestStore>, Option<&crate::irradiator::Chamber>)>()
        .iter(world)
    {
        let slots = store.map(|s| &s.0[..]).or(chamber.map(|c| &c.slots[..])).unwrap_or(&[]);
        let list = slots.iter().enumerate().filter_map(|(i, s)| Some((i as u8, crate::save::stack_text(s.as_ref()?)))).collect();
        let yaw = crate::craft::saved_yaw(p.item, tf.rotation);
        out.insert(placed_key(p.item.id(), tf.translation), (tf.translation, yaw, list));
    }
    out
}

fn slots_from(list: &[(u8, String)]) -> [Option<Stack>; CHEST_SLOTS] {
    let mut slots = [None; CHEST_SLOTS];
    for (i, text) in list {
        if let Some(slot) = slots.get_mut(*i as usize) {
            *slot = crate::save::stack_from(&text.split_whitespace().collect::<Vec<_>>());
        }
    }
    slots
}

fn op_change(op: Op) -> Change {
    match op {
        Op::Add(c, p) => Change::Build { op: 0, cell: c.to_array(), block: p.block.id().into(), mask: p.mask, orient: p.orient },
        Op::Remove(c, o) => Change::Build { op: 1, cell: c.to_array(), block: String::new(), mask: o, orient: 0 },
        Op::Toggle(c) => Change::Build { op: 2, cell: c.to_array(), block: String::new(), mask: 0, orient: 0 },
        // Свободный блок: вместо клетки — угол в 1/`grid::FREE` клетки.
        Op::AddFree(f) => Change::Build { op: 3, cell: f.at.to_array(), block: f.part.block.id().into(), mask: f.part.mask, orient: f.part.orient },
        Op::RemoveFree(at) => Change::Build { op: 4, cell: at.to_array(), block: String::new(), mask: 0, orient: 0 },
        // Предмет на подставке: вместо вида блока — стопка строкой, пусто — забрали.
        Op::Show(c, s) => Change::Build { op: 5, cell: c.to_array(), block: s.map_or(String::new(), |s| crate::save::stack_text(&s)), mask: 0, orient: 0 },
    }
}

fn change_op(op: u8, cell: [i32; 3], block: &str, mask: u8, orient: u16) -> Option<Op> {
    let c = IVec3::from(cell);
    match op {
        0 => Some(Op::Add(c, Part { block: crate::building::blocks::Block::from_id(block)?, mask, orient })),
        1 if mask < 8 => Some(Op::Remove(c, mask)),
        2 => Some(Op::Toggle(c)),
        3 => Some(Op::AddFree(grid::Free { at: c, part: Part { block: crate::building::blocks::Block::from_id(block)?, mask, orient } })),
        4 => Some(Op::RemoveFree(c)),
        5 if block.is_empty() => Some(Op::Show(c, None)),
        5 => Some(Op::Show(c, Some(stack_of(block)?))),
        _ => None,
    }
}

/// Сеть выключена или сменился мир: всё забыть.
pub fn reset(world: &mut World) {
    *world.resource_mut::<Synced>() = Synced::default();
    terrain::track_changes(false);
    grid::with_mut(|g| g.log = None);
}

/// Свой мир открыт и догружен (шахта применила сохранение).
fn world_ready(world: &World) -> bool {
    matches!(*world.resource::<crate::menu::Screen>(), crate::menu::Screen::Playing | crate::menu::Screen::Pause)
        && world.get_resource::<crate::camp::underground::PendingMine>().is_none()
}

fn start(world: &mut World) {
    terrain::track_changes(true);
    grid::with_mut(|g| g.log = Some(Vec::new()));
    let placed = placed_now(world).into_iter().map(|(k, (_, _, list))| (k, list)).collect();
    let hay = hay_gone(world);
    let lift = world.resource::<crate::camp::Ride>().stop;
    let (stocked, barrels) = (stocked_now(world), barrels_now(world));
    let (tables, fires, ovens) = stations_now(world);
    let grass_seen = world.resource::<crate::nature::GrassCuts>().0.iter().map(|(k, v)| (*k, v.len())).collect();
    if let Ok(mut v) = CAVE_DIGS.lock() {
        v.clear();
    }
    crate::farm::synced(world);
    crate::farm::trees::synced(world);
    let (gone, masks) = crate::world::stream::nature_state(world);
    let mine = crate::camp::underground::snapshot(world);
    let pending = {
        let mut s = world.resource_mut::<Synced>();
        s.ready = true;
        s.gone = gone.into_iter().collect();
        s.masks = masks.into_iter().collect();
        s.mine_seen = mine.ops.len();
        s.mine_remote.clear();
        s.ore_gone = mine.ore_gone.into_iter().collect();
        s.placed = placed;
        s.spawning.clear();
        s.hay = hay;
        s.stocked = stocked;
        s.barrels = barrels;
        s.lift = lift;
        s.tables = tables;
        s.fires = fires;
        s.ovens = ovens;
        s.grass_seen = grass_seen;
        s.grass_remote.clear();
        std::mem::take(&mut s.pending)
    };
    if !pending.is_empty() {
        apply(world, pending);
    }
}

/// Свои изменения с прошлого раза (пусто, если ещё рано или мир не готов).
pub fn collect(world: &mut World, now: f64) -> Vec<Change> {
    if !world.resource::<Synced>().ready {
        if world_ready(world) {
            start(world);
        }
        return Vec::new();
    }
    {
        let mut s = world.resource_mut::<Synced>();
        if now < s.next {
            return Vec::new();
        }
        s.next = now + EVERY;
    }
    let mut out: Vec<Change> = terrain::take_changed()
        .into_iter()
        .map(|(x, z, depth, shaped)| Change::Ground { x, z, depth, shaped })
        .collect();
    let ops = grid::with_mut(|g| g.log.as_mut().map(std::mem::take)).flatten().unwrap_or_default();
    out.extend(ops.into_iter().map(op_change));
    let (gone, masks) = crate::world::stream::nature_state(world);
    let mine = crate::camp::underground::snapshot(world);
    let placed = placed_now(world);
    let hay = hay_gone(world);
    let lift = world.resource::<crate::camp::Ride>().stop;
    let (stocked, barrels) = (stocked_now(world), barrels_now(world));
    let (tables, fires, ovens) = stations_now(world);
    let cuts: Vec<(IVec2, usize, Vec<Vec3>)> = {
        let seen = &world.resource::<Synced>().grass_seen;
        world
            .resource::<crate::nature::GrassCuts>()
            .0
            .iter()
            .filter(|(k, v)| v.len() > seen.get(*k).copied().unwrap_or(0))
            .map(|(k, v)| (*k, v.len(), v[seen.get(k).copied().unwrap_or(0)..].to_vec()))
            .collect()
    };
    let caves = CAVE_DIGS.lock().map(|mut v| std::mem::take(&mut *v)).unwrap_or_default();
    out.extend(caves.into_iter().map(|(old, at)| Change::Cave { old, at: at.to_array() }));
    out.extend(crate::farm::collect(world));
    out.extend(crate::farm::trees::collect(world));
    out.extend(crate::bucket::collect(world));
    out.extend(crate::structures::holo::take_outbox().into_iter().map(|(id, text)| Change::HoloText { id, text }));
    let mut s = world.resource_mut::<Synced>();
    let s = &mut *s;
    for k in hay {
        if s.hay.insert(k) {
            out.push(Change::Hay(k));
        }
    }
    for id in stocked {
        if s.stocked.insert(id) {
            out.push(Change::Stocked(id));
        }
    }
    for (id, list) in barrels {
        // Первый раз видим — лут одинаковый у всех (от зерна мира), слать нечего.
        if let Some(old) = s.barrels.get(&id)
            && *old != list
        {
            out.push(Change::Store { item: id.clone(), at: [0.0; 3], slots: slot_diff(old, &list) });
        }
        s.barrels.insert(id, list);
    }
    if s.lift != lift {
        s.lift = lift;
        out.push(Change::Lift(lift as u8));
    }
    let at_of = |k: &PlacedKey| (IVec3::from(k.1).as_vec3() / 100.0).to_array();
    for (k, st) in tables {
        if s.tables.insert(k.clone(), st) != Some(st) {
            out.push(Change::Table { at: at_of(&k), disc: st.0, play: st.1 });
        }
    }
    for (k, (fuel, slots)) in fires {
        // Топливо горит у всех одинаково: слать, только когда подкинули дров или поменялась решётка.
        let send = s.fires.get(&k).is_none_or(|(f, sl)| fuel > f + 1.0 || *sl != slots);
        if send {
            out.push(Change::Fire { at: at_of(&k), fuel, slots: slots.clone() });
        }
        s.fires.insert(k, (fuel, slots));
    }
    let mut fresh_cuts: Vec<[u32; 3]> = Vec::new();
    for (k, n, list) in cuts {
        s.grass_seen.insert(k, n);
        for c in list {
            let bits = c.to_array().map(f32::to_bits);
            // Круг, задевший несколько чанков, лежит в каждом: слать один раз.
            if !s.grass_remote.contains(&bits) && !fresh_cuts.contains(&bits) {
                fresh_cuts.push(bits);
                out.push(Change::Grass(c.to_array()));
            }
        }
    }
    for (k, lit) in ovens {
        if s.ovens.insert(k.clone(), lit) != Some(lit) {
            out.push(Change::Oven { at: at_of(&k), lit });
        }
    }
    for (k, (at, yaw, list)) in &placed {
        s.spawning.remove(k);
        match s.placed.get(k) {
            None => out.push(Change::Place { item: k.0.clone(), at: at.to_array(), yaw: *yaw, store: list.clone() }),
            Some(old) if old != list => {
                let slots = slot_diff(old, list);
                if !slots.is_empty() {
                    out.push(Change::Store { item: k.0.clone(), at: at.to_array(), slots });
                }
            }
            Some(_) => {}
        }
    }
    let gone_placed: Vec<PlacedKey> = s.placed.keys().filter(|k| !placed.contains_key(*k) && !s.spawning.contains(*k)).cloned().collect();
    for k in gone_placed {
        s.placed.remove(&k);
        let at = IVec3::from(k.1).as_vec3() / 100.0;
        out.push(Change::Unplace { item: k.0, at: at.to_array() });
    }
    for (k, (_, _, list)) in placed {
        s.placed.insert(k, list);
    }
    for k in gone {
        if s.gone.insert(k) {
            s.masks.remove(&k);
            out.push(Change::Gone(k));
        }
    }
    for (k, m) in masks {
        if s.masks.insert(k, m) != Some(m) {
            out.push(Change::Mask(k, m));
        }
    }
    for &(at, r, fill) in mine.ops.iter().skip(s.mine_seen) {
        if let Some(i) = s.mine_remote.iter().position(|o| *o == (at, r, fill)) {
            s.mine_remote.swap_remove(i);
        } else {
            out.push(Change::Mine { at: at.to_array(), r, fill });
        }
    }
    s.mine_seen = mine.ops.len();
    for i in mine.ore_gone {
        if s.ore_gone.insert(i) {
            out.push(Change::Ore(i));
        }
    }
    out
}

/// Пришедшее из сети годится: числа конечные, размеры разумные.
pub fn changes_ok(list: &[Change]) -> bool {
    list.len() <= MAX_CHANGES
        && list.iter().all(|c| match c {
            Change::Ground { depth, .. } => depth.is_finite(),
            Change::Mine { at, r, .. } => at.iter().all(|v| v.is_finite()) && r.is_finite() && r.abs() < 10.0,
            Change::Place { at, yaw, store, .. } => at.iter().all(|v| v.is_finite()) && yaw.is_finite() && store.len() <= CHEST_SLOTS,
            Change::Unplace { at, .. } => at.iter().all(|v| v.is_finite()),
            Change::Store { at, slots, .. } => at.iter().all(|v| v.is_finite()) && slots.len() <= CHEST_SLOTS && slots.iter().all(|s| (s.0 as usize) < CHEST_SLOTS),
            Change::StoreUndo { at, slot, .. } => at.iter().all(|v| v.is_finite()) && (*slot as usize) < CHEST_SLOTS,
            Change::Cave { at, .. } => at.iter().all(|v| v.is_finite()),
            Change::Table { at, .. } | Change::Oven { at, .. } => at.iter().all(|v| v.is_finite()),
            Change::Fire { at, fuel, slots } => at.iter().all(|v| v.is_finite()) && fuel.is_finite() && slots.len() <= crate::inventory::FIRE_SLOTS,
            Change::Grass(c) => c.iter().all(|v| v.is_finite()) && c[2] > 0.0 && c[2] < 20.0,
            Change::Plot { state, .. } => state.as_ref().is_none_or(|s| s.1.is_finite()),
            Change::Tree { state, .. } => state.is_none_or(|s| s.1.is_finite()),
            Change::FarmAsk { .. } | Change::TreeAsk { .. } | Change::HamTake { .. } => true,
            Change::HamPut { at, .. } | Change::Cloud { at } => at.iter().all(|v| v.is_finite()),
            Change::FarmGive { items, .. } => items.len() <= 4,
            Change::HoloText { text, .. } => crate::structures::holo::text_ok(text),
            Change::Build { .. } | Change::Hay(_) | Change::Lift(_) | Change::Stocked(_) => true,
            Change::Gone(_) | Change::Mask(..) | Change::Ore(_) => true,
        })
}

/// Изменения другого игрока: применить у себя (а если свой мир ещё грузится — отложить).
pub fn apply(world: &mut World, list: Vec<Change>) {
    if !world.resource::<Synced>().ready {
        world.resource_mut::<Synced>().pending.extend(list);
        return;
    }
    let (mut chunks, mut grass): (Vec<IVec2>, Vec<IVec2>) = (Vec::new(), Vec::new());
    for c in list {
        match c {
            Change::Ground { x, z, depth, shaped } => {
                terrain::put_node(x, z, depth, shaped);
                chunks_of_node(x, z, &mut chunks);
            }
            Change::Gone(k) => {
                {
                    let mut s = world.resource_mut::<Synced>();
                    s.gone.insert(k);
                    s.masks.remove(&k);
                }
                remove_planted(world, k);
            }
            Change::Mask(k, m) => {
                world.resource_mut::<Synced>().masks.insert(k, m);
                set_mask(world, k, m);
            }
            Change::Mine { at, r, fill } => {
                let at = Vec3::from(at);
                world.resource_mut::<Synced>().mine_remote.push((at, r, fill));
                crate::camp::underground::remote_op(world, at, r, fill);
            }
            Change::Ore(i) => {
                world.resource_mut::<Synced>().ore_gone.insert(i);
                crate::camp::underground::remote_ore_gone(world, i);
            }
            Change::Build { op, cell, block, mask, orient } => {
                if let Some(op) = change_op(op, cell, &block, mask, orient) {
                    grid::with_mut(|g| g.replay(op));
                    // Трава и цветы под чужим блоком: у того, кто строил, их убирает `BuildSound`.
                    if matches!(op, Op::Add(..) | Op::Remove(..) | Op::AddFree(_) | Op::RemoveFree(_)) {
                        let k = if matches!(op, Op::AddFree(_) | Op::RemoveFree(_)) { grid::CELL / grid::FREE as f32 } else { grid::CELL };
                        let at = IVec3::from(cell).as_vec3() * k;
                        for d in [Vec3::ZERO, Vec3::new(grid::CELL, 0.0, 0.0), Vec3::new(0.0, 0.0, grid::CELL), Vec3::new(grid::CELL, 0.0, grid::CELL)] {
                            let c = crate::nature::grass_chunk_of(at + d);
                            if !grass.contains(&c) {
                                grass.push(c);
                            }
                        }
                    }
                }
            }
            Change::Place { item, at, yaw, store } => place(world, &item, Vec3::from(at), yaw, store),
            Change::Unplace { item, at } => unplace(world, &item, Vec3::from(at)),
            Change::Store { item, at, slots } => {
                for (i, _, after) in slots {
                    set_slot(world, &item, Vec3::from(at), i, after);
                }
            }
            Change::StoreUndo { item, at, slot, was, tried, now } => {
                set_slot(world, &item, Vec3::from(at), slot, now);
                if let Some(st) = was.as_deref().and_then(stack_of) {
                    take_back(world, st);
                }
                if let Some(st) = tried.as_deref().and_then(stack_of) {
                    give_back(world, st);
                }
                world.resource_mut::<crate::inventory::Notice>().0 = Some("Кто-то успел раньше".into());
            }
            Change::Cave { old: false, at } => {
                world.write_message(crate::seacave::SeaDig { at: Vec3::from(at), dir: Vec3::ZERO, lucky: false, remote: true });
            }
            Change::Cave { old: true, at } => {
                world.write_message(crate::camp::oldmine::OldDig { at: Vec3::from(at), dir: Vec3::ZERO, lucky: false, remote: true });
            }
            Change::Hay(k) => {
                world.resource_mut::<Synced>().hay.insert(k);
                crate::camp::remove_haystacks(world, &[k]);
            }
            Change::Table { at, disc, play } => {
                let at = Vec3::from(at);
                let key = placed_key(Item::RecordPlayer.id(), at);
                world.resource_mut::<Synced>().tables.insert(key.clone(), (disc, play));
                if let Some(e) = find_placed(world, &key) {
                    crate::records::remote_state(world, e, disc, play);
                }
            }
            Change::Fire { at, fuel, slots } => set_fire(world, Vec3::from(at), fuel, slots),
            Change::Grass(c) => cut_grass(world, Vec3::from(c)),
            Change::Plot { cell, state } => crate::farm::remote_plot(world, cell, state),
            Change::FarmGive { cell, items, note } => crate::farm::remote_give(world, cell, &items, &note),
            // Просьбы выполняет только хост (`apply_from_guest`).
            Change::FarmAsk { .. } | Change::TreeAsk { .. } | Change::HamTake { .. } | Change::HamPut { .. } => {}
            Change::Tree { cell, state } => crate::farm::trees::remote(world, cell, state),
            Change::Cloud { at } => {
                world.write_message(crate::bucket::PutCloud(Vec3::from(at)));
            }
            Change::Oven { at, lit } => {
                let key = placed_key(Item::Furnace.id(), Vec3::from(at));
                world.resource_mut::<Synced>().ovens.insert(key.clone(), lit);
                if let Some(e) = find_placed(world, &key)
                    && let Some(mut f) = world.get_mut::<crate::craft::Furnace>(e)
                {
                    f.remote_lit = lit;
                }
            }
            Change::HoloText { id, text } => {
                if let Some(mut t) = world.get_resource_mut::<crate::structures::holo::Texts>() {
                    t.0.insert(id, text);
                }
            }
            Change::Stocked(id) => {
                world.resource_mut::<Synced>().stocked.insert(id);
                if let Some(mut s) = world.get_resource_mut::<crate::structures::Stocked>() {
                    s.0.insert(id);
                }
            }
            Change::Lift(stop) => {
                world.resource_mut::<Synced>().lift = stop as usize;
                crate::camp::remote_lift(world, stop as usize);
            }
        }
    }
    if !grass.is_empty() {
        world.write_message(crate::nature::RegrowGrass(grass));
    }
    if !chunks.is_empty() {
        chunks.sort_by_key(|c| (c.x, c.y));
        chunks.dedup();
        world.write_message(GroundChanged(chunks));
    }
}

/// Покос другого игрока: тот же круг в задетых чанках (трава достаётся ему), трава пересобирается.
fn cut_grass(world: &mut World, c: Vec3) {
    let (at, r) = (c.xy(), c.z);
    let size = crate::world::CHUNK as f32;
    let a = ((at - Vec2::splat(r)) / size).floor().as_ivec2();
    let b = ((at + Vec2::splat(r)) / size).floor().as_ivec2();
    let mut chunks = Vec::new();
    {
        let mut cuts = world.resource_mut::<crate::nature::GrassCuts>();
        for y in a.y..=b.y {
            for x in a.x..=b.x {
                let ch = IVec2::new(x, y);
                cuts.0.entry(ch).or_default().push(c);
                chunks.push(ch);
            }
        }
    }
    {
        let mut s = world.resource_mut::<Synced>();
        s.grass_remote.insert(c.to_array().map(f32::to_bits));
    }
    world.write_message(crate::nature::RegrowGrass(chunks));
}

/// Костёр от другого игрока: топливо и решётка (и в открытом окне костра).
fn set_fire(world: &mut World, at: Vec3, fuel: f32, list: Vec<(u8, String)>) {
    let key = placed_key(Item::Campfire.id(), at);
    world.resource_mut::<Synced>().fires.insert(key.clone(), (fuel, list.clone()));
    let Some(e) = find_placed(world, &key) else {
        return;
    };
    let mut slots = [None; crate::inventory::FIRE_SLOTS];
    for (i, text) in &list {
        if let Some(slot) = slots.get_mut(*i as usize) {
            *slot = stack_of(text);
        }
    }
    if let Some(mut c) = world.get_mut::<crate::qol::campfire::Campfire>(e) {
        c.fire.fuel = fuel;
        c.fire.set_slots(&slots);
    }
    let mut view = world.resource_mut::<crate::inventory::ChestView>();
    if view.fire_open == Some(e) {
        view.fire = slots;
        view.fire_fuel = fuel;
    }
}

/// Сущность станции по ключу.
fn find_placed(world: &mut World, key: &PlacedKey) -> Option<Entity> {
    world.query::<(Entity, &Placed, &Transform)>().iter(world).find(|(_, p, tf)| placed_key(p.item.id(), tf.translation) == *key).map(|(e, ..)| e)
}

fn place(world: &mut World, item: &str, at: Vec3, yaw: f32, list: Vec<(u8, String)>) {
    let Some(it) = Item::from_id(item) else {
        return;
    };
    let key = placed_key(item, at);
    {
        let mut s = world.resource_mut::<Synced>();
        s.placed.insert(key.clone(), list.clone());
    }
    if find_placed(world, &key).is_some() {
        return;
    }
    world.resource_mut::<Synced>().spawning.insert(key);
    let store = matches!(it, Item::Chest | Item::RecordPlayer | Item::Irradiator | Item::Projector).then(|| slots_from(&list));
    world.write_message(SpawnPlaced { item: it, at, yaw, store });
}

fn unplace(world: &mut World, item: &str, at: Vec3) {
    let key = placed_key(item, at);
    {
        let mut s = world.resource_mut::<Synced>();
        s.placed.remove(&key);
        s.spawning.remove(&key);
    }
    let Some(e) = find_placed(world, &key) else {
        return;
    };
    if let Some((ob, xz)) = world.get::<Placed>(e).map(|p| p.obstacle()).zip(world.get::<Transform>(e).map(|t| t.translation.xz())) {
        world.resource_mut::<Obstacles>().remove(ob, xz);
    }
    world.despawn(e);
}

/// Клетки, которые поменялись: клетка, что было, что стало.
fn slot_diff(old: &[(u8, String)], new: &[(u8, String)]) -> Vec<(u8, Option<String>, Option<String>)> {
    let get = |l: &[(u8, String)], i: u8| l.iter().find(|s| s.0 == i).map(|s| s.1.clone());
    (0..CHEST_SLOTS as u8)
        .filter_map(|i| {
            let (a, b) = (get(old, i), get(new, i));
            (a != b).then_some((i, a, b))
        })
        .collect()
}

fn stack_of(text: &str) -> Option<Stack> {
    crate::save::stack_from(&text.split_whitespace().collect::<Vec<_>>())
}

/// Клетка сундука сейчас: из открытого окна, если сундук открыт у этого игрока (окно каждый кадр
/// пишется в сундук, `craft::chest_sync`), иначе из самого сундука.
/// Бочка постройки `key`: её сущность, если постройка подгружена.
fn find_barrel(world: &mut World, key: u64) -> Option<Entity> {
    world.query::<(Entity, &crate::structures::props::Prop)>().iter(world).find(|(_, p)| p.key == key).map(|(e, _)| e)
}

/// Положить в клетку бочки: в общий список, в саму бочку и в открытое окно.
fn set_barrel(world: &mut World, item: &str, (key, cart): (u64, bool), i: usize, st: Option<Stack>) {
    let Some(mut stores) = world.get_resource_mut::<crate::structures::props::BarrelStores>() else { return };
    let mut slots = crate::structures::props::shared_store(&mut stores, key, cart);
    let Some(slot) = slots.get_mut(i) else { return };
    *slot = st;
    stores.0.insert(key, slots);
    world.resource_mut::<Synced>().barrels.insert(item.to_string(), slot_list(&slots));
    let Some(e) = find_barrel(world, key) else { return };
    let mut view = world.resource_mut::<crate::inventory::ChestView>();
    if view.open == Some(e)
        && let Some(slot) = view.slots.get_mut(i)
    {
        *slot = st;
    }
    if let Some(mut store) = world.get_mut::<ChestStore>(e) {
        store.0[i] = st;
    }
}

fn slot_now(world: &mut World, e: Entity, i: u8) -> Option<Stack> {
    let i = i as usize;
    let view = world.resource::<crate::inventory::ChestView>();
    if view.open == Some(e) {
        return view.slots.get(i).copied().flatten();
    }
    if let Some(st) = world.get::<ChestStore>(e) {
        return st.0.get(i).copied().flatten();
    }
    world.get::<crate::irradiator::Chamber>(e).and_then(|c| c.slots.get(i).copied().flatten())
}

/// Положить в клетку сундука (и в окно, если он открыт) и запомнить как известное всем.
fn set_slot(world: &mut World, item: &str, at: Vec3, i: u8, text: Option<String>) {
    if let Some(b) = barrel_key(item) {
        set_barrel(world, item, b, i as usize, text.as_deref().and_then(stack_of));
        return;
    }
    let key = placed_key(item, at);
    {
        let mut s = world.resource_mut::<Synced>();
        let list = s.placed.entry(key.clone()).or_default();
        list.retain(|x| x.0 != i);
        if let Some(t) = &text {
            list.push((i, t.clone()));
            list.sort_by_key(|x| x.0);
        }
    }
    let Some(e) = find_placed(world, &key) else {
        return;
    };
    let st = text.as_deref().and_then(stack_of);
    let k = i as usize;
    {
        let mut view = world.resource_mut::<crate::inventory::ChestView>();
        if view.open == Some(e)
            && let Some(slot) = view.slots.get_mut(k)
        {
            *slot = st;
        }
    }
    if let Some(mut store) = world.get_mut::<ChestStore>(e)
        && let Some(slot) = store.0.get_mut(k)
    {
        *slot = st;
    }
    if let Some(mut ch) = world.get_mut::<crate::irradiator::Chamber>(e)
        && let Some(slot) = ch.slots.get_mut(k)
    {
        *slot = st;
    }
}

/// Хост: клетка гостя принимается, только если у хоста в ней то же, что было у гостя.
fn store_ok(world: &mut World, item: &str, at: Vec3, i: u8, before: &Option<String>) -> Result<(), Option<String>> {
    let now = if let Some((key, cart)) = barrel_key(item) {
        match find_barrel(world, key) {
            Some(e) => slot_now(world, e, i),
            // Хост там ещё не был: лут считается от зерна мира, тот же, что увидел гость.
            None => match world.get_resource_mut::<crate::structures::props::BarrelStores>() {
                Some(mut s) => crate::structures::props::shared_store(&mut s, key, cart).get(i as usize).copied().flatten(),
                None => return Ok(()),
            },
        }
    } else {
        let Some(e) = find_placed(world, &placed_key(item, at)) else {
            // Сундука у хоста нет (его сломали): взять из него нечего, иначе вещи раздваивались бы.
            return if before.is_some() && !world.resource::<Synced>().spawning.contains(&placed_key(item, at)) { Err(None) } else { Ok(()) };
        };
        slot_now(world, e, i)
    };
    let was = before.as_deref().and_then(stack_of);
    if now == was { Ok(()) } else { Err(now.as_ref().map(crate::save::stack_text)) }
}

/// Хост: изменения гостя. Возвращает, что применено (разослать остальным), и отказы (вернуть гостю).
pub fn apply_from_guest(world: &mut World, list: Vec<Change>) -> (Vec<Change>, Vec<Change>) {
    if !world.resource::<Synced>().ready {
        apply(world, list.clone());
        return (list, Vec::new());
    }
    let mut pass = Vec::new();
    let mut back = Vec::new();
    for c in list {
        // Грядки: гость только просит, состояние клетки разойдётся через `farm::collect`.
        if let Change::FarmAsk { cell, act, crop, extra } = &c {
            back.extend(crate::farm::host_ask(world, *cell, *act, crop, *extra));
            continue;
        }
        if let Change::TreeAsk { cell, act, maple } = c {
            back.extend(crate::farm::trees::host_ask(world, cell, act, maple));
            continue;
        }
        if matches!(c, Change::Plot { .. } | Change::Tree { .. } | Change::FarmGive { .. }) || crate::bucket::host_ask(world, &c) {
            continue;
        }
        // Лифт у хоста уже едет в другое место: гость получает его остановку, иначе клетки разошлись бы.
        if let Change::Lift(stop) = c
            && let Some(mine) = crate::camp::lift_busy(world).filter(|m| *m != stop as usize)
        {
            back.push(Change::Lift(mine as u8));
            continue;
        }
        let Change::Store { item, at, slots } = c else {
            pass.push(c);
            continue;
        };
        let p = Vec3::from(at);
        let mut ok = Vec::new();
        for (i, before, after) in slots {
            match store_ok(world, &item, p, i, &before) {
                Ok(()) => ok.push((i, before, after)),
                Err(now) => back.push(Change::StoreUndo { item: item.clone(), at, slot: i, was: before, tried: after, now }),
            }
        }
        if !ok.is_empty() {
            pass.push(Change::Store { item, at, slots: ok });
        }
    }
    apply(world, pass.clone());
    (pass, back)
}

/// Отказ хоста: взятое из сундука убрать (из курсора, потом из сумки).
fn take_back(world: &mut World, st: Stack) {
    let mut left = st.count;
    {
        let mut ui = world.resource_mut::<crate::inventory::InventoryUi>();
        if let Some(c) = ui.cursor.as_mut()
            && c.same(&st)
        {
            let n = c.count.min(left);
            c.count -= n;
            left -= n;
            if c.count == 0 {
                ui.cursor = None;
            }
        }
    }
    let mut inv = world.resource_mut::<crate::inventory::Inventory>();
    let inv = &mut *inv;
    for slot in inv.slots.iter_mut().chain(std::iter::once(&mut inv.off)) {
        if left == 0 {
            break;
        }
        if let Some(s) = slot.as_mut()
            && s.same(&st)
        {
            let n = s.count.min(left);
            s.count -= n;
            left -= n;
            if s.count == 0 {
                *slot = None;
            }
        }
    }
}

/// Отказ хоста: положенное в сундук вернуть в сумку (не влезло — под ноги).
fn give_back(world: &mut World, st: Stack) {
    let left = world.resource_mut::<crate::inventory::Inventory>().add_stack(st);
    if left > 0 {
        world.write_message(crate::inventory::DropItem { stack: Stack { count: left, ..st }, at: None, calm: true });
    }
}

/// Срублено другим: убрать дерево (камень, куст), если оно стоит, и запомнить для выгруженных чанков.
fn remove_planted(world: &mut World, key: u64) {
    let hit: Vec<(Entity, Option<u32>, Vec2)> = world
        .query::<(Entity, &PlanIdx, Option<&Solid>, &Transform)>()
        .iter(world)
        .filter(|(_, i, _, _)| i.0 == key)
        .map(|(e, _, sd, tf)| (e, sd.and_then(|s| s.obstacle), tf.translation.xz()))
        .collect();
    if hit.is_empty() {
        let mut edits = world.resource_mut::<NatureEdits>();
        edits.removed.insert(key);
        edits.masks.remove(&key);
    }
    for (e, obstacle, at) in hit {
        if let Some(id) = obstacle {
            world.resource_mut::<Obstacles>().remove(id, at);
        }
        if let Ok(ent) = world.get_entity_mut(e) {
            ent.despawn();
        }
    }
}

/// Глыба, от которой другой отбил куски: та же маска (меш и препятствия пересоберёт `sync_pieces`).
fn set_mask(world: &mut World, key: u64, mask: u32) {
    let mut found = false;
    for (i, mut sd, mut pc) in world.query::<(&PlanIdx, &mut Solid, &mut Pieces)>().iter_mut(world) {
        if i.0 != key {
            continue;
        }
        found = true;
        // Били оба: остаётся то, что уцелело у обоих (разница уйдёт другим своим `collect`).
        let both = pc.mask & mask;
        if both != 0 && pc.mask != both {
            pc.mask = both;
            // Запас не больше, чем осталось глыб: следующий свой удар отбивает дальше, а не с начала.
            sd.hp = sd.hp.min(pc.groups() as f32 * pc.each);
        }
    }
    if !found {
        world.resource_mut::<NatureEdits>().masks.insert(key, mask);
    }
}

/// Проверка без рук: `DREAMORE_NET_EDIT=<сек>` — через столько секунд после начала синхронизации
/// выкопать ямку в стороне от беседки (там копать нельзя) и убрать ближайшее дерево или камень (как будто срубили).
pub fn test_edit(world: &mut World, now: f64) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static DONE: AtomicBool = AtomicBool::new(false);
    static STARTED: std::sync::Mutex<Option<f64>> = std::sync::Mutex::new(None);
    let Some(after) = std::env::var("DREAMORE_NET_EDIT").ok().and_then(|s| s.parse::<f64>().ok()) else {
        return;
    };
    static LIT: AtomicBool = AtomicBool::new(false);
    if !world.resource::<Synced>().ready {
        return;
    }
    let Ok(mut started) = STARTED.lock() else {
        return;
    };
    let t0 = *started.get_or_insert(now);
    if now - t0 < after {
        return;
    }
    // Через 5 с после построек: разжечь свой костёр и поставить пластинку на свой проигрыватель.
    if DONE.load(Ordering::Relaxed) {
        if !LIT.load(Ordering::Relaxed) && now - t0 > after + 5.0 {
            LIT.store(true, Ordering::Relaxed);
            let me = world.query_filtered::<&Transform, With<crate::player::Player>>().iter(world).next().map(|t| t.translation).unwrap_or_default();
            let near = |item: Item, world: &mut World| {
                world
                    .query::<(Entity, &Placed, &Transform)>()
                    .iter(world)
                    .filter(|(_, p, _)| p.item == item)
                    .min_by(|a, b| a.2.translation.distance(me).total_cmp(&b.2.translation.distance(me)))
                    .map(|(e, ..)| e)
            };
            if let Some(e) = near(Item::Campfire, world)
                && let Some(mut c) = world.get_mut::<crate::qol::campfire::Campfire>(e)
            {
                c.fire.fuel = 300.0;
            }
            if let Some(e) = near(Item::RecordPlayer, world) {
                crate::records::remote_state(world, e, Some(0), true);
            }
            info!("NET EDIT костёр разожжён, пластинка играет");
        }
        return;
    }
    DONE.store(true, Ordering::Relaxed);
    let Some(me) = world.query_filtered::<&Transform, With<crate::player::Player>>().iter(world).next().map(|t| t.translation) else {
        return;
    };
    let c = me + Vec3::new(14.0, 0.0, 9.0);
    let mut chunks = Vec::new();
    for dz in -1..=1 {
        for dx in -1..=1 {
            let (x, z) = (c.x.round() as i32 + dx, c.z.round() as i32 + dz);
            terrain::dig_node(x, z, terrain::node_height(x, z) - 1.0);
            chunks_of_node(x, z, &mut chunks);
        }
    }
    world.write_message(GroundChanged(chunks));
    let near = world
        .query::<(Entity, &PlanIdx, &Solid, &Transform)>()
        .iter(world)
        .map(|(e, i, sd, tf)| (e, i.0, sd.obstacle, tf.translation, tf.translation.distance(me)))
        .min_by(|a, b| a.4.total_cmp(&b.4));
    if let Some((e, key, obstacle, at, _)) = near {
        if let Some(id) = obstacle {
            world.resource_mut::<Obstacles>().remove(id, at.xz());
        }
        world.despawn(e);
        info!("NET EDIT ямка у ({:.0}, {:.0}), убрано {key} в {at:.0?}", c.x, c.z);
    }
    // Сундук с камнем и каменный блок рядом.
    let mut store = [None; CHEST_SLOTS];
    store[0] = Some(Stack::new(Item::Stone, 7));
    let chest = me + Vec3::new(-6.0, 0.0, 8.0);
    let chest = chest.with_y(terrain::surface_y(chest.x, chest.z));
    world.write_message(SpawnPlaced { item: Item::Chest, at: chest, yaw: 0.0, store: Some(store) });
    for (item, d) in [(Item::Campfire, Vec3::new(-9.0, 0.0, 4.0)), (Item::RecordPlayer, Vec3::new(-3.0, 0.0, 11.0))] {
        let at = me + d;
        world.write_message(SpawnPlaced { item, at: at.with_y(terrain::surface_y(at.x, at.z)), yaw: 0.0, store: None });
    }
    let cell = grid::world_cell(me + Vec3::new(8.0, 3.0, -8.0));
    grid::with_mut(|g| g.add(cell, Part { block: crate::building::blocks::Block::Stone, mask: crate::building::shapes::FULL, orient: 0 }));
    // Блок не по сетке и ещё один, который сразу снят.
    let part = Part { block: crate::building::blocks::Block::Stone, mask: crate::building::shapes::FULL, orient: 0 };
    let at = grid::Free::snap(cell.as_vec3() + Vec3::new(3.3, 0.4, 0.2));
    grid::with_mut(|g| {
        g.add_free(grid::Free { at, part });
        g.add_free(grid::Free { at: at + IVec3::Y * 2 * grid::FREE, part });
        g.remove_free(at + IVec3::Y * 2 * grid::FREE);
    });
    info!("NET EDIT сундук в {chest:.1?}, блок в {cell}, свободный в {at}");
}

/// Для журнала проверок: сколько узлов выкопано и сколько срублено.
pub fn summary(world: &World) -> String {
    let s = world.resource::<Synced>();
    let parts = grid::with(|g| g.chunk_keys().iter().map(|k| g.chunk(*k).count()).sum::<usize>()).unwrap_or(0);
    let stored: usize = s.placed.values().map(|l| l.len()).sum();
    format!(
        "dug {} gone {} masks {} mine {} ore {} placed {} stored {} cells {} free {} hay {} lift {} playing {} fires {}",
        terrain::dug_snapshot().len(),
        s.gone.len(),
        s.masks.len(),
        s.mine_seen,
        s.ore_gone.len(),
        s.placed.len(),
        stored,
        parts,
        grid::with(|g| g.all_free().len()).unwrap_or(0),
        s.hay.len(),
        s.lift,
        s.tables.values().filter(|t| t.1).count(),
        s.fires.values().filter(|f| f.0 > 0.0).count()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nature::{Body, Kind};

    fn world() -> World {
        let mut w = World::new();
        w.insert_resource(crate::menu::Screen::Playing);
        w.init_resource::<Synced>();
        w.init_resource::<crate::farm::Farm>();
        w.init_resource::<crate::farm::trees::Trees>();
        w.init_resource::<crate::bucket::Outbox>();
        w.init_resource::<crate::net::Net>();
        w.init_resource::<Time>();
        w.init_resource::<crate::inventory::Notice>();
        w.init_resource::<NatureEdits>();
        w.init_resource::<crate::camp::Ride>();
        w.init_resource::<crate::nature::GrassCuts>();
        w.init_resource::<bevy::ecs::message::Messages<crate::nature::RegrowGrass>>();
        w.init_resource::<Obstacles>();
        w.init_resource::<crate::world::stream::Stream>();
        w.init_resource::<bevy::ecs::message::Messages<GroundChanged>>();
        w
    }

    /// Грядка: хост рассылает её состояние один раз, просьбу гостя выполняет сам и отвечает только ему.
    #[test]
    fn farm_plots_go_from_host_and_asks_are_answered() {
        let _s = terrain::lock_seed(0);
        let mut w = world();
        w.resource_mut::<Synced>().ready = true;
        let cell = [60, 62];
        crate::farm::load(&mut w, &["60 62 - 0 0".to_string()]);
        assert!(crate::farm::collect(&mut w).is_empty(), "загруженное уже у всех");
        let ask = |act: u8, crop: &str| Change::FarmAsk { cell, act, crop: crop.into(), extra: 0 };
        let (pass, back) = apply_from_guest(&mut w, vec![ask(1, "wheat")]);
        assert!(pass.is_empty() && back.is_empty());
        assert!(matches!(crate::farm::collect(&mut w).as_slice(), [Change::Plot { cell: c, state: Some((crop, _, _)) }] if *c == cell && crop == "wheat"));
        assert!(crate::farm::collect(&mut w).is_empty());
        // Подделанное состояние и чужой урожай хост не принимает.
        let (pass, back) = apply_from_guest(&mut w, vec![Change::Plot { cell, state: None }, ask(2, "")]);
        assert!(pass.is_empty() && matches!(back.as_slice(), [Change::FarmGive { items, .. }] if items.is_empty()));
        assert_eq!(crate::farm::save_lines(&w).len(), 1);
        crate::farm::reset(&mut w);
    }

    /// Саженец: выкопанное хост отдаёт один раз, лишний компост возвращает, подделку не принимает.
    #[test]
    fn saplings_are_asked_from_host() {
        let _s = terrain::lock_seed(0);
        let mut w = world();
        w.resource_mut::<Synced>().ready = true;
        crate::farm::trees::load(&mut w, &["60 62 palm 0.5".to_string()]);
        let ask = |act: u8| Change::TreeAsk { cell: [60, 62], act, maple: false };
        let (pass, back) = apply_from_guest(&mut w, vec![Change::Tree { cell: [60, 62], state: None }, ask(2), ask(1), ask(1), ask(2)]);
        assert!(pass.is_empty());
        let got: Vec<(String, u32)> = back.iter().flat_map(|c| if let Change::FarmGive { items, .. } = c { items.clone() } else { vec![] }).collect();
        assert_eq!(got, [("palm_sapling".to_string(), 1), ("compost".to_string(), 1)]);
        assert_eq!(crate::farm::trees::collect(&mut w), vec![Change::Tree { cell: [60, 62], state: None }]);
    }

    fn palm() -> Solid {
        Solid {
            kind: Kind::Palm,
            body: Body::Trunk { lean: Vec3::ZERO, height: 5.0, r0: 0.3, r1: 0.2, rings: 6.0 },
            obstacle: None,
            hp: 1.0,
            max_hp: 1.0,
            color: 0,
        }
    }

    #[test]
    fn ground_journal_sends_own_digs_only() {
        let _g = terrain::lock_seed(0);
        terrain::reset_dig();
        let mut a = world();
        assert!(collect(&mut a, 0.0).is_empty(), "первый раз — только начало");
        let (x, z) = (300, 300);
        terrain::dig_node(x, z, terrain::node_height(x, z) - 1.0);
        let got = collect(&mut a, 1.0);
        assert!(matches!(got.as_slice(), [Change::Ground { x: 300, z: 300, depth, shaped: false }] if (*depth - 1.0).abs() < 1e-3), "{got:?}");
        // Пришло из сети: ставится ровно, но обратно не уходит.
        apply(&mut a, vec![Change::Ground { x: 301, z: 300, depth: 2.0, shaped: true }]);
        assert!((terrain::dug_depth(301, 300) - 2.0).abs() < 1e-4);
        assert!(terrain::is_shaped(301, 300));
        assert!(collect(&mut a, 2.0).is_empty(), "эхо");
        assert_eq!(a.resource::<bevy::ecs::message::Messages<GroundChanged>>().len(), 1);
        terrain::track_changes(false);
        terrain::reset_dig();
    }

    #[test]
    fn felled_tree_goes_both_ways_without_echo() {
        let _g = terrain::lock_seed(0);
        let mut a = world();
        let mut b = world();
        let tree = b.spawn((PlanIdx(42), palm(), Transform::default())).id();
        collect(&mut a, 0.0);
        collect(&mut b, 0.0);
        // У A дерево срублено, пока его чанк выгружен (то же, что видит `nature_state`).
        a.resource_mut::<NatureEdits>().removed.insert(42);
        let sent = collect(&mut a, 1.0);
        assert_eq!(sent, vec![Change::Gone(42)]);
        apply(&mut b, sent);
        assert!(b.get_entity(tree).is_err(), "у B дерево убрано");
        assert!(collect(&mut b, 1.0).is_empty(), "эхо");
        // Неизвестное B дерево запоминается для выгруженных чанков.
        apply(&mut b, vec![Change::Gone(7), Change::Mask(9, 0b11)]);
        assert!(b.resource::<NatureEdits>().removed.contains(&7));
        assert_eq!(b.resource::<NatureEdits>().masks.get(&9), Some(&0b11));
        assert!(collect(&mut b, 2.0).is_empty(), "эхо масок");
        terrain::track_changes(false);
    }

    #[test]
    fn grid_ops_round_trip_and_replay_is_not_logged() {
        let part = Part { block: crate::building::blocks::Block::Stone, mask: 0xff, orient: 0 };
        for op in [Op::Add(IVec3::new(1, -2, 3), part), Op::Remove(IVec3::new(4, 5, -6), 7), Op::Toggle(IVec3::ZERO), Op::AddFree(grid::Free { at: IVec3::new(65, -3, 130), part }), Op::RemoveFree(IVec3::new(-7, 0, 64)), Op::Show(IVec3::new(2, -9, 4), Some(Stack { wear: 5, ..Stack::new(Item::Axe, 1) })), Op::Show(IVec3::ONE, None)] {
            let Change::Build { op: o, cell, block, mask, orient } = op_change(op) else { panic!() };
            assert_eq!(change_op(o, cell, &block, mask, orient), Some(op));
        }
        assert_eq!(change_op(1, [0; 3], "", 8, 0), None, "октант вне 0..8");
        assert_eq!(change_op(0, [0; 3], "нет-такого", 255, 0), None);
        let mut g = grid::Grid::default();
        g.log = Some(Vec::new());
        assert!(g.add(IVec3::ZERO, part));
        assert_eq!(g.log.as_deref(), Some(&[Op::Add(IVec3::ZERO, part)][..]));
        g.log = Some(Vec::new());
        g.replay(Op::Add(IVec3::X, part));
        g.replay(Op::Remove(IVec3::ZERO, 0));
        assert_eq!(g.mask(IVec3::X), 0xff);
        assert_eq!(g.mask(IVec3::ZERO), 0);
        assert_eq!(g.log.as_deref(), Some(&[][..]), "чужое не попадает в журнал");
    }

    #[test]
    fn stores_and_keys() {
        let list = vec![(0, crate::save::stack_text(&Stack::new(Item::Stone, 7))), (40, "stone 1 0".into())];
        let slots = slots_from(&list);
        assert_eq!(slots[0].map(|s| (s.item, s.count)), Some((Item::Stone, 7)));
        assert_eq!(placed_key("chest", Vec3::new(1.004, 2.0, -3.0)), placed_key("chest", Vec3::new(0.996, 2.0, -3.0)));
        assert_ne!(placed_key("chest", Vec3::ZERO), placed_key("furnace", Vec3::ZERO));
    }

    #[test]
    fn chest_slots_diff_and_undo_returns_items() {
        let a = vec![(0, "stone 7 0".to_string()), (3, "plank 2 0".to_string())];
        let b = vec![(0, "stone 5 0".to_string()), (5, "plank 2 0".to_string())];
        let d = slot_diff(&a, &b);
        assert_eq!(d.len(), 3);
        assert!(d.contains(&(0, Some("stone 7 0".into()), Some("stone 5 0".into()))));
        assert!(d.contains(&(3, Some("plank 2 0".into()), None)));
        // Взял из сундука 7 камней (часть в курсоре), хост отказал: всё взятое уходит обратно.
        let mut w = World::new();
        w.init_resource::<crate::inventory::InventoryUi>();
        w.insert_resource(crate::inventory::Inventory::empty());
        w.init_resource::<bevy::ecs::message::Messages<crate::inventory::DropItem>>();
        w.resource_mut::<crate::inventory::InventoryUi>().cursor = Some(Stack::new(Item::Stone, 3));
        w.resource_mut::<crate::inventory::Inventory>().add_stack(Stack::new(Item::Stone, 4));
        take_back(&mut w, Stack::new(Item::Stone, 7));
        assert!(w.resource::<crate::inventory::InventoryUi>().cursor.is_none());
        assert!(w.resource::<crate::inventory::Inventory>().slots.iter().all(|s| s.is_none()));
        give_back(&mut w, Stack::new(Item::Stone, 2));
        let n: u32 = w.resource::<crate::inventory::Inventory>().slots.iter().flatten().map(|s| s.count).sum();
        assert_eq!(n, 2);
    }

    #[test]
    fn two_guests_take_the_same_stack_only_first_gets_it() {
        let _g = terrain::lock_seed(0);
        let mut host = world();
        host.init_resource::<crate::inventory::ChestView>();
        let at = Vec3::new(5.0, 20.0, 5.0);
        let mut slots = [None; CHEST_SLOTS];
        slots[0] = Some(Stack::new(Item::Stone, 7));
        host.spawn((Placed::test(Item::Chest), ChestStore(slots), Transform::from_translation(at)));
        collect(&mut host, 0.0);
        let take = || vec![Change::Store { item: "chest".into(), at: at.to_array(), slots: vec![(0, Some("stone 7 0".into()), None)] }];
        let (pass, back) = apply_from_guest(&mut host, take());
        assert_eq!((pass.len(), back.len()), (1, 0), "первый взял");
        let (pass, back) = apply_from_guest(&mut host, take());
        assert!(pass.is_empty(), "второму ничего не разослано");
        assert!(matches!(back.as_slice(), [Change::StoreUndo { slot: 0, now: None, .. }]), "{back:?}");
        let left = host.query::<&ChestStore>().iter(&host).next().unwrap().0[0];
        assert_eq!(left, None);
        assert!(collect(&mut host, 1.0).is_empty(), "хост не шлёт эхо");
        terrain::track_changes(false);
    }

    /// Бочка постройки общая: гость взял — у хоста её тоже нет, второй раз не взять. Лут у обоих один.
    #[test]
    fn site_barrel_is_shared_even_if_host_never_saw_it() {
        use crate::structures::props::{BarrelStores, shared_store};
        let _g = terrain::lock_seed(0);
        let mut host = world();
        host.init_resource::<crate::inventory::ChestView>();
        host.init_resource::<BarrelStores>();
        collect(&mut host, 0.0);
        let key = crate::structures::props::key(7, 2);
        let loot = shared_store(&mut BarrelStores::default(), key, false);
        let i = loot.iter().position(|s| s.is_some()).unwrap();
        let was = loot[i].as_ref().map(crate::save::stack_text);
        let take = || vec![Change::Store { item: barrel_id(key, false), at: [0.0; 3], slots: vec![(i as u8, was.clone(), None)] }];
        let (pass, back) = apply_from_guest(&mut host, take());
        assert_eq!((pass.len(), back.len()), (1, 0));
        assert_eq!(host.resource::<BarrelStores>().0[&key][i], None);
        assert_eq!(host.resource::<BarrelStores>().0[&key].iter().flatten().count(), loot.iter().flatten().count() - 1, "остальное на месте");
        let (pass, back) = apply_from_guest(&mut host, take());
        assert!(pass.is_empty() && matches!(back.as_slice(), [Change::StoreUndo { now: None, .. }]), "{back:?}");
        assert_eq!(barrel_key(&barrel_id(key, true)), Some((key, true)));
        terrain::track_changes(false);
    }

    #[test]
    fn grass_cut_goes_once_and_does_not_echo() {
        let _g = terrain::lock_seed(0);
        let mut a = world();
        let mut b = world();
        collect(&mut a, 0.0);
        collect(&mut b, 0.0);
        // Круг на границе чанков лежит в двух: уходит один раз.
        let c = Vec3::new(32.0, 5.0, 2.0);
        a.resource_mut::<crate::nature::GrassCuts>().0.entry(IVec2::new(0, 0)).or_default().push(c);
        a.resource_mut::<crate::nature::GrassCuts>().0.entry(IVec2::new(1, 0)).or_default().push(c);
        let sent = collect(&mut a, 1.0);
        assert_eq!(sent, vec![Change::Grass(c.to_array())]);
        apply(&mut b, sent);
        assert_eq!(b.resource::<crate::nature::GrassCuts>().0.values().map(Vec::len).sum::<usize>(), 2);
        assert!(collect(&mut b, 1.0).is_empty(), "эхо");
        terrain::track_changes(false);
    }

    #[test]
    fn rock_keeps_what_survived_for_both() {
        let _g = terrain::lock_seed(0);
        let mut b = world();
        let rock = b
            .spawn((PlanIdx(5), Solid { kind: Kind::Rock, hp: 10.0, max_hp: 10.0, ..palm() }, Pieces { mask: 0b0111, each: 2.0, per: 1, variant: 0, full: 0b1111 }, Transform::default()))
            .id();
        b.resource_mut::<Synced>().ready = true;
        apply(&mut b, vec![Change::Mask(5, 0b1101)]);
        let pc = b.get::<Pieces>(rock).unwrap();
        assert_eq!(pc.mask, 0b0101, "отбитое обоими");
        assert!(b.get::<Solid>(rock).unwrap().hp <= 4.0, "запас по оставшимся глыбам");
        terrain::track_changes(false);
    }

    #[test]
    fn pending_until_world_is_ready_and_bad_input_rejected() {
        let _g = terrain::lock_seed(0);
        let mut b = world();
        *b.resource_mut::<crate::menu::Screen>() = crate::menu::Screen::Main;
        let tree = b.spawn((PlanIdx(3), palm(), Transform::default())).id();
        apply(&mut b, vec![Change::Gone(3)]);
        assert!(b.get_entity(tree).is_ok(), "мир ещё грузится");
        collect(&mut b, 0.0);
        assert!(b.get_entity(tree).is_ok());
        *b.resource_mut::<crate::menu::Screen>() = crate::menu::Screen::Playing;
        collect(&mut b, 1.0);
        assert!(b.get_entity(tree).is_err(), "отложенное применилось");
        assert!(!changes_ok(&[Change::Ground { x: 0, z: 0, depth: f32::NAN, shaped: false }]));
        assert!(!changes_ok(&[Change::Mine { at: [0.0; 3], r: 100.0, fill: true }]));
        assert!(changes_ok(&[Change::Ore(1), Change::Mine { at: [1.0, -20.0, 0.0], r: 1.4, fill: false }]));
        terrain::track_changes(false);
    }
}
