// Пиксельный фильтр на маленькой картинке мира (как «3D pixel art»):
// у каждого игрового пикселя смотрим соседей. На тёмной стороне резкого перепада — тёмный
// контур, на светлой (сверху и слева, откуда «свет») — светлая кромка. Плюс лёгкая
// постеризация цвета. Всё по целым пикселям картинки, без сглаживания.

import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;

// x: сила (0 — выключено), y: порог перепада яркости, z: уровни цвета, w: сила кромки
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> params: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var screen: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var screen_sampler: sampler;
// Дизеринг (подводные туннели): x — сила 0..1, y — уровни цвета.
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var<uniform> dither: vec4<f32>;

// Матрица Байера 4x4: порог для пикселя, 0..1.
fn bayer(p: vec2<i32>) -> f32 {
    let m = array<f32, 16>(0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);
    let i = (p.y & 3) * 4 + (p.x & 3);
    return (m[i] + 0.5) / 16.0;
}

// Упорядоченный дизеринг: цвет сводится к `dither.y` уровням, переходы — шахматкой пикселей.
fn dithered(c: vec3<f32>, p: vec2<i32>) -> vec3<f32> {
    if (dither.x <= 0.0) {
        return c;
    }
    let levels = dither.y;
    let g = pow(max(c, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2));
    let q = floor(g * levels + bayer(p)) / levels;
    return pow(mix(g, q, dither.x), vec3<f32>(2.2));
}

fn lum(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.299, 0.587, 0.114));
}

// Лёгкая цветокоррекция: тени холоднее, свет теплее. Яркость и насыщенность почти не меняются:
// цвета зон и темнота шахт — решения пользователя.
fn grade(c: vec3<f32>) -> vec3<f32> {
    let l = lum(c);
    let tone = mix(vec3<f32>(0.94, 0.98, 1.10), vec3<f32>(1.035, 1.005, 0.95), smoothstep(0.02, 0.55, l));
    return c * tone * (0.97 + 0.06 * smoothstep(0.05, 0.6, l));
}

fn at(p: vec2<i32>, size: vec2<i32>) -> vec3<f32> {
    let q = clamp(p, vec2<i32>(0, 0), size - vec2<i32>(1, 1));
    return textureLoad(screen, q, 0).rgb;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let size = vec2<i32>(textureDimensions(screen));
    let p = clamp(vec2<i32>(in.uv * vec2<f32>(size)), vec2<i32>(0, 0), size - vec2<i32>(1, 1));
    let raw = textureLoad(screen, p, 0);
    var c = raw.rgb;
    // Вода помечена альфой < 1: на ней фильтр выглядит плохо, оставляем как есть.
    // Альфа 0.9..1 — дальняя листва (foliage.wesl): чем дальше, тем слабее фильтр.
    let k = select(params.x * clamp((raw.a - 0.9) * 10.0, 0.0, 1.0), 0.0, raw.a < 0.89);
    if (k <= 0.0) {
        return vec4<f32>(dithered(grade(c), p), 1.0);
    }
    // Яркость в «восприятии» (корень), чтобы тёмные места тоже давали контур.
    let l = sqrt(lum(c));
    let up = sqrt(lum(at(p + vec2<i32>(0, -1), size)));
    let down = sqrt(lum(at(p + vec2<i32>(0, 1), size)));
    let left = sqrt(lum(at(p + vec2<i32>(-1, 0), size)));
    let right = sqrt(lum(at(p + vec2<i32>(1, 0), size)));
    let t = params.y;
    // Тёмная сторона перепада: сосед заметно светлее — контур.
    let darker = max(max(up - l, down - l), max(left - l, right - l));
    let outline = smoothstep(t, t * 2.5, darker);
    // Светлая сторона снизу-справа от тени: кромка светлеет (грань ловит свет).
    let lighter = max(l - down, l - right);
    let rim = smoothstep(t, t * 2.5, lighter) * (1.0 - outline);
    c = c * (1.0 - 0.45 * k * outline);
    c = c + (c * 0.6 + vec3<f32>(0.04)) * (params.w * k * rim);
    // Постеризация в гамме с шахматкой Байера на переходах: плавные градиенты (а их больше
    // всего вблизи, на крупных гранях) превращаются в ступени пиксель-арта (просьба 2026-12-04:
    // «пиксельный шейдер вблизи сильнее»).
    let levels = params.z;
    let g = pow(max(c, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2));
    let q = floor(g * levels + bayer(p)) / levels;
    c = grade(pow(mix(g, q, k), vec3<f32>(2.2)));
    return vec4<f32>(dithered(c, p), 1.0);
}
