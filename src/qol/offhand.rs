//! Вторая рука: клетка `Inventory::off`, обмен (F), вид слева, подсказка клавиши.
//! Использование (R) — в `craft::place`: там же, где ставят из главной руки.

use crate::hands::{HandAssets, mirrored, offhand_pose};
use crate::inventory::{Inventory, Item, Notice, inventory_closed};
use crate::player::{Player, PlayerCamera};
use crate::save::Settings;
use bevy::camera::visibility::RenderLayers;
use bevy::light::NotShadowCaster;
use bevy::platform::collections::HashMap;
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ColorWrites, RenderPipelineDescriptor, SpecializedMeshPipelineError};

/// Чем кончился обмен рук.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Swap {
    Done,
    Nothing,
    TwoHanded,
}

/// Меняет выбранную клетку хотбара и вторую руку местами.
pub fn swap(inv: &mut Inventory) -> Swap {
    let sel = inv.selected;
    if inv.slots[sel].is_none() && inv.off.is_none() {
        return Swap::Nothing;
    }
    if inv.held().is_some_and(Item::two_handed) {
        return Swap::TwoHanded;
    }
    let (main, off) = (inv.slots[sel], inv.off);
    inv.slots[sel] = off;
    inv.off = main;
    Swap::Done
}

/// Буква клавиши для подсказки и файла настроек.
pub fn key_letter(k: KeyCode) -> String {
    format!("{k:?}").trim_start_matches("Key").to_string()
}

/// Буквы, жёстко занятые другими действиями (ходьба, E, Q, H, M, B, G, V, T — чат, Y, L, C, Z — зум):
/// обмен рук и вторую руку на них не назначить, иначе одно нажатие делало бы два дела.
pub const RESERVED: [KeyCode; 16] = [
    KeyCode::KeyW,
    KeyCode::KeyA,
    KeyCode::KeyS,
    KeyCode::KeyD,
    KeyCode::KeyE,
    KeyCode::KeyQ,
    KeyCode::KeyH,
    KeyCode::KeyM,
    KeyCode::KeyB,
    KeyCode::KeyG,
    KeyCode::KeyV,
    KeyCode::KeyT,
    KeyCode::KeyY,
    KeyCode::KeyL,
    KeyCode::KeyC,
    KeyCode::KeyZ,
];

/// Клавишу можно назначить на обмен рук или вторую руку.
pub fn bindable(k: KeyCode) -> bool {
    !RESERVED.contains(&k)
}

/// Клавиша по букве из файла настроек.
pub fn key_from(v: &str) -> Option<KeyCode> {
    use KeyCode::*;
    let all = [
        KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM, KeyN, KeyO, KeyP, KeyQ, KeyR, KeyS, KeyT, KeyU, KeyV, KeyW, KeyX, KeyY,
        KeyZ,
    ];
    all.into_iter().find(|k| key_letter(*k).eq_ignore_ascii_case(v.trim()))
}

#[allow(clippy::too_many_arguments)]
fn swap_key(
    keys: Res<ButtonInput<KeyCode>>,
    settings: Res<Settings>,
    chat: Res<crate::chat::ChatState>,
    map: Res<crate::map::MapUi>,
    death: Res<crate::death_system::DeathState>,
    (lock, eat): (Res<crate::hands::HandLock>, Res<crate::viewmodel::eating::Eating>),
    mut inv: ResMut<Inventory>,
    mut notice: ResMut<Notice>,
) {
    // Заброшенная удочка, еда, чат, карта и смерть обмену не мешают быть прерванными — просто не меняем.
    if !keys.just_pressed(settings.key_swap) || chat.open || map.busy() || !death.alive() || lock.0 || eat.active() {
        return;
    }
    if swap(&mut inv) == Swap::TwoHanded {
        notice.0 = Some("Нужны обе руки".into());
    }
}

// ---------- вид ----------

#[derive(Component)]
pub struct OffRoot;

/// Модель во второй руке (пламя факела вешает `torch`).
#[derive(Component)]
pub struct OffModel;

#[derive(Default)]
struct OffView {
    shown: Option<(Item, [u8; 3])>,
    /// Отражённые модели.
    meshes: HashMap<(Item, [u8; 3]), Handle<Mesh>>,
    /// 0 — на месте, 1 — за кадром.
    away: f32,
    bob: f32,
    sway: Vec2,
    last: Option<Vec2>,
}

/// Скорость подъёма и опускания: вся смена около 0,2 с.
const RAISE: f32 = 9.0;

