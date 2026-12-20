//! Лопата-терраформер (картинка пользователя docs/refs/12.png): над хотбаром ряд из 6 режимов,
//! на земле жёлтые кольца кисти — внутреннее (полная сила) и внешнее (плавный край).
//! Y — следующий режим (T открывает чат). Зажатая ЛКМ плавно меняет уровень земли под кистью
//! (лопатой не машем, это не копание). Земля и песок не нужны и не выпадают.

use crate::inventory::{Inventory, InventoryUi, Item, Notice, Tool};
use crate::nature::{Obstacles, Solid};
use crate::player::{Player, PlayerCamera};
use crate::world::{GroundChanged, chunks_of_node, terrain};
use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

/// Как далеко достаёт лопата, м.
const REACH: f32 = 7.0;
/// Радиусы кисти: полная сила и плавный край, м.
const INNER: f32 = 1.5;
const OUTER: f32 = 3.0;
/// Скорость кисти: подъём/опускание в середине, м/с (мягкий режим — `SOFT_RATE`).
const RATE: f32 = 1.2;
const SOFT_RATE: f32 = 0.35;
/// Как часто пересобирать землю, пока ЛКМ зажата, с.
const TICK: f32 = 0.07;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Raise,
    Lower,
    Flatten,
    Smooth,
    RaiseSoft,
    LowerSoft,
}

pub const MODES: [Mode; 6] = [Mode::Raise, Mode::Lower, Mode::Flatten, Mode::Smooth, Mode::RaiseSoft, Mode::LowerSoft];

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Mode::Raise => "Поднять",
            Mode::Lower => "Опустить",
            Mode::Flatten => "Выровнять",
            Mode::Smooth => "Сгладить",
            Mode::RaiseSoft => "Поднять немного",
            Mode::LowerSoft => "Опустить немного",
        }
    }
}

#[derive(Resource, Default)]
pub struct Terraform {
    pub mode: usize,
}

#[derive(Component)]
pub struct ModeBar;

#[derive(Component)]
pub struct ModeSlot(usize);

/// Сила кисти на расстоянии `d` от центра: 1 внутри, плавно до 0 к внешнему кольцу.
pub fn weight(d: f32) -> f32 {
    if d <= INNER {
        1.0
    } else if d >= OUTER {
        0.0
    } else {
        let t = 1.0 - (d - INNER) / (OUTER - INNER);
        t * t * (3.0 - 2.0 * t)
    }
}

/// Новые высоты узлов под кистью с центром `c` за `dt` секунд (без записи в мир).
pub fn plan(mode: Mode, c: Vec3, dt: f32) -> Vec<(i32, i32, f32)> {
    let follow = 1.0 - (-3.0 * dt).exp();
    let r = OUTER.ceil() as i32;
    let (cx, cz) = (c.x.round() as i32, c.z.round() as i32);
    let mut out = Vec::new();
    for z in cz - r..=cz + r {
        for x in cx - r..=cx + r {
            let w = weight(Vec2::new(x as f32 - c.x, z as f32 - c.z).length());
            if w <= 0.0 {
                continue;
            }
            let h = terrain::node_height(x, z);
            let to = match mode {
                Mode::Raise => h + RATE * dt * w,
                Mode::Lower => h - RATE * dt * w,
                Mode::RaiseSoft => h + SOFT_RATE * dt * w,
                Mode::LowerSoft => h - SOFT_RATE * dt * w,
                Mode::Flatten => h + (c.y - h) * w * follow,
                Mode::Smooth => {
                    let mut sum = 0.0;
                    for dz in -1..=1 {
                        for dx in -1..=1 {
                            sum += terrain::node_height(x + dx, z + dz);
                        }
                    }
                    h + (sum / 9.0 - h) * w * follow
                }
            };
            if (to - h).abs() > 1e-3 {
                out.push((x, z, to));
            }
        }
    }
    out
}

fn aim_point(cam: &GlobalTransform) -> Option<Vec3> {
    let (o, d) = (cam.translation(), cam.forward().as_vec3());
    // Из шахты и ствола лифта рельеф наверху не меняем.
    if o.y < crate::camp::mine::MINE_TOP || crate::camp::layout::in_shaft(o.x, o.z) || crate::seacave::under_bed(o) > 0.3 || crate::structures::fort::inside(o) {
        return None;
    }
    let mut t = 0.3;
    while t <= REACH {
        let q = o + d * t;
        if q.y <= terrain::surface_y(q.x, q.z) {
            return Some(Vec3::new(q.x, terrain::surface_y(q.x, q.z), q.z));
        }
        t += 0.05;
    }
    None
}

fn holding_shovel(inv: &Inventory) -> bool {
    inv.held() == Some(Item::EarthStaff)
}

