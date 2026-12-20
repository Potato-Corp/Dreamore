//! Наковальня (этап 8, промпт — docs/archive/STAGE8.md): имя предмета, улучшение удочек и инструментов.
//!
//! Окно — часть инвентаря (клетки `ANVIL..`, см. `inventory::ui`), справа от него кнопки: карандаш,
//! удочка, кирка раскрываются вправо, книги — под замком (заклятия будут потом).
//! Правила ковки — чистая функция `forge`; результат лежит в третьей клетке, материалы тратятся,
//! только когда его забирают. Окно закрыли — вещи возвращаются в инвентарь (`give_back`).
//! Проверка: `/place anvil`, потом `/anvil name|rod|tool|close`.

use crate::chat::ChatCommand;
use crate::icon_atlas::IconAtlas;
use crate::inventory::mods::{BLADE, HANDLE, HOOK, INSERT, Label, Material, NAME_MAX, SHAFT};
use crate::inventory::skin::{CellLook, Skin};
use crate::inventory::ui::{ItemIcons, SideButton, SlotView, plate_img};
use crate::inventory::{ANVIL_OUT, ChestView, DropItem, Inventory, InventoryUi, Item, Notice, Stack};
use crate::ui_skin::UiSound;
use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::prelude::*;
use bevy::ui::RelativeCursorPosition;

/// Что выбрано кнопками справа. У удочки и инструмента внутри — выбранная часть.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Mode {
    #[default]
    Idle,
    Rename,
    Rod(Option<usize>),
    Tool(Option<usize>),
    /// Починка материалом лезвия (у удочки — ствола).
    Repair,
}

#[derive(Resource, Default)]
pub struct Anvil {
    pub mode: Mode,
    name: String,
    /// Для какого предмета заполнено поле имени.
    named: Option<Stack>,
    /// Снять фокус с поля в начале следующего кадра (чтобы Esc и Enter не дошли до игры).
    blur: bool,
}

/// Сколько материала уходит на часть.
pub fn cost(mode: Mode) -> u32 {
    match mode {
        Mode::Tool(Some(BLADE)) | Mode::Rod(Some(SHAFT)) => 3,
        Mode::Tool(_) => 2,
        Mode::Rod(Some(INSERT)) => 2,
        _ => 1,
    }
}

/// Какой уровень даёт материал во второй клетке; `None` — сюда не подходит.
/// Панцирь улитки — только рукоять и вставки (не лезвие, крюк или ствол).
fn level_of(mode: Mode, item: Item) -> Option<u8> {
    let m = || Material::from_item(item);
    match mode {
        Mode::Tool(Some(BLADE)) => m().filter(|m| m.blade_ok()).map(Material::level),
        Mode::Tool(Some(_)) => m().map(Material::level),
        // Железный и золотой крюк делаются из слитка, выше золота крюк — сам камень (Update 6.1, этап 5).
        Mode::Rod(Some(HOOK)) => match item {
            Item::IronHook => Some(Material::Iron.level()),
            Item::GoldHook => Some(Material::Gold.level()),
            _ => m().filter(|m| above_gold(*m)).map(Material::level),
        },
        Mode::Rod(Some(SHAFT)) => m().filter(|m| matches!(m, Material::Wood | Material::Iron | Material::Gold) || above_gold(*m)).map(Material::level),
        Mode::Rod(Some(_)) => m().filter(|m| m.rank() >= Material::Iron.rank()).map(Material::level),
        _ => None,
    }
}

/// За столько штук материала сломанный предмет чинится целиком.
const REPAIR_FULL: u16 = 3;

/// Чем чинят предмет; `None` — у него нет прочности.
pub fn repair_item(st: &Stack) -> Option<Item> {
    st.max_wear()?;
    Some(match st.item {
        // Посох держится на золотом навершии.
        Item::EarthStaff => Item::GoldIngot,
        Item::FishingRod => Material::of(st.mods.parts[SHAFT]).item(),
        _ => Material::of(st.mods.parts[BLADE]).item(),
    })
}

fn repair(a: Option<Stack>, b: Option<Stack>) -> Result<(Stack, u32), String> {
    let Some((mut st, need, max)) = a.and_then(|s| Some((s, repair_item(&s)?, s.max_wear()?))) else {
        return Err("Положи инструмент в первую ячейку".into());
    };
    if st.wear == 0 {
        return Err("Предмет и так целый".into());
    }
    let step = max.div_ceil(REPAIR_FULL);
    let Some(b) = b else {
        return Err(format!("Во вторую ячейку: {}, {} шт.", need.name(), st.wear.div_ceil(step)));
    };
    if !b.item.fits(need) {
        return Err(format!("Чинится материалом: {}", need.name()));
    }
    let used = u32::from(st.wear.div_ceil(step)).min(b.count);
    st.wear = st.wear.saturating_sub((u32::from(step) * used).min(u32::from(max)) as u16);
    Ok((st, used))
}

