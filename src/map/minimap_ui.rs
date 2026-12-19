//! Миникарта в правом верхнем углу, под ней шкалы: картинка, рамка, стрелка игрока, метки, координаты, кнопки + и −.

use super::compose::{View, clamp_to_frame, compose_smooth, world_to_screen};
use super::data::{Layer, MapData, biome_at, biome_name};
use super::waypoints::{ICON, Icons, Waypoints};
use super::{Arrow, MapStats, MapUi, arrow_frame, map_image};
use crate::death_system::DeathState;
use crate::menu::Screen;
use crate::player::Player;
use crate::save::Settings;
use crate::style::Fonts;
use bevy::prelude::*;
use bevy::window::{CursorOptions, PrimaryWindow};

/// Сторона карты и рамка вокруг неё, пикселей рисунка.
pub const SIZE: u32 = 128;
const FRAME: u32 = 4;
/// Картинка карты во столько раз мельче пикселей рамки, цвета соседних блоков смешаны (`compose_smooth`).
const RES: u32 = 2;
/// Отступы от краёв экрана, точки.
const RIGHT: f32 = 16.0;
const TOP: f32 = 16.0;
pub const ZOOMS: [f32; 4] = [0.5, 1.0, 2.0, 4.0];
/// Поворот карты пересчитывается через столько радиан.
const TURN: f32 = 0.02;
const VOID: [u8; 4] = [8, 9, 12, 150];
const BUTTON: u32 = 11;
const TEXT_H: f32 = 40.0;
/// Шкалы под картой: зазор под подписью и сколько места слева от здоровья занимает веер.
const GAUGES_GAP: f32 = 12.0;

#[derive(Component)]
pub struct MiniRoot;
#[derive(Component)]
pub struct MiniMap;
#[derive(Component)]
pub struct MiniFrame;
#[derive(Component)]
pub struct MiniButton(pub i32);
/// Строка подписи под рамкой.
#[derive(Component)]
pub struct MiniCaption;
#[derive(Component)]
pub struct MiniText;
#[derive(Component)]
pub struct MiniIcon(u32);
/// Буква компаса у края карты: 0 — север, 1 — восток, 2 — юг, 3 — запад.
#[derive(Component)]
pub struct MiniCompass(u8);

/// Ночь на поверхности: 0 — день, 1 — глубокая ночь (сумерки плавно).
pub fn night_k(time: f32) -> f32 {
    use crate::sky::{CYCLE_SECS, DAY_SECS};
    let t = time.rem_euclid(CYCLE_SECS);
    let fall = ((t - (DAY_SECS - 60.0)) / 90.0).clamp(0.0, 1.0);
    let rise = ((CYCLE_SECS - t) / 60.0).clamp(0.0, 1.0);
    let k = fall.min(rise);
    k * k * (3.0 - 2.0 * k)
}

/// Тёплое пятно света на карте: `at` — точка рисунка, `r` — радиус в пикселях, `a` — сила.
fn glow(buf: &mut [u8], at: Vec2, r: f32, a: f32) {
    let n = ((buf.len() / 4) as f32).sqrt().round() as i32;
    let (x0, x1) = (((at.x - r).floor() as i32).max(0), ((at.x + r).ceil() as i32).min(n - 1));
    let (y0, y1) = (((at.y - r).floor() as i32).max(0), ((at.y + r).ceil() as i32).min(n - 1));
    for y in y0..=y1 {
        for x in x0..=x1 {
            let d = Vec2::new(x as f32 + 0.5, y as f32 + 0.5).distance(at) / r;
            if d >= 1.0 {
                continue;
            }
            let i = ((y * n + x) * 4) as usize;
            if buf[i + 3] == 0 {
                continue;
            }
            // Ступенями, как свет в игре: ядро, середина, край.
            let k = a * if d < 0.35 { 1.0 } else if d < 0.7 { 0.6 } else { 0.3 };
            for (c, warm) in [255.0f32, 196.0, 112.0].into_iter().enumerate() {
                let v = buf[i + c] as f32;
                buf[i + c] = (v + (warm - v) * k).round() as u8;
            }
        }
    }
}

