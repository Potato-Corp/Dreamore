//! Гладкий рельеф поверхности: холмы из шума, пляжи у воды.
//! Высота задаётся в узлах сетки с шагом 1, между ними треугольники.

use super::SEA_LEVEL;
use crate::patchworld::At;
use std::collections::{HashMap, HashSet};
use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// Зерно мира: от него зависит весь рельеф и расстановка. 0 — прежняя «эталонная» карта.
static WORLD_SEED: AtomicU32 = AtomicU32::new(0);

pub fn world_seed() -> u32 {
    let s = WORLD_SEED.load(Ordering::Relaxed);
    // Мир патча строится из кусков мира 1 (`patchworld`).
    if s == crate::patchworld::SEED { crate::patchworld::SOURCE } else { s }
}

/// Зерно, с которым мир сохранён (у мира патча — своё, `patchworld::SEED`).
pub fn stored_seed() -> u32 {
    WORLD_SEED.load(Ordering::Relaxed)
}

/// Ставится до запуска игры, пока мир ещё не построен.
pub fn set_world_seed(seed: u32) {
    WORLD_SEED.store(seed, Ordering::Relaxed);
}

/// Тесты идут параллельно, а зерно мира общее: тест, которому важно зерно, держит этот замок.
#[cfg(test)]
static SEED_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Ставит зерно и не даёт другим тестам с замком сменить его, пока жив ответ.
#[cfg(test)]
pub fn lock_seed(seed: u32) -> std::sync::MutexGuard<'static, ()> {
    let g = SEED_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    set_world_seed(seed);
    g
}

fn hash(x: i32, z: i32, seed: u32) -> f32 {
    let mut h = (x as u32)
        .wrapping_mul(374_761_393)
        .wrapping_add((z as u32).wrapping_mul(668_265_263))
        .wrapping_add(seed.wrapping_mul(2_246_822_519))
        .wrapping_add(world_seed().wrapping_mul(3_266_489_917));
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^= h >> 16;
    (h & 0xffff) as f32 / 65535.0
}

