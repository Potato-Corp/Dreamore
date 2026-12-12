//! Небольшие эффекты каждого попадания (обновление внешнего вида, этап 2, docs/archive/APPEARANCE.md).
//! Слушает `viewmodel::ToolImpact` (кадр удара любого инструмента) и сыплет лёгкие частицы
//! по тому, во что попали: топор по дереву — опилки, по камню — каменная пыль, по кусту —
//! листья, по земле — комья цвета земли (коса по траве — травинки). Добыча, щепки, искры
//! и крошка от отломов — по-прежнему в `mining::strike`, здесь только добавка «сочности».

use super::debris::{DebrisAssets, Rng};
use crate::inventory::Tool;
use crate::viewmodel::{TargetKind, ToolImpact};
use bevy::prelude::*;

const SAWDUST: [[f32; 3]; 3] = [[0.93, 0.82, 0.60], [0.86, 0.72, 0.48], [0.97, 0.90, 0.72]];
const BARK: [[f32; 3]; 2] = [[0.45, 0.33, 0.22], [0.58, 0.44, 0.29]];
const STONE_DUST: [[f32; 3]; 3] = [[0.72, 0.72, 0.70], [0.60, 0.60, 0.59], [0.83, 0.82, 0.79]];
const LEAVES: [[f32; 3]; 3] = [[0.30, 0.58, 0.24], [0.42, 0.70, 0.30], [0.22, 0.46, 0.20]];
const MINE_STONE: [[f32; 3]; 2] = [[0.52, 0.55, 0.60], [0.40, 0.42, 0.47]];

/// Что сыпать: цвета, число и размер частиц.
#[allow(clippy::type_complexity)]
pub fn recipe(tool: Tool, kind: TargetKind, ground: [f32; 3]) -> Option<(Vec<[f32; 3]>, usize, (f32, f32))> {
    let tint = |k: f32| ground.map(|c| (c * k).clamp(0.0, 1.0));
    Some(match (kind, tool) {
        (TargetKind::Tree, Tool::Axe) => (SAWDUST.to_vec(), 12, (0.014, 0.03)),
        (TargetKind::Tree, _) => (BARK.to_vec(), 5, (0.02, 0.035)),
        (TargetKind::Rock | TargetKind::Ore, Tool::Pickaxe | Tool::Hammer) => (STONE_DUST.to_vec(), 10, (0.012, 0.028)),
        (TargetKind::Rock | TargetKind::Ore, _) => (STONE_DUST.to_vec(), 5, (0.012, 0.024)),
        (TargetKind::Bush, _) => (LEAVES.to_vec(), 9, (0.02, 0.04)),
        (TargetKind::Ground, Tool::Scythe) => (LEAVES.to_vec(), 8, (0.015, 0.035)),
        (TargetKind::Ground, Tool::Shovel) => (vec![ground, tint(0.82), tint(1.12)], 8, (0.018, 0.035)),
        (TargetKind::Ground, _) => (vec![ground, tint(0.85)], 5, (0.014, 0.028)),
        (TargetKind::None, _) => return None,
    })
}

/// Цвет земли в точке удара: под землёй (шахта) — серый камень, наверху — цвет рельефа.
fn ground_color(p: Vec3) -> [f32; 3] {
    use crate::world::terrain;
    if p.y < terrain::surface_y(p.x, p.z) - 2.5 {
        return MINE_STONE[0];
    }
    let (x, z) = (p.x.round() as i32, p.z.round() as i32);
    terrain::dug_color(x, z, terrain::node_color(x, z, terrain::surface_y(p.x, p.z), 1.0))
}

pub fn on_impact(
    mut commands: Commands,
    mut impacts: MessageReader<ToolImpact>,
    mut debris: ResMut<DebrisAssets>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    time: Res<Time>,
) {
    for ev in impacts.read() {
        let Some(at) = ev.hit_point else { continue };
        let out = ev.normal.unwrap_or(Vec3::Y).normalize_or(Vec3::Y);
        let ground = if ev.target_kind == TargetKind::Ground { ground_color(at) } else { [0.5; 3] };
        let Some((colors, count, size)) = recipe(ev.tool, ev.target_kind, ground) else { continue };
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15 ^ (time.elapsed_secs_f64() * 1000.0) as u64 ^ ((at.x * 97.0) as i64 as u64));
        debris.flakes(&mut commands, &mut mats, &mut rng, at, out, &colors, count, size);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Каждый инструмент по любой цели даёт частицы; топор по дереву — именно опилки.
    #[test]
    fn every_hit_has_particles() {
        let kinds = [TargetKind::Ground, TargetKind::Tree, TargetKind::Rock, TargetKind::Bush, TargetKind::Ore];
        let tools = [Tool::Axe, Tool::Pickaxe, Tool::Sword, Tool::Scythe, Tool::Shovel, Tool::Hammer];
        for k in kinds {
            for t in tools {
                let (c, n, _) = recipe(t, k, [0.4, 0.3, 0.2]).expect("есть частицы");
                assert!(!c.is_empty() && n > 0);
            }
        }
        assert_eq!(recipe(Tool::Axe, TargetKind::Tree, [0.0; 3]).unwrap().0, SAWDUST.to_vec());
        assert!(recipe(Tool::Sword, TargetKind::None, [0.0; 3]).is_none());
    }
}
