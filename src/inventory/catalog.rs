//! Креатив: справа от инвентаря вместо окна крафта — все предметы игры (как JEI), окно ровно с инвентарь,
//! листается колесом. Что из двух видно, решает `books::show`. ЛКМ — полная стопка в курсор, ПКМ — одна штука (ещё по одной к такой же),
//! Shift+ЛКМ — стопка сразу в инвентарь. Со стопкой в курсоре клик по окну её удаляет (как в креативе майнкрафта).
//! Окно шириной с окно верстака, сверху вкладки-иконки по `Item::kind`; инструменты и удочка — по разу на каждый материал.

use super::skin::Skin;
use super::ui::{ICON, ItemIcons, PanelBox, PanelRoot, SLOT, plate};
use super::{Inventory, InventoryUi, Item, Stack};
use crate::craft::ui::CraftPanel;
use bevy::prelude::*;
use bevy::ui::RelativeCursorPosition;

#[derive(Component)]
pub(crate) struct CatalogPanel;

#[derive(Component)]
struct CatalogList;

#[derive(Component)]
#[require(crate::cursor::Clickable)]
struct CatalogSlot(Stack);

/// Вкладка каталога (номер в `TABS`).
#[derive(Component)]
#[require(crate::cursor::Clickable)]
struct CatalogTab(usize);

#[derive(Component)]
struct CatalogTitle;

/// Открытая вкладка.
#[derive(Resource, Default)]
struct Tab(usize);

/// Вкладки: название и предмет на иконке.
const TABS: [(&str, Item); 12] = [
    ("Все предметы", Item::Chest),
    ("Инструменты", Item::Pickaxe),
    ("Блоки", Item::Brick),
    ("Постройки", Item::Workbench),
    ("Мебель", Item::Block(crate::building::blocks::Block::Chair)),
    ("Еда и питьё", Item::Bread),
    ("Рыба и животные", Item::CookedFish),
    ("Минералы", Item::IronIngot),
    ("Ресурсы", Item::Wood),
    ("Артефакты", Item::Noob),
    ("Облучатель и заклятия", Item::Irradiator),
    ("Вкладка Оператора", Item::DebugStick),
];

/// Вкладка оператора: админские вещи. Стоит отдельно, в самом конце ряда, на значке терминал;
/// во вкладке «Все предметы» их нет.
const OPERATOR: usize = 11;

/// Значок терминала 24×24: корпус, тёмный экран, зелёные «>_» и строки.
fn terminal_icon() -> Image {
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
    const ART: [&str; 12] = [
        "............", ".##########.", ".#oooooooo#.", ".#ogoooooo#.", ".#oogooooo#.", ".#ogoggooo#.", ".#oooooooo#.", ".#oggggooo#.", ".##########.",
        ".....##.....", "...######...", "............",
    ];
    let data = (0..24 * 24)
        .flat_map(|i| match ART[i / 24 / 2].as_bytes()[i % 24 / 2] {
            b'#' => [126, 132, 146, 255],
            b'o' => [12, 30, 20, 255],
            b'g' => [74, 240, 120, 255],
            _ => [0; 4],
        })
        .collect();
    let size = Extent3d { width: 24, height: 24, depth_or_array_layers: 1 };
    let mut img = Image::new(size, TextureDimension::D2, data, TextureFormat::Rgba8UnormSrgb, bevy::asset::RenderAssetUsages::default());
    img.sampler = bevy::image::ImageSampler::nearest();
    img
}

/// Вкладка «Облучатель и заклятия»: всё, что выходит из Облучателя (сюда же потом заклятия).
const RESULTS: usize = 10;

