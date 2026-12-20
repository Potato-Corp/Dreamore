//! Предметы на земле: выброшенные на Q или мышью из инвентаря. Лежат 3D-кусочком (та же воксельная
//! модель, что в руке) на той стороне, на которую упали; выпавшие сами (раковина, добыча Кевина) крутятся
//! и искрятся. Навёлся и нажал E — предмет
//! летит в инвентарь. Q коротко — под ноги, Q зажата — заряд и бросок далеко вперёд.
//! Здесь же общее «взаимодействие»: на что смотрит игрок и подсказка под прицелом.

use crate::chat::chat_closed;
use crate::inventory::{DropItem, Gain, Inventory, InventoryUi, Item, Stack};
use crate::item_physics::ItemBody;
use crate::net::sync_drops::{NetDrop, NetSpawnDrop};
use crate::player::PlayerCamera;
use bevy::light::NotShadowCaster;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;

/// С какого расстояния можно подобрать.
pub const REACH: f32 = 3.2;
/// Высота лежащего кусочка над землёй (полуразмер для посадки на землю).
const HALF: f32 = 0.2;
/// Через сколько секунд лежащий предмет исчезает.
const LIFETIME: f32 = 900.0;
/// Q дольше этого (с) — не бросок под ноги, а заряд на дальний бросок.
pub const TAP_SECS: f32 = 0.22;
/// Через сколько секунд заряд полный.
pub const FULL_CHARGE: f32 = 1.1;

/// На что смотрит игрок (предмет на земле, корзина…) и что написать под прицелом.
/// Каждый кадр системы из набора `Aiming` предлагают цель, побеждает ближняя.
#[derive(Resource, Default)]
pub struct Interact {
    pub target: Option<Entity>,
    pub prompt: String,
    /// Предмет под прицелом (для карточки рядом с ним): что, сколько, где в мире.
    pub item: Option<(Item, u32, Vec3)>,
    /// Подпись вместо количества на карточке (например цена кристалла).
    pub note: Option<String>,
    /// Имя стопки (своё или по материалу) вместо обычного.
    pub name: Option<String>,
    dist: f32,
    /// Где держать значок «E», если у цели нет своей рамки (у постройки — корень без меша).
    anchor: Option<Vec3>,
    /// Дальше этого стена из блоков: целей за ней нет.
    pub wall: Option<f32>,
}

impl Interact {
    /// Под прицелом ничего.
    pub fn clear(&mut self) {
        *self = Self { wall: self.wall, ..default() };
    }

    pub fn offer(&mut self, e: Entity, dist: f32, prompt: String) {
        if self.wall.is_some_and(|w| dist > w) {
            return;
        }
        if self.target.is_none() || dist < self.dist {
            self.target = Some(e);
            self.dist = dist;
            self.prompt = prompt;
            self.item = None;
            self.note = None;
            self.name = None;
            self.anchor = None;
        }
    }

    /// Как `offer`, но значок «E» стоит в точке мира `at`.
    pub fn offer_at(&mut self, e: Entity, dist: f32, prompt: String, at: Vec3) {
        self.offer(e, dist, prompt);
        if self.target == Some(e) {
            self.anchor = Some(at);
        }
    }

    /// Как `offer`, но вместо строки под прицелом — карточка предмета рядом с ним.
    pub fn offer_item(&mut self, e: Entity, dist: f32, item: Item, count: u32, at: Vec3) {
        if self.target.is_none() || dist < self.dist {
            self.offer(e, dist, String::new());
            if self.target != Some(e) {
                return;
            }
            self.item = Some((item, count, at));
        }
    }
}

/// Системы, которые выбирают цель для E. Всё, что читает `Interact`, идёт после них.
#[derive(SystemSet, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Aiming;

/// Сколько секунд зажата Q (0 — не зажата).
#[derive(Resource, Default)]
pub struct Charge(pub f32);

#[derive(Component)]
pub struct Dropped {
    pub stack: Stack,
    born: f32,
    spark: f32,
    phase: f32,
    /// Брошен на Q: лежит без вращения, качания и искр.
    pub calm: bool,
}

impl Dropped {
    /// Лежащий предмет без модели (проверки `net::sync_drops`).
    #[cfg(test)]
    pub fn new(stack: Stack, calm: bool) -> Self {
        Dropped { stack, born: 0.0, spark: 0.0, phase: 0.0, calm }
    }

    /// Предмет бросили из руки: автоподбор ждёт заново.
    pub fn touch(&mut self, now: f32) {
        self.born = now;
    }
}

/// Узел, который крутится (внутри него 3D-модель).
#[derive(Component)]
struct DropSprite;

/// Выброшенный факел или фонарь (просьба 2026-12-04): точка огня на модели. Пламя, стекло и
/// свет вешает `qol::torch` (`dropped_lights`); в воде гаснет навсегда (`out`).
#[derive(Component)]
pub struct DropGlow {
    pub lamp: bool,
    /// Полуширина модели, м: размер светящегося стекла фонаря.
    pub size: f32,
    pub out: bool,
}

#[derive(Component)]
struct Sparkle {
    vel: Vec3,
    life: f32,
    age: f32,
}

#[derive(Component)]
pub(crate) struct PromptText;

#[derive(Component)]
struct ChargeBar;

#[derive(Component)]
struct ChargeFill;

#[derive(Component)]
struct ChargeIcon;

#[derive(Component)]
struct ChargePct;

#[derive(Component)]
struct ChargeLabel;

#[derive(Resource)]
struct DropAssets {
    spark: Handle<Mesh>,
    /// Модель предмета и её центр (чтобы вращалась вокруг середины).
    #[allow(clippy::type_complexity)]
    meshes: HashMap<(Item, [u8; 3]), (Handle<Mesh>, Vec3, Vec3)>,
    mat: Handle<StandardMaterial>,
    spark_mats: Vec<Handle<StandardMaterial>>,
}

