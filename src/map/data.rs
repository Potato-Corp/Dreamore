//! Данные карты: слои, чанки «один пиксель на колонку», очередь пересчёта, цвет колонок, сохранение.

use crate::camp::{layout, mine};
use crate::water::{WATER_Y, is_sea};
use crate::world::{CHUNK, terrain, world_half_size};
use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, Instant};

/// Радиусы открытия, колонок.
pub const REVEAL_SURFACE: i32 = 40;
pub const REVEAL_MINE: i32 = 24;
/// Бюджет пересчёта на кадр: колонок и времени.
pub const COLUMNS_PER_FRAME: usize = 512;
pub const TIME_PER_FRAME: Duration = Duration::from_micros(1500);
/// Время проверяется раз в столько колонок.
const TIME_CHECK: usize = 16;
/// Сколько камня ниже пола этажа ещё смотрим, м (см. `mine::level_of`).
const MINE_DOWN: f32 = 8.0;
/// Срез шахты над ступнями игрока, м.
const SLICE_UP: f32 = 2.0;
/// Колонок в чанке.
const AREA: usize = (CHUNK * CHUNK) as usize;
const WORDS: usize = AREA.div_ceil(64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, Default)]
pub enum Layer {
    #[default]
    Surface,
    /// Этаж шахты, 0 — верхний.
    Mine(u8),
}

impl Layer {
    pub fn at(p: Vec3) -> Self {
        if p.y < mine::MINE_TOP { Layer::Mine(mine::level_of(p.y) as u8) } else { Layer::Surface }
    }

    /// Номер как на панели лифта: первый этаж шахты — 1.
    pub fn name(self) -> String {
        match self {
            Layer::Surface => "Поверхность".into(),
            Layer::Mine(f) => format!("Этаж {}", f + 1),
        }
    }
}

// ---------- Биомы (пока один) ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BiomeId(pub u8);

/// Биом колонки. Когда появятся биомы, менять только здесь и в `biome_tint`.
pub fn biome_at(pos: Vec2) -> BiomeId {
    use crate::world::terrain::{self, Biome};
    match terrain::biome_at(pos.x, pos.y) {
        Biome::Dream => BiomeId(0),
        Biome::Dunes => BiomeId(1),
        Biome::Amber => BiomeId(2),
    }
}

pub fn biome_name(id: BiomeId) -> &'static str {
    match id.0 {
        0 => "Остров",
        1 => "Дюны",
        2 => "Янтарный Лес",
        _ => "Неизвестно",
    }
}

/// Оттенок камня и поверхности в биоме (множитель).
fn biome_tint(_id: BiomeId) -> [f32; 3] {
    [1.0; 3]
}

// ---------- Хранилище ----------

#[derive(Clone, Debug)]
pub struct MapChunk {
    pub colors: Vec<[u8; 4]>,
    explored: [u64; WORDS],
    /// Есть колонки в очереди пересчёта.
    pub dirty: bool,
    /// Номер последнего изменения (по нему виды решают, перерисовываться ли).
    pub rev: u64,
}

impl Default for MapChunk {
    fn default() -> Self {
        Self { colors: vec![[0; 4]; AREA], explored: [0; WORDS], dirty: false, rev: 0 }
    }
}

impl PartialEq for MapChunk {
    /// Служебные поля (грязность, номер изменения) не сравниваются.
    fn eq(&self, o: &Self) -> bool {
        self.colors == o.colors && self.explored == o.explored
    }
}

impl MapChunk {
    fn is(&self, i: usize) -> bool {
        self.explored[i / 64] >> (i % 64) & 1 == 1
    }
}

/// Чанк и номер колонки в нём.
pub fn split(col: IVec2) -> (IVec2, usize) {
    let c = IVec2::new(col.x.div_euclid(CHUNK), col.y.div_euclid(CHUNK));
    let l = col - c * CHUNK;
    (c, (l.y * CHUNK + l.x) as usize)
}

pub fn column(p: Vec2) -> IVec2 {
    p.floor().as_ivec2()
}

/// Открытая часть мира.
#[derive(Resource, Clone, Debug, Default, Serialize, Deserialize)]
#[serde(from = "Vec<ChunkSave>", into = "Vec<ChunkSave>")]
pub struct MapData {
    chunks: HashMap<(Layer, IVec2), MapChunk>,
    /// Границы открытого по слоям (колонки, включительно).
    bounds: HashMap<Layer, IRect>,
    rev: u64,
    /// Растёт, когда карту заменили целиком.
    epoch: u64,
}

