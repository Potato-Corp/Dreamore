//! Интерфейс рыбалки (пиксельный): шкала заряда под прицелом, «!» на поклёвке, мини-игра —
//! планка справа от прицела: красная основа, жёлтая зона, в ней зелёная, стрелка ездит
//! вверх-вниз. Рамка цвета редкости, над планкой силуэт рыбы, после поимки цветной.
//! Сверху — карточка улова.

use super::{Fishing, Phase};
use crate::chat::load_font;
use crate::inventory::{Item, ItemIcons};
use bevy::prelude::*;

const BAR_H: f32 = 240.0;
const BAR_W: f32 = 28.0;
/// Ширина шкалы заряда.
const CHARGE_W: f32 = 72.0;
/// Сколько секунд видна карточка улова.
const CARD_SECS: f32 = 4.0;

#[derive(Component)]
struct GameRoot;

#[derive(Component)]
struct Yellow;

#[derive(Component)]
struct Green;

#[derive(Component)]
struct Arrow;

#[derive(Component)]
struct Title;

#[derive(Component)]
struct Tries;

#[derive(Component)]
struct Silhouette;

#[derive(Component)]
struct BiteMark;

#[derive(Component)]
struct ChargeRoot;

#[derive(Component)]
struct ChargeFill;

#[derive(Component)]
struct CardRoot;

#[derive(Component)]
struct CardIcon;

#[derive(Component)]
enum CardText {
    Name,
    Info,
    Tags,
}

pub struct FishingUiPlugin;

impl Plugin for FishingUiPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_ui)
            .add_systems(Update, (draw, card).after(super::simulate));
    }
}

fn rgb(c: [f32; 3]) -> Color {
    Color::srgb(c[0], c[1], c[2])
}

