//! Опыт и уровень игрока (Update 6.1). Кольцо вокруг здоровья (`hud`, вид по описанию
//! пользователя 2026-12-17): пустое — тёмное, с опытом заливается от тёмно-зелёного к салатовому; снизу на нём
//! число — сам уровень. Каждый десятый уровень — звук достижения. Навыков пока нет: уровень — основа для будущих обновлений.
//!
//! Опыт дают дела, а не предметы: выбитая руда, срубленное дерево, рыба, находка впервые, ковка
//! (награды — константы ниже). Источник зовёт `earn`, счётчик забирает накопленное раз в кадр.
//! Хранится только сумма (`xp` в сохранении), уровень считается из неё (`split`). В сети у каждого свой.
//! В креативе опыта нет. Проверка: `/xp <N>`.

use crate::hud::{HudConfig, HudGaugeRow};
use crate::inventory::Notice;
use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use std::f32::consts::TAU;
use std::sync::atomic::{AtomicU32, Ordering};

/// Руда и рыба по редкости 1..=5.
pub const ORE: [u32; 5] = [2, 3, 6, 10, 18];
pub const FISH: [u32; 5] = [3, 5, 9, 15, 30];
pub const TREE: u32 = 4;
/// Находка на крючке вместо рыбы (Update 6.1, этап 5).
pub const FIND: u32 = 2;
/// Предмет найден впервые.
pub const FOUND: u32 = 3;

/// Опыт за улучшение до материала этой силы (`Material::rank`).
pub fn forged(rank: f32) -> u32 {
    2 + (rank * 2.0) as u32
}

/// Накопленное с прошлого кадра.
static EARNED: AtomicU32 = AtomicU32::new(0);

pub fn earn(n: u32) {
    EARNED.fetch_add(n, Ordering::Relaxed);
}

/// Весь опыт игрока в этом мире.
#[derive(Resource, Default)]
pub struct Xp {
    total: u32,
    /// Кольцо догоняет опыт плавно: показанный уровень с долей.
    shown: f32,
    /// Подпрыгивание кружка на новом уровне, с.
    bounce: f32,
}

/// Сколько опыта от уровня `level` до следующего.
pub fn need(level: u32) -> u32 {
    20 + 10 * level
}

/// Уровень (с нуля) и доля пути до следующего.
pub fn split(total: u32) -> (u32, f32) {
    let (mut level, mut left) = (0, total);
    while left >= need(level) {
        left -= need(level);
        level += 1;
    }
    (level, left as f32 / need(level) as f32)
}

pub fn total(world: &World) -> u32 {
    world.resource::<Xp>().total
}

/// Опыт из сохранения (новый мир — ноль).
pub fn load(world: &mut World, total: u32) {
    // Не уносить недосчитанное из прошлого мира.
    EARNED.store(0, Ordering::Relaxed);
    // Потолок — от испорченного сохранения: `split` идёт по уровням.
    let total = total.min(MAX);
    let (l, k) = split(total);
    *world.resource_mut::<Xp>() = Xp { total, shown: l as f32 + k, bounce: 0.0 };
}

const MAX: u32 = 100_000_000;

pub struct LevelPlugin;

impl Plugin for LevelPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Xp>().add_systems(Update, (command, collect, spawn, draw).chain());
    }
}

fn command(mut cmds: MessageReader<crate::chat::ChatCommand>) {
    for crate::chat::ChatCommand(c) in cmds.read() {
        if let Some(n) = c.strip_prefix("xp ").and_then(|n| n.trim().parse::<u32>().ok()) {
            earn(n.min(MAX));
        }
    }
}

/// Между уровнями есть ровный: 10, 20, 30… (за раз можно перескочить и через него).
fn tenth(before: u32, now: u32) -> bool {
    now / 10 > before / 10
}

fn collect(mut xp: ResMut<Xp>, rules: Res<crate::rules::Rules>, mut notice: ResMut<Notice>) {
    let n = EARNED.swap(0, Ordering::Relaxed);
    if n == 0 || rules.creative() {
        return;
    }
    let before = split(xp.total).0;
    xp.total = xp.total.saturating_add(n).min(MAX);
    let now = split(xp.total).0;
    if now > before {
        xp.bounce = BOUNCE;
        notice.0 = Some(format!("Новый уровень: {now}"));
        crate::sound::play_here(if tenth(before, now) { crate::sound::SfxId::LevelTen } else { crate::sound::SfxId::CrystalLight });
    }
}

// ---------- Кольцо ----------

const BOUNCE: f32 = 0.45;
/// Точек картинки на точку экрана: края гладкие и при масштабе Windows 150–200 %.
const SS: u32 = 2;
/// Толщина кольца, зазор от здоровья до его внешнего края и поле картинки (низ числа выступает), точки экрана.
const THICK: f32 = 6.0;
const OUT: f32 = 9.0;
const PAD: f32 = 6.0;
/// Сторона клетки числа, точек экрана.
const CELL: f32 = 2.0;
/// Заливка от начала круга к концу, пустая дорожка, число и его обводка.
const DARK: [f32; 3] = [0.04, 0.34, 0.12];
const LIME: [f32; 3] = [0.70, 1.0, 0.28];
const TRACK: [f32; 3] = [0.07, 0.10, 0.08];
const INK: [f32; 3] = [0.80, 1.0, 0.45];
const RIM: [f32; 3] = [0.03, 0.06, 0.03];

