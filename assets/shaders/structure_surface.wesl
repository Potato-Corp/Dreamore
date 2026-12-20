// Постройки мира: свет StandardMaterial, поверх цвета вершин — пиксельный узор материала.
// Вид материала в альфе цвета вершины (geo::classify): 1 дерево, 2 ткань, 3 металл, 4 камень, 5 верёвка,
// 6 крашеное, 7 листва, 8 плитка, 9 кора бревна избы, 10 тёсаный камень избы, 11 солома стога (только явно через Geo::kind).
// uv — метры по поверхности, u вдоль волокон. Тексели 16 на метр, как у остальной игры.

import bevy_pbr::render::pbr_fragment::pbr_input_from_standard_material;
import bevy_pbr::render::pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing};
import bevy_pbr::render::forward_io::{VertexOutput, FragmentOutput};
import bevy_pbr::render::mesh_view_bindings::fog;

// Металл (Prerelease 4.3, §4): шлифованный металл блестит и отражает небо, ржавчина матовая.
// Карты отражений в игре нет, поэтому небо для отражения — по цвету тумана (днём это цвет
// горизонта, в шахте он чёрный — отражение само гаснет), к зениту чуть синее, внизу тёмная земля.
// Шероховатость размывает отражение: граница горизонта шире, цвет ближе к среднему, у
// неметаллов отражение почти пропадает. Блик солнца считает сам StandardMaterial.
fn sky_env(r: vec3<f32>, blur: f32) -> vec3<f32> {
    var hor = fog.base_color.rgb;
    if (fog.mode == 0u) {
        hor = vec3<f32>(0.55, 0.6, 0.68);
    }
    let top = hor * vec3<f32>(0.62, 0.78, 1.05);
    let ground = hor * 0.28;
    let w = 0.04 + 0.9 * blur;
    let up = smoothstep(-w, w, r.y);
    let sky = mix(hor, top, clamp(r.y, 0.0, 1.0) * (1.0 - blur));
    return mix(ground, sky, up);
}

fn sheen(n: vec3<f32>, v: vec3<f32>, base: vec3<f32>, metallic: f32, rough: f32) -> vec3<f32> {
    let r = reflect(-v, n);
    let blur = rough * rough;
    let env = mix(sky_env(r, blur), sky_env(n, 1.0), blur * 0.7);
    let f0 = mix(vec3<f32>(0.04), base, metallic);
    let nv = clamp(dot(n, v), 0.0, 1.0);
    let f = f0 + (max(vec3<f32>(1.0 - rough), f0) - f0) * pow(1.0 - nv, 5.0);
    let gloss = (1.0 - rough) * (1.0 - rough);
    return env * f * (metallic * mix(0.45, 1.0, gloss) + (1.0 - metallic) * gloss * 0.6);
}

// Металл: шлифовка блестит, ржавые пятна (тот же шум, что в `metal`) матовые.
fn metal_props(t: vec2<f32>, uv: vec2<f32>) -> vec2<f32> {
    let rust = vnoise(uv * 3.1) * 0.7 + vnoise(uv * 9.0 + 3.0) * 0.3;
    if (rust > 0.62) {
        return vec2<f32>(0.1, 0.92);
    }
    let polish = hash(vec2<f32>(t.y, floor(t.x / 4.0)));
    return vec2<f32>(0.75, 0.3 + 0.2 * polish);
}

// x: 0..1 — в ходах шахты свет режется на ступени с дизерингом Байера (как у камня шахты).
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> mine: vec4<f32>;

// Порог Байера 4x4 в (0, 1) для пикселя маленькой картинки.
fn bayer4(p: vec2<f32>) -> f32 {
    let x = u32(p.x) % 4u;
    let y = u32(p.y) % 4u;
    var m = array<f32, 16>(0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);
    return (m[y * 4u + x] + 0.5) / 16.0;
}

fn hash(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2<f32>(0.1031, 0.1030));
    let r = q + dot(q, q.yx + 33.33);
    return fract((r.x + r.y) * r.x);
}

