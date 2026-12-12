// CrystalMaterial (src/crystal.rs): пиксельные кристаллы и минералы, промпт «Pixel-art 3D», этап 3.
//
// Меш друзы собирает src/crystal.rs: плоские грани, у каждой вершины цвет-данные (не цвет!):
//   r — высота вдоль кристалла (0 основание … 1 кончик), для свечения, зон и колец;
//   g — фаза друзы (0..1): свой период и сдвиг блика, сдвиг переливов;
//   b — координата вдоль диагонали друзы (0..1), по ней бежит блик (и зона азурмалахита);
//   a — случайное число куска (кристалла, ступеньки, пузыря).
//
// Цвет грани:
//  1) ступень палитры по наклону грани: верх светлый, бока средние, низ тёмный;
//  2) свет StandardMaterial (белая поверхность) режется на полосы с дизерингом Байера 4x4 и
//     сдвигает ступень вниз в тени; ниже ступени `glow` не темнеет (виден в шахте);
//  3) внутреннее свечение: к кончику ступень растёт 3 шагами;
//  4) крапинки на клетках сетки текселей на плоскости грани;
//  5) палитры (и 5б — полосы из списка цветов): зоны по высоте (аметрин, флюорит), по диагонали (азурмалахит), кольца
//     (малахит, родохрозит), часть кусков (аурипигмент/реальгар), тёплый свет (александрит);
//  6) перелив (опал, висмут, лабрадорит в стене): круг оттенков по углу взгляда, куску, месту, времени;
//  7) вспышки (лабрадорит, чёрный опал, стибнит): под узким углом взгляда грань светится пятнами;
//  8) шелковистые волокна и «кошачий глаз» (тигровый глаз);
//  9) ободок по краю силуэта; 10) бегущий блик раз в 2–5 с; 11) туман полосами.
// Всё ступенчато; сглаживания нет, поэтому при движении грани «переливаются» пикселями.

import bevy_pbr::render::pbr_fragment::pbr_input_from_standard_material;
import bevy_pbr::render::pbr_functions::apply_pbr_lighting;
import bevy_pbr::render::forward_io::{VertexOutput, FragmentOutput};
import bevy_pbr::render::mesh_view_bindings::{view, globals};

