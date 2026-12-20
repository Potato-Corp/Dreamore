//! Кнопки инвентаря (левый верхний угол экрана) и книги: бестиарий рыб, бестиарий минералов, книга рецептов.
//! Ещё кнопки «слесарский стол» (прячет окно крафта), таблица Ларбадора (`larbador.rs`) и КПК (`pda.rs`).
//!
//! `Discovered` — что игрок хоть раз держал в инвентаре; хранится в сохранении (`seen`).
//! Рецепт открыт, когда найдены все его материалы (верёвка и верстак — сразу).
//! Проверка: `/book fish|ore|recipes|craft|close|all` (all — открыть всё).

use crate::camp::ore::Mineral;
use crate::chat::{ChatCommand, ChatState};
use crate::craft::{CraftPanel, Near, Need, RECIPES, Recipe, Station, missing};
use crate::fishing::Fishing;
use crate::fishing::species::Species;
use crate::icon_atlas::IconAtlas;
use crate::inventory::skin::{CellLook, Skin, book_cover, paper, paper_cell, sliced};
use crate::inventory::mods::Material;
use crate::inventory::ui::{PanelBox, PanelRoot, plate_img};
use crate::inventory::{Inventory, InventoryUi, Item, ItemIcons, Notice};
use bevy::platform::collections::HashSet;
use bevy::prelude::*;
use bevy::ui::RelativeCursorPosition;

/// Что игрок уже находил.
#[derive(Resource, Default)]
pub struct Discovered(pub HashSet<Item>);

impl Discovered {
    pub fn fish(&self) -> usize {
        Species::ALL.into_iter().filter(|s| self.0.contains(&Item::Fish(*s))).count()
    }

    pub fn minerals(&self) -> usize {
        Mineral::ALL.into_iter().filter(|m| self.0.contains(&Item::Ore(*m))).count()
    }

    /// Сколько минералов нужно для Облучателя: 80 % бестиария, любые.
    pub fn irradiator_need() -> usize {
        (Mineral::ALL.len() * 4).div_ceil(5)
    }

    /// Открыт рецепт Облучателя.
    pub fn irradiator(&self) -> bool {
        self.minerals() >= Self::irradiator_need()
    }

    /// Рецепты, открытые с самого начала.
    pub fn always(item: Item) -> bool {
        matches!(
            item,
            Item::Rope | Item::Workbench | Item::Tent | Item::Bed | Item::Furnace | Item::Glass | Item::EarthStaff
                | Item::Block(crate::building::blocks::Block::Kiln | crate::building::blocks::Block::Locksmith)
        )
    }

    /// Открыт ли рецепт.
    pub fn recipe(&self, r: &Recipe) -> bool {
        if r.out == Item::Irradiator && !self.irradiator() {
            return false;
        }
        // Каменные инструменты — после всех деревянных, сделанных своими руками.
        if r.tier > 0 && !crate::craft::STONE_OPEN.load(std::sync::atomic::Ordering::Relaxed) {
            return false;
        }
        // Торговый автомат открывается, когда добыта печь, наковальня — с первым железным слитком.
        match r.out {
            Item::TradingMachine => return self.0.contains(&Item::Furnace),
            Item::Anvil => return self.0.contains(&Item::IronIngot) || self.0.contains(&Item::Anvil),
            _ => {}
        }
        Self::always(r.out)
            || r.needs.iter().all(|n| match n {
                Need::Item(i, _) => self.0.iter().any(|d| d.fits(*i)),
                Need::AnyFish(_) => self.fish() > 0,
                Need::Fuel(_) => [Item::Wood, Item::MapleWood, Item::Charcoal, crate::qol::fuel::COAL].iter().any(|i| self.0.contains(i)),
            })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Fish,
    Ore,
    Recipes,
}

/// Состояние книг и кнопок.
#[derive(Resource, Default)]
pub struct Books {
    pub page: Option<Page>,
    /// Окно крафта спрятано кнопкой «слесарский стол» (хранится в сохранении).
    pub craft_hidden: bool,
    /// Окно открыто на E по верстаку или печи: крафт виден всё равно.
    pub station: bool,
    /// Открыт КПК (окно в `pda.rs`).
    pub pda: bool,
    /// Открыта таблица Ларбадора (окно в `larbador.rs`).
    pub table: bool,
    /// Открыт терминал этого Облучателя (`irradiator.rs`).
    pub irr: Option<Entity>,
    /// Таблица открыта кнопкой «ТАБЛИЦА» из терминала этого Облучателя: «Назад» вернёт в него.
    pub table_from_irr: Option<Entity>,
    /// Открыт терминал этого торгового автомата (`shop.rs`).
    pub shop: Option<Entity>,
    /// Открыт терминал технического сектора с этим номером (`sector::terminal`).
    pub terminal: Option<u8>,
    selected: usize,
    /// Лист открытой книги (с нуля): на листе `PER` клеток.
    sheet: usize,
    /// Бестиарий рыб: открытая вкладка биома (`species::Home::ALL`).
    fish_home: usize,
    /// Сколько листов в открытой книге (считает `draw`).
    sheets: usize,
    /// Лист переворачивается: прошло секунд и куда (+1 вперёд, −1 назад).
    flip: Option<(f32, isize)>,
}

impl Books {
    /// Перелистнуть на `step` листов, если есть куда; лист переворачивается анимацией.
    fn turn(&mut self, step: isize) {
        let to = self.sheet as isize + step;
        if to < 0 || to >= self.sheets.max(1) as isize || step == 0 {
            return;
        }
        self.sheet = to as usize;
        self.selected = self.sheet * PER;
        self.flip = Some((0.0, step.signum()));
    }
}

impl Books {
    /// Открыто окно поверх инвентаря: КПК или таблица.
    pub fn overlay(&self) -> bool {
        self.pda || self.table || self.irr.is_some() || self.shop.is_some() || self.terminal.is_some()
    }