/// Размер кусочка в мире: ресурсы крупнее модели в руке, инструменты и рыбы — как есть.
fn world_scale(item: Item) -> f32 {
    if item.tool().is_some() || matches!(item, Item::Fish(_)) {
        1.1
    } else {
        2.4
    }
}

pub struct DropsPlugin;

impl Plugin for DropsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Interact>()
            .init_resource::<Charge>()
            .add_systems(Startup, setup)
            .configure_sets(Update, Aiming.after(reset_interact))
            .add_systems(
                Update,
                (
                    reset_interact,
                    aim_drops.in_set(Aiming),
                    (toss_keys.run_if(crate::menu::playing), charge_bar, spawn_drops).chain().after(Aiming),
                    pickup
                        .run_if(crate::menu::playing)
                        .run_if(crate::rules::not_spectator)
                        .run_if(chat_closed)
                        .run_if(crate::inventory::inventory_closed)
                        .after(Aiming),
                    (expire, spin, sparkles, prompt, hover_card).chain().after(spawn_drops),
                ),
            );
    }
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    ui: Res<crate::style::Fonts>,
) {
    let spark_mats = [[1.0, 0.95, 0.70], [0.80, 0.95, 1.0], [1.0, 1.0, 1.0]]
        .into_iter()
        .map(|c| {
            materials.add(StandardMaterial {
                base_color: Color::srgb(c[0], c[1], c[2]),
                emissive: LinearRgba::rgb(c[0] * 2.0, c[1] * 2.0, c[2] * 2.0),
                unlit: true,
                ..default()
            })
        })
        .collect();
    commands.insert_resource(DropAssets {
        spark: meshes.add(Sphere::new(0.025).mesh().ico(1).unwrap_or_else(|_| Cuboid::new(0.045, 0.045, 0.045).into())),
        meshes: HashMap::default(),
        mat: materials.add(StandardMaterial {
            base_color: Color::WHITE,
            perceptual_roughness: 0.6,
            reflectance: 0.3,
            ..default()
        }),
        spark_mats,
    });
    // Вместо текстовой подсказки — маленький полупрозрачный значок «E», как метка смерти.
    commands.spawn((
        PromptText,
        ImageNode { color: Color::WHITE.with_alpha(PROMPT_ALPHA), ..default() },
        Node { position_type: PositionType::Absolute, ..default() },
        Visibility::Hidden,
        Pickable::IGNORE,
        GlobalZIndex(5),
    ));
    spawn_hover_card(&mut commands, &ui);
    // Окошко заряда броска под прицелом: иконка предмета, сила словами, проценты
    // и полоса с градиентом от жёлтого к красному, с делениями и бликом.
    let shadow = TextShadow {
        offset: Vec2::new(1.5, 2.0),
        color: Color::srgba(0.0, 0.03, 0.12, 0.85),
    };
    commands
        .spawn((
            ChargeBar,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Percent(50.0),
                top: Val::Percent(50.0),
                margin: UiRect {
                    left: Val::Px(-135.0),
                    top: Val::Px(40.0),
                    ..default()
                },
                width: Val::Px(270.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(7.0),
                padding: UiRect::axes(Val::Px(12.0), Val::Px(9.0)),
                border: UiRect::all(Val::Px(2.0)),
                border_radius: BorderRadius::all(Val::Px(14.0)),
                ..default()
            },
            crate::style::vertical(&[
                Color::srgba(0.10, 0.22, 0.48, 0.88),
                Color::srgba(0.02, 0.07, 0.20, 0.92),
            ]),
            BorderColor::all(Color::srgba(0.80, 0.94, 1.0, 0.9)),
            Outline::new(Val::Px(2.0), Val::Px(0.0), Color::srgb(0.02, 0.06, 0.18)),
            UiTransform::default(),
            Visibility::Hidden,
            GlobalZIndex(8),
        ))
        .with_children(|b| {
            b.spawn(Node {
                align_items: AlignItems::Center,
                column_gap: Val::Px(10.0),
                ..default()
            })
            .with_children(|row| {
                row.spawn((
                    ChargeIcon,
                    Node {
                        width: Val::Px(32.0),
                        height: Val::Px(32.0),
                        ..default()
                    },
                    ImageNode::default(),
                    UiTransform::default(),
                ));
                row.spawn(Node {
                    flex_direction: FlexDirection::Column,
                    flex_grow: 1.0,
                    ..default()
                })
                .with_children(|c| {
                    c.spawn((Text::new("Бросок"), ui.text(17.0), TextColor(Color::WHITE), shadow));
                    c.spawn((
                        ChargeLabel,
                        Text::new(""),
                        ui.text(14.0),
                        TextColor(Color::srgb(0.8, 0.9, 1.0)),
                        shadow,
                    ));
                });
                row.spawn((
                    ChargePct,
                    Text::new("0%"),
                    ui.text(28.0),
                    TextColor(Color::WHITE),
                    shadow,
                ));
            });
            // Дорожка полосы.
            b.spawn((
                Node {
                    width: Val::Percent(100.0),
                    height: Val::Px(16.0),
                    border: UiRect::all(Val::Px(2.0)),
                    border_radius: BorderRadius::all(Val::Px(8.0)),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.0, 0.02, 0.08, 0.85)),
                BorderColor::all(Color::srgba(0.55, 0.75, 1.0, 0.5)),
            ))
            .with_children(|track| {
                track.spawn((
                    ChargeFill,
                    Node {
                        width: Val::Percent(0.0),
                        height: Val::Percent(100.0),
                        border_radius: BorderRadius::all(Val::Px(6.0)),
                        ..default()
                    },
                    crate::style::horizontal(&[
                        Color::srgb(1.0, 0.95, 0.35),
                        Color::srgb(1.0, 0.62, 0.15),
                        Color::srgb(1.0, 0.22, 0.18),
                    ]),
                ))
                .with_children(|fill| {
                    // Блик сверху полосы.
                    fill.spawn((
                        Node {
                            position_type: PositionType::Absolute,
                            left: Val::Px(2.0),
                            right: Val::Px(2.0),
                            top: Val::Px(1.0),
                            height: Val::Percent(40.0),
                            border_radius: BorderRadius::all(Val::Px(4.0)),
                            ..default()
                        },
                        BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.45)),
                    ));
                });
                // Деления по четвертям.
                for k in 1..4 {
                    track.spawn((
                        Node {
                            position_type: PositionType::Absolute,
                            left: Val::Percent(k as f32 * 25.0),
                            top: Val::Px(0.0),
                            width: Val::Px(2.0),
                            height: Val::Percent(100.0),
                            ..default()
                        },
                        BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.35)),
                    ));
                }
            });
        });
}

