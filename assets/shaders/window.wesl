// Окна построек (structures::WindowMaterial), по образцу воды (water.wesl).
// Режим в альфе цвета вершины (×8; 3 — стекло блоков с рамой, см. ниже):
//   0 — прозрачное стекло: видно настоящую сцену за ним (текстура пропускания, как дно у
//       воды) с лёгким искажением неровного стекла;
//   1 — окно сплошного блока: за стеклом рисуется комната (interior mapping — пол, потолок
//       с лампой, стены), которая сдвигается при движении, как настоящая.
// Поверх: отражение неба по Френелю, солнечный блик (двигается вместе со взглядом и
// солнцем) и медленный косой отсвет, бегущий по стеклу. Цвет вершины — оттенок стекла.

import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_view_bindings::{view, globals};
// Картинки сцены нет у камеры отражений воды: там стекло показывает небо.
@if(VIEW_TRANSMISSION_TEXTURE) import bevy_pbr::render::mesh_view_bindings::{view_transmission_texture, view_transmission_sampler};

struct Glass {
    // xyz: направление на солнце (или луну), w: яркость источника
    sun: vec4<f32>,
    // x: дневной свет 0..1, y: начало тумана, z: конец тумана, w: -
    sky: vec4<f32>,
    // цвета неба: зенит и горизонт (линейные)
    top: vec4<f32>,
    horizon: vec4<f32>,
    fog_color: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> glass: Glass;
// Картина в рамке (режим 2).
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var picture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var picture_sampler: sampler;

fn hash2(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}

// Небо по направлению: зенит, горизонт, снизу тёмная земля.
fn sky_dir(r: vec3<f32>, light: f32) -> vec3<f32> {
    if (r.y >= 0.0) {
        return mix(glass.horizon.rgb, glass.top.rgb, pow(clamp(r.y, 0.0, 1.0), 0.6));
    }
    return mix(glass.horizon.rgb * 0.55, vec3<f32>(0.10, 0.13, 0.11) * light, clamp(-r.y * 3.0, 0.0, 1.0));
}

// Комната за окном сплошного блока. q — точка на стекле в осях окна (м), d — луч в
// тех же осях (x вдоль, y вверх, z вглубь, d.z > 0). Возвращает цвет.
fn room(q: vec2<f32>, d: vec3<f32>, light: f32, seed: f32, framed: bool) -> vec3<f32> {
    // Одна комната на окно: q — от середины окна (uv), комната по центру.
    let size = vec3<f32>(5.4, 3.8, 4.0);
    let lo = -size.xy * 0.5;
    let hi = size.xy * 0.5;
    let tx = select((lo.x - q.x) / d.x, (hi.x - q.x) / d.x, d.x > 0.0);
    let ty = select((lo.y - q.y) / d.y, (hi.y - q.y) / d.y, d.y > 0.0);
    let tz = size.z / max(d.z, 0.001);
    let t = min(tx, min(ty, tz));
    let h = vec3<f32>(q + d.xy * t, d.z * t);
    let local = vec3<f32>(h.xy - lo, h.z);
    // Пиксели по 1/16 м, как текстуры игры.
    let px = floor(local * 16.0) / 16.0;
    let lit = seed > 0.15;
    var c: vec3<f32>;
    if (t == tz) {
        // Задняя стена: светлая, с полосой плинтуса и тёмной дверью у некоторых комнат.
        c = vec3<f32>(0.86, 0.85, 0.80);
        if (px.y < 0.12) { c = vec3<f32>(0.45, 0.47, 0.48); }
        if (seed > 0.7 && abs(px.x - size.x * 0.7) < 0.5 && px.y < 2.1) { c = vec3<f32>(0.30, 0.33, 0.36); }
        // Картина пользователя в деревянной рамке посередине задней стены (без пикселизации).
        let fc = vec2<f32>(size.x * 0.5, 1.75);
        let fh = vec2<f32>(0.62, 0.62);
        let fo = local.xy - fc;
        if (framed && all(abs(fo) < fh + vec2<f32>(0.09))) {
            if (all(abs(fo) < fh)) {
                let uv = vec2<f32>(fo.x / fh.x * 0.5 + 0.5, 0.5 - fo.y / fh.y * 0.5);
                let pc = textureSampleLevel(picture, picture_sampler, uv, 0.0);
                c = mix(vec3<f32>(0.97, 0.96, 0.92), pc.rgb, pc.a);
            } else {
                let edge = max(abs(fo.x) - fh.x, abs(fo.y) - fh.y);
                c = select(vec3<f32>(0.42, 0.26, 0.12), vec3<f32>(0.62, 0.42, 0.20), edge > 0.03);
            }
        } else if (!framed && seed < 0.6 && abs(px.x - size.x * 0.32) < 0.45 && abs(px.y - 1.7) < 0.35) {
            // Плакат или картина.
            c = select(vec3<f32>(0.30, 0.62, 0.62), vec3<f32>(0.85, 0.55, 0.30), seed > 0.48);
        }
    } else if (t == ty) {
        if (d.y < 0.0) {
            // Пол: доски.
            let plank = floor(px.x * 2.5);
            c = vec3<f32>(0.55, 0.42, 0.30) * (0.88 + 0.12 * hash2(vec2<f32>(plank, seed * 91.0)));
        } else {
            // Потолок с круглой лампой посередине.
            c = vec3<f32>(0.90, 0.91, 0.90);
            let lamp = length(vec2<f32>(px.x - size.x * 0.5, px.z - size.z * 0.5));
            if (lamp < 0.45) { c = select(vec3<f32>(0.6), vec3<f32>(1.6, 1.5, 1.3), lit); }
        }
    } else {
        // Боковые стены чуть темнее.
        c = vec3<f32>(0.74, 0.76, 0.74);
        if (px.y < 0.12) { c = vec3<f32>(0.42, 0.44, 0.45); }
    }
    // Свет: днём — от окна, ночью горят только «жилые» комнаты; вглубь темнее.
    let fall = mix(1.0, 0.55, clamp(h.z / size.z, 0.0, 1.0));
    // Даже без света комнату видно (иначе ночью стекло казалось глухим).
    let inside = select(0.45, 1.0, lit);
    let amb = mix(0.6 * inside, 0.9, light) * fall;
    let warm = select(vec3<f32>(1.0), vec3<f32>(1.08, 1.0, 0.86), lit);
    return c * amb * warm;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let t = globals.time;
    let day = glass.sky.x;
    let light = mix(0.10, 1.0, day);
    var tint = vec3<f32>(0.55, 0.78, 0.88);
    var mode = 0;
    @if(VERTEX_COLORS) {
        tint = in.color.rgb;
        mode = i32(round(in.color.a * 8.0));
    }
    let p = in.world_position.xyz;
    let to_eye = view.world_position - p;
    let dist = length(to_eye);
    let v = to_eye / dist;
    var n = normalize(in.world_normal);
    if (dot(n, v) < 0.0) {
        n = -n;
    }
    // Оси стекла: вдоль, вверх, наружу.
    var side = cross(vec3<f32>(0.0, 1.0, 0.0), n);
    if (length(side) < 0.1) {
        side = cross(vec3<f32>(1.0, 0.0, 0.0), n);
    }
    side = normalize(side);
    let up = normalize(cross(n, side));
    let q = vec2<f32>(dot(p, side), dot(p, up));

    // Режим 3 — стекло блоков построек (building/glass.rs): рама панели по uv в клетках
    // (+10 по x — без боковой рамы, x < -5 — сплошной торец), внутри — как прозрачное окно.
    if (mode == 3) {
        var uv = vec2<f32>(-10.0, 0.0);
        @if(VERTEX_UVS_A) {
            uv = in.uv;
        }
        var rim = uv.x <= -5.0;
        if (uv.x > 15.0) {
            // Полное стекло: биты соседей по краям (chunk_mesh::glass_joins) — там рамы нет.
            let k = floor(uv.x / 20.0);
            let bits = i32(k) - 1;
            let x = uv.x - k * 20.0;
            let dens = 14.0;
            let last = i32(dens) - 1;
            let tt = clamp(vec2<i32>(floor(vec2<f32>(x, uv.y) * dens)), vec2<i32>(0), vec2<i32>(last));
            rim = (tt.x == 0 && (bits & 1) == 0) || (tt.x == last && (bits & 2) == 0)
                || (tt.y == 0 && (bits & 4) == 0) || (tt.y == last && (bits & 8) == 0);
        } else if (!rim) {
            let dens = 14.0;
            let no_sides = uv.x > 5.0;
            let x = select(uv.x, uv.x - 10.0, no_sides);
            let last = i32(dens) - 1;
            let tt = clamp(vec2<i32>(floor(vec2<f32>(x, uv.y) * dens)), vec2<i32>(0), vec2<i32>(last));
            rim = tt.y == 0 || tt.y == last || (!no_sides && (tt.x == 0 || tt.x == last));
        }
        if (rim) {
            let lit_side = 0.55 + 0.45 * max(dot(n, normalize(glass.sun.xyz)), 0.0);
            var fc = vec3<f32>(0.55, 0.79, 0.87) * light * lit_side;
            let fk0 = clamp((dist - glass.sky.y) / (glass.sky.z - glass.sky.y), 0.0, 1.0);
            fc = mix(fc, glass.fog_color.rgb, fk0);
            return vec4<f32>(fc, 1.0);
        }
    }

    // Неровность стекла: мягкие волны в плоскости, слегка наклоняют нормаль.
    let wob = vec2<f32>(sin(q.y * 2.3 + sin(q.x * 1.3) * 1.5), cos(q.x * 1.9 + q.y * 0.7)) * 0.015;
    let nn = normalize(n + side * wob.x + up * wob.y);

    var behind: vec3<f32>;
    if (mode == 1 || mode == 2) {
        let d = -v;
        var wq = q;
        @if(VERTEX_UVS_A) {
            wq = in.uv;
        }
        // Своя комната у каждого окна: случайность по середине окна в мире.
        let mid = p - side * wq.x - up * wq.y;
        let seed = hash2(floor(mid.xz * 0.5) + floor(mid.y * 0.5) * 7.1);
        behind = room(wq, vec3<f32>(dot(d, side), dot(d, up), -dot(d, n)), light, select(seed, 0.65, mode == 2), mode == 2);
    } else {
        let screen = view.viewport.zw;
        let uv = (in.position.xy - view.viewport.xy) / screen;
        let refr = clamp(uv + wob * 0.35, vec2<f32>(0.001), vec2<f32>(0.999));
        behind = glass.horizon.rgb * light;
        @if(VIEW_TRANSMISSION_TEXTURE) {
            behind = textureSample(view_transmission_texture, view_transmission_sampler, refr).rgb;
        }
    }
    // Стекло чуть тонирует и глушит то, что за ним.
    var col = behind * mix(vec3<f32>(1.0), tint * 1.25, 0.35) * 0.9;

    // Отражение неба по Френелю (у стекла слабее, чем у воды).
    let r = reflect(-v, nn);
    let cos_v = max(dot(nn, v), 0.0);
    var fresnel = 0.06 + 0.94 * pow(1.0 - cos_v, 5.0);
    if (mode == 3) {
        // Стекло построек отражает заметнее: без этого оно выглядело дыркой (правки 2026-12-12c).
        fresnel = 0.16 + 0.84 * pow(1.0 - cos_v, 3.0);
    }
    col = mix(col, sky_dir(r, light) * light, clamp(fresnel * 0.75, 0.0, 1.0));

    // Солнечный блик: узкий яркий и широкий мягкий.
    let L = normalize(glass.sun.xyz);
    let hv = normalize(v + L);
    let nh = max(dot(nn, hv), 0.0);
    let spec = pow(nh, 700.0) * 5.0 + pow(nh, 80.0) * 0.3;
    col += vec3<f32>(1.0, 0.97, 0.9) * spec * glass.sun.w * step(0.0, L.y);

    // Бегущий отсвет: две косые полосы, едут со временем и смещаются от взгляда.
    let qp = floor(q * 16.0) / 16.0;
    let s = fract((qp.x + qp.y) * 0.22 - t * 0.06 + dot(v, side) * 0.6);
    // Слабые, чтобы не закрывали то, что за стеклом.
    let band = select(0.0, 1.0, s < 0.035) + select(0.0, 0.6, s > 0.07 && s < 0.085);
    col = mix(col, vec3<f32>(1.0), band * 0.12 * light);
    if (mode == 3) {
        // Блики на стекле построек: две косые светлые черты, чуть плывут от взгляда.
        let g2 = fract((q.x + q.y) * 0.42 + dot(v, side) * 0.35 + dot(v, up) * 0.2);
        let glint = select(0.0, 1.0, g2 > 0.10 && g2 < 0.16) + select(0.0, 0.7, g2 > 0.20 && g2 < 0.225);
        col = mix(col, vec3<f32>(1.0, 1.0, 0.98), glint * 0.32 * mix(0.35, 1.0, light));
    }

    // Туман как у остального мира.
    let fk = clamp((dist - glass.sky.y) / (glass.sky.z - glass.sky.y), 0.0, 1.0);
    col = mix(col, glass.fog_color.rgb, fk);
    return vec4<f32>(col, 1.0);
}
