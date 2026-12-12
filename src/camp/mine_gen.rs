//! Генератор шахты (промпт «Pixel-art 3D», этап 4): ходы по сетке, а не «черви» из шума.
//! Узлы сетки через `cell` метров, от зала у лифта растёт дерево ходов (прямые, повороты,
//! развилки T, перекрёстки, тупики), несколько лишних рёбер дают кольца. В части узлов —
//! широкие залы. Крепь «два столба + балка» каждые `support_step` м, иногда с раскосом.
//! Рельсы со шпалами идут по самой длинной линии от лифта, на поворотах — дугой, в конце тупик.
//! Всё зависит только от зерна мира; ручки — в `assets/config/mine.ron` (`MineGenParams`).

use super::layout::MINE;
use super::mine::{self, HALF, OrePlan, VOXEL, VeinSpot, Plan, SulfurZone, SupportPlan, Tunnel};
use super::ore::Mineral;
use crate::nature::models::Rng;
use bevy::prelude::*;
use serde::Deserialize;
use std::collections::{HashMap, HashSet, VecDeque};

/// Ручки генератора. Файл `assets/config/mine.ron` читается при постройке шахты
/// (новый мир или перезапуск), без файла — значения по умолчанию.
#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct MineGenParams {
    /// Шаг сетки ходов, м (кратно шагу крепи — рамы ложатся ровно).
    pub cell: f32,
    /// Сетка от −radius до radius узлов по x и z.
    pub radius: i32,
    /// Сколько узлов в дереве ходов.
    pub nodes: usize,
    /// Сколько лишних рёбер (кольца, перекрёстки).
    pub loops: usize,
    /// Вероятность идти дальше прямо (длинные прямые ходы, ref 06).
    pub straight: f32,
    /// Случайный сдвиг узлов, м: ходы чуть неровные.
    pub jitter: f32,
    /// Полуширина и высота хода, м (промпт: 3,5 × 3).
    pub half_w: f32,
    pub height: f32,
    /// Шероховатость стен (амплитуда шума плотности).
    pub wall_noise: f32,
    /// Зал в узле: вероятность, полуширина, высота.
    pub chamber_chance: f32,
    pub chamber_w: (f32, f32),
    pub chamber_h: f32,
    /// Шаг крепи, м; доля крепей с раскосом; факел на каждой n-й.
    pub support_step: f32,
    pub brace_chance: f32,
    pub torch_every: u32,
    /// Шанс руды на место между двумя рамами; в зале — сколько выступов.
    pub ore_chance: f32,
    pub chamber_ores: (u32, u32),
    /// Большие пещеры: сколько на шахту, полуширина (от, до), высота купола, выступов руды (от, до).
    pub caves: u32,
    pub cave_w: (f32, f32),
    pub cave_h: f32,
    pub cave_ores: (u32, u32),
    /// Какую долю выступов руды из плана ставить (номера не сдвигаются — можно менять всегда).
    pub ore_keep: f32,
    /// Жилы в толще камня: сколько на шахту и сколько выступов в одной (от, до).
    pub vein_count: u32,
    pub vein_len: (u32, u32),
    /// Вторая ветка рельсов (кроме главной линии).
    pub second_rail: bool,
    /// Плиты стен: доля граней с плитой, размер плиты, доля второго слоя.
    pub slab_chance: f32,
    pub slab_size: (f32, f32),
    pub slab_second: f32,
    /// Толщина плиты и насколько она выдвинута из стены, м.
    pub slab_thick: f32,
    pub slab_out: f32,
}

impl Default for MineGenParams {
    fn default() -> Self {
        Self {
            cell: 9.0,
            radius: 4,
            nodes: 30,
            loops: 4,
            straight: 0.6,
            jitter: 0.6,
            half_w: 1.75,
            height: 3.6,
            wall_noise: 0.22,
            chamber_chance: 0.12,
            chamber_w: (3.6, 4.8),
            chamber_h: 4.6,
            support_step: 3.0,
            brace_chance: 0.25,
            torch_every: 2,
            ore_chance: 0.35,
            chamber_ores: (3, 5),
            caves: 3,
            cave_w: (6.5, 8.0),
            cave_h: 8.5,
            cave_ores: (46, 60),
            ore_keep: 0.5,
            vein_count: 110,
            vein_len: (4, 8),
            second_rail: true,
            slab_chance: 0.55,
            slab_size: (0.45, 0.95),
            slab_second: 0.15,
            slab_thick: 0.24,
            slab_out: 0.03,
        }
    }
}

const CONFIG: &str = "config/mine.ron";

impl MineGenParams {
    pub fn load() -> Self {
        let path = crate::assets_dir().join(CONFIG);
        match std::fs::read_to_string(&path) {
            Ok(text) => ron::from_str(&text).unwrap_or_else(|e| {
                warn!("mine.ron: {e}");
                Self::default()
            }),
            Err(_) => Self::default(),
        }
    }
}

/// Общая копия ручек: стены строятся в `mine.rs` без доступа к ресурсам.
static PARAMS: std::sync::RwLock<Option<MineGenParams>> = std::sync::RwLock::new(None);

pub fn params() -> MineGenParams {
    PARAMS.read().ok().and_then(|g| g.clone()).unwrap_or_default()
}

pub fn set_params(p: MineGenParams) {
    if let Ok(mut g) = PARAMS.write() {
        *g = Some(p);
    }
}

type Node = IVec2;

const DIRS: [Node; 4] = [IVec2::new(1, 0), IVec2::new(0, 1), IVec2::new(-1, 0), IVec2::new(0, -1)];

fn edge(a: Node, b: Node) -> (Node, Node) {
    if (a.x, a.y) < (b.x, b.y) { (a, b) } else { (b, a) }
}

