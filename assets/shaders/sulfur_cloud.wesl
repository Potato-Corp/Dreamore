// Серное облако из ведра (src/bucket.rs): полупрозрачные клубы газа. Прозрачность и свет идут
// ступенями с дизерингом Байера, чтобы дым оставался пиксельным, а не мыльным.

import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_view_bindings::{globals, view};

// x: сколько газа осталось (0..1), y: свой сдвиг узора
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> look: vec4<f32>;

fn bayer4(p: vec2<f32>) -> f32 {
    let x = u32(p.x) % 4u;
    let y = u32(p.y) % 4u;
    var m = array<f32, 16>(0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);
    return (m[y * 4u + x] + 0.5) / 16.0;
}

fn hash3(p: vec3<f32>) -> f32 {
    let q = fract(p * vec3<f32>(0.1031, 0.1030, 0.0973));
    let r = q + dot(q, q.yzx + 33.33);
    return fract((r.x + r.y) * r.z);
}

fn noise3(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = mix(mix(hash3(i), hash3(i + vec3(1.0, 0.0, 0.0)), u.x), mix(hash3(i + vec3(0.0, 1.0, 0.0)), hash3(i + vec3(1.0, 1.0, 0.0)), u.x), u.y);
    let b = mix(mix(hash3(i + vec3(0.0, 0.0, 1.0)), hash3(i + vec3(1.0, 0.0, 1.0)), u.x), mix(hash3(i + vec3(0.0, 1.0, 1.0)), hash3(i + vec3(1.0, 1.0, 1.0)), u.x), u.y);
    return mix(a, b, u.z);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let t = globals.time;
    let w = in.world_position.xyz;
    let n = normalize(in.world_normal);
    let facing = abs(dot(n, normalize(view.world_position.xyz - w)));
    // Газ медленно всплывает сквозь клубы.
    let q = w * 2.6 + vec3<f32>(look.y, -t * 0.5, t * 0.12);
    let curl = noise3(q) * 0.65 + noise3(q * 2.2 + 5.0) * 0.35;
    let d = bayer4(in.position.xy);
    // К краю клуб тает, шум рвёт его на волокна; четыре ступени прозрачности с дизерингом.
    let body = smoothstep(0.12, 0.95, facing + (curl - 0.5) * 0.7);
    let wisps = smoothstep(0.28, 0.62, curl);
    let a = body * mix(0.25, 1.0, wisps) * look.x * 0.46;
    let alpha = floor(a * 12.0 + d) / 12.0;
    if (alpha <= 0.0) {
        discard;
    }
    let lit = clamp(0.52 + 0.26 * n.y + (curl - 0.5) * 1.1, 0.0, 0.999);
    let k = floor(clamp(lit * 4.0 + (d - 0.5) * 0.9, 0.0, 3.99));
    var c = vec3<f32>(0.200, 0.270, 0.035);
    if (k > 2.5) {
        c = vec3<f32>(0.860, 0.900, 0.420);
    } else if (k > 1.5) {
        c = vec3<f32>(0.620, 0.720, 0.160);
    } else if (k > 0.5) {
        c = vec3<f32>(0.380, 0.480, 0.070);
    }
    return vec4<f32>(c, alpha);
}