fn reset_interact(mut i: ResMut<Interact>) {
    i.target = None;
    i.prompt.clear();
    i.item = None;
    i.note = None;
    i.name = None;
}

/// Q коротко — выбросить один предмет под ноги (Ctrl+Q — стопку). Q зажата — заряд, отпустил — бросок
/// далеко вперёд (чем дольше держал, тем дальше). /drop в чате — то же, что короткое Q.
#[allow(clippy::too_many_arguments)]
fn toss_keys(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mut cmds: MessageReader<crate::chat::ChatCommand>,
    chat: Res<crate::chat::ChatState>,
    ui: Res<InventoryUi>,
    mut charge: ResMut<Charge>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    mut inv: ResMut<Inventory>,
    mut drops: MessageWriter<DropItem>,
) {
    let all = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    let sel = inv.selected;
    let mut by_chat = false;
    let mut test_charge = None;
    for c in cmds.read() {
        if c.0.starts_with("drop") {
            by_chat = true;
        }
        // /charge <сек> — заряд без клавиши (проверка окошка снимком).
        if let Some(v) = c.0.strip_prefix("charge ").and_then(|v| v.trim().parse::<f32>().ok()) {
            test_charge = Some(v);
        }
    }
    if let Some(v) = test_charge {
        charge.0 = v;
        return;
    }
    if charge.0 > 0.0 && crate::shot::active() && !keys.pressed(KeyCode::KeyQ) {
        return;
    }
    if chat.open || ui.open {
        charge.0 = 0.0;
    } else if keys.pressed(KeyCode::KeyQ) && inv.slots[sel].is_some() {
        if keys.just_pressed(KeyCode::KeyQ) {
            charge.0 = 0.0001;
        } else if charge.0 > 0.0 {
            charge.0 += time.delta_secs();
        }
    }
    if keys.just_released(KeyCode::KeyQ) && charge.0 > 0.0 {
        let held = charge.0;
        charge.0 = 0.0;
        if let Some(stack) = take(&mut inv.slots[sel], all) {
            crate::sound::play_here(crate::sound::SfxId::Drop);
            if held < TAP_SECS {
                drops.write(DropItem { stack, at: None, calm: true });
            } else if let Ok(cam) = camera.single() {
                let power = ((held - TAP_SECS) / (FULL_CHARGE - TAP_SECS)).clamp(0.0, 1.0);
                let fwd = cam.forward().as_vec3();
                let side = cam.right().as_vec3() * 0.15;
                let vel = (fwd + Vec3::Y * 0.22).normalize() * (7.0 + 19.0 * power);
                drops.write(DropItem {
                    stack,
                    calm: true,
                    at: Some((cam.translation() + fwd * 0.6 + side - Vec3::Y * 0.2, vel)),
                });
            }
        }
    } else if by_chat && let Some(stack) = take(&mut inv.slots[sel], all) {
        drops.write(DropItem { stack, at: None, calm: true });
    }
}

/// Окошко заряда видно, пока Q держат дольше короткого нажатия. На полном заряде рамка
/// переливается золотом, окошко пульсирует, иконка дрожит.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn charge_bar(
    time: Res<Time>,
    charge: Res<Charge>,
    inv: Res<Inventory>,
    icons: Option<Res<crate::inventory::ItemIcons>>,
    mut bar: Query<(&mut Visibility, &mut UiTransform, &mut BorderColor), With<ChargeBar>>,
    mut fill: Query<&mut Node, With<ChargeFill>>,
    mut icon: Query<(&mut ImageNode, &mut UiTransform), (With<ChargeIcon>, Without<ChargeBar>)>,
    mut texts: Query<(&mut Text, &mut TextColor, Has<ChargePct>), Or<(With<ChargePct>, With<ChargeLabel>)>>,
) {
    let on = charge.0 > TAP_SECS;
    let Ok((mut vis, mut tf, mut border)) = bar.single_mut() else {
        return;
    };
    vis.set_if_neq(if on { Visibility::Inherited } else { Visibility::Hidden });
    if !on {
        return;
    }
    let t = time.elapsed_secs();
    let p = ((charge.0 - TAP_SECS) / (FULL_CHARGE - TAP_SECS)).clamp(0.0, 1.0);
    let full = p >= 1.0;
    // Появление с пружинкой, на максимуме — пульс.
    let appear = ((charge.0 - TAP_SECS) / 0.12).min(1.0);
    let pulse = if full { 1.0 + (t * 12.0).sin().abs() * 0.04 } else { 1.0 };
    *tf = UiTransform::from_scale(Vec2::splat((0.85 + 0.15 * appear) * pulse));
    border.set_if_neq(BorderColor::all(if full {
        let g = 0.5 + 0.5 * (t * 10.0).sin();
        Color::srgb(1.0, 0.75 + 0.2 * g, 0.2 + 0.3 * g)
    } else {
        Color::srgba(0.80, 0.94, 1.0, 0.9)
    }));
    if let Ok(mut n) = fill.single_mut() {
        n.width = Val::Percent(p * 100.0);
    }
    if let (Some(icons), Some(item), Ok((mut img, mut itf))) = (icons, inv.held_stack(), icon.single_mut()) {
        let h = icons.of(&item);
        if img.image != *h {
            img.image = h.clone();
        }
        let shake = if full { (t * 45.0).sin() * 0.12 } else { -0.5 * p };
        *itf = UiTransform::from_rotation(Rot2::radians(shake));
    }
    let (label, color) = match p {
        x if x >= 1.0 => ("МАКСИМУМ!", Color::srgb(1.0, 0.85, 0.25)),
        x if x > 0.66 => ("Сильный бросок", Color::srgb(1.0, 0.6, 0.3)),
        x if x > 0.33 => ("Средний бросок", Color::srgb(1.0, 0.9, 0.5)),
        _ => ("Слабый бросок", Color::srgb(0.8, 0.9, 1.0)),
    };
    for (mut text, mut c, pct) in &mut texts {
        let want = if pct {
            format!("{}%", (p * 100.0).round() as u32)
        } else {
            label.to_string()
        };
        if text.0 != want {
            text.0 = want;
        }
        c.set_if_neq(TextColor(if pct && full { Color::srgb(1.0, 0.85, 0.25) } else if pct { Color::WHITE } else { color }));
    }
}

