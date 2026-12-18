//! Закреплённые рецепты: ПКМ по рецепту (окно крафта или книга) — справа от чата видно,
//! что нужно и чего не хватает. Ещё раз ПКМ — снять. Хранится в сохранении (`pin`).

use super::{Furnace, Near, Need, RECIPES, Recipe};
use crate::inventory::{Inventory, Item, ItemIcons, Notice};
use bevy::prelude::*;

/// Сколько рецептов можно закрепить.
pub const MAX: usize = 3;

/// Что закреплено (по готовому предмету, сверху старые).
#[derive(Resource, Default)]
pub struct Pins(pub Vec<Item>);

impl Pins {
    /// Закрепить или снять. `None` — места нет.
    pub fn toggle(&mut self, item: Item) -> Option<bool> {
        if let Some(i) = self.0.iter().position(|p| *p == item) {
            self.0.remove(i);
            return Some(false);
        }
        if self.0.len() >= MAX {
            return None;
        }
        self.0.push(item);
        Some(true)
    }

    pub fn click(&mut self, item: Item, notice: &mut Notice) {
        notice.0 = Some(match self.toggle(item) {
            Some(true) => format!("Рецепт закреплён: {}", item.name()),
            Some(false) => format!("Рецепт откреплён: {}", item.name()),
            None => format!("Закрепить можно {MAX} рецепта: сними лишний (ПКМ)"),
        });
    }
}

pub fn recipe(item: Item) -> Option<&'static Recipe> {
    RECIPES.iter().find(|r| r.out == item)
}

/// Что закрепить: рецепт крафта или реакция Облучателя (элемент таблицы). Рецептов на предмет
/// бывает несколько (верёвка): показывается тот, на который хватает, иначе первый.
fn entry(item: Item, inv: &Inventory) -> Option<(u32, Vec<Need>)> {
    let ready = RECIPES.iter().find(|r| r.out == item && super::missing(inv, r).is_empty());
    if let Some(r) = ready.or_else(|| recipe(item)) {
        return Some((r.count, r.needs.to_vec()));
    }
    let Item::Element(n) = item else { return None };
    let r = crate::irradiator::reactions().iter().find(|r| r.out == n)?;
    let need = |(id, c): &(String, u32)| Item::from_id(id).map(|i| Need::Item(i, *c));
    Some((1, vec![need(&r.a)?, need(&r.b)?]))
}

#[derive(Component)]
pub(super) struct PinPanel;

pub(super) fn spawn(mut commands: Commands) {
    commands.spawn((
        PinPanel,
        Node {
            position_type: PositionType::Absolute,
            // Сразу за чатом (он 10 + 560).
            left: Val::Px(580.0),
            top: Val::Px(10.0),
            width: Val::Px(270.0),
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(6.0),
            ..default()
        },
        // Под окнами инвентаря.
        GlobalZIndex(1),
        Visibility::Hidden,
    ));
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw(
    mut commands: Commands,
    (pins, inv, near): (Res<Pins>, Res<Inventory>, Res<Near>),
    furnaces: Query<&Furnace>,
    (icons, fonts): (Option<Res<ItemIcons>>, Res<crate::style::Fonts>),
    (screen, dead): (Res<crate::menu::Screen>, Option<Res<crate::death_system::DeathState>>),
    mut panel: Query<(Entity, &mut Visibility), With<PinPanel>>,
    mut last: Local<Option<(Vec<Item>, Vec<u32>)>>,
) {
    let (Ok((panel, mut vis)), Some(icons)) = (panel.single_mut(), icons) else {
        return;
    };
    let show = *screen == crate::menu::Screen::Playing && !dead.is_some_and(|d| d.hide_hud());
    vis.set_if_neq(if show { Visibility::Inherited } else { Visibility::Hidden });
    let heat = near.furnace.and_then(|e| furnaces.get(e).ok()).map_or(0, |f| f.heat);
    let list: Vec<(Item, u32, Vec<Need>)> = pins.0.iter().filter_map(|i| entry(*i, &inv).map(|(c, n)| (*i, c, n))).collect();
    let mut sig: Vec<u32> = vec![];
    for (_, _, needs) in &list {
        // Какой из рецептов показан.
        sig.push(needs.iter().filter_map(|n| if let Need::Item(i, _) = n { Some(i.id()) } else { None }).flat_map(str::bytes).fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32)));
        sig.extend(needs.iter().map(|n| n.have_with(&inv, heat).min(999)));
    }
    let sig = (pins.0.clone(), sig);
    if last.as_ref() == Some(&sig) {
        return;
    }
    *last = Some(sig);
    commands.entity(panel).despawn_children();
    commands.entity(panel).with_children(|p| {
        for (item, count, needs) in list {
            let ready = needs.iter().all(|n| n.have_with(&inv, heat) >= n.count());
            let edge = if ready { Color::srgba(0.45, 1.0, 0.50, 0.9) } else { Color::srgba(1.0, 0.72, 0.30, 0.9) };
            p.spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(2.0),
                    padding: UiRect::all(Val::Px(6.0)),
                    border: UiRect::left(Val::Px(4.0)),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.5)),
                BorderColor::all(edge),
            ))
            .with_children(|b| {
                let n = if count > 1 { format!(" ×{count}") } else { String::new() };
                match recipe(item) {
                    Some(r) => line(b, icons.of(&r.stack()), format!("{}{n}", r.stack().name()), &fonts, 16.0, Color::WHITE),
                    None => line(b, &icons.0[&item], format!("{} (Облучатель)", item.name()), &fonts, 16.0, Color::WHITE),
                }
                for n in &needs {
                    let have = n.have_with(&inv, heat).min(999);
                    let color = if have >= n.count() { Color::srgb(0.70, 1.0, 0.72) } else { Color::srgb(1.0, 0.62, 0.58) };
                    let icon = match n {
                        Need::Item(i, _) => *i,
                        Need::AnyFish(_) => Item::Fish(crate::fishing::species::Species::Sardine),
                        Need::Fuel(_) => crate::qol::fuel::COAL,
                    };
                    line(b, &icons.0[&icon], format!("{} {have}/{}", n.name(), n.count()), &fonts, 14.0, color);
                }
            });
        }
    });
}