impl PartialEq for MapData {
    fn eq(&self, o: &Self) -> bool {
        self.chunks == o.chunks && self.bounds == o.bounds
    }
}

impl MapData {
    pub fn rev(&self) -> u64 {
        self.rev
    }

    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    pub fn chunk(&self, layer: Layer, c: IVec2) -> Option<&MapChunk> {
        self.chunks.get(&(layer, c))
    }

    pub fn explored(&self, layer: Layer, col: IVec2) -> bool {
        let (c, i) = split(col);
        self.chunk(layer, c).is_some_and(|m| m.is(i))
    }

    #[cfg(test)]
    pub fn color(&self, layer: Layer, col: IVec2) -> [u8; 4] {
        let (c, i) = split(col);
        self.chunk(layer, c).map_or([0; 4], |m| m.colors[i])
    }

    /// Записать цвет: колонка становится открытой. `None` — пустота, не открывается.
    pub fn write(&mut self, layer: Layer, col: IVec2, color: Option<[u8; 4]>) {
        let (c, i) = split(col);
        let Some(color) = color else {
            // Была открыта, а теперь под ней пустота: снова тёмная.
            if let Some(m) = self.chunks.get_mut(&(layer, c)).filter(|m| m.is(i)) {
                m.explored[i / 64] &= !(1 << (i % 64));
                m.colors[i] = [0; 4];
                self.rev += 1;
                m.rev = self.rev;
            }
            return;
        };
        let m = self.chunks.entry((layer, c)).or_default();
        if m.is(i) && m.colors[i] == color {
            return;
        }
        m.explored[i / 64] |= 1 << (i % 64);
        m.colors[i] = color;
        self.rev += 1;
        m.rev = self.rev;
        self.grow(layer, col);
    }

    fn grow(&mut self, layer: Layer, col: IVec2) {
        let b = self.bounds.entry(layer).or_insert(IRect { min: col, max: col });
        b.min = b.min.min(col);
        b.max = b.max.max(col);
    }

    /// Заменить целиком. Номера растут, чтобы виды перерисовались.
    pub fn replace(&mut self, mut new: MapData) {
        let rev = self.rev + 1;
        for m in new.chunks.values_mut() {
            m.rev = rev;
        }
        new.rev = rev;
        new.epoch = self.epoch + 1;
        *self = new;
    }

    pub fn bounds(&self, layer: Layer) -> Option<IRect> {
        self.bounds.get(&layer).copied()
    }

    /// Открытые слои по порядку.
    pub fn layers(&self) -> Vec<Layer> {
        let mut v: Vec<_> = self.bounds.keys().copied().collect();
        v.sort();
        v
    }

    /// Открытые колонки слоя.
    pub fn open_columns(&self, layer: Layer) -> Vec<IVec2> {
        let mut out = Vec::new();
        for ((_, c), m) in self.chunks.iter().filter(|((l, _), _)| *l == layer) {
            out.extend((0..AREA).filter(|i| m.is(*i)).map(|i| *c * CHUNK + IVec2::new(i as i32 % CHUNK, i as i32 / CHUNK)));
        }
        out
    }

    /// Сколько чанков хранится.
    pub fn chunk_count(&self) -> usize {
        self.chunks.len()
    }

    fn set_dirty(&mut self, layer: Layer, c: IVec2, on: bool) {
        if let Some(m) = self.chunks.get_mut(&(layer, c)) {
            m.dirty = on;
        }
    }

    pub fn to_save(&self) -> Vec<ChunkSave> {
        let mut v: Vec<ChunkSave> = self
            .chunks
            .iter()
            .filter(|(_, m)| m.explored.iter().any(|w| *w != 0))
            .map(|((l, c), m)| ChunkSave { l: *l, x: c.x, z: c.y, d: pack(m) })
            .collect();
        v.sort_by_key(|s| (s.l, s.z, s.x));
        v
    }

    pub fn from_save(list: &[ChunkSave]) -> Self {
        let mut map = MapData::default();
        for s in list {
            let Some(mut m) = unpack(&s.d) else {
                continue;
            };
            map.rev += 1;
            m.rev = map.rev;
            let o = IVec2::new(s.x, s.z) * CHUNK;
            for i in (0..AREA).filter(|i| m.is(*i)) {
                map.grow(s.l, o + IVec2::new(i as i32 % CHUNK, i as i32 / CHUNK));
            }
            map.chunks.insert((s.l, IVec2::new(s.x, s.z)), m);
        }
        map
    }
}