/// Цифры 5×7, по строке на байт, левый пиксель — старший из пяти битов.
const DIGITS: [[u8; 7]; 10] = [
    [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
    [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
    [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
    [0b01110, 0b10001, 0b00001, 0b00110, 0b00001, 0b10001, 0b01110],
    [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
    [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
    [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
    [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
    [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
    [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
];

/// Кольцо опыта вокруг здоровья с числом уровня снизу, одна картинка.
#[derive(Component)]
struct Badge;

fn spawn(mut commands: Commands, cfg: Option<Res<HudConfig>>, row: Query<Entity, With<HudGaugeRow>>, done: Query<(), With<Badge>>) {
    let (Some(_), Ok(row), true) = (cfg, row.single(), done.is_empty()) else {
        return;
    };
    commands.entity(row).with_child((Badge, Node { position_type: PositionType::Absolute, ..default() }, ImageNode::default(), UiTransform::default(), ZIndex(-1)));
}

/// Закрашенные клетки числа: (столбец, строка), левый край краски в нуле, и ширина краски.
fn ink(level: u32) -> (Vec<(i32, i32)>, i32) {
    let mut cells: Vec<(i32, i32)> = Vec::new();
    for (k, d) in level.to_string().bytes().enumerate() {
        for (y, row) in DIGITS[(d - b'0') as usize].iter().enumerate() {
            cells.extend((0..5).filter(|x| row >> (4 - x) & 1 == 1).map(|x| (k as i32 * 6 + x, y as i32)));
        }
    }
    // У единицы поля шире, чем у других цифр: середина — по краске, а не по знакоместу.
    let lo = cells.iter().map(|c| c.0).min().unwrap_or(0);
    let hi = cells.iter().map(|c| c.0).max().unwrap_or(0);
    cells.iter_mut().for_each(|c| c.0 -= lo);
    (cells, hi - lo + 1)
}

/// Всё кольцо на картинке `side`×`side` точек, `px` — точек картинки в точке экрана: заливка от верха по
/// часовой на долю `frac`, число уровня ровно посередине снизу.
fn disc(side: u32, px: f32, frac: f32, level: u32) -> Image {
    let half = side as f32 * 0.5;
    let outer = half - PAD * px;
    let inner = outer - THICK * px;
    let (cells, wide) = ink(level);
    let cell = ((CELL * px).round() as i32).max(1);
    let corner = IVec2::new((side as i32 - wide * cell) / 2, (half + (outer + inner) * 0.5) as i32 - 7 * cell / 2);
    // 0 — нет, 1 — обводка, 2 — число.
    let mut digits = vec![0u8; (side * side) as usize];
    for grow in [cell, 0] {
        for (x, y) in &cells {
            for j in -grow..cell + grow {
                for i in -grow..cell + grow {
                    let p = corner + IVec2::new(x * cell + i, y * cell + j);
                    if p.min_element() >= 0 && p.max_element() < side as i32 {
                        digits[(p.y as u32 * side + p.x as u32) as usize] = if grow > 0 { 1 } else { 2 };
                    }
                }
            }
        }
    }
    let mut data = Vec::with_capacity((side * side * 4) as usize);
    for y in 0..side {
        for x in 0..side {
            let p = Vec2::new(x as f32 + 0.5 - half, y as f32 + 0.5 - half);
            let r = p.length();
            let digit = digits[(y * side + x) as usize];
            let alpha = if digit > 0 { 1.0 } else { (outer - r + 0.5).clamp(0.0, 1.0) * (r - inner + 0.5).clamp(0.0, 1.0) };
            let f = ((p.x.atan2(-p.y) + TAU) % TAU) / TAU;
            let fill = if frac <= 0.0 { 0.0 } else { ((frac - f) * TAU * r + 0.5).clamp(0.0, 1.0) };
            // К краям кольцо темнее.
            let edge = 1.0 - 0.45 * ((r - (outer + inner) * 0.5).abs() / ((outer - inner) * 0.5)).clamp(0.0, 1.0).powi(3);
            for k in 0..3 {
                let lit = DARK[k] + (LIME[k] - DARK[k]) * f;
                let v = match digit {
                    2 => INK[k],
                    1 => RIM[k],
                    _ => (TRACK[k] + (lit - TRACK[k]) * fill) * edge,
                };
                data.push((v * 255.0).round() as u8);
            }
            data.push((alpha * 255.0).round() as u8);
        }
    }
    let mut img = Image::new(Extent3d { width: side, height: side, depth_or_array_layers: 1 }, TextureDimension::D2, data, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::default());
    img.sampler = ImageSampler::linear();
    img
}

fn draw(
    time: Res<Time>,
    mut xp: ResMut<Xp>,
    cfg: Option<Res<HudConfig>>,
    mut images: ResMut<Assets<Image>>,
    mut badge: Query<(&mut ImageNode, &mut Node, &mut UiTransform), With<Badge>>,
    mut drawn: Local<Option<(u32, u32)>>,
) {
    let (level, part) = split(xp.total);
    let want = level as f32 + part;
    let dt = time.delta_secs();
    if xp.shown != want {
        // Меньше двух тысячных уровня не видно.
        let gap = want - xp.shown;
        let next = if gap.abs() < 0.002 { want } else { xp.shown + gap * (1.0 - (-6.0 * dt).exp()) };
        xp.shown = next;
    }
    let (Some(cfg), Ok((mut img, mut node, mut tf))) = (cfg, badge.single_mut()) else {
        return;
    };
    let at = Vec2::splat(-OUT - PAD);
    let side = crate::hud::health_side(&cfg) + (OUT + PAD) * 2.0;
    let px = (side * SS as f32).round() as u32 / 2 * 2;
    if node.left != Val::Px(at.x) || node.top != Val::Px(at.y) || node.width != Val::Px(side) {
        (node.left, node.top, node.width, node.height) = (Val::Px(at.x), Val::Px(at.y), Val::Px(side), Val::Px(side));
    }
    let key = ((xp.shown * 240.0) as u32, px);
    if *drawn != Some(key) || img.image == Handle::default() {
        *drawn = Some(key);
        img.image = images.add(disc(px, SS as f32, xp.shown.fract(), xp.shown as u32));
    }
    if xp.bounce > 0.0 {
        let left = (xp.bounce - dt).max(0.0);
        xp.bounce = left;
        let k = 1.0 + 0.10 * (left / BOUNCE * std::f32::consts::PI).sin();
        tf.scale = Vec2::splat(k);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_follow_total() {
        assert_eq!(split(0), (0, 0.0));
        assert_eq!(split(need(0)), (1, 0.0));
        assert_eq!(split(need(0) + need(1) / 2), (1, 0.5));
        let mut last = 0.0;
        for t in 0..5000 {
            let (l, k) = split(t);
            assert!((0.0..1.0).contains(&k) && (t == 0 || l as f32 + k > last), "{t}");
            last = l as f32 + k;
        }
    }

    /// Заливка растёт с опытом и светлеет к концу; пустое кольцо тёмное.
    #[test]
    fn ring_fills_with_share() {
        let green = |frac: f32, at: f32| {
            let d = disc(240, 2.0, frac, 0).data.unwrap_or_default();
            let p = Vec2::splat(120.0) + Vec2::new((at * TAU).sin(), -(at * TAU).cos()) * (120.0 - 2.0 * (PAD + THICK * 0.5));
            d[((p.y as usize * 240 + p.x as usize) * 4) + 1]
        };
        assert!([0.1, 0.3, 0.7, 0.9].iter().all(|a| green(0.0, *a) < 40), "пустое — тёмное");
        assert!(green(0.5, 0.3) > 60 && green(0.5, 0.7) < 40, "залита половина");
        assert!(green(1.0, 0.1) < green(1.0, 0.4) && green(1.0, 0.4) < green(1.0, 0.9), "к концу салатовое");
    }

    /// Число ровно посередине по горизонтали, на кольце и целиком на картинке при любом числе знаков.
    #[test]
    fn number_is_centered_on_the_ring() {
        for level in [0, 1, 7, 10, 11, 42, 99, 100, 111, 748, 1111, 4469] {
            let side = 240u32;
            let data = disc(side, 2.0, 0.0, level).data.unwrap_or_default();
            let on: Vec<(u32, u32)> = (0..side * side).filter(|i| data[(i * 4 + 1) as usize] > 200).map(|i| (i % side, i / side)).collect();
            let (x0, x1) = (on.iter().map(|p| p.0).min().unwrap(), on.iter().map(|p| p.0).max().unwrap());
            let (y0, y1) = (on.iter().map(|p| p.1).min().unwrap(), on.iter().map(|p| p.1).max().unwrap());
            assert_eq!(x0 + x1, side - 1, "уровень {level}");
            assert_eq!(y1 - y0 + 1, 28, "уровень {level}: число обрезано");
            assert!((((y0 + y1 + 1) as f32 * 0.5 - 120.0) - (120.0 - 2.0 * (PAD + THICK * 0.5))).abs() <= 1.0, "уровень {level}: не на кольце");
        }
    }

    #[test]
    fn every_tenth_level_is_special() {
        assert!(tenth(9, 10) && tenth(18, 21) && tenth(19, 20));
        assert!(!tenth(10, 11) && !tenth(0, 9) && !tenth(20, 20));
    }

    #[test]
    fn load_drops_leftover_and_survives_garbage() {
        let mut w = World::new();
        w.init_resource::<Xp>();
        load(&mut w, u32::MAX);
        assert_eq!(total(&w), MAX);
        load(&mut w, 55);
        assert_eq!(split(total(&w)).0, 2);
    }
}
