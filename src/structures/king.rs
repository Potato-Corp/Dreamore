//! Царь-Древо (Update 6.2): два на мир, на суше вдали от лагеря и друг от друга. Мирное святилище.
//!
//! Из семени, о котором пишет плита в жилом зале крепости (`fort.rs`): у корней стоит плита того же народа.
//! Форма — `plan`: корни, ветви и комья листвы от зерна места. `build` ставит коробки столкновений, плиту и
//! камни (обычная модель постройки), `dress` добавляет дереву свои меши со своими материалами: кора, крона и
//! нити на ветру, сад вокруг (`GARDEN`), светящееся. `breathe` ведёт свечение и лампы: днём мягкое, ночью в полную
//! силу, всё время медленно дышит. Живое: крона ходит волнами (`CROWN_SWAY`), по жилам ствола вверх бегут огоньки
//! (`Sap`), с кроны, кружась, падают листья (`Leaf`), сад приминается под ногами (`WindDriven`, второй список).
//!
//! Святилище — круг `Config::radius` (`assets/config/king_tree.ron`): `heal` лечит (`survival::tick`, у каждого игрока
//! своё здоровье), `peaceful` не пускает враждебных (сейчас это Кевин, с Update 7 — и мобы), `spores` — споры.
//! По сети ничего не идёт: дерево одинаковое от зерна, споры у каждого свои.

use super::StructureRoot;
use super::geo::{Dice, Rgb, mix, shade};
use super::models::Model;
use super::sites::{self, Kind, Site};
use super::sunken::{block, stele, tint};
use crate::nature::models::{Builder, Rng, with_final_aabb};
use crate::nature::{FoliageMaterial, WindDriven, maple};
use crate::player::PlayerCamera;
use crate::sky::{SkyState, linear};
use crate::world::terrain;
use bevy::asset::RenderAssetUsages;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use serde::Deserialize;
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::sync::OnceLock;

/// Высота ствола (дальше одна листва), м.
const TALL: f32 = 48.0;
/// Во столько раз Древо больше первого варианта (34 м): толщины и длины в `plan` записаны для него.
const BIG: f32 = TALL / 34.0;
/// Докуда растёт сад, м: столько же вокруг нельзя копать.
pub const GARDEN: f32 = 38.0;
/// Круг, который проверяют при выборе места (`sites::king_tree`): по нему стоят Древа в уже созданных мирах.
pub const ROOM: f32 = 30.0;
/// Под кроной обычные деревья и камни не растут.
pub const CLEAR: f32 = 29.0;
const ROOTS: usize = 9;
/// Плита с надписью (оси постройки).
const SLAB: Vec2 = Vec2::new(0.0, -13.2);
/// Где полукругом стоят камни-сиденья, м от ствола.
const SEATS: f32 = 17.8;

// ---------- святилище ----------

#[derive(Deserialize, Clone, Debug)]
pub struct Config {
    pub radius: f32,
    pub heal_per_sec: f32,
    pub spores_tree: usize,
    pub spores_near: usize,
}

pub fn config() -> &'static Config {
    static CONFIG: OnceLock<Config> = OnceLock::new();
    CONFIG.get_or_init(|| {
        let path = crate::assets_dir().join("config/king_tree.ron");
        std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|s| ron::from_str(&s).map_err(|e| e.to_string())).unwrap_or_else(|e| {
            warn!("{}: {e}", path.display());
            ron::from_str(include_str!("../../assets/config/king_tree.ron")).expect("встроенный king_tree.ron разбирается")
        })
    })
}

/// Ближайшее Древо не дальше `reach` по земле; под землёй (шахта, крепость) его нет.
fn near(p: Vec3, reach: f32) -> Option<(Site, f32)> {
    let s = sites::nearest(Kind::King, p.xz())?;
    let d = s.pos.distance(p.xz());
    (d < reach && p.y > s.level - 9.0).then_some((s, d))
}

/// Внутри святилища.
pub fn peaceful(p: Vec3) -> bool {
    near(p, config().radius).is_some()
}

/// Здоровья в секунду в точке (0 за кругом).
pub fn heal(p: Vec3) -> f32 {
    if peaceful(p) { config().heal_per_sec } else { 0.0 }
}

/// Насколько близко Древо, для звука: 1 у ствола, 0 за 14 м от границы круга.
pub fn closeness(p: Vec3) -> f32 {
    let r = config().radius + 14.0;
    near(p, r).map_or(0.0, |(_, d)| smooth((r - d) / 26.0))
}

