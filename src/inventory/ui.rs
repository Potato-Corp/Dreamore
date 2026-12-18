//! Интерфейс инвентаря в стиле подсветки блока из режима строительства у референса (docs/ART.md):
//! квадратные клетки с бирюзовой заливкой, светящейся бело-бирюзовой рамкой, выбранная ярче.
//! Окно рюкзака в том же стиле: клетки 3x9 и ряд хотбара под ними.

use super::{DropItem, HOTBAR, Inventory, InventoryUi, Item, SLOTS, Stack, click, icons, skin};
use skin::{CellLook, Skin};
use crate::chat::ChatState;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::ui::RelativeCursorPosition;
use bevy::window::PrimaryWindow;

mod juice;

pub(crate) const SLOT: f32 = 56.0;
/// Иконка 24x24, в клетке ровно x2.
pub(crate) const ICON: f32 = 48.0;
/// Клетки стоят вплотную: их белые рамки складываются в сетку, как у светящегося блока.
const GAP: f32 = 0.0;
/// Сколько секунд видно название выбранного предмета (последние 0,3 с тает).
const LABEL_SECS: f32 = 1.2;
/// Как часто по блестящей иконке пробегает блик, с, и скорость кадров блика.
const GLINT_PERIOD: f32 = 3.2;
const GLINT_FPS: f32 = 16.0;

/// Цвета «строительной» подсветки.
/// Карточка и уведомления: тёмная бирюза с белой рамкой, без скруглений.
const PLATE: Color = Color::srgba(0.03, 0.24, 0.28, 0.80);
const PLATE_EDGE: Color = Color::srgba(0.75, 1.0, 1.0, 0.92);

/// Пиксельная плашка (см. `skin`): режется на 9 частей. Ставится первым ребёнком на всю
/// рамку родителя: картинка самого узла рисовалась бы внутри отступов.
pub(crate) fn plate(skin: &Skin) -> impl Bundle {
    plate_img(skin.plate.clone())
}

/// То же с любой картинкой (кнопка).
pub(crate) fn plate_img(image: Handle<Image>) -> impl Bundle {
    (
        PlateBg,
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(0.0),
            top: Val::Px(0.0),
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            ..default()
        },
        skin::sliced(image),
    )
}

/// Фон-плашка (ребёнок окна, хотбара или названия).
#[derive(Component)]
struct PlateBg;

#[derive(Resource)]
pub struct ItemIcons(pub HashMap<Item, Handle<Image>>, HashMap<(Item, u8), Handle<Image>>);

impl ItemIcons {
    /// Иконка стопки: у инструмента — по материалу лезвия, у удочки — ствола.
    pub fn of(&self, s: &Stack) -> &Handle<Image> {
        let part = if s.item == Item::FishingRod { super::mods::SHAFT } else { super::mods::BLADE };
        self.1.get(&(s.item, s.mods.parts[part])).unwrap_or(&self.0[&s.item])
    }
}

/// Картинка с перекрашенным лезвием (у удочки — стволом) под материал.
fn tinted(src: &Image, rod: bool, level: u8, base: [f32; 3]) -> Option<Image> {
    use super::mods::{Material, recolor, top_pattern};
    let mut img = src.convert(bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb)?;
    let w = img.width().max(1) as i32;
    // Ствол выше золота — гранёный камень, у двух высших их рисунок (как у модели, `models::tint_rod`).
    let m = Material::of(level);
    let gem = rod && m.blade_ok() && m.rank() > Material::Gold.rank();
    for (i, p) in img.data.as_mut()?.as_chunks_mut::<4>().0.iter_mut().enumerate().filter(|(_, p)| p[3] > 0) {
        let c = [p[0], p[1], p[2]].map(|v| v as f32 / 255.0);
        // Дерево ствола: тёплый цвет, но не красная шишечка и не тёмная обводка.
        let hit = if rod { c[0] > c[2] + 0.15 && c[1] > c[0] * 0.55 && c[0] > 0.3 } else { super::mods::is_steel(c) };
        if hit {
            let (x, y) = (i as i32 % w, i as i32 / w);
            let n = if gem {
                let l = (c[0] + c[1] + c[2]) / 3.0;
                let c = if (x - y).rem_euclid(3) == 0 { [(l + 0.35).min(1.0); 3] } else { [l; 3] };
                top_pattern(level, bevy::math::IVec3::new(x, y, 0), c).unwrap_or_else(|| recolor(c, base))
            } else {
                recolor(c, base)
            };
            for k in 0..3 {
                p[k] = (n[k].min(1.0) * 255.0).round() as u8;
            }
        }
    }
    img.sampler = bevy::image::ImageSampler::nearest();
    Some(img)
}

/// Кнопка рядом с окном: клик по ней с вещью у курсора вещь не выбрасывает.
#[derive(Component)]
pub(crate) struct SideButton;

/// Кадры блика блестящих предметов.
#[derive(Resource)]
struct IconGlint(HashMap<Item, Vec<Handle<Image>>>);

/// Какой кадр блика показать в клетке `index` сейчас (None — обычная иконка).
fn glint_frame(now: f32, index: usize) -> Option<usize> {
    let phase = (now + index as f32 * 0.53).rem_euclid(GLINT_PERIOD);
    let k = (phase * GLINT_FPS) as usize;
    (k < icons::GLINT_FRAMES).then_some(k)
}

#[derive(Resource, Clone)]
struct UiFont(Handle<Font>);

/// Клетка: какой номер инвентаря показывает и где стоит (хотбар внизу или окно).
#[derive(Component)]
#[require(crate::cursor::Clickable)]
pub(crate) struct SlotView {
    pub(crate) index: usize,
    pub(crate) panel: bool,
}

#[derive(Component)]
struct SlotIcon;

#[derive(Component)]
struct SlotCount;

/// Подпрыгивание клетки хотбара.
#[derive(Component, Default)]
struct SlotAnim {
    bump: f32,
}

#[derive(Component)]
pub(crate) struct HotbarRoot;

#[derive(Component)]
pub(crate) struct PanelRoot;

#[derive(Component)]
pub(crate) struct PanelBox;

#[derive(Component)]
struct ItemLabel;

#[derive(Component)]
struct CursorStack;

#[derive(Component)]
struct Tooltip;

/// Строки карточки предмета: 0 название, 1 тип, 3 прочность или количество (описание убрано).
#[derive(Component)]
struct TipLine(u8);

/// Полоска прочности под иконкой.
#[derive(Component)]
struct SlotWear;

/// Красный крестик над второй рукой (только в креативе): вещь с курсора удаляется, Shift + клик чистит инвентарь.
#[derive(Component)]
#[require(crate::cursor::Clickable)]
pub(crate) struct TrashButton;

/// Кнопка «Сортировать» в окне инвентаря.
#[derive(Component)]
#[require(crate::cursor::Clickable)]
pub(crate) struct SortButton;

/// Всплывающие справа уведомления о полученном: (предмет, сколько, возраст).
#[derive(Resource, Default)]
struct Toasts(Vec<(Item, u32, f32)>);

#[derive(Component)]
struct ToastRow(usize);

#[derive(Component)]
struct ToastIcon;

#[derive(Component)]
struct ToastText;

/// Сколько секунд видно уведомление.
const TOAST_SECS: f32 = 3.5;
const TOASTS: usize = 5;

pub struct InventoryUiPlugin;

impl Plugin for InventoryUiPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Toasts>()
            .add_plugins((juice::InventoryJuicePlugin, super::catalog::plugin))
            .add_systems(Update, (draw_toasts.after(fly_pickups), count_outline))
            .add_systems(Startup, spawn_ui).add_systems(
            Update,
            (
                show_chest,
                trash_view,
                panel_clicks,
                super::catalog::clicks,
                crate::anvil::clicks,
                (crate::anvil::refresh, crate::building::crafting_ui::clicks, crate::building::crafting_ui::refresh).chain(),
                draw_slots,
                animate_hotbar,
                slide_hotbar,
                item_label,
                animate_panel,
                follow_cursor,
                food_bar_update,
                spawn_pickups,
                fly_pickups,
            )
                .chain(),
        );
    }
}