impl From<Vec<ChunkSave>> for MapData {
    fn from(v: Vec<ChunkSave>) -> Self {
        Self::from_save(&v)
    }
}

impl From<MapData> for Vec<ChunkSave> {
    fn from(m: MapData) -> Self {
        m.to_save()
    }
}

// ---------- Сохранение ----------

/// Чанк карты в сохранении: маска открытого и цвета (RGB565, RLE, если короче) в base64.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChunkSave {
    pub l: Layer,
    pub x: i32,
    pub z: i32,
    pub d: String,
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn encode64(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        // Без «=»: длина и так известна по числу знаков.
        for k in 0..=c.len() {
            s.push(B64[(n >> (18 - 6 * k) & 63) as usize] as char);
        }
    }
    s
}

fn digit64(b: u8) -> Option<u32> {
    Some(match b {
        b'A'..=b'Z' => b - b'A',
        b'a'..=b'z' => b - b'a' + 26,
        b'0'..=b'9' => b - b'0' + 52,
        b'+' => 62,
        b'/' => 63,
        _ => return None,
    } as u32)
}

fn decode64(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    for c in s.as_bytes().chunks(4) {
        if c.len() < 2 {
            return None;
        }
        let mut n = 0u32;
        for k in 0..4 {
            n = n << 6 | c.get(k).map_or(Some(0), |b| digit64(*b))?;
        }
        for k in 0..c.len() - 1 {
            out.push((n >> (16 - 8 * k)) as u8);
        }
    }
    Some(out)
}

fn to565(c: [u8; 4]) -> u16 {
    (c[0] as u16 >> 3) << 11 | (c[1] as u16 >> 2) << 5 | c[2] as u16 >> 3
}

fn from565(v: u16) -> [u8; 4] {
    let (r, g, b) = ((v >> 11) as u8, (v >> 5 & 63) as u8, (v & 31) as u8);
    [r << 3 | r >> 2, g << 2 | g >> 4, b << 3 | b >> 2, 255]
}

/// Цвет карты хранится в RGB565: так сохранение возвращает ровно то, что было на экране.
pub fn quantize(c: [f32; 3]) -> [u8; 4] {
    let b = c.map(|v| (v.clamp(0.0, 1.0) * 255.0) as u8);
    from565(to565([b[0], b[1], b[2], 255]))
}

fn pack(m: &MapChunk) -> String {
    let mut out: Vec<u8> = m.explored.iter().flat_map(|w| w.to_le_bytes()).collect();
    let colors: Vec<u16> = (0..AREA).filter(|i| m.is(*i)).map(|i| to565(m.colors[i])).collect();
    let mut rle = Vec::new();
    let mut i = 0;
    while i < colors.len() {
        let n = colors[i..].iter().take(255).take_while(|c| **c == colors[i]).count();
        rle.push(n as u8);
        rle.extend(colors[i].to_le_bytes());
        i += n;
    }
    if rle.len() < colors.len() * 2 {
        out.push(1);
        out.extend(rle);
    } else {
        out.push(0);
        out.extend(colors.iter().flat_map(|c| c.to_le_bytes()));
    }
    encode64(&out)
}

fn unpack(s: &str) -> Option<MapChunk> {
    let bytes = decode64(s)?;
    let mut m = MapChunk::default();
    if bytes.len() < WORDS * 8 + 1 {
        return None;
    }
    for (w, b) in m.explored.iter_mut().zip(bytes.as_chunks::<8>().0) {
        *w = u64::from_le_bytes(*b);
    }
    let body = &bytes[WORDS * 8 + 1..];
    let colors: Vec<u16> = if bytes[WORDS * 8] == 1 {
        body.as_chunks::<3>().0.iter().flat_map(|r| std::iter::repeat_n(u16::from_le_bytes([r[1], r[2]]), r[0] as usize)).collect()
    } else {
        body.as_chunks::<2>().0.iter().map(|r| u16::from_le_bytes(*r)).collect()
    };
    let open: Vec<usize> = (0..AREA).filter(|i| m.is(*i)).collect();
    if open.len() != colors.len() {
        return None;
    }
    for (i, c) in open.into_iter().zip(colors) {
        m.colors[i] = from565(c);
    }
    Some(m)
}