/// План всей шахты: этажи по очереди. Верхний идёт первым и не зависит от остальных,
/// поэтому номера руды и жил в старых сохранениях не сдвинулись.
pub fn plan(seed: u32, p: &MineGenParams) -> Plan {
    let mut all = floor_plan(seed, 0, p, Node::ZERO, None);
    let mut entries = vec![all.entries[0]];
    let mut ramps: Vec<Tunnel> = Vec::new();
    let mut ramp_supports: Vec<SupportPlan> = Vec::new();
    let mut last_nodes = node_spots(&all.tunnels, p);
    let mut last_tunnels = all.tunnels.clone();
    for floor in 1..mine::FLOORS {
        // Ниже лифта этаж начинается у низа спуска с верхнего этажа (не под стволом).
        // Спуск не должен проходить сквозь ходы этажей (иначе дыра в полу): берём первый чистый.
        let f = if floor < mine::LIFT_FLOORS {
            floor_plan(seed, floor, p, Node::ZERO, None)
        } else {
            // Верхний этаж уже готов: спуск не должен задевать его ходы. Нижний строится вокруг спуска.
            let options = ramp_options(seed, floor, p, &last_nodes);
            let (start, ramp) = options
                .iter()
                .find(|(_, r)| !ramp_hits(r, &last_tunnels) && !ramp_hits(r, &ramps) && ramps.iter().all(|o| o.b.xz().distance(r.a.xz()) > 16.0))
                .or(options.first())
                .copied()
                .unwrap_or_else(|| fallback_ramp(floor, p));
            let f = floor_plan(seed, floor, p, start, Some(ramp));
            let d = ramp.b - ramp.a;
            let yaw = d.x.atan2(d.z);
            let n = (d.xz().length() / 4.0) as usize;
            for k in 1..n {
                let at = ramp.a + d * (k as f32 / n as f32);
                ramp_supports.push(SupportPlan { at, yaw, torch: k % 2 == 0, brace: false });
            }
            ramps.push(ramp);
            f
        };
        last_nodes = node_spots(&f.tunnels, p);
        last_tunnels = f.tunnels.clone();
        entries.push(f.entries[0]);
        all.caves.extend(f.caves);
        all.tunnels.extend(f.tunnels);
        all.supports.extend(f.supports);
        all.ores.extend(f.ores);
        all.rails.extend(f.rails);
        all.posts.extend(f.posts);
        let base = p.vein_count * floor as u32;
        all.veins.extend(f.veins.into_iter().map(|v| VeinSpot { vein: v.vein + base, ..v }));
    }
    all.tunnels.extend(ramps);
    all.supports.extend(ramp_supports);
    all.entries = entries;
    // Серные зоны: их ходы и руда идут после всего прежнего (номера руды в сохранениях не сдвигаются).
    sulfur_zones(seed, p, &mut all);
    all
}

/// Узлы этажа (круглые площадки ходов): где можно начать спуск или поставить зону.
fn node_spots(tunnels: &[Tunnel], p: &MineGenParams) -> Vec<Vec3> {
    tunnels.iter().filter(|t| t.a == t.b && (t.w - (p.half_w + 0.15)).abs() < 0.01).map(|t| t.a).collect()
}

/// Задевает ли спуск (кроме концов) чужие ходы: тогда в полу или своде дыра.
fn ramp_hits(ramp: &Tunnel, others: &[Tunnel]) -> bool {
    (3..=17).any(|k| {
        let q = ramp.a.lerp(ramp.b, k as f32 / 20.0);
        others.iter().any(|t| [q - Vec3::Y * 1.2, q + Vec3::Y * 1.7, q + Vec3::Y * (ramp.h + 1.2)].iter().any(|s| mine::tunnel_sdf(*s, t) < 0.8))
    })
}

fn fallback_ramp(floor: usize, p: &MineGenParams) -> (Node, Tunnel) {
    let n = Node::new(p.radius.max(1) - 1, 0);
    let b = Vec3::new(MINE.x + n.x as f32 * p.cell, mine::level_y(floor), MINE.y);
    (n, Tunnel { a: b + Vec3::new(0.0, mine::GAP, -p.cell * 4.0), b, w: p.half_w, h: p.height })
}

/// Варианты спуска на этаж `floor` (лучшие первыми): от узла этажа выше к узлу сетки этажа ниже,
/// 38–52 м по горизонтали (уклон не круче ~23°), в стороне от ствола лифта.
fn ramp_options(seed: u32, floor: usize, p: &MineGenParams, above: &[Vec3]) -> Vec<(Node, Tunnel)> {
    let mut rng = Rng::new(0x5AC0_0001 ^ ((seed as u64) << 6) ^ floor as u64);
    let r = p.radius.max(1);
    let lim = HALF as f32 * VOXEL - 6.0;
    let center = Vec2::new(MINE.x, MINE.y);
    let y = mine::level_y(floor);
    let mut all: Vec<(f32, Node, Tunnel)> = Vec::new();
    for gz in -r..=r {
        for gx in -r..=r {
            let n = Node::new(gx, gz);
            if n.abs().max_element() < 2 {
                continue;
            }
            let b = Vec3::new(MINE.x + gx as f32 * p.cell, y, MINE.y + gz as f32 * p.cell);
            if (b.xz() - center).abs().max_element() > lim - 4.0 {
                continue;
            }
            for a in above {
                let len = a.xz().distance(b.xz());
                if !(43.0..=56.0).contains(&len) || a.xz().distance(center) < 14.0 {
                    continue;
                }
                // Отрезок далеко от ствола.
                let (pa, pb) = (a.xz() - center, b.xz() - center);
                let ab = pb - pa;
                let t = (-pa.dot(ab) / ab.length_squared()).clamp(0.0, 1.0);
                if (pa + ab * t).length() < 9.0 {
                    continue;
                }
                // Низ спуска — у края зала, вровень с полом (иначе в зал выходили бы ступенькой 2 м).
                let b = b + (a.xz() - b.xz()).normalize_or(Vec2::X).extend(0.0).xzy() * 4.6;
                all.push((rng.next(), n, Tunnel { a: *a, b, w: p.half_w, h: p.height }));
            }
        }
    }
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    all.into_iter().map(|(_, n, t)| (n, t)).collect()
}