fn text_font(font: &UiFont, size: f32) -> TextFont {
    crate::style::pixel_text(font.0.clone(), size)
}

#[derive(Component)]
struct LabelPlate;

fn spawn_ui(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    ui_fonts: Res<crate::style::Fonts>,
    asset_server: Res<AssetServer>,
    atlas: Res<crate::icon_atlas::IconAtlas>,
) {
    // Иконки: атлас (tools/build_icons.py из assets/icons_src), стальные инструменты — свои PNG 24×24
    // из assets/textures/icons, остальное — запасные из кода (icons.rs).
    let root = std::env::var_os("BEVY_ASSET_ROOT").map_or_else(|| std::path::PathBuf::from("."), std::path::PathBuf::from);
    let plain: HashMap<Item, Handle<Image>> =
        Item::all()
            .into_iter()
            .map(|i| {
                let rel = format!("textures/icons/{}.png", i.id());
                let h = if let Some(h) = atlas.by_id.get(i.id()) {
                    h.clone()
                } else if root.join("assets").join(&rel).exists() {
                    asset_server.load(rel)
                } else {
                    images.add(icons::icon(i))
                };
                (i, h)
            })
            .collect();
    let mut variants = HashMap::default();
    for item in Item::all().into_iter().filter(|i| i.noun().is_some()) {
        let rod = item == Item::FishingRod;
        let src = match atlas.by_id.get(item.id()) {
            Some(h) => images.get(h).cloned(),
            None => std::fs::read(root.join(format!("assets/textures/icons/{}.png", item.id()))).ok().and_then(|b| {
                Image::from_buffer(
                    &b,
                    bevy::image::ImageType::Extension("png"),
                    bevy::image::CompressedImageFormats::NONE,
                    true,
                    bevy::image::ImageSampler::nearest(),
                    bevy::asset::RenderAssetUsages::default(),
                )
                .ok()
            }),
        };
        let Some(src) = src else {
            continue;
        };
        // Картинка по материалу лезвия (у удочки — ствола): панцирь туда не ставится.
        for m in super::mods::Material::BLADES {
            let base = if rod && m.level() > 0 { Some(m.tint().unwrap_or([0.72, 0.76, 0.82])) } else if rod { None } else { m.tint() };
            // Свой силуэт у дерева и трёх верхних материалов, остальное — перекрашенная картинка.
            let shaped = if rod { None } else { icons::tool_art::icon(item, m.level()) };
            let own = shaped.or_else(|| base.and_then(|b| tinted(&src, rod, m.level(), b)));
            if let Some(img) = own {
                variants.insert((item, m.level()), images.add(img));
            }
        }
    }
    // Хомячок в ведре — своей раскраски.
    for n in 1..5u8 {
        if let Some(h) = atlas.by_id.get(&format!("hamster_bucket_{n}")) {
            variants.insert((Item::HamsterBucket, n), h.clone());
        }
    }
    let icons = ItemIcons(plain, variants);
    let glint = IconGlint(
        Item::all()
            .into_iter()
            // У PNG-иконок и иконок атласа блика из кода нет (он рисовал бы старую иконку).
            .filter(|i| !atlas.by_id.contains_key(i.id()) && !root.join("assets").join(format!("textures/icons/{}.png", i.id())).exists())
            .map(|i| (i, icons::glint_frames(i).into_iter().map(|f| images.add(f)).collect()))
            .collect(),
    );
    commands.insert_resource(glint);
    let font = UiFont(ui_fonts.bold.clone());
    let skin = Skin::new(&mut images);
    let skin = &skin;

    // Хотбар и название предмета над ним.
    commands
        .spawn((
            HotbarRoot,
            Node {
                position_type: PositionType::Absolute,
                bottom: Val::Px(14.0),
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: Val::Px(8.0),
                ..default()
            },
            GlobalZIndex(6),
        ))
        .with_children(|root| {
            root.spawn((
                LabelPlate,
                Node {
                    padding: UiRect::axes(Val::Px(14.0), Val::Px(6.0)),
                    ..default()
                },
            ))
            .with_children(|p| {
                p.spawn(plate(skin));
                p.spawn((
                    ItemLabel,
                    Text::new(""),
                    text_font(&font, 16.0),
                    TextColor(Color::WHITE),
                    TextLayout::justify(Justify::Center),
                ));
            });
            root.spawn((
                Node {
                    column_gap: Val::Px(GAP),
                    padding: UiRect::all(Val::Px(8.0)),
                    ..default()
                },
            ))
            .with_children(|row| {
                off_slot(row, skin, &font, false);
                row.spawn(plate(skin));
                for i in 0..HOTBAR {
                    slot(row, skin, &font, i, false);
                }
            });
        });

    // Окно инвентаря поверх затемнения.
    commands
        .spawn((
            PanelRoot,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(Color::NONE),
            Visibility::Hidden,
            GlobalZIndex(7),
        ))
        .with_children(|root| {
            root.spawn((
                PanelBox,
                Node {
                    flex_direction: FlexDirection::Column,
                    padding: UiRect::all(Val::Px(20.0)),
                    row_gap: Val::Px(GAP),
                    ..default()
                },
                UiTransform::default(),
                RelativeCursorPosition::default(),
            ))
            .with_children(|panel| {
                panel.spawn(plate(skin));
                // Фон станции (сундук) поверх плашки, под содержимым.
                panel.spawn(crate::craft::art::node(crate::craft::art::Slot::Inventory));
                // Открытый сундук: две строки клеток над инвентарём (видны, только пока сундук открыт).
                panel
                    .spawn((
                        ChestSection,
                        UiTransform::default(),
                        crate::craft::art::ChestRows,
                        Node {
                            flex_direction: FlexDirection::Column,
                            row_gap: Val::Px(GAP),
                            margin: UiRect::bottom(Val::Px(14.0)),
                            display: Display::None,
                            ..default()
                        },
                    ))
                    .with_children(|sec| {
                        sec.spawn((
                            ChestTitle,
                            Text::new("Сундук"),
                            ui_fonts.text(24.0),
                            TextColor(Color::WHITE),
                            Node {
                                margin: UiRect::bottom(Val::Px(6.0)),
                                ..default()
                            },
                        ));
                        for r in 0..crate::inventory::CHEST_SLOTS / HOTBAR {
                            sec.spawn(Node {
                                column_gap: Val::Px(GAP),
                                ..default()
                            })
                            .with_children(|row| {
                                for c in 0..HOTBAR {
                                    slot(row, skin, &font, SLOTS + r * HOTBAR + c, true);
                                }
                            });
                        }
                    });
                // Открытая наковальня: две клетки, под ними результат, подсказка.
                panel
                    .spawn((
                        crate::anvil::AnvilPart,
                        Node {
                            flex_direction: FlexDirection::Column,
                            align_items: AlignItems::Center,
                            margin: UiRect::bottom(Val::Px(12.0)),
                            display: Display::None,
                            ..default()
                        },
                    ))
                    .with_children(|sec| {
                        sec.spawn((
                            Text::new("Наковальня"),
                            ui_fonts.text(24.0),
                            TextColor(Color::WHITE),
                            Node { align_self: AlignSelf::FlexStart, margin: UiRect::bottom(Val::Px(6.0)), ..default() },
                        ));
                        sec.spawn(Node { column_gap: Val::Px(16.0), align_items: AlignItems::Center, ..default() }).with_children(|row| {
                            slot(row, skin, &font, super::ANVIL, true);
                            row.spawn((Text::new("+"), ui_fonts.text(24.0), TextColor(Color::WHITE)));
                            slot(row, skin, &font, super::ANVIL + 1, true);
                        });
                        sec.spawn((
                            Node { width: Val::Px(36.0), height: Val::Px(36.0), ..default() },
                            ImageNode::new(atlas.by_id.get("anvil_arrow").cloned().unwrap_or_default()),
                        ));
                        slot(sec, skin, &font, super::ANVIL_OUT, true);
                        crate::anvil::spawn_hint(sec, skin, &ui_fonts, &icons);
                    });
                // Открытый костёр: решётка на 4 куска, шкала дров, подсказка.
                panel
                    .spawn((
                        crate::qol::campfire::FirePart,
                        Node {
                            flex_direction: FlexDirection::Column,
                            align_items: AlignItems::Center,
                            margin: UiRect::bottom(Val::Px(12.0)),
                            display: Display::None,
                            ..default()
                        },
                    ))
                    .with_children(|sec| {
                        sec.spawn((
                            Text::new("Костёр"),
                            ui_fonts.text(24.0),
                            TextColor(Color::WHITE),
                            Node { align_self: AlignSelf::FlexStart, margin: UiRect::bottom(Val::Px(6.0)), ..default() },
                        ));
                        sec.spawn(Node { column_gap: Val::Px(16.0), ..default() }).with_children(|row| {
                            for i in 0..super::FIRE_SLOTS {
                                row.spawn(Node { flex_direction: FlexDirection::Column, align_items: AlignItems::Center, ..default() }).with_children(|c| {
                                    slot(c, skin, &font, super::FIRE + i, true);
                                    crate::qol::campfire::spawn_cook_bar(c, i);
                                });
                            }
                        });
                        crate::qol::campfire::spawn_fuel(sec, skin, &ui_fonts);
                    });
                let arrow = atlas.by_id.get("anvil_arrow").cloned().unwrap_or_default();
                crate::building::crafting_ui::spawn(panel, skin, &ui_fonts, &icons, arrow, &|p, i| slot(p, skin, &font, i, true));
                crate::anvil::spawn_buttons(panel, skin, &ui_fonts, &icons, &atlas);
                crate::craft::ring::spawn_arrows(panel, skin, &atlas);
                // Заголовок и кнопка сортировки.
                panel
                    .spawn(Node {
                        justify_content: JustifyContent::SpaceBetween,
                        align_items: AlignItems::Center,
                        margin: UiRect::bottom(Val::Px(6.0)),
                        ..default()
                    })
                    .with_children(|head| {
                        head.spawn((
                            Text::new("Инвентарь"),
                            ui_fonts.text(24.0),
                            TextColor(Color::WHITE),
                        ));
                        crate::qol::chest_buttons::spawn(head, skin, &ui_fonts, &atlas);
                        head.spawn((
                            SortButton,
                            RelativeCursorPosition::default(),
                            Node {
                                padding: UiRect::axes(Val::Px(14.0), Val::Px(6.0)),
                                ..default()
                            },
                        ))
                        .with_children(|b| {
                            b.spawn(plate_img(skin.button.clone()));
                            b.spawn((Text::new("Сортировать"), ui_fonts.text(16.0), TextColor(Color::WHITE)));
                        });
                    });
                for r in 0..3 {
                    panel
                        .spawn(Node {
                            column_gap: Val::Px(GAP),
                            ..default()
                        })
                        .with_children(|row| {
                            for c in 0..HOTBAR {
                                slot(row, skin, &font, HOTBAR + r * HOTBAR + c, true);
                            }
                        });
                }
                panel
                    .spawn(Node {
                        column_gap: Val::Px(GAP),
                        margin: UiRect::top(Val::Px(10.0)),
                        ..default()
                    })
                    .with_children(|row| {
                        off_slot(row, skin, &font, true);
                        for c in 0..HOTBAR {
                            slot(row, skin, &font, c, true);
                        }
                    });
            });
        });

    // Стопка, которую тащит курсор, и подсказка с названием.
    commands
        .spawn((
            CursorStack,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Px(SLOT),
                height: Val::Px(SLOT),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            Visibility::Hidden,
            GlobalZIndex(9),
        ))
        .with_children(|c| {
            icon_and_count(c, &font);
        });
    // Карточка предмета под мышью.
    commands
        .spawn((
            Tooltip,
            Node {
                position_type: PositionType::Absolute,
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(3.0),
                max_width: Val::Px(460.0),
                padding: UiRect::axes(Val::Px(12.0), Val::Px(8.0)),
                border: UiRect::all(Val::Px(2.0)),
                                ..default()
            },
            // Светлый фон (2026-12-04), свечение рамки приглушено (просьба 2026-12-05).
            BackgroundColor(Color::srgba(0.07, 0.20, 0.24, 0.96)),
            BorderColor::all(Color::srgba(0.6, 0.88, 0.92, 0.8)),
            BoxShadow::new(Color::srgba(0.45, 0.95, 1.0, 0.12), Val::Px(0.0), Val::Px(0.0), Val::Px(0.0), Val::Px(5.0)),
            Visibility::Hidden,
            GlobalZIndex(8),
        ))
        .with_children(|t| {
            for (k, size) in [(0u8, 24.0), (1, 16.0), (2, 16.0), (3, 16.0)] {
                t.spawn((TipLine(k), Text::new(""), ui_fonts.text(size), TextColor(Color::WHITE)));
            }
            food_bar(t);
        });
    // Уведомления о полученном — справа, столбиком.
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(14.0),
                top: Val::Percent(43.0),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::FlexEnd,
                row_gap: Val::Px(6.0),
                ..default()
            },
            GlobalZIndex(6),
        ))
        .with_children(|col| {
            for i in 0..TOASTS {
                col.spawn((
                    ToastRow(i),
                    Node {
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(8.0),
                        padding: UiRect::new(Val::Px(6.0), Val::Px(14.0), Val::Px(4.0), Val::Px(4.0)),
                        border: UiRect::all(Val::Px(2.0)),
                                                ..default()
                    },
                    BackgroundColor(PLATE),
                    BorderColor::all(PLATE_EDGE),
                    UiTransform::default(),
                    Visibility::Hidden,
                ))
                .with_children(|r| {
                    r.spawn((
                        ToastIcon,
                        Node {
                            width: Val::Px(24.0),
                            height: Val::Px(24.0),
                            ..default()
                        },
                        ImageNode::default(),
                    ));
                    r.spawn((ToastText, Text::new(""), ui_fonts.text(16.0), TextColor(Color::WHITE)));
                });
            }
        });

    commands.insert_resource(skin.clone());
    commands.insert_resource(icons);
    commands.insert_resource(font);
}

