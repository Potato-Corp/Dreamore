//! Камень под землёй: где яма ушла глубже `STONE_DEPTH`, дно и стенки обложены угловатыми
//! плитами того же вида, что стены шахты (`camp::mine::Slab`). Копается по-прежнему
//! рельеф под ними, а глыбы пересобираются по чанкам после каждого удара. Глыбы твёрдые:
//! каждая лежит в `Obstacles` (на низкие встают, высокие не пускают).
//!
//! Переход плавный: чуть выше слоя камня уже попадаются редкие мелкие глыбы, с глубиной
//! их больше и они крупнее, а земля стенок к этому месту уже сереет (`terrain::node_color`).

use crate::nature::Obstacles;
use crate::nature::models::Rng;
use crate::camp::mine::{Slab, slabs_mesh};
use crate::pixel::PixelSettings;
use crate::pixel_material::{Axis, MaterialDef, Pattern, PixelMat, PixelMaterials};
use crate::world::{CHUNK, GroundChanged, terrain};
use bevy::prelude::*;

/// Глубже этого от природной поверхности под киркой камень.
pub const STONE_DEPTH: f32 = terrain::STONE_DEPTH;
/// На сколько выше `STONE_DEPTH` начинают попадаться первые мелкие глыбы.
const FADE_IN: f32 = 2.0;
/// Ниже `STONE_DEPTH` на столько глыбы уже полного размера.
const FULL_BELOW: f32 = 1.0;

/// Глыбы подземного камня одного чанка рельефа и номер их препятствия.
#[derive(Component)]
pub struct StoneBed(pub IVec2, pub u32);

#[derive(Resource)]
pub struct StoneMat(Handle<PixelMat>);

pub fn setup(
    mut commands: Commands,
    (mut pm, mut pa, settings): (ResMut<PixelMaterials>, ResMut<Assets<PixelMat>>, Res<PixelSettings>),
) {
    // Камень шахты при дневном свете.
    let tones = ["#5c5e60", "#84878a", "#aeb2b6"].map(String::from).to_vec();
    pm.define(
        "rock_dig",
        MaterialDef { pattern: Pattern::Rock, tones, freq: 3.5, density: None, edge: Some("#d4d9de".into()), edge_threshold: 0.3, fog_color: None, fog: true, light: 1.0, variant: 0 },
    );
    let mat = pm.get(&mut pa, &settings, "rock_dig", Axis::X);
    commands.insert_resource(StoneMat(mat));
}

/// Доля «каменистости» на глубине `d` от природной поверхности: 0 — земля, 1 — сплошной камень.
fn stony(d: f32) -> f32 {
    let u = ((d - (STONE_DEPTH - FADE_IN)) / (FADE_IN + FULL_BELOW)).clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}