    /// Закрыть КПК и таблицу.
    pub fn close_overlay(&mut self) {
        self.pda = false;
        self.table = false;
        self.irr = None;
        self.table_from_irr = None;
        self.shop = None;
        self.terminal = None;
    }

    fn craft_shown(&self) -> bool {
        !self.craft_hidden || self.station
    }
}

#[derive(Component, Clone, Copy, PartialEq, Eq)]
#[require(crate::cursor::Clickable)]
enum BookButton {
    Fish,
    Ore,
    Craft,
    Recipes,
    Larbador,
    Pda,
}

const BUTTONS: [(BookButton, &str); 6] = [
    (BookButton::Fish, "book_fish"),
    (BookButton::Ore, "book_mineral"),
    (BookButton::Craft, "craft_table"),
    (BookButton::Recipes, "book_recipes"),
    (BookButton::Larbador, "larbador"),
    (BookButton::Pda, "pda"),
];

#[derive(Component)]
struct ButtonIcon(BookButton);

#[derive(Component)]
struct ButtonRow;

/// Подпись справа от кнопок: что под мышью.
#[derive(Component)]
struct ButtonLabel;

#[derive(Component)]
struct BookRoot;

#[derive(Component)]
struct BookCover;

#[derive(Component)]
struct PaperBg;

#[derive(Component)]
struct Ribbon;

#[derive(Component)]
struct LeftPage;

#[derive(Component)]
struct RightPage;

#[derive(Component)]
#[require(crate::cursor::Clickable)]
struct BookClose;

/// Загнутый уголок страницы: сколько листов вперёд (−1 — назад).
#[derive(Component)]
#[require(crate::cursor::Clickable)]
struct Turn(isize);

/// Переворачиваемый лист (поверх страниц на время анимации).
#[derive(Component)]
struct PageSheet;

/// Половина разворота: левый край страниц, ширина, верх и высота (точки внутри книги).
const HALF_X: [f32; 2] = [20.0, 432.0];
const HALF_W: f32 = 408.0;
const PAGE_TOP: f32 = 20.0;
const PAGE_H: f32 = 460.0;
const FLIP_SECS: f32 = 0.38;

/// Вкладка биома в бестиарии рыб.
#[derive(Component)]
#[require(crate::cursor::Clickable)]
struct HomeTab(usize);

/// Клетка книги номер N.
#[derive(Component)]
#[require(crate::cursor::Clickable)]
struct Entry(usize);

/// Картинки книги.
#[derive(Resource)]
struct BookArt {
    covers: [Handle<Image>; 3],
    cell: Handle<Image>,
    cell_on: Handle<Image>,
}

pub struct BooksPlugin;

impl Plugin for BooksPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Discovered>()
            .init_resource::<Books>()
            .add_systems(Update, (discover.run_if(crate::save::world_ready), spawn, commands_in, buttons, book_input, show, draw, corners, flip).chain());
    }
}

/// Всё, что появилось в инвентаре, считается найденным.
fn discover(
    inv: Res<Inventory>,
    screen: Res<crate::menu::Screen>,
    mut seen: ResMut<Discovered>,
    mut notice: ResMut<Notice>,
) {
    if *screen != crate::menu::Screen::Playing {
        return;
    }
    let new: Vec<Item> = inv.slots.iter().chain([&inv.off]).flatten().map(|s| s.item).filter(|i| !seen.0.contains(i)).collect();
    if new.is_empty() {
        return;
    }
    let before = seen.fish();
    crate::level::earn(crate::level::FOUND * new.len() as u32);
    // Что делать с находкой: материал лезвия — на наковальню (дерево и камень понятны и так).
    if new.contains(&Item::IronIngot) && !seen.0.contains(&Item::Anvil) {
        notice.0 = Some("Первое железо! Открыт рецепт наковальни".into());
    } else if let Some(m) = new.iter().filter_map(|i| Material::from_item(*i)).find(|m| m.rank() >= Material::Iron.rank()) {
        notice.0 = Some(format!("Материал для наковальни: {}", m.item().name()));
    }
    seen.0.extend(new);
    // Рецепт Облучателя объявляет КПК (сообщение Освальда, `pda.ron`).
    if before < Species::ALL.len() && seen.fish() == Species::ALL.len() {
        notice.0 = Some("Бестиарий рыб и морских жителей полон!".into());
    }
}

