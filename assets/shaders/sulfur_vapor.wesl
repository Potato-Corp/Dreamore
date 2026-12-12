// Серный пар (src/camp/sulfur.rs): ручьи и озёра — не картинка, а густой светящийся газ,
// который стелется по полу и стекает с обрывов. Меш — несколько вложенных «оболочек» над руслом,
// в каждой точке плотность пара из бегущего по течению шума. Смешивания нет: пиксель либо
// закрашен, либо отброшен по Байеру, поэтому пар клубится рваными пиксельными краями.
//
// uv.x: для ручья — метры от истока; для озера отрицательное, -(1 + доля радиуса).
// uv.y: номер оболочки * 2 + доля поперёк русла (0..1).

import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_view_bindings::globals;

// rgb: цвет ядра (линейный), w: скорость течения, м/с
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> core: vec4<f32>;
// rgb: цвет краёв пара, w: сколько всего оболочек
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<uniform> rim: vec4<f32>;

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

fn fbm(p: vec3<f32>) -> f32 {
    return noise3(p) * 0.65 + noise3(p * 2.1 + 7.3) * 0.35;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let t = globals.time;
    let shell = floor(in.uv.y * 0.5);
    let across = clamp(in.uv.y - shell * 2.0, 0.0, 1.0);
    let k = shell / max(rim.w - 1.0, 1.0);
    let w = in.world_position.xyz;

    var n: f32;
    var profile: f32;
    if (in.uv.x >= 0.0) {
        // Ручей: клубы бегут вниз по течению, поверху медленнее, чем у дна.
        let s = in.uv.x;
        let q = vec3<f32>(s * 1.3 - t * core.w * (1.0 - 0.35 * k), across * 2.6 + shell * 1.7, w.y * 0.6 + t * 0.25);
        n = fbm(q);
        profile = pow(sin(across * 3.14159), 0.6);
    } else {
        // Озеро: пар медленно ворочается на месте.
        let r = -in.uv.x - 1.0;
        let q = vec3<f32>(w.x * 0.9 + sin(t * 0.3) * 0.6, w.z * 0.9 - t * 0.18, shell * 1.3 + t * 0.2);
        n = fbm(q);
        profile = clamp((1.0 - r) * 3.0, 0.0, 1.0);
    }

    // Внутренние оболочки плотные, наружные рваные и редкие.
    let clump = smoothstep(0.25, 0.85, n);
    let density = profile * (0.15 + 0.95 * clump) * (1.0 - 0.5 * k) - k * 0.22;
    if (density < bayer4(in.position.xy)) {
        discard;
    }
    // Ядро яркое и жёлтое, края пара зеленее и темнее, по пару ходят светлые волны.
    let pulse = 0.5 + 0.5 * sin(t * 1.4 + in.uv.x * 0.8 + w.x * 0.3);
    let c = mix(rim.rgb, core.rgb, clamp(density * 0.75 + (1.0 - k) * 0.15 + pulse * 0.12 - 0.1, 0.0, 1.0));
    return vec4<f32>(c, 1.0);
}
