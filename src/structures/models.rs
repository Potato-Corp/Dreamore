//! Модели построек кодом: гладкие брёвна, доски, камни, ткань и металл (`geo.rs`).
//! Всё в осях постройки: y = 0 — уровень площадки, шахта уходит в +z.

use super::geo::{Dice, Geo, Rgb, mix, shade};
use super::sites::{self, Kind, MINE_DROP, Site, TRENCH_HALF, TRENCH_LEN};
use crate::inventory::Item;
use bevy::prelude::*;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

// Палитра: старое дерево, камень, ткань, металл (тёплая и матовая, как на референсах).
pub mod palette {
    use super::Rgb;
    pub const WOOD: Rgb = [0.55, 0.39, 0.25];
    pub const WOOD_GRAY: Rgb = [0.58, 0.52, 0.44];
    pub const WOOD_DARK: Rgb = [0.34, 0.23, 0.15];
    pub const STONE: Rgb = [0.63, 0.62, 0.59];
    pub const MOSS: Rgb = [0.36, 0.50, 0.24];
    pub const ROPE: Rgb = [0.74, 0.63, 0.42];
    pub const IRON: Rgb = [0.34, 0.35, 0.38];
    pub const RUST: Rgb = [0.52, 0.31, 0.18];
    pub const CANVAS: Rgb = [0.82, 0.75, 0.58];
    pub const CANVAS_TEAL: Rgb = [0.40, 0.56, 0.54];
    pub const ROCK: Rgb = [0.44, 0.41, 0.38];
    pub const DIRT: Rgb = [0.36, 0.30, 0.23];
    pub const WHITE_PANEL: Rgb = [0.86, 0.88, 0.86];
    pub const TEAL: Rgb = [0.16, 0.60, 0.60];
    pub const CONCRETE: Rgb = [0.60, 0.60, 0.57];
}
use palette::*;

/// Сундук постройки: точка, поворот, содержимое.
/// Сундук: место, поворот, набор возможного лута (предмет, сколько максимум).
pub type ChestSpec = (Vec3, f32, Vec<(Item, u32)>);

/// Что получилось: обычные меши, светящиеся части, огни, сундуки.
#[derive(Default)]
pub struct Model {
    pub body: Geo,
    pub glow: Geo,
    /// Стёкла окон (свой материал с отражением, `WindowMat`).
    pub glass: Geo,
    /// Огонь: точка, цвет, сила.
    pub lights: Vec<(Vec3, Color, f32)>,
    /// Живой огонь (языки по кадрам, `structures::HearthFire`): низ языка и размер.
    pub fires: Vec<(Vec3, f32)>,
    /// Сундук с вещами: точка, поворот, содержимое.
    pub chests: Vec<ChestSpec>,
    /// Тёмная завеса в проходе (видна только снаружи): слои с прозрачностью.
    pub veil: Geo,
    /// Отдельные вещи: бочки, ящики, вагонетки (ломаются, бочки двигаются).
    pub props: Vec<PropSpec>,
    /// Обычные постройки игры (костёр), ставятся один раз за мир, как сундуки.
    pub placed: Vec<(Item, Vec3, f32)>,
    /// Кровати: середина и полуразмер (на них спят ночью, как в палатке).
    pub beds: Vec<(Vec3, Vec3)>,
    /// Настоящие двери (открываются на E, `sdoor`): ось петель внизу, поворот закрытой, ширина и высота.
    pub doors: Vec<(Vec3, f32, Vec2)>,
    /// Записи и надписи (E — прочитать): точка, номер записки (`underwater::data::note_text`), подсказка.
    pub reads: Vec<(Vec3, u8, &'static str)>,
    /// Капсулы с голограммой (`holo`): точка на полу.
    pub holos: Vec<Vec3>,
    /// Секретные жемчужины (`pearls`): середина, какая, радиус.
    pub pearls: Vec<(Vec3, Item, f32)>,
    /// Внутренность крепости: меш и свет, видимые только рядом (`fort::Inner`).
    pub inner: Option<Box<Model>>,
}

/// Вещь постройки, которая живёт отдельно от общего меша.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum PropKind {
    Barrel,
    Crate,
    /// Вагонетка; с колеёй — на ней можно ехать.
    Cart,
    /// Вагонетка с сундуком внутри (сам сундук — обычный, `chests`).
    ChestCart,
    /// Палатка лагеря: цвет ткани в `ore`, `size.y > 0` — завалилась (в ней не поспать).
    Tent,
    /// Кровать игрока: спать ночью, E ставит точку возрождения.
    Bed,
}

#[derive(Clone, Debug)]
pub struct PropSpec {
    pub kind: PropKind,
    /// Точка на полу и поворот в осях постройки.
    pub at: Vec3,
    pub yaw: f32,
    /// Бочка — высота; ящик — половины размеров.
    pub size: Vec3,
    pub ore: Option<Rgb>,
    /// Колея (точки в осях постройки), по которой едет вагонетка.
    pub track: Option<Vec<Vec3>>,
}

impl PropSpec {
    pub(super) fn new(kind: PropKind, at: Vec3, yaw: f32, size: Vec3) -> Self {
        PropSpec { kind, at, yaw, size, ore: None, track: None }
    }
}

/// Меш вещи в её собственных осях (точка на полу — начало) и половины коробки столкновений.
pub fn prop_geo(spec: &PropSpec, seed: u64) -> (Geo, Vec3) {
    let mut g = Geo::default();
    let mut d = Dice::new(seed);
    match spec.kind {
        PropKind::Barrel => barrel(&mut g, &mut d, Vec3::ZERO, spec.size.y),
        PropKind::Crate => crate_box(&mut g, &mut d, Vec3::ZERO, spec.size, 0.0),
        PropKind::Cart => cart(&mut g, &mut d, Vec3::ZERO, 0.0, spec.ore),
        PropKind::ChestCart => {
            cart(&mut g, &mut d, Vec3::ZERO, 0.0, None);
            cart_chest(&mut g, &mut d);
        }
        PropKind::Tent => tent(&mut g, &mut d, spec.ore.unwrap_or(CANVAS), spec.size.y > 0.0),
        PropKind::Bed => bed(&mut g, &mut d, Vec3::ZERO),
    }
    let (lo, hi) = g.solids.iter().fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(l, h), b| (l.min(b.0), h.max(b.1)));
    g.solids.clear();
    (g, Vec3::new(hi.x.max(-lo.x), hi.y * 0.5, hi.z.max(-lo.z)))
}

/// Состаренное дерево: каждая доска своего оттенка.
pub(super) fn wood(d: &mut Dice) -> Rgb {
    shade(mix(WOOD, WOOD_GRAY, d.range(0.1, 0.75)), d.range(0.88, 1.05))
}

pub(super) fn stone(d: &mut Dice) -> Rgb {
    shade(mix(STONE, [0.55, 0.53, 0.50], d.next()), d.range(0.86, 1.06))
}

pub fn build(site: &Site) -> Model {
    let mut m = Model::default();
    let mut d = Dice::new(site.seed ^ 0xA5A5);
    match site.kind {
        Kind::Well => well(&mut m, &mut d, site),
        Kind::Mine => mine(&mut m, &mut d, site),
        Kind::Camp => camp(&mut m, &mut d, site),
        Kind::Tower => tower(&mut m, &mut d, site),
        Kind::Cabin => super::cabin::build(&mut m, &mut d, site),
        Kind::Bridge => bridge(&mut m, &mut d, site),
        Kind::Storage => storage(&mut m, &mut d, site),
        Kind::Outpost => outpost(&mut m, &mut d, site),
        Kind::Hq => super::hq::build(&mut m, &mut d, site),
        Kind::Ruins => super::sunken::build(&mut m, &mut d, site),
        Kind::Boat => super::boat::build(&mut m, &mut d, site),
        Kind::Fort => super::fort::build(&mut m, &mut d, site),
        Kind::King => super::king::build(&mut m, &mut d, site),
    }
    m
}

// ---------- мелкие части, общие для построек ----------

/// Бочка: выпуклые клёпки и два обруча.
pub(super) fn barrel(g: &mut Geo, d: &mut Dice, at: Vec3, h: f32) {
    let c = wood(d);
    let r = h * 0.36;
    let prof: Vec<(f32, f32)> = (0..=8).map(|i| {
        let t = i as f32 / 8.0;
        (r * (0.86 + 0.14 * (t * PI).sin()), t * h)
    }).collect();
    g.lathe(at, &prof, 14, |_| c);
    g.lathe(at + Vec3::Y * h, &[(r * 0.86, 0.0), (0.0, -0.02)], 14, |_| shade(c, 0.8));
    for y in [0.2, 0.8] {
        let rr = r * (0.86 + 0.14 * (y * PI).sin()) + 0.012;
        g.lathe(at + Vec3::Y * (y * h - 0.04), &[(rr, 0.0), (rr, 0.08)], 14, |_| RUST);
    }
    g.solid(at - Vec3::new(r, 0.0, r), at + Vec3::new(r, h, r));
}

/// Ящик из досок: корпус, рейки по бокам и крышка.
pub(super) fn crate_box(g: &mut Geo, d: &mut Dice, at: Vec3, half: Vec3, yaw: f32) {
    let c = wood(d);
    g.at(Transform::from_translation(at).with_rotation(Quat::from_rotation_y(yaw)), |g| {
        g.rbox_ex(Vec3::Y * half.y, half - Vec3::splat(0.02), 0.03, |_, n| shade(c, 0.86 + 0.12 * n.y.max(0.0)), 0.0, None);
        let rail = shade(c, 0.78);
        for s in [-1.0, 1.0] {
            // Рейки по краям граней.
            g.beam(Vec3::new(0.0, half.y * 2.0 - 0.05, s * half.z), Vec3::new(half.x, 0.045, 0.03), rail);
            g.beam(Vec3::new(0.0, 0.05, s * half.z), Vec3::new(half.x, 0.045, 0.03), rail);
            g.beam(Vec3::new(s * half.x, half.y, 0.0), Vec3::new(0.03, half.y, 0.045), rail);
        }
        g.solid(Vec3::new(-half.x, 0.0, -half.z), Vec3::new(half.x, half.y * 2.0, half.z));
    });
}

/// Фонарь: каркас и стекло (светится), висит на точке `top`.
pub(super) fn lantern(m: &mut Model, top: Vec3, lit: bool) {
    let g = &mut m.body;
    g.lathe(top - Vec3::Y * 0.42, &[(0.0, 0.0), (0.11, 0.0), (0.11, 0.04)], 10, |_| IRON);
    g.lathe(top - Vec3::Y * 0.12, &[(0.11, 0.0), (0.05, 0.08), (0.0, 0.1)], 10, |_| IRON);
    for k in 0..4 {
        let a = k as f32 * FRAC_PI_2 + 0.4;
        let o = Vec3::new(a.cos(), 0.0, a.sin()) * 0.1;
        g.tube(top - Vec3::Y * 0.4 + o, top - Vec3::Y * 0.12 + o, 0.012, 0.012, 4, IRON, None);
    }
    g.rope(&[top, top - Vec3::Y * 0.03], 0.02, IRON);
    let glass = if lit { [1.0, 0.72, 0.36] } else { [0.30, 0.26, 0.20] };
    let target = if lit { &mut m.glow } else { &mut m.body };
    target.lathe(top - Vec3::Y * 0.38, &[(0.0, 0.0), (0.075, 0.02), (0.08, 0.13), (0.06, 0.24), (0.0, 0.25)], 10, |_| glass);
    if lit {
        m.lights.push((top - Vec3::Y * 0.3, Color::srgb(1.0, 0.70, 0.38), 1.0));
    }
}

/// Рельсы: две полосы и шпалы от `a` до `b` (точки на полу, по оси).
/// Сплошная колея по ломаной: шпалы с ровным шагом по длине, рельсы куски внахлёст.
fn rails_path(g: &mut Geo, d: &mut Dice, pts: &[Vec3]) {
    let mut walked = 0.0f32;
    let mut next = 0.25f32;
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = a.distance(b);
        if len < 1e-3 {
            continue;
        }
        let dir = (b - a) / len;
        let flat = Vec3::new(dir.x, 0.0, dir.z).normalize_or(Vec3::Z);
        let side = Vec3::Y.cross(flat).normalize_or(Vec3::X);
        while next <= walked + len {
            let p = a + dir * (next - walked);
            let c = shade(WOOD_DARK, d.range(0.85, 1.1));
            g.beam_to(p - side * 0.62 + Vec3::Y * 0.05, p + side * 0.62 + Vec3::Y * 0.05, 0.2, 0.09, c);
            next += 0.7;
        }
        walked += len;
        for s in [-0.45, 0.45] {
            let o = side * s + Vec3::Y * 0.15;
            // Внахлёст на 5 см: на изломах без щелей.
            g.beam_to(a + o - dir * 0.05, b + o + dir * 0.05, 0.09, 0.11, mix(IRON, RUST, 0.4));
        }
    }
}

/// Сундук внутри вагонетки (одна вещь с ней, просьба 2026-12-04: у сундука отдельно была
/// своя коробка и игрок цеплялся): сглаженный ящик с крышкой-дугой, железные полосы, замок.
fn cart_chest(g: &mut Geo, d: &mut Dice) {
    let w = wood(d);
    let base = CART_FLOOR;
    let (hx, hy, hz) = (0.42, 0.22, 0.6);
    g.rbox_ex(Vec3::new(0.0, base + hy, 0.0), Vec3::new(hx, hy, hz), 0.06, |p, n| shade(w, 0.82 + 0.1 * n.y.max(0.0) + 0.06 * ((p.z * 9.0).sin())), 0.0, None);
    // Крышка: полуцилиндр вдоль вагонетки.
    g.tube(Vec3::new(0.0, base + hy * 2.0, -hz), Vec3::new(0.0, base + hy * 2.0, hz), hx * 0.98, hx * 0.98, 12, shade(w, 1.05), Some(shade(w, 0.85)));
    for z in [-0.4f32, 0.0, 0.4] {
        g.tube(Vec3::new(0.0, base + hy * 2.0, z - 0.035), Vec3::new(0.0, base + hy * 2.0, z + 0.035), hx + 0.02, hx + 0.02, 12, shade(IRON, 0.8), Some(shade(IRON, 0.8)));
        g.beam(Vec3::new(0.0, base + hy, z), Vec3::new(hx + 0.015, hy + 0.01, 0.035), shade(IRON, 0.8));
    }
    // Замок на боку.
    g.rbox_ex(Vec3::new(hx + 0.03, base + hy * 1.8, 0.0), Vec3::new(0.03, 0.06, 0.05), 0.02, |_, _| [0.78, 0.62, 0.28], 0.0, None);
}

/// Кровать игрока (как в хижине): рама из брёвнышек, матрас, подушка, клетчатый плед.
/// Изголовье на +Z. Начало — пол под серединой.
fn bed(g: &mut Geo, d: &mut Dice, at: Vec3) {
    for (sx, sz) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        let h = if sz > 0.0 { 0.85 } else { 0.5 };
        g.log(at + Vec3::new(sx * 0.52, 0.0, sz * 0.98), at + Vec3::new(sx * 0.52, h, sz * 0.98), 0.06, WOOD_DARK);
    }
    for sx in [-0.52f32, 0.52] {
        g.log(at + Vec3::new(sx, 0.28, -0.98), at + Vec3::new(sx, 0.28, 0.98), 0.055, wood(d));
    }
    g.log(at + Vec3::new(-0.52, 0.7, 0.98), at + Vec3::new(0.52, 0.7, 0.98), 0.05, wood(d));
    g.rbox_ex(at + Vec3::Y * 0.4, Vec3::new(0.48, 0.1, 0.92), 0.09, |_, n| shade([0.74, 0.68, 0.56], 0.85 + 0.15 * n.y.max(0.0)), 0.0, None);
    g.rbox_ex(at + Vec3::new(0.0, 0.55, 0.68), Vec3::new(0.32, 0.07, 0.16), 0.065, |_, _| [0.88, 0.86, 0.80], 0.0, None);
    g.surface(8, 8, true, |u, vv| {
        let p = at + Vec3::new((u - 0.5) * 1.04, 0.52 + 0.05 * (u * 9.0 + vv * 4.0).sin() * (u * PI).sin(), (vv - 0.5) * 1.3 - 0.3);
        (p, shade(if ((u * 4.0) as i32 + (vv * 5.0) as i32) % 2 == 0 { [0.30, 0.38, 0.62] } else { [0.42, 0.52, 0.74] }, 0.9))
    });
    g.solid(at - Vec3::new(0.58, 0.0, 1.04), at + Vec3::new(0.58, 0.6, 1.04));
}

/// Пол корыта вагонетки над полом (сюда встаёт игрок и сундук).
pub const CART_FLOOR: f32 = 0.6;

/// Шахтная вагонетка: железное корыто (пустое внутри), рама, четыре колеса на колее, иногда руда.
/// Колёса стоят на рельсах (`rails_path`: верх рельса 0,2 м, колея ±0,45).
fn cart(g: &mut Geo, d: &mut Dice, at: Vec3, yaw: f32, ore: Option<Rgb>) {
    g.at(Transform::from_translation(at).with_rotation(Quat::from_rotation_y(yaw)), |g| {
        let steel = mix(IRON, RUST, 0.3);
        let dark = shade(IRON, 0.7);
        let (hx, hz, top) = (0.55, 0.8, 1.15);
        // Колёса с ободом и осями.
        let wr = 0.18;
        let wy = 0.205 + wr;
        for z in [-0.5, 0.5] {
            for s in [-1.0f32, 1.0] {
                g.tube(Vec3::new(s * 0.41, wy, z), Vec3::new(s * 0.5, wy, z), wr, wr, 14, dark, Some(shade(IRON, 0.85)));
                g.tube(Vec3::new(s * 0.40, wy, z), Vec3::new(s * 0.42, wy, z), wr + 0.025, wr + 0.025, 14, shade(IRON, 0.6), Some(shade(IRON, 0.6)));
            }
            g.tube(Vec3::new(-0.42, wy, z), Vec3::new(0.42, wy, z), 0.035, 0.035, 6, dark, None);
        }
        // Рама: два бруса вдоль и буксы.
        for s in [-1.0f32, 1.0] {
            g.beam(Vec3::new(s * 0.3, wy + 0.08, 0.0), Vec3::new(0.05, 0.06, hz - 0.05), dark);
        }
        // Корыто: дно, четыре стенки, обвязка по верху.
        g.beam(Vec3::new(0.0, CART_FLOOR - 0.03, 0.0), Vec3::new(hx, 0.03, hz), steel);
        let wall_h = (top - CART_FLOOR) * 0.5;
        let yc = CART_FLOOR + wall_h;
        for s in [-1.0f32, 1.0] {
            g.beam(Vec3::new(s * (hx - 0.025), yc, 0.0), Vec3::new(0.025, wall_h, hz), shade(steel, 0.95));
            g.beam(Vec3::new(0.0, yc, s * (hz - 0.025)), Vec3::new(hx, wall_h, 0.025), shade(steel, 0.9));
            g.beam(Vec3::new(s * (hx - 0.02), top, 0.0), Vec3::new(0.045, 0.03, hz + 0.02), dark);
            g.beam(Vec3::new(0.0, top, s * (hz - 0.02)), Vec3::new(hx + 0.02, 0.03, 0.045), dark);
            // Рёбра жёсткости снаружи.
            for z in [-0.4, 0.0, 0.4] {
                g.beam(Vec3::new(s * (hx + 0.012), yc, z), Vec3::new(0.015, wall_h, 0.03), dark);
            }
        }
        // Сцепка спереди.
        g.tube(Vec3::new(0.0, wy + 0.1, hz), Vec3::new(0.0, wy + 0.1, hz + 0.18), 0.03, 0.03, 6, dark, Some(dark));
        if let Some(c) = ore {
            // Куски породы с вкраплениями руды, насыпаны внутри.
            for k in 0..12 {
                let p = Vec3::new(d.range(-0.36, 0.36), CART_FLOOR + d.range(0.15, 0.4), d.range(-0.6, 0.6));
                let col = if k % 3 == 0 { shade(c, d.range(0.85, 1.1)) } else { shade(ROCK, d.range(0.75, 1.0)) };
                g.blob(p, Vec3::new(d.range(0.12, 0.18), d.range(0.09, 0.13), d.range(0.12, 0.18)), col, 0.3, k);
            }
        }
        g.solid(Vec3::new(-0.6, 0.0, -0.85), Vec3::new(0.6, top + 0.03, 0.85));
    });
}

