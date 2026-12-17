//! Силуэты инструментов по материалу (правки 2026-12-17: «они сами должны выглядеть по-другому»).
//! Одна таблица на модель в руке (`build`) и на иконку (`inventory::icons::tool_art`).
//!
//! Плоскость инструмента: `x` — вперёд от рукояти (у меча и лопаты — вбок), `y` — вдоль рукояти, в клетках.
//! Свои формы только у дерева и трёх верхних материалов (`own_shape`), у остальных — железная, перекрашенная.
//!
//! Характер: дерево — затёсанный сук на верёвке, танзанит — раздвоенные клыки, бенитоит — треугольники,
//! пейнит — друза осколков.

use super::{GOLD, GOLD_DARK, STEEL_DARK, STEEL_EDGE, WICKER, WICKER_DARK, WOOD, WOOD_DARK, handle, iv, steel_at, wrap};
use crate::hands::geo::Rgb;
use crate::hands::voxel::Vox;
use crate::inventory::Item;
use crate::inventory::mods::Material;
use bevy::prelude::*;
use std::f32::consts::TAU;

/// Кусок головы: многоугольник, полутолщина в клетках, тон. Следующий кусок ложится поверх.
#[derive(Clone)]
pub struct Part {
    pts: Vec<Vec2>,
    thick: i32,
    tone: Tone,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tone {
    /// Сталь (потом цвет материала): 0 — тёмная, 1 — светлая.
    Steel(f32),
    /// Тёмная оправа: гарда.
    Mount,
    /// Вырез.
    Hole,
}

#[derive(Default)]
struct Shape(Vec<Part>);

impl Shape {
    fn add(&mut self, thick: i32, tone: f32, pts: &[(f32, f32)]) {
        self.0.push(Part { pts: pts.iter().map(|p| Vec2::new(p.0, p.1)).collect(), thick, tone: Tone::Steel(tone) });
    }

    /// Кусок и его отражение по `x`.
    fn both(&mut self, thick: i32, tone: f32, pts: &[(f32, f32)]) {
        self.add(thick, tone, pts);
        let back: Vec<(f32, f32)> = pts.iter().map(|p| (-p.0, p.1)).collect();
        self.add(thick, tone, &back);
    }

    fn rect(&mut self, thick: i32, tone: f32, (x0, x1): (f32, f32), (y0, y1): (f32, f32)) {
        self.add(thick, tone, &[(x0, y0), (x1, y0), (x1, y1), (x0, y1)]);
    }

    fn hole(&mut self, pts: &[(f32, f32)]) {
        self.add(1, 0.0, pts);
        if let Some(p) = self.0.last_mut() {
            p.tone = Tone::Hole;
        }
    }

    /// Гарда меча: половина профиля, вторая — отражение.
    fn guard(&mut self, pts: &[(f32, f32)]) {
        self.both(1, 0.0, pts);
        let n = self.0.len();
        for p in &mut self.0[n - 2..] {
            p.tone = Tone::Mount;
        }
    }

    /// Кристалл-призма из точки `at` под углом `deg` (0 — вперёд, 90 — вверх).
    fn crystal(&mut self, at: (f32, f32), deg: f32, len: f32, w: f32, tone: f32) {
        let d = Vec2::from_angle(deg.to_radians());
        let n = d.perp();
        let p = |l: f32, s: f32| {
            let q = Vec2::new(at.0, at.1) + d * l + n * s;
            (q.x, q.y)
        };
        self.add(2, tone, &[p(0.0, -w * 0.7), p(len * 0.72, -w), p(len, 0.0), p(len * 0.78, w), p(0.0, w * 0.7)]);
        // Светлая грань по длине.
        self.add(2, (tone + 0.35).min(1.0), &[p(0.0, 0.1), p(len * 0.94, 0.1), p(len * 0.76, w * 0.75), p(0.0, w * 0.5)]);
    }

    /// Полоса вдоль кривой: `at(t)` — середина, `w(t)` — полуширина.
    fn band(&mut self, thick: i32, tone: f32, at: impl Fn(f32) -> Vec2, w: impl Fn(f32) -> f32) {
        const N: usize = 14;
        let side = |i: usize, s: f32| {
            let t = i as f32 / N as f32;
            let d = (at((t + 0.02).min(1.0)) - at((t - 0.02).max(0.0))).normalize_or(Vec2::X);
            at(t) + d.perp() * w(t) * s
        };
        let pts = (0..=N).map(|i| side(i, 1.0)).chain((0..=N).rev().map(|i| side(i, -1.0))).collect();
        self.0.push(Part { pts, thick, tone: Tone::Steel(tone) });
    }
}

fn inside(pts: &[Vec2], p: Vec2) -> bool {
    let mut c = false;
    for i in 0..pts.len() {
        let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            c = !c;
        }
    }
    c
}

