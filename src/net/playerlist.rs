//! Список игроков по TAB (Part 4, §3): пока TAB зажат, вверху экрана — все игроки в сети,
//! включая себя: голова цвета игрока, ник, метка «хост»/«вы» и сигнал из трёх полосок.
//!
//! Сигнал — по настоящей задержке до хоста (`Peer::ping_ms`, пинг раз в секунду, таблица от хоста):
//! до 100 мс — три зелёные, до 250 мс — две жёлтые, больше — одна красная. Задержка ещё не
//! измерена — три серые. У хоста задержка до себя 0 — три зелёные.
//! Без сети в списке только свой ник и подпись «Одиночная игра». `DREAMORE_TAB` держит список открытым.
//! Список перестраивается, только когда меняется его содержимое (вход, выход, другая полоска).

use super::look::look_for;
use super::{my_nick, Peers};
use crate::chat::chat_closed;
use crate::menu::Screen;
use bevy::prelude::*;

pub struct PlayerListPlugin;

impl Plugin for PlayerListPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn).add_systems(Update, show.after(super::tick));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal {
    Good,
    Medium,
    Poor,
    Unknown,
}

/// Сигнал по задержке, мс.
pub fn signal(ping_ms: Option<u32>) -> Signal {
    match ping_ms {
        None => Signal::Unknown,
        Some(ms) if ms <= 100 => Signal::Good,
        Some(ms) if ms <= 250 => Signal::Medium,
        Some(_) => Signal::Poor,
    }
}

impl Signal {
    /// Сколько полосок горит и каким цветом.
    fn bars(self) -> (usize, Color) {
        match self {
            Signal::Good => (3, Color::srgb(0.35, 0.85, 0.4)),
            Signal::Medium => (2, Color::srgb(0.95, 0.8, 0.25)),
            Signal::Poor => (1, Color::srgb(0.95, 0.3, 0.25)),
            Signal::Unknown => (3, Color::srgb(0.45, 0.45, 0.5)),
        }
    }
}

const BAR_OFF: Color = Color::srgba(1.0, 1.0, 1.0, 0.12);

#[derive(Component)]
struct ListRoot;

#[derive(Component)]
struct ListBody;

/// Строка списка (для сравнения: перестраивать ли).
#[derive(Clone, PartialEq, Debug)]
struct Row {
    nick: String,
    color: Color,
    tag: &'static str,
    me: bool,
    signal: Option<Signal>,
}

fn spawn(mut commands: Commands) {
    commands
        .spawn((
            ListRoot,
            Node {
                position_type: PositionType::Absolute,
                top: Val::Percent(6.0),
                left: Val::Px(0.0),
                right: Val::Px(0.0),
                justify_content: JustifyContent::Center,
                ..default()
            },
            Visibility::Hidden,
            GlobalZIndex(9),
            Pickable::IGNORE,
        ))
        .with_children(|r| {
            r.spawn((
                ListBody,
                Node {
                    flex_direction: FlexDirection::Column,
                    min_width: Val::Px(300.0),
                    padding: UiRect::axes(Val::Px(14.0), Val::Px(10.0)),
                    row_gap: Val::Px(6.0),
                    border_radius: BorderRadius::all(Val::Px(6.0)),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.07, 0.07, 0.10, 0.82)),
            ));
        });
}