/// Пирамида брёвен.
fn log_pile(g: &mut Geo, d: &mut Dice, at: Vec3, yaw: f32, len: f32) {
    g.at(Transform::from_translation(at).with_rotation(Quat::from_rotation_y(yaw)), |g| {
        let r = 0.16;
        for row in 0..3 {
            let n = 3 - row;
            for k in 0..n {
                let x = (k as f32 - (n - 1) as f32 * 0.5) * r * 2.05;
                let y = r + row as f32 * r * 1.75;
                let c = wood(d);
                g.log(Vec3::new(x, y, -len * 0.5 + d.range(-0.1, 0.1)), Vec3::new(x, y, len * 0.5 + d.range(-0.1, 0.1)), r, c);
            }
        }
        g.solid(Vec3::new(-0.5, 0.0, -len * 0.5), Vec3::new(0.5, 0.75, len * 0.5));
    });
}

/// Куча руды: комки цвета руды с вкраплениями.
fn ore_pile(g: &mut Geo, d: &mut Dice, at: Vec3, half: Vec2, height: f32, ore: Rgb, fleck: Rgb) {
    // Горка: сплошной холмик (наполовину в полу), камни лежат на его склоне — ни один не висит.
    g.blob(at, Vec3::new(half.x, height, half.y), shade(ore, 0.7), 0.04, 999);
    let n = (half.x * half.y * 14.0) as u32 + 6;
    for k in 0..n {
        let u = Vec2::new(d.range(-0.9, 0.9), d.range(-0.9, 0.9));
        let q = u.length_squared();
        if q > 0.85 {
            continue;
        }
        let r = Vec3::new(d.range(0.12, 0.2), d.range(0.09, 0.14), d.range(0.12, 0.2));
        // Верх холмика над этой точкой, камень утоплен в него на половину высоты.
        let top = height * (1.0 - q).sqrt();
        let p = at + Vec3::new(u.x * half.x, top - r.y * 0.5, u.y * half.y);
        let c = if d.next() < 0.25 { fleck } else { shade(ore, d.range(0.75, 1.1)) };
        g.blob(p, r, c, 0.2, k);
    }
}

// ---------- 1. Старый колодец ----------

/// Гладь воды в колодце и низ ведра (в осях постройки). У третьего варианта ведро лежит снаружи.
pub const WELL_WATER: f32 = -2.4;
const BUCKET: Vec3 = Vec3::new(0.1, 0.58, 0.11);

/// Где висит ведро колодца, если висит.
pub fn well_bucket(site: &Site) -> Option<Vec3> {
    (site.variant() != 3).then_some(BUCKET)
}

/// Варианты (`Site::variant`): на крыше не хватает разных досок, навес кренится в разные
/// стороны, у третьего ведро сорвалось и лежит у кладки.
fn well(m: &mut Model, d: &mut Dice, site: &Site) {
    let v = site.variant();
    let g = &mut m.body;
    let (r_out, r_in) = (1.05, 0.70);
    let rm = (r_out + r_in) * 0.5;
    let th = r_out - r_in;
    // Всё каменное — явно камень: по серо-зелёному цвету `classify` принимал мох за железо и рисовал ржавчину.
    g.kind = Some(4);
    // Кладка: 4 ряда гнутых камней вперевязку, внизу мох.
    for course in 0..4 {
        let y = -0.12 + course as f32 * 0.25;
        let n = 10;
        let off = if course % 2 == 1 { 0.5 } else { 0.0 };
        for k in 0..n {
            let a = (k as f32 + off + d.range(-0.04, 0.04)) / n as f32 * TAU;
            let arc = TAU * rm / n as f32;
            let half = Vec3::new(arc * 0.5 - 0.008, 0.115 + d.range(-0.012, 0.012), th * 0.5 + d.range(-0.01, 0.03));
            let moss = if course == 0 { 0.45 } else { d.next() * 0.2 * (3 - course) as f32 / 3.0 };
            let c = mix(stone(d), MOSS, moss);
            g.at(Transform::from_rotation(Quat::from_rotation_y(a)), |g| {
                g.rbox_ex(Vec3::new(0.0, y + 0.115, rm), half, 0.06, |p, n| shade(mix(c, MOSS, (0.05 - p.y).clamp(0.0, 0.1) * 2.0), 0.86 + 0.14 * n.y.max(0.0)), 0.0, Some(rm));
            });
        }
    }
    // Плоский верхний ряд чуть шире.
    for k in 0..9 {
        let a = (k as f32 + 0.25) / 9.0 * TAU;
        let arc = TAU * rm / 9.0;
        let c = stone(d);
        g.at(Transform::from_rotation(Quat::from_rotation_y(a)), |g| {
            g.rbox_ex(Vec3::new(0.0, 0.94, rm), Vec3::new(arc * 0.5 - 0.03, 0.07, th * 0.5 + 0.06), 0.05, |_, n| shade(c, 0.88 + 0.14 * n.y.max(0.0)), 0.0, Some(rm));
        });
    }
    // Ствол: ряды камней вниз, темнее с глубиной; за ними тёмный раствор. Раньше тут была гладкая труба,
    // сквозь которую торчала кладка, и узор на ней тянулся полосами (правка 2026-12-16).
    g.lathe(Vec3::ZERO, &[(0.80, 0.9), (0.80, -0.1), (0.80, -2.7)], 20, |k| [[0.20, 0.20, 0.21], [0.12, 0.12, 0.13], [0.04, 0.04, 0.05]][k]);
    let mut deep = Dice::new(site.seed ^ 0xC01D);
    for course in 0..9 {
        let y = -0.12 - (course as f32 + 0.5) * 0.28;
        let off = if course % 2 == 1 { 0.5 } else { 0.0 };
        let dark = (0.80 - course as f32 * 0.085).max(0.14);
        for k in 0..10 {
            let a = (k as f32 + off) / 10.0 * TAU;
            let c = shade(mix(stone(&mut deep), MOSS, deep.next() * 0.35), dark);
            g.at(Transform::from_rotation(Quat::from_rotation_y(a)), |g| {
                g.rbox_ex(Vec3::new(0.0, y, 0.78), Vec3::new(TAU * 0.78 / 20.0 - 0.012, 0.128, 0.07 + deep.range(-0.012, 0.012)), 0.04, |_, _| c, 0.0, Some(0.78));
            });
        }
    }
    // Вода на дне: полуглянцевая гладь.
    g.kind = Some(6);
    let from = g.verts();
    g.lathe(Vec3::ZERO, &[(0.80, WELL_WATER), (0.0, WELL_WATER)], 20, |_| [0.05, 0.13, 0.17]);
    g.plane_uv(from, Vec3::ZERO, Vec3::X, Vec3::Z);
    // Дерево, верёвка и железо — каждое по своему цвету.
    g.kind = None;

    // Скат крыши: высота над точкой |z| (верх стропил + доска), уклон в радианах.
    const SLOPE: f32 = 0.64;
    let roof_y = |z: f32| 2.9 - z * SLOPE.tan();
    // Навес: два столба, крыша, ворот с верёвкой и ведро. Всё чуть покосилось.
    let lean = Transform::from_rotation(Quat::from_rotation_z(if v == 2 { -0.045 } else { 0.035 }));
    let mut dice2 = Dice::new(d.next().to_bits() as u64);
    g.at(lean, |g| {
        let d = &mut dice2;
        for s in [-1.0, 1.0] {
            let c = wood(d);
            // Столб до самого конька: на нём лежат конёк и стропила.
            g.log(Vec3::new(s * 1.22, -0.3, 0.0), Vec3::new(s * 1.22, 2.84, 0.0), 0.09, c);
            // Стропила от конька к свесам, вплотную под досками.
            for z in [-1.0f32, 1.0] {
                g.beam_to(Vec3::new(s * 1.22, roof_y(0.0) - 0.065, 0.0), Vec3::new(s * 1.22, roof_y(1.12) - 0.065, z * 1.12), 0.07, 0.07, shade(c, 0.9));
            }
            g.solid(Vec3::new(s * 1.22 - 0.1, 0.0, -0.1), Vec3::new(s * 1.22 + 0.1, 2.3, 0.1));
        }
        // Конёк.
        g.log(Vec3::new(-1.4, 2.82, 0.0), Vec3::new(1.4, 2.82, 0.0), 0.07, wood(d));
        // Крыша из досок на два ската, одна доска потеряна.
        for side in [-1.0f32, 1.0] {
            for row in 0..4 {
                let gone = match v {
                    1 => side > 0.0 && row == 2,
                    2 => (side < 0.0 && row == 1) || (side > 0.0 && row == 3),
                    _ => (side < 0.0 && (row == 0 || row == 2)) || (side > 0.0 && row == 1),
                };
                if gone {
                    continue;
                }
                let t = (row as f32 + 0.5) / 4.0;
                let z = side * (0.05 + t * 1.07);
                // Доска лежит по скату: к свесу ниже (раньше наклон был в обратную сторону — «веер»).
                let tilt = side * SLOPE;
                let c = wood(d);
                g.at(Transform::from_xyz(d.range(-0.03, 0.03), roof_y(z.abs()), z).with_rotation(Quat::from_rotation_x(tilt)), |g| {
                    g.beam(Vec3::ZERO, Vec3::new(1.55, 0.025, 0.18), c);
                });
            }
        }
        // Крыша и ворот твёрдые: скаты ступенями по три полосы.
        for side in [-1.0f32, 1.0] {
            for k in 0..3 {
                let (t0, t1) = (k as f32 / 3.0, (k + 1) as f32 / 3.0);
                let (z0, z1) = (side * (0.05 + t0 * 1.1), side * (0.05 + t1 * 1.1));
                let top = 2.9 - t0 * 0.8;
                g.solid(Vec3::new(-1.55, top - 0.32, z0.min(z1)), Vec3::new(1.55, top, z0.max(z1)));
            }
        }
        g.solid(Vec3::new(-1.3, 1.36, -0.13), Vec3::new(1.3, 1.56, 0.13));
        // Ворот.
        g.log(Vec3::new(-1.3, 1.45, 0.0), Vec3::new(1.3, 1.45, 0.0), 0.06, wood(d));
        g.tube(Vec3::new(-0.42, 1.45, 0.0), Vec3::new(0.42, 1.45, 0.0), 0.11, 0.11, 12, ROPE, Some(shade(ROPE, 0.8)));
        for k in 0..7 {
            let x = -0.36 + k as f32 * 0.12;
            g.tube(Vec3::new(x, 1.45, 0.0), Vec3::new(x + 0.02, 1.45, 0.0), 0.12, 0.12, 12, shade(ROPE, 0.82), None);
        }
        // Ручка ворота.
        g.beam_to(Vec3::new(1.32, 1.45, 0.0), Vec3::new(1.38, 1.05, 0.15), 0.05, 0.05, IRON);
        g.tube(Vec3::new(1.38, 1.05, 0.15), Vec3::new(1.62, 1.05, 0.15), 0.03, 0.03, 6, wood(d), Some(WOOD_DARK));
        // Верёвка и ведро над водой.
        let hang = Vec3::new(0.1, 1.34, 0.11);
        // У третьего варианта верёвка оборвана, ведро лежит на земле у кладки.
        let bucket = if v == 3 { Vec3::new(1.15, 0.02, -1.05) } else { BUCKET };
        if v == 3 {
            g.rope(&[hang, hang - Vec3::Y * 0.45, hang - Vec3::new(-0.05, 0.62, 0.0)], 0.018, ROPE);
        } else {
            g.rope(&[hang, hang - Vec3::Y * 0.3, bucket + Vec3::Y * 0.42], 0.018, ROPE);
        }
        g.lathe(bucket, &[(0.0, 0.0), (0.13, 0.0), (0.165, 0.3), (0.15, 0.31), (0.12, 0.04), (0.0, 0.04)], 14, |_| wood(&mut Dice::new(3)));
        for y in [0.05, 0.24] {
            let r = 0.13 + 0.035 * y / 0.3 + 0.008;
            g.lathe(bucket + Vec3::Y * y, &[(r, 0.0), (r, 0.035)], 14, |_| mix(IRON, RUST, 0.6));
        }
        let arc: Vec<Vec3> = (0..=8).map(|i| {
            let a = i as f32 / 8.0 * PI;
            bucket + Vec3::new(a.cos() * 0.165, 0.3 + a.sin() * 0.12, 0.0)
        }).collect();
        g.rope(&arc, 0.01, IRON);
    });
    // Выпавший камень у основания.
    g.kind = Some(4);
    let c = mix(stone(d), MOSS, 0.3);
    g.at(Transform::from_xyz(1.35, 0.08, 0.75).with_rotation(Quat::from_rotation_y(0.6) * Quat::from_rotation_z(0.25)), |g| {
        g.rbox_ex(Vec3::ZERO, Vec3::new(0.22, 0.11, 0.15), 0.06, |_, n| shade(c, 0.86 + 0.14 * n.y.max(0.0)), 0.0, None);
    });
    // Под плитами — сплошной слой утоптанного камня: в швах не видно травы.
    g.lathe(Vec3::ZERO, &[(1.62, -0.05), (1.6, 0.012), (0.98, 0.012), (0.98, -0.1)], 24, |_| shade(STONE, 0.5));
    // Отмостка из плит вокруг: закрывает углы дыры в земле под стволом. Между плитами щель: раньше они
    // заходили друг на друга в одной плоскости, и стыки мигали.
    for k in 0..12 {
        let a = (k as f32 + 0.5) / 12.0 * TAU;
        let c = mix(stone(d), MOSS, 0.25 + d.next() * 0.25);
        let rr = 1.32 + d.range(-0.04, 0.04);
        g.at(Transform::from_rotation(Quat::from_rotation_y(a)), |g| {
            g.rbox_ex(Vec3::new(0.0, -0.02, rr), Vec3::new(TAU * rr / 24.0 - 0.008, 0.06, 0.34), 0.04, |_, n| shade(c, 0.84 + 0.16 * n.y.max(0.0)), 0.0, Some(rr));
        });
    }
    // Кладка твёрдая кольцом (ствол открыт): четыре стенки и четыре угла.
    for s in [-1.0f32, 1.0] {
        g.solid(Vec3::new(s * 0.68, -0.5, -0.62), Vec3::new(s * 1.08, 1.0, 0.62));
        g.solid(Vec3::new(-0.62, -0.5, s * 0.68), Vec3::new(0.62, 1.0, s * 1.08));
        for t in [-1.0f32, 1.0] {
            g.solid(Vec3::new(s * 0.45, -0.5, t * 0.45), Vec3::new(s * 0.88, 1.0, t * 0.88));
        }
    }
    g.kind = None;
}

// ---------- 2. Заброшенная шахта ----------