/// Часть окна с клетками сундука.
#[derive(Component)]
pub(crate) struct ChestSection;

#[derive(Component)]
pub(crate) struct ChestTitle;

/// Показывает клетки сундука, пока он открыт.
fn show_chest(ui: Res<InventoryUi>, chest: Res<crate::inventory::ChestView>, mut q: Query<&mut Node, With<ChestSection>>) {
    if ui.closing() {
        return;
    }
    let want = if chest.open.is_some() { Display::Flex } else { Display::None };
    for mut n in &mut q {
        if n.display != want {
            n.display = want;
        }
    }
}

fn slot(parent: &mut ChildSpawnerCommands, skin: &Skin, font: &UiFont, index: usize, panel: bool) {
    let mut e = parent.spawn((
        SlotView { index, panel },
        Node {
            width: Val::Px(SLOT),
            height: Val::Px(SLOT),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        ImageNode::new(skin.normal.clone()),
        UiTransform::default(),
        RelativeCursorPosition::default(),
    ));
    if !panel {
        e.insert(SlotAnim::default());
    }
    e.with_children(|s| icon_and_count(s, font));
}

/// Клетка второй руки слева от хотбара: своя плашка и буква клавиши обмена.
fn off_slot(row: &mut ChildSpawnerCommands, skin: &Skin, font: &UiFont, panel: bool) {
    // В окне клетка стоит левее рамки, у хотбара — вровень с ним.
    let (gap, top) = if panel { (38.0, -8.0) } else { (14.0, 0.0) };
    row.spawn(Node {
        position_type: PositionType::Absolute,
        left: Val::Px(-(SLOT + 16.0) - gap),
        top: Val::Px(top),
        padding: UiRect::all(Val::Px(8.0)),
        ..default()
    })
    .with_children(|b| {
        b.spawn(plate(skin));
        if panel {
            trash_button(b);
        }
        slot(b, skin, font, super::OFF, panel);
        b.spawn((
            crate::qol::offhand::KeyHint,
            Text::new(""),
            text_font(font, 16.0),
            TextColor(Color::srgb(0.82, 0.9, 1.0)),
            BackgroundColor(Color::srgba(0.05, 0.06, 0.1, 0.85)),
            Node { position_type: PositionType::Absolute, right: Val::Px(2.0), top: Val::Px(-10.0), padding: UiRect::horizontal(Val::Px(5.0)), ..default() },
            ZIndex(3),
        ));
    });
}

/// Крестик — две повёрнутые полоски на тёмно-красной плашке.
fn trash_button(b: &mut ChildSpawnerCommands) {
    b.spawn((
        TrashButton,
        SideButton,
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(8.0),
            bottom: Val::Percent(100.0),
            width: Val::Px(SLOT),
            height: Val::Px(SLOT),
            margin: UiRect::bottom(Val::Px(6.0)),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            border: UiRect::all(Val::Px(3.0)),
            display: Display::None,
            ..default()
        },
        BackgroundColor(Color::srgb(0.32, 0.06, 0.07)),
        BorderColor::all(Color::srgb(0.12, 0.02, 0.03)),
        RelativeCursorPosition::default(),
    ))
    .with_children(|x| {
        // Пиксельный крестик 8×8: светлые клетки на диагоналях, тень снизу-справа.
        const N: i32 = 8;
        const PX: f32 = 4.0;
        let on = |c: i32, r: i32| (0..N).contains(&c) && (0..N).contains(&r) && (c - r == 0 || c - r == 1 || c + r == N - 1 || c + r == N);
        for r in -1..=N {
            for c in -1..=N {
                let color = if on(c, r) {
                    if c < N / 2 && r < N / 2 || c >= N / 2 && r < N / 2 && c + r < N { Color::srgb(1.0, 0.42, 0.36) } else { Color::srgb(0.92, 0.18, 0.16) }
                } else if on(c - 1, r - 1) {
                    Color::srgb(0.12, 0.02, 0.03)
                } else {
                    continue;
                };
                x.spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px((SLOT - 6.0 - N as f32 * PX) / 2.0 + c as f32 * PX),
                        top: Val::Px((SLOT - 6.0 - N as f32 * PX) / 2.0 + r as f32 * PX),
                        width: Val::Px(PX),
                        height: Val::Px(PX),
                        ..default()
                    },
                    BackgroundColor(color),
                ));
            }
        }
    });
}

