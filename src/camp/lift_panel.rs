//! Панель лифта: пиксельное окошко справа. Сверху циферблат с номером остановки (0 — поверхность,
//! 1 — первый этаж шахты) и делениями дугой (вид как до Prerelease Patch, 2026-12-11).
//! Под циферблатом стрелка вверх (к поверхности) и вниз (вглубь)
//! в цветах стрелки над головой. Открывается на E в клетке,
//! мышь на это время свободна, ходить можно. Через `GO_AFTER` секунд после выбора (или сразу на E)
//! лифт едет, а окошко пропадает.

use super::{Cage, Ride, STOPS, in_cage};
use crate::player::Player;
use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::window::PrimaryWindow;

/// Рисунок окошка в пикселях и точек экрана на пиксель.
const W: i32 = 44;
const H: i32 = 92;
const PX: f32 = 4.0;
/// Отступ от правого края экрана (левее миникарты и шкал).
const MARGIN: f32 = 320.0;
/// Через столько секунд после последнего нажатия лифт едет сам.
const GO_AFTER: f32 = 1.2;
/// Кнопки (x, y, ширина, высота) в пикселях рисунка.
const UP: [i32; 4] = [9, 42, 26, 22];
const DOWN: [i32; 4] = [9, 66, 26, 22];

#[derive(Resource, Default)]
pub struct LiftPanel {
    pub open: bool,
    /// Выбранная остановка.
    pub want: usize,
    /// Сколько ждать до отправления (если выбор изменился).
    wait: f32,
    /// Отправиться сейчас (E).
    go: bool,
    /// Нажатая кнопка (вверх — true) и сколько ей ещё гореть.
    pressed: Option<(bool, f32)>,
    /// Где клетка (остановка), когда окно открыли.
    here: usize,
    /// Что нарисовано.
    drawn: Option<(usize, usize, Option<bool>)>,
}

impl LiftPanel {
    pub fn show(&mut self, stop: usize) {
        *self = LiftPanel { open: true, want: stop, here: stop, ..default() };
    }

    /// Стрелка вверх — ближе к поверхности (номер меньше), вниз — глубже (номер больше).
    fn press(&mut self, up: bool) {
        let next = if up { self.want.saturating_sub(1) } else { (self.want + 1).min(STOPS - 1) };
        self.pressed = Some((up, 0.15));
        if next != self.want {
            self.want = next;
            self.wait = GO_AFTER;
        }
    }
}

#[derive(Component)]
struct PanelNode;

pub struct LiftPanelPlugin;

impl Plugin for LiftPanelPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LiftPanel>()
            .add_systems(Startup, spawn)
            .add_systems(PreUpdate, input.after(bevy::input::InputSystems))
            .add_systems(Update, (depart.run_if(crate::menu::playing).before(super::ride), draw).chain());
    }
}

/// Окно открыто: мышь свободна, камера стоит (ходить можно).
pub fn closed(p: Option<Res<LiftPanel>>) -> bool {
    p.is_none_or(|p| !p.open)
}