fn mine(m: &mut Model, d: &mut Dice, site: &Site) {
    let floor = -MINE_DROP;
    // Высота земли (мира) над точкой в осях постройки, относительно площадки.
    let ground = |l: Vec2| {
        let w = site.to_world(l);
        crate::world::terrain::natural_height(w.x.round() as i32, w.y.round() as i32) - site.level
    };
    let tf = |z: f32| site.trench_floor(z) - site.level;
    let g = &mut m.body;

    // Траншея: стенки из досок между столбами (до земли по краю), пол-пандус.
    for bay in 0..5 {
        let (z0, z1) = (bay as f32 * 2.0, bay as f32 * 2.0 + 2.0);
        for s in [-1.0f32, 1.0] {
            let x = s * (TRENCH_HALF - 0.12);
            let top = ground(Vec2::new(s * (TRENCH_HALF + 0.6), z0)).max(ground(Vec2::new(s * (TRENCH_HALF + 0.6), z1))).max(tf(z1) + 0.6) + 0.15;
            let bottom = tf(z1) - 0.1;
            let rows = ((top - bottom) / 0.27).ceil().max(1.0) as i32;
            for r in 0..rows {
                let y = bottom + 0.135 + r as f32 * 0.27;
                let c = wood(d);
                // Доска до пола своего края пандуса.
                if y < tf(z0) - 0.15 && y < tf(z1) - 0.15 {
                    continue;
                }
                // Доски внахлёст (0,29 при шаге 0,27): без просветов.
                g.beam(Vec3::new(x, y, (z0 + z1) * 0.5), Vec3::new(0.05, 0.145, 1.04), c);
            }
            // За досками сплошная земля: в траншее дыра в рельефе, иначе сквозь щели видно небо.
            let back = s * (TRENCH_HALF - 0.02);
            let lo = tf(z0).min(tf(z1)) - 0.4;
            g.beam(Vec3::new(back, (lo + top) * 0.5, (z0 + z1) * 0.5), Vec3::new(0.03, (top - lo) * 0.5, 1.05), shade(DIRT, 0.6));
            let post = wood(d);
            g.log(Vec3::new(s * (TRENCH_HALF - 0.05), tf(z0) - 0.3, z0), Vec3::new(s * (TRENCH_HALF - 0.05), top + 0.25, z0), 0.12, post);
        }
        // Пол траншеи: утоптанная земля.
        g.surface(5, 3, true, |u, v| {
            let z = z0 + (z1 - z0) * v;
            let x = (u * 2.0 - 1.0) * TRENCH_HALF;
            (Vec3::new(x, tf(z) - 0.02, z), shade(DIRT, 0.9 + 0.1 * (x * 3.0 + z).sin()))
        });
    }
    // Распорки поперёк траншеи сверху (держат стенки).
    // Лежит на верхней доске стенок и чуть дальше на земле (раньше висела в воздухе).
    for z in [4.0, 8.0] {
        let wall = |s: f32| ground(Vec2::new(s * (TRENCH_HALF + 0.6), z)).max(tf(z) + 0.6) + 0.15;
        let y = wall(-1.0).min(wall(1.0)) + 0.1;
        if y - tf(z) < 2.2 {
            continue;
        }
        g.log(Vec3::new(-TRENCH_HALF - 0.4, y, z), Vec3::new(TRENCH_HALF + 0.4, y, z), 0.1, wood(d));
    }

    // Портал: тяжёлые столбы, верхняк, раскосы, над ним стенка до земли.
    let pz = TRENCH_LEN;
    let h0 = sites::OLD_TUNNELS[0].h;
    for s in [-1.0f32, 1.0] {
        g.beam(Vec3::new(s * 1.45, floor + h0 * 0.5, pz), Vec3::new(0.16, h0 * 0.5, 0.16), wood(d));
        g.beam_to(Vec3::new(s * 1.45, floor + h0 - 0.7, pz - 0.05), Vec3::new(s * 0.85, floor + h0 - 0.12, pz - 0.05), 0.12, 0.12, wood(d));
    }
    g.beam(Vec3::new(0.0, floor + h0 + 0.12, pz), Vec3::new(1.95, 0.18, 0.2), wood(d));
    let wall_top = ground(Vec2::new(0.0, pz + 0.5)).max(floor + h0 + 0.6) + 0.25;
    let mut y = floor + h0 + 0.42;
    while y < wall_top {
        g.beam(Vec3::new(0.0, y, pz + 0.12), Vec3::new(2.0, 0.12, 0.05), wood(d));
        y += 0.25;
    }
    // Заколоченный вход: одна доска ещё держится, вторая упала.
    g.beam_to(Vec3::new(-1.4, floor + 2.6, pz - 0.25), Vec3::new(1.4, floor + 1.9, pz - 0.25), 0.05, 0.22, wood(d));
    g.at(Transform::from_xyz(0.6, tf(pz - 1.0) + 0.06, pz - 1.0).with_rotation(Quat::from_rotation_y(0.4)), |g| g.beam(Vec3::ZERO, Vec3::new(1.2, 0.04, 0.11), wood(d)));
    lantern_hook(m, Vec3::new(1.2, floor + h0 - 0.05, pz - 0.35), false);

    // Темнота в проходе за порталом: слои черноты один за другим, вход уходит во мрак.
    for k in 0..6 {
        let z = pz + 0.3 + k as f32 * 0.55;
        m.veil.surface(2, 2, true, |u, v| (Vec3::new((u * 2.0 - 1.0) * 1.7, floor - 0.1 + v * (h0 + 0.3), z), [0.0, 0.0, 0.0]));
    }
    let g = &mut m.body;
    // Стены, пол и свод ходов — объём камня `camp::oldmine` (ставится отдельно, его можно копать,
    // как шахту лагеря). Здесь только дерево и вещи: крепи с лампами, рельсы, завал.
    let rock = crate::camp::oldmine::pristine(site.id);
    let air = |p: Vec3| rock.as_ref().is_none_or(|r| r.v.density(p) < -0.3);
    // Боковые доски портала: от хода до стенок траншеи.
    for s in [-1.0f32, 1.0] {
        g.beam(Vec3::new(s * 1.78, floor + h0 * 0.5, pz + 0.1), Vec3::new(0.24, h0 * 0.5 + 0.1, 0.05), wood(d));
    }
    // Крепи через 3 м (не в зале и не у портала), лампа на каждой второй — вместо факелов.
    let hall_c = Vec2::new(0.0, 36.5);
    let mut lamps: Vec<Vec3> = Vec::new();
    for (ti, t) in sites::OLD_TUNNELS.iter().enumerate() {
        if ti == 1 {
            continue;
        }
        let len = t.a.distance(t.b);
        let along = (t.b - t.a) / len.max(1e-3);
        let side = along.perp();
        let mut s = 1.6;
        while s < len - 0.4 {
            let c = t.a + along * s;
            s += 3.0;
            let in_hall = (c - hall_c).abs().cmplt(Vec2::new(5.2, 5.5)).all();
            let rubble = c.x < -9.0 && (c.y - 36.6).abs() < 2.0;
            if in_hall || rubble || c.y < TRENCH_LEN + 1.5 {
                continue;
            }
            let span = t.w - 0.7;
            let ok = [0.0f32, 1.0, -1.0].iter().all(|k| air(Vec3::new(c.x + side.x * k * span, floor + 1.4, c.y + side.y * k * span)) && air(Vec3::new(c.x + side.x * k * span, floor + t.h - 0.6, c.y + side.y * k * span)));
            if !ok {
                continue;
            }
            frame(g, d, c, along, t.w, t.h, floor);
            if lamps.len().is_multiple_of(2) || ti >= 5 {
                lamps.push(Vec3::new(c.x, floor + t.h - 0.3, c.y));
            } else {
                lamps.push(Vec3::NAN);
            }
        }
    }
    // Зал: четыре столба с верхняками.
    let hall_h = sites::OLD_TUNNELS[1].h;
    for x in [-2.4, 2.4] {
        for z in [34.0, 39.0] {
            g.beam(Vec3::new(x, floor + hall_h * 0.5, z), Vec3::new(0.15, hall_h * 0.5, 0.15), wood(d));
        }
        g.beam(Vec3::new(x, floor + hall_h - 0.15, 36.5), Vec3::new(0.17, 0.15, 3.0), wood(d));
    }
    // Рельсы: с площадки по пандусу в ход, через зал в восточный штрек.
    // Одна колея: площадка, пандус, ход, плавный поворот в зале и штрек.
    let mut path = vec![Vec3::new(0.0, 0.0, -7.0)];
    path.extend((0..=10).map(|k| Vec3::new(0.0, tf(k as f32), k as f32)));
    path.push(Vec3::new(0.0, floor, 33.6));
    path.extend((1..=8).map(|k| {
        let t = k as f32 / 8.0 * FRAC_PI_2;
        Vec3::new(3.0 - 3.0 * t.cos(), floor, 33.6 + 3.0 * t.sin())
    }));
    path.push(Vec3::new(16.4, floor, 36.6));
    rails_path(g, d, &path);
    // Вагонетка у входа: на ней можно скатиться по колее до сундука в восточном штреке.
    let mut ride: Vec<Vec3> = path.iter().copied().filter(|p| p.x < 11.6).collect();
    ride.push(Vec3::new(11.6, floor, 36.6));
    let first = Vec3::new(0.0, 0.0, -5.6);
    ride[0] = Vec3::new(0.0, 0.0, -6.2);
    m.props.push(PropSpec { track: Some(ride), ..PropSpec::new(PropKind::Cart, first, 0.0, Vec3::ZERO) });
    // В конце колеи — вагонетка с сундуком (хлеб, уголь, железная руда, яблоко, факел).
    // Её сундук — часть вагонетки, добыча в `props::CHEST_CART_LOOT`.
    m.props.push(PropSpec::new(PropKind::ChestCart, Vec3::new(13.6, floor, 36.6), FRAC_PI_2, Vec3::ZERO));
    m.props.push(PropSpec::new(PropKind::Crate, Vec3::new(3.2, floor, 33.2), 0.3, Vec3::new(0.42, 0.34, 0.36)));
    m.props.push(PropSpec::new(PropKind::Crate, Vec3::new(3.4, floor, 34.1), -0.2, Vec3::new(0.34, 0.3, 0.34)));
    m.props.push(PropSpec::new(PropKind::Barrel, Vec3::new(-3.4, floor, 39.6), 0.0, Vec3::new(0.0, 0.95, 0.0)));
    m.props.push(PropSpec::new(PropKind::Barrel, Vec3::new(3.2, 0.0, -7.6), 0.0, Vec3::new(0.0, 0.95, 0.0)));
    m.props.push(PropSpec::new(PropKind::Crate, Vec3::new(3.6, 0.0, -5.6), 0.15, Vec3::new(0.45, 0.35, 0.4)));
    let g = &mut m.body;
    // Кирка у стены зала.
    g.log(Vec3::new(-3.8, floor, 33.4), Vec3::new(-3.85, floor + 1.0, 34.0), 0.035, wood(d));
    let head: Vec<Vec3> = (0..=6).map(|i| {
        let t = i as f32 / 6.0 - 0.5;
        Vec3::new(-3.85, floor + 1.0 + (t * 2.0).powi(2) * -0.12, 34.0 + t * 0.6)
    }).collect();
    g.rope(&head, 0.035, IRON);
    // Завал в конце западного штрека: груда камня слоями (каждый лежит на предыдущем)
    // и сломанная стойка. Пройти сквозь нельзя.
    let mut k = 0;
    for layer in 0..6 {
        let y = floor + 0.25 + layer as f32 * 0.42;
        let reach = 3.6 * (1.0 - layer as f32 / 6.0);
        let mut x = -13.2;
        while x < -13.0 + reach {
            for z in [35.5, 36.6, 37.7] {
                g.blob(Vec3::new(x + d.range(-0.1, 0.1), y, z + d.range(-0.15, 0.15)), Vec3::new(d.range(0.45, 0.6), d.range(0.3, 0.38), d.range(0.45, 0.6)), shade(ROCK, d.range(0.75, 1.05)), 0.2, k);
                k += 1;
            }
            x += 0.75;
        }
    }
    g.solid(Vec3::new(-13.6, floor - 0.2, 34.8), Vec3::new(-10.4, floor + 2.0, 38.4));
    g.beam_to(Vec3::new(-8.6, floor, 35.6), Vec3::new(-10.4, floor + 2.2, 37.5), 0.18, 0.18, WOOD_DARK);
    // Огни: лампы на крепях и две в зале (тускло, мерцают).
    lamps.push(Vec3::new(-2.4, floor + hall_h - 0.32, 36.5));
    lamps.push(Vec3::new(2.4, floor + hall_h - 0.32, 36.5));
    for p in lamps.into_iter().filter(|p| p.is_finite()) {
        lantern(m, p, true);
    }
    if site.mine_floors() > 1 {
        lift_levels(m, d, site, &air);
    }
}

/// Цвет «биома» нижнего этажа шахты с лифтом: кристаллы и свет.
fn level_tint(k: usize) -> (Rgb, Rgb, &'static str) {
    match k {
        1 => ([1.0, 0.62, 0.16], [0.75, 0.42, 0.12], "янтарный"),
        2 => ([0.86, 0.95, 0.22], [0.62, 0.66, 0.16], "серный"),
        _ => ([0.45, 0.85, 1.0], [0.30, 0.58, 0.80], "ледяной"),
    }
}

/// Шахта с лифтом: рама ствола на каждом этаже, крепи и фонари в нижних ходах, кристаллы
/// цвета этажа у стен, сундук в камере нижнего этажа. Сама площадка — `lift_cage`.
fn lift_levels(m: &mut Model, d: &mut Dice, site: &Site, air: &dyn Fn(Vec3) -> bool) {
    let n = site.mine_floors();
    let s = sites::LIFT_SHAFT;
    let h = sites::SHAFT_HALF;
    let bottom = -MINE_DROP - (n - 1) as f32 * sites::FLOOR_GAP;
    let top = -MINE_DROP + 3.0;
    // Стойки ствола во всю высоту и колесо под сводом зала.
    for (dx, dz) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        let c = Vec3::new(s.x + dx * (h + 0.12), 0.0, s.y + dz * (h + 0.12));
        m.body.beam(Vec3::new(c.x, (bottom + top) * 0.5, c.z), Vec3::new(0.11, (top - bottom) * 0.5, 0.11), wood(d));
        m.body.solid(Vec3::new(c.x - 0.11, bottom, c.z - 0.11), Vec3::new(c.x + 0.11, top, c.z + 0.11));
    }
    let wheel = Vec3::new(s.x, top - 0.35, s.y);
    m.body.beam(wheel + Vec3::Y * 0.25, Vec3::new(h + 0.25, 0.1, 0.12), wood(d));
    let rim: Vec<Vec3> = (0..=20).map(|i| {
        let a = i as f32 / 20.0 * TAU;
        wheel + Vec3::new(a.cos() * 0.32, a.sin() * 0.32, 0.0)
    }).collect();
    m.body.rope(&rim, 0.035, IRON);
    for k in 0..4 {
        let a = k as f32 * FRAC_PI_2 * 0.5;
        m.body.tube(wheel - Vec3::new(a.cos(), a.sin(), 0.0) * 0.3, wheel + Vec3::new(a.cos(), a.sin(), 0.0) * 0.3, 0.02, 0.02, 4, IRON, None);
    }
    for k in 0..n {
        let fl = -MINE_DROP - k as f32 * sites::FLOOR_GAP;
        // Табличка с номером этажа у ствола: k+1 полосок.
        for j in 0..=k {
            m.glow.beam(Vec3::new(s.x + h + 0.24, fl + 2.0 - j as f32 * 0.12, s.y - 0.6), Vec3::new(0.01, 0.03, 0.18), [1.0, 0.85, 0.45]);
        }
        m.body.beam(Vec3::new(s.x + h + 0.23, fl + 1.85, s.y - 0.6), Vec3::new(0.01, 0.3, 0.25), WOOD_DARK);
        // Порог-рама у ствола на этаже.
        m.body.beam(Vec3::new(s.x, fl + 2.6, s.y), Vec3::new(h + 0.2, 0.1, h + 0.2), wood(d));
        m.body.solid(Vec3::new(s.x - h - 0.2, fl + 2.5, s.y - h - 0.2), Vec3::new(s.x + h + 0.2, fl + 2.7, s.y + h + 0.2));
    }
    // Нижние этажи: крепи, фонари, кристаллы, сундук.
    let mut lamp_i = 0;
    for t in sites::LOWER_TUNNELS.iter() {
        let k = (-t.y / sites::FLOOR_GAP).round() as usize;
        if k >= n {
            continue;
        }
        let fl = -MINE_DROP + t.y;
        let (glow, base, _) = level_tint(k);
        let len = t.a.distance(t.b);
        if len < 0.5 {
            continue;
        }
        let along = (t.b - t.a) / len;
        let side = along.perp();
        let mut at = 3.4;
        while at < len - 0.4 {
            let c = t.a + along * at;
            at += 3.0;
            let span = t.w - 0.7;
            let ok = [0.0f32, 1.0, -1.0].iter().all(|q| air(Vec3::new(c.x + side.x * q * span, fl + 1.4, c.y + side.y * q * span)) && air(Vec3::new(c.x + side.x * q * span, fl + t.h - 0.6, c.y + side.y * q * span)));
            if !ok || t.w > 2.5 {
                continue;
            }
            frame(&mut m.body, d, c, along, t.w, t.h, fl);
            lamp_i += 1;
            if lamp_i % 2 == 0 {
                lantern(m, Vec3::new(c.x, fl + t.h - 0.3, c.y), true);
            }
        }
        // Кристаллы цвета этажа у стен: кучками по 3–5.
        let clusters = (len / 4.0).ceil().max(2.0) as i32;
        for c_i in 0..clusters {
            let c = t.a + along * d.range(0.5, len.max(0.6));
            let wall = if c_i % 2 == 0 { side } else { -side };
            let base_p = c + wall * (t.w - 0.15);
            let root = Vec3::new(base_p.x, fl + 0.05, base_p.y);
            if (root.xz() - s).abs().max_element() < h + 0.8 {
                continue;
            }
            let cnt = 3 + (d.range(0.0, 2.99) as i32);
            for j in 0..cnt {
                let tilt = Vec3::new(-wall.x * d.range(0.1, 0.5), 1.0, -wall.y * d.range(0.1, 0.5) + d.range(-0.3, 0.3)).normalize();
                let len_c = d.range(0.35, 0.8) * if j == 0 { 1.4 } else { 1.0 };
                let o = Vec3::new(d.range(-0.25, 0.25), 0.0, d.range(-0.25, 0.25));
                m.glow.tube(root + o, root + o + tilt * len_c, 0.09, 0.0, 5, glow, None);
                m.body.tube(root + o - Vec3::Y * 0.05, root + o + tilt * 0.12, 0.12, 0.1, 5, base, None);
            }
            if c_i % 2 == 0 {
                m.lights.push((root + Vec3::Y * 0.6 - Vec3::new(wall.x, 0.0, wall.y) * 0.4, Color::srgb(glow[0], glow[1], glow[2]), 0.35));
            }
        }
    }
    // Сундук в камере нижнего этажа: чем глубже, тем богаче.
    let deep = sites::LOWER_TUNNELS.iter().rfind(|t| ((-t.y / sites::FLOOR_GAP).round() as usize) == n - 1 && t.w > 2.9);
    if let Some(t) = deep {
        let fl = -MINE_DROP + t.y;
        let at = Vec3::new(t.b.x, fl, t.b.y);
        let loot = match n - 1 {
            1 => vec![(Item::Coin, 8), (Item::GoldIngot, 2), (Item::Bread, 2), (Item::Torch, 4), (Item::Ore(crate::camp::ore::Mineral::Amber), 3)],
            2 => vec![(Item::Coin, 12), (Item::GoldIngot, 3), (Item::Ore(crate::camp::ore::Mineral::Sulfur), 6), (Item::Pearl, 1), (Item::Apple, 3)],
            _ => vec![(Item::Coin, 18), (Item::GoldIngot, 4), (Item::Ore(crate::camp::ore::Mineral::Celestite), 6), (Item::Pearl, 2), (Item::WaterBottle, 2)],
        };
        m.chests.push((at, 0.0, loot));
        lantern(m, at + Vec3::new(1.2, 2.6, 0.0), true);
    }
}

/// Площадка лифта старой шахты (в осях постройки, точка — пол площадки в центре ствола).
pub fn lift_cage() -> Geo {
    let mut g = Geo::default();
    let mut d = Dice::new(0x11F7);
    let h = sites::SHAFT_HALF - 0.08;
    g.beam(Vec3::new(0.0, -0.08, 0.0), Vec3::new(h, 0.08, h), WOOD_DARK);
    for k in 0..5 {
        let z = -h + 0.25 + k as f32 * (2.0 * h - 0.5) / 4.0;
        g.beam(Vec3::new(0.0, 0.01, z), Vec3::new(h - 0.05, 0.02, 0.1), wood(&mut d));
    }
    for (dx, dz) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        g.tube(Vec3::new(dx * (h - 0.05), 0.0, dz * (h - 0.05)), Vec3::new(dx * (h - 0.05), 2.3, dz * (h - 0.05)), 0.035, 0.035, 6, IRON, None);
    }
    for y in [1.05, 2.3] {
        for s in [-1.0f32, 1.0] {
            g.tube(Vec3::new(-h, y, s * (h - 0.05)), Vec3::new(h, y, s * (h - 0.05)), 0.025, 0.025, 4, IRON, None);
            g.tube(Vec3::new(s * (h - 0.05), y, -h), Vec3::new(s * (h - 0.05), y, h), 0.025, 0.025, 4, IRON, None);
        }
    }
    // Тросы вверх от рамы.
    g.tube(Vec3::new(0.0, 2.3, 0.0), Vec3::new(0.0, 8.0, 0.0), 0.02, 0.02, 4, [0.25, 0.24, 0.22], None);
    g
}