/// Что в точке головы: тон и полутолщина.
pub fn sample(parts: &[Part], p: Vec2) -> Option<(Tone, i32)> {
    parts.iter().rev().find(|q| inside(&q.pts, p)).map(|q| (q.tone, q.thick)).filter(|t| t.0 != Tone::Hole)
}

/// Углы всех кусков (для размера).
pub fn corners(parts: &[Part]) -> impl Iterator<Item = Vec2> + '_ {
    parts.iter().flat_map(|p| p.pts.iter().copied())
}

/// Цвет точки: кромка (спереди и снизу, у меча и лопаты — по бокам и на конце) светлая, остальное по тону.
pub fn color(parts: &[Part], item: Item, p: Vec2, step: f32, tone: Tone) -> Rgb {
    let Tone::Steel(t) = tone else {
        return if p.x.abs() > 4.5 { GOLD_DARK } else { GOLD };
    };
    let empty = |d: Vec2| sample(parts, p + d * step).is_none();
    let out = Vec2::X * if p.x < 0.0 { -1.0 } else { 1.0 };
    let tip = if matches!(item, Item::Sword | Item::Shovel) { Vec2::Y } else { Vec2::NEG_Y };
    if empty(out) || empty(tip) { STEEL_EDGE } else { steel_at(t) }
}

/// У кого своя форма: дерево и три верхних материала (пользователь 2026-12-17). Остальные — железная модель
/// и картинка, перекрашенные под материал.
pub fn own_shape(m: Material) -> bool {
    matches!(m, Material::Wood | Material::Tanzanite | Material::Benitoite | Material::Painite)
}

/// Голова инструмента из материала; `None` — прежняя железная форма.
pub fn head(item: Item, m: Material) -> Option<Vec<Part>> {
    if !own_shape(m) {
        return None;
    }
    let mut s = Shape::default();
    match item {
        Item::Pickaxe => pickaxe(&mut s, m),
        Item::Axe => axe(&mut s, m),
        Item::Hammer => hammer(&mut s, m),
        Item::Scythe => scythe(&mut s, m),
        Item::Sword => sword(&mut s, m),
        Item::Shovel => shovel(&mut s, m),
        _ => return None,
    }
    Some(s.0)
}

fn pickaxe(s: &mut Shape, m: Material) {
    match m {
        // Один толстый сук, заточенный спереди; сзади тупой обрубок.
        Material::Wood => {
            s.add(2, 0.35, &[(-7.0, 18.5), (-7.5, 22.0), (-5.0, 23.5), (4.0, 24.0), (10.0, 21.0), (14.0, 15.0), (8.0, 17.5), (2.0, 18.5)]);
            s.add(2, 0.75, &[(5.0, 23.0), (10.0, 20.5), (14.0, 15.0), (8.5, 18.8)]);
        }
        // Длинный клык и короткий под ним.
        Material::Tanzanite => {
            s.both(1, 0.4, &[(0.0, 19.5), (0.0, 25.5), (6.0, 25.0), (11.0, 21.5), (14.5, 14.5), (14.5, 8.0), (11.5, 14.0), (7.0, 18.5)]);
            s.both(1, 0.7, &[(0.0, 20.0), (4.5, 18.0), (7.5, 14.0), (7.5, 8.5), (5.0, 12.5), (0.0, 15.0)]);
        }
        // Два треугольных клина и третий сверху.
        Material::Benitoite => {
            s.both(2, 0.35, &[(0.0, 14.0), (0.0, 27.0), (15.0, 18.0)]);
            s.both(2, 0.85, &[(1.0, 18.0), (1.0, 23.5), (8.0, 19.0)]);
            s.add(1, 0.6, &[(-4.5, 26.0), (4.5, 26.0), (0.0, 34.0)]);
        }
        // Друза: по три осколка в каждую сторону.
        _ => {
            for (a, l, w, t) in [(48.0, 9.0, 1.7, 0.3), (14.0, 12.0, 2.0, 0.5), (-22.0, 15.0, 2.5, 0.35)] {
                s.crystal((1.0, 20.5), a, l, w, t);
                s.crystal((-1.0, 20.5), 180.0 - a, l, w, t);
            }
        }
    }
}