// ---------- Очередь пересчёта ----------

/// Откуда берётся цвет колонки (в тестах — поддельный мир).
pub trait Sampler {
    /// `None` — пустота: колонка не открывается.
    fn color(&self, layer: Layer, col: IVec2) -> Option<[u8; 4]>;
}

/// Колонки, которые надо открыть или пересчитать.
#[derive(Resource, Default)]
pub struct ColumnQueue {
    list: VecDeque<(Layer, IVec2)>,
    set: HashSet<(Layer, IVec2)>,
}

impl ColumnQueue {
    pub fn len(&self) -> usize {
        self.list.len()
    }

    pub fn clear(&mut self) {
        self.list.clear();
        self.set.clear();
    }

    /// Открыть колонку (или обновить открытую).
    pub fn push(&mut self, map: &mut MapData, layer: Layer, col: IVec2) {
        if self.set.insert((layer, col)) {
            self.list.push_back((layer, col));
            map.set_dirty(layer, split(col).0, true);
        }
    }

    /// Колонка изменилась: пересчитать её, если она уже открыта.
    pub fn push_changed(&mut self, map: &mut MapData, layer: Layer, col: IVec2) {
        if map.explored(layer, col) {
            self.push(map, layer, col);
        }
    }

    /// Пересчитать часть очереди. Возвращает, сколько колонок посчитано.
    pub fn run(&mut self, map: &mut MapData, s: &impl Sampler, max: usize, time: Duration) -> usize {
        let start = Instant::now();
        let mut n = 0;
        while n < max {
            let Some((layer, col)) = self.list.pop_front() else {
                break;
            };
            self.set.remove(&(layer, col));
            map.write(layer, col, s.color(layer, col));
            n += 1;
            if n.is_multiple_of(TIME_CHECK) && start.elapsed() > time {
                break;
            }
        }
        if n > 0 && self.list.is_empty() {
            for m in map.chunks.values_mut().filter(|m| m.dirty) {
                m.dirty = false;
            }
        }
        n
    }
}

/// Колонки круга радиуса `r` вокруг колонки.
pub fn circle(center: IVec2, r: i32) -> impl Iterator<Item = IVec2> {
    (-r..=r)
        .flat_map(move |dz| (-r..=r).map(move |dx| IVec2::new(dx, dz)))
        .filter(move |d| d.length_squared() <= r * r)
        .map(move |d| center + d)
}

/// Колонка внутри мира (её чанк загружен: мир весь в памяти) и внутри объёма шахты.
pub fn in_world(layer: Layer, col: IVec2) -> bool {
    match layer {
        Layer::Surface => {
            let h = world_half_size() as i32;
            col.cmpge(IVec2::splat(-h)).all() && col.cmplt(IVec2::splat(h)).all()
        }
        Layer::Mine(f) => {
            let p = col_center(col);
            mine::inside(Vec3::new(p.x, mine::level_y(f as usize), p.y))
        }
    }
}

fn col_center(col: IVec2) -> Vec2 {
    col.as_vec2() + 0.5
}

// ---------- Что стоит на поверхности ----------

/// Пальмы, камни, кусты и постройки: колонки, которые они закрывают сверху.
#[derive(Resource, Default)]
pub struct Features {
    cells: HashMap<IVec2, Vec<(Entity, f32, [f32; 3])>>,
    of: HashMap<Entity, Vec<IVec2>>,
}

impl Features {
    /// Диск радиуса `r` с верхом `top` и цветом. Возвращает задетые колонки.
    pub fn add(&mut self, e: Entity, at: Vec2, r: f32, top: f32, color: [f32; 3]) -> Vec<IVec2> {
        let c = column(at);
        let cols: Vec<IVec2> = circle(c, r.ceil() as i32 + 1).filter(|q| *q == c || col_center(*q).distance(at) <= r).collect();
        for q in &cols {
            self.cells.entry(*q).or_default().push((e, top, color));
        }
        self.of.entry(e).or_default().extend(&cols);
        cols
    }

    pub fn remove(&mut self, e: Entity) -> Vec<IVec2> {
        let cols = self.of.remove(&e).unwrap_or_default();
        for q in &cols {
            if let Some(v) = self.cells.get_mut(q) {
                v.retain(|f| f.0 != e);
                if v.is_empty() {
                    self.cells.remove(q);
                }
            }
        }
        cols
    }

