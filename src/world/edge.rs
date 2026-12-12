//! Край мира. Игровая область заканчивается стеной (полупрозрачной, с бегущими полосами),
//! но мир за ней продолжается: холмы расплываются, краски выцветают и тонут в дымке.
//! Дальние чанки грубее (шаг 2 м) и с «юбками» вниз, чтобы не было щелей между чанками.

use super::{CHUNK, WORLD_RADIUS, terrain, world_half_size};
use crate::water::{WATER_LAYER, WATER_Y};
use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::RenderLayers;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, MeshVertexBufferLayoutRef, PrimitiveTopology};
use bevy::pbr::{ExtendedMaterial, MaterialExtension, MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;

/// Сколько колец чанков за стеной.
pub const FAR_RING: i32 = 6;
const FAR_STEP: i32 = 2;
/// Высота стены над уровнем моря и глубина под ним.
const WALL_UP: f32 = 140.0;
const WALL_DOWN: f32 = 30.0;

/// Материал дальних чанков за стеной.
#[derive(Resource)]
pub struct EdgeMat(pub Handle<HazeMaterial>);

/// Чанк за стеной (кольцо `FAR_RING` вокруг мира).
pub fn in_ring(c: IVec2) -> bool {
    let r = WORLD_RADIUS + FAR_RING;
    c.min_element() >= -r && c.max_element() < r
}

/// Ставит дальний чанк.
pub fn spawn_far(commands: &mut Commands, meshes: &mut Assets<Mesh>, mat: &EdgeMat, c: IVec2, mesh: Mesh) {
    commands.spawn((
        EdgePiece,
        super::ChunkOf(c),
        Mesh3d(meshes.add(mesh)),
        MeshMaterial3d(mat.0.clone()),
        Transform::from_xyz((c.x * CHUNK) as f32, 0.0, (c.y * CHUNK) as f32),
        NotShadowCaster,
    ));
}

/// Дымка поверх обычного материала: чем дальше за стеной, тем сильнее цвет уходит в туман.
#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub struct Haze {
    /// x: где стена, y: за сколько метров всё тонет в дымке.
    #[uniform(100)]
    params: Vec4,
}

impl Default for Haze {
    fn default() -> Self {
        Self {
            params: Vec4::new(world_half_size(), terrain::DREAM_FADE, 0.0, 0.0),
        }
    }
}

impl MaterialExtension for Haze {
    fn fragment_shader() -> ShaderRef {
        "shaders/haze.wesl".into()
    }
}

pub type HazeMaterial = ExtendedMaterial<StandardMaterial, Haze>;

/// Стена на краю мира. Видна, только когда подходишь близко.
#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub struct WallMaterial {
    /// rgb: цвет полос, a: общая яркость.
    #[uniform(0)]
    color: Vec4,
}

impl Material for WallMaterial {
    fn fragment_shader() -> ShaderRef {
        "shaders/border.wesl".into()
    }
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }
    fn enable_prepass() -> bool {
        false
    }
    fn enable_shadows() -> bool {
        false
    }
    /// Стену видно с обеих сторон.
    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

/// Часть края мира (стена, дальние кольца): пересоздаётся вместе с миром.
#[derive(Component)]
pub struct EdgePiece;

pub struct EdgePlugin;

impl Plugin for EdgePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            MaterialPlugin::<HazeMaterial>::default(),
            MaterialPlugin::<WallMaterial>::default(),
        ))
        .add_systems(Startup, build_edge);
    }
}

fn far_normal(x: i32, z: i32, s: i32) -> Vec3 {
    let dx = terrain::far_height(x - s, z) - terrain::far_height(x + s, z);
    let dz = terrain::far_height(x, z - s) - terrain::far_height(x, z + s);
    Vec3::new(dx, 2.0 * s as f32, dz).normalize()
}

