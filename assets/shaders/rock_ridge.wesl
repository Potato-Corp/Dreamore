// Камень шахты: плоские грани (у треугольника одна нормаль), свет StandardMaterial.
// Кромка: edge = length(fwidth(world_normal)). На ровной плоскости нормаль не меняется
// (edge == 0) — линий нет. Только на настоящем остром ребре между гранями (edge > порога)
// камень светлеет к #cfd6e0. Тёмные грани после света дожимаются к чистому чёрному.

import bevy_pbr::render::pbr_fragment::pbr_input_from_standard_material;
import bevy_pbr::render::pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing};
import bevy_pbr::render::forward_io::{VertexOutput, FragmentOutput};

// rgb: цвет кромки (линейный), w: доля смешивания
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> ridge: vec4<f32>;
// x: порог ребра, y/z: яркость, ниже которой грань уходит в чёрный (начало, конец)
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var<uniform> params: vec4<f32>;

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    let edge = length(fwidth(in.world_normal));
    if (edge > params.x) {
        let base = pbr_input.material.base_color.rgb;
        pbr_input.material.base_color = vec4<f32>(mix(base, ridge.rgb, ridge.w), 1.0);
    }
    var color = apply_pbr_lighting(pbr_input);
    let l = dot(color.rgb, vec3<f32>(0.299, 0.587, 0.114));
    color = vec4<f32>(color.rgb * smoothstep(params.y, params.z, l), color.a);
    color = main_pass_post_lighting_processing(pbr_input, color);
    var out: FragmentOutput;
    out.color = color;
    return out;
}