/// Крестик виден только в креативе и светлеет под мышью.
fn trash_view(rules: Res<crate::rules::Rules>, mut q: Query<(&mut Node, &mut BackgroundColor, &RelativeCursorPosition), With<TrashButton>>) {
    for (mut n, mut bg, c) in &mut q {
        let want = if rules.creative() { Display::Flex } else { Display::None };
        if n.display != want {
            n.display = want;
        }
        let col = if c.cursor_over() { Color::srgb(0.5, 0.1, 0.1) } else { Color::srgb(0.32, 0.06, 0.07) };
        if bg.0 != col {
            bg.0 = col;
        }
    }
}

fn icon_and_count(parent: &mut ChildSpawnerCommands, font: &UiFont) {
    parent.spawn((
        SlotIcon,
        Node {
            width: Val::Px(ICON),
            height: Val::Px(ICON),
            ..default()
        },
        ImageNode::default(),
        Visibility::Hidden,
    ));
    // Полоска прочности (видна, когда инструмент уже поизносился).
    parent.spawn((
        SlotWear,
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(6.0),
            bottom: Val::Px(4.0),
            width: Val::Px(0.0),
            height: Val::Px(4.0),
            ..default()
        },
        BackgroundColor(Color::srgb(0.3, 1.0, 0.4)),
        Outline::new(Val::Px(1.0), Val::Px(0.0), Color::srgba(0.0, 0.0, 0.0, 0.7)),
        Visibility::Hidden,
    ));
    // Число мелким пиксельным шрифтом в левом верхнем углу, как у референса, с обводкой:
    // 4 тёмные копии со сдвигом на 2 точки (у Bevy нет обводки текста), текст копирует `count_outline`.
    let main = parent
        .spawn((
            SlotCount,
            Text::new(""),
            text_font(font, 16.0),
            TextColor(Color::WHITE),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(4.0),
                top: Val::Px(0.0),
                ..default()
            },
            ZIndex(2),
        ))
        .id();
    for (dx, dy) in [(-2.0, 0.0), (2.0, 0.0), (0.0, -2.0), (0.0, 2.0)] {
        parent.spawn((
            CountOutline(main),
            Text::new(""),
            text_font(font, 16.0),
            TextColor(Color::srgb(0.04, 0.05, 0.09)),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(4.0 + dx),
                top: Val::Px(dy),
                ..default()
            },
            ZIndex(1),
        ));
    }
}

/// Тёмная копия числа в клетке (обводка).
#[derive(Component)]
struct CountOutline(Entity);

fn count_outline(main: Query<&Text, With<SlotCount>>, mut outlines: Query<(&CountOutline, &mut Text), Without<SlotCount>>) {
    for (o, mut t) in &mut outlines {
        if let Ok(m) = main.get(o.0)
            && t.0 != m.0
        {
            t.0.clone_from(&m.0);
        }
    }
}

type IconQuery<'w, 's> = Query<
    'w,
    's,
    (&'static mut ImageNode, &'static mut Visibility),
    (
        With<SlotIcon>,
        Without<SlotView>,
        Without<CursorStack>,
        Without<Tooltip>,
    ),
