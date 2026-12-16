//! Пиксели крупнее вблизи (правка 2026-12-15: 6 точек экрана вблизи, 3 вдали при 1080).
//!
//! Проход после отрисовки мира на камере игрока (`NearPixels`): читает глубину сцены и там,
//! где поверхность близко, склеивает пиксели картинки в блоки (при 360 строках — 2×2 ближе 8 м).
//! Вдали — пиксели самой картинки. Разрешение картинки и текстуры не меняются.
//! Руки рисует своя камера позже, у неё такой же проход (`HANDS`), интерфейс прохода не видит.
//! Пороги расстояний — в `assets/shaders/near_pixels.wesl`.
//! Здесь же, по той же глубине, тень в углах и под предметами (`light_fx::DepthLight`):
//! отдельного прохода и нормалей в prepass не нужно, и видна вся листва (в prepass её нет).

use bevy::core_pipeline::{Core3d, Core3dSystems, FullscreenShader};
use bevy::prelude::*;
use bevy::render::extract_component::{ExtractComponent, ExtractComponentPlugin};
use crate::light_fx::DepthLight;
use bevy::render::extract_component::{ComponentUniforms, DynamicUniformIndex, UniformComponentPlugin};
use bevy::render::render_resource::binding_types::{texture_2d, texture_depth_2d, uniform_buffer};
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

/// Параметры прохода для камеры рук: теней и марева нет, блок везде, где видна рука.
pub const HANDS: DepthLight = DepthLight { ao: Vec4::ZERO, sun: Vec4::ZERO, proj: Vec4::ZERO, up: Vec4::ZERO, sea: Vec4::ZERO, eye: Vec4::ZERO, east: Vec4::ZERO, south: Vec4::ZERO, heat: Vec4::new(0.0, 0.0, 1.0, 0.0) };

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
            (texture_2d(TextureSampleType::Float { filterable: false }), texture_depth_2d(), uniform_buffer::<DepthLight>(true)),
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
    view: ViewQuery<(&ViewTarget, &ViewDepthStencilTexture, &NearPipelineId, &DynamicUniformIndex<DepthLight>)>,
    light: Res<ComponentUniforms<DepthLight>>,
    pipe: Res<NearPipeline>,
    cache: Res<PipelineCache>,
    device: Res<RenderDevice>,
    mut ctx: RenderContext,
) {
    let (target, depth, id, light_index) = view.into_inner();
    let Some(light) = light.uniforms().binding() else { return };
    let Some(pipeline) = cache.get_render_pipeline(id.0) else { return };
    let Some(depth_view) = depth.attachment.depth_stencil_views().depth_only_view() else { return };
    let post = target.post_process_write();
    let group = device.create_bind_group(
        "near_pixels_group",
        &cache.get_bind_group_layout(&pipe.layout),
        &BindGroupEntries::sequential((post.source, depth_view, light)),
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
    pass.set_bind_group(0, &group, &[light_index.index()]);
    pass.draw(0..3, 0..1);
}

pub struct NearPixelsPlugin;

impl Plugin for NearPixelsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            ExtractComponentPlugin::<NearPixels>::default(),
            ExtractComponentPlugin::<DepthLight>::default(),
            UniformComponentPlugin::<DepthLight>::default(),
        ));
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