// Плавный шум по клеткам (для пятен).
fn vnoise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash(i), hash(i + vec2<f32>(1.0, 0.0)), u.x), mix(hash(i + vec2<f32>(0.0, 1.0)), hash(i + vec2<f32>(1.0, 1.0)), u.x), u.y);
}

// Три ступени яркости, как у пиксельных текстур игры.
fn tone(v: f32, a: f32, b: f32) -> f32 {
    if (v < 0.33) { return a; }
    if (v < 0.8) { return 1.0; }
    return b;
}

fn wood(t: vec2<f32>) -> vec3<f32> {
    // Волокна: длинные штрихи вдоль u (6 текселей), поперёк — по одному.
    let row = t.y;
    let seg = floor((t.x + hash(vec2<f32>(row, 7.0)) * 6.0) / 6.0);
    var k = tone(hash(vec2<f32>(row, seg)), 0.74, 1.14);
    // Годовые полосы: волной поперёк доски.
    let ring = fract((row + 2.5 * sin(t.x * 0.21 + row * 0.13)) / 5.0);
    if (ring < 0.22) { k = k * 0.8; }
    // Редкий сучок.
    let cell = floor(t / vec2<f32>(14.0, 6.0));
    let h = hash(cell + 11.0);
    if (h > 0.82) {
        let c = (cell + vec2<f32>(0.3 + 0.4 * hash(cell + 3.0), 0.5)) * vec2<f32>(14.0, 6.0);
        let d = length((t + 0.5 - c) / vec2<f32>(1.6, 1.0));
        if (d < 1.0) { k = 0.62; } else if (d < 1.8) { k = k * 0.85; }
    }
    return vec3<f32>(k);
}

fn cloth(t: vec2<f32>, uv: vec2<f32>) -> vec3<f32> {
    // Полотняное плетение 2x2 и выцветшие пятна.
    let w = (i32(t.x) + i32(t.y)) & 1;
    var k = select(1.0, 0.86, w == 1);
    if (hash(t) > 0.93) { k = k * 0.9; }
    let stain = vnoise(uv * 2.3 + 5.0);
    if (stain > 0.66) { k = k * 0.8; }
    // Шов по краям полотнищ.
    if (fract(t.y / 24.0) < 0.045) { k = k * 0.82; }
    return vec3<f32>(k);
}

fn metal(t: vec2<f32>, uv: vec2<f32>, base: vec3<f32>) -> vec3<f32> {
    // Шлифовка вдоль u, ржавые пятна шумом.
    var k = tone(hash(vec2<f32>(t.y, floor(t.x / 4.0))), 0.84, 1.1);
    let rust = vnoise(uv * 3.1) * 0.7 + vnoise(uv * 9.0 + 3.0) * 0.3;
    let rust_col = vec3<f32>(0.42, 0.18, 0.07) / max(base, vec3<f32>(0.05));
    if (rust > 0.62) {
        let r = select(0.55, 0.8, hash(t + 1.7) > 0.5);
        return mix(vec3<f32>(k), rust_col * k, r);
    }
    if (hash(t + 9.0) > 0.96) { k = k * 0.8; }
    return vec3<f32>(k);
}

fn painted(t: vec2<f32>) -> vec3<f32> {
    // Крашеная обшивка (Velora): ровный цвет, редкие светлые и тёмные пиксели, без ржавчины.
    var k = tone(hash(vec2<f32>(floor(t.x / 8.0), floor(t.y / 8.0))), 0.96, 1.03);
    let h = hash(t + 5.0);
    if (h > 0.985) { k = k * 0.9; } else if (h < 0.015) { k = k * 1.06; }
    return vec3<f32>(k);
}

fn stone(t: vec2<f32>, uv: vec2<f32>) -> vec3<f32> {
    // Неровные пятна (шум по текселям), без сетки квадратов: камень, а не плитка.
    let q = (t + 0.5) / 16.0;
    let n = vnoise(q * 2.2) * 0.55 + vnoise(q * 6.5 + 7.0) * 0.3 + hash(t) * 0.15;
    var k = 1.0;
    if (n < 0.36) { k = 0.8; } else if (n > 0.66) { k = 1.1; }
    if (hash(t + 4.0) > 0.97) { k = 0.72; }
    return vec3<f32>(k);
}