/// Невидимая копия предмета второй руки: пишет только глубину. Прозрачный материал глубину не пишет,
/// и сквозь переднюю стенку просвечивали задние — грани налезали друг на друга (правка 2026-12-16).
/// Теперь видна только ближняя поверхность, а сквозь неё — мир.
#[derive(Asset, AsBindGroup, TypePath, Clone, Default)]
pub struct DepthOnly {}

impl MaterialExtension for DepthOnly {
    fn specialize(_: &MaterialExtensionPipeline, descriptor: &mut RenderPipelineDescriptor, _: &MeshVertexBufferLayoutRef, _: MaterialExtensionKey<Self>) -> Result<(), SpecializedMeshPipelineError> {
        if let Some(f) = descriptor.fragment.as_mut() {
            for t in f.targets.iter_mut().flatten() {
                t.write_mask = ColorWrites::empty();
            }
        }
        Ok(())
    }
}

type DepthMaterial = ExtendedMaterial<StandardMaterial, DepthOnly>;

#[derive(Component)]
struct OffDepth;

/// Непрозрачность предмета во второй руке.
const OFF_ALPHA: f32 = 0.88;

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn view(
    mut commands: Commands,
    time: Res<Time>,
    assets: Option<Res<HandAssets>>,
    (lib, cfg, mut mesh_assets, mut mats): (Res<crate::viewmodel::AnimLibrary>, Res<crate::hands::swing::ToolAnimationConfig>, ResMut<Assets<Mesh>>, ResMut<Assets<StandardMaterial>>),
    inv: Res<Inventory>,
    (carry, death): (Res<crate::item_physics::Carry>, Res<crate::death_system::DeathState>),
    main: Query<&RenderLayers, With<crate::hands::HeldModel>>,
    cam: Query<Entity, With<PlayerCamera>>,
    player: Query<&Player>,
    mut root: Query<(&mut Transform, &mut Visibility), (With<OffRoot>, Without<OffModel>)>,
    mut model: Query<(&mut Transform, &mut Mesh3d), (With<OffModel>, Without<OffRoot>)>,
    (mut st, mut depth_mats, mut depth): (Local<OffView>, ResMut<Assets<DepthMaterial>>, Query<&mut Mesh3d, (With<OffDepth>, Without<OffModel>)>),
) {
    let (Some(assets), Ok(cam)) = (assets, cam.single()) else { return };
    let (Ok((mut root_tf, mut vis)), Ok((mut tf, mut mesh))) = (root.single_mut(), model.single_mut()) else {
        if let Ok(layer) = main.single() {
            // Предмет во второй руке полупрозрачный (просьба пользователя). 0,7 без задних граней было слишком бледно.
            let mut m = mats.get(&assets.material()).cloned().unwrap_or_default();
            m.base_color = m.base_color.with_alpha(OFF_ALPHA);
            m.alpha_mode = AlphaMode::Blend;
            let mat = mats.add(m);
            let solid = depth_mats.add(ExtendedMaterial { base: StandardMaterial::default(), extension: DepthOnly {} });
            commands.entity(cam).with_children(|c| {
                c.spawn((OffRoot, Transform::IDENTITY, Visibility::Hidden)).with_children(|r| {
                    r.spawn((OffModel, Mesh3d::default(), MeshMaterial3d(mat), Transform::IDENTITY, NotShadowCaster, layer.clone()))
                        .with_child((OffDepth, Mesh3d::default(), MeshMaterial3d(solid), Transform::IDENTITY, NotShadowCaster, layer.clone()));
                });
            });
        }
        return;
    };
    let dt = time.delta_secs().min(0.05);
    let want = inv.off_active().map(|s| (s.item, s.mods.parts));
    let hide = st.shown != want || carry.0.is_some();
    let to = if hide || want.is_none() { 1.0f32 } else { 0.0 };
    st.away += (to - st.away).clamp(-RAISE * dt, RAISE * dt);
    if st.shown != want && (st.away >= 1.0 || st.shown.is_none()) {
        st.away = 1.0;
        st.shown = want;
        if let Some((item, parts)) = want {
            // Фонарь во второй руке рисует `held_light` (объёмная модель со стеклом и светом).
            mesh.0 = st
                .meshes
                .entry((item, parts))
                .or_insert_with(|| {
                    let m = if item == Item::Lamp { Mesh::from(Cuboid::new(1e-4, 1e-4, 1e-4)) } else { crate::hands::models::item_with(item, parts) };
                    mesh_assets.add(mirrored(m))
                })
                .clone();
            if let Ok(mut d) = depth.single_mut() {
                d.0 = mesh.0.clone();
            }
            *tf = offhand_pose(item, &assets, &lib, &cfg);
        }
    }
    let raise = death.viewmodel_raise();
    let visible = st.shown.is_some() && raise > 0.0 && st.away < 1.0;
    vis.set_if_neq(if visible { Visibility::Inherited } else { Visibility::Hidden });
    let Ok(p) = player.single() else { return };
    // Покачивание при ходьбе и отставание от взгляда — как у главной руки, но зеркально и слабее.
    let speed = p.velocity.with_y(0.0).length();
    if p.on_ground {
        st.bob += dt * (2.0 + speed * 1.3);
    }
    let look = Vec2::new(p.yaw, p.pitch);
    let turn = (look - st.last.unwrap_or(look)) / dt.max(1e-4);
    st.last = Some(look);
    let k = 1.0 - (-8.0 * dt).exp();
    st.sway = st.sway.lerp((turn * 0.006).clamp(Vec2::splat(-0.03), Vec2::splat(0.03)), k);
    let walk = (speed / 5.0).min(1.0);
    let idle = 0.004 * (time.elapsed_secs() * 1.4).sin();
    let down = st.away * st.away * 0.4 + (1.0 - raise) * 0.35;
    root_tf.translation = Vec3::new(
        -0.010 * walk * (st.bob).sin() + st.sway.x,
        idle - 0.012 * walk * (st.bob * 2.0).sin().abs() - down - st.sway.y,
        0.0,
    );
}