/// Насколько точка в саду: 1 под кроной, к краю сходит на нет. Красит землю и траву (`terrain::node_color`).
pub fn garden_at(x: f32, z: f32) -> f32 {
    if crate::patchworld::active() && !crate::patchworld::mapping() {
        return 0.0;
    }
    sites::nearest_near(Kind::King, Vec2::new(x, z)).map_or(0.0, |s| smooth((GARDEN - s.pos.distance(Vec2::new(x, z))) / 14.0))
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

// ---------- форма ----------

/// Ось ствола: чуть изогнут.
fn axis(y: f32) -> Vec3 {
    let t = (y / TALL).max(0.0);
    Vec3::new((t * 2.6).sin() * 1.3, y, (t * 4.0).sin() * 0.8) * Vec3::new(BIG, 1.0, BIG)
}

/// Радиус ствола без рёбер.
fn girth(y: f32) -> f32 {
    BIG * (0.6 + 3.6 * (1.0 - y / TALL).clamp(0.0, 1.0) + 2.2 * (-y.max(0.0) / (2.2 * BIG)).exp())
}

/// Радиус ствола с рёбрами: пять широких складок уходят в корни и чуть закручены.
fn bole(y: f32, a: f32) -> f32 {
    girth(y) * (1.0 + 0.11 * (-y.max(0.0) / 10.0).exp() * (5.0 * a + y * 0.12).cos() + 0.035 * (9.0 * a - y * 0.22 + 1.0).cos())
}

fn dir(a: f32) -> Vec3 {
    Vec3::new(a.cos(), 0.0, a.sin())
}

/// Земля под точкой относительно площадки.
fn ground(site: &Site, l: Vec2) -> f32 {
    let w = site.to_world(l);
    (terrain::surface_y(w.x, w.y) - site.level).clamp(-8.0, 8.0)
}

/// Линия с толщиной в каждой точке.
type Line = Vec<(Vec3, f32)>;

struct Plan {
    roots: Vec<Line>,
    limbs: Vec<Line>,
    /// Комья листвы: середина и радиус.
    clumps: Vec<(Vec3, f32)>,
}

fn plan(site: &Site) -> Plan {
    let mut d = Dice::new(site.seed ^ 0x0C1A_77EE);
    // Впереди (−z) между корнями свободно: там плита.
    let roots = (0..ROOTS)
        .map(|i| {
            let a = -FRAC_PI_2 + (i as f32 + 0.5) / ROOTS as f32 * TAU + d.range(-0.1, 0.1);
            let (len, wig, turn) = (d.range(10.5, 15.0) * BIG, d.range(0.0, TAU), d.range(0.10, 0.2));
            (0..=14)
                .map(|k| {
                    let t = k as f32 / 14.0;
                    let r = BIG * (1.2 + (0.14 - 1.2) * t.powf(0.8));
                    let p = dir(a + turn * (t * 5.0 + wig).sin() * t) * (3.2 * BIG + (len - 3.2 * BIG) * t);
                    (p + Vec3::Y * (ground(site, p.xz()) + r * 0.3 + 2.3 * BIG * (1.0 - t).powf(2.6) - 0.3 * t * t), r)
                })
                .collect()
        })
        .collect();
    let (mut limbs, mut clumps) = (Vec::new(), Vec::new());
    const MAIN: usize = 12;
    for i in 0..MAIN {
        let f = i as f32 / (MAIN - 1) as f32;
        let a = i as f32 * 2.4 + d.range(-0.2, 0.2);
        let from = BIG * (13.5 + 14.5 * f);
        let (len, rise) = (BIG * d.range(15.0, 18.5) * (1.0 - 0.5 * f), BIG * d.range(4.0, 6.5));
        let at = |t: f32| axis(from) + dir(a + 0.25 * t * t) * len * t + Vec3::Y * rise * t.powf(1.5);
        let r0 = girth(from) * 0.42;
        limbs.push((0..=8).map(|k| (at(k as f32 / 8.0), r0 + (0.2 - r0) * k as f32 / 8.0)).collect::<Line>());
        clumps.push((at(1.0) + Vec3::Y * 0.8, BIG * d.range(4.2, 5.4) * (1.0 - 0.15 * f)));
        clumps.push((at(0.62) + Vec3::Y * 2.6 * BIG, BIG * d.range(3.4, 4.2)));
        for side in [-1.0, 1.0] {
            let b = a + side * d.range(0.7, 1.0);
            let (l2, up, start) = (BIG * d.range(4.5, 6.5), BIG * d.range(1.5, 3.0), at(0.5));
            let twig = |t: f32| start + dir(b) * l2 * t + Vec3::Y * up * t;
            limbs.push((0..=4).map(|k| (twig(k as f32 / 4.0), r0 * 0.5 + (0.12 - r0 * 0.5) * k as f32 / 4.0)).collect());
            clumps.push((twig(1.0) + Vec3::Y * 0.6, BIG * d.range(2.9, 3.9)));
        }
    }
    for i in 0..6 {
        let o = if i == 0 { Vec3::ZERO } else { dir(i as f32 * TAU / 5.0 + 0.4) * BIG * d.range(3.6, 5.0) };
        clumps.push((axis(TALL) + o + Vec3::Y * if i == 0 { 2.2 * BIG } else { d.range(-1.5, 0.4) }, BIG * d.range(4.0, 5.0)));
    }
    Plan { roots, limbs, clumps }
}

/// Столкновения, плита с надписью и камни вокруг неё. Само дерево — `dress`.
pub fn build(m: &mut Model, d: &mut Dice, site: &Site) {
    let p = plan(site);
    // Ствол: ярусы из полос, вместе почти круг.
    for (y0, y1) in [(-1.0f32, 0.9f32), (0.9, 2.2), (2.2, 4.0), (4.0, 7.0), (7.0, 12.0), (12.0, 20.0), (20.0, 32.0), (32.0, TALL)] {
        let mid = (y0 + y1) * 0.5;
        let (c, r) = (axis(mid), girth(mid) * 0.96);
        const N: usize = 9;
        for k in 0..N {
            let z0 = (k as f32 / N as f32 * 2.0 - 1.0) * r;
            let z1 = ((k + 1) as f32 / N as f32 * 2.0 - 1.0) * r;
            let far = z0.abs().max(z1.abs()) * 0.6 + z0.abs().min(z1.abs()) * 0.4;
            let x = (r * r - far * far).max(0.04).sqrt();
            m.body.solids.push((Vec3::new(c.x - x, y0, c.z + z0), Vec3::new(c.x + x, y1, c.z + z1)));
        }
    }
    for line in p.roots.iter().chain(&p.limbs) {
        for w in line.windows(2) {
            for t in [0.0, 0.5] {
                let (c, r) = (w[0].0.lerp(w[1].0, t), w[0].1 + (w[1].1 - w[0].1) * t);
                // Корень стоит на земле, ветка висит в воздухе.
                let low = if c.y < 12.0 { c.y - r - 1.0 } else { c.y - r * 0.8 };
                m.body.solids.push((Vec3::new(c.x - r * 0.75, low, c.z - r * 0.75), Vec3::new(c.x + r * 0.75, c.y + r * 0.85, c.z + r * 0.75)));
            }
        }
    }
    stele(m, d, Vec3::new(SLAB.x, ground(site, SLAB), SLAB.y), PI, 109);
    // Камни полукругом перед плитой: на них сидели.
    for k in 0..7 {
        let a = -FRAC_PI_2 + (k as f32 - 3.0) * 0.24;
        let p = Vec2::from_angle(a) * SEATS + Vec2::new(0.0, d.range(-0.3, 0.3));
        let h = Vec3::new(d.range(0.42, 0.6), d.range(0.2, 0.27), d.range(0.34, 0.46));
        let (c, col) = (Vec3::new(p.x, ground(site, p) + h.y * 0.75, p.y), tint(d));
        m.body.at(Transform::from_translation(c).with_rotation(Quat::from_rotation_y(-a + FRAC_PI_2)), |g| {
            block(g, Vec3::ZERO, h, col);
            g.solid(-h * 0.9, h * 0.9);
        });
    }
}

// ---------- меши ----------

/// Гладкий меш со своей развёрткой и качанием на ветру (`foliage.wesl`: метры, приминание).
#[derive(Default)]
struct Skin {
    pos: Vec<[f32; 3]>,
    nrm: Vec<[f32; 3]>,
    col: Vec<[f32; 4]>,
    uv: Vec<[f32; 2]>,
    sway: Vec<[f32; 2]>,
    idx: Vec<u32>,
}

impl Skin {
    fn vert(&mut self, p: Vec3, n: Vec3, c: Rgb, uv: Vec2, sway: Vec2) {
        self.pos.push(p.to_array());
        self.nrm.push(n.normalize_or(Vec3::Y).to_array());
        self.col.push(linear(c));
        self.uv.push(uv.to_array());
        self.sway.push(sway.to_array());
    }

    /// Сетка `f(k, s)` → (точка, цвет, uv, качание); нормали наружу от `mid(k)`.
    fn grid(&mut self, rows: usize, sides: usize, mid: impl Fn(usize) -> Vec3, f: impl Fn(usize, usize) -> (Vec3, Rgb, Vec2, Vec2)) {
        let base = self.pos.len() as u32;
        for k in 0..rows {
            for s in 0..=sides {
                let (p, c, uv, sway) = f(k, s);
                // По кругу сетка замкнута: соседи через шов.
                let around = f(k, (s + 1) % sides).0 - f(k, (s + sides - 1) % sides).0;
                let along = f((k + 1).min(rows - 1), s).0 - f(k.saturating_sub(1), s).0;
                let n = around.cross(along);
                let n = if n.dot(p - mid(k)) < 0.0 { -n } else { n };
                self.vert(p, n.normalize_or(p - mid(k)), c, uv, sway);
            }
        }
        let w = sides as u32 + 1;
        for k in 0..rows as u32 - 1 {
            for s in 0..sides as u32 {
                let a = base + k * w + s;
                self.idx.extend([a, a + w, a + w + 1, a, a + w + 1, a + 1]);
            }
        }
    }

    /// Гнутая труба по линии.
    fn sweep(&mut self, line: &[(Vec3, f32)], sides: usize, tile: Vec2, col: impl Fn(f32, f32) -> Rgb, sway: impl Fn(f32) -> Vec2) {
        let n = line.len();
        let mut frames = Vec::with_capacity(n);
        let mut u = Vec3::ZERO;
        let mut len = 0.0;
        for k in 0..n {
            let t = (line[(k + 1).min(n - 1)].0 - line[k.saturating_sub(1)].0).normalize_or(Vec3::Y);
            let side = t.any_orthonormal_vector();
            u = if k == 0 { side } else { (u - t * u.dot(t)).normalize_or(side) };
            if k > 0 {
                len += line[k].0.distance(line[k - 1].0);
            }
            frames.push((u, t.cross(u), len));
        }
        self.grid(
            n,
            sides,
            |k| line[k].0,
            |k, s| {
                let a = s as f32 / sides as f32 * TAU;
                let (u, v, l) = frames[k];
                let t = k as f32 / (n - 1) as f32;
                (line[k].0 + (u * a.cos() + v * a.sin()) * line[k].1, col(t, a), Vec2::new(s as f32 / sides as f32 * tile.x, l / tile.y), sway(t))
            },
        );
    }

    /// Тело вращения вокруг Y: профиль (радиус, высота).
    fn lathe(&mut self, c: Vec3, prof: &[(f32, f32)], sides: usize, col: impl Fn(usize) -> Rgb, sway: Vec2) {
        let lo = prof.iter().map(|p| p.1).fold(f32::MAX, f32::min);
        let hi = prof.iter().map(|p| p.1).fold(f32::MIN, f32::max);
        let mid = c + Vec3::Y * (lo + hi) * 0.5;
        self.grid(prof.len(), sides, |_| mid, |k, s| (c + dir(s as f32 / sides as f32 * TAU) * prof[k].0.max(1e-3) + Vec3::Y * prof[k].1, col(k), Vec2::ZERO, sway));
    }

    /// Лента по точкам: половина ширины в каждой, `side` — куда ширина, `n` — куда смотрит.
    fn ribbon(&mut self, pts: &[(Vec3, f32)], side: impl Fn(usize) -> Vec3, n: impl Fn(usize) -> Vec3, col: impl Fn(f32) -> Rgb, sway: impl Fn(f32) -> Vec2) {
        let base = self.pos.len() as u32;
        for (k, (p, w)) in pts.iter().enumerate() {
            let t = k as f32 / (pts.len() - 1) as f32;
            for s in [-1.0, 1.0] {
                self.vert(*p + side(k) * *w * s, n(k), col(t), Vec2::ZERO, sway(t));
            }
        }
        for k in 0..pts.len() as u32 - 1 {
            let a = base + k * 2;
            self.idx.extend([a, a + 1, a + 3, a, a + 3, a + 2]);
        }
    }

    /// Огонёк-капля: верх вытянут, низ круглый.
    fn bead(&mut self, at: Vec3, r: f32, col: Rgb, sway: Vec2) {
        let prof = [(0.0, -1.0), (0.62, -0.78), (0.98, -0.2), (0.82, 0.4), (0.36, 1.1), (0.0, 1.7)].map(|(x, y)| (x * r, y * r));
        self.lathe(at, &prof, 6, |k| shade(col, 1.0 - 0.09 * k as f32), sway);
    }

    fn build(self) -> Mesh {
        with_final_aabb(
            Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
                .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.pos)
                .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.nrm)
                .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.col)
                .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uv)
                .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, self.sway)
                .with_inserted_indices(Indices::U32(self.idx)),
        )
    }
}

const BARK: Rgb = [0.94, 0.82, 0.68];
const BARK_DARK: Rgb = [0.64, 0.51, 0.46];
const MOSS: Rgb = [0.40, 0.58, 0.32];
const LICHEN: Rgb = [0.62, 0.80, 0.74];
const OCHRE: Rgb = [0.92, 0.66, 0.40];
/// Розоватые цветы и листья: третий тон сада.
const ROSE: Rgb = [0.94, 0.52, 0.60];
/// Свечение: золото, персик и редкая бирюза (знаки народа).
const GOLD: Rgb = [1.0, 0.74, 0.36];
const PEACH: Rgb = [1.0, 0.56, 0.40];
const AQUA: Rgb = [0.40, 0.86, 0.72];
/// Насколько качается крона, м.
const CROWN_SWAY: f32 = 0.34;
/// Вторая координата качания кроны: почти ноль, но не ноль — тогда каждая точка качается в своей фазе и по
/// кроне ходят волны (`foliage.wesl`), а не вся она сдвигается куском.
const RIPPLE: f32 = 0.001;

struct Parts {
    bark: Mesh,
    crown: Mesh,
    flora: Mesh,
    glow: Mesh,
}

/// Жила `k` ствола: угол на высоте `y`. По ней светится лента и бегут огоньки (`Sap`).
fn vein(k: usize, y: f32) -> f32 {
    (PI + TAU * k as f32 - y * 0.12) / 5.0 + 0.05 * (y * 0.9 + k as f32).sin()
}

/// Плавный шум 0..1 на стволе: `y` — высота, `a` — угол (без шва), `f` — частота, `k` — сдвиг.
fn patch(y: f32, a: f32, f: f32, k: f32) -> f32 {
    let (x, z) = (a.cos() * 3.0, a.sin() * 3.0);
    let s = (x * f + k).sin() * (z * f * 1.3 - k).cos() + (y * f * 0.8 + x * 0.7 + k * 2.0).sin() + 0.6 * (y * f * 1.9 - z * 1.1 + k).sin();
    (s / 4.4 + 0.5).clamp(0.0, 1.0)
}