/// Вкладка предмета (1..): по типу из карточки.
fn tab_of(item: Item) -> usize {
    if matches!(item, Item::DebugStick | Item::Block(crate::building::blocks::Block::Meteor)) {
        return OPERATOR;
    }
    // Слитки — во вкладке минералов, сразу после руд.
    if matches!(item, Item::IronIngot | Item::GoldIngot) {
        return 7;
    }
    // Мебель — своя вкладка: стулья, столы, пуфики, тумбы, лампа, ковры.
    if let Item::Block(b) = item
        && b.furniture()
        && !b.structural()
    {
        return 4;
    }
    // Пластинки — коллекционные, к артефактам.
    if matches!(item, Item::Record(_)) {
        return 9;
    }
    if matches!(item, Item::Element(_) | Item::Slag) {
        return RESULTS;
    }
    match item.kind().0 {
        "Инструмент" => 1,
        "Блок" => 2,
        "Постройка" => 3,
        "Еда" | "Питьё" => 5,
        "Рыба" | "Морское животное" => 6,
        "Минерал" => 7,
        "Артефакт" | "Секретный предмет" => 9,
        _ => 8,
    }
}

/// Минералы по виду иконки (правка 2026-12-16): руды, дальше слитки (1), кристаллы на камне, жеоды,
/// гладкие камни, остальное. Внутри группы — порядок `Mineral::ALL`.
fn mineral_group(item: Item) -> u8 {
    use crate::camp::ore::Mineral as M;
    match item {
        Item::IronIngot | Item::GoldIngot => 1,
        Item::Ore(m) => match m {
            M::Coal | M::Iron | M::Gold | M::Silver | M::Lead => 0,
            M::Amethyst | M::Crocoite | M::Dioptase | M::Celestite => 3,
            M::Opal | M::BlackOpal | M::Labradorite | M::RainbowObsidian | M::Uvarovite | M::Charoite | M::Moldavite | M::TigersEye | M::Malachite => 4,
            M::Torbernite | M::Scheelite | M::WatermelonTourmaline | M::Benitoite | M::Painite | M::OpticalCalcite | M::Bismuth | M::DesertRose | M::Amber => 5,
            _ => 2,
        },
        _ => 6,
    }
}

/// Все стопки каталога: инструменты и удочка — каждая на всех материалах.
fn entries() -> Vec<Stack> {
    let mut v = Vec::new();
    for item in Item::all() {
        if item.upgradable() || item == Item::FishingRod {
            // Панцирь улитки — не лезвие и не ствол: в каталоге только лестница лезвий.
            for m in super::mods::Material::BLADES {
                let mut s = Stack::new(item, 1);
                let l = m.level();
                s.mods.parts = if item == Item::FishingRod { [l, l, l] } else { [l, l, 0] };
                v.push(s);
            }
        } else {
            v.push(Stack::new(item, 1));
        }
    }
    let at = v.iter().position(|s| matches!(s.item, Item::Ore(_))).unwrap_or(v.len());
    let (mut minerals, rest): (Vec<Stack>, Vec<Stack>) = v[..].iter().partition(|s| mineral_group(s.item) < 6);
    minerals.sort_by_key(|s| mineral_group(s.item));
    // Слитки стояли раньше руд: место вставки — без них.
    let at = at - v[..at].iter().filter(|s| mineral_group(s.item) < 6).count();
    let mut v = rest;
    v.splice(at..at, minerals);
    v
}

#[derive(Component)]
struct ScrollThumb;

#[derive(Component)]
struct ScrollTrack;

/// Предмет каталога под мышью (для карточки предмета в `ui::follow_cursor`).
#[derive(Resource, Default)]
pub(crate) struct CatalogHover(pub(crate) Option<Stack>);

/// Пикселей прокрутки на щелчок колеса: ровно ряд клеток.
const SCROLL_STEP: f32 = SLOT;
const PAD: f32 = 20.0;
const BAR: f32 = 12.0;
/// Насколько клетка второй руки торчит слева от окна инвентаря (`ui::off_slot`).
const OFFHAND: f32 = SLOT + 16.0 + 38.0;
/// Клеток в ряд: окно выходит шириной с окно верстака (340).
const COLS: f32 = 5.0;
/// Сторона вкладки-иконки.
const TAB: f32 = 34.0;

pub fn plugin(app: &mut App) {
    app.init_resource::<CatalogHover>().init_resource::<Tab>().add_systems(Update, (spawn, fit, tabs, hover, scroll, scrollbar).chain());
}