/// Подпись клавиши у клетки второй руки.
#[derive(Component)]
pub struct KeyHint;

fn hint(settings: Res<Settings>, mut q: Query<&mut Text, With<KeyHint>>) {
    for mut t in &mut q {
        let want = key_letter(settings.key_swap);
        if t.0 != want {
            t.0 = want;
        }
    }
}

/// Отладка: /off <предмет> — положить во вторую руку, `/off` — убрать.
#[cfg(debug_assertions)]
fn debug_cmd(mut cmds: MessageReader<crate::chat::ChatCommand>, mut inv: ResMut<Inventory>) {
    for c in cmds.read() {
        if let Some(rest) = c.0.trim().strip_prefix("off") {
            inv.off = Item::from_id(rest.trim()).filter(|i| !i.two_handed()).map(|i| crate::inventory::Stack::new(i, 1));
        }
    }
}

pub struct OffhandPlugin;

impl Plugin for OffhandPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<DepthMaterial>::default());
        app.add_systems(Update, (swap_key.run_if(crate::menu::playing).run_if(inventory_closed), view, hint));
        #[cfg(debug_assertions)]
        app.add_systems(Update, debug_cmd);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::Stack;

    fn st(i: Item) -> Option<Stack> {
        Some(Stack::new(i, 1))
    }

    #[test]
    fn swap_all_combinations() {
        let mut inv = Inventory::empty();
        assert_eq!(swap(&mut inv), Swap::Nothing);
        inv.slots[0] = st(Item::Wood);
        assert_eq!(swap(&mut inv), Swap::Done);
        assert_eq!((inv.slots[0], inv.off), (None, st(Item::Wood)));
        inv.slots[0] = st(Item::Torch);
        assert_eq!(swap(&mut inv), Swap::Done);
        assert_eq!((inv.slots[0], inv.off), (st(Item::Wood), st(Item::Torch)));
        inv.slots[0] = None;
        assert_eq!(swap(&mut inv), Swap::Done);
        assert_eq!((inv.slots[0], inv.off), (st(Item::Torch), None));
    }

    #[test]
    fn two_handed_is_refused_and_hides_offhand() {
        let mut inv = Inventory::empty();
        inv.off = st(Item::Torch);
        for item in [Item::Scythe, Item::EarthStaff, Item::FishingRod] {
            inv.slots[0] = st(item);
            assert_eq!(swap(&mut inv), Swap::TwoHanded);
            assert_eq!(inv.off, st(Item::Torch));
            assert!(inv.off_active().is_none());
        }
        inv.slots[0] = st(Item::Pickaxe);
        assert_eq!(inv.off_active(), st(Item::Torch));
        assert_eq!(Item::all().into_iter().filter(|i| i.two_handed()).count(), 3);
    }

    #[test]
    fn keys_round_trip() {
        assert_eq!(key_from(&key_letter(KeyCode::KeyF)), Some(KeyCode::KeyF));
        assert_eq!(key_from("r"), Some(KeyCode::KeyR));
        assert_eq!(key_from("??"), None);
    }
}
