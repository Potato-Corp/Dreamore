//! Окно крафта: колонка справа от инвентаря (в том же затемнении, открывается вместе с ним).
//! Сверху — что рядом (верстак, печь), ниже рецепты: доступные первыми, недоступные бледнее.

use super::{CraftRequest, Furnace, Near, RECIPES, Station, missing_with};
use crate::inventory::skin::Skin;
use crate::inventory::ui::{ItemIcons, PanelBox, PanelRoot, plate, plate_img};
use crate::inventory::{Inventory, InventoryUi};
use bevy::prelude::*;
use bevy::ui::RelativeCursorPosition;

#[derive(Component)]
pub(crate) struct CraftPanel;

#[derive(Component)]
pub(super) struct CraftList;

#[derive(Component)]
pub(super) struct StationLine;

/// Строка рецепта номер N.
#[derive(Component)]
#[require(crate::cursor::Clickable)]
pub(super) struct Row(usize);

#[derive(Component)]
pub(super) struct RowBg;

/// Полоса прокрутки списка рецептов и её бегунок.
#[derive(Component)]
pub(super) struct ScrollTrack;

#[derive(Component)]
pub(super) struct ScrollThumb;

const WIDTH: f32 = 340.0;

pub(super) fn spawn(
    mut commands: Commands,
    root: Query<Entity, With<PanelRoot>>,
    panel: Query<(), With<CraftPanel>>,
    skin: Option<Res<Skin>>,
    fonts: Res<crate::style::Fonts>,
    mut images: ResMut<Assets<Image>>,
    ui_skin: Option<Res<crate::ui_skin::UiSkin>>,
) {
    let (Ok(root), true, Some(skin)) = (root.single(), panel.is_empty(), skin) else {
        return;
    };
    let mut gauge = None;
    commands.entity(root).with_children(|r| {
        r.spawn((
            CraftPanel,
            PanelBox,
            Node {
                flex_direction: FlexDirection::Column,
                width: Val::Px(WIDTH),
                min_height: Val::Px(0.0),
                height: Val::Px(400.0),
                padding: UiRect::all(Val::Px(20.0)),
                margin: UiRect::left(Val::Px(12.0)),
                row_gap: Val::Px(6.0),
                align_self: AlignSelf::Center,
                ..default()
            },
            UiTransform::default(),
        ))
        .with_children(|p| {
            p.spawn(plate(&skin));
            // Фон станции (верстак, печь) поверх плашки, под содержимым.
            p.spawn(super::art::node(super::art::Slot::Craft));
            // Заголовок на железной табличке.
            match ui_skin.as_deref() {
                Some(us) => {
                    p.spawn((
                        Node { align_self: AlignSelf::FlexStart, padding: UiRect::axes(Val::Px(12.0), Val::Px(4.0)), ..default() },
                        us.sliced(&us.file.title),
                    ))
                    .with_children(|t| {
                        t.spawn((Text::new("Крафт"), fonts.text(24.0), TextColor(Color::WHITE)));
                    });
                    crate::ui_skin::spawn_close(p, us);
                }
                None => {
                    p.spawn((Text::new("Крафт"), fonts.text(24.0), TextColor(Color::WHITE)));
                }
            }
            p.spawn((
                StationLine,
                Text::new(""),
                fonts.text(14.0),
                TextColor(Color::srgb(0.75, 0.97, 1.0)),
            ));
            gauge = Some(super::art::spawn_gauge(p, &mut images));
            // Список и справа пиксельная полоса прокрутки.
            p.spawn(Node {
                flex_grow: 1.0,
                flex_basis: Val::Px(0.0),
                min_height: Val::Px(0.0),
                column_gap: Val::Px(4.0),
                ..default()
            })
            .with_children(|w| {
                w.spawn((
                    CraftList,
                    Node {
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(4.0),
                        overflow: Overflow::scroll_y(),
                        flex_grow: 1.0,
                        min_height: Val::Px(0.0),
                        ..default()
                    },
                    ScrollPosition::default(),
                    RelativeCursorPosition::default(),
                ));
                if let Some(us) = ui_skin.as_deref() {
                    w.spawn((ScrollTrack, Node { width: Val::Px(12.0), flex_shrink: 0.0, ..default() }, us.sliced(&us.file.scroll_track)))
                        .with_children(|t| {
                            t.spawn((
                                ScrollThumb,
                                Node { position_type: PositionType::Absolute, left: Val::Px(0.0), width: Val::Px(12.0), height: Val::Px(20.0), ..default() },
                                us.sliced(&us.file.scroll_thumb),
                            ));
                        });
                }
            });
        });
    });
    if let Some(g) = gauge {
        commands.insert_resource(g);
    }
}