/// Что выйдет: готовый предмет и сколько материала уйдёт, или подсказка, чего не хватает.
pub fn forge(mode: Mode, name: &str, a: Option<Stack>, b: Option<Stack>) -> Result<(Stack, u32), String> {
    let hint = |s: &str| Err(s.to_string());
    let part = match mode {
        Mode::Idle => return hint("Выбери справа, что делать"),
        Mode::Rename => {
            let Some(mut st) = a else {
                return hint("Положи предмет в первую ячейку");
            };
            let mut want = Label::new(name);
            if want.is_some_and(|l| l.as_str() == st.plain_name()) {
                want = None;
            }
            if want == st.mods.name {
                return hint("Впиши новое имя справа");
            }
            st.mods.name = want;
            return Ok((st, 0));
        }
        Mode::Repair => return repair(a, b),
        Mode::Rod(p) | Mode::Tool(p) => p,
    };
    let rod = matches!(mode, Mode::Rod(_));
    let Some(part) = part else {
        return hint("Выбери часть справа");
    };
    let fits = |s: &Stack| if rod { s.item == Item::FishingRod } else { s.item.upgradable() };
    let Some(mut st) = a.filter(fits) else {
        return hint(if rod { "Положи удочку в первую ячейку" } else { "Положи инструмент в первую ячейку" });
    };
    let have = st.mods.parts[part];
    let blade = !rod && part == BLADE;
    let top = Material::BLADES.len() as u8 - 1;
    if blade && have >= top {
        return hint("Лучше уже не бывает");
    }
    let next = Material::of(have + 1);
    let Some(b) = b else {
        return match (rod, part) {
            (true, HOOK) => hint("Во вторую ячейку — крюк из слитка или камень выше золота"),
            (true, SHAFT) => hint("Во вторую ячейку — железо, золото или камень выше, 3 шт."),
            (true, _) => hint("Во вторую ячейку — слиток, камень или панцирь улитки, 2 шт."),
            _ if blade => Err(format!("Во вторую ячейку: {}, 3 шт.", next.item().name())),
            _ => hint("Во вторую ячейку — материал, 2 шт."),
        };
    };
    let Some(level) = level_of(mode, b.item) else {
        return hint("Этот материал сюда не подходит");
    };
    // Сравнение по силе, а не по номеру: панцирь (номер 10) слабее золота.
    if Material::of(level).rank() <= Material::of(have).rank() {
        return hint("Это не лучше того, что стоит");
    }
    if blade && level > have + 1 {
        return Err(format!("Только на 1 уровень: сначала {}", next.item().name()));
    }
    let need = cost(mode);
    if b.count < need {
        return Err(format!("Нужно {need} шт., есть {}", b.count));
    }
    st.mods.parts[part] = level;
    Ok((st, need))
}

/// Камни выше золота (пирит … пейнит): годятся на крюк и ствол удочки.
fn above_gold(m: Material) -> bool {
    m.blade_ok() && m.rank() > Material::Gold.rank()
}

/// Следующий материал части: у лезвия — ровно следующая ступень, у остальных — что сильнее стоящего.
fn next_material(mode: Mode, have: u8) -> Option<Material> {
    let rank = Material::of(have).rank();
    Material::BLADES.into_iter().find(|m| {
        m.rank() > rank
            && match mode {
                Mode::Rod(Some(HOOK | SHAFT)) => matches!(m, Material::Iron | Material::Gold) || above_gold(*m),
                Mode::Rod(Some(_)) => m.rank() >= Material::Iron.rank(),
                _ => true,
            }
    })
}

/// Что изменится от ковки и чего не хватает: строки под клетками. `own` — сколько такого предмета
/// у игрока всего (вместе со второй клеткой).
pub fn details(mode: Mode, a: Option<Stack>, b: Option<Stack>, own: impl Fn(Item) -> u32) -> String {
    let Some(st) = a else { return String::new() };
    let fits = match mode {
        Mode::Repair => repair_item(&st).is_some(),
        Mode::Tool(Some(_)) => st.item.upgradable(),
        Mode::Rod(Some(_)) => st.item == Item::FishingRod,
        _ => false,
    };
    if !fits {
        return String::new();
    }
    if mode == Mode::Repair {
        let (Some(need), Some(max)) = (repair_item(&st), st.max_wear()) else { return String::new() };
        let left = max - st.wear;
        let after = repair(a, b).map_or(max, |(s, _)| max - s.wear);
        let count = st.wear.div_ceil(max.div_ceil(REPAIR_FULL));
        return if st.wear == 0 { format!("Прочность: {left} / {max}") } else { format!("Прочность: {left} → {after} из {max}\n{}: есть {}, нужно {count}", need.name(), own(need)) };
    }
    let (Mode::Tool(Some(part)) | Mode::Rod(Some(part))) = mode else { return String::new() };
    // Что лежит во второй клетке и годится, иначе следующая ступень.
    let laid = b.and_then(|b| level_of(mode, b.item)).map(Material::of);
    let next = forge(mode, "", a, b).ok().and(laid).or_else(|| next_material(mode, st.mods.parts[part]));
    let Some(next) = next else { return "Лучше уже не бывает".into() };
    let mut to = st;
    to.mods.parts[part] = next.level();
    let pct = |k: f32| ((k - 1.0) * 100.0).round() as i32;
    let (m, n) = (st.mods, to.mods);
    let wear = || format!("прочность {} → {}", st.max_wear().unwrap_or(0), to.max_wear().unwrap_or(0));
    let stats = match mode {
        Mode::Tool(Some(BLADE)) => {
            let perk = match next {
                Material::Benitoite => "\nОсобое: 20% шанс лишней добычи",
                Material::Painite => "\nОсобое: 30% шанс лишней добычи, 25% ударов не тупят",
                _ => "",
            };
            format!("Удар x{:.2} → x{:.2}, удача {:.0}% → {:.0}%, {}{perk}", m.damage(), n.damage(), m.luck() * 100.0, n.luck() * 100.0, wear())
        }
        Mode::Tool(_) => format!("Сила удара +{}% → +{}%", pct(m.grip()), pct(n.grip())),
        Mode::Rod(Some(HOOK)) => format!("Зелёная зона +{}% → +{}%, клюёт быстрее на {}% → {}%", pct(m.zone()), pct(n.zone()), -pct(m.wait()), -pct(n.wait())),
        Mode::Rod(Some(SHAFT)) if n.reel() > m.reel() => format!("Подмотка +{}% → +{}%, {}", pct(m.reel()), pct(n.reel()), wear()),
        Mode::Rod(Some(SHAFT)) => format!("Рыба до {} → {} кг, {}", m.max_kg(), n.max_kg(), wear()),
        _ => format!("Удача +{}% → +{}%, контроль +{}% → +{}%", pct(m.rod_luck()), pct(n.rod_luck()), -pct(m.control()), -pct(n.control())),
    };
    let item = match (mode, next) {
        (Mode::Rod(Some(HOOK)), Material::Iron) => Item::IronHook,
        (Mode::Rod(Some(HOOK)), Material::Gold) => Item::GoldHook,
        _ => next.item(),
    };
    let (have, need) = (own(item), cost(mode));
    let place = if have < need { format!("\nГде искать: {}", next.found_at()) } else { String::new() };
    format!("{stats}\n{}: есть {have}, нужно {need}{place}", item.name())
}

