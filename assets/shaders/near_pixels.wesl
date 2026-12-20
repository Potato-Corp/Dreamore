// Пиксели крупнее вблизи (src/pixel_near.rs): проход склеивает пиксели картинки в блоки,
// вдали остаются мелкие пиксели самой картинки (правка пользователя 2026-12-15).
// Блок выбирается по глубине его центра, поэтому поверхность делится на ровную сетку квадратов,
// а край близкого предмета ложится ступенькой пиксель-арта.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

@group(0) @binding(0) var screen: texture_2d<f32>;
@group(0) @binding(1) var depth: texture_depth_2d;

// Тени по глубине (src/light_fx.rs, DepthLight).
struct DepthLight {
    // x: сила тени в углах (0 — нет), y: её радиус, м; z: сила контактной тени, w: длина луча, м
    ao: vec4<f32>,
    // Направление на солнце или луну в осях камеры.
    sun: vec4<f32>,
    // x, y: тангенсы половин угла обзора; z, w: где эффект начинает и заканчивает гаснуть, м
    proj: vec4<f32>,
    // xyz: верх мира в осях камеры, w: поворот камеры вокруг него
    up: vec4<f32>,
    // Марево: x — сдвиг в пикселях (0 — нет), y — время, с; z: 1 — это камера рук
    heat: vec4<f32>,
    // Море: x — сила лучей, y — глубина глаз, м, z — время, с; w: 1 — глаза под водой
    sea: vec4<f32>,
    // Глаза в мире; оси мира X и Z в осях камеры
    eye: vec4<f32>,
    east: vec4<f32>,
    south: vec4<f32>,
}
@group(0) @binding(2) var<uniform> light: DepthLight;

// Ближняя плоскость камеры мира (PerspectiveProjection по умолчанию), глубина обратная.
const NEAR: f32 = 0.1;
// Ближе CLOSE — самый крупный блок, ближе MID — промежуточный (он есть только у 540 строк).
const CLOSE: f32 = 8.0;
const MID: f32 = 18.0;

fn dist(p: vec2<i32>) -> f32 {
    let d = textureLoad(depth, p, 0);
    if (d <= 0.0) {
        // Небо: облака и звёзды остаются мелкими пикселями картинки.
        return 1e6;
    }
    return NEAR / d;
}

// Самый крупный блок — около 180 строк на экран, какой бы ни была картинка.
fn coarsest(rows: i32) -> i32 {
    return clamp(i32(floor(f32(rows) / 180.0 + 0.25)), 1, 4);
}

fn block(d: f32, top: i32) -> i32 {
    if (d < CLOSE) {
        return top;
    }
    if (d < MID) {
        return (top + 1) / 2;
    }
    return 1;
}

// Точка сцены под пикселем в осях камеры (−z вперёд).
fn view_pos(p: vec2<i32>, size: vec2<i32>) -> vec3<f32> {
    let q = clamp(p, vec2<i32>(0, 0), size - vec2<i32>(1, 1));
    let d = textureLoad(depth, q, 0);
    let z = NEAR / max(d, 1e-5);
    let ndc = (vec2<f32>(q) + 0.5) / vec2<f32>(size) * 2.0 - 1.0;
    return vec3<f32>(ndc.x * light.proj.x * z, -ndc.y * light.proj.y * z, -z);
}

// Нормаль по соседям: из двух сторон берётся та, где перепад меньше, — край предмета не врёт.
fn view_normal(c: vec2<i32>, p: vec3<f32>, size: vec2<i32>) -> vec3<f32> {
    let r = view_pos(c + vec2<i32>(1, 0), size) - p;
    let l = p - view_pos(c - vec2<i32>(1, 0), size);
    let d = p - view_pos(c + vec2<i32>(0, 1), size);
    let u = view_pos(c - vec2<i32>(0, 1), size) - p;
    // У края картинки соседа с одной стороны нет: берём другую, иначе нормаль вырождается.
    let dx = select(l, r, c.x == 0 || (c.x < size.x - 1 && abs(r.z) < abs(l.z)));
    let dy = select(d, u, c.y == size.y - 1 || (c.y > 0 && abs(u.z) < abs(d.z)));
    return normalize(cross(dx, dy));
}

const SAMPLES: i32 = 16;
const STEPS: i32 = 10;