/// Пересобирает список, когда меняется инвентарь или что рядом.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw(
    mut commands: Commands,
    ui: Res<InventoryUi>,
    inv: Res<Inventory>,
    near: Res<Near>,
    furnaces: Query<&Furnace>,
    list: Query<Entity, With<CraftList>>,
    mut line: Query<&mut Text, With<StationLine>>,
    rows: Query<(&RelativeCursorPosition, &Children), With<Row>>,
    mut bgs: Query<&mut ImageNode, With<RowBg>>,
    (skin, icons, fonts): (Option<Res<Skin>>, Option<Res<ItemIcons>>, Res<crate::style::Fonts>),
    (ui_skin, mouse): (Option<Res<crate::ui_skin::UiSkin>>, Res<ButtonInput<MouseButton>>),
    (pins, seen, rules): (Res<super::pins::Pins>, Res<crate::books::Discovered>, Res<crate::rules::Rules>),
    mut last: Local<Vec<u32>>,
) {
    let (Ok(list), Some(skin), Some(icons)) = (list.single(), skin, icons) else {
        return;
    };
    if !ui.open {
        return;
    }
    // Подсветка строки под мышью (со скином — своя картинка: светлая рамка, нажатая — янтарная).
    for (cur, kids) in &rows {
        for c in kids.iter() {
            if let Ok(mut img) = bgs.get_mut(c) {
                if let Some(us) = ui_skin.as_deref() {
                    let f = &us.file;
                    let s = match (cur.cursor_over(), mouse.pressed(MouseButton::Left)) {
                        (true, true) => &f.row_selected,
                        (true, false) => &f.row_hover,
                        _ => &f.row,
                    };
                    let want = us.img(&s.image);
                    if img.image != want {
                        img.image = want;
                    }
                    continue;
                }
                let k = if cur.cursor_over() { 1.0 } else { 0.86 };
                let tint = Color::srgba(k, k, k, img.color.alpha());
                if img.color != tint {
                    img.color = tint;
                }
            }
        }
    }
    let queue: u32 = near
        .furnace
        .and_then(|e| furnaces.get(e).ok())
        .map_or(0, |f| f.jobs.iter().map(|j| j.1).sum());
    let heat = near.furnace.and_then(|e| furnaces.get(e).ok()).map_or(0, |f| f.heat);
    let mut sig: Vec<u32> = pins.0.iter().filter_map(|p| RECIPES.iter().position(|r| r.out == *p)).map(|i| i as u32 + 5000).collect();
    let free = rules.creative();
    sig.extend([u32::from(free), seen.0.len() as u32, heat, u32::from(near.workbench), u32::from(near.furnace.is_some()), queue]);
    for r in RECIPES {
        for n in r.needs {
            sig.push(n.have_with(&inv, heat).min(999));
        }
    }
    if *last == sig {
        return;
    }
    *last = sig;
    if let Ok(mut t) = line.single_mut() {
        let mut here = Vec::new();
        if near.workbench {
            here.push("верстак");
        }
        if near.furnace.is_some() {
            here.push("печь");
        }
        t.0 = if here.is_empty() {
            "Рядом ничего нет: подойди к верстаку или печи".into()
        } else if queue > 0 {
            format!("Рядом: {} · в печи {queue} шт.", here.join(", "))
        } else {
            format!("Рядом: {}", here.join(", "))
        };
    }
    commands.entity(list).despawn_children();
    // Доступные сверху, потом те, где не хватает материалов, потом без нужной постройки.
    let mut order: Vec<(u8, usize)> = RECIPES
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let rank = if !near.has(r.at) {
                2
            } else if !free && !missing_with(&inv, r, heat).is_empty() {
                1
            } else {
                0
            };
            (rank, i)
        })
        .collect();
    // Показываем только то, что можно сделать прямо сейчас (просьба пользователя):
    // без нужной постройки или материалов рецепт не виден. Все рецепты — в книге рецептов.
    // Верёвка и верстак открыты с самого начала: видны всегда, даже без материалов.
    // У верстака и печи видны и открытые рецепты, на которые не хватает материалов: их можно закрепить.
    order.retain(|&(rank, i)| {
        let r = &RECIPES[i];
        // В креативе у станции открыто всё и материалы не нужны.
        // Плавка без печи и верстак у открытой печи — лишние строки, даже если рецепт открыт сразу.
        let shown = crate::books::Discovered::always(r.out) && (rank < 2 || r.at != Station::Furnace && !matches!(near.opened, Some((_, Station::Furnace))));
        free && rank == 0 || seen.recipe(r) && (rank == 0 || shown || rank == 1 && r.at != Station::Hand)
    });
    order.sort();
    commands.entity(list).with_children(|l| {
        if order.is_empty() {
            l.spawn((
                Text::new("Пока нечего сделать: собери материалы или подойди к верстаку и печи"),
                fonts.text(14.0),
                TextColor(Color::srgb(0.75, 0.85, 0.95)),
            ));
        }
        for (rank, i) in order {
            let r = &RECIPES[i];
            let lacks = if free { Vec::new() } else { missing_with(&inv, r, heat) };
            let alpha = if rank == 0 { 1.0 } else { 0.55 };
            l.spawn((
                Row(i),
                RelativeCursorPosition::default(),
                Node {
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(10.0),
                    padding: UiRect::axes(Val::Px(10.0), Val::Px(6.0)),
                    ..default()
                },
            ))
            .with_children(|row| {
                match ui_skin.as_deref() {
                    Some(us) => {
                        let mut img = us.sliced(&us.file.row);
                        img.color = Color::srgba(1.0, 1.0, 1.0, if rank == 0 { 1.0 } else { 0.7 });
                        row.spawn((
                            RowBg,
                            Node { position_type: PositionType::Absolute, left: Val::Px(0.0), top: Val::Px(0.0), width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() },
                            img,
                        ));
                    }
                    None => {
                        let bg = if rank == 0 { skin.button.clone() } else { skin.plate.clone() };
                        row.spawn((RowBg, plate_img(bg)));
                    }
                }
                row.spawn((
                    Node {
                        width: Val::Px(32.0),
                        height: Val::Px(32.0),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    ImageNode::new(icons.of(&r.stack()).clone()).with_color(Color::srgba(1.0, 1.0, 1.0, alpha)),
                ));
                row.spawn(Node {
                    flex_direction: FlexDirection::Column,
                    ..default()
                })
                .with_children(|col| {
                    let n = if r.count > 1 { format!(" ×{}", r.count) } else { String::new() };
                    col.spawn((
                        Text::new(format!("{}{n}{}", r.stack().name(), if pins.0.contains(&r.out) { " · закреплён" } else { "" })),
                        fonts.text(16.0),
                        TextColor(Color::srgba(1.0, 1.0, 1.0, alpha)),
                    ));
                    let needs: Vec<String> = r
                        .needs
                        .iter()
                        .map(|n| format!("{} {}/{}", n.name(), n.have_with(&inv, heat).min(999), n.count()))
                        .collect();
                    let (txt, color) = if rank == 2 {
                        (format!("Нужна постройка: {}", r.at.name()), Color::srgb(1.0, 0.75, 0.45))
                    } else if !lacks.is_empty() {
                        (needs.join(", "), Color::srgb(1.0, 0.62, 0.58))
                    } else {
                        let at = if r.at == Station::Hand { String::new() } else { format!(" · {}", r.at.name()) };
                        (format!("{}{at}", needs.join(", ")), Color::srgb(0.70, 1.0, 0.72))
                    };
                    col.spawn((Text::new(txt), fonts.text(13.0), TextColor(color)));
                });
            });
        }
    });
}