fn spawn(
    mut commands: Commands,
    root: Query<Entity, With<PanelRoot>>,
    have: Query<(), With<CatalogPanel>>,
    (skin, icons): (Option<Res<Skin>>, Option<Res<ItemIcons>>),
    fonts: Res<crate::style::Fonts>,
    ui_skin: Option<Res<crate::ui_skin::UiSkin>>,
    mut images: ResMut<Assets<Image>>,
) {
    let (Ok(root), true, Some(skin), Some(icons)) = (root.single(), have.is_empty(), skin, icons) else {
        return;
    };
    let terminal = images.add(terminal_icon());
    commands.entity(root).with_children(|r| {
        r.spawn((
            CatalogPanel,
            PanelBox,
            RelativeCursorPosition::default(),
            Node {
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(Val::Px(PAD)),
                margin: UiRect::left(Val::Px(12.0)),
                row_gap: Val::Px(8.0),
                align_self: AlignSelf::Center,
                width: Val::Px(400.0),
                height: Val::Px(400.0),
                display: Display::None,
                ..default()
            },
            UiTransform::default(),
        ))
        .with_children(|p| {
            p.spawn(plate(&skin));
            p.spawn((CatalogTitle, Text::new(TABS[0].0), fonts.text(22.0), TextColor(Color::WHITE)));
            p.spawn(Node { flex_wrap: FlexWrap::Wrap, column_gap: Val::Px(2.0), row_gap: Val::Px(2.0), flex_shrink: 0.0, ..default() }).with_children(|t| {
                for (i, (_, item)) in TABS.iter().enumerate() {
                    let icon = if i == OPERATOR { terminal.clone() } else { icons.of(&Stack::new(*item, 1)).clone() };
                    t.spawn((
                        CatalogTab(i),
                        // Вкладка оператора прижата к концу ряда, отдельно от остальных.
                        Node { margin: if i == OPERATOR { UiRect::left(Val::Auto) } else { UiRect::DEFAULT }, width: Val::Px(TAB), height: Val::Px(TAB), justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..default() },
                        ImageNode::new(skin.normal.clone()),
                        RelativeCursorPosition::default(),
                    ))
                    .with_children(|s| {
                        s.spawn((Node { width: Val::Px(TAB - 10.0), height: Val::Px(TAB - 10.0), ..default() }, ImageNode::new(icon)));
                    });
                }
            });
            p.spawn(Node { flex_grow: 1.0, flex_basis: Val::Px(0.0), min_height: Val::Px(0.0), column_gap: Val::Px(4.0), ..default() }).with_children(|w| {
                w.spawn((
                    CatalogList,
                    Node {
                        flex_wrap: FlexWrap::Wrap,
                        align_content: AlignContent::FlexStart,
                        overflow: Overflow::scroll_y(),
                        flex_grow: 1.0,
                        min_height: Val::Px(0.0),
                        ..default()
                    },
                    ScrollPosition::default(),
                    RelativeCursorPosition::default(),
                ))
                .with_children(|l| {
                    for stack in entries() {
                        l.spawn((
                            CatalogSlot(stack),
                            Node {
                                width: Val::Px(SLOT),
                                height: Val::Px(SLOT),
                                flex_shrink: 0.0,
                                justify_content: JustifyContent::Center,
                                align_items: AlignItems::Center,
                                ..default()
                            },
                            ImageNode::new(skin.normal.clone()),
                            RelativeCursorPosition::default(),
                        ))
                        .with_children(|s| {
                            s.spawn((Node { width: Val::Px(ICON), height: Val::Px(ICON), ..default() }, ImageNode::new(icons.of(&stack).clone())));
                        });
                    }
                });
                if let Some(us) = ui_skin.as_deref() {
                    w.spawn((ScrollTrack, Node { width: Val::Px(BAR), flex_shrink: 0.0, ..default() }, us.sliced(&us.file.scroll_track))).with_children(|t| {
                        t.spawn((
                            ScrollThumb,
                            Node { position_type: PositionType::Absolute, left: Val::Px(0.0), width: Val::Px(BAR), height: Val::Px(20.0), ..default() },
                            us.sliced(&us.file.scroll_thumb),
                        ));
                    });
                }
            });
        });
    });
}