/// Фонарь на крюке у портала.
fn lantern_hook(m: &mut Model, p: Vec3, lit: bool) {
    m.body.beam_to(p + Vec3::new(0.0, 0.0, 0.25), p, 0.04, 0.04, IRON);
    lantern(m, p, lit);
}

/// Крепь поперёк хода в точке `c` (пол), `along` — вдоль хода, `w` — полуширина, `h` — свод.
fn frame(g: &mut Geo, d: &mut Dice, c: Vec2, along: Vec2, w: f32, h: f32, floor: f32) {
    let side = along.perp();
    let p = |k: f32, y: f32| Vec3::new(c.x + side.x * k, floor + y, c.y + side.y * k);
    let col = wood(d);
    let (w0, w1) = (-(w - 0.25), w - 0.25);
    // Стойки чуть наклонены внутрь.
    g.beam_to(p(w0, -0.1), p(w0 + 0.1, h - 0.25), 0.2, 0.2, col);
    g.beam_to(p(w1, -0.1), p(w1 - 0.1, h - 0.25), 0.2, 0.2, shade(col, 0.95));
    g.beam_to(p(w0 - 0.1, h - 0.16), p(w1 + 0.1, h - 0.16), 0.22, 0.22, shade(col, 1.04));
    // Затяжка над верхняком: доски вдоль хода.
    for k in 0..4 {
        let o = w0 + 0.3 + k as f32 * (w1 - w0 - 0.6) / 3.0;
        let a = p(o, h - 0.03) - Vec3::new(along.x, 0.0, along.y) * 0.8;
        let b = p(o, h - 0.03) + Vec3::new(along.x, 0.0, along.y) * 0.8;
        g.beam_to(a, b, 0.22, 0.04, wood(d));
    }
}

// ---------- 3. Заброшенный лагерь ----------

/// Палатка-домик: конёк вдоль z, вход с −z. `fallen` — передняя стойка упала, ткань провисла.
fn tent(g: &mut Geo, d: &mut Dice, cloth: Rgb, fallen: bool) {
    let (hw, hl, ridge) = (1.3, 1.35, 1.65);
    let ridge_y = move |u: f32| if fallen { ridge * (0.25 + 0.75 * u) } else { ridge };
    // Скаты.
    for s in [-1.0f32, 1.0] {
        g.surface(9, 6, s < 0.0, |u, v| {
            let z = -hl + 2.0 * hl * u;
            let top = Vec3::new(0.0, ridge_y(u), z);
            let edge = Vec3::new(s * hw, 0.03, z);
            let p = top.lerp(edge, v);
            let normal = Vec3::new(s * ridge_y(u), hw, 0.0).normalize();
            let sag = 0.07 * (v * PI).sin() * (0.5 + 0.5 * (u * PI).sin()) * if fallen { 2.5 } else { 1.0 };
            (p - normal * sag, shade(cloth, 0.86 + 0.14 * (1.0 - v) - 0.08 * (u * 7.0).sin().abs() * v))
        });
    }
    // Задняя стенка.
    g.surface(5, 5, false, |u, v| {
        let y = ridge_y(1.0) * v;
        let x = (u * 2.0 - 1.0) * hw * (1.0 - v);
        (Vec3::new(x, y, hl - 0.02), shade(cloth, 0.8))
    });
    if !fallen {
        // Отвёрнутые полы входа.
        for s in [-1.0f32, 1.0] {
            g.surface(4, 4, s > 0.0, |u, v| {
                let top = Vec3::new(0.0, ridge, -hl);
                let edge = Vec3::new(s * hw, 0.03, -hl);
                let tie = Vec3::new(s * hw * 0.75, 0.55, -hl + 0.25);
                let p = top.lerp(edge, u).lerp(tie, v * 0.85);
                (p, shade(cloth, 0.78))
            });
        }
    }
    // Стойки, конёк, оттяжки с колышками.
    let pole = wood(d);
    g.log(Vec3::new(0.0, 0.0, hl), Vec3::new(0.0, ridge_y(1.0) + 0.1, hl), 0.035, pole);
    if fallen {
        g.log(Vec3::new(0.2, 0.04, -hl - 0.2), Vec3::new(-0.6, 0.04, -hl - 1.6), 0.035, pole);
    } else {
        g.log(Vec3::new(0.0, 0.0, -hl), Vec3::new(0.0, ridge + 0.1, -hl), 0.035, pole);
    }
    g.log(Vec3::new(0.0, ridge_y(0.0), -hl), Vec3::new(0.0, ridge_y(1.0), hl), 0.03, pole);
    for (top, stake) in [(Vec3::new(0.0, ridge_y(1.0), hl), Vec3::new(0.0, 0.0, hl + 0.9)), (Vec3::new(0.0, ridge_y(0.0), -hl), Vec3::new(0.0, 0.0, -hl - 0.9))] {
        g.rope(&[top, stake + Vec3::Y * 0.12], 0.01, ROPE);
        g.log(stake - Vec3::Y * 0.05, stake + Vec3::Y * 0.15, 0.025, WOOD_DARK);
    }
    for s in [-1.0, 1.0] {
        for z in [-hl * 0.6, hl * 0.6] {
            let stake = Vec3::new(s * (hw + 0.5), 0.0, z);
            g.rope(&[Vec3::new(s * hw * 0.98, 0.1, z), stake + Vec3::Y * 0.1], 0.008, ROPE);
            g.log(stake - Vec3::Y * 0.05, stake + Vec3::Y * 0.12, 0.022, WOOD_DARK);
        }
    }
    g.solid(Vec3::new(-hw, 0.0, -hl), Vec3::new(hw, 1.2, hl));
}

/// Варианты: палатки стоят по-разному, у второго завалилась другая, у третьего четыре целых.
fn camp(m: &mut Model, d: &mut Dice, site: &Site) {
    let v = site.variant();
    // Костёр — настоящий костёр игры (горит, жарит, разбирается), вокруг выжженная земля.
    m.placed.push((Item::Campfire, Vec3::ZERO, 0.3));
    let g = &mut m.body;
    g.lathe(Vec3::new(0.0, -0.02, 0.0), &[(1.05, 0.0), (0.0, 0.03)], 16, |_| [0.30, 0.27, 0.24]);
    // Котелок, снятый с огня, у скамьи.
    g.lathe(Vec3::new(-1.2, 0.0, 0.9), &[(0.0, 0.0), (0.14, 0.02), (0.19, 0.14), (0.17, 0.27), (0.16, 0.29)], 14, |_| shade(IRON, 0.7));
    let arc: Vec<Vec3> = (0..=8).map(|i| {
        let a = i as f32 / 8.0 * PI;
        Vec3::new(-1.2 + a.cos() * 0.17, 0.29 + a.sin() * 0.14, 0.9)
    }).collect();
    g.rope(&arc, 0.008, IRON);
    // Брёвна-скамьи и пень.
    for (p, yaw) in [(Vec3::new(-2.1, 0.0, 0.4), 0.2f32), (Vec3::new(0.6, 0.0, 2.2), FRAC_PI_2 + 0.15)] {
        let dir = Vec3::new(yaw.cos(), 0.0, -yaw.sin());
        let c = wood(d);
        g.log(p - dir * 0.95 + Vec3::Y * 0.2, p + dir * 0.95 + Vec3::Y * 0.2, 0.2, c);
        g.solid(p - Vec3::new(0.6, 0.0, 0.6), p + Vec3::new(0.6, 0.38, 0.6));
    }
    g.lathe(Vec3::new(2.0, 0.0, 0.9), &[(0.3, -0.1), (0.27, 0.1), (0.25, 0.42), (0.0, 0.44)], 12, |k| if k == 3 { [0.80, 0.66, 0.46] } else { wood(&mut Dice::new(k as u64)) });

    // Палатки вокруг огня, третья завалилась. Отдельные вещи: в целой можно поспать, любую — сломать.
    let tents: Vec<(Vec3, f32, Rgb, bool)> = match v {
        1 => vec![
            (Vec3::new(-4.2, 0.0, -3.0), 0.0f32, CANVAS, false),
            (Vec3::new(4.0, 0.0, -3.2), -FRAC_PI_2, CANVAS_TEAL, false),
            (Vec3::new(-0.4, 0.0, 5.0), PI, shade(CANVAS, 0.92), true),
        ],
        2 => vec![
            (Vec3::new(-4.2, 0.0, -3.0), 0.0f32, CANVAS_TEAL, false),
            (Vec3::new(4.3, 0.0, -2.6), -FRAC_PI_2 + 0.35, CANVAS, true),
            (Vec3::new(0.2, 0.0, 5.2), PI + 0.2, shade(CANVAS, 0.92), false),
        ],
        _ => vec![
            (Vec3::new(-4.2, 0.0, -3.0), 0.0f32, CANVAS, false),
            (Vec3::new(4.0, 0.0, -3.2), -FRAC_PI_2, shade(CANVAS_TEAL, 0.9), false),
            (Vec3::new(4.4, 0.0, 3.6), -FRAC_PI_2 - 0.4, CANVAS_TEAL, false),
            (Vec3::new(-0.6, 0.0, 5.2), PI, shade(CANVAS, 0.95), false),
        ],
    };
    for (p, yaw, cloth, fallen) in tents {
        let c = mix(cloth, WOOD_GRAY, d.range(0.0, 0.15));
        m.props.push(PropSpec { ore: Some(c), ..PropSpec::new(PropKind::Tent, p, yaw, Vec3::new(0.0, fallen as i32 as f32, 0.0)) });
    }
    let g = &mut m.body;
    // Спальник в первой палатке.
    g.tube(Vec3::new(-4.6, 0.12, -2.4), Vec3::new(-4.6, 0.12, -3.8), 0.13, 0.13, 10, [0.52, 0.30, 0.24], Some([0.62, 0.40, 0.30]));
    // Ящики, бочка, фонарь на ящике (давно погас).
    m.props.push(PropSpec::new(PropKind::Crate, Vec3::new(-5.8, 0.0, 1.6), 0.25, Vec3::new(0.4, 0.3, 0.32)));
    crate_box(g, d, Vec3::new(-5.7, 0.6, 1.6), Vec3::new(0.3, 0.22, 0.26), -0.15);
    m.props.push(PropSpec::new(PropKind::Barrel, Vec3::new(5.6, 0.0, 1.2), 0.0, Vec3::new(0.0, 0.9, 0.0)));
    lantern(m, Vec3::new(-5.7, 1.47, 1.6), false);
    let g = &mut m.body;
    // Верёвка для белья между палаткой и шестом, на ней забытая тряпка.
    let post = Vec3::new(-7.0, 0.0, -0.8);
    g.log(post, post + Vec3::Y * 1.7, 0.035, wood(d));
    let a = Vec3::new(-5.5, 1.7, -3.0);
    let b = post + Vec3::Y * 1.65;
    let line: Vec<Vec3> = (0..=8).map(|i| {
        let t = i as f32 / 8.0;
        a.lerp(b, t) - Vec3::Y * 0.18 * (t * PI).sin()
    }).collect();
    g.rope(&line, 0.008, ROPE);
    let mid = a.lerp(b, 0.5) - Vec3::Y * 0.18;
    let across = (b - a).normalize();
    g.surface(4, 4, false, |u, v| {
        let p = mid + across * (u - 0.5) * 0.55 - Vec3::Y * v * 0.5 + Vec3::new(0.05, 0.0, 0.08) * (u * PI).sin() * v;
        (p, shade([0.68, 0.36, 0.30], 0.85 + 0.15 * (1.0 - v)))
    });
    m.chests.push((Vec3::new(1.8, 0.0, -2.4), -0.6, vec![(Item::Coin, 3), (Item::Rope, 3), (Item::CookedFish, 2), (Item::Fiber, 5), (Item::Berries, 4), (Item::Bread, 2), (Item::Torch, 2), (Item::Charcoal, 3)]));
}

// ---------- 4. Смотровая вышка ----------

/// Пролёт лестницы вдоль x от `x0` до `x1` (подъём от `y0` до `y1`) в полосе z.
#[allow(clippy::too_many_arguments)]
fn flight(g: &mut Geo, d: &mut Dice, x0: f32, x1: f32, y0: f32, y1: f32, z0: f32, z1: f32) {
    let steps = 9;
    let run = (x1 - x0) / steps as f32;
    let rise = (y1 - y0) / steps as f32;
    for k in 1..=steps {
        let x = x0 + run * (k as f32 - 0.5);
        let y = y0 + rise * k as f32;
        let c = wood(d);
        g.beam(Vec3::new(x, y - 0.03, (z0 + z1) * 0.5), Vec3::new(run.abs() * 0.5 + 0.02, 0.03, (z1 - z0) * 0.5 - 0.04), c);
        let (lo, hi) = (x - run.abs() * 0.5 - 0.02, x + run.abs() * 0.5 + 0.02);
        g.solid(Vec3::new(lo, y - 0.12, z0), Vec3::new(hi, y, z1));
    }
    for z in [z0 + 0.04, z1 - 0.04] {
        g.beam_to(Vec3::new(x0, y0 - 0.1, z), Vec3::new(x1, y1 - 0.1, z), 0.06, 0.22, shade(WOOD, 0.85));
    }
}