>;
type CountQuery<'w, 's> = Query<'w, 's, &'static mut Text, (With<SlotCount>, Without<Tooltip>, Without<TipLine>)>;
type WearQuery<'w, 's> = Query<
    'w,
    's,
    (&'static mut Node, &'static mut BackgroundColor, &'static mut Visibility),
    (
        With<SlotWear>,
        Without<SlotIcon>,
        Without<SlotView>,
        Without<CursorStack>,
        Without<Tooltip>,
    ),
>;

/// Показывает в иконке и счётчике стопку (или пустоту). Пишет только изменения.
#[allow(clippy::too_many_arguments)]
fn show_stack(
    stack: Option<Stack>,
    frame: Option<usize>,
    glint: &IconGlint,
    children: &Children,
    icons: &ItemIcons,
    icon_q: &mut IconQuery,
    count_q: &mut CountQuery,
    wear_q: &mut WearQuery,
) {
    for child in children.iter() {
        if let Ok((mut node, mut bg, mut vis)) = wear_q.get_mut(child) {
            // Полоска только у поношенного: длина — остаток, цвет от зелёного к красному.
            match stack.filter(|s| s.wear > 0).and_then(|s| s.durability()) {
                Some(d) => {
                    node.width = Val::Px(((SLOT - 16.0) * d).round());
                    bg.0 = Color::srgb((2.0 * (1.0 - d)).min(1.0), (2.0 * d).min(1.0), 0.2);
                    vis.set_if_neq(Visibility::Inherited);
                }
                None => {
                    vis.set_if_neq(Visibility::Hidden);
                }
            }
        }
        if let Ok((mut img, mut vis)) = icon_q.get_mut(child) {
            match stack {
                Some(s) => {
                    let h = frame
                        .and_then(|k| glint.0.get(&s.item).and_then(|f| f.get(k)))
                        .unwrap_or(icons.of(&s));
                    if img.image != *h {
                        img.image = h.clone();
                    }
                    vis.set_if_neq(Visibility::Inherited);
                }
                None => {
                    vis.set_if_neq(Visibility::Hidden);
                }
            }
        }
        if let Ok(mut text) = count_q.get_mut(child) {
            let want = match stack {
                Some(s) if s.count > 1 => s.count.to_string(),
                _ => String::new(),
            };
            if text.0 != want {
                text.0 = want;
            }
        }
    }
}

#[allow(clippy::type_complexity)]
#[allow(clippy::too_many_arguments)]
fn draw_slots(
    time: Res<Time>,
    inv: Res<Inventory>,
    chest: Res<crate::inventory::ChestView>,
    icons: Res<ItemIcons>,
    glint: Res<IconGlint>,
    mut slots: Query<(
        &SlotView,
        &Children,
        &RelativeCursorPosition,
        &mut ImageNode,
    )>,
    mut icon_q: IconQuery,
    mut count_q: CountQuery,
    mut wear_q: WearQuery,
    skin: Res<Skin>,
) {
    let now = time.elapsed_secs();
    for (view, children, cursor, mut img) in &mut slots {
        show_stack(
            crate::inventory::slot_at(&inv, &chest, view.index),
            glint_frame(now, view.index + if view.panel { 40 } else { 0 }),
            &glint,
            children,
            &icons,
            &mut icon_q,
            &mut count_q,
            &mut wear_q,
        );
        let selected = view.index == inv.selected;
        let hover = view.panel && cursor.cursor_over();
        let look = if selected {
            CellLook::Selected
        } else if hover {
            CellLook::Hover
        } else {
            CellLook::Normal
        };
        let want = skin.cell(look);
        if img.image != want {
            img.image = want;
        }
    }
}

/// Клетка хотбара коротко подпрыгивает (на целые пиксели), когда в неё прилетел предмет или её выбрали.
fn animate_hotbar(
    time: Res<Time>,
    inv: Res<Inventory>,
    mut last: Local<Option<usize>>,
    mut slots: Query<(&SlotView, &mut SlotAnim, &mut UiTransform)>,
) {
    let dt = time.delta_secs();
    let changed = *last != Some(inv.selected);
    *last = Some(inv.selected);
    for (view, mut a, mut tf) in &mut slots {
        let selected = view.index == inv.selected;
        if changed && selected {
            a.bump = 1.0;
        }
        a.bump = (a.bump - dt * 6.0).max(0.0);
        let pop = ((a.bump * std::f32::consts::PI).sin() * 4.0).round();
        let want = UiTransform {
            translation: Val2::px(0.0, -pop),
            ..default()
        };
        if *tf != want {
            *tf = want;
        }
    }
}

/// Появление в мире: хотбар выезжает снизу после подъёма камеры (`DeathState::hotbar_raise`).
fn slide_hotbar(death: Res<crate::death_system::DeathState>, mut root: Query<&mut UiTransform, With<HotbarRoot>>) {
    let drop = ((1.0 - death.hotbar_raise()) * crate::death_system::HOTBAR_DROP_PX).round();
    let want = UiTransform { translation: Val2::px(0.0, drop), ..default() };
    for mut tf in &mut root {
        if *tf != want {
            *tf = want;
        }
    }
}

/// При смене предмета в руке над хотбаром примерно на секунду появляется его название на плашке.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn item_label(
    time: Res<Time>,
    inv: Res<Inventory>,
    ui: Res<InventoryUi>,
    mut notice: ResMut<super::Notice>,
    mut last: Local<Option<Option<String>>>,
    mut shown_at: Local<f32>,
    mut label: Query<(&mut Text, &mut TextColor), With<ItemLabel>>,
    mut plate_q: Query<(&mut Visibility, &Children), With<LabelPlate>>,
    mut bg_q: Query<&mut ImageNode, With<PlateBg>>,
) {
    let (Ok((mut text, mut color)), Ok((mut vis, kids))) = (label.single_mut(), plate_q.single_mut()) else {
        return;
    };
    let Some(bg) = kids.iter().find(|c| bg_q.contains(*c)) else {
        return;
    };
    let Ok(mut img) = bg_q.get_mut(bg) else {
        return;
    };
    let now = time.elapsed_secs();
    let held = inv.held_stack().map(|s| s.name());
    if last.as_ref() != Some(&held) {
        // Первый кадр после запуска тоже показывает, что в руке.
        let first = last.is_none();
        *last = Some(held.clone());
        *shown_at = if first { -LABEL_SECS } else { now };
        let want = held.unwrap_or_default();
        if text.0 != want {
            text.0 = want;
        }
    }
    if let Some(n) = notice.0.take() {
        *shown_at = now + 1.0;
        text.0 = n;
    }
    let age = now - *shown_at;
    let alpha = if ui.open || text.0.is_empty() {
        0.0
    } else {
        ((LABEL_SECS - age) / 0.3).clamp(0.0, 1.0)
    };
    color.set_if_neq(TextColor(Color::srgba(1.0, 1.0, 1.0, alpha)));
    let tint = Color::srgba(1.0, 1.0, 1.0, alpha);
    if img.color != tint {
        img.color = tint;
    }
    // Невидимая плашка всё равно занимает место, поэтому хотбар не прыгает.
    vis.set_if_neq(if alpha > 0.0 { Visibility::Inherited } else { Visibility::Hidden });
}