/// Строки статов для карточки предмета.
pub fn stats_text(s: &Stack) -> String {
    let m = s.mods;
    let pct = |k: f32| ((k - 1.0) * 100.0).round() as i32;
    let mat = |p: usize| Material::of(m.parts[p]);
    if s.item.upgradable() {
        let perk = match (m.bounty(), m.spare()) {
            (0.0, _) => String::new(),
            (b, 0.0) => format!("\nОсобое: {:.0}% шанс лишней добычи", b * 100.0),
            (b, s) => format!("\nОсобое: {:.0}% шанс лишней добычи, {:.0}% ударов не тупят", b * 100.0, s * 100.0),
        };
        format!(
            "Лезвие: {} (удар x{:.2}, удача {}%)\nРукоять: {} (сила +{}%){perk}",
            mat(BLADE).item().name(),
            m.damage(),
            (m.luck() * 100.0).round() as i32,
            mat(HANDLE).item().name(),
            pct(m.grip()),
        )
    } else if s.item == Item::FishingRod {
        let hook = match mat(HOOK) {
            Material::Wood => "простой",
            Material::Iron => "железный",
            Material::Gold => "золотой",
            other => other.item().name(),
        };
        let reel = if m.reel() > 1.0 { format!(", подмотка +{}%", pct(m.reel())) } else { String::new() };
        let insert = if m.parts[INSERT] == 0 { "нет" } else { mat(INSERT).item().name() };
        format!(
            "Крюк: {hook} (зона +{}%, клюёт на {}% быстрее)\nСтвол: {} (до {} кг{reel})\nВставки: {insert} (удача +{}%, контроль +{}%)",
            pct(m.zone()),
            -pct(m.wait()),
            mat(SHAFT).item().name(),
            m.max_kg(),
            pct(m.rod_luck()),
            -pct(m.control()),
        )
    } else {
        crate::qol::fuel::tooltip(s.item).unwrap_or_default()
    }
}

// ---------- Окно ----------

#[derive(Component, Clone, Copy, PartialEq, Eq)]
#[require(crate::cursor::Clickable)]
pub enum Button {
    Rename,
    Rod,
    Tool,
    Repair,
    Enchant,
    Disenchant,
    Hook,
    Shaft,
    Insert,
    Blade,
    Handle,
}

impl Button {
    fn label(self) -> &'static str {
        match self {
            Button::Rename => "Переименовать предмет",
            Button::Rod => "Улучшить удочку",
            Button::Tool => "Улучшить инструмент",
            Button::Repair => "Починить тем же материалом",
            Button::Enchant => "Заклятие: пока закрыто",
            Button::Disenchant => "Снять заклятие: пока закрыто",
            Button::Hook => "Крюк: время ловли, зелёная зона",
            Button::Shaft => "Ствол: прочность, вес рыбы",
            Button::Insert => "Вставки: удача, контроль",
            Button::Blade => "Лезвие: урон, удача (+1 уровень)",
            Button::Handle => "Рукоять: сила",
        }
    }

    /// Режим по клику; `None` — под замком.
    fn mode(self, now: Mode) -> Option<Mode> {
        Some(match self {
            Button::Rename => Mode::Rename,
            Button::Rod => Mode::Rod(None),
            Button::Tool => Mode::Tool(None),
            Button::Repair => Mode::Repair,
            Button::Hook => Mode::Rod(Some(HOOK)),
            Button::Shaft => Mode::Rod(Some(SHAFT)),
            Button::Insert => Mode::Rod(Some(INSERT)),
            Button::Blade => Mode::Tool(Some(BLADE)),
            Button::Handle => Mode::Tool(Some(HANDLE)),
            Button::Enchant | Button::Disenchant => return None,
        })
        // Повторный клик по раскрытой кнопке её сворачивает.
        .map(|m| match (self, now) {
            (Button::Rename, Mode::Rename) | (Button::Rod, Mode::Rod(_)) | (Button::Tool, Mode::Tool(_)) | (Button::Repair, Mode::Repair) => Mode::Idle,
            _ => m,
        })
    }

    fn on(self, m: Mode) -> bool {
        match self {
            Button::Rename => m == Mode::Rename,
            Button::Rod => matches!(m, Mode::Rod(_)),
            Button::Tool => matches!(m, Mode::Tool(_)),
            Button::Repair => m == Mode::Repair,
            Button::Enchant | Button::Disenchant => false,
            _ => self.mode(Mode::Idle) == Some(m),
        }
    }
}

/// Часть окна с клетками наковальни и столбик кнопок: видны, пока она открыта.
#[derive(Component)]
pub(crate) struct AnvilPart;

#[derive(Component)]
pub(crate) struct Hint;

/// То, что раскрывается вправо от кнопки.
#[derive(Component)]
pub(crate) struct Drawer(Button);

#[derive(Component)]
#[require(crate::cursor::Clickable)]
pub(crate) struct NameField;

#[derive(Component)]
pub(crate) struct NameText;

/// Кнопки частей внутри раскрытой кнопки: что и чья иконка.
type Subs = &'static [(Button, &'static str)];

const BTN: f32 = 48.0;

