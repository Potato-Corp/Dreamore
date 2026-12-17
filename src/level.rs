//! Опыт и уровень игрока (Update 6.1). Зелёное кольцо вокруг здоровья — путь до следующего уровня,
//! в кружке на нём — сам уровень. Навыков пока нет: уровень — основа для будущих обновлений.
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
        crate::sound::play_here(crate::sound::SfxId::CrystalLight);
    }
}

// ---------- Кольцо ----------

const BOUNCE: f32 = 0.45;
/// Толщина кольца и сколько его видно снаружи здоровья, точки экрана.
const THICK: f32 = 5.0;
const OUT: f32 = 9.0;
/// Кружок с уровнем.
const BADGE: f32 = 30.0;
const GREEN: [f32; 3] = [0.30, 0.84, 0.32];
const LIGHT: [f32; 3] = [0.66, 1.0, 0.52];
const TRACK: [f32; 3] = [0.09, 0.15, 0.10];

#[derive(Component)]
struct Ring;

#[derive(Component)]
struct Badge;

#[derive(Component)]
struct LevelText;

fn spawn(mut commands: Commands, cfg: Option<Res<HudConfig>>, row: Query<Entity, With<HudGaugeRow>>, done: Query<(), With<Ring>>, fonts: Res<crate::style::Fonts>) {
    let (Some(cfg), Ok(row), true) = (cfg, row.single(), done.is_empty()) else {
        return;
    };
    let big = (cfg.main_size * cfg.main_scale.max(1)) as f32;
    let side = big + OUT * 2.0;
    // Кружок — на кольце слева снизу: там нет шкал веера.
    let at = big * 0.5 + (big * 0.5 + OUT - THICK * 0.5) * std::f32::consts::FRAC_1_SQRT_2 * Vec2::new(-1.0, 1.0) - BADGE * 0.5;
    commands.entity(row).with_children(|p| {
        p.spawn((
            Ring,
            Node { position_type: PositionType::Absolute, left: Val::Px(-OUT), top: Val::Px(-OUT), width: Val::Px(side), height: Val::Px(side), ..default() },
            ImageNode::default(),
            ZIndex(-1),
        ));
        p.spawn((
            Badge,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(at.x),
                top: Val::Px(at.y),
                width: Val::Px(BADGE),
                height: Val::Px(BADGE),
                border: UiRect::all(Val::Px(3.0)),
                border_radius: BorderRadius::MAX,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(Color::srgb(0.06, 0.10, 0.07)),
            BorderColor::all(Color::srgb(GREEN[0], GREEN[1], GREEN[2])),
            UiTransform::default(),
            ZIndex(2),
        ))
        .with_children(|b| {
            b.spawn((LevelText, Text::new("0"), fonts.text(14.0), TextColor(Color::srgb(LIGHT[0], LIGHT[1], LIGHT[2])), TextLayout::no_wrap()));
        });
    });
}

/// Круглое кольцо со стороной `side` точек: заливка от верха по часовой на долю `frac`.
fn ring(side: u32, frac: f32) -> Image {
    let half = side as f32 * 0.5;
    let (outer, inner) = (half - 1.0, half - 1.0 - THICK);
    let mut data = Vec::with_capacity((side * side * 4) as usize);
    for y in 0..side {
        for x in 0..side {
            let p = Vec2::new(x as f32 + 0.5 - half, y as f32 + 0.5 - half);
            let r = p.length();
            let alpha = (outer - r + 0.5).clamp(0.0, 1.0) * (r - inner + 0.5).clamp(0.0, 1.0);
            let f = ((p.x.atan2(-p.y) + TAU) % TAU) / TAU;
            let fill = if frac <= 0.0 { 0.0 } else { ((frac - f) * TAU * r + 0.5).clamp(0.0, 1.0) };
            // Тёмная кромка по краям, к концу заливки светлее.
            let edge = 1.0 - 0.45 * ((r - (outer + inner) * 0.5).abs() / (THICK * 0.5)).clamp(0.0, 1.0).powi(3);
            for k in 0..3 {
                let lit = GREEN[k] + (LIGHT[k] - GREEN[k]) * (f / frac.max(0.02)).clamp(0.0, 1.0).powi(3);
                data.push(((TRACK[k] + (lit - TRACK[k]) * fill) * edge * 255.0).round() as u8);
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
    mut images: ResMut<Assets<Image>>,
    mut rings: Query<(&mut ImageNode, &Node), With<Ring>>,
    mut badge: Query<&mut UiTransform, With<Badge>>,
    mut text: Query<&mut Text, With<LevelText>>,
    mut drawn: Local<Option<u32>>,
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
    let Ok((mut img, node)) = rings.single_mut() else {
        return;
    };
    let key = (xp.shown * 240.0) as u32;
    if *drawn != Some(key) || img.image == Handle::default() {
        *drawn = Some(key);
        let side = if let Val::Px(w) = node.width { w as u32 } else { 108 };
        img.image = images.add(ring(side, xp.shown.fract()));
    }
    let label = (xp.shown as u32).to_string();
    for mut t in &mut text {
        if t.0 != label {
            t.0 = label.clone();
        }
    }
    if xp.bounce > 0.0 {
        let left = (xp.bounce - dt).max(0.0);
        xp.bounce = left;
        let k = 1.0 + 0.45 * (left / BOUNCE * std::f32::consts::PI).sin();
        for mut tf in &mut badge {
            tf.scale = Vec2::splat(k);
        }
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

    #[test]
    fn ring_fills_with_share() {
        let lit = |f| ring(108, f).data.unwrap_or_default().chunks(4).filter(|p| p[3] > 200 && p[1] > 100).count() as f32;
        assert_eq!(lit(0.0), 0.0);
        assert!((lit(0.5) / lit(0.999) - 0.5).abs() < 0.05);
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