/// Забрать из клетки одну штуку или всё.
pub fn take(slot: &mut Option<Stack>, all: bool) -> Option<Stack> {
    let s = slot.as_mut()?;
    if all || s.count <= 1 {
        return slot.take();
    }
    s.count -= 1;
    Some(Stack { count: 1, ..*s })
}

/// Модель предмета и её центр (строится один раз на вид).
fn model(assets: &mut DropAssets, meshes: &mut Assets<Mesh>, stack: &Stack) -> (Handle<Mesh>, Vec3, Vec3) {
    assets
        .meshes
        .entry((stack.item, stack.mods.parts))
        .or_insert_with(|| {
            let mesh = crate::hands::models::item_with(stack.item, stack.mods.parts);
            let (mut center, mut half) = (Vec3::ZERO, Vec3::splat(0.1));
            if let Some(bevy::mesh::VertexAttributeValues::Float32x3(v)) =
                mesh.attribute(Mesh::ATTRIBUTE_POSITION)
            {
                let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
                for p in v {
                    lo = lo.min(Vec3::from(*p));
                    hi = hi.max(Vec3::from(*p));
                }
                center = (lo + hi) / 2.0;
                half = (hi - lo) / 2.0;
            }
            (meshes.add(mesh), center, half)
        })
        .clone()
}

fn spawn_drops(
    mut commands: Commands,
    time: Res<Time>,
    mut msgs: MessageReader<DropItem>,
    mut net: MessageReader<NetSpawnDrop>,
    mut assets: ResMut<DropAssets>,
    mut meshes: ResMut<Assets<Mesh>>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
) {
    let Ok(cam) = camera.single() else {
        msgs.clear();
        net.clear();
        return;
    };
    let now = time.elapsed_secs();
    // Пришедшее из сети ставится сразу со своим номером (`net::sync_drops`).
    let list: Vec<(DropItem, Option<u64>)> = msgs.read().map(|m| (*m, None)).chain(net.read().map(|n| (n.drop, Some(n.id)))).collect();
    for (k, (m, id)) in list.into_iter().enumerate() {
        let fwd = cam.forward().as_vec3();
        let (at, vel) = m.at.unwrap_or_else(|| {
            // Бросок из рук вперёд и чуть вверх.
            let side = cam.right().as_vec3() * 0.15;
            (
                cam.translation() + fwd * 0.6 + side - Vec3::Y * 0.25,
                fwd * 4.0 + Vec3::Y * 2.2,
            )
        });
        let (mesh, center, half) = model(&mut assets, &mut meshes, &m.stack);
        // Минерал выглядит так же, как выпавший самородок.
        let gem = match m.stack.item {
            Item::Ore(o) => Some(o),
            _ => None,
        };
        let scale = world_scale(m.stack.item);
        let long = m.stack.item.tool().is_some() || matches!(m.stack.item, Item::Fish(_));
        // Спокойный ложится самой тонкой стороной вниз (постройки стоят как есть);
        // крутящийся длинный — плашмя, остальное стоит.
        let quarter = std::f32::consts::FRAC_PI_2;
        let glow = matches!(m.stack.item, Item::Torch | Item::Lamp);
        let lay = if gem.is_some() || glow {
            // Факел и фонарь стоят: огонь сверху.
            Quat::IDENTITY
        } else if m.calm && !m.stack.item.station() {
            if half.x <= half.y && half.x <= half.z {
                Quat::from_rotation_z(quarter)
            } else if half.z <= half.y {
                Quat::from_rotation_x(quarter)
            } else {
                Quat::IDENTITY
            }
        } else if long && !m.calm {
            Quat::from_rotation_x(quarter)
        } else {
            Quat::IDENTITY
        };
        // Спокойный лежит прямо на полу: центр выше пола на половину высоты модели.
        let flat = if gem.is_some() { 0.12 * crate::camp::underground::GEM_SIZE } else { ((lay * half).y.abs() * scale).max(0.03) };
        // Тело по размеру модели, а не шар 0,2 м в середине (крупные предметы вроде нуба
        // проваливались наполовину и пропускали сквозь себя). Мелкие остаются как были.
        let extent = if gem.is_some() { Vec3::splat(HALF) } else { (lay * half).abs() * scale };
        let radius = extent.x.max(extent.z).max(HALF);
        let tall = if m.calm { flat } else { extent.y.max(HALF) };
        let phase = (now * 7.3 + k as f32 * 1.7) % std::f32::consts::TAU;
        // Спокойный падает на ту сторону, на которую приземлился. Факел и фонарь стоят: огонь сверху.
        let tumble = if m.calm && !glow {
            let size = if gem.is_some() { Vec3::splat(flat) } else { (lay * half).abs() * scale };
            // Из сохранения (без скорости) — сразу на каком-нибудь боку, а не строем.
            let still = vel.length() < 0.1;
            let side = if still { (at.x * 3.7 + at.z * 5.3).rem_euclid(std::f32::consts::TAU) } else { 0.0 };
            crate::item_physics::Tumble::lying(size, gem.is_some(), Quat::from_rotation_y(phase) * Quat::from_rotation_x(side))
        } else {
            crate::item_physics::Tumble::default()
        };
        let mat = assets.mat.clone();
        let ent = commands
            .spawn((
                Dropped {
                    stack: m.stack,
                    born: now,
                    spark: 0.0,
                    phase,
                    calm: m.calm,
                },
                ItemBody::new(vel, tall, radius),
                tumble,
                Transform::from_translation(at),
                Visibility::Visible,
            ))
            .with_children(|c| {
                c.spawn((DropSprite, Transform::default(), Visibility::Inherited))
                    .with_children(|s| {
                        if let Some(o) = gem {
                            s.spawn((
                                crate::camp::underground::GemLook { mineral: o, layer: None, scale: 1.0 },
                                Transform::from_translation(Vec3::Y * (0.12 * crate::camp::underground::GEM_SIZE - flat)),
                                Visibility::Inherited,
                            ));
                            return;
                        }
                        if crate::structures::pearls::is_pearl(m.stack.item) {
                            s.spawn((crate::structures::pearls::PearlLook { item: m.stack.item, r: half.y * scale, layer: None }, Transform::default(), Visibility::Inherited)).with_child(PointLight {
                                color: crate::structures::pearls::light(m.stack.item),
                                intensity: 14_000.0,
                                range: 7.0,
                                shadow_maps_enabled: false,
                                ..default()
                            });
                            return;
                        }
                        let mut e = s.spawn((
                            Mesh3d(mesh),
                            MeshMaterial3d(mat),
                            Transform::from_translation(lay * (-center * scale))
                                .with_rotation(lay)
                                .with_scale(Vec3::splat(scale)),
                        ));
                        // Лежащий отбрасывает тень, как кристалл; крутящийся — нет.
                        if !m.calm {
                            e.insert(NotShadowCaster);
                        }
                        if glow {
                            let lamp = m.stack.item == Item::Lamp;
                            s.spawn((
                                DropGlow { lamp, size: half.x.min(half.z) * scale, out: false },
                                Transform::from_xyz(0.0, if lamp { 0.0 } else { half.y * scale }, 0.0),
                                Visibility::Inherited,
                            ));
                        }
                    });
            })
            .id();
        if let Some(id) = id {
            commands.entity(ent).insert(NetDrop(id));
        }
    }
}

