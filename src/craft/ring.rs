//! Лента сундуков: открыт сундук, рядом стоят ещё — слева и справа от окна кнопки-стрелки
//! переключают на соседний по кругу (ещё клавиши ← и →). Порядок — слева направо, как стоят
//! перед игроком. Проверка: `/chest`, потом `/ring`.

use super::ui::CraftPanel;
use super::{ChestStore, ChestView};
use crate::icon_atlas::IconAtlas;
use crate::inventory::InventoryUi;
use crate::inventory::skin::{CellLook, Skin};
use crate::inventory::ui::{ChestSection, ChestTitle, SideButton};
use crate::player::Player;
use bevy::prelude::*;
use bevy::ui::RelativeCursorPosition;

/// Сундуки ближе этого к игроку — в одной ленте, м.
const RANGE: f32 = 6.0;
const SLIDE_SECS: f32 = 0.16;
/// Отступ окна крафта от инвентаря: обычный и со стрелкой между ними.
const GAP: f32 = 12.0;
const GAP_ARROW: f32 = 76.0;

/// Стрелка: −1 левая, 1 правая.
#[derive(Component, Clone, Copy)]
#[require(crate::cursor::Clickable)]
pub(crate) struct Arrow(i32);

pub(crate) fn spawn_arrows(panel: &mut ChildSpawnerCommands, skin: &Skin, atlas: &IconAtlas) {
    for (dir, id) in [(-1, "arrow_left"), (1, "arrow_right")] {
        let side = Val::Px(-64.0);
        panel
            .spawn((
                Arrow(dir),
                SideButton,
                RelativeCursorPosition::default(),
                Node {
                    position_type: PositionType::Absolute,
                    left: if dir < 0 { side } else { Val::Auto },
                    right: if dir > 0 { side } else { Val::Auto },
                    top: Val::Px(78.0),
                    width: Val::Px(52.0),
                    height: Val::Px(84.0),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    display: Display::None,
                    ..default()
                },
                crate::inventory::skin::sliced(skin.cell(CellLook::Normal)),
                ZIndex(3),
            ))
            .with_children(|b| {
                b.spawn((
                    Node { width: Val::Px(48.0), height: Val::Px(48.0), ..default() },
                    ImageNode::new(atlas.by_id.get(id).cloned().unwrap_or_default()),
                ));
            });
    }
}

/// Сосед по кругу.
fn step(list: &[Entity], now: Entity, dir: i32) -> Option<Entity> {
    let i = list.iter().position(|e| *e == now)? as i32;
    let n = list.len() as i32;
    (n > 1).then(|| list[(i + dir).rem_euclid(n) as usize])
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn update(
    time: Res<Time>,
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    mut cmds: MessageReader<crate::chat::ChatCommand>,
    ui: Res<InventoryUi>,
    chat: Res<crate::chat::ChatState>,
    skin: Option<Res<Skin>>,
    player: Query<&Transform, With<Player>>,
    mut stores: Query<(Entity, &Transform, &mut ChestStore)>,
    mut chest: ResMut<ChestView>,
    mut arrows: Query<(&Arrow, &RelativeCursorPosition, &mut Node, &mut ImageNode), Without<CraftPanel>>,
    // Окно крафта или каталог креатива — что справа от инвентаря: стрелка встаёт между ними
    // (правки 2026-12-12c: в креативе стрелка пряталась за каталогом).
    mut craft: Query<&mut Node, (Or<(With<CraftPanel>, With<crate::inventory::catalog::CatalogPanel>)>, Without<Arrow>)>,
    mut title: Query<&mut Text, With<ChestTitle>>,
    mut section: Query<&mut UiTransform, With<ChestSection>>,
    mut slide: Local<(f32, f32, bool)>,
) {
    slide.2 |= cmds.read().any(|c| c.0.trim() == "ring");
    let Ok(me) = player.single() else {
        return;
    };
    // Сундуки рядом слева направо для того, кто смотрит.
    let right = me.rotation * Vec3::X;
    let mut near: Vec<(f32, Entity)> = stores
        .iter()
        .filter(|(_, tf, _)| tf.translation.distance(me.translation) < RANGE)
        .map(|(e, tf, _)| ((tf.translation - me.translation).dot(right), e))
        .collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let list: Vec<Entity> = near.into_iter().map(|n| n.1).collect();
    let now = chest.open.filter(|e| ui.open && list.contains(e));
    let on = now.is_some() && list.len() > 1;

    let mut dir = 0;
    for (a, cur, mut node, mut img) in &mut arrows {
        let want = if on { Display::Flex } else { Display::None };
        if node.display != want {
            node.display = want;
        }
        let hover = on && cur.cursor_over();
        if hover && mouse.just_pressed(MouseButton::Left) && ui.cursor.is_none() {
            dir = a.0;
        }
        if let Some(skin) = skin.as_deref() {
            let want = skin.cell(if hover { CellLook::Hover } else { CellLook::Normal });
            if img.image != want {
                img.image = want;
            }
        }
    }
    let gap = Val::Px(if on { GAP_ARROW } else { GAP });
    for mut n in &mut craft {
        if n.margin.left != gap {
            n.margin.left = gap;
        }
    }
    if on && !chat.open {
        if keys.just_pressed(KeyCode::ArrowLeft) {
            dir = -1;
        }
        if keys.just_pressed(KeyCode::ArrowRight) {
            dir = 1;
        }
    }
    // Команда /ring ждёт, пока сундук откроется.
    if on && slide.2 {
        dir = 1;
    }
    if let Some(from) = now
        && dir != 0
        && let Some(to) = step(&list, from, dir)
    {
        // Сначала сохранить то, что меняли в этом кадре.
        if let Ok((.., mut s)) = stores.get_mut(from) {
            s.0 = chest.slots;
        }
        if let Ok((.., s)) = stores.get(to) {
            chest.slots = s.0;
            chest.open = Some(to);
            *slide = (1.0, dir as f32, false);
        }
    }
    // Клетки въезжают со стороны стрелки ступеньками по 4 точки.
    slide.0 = (slide.0 - time.delta_secs() / SLIDE_SECS).max(0.0);
    let x = (slide.0 * slide.0 * 20.0).round() * 4.0 * slide.1;
    let want = UiTransform { translation: Val2::px(x, 0.0), ..default() };
    for mut tf in &mut section {
        if *tf != want {
            *tf = want;
        }
    }
    let text = match chest.open.and_then(|e| list.iter().position(|x| *x == e)) {
        Some(i) if on => format!("Сундук {} из {}", i + 1, list.len()),
        _ => "Сундук".to_string(),
    };
    for mut t in &mut title {
        if t.0 != text {
            t.0.clone_from(&text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_go_round() {
        let l: Vec<Entity> = (1..4).map(Entity::from_raw_u32).map(|e| e.expect("номер")).collect();
        assert_eq!(step(&l, l[0], -1), Some(l[2]));
        assert_eq!(step(&l, l[2], 1), Some(l[0]));
        assert_eq!(step(&l[..1], l[0], 1), None);
    }
}