fn rope(t: vec2<f32>) -> vec3<f32> {
    // Свивка: косые полосы.
    let s = fract((t.x + t.y) / 3.0);
    return vec3<f32>(select(1.0, 0.8, s < 0.34));
}

fn leaves(t: vec2<f32>) -> vec3<f32> {
    // Листва: листики-клетки 3x3 разной яркости, тёмные просветы, светлые кончики.
    let c = floor(t / 3.0);
    let h = hash(c + 2.0);
    let l = t - c * 3.0;
    var k = tone(h, 0.7, 1.2);
    if (l.x == 2.0 && l.y == 0.0) { k = k * 0.72; }
    if (l.x == 0.0 && l.y == 2.0 && h > 0.6) { k = 1.3; }
    if (hash(t + 13.0) > 0.9) { k = 0.55; }
    return vec3<f32>(k);
}

fn tiles(t: vec2<f32>) -> vec3<f32> {
    // Плитка 1×1 м (16 текселей): тёмные швы, у каждой плитки свой тон, редкие крапинки.
    let m = t - floor(t / 16.0) * 16.0;
    if (m.x < 0.5 || m.y < 0.5) {
        return vec3<f32>(0.72);
    }
    var k = tone(hash(floor(t / 16.0) + 3.3), 0.95, 1.04);
    let h = hash(t + 2.0);
    if (h > 0.97) { k = k * 0.9; } else if (h < 0.02) { k = k * 1.05; }
    return vec3<f32>(k);
}

// Кора бревна избы (вид 9): u — вдоль бревна, v — по кругу. Полосы коры вдоль бревна
// разной ширины и тона, между ними тёмные трещины, редкие поперечные разрывы и сучки.
fn bark(t: vec2<f32>) -> vec3<f32> {
    let seg = floor(t.x / 9.0);
    let row = t.y + floor(hash(vec2<f32>(seg, 3.0)) * 3.0);
    let strip = floor(row / 3.0);
    var k = 0.9 + 0.2 * hash(vec2<f32>(strip, seg + 0.5));
    let m = row - strip * 3.0;
    if (m < 0.5) { k = 0.62; }
    if (m > 1.5 && hash(vec2<f32>(strip, floor(t.x / 4.0))) > 0.7) { k = k * 0.86; }
    if (hash(vec2<f32>(floor(t.x / 2.0), row)) > 0.95) { k = 0.68; }
    let cell = floor(t / vec2<f32>(20.0, 7.0));
    if (hash(cell + 21.0) > 0.85) {
        let c = (cell + vec2<f32>(0.5, 0.5)) * vec2<f32>(20.0, 7.0);
        let d = length((t + 0.5 - c) / vec2<f32>(1.8, 1.2));
        if (d < 1.0) { k = 0.55; } else if (d < 1.9) { k = 0.8; }
    }
    return vec3<f32>(k);
}

// Тёсаный камень избы (вид 10): ровные косые следы тёски, мягкие пятна, крапины, без сетки.
fn hewn(t: vec2<f32>) -> vec3<f32> {
    let q = (t + 0.5) / 16.0;
    let n = vnoise(q * 3.0) * 0.6 + hash(t) * 0.4;
    var k = 1.0;
    if (n < 0.3) { k = 0.88; } else if (n > 0.78) { k = 1.08; }
    if (fract((t.x - t.y) / 3.0) < 0.34) { k = k * 0.93; }
    let h = hash(t + 9.0);
    if (h > 0.975) { k = 0.75; } else if (h < 0.02) { k = 1.15; }
    return vec3<f32>(k);
}

