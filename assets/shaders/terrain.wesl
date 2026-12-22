// Рельеф (src/world/seabed.rs): обычный свет StandardMaterial, а на морском дне — бегущие
// каустики. Только когда камера под водой: сверху их рисует сама вода (water.wesl) по дну сквозь
// гладь, и вторая сетка дала бы двойной рисунок. Блики — ступенькой на сетке пикселей мира,
// чтобы читались как пиксель-арт, а не как гладкий узор; к глубине и ночью гаснут.
// uv_b.x вершины — 1, если над узлом море (build_chunk_mesh); низины ниже моря без воды — 0.

import bevy_pbr::render::pbr_fragment::pbr_input_from_standard_material;
import bevy_pbr::render::pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing};
import bevy_pbr::render::forward_io::{VertexOutput, FragmentOutput};
import bevy_pbr::render::mesh_view_bindings::{globals, view};

struct Seabed {
    // Размер ячейки, скорость, сила, уровень воды.
    c: vec4<f32>,
    // Глубина затухания, текселей на метр, ночь 0..1, включены (0/1).
    d: vec4<f32>,
}
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> s: Seabed;

fn hash22(p: vec2<f32>) -> f32 {
    var q = fract(vec3<f32>(p.xyx) * vec3<f32>(0.1031, 0.1030, 0.0973));
    q = q + dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

// Каустики как в underwater.wesl и water.wesl (ячейки Вороного, светлые края).
fn caustics(p: vec2<f32>, t: f32) -> f32 {
    // Волнистый сдвиг: нити гнутся, ячейки не похожи на плитку.
    let w = p + 0.35 * vec2<f32>(sin(p.y * 1.7 + t * 0.6), sin(p.x * 1.5 - t * 0.5));
    let q = w / max(s.c.x, 0.1);
    let cell = floor(q);
    var f1 = 8.0;
    var f2 = 8.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let c = cell + vec2<f32>(f32(x), f32(y));
            let pt = c + 0.5 + 0.4 * sin(t * s.c.y + 6.28 * hash22(c));
            let d = length(q - pt);
            if (d < f1) {
                f2 = f1;
                f1 = d;
            } else if (d < f2) {
                f2 = d;
            }
        }
    }
    return 1.0 - smoothstep(0.0, 0.2, f2 - f1);
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    pbr_input.material.base_color = alpha_discard(pbr_input.material.flags, pbr_input.material.alpha_cutoff, pbr_input.material.base_color);
    var color = apply_pbr_lighting(pbr_input);

    var wet = 0.0;
    @if(VERTEX_UVS_B) {
        wet = in.uv_b.x;
    }
    let p = in.world_position.xyz;
    let under = s.c.w - p.y;
    if (s.d.w > 0.5 && wet > 0.5 && under > 0.0 && view.world_position.y < s.c.w) {
        // Блик смотрит в небо: на склонах слабее, к глубине и ночью гаснет.
        let n = normalize(pbr_input.N);
        let fade = (1.0 - 0.75 * smoothstep(0.0, max(s.d.x, 0.1), under)) * (1.0 - s.d.z) * clamp(n.y, 0.0, 1.0);
        // Сетка мира: тексель s.d.y на метр, значение — для центра текселя (не ползёт и не мылит).
        let texel = max(s.d.y, 1.0);
        let q = (floor(p.xz * texel) + 0.5) / texel;
        // Два слоя разного размера и хода: нити пересекаются, рисунок живой, а не сетка.
        let k = max(caustics(q, globals.time), 0.8 * caustics(q * 1.37 + 11.0, globals.time * 0.83));
        // Три ступени: чуть притенённые ячейки, полутень и яркая нить.
        var lift = -0.18;
        if (k > 0.6) {
            lift = 1.4;
        } else if (k > 0.35) {
            lift = 0.45;
        }
        let lit = min(color.rgb, vec3<f32>(1.0));
        color = vec4<f32>(mix(color.rgb, lit * (1.0 + lift * s.c.z), fade), color.a);
    }

    color = main_pass_post_lighting_processing(pbr_input, color);
    var out: FragmentOutput;
    out.color = color;
    return out;
}
