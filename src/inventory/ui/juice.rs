//! «Сочное» перетаскивание в инвентаре: стопка на курсоре наклоняется на пружине вслед за движением
//! и подпрыгивает, когда её берёшь; иконка под мышью покачивается; за быстро несомым предметом
//! тянется след из пиксельных квадратиков цветов самой иконки.

use super::{CursorStack, ItemIcons, SlotIcon, SlotView};
use crate::inventory::{Inventory, InventoryUi, Item};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::ui::RelativeCursorPosition;
use bevy::window::PrimaryWindow;

/// Наклон стопки: радиан на 1 px/с скорости курсора по горизонтали и предел.
const TILT_PER_SPEED: f32 = 0.0011;
const TILT_MAX: f32 = 0.5;
/// Пружина наклона: жёсткость и затухание (больше — быстрее успокаивается).
const SPRING: f32 = 260.0;
const DAMP: f32 = 14.0;
/// Размер стопки в руке и толчок при взятии.
const HELD_SCALE: f32 = 1.12;
const PICK_POP: f32 = 1.4;
/// Покачивание иконки под мышью: высота в пикселях и частота.
const BOB_PX: f32 = 2.0;
const BOB_HZ: f32 = 1.6;
/// След: с какой скорости курсора (px/с) появляется, через сколько пикселей пути новый квадратик.
const TRAIL_SPEED: f32 = 220.0;
const TRAIL_STEP: f32 = 6.0;
const TRAIL_LIFE: f32 = 0.55;
const TRAIL_MAX: usize = 70;

pub struct InventoryJuicePlugin;

impl Plugin for InventoryJuicePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Juice>()
            .init_resource::<FakeDrag>()
            .add_systems(Update, drag_cmd.before(super::follow_cursor))
            .add_systems(Update, (drag_juice, hover_bob, trail).chain().after(super::follow_cursor));
    }
}

/// /drag — проверка без мыши: первый предмет из рюкзака «берётся» на курсор,
/// и курсор сам ходит восьмёркой по экрану (для снимков). Настоящий курсор не трогается.
#[derive(Resource, Default)]
pub(super) struct FakeDrag(Option<f32>);

/// Где курсор: настоящий или поддельный от /drag.
pub(super) fn cursor_pos(window: &Window, fake: &FakeDrag, now: f32) -> Option<Vec2> {
    match fake.0 {
        Some(t0) => {
            let t = now - t0;
            let c = window.size() / 2.0;
            Some(c + Vec2::new((t * 3.0).sin() * 220.0, (t * 6.0).sin() * 60.0))
        }
        None => window.cursor_position(),
    }
}

fn drag_cmd(
    time: Res<Time>,
    mut cmds: MessageReader<crate::chat::ChatCommand>,
    mut fake: ResMut<FakeDrag>,
    mut ui: ResMut<InventoryUi>,
    mut inv: ResMut<Inventory>,
) {
    for crate::chat::ChatCommand(c) in cmds.read() {
        if c.trim() != "drag" {
            continue;
        }
        if fake.0.is_some() {
            fake.0 = None;
            continue;
        }
        fake.0 = Some(time.elapsed_secs());
        ui.open = true;
        if ui.cursor.is_none()
            && let Some(slot) = inv.slots.iter_mut().find(|s| s.is_some())
        {
            ui.cursor = slot.take();
        }
    }
}

#[derive(Resource)]
struct Juice {
    last: Option<Vec2>,
    vel: Vec2,
    angle: f32,
    spin: f32,
    scale: f32,
    scale_vel: f32,
    held: Option<Item>,
    /// Путь курсора с последнего квадратика следа.
    path: f32,
    seed: u32,
    /// Непрозрачные цвета каждой иконки (для следа).
    colors: HashMap<Item, Vec<Color>>,
}

impl Default for Juice {
    fn default() -> Self {
        Self {
            last: None,
            vel: Vec2::ZERO,
            angle: 0.0,
            spin: 0.0,
            scale: 1.0,
            scale_vel: 0.0,
            held: None,
            path: 0.0,
            seed: 0x2545_f491,
            colors: HashMap::default(),
        }
    }
}

