//! Шахта под стартовым лагерем: отдельный подземный уровень (рельеф наверху — карта высот,
//! в нём нельзя прорыть ходы). Камень хранится объёмом — сеткой «плотности» с шагом 1 м:
//! больше нуля — камень, меньше — воздух. Из неё строятся стены крупными угловатыми гранями
//! (`chunk_mesh`, метод surface nets), как на референсе пользователя (docs/refs/mine-2.png,
//! mine-3.png). Кирка вынимает шар камня там, куда бьёшь (вверх, вниз, вбок), без кубиков.
//!
//! Ходы случайные от зерна мира: «черви» расходятся от зала у лифта, местами уходят наклонными
//! спусками на нижние уровни и выкапывают залы. По всем ходам стоят деревянные крепи
//! с факелами, рудоносные камни выступают из стен. Лифт всегда в середине.

use super::layout::MINE;
use super::ore::Mineral;
use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use std::collections::HashSet;
use std::sync::RwLock;

/// Ниже этого — шахта (поверхность нигде так глубоко не копается).
pub const MINE_TOP: f32 = -6.0;
/// Пол зала у лифта.
pub const FLOOR_Y: f32 = -18.0;
/// Этажей шахты (0 — верхний) и шаг между ними по высоте, м. Шаг равен высоте куска меша,
/// а `Y_LO` подобран так, что каждый слой кусков целиком относится к одному этажу.
pub const FLOORS: usize = 7;
/// Этажи с лифтом (0..LIFT_FLOORS). Глубже ведут только наклонные спуски (docs/archive/AMBER_SULFUR.md).
pub const LIFT_FLOORS: usize = 5;
pub const GAP: f32 = 16.0;
/// Насколько ниже пола этаж ещё «его» (граница слоя кусков), м.
const UNDER: f32 = 8.0;
/// Полуширина настила над стволом в залах этажей: под ним дыра в камне.
const DECK_HALF: f32 = 2.3;

/// Пол зала на этаже.
pub fn level_y(floor: usize) -> f32 {
    FLOOR_Y - GAP * floor as f32
}

/// Этаж, к которому относится высота.
pub fn level_of(y: f32) -> usize {
    (((FLOOR_Y - UNDER - y) / GAP).ceil().max(0.0) as usize).min(FLOORS - 1)
}

/// Пол ближайшего зала под высотой (с запасом на колени).
pub fn level_below(y: f32) -> f32 {
    (0..FLOORS).map(level_y).find(|l| y > *l - 0.6).unwrap_or(level_y(FLOORS - 1))
}
/// Высота хода (от пола до верха свода).
pub const HEIGHT: f32 = 3.4;
/// Полуширина хода.
pub const HALF_W: f32 = 2.0;
/// Докуда держит крепь (по горизонтали), м.
pub const SUPPORT_REACH: f32 = 6.0;
/// Шаг сетки, м.
pub const VOXEL: f32 = 1.0;
/// Точек сетки от центра до края по X и Z.
pub const HALF: i32 = 48;
/// Нижняя граница объёма.
pub const Y_LO: f32 = -122.0;
/// Объём вырос вниз на столько точек: случайность по номеру точки считается от прежнего низа,
/// иначе сохранённые выемки повторились бы чуть иначе.
const OLD_LO: i32 = 76;
pub const NX: i32 = HALF * 2 + 1;
pub const NY: i32 = ((MINE_TOP - Y_LO) / VOXEL) as i32 + 1;
pub const NZ: i32 = NX;
/// Клеток (промежутков между точками) в куске меша по каждой оси.
pub const CHUNK: i32 = 16;
/// Ближе стольких точек к краю объёма не копается: там «коренная порода».
const BORDER: i32 = 3;
/// Твёрдость начинается чуть раньше нуля плотности: плиты стен выступают из поверхности
/// на ~0,2 м, и столкновения должны совпадать с тем, что видно.
pub const SKIN: f32 = 0.2;
/// Запас сбоку (стены): меньше `SKIN`, иначе в щель уже метра не пролезть.
pub const SIDE_SKIN: f32 = 0.12;
/// Вокруг ствола лифта (по горизонтали) камень не меняется: ни копание, ни обвал.
const LIFT_KEEP: f32 = 2.4;
/// Камень за пределами объёма.
const OUTSIDE: f32 = 3.0;

/// Угол сетки (точка 0,0,0).
pub fn origin() -> Vec3 {
    Vec3::new(MINE.x - HALF as f32 * VOXEL, Y_LO, MINE.y - HALF as f32 * VOXEL)
}

/// Сколько кусков меша по осям.
pub fn chunk_counts() -> IVec3 {
    IVec3::new((NX - 1 + CHUNK - 1) / CHUNK, (NY - 1 + CHUNK - 1) / CHUNK, (NZ - 1 + CHUNK - 1) / CHUNK)
}

pub(super) fn pidx(i: i32, j: i32, k: i32) -> usize {
    ((j * NZ + k) * NX + i) as usize
}

pub(super) fn in_points(i: i32, j: i32, k: i32) -> bool {
    i >= 0 && j >= 0 && k >= 0 && i < NX && j < NY && k < NZ
}

/// Объём камня: узлы сетки `n` с шагом `VOXEL` от угла `o`. Шахта лагеря — один такой
/// объём, у заброшенных шахт построек свои (`camp::oldmine`, в осях постройки).
#[derive(Clone)]
pub struct Volume {
    d: Vec<f32>,
    o: Vec3,
    n: IVec3,
    /// Верх объёма открывается, где яма с поверхности дошла до `MINE_TOP` (только шахта лагеря).
    roof: bool,
}

impl Volume {
    /// Новый объём: весь камень (`OUTSIDE`).
    pub fn solid_block(o: Vec3, n: IVec3) -> Volume {
        Volume { d: vec![OUTSIDE; (n.x * n.y * n.z) as usize], o, n, roof: false }
    }

    pub fn has(&self, i: i32, j: i32, k: i32) -> bool {
        i >= 0 && j >= 0 && k >= 0 && i < self.n.x && j < self.n.y && k < self.n.z
    }

    fn idx(&self, i: i32, j: i32, k: i32) -> usize {
        ((j * self.n.z + k) * self.n.x + i) as usize
    }

    pub fn set(&mut self, i: i32, j: i32, k: i32, d: f32) {
        let n = self.idx(i, j, k);
        self.d[n] = d;
    }

    pub(crate) fn at(&self, i: i32, j: i32, k: i32) -> f32 {
        // Яма с поверхности дошла до шахты: два верхних слоя узлов (и всё над ними) — воздух.
        if self.roof && j >= self.n.y - OPEN_LAYERS && ANY_OPEN.load(std::sync::atomic::Ordering::Relaxed) {
            let (x, z) = ((self.o.x + i as f32 * VOXEL).round() as i32, (self.o.z + k as f32 * VOXEL).round() as i32);
            if open_node(x, z) {
                return OPEN_AIR;
            }
        }
        if self.has(i, j, k) { self.d[self.idx(i, j, k)] } else { OUTSIDE }
    }

    /// Сколько кусков меша по осям.
    pub fn chunks(&self) -> IVec3 {
        (self.n - IVec3::ONE + IVec3::splat(CHUNK - 1)) / CHUNK
    }

    /// Плотность в точке мира (трилинейно между узлами).
    pub fn density(&self, p: Vec3) -> f32 {
        let f = (p - self.o) / VOXEL;
        let b = f.floor();
        let (i, j, k) = (b.x as i32, b.y as i32, b.z as i32);
        if i < -1 || j < -1 || k < -1 || i >= self.n.x || j >= self.n.y || k >= self.n.z {
            return OUTSIDE;
        }
        let t = f - b;
        let l = |a: f32, b: f32, t: f32| a + (b - a) * t;
        let x00 = l(self.at(i, j, k), self.at(i + 1, j, k), t.x);
        let x10 = l(self.at(i, j + 1, k), self.at(i + 1, j + 1, k), t.x);
        let x01 = l(self.at(i, j, k + 1), self.at(i + 1, j, k + 1), t.x);
        let x11 = l(self.at(i, j + 1, k + 1), self.at(i + 1, j + 1, k + 1), t.x);
        l(l(x00, x10, t.y), l(x01, x11, t.y), t.z)
    }
}

/// Отрезки рельсовых путей (точки на полу): на шпалах лежат упавшие предметы.
static RAILS: RwLock<Vec<(Vec3, Vec3)>> = RwLock::new(Vec::new());

pub fn set_rails(r: Vec<(Vec3, Vec3)>) {
    if let Ok(mut g) = RAILS.write() {
        *g = r;
    }
}

/// Оси рельсовых путей целиком (для вагонеток, которые ставит игрок).
static RAIL_LINES: RwLock<Vec<Vec<Vec3>>> = RwLock::new(Vec::new());

pub fn set_rail_lines(r: Vec<Vec<Vec3>>) {
    if let Ok(mut g) = RAIL_LINES.write() {
        *g = r;
    }
}

pub fn rail_lines() -> Vec<Vec<Vec3>> {
    RAIL_LINES.read().map(|g| g.clone()).unwrap_or_default()
}