/// Открытие окна: затемнение проявляется, окно «пружинит» из 90% в 100%. Хотбар внизу прячется.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn animate_panel(
    time: Res<Time>,
    mut ui: ResMut<InventoryUi>,
    mut root: Query<
        (&mut Visibility, &mut BackgroundColor),
        (With<PanelRoot>, Without<HotbarRoot>),
    >,
    mut boxes: Query<&mut UiTransform, With<PanelBox>>,
    mut hotbar: Query<&mut Visibility, (With<HotbarRoot>, Without<PanelRoot>)>,
    screen: Res<crate::menu::Screen>,
    ui_skin: Option<Res<crate::ui_skin::UiSkin>>,
    rules: Res<crate::rules::Rules>,
) {
    // У наблюдателя хотбара нет.
    let play = *screen == crate::menu::Screen::Playing && !rules.spectator();
    let dt = time.delta_secs();
    let target = if ui.open { 1.0 } else { 0.0 };
    // Со скином открытие идёт ровно по кадрам: open_frames × open_frame_secs.
    let stepped = ui_skin.as_deref().map(|u| (u.file.open_frames.len() as f32 * u.file.open_frame_secs).max(0.02));
    let speed = match (ui.open, stepped) {
        (true, Some(total)) => 1.0 / total,
        (true, None) => 6.5,
        _ => 9.0,
    };
    let before = ui.anim;
    ui.anim = if target > before {
        (before + dt * speed).min(1.0)
    } else {
        (before - dt * speed).max(0.0)
    };
    let t = ui.anim;
    let Ok((mut vis, mut bg)) = root.single_mut() else {
        return;
    };
    vis.set_if_neq(if t > 0.0 {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
    bg.set_if_neq(BackgroundColor(Color::srgba(0.0, 0.02, 0.06, 0.40 * t)));
    // Пружинка при открытии, простое сжатие при закрытии. Со скином — ступеньками по кадрам
    // (skins.ron: open_frames), как в пиксельных играх.
    let s = if ui.open { ease_out_back(t) } else { t };
    let scale = match ui_skin.as_deref().map(|u| &u.file.open_frames).filter(|f| !f.is_empty()) {
        Some(frames) => {
            let i = ((t * frames.len() as f32) as usize).min(frames.len() - 1);
            if ui.open { frames[i] } else { 0.9 + 0.1 * (t * 3.0).ceil() / 3.0 }
        }
        None => 0.9 + 0.1 * s,
    };
    let want = UiTransform {
        scale: Vec2::splat(scale),
        ..default()
    };
    for mut tf in &mut boxes {
        if *tf != want {
            *tf = want;
        }
    }
    for mut v in &mut hotbar {
        v.set_if_neq(if t > 0.0 || !play {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        });
    }
}

fn ease_out_back(t: f32) -> f32 {
    let c = 1.9;
    let u = t - 1.0;
    1.0 + (c + 1.0) * u * u * u + c * u * u
}

/// Перекинуть клетку: из сундука в инвентарь, из инвентаря в сундук (или рюкзак ↔ хотбар без сундука).
fn transfer(inv: &mut Inventory, chest: &mut crate::inventory::ChestView, index: usize) {
    if index == super::OFF {
        // Вторая рука: в открытый сундук, иначе в инвентарь.
        if let Some(st) = inv.off.take() {
            let left = if chest.open.is_some() { chest.put(st) } else { inv.add_stack(st) };
            inv.off = (left > 0).then_some(Stack { count: left, ..st });
        }
        return;
    }
    if index >= super::BENCH {
        let cell = &mut chest.bench[index - super::BENCH];
        if let Some(st) = cell.take() {
            let left = inv.add_stack(st);
            *cell = (left > 0).then_some(Stack { count: left, ..st });
        }
        return;
    }
    if chest.bench_open.is_some() && index < SLOTS {
        if let Some(st) = inv.slots[index].take() {
            let left = super::pour(&mut chest.bench[..super::BENCH_OUT - super::BENCH], st);
            inv.slots[index] = (left > 0).then_some(Stack { count: left, ..st });
        }
        return;
    }
    if index >= super::FIRE {
        let cell = &mut chest.fire[index - super::FIRE];
        if let Some(st) = *cell
            && inv.add_stack(st) == 0
        {
            *cell = None;
        }
        return;
    }
    if chest.fire_open.is_some() && index < SLOTS {
        crate::qol::campfire::quick_put(&mut inv.slots[index], chest);
        return;
    }
    if index >= super::ANVIL {
        let i = index - super::ANVIL;
        if let Some(st) = chest.anvil[i].take() {
            let left = inv.add_stack(st);
            if left > 0 {
                chest.anvil[i] = Some(Stack { count: left, ..st });
            }
        }
        return;
    }
    if chest.anvil_open.is_some() {
        // Инструмент — в первую клетку наковальни, остальное — во вторую (занято — в другую).
        let Some(st) = inv.slots[index] else {
            return;
        };
        let first = usize::from(st.item.noun().is_none());
        if let Some(i) = [first, 1 - first].into_iter().find(|i| chest.anvil[*i].is_none()) {
            chest.anvil[i] = inv.slots[index].take();
        }
        return;
    }
    if index >= SLOTS {
        if let Some(st) = chest.slots[index - SLOTS].take() {
            let left = inv.add_stack(st);
            if left > 0 {
                chest.slots[index - SLOTS] = Some(Stack { count: left, ..st });
            }
        }
    } else if chest.open.is_some() {
        if let Some(st) = inv.slots[index].take() {
            let left = chest.put(st);
            if left > 0 {
                inv.slots[index] = Some(Stack { count: left, ..st });
            }
        }
    } else {
        inv.quick_move(index);
    }
}

/// Клики по клеткам окна: взять, положить, разделить, Shift — перекинуть.
/// Клик за окном со стопкой у курсора — выбросить (ЛКМ всё, ПКМ одну). Q над клеткой — выбросить из неё.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(crate) fn panel_clicks(
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    chat: Res<ChatState>,
    mut ui: ResMut<InventoryUi>,
    mut inv: ResMut<Inventory>,
    mut chest: ResMut<crate::inventory::ChestView>,
    slots: Query<(&SlotView, &RelativeCursorPosition)>,
    panel: Query<&RelativeCursorPosition, Or<(With<PanelBox>, With<SideButton>)>>,
    (sort, trash): (Query<&RelativeCursorPosition, With<SortButton>>, Query<&RelativeCursorPosition, (With<TrashButton>, Without<SortButton>)>),
    mut drops: MessageWriter<DropItem>,
    mut notice: ResMut<crate::inventory::Notice>,
    mut swept: Local<Option<usize>>,
    rules: Res<crate::rules::Rules>,
    settings: Res<crate::save::Settings>,
) {
    if !ui.open || chat.open {
        *swept = None;
        return;
    }
    // Как Mouse Tweaks: Shift с зажатой ЛКМ над клетками — вещи уходят в сундук и обратно, а без
    // сундука — между хотбаром и рюкзаком. Одна клетка — один раз, пока мышь с неё не ушла.
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let over = slots.iter().find(|(v, c)| v.panel && c.cursor_over()).map(|(v, _)| v.index).filter(|i| !matches!(*i, super::ANVIL_OUT | super::BENCH_OUT));
    if shift && mouse.pressed(MouseButton::Left) && ui.cursor.is_none() {
        if *swept != over {
            *swept = over;
            if let Some(i) = over {
                transfer(&mut inv, &mut chest, i);
                return;
            }
        }
    } else {
        *swept = None;
    }
    let left = mouse.just_pressed(MouseButton::Left);
    let right = mouse.just_pressed(MouseButton::Right);
    let q = keys.just_pressed(KeyCode::KeyQ) && !ui.typing;
    // F над клеткой: предмет уходит во вторую руку (что было там — встаёт на его место),
    // над пустой клеткой — предмет из второй руки ложится в неё.
    if keys.just_pressed(settings.key_swap) && !ui.typing && ui.cursor.is_none() {
        if let Some(i) = over.filter(|i| *i != super::OFF && (*i < super::ANVIL)) {
            let off = inv.off.take();
            let slot = crate::inventory::slot_mut(&mut inv, &mut chest, i);
            match (*slot, off) {
                (Some(s), _) if s.item.two_handed() => notice.0 = Some("Нужны обе руки".into()),
                (None, None) => {}
                (cur, off) => {
                    *slot = off;
                    inv.off = cur;
                    return;
                }
            }
            inv.off = off;
        }
        return;
    }
    if !left && !right && !q {
        return;
    }
    if left && ui.cursor.is_none() && sort.iter().any(|c| c.cursor_over()) {
        inv.sort_bag();
        // Открыт сундук — сортируется и он.
        if chest.open.is_some() {
            crate::inventory::sort_slots(&mut chest.slots);
        }
        return;
    }
    if (left || right) && rules.creative() && trash.iter().any(|c| c.cursor_over()) {
        if ui.cursor.is_some() {
            ui.cursor = None;
        } else if shift && left {
            inv.slots = [None; SLOTS];
            inv.off = None;
            notice.0 = Some("Инвентарь очищен".into());
        }
        return;
    }
    let hovered = slots
        .iter()
        .find(|(v, c)| v.panel && c.cursor_over())
        .map(|(v, _)| v.index);
    // Результат забирают `anvil::clicks` и `crafting_ui::clicks`.
    if matches!(hovered, Some(super::ANVIL_OUT | super::BENCH_OUT)) {
        return;
    }
    let ctrl = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    if q {
        let stack = match hovered {
            Some(i) => crate::drops::take(crate::inventory::slot_mut(&mut inv, &mut chest, i), ctrl),
            None => crate::drops::take(&mut ui.cursor, ctrl),
        };
        if let Some(stack) = stack {
            drops.write(DropItem { stack, at: None, calm: true });
        }
        return;
    }
    let Some(index) = hovered else {
        let outside = panel.iter().all(|p| !p.cursor_over());
        if outside && let Some(stack) = crate::drops::take(&mut ui.cursor, left) {
            drops.write(DropItem { stack, at: None, calm: true });
        }
        return;
    };
    if left && shift && ui.cursor.is_none() {
        transfer(&mut inv, &mut chest, index);
        return;
    }
    if index == super::OFF && ui.cursor.is_some_and(|s| s.item.two_handed()) {
        notice.0 = Some("Нужны обе руки".into());
        return;
    }
    let mut cursor = ui.cursor.take();
    if (super::FIRE..super::BENCH).contains(&index) {
        if let Err(e) = crate::qol::campfire::slot_click(&mut chest.fire[index - super::FIRE], &mut cursor) {
            notice.0 = Some(e.into());
        }
    } else {
        click(crate::inventory::slot_mut(&mut inv, &mut chest, index), &mut cursor, right);
    }
    ui.cursor = cursor;
}

/// Стопка у курсора и подсказка с названием над клеткой под мышью.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn follow_cursor(
    time: Res<Time>,
    fake: Res<juice::FakeDrag>,
    ui: Res<InventoryUi>,
    inv: Res<Inventory>,
    chest: Res<crate::inventory::ChestView>,
    icons: Res<ItemIcons>,
    glint: Res<IconGlint>,
    window: Query<&Window, With<PrimaryWindow>>,
    slots: Query<(&SlotView, &RelativeCursorPosition)>,
    catalog: Res<super::catalog::CatalogHover>,
    mut held: Query<(&mut Node, &mut Visibility, &Children), (With<CursorStack>, Without<Tooltip>)>,
    mut tip: Query<(&mut Node, &mut Visibility), (With<Tooltip>, Without<CursorStack>, Without<SlotWear>)>,
    mut lines: Query<(&TipLine, &mut Text, &mut TextColor), Without<SlotCount>>,
    mut icon_q: IconQuery,
    mut count_q: CountQuery,
    mut wear_q: WearQuery,
) {
    let pos = window
        .single()
        .ok()
        .and_then(|w| juice::cursor_pos(w, &fake, time.elapsed_secs()));
    let (Ok((mut node, mut vis, children)), Ok((mut tnode, mut tvis))) =
        (held.single_mut(), tip.single_mut())
    else {
        return;
    };
    let (Some(p), true) = (pos, ui.open) else {
        vis.set_if_neq(Visibility::Hidden);
        tvis.set_if_neq(Visibility::Hidden);
        return;
    };
    // Стопка у курсора.
    if ui.cursor.is_some() {
        node.left = Val::Px(p.x - SLOT / 2.0);
        node.top = Val::Px(p.y - SLOT / 2.0);
        vis.set_if_neq(Visibility::Inherited);
    } else {
        vis.set_if_neq(Visibility::Hidden);
    }
    show_stack(ui.cursor, None, &glint, children, &icons, &mut icon_q, &mut count_q, &mut wear_q);
    // Подсказка — только с пустым курсором над непустой клеткой.
    let hovered = slots
        .iter()
        .find(|(v, c)| v.panel && c.cursor_over())
        .and_then(|(v, _)| crate::inventory::slot_at(&inv, &chest, v.index))
        .or(catalog.0);
    match (hovered, ui.cursor) {
        (Some(s), None) => {
            let (kind, kc) = s.item.kind();
            let kind = match s.item {
                Item::Fish(sp) => format!("{kind} · {}", sp.info().rarity.name()),
                _ => kind.to_string(),
            };
            let last = match (s.max_wear(), s.durability()) {
                (Some(max), Some(d)) => format!("Прочность: {} / {max}", (d * max as f32).round() as u32),
                _ if s.count > 1 => format!("В стопке: {} из {}", s.count, s.item.max_stack()),
                _ => String::new(),
            };
            for (line, mut text, mut color) in &mut lines {
                let (want, c) = match line.0 {
                    0 => (s.name(), Color::WHITE),
                    1 => (kind.clone(), Color::srgb(kc[0], kc[1], kc[2])),
                    2 => (crate::anvil::stats_text(&s), Color::srgb(0.72, 0.92, 1.0)),
                    _ => (last.clone(), Color::srgb(0.95, 0.85, 0.5)),
                };
                if text.0 != want {
                    text.0 = want;
                }
                color.set_if_neq(TextColor(c));
            }
            // Открывается влево от курсора, чтобы не вылезать за край окна (просьба 2026-12-05).
            let w = window.single().map(|w| w.width()).unwrap_or(1920.0);
            tnode.left = Val::Auto;
            tnode.right = Val::Px((w - p.x + 18.0).max(0.0));
            tnode.top = Val::Px(p.y + 10.0);
            tvis.set_if_neq(Visibility::Inherited);
        }
        _ => {
            tvis.set_if_neq(Visibility::Hidden);
        }
    }
}