/// Высота — как у окна инвентаря, ширина — как у окна верстака (целое число клеток).
#[allow(clippy::type_complexity)]
fn fit(
    inv_box: Query<&ComputedNode, (With<PanelBox>, Without<CatalogPanel>, Without<CraftPanel>)>,
    mut cat: Query<&mut Node, (With<CatalogPanel>, Without<PanelRoot>)>,
    mut root: Query<&mut Node, (With<PanelRoot>, Without<CatalogPanel>)>,
) {
    let (Some(b), Ok(mut node)) = (inv_box.iter().next(), cat.single_mut()) else {
        return;
    };
    // Каталог шире окна крафта: всё сдвигается вправо, иначе клетка второй руки слева уходит за экран.
    if let Ok(mut r) = root.single_mut() {
        let left = Val::Px(if node.display == Display::None { 0.0 } else { OFFHAND });
        if r.padding.left != left {
            r.padding.left = left;
        }
    }
    let size = b.size() * b.inverse_scale_factor();
    if size.x < 1.0 {
        return;
    }
    let (w, h) = (Val::Px(COLS * SLOT + PAD * 2.0 + BAR + 4.0), Val::Px(size.y));
    if node.width != w || node.height != h {
        node.width = w;
        node.height = h;
    }
}

/// Клик по вкладке: показать только её предметы, список наверх.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn tabs(
    mouse: Res<ButtonInput<MouseButton>>,
    ui: Res<InventoryUi>,
    skin: Option<Res<Skin>>,
    mut tab: ResMut<Tab>,
    mut buttons: Query<(&CatalogTab, &RelativeCursorPosition, &mut ImageNode), Without<CatalogSlot>>,
    mut slots: Query<(&CatalogSlot, &mut Node)>,
    mut title: Query<&mut Text, With<CatalogTitle>>,
    mut list: Query<&mut ScrollPosition, With<CatalogList>>,
    mut shown: Local<Option<usize>>,
) {
    let Some(skin) = skin else { return };
    if ui.open
        && mouse.just_pressed(MouseButton::Left)
        && let Some((b, ..)) = buttons.iter().find(|(_, c, _)| c.cursor_over())
    {
        tab.0 = b.0;
    }
    for (b, c, mut img) in &mut buttons {
        let want = if b.0 == tab.0 || c.cursor_over() { &skin.hover } else { &skin.normal };
        if img.image != *want {
            img.image = want.clone();
        }
    }
    if *shown == Some(tab.0) || slots.is_empty() {
        return;
    }
    *shown = Some(tab.0);
    for (s, mut n) in &mut slots {
        let of = tab_of(s.0.item);
        let want = if tab.0 == 0 && of != OPERATOR || of == tab.0 { Display::Flex } else { Display::None };
        if n.display != want {
            n.display = want;
        }
    }
    if let Ok(mut t) = title.single_mut() {
        t.0 = TABS[tab.0].0.into();
    }
    if let Ok(mut p) = list.single_mut() {
        p.0.y = 0.0;
    }
}

/// Предмет под мышью и подсветка его клетки.
#[allow(clippy::type_complexity)]
fn hover(ui: Res<InventoryUi>, skin: Option<Res<Skin>>, mut slots: Query<(&CatalogSlot, &RelativeCursorPosition, &mut ImageNode, &Node)>, mut over: ResMut<CatalogHover>, rules: Res<crate::rules::Rules>) {
    let Some(skin) = skin else { return };
    let mut now = None;
    for (s, cur, mut img, node) in &mut slots {
        let on = ui.open && rules.creative() && node.display != Display::None && cur.cursor_over();
        if on {
            now = Some(s.0);
        }
        let want = if on { &skin.hover } else { &skin.normal };
        if img.image != *want {
            img.image = want.clone();
        }
    }
    if over.0 != now {
        over.0 = now;
    }
}

