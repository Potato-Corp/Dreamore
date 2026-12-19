//! Клетки, занятость, лучи и доля земли в клетке.

use super::blocks::{Block, Form};
use super::{curved_glass, doors, glass, shapes};
use crate::inventory::Stack;
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, Ordering};

/// Сторона клетки, м: игрок (1,8 м) ростом ровно в два блока. Внутри `building` всё считается в клетках,
/// метры — только на входе и выходе (`ray`, `solid`, `floor`, `overlaps`, `step_body`, прицел).
pub const CELL: f32 = 0.9;
/// Сторона чанка построек, клеток.
pub const CHUNK: i32 = 16;
/// Больше этой доли клетки в земле — ставить нельзя. Легко менять (например, 0.75).
pub const MAX_TERRAIN_FILL: f32 = 0.95;
/// Точек замера на сторону клетки (4³ = 64, по 8 в октанте).
const LATTICE: i32 = 4;
/// Свободный блок (режим «без сетки») стоит с шагом 1/FREE клетки: целые числа — точное сохранение и сеть.
pub const FREE: i32 = 64;
/// Зазор, при котором свободные блоки ещё не задевают друг друга (вплотную можно), клеток.
const TOUCH: f32 = 0.01;

/// Блок не по сетке: угол в 1/`FREE` клетки и часть, как в клетке (`Part`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Free {
    pub at: IVec3,
    pub part: Part,
}

impl Free {
    /// Угол в клетках.
    pub fn corner(self) -> Vec3 {
        self.at.as_vec3() / FREE as f32
    }

    /// Ближайший шаг к углу `corner`.
    pub fn snap(corner: Vec3) -> IVec3 {
        (corner * FREE as f32).round().as_ivec3()
    }

    /// Стоит ли ровно по сетке (тогда это обычная клетка).
    pub fn on_grid(at: IVec3) -> bool {
        at.rem_euclid(IVec3::splat(FREE)) == IVec3::ZERO
    }

    /// Чанк меша (по середине блока).
    pub fn chunk(self) -> IVec3 {
        chunk_of(cell_of(self.corner() + 0.5))
    }

    /// Середина в мире, м.
    pub fn world_center(self) -> Vec3 {
        (self.corner() + 0.5) * CELL
    }

    /// Коробки в клетках мира.
    pub fn boxes(self) -> Vec<(Vec3, Vec3)> {
        let c = self.corner();
        self.part.boxes().into_iter().map(|(l, h)| (c + l, c + h)).collect()
    }
}

/// Одна часть в клетке.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Part {
    pub block: Block,
    /// Занятые октанты, бит `x + 2y + 4z`.
    pub mask: u8,
    /// Поворот формы; у бревна — ось (0 X, 1 Y, 2 Z).
    pub orient: u16,
}

/// Бит поворота: вторая клетка станции или верх двери.
const SECOND: u16 = 4;

impl Part {
    /// Вторая клетка станции или двери и её часть (у главной и у второй — друг друга).
    pub fn mate(self, cell: IVec3) -> Option<(IVec3, Part)> {
        let side = match self.block.form() {
            Form::Station => [IVec3::X, IVec3::NEG_Z, IVec3::NEG_X, IVec3::Z][usize::from(self.orient & 3)],
            Form::Door => IVec3::Y,
            _ => return None,
        };
        let at = if self.second() { cell - side } else { cell + side };
        Some((at, Part { orient: self.orient ^ SECOND, ..self }))
    }

    /// Не главная клетка части.
    pub fn second(self) -> bool {
        match self.block.form() {
            Form::Curve => curved_glass::index(self.orient) != 0,
            f => matches!(f, Form::Station | Form::Door) && self.orient & SECOND != 0,
        }
    }

    /// Главная клетка части.
    pub fn master(self, cell: IVec3) -> IVec3 {
        if self.block.form() == Form::Curve {
            return curved_glass::master(cell, self.orient);
        }
        if self.second() { self.mate(cell).map_or(cell, |m| m.0) } else { cell }
    }

    /// Коробки в клетке (0..1): по ним бьют и целятся.
    pub fn boxes(self) -> Vec<(Vec3, Vec3)> {
        match self.block.form() {
            Form::Door | Form::Trapdoor => vec![doors::panel(self)],
            Form::Pane => glass::boxes(self.orient),
            Form::Curve => curved_glass::boxes(self.orient),
            Form::Furniture | Form::Lamp | Form::Column | Form::Bridge | Form::Frame => super::furniture::boxes(self),
            _ => shapes::boxes(self.mask),
        }
    }

