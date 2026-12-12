// Стая птиц (qol/birds.rs): строй, покачивание и взмахи. Квадраты всегда лицом к камере.

import bevy_pbr::render::mesh_functions;
import bevy_pbr::render::mesh_view_bindings::{globals, view};
import bevy_pbr::render::view_transformations::position_world_to_clip;

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> color: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<uniform> flight: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<uniform> look: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var<uniform> haze: vec4<f32>;

struct BirdIn {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
    @location(2) uv: vec2<f32>,
}

struct BirdOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) frame: u32,
    @location(2) dist: f32,
}

fn rand(n: f32) -> f32 {
    return fract(sin(n * 12.9898 + flight.w * 3.17) * 437.585);
}

@vertex
fn vertex(v: BirdIn) -> BirdOut {
    let i = v.position.z;
    let r = rand(i + 1.0);
    let t = globals.time;
    let fwd = vec3<f32>(flight.x, 0.0, flight.y);
    let side = vec3<f32>(-flight.y, 0.0, flight.x);
    // Клин: пары по бокам от вожака. Волна: друг за другом.
    let row = floor((i + 1.0) * 0.5);
    let sgn = select(-1.0, 1.0, (u32(i) & 1u) == 1u);
    let wedge = vec2<f32>(row * 4.2, row * 4.0 * sgn);
    let wave = vec2<f32>(i * 5.0, sin(i * 1.3 + t * 0.4) * 3.0);
    let o = mix(wave, wedge, flight.z) + (vec2<f32>(r, rand(i + 9.0)) - 0.5) * 2.4;
    let bob = sin(t * (0.7 + r * 0.4) + r * 6.28) * 0.8 + rand(i + 5.0) * 1.6;
    let root = mesh_functions::get_world_from_local(v.instance_index)[3].xyz;
    let center = root - fwd * (o.x + sin(t * 0.5 + r * 9.0) * 0.7) + side * o.y + vec3<f32>(0.0, bob, 0.0);
    // Лишние птицы схлопываются в точку.
    let span = select(0.0, look.y * (0.88 + 0.24 * r), i < look.x - 0.5);
    let right = view.world_from_view[0].xyz;
    let up = view.world_from_view[1].xyz;
    let p = center + right * v.position.x * span + up * v.position.y * span * 6.0 / 11.0;
    var out: BirdOut;
    out.clip = position_world_to_clip(p);
    out.uv = v.uv;
    // Кадры: вверх, прямо, вниз, прямо.
    let k = u32(floor(fract(t * look.z * (0.9 + 0.2 * r) + r) * 4.0));
    out.frame = select(k, 1u, k == 3u);
    out.dist = length(view.world_position - center);
    return out;
}

// Три кадра по 6 строк, 11 клеток в строке.
fn cell(frame: u32, p: vec2<u32>) -> bool {
    var rows = array<u32, 18>(
        0x401u, 0x306u, 0x0D8u, 0x070u, 0x020u, 0x000u,
        0x000u, 0x38Eu, 0x6FBu, 0x070u, 0x000u, 0x000u,
        0x000u, 0x070u, 0x1FCu, 0x326u, 0x401u, 0x000u,
    );
    return ((rows[frame * 6u + p.y] >> (10u - p.x)) & 1u) == 1u;
}

@fragment
fn fragment(in: BirdOut) -> @location(0) vec4<f32> {
    let p = min(vec2<u32>(clamp(in.uv, vec2<f32>(0.0), vec2<f32>(1.0)) * vec2<f32>(11.0, 6.0)), vec2<u32>(10u, 5u));
    if (!cell(in.frame, p)) {
        discard;
    }
    // Появляются и тают дизером.
    let q = vec2<u32>(in.clip.xy) % vec2<u32>(2u);
    let threshold = (f32((q.x ^ q.y) * 2u + q.y) + 0.5) / 4.0;
    if (color.a < threshold) {
        discard;
    }
    let fog = clamp((in.dist - 50.0) / 160.0, 0.0, 0.5);
    // 0.9 — пиксельный фильтр не обводит (см. foliage.wesl).
    return vec4<f32>(mix(color.rgb, haze.rgb, fog), 0.9);
}