    fn top(&self, col: IVec2) -> Option<(f32, [f32; 3])> {
        self.cells.get(&col)?.iter().map(|f| (f.1, f.2)).max_by(|a, b| a.0.total_cmp(&b.0))
    }
}

// ---------- Цвет колонки настоящего мира ----------

/// Особые цвета (вместо среднего цвета текстуры).
pub const PALM: [f32; 3] = [0.20, 0.48, 0.16];
/// Оранжевая крона клёна (средний тон листвы `nature::maple`).
pub const MAPLE: [f32; 3] = [0.88, 0.42, 0.12];
pub const BUSH: [f32; 3] = [0.25, 0.52, 0.15];
pub const WOOD: [f32; 3] = [0.50, 0.36, 0.22];
const THATCH: [f32; 3] = [0.80, 0.67, 0.36];
const SHAFT: [f32; 3] = [0.10, 0.10, 0.11];
const WATER: [f32; 3] = [0.10, 0.42, 0.72];
/// Камень шахты: тона материала `rock_back` (materials.ron).
const MINE_WALL: [f32; 3] = [0.18, 0.184, 0.192];
const MINE_FLOOR: [f32; 3] = [0.42, 0.43, 0.45];
const RAIL: [f32; 3] = [0.45, 0.32, 0.20];

/// Через сколько метров высоты идёт горизонталь и насколько она темнее.
const CONTOUR: f32 = 2.0;
const CONTOUR_DARK: f32 = 0.86;

/// Рельеф: свет с северо-запада (склоны к нему светлые, от него тёмные, до ±32%),
/// выше — светлее, и тёмная линия через каждые `CONTOUR` метров.
pub fn height_shade(h: f32, north: f32, west: f32) -> f32 {
    let slope = ((h - north) * 0.40 + (h - west) * 0.25).clamp(-0.32, 0.32);
    let high = ((h - WATER_Y) * 0.012).clamp(-0.10, 0.18);
    let step = |v: f32| (v / CONTOUR).floor();
    let line = step(h) != step(north) || step(h) != step(west);
    (1.0 + slope + high) * if line { CONTOUR_DARK } else { 1.0 }
}

fn scale(c: [f32; 3], k: f32) -> [f32; 3] {
    c.map(|v| v * k)
}

fn mul(c: [f32; 3], k: [f32; 3]) -> [f32; 3] {
    [c[0] * k[0], c[1] * k[1], c[2] * k[2]]
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

/// Средний цвет картинки (текстуры поверхности), считается один раз при запуске.
pub fn average(img: &Image) -> [f32; 3] {
    let Some(d) = img.data.as_ref().filter(|d| d.len() >= 4) else {
        return [1.0; 3];
    };
    let n = (d.len() / 4) as f32 * 255.0;
    let mut sum = [0.0f32; 3];
    for p in d.as_chunks::<4>().0 {
        for (s, v) in sum.iter_mut().zip(p) {
            *s += *v as f32;
        }
    }
    sum.map(|s| s / n)
}

/// Высота среза шахты для игрока: ступеньками по 2 м, в пределах этажа.
pub fn slice_top(feet: f32) -> f32 {
    let floor = mine::level_y(mine::level_of(feet));
    floor + (((feet - floor) / 2.0).round() * 2.0).clamp(-6.0, 4.0) + SLICE_UP
}

/// Первый камень под `top` в колонке, не ниже `bottom`. `Some(top)` — сама точка среза в камне.
fn mine_scan(top: f32, bottom: f32, solid: impl Fn(f32) -> bool) -> Option<f32> {
    let mut y = top;
    while y >= bottom {
        if solid(y) {
            return Some(y);
        }
        y -= 0.5;
    }
    None
}

/// Цвета из настоящего мира.
pub struct WorldSampler<'a> {
    pub features: &'a Features,
    /// Средний цвет текстуры земли (вершины умножаются на неё).
    pub ground: [f32; 3],
    /// Срез шахты (`slice_top`) на каждом этаже.
    pub slices: [f32; mine::FLOORS],
}

