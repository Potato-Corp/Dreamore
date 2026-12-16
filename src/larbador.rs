//! Таблица Ларбадора: вымышленная периодическая таблица, цель игры. Кнопка — после книги рецептов
//! в ряду кнопок инвентаря (`books.rs`), окно — бежевый корпус с чёрно-зелёным экраном, как у КПК.
//!
//! Данные — `assets/config/larbador.ron` (встроены в exe): 6 семейств-колонок, 24 клетки и 2 тайные
//! (`Lm`, `Pn`, видны только открытыми). Таблица видна с начала игры: закрытая клетка показывает
//! номер, семейство и подсказку, как получить. Первый ряд открывается найденным минералом
//! (`Get::Ore`), остальное — реакциями Облучателя (этап C вызовет `Larbador::open`).
//! Новый элемент — уведомление КПК над хотбаром.
//!
//! Сохранение: строки `larbador <номер>`. Старое сохранение без них открывает заслуженное молча.
//! Проверка: `/larbador open|all|reset|<номер>`.

use crate::books::{Books, Discovered};
use crate::chat::ChatCommand;
use crate::inventory::ui::PanelRoot;
use crate::inventory::{InventoryUi, Item};
use crate::pda::Pda;
use bevy::platform::collections::HashSet;
use bevy::prelude::*;
use bevy::ui::RelativeCursorPosition;
use serde::Deserialize;
use std::sync::OnceLock;

// ---------- данные ----------

/// Обычных клеток (без тайных).
pub const CELLS: u8 = 24;
pub const COLS: u8 = 6;

/// Как получить элемент.
#[derive(Deserialize, Clone, PartialEq, Debug)]
pub enum Get {
    /// Минерал (id предмета-руды) побывал в инвентаре.
    Ore(String),
    /// Реакция в Облучателе.
    Reaction,
    /// Тайная клетка.
    Secret,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Element {
    pub n: u8,
    pub sym: String,
    pub name: String,
    pub family: u8,
    pub get: Get,
    pub how: String,
    pub text: String,
}

impl Element {
    pub fn secret(&self) -> bool {
        self.n > CELLS
    }

    /// Колонка и ряд клетки; тайные — пятый ряд, с первой колонки.
    pub fn cell(&self) -> (u8, u8) {
        if self.secret() { (self.n - CELLS - 1, 4) } else { ((self.n - 1) % COLS, (self.n - 1) / COLS) }
    }

    /// Место в окне таблицы, как у Менделеева (просьба 2026-12-04): группа 0..8 и период 0..4.
    /// Период 1 — две клетки по краям, 2 и 3 — по восемь, 4 — шесть; тайные — отдельной
    /// строкой ниже (как лантаноиды), с третьей группы.
    pub fn spot(&self) -> (u8, u8) {
        match self.n {
            1 => (0, 0),
            2 => (GROUPS - 1, 0),
            3..=10 => (self.n - 3, 1),
            11..=18 => (self.n - 11, 2),
            n if n <= CELLS => (n - 19, 3),
            n => (n - CELLS - 1 + 2, 5),
        }
    }

    pub fn category(&self) -> Category {
        if self.secret() {
            return Category::Secret;
        }
        match self.spot() {
            (0, 0) => Category::NonMetal,
            (0, _) => Category::Active,
            (1, _) => Category::Light,
            (2 | 3, _) => Category::Heavy,
            (4, _) => Category::Metalloid,
            (5, _) => Category::NonMetal,
            (6, _) => Category::Caustic,
            _ => Category::Inert,
        }
    }
}

/// Групп (колонок) в окне таблицы.
pub const GROUPS: u8 = 8;
/// Периодов (рядов) обычных клеток.
const PERIODS: u8 = 4;

/// Разряд элемента в таблице: металлы, полуметаллы, неметаллы и т. д. — свой цвет клетки.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Category {
    Active,
    Light,
    Heavy,
    Metalloid,
    NonMetal,
    Caustic,
    Inert,
    Secret,
}

impl Category {
    pub const ALL: [Category; 8] =
        [Category::Active, Category::Light, Category::Heavy, Category::Metalloid, Category::NonMetal, Category::Caustic, Category::Inert, Category::Secret];

    pub fn name(self) -> &'static str {
        match self {
            Category::Active => "Активные металлы",
            Category::Light => "Лёгкие металлы",
            Category::Heavy => "Тяжёлые металлы",
            Category::Metalloid => "Полуметаллы",
            Category::NonMetal => "Неметаллы",
            Category::Caustic => "Едкие",
            Category::Inert => "Инертные",
            Category::Secret => "Тайные",
        }
    }

    pub fn color(self) -> Color {
        match self {
            Category::Active => Color::srgb(1.0, 0.36, 0.32),
            Category::Light => Color::srgb(1.0, 0.62, 0.25),
            Category::Heavy => Color::srgb(0.45, 0.68, 1.0),
            Category::Metalloid => Color::srgb(0.30, 0.85, 0.80),
            Category::NonMetal => Color::srgb(0.45, 0.95, 0.40),
            Category::Caustic => Color::srgb(1.0, 0.90, 0.30),
            Category::Inert => Color::srgb(0.78, 0.55, 1.0),
            Category::Secret => Color::srgb(1.0, 0.50, 0.85),
        }
    }
}

#[derive(Deserialize, Clone, Debug)]
pub struct Table {
    pub families: Vec<String>,
    pub elements: Vec<Element>,
}

pub fn parse(src: &str) -> Result<Table, String> {
    ron::from_str(src).map_err(|e| e.to_string())
}

pub fn table() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(|| {
        parse(include_str!("../assets/config/larbador.ron")).unwrap_or_else(|e| {
            error!("larbador.ron не читается: {e}");
            Table { families: Vec::new(), elements: Vec::new() }
        })
    })
}