/// Старые предметы исчезают.
fn expire(mut commands: Commands, time: Res<Time>, drops: Query<(Entity, &Dropped, &ItemBody)>) {
    for (e, d, b) in &drops {
        if !b.held && time.elapsed_secs() - d.born > LIFETIME {
            commands.entity(e).despawn();
        }
    }
}

/// Кусочек крутится и покачивается над землёй; в полёте кувыркается.
fn spin(
    time: Res<Time>,
    mut drops: Query<(&mut Dropped, &ItemBody, &crate::item_physics::Tumble, &Children), Without<DropSprite>>,
    mut sprites: Query<&mut Transform, With<DropSprite>>,
) {
    let t = time.elapsed_secs();
    for (mut d, b, tumble, children) in &mut drops {
        let bob = if d.calm {
            0.0
        } else if b.resting {
            (t * 2.2 + d.phase).sin() * 0.04 + 0.1
        } else if b.floating {
            (t * 1.6 + d.phase).sin() * 0.05
        } else {
            0.0
        };
        let yaw = if b.held || d.calm { d.phase } else { t * 1.1 + d.phase };
        let dt = time.delta_secs();
        // Скользит — чуть поворачивается, как кристалл.
        if d.calm && tumble.size.is_none() && !b.held && !b.resting {
            d.phase = (d.phase + b.vel.xz().length() * dt * 2.0) % std::f32::consts::TAU;
        }
        // Наклон и кувырок — `item_physics::Tumble`: в руке раскачивается, в полёте крутится.
        for c in children.iter() {
            if let Ok(mut s) = sprites.get_mut(c) {
                s.translation = Vec3::Y * bob;
                // Лежащий на боку поворачивает сама физика (`Tumble::size`).
                s.rotation = if tumble.size.is_some() { tumble.rot } else { tumble.rot * Quat::from_rotation_y(yaw) };
            }
        }
    }
}

/// Искорки: вылетают из лежащих предметов, поднимаются и гаснут.
fn sparkles(
    mut commands: Commands,
    time: Res<Time>,
    assets: Res<DropAssets>,
    mut drops: Query<(&mut Dropped, &Transform)>,
    mut sparks: Query<(Entity, &mut Sparkle, &mut Transform), Without<Dropped>>,
) {
    let dt = time.delta_secs().min(0.05);
    for (mut d, tf) in &mut drops {
        if d.calm {
            continue;
        }
        d.spark -= dt;
        if d.spark > 0.0 {
            continue;
        }
        d.spark = 0.22;
        d.phase = (d.phase + 2.39996) % std::f32::consts::TAU;
        let a = d.phase;
        let off = Vec3::new(a.cos(), 0.0, a.sin()) * 0.18;
        commands.spawn((
            Sparkle {
                vel: Vec3::new(off.x * 0.6, 0.55, off.z * 0.6),
                life: 1.1,
                age: 0.0,
            },
            Mesh3d(assets.spark.clone()),
            MeshMaterial3d(assets.spark_mats[(a * 10.0) as usize % assets.spark_mats.len()].clone()),
            Transform::from_translation(tf.translation + off),
            NotShadowCaster,
        ));
    }
    for (e, mut s, mut tf) in &mut sparks {
        s.age += dt;
        if s.age >= s.life {
            commands.entity(e).despawn();
            continue;
        }
        tf.translation += s.vel * dt;
        s.vel *= (-1.2 * dt).exp();
        let k = 1.0 - s.age / s.life;
        tf.scale = Vec3::splat(k);
        tf.rotate_y(dt * 4.0);
    }
}