fn spawn_ui(mut commands: Commands, mut fonts: ResMut<Assets<Font>>) {
    let font = load_font(&mut fonts);
    let tf = |size: f32| TextFont {
        font: font.clone().into(),
        font_size: size.into(),
        ..default()
    };
    let shadow = TextShadow {
        offset: Vec2::splat(2.0),
        color: Color::srgba(0.0, 0.03, 0.12, 0.85),
    };

    // Планка мини-игры справа от прицела.
    let dark = Color::srgb(0.05, 0.06, 0.09);
    let zone = |c: Color| {
        (
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                top: Val::Px(0.0),
                width: Val::Percent(100.0),
                height: Val::Px(0.0),
                ..default()
            },
            BackgroundColor(c),
        )
    };
    commands
        .spawn((
            GameRoot,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Percent(50.0),
                top: Val::Percent(50.0),
                margin: UiRect {
                    left: Val::Px(70.0),
                    top: Val::Px(-BAR_H / 2.0),
                    ..default()
                },
                width: Val::Px(BAR_W),
                height: Val::Px(BAR_H),
                border: UiRect::all(Val::Px(3.0)),
                ..default()
            },
            BackgroundColor(Color::srgb(0.95, 0.22, 0.32)),
            BorderColor::all(Color::WHITE),
            Outline::new(Val::Px(2.0), Val::Px(0.0), dark),
            UiTransform::default(),
            Visibility::Hidden,
            GlobalZIndex(8),
        ))
        .with_children(|bar| {
            bar.spawn((Yellow, zone(Color::srgb(1.0, 0.85, 0.18))));
            bar.spawn((Green, zone(Color::srgb(0.26, 0.92, 0.5))));
            // Стрелка: белая полоска поперёк планки с тёмной каймой, слева квадратик-указатель.
            bar.spawn((
                Arrow,
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(-14.0),
                    top: Val::Px(0.0),
                    width: Val::Px(BAR_W + 8.0),
                    height: Val::Px(4.0),
                    ..default()
                },
                BackgroundColor(Color::WHITE),
                Outline::new(Val::Px(2.0), Val::Px(0.0), dark),
            ))
            .with_children(|a| {
                a.spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(-6.0),
                        top: Val::Px(-4.0),
                        width: Val::Px(12.0),
                        height: Val::Px(12.0),
                        border: UiRect::all(Val::Px(2.0)),
                        ..default()
                    },
                    BackgroundColor(Color::srgb(1.0, 0.95, 0.4)),
                    BorderColor::all(dark),
                ));
            });
            // Иконка рыбы над шкалой: тёмный силуэт, после поимки цветная.
            bar.spawn((
                Silhouette,
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(BAR_W / 2.0 - 30.0),
                    top: Val::Px(-70.0),
                    width: Val::Px(56.0),
                    height: Val::Px(56.0),
                    border: UiRect::all(Val::Px(3.0)),
                    ..default()
                },
                ImageNode::default(),
                BackgroundColor(Color::srgba(0.85, 0.95, 1.0, 0.55)),
                BorderColor::all(Color::WHITE),
                UiTransform::default(),
            ));
            bar.spawn((
                Title,
                Text::new(""),
                tf(19.0),
                TextColor(Color::WHITE),
                shadow,
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(BAR_W + 16.0),
                    top: Val::Px(BAR_H / 2.0 - 34.0),
                    width: Val::Px(320.0),
                    ..default()
                },
            ));
            bar.spawn((
                Tries,
                Text::new(""),
                tf(15.0),
                TextColor(Color::srgba(1.0, 1.0, 1.0, 0.9)),
                shadow,
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(BAR_W + 16.0),
                    top: Val::Px(BAR_H / 2.0 + 14.0),
                    width: Val::Px(320.0),
                    ..default()
                },
            ));
        });
    // Шкала заряда заброса под прицелом (пиксельная рамка, заливка янтарём, на максимуме белая).
    commands
        .spawn((
            ChargeRoot,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Percent(50.0),
                top: Val::Percent(50.0),
                margin: UiRect { left: Val::Px(-CHARGE_W / 2.0 - 3.0), top: Val::Px(26.0), ..default() },
                width: Val::Px(CHARGE_W + 6.0),
                height: Val::Px(14.0),
                border: UiRect::all(Val::Px(3.0)),
                ..default()
            },
            BackgroundColor(Color::srgb(0.1, 0.11, 0.15)),
            BorderColor::all(Color::srgb(0.92, 0.94, 1.0)),
            Outline::new(Val::Px(2.0), Val::Px(0.0), dark),
            Visibility::Hidden,
            GlobalZIndex(8),
        ))
        .with_children(|c| {
            c.spawn((
                ChargeFill,
                Node { width: Val::Px(0.0), height: Val::Percent(100.0), ..default() },
                BackgroundColor(Color::srgb(1.0, 0.7, 0.15)),
            ));
        });
    // «!» на поклёвке.
    commands.spawn((
        BiteMark,
        Text::new("!"),
        tf(72.0),
        TextColor(Color::srgb(1.0, 0.88, 0.15)),
        TextShadow {
            offset: Vec2::splat(4.0),
            color: Color::srgb(0.85, 0.15, 0.1),
        },
        TextLayout::justify(Justify::Center),
        Node {
            position_type: PositionType::Absolute,
            top: Val::Percent(33.0),
            width: Val::Percent(100.0),
            ..default()
        },
        UiTransform::default(),
        Visibility::Hidden,
        GlobalZIndex(8),
    ));
    // Карточка улова сверху по центру.
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(18.0),
                width: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                ..default()
            },
            GlobalZIndex(9),
        ))
        .with_children(|row| {
            row.spawn((
                CardRoot,
                Node {
                    padding: UiRect::axes(Val::Px(16.0), Val::Px(10.0)),
                    column_gap: Val::Px(14.0),
                    align_items: AlignItems::Center,
                    border: UiRect::all(Val::Px(3.0)),
                    border_radius: BorderRadius::all(Val::Px(14.0)),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.04, 0.08, 0.2, 0.82)),
                BorderColor::all(Color::WHITE),
                UiTransform::default(),
                Visibility::Hidden,
            ))
            .with_children(|c| {
                c.spawn((
                    CardIcon,
                    Node {
                        width: Val::Px(64.0),
                        height: Val::Px(64.0),
                        ..default()
                    },
                    ImageNode::default(),
                    UiTransform::default(),
                ));
                c.spawn(Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(2.0),
                    ..default()
                })
                .with_children(|col| {
                    col.spawn((CardText::Name, Text::new(""), tf(22.0), TextColor(Color::WHITE), shadow));
                    col.spawn((CardText::Info, Text::new(""), tf(15.0), TextColor(Color::srgb(0.85, 0.92, 1.0))));
                    col.spawn((CardText::Tags, Text::new(""), tf(16.0), TextColor(Color::srgb(1.0, 0.85, 0.25)), shadow));
                });
            });
        });
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn draw(
    time: Res<Time>,
    f: Res<Fishing>,
    icons: Option<Res<ItemIcons>>,
    mut root: Query<
        (&mut Visibility, &mut UiTransform, &mut BorderColor, &mut Outline),
        (With<GameRoot>, Without<BiteMark>, Without<Silhouette>, Without<ChargeRoot>),
    >,
    mut zones: Query<(&mut Node, Has<Green>, Has<Arrow>), Or<(With<Yellow>, With<Green>, With<Arrow>)>>,
    mut texts: Query<(&mut Text, &mut TextColor, Has<Title>), Or<(With<Title>, With<Tries>)>>,
    mut bite: Query<(&mut Visibility, &mut UiTransform), (With<BiteMark>, Without<GameRoot>, Without<Silhouette>, Without<ChargeRoot>)>,
    mut fish: Query<(&mut ImageNode, &mut UiTransform), (With<Silhouette>, Without<GameRoot>, Without<BiteMark>, Without<ChargeRoot>)>,
    mut charge: Query<&mut Visibility, (With<ChargeRoot>, Without<GameRoot>, Without<BiteMark>)>,
    mut charge_fill: Query<(&mut Node, &mut BackgroundColor), (With<ChargeFill>, Without<Green>, Without<Yellow>, Without<Arrow>)>,
) {
    let t = time.elapsed_secs();
    // Заряд заброса.
    if let Ok(mut vis) = charge.single_mut() {
        let on = f.phase == Phase::Charging;
        vis.set_if_neq(if on { Visibility::Inherited } else { Visibility::Hidden });
        if on && let Ok((mut node, mut bg)) = charge_fill.single_mut() {
            // Целые пиксели: шкала растёт ступеньками по 2 точки.
            let w = ((f.charge * CHARGE_W) / 2.0).floor() * 2.0;
            node.width = Val::Px(w);
            let full = f.charge >= 1.0;
            let blink = full && (t * 10.0).sin() > 0.0;
            bg.0 = if blink { Color::WHITE } else { Color::srgb(1.0, 0.55 + 0.25 * f.charge, 0.15) };
        }
    }
    if let Ok((mut vis, mut tf)) = bite.single_mut() {
        let on = f.phase == Phase::Bite;
        vis.set_if_neq(if on { Visibility::Inherited } else { Visibility::Hidden });
        if on {
            // Пиксельный «!»: ступенчатое подпрыгивание без поворота.
            let s = 1.0 + ((t * 9.0).floor() % 2.0) * 0.15;
            *tf = UiTransform { scale: Vec2::splat(s), ..default() };
        }
    }
    let Ok((mut vis, mut tf, mut border, mut outline)) = root.single_mut() else {
        return;
    };
    let on = matches!(f.phase, Phase::Game | Phase::Reeling | Phase::Result | Phase::Caught);
    vis.set_if_neq(if on { Visibility::Inherited } else { Visibility::Hidden });
    let (Some(ch), Some((species, _))) = (f.game.ch.filter(|_| on), f.catch) else {
        return;
    };
    let g = f.game;
    let info = species.info();
    let rc = info.rarity.color();
    // Рамка цвета редкости: сразу видно, насколько рыба ценная.
    border.set_if_neq(BorderColor::all(rgb(rc)));
    *outline = Outline::new(Val::Px(2.0), Val::Px(0.0), Color::srgb(0.05, 0.06, 0.09));
    // Итог: 0 ушла, 2 поймана (во время подмотки и полёта рыбы тоже).
    let result = g.result.filter(|_| f.phase != Phase::Game);
    // Рывок рыбы — планка дёргается в сторону; срыв — тряска; поймал — подпрыгивает.
    let (dx, dy) = match result {
        Some(0) => (((t * 60.0).sin() * 6.0 * (1.0 - g.flash).max(0.0)).round(), 0.0),
        Some(2) => (0.0, -((g.flash * 10.0).sin().abs() * 8.0 * (1.0 - g.flash).max(0.0)).round()),
        _ => ((g.pull * g.pull_dir * 4.0).round(), 0.0),
    };
    *tf = UiTransform { translation: Val2::px(dx, dy), ..default() };
    // Доля планки снизу → пиксели сверху, целыми по 2 точки.
    let inner = BAR_H - 6.0;
    let px = |v: f32| (((1.0 - v) * inner) / 2.0).round() * 2.0;
    for (mut node, green, arrow) in &mut zones {
        if arrow {
            node.top = Val::Px(px(g.pos) - 2.0);
            continue;
        }
        let half = if green { ch.green } else { ch.yellow };
        let (lo, hi) = ((g.center - half).max(0.0), (g.center + half).min(1.0));
        node.top = Val::Px(px(hi));
        node.height = Val::Px(px(lo) - px(hi));
    }
    // Силуэт: тёмный, пока рыба не поймана, виляет; после поимки — цветной и крупнее.
    if let (Some(icons), Ok((mut img, mut stf))) = (icons, fish.single_mut()) {
        if let Some(h) = icons.0.get(&Item::Fish(species))
            && img.image != *h
        {
            img.image = h.clone();
        }
        let caught = result == Some(2);
        img.color = if caught { Color::WHITE } else { Color::srgba(0.02, 0.04, 0.12, 0.9) };
        *stf = UiTransform {
            rotation: Rot2::radians(((t * if caught { 4.0 } else { 9.0 }).sin() * 3.0).round() * 0.08),
            scale: Vec2::splat(if caught { 1.25 } else { 1.0 }),
            ..default()
        };
    }
    for (mut text, mut color, title) in &mut texts {
        let (want, c) = if title {
            match result {
                Some(2) if g.perfect => ("ИДЕАЛЬНО!".to_string(), [1.0, 0.85, 0.2]),
                Some(2) => ("Есть!".to_string(), [0.4, 1.0, 0.5]),
                Some(_) => ("Сорвалась…".to_string(), [1.0, 0.4, 0.45]),
                None if g.result == Some(1) && g.flash < 1.0 => ("Жёлтая — ещё раз!".to_string(), [1.0, 0.9, 0.3]),
                // До поимки видна только редкость: «клюёт редкая рыба!»
                None => (format!("Клюёт {} рыба!", info.rarity.name()), rc),
            }
        } else {
            let streak = if f.streak >= 2 { format!(" · Серия ×{}", f.streak) } else { String::new() };
            let moving = if ch.drift > 0.0 { " · зона ползёт!" } else { "" };
            let hint = match f.phase {
                Phase::Game => format!("ЛКМ — стоп · попытка {}/2{streak}{moving}", g.tries + 1),
                Phase::Reeling => format!("Тянем…{streak}"),
                _ => streak.trim_start_matches(" · ").to_string(),
            };
            (hint, [1.0, 1.0, 1.0])
        };
        if text.0 != want {
            text.0 = want;
        }
        color.set_if_neq(TextColor(rgb(c)));
    }
}