fn spawn(
    mut commands: Commands,
    root: Query<Entity, With<PanelRoot>>,
    done: Query<(), With<ButtonRow>>,
    (skin, atlas, fonts): (Option<Res<Skin>>, Res<IconAtlas>, Res<crate::style::Fonts>),
    mut images: ResMut<Assets<Image>>,
) {
    let (Ok(root), true, Some(skin)) = (root.single(), done.is_empty(), skin) else {
        return;
    };
    let paper = images.add(paper());
    let dog_ear = images.add(dog_ear_image());
    commands.insert_resource(BookArt {
        covers: [0x1d4ed8, 0x7e22ce, 0x2f7d32].map(|c| images.add(book_cover(c))),
        cell: images.add(paper_cell(false)),
        cell_on: images.add(paper_cell(true)),
    });
    let icon = |id: &str| ImageNode::new(atlas.by_id.get(id).cloned().unwrap_or_default());
    let row = commands
        .spawn((
            ButtonRow,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(14.0),
                top: Val::Px(14.0),
                align_items: AlignItems::Center,
                ..default()
            },
        ))
        .with_children(|row| {
            for (b, id) in BUTTONS {
                row.spawn((
                    b,
                    RelativeCursorPosition::default(),
                    ImageNode::new(skin.normal.clone()),
                    Node {
                        width: Val::Px(56.0),
                        height: Val::Px(56.0),
                        flex_shrink: 0.0,
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        ..default()
                    },
                ))
                .with_children(|c| {
                    // Невидимая метка тура (`tour.rs`): по ней свечение находит кнопку.
                    c.spawn((
                        crate::tour::Mark(BUTTONS.iter().position(|x| x.0 == b).unwrap_or(0)),
                        Node {
                            position_type: PositionType::Absolute,
                            left: Val::Px(0.0),
                            top: Val::Px(0.0),
                            width: Val::Px(56.0),
                            height: Val::Px(56.0),
                            ..default()
                        },
                        // Без фона и так не видна; скрытой её тур не находил (видимость наследуется от кнопки).
                        ZIndex(3),
                    ));
                    c.spawn((
                        ButtonIcon(b),
                        Node { width: Val::Px(48.0), height: Val::Px(48.0), ..default() },
                        icon(id),
                    ));
                    if b == BookButton::Pda {
                        // Есть непрочитанное: зелёная точка в углу (`pda::unread_dot`).
                        c.spawn((
                            crate::pda::UnreadDot,
                            Node {
                                position_type: PositionType::Absolute,
                                right: Val::Px(3.0),
                                top: Val::Px(3.0),
                                width: Val::Px(10.0),
                                height: Val::Px(10.0),
                                border: UiRect::all(Val::Px(2.0)),
                                ..default()
                            },
                            BackgroundColor(Color::srgb(0.2, 1.0, 0.4)),
                            BorderColor::all(Color::srgb(0.02, 0.1, 0.04)),
                            Visibility::Hidden,
                            ZIndex(2),
                        ));
                    }
                });
            }
            row.spawn((
                ButtonLabel,
                Text::new(""),
                fonts.text(16.0),
                TextColor(Color::srgb(0.99, 0.90, 0.70)),
                Node { margin: UiRect::left(Val::Px(12.0)), ..default() },
            ));
        })
        .id();
    // Левый верхний угол экрана.
    commands.entity(root).add_child(row);

    commands.entity(root).with_children(|r| {
        r.spawn((
            BookRoot,
            Node {
                width: Val::Px(860.0),
                height: Val::Px(500.0),
                padding: UiRect::all(Val::Px(20.0)),
                column_gap: Val::Px(4.0),
                display: Display::None,
                flex_shrink: 0.0,
                ..default()
            },
        ))
        .with_children(|b| {
            b.spawn((BookCover, plate_img(Handle::default())));
            for left in [true, false] {
                b.spawn(Node {
                    flex_grow: 1.0,
                    flex_basis: Val::Px(0.0),
                    padding: UiRect::all(Val::Px(22.0)),
                    ..default()
                })
                .with_children(|p| {
                    p.spawn((PaperBg, plate_img(paper.clone())));
                    let node = Node {
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(8.0),
                        width: Val::Percent(100.0),
                        ..default()
                    };
                    if left {
                        p.spawn((LeftPage, node));
                    } else {
                        p.spawn((RightPage, node));
                    }
                });
            }
            // Лист, который переворачивается, и загнутые уголки для листания (вместо стрелок).
            b.spawn((
                PageSheet,
                Node { position_type: PositionType::Absolute, left: Val::Px(HALF_X[1]), top: Val::Px(PAGE_TOP), width: Val::Px(HALF_W), height: Val::Px(PAGE_H), ..default() },
                ImageNode::new(paper.clone()),
                UiTransform::default(),
                Visibility::Hidden,
                ZIndex(6),
            ));
            for (step, x) in [(-1isize, HALF_X[0] + 6.0), (1, HALF_X[1] + HALF_W - 42.0)] {
                b.spawn((
                    Turn(step),
                    RelativeCursorPosition::default(),
                    Node { position_type: PositionType::Absolute, left: Val::Px(x), top: Val::Px(PAGE_TOP + PAGE_H - 42.0), width: Val::Px(36.0), height: Val::Px(36.0), ..default() },
                    ImageNode::new(dog_ear.clone()),
                    UiTransform { scale: Vec2::new(if step < 0 { -1.0 } else { 1.0 }, 1.0), ..default() },
                    Visibility::Hidden,
                    ZIndex(5),
                ));
            }
            // Красная кожаная закладка со строчкой, свисает ниже обложки.
            b.spawn((
                Ribbon,
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(418.0),
                    top: Val::Px(8.0),
                    width: Val::Px(24.0),
                    height: Val::Px(520.0),
                    border: UiRect::all(Val::Px(4.0)),
                    ..default()
                },
                BackgroundColor(Color::srgb_u8(0xa8, 0x1f, 0x1f)),
                BorderColor::all(Color::srgb_u8(0x45, 0x0a, 0x0a)),
                ZIndex(2),
            ))
            .with_children(|r| {
                for k in 0..31 {
                    r.spawn((
                        Node {
                            position_type: PositionType::Absolute,
                            left: Val::Px(2.0),
                            top: Val::Px(6.0 + 16.0 * k as f32),
                            width: Val::Px(2.0),
                            height: Val::Px(8.0),
                            ..default()
                        },
                        BackgroundColor(Color::srgb_u8(0xf8, 0x71, 0x71)),
                    ));
                }
            });
            b.spawn((
                BookClose,
                RelativeCursorPosition::default(),
                Node {
                    position_type: PositionType::Absolute,
                    right: Val::Px(34.0),
                    top: Val::Px(34.0),
                    width: Val::Px(90.0),
                    height: Val::Px(34.0),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    ..default()
                },
                ZIndex(3),
            ))
            .with_children(|c| {
                c.spawn(plate_img(skin.button.clone()));
                c.spawn((Text::new("Назад"), fonts.text(16.0), TextColor(Color::WHITE)));
            });
        });
    });
}

