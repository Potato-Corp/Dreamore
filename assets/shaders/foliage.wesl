// Растительность на ветру: пальмы качаются, трава колышется и приминается там, где прошёл игрок.
// Это вершинный шейдер поверх StandardMaterial: свет, туман и прозрачность — стандартные.
// Во втором UV вершины лежит: x — на сколько метров эта точка может качнуться на ветру,
// y — насколько её приминает игрок (0 для пальм, до 1 у кончиков травинок).

import bevy_pbr::render::mesh_functions;
import bevy_pbr::render::forward_io::{Vertex, VertexOutput, FragmentOutput, decompress_vertex};
import bevy_pbr::render::view_transformations::position_world_to_clip;
import bevy_pbr::render::mesh_view_bindings::{globals, view};
import bevy_pbr::render::pbr_fragment::pbr_input_from_standard_material;
import bevy_pbr::render::pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing};
import bevy_pbr::render::pbr_types::STANDARD_MATERIAL_FLAGS_UNLIT_BIT;

// Обычный свет StandardMaterial. В альфу пишется метка для пиксельного фильтра экрана
// (pixel.wesl): 1 — обводить как всё, 0.9 — не обводить. Вдали листва и трава мельче
// пикселя, контуры превращали их в кашу, поэтому фильтр с расстоянием гаснет.
@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    pbr_input.material.base_color = alpha_discard(
        pbr_input.material.flags,
        pbr_input.material.alpha_cutoff,
        pbr_input.material.base_color
    );
    // Светящиеся растения туннелей — без освещения (unlit), как раньше со StandardMaterial.
    var color = pbr_input.material.base_color;
    if ((pbr_input.material.flags & STANDARD_MATERIAL_FLAGS_UNLIT_BIT) == 0u) {
        color = apply_pbr_lighting(pbr_input);
    }
    color = main_pass_post_lighting_processing(pbr_input, color);
    let dist = length(view.world_position - in.world_position.xyz);
    let far = smoothstep(10.0, 28.0, dist);
    var out: FragmentOutput;
    out.color = vec4<f32>(color.rgb, 1.0 - 0.1 * far);
    return out;
}

// xy: направление ветра, z: сила, w: частота качания
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> wind: vec4<f32>;
// Следы игрока: xy — точка, z — радиус, w — сила (1 — прямо сейчас, к нулю — трава распрямилась)
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var<uniform> trail: array<vec4<f32>, 8>;

@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);

    @if(VERTEX_NORMALS)
    out.world_normal = mesh_functions::mesh_normal_local_to_world(vertex.normal, vertex_in.instance_index);

    var wp = mesh_functions::mesh_position_local_to_world(world_from_local, vec4<f32>(vertex.position, 1.0));

    @if(VERTEX_UVS_B) {
        // Качание записано в метрах для дерева обычного размера. У уменьшенной копии (саженцы) его надо
        // уменьшить вместе с ней: иначе крона молодого клёна улетала на полметра от ствола по ветру.
        let size = length(world_from_local[1].xyz);
        let sway = vertex.uv_b.x * size;
        let press = vertex.uv_b.y;
        let t = globals.time;
        // Пальма качается целиком в одной фазе (по её корню), трава — каждый пучок по-своему.
        let origin = world_from_local[3].xz;
        let base = select(origin, wp.xz, press > 0.0);
        let phase = base.x * 0.21 + base.y * 0.17;
        let gust = 0.65 + 0.35 * sin(t * 0.31 + base.x * 0.013 + base.y * 0.011);
        let swing = 0.55 + sin(t * wind.w + phase) * 0.6 + sin(t * wind.w * 2.3 + phase * 1.7) * 0.2;
        if (press > 0.0 && wp.y < 14.6) {
            // Под водой: широкая медленная волна вместо ветра.
            let k = wp.x * 0.4 + wp.z * 0.3 + wp.y * 0.8;
            wp.x += (sin(t * 1.0 + k) * 1.5 + sin(t * 2.2 + k * 1.8) * 0.5) * sway;
            wp.z += (cos(t * 0.8 + k * 1.2) * 1.3 + sin(t * 1.8 + k) * 0.4) * sway;
        } else {
            wp.x += wind.x * swing * wind.z * gust * sway;
            wp.z += wind.y * swing * wind.z * gust * sway;
        }

        // Приминание: травинки отклоняются от следов игрока и прижимаются к земле.
        if (press > 0.0) {
            for (var i = 0; i < 8; i++) {
                let tr = trail[i];
                if (tr.w <= 0.0) {
                    continue;
                }
                let d = wp.xz - tr.xy;
                let dist = length(d);
                if (dist < tr.z) {
                    let k = (1.0 - dist / tr.z) * tr.w * press;
                    let away = d / max(dist, 0.001);
                    wp.x += away.x * k * 0.35;
                    wp.z += away.y * k * 0.35;
                    wp.y -= k * 0.35;
                }
            }
        }
    }

    out.world_position = wp;
    out.position = position_world_to_clip(wp.xyz);

    @if(VERTEX_UVS_A)
    out.uv = vertex.uv;
    @if(VERTEX_UVS_B)
    out.uv_b = vertex.uv_b;
    @if(VERTEX_TANGENTS)
    out.world_tangent = mesh_functions::mesh_tangent_local_to_world(world_from_local, vertex.tangent, vertex_in.instance_index);
    @if(VERTEX_COLORS)
    out.color = vertex.color;
    @if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;
    @if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = mesh_functions::get_visibility_range_dither_level(vertex_in.instance_index, world_from_local[3]);
    return out;
}
