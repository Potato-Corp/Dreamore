// Подводный декор (src/underwater): пиксельный свет полосами с дизерингом, как pixel_surface.wesl,
// но цвет берётся из вершин — поэтому весь декор чанка один меш. Туман — обычный Bevy (под водой свой).
// Вершина: цвет rgb, a — свечение (как glow у кристаллов: ниже этой ступени не темнеет).
// uv_b: декор (мигание 0/1, фаза); ламинария (вес по высоте, фаза); рыба (вес хвоста, —).
// Пузыри: позиция — сдвиг в столбе, uv — угол квадратика, uv_b — (фаза, размер), a — скорость.
//
// ФЛОРА 6.3 («принцип рыбы»): гладкий меш, пиксельный вид даёт шейдер. Вершина с a ≥ 2 — не цвет,
// а краска (src/underwater/shape.rs Paint): r — номер палитры, g — доля акцента, b — яркость,
// a — 2 + свечение. uv — метры по поверхности: по ним сетка пикселей (не ползёт при качании).
// Цвет берётся только из палитры: тень / основа / блик по ступеням света, акцент — ступенькой.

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
    // Каустики: размер, скорость, сила, уровень воды.
    c: vec4<f32>,
    // Флора: ступеней света (2–4), ободок, множитель плотности текселей, глубина затухания каустик.
    d: vec4<f32>,
    // Качание ламинарии и мягких кораллов: скорость, размах, вторая волна, течение.
    e: vec4<f32>,
    f: vec4<f32>,
    pal: array<vec4<f32>, 192>,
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