/// Что нарисовано и где кнопки (точки экрана).
#[derive(Resource, Default)]
pub struct MiniView {
    drawn: Option<(View, u64, u64)>,
    buf: Vec<u8>,
    /// Точек на пиксель рисунка, круглая ли рамка.
    laid: Option<(f32, bool)>,
    frames: [Handle<Image>; 2],
    /// Зоны кнопок −, +; пусто, когда карта не видна.
    pub buttons: Option<[Rect; 2]>,
    icons_ok: bool,
}

/// Рамка: тёмная, внутри тонкая светлая линия.
fn frame_image(round: bool) -> Image {
    let n = SIZE + FRAME * 2;
    let mut px = vec![[0u8; 4]; (n * n) as usize];
    let c = n as f32 * 0.5;
    for y in 0..n {
        for x in 0..n {
            // Сколько пикселей от внешнего края рамки внутрь.
            let d = if round {
                (c - Vec2::new(x as f32 + 0.5 - c, y as f32 + 0.5 - c).length()).ceil() as i32 - 1
            } else {
                x.min(y).min(n - 1 - x).min(n - 1 - y) as i32
            };
            px[(y * n + x) as usize] = match d {
                0..=2 => [0x10, 0x10, 0x10, 255],
                3 => [0x5c, 0x62, 0x68, 255],
                _ => [0; 4],
            };
        }
    }
    map_image(UVec2::splat(n), px.concat())
}

fn button_image(plus: bool) -> Image {
    let n = BUTTON;
    let mut px = vec![[0x10, 0x10, 0x10, 255]; (n * n) as usize];
    for y in 1..n - 1 {
        for x in 1..n - 1 {
            let bar = (y == 5 && (3..8).contains(&x)) || (plus && x == 5 && (3..8).contains(&y));
            px[(y * n + x) as usize] = if bar { [255; 4] } else { [0x2a, 0x2d, 0x32, 255] };
        }
    }
    map_image(UVec2::splat(n), px.concat())
}

pub fn spawn(mut commands: Commands, mut images: ResMut<Assets<Image>>, mut view: ResMut<MiniView>, fonts: Res<Fonts>) {
    view.frames = [images.add(frame_image(false)), images.add(frame_image(true))];
    let blank = images.add(map_image(UVec2::splat(SIZE * RES), vec![0; (SIZE * SIZE * RES * RES * 4) as usize]));
    let abs = || Node { position_type: PositionType::Absolute, ..default() };
    commands.spawn((MiniRoot, abs(), GlobalZIndex(4), Pickable::IGNORE, Visibility::Hidden)).with_children(|r| {
        r.spawn((MiniMap, abs(), ImageNode::new(blank), Pickable::IGNORE));
        r.spawn((MiniFrame, abs(), ImageNode::new(view.frames[0].clone()), ZIndex(1), Pickable::IGNORE));
        r.spawn((Arrow::Mini, abs(), ImageNode::default(), ZIndex(3), Pickable::IGNORE));
        for (k, plus) in [(-1, false), (1, true)] {
            r.spawn((MiniButton(k), abs(), ImageNode::new(images.add(button_image(plus))), ZIndex(1)));
        }
        for (i, letter) in ["С", "В", "Ю", "З"].into_iter().enumerate() {
            r.spawn((
                MiniCompass(i as u8),
                Node { position_type: PositionType::Absolute, justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..default() },
                ZIndex(2),
                Pickable::IGNORE,
            ))
            .with_children(|c| {
                c.spawn((
                    Text::new(letter),
                    fonts.text(13.0),
                    TextColor(if i == 0 { Color::srgb(1.0, 0.35, 0.3) } else { Color::srgba(1.0, 1.0, 1.0, 0.85) }),
                    TextShadow { offset: Vec2::splat(1.0), color: Color::BLACK },
                    Pickable::IGNORE,
                ));
            });
        }
        let row = Node { justify_content: JustifyContent::Center, align_items: AlignItems::FlexStart, ..abs() };
        r.spawn((MiniCaption, row, Pickable::IGNORE)).with_children(|c| {
            c.spawn((
                MiniText,
                Text::new(""),
                fonts.text(15.0),
                TextLayout { justify: Justify::Center, linebreak: LineBreak::NoWrap },
                TextColor(Color::WHITE),
                Node { padding: UiRect::axes(Val::Px(6.0), Val::Px(2.0)), ..default() },
                BackgroundColor(Color::srgba(0.063, 0.063, 0.063, 0.72)),
                Pickable::IGNORE,
            ));
        });
    });
}