/// Варианты: наверху у второй — подзорная труба на треноге, у третьей — стол с картой
/// острова и табурет, фонарь погас.
fn tower(m: &mut Model, d: &mut Dice, site: &Site) {
    let v = site.variant();
    let g = &mut m.body;
    let (top, half) = (8.1f32, 2.2f32);
    let levels = [0.0, 2.7, 5.4, top];
    // Ноги чуть расставлены книзу.
    let leg = |sx: f32, sz: f32, y: f32| {
        let k = 1.0 + 0.12 * (1.0 - y / top);
        Vec3::new(sx * half * k, y, sz * half * k)
    };
    for (sx, sz) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        g.log(leg(sx, sz, -0.3), leg(sx, sz, top + 0.05), 0.14, wood(d));
        g.log(Vec3::new(sx * half, top, sz * half), Vec3::new(sx * half, top + 2.35, sz * half), 0.09, wood(d));
        let p = leg(sx, sz, 0.0);
        g.solid(p - Vec3::new(0.16, 0.3, 0.16), p + Vec3::new(0.16, top, 0.16));
        // Каменная пята под ногой.
        g.blob(leg(sx, sz, 0.02), Vec3::new(0.3, 0.16, 0.3), stone(d), 0.12, (sx * 3.0 + sz) as u32);
    }
    // Обвязка и крестовые связи по граням.
    let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
    for w in 0..4 {
        let (a, b) = (corners[w], corners[(w + 1) % 4]);
        for i in 0..3 {
            let (y0, y1) = (levels[i] + 0.2, levels[i + 1] - 0.05);
            g.beam_to(leg(a.0, a.1, y1), leg(b.0, b.1, y1), 0.12, 0.16, wood(d));
            g.beam_to(leg(a.0, a.1, y0), leg(b.0, b.1, y1), 0.08, 0.1, shade(wood(d), 0.92));
            if !(w == 0 && i == 1) {
                g.beam_to(leg(b.0, b.1, y0), leg(a.0, a.1, y1), 0.08, 0.1, shade(wood(d), 0.92));
            }
        }
    }
    // Лестница внутри: три пролёта вперемежку в двух полосах, площадки по краям.
    let (s1, s2) = ((-2.0, -1.0), (-1.0, 0.0));
    flight(g, d, -1.2, 1.2, 0.0, 2.7, s1.0, s1.1);
    flight(g, d, 1.2, -1.2, 2.7, 5.4, s2.0, s2.1);
    flight(g, d, -1.2, 1.2, 5.4, top, s1.0, s1.1);
    // Перила между полосами (z = −1): по ступеням каждого пролёта, с поручнем. Без них падали на нижний пролёт.
    for (y0, y1, up_x) in [(0.0, 2.7, true), (2.7, 5.4, false), (5.4, top, true)] {
        let c = shade(wood(d), 0.92);
        let at = |t: f32| {
            let x = if up_x { -1.2 + 2.4 * t } else { 1.2 - 2.4 * t };
            Vec3::new(x, y0 + (y1 - y0) * t, -1.0)
        };
        g.beam_to(at(0.0) + Vec3::Y * 1.0, at(1.0) + Vec3::Y * 1.0, 0.06, 0.08, c);
        g.beam_to(at(0.0) + Vec3::Y * 0.5, at(1.0) + Vec3::Y * 0.5, 0.045, 0.06, shade(c, 0.9));
        for k in 0..=3 {
            let p = at(k as f32 / 3.0);
            g.beam(p + Vec3::Y * 0.5, Vec3::new(0.035, 0.5, 0.035), shade(c, 0.95));
        }
        for k in 0..9 {
            let (a, b) = (at(k as f32 / 9.0), at((k + 1) as f32 / 9.0));
            let (lo, hi) = (a.x.min(b.x), a.x.max(b.x));
            g.solid(Vec3::new(lo, a.y.min(b.y) - 0.2, -1.05), Vec3::new(hi, a.y.max(b.y) + 1.05, -0.95));
        }
    }
    let deck = |g: &mut Geo, d: &mut Dice, x0: f32, x1: f32, z0: f32, z1: f32, y: f32| {
        let n = ((x1 - x0) / 0.22).round().max(1.0) as i32;
        for k in 0..n {
            let x = x0 + (k as f32 + 0.5) * (x1 - x0) / n as f32;
            g.beam(Vec3::new(x, y - 0.04, (z0 + z1) * 0.5), Vec3::new((x1 - x0) / n as f32 * 0.5 - 0.01, 0.04, (z1 - z0) * 0.5), wood(d));
        }
        g.solid(Vec3::new(x0, y - 0.15, z0), Vec3::new(x1, y, z1));
    };
    deck(g, d, 1.2, half, -half, 0.0, 2.7);
    deck(g, d, -half, -1.2, -half, 0.0, 5.4);
    // Верхняя площадка: всё, кроме проёма над третьим пролётом и площадкой под ним
    // (раньше настил над нижним концом пролёта задевал голову и не пускал вниз).
    deck(g, d, -half, half, 0.0, half, top);
    deck(g, d, -half, half, -1.0, 0.0, top);
    deck(g, d, 1.2, half, -half, -1.0, top);
    // Перила площадки и ограждение проёма.
    let rail = |g: &mut Geo, d: &mut Dice, a: Vec3, b: Vec3, wall: bool| {
        let c = wood(d);
        g.beam_to(a + Vec3::Y * 1.0, b + Vec3::Y * 1.0, 0.07, 0.09, c);
        g.beam_to(a + Vec3::Y * 0.5, b + Vec3::Y * 0.5, 0.05, 0.07, shade(c, 0.9));
        let n = (a.distance(b) / 1.1).ceil() as i32;
        for k in 0..=n {
            let p = a.lerp(b, k as f32 / n as f32);
            g.beam(p + Vec3::Y * 0.5, Vec3::new(0.04, 0.5, 0.04), shade(c, 0.95));
        }
        if wall {
            let (lo, hi) = (a.min(b) - Vec3::new(0.06, 0.0, 0.06), a.max(b) + Vec3::new(0.06, 1.05, 0.06));
            g.solid(lo, hi);
        }
    };
    let y = top;
    rail(g, d, Vec3::new(-half, y, -half), Vec3::new(half, y, -half), true);
    rail(g, d, Vec3::new(half, y, -half), Vec3::new(half, y, half), true);
    rail(g, d, Vec3::new(half, y, half), Vec3::new(-half, y, half), true);
    rail(g, d, Vec3::new(-half, y, half), Vec3::new(-half, y, -half), true);
    rail(g, d, Vec3::new(-half, y, -1.0), Vec3::new(1.2, y, -1.0), true);
    // Перила площадок между пролётами (снаружи).
    rail(g, d, Vec3::new(half, 2.7, -half), Vec3::new(half, 2.7, 0.0), true);
    rail(g, d, Vec3::new(-half, 5.4, -half), Vec3::new(-half, 5.4, 0.0), true);
    // Ограждение лестницы снаружи (полоса у края) и у внутренней полосы.
    g.solid(Vec3::new(-half, 0.3, -half - 0.1), Vec3::new(half, top, -half + 0.02));
    g.solid(Vec3::new(-1.2, 2.7, -0.02), Vec3::new(half, 6.4, 0.06));
    g.solid(Vec3::new(-half, 5.4, -0.02), Vec3::new(-1.2, 6.4, 0.06));
    for (a, b) in [(Vec3::new(1.2, 2.7, 0.0), Vec3::new(half, 2.7, 0.0)), (Vec3::new(-half, 5.4, 0.0), Vec3::new(-1.2, 5.4, 0.0))] {
        rail(g, d, a, b, false);
    }
    g.beam_to(Vec3::new(1.2, 3.7, 0.0), Vec3::new(-1.2, 6.4, 0.0), 0.06, 0.08, wood(d));
    // Крыша: четыре ската из досок к вершине.
    let (eave, apex) = (top + 2.3, top + 3.35);
    let ec = 2.7;
    let cs = [Vec3::new(-ec, eave, -ec), Vec3::new(ec, eave, -ec), Vec3::new(ec, eave, ec), Vec3::new(-ec, eave, ec)];
    let tip = Vec3::new(0.0, apex, 0.0);
    let roof = shade(mix(WOOD, WOOD_DARK, 0.5), 1.0);
    for w in 0..4 {
        let (a, b) = (cs[w], cs[(w + 1) % 4]);
        g.surface(6, 5, false, |u, v| {
            let p = a.lerp(b, u).lerp(tip, v);
            let band = ((v * 6.0).fract() < 0.12) as i32 as f32;
            (p, shade(roof, 0.95 - band * 0.18 + 0.05 * (u * 9.0).sin()))
        });
        g.surface(6, 5, true, |u, v| (a.lerp(b, u).lerp(tip, v) - Vec3::Y * 0.06, shade(roof, 0.6)));
        g.log(a, tip, 0.06, WOOD_DARK);
        g.beam_to(a, b, 0.08, 0.14, wood(d));
    }
    // Крыша и её столбы держат тело: прыжком в крышу не влезть.
    // Кольца-ступени ровно по скату: изнутри держат голову, снаружи по ним ходят.
    const RINGS: usize = 9;
    for k in 0..RINGS {
        let (ro, ri) = (ec * (1.0 - k as f32 / RINGS as f32), ec * (1.0 - (k + 1) as f32 / RINGS as f32));
        let y = |r: f32| eave + (apex - eave) * (1.0 - r / ec);
        let (lo, hi) = (y(ro) - 0.08, y(ri) + 0.02);
        if k + 1 == RINGS {
            g.solid(Vec3::new(-ro, lo, -ro), Vec3::new(ro, hi, ro));
            break;
        }
        g.solid(Vec3::new(-ro, lo, -ro), Vec3::new(ro, hi, -ri));
        g.solid(Vec3::new(-ro, lo, ri), Vec3::new(ro, hi, ro));
        g.solid(Vec3::new(-ro, lo, -ri), Vec3::new(-ri, hi, ri));
        g.solid(Vec3::new(ri, lo, -ri), Vec3::new(ro, hi, ri));
    }
    for (sx, sz) in corners {
        g.solid(Vec3::new(sx * half - 0.12, top, sz * half - 0.12), Vec3::new(sx * half + 0.12, eave, sz * half + 0.12));
    }
    // Комнатка наверху: фонарь под коньком и сундук у перил.
    let hook = Vec3::new(0.0, apex - 0.12, 0.0);
    m.body.rope(&[hook, hook - Vec3::Y * 0.35], 0.012, ROPE);
    lantern(m, hook - Vec3::Y * 0.35, v != 3);
    let g = &mut m.body;
    if v == 2 {
        // Подзорная труба на треноге смотрит в сторону моря.
        let at = Vec3::new(1.4, top, 1.5);
        for k in 0..3 {
            let a = k as f32 / 3.0 * TAU + 0.3;
            g.tube(at + Vec3::new(a.cos() * 0.35, 0.0, a.sin() * 0.35), at + Vec3::Y * 1.15, 0.025, 0.02, 5, WOOD_DARK, None);
        }
        g.tube(at + Vec3::new(-0.35, 1.05, -0.2), at + Vec3::new(0.45, 1.35, 0.25), 0.05, 0.07, 10, [0.62, 0.48, 0.22], Some([0.15, 0.2, 0.25]));
        g.lathe(at + Vec3::new(0.45, 1.35, 0.25), &[(0.07, 0.0), (0.08, 0.03)], 10, |_| [0.75, 0.6, 0.3]);
        g.solid(at - Vec3::new(0.35, 0.0, 0.35), at + Vec3::new(0.35, 1.3, 0.35));
    } else if v == 3 {
        // Стол с картой острова, табурет, кружка.
        let t = Vec3::new(1.3, top, 1.4);
        let c = wood(d);
        g.beam(t + Vec3::Y * 0.74, Vec3::new(0.55, 0.035, 0.4), c);
        for (sx, sz) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            g.log(t + Vec3::new(sx * 0.45, 0.0, sz * 0.32), t + Vec3::new(sx * 0.45, 0.72, sz * 0.32), 0.03, shade(c, 0.9));
        }
        g.beam(t + Vec3::new(0.0, 0.78, 0.0), Vec3::new(0.4, 0.005, 0.3), [0.86, 0.80, 0.62]);
        for k in 0..5 {
            let a = k as f32 * 1.7;
            g.beam(t + Vec3::new(a.sin() * 0.2, 0.787, (a * 1.3).cos() * 0.15), Vec3::new(0.06, 0.003, 0.03), [0.35, 0.55, 0.3]);
        }
        g.lathe(t + Vec3::new(-0.35, 0.775, 0.2), &[(0.0, 0.0), (0.045, 0.0), (0.045, 0.09), (0.0, 0.09)], 8, |_| [0.55, 0.3, 0.2]);
        g.solid(t - Vec3::new(0.55, 0.0, 0.4), t + Vec3::new(0.55, 0.78, 0.4));
        let st = t + Vec3::new(-0.2, 0.0, -0.75);
        g.lathe(st, &[(0.16, 0.0), (0.14, 0.42), (0.18, 0.44), (0.0, 0.46)], 10, |_| wood(&mut Dice::new(5)));
    }
    m.chests.push((Vec3::new(-1.5, top, 1.6), PI, vec![(Item::Coin, 3), (Item::Rope, 2), (Item::Bread, 2), (Item::Torch, 3), (Item::Berries, 4), (Item::Charcoal, 3), (Item::CookedFish, 1)]));
}

// ---------- 5. Заброшенная хижина ----------

/// Варианты: дыра в кровле в разных местах; у второй мебель стоит зеркально, у третьей стол
/// посередине, полка упала и бутылки лежат на полу.
/// Плоская доска пола/настила без рёбер: прямоугольник в плоскости y.
pub(super) fn plank(g: &mut Geo, c: Vec3, half: Vec2, col: Rgb) {
    g.surface(2, 2, false, |u, v| (c + Vec3::new((u - 0.5) * 2.0 * half.x, 0.0, (v - 0.5) * 2.0 * half.y), col));
}

// ---------- 6. Старый мост ----------

fn bridge(m: &mut Model, d: &mut Dice, site: &Site) {
    let g = &mut m.body;
    let half = site.span * 0.5 + 1.6;
    let w = 1.25;
    let sag = (site.span * 0.035).min(0.4);
    let arch = |x: f32| sag * (1.0 - (x / half).powi(2)).max(0.0);
    // Дно речки под мостом (для свай).
    let bed = |x: f32, z: f32| {
        let p = site.to_world(Vec2::new(x, z));
        crate::world::terrain::natural_height(p.x.round() as i32, p.y.round() as i32) - site.level
    };
    // Настил: доски поперёк, одна треснула и просела.
    let n = (2.0 * half / 0.3) as i32;
    for k in 0..n {
        let x = -half + (k as f32 + 0.5) * 2.0 * half / n as f32;
        let y = arch(x);
        // Вариант 2: просели две доски ближе к другому берегу.
        let broken = if site.variant() == 2 { k == n / 2 - 3 || k == n / 2 - 2 } else { k == n / 2 + 2 };
        let c = wood(d);
        g.at(Transform::from_xyz(x, y - 0.05 - if broken { 0.06 } else { 0.0 }, d.range(-0.04, 0.04)).with_rotation(Quat::from_rotation_z(if broken { 0.12 } else { d.range(-0.02, 0.02) })), |g| {
            g.beam(Vec3::ZERO, Vec3::new(half / n as f32 - 0.015, 0.045, w + d.range(-0.05, 0.05)), c);
        });
    }
    // Коробки настила кусками по 0,5 м (по дуге) и перила.
    let mut x = -half;
    while x < half {
        let x1 = (x + 0.5).min(half);
        let y = arch((x + x1) * 0.5);
        g.solid(Vec3::new(x, y - 0.3, -w), Vec3::new(x1, y, w));
        g.solid(Vec3::new(x, y, -w - 0.12), Vec3::new(x1, y + 1.05, -w + 0.02));
        g.solid(Vec3::new(x, y, w - 0.02), Vec3::new(x1, y + 1.05, w + 0.12));
        x = x1;
    }
    // Прогоны под настилом (по дуге кусками).
    for z in [-w * 0.75, 0.0, w * 0.75] {
        let pts: Vec<Vec3> = (0..=8).map(|i| {
            let x = -half + 2.0 * half * i as f32 / 8.0;
            Vec3::new(x, arch(x) - 0.2, z)
        }).collect();
        let c = wood(d);
        for p in pts.windows(2) {
            g.beam_to(p[0], p[1], 0.16, 0.2, c);
        }
    }
    // Опоры: бревенчатые сваи в дно, ригели и раскосы.
    let piers: Vec<f32> = if site.span > 7.0 { vec![-site.span * 0.22, site.span * 0.22] } else { vec![0.0] };
    for &px in piers.iter().chain([-half + 0.4, half - 0.4].iter()) {
        let top = arch(px) - 0.3;
        for z in [-w * 0.8, w * 0.8] {
            let bottom = bed(px, z).min(top - 0.5) - 0.4;
            g.log(Vec3::new(px, bottom, z), Vec3::new(px, top, z), 0.14, wood(d));
        }
        g.beam(Vec3::new(px, top, 0.0), Vec3::new(0.14, 0.12, w + 0.15), shade(wood(d), 0.9));
        let low = bed(px, 0.0).max(-3.0) + 0.3;
        if top - low > 0.8 {
            g.beam_to(Vec3::new(px, low, -w * 0.8), Vec3::new(px, top - 0.1, w * 0.8), 0.08, 0.12, shade(wood(d), 0.85));
        }
    }
    // Перила: столбики, верхний и средний брус; одна секция сломана.
    for s in [-1.0f32, 1.0] {
        let posts = (2.0 * half / 1.5).ceil() as i32;
        for k in 0..=posts {
            let x = -half + 2.0 * half * k as f32 / posts as f32;
            let y = arch(x);
            g.log(Vec3::new(x, y - 0.3, s * (w + 0.04)), Vec3::new(x, y + 1.05, s * (w + 0.04)), 0.06, wood(d));
            if k < posts {
                let x2 = -half + 2.0 * half * (k + 1) as f32 / posts as f32;
                let y2 = arch(x2);
                // Вариант 2: сломана секция с другой стороны и ближе к краю.
                let broken = if site.variant() == 2 { s < 0.0 && k == posts / 2 - 1 } else { s > 0.0 && k == posts / 2 };
                if broken {
                    g.beam_to(Vec3::new(x, y + 1.0, s * (w + 0.04)), Vec3::new(x2 - 0.4, y2 + 0.15, s * (w + 0.3)), 0.06, 0.08, wood(d));
                } else {
                    g.beam_to(Vec3::new(x, y + 1.0, s * (w + 0.04)), Vec3::new(x2, y2 + 1.0, s * (w + 0.04)), 0.07, 0.09, wood(d));
                }
                g.beam_to(Vec3::new(x, y + 0.5, s * (w + 0.04)), Vec3::new(x2, y2 + 0.5, s * (w + 0.04)), 0.05, 0.07, shade(wood(d), 0.9));
            }
        }
    }
}

// ---------- 7. Склад шахтёров ----------

fn storage(m: &mut Model, d: &mut Dice, site: &Site) {
    let v = site.variant();
    let g = &mut m.body;
    let (hx, z0, z1) = (4.5f32, -2.0f32, 3.0f32);
    let roof_y = |z: f32| 3.3 - (z - z0) / (z1 - z0) * 0.9;
    // Столбы и обвязка.
    for x in [-hx, -1.5, 1.5, hx] {
        for z in [z0, z1] {
            g.beam(Vec3::new(x, roof_y(z) * 0.5 - 0.1, z), Vec3::new(0.14, roof_y(z) * 0.5 + 0.1, 0.14), wood(d));
            g.solid(Vec3::new(x - 0.15, 0.0, z - 0.15), Vec3::new(x + 0.15, roof_y(z), z + 0.15));
        }
        g.beam_to(Vec3::new(x, roof_y(z0) - 0.05, z0 - 0.3), Vec3::new(x, roof_y(z1) - 0.05, z1 + 0.3), 0.12, 0.2, wood(d));
    }
    for z in [z0, z1] {
        g.beam(Vec3::new(0.0, roof_y(z) - 0.2, z), Vec3::new(hx + 0.2, 0.12, 0.13), wood(d));
    }
    // Стены из вертикальных досок: зад и бока, перед открыт.
    let mut x = -hx;
    while x < hx {
        let top = roof_y(z1) - 0.15;
        g.beam(Vec3::new(x + 0.13, top * 0.5, z1 + 0.05), Vec3::new(0.125, top * 0.5, 0.03), wood(d));
        x += 0.26;
    }
    g.solid(Vec3::new(-hx, 0.0, z1 - 0.05), Vec3::new(hx, 2.4, z1 + 0.1));
    for s in [-1.0f32, 1.0] {
        let mut z = z0 + 0.6;
        while z < z1 {
            let top = roof_y(z) - 0.15;
            g.beam(Vec3::new(s * (hx + 0.05), top * 0.5, z + 0.13), Vec3::new(0.03, top * 0.5, 0.125), wood(d));
            z += 0.26;
        }
        g.solid(Vec3::new(s * hx - 0.1, 0.0, z0 + 0.6), Vec3::new(s * hx + 0.1, 2.4, z1));
    }
    // Крыша: доски по скату внахлёст, свес спереди.
    let n = 12;
    for k in 0..n {
        let t = (k as f32 + 0.5) / n as f32;
        let z = z0 - 0.7 + (z1 - z0 + 1.2) * t;
        let y = roof_y(z) + 0.08;
        let c = shade(mix(WOOD, WOOD_DARK, 0.3 + d.next() * 0.3), 1.0);
        // Варианты: у второго не хватает одной доски, у третьего — двух рядом.
        if (v == 2 && k == 9) || (v == 3 && (k == 4 || k == 5)) {
            continue;
        }
        let step = (z1 - z0 + 1.2) / n as f32 * 0.5;
        g.solid(Vec3::new(-hx - 0.5, y - 0.1, z - step), Vec3::new(hx + 0.5, y + 0.06, z + step));
        g.at(Transform::from_xyz(0.0, y, z).with_rotation(Quat::from_rotation_x(0.18)), |g| {
            g.beam(Vec3::ZERO, Vec3::new(hx + 0.5, 0.035, (z1 - z0 + 1.2) / n as f32 * 0.6), c);
        });
    }
    // Закрома руды у задней стены: доски спереди, перегородки, кучи руды.
    let bins = [(-hx + 0.3, -1.6), (-1.3, 1.3), (1.6, hx - 0.3)];
    // Варианты: другая руда в закромах (медь/уголь/золото, лазурит/железо/серебро, сера/уголь — и
    // пустой средний закром).
    let ores: [(Rgb, Rgb); 3] = match v {
        1 => [([0.52, 0.32, 0.22], [0.70, 0.42, 0.26]), ([0.17, 0.16, 0.16], [0.30, 0.30, 0.32]), ([0.50, 0.48, 0.42], [0.86, 0.74, 0.32])],
        2 => [([0.20, 0.26, 0.52], [0.30, 0.42, 0.86]), ([0.46, 0.34, 0.28], [0.62, 0.48, 0.40]), ([0.56, 0.56, 0.58], [0.85, 0.86, 0.88])],
        _ => [([0.62, 0.58, 0.20], [0.92, 0.86, 0.30]), ([0.17, 0.16, 0.16], [0.30, 0.30, 0.32]), ([0.17, 0.16, 0.16], [0.30, 0.30, 0.32])],
    };
    for (i, (a, b)) in bins.iter().enumerate() {
        for row in 0..3 {
            g.beam(Vec3::new((a + b) * 0.5, 0.15 + row as f32 * 0.27, 0.8), Vec3::new((b - a) * 0.5, 0.12, 0.04), wood(d));
        }
        g.solid(Vec3::new(*a, 0.0, 0.72), Vec3::new(*b, 0.86, 0.88));
        for x in [*a, *b] {
            g.beam(Vec3::new(x, 0.5, 1.9), Vec3::new(0.04, 0.5, 1.1), wood(d));
        }
        if !(v == 3 && i == 1) {
            ore_pile(g, d, Vec3::new((a + b) * 0.5, 0.1, 1.9), Vec2::new((b - a) * 0.45, 0.9), 0.9, ores[i].0, ores[i].1);
        }
    }
    // Фонарь под крышей.
    lantern(m, Vec3::new(0.0, 2.85, 0.0), true);
    let g = &mut m.body;
    // Двор: рельсы с тележкой, брёвна крепи, бочки, ящики, кран-укосина.
    rails_path(g, d, &[Vec3::new(-6.0, 0.0, -4.2), Vec3::new(5.0, 0.0, -4.2)]);
    m.props.push(PropSpec { ore: Some(ores[0].0), ..PropSpec::new(PropKind::Cart, Vec3::new(2.2, 0.0, -4.2), FRAC_PI_2, Vec3::ZERO) });
    log_pile(g, d, Vec3::new(-3.0, 0.0, -3.3), FRAC_PI_2, 2.6);
    m.props.push(PropSpec::new(PropKind::Barrel, Vec3::new(5.4, 0.0, -0.6), 0.0, Vec3::new(0.0, 0.95, 0.0)));
    m.props.push(PropSpec::new(PropKind::Barrel, Vec3::new(6.1, 0.0, 0.3), 0.0, Vec3::new(0.0, 0.95, 0.0)));
    m.props.push(PropSpec::new(PropKind::Crate, Vec3::new(5.6, 0.0, 1.6), 0.2, Vec3::new(0.4, 0.32, 0.36)));
    let base = Vec3::new(-6.2, 0.0, 0.5);
    if v == 2 {
        // Вместо крана — штабель ящиков.
        for (k, (o, yaw)) in [(Vec3::new(0.0, 0.0, 0.0), 0.1f32), (Vec3::new(0.0, 0.0, -0.95), -0.15), (Vec3::new(0.0, 0.0, 0.95), 0.05)].into_iter().enumerate() {
            m.props.push(PropSpec::new(PropKind::Crate, base + o, yaw, Vec3::new(0.42, 0.34 - k as f32 * 0.03, 0.4)));
        }
        crate_box(&mut m.body, d, base + Vec3::new(0.0, 0.68, -0.4), Vec3::new(0.36, 0.28, 0.34), 0.3);
        m.chests.push((Vec3::new(-3.2, 0.0, -0.6), 0.0, vec![(Item::Coin, 3), (Item::Torch, 4), (Item::Support, 6), (Item::IronIngot, 3), (Item::Charcoal, 4), (Item::Apple, 3), (Item::Rope, 2)]));
        return;
    }
    g.log(base, base + Vec3::Y * 4.0, 0.15, wood(d));
    g.solid(base - Vec3::new(0.2, 0.0, 0.2), base + Vec3::new(0.2, 4.0, 0.2));
    let tip = base + Vec3::new(0.0, 3.7, -2.6);
    g.beam_to(base + Vec3::Y * 3.8, tip, 0.14, 0.18, wood(d));
    g.beam_to(base + Vec3::Y * 2.2, tip + Vec3::new(0.0, -0.1, 1.2), 0.1, 0.12, wood(d));
    g.lathe(tip - Vec3::Y * 0.12, &[(0.0, 0.0), (0.16, 0.0), (0.16, 0.06), (0.0, 0.06)], 12, |_| IRON);
    g.rope(&[tip - Vec3::Y * 0.1, tip - Vec3::Y * 2.2], 0.015, ROPE);
    // Крюк висит на конце верёвки: кольцо, стержень и загиб.
    let end = tip - Vec3::Y * 2.2;
    g.lathe(end - Vec3::Y * 0.05, &[(0.0, 0.0), (0.045, 0.0), (0.045, 0.07), (0.0, 0.07)], 10, |_| IRON);
    let shank = end - Vec3::Y * 0.28;
    let c = shank + Vec3::Z * 0.1;
    let mut hook = vec![end - Vec3::Y * 0.04, shank];
    hook.extend((1..=9).map(|i| {
        let a = PI + i as f32 / 9.0 * PI * 1.25;
        c + Vec3::new(0.0, a.sin() * 0.1, a.cos() * 0.1)
    }));
    g.rope(&hook, 0.022, IRON);
    m.chests.push((Vec3::new(-3.2, 0.0, -0.6), 0.0, vec![(Item::Coin, 2), (Item::Torch, 4), (Item::Support, 6), (Item::IronIngot, 2), (Item::Charcoal, 6), (Item::Bread, 2), (Item::Stone, 8), (Item::Rope, 2)]));
}