fn hash22(p: vec2<f32>) -> f32 {
    var q = fract(vec3<f32>(p.xyx) * vec3<f32>(0.1031, 0.1030, 0.0973));
    q = q + dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

// Каустики как в water.wesl (ячейки Вороного, светлые края), размер и скорость — из s.c.
fn caustics(p: vec2<f32>, t: f32) -> f32 {
    let q = p / max(s.c.x, 0.1);
    let cell = floor(q);
    var f1 = 8.0;
    var f2 = 8.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let c = cell + vec2<f32>(f32(x), f32(y));
            let h = hash22(c);
            let pt = c + 0.5 + 0.4 * sin(t * s.c.y + 6.28 * h);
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

    if (s.b.x < 0.5 && vertex.color.a > 1.5 && data.x > 0.0) {
        // Мягкие кораллы (краска, вес > 0): лопасти чуть колышутся, основание стоит.
        let w = data.x * data.x;
        let k = data.y * 6.2832 + wp.x * 0.3 + wp.z * 0.23;
        let sp = s.f.x;
        wp.x += (sin(t * sp + k) + 0.3 * sin(t * sp * s.f.z + k * 1.7)) * s.f.y * w;
        wp.z += (cos(t * sp * 0.8 + k * 1.3) + 0.3 * sin(t * sp * s.f.z * 0.9 + k)) * s.f.y * w;
    }

    if (s.b.x > 0.5 && s.b.x < 1.5) {
        // Ламинария (kelp.rs): data.x — высота над корнем в метрах, data.y — фаза пучка 0..1.
        // s.e: скорость, размах, частота второй волны (на метр), сила течения.
        // Изгиб от корня: у дна квадратично (корень стоит), дальше почти линейно.
        let h = max(data.x, 0.0);
        let bendw = h * h / (h + 3.0) * 0.8;
        // Своя скорость и фаза у каждого пучка; общая медленная волна по дну (соседи почти вместе).
        let sp = s.e.x * (0.8 + 0.4 * fract(data.y * 7.13));
        let ph = data.y * 6.2832 + dot(world_from_local[3].xz, vec2<f32>(0.11, 0.08));
        let swing = vec2<f32>(sin(t * sp + ph), cos(t * sp * 0.77 + ph * 1.3) * 0.85);
        // Вторая волна бежит вверх по ленте: к кончику сильнее, корень не трогает.
        let run = t * sp * 2.1 - h * s.e.z + ph;
        let wave = vec2<f32>(sin(run), cos(run * 0.9 + 1.1)) * 0.22 * min(h, 3.0) * (h / (h + 1.0));
        // Течение: постоянный снос с медленным дыханием.
        let cur = s.b.yz * s.e.w * (0.75 + 0.25 * sin(t * 0.13 + ph * 0.3));
        let d = (swing + cur) * s.e.y * bendw + wave * s.e.y;
        wp.x += d.x;
        wp.z += d.y;
        // Лента не растягивается: кончик при наклоне опускается, вверх не уходит никогда.
        wp.y -= dot(d, d) / (2.0 * max(h, 0.5));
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
    if (in.color.a > 1.5) {
        return flora(in, is_front);
    }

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

// Флора 6.3: цвет только из палитры (тень, основа, блик, акцент), пиксели — по UV-метрам поверхности.
fn flora(in: VertexOutput, is_front: bool) -> FragmentOutput {
    let p = in.world_position.xyz;
    let idx = min(u32(in.color.r + 0.5), 47u) * 4u;
    let glow = in.color.a - 2.0;
    // Пиксель поверхности: та же плотность, что у всей игры (pixel.ron), сетка привязана к листу.
    let density = s.a.x * max(s.d.z, 0.05);
    let cell = floor(in.uv * density);
    let snap = flag(1u);
    let dith = select(bayer4(in.position.xy), bayer4(cell + vec2<f32>(64.0)), snap) - 0.5;

    // Свет на белой матовой поверхности -> ступени.
    var pbr = pbr_input_from_standard_material(in, is_front);
    pbr.material.base_color = vec4<f32>(1.0);
    let lit = apply_pbr_lighting(pbr).rgb;
    let peak = max(lit.r, max(lit.g, lit.b));
    let bands = clamp(s.d.x, 2.0, 4.0);
    let dz = select(0.0, dith * s.a.z, flag(8u));
    // Дизеринг только между основой и бликом: на границе с тенью он давал тёмную «шахматку»
    // на стенках трубок и лентах ламинарии (освещённость там как раз у этой границы).
    let raw = clamp(peak, 0.0, 1.0) * (bands - 1.0) + 0.5;
    let plain = clamp(floor(raw), 0.0, bands - 1.0);
    let dithered = clamp(floor(raw + dz), 0.0, bands - 1.0);
    let lowest = select(0.0, 1.0, bands > 3.5);
    var level = select(dithered, plain, min(plain, dithered) <= lowest);

    // Тёмный ободок по силуэту (1 пиксель экрана даёт сам пиксельный фильтр).
    let v = normalize(view.world_position - p);
    var n = normalize(in.world_normal);
    if (!is_front) {
        n = -n;
    }
    if (s.d.y > 0.0 && abs(dot(n, v)) < s.d.y) {
        level = max(level - 1.0, 0.0);
    }

    // Каустики: только под водой, на том, что смотрит вверх, днём; ступенька на сетке мира.
    let under = s.c.w - p.y;
    if (under > 0.0 && n.y > 0.25 && s.c.z > 0.0) {
        let q = floor(p.xz * s.a.x) / s.a.x;
        let fade = (1.0 - smoothstep(0.0, max(s.d.w, 0.1), under)) * (1.0 - s.b.w) * n.y;
        if (caustics(q, globals.time) * s.c.z * fade > 0.22 + 0.1 * dz) {
            level = min(level + 1.0, bands - 1.0);
        }
    }

    // Ступень -> цвет палитры. 2: тень, основа; 3: + блик; 4: глубокая тень, тень, основа, блик.
    let shadow = s.pal[idx + 1u].rgb;
    let accent_on = in.color.g + dith * 0.5 > 0.5;
    let main = select(s.pal[idx].rgb, s.pal[idx + 3u].rgb, accent_on);
    let high = select(s.pal[idx + 2u].rgb, mix(s.pal[idx + 3u].rgb, vec3<f32>(1.0), 0.25), accent_on);
    var rgb = main;
    if (bands > 3.5) {
        if (level < 0.5) { rgb = shadow * 0.7; } else if (level < 1.5) { rgb = shadow; } else if (level > 2.5) { rgb = high; }
    } else if (bands > 2.5) {
        if (level < 0.5) { rgb = shadow; } else if (level > 1.5) { rgb = high; }
    } else if (level < 0.5) {
        rgb = shadow;
    }
    // Яркость экземпляра и цвет солнца/неба (без плавных переходов по поверхности); ночью темнее.
    let tint = mix(vec3<f32>(1.0), lit / max(peak, 1e-4), 0.25);
    rgb = rgb * in.color.b * tint * mix(1.0, 0.32, s.b.w);
    // Свечение ночью: ярче вдвое и пробивается сквозь муть дальше (dreamcore-акцент рифа).
    let g = glow * (1.0 + 1.2 * s.b.w);
    if (glow > 0.0) {
        rgb = max(rgb, main * min(g, 1.0));
    }

    var color = main_pass_post_lighting_processing(pbr, vec4<f32>(rgb, 1.0)).rgb;
    let dist = length(view.world_position - p);
    if (glow > 0.0) {
        color = max(color, main * min(g, 1.0) * 0.8 * exp(-dist * mix(0.05, 0.025, s.b.w)) * s.b.w);
    }
    if (glow > 0.3) {
        color = max(color, main * (glow - 0.25) * 0.6 * exp(-dist * 0.05));
    }
    var out: FragmentOutput;
    out.color = vec4<f32>(color, 1.0 - 0.1 * smoothstep(10.0, 28.0, dist));
    return out;
}