fn axe(s: &mut Shape, m: Material) {
    match m {
        // Расщеплённый чурбак: тупой клин.
        Material::Wood => {
            s.add(2, 0.35, &[(-5.0, 17.5), (-5.0, 22.5), (2.0, 23.0), (9.0, 26.0), (10.5, 20.0), (9.0, 14.5), (2.0, 17.0)]);
            s.add(2, 0.75, &[(6.0, 24.0), (9.0, 26.0), (10.5, 20.0), (9.0, 14.5), (6.5, 16.0)]);
        }
        // Бердыш: длинная борода, рог вверх и клык сзади.
        Material::Tanzanite => {
            s.add(1, 0.4, &[(0.0, 17.0), (0.0, 23.0), (5.0, 23.5), (8.0, 27.0), (9.0, 33.0), (12.5, 27.0), (13.5, 20.0), (12.0, 12.0), (8.0, 5.0), (8.0, 11.0), (5.0, 16.0)]);
            s.add(1, 0.75, &[(6.0, 22.0), (9.5, 26.5), (11.0, 20.0), (9.0, 12.0), (7.5, 16.0)]);
            s.add(1, 0.5, &[(0.0, 18.0), (0.0, 22.5), (-6.0, 22.0), (-10.5, 16.0), (-5.0, 18.5)]);
        }
        // Треугольник остриём к рукояти, внутри вырез.
        Material::Benitoite => {
            s.add(2, 0.35, &[(-2.0, 20.0), (13.0, 31.0), (13.0, 9.0)]);
            s.hole(&[(5.0, 20.0), (9.5, 23.5), (9.5, 16.5)]);
            s.add(1, 0.7, &[(0.0, 20.0), (-9.0, 25.0), (-9.0, 15.0)]);
        }
        // Веер осколков.
        _ => {
            for (a, l, w, t) in [(62.0, 11.0, 2.0, 0.3), (-62.0, 12.0, 2.0, 0.35), (32.0, 13.0, 2.4, 0.45), (-32.0, 14.0, 2.4, 0.3), (0.0, 13.5, 2.6, 0.5), (180.0, 7.0, 1.8, 0.4)] {
                s.crystal((0.0, 20.0), a, l, w, t);
            }
        }
    }
}

fn hammer(s: &mut Shape, m: Material) {
    match m {
        // Толстый чурбак-киянка.
        Material::Wood => {
            s.add(4, 0.35, &[(-9.0, 18.0), (-9.0, 26.0), (-7.0, 28.0), (7.0, 28.0), (9.0, 26.0), (9.0, 18.0), (7.0, 16.0), (-7.0, 16.0)]);
            s.both(4, 0.8, &[(7.0, 16.0), (7.0, 28.0), (9.0, 26.0), (9.0, 18.0)]);
        }
        // Клевец: широкий боёк и длинный клюв назад.
        Material::Tanzanite => {
            s.add(3, 0.4, &[(-2.0, 17.5), (-2.0, 25.5), (5.0, 25.5), (6.0, 29.0), (10.0, 29.0), (10.0, 14.0), (6.0, 14.0), (5.0, 17.5)]);
            s.add(2, 0.6, &[(-1.0, 18.0), (-1.0, 26.0), (-7.0, 25.0), (-12.0, 19.5), (-14.5, 11.0), (-8.5, 18.0)]);
        }
        // Песочные часы: два треугольника.
        Material::Benitoite => {
            s.both(3, 0.35, &[(-1.0, 21.5), (11.0, 30.0), (11.0, 13.0)]);
            s.both(3, 0.85, &[(4.5, 21.5), (9.0, 24.5), (9.0, 18.5)]);
        }
        // Спереди боёк, сзади друза.
        _ => {
            for (a, l, w, t) in [(140.0, 11.0, 2.2, 0.3), (220.0, 11.0, 2.2, 0.3), (180.0, 14.0, 2.8, 0.45)] {
                s.crystal((-1.0, 21.5), a, l, w, t);
            }
            s.add(4, 0.4, &[(-2.0, 17.0), (-2.0, 26.0), (6.0, 28.0), (9.0, 25.0), (9.0, 18.0), (6.0, 15.0)]);
            s.add(4, 0.8, &[(0.0, 22.0), (0.0, 25.0), (6.0, 26.5), (7.5, 24.0)]);
        }
    }
}

/// Дуга полотна косы: от рукояти вперёд и вниз.
fn arc(len: f32, drop: f32) -> impl Fn(f32) -> Vec2 {
    move |t| Vec2::new(len * t, 22.5 - drop * t * t)
}