impl WorldSampler<'_> {
    fn surface(&self, col: IVec2) -> [f32; 3] {
        let (x, z) = (col.x, col.y);
        let p = col_center(col);
        if layout::shaft_cell(x, z) {
            return SHAFT;
        }
        if (p - layout::GAZEBO).abs().max_element() < layout::GAZEBO_HALF {
            // Крыша беседки: два ската, один светлее.
            return scale(THATCH, if p.y < layout::GAZEBO.y { 1.08 } else { 0.92 });
        }
        if (p - layout::MINE).abs().max_element() < layout::LIFT_HALF + 1.0 {
            return WOOD;
        }
        let h = terrain::node_height(x, z);
        let north = terrain::node_height(x, z - 1);
        if let Some((_, c)) = self.features.top(col).filter(|f| f.0 > h && (f.0 > WATER_Y || !is_sea(p.x, p.y))) {
            // Деревья и камни: край к свету светлее, противоположный темнее.
            let bare = |d: IVec2| self.features.top(col + d).is_none();
            let k = if bare(IVec2::NEG_Y) || bare(IVec2::NEG_X) {
                1.2
            } else if bare(IVec2::Y) || bare(IVec2::X) {
                0.72
            } else {
                1.0
            };
            return scale(c, k);
        }
        let west = terrain::node_height(x - 1, z);
        let dx = west - terrain::node_height(x + 1, z);
        let dz = north - terrain::node_height(x, z + 1);
        let normal_y = 2.0 / (dx * dx + 4.0 + dz * dz).sqrt();
        let c = terrain::dug_color(x, z, terrain::node_color(x, z, h, normal_y));
        let c = mul(mul(c, self.ground), biome_tint(biome_at(p)));
        if h < WATER_Y && is_sea(p.x, p.y) {
            let deep = ((WATER_Y - h) / 14.0).clamp(0.0, 1.0);
            let water = scale(WATER, 1.0 - deep * 0.45);
            return scale(mix(c, water, 0.5 + 0.45 * deep.sqrt()), 1.0 + (height_shade(h, north, west) - 1.0) * 0.45);
        }
        // Речки и пруды Янтарного Леса.
        if let Some(l) = crate::world::brooks::level_at(p.x, p.y).filter(|&l| h < l) {
            let deep = ((l - h) / 3.0).clamp(0.0, 1.0);
            return scale(mix(c, WATER, 0.6 + 0.3 * deep), 1.0 + (height_shade(h, north, west) - 1.0) * 0.45);
        }
        scale(c, height_shade(h, north, west))
    }

    fn mine(&self, floor: usize, col: IVec2) -> Option<[f32; 3]> {
        let p = col_center(col);
        let (level, top) = (mine::level_y(floor), self.slices[floor]);
        let tint = biome_tint(biome_at(p));
        // Ствол лифта — настил, хотя под ним пустота.
        if layout::in_shaft(p.x, p.y) {
            return Some(WOOD);
        }
        let scan = |p: Vec2| mine_scan(top, level - MINE_DOWN, |y| mine::solid(Vec3::new(p.x, y, p.y)));
        let y = scan(p)?;
        // Край стены к ходу светлее.
        if y >= top {
            let open = |d: Vec2| scan(p + d).is_none_or(|v| v < top);
            let edge = open(Vec2::Y) || open(Vec2::X) || open(Vec2::NEG_Y) || open(Vec2::NEG_X);
            return Some(mul(scale(MINE_WALL, if edge { 1.45 } else { 1.0 }), tint));
        }
        // Свет с северо-запада, как на поверхности: стена бросает тень на пол.
        let (north, west) = (scan(p - Vec2::Y).unwrap_or(y), scan(p - Vec2::X).unwrap_or(y));
        if mine::rail_top(Vec3::new(p.x, y + 0.2, p.y)).is_some() {
            return Some(RAIL);
        }
        // Чем глубже под срезом, тем темнее.
        let k = 1.0 - ((top - y - SLICE_UP) * 0.10).clamp(-0.2, 0.55);
        let light = if north >= top || west >= top { 0.75 } else { 1.0 + ((y - north) * 0.25 + (y - west) * 0.15).clamp(-0.25, 0.25) };
        let k = k * light;
        Some(mul(scale(MINE_FLOOR, k), tint))
    }
}

