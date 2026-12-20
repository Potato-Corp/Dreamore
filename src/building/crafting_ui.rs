//! Окно слесарного стола и стекольной печи: сетка 3×3, под ней результат, справа рецепты.
//! Часть окна инвентаря (клетки `BENCH..`). В самой станции ничего не хранится:
//! окно закрыли — вещи возвращаются в инвентарь, лишнее под ноги.

use super::blocks::Block;
use super::recipes::{self, CELLS, Cells, RECIPES};
use crate::inventory::skin::{CellLook, Skin};
use crate::inventory::ui::{ItemIcons, SlotView, plate_img};
use crate::inventory::{BENCH, BENCH_OUT, ChestView, DropItem, Inventory, InventoryUi, Notice, Stack};
use crate::ui_skin::UiSound;
use bevy::prelude::*;
use bevy::ui::RelativeCursorPosition;

/// Часть окна: видна, пока станция открыта.
#[derive(Component)]
pub(crate) struct BenchPart;

#[derive(Component)]
pub(crate) struct BenchTitle;

#[derive(Component)]
pub(crate) struct BenchHint;

/// Список рецептов: не выше `LIST_H`, дальше листается колесом (правки 2026-12-12c: на окне
/// 1080 строк было больше, чем места, и окно вылезало за экран).
#[derive(Component)]
pub(crate) struct RecipeList;

/// Видимая высота списка рецептов: пять рядов.
const LIST_H: f32 = 5.0 * 48.0 - 4.0;

/// Рецепт в списке справа: клик раскладывает набор.
#[derive(Component)]
#[require(crate::cursor::Clickable)]
pub(crate) struct RecipeIcon(usize);

pub fn plugin(app: &mut App) {
    app.add_systems(Update, (show, give_back, scroll));
}

pub(crate) fn spawn(
    panel: &mut ChildSpawnerCommands,
    skin: &Skin,
    fonts: &crate::style::Fonts,
    icons: &ItemIcons,
    arrow: Handle<Image>,
    slot: &dyn Fn(&mut ChildSpawnerCommands, usize),
) {
    const GAP: f32 = 4.0;
    panel
        .spawn((
            BenchPart,
            Node { column_gap: Val::Px(24.0), margin: UiRect::bottom(Val::Px(12.0)), display: Display::None, ..default() },
        ))
        .with_children(|sec| {
            sec.spawn(Node { flex_direction: FlexDirection::Column, align_items: AlignItems::Center, row_gap: Val::Px(GAP), ..default() }).with_children(|col| {
                for r in 0..3 {
                    col.spawn(Node { column_gap: Val::Px(GAP), ..default() }).with_children(|row| {
                        for c in 0..3 {
                            slot(row, BENCH + r * 3 + c);
                        }
                    });
                }
                col.spawn((Node { width: Val::Px(24.0), height: Val::Px(24.0), ..default() }, ImageNode::new(arrow)));
                slot(col, BENCH_OUT);
            });
            sec.spawn(Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(8.0), width: Val::Px(300.0), ..default() }).with_children(|col| {
                col.spawn((BenchTitle, Text::new(""), fonts.text(24.0), TextColor(Color::WHITE)));
                col.spawn((
                    RecipeList,
                    RelativeCursorPosition::default(),
                    ScrollPosition::default(),
                    Node { flex_wrap: FlexWrap::Wrap, align_content: AlignContent::FlexStart, column_gap: Val::Px(GAP), row_gap: Val::Px(GAP), max_height: Val::Px(LIST_H), overflow: Overflow::scroll_y(), ..default() },
                ))
                .with_children(|list| {
                    for (i, r) in RECIPES.iter().enumerate() {
                        list.spawn((
                            RecipeIcon(i),
                            RelativeCursorPosition::default(),
                            Node { width: Val::Px(44.0), height: Val::Px(44.0), justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..default() },
                            ImageNode::new(skin.cell(CellLook::Normal)),
                        ))
                        .with_child((Node { width: Val::Px(30.0), height: Val::Px(30.0), ..default() }, ImageNode::new(icons.0[&r.out].clone())));
                    }
                });
                // Высота постоянная, на четыре строки. Раньше длинная подсказка растила окно, список уезжал из-под
                // курсора, подсказка пропадала, список возвращался — и окно мерцало каждый кадр (правки 2026-12-19).
                col.spawn(Node { padding: UiRect::axes(Val::Px(12.0), Val::Px(6.0)), height: Val::Px(84.0), flex_shrink: 0.0, overflow: Overflow::clip(), ..default() }).with_children(|b| {
                    b.spawn(plate_img(skin.button.clone()));
                    b.spawn((BenchHint, Text::new(""), fonts.text(14.0), TextColor(Color::WHITE)));
                });
            });
        });
}

