//! Солнце, луна и звёзды. Солнце и луна — пиксельные диски, всегда смотрят на камеру.

use super::clouds::Rng;
use super::dome::{FollowCamera, sky_material};
use super::{DOME_RADIUS, SkyState};
use crate::player::PlayerCamera;
use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::render::render_resource::{
    AsBindGroup, BlendComponent, BlendFactor, BlendOperation, BlendState, Extent3d, RenderPipelineDescriptor, SpecializedMeshPipelineError,
    TextureDimension, TextureFormat,
};
use bevy::shader::ShaderRef;

const BODY_DISTANCE: f32 = DOME_RADIUS - 100.0;
const STAR_DISTANCE: f32 = DOME_RADIUS - 50.0;
const STAR_COUNT: usize = 700;
/// Звёздное небо медленно поворачивается за ночь.
const STAR_SPIN: f32 = 0.004;

#[derive(Component)]
pub struct Sun;

#[derive(Component)]
pub struct Moon;

#[derive(Component)]
pub struct Stars;

#[derive(Resource)]
pub struct StarSky(Handle<StarMaterial>);

/// Звёзды одной сеткой: размер и место каждой считает `stars.wesl` в пикселях картинки.
#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub struct StarMaterial {
    /// x — видимость 0..1.
    #[uniform(0)]
    sky: Vec4,
}

impl Material for StarMaterial {
    fn vertex_shader() -> ShaderRef {
        "shaders/stars.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/stars.wesl".into()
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
    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        if let Some(Some(t)) = descriptor.fragment.as_mut().and_then(|f| f.targets.first_mut()) {
            let part = |dst_factor| BlendComponent { src_factor: BlendFactor::One, dst_factor, operation: BlendOperation::Add };
            t.blend = Some(BlendState { color: part(BlendFactor::One), alpha: part(BlendFactor::Zero) });
        }
        Ok(())
    }
}

/// Круглый пиксельный диск 16x16. Для луны добавляются тёмные пятна.
fn disc_texture(color: [u8; 3], craters: bool) -> Image {
    let size = 16u32;
    let mut data = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let dx = x as f32 + 0.5 - 8.0;
            let dy = y as f32 + 0.5 - 8.0;
            let d = (dx * dx + dy * dy).sqrt();
            if d > 7.5 {
                data.extend_from_slice(&[0, 0, 0, 0]);
                continue;
            }
            let mut c = color;
            let spot = |cx: f32, cy: f32, r: f32| {
                ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt() < r
            };
            if craters && (spot(5.0, 6.0, 2.0) || spot(10.0, 10.0, 1.6) || spot(9.0, 4.0, 1.0)) {
                c = [c[0] - 40, c[1] - 36, c[2] - 20];
            }
            data.extend_from_slice(&[c[0], c[1], c[2], 255]);
        }
    }
    let mut image = Image::new(
        Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    image.sampler = ImageSampler::nearest();
    image
}

/// Солнце 32x32: яркое ядро и два пиксельных кольца ореола.
fn sun_texture() -> Image {
    let size = 32u32;
    let mut data = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let dx = x as f32 + 0.5 - 16.0;
            let dy = y as f32 + 0.5 - 16.0;
            let d = (dx * dx + dy * dy).sqrt();
            let px: [u8; 4] = if d < 6.5 {
                [255, 255, 245, 255]
            } else if d < 8.5 {
                [255, 246, 200, 255]
            } else if d < 11.5 {
                [255, 236, 170, 140]
            } else if d < 15.0 {
                [255, 230, 160, 55]
            } else {
                [0, 0, 0, 0]
            };
            data.extend_from_slice(&px);
        }
    }
    let mut image = Image::new(
        Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    image.sampler = ImageSampler::nearest();
    image
}

fn body_material(texture: Handle<Image>) -> StandardMaterial {
    StandardMaterial {
        base_color_texture: Some(texture),
        alpha_mode: AlphaMode::Mask(0.5),
        ..sky_material(Color::WHITE)
    }
}