fn scythe(s: &mut Shape, m: Material) {
    match m {
        // Гнутая ветка с зубьями, как грабли.
        Material::Wood => {
            s.band(1, 0.35, arc(19.0, 5.0), |t| 1.8 - 0.6 * t);
            for i in 0..5 {
                let x = 4.0 + i as f32 * 3.4;
                let y = 22.0 - 5.0 * (x / 19.0) * (x / 19.0);
                s.add(1, 0.7, &[(x - 1.1, y), (x + 1.1, y), (x + 0.8, y - 6.5)]);
            }
        }
        // Два полотна, одно под другим.
        Material::Tanzanite => {
            s.band(1, 0.4, arc(26.0, 11.0), |t| 2.2 * (1.0 - t) + 0.6);
            s.band(1, 0.7, |t| Vec2::new(17.0 * t, 15.5 - 9.0 * t * t), |t| 1.8 * (1.0 - t) + 0.6);
        }
        // Цепь треугольников по дуге.
        Material::Benitoite => {
            for i in 0..5 {
                let k = i as f32;
                let (x, y, r) = (k * 4.8, 24.5 - 0.42 * k * k, 7.5 - k * 0.6);
                s.add(1, 0.3 + 0.14 * k, &[(x - 0.8, y + 1.0), (x + 6.4, y - 0.4 * k), (x + 3.2, y - r)]);
            }
        }
        // Гребень осколков, к концу короче.
        _ => {
            s.band(1, 0.3, arc(21.0, 5.0), |t| 1.8 - 0.8 * t);
            for i in 0..6 {
                let x = 2.0 + i as f32 * 3.9;
                let y = 22.5 - 5.0 * (x / 21.0) * (x / 21.0);
                s.crystal((x, y + 1.0), -62.0 + i as f32 * 5.0, 10.0 - i as f32 * 0.5, 1.6, 0.35 + 0.1 * (i % 3) as f32);
            }
        }
    }
}

fn sword(s: &mut Shape, m: Material) {
    match m {
        // Тупая дубина-тренировочный меч.
        Material::Wood => {
            s.both(1, 0.35, &[(0.0, 4.0), (2.0, 4.0), (3.0, 16.0), (3.4, 25.0), (2.2, 28.5), (0.0, 29.5)]);
            s.add(1, 0.75, &[(-1.0, 6.0), (0.4, 6.0), (0.8, 26.0), (-1.2, 26.0)]);
        }
        // Волнистый клинок с раздвоенным концом.
        Material::Tanzanite => {
            s.both(1, 0.45, &[(0.0, 4.0), (2.0, 4.0), (3.4, 9.0), (1.8, 13.5), (3.6, 18.5), (2.0, 23.0), (4.4, 28.0), (4.6, 35.0), (1.6, 30.0), (0.0, 26.0)]);
            s.guard(&[(0.0, 2.5), (4.0, 3.0), (8.0, 0.0), (6.0, 5.0), (0.0, 5.0)]);
        }
        // Наконечники стрел друг над другом.
        Material::Benitoite => {
            s.both(1, 0.3, &[(0.0, 4.0), (5.5, 4.5), (1.0, 14.0), (0.0, 14.0)]);
            s.both(1, 0.5, &[(0.0, 12.0), (4.8, 13.0), (1.0, 22.0), (0.0, 22.0)]);
            s.both(1, 0.7, &[(0.0, 20.0), (4.2, 21.0), (0.0, 34.0)]);
            s.guard(&[(0.0, 2.0), (7.0, 4.5), (0.0, 4.5)]);
        }
        // Большой осколок и два по бокам.
        _ => {
            s.crystal((2.0, 4.0), 74.0, 16.0, 1.8, 0.3);
            s.crystal((-2.0, 4.0), 106.0, 19.0, 1.8, 0.35);
            s.crystal((0.0, 4.0), 90.0, 30.0, 2.8, 0.45);
            s.guard(&[(0.0, 2.0), (5.0, 1.0), (4.0, 5.0), (0.0, 5.0)]);
        }
    }
}

fn shovel(s: &mut Shape, m: Material) {
    match m {
        // Весло.
        Material::Wood => {
            s.both(1, 0.35, &[(0.0, 17.0), (1.5, 18.0), (4.5, 23.0), (5.2, 30.0), (3.6, 35.0), (0.0, 36.5)]);
            s.rect(1, 0.75, (-1.0, 1.0), (20.0, 33.0));
        }
        // Ласточкин хвост.
        Material::Tanzanite => s.both(1, 0.45, &[(0.0, 19.0), (4.0, 20.0), (7.0, 25.0), (7.0, 31.0), (4.5, 37.5), (3.0, 32.0), (0.0, 29.0)]),
        // Треугольник остриём вперёд, с вырезом.
        Material::Benitoite => {
            s.both(1, 0.4, &[(0.0, 19.0), (8.0, 19.0), (0.0, 37.5)]);
            s.hole(&[(-3.2, 22.0), (3.2, 22.0), (0.0, 29.0)]);
        }
        // Три осколка веером.
        _ => {
            s.crystal((2.0, 18.0), 62.0, 15.0, 2.4, 0.3);
            s.crystal((-2.0, 18.0), 118.0, 15.0, 2.4, 0.35);
            s.crystal((0.0, 17.0), 90.0, 20.0, 3.0, 0.5);
        }
    }
}