// Множитель света: 1 — открытое место. Шума нет нарочно: без сглаживания по кадрам он бы мерцал.
fn depth_light(c: vec2<i32>, size: vec2<i32>) -> vec3<f32> {
    if (textureLoad(depth, c, 0) <= 0.0) {
        return vec3<f32>(1.0);
    }
    let p = view_pos(c, size);
    let z = -p.z;
    let fade = 1.0 - smoothstep(light.proj.z, light.proj.w, z);
    if (fade <= 0.0) {
        return vec3<f32>(1.0);
    }
    let n = view_normal(c, p, size);
    let px = f32(size.y) * 0.5 / (light.proj.y * z);

    var occ = 0.0;
    let rad = min(light.ao.y * px, 70.0);
    if (light.ao.x > 0.0 && rad > 1.5) {
        for (var i = 0; i < SAMPLES; i++) {
            let k = (f32(i) + 0.5) / f32(SAMPLES);
            let a = f32(i) * 2.399963;
            let q = c + vec2<i32>(round(vec2<f32>(cos(a), sin(a)) * sqrt(k) * rad));
            let v = view_pos(q, size) - p;
            let d2 = dot(v, v);
            let near = max(1.0 - d2 / (light.ao.y * light.ao.y), 0.0);
            // Порог 0.12 — чтобы ровная земля под острым углом не темнела сама от себя.
            occ += max(dot(v, n) / sqrt(d2 + 1e-5) - 0.12, 0.0) * near;
        }
        occ = clamp(occ / f32(SAMPLES) * 2.6, 0.0, 1.0) * light.ao.x;
    }

    // Контактная тень: короткий луч к солнцу. Там, где предмет стоит на земле, карте теней
    // не хватает точности, и предмет будто висит.
    var hit = 0.0;
    let nl = dot(n, light.sun.xyz);
    if (light.ao.z > 0.0 && nl > 0.05) {
        let start = p + n * (0.015 + 0.003 * z);
        for (var i = 1; i <= STEPS; i++) {
            let k = f32(i) / f32(STEPS);
            let s = start + light.sun.xyz * light.ao.w * k;
            if (s.z > -NEAR) {
                break;
            }
            let uv = vec2<f32>(s.x / (light.proj.x * -s.z), -s.y / (light.proj.y * -s.z)) * 0.5 + 0.5;
            if (any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0))) {
                break;
            }
            let behind = -s.z + view_pos(vec2<i32>(uv * vec2<f32>(size)), size).z;
            if (behind > 0.01 + 0.002 * z && behind < 0.3) {
                hit = 1.0 - k * k;
                break;
            }
        }
        hit *= light.ao.z * smoothstep(0.05, 0.25, nl);
    }

    // Тень не серая, а холодная: в углу остаётся свет неба.
    let open = 1.0 - fade * (1.0 - (1.0 - occ) * (1.0 - hit));
    return mix(vec3<f32>(0.10, 0.12, 0.20), vec3<f32>(1.0), open);
}

fn lit(c: vec2<i32>, size: vec2<i32>) -> vec4<f32> {
    var s = textureLoad(screen, c, 0);
    // Луч голограммы складывает непрозрачность: дальше по кадру она нужна не больше единицы.
    s.a = min(s.a, 1.0);
    // Вода (альфа < 0.89) в глубину не пишет: там видно дно, тень от него легла бы на волны.
    if (s.a < 0.89 || (light.ao.x <= 0.0 && light.ao.z <= 0.0)) {
        return s;
    }
    // Светящееся само по себе не темнеет.
    let glow = smoothstep(1.6, 3.0, max(s.r, max(s.g, s.b)));
    return vec4<f32>(s.rgb * mix(depth_light(c, size), vec3<f32>(1.0), glow), s.a);
}

// Марево Дюн: горячий воздух у песка дрожит и поднимается. Сдвиг считается по направлению
// взгляда в мире, поэтому при повороте головы рябь стоит на месте, а не едет за экраном.
// Чем дальше точка, тем толще слой воздуха; над горизонтом и под ногами картинка спокойна.
fn heat(c: vec2<i32>, size: vec2<i32>) -> vec2<i32> {
    if (light.heat.x <= 0.0) {
        return c;
    }
    let ndc = (vec2<f32>(c) + 0.5) / vec2<f32>(size) * 2.0 - 1.0;
    let dir = normalize(vec3<f32>(ndc.x * light.proj.x, -ndc.y * light.proj.y, -1.0));
    let e = dot(dir, light.up.xyz);
    let d = textureLoad(depth, c, 0);
    let z = NEAR / max(d, 1e-5);
    // Полная сила — только вдали: на 30–40 м она рвала Кевина и его песок на полосы.
    let k = (0.25 * smoothstep(5.0, 28.0, z) + 0.75 * smoothstep(45.0, 130.0, z)) * (1.0 - smoothstep(0.02, 0.20, e));
    if (k <= 0.0) {
        return c;
    }
    let az = atan2(dir.x, -dir.z) - light.up.w;
    let t = light.heat.y;
    // Множители угла целые: круг замыкается без шва.
    let x = sin(e * 210.0 - t * 4.2 + sin(az * 34.0 + t * 0.9) * 1.7) + 0.5 * sin(e * 390.0 - t * 6.5 + az * 61.0);
    let y = 0.6 * sin(az * 83.0 + e * 120.0 - t * 3.4);
    let amp = light.heat.x * k * f32(size.y) / 540.0;
    let q = clamp(c + vec2<i32>(round(vec2<f32>(x, y) * amp)), vec2<i32>(0, 0), size - vec2<i32>(1, 1));
    // Не тянуть в марево то, что стоит ближе.
    if (NEAR / max(textureLoad(depth, q, 0), 1e-5) < min(z, 1000.0) * 0.6) {
        return c;
    }
    return q;
}