/// Наплывы и вмятины коры поверх рёбер, м.
fn lumps(y: f32, a: f32) -> f32 {
    let fade = (y / 2.0).clamp(0.0, 1.0) * ((TALL - y) / 8.0).clamp(0.0, 1.0);
    let knots: f32 = KNOTS.iter().map(|(h, b, r)| {
        let da = (a - b + PI).rem_euclid(TAU) - PI;
        let q = ((y - h) / r).powi(2) + (da * girth(*h) / r).powi(2);
        0.55 * r * (-q).exp()
    }).sum();
    fade * (0.5 * (patch(y, a, 0.9, 4.0) - 0.5) + knots)
}

/// Наросты на стволе: высота, угол, радиус.
const KNOTS: [(f32, f32, f32); 7] = [(5.0, 0.7, 0.9), (8.5, 3.9, 1.2), (12.0, 2.2, 0.8), (14.5, 5.4, 1.1), (19.0, 1.2, 1.0), (23.0, 4.5, 0.9), (28.0, 3.0, 0.8)];

/// Цвет коры: складки темнее, пятна лишайника и охры, у земли и с одной стороны — мох, наросты тёмные.
fn bark_color(y: f32, a: f32, fold: f32) -> Rgb {
    let mut c = mix(BARK_DARK, BARK, 0.25 + 0.75 * fold);
    c = mix(c, OCHRE, 0.55 * smooth(patch(y, a, 0.6, 1.0) * 3.2 - 1.5));
    c = mix(c, LICHEN, 0.75 * smooth(patch(y, a, 1.5, 7.0) * 6.0 - 3.9));
    let side = 0.5 + 0.5 * (a + 0.6).sin();
    let moss = smooth(1.25 - y / 6.0) * (0.45 + 0.4 * (a * 3.0 + 1.0).sin().max(0.0)) + smooth(patch(y, a, 1.1, 2.5) * 4.0 - 2.2) * side * smooth(1.6 - y / 26.0);
    c = mix(c, MOSS, moss.min(0.85));
    shade(c, 1.0 - 0.45 * (lumps(y, a) - 0.12).clamp(0.0, 0.6))
}

fn warm(d: &mut Dice) -> Rgb {
    let k = d.next();
    if k < 0.55 {
        GOLD
    } else if k < 0.86 {
        PEACH
    } else {
        AQUA
    }
}

fn parts(site: &Site) -> Parts {
    let p = plan(site);
    let mut d = Dice::new(site.seed ^ 0x5EED);
    let (mut bark, mut flora, mut glow) = (Skin::default(), Skin::default(), Skin::default());
    // Ствол: у земли мох, в складках темнее.
    const ROWS: usize = 74;
    const SIDES: usize = 96;
    let row = |k: usize| -0.8 + (TALL + 0.8) * (k as f32 / (ROWS - 1) as f32).powf(1.35);
    bark.grid(
        ROWS,
        SIDES,
        |k| axis(row(k)),
        |k, s| {
            let (y, a) = (row(k), s as f32 / SIDES as f32 * TAU);
            let fold = 0.5 + 0.5 * (5.0 * a + y * 0.12).cos();
            (axis(y) + dir(a) * (bole(y, a) + lumps(y, a)), bark_color(y, a, fold), Vec2::new(s as f32 / SIDES as f32 * 10.0, y / 5.2), Vec2::ZERO)
        },
    );
    for line in &p.roots {
        bark.sweep(line, 12, Vec2::new(2.0, 2.4), |t, a| shade(mix(mix(BARK, MOSS, 0.2 + 0.35 * t), LICHEN, 0.5 * smooth((t * 17.0 + a * 2.0).sin() * 2.0 - 0.9)), 0.84 + 0.16 * a.cos()), |_| Vec2::ZERO);
    }
    for line in &p.limbs {
        bark.sweep(line, 9, Vec2::new(2.0, 2.4), |t, a| mix(mix(BARK, BARK_DARK, 0.2 + 0.4 * t), MOSS, 0.45 * a.sin().max(0.0) * (t * 9.0).sin().max(0.0)), |_| Vec2::ZERO);
    }
    // Светящиеся жилы в складках ствола.
    for k in 0..5 {
        let top = BIG * d.range(11.0, 18.0);
        let a = |y: f32| vein(k, y);
        let pts: Line = (0..=44)
            .map(|i| {
                let t = i as f32 / 44.0;
                let y = 0.5 + (top - 0.5) * t;
                (axis(y) + dir(a(y)) * (bole(y, a(y)) + lumps(y, a(y)) + 0.04), 0.15 * (1.0 - t).powf(0.7) * (0.4 + 0.6 * (t * 8.0).min(1.0)) + 0.012)
            })
            .collect();
        glow.ribbon(&pts, |i| dir(a(pts[i].0.y) + FRAC_PI_2), |i| dir(a(pts[i].0.y)), |t| shade(GOLD, 0.8 - 0.45 * t), |_| Vec2::ZERO);
    }
    let crown = crown(&p, &mut d, &mut glow);
    threads(&p, &mut d, &mut flora, &mut glow);
    trunk_life(&p, &mut d, &mut flora, &mut glow);
    garden(site, &p, &mut d, &mut flora, &mut glow);
    meadow(site, &p, &mut d, &mut flora, &mut glow);
    Parts { bark: bark.build(), crown, flora: flora.build(), glow: glow.build() }
}

/// Листва 64×64: мелкие листья внахлёст, у каждого свой тон и тёмный нижний край. `lit` — рисунок свечения: тот же
/// узор, но горит каждый восьмой лист. Бесшовная.
fn leaf_texture(lit: bool) -> Image {
    use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
    const N: i32 = 64;
    let mut d = Dice::new(0x1EAF);
    // Не горящие листья чуть светятся сами: крона мягко сияет вся, а не россыпью точек.
    let base = if lit { 0.13 } else { 0.56 };
    let mut px = vec![[base; 3]; (N * N) as usize];
    // Тон листа: обычный, тёплый, холодный и изредка цветок.
    const TINTS: [[f32; 3]; 6] = [[1.0, 1.0, 1.0], [1.0, 0.93, 0.74], [0.80, 1.0, 0.90], [0.94, 1.0, 0.80], [1.0, 1.0, 1.0], [0.86, 0.96, 1.0]];
    for i in 0..620 {
        let (cx, cy, a) = ((d.next() * N as f32) as i32, (d.next() * N as f32) as i32, d.range(0.0, PI));
        let tone = [0.68, 0.80, 0.90, 1.0][(d.next() * 4.0) as usize % 4];
        for y in -3..=3 {
            for x in -3..=3 {
                let v = Vec2::new(x as f32, y as f32).rotate(Vec2::from_angle(a)) / Vec2::new(3.4, 1.8);
                if v.length() > 1.0 {
                    continue;
                }
                let tint = if lit { [1.0; 3] } else if i % 41 == 7 { [1.25, 1.0, 1.05] } else { TINTS[i % 6] };
                let k = match (lit, i % 8 == 0) {
                    (true, true) => 1.0,
                    (true, false) => 0.20 * tone,
                    _ if y > 0 && v.length() > 0.6 => tone * 0.74,
                    _ => tone,
                };
                px[((cy + y).rem_euclid(N) * N + (cx + x).rem_euclid(N)) as usize] = tint.map(|t| (t * k).min(1.0));
            }
        }
    }
    let data = px.iter().flat_map(|p| { let [r, g, b] = p.map(|k| (k * 255.0) as u8); [r, g, b, 255] }).collect();
    let mut img = Image::new(Extent3d { width: N as u32, height: N as u32, depth_or_array_layers: 1 }, TextureDimension::D2, data, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::default());
    img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor { address_mode_u: ImageAddressMode::Repeat, address_mode_v: ImageAddressMode::Repeat, ..ImageSamplerDescriptor::nearest() });
    img
}

/// Крона: те же гранёные комья, что у клёнов, но крупные; снизу приглушённая бирюза, верх золотистый.
fn crown(p: &Plan, d: &mut Dice, glow: &mut Skin) -> Mesh {
    // Направление наружу, чаще вбок, чем вверх и вниз.
    let around = |rng: &mut Rng| Vec3::new(rng.range(-1.0, 1.0), rng.range(-0.55, 0.8), rng.range(-1.0, 1.0)).normalize_or(Vec3::X);
    let mut b = Builder::default();
    for (at, r) in &p.clumps {
        let mut rng = Rng::new((d.next() * 1e6) as u64 + 3);
        let bumps: Vec<(Vec3, f32)> = (0..10)
            .map(|_| (Vec3::new(rng.range(-1.0, 1.0), rng.range(-0.6, 1.0), rng.range(-1.0, 1.0)).normalize_or(Vec3::Y), rng.range(-0.14, 0.24)))
            .collect();
        // Комья трёх тонов: золотистые, бирюзовые и с розовым цветом.
        let (kind, much) = (d.next(), d.next());
        let (over, k) = if kind < 0.5 { ([0.94, 0.78, 0.42], 0.5 * much) } else if kind < 0.8 { ([0.36, 0.74, 0.66], 0.25 + 0.35 * much) } else { (ROSE, 0.3 + 0.3 * much) };
        let tone = |c: Rgb| mix(c, over, k);
        let (hi, mid, lo) = (tone([0.70, 0.82, 0.46]), tone([0.42, 0.63, 0.42]), shade(tone([0.24, 0.44, 0.38]), 0.9));
        let palette = move |light: f32, _: f32| {
            if light > 0.45 {
                hi
            } else if light > -0.05 {
                mid
            } else {
                lo
            }
        };
        let size = Vec3::new(*r, r * 0.64, *r);
        maple::leaf_ball(&mut b, 4, *at, size, &bumps, &mut rng, palette);
        // Мелкие комья по бокам: край кроны рваный, а не один гладкий шар.
        for _ in 0..7 {
            let (c, k) = (*at + around(&mut rng) * size * 0.92, r * rng.range(0.24, 0.42));
            maple::leaf_ball(&mut b, 1, c, Vec3::new(k, k * 0.75, k), &[], &mut rng, palette);
        }
        // Светлячки-цветы на кроне: ночью она видна издалека.
        for _ in 0..8 {
            glow.bead(*at + around(&mut rng) * size * 1.1, rng.range(0.12, 0.30), warm(d), Vec2::new(CROWN_SWAY, RIPPLE));
        }
    }
    b.planar_uv(1.0 / 8.0);
    b.build_sway(|_, _| [CROWN_SWAY, RIPPLE])
}