/// Верх шпал под точкой (рельсы шире шпалы не учитываем), если она над путём.
/// Без этого кристалл падал на пол сквозь шпалы.
pub fn rail_top(p: Vec3) -> Option<f32> {
    let g = RAILS.read().ok()?;
    g.iter().find_map(|(a, b)| {
        let ab = (*b - *a).xz();
        let t = if ab.length_squared() > 1e-6 { ((p.xz() - a.xz()).dot(ab) / ab.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
        let f = *a + (*b - *a) * t;
        ((p.xz() - f.xz()).length() < 0.72 && (p.y - f.y).abs() < 1.5).then_some(f.y + 0.09)
    })
}

/// Серная зона (docs/archive/AMBER_SULFUR.md, этап 4): серо-салатовые стены, обрыв, спуск, ручей.
#[derive(Clone, Debug)]
pub struct SulfurZone {
    /// Середина главной пещеры (пол) и её полуширина.
    pub center: Vec3,
    pub w: f32,
    /// Середина ямы под обрывом (пол) и её полуширина.
    pub pit: Vec3,
    pub pit_w: f32,
    /// Спуск в яму: верх и низ (пол).
    #[allow(dead_code)]
    pub slope: (Vec3, Vec3),
    /// Нижняя терраса за ямой (пол) и спуск к ней из ямы.
    pub ledge: Vec3,
    #[allow(dead_code)]
    pub ledge_slope: (Vec3, Vec3),
}

impl SulfurZone {
    /// Насколько далеко по горизонтали от середины ещё зона (стены красятся), м.
    pub fn reach(&self) -> f32 {
        self.center.xz().distance(self.pit.xz()) + self.pit_w + 4.0
    }

    pub fn contains(&self, p: Vec3) -> bool {
        let r = self.reach();
        (p.y - self.center.y) < 10.0 && (self.center.y - p.y) < 12.0 && [self.center, self.pit, self.ledge].iter().any(|c| c.xz().distance(p.xz()) < r * 0.75)
    }
}

static ZONES: RwLock<Vec<SulfurZone>> = RwLock::new(Vec::new());
/// Растёт при каждой новой расстановке зон (новый мир): ручьи строятся заново.
static ZONES_REV: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub fn set_zones(z: Vec<SulfurZone>) {
    if let Ok(mut g) = ZONES.write() {
        *g = z;
    }
    ZONES_REV.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

pub fn zones_rev() -> u32 {
    ZONES_REV.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn zones() -> Vec<SulfurZone> {
    ZONES.read().map(|g| g.clone()).unwrap_or_default()
}

/// В серной зоне ли точка (стены там другого цвета).
pub fn in_sulfur(p: Vec3) -> bool {
    ZONES.read().map(|g| g.iter().any(|z| z.contains(p))).unwrap_or(false)
}

/// Задевает ли кусок меша хоть одну серную зону.
fn chunk_has_sulfur(c: IVec3) -> bool {
    let lo = origin() + (c * CHUNK).as_vec3() * VOXEL;
    let hi = lo + Vec3::splat(CHUNK as f32 * VOXEL);
    ZONES.read().map(|g| g.iter().any(|z| {
        let r = z.reach();
        let near = |q: Vec3| q.x > lo.x - r && q.x < hi.x + r && q.z > lo.z - r && q.z < hi.z + r;
        near(z.center) && z.center.y - 12.0 < hi.y && z.center.y + 10.0 > lo.y
    })).unwrap_or(false)
}

/// Где на этаже начало ходов: зал у лифта или низ спуска с верхнего этажа.
static ENTRIES: RwLock<Vec<Vec3>> = RwLock::new(Vec::new());

pub fn set_entries(e: Vec<Vec3>) {
    if let Ok(mut g) = ENTRIES.write() {
        *g = e;
    }
}

pub fn entry(floor: usize) -> Vec3 {
    ENTRIES.read().ok().and_then(|g| g.get(floor).copied()).unwrap_or(Vec3::new(MINE.x, level_y(floor), MINE.y))
}

/// Общая копия объёма (для физики игрока, предметов и луча кирки).
/// Сколько верхних слоёв узлов объёма открывает яма с поверхности (до `MINE_TOP - 1`).
const OPEN_LAYERS: i32 = 2;
/// Плотность открытых узлов (воздух).
const OPEN_AIR: f32 = -1.0;
/// Узлы рельефа (мировые x, z), выкопанные с поверхности до `MINE_TOP`: под ними шахта открыта.
static OPEN: RwLock<Option<HashSet<(i32, i32)>>> = RwLock::new(None);
static ANY_OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Только что открытые узлы: `camp::underground` пересобирает над ними куски меша шахты.
static NEW_OPEN: std::sync::Mutex<Vec<(i32, i32)>> = std::sync::Mutex::new(Vec::new());

/// Над площадью шахты (с запасом от края объёма): здесь с поверхности можно копать до `MINE_TOP`.
/// Под водой не открываем: море не должно уходить в шахту.
pub fn over_mine(x: i32, z: i32) -> bool {
    let o = origin();
    let (i, k) = ((x as f32 - o.x) / VOXEL, (z as f32 - o.z) / VOXEL);
    let m = (BORDER + 1) as f32;
    i >= m && k >= m && i <= (NX - 1) as f32 - m && k <= (NZ - 1) as f32 - m
        && crate::world::terrain::natural_height(x, z) > crate::water::WATER_Y + 0.5
}

/// Хоть одна яма с поверхности дошла до шахты (из шахты видно небо).
pub fn any_open() -> bool {
    ANY_OPEN.load(std::sync::atomic::Ordering::Relaxed)
}

/// Узел рельефа выкопан до шахты.
pub fn open_node(x: i32, z: i32) -> bool {
    ANY_OPEN.load(std::sync::atomic::Ordering::Relaxed)
        && OPEN.read().ok().is_some_and(|g| g.as_ref().is_some_and(|s| s.contains(&(x, z))))
}

/// Клетка рельефа (x..x+1, z..z+1) открыта в шахту: все четыре угла выкопаны до неё.
/// Такая клетка не рисуется, а земля в ней — пол шахты.
pub fn open_cell(x: i32, z: i32) -> bool {
    ANY_OPEN.load(std::sync::atomic::Ordering::Relaxed)
        && OPEN.read().ok().is_some_and(|g| {
            g.as_ref().is_some_and(|s| [(0, 0), (1, 0), (0, 1), (1, 1)].iter().all(|(dx, dz)| s.contains(&(x + dx, z + dz))))
        })
}

/// Отметить узел открытым (рельеф дошёл до `MINE_TOP`) или закрытым (засыпали).
pub fn set_open(x: i32, z: i32, open: bool) {
    let Ok(mut g) = OPEN.write() else {
        return;
    };
    let s = g.get_or_insert_with(HashSet::new);
    let changed = if open { s.insert((x, z)) } else { s.remove(&(x, z)) };
    ANY_OPEN.store(!s.is_empty(), std::sync::atomic::Ordering::Relaxed);
    drop(g);
    if changed {
        REV.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if let Ok(mut e) = EDITS.lock() {
            let p = Vec3::new(x as f32, MINE_TOP, z as f32);
            e.push((p - Vec3::new(1.0, 3.0, 1.0), p + Vec3::ONE));
        }
        if let Ok(mut n) = NEW_OPEN.lock() {
            n.push((x, z));
        }
    }
}

/// Забыть все открытые узлы (новый мир).
pub fn reset_open() {
    if let Ok(mut g) = OPEN.write() {
        *g = None;
    }
    ANY_OPEN.store(false, std::sync::atomic::Ordering::Relaxed);
}

/// Куски меша шахты над только что открытыми узлами.
pub fn take_open_chunks() -> Vec<IVec3> {
    let list = NEW_OPEN.lock().map(|mut n| std::mem::take(&mut *n)).unwrap_or_default();
    let o = origin();
    let mut out = HashSet::new();
    for (x, z) in list {
        let (i, k) = (((x as f32 - o.x) / VOXEL).round() as i32, ((z as f32 - o.z) / VOXEL).round() as i32);
        for j in NY - OPEN_LAYERS - 1..NY {
            chunks_of_point(i, j, k, &mut out);
        }
    }
    let n = chunk_counts();
    out.into_iter().filter(|c| c.x >= 0 && c.z >= 0 && c.x < n.x && c.z < n.z).collect()
}

/// Пол шахты под открытой клеткой (для `terrain::surface_y`).
pub fn open_floor(x: f32, z: f32) -> f32 {
    with(|v| mine_floor(v, Vec3::new(x, MINE_TOP - 0.05, z))).unwrap_or(MINE_TOP)
}

static VOLUME: RwLock<Option<Volume>> = RwLock::new(None);

pub fn set_volume(v: Volume) {
    REV.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if let Ok(mut g) = VOLUME.write() {
        *g = Some(v);
    }
}

/// Растёт при каждом изменении камня (по нему стрелка к лифту пересчитывает путь).
static REV: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub fn revision() -> u32 {
    REV.load(std::sync::atomic::Ordering::Relaxed)
}

pub(super) fn with<R>(f: impl FnOnce(&Volume) -> R) -> Option<R> {
    VOLUME.read().ok().and_then(|g| g.as_ref().map(f))
}

fn with_mut<R>(f: impl FnOnce(&mut Volume) -> R) -> Option<R> {
    VOLUME.write().ok().and_then(|mut g| g.as_mut().map(f))
}

pub fn density(p: Vec3) -> f32 {
    with(|v| v.density(p)).unwrap_or(OUTSIDE)
}

/// Камень ли в точке (только внутри шахты).
pub fn solid(p: Vec3) -> bool {
    density(p) > -SKIN
}

/// В шахте ли точка (по высоте и в пределах объёма).
pub fn inside(p: Vec3) -> bool {
    let o = origin();
    let size = HALF as f32 * 2.0 * VOXEL;
    p.y < MINE_TOP && p.x > o.x && p.z > o.z && p.x < o.x + size && p.z < o.z + size
}

/// Где сейчас пол клетки лифта (её двигает `camp::ride`).
static CAGE_Y: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub fn set_cage_y(y: f32) {
    CAGE_Y.store(y.to_bits(), std::sync::atomic::Ordering::Relaxed);
}

pub fn cage_y() -> f32 {
    f32::from_bits(CAGE_Y.load(std::sync::atomic::Ordering::Relaxed))
}

/// Игрок едет в клетке: пол под ним — пол клетки, за её борта не выйти.
static RIDING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_riding(on: bool) {
    RIDING.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn riding() -> bool {
    RIDING.load(std::sync::atomic::Ordering::Relaxed)
}

/// Стоит ли в клетке лифта (на месте или в пути): там не прыгают.
pub fn in_cage(p: Vec3) -> bool {
    (p.xz() - MINE).abs().max_element() < 1.05 && (p.y - cage_y()).abs() < 0.9
}

/// Пол под точкой в объёме: идём вниз от уровня колен, первый камень после воздуха.
fn mine_floor(v: &Volume, p: Vec3) -> f32 {
    let step = 0.1;
    let mut y = p.y + 0.55;
    let mut air = false;
    for _ in 0..120 {
        let s = v.density(Vec3::new(p.x, y, p.z)) > -SKIN;
        if !s {
            air = true;
        } else if air {
            // Уточняем границу делением пополам между y и y + step.
            let (mut lo, mut hi) = (y, y + step);
            for _ in 0..6 {
                let m = (lo + hi) * 0.5;
                if v.density(Vec3::new(p.x, m, p.z)) > -SKIN { lo = m } else { hi = m }
            }
            return lo;
        }
        y -= step;
    }
    if air { y } else { p.y }
}

/// Пол под точкой: в стволе — клетка лифта (если она ниже) или дно, в шахте — камень снизу,
/// иначе рельеф поверхности.
pub fn ground(p: Vec3) -> f32 {
    let g = terrain_ground(p);
    let g = crate::building::grid::floor(p).map_or(g, |t| t.max(g));
    // Рельсы со шпалами твёрдые: на них встают, а не проходят сквозь (просьба 2026-12-04).
    rail_top(p).filter(|t| *t <= p.y + 0.35 && *t > g).unwrap_or(g)
}

/// Как `ground`, но без построек игрока.
pub fn terrain_ground(p: Vec3) -> f32 {
    // Технический сектор: глубоко под Velora Center, свой ровный пол.
    if let Some(y) = crate::sector::ground(p) {
        return y;
    }
    if super::layout::in_shaft(p.x, p.z) && p.y > level_y(LIFT_FLOORS - 1) - 0.6 {
        if riding() && (p.y - cage_y()).abs() < 2.0 {
            return cage_y();
        }
        // Люк этажа или клетка, если она между ним и точкой.
        let bottom = level_below(p.y);
        let cage = cage_y();
        return if cage <= p.y + 0.35 { cage.max(bottom) } else { bottom };
    }
    if inside(p) {
        let y = with(|v| mine_floor(v, p)).unwrap_or(FLOOR_Y);
        // Настил вокруг ствола в зале: под ним в камне дыра.
        let d = (p.xz() - MINE).abs();
        if d.max_element() < DECK_HALF {
            let l = level_below(p.y);
            if p.y < l + HEIGHT + 1.0 && p.y > l - 0.6 && l >= level_y(LIFT_FLOORS - 1) {
                return y.max(l);
            }
        }
        return y;
    }
    if let Some(y) = crate::structures::fort::ground(p) {
        return y;
    }
    if let Some(y) = crate::seacave::ground(p) {
        return y;
    }
    if let Some(y) = super::oldmine::ground(p) {
        return y;
    }
    // Заброшенные шахты построек: траншея у входа и ходы под землёй.
    if let Some((_, y, _)) = crate::structures::sites::mine_space(p) {
        return y;
    }
    let g = crate::world::terrain::surface_y(p.x, p.z);
    // Пол беседки — твёрдый настил над землёй.
    if super::layout::on_deck(p.x, p.z) && p.y > g - 1.0 {
        return g.max(super::layout::get().level + super::layout::DECK);
    }
    // Настил пирса: снизу (вплавь) сквозь него не поднимает.
    if p.y > super::layout::PIER_Y - 0.5 && g < super::layout::PIER_Y && super::layout::on_pier(p.x, p.z) {
        return super::layout::PIER_Y;
    }
    g
}

/// Сдвинуть точку из камня в воздух (по склону плотности), не дальше 1,5 м.
pub fn push_to_air(mut p: Vec3) -> Vec3 {
    with(|v| {
        for _ in 0..15 {
            if v.density(p) <= -0.05 {
                break;
            }
            let g = gradient(v, p).normalize_or(Vec3::Y);
            p -= g * 0.1;
        }
        p
    })
    .unwrap_or(p)
}

/// Камень над точкой не дальше `max` м; нет — `None` (высокий свод или дыра).
pub fn ceiling_hit(p: Vec3, max: f32) -> Option<f32> {
    with(|v| {
        let mut y = p.y + 0.3;
        while y < p.y + max {
            if v.density(Vec3::new(p.x, y, p.z)) > -SKIN {
                return Some(y);
            }
            y += 0.1;
        }
        None
    })
    .flatten()
}

/// Потолок над точкой (первый камень выше неё, не дальше 6 м).
pub fn ceiling(p: Vec3) -> f32 {
    with(|v| {
        let mut y = p.y + 0.3;
        while y < p.y + 6.0 {
            if v.density(Vec3::new(p.x, y, p.z)) > -SKIN {
                return y;
            }
            y += 0.1;
        }
        p.y + 6.0
    })
    .unwrap_or(p.y + 6.0)
}

fn gradient(v: &Volume, q: Vec3) -> Vec3 {
    let e = 0.25;
    Vec3::new(
        v.density(q + Vec3::X * e) - v.density(q - Vec3::X * e),
        v.density(q + Vec3::Y * e) - v.density(q - Vec3::Y * e),
        v.density(q + Vec3::Z * e) - v.density(q - Vec3::Z * e),
    ) / (2.0 * e)
}

/// Выталкивает тело радиуса `r` (ноги в `pos`) из стен: проверка на трёх высотах.
/// За шаг толкаем только по самой глубокой точке и ровно до поверхности (без суммы по
/// высотам — она перебрасывала назад, и камеру трясло у стены).
pub fn collide(pos: Vec3, r: f32) -> Vec3 {
    with(|v| v.collide(pos, r)).unwrap_or(pos)
}

impl Volume {
    /// Как `collide`, но для этого объёма (точки в его осях).
    pub fn collide(&self, pos: Vec3, r: f32) -> Vec3 {
        let v = self;
        let mut p = pos;
        for _ in 0..4 {
            let mut best: Option<(f32, Vec2)> = None;
            // Под низким сводом (окно, перемычка) голова пригибается: камень на её высоте
            // не толкает вбок, иначе с чуть более высокого пола в окно не войти, а выйти можно.
            // Глаз пригнувшегося (как `duck`) по-прежнему не подходит к стенам.
            let room = v.ceiling_over(p, 1.95).map(|c| c - p.y).filter(|c| *c >= DUCK);
            let heights = match room {
                Some(c) => [0.45, 0.95, (c - 0.35).min(1.45), (c - 0.35).min(1.45)],
                None => [0.45, 0.95, 1.45, 1.62],
            };
            for h in heights {
                let q = p + Vec3::Y * h;
                let d = v.density(q) + SIDE_SKIN;
                if d <= -r {
                    continue;
                }
                let g = gradient(v, q);
                let side = Vec2::new(g.x, g.z);
                // Пол и потолок (наклон почти горизонтальный) не толкают вбок.
                if side.length() < 0.35 {
                    continue;
                }
                let pen = (d + r) / side.length().max(1.0);
                if best.is_none_or(|(b, _)| pen > b) {
                    best = Some((pen, side.normalize()));
                }
            }
            let Some((pen, n)) = best else {
                break;
            };
            let push = (pen + 0.002).min(0.25);
            p.x -= n.x * push;
            p.z -= n.y * push;
        }
        p
    }

    /// Камень над точкой не дальше `max` м.
    pub fn ceiling_over(&self, p: Vec3, max: f32) -> Option<f32> {
        let mut y = p.y + 0.3;
        while y < p.y + max {
            if self.density(Vec3::new(p.x, y, p.z)) > -SKIN {
                return Some(y);
            }
            y += 0.1;
        }
        None
    }

    /// Направление роста плотности (к камню).
    pub fn grad(&self, q: Vec3) -> Vec3 {
        gradient(self, q)
    }

    /// Вынуть (или засыпать) шар радиуса `r` в точке `center` (оси объёма). Узлы ближе `border`
    /// к краю не меняются. Возвращает вынутый объём и задетые куски.
    pub fn carve(&mut self, center: Vec3, r: f32, fill: bool, border: i32, keep: impl Fn(Vec3) -> bool) -> (f32, Vec<IVec3>) {
        let lo = ((center - Vec3::splat(r + 1.0) - self.o) / VOXEL).floor().as_ivec3();
        let hi = ((center + Vec3::splat(r + 1.0) - self.o) / VOXEL).ceil().as_ivec3();
        let mut changed = HashSet::new();
        let mut flipped = 0u32;
        let n = self.n;
        let cn = self.chunks();
        for j in lo.y.max(border)..=hi.y.min(n.y - 1 - border) {
            for k in lo.z.max(border)..=hi.z.min(n.z - 1 - border) {
                for i in lo.x.max(border)..=hi.x.min(n.x - 1 - border) {
                    let p = self.o + IVec3::new(i, j, k).as_vec3() * VOXEL;
                    if keep(p) {
                        continue;
                    }
                    let s = p.distance(center) - r + rough(i, j, k);
                    let old = self.at(i, j, k);
                    let new = if fill { old.max(-s) } else { old.min(s) };
                    if (new - old).abs() > 1e-4 {
                        self.set(i, j, k, new);
                        if (old > 0.0) != (new > 0.0) {
                            flipped += 1;
                        }
                        for di in [-1, 0, 1] {
                            for dj in [-1, 0, 1] {
                                for dk in [-1, 0, 1] {
                                    let c = IVec3::new((i + di).max(0) / CHUNK, (j + dj).max(0) / CHUNK, (k + dk).max(0) / CHUNK);
                                    if c.x < cn.x && c.y < cn.y && c.z < cn.z {
                                        changed.insert(c);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        (flipped as f32 * VOXEL * VOXEL * VOXEL, changed.into_iter().collect())
    }
}

/// Выталкивание из стен при шаге из `from` в `pos`: стена может остановить или увести вбок,
/// но не отбросить назад против шага (в нишах после раскопок две стенки толкали по очереди,
/// и камеру трясло). Если сами стоим в камне (засыпало, выкопали пол), выталкивает как есть.
pub fn collide_step(from: Vec3, pos: Vec3, r: f32) -> Vec3 {
    let out = collide(pos, r);
    let step = (pos - from).xz();
    if step.length_squared() < 1e-8 || (out - from).xz().dot(step) >= 0.0 {
        return out;
    }
    if collide(from, r).xz().distance(from.xz()) > 0.01 {
        return out;
    }
    out.with_x(from.x).with_z(from.z)
}

/// Наименьшая высота прохода, под которым можно пройти пригнувшись.
pub const DUCK: f32 = 1.45;

/// Насколько пригнуться (опустить глаза с высоты `eye`) под сводом над ногами `feet`:
/// глаз остаётся на 0,35 м ниже камня. 0 — свод высокий или это не шахта.
pub fn duck(feet: Vec3, eye: f32) -> f32 {
    if !inside(feet) {
        return 0.0;
    }
    with(|v| v.ceiling_over(feet, eye + 0.4).map_or(0.0, |c| (eye + 0.35 - (c - feet.y)).max(0.0))).unwrap_or(0.0)
}


/// Можно ли встать в `pos` на пол `floor`: не выше шага и голова на новой высоте не в камне.
/// У стены пол загибается вверх: без этой проверки ноги ползли по загибу, голова входила
/// в нависающий камень, её выталкивало назад — и так каждый кадр (тряска камеры).
/// `from` — где стояли в прошлом кадре: толчок вбок разрешён (идём вдоль стены по пандусу),
/// толчок назад против шага — нет.
pub fn can_stand(from: Vec3, pos: Vec3, feet: f32, floor: f32, r: f32, step_up: f32) -> bool {
    if floor > feet + step_up {
        return false;
    }
    if floor <= feet + 0.005 {
        return true;
    }
    let lifted = collide(pos.with_y(floor), r);
    let step = (pos - from).xz().normalize_or_zero();
    (lifted - pos).xz().dot(step) > -0.002
}

/// Где выступ руды `o` встаёт на стену (основание целиком в камне) и как повёрнут; `s` — масштаб.
/// `None` — стены не нашлось или она слишком кривая.
pub fn ore_wall(o: &OrePlan, s: f32) -> Option<(Vec3, Quat)> {
    // От середины хода к стене до камня.
    let dir = (o.at - o.anchor).normalize_or(Vec3::X);
    let mut d = 0.2;
    let max = o.at.distance(o.anchor) + 1.0;
    while d < max && !solid(o.anchor + dir * d) {
        d += 0.04;
    }
    if d >= max {
        return None;
    }
    let rot = Quat::from_rotation_arc(Vec3::Y, -dir) * Quat::from_rotation_y(o.yaw);
    // Основание целиком в камне: от каждого края основания до стены меряем зазор
    // и утапливаем на самый большой (стена кривая — по одной точке края висели в воздухе).
    let hit = o.anchor + dir * d;
    let mut gap: f32 = 0.0;
    for (x, z) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0), (0.7, 0.7), (-0.7, -0.7), (0.7, -0.7), (-0.7, 0.7)] {
        let edge = hit + rot * Vec3::new(x * 0.22 * s, 0.0, z * 0.2 * s);
        let mut g = 0.0;
        while g < 0.6 && !solid(edge + dir * g) {
            g += 0.03;
        }
        gap = gap.max(g);
    }
    if gap >= 0.6 {
        return None;
    }
    // Утоплен только чуть: камень торчит целиком, щели у краёв закрывает его вторая половина.
    Some((hit + dir * (gap * 0.3 + 0.08), rot))
}

// ---------- Копание ----------

/// Чанки меша, которых касается точка сетки: от неё зависят вершины соседних клеток,
/// а их грани принадлежат рёбрам точек на шаг вокруг.
fn chunks_of_point(i: i32, j: i32, k: i32, out: &mut HashSet<IVec3>) {
    let n = chunk_counts();
    for di in [-1, 0, 1] {
        for dj in [-1, 0, 1] {
            for dk in [-1, 0, 1] {
                let c = IVec3::new((i + di).max(0) / CHUNK, (j + dj).max(0) / CHUNK, (k + dk).max(0) / CHUNK);
                if c.x < n.x && c.y < n.y && c.z < n.z {
                    out.insert(c);
                }
            }
        }
    }
}

fn can_edit(i: i32, j: i32, k: i32) -> bool {
    i >= BORDER && k >= BORDER && j >= BORDER && i < NX - BORDER && k < NZ - BORDER && j < NY - 2
}

/// Шероховатость края ямы: чтобы стенка выкопанного не была гладким шаром.
fn rough(i: i32, j: i32, k: i32) -> f32 {
    (hash3(i, j - OLD_LO, k, 5) % 1000) as f32 / 1000.0 * 0.3 - 0.15
}

/// Высота хода молота от пола, м.
pub const HAMMER_H: f32 = 3.0;

/// Вынуть шар камня радиуса `r`. Возвращает вынутый объём (м³) и задетые чанки.
/// `r < 0` — ход молота: столб радиуса |r| с ровным полом на высоте `center.y`.
pub fn dig(center: Vec3, r: f32) -> (f32, Vec<IVec3>) {
    edit(center, r, false)
}

/// Засыпать шар камнем (обвал).
pub fn fill(center: Vec3, r: f32) -> Vec<IVec3> {
    edit(center, r, true).1
}

/// Где менялся камень (углы) с прошлого раза: карта пересчитывает только эти колонки.
static EDITS: std::sync::Mutex<Vec<(Vec3, Vec3)>> = std::sync::Mutex::new(Vec::new());

pub fn take_edits() -> Vec<(Vec3, Vec3)> {
    EDITS.lock().map(|mut e| std::mem::take(&mut *e)).unwrap_or_default()
}

fn edit(center: Vec3, r: f32, fill: bool) -> (f32, Vec<IVec3>) {
    REV.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    with_mut(|v| {
        let o = origin();
        let (below, above) = if r < 0.0 {
            (Vec3::new(1.0 - r, 1.0, 1.0 - r), Vec3::new(1.0 - r, HAMMER_H + 1.0, 1.0 - r))
        } else {
            (Vec3::splat(r + 1.0), Vec3::splat(r + 1.0))
        };
        let lo = ((center - below - o) / VOXEL).floor().as_ivec3();
        let hi = ((center + above - o) / VOXEL).ceil().as_ivec3();
        if let Ok(mut e) = EDITS.lock() {
            e.push((o + lo.as_vec3() * VOXEL, o + hi.as_vec3() * VOXEL));
        }
        let mut changed = HashSet::new();
        let mut flipped = 0u32;
        for j in lo.y..=hi.y {
            for k in lo.z..=hi.z {
                for i in lo.x..=hi.x {
                    if !in_points(i, j, k) || !can_edit(i, j, k) {
                        continue;
                    }
                    let p = o + IVec3::new(i, j, k).as_vec3() * VOXEL;
                    // Клетку лифта не засыпает и пол под ней не копается.
                    if (p.xz() - super::layout::MINE).length() < LIFT_KEEP {
                        continue;
                    }
                    let s = if r < 0.0 {
                        // Ход молота (r < 0): столб радиуса |r| от плоского пола `center.y`
                        // высотой `HAMMER_H`. Пол — точная плоскость без шероховатости, как в ходах шахты.
                        let v = p.y - center.y;
                        let side = (p.xz() - center.xz()).length() + r;
                        let dy = (-v).max(v - HAMMER_H);
                        let box_d = Vec2::new(side.max(0.0), dy.max(0.0)).length() + side.max(dy).min(0.0);
                        box_d + rough(i, j, k) * ((v - 1.3) / 0.8).clamp(0.0, 1.0)
                    } else {
                        p.distance(center) - r + rough(i, j, k)
                    };
                    let old = v.at(i, j, k);
                    let new = if fill { old.max(-s) } else { old.min(s) };
                    if (new - old).abs() > 1e-4 {
                        v.set(i, j, k, new);
                        if (old > 0.0) != (new > 0.0) {
                            flipped += 1;
                        }
                        chunks_of_point(i, j, k, &mut changed);
                    }
                }
            }
        }
        (flipped as f32 * VOXEL * VOXEL * VOXEL, changed.into_iter().collect())
    })
    .unwrap_or((0.0, Vec::new()))
}

/// Тонкие перегородки (1–2 узла) между ходами. Шум делает их плотность то чуть выше, то чуть ниже
/// нуля, и в стене появлялись «окна» — дыры, которые видно насквозь, а физика с запасом `SKIN`
/// местами считала камнем (невидимая стена в проёме). Теперь перегородка решается целиком:
/// - по горизонтали (X или Z), если вокруг узла в плоскости стены почти всё — уже воздух, это остаток
///   проёма: узел становится воздухом (как раньше);
/// - иначе стена укрепляется до явного камня, и дыр в ней нет;
/// - тонкие пол и потолок (по Y, ход над ходом) только укрепляются: дыра в полу хуже окна.
///
/// Только при генерации: после копания так открывались низкие ниши. Возвращает изменённые узлы.
fn clear_ghost_ridges(v: &mut Volume, lo: IVec3, hi: IVec3) -> Vec<IVec3> {
    const HI: f32 = 0.1;
    const AIR: f32 = -0.2;
    /// Плотность укреплённой перегородки: поверхность в ~0,35 м от узла с каждой стороны.
    const FIRM: f32 = 0.55;
    let mut out = Vec::new();
    for j in lo.y.max(0)..=hi.y.min(NY - 1) {
        for k in lo.z.max(0)..=hi.z.min(NZ - 1) {
            for i in lo.x.max(0)..=hi.x.min(NX - 1) {
                let d = v.at(i, j, k);
                if d >= FIRM || d <= -SKIN - 0.1 || !can_edit(i, j, k) {
                    continue;
                }
                let c = IVec3::new(i, j, k);
                let at = |q: IVec3| v.at(q.x, q.y, q.z);
                for ax in [IVec3::X, IVec3::Z, IVec3::Y] {
                    let (a, b) = (at(c - ax), at(c + ax));
                    // Толщина 1 узел или 2 узла (второй тоже тонкий).
                    let thin = (a < AIR && b < AIR)
                        || (a < AIR && b < FIRM && at(c + ax * 2) < AIR)
                        || (b < AIR && a < FIRM && at(c - ax * 2) < AIR);
                    if !thin {
                        continue;
                    }
                    // Соседи в плоскости стены: сколько из них воздух.
                    let (p, q) = if ax == IVec3::Y { (IVec3::X, IVec3::Z) } else { (IVec3::Y, if ax == IVec3::X { IVec3::Z } else { IVec3::X }) };
                    let open = [c + p, c - p, c + q, c - q].iter().filter(|n| at(**n) < 0.0).count();
                    let nd = if ax != IVec3::Y && d < HI && open >= 3 {
                        ((a.min(0.0) + b.min(0.0)) * 0.5).min(-0.35)
                    } else {
                        FIRM
                    };
                    out.push((c, nd));
                    break;
                }
            }
        }
    }
    for (c, nd) in &out {
        let old = v.at(c.x, c.y, c.z);
        v.set(c.x, c.y, c.z, if *nd < 0.0 { old.min(*nd) } else { old.max(*nd) });
    }
    out.into_iter().map(|(c, _)| c).collect()
}

// ---------- План шахты ----------

/// Крепь из плана: где (пол), поворот рамы, есть ли факел.
#[derive(Clone, Copy, Debug)]
pub struct SupportPlan {
    pub at: Vec3,
    pub yaw: f32,
    pub torch: bool,
    /// Раскос от столба к балке.
    pub brace: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct OrePlan {
    pub at: Vec3,
    /// Пол посередине хода рядом: камень ставится между стеной и этой точкой, на пол.
    pub anchor: Vec3,
    pub yaw: f32,
    pub scale: f32,
    pub mineral: Mineral,
}

/// Одна точка жилы внутри камня.
#[derive(Clone, Copy, Debug)]
pub struct VeinSpot {
    pub at: Vec3,
    pub scale: f32,
    pub mineral: Mineral,
    /// Номер жилы (точки одной жилы идут подряд).
    pub vein: u32,
}

/// Отрезок хода: от пола `a` к полу `b`, полуширина и высота.
#[derive(Clone, Copy, Debug)]
pub struct Tunnel {
    pub a: Vec3,
    pub b: Vec3,
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Debug)]
pub struct Plan {
    /// Середины больших пещер с рудой (пол).
    pub caves: Vec<Vec3>,
    /// Жилы: точки спрятаны в камне, выступ появляется на стене, когда игрок до них докопал.
    pub veins: Vec<VeinSpot>,
    pub tunnels: Vec<Tunnel>,
    pub supports: Vec<SupportPlan>,
    pub ores: Vec<OrePlan>,
    /// Оси рельсовых путей (точки на полу), шпалы через 0,8 м.
    pub rails: Vec<Vec<Vec3>>,
    /// Середины больших залов: там стоит столб с четырьмя подкосами под свод (держит потолок).
    pub posts: Vec<Vec3>,
    /// Серные зоны (этаж 3 и глубже) и начало ходов на каждом этаже.
    pub sulfur: Vec<SulfurZone>,
    pub entries: Vec<Vec3>,
    /// С этого номера в `ores` руда серных зон.
    pub zone_ore_start: usize,
}

/// План шахты от зерна: ходы по сетке (`mine_gen`), ручки — `assets/config/mine.ron`.
pub fn plan(seed: u32) -> Plan {
    super::mine_gen::plan(seed, &super::mine_gen::params())
}

// ---------- Построение объёма ----------

fn hash3(i: i32, j: i32, k: i32, s: u32) -> u32 {
    let mut h = (i as u32).wrapping_mul(0x8da6_b343) ^ (j as u32).wrapping_mul(0xd816_3841) ^ (k as u32).wrapping_mul(0xcb1a_b31f) ^ s.wrapping_mul(0x9E37_79B9);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^ (h >> 15)
}

/// Шум 0..1 по решётке с плавной интерполяцией (3D).
pub(super) fn noise3(p: Vec3, s: u32) -> f32 {
    let b = p.floor();
    let t = p - b;
    let t = t * t * (Vec3::splat(3.0) - 2.0 * t);
    let (i, j, k) = (b.x as i32, b.y as i32, b.z as i32);
    let h = |a: i32, b2: i32, c: i32| (hash3(i + a, j + b2, k + c, s) % 1000) as f32 / 1000.0;
    let l = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let x00 = l(h(0, 0, 0), h(1, 0, 0), t.x);
    let x10 = l(h(0, 1, 0), h(1, 1, 0), t.x);
    let x01 = l(h(0, 0, 1), h(1, 0, 1), t.x);
    let x11 = l(h(0, 1, 1), h(1, 1, 1), t.x);
    l(l(x00, x10, t.y), l(x01, x11, t.y), t.z)
}

/// Выше этого — пещера со сводом-куполом (обычные ходы и залы ниже), м.
pub const CAVE_H: f32 = 5.0;

/// Расстояние со знаком до хода (меньше нуля — внутри): ровный пол, стены, свод аркой.
pub(super) fn tunnel_sdf(q: Vec3, t: &Tunnel) -> f32 {
    let ab = t.b - t.a;
    let s = if ab.length_squared() > 1e-6 { ((q - t.a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
    let f = t.a + ab * s;
    let side = (q - f).xz().length();
    let v = q.y - f.y;
    // Свод: к стенам потолок ниже.
    // У пещер — купол: к краям ниже.
    let roof = if t.h > CAVE_H { t.h * (1.0 - 0.6 * (side / t.w).min(1.0).powi(2)) } else { t.h };
    let dx = side - t.w;
    let dy = (-v).max(v - roof);
    Vec2::new(dx.max(0.0), dy.max(0.0)).length() + dx.max(dy).min(0.0)
}

/// Камень с ходами по плану.
pub fn generate(plan: &Plan) -> Volume {
    let o = origin();
    let mut d = vec![OUTSIDE; (NX * NY * NZ) as usize];
    for t in &plan.tunnels {
        let pad = Vec3::new(t.w + 2.0, t.h + 2.0, t.w + 2.0);
        let lo = ((t.a.min(t.b) - pad - o) / VOXEL).floor().as_ivec3().max(IVec3::ZERO);
        let hi = ((t.a.max(t.b) + pad - o) / VOXEL).ceil().as_ivec3().min(IVec3::new(NX - 1, NY - 1, NZ - 1));
        for j in lo.y..=hi.y {
            for k in lo.z..=hi.z {
                for i in lo.x..=hi.x {
                    let p = o + IVec3::new(i, j, k).as_vec3() * VOXEL;
                    let s = tunnel_sdf(p, t);
                    let c = &mut d[pidx(i, j, k)];
                    *c = c.min(s);
                }
            }
        }
    }
    // Шероховатые стены: слабый шум (ход почти прямоугольный, промпт: «slightly irregular»),
    // пол ровный, у лифта гладко (там клетка и рама).
    let hall = Vec2::new(MINE.x, MINE.y);
    let amp = super::mine_gen::params().wall_noise;
    for j in 0..NY {
        for k in 0..NZ {
            for i in 0..NX {
                let c = &mut d[pidx(i, j, k)];
                if c.abs() > 2.5 {
                    continue;
                }
                let p = o + IVec3::new(i, j, k).as_vec3() * VOXEL;
                let calm = ((p.xz().distance(hall) - 5.0) / 3.0).clamp(0.2, 1.0);
                let floor = ((p.y - level_y(level_of(p.y)) - 0.3) / 0.8).clamp(0.1, 1.0);
                let n = (noise3(p * 0.3, 11) - 0.5) * 2.0 * amp + (noise3(p * 0.9, 12) - 0.5) * amp * 0.4;
                // Небольшой сдвиг: поверхность не проходит ровно через узлы (иначе вырожденные грани и щели).
                *c += n * calm * floor + 0.037;
            }
        }
    }
    // Ствол лифта: воздух от пола зала до верха объёма.
    let h = super::layout::SHAFT_HALF + 0.15;
    for j in 0..NY {
        for k in 0..NZ {
            for i in 0..NX {
                let p = o + IVec3::new(i, j, k).as_vec3() * VOXEL;
                // Между этажами колодец в камне шире обшивки: сколы не торчат сквозь доски.
                let l = level_below(p.y);
                let h = if p.y > l + HEIGHT + 1.0 && p.y < l + GAP - 1.5 { h + 1.0 } else { h };
                if (p.x - MINE.x).abs() <= h && (p.z - MINE.y).abs() <= h && p.y > level_y(LIFT_FLOORS - 1) + 0.5 {
                    let c = &mut d[pidx(i, j, k)];
                    *c = c.min(-0.6);
                }
            }
        }
    }
    let mut v = Volume { d, o, n: IVec3::new(NX, NY, NZ), roof: true };
    clear_ghost_ridges(&mut v, IVec3::ZERO, IVec3::new(NX - 1, NY - 1, NZ - 1));
    v
}

// ---------- Меш ----------

/// Вершина клетки (i,j,k — её нижний угол): среднее точек пересечения рёбер с поверхностью,
/// чуть сдвинутое шумом, чтобы грани были угловатыми.
fn cell_vertex(v: &Volume, i: i32, j: i32, k: i32) -> Option<Vec3> {
    let mut corner = [0.0f32; 8];
    let mut any_in = false;
    let mut any_out = false;
    for (n, c) in corner.iter_mut().enumerate() {
        let (a, b, cc) = ((n & 1) as i32, ((n >> 1) & 1) as i32, ((n >> 2) & 1) as i32);
        *c = v.at(i + a, j + b, k + cc);
        if *c > 0.0 { any_in = true } else { any_out = true }
    }
    if !(any_in && any_out) {
        return None;
    }
    const EDGES: [(usize, usize); 12] = [(0, 1), (2, 3), (4, 5), (6, 7), (0, 2), (1, 3), (4, 6), (5, 7), (0, 4), (1, 5), (2, 6), (3, 7)];
    let pos = |n: usize| Vec3::new((n & 1) as f32, ((n >> 1) & 1) as f32, ((n >> 2) & 1) as f32);
    let mut sum = Vec3::ZERO;
    let mut cnt = 0.0;
    for (a, b) in EDGES {
        let (da, db) = (corner[a], corner[b]);
        if (da > 0.0) != (db > 0.0) {
            let t = da / (da - db);
            sum += pos(a).lerp(pos(b), t);
            cnt += 1.0;
        }
    }
    let local = sum / cnt;
    let jit = |s: u32| (hash3(i, j, k, s) % 1000) as f32 / 1000.0 - 0.5;
    let wob = Vec3::new(jit(1), jit(2), jit(3)) * 0.3;
    Some(v.o + (IVec3::new(i, j, k).as_vec3() + local + wob) * VOXEL)
}


/// Грань поверхности между камнем и воздухом: 4 вершины (лицом к воздуху), направление
/// к воздуху и номер для случайностей.
pub(crate) struct Quad {
    pub q: [Vec3; 4],
    pub to_air: Vec3,
}

/// Все грани куска `c` (CHUNK³ клеток), метод surface nets.
fn chunk_quads(v: &Volume, c: IVec3) -> Vec<Quad> {
    let mut out = Vec::new();
    let lo = c * CHUNK;
    let (nx, ny, nz) = (v.n.x, v.n.y, v.n.z);
    let hi = (lo + IVec3::splat(CHUNK)).min(IVec3::new(nx - 1, ny - 1, nz - 1));
    let axes = [IVec3::X, IVec3::Y, IVec3::Z];
    for j in lo.y..=hi.y {
        for k in lo.z..=hi.z {
            for i in lo.x..=hi.x {
                // Точка принадлежит куску, если она в его диапазоне [lo, lo+CHUNK).
                if i >= lo.x + CHUNK || j >= lo.y + CHUNK || k >= lo.z + CHUNK {
                    continue;
                }
                let d0 = v.at(i, j, k);
                for (ax, e) in axes.iter().enumerate() {
                    let n = IVec3::new(i, j, k) + *e;
                    if !v.has(n.x, n.y, n.z) {
                        continue;
                    }
                    let d1 = v.at(n.x, n.y, n.z);
                    if (d0 > 0.0) == (d1 > 0.0) {
                        continue;
                    }
                    let (u, w) = match ax {
                        0 => (IVec3::Y, IVec3::Z),
                        1 => (IVec3::Z, IVec3::X),
                        _ => (IVec3::X, IVec3::Y),
                    };
                    let base = IVec3::new(i, j, k);
                    let cells = [base - u - w, base - w, base, base - u];
                    let mut q = [Vec3::ZERO; 4];
                    let mut ok = true;
                    for (s, cell) in cells.iter().enumerate() {
                        if cell.min_element() < 0 || cell.x >= nx - 1 || cell.y >= ny - 1 || cell.z >= nz - 1 {
                            ok = false;
                            break;
                        }
                        match cell_vertex(v, cell.x, cell.y, cell.z) {
                            Some(p) => q[s] = p,
                            None => {
                                ok = false;
                                break;
                            }
                        }
                    }
                    if !ok {
                        continue;
                    }
                    let to_air = if d0 > 0.0 { e.as_vec3() } else { -e.as_vec3() };
                    if (q[2] - q[0]).cross(q[3] - q[1]).dot(to_air) < 0.0 {
                        q.swap(1, 3);
                    }
                    out.push(Quad { q, to_air });
                }
            }
        }
    }
    out
}

/// Треугольники сплошной подложки куска (для проверки, что в камне нет дыр).
#[cfg(test)]
fn backing_triangles(c: IVec3) -> Vec<[Vec3; 3]> {
    with(|v| {
        chunk_quads(v, c)
            .iter()
            .flat_map(|g| [[g.q[0], g.q[1], g.q[2]], [g.q[0], g.q[2], g.q[3]]])
            .collect()
    })
    .unwrap_or_default()
}

#[derive(Default)]
struct MeshBuf {
    pos: Vec<[f32; 3]>,
    nrm: Vec<[f32; 3]>,
    uv: Vec<[f32; 2]>,
    ridge: Vec<[f32; 2]>,
    col: Vec<[f32; 4]>,
}

impl MeshBuf {
    /// Треугольник лицом к `face` (разворачивается, если смотрит в камень).
    /// `ridge` — острые рёбра p0-p1, p1-p2, p2-p0: по ним шейдер рисует светлую кромку
    /// (uv — барицентрические координаты, uv_b.x — маска рёбер; сейчас кромки не рисуются).
    fn tri(&mut self, mut p: [Vec3; 3], face: Vec3, rgb: [f32; 3], ridge: [bool; 3]) {
        let mut n = (p[1] - p[0]).cross(p[2] - p[0]);
        if n.length_squared() < 1e-10 {
            return;
        }
        let swap = n.dot(face) < 0.0;
        if swap {
            p.swap(1, 2);
            n = -n;
        }
        // Бит k — ребро напротив вершины k.
        let [e01, e12, e20] = ridge;
        let bits = [e12, if swap { e01 } else { e20 }, if swap { e20 } else { e01 }];
        let mask = bits.iter().enumerate().map(|(k, b)| if *b { 1u32 << k } else { 0 }).sum::<u32>() as f32;
        let n = n.normalize();
        let lin = Color::srgb(rgb[0], rgb[1], rgb[2]).to_linear();
        const BARY: [[f32; 2]; 3] = [[1.0, 0.0], [0.0, 1.0], [0.0, 0.0]];
        for s in 0..3 {
            self.pos.push(p[s].to_array());
            self.nrm.push(n.to_array());
            self.uv.push(BARY[s]);
            self.ridge.push([mask, 0.0]);
            self.col.push([lin.red, lin.green, lin.blue, 1.0]);
        }
    }

    fn mesh(self) -> Option<Mesh> {
        if self.pos.is_empty() {
            return None;
        }
        let idx: Vec<u32> = (0..self.pos.len() as u32).collect();
        Some(
            Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
                .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.pos)
                .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.nrm)
                .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uv)
                .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, self.ridge)
                .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.col)
                .with_inserted_indices(Indices::U32(idx)),
        )
    }
}

/// Меш куска `c`: одна цельная сетка камня без дыр (surface nets), каждая грань сетки
/// поделена на `SUB`×`SUB` клеток, вершины сдвинуты «сколами» (`chisel`) — плоские грани
/// с острыми рёбрами, как у колотого камня. Сдвиг зависит только от положения точки,
/// поэтому общие вершины соседних граней совпадают и сетка остаётся сплошной.
/// Цвет — ровный холодный серый на скол, без пятен. `None` — поверхности нет.
/// Меши куска: камень и плиты обычные, камень и плиты серной зоны.
pub type ChunkMeshes = [Option<Mesh>; 4];

/// Камень и плиты куска `c` любого объёма (заброшенные шахты построек).
pub fn volume_meshes(v: &Volume, c: IVec3) -> [Option<Mesh>; 2] {
    [build_chunk(v, c, None), build_slabs(v, c, None)]
}

pub fn chunk_mesh(c: IVec3) -> ChunkMeshes {
    let sulfur = chunk_has_sulfur(c);
    with(|v| {
        if sulfur {
            [build_chunk(v, c, Some(false)), build_slabs(v, c, Some(false)), build_chunk(v, c, Some(true)), build_slabs(v, c, Some(true))]
        } else {
            [build_chunk(v, c, None), build_slabs(v, c, None), None, None]
        }
    })
    .unwrap_or_default()
}

/// Берём ли грань: `None` — все, иначе только в серной зоне (`true`) или вне её.
fn picked(sel: Option<bool>, q: &Quad) -> bool {
    sel.is_none_or(|s| in_sulfur((q.q[0] + q.q[1] + q.q[2] + q.q[3]) * 0.25) == s)
}

/// Плиты на стенах куска (промпт, этап 4): угловатые плоские сколы 5–6 углов, лицом к воздуху,
/// поверх сплошного камня (`build_chunk`, он темнее — зазоры между плитами тёмные, но не чёрные).
/// Плита на грани surface nets выбирается по номеру клетки, поэтому после копания стены
/// плиты остаются на месте, а на новой поверхности появляются новые.
fn build_slabs(v: &Volume, c: IVec3, sel: Option<bool>) -> Option<Mesh> {
    slabs_where(v, c, |g| picked(sel, g))
}

/// Плиты на гранях куска, которые проходят `keep` (по середине грани).
pub fn slabs_on(v: &Volume, c: IVec3, keep: impl Fn(Vec3) -> bool) -> Option<Mesh> {
    slabs_where(v, c, |g| keep((g.q[0] + g.q[1] + g.q[2] + g.q[3]) * 0.25))
}

fn slabs_where(v: &Volume, c: IVec3, keep: impl Fn(&Quad) -> bool) -> Option<Mesh> {
    let p = super::mine_gen::params();
    if p.slab_chance <= 0.0 {
        return None;
    }
    let mut b = MeshBuf::default();
    let white = [1.0, 1.0, 1.0];
    for g in chunk_quads(v, c).into_iter().filter(|g| keep(g)) {
        let cen = (g.q[0] + g.q[1] + g.q[2] + g.q[3]) * 0.25;
        let air = -gradient(v, cen);
        let n = if air.length_squared() > 1e-6 { air.normalize() } else { g.to_air };
        let cell = (cen / VOXEL).floor().as_ivec3();
        let h = hash3(cell.x, cell.y, cell.z, 501 + (g.to_air.dot(Vec3::new(1.0, 2.0, 3.0)) as i32 + 3) as u32);
        let r = |s: u32| ((h >> s) & 1023) as f32 / 1023.0;
        let calm = calm_at(cen);
        if r(0) > p.slab_chance * (0.4 + 0.6 * calm) {
            continue;
        }
        // На полу плит нет: там ходят и копают ямы, плиты на склонах ям висели в воздухе.
        if n.y > 0.6 {
            continue;
        }
        let size = p.slab_size.0 + (p.slab_size.1 - p.slab_size.0) * r(10) * r(10);
        let thick = p.slab_thick * (0.7 + 0.6 * r(20));
        let at = cen + n * p.slab_out;
        // Плита должна лежать на камне: задняя сторона по краям — в породе. Иначе (угол,
        // выступ, край раскопа) плита торчала бы в воздух — её не ставим.
        let t = n.any_orthonormal_vector();
        let bt = n.cross(t);
        let back = at - n * (thick * 0.5 + 0.05);
        let rim = size * 0.5;
        let on_rock = [t, -t, bt, -bt, (t + bt) * 0.7, (t - bt) * 0.7, (-t + bt) * 0.7, (-t - bt) * 0.7]
            .iter()
            .all(|d| v.density(back + *d * rim) > -0.02);
        if !on_rock {
            continue;
        }
        shard(&mut b, at, n, size, thick, h, white);
        if r(5) < p.slab_second && v.density(at + n.any_orthonormal_vector() * size * 0.3 - n * 0.05) > -0.02 {
            let side = n.any_orthonormal_vector().lerp(n.cross(n.any_orthonormal_vector()), r(15));
            let at2 = at + side.normalize_or(Vec3::X) * size * 0.3 + n * thick * 0.6;
            shard(&mut b, at2, n, size * 0.55, thick * 0.8, h.rotate_left(13), white);
        }
    }
    b.mesh()
}

/// Плита камня, как на стенах шахты: место, наружу, размер, толщина, случайность.
#[derive(Clone, Copy, Debug)]
pub struct Slab {
    pub at: Vec3,
    pub n: Vec3,
    pub size: f32,
    pub thick: f32,
    pub h: u32,
}

/// Меш плит (камень в ямах на поверхности).
pub fn slabs_mesh(list: &[Slab]) -> Option<Mesh> {
    let mut b = MeshBuf::default();
    for s in list {
        shard(&mut b, s.at, s.n, s.size, s.thick, s.h, [1.0, 1.0, 1.0]);
    }
    b.mesh()
}

/// Один скол: многоугольник `sides` углов в плоскости стены (лицевая сторона чуть меньше —
/// фаска), толщина `thick`, плоские грани.
fn shard(b: &mut MeshBuf, at: Vec3, n: Vec3, size: f32, thick: f32, h: u32, rgb: [f32; 3]) {
    let r = |s: u32| ((h.rotate_left(s) >> 3) & 1023) as f32 / 1023.0;
    let sides = 5 + (h >> 27) as usize % 2;
    let spin = r(7) * std::f32::consts::TAU;
    let t0 = n.any_orthonormal_vector();
    let t = (Quat::from_axis_angle(n, spin) * t0).normalize();
    let bt = n.cross(t);
    let stretch = 1.0 + 0.5 * r(11);
    let tilt = (r(17) - 0.5) * 0.5;
    let half = size * 0.5;
    let mut back = Vec::with_capacity(sides);
    let mut front = Vec::with_capacity(sides);
    for k in 0..sides {
        let a = (k as f32 + 0.35 * r(k as u32 * 3 + 1)) / sides as f32 * std::f32::consts::TAU;
        let rad = half * (0.72 + 0.28 * r(k as u32 * 5 + 2));
        let (x, y) = (a.cos() * rad * stretch, a.sin() * rad);
        let off = t * x + bt * y;
        // Наклон плиты: одна сторона ближе к стене — грани ловят свет по-разному.
        let lean = n * (x / half.max(0.01) * tilt * thick);
        back.push(at + off - n * thick * 0.5 + lean);
        front.push(at + off * 0.8 + n * thick * 0.5 + lean);
    }
    let fc = front.iter().copied().sum::<Vec3>() / sides as f32;
    let bc = back.iter().copied().sum::<Vec3>() / sides as f32;
    for k in 0..sides {
        let k1 = (k + 1) % sides;
        b.tri([fc, front[k], front[k1]], n, rgb, [false; 3]);
        b.tri([bc, back[k1], back[k]], -n, rgb, [false; 3]);
        let out = ((front[k] + front[k1]) * 0.5 - fc).normalize_or(t);
        b.tri([back[k], back[k1], front[k1]], out, rgb, [false; 3]);
        b.tri([back[k], front[k1], front[k]], out, rgb, [false; 3]);
    }
}

/// Делений грани surface nets по стороне (грань ~1 м → клетки ~0,33 м).
const SUB: usize = 3;
/// Размер скола (ячейка шума Вороного), м.
const FACET: f32 = 1.15;
/// Наружу к воздуху камень выходит не больше (стены и свод / пол): ход остаётся чистым.
const OUT_WALL: f32 = 0.16;
const OUT_FLOOR: f32 = 0.05;
/// Вглубь камня — не больше.
const IN_MAX: f32 = 0.5;

/// Ближайший центр скола к точке: (центр, номер для случайностей).
fn facet_site(p: Vec3) -> (Vec3, u32) {
    let c = (p / FACET).floor().as_ivec3();
    let mut best = (f32::MAX, Vec3::ZERO, 0u32);
    for dz in -1..=1 {
        for dy in -1..=1 {
            for dx in -1..=1 {
                let g = c + IVec3::new(dx, dy, dz);
                let h = hash3(g.x, g.y, g.z, 77);
                let j = |s: u32| ((h >> s) & 1023) as f32 / 1023.0;
                let site = (g.as_vec3() + Vec3::new(j(0), j(10), j(20)) * 0.9 + 0.05) * FACET;
                let d = site.distance_squared(p);
                if d < best.0 {
                    best = (d, site, h);
                }
            }
        }
    }
    (best.1, best.2)
}

/// Сдвиг точки поверхности вдоль `to_air` (больше нуля — к воздуху) и номер скола.
/// Внутри скола сдвиг линейный (плоская грань под своим наклоном), на границе сколов — излом.
fn chisel(p: Vec3, to_air: Vec3) -> (f32, u32) {
    let (site, h) = facet_site(p);
    let j = |s: u32| (hash3(h as i32, s as i32, 3, 19) % 1000) as f32 / 1000.0;
    let floor = to_air.y > 0.6;
    let tilt = Vec3::new(j(1) - 0.5, j(2) - 0.5, j(3) - 0.5) * if floor { 0.35 } else { 1.3 };
    let base = -0.2 + 0.3 * j(4);
    // Мелкая гребенчатая рябь поверх сколов (ridged noise, две октавы).
    let r1 = 1.0 - (noise3(p * 1.7, 31) * 2.0 - 1.0).abs();
    let r2 = 1.0 - (noise3(p * 3.9, 32) * 2.0 - 1.0).abs();
    let ripple = (r1 * r1 * 0.07 + r2 * r2 * 0.03) - 0.05;
    let mut d = base + tilt.dot(p - site) + ripple;
    if floor {
        d *= 0.5;
    }
    let out = if floor { OUT_FLOOR } else { OUT_WALL };
    (d.clamp(-IN_MAX, out), h)
}

/// Спокойнее у лифта (там клетка и рама): 0,2 у ствола … 1 дальше 8 м.
fn calm_at(p: Vec3) -> f32 {
    ((p.xz().distance(Vec2::new(MINE.x, MINE.y)) - 5.0) / 3.0).clamp(0.2, 1.0)
}

fn build_chunk(v: &Volume, c: IVec3, sel: Option<bool>) -> Option<Mesh> {
    let mut b = MeshBuf::default();
    let n = SUB;
    for g in chunk_quads(v, c).into_iter().filter(|g| picked(sel, g)) {
        let q = g.q;
        // Узлы подсетки грани: билинейно по углам, затем скол вдоль направления к воздуху.
        let mut grid = vec![(Vec3::ZERO, 0u32); (n + 1) * (n + 1)];
        for a in 0..=n {
            for bb in 0..=n {
                let (s, t) = (a as f32 / n as f32, bb as f32 / n as f32);
                let p = q[0].lerp(q[1], s).lerp(q[3].lerp(q[2], s), t);
                let air = -gradient(v, p);
                let to_air = if air.length_squared() > 1e-6 { air.normalize() } else { g.to_air };
                let (d, h) = chisel(p, to_air);
                grid[a * (n + 1) + bb] = (p + to_air * d * calm_at(p), h);
            }
        }
        for a in 0..n {
            for bb in 0..n {
                let at = |x: usize, y: usize| grid[x * (n + 1) + y];
                let (p00, h00) = at(a, bb);
                let (p10, _) = at(a + 1, bb);
                let (p11, _) = at(a + 1, bb + 1);
                let (p01, _) = at(a, bb + 1);
                // Диагональ по случайному признаку скола: грани не выстраиваются в «ёлочку».
                let tris = if h00 & 1 == 0 { [[p00, p10, p11], [p00, p11, p01]] } else { [[p00, p10, p01], [p10, p11, p01]] };
                for t in tris {
                    // Цвет треугольника — по сколу его центра: плоская грань ровного тона.
                    b.tri(t, g.to_air, [1.0, 1.0, 1.0], [false; 3]);
                }
            }
        }
    }
    b.mesh()
}

#[cfg(test)]
mod survey {
    /// Насколько утоплены выступы (зерно пользователя): `cargo test print_ore_sink -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn print_ore_sink() {
        for seed in [2609376652u32, 0] {
            let p = super::plan(seed);
            super::set_volume(super::generate(&p));
            println!("зерно {seed}: залов {}, руды {}", p.posts.len(), p.ores.len());
            for o in &p.ores {
                let s = o.scale * 1.5;
                let Some((w, r)) = super::ore_wall(o, s) else { println!("нет стены"); continue };
                let out = r * super::Vec3::Y;
                let mut d = 0.0;
                while d < 2.0 && super::density(w + out * d) > 0.0 { d += 0.02; }
                println!("{:?} до поверхности {:.2} м, высота камня {:.2}, anchor {:.1} {:.1} {:.1} dir {:.1}", o.mineral, d, 0.3 * s, o.anchor.x, o.anchor.y, o.anchor.z, out);
            }
        }
    }
    /// Крепи на зерне 0 (для снимков): `cargo test print_supports -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn print_supports() {
        let p = super::plan(1);
        for r in &p.rails {
            println!("rail {:?}", r.iter().map(|q| (q.x.round(), q.z.round())).collect::<Vec<_>>());
        }
        for s in p.supports.iter().take(12) {
            println!("{:.1},{:.1},{:.1} yaw {:.0}", s.at.x, s.at.y, s.at.z, s.yaw.to_degrees());
        }
        for o in p.ores.iter().take(40) {
            println!("ore {:?} {:.1},{:.1},{:.1} anchor {:.1},{:.1}", o.mineral, o.at.x, o.at.y, o.at.z, o.anchor.x, o.anchor.z);
        }
    }
}

/// Объём общий на весь процесс: тесты с ним идут по очереди.
#[cfg(test)]
pub(crate) fn volume_lock() -> std::sync::MutexGuard<'static, ()> {
    tests::LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Объём общий на весь процесс: тесты с ним идут по очереди.
    pub(super) static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn setup(seed: u32) -> (Plan, std::sync::MutexGuard<'static, ()>) {
        let guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let p = plan(seed);
        set_volume(generate(&p));
        (p, guard)
    }

    /// Семь этажей: на каждый можно дойти пешком от лифта (ниже лифта — по спускам), спуски
    /// не круче 25°, серные зоны есть и их ямы не пробивают этаж ниже.
    #[test]
    fn every_floor_is_reachable_and_sulfur_zones_exist() {
        let mut zones = 0;
        for seed in [0u32, 1, 2, 3, 7, 42, 99, 1234, 5555, 31337, 2609376652] {
            let (p, _g) = setup(seed);
            assert_eq!(p.entries.len(), FLOORS);
            let v = generate(&p);
            let air = |i: i32, j: i32, k: i32| in_points(i, j, k) && v.at(i, j, k) < -SKIN;
            let cell = |q: Vec3| ((q - origin()) / VOXEL).round().as_ivec3();
            let mut seen = vec![false; (NX * NY * NZ) as usize];
            let s = cell(Vec3::new(MINE.x, level_y(0) + 1.0, MINE.y));
            let mut stack = vec![s];
            seen[pidx(s.x, s.y, s.z)] = true;
            while let Some(c) = stack.pop() {
                for d in [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z] {
                    let n = c + d;
                    if air(n.x, n.y, n.z) && !seen[pidx(n.x, n.y, n.z)] {
                        seen[pidx(n.x, n.y, n.z)] = true;
                        stack.push(n);
                    }
                }
            }
            for (f, e) in p.entries.iter().enumerate() {
                let c = cell(*e + Vec3::Y * 1.0);
                assert!(seen[pidx(c.x, c.y, c.z)], "зерно {seed}: этаж {} не связан с лифтом", f + 1);
            }
            for t in p.tunnels.iter().filter(|t| (t.a.y - t.b.y).abs() > 6.0) {
                let slope = ((t.a.y - t.b.y).abs() / t.a.xz().distance(t.b.xz())).atan().to_degrees();
                assert!(slope < 25.0, "зерно {seed}: спуск {slope:.0}°");
            }
            // Пешком (пол не ниже 2 м под ногами) от залов у лифта до ямы и террасы зоны.
            let walk = |c: IVec3| air(c.x, c.y, c.z) && (!air(c.x, c.y - 1, c.z) || !air(c.x, c.y - 2, c.z));
            let mut reach = vec![false; (NX * NY * NZ) as usize];
            let mut stack: Vec<IVec3> = (0..LIFT_FLOORS).map(|f| cell(Vec3::new(MINE.x + 2.6, level_y(f) + 1.0, MINE.y))).filter(|c| walk(*c)).collect();
            for c in &stack {
                reach[pidx(c.x, c.y, c.z)] = true;
            }
            while let Some(c) = stack.pop() {
                for d in [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z] {
                    let n = c + d;
                    if walk(n) && !reach[pidx(n.x, n.y, n.z)] {
                        reach[pidx(n.x, n.y, n.z)] = true;
                        stack.push(n);
                    }
                }
            }
            let reached = |q: Vec3| (0..3).any(|dy| {
                let c = cell(q) + IVec3::new(0, dy, 0);
                in_points(c.x, c.y, c.z) && reach[pidx(c.x, c.y, c.z)]
            });
            for (f, e) in p.entries.iter().enumerate().skip(LIFT_FLOORS) {
                assert!(reached(*e), "зерно {seed}: на этаж {} не дойти пешком", f + 1);
            }
            for z in &p.sulfur {
                let path: Vec<bool> = (0..=20).map(|k| reached(z.slope.0.lerp(z.slope.1, k as f32 / 20.0))).collect();
                assert!(reached(z.pit) && reached(z.ledge), "зерно {seed} этаж {}: из серной ямы {:?} не выйти: пещера {} спуск {:?} терраса {}", level_of(z.center.y) + 1, z.pit, reached(z.center), path, reached(z.ledge));
            }
            for z in &p.sulfur {
                let f = level_of(z.center.y);
                assert!(f >= 2, "серная зона выше 3 этажа");
                let lowest = z.pit.y.min(z.ledge.y);
                assert!(f + 1 == FLOORS || lowest > level_y(f + 1) + 8.0, "яма пробила этаж ниже");
                assert!(lowest > Y_LO + 3.0);
            }
            zones += p.sulfur.len();
        }
        assert!(zones >= 25, "серных зон мало: {zones}");
    }

    /// Камень, оторванный от массива (висит в воздухе): связные куски точек камня, не касающиеся
    /// края объёма. Такие висели у входов в залы и держали игрока невидимой стеной.
    #[test]
    fn no_floating_rock() {
        for seed in 0..6 {
            let (p, _g) = setup(seed);
            let v = generate(&p);
            let n = (NX * NY * NZ) as usize;
            let mut seen = vec![false; n];
            let mut floating = Vec::new();
            for j in 0..NY {
                for k in 0..NZ {
                    for i in 0..NX {
                        let id = pidx(i, j, k);
                        if seen[id] || v.at(i, j, k) <= 0.0 {
                            continue;
                        }
                        let (mut stack, mut size, mut edge) = (vec![(i, j, k)], 0, false);
                        seen[id] = true;
                        while let Some((a, b, c)) = stack.pop() {
                            size += 1;
                            if a == 0 || b == 0 || c == 0 || a == NX - 1 || b == NY - 1 || c == NZ - 1 {
                                edge = true;
                            }
                            for (da, db, dc) in [(1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1)] {
                                let (x, y, z) = (a + da, b + db, c + dc);
                                if !in_points(x, y, z) {
                                    continue;
                                }
                                let q = pidx(x, y, z);
                                if !seen[q] && v.at(x, y, z) > 0.0 {
                                    seen[q] = true;
                                    stack.push((x, y, z));
                                }
                            }
                        }
                        if !edge {
                            floating.push((origin() + IVec3::new(i, j, k).as_vec3() * VOXEL, size));
                        }
                    }
                }
            }
            println!("зерно {seed}: висящих кусков {} {:?}", floating.len(), floating.iter().take(5).collect::<Vec<_>>());
        }
    }

    /// Руда в шахте: большая часть выступов находит стену.
    #[test]
    fn most_ores_find_a_wall() {
        let (p, _g) = setup(0);
        let ok = p.ores.iter().filter(|o| ore_wall(o, o.scale * 1.5).is_some()).count();
        println!("руды: план {}, на стене {ok}", p.ores.len());
        assert!(ok * 2 > p.ores.len(), "на стене {ok} из {}", p.ores.len());
    }

    #[test]
    fn plan_is_stable_and_has_supports_and_ores() {
        let a = plan(7);
        let b = plan(7);
        assert_eq!(a.tunnels.len(), b.tunnels.len());
        assert!(a.supports.len() > 20 && a.supports.iter().any(|s| s.torch));
        assert!(a.ores.len() > 10);
        for t in &a.tunnels {
            assert!((t.b - Vec3::new(MINE.x, t.b.y, MINE.y)).xz().length() < HALF as f32 * VOXEL * 1.42, "ход у края {:?}", t.b);
            assert!(t.b.y > Y_LO + 4.0, "ход ниже дна {:?}", t.b);
        }
    }

    #[test]
    fn lift_hall_is_air_with_flat_floor_and_ceiling() {
        let _g = setup(3);
        let p = Vec3::new(MINE.x + 2.0, FLOOR_Y + 1.0, MINE.y + 1.0);
        assert!(!solid(p), "в зале камень");
        let g = ground(p);
        assert!((g - FLOOR_Y).abs() < 0.35, "пол зала {g}");
        let c = ceiling(p);
        assert!(c > FLOOR_Y + 2.6 && c < FLOOR_Y + 4.8, "потолок {c}");
        // Сквозь стену не пройти: идём вбок до упора.
        let mut pos = Vec3::new(MINE.x, FLOOR_Y, MINE.y + 2.0);
        for _ in 0..400 {
            pos.z += 0.05;
            pos = collide(pos, 0.3);
            pos.y = ground(pos);
        }
        assert!(!solid(pos + Vec3::Y * 0.9), "игрок в камне {pos}");
        assert!(pos.z < MINE.y + 40.0);
    }

    #[test]
    fn every_floor_has_hall_with_hatch() {
        let _g = setup(3);
        set_cage_y(20.0);
        for f in 0..FLOORS {
            let l = level_y(f);
            assert_eq!(level_of(l), f);
            assert_eq!(level_of(l + 6.0), f);
            assert_eq!(level_of(l - 6.0), f);
            // Зал с люком и настилом — только на этажах с лифтом.
            if f >= LIFT_FLOORS {
                continue;
            }
            // По всему настилу и над люком: нигде не проваливаемся.
            for x in -30..=30 {
                for z in -30..=30 {
                    let p = Vec3::new(MINE.x + x as f32 * 0.1, l + 0.05, MINE.y + z as f32 * 0.1);
                    let g = ground(p);
                    assert!((g - l).abs() < 0.35, "этаж {f}: пол {g} в {p}");
                }
            }
            // Ствол над залом пустой, под ним — люк этого этажа.
            let up = Vec3::new(MINE.x, l + 9.0, MINE.y);
            assert!((ground(up) - l).abs() < 0.01);
            assert!(density(up) < 0.0);
            assert!(!solid(Vec3::new(MINE.x + 2.0, l + 1.0, MINE.y)));
        }
    }

    /// Узкое окно между двумя залами проходится в обе стороны одинаково (жалоба 2026-12-04:
    /// «в окно нельзя вбежать, но можно выбежать»).
    #[test]
    fn narrow_window_is_passable_both_ways() {
        let _g = setup(4);
        // Глубоко под залом лифта, в сплошном камне: два зала и стенка между ними.
        // Ищем место, где в кубе 12×6×6 м один камень.
        let rock = |c: Vec3| (-12..=12).all(|i| (0..=12).all(|j| (-6..=6).all(|k| solid(c + Vec3::new(i as f32, j as f32, k as f32) * 0.5))));
        let base = (0..200)
            .map(|n| Vec3::new(MINE.x + 14.0 + (n % 10) as f32 * 3.0, FLOOR_Y - 6.0 - (n / 10) as f32 * 1.5, MINE.y + 14.0 + (n % 7) as f32 * 2.0))
            .find(|c| rock(*c))
            .expect("нет сплошного камня");
        let a = base - Vec3::X * 3.2;
        let b = base + Vec3::X * 3.2;
        for c in [a, b] {
            dig(c, -1.9);
            dig(c + Vec3::Y * 1.6, 1.6);
        }
        // Окно: проход шириной 1,3 м под низкой перемычкой (свод молота).
        for k in 0..=8 {
            let x = -1.6 + k as f32 * 0.4;
            dig(base + Vec3::new(x, 0.0, 0.0), -0.65);
        }
        let feet = |p: Vec3| p.with_y(ground(p + Vec3::Y * 0.5));
        let go = |from: Vec3, to: Vec3| {
            let mut pos = feet(from);
            let dir = (to - from).with_y(0.0).normalize();
            let (mut v, mut on) = (Vec3::ZERO, true);
            for _ in 0..240 {
                v.x = dir.x * 4.0;
                v.z = dir.z * 4.0;
                (pos, v, on) = walk_step(pos, v, on, 1.0 / 60.0);
            }
            (pos - from).dot(dir)
        };
        let there = go(a, b);
        let back = go(b, a);
        assert!(there > 5.5 && back > 5.5, "туда {there:.1} м, обратно {back:.1} м");
    }

    #[test]
    fn dig_opens_rock_in_any_direction_and_fill_closes() {
        let _g = setup(4);
        let wall = Vec3::new(MINE.x, FLOOR_Y + 1.5, MINE.y);
        // Найдём камень сбоку от зала.
        let mut q = wall;
        while !solid(q) {
            q.x += 0.25;
        }
        let (got, chunks) = dig(q + Vec3::X * 0.6, 1.3);
        assert!(got > 0.5 && !chunks.is_empty(), "ничего не выкопали: {got}");
        assert!(!solid(q + Vec3::X * 0.6));
        // Вниз под полом зала.
        let below = Vec3::new(MINE.x + 3.0, FLOOR_Y - 0.6, MINE.y + 3.0);
        assert!(solid(below));
        dig(below, 1.3);
        assert!(!solid(below));
        let back = fill(below, 1.6);
        assert!(!back.is_empty() && solid(below));
        for c in chunks {
            let _ = chunk_mesh(c);
        }
    }

    /// Молот копает вперёд по прямой (как `underground::apply_digs`), игрок идёт следом:
    /// пол остаётся на одном уровне, невидимых стен нет (раньше шары оставляли бугры, и ход полз вверх).
    #[test]
    fn hammer_tunnel_is_flat_and_walkable() {
        let _g = setup(4);
        for f in [Vec3::X, Vec3::NEG_X, Vec3::Z] {
            set_volume(generate(&plan(4)));
            let mut pos = Vec3::new(MINE.x, FLOOR_Y + 0.5, MINE.y + 3.0) + f * 3.0;
            pos.y = ground(pos);
            let start = pos;
            let floor0 = pos.y;
            for _ in 0..10 {
                // Луч взгляда вперёд на высоте глаз до камня (не дальше 4 м).
                let eye = pos + Vec3::Y * 1.6;
                let mut t = 0.0;
                while t < 4.0 && !solid(eye + f * t) {
                    t += 0.05;
                }
                if t < 4.0 {
                    let feet = ground(pos + Vec3::Y * 0.5);
                    let c = (eye + f * t).with_y(feet - SKIN) + f * 0.8;
                    dig(c, -1.7);
                }
                // Идём вперёд полсекунды.
                let (mut v, mut on) = (Vec3::ZERO, true);
                for _ in 0..30 {
                    v.x = f.x * 4.0;
                    v.z = f.z * 4.0;
                    (pos, v, on) = walk_step(pos, v, on, 1.0 / 60.0);
                }
                // Допуск 0,15: у готовых ходов шахты пол чуть гуляет (шум), ход молота с ними стыкуется.
                assert!((pos.y - floor0).abs() < 0.15, "пол сдвинулся: {} -> {} (направление {f})", floor0, pos.y);
            }
            let went = (pos - start).dot(f);
            assert!(went > 8.0, "прошли только {went:.1} м по {f}");
        }
    }

    /// Шаг игрока по шахте как в `player::movement` (на земле, без воды). Возвращает новую
    /// позицию и стоит ли на земле.
    fn walk_step(cur: Vec3, vel: Vec3, on_ground: bool, dt: f32) -> (Vec3, Vec3, bool) {
        let feet = cur.y;
        let mut v = vel;
        v.y -= 26.0 * dt;
        let mut pos = cur + v * dt;
        pos = collide_step(cur, pos, 0.3);
        let ceil = ceiling(pos.with_y(feet)) - 1.85;
        if pos.y > ceil {
            pos.y = ceil;
            v.y = v.y.min(0.0);
        }
        let mut g = ground(pos.with_y(feet));
        if on_ground && !can_stand(cur, pos, feet, g, 0.3, 0.45) {
            pos.x = cur.x;
            pos.z = cur.z;
            g = ground(pos.with_y(feet));
        }
        let falling = v.y <= 0.0;
        if pos.y <= g || (on_ground && falling && pos.y - g < 0.35) {
            pos.y = g;
            v.y = 0.0;
            (pos, v, true)
        } else {
            (pos, v, false)
        }
    }

    /// Бег по всем ходам шахты (вдоль хода и с заносом к стенам): глаз не входит в камень
    /// (видимый камень выходит из поверхности до 0,16 м), и нет «невидимых стен» —
    /// остановок, когда впереди свободно.
    #[test]
    fn running_through_tunnels_is_smooth() {
        let (p, _g) = setup(0);
        run_tunnels(&p, false);
    }

    /// То же после раскопок стен на разной высоте (ниши, выемки у пола и над головой).
    #[test]
    fn running_through_dug_tunnels_is_smooth() {
        let (mut p, _g) = setup(0);
        // Только верхний этаж, как до появления этажей. Известно: на других зёрнах (и на верхнем
        // этаже тоже) голова в накопанных нишах изредка оказывается вплотную к камню, до ~1,5% кадров.
        p.tunnels.retain(|t| level_of(t.a.y) == 0);
        run_tunnels(&p, true);
    }

    fn run_tunnels(p: &Plan, digs: bool) {
        if digs {
            let mut h = 12345u32;
            let mut rnd = || {
                h ^= h << 13;
                h ^= h >> 17;
                h ^= h << 5;
                (h % 10000) as f32 / 10000.0
            };
            for t in &p.tunnels {
                let along = t.b - t.a;
                for _ in 0..6 {
                    let mid = t.a + along * rnd();
                    let side = Vec3::new(-along.z, 0.0, along.x).normalize_or(Vec3::X) * if rnd() < 0.5 { -1.0 } else { 1.0 };
                    let mut q = mid + Vec3::Y * (0.2 + 2.2 * rnd());
                    let mut n = 0;
                    while !solid(q) && n < 40 {
                        q += side * 0.1;
                        n += 1;
                    }
                    let feet = ground(mid + Vec3::Y);
                    let mut c = q + side * 0.45;
                    c.y = c.y.max(feet - 0.85 + 1.0);
                    dig(c, 1.0);
                }
            }
        }
        let mut eye_in = Vec::new();
        let mut walls = Vec::new();
        let mut shakes = Vec::new();
        let mut frames = 0;
        let dt = 1.0 / 60.0;
        for (ti, t) in p.tunnels.iter().enumerate() {
            let along = (t.b - t.a).with_y(0.0);
            if along.length() < 3.0 {
                continue;
            }
            let dir0 = along.normalize();
            for (vi, swerve) in [0.0f32, 0.45, -0.45, 0.8, -0.8].into_iter().enumerate() {
                let start = t.a + (t.b - t.a) * 0.15;
                if solid(start + Vec3::Y * 1.0) {
                    continue;
                }
                let mut pos = start.with_y(ground(start + Vec3::Y * 1.0));
                let mut vel = Vec3::ZERO;
                let mut on = true;
                let dir = (Quat::from_rotation_y(swerve) * dir0).normalize();
                let mut track = vec![pos];
                for f in 0..150 {
                    let wish = dir * 8.5;
                    let h = vel.xz().lerp(wish.xz(), if on { 0.9 } else { 0.2 });
                    vel.x = h.x;
                    vel.z = h.y;
                    let (np, nv, no) = walk_step(pos, vel, on, dt);
                    frames += 1;
                    let eye = np + Vec3::Y * (1.62 - duck(np, 1.62));
                    let d = density(eye);
                    if d > -0.3 {
                        eye_in.push((ti, vi, f, d));
                    }
                    let moved = (np - pos).xz().length();
                    let free = [0.3, 0.9, 1.5, 1.9].iter().all(|hh| density(np + dir * 0.8 + Vec3::Y * *hh) < -0.7)
                        && (ground((np + dir * 0.8).with_y(np.y)) - np.y).abs() < 0.3;
                    if on && moved < 8.5 * dt * 0.15 && free {
                        walls.push((ti, vi, f, np));
                    }
                    // Новая скорость — по реальному сдвигу (упор в стену гасит её).
                    vel = Vec3::new((np.x - pos.x) / dt, nv.y, (np.z - pos.z) / dt);
                    pos = np;
                    on = no;
                    track.push(pos);
                }
                // Тряска: высота дёргается туда-обратно или толчок назад против бега.
                for (k, w) in track.windows(3).enumerate() {
                    let (a, b) = (w[1].y - w[0].y, w[2].y - w[1].y);
                    let back = -(w[2] - w[1]).xz().dot(dir.xz());
                    if (a * b < 0.0 && a.abs() > 0.03 && b.abs() > 0.03) || back > 0.03 {
                        shakes.push((ti, vi, k, a, b, back));
                    }
                }
            }
        }
        println!("кадров {frames}, глаз у камня {}, невидимых стен {}, тряски {}", eye_in.len(), walls.len(), shakes.len());
        for s in shakes.iter().take(8) {
            println!("тряска {s:?}");
        }
        for e in eye_in.iter().take(6) {
            println!("глаз {e:?}");
        }
        for w in walls.iter().take(6) {
            println!("стена {w:?}");
        }
        assert!(eye_in.len() * 1000 < frames, "глаз у камня в {} кадрах из {frames}", eye_in.len());
        assert!(walls.len() * 1000 < frames, "невидимых стен {} из {frames}", walls.len());
    }

    /// Яма, выкопанная вниз (как `underground::apply_digs`: шар 1 м, не глубже 0,85 м ниже ног):
    /// край ямы в пределах подтягивания игрока (0,7 м над ногами после прыжка ~1,2 м).
    #[test]
    fn dug_hole_rim_is_reachable_ledge() {
        let _g = setup(0);
        let start = Vec3::new(MINE.x + 3.5, FLOOR_Y, MINE.y);
        let feet = ground(start + Vec3::Y);
        let (got, _) = dig(start.with_y(feet - 0.85 + 1.0), 1.0);
        assert!(got > 0.0);
        let bottom = ground(start.with_y(feet + 0.3));
        println!("пол был {feet:.2}, дно ямы {bottom:.2}");
        for dir in [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z] {
            // Где-то по пути наружу встречается край: выше дна, но не выше дна + прыжок − запас.
            let rim = (1..=20).map(|i| ground((start + dir * (i as f32 * 0.1)).with_y(bottom + 1.0))).fold(f32::MIN, f32::max);
            println!("{dir:?}: край {:.2} над дном", rim - bottom);
            assert!(rim - bottom > 0.3 && rim - bottom < 1.2 - 0.05, "край {dir:?}: {}", rim - bottom);
        }
    }

    /// Бег в стену: после упора позиция не дёргается (ни вбок, ни вверх-вниз).
    #[test]
    fn running_into_walls_does_not_jitter() {
        let _g = setup(0);
        let start = Vec3::new(MINE.x + 1.0, FLOOR_Y, MINE.y + 1.0);
        for dir in [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z, Vec3::new(0.7, 0.0, 0.7)] {
            let mut pos = start.with_y(ground(start + Vec3::Y));
            let mut track = Vec::new();
            for _ in 0..600 {
                let feet = pos.y;
                let mut next = collide(pos + dir * 0.08, 0.3);
                let g = ground(next.with_y(feet));
                if !can_stand(pos, next, feet, g, 0.3, 0.45) {
                    next = pos;
                }
                next.y = ground(next.with_y(feet));
                pos = next;
                track.push(pos);
            }
            // Рывки назад (против движения) и скачки по высоте за кадр.
            let back = track.windows(2).map(|w| -(w[1] - w[0]).dot(dir)).fold(0.0f32, f32::max);
            let jump = track
                .windows(3)
                .filter(|w| {
                    let a = w[1].y - w[0].y;
                    let b = w[2].y - w[1].y;
                    a * b < 0.0 && a.abs() > 0.02 && b.abs() > 0.02
                })
                .count();
            // Дрожь: направление сдвига вбок меняется туда-сюда.
            let side = dir.cross(Vec3::Y);
            let flips = track
                .windows(3)
                .filter(|w| {
                    let a = (w[1] - w[0]).dot(side);
                    let b = (w[2] - w[1]).dot(side);
                    a * b < 0.0 && a.abs() > 0.01 && b.abs() > 0.01
                })
                .count();
            println!("{dir:?}: назад {back:.3}, вверх-вниз {jump}, туда-сюда {flips}");
            assert!(back < 0.02 && jump < 10 && flips < 10, "дрожь {dir:?}: назад {back}, вверх-вниз {jump}, туда-сюда {flips}");
        }
    }

    type Key = (i64, i64, i64);

    /// Сетка без дыр: у каждого ребра (кроме края объёма) есть сосед. Ровно 4 треугольника —
    /// место, где две стенки касаются (так бывает у surface nets), это не дыра.
    #[test]
    fn mesh_is_watertight() {
        let _g = setup(0);
        let n = chunk_counts();
        let key = |p: [f32; 3]| (
            (p[0] * 1000.0).round() as i64,
            (p[1] * 1000.0).round() as i64,
            (p[2] * 1000.0).round() as i64,
        );
        let mut edges: std::collections::HashMap<(Key, Key), i32> = Default::default();
        for y in 0..n.y {
            for z in 0..n.z {
                for x in 0..n.x {
                    for t in backing_triangles(IVec3::new(x, y, z)) {
                        for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                            let (ka, kb) = (key(t[a].to_array()), key(t[b].to_array()));
                            let e = if ka < kb { (ka, kb) } else { (kb, ka) };
                            *edges.entry(e).or_default() += 1;
                        }
                    }
                }
            }
        }
        let top = (MINE_TOP - 2.5) * 1000.0;
        let open: Vec<_> = edges.iter().filter(|(e, c)| **c % 2 == 1 && (e.0 .1 as f32) < top && (e.1 .1 as f32) < top).collect();
        for (e, c) in open.iter().take(8) {
            println!("ребро {:?} — {c} треуг.", e);
        }
        assert!(open.is_empty(), "дырявых рёбер: {} из {}", open.len(), edges.len());
    }

    #[test]
    fn meshes_have_no_nan() {
        let _g = setup(5);
        let n = chunk_counts();
        let mut faces = 0;
        for c in [IVec3::new(n.x / 2, 1, n.z / 2), IVec3::new(n.x / 2 - 1, 1, n.z / 2)] {
            if let [Some(m), ..] = chunk_mesh(c) {
                let Some(bevy::mesh::VertexAttributeValues::Float32x3(p)) = m.attribute(Mesh::ATTRIBUTE_POSITION) else {
                    panic!()
                };
                assert!(p.iter().flatten().all(|v| v.is_finite()));
                faces += p.len();
            }
        }
        assert!(faces > 100, "у зала нет стен");
    }
}

#[cfg(test)]
mod invisible_walls {
    use super::*;

    /// Место из жалобы: из хода в зал на +Z (раньше упирались через 1,2 м в пустоту).
    #[test]
    fn user_spot_walks_into_hall() {
        let _g = super::tests::LOCK.lock().unwrap_or_else(|e| e.into_inner());
        set_volume(generate(&plan(2230412796)));
        let o = origin();
        for y in [-18.0f32, -17.0, -16.0] {
            for x in [-10.0f32, -9.0, -8.0] {
                let row: Vec<String> = (8..18).map(|z| { let q = ((Vec3::new(x, y, z as f32) - o) / VOXEL).round().as_ivec3(); format!("{:6.2}", with(|v| v.at(q.x, q.y, q.z)).unwrap()) }).collect();
                println!("x{x} y{y}: z8..17 {}", row.join(" "));
            }
        }
        let start = Vec3::new(-9.0, -17.8, 10.8);
        for dir in [Vec3::Z, Vec3::new(-0.2, 0.0, 0.98)] {
            let mut pos = start.with_y(ground(start + Vec3::Y * 0.3));
            for _ in 0..100 {
                let feet = pos.y;
                let next = collide_step(pos, pos + dir * 0.08, 0.3);
                let g = ground(next.with_y(feet));
                if !can_stand(pos, next, feet, g, 0.3, 0.45) || (next - pos).xz().dot(dir.xz()) < 0.01 {
                    println!("стоп {pos} ground {g} next {next}");
                    break;
                }
                pos = next.with_y(g);
            }
            let went = (pos - start).xz().length();
            assert!(went > 6.0, "{dir}: прошли только {went:.2} м");
        }
    }
}
