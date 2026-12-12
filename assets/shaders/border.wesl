// Стена на краю мира: косые полосы бегут по ней, цвет переливается.
// Видна только вплотную к игроку: светится пятном вокруг него и гаснет уже через несколько метров.

import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_view_bindings::{view, globals};

// rgb: основной цвет полос, a: общая яркость
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> wall: vec4<f32>;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let p = in.world_position.xyz;
    let t = globals.time;
    // Одна из координат на стене постоянна, сумма даёт путь вдоль стены.
    let along = p.x + p.z;
    // Клетки по 25 см: полосы со ступеньками, в пиксельном стиле игры.
    let q = floor(vec2<f32>(along, p.y) * 4.0) / 4.0;
    let s = fract((q.x + q.y) / 2.5 - t * 0.4);
    let stripe = smoothstep(0.0, 0.1, s) * (1.0 - smoothstep(0.35, 0.45, s));

    let eye = view.world_position;
    let d = length(vec2<f32>(distance(eye.xz, p.xz), (eye.y - p.y) * 0.6));
    // Видна только вплотную: проступает с 7 м и ярко горит у самой стены.
    let near = 1.0 - smoothstep(1.0, 7.0, d);

    let shift = 0.5 + 0.5 * sin(t * 0.7 + q.y * 0.09 - q.x * 0.04);
    let color = mix(wall.rgb, vec3<f32>(0.55, 0.95, 1.0), shift);
    let a = (0.25 + 0.65 * stripe) * near * near * wall.a;
    return vec4<f32>(color, a);
}