/// Нити с огоньками из-под кроны.
fn threads(p: &Plan, d: &mut Dice, flora: &mut Skin, glow: &mut Skin) {
    for _ in 0..210 {
        let (c, r) = p.clumps[(d.next() * p.clumps.len() as f32) as usize % p.clumps.len()];
        let o = dir(d.range(0.0, TAU)) * r * d.range(0.0, 0.75);
        let top = c + o - Vec3::Y * r * 0.3;
        let len = BIG * d.range(4.0, 12.0);
        let len = len.min(top.y - 6.0);
        if len < 2.0 || top.xz().length() < girth(top.y) + 1.6 || top.y > 29.0 * BIG {
            continue;
        }
        let sway = |t: f32| Vec2::new(CROWN_SWAY + 0.5 * t * t, RIPPLE);
        let line: Line = (0..=5).map(|k| (top - Vec3::Y * len * k as f32 / 5.0, 0.03)).collect();
        flora.sweep(&line, 3, Vec2::ONE, |t, _| mix([0.36, 0.52, 0.36], [0.74, 0.72, 0.48], t), sway);
        let col = warm(d);
        for (t, r) in [(0.3, 0.06), (0.52, 0.09), (0.76, 0.12), (1.0, d.range(0.17, 0.27))] {
            glow.bead(top - Vec3::Y * len * t, r, col, sway(t));
        }
        // Листики вдоль нити.
        for k in 1..6 {
            let (t, a) = (k as f32 / 6.5, k as f32 * 2.4);
            let p = top - Vec3::Y * len * t;
            let leaf: Line = (0..=2).map(|i| i as f32 / 2.0).map(|q| (p + dir(a) * 0.34 * q - Vec3::Y * 0.14 * q * q, 0.07 * (q * 2.6 + 0.3).sin().max(0.02))).collect();
            flora.ribbon(&leaf, |_| dir(a + FRAC_PI_2), |_| Vec3::Y, |q| mix([0.36, 0.58, 0.38], [0.66, 0.78, 0.48], q), |_| sway(t));
        }
    }
}

/// Точка на корне: `k` — во сколько раз корень толще, `pad` — запас.
fn on_root(p: &Plan, l: Vec2, k: f32, pad: f32) -> bool {
    p.roots.iter().flatten().any(|(q, r)| q.xz().distance(l) < r * k + pad)
}

/// Случайная точка сада на суше: ближе к дереву гуще.
fn free_spot(site: &Site, p: &Plan, d: &mut Dice, from: f32, to: f32) -> Option<Vec3> {
    let l = Vec2::from_angle(d.range(0.0, TAU)) * (from + (to - from) * d.next().powf(1.3));
    let w = site.to_world(l);
    let y = terrain::surface_y(w.x, w.y);
    // Не на корнях, не в плите и не на камнях-сиденьях перед ней.
    let seat = l.y < -9.0 && (l.length() - SEATS).abs() < 1.1;
    let free = !on_root(p, l, 1.0, 0.15) && l.distance(SLAB) > 1.3 && !seat;
    let dry = y > crate::water::WATER_Y + 0.3 && (y - site.level).abs() < 7.9 && crate::world::brooks::level_at(w.x, w.y).is_none();
    (free && dry).then(|| Vec3::new(l.x, y - site.level, l.y))
}

/// Кора 64×128: крупные пластины внахлёст, между ними тёмные щели, по пластинам — борозды, трещинки и крапины.
/// Бесшовная; цвет пятен (мох, лишайник, охра) — в вершинах.
fn bark_texture() -> Image {
    use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
    const W: i32 = 64;
    const H: i32 = 128;
    let mut d = Dice::new(0xBA4C);
    // Середины пластин, их тон и ширина.
    let cells: Vec<(Vec2, f32, f32)> = (0..34).map(|_| (Vec2::new(d.next() * W as f32, d.next() * H as f32), d.range(0.84, 1.0), d.range(0.8, 1.25))).collect();
    let wrap = |v: f32, n: f32| (v + n * 0.5).rem_euclid(n) - n * 0.5;
    let mut data = Vec::with_capacity((W * H * 4) as usize);
    for y in 0..H {
        for x in 0..W {
            // Пластины вытянуты вверх, края волнистые.
            let q = Vec2::new(x as f32 + 1.5 * (y as f32 / H as f32 * TAU * 5.0).sin(), y as f32 + 1.2 * (x as f32 / W as f32 * TAU * 4.0).sin());
            let (mut a, mut b, mut tone, mut own) = (f32::MAX, f32::MAX, 1.0, 0.0);
            for (k, (c, t, w)) in cells.iter().enumerate() {
                let o = Vec2::new(wrap(q.x - c.x, W as f32) / (6.0 * w), wrap(q.y - c.y, H as f32) / 17.0);
                let r = o.length();
                if r < a {
                    (b, a, tone, own) = (a, r, *t, k as f32);
                } else if r < b {
                    b = r;
                }
            }
            let gap = b - a;
            let n = d.next();
            let groove = (x as f32 * 1.9 + own * 2.0 + (y as f32 * 0.16 + own).sin()).sin();
            let l = if gap < 0.07 {
                0.52
            } else if gap < 0.20 {
                tone * 0.80
            } else {
                // Верх пластины светлее, вдоль неё борозды.
                tone * if groove < -0.72 { 0.78 } else if n < 0.035 { 0.70 } else if n > 0.965 { 1.08 } else { 1.0 }
            };
            let l = l.min(1.0);
            let tint = [1.0, 0.95 + 0.05 * (own * 1.7).sin(), 0.88 + 0.10 * (own * 2.3).sin()];
            data.extend(tint.map(|t| ((l * t) * 255.0) as u8));
            data.push(255);
        }
    }
    let mut img = Image::new(Extent3d { width: W as u32, height: H as u32, depth_or_array_layers: 1 }, TextureDimension::D2, data, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::default());
    img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor { address_mode_u: ImageAddressMode::Repeat, address_mode_v: ImageAddressMode::Repeat, ..ImageSamplerDescriptor::nearest() });
    img
}

/// Жизнь на стволе: плющ вьётся вокруг, полки грибов ступенями, пучки папоротника на наростах.
fn trunk_life(p: &Plan, d: &mut Dice, flora: &mut Skin, glow: &mut Skin) {
    let skin = |y: f32, a: f32, up: f32| axis(y) + dir(a) * (bole(y, a) + lumps(y, a) + up);
    for k in 0..7 {
        let (a0, top, turn) = (k as f32 * 0.9 + d.range(0.0, 0.4), BIG * d.range(7.0, 17.0), d.range(0.07, 0.16) * if k % 2 == 0 { 1.0 } else { -1.0 });
        let a = |y: f32| a0 + turn * y + 0.22 * (y * 0.7 + k as f32).sin();
        let n = (top * 1.6) as usize;
        let line: Line = (0..=n).map(|i| i as f32 / n as f32).map(|t| (skin(0.3 + top * t, a(0.3 + top * t), 0.03), 0.075 * (1.0 - 0.75 * t))).collect();
        flora.sweep(&line, 5, Vec2::ONE, |t, _| mix([0.34, 0.30, 0.20], [0.40, 0.52, 0.30], t), |_| Vec2::ZERO);
        for i in 0..n * 5 {
            let y = 0.4 + top * (i as f32 + d.next()) / (n * 5) as f32;
            let b = a(y) + d.range(-0.34, 0.34) / girth(y) * 2.0;
            let (o, u) = (skin(y, b, 0.05), dir(b));
            let side = dir(b + FRAC_PI_2) * if d.next() < 0.5 { 1.0 } else { -1.0 };
            let (len, tone) = (d.range(0.18, 0.38), d.next());
            let leaf: Line = (0..=3).map(|q| q as f32 / 3.0).map(|q| (o + (side * 0.6 - Vec3::Y * 0.55 + u * 0.35).normalize() * len * q, len * 0.36 * (q * 2.5 + 0.45).sin().max(0.03))).collect();
            let across = (side + Vec3::Y).normalize();
            flora.ribbon(&leaf, |_| across, |_| u + Vec3::Y * 0.6, |q| mix(mix([0.16, 0.40, 0.28], [0.36, 0.60, 0.30], tone), [0.74, 0.80, 0.46], 0.4 * q), |q| Vec2::new(0.05 * q, 0.0));
            if i % 17 == 5 {
                glow.bead(o + u * 0.08, 0.055, GOLD, Vec2::ZERO);
            }
        }
    }
    // Полки грибов: три-пять штук лесенкой.
    for _ in 0..16 {
        let (y0, a0) = (d.range(1.6, 15.0), d.range(0.0, TAU));
        let col = mix([0.84, 0.52, 0.34], [0.94, 0.78, 0.52], d.next());
        for k in 0..3 + (d.next() * 3.0) as usize {
            let (y, a, r) = (y0 + k as f32 * 0.42, a0 + d.range(-0.12, 0.12), d.range(0.28, 0.62));
            let c = skin(y, a, 0.02);
            let cap = [(1.0, -0.06), (1.02, 0.04), (0.8, 0.16), (0.4, 0.24), (0.0, 0.26)].map(|(x, q)| (x * r, q * r * 1.2));
            flora.lathe(c, &cap, 14, |k| shade(col, 0.78 + 0.07 * k as f32), Vec2::ZERO);
            glow.lathe(c, &[(0.25, -0.03), (0.94, -0.08)].map(|(x, q)| (x * r, q * r)), 14, |_| PEACH, Vec2::ZERO);
        }
    }
    for (y, a, r) in KNOTS {
        frond(flora, d, skin(y + r * 0.6, a, 0.0), 1.1 + r * 0.5, 7, 0.0);
    }
    // На верхней стороне корней — мелкий папоротник.
    for root in &p.roots {
        let (q, r) = root[3 + (d.next() * 5.0) as usize % 5];
        frond(flora, d, q + Vec3::Y * r * 0.85, 0.8, 6, 0.6);
    }
}

