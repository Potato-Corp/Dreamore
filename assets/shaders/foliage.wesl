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

// Уровень моря (water.rs WATER_Y) и морская трава (underwater_flora.ron: seagrass.sway_speed,
// look.caustics). Размах морской травы приходит в uv_b.x из меша (nature/models.rs grass_sway).
const WATER_Y: f32 = 14.6;
// Над сколькими метрами под гладью ветер сменяется течением (models.rs SEA_SWAY_BLEND).
const SEA_BLEND: f32 = 0.3;
const SEA_SPEED: f32 = 0.5;
// Направление течения — то же, что у ламинарии (underwater/decor_mesh.rs, s.b.yz).
const CURRENT: vec2<f32> = vec2<f32>(0.8, 0.6);
// Каустики: размер ячейки, скорость, сила, глубина затухания; сетка пикселей мира (pixel.ron).
const CAUSTIC: vec4<f32> = vec4<f32>(1.3, 0.9, 0.45, 9.0);
const TEXELS: f32 = 16.0;

fn hash22(p: vec2<f32>) -> f32 {
    var q = fract(vec3<f32>(p.xyx) * vec3<f32>(0.1031, 0.1030, 0.0973));
    q = q + dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

// Каустики как в underwater.wesl (ячейки Вороного, светлые края).
fn caustics(p: vec2<f32>, t: f32) -> f32 {
    let q = p / CAUSTIC.x;
    let cell = floor(q);
    var f1 = 8.0;
    var f2 = 8.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let c = cell + vec2<f32>(f32(x), f32(y));
            let pt = c + 0.5 + 0.4 * sin(t * CAUSTIC.y + 6.28 * hash22(c));
            let d = length(q - pt);
            if (d < f1) {
                f2 = f1;
                f1 = d;
            } else if (d < f2) {
                f2 = d;
            }
        }
    }
    return 1.0 - smoothstep(0.0, 0.12, f2 - f1);
}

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
        // Морская трава: пиксельные каустики (ступенькой на сетке мира), к глубине слабее.
        // Множитель к освещённому цвету: ночью свет слабый, и блики гаснут вместе с ним.
        // Только из-под воды: сверху блики по дну рисует сама вода (water.wesl).
        let under = WATER_Y - in.world_position.y;
        if (under > 0.0 && view.world_position.y < WATER_Y) {
            let q = floor(in.world_position.xz * TEXELS) / TEXELS;
            let fade = 1.0 - smoothstep(0.0, CAUSTIC.w, under);
            if (caustics(q, globals.time) * fade > 0.5) {
                color = vec4<f32>(color.rgb * (1.0 + CAUSTIC.z * 1.4), color.a);
            }
        }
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
        let air = wind.xy * swing * wind.z * gust * sway;
        // Морская трава: вместо ветра — течение. Медленная волна идёт по дну (соседние пучки
        // качаются почти вместе), поверх — мягкая вторая волна и постоянный снос по течению.
        // У самой глади (SEA_BLEND) ветер плавно сменяется течением.
        let under = select(0.0, clamp((WATER_Y - wp.y) / SEA_BLEND, 0.0, 1.0), press > 0.0);
        if (under > 0.0) {
            let k = dot(wp.xz, vec2<f32>(0.23, 0.17)) + dot(wp.xz, CURRENT) * 0.35;
            let s1 = sin(t * SEA_SPEED * 2.0 - k);
            let s2 = sin(t * SEA_SPEED * 3.3 - k * 1.9 + 1.3);
            let across = vec2<f32>(-CURRENT.y, CURRENT.x);
            let sea = (CURRENT * (0.55 + 0.8 * s1 + 0.25 * s2) + across * (0.45 * cos(t * SEA_SPEED * 1.6 - k * 1.3))) * sway;
            let d = mix(air, sea, under);
            wp.x += d.x;
            wp.z += d.y;
            // Травинка не тянется: наклонённый кончик опускается.
            wp.y -= dot(d, d) * 1.2 * under;
        } else {
            wp.x += air.x;
            wp.z += air.y;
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