/// Луч взгляда: насколько далеко вдоль взгляда лежит точка, если она под прицелом.
pub fn ray_hit(cam: &GlobalTransform, at: Vec3, radius: f32) -> Option<f32> {
    let o = cam.translation();
    let dir = cam.forward().as_vec3();
    let v = at - o;
    let along = v.dot(dir);
    if along <= 0.0 || v.length() > REACH + radius {
        return None;
    }
    (v.cross(dir).length() < radius).then_some(along)
}

fn aim_drops(
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    drops: Query<(Entity, &Dropped, &Transform)>,
    mut interact: ResMut<Interact>,
) {
    let Ok(cam) = camera.single() else {
        return;
    };
    for (e, d, tf) in &drops {
        if let Some(dist) = ray_hit(cam, tf.translation + Vec3::Y * 0.1, 0.42) {
            interact.offer_item(e, dist, d.stack.item, d.stack.count, tf.translation);
            if interact.target == Some(e) {
                interact.name = Some(d.stack.name());
            }
        }
    }
}

/// Через сколько секунд после броска предмет можно подобрать, просто встав на него.
const AUTO_PICK_DELAY: f32 = 1.5;
/// Радиус автоподбора вокруг ног, м.
const AUTO_PICK_R: f32 = 1.1;

/// E по предмету под прицелом, а ещё всё, на чём стоишь (как в Minecraft):
/// сколько влезает — летит в инвентарь, остальное лежит.
#[allow(clippy::too_many_arguments)]
fn pickup(
    mut commands: Commands,
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    interact: Res<Interact>,
    inv: Res<Inventory>,
    player: Query<&Transform, (With<crate::player::Player>, Without<Dropped>)>,
    mut drops: Query<(Entity, &mut Dropped, &Transform, &ItemBody, Option<&NetDrop>)>,
    mut gain: MessageWriter<Gain>,
    mut ask: ResMut<crate::net::sync_drops::Ask>,
) {
    let now = time.elapsed_secs();
    let feet = player.single().ok().map(|t| t.translation);
    let pressed = keys.just_pressed(KeyCode::KeyE).then_some(interact.target).flatten();
    // Место в инвентаре считаем на копии: несколько предметов за кадр не переполнят его.
    let mut sim = inv.copy();
    for (e, mut d, tf, body, net) in &mut drops {
        let near = feet.is_some_and(|f| {
            let v = tf.translation - f;
            Vec2::new(v.x, v.z).length() < AUTO_PICK_R && v.y > -0.6 && v.y < 2.0
        });
        // Спокойные, как кристаллы, берутся только на E: иначе их не потолкать.
        let auto = near && !d.calm && !body.held && now - d.born > AUTO_PICK_DELAY;
        if !auto && pressed != Some(e) {
            continue;
        }
        let item = d.stack.item;
        let fits = d.stack.count - sim.add_stack(d.stack);
        if fits == 0 {
            continue;
        }
        // Общий предмет в сети: гость просит хоста, достаётся одному (`net::sync_drops`).
        if let Some(n) = net
            && ask.remote
        {
            ask.take(n.0, fits, now);
            continue;
        }
        gain.write(Gain {
            item,
            count: fits,
            at: tf.translation,
            wear: d.stack.wear,
            mods: Some(d.stack.mods),
        });
        d.stack.count -= fits;
        if d.stack.count == 0 {
            commands.entity(e).despawn();
        }
    }
}

// ---------- Карточка предмета под прицелом ----------

#[derive(Component)]
struct HoverCard;
#[derive(Component)]
struct CardName;
#[derive(Component)]
struct CardPlus;
#[derive(Component)]
struct CardPrice;
#[derive(Component)]
struct CardPriceText;
#[derive(Component)]
struct CardInfo;

/// Подсказка в стиле промпта «Pixel-art 3D» (этап 5, реф 02/04/05): тёмная полупрозрачная
/// скруглённая плашка, белое имя по центру, тонкая линия, ряд «+» цвета редкости
/// (зелёный ++, синий +++ …), цена в зелёной «таблетке» с обводкой букв ($130).
const CARD_BG: Color = Color::srgba(0.03, 0.035, 0.05, 0.78);
const PRICE_BG: Color = Color::srgb(0.25, 0.68, 0.29);
const PRICE_EDGE: Color = Color::srgb(0.09, 0.30, 0.12);

