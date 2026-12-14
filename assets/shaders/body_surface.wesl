// Фигура игрока (net::look::BodySheen): обычный свет StandardMaterial плюс отражение неба по
// металличности и шероховатости материала (Prerelease 4.3, §4). Карты отражений в игре нет:
// небо — по цвету тумана камеры (днём горизонт, в шахте чёрный), как в structure_surface.wesl.
// Без тумана (окно скина) — ровное светлое «студийное» небо.

import bevy_pbr::render::pbr_fragment::pbr_input_from_standard_material;
import bevy_pbr::render::pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing};
import bevy_pbr::render::forward_io::{VertexOutput, FragmentOutput};
import bevy_pbr::render::mesh_view_bindings::fog;

fn sky_env(r: vec3<f32>, blur: f32) -> vec3<f32> {
    var hor = fog.base_color.rgb;
    if (fog.mode == 0u) {
        hor = vec3<f32>(0.55, 0.6, 0.68);
    }
    let top = hor * vec3<f32>(0.62, 0.78, 1.05);
    let ground = hor * 0.28;
    let w = 0.04 + 0.9 * blur;
    let up = smoothstep(-w, w, r.y);
    let sky = mix(hor, top, clamp(r.y, 0.0, 1.0) * (1.0 - blur));
    return mix(ground, sky, up);
}

// Отражение: у гладкого — чёткий горизонт, у шершавого — размытое среднее, у неметалла — слабое.
fn sheen(n: vec3<f32>, v: vec3<f32>, base: vec3<f32>, metallic: f32, rough: f32) -> vec3<f32> {
    let r = reflect(-v, n);
    let blur = rough * rough;
    let env = mix(sky_env(r, blur), sky_env(n, 1.0), blur * 0.7);
    let f0 = mix(vec3<f32>(0.04), base, metallic);
    let nv = clamp(dot(n, v), 0.0, 1.0);
    let f = f0 + (max(vec3<f32>(1.0 - rough), f0) - f0) * pow(1.0 - nv, 5.0);
    let gloss = (1.0 - rough) * (1.0 - rough);
    return env * f * (metallic * mix(0.45, 1.0, gloss) + (1.0 - metallic) * gloss * 0.6);
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    var color = apply_pbr_lighting(pbr_input);
    let m = pbr_input.material;
    let s = sheen(pbr_input.N, pbr_input.V, m.base_color.rgb, m.metallic, m.perceptual_roughness);
    color = vec4<f32>(color.rgb + s * pbr_input.diffuse_occlusion, color.a);
    color = main_pass_post_lighting_processing(pbr_input, color);
    var out: FragmentOutput;
    out.color = color;
    return out;
}