/// Глыбы для узлов чанка `c` (мировые координаты).
pub fn boulders(c: IVec2) -> Vec<Slab> {
    let mut out = Vec::new();
    for z in c.y * CHUNK..(c.y + 1) * CHUNK {
        for x in c.x * CHUNK..(c.x + 1) * CHUNK {
            let depth = terrain::dug_depth(x, z);
            let h = terrain::node_height(x, z);
            let natural = terrain::natural_height(x, z);
            let mut rng = Rng::new(
                (x as u64).wrapping_mul(73_856_093) ^ (z as u64).wrapping_mul(19_349_663) ^ 0x5EED,
            );
            // Дно: глыба на узле, почти целиком в земле (торчит верхушка). Выше слоя камня —
            // редкие и мелкие.
            // Открытый в шахту узел: под ним пусто, плиту не кладём.
            if depth > STONE_DEPTH - FADE_IN && !crate::camp::mine::open_node(x, z) {
                let f = stony(depth);
                let roll = rng.range(0.0, 1.0);
                let s = rng.range(0.42, 0.6) * (0.25 + 0.75 * f);
                if roll < 0.25 + 0.75 * f {
                    // Плита лежит по склону дна и чуть наклонена сама.
                    let dx = terrain::node_height(x + 1, z) - terrain::node_height(x - 1, z);
                    let dz = terrain::node_height(x, z + 1) - terrain::node_height(x, z - 1);
                    let n = Vec3::new(-dx * 0.35 + rng.range(-0.1, 0.1), 1.0, -dz * 0.35 + rng.range(-0.1, 0.1)).normalize();
                    out.push(Slab { at: Vec3::new(x as f32, h + 0.02, z as f32), n, size: s * 2.5, thick: 0.28 + 0.2 * f, h: (rng.next() * 4.0e9) as u32 });
                }
            }
            // Стенка к соседу ниже: глыбы друг на друге между узлами. Узел может быть и
            // нетронутым краем ямы — тогда стенка обкладывается от глубины `STONE_DEPTH − FADE_IN`.
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let low = terrain::node_height(x + dx, z + dz);
                if low > h - 0.8 || terrain::dug_depth(x + dx, z + dz) <= STONE_DEPTH - FADE_IN {
                    continue;
                }
                let mut y = h.min(natural - (STONE_DEPTH - FADE_IN)) - 0.3;
                while y > low + 0.2 {
                    let f = stony(natural - y);
                    let s = rng.range(0.38, 0.55) * (0.25 + 0.75 * f);
                    let jx = rng.range(-0.25, 0.25);
                    let keep = rng.range(0.0, 1.0) < 0.2 + 0.8 * f;
                    // Все глыбы выступают из стенки: мелкие сверху тоже видны.
                    let out_k = 0.28 + 0.04 * f;
                    let p = Vec3::new(
                        x as f32 + dx as f32 * out_k + jx * dz as f32,
                        y,
                        z as f32 + dz as f32 * out_k + jx * dx as f32,
                    );
                    if keep {
                        let n = Vec3::new(dx as f32 + rng.range(-0.12, 0.12), rng.range(0.0, 0.2), dz as f32 + rng.range(-0.12, 0.12)).normalize();
                        out.push(Slab { at: p, n, size: s * 2.4, thick: 0.3 + 0.25 * f, h: (rng.next() * 4.0e9) as u32 });
                    }
                    y -= rng.range(0.6, 0.85) * (0.6 + 0.4 * f);
                }
            }
        }
    }
    out
}

/// Пересобирает глыбы в чанках, где копали.
pub fn rebuild(
    mut commands: Commands,
    mut changed: MessageReader<GroundChanged>,
    beds: Query<(Entity, &StoneBed)>,
    mat: Option<Res<StoneMat>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut obstacles: ResMut<Obstacles>,
) {
    let Some(mat) = mat else {
        changed.clear();
        return;
    };
    let mut want: Vec<IVec2> = Vec::new();
    for ev in changed.read() {
        for c in &ev.0 {
            if !want.contains(c) {
                want.push(*c);
            }
        }
    }
    if want.is_empty() {
        return;
    }
    for (e, bed) in &beds {
        if want.contains(&bed.0) {
            obstacles.remove_all(bed.1);
            commands.entity(e).despawn();
        }
    }
    for c in want {
        let list = boulders(c);
        if list.is_empty() {
            continue;
        }
        // Хитбокс: эллипсоид чуть меньше глыбы, чтобы не упираться в воздух у рваных углов.
        let parts: Vec<_> = list.iter().map(|b| (b.at, Vec3::new(b.size * 0.42, b.thick * 0.5, b.size * 0.42), Quat::from_rotation_arc(Vec3::Y, b.n))).collect();
        let Some(mesh) = slabs_mesh(&list) else { continue };
        let id = obstacles.add_boulders(&parts);
        commands.spawn((
            StoneBed(c, id),
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(mat.0.clone()),
            Transform::IDENTITY,
        ));
    }
}