/// Серные зоны: с 3-го этажа (номер 2) и глубже, случайно. Главная пещера на узле хода,
/// рядом яма под обрывом, в неё ведёт спуск, за ямой терраса ещё ниже. Больше серы и перидота.
/// Перерезают ли ямы `holes` (точка и радиус) ходы этажа так, что от входа больше не дойти
/// до пещеры `c` или до узлов, которые были связаны раньше (`linked`) и лежат вне ям.
fn cuts_floor(tunnels: &[Tunnel], linked: &[Vec3], entry: Vec3, level: f32, holes: &[(Vec3, f32)], c: Vec3) -> bool {
    let near = |q: Vec3, a: Vec3, b: Vec3, r: f32| {
        let ab = (b - a).xz();
        let k = ((q - a).xz().dot(ab) / ab.length_squared().max(1e-4)).clamp(0.0, 1.0);
        (a.xz() + ab * k).distance(q.xz()) < r
    };
    let cut = |t: &Tunnel| holes.iter().any(|(h, r)| near(*h, t.a, t.b, r + t.w + 0.5));
    let kept: Vec<Tunnel> = tunnels.iter().filter(|t| !cut(t)).copied().collect();
    let after = linked_from(&kept, entry, level);
    let has = |q: Vec3| after.iter().any(|l| l.distance(q) < 0.5);
    let inside = |q: Vec3| holes.iter().any(|(h, r)| h.xz().distance(q.xz()) < r + 2.5);
    !has(c) || linked.iter().any(|&n| !inside(n) && !has(n))
}

/// Концы ходов этажа на высоте `level`, связанные ходами с точкой `entry`.
fn linked_from(tunnels: &[Tunnel], entry: Vec3, level: f32) -> Vec<Vec3> {
    let flat: Vec<&Tunnel> = tunnels.iter().filter(|t| (t.a.y - level).abs() < 0.5 && (t.b.y - level).abs() < 0.5).collect();
    let mut seen: Vec<Vec3> = Vec::new();
    // Вход — конец ближайшего к нему хода.
    let Some(start) = flat.iter().flat_map(|t| [t.a, t.b]).min_by(|x, y| x.distance(entry).total_cmp(&y.distance(entry))) else {
        return seen;
    };
    let mut stack = vec![start];
    seen.push(start);
    while let Some(q) = stack.pop() {
        for t in &flat {
            // Узел может лежать и посередине хода (ответвление).
            let ab = t.b - t.a;
            let k = ((q - t.a).dot(ab) / ab.length_squared().max(1e-4)).clamp(0.0, 1.0);
            if (t.a + ab * k).distance(q) > 0.6 {
                continue;
            }
            for e in [t.a, t.b] {
                if !seen.iter().any(|s| s.distance(e) < 0.5) {
                    seen.push(e);
                    stack.push(e);
                }
            }
        }
    }
    seen
}