/// Папоротник: `n` вай дугой наружу, по бокам каждой — листочки к кончику мельче. `soft` — насколько приминается.
fn frond(flora: &mut Skin, d: &mut Dice, at: Vec3, len: f32, n: usize, soft: f32) {
    let a0 = d.range(0.0, TAU);
    for k in 0..n {
        let a = a0 + (k as f32 + d.range(-0.2, 0.2)) / n as f32 * TAU;
        let (l, up) = (len * d.range(0.75, 1.1), d.range(0.55, 0.9));
        let pt = |t: f32| at + dir(a) * l * t * 0.95 + Vec3::Y * l * up * (t * 2.1).sin() * 0.62;
        let sway = move |t: f32| Vec2::new(0.10 * t * t * l, if soft > 0.0 { (soft * l * t).max(0.002) } else { RIPPLE });
        let spine: Line = (0..=6).map(|i| i as f32 / 6.0).map(|t| (pt(t), 0.018 * (1.0 - 0.7 * t))).collect();
        flora.ribbon(&spine, |_| dir(a + FRAC_PI_2), |_| Vec3::Y, |t| mix([0.28, 0.36, 0.20], [0.52, 0.66, 0.36], t), sway);
        for i in 1..=9 {
            let t = i as f32 / 9.5;
            let w = l * 0.30 * (1.0 - t).powf(0.7) * (t * 5.0).min(1.0);
            for s in [-1.0f32, 1.0] {
                let out = dir(a + s * 1.15);
                let leaf: Line = (0..=2).map(|q| q as f32 / 2.0).map(|q| (pt(t) + out * w * q - Vec3::Y * w * 0.25 * q * q, 0.045 * l.min(1.4) * (1.0 - 0.9 * q))).collect();
                flora.ribbon(&leaf, |_| dir(a), |_| Vec3::Y, |q| mix([0.20, 0.44, 0.30], [0.56, 0.74, 0.40], 0.6 * t + 0.4 * q), |_| sway(t));
            }
        }
    }
}

/// Цветущая часть сада: папоротники, высокие лилии с горящими тычинками, кусты с ягодами, россыпи звёздчатых цветов.
fn meadow(site: &Site, p: &Plan, d: &mut Dice, flora: &mut Skin, glow: &mut Skin) {
    for _ in 0..70 {
        let Some(at) = free_spot(site, p, d, 10.0, GARDEN - 3.0) else { continue };
        let len = d.range(0.7, 1.5);
        frond(flora, d, at, len, 8, 1.0);
    }
    // Лилии: стебель, шесть отогнутых лепестков, из середины светятся тычинки.
    for _ in 0..80 {
        let Some(at) = free_spot(site, p, d, 10.5, GARDEN - 2.0) else { continue };
        let (h, a, col) = (d.range(0.6, 1.35), d.range(0.0, TAU), [ROSE, [0.96, 0.90, 0.74], [0.60, 0.72, 0.96], PEACH][(d.next() * 4.0) as usize % 4]);
        let lean = dir(a) * 0.14 * h;
        let sway = |t: f32| Vec2::new(0.12 * t * t * h, (t * h * 1.15).max(0.002));
        let stem: Line = (0..=5).map(|k| k as f32 / 5.0).map(|t| (at + Vec3::Y * (h * t - 0.04) + lean * t * t, 0.022 - 0.008 * t)).collect();
        flora.sweep(&stem, 5, Vec2::ONE, |t, _| mix([0.22, 0.40, 0.26], [0.50, 0.64, 0.36], t), sway);
        let tip = stem[5].0;
        let r = 0.13 + 0.10 * h;
        for k in 0..6 {
            let b = a + k as f32 * TAU / 6.0;
            let petal: Line = (0..=4).map(|q| q as f32 / 4.0).map(|q| (tip + dir(b) * r * (0.12 + q * 1.05) + Vec3::Y * r * (1.5 * q * (1.0 - 0.75 * q)), r * 0.34 * (q * 2.7 + 0.25).sin().max(0.04))).collect();
            flora.ribbon(&petal, |_| dir(b + FRAC_PI_2), |_| Vec3::Y, |q| mix(shade(col, 0.82), mix(col, [1.0, 0.97, 0.90], 0.5), q), |_| sway(1.0));
        }
        for k in 0..3 {
            glow.bead(tip + dir(a + k as f32 * 2.1) * r * 0.2 + Vec3::Y * r * 0.62, r * 0.13, GOLD, sway(1.0));
        }
        for k in 0..2 {
            let b = a + 1.0 + k as f32 * PI;
            let leaf: Line = (0..=4).map(|i| i as f32 / 4.0).map(|t| (at + dir(b) * h * 0.4 * t + Vec3::Y * h * 0.45 * (t * 2.2).sin(), 0.05 * (t * 2.8 + 0.25).sin().max(0.04))).collect();
            flora.ribbon(&leaf, |_| dir(b + FRAC_PI_2), |_| Vec3::Y, |t| mix([0.20, 0.42, 0.28], [0.48, 0.66, 0.38], t), |t| sway(t * 0.6));
        }
    }
    // Кусты: комок листьев-лепестков, в нём ягоды-огоньки.
    for _ in 0..34 {
        let Some(at) = free_spot(site, p, d, 12.0, GARDEN - 3.0) else { continue };
        let (r, tone, berry) = (d.range(0.45, 0.85), d.next(), warm(d));
        for k in 0..64 {
            let (a, b) = (k as f32 * 2.4, (1.0 - (k as f32 + 0.5) / 64.0 * 1.05).clamp(-1.0, 1.0).asin());
            let n = dir(a) * b.cos() + Vec3::Y * b.sin();
            let c = at + Vec3::Y * r * 0.62 + n * Vec3::new(r, r * 0.78, r) * d.range(0.82, 1.05);
            let side = n.cross(Vec3::Y).normalize_or(Vec3::X);
            let down = (n * 0.8 - Vec3::Y * 0.5).normalize();
            let sway = Vec2::new(0.05, ((c.y - at.y) * 0.9).max(0.002));
            let leaf: Line = (0..=2).map(|q| q as f32 / 2.0).map(|q| (c + down * r * 0.36 * (q - 0.3), r * 0.17 * (q * 2.5 + 0.4).sin().max(0.04))).collect();
            let col = mix(mix([0.22, 0.46, 0.32], [0.46, 0.60, 0.30], tone), [0.80, 0.84, 0.50], 0.25 + 0.25 * n.y);
            flora.ribbon(&leaf, |_| side, |_| n, |q| shade(col, 0.82 + 0.18 * q), |_| sway);
            if k % 9 == 4 {
                glow.bead(c + n * r * 0.12, r * 0.075, berry, sway);
            }
        }
    }
    // Россыпи: низкие цветы-звёзды семейками одного цвета.
    for _ in 0..70 {
        let Some(mid) = free_spot(site, p, d, 10.0, GARDEN) else { continue };
        let col = [ROSE, [0.98, 0.96, 0.88], [0.66, 0.60, 0.96], [1.0, 0.82, 0.42]][(d.next() * 4.0) as usize % 4];
        for _ in 0..9 {
            let l = mid.xz() + Vec2::from_angle(d.range(0.0, TAU)) * d.range(0.1, 1.1);
            if on_root(p, l, 1.0, 0.1) || l.distance(SLAB) < 1.3 {
                continue;
            }
            let at = Vec3::new(l.x, ground(site, l), l.y);
            let (h, r, a) = (d.range(0.12, 0.34), d.range(0.06, 0.11), d.range(0.0, TAU));
            let sway = |t: f32| Vec2::new(0.04 * t, (t * h * 1.2).max(0.002));
            flora.ribbon(&[(at - Vec3::Y * 0.03, 0.012), (at + Vec3::Y * h, 0.008)], |_| dir(a), |_| Vec3::Y, |_| [0.34, 0.52, 0.30], sway);
            for k in 0..5 {
                let b = a + k as f32 * TAU / 5.0;
                flora.ribbon(&[(at + Vec3::Y * h, r * 0.16), (at + dir(b) * r * 0.6 + Vec3::Y * (h + r * 0.25), r * 0.36), (at + dir(b) * r * 1.15 + Vec3::Y * (h + r * 0.2), r * 0.05)], |_| dir(b + FRAC_PI_2), |_| Vec3::Y, |q| shade(col, 0.86 + 0.14 * q), |_| sway(1.0));
            }
            glow.bead(at + Vec3::Y * (h + r * 0.2), r * 0.17, GOLD, sway(1.0));
        }
    }
}