fn star_mesh() -> Mesh {
    let mut rng = Rng::new(777);
    let mut positions = Vec::new();
    let mut colors = Vec::new();
    let mut uvs = Vec::new();
    let mut indices = Vec::new();
    let mut placed = 0;
    while placed < STAR_COUNT {
        let dir = Vec3::new(
            rng.range(-1.0, 1.0),
            rng.range(-0.1, 1.0),
            rng.range(-1.0, 1.0),
        );
        if dir.length_squared() > 1.0 || dir.length_squared() < 0.01 {
            continue;
        }
        let dir = dir.normalize();
        let center = dir * STAR_DISTANCE;
        // Большинство звёзд — ровно один пиксель, редкие — 2×2 и ярче.
        let big = rng.next() > 0.92;
        let size = if big { 2.0 } else { 1.0 };
        let bright: f32 = if big { 1.0 } else { rng.range(0.2, 0.8) };
        let base = positions.len() as u32;
        for corner in [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0f32]] {
            positions.push(center.to_array());
            uvs.push(corner);
            colors.push([bright, bright, bright * 1.05, size]);
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        placed += 1;
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_inserted_indices(Indices::U32(indices))
}

pub fn spawn(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut star_mats: ResMut<Assets<StarMaterial>>,
) {
    let sun_tex = images.add(sun_texture());
    let moon_tex = images.add(disc_texture([226, 232, 255], true));
    commands.spawn((
        Sun,
        Mesh3d(meshes.add(Rectangle::new(150.0, 150.0))),
        MeshMaterial3d(materials.add(StandardMaterial {
            alpha_mode: AlphaMode::Blend,
            ..body_material(sun_tex)
        })),
        Transform::default(),
        bevy::light::NotShadowCaster,
    ));
    commands.spawn((
        Moon,
        Mesh3d(meshes.add(Rectangle::new(46.0, 46.0))),
        MeshMaterial3d(materials.add(body_material(moon_tex))),
        Transform::default(),
        bevy::light::NotShadowCaster,
    ));

    let star_mat = star_mats.add(StarMaterial { sky: Vec4::ZERO });
    commands.spawn((
        Stars,
        Mesh3d(meshes.add(star_mesh())),
        MeshMaterial3d(star_mat.clone()),
        Transform::default(),
        FollowCamera,
        bevy::light::NotShadowCaster,
    ));
    commands.insert_resource(StarSky(star_mat));
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub fn update(
    time: Res<Time>,
    state: Res<SkyState>,
    star_mat: Res<StarSky>,
    mut materials: ResMut<Assets<StarMaterial>>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    mut sun: Query<(&mut Transform, &mut Visibility), (With<Sun>, Without<Moon>, Without<Stars>)>,
    mut moon: Query<(&mut Transform, &mut Visibility), (With<Moon>, Without<Sun>, Without<Stars>)>,
    mut stars: Query<&mut Transform, (With<Stars>, Without<Sun>, Without<Moon>)>,
) {
    let Ok(cam) = camera.single() else {
        return;
    };
    let eye = cam.translation();

    let place = |tf: &mut Transform, vis: &mut Visibility, dir: Vec3| {
        let pos = eye + dir * BODY_DISTANCE;
        *tf = Transform::from_translation(pos).looking_at(eye, Vec3::Y);
        *vis = if dir.y > -0.12 {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    };
    if let Ok((mut tf, mut vis)) = sun.single_mut() {
        place(&mut tf, &mut vis, state.sun_dir);
    }
    if let Ok((mut tf, mut vis)) = moon.single_mut() {
        place(&mut tf, &mut vis, state.moon_dir);
    }

    if let Ok(mut tf) = stars.single_mut() {
        tf.rotation = Quat::from_rotation_y(time.elapsed_secs() * STAR_SPIN);
    }
    if materials.get(&star_mat.0).is_some_and(|m| m.sky.x != state.stars)
        && let Some(mut m) = materials.get_mut(&star_mat.0)
    {
        m.sky.x = state.stars;
    }
}