/// Замочек в правом нижнем углу клетки.
fn lock(parent: &mut ChildSpawnerCommands, img: ImageNode) {
    parent.spawn((
        Node {
            position_type: PositionType::Absolute,
            right: Val::Px(2.0),
            bottom: Val::Px(2.0),
            width: Val::Px(24.0),
            height: Val::Px(24.0),
            ..default()
        },
        img,
        ZIndex(2),
    ));
}

fn commands_in(
    mut cmds: MessageReader<ChatCommand>,
    mut books: ResMut<Books>,
    mut seen: ResMut<Discovered>,
    mut ui: ResMut<InventoryUi>,
) {
    for ChatCommand(c) in cmds.read() {
        let Some(arg) = c.strip_prefix("book") else {
            continue;
        };
        match arg.trim() {
            "all" => seen.0.extend(Item::all()),
            "craft" => books.craft_hidden = !books.craft_hidden,
            "close" => books.page = None,
            p => {
                books.close_overlay();
                books.page = Some(match p.split(' ').next().unwrap_or_default() {
                    "fish" => Page::Fish,
                    "ore" | "ore 2" => Page::Ore,
                    _ => Page::Recipes,
                });
                // `/book ore 2` — сразу второй лист.
                books.sheet = p.split_once(' ').and_then(|(_, n)| n.parse::<usize>().ok()).map_or(0, |n| n.saturating_sub(1));
                books.selected = books.sheet * PER;
                ui.open = true;
            }
        }
    }
}

/// Кнопки в инвентаре: подсветка, подпись, клик.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn buttons(
    mouse: Res<ButtonInput<MouseButton>>,
    chat: Res<ChatState>,
    ui: Res<InventoryUi>,
    skin: Option<Res<Skin>>,
    mut books: ResMut<Books>,
    mut q: Query<(&BookButton, &RelativeCursorPosition, &mut ImageNode), Without<ButtonIcon>>,
    mut icons: Query<(&ButtonIcon, &mut ImageNode), Without<BookButton>>,
    mut label: Query<&mut Text, With<ButtonLabel>>,
    tour: Res<crate::tour::Tour>,
) {
    let Some(skin) = skin else {
        return;
    };
    if !ui.open {
        if books.page.is_some() || books.station || books.overlay() {
            books.page = None;
            books.station = false;
            books.close_overlay();
        }
        return;
    }
    let active = books.page.is_none() && !books.overlay() && ui.cursor.is_none() && !chat.open;
    // Во время тура нажимается только обведённая кнопка (`Tour::button`).
    let allowed = tour.button(books.pda);
    let mut over = None;
    for (b, cur, mut img) in &mut q {
        let index = BUTTONS.iter().position(|x| x.0 == *b);
        let free = !tour.on() || (allowed.is_some() && index == allowed);
        let hover = active && free && cur.cursor_over();
        if hover {
            over = Some(*b);
        }
        let want = skin.cell(if hover { CellLook::Hover } else { CellLook::Normal });
        if img.image != want {
            img.image = want;
        }
    }
    let shown = books.craft_shown();
    for (b, mut img) in &mut icons {
        let dim = match b.0 {
            BookButton::Craft if !shown => 0.4,
            _ => 1.0,
        };
        let tint = Color::srgb(dim, dim, dim);
        if img.color != tint {
            img.color = tint;
        }
    }
    let text = match over {
        Some(BookButton::Fish) => "Бестиарий рыб",
        Some(BookButton::Ore) => "Бестиарий кристаллов и минералов",
        Some(BookButton::Craft) if shown => "Слесарский стол: скрыть крафт",
        Some(BookButton::Craft) => "Слесарский стол: показать крафт",
        Some(BookButton::Recipes) => "Книга рецептов",
        Some(BookButton::Larbador) => "Таблица Ларбадора",
        Some(BookButton::Pda) => "КПК: заметки, лор и сообщения",
        None => "",
    };
    if let Ok(mut t) = label.single_mut()
        && t.0 != text
    {
        t.0 = text.into();
    }
    if !mouse.just_pressed(MouseButton::Left) {
        return;
    }
    let page = match over {
        Some(BookButton::Fish) => Page::Fish,
        Some(BookButton::Ore) => Page::Ore,
        Some(BookButton::Recipes) => Page::Recipes,
        Some(BookButton::Craft) => {
            books.craft_hidden = shown;
            books.station = false;
            return;
        }
        Some(BookButton::Pda) => {
            books.pda = true;
            return;
        }
        Some(BookButton::Larbador) => {
            books.table = true;
            return;
        }
        _ => return,
    };
    books.page = Some(page);
    books.selected = 0;
    books.sheet = 0;
}