/// Сад: трава завитками, фонарики на дугах, спирали папоротника, грибы у корней.
fn garden(site: &Site, p: &Plan, d: &mut Dice, flora: &mut Skin, glow: &mut Skin) {
    let spot = |d: &mut Dice, from: f32, to: f32| free_spot(site, p, d, from, to);
    // Трава: лезвия выгибаются наружу и закручиваются кончиком.
    for _ in 0..1150 {
        let Some(at) = spot(d, 9.6, GARDEN) else { continue };
        let tall = d.range(0.45, 1.1);
        let lit = d.next() < 0.4;
        for k in 0..6 {
            let a = d.range(0.0, TAU);
            let (h, out) = (tall * d.range(0.7, 1.1), d.range(0.25, 0.6));
            let pts: Line = (0..=5)
                .map(|k| {
                    let t = k as f32 / 5.0;
                    (at + dir(a) * (0.05 + out * h * t * t * 1.2) + Vec3::Y * (h * (t * 2.3).sin() - 0.05), 0.034 * (1.0 - t * 0.85))
                })
                .collect();
            let sway = |t: f32| Vec2::new(0.13 * t * t, (t * h * 1.3).max(0.002));
            flora.ribbon(&pts, |_| dir(a + FRAC_PI_2), |_| Vec3::Y + dir(a) * 0.3, |t| mix([0.16, 0.36, 0.34], [0.62, 0.76, 0.50], t), sway);
            if lit && k < 2 {
                glow.bead(pts[5].0, 0.034, GOLD, sway(1.0));
            }
        }
    }
    // Фонарики: дуга стебля, на конце висит колокольчик.
    for _ in 0..78 {
        let Some(at) = spot(d, 10.5, GARDEN - 4.0) else { continue };
        let (a, h) = (d.range(0.0, TAU), d.range(0.8, 1.7));
        let line: Line = (0..=9)
            .map(|k| {
                let t = k as f32 / 9.0;
                (at + dir(a) * h * 0.25 * (1.0 - (t * 2.4).cos()) + Vec3::Y * (h * (t * 2.0).sin() - 0.05), 0.032 - 0.017 * t)
            })
            .collect();
        let sway = |t: f32| Vec2::new(0.14 * t * t, (h * t).max(0.002));
        flora.sweep(&line, 6, Vec2::ONE, |t, _| mix([0.24, 0.40, 0.32], [0.60, 0.66, 0.42], t), sway);
        let (tip, r, col) = (line[9].0, 0.10 + 0.05 * h, warm(d));
        // Чашечка снаружи обычная, внутри горит капля.
        let cup = [(1.15, -1.5), (0.95, -1.1), (0.86, -0.5), (0.5, 0.05), (0.0, 0.2)].map(|(x, y)| (x * r, y * r));
        flora.lathe(tip, &cup, 10, |k| mix(shade(col, 0.95), [0.44, 0.50, 0.34], k as f32 / 4.0), sway(1.0));
        glow.bead(tip - Vec3::Y * r * 1.25, r * 0.62, col, sway(1.0));
        for k in 0..3 {
            let b = a + k as f32 * TAU / 3.0 + 0.5;
            let leaf: Line = (0..=4).map(|i| i as f32 / 4.0).map(|t| (at + dir(b) * h * 0.35 * t + Vec3::Y * h * 0.2 * (t * 2.6).sin(), 0.075 * (t * 2.8 + 0.25).sin().max(0.05))).collect();
            flora.ribbon(&leaf, |_| dir(b + FRAC_PI_2), |_| Vec3::Y, |t| mix([0.20, 0.40, 0.33], [0.46, 0.62, 0.40], t), |t| Vec2::new(0.03 * t, (0.4 * h * t).max(0.002)));
        }
    }
    // Спирали: молодой папоротник, в середине завитка искра.
    for _ in 0..70 {
        let Some(at) = spot(d, 10.0, GARDEN - 6.0) else { continue };
        for _ in 0..2 {
            let (a, h) = (d.range(0.0, TAU), d.range(0.5, 1.15));
            let r = h * 0.2;
            let mut line: Line = (0..5).map(|k| k as f32 / 5.0).map(|t| (at + Vec3::Y * (h * t - 0.05) + dir(a) * h * 0.12 * t * t, 0.034 - 0.008 * t)).collect();
            let c = at + Vec3::Y * h + dir(a) * (h * 0.12 + r);
            for k in 0..=14 {
                let t = k as f32 / 14.0;
                let (rr, b) = (r * (1.0 - 0.8 * t), PI - t * 8.5);
                line.push((c + dir(a) * rr * b.cos() + Vec3::Y * rr * b.sin(), 0.026 - 0.012 * t));
            }
            let sway = |t: f32| Vec2::new(0.08 * t, (h * t).max(0.002));
            flora.sweep(&line, 6, Vec2::ONE, |t, _| mix([0.22, 0.42, 0.34], [0.70, 0.72, 0.46], t), sway);
            glow.bead(line[line.len() - 1].0, r * 0.22, GOLD, sway(1.0));
        }
    }
    // Грибы: семейками у корней; светится исподняя сторона и крапинки.
    for k in 0..90 {
        let root = &p.roots[k % ROOTS];
        let i = 3 + (d.next() * 11.0) as usize % 11;
        let (q, r) = root[i];
        let across = (root[i].0 - root[i - 1].0).xz().normalize_or(Vec2::X).perp() * if d.next() < 0.5 { 1.0 } else { -1.0 };
        for _ in 0..4 {
            let l = q.xz() + across * (r + d.range(0.08, 0.5)) + Vec2::new(d.range(-0.4, 0.4), d.range(-0.4, 0.4));
            if on_root(p, l, 0.9, 0.0) {
                continue;
            }
            let at = Vec3::new(l.x, ground(site, l) - 0.03, l.y);
            let grow = if d.next() < 0.08 { 2.6 } else { 1.0 };
            let (h, r) = (grow * d.range(0.12, 0.42), grow * d.range(0.07, 0.17));
            flora.sweep(&[(at, r * 0.3), (at + Vec3::Y * h * 0.5, r * 0.2), (at + Vec3::Y * h, r * 0.22)], 7, Vec2::ONE, |_, _| [0.86, 0.80, 0.68], |_| Vec2::ZERO);
            let c = at + Vec3::Y * h;
            let cap = [(1.0, -0.12), (1.02, 0.08), (0.82, 0.45), (0.45, 0.7), (0.0, 0.8)].map(|(x, y)| (x * r, y * r));
            let col = mix([0.70, 0.40, 0.30], [0.80, 0.60, 0.38], d.next());
            flora.lathe(c, &cap, 10, |k| shade(col, 0.8 + 0.06 * k as f32), Vec2::ZERO);
            glow.lathe(c, &[(0.2, -0.02), (0.96, -0.13)].map(|(x, y)| (x * r, y * r)), 10, |_| GOLD, Vec2::ZERO);
            for _ in 0..3 {
                let (a, t) = (d.range(0.0, TAU), d.range(0.35, 0.8));
                glow.bead(c + dir(a) * r * t + Vec3::Y * r * (0.82 - 0.6 * t * t), r * 0.1, GOLD, Vec2::ZERO);
            }
        }
    }
}

// ---------- игра ----------

/// Готовые меши: зерно мира и номер места, меши.
type Ready = ((u32, u32), [Handle<Mesh>; 4]);

#[derive(Resource)]
pub struct Look {
    bark: Handle<StandardMaterial>,
    crown: Handle<FoliageMaterial>,
    flora: Handle<FoliageMaterial>,
    glow: Handle<FoliageMaterial>,
    spores: [Handle<StandardMaterial>; 2],
    /// Дерево строится один раз.
    cache: Option<Ready>,
    /// Ступень ночи, с которой покрашены материалы.
    night: i32,
}

/// Лампа Древа: сила ночью и сдвиг дыхания.
#[derive(Component)]
pub struct Lamp {
    night: f32,
    phase: f32,
}

#[derive(Component)]
pub struct Spore(usize);

/// Огонёк, бегущий по жиле ствола вверх.
#[derive(Component)]
pub struct Sap(usize);
const SAP: usize = 40;

/// Лист, который, кружась, падает с кроны.
#[derive(Component)]
pub struct Leaf(usize);
const LEAVES: usize = 70;

/// Лист: ромб с загнутыми краями, длина 1.
fn leaf_mesh() -> Mesh {
    let mut s = Skin::default();
    let pts: Line = (0..=6).map(|k| k as f32 / 6.0).map(|t| (Vec3::new(0.0, 0.16 * (t * PI).sin(), t - 0.5), 0.26 * (t * PI).sin().max(0.0).powf(0.8) + 0.01)).collect();
    s.ribbon(&pts, |_| Vec3::X, |_| Vec3::Y, |t| shade([1.0, 1.0, 1.0], 0.8 + 0.2 * t), |_| Vec2::ZERO);
    s.build()
}

pub fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut std: ResMut<Assets<StandardMaterial>>,
    mut leafy: ResMut<Assets<FoliageMaterial>>,
    mut wind: ResMut<WindDriven>,
) {
    let rough = StandardMaterial { perceptual_roughness: 0.95, reflectance: 0.05, ..default() };
    let bark = std.add(StandardMaterial { base_color_texture: Some(images.add(bark_texture())), cull_mode: None, ..rough.clone() });
    let crown = leafy.add(crate::nature::foliage(StandardMaterial {
        base_color_texture: Some(images.add(leaf_texture(false))),
        emissive_texture: Some(images.add(leaf_texture(true))),
        ..rough.clone()
    }));
    // Ленты травы видны с обеих сторон, нормаль у обеих вверх (как у обычной травы).
    let flora = leafy.add(crate::nature::foliage(StandardMaterial { cull_mode: None, ..rough }));
    let glow = leafy.add(crate::nature::foliage(StandardMaterial { unlit: true, cull_mode: None, ..default() }));
    wind.0.push(crown.clone());
    // Сад приминается под ногами вместе со своими огоньками.
    wind.1.extend([flora.clone(), glow.clone()]);
    let spore = || StandardMaterial { unlit: true, alpha_mode: AlphaMode::Blend, ..default() };
    let spores = [std.add(spore()), std.add(spore())];
    if let Ok(ball) = Sphere::new(1.0).mesh().ico(1) {
        let ball = meshes.add(ball);
        for i in 0..SAP {
            commands.spawn((Sap(i), Mesh3d(ball.clone()), MeshMaterial3d(spores[usize::from(i % 5 == 4)].clone()), Transform::from_scale(Vec3::ZERO), Visibility::Hidden, NotShadowCaster));
        }
        let c = config();
        for i in 0..c.spores_tree + c.spores_near {
            commands.spawn((Spore(i), Mesh3d(ball.clone()), MeshMaterial3d(spores[usize::from(i % 4 == 3)].clone()), Transform::from_scale(Vec3::ZERO), Visibility::Hidden, NotShadowCaster));
        }
    }
    let leaf = meshes.add(leaf_mesh());
    let leaves = [[0.80, 0.84, 0.46], [0.96, 0.78, 0.42], ROSE].map(|c| std.add(StandardMaterial { base_color: Color::srgb(c[0], c[1], c[2]), cull_mode: None, double_sided: true, perceptual_roughness: 0.9, reflectance: 0.05, emissive: LinearRgba::rgb(c[0] * 0.10, c[1] * 0.08, c[2] * 0.05), ..default() }));
    for i in 0..LEAVES {
        commands.spawn((Leaf(i), Mesh3d(leaf.clone()), MeshMaterial3d(leaves[i % 3].clone()), Transform::from_scale(Vec3::ZERO), Visibility::Hidden, NotShadowCaster));
    }
    commands.insert_resource(Look { bark, crown, flora, glow, spores, cache: None, night: -1 });
}

