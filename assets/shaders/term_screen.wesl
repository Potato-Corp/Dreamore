// Экран терминала (term_fx.rs): проход по готовой картинке окна вместе с интерфейсом.
// Внутри экрана: чуть выпуклое стекло, лёгкое размытие и свечение букв, мелкое зерно
// (своё у каждой точки и каждого кадра — без сетки), слабые полосы развёртки, тень корпуса
// по краям и блик стекла. Вокруг экрана: свет экрана на корпус и лёгкое затемнение
// (глаза привыкли к яркому экрану). Всё умножено на общую силу `extra.y`.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

struct Term {
    // Экран в точках окна: левый верх (xy) и правый низ (zw).
    rect: vec4<f32>,
    // Цвет света экрана (линейный), w — сила света на корпус.
    glow: vec4<f32>,
    // x: размытие, y: выпуклость, z: зерно, w: глубина.
    look: vec4<f32>,
    // x: яркость экрана, y: ореол, z: темнее вокруг, w: время, с.
    adapt: vec4<f32>,
    // x: масштаб (высота окна / 1080), y: общая сила, z: полосы, w: 1 — экран на всё окно, 2 — он синий (загрузка).
    extra: vec4<f32>,
};

@group(0) @binding(0) var screen_texture: texture_2d<f32>;
@group(0) @binding(1) var texture_sampler: sampler;
@group(0) @binding(2) var<uniform> m: Term;

fn hash(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2<f32>(0.1031, 0.1030));
    let r = q + dot(q, q.yx + 33.33);
    return fract((r.x + r.y) * r.x);
}

// Расстояние до края скруглённого прямоугольника (центр в нуле): внутри меньше нуля.
fn rounded(p: vec2<f32>, half: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - half + r;
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

fn tap(uv: vec2<f32>) -> vec3<f32> {
    return textureSampleLevel(screen_texture, texture_sampler, uv, 0.0).rgb;
}

// Среднее по кольцу из 8 точек радиуса `r` (в долях экрана по осям).
fn ring(uv: vec2<f32>, r: vec2<f32>) -> vec3<f32> {
    var s = vec3<f32>(0.0);
    for (var i = 0; i < 8; i++) {
        let a = f32(i) * 0.785398 + 0.3927;
        s += tap(uv + vec2<f32>(cos(a), sin(a)) * r);
    }
    return s / 8.0;
}

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let size = vec2<f32>(textureDimensions(screen_texture));
    let px = in.uv * size;
    let base = tap(in.uv);
    let on = m.extra.y;
    if on <= 0.0 {
        return vec4<f32>(base, 1.0);
    }
    let k = max(m.extra.x, 0.5);
    let lo = m.rect.xy;
    let hi = m.rect.zw;
    let center = (lo + hi) * 0.5;
    let half = max((hi - lo) * 0.5, vec2<f32>(1.0));
    let corner = 6.0 * k * (1.0 - min(m.extra.w, 1.0));
    let edge = rounded(px - center, half, corner);

    // ---- Вокруг экрана: свет на корпус и лёгкое затемнение.
    if edge > 0.0 {
        let dim = 1.0 - m.adapt.z * on;
        let spill = m.glow.rgb * m.glow.w * exp(-edge / (34.0 * k)) * on;
        return vec4<f32>(base * dim + spill, 1.0);
    }

    // ---- Выпуклое стекло: точка экрана берёт картинку чуть ближе к центру у краёв.
    let c = (px - center) / half;
    let src = center + c * half * (1.0 + m.look.y * on * dot(c, c));
    let uv = clamp(src / size, (lo + 0.5) / size, (hi - 0.5) / size);

    // ---- Размытие и свечение букв.
    let sharp = tap(uv);
    let texel = 1.0 / size;
    let soft = (sharp * 2.0 + ring(uv, texel * 1.25 * k)) / 3.0;
    let blurred = mix(sharp, soft, clamp(m.look.x * on, 0.0, 1.0));
    let wide = ring(uv, texel * 4.5 * k) * 0.6 + ring(uv, texel * 10.0 * k) * 0.4;
    // Светятся только яркие места (буквы), чёрный фон не сереет.
    let halo = max(wide - vec3<f32>(0.03), vec3<f32>(0.0)) * m.adapt.y * on;
    var col = blurred * mix(1.0, m.adapt.x, on) + halo;

    // ---- Полосы развёртки: тонкие, шаг по размеру окна; медленная светлая волна.
    let pitch = max(2.0, round(3.0 * k));
    let line = 0.5 + 0.5 * cos(px.y / pitch * 6.28318);
    let roll = 0.5 + 0.5 * sin((px.y / size.y) * 6.0 - m.adapt.w * 0.7);
    col *= 1.0 - m.extra.z * on * line + 0.03 * on * roll * roll;

    // ---- Зерно: своё у каждой точки и кадра (без клеток); на светлом заметнее.
    let frame = floor(m.adapt.w * 24.0);
    let n = hash(px + vec2<f32>(frame * 37.0, frame * 17.0)) - 0.5;
    let grain = n * m.look.z * on * (0.45 + 1.4 * luma(col));
    // У синего экрана зерно в цвет фона: там заметнее всего синее.
    col += grain * select(vec3<f32>(0.85, 1.0, 0.9), vec3<f32>(0.35, 0.75, 1.9), m.extra.w > 1.5);

    // ---- Глубина: тень корпуса у краёв, темнее углы, слабый блик стекла сверху слева.
    let inner = -edge;
    let shade = 1.0 - m.look.w * on * exp(-inner / (16.0 * k));
    let vign = 1.0 - 0.22 * on * pow(clamp(dot(c * c, vec2<f32>(0.5)) * 2.0, 0.0, 1.0), 1.5);
    let glass = 0.025 * on * smoothstep(0.55, -0.4, c.x * 0.6 + c.y) * smoothstep(-1.0, -0.2, c.y);
    col = col * shade * vign + m.glow.rgb * glass;

    return vec4<f32>(max(col, vec3<f32>(0.0)), 1.0);
}
