//! Ники над головами других игроков (Prerelease 4.2, этап 3).
//!
//! Белый текст с тенью над макушкой фигуры (`Avatar`), точка над головой переводится на экран, как
//! у значка паузы (`visible::pause_badges`): значок паузы ставится выше ника.
//! - Шрифт — Sixtyfour терминала (`death_system::TermFont`), если ник весь из латиницы: в нём нет
//!   кириллицы, поэтому русский ник — шрифтом игры DreamoreMono.
//! - Вплотную (`NEAR`) ник прячется, чтобы не закрывать экран; дальше `FADE_FROM` бледнеет и после
//!   `FAR` пропадает — без мусора на экране.
//! - Ник не переводится (`lang::Verbatim`).

use super::avatar::Avatar;
use super::Peers;
use crate::menu::Screen;
use crate::player::PlayerCamera;
use bevy::prelude::*;
use std::collections::HashMap;

pub struct NameplatePlugin;

impl Plugin for NameplatePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, plates.after(super::tick));
    }
}

/// Низ ника над ступнями стоящей фигуры, м (макушка около 1,84).
pub const UP: f32 = 1.97;
/// Ближе ник не показывается, м.
pub const NEAR: f32 = 1.3;
const FADE_FROM: f32 = 30.0;
pub const FAR: f32 = 45.0;
/// Ширина рамки, внутри которой ник по центру (логические px).
const BOX_W: f32 = 640.0;

/// Видно ли ник на этом расстоянии от камеры и насколько (0..1).
pub fn alpha(dist: f32) -> f32 {
    if !(NEAR..FAR).contains(&dist) {
        return 0.0;
    }
    1.0 - ((dist - FADE_FROM) / (FAR - FADE_FROM)).clamp(0.0, 1.0)
}

/// Размер шрифта ника (логические px) при высоте окна `h` (логические px).
pub fn font_px(h: f32) -> f32 {
    (h * 0.017).clamp(10.0, 24.0).round()
}

/// Высота строки ника на экране (логические px): на столько выше ставится значок паузы.
pub fn line_px(h: f32) -> f32 {
    (font_px(h) * 1.35).round()
}

/// Ник целиком из латиницы и знаков ASCII — Sixtyfour его покажет.
pub fn latin(nick: &str) -> bool {
    nick.chars().all(|c| c == ' ' || c.is_ascii_graphic())
}

/// Точка над головой фигуры: присед опускает ник вместе с головой.
pub fn anchor(feet: Vec3, crouch: f32) -> Vec3 {
    feet + Vec3::Y * (UP - super::body::CROUCH_DROP * crouch.clamp(0.0, 1.0))
}

#[derive(Component)]
struct Plate {
    id: u32,
    nick: String,
}

#[derive(Component)]
struct PlateText;

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn plates(
    mut commands: Commands,
    peers: Res<Peers>,
    screen: Res<Screen>,
    time: Res<Time<Real>>,
    (fonts, term): (Res<crate::style::Fonts>, Option<Res<crate::death_system::TermFont>>),
    window: Query<&Window, With<bevy::window::PrimaryWindow>>,
    camera: Query<(&Camera, &GlobalTransform), With<PlayerCamera>>,
    avatars: Query<(&Avatar, &GlobalTransform)>,
    mut plates: Query<(Entity, &Plate, &mut Node, &Children)>,
    mut texts: Query<&mut TextColor, With<PlateText>>,
) {
    let now = time.elapsed_secs_f64();
    let Ok(window) = window.single() else {
        return;
    };
    let h = window.height();
    // Где и насколько ярко показать ник каждой фигуры.
    let mut want: HashMap<u32, (String, Vec2, f32)> = HashMap::new();
    if let (Ok((cam, cam_tf)), Screen::Playing) = (camera.single(), *screen) {
        for (a, tf) in &avatars {
            let Some(p) = peers.list.get(&a.id) else {
                continue;
            };
            let pose = p.pose(now);
            // Умер — ник пропадает вместе с фигурой (она растворяется), вернётся после возрождения.
            if pose.is_some_and(|p| p.dead) {
                continue;
            }
            let crouch = pose.map_or(0.0, |p| p.crouch);
            let top = anchor(tf.translation(), crouch);
            let k = alpha(top.distance(cam_tf.translation()));
            if k <= 0.0 {
                continue;
            }
            if let Some(at) = crate::inventory::ui::to_screen(window, cam, cam_tf, top) {
                want.insert(a.id, (p.nick.clone(), at, k));
            }
        }
    }
    let sf = window.scale_factor();
    let line = line_px(h);
    let place = |node: &mut Node, at: Vec2| {
        let left = ((at.x - BOX_W * 0.5) * sf).round() / sf;
        let top = ((at.y - line) * sf).round() / sf;
        node.left = Val::Px(left);
        node.top = Val::Px(top);
    };
    let mut placed: Vec<u32> = Vec::new();
    for (e, plate, mut node, children) in &mut plates {
        match want.get(&plate.id) {
            Some((nick, at, k)) if *nick == plate.nick => {
                place(&mut node, *at);
                for c in children.iter() {
                    if let Ok(mut col) = texts.get_mut(c) {
                        let c2 = TextColor(Color::WHITE.with_alpha(*k));
                        col.set_if_neq(c2);
                    }
                }
                placed.push(plate.id);
            }
            // Игрок ушёл, отошёл, подошёл вплотную или сменил ник — ник убирается (новый появится сам).
            _ => commands.entity(e).despawn(),
        }
    }
    for (id, (nick, at, k)) in want.into_iter().filter(|(id, _)| !placed.contains(id)) {
        let font = match &term {
            Some(t) if latin(&nick) => t.0.clone(),
            _ => fonts.body.clone(),
        };
        let mut node = Node { position_type: PositionType::Absolute, width: Val::Px(BOX_W), height: Val::Px(line), justify_content: JustifyContent::Center, align_items: AlignItems::End, ..default() };
        place(&mut node, at);
        commands
            .spawn((Plate { id, nick: nick.clone() }, node, Pickable::IGNORE, GlobalZIndex(4)))
            .with_children(|b| {
                b.spawn((
                    PlateText,
                    Text::new(nick),
                    TextFont { font: font.into(), font_size: font_px(h).into(), ..default() },
                    TextColor(Color::WHITE.with_alpha(k)),
                    TextShadow { offset: Vec2::splat(1.0), color: Color::BLACK.with_alpha(0.7 * k) },
                    crate::lang::Verbatim,
                    Pickable::IGNORE,
                ));
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shown_at_normal_distance_hidden_up_close_and_far() {
        assert_eq!(alpha(0.5), 0.0, "вплотную не видно");
        assert_eq!(alpha(NEAR - 0.01), 0.0);
        assert_eq!(alpha(3.0), 1.0);
        assert_eq!(alpha(FADE_FROM), 1.0);
        assert!((0.0..1.0).contains(&alpha((FADE_FROM + FAR) * 0.5)));
        assert_eq!(alpha(FAR + 1.0), 0.0);
    }

    #[test]
    fn font_by_alphabet_and_anchor_over_head() {
        assert!(latin("Bob_42") && latin("Big Cat"));
        assert!(!latin("Сергей") && !latin("Bob Кот"));
        let a = anchor(Vec3::ZERO, 0.0);
        assert!(a.y > 1.85 && a.y < 2.05, "над макушкой: {a}");
        assert!(anchor(Vec3::ZERO, 1.0).y < a.y - 0.2, "присел — ник ниже");
        assert!(font_px(1080.0) >= 14.0 && font_px(200.0) >= 10.0);
    }
}