/// Мышь в книге: под мышью — выбранное, «Назад» возвращает в инвентарь.
#[allow(clippy::too_many_arguments)]
fn book_input(
    mouse: Res<ButtonInput<MouseButton>>,
    mut books: ResMut<Books>,
    entries: Query<(&Entry, &RelativeCursorPosition)>,
    close: Query<&RelativeCursorPosition, With<BookClose>>,
    turns: Query<(&Turn, &RelativeCursorPosition)>,
    tabs: Query<(&HomeTab, &RelativeCursorPosition)>,
    (seen, mut pins, mut notice): (Res<Discovered>, ResMut<crate::craft::pins::Pins>, ResMut<Notice>),
    mut wheel: MessageReader<bevy::input::mouse::MouseWheel>,
) {
    if books.page.is_none() {
        wheel.clear();
        return;
    }
    for (e, cur) in &entries {
        if cur.cursor_over() && books.selected != e.0 {
            books.selected = e.0;
        }
    }
    // ПКМ по рецепту — закрепить (порядок как в `lines`).
    if mouse.just_pressed(MouseButton::Right)
        && books.page == Some(Page::Recipes)
        && let Some((e, _)) = entries.iter().find(|(_, cur)| cur.cursor_over())
        && let Some(r) = RECIPES.iter().filter(|r| seen.recipe(r)).nth(e.0)
    {
        pins.click(r.out, &mut notice);
    }
    if mouse.just_pressed(MouseButton::Left)
        && let Some((t, _)) = tabs.iter().find(|(_, cur)| cur.cursor_over())
    {
        books.fish_home = t.0;
        books.sheet = 0;
        books.selected = 0;
        return;
    }
    if mouse.just_pressed(MouseButton::Left)
        && let Some((t, _)) = turns.iter().find(|(_, cur)| cur.cursor_over())
    {
        books.turn(t.0);
        return;
    }
    // Колесо листает, как страницы: вниз — вперёд.
    let dy: f32 = wheel.read().map(|w| w.y).sum();
    if dy.abs() > 0.01 && books.flip.is_none() {
        books.turn(if dy < 0.0 { 1 } else { -1 });
    }
    if mouse.just_pressed(MouseButton::Left) && close.iter().any(|c| c.cursor_over()) {
        books.page = None;
    }
}

/// Что видно: книга или окна инвентаря, крафт, ряд кнопок.
#[allow(clippy::type_complexity)]
fn show(
    books: Res<Books>,
    art: Option<Res<BookArt>>,
    chest: Res<crate::inventory::ChestView>,
    mut nodes: Query<
        (&mut Node, Has<BookRoot>, (Has<CraftPanel>, Has<crate::inventory::catalog::CatalogPanel>), Has<ButtonRow>, Has<Ribbon>),
        Or<(With<BookRoot>, With<PanelBox>, With<ButtonRow>, With<Ribbon>)>,
    >,
    mut cover: Query<&mut ImageNode, With<BookCover>>,
    ui: Res<InventoryUi>,
    rules: Res<crate::rules::Rules>,
) {
    if ui.closing() {
        return;
    }
    for (mut n, book, (craft, catalog), row, ribbon) in &mut nodes {
        let on = if book {
            books.page.is_some()
        } else if ribbon {
            books.page == Some(Page::Recipes)
        } else if row {
            books.page.is_none() && !books.overlay()
        } else {
            // В креативе вместо крафта — каталог всех предметов (`inventory::catalog`). Открыл верстак или
            // печь по E — их крафт, а не каталог (правки 2026-12-12c).
            let side = craft || catalog;
            let mode = !side || craft != (rules.creative() && !books.station);
            books.page.is_none() && !books.overlay() && mode && (!side || books.craft_shown() && chest.anvil_open.is_none() && chest.bench_open.is_none() && chest.fire_open.is_none())
        };
        let want = if on { Display::Flex } else { Display::None };
        if n.display != want {
            n.display = want;
        }
    }
    let (Some(art), Some(page)) = (art, books.page) else {
        return;
    };
    for mut img in &mut cover {
        let want = &art.covers[page as usize];
        if img.image != *want {
            *img = sliced(want.clone());
        }
    }
}

const INK: Color = Color::srgb(0.20, 0.12, 0.07);
const INK_SOFT: Color = Color::srgb(0.42, 0.30, 0.19);
const INK_GOOD: Color = Color::srgb(0.10, 0.38, 0.14);
const INK_BAD: Color = Color::srgb(0.62, 0.10, 0.08);
/// Клеток в ряду на странице.
const COLS: usize = 6;
/// Клеток на листе.
const PER: usize = COLS * 5;

/// Строка книги: картинка, открыта ли, заперта ли замочком.
struct Line {
    icon: Handle<Image>,
    known: bool,
    locked: bool,
    recipe: Option<&'static Recipe>,
    /// `None` — Облучатель (такого предмета пока нет).
    item: Option<Item>,
}

/// Виды рыб вкладки биома.
fn fish_of(home: usize) -> Vec<Species> {
    let h = crate::fishing::species::Home::ALL[home.min(1)];
    Species::ALL.into_iter().filter(|s| s.home() == h).collect()
}

