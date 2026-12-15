//! Связка готового модуля `viewmodel_anim` с игрой: какой инструмент, калибровка хвата,
//! цель под прицелом, итоговое смешивание с прежней анимацией. Сам модуль не трогаем.
//!
//! Рамка хвата (как в модуле): начало — где кулак держит инструмент, +Y вдоль рукояти к голове,
//! +X — куда смотрит кромка или боёк, +Z — плоская сторона. Модели предметов (hands/models.rs):
//! рукоять вдоль +Y, бьющая сторона вперёд (−Z), бок — X; у меча клинок плашмя в XY.

use super::viewmodel_anim as va;
use super::{AimHit, TargetKind};
use crate::inventory::{Item, Tool};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;

/// Один аниматор на руку игрока.
#[derive(Resource, Default)]
pub struct Animator(pub va::ViewmodelAnimator);

/// Удар по событию Impact что-то задел (пишет mining::strike): из этого хитстоп модуля.
#[derive(Message, Clone, Copy, Debug)]
pub struct StrikeLanded(pub va::Material);

/// Калибровка инструмента для модуля.
#[derive(Clone, Copy, Debug)]
pub struct Calib {
    /// Рамка хвата в осях модели предмета (уже с масштабом `scale`).
    pub grip_in_root: Transform,
    /// Масштаб модели: от хвата до верха ровно `tool_length`.
    pub scale: f32,
    /// От хвата до верха модели без масштаба, м (для отчёта в тесте).
    #[allow(dead_code)]
    pub mesh_len: f32,
}

#[derive(Resource, Default)]
pub struct GripCalib(pub HashMap<Item, Calib>);

/// Инструмент игры → инструмент модуля.
pub fn anim_tool(item: Item) -> Option<va::Tool> {
    Some(match item.tool()? {
        Tool::Pickaxe => va::Tool::Pickaxe,
        Tool::Hammer => va::Tool::Hammer,
        Tool::Axe => va::Tool::Axe,
        Tool::Scythe => va::Tool::Scythe,
        Tool::Sword => va::Tool::Sword,
        Tool::Shovel => va::Tool::Shovel,
        Tool::Staff => va::Tool::Staff,
        Tool::Rod => va::Tool::FishingRod,
        Tool::Basket => return None,
    })
}

/// Цель под прицелом в момент нажатия. На траве (поверхность, не песок) — Grass.
pub fn target_of(hit: &AimHit) -> va::Target {
    if hit.point.is_none() {
        return va::Target::Air;
    }
    match hit.kind {
        TargetKind::None => va::Target::Air,
        TargetKind::Tree => va::Target::Tree,
        TargetKind::Rock | TargetKind::Ore => va::Target::Rock,
        TargetKind::Bush => va::Target::Grass,
        TargetKind::Ground => {
            let q = hit.point.unwrap_or_default();
            let (x, z) = (q.x.round() as i32, q.z.round() as i32);
            if q.y > crate::camp::mine::MINE_TOP && matches!(crate::world::terrain::natural_ground(x, z), crate::world::terrain::Ground::Grass) {
                va::Target::Grass
            } else {
                va::Target::Ground
            }
        }
    }
}

/// Где на рукояти кулак (клетки модели по Y). Те же точки, что у прежних ударов.
fn grip_cells(item: Item) -> f32 {
    match item {
        Item::EarthStaff => 0.0,
        _ => -crate::hands::pivot_lift(item),
    }
}

/// Поворот рамки хвата в осях модели: куда смотрит +X рамки.
fn grip_rot(item: Item) -> Quat {
    match item {
        // Клинок плашмя в XY: кромка по X, плоскость — Z.
        Item::Sword | Item::EarthStaff => Quat::IDENTITY,
        // Ковш широкий по X, вогнутая сторона вперёд (−Z): к камере вогнутой стороной.
        Item::Shovel => Quat::from_rotation_y(std::f32::consts::PI),
        // Кирка, топор, молот, коса: остриё / лезвие / боёк вперёд (−Z) → +X рамки.
        _ => Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
    }
}

