// Пиксели крупнее вдали (src/pixel_near.rs): картинка рисуется вдвое чётче (internal_height 540),
// проход склеивает пиксели в блоки 2×2, 3×3, 4×4 тем сильнее, чем дальше поверхность.
// Блок выбирается по глубине его центра, поэтому поверхность делится на ровную сетку квадратов,
// а край далёкого предмета ложится ступенькой пиксель-арта. Блок 2×2 даёт прежний облик (270 строк).

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

@group(0) @binding(0) var screen: texture_2d<f32>;
@group(0) @binding(1) var depth: texture_depth_2d;

// Ближняя плоскость камеры мира (PerspectiveProjection по умолчанию), глубина обратная.
const NEAR: f32 = 0.1;
// Дальше стольких метров — блок 2×2, 3×3, 4×4; ближе D2 — родные мелкие пиксели.
const D2: f32 = 6.0;
const D3: f32 = 16.0;
const D4: f32 = 34.0;

fn dist(p: vec2<i32>) -> f32 {
    let d = textureLoad(depth, p, 0);
    if (d <= 0.0) {
        return D2;
    }
    return NEAR / d;
}

fn block(d: f32) -> i32 {
    if (d >= D4) {
        return 4;
    }
    if (d >= D3) {
        return 3;
    }
    if (d >= D2) {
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
        if (block(dist(c)) == b) {
            return textureLoad(screen, c, 0);
        }
    }
    return textureLoad(screen, p, 0);
}