/// Вход в сетке (без клетки результата).
fn cells(chest: &ChestView) -> Cells {
    std::array::from_fn(|i| chest.bench[i])
}

fn set_cells(chest: &mut ChestView, c: Cells) {
    chest.bench[..CELLS].copy_from_slice(&c);
}

/// Вернуть всё из сетки в инвентарь; что не влезло, отдаётся.
fn collect(chest: &mut ChestView, inv: &mut Inventory) -> Vec<Stack> {
    let mut rest = Vec::new();
    for c in &mut chest.bench[..CELLS] {
        if let Some(st) = c.take() {
            let left = inv.add_stack(st);
            if left > 0 {
                rest.push(Stack { count: left, ..st });
            }
        }
    }
    rest
}

/// Креатив: готовое `out` к стопке у курсора. `None` — там другой предмет или стопка полная.
fn free_take(cursor: Option<Stack>, out: Stack) -> Option<Stack> {
    let had = match cursor {
        Some(s) if !s.same(&out) || s.count >= out.item.max_stack() => return None,
        Some(s) => s.count,
        None => 0,
    };
    Some(Stack { count: (had + out.count).min(out.item.max_stack()), ..out })
}

/// Результат и список рецептов. Идёт сразу после `inventory::ui::panel_clicks`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn clicks(
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    mut ui: ResMut<InventoryUi>,
    mut inv: ResMut<Inventory>,
    mut chest: ResMut<ChestView>,
    slots: Query<(&SlotView, &RelativeCursorPosition)>,
    list: Query<(&RecipeIcon, &RelativeCursorPosition)>,
    mut notice: ResMut<Notice>,
    mut sounds: MessageWriter<UiSound>,
    rules: Res<crate::rules::Rules>,
) {
    let Some(at) = chest.bench_open.filter(|_| ui.open) else { return };
    if !mouse.just_pressed(MouseButton::Left) {
        return;
    }
    if let Some((r, _)) = list.iter().find(|(r, c)| RECIPES[r.0].at == at && c.cursor_over()) {
        // Креатив: клик сразу даёт готовое, материалы не нужны.
        if rules.creative() {
            let out = Stack::new(RECIPES[r.0].out, RECIPES[r.0].count);
            let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
            if shift && inv.add_stack(Stack { count: out.item.max_stack(), ..out }) == out.item.max_stack() {
                notice.0 = Some("Нет места в инвентаре".into());
            } else if !shift {
                let Some(s) = free_take(ui.cursor, out) else { return };
                ui.cursor = Some(s);
            }
            sounds.write(UiSound("click"));
            return;
        }
        if ui.cursor.is_some() {
            return;
        }
        sounds.write(UiSound("click"));
        // Сетка сначала пустеет; не вышло — всё как было.
        let (old, bag) = (cells(&chest), inv.copy());
        let mut c = [None; CELLS];
        let full = !collect(&mut chest, &mut inv).is_empty();
        if !full && recipes::lay(&RECIPES[r.0], &mut c, &mut inv) {
            set_cells(&mut chest, c);
            return;
        }
        set_cells(&mut chest, old);
        inv.slots = bag.slots;
        notice.0 = Some(if full { "Нет места в инвентаре".into() } else { format!("Нужно: {}", recipes::needs_text(&RECIPES[r.0])) });
        return;
    }
    if !slots.iter().any(|(v, c)| v.panel && v.index == BENCH_OUT && c.cursor_over()) {
        return;
    }
    let mut c = cells(&chest);
    let Some(out) = recipes::result(RECIPES, at, &c) else { return };
    if keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]) {
        if ui.cursor.is_some() {
            return;
        }
        if recipes::craft_all(RECIPES, at, &mut c, &mut inv) == 0 {
            notice.0 = Some("Нет места в инвентаре".into());
            return;
        }
    } else {
        // К стопке у курсора — только такую же и если влезет.
        let had = match ui.cursor {
            Some(s) if !s.same(&out) || s.count + out.count > out.item.max_stack() => return,
            Some(s) => s.count,
            None => 0,
        };
        let Some(made) = recipes::craft(RECIPES, at, &mut c) else { return };
        ui.cursor = Some(Stack { count: had + made.count, ..made });
    }
    set_cells(&mut chest, c);
    sounds.write(UiSound("click"));
    crate::sound::play_here(crate::sound::SfxId::Craft);
}