fn spawn_hover_card(commands: &mut Commands, fonts: &crate::style::Fonts) {
    let shadow = TextShadow {
        offset: Vec2::new(2.0, 2.0),
        color: Color::srgba(0.0, 0.0, 0.0, 0.85),
    };
    // «Обводка» букв цены: тёмно-зелёная тень.
    let outline = TextShadow {
        offset: Vec2::new(2.0, 2.0),
        color: PRICE_EDGE,
    };
    commands
        .spawn((
            HoverCard,
            Node {
                position_type: PositionType::Absolute,
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: Val::Px(6.0),
                min_width: Val::Px(120.0),
                padding: UiRect::new(Val::Px(14.0), Val::Px(14.0), Val::Px(8.0), Val::Px(10.0)),
                border_radius: BorderRadius::all(Val::Px(10.0)),
                ..default()
            },
            BackgroundColor(CARD_BG),
            Visibility::Hidden,
            GlobalZIndex(7),
        ))
        .with_children(|card| {
            card.spawn((CardName, Text::new(""), fonts.text(24.0), TextColor(Color::WHITE), shadow, TextLayout::justify(Justify::Center)));
            // Тонкая линия под именем.
            card.spawn((
                Node {
                    width: Val::Percent(100.0),
                    height: Val::Px(2.0),
                    ..default()
                },
                BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.35)),
            ));
            card.spawn((CardPlus, Text::new(""), fonts.text(24.0), TextColor(Color::WHITE), shadow));
            card.spawn((
                CardPrice,
                Node {
                    padding: UiRect::axes(Val::Px(10.0), Val::Px(1.0)),
                    border: UiRect::all(Val::Px(2.0)),
                    border_radius: BorderRadius::all(Val::Px(12.0)),
                    ..default()
                },
                BackgroundColor(PRICE_BG),
                BorderColor::all(PRICE_EDGE),
            ))
            .with_children(|p| {
                p.spawn((CardPriceText, Text::new(""), fonts.text(16.0), TextColor(Color::WHITE), outline));
            });
            card.spawn((CardInfo, Text::new(""), fonts.text(16.0), TextColor(Color::srgb(0.78, 0.80, 0.86)), shadow));
        });
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn hover_card(
    interact: Res<Interact>,
    ui: Res<InventoryUi>,
    window: Query<&Window, With<bevy::window::PrimaryWindow>>,
    camera: Query<(&Camera, &GlobalTransform), With<PlayerCamera>>,
    mut card: Query<(&mut Node, &mut Visibility, &ComputedNode), (With<HoverCard>, Without<CardPrice>)>,
    mut price: Query<&mut Node, (With<CardPrice>, Without<HoverCard>)>,
    mut texts: ParamSet<(
        Query<&mut Text, With<CardName>>,
        Query<(&mut Text, &mut TextColor), With<CardPlus>>,
        Query<&mut Text, With<CardPriceText>>,
        Query<&mut Text, With<CardInfo>>,
    )>,
) {
    let Ok((mut node, mut vis, computed)) = card.single_mut() else {
        return;
    };
    let shown = (|| {
        let (item, count, at) = interact.item.filter(|_| !ui.open)?;
        let w = window.single().ok()?;
        let (cam, cam_tf) = camera.single().ok()?;
        let p = crate::inventory::ui::to_screen(w, cam, cam_tf, at + Vec3::Y * 0.25)?;
        Some((item, count, p, w.width(), w.height()))
    })();
    let Some((item, count, p, ww, wh)) = shown else {
        vis.set_if_neq(Visibility::Hidden);
        return;
    };
    // Над предметом по центру (как в рефах), не вылезает за окно.
    let size = computed.size() * computed.inverse_scale_factor();
    let x = (p.x - size.x / 2.0).clamp(8.0, (ww - size.x - 8.0).max(8.0));
    let y = (p.y - size.y - 28.0).clamp(8.0, (wh - size.y - 8.0).max(8.0));
    node.left = Val::Px(x.round());
    node.top = Val::Px(y.round());
    vis.set_if_neq(Visibility::Inherited);

    let name = interact.name.as_deref().unwrap_or(item.name());
    if let Ok(mut t) = texts.p0().single_mut()
        && t.0 != name
    {
        t.0 = name.to_string();
    }
    let (level, rc) = item.rarity();
    if let Ok((mut t, mut c)) = texts.p1().single_mut() {
        let plus = "+".repeat(level.max(1) as usize);
        if t.0 != plus {
            t.0 = plus;
        }
        c.set_if_neq(TextColor(Color::srgb(rc[0], rc[1], rc[2])));
    }
    // Цена из подписи вида «500 $» — в таблетке «$500».
    let cost = interact.note.as_deref().and_then(|n| n.strip_suffix(" $")).map(|n| format!("${}", n.trim()));
    // Без цены таблетка убирается из раскладки (не оставляет пустого места).
    if let Ok(mut n) = price.single_mut() {
        let d = if cost.is_some() { Display::Flex } else { Display::None };
        if n.display != d {
            n.display = d;
        }
    }
    if let Some(c) = &cost
        && let Ok(mut t) = texts.p2().single_mut()
        && t.0 != *c
    {
        t.0 = c.clone();
    }
    let (label, _) = item.kind();
    let info = match (&interact.note, cost.is_some()) {
        (Some(note), false) => format!("{label}, {note}"),
        _ if count > 1 => format!("{label} ×{count}"),
        _ => label.to_string(),
    };
    if let Ok(mut t) = texts.p3().single_mut()
        && t.0 != info
    {
        t.0 = info;
    }
}

/// Непрозрачность значка «E».
const PROMPT_ALPHA: f32 = 0.85;

/// Экранный значок: во столько раз крупнее обычного на расстоянии 1 м (дальше — меньше).
const SCREEN_NEAR: f32 = 2.8;
/// Пределы размера экранного значка (доли обычного).
const SCREEN_SCALE: (f32, f32) = (0.6, 2.6);

/// Размер экранного значка на расстоянии `d` м (доля обычного): ближе — крупнее.
fn screen_scale(d: f32) -> f32 {
    (SCREEN_NEAR / d.max(0.1)).clamp(SCREEN_SCALE.0, SCREEN_SCALE.1)
}

