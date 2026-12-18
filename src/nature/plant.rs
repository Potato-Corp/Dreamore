//! Деревья, выращенные из саженцев (`farm::trees`): те же модели, что у деревьев плана.

use super::*;

/// Номера раскладок для ключей (`plan_key`): в плане мира таких нет.
const PALM_KEY: u64 = 91;
const MAPLE_KEY: u64 = 92;

/// Каким вырастет дерево в клетке: всегда одинаково.
pub fn placed(cell: IVec2, maple: bool) -> Placed {
    let seed = if maple { MAPLE_KEY } else { PALM_KEY };
    let mut rng = cell_rng(cell.x, cell.y, seed);
    let p = cell.as_vec2();
    let variant = if maple {
        let form = maple::pick_form(rng.next());
        PALM_VARIANTS + form * maple::COPIES + (rng.next() * maple::COPIES as f32) as usize % maple::COPIES
    } else {
        (rng.next() * PALM_VARIANTS as f32) as usize % PALM_VARIANTS
    };
    Placed {
        key: plan_key(seed, cell.x, cell.y),
        kind: Kind::Palm,
        variant,
        pos: Vec3::new(p.x, terrain::surface_y(p.x, p.y) - 0.1, p.y),
        yaw: rng.range(0.0, std::f32::consts::TAU),
        scale: rng.range(0.85, 1.15),
    }
}

/// Взрослое дерево: рубится и держит игрока, выгружается с чанком.
pub fn spawn_grown(commands: &mut Commands, kit: &NatureKit, obstacles: &mut Obstacles, chunk: IVec2, p: &Placed) -> Option<Entity> {
    let e = spawn_one(commands, kit, obstacles, p)?;
    commands.entity(e).insert(crate::world::ChunkOf(chunk));
    Some(e)
}

/// Молодое деревце — уменьшенная копия взрослого, без ствола-препятствия.
pub fn spawn_young(commands: &mut Commands, kit: &NatureKit, p: &Placed, k: f32) -> Entity {
    let tf = Transform::from_translation(p.pos + Vec3::Y * 0.08).with_rotation(Quat::from_rotation_y(p.yaw)).with_scale(Vec3::splat(p.scale * k));
    let (trunk, leaves, bark, leaf) = if is_maple(p.variant) {
        let m = &kit.maples[(p.variant - PALM_VARIANTS).min(maple::VARIANTS - 1)];
        (&m.trunk, &m.leaves, &kit.maple_bark_mat, &kit.trunk_mat)
    } else {
        let m = &kit.palms[p.variant];
        (&m.0, &m.1, &kit.bark_mat, &kit.leaf_mat)
    };
    commands
        .spawn((tf, Visibility::default()))
        .with_children(|c| {
            c.spawn((Mesh3d(trunk.clone()), MeshMaterial3d(bark.clone())));
            c.spawn((Mesh3d(leaves.clone()), MeshMaterial3d(leaf.clone())));
        })
        .id()
}