/// Окно крафта ровно по высоте окна инвентаря (его высоту задают клетки).
#[allow(clippy::type_complexity)]
pub(super) fn match_height(
    inv_box: Query<&ComputedNode, (With<PanelBox>, Without<CraftPanel>, Without<crate::inventory::catalog::CatalogPanel>)>,
    mut craft: Query<&mut Node, With<CraftPanel>>,
) {
    let (Some(b), Ok(mut node)) = (inv_box.iter().next(), craft.single_mut()) else {
        return;
    };
    let h = b.size().y * b.inverse_scale_factor();
    if h > 0.0 && node.height != Val::Px(h) {
        node.height = Val::Px(h);
    }
}

/// Пикселей прокрутки на один щелчок колеса.
const SCROLL_STEP: f32 = 48.0;

/// Колесо над списком рецептов листает его.
pub(super) fn scroll(
    ui: Res<InventoryUi>,
    mut wheel: MessageReader<bevy::input::mouse::MouseWheel>,
    mut list: Query<(&mut ScrollPosition, &RelativeCursorPosition, &ComputedNode, &Children), With<CraftList>>,
    nodes: Query<&ComputedNode, Without<CraftList>>,
) {
    let mut dy = 0.0;
    for ev in wheel.read() {
        dy -= match ev.unit {
            bevy::input::mouse::MouseScrollUnit::Line => ev.y * SCROLL_STEP,
            bevy::input::mouse::MouseScrollUnit::Pixel => ev.y,
        };
    }
    let Ok((mut pos, cur, node, kids)) = list.single_mut() else {
        return;
    };
    if !ui.open || dy == 0.0 || !cur.cursor_over() {
        return;
    }
    // Сколько можно прокрутить: высота строк минус видимая высота (в логических пикселях).
    let scale = node.inverse_scale_factor();
    let content: f32 = kids.iter().filter_map(|c| nodes.get(c).ok()).map(|n| n.size().y * scale + 4.0).sum();
    let max = (content - node.size().y * scale).max(0.0);
    pos.0.y = (pos.0.y + dy).clamp(0.0, max);
}