// Солома (вид 11): u — по кругу стога (или вдоль соломинки), v — сверху вниз. Соломинки —
// столбики в один тексель со сдвигом, разной длины и тона, между ними тёмные щели;
// редкие косые соломинки поперёк, светлые блики на концах.
fn straw(t: vec2<f32>) -> vec3<f32> {
    let col = t.x;
    let len = 3.0 + floor(hash(vec2<f32>(col, 4.0)) * 5.0);
    let shift = floor(hash(vec2<f32>(col, 9.0)) * len);
    let seg = floor((t.y + shift) / len);
    var k = tone(hash(vec2<f32>(col, seg)), 0.78, 1.18);
    let m = t.y + shift - seg * len;
    if (m < 0.5) { k = k * 0.62; }
    if (m > len - 1.5 && hash(vec2<f32>(col, seg + 3.0)) > 0.6) { k = k * 1.12; }
    if (hash(vec2<f32>(col, 17.0)) > 0.82) { k = k * 0.8; }
    // Косые соломинки поверх.
    let d = floor((t.x + t.y * 0.5) / 1.0);
    let dseg = floor(t.y / 4.0);
    if (hash(vec2<f32>(d, dseg + 31.0)) > 0.93) { k = 1.2; }
    let q = (t + 0.5) / 16.0;
    k = k * (0.88 + 0.24 * vnoise(q * 3.0 + 11.0));
    return vec3<f32>(k);
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    var kind = 0;
    var uv = vec2<f32>(0.0);
    @if(VERTEX_COLORS) {
        kind = i32(round(in.color.a * 8.0));
    }
    @if(VERTEX_UVS_A) {
        uv = in.uv;
    }
    let t = floor(uv * 16.0);
    let base = pbr_input.material.base_color.rgb;
    var k = vec3<f32>(1.0);
    if (kind == 1) {
        k = wood(t);
    } else if (kind == 2) {
        k = cloth(t, uv);
    } else if (kind == 3) {
        k = metal(t, uv, base);
        let mr = metal_props(t, uv);
        pbr_input.material.metallic = mr.x;
        pbr_input.material.perceptual_roughness = mr.y;
    } else if (kind == 4) {
        k = stone(t, uv);
    } else if (kind == 5) {
        k = rope(t);
    } else if (kind == 6) {
        k = painted(t);
        // Краска и глазурь плитки — полуглянцевые, остальное матовое (0,9 материала).
        pbr_input.material.perceptual_roughness = 0.5;
    } else if (kind == 7) {
        k = leaves(t);
    } else if (kind == 8) {
        k = tiles(t);
        pbr_input.material.perceptual_roughness = 0.45;
    } else if (kind == 9) {
        k = bark(t);
    } else if (kind == 10) {
        k = hewn(t);
    } else if (kind == 11) {
        k = straw(t);
    }
    pbr_input.material.base_color = vec4<f32>(base * k, 1.0);
    var color = apply_pbr_lighting(pbr_input);
    let m = pbr_input.material;
    if (kind == 3 || kind == 6 || kind == 8) {
        let s = sheen(pbr_input.N, pbr_input.V, m.base_color.rgb, m.metallic, m.perceptual_roughness);
        color = vec4<f32>(color.rgb + s * pbr_input.diffuse_occlusion, color.a);
    }
    // Только на том, что само в ходах: камни на улице за порталом остаются без сетки.
    let deep = mine.x * clamp((dot(in.world_position.xz, mine.yz) - mine.w) / 4.0, 0.0, 1.0);
    if (deep > 0.0) {
        // Яркость ступенями (корень — ровнее по глазу), между ступенями — сетка Байера.
        let peak = max(color.r, max(color.g, color.b));
        if (peak > 1e-4) {
            let steps = 5.0;
            let q = floor(sqrt(peak) * steps + bayer4(in.position.xy)) / steps;
            let banded = color.rgb * (q * q / peak);
            color = vec4<f32>(mix(color.rgb, banded, deep), color.a);
        }
    }
    color = main_pass_post_lighting_processing(pbr_input, color);
    color.a = 1.0;
    var out: FragmentOutput;
    out.color = color;
    return out;
}