fn sulfur_zones(seed: u32, p: &MineGenParams, all: &mut Plan) {
    let mut rng = Rng::new(0x5017_F0E5 ^ ((seed as u64) << 5));
    let center = Vec2::new(MINE.x, MINE.y);
    let lim = HALF as f32 * VOXEL - 5.0;
    let nodes = node_spots(&all.tunnels, p);
    // Спуски между этажами: зона не должна их перерезать.
    let ramps: Vec<(Vec3, Vec3)> = all.tunnels.iter().filter(|t| (t.a.y - t.b.y).abs() > 6.0).map(|t| (t.a, t.b)).collect();
    let near_ramp = |q: Vec3, r: f32| {
        ramps.iter().any(|(a, b)| {
            let ab = *b - *a;
            let t = ((q - *a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0);
            let f = *a + ab * t;
            f.xz().distance(q.xz()) < r && (f.y - q.y).abs() < 9.0
        })
    };
    let mut zones: Vec<SulfurZone> = Vec::new();
    all.zone_ore_start = all.ores.len();
    for floor in 2..mine::FLOORS {
        let level = mine::level_y(floor);
        let count = if floor == 2 { (rng.next() < 0.6) as usize } else { 1 + (rng.next() < 0.4) as usize };
        let entry = all.entries.get(floor).copied().unwrap_or(Vec3::new(MINE.x, level, MINE.y));
        // Только узлы, до которых по ходам этажа можно дойти от его входа.
        let linked = linked_from(&all.tunnels, entry, level);
        // 5-й этаж (номер 4, дно лифта): серная пещера есть всегда (просьба 2026-12-04). Если
        // большая не влезла, пробуем меньше и ближе ко входу этажа.
        let need = if floor == 4 { 1 } else { 0 };
        let mut made = 0;
        for pass in 0..3 {
            if made >= count || (pass > 0 && made >= need) {
                break;
            }
            let shrink = [1.0, 0.8, 0.66][pass];
            let near_entry = if pass == 2 { 8.0 } else { 14.0 };
            let mut spots: Vec<Vec3> = nodes
                .iter()
                .copied()
                .filter(|n| (n.y - level).abs() < 0.5 && n.xz().distance(center) > 18.0 * shrink && entry.xz().distance(n.xz()) > near_entry)
                .filter(|n| linked.iter().any(|l| l.distance(*n) < 0.5))
                .collect();
        while made < count && !spots.is_empty() {
            let c = spots.swap_remove((rng.next() * spots.len() as f32) as usize % spots.len());
            if zones.iter().any(|z| (z.center.y - level).abs() < 1.0 && z.center.xz().distance(c.xz()) < 34.0) {
                continue;
            }
            // Зона больше прежней (было 7,5–9 / 4,5–5,5 / терраса 3,4).
            let w = rng.range(10.0, 11.5) * shrink;
            let pit_w = rng.range(6.0, 7.0) * shrink;
            let ledge_w: f32 = 4.4 * shrink;
            // Ниже ямы камень этажа ниже (и низ объёма): обрыв не глубже 5 м.
            let drop = rng.range(3.5, 5.0).min(level - mine::Y_LO - 5.0);
            let ledge_drop = rng.range(1.5, 2.5).min(level - drop - mine::Y_LO - 5.0).max(0.0);
            let fits = |q: Vec3, r: f32| (q.xz() - center).abs().max_element() + r <= lim;
            // Вся зона (пещера, яма, спуски) — в стороне от спусков между этажами.
            if !fits(c, w) || near_ramp(c, w + 5.0) {
                continue;
            }
            let side_sign = if rng.next() < 0.5 { 1.0 } else { -1.0 };
            let turn = rng.next() * std::f32::consts::TAU;
            // Яма — туда, где хватает места (не прижата к краю объёма) и подальше от ствола лифта.
            let away = (c.xz() - center).normalize_or(Vec2::X);
            let mut best: Option<(f32, Vec3)> = None;
            for k in 0..16 {
                let a = turn + k as f32 * std::f32::consts::TAU / 16.0;
                let d = Vec3::new(a.cos(), 0.0, a.sin());
                let side = Vec3::new(-d.z, 0.0, d.x) * side_sign;
                let pit = c + d * (w + pit_w * 0.6) - Vec3::Y * drop;
                let ledge = pit + d * pit_w * 1.1 - side * pit_w * 0.4 - Vec3::Y * ledge_drop;
                if !fits(pit, pit_w) || !fits(ledge, ledge_w) || pit.xz().distance(center) < 14.0 || ledge.xz().distance(center) < 12.0 || near_ramp(pit, pit_w + 4.0) || near_ramp(ledge, ledge_w + 4.0) || near_ramp((c + pit) * 0.5, 6.0) {
                    continue;
                }
                // Яма и терраса не должны перерезать ход, без которого до пещеры или до части этажа не дойти.
                if cuts_floor(&all.tunnels, &linked, entry, level, &[(pit, pit_w), (ledge, ledge_w)], c) {
                    continue;
                }
                let score = d.xz().dot(away) + rng.next() * 0.6;
                if best.is_none_or(|(s, _)| score > s) {
                    best = Some((score, d));
                }
            }
            let Some((_, d)) = best else {
                continue;
            };
            let side = Vec3::new(-d.z, 0.0, d.x) * side_sign;
            let pit = c + d * (w + pit_w * 0.6) - Vec3::Y * drop;
            let ledge = pit + d * pit_w * 1.1 - side * pit_w * 0.4 - Vec3::Y * ledge_drop;
            // Спуск в яму: начинается в глубине пещеры жёлобом в полу, ~17°.
            // Спуск кончается на краю ямы вровень с дном (иначе в яму выходили бы уступом).
            let edge_toward = |center: Vec3, r: f32, from: Vec3| center + (from - center).with_y(0.0).normalize_or(Vec3::X) * r * 0.92;
            let top = c - d * w * 0.2 + side * w * 0.7;
            let slope = (top, edge_toward(pit, pit_w, top));
            // С ямы на террасу — второй короткий спуск по другую сторону.
            let top2 = pit - d * pit_w * 0.2 - side * pit_w * 0.55;
            let ledge_slope = (top2, edge_toward(ledge, ledge_w, top2));
            let h = 7.4;
            all.tunnels.push(Tunnel { a: c, b: c, w, h });
            all.tunnels.push(Tunnel { a: pit, b: pit, w: pit_w, h: h + drop - 0.5 });
            all.tunnels.push(Tunnel { a: ledge, b: ledge, w: ledge_w, h: 4.0 + ledge_drop });
            all.tunnels.push(Tunnel { a: slope.0, b: slope.1, w: 1.6, h: 3.4 });
            all.tunnels.push(Tunnel { a: ledge_slope.0, b: ledge_slope.1, w: 1.4, h: 3.2 });
            // Руда: стены пещеры, ямы и террасы; больше половины — сера, четверть — перидот.
            let ores = 22 + (rng.next() * 12.0) as u32;
            for i in 0..ores {
                let q = [c, pit, ledge][(rng.next() * 3.0) as usize % 3];
                let a = rng.range(0.0, std::f32::consts::TAU);
                let out = Vec3::new(a.cos(), 0.0, a.sin());
                let roll = rng.next();
                let mineral = if roll < 0.55 {
                    super::ore::Mineral::Sulfur
                } else if roll < 0.8 {
                    super::ore::Mineral::Peridot
                } else {
                    super::ore::Mineral::pick_at(rng.next(), floor)
                };
                let anchor = q + Vec3::Y * rng.range(0.5, 2.2);
                all.ores.push(OrePlan { at: anchor + out * 14.0, anchor, yaw: i as f32 * 1.3, scale: rng.range(0.95, 1.4), mineral });
            }
            made += 1;
            zones.push(SulfurZone { center: c, w, pit, pit_w, slope, ledge, ledge_slope });
        }
        }
    }
    all.sulfur = zones;
}

/// План одного этажа по сетке. Одинаков для одного зерна и одних ручек.
fn floor_plan(seed: u32, floor: usize, p: &MineGenParams, start: Node, ramp: Option<Tunnel>) -> Plan {
    // У каждого этажа своё зерно (у верхнего — прежнее).
    let seed = seed ^ (floor as u32).wrapping_mul(0x9E37_79B9);
    // Глубже — интереснее (больше залов, пещер и колец) и темнее (факелы реже).
    // Количество руды на стенах от глубины не зависит, меняется только её редкость.
    let mut p = p.clone();
    p.caves += floor as u32;
    if floor > 0 {
        // Купол не заходит в слой кусков верхнего этажа (там другой камень).
        p.cave_h = p.cave_h.min(7.2);
    }
    p.chamber_chance += 0.08 * floor as f32;
    p.loops += 3 * floor;
    p.nodes += 4 * floor;
    if p.torch_every > 0 {
        // Первый этаж — факел на каждой крепи.
        // Ниже факелы реже, плавно: свет гаснет сверху вниз.
        p.torch_every = if floor == 0 { 1 } else { p.torch_every + (floor as u32).div_ceil(2) };
    }
    let p = &p;
    let pick_mineral = |roll: f32| Mineral::pick_at(roll, floor);
    let mut rng = Rng::new(0x5EED_4000 ^ seed as u64);
    let grid0 = Vec3::new(MINE.x, mine::level_y(floor), MINE.y);
    // Начало ходов: зал у лифта или (ниже лифта) низ спуска; под стволом там камень.
    let hall = grid0 + Vec3::new(start.x as f32 * p.cell, 0.0, start.y as f32 * p.cell);
    let r = p.radius.max(1);
    let deep = start != Node::ZERO;
    // Под нижней частью спуска на этот этаж ничего не строим: иначе в полу спуска дыра.
    let level = mine::level_y(floor);
    let ramp_near = |q: Vec3, reach: f32| {
        ramp.is_some_and(|t| {
            (0..=24).any(|k| {
                let s = t.a.lerp(t.b, k as f32 / 24.0);
                s.y < level + 6.0 && s.xz().distance(t.b.xz()) > 3.0 && s.xz().distance(q.xz()) < reach
            })
        })
    };
    let grid_at = |n: Node| grid0 + Vec3::new(n.x as f32 * p.cell, 0.0, n.y as f32 * p.cell);
    let edge_ok = |a: Node, b: Node| (0..=9).all(|k| !ramp_near(grid_at(a).lerp(grid_at(b), k as f32 / 9.0), p.half_w + 1.8));
    let inside = |n: Node| n.x.abs() <= r && n.y.abs() <= r && !(deep && n == Node::ZERO) && (n == start || !ramp_near(grid_at(n), p.half_w + 2.2));

    // Дерево ходов: «растущее дерево» — чаще продолжаем с последнего узла (длинные ходы),
    // иногда с любого (развилки). Прямо — с вероятностью `straight`.
    let mut visited: Vec<Node> = vec![start];
    let mut seen: HashSet<Node> = HashSet::from([start]);
    let mut came: HashMap<Node, Node> = HashMap::new();
    let mut edges: HashSet<(Node, Node)> = HashSet::new();
    let mut guard = 0;
    while visited.len() < p.nodes.max(2) && guard < 5000 {
        guard += 1;
        let pick = if rng.next() < 0.7 { visited.len() - 1 } else { (rng.next() * visited.len() as f32) as usize % visited.len() };
        let from = visited[pick];
        let free: Vec<Node> = DIRS.iter().map(|d| from + *d).filter(|n| inside(*n) && !seen.contains(n) && edge_ok(from, *n)).collect();
        if free.is_empty() {
            // Узел исчерпан: уводим его в начало, чтобы не выбирать снова первым.
            let n = visited.remove(pick);
            visited.insert(0, n);
            if visited.iter().all(|v| DIRS.iter().all(|d| !inside(*v + *d) || seen.contains(&(*v + *d)) || !edge_ok(*v, *v + *d))) {
                break;
            }
            continue;
        }
        let ahead = came.get(&from).map(|d| from + *d);
        let to = match ahead {
            Some(a) if free.contains(&a) && rng.next() < p.straight => a,
            _ => free[(rng.next() * free.len() as f32) as usize % free.len()],
        };
        came.insert(to, to - from);
        edges.insert(edge(from, to));
        seen.insert(to);
        visited.push(to);
    }
    // Кольца: лишние рёбра между соседними узлами.
    let nodes: Vec<Node> = {
        let mut v: Vec<Node> = seen.iter().copied().collect();
        v.sort_by_key(|n| (n.x, n.y));
        v
    };
    let mut tries = 0;
    let mut added = 0;
    while added < p.loops && tries < 400 {
        tries += 1;
        let a = nodes[(rng.next() * nodes.len() as f32) as usize % nodes.len()];
        let b = a + DIRS[(rng.next() * 4.0) as usize % 4];
        if seen.contains(&b) && edge_ok(a, b) && edges.insert(edge(a, b)) {
            added += 1;
        }
    }
    let mut edge_list: Vec<(Node, Node)> = edges.iter().copied().collect();
    edge_list.sort_by_key(|(a, b)| (a.x, a.y, b.x, b.y));

    // Место узла в мире: у лифта и его соседей без сдвига, дальше — чуть вразброс.
    let pos: HashMap<Node, Vec3> = nodes
        .iter()
        .map(|n| {
            let j = if (*n - start).abs().max_element() <= 1 { 0.0 } else { p.jitter };
            let off = Vec3::new(rng.range(-j, j), 0.0, rng.range(-j, j));
            (*n, grid0 + Vec3::new(n.x as f32 * p.cell, 0.0, n.y as f32 * p.cell) + off)
        })
        .collect();
    let at = |n: Node| pos.get(&n).copied().unwrap_or(hall);
    let mut degree: HashMap<Node, u32> = HashMap::new();
    for (a, b) in &edge_list {
        *degree.entry(*a).or_default() += 1;
        *degree.entry(*b).or_default() += 1;
    }

    let mut tunnels = vec![Tunnel { a: hall - Vec3::X * 1.0, b: hall + Vec3::X * 1.0, w: 4.4, h: p.height + 0.6 }];
    let mut chambers: Vec<(Node, f32)> = Vec::new();
    for n in &nodes {
        if *n == start {
            continue;
        }
        if rng.next() < p.chamber_chance && (*n - start).abs().max_element() > 1 && !ramp_near(at(*n), p.chamber_w.1 + 2.0) {
            let w = rng.range(p.chamber_w.0, p.chamber_w.1);
            let along = if rng.next() < 0.5 { Vec3::X } else { Vec3::Z } * rng.range(0.5, 1.5);
            tunnels.push(Tunnel { a: at(*n) - along, b: at(*n) + along, w, h: p.chamber_h });
            chambers.push((*n, w));
        } else {
            // Узел: круглая площадка чуть шире хода — повороты и развилки без острых углов.
            tunnels.push(Tunnel { a: at(*n), b: at(*n), w: p.half_w + 0.15, h: p.height });
        }
    }
    for (a, b) in &edge_list {
        tunnels.push(Tunnel { a: at(*a), b: at(*b), w: p.half_w, h: p.height });
    }

    // Пещеры: у дальних узлов, сначала в тупиках. Своё зерно — ходы прежних миров не меняются.
    let mut crng = Rng::new(0xCA7E_0001 ^ ((seed as u64) << 4));
    let mut spots: Vec<(u32, u32, Node)> = nodes
        .iter()
        .filter(|n| at(**n).xz().distance(hall.xz()) > 22.0 && !ramp_near(at(**n), p.cave_w.1 * 1.8 + 2.0))
        .map(|n| (degree.get(n).copied().unwrap_or(0).min(2), (crng.next() * 1e6) as u32, *n))
        .collect();
    spots.sort_by_key(|(d, r, n)| (*d, *r, n.x, n.y));
    // Части пещеры: середина и боковые карманы (пол, полуширина).
    let mut caves: Vec<Vec<(Vec3, f32)>> = Vec::new();
    let edge_lim = HALF as f32 * VOXEL - 4.0;
    for (_, _, n) in spots {
        if caves.len() >= p.caves as usize {
            break;
        }
        let c = at(n);
        if caves.iter().any(|k| k[0].0.distance(c) < 24.0) {
            continue;
        }
        let fit = |q: Vec3, w: f32| {
            let m = (edge_lim - w).max(0.0);
            Vec3::new((q.x - MINE.x).clamp(-m, m) + MINE.x, q.y, (q.z - MINE.y).clamp(-m, m) + MINE.y)
        };
        let w = crng.range(p.cave_w.0, p.cave_w.1);
        let mut parts = vec![(fit(c, w), w)];
        let turn = crng.range(0.0, std::f32::consts::TAU);
        for k in 0..3 {
            let a = turn + k as f32 * 2.1 + crng.range(-0.4, 0.4);
            let lw = w * crng.range(0.5, 0.65);
            parts.push((fit(parts[0].0 + Vec3::new(a.cos(), 0.0, a.sin()) * w * 0.8, lw), lw));
        }
        for (i, (q, w)) in parts.iter().enumerate() {
            let h = if i == 0 { p.cave_h } else { (p.cave_h * crng.range(0.65, 0.85)).max(mine::CAVE_H + 0.2) };
            tunnels.push(Tunnel { a: *q, b: *q, w: *w, h });
        }
        caves.push(parts);
    }

    // Крепь вдоль каждого ребра, не у самих узлов (там развилки).
    let mut supports: Vec<SupportPlan> = Vec::new();
    let mut ores: Vec<OrePlan> = Vec::new();
    let mut k_torch = 0u32;
    let in_cave = |q: Vec3, pad: f32| caves.iter().flatten().any(|(c, w)| c.xz().distance(q.xz()) < w + pad);
    let near_chamber = |q: Vec3| in_cave(q, 1.2) || chambers.iter().any(|(c, w)| at(*c).xz().distance(q.xz()) < w + 1.2);
    for (a, b) in &edge_list {
        let (pa, pb) = (at(*a), at(*b));
        let d = pb - pa;
        let len = d.length();
        if len < 1.0 {
            continue;
        }
        let dir = d / len;
        let yaw = dir.x.atan2(dir.z);
        let margin = 1.5;
        let span = len - margin * 2.0;
        let mut ts: Vec<f32> = Vec::new();
        if span >= 0.0 {
            let n = (span / p.support_step).floor() as usize + 1;
            let step = if n > 1 { span / (n - 1) as f32 } else { 0.0 };
            for i in 0..n {
                let t = margin + if n > 1 { step * i as f32 } else { span * 0.5 };
                let q = pa + dir * t;
                if (q - hall).xz().length() < 6.5 || near_chamber(q) {
                    continue;
                }
                k_torch += 1;
                supports.push(SupportPlan {
                    at: q,
                    yaw,
                    torch: p.torch_every > 0 && k_torch.is_multiple_of(p.torch_every.max(1)),
                    brace: rng.next() < p.brace_chance,
                });
                ts.push(t);
            }
        }
        // Руда в стенах (иногда в своде), не в плоскости крепи.
        let perp = Vec3::new(-dir.z, 0.0, dir.x);
        // Места — посередине между рамами (и у концов ребра), шанс `ore_chance` на место.
        let mut slots: Vec<f32> = ts.windows(2).map(|w| (w[0] + w[1]) * 0.5).collect();
        if ts.is_empty() {
            slots.push(len * 0.5);
        }
        for t in slots {
            if rng.next() < p.ore_chance {
                let mid = pa + dir * t;
                if (mid - hall).xz().length() > 6.0 && !in_cave(mid, 0.5) {
                    let up = rng.next() < 0.15;
                    let side = if rng.next() < 0.5 { 1.0 } else { -1.0 };
                    let h = if up { p.height - 0.3 } else { rng.range(0.45, 2.0) };
                    let anchor = mid + Vec3::Y * if up { p.height * 0.5 } else { h };
                    let target = if up { mid + Vec3::Y * (p.height + 0.8) + perp * side * 0.5 } else { mid + Vec3::Y * h + perp * side * (p.half_w + 0.8) };
                    ores.push(OrePlan { at: target, anchor, yaw: rng.range(0.0, std::f32::consts::TAU), scale: rng.range(0.85, 1.15), mineral: pick_mineral(rng.next()) });
                }
            }
        }
    }
    // Тупик: руда в торце хода.
    for n in &nodes {
        if *n == start || degree.get(n).copied().unwrap_or(0) != 1 || chambers.iter().any(|(c, _)| c == n) {
            continue;
        }
        let Some((a, b)) = edge_list.iter().find(|(a, b)| a == n || b == n) else {
            continue;
        };
        let other = if a == n { *b } else { *a };
        let dir = (at(*n) - at(other)).normalize_or(Vec3::X);
        let anchor = at(*n) + Vec3::Y * 1.2;
        ores.push(OrePlan { at: anchor + dir * (p.half_w + 1.5), anchor, yaw: 0.0, scale: rng.range(1.0, 1.25), mineral: pick_mineral(rng.next()) });
    }
    // Залы: несколько выступов по кругу.
    for (c, w) in &chambers {
        let (lo, hi) = p.chamber_ores;
        let count = lo + ((rng.next() * (hi.saturating_sub(lo) + 1) as f32) as u32).min(hi.saturating_sub(lo));
        for _ in 0..count {
            let a = rng.range(0.0, std::f32::consts::TAU);
            let out = Vec3::new(a.cos(), 0.0, a.sin());
            let h = rng.range(0.5, 2.2);
            let anchor = at(*c) + Vec3::Y * h;
            ores.push(OrePlan { at: anchor + out * (w + 1.5), anchor, yaw: 0.0, scale: rng.range(1.0, 1.3), mineral: pick_mineral(rng.next()) });
        }
    }

    // Рельсы: самая длинная линия от лифта по дереву (BFS), вторая — длинная ветка от неё.
    let mut adj: HashMap<Node, Vec<Node>> = HashMap::new();
    for (a, b) in &edge_list {
        adj.entry(*a).or_default().push(*b);
        adj.entry(*b).or_default().push(*a);
    }
    for v in adj.values_mut() {
        v.sort_by_key(|n| (n.x, n.y));
    }
    let bfs = |start: Node, banned: &HashSet<Node>| -> Vec<Node> {
        let mut prev: HashMap<Node, Node> = HashMap::new();
        let mut q = VecDeque::from([start]);
        let mut seen = HashSet::from([start]);
        let mut last = start;
        while let Some(n) = q.pop_front() {
            last = n;
            for m in adj.get(&n).into_iter().flatten() {
                if !seen.contains(m) && !banned.contains(m) {
                    seen.insert(*m);
                    prev.insert(*m, n);
                    q.push_back(*m);
                }
            }
        }
        let mut path = vec![last];
        while let Some(p) = prev.get(path.last().unwrap_or(&start)) {
            path.push(*p);
        }
        path.reverse();
        path
    };
    let main = bfs(start, &HashSet::new());
    let mut rails = Vec::new();
    if main.len() >= 2 {
        rails.push(rail_line(&main, &at, hall, true));
        if p.second_rail {
            let banned: HashSet<Node> = main.iter().copied().collect();
            let mut best: Vec<Node> = Vec::new();
            for (i, n) in main.iter().enumerate().skip(1) {
                let mut ban = banned.clone();
                ban.remove(n);
                let branch = bfs(*n, &ban);
                if branch.len() > best.len() && branch.len() >= 3 && i > 0 {
                    best = branch;
                }
            }
            if best.len() >= 3 {
                rails.push(rail_line(&best, &at, hall, false));
            }
        }
    }
    // Пещеры: много руды на стенах, полу и своде; больше половины — один минерал.
    for parts in &caves {
        // Главный минерал пещеры — не простой. На верхних этажах редких нет вовсе (`Mineral::depth`),
        // тогда пещера из руды этажа, иначе цикл не кончился бы.
        let common = |m: Mineral| matches!(m, Mineral::Coal | Mineral::Iron | Mineral::Lead);
        let main = (0..64).map(|_| pick_mineral(crng.next())).find(|m| !common(*m)).unwrap_or_else(|| pick_mineral(crng.next()));
        let (lo, hi) = p.cave_ores;
        let count = lo + (crng.next() * (hi.saturating_sub(lo) + 1) as f32) as u32;
        for i in 0..count {
            let (c, w) = parts[(crng.next() * parts.len() as f32) as usize % parts.len()];
            let (a, roll) = (crng.range(0.0, std::f32::consts::TAU), crng.next());
            let out = Vec3::new(a.cos(), 0.0, a.sin());
            let spot = c + out * w * crng.next().sqrt() * 0.8;
            let (anchor, dir) = if roll < 0.55 {
                (c + Vec3::Y * crng.range(0.5, 2.4), out)
            } else if roll < 0.85 {
                (spot + Vec3::Y * 1.4, Vec3::NEG_Y)
            } else {
                (spot + Vec3::Y * 1.6, Vec3::Y)
            };
            let on_rail = rails.iter().flatten().any(|r: &Vec3| r.xz().distance(spot.xz()) < 1.5);
            let mineral = if crng.next() < 0.6 { main } else { pick_mineral(crng.next()) };
            let scale = crng.range(0.95, 1.5);
            if roll < 0.55 || !on_rail {
                ores.push(OrePlan { at: anchor + dir * 14.0, anchor, yaw: i as f32 * 1.3, scale, mineral });
            }
        }
    }
    let posts = chambers.iter().filter(|(c, _)| !in_cave(at(*c), 1.0)).map(|(c, _)| at(*c)).collect();
    let caves = caves.iter().map(|k| k[0].0).collect();
    let veins = veins(seed, floor, p, &tunnels);
    Plan { caves, veins, tunnels, supports, ores, rails, posts, sulfur: Vec::new(), entries: vec![hall], zone_ore_start: 0 }
}

/// Шаг между точками жилы, м.
const VEIN_STEP: f32 = 1.5;

/// Жилы в толще камня на высоте ходов: извилистая линия точек одного минерала.
/// Своё зерно: ходы и руда прежних миров не меняются.
fn veins(seed: u32, floor: usize, p: &MineGenParams, tunnels: &[Tunnel]) -> Vec<VeinSpot> {
    let base = mine::level_y(floor);
    let mut rng = Rng::new(0x7E14_0001 ^ ((seed as u64) << 8));
    let lim = HALF as f32 * VOXEL - 6.0;
    let free = |q: Vec3| {
        let flat = q.xz() - Vec2::new(MINE.x, MINE.y);
        flat.abs().max_element() < lim && flat.length() > 10.0 && tunnels.iter().all(|t| mine::tunnel_sdf(q, t) > 1.3)
    };
    let mut out = Vec::new();
    for vein in 0..p.vein_count {
        let len = p.vein_len.0 + (rng.next() * (p.vein_len.1.saturating_sub(p.vein_len.0) + 1) as f32) as u32;
        let mineral = Mineral::pick_at(rng.next(), floor);
        let mut q = Vec3::new(MINE.x + rng.range(-lim, lim), base + rng.range(0.8, 2.2), MINE.y + rng.range(-lim, lim));
        let mut yaw = rng.range(0.0, std::f32::consts::TAU);
        for _ in 0..len {
            let scale = rng.range(0.85, 1.2);
            if free(q) {
                out.push(VeinSpot { at: q, scale, mineral, vein });
            }
            yaw += rng.range(-0.5, 0.5);
            q += Vec3::new(yaw.cos(), 0.0, yaw.sin()) * VEIN_STEP;
            q.y = (q.y + rng.range(-0.5, 0.5)).clamp(base + 0.6, base + 2.5);
        }
    }
    out
}

/// Ось рельсового пути по узлам: на поворотах дуга (кривая Безье), в конце — короткий тупик.
fn rail_line(path: &[Node], at: &impl Fn(Node) -> Vec3, hall: Vec3, from_hall: bool) -> Vec<Vec3> {
    const R: f32 = 2.2;
    let pts: Vec<Vec3> = path.iter().map(|n| at(*n)).collect();
    let mut out = Vec::new();
    let first = (pts[1] - pts[0]).normalize_or(Vec3::X);
    // От лифта рельсы начинаются за краем зала, у ветки — со стрелки на главной линии.
    out.push(pts[0] + first * if from_hall { 5.0 } else { R });
    for i in 1..pts.len() - 1 {
        let din = (pts[i] - pts[i - 1]).normalize_or(Vec3::X);
        let dout = (pts[i + 1] - pts[i]).normalize_or(Vec3::X);
        if din.dot(dout) > 0.95 {
            out.push(pts[i]);
            continue;
        }
        let a = pts[i] - din * R;
        let b = pts[i] + dout * R;
        for s in 0..=6 {
            let t = s as f32 / 6.0;
            let u = 1.0 - t;
            out.push(a * u * u + pts[i] * 2.0 * u * t + b * t * t);
        }
    }
    let n = pts.len();
    let last = (pts[n - 1] - pts[n - 2]).normalize_or(Vec3::X);
    out.push(pts[n - 1] - last * 0.8);
    let _ = hall;
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_mine_is_connected_and_has_all_parts() {
        for seed in [1u32, 7, 42, 1234, 99999] {
            let p = MineGenParams::default();
            let plan = plan(seed, &p);
            assert!(plan.tunnels.len() > 20, "мало ходов: {}", plan.tunnels.len());
            assert!(plan.supports.len() > 15, "мало крепи: {}", plan.supports.len());
            assert!(!plan.ores.is_empty());
            assert!(!plan.rails.is_empty() && plan.rails[0].len() >= 2);
            // Одинаково для одного зерна.
            let again = super::plan(seed, &p);
            assert_eq!(plan.tunnels.len(), again.tunnels.len());
            assert_eq!(plan.supports.len(), again.supports.len());
            assert!(plan.caves.len() >= p.caves as usize * mine::FLOORS, "мало пещер, зерно {seed}");
            // Жилы: есть и одинаковы для зерна.
            assert!(plan.veins.len() > 150, "мало жил: {}", plan.veins.len());
            assert_eq!(plan.veins.len(), again.veins.len());
            for (a, b) in plan.veins.iter().zip(&again.veins) {
                assert_eq!(a.at, b.at);
            }
            // Ходы не вылезают за объём камня.
            let lim = super::super::mine::HALF as f32 * super::super::mine::VOXEL - 3.0;
            for t in &plan.tunnels {
                for q in [t.a, t.b] {
                    assert!((q.xz() - Vec2::new(MINE.x, MINE.y)).abs().max_element() + t.w < lim + 2.0, "ход за краем {q}");
                }
            }
        }
    }
}
