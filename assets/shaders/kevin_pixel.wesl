// Кевин (src/dunes/kevin/model.rs): пиксельная поверхность, которая едет вместе с телом.
//
// Свет, полосы, дизеринг и туман — как в pixel_surface.wesl, та же раскладка `Surface`
// (src/pixel_material.rs, `SurfaceUniform`). Отличие: узор не в мире, а в координатах тела —
// UV в метрах (вокруг тела, вдоль тела), поэтому пиксели не «плывут», когда червь ползёт.
// Цвет вершины: r — тон (0..3 из 4 тонов палитры), g — сила крапинок (песчаная корка, дизер-шум).

import bevy_pbr::render::pbr_fragment::pbr_input_from_standard_material;
import bevy_pbr::render::pbr_functions::apply_pbr_lighting;
import bevy_pbr::render::forward_io::{VertexOutput, FragmentOutput};
import bevy_pbr::render::mesh_view_bindings::view;

struct Surface {
    a: vec4<f32>,
    b: vec4<f32>,
    c: vec4<f32>,
    fog_color: vec4<f32>,
    edge: vec4<f32>,
    ramps: array<vec4<f32>, 16>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> s: Surface;

fn flag(bit: u32) -> bool {
    return (u32(s.a.w) & bit) != 0u;
}

fn bayer4(p: vec2<f32>) -> f32 {
    let x = u32(p.x) % 4u;
    let y = u32(p.y) % 4u;
    var m = array<f32, 16>(0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);
    return (m[y * 4u + x] + 0.5) / 16.0;
}

fn hash3(p: vec3<f32>) -> f32 {
    var q = fract(p * vec3<f32>(0.1031, 0.1030, 0.0973));
    q = q + dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    let p = in.world_position.xyz;
    let tones = s.c.w;
    var tone = floor(in.color.r * 3.0 + 0.5);
    // Пиксельные крапинки в координатах тела: клетка текселя, хеш, сдвиг тона на ступень.
    let cell = floor(in.uv * s.a.x);
    let h = hash3(vec3<f32>(cell, s.b.z + floor(in.color.r * 7.0)));
    let speck = in.color.g;
    if (h < speck * 0.45) {
        tone = tone - 1.0;
    } else if (h > 1.0 - speck * 0.30) {
        tone = tone + 1.0;
    }
    tone = clamp(tone, 0.0, tones - 1.0);

    var pbr = pbr_input_from_standard_material(in, is_front);
    pbr.material.base_color = vec4<f32>(1.0);
    let lit = apply_pbr_lighting(pbr).rgb;
    let peak = max(lit.r, max(lit.g, lit.b));
    let level = clamp(peak * s.c.z, 0.0, 1.0);
    let tint = mix(vec3<f32>(1.0), lit / max(peak, 1e-4), 0.35);

    let bands = max(s.a.y, 2.0);
    let dith = select(0.0, (bayer4(in.position.xy) - 0.5) * s.a.z, flag(8u));
    var pos = level * 3.0;
    if (flag(2u)) {
        let b = clamp(floor(level * (bands - 1.0) + 0.5 + dith), 0.0, bands - 1.0);
        pos = round(b / (bands - 1.0) * 3.0);
    }
    let t = u32(tone) * 4u;
    let k = u32(floor(pos));
    var rgb = mix(s.ramps[t + k].rgb, s.ramps[t + min(k + 1u, 3u)].rgb, fract(pos));
    rgb = rgb * tint;

    if (flag(4u)) {
        let dist = length(view.world_position - p);
        let f = clamp((dist - s.c.x) / max(s.c.y - s.c.x, 0.01), 0.0, 1.0);
        let fq = clamp(floor(f * 4.0 + 0.5 + dith), 0.0, 4.0) / 4.0;
        rgb = mix(rgb, s.fog_color.rgb, fq);
    }

    var out: FragmentOutput;
    out.color = vec4<f32>(rgb, 1.0);
    return out;
}