/// Поставленному Древу — его меши и лампы.
pub fn dress(mut commands: Commands, look: Option<ResMut<Look>>, mut meshes: ResMut<Assets<Mesh>>, roots: Query<(Entity, &StructureRoot, &Transform), Added<StructureRoot>>) {
    let Some(mut look) = look else { return };
    for (e, root, tf) in &roots {
        if root.0 != Kind::King {
            continue;
        }
        let Some(site) = sites::nearest(Kind::King, tf.translation.xz()) else { continue };
        let key = (terrain::world_seed(), site.id);
        if look.cache.as_ref().is_none_or(|c| c.0 != key) {
            let p = parts(&site);
            look.cache = Some((key, [p.bark, p.crown, p.flora, p.glow].map(|m| meshes.add(m))));
        }
        let Some((_, [bark, crown, flora, glow])) = &look.cache else { continue };
        commands.entity(e).with_children(|c| {
            c.spawn((Mesh3d(bark.clone()), MeshMaterial3d(look.bark.clone())));
            c.spawn((Mesh3d(crown.clone()), MeshMaterial3d(look.crown.clone())));
            c.spawn((Mesh3d(flora.clone()), MeshMaterial3d(look.flora.clone()), NotShadowCaster));
            c.spawn((Mesh3d(glow.clone()), MeshMaterial3d(look.glow.clone()), NotShadowCaster));
            let mut lamp = |at: Vec3, night: f32, range: f32, color: Color| {
                c.spawn((PointLight { color, intensity: 0.0, range, shadow_maps_enabled: false, ..default() }, Transform::from_translation(at), Lamp { night, phase: at.x }));
            };
            // Под кроной — тёплый свет на всё вокруг, у корней — мягче и ниже.
            for k in 0..3 {
                let a = k as f32 * TAU / 3.0 + 0.5;
                lamp(dir(a) * 17.0 + Vec3::Y * 15.0, 5_400_000.0, 64.0, Color::srgb(1.0, 0.78, 0.50));
                lamp(dir(a + 1.0) * 12.4 + Vec3::Y * 2.4, 260_000.0, 22.0, Color::srgb(1.0, 0.64, 0.40));
            }
            // Над кроной: издалека видно всё дерево, а не только низ.
            lamp(Vec3::new(8.0, 64.0, 6.0), 3_000_000.0, 62.0, Color::srgb(1.0, 0.80, 0.50));
        });
    }
}

/// Какая доля ночного свечения остаётся днём.
const DAY_GLOW: f32 = 0.30;

/// Ночь 0..1: разгорается в сумерках.
fn night(sky: &SkyState) -> f32 {
    smooth((0.75 - sky.day) / 0.6)
}

/// День и ночь: свечение и лампы. Материалы меняются ступенями, днём и ночью их не трогаем.
pub fn breathe(
    time: Res<Time>,
    sky: Res<SkyState>,
    look: Option<ResMut<Look>>,
    mut std: ResMut<Assets<StandardMaterial>>,
    mut leafy: ResMut<Assets<FoliageMaterial>>,
    mut lamps: Query<(&Lamp, &mut PointLight)>,
) {
    let Some(mut look) = look else { return };
    let n = night(&sky);
    for (l, mut p) in &mut lamps {
        // Дышит едва заметно.
        let k = 0.88 + 0.12 * (time.elapsed_secs() * 0.5 + l.phase).sin();
        p.intensity = l.night * (DAY_GLOW + (1.0 - DAY_GLOW) * n) * k;
    }
    // Свечение дышит: у материалов это мелкие ступени, 8 раз в секунду, и только пока Древо рядом.
    let calm = if lamps.is_empty() { 0.0 } else { (time.elapsed_secs() * 0.55).sin() };
    let beat = if lamps.is_empty() { 0 } else { (time.elapsed_secs() * 8.0) as i32 };
    let step = (n * 48.0).round() as i32 * 100_000 + beat.rem_euclid(100_000);
    if step == look.night {
        return;
    }
    look.night = step;
    let soft = DAY_GLOW + (1.0 - DAY_GLOW) * n;
    if let Some(mut m) = leafy.get_mut(&look.glow) {
        // Днём тоже чуть за порогом bloom: мягкий ореол у огоньков и жил.
        let k = (1.9 + 1.5 * n) * (1.0 + 0.16 * calm);
        m.base.base_color = Color::linear_rgb(k, k, k);
    }
    if let Some(mut m) = leafy.get_mut(&look.crown) {
        m.base.emissive = LinearRgba::rgb(1.15, 0.64, 0.20) * soft * (1.0 + 0.22 * calm);
    }
    if let Some(mut m) = leafy.get_mut(&look.flora) {
        m.base.emissive = LinearRgba::rgb(0.016, 0.020, 0.011) * soft;
    }
    for (h, c) in look.spores.iter().zip([LinearRgba::rgb(1.0, 0.56, 0.16), LinearRgba::rgb(0.36, 1.0, 0.66)]) {
        if let Some(mut m) = std.get_mut(h) {
            m.base_color = (c * (0.95 + 0.9 * n)).with_alpha(0.6 + 0.35 * n).into();
        }
    }
}

fn hash(i: usize, k: f32) -> f32 {
    ((i as f32 * 12.9898 + k * 78.233).sin() * 43758.547).fract().abs()
}

/// Спора у ствола (оси постройки): медленно всплывает по спирали, у земли и наверху тает.
fn float(i: usize, t: f32, radius: f32) -> (Vec3, f32) {
    let h = |k: f32| hash(i, k);
    let life = (h(1.0) + t * (0.007 + 0.011 * h(2.0))).fract();
    let y = 0.3 + 17.0 * life;
    let a = h(3.0) * TAU + t * (0.012 + 0.03 * h(4.0)) + 0.25 * (t * 0.13 + h(5.0) * TAU).sin();
    let near = girth(y) * 1.16 + 0.5;
    let r = near + (radius - 5.0 - near) * h(6.0).powf(1.7) + 0.3 * (1.0 + (t * 0.21 + h(7.0) * TAU).sin());
    (axis(y) + dir(a) * r, (life * PI).sin().max(0.0).sqrt())
}

/// Спора рядом с игроком: коробка вокруг глаз, у края размер сходит к нулю (как `motes`).
/// Отдаёт точку, высоту над землёй и долю размера.
fn drift(i: usize, t: f32, eye: Vec3) -> (Vec2, f32, f32) {
    const REACH: f32 = 8.0;
    let h = |k: f32| hash(i, k + 20.0);
    let w = |k: f32| (t * (0.15 + 0.25 * h(k)) + h(k + 1.0) * TAU).sin() * 0.6;
    let wrap = |v: f32| (v + REACH).rem_euclid(2.0 * REACH) - REACH;
    let x = wrap(h(1.0) * 2.0 * REACH + t * 0.08 + w(2.0) - eye.x);
    let z = wrap(h(4.0) * 2.0 * REACH + t * 0.05 + w(5.0) - eye.z);
    let up = 0.4 + 3.0 * (0.5 + 0.5 * (t * 0.07 * (0.6 + h(9.0)) + h(10.0) * TAU).sin());
    (eye.xz() + Vec2::new(x, z), up, 1.0 - (x.hypot(z) / REACH).powi(3).min(1.0))
}

pub fn spores(
    time: Res<Time>,
    settings: Res<crate::save::Settings>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    mut shown: Local<bool>,
    mut q: Query<(&Spore, &mut Transform, &mut Visibility)>,
) {
    /// Дальше этого спор не видно, м.
    const FAR: f32 = 110.0;
    let Ok(cam) = camera.single() else { return };
    let eye = cam.translation();
    let cfg = config();
    let Some((site, dist)) = near(eye, FAR) else {
        if std::mem::take(&mut *shown) {
            q.iter_mut().for_each(|(_, _, mut v)| *v = Visibility::Hidden);
        }
        return;
    };
    *shown = true;
    // На «низком» свете спор втрое меньше.
    let thin = if crate::light_fx::quality(Some(&settings)) > crate::light_fx::Quality::Low { 1 } else { 3 };
    let inside = smooth((cfg.radius - dist) / 6.0);
    let t = time.elapsed_secs();
    for (s, mut tf, mut vis) in &mut q {
        let (at, mut k) = if s.0 < cfg.spores_tree {
            let (l, k) = float(s.0, t, cfg.radius);
            (site.origin() + site.rot() * l, k)
        } else if inside > 0.0 {
            let (p, up, k) = drift(s.0, t, eye);
            (Vec3::new(p.x, terrain::surface_y(p.x, p.y) + up, p.y), k * inside)
        } else {
            (eye, 0.0)
        };
        if !s.0.is_multiple_of(thin) {
            k = 0.0;
        }
        let far = at.distance(eye);
        // У самых глаз была бы клякса, вдали — не мельче пикселя картинки.
        k *= ((far - 1.2) / 1.8).clamp(0.0, 1.0) * smooth((FAR - far) / 30.0);
        vis.set_if_neq(if k > 0.02 { Visibility::Visible } else { Visibility::Hidden });
        if k > 0.02 {
            let r = 0.028 + 0.022 * hash(s.0, 15.0);
            *tf = Transform::from_translation(at).with_scale(Vec3::splat(r * k * (far / 5.0).clamp(1.0, 5.0)));
        }
    }
}