pub fn element(n: u8) -> Option<&'static Element> {
    table().elements.iter().find(|e| e.n == n)
}

/// Короткое имя предмета-элемента для сохранения и /give: `el_` + символ.
pub fn item_id(n: u8) -> &'static str {
    static IDS: OnceLock<Vec<(u8, String)>> = OnceLock::new();
    let ids = IDS.get_or_init(|| table().elements.iter().map(|e| (e.n, format!("el_{}", e.sym.to_lowercase()))).collect());
    ids.iter().find(|i| i.0 == n).map_or("element", |i| i.1.as_str())
}

/// Цвет элемента: по семейству (колонке).
pub fn color(n: u8) -> [f32; 3] {
    const FAMILY: [[f32; 3]; 6] = [
        [0.55, 0.85, 1.00], // Сияющие
        [0.62, 0.55, 0.78], // Тяжёлые
        [1.00, 0.78, 0.25], // Солнечные
        [0.45, 0.80, 0.72], // Пещерные
        [0.95, 0.50, 0.70], // Живые
        [0.70, 0.45, 1.00], // Сонные
    ];
    element(n).map_or([0.8, 0.8, 0.8], |e| FAMILY[e.family as usize % FAMILY.len()])
}

/// Редкость предмета-элемента: ряд 1 — 2, ряд 4 — 5, тайные — 5.
pub fn rarity(n: u8) -> u8 {
    element(n).map_or(3, |e| (e.cell().1 + 2).min(5))
}

fn family(e: &Element) -> &'static str {
    table().families.get(e.family as usize).map_or("", |s| s.as_str())
}

// ---------- состояние ----------

#[derive(Resource, Default)]
pub struct Larbador {
    /// Открытые клетки (номера).
    pub found: HashSet<u8>,
    /// Следующая проверка открывает без уведомлений (старое сохранение).
    quiet: bool,
    selected: u8,
    /// Когда выбрана клетка: описание печатается по буквам с этого момента.
    typed_from: f32,
    /// Открыт крупный вид выбранной клетки (просьба 2026-12-04): с какого момента.
    zoom: Option<f32>,
}

impl Larbador {
    /// Открытых обычных клеток.
    pub fn filled(&self) -> usize {
        self.found.iter().filter(|n| **n <= CELLS).count()
    }

    /// Все 24 клетки открыты (для финала и титров).
    #[allow(dead_code)]
    pub fn complete(&self) -> bool {
        self.filled() == CELLS as usize
    }

    /// Открыть элемент. Возвращает true, если он новый (тогда уведомление уже в очереди КПК).
    pub fn open(&mut self, n: u8, pda: &mut Pda) -> bool {
        let Some(e) = element(n) else {
            return false;
        };
        if !self.found.insert(n) {
            return false;
        }
        if !self.quiet {
            pda.notify("ТАБЛИЦА ЛАРБАДОРА · НОВЫЙ ЭЛЕМЕНТ", format!("{} · {}", e.sym, e.name));
        }
        true
    }

    /// Открыть клетки за найденные минералы и за сами элементы, побывавшие в инвентаре.
    pub fn check(&mut self, seen: &Discovered, pda: &mut Pda) {
        for e in &table().elements {
            if self.found.contains(&e.n) {
                continue;
            }
            let ore = match &e.get {
                Get::Ore(id) => Item::from_id(id).is_some_and(|i| seen.0.contains(&i)),
                _ => false,
            };
            if ore || seen.0.contains(&Item::Element(e.n)) {
                self.open(e.n, pda);
            }
        }
        self.quiet = false;
    }
}

pub fn save_lines(world: &World) -> Vec<String> {
    let mut v: Vec<u8> = world.resource::<Larbador>().found.iter().copied().collect();
    v.sort();
    v.into_iter().map(|n| n.to_string()).collect()
}

pub fn load(world: &mut World, lines: &[String]) {
    let mut t = Larbador { quiet: lines.is_empty(), selected: 1, ..default() };
    t.found.extend(lines.iter().filter_map(|l| l.trim().parse::<u8>().ok()).filter(|n| element(*n).is_some()));
    *world.resource_mut::<Larbador>() = t;
}

/// Новый мир: таблица пустая.
pub fn reset(world: &mut World) {
    *world.resource_mut::<Larbador>() = Larbador { selected: 1, ..default() };
}

// ---------- окно ----------

const GREEN: Color = Color::srgb(41.0 / 255.0, 204.0 / 255.0, 82.0 / 255.0);
const BRIGHT: Color = Color::srgb(0.2, 1.0, 0.4);
const DIM: Color = Color::srgb(0.10, 0.45, 0.20);
const FAINT: Color = Color::srgb(0.05, 0.22, 0.10);
const BLACK: Color = Color::srgb(5.0 / 255.0, 8.0 / 255.0, 5.0 / 255.0);
const BEIGE: Color = Color::srgb_u8(0xd9, 0xcb, 0xa3);
const BEIGE_DARK: Color = Color::srgb_u8(0x8f, 0x7f, 0x5a);
const INK: Color = Color::srgb_u8(0x3b, 0x31, 0x22);

const CELL_W: f32 = 64.0;
const CELL_H: f32 = 58.0;
const GAP: f32 = 5.0;
/// Колонка номеров периодов слева.
const PERIOD_W: f32 = 16.0;
const TYPE_SPEED: f32 = 90.0;

#[derive(Component)]
struct TableRoot;
#[derive(Component)]
#[require(crate::cursor::Clickable)]
struct TableClose;
#[derive(Component)]
struct TableGrid;
/// Окно, в котором таблицу листают и приближают.
#[derive(Component)]
struct TableView;
/// Сама таблица внутри окна (сдвиг и масштаб — `UiTransform`).
#[derive(Component)]
struct TablePan;

