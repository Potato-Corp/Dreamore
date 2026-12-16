// Звёзды (sky/celestial.rs): каждая — ровно N×N пикселей картинки, прижатых к её сетке. Раньше звезда
// была мельче пикселя: при повороте камеры она то попадала в него, то нет, и небо дрожало.

import bevy_pbr::render::forward_io::{Vertex, VertexOutput, decompress_vertex};
import bevy_pbr::render::mesh_functions;
import bevy_pbr::render::mesh_view_bindings::view;
import bevy_pbr::render::view_transformations::position_world_to_clip;

// x: видимость звёзд 0..1
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> sky: vec4<f32>;

// Все четыре угла стоят в центре звезды; uv — какой это угол (±1), alpha цвета — сторона в пикселях.
@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let v = decompress_vertex(vertex_in, vertex_in.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
    out.world_position = mesh_functions::mesh_position_local_to_world(world_from_local, vec4<f32>(v.position, 1.0));
    let clip = position_world_to_clip(out.world_position.xyz);
    let size = view.viewport.zw;
    let px = floor((clip.xy / clip.w * 0.5 + 0.5) * size) + v.uv * v.color.a;
    out.position = vec4<f32>((px / size * 2.0 - 1.0) * clip.w, clip.zw);
    out.uv = v.uv;
    out.color = v.color;
    return out;
}

// Звезда прибавляется к небу. Альфа 0.9 — метка для pixel.wesl: не обводить и не дробить на ступени.
@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    return vec4<f32>(in.color.rgb * sky.x, 0.9);
}