struct Crystal {
    // x: текселей на метр, y: полос света, z: сила дизеринга, w: флаги (1 снап, 2 полосы, 4 туман, 8 дизеринг)
    a: vec4<f32>,
    // x: множитель света, y: нижняя ступень (свечение), z: внутреннее свечение, w: сила перелива
    b: vec4<f32>,
    // x: ширина блика, y: мин. период, z: макс. период, w: сила блика
    c: vec4<f32>,
    // x: начало тумана, y: конец, z: сила ободка, w: скорость перелива
    d: vec4<f32>,
    fog_color: vec4<f32>,
    rim: vec4<f32>,
    // 4 ступени от тёмной к светлой (линейные цвета)
    ramp: array<vec4<f32>, 4>,
    // круг оттенков перелива / цвета вспышек
    iris: array<vec4<f32>, 8>,
    // x: пятнистость перелива, y: зависимость от угла взгляда, z: граница зоны ramp2, w: вспышки (1)
    e: vec4<f32>,
    ramp2: array<vec4<f32>, 4>,
    // x: ширина перехода зоны, y: окно угла вспышки, z: число оттенков перелива, w: доля светящихся клеток
    f: vec4<f32>,
    ramp3: array<vec4<f32>, 4>,
    // x: граница зоны ramp3, y: число колец, z: ширина «кошачьего глаза», w: зона по диагонали (1)
    g: vec4<f32>,
    // x: александрит (1), y: снаружи (1), z: частота волокон, w: доля кусков с ramp2
    h: vec4<f32>,
    // x: число цветов полос в iris (0 — нет), y: повторов, z: волнистость, w: клетка пятен вспышек (текселей)
    i: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> s: Crystal;

fn flag(bit: u32) -> bool {
    return (u32(s.a.w) & bit) != 0u;
}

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

// Переход между палитрами: 0 — `lo`, 1 — смесь, 2 — `hi`; граница рваная по клеткам (`hc`).
fn zone_mix(lo: vec3<f32>, hi: vec3<f32>, x: f32, edge: f32, width: f32, hc: f32) -> vec3<f32> {
    let f = clamp((x - edge) / max(width, 0.01) + 0.5, 0.0, 1.0);
    let lvl = clamp(floor(f * 2.0 + (hc - 0.5) * 0.9 + 0.5), 0.0, 2.0);
    if (lvl < 0.5) {
        return lo;
    }
    if (lvl < 1.5) {
        return mix(lo, hi, 0.5);
    }
    return hi;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    let p = in.world_position.xyz;
    let n = normalize(in.world_normal);
    let v = normalize(view.world_position - p);
    let ndv = max(dot(n, v), 0.0);
    let data = in.color;
    let time = globals.time;

    // Сетка текселей мира на плоскости грани: проекция на главную ось нормали, две координаты
    // грани — к центру текселя, третья (вдоль нормали) как есть.
    let an = abs(n);
    var dom = 2u;
    if (an.x >= an.y && an.x >= an.z) {
        dom = 0u;
    } else if (an.y >= an.z) {
        dom = 1u;
    }
    var ps = p;
    if (flag(1u)) {
        let snapped = (floor(p * s.a.x) + 0.5) / s.a.x;
        ps = vec3<f32>(
            select(snapped.x, p.x, dom == 0u),
            select(snapped.y, p.y, dom == 1u),
            select(snapped.z, p.z, dom == 2u),
        );
    }
    var uv = p.xy;
    if (dom == 0u) {
        uv = p.yz;
    } else if (dom == 1u) {
        uv = p.xz;
    }
    // Клетка на грани + ось + кусок. Нормаль и сырые данные вершин в хеш не брать: они чуть
    // плавают по пикселям, хеш раздувает разницу — получается рябь. Только целые.
    let piece = floor(data.a * 64.0 + 0.5);
    let cell = vec3<f32>(floor(uv * s.a.x), f32(dom) * 17.0 + piece * 3.0);
    let h = hash3(cell + vec3<f32>(floor(data.g * 64.0 + 0.5) * 5.0));
    let hc = hash3(cell + vec3<f32>(11.0, 3.0, 7.0));

    // Свет белой поверхности (солнце с тенью, лампы, ambient) -> полосы с дизерингом.
    var pbr = pbr_input_from_standard_material(in, is_front);
    pbr.material.base_color = vec4<f32>(1.0);
    let lit = apply_pbr_lighting(pbr).rgb;
    let peak = max(lit.r, max(lit.g, lit.b));
    let level = clamp(peak * s.b.x, 0.0, 1.0);
    let dith = select(0.0, (bayer4(in.position.xy) - 0.5) * s.a.z, flag(8u));
    var lq = level;
    if (flag(2u)) {
        let bands = max(s.a.y, 2.0);
        lq = clamp(floor(level * (bands - 1.0) + 0.5 + dith), 0.0, bands - 1.0) / (bands - 1.0);
    }

    // 1) ступень по наклону грани; 2) тень опускает; 3) к кончику светлее.
    var facet = 1.5;
    if (n.y > 0.55) {
        facet = 3.0;
    } else if (n.y > 0.15) {
        facet = 2.2;
    } else if (n.y < -0.4) {
        facet = 0.6;
    }
    let inner = floor(clamp(data.r, 0.0, 0.999) * 3.0) / 2.0 * s.b.z;
    var step = facet - (1.0 - lq) * 2.0 + inner;
    step = max(step, s.b.y);
    step = clamp(floor(step + 0.5), 0.0, 3.0);
    // 4) крапинки.
    if (h < 0.07) {
        step = min(step + 1.0, 3.0);
    } else if (h > 0.985) {
        step = max(step - 1.0, 0.0);
    }
    // 8) волокна: тёмные шелковистые полосы.
    if (s.h.z > 0.0 && fract(dot(ps, normalize(vec3<f32>(1.0, 0.2, 0.4))) * s.h.z) < 0.35) {
        step = max(step - 1.0, 0.0);
    }
    let si = u32(step);
    var rgb = s.ramp[si].rgb;

    // 5) палитры.
    let alt = s.ramp2[si].rgb;
    if (s.h.x > 0.5) {
        // Александрит: в тёплом свете (факел, солнце) — малиново-пурпурный, в холодном — изумрудный.
        let warm = (lit.r - lit.b) / max(peak, 1e-4);
        if (s.h.y > 0.5 || warm > 0.25) {
            rgb = alt;
        }
    } else if (s.g.y > 0.0) {
        // Кольца по высоте пузыря, чуть зигзагом (родохрозит) — сверху выглядят концентрическими.
        let zig = sin(dot(ps, vec3<f32>(13.0, 0.0, 9.0))) * 0.06;
        if (fract(data.r * s.g.y + zig) < 0.45) {
            rgb = alt;
        }
    } else if (s.h.w > 0.0) {
        // Часть кусков другого минерала (аурипигмент жёлтый, реальгар оранжевый).
        if (fract(data.a * 7.13) < s.h.w) {
            rgb = alt;
        }
    } else if (s.e.z > 0.0) {
        // Зоны: по высоте или по диагонали друзы; ниже zone2 — третья палитра (флюорит).
        let x = select(data.r, data.b, s.g.w > 0.5);
        rgb = zone_mix(alt, rgb, x, s.e.z, s.f.x, hc);
        if (s.g.x > 0.0) {
            rgb = zone_mix(s.ramp3[si].rgb, rgb, x, s.g.x, s.f.x, hc);
        }
    }

    // 5б) полосы по высоте куска (кольца малахита и обсидиана, слои флюорита, «бекон» родохрозита):
    // цвет из списка, яркость — по ступени, граница волнистая и рваная по клеткам.
    if (s.i.x > 0.5) {
        let wave = sin(dot(ps, vec3<f32>(13.0, 0.0, 9.0))) * s.i.z + (hc - 0.5) * 0.02;
        let fb = fract(clamp(data.r, 0.0, 0.999) * s.i.y + wave);
        let bi = u32(floor(fb * s.i.x)) % u32(s.i.x);
        rgb = s.iris[bi].rgb * (0.55 + 0.45 * step / 3.0);
    }

    // 6) перелив.
    if (s.b.w > 0.0 && s.e.w < 0.5) {
        let cnt = max(s.f.z, 1.0);
        let hue = fract(ndv * s.e.y + dot(ps, vec3<f32>(0.9, 0.6, 0.4)) * s.e.x + time * s.d.w + data.a + data.g);
        let i = u32(floor(hue * cnt)) % u32(cnt);
        let ic = s.iris[i].rgb * (0.4 + 0.6 * step / 3.0);
        rgb = mix(rgb, ic, s.b.w);
    }

    // 7) вспышки: окно угла своё у каждого куска; внутри окна светятся пятна-клетки.
    if (s.e.w > 0.5) {
        let c0 = 0.3 + 0.55 * fract(data.a * 7.13 + 0.37);
        let dd = abs(ndv - c0);
        let coarse = hash3(vec3<f32>(floor(uv * s.a.x / s.i.w), f32(dom) * 5.0 + piece));
        if (dd < s.f.y && coarse < s.f.w) {
            let u = coarse / max(s.f.w, 0.01);
            var fc = s.iris[0].rgb;
            if (dd > s.f.y * 0.65) {
                fc = s.iris[2].rgb;
            } else if (dd < s.f.y * 0.3 && u > 0.8) {
                fc = s.iris[3].rgb;
            } else if (u > 0.55) {
                fc = s.iris[1].rgb;
            }
            rgb = fc * (0.65 + 0.35 * lq);
        }
    }

    // 8) «кошачий глаз»: узкая светлая полоса поперёк волокон, бежит при движении камеры.
    if (s.g.z > 0.0) {
        let fib = normalize(vec3<f32>(1.0, 0.2, 0.4));
        let across = normalize(cross(v, fib));
        if (abs(dot(n, across)) < s.g.z) {
            rgb = mix(rgb, s.rim.rgb, 0.8);
        }
    }

    // 9) ободок: две ступени по краю силуэта.
    let edge = 1.0 - ndv;
    if (edge > 0.78) {
        rgb = mix(rgb, s.rim.rgb, s.d.z);
    } else if (edge > 0.6) {
        rgb = mix(rgb, s.rim.rgb, s.d.z * 0.5);
    }

    // 10) блик: период и сдвиг свои у друзы; пробег по друзе за 0,45 с, потом пауза.
    let phase = data.g;
    let period = mix(s.c.y, s.c.z, fract(phase * 7.31));
    let cyc = fract(time / period + phase) * period / 0.45;
    if (cyc < 1.0) {
        let pos = cyc * 1.4 - 0.2;
        if (abs(data.b - pos) < s.c.x) {
            rgb = mix(rgb, vec3<f32>(1.0), s.c.w);
        }
    }

    // 11) туман полосами с дизерингом.
    if (flag(4u)) {
        let dist = length(view.world_position - p);
        let f = clamp((dist - s.d.x) / max(s.d.y - s.d.x, 0.01), 0.0, 1.0);
        let fq = clamp(floor(f * 4.0 + 0.5 + dith), 0.0, 4.0) / 4.0;
        rgb = mix(rgb, s.fog_color.rgb, fq);
    }

    var out: FragmentOutput;
    out.color = vec4<f32>(rgb, 1.0);
    return out;
}