// ---------- 8. Velora Center ----------
// Переделка 2026-12-04 (docs/archive/DEMO_FEEDBACK.md, этап C): вся станция заново, без ржавчины.
// Круглый холл под куполом со стеклянным фонарём, из него два крыла-капсулы: лаборатория и
// жилой модуль. В холле ресепшен с табло таблицы Ларбадора, капсула образца Pn за перилами,
// серверные стойки и запертый люк. Снаружи крыльцо с козырьком, вывеска, фонари, техника.

/// Пол капсул и холла (низ корпуса).
const POD_BASE: f32 = 0.45;
/// Холл: радиус, середина по z, высота стены.
const HUB_R: f32 = 4.2;
const HUB_Z: f32 = -3.3;
const HUB_WALL: f32 = 4.0;
/// Проём крыла в стене холла: полуширина и верх.
const WING_HALF: f32 = 2.5;
const WING_TOP: f32 = POD_BASE + 3.25;
/// Входная дверь холла (+z): полуширина и верх.
const DOOR_HALF: f32 = 0.75;
const DOOR_TOP: f32 = POD_BASE + 0.12 + 2.4;
/// Дальний торец крыльев по x.
const WING_END: f32 = 11.2;

const SKIRT: Rgb = [0.60, 0.62, 0.63];
const DUST: Rgb = [0.60, 0.58, 0.54];

/// Сделать `f` со сдвигом и поворотом сразу для меша, свечения и коробок столкновений.
fn placed_at(m: &mut Model, tf: Transform, f: impl FnOnce(&mut Model)) {
    let (b, g) = (m.body.xf, m.glow.xf);
    m.body.xf = b * tf;
    m.glow.xf = g * tf;
    f(m);
    m.body.xf = b;
    m.glow.xf = g;
}

/// Сечение капсулы: сглаженный прямоугольник (z, y) по углу.
fn hull(t: f32) -> Vec2 {
    let (c, s) = (t.cos(), t.sin());
    let e = 0.45;
    Vec2::new(2.3 * c.signum() * c.abs().powf(e), 1.55 + 1.5 * s.signum() * s.abs().powf(e))
}

/// Белая панель станции: внизу серый цоколь, на высоте 2 м цветная полоса; у заброшенной — пыль.
fn panel_color(x: f32, y: f32, stripe: Rgb, dusty: bool) -> Rgb {
    let mut c = if y < POD_BASE + 0.5 {
        SKIRT
    } else if (y - (POD_BASE + 2.0)).abs() < 0.15 {
        stripe
    } else {
        WHITE_PANEL
    };
    if dusty {
        let streak = ((x * 2.3).sin() * 0.5 + 0.5).powf(4.0);
        c = mix(c, DUST, (streak * 0.35 + (POD_BASE + 1.0 - y).max(0.0) * 0.25).min(0.45));
    }
    c
}

/// Капсула-крыло вдоль x от `x0` до `x1`, ось на z = `zc`. `open` — торцы без стенки
/// (там капсула входит в холл).
#[allow(clippy::too_many_arguments)]
fn pod(m: &mut Model, x0: f32, x1: f32, zc: f32, open: (bool, bool), stripe: Rgb, dusty: bool) {
    let base = POD_BASE;
    let ring = 96;
    let nseg = ((x1 - x0) / 0.3).round().max(4.0) as usize;
    m.body.surface(nseg + 1, ring + 1, false, |u, v| {
        let x = x0 + (x1 - x0) * u;
        let p = hull(v * TAU);
        let y = base + p.y;
        (Vec3::new(x, y, zc + p.x), panel_color(x, y, stripe, dusty))
    });
    // Рёбра жёсткости через 1,6 м.
    let mut x = x0 + 0.8;
    while x < x1 - 0.3 {
        m.body.surface(2, ring + 1, false, |u, v| {
            let p = hull(v * TAU) * 1.02 + Vec2::new(0.0, -0.03);
            (Vec3::new(x - 0.06 + u * 0.12, base + p.y, zc + p.x), [0.74, 0.76, 0.76])
        });
        x += 1.6;
    }
    // Закрытые торцы: плоская стенка с круглым иллюминатором.
    for (x, flip, is_open) in [(x0, false, open.0), (x1, true, open.1)] {
        if is_open {
            continue;
        }
        m.body.surface(ring + 1, 2, flip, |u, v| {
            let p = hull(u * TAU);
            let c = Vec2::new(0.0, 1.55);
            let q = c + (p - c) * (1.0 - v);
            (Vec3::new(x, base + q.y, zc + q.x), mix(WHITE_PANEL, [0.74, 0.76, 0.76], v))
        });
        let s = if flip { 1.0 } else { -1.0 };
        m.body.tube(Vec3::new(x - s * 0.02, base + 1.8, zc), Vec3::new(x + s * 0.08, base + 1.8, zc), 0.32, 0.32, 18, [0.62, 0.64, 0.66], None);
        m.glow.tube(Vec3::new(x + s * 0.07, base + 1.8, zc), Vec3::new(x + s * 0.09, base + 1.8, zc), 0.25, 0.25, 18, [0.06, 0.22, 0.24], Some([0.10, 0.32, 0.34]));
        m.body.solid(Vec3::new(x - 0.12, 0.35, zc - 2.4), Vec3::new(x + 0.12, base + 3.2, zc + 2.4));
    }
    // Иллюминаторы по бокам.
    let mut x = x0 + 1.6;
    while x < x1 - 0.9 {
        for s in [-1.0f32, 1.0] {
            m.body.tube(Vec3::new(x, base + 1.75, zc + s * 2.26), Vec3::new(x, base + 1.75, zc + s * 2.36), 0.27, 0.27, 16, [0.62, 0.64, 0.66], None);
            m.glow.tube(Vec3::new(x, base + 1.75, zc + s * 2.35), Vec3::new(x, base + 1.75, zc + s * 2.37), 0.21, 0.21, 16, [0.06, 0.22, 0.24], Some([0.10, 0.32, 0.34]));
        }
        x += 2.4;
    }
    let g = &mut m.body;
    for s in [-1.0f32, 1.0] {
        let (za, zb) = if s > 0.0 { (zc + 2.15, zc + 2.4) } else { (zc - 2.4, zc - 2.15) };
        g.solid(Vec3::new(x0, 0.35, za), Vec3::new(x1, base + 3.2, zb));
    }
    g.solid(Vec3::new(x0, base + 3.0, zc - 2.4), Vec3::new(x1, base + 3.3, zc + 2.4));
    // Пол: светлая плитка, тёмные швы через метр, бирюзовая дорожка-подсветка вдоль стен.
    g.beam(Vec3::new((x0 + x1) * 0.5, base + 0.06, zc), Vec3::new((x1 - x0) * 0.5, 0.06, 1.98), [0.66, 0.68, 0.70]);
    g.solid(Vec3::new(x0, 0.35, zc - 2.2), Vec3::new(x1, base + 0.12, zc + 2.2));
    let mut x = x0 + 1.0;
    while x < x1 - 0.5 {
        g.beam(Vec3::new(x, base + 0.125, zc), Vec3::new(0.012, 0.004, 1.9), [0.48, 0.50, 0.52]);
        x += 1.0;
    }
    for s in [-1.0f32, 1.0] {
        m.glow.beam(Vec3::new((x0 + x1) * 0.5, base + 0.2, zc + s * 1.95), Vec3::new((x1 - x0) * 0.5 - 0.2, 0.012, 0.01), if dusty { [0.10, 0.30, 0.28] } else { [0.30, 0.95, 0.85] });
    }
    // Лампы под потолком.
    let mut x = x0 + 1.5;
    while x < x1 - 0.5 {
        m.glow.beam(Vec3::new(x, base + 2.92, zc), Vec3::new(0.45, 0.03, 0.14), if dusty { [0.55, 0.56, 0.52] } else { [0.95, 0.97, 0.92] });
        x += 3.0;
    }
}

/// Круглый холл под куполом: стена с проёмами крыльев (±x) и входа (+z), фланцы вокруг
/// крыльев, купол со стеклянным фонарём, пол кругами плитки.
fn hub(m: &mut Model, dusty: bool) {
    let (base, r, zc) = (POD_BASE, HUB_R, HUB_Z);
    let fl = base + 0.12;
    let top = base + HUB_WALL;
    // Пол: круги плитки с тонкими швами.
    let floor_prof = [(0.0, 0.12), (1.2, 0.12), (1.22, 0.125), (1.26, 0.12), (2.6, 0.12), (2.62, 0.125), (2.66, 0.12), (r, 0.12), (r, -0.3)];
    m.body.lathe(Vec3::new(0.0, base, zc), &floor_prof, 48, |i| if i == 2 || i == 5 { [0.48, 0.50, 0.52] } else { [0.68, 0.70, 0.72] });
    m.body.solid(Vec3::new(-r, 0.35, zc - r), Vec3::new(r, fl, zc + r));
    // Стена: 64 дуги, у каждой полосы цоколь, белая панель, бирюзовая полоса, белая панель.
    let n = 64;
    let cut = |x: f32, dz: f32| -> f32 {
        if dz.abs() < WING_HALF {
            WING_TOP
        } else if dz > 0.0 && x.abs() < DOOR_HALF {
            DOOR_TOP
        } else {
            base - 0.1
        }
    };
    let bands = [(base - 0.1, base + 0.55, SKIRT), (base + 0.55, base + 2.55, WHITE_PANEL), (base + 2.55, base + 2.85, TEAL), (base + 2.85, top, WHITE_PANEL)];
    for k in 0..n {
        let (a0, a1) = (k as f32 / n as f32 * TAU, (k + 1) as f32 / n as f32 * TAU);
        let am = (a0 + a1) * 0.5;
        let y0 = cut(r * am.cos(), r * am.sin());
        for (lo, hi, c) in bands {
            let lo = lo.max(y0);
            if hi - lo < 0.01 {
                continue;
            }
            let c = if dusty { mix(c, DUST, 0.15 + 0.2 * ((am * 5.0).sin() * 0.5 + 0.5)) } else { c };
            m.body.surface(3, 2, false, |u, v| {
                let a = a0 + (a1 - a0) * u;
                (Vec3::new(r * a.cos(), lo + (hi - lo) * v, zc + r * a.sin()), c)
            });
        }
        // Коробка дуги (над проёмом — только верх).
        let chord = r * (a1 - a0);
        let lo = y0.max(0.35);
        m.body.at(Transform::from_xyz((r - 0.06) * am.cos(), 0.0, zc + (r - 0.06) * am.sin()).with_rotation(Quat::from_rotation_y(-am)), |g| {
            g.solid(Vec3::new(-0.1, lo, -chord * 0.5 - 0.02), Vec3::new(0.1, top, chord * 0.5 + 0.02));
        });
    }
    // Тонкая кромка проёмов изнутри не видна: вокруг двери рама, вокруг крыльев — фланцы.
    let xr = (r * r - WING_HALF * WING_HALF).sqrt();
    for s in [-1.0f32, 1.0] {
        let x = s * xr;
        m.body.surface(97, 2, s < 0.0, |u, v| {
            let h = hull(u * TAU);
            let c = Vec2::new(0.0, 1.62);
            let d = h - c;
            let k = (WING_HALF / d.x.abs().max(1e-4)).min((WING_TOP - base - 1.62) / d.y.abs().max(1e-4));
            let q = h.lerp(c + d * k, v);
            (Vec3::new(x, base + q.y, zc + q.x), [0.74, 0.76, 0.76])
        });
        // Арка-обод на стыке.
        m.body.surface(97, 2, false, |u, v| {
            let h = hull(u * TAU) * 1.04 + Vec2::new(0.0, -0.06);
            (Vec3::new(x + s * (v * 0.25), base + h.y, zc + h.x), [0.70, 0.72, 0.74])
        });
    }
    // Купол: свес, полусфера, у макушки стеклянный фонарь (светится изнутри).
    let mut prof = vec![(r + 0.14, -0.06), (r + 0.14, 0.1), (r, 0.18)];
    for k in 1..=7 {
        let a = k as f32 / 7.0 * 1.2;
        prof.push((r * a.cos(), 0.18 + 2.0 * a.sin()));
    }
    m.body.lathe(Vec3::new(0.0, top, zc), &prof, 64, |i| if i < 2 { TEAL } else if dusty { mix(WHITE_PANEL, DUST, 0.25) } else { WHITE_PANEL });
    let (cr, cy) = (prof.last().map(|p| p.0).unwrap_or(1.5), prof.last().map(|p| p.1).unwrap_or(2.0));
    m.glow.lathe(Vec3::new(0.0, top, zc), &[(cr, cy - 0.02), (cr * 0.85, cy + 0.32), (0.0, cy + 0.42)], 32, |_| if dusty { [0.25, 0.38, 0.38] } else { [0.60, 0.88, 0.86] });
    for k in 0..8 {
        let a = k as f32 / 8.0 * TAU;
        m.body.tube(Vec3::new(cr * a.cos(), top + cy, zc + cr * a.sin()), Vec3::new(0.0, top + cy + 0.44, zc), 0.025, 0.02, 5, [0.70, 0.72, 0.74], None);
    }
    m.body.solid(Vec3::new(-r, top, zc - r), Vec3::new(r, top + 0.3, zc + r));
    // Вход: рама, порог, светящаяся полоса над дверью.
    let dz = (r * r - DOOR_HALF * DOOR_HALF).sqrt();
    for x in [-DOOR_HALF - 0.06, DOOR_HALF + 0.06] {
        m.body.rbox_ex(Vec3::new(x, (base + DOOR_TOP) * 0.5, zc + dz), Vec3::new(0.08, (DOOR_TOP - base) * 0.5 + 0.06, 0.2), 0.04, |_, _| [0.70, 0.72, 0.74], 0.0, None);
    }
    m.body.rbox_ex(Vec3::new(0.0, DOOR_TOP + 0.08, zc + dz), Vec3::new(DOOR_HALF + 0.14, 0.09, 0.2), 0.04, |_, _| [0.70, 0.72, 0.74], 0.0, None);
    m.glow.beam(Vec3::new(0.0, DOOR_TOP + 0.08, zc + dz + 0.21), Vec3::new(DOOR_HALF, 0.02, 0.01), if dusty { [0.10, 0.30, 0.28] } else { [0.30, 0.95, 0.85] });
    // Створка двери отъехала в стену и застряла на трети.
    m.body.rbox_ex(Vec3::new(-DOOR_HALF + 0.22, (fl + DOOR_TOP) * 0.5, zc + dz - 0.1), Vec3::new(0.25, (DOOR_TOP - fl) * 0.5, 0.035), 0.02, |p, _| if (p.y - 0.25).abs() < 0.05 { TEAL } else { [0.82, 0.84, 0.84] }, 0.0, None);
}

