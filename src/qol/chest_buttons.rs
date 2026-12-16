//! Кнопки сундука слева от «Сортировать»: стрелка вверх — весь рюкзак в сундук (хотбар и вторая
//! рука остаются), стрелка вниз — забрать из сундука всё.

use crate::icon_atlas::IconAtlas;
use crate::inventory::skin::Skin;
use crate::inventory::ui::{panel_clicks, plate_img};
use crate::inventory::{CHEST_SLOTS, ChestView, HOTBAR, Inventory, InventoryUi, Stack, pour};
use crate::ui_skin::UiSound;
use bevy::prelude::*;
use bevy::ui::RelativeCursorPosition;

/// Сколько держится сообщение, с.
const NOTE_SECS: f32 = 3.0;

/// Переложить клетку; возвращает, сколько ушло.
fn empty_into(cell: &mut Option<Stack>, put: impl FnOnce(Stack) -> u32) -> u32 {
    let Some(st) = *cell else {
        return 0;
    };
    let left = put(st);
    *cell = (left > 0).then_some(Stack { count: left, ..st });
    st.count - left
}

/// Весь рюкзак в сундук. Отдаёт, сколько ушло и сколько не влезло.
fn put_all(inv: &mut Inventory, chest: &mut ChestView) -> (u32, u32) {
    let n = inv.slots[HOTBAR..].iter_mut().map(|c| empty_into(c, |s| chest.put(s))).sum();
    (n, total(&inv.slots[HOTBAR..]))
}

/// Всё из сундука: в рюкзак, что не влезло — в хотбар.
fn take_all(inv: &mut Inventory, slots: &mut [Option<Stack>; CHEST_SLOTS]) -> (u32, u32) {
    let n = slots
        .iter_mut()
        .map(|c| {
            empty_into(c, |s| {
                let left = pour(&mut inv.slots[HOTBAR..], s);
                pour(&mut inv.slots[..HOTBAR], Stack { count: left, ..s })
            })
        })
        .sum();
    (n, total(slots))
}

fn total(cells: &[Option<Stack>]) -> u32 {
    cells.iter().flatten().map(|s| s.count).sum()
}

#[derive(Resource, Default)]
struct Panel {
    note: String,
    age: f32,
    seen: Option<Entity>,
}

#[derive(Component, Clone, Copy, PartialEq, Eq)]
#[require(crate::cursor::Clickable)]
enum Btn {
    Put,
    Take,
}

/// Всё вместе: видно, пока открыт сундук.
#[derive(Component)]
struct Group;

#[derive(Component)]
struct BtnPlate(Btn);

#[derive(Component)]
struct Note;