/// Собрать инструмент из клеток; `false` — рисует прежний код (железо).
pub fn build(m: &mut Vox, item: Item, level: u8) -> bool {
    let mat = Material::of(level);
    let Some(parts) = head(item, mat) else { return false };
    let rope = mat == Material::Wood;
    match item {
        Item::Pickaxe => handle(m, -12, 19),
        Item::Hammer => handle(m, -13, 20),
        Item::Axe => handle(m, -13, 22),
        Item::Shovel => {
            handle(m, -14, 18);
            m.block(iv(-4, -16, -1), iv(3, -15, 0), |p| if p.x.abs() <= 1 { WOOD_DARK } else { WOOD });
        }
        Item::Scythe => {
            handle(m, -26, 24);
            wrap(m, -4, 3);
            m.block(iv(-1, -12, -6), iv(0, -11, -2), |_| WOOD_DARK);
        }
        _ => {
            m.block(iv(-2, -10, -2), iv(1, -8, 1), |_| if rope { WOOD_DARK } else { GOLD });
            wrap(m, -7, 3);
        }
    }
    // Гнездо: верёвка у дерева, тёмная оправа у остальных.
    if item != Item::Sword {
        let (lo, hi) = if item == Item::Shovel { (16, 19) } else { (17, 23) };
        m.block(iv(-2, lo, -2), iv(1, hi, 1), |p| match rope {
            true if (p.y + p.x + p.z).rem_euclid(3) == 0 => WICKER_DARK,
            true => WICKER,
            false if p.y == lo || p.y == hi => GOLD,
            false => STEEL_DARK,
        });
    }
    let (lo, hi) = corners(&parts).fold((Vec2::MAX, Vec2::MIN), |(a, b), p| (a.min(p), b.max(p)));
    for y in lo.y.floor() as i32..=hi.y.ceil() as i32 {
        for x in lo.x.floor() as i32..=hi.x.ceil() as i32 {
            let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
            let Some((tone, t)) = sample(&parts, p) else { continue };
            let c = color(&parts, item, p, 1.0, tone);
            match item {
                Item::Sword => (-t..t).for_each(|z| m.set(iv(x, y, z), c)),
                // Ковш вогнут: края загнуты назад.
                Item::Shovel => {
                    m.set(iv(x, y, 0), c);
                    if p.x.abs() > 3.0 {
                        m.set(iv(x, y, 1), c);
                    }
                }
                _ => (-t..t).for_each(|k| m.set(iv(k, y, -x - 1), c)),
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    const TOOLS: [Item; 6] = [Item::Pickaxe, Item::Axe, Item::Hammer, Item::Scythe, Item::Sword, Item::Shovel];

    fn cells(item: Item, m: Material) -> HashSet<(i32, i32)> {
        let parts = head(item, m).unwrap();
        (0..45).flat_map(|y| (-30..30).map(move |x| (x, y))).filter(|(x, y)| sample(&parts, Vec2::new(*x as f32 + 0.5, *y as f32 + 0.5)).is_some()).collect()
    }

    /// У каждого материала свой силуэт, а не только цвет.
    #[test]
    fn every_material_has_its_own_silhouette() {
        for item in TOOLS {
            let all: Vec<_> = Material::BLADES.into_iter().filter(|m| own_shape(*m)).map(|m| (m, cells(item, m))).collect();
            for (i, (a, ca)) in all.iter().enumerate() {
                assert!((60..520).contains(&ca.len()), "{item:?} {a:?}: {} клеток", ca.len());
                for (b, cb) in &all[i + 1..] {
                    let same = ca.intersection(cb).count() as f32 / ca.union(cb).count() as f32;
                    assert!(same < 0.85, "{item:?}: {a:?} и {b:?} почти одинаковы ({same:.2})");
                }
            }
        }
    }

    /// Инструмент — один кусок: ничего не висит в воздухе.
    #[test]
    fn heads_are_attached() {
        for item in TOOLS {
            for m in Material::BLADES {
                let v = super::super::item_vox(item, [m.level(), 0, 0]);
                assert_eq!(v.connected(Vec3::ZERO).len(), v.len(), "{item:?} {m:?}: кусок висит в воздухе");
            }
        }
    }
}