    /// Коробки, которые не пускают тело: у открытой двери их нет.
    pub fn body(self) -> Vec<(Vec3, Vec3)> {
        // Висящая лампа тело не держит: её задевают головой, и она качается (`qol::lamp_swing`).
        let hanging = self.block == Block::Lamp && self.orient & super::furniture::LAMP_STAND == 0;
        if doors::is_open(self) || hanging { Vec::new() } else { self.boxes() }
    }

    /// Все клетки части и что в каждой.
    pub fn pieces(self, cell: IVec3) -> Vec<(IVec3, Part)> {
        if self.block.form() == Form::Curve {
            return curved_glass::pieces(cell, self);
        }
        [Some((cell, self)), self.mate(cell)].into_iter().flatten().collect()
    }

    /// Все клетки части.
    pub fn cells(self, cell: IVec3) -> impl Iterator<Item = IVec3> {
        self.pieces(cell).into_iter().map(|p| p.0)
    }
}

#[derive(Clone, Default, Debug)]
pub struct CellState {
    pub parts: Vec<Part>,
}

impl CellState {
    pub fn mask(&self) -> u8 {
        self.parts.iter().fold(0, |m, p| m | p.mask)
    }
}

type Chunk = HashMap<IVec3, CellState>;

#[derive(Default)]
pub struct Grid {
    chunks: HashMap<IVec3, Chunk>,
    /// Части с отдельной моделью (станции, двери, люки) по главной клетке.
    models: HashMap<IVec3, Part>,
    /// Чанки, меш которых пора пересобрать.
    pub dirty: HashSet<IVec3>,
    /// Растёт при каждой перемене: по нему сбрасываются кэши.
    pub revision: u32,
    /// Мультиплеер: журнал действий для других игроков (`net::world_sync`). `None` — не пишется.
    pub log: Option<Vec<Op>>,
    /// Блоки не по сетке по чанкам (`Free::chunk`).
    free: HashMap<IVec3, Vec<Free>>,
    /// Что стоит на пьедесталах и висит в рамках (`display`), по клетке.
    shows: HashMap<IVec3, Stack>,
}

/// Действие с сеткой: другие игроки повторяют его у себя.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Op {
    Add(IVec3, Part),
    Remove(IVec3, u8),
    Toggle(IVec3),
    AddFree(Free),
    /// Свободный блок по его углу (`Free::at`).
    RemoveFree(IVec3),
    /// Предмет на пьедестале или в рамке; `None` — забрали.
    Show(IVec3, Option<Stack>),
}

pub fn chunk_of(cell: IVec3) -> IVec3 {
    cell.div_euclid(IVec3::splat(CHUNK))
}

/// Клетка точки мира.
pub fn world_cell(p: Vec3) -> IVec3 {
    cell_of(p / CELL)
}

/// Середина клетки в мире.
pub fn world_center(cell: IVec3) -> Vec3 {
    (cell.as_vec3() + 0.5) * CELL
}

/// Клетка точки, заданной в клетках.
pub fn cell_of(p: Vec3) -> IVec3 {
    p.floor().as_ivec3()
}

/// Соседи по диагонали на той же высоте (торцы и углы мостов).
const DIAGONALS: [IVec3; 4] = [IVec3::new(1, 0, 1), IVec3::new(1, 0, -1), IVec3::new(-1, 0, 1), IVec3::new(-1, 0, -1)];
pub const DIRS: [IVec3; 6] = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z];

impl Grid {
    pub fn cell(&self, cell: IVec3) -> Option<&CellState> {
        self.chunks.get(&chunk_of(cell))?.get(&cell)
    }

    pub fn mask(&self, cell: IVec3) -> u8 {
        self.cell(cell).map_or(0, CellState::mask)
    }

    /// Можно ли добавить часть: октанты не пересекаются.
    pub fn fits(&self, cell: IVec3, mask: u8) -> bool {
        mask != 0 && self.mask(cell) & mask == 0
    }

    /// То же для части целиком: станции и двери нужны обе клетки пустые (и ставится она с главной).
    pub fn fits_part(&self, cell: IVec3, part: Part) -> bool {
        self.fits_cells(cell, part) && !part.pieces(cell).into_iter().any(|(c, p)| p.boxes().into_iter().any(|(l, h)| self.free_hits(c.as_vec3() + l, c.as_vec3() + h)))
    }