/// Калибровка по мешу предмета: хват на оси рукояти, длина до самой верхней точки.
pub fn calib(item: Item) -> Option<Calib> {
    use bevy::mesh::VertexAttributeValues;
    let len = va::tool_length(anim_tool(item)?)?;
    let mesh = crate::hands::models::item(item);
    let Some(VertexAttributeValues::Float32x3(pts)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION) else {
        return None;
    };
    let top = pts.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
    let gy = grip_cells(item) * crate::hands::models::VS;
    let mesh_len = top - gy;
    let scale = len / mesh_len;
    Some(Calib {
        grip_in_root: Transform::from_translation(Vec3::Y * gy * scale).with_rotation(grip_rot(item)),
        scale,
        mesh_len,
    })
}

pub fn build_calib(mut commands: Commands) {
    let map = Item::all().into_iter().filter_map(|i| calib(i).map(|c| (i, c))).collect();
    commands.insert_resource(GripCalib(map));
}

/// Обратное преобразование без масштаба (у рамки хвата масштаба нет).
fn rigid_inverse(t: &Transform) -> Transform {
    let r = t.rotation.inverse();
    Transform::from_translation(-(r * t.translation)).with_rotation(r)
}

/// Модель предмета в осях камеры по позе хвата модуля.
pub fn module_tool(p: &va::GripPose, c: &Calib) -> Transform {
    let mut m = Transform::from_translation(p.pos).with_rotation(p.tool_rot) * rigid_inverse(&c.grip_in_root);
    m.scale = Vec3::splat(c.scale);
    m
}

/// existing → итог: смешать с позой модуля по весу и наложить добавку (подъём посоха).
pub fn blend(existing: Transform, module: Option<Transform>, out: &va::AnimOutput) -> Transform {
    let mut f = existing;
    if let Some(m) = module {
        f.translation = existing.translation.lerp(m.translation, out.weight);
        f.rotation = existing.rotation.slerp(m.rotation, out.weight);
        f.scale = existing.scale.lerp(m.scale, out.weight);
    }
    f.translation += out.additive_pos;
    f.rotation = out.additive_rot * f.rotation;
    f
}

/// Для снимков: `DREAMORE_CLEAVE=<сек>` — рука застыла в этом месте удара топором по игроку (`axe_cleave`).
pub fn cleave_still() -> Option<f32> {
    static T: std::sync::OnceLock<Option<f32>> = std::sync::OnceLock::new();
    *T.get_or_init(|| std::env::var("DREAMORE_CLEAVE").ok()?.parse().ok())
}

/// Калибровочный кадр (DREAMORE_GRIPCAL=1): хват в (0, 0, −1), поворот единичный, вес 1.
pub fn gripcal() -> bool {
    std::env::var_os("DREAMORE_GRIPCAL").is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Таблица для отчёта: калибровка каждого инструмента.
    #[test]
    fn print_calibration() {
        for item in [Item::Pickaxe, Item::Sword, Item::Axe, Item::Scythe, Item::Shovel, Item::Hammer, Item::EarthStaff] {
            let c = calib(item).expect("калибровка");
            let (ax, ang) = c.grip_in_root.rotation.to_axis_angle();
            println!(
                "{item:?}: grip_in_root t={:.4?} rot={:.0}° вокруг {:.1?}; длина модели {:.3} м, у прежней (×0.8) {:.3} м, нужно {:.3} м, масштаб {:.3}",
                c.grip_in_root.translation,
                ang.to_degrees(),
                ax,
                c.mesh_len,
                c.mesh_len * 0.8,
                c.mesh_len * c.scale,
                c.scale
            );
            // Хват попадает в позу модуля.
            let p = va::GripPose { pos: Vec3::new(0.0, 0.0, -1.0), tool_rot: Quat::IDENTITY, hand_rot: Quat::IDENTITY };
            let m = module_tool(&p, &c);
            let grip = m.transform_point(Vec3::Y * grip_cells(item) * crate::hands::models::VS);
            assert!(grip.distance(p.pos) < 1e-4, "{item:?}: хват {grip}");
        }
    }
}