fn lines(page: Page, seen: &Discovered, inv: &Inventory, icons: &ItemIcons, home: usize) -> Vec<Line> {
    let beast = |item: Item| Line {
        icon: icons.0[&item].clone(),
        known: seen.0.contains(&item),
        locked: false,
        recipe: None,
        item: Some(item),
    };
    match page {
        Page::Fish => fish_of(home).into_iter().map(|s| beast(Item::Fish(s))).collect(),
        Page::Ore => Mineral::ALL.into_iter().map(|m| beast(Item::Ore(m))).collect(),
        Page::Recipes => {
            RECIPES
                .iter()
                .filter(|r| seen.recipe(r))
                .map(|r| Line {
                    icon: icons.of(&r.stack()).clone(),
                    known: true,
                    locked: !missing(inv, r).is_empty(),
                    recipe: Some(r),
                    item: Some(r.out),
                })
                .collect()
        }
    }
}

/// Картинка; неоткрытое — чёрный силуэт той же картинки.
fn pic(h: &Handle<Image>, size: f32, known: bool) -> impl Bundle {
    (
        Node { width: Val::Px(size), height: Val::Px(size), flex_shrink: 0.0, ..default() },
        ImageNode::new(h.clone()).with_color(if known { Color::WHITE } else { Color::BLACK }),
    )
}

