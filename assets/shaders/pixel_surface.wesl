// PixelMaterial (src/pixel_material.rs): пиксельная поверхность для низкого разрешения.
//
// Три слоя облика (промпт «Pixel-art 3D»):
//  B) узор привязан к сетке текселей В МИРЕ: `texel_density` текселей на метр, ближайший тексел,
//     без мипмапов и смешивания. Проекция — по главной оси нормали (трипланар с жёстким выбором),
//     поэтому мелкий кристалл и большая балка имеют одинаковую плотность пикселей.
//  C) свет: StandardMaterial считает освещённость (солнце с тенью, точечные лампы, ambient)
//     для белой поверхности, яркость режется на `light_bands` полос, граница полос — дизеринг
//     Байера 4x4 в пикселях маленькой картинки. Цвет НЕ умножается на свет, а берётся из
//     ступенчатой палитры: у каждого тона узора 4 ступени (тень … полный свет).
//  Туман тоже полосами с дизерингом.
// Мерцание при движении камеры получается само: сетка текселей мира и сетка пикселей экрана
// не совпадают, а сглаживания нет. Его НЕ убирать (F1 выключает снап для сравнения).

import bevy_pbr::render::pbr_fragment::pbr_input_from_standard_material;
import bevy_pbr::render::pbr_functions::apply_pbr_lighting;
import bevy_pbr::render::forward_io::{VertexOutput, FragmentOutput};
import bevy_pbr::render::mesh_view_bindings::{view, globals, lights};