/// Сообщение и две кнопки в строке заголовка инвентаря.
pub(crate) fn spawn(head: &mut ChildSpawnerCommands, skin: &Skin, fonts: &crate::style::Fonts, atlas: &IconAtlas) {
    head.spawn((
        Group,
        Node {
            column_gap: Val::Px(6.0),
            align_items: AlignItems::Center,
            margin: UiRect { left: Val::Auto, right: Val::Px(6.0), ..default() },
            display: Display::None,
            ..default()
        },
    ))
    .with_children(|g| {
        g.spawn((Note, Text::new(""), fonts.text(16.0), TextColor(Color::WHITE), Node { margin: UiRect::right(Val::Px(6.0)), ..default() }));
        for b in [Btn::Put, Btn::Take] {
            // Стрелка атласа смотрит влево: поворачиваем вверх или вниз.
            let turn = if b == Btn::Put { std::f32::consts::FRAC_PI_2 } else { -std::f32::consts::FRAC_PI_2 };
            g.spawn((
                b,
                RelativeCursorPosition::default(),
                Node { width: Val::Px(30.0), height: Val::Px(28.0), justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..default() },
            ))
            .with_children(|p| {
                p.spawn((BtnPlate(b), plate_img(skin.button.clone())));
                p.spawn((
                    Node { width: Val::Px(24.0), height: Val::Px(24.0), ..default() },
                    ImageNode::new(atlas.by_id.get("arrow_left").cloned().unwrap_or_default()),
                    UiTransform { rotation: Rot2::radians(turn), ..default() },
                ));
            });
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn clicks(
    mouse: Res<ButtonInput<MouseButton>>,
    chat: Res<crate::chat::ChatState>,
    ui: Res<InventoryUi>,
    mut cmds: MessageReader<crate::chat::ChatCommand>,
    buttons: Query<(&Btn, &RelativeCursorPosition)>,
    mut inv: ResMut<Inventory>,
    mut chest: ResMut<ChestView>,
    mut panel: ResMut<Panel>,
    mut sounds: MessageWriter<UiSound>,
) {
    // /stackin и /stackout — то же самое для снимков.
    let mut press = cmds
        .read()
        .filter_map(|c| match c.0.trim() {
            "stackin" => Some(Btn::Put),
            "stackout" => Some(Btn::Take),
            _ => None,
        })
        .last();
    let open = chest.open.filter(|_| ui.open);
    if panel.seen != open {
        panel.seen = open;
        panel.note.clear();
    }
    if open.is_none() || ui.cursor.is_some() {
        return;
    }
    if mouse.just_pressed(MouseButton::Left) && !chat.open {
        press = press.or(buttons.iter().find(|b| b.1.cursor_over()).map(|b| *b.0));
    }
    let (word, sound, (n, left)) = match press {
        Some(Btn::Put) => ("Сложено", "stack", put_all(&mut inv, &mut chest)),
        Some(Btn::Take) => ("Забрано", "unstack", take_all(&mut inv, &mut chest.slots)),
        None => return,
    };
    panel.age = 0.0;
    panel.note = match (n, left) {
        (0, 0) => "Пусто".into(),
        (0, _) => "Нет места".into(),
        (_, 0) => format!("{word}: {n}"),
        _ => format!("{word}: {n}, нет места"),
    };
    if n > 0 {
        sounds.write(UiSound(sound));
    }
}

#[allow(clippy::too_many_arguments)]
fn draw(
    time: Res<Time>,
    ui: Res<InventoryUi>,
    chest: Res<ChestView>,
    mut panel: ResMut<Panel>,
    buttons: Query<(&Btn, &RelativeCursorPosition)>,
    mut plates: Query<(&BtnPlate, &mut ImageNode)>,
    mut group: Query<&mut Node, With<Group>>,
    mut note: Query<&mut Text, With<Note>>,
) {
    panel.age += time.delta_secs();
    if panel.age > NOTE_SECS && !panel.note.is_empty() {
        panel.note.clear();
    }
    // Пока окно закрывается, кнопки не пропадают раньше него.
    if !ui.closing() {
        let want = if chest.open.is_some() { Display::Flex } else { Display::None };
        for mut n in &mut group {
            if n.display != want {
                n.display = want;
            }
        }
    }
    for (b, mut img) in &mut plates {
        let hover = buttons.iter().any(|(x, c)| *x == b.0 && c.cursor_over());
        let want = if hover { Color::srgb(1.5, 1.4, 1.15) } else { Color::WHITE };
        if img.color != want {
            img.color = want;
        }
    }
    for mut t in &mut note {
        if t.0 != panel.note {
            t.0.clone_from(&panel.note);
        }
    }
}

pub struct ChestButtonsPlugin;

impl Plugin for ChestButtonsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Panel>().add_systems(Update, (clicks.after(panel_clicks).before(crate::craft::chest_sync), draw).chain());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::{Item, SLOTS, Tool};

    fn st(item: Item, n: u32) -> Option<Stack> {
        Some(Stack::new(item, n))
    }

    #[test]
    fn puts_the_whole_bag_but_not_hotbar() {
        let (mut inv, mut chest) = (Inventory::empty(), ChestView::default());
        chest.slots[5] = st(Item::Wood, 10);
        inv.slots[0] = st(Item::Wood, 7);
        inv.off = st(Item::Wood, 3);
        inv.slots[9] = st(Item::Wood, 30);
        inv.slots[35] = st(Item::Stone, 4);
        assert_eq!(put_all(&mut inv, &mut chest), (34, 0));
        assert_eq!((chest.slots[5], chest.slots[0]), (st(Item::Wood, 40), st(Item::Stone, 4)));
        assert_eq!((inv.slots[0], inv.off), (st(Item::Wood, 7), st(Item::Wood, 3)));
        assert!(inv.slots[HOTBAR..].iter().all(Option::is_none));
    }

    #[test]
    fn full_chest_leaves_the_remainder() {
        let max = Item::Wood.max_stack();
        let (mut inv, mut chest) = (Inventory::empty(), ChestView::default());
        chest.slots = [st(Item::Stone, Item::Stone.max_stack()); CHEST_SLOTS];
        chest.slots[3] = st(Item::Wood, max - 2);
        inv.slots[10] = st(Item::Wood, 9);
        assert_eq!(put_all(&mut inv, &mut chest), (2, 7));
        assert_eq!((inv.slots[10], chest.slots[3]), (st(Item::Wood, 7), st(Item::Wood, max)));
    }

    #[test]
    fn takes_everything_bag_first() {
        let pick = Item::all().into_iter().find(|i| i.tool() == Some(Tool::Pickaxe)).expect("кирка");
        let worn = Some(Stack { wear: 5, ..Stack::new(pick, 1) });
        let (mut inv, mut chest) = (Inventory::empty(), ChestView::default());
        chest.slots[0] = worn;
        chest.slots[17] = st(Item::Wood, 20);
        assert_eq!(take_all(&mut inv, &mut chest.slots), (21, 0));
        assert!(chest.slots.iter().all(Option::is_none));
        assert_eq!((inv.slots[9], inv.slots[10]), (worn, st(Item::Wood, 20)));
    }

    #[test]
    fn full_bag_uses_hotbar_then_leaves_in_chest() {
        let (mut inv, mut chest) = (Inventory::empty(), ChestView::default());
        inv.slots = [st(Item::Stone, Item::Stone.max_stack()); SLOTS];
        inv.slots[4] = None;
        chest.slots[0] = st(Item::Wood, 5);
        chest.slots[1] = st(Item::Rope, 2);
        assert_eq!(take_all(&mut inv, &mut chest.slots), (5, 2));
        assert_eq!((inv.slots[4], chest.slots[1]), (st(Item::Wood, 5), st(Item::Rope, 2)));
    }
}