/// Пределы масштаба таблицы.
const ZOOM_MIN: f32 = 0.6;
const ZOOM_MAX: f32 = 3.0;
#[derive(Component)]
#[require(crate::cursor::Clickable)]
struct TableCell(u8);
#[derive(Component)]
struct TableCount;
#[derive(Component)]
struct InfoHead;
#[derive(Component)]
struct InfoTitle;
#[derive(Component)]
struct InfoBody;
#[derive(Component)]
struct InfoHow;
/// Ряд с сеткой и описанием (прячется в крупном виде).
#[derive(Component)]
struct TableRow;
/// Крупный вид клетки.
#[derive(Component)]
struct ZoomRoot;
/// Части крупного вида: 0 номер, 1 масса, 2 символ, 3 имя, 4 семейство, 5 свойства, 6 текст.
#[derive(Component)]
struct ZoomText(u8);
/// Рамка большой клетки (цвет семейства).
#[derive(Component)]
struct ZoomCell;
/// Место для атома: орбиты и электроны.
#[derive(Component)]
struct ZoomAtom;
/// Электрон: оболочка, номер на ней, сколько на ней.
#[derive(Component)]
struct Electron(u8, u8, u8);

/// Свойства элемента для крупного вида. Элементы вымышленные, поэтому числа выводятся из номера
/// и семейства по одной формуле: соседние клетки похожи, тайные — заметно тяжелее.
pub struct Props {
    pub protons: u8,
    pub mass: f32,
    pub shells: Vec<u8>,
    pub state: &'static str,
    pub melt: i32,
    pub density: f32,
}

pub fn props(e: &Element) -> Props {
    let n = e.n as f32;
    let f = e.family as f32;
    let mut shells = Vec::new();
    let mut left = e.n;
    for cap in [2u8, 8, 8, 18] {
        if left == 0 {
            break;
        }
        let k = left.min(cap);
        shells.push(k);
        left -= k;
    }
    const STATE: [&str; 6] = ["газ, светится", "твёрдое, тяжёлое", "жидкое, тёплое", "твёрдое, растёт кристаллами", "мягкое, как воск", "пар, мерцает"];
    let secret = if e.secret() { 1.6 } else { 1.0 };
    Props {
        protons: e.n,
        mass: ((n * 2.47 + 1.3 + f * 0.61) * secret * 100.0).round() / 100.0,
        shells,
        state: STATE[e.family as usize % STATE.len()],
        melt: match e.family {
            0 | 5 => -260 + e.n as i32 * 9,
            2 => -40 + e.n as i32 * 14,
            _ => 180 + e.n as i32 * 61 + e.family as i32 * 37,
        },
        density: ((0.4 + n * 0.29 + f * 0.35) * secret * 10.0).round() / 10.0,
    }
}

pub struct LarbadorPlugin;

impl Plugin for LarbadorPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Larbador { selected: 1, ..default() }).add_systems(
            Update,
            (commands_in, unlock.run_if(crate::menu::playing), spawn_ui, window_input, draw_window, draw_zoom, pan_zoom)
                .chain(),
        );
    }
}

fn unlock(mut t: ResMut<Larbador>, seen: Res<Discovered>, mut pda: ResMut<Pda>) {
    t.check(&seen, &mut pda);
}

fn commands_in(
    mut cmds: MessageReader<ChatCommand>,
    mut t: ResMut<Larbador>,
    mut pda: ResMut<Pda>,
    mut books: ResMut<Books>,
    mut ui: ResMut<InventoryUi>,
    time: Res<Time>,
) {
    for ChatCommand(c) in cmds.read() {
        let Some(arg) = c.strip_prefix("larbador") else {
            continue;
        };
        match arg.trim() {
            "all" => {
                for e in &table().elements {
                    t.open(e.n, &mut pda);
                }
            }
            "reset" => *t = Larbador { selected: 1, ..default() },
            // `/larbador zoom N` — открыть таблицу сразу на крупном виде клетки N.
            a if a.starts_with("zoom") => {
                books.page = None;
                books.pda = false;
                books.table = true;
                ui.open = true;
                t.selected = a[4..].trim().parse().unwrap_or(1).clamp(1, CELLS + 2);
                t.typed_from = time.elapsed_secs();
                t.zoom = Some(time.elapsed_secs());
            }
            a if a.parse::<u8>().is_ok() => {
                t.open(a.parse().unwrap_or(0), &mut pda);
            }
            _ => {
                books.page = None;
                books.pda = false;
                books.table = true;
                ui.open = true;
                t.typed_from = time.elapsed_secs();
            }
        }
    }
}

fn text(fonts: &crate::style::Fonts, s: &str, size: f32, color: Color) -> impl Bundle {
    (Text::new(s), fonts.text(size), TextColor(color))
}