/// Точек интерфейса на пиксель рисунка: целое число физических точек.
fn art_scale(w: &Window, s: &Settings) -> f32 {
    let auto = (w.physical_height() as f32 / 540.0).round().max(1.0);
    let k = if s.minimap_scale == 0 { auto } else { s.minimap_scale as f32 };
    k / w.scale_factor()
}

/// Под подписью координат (или в углу без карты): верх, отступ справа, ширина карты, точек на пиксель рисунка.
/// Сюда встаёт сейсмограф Дюн, шкалы HUD уходят ниже на `dunes::seismo::SeismoStrip::reserved`.
pub fn below_caption(w: &Window, s: &Settings) -> (f32, f32, f32, f32) {
    let k = art_scale(w, s);
    let side = (SIZE + FRAME * 2) as f32 * k;
    let top = if s.minimap_enabled { TOP + side + 3.0 + TEXT_H } else { TOP };
    (top, RIGHT, side, k)
}

fn place(n: &mut Node, x: f32, y: f32, w: f32, h: f32) {
    n.left = Val::Px(x);
    n.top = Val::Px(y);
    n.width = Val::Px(w);
    n.height = Val::Px(h);
}

/// Видна ли карта, раскладка под размер окна, зоны кнопок.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub fn layout(
    settings: Res<Settings>,
    (screen, death, ui, strip): (Res<Screen>, Res<DeathState>, Res<MapUi>, Res<crate::dunes::seismo::SeismoStrip>),
    window: Query<(&Window, &CursorOptions), With<PrimaryWindow>>,
    mut view: ResMut<MiniView>,
    mut root: Query<(&mut Node, &mut Visibility), With<MiniRoot>>,
    mut parts: Query<
        (&mut Node, Option<&MiniMap>, Option<&MiniFrame>, Option<&MiniButton>, Option<&MiniCaption>, &mut Visibility),
        (Without<MiniRoot>, Or<(With<MiniMap>, With<MiniFrame>, With<MiniButton>, With<MiniCaption>)>),
    >,
    mut frame: Query<&mut ImageNode, With<MiniFrame>>,
    mut gauges: Query<
        &mut Node,
        (With<crate::hud::EffectRow>, Without<MiniRoot>, Without<MiniMap>, Without<MiniFrame>, Without<MiniButton>, Without<MiniCaption>),
    >,
) {
    let (Ok((w, cursor)), Ok((mut node, mut vis))) = (window.single(), root.single_mut()) else {
        return;
    };
    let on = settings.minimap_enabled && *screen == Screen::Playing && death.alive() && !ui.busy();
    vis.set_if_neq(if on { Visibility::Inherited } else { Visibility::Hidden });
    let k = art_scale(w, &settings);
    let side = (SIZE + FRAME * 2) as f32 * k;
    let left = ((w.width() - RIGHT - side) * w.scale_factor()).floor() / w.scale_factor();
    let b = BUTTON as f32 * k;
    let at = |i: usize| Vec2::new(-b - 2.0 * k, (i as f32) * (b + 2.0 * k));
    if view.laid != Some((k, settings.minimap_round)) {
        view.laid = Some((k, settings.minimap_round));
        view.drawn = None;
        view.icons_ok = false;
        for (mut n, map, fr, button, text, _) in &mut parts {
            if map.is_some() {
                place(&mut n, FRAME as f32 * k, FRAME as f32 * k, SIZE as f32 * k, SIZE as f32 * k);
            } else if fr.is_some() {
                place(&mut n, 0.0, 0.0, side, side);
            } else if let Some(MiniButton(d)) = button {
                let p = at((*d < 0) as usize);
                place(&mut n, p.x, p.y, b, b);
            } else if text.is_some() {
                // Шире рамки: длинные координаты не переносятся.
                place(&mut n, -60.0, side + 3.0, side + 120.0, TEXT_H);
            }
        }
        for mut i in &mut frame {
            i.image = view.frames[settings.minimap_round as usize].clone();
        }
    }
    let want = Val::Px(left);
    if node.left != want {
        place(&mut node, left, TOP, side, side);
    } else if node.width != Val::Px(side) {
        node.width = Val::Px(side);
        node.height = Val::Px(side);
    }
    // Кружки эффектов — под картой, от её правого края влево; без карты — в углу.
    for mut g in &mut gauges {
        let (top, right) = if settings.minimap_enabled { (TOP + side + 3.0 + TEXT_H + GAUGES_GAP + strip.reserved, RIGHT) } else { (TOP + strip.reserved, RIGHT) };
        if g.top != Val::Px(top) || g.right != Val::Px(right) {
            g.top = Val::Px(top);
            g.right = Val::Px(right);
        }
    }
    // Кнопки нажимаются и видны только со свободной мышью.
    let free = on && (cursor.visible || crate::shot::active());
    for (_, _, _, button, _, mut v) in &mut parts {
        if button.is_some() {
            v.set_if_neq(if free { Visibility::Inherited } else { Visibility::Hidden });
        }
    }
    let rect = |i: usize| {
        let p = Vec2::new(left, TOP) + at(i);
        Rect::from_corners(p, p + b)
    };
    // Порядок: минус, плюс.
    view.buttons = free.then(|| [rect(1), rect(0)]);
}