pub fn switch_mode(
    keys: Res<ButtonInput<KeyCode>>,
    chat: Res<crate::chat::ChatState>,
    (inv, ui): (Res<Inventory>, Res<InventoryUi>),
    mut tf: ResMut<Terraform>,
    mut notice: ResMut<Notice>,
) {
    if !holding_shovel(&inv) || chat.open || ui.typing {
        return;
    }
    let n = MODES.len();
    // T теперь открывает чат: режимы листаются только вперёд по Y.
    if !keys.just_pressed(KeyCode::KeyY) {
        return;
    }
    let step = 1;
    tf.mode = (tf.mode + step) % n;
    notice.0 = Some(MODES[tf.mode].name().into());
}

/// Пока ЛКМ зажата — кисть плавно меняет уровень земли (раз в `TICK` секунд).
#[allow(clippy::too_many_arguments)]
pub fn apply(
    time: Res<Time>,
    mouse: Res<ButtonInput<MouseButton>>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    tf: Res<Terraform>,
    (inv, ui, chat): (Res<Inventory>, Res<InventoryUi>, Res<crate::chat::ChatState>),
    mut changed: MessageWriter<GroundChanged>,
    mut used: MessageWriter<crate::inventory::ToolUsed>,
    mut solids: Query<(Entity, &Solid, &mut Transform), Without<Player>>,
    mut obstacles: ResMut<Obstacles>,
    mut acc: Local<f32>,
    mut flat: Local<Option<f32>>,
) {
    let Ok(cam) = camera.single() else {
        return;
    };
    if !holding_shovel(&inv) || ui.open || chat.open || !mouse.pressed(MouseButton::Left) {
        *acc = 0.0;
        *flat = None;
        return;
    }
    *acc += time.delta_secs();
    if *acc < TICK {
        return;
    }
    let dt = acc.min(0.2);
    *acc = 0.0;
    let Some(mut c) = aim_point(cam) else {
        return;
    };
    let mode = MODES[tf.mode];
    // Выровнять — до высоты, где нажали (а не где кисть сейчас).
    if mode == Mode::Flatten {
        c.y = *flat.get_or_insert(c.y);
    }
    let nodes = plan(mode, c, dt);
    // Объекты рядом: запомнить высоту земли под ними, чтобы сдвинуть вместе с ней.
    let before: Vec<(Entity, f32)> = solids
        .iter()
        .filter(|(_, _, t)| t.translation.xz().distance(c.xz()) < OUTER + 0.5)
        .map(|(e, _, t)| (e, terrain::surface_y(t.translation.x, t.translation.z)))
        .collect();
    let mut chunks = Vec::new();
    for &(x, z, to) in &nodes {
        // Узел мог не сдвинуться (беседка, ствол, предел высоты): тогда ни пересборки, ни износа.
        let h = terrain::node_height(x, z);
        terrain::set_node(x, z, to);
        if (terrain::node_height(x, z) - h).abs() < 1e-4 {
            continue;
        }
        chunks_of_node(x, z, &mut chunks);
    }
    if chunks.is_empty() {
        return;
    }
    // Объекты на изменённой земле поднимаются и опускаются вместе с ней.
    for (e, old) in before {
        if let Ok((_, sd, mut t)) = solids.get_mut(e) {
            let dy = old - terrain::surface_y(t.translation.x, t.translation.z);
            if dy.abs() > 0.01 {
                t.translation.y -= dy;
                if let Some(id) = sd.obstacle {
                    obstacles.lower(id, t.translation.xz(), dy);
                }
            }
        }
    }
    changed.write(GroundChanged(chunks));
    used.write(crate::inventory::ToolUsed { tool: Tool::Staff });
}

/// Жёлтые кольца кисти по рельефу.
pub fn rings(
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    inv: Res<Inventory>,
    mut gizmos: Gizmos,
) {
    if !holding_shovel(&inv) {
        return;
    }
    let Ok(cam) = camera.single() else {
        return;
    };
    let Some(c) = aim_point(cam) else {
        return;
    };
    let yellow = Color::srgb(1.0, 0.9, 0.15);
    for r in [INNER, OUTER] {
        let pts: Vec<Vec3> = (0..=48)
            .map(|i| {
                let a = i as f32 / 48.0 * std::f32::consts::TAU;
                let (x, z) = (c.x + a.cos() * r, c.z + a.sin() * r);
                Vec3::new(x, terrain::surface_y(x, z) + 0.06, z)
            })
            .collect();
        gizmos.linestrip(pts, yellow);
    }
}