fn button(p: &mut ChildSpawnerCommands, skin: &Skin, icon: Handle<Image>, b: Button) {
    let locked = matches!(b, Button::Enchant | Button::Disenchant);
    p.spawn((
        b,
        SideButton,
        RelativeCursorPosition::default(),
        Node {
            width: Val::Px(BTN),
            height: Val::Px(BTN),
            flex_shrink: 0.0,
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        ImageNode::new(skin.cell(CellLook::Normal)),
    ))
    .with_children(|c| {
        let k = if locked { 0.4 } else { 1.0 };
        c.spawn((
            Node { width: Val::Px(36.0), height: Val::Px(36.0), ..default() },
            ImageNode::new(icon).with_color(Color::srgb(k, k, k)),
        ));
    });
}

/// Столбик кнопок справа от окна (ребёнок окна инвентаря).
pub(crate) fn spawn_buttons(panel: &mut ChildSpawnerCommands, skin: &Skin, fonts: &crate::style::Fonts, icons: &ItemIcons, atlas: &IconAtlas) {
    let pic = |id: &str| atlas.by_id.get(id).cloned().unwrap_or_default();
    panel
        .spawn((
            AnvilPart,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Percent(100.0),
                top: Val::Px(16.0),
                margin: UiRect::left(Val::Px(8.0)),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(6.0),
                display: Display::None,
                ..default()
            },
            ZIndex(3),
        ))
        .with_children(|col| {
            let rows: [(Button, Handle<Image>, Subs); 6] = [
                (Button::Rename, pic("anvil_pencil"), &[]),
                (
                    Button::Rod,
                    icons.0[&Item::FishingRod].clone(),
                    &[(Button::Hook, "ironhook"), (Button::Shaft, "anvil_shaft"), (Button::Insert, "ironingot")],
                ),
                (
                    Button::Tool,
                    icons.0[&Item::Pickaxe].clone(),
                    &[(Button::Handle, "anvil_handle"), (Button::Blade, "anvil_blade")],
                ),
                (Button::Repair, icons.0[&Item::Hammer].clone(), &[]),
                (Button::Enchant, pic("anvil_book"), &[]),
                (Button::Disenchant, pic("anvil_nobook"), &[]),
            ];
            for (b, icon, subs) in rows {
                col.spawn(Node { align_items: AlignItems::Center, column_gap: Val::Px(6.0), ..default() }).with_children(|row| {
                    button(row, skin, icon, b);
                    row.spawn((
                        Drawer(b),
                        Node { column_gap: Val::Px(4.0), align_items: AlignItems::Center, display: Display::None, ..default() },
                    ))
                    .with_children(|d| {
                        for (sb, id) in subs {
                            button(d, skin, pic(id), *sb);
                        }
                        if b == Button::Rename {
                            d.spawn((
                                NameField,
                                SideButton,
                                RelativeCursorPosition::default(),
                                Node {
                                    width: Val::Px(250.0),
                                    height: Val::Px(40.0),
                                    padding: UiRect::axes(Val::Px(10.0), Val::Px(8.0)),
                                    border: UiRect::all(Val::Px(2.0)),
                                    align_items: AlignItems::Center,
                                    overflow: Overflow::clip(),
                                    ..default()
                                },
                                BackgroundColor(Color::srgb(0.06, 0.065, 0.08)),
                                BorderColor::all(Color::srgb(0.36, 0.38, 0.42)),
                            ))
                            .with_children(|f| {
                                f.spawn((NameText, Text::new(""), fonts.text(16.0), TextColor(Color::WHITE), TextLayout::no_wrap()));
                            });
                        }
                    });
                });
            }
        });
}

/// Ступень лестницы материалов.
#[derive(Component)]
pub(crate) struct Step(Material);

#[derive(Component)]
pub(crate) struct Ladder;

/// Что изменится и чего не хватает (`details`).
#[derive(Component)]
pub(crate) struct Details;

/// Подсказка под клетками, лестница материалов и подробности ковки.
pub(crate) fn spawn_hint(p: &mut ChildSpawnerCommands, skin: &Skin, fonts: &crate::style::Fonts, icons: &ItemIcons) {
    p.spawn((Ladder, Node { column_gap: Val::Px(4.0), margin: UiRect::top(Val::Px(8.0)), display: Display::None, ..default() })).with_children(|row| {
        for m in Material::BLADES {
            row.spawn((
                Step(m),
                Node { width: Val::Px(36.0), height: Val::Px(36.0), border: UiRect::all(Val::Px(2.0)), padding: UiRect::all(Val::Px(2.0)), ..default() },
                BackgroundColor(Color::srgba(0.05, 0.05, 0.07, 0.75)),
                BorderColor::all(Color::NONE),
            ))
            .with_child((Node { width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() }, ImageNode::new(icons.0[&m.item()].clone())));
        }
    });
    p.spawn(Node {
        padding: UiRect::axes(Val::Px(12.0), Val::Px(4.0)),
        margin: UiRect::top(Val::Px(8.0)),
        min_height: Val::Px(26.0),
        ..default()
    })
    .with_children(|b| {
        b.spawn(plate_img(skin.button.clone()));
        b.spawn((Hint, Text::new(""), fonts.text(16.0), TextColor(Color::WHITE)));
    });
    p.spawn((
        Details,
        Text::new(""),
        fonts.text(14.0),
        TextColor(Color::srgb(0.72, 0.92, 1.0)),
        TextLayout::justify(Justify::Center),
        Node { margin: UiRect::top(Val::Px(6.0)), max_width: Val::Px(520.0), display: Display::None, ..default() },
    ));
}

// ---------- Системы ----------

pub struct AnvilPlugin;

impl Plugin for AnvilPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Anvil>()
            .add_systems(PreUpdate, unfocus)
            .add_systems(Update, (typing, show, show_details, give_back, commands_in));
    }
}

fn unfocus(mut anvil: ResMut<Anvil>, mut ui: ResMut<InventoryUi>) {
    if anvil.blur {
        anvil.blur = false;
        ui.typing = false;
    }
}