    /// Свободные блоки рядом с областью (в клетках).
    pub fn free_near(&self, lo: Vec3, hi: Vec3) -> impl Iterator<Item = Free> + '_ {
        let (a, b) = (chunk_of(cell_of(lo - 1.0)), chunk_of(cell_of(hi + 1.0)));
        let keys: Vec<IVec3> = if self.free.is_empty() {
            Vec::new()
        } else {
            (a.z..=b.z).flat_map(|z| (a.y..=b.y).flat_map(move |y| (a.x..=b.x).map(move |x| IVec3::new(x, y, z)))).collect()
        };
        keys.into_iter().flat_map(|k| self.free.get(&k).into_iter().flatten().copied())
    }

    /// Свободные блоки чанка меша.
    pub fn free_in(&self, key: IVec3) -> &[Free] {
        self.free.get(&key).map_or(&[], Vec::as_slice)
    }

    /// Задевает ли коробка свободный блок (касание вплотную — нет).
    pub fn free_hits(&self, lo: Vec3, hi: Vec3) -> bool {
        let (lo, hi) = (lo + TOUCH, hi - TOUCH);
        self.free_near(lo, hi).any(|f| f.boxes().iter().any(|b| b.0.cmplt(hi).all() && b.1.cmpgt(lo).all()))
    }

    /// Задевает ли коробка части в клетках.
    pub fn cells_hit(&self, lo: Vec3, hi: Vec3) -> bool {
        let (lo, hi) = (lo + TOUCH, hi - TOUCH);
        super::colliders::cell_boxes(self, lo, hi, Part::boxes).iter().any(|b| b.0.cmplt(hi).all() && b.1.cmpgt(lo).all())
    }

    /// Можно ли поставить свободный блок: не внутрь другого блока.
    pub fn fits_free(&self, f: Free) -> bool {
        f.part.mask != 0 && !f.boxes().into_iter().any(|(l, h)| self.free_hits(l, h) || self.cells_hit(l, h))
    }

    pub fn add_free(&mut self, f: Free) -> bool {
        if !self.fits_free(f) {
            return false;
        }
        self.free.entry(f.chunk()).or_default().push(f);
        self.touch_chunk(f.chunk());
        if let Some(log) = &mut self.log {
            log.push(Op::AddFree(f));
        }
        true
    }

    /// Снять свободный блок с углом `at`.
    pub fn remove_free(&mut self, at: IVec3) -> Option<Free> {
        let key = Free { at, part: Part { block: Block::Stone, mask: 0, orient: 0 } }.chunk();
        let list = self.free.get_mut(&key)?;
        let f = list.swap_remove(list.iter().position(|f| f.at == at)?);
        if list.is_empty() {
            self.free.remove(&key);
        }
        self.touch_chunk(key);
        if let Some(log) = &mut self.log {
            log.push(Op::RemoveFree(at));
        }
        Some(f)
    }

    fn touch_chunk(&mut self, key: IVec3) {
        self.revision = self.revision.wrapping_add(1);
        self.dirty.insert(key);
    }

    /// Все свободные блоки (сохранение).
    pub fn all_free(&self) -> Vec<Free> {
        let mut v: Vec<Free> = self.free.values().flatten().copied().collect();
        v.sort_by_key(|f| (f.at.y, f.at.z, f.at.x));
        v
    }

    fn fits_cells(&self, cell: IVec3, part: Part) -> bool {
        if part.block.form() == Form::Curve {
            return !part.second() && part.mask == shapes::FULL && part.cells(cell).all(|c| self.mask(c) == 0);
        }
        match part.mate(cell) {
            None if part.block.boxed() => part.mask == shapes::FULL && self.mask(cell) == 0,
            Some((at, _)) => !part.second() && part.mask == shapes::FULL && self.mask(cell) == 0 && self.mask(at) == 0,
            None => self.fits(cell, part.mask),
        }
    }

    /// Что в клетке закрывает соседние грани: отдельные модели и тонкое стекло — нет, стеклянный блок — только стекло (`glass`).
    pub fn cover(&self, cell: IVec3, glass: bool) -> u8 {
        self.cell(cell).map_or(0, |s| s.parts.iter().filter(|p| !p.block.modeled() && !p.block.thin() && !p.block.sloped() && (glass || p.block != Block::Glass)).fold(0, |m, p| m | p.mask))
    }

    /// Части с отдельной моделью: главная клетка и часть.
    pub fn models(&self) -> impl Iterator<Item = (IVec3, Part)> {
        self.models.iter().map(|(c, p)| (*c, *p))
    }

    pub fn add(&mut self, cell: IVec3, part: Part) -> bool {
        if !self.fits_part(cell, part) {
            return false;
        }
        for (at, p) in part.pieces(cell) {
            self.put(at, p);
            self.relink(at);
        }
        if part.block.modeled() {
            // Связи с соседями уже посчитаны (`relink`).
            let now = self.cell(cell).and_then(|s| s.parts.iter().copied().find(|p| p.block == part.block)).unwrap_or(part);
            self.models.insert(cell, now);
        }
        if let Some(log) = &mut self.log {
            log.push(Op::Add(cell, part));
        }
        true
    }

    fn put(&mut self, cell: IVec3, part: Part) {
        self.chunks.entry(chunk_of(cell)).or_default().entry(cell).or_default().parts.push(part);
        self.touch(cell);
    }

    /// Снять часть, занимающую октант `octant` (станцию — с обеими клетками).
    pub fn remove(&mut self, cell: IVec3, octant: u8) -> Option<Part> {
        let part = self.take(cell, octant)?;
        for (at, _) in part.pieces(cell) {
            if at != cell {
                self.take(at, octant);
            }
            self.relink(at);
        }
        if part.block.modeled() {
            self.models.remove(&part.master(cell));
            self.shows.remove(&cell);
        }
        if let Some(log) = &mut self.log {
            log.push(Op::Remove(cell, octant));
        }
        Some(part)
    }

    /// Что стоит на подставке в клетке.
    pub fn shown(&self, cell: IVec3) -> Option<Stack> {
        self.shows.get(&cell).copied()
    }

    /// Поставить предмет на подставку (только на пустую) или забрать (`None`): что там стояло.
    pub fn show(&mut self, cell: IVec3, stack: Option<Stack>) -> Option<Stack> {
        if !self.models.get(&cell).is_some_and(|p| super::display::holds(p.block)) {
            return None;
        }
        let old = self.shown(cell);
        match stack {
            Some(s) if old.is_none() => {
                self.shows.insert(cell, s);
            }
            None if old.is_some() => {
                self.shows.remove(&cell);
            }
            _ => return old,
        }
        self.revision = self.revision.wrapping_add(1);
        if let Some(log) = &mut self.log {
            log.push(Op::Show(cell, stack));
        }
        old
    }

    /// Все предметы на подставках (сохранение).
    pub fn all_shown(&self) -> Vec<(IVec3, Stack)> {
        let mut v: Vec<_> = self.shows.iter().map(|(c, s)| (*c, *s)).collect();
        v.sort_by_key(|(c, _)| (c.y, c.z, c.x));
        v
    }

    /// Есть ли в клетке деталь такой формы.
    pub fn has_form(&self, cell: IVec3, form: Form) -> bool {
        self.cell(cell).is_some_and(|s| s.parts.iter().any(|p| p.block.form() == form))
    }

    /// Та же часть со связями с соседями (панель, колонна, мост).
    pub fn linked(&self, cell: IVec3, part: Part) -> Part {
        use super::decor::{ABOVE, BELOW, CORNER, END, LINK, world_side};
        match part.block.form() {
            Form::Column => {
                let bit = |d: IVec3, b: u16| if self.has_form(cell + d, Form::Column) { b } else { 0 };
                return Part { orient: bit(IVec3::NEG_Y, BELOW) | bit(IVec3::Y, ABOVE), ..part };
            }
            Form::Bridge => {
                let open = |d: IVec3| self.has_form(cell + d, Form::Bridge) || self.cover(cell + d, true) != 0;
                let links = glass::SIDES.into_iter().enumerate().fold(0, |m, (k, d)| if open(d) { m | LINK << k } else { m });
                let rot = part.orient & 3;
                let side = |d: IVec3| world_side(d, rot);
                let bridge = |d: IVec3| self.cell(cell + d).and_then(|s| s.parts.iter().find(|p| p.block.form() == Form::Bridge)).map(|p| p.orient & 1);
                let mut more = 0;
                for (k, e) in [IVec3::NEG_Z, IVec3::Z].map(side).into_iter().enumerate() {
                    // Сбоку мост сворачивает или идёт дальше этого торца — торец закрыт.
                    let shut = [IVec3::NEG_X, IVec3::X].map(side).into_iter().any(|s| bridge(s).is_some_and(|axis| axis != rot & 1 || bridge(s + e).is_some()));
                    if shut && !open(e) {
                        more |= END << k;
                    }
                }
                for q in 0..4 {
                    let a = side(if q & 1 == 1 { IVec3::X } else { IVec3::NEG_X });
                    let b = side(if q & 2 == 2 { IVec3::Z } else { IVec3::NEG_Z });
                    if bridge(a).is_some() && bridge(b).is_some() && !open(a + b) {
                        more |= CORNER << q;
                    }
                }
                return Part { orient: rot | links | more, ..part };
            }
            _ => {}
        }
        if part.block.form() != Form::Pane {
            return part;
        }
        let mut links = 0;
        for (k, d) in glass::SIDES.into_iter().enumerate() {
            let near = |q: &i32| ((IVec3::new(q & 1, (q >> 1) & 1, q >> 2) * 2 - 1) * d).element_sum() < 0;
            let face = (0..8).filter(near).fold(0u8, |m, q| m | 1 << q);
            let joins = self.cover(cell + d, true) & face == face || self.cell(cell + d).is_some_and(|s| s.parts.iter().any(|p| glass::joins(p, d)));
            links |= u16::from(joins) << k;
        }
        Part { orient: part.orient & !15 | links, ..part }
    }

    /// Пересчитать связи панелей, колонн и мостов в клетке и вокруг.
    fn relink(&mut self, cell: IVec3) {
        for c in [IVec3::ZERO].into_iter().chain(DIRS).chain(DIAGONALS).map(|d| cell + d) {
            let Some(old) = self.cell(c).and_then(|s| s.parts.iter().copied().find(|p| matches!(p.block.form(), Form::Pane | Form::Column | Form::Bridge))) else { continue };
            let new = self.linked(c, old);
            if new == old {
                continue;
            }
            let state = self.chunks.get_mut(&chunk_of(c)).and_then(|ch| ch.get_mut(&c));
            for p in state.into_iter().flat_map(|s| &mut s.parts) {
                *p = new;
            }
            if let Some(m) = self.models.get_mut(&c) {
                *m = new;
            }
            self.touch(c);
        }
    }

    /// Открыть или закрыть дверь или люк целиком; возвращает главную часть. Меш чанка не меняется.
    pub fn toggle(&mut self, cell: IVec3) -> Option<Part> {
        let part = self.cell(cell)?.parts.iter().copied().find(|p| p.block.hinged())?;
        for c in part.cells(cell) {
            let state = self.chunks.get_mut(&chunk_of(c)).and_then(|ch| ch.get_mut(&c));
            for p in state.into_iter().flat_map(|s| &mut s.parts) {
                p.orient ^= doors::OPEN;
            }
        }
        self.revision = self.revision.wrapping_add(1);
        if let Some(log) = &mut self.log {
            log.push(Op::Toggle(cell));
        }
        let m = self.models.get_mut(&part.master(cell))?;
        m.orient ^= doors::OPEN;
        Some(*m)
    }

    fn take(&mut self, cell: IVec3, octant: u8) -> Option<Part> {
        let key = chunk_of(cell);
        let chunk = self.chunks.get_mut(&key)?;
        let state = chunk.get_mut(&cell)?;
        let k = state.parts.iter().position(|p| p.mask & (1 << octant) != 0)?;
        let part = state.parts.swap_remove(k);
        if state.parts.is_empty() {
            chunk.remove(&cell);
            if chunk.is_empty() {
                self.chunks.remove(&key);
            }
        }
        self.touch(cell);
        Some(part)
    }

    /// Пересобрать чанк клетки и соседние чанки, если клетка на границе.
    fn touch(&mut self, cell: IVec3) {
        self.revision = self.revision.wrapping_add(1);
        self.dirty.insert(chunk_of(cell));
        self.dirty.extend(DIRS.map(|d| chunk_of(cell + d)));
    }

    /// Действие другого игрока: повторить, не записывая в свой журнал.
    pub fn replay(&mut self, op: Op) {
        let log = self.log.take();
        match op {
            Op::Add(cell, part) => {
                self.add(cell, part);
            }
            Op::Remove(cell, octant) => {
                self.remove(cell, octant);
            }
            Op::Toggle(cell) => {
                self.toggle(cell);
            }
            Op::AddFree(f) => {
                self.add_free(f);
            }
            Op::RemoveFree(at) => {
                self.remove_free(at);
            }
            Op::Show(cell, stack) => {
                self.show(cell, stack);
            }
        }
        self.log = log;
    }

    pub fn clear(&mut self) {
        self.dirty.clear();
        self.chunks.clear();
        self.models.clear();
        self.free.clear();
        self.shows.clear();
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn is_empty(&self) -> bool {
        self.chunks.is_empty() && self.free.is_empty()
    }

    pub fn chunk(&self, key: IVec3) -> impl Iterator<Item = (&IVec3, &CellState)> {
        self.chunks.get(&key).into_iter().flatten()
    }

    pub fn chunk_keys(&self) -> Vec<IVec3> {
        // Чанки со свободными блоками тоже: по ним ищут постройки и пересобирают меши.
        let mut v: Vec<_> = self.chunks.keys().chain(self.free.keys().filter(|k| !self.chunks.contains_key(*k))).copied().collect();
        v.sort_by_key(|c| (c.y, c.z, c.x));
        v
    }

    /// Луч по частям в клетках и по свободным блокам: ближайшее попадание.
    pub fn ray(&self, o: Vec3, dir: Vec3, reach: f32) -> Option<RayHit> {
        let hit = self.ray_cells(o, dir, reach);
        if self.free.is_empty() {
            return hit;
        }
        let limit = hit.map_or(reach, |h| h.t);
        let end = o + dir * limit;
        let mut best: Option<(f32, Vec3, Free)> = None;
        for f in self.free_near(o.min(end), o.max(end)) {
            for (lo, hi) in f.boxes() {
                if let Some((t, n)) = box_ray(o, dir, lo, hi)
                    && t <= limit
                    && best.is_none_or(|b| t < b.0)
                {
                    best = Some((t, n, f));
                }
            }
        }
        let Some((t, normal, f)) = best else { return hit };
        let point = o + dir * t;
        let inside = point - normal * 0.01;
        Some(RayHit { cell: cell_of(inside), t, normal, part: f.part, point, octant: octant_at(inside - f.corner()), free: Some(f.at) })
    }

    /// Луч только по клеткам: подряд, без пропусков на стыках.
    fn ray_cells(&self, o: Vec3, dir: Vec3, reach: f32) -> Option<RayHit> {
        let mut cell = cell_of(o);
        let next = |k: usize, c: IVec3| {
            if dir[k].abs() < 1e-8 { f32::INFINITY } else { ((c[k] + i32::from(dir[k] > 0.0)) as f32 - o[k]) / dir[k] }
        };
        loop {
            if let Some(state) = self.cell(cell) {
                let base = cell.as_vec3();
                let mut best: Option<(f32, Vec3, Part)> = None;
                for p in &state.parts {
                    for (lo, hi) in p.boxes() {
                        if let Some((t, n)) = box_ray(o, dir, base + lo, base + hi)
                            && best.is_none_or(|b| t < b.0)
                        {
                            best = Some((t, n, *p));
                        }
                    }
                }
                if let Some((t, normal, part)) = best {
                    let point = o + dir * t;
                    let octant = octant_at(point - normal * 0.01 - base);
                    return (t <= reach).then_some(RayHit { cell, t, normal, part, point, octant, free: None });
                }
            }
            let t = [next(0, cell), next(1, cell), next(2, cell)];
            let k = if t[0] <= t[1] && t[0] <= t[2] {
                0
            } else if t[1] <= t[2] {
                1
            } else {
                2
            };
            if !t[k].is_finite() || t[k] > reach {
                return None;
            }
            cell[k] += if dir[k] > 0.0 { 1 } else { -1 };
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct RayHit {
    pub cell: IVec3,
    pub t: f32,
    pub normal: Vec3,
    pub part: Part,
    pub point: Vec3,
    /// Октант под прицелом.
    pub octant: u8,
    /// Попали в свободный блок: его угол (`Free::at`).
    pub free: Option<IVec3>,
}

impl RayHit {
    /// Середина блока под прицелом в мире, м.
    pub fn world_center(&self) -> Vec3 {
        match self.free {
            Some(at) => Free { at, part: self.part }.world_center(),
            None => world_center(self.cell),
        }
    }
}

/// Октант точки внутри клетки (0..1).
pub fn octant_at(p: Vec3) -> u8 {
    let b = |v: f32| u8::from(v >= 0.5);
    b(p.x) | b(p.y) << 1 | b(p.z) << 2
}

/// Вход луча в коробку: расстояние и нормаль. Луч изнутри коробки её не видит.
pub fn box_ray(o: Vec3, d: Vec3, lo: Vec3, hi: Vec3) -> Option<(f32, Vec3)> {
    let (mut t0, mut t1, mut n) = (f32::NEG_INFINITY, f32::INFINITY, Vec3::ZERO);
    for k in 0..3 {
        if d[k].abs() < 1e-8 {
            if o[k] < lo[k] || o[k] >= hi[k] {
                return None;
            }
            continue;
        }
        let (a, b) = ((lo[k] - o[k]) / d[k], (hi[k] - o[k]) / d[k]);
        if a.min(b) > t0 {
            t0 = a.min(b);
            n = Vec3::ZERO;
            n[k] = -d[k].signum();
        }
        t1 = t1.min(a.max(b));
    }
    (t0 >= 0.0 && t0 <= t1).then_some((t0, n))
}

/// Доля объёма маски, занятая твёрдым (`solid` — точка мира).
pub fn fill(cell: IVec3, mask: u8, solid: impl Fn(Vec3) -> bool) -> f32 {
    fill_at(cell.as_vec3(), mask, solid)
}

/// То же от любого угла (свободный блок).
pub fn fill_at(corner: Vec3, mask: u8, solid: impl Fn(Vec3) -> bool) -> f32 {
    let (mut full, mut all) = (0u32, 0u32);
    for i in 0..LATTICE.pow(3) {
        let q = IVec3::new(i % LATTICE, i / LATTICE % LATTICE, i / LATTICE / LATTICE);
        let local = (q.as_vec3() + 0.5) / LATTICE as f32;
        if mask & (1 << octant_at(local)) == 0 {
            continue;
        }
        all += 1;
        full += u32::from(solid(corner + local));
    }
    full as f32 / all.max(1) as f32
}

/// Касается ли клетка земли: внутри или чуть дальше граней (до 0,28 клетки — щель закроет юбка).
pub fn touches_terrain(cell: IVec3, solid: impl Fn(Vec3) -> bool) -> bool {
    let c = cell.as_vec3() + 0.5;
    solid(c)
        || DIRS.iter().any(|d| {
            let n = d.as_vec3();
            let at = c + n * 0.78;
            (-1..=1).any(|a| (-1..=1).any(|b| solid(at + (n.yzx() * a as f32 + n.zxy() * b as f32) * 0.45)))
        })
}

/// Твёрдая ли земля в точке: рельеф, его выкопанное и насыпанное, камень шахты.
pub fn terrain_solid(p: Vec3) -> bool {
    use crate::camp::{layout, mine};
    if mine::inside(p) && !layout::in_shaft(p.x, p.z) {
        return mine::solid(p);
    }
    p.y < mine::terrain_ground(p)
}

/// То же, но точка в клетках.
pub fn terrain_solid_cells(p: Vec3) -> bool {
    terrain_solid(p * CELL)
}

static GRID: RwLock<Option<Grid>> = RwLock::new(None);
static ANY: AtomicBool = AtomicBool::new(false);

/// Чтение сетки мира; `None` — построек нет.
pub fn with<R>(f: impl FnOnce(&Grid) -> R) -> Option<R> {
    if !ANY.load(Ordering::Relaxed) {
        return None;
    }
    GRID.read().ok().and_then(|g| g.as_ref().map(f))
}

pub fn with_mut<R>(f: impl FnOnce(&mut Grid) -> R) -> Option<R> {
    let mut g = GRID.write().ok()?;
    let grid = g.get_or_insert_with(Grid::default);
    let r = f(grid);
    ANY.store(!grid.is_empty(), Ordering::Relaxed);
    Some(r)
}

/// Луч в метрах: точка и расстояние попадания тоже в метрах.
pub fn ray(o: Vec3, dir: Vec3, reach: f32) -> Option<RayHit> {
    let h = with(|g| g.ray(o / CELL, dir, reach / CELL)).flatten()?;
    Some(RayHit { t: h.t * CELL, point: h.point * CELL, ..h })
}

/// Внутри ли части точка мира.
/// В клетке точки стоит дверь (вся клетка без травы, а не только тонкое полотно).
pub fn door_at(p: Vec3) -> bool {
    with(|g| g.cell(cell_of(p / CELL)).is_some_and(|s| s.parts.iter().any(|p| p.block.form() == Form::Door)))
        .unwrap_or(false)
}

pub fn solid(p: Vec3) -> bool {
    with(|g| {
        let p = p / CELL;
        let cell = cell_of(p);
        let at = p - cell.as_vec3();
        g.cell(cell).is_some_and(|s| {
            s.parts.iter().any(|p| match p.block.boxed() {
                true => p.body().iter().any(|b| b.0.cmple(at).all() && b.1.cmpgt(at).all()),
                false => p.mask & (1 << octant_at(at)) != 0,
            })
        }) || g.free_near(p, p).any(|f| f.boxes().iter().any(|b| b.0.cmple(p).all() && b.1.cmpgt(p).all()))
    })
    .unwrap_or(false)
}

/// Верх постройки под точкой, но не выше `p.y + 0.3` (пол предметов и станций).
pub fn floor(p: Vec3) -> Option<f32> {
    with(|g| super::colliders::floor_at(g, p / CELL, 0.0, (p.y + 0.3) / CELL)).flatten().map(|y| y * CELL)
}

/// Пересекает ли коробка какую-нибудь часть (станция не встаёт в стену и в дверной проём).
pub fn overlaps(lo: Vec3, hi: Vec3) -> bool {
    let (lo, hi) = (lo / CELL, hi / CELL);
    with(|g| super::colliders::boxes_near(g, lo, hi, |p| shapes::boxes(p.mask)).iter().any(|b| b.0.cmplt(hi).all() && b.1.cmpgt(lo).all())).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(mask: u8) -> Part {
        Part { block: Block::Stone, mask, orient: 1 }
    }

    #[test]
    fn overlap_is_by_octants() {
        let c = IVec3::new(-1, 3, -17);
        let mut g = Grid::default();
        assert!(g.add(c, part(shapes::SLAB_LOW)));
        assert!(!g.fits(c, shapes::SLAB_LOW), "плита на плиту");
        assert!(g.fits(c, shapes::SLAB_HIGH));
        assert!(!g.fits(c, shapes::pillar(0)), "столб сквозь плиту");
        assert!(g.fits(c, shapes::pillar(0) & shapes::SLAB_HIGH), "половинка столба над плитой");
        assert!(!g.fits(c, shapes::FULL));
        assert!(!g.fits(c, shapes::stairs(0, false)), "лестница сквозь плиту");
        let mut g = Grid::default();
        for q in 0..4 {
            assert!(g.add(c, part(shapes::pillar(q))), "четыре столба в клетке");
        }
        assert_eq!(g.mask(c), shapes::FULL);
        let mut g = Grid::default();
        assert!(g.add(c, part(shapes::FULL)));
        assert!(!g.fits(c, shapes::pillar(2)), "столб внутри полного блока");
        assert!(g.fits(c + IVec3::X, shapes::pillar(0)), "столб вплотную к стене");
    }

    #[test]
    fn remove_takes_the_part_under_the_crosshair() {
        let mut g = Grid::default();
        let c = IVec3::ZERO;
        g.add(c, part(shapes::SLAB_LOW));
        g.add(c, Part { block: Block::Bricks, ..part(shapes::SLAB_HIGH) });
        let down = |g: &Grid| g.ray(Vec3::new(0.5, 3.0, 0.5), Vec3::NEG_Y, 5.0).unwrap();
        let hit = down(&g);
        assert_eq!((hit.part.block, hit.normal), (Block::Bricks, Vec3::Y));
        assert!((hit.t - 2.0).abs() < 1e-5);
        assert_eq!(g.remove(c, hit.octant).unwrap().block, Block::Bricks);
        let hit = down(&g);
        assert!((hit.point.y - 0.5).abs() < 1e-5);
        g.remove(c, hit.octant);
        assert!(g.is_empty());
    }

    #[test]
    fn ray_hits_every_side_and_respects_reach() {
        let mut g = Grid::default();
        g.add(IVec3::ZERO, part(shapes::FULL));
        for d in DIRS {
            let o = Vec3::splat(0.5) + d.as_vec3() * 3.0;
            let h = g.ray(o, -d.as_vec3(), 4.0).unwrap();
            assert_eq!((h.normal, h.cell), (d.as_vec3(), IVec3::ZERO));
            assert!(g.ray(o, -d.as_vec3(), 2.0).is_none());
        }
        let o = Vec3::new(-2.3, 2.7, -1.9);
        assert_eq!(g.ray(o, (Vec3::splat(0.5) - o).normalize(), 6.0).unwrap().cell, IVec3::ZERO);
    }

    #[test]
    fn eighty_percent_rule() {
        let c = IVec3::new(4, 2, -3);
        let ok = |f: f32| f <= MAX_TERRAIN_FILL;
        let flat = |h: f32| fill(c, shapes::FULL, |p| p.y < h);
        assert_eq!(flat(2.0), 0.0);
        assert_eq!(flat(2.5), 0.5);
        assert!(ok(flat(2.7)), "три четверти — можно");
        assert!(!ok(flat(3.0)), "закопано целиком");
        assert!(!ok(flat(9.0)));
        let slope = fill(c, shapes::FULL, |p| p.y < 2.0 + (p.x - 4.0));
        assert!((0.3..0.7).contains(&slope));
        // Край обрыва: половина клетки в скале.
        assert_eq!(fill(c, shapes::FULL, |p| p.x < 4.5), 0.5);
        // Ровно на пороге можно, чуть выше — нельзя.
        assert!(ok(MAX_TERRAIN_FILL) && !ok(MAX_TERRAIN_FILL + 1.0 / 64.0));
        // Решётка: при пороге 95 % 60 точек из 64 (0,9375) проходит, 61 (0,953) — нет.
        let exact = |n: u32| {
            let seen = std::cell::Cell::new(0u32);
            fill(c, shapes::FULL, |_| {
                seen.set(seen.get() + 1);
                seen.get() <= n
            })
        };
        assert!(ok(exact(60)) && !ok(exact(61)));
        // Плита считает только свою половину.
        assert_eq!(fill(c, shapes::SLAB_LOW, |p| p.y < 2.5), 1.0);
        assert_eq!(fill(c, shapes::SLAB_HIGH, |p| p.y < 2.5), 0.0);
    }

    #[test]
    fn floating_cells_do_not_touch_terrain() {
        let c = IVec3::new(0, 5, 0);
        assert!(touches_terrain(c, |p| p.y < 5.2));
        assert!(touches_terrain(c, |p| p.y < 4.8), "щель до четверти метра закрывает юбка");
        assert!(!touches_terrain(c, |p| p.y < 4.0));
        assert!(touches_terrain(c, |p| p.x > 1.1), "стена сбоку");
    }
}