impl Sampler for WorldSampler<'_> {
    fn color(&self, layer: Layer, col: IVec2) -> Option<[u8; 4]> {
        match layer {
            Layer::Surface => Some(quantize(self.surface(col))),
            Layer::Mine(f) => self.mine(f as usize, col).map(quantize),
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::cell::RefCell;

    /// Мир, где цвет зависит от колонки и слоя; помнит, что спрашивали.
    #[derive(Default)]
    pub struct Fake {
        pub asked: RefCell<Vec<(Layer, IVec2)>>,
        pub bright: u8,
    }

    impl Sampler for Fake {
        fn color(&self, layer: Layer, col: IVec2) -> Option<[u8; 4]> {
            self.asked.borrow_mut().push((layer, col));
            let l = if layer == Layer::Surface { 8 } else { 200 };
            Some(quantize([(col.x & 31) as f32 / 31.0, (col.y & 31) as f32 / 31.0, (l + self.bright) as f32 / 255.0]))
        }
    }

    pub fn open(map: &mut MapData, f: &Fake, layer: Layer, center: IVec2, r: i32) {
        let mut q = ColumnQueue::default();
        for c in circle(center, r) {
            q.push(map, layer, c);
        }
        while q.len() > 0 {
            q.run(map, f, 10_000, Duration::from_secs(9));
        }
    }

    #[test]
    fn reveal_is_a_circle() {
        let mut m = MapData::default();
        let c = IVec2::new(-5, 33);
        open(&mut m, &Fake::default(), Layer::Surface, c, REVEAL_SURFACE);
        assert!(m.explored(Layer::Surface, c + IVec2::X * 40));
        assert!(!m.explored(Layer::Surface, c + IVec2::X * 41));
        assert!(!m.explored(Layer::Surface, c + IVec2::splat(29)));
        assert!(m.explored(Layer::Surface, c + IVec2::splat(28)));
        assert_eq!(m.bounds(Layer::Surface), Some(IRect { min: c - 40, max: c + 40 }));
        assert_eq!(m.color(Layer::Surface, c + IVec2::X * 41), [0; 4]);
    }

    #[test]
    fn only_changed_explored_columns_recompute() {
        let mut m = MapData::default();
        let mut f = Fake::default();
        open(&mut m, &f, Layer::Surface, IVec2::ZERO, 6);
        f.asked.borrow_mut().clear();
        f.bright = 40;
        let mut q = ColumnQueue::default();
        let hit = IVec2::new(2, -1);
        for c in [hit, hit, IVec2::new(100, 0)] {
            q.push_changed(&mut m, Layer::Surface, c);
        }
        let (c, _) = split(hit);
        assert!(m.chunk(Layer::Surface, c).unwrap().dirty);
        let (rev, old) = (m.rev(), m.color(Layer::Surface, hit));
        assert_eq!(q.run(&mut m, &f, 100, Duration::from_secs(1)), 1);
        assert_eq!(*f.asked.borrow(), vec![(Layer::Surface, hit)]);
        assert_ne!(m.color(Layer::Surface, hit), old);
        assert!(m.rev() > rev && !m.chunk(Layer::Surface, c).unwrap().dirty);
        // Ничего не изменилось — ничего не считается.
        assert_eq!(q.run(&mut m, &f, 100, Duration::from_secs(1)), 0);
    }

    #[test]
    fn same_color_does_not_bump_revision() {
        let mut m = MapData::default();
        let f = Fake::default();
        open(&mut m, &f, Layer::Surface, IVec2::ZERO, 3);
        let rev = m.rev();
        open(&mut m, &f, Layer::Surface, IVec2::ZERO, 3);
        assert_eq!(m.rev(), rev);
    }

    #[test]
    fn budget_limits_columns() {
        let mut m = MapData::default();
        let mut q = ColumnQueue::default();
        for c in circle(IVec2::ZERO, 10) {
            q.push(&mut m, Layer::Surface, c);
        }
        let all = q.len();
        assert_eq!(q.run(&mut m, &Fake::default(), 50, Duration::from_secs(9)), 50);
        assert_eq!(q.len(), all - 50);
    }

    #[test]
    fn cave_never_touches_surface() {
        let mut m = MapData::default();
        let f = Fake::default();
        open(&mut m, &f, Layer::Surface, IVec2::ZERO, 8);
        let before = m.to_save();
        open(&mut m, &f, Layer::Mine(0), IVec2::ZERO, 8);
        open(&mut m, &f, Layer::Mine(2), IVec2::ZERO, 8);
        let after: Vec<_> = m.to_save().into_iter().filter(|c| c.l == Layer::Surface).collect();
        assert_eq!(before, after);
        assert_eq!(m.layers(), vec![Layer::Surface, Layer::Mine(0), Layer::Mine(2)]);
        assert_ne!(m.color(Layer::Surface, IVec2::ZERO), m.color(Layer::Mine(0), IVec2::ZERO));
    }

    #[test]
    fn layers_by_height() {
        assert_eq!(Layer::at(Vec3::new(0.0, 16.0, 0.0)), Layer::Surface);
        // Самое глубокое копание с поверхности шахтой не становится.
        assert_eq!(Layer::at(Vec3::new(0.0, 0.5 - terrain::MAX_DIG, 0.0)), Layer::Surface);
        for f in 0..mine::FLOORS {
            assert_eq!(Layer::at(Vec3::Y * mine::level_y(f)), Layer::Mine(f as u8));
            assert_eq!(slice_top(mine::level_y(f) + 0.3), mine::level_y(f) + SLICE_UP);
        }
    }

    #[test]
    fn mine_slice_finds_floor_wall_and_void() {
        assert_eq!(mine_scan(2.0, -8.0, |y| y <= 0.0), Some(0.0));
        assert_eq!(mine_scan(2.0, -8.0, |_| true), Some(2.0));
        assert_eq!(mine_scan(2.0, -8.0, |_| false), None);
        let mut m = MapData::default();
        m.write(Layer::Mine(0), IVec2::ZERO, None);
        assert!(!m.explored(Layer::Mine(0), IVec2::ZERO) && m.chunk_count() == 0);
    }

    #[test]
    fn shading_is_limited() {
        let h = WATER_Y + 0.5;
        let flat = height_shade(h, h, h);
        assert!((flat - 1.0).abs() < 0.02);
        assert!(height_shade(h + 0.3, h, h) > flat + 0.05, "склон к свету светлее");
        assert!(height_shade(h, h + 0.3, h) < flat - 0.05, "склон от света темнее");
        for (a, b) in [(50.0, 5.0), (0.0, 50.0)] {
            assert!((0.45..=1.5).contains(&height_shade(a, b, b)));
        }
        assert!(height_shade(16.01, 15.99, 15.99) < height_shade(16.51, 16.49, 16.49), "горизонталь темнее");
    }

    #[test]
    fn save_roundtrip_and_empty() {
        let mut m = MapData::default();
        let f = Fake::default();
        open(&mut m, &f, Layer::Surface, IVec2::new(-40, 12), 25);
        open(&mut m, &f, Layer::Mine(1), IVec2::new(3, 3), 5);
        // Одноцветный чанк сжимается.
        for c in circle(IVec2::splat(500), 5) {
            m.write(Layer::Surface, c, Some(quantize([0.5, 0.2, 0.1])));
        }
        let text = ron::to_string(&m).expect("пишется");
        let back: MapData = ron::from_str(&text).expect("читается");
        assert_eq!(back, m);
        assert!(!text.contains('\n'));
        let empty: MapData = ron::from_str("[]").expect("пустая карта");
        assert_eq!(empty, MapData::default());
        // Испорченный чанк пропускается.
        let bad = ChunkSave { l: Layer::Surface, x: 0, z: 0, d: "мусор".into() };
        assert_eq!(MapData::from_save(&[bad]).chunk_count(), 0);
    }

    #[test]
    fn base64_all_lengths() {
        for n in 0..10u8 {
            let v: Vec<u8> = (0..n).map(|i| i.wrapping_mul(97)).collect();
            assert_eq!(decode64(&encode64(&v)), Some(v));
        }
    }

    #[test]
    fn features_come_and_go() {
        let mut w = World::new();
        let (a, b) = (w.spawn_empty().id(), w.spawn_empty().id());
        let mut f = Features::default();
        let cols = f.add(a, Vec2::new(0.5, 0.5), 2.0, 20.0, PALM);
        assert!(cols.contains(&IVec2::new(2, 0)) && !cols.contains(&IVec2::new(2, 2)));
        f.add(b, Vec2::new(0.5, 0.5), 0.1, 18.0, BUSH);
        assert_eq!(f.top(IVec2::ZERO), Some((20.0, PALM)));
        f.remove(a);
        assert_eq!(f.top(IVec2::ZERO), Some((18.0, BUSH)));
        assert_eq!(f.top(IVec2::new(2, 0)), None);
    }
}
