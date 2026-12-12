// Мир за стеной: обычный свет StandardMaterial, потом цвет тонет в цвете тумана
// тем сильнее, чем дальше точка за стеной. Дымка слегка колышется, как во сне.

import bevy_pbr::render::pbr_fragment::pbr_input_from_standard_material;
import bevy_pbr::render::pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing};
import bevy_pbr::render::forward_io::{VertexOutput, FragmentOutput};
import bevy_pbr::render::mesh_view_bindings::{fog, globals};

// x: где стена, y: за сколько метров всё тонет в дымке
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> haze: vec4<f32>;

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    let pbr_input = pbr_input_from_standard_material(in, is_front);
    var color = apply_pbr_lighting(pbr_input);
    color = main_pass_post_lighting_processing(pbr_input, color);

    let p = in.world_position.xz;
    let outside = max(max(abs(p.x), abs(p.y)) - haze.x, 0.0);
    let k = clamp(outside / haze.y, 0.0, 1.0);
    // Медленные волны дымки: то проступают холмы, то снова пропадают.
    let drift = sin(globals.time * 0.35 + p.x * 0.031 + p.y * 0.023) * sin(globals.time * 0.21 - p.x * 0.017 + p.y * 0.029);
    let f = clamp(pow(k, 0.65) * 0.94 + drift * 0.12 * k, 0.0, 1.0);

    var out: FragmentOutput;
    out.color = vec4<f32>(mix(color.rgb, fog.base_color.rgb, f), color.a);
    return out;
}
