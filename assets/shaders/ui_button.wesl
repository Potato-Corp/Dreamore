// Кнопка или карточка меню (ui_fx::ButtonMaterial) — настоящая пластина в пространстве: наклонена
// за мышью и спроецирована камерой, поэтому дальние углы меньше ближних. Для каждой точки экрана
// луч камеры пересекается с плоскостью пластины (`hit`), и весь рисунок считается уже на ней.
// Узел шире кнопки на поля (`frame.w`): в них видны выступающие углы, торец и тень. Сияния нет.
// Пикселизация лежит поверх, как на экране игры: сетка клеток `CELL` стоит на экране, а пластина
// наклоняется под ней. Поэтому края и кромка не застывшие, а перебегают по пикселям. Цвет —
// ступенями с шахматкой Байера.

import bevy_render::globals::Globals;
import bevy_ui_render::ui_vertex_output::UiVertexOutput;

struct Button {
    // Градиент: верх-лево, середина, низ-право (линейные, с прозрачностью).
    a: vec4<f32>,
    b: vec4<f32>,
    c: vec4<f32>,
    // Цвет блика под мышью; w: насколько видна вся кнопка (плавная смена окон).
    glow: vec4<f32>,
    // xy: мышь в долях кнопки (0..1), z: наведение 0..1, w: нажатие 0..1.
    state: vec4<f32>,
    // x: радиус пятна, y: сила кромки, z: сила света, w: живой градиент (0 нет; нечётное едет,
    // чётное стоит; пары 1–2 закат, 3–4 золото, 5–6 красный — `ui_fx::Tone`).
    look: vec4<f32>,
    // Оси пластины (вправо и вниз) в пространстве, z — к зрителю. u.w: масштаб, v.w: даль камеры.
    u: vec4<f32>,
    v: vec4<f32>,
    // x: радиус углов, y: толщина, z: размытие тени, w: поля вокруг кнопки.
    frame: vec4<f32>,
    // Карточка с рисунком: x: есть рисунок, y: его доля по высоте, z: яркость, w: золотая рамка.
    art: vec4<f32>,
    // Переезд выделения между вариантами (`ui_fx::Slide`): середина полосы от середины кнопки
    // и её половины сторон.
    slide: vec4<f32>,
    // xy: где угол выбранной кнопки относительно угла этой, z: сколько промежутка закрашивать,
    // w: живой градиент полосы (как look.w), 0 — переезда нет.
    origin: vec4<f32>,
};

@group(0) @binding(1) var<uniform> globals: Globals;
@group(1) @binding(0) var<uniform> m: Button;
@group(1) @binding(1) var picture: texture_2d<f32>;
@group(1) @binding(2) var picture_sampler: sampler;

const CELL: f32 = 3.0;

// Центр клетки экрана под точкой (сетка от левого верхнего угла ровно лежащей кнопки).
fn snap(p: vec2<f32>, half: vec2<f32>) -> vec2<f32> {
    return (floor((p + half) / CELL) + 0.5) * CELL - half;
}

fn bayer(p: vec2<i32>) -> f32 {
    let t = array<f32, 16>(0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);
    return (t[(p.y & 3) * 4 + (p.x & 3)] + 0.5) / 16.0;
}