/// Следующий уровень масштаба.
pub fn step_zoom(z: f32, d: i32) -> f32 {
    let i = ZOOMS.iter().position(|q| *q >= z - 1e-3).unwrap_or(1) as i32;
    ZOOMS[(i + d).clamp(0, ZOOMS.len() as i32 - 1) as usize]
}

/// Картинка, стрелка, метки и подписи.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub fn draw(
    mut commands: Commands,
    (settings, map, points, arrows): (Res<Settings>, Res<MapData>, Res<Waypoints>, Res<super::Arrows>),
    mut view: ResMut<MiniView>,
    mut stats: ResMut<MapStats>,
    mut icons: ResMut<Icons>,
    mut images: ResMut<Assets<Image>>,
    root: Query<(Entity, &Visibility), With<MiniRoot>>,
    pic: Query<&ImageNode, (With<MiniMap>, Without<Arrow>)>,
    mut arrow: Query<(&Arrow, &mut Node, &mut ImageNode), Without<MiniIcon>>,
    mut marks: Query<(Entity, &MiniIcon, &mut Node, &mut Visibility), (Without<Arrow>, Without<MiniRoot>)>,
    mut text: Query<&mut Text, With<MiniText>>,
    player: Query<(&Player, &Transform)>,
    (cycle, lights, mut compass, mut lit): (
        Res<crate::sky::DayCycle>,
        Query<(&GlobalTransform, Option<&crate::qol::light_sources::LightSource>, Option<&PointLight>), Or<(With<crate::qol::light_sources::LightSource>, With<PointLight>)>>,
        Query<(&MiniCompass, &mut Node), (Without<Arrow>, Without<MiniIcon>, Without<MiniRoot>)>,
        Local<bool>,
    ),
) {
    let (Ok((root, vis)), Ok((p, tf)), Some((k, round))) = (root.single(), player.single(), view.laid) else {
        return;
    };
    // Метки могли поменяться, пока карта спрятана.
    if points.is_changed() {
        view.icons_ok = false;
    }
    if *vis == Visibility::Hidden {
        return;
    }
    let pos = tf.translation;
    let layer = Layer::at(pos);
    let angle = if settings.minimap_rotate { (p.yaw / TURN).round() * TURN } else { 0.0 };
    let v = View {
        layer,
        center: pos.xz(),
        px_per_block: settings.minimap_zoom,
        size: UVec2::splat(SIZE),
        angle,
        round,
        void: VOID,
    }
    .snapped();
    let same = view.drawn.is_some_and(|(d, rev, epoch)| d == v && epoch == map.epoch() && !v.touched(&map, rev));
    if !same {
        let mut buf = std::mem::take(&mut view.buf);
        let hi = View { size: UVec2::splat(SIZE * RES), px_per_block: v.px_per_block * RES as f32, ..v };
        compose_smooth(&map, &hi, &mut buf);
        stats.pixels += (SIZE * SIZE * RES * RES) as u64;
        view.buf = buf;
    }
    // Ночью (на поверхности) карта темнеет, а свет — фонари, факелы, костры, свет в руке —
    // видно тёплыми пятнами (просьба 2026-12-04). Рисунок без ночи остаётся в `view.buf`.
    let night = if layer == Layer::Surface { night_k(cycle.time) } else { 0.0 };
    if !same || night > 0.0 || *lit {
        *lit = night > 0.0;
        let mut out = view.buf.clone();
        if night > 0.0 {
            let mut dark = out.clone();
            super::worldmap_ui::night_tint(&mut dark);
            for (o, d) in out.iter_mut().zip(&dark) {
                *o = (*o as f32 + (*d as f32 - *o as f32) * night).round() as u8;
            }
            for (gt, src, pl) in &lights {
                let on = src.map_or(pl.is_some_and(|l| l.intensity > 0.0), |s| s.power > 0.0);
                let p = gt.translation();
                if !on || Layer::at(p) != layer || p.xz().distance(pos.xz()) > SIZE as f32 / v.px_per_block {
                    continue;
                }
                let r = (3.5 * v.px_per_block).clamp(2.5, 9.0) * RES as f32;
                glow(&mut out, world_to_screen(&v, p.xz()) * RES as f32, r, 0.85 * night);
            }
        }
        if let Ok(pic) = pic.single()
            && let Some(mut img) = images.get_mut(&pic.image)
            && let Some(d) = img.data.as_mut()
            && d.len() == out.len()
        {
            d.copy_from_slice(&out);
        }
    }
    let mid = (FRAME as f32 + SIZE as f32 * 0.5) * k;
    // Компас: буквы у края, поворачиваются вместе с картой (север мира — вверх при angle 0).
    let edge = SIZE as f32 * 0.5 - 7.0;
    let box_px = 14.0 * k;
    for (c, mut n) in &mut compass {
        let a = angle + c.0 as f32 * std::f32::consts::FRAC_PI_2;
        let dir = Vec2::new(a.sin(), -a.cos());
        let at = mid + dir * edge * k - box_px * 0.5;
        let (l, t) = (Val::Px(at.x.round()), Val::Px(at.y.round()));
        if n.left != l || n.top != t || n.width != Val::Px(box_px) {
            place(&mut n, at.x.round(), at.y.round(), box_px, box_px);
        }
    }
    if !same || view.drawn.is_some_and(|d| d.1 != map.rev()) {
        view.drawn = Some((v, map.rev(), map.epoch()));
    }
    for (a, mut n, mut img) in &mut arrow {
        if *a == Arrow::Mini {
            let h = arrows.0[arrow_frame(p.yaw - angle)].clone();
            if img.image != h {
                img.image = h;
            }
            let s = super::ARROW as f32 * k;
            if n.width != Val::Px(s) || n.left != Val::Px(mid - s * 0.5) {
                place(&mut n, mid - s * 0.5, mid - s * 0.5, s, s);
            }
        }
    }
    // Метки: значки создаются заново при изменении списка, места — каждый кадр.
    if !view.icons_ok {
        view.icons_ok = true;
        for (e, ..) in &marks {
            commands.entity(e).despawn();
        }
        commands.entity(root).with_children(|r| {
            for w in points.0.iter().filter(|w| w.visible) {
                let img = icons.get(&mut images, w.look());
                r.spawn((
                    MiniIcon(w.id),
                    Node { position_type: PositionType::Absolute, width: Val::Px(ICON * k), height: Val::Px(ICON * k), ..default() },
                    ImageNode::new(img),
                    ZIndex(2),
                    Pickable::IGNORE,
                    Visibility::Hidden,
                ));
            }
        });
    } else {
        let half = SIZE as f32 * 0.5 - ICON * 0.5;
        for (_, m, mut n, mut vis) in &mut marks {
            let Some(w) = points.get(m.0).filter(|w| w.layer == layer) else {
                vis.set_if_neq(Visibility::Hidden);
                continue;
            };
            let d = world_to_screen(&v, w.pos.xz()) - SIZE as f32 * 0.5;
            let (d, _) = clamp_to_frame(d, half, round);
            let at = d.round() * k + mid - ICON * 0.5 * k;
            let (l, t) = (Val::Px(at.x), Val::Px(at.y));
            if n.left != l || n.top != t {
                n.left = l;
                n.top = t;
            }
            vis.set_if_neq(Visibility::Inherited);
        }
    }
    let c = pos.floor().as_ivec3();
    let biome = biome_name(biome_at(pos.xz()));
    let s = match layer {
        Layer::Surface => format!("X {}  Y {}  Z {}\n{biome}", c.x, c.y, c.z),
        l => format!("{}  Y {}\n{biome}", l.name(), c.y),
    };
    for mut t in &mut text {
        if t.0 != s {
            t.0.clone_from(&s);
        }
    }
}