/// Кнопки, поле имени и результат. Идёт сразу после `inventory::ui::panel_clicks`.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(crate) fn clicks(
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    mut anvil: ResMut<Anvil>,
    mut ui: ResMut<InventoryUi>,
    mut inv: ResMut<Inventory>,
    mut chest: ResMut<ChestView>,
    buttons: Query<(&Button, &RelativeCursorPosition)>,
    field: Query<&RelativeCursorPosition, With<NameField>>,
    slots: Query<(&SlotView, &RelativeCursorPosition)>,
    mut notice: ResMut<Notice>,
    mut sounds: MessageWriter<UiSound>,
    (mut vitals, rules): (ResMut<crate::hud::Vitals>, Res<crate::rules::Rules>),
) {
    if !ui.open || chest.anvil_open.is_none() {
        return;
    }
    // Поле имени заполняется именем предмета, который положили.
    if anvil.named != chest.anvil[0] {
        anvil.named = chest.anvil[0];
        anvil.name = chest.anvil[0].map(|s| s.name().chars().take(NAME_MAX).collect()).unwrap_or_default();
        // Действие ещё не выбрано: положили инструмент — сразу его лезвие, удочку — её крюк.
        if anvil.mode == Mode::Idle
            && let Some(s) = chest.anvil[0]
        {
            anvil.mode = match s.item {
                Item::FishingRod => Mode::Rod(Some(HOOK)),
                i if i.upgradable() => Mode::Tool(Some(BLADE)),
                _ if s.wear > 0 => Mode::Repair,
                _ => Mode::Idle,
            };
        }
    }
    if !mouse.just_pressed(MouseButton::Left) {
        return;
    }
    let on_field = anvil.mode == Mode::Rename && field.iter().any(|c| c.cursor_over());
    if on_field {
        ui.typing = true;
        anvil.blur = false;
        return;
    }
    anvil.blur = ui.typing;
    if let Some((b, _)) = buttons.iter().find(|(b, c)| c.cursor_over() && shown(**b, anvil.mode)) {
        sounds.write(UiSound("click"));
        match b.mode(anvil.mode) {
            Some(m) => {
                anvil.mode = m;
                if m == Mode::Rename {
                    ui.typing = true;
                    anvil.blur = false;
                }
            }
            None => notice.0 = Some("Заклятия появятся позже".into()),
        }
        return;
    }
    // Забрать результат: материалы тратятся только сейчас.
    let over = slots.iter().any(|(v, c)| v.panel && v.index == ANVIL_OUT && c.cursor_over());
    if !over {
        return;
    }
    let Ok((st, used)) = forge(anvil.mode, &anvil.name, chest.anvil[0], chest.anvil[1]) else {
        return;
    };
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    if ui.cursor.is_some() {
        return;
    }
    let hunger = if rules.creative() { 0.0 } else { crate::qol::anvil::cost(anvil.mode, &st) };
    if !crate::qol::anvil::afford(&vitals, hunger) {
        notice.0 = Some("Слишком голоден, чтобы ковать".into());
        return;
    }
    if shift {
        let mut probe = inv.copy();
        if probe.add_stack(st) > 0 {
            return;
        }
        inv.slots = probe.slots;
    } else {
        ui.cursor = Some(st);
    }
    if hunger > 0.0 {
        crate::qol::anvil::pay(&mut vitals, hunger);
    }
    if let Mode::Tool(Some(p)) | Mode::Rod(Some(p)) = anvil.mode {
        crate::level::earn(crate::level::forged(Material::of(st.mods.parts[p]).rank()));
    }
    chest.anvil[0] = None;
    if let Some(b) = chest.anvil[1].as_mut() {
        b.count -= used.min(b.count);
        if b.count == 0 {
            chest.anvil[1] = None;
        }
    }
    crate::sound::play_here(crate::sound::SfxId::AnvilWork);
}

/// Третья клетка — всегда то, что выйдет сейчас.
pub(crate) fn refresh(anvil: Res<Anvil>, mut chest: ResMut<ChestView>) {
    let want = match chest.anvil_open {
        Some(_) => forge(anvil.mode, &anvil.name, chest.anvil[0], chest.anvil[1]).ok().map(|r| r.0),
        None => None,
    };
    if chest.anvil[2] != want {
        chest.anvil[2] = want;
    }
}

/// Видна ли кнопка: части — только у раскрытой кнопки.
fn shown(b: Button, m: Mode) -> bool {
    match b {
        Button::Hook | Button::Shaft | Button::Insert => matches!(m, Mode::Rod(_)),
        Button::Blade | Button::Handle => matches!(m, Mode::Tool(_)),
        _ => true,
    }
}

/// Ввод имени. Enter и Esc — закончить.
fn typing(mut keys_in: MessageReader<KeyboardInput>, ui: Res<InventoryUi>, mut anvil: ResMut<Anvil>) {
    if !ui.typing || anvil.blur {
        keys_in.clear();
        return;
    }
    for ev in keys_in.read() {
        if ev.state != ButtonState::Pressed {
            continue;
        }
        match &ev.logical_key {
            Key::Enter | Key::Escape | Key::Tab => anvil.blur = true,
            Key::Backspace => {
                anvil.name.pop();
            }
            Key::Space => push(&mut anvil.name, " "),
            Key::Character(s) => push(&mut anvil.name, s),
            _ => {}
        }
    }
}

fn push(name: &mut String, s: &str) {
    for c in s.chars().filter(|c| !c.is_control()) {
        if name.chars().count() < NAME_MAX {
            name.push(c);
        }
    }
}

/// Видимость частей окна, подсветка кнопок, подсказка и поле имени.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn show(
    time: Res<Time>,
    anvil: Res<Anvil>,
    ui: Res<InventoryUi>,
    chest: Res<ChestView>,
    skin: Option<Res<Skin>>,
    mut nodes: Query<(&mut Node, Option<&Drawer>), Or<(With<AnvilPart>, With<Drawer>)>>,
    mut buttons: Query<(&Button, &RelativeCursorPosition, &mut ImageNode)>,
    mut hint: Query<(&mut Text, &mut TextColor), (With<Hint>, Without<NameText>)>,
    mut name: Query<&mut Text, (With<NameText>, Without<Hint>)>,
    mut field: Query<&mut BorderColor, With<NameField>>,
    (vitals, rules): (Res<crate::hud::Vitals>, Res<crate::rules::Rules>),
) {
    let Some(skin) = skin else {
        return;
    };
    if ui.closing() {
        return;
    }
    let open = chest.anvil_open.is_some();
    for (mut n, drawer) in &mut nodes {
        let on = drawer.map_or(open, |d| d.0.on(anvil.mode));
        let want = if on { Display::Flex } else { Display::None };
        if n.display != want {
            n.display = want;
        }
    }
    if !open || !ui.open {
        return;
    }
    let mut over = None;
    for (b, cur, mut img) in &mut buttons {
        let hover = cur.cursor_over() && shown(*b, anvil.mode);
        if hover {
            over = Some(*b);
        }
        let want = skin.cell(if b.on(anvil.mode) {
            CellLook::Selected
        } else if hover {
            CellLook::Hover
        } else {
            CellLook::Normal
        });
        if img.image != want {
            img.image = want;
        }
    }
    // Под мышью кнопка — её название, иначе что делать дальше.
    let (text, color) = match over {
        Some(b) => (b.label().to_string(), Color::WHITE),
        None => match forge(anvil.mode, &anvil.name, chest.anvil[0], chest.anvil[1]) {
            Ok((st, _)) => {
                let hunger = if rules.creative() { 0.0 } else { crate::qol::anvil::cost(anvil.mode, &st) };
                let note = if hunger > 0.0 { format!(" (голод -{hunger:.0}%)") } else { String::new() };
                let color = if crate::qol::anvil::afford(&vitals, hunger) { Color::srgb(0.70, 1.0, 0.72) } else { Color::srgb(1.0, 0.45, 0.4) };
                (format!("Готово: {}{note}", st.name()), color)
            }
            Err(e) => (e, Color::srgb(1.0, 0.85, 0.62)),
        },
    };
    if let Ok((mut t, mut c)) = hint.single_mut() {
        if t.0 != text {
            t.0 = text;
        }
        c.set_if_neq(TextColor(color));
    }
    if let Ok(mut t) = name.single_mut() {
        let caret = if ui.typing && ((time.elapsed_secs() * 2.0) as u32).is_multiple_of(2) { "_" } else { "" };
        let want = if anvil.name.is_empty() && !ui.typing { "Новое имя".to_string() } else { format!("{}{caret}", anvil.name) };
        if t.0 != want {
            t.0 = want;
        }
    }
    for mut b in &mut field {
        let c = if ui.typing { Color::srgb(0.96, 0.62, 0.04) } else { Color::srgb(0.36, 0.38, 0.42) };
        b.set_if_neq(BorderColor::all(c));
    }
}

