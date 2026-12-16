// Луч над местом смерти (death_system.rs): из пола в небо, стены его закрывают; без тумана, медленно пульсирует.

import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_view_bindings::globals;

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> tint: vec4<f32>;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    // Период 3 с, ±15%.
    let pulse = 0.35 * (1.0 + 0.15 * sin(globals.time * 6.28318 / 3.0));
    // Верх тает. У метки /locate (tint.a < 1) луч идёт от земли вверх: ярче у основания,
    // плавно гаснет к верху.
    var fall = smoothstep(0.0, 0.25, in.uv.y);
    if (tint.a < 0.99) {
        fall = in.uv.y * in.uv.y;
    }
    return vec4<f32>(tint.rgb, pulse * fall);
}