/// Значок режима 16x16: стрелки как на картинке пользователя.
fn mode_icon(mode: Mode) -> Image {
    const ORANGE: [u8; 4] = [255, 170, 40, 255];
    const CYAN: [u8; 4] = [70, 210, 255, 255];
    const RED: [u8; 4] = [235, 60, 60, 255];
    const LIGHT: [u8; 4] = [235, 225, 200, 255];
    let mut px = [[0u8; 4]; 256];
    let mut set = |x: i32, y: i32, c: [u8; 4]| {
        if (0..16).contains(&x) && (0..16).contains(&y) {
            px[(y * 16 + x) as usize] = c;
        }
    };
    // Холмик снизу.
    let hill = |x: i32| 12 - (3.0 * (1.0 - ((x as f32 - 7.5) / 7.5).powi(2))).round() as i32;
    let arrow = |set: &mut dyn FnMut(i32, i32, [u8; 4]), cx: i32, top: i32, len: i32, up: bool, c: [u8; 4]| {
        for i in 0..len {
            set(cx, top + i, c);
            set(cx + 1, top + i, c);
        }
        let tip = if up { top } else { top + len - 1 };
        for k in 1..3 {
            let y = if up { tip + k } else { tip - k };
            set(cx - k, y, c);
            set(cx + 1 + k, y, c);
        }
    };
    match mode {
        Mode::Flatten => {
            for x in 1..15 {
                set(x, 11, LIGHT);
            }
            arrow(&mut set, 3, 3, 6, false, RED);
            arrow(&mut set, 10, 3, 6, false, RED);
        }
        Mode::Smooth => {
            for x in 0..16 {
                set(x, hill(x), LIGHT);
            }
            arrow(&mut set, 3, 2, 6, true, ORANGE);
            arrow(&mut set, 10, 2, 6, false, CYAN);
        }
        _ => {
            for x in 0..16 {
                set(x, hill(x), LIGHT);
                set(x, hill(x) + 1, LIGHT);
            }
            let soft = matches!(mode, Mode::RaiseSoft | Mode::LowerSoft);
            let up = matches!(mode, Mode::Raise | Mode::RaiseSoft);
            let len = if soft { 4 } else { 7 };
            arrow(&mut set, 7, if soft { 4 } else { 1 }, len, up, if up { ORANGE } else { CYAN });
        }
    }
    let mut img = Image::new(
        Extent3d { width: 16, height: 16, depth_or_array_layers: 1 },
        TextureDimension::D2,
        px.iter().flatten().copied().collect(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    img.sampler = ImageSampler::nearest();
    img
}

pub fn spawn_bar(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    commands
        .spawn((
            ModeBar,
            Node {
                position_type: PositionType::Absolute,
                bottom: Val::Px(100.0),
                width: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                ..default()
            },
            Visibility::Hidden,
            GlobalZIndex(6),
        ))
        .with_children(|root| {
            root.spawn(Node {
                width: Val::Px(520.0),
                justify_content: JustifyContent::FlexEnd,
                column_gap: Val::Px(4.0),
                ..default()
            })
            .with_children(|row| {
                for (i, m) in MODES.iter().enumerate() {
                    let icon = images.add(mode_icon(*m));
                    row.spawn((
                        ModeSlot(i),
                        Node {
                            width: Val::Px(38.0),
                            height: Val::Px(38.0),
                            padding: UiRect::all(Val::Px(3.0)),
                            border: UiRect::all(Val::Px(2.0)),
                            ..default()
                        },
                        BackgroundColor(Color::srgba(0.05, 0.25, 0.28, 0.75)),
                        BorderColor::all(Color::srgba(1.0, 1.0, 1.0, 0.25)),
                    ))
                    .with_children(|s| {
                        s.spawn((
                            ImageNode::new(icon),
                            Node { width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() },
                        ));
                    });
                }
            });
        });
}

pub fn update_bar(
    inv: Res<Inventory>,
    tf: Res<Terraform>,
    mut bar: Query<&mut Visibility, With<ModeBar>>,
    mut slots: Query<(&ModeSlot, &mut BackgroundColor, &mut BorderColor)>,
) {
    let show = holding_shovel(&inv);
    for mut v in &mut bar {
        v.set_if_neq(if show { Visibility::Inherited } else { Visibility::Hidden });
    }
    for (s, mut bg, mut border) in &mut slots {
        let on = s.0 == tf.mode;
        bg.0 = if on { Color::srgba(0.25, 0.75, 0.80, 0.9) } else { Color::srgba(0.05, 0.25, 0.28, 0.75) };
        *border = BorderColor::all(if on { Color::WHITE } else { Color::srgba(1.0, 1.0, 1.0, 0.25) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brush_weight_falls_off() {
        assert_eq!(weight(0.0), 1.0);
        assert_eq!(weight(INNER), 1.0);
        assert!(weight((INNER + OUTER) / 2.0) > 0.2 && weight((INNER + OUTER) / 2.0) < 0.8);
        assert_eq!(weight(OUTER), 0.0);
    }
}