fn line(p: &mut ChildSpawnerCommands, icon: &Handle<Image>, text: String, fonts: &crate::style::Fonts, size: f32, color: Color) {
    p.spawn(Node { align_items: AlignItems::Center, column_gap: Val::Px(6.0), ..default() }).with_children(|r| {
        r.spawn((Node { width: Val::Px(24.0), height: Val::Px(24.0), flex_shrink: 0.0, ..default() }, ImageNode::new(icon.clone())));
        r.spawn((Text::new(text), fonts.text(size), TextColor(color)));
    });
}

/// `/pin <id>` — закрепить или снять (для снимков).
pub(super) fn command(mut cmds: MessageReader<crate::chat::ChatCommand>, mut pins: ResMut<Pins>, mut notice: ResMut<Notice>) {
    for crate::chat::ChatCommand(c) in cmds.read() {
        if let Some(i) = c.strip_prefix("pin ").and_then(Item::from_id)
            && recipe(i).is_some()
        {
            pins.click(i, &mut notice);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_and_limit() {
        let mut p = Pins::default();
        let mut outs: Vec<Item> = RECIPES.iter().map(|r| r.out).collect();
        outs.dedup();
        for o in &outs[..MAX] {
            assert_eq!(p.toggle(*o), Some(true));
        }
        assert_eq!(p.toggle(outs[MAX]), None);
        assert_eq!(p.toggle(outs[0]), Some(false));
        assert_eq!(p.toggle(outs[MAX]), Some(true));
    }

    /// Закреплённое хранится по предмету: у каждого предмета один рецепт.
    #[test]
    fn one_recipe_per_item() {
        // Кроме инструментов (деревянный и каменный рецепт) и верёвки, компоста и факела: трав три, углей два,
        // `entry` показывает ту, которой хватает.
        let list: Vec<_> = RECIPES.iter().filter(|r| !matches!(r.out, Item::Rope | Item::Compost | Item::Torch)).map(|r| (r.out, r.tier)).collect();
        let outs: std::collections::HashSet<_> = list.iter().collect();
        assert_eq!(outs.len(), list.len());
    }

    #[test]
    fn pinned_rope_shows_the_grass_you_have() {
        let mut inv = Inventory::empty();
        let first = |inv: &Inventory| match entry(Item::Rope, inv).expect("рецепт").1[0] {
            Need::Item(i, _) => i,
            _ => panic!(),
        };
        assert_eq!(first(&inv), Item::Fiber);
        inv.add_stack(crate::inventory::Stack::new(Item::Reed, 3));
        assert_eq!(first(&inv), Item::Reed);
    }
}