/// Бегунок полосы прокрутки: размер — видимая доля списка, место — доля прокрутки (по 2 точки).
#[allow(clippy::type_complexity)]
pub(super) fn scrollbar(
    list: Query<(&ScrollPosition, &ComputedNode, &Children), With<CraftList>>,
    nodes: Query<&ComputedNode, (Without<CraftList>, Without<ScrollTrack>)>,
    track: Query<&ComputedNode, With<ScrollTrack>>,
    mut thumb: Query<(&mut Node, &mut Visibility), With<ScrollThumb>>,
) {
    let (Ok((pos, node, kids)), Ok(tr), Ok((mut th, mut vis))) = (list.single(), track.single(), thumb.single_mut()) else {
        return;
    };
    let s = node.inverse_scale_factor();
    let view = node.size().y * s;
    let content: f32 = kids.iter().filter_map(|c| nodes.get(c).ok()).map(|n| n.size().y * s + 4.0).sum();
    let track_h = tr.size().y * tr.inverse_scale_factor();
    if content <= view + 1.0 || track_h < 8.0 {
        vis.set_if_neq(Visibility::Hidden);
        return;
    }
    vis.set_if_neq(Visibility::Inherited);
    let h = (track_h * view / content).clamp(16.0, track_h);
    let max = (content - view).max(1.0);
    let top = ((track_h - h) * (pos.0.y / max).clamp(0.0, 1.0) / 2.0).floor() * 2.0;
    let (hv, tv) = (Val::Px((h / 2.0).floor() * 2.0), Val::Px(top));
    if th.height != hv || th.top != tv {
        th.height = hv;
        th.top = tv;
    }
}

/// ЛКМ по рецепту — сделать, ПКМ — закрепить.
pub(super) fn clicks(
    ui: Res<InventoryUi>,
    mouse: Res<ButtonInput<MouseButton>>,
    rows: Query<(&Row, &RelativeCursorPosition)>,
    mut req: MessageWriter<CraftRequest>,
    (mut pins, mut notice): (ResMut<super::pins::Pins>, ResMut<crate::inventory::Notice>),
) {
    let pin = mouse.just_pressed(MouseButton::Right);
    if !ui.open || !(pin || mouse.just_pressed(MouseButton::Left)) || ui.cursor.is_some() {
        return;
    }
    for (row, cur) in &rows {
        if cur.cursor_over() {
            if pin {
                pins.click(RECIPES[row.0].out, &mut notice);
            } else {
                req.write(CraftRequest(row.0));
            }
        }
    }
}