/// Клетка результата — всегда то, что выйдет сейчас.
pub(crate) fn refresh(mut chest: ResMut<ChestView>) {
    let want = chest.bench_open.and_then(|at| recipes::result(RECIPES, at, &cells(&chest)));
    if chest.bench[CELLS] != want {
        chest.bench[CELLS] = want;
    }
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn show(
    ui: Res<InventoryUi>,
    (chest, rules): (Res<ChestView>, Res<crate::rules::Rules>),
    skin: Option<Res<Skin>>,
    mut part: Query<&mut Node, (With<BenchPart>, Without<RecipeIcon>)>,
    mut list: Query<(&RecipeIcon, &RelativeCursorPosition, &mut Node, &mut ImageNode), Without<BenchPart>>,
    mut title: Query<&mut Text, (With<BenchTitle>, Without<BenchHint>)>,
    mut hint: Query<&mut Text, (With<BenchHint>, Without<BenchTitle>)>,
) {
    if ui.closing() {
        return;
    }
    let display = |on: bool| if on { Display::Flex } else { Display::None };
    let set = |n: &mut Mut<Node>, want: Display| {
        if n.display != want {
            n.display = want;
        }
    };
    for mut n in &mut part {
        set(&mut n, display(chest.bench_open.is_some()));
    }
    let (Some(at), Some(skin)) = (chest.bench_open, skin) else { return };
    let mut over = None;
    for (r, cur, mut n, mut img) in &mut list {
        let on = RECIPES[r.0].at == at;
        set(&mut n, display(on));
        let hover = on && cur.cursor_over();
        if hover {
            over = Some(r.0);
        }
        let want = skin.cell(if hover { CellLook::Hover } else { CellLook::Normal });
        if img.image != want {
            img.image = want;
        }
    }
    let text = match (over, chest.bench[CELLS]) {
        (Some(i), _) => {
            let r = &RECIPES[i];
            format!("{} ×{}: {}", r.out.name(), r.count, recipes::needs_text(r))
        }
        (None, Some(s)) => format!("Готово: {} ×{}. Shift — сделать всё", s.name(), s.count),
        _ if rules.creative() => "Креатив: нажми на рецепт, материалы не нужны. Shift — стопка".into(),
        _ if at == Block::Kiln => "Разложи стекло или нажми на рецепт. Стекло плавится из песка в обычной печи".into(),
        _ => "Разложи материалы или нажми на рецепт".into(),
    };
    for (mut q, want) in title.iter_mut().zip([at.name().to_string()]).chain(hint.iter_mut().zip([text])) {
        if q.0 != want {
            q.0 = want;
        }
    }
}

/// Колесо над списком рецептов листает его.
fn scroll(ui: Res<InventoryUi>, chest: Res<ChestView>, mut wheel: MessageReader<bevy::input::mouse::MouseWheel>, mut list: Query<(&mut ScrollPosition, &RelativeCursorPosition), With<RecipeList>>) {
    let dy: f32 = wheel.read().map(|w| if w.unit == bevy::input::mouse::MouseScrollUnit::Line { w.y * 48.0 } else { w.y }).sum();
    if !ui.open || chest.bench_open.is_none() || dy == 0.0 {
        return;
    }
    for (mut sp, cur) in &mut list {
        if cur.cursor_over() {
            sp.y = (sp.y - dy).max(0.0);
        }
    }
}

fn give_back(ui: Res<InventoryUi>, mut chest: ResMut<ChestView>, mut inv: ResMut<Inventory>, mut drops: MessageWriter<DropItem>) {
    if ui.open || chest.bench_open.is_none() && chest.bench.iter().all(Option::is_none) {
        return;
    }
    chest.bench_open = None;
    chest.bench[CELLS] = None;
    for stack in collect(&mut chest, &mut inv) {
        drops.write(DropItem { stack, at: None, calm: true });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::Item;

    #[test]
    fn creative_takes_for_free_and_stacks() {
        let out = Stack::new(Item::Block(Block::StoneSlab), 6);
        let one = free_take(None, out).unwrap();
        assert_eq!(free_take(Some(one), out).unwrap().count, 12);
        assert_eq!(free_take(Some(Stack::new(Item::Dirt, 1)), out), None, "чужую стопку не трогает");
        let full = Stack { count: out.item.max_stack(), ..out };
        assert_eq!(free_take(Some(full), out), None);
        assert_eq!(free_take(Some(Stack { count: full.count - 1, ..out }), out), Some(full));
    }

    #[test]
    fn grid_returns_to_the_bag() {
        let mut chest = ChestView::default();
        let mut inv = Inventory::empty();
        chest.bench[0] = Some(Stack::new(Item::Stone, 5));
        chest.bench[8] = Some(Stack::new(Item::Wood, 3));
        assert!(collect(&mut chest, &mut inv).is_empty());
        assert_eq!((inv.slots[0], inv.slots[1]), (Some(Stack::new(Item::Stone, 5)), Some(Stack::new(Item::Wood, 3))));
        inv.slots = [Some(Stack::new(Item::Dirt, 128)); crate::inventory::SLOTS];
        chest.bench[4] = Some(Stack::new(Item::Stone, 5));
        assert_eq!(collect(&mut chest, &mut inv), vec![Stack::new(Item::Stone, 5)]);
    }
}