fn scroll(
    ui: Res<InventoryUi>,
    mut wheel: MessageReader<bevy::input::mouse::MouseWheel>,
    mut list: Query<(&mut ScrollPosition, &ComputedNode), With<CatalogList>>,
    panel: Query<&RelativeCursorPosition, With<CatalogPanel>>,
) {
    let mut dy = 0.0;
    for ev in wheel.read() {
        dy -= match ev.unit {
            bevy::input::mouse::MouseScrollUnit::Line => ev.y * SCROLL_STEP,
            bevy::input::mouse::MouseScrollUnit::Pixel => ev.y,
        };
    }
    let Ok((mut pos, node)) = list.single_mut() else { return };
    // Колесо листает над всей боковой плашкой (вкладки, заголовок, полоса прокрутки), а не только над списком.
    if !ui.open || dy == 0.0 || !panel.iter().any(|c| c.cursor_over()) {
        return;
    }
    let s = node.inverse_scale_factor();
    let max = ((node.content_size().y - node.size().y) * s).max(0.0);
    pos.0.y = (pos.0.y + dy).clamp(0.0, max);
}

/// Бегунок: размер — видимая доля списка, место — доля прокрутки.
#[allow(clippy::type_complexity)]
fn scrollbar(
    list: Query<(&ScrollPosition, &ComputedNode), With<CatalogList>>,
    track: Query<&ComputedNode, (With<ScrollTrack>, Without<CatalogList>)>,
    mut thumb: Query<(&mut Node, &mut Visibility), With<ScrollThumb>>,
) {
    let (Ok((pos, node)), Ok(tr), Ok((mut th, mut vis))) = (list.single(), track.single(), thumb.single_mut()) else {
        return;
    };
    let s = node.inverse_scale_factor();
    let (view, content) = (node.size().y * s, node.content_size().y * s);
    let track_h = tr.size().y * tr.inverse_scale_factor();
    if content <= view + 1.0 || track_h < 8.0 {
        vis.set_if_neq(Visibility::Hidden);
        return;
    }
    vis.set_if_neq(Visibility::Inherited);
    let h = (track_h * view / content).clamp(16.0, track_h);
    let top = ((track_h - h) * (pos.0.y / (content - view)).clamp(0.0, 1.0) / 2.0).floor() * 2.0;
    let (hv, tv) = (Val::Px((h / 2.0).floor() * 2.0), Val::Px(top));
    if th.height != hv || th.top != tv {
        th.height = hv;
        th.top = tv;
    }
}

/// Клик по каталогу: что окажется у курсора и что в инвентаре. `false` — ничего не произошло.
pub(crate) fn take(one: Stack, cursor: &mut Option<Stack>, inv: &mut Inventory, right: bool, shift: bool) -> bool {
    let item = one.item;
    let full = Stack { count: item.max_stack(), ..one };
    match (cursor.as_mut(), right, shift) {
        (None, false, true) => {
            inv.add_stack(full);
        }
        (None, false, false) => *cursor = Some(full),
        (None, true, _) => *cursor = Some(one),
        (Some(c), true, _) if c.item == item && c.mods == one.mods && c.wear == 0 && c.count < item.max_stack() => c.count += 1,
        // Со стопкой в курсоре — выбросить её в «корзину».
        (Some(_), ..) => *cursor = None,
    }
    true
}

/// Полная стопка в клетку хотбара `i`. Что там лежало, уходит в рюкзак (нет места — пропадает: это каталог).
pub(crate) fn put(one: Stack, inv: &mut Inventory, i: usize) {
    let full = Stack { count: one.item.max_stack(), ..one };
    let old = inv.slots[i].replace(full);
    if let Some(old) = old.filter(|o| !(o.item == full.item && o.mods == full.mods)) {
        inv.add_stack(old);
    }
}