/// Строки списка: сначала хост, дальше по номеру входа.
fn rows(peers: &Peers, skin: Option<super::look::Skin>) -> Vec<Row> {
    if peers.list.is_empty() {
        return vec![Row { nick: my_nick(), color: look_for(&my_nick()).with_skin(skin).color(), tag: "", me: true, signal: None }];
    }
    peers
        .list
        .iter()
        .map(|(id, p)| {
            let me = peers.me == Some(*id);
            let tag = if *id == 0 { "хост" } else if me { "вы" } else { "" };
            Row { nick: p.nick.clone(), color: p.look().color(), tag, me, signal: Some(signal(p.ping_ms)) }
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn show(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    screen: Res<Screen>,
    open: Option<Res<crate::chat::ChatState>>,
    ui: Option<Res<crate::inventory::InventoryUi>>,
    (peers, my_skin): (Res<Peers>, Res<super::look::MySkin>),
    fonts: Res<crate::style::Fonts>,
    mut root: Query<&mut Visibility, With<ListRoot>>,
    body: Query<Entity, With<ListBody>>,
    mut shown: Local<Option<Vec<Row>>>,
) {
    let typing = match (open, ui) {
        (Some(c), Some(u)) => !chat_closed(c, u),
        _ => false,
    };
    // `DREAMORE_TAB` — держать список открытым (для снимков).
    let forced = std::env::var_os("DREAMORE_TAB").is_some();
    let want = *screen == Screen::Playing && ((keys.pressed(KeyCode::Tab) && !typing) || forced);
    let Ok(mut vis) = root.single_mut() else {
        return;
    };
    if !want {
        if *vis != Visibility::Hidden {
            *vis = Visibility::Hidden;
        }
        *shown = None;
        return;
    }
    // Без сети список не меняется — ник читается из файла только при открытии.
    if shown.is_some() && peers.list.is_empty() {
        return;
    }
    let list = rows(&peers, my_skin.0);
    if shown.as_ref() == Some(&list) {
        return;
    }
    *vis = Visibility::Inherited;
    let Ok(body) = body.single() else {
        return;
    };
    commands.entity(body).despawn_children();
    commands.entity(body).with_children(|b| {
        let title = if !peers.list.is_empty() { format!("Игроки — {}", list.len()) } else { "Одиночная игра".into() };
        b.spawn((Text::new(title), fonts.text(13.0), TextColor(Color::srgb(0.7, 0.7, 0.75))));
        for row in &list {
            b.spawn(Node { align_items: AlignItems::Center, column_gap: Val::Px(9.0), ..default() }).with_children(|r| {
                spawn_head_icon(r, row.color, 20.0);
                let color = if row.me { Color::srgb(1.0, 0.95, 0.7) } else { Color::srgb(0.95, 0.95, 0.95) };
                r.spawn((Node { flex_grow: 1.0, ..default() }, Text::new(row.nick.clone()), fonts.text(16.0), TextColor(color), crate::lang::Verbatim));
                if !row.tag.is_empty() {
                    r.spawn((Text::new(row.tag), fonts.text(12.0), TextColor(Color::srgb(0.6, 0.6, 0.65))));
                }
                if let Some(s) = row.signal {
                    spawn_bars(r, s);
                }
            });
        }
    });
    *shown = Some(list);
}

/// Значок головы игрока: круг его цвета с двумя тёмными глазами. Для списка и карт.
pub fn spawn_head_icon(parent: &mut ChildSpawnerCommands, color: Color, size: f32) {
    let eye = (size * 0.16).max(2.0);
    parent
        .spawn((
            Node {
                width: Val::Px(size),
                height: Val::Px(size),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                column_gap: Val::Px(size * 0.14),
                border: UiRect::all(Val::Px((size * 0.06).max(1.0))),
                border_radius: BorderRadius::MAX,
                ..default()
            },
            BackgroundColor(color),
            BorderColor::all(Color::srgba(0.0, 0.0, 0.0, 0.45)),
        ))
        .with_children(|h| {
            for _ in 0..2 {
                h.spawn((
                    Node { width: Val::Px(eye), height: Val::Px(eye * 1.5), margin: UiRect::bottom(Val::Px(size * 0.05)), border_radius: BorderRadius::MAX, ..default() },
                    BackgroundColor(Color::srgb(0.06, 0.06, 0.08)),
                ));
            }
        });
}

fn spawn_bars(parent: &mut ChildSpawnerCommands, s: Signal) {
    let (lit, color) = s.bars();
    parent.spawn(Node { align_items: AlignItems::FlexEnd, column_gap: Val::Px(2.0), height: Val::Px(14.0), ..default() }).with_children(|b| {
        for i in 0..3 {
            b.spawn((
                Node { width: Val::Px(4.0), height: Val::Px(6.0 + 4.0 * i as f32), border_radius: BorderRadius::all(Val::Px(1.0)), ..default() },
                BackgroundColor(if i < lit { color } else { BAR_OFF }),
            ));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signal_follows_ping() {
        assert_eq!(signal(None), Signal::Unknown);
        assert_eq!(signal(Some(0)), Signal::Good);
        assert_eq!(signal(Some(100)), Signal::Good);
        assert_eq!(signal(Some(101)), Signal::Medium);
        assert_eq!(signal(Some(250)), Signal::Medium);
        assert_eq!(signal(Some(900)), Signal::Poor);
        assert_eq!(Signal::Good.bars().0, 3);
        assert_eq!(Signal::Medium.bars().0, 2);
        assert_eq!(Signal::Poor.bars().0, 1);
    }
}