/// Плавное сглаживание без ступенек на границах клеток шума.
fn fade(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

fn value_noise(x: f32, z: f32, seed: u32) -> f32 {
    let (x0, z0) = (x.floor(), z.floor());
    let (fx, fz) = (fade(x - x0), fade(z - z0));
    let (xi, zi) = (x0 as i32, z0 as i32);
    let a = hash(xi, zi, seed);
    let b = hash(xi + 1, zi, seed);
    let c = hash(xi, zi + 1, seed);
    let d = hash(xi + 1, zi + 1, seed);
    let top = a + (b - a) * fx;
    let bottom = c + (d - c) * fx;
    top + (bottom - top) * fz
}

/// Несколько слоёв шума, результат от 0 до 1.
pub fn fbm(x: f32, z: f32, octaves: u32, seed: u32) -> f32 {
    let (mut sum, mut amp, mut freq, mut total) = (0.0, 0.5, 1.0, 0.0);
    for i in 0..octaves {
        sum += value_noise(x * freq, z * freq, seed + i) * amp;
        total += amp;
        amp *= 0.45;
        freq *= 2.0;
    }
    sum / total
}

/// Высота рельефа в узле сетки с учётом выкопанного.
pub fn node_height(x: i32, z: i32) -> f32 {
    let h = natural_height(x, z);
    if !DUG_ANY.load(Ordering::Relaxed) {
        return h;
    }
    let dug = DUG
        .read()
        .ok()
        .and_then(|m| m.as_ref().and_then(|m| m.get(&(x, z)).copied()));
    h - dug.unwrap_or(0.0)
}

/// Сколько выкопано в узлах (метров вниз от природной высоты).
static DUG: RwLock<Option<HashMap<(i32, i32), f32>>> = RwLock::new(None);
static DUG_ANY: AtomicBool = AtomicBool::new(false);
/// Узлы, которые поменяла лопата-терраформер: их склоны остаются травой или песком (не яма с землёй).
static SHAPED: RwLock<Option<HashSet<(i32, i32)>>> = RwLock::new(None);

fn mark_shaped(x: i32, z: i32, on: bool) {
    if let Ok(mut g) = SHAPED.write() {
        let set = g.get_or_insert_with(HashSet::new);
        if on {
            set.insert((x, z));
        } else {
            set.remove(&(x, z));
        }
    }
}

/// Узел поменяла лопата (а не выкопала кирка).
pub fn is_shaped(x: i32, z: i32) -> bool {
    SHAPED.read().ok().is_some_and(|g| g.as_ref().is_some_and(|s| s.contains(&(x, z))))
}

/// Все узлы от лопаты (для сохранений).
pub fn shaped_snapshot() -> Vec<(i32, i32)> {
    let mut v: Vec<_> = SHAPED.read().ok().and_then(|g| g.as_ref().map(|s| s.iter().copied().collect())).unwrap_or_default();
    v.sort_by_key(|(x, z)| (*z, *x));
    v
}

/// Вернуть узлы от лопаты из сохранения.
pub fn load_shaped(list: &[(i32, i32)]) {
    for &(x, z) in list {
        mark_shaped(x, z, true);
    }
}
/// Глубже этого от природной поверхности копать нельзя (подземелья — этап 4).
/// Глубже этого от природной поверхности начинается камень (глыбы, `mining::bedrock`).
pub const STONE_DEPTH: f32 = 2.5;

pub const MAX_DIG: f32 = 6.0;

/// Насколько глубоко можно выкопать узел. Над шахтой лагеря — до её верха (`MINE_TOP`):
/// яма открывается в камень шахты (коренная порода, вариант «а» из docs/PRERELEASE_PATCH.md).
/// В остальном мире — `MAX_DIG`, ниже коренная порода.
pub fn max_dig(x: i32, z: i32) -> f32 {
    let deep = natural_height(x, z) - crate::camp::mine::MINE_TOP;
    if deep > MAX_DIG && crate::camp::mine::over_mine(x, z) { deep } else { MAX_DIG }
}

/// Дошёл ли узел до дна (до шахты или до коренной породы).
pub fn at_bottom(x: i32, z: i32) -> bool {
    dug_depth(x, z) >= max_dig(x, z) - 1e-3
}

/// Узел на глубине `d`: открыт ли он в шахту.
fn sync_open(x: i32, z: i32, d: f32) {
    let deep = natural_height(x, z) - crate::camp::mine::MINE_TOP;
    let open = deep > MAX_DIG && d >= deep - 1e-3 && crate::camp::mine::over_mine(x, z);
    if open || crate::camp::mine::open_node(x, z) {
        crate::camp::mine::set_open(x, z, open);
    }
}

/// Опускает узел до высоты `to` (не выше текущей, не глубже `MAX_DIG`). Возвращает, на сколько опустился.
pub fn dig_node(x: i32, z: i32, to: f32) -> f32 {
    // Под беседкой и у ствола шахты землю не трогаем.
    if crate::camp::layout::no_dig(x as f32, z as f32) {
        return 0.0;
    }
    let natural = natural_height(x, z);
    let Ok(mut guard) = DUG.write() else {
        return 0.0;
    };
    let map = guard.get_or_insert_with(HashMap::new);
    let was = *map.get(&(x, z)).unwrap_or(&0.0);
    let want = (natural - to).clamp(was, max_dig(x, z).max(was));
    if want > was {
        map.insert((x, z), want);
        DUG_ANY.store(true, Ordering::Relaxed);
        drop(guard);
        sync_open(x, z, want);
        // Кирка выкопала: склон снова земляной.
        mark_shaped(x, z, false);
        note_changed(x, z);
    }
    want - was
}

/// Выше этого над природной поверхностью насыпать нельзя (лопата-терраформер).
pub const MAX_RAISE: f32 = 8.0;

/// Ставит узел на высоту `to` (и выше, и ниже природной, в пределах `MAX_RAISE`/`MAX_DIG`).
/// Возвращает изменение высоты: + насыпано, − снято.
pub fn set_node(x: i32, z: i32, to: f32) -> f32 {
    // Под беседкой и у ствола шахты землю не трогаем.
    if crate::camp::layout::no_dig(x as f32, z as f32) {
        return 0.0;
    }
    let natural = natural_height(x, z);
    let Ok(mut guard) = DUG.write() else {
        return 0.0;
    };
    let map = guard.get_or_insert_with(HashMap::new);
    let was = *map.get(&(x, z)).unwrap_or(&0.0);
    let want = (natural - to).clamp(-MAX_RAISE, max_dig(x, z));
    if want != was {
        map.insert((x, z), want);
        DUG_ANY.store(true, Ordering::Relaxed);
        drop(guard);
        sync_open(x, z, want);
        mark_shaped(x, z, true);
        note_changed(x, z);
    }
    was - want
}

/// Насколько узел выкопан (0 — не трогали).
pub fn dug_depth(x: i32, z: i32) -> f32 {
    if !DUG_ANY.load(Ordering::Relaxed) {
        return 0.0;
    }
    DUG.read()
        .ok()
        .and_then(|m| m.as_ref().and_then(|m| m.get(&(x, z)).copied()))
        .unwrap_or(0.0)
}

/// Всё выкопанное: узел и глубина (для сохранений).
pub fn dug_snapshot() -> Vec<(i32, i32, f32)> {
    let Ok(g) = DUG.read() else {
        return Vec::new();
    };
    let mut v: Vec<_> = g
        .as_ref()
        .map(|m| m.iter().map(|(&(x, z), &d)| (x, z, d)).collect())
        .unwrap_or_default();
    v.sort_by_key(|(x, z, _)| (*z, *x));
    v
}

/// Вернуть выкопанное из сохранения.
pub fn load_dug(list: &[(i32, i32, f32)]) {
    if let Ok(mut g) = DUG.write() {
        let map = g.get_or_insert_with(HashMap::new);
        for &(x, z, d) in list {
            map.insert((x, z), d.clamp(-MAX_RAISE, max_dig(x, z)));
        }
        DUG_ANY.store(!map.is_empty(), Ordering::Relaxed);
    }
    for &(x, z, d) in list {
        sync_open(x, z, d);
    }
}

/// Забыть всё выкопанное (новый мир, тесты).
#[allow(dead_code)]
pub fn reset_dig() {
    if let Ok(mut g) = DUG.write() {
        *g = None;
    }
    if let Ok(mut g) = SHAPED.write() {
        *g = None;
    }
    DUG_ANY.store(false, Ordering::Relaxed);
    crate::camp::mine::reset_open();
}

/// Узлы, поменявшиеся с прошлого `take_changed` (мультиплеер: что разослать другим).
/// `None` — журнал выключен (без сети ничего не копится).
static CHANGED: std::sync::Mutex<Option<HashSet<(i32, i32)>>> = std::sync::Mutex::new(None);

fn note_changed(x: i32, z: i32) {
    if let Ok(mut g) = CHANGED.lock()
        && let Some(s) = g.as_mut()
    {
        s.insert((x, z));
    }
}

/// Включить (с чистого листа) или выключить журнал изменённых узлов.
pub fn track_changes(on: bool) {
    if let Ok(mut g) = CHANGED.lock() {
        *g = on.then(HashSet::new);
    }
}

/// Забрать журнал: узел, глубина (как в `dug_snapshot`), от лопаты ли.
pub fn take_changed() -> Vec<(i32, i32, f32, bool)> {
    let nodes: Vec<(i32, i32)> = match CHANGED.lock() {
        Ok(mut g) => g.as_mut().map(|s| s.drain().collect()).unwrap_or_default(),
        Err(_) => Vec::new(),
    };
    nodes.into_iter().map(|(x, z)| (x, z, dug_depth(x, z), is_shaped(x, z))).collect()
}

/// Узел от другого игрока: ровно эта глубина, в журнал не попадает (иначе ушёл бы обратно).
pub fn put_node(x: i32, z: i32, depth: f32, shaped: bool) {
    let d = depth.clamp(-MAX_RAISE, max_dig(x, z));
    if let Ok(mut g) = DUG.write() {
        g.get_or_insert_with(HashMap::new).insert((x, z), d);
        DUG_ANY.store(true, Ordering::Relaxed);
    }
    sync_open(x, z, d);
    mark_shaped(x, z, shaped);
}

/// Высота рельефа в узле сетки, как его создала природа (с площадкой стартового лагеря).
pub fn natural_height(x: i32, z: i32) -> f32 {
    let (fx, fz) = (x as f32, z as f32);
    crate::camp::layout::flatten(fx, fz, crate::structures::sites::flatten(fx, fz, raw_height(x, z)))
}

/// Высота без лагеря: по ней лагерь выбирает уровень своей площадки.
pub fn raw_height(x: i32, z: i32) -> f32 {
    if crate::testworld::active() {
        return crate::testworld::PLATFORM_Y;
    }
    match crate::patchworld::at(x as f32, z as f32) {
        At::Normal => {}
        At::Platform => return crate::patchworld::PLATFORM_Y,
        At::Window(w) => {
            let h = crate::patchworld::real(|| raw_height(x + w.dx, z + w.dz)) - w.lift;
            return crate::patchworld::PLATFORM_Y + (h - crate::patchworld::PLATFORM_Y) * w.edge;
        }
    }
    let (fx, fz) = (x as f32, z as f32);
    let island = island_height(x, z);
    let w = dune_weight(fx, fz);
    if w <= 0.0 {
        return island;
    }
    island + (dune_height(fx, fz) - island) * w
}

/// Подъём суши к краю: у центра 0 (прежний остров), вокруг него архипелаг (дно опущено),
/// дальше суша поднимается и к Дюнам становится сплошной.
fn land_lift(fx: f32, fz: f32) -> f32 {
    let near = fx.abs().max(fz.abs());
    if near < ARCH_FROM - EDGE_WOBBLE - 1.0 && near < amber_from() - EDGE_WOBBLE - 1.0 {
        return 0.0;
    }
    let e = edge_dist(fx, fz);
    let step = |a: f32, b: f32| {
        let t = ((e - a) / (b - a)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let arch = step(ARCH_FROM, ARCH_FROM + 220.0) * (1.0 - step(ARCH_END, LIFT_FROM + 250.0));
    let t = ((e - LIFT_FROM) / (LIFT_TO - LIFT_FROM)).clamp(0.0, 1.0);
    let base = -ARCH_DEEPEN * arch + t * t * (3.0 - 2.0 * t) * LIFT;
    // Янтарный Лес ближе к центру — сплошная суша, а не острова архипелага.
    let a = amber_shape(fx, fz);
    if a <= 0.0 {
        return base;
    }
    base + (LIFT - base).max(0.0) * a
}

/// Архипелаг: с `ARCH_FROM` дно опускается на `ARCH_DEEPEN` (больше моря), к `ARCH_END` снова как было.
/// Старый мир (512 м, вместе с неровной кромкой) этого не касается.
const ARCH_FROM: f32 = 360.0;
const ARCH_END: f32 = 850.0;
const ARCH_DEEPEN: f32 = 3.5;

/// Расстояние от центра «по-квадратному» (мир квадратный, Дюны идут вдоль стен), с неровной кромкой.
pub fn edge_dist(fx: f32, fz: f32) -> f32 {
    match crate::patchworld::at(fx, fz) {
        At::Normal => {}
        At::Platform => return fx.abs().max(fz.abs()),
        At::Window(w) => return crate::patchworld::real(|| edge_dist(fx + w.dx as f32, fz + w.dz as f32)),
    }
    fx.abs().max(fz.abs()) + (fbm(fx * 0.004, fz * 0.004, 3, 501) - 0.5) * 2.0 * EDGE_WOBBLE
}

/// Архипелаг вокруг острова начинает подниматься отсюда (м от центра) и становится сушей к `LIFT_TO`.
const LIFT_FROM: f32 = 850.0;
const LIFT_TO: f32 = 1320.0;
/// На сколько поднимается суша у Дюн: дно моря (BASE) выходит выше воды.
const LIFT: f32 = 17.0;
/// Дальше этого (м от центра «по-квадратному») моря нет даже с ямами: суша поднята целиком.
pub const NO_SEA_BEYOND: f32 = LIFT_TO + EDGE_WOBBLE + 20.0;
/// Дюны начинаются с `DUNES_FROM` и полностью вступают через `DUNES_BLEND` м.
pub const DUNES_FROM: f32 = 1350.0;
pub const DUNES_BLEND: f32 = 120.0;
/// Насколько неровна граница зон, м.
const EDGE_WOBBLE: f32 = 90.0;

/// Биом поверхности. Пока два: наш остров и Дюны у края мира; новые биомы добавятся сюда.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Biome {
    #[default]
    Dream,
    Dunes,
    /// Янтарный Лес: клёны, оранжевая трава (docs/archive/AMBER_SULFUR.md).
    Amber,
}

/// Биом в точке (Дюны — где их вес больше половины, потом Янтарный Лес).
pub fn biome_at(x: f32, z: f32) -> Biome {
    if dune_weight(x, z) > 0.5 {
        Biome::Dunes
    } else if amber_weight(x, z) > 0.5 {
        Biome::Amber
    } else {
        Biome::Dream
    }
}

/// Янтарных Лесов в мире несколько (`FOREST_COUNT`), каждый — кусок кольца вокруг острова:
/// своё направление, ширина, начало от `AMBER_NEAR` (в двух шагах от острова) до `AMBER_FAR`
/// и длина. Всё случайно от зерна мира.
pub const AMBER_NEAR: f32 = 70.0;
pub const AMBER_FAR: f32 = 1000.0;
const FOREST_COUNT: (u32, u32) = (2, 4);
/// Длина леса от начала, м (дальше обрезают Дюны).
const FOREST_LEN: (f32, f32) = (350.0, 750.0);
/// Полуширина сектора, рад.
const FOREST_HALF: (f32, f32) = (0.3, 0.65);
const AMBER_BLEND: f32 = 110.0;
const AMBER_SIDE_BLEND: f32 = 0.16;

/// Один Янтарный Лес.
#[derive(Clone, Copy, Debug)]
pub struct Forest {
    /// Направление, рад: 0 — на север (−Z), π/2 — на восток (+X).
    pub axis: f32,
    /// Начало и конец, м от центра «по-квадратному».
    pub from: f32,
    pub to: f32,
    pub half: f32,
}

/// Все леса этого мира (первые `n` из массива).
pub fn amber_forests() -> ([Forest; 4], usize) {
    let r = |i: u32, k: u32| hash(17 + i as i32 * 5, 23 + k as i32, 7771);
    let n = (FOREST_COUNT.0 + (r(9, 9) * (FOREST_COUNT.1 - FOREST_COUNT.0 + 1) as f32) as u32).min(FOREST_COUNT.1) as usize;
    let mut out = [Forest { axis: 0.0, from: f32::MAX, to: f32::MAX, half: 0.0 }; 4];
    for (i, f) in out.iter_mut().enumerate().take(n) {
        let i = i as u32;
        let from = AMBER_NEAR + r(i, 1) * (AMBER_FAR - AMBER_NEAR);
        *f = Forest {
            axis: r(i, 0) * std::f32::consts::TAU,
            from,
            to: from + FOREST_LEN.0 + r(i, 2) * (FOREST_LEN.1 - FOREST_LEN.0),
            half: FOREST_HALF.0 + r(i, 3) * (FOREST_HALF.1 - FOREST_HALF.0),
        };
    }
    (out, n)
}

/// Где начинается ближайший к центру Янтарный Лес, м.
pub fn amber_from() -> f32 {
    let (f, n) = amber_forests();
    f[..n].iter().map(|f| f.from).fold(f32::MAX, f32::min)
}

/// Точка на оси леса `k` в `depth` м от его начала (для тестов).
#[allow(dead_code)]
pub fn amber_point(k: usize, depth: f32) -> (f32, f32) {
    let f = amber_forests().0[k];
    // Расстояние «по-квадратному», как у кромки леса.
    let (x, z) = (f.axis.sin(), -f.axis.cos());
    let d = (f.from + depth) / x.abs().max(z.abs());
    (x * d, z * d)
}

/// Леса без вычета Дюн (по ним поднимается суша).
fn amber_shape(fx: f32, fz: f32) -> f32 {
    let (forests, n) = amber_forests();
    let forests = &forests[..n];
    // Ближе самого ближнего леса шум не считаем: там точно не лес.
    let near = fx.abs().max(fz.abs());
    if forests.iter().all(|f| near < f.from - EDGE_WOBBLE - 1.0 || near > f.to + EDGE_WOBBLE + 1.0) {
        return 0.0;
    }
    let smooth = |t: f32| {
        let t = t.clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let heading = fx.atan2(-fz);
    let mut wobble: Option<f32> = None;
    let mut edge: Option<f32> = None;
    let mut best = 0.0f32;
    for f in forests {
        // Угол от оси леса.
        let ang = ((heading - f.axis + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI).abs();
        if ang > f.half + 0.25 + AMBER_SIDE_BLEND {
            continue;
        }
        let wob = *wobble.get_or_insert_with(|| (fbm(fx * 0.003, fz * 0.003, 2, 611) - 0.5) * 0.5 * 0.8);
        let side = smooth((f.half + wob * (f.half / 0.72) - ang) / AMBER_SIDE_BLEND);
        if side <= 0.0 {
            continue;
        }
        let e = *edge.get_or_insert_with(|| edge_dist(fx, fz));
        let w = side * smooth((e - f.from) / AMBER_BLEND) * smooth((f.to - e) / AMBER_BLEND);
        best = best.max(w);
    }
    best
}

/// Насколько точка в Янтарном Лесу: 0 — нет, 1 — целиком. В Дюнах 0.
pub fn amber_weight(fx: f32, fz: f32) -> f32 {
    match crate::patchworld::at(fx, fz) {
        At::Normal => {}
        At::Platform => return 0.0,
        At::Window(w) => return crate::patchworld::real(|| amber_weight(fx + w.dx as f32, fz + w.dz as f32)) * w.edge,
    }
    let a = amber_shape(fx, fz);
    if a <= 0.0 {
        return 0.0;
    }
    a * (1.0 - dune_weight(fx, fz))
}

/// Насколько точка в Дюнах: 0 — нет, 1 — целиком.
pub fn dune_weight(fx: f32, fz: f32) -> f32 {
    match crate::patchworld::at(fx, fz) {
        At::Normal => {}
        At::Platform => return 0.0,
        At::Window(w) => return crate::patchworld::real(|| dune_weight(fx + w.dx as f32, fz + w.dz as f32)) * w.edge,
    }
    // Ближе к центру Дюн точно нет: шум не считаем (старый мир 512 м не меняется).
    if fx.abs().max(fz.abs()) < DUNES_FROM - EDGE_WOBBLE - 1.0 {
        return 0.0;
    }
    let t = ((edge_dist(fx, fz) - DUNES_FROM) / DUNES_BLEND).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Насколько глубоко точка в Дюнах: 0 у кромки, 1 у стены мира (для предупреждений Кевина).
#[allow(dead_code)]
pub fn dune_depth(x: f32, z: f32) -> f32 {
    let half = super::world_half_size();
    ((edge_dist(x, z) - DUNES_FROM) / (half - DUNES_FROM)).clamp(0.0, 1.0)
}

/// Рельеф Дюн: песчаная равнина, гряды барханов поперёк ветра, местами голые горы.
fn dune_height(fx: f32, fz: f32) -> f32 {
    // Гряды: пологий наветренный склон и крутой подветренный, линии гнутся шумом.
    let warp = fbm(fx * 0.006, fz * 0.006, 2, 520) * 70.0;
    let u = (fx * 0.83 + fz * 0.56 + warp) / 46.0;
    let f = u - u.floor();
    let p = if f < 0.78 { f / 0.78 } else { (1.0 - f) / 0.22 };
    let p = p * p * (3.0 - 2.0 * p);
    let size = 0.45 + fbm(fx * 0.01, fz * 0.01, 2, 530) * 0.9;
    let ridges = p * 6.5 * size;
    // Мелкая рябь песка.
    let ripple = fbm(fx * 0.08, fz * 0.08, 2, 540) * 0.6;
    // Голые горы: редкие пятна крупного шума поднимаются высоко.
    let m = ((fbm(fx * 0.0035, fz * 0.0035, 4, 550) - 0.58) / 0.22).clamp(0.0, 1.0);
    let mountain = m.powf(1.4) * 48.0;
    DUNE_BASE + ridges * (1.0 - m) + ripple + mountain
}

/// Высота песчаной равнины Дюн.
const DUNE_BASE: f32 = 22.0;

/// Насколько точка Дюн — гора (для цвета: голый камень вместо песка).
pub fn mountain_weight(fx: f32, fz: f32) -> f32 {
    match crate::patchworld::at(fx, fz) {
        At::Normal => {}
        At::Platform => return 0.0,
        At::Window(w) => return crate::patchworld::real(|| mountain_weight(fx + w.dx as f32, fz + w.dz as f32)),
    }
    if dune_weight(fx, fz) <= 0.0 {
        return 0.0;
    }
    ((fbm(fx * 0.0035, fz * 0.0035, 4, 550) - 0.64) / 0.1).clamp(0.0, 1.0)
}

/// Крупный рельеф (без мелочи): ниже воды — здесь море, а не ямка на суше.
pub fn coarse_height(x: i32, z: i32) -> f32 {
    match crate::patchworld::at(x as f32, z as f32) {
        At::Normal => {}
        At::Platform => return crate::patchworld::PLATFORM_Y,
        At::Window(w) => return crate::patchworld::real(|| coarse_height(x + w.dx, z + w.dz)) - w.lift,
    }
    let (fx, fz) = (x as f32, z as f32);
    if dune_weight(fx, fz) > 0.0 {
        return DUNE_BASE;
    }
    let mut h = BASE + fbm(fx * 0.007, fz * 0.007, 2, 1).powf(1.6) * 52.0;
    if h > 21.0 {
        h = 21.0 + (h - 21.0) * 0.4;
    }
    h + land_lift(fx, fz)
}

/// Остров, архипелаг и суша до Дюн.
fn island_height(x: i32, z: i32) -> f32 {
    let h = island_base(x, z);
    super::brooks::carve(x as f32, z as f32, h)
}

/// Рельеф острова без речек и прудов Янтарного Леса: по нему они выбирают уровень воды.
pub(crate) fn island_base(x: i32, z: i32) -> f32 {
    let (fx, fz) = (x as f32, z as f32);
    let lift = land_lift(fx, fz);
    let shape = |n: f32| {
        // Степень делает низины шире, а холмы круглее.
        let mut h = BASE + n.powf(1.6) * 52.0;
        // Low hills: everything above 21 m is squashed, peaks stay gentle.
        if h > 21.0 {
            h = 21.0 + (h - 21.0) * 0.4;
        }
        h + lift
    };
    let mut h = shape(fbm(fx * 0.007, fz * 0.007, 5, 1));
    // Мелкие ямки на суше засыпаем: там, где крупный рельеф выше моря, дно не ниже воды.
    // Иначе получаются лужи в пару сантиметров, где вода мерцает.
    let water = super::SEA_LEVEL as f32 + 0.6;
    let coarse = shape(fbm(fx * 0.007, fz * 0.007, 2, 1));
    let land = ((coarse - water - 0.5) / 2.0).clamp(0.0, 1.0);
    h += (h.max(water + 0.3) - h) * land * land * (3.0 - 2.0 * land);
    // Wide beaches: near the shoreline the slope is 3x gentler, so sand strips get wider.
    let shore = super::SEA_LEVEL as f32 + 1.6;
    let d = h - shore;
    h = shore + d - 0.65 * 3.5 * (d / 3.5).tanh();
    // У самой кромки воды склон круче: мелководье в пару сантиметров почти не бывает.
    h += 0.35 * ((h - water) / 0.25).tanh();
    // У точки появления суша.
    let d = (fx * fx + fz * fz).sqrt();
    h += (1.0 - (d / 70.0).min(1.0)) * 8.0;
    h
}

/// Нижняя высота рельефа: меньше — больше моря.
const BASE: f32 = 0.5;

/// За сколько метров за стеной мир полностью «тает» в сон.
pub const DREAM_FADE: f32 = 170.0;

/// Насколько точка за стеной мира: 0 внутри и у самой стены, 1 там, где мир растаял.
pub fn dream_fade(x: f32, z: f32) -> f32 {
    let out = (x.abs().max(z.abs()) - super::world_half_size()).max(0.0);
    let t = (out / DREAM_FADE).min(1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Высота за стеной: у стены совпадает с обычной, дальше холмы расплываются
/// в огромные пологие волны, без мелких подробностей.
pub fn far_height(x: i32, z: i32) -> f32 {
    let base = node_height(x, z);
    let t = dream_fade(x as f32, z as f32);
    if t <= 0.0 {
        return base;
    }
    let (fx, fz) = (x as f32, z as f32);
    let soft = 9.0 + fbm(fx * 0.0035, fz * 0.0035, 2, 9).powf(1.3) * 60.0;
    base + (soft - base) * t
}

/// Цвет за стеной: краски выцветают в бледную сиреневатую дымку.
pub fn far_color(x: i32, z: i32, h: f32, normal_y: f32) -> [f32; 3] {
    let c = node_color(x, z, h, normal_y);
    let t = dream_fade(x as f32, z as f32);
    let gray = c[0] * 0.3 + c[1] * 0.55 + c[2] * 0.15;
    let pale = mix([gray, gray, gray], [0.86, 0.82, 0.95], 0.45);
    mix(c, pale, t)
}

/// Точная высота поверхности в любой точке, совпадает с треугольниками меша.
pub fn surface_y(x: f32, z: f32) -> f32 {
    let (x0, z0) = (x.floor(), z.floor());
    let (fx, fz) = (x - x0, z - z0);
    let (xi, zi) = (x0 as i32, z0 as i32);
    // Яма дошла до шахты: клетки рельефа нет, под ней пол шахты.
    if crate::camp::mine::open_cell(xi, zi) {
        return crate::camp::mine::open_floor(x, z);
    }
    let h00 = node_height(xi, zi);
    let h10 = node_height(xi + 1, zi);
    let h01 = node_height(xi, zi + 1);
    let h11 = node_height(xi + 1, zi + 1);
    // Клетка делится диагональю (0,0)-(1,1), как в mesh.
    if fx >= fz {
        h00 + (h10 - h00) * fx + (h11 - h10) * fz
    } else {
        h00 + (h11 - h01) * fx + (h01 - h00) * fz
    }
}

/// Цвет травы в узле: два оттенка, плавно чередуются пятнами.
pub fn grass_color(x: i32, z: i32) -> [f32; 3] {
    if let At::Window(w) = crate::patchworld::at(x as f32, z as f32) {
        return crate::patchworld::real(|| grass_color(x + w.dx, z + w.dz));
    }
    let variation = fbm(x as f32 * 0.05, z as f32 * 0.05, 3, 40);
    // Ярко-салатовая, как у референса (docs/ART.md).
    let green = mix([0.34, 0.66, 0.15], [0.46, 0.77, 0.19], variation);
    // В Янтарном Лесу трава оранжевая, как листья клёнов.
    let amber = amber_weight(x as f32, z as f32);
    if amber <= 0.0 {
        return green;
    }
    mix(green, mix([0.80, 0.42, 0.12], [0.93, 0.58, 0.17], variation), amber)
}

/// Мох в саду Царь-Древа: приглушённый, с бирюзой и тёплыми пятнами.
fn moss_color(x: i32, z: i32) -> [f32; 3] {
    let n = fbm(x as f32 * 0.16, z as f32 * 0.16, 2, 41);
    mix([0.28, 0.52, 0.38], [0.56, 0.66, 0.34], n)
}

/// Трава сада: обычная, уходящая в цвет мха на долю `k`.
pub fn moss_mix(x: i32, z: i32, k: f32) -> [f32; 3] {
    mix(grass_color(x, z), moss_color(x, z), k)
}

/// Цвет поверхности в узле; в саду Царь-Древа земля мшистая.
pub fn node_color(x: i32, z: i32, h: f32, normal_y: f32) -> [f32; 3] {
    let c = ground_color(x, z, h, normal_y);
    let k = if h > SEA_LEVEL as f32 + 0.8 { crate::structures::king::garden_at(x as f32, z as f32) } else { 0.0 };
    if k > 0.0 { mix(c, moss_color(x, z), k) } else { c }
}

/// Трава, песок у воды, камень на крутых склонах.
fn ground_color(x: i32, z: i32, h: f32, normal_y: f32) -> [f32; 3] {
    if crate::testworld::active() && (h - crate::testworld::PLATFORM_Y).abs() < 0.3 {
        return crate::testworld::color(x, z);
    }
    match crate::patchworld::at(x as f32, z as f32) {
        At::Normal => {}
        At::Platform if (h - crate::patchworld::PLATFORM_Y).abs() < 0.3 => return crate::patchworld::color(x, z),
        // Выкопанная платформа: обычные цвета земли и камня.
        At::Platform => return crate::patchworld::real(|| ground_color(x, z, h, normal_y)),
        At::Window(w) => {
            let c = crate::patchworld::real(|| ground_color(x + w.dx, z + w.dz, h + w.lift, normal_y));
            return mix(crate::patchworld::color(x, z), c, w.edge);
        }
    }
    let grass = grass_color(x, z);
    // Сухой песок светлый, почти кремовый; у воды мокрый и темнее (это пользователю нравится).
    let dry_sand = [0.94, 0.85, 0.65];
    let wet_sand = [0.84, 0.71, 0.49];
    let rock = [0.58, 0.56, 0.60];
    let sea = SEA_LEVEL as f32;

    // Граница пляжа на 2.2-4.2 м выше воды, неровная, как настоящая кромка травы.
    let edge_noise = fbm(x as f32 * 0.09, z as f32 * 0.09, 2, 77);
    let beach_line = sea + 2.8 + edge_noise * 2.2;
    // Резкий переход: трава кончается почти сразу, без длинного градиента.
    let beach = ((beach_line - h) / 0.2).clamp(0.0, 1.0);
    // У самой воды песок мокрый и темнее.
    // Мокрая полоса только у кромки, дно под водой снова светлое.
    let wet = ((sea + 1.0 - h) / 0.2).clamp(0.0, 1.0) * ((h - (sea - 0.2)) / 0.4).clamp(0.0, 1.0);
    let sand = mix(dry_sand, wet_sand, wet);

    let steep = ((0.80 - normal_y) / 0.12).clamp(0.0, 1.0);
    let c = mix(grass, sand, beach);
    // Берега и дно речек и прудов Янтарного Леса: мокрый песок, дно чуть темнее.
    let brook = super::brooks::shore(x as f32, z as f32);
    let c = if brook > 0.0 { mix(c, mix(wet_sand, [0.62, 0.52, 0.38], brook * brook), brook) } else { c };
    // Тропинка лагеря: утоптанная земля с пятнами.
    let path = crate::camp::layout::path_weight(x as f32, z as f32);
    let c = if path > 0.0 {
        let spot = fbm(x as f32 * 0.7, z as f32 * 0.7, 2, 302);
        mix(c, mix([0.60, 0.46, 0.30], [0.70, 0.56, 0.38], spot), path)
    } else {
        c
    };
    // Склон ямы от кирки — земля (или песок у пляжа), а не серая скала. Склон от лопаты —
    // та же трава или песок, что сверху: лопата опускает и поднимает землю, а не копает.
    let near = |f: &dyn Fn(i32, i32) -> bool| (-1..=1).any(|dz| (-1..=1).any(|dx| f(x + dx, z + dz)));
    let touched = DUG_ANY.load(Ordering::Relaxed) && near(&|x, z| dug_depth(x, z).abs() > 0.02);
    let shaped = touched && near(&|x, z| dug_depth(x, z).abs() > 0.02 && is_shaped(x, z));
    let dug = touched && near(&|x, z| dug_depth(x, z).abs() > 0.02 && !is_shaped(x, z));
    let wall = if dug {
        mix([0.45, 0.31, 0.19], sand, beach)
    } else if shaped {
        c
    } else {
        // Склоны холмов зелёные, голый камень — только у самого берега.
        mix(c, rock, beach)
    };
    let c = mix(c, wall, steep);
    dune_color(x, z, c, normal_y)
}

/// Дюны: бледный выгоревший песок с полосами по гребням, на горах голый буро-серый камень.
fn dune_color(x: i32, z: i32, c: [f32; 3], normal_y: f32) -> [f32; 3] {
    let (fx, fz) = (x as f32, z as f32);
    let w = dune_weight(fx, fz);
    if w <= 0.0 {
        return c;
    }
    let n = fbm(fx * 0.05, fz * 0.05, 2, 560);
    let sand = mix([0.86, 0.74, 0.55], [0.93, 0.83, 0.64], n);
    // Подветренные крутые склоны темнее.
    let lee = ((0.93 - normal_y) / 0.2).clamp(0.0, 1.0);
    let sand = mix(sand, [0.76, 0.62, 0.44], lee * 0.6);
    let rock = mix([0.52, 0.47, 0.43], [0.62, 0.57, 0.52], n);
    let m = mountain_weight(fx, fz).max(((0.72 - normal_y) / 0.1).clamp(0.0, 1.0) * mountain_weight(fx, fz).max(0.3));
    mix(c, mix(sand, rock, m), w)
}

/// Что лежит на поверхности: от этого зависит, что здесь растёт.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ground {
    Grass,
    Sand,
    /// Крутой склон, голый камень.
    Cliff,
    Underwater,
}

/// Почва в точке мира по тем же правилам, что и цвет рельефа.
/// На сколько метров точка выше границы пляжа (меньше нуля — песок). Трава редеет к песку.
pub fn above_beach(x: f32, z: f32) -> f32 {
    let (xi, zi) = (x.round() as i32, z.round() as i32);
    let edge_noise = fbm(xi as f32 * 0.09, zi as f32 * 0.09, 2, 77);
    surface_y(x, z) + crate::patchworld::lift(x, z) - (SEA_LEVEL as f32 + 2.8 + edge_noise * 2.2)
}

pub fn ground_at(x: f32, z: f32) -> Ground {
    let (xi, zi) = (x.round() as i32, z.round() as i32);
    let h = surface_y(x, z);
    let sea = SEA_LEVEL as f32;
    if super::brooks::wet(x, z, h) {
        return Ground::Underwater;
    }
    // В окне мира патча рельеф опущен: с морем и пляжем сравниваем настоящую высоту.
    let h = h + crate::patchworld::lift(x, z);
    if h < sea + 0.6 {
        return Ground::Underwater;
    }
    let dx = node_height(xi - 1, zi) - node_height(xi + 1, zi);
    let dz = node_height(xi, zi - 1) - node_height(xi, zi + 1);
    let normal_y = 2.0 / (dx * dx + 4.0 + dz * dz).sqrt();
    if super::brooks::shore(x, z) > 0.5 {
        return Ground::Sand;
    }
    if dune_weight(x, z) > 0.5 {
        return if normal_y < 0.72 && mountain_weight(x, z) > 0.0 { Ground::Cliff } else { Ground::Sand };
    }
    if normal_y < 0.8 {
        return Ground::Cliff;
    }
    let edge_noise = fbm(xi as f32 * 0.09, zi as f32 * 0.09, 2, 77);
    if h < sea + 2.8 + edge_noise * 2.2 {
        Ground::Sand
    } else {
        Ground::Grass
    }
}

/// Почва узла до копания: песок у воды и под водой, иначе земля (трава).
pub fn natural_ground(x: i32, z: i32) -> Ground {
    let h = natural_height(x, z);
    let sea = SEA_LEVEL as f32;
    let edge_noise = fbm(x as f32 * 0.09, z as f32 * 0.09, 2, 77);
    if super::brooks::wet(x as f32, z as f32, h) {
        return Ground::Underwater;
    }
    let h = h + crate::patchworld::lift(x as f32, z as f32);
    if h < sea + 0.6 {
        Ground::Underwater
    } else if h < sea + 2.8 + edge_noise * 2.2 || dune_weight(x as f32, z as f32) > 0.5 || super::brooks::shore(x as f32, z as f32) > 0.5 {
        Ground::Sand
    } else {
        Ground::Grass
    }
}

/// Цвет выкопанного места: земля или мокрый песок, глубже — камень.
pub fn dug_color(x: i32, z: i32, c: [f32; 3]) -> [f32; 3] {
    let depth = natural_height(x, z) - node_height(x, z);
    if depth <= 0.02 {
        return c;
    }
    let soil = match natural_ground(x, z) {
        Ground::Grass => [0.45, 0.31, 0.19],
        _ => [0.80, 0.66, 0.43],
    };
    // Глубже — камень: нейтральный серый, как щели между подземными глыбами
    // (mining::bedrock). Серо-сиреневый в тени ямы казался водой, поэтому без синевы.
    // Переход плавный: земля сереет с 0,4 м и к слою камня (`STONE_DEPTH`) уже серая,
    // так что глыбы mining::bedrock появляются не на бурой земле.
    let k = ((depth - 0.4) / (STONE_DEPTH - 0.6)).clamp(0.0, 1.0);
    let soil = mix(soil, [0.50, 0.49, 0.48], k * k * (3.0 - 2.0 * k));
    mix(c, soil, (depth / 0.15).min(1.0))
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surface_matches_nodes() {
        for (x, z) in [(0, 0), (5, -7), (-30, 12)] {
            let expected = node_height(x, z);
            assert!((surface_y(x as f32, z as f32) - expected).abs() < 1e-4);
        }
    }

    #[test]
    fn spawn_is_above_sea() {
        assert!(node_height(0, 0) > SEA_LEVEL as f32 + 1.0);
    }
}

/// Старый мир (остров 512 м): его рельеф в большом мире не изменился.
pub const LEGACY_HALF: i32 = 256;

/// Доля моря вокруг острова (старый мир 512 м) при текущем зерне (по сетке с шагом 8 м).
pub fn water_share() -> f32 {
    let half = LEGACY_HALF;
    let water = crate::water::WATER_Y;
    let (mut wet, mut all) = (0, 0);
    for z in (-half..half).step_by(8) {
        for x in (-half..half).step_by(8) {
            all += 1;
            if node_height(x, z) < water {
                wet += 1;
            }
        }
    }
    wet as f32 / all as f32
}

#[cfg(test)]
mod survey {
    use super::*;

    /// Крутые травяные склоны (раньше были лысыми) для снимков: `cargo test steep_spots -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn steep_spots() {
        let _seed = lock_seed(std::env::var("DREAMORE_SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(0));
        let mut best: Vec<(usize, i32, i32)> = Vec::new();
        for z in (-1200..1200).step_by(12) {
            for x in (-1300..1300).step_by(12) {
                let steep = |x: i32, z: i32| ground_at(x as f32, z as f32) == Ground::Cliff && natural_ground(x, z) == Ground::Grass;
                let n = (0..9).filter(|i| steep(x + (i % 3) * 4, z + (i / 3) * 4)).count();
                if n >= 3 {
                    best.push((n, x, z));
                }
            }
        }
        best.sort_by(|a, b| b.0.cmp(&a.0));
        for (n, x, z) in best.iter().take(6) {
            let h = |dx, dz| node_height(x + dx, z + dz);
            println!("STEEP {n} {x} {z} h {:.1} уклон {:.1} {:.1}", h(4, 4), h(8, 4) - h(0, 4), h(4, 8) - h(4, 0));
        }
        println!("всего {}", best.len());
    }

    #[test]
    #[ignore]
    fn find_spots() {
        set_world_seed(0);
        crate::water::refresh_sea();
        let sea = SEA_LEVEL as f32;
        let mut grass = 0;
        let mut dry = 0;
        for r in (10..200).step_by(3) {
            for k in 0..24 {
                let a = k as f32 / 24.0 * std::f32::consts::TAU;
                let (x, z) = ((a.cos() * r as f32) as i32, (a.sin() * r as f32) as i32);
                let h = node_height(x, z);
                let flat = (-2..=2).all(|d| (node_height(x + d, z) - h).abs() < 0.6 && (node_height(x, z + d) - h).abs() < 0.6);
                if grass < 3 && flat && natural_ground(x, z) == Ground::Grass && h > sea + 4.0 {
                    eprintln!("GRASS {x} {z} h {h:.1}");
                    grass += 1;
                }
                if dry < 3 && h < sea + 0.4 && !crate::water::is_sea(x as f32, z as f32) {
                    eprintln!("DRY {x} {z} h {h:.1}");
                    dry += 1;
                }
            }
        }
    }

    /// Доля моря по кольцам от центра (большой мир): `cargo test --release ring_water -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn ring_water() {
        for s in [0u32, 5, 12345] {
            set_world_seed(s);
            let mut line = format!("seed {s}:");
            for r in (0..2048).step_by(128) {
                let (mut wet, mut all) = (0, 0);
                for z in (-2048..2048).step_by(8) {
                    for x in (-2048..2048).step_by(8) {
                        let d = (x as i32).abs().max((z as i32).abs());
                        if d >= r && d < r + 128 {
                            all += 1;
                            if node_height(x, z) < crate::water::WATER_Y {
                                wet += 1;
                            }
                        }
                    }
                }
                line += &format!(" {}:{:.0}%", r, wet as f32 * 100.0 / all as f32);
            }
            eprintln!("{line}");
        }
        set_world_seed(0);
    }

    #[test]
    #[ignore]
    fn print_water_share() {
        for s in [0u32, 1, 2, 3, 77, 1234, 99999, 4242424] {
            set_world_seed(s);
            eprintln!("seed {s}: water {:.2}", water_share());
        }
        set_world_seed(0);
    }
}