/// Перерисовывает страницы, когда что-то поменялось.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn draw(
    mut commands: Commands,
    mut books: ResMut<Books>,
    (seen, inv, near, fishing): (Res<Discovered>, Res<Inventory>, Res<Near>, Res<Fishing>),
    (icons, atlas, art, fonts): (Option<Res<ItemIcons>>, Res<IconAtlas>, Option<Res<BookArt>>, Res<crate::style::Fonts>),
    left: Query<Entity, With<LeftPage>>,
    right: Query<Entity, With<RightPage>>,
    mut cells: Query<(&Entry, &mut ImageNode)>,
    mut last: Local<Option<(Page, usize, Vec<u32>)>>,
) {
    let (Some(icons), Some(art), Ok(left), Ok(right)) = (icons, art, left.single(), right.single()) else {
        return;
    };
    let Some(page) = books.page else {
        *last = None;
        return;
    };
    for (e, mut img) in &mut cells {
        let want = if e.0 == books.selected { &art.cell_on } else { &art.cell };
        if img.image != *want {
            img.image = want.clone();
        }
    }
    // Подпись того, что на страницах: книга, выбранная клетка, найденное, материалы, постройки рядом.
    let mut sig = vec![books.sheet as u32, books.fish_home as u32, seen.0.len() as u32, u32::from(near.workbench), u32::from(near.furnace.is_some())];
    if page == Page::Recipes {
        sig.extend(RECIPES.iter().flat_map(|r| r.needs.iter().map(|n| n.have(&inv))));
    }
    let all = last.as_ref().is_none_or(|l| l.0 != page || l.2 != sig);
    if !all && last.as_ref().is_some_and(|l| l.1 == books.selected) {
        return;
    }
    *last = Some((page, books.selected, sig));
    let list = lines(page, &seen, &inv, &icons, books.fish_home);
    let sheets = list.len().div_ceil(PER).max(1);
    if books.sheets != sheets {
        books.sheets = sheets;
    }
    let text = |p: &mut ChildSpawnerCommands, s: String, size: f32, c: Color| {
        p.spawn((Text::new(s), fonts.text(size), TextColor(c)));
    };
    if all {
        commands.entity(left).despawn_children();
        commands.entity(left).with_children(|p| {
            let (title, foot) = match page {
                Page::Fish => {
                    let (n, m) = (seen.fish(), Species::ALL.len());
                    let reward = if n == m {
                        "Бестиарий собран! Награда появится позже."
                    } else {
                        "Открой всех и получи случайную награду (появится позже)."
                    };
                    ("Рыбы и водные жители", format!("Всего открыто {n} из {m}\n{reward}"))
                }
                Page::Ore => {
                    let (n, m) = (seen.minerals(), Mineral::ALL.len());
                    let need = Discovered::irradiator_need();
                    let reward = if n >= need {
                        "Рецепт Облучателя открыт!".to_string()
                    } else {
                        format!("Для рецепта Облучателя: {n} из {need}.")
                    };
                    ("Кристаллы и минералы", format!("Открыто {n} из {m}\n{reward}"))
                }
                Page::Recipes => ("Рецепты", "Замочек: не хватает материалов\nПКМ: закрепить рецепт на экране".to_string()),
            };
            // Вкладки биомов: категории бестиария рыб.
            if page == Page::Fish {
                p.spawn(Node { column_gap: Val::Px(6.0), margin: UiRect::bottom(Val::Px(4.0)), ..default() }).with_children(|row| {
                    for (k, h) in crate::fishing::species::Home::ALL.into_iter().enumerate() {
                        let all = fish_of(k);
                        let got = all.iter().filter(|s| seen.0.contains(&Item::Fish(**s))).count();
                        let on = k == books.fish_home;
                        row.spawn((
                            HomeTab(k),
                            RelativeCursorPosition::default(),
                            Node { padding: UiRect::axes(Val::Px(8.0), Val::Px(3.0)), border: UiRect::all(Val::Px(2.0)), border_radius: BorderRadius::all(Val::Px(4.0)), ..default() },
                            BackgroundColor(if on { Color::srgba(0.55, 0.36, 0.12, 0.35) } else { Color::srgba(0.0, 0.0, 0.0, 0.06) }),
                            BorderColor::all(if on { Color::srgb(0.55, 0.36, 0.12) } else { Color::srgba(0.3, 0.2, 0.1, 0.35) }),
                        ))
                        .with_children(|b| {
                            b.spawn((Text::new(format!("{} {got}/{}", h.name(), all.len())), fonts.text(14.0), TextColor(if on { INK } else { INK_SOFT })));
                        });
                    }
                });
            }
            let sheets = list.len().div_ceil(PER).max(1);
            let sheet = books.sheet.min(sheets - 1);
            p.spawn(Node { justify_content: JustifyContent::SpaceBetween, align_items: AlignItems::Center, width: Val::Px(COLS as f32 * 56.0), ..default() })
                .with_children(|row| {
                    text(row, title.into(), if sheets > 1 { 20.0 } else { 24.0 }, INK);
                    if sheets > 1 {
                        text(row, format!("стр. {} из {sheets}", sheet + 1), 15.0, INK_SOFT);
                    }
                });
            p.spawn(Node { flex_wrap: FlexWrap::Wrap, width: Val::Px(COLS as f32 * 56.0), ..default() }).with_children(|g| {
                for (i, l) in list.iter().enumerate().skip(sheet * PER).take(PER) {
                    let bg = if i == books.selected { &art.cell_on } else { &art.cell };
                    g.spawn((
                        Entry(i),
                        RelativeCursorPosition::default(),
                        ImageNode::new(bg.clone()),
                        Node {
                            width: Val::Px(56.0),
                            height: Val::Px(56.0),
                            justify_content: JustifyContent::Center,
                            align_items: AlignItems::Center,
                            ..default()
                        },
                    ))
                    .with_children(|c| {
                        c.spawn(pic(&l.icon, 48.0, l.known));
                        if l.locked {
                            lock(c, ImageNode::new(atlas.by_id.get("hud_lock").cloned().unwrap_or_default()));
                        }
                    });
                }
            });
            text(p, foot, 16.0, INK_SOFT);
        });
    }
    commands.entity(right).despawn_children();
    let Some(l) = list.get(books.selected).or(list.first()) else {
        return;
    };
    commands.entity(right).with_children(|p| {
        p.spawn(pic(&l.icon, 96.0, l.known));
        if !l.known {
            text(p, "???".into(), 24.0, INK);
            return;
        }
        text(p, l.item.map_or("Облучатель", Item::name).into(), 24.0, INK);
        match (page, l.item, l.recipe) {
            (Page::Fish, Some(Item::Fish(s)), _) => {
                let i = s.info();
                text(p, format!("Редкость: {}", i.rarity.name()), 16.0, INK_SOFT);
                let place = if s.amber() { "Янтарный Лес: пруды и речки" } else { "море у Пальмового острова" };
                text(p, format!("Где: {place}"), 16.0, INK);
                text(p, format!("Вес: {} – {} кг", i.mass.0, i.mass.1), 16.0, INK);
                text(p, format!("Назначение: {}", i.purpose.name()), 16.0, INK);
                if !s.amber() {
                    let depth = if i.depth > 0.0 { format!("Глубина: от {} м", i.depth) } else { "Глубина: любая".into() };
                    text(p, depth, 16.0, INK);
                }
                text(p, if s.amber() { "Ловится удочкой в прудах и речках" } else if s.bottom() { "Живёт на дне: бери руками (E)" } else if i.night { "Клюёт только ночью" } else { "Клюёт днём и ночью" }.into(), 16.0, INK);
                // Жареная: видна, когда попробовал пожарить.
                let cooked = Item::Cooked(s);
                let known = seen.0.contains(&cooked);
                p.spawn(Node { align_items: AlignItems::Center, column_gap: Val::Px(8.0), ..default() }).with_children(|row| {
                    row.spawn(pic(&icons.0[&cooked], 48.0, known));
                    let line = if known { format!("{}: сытность {:.0}", cooked.name(), s.cooked_hunger()) } else { "Жареная: ещё не готовил".into() };
                    text(row, line, 16.0, if known { INK_GOOD } else { INK_SOFT });
                });
                if let Some(best) = fishing.log.get(&s) {
                    text(p, format!("Твой рекорд: {best:.2} кг"), 16.0, INK_GOOD);
                }
            }
            (Page::Ore, Some(Item::Ore(m)), _) => {
                text(p, format!("Редкость: {} из 5", m.rarity()), 16.0, INK_SOFT);
                if let Some((lo, hi)) = m.price_range() {
                    text(p, format!("Цена: {lo} – {hi} $"), 16.0, INK);
                }
                text(p, m.description().into(), 16.0, INK);
            }
            (_, _, Some(r)) => {
                text(p, format!("Получится: {} шт.", r.count), 16.0, INK_SOFT);
                for n in r.needs {
                    let have = n.have(&inv);
                    let item = match n {
                        Need::Item(i, _) => *i,
                        Need::AnyFish(_) => Item::Fish(Species::Sardine),
                        Need::Fuel(_) => crate::qol::fuel::COAL,
                    };
                    let color = if have >= n.count() { INK_GOOD } else { INK_BAD };
                    p.spawn(Node { align_items: AlignItems::Center, column_gap: Val::Px(8.0), ..default() })
                        .with_children(|row| {
                            row.spawn(pic(&icons.0[&item], 48.0, true));
                            text(row, format!("{}  {}/{}", n.name(), have.min(999), n.count()), 16.0, color);
                        });
                }
                let place = match r.at {
                    Station::Hand => "Делается руками".to_string(),
                    s => format!("Где: {}{}", s.name(), if near.has(s) { " (рядом)" } else { "" }),
                };
                text(p, place, 16.0, INK);
            }
            _ => text(p, "Чертёж найден. Собрать его пока нельзя: материалы появятся позже.".into(), 16.0, INK),
        }
    });
}