/// Лист `i` в момент `t` (оси постройки): точка, доля размера, поворот. Падает с кроны по спирали, качаясь.
fn fall(i: usize, t: f32) -> (Vec3, f32, Quat) {
    let h = |k: f32| hash(i, k + 40.0);
    let secs = 13.0 + 9.0 * h(1.0);
    let turn = t / secs + h(2.0);
    let (n, life) = (turn.floor(), turn.fract());
    // Каждый раз — с нового места.
    let g = |k: f32| hash(i, k + 60.0 + n.rem_euclid(97.0));
    let a = g(1.0) * TAU + 1.3 * life;
    let r = girth(0.0) + 1.5 + 22.0 * g(2.0).sqrt();
    let swing = (t * (1.1 + 0.5 * h(3.0)) + h(4.0) * TAU).sin();
    let p = dir(a) * (r + 0.9 * swing) + Vec3::Y * 31.0 * (1.0 - life);
    let rot = Quat::from_euler(EulerRot::YXZ, t * (0.7 + h(5.0)) + h(6.0) * TAU, 0.75 * swing, 0.6 * (t * 1.7 + h(7.0) * 6.0).sin());
    (p, (life * 14.0).min((1.0 - life) * 18.0).clamp(0.0, 1.0), rot)
}

/// Огонёк `i` на жиле: точка и доля размера.
fn climb(i: usize, t: f32) -> (Vec3, f32) {
    let h = |k: f32| hash(i, k + 80.0);
    let life = (h(1.0) + t * (0.045 + 0.03 * h(2.0))).fract();
    let y = 0.6 + 21.0 * life;
    let a = vein(i % 5, y);
    (axis(y) + dir(a) * (bole(y, a) + lumps(y, a) + 0.07), (life * PI).sin().max(0.0).sqrt())
}

/// Листья и огоньки жил: рядом с Древом, дальше `FAR` их нет.
#[allow(clippy::type_complexity)]
pub fn alive(
    time: Res<Time>,
    settings: Res<crate::save::Settings>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    mut shown: Local<bool>,
    mut sap: Query<(&Sap, &mut Transform, &mut Visibility), Without<Leaf>>,
    mut leaves: Query<(&Leaf, &mut Transform, &mut Visibility), Without<Sap>>,
) {
    const FAR: f32 = 120.0;
    let Ok(cam) = camera.single() else { return };
    let eye = cam.translation();
    let Some((site, _)) = near(eye, FAR) else {
        if std::mem::take(&mut *shown) {
            sap.iter_mut().for_each(|(_, _, mut v)| *v = Visibility::Hidden);
            leaves.iter_mut().for_each(|(_, _, mut v)| *v = Visibility::Hidden);
        }
        return;
    };
    *shown = true;
    let thin = if crate::light_fx::quality(Some(&settings)) > crate::light_fx::Quality::Low { 1 } else { 3 };
    let t = time.elapsed_secs();
    let (origin, rot) = (site.origin(), site.rot());
    for (s, mut tf, mut vis) in &mut sap {
        let (l, k) = climb(s.0, t);
        let at = origin + rot * l;
        let k = if s.0.is_multiple_of(thin) { k } else { 0.0 };
        vis.set_if_neq(if k > 0.02 { Visibility::Visible } else { Visibility::Hidden });
        if k > 0.02 {
            *tf = Transform::from_translation(at).with_scale(Vec3::splat(0.085 * k * (at.distance(eye) / 16.0).clamp(1.0, 4.0)));
        }
    }
    for (s, mut tf, mut vis) in &mut leaves {
        let (l, k, spin) = fall(s.0, t);
        let at = origin + rot * l;
        let far = at.distance(eye);
        let low = terrain::surface_y(at.x, at.z) + 0.05;
        let k = if s.0.is_multiple_of(thin) && at.y > low { k * ((far - 0.7) / 0.8).clamp(0.0, 1.0) } else { 0.0 };
        vis.set_if_neq(if k > 0.02 { Visibility::Visible } else { Visibility::Hidden });
        if k > 0.02 {
            *tf = Transform::from_translation(at).with_rotation(rot * spin).with_scale(Vec3::splat((0.20 + 0.12 * hash(s.0, 90.0)) * k * (far / 14.0).clamp(1.0, 3.0)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::mesh::VertexAttributeValues;

    #[test]
    fn two_king_trees_grow_on_dry_land_in_every_world() {
        for seed in [0u32, 12345, 1545077405, 2591837953, 77, 424242] {
            let _seed = terrain::lock_seed(seed);
            let all = sites::all();
            let kings: Vec<&Site> = all.iter().filter(|s| s.kind == Kind::King).collect();
            if crate::patchworld::active() {
                continue;
            }
            assert_eq!(kings.len(), 2, "зерно {seed}");
            assert!(kings[0].pos.distance(kings[1].pos) > 300.0, "зерно {seed}: рядом");
            for s in kings {
                println!("зерно {seed}: {} уровень {}", s.pos, s.level);
                assert!(s.pos.length() > 250.0 && s.level > crate::water::WATER_Y + 1.5);
                for o in all.iter().filter(|o| o.id != s.id) {
                    assert!(o.pos.distance(s.pos) > ROOM, "{:?} в саду", o.kind);
                }
            }
        }
    }

    /// Лечит только внутри круга, под землёй — нет.
    #[test]
    fn sanctuary_ends_at_its_border() {
        let _seed = terrain::lock_seed(12345);
        let s = sites::all().into_iter().find(|s| s.kind == Kind::King).expect("Древо есть");
        let r = config().radius;
        let at = |d: f32, y: f32| Vec3::new(s.pos.x + d, s.level + y, s.pos.y);
        assert!(heal(at(r - 0.5, 1.0)) > 0.0 && peaceful(at(8.0, 1.0)));
        assert_eq!(heal(at(r + 0.5, 1.0)), 0.0);
        assert_eq!(heal(at(5.0, -30.0)), 0.0);
        assert!(closeness(at(8.0, 1.0)) > 0.9 && closeness(at(r + 20.0, 1.0)) == 0.0);
    }

    #[test]
    fn tree_meshes_are_finite_and_not_too_heavy() {
        let _seed = terrain::lock_seed(12345);
        let s = sites::all().into_iter().find(|s| s.kind == Kind::King).expect("Древо есть");
        let finite = |m: &Mesh| [Mesh::ATTRIBUTE_POSITION, Mesh::ATTRIBUTE_NORMAL].into_iter().all(|a| matches!(m.attribute(a), Some(VertexAttributeValues::Float32x3(v)) if v.iter().flatten().all(|x| x.is_finite())));
        assert!(finite(&leaf_mesh()), "лист: NaN");
        // И у Древа из Test World со своим зерном.
        let test = parts(&Site { seed: 0x9A7C, ..s });
        assert!([&test.bark, &test.crown, &test.flora, &test.glow].into_iter().all(finite), "Test World: NaN");
        let p = parts(&s);
        for (name, m, most) in [("кора", &p.bark, 24_000), ("крона", &p.crown, 190_000), ("сад", &p.flora, 290_000), ("свет", &p.glow, 200_000)] {
            for a in [Mesh::ATTRIBUTE_POSITION, Mesh::ATTRIBUTE_NORMAL] {
                let Some(VertexAttributeValues::Float32x3(v)) = m.attribute(a) else { panic!("{name}") };
                assert!(v.iter().flatten().all(|x| x.is_finite()), "{name}: NaN");
            }
            println!("{name}: {} вершин", m.count_vertices());
            assert!((500..most).contains(&m.count_vertices()), "{name}: {}", m.count_vertices());
        }
    }

    /// Споры плывут плавно и не залетают в ствол; перескок — только пока споры не видно.
    #[test]
    fn spores_drift_without_jumps() {
        for i in 0..150 {
            let mut last: Option<(Vec3, f32)> = None;
            for f in 0..4000 {
                let (p, k) = float(i, f as f32 / 20.0, config().radius);
                assert!((p - axis(p.y)).xz().length() > girth(p.y), "{i}: в стволе");
                if let Some((q, kq)) = last {
                    assert!(p.distance(q) < 0.15 || (k < 0.1 && kq < 0.1), "{i}: {q} -> {p}");
                }
                last = Some((p, k));
            }
        }
    }

    /// Тело не проходит сквозь ствол ни с одной стороны.
    #[test]
    fn trunk_stops_the_body() {
        use super::super::collide;
        let site = Site { id: 9300, kind: Kind::King, pos: Vec2::ZERO, turn: 0, level: 0.0, span: 0.0, seed: 5 };
        let mut m = Model::default();
        build(&mut m, &mut Dice::new(3), &site);
        let boxes = std::mem::take(&mut m.body.solids);
        assert!(boxes.iter().all(|b| b.0.is_finite() && b.1.is_finite()));
        let up = Vec3::Y * 300.0;
        collide::register(9300, boxes.into_iter().map(|(a, b)| (a + up, b + up)).collect());
        for k in 0..24 {
            let mut p = dir(k as f32 / 24.0 * TAU) * 26.0 + up + Vec3::Y * 3.0;
            for _ in 0..400 {
                let back = Vec3::new(p.x, 0.0, p.z).normalize_or_zero() * 0.1;
                p = collide::step(p, p - back, 0.3, 1.8, false).pos.with_y(303.0);
            }
            assert!(p.xz().length() > 4.0, "угол {k}: прошёл до {p}");
        }
    }

    /// Листья летят сверху вниз мимо ствола, огоньки не отрываются от коры.
    #[test]
    fn leaves_fall_and_lights_climb() {
        for i in 0..LEAVES {
            for f in 0..600 {
                let (p, k, q) = fall(i, f as f32 * 0.1);
                assert!(p.is_finite() && q.is_normalized() && (0.0..=1.0).contains(&k) && p.xz().length() > 5.0);
                let (a, b) = (fall(i, f as f32 * 0.1).0, fall(i, f as f32 * 0.1 + 0.02).0);
                assert!(b.y < a.y || k < 0.1, "{i}: лист летит вверх");
            }
        }
        for i in 0..SAP {
            let (p, _) = climb(i, 3.0);
            let off = (p - axis(p.y)).xz().length();
            assert!(off > girth(p.y) * 0.8 && off < girth(p.y) * 1.5 + 0.7, "{i}: {off}");
        }
    }
}