/// Значок «E» у объекта под прицелом. Два вида (настройка «Индикатор взаимодействия»):
/// - экранный (по умолчанию, правки 2026-12-11b): по центру объекта на экране, ездит вместе
///   с ним, когда крутишь камеру, растёт при приближении и уменьшается при отходе; плавно;
/// - над предметом: остриё над верхом объекта (по его рамке), а если рамки нет или верх
///   далеко от прицела — у точки, куда смотрит игрок.
///
/// Текст подсказки (`Interact::prompt`) не показывается.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub(crate) fn prompt(
    interact: Res<Interact>,
    ui: Res<InventoryUi>,
    settings: Res<crate::save::Settings>,
    time: Res<Time>,
    mut smooth: Local<Option<(Entity, Vec2, f32)>>,
    mut images: ResMut<Assets<Image>>,
    window: Query<&Window, With<bevy::window::PrimaryWindow>>,
    camera: Query<(&Camera, &GlobalTransform), With<PlayerCamera>>,
    targets: Query<(&GlobalTransform, Option<&bevy::camera::primitives::Aabb>)>,
    kids: Query<&Children>,
    mut q: Query<(&mut ImageNode, &mut Node, &mut Visibility), With<PromptText>>,
) {
    let Ok((mut img, mut node, mut vis)) = q.single_mut() else {
        return;
    };

    let (Ok(window), Ok((cam, cam_tf)), Some(e)) = (window.single(), camera.single(), interact.target) else {
        vis.set_if_neq(Visibility::Hidden);
        *smooth = None;
        return;
    };
    if interact.item.is_some() || ui.open {
        vis.set_if_neq(Visibility::Hidden);
        *smooth = None;
        return;
    }
    // У нового `ImageNode` картинка — прозрачная заглушка Bevy, а не `Handle::default()`:
    // из-за старой проверки значок так и оставался прозрачным и не был виден нигде.
    if img.image == Handle::default() || img.image == ImageNode::default().image {
        img.image = images.add(crate::death_system::key_badge('E'));
    }
    let look = cam_tf.translation() + cam_tf.forward() * interact.dist;
    // Рамка цели в мире: своя, а у дверей и построек без своего меша — общая рамка дочерних моделей.
    // Слишком большая (целая клетка лифта, вода) ничего не скажет — тогда точка взгляда.
    let frame = {
        let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
        if targets.get(e).is_ok_and(|(_, a)| a.is_none()) {
            for k in kids.iter_descendants(e) {
                let Ok((tf, Some(a))) = targets.get(k) else { continue };
                for c in 0..8 {
                    let s = Vec3::new(if c & 1 == 0 { -1.0 } else { 1.0 }, if c & 2 == 0 { -1.0 } else { 1.0 }, if c & 4 == 0 { -1.0 } else { 1.0 });
                    let p = tf.transform_point(Vec3::from(a.center) + Vec3::from(a.half_extents) * s);
                    lo = lo.min(p);
                    hi = hi.max(p);
                }
            }
        }
        (lo.x <= hi.x && (hi - lo).max_element() < 4.0).then_some((lo, hi))
    };
    let anchor = interact.anchor.or(frame.map(|(lo, hi)| (lo + hi) * 0.5));
    let top = interact.anchor.or(frame.map(|(lo, hi)| ((lo + hi) * 0.5).with_y(hi.y))).or_else(|| {
        let (tf, aabb) = targets.get(e).ok()?;
        let a = aabb?;
        Some(tf.transform_point(Vec3::from(a.center) + Vec3::Y * a.half_extents.y))
    });
    let win = Vec2::new(window.width(), window.height());
    let center = win * 0.5;
    let on = |p: Vec3| crate::inventory::ui::to_screen(window, cam, cam_tf, p);
    let sf = window.scale_factor();
    let k = crate::death_system::key_badge_scale(window.physical_height() as f32) / sf;
    let (w, h) = crate::death_system::KEY_BADGE;
    if settings.prompt_screen {
        // Середина объекта (по рамке) или точка взгляда.
        let mid = anchor.or_else(|| targets.get(e).ok().and_then(|(tf, aabb)| aabb.map(|a| tf.transform_point(Vec3::from(a.center))))).unwrap_or(look);
        let Some(want) = on(mid) else {
            vis.set_if_neq(Visibility::Hidden);
            *smooth = None;
            return;
        };
        let scale = screen_scale(cam_tf.translation().distance(mid));
        // Новый объект: значок вырастает из маленького на месте; дальше догоняет плавно.
        let (pos, s) = match *smooth {
            Some((was, p, s)) if was == e => {
                let a = 1.0 - (-time.delta_secs() * 18.0).exp();
                (p.lerp(want, a), s + (scale - s) * (1.0 - (-time.delta_secs() * 10.0).exp()))
            }
            _ => (want, scale * 0.4),
        };
        *smooth = Some((e, pos, s));
        // Целое число точек экрана на пиксель значка: рисунок не размывается, растёт ступеньками.
        let px = (k * s * sf).round().max(1.0);
        let size = Vec2::new(w, h) * px / sf;
        let at = ((pos - size * 0.5) * sf).round() / sf;
        node.left = Val::Px(at.x);
        node.top = Val::Px(at.y);
        node.width = Val::Px(size.x);
        node.height = Val::Px(size.y);
        vis.set_if_neq(Visibility::Inherited);
        return;
    }
    *smooth = None;
    let tip = top
        .and_then(|p| on(p + Vec3::Y * 0.1))
        .filter(|s| s.distance(center) < win.y * 0.3)
        .or_else(|| on(look).map(|s| s + Vec2::new(0.0, -win.y * 0.04)));
    let Some(tip) = tip else {
        vis.set_if_neq(Visibility::Hidden);
        return;
    };
    let size = Vec2::new(w, h) * k;
    let at = ((tip - Vec2::new(size.x * 0.5, size.y)) * sf).round() / sf;
    node.left = Val::Px(at.x);
    node.top = Val::Px(at.y);
    node.width = Val::Px(size.x);
    node.height = Val::Px(size.y);
    vis.set_if_neq(Visibility::Inherited);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_badge_grows_when_close() {
        assert!(screen_scale(1.0) > screen_scale(3.0));
        assert_eq!(screen_scale(0.2), SCREEN_SCALE.1);
        assert_eq!(screen_scale(50.0), SCREEN_SCALE.0);
    }
}