struct Surface {
    // x: текселей на метр, y: полос света, z: сила дизеринга, w: флаги (1 снап, 2 полосы, 4 туман, 8 дизеринг)
    a: vec4<f32>,
    // x: узор (0 ровный, 1 дерево, 2 камень, 3 трава, 4 металл, 5 руда), y: частота узора, z: зерно,
    // w: ось волокон (0 x, 1 y, 2 z), у руды — вариант (0 крапинки, 1 гнёзда, 2 жила)
    b: vec4<f32>,
    // x: начало тумана, y: конец, z: множитель яркости света, w: число тонов узора (1..4)
    c: vec4<f32>,
    // rgb: цвет тумана (линейный)
    fog_color: vec4<f32>,
    // rgb: цвет светлой кромки (линейный), w: порог ребра (0 — без кромки)
    edge: vec4<f32>,
    // тон t, ступень k (0 тень … 3 свет): ramps[t * 4 + k], линейные цвета
    ramps: array<vec4<f32>, 16>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> s: Surface;

fn flag(bit: u32) -> bool {
    return (u32(s.a.w) & bit) != 0u;
}

// Порог Байера 4x4 в (0, 1) для пикселя маленькой картинки.
fn bayer4(p: vec2<f32>) -> f32 {
    let x = u32(p.x) % 4u;
    let y = u32(p.y) % 4u;
    var m = array<f32, 16>(0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);
    return (m[y * 4u + x] + 0.5) / 16.0;
}

fn hash3(p: vec3<f32>) -> f32 {
    var q = fract(p * vec3<f32>(0.1031, 0.1030, 0.0973));
    q = q + dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn hash2(p: vec2<f32>) -> f32 {
    return hash3(vec3<f32>(p, s.b.z));
}

// Гладкий шум по значениям; на входе уже привязанные к текселям координаты, поэтому
// на экране он всё равно ступенчатый.
fn vnoise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash2(i);
    let b = hash2(i + vec2<f32>(1.0, 0.0));
    let c = hash2(i + vec2<f32>(0.0, 1.0));
    let d = hash2(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

// Случайное число текселя. Со снапом (F1) — одно на клетку сетки мира, без снапа — гладкий
// шум по грани: так видно, что даёт именно привязка к сетке.
fn cell_rand(ps: vec3<f32>, dom: u32, salt: f32) -> f32 {
    let d = s.a.x;
    if (flag(1u)) {
        return hash3(floor(ps * d + 0.5) + salt);
    }
    var uv = ps.xy;
    if (dom == 0u) {
        uv = ps.yz;
    } else if (dom == 1u) {
        uv = ps.xz;
    }
    return vnoise(uv * d + salt);
}

fn axis_of(v: vec3<f32>, i: u32) -> f32 {
    if (i == 0u) { return v.x; }
    if (i == 1u) { return v.y; }
    return v.z;
}

// Дерево: волнистые полосы-горизонтали (как изолинии карты), вытянутые вдоль волокон.
// На торце — кольца. Возвращает тон: 0 самая тёмная полоса, 1 полоса, 2 светлая основа.
fn wood(ps: vec3<f32>, dom: u32) -> f32 {
    let g = u32(s.b.w);
    let freq = s.b.y;
    // Вторая ось на грани: не главная ось нормали и не ось волокон.
    var other = 3u - g - dom;
    if (dom == g) {
        other = (g + 1u) % 3u;
    }
    let along = axis_of(ps, g);
    let across = axis_of(ps, other);
    if (dom == g) {
        // Торец: кольца вокруг середины бруса (центр по сетке 0,5 м), чуть покривлённые шумом.
        let third = (g + 2u) % 3u;
        let c = vec2<f32>(across, axis_of(ps, third));
        let r = length(c - (floor(c * 2.0) + 0.5) * 0.5);
        let f = fract(r * freq * 4.0 + vnoise(c * 3.0) * 0.6);
        return select(2.0, 1.0, f < 0.4);
    }
    // Крупный масштаб узора 1,6 на метр, вдоль волокон в 6 раз реже: полосы вытянуты по брусу.
    var q = vec2<f32>(across * 1.6, along * 1.6 / 6.0);
    // Искривление координат шумом: полосы становятся волнистыми «горизонталями».
    q = q + vec2<f32>(vnoise(q * 0.7 + 3.1), vnoise(q * 0.7 + 17.7)) * 2.0;
    let v = vnoise(q) + 0.5 * vnoise(q * 2.1 + 9.0);
    // freq — сколько полос на единицу шума: ширина полосы около 3–5 текселей.
    let f = fract(v * freq);
    // Сучки: редкие тёмные пятна.
    let knot = vnoise(vec2<f32>(across, along) * 2.3 + 40.0);
    if (knot > 0.86) {
        return 0.0;
    }
    // Три близких тона: светлая основа, чуть темнее, ещё чуть темнее (просьба пользователя).
    if (f < 0.22) {
        return 0.0;
    }
    if (f < 0.45) {
        return 1.0;
    }
    return 2.0;
}

// Камень: тон по наклону грани (верх светлый, бока средние, низ тёмный) и редкие крапинки.
fn rock(ps: vec3<f32>, n: vec3<f32>, dom: u32) -> f32 {
    var t = 1.0;
    if (n.y > 0.55) {
        t = 2.0;
    } else if (n.y < -0.35) {
        t = 0.0;
    }
    let h = cell_rand(ps, dom, 0.0);
    if (h < 0.025) {
        t = max(t - 1.0, 0.0);
    } else if (h > 0.99) {
        t = min(t + 1.0, 2.0);
    }
    return t;
}

// Трава: свой оттенок у каждого текселя (3–4 зелёных), сверху светлые кучки травинок.
fn grass(ps: vec3<f32>, n: vec3<f32>, dom: u32) -> f32 {
    let h = cell_rand(ps, dom, 0.0);
    var t = 1.0;
    if (h < 0.28) {
        t = 0.0;
    } else if (h > 0.72) {
        t = 2.0;
    }
    if (n.y > 0.7) {
        let clump = vnoise(ps.xz * s.b.y);
        if (clump > 0.72 && cell_rand(ps, dom, 7.0) > 0.45) {
            t = 3.0;
        }
    }
    return t;
}

// Металл рельса: тёмные бока, светлый верх.
fn metal(n: vec3<f32>) -> f32 {
    if (n.y > 0.6) {
        return 1.0;
    }
    return 0.0;
}

// Рудоносный камень (как руда в майне): камень в 2 тона (верх светлее) и вкрапления минерала
// (тона 2 и 3) на клетках сетки текселей.
fn ore(ps: vec3<f32>, n: vec3<f32>, dom: u32) -> f32 {
    var t = select(0.0, 1.0, n.y > 0.3);
    var uv = ps.xy;
    if (dom == 0u) {
        uv = ps.yz;
    } else if (dom == 1u) {
        uv = ps.xz;
    }
    let v = u32(s.b.w + 0.5);
    let f = s.b.y;
    let h = cell_rand(ps, dom, 3.0);
    if (v == 0u) {
        // Крапинки: россыпь отдельных текселей, гуще в пятнах шума.
        if (vnoise(uv * f) > 0.45 && h < 0.3) {
            t = select(2.0, 3.0, h < 0.1);
        }
    } else if (v == 1u) {
        // Гнёзда: крупные пятна, середина светлее.
        let c = vnoise(uv * f + 5.0);
        if (c > 0.68) {
            t = select(2.0, 3.0, c > 0.8 || h < 0.12);
        }
    } else {
        // Жила: извилистая полоса.
        let w = vnoise(uv * f + vec2<f32>(vnoise(uv * 1.3) * 1.5));
        let d = abs(w - 0.5);
        if (d < 0.035) {
            t = 3.0;
        } else if (d < 0.075) {
            t = 2.0;
        }
    }
    if (t < 2.0 && h > 0.985) {
        t = 0.0;
    }
    return t;
}

// Координаты грани: x — вбок, y — вверх (на верхней грани — z).
fn face_uv(p: vec3<f32>, dom: u32) -> vec2<f32> {
    if (dom == 0u) { return vec2<f32>(p.z, p.y); }
    if (dom == 1u) { return vec2<f32>(p.x, p.z); }
    return vec2<f32>(p.x, p.y);
}

// Построечный камень: тёмная кромка клетки в один тексель, пятна, крапинки.
fn slab(ps: vec3<f32>, dom: u32) -> f32 {
    let uv = face_uv(ps, dom);
    let f = fract(uv);
    let e = 1.0 / s.a.x;
    if (f.x < e || f.y < e || f.x > 1.0 - e || f.y > 1.0 - e) {
        return 0.0;
    }
    let h = cell_rand(ps, dom, 2.0);
    if (vnoise(uv * 5.0) > 0.7 || h < 0.06) {
        return 1.0;
    }
    return select(2.0, 3.0, h > 0.9);
}

// Кирпич: 4 ряда на клетку, полклетки в длину, шов в один тексель, светлые верх и левый бок.
fn brick(ps: vec3<f32>, dom: u32) -> f32 {
    let uv = face_uv(ps, dom);
    let row = floor(uv.y * 4.0);
    let x = uv.x * 2.0 + select(0.0, 0.5, (i32(row) & 1) == 1);
    let f = vec2<f32>(fract(x), fract(uv.y * 4.0));
    let t = vec2<f32>(2.0, 4.0) / s.a.x;
    if (f.x < t.x || f.y < t.y) {
        return 0.0;
    }
    if (f.y > 1.0 - t.y || f.x < t.x * 2.0) {
        return 3.0;
    }
    let tone = hash2(vec2<f32>(floor(x), row));
    let h = cell_rand(ps, dom, 4.0);
    return select(2.0, 1.0, tone < 0.3 || h < 0.1);
}

// Бревно: вокруг оси кольца коры со сколами, на торце годовые кольца.
fn bark(ps: vec3<f32>, dom: u32) -> f32 {
    let g = u32(s.b.w);
    if (dom == g) {
        let c = abs(fract(face_uv(ps, dom)) - 0.5) * s.a.x;
        let r = floor(max(c.x, c.y));
        if (r >= s.a.x * 0.5 - 1.0) {
            return 0.0;
        }
        return select(3.0, 2.0, (i32(r) & 1) == 1);
    }
    let along = axis_of(ps, g);
    let across = axis_of(ps, 3u - g - dom);
    let shift = floor(hash2(vec2<f32>(floor(across * s.a.x * 0.25), 5.0)) * 2.0);
    let k = i32(floor(along * s.a.x) + shift) & 3;
    let h = cell_rand(ps, dom, 6.0);
    if (k == 0) {
        return 0.0;
    }
    if (h < 0.2) {
        return 1.0;
    }
    return 2.0;
}

// Бревно без коры: волокна вдоль оси отрезками, на торце кольца.
fn stripped(ps: vec3<f32>, dom: u32) -> f32 {
    let g = u32(s.b.w);
    if (dom == g) {
        return bark(ps, dom);
    }
    let along = axis_of(ps, g);
    let across = floor(axis_of(ps, 3u - g - dom) * s.a.x);
    let shift = hash2(vec2<f32>(across, 3.0)) * 5.0;
    let h = hash2(vec2<f32>(across, floor((along * s.a.x + shift) / 5.0)));
    if (h < 0.1) {
        return 0.0;
    }
    if (h < 0.34) {
        return 1.0;
    }
    return select(2.0, 3.0, h > 0.8);
}

// Доски: 4 ряда на клетку, щели в один тексель, торцы со сдвигом, вытянутые волокна.
fn planks(ps: vec3<f32>, dom: u32) -> f32 {
    let uv = face_uv(ps, dom);
    let row = floor(uv.y * 4.0);
    let x = uv.x + hash2(vec2<f32>(row, 9.0));
    let f = vec2<f32>(fract(x), fract(uv.y * 4.0));
    let t = vec2<f32>(1.0, 4.0) / s.a.x;
    if (f.x < t.x || f.y < t.y) {
        return 0.0;
    }
    let grain = hash2(vec2<f32>(floor(uv.x * s.a.x * 0.25) + row * 3.0, floor(uv.y * s.a.x)));
    if (grain < 0.25) {
        return 1.0;
    }
    return select(2.0, 3.0, f.y > 1.0 - t.y);
}

// Солома крыши: ряды по четыре на клетку, под каждым тень в тексель, стебли разной яркости.
fn thatch(ps: vec3<f32>, dom: u32) -> f32 {
    let uv = face_uv(ps, dom);
    let col = floor(uv.x * s.a.x);
    let r = uv.y * 4.0 + hash2(vec2<f32>(floor(col / 2.0), 7.0)) * 0.3;
    if (fract(r) < 4.0 / s.a.x) {
        return 0.0;
    }
    let h = hash2(vec2<f32>(col, floor(r)));
    if (h < 0.28) {
        return 1.0;
    }
    return select(2.0, 3.0, h > 0.82);
}

// Черепица: 4 ряда и 4 чешуйки на клетку, ряды со сдвигом, низ чешуйки скруглён и светлый, под ним тень.
// На скате ряды идут по высоте, какая бы ось ни была главной.
fn shingle(ps: vec3<f32>, n: vec3<f32>) -> f32 {
    let an = abs(n);
    var uv = vec2<f32>(select(ps.x, ps.z, an.x > an.z), ps.y);
    if (an.y > 0.95) {
        uv = ps.xz;
    } else if (flag(1u)) {
        uv.y = (floor(uv.y * s.a.x) + 0.5) / s.a.x;
    }
    let row = floor(uv.y * 4.0);
    let x = uv.x * 4.0 + select(0.0, 0.5, (i32(row) & 1) == 1);
    let f = vec2<f32>(fract(x), fract(uv.y * 4.0));
    let t = 4.0 / s.a.x;
    // Нижний край: дуга, выше по краям чешуйки.
    let c = (f.x - 0.5) * 2.0;
    let low = c * c * 0.35;
    if (f.y < low || f.x < t * 0.5) {
        return 0.0;
    }
    if (f.y < low + t) {
        return 3.0;
    }
    return select(2.0, 1.0, hash2(vec2<f32>(floor(x), row)) < 0.35);
}

// Узор на площадке (building::blocks::gem_figure): 1 ромбы, 2 звезда, 3 ёлочка, 4 кольца, 5 треугольник.
fn gem_figure(v: u32, t: vec2<i32>, h: f32) -> f32 {
    let p = select(t - 8, 7 - t, t < vec2<i32>(8));
    if (v == 1u) {
        var d = array<f32, 15>(3.0, 3.0, 2.0, 1.0, 1.0, 3.0, 0.0, 1.0, 1.0, 2.0, 2.0, 2.0, 2.0, 2.0, 2.0);
        return d[clamp(p.x + p.y, 0, 14)];
    }
    if (v == 2u) {
        if ((p.x == 0 && p.y < 6) || (p.y == 0 && p.x < 6) || (p.x == p.y && p.x < 4)) {
            return 3.0;
        }
        return select(select(1.0, 3.0, h > 0.92), 2.0, p.x + p.y < 4);
    }
    if (v == 3u) {
        return 3.0 - f32((t.y + p.x) % 4);
    }
    if (v == 4u) {
        let r = length(vec2<f32>(t) - vec2<f32>(6.5, 8.5));
        if (r < 1.6) {
            return 3.0;
        }
        return select(1.0, 2.0, i32(r) % 3 == 0);
    }
    let half = (12 - t.y) / 2;
    if (t.y < 3 || t.y > 12 || p.x > half) {
        return 1.0;
    }
    return select(2.0, 3.0, p.x == half || t.y == 3);
}

// Меторий: крупные глыбы разного тона, трещины между ними, редкие искры (тон 3, мерцают — `twinkle`).
fn meteor(ps: vec3<f32>, dom: u32) -> f32 {
    let uv = face_uv(ps, dom);
    let w = vnoise(uv * 1.7 + vec2<f32>(vnoise(uv * 2.3) * 1.2, 3.0));
    let h = cell_rand(ps, dom, 5.0);
    if (abs(w - 0.5) < 0.03) {
        return select(0.0, 3.0, h > 0.8);
    }
    if (h > 0.985) {
        return 3.0;
    }
    return select(1.0, 2.0, vnoise(uv * 4.1 + 9.0) + (h - 0.5) * 0.3 > 0.55);
}

// Полированный минерал: тёмный шов, четыре скошенные грани, плоская площадка. Косые полосы света
// на площадке сдвигаются вместе со взглядом — камень играет, когда идёшь мимо.
fn gem(ps: vec3<f32>, n: vec3<f32>, dom: u32, count: f32) -> f32 {
    let uv = face_uv(ps, dom) * count;
    let f = fract(uv);
    let e = count / s.a.x;
    let m = min(f, 1.0 - f);
    if (min(m.x, m.y) < e) {
        return 0.0;
    }
    let side = hash2(floor(uv) + f32(dom) * 7.0);
    let figure = select(0u, u32(s.b.w + 0.5), count < 1.5);
    if (min(m.x, m.y) < select(0.25, 0.125, figure > 0u)) {
        if (m.y <= m.x) {
            return select(1.0, 2.0, f.y > 0.5);
        }
        return select(1.0, 2.0, f.x < 0.5 && side > 0.3);
    }
    let v = normalize(view.world_position - ps / s.b.y);
    let look = dot(v, vec3<f32>(1.7, 1.1, 2.3)) + side;
    let k = fract((f.x + f.y) * 0.5 + look);
    if (k < 0.06 || (k > 0.12 && k < 0.15)) {
        return 3.0;
    }
    if (figure > 0u) {
        return gem_figure(figure, vec2<i32>(floor(f * 16.0)), cell_rand(ps, dom, 2.0));
    }
    return select(1.0, 2.0, k > 0.62);
}

// Мерцание искры метория: у каждого текселя свой период и сдвиг, 0 — погасла, 1 — горит.
fn twinkle(ps: vec3<f32>, dom: u32) -> f32 {
    let h = cell_rand(ps, dom, 21.0);
    let w = 0.5 + 0.5 * sin(globals.time * (0.7 + 1.6 * h) + h * 43.0);
    return smoothstep(0.25, 0.9, w);
}

// Что отражает полированный камень: небо с плывущими облаками, светлая полоса горизонта, тёмная земля.
fn mirror(r: vec3<f32>) -> vec3<f32> {
    if (r.y < 0.0) {
        return mix(vec3<f32>(0.62, 0.66, 0.70), vec3<f32>(0.10, 0.10, 0.13), clamp(-r.y * 4.0, 0.0, 1.0));
    }
    var sky = mix(vec3<f32>(0.80, 0.92, 1.0), vec3<f32>(0.22, 0.46, 0.92), pow(clamp(r.y, 0.0, 1.0), 0.55));
    let q = r.xz / (r.y + 0.25) * 1.6 + vec2<f32>(globals.time * 0.015, 0.0);
    let c = vnoise(q) * 0.65 + vnoise(q * 2.3 + 4.0) * 0.35;
    return mix(sky, vec3<f32>(1.0), smoothstep(0.52, 0.68, c) * clamp(r.y * 5.0, 0.0, 1.0));
}

// Полированный минерал как стекло: узор лежит в глубине камня и сдвигается от взгляда, грани наклонены
// каждая по-своему, поверх — отражение неба по Френелю, блик солнца и косые отсветы.
// `level` — освещённость 0..1, `pos` — ступень палитры.
fn polished(ps: vec3<f32>, n: vec3<f32>, dom: u32, count: f32, level: f32, pos: f32) -> vec3<f32> {
    var ax = vec3<f32>(1.0, 0.0, 0.0);
    var ay = vec3<f32>(0.0, 1.0, 0.0);
    if (dom == 0u) {
        ax = vec3<f32>(0.0, 0.0, 1.0);
    } else if (dom == 1u) {
        ay = vec3<f32>(0.0, 0.0, 1.0);
    }
    let uv = face_uv(ps, dom) * count;
    let f = fract(uv);
    let m = min(f, 1.0 - f);
    let figure = select(0u, u32(s.b.w + 0.5), count < 1.5);
    let v = normalize(view.world_position - ps / s.b.y);
    let bevel = min(m.x, m.y) < select(0.25, 0.125, figure > 0u);
    var nn = n;
    var tone = 1.0;
    if (bevel) {
        if (m.x < m.y) {
            nn = normalize(n + ax * select(-0.55, 0.55, f.x > 0.5));
        } else {
            nn = normalize(n + ay * select(-0.55, 0.55, f.y > 0.5));
        }
        tone = select(1.0, 2.0, nn.y > 0.2);
    } else {
        // Взгляд уходит вглубь: узор сидит под поверхностью.
        let d = -v;
        let deep = 0.16 / max(abs(dot(v, n)), 0.35);
        let g = clamp(f + vec2<f32>(dot(d, ax), dot(d, ay)) * deep, vec2<f32>(0.0), vec2<f32>(0.999));
        if (figure > 0u) {
            tone = min(gem_figure(figure, vec2<i32>(floor(g * 16.0)), 0.0), 2.6);
        } else {
            // Внутренние плоскости: светлые и тёмные сколы.
            let k = floor(g.x * 3.0 + g.y * 2.0) + floor(g.x * 2.0 - g.y * 3.0) * 3.0;
            tone = select(1.0, 2.0, hash2(vec2<f32>(k, floor(uv.x) + floor(uv.y) * 5.0)) > 0.6);
        }
        // Поверхность чуть неровная: отражение плывёт, а не стоит плоской заливкой.
        nn = normalize(n + ax * (vnoise(uv * 2.0) - 0.5) * 0.10 + ay * (vnoise(uv * 2.0 + 7.0) - 0.5) * 0.10);
    }
    let e = count / s.a.x;
    let seam = min(m.x, m.y) < e;
    let k = u32(floor(pos));
    let low = u32(tone);
    let a = mix(s.ramps[low * 4u + k].rgb, s.ramps[low * 4u + min(k + 1u, 3u)].rgb, fract(pos));
    let hi = min(low + 1u, 3u);
    let b = mix(s.ramps[hi * 4u + k].rgb, s.ramps[hi * 4u + min(k + 1u, 3u)].rgb, fract(pos));
    var rgb = mix(a, b, fract(tone));
    if (seam) {
        return s.ramps[k].rgb;
    }
    let facing = max(dot(nn, v), 0.0);
    let fresnel = 0.10 + 0.90 * pow(1.0 - facing, 3.0);
    let shine = 0.03 + 0.97 * level;
    // Отражение чуть подкрашено самим камнем.
    let seen = mirror(reflect(-v, nn)) * mix(vec3<f32>(1.0), s.ramps[11].rgb, 0.35);
    rgb = mix(rgb, seen * shine, clamp(fresnel * 0.8, 0.0, 0.85));
    if (lights.n_directional_lights > 0u && level > 0.45) {
        let sun = normalize(lights.directional_lights[0].direction_to_light.xyz);
        let nh = max(dot(nn, normalize(v + sun)), 0.0);
        rgb += vec3<f32>(1.0, 0.96, 0.88) * (pow(nh, 260.0) * 2.2 + pow(nh, 36.0) * 0.22) * step(0.0, sun.y);
    }
    // Косые отсветы, как на стекле построек: плывут вместе со взглядом.
    let w = fract((f.x + f.y) * 0.42 / count + dot(v, ax) * 0.55 + dot(v, ay) * 0.35);
    let band = select(0.0, 1.0, w > 0.10 && w < 0.17) + select(0.0, 0.6, w > 0.21 && w < 0.24);
    return mix(rgb, vec3<f32>(1.0), band * 0.30 * shine);
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    let p = in.world_position.xyz;
    let n = normalize(in.world_normal);
    let an = abs(n);
    // Главная ось нормали: проекция узора только на неё, без смешивания.
    var dom = 2u;
    if (an.x >= an.y && an.x >= an.z) {
        dom = 0u;
    } else if (an.y >= an.z) {
        dom = 1u;
    }
    // Тексель в мире: две координаты на грани — к центру текселя, третья (вдоль нормали) как есть,
    // иначе грань ровно на границе текселей рябила бы.
    let pattern = u32(s.b.x);
    // Узоры построек (6–9) считаются в клетках сетки, а не в метрах.
    let q = p * select(1.0, s.b.y, pattern >= 6u);
    var ps = q;
    if (flag(1u)) {
        let d = s.a.x;
        let snapped = (floor(q * d) + 0.5) / d;
        ps = vec3<f32>(
            select(snapped.x, q.x, dom == 0u),
            select(snapped.y, q.y, dom == 1u),
            select(snapped.z, q.z, dom == 2u),
        );
    }

    var tone = 0.0;
    if (pattern == 1u) {
        tone = wood(ps, dom);
    } else if (pattern == 2u) {
        tone = rock(ps, n, dom);
    } else if (pattern == 3u) {
        tone = grass(ps, n, dom);
    } else if (pattern == 4u) {
        tone = metal(n);
    } else if (pattern == 5u) {
        tone = ore(ps, n, dom);
    } else if (pattern == 6u) {
        tone = slab(ps, dom);
    } else if (pattern == 7u) {
        tone = brick(ps, dom);
    } else if (pattern == 8u) {
        tone = bark(ps, dom);
    } else if (pattern == 9u) {
        tone = planks(ps, dom);
    } else if (pattern == 10u) {
        tone = stripped(ps, dom);
    } else if (pattern == 11u) {
        tone = thatch(ps, dom);
    } else if (pattern == 12u) {
        tone = shingle(ps, n);
    } else if (pattern == 13u) {
        tone = gem(ps, n, dom, 1.0);
    } else if (pattern == 14u) {
        tone = gem(ps, n, dom, 2.0);
    } else if (pattern == 15u) {
        tone = meteor(ps, dom);
    }
    tone = clamp(tone, 0.0, s.c.w - 1.0);

    // Освещённость белой матовой поверхности: солнце с тенями, лампы, ambient.
    var pbr = pbr_input_from_standard_material(in, is_front);
    pbr.material.base_color = vec4<f32>(1.0);
    let lit = apply_pbr_lighting(pbr).rgb;
    let peak = max(lit.r, max(lit.g, lit.b));
    let level = clamp(peak * s.c.z, 0.0, 1.0);
    // Оттенок света (тёплая лампа, голубой кристалл) — лёгкой подмесью, яркость — из палитры.
    let tint = mix(vec3<f32>(1.0), lit / max(peak, 1e-4), 0.35);

    let bands = max(s.a.y, 2.0);
    let dith = select(0.0, (bayer4(in.position.xy) - 0.5) * s.a.z, flag(8u));
    var pos = level * 3.0;
    if (flag(2u)) {
        let b = clamp(floor(level * (bands - 1.0) + 0.5 + dith), 0.0, bands - 1.0);
        pos = round(b / (bands - 1.0) * 3.0);
    }
    let t = u32(tone) * 4u;
    let k = u32(floor(pos));
    var rgb = mix(s.ramps[t + k].rgb, s.ramps[t + min(k + 1u, 3u)].rgb, fract(pos));

    if (pattern == 13u) {
        rgb = polished(ps, n, dom, 1.0, level, pos);
    } else if (pattern == 14u) {
        rgb = polished(ps, n, dom, 2.0, level, pos);
    } else if (pattern == 15u && tone > 2.5) {
        // Искра светится сама и мерцает; погасшая сливается с породой.
        rgb = mix(s.ramps[4u + min(k, 3u)].rgb, s.ramps[15].rgb * 1.5, twinkle(ps, dom));
    }

    // Светлая кромка на острых рёбрах (камень), только на освещённых гранях.
    if (s.edge.w > 0.0 && length(fwidth(in.world_normal)) > s.edge.w && pos >= 1.0) {
        rgb = s.edge.rgb * (0.55 + 0.15 * pos);
    }
    rgb = rgb * tint;

    // Туман полосами (4 ступени) с дизерингом.
    if (flag(4u)) {
        let dist = length(view.world_position - p);
        let f = clamp((dist - s.c.x) / max(s.c.y - s.c.x, 0.01), 0.0, 1.0);
        let fq = clamp(floor(f * 4.0 + 0.5 + dith), 0.0, 4.0) / 4.0;
        rgb = mix(rgb, s.fog_color.rgb, fq);
    }

    var out: FragmentOutput;
    out.color = vec4<f32>(rgb, 1.0);
    return out;
}
