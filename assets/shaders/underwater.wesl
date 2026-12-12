// Подводный декор (src/underwater): пиксельный свет полосами с дизерингом, как pixel_surface.wesl,
// но цвет берётся из вершин — поэтому весь декор чанка один меш. Туман — обычный Bevy (под водой свой).
// Вершина: цвет rgb, a — свечение (как glow у кристаллов: ниже этой ступени не темнеет).
// uv_b: декор (мигание 0/1, фаза); ламинария (вес по высоте, фаза); рыба (вес хвоста, —).
// Пузыри: позиция — сдвиг в столбе, uv — угол квадратика, uv_b — (фаза, размер), a — скорость.

import bevy_pbr::render::mesh_functions;
import bevy_pbr::render::forward_io::{Vertex, VertexOutput, FragmentOutput, decompress_vertex};
import bevy_pbr::render::view_transformations::position_world_to_clip;
import bevy_pbr::render::mesh_view_bindings::{globals, view};
import bevy_pbr::render::pbr_fragment::pbr_input_from_standard_material;
import bevy_pbr::render::pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing};

struct Uw {
    // x: текселей на метр, y: полос света, z: сила дизеринга, w: флаги (1 снап, 2 полосы, 8 дизеринг)
    a: vec4<f32>,
    // x: режим (0 декор, 1 ламинария, 2 пузыри, 3 рыба), yz: направление течения, w: ночь 0..1
    b: vec4<f32>,
}
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> s: Uw;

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