fn spawn_ui(mut commands: Commands, root: Query<Entity, With<PanelRoot>>, done: Query<(), With<TableRoot>>, fonts: Res<crate::style::Fonts>) {
    let (Ok(root), true) = (root.single(), done.is_empty()) else {
        return;
    };
    commands.entity(root).with_children(|r| {
        r.spawn((
            TableRoot,
            Node {
                width: Val::Px(920.0),
                height: Val::Px(560.0),
                padding: UiRect::all(Val::Px(14.0)),
                border: UiRect::all(Val::Px(6.0)),
                flex_direction: FlexDirection::Column,
                display: Display::None,
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(BEIGE),
            BorderColor::all(BEIGE_DARK),
        ))
        .with_children(|b| {
            b.spawn(Node {
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                margin: UiRect::bottom(Val::Px(10.0)),
                ..default()
            })
            .with_children(|h| {
                h.spawn(Node { align_items: AlignItems::Center, column_gap: Val::Px(10.0), ..default() }).with_children(|l| {
                    l.spawn((Node { width: Val::Px(10.0), height: Val::Px(10.0), ..default() }, BackgroundColor(BRIGHT)));
                    l.spawn(text(&fonts, "VELORA  LARBADOR TABLE", 18.0, INK));
                });
                h.spawn((
                    TableClose,
                    RelativeCursorPosition::default(),
                    Node { padding: UiRect::axes(Val::Px(16.0), Val::Px(5.0)), border: UiRect::all(Val::Px(2.0)), ..default() },
                    BackgroundColor(BEIGE_DARK),
                    BorderColor::all(INK),
                ))
                .with_children(|c| {
                    c.spawn(text(&fonts, "Назад", 16.0, Color::WHITE));
                });
            });
            b.spawn((
                Node {
                    flex_grow: 1.0,
                    flex_direction: FlexDirection::Column,
                    padding: UiRect::all(Val::Px(12.0)),
                    border: UiRect::all(Val::Px(3.0)),
                    row_gap: Val::Px(8.0),
                    overflow: Overflow::clip(),
                    ..default()
                },
                BackgroundColor(BLACK), crate::term_fx::CrtScreen::default(),
                BorderColor::all(Color::srgb_u8(0x3a, 0x35, 0x28)),
            ))
            .with_children(|s| {
                s.spawn(Node { justify_content: JustifyContent::SpaceBetween, ..default() }).with_children(|t| {
                    t.spawn(text(&fonts, "ТАБЛИЦА ЛАРБАДОРА", 18.0, BRIGHT));
                    t.spawn((TableCount, text(&fonts, "", 16.0, GREEN)));
                });
                s.spawn((TableRow, Node { flex_grow: 1.0, column_gap: Val::Px(16.0), min_height: Val::Px(0.0), ..default() })).with_children(|row| {
                    // Окно таблицы: колесо — приблизить/отдалить к курсору, ЛКМ с протяжкой — листать,
                    // средняя кнопка — как было (`pan_zoom`).
                    row.spawn((TableView, RelativeCursorPosition::default(), Node { flex_shrink: 0.0, overflow: Overflow::clip(), ..default() })).with_children(|view| {
                    view.spawn((TablePan, UiTransform::default(), Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(GAP), flex_shrink: 0.0, ..default() })).with_children(|g| {
                        // Номера групп над колонками (как у Менделеева).
                        g.spawn(Node { column_gap: Val::Px(GAP), padding: UiRect::left(Val::Px(PERIOD_W + GAP)), ..default() }).with_children(|h| {
                            for k in 0..GROUPS {
                                h.spawn(Node { width: Val::Px(CELL_W), justify_content: JustifyContent::Center, ..default() }).with_children(|c| {
                                    c.spawn(text(&fonts, ["I", "II", "III", "IV", "V", "VI", "VII", "VIII"][k as usize], 12.0, DIM));
                                });
                            }
                        });
                        g.spawn((TableGrid, Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(GAP), ..default() }));
                        // Легенда: цвет — разряд.
                        g.spawn(Node { flex_wrap: FlexWrap::Wrap, column_gap: Val::Px(12.0), row_gap: Val::Px(4.0), max_width: Val::Px(PERIOD_W + (CELL_W + GAP) * GROUPS as f32), margin: UiRect::top(Val::Px(4.0)), ..default() })
                            .with_children(|l| {
                                for c in Category::ALL {
                                    l.spawn(Node { column_gap: Val::Px(5.0), align_items: AlignItems::Center, ..default() }).with_children(|i| {
                                        i.spawn((Node { width: Val::Px(11.0), height: Val::Px(11.0), border: UiRect::all(Val::Px(1.0)), ..default() }, BackgroundColor(c.color().with_alpha(0.45)), BorderColor::all(c.color())));
                                        i.spawn(text(&fonts, c.name(), 11.0, c.color()));
                                    });
                                }
                            });
                    });
                    });
                    row.spawn((
                        Node {
                            flex_grow: 1.0,
                            flex_direction: FlexDirection::Column,
                            row_gap: Val::Px(6.0),
                            padding: UiRect::left(Val::Px(14.0)),
                            border: UiRect::left(Val::Px(1.0)),
                            ..default()
                        },
                        BorderColor::all(DIM),
                    ))
                    .with_children(|r| {
                        r.spawn((InfoHead, text(&fonts, "", 14.0, DIM)));
                        r.spawn((InfoTitle, text(&fonts, "", 22.0, BRIGHT)));
                        r.spawn((InfoBody, text(&fonts, "", 16.0, GREEN)));
                        r.spawn((InfoHow, text(&fonts, "", 14.0, DIM)));
                    });
                });
                spawn_zoom(s, &fonts);
                s.spawn(text(&fonts, "ЛКМ по клетке: крупно    ЛКМ ещё раз или «Назад»: к таблице    Esc: закрыть", 13.0, DIM));
            });
        });
    });
}