/// Значок другого игрока сети на миникарте.
#[derive(Component)]
pub struct MiniPeer(u32);

/// Другие игроки сети: головы их цвета, видны в пределах того, что показывает карта (`players`).
/// Место — по тому же виду, что и метки: с поворотом карты, прижатие к рамке (круглой или квадратной).
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub fn draw_peers(
    mut commands: Commands,
    (peers, time, view): (Res<crate::net::Peers>, Res<Time<Real>>, Res<MiniView>),
    root: Query<(Entity, &Visibility), With<MiniRoot>>,
    player: Query<&Transform, With<Player>>,
    mut marks: Query<(Entity, &MiniPeer, &mut Node, &mut Visibility), Without<MiniRoot>>,
    mut built: Local<super::players::Roster>,
    mut shown: Local<std::collections::HashMap<u32, bool>>,
) {
    let (Ok((root, vis)), Ok(tf), Some((k, round)), Some((v, ..))) = (root.single(), player.single(), view.laid, view.drawn) else {
        return;
    };
    if *vis == Visibility::Hidden {
        return;
    }
    let side = super::players::HEAD * k;
    let key = super::players::roster(&peers, side);
    if *built != key {
        for (e, ..) in &marks {
            commands.entity(e).despawn();
        }
        commands.entity(root).with_children(|r| {
            for (id, _, color) in &key.0 {
                super::players::spawn_head(r, MiniPeer(*id), *color, side);
            }
        });
        *built = key;
        return;
    }
    // Радиус — сколько метров от центра до края карты при этом масштабе.
    let radius = SIZE as f32 * 0.5 / v.px_per_block;
    let list = super::players::visible(&peers, time.elapsed_secs_f64(), tf.translation, v.layer, radius, &mut shown);
    let mid = (FRAME as f32 + SIZE as f32 * 0.5) * k;
    let half = SIZE as f32 * 0.5 - super::players::HEAD * 0.5;
    for (_, m, mut n, mut vis) in &mut marks {
        let Some(p) = list.iter().find(|p| p.id == m.0) else {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        };
        // В полосе запаса игрок уже за краем — прижимается к рамке, как метки.
        let d = world_to_screen(&v, p.pos.xz()) - SIZE as f32 * 0.5;
        let (d, _) = clamp_to_frame(d, half, round);
        let at = d.round() * k + mid - side * 0.5;
        let (l, t) = (Val::Px(at.x), Val::Px(at.y));
        if n.left != l || n.top != t {
            n.left = l;
            n.top = t;
        }
        vis.set_if_neq(Visibility::Inherited);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn night_comes_and_goes() {
        use crate::sky::{CYCLE_SECS, DAY_SECS};
        assert_eq!(night_k(600.0), 0.0);
        assert_eq!(night_k(DAY_SECS + 200.0), 1.0);
        assert!(night_k(DAY_SECS) > 0.0 && night_k(DAY_SECS) < 1.0);
        assert_eq!(night_k(CYCLE_SECS + 10.0), 0.0);
    }

    #[test]
    fn glow_warms_the_map() {
        let mut buf = vec![10u8; (SIZE * SIZE * 4) as usize];
        glow(&mut buf, Vec2::splat(64.0), 5.0, 1.0);
        let i = ((64 * SIZE + 64) * 4) as usize;
        assert!(buf[i] > 200 && buf[i + 2] > 100);
        assert_eq!(buf[0], 10);
    }

    #[test]
    fn zoom_steps() {
        assert_eq!(step_zoom(1.0, 1), 2.0);
        assert_eq!(step_zoom(4.0, 1), 4.0);
        assert_eq!(step_zoom(0.5, -1), 0.5);
        assert_eq!(step_zoom(1.0, -1), 0.5);
    }

    #[test]
    fn frames_have_hole_and_dark_edge() {
        for round in [false, true] {
            let img = frame_image(round);
            let (n, d) = (img.width() as usize, img.data.unwrap());
            let at = |x: usize, y: usize| d[(y * n + x) * 4..(y * n + x) * 4 + 4].to_vec();
            assert_eq!(at(n / 2, n / 2), vec![0; 4]);
            assert_eq!(at(0, n / 2), vec![0x10, 0x10, 0x10, 255]);
            assert_eq!(at(0, 0)[3] == 0, round);
        }
    }
}