/// Загнутые уголки видны, только когда есть куда листать.
fn corners(books: Res<Books>, mut q: Query<(&Turn, &mut Visibility)>) {
    for (t, mut v) in &mut q {
        let can = books.page.is_some() && {
            let to = books.sheet as isize + t.0;
            to >= 0 && to < books.sheets as isize
        };
        v.set_if_neq(if can { Visibility::Inherited } else { Visibility::Hidden });
    }
}

/// Лист переворачивается через корешок: сначала поднимается с одной страницы (сужается к
/// корешку и темнеет), потом ложится на другую.
fn flip(time: Res<Time<Real>>, mut books: ResMut<Books>, mut q: Query<(&mut Node, &mut UiTransform, &mut Visibility, &mut ImageNode), With<PageSheet>>) {
    let Ok((mut node, mut tf, mut vis, mut img)) = q.single_mut() else {
        return;
    };
    let Some((t, dir)) = books.flip else {
        vis.set_if_neq(Visibility::Hidden);
        return;
    };
    let t = t + time.delta_secs();
    if t >= FLIP_SECS || books.page.is_none() {
        books.flip = None;
        vis.set_if_neq(Visibility::Hidden);
        return;
    }
    books.flip = Some((t, dir));
    let u = t / FLIP_SECS;
    // Вперёд: лист поднимается с правой страницы и ложится на левую; назад — наоборот.
    let (first, second) = if dir > 0 { (1, 0) } else { (0, 1) };
    let (half, s) = if u < 0.5 { (first, 1.0 - u * 2.0) } else { (second, (u - 0.5) * 2.0) };
    let s = s.max(0.02);
    node.left = Val::Px(HALF_X[half]);
    // Край у корешка стоит на месте: сдвиг на половину потерянной ширины к корешку.
    let toward_spine = if half == 1 { -1.0 } else { 1.0 };
    tf.translation = Val2::px(toward_spine * (1.0 - s) * HALF_W * 0.5, 0.0);
    tf.scale = Vec2::new(s, 1.0);
    let shade = 0.65 + 0.35 * s;
    img.color = Color::srgb(shade, shade * 0.97, shade * 0.92);
    vis.set_if_neq(Visibility::Inherited);
}

/// Загнутый уголок страницы (правый нижний): бумажный клапан с тенью сгиба.
fn dog_ear_image() -> Image {
    use bevy::asset::RenderAssetUsages;
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
    let n = 18u32;
    let mut data = Vec::with_capacity((n * n * 4) as usize);
    for y in 0..n {
        for x in 0..n {
            let d = x as i32 + y as i32 - n as i32 + 1;
            let px = if d > 1 {
                // Сам клапан: светлая бумага, темнее к сгибу.
                let k = 1.0 - (d as f32 / n as f32) * 0.25;
                [(236.0 * k) as u8, (214.0 * k) as u8, (168.0 * k) as u8, 255]
            } else if d >= 0 {
                [120, 86, 48, 255]
            } else if d >= -2 {
                [60, 40, 20, 70]
            } else {
                [0, 0, 0, 0]
            };
            data.extend_from_slice(&px);
        }
    }
    let mut img = Image::new(Extent3d { width: n, height: n, depth_or_array_layers: 1 }, TextureDimension::D2, data, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::default());
    img.sampler = bevy::image::ImageSampler::nearest();
    img
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recipes_open_with_materials() {
        let mut d = Discovered::default();
        let open = |d: &Discovered, out: Item| RECIPES.iter().any(|r| r.out == out && d.recipe(r));
        assert!(open(&d, Item::Rope) && open(&d, Item::Workbench));
        // Открыты с самого начала (правки 2026-12-19).
        use crate::building::blocks::Block;
        for i in [Item::Furnace, Item::Glass, Item::EarthStaff, Item::Block(Block::Kiln), Item::Block(Block::Locksmith)] {
            assert!(open(&d, i), "{i:?}");
        }
        assert!(!open(&d, Item::Chest) && !open(&d, Item::CookedFish));
        d.0.insert(Item::Wood);
        assert!(!open(&d, Item::Chest), "нужны все материалы");
        d.0.insert(Item::Stone);
        assert!(open(&d, Item::Chest));
        assert!(!open(&d, Item::Anvil), "наковальня ждёт железа");
        d.0.insert(Item::IronIngot);
        assert!(open(&d, Item::Anvil));
        d.0.insert(Item::Fish(Species::Tuna));
        assert!(open(&d, Item::CookedFish));
    }

    #[test]
    fn irradiator_needs_four_fifths() {
        let mut d = Discovered::default();
        assert_eq!(Discovered::irradiator_need(), 42);
        for m in Mineral::ALL.into_iter().rev().take(42) {
            assert!(!d.irradiator());
            d.0.insert(Item::Ore(m));
        }
        assert!(d.irradiator());
    }

    /// Клетки влезают на лист без прокрутки (до двух листов).
    #[test]
    fn pages_fit() {
        assert!(RECIPES.len() <= PER * 2);
        assert!([Mineral::ALL.len(), Species::ALL.len()].into_iter().all(|n| n <= PER * 2));
    }
}
