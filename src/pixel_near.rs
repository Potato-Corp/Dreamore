//! Пиксели крупнее вдали (Part 4.3, этап 4; раньше — крупнее вблизи).
//!
//! Проход после отрисовки мира на камере игрока (`NearPixels`): читает глубину сцены и там,
//! где поверхность далеко, склеивает пиксели картинки (540 строк) в блоки 2×2, 3×3, 4×4 —
//! чем дальше предмет, тем крупнее его пиксели; вблизи видна вся чёткость. Разрешение картинки и текстуры не меняются,
//! руки (своя камера, рисуется позже) и интерфейс прохода не видят.
//! Пороги расстояний — в `assets/shaders/near_pixels.wesl`.

use bevy::core_pipeline::{Core3d, Core3dSystems, FullscreenShader};
use bevy::prelude::*;
use bevy::render::extract_component::{ExtractComponent, ExtractComponentPlugin};
use bevy::render::render_resource::binding_types::{texture_2d, texture_depth_2d};
use bevy::render::render_resource::{
    BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, CachedRenderPipelineId, ColorTargetState,
    ColorWrites, FragmentState, Operations, PipelineCache, RenderPassColorAttachment, RenderPassDescriptor,
    RenderPipelineDescriptor, ShaderStages, TextureFormat, TextureSampleType,
};
use bevy::render::renderer::{RenderContext, RenderDevice, ViewQuery};
use bevy::render::view::{ExtractedView, ViewDepthStencilTexture, ViewTarget};
use bevy::render::{Render, RenderApp, RenderStartup, RenderSystems};
use std::collections::HashMap;

/// Метка камеры мира: на ней работает проход.
#[derive(Component, Clone, Copy, Default, ExtractComponent)]
#[extract_app(RenderApp)]
pub struct NearPixels;

#[derive(Resource)]
struct NearPipeline {
    layout: BindGroupLayoutDescriptor,
    shader: Handle<Shader>,
    vertex: bevy::render::render_resource::VertexState,
    /// Конвейер под формат картинки камеры (HDR или нет).
    ids: HashMap<TextureFormat, CachedRenderPipelineId>,
}

#[derive(Component)]
struct NearPipelineId(CachedRenderPipelineId);

fn init(mut commands: Commands, assets: Res<AssetServer>, fullscreen: Res<FullscreenShader>) {
    let layout = BindGroupLayoutDescriptor::new(
        "near_pixels_layout",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (texture_2d(TextureSampleType::Float { filterable: false }), texture_depth_2d()),
        ),
    );
    commands.insert_resource(NearPipeline {
        layout,
        shader: assets.load("shaders/near_pixels.wesl"),
        vertex: fullscreen.to_vertex_state(),
        ids: HashMap::new(),
    });
}

fn prepare(
    mut commands: Commands,
    cache: Res<PipelineCache>,
    mut pipe: ResMut<NearPipeline>,
    views: Query<(Entity, &ExtractedView), With<NearPixels>>,
) {
    for (e, view) in &views {
        let format = view.target_format;
        let NearPipeline { layout, shader, vertex, ids } = &mut *pipe;
        let id = *ids.entry(format).or_insert_with(|| {
            cache.queue_render_pipeline(RenderPipelineDescriptor {
                label: Some("near_pixels".into()),
                layout: vec![layout.clone()],
                vertex: vertex.clone(),
                fragment: Some(FragmentState {
                    shader: shader.clone(),
                    targets: vec![Some(ColorTargetState { format, blend: None, write_mask: ColorWrites::ALL })],
                    ..default()
                }),
                ..default()
            })
        });
        commands.entity(e).insert(NearPipelineId(id));
    }
}

fn run(
    view: ViewQuery<(&ViewTarget, &ViewDepthStencilTexture, &NearPipelineId)>,
    pipe: Res<NearPipeline>,
    cache: Res<PipelineCache>,
    device: Res<RenderDevice>,
    mut ctx: RenderContext,
) {
    let (target, depth, id) = view.into_inner();
    let Some(pipeline) = cache.get_render_pipeline(id.0) else { return };
    let Some(depth_view) = depth.attachment.depth_stencil_views().depth_only_view() else { return };
    let post = target.post_process_write();
    let group = device.create_bind_group(
        "near_pixels_group",
        &cache.get_bind_group_layout(&pipe.layout),
        &BindGroupEntries::sequential((post.source, depth_view)),
    );
    let desc = RenderPassDescriptor {
        label: Some("near_pixels"),
        color_attachments: &[Some(RenderPassColorAttachment {
            view: post.destination,
            depth_slice: None,
            resolve_target: None,
            ops: Operations::default(),
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    };
    let mut pass = ctx.command_encoder().begin_render_pass(&desc);
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, &group, &[]);
    pass.draw(0..3, 0..1);
}

pub struct NearPixelsPlugin;

impl Plugin for NearPixelsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(ExtractComponentPlugin::<NearPixels>::default());
        let Some(render) = app.get_sub_app_mut(RenderApp) else { return };
        render
            .add_systems(RenderStartup, init)
            .add_systems(Render, prepare.in_set(RenderSystems::Prepare))
            .add_systems(
                Core3d,
                run.in_set(Core3dSystems::PostProcess).before(bevy::core_pipeline::tonemapping::tonemapping),
            );
    }
}