fn spawn(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let mut img = Image::new(
        Extent3d { width: W as u32, height: H as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        picture(0, 0, None),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    img.sampler = ImageSampler::nearest();
    commands.spawn((
        PanelNode,
        ImageNode::new(images.add(img)),
        Node { position_type: PositionType::Absolute, width: Val::Px(W as f32 * PX), height: Val::Px(H as f32 * PX), ..default() },
        GlobalZIndex(6),
        Visibility::Hidden,
    ));
}

/// Левый верхний угол окошка на экране.
fn corner(w: &Window) -> Vec2 {
    Vec2::new(w.width() - MARGIN - W as f32 * PX, (w.height() - H as f32 * PX) * 0.5).floor()
}

fn inside(b: [i32; 4], p: Vec2) -> bool {
    let (x, y) = (p.x.floor() as i32, p.y.floor() as i32);
    x >= b[0] && y >= b[1] && x < b[0] + b[2] && y < b[1] + b[3]
}

/// Пока окно открыто, клики и E/Tab/Esc — его: забираем раньше инструментов, инвентаря и паузы.
fn input(
    mut panel: ResMut<LiftPanel>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    screen: Res<crate::menu::Screen>,
    chat: Res<crate::chat::ChatState>,
    window: Query<&Window, With<PrimaryWindow>>,
) {
    if !panel.open || chat.open || *screen != crate::menu::Screen::Playing {
        return;
    }
    if mouse.just_pressed(MouseButton::Left)
        && let Ok(w) = window.single()
        && let Some(c) = w.cursor_position()
    {
        let p = (c - corner(w)) / PX;
        if inside(UP, p) {
            panel.press(true);
        } else if inside(DOWN, p) {
            panel.press(false);
        }
    }
    mouse.reset(MouseButton::Left);
    mouse.reset(MouseButton::Right);
    if keys.just_pressed(KeyCode::ArrowUp) {
        panel.press(true);
    }
    if keys.just_pressed(KeyCode::ArrowDown) {
        panel.press(false);
    }
    if keys.just_pressed(KeyCode::KeyE) {
        panel.go = true;
    }
    if keys.just_pressed(KeyCode::Escape) || keys.just_pressed(KeyCode::Tab) {
        panel.open = false;
    }
    for k in [KeyCode::KeyE, KeyCode::Escape, KeyCode::Tab] {
        keys.clear_just_pressed(k);
    }
}

/// Отправление: по E или чуть погодя после выбора. Вышел из клетки — окно закрывается.
fn depart(
    time: Res<Time>,
    mut panel: ResMut<LiftPanel>,
    mut ride: ResMut<Ride>,
    ui: Res<crate::inventory::InventoryUi>,
    cages: Query<(&Cage, &Transform), Without<Player>>,
    player: Query<&Transform, With<Player>>,
) {
    let dt = time.delta_secs();
    if let Some((_, left)) = &mut panel.pressed {
        *left -= dt;
        if *left <= 0.0 {
            panel.pressed = None;
        }
    }
    if !panel.open {
        return;
    }
    let (Ok((c, tf)), Ok(p)) = (cages.single(), player.single()) else {
        panel.open = false;
        return;
    };
    if ui.open || ride.active || !in_cage(p.translation, tf.translation) {
        panel.open = false;
        return;
    }
    let go = std::mem::take(&mut panel.go);
    if panel.want == ride.stop {
        // Выбрана та же остановка: E просто закрывает окно.
        panel.open = !go;
        return;
    }
    panel.wait -= dt;
    if go || panel.wait <= 0.0 {
        panel.open = false;
        ride.start(c, tf.translation.y, panel.want, true);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw(
    mut panel: ResMut<LiftPanel>,
    screen: Res<crate::menu::Screen>,
    death: Res<crate::death_system::DeathState>,
    window: Query<&Window, With<PrimaryWindow>>,
    mut node: Query<(&ImageNode, &mut Node, &mut Visibility), With<PanelNode>>,
    mut images: ResMut<Assets<Image>>,
) {
    let (Ok((image, mut node, mut vis)), Ok(w)) = (node.single_mut(), window.single()) else {
        return;
    };
    if !death.alive() {
        panel.open = false;
    }
    let show = *screen == crate::menu::Screen::Playing && death.alive() && panel.open;
    vis.set_if_neq(if show { Visibility::Inherited } else { Visibility::Hidden });
    if !show {
        return;
    }
    let at = corner(w);
    let (left, top) = (Val::Px(at.x), Val::Px(at.y));
    if node.left != left || node.top != top {
        node.left = left;
        node.top = top;
    }
    let state = (panel.want, panel.here, panel.pressed.map(|p| p.0));
    if panel.drawn == Some(state) {
        return;
    }
    panel.drawn = Some(state);
    if let Some(mut img) = images.get_mut(&image.image) {
        img.data = Some(picture(state.0, state.1, state.2));
    }
}

// ---------- Рисунок ----------

type Rgb = [u8; 3];
/// Цвета стрелки над головой: верх, бок, тень.
const TOP: Rgb = [255, 231, 129];
const FACE: Rgb = [255, 206, 92];
const SIDE: Rgb = [206, 162, 69];
const DARK: Rgb = [170, 129, 56];

const DIGITS: [[&str; 7]; 10] = [
    ["01110", "10001", "10001", "10001", "10001", "10001", "01110"],
    ["00100", "01100", "00100", "00100", "00100", "00100", "01110"],
    ["01110", "10001", "00001", "00110", "01000", "10000", "11111"],
    ["11110", "00001", "00001", "01110", "00001", "00001", "11110"],
    ["00010", "00110", "01010", "10010", "11111", "00010", "00010"],
    ["11111", "10000", "11110", "00001", "00001", "10001", "01110"],
    ["00110", "01000", "10000", "11110", "10001", "10001", "01110"],
    ["11111", "00001", "00010", "00100", "01000", "01000", "01000"],
    ["01110", "10001", "10001", "01110", "10001", "10001", "01110"],
    ["01110", "10001", "10001", "01111", "00001", "00010", "01100"],
];

struct Canvas(Vec<u8>);

impl Canvas {
    fn set(&mut self, x: i32, y: i32, c: Rgb) {
        if x >= 0 && y >= 0 && x < W && y < H {
            let i = ((y * W + x) * 4) as usize;
            self.0[i..i + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
        }
    }

    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: Rgb) {
        for j in y..y + h {
            for i in x..x + w {
                self.set(i, j, c);
            }
        }
    }
}

/// Стрелка 16×14 в той же форме, что над головой. `None` — мимо.
fn in_arrow(x: i32, y: i32) -> bool {
    // Остриё — первые 8 строк, дальше ножка.
    let (dx, half) = ((2 * x - 15).abs(), if y < 8 { 2 * y + 1 } else { 5 });
    (0..14).contains(&y) && dx <= half
}

fn arrow(c: &mut Canvas, b: [i32; 4], up: bool, pressed: bool, usable: bool) {
    let (x0, y0) = (b[0] + 5, b[1] + 3 + pressed as i32 * 2);
    let fade = |k: Rgb| if usable { k } else { let g = ((k[0] as u32 + k[1] as u32 + k[2] as u32) / 8) as u8; [g, g, g] };
    let row = |y: i32| if up { y } else { 13 - y };
    // Толщина снизу (нажатая — без неё), потом лицо с бликом сверху.
    for d in (0..if pressed { 1 } else { 4 }).rev() {
        for y in 0..14 {
            for x in 0..16 {
                if in_arrow(x, row(y)) {
                    let col = match d {
                        0 if !in_arrow(x, row(y - 1)) => TOP,
                        0 => FACE,
                        3 => DARK,
                        _ => SIDE,
                    };
                    c.set(x0 + x, y0 + y + d, fade(col));
                }
            }
        }
    }
}

/// Окошко: выбрана остановка `n`, клетка стоит на `here`; `pressed` — какая стрелка нажата (вверх — true).
fn picture(n: usize, here: usize, pressed: Option<bool>) -> Vec<u8> {
    let mut c = Canvas(vec![0; (W * H * 4) as usize]);
    // Железная плашка, как у хотбара: тёмный контур, светлая кромка, срезанные углы, заклёпки.
    let (edge, light, body, deep) = ([18, 19, 23], [91, 97, 108], [59, 64, 72], [43, 46, 53]);
    c.rect(1, 0, W - 2, H, edge);
    c.rect(0, 1, W, H - 2, edge);
    c.rect(1, 1, W - 2, H - 2, light);
    c.rect(2, 2, W - 3, H - 3, deep);
    c.rect(2, 2, W - 4, H - 4, body);
    for (x, y) in [(4, 4), (W - 6, 4), (4, H - 6), (W - 6, H - 6)] {
        c.rect(x, y, 2, 2, deep);
        c.set(x, y, light);
    }
    // Циферблат как до Prerelease Patch (пользователю новый вид со шкалой не понравился):
    // латунное кольцо, тёмное стекло, деления по остановкам дугой сверху, выбранная горит.
    let _ = here;
    let (cx, cy) = (W as f32 * 0.5, 22.0);
    for y in 0..40 {
        for x in 0..W {
            let d = Vec2::new(x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
            let col = match d.length() {
                r if r < 13.5 => [22, 20, 24],
                r if r < 16.0 => if d.y + d.x < 0.0 { FACE } else { SIDE },
                r if r < 17.0 => edge,
                _ => continue,
            };
            c.set(x, y, col);
        }
    }
    for s in 0..STOPS {
        let t = s as f32 / (STOPS - 1).max(1) as f32 * 2.0 - 1.0;
        let a = t * 1.1;
        let p = Vec2::new(cx + a.sin() * 11.0 - 1.0, cy - a.cos() * 11.0 - 1.0).round();
        c.rect(p.x as i32, p.y as i32, 2, 2, if s == n { TOP } else { [92, 66, 34] });
    }
    for (j, line) in DIGITS[n.min(9)].iter().enumerate() {
        for (i, ch) in line.bytes().enumerate() {
            if ch == b'1' {
                c.rect(cx as i32 - 5 + i as i32 * 2, 18 + j as i32 * 2 - 1, 2, 2, TOP);
            }
        }
    }
    // Кнопки: утопленные гнёзда со стрелками.
    for (b, up) in [(UP, true), (DOWN, false)] {
        c.rect(b[0], b[1], b[2], b[3], edge);
        c.rect(b[0] + 1, b[1] + 1, b[2] - 1, b[3] - 1, light);
        c.rect(b[0] + 1, b[1] + 1, b[2] - 2, b[3] - 2, deep);
        let usable = if up { n > 0 } else { n + 1 < STOPS };
        arrow(&mut c, b, up, pressed == Some(up), usable);
    }
    c.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrows_follow_real_direction() {
        let mut p = LiftPanel::default();
        // С поверхности на первый этаж шахты — стрелка вниз.
        p.show(0);
        p.press(true);
        assert_eq!((p.want, p.wait), (0, 0.0));
        p.press(false);
        assert_eq!(p.want, 1);
        for _ in 0..10 {
            p.press(false);
        }
        assert_eq!(p.want, STOPS - 1);
        assert!(p.wait > 0.0);
        p.press(true);
        assert_eq!(p.want, STOPS - 2);
    }

    #[test]
    fn picture_fits() {
        for n in 0..STOPS {
            assert_eq!(picture(n, 0, Some(true)).len(), (W * H * 4) as usize);
        }
    }
}
