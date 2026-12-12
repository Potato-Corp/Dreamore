// Пиксели крупнее вблизи (src/pixel_near.rs): блоки 2×2, 3×3, 4×4 там, где поверхность близко.
// Блок выбирается по глубине его центра, поэтому поверхность делится на ровную сетку квадратов,
// а край близкого предмета ложится ступенькой пиксель-арта.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

@group(0) @binding(0) var screen: texture_2d<f32>;
@group(0) @binding(1) var depth: texture_depth_2d;

// Ближняя плоскость камеры мира (PerspectiveProjection по умолчанию), глубина обратная.
const NEAR: f32 = 0.1;
// Ближе стольких метров — блок 2×2, 3×3, 4×4. Правки 2026-12-12c: сильнее на средней дальности
// (было 2,4 / 1,4 / 0,8 м — в паре метров от предмета он выглядел «буквально круглым»).
const D2: f32 = 7.0;
const D3: f32 = 3.6;
const D4: f32 = 1.7;

fn dist(p: vec2<i32>) -> f32 {
    let d = textureLoad(depth, p, 0);
    if (d <= 0.0) {
        return 1e6;
    }
    return NEAR / d;
}

fn block(d: f32) -> i32 {
    if (d < D4) {
        return 4;
    }
    if (d < D3) {
        return 3;
    }
    if (d < D2) {
        return 2;
    }
    return 1;
}

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let size = vec2<i32>(textureDimensions(screen));
    let p = vec2<i32>(in.position.xy);
    for (var b = 4; b >= 2; b--) {
        let c = min((p / b) * b + vec2<i32>(b / 2), size - vec2<i32>(1, 1));
        if (block(dist(c)) >= b) {
            return textureLoad(screen, c, 0);
        }
    }
    return textureLoad(screen, p, 0);
}