@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
    let t = globals.time;
    var local = vertex.position;
    let data = vertex.uv_b;

    if (s.b.x > 2.5) {
        // Рыба: волна от головы к хвосту, фаза своя у каждой.
        let phase = f32(mesh_functions::get_tag(vertex_in.instance_index) % 628u) * 0.01;
        local.x += sin(t * 9.0 + phase - local.z * 5.0) * 0.16 * data.x * data.x;
    }

    out.world_normal = mesh_functions::mesh_normal_local_to_world(vertex.normal, vertex_in.instance_index);
    var wp = mesh_functions::mesh_position_local_to_world(world_from_local, vec4<f32>(local, 1.0));

    if (s.b.x > 0.5 && s.b.x < 1.5) {
        // Ламинария: низ стоит, верх качают две волны и общее медленное течение.
        let w = data.x * data.x;
        // Волна бежит по дну: соседние растения качаются почти вместе.
        let k = wp.y * 0.6 + data.y * 2.2 + wp.x * 0.35 + wp.z * 0.27;
        let cur = s.b.yz * (0.35 + 0.15 * sin(t * 0.17));
        wp.x += (sin(t * 0.9 + k) * 0.28 + sin(t * 2.1 + k * 1.7) * 0.09 + cur.x) * w;
        wp.z += (cos(t * 0.7 + k * 1.2) * 0.24 + sin(t * 1.7 + k) * 0.08 + cur.y) * w;
        // Медузы (фаза 2 и больше): плавают вверх-вниз, купол пульсирует.
        if (data.y > 1.5) {
            let beat = sin(t * 1.9 + data.y * 40.0);
            wp.y += sin(t * 0.5 + data.y * 25.0) * 0.35 + beat * 0.05 * data.x;
        }
    }
    if (s.b.x > 1.5 && s.b.x < 2.5) {
        // Пузыри: подъём по кругу, чуть вихляют; высота столба — масштаб по Y.
        let h = length(world_from_local[1].xyz);
        let k = fract(data.x + t * vertex.color.a / max(h, 0.1));
        let org = world_from_local[3].xyz;
        let spread = 0.35 + 0.65 * k;
        let c = org + vec3<f32>(
            vertex.position.x * spread + sin(t * 2.3 + data.x * 40.0) * 0.12,
            k * h,
            vertex.position.z * spread + cos(t * 1.9 + data.x * 30.0) * 0.12,
        );
        let size = data.y * (0.6 + 0.6 * k);
        let right = view.world_from_view[0].xyz;
        let up = view.world_from_view[1].xyz;
        wp = vec4<f32>(c + (right * (vertex.uv.x - 0.5) + up * (vertex.uv.y - 0.5)) * size, 1.0);
    }

    out.world_position = wp;
    out.position = position_world_to_clip(wp.xyz);
    out.uv = vertex.uv;
    out.uv_b = vertex.uv_b;
    out.color = vertex.color;
    @if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;
    @if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = mesh_functions::get_visibility_range_dither_level(vertex_in.instance_index, world_from_local[3]);
    return out;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    let p = in.world_position.xyz;
    var base = in.color.rgb;
    var glow = in.color.a;

    if (s.b.x > 1.5 && s.b.x < 2.5) {
        // Квадратик 5x5: углов нет, тёмный ободок, белый блик.
        let c = floor(in.uv * 5.0);
        let ex = c.x < 0.5 || c.x > 3.5;
        let ey = c.y < 0.5 || c.y > 3.5;
        if (ex && ey) {
            discard;
        }
        glow = 0.5;
        if (ex || ey) {
            base = vec3<f32>(0.10, 0.30, 0.45);
            glow = 0.3;
        } else if (c.x < 1.5 && c.y > 2.5) {
            base = vec3<f32>(1.0);
        }
    }
    if (s.b.x < 0.5 && glow > 0.0) {
        glow *= 1.0 + 0.1 * sin(globals.time * 1.3 + in.uv_b.y * 6.2832);
        // Мигающие огоньки.
        if (in.uv_b.x > 0.5 && fract(globals.time * 0.35 + in.uv_b.y) > 0.6) {
            glow = 0.0;
            base *= 0.25;
        }
    }

    // Ночью светящееся ярче, а ламинария тихо мерцает бегущими волнами (биолюминесценция).
    let night = s.b.w;
    if (night > 0.0) {
        if (glow > 0.0 && s.b.x < 0.5) {
            glow = glow * (1.0 + 0.5 * night);
        }
        if (s.b.x > 0.5 && s.b.x < 1.5) {
            let wave = 0.5 + 0.5 * sin(globals.time * 1.7 - p.y * 2.0 + in.uv_b.y * 6.2832);
            glow = max(glow, night * (0.22 + 0.18 * wave));
            base = mix(base, vec3<f32>(0.35, 1.0, 0.85), night * 0.35);
        }
    }

    // Пиксельная фактура: тон текселя мира (у рыб и пузырей нет, они движутся).
    if (s.b.x < 1.5 && flag(1u)) {
        let cell = floor((p - normalize(in.world_normal) * 0.01) * s.a.x);
        base *= 0.90 + 0.1 * floor(hash3(cell) * 3.0);
    }

    // Освещённость белой матовой поверхности -> полосы.
    var pbr = pbr_input_from_standard_material(in, is_front);
    pbr.material.base_color = vec4<f32>(1.0);
    let lit = apply_pbr_lighting(pbr).rgb;
    let peak = max(lit.r, max(lit.g, lit.b));
    let tint = mix(vec3<f32>(1.0), lit / max(peak, 1e-4), 0.35);
    var level = clamp(peak, 0.0, 1.0);
    if (flag(2u)) {
        let bands = max(s.a.y, 2.0);
        let dith = select(0.0, (bayer4(in.position.xy) - 0.5) * s.a.z, flag(8u));
        level = clamp(floor(level * (bands - 1.0) + 0.5 + dith), 0.0, bands - 1.0) / (bands - 1.0);
    }
    // Ночью темнеет всё, днём тени не чёрные.
    let shade = min(mix(min(0.16, peak), 1.0, level), peak * 1.5 + 0.02);
    var rgb = base * tint * shade;
    // Свечение: ниже своей ступени не темнеет.
    if (glow > 0.0) {
        rgb = max(rgb, base * min(glow, 1.0));
    }

    var color = main_pass_post_lighting_processing(pbr, vec4<f32>(rgb, 1.0)).rgb;
    let dist = length(view.world_position - p);
    // Светящееся пробивается сквозь подводную муть дальше остального.
    if (glow > 0.3) {
        color = max(color, base * (glow - 0.25) * 0.6 * exp(-dist * 0.05));
    }
    let far = smoothstep(10.0, 28.0, dist);
    var out: FragmentOutput;
    out.color = vec4<f32>(color, 1.0 - 0.1 * far);
    return out;
}