/// Двухъярусная кровать вдоль x (нижняя полка — для сна, как в хижине).
fn bunk(m: &mut Model, at: Vec3, sheet: Rgb) {
    let g = &mut m.body;
    let frame = [0.62, 0.64, 0.68];
    for (dx, dz) in [(-0.95, -0.42), (0.95, -0.42), (-0.95, 0.42), (0.95, 0.42)] {
        g.tube(at + Vec3::new(dx, 0.0, dz), at + Vec3::new(dx, 1.75, dz), 0.035, 0.035, 8, frame, Some(frame));
    }
    for y in [0.38, 1.35] {
        g.rbox_ex(at + Vec3::new(0.0, y, 0.0), Vec3::new(0.95, 0.04, 0.42), 0.03, |_, _| frame, 0.0, None);
        g.rbox_ex(at + Vec3::new(0.0, y + 0.11, 0.0), Vec3::new(0.92, 0.07, 0.4), 0.06, |_, n| shade(sheet, 0.88 + 0.12 * n.y.max(0.0)), 0.0, None);
        g.rbox_ex(at + Vec3::new(-0.7, y + 0.24, 0.0), Vec3::new(0.17, 0.06, 0.3), 0.055, |_, _| [0.92, 0.92, 0.9], 0.0, None);
    }
    g.solid(at - Vec3::new(0.97, 0.0, 0.44), at + Vec3::new(0.97, 1.8, 0.44));
    m.beds.push((at + Vec3::Y * 0.3, Vec3::new(0.95, 0.35, 0.42)));
}

/// Серверная стойка: тёмный шкаф со скруглёнными краями, ряды огоньков на передней грани (+x).
fn rack(m: &mut Model, d: &mut Dice, dead: bool) {
    m.body.rbox_ex(Vec3::Y * 1.0, Vec3::new(0.32, 1.0, 0.36), 0.05, |p, _| if (p.y * 10.0).fract() < 0.06 { [0.16, 0.17, 0.19] } else { [0.24, 0.26, 0.30] }, 0.0, None);
    m.body.solid(Vec3::new(-0.32, 0.0, -0.36), Vec3::new(0.32, 2.0, 0.36));
    if dead {
        return;
    }
    for k in 0..8 {
        let y = 0.35 + k as f32 * 0.2;
        for j in 0..3 {
            let c = match d.range(0.0, 3.0) as u32 {
                0 => [0.30, 1.0, 0.45],
                1 => [1.0, 0.65, 0.15],
                _ => [0.35, 0.75, 1.0],
            };
            m.glow.beam(Vec3::new(0.33, y, -0.2 + j as f32 * 0.08), Vec3::new(0.005, 0.015, 0.015), c);
        }
    }
}