// Свет сквозь горячий воздух: волны у земли то ярче, то темнее. Песок одноцветный, и один сдвиг
// картинки на нём не виден. Волны стоят в мире, как и сдвиг, и поднимаются вверх.
fn shimmer(c: vec2<i32>, size: vec2<i32>) -> f32 {
    if (light.heat.x <= 0.0) {
        return 1.0;
    }
    let ndc = (vec2<f32>(c) + 0.5) / vec2<f32>(size) * 2.0 - 1.0;
    let dir = normalize(vec3<f32>(ndc.x * light.proj.x, -ndc.y * light.proj.y, -1.0));
    let e = dot(dir, light.up.xyz);
    let z = NEAR / max(textureLoad(depth, c, 0), 1e-5);
    let k = smoothstep(10.0, 45.0, z) * smoothstep(-0.32, -0.03, e) * (1.0 - smoothstep(0.0, 0.12, e));
    let az = atan2(dir.x, -dir.z) - light.up.w;
    let t = light.heat.y;
    let w = sin(e * 130.0 - t * 2.6 + sin(az * 29.0 + t * 0.7) * 2.2 + sin(az * 67.0 - t * 1.1)) * (0.6 + 0.4 * sin(az * 17.0 + t * 0.5));
    return 1.0 + 0.09 * w * k * min(light.heat.x / 5.0, 1.0);
}

// Лучи солнца в воде: по пути взгляда берётся свет с поверхности, снесённый вдоль солнца. Узор стоит в
// мире и медленно плывёт, поэтому лучи не едут за экраном. Вдали вода книзу темнее, кверху светлее.
fn sea(c: vec2<i32>, size: vec2<i32>, col: vec3<f32>) -> vec3<f32> {
    if (light.sea.w <= 0.0) {
        return col;
    }
    let ndc = (vec2<f32>(c) + 0.5) / vec2<f32>(size) * 2.0 - 1.0;
    let v = vec3<f32>(ndc.x * light.proj.x, -ndc.y * light.proj.y, -1.0);
    let long = length(v);
    let dir = v / long;
    let d = vec3<f32>(dot(dir, light.east.xyz), dot(dir, light.up.xyz), dot(dir, light.south.xyz));
    let len = min(NEAR / max(textureLoad(depth, c, 0), 1e-5) * long, 60.0);
    let far = smoothstep(4.0, 32.0, len);
    var out = col * mix(1.0, mix(0.70, 1.18, smoothstep(-0.55, 0.65, d.y)), far);
    if (light.sea.x <= 0.0) {
        return out;
    }
    let s = vec3<f32>(dot(light.sun.xyz, light.east.xyz), dot(light.sun.xyz, light.up.xyz), dot(light.sun.xyz, light.south.xyz));
    let slope = s.xz / max(s.y, 0.35);
    let t = light.sea.z;
    let reach = min(len, 24.0);
    var sum = 0.0;
    for (var i = 0; i < 10; i++) {
        let w = (f32(i) + 0.5) / 10.0 * reach;
        let h = light.sea.y - d.y * w;
        if (h <= 0.0) {
            break;
        }
        let q = light.eye.xz + d.xz * w + slope * h;
        let a = sin(q.x * 0.83 + t * 0.31 + sin(q.y * 0.47 - t * 0.17) * 1.7) * sin(q.y * 0.71 - t * 0.23 + sin(q.x * 0.39 + t * 0.13) * 1.5);
        sum += smoothstep(0.30, 0.95, a) * exp(-w * 0.05 - h * 0.07);
    }
    let beam = sum / 10.0 * reach / 24.0;
    return out + vec3<f32>(0.16, 0.74, 0.78) * beam * light.sea.x;
}

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let size = vec2<i32>(textureDimensions(screen));
    let p = vec2<i32>(in.position.xy);
    let top = coarsest(size.y);
    if (light.heat.z > 0.5) {
        // Руки: у их камеры своя глубина, пустые места — уже готовый мир, его не трогаем.
        let c = min((p / top) * top + vec2<i32>(top / 2), size - vec2<i32>(1, 1));
        let hand = textureLoad(depth, c, 0) > 0.0 || textureLoad(depth, p, 0) > 0.0;
        return textureLoad(screen, select(p, c, hand), 0);
    }
    // Голограмма (structures/holo.rs): своей глубины у неё нет, непрозрачность больше единицы — её метка.
    let raw = textureLoad(screen, p, 0);
    if (raw.a > 1.3) {
        return vec4<f32>(raw.rgb, 1.0);
    }
    for (var b = top; b >= 2; b--) {
        let c = min((p / b) * b + vec2<i32>(b / 2), size - vec2<i32>(1, 1));
        if (block(dist(c), top) == b) {
            let far = lit(heat(c, size), size);
            return vec4<f32>(sea(c, size, far.rgb * shimmer(c, size)), far.a);
        }
    }
    // Вдали блоков нет, но марево есть и там.
    let far = lit(heat(p, size), size);
    return vec4<f32>(sea(p, size, far.rgb * shimmer(p, size)), far.a);
}