/// Крупный вид: слева большая клетка, справа свойства, атом и описание.
fn spawn_zoom(s: &mut ChildSpawnerCommands, fonts: &crate::style::Fonts) {
    s.spawn((
        ZoomRoot,
        RelativeCursorPosition::default(),
        Node { flex_grow: 1.0, column_gap: Val::Px(22.0), min_height: Val::Px(0.0), display: Display::None, ..default() },
    ))
    .with_children(|z| {
        z.spawn((
            ZoomCell,
            Node {
                width: Val::Px(250.0),
                height: Val::Px(290.0),
                border: UiRect::all(Val::Px(3.0)),
                padding: UiRect::all(Val::Px(12.0)),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::SpaceBetween,
                flex_shrink: 0.0,
                ..default()
            },
            BorderColor::all(BRIGHT),
            BackgroundColor(GREEN.with_alpha(0.08)),
        ))
        .with_children(|c| {
            c.spawn(Node { justify_content: JustifyContent::SpaceBetween, ..default() }).with_children(|t| {
                t.spawn((ZoomText(0), text(fonts, "", 26.0, BRIGHT)));
                t.spawn((ZoomText(1), text(fonts, "", 15.0, GREEN)));
            });
            c.spawn(Node { justify_content: JustifyContent::Center, ..default() }).with_children(|m| {
                m.spawn((ZoomText(2), text(fonts, "", 96.0, BRIGHT)));
            });
            c.spawn(Node { flex_direction: FlexDirection::Column, align_items: AlignItems::Center, ..default() }).with_children(|m| {
                m.spawn((ZoomText(3), text(fonts, "", 22.0, BRIGHT)));
                m.spawn((ZoomText(4), text(fonts, "", 12.0, DIM)));
            });
        });
        z.spawn(Node { flex_grow: 1.0, flex_direction: FlexDirection::Column, row_gap: Val::Px(10.0), min_width: Val::Px(0.0), ..default() }).with_children(|r| {
            r.spawn(Node { column_gap: Val::Px(18.0), ..default() }).with_children(|top| {
                top.spawn((ZoomText(5), text(fonts, "", 15.0, GREEN)));
                top.spawn((
                    ZoomAtom,
                    Node { width: Val::Px(170.0), height: Val::Px(170.0), flex_shrink: 0.0, ..default() },
                ));
            });
            r.spawn((ZoomText(6), text(fonts, "", 15.0, GREEN)));
        });
    });
}

/// Мышь: клетки и «Назад».
#[allow(clippy::too_many_arguments)]
fn window_input(
    mouse: Res<ButtonInput<MouseButton>>,
    time: Res<Time>,
    mut books: ResMut<Books>,
    mut t: ResMut<Larbador>,
    cells: Query<(&TableCell, &RelativeCursorPosition)>,
    close: Query<&RelativeCursorPosition, With<TableClose>>,
    zoom: Query<&RelativeCursorPosition, With<ZoomRoot>>,
    mut was_open: Local<bool>,
) {
    let opened = books.table && !*was_open;
    if opened {
        // Окно открыто заново: к таблице (кроме `/larbador zoom` в этом же кадре).
        if t.zoom != Some(time.elapsed_secs()) {
            t.typed_from = time.elapsed_secs();
            t.zoom = None;
        }
    }
    *was_open = books.table;
    // Клик, которым окно открыли (кнопка «ТАБЛИЦА» Облучателя), по клеткам не проходит.
    if opened {
        return;
    }
    if !books.table || !mouse.just_pressed(MouseButton::Left) {
        return;
    }
    let now = time.elapsed_secs();
    if close.iter().any(|c| c.cursor_over()) {
        // Из крупного вида «Назад» ведёт к таблице, из таблицы — закрывает окно.
        if t.zoom.take().is_none() {
            books.table = false;
            // Открыта из Облучателя — обратно в его терминал.
            books.irr = books.table_from_irr.take();
        }
        return;
    }
    if t.zoom.is_some() {
        if zoom.iter().any(|z| z.cursor_over()) {
            t.zoom = None;
        }
        return;
    }
    if let Some((c, _)) = cells.iter().find(|(_, r)| r.cursor_over()) {
        t.selected = c.0;
        t.typed_from = now;
        t.zoom = Some(now);
    }
}

/// Одна клетка: номер, символ, имя. Закрытая — номер и «?».
fn cell(p: &mut ChildSpawnerCommands, fonts: &crate::style::Fonts, e: &Element, found: bool, sel: bool, hover: bool) {
    // Цвет клетки — разряд элемента (металлы, неметаллы...), закрытая — бледнее.
    let cat = e.category().color();
    let border = match (found, sel || hover) {
        (_, true) => Color::WHITE,
        (true, false) => cat,
        (false, false) => cat.with_alpha(0.35),
    };
    let bg = if sel {
        cat.with_alpha(0.45)
    } else if found {
        cat.with_alpha(0.22)
    } else if hover {
        cat.with_alpha(0.14)
    } else {
        cat.with_alpha(0.06)
    };
    p.spawn((
        TableCell(e.n),
        RelativeCursorPosition::default(),
        Node {
            width: Val::Px(CELL_W),
            height: Val::Px(CELL_H),
            border: UiRect::all(Val::Px(if sel { 2.0 } else { 1.0 })),
            padding: UiRect::axes(Val::Px(4.0), Val::Px(2.0)),
            flex_direction: FlexDirection::Column,
            justify_content: JustifyContent::SpaceBetween,
            flex_shrink: 0.0,
            ..default()
        },
        BorderColor::all(border),
        BackgroundColor(bg),
    ))
    .with_children(|c| {
        c.spawn(text(fonts, &e.n.to_string(), 11.0, if found { Color::WHITE } else { cat.with_alpha(0.6) }));
        c.spawn(Node { justify_content: JustifyContent::Center, ..default() }).with_children(|m| {
            m.spawn(text(fonts, if found { &e.sym } else { "?" }, 22.0, if found { Color::WHITE } else { cat.with_alpha(0.5) }));
        });
        c.spawn(Node { justify_content: JustifyContent::Center, overflow: Overflow::clip(), ..default() }).with_children(|m| {
            let size = if e.name.chars().count() > 9 { 7.5 } else { 9.0 };
            m.spawn(text(fonts, if found { &e.name } else { "" }, size, cat));
        });
    });
}