/// Лестница материалов (зелёная рамка — пройдено, жёлтая — следующая ступень) и строки `details`.
#[allow(clippy::type_complexity)]
fn show_details(
    (anvil, ui, chest, inv): (Res<Anvil>, Res<InventoryUi>, Res<ChestView>, Res<Inventory>),
    mut ladder: Query<&mut Node, (With<Ladder>, Without<Details>)>,
    mut steps: Query<(&Step, &mut BorderColor, &Children)>,
    mut pics: Query<&mut ImageNode>,
    mut text: Query<(&mut Text, &mut Node), (With<Details>, Without<Ladder>)>,
) {
    if chest.anvil_open.is_none() || !ui.open {
        return;
    }
    let (a, b) = (chest.anvil[0], chest.anvil[1]);
    let own = |i: Item| inv.slots.iter().chain([&inv.off, &chest.anvil[1]]).flatten().filter(|s| s.item.fits(i)).map(|s| s.count).sum();
    let want = details(anvil.mode, a, b, own);
    let show = |on: bool| if on { Display::Flex } else { Display::None };
    if let Ok((mut t, mut n)) = text.single_mut() {
        if n.display != show(!want.is_empty()) {
            n.display = show(!want.is_empty());
        }
        if t.0 != want {
            t.0 = want;
        }
    }
    // С Update 6.1 (этап 5) крюк и ствол тоже идут выше золота: лестница у всех частей.
    let have = match (anvil.mode, a) {
        (Mode::Tool(Some(p)), Some(s)) if s.item.upgradable() => Some(s.mods.parts[p]),
        (Mode::Rod(Some(p)), Some(s)) if s.item == Item::FishingRod => Some(s.mods.parts[p]),
        _ => None,
    };
    if let Ok(mut n) = ladder.single_mut()
        && n.display != show(have.is_some())
    {
        n.display = show(have.is_some());
    }
    let Some(have) = have else { return };
    let next = next_material(anvil.mode, have);
    for (s, mut border, kids) in &mut steps {
        let done = s.0.rank() <= Material::of(have).rank();
        let (edge, k) = match () {
            _ if done => (Color::srgb(0.36, 0.80, 0.40), 1.0),
            _ if next == Some(s.0) => (Color::srgb(1.0, 0.78, 0.25), 1.0),
            _ => (Color::srgb(0.22, 0.23, 0.27), 0.35),
        };
        border.set_if_neq(BorderColor::all(edge));
        for c in kids.iter() {
            if let Ok(mut i) = pics.get_mut(c)
                && i.color != Color::srgb(k, k, k)
            {
                i.color = Color::srgb(k, k, k);
            }
        }
    }
}

/// Окно закрыто: вещи с наковальни и не влезшее с курсора — в инвентарь, лишнее под ноги.
fn give_back(
    mut anvil: ResMut<Anvil>,
    mut ui: ResMut<InventoryUi>,
    mut inv: ResMut<Inventory>,
    mut chest: ResMut<ChestView>,
    mut drops: MessageWriter<DropItem>,
) {
    if ui.open || (chest.anvil_open.is_none() && ui.cursor.is_none() && chest.anvil.iter().all(Option::is_none)) {
        return;
    }
    let spare = [chest.anvil[0].take(), chest.anvil[1].take(), ui.cursor.take()];
    chest.anvil[2] = None;
    chest.anvil_open = None;
    ui.typing = false;
    *anvil = Anvil::default();
    for st in spare.into_iter().flatten() {
        let left = inv.add_stack(st);
        if left > 0 {
            drops.write(DropItem { stack: Stack { count: left, ..st }, at: None, calm: true });
        }
    }
}