// ---------- Шкала сытости в карточке еды ----------

/// Шкала сытости: координатная прямая 0..100 с делениями, залито до того, сколько восстановит еда.
#[derive(Component)]
struct FoodBar;

#[derive(Component)]
struct FoodFill;

#[derive(Component)]
struct FoodMark;

const FOOD_W: f32 = 200.0;

fn food_bar(t: &mut ChildSpawnerCommands) {
    let axis = Color::srgba(0.85, 0.95, 1.0, 0.75);
    t.spawn((FoodBar, Node { width: Val::Px(FOOD_W), height: Val::Px(18.0), margin: UiRect::top(Val::Px(6.0)), display: Display::None, ..default() }))
        .with_children(|b| {
            // Прямая.
            b.spawn((Node { position_type: PositionType::Absolute, left: Val::Px(0.0), top: Val::Px(8.0), width: Val::Px(FOOD_W), height: Val::Px(2.0), ..default() }, BackgroundColor(axis)));
            // Заливка до значения.
            b.spawn((
                FoodFill,
                Node { position_type: PositionType::Absolute, left: Val::Px(0.0), top: Val::Px(5.0), width: Val::Px(0.0), height: Val::Px(8.0), ..default() },
                BackgroundColor(Color::srgb(1.0, 0.62, 0.22)),
            ));
            // Деления через 10, у 0, 50 и 100 — длиннее.
            for k in 0..=10 {
                let long = k % 5 == 0;
                let h = if long { 14.0 } else { 8.0 };
                b.spawn((
                    Node { position_type: PositionType::Absolute, left: Val::Px(k as f32 * (FOOD_W - 2.0) / 10.0), top: Val::Px(9.0 - h / 2.0), width: Val::Px(2.0), height: Val::Px(h), ..default() },
                    BackgroundColor(axis),
                ));
            }
            // Метка значения: треугольник-засечка над прямой.
            b.spawn((
                FoodMark,
                Node { position_type: PositionType::Absolute, left: Val::Px(0.0), top: Val::Px(0.0), width: Val::Px(4.0), height: Val::Px(18.0), ..default() },
                BackgroundColor(Color::srgb(1.0, 0.85, 0.45)),
            ));
        });
}

/// Шкала видна только у еды; длина заливки — сытость из `Item::food` от полной (100).
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn food_bar_update(
    ui: Res<InventoryUi>,
    inv: Res<Inventory>,
    chest: Res<crate::inventory::ChestView>,
    catalog: Res<super::catalog::CatalogHover>,
    slots: Query<(&SlotView, &RelativeCursorPosition)>,
    mut bar: Query<&mut Node, (With<FoodBar>, Without<FoodFill>, Without<FoodMark>)>,
    mut fill: Query<&mut Node, (With<FoodFill>, Without<FoodBar>, Without<FoodMark>)>,
    mut mark: Query<&mut Node, (With<FoodMark>, Without<FoodBar>, Without<FoodFill>)>,
) {
    let hovered = slots
        .iter()
        .find(|(v, c)| v.panel && c.cursor_over())
        .and_then(|(v, _)| crate::inventory::slot_at(&inv, &chest, v.index))
        .or(catalog.0);
    let food = hovered.filter(|_| ui.open && ui.cursor.is_none()).and_then(|s| s.item.food()).map(|f| f.hunger).filter(|h| *h > 0.0);
    let (Ok(mut bar), Ok(mut fill), Ok(mut mark)) = (bar.single_mut(), fill.single_mut(), mark.single_mut()) else { return };
    let Some(h) = food else {
        if bar.display != Display::None {
            bar.display = Display::None;
        }
        return;
    };
    if bar.display != Display::Flex {
        bar.display = Display::Flex;
    }
    let w = (h / 100.0).clamp(0.0, 1.0) * (FOOD_W - 2.0);
    fill.width = Val::Px(w);
    mark.left = Val::Px((w - 1.0).max(0.0));
}

// ---------- Полёт добытого в инвентарь ----------

/// Иконка добытого: выскакивает в точке удара и летит дугой в свою клетку.
#[derive(Component)]
struct Pickup {
    stack: Stack,
    from: Vec2,
    t: f32,
}

/// Сколько длится полёт (вместе с «выскакиванием» в начале), с.
const PICKUP_SECS: f32 = 0.75;
const POP_SECS: f32 = 0.16;
const PICKUP_SIZE: f32 = 48.0;

