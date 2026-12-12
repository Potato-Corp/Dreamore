//! Эффекты осмотра на H (docs/archive/SWORD_INSPECT.md): блик, бегущий по клинку ступеньками от хвата
//! к острию, искра у кончика на пике блеска и пиксельный шлейф за кончиком на быстрых оборотах.
//! Что показывать, решает `animate` (ресурс `InspectFx`), здесь — только сущности.

use super::{HeldModel, ToolPivot, ViewRoot};
use bevy::camera::visibility::RenderLayers;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;

/// Что рисовать в этом кадре (пишет `animate`).
#[derive(Resource, Default, Clone, Copy, Debug)]
pub struct InspectFx {
    /// Доля длины от хвата до головы, где сейчас блик (уже ступеньками).
    pub glint: Option<f32>,
    /// Искра у кончика, 0..1 (размер).
    pub sparkle: f32,
    /// Быстрый оборот: шлейф за кончиком.
    pub fast: bool,
    /// Голова инструмента в осях ToolPivot.
    pub head: Vec3,
}

/// Запрос осмотра из чата (`/inspect sword|axe|hammer [клип]`, для снимков): предмет кладётся в руку.
#[derive(Resource, Default)]
pub struct InspectRequest(pub Option<Option<String>>);

pub(super) fn chat(
    mut cmds: MessageReader<crate::chat::ChatCommand>,
    mut req: ResMut<InspectRequest>,
    mut inv: ResMut<crate::inventory::Inventory>,
    mut frame: Local<u32>,
) {
    use crate::inventory::{Item, Stack};
    // Для снимков без чата (открытый чат прерывает осмотр): DREAMORE_INSPECT="<кадр> sword|axe [клип]".
    *frame += 1;
    let env = std::env::var("DREAMORE_INSPECT").ok().and_then(|v| {
        let (at, rest) = v.split_once(' ')?;
        (at.parse::<u32>().ok()? == *frame).then(|| format!("inspect {rest}"))
    });
    let chat: Vec<String> = cmds.read().map(|c| c.0.clone()).chain(env).collect();
    for c in chat {
        let parts: Vec<&str> = c.split_whitespace().collect();
        if parts.first() != Some(&"inspect") {
            continue;
        }
        let item = match parts.get(1) {
            Some(&"axe") => Item::Axe,
            Some(&"hammer") => Item::Hammer,
            _ => Item::Sword,
        };
        let sel = inv.selected;
        inv.slots[sel] = Some(Stack::new(item, 1));
        req.0 = Some(parts.get(2).map(|s| s.to_string()));
    }
}

#[derive(Component)]
pub(super) struct Glint;

#[derive(Component)]
pub(super) struct Sparkle;

/// Сегмент шлейфа: 1 — ближний к кончику (ярче), 3 — дальний.
#[derive(Component)]
pub(super) struct Trail(usize);

/// Ступеней блика вдоль клинка (пиксельный шаг, а не плавное скольжение).
pub const GLINT_STEPS: f32 = 9.0;
/// Сегментов шлейфа.
const TRAIL: usize = 3;

type FxQuery<'w, 's, A, B> = Query<
    'w,
    's,
    (&'static mut Transform, &'static mut Visibility),
    (With<A>, Without<B>, Without<ToolPivot>, Without<super::HandPivot>, Without<Trail>),