/// Окно: видимость, сетка клеток (пересобирается при изменениях), описание с печатью по буквам.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn draw_window(
    mut commands: Commands,
    time: Res<Time>,
    books: Res<Books>,
    ui: Res<InventoryUi>,
    t: Res<Larbador>,
    fonts: Res<crate::style::Fonts>,
    mut root: Query<&mut Node, With<TableRoot>>,
    grid: Query<Entity, With<TableGrid>>,
    cells: Query<(&TableCell, &RelativeCursorPosition)>,
    mut parts: Query<(&mut Text, Has<TableCount>, Has<InfoHead>, Has<InfoTitle>, Has<InfoBody>), Or<(With<TableCount>, With<InfoHead>, With<InfoTitle>, With<InfoBody>, With<InfoHow>)>>,
    mut last: Local<Option<(u8, Option<u8>, usize)>>,
) {
    if ui.closing() {
        return;
    }
    let on = books.table && ui.open;
    for mut n in &mut root {
        let want = if on { Display::Flex } else { Display::None };
        if n.display != want {
            n.display = want;
        }
    }
    if !on {
        *last = None;
        return;
    }

    let hover = cells.iter().find(|(_, r)| r.cursor_over()).map(|(c, _)| c.0);
    let sig = (t.selected, hover, t.found.len());
    if last.as_ref() != Some(&sig)
        && let Ok(grid) = grid.single()
    {
        *last = Some(sig);
        commands.entity(grid).despawn_children();
        commands.entity(grid).with_children(|g| {
            let secrets = table().elements.iter().any(|e| e.secret() && t.found.contains(&e.n));
            // Периоды 1–4, затем (если открыты) отдельная строка тайных после зазора.
            let rows: Vec<u8> = (0..PERIODS).chain(secrets.then_some(5)).collect();
            for row in rows {
                let top = if row == 5 { GAP * 2.0 } else { 0.0 };
                g.spawn(Node { column_gap: Val::Px(GAP), align_items: AlignItems::Center, margin: UiRect::top(Val::Px(top)), ..default() }).with_children(|r| {
                    let label = if row < PERIODS { (row + 1).to_string() } else { "*".into() };
                    r.spawn(Node { width: Val::Px(PERIOD_W), justify_content: JustifyContent::Center, ..default() }).with_children(|c| {
                        c.spawn(text(&fonts, &label, 12.0, DIM));
                    });
                    for col in 0..GROUPS {
                        let here = table().elements.iter().find(|e| e.spot() == (col, row) && (!e.secret() || t.found.contains(&e.n)));
                        match here {
                            Some(e) => cell(r, &fonts, e, t.found.contains(&e.n), e.n == t.selected, hover == Some(e.n)),
                            None => {
                                r.spawn(Node { width: Val::Px(CELL_W), height: Val::Px(CELL_H), flex_shrink: 0.0, ..default() });
                            }
                        }
                    }
                });
            }
        });
    }

    let e = element(t.selected);
    let found = e.is_some_and(|e| t.found.contains(&e.n));
    let now = time.elapsed_secs();
    let body = match e {
        Some(e) if found => {
            let shown = ((now - t.typed_from) * TYPE_SPEED).max(0.0) as usize;
            let mut s: String = e.text.chars().take(shown).collect();
            if ((now * 2.0) as u32).is_multiple_of(2) {
                s.push('█');
            }
            s
        }
        Some(_) => "Клетка пуста. Элемент ещё не получен.".into(),
        None => String::new(),
    };
    for (mut txt, count, head, title, info) in &mut parts {
        let want = match e {
            _ if count => format!("ОТКРЫТО {} / {CELLS}", t.filled()),
            Some(e) if head => {
                let (g, p) = e.spot();
                let place = if e.secret() { "ВНЕ ТАБЛИЦЫ".to_string() } else { format!("ПЕРИОД {}, ГРУППА {}", p + 1, g + 1) };
                format!("КЛЕТКА {} · {place} · {} · {}", e.n, e.category().name().to_uppercase(), family(e))
            }
            Some(e) if title => if found { format!("{}  {}", e.sym, e.name) } else { "???".into() },
            Some(_) if info => body.clone(),
            Some(e) => format!("КАК ПОЛУЧИТЬ: {}", e.how),
            None => String::new(),
        };
        if txt.0 != want {
            txt.0 = want;
        }
    }
}