/// Точка мира на экране в логических пикселях (кадр 640x360 растянут по окну).
pub(crate) fn to_screen(
    window: &Window,
    cam: &Camera,
    cam_tf: &GlobalTransform,
    at: Vec3,
) -> Option<Vec2> {
    let (w, h) = (window.width(), window.height());
    let px = crate::pixel::size().as_vec2();
    let (pw, ph) = (px.x, px.y);
    let scale = (w / pw).min(h / ph);
    let offset = Vec2::new((w - pw * scale) / 2.0, (h - ph * scale) / 2.0);
    cam.world_to_viewport(cam_tf, at)
        .ok()
        .map(|p| offset + p * scale)
}

fn spawn_pickups(
    mut commands: Commands,
    mut gains: MessageReader<super::Gain>,
    icons: Res<ItemIcons>,
    font: Res<UiFont>,
    window: Query<&Window, With<PrimaryWindow>>,
    camera: Query<(&Camera, &GlobalTransform), With<crate::player::PlayerCamera>>,
) {
    let (Ok(window), Ok((cam, cam_tf))) = (window.single(), camera.single()) else {
        gains.clear();
        return;
    };
    let center = Vec2::new(window.width(), window.height()) / 2.0;
    for (k, g) in gains.read().enumerate() {
        let from = to_screen(window, cam, cam_tf, g.at)
            .unwrap_or(center)
            .clamp(Vec2::splat(20.0), center * 2.0 - 20.0);
        commands
            .spawn((
                Pickup {
                    stack: g.stack(),
                    from,
                    // Несколько сразу — вылетают по очереди.
                    t: -0.06 * k as f32,
                },
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(from.x - PICKUP_SIZE / 2.0),
                    top: Val::Px(from.y - PICKUP_SIZE / 2.0),
                    width: Val::Px(PICKUP_SIZE),
                    height: Val::Px(PICKUP_SIZE),
                    ..default()
                },
                ImageNode::new(icons.of(&g.stack()).clone()),
                UiTransform::from_scale(Vec2::ZERO),
                GlobalZIndex(50),
            ))
            .with_children(|c| {
                c.spawn((
                    Text::new(format!("+{}", g.count)),
                    text_font(&font, 18.0),
                    TextColor(Color::WHITE),
                    TextShadow::default(),
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(PICKUP_SIZE - 6.0),
                        top: Val::Px(-8.0),
                        ..default()
                    },
                ));
            });
    }
}

#[allow(clippy::type_complexity)]
fn fly_pickups(
    mut commands: Commands,
    time: Res<Time>,
    mut inv: ResMut<Inventory>,
    mut drops: MessageWriter<DropItem>,
    mut toasts: ResMut<Toasts>,
    mut flying: Query<(Entity, &mut Pickup, &mut Node, &mut UiTransform), Without<SlotView>>,
    mut slots: Query<
        (&SlotView, &UiGlobalTransform, &ComputedNode, Option<&mut SlotAnim>),
        Without<Pickup>,
    >,
) {
    let dt = time.delta_secs().min(0.05);
    for (e, mut p, mut node, mut tf) in &mut flying {
        p.t += dt;
        // Клетка, куда лягут предметы; если она в сумке — летим к середине хотбара.
        let slot = inv.target_slot(&p.stack);
        let aim = slot.filter(|s| *s < HOTBAR).unwrap_or(HOTBAR / 2);
        let to = slots
            .iter()
            .find(|(v, ..)| v.index == aim && !v.panel)
            .map(|(_, g, c, _)| g.translation * c.inverse_scale_factor())
            .unwrap_or(p.from);
        let t = p.t.max(0.0);
        let (pos, scale) = if t < POP_SECS {
            // Выскакивает: из нуля с перелётом, чуть подпрыгивая.
            let k = t / POP_SECS;
            let s = 1.0 + 0.35 * (k * std::f32::consts::PI).sin();
            (p.from - Vec2::Y * 14.0 * k, s * k.min(1.0).sqrt())
        } else {
            let k = ((t - POP_SECS) / (PICKUP_SECS - POP_SECS)).min(1.0);
            // Разгон к клетке по дуге: сначала вверх, потом вниз в клетку.
            let e = k * k;
            let start = p.from - Vec2::Y * 14.0;
            let ctrl = start.lerp(to, 0.3) - Vec2::Y * 120.0;
            let a = start.lerp(ctrl, e);
            let b = ctrl.lerp(to, e);
            (a.lerp(b, e), 1.0 - 0.45 * e)
        };
        node.left = Val::Px(pos.x - PICKUP_SIZE / 2.0);
        node.top = Val::Px(pos.y - PICKUP_SIZE / 2.0);
        let want = UiTransform::from_scale(Vec2::splat(scale.max(0.0)));
        if *tf != want {
            *tf = want;
        }
        if t >= PICKUP_SECS {
            // Не влезло — падает под ноги.
            let (item, count) = (p.stack.item, p.stack.count);
            let left = inv.add_stack(p.stack);
            // Уведомление справа: одинаковое подряд складываем.
            let got = count - left;
            if got > 0 {
                match toasts.0.iter_mut().find(|t| t.0 == item && t.2 < TOAST_SECS - 0.5) {
                    Some(t) => {
                        t.1 += got;
                        t.2 = 0.0;
                    }
                    None => toasts.0.insert(0, (item, got, 0.0)),
                }
                toasts.0.truncate(TOASTS);
            }
            if left > 0 {
                drops.write(DropItem {
                    stack: Stack { count: left, ..p.stack },
                    at: None,
                    calm: true,
                });
            }
            debug!("долетело {:?} x{} в {:?}", item, count, slot);
            if let Some(s) = slot
                && let Some((.., Some(mut anim))) =
                    slots.iter_mut().find(|(v, ..)| v.index == s && !v.panel)
            {
                anim.bump = 1.0;
            }
            commands.entity(e).despawn();
        }
    }
}

/// Уведомления справа: выезжают, держатся и тают.
#[allow(clippy::type_complexity)]
fn draw_toasts(
    time: Res<Time>,
    mut toasts: ResMut<Toasts>,
    icons: Option<Res<ItemIcons>>,
    screen: Res<crate::menu::Screen>,
    mut rows: Query<(&ToastRow, &Children, &mut Visibility, &mut UiTransform, &mut BackgroundColor)>,
    mut icon_q: Query<&mut ImageNode, With<ToastIcon>>,
    mut text_q: Query<(&mut Text, &mut TextColor), With<ToastText>>,
) {
    let dt = time.delta_secs();
    for t in toasts.0.iter_mut() {
        t.2 += dt;
    }
    toasts.0.retain(|t| t.2 < TOAST_SECS);
    let Some(icons) = icons else {
        return;
    };
    let play = *screen == crate::menu::Screen::Playing;
    for (row, children, mut vis, mut tf, mut bg) in &mut rows {
        let Some(&(item, n, age)) = toasts.0.get(row.0).filter(|_| play) else {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        };
        vis.set_if_neq(Visibility::Inherited);
        let slide = (1.0 - (age / 0.18).min(1.0)) * 40.0;
        let alpha = ((TOAST_SECS - age) / 0.6).clamp(0.0, 1.0);
        *tf = UiTransform::from_translation(Val2::px(slide, 0.0));
        bg.0 = PLATE.with_alpha(PLATE.alpha() * alpha);
        let (_, kc) = item.kind();
        for c in children.iter() {
            if let Ok(mut img) = icon_q.get_mut(c) {
                let h = &icons.0[&item];
                if img.image != *h {
                    img.image = h.clone();
                }
                img.color = Color::srgba(1.0, 1.0, 1.0, alpha);
            }
            if let Ok((mut text, mut color)) = text_q.get_mut(c) {
                let want = format!("+{n} {}", item.name());
                if text.0 != want {
                    text.0 = want;
                }
                color.0 = Color::srgba(
                    0.6 + 0.4 * kc[0],
                    0.6 + 0.4 * kc[1],
                    0.6 + 0.4 * kc[2],
                    alpha,
                );
            }
        }
    }
}