/// Дальний чанк: сетка с шагом FAR_STEP и юбка по краям на 6 м вниз.
pub fn far_chunk_mesh(chunk: IVec2) -> Mesh {
    let cells = CHUNK / FAR_STEP;
    let n = (cells + 1) as u32;
    let (ox, oz) = (chunk.x * CHUNK, chunk.y * CHUNK);
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut uvs = Vec::new();
    let mut colors = Vec::new();
    for lz in 0..=cells {
        for lx in 0..=cells {
            let (wx, wz) = (ox + lx * FAR_STEP, oz + lz * FAR_STEP);
            let h = terrain::far_height(wx, wz);
            let normal = far_normal(wx, wz, FAR_STEP);
            let c = terrain::far_color(wx, wz, h, normal.y);
            positions.push([(lx * FAR_STEP) as f32, h, (lz * FAR_STEP) as f32]);
            normals.push(normal.to_array());
            uvs.push([
                wx as f32 / super::TEXTURE_METERS,
                wz as f32 / super::TEXTURE_METERS,
            ]);
            colors.push(Color::srgb(c[0], c[1], c[2]).to_linear().to_f32_array());
        }
    }
    let mut indices = Vec::new();
    for lz in 0..n - 1 {
        for lx in 0..n - 1 {
            let i00 = lz * n + lx;
            let (i10, i01, i11) = (i00 + 1, i00 + n, i00 + n + 1);
            indices.extend_from_slice(&[i00, i11, i10, i00, i01, i11]);
        }
    }
    // Юбки: вертикальные полосы вниз по четырём краям, в обе стороны.
    let edges: [Vec<u32>; 4] = [
        (0..n).collect(),
        (0..n).map(|i| (n - 1) * n + i).collect(),
        (0..n).map(|i| i * n).collect(),
        (0..n).map(|i| i * n + n - 1).collect(),
    ];
    for edge in edges {
        for pair in edge.windows(2) {
            let (a, b) = (pair[0] as usize, pair[1] as usize);
            let base = positions.len() as u32;
            for i in [a, b] {
                let mut p = positions[i];
                p[1] -= 6.0;
                positions.push(p);
                normals.push(normals[i]);
                uvs.push(uvs[i]);
                colors.push(colors[i]);
            }
            let (a, b, a2, b2) = (a as u32, b as u32, base, base + 1);
            indices.extend_from_slice(&[a, b, b2, a, b2, a2, a, b2, b, a, a2, b2]);
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_inserted_indices(Indices::U32(indices))
}

pub fn build_edge(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut haze_mats: ResMut<Assets<HazeMaterial>>,
    mut wall_mats: ResMut<Assets<WallMaterial>>,
) {
    let ground = haze_mats.add(ExtendedMaterial {
        base: StandardMaterial {
            base_color_texture: Some(images.add(super::detail_texture())),
            perceptual_roughness: 1.0,
            reflectance: 0.0,
            ..default()
        },
        extension: Haze::default(),
    });
    // Дальние чанки ставит подгрузка мира (`stream`), когда игрок рядом со стеной.
    commands.insert_resource(EdgeMat(ground));
    let r = WORLD_RADIUS + FAR_RING;

    // Дальнее море: простая гладь тем же цветом, тоже тает в дымке.
    let sea = haze_mats.add(ExtendedMaterial {
        base: StandardMaterial {
            base_color: Color::srgb(0.20, 0.72, 0.80),
            perceptual_roughness: 0.25,
            reflectance: 0.4,
            ..default()
        },
        extension: Haze::default(),
    });
    let b = world_half_size();
    let outer = (r * CHUNK) as f32;
    let depth = outer - b;
    // Кольцо из четырёх полос: север и юг во всю ширину, запад и восток между ними.
    let strips = [
        (
            Vec2::new(0.0, b + depth / 2.0),
            Vec2::new(outer * 2.0, depth),
        ),
        (
            Vec2::new(0.0, -b - depth / 2.0),
            Vec2::new(outer * 2.0, depth),
        ),
        (Vec2::new(b + depth / 2.0, 0.0), Vec2::new(depth, b * 2.0)),
        (Vec2::new(-b - depth / 2.0, 0.0), Vec2::new(depth, b * 2.0)),
    ];
    for (center, size) in strips {
        commands.spawn((
            EdgePiece,
            Mesh3d(meshes.add(Plane3d::default().mesh().size(size.x, size.y))),
            MeshMaterial3d(sea.clone()),
            Transform::from_xyz(center.x, WATER_Y, center.y),
            NotShadowCaster,
            // Камера отражений воды её не видит: в зеркале воды она совпала бы сама с собой.
            RenderLayers::layer(WATER_LAYER),
        ));
    }

    // Стена: четыре вертикальные плоскости по периметру.
    let wall = wall_mats.add(WallMaterial {
        color: Vec4::new(0.72, 0.60, 1.0, 1.0),
    });
    let height = WALL_UP + WALL_DOWN;
    let y = WATER_Y - WALL_DOWN + height / 2.0;
    let quad = meshes.add(Rectangle::new(b * 2.0, height));
    for (pos, angle) in [
        (Vec3::new(0.0, y, -b), 0.0),
        (Vec3::new(0.0, y, b), std::f32::consts::PI),
        (Vec3::new(-b, y, 0.0), std::f32::consts::FRAC_PI_2),
        (Vec3::new(b, y, 0.0), -std::f32::consts::FRAC_PI_2),
    ] {
        commands.spawn((
            EdgePiece,
            Mesh3d(quad.clone()),
            MeshMaterial3d(wall.clone()),
            Transform::from_translation(pos).with_rotation(Quat::from_rotation_y(angle)),
            NotShadowCaster,
            RenderLayers::layer(WATER_LAYER),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn far_terrain_matches_world_at_wall() {
        let b = world_half_size() as i32;
        for z in [-40, 0, 17, 100] {
            assert_eq!(terrain::far_height(b, z), terrain::node_height(b, z));
        }
        assert!(terrain::dream_fade(b as f32 + 500.0, 0.0) > 0.99);
    }

    #[test]
    fn far_chunk_has_no_nan() {
        let mesh = far_chunk_mesh(IVec2::new(WORLD_RADIUS + 2, -3));
        let Some(bevy::mesh::VertexAttributeValues::Float32x3(pos)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!("нет позиций");
        };
        assert!(pos.iter().flatten().all(|v| v.is_finite()));
    }
}