/// Крупный вид: показать/спрятать, заполнить, крутить электроны.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn draw_zoom(
    mut commands: Commands,
    time: Res<Time>,
    books: Res<Books>,
    t: Res<Larbador>,
    mut rows: Query<&mut Node, (With<TableRow>, Without<ZoomRoot>)>,
    mut zooms: Query<&mut Node, (With<ZoomRoot>, Without<TableRow>)>,
    mut texts: Query<(&ZoomText, &mut Text, &mut TextColor)>,
    mut cell: Query<(&mut BorderColor, &mut BackgroundColor), With<ZoomCell>>,
    atom: Query<Entity, With<ZoomAtom>>,
    mut electrons: Query<(&Electron, &mut Node), (Without<TableRow>, Without<ZoomRoot>)>,
    mut built: Local<Option<u8>>,
) {
    let on = books.table && t.zoom.is_some();
    for mut n in &mut rows {
        let want = if on { Display::None } else { Display::Flex };
        if n.display != want {
            n.display = want;
        }
    }
    for mut n in &mut zooms {
        let want = if on { Display::Flex } else { Display::None };
        if n.display != want {
            n.display = want;
        }
    }
    if !on {
        *built = None;
        return;
    }
    let Some(e) = element(t.selected) else { return };
    let found = t.found.contains(&e.n);
    let now = time.elapsed_secs();
    let since = now - t.zoom.unwrap_or(now);
    let [r, g, b] = color(e.n);
    let tint = Color::srgb(r, g, b);
    let p = props(e);
    if *built != Some(e.n) {
        *built = Some(e.n);
        // Атом: орбиты-кольца и электроны (позиции крутит этот же system ниже).
        if let Ok(a) = atom.single() {
            commands.entity(a).despawn_children();
            commands.entity(a).with_children(|a| {
                a.spawn((
                    Node { position_type: PositionType::Absolute, left: Val::Px(73.0), top: Val::Px(73.0), width: Val::Px(24.0), height: Val::Px(24.0), border_radius: BorderRadius::MAX, ..default() },
                    BackgroundColor(if found { tint } else { DIM }),
                ));
                for (k, cnt) in p.shells.iter().enumerate() {
                    let rad = 26.0 + k as f32 * 18.0;
                    a.spawn((
                        Node {
                            position_type: PositionType::Absolute,
                            left: Val::Px(85.0 - rad),
                            top: Val::Px(85.0 - rad),
                            width: Val::Px(rad * 2.0),
                            height: Val::Px(rad * 2.0),
                            border: UiRect::all(Val::Px(1.0)),
                            border_radius: BorderRadius::MAX,
                            ..default()
                        },
                        BorderColor::all(FAINT),
                    ));
                    for j in 0..*cnt {
                        a.spawn((
                            Electron(k as u8, j, *cnt),
                            Node { position_type: PositionType::Absolute, width: Val::Px(6.0), height: Val::Px(6.0), border_radius: BorderRadius::MAX, ..default() },
                            BackgroundColor(if found { BRIGHT } else { DIM }),
                        ));
                    }
                }
            });
        }
    }
    // Электроны: внутренние оболочки быстрее; закрытая клетка — стоят.
    for (el, mut n) in &mut electrons {
        let rad = 26.0 + el.0 as f32 * 18.0;
        let speed = if found { 1.6 / (1.0 + el.0 as f32 * 0.6) } else { 0.0 };
        let a = el.1 as f32 / el.2 as f32 * std::f32::consts::TAU + now * speed * if el.0 % 2 == 0 { 1.0 } else { -1.0 };
        n.left = Val::Px(85.0 + a.cos() * rad - 3.0);
        n.top = Val::Px(85.0 + a.sin() * rad - 3.0);
    }
    for (mut bc, mut bg) in &mut cell {
        // Рамка вспыхивает при открытии и потом мягко дышит.
        let flash = (1.0 - since * 2.5).max(0.0);
        let breathe = 0.5 + 0.5 * (now * 2.0).sin();
        let c = if found { tint.mix(&Color::WHITE, flash * 0.6) } else { DIM };
        *bc = BorderColor::all(c);
        bg.0 = if found { tint.with_alpha(0.06 + 0.05 * breathe + flash * 0.2) } else { Color::NONE };
    }
    let shown = ((now - t.typed_from) * TYPE_SPEED).max(0.0) as usize;
    let shells = p.shells.iter().map(|k| k.to_string()).collect::<Vec<_>>().join("-");
    for (z, mut txt, mut col) in &mut texts {
        let (want, c) = match z.0 {
            0 => (e.n.to_string(), if found { tint } else { DIM }),
            1 => (if found { format!("{:.2}", p.mass) } else { "?".into() }, GREEN),
            2 => (if found { e.sym.clone() } else { "?".into() }, if found { tint } else { DIM }),
            3 => (if found { e.name.clone() } else { "???".into() }, BRIGHT),
            4 => (family(e).to_string(), DIM),
            5 if found => (
                format!(
                    "ПРОТОНОВ: {}\nЭЛЕКТРОНОВ: {}\nОБОЛОЧКИ: {shells}\nМАССА: {:.2} а.е.м.\nПЛОТНОСТЬ: {:.1} г/см³\nПЛАВИТСЯ: {} °C\nСОСТОЯНИЕ: {}\nРЕДКОСТЬ: {}",
                    p.protons,
                    p.protons,
                    p.mass,
                    p.density,
                    p.melt,
                    p.state,
                    rarity(e.n)
                ),
                GREEN,
            ),
            5 => (format!("ПРОТОНОВ: {}\nОСТАЛЬНОЕ: ???\n\nКАК ПОЛУЧИТЬ:\n{}", p.protons, e.how), DIM),
            _ if found => {
                let mut s: String = e.text.chars().take(shown).collect();
                if ((now * 2.0) as u32).is_multiple_of(2) {
                    s.push('█');
                }
                (s, GREEN)
            }
            _ => ("Клетка пуста. Элемент ещё не получен.".into(), DIM),
        };
        if txt.0 != want {
            txt.0 = want;
        }
        if col.0 != c {
            col.0 = c;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camp::ore::Mineral;

    #[test]
    fn spots_are_unique_like_mendeleev() {
        let mut seen = HashSet::new();
        for e in &table().elements {
            let (g, p) = e.spot();
            assert!(g < GROUPS, "{}", e.name);
            assert!(seen.insert((g, p)), "{} на занятом месте", e.name);
        }
        assert_eq!(element(1).unwrap().spot(), (0, 0));
        assert_eq!(element(2).unwrap().spot(), (GROUPS - 1, 0));
        assert_eq!(element(2).unwrap().category(), Category::Inert);
    }

    #[test]
    fn close_up_props_are_sane() {
        for e in &table().elements {
            let p = props(e);
            assert_eq!(p.shells.iter().map(|k| *k as u32).sum::<u32>(), e.n as u32, "{}", e.name);
            assert!(p.mass > e.n as f32 && p.density > 0.0, "{}", e.name);
        }
        // Масса растёт с номером в одной колонке.
        let a = props(element(1).unwrap()).mass;
        let b = props(element(7).unwrap()).mass;
        assert!(b > a);
    }

    #[test]
    fn table_data_is_valid() {
        let t = parse(include_str!("../assets/config/larbador.ron")).unwrap();
        assert_eq!(t.families.len(), COLS as usize);
        let regular: Vec<_> = t.elements.iter().filter(|e| !e.secret()).collect();
        assert_eq!(regular.len(), CELLS as usize);
        let mut ns: Vec<u8> = regular.iter().map(|e| e.n).collect();
        ns.sort();
        assert_eq!(ns, (1..=CELLS).collect::<Vec<_>>());
        let syms: std::collections::HashSet<_> = t.elements.iter().map(|e| e.sym.as_str()).collect();
        assert_eq!(syms.len(), t.elements.len(), "символы не повторяются");
        let names: std::collections::HashSet<_> = t.elements.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names.len(), t.elements.len(), "имена не повторяются");
        for e in &t.elements {
            assert!(!e.text.is_empty() && !e.how.is_empty(), "{}", e.name);
            assert!((e.family as usize) < t.families.len(), "{}", e.name);
            if !e.secret() {
                assert_eq!(e.family, e.cell().0, "{}: семейство = колонка", e.name);
            }
            assert_eq!(e.secret(), e.get == Get::Secret, "{}", e.name);
            if let Get::Ore(id) = &e.get {
                assert!(Mineral::ALL.iter().any(|m| m.id() == id), "{}: нет минерала {id}", e.name);
            }
        }
        for want in ["Orchid", "Manticvarium", "Solbin", "Talagmitium"] {
            assert!(names.contains(want), "{want} из промпта пользователя");
        }
        assert!(syms.contains("Lm") && syms.contains("Pn"));
    }

    #[test]
    fn mineral_opens_its_element_with_notice() {
        let mut t = Larbador::default();
        let mut pda = Pda::default();
        let mut seen = Discovered::default();
        t.check(&seen, &mut pda);
        assert!(t.found.is_empty());
        seen.0.insert(Item::Ore(Mineral::Sulfur));
        t.check(&seen, &mut pda);
        assert!(t.found.contains(&3));
        assert_eq!(pda.queued(), 1);
        assert!(!t.open(3, &mut pda), "второй раз не открывается");
        assert_eq!(pda.queued(), 1);
    }

    #[test]
    fn old_save_opens_quietly_and_secrets_dont_count() {
        let mut t = Larbador { quiet: true, ..default() };
        let mut pda = Pda::default();
        let mut seen = Discovered::default();
        seen.0.insert(Item::Ore(Mineral::Opal));
        t.check(&seen, &mut pda);
        assert!(t.found.contains(&6));
        assert_eq!(pda.queued(), 0);
        t.open(25, &mut pda);
        assert_eq!(t.filled(), 1);
        for n in 1..=CELLS {
            t.open(n, &mut pda);
        }
        assert!(t.complete());
    }
}

/// Листать и приближать таблицу: колесо — масштаб к точке под курсором, ЛКМ с протяжкой —
/// сдвиг, средняя кнопка — вернуть как было. Таблица не уезжает из окна целиком.
#[allow(clippy::type_complexity)]
fn pan_zoom(
    mouse: Res<ButtonInput<MouseButton>>,
    mut wheel: MessageReader<bevy::input::mouse::MouseWheel>,
    windows: Query<&Window>,
    view: Query<(&RelativeCursorPosition, &ComputedNode, &InheritedVisibility), With<TableView>>,
    mut pan: Query<&mut UiTransform, With<TablePan>>,
    mut drag: Local<Option<Vec2>>,
) {
    let mut steps = 0.0;
    for ev in wheel.read() {
        steps += match ev.unit {
            bevy::input::mouse::MouseScrollUnit::Line => ev.y,
            bevy::input::mouse::MouseScrollUnit::Pixel => ev.y / 40.0,
        };
    }
    let (Ok((cur, node, vis)), Ok(mut tf)) = (view.single(), pan.single_mut()) else { return };
    if !vis.get() || node.size().x <= 0.0 {
        *drag = None;
        return;
    }
    let size = node.size() * node.inverse_scale_factor();
    let over = cur.cursor_over();
    let mut s = tf.scale.x.max(0.01);
    let mut t = match tf.translation {
        Val2 { x: Val::Px(x), y: Val::Px(y) } => Vec2::new(x, y),
        _ => Vec2::ZERO,
    };
    if over && mouse.just_pressed(MouseButton::Middle) {
        s = 1.0;
        t = Vec2::ZERO;
    }
    if over && steps != 0.0 {
        // Точка под курсором остаётся на месте (от середины окна, в пикселях интерфейса).
        let d = cur.normalized.unwrap_or_default() * size;
        let s2 = (s * 1.15f32.powf(steps)).clamp(ZOOM_MIN, ZOOM_MAX);
        t = d - (s2 / s) * (d - t);
        s = s2;
    }
    let pos = windows.single().ok().and_then(|w| w.cursor_position());
    if mouse.just_pressed(MouseButton::Left) && over {
        *drag = pos;
    }
    if !mouse.pressed(MouseButton::Left) {
        *drag = None;
    }
    if let (Some(from), Some(now)) = (*drag, pos) {
        t += now - from;
        *drag = Some(now);
    }
    // Хотя бы четверть таблицы остаётся в окне.
    let lim = size * (s * 0.5 + 0.25);
    t = t.clamp(-lim, lim);
    let want = UiTransform { translation: Val2::px(t.x, t.y), scale: Vec2::splat(s), ..*tf };
    if *tf != want {
        *tf = want;
    }
}