impl Juice {
    fn rand(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        (self.seed >> 8) as f32 / (1u32 << 24) as f32
    }
}

/// Шаг пружины: значение тянется к цели, скорость гасится.
fn spring(x: &mut f32, v: &mut f32, target: f32, k: f32, damp: f32, dt: f32) {
    *v += (target - *x) * k * dt;
    *v *= (-damp * dt).exp();
    *x += *v * dt;
}

fn drag_juice(
    time: Res<Time>,
    ui: Res<InventoryUi>,
    fake: Res<FakeDrag>,
    window: Query<&Window, With<PrimaryWindow>>,
    mut juice: ResMut<Juice>,
    mut held: Query<&mut UiTransform, With<CursorStack>>,
) {
    let dt = time.delta_secs().clamp(1e-4, 0.05);
    let pos = window.single().ok().and_then(|w| cursor_pos(w, &fake, time.elapsed_secs()));
    let holding = ui.open.then_some(()).and(ui.cursor).map(|s| s.item);
    // Скорость курсора сглажена, чтобы наклон не дёргался от неровных кадров.
    let raw = match (pos, juice.last) {
        (Some(p), Some(l)) => (p - l) / dt,
        _ => Vec2::ZERO,
    };
    juice.vel = juice.vel.lerp(raw, (dt * 25.0).min(1.0));
    juice.last = pos;
    // Взял предмет (или подменил другим) — толчок размера.
    if holding.is_some() && holding != juice.held {
        juice.scale = PICK_POP;
        juice.scale_vel = 0.0;
        juice.angle = 0.0;
        juice.spin = 0.0;
    }
    juice.held = holding;
    let target = if holding.is_some() {
        (juice.vel.x * TILT_PER_SPEED).clamp(-TILT_MAX, TILT_MAX)
    } else {
        0.0
    };
    let Juice { angle, spin, scale, scale_vel, .. } = &mut *juice;
    spring(angle, spin, target, SPRING, DAMP, dt);
    spring(scale, scale_vel, HELD_SCALE, SPRING * 0.8, DAMP * 0.8, dt);
    if let Ok(mut tf) = held.single_mut() {
        let want = UiTransform {
            scale: Vec2::splat(*scale),
            rotation: Rot2::radians(*angle),
            ..default()
        };
        // Пружина затихает бесконечно долго: доли меньше видимых не будят раскладку (`ui_idle`).
        if (tf.scale - want.scale).abs().max_element() > 1e-3 || tf.rotation.angle_to(want.rotation).abs() > 2e-3 {
            *tf = want;
        }
    }
}

/// Иконка в клетке под мышью плавно покачивается вверх-вниз на целые пиксели.
fn hover_bob(
    time: Res<Time>,
    ui: Res<InventoryUi>,
    inv: Res<Inventory>,
    chest: Res<crate::inventory::ChestView>,
    slots: Query<(&SlotView, &RelativeCursorPosition, &Children)>,
    mut icons: Query<&mut UiTransform, (With<SlotIcon>, Without<CursorStack>)>,
) {
    let t = time.elapsed_secs();
    for (view, cursor, children) in &slots {
        let over = ui.open && view.panel && cursor.cursor_over() && crate::inventory::slot_at(&inv, &chest, view.index).is_some();
        let want = if over {
            // Сначала вверх: синус от нуля, к целому пикселю.
            let y = -(BOB_PX * (0.5 + 0.5 * (t * BOB_HZ * std::f32::consts::TAU).sin())).round() - 1.0;
            UiTransform {
                translation: Val2::px(0.0, y),
                scale: Vec2::splat(1.08),
                ..default()
            }
        } else {
            UiTransform::IDENTITY
        };
        for c in children.iter() {
            if let Ok(mut tf) = icons.get_mut(c)
                && *tf != want
            {
                *tf = want;
            }
        }
    }
}

/// Квадратик следа.
#[derive(Component)]
struct Spark {
    vel: Vec2,
    pos: Vec2,
    age: f32,
    size: f32,
}

