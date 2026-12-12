// Кристаллы: только математика, без текстур и без uv (uv на призмах растягивались).
// Позиция фрагмента в мире квантуется в кубическую сетку params.x на метр — квадратные
// пиксели одного размера на любой грани. По клетке бежит волна
//   wave = sin(t*3.5 + p.x*0.41 + p.y*0.73 + p.z*0.53 + ndotv*7)
// wave < -0.55 — глубокая тень минерала; иначе насыщенный цвет (середина или свет — по
// освещению); wave > 0.94 (у трети таких клеток) или тонкая кромка (1 - ndotv > 0.78) — чистый белый пиксель.
// Где света совсем нет — чёрный (шахта тёмная). Туман — как у обычного материала.
//
// Файл .wesl: в Bevy 0.20 .wgsl идёт в видеокарту без импортов, а свет, время и туман
// Bevy подключаются только импортами. Сам код — обычный WGSL.

import bevy_pbr::render::pbr_fragment::pbr_input_from_standard_material;
import bevy_pbr::render::pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing};
import bevy_pbr::render::forward_io::{VertexOutput, FragmentOutput};
import bevy_pbr::render::mesh_view_bindings::{view, globals};

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> shadow: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var<uniform> mid: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var<uniform> bright: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var<uniform> rim: vec4<f32>;
// rgb: цвет крапинок, w: доля клеток-крапинок (0 — нет)
@group(constants::MATERIAL_BIND_GROUP) @binding(104) var<uniform> fleck: vec4<f32>;
// x: клеток на метр, y: яркость света для «светлого» тона, z: —, w: порог «нет света»
@group(constants::MATERIAL_BIND_GROUP) @binding(105) var<uniform> params: vec4<f32>;

fn hash31(p: vec3<f32>) -> f32 {
    return fract(sin(dot(p, vec3<f32>(127.1, 311.7, 74.7))) * 43758.5453);
}

fn lum(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.299, 0.587, 0.114));
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    let p = floor(in.world_position.xyz * params.x);
    // Свет считается почти в центре клетки — клетка одного тона.
    let center = (p + 0.5) / params.x;
    let n = normalize(in.world_normal);
    let v = normalize(view.world_position.xyz - in.world_position.xyz);
    let ndotv = abs(dot(n, v));
    pbr_input.world_position = vec4<f32>(mix(in.world_position.xyz, center, 0.9), 1.0);
    pbr_input.material.base_color = vec4<f32>(1.0, 1.0, 1.0, 1.0);
    let l = lum(apply_pbr_lighting(pbr_input).rgb);

    var c = vec3<f32>(0.0);
    if (l >= params.w) {
        // Шаги по клеткам маленькие: волна идёт полосами через несколько пикселей, а не шашечкой.
        let wave = sin(globals.time * 3.5 + p.x * 0.41 + p.y * 0.73 + p.z * 0.53 + ndotv * 7.0);
        if (wave < -0.55) {
            c = shadow.rgb;
        } else if (l > params.y) {
            c = bright.rgb;
        } else {
            c = mid.rgb;
        }
        if (fleck.w > 0.0 && hash31(p) < fleck.w) {
            c = fleck.rgb;
        }
        if ((wave > 0.94 && hash31(p + vec3<f32>(5.0)) < 0.3) || 1.0 - ndotv > 0.78) {
            c = rim.rgb;
        }
    }

    var out: FragmentOutput;
    out.color = main_pass_post_lighting_processing(pbr_input, vec4<f32>(c, 1.0));
    return out;
}