/// Карточка улова: выезжает сверху, держится и тает.
#[allow(clippy::type_complexity)]
fn card(
    time: Res<Time>,
    mut f: ResMut<Fishing>,
    icons: Option<Res<ItemIcons>>,
    mut root: Query<(&mut Visibility, &mut UiTransform, &mut BorderColor), With<CardRoot>>,
    mut icon: Query<(&mut ImageNode, &mut UiTransform), (With<CardIcon>, Without<CardRoot>)>,
    mut texts: Query<(&CardText, &mut Text, &mut TextColor)>,
) {
    let Ok((mut vis, mut tf, mut border)) = root.single_mut() else {
        return;
    };
    let total = super::species::Species::ALL.len();
    let found = f.log.len();
    let Some(c) = f.card.as_mut() else {
        vis.set_if_neq(Visibility::Hidden);
        return;
    };
    c.age += time.delta_secs();
    let c = *c;
    if c.age > CARD_SECS {
        f.card = None;
        vis.set_if_neq(Visibility::Hidden);
        return;
    }
    vis.set_if_neq(Visibility::Inherited);
    let info = c.species.info();
    let rc = info.rarity.color();
    // Въезд сверху с перелётом, в конце — уезжает обратно.
    let k_in = (c.age / 0.35).min(1.0);
    let k_out = ((CARD_SECS - c.age) / 0.3).min(1.0);
    let back = 1.0 + 2.2 * (k_in - 1.0).powi(3) + 1.2 * (k_in - 1.0).powi(2);
    let y = -120.0 * (1.0 - back) - 120.0 * (1.0 - k_out);
    *tf = UiTransform::from_translation(Val2::px(0.0, y));
    border.set_if_neq(BorderColor::all(rgb(rc)));
    if let (Some(icons), Ok((mut img, mut itf))) = (icons, icon.single_mut()) {
        let h = &icons.0[&Item::Fish(c.species)];
        if img.image != *h {
            img.image = h.clone();
        }
        *itf = UiTransform::from_rotation(Rot2::radians((c.age * 6.0).sin() * 0.15));
    }
    let mut tags = Vec::new();
    if c.new {
        tags.push("НОВЫЙ ВИД!".to_string());
    }
    if c.record {
        tags.push("РЕКОРД!".to_string());
    }
    if c.perfect {
        tags.push("ИДЕАЛЬНО +25% веса".to_string());
    }
    if c.streak >= 2 {
        tags.push(format!("Серия ×{}", c.streak));
    }
    for (kind, mut text, mut color) in &mut texts {
        let (want, col) = match kind {
            CardText::Name => (info.name.to_string(), rc),
            CardText::Info => (
                format!(
                    "{:.2} кг · {} · {} · коллекция {found}/{total}",
                    c.mass,
                    info.rarity.name(),
                    info.purpose.name()
                ),
                [0.85, 0.92, 1.0],
            ),
            CardText::Tags => (tags.join("  "), [1.0, 0.85, 0.25]),
        };
        if text.0 != want {
            text.0 = want;
        }
        color.set_if_neq(TextColor(rgb(col)));
    }
}