/// /anvil — открыть ближайшую наковальню с примером (для снимков).
fn commands_in(
    mut cmds: MessageReader<ChatCommand>,
    placed: Query<(Entity, &crate::craft::Placed)>,
    mut anvil: ResMut<Anvil>,
    mut ui: ResMut<InventoryUi>,
    mut inv: ResMut<Inventory>,
    mut chest: ResMut<ChestView>,
    mut wait: Local<Option<(String, u32)>>,
) {
    for ChatCommand(c) in cmds.read() {
        // `/anvil held <предмет> <лезвие> [рукоять]` — кованый инструмент сразу в руку (снимки материалов).
        if let ["anvil", "held", id, parts @ ..] = c.split_whitespace().collect::<Vec<_>>().as_slice() {
            if let Some(item) = Item::from_id(id) {
                let mut st = Stack::new(item, 1);
                for (p, v) in st.mods.parts.iter_mut().zip(parts) {
                    *p = v.parse().unwrap_or(0);
                }
                let i = inv.selected;
                inv.slots[i] = Some(st);
            }
            continue;
        }
        if let Some(arg) = c.strip_prefix("anvil") {
            *wait = Some((arg.trim().to_string(), 30));
        }
    }
    let Some((arg, left)) = wait.as_mut() else {
        return;
    };
    if arg == "close" {
        crate::inventory::set_open(&mut ui, &mut inv, false);
        *wait = None;
        return;
    }
    // Поставленная той же пачкой команд наковальня появляется кадром позже.
    let Some((e, _)) = placed.iter().find(|(_, p)| p.item == Item::Anvil) else {
        *left -= 1;
        if *left == 0 {
            *wait = None;
        }
        return;
    };
    let some = |i, n| Some(Stack::new(i, n));
    chest.anvil = [None; 3];
    anvil.mode = match arg.as_str() {
        "name" => {
            chest.anvil[0] = some(Item::Sword, 1);
            Mode::Rename
        }
        "rod" => {
            chest.anvil[0] = some(Item::FishingRod, 1);
            chest.anvil[1] = some(Item::GoldHook, 1);
            Mode::Rod(Some(HOOK))
        }
        "tool" => {
            let mut st = Stack::new(Item::Pickaxe, 1);
            st.mods.parts[BLADE] = 4;
            chest.anvil[0] = Some(st);
            chest.anvil[1] = some(Material::Ruby.item(), 5);
            Mode::Tool(Some(BLADE))
        }
        "top" => {
            let mut st = Stack::new(Item::Pickaxe, 1);
            st.mods.parts = [8, 8, 0];
            st.wear = 900;
            chest.anvil[0] = Some(st);
            Mode::Tool(Some(BLADE))
        }
        "repair" => {
            let mut st = Stack::new(Item::Axe, 1);
            st.mods.parts[BLADE] = 2;
            st.wear = 300;
            chest.anvil[0] = Some(st);
            chest.anvil[1] = some(Item::IronIngot, 2);
            Mode::Repair
        }
        _ => Mode::Idle,
    };
    chest.anvil_open = Some(e);
    crate::inventory::set_open(&mut ui, &mut inv, true);
    *wait = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(i: Item, n: u32) -> Option<Stack> {
        Some(Stack::new(i, n))
    }

    #[test]
    fn blade_goes_up_one_level_only() {
        let m = Mode::Tool(Some(BLADE));
        let (r, used) = forge(m, "", st(Item::Pickaxe, 1), st(Item::Stone, 5)).expect("камень на дерево");
        assert_eq!((r.mods.parts[BLADE], used), (1, 3));
        assert_eq!(r.name(), "Каменная кирка");
        // С дерева сразу на пирит нельзя.
        assert!(forge(m, "", st(Item::Pickaxe, 1), st(Material::Pyrite.item(), 9)).is_err());
        assert!(forge(m, "", st(Item::Pickaxe, 1), st(Item::Stone, 2)).is_err(), "мало материала");
        assert!(forge(m, "", st(Item::Wood, 1), st(Item::Stone, 5)).is_err());
    }

    #[test]
    fn whole_ladder_can_be_climbed() {
        let m = Mode::Tool(Some(BLADE));
        let mut tool = Stack::new(Item::Sword, 1);
        for mat in &Material::BLADES[1..] {
            tool = forge(m, "", Some(tool), st(mat.item(), 3)).expect("следующий уровень").0;
        }
        assert_eq!(tool.name(), "Пейнитовый меч");
        assert!(forge(m, "", Some(tool), st(Item::Wood, 9)).is_err());
        assert!(forge(m, "", Some(tool), st(Item::SnailShell, 9)).is_err(), "после пейнита лезвию некуда расти");
    }

    #[test]
    fn rod_hook_and_shaft_go_past_gold() {
        let mut rod = Stack::new(Item::FishingRod, 1);
        rod = forge(Mode::Rod(Some(HOOK)), "", Some(rod), st(Item::GoldHook, 1)).unwrap().0;
        assert!(forge(Mode::Rod(Some(HOOK)), "", Some(rod), st(Item::GoldIngot, 1)).is_err(), "слиток — не крюк");
        assert!(forge(Mode::Rod(Some(HOOK)), "", Some(rod), st(Item::SnailShell, 1)).is_err());
        for m in [Material::Ruby, Material::Painite] {
            rod = forge(Mode::Rod(Some(HOOK)), "", Some(rod), st(m.item(), 1)).unwrap().0;
            rod = forge(Mode::Rod(Some(SHAFT)), "", Some(rod), st(m.item(), 3)).unwrap().0;
        }
        assert_eq!((rod.mods.parts[HOOK], rod.mods.parts[SHAFT]), (Material::Painite.level(), Material::Painite.level()));
        assert!(rod.mods.reel() > 1.5 && rod.mods.zone() > 2.0);
        assert!(details(Mode::Rod(Some(HOOK)), Some(rod), None, |_| 0).contains("Лучше уже не бывает"));
        let gold = Stack { mods: crate::inventory::mods::Mods { parts: [Material::Gold.level(); 3], name: None }, ..Stack::new(Item::FishingRod, 1) };
        assert!(details(Mode::Rod(Some(SHAFT)), Some(gold), None, |_| 0).contains("Подмотка"));
        assert!(details(Mode::Rod(Some(HOOK)), Some(gold), None, |_| 0).contains("Пирит"));
    }

    #[test]
    fn upgrade_keeps_wear_name_and_other_parts() {
        let mut t = Stack::new(Item::Axe, 1);
        t.wear = 40;
        t.mods.parts[HANDLE] = 3;
        t.mods.name = Label::new("Рубака");
        let (r, _) = forge(Mode::Tool(Some(BLADE)), "", Some(t), st(Item::Stone, 3)).unwrap();
        assert_eq!((r.wear, r.mods.parts[HANDLE], r.name().as_str()), (40, 3, "Рубака"));
    }

    #[test]
    fn repair_uses_blade_material_and_takes_only_needed() {
        let mut t = Stack::new(Item::Axe, 1);
        t.mods.parts[BLADE] = Material::Iron.level();
        assert!(forge(Mode::Repair, "", Some(t), st(Item::IronIngot, 5)).is_err(), "целый чинить нечего");
        t.wear = 100;
        let (r, used) = forge(Mode::Repair, "", Some(t), st(Item::IronIngot, 5)).unwrap();
        assert_eq!((r.wear, used, r.mods), (0, 1, t.mods));
        assert!(forge(Mode::Repair, "", Some(t), st(Item::Stone, 5)).is_err());
        // Почти сломан: одного слитка мало, трёх хватает.
        t.wear = 399;
        let (r, used) = forge(Mode::Repair, "", Some(t), st(Item::IronIngot, 1)).unwrap();
        assert!(used == 1 && r.wear > 200 && r.wear < 399);
        assert_eq!(forge(Mode::Repair, "", Some(t), st(Item::IronIngot, 9)).map(|(r, n)| (r.wear, n)), Ok((0, 3)));
        // Чернит — тот же камень; у предмета без прочности чинить нечего.
        let mut s = Stack::new(Item::Sword, 1);
        s.mods.parts[BLADE] = Material::Stone.level();
        s.wear = 10;
        assert!(forge(Mode::Repair, "", Some(s), st(Item::Blackstone, 1)).is_ok());
        assert!(forge(Mode::Repair, "", st(Item::Wood, 1), st(Item::Wood, 1)).is_err());
        // Пейнит: большие числа не переполняются.
        s.mods.parts[BLADE] = Material::Painite.level();
        s.wear = s.max_wear().unwrap() - 1;
        assert_eq!(forge(Mode::Repair, "", Some(s), st(Material::Painite.item(), 3)).map(|(r, _)| r.wear), Ok(0));
    }

    #[test]
    fn details_show_next_step_and_what_is_missing() {
        let m = Mode::Tool(Some(BLADE));
        let mut t = Stack::new(Item::Pickaxe, 1);
        t.mods.parts[BLADE] = Material::Pyrite.level();
        let s = details(m, Some(t), None, |_| 1);
        assert!(s.contains("Рубин: есть 1, нужно 3") && s.contains("Где искать: шахта со 2 этажа"), "{s}");
        assert!(!details(m, Some(t), None, |_| 3).contains("Где искать"));
        t.mods.parts[BLADE] = Material::Painite.level();
        assert_eq!(details(m, Some(t), None, |_| 0), "Лучше уже не бывает");
        // Рукоять показывает то, что лежит во второй клетке, а не соседнюю ступень.
        let s = details(Mode::Tool(Some(HANDLE)), st(Item::Pickaxe, 1), st(Item::GoldIngot, 2), |_| 2);
        assert!(s.contains("+0% → +18%") && s.contains("Золотой слиток"), "{s}");
        assert!(details(Mode::Rod(Some(HOOK)), st(Item::FishingRod, 1), None, |_| 0).contains("Железный крюк: есть 0, нужно 1"));
        assert_eq!(details(m, None, None, |_| 0), "");
    }

    #[test]
    fn rod_parts_take_their_own_materials() {
        let rod = || st(Item::FishingRod, 1);
        assert!(forge(Mode::Rod(Some(HOOK)), "", rod(), st(Item::IronIngot, 5)).is_err(), "нужен крюк, а не слиток");
        assert!(forge(Mode::Rod(Some(HOOK)), "", rod(), st(Item::GoldHook, 1)).is_ok());
        let (r, _) = forge(Mode::Rod(Some(SHAFT)), "", rod(), st(Item::IronIngot, 3)).unwrap();
        assert_eq!(r.name(), "Железная удочка");
        assert!(r.max_wear() > Stack::new(Item::FishingRod, 1).max_wear());
        assert!(forge(Mode::Rod(Some(INSERT)), "", rod(), st(Material::Ruby.item(), 2)).is_ok());
        assert!(forge(Mode::Rod(Some(INSERT)), "", rod(), st(Item::Wood, 9)).is_err());
    }

    #[test]
    fn snail_shell_goes_on_handles_and_inserts_only() {
        let shell = |n| st(Item::SnailShell, n);
        let lvl = Material::SnailShell.level();
        // Рукоять: с дерева и с железа — да, с золота — нет (панцирь слабее).
        let (r, used) = forge(Mode::Tool(Some(HANDLE)), "", st(Item::Pickaxe, 1), shell(2)).expect("панцирь на рукоять");
        assert_eq!((r.mods.parts[HANDLE], used), (lvl, 2));
        let mut iron = Stack::new(Item::Axe, 1);
        iron.mods.parts[HANDLE] = Material::Iron.level();
        assert!(forge(Mode::Tool(Some(HANDLE)), "", Some(iron), shell(2)).is_ok());
        let mut gold = Stack::new(Item::Axe, 1);
        gold.mods.parts[HANDLE] = Material::Gold.level();
        assert!(forge(Mode::Tool(Some(HANDLE)), "", Some(gold), shell(2)).is_err());
        // Поверх панциря золото — можно, железо — нет, второй панцирь — нет.
        assert!(forge(Mode::Tool(Some(HANDLE)), "", Some(r), st(Item::GoldIngot, 2)).is_ok());
        assert!(forge(Mode::Tool(Some(HANDLE)), "", Some(r), st(Item::IronIngot, 2)).is_err());
        assert!(forge(Mode::Tool(Some(HANDLE)), "", Some(r), shell(2)).is_err());
        // Вставки удочки — да; лезвие, крюк, ствол — нет.
        let (rod, _) = forge(Mode::Rod(Some(INSERT)), "", st(Item::FishingRod, 1), shell(2)).expect("панцирь на вставки");
        assert_eq!(rod.mods.parts[INSERT], lvl);
        assert!(forge(Mode::Tool(Some(BLADE)), "", st(Item::Pickaxe, 1), shell(9)).is_err());
        let mut iron_blade = Stack::new(Item::Pickaxe, 1);
        iron_blade.mods.parts[BLADE] = Material::Iron.level();
        assert!(forge(Mode::Tool(Some(BLADE)), "", Some(iron_blade), shell(9)).is_err());
        assert!(forge(Mode::Rod(Some(HOOK)), "", st(Item::FishingRod, 1), shell(9)).is_err());
        assert!(forge(Mode::Rod(Some(SHAFT)), "", st(Item::FishingRod, 1), shell(9)).is_err());
    }

    #[test]
    fn rename_and_reset() {
        let (r, used) = forge(Mode::Rename, "Мой меч", st(Item::Sword, 1), None).unwrap();
        assert_eq!((r.name().as_str(), used), ("Мой меч", 0));
        let (back, _) = forge(Mode::Rename, "", Some(r), None).unwrap();
        assert_eq!(back, Stack::new(Item::Sword, 1));
        assert!(forge(Mode::Rename, "Деревянный меч", st(Item::Sword, 1), None).is_err());
    }
}
