// Призрак блока (src/building/ghost.rs): бирюзовая заливка дизерингом, белые линии, ореол.
// Смешивания нет: каждый пиксель маленькой картинки либо закрашен, либо отброшен.

import bevy_pbr::render::mesh_functions;
import bevy_pbr::render::mesh_view_bindings::{globals, view};
import bevy_pbr::render::view_transformations::position_world_to_clip;

// rgb: цвет заливки (линейный), w: белизна линий
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> body: vec4<f32>;
// x: доля заливки, y: делений на грань 1 м, z: толщина ореола в пикселях, w: доля ореола
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<uniform> look: vec4<f32>;

struct GhostIn {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(5) edges: vec4<f32>,
}

struct GhostOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) edges: vec4<f32>,
    @location(2) @interpolate(flat) halo: f32,
}

fn bayer4(p: vec2<f32>) -> f32 {
    let x = u32(p.x) % 4u;
    let y = u32(p.y) % 4u;
    var m = array<f32, 16>(0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);
    return (m[y * 4u + x] + 0.5) / 16.0;
}

@vertex
fn vertex(v: GhostIn) -> GhostOut {
    let world_from_local = mesh_functions::get_world_from_local(v.instance_index);
    var p = (world_from_local * vec4<f32>(v.position, 1.0)).xyz;
    let halo = v.uv.x < -1.0;
    if (halo) {
        // Раздуть на столько метров, сколько занимают нужные пиксели на этом расстоянии.
        let depth = length(p - view.world_position.xyz);
        let pixel = 2.0 * depth / (view.clip_from_view[1][1] * view.viewport.w);
        p = p + v.normal * pixel * look.z;
    }
    // Рамка под прицелом отодвинута от каждой грани наружу: растянуть весь блок мало, у плиты
    // средняя плоскость осталась бы на месте и мерцала.
    if (look.y < 0.5 && !halo) {
        p = p + normalize(v.normal) * look.z;
    }
    var out: GhostOut;
    out.clip = position_world_to_clip(p);
    out.uv = v.uv;
    out.edges = v.edges;
    out.halo = select(0.0, 1.0, halo);
    return out;
}

@fragment
fn fragment(in: GhostOut) -> @location(0) vec4<f32> {
    let pulse = 1.0 + 0.08 * sin(globals.time * 6.2831853 * 1.2);
    let d = bayer4(in.clip.xy);
    // Производные нужны до любого отбрасывания.
    let px = max(fwidth(in.uv), vec2<f32>(1e-5));
    // Рамка под прицелом в креативе: прозрачные грани, рёбра чуть заметнее, ореола нет.
    if (look.y < 0.5) {
        if (in.halo > 0.5) {
            discard;
        }
        let a = in.uv / px;
        let b = (1.0 - in.uv) / px;
        let rib = (in.edges.x > 0.5 && a.x < 1.5) || (in.edges.y > 0.5 && b.x < 1.5) || (in.edges.z > 0.5 && a.y < 1.5) || (in.edges.w > 0.5 && b.y < 1.5);
        return vec4<f32>(body.rgb, select(look.x, look.w, rib));
    }
    if (in.halo > 0.5) {
        if (d >= look.w * pulse) {
            discard;
        }
        return vec4<f32>(mix(body.rgb, vec3<f32>(1.0), 0.15) * body.w, 1.0);
    }
    // Край формы: две точки экрана. Сетка: одна, на гранях под острым углом гаснет, чтобы не рябила.
    let lo = in.uv / px;
    let hi = (1.0 - in.uv) / px;
    let edge = (in.edges.x > 0.5 && lo.x < 2.0) || (in.edges.y > 0.5 && hi.x < 2.0)
        || (in.edges.z > 0.5 && lo.y < 2.0) || (in.edges.w > 0.5 && hi.y < 2.0);
    if (edge) {
        return vec4<f32>(min(mix(body.rgb, vec3<f32>(1.0), body.w) * pulse, vec3<f32>(1.0)), 1.0);
    }
    // Квадрат грани — полметра.
    let n = look.y * 0.5;
    let cell = fract(in.uv * n);
    let cpx = px * n;
    let grid = (cpx.x < 0.3 && cell.x < cpx.x) || (cpx.y < 0.3 && cell.y < cpx.y);
    if (grid) {
        return vec4<f32>(mix(body.rgb, vec3<f32>(1.0), 0.55 * body.w) * min(pulse, 1.0), 1.0);
    }
    if (d >= look.x) {
        discard;
    }
    // Свечение: ближе к линиям светлее.
    let m = min(min(cell.x, 1.0 - cell.x), min(cell.y, 1.0 - cell.y));
    let glow = select(0.0, 0.3, m < 0.14);
    return vec4<f32>(min(mix(body.rgb, vec3<f32>(1.0), glow) * pulse, vec3<f32>(1.0)), 1.0);
}