#[allow(clippy::too_many_arguments)]
fn trail(
    mut commands: Commands,
    time: Res<Time>,
    ui: Res<InventoryUi>,
    icons: Res<ItemIcons>,
    images: Res<Assets<Image>>,
    fake: Res<FakeDrag>,
    window: Query<&Window, With<PrimaryWindow>>,
    mut juice: ResMut<Juice>,
    mut sparks: Query<(Entity, &mut Spark, &mut Node, &mut BackgroundColor)>,
) {
    let dt = time.delta_secs().clamp(1e-4, 0.05);
    let count = sparks.iter().count();
    // Старые квадратики: падают, гаснут и уменьшаются ступеньками (по-пиксельному).
    for (e, mut s, mut node, mut bg) in &mut sparks {
        s.age += dt;
        if s.age >= TRAIL_LIFE || !ui.open {
            commands.entity(e).despawn();
            continue;
        }
        s.vel.y += 420.0 * dt;
        s.vel *= (-3.0 * dt).exp();
        let v = s.vel;
        s.pos += v * dt;
        let k = 1.0 - s.age / TRAIL_LIFE;
        let size = (s.size * k.max(0.35) / 2.0).round() * 2.0;
        node.left = Val::Px((s.pos.x - size / 2.0).round());
        node.top = Val::Px((s.pos.y - size / 2.0).round());
        node.width = Val::Px(size);
        node.height = Val::Px(size);
        bg.0.set_alpha((k * 1.6).min(1.0));
    }
    let (Some(item), true) = (ui.cursor.map(|s| s.item), ui.open) else {
        juice.path = 0.0;
        return;
    };
    let Some(p) = window.single().ok().and_then(|w| cursor_pos(w, &fake, time.elapsed_secs())) else {
        return;
    };
    let speed = juice.vel.length();
    if speed < TRAIL_SPEED {
        juice.path = 0.0;
        return;
    }
    juice.path += speed * dt;
    if !juice.colors.contains_key(&item) {
        let colors = icons
            .0
            .get(&item)
            .and_then(|h| images.get(h))
            .map(opaque_colors)
            .unwrap_or_default();
        juice.colors.insert(item, colors);
    }
    let back = -juice.vel.normalize_or_zero();
    let mut made = 0;
    while juice.path >= TRAIL_STEP && count + made < TRAIL_MAX {
        juice.path -= TRAIL_STEP;
        made += 1;
        let n = juice.colors[&item].len();
        let color = if n == 0 {
            Color::srgb(0.6, 1.0, 0.95)
        } else {
            let i = (juice.rand() * n as f32) as usize % n;
            juice.colors[&item][i]
        };
        // Из-под стопки, назад по движению, с разбросом.
        let jitter = Vec2::new(juice.rand() - 0.5, juice.rand() - 0.5) * 18.0;
        let pos = p + back * (juice.rand() * 10.0) + jitter;
        let vel = back * (40.0 + juice.rand() * 80.0) + Vec2::new(0.0, -60.0 * juice.rand());
        let size = if juice.rand() < 0.35 { 10.0 } else { 6.0 };
        commands.spawn((
            Spark { vel, pos, age: 0.0, size },
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(pos.x.round()),
                top: Val::Px(pos.y.round()),
                width: Val::Px(size),
                height: Val::Px(size),
                ..default()
            },
            BackgroundColor(color),
            GlobalZIndex(8),
            bevy::ui::FocusPolicy::Pass,
        ));
    }
    if count + made >= TRAIL_MAX {
        juice.path = 0.0;
    }
}

/// Все непрозрачные пиксели иконки (повторы оставлены: частые цвета выпадают чаще).
fn opaque_colors(img: &Image) -> Vec<Color> {
    let Some(data) = img.data.as_ref() else {
        return Vec::new();
    };
    data.as_chunks::<4>()
        .0
        .iter()
        .filter(|px| px[3] > 200)
        .map(|px| Color::srgb_u8(px[0], px[1], px[2]))
        .collect()
}