/// Velora Center. Варианты: 2 — лаборатория и жилой модуль меняются местами, 3 — заброшена
/// (пыль, погасшие стойки, засохший цветок, упавшая панель).
fn outpost(m: &mut Model, d: &mut Dice, site: &Site) {
    let v = site.variant();
    let f = if v == 2 { -1.0 } else { 1.0 };
    let dusty = v == 3;
    let base = POD_BASE;
    let fl = base + 0.12;
    let zc = HUB_Z;
    let lit = |c: Rgb| if dusty { shade(c, 0.3) } else { c };
    // Бетонная плита под всей станцией.
    m.body.rbox_ex(Vec3::new(0.0, 0.1, zc), Vec3::new(11.4, 0.25, 6.9), 0.14, |p, n| shade(mix(CONCRETE, [0.70, 0.70, 0.67], ((p.x * 0.9).sin() * (p.z * 1.3).cos()).abs() * 0.5), 0.86 + 0.14 * n.y.max(0.0)), 0.0, None);
    m.body.solid(Vec3::new(-11.4, -0.5, zc - 6.9), Vec3::new(11.4, 0.35, zc + 6.9));
    hub(m, dusty);
    let xr = (HUB_R * HUB_R - WING_HALF * WING_HALF).sqrt();
    pod(m, xr, WING_END, zc, (true, false), TEAL, dusty);
    pod(m, -WING_END, -xr, zc, (false, true), TEAL, dusty);

    // --- Холл ---
    // Капсула образца Pn на подставке посередине, вокруг перила.
    let caps = Vec3::new(0.0, fl, zc);
    m.body.lathe(caps, &[(0.0, 0.0), (0.55, 0.0), (0.55, 0.18), (0.32, 0.22), (0.3, 0.3), (0.0, 0.3)], 24, |i| if i == 2 { TEAL } else { [0.70, 0.72, 0.74] });
    let c2 = caps + Vec3::Y * 0.3;
    m.body.lathe(c2, &[(0.0, 0.0), (0.3, 0.0), (0.3, 0.12), (0.22, 0.14), (0.22, 1.1), (0.3, 1.12), (0.3, 1.25), (0.0, 1.27)], 18, |i| if i == 4 { [0.62, 0.64, 0.68] } else { [0.50, 0.52, 0.56] });
    m.glow.lathe(c2 + Vec3::Y * 0.16, &[(0.0, 0.0), (0.19, 0.02), (0.19, 0.9), (0.0, 0.92)], 16, |_| if dusty { [0.25, 0.08, 0.35] } else { [0.72, 0.35, 1.0] });
    let rail: Vec<Vec3> = (0..=32).map(|i| {
        let a = i as f32 / 32.0 * TAU;
        caps + Vec3::new(a.cos() * 1.05, 0.95, a.sin() * 1.05)
    }).collect();
    m.body.rope(&rail, 0.03, [0.78, 0.80, 0.82]);
    for k in 0..8 {
        let a = k as f32 / 8.0 * TAU;
        m.body.tube(caps + Vec3::new(a.cos() * 1.05, 0.0, a.sin() * 1.05), caps + Vec3::new(a.cos() * 1.05, 0.95, a.sin() * 1.05), 0.025, 0.025, 6, [0.78, 0.80, 0.82], None);
    }
    m.body.solid(caps - Vec3::new(1.05, 0.0, 1.05), caps + Vec3::new(1.05, 1.0, 1.05));
    m.lights.push((caps + Vec3::Y * 1.0, Color::srgb(0.75, 0.4, 1.0), if dusty { 0.15 } else { 0.35 }));
    // Ресепшен: дуга стойки справа от входа, над ней на стене табло таблицы Ларбадора.
    for k in 0..4 {
        let a = 0.42 + k as f32 * 0.24;
        let p = Vec3::new(a.cos() * 2.75, fl, zc + a.sin() * 2.75);
        placed_at(m, Transform::from_translation(p).with_rotation(Quat::from_rotation_y(-(a + FRAC_PI_2))), |m| {
            m.body.rbox_ex(Vec3::Y * 0.52, Vec3::new(0.34, 0.52, 0.24), 0.06, |q, _| if (q.y - 0.3).abs() < 0.05 { TEAL } else { [0.86, 0.88, 0.88] }, 0.0, None);
            m.body.rbox_ex(Vec3::new(0.0, 1.06, -0.04), Vec3::new(0.36, 0.03, 0.3), 0.02, |_, _| [0.62, 0.50, 0.38], 0.0, None);
            m.glow.beam(Vec3::new(0.0, 0.25, 0.245), Vec3::new(0.33, 0.012, 0.004), lit([0.30, 0.95, 0.85]));
            m.body.solid(Vec3::new(-0.34, 0.0, -0.3), Vec3::new(0.34, 1.1, 0.24));
        });
    }
    let board_a = 0.78f32;
    placed_at(m, Transform::from_xyz((HUB_R - 0.08) * board_a.cos(), fl + 1.85, zc + (HUB_R - 0.08) * board_a.sin()).with_rotation(Quat::from_rotation_y(PI - board_a)), |m| {
        m.body.rbox_ex(Vec3::ZERO, Vec3::new(0.05, 0.6, 1.0), 0.03, |_, _| [0.16, 0.18, 0.20], 0.0, None);
        let cols = [[0.95, 0.55, 0.25], [0.35, 0.95, 0.55], [0.40, 0.70, 1.0], [0.85, 0.45, 1.0], [0.95, 0.85, 0.35]];
        for row in 0..4 {
            for col in 0..8 {
                if row == 0 && (1..7).contains(&col) {
                    continue;
                }
                let on = dusty && (row * 8 + col) % 3 != 0;
                let c = if on { [0.08, 0.10, 0.11] } else { shade(cols[(col / 2 + row) % cols.len()], 0.8) };
                m.glow.beam(Vec3::new(0.055, 0.36 - row as f32 * 0.24, -0.84 + col as f32 * 0.24), Vec3::new(0.004, 0.09, 0.09), c);
            }
        }
    });
    // Скамейки у входа слева, два цветка в кадках по сторонам двери.
    for a in [2.3f32, 2.7] {
        let p = Vec3::new(a.cos() * 3.5, fl, zc + a.sin() * 3.5);
        placed_at(m, Transform::from_translation(p).with_rotation(Quat::from_rotation_y(-(a + FRAC_PI_2))), |m| {
            m.body.rbox_ex(Vec3::Y * 0.44, Vec3::new(0.55, 0.06, 0.22), 0.05, |_, _| [0.24, 0.46, 0.48], 0.0, None);
            for x in [-0.42, 0.42] {
                m.body.tube(Vec3::new(x, 0.0, 0.0), Vec3::new(x, 0.4, 0.0), 0.035, 0.035, 6, [0.62, 0.64, 0.68], None);
            }
            m.body.solid(Vec3::new(-0.55, 0.0, -0.22), Vec3::new(0.55, 0.5, 0.22));
        });
    }
    for a in [1.2f32, 1.94] {
        let pot = Vec3::new(a.cos() * 3.45, fl, zc + a.sin() * 3.45);
        m.body.lathe(pot, &[(0.0, 0.0), (0.2, 0.0), (0.25, 0.4), (0.22, 0.42), (0.0, 0.38)], 14, |_| [0.86, 0.88, 0.88]);
        for k in 0..8 {
            let b = k as f32 / 8.0 * TAU + a;
            let tip = pot + Vec3::new(b.cos() * 0.38, 0.95 + (k % 3) as f32 * 0.15, b.sin() * 0.38);
            m.body.tube(pot + Vec3::Y * 0.38, tip, 0.035, 0.008, 5, if dusty { [0.50, 0.44, 0.24] } else { [0.26, 0.56, 0.30] }, None);
        }
        m.body.solid(pot - Vec3::new(0.25, 0.0, 0.25), pot + Vec3::new(0.25, 0.45, 0.25));
    }
    // Серверные стойки вдоль северной стены и между ними запертый люк вниз.
    for (k, a) in [-2.2f32, -1.92, -1.22, -0.94].into_iter().enumerate() {
        let p = Vec3::new(a.cos() * 3.5, fl, zc + a.sin() * 3.5);
        placed_at(m, Transform::from_translation(p).with_rotation(Quat::from_rotation_y(PI - a)), |m| rack(m, d, dusty && k % 2 == 1));
    }
    let cable: Vec<Vec3> = (0..=12).map(|i| {
        let a = -2.2 + 1.26 * i as f32 / 12.0;
        Vec3::new(a.cos() * 3.75, fl + 2.55 - 0.25 * (i as f32 / 12.0 * PI).sin(), zc + a.sin() * 3.75)
    }).collect();
    m.body.rope(&cable, 0.05, [0.14, 0.14, 0.15]);
    m.body.rope(&cable.iter().map(|p| *p + Vec3::new(0.0, -0.1, 0.0)).collect::<Vec<_>>(), 0.04, [0.20, 0.42, 0.62]);
    let hz = zc - HUB_R + 0.12;
    m.body.rbox_ex(Vec3::new(0.0, fl + 1.05, hz), Vec3::new(0.6, 1.05, 0.07), 0.05, |p, _| if ((p.x + p.y) * 4.0).fract() < 0.5 && p.y < -0.7 { [0.95, 0.78, 0.12] } else { [0.46, 0.48, 0.52] }, 0.0, None);
    m.body.tube(Vec3::new(0.0, fl + 1.05, hz + 0.07), Vec3::new(0.0, fl + 1.05, hz + 0.14), 0.18, 0.18, 14, [0.66, 0.68, 0.70], Some([0.5, 0.52, 0.55]));
    m.glow.blob(Vec3::new(0.0, fl + 2.35, hz + 0.08), Vec3::splat(0.08), [1.0, 0.12, 0.08], 0.0, 1);
    m.lights.push((Vec3::new(0.0, fl + 2.2, hz + 0.6), Color::srgb(1.0, 0.2, 0.15), 0.25));
    m.lights.push((Vec3::new(0.0, fl + 3.2, zc + 1.5), Color::srgb(0.85, 0.97, 1.0), if dusty { 0.2 } else { 0.5 }));

    // --- Лаборатория (крыло на +x, у варианта 2 на −x) ---
    let lab = Vec3::new(7.3 * f, fl, zc);
    let bench = lab + Vec3::new(-0.3 * f, 0.0, -1.55);
    m.body.rbox_ex(bench + Vec3::Y * 0.9, Vec3::new(2.0, 0.04, 0.4), 0.03, |_, _| [0.86, 0.88, 0.88], 0.0, None);
    m.body.rbox_ex(bench + Vec3::Y * 0.43, Vec3::new(1.95, 0.43, 0.36), 0.05, |p, _| if (p.y - 0.33).abs() < 0.03 { TEAL } else { [0.74, 0.76, 0.78] }, 0.0, None);
    m.body.solid(bench - Vec3::new(2.0, 0.0, 0.4), bench + Vec3::new(2.0, 0.95, 0.4));
    let mic = bench + Vec3::new(-1.2 * f, 0.94, 0.0);
    m.body.lathe(mic, &[(0.0, 0.0), (0.12, 0.0), (0.12, 0.04), (0.0, 0.05)], 12, |_| [0.26, 0.28, 0.32]);
    m.body.tube(mic + Vec3::new(0.0, 0.04, -0.08), mic + Vec3::new(0.0, 0.32, -0.06), 0.03, 0.03, 8, [0.26, 0.28, 0.32], None);
    m.body.tube(mic + Vec3::new(0.0, 0.25, -0.08), mic + Vec3::new(0.0, 0.42, 0.06), 0.04, 0.03, 10, [0.88, 0.89, 0.90], Some([0.12, 0.12, 0.14]));
    for k in 0..6 {
        let p = bench + Vec3::new((-0.2 + k as f32 * 0.1) * f, 0.94, 0.1);
        let tint = [[0.35, 0.95, 0.55], [0.95, 0.75, 0.3], [0.7, 0.4, 1.0]][k % 3];
        m.glow.lathe(p, &[(0.0, 0.0), (0.03, 0.01), (0.03, 0.16), (0.0, 0.16)], 10, |_| shade(tint, if dusty { 0.2 } else { 0.55 }));
    }
    let term = bench + Vec3::new(1.3 * f, 0.94, -0.1);
    m.body.rbox_ex(term + Vec3::Y * 0.3, Vec3::new(0.32, 0.24, 0.05), 0.04, |_, _| [0.24, 0.26, 0.28], 0.0, None);
    m.body.lathe(term, &[(0.0, 0.0), (0.12, 0.0), (0.1, 0.03), (0.03, 0.05), (0.03, 0.08), (0.0, 0.08)], 10, |_| [0.24, 0.26, 0.28]);
    m.glow.beam(term + Vec3::new(0.0, 0.3, 0.056), Vec3::new(0.27, 0.19, 0.004), lit([0.20, 0.75, 0.70]));
    // Вытяжной шкаф и стеллаж с контейнерами у торца.
    let hood = Vec3::new(10.3 * f, fl, zc + 1.15);
    m.body.rbox_ex(hood + Vec3::Y * 0.45, Vec3::new(0.45, 0.45, 0.55), 0.06, |_, _| [0.80, 0.82, 0.82], 0.0, None);
    m.body.rbox_ex(hood + Vec3::Y * 1.75, Vec3::new(0.45, 0.25, 0.55), 0.06, |_, _| [0.80, 0.82, 0.82], 0.0, None);
    for z in [-0.5, 0.5] {
        m.body.tube(hood + Vec3::new(0.0, 0.9, z), hood + Vec3::new(0.0, 1.5, z), 0.03, 0.03, 6, [0.66, 0.68, 0.70], None);
    }
    m.body.solid(hood - Vec3::new(0.45, 0.0, 0.55), hood + Vec3::new(0.45, 2.0, 0.55));
    m.glow.beam(hood + Vec3::new(-0.42 * f, 1.2, 0.0), Vec3::new(0.01, 0.3, 0.45), lit([0.35, 0.70, 0.60]));
    let shelf = Vec3::new(10.4 * f, fl, zc - 0.55);
    m.body.rbox_ex(shelf + Vec3::Y * 1.0, Vec3::new(0.26, 1.0, 0.5), 0.04, |p, _| if p.y.rem_euclid(0.7) < 0.05 { [0.62, 0.64, 0.66] } else { [0.78, 0.80, 0.82] }, 0.0, None);
    for k in 0..4 {
        let p = shelf + Vec3::new(-0.27 * f, 0.35 + (k / 2) as f32 * 0.7, -0.25 + (k % 2) as f32 * 0.5);
        m.body.lathe(p, &[(0.0, 0.0), (0.14, 0.0), (0.14, 0.28), (0.0, 0.3)], 12, |i| if i == 2 { TEAL } else { [0.90, 0.90, 0.88] });
    }
    m.body.solid(shelf - Vec3::new(0.3, 0.0, 0.5), shelf + Vec3::new(0.3, 2.0, 0.5));
    // Стул: у брошенной станции опрокинут.
    let chair = lab + Vec3::new(-f, 0.0, -0.75);
    let chair_tf = if dusty { Transform::from_translation(chair + Vec3::Y * 0.22).with_rotation(Quat::from_rotation_z(1.5) * Quat::from_rotation_y(0.7)) } else { Transform::from_translation(chair).with_rotation(Quat::from_rotation_y(0.3)) };
    m.body.at(chair_tf, |g| {
        g.rbox_ex(Vec3::Y * 0.47, Vec3::new(0.22, 0.04, 0.22), 0.035, |_, _| [0.24, 0.46, 0.48], 0.0, None);
        g.rbox_ex(Vec3::new(0.0, 0.78, 0.2), Vec3::new(0.22, 0.26, 0.035), 0.03, |_, _| [0.24, 0.46, 0.48], 0.0, None);
        g.tube(Vec3::ZERO, Vec3::Y * 0.45, 0.03, 0.03, 6, [0.62, 0.64, 0.68], None);
        g.lathe(Vec3::ZERO, &[(0.0, 0.02), (0.22, 0.0), (0.0, 0.04)], 5, |_| [0.62, 0.64, 0.68]);
    });
    m.lights.push((lab + Vec3::new(0.0, 2.2, 0.0), Color::srgb(0.95, 0.97, 1.0), if dusty { 0.2 } else { 0.5 }));
    m.chests.push((lab + Vec3::new(-1.5 * f, 0.0, 1.55), PI, vec![(Item::Coin, 4), (Item::Glass, 6), (Item::Bottle, 4), (Item::SilicaScale, 3), (Item::GoldIngot, 1), (Item::Pearl, 1)]));

    // --- Жилой модуль ---
    let dorm = Vec3::new(-7.3 * f, fl, zc);
    bunk(m, Vec3::new(-5.0 * f, fl, zc - 1.4), [0.30, 0.45, 0.62]);
    bunk(m, Vec3::new(-9.8 * f, fl, zc - 1.4), [0.62, 0.36, 0.32]);
    for k in 0..3 {
        let p = Vec3::new((-6.7 - k as f32 * 0.7) * f, fl, zc - 1.75);
        let open = dusty && k == 1;
        m.body.rbox_ex(p + Vec3::Y * 0.95, Vec3::new(0.32, 0.95, 0.3), 0.04, |q, _| if (q.y - 0.55).abs() < 0.05 { TEAL } else { [0.66, 0.70, 0.74] }, 0.0, None);
        if !open {
            for j in 0..3 {
                m.body.beam(p + Vec3::new(0.0, 1.55 + j as f32 * 0.06, 0.31), Vec3::new(0.18, 0.01, 0.005), [0.40, 0.42, 0.45]);
            }
        }
    }
    m.body.solid(Vec3::new(-8.45 * f, fl, zc - 2.08).min(Vec3::new(-6.35 * f, fl, zc - 2.08)), Vec3::new(-8.45 * f, fl + 1.9, zc - 1.45).max(Vec3::new(-6.35 * f, fl + 1.9, zc - 1.45)));
    // Круглый стол, два стула, кружка.
    let table = Vec3::new(-6.3 * f, fl, zc + 1.0);
    m.body.lathe(table, &[(0.0, 0.0), (0.3, 0.0), (0.06, 0.08), (0.05, 0.7), (0.55, 0.72), (0.56, 0.76), (0.0, 0.77)], 20, |i| if i >= 4 { [0.70, 0.55, 0.38] } else { [0.62, 0.64, 0.68] });
    m.body.solid(table - Vec3::new(0.56, 0.0, 0.56), table + Vec3::new(0.56, 0.77, 0.56));
    m.body.lathe(table + Vec3::new(0.2, 0.77, 0.1), &[(0.0, 0.0), (0.05, 0.0), (0.05, 0.1), (0.0, 0.1)], 10, |_| [0.92, 0.92, 0.9]);
    for s in [-1.0f32, 1.0] {
        let c = table + Vec3::new(s * 0.85, 0.0, 0.0);
        m.body.lathe(c, &[(0.0, 0.0), (0.2, 0.0), (0.04, 0.05), (0.035, 0.42), (0.2, 0.43), (0.2, 0.48), (0.0, 0.49)], 14, |i| if i >= 4 { [0.24, 0.46, 0.48] } else { [0.62, 0.64, 0.68] });
    }
    // Клетка хомяков: «официально их нет». Колесо и опилки.
    let cage = Vec3::new(-10.1 * f, fl, zc + 1.2);
    m.body.rbox_ex(cage + Vec3::Y * 0.37, Vec3::new(0.5, 0.37, 0.3), 0.05, |_, _| [0.70, 0.55, 0.38], 0.0, None);
    m.body.solid(cage - Vec3::new(0.5, 0.0, 0.3), cage + Vec3::new(0.5, 1.15, 0.3));
    let top = cage + Vec3::Y * 0.75;
    m.body.beam(top + Vec3::Y * 0.02, Vec3::new(0.45, 0.02, 0.26), [0.92, 0.84, 0.58]);
    for k in 0..10 {
        let x = -0.45 + k as f32 * 0.1;
        m.body.tube(top + Vec3::new(x, 0.0, 0.26), top + Vec3::new(x, 0.38, 0.26), 0.006, 0.006, 4, [0.75, 0.76, 0.78], None);
        m.body.tube(top + Vec3::new(x, 0.0, -0.26), top + Vec3::new(x, 0.38, -0.26), 0.006, 0.006, 4, [0.75, 0.76, 0.78], None);
    }
    m.body.rbox_ex(top + Vec3::Y * 0.4, Vec3::new(0.47, 0.02, 0.28), 0.015, |_, _| [0.75, 0.76, 0.78], 0.0, None);
    let wheel: Vec<Vec3> = (0..=16).map(|i| {
        let a = i as f32 / 16.0 * TAU;
        top + Vec3::new(0.22 + a.cos() * 0.13, 0.16 + a.sin() * 0.13, 0.0)
    }).collect();
    m.body.rope(&wheel, 0.012, [0.95, 0.55, 0.2]);
    m.body.blob(top + Vec3::new(-0.2, 0.06, 0.05), Vec3::new(0.06, 0.045, 0.05), [0.92, 0.82, 0.55], 0.1, 3);
    if !dusty {
        m.body.blob(top + Vec3::new(-0.05, 0.06, -0.08), Vec3::new(0.055, 0.042, 0.05), [0.85, 0.75, 0.62], 0.1, 4);
    }
    m.lights.push((dorm + Vec3::new(0.0, 2.2, 0.3), Color::srgb(1.0, 0.85, 0.6), if dusty { 0.2 } else { 0.4 }));
    m.chests.push((Vec3::new(-8.4 * f, fl, zc + 1.55), PI, vec![(Item::Coin, 5), (Item::Bread, 3), (Item::Apple, 4), (Item::WaterBottle, 3), (Item::Torch, 4), (Item::Lamp, 1)]));

    // --- Снаружи ---
    let dz = (HUB_R * HUB_R - DOOR_HALF * DOOR_HALF).sqrt();
    let front = zc + dz;
    // Ступени и козырёк над входом на двух стойках.
    m.body.rbox_ex(Vec3::new(0.0, 0.42, front + 0.45), Vec3::new(1.0, 0.08, 0.45), 0.05, |_, _| [0.70, 0.70, 0.68], 0.0, None);
    m.body.solid(Vec3::new(-1.0, 0.0, front), Vec3::new(1.0, 0.5, front + 0.9));
    m.body.surface(9, 4, false, |u, v| {
        let x = (u - 0.5) * 2.6;
        let out = v * 1.4;
        (Vec3::new(x, DOOR_TOP + 0.5 - out * 0.22 + 0.06 * (1.0 - (2.0 * u - 1.0).powi(2)), front - 0.15 + out), TEAL)
    });
    for x in [-1.2f32, 1.2] {
        m.body.tube(Vec3::new(x, 0.35, front + 1.15), Vec3::new(x, DOOR_TOP + 0.2, front + 1.15), 0.045, 0.045, 8, [0.78, 0.80, 0.82], None);
        m.body.solid(Vec3::new(x - 0.06, 0.35, front + 1.09), Vec3::new(x + 0.06, DOOR_TOP + 0.2, front + 1.21));
    }
    // Вывеска VELORA CENTER над козырьком: бирюзовая табличка со светящимся кольцом.
    let sign = Vec3::new(0.0, base + HUB_WALL - 0.6, zc + HUB_R + 0.06);
    m.body.rbox_ex(sign, Vec3::new(1.35, 0.3, 0.05), 0.06, |_, _| TEAL, 0.0, None);
    let ring: Vec<Vec3> = (0..=16).map(|i| {
        let a = i as f32 / 16.0 * TAU;
        sign + Vec3::new(-0.95 + a.cos() * 0.18, a.sin() * 0.18, 0.06)
    }).collect();
    m.glow.rope(&ring, 0.025, lit([0.55, 1.0, 0.95]));
    for k in 0..7 {
        m.glow.beam(sign + Vec3::new(-0.55 + k as f32 * 0.26, if k % 2 == 0 { 0.08 } else { -0.08 }, 0.06), Vec3::new(0.1, 0.03, 0.01), lit([0.55, 1.0, 0.95]));
    }
    // Иллюминаторы холла по обе стороны от входа.
    for a in [0.85f32, PI - 0.85] {
        let dir = Vec3::new(a.cos(), 0.0, a.sin());
        let c = Vec3::new(0.0, base + 2.0, zc) + dir * HUB_R;
        m.body.tube(c - dir * 0.03, c + dir * 0.08, 0.32, 0.32, 18, [0.62, 0.64, 0.66], None);
        m.glow.tube(c + dir * 0.07, c + dir * 0.09, 0.25, 0.25, 18, [0.06, 0.22, 0.24], Some([0.10, 0.32, 0.34]));
    }
    // Фонари вдоль дорожки ко входу.
    for x in [-2.3f32, 2.3] {
        let p = Vec3::new(x, 0.35, front + 1.9);
        m.body.tube(p, p + Vec3::Y * 2.3, 0.05, 0.04, 8, [0.78, 0.80, 0.82], None);
        m.body.lathe(p + Vec3::Y * 2.3, &[(0.0, 0.0), (0.16, 0.02), (0.2, 0.12), (0.0, 0.16)], 12, |_| [0.78, 0.80, 0.82]);
        m.glow.blob(p + Vec3::Y * 2.22, Vec3::splat(0.11), if dusty { [0.30, 0.28, 0.22] } else { [1.0, 0.92, 0.70] }, 0.0, 2);
        m.body.solid(p - Vec3::new(0.08, 0.0, 0.08), p + Vec3::new(0.08, 2.4, 0.08));
        if !dusty {
            m.lights.push((p + Vec3::Y * 2.1, Color::srgb(1.0, 0.88, 0.65), 0.35));
        }
    }
    // Мачта с антенной на крыле и тарелка на другом.
    let mast = Vec3::new(9.4, base + 3.0, zc - 0.6);
    m.body.tube(mast, mast + Vec3::Y * 5.0, 0.06, 0.035, 8, [0.80, 0.82, 0.84], None);
    for k in 0..4 {
        let y = 1.2 + k as f32 * 1.0;
        m.body.tube(mast + Vec3::new(-0.35, y, 0.0), mast + Vec3::new(0.35, y, 0.0), 0.018, 0.018, 5, [0.80, 0.82, 0.84], None);
    }
    m.glow.blob(mast + Vec3::Y * 5.05, Vec3::splat(0.08), [1.0, 0.1, 0.06], 0.0, 0);
    let dish = Vec3::new(-8.6, base + 3.0, zc + 0.4);
    m.body.tube(dish, dish + Vec3::Y * 0.7, 0.07, 0.07, 8, [0.70, 0.72, 0.74], None);
    m.body.at(Transform::from_translation(dish + Vec3::Y * 0.8).with_rotation(Quat::from_rotation_x(-0.9) * Quat::from_rotation_z(0.35)), |g| {
        let prof: Vec<(f32, f32)> = (0..=6).map(|i| {
            let r = i as f32 / 6.0 * 0.8;
            (r, r * r * 0.45)
        }).collect();
        g.lathe(Vec3::ZERO, &prof, 20, |_| [0.90, 0.91, 0.90]);
        g.tube(Vec3::ZERO, Vec3::Y * 0.5, 0.02, 0.02, 4, [0.70, 0.72, 0.74], None);
        g.blob(Vec3::Y * 0.52, Vec3::splat(0.05), [0.70, 0.72, 0.74], 0.0, 0);
    });
    // Бак на опорах и труба к жилому крылу.
    let tank = Vec3::new(-9.4, 0.35, -8.6);
    for k in 0..4 {
        let a = k as f32 * FRAC_PI_2 + 0.785;
        m.body.tube(tank + Vec3::new(a.cos() * 0.6, 0.0, a.sin() * 0.6), tank + Vec3::new(a.cos() * 0.5, 0.9, a.sin() * 0.5), 0.05, 0.05, 6, [0.70, 0.72, 0.74], None);
    }
    let prof: Vec<(f32, f32)> = (0..=10).map(|i| {
        let t = i as f32 / 10.0;
        let r = if t < 0.1 { 0.75 * (t / 0.1).sqrt() } else if t > 0.9 { 0.75 * ((1.0 - t) / 0.1).sqrt() } else { 0.75 };
        (r, 0.9 + t * 2.4)
    }).collect();
    m.body.lathe(tank, &prof, 20, |k| if k == 5 { TEAL } else if dusty { mix(WHITE_PANEL, DUST, 0.3) } else { WHITE_PANEL });
    m.body.rope(&[tank + Vec3::new(0.3, 1.4, 0.65), Vec3::new(-9.1, 1.0, zc - 2.0), Vec3::new(-9.1, 1.6, zc - 2.3)], 0.07, [0.70, 0.72, 0.74]);
    m.body.solid(tank - Vec3::new(0.8, 0.0, 0.8), tank + Vec3::new(0.8, 3.3, 0.8));
    // Два генератора (жёлтая краска) и кабели к крылу.
    for (k, gen_at) in [Vec3::new(6.4, 0.35, -8.7), Vec3::new(9.2, 0.35, -8.7)].into_iter().enumerate() {
        m.body.rbox_ex(gen_at + Vec3::Y * 0.55, Vec3::new(0.8, 0.55, 0.55), 0.1, |p, n| shade(if (p.y - 0.3).abs() < 0.05 { [0.25, 0.26, 0.28] } else { [0.90, 0.70, 0.24] }, 0.85 + 0.15 * n.y.max(0.0)), 0.0, None);
        for j in 0..6 {
            m.body.rbox_ex(gen_at + Vec3::new(-0.5 + j as f32 * 0.2, 1.12, 0.0), Vec3::new(0.03, 0.06, 0.45), 0.02, |_, _| [0.36, 0.37, 0.40], 0.0, None);
        }
        let to = Vec3::new(gen_at.x, 1.2, zc - 2.3);
        let cable: Vec<Vec3> = (0..=8).map(|i| {
            let t = i as f32 / 8.0;
            gen_at.lerp(to, t) + Vec3::new(0.0, 0.05 + 0.5 * (t * PI).sin() * (1.0 - t), 0.0)
        }).collect();
        m.body.rope(&cable, 0.035, [0.14, 0.14, 0.15]);
        m.body.solid(gen_at - Vec3::new(0.8, 0.0, 0.55), gen_at + Vec3::new(0.8, 1.15, 0.55));
        if !dusty {
            m.glow.blob(gen_at + Vec3::new(0.81, 0.85, 0.0), Vec3::splat(0.04), [0.3, 1.0, 0.4], 0.0, k as u32);
        }
    }
    // Солнечные панели.
    for (i, sp) in [Vec3::new(-6.0, 0.35, -8.8), Vec3::new(-3.2, 0.35, -9.2)].into_iter().enumerate() {
        for x in [-0.9, 0.9] {
            m.body.tube(sp + Vec3::new(x, 0.0, -0.4), sp + Vec3::new(x, 1.4, 0.0), 0.04, 0.04, 6, [0.70, 0.72, 0.74], None);
            m.body.tube(sp + Vec3::new(x, 0.0, 0.5), sp + Vec3::new(x, 0.9, 0.3), 0.04, 0.04, 6, [0.70, 0.72, 0.74], None);
        }
        let tilt = if dusty && i == 1 { 0.35 } else { -0.6 };
        m.body.at(Transform::from_translation(sp + Vec3::Y * 1.15).with_rotation(Quat::from_rotation_x(tilt)), |g| {
            g.rbox_ex(Vec3::ZERO, Vec3::new(1.1, 0.04, 0.7), 0.02, |p, _| if ((p.x * 4.0).fract().abs() < 0.08) || ((p.z * 4.0).fract().abs() < 0.08) { [0.78, 0.80, 0.82] } else { [0.12, 0.20, 0.36] }, 0.0, None);
        });
        m.body.solid(sp - Vec3::new(1.1, 0.0, 0.6), sp + Vec3::new(1.1, 1.6, 0.6));
    }
    // Ящики Velora: белые с полосой.
    for (p, yaw, tilt) in [(Vec3::new(-8.8, 0.35, 0.9), 0.1f32, 0.0f32), (Vec3::new(-8.0, 0.35, 1.7), -0.3, 0.0), (Vec3::new(8.6, 0.35, 1.0), 0.6, if dusty { 1.4 } else { 0.0 })] {
        m.body.at(Transform::from_translation(p).with_rotation(Quat::from_rotation_y(yaw) * Quat::from_rotation_x(tilt)), |g| {
            g.rbox_ex(Vec3::Y * 0.32, Vec3::new(0.42, 0.32, 0.32), 0.07, |q, n| shade(if q.y.abs() < 0.06 { TEAL } else { WHITE_PANEL }, 0.85 + 0.15 * n.y.max(0.0)), 0.0, None);
            g.solid(Vec3::new(-0.42, 0.0, -0.32), Vec3::new(0.42, 0.64, 0.32));
        });
    }
    // Метеостанция.
    let ws = Vec3::new(10.3, 0.35, 2.3);
    m.body.tube(ws, ws + Vec3::Y * 3.0, 0.045, 0.03, 8, [0.84, 0.84, 0.84], None);
    for k in 0..3 {
        let a = k as f32 / 3.0 * TAU;
        let tip = ws + Vec3::new(a.cos() * 0.3, 3.0, a.sin() * 0.3);
        m.body.tube(ws + Vec3::Y * 3.0, tip, 0.012, 0.012, 4, [0.84, 0.84, 0.84], None);
        m.body.blob(tip, Vec3::splat(0.06), [0.88, 0.89, 0.89], 0.0, k);
    }
    m.body.rbox_ex(ws + Vec3::Y * 1.4, Vec3::new(0.15, 0.2, 0.1), 0.04, |_, _| WHITE_PANEL, 0.0, None);
    // Брошенная станция: упавшие панели обшивки у стен.
    if dusty {
        for k in 0..5 {
            let p = Vec3::new(d.range(-10.0, 10.0), 0.38, if k % 2 == 0 { 1.4 + d.range(0.0, 1.5) } else { -7.6 - d.range(0.0, 1.0) });
            m.body.at(Transform::from_translation(p).with_rotation(Quat::from_rotation_y(d.range(0.0, TAU)) * Quat::from_rotation_z(d.range(-0.2, 0.2))), |g| {
                g.rbox_ex(Vec3::Y * 0.03, Vec3::new(0.5, 0.03, 0.35), 0.02, |_, _| mix(WHITE_PANEL, DUST, 0.4), 0.0, None);
            });
        }
    }
}