>;
type TrailQuery<'w, 's> = Query<
    'w,
    's,
    (&'static Trail, &'static mut Transform, &'static mut Visibility),
    (Without<ToolPivot>, Without<super::HandPivot>, Without<Glint>, Without<Sparkle>),
>;

#[allow(clippy::too_many_arguments)]
pub(super) fn sync(
    mut commands: Commands,
    fx: Res<InspectFx>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    tool_pivot: Query<(Entity, &Transform), With<ToolPivot>>,
    hand_pivot: Query<&Transform, (With<super::HandPivot>, Without<ToolPivot>)>,
    root: Query<Entity, With<ViewRoot>>,
    held: Query<&RenderLayers, With<HeldModel>>,
    (mut glint, mut sparkle, mut trail): (FxQuery<Glint, Sparkle>, FxQuery<Sparkle, Glint>, TrailQuery),
    mut tips: Local<Vec<Vec3>>,
) {
    let (Ok((tp, tp_tf)), Ok(hp_tf), Ok(root), Ok(layer)) = (tool_pivot.single(), hand_pivot.single(), root.single(), held.single()) else {
        return;
    };
    // Создаём один раз: блик и искра — дочерние хвата, шлейф — дочерний плеча (ViewRoot).
    if glint.is_empty() {
        let unlit = |c: Color, materials: &mut Assets<StandardMaterial>| {
            materials.add(StandardMaterial {
                base_color: c,
                unlit: true,
                alpha_mode: AlphaMode::Blend,
                ..default()
            })
        };
        let band = meshes.add(Cuboid::new(0.036, 0.028, 0.08));
        let ray = meshes.add(Cuboid::new(0.016, 0.17, 0.016));
        let dot = meshes.add(Cuboid::new(0.026, 0.026, 0.026));
        let white = unlit(Color::srgba(1.0, 1.0, 0.97, 0.92), &mut materials);
        commands.entity(tp).with_children(|c| {
            c.spawn((Glint, Mesh3d(band), MeshMaterial3d(white.clone()), Transform::IDENTITY, Visibility::Hidden, NotShadowCaster, layer.clone()));
            c.spawn((Sparkle, Transform::IDENTITY, Visibility::Hidden)).with_children(|s| {
                for r in [0.0f32, 90.0] {
                    s.spawn((
                        Mesh3d(ray.clone()),
                        MeshMaterial3d(white.clone()),
                        Transform::from_rotation(Quat::from_rotation_x(r.to_radians())),
                        NotShadowCaster,
                        layer.clone(),
                    ));
                }
            });
        });
        // Шлейф: белый у кончика, дальше — светло-голубой и бледнее.
        let colors = [Color::srgba(1.0, 1.0, 1.0, 0.75), Color::srgba(0.75, 0.9, 1.0, 0.5), Color::srgba(0.6, 0.8, 1.0, 0.28)];
        commands.entity(root).with_children(|c| {
            for (i, col) in colors.into_iter().enumerate().take(TRAIL) {
                c.spawn((
                    Trail(i + 1),
                    Mesh3d(dot.clone()),
                    MeshMaterial3d(unlit(col, &mut materials)),
                    Transform::IDENTITY,
                    Visibility::Hidden,
                    NotShadowCaster,
                    layer.clone(),
                ));
            }
        });
        return;
    }
    let head = fx.head;
    let up = head.normalize_or(Vec3::Y);
    let turn = Quat::from_rotation_arc(Vec3::Y, up);
    if let Ok((mut tf, mut vis)) = glint.single_mut() {
        match fx.glint {
            Some(u) => {
                tf.translation = head * u;
                tf.rotation = turn;
                *vis = Visibility::Inherited;
            }
            None => *vis = Visibility::Hidden,
        }
    }
    if let Ok((mut tf, mut vis)) = sparkle.single_mut() {
        if fx.sparkle > 0.01 {
            tf.translation = head * 1.1;
            tf.rotation = turn;
            tf.scale = Vec3::splat(fx.sparkle);
            *vis = Visibility::Inherited;
        } else {
            *vis = Visibility::Hidden;
        }
    }
    // Кончик в осях ViewRoot (как у `HandPivot`): плечо → хват → голова.
    let tip = hp_tf.translation + hp_tf.rotation * (tp_tf.translation + tp_tf.rotation * (head * 1.02));
    if fx.fast {
        tips.insert(0, tip);
        tips.truncate(TRAIL + 1);
    } else {
        tips.clear();
    }
    for (Trail(i), mut tf, mut vis) in &mut trail {
        match tips.get(*i) {
            Some(p) => {
                tf.translation = *p;
                *vis = Visibility::Inherited;
            }
            None => *vis = Visibility::Hidden,
        }
    }
}
