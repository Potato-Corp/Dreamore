// Логотип DREAMORE и надпись DEMO в меню (ui_fx::TitleMaterial): буквы — пластина в пространстве с
// той же проекцией, что у кнопок, по ним едет градиент (тёплые буквы — закатный, голубые —
// ледяной), рядом с мышью они светлеют. Свет и краски считаются по клеткам рисунка, форма букв,
// обводка и светотень остаются из картинки.

import bevy_render::globals::Globals;
import bevy_ui_render::ui_vertex_output::UiVertexOutput;

struct Title {
    // xy: мышь в долях картинки (0..1), z: сила отклика 0..1, w: ночь 0..1.
    state: vec4<f32>,
    // Оси пластины и проекция — как в ui_button.wesl.
    u: vec4<f32>,
    v: vec4<f32>,
    // x: поля вокруг картинки, y: с какой доли высоты отражение, z: клетка рисунка, w: 1 — градиент едет, +2 — тёплые буквы золотые, +4·n — прозрачность.
    look: vec4<f32>,
};

@group(0) @binding(1) var<uniform> globals: Globals;
@group(1) @binding(0) var<uniform> m: Title;
@group(1) @binding(1) var logo: texture_2d<f32>;
@group(1) @binding(2) var logo_sampler: sampler;

fn hit(s: vec2<f32>, n: vec3<f32>, h: f32) -> vec2<f32> {
    let d = m.v.w;
    let a = d * m.u.xy + s * m.u.z;
    let b = d * m.v.xy + s * m.v.z;
    let r = s * (d - h * n.z) - d * h * n.xy;
    let det = a.x * b.y - a.y * b.x;
    return vec2<f32>(r.x * b.y - r.y * b.x, a.x * r.y - a.y * r.x) / (det * m.u.w);
}

fn ring(c: array<vec3<f32>, 4>, t: f32) -> vec3<f32> {
    var k = c;
    let x = fract(t) * 4.0;
    let i = i32(floor(x)) % 4;
    return mix(k[i], k[(i + 1) % 4], smoothstep(0.0, 1.0, fract(x)));
}

fn lum(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.30, 0.59, 0.11));
}

fn read(uv: vec2<f32>) -> vec4<f32> {
    let c = textureSampleLevel(logo, logo_sampler, clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0);
    return select(vec4<f32>(0.0), c, all(uv >= vec2<f32>(0.0)) && all(uv <= vec2<f32>(1.0)));
}

@fragment
fn fragment(in: UiVertexOutput) -> @location(0) vec4<f32> {
    let half = in.size * 0.5 - vec2<f32>(m.look.x);
    let s = in.uv * in.size - in.size * 0.5;
    let n = cross(m.u.xyz, m.v.xyz);
    let uv = hit(s, n, 0.0) / (half * 2.0) + 0.5;
    let src = read(uv);

    // Тень букв на фоне: сдвигается, когда логотип наклонён.
    let drop = vec2<f32>(0.0, half.x * 0.010) - n.xy * half.x * 0.06;
    let under = hit(s - drop, n, 0.0) / (half * 2.0) + 0.5;
    let shade = select(read(under).a * 0.34, 0.0, under.y > m.look.y);
    let ink = vec3<f32>(0.01, 0.008, 0.04);
    // В look.w упакованы флаги градиента и прозрачность всего логотипа (плавная смена окон).
    let hidden = floor(m.look.w / 4.0);
    let flags = m.look.w - hidden * 4.0;
    let seen = 1.0 - hidden / 255.0;
    if (src.a <= 0.003) {
        return vec4<f32>(ink, shade * seen);
    }

    let dim = vec2<f32>(textureDimensions(logo));
    let cell = (floor(uv * dim / m.look.z) + 0.5) * m.look.z / dim;
    let aspect = vec2<f32>(dim.x / dim.y, 1.0);
    let mirrored = cell.y > m.look.y;
    var at = cell;
    if (mirrored) {
        // В отражении свет и краски тоже отражены.
        at.y = 2.0 * m.look.y - at.y;
    }

    // Краски едут вперёд; яркость берётся из рисунка, поэтому объём букв цел.
    let gold = flags > 1.5;
    let time = globals.time * (flags - select(0.0, 2.0, gold));
    let w = at * aspect;
    let flow = w.y * 0.22 - w.x * 0.34 + time * 0.1 + 0.05 * sin(w.x * 2.3 + w.y * 3.0 + time * 0.698132);
    let sunset = ring(array<vec3<f32>, 4>(vec3<f32>(1.0, 0.36, 0.05), vec3<f32>(1.0, 0.16, 0.13), vec3<f32>(0.46, 0.10, 0.86), vec3<f32>(0.96, 0.12, 0.36)), flow);
    let cold = ring(array<vec3<f32>, 4>(vec3<f32>(0.10, 0.44, 1.0), vec3<f32>(0.10, 0.72, 0.92), vec3<f32>(0.34, 0.24, 1.0), vec3<f32>(0.16, 0.52, 1.0)), flow);
    // Золотые буквы: оранжевый, жёлтый, золотой, без красного и лилового; переходы мягкие.
    let amber = ring(array<vec3<f32>, 4>(vec3<f32>(1.0, 0.27, 0.01), vec3<f32>(1.0, 0.36, 0.015), vec3<f32>(1.0, 0.45, 0.03), vec3<f32>(1.0, 0.35, 0.02)), flow);
    let warm = select(sunset, amber, gold);
    let light = lum(src.rgb);
    let heat = src.r - src.b;
    let paint = mix(cold, warm, step(0.0, heat));
    // Оттенок той же яркости; что не влезает в 1, уходит в белое, а не обрезается.
    let tint = paint * (light / max(lum(paint), 0.42));
    let over = max(max(tint.r, max(tint.g, tint.b)) - 1.0, 0.0);
    let hue = mix(min(tint, vec3<f32>(1.0)), vec3<f32>(1.0), clamp(over * 0.22, 0.0, 0.55));
    // На «родном» цвете круга (первый) буквы остаются как нарисованы, дальше перекрашиваются.
    let shift = ring(array<vec3<f32>, 4>(vec3<f32>(0.10), vec3<f32>(0.78), vec3<f32>(0.90), vec3<f32>(0.78)), flow).x;
    let strong = smoothstep(0.04, 0.26, abs(heat)) * select(shift, 0.75, gold && heat >= 0.0);
    var rgb = mix(src.rgb, hue, strong);

    let off = (at - m.state.xy) * aspect;
    let k = m.state.z * select(1.0, 0.45, mirrored);
    let spot = exp(-dot(off, off) * 5.0);
    // Узкая косая полоса блика едет вместе с мышью.
    let band = (off.x + off.y * 0.45) / 0.10;
    let streak = exp(-band * band) * exp(-off.y * off.y * 3.0);
    // Тёмную обводку не трогаем: по ней буквы читаются.
    let body = smoothstep(0.03, 0.25, light);
    let steps = floor((spot * 0.34 + streak * 0.28) * 10.0 + 0.5) / 10.0;
    rgb = rgb * (1.0 + steps * k * body + dot(n.xy, vec2<f32>(-0.55, -0.83)) * 1.3);
    rgb = rgb + vec3<f32>(1.0, 0.95, 0.86) * steps * k * body * 0.20;
    // Ночью логотип чуть спокойнее, чтобы не слепил на тёмном небе.
    rgb = rgb * (1.0 - 0.14 * m.state.w);
    let sum = src.a + shade * (1.0 - src.a);
    return vec4<f32>(mix(ink, rgb, src.a / sum), sum * seen);
}