// Расстояние до края скруглённого прямоугольника с центром в нуле: внутри меньше нуля.
fn edge(p: vec2<f32>, half: vec2<f32>, radius: f32) -> f32 {
    let r = min(radius, min(half.x, half.y));
    let q = abs(p) - half + vec2<f32>(r);
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

// Где луч камеры через точку экрана `s` встречает пластину, поднятую на `h` над осью (то же
// преобразование, что `ui_fx::Plate::project`, только обратно).
fn hit(s: vec2<f32>, n: vec3<f32>, h: f32) -> vec2<f32> {
    let d = m.v.w;
    let a = d * m.u.xy + s * m.u.z;
    let b = d * m.v.xy + s * m.v.z;
    let r = s * (d - h * n.z) - d * h * n.xy;
    let det = a.x * b.y - a.y * b.x;
    return vec2<f32>(r.x * b.y - r.y * b.x, a.x * r.y - a.y * r.x) / (det * m.u.w);
}

// Круг цветов: t 0..1 возвращается в начало без шва. Закатный, золотой или красный.
fn flow(t: f32, tone: i32) -> vec3<f32> {
    var c = array<vec3<f32>, 5>(
        vec3<f32>(1.000, 0.393, 0.059),
        vec3<f32>(0.888, 0.107, 0.133),
        vec3<f32>(0.214, 0.033, 0.474),
        vec3<f32>(0.680, 0.066, 0.250),
        vec3<f32>(1.000, 0.230, 0.075),
    );
    if (tone == 1) {
        c = array<vec3<f32>, 5>(
            vec3<f32>(1.000, 0.230, 0.015),
            vec3<f32>(1.000, 0.370, 0.025),
            vec3<f32>(1.000, 0.610, 0.070),
            vec3<f32>(1.000, 0.450, 0.035),
            vec3<f32>(0.900, 0.170, 0.012),
        );
    } else if (tone == 2) {
        c = array<vec3<f32>, 5>(
            vec3<f32>(0.480, 0.008, 0.016),
            vec3<f32>(0.800, 0.025, 0.030),
            vec3<f32>(1.000, 0.230, 0.190),
            vec3<f32>(0.860, 0.060, 0.055),
            vec3<f32>(0.330, 0.004, 0.018),
        );
    }
    let x = fract(t) * 5.0;
    let i = i32(floor(x)) % 5;
    return mix(c[i], c[(i + 1) % 5], smoothstep(0.0, 1.0, fract(x)));
}

// Живой градиент в точке кнопки `w`. Скорости кратны часу: часы Bevy (globals.time)
// через час начинаются с нуля, и шва не видно.
fn live(w: vec2<f32>, dith: f32, look: f32) -> vec3<f32> {
    let kind = i32(look + 0.5) - 1;
    let time = select(globals.time, 0.0, (kind & 1) == 1);
    let sway = 0.055 * sin(w.y * 0.045 + w.x * 0.012 + time * 0.698132) + 0.045 * sin(w.x * 0.021 - w.y * 0.03 - time * 0.448799);
    let t = w.y / 300.0 - w.x / 460.0 + time * 0.1 + sway + dith * 0.018;
    return flow(t, kind / 2);
}

// Точка под полосой выделения, пока она едет.
fn under(p: vec2<f32>) -> bool {
    return m.origin.w > 0.0 && all(m.slide.zw > vec2<f32>(0.5)) && edge(p - m.slide.xy, m.slide.zw, m.frame.x) <= 0.0;
}

@fragment
fn fragment(in: UiVertexOutput) -> @location(0) vec4<f32> {
    let half = in.size * 0.5 - vec2<f32>(m.frame.w);
    let size = half * 2.0;
    let s = snap(in.uv * in.size - in.size * 0.5, half);
    let n = cross(m.u.xyz, m.v.xyz);
    let hover = m.state.z;
    let press = m.state.w;

    // Тень лежит на фоне: чем выше поднята пластина, тем она дальше и мягче.
    let blur = m.frame.z * (1.0 + 0.35 * hover);
    let drop = vec2<f32>(0.0, m.frame.z * (0.30 + 0.22 * hover)) - n.xy * m.frame.z * 1.6;
    let sh = clamp(0.5 - edge(s - drop, half, m.frame.x) / (2.0 * blur), 0.0, 1.0);
    var out = vec4<f32>(0.006, 0.006, 0.030, sh * sh * (3.0 - 2.0 * sh) * 0.46);

    let p0 = hit(s, n, 0.0);
    let d = edge(p0, half, m.frame.x);

    // Торец: та же форма глубже на толщину; виден с той стороны, что повёрнута к зрителю.
    if (m.frame.y > 0.0) {
        let side = step(edge(hit(s, n, -m.frame.y), half, m.frame.x), 0.0);
        let side_col = mix(m.c.rgb, m.b.rgb, 0.5) * 0.42 + vec3<f32>(0.004, 0.004, 0.012);
        out = vec4<f32>(mix(out.rgb, side_col, side), max(out.a, side * 0.97));
    }

    let inside = step(d, 0.0);
    if (inside <= 0.0) {
        // Полоса натянута между кнопками: каждая закрашивает свои углы и половину промежутка.
        if (under(s) && all(abs(s) <= half + vec2<f32>(m.origin.z))) {
            let bd = bayer(vec2<i32>(floor((s + half) / CELL) + 64.0)) - 0.5;
            let g = pow(live(s + half - m.origin.xy, bd, m.origin.w), vec3<f32>(1.0 / 2.2));
            return vec4<f32>(pow(floor(g * 18.0 + bd + 0.5) / 18.0, vec3<f32>(2.2)), 0.98 * m.glow.w);
        }
        out.a = out.a * m.glow.w;
        return out;
    }
    let p = p0 + half;
    let cell = vec2<i32>(floor((s + half) / CELL) + 64.0);
    let q = p;
    let dith = bayer(cell) - 0.5;
    let top = 1.0 - clamp(q.y / size.y, 0.0, 1.0);

    var rgb: vec3<f32>;
    var a: f32;
    if (m.look.w > 0.0) {
        // Градиент едет вперёд и переливается.
        rgb = live(q, dith, m.look.w);
        a = 0.98;
    } else {
        let t = clamp(q.x / size.x * 0.62 + q.y / size.y * 0.38 + dith * 0.05, 0.0, 1.0);
        let col = mix(mix(m.a, m.b, smoothstep(0.0, 0.55, t)), m.c, smoothstep(0.45, 1.0, t));
        rgb = col.rgb;
        a = mix(col.a, min(col.a + 0.06, 1.0), hover);
        if (under(p0)) {
            rgb = live(q - m.origin.xy, dith, m.origin.w);
            a = 0.98;
        }
    }
    if (m.art.x > 0.0) {
        // Рисунок сверху карточки тает в цвет подписи.
        let v = max(p.y, 0.0) / (size.y * m.art.y);
        let pic = textureSampleLevel(picture, picture_sampler, vec2<f32>(p.x / size.x, min(v, 0.999)), 0.0).rgb;
        let fade = 1.0 - smoothstep(0.74, 1.0, v + dith * 0.02);
        rgb = mix(m.b.rgb, pic * mix(m.art.z, 1.0, hover), fade);
        a = 1.0;
    } else {
        rgb = rgb * (0.86 + 0.28 * top);
    }

    // Свет: лампа висит перед пластиной над мышью. Наклон меняет и общую яркость, и место блика.
    let far = m.look.x;
    let lamp = vec3<f32>((m.state.xy - 0.5) * size, far * 0.75);
    let at = (m.u.xyz * (q.x - half.x) + m.v.xyz * (q.y - half.y)) * m.u.w;
    let l = normalize(lamp - at);
    let eye = normalize(vec3<f32>(0.0, 0.0, m.v.w) - at);
    let shine = pow(max(dot(n, normalize(l + eye)), 0.0), 34.0);
    let lit = mix(shine, floor(shine * 12.0 + dith + 0.5) / 12.0, 0.6) * hover * m.look.z;
    // Боковой свет сверху слева: грани отвечают на наклон даже вдали от мыши.
    let turn = dot(n.xy, vec2<f32>(-0.55, -0.83));
    rgb = rgb * (1.0 + 1.5 * turn) + m.glow.rgb * lit;

    // Кромка: сверху ярче; ближний к лампе край загорается.
    // На наклонённой пластине вдоль кромки бегут искры: переливается по пикселям.
    let lean = clamp(length(n.xy) * 9.0, 0.0, 1.0);
    let spark = floor((0.5 + 0.5 * sin((q.x - q.y) * 0.055 - globals.time * 4.188790)) * 4.0 + dith + 0.5) / 4.0;
    let rim = smoothstep(-3.9, -1.4, d) * m.look.y * (1.0 + 1.1 * lean * spark);
    let away = q - m.state.xy * size;
    let near = exp(-dot(away, away) / (far * far) * 0.9) * hover;
    let edge_light = rim * (0.14 + 0.28 * top + 0.60 * near);
    rgb = rgb + mix(vec3<f32>(0.75, 0.85, 1.0), m.glow.rgb, 0.5 * near) * edge_light;
    if (m.art.w > 0.0) {
        let px = far / 130.0;
        rgb = mix(rgb, vec3<f32>(1.0, 0.60, 0.12), smoothstep(-3.6 * px, -2.6 * px, d));
    }

    // Нажатие: пластина темнеет к краям, как вдавленная.
    let inner = clamp(1.0 + d / 14.0, 0.0, 1.0);
    rgb = max(rgb, vec3<f32>(0.0)) * (1.0 - press * (0.10 + 0.26 * inner));
    // Ступени цвета в гамме, переходы шахматкой.
    let g = pow(rgb, vec3<f32>(1.0 / 2.2));
    rgb = pow(floor(g * 18.0 + dith + 0.5) / 18.0, vec3<f32>(2.2));
    let k = a * inside;
    let sum = k + out.a * (1.0 - k);
    return vec4<f32>((rgb * k + out.rgb * out.a * (1.0 - k)) / max(sum, 0.001), sum * m.glow.w);
}