/// Клики по каталогу (идёт в цепочке кликов окна, `ui::panel_clicks` их не трогает).
pub(crate) fn clicks(
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    chat: Res<crate::chat::ChatState>,
    over: Res<CatalogHover>,
    mut ui: ResMut<InventoryUi>,
    mut inv: ResMut<Inventory>,
    mut drops: MessageWriter<super::DropItem>,
) {
    let (left, right) = (mouse.just_pressed(MouseButton::Left), mouse.just_pressed(MouseButton::Right));
    let Some(stack) = over.0 else { return };
    if !ui.open || chat.open || ui.typing {
        return;
    }
    // Q — выбросить один (Ctrl+Q — стопку), в каталоге предмет остаётся. Со стопкой в курсоре Q бросает её (`ui::panel_clicks`).
    if keys.just_pressed(KeyCode::KeyQ) && ui.cursor.is_none() {
        let count = if keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]) { stack.item.max_stack() } else { 1 };
        crate::sound::play_here(crate::sound::SfxId::Drop);
        drops.write(super::DropItem { stack: Stack { count, ..stack }, at: None, calm: true });
        return;
    }
    // 1–9 — полная стопка сразу в эту клетку хотбара.
    if let Some(i) = super::DIGITS.iter().position(|k| keys.just_pressed(*k)) {
        put(stack, &mut inv, i);
        return;
    }
    if !(left || right) {
        return;
    }
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let mut cursor = ui.cursor.take();
    take(stack, &mut cursor, &mut inv, right, shift);
    ui.cursor = cursor;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_gives_stacks_and_eats_the_cursor() {
        let mut inv = Inventory::empty();
        let mut cur = None;
        take(Stack::new(Item::Stone, 1), &mut cur, &mut inv, false, false);
        assert_eq!(cur, Some(Stack::new(Item::Stone, Item::Stone.max_stack())));
        take(Stack::new(Item::Wood, 1), &mut cur, &mut inv, false, false);
        assert_eq!(cur, None, "клик со стопкой её удаляет");
        take(Stack::new(Item::Wood, 1), &mut cur, &mut inv, true, false);
        take(Stack::new(Item::Wood, 1), &mut cur, &mut inv, true, false);
        assert_eq!(cur.map(|c| c.count), Some(2));
        cur = None;
        take(Stack::new(Item::Pickaxe, 1), &mut cur, &mut inv, false, true);
        assert!(cur.is_none() && inv.slots.iter().flatten().any(|s| s.item == Item::Pickaxe));
        // Все предметы попадают в каталог, и у каждого есть иконка в общем списке.
        assert!(Item::all().len() > 100);
    }

    #[test]
    fn digit_puts_a_stack_into_the_hotbar_and_keeps_the_old_one() {
        let mut inv = Inventory::empty();
        put(Stack::new(Item::Stone, 1), &mut inv, 3);
        assert_eq!(inv.slots[3], Some(Stack::new(Item::Stone, Item::Stone.max_stack())));
        put(Stack::new(Item::Wood, 1), &mut inv, 3);
        assert_eq!(inv.slots[3].map(|s| s.item), Some(Item::Wood));
        assert!(inv.slots.iter().flatten().any(|s| s.item == Item::Stone), "камень ушёл в рюкзак");
        // Тот же предмет второй раз — не плодит стопки.
        put(Stack::new(Item::Wood, 1), &mut inv, 3);
        assert_eq!(inv.slots.iter().flatten().filter(|s| s.item == Item::Wood).count(), 1);
    }

    #[test]
    fn minerals_go_ores_ingots_crystals_geodes() {
        let groups: Vec<u8> = entries().iter().map(|s| mineral_group(s.item)).filter(|g| *g < 6).collect();
        assert_eq!(groups.len(), crate::camp::ore::Mineral::ALL.len() + 2);
        assert!(groups.is_sorted());
        assert_eq!(tab_of(Item::Slag), RESULTS);
        assert_eq!(tab_of(Item::Element(1)), RESULTS);
        // Вкладка оператора — последняя, после всех.
        assert_eq!(TABS.len(), OPERATOR + 1);
        assert_eq!((OPERATOR, tab_of(Item::DebugStick)), (RESULTS + 1, OPERATOR));
        assert_eq!(tab_of(Item::Block(crate::building::blocks::Block::Meteor)), OPERATOR);
    }

    #[test]
    fn every_tool_material_and_every_item_is_in_a_tab() {
        let e = entries();
        let picks = e.iter().filter(|s| s.item == Item::Pickaxe).count();
        assert_eq!(picks, super::super::mods::Material::BLADES.len(), "каждое лезвие один раз");
        // Одинаковых на вид строк в каталоге нет.
        for (i, a) in e.iter().enumerate() {
            assert!(e[i + 1..].iter().all(|b| !(a.item == b.item && a.name() == b.name())), "{} повторяется", a.name());
        }
        for item in Item::all() {
            assert!(e.iter().any(|s| s.item == item), "{item:?}");
            assert!((1..TABS.len()).contains(&tab_of(item)));
        }
    }
}
