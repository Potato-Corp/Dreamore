// Вода Dreamore: «настоящая» вода внутри пиксельной картинки.
// Сверху: преломление дна (текстура сцены за водой), поглощение света толщей воды,
// отражение по Френелю, солнечный блик, каустики на дне, мягкая пена, круги от игрока.
// Снизу: окно Снеллиуса с преломлённым небом, по краям полное внутреннее отражение.
// Все числа приходят из WaterSettings (src/water.rs).

import bevy_pbr::render::forward_io::{Vertex, VertexOutput, decompress_vertex};
import bevy_pbr::render::mesh_functions;
import bevy_pbr::render::view_transformations::{position_world_to_clip, depth_ndc_to_view_z};
import bevy_pbr::render::mesh_view_bindings::{view, globals, view_transmission_texture, view_transmission_sampler};
@if(DEPTH_PREPASS)
import bevy_pbr::prepass::utils::prepass_depth;

const MAX_RIPPLES: i32 = 16;

struct Water {
    // rgb: цвет рассеяния (каким становится толстый слой воды), a: сила рассеяния на метр
    scatter: vec4<f32>,
    // rgb: поглощение на метр по каналам (красный гаснет быстрее всего), a: множитель
    absorb: vec4<f32>,
    // rgb: цвет пены, a: ширина пены у берега (м по вертикали)
    foam: vec4<f32>,
    // x: высота волн, y: скорость, z: сила мелкой ряби, w: сила преломления
    waves: vec4<f32>,
    // x: размер ячейки каустиков, y: скорость, z: яркость, w: до какой глубины видны
    caustics: vec4<f32>,
    // x: сила отражений, y: яркость солнечного блика, z: скорость пены,
    // w: 0 — море; больше 0 — пруд Янтарного Леса: высота волн в вершинах (одна по всей воде),
    //    вместо зеркальной камеры (она стоит на уровне моря) отражается небо
    look: vec4<f32>,
    // x: дневной свет 0..1, y: начало тумана, z: конец тумана, w: -
    sky: vec4<f32>,
    // xyz: направление на солнце (или луну), w: яркость источника
    sun: vec4<f32>,
    fog_color: vec4<f32>,
    // x: высота «дыхания» моря, y: его скорость (рад/с), z: высота наката у берега, w: скорость наката
    tide: vec4<f32>,
    // xy: центр круга, z: возраст в секундах, w: сила (0 — пусто)
    ripples: array<vec4<f32>, 16>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> water: Water;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var reflection_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var reflection_sampler: sampler;

fn hash2(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}

fn hash22(p: vec2<f32>) -> vec2<f32> {
    return fract(sin(vec2<f32>(dot(p, vec2<f32>(127.1, 311.7)), dot(p, vec2<f32>(269.5, 183.3)))) * 43758.5453);
}

fn value_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash2(i);
    let b = hash2(i + vec2<f32>(1.0, 0.0));
    let c = hash2(i + vec2<f32>(0.0, 1.0));
    let d = hash2(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

// Крупные волны: двигают вершины. Возвращает (h, dh/dx, dh/dz).
fn big_waves(p: vec2<f32>, t: f32) -> vec3<f32> {
    let dirs = array<vec2<f32>, 3>(vec2<f32>(0.96, 0.28), vec2<f32>(-0.55, 0.83), vec2<f32>(0.20, -0.98));
    let freq = array<f32, 3>(0.22, 0.38, 0.7);
    let amp = array<f32, 3>(0.60, 0.30, 0.15);
    let speed = array<f32, 3>(0.9, 1.2, 1.6);
    var r = vec3<f32>(0.0);
    for (var i = 0; i < 3; i++) {
        let ph = dot(p, dirs[i]) * freq[i] + t * speed[i] * water.waves.y;
        r.x += sin(ph) * amp[i];
        let d = cos(ph) * amp[i] * freq[i];
        r.y += d * dirs[i].x;
        r.z += d * dirs[i].y;
    }
    return r * water.waves.x;
}

// Мелкая рябь: только наклон нормали, много коротких волн в разные стороны.
fn ripple_slope(p: vec2<f32>, t: f32) -> vec2<f32> {
    var s = vec2<f32>(0.0);
    var freq = 2.2;
    var amp = 0.05;
    var angle = 0.4;
    for (var i = 0; i < 6; i++) {
        let d = vec2<f32>(cos(angle), sin(angle));
        let ph = dot(p, d) * freq + t * (1.2 + f32(i) * 0.35) * water.waves.y;
        s += d * cos(ph) * amp * freq;
        freq *= 1.55;
        amp *= 0.62;
        angle += 2.1;
    }
    return s * water.waves.z;
}

// Круги от игрока и всплесков: наклон нормали и белизна гребня.
fn player_ripples(p: vec2<f32>) -> vec3<f32> {
    var slope = vec2<f32>(0.0);
    var white = 0.0;
    for (var i = 0; i < MAX_RIPPLES; i++) {
        let r = water.ripples[i];
        if (r.w <= 0.0) {
            continue;
        }
        let to = p - r.xy;
        let d = length(to);
        let radius = 0.3 + r.z * 2.2 * sqrt(r.w);
        let fade = (1.0 - smoothstep(0.0, 1.4, r.z)) * min(r.w, 1.0);
        let x = (d - radius) / 0.18;
        let g = exp(-x * x);
        slope += normalize(to + vec2<f32>(0.0001)) * (-2.0 * x * g) * fade * 0.15;
        white = max(white, g * fade);
    }
    return vec3<f32>(slope, white);
}

fn damp(depth: f32) -> f32 {
    return smoothstep(0.0, 1.5, depth);
}

// Подъём всей воды: медленное «дыхание» моря плюс накат, бегущий к берегу.
// У берега (малая глубина) накат сильнее, поэтому кромка воды наступает и отступает по песку.
fn tide_lift(depth: f32, p: vec2<f32>, t: f32) -> f32 {
    let breathe = water.tide.x * sin(t * water.tide.y);
    let shore = 1.0 - smoothstep(0.0, 2.5, depth);
    let along = sin(p.x * 0.07 + p.y * 0.05) * 1.5;
    let swash = water.tide.z * shore * (0.5 + 0.5 * sin(t * water.tide.w - depth * 3.0 + along));
    return breathe + swash;
}

// Накат в пруду и речке (то же — `pond_lift` в water.rs, менять вместе). Поверхность остаётся почти
// ровной (перепад сантиметр на метр), а кромка на берегу заметно наступает и отступает.
fn pond_lift(p: vec2<f32>, t: f32) -> f32 {
    let a = t * water.tide.w + p.x * 0.10 + p.y * 0.07;
    return 0.085 * sin(a) + 0.03 * sin(a * 2.0 + 0.9);
}

// Каустики: мягкая светлая сетка по границам ячеек.
fn caustics(p: vec2<f32>, t: f32) -> f32 {
    let q = p / water.caustics.x;
    let cell = floor(q);
    var f1 = 8.0;
    var f2 = 8.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let c = cell + vec2<f32>(f32(x), f32(y));
            let h = hash22(c);
            let pt = c + 0.5 + 0.4 * sin(t * water.caustics.y + 6.28 * h);
            let d = length(q - pt);
            if (d < f1) {
                f2 = f1;
                f1 = d;
            } else if (d < f2) {
                f2 = d;
            }
        }
    }
    return 1.0 - smoothstep(0.0, 0.12, f2 - f1);
}

@if(DEPTH_PREPASS)
fn scene_ndc_depth(frag: vec2<f32>) -> f32 {
    return prepass_depth(vec4<f32>(frag, 0.0, 1.0), 0u);
}
@else
fn scene_ndc_depth(frag: vec2<f32>) -> f32 {
    return 0.0;
}

// Расстояние до непрозрачной сцены вдоль оси камеры (большое, если там небо).
fn scene_view_z(frag: vec2<f32>) -> f32 {
    let d = scene_ndc_depth(frag);
    if (d <= 0.0) {
        return 1.0e6;
    }
    return -depth_ndc_to_view_z(d);
}

@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    let v = decompress_vertex(vertex_in, vertex_in.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
    var world = mesh_functions::mesh_position_local_to_world(world_from_local, vec4<f32>(v.position, 1.0));
    if (water.look.w > 0.0) {
        // Пруд: поверхность ровная (правки 2026-12-12: «вода НЕ РОВНАЯ, как пластилин»), вся вода
        // вместе чуть поднимается и опускается — накат у берега (правка 2026-12-15).
        world.y += pond_lift(world.xz, globals.time);
    } else {
        // Вода не опускается ниже 60% местной глубины: иначе мелкая лужа на отливе целиком уходит под землю.
        let lift = max(tide_lift(v.color.r, world.xz, globals.time), -0.6 * v.color.r);
        world.y += big_waves(world.xz, globals.time).x * damp(v.color.r) + lift;
    }

    var out: VertexOutput;
    out.world_position = world;
    out.position = position_world_to_clip(world.xyz);
    out.world_normal = vec3<f32>(0.0, 1.0, 0.0);
    out.color = v.color;
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let t = globals.time;
    let day = water.sky.x;
    let light = mix(0.10, 1.0, day);
    let p = in.world_position.xz;
    let vertex_depth = in.color.r;
    let pond = water.look.w > 0.0;
    // Волны и рябь гаснут к берегу так же, как у моря у пальм.
    let near_shore = damp(vertex_depth);

    let to_eye = view.world_position - in.world_position.xyz;
    let dist = length(to_eye);
    let v = to_eye / dist;

    // Нормаль: крупные волны + рябь + круги от игрока.
    // Вдали рябь мельче пикселя экрана и даёт шум, поэтому она плавно гаснет.
    // Вдали (с 8 м) вода спокойнее: на маленькой картинке рябь, преломление дна и каустики
    // давали пиксельную кашу.
    let far_fade = 1.0 - smoothstep(8.0, 35.0, dist);
    let big = big_waves(p, t) * near_shore * mix(0.35, 1.0, far_fade);
    let pr = player_ripples(p);
    // Рябь слабее (просьба 2026-12-04: «вода вырвиглазная»): на маленькой картинке частая рябь
    // ломала дно в пиксельную кашу и вблизи.
    // В пруду крупных волн нет, и без ряби он был матовым, как пластилин (правка 2026-12-15).
    let ripple_k = select(mix(0.25, 0.55, near_shore), 0.85, pond);
    let slope = big.yz + ripple_slope(p, t) * ripple_k * far_fade + pr.xy;
    let n = normalize(vec3<f32>(-slope.x, 1.0, -slope.y));
    let L = normalize(water.sun.xyz);
    let screen_size = view.viewport.zw;
    let frag = in.position.xy;
    let uv = (frag - view.viewport.xy) / screen_size;

    var col: vec3<f32>;

    if (v.y < 0.0) {
        // ---- Снизу ----
        // Окно Снеллиуса: почти над головой видно небо (преломлённое), под углом — отражение толщи.
        let cos_up = -v.y + (n.x + n.z) * 0.45 * far_fade;
        let window = smoothstep(0.62, 0.70, cos_up);
        let refr_uv = clamp(uv + n.xz * 0.08, vec2<f32>(0.001), vec2<f32>(0.999));
        let sky = textureSample(view_transmission_texture, view_transmission_sampler, refr_uv).rgb;
        let inner = water.fog_color.rgb * (0.9 + 0.4 * n.x);
        col = mix(inner, sky * vec3<f32>(0.75, 0.95, 1.0), window);
        // Тонкая светлая кромка окна.
        let rim = smoothstep(0.58, 0.63, cos_up) * (1.0 - window);
        col += vec3<f32>(0.20, 0.30, 0.30) * light * rim;
    } else {
        // ---- Сверху ----
        // Толщина воды до дна вдоль луча.
        let water_z = -depth_ndc_to_view_z(in.position.z);
        var ray = vertex_depth / max(v.y, 0.05);
        let sz = scene_view_z(frag);
        if (sz < 1.0e5) {
            ray = max(sz - water_z, 0.0) * dist / max(water_z, 0.001);
        }
        let depth = ray * max(v.y, 0.05);

        // Преломление: смещаем точку выборки дна по нормали. Чем толще слой, тем сильнее.
        var refr_uv = uv + n.xz * water.waves.w * 0.6 * clamp(ray * 0.25, 0.0, 1.0) * far_fade;
        refr_uv = clamp(refr_uv, vec2<f32>(0.001), vec2<f32>(0.999));
        // Если по смещённой точке оказался предмет перед водой, берём несмещённую.
        if (scene_view_z(refr_uv * screen_size + view.viewport.xy) < water_z) {
            refr_uv = uv;
        }
        var bottom = textureSample(view_transmission_texture, view_transmission_sampler, refr_uv).rgb;
        // Вдали дно размыто (3x3 выборки через ~3 пикселя): камни и водоросли сквозь воду
        // мельче пикселя и давали пёструю кашу.
        // Вблизи тоже чуть размыто (≈1,5 пикселя): дно гладкое, а не пиксельное.
        // В пруду вблизи дно видно чётко: размытое делало воду мутной.
        let blur = max(1.0 - far_fade, select(0.5, 0.15, pond));
        if (blur > 0.01) {
            let px = 3.0 * blur / screen_size;
            var sum = vec3<f32>(0.0);
            for (var bx = -1; bx <= 1; bx++) {
                for (var by = -1; by <= 1; by++) {
                    let q = clamp(refr_uv + vec2<f32>(f32(bx), f32(by)) * px, vec2<f32>(0.001), vec2<f32>(0.999));
                    sum += textureSampleLevel(view_transmission_texture, view_transmission_sampler, q, 0.0).rgb;
                }
            }
            bottom = sum / 9.0;
        }

        // Пёстрое дно (светящаяся флора, кораллы) сквозь воду приглушено.
        bottom = mix(vec3<f32>(dot(bottom, vec3<f32>(0.299, 0.587, 0.114))), bottom, 0.75);

        // Каустики на дне: днём, на мелководье.
        let ck = (1.0 - smoothstep(0.0, water.caustics.w, depth)) * day * far_fade;
        let bottom_p = p - v.xz / max(v.y, 0.05) * depth;
        // В пруду сетка слабее: яркая паутина, нарисованная по дну, прилипала к рельефу.
        bottom *= 1.0 + caustics(bottom_p, t) * water.caustics.z * ck * select(1.0, 0.4, pond);

        // Поглощение (Бер—Ламберт): красный гаснет первым, вода зеленеет и синеет с глубиной.
        let trans = exp(-ray * water.absorb.rgb * water.absorb.a);
        let inscatter = water.scatter.rgb * light * (1.0 - exp(-ray * water.scatter.a));
        var under = bottom * trans + inscatter;
        if (pond) {
            // С высоты видна сама вода, а не дно: иначе яркие рыбы и растения на дне смотрелись
            // лежащими поверх пруда (правка 2026-12-16). Вблизи вода по-прежнему прозрачная.
            let high = smoothstep(2.5, 14.0, to_eye.y);
            let body = water.scatter.rgb * light * 0.85;
            under = mix(under, body, (0.12 + 0.55 * high) * smoothstep(0.02, 0.35, depth));
        }

        // Отражение: планарная камера, искажённое рябью.
        let refl_uv = clamp(vec2<f32>(uv.x, 1.0 - uv.y) + n.xz * 0.06 * mix(0.3, 1.0, far_fade), vec2<f32>(0.001), vec2<f32>(0.999));
        var refl = textureSample(reflection_texture, reflection_sampler, refl_uv).rgb;
        var refl_k = 1.0;
        if (pond) {
            // Небо: у горизонта цвет тумана, выше голубое. Отражение слабее моря: у моря в нём
            // видны берег и деревья, а бледное небо на всю воду делало её молочной.
            let up = clamp(reflect(-v, n).y, 0.0, 1.0);
            // У самого горизонта в пруду отразился бы тёмный берег с деревьями.
            let sky_up = mix(vec3<f32>(0.28, 0.50, 0.85) * light, water.fog_color.rgb, 0.3);
            refl = mix(water.fog_color.rgb * vec3<f32>(0.42, 0.45, 0.40), sky_up, smoothstep(0.03, 0.45, up));
            // Правки 2026-12-12c, этап D: при 0,5 вода читалась как плёнка на дне, а не как гладь.
            refl_k = 0.85;
        }
        let cos_v = max(dot(n, v), 0.0);
        let fresnel = (0.02 + 0.98 * pow(1.0 - cos_v, 5.0)) * refl_k;
        col = mix(under, refl, clamp(fresnel * water.look.x, 0.0, 1.0));

        // Солнечный блик: узкий яркий и широкий мягкий.
        let h = normalize(v + L);
        let nh = max(dot(n, h), 0.0);
        let spec = pow(nh, 900.0) * 6.0 + pow(nh, 120.0) * 0.25;
        col += vec3<f32>(1.0, 0.97, 0.9) * spec * water.look.y * water.sun.w * step(0.0, L.y);

        // Блики на ряби: тонкие бегущие линии, по ним видно, что поверхность движется.
        let drift = p * select(0.55, 0.9, pond) + n.xz * 0.6 + vec2<f32>(t * 0.12, t * 0.07);
        let glint = caustics(drift, t * 0.8) * smoothstep(0.45, 0.75, value_noise(p * 0.35 - vec2<f32>(t * 0.1, 0.0)));
        let glint_col = mix(water.fog_color.rgb, vec3<f32>(0.85, 0.97, 1.0) * light, 0.5);
        col = mix(col, glint_col, glint * far_fade * select(0.07, 0.11, pond) * smoothstep(0.05, 0.4, depth));

        // Пена: мягкая, рваная, дышит у берега и у всего, что торчит из воды.
        let fp = p * 1.3 + vec2<f32>(t * 0.15, -t * 0.1);
        let noise = value_noise(fp) * 0.6 + value_noise(fp * 2.7) * 0.4;
        let breathe = 0.75 + 0.25 * sin(t * water.look.z + p.x * 0.3 + p.y * 0.2);
        // У пруда берег пологий: та же ширина по глубине давала толстую белую ленту, поэтому
        // пена втрое уже и сильнее рвётся шумом, как тонкая кромка у моря.
        // Правка 2026-12-15: и такая лента читалась обводкой. Пена стала кружевом: клочья шума
        // с дырками, полупрозрачная; гуще, когда вода набегает, и редеет, когда отступает.
        let lace = value_noise(p * 5.0 + vec2<f32>(t * 0.25, t * 0.18)) * 0.55 + value_noise(p * 11.0 - vec2<f32>(t * 0.3, 0.0)) * 0.45;
        let run = 0.5 + 0.5 * cos(t * water.tide.w + p.x * 0.10 + p.y * 0.07);
        let foam_edge = water.foam.a * breathe * select(1.0, 0.45 + 0.75 * run, pond) * (0.35 + 1.1 * lace);
        let holes = smoothstep(0.56, 0.76, lace + noise * 0.25);
        let foam = (1.0 - smoothstep(foam_edge * 0.4, foam_edge, depth)) * holes * select(0.85, 0.35 + 0.25 * run, pond);
        // Круги от игрока немного белеют на гребне.
        let foam_all = max(foam, pr.z * 0.5);
        // Самая кромка: вода сходит на нет неровно и прозрачно, а не обрывается ломаной линией
        // по граням рельефа.
        let thin = smoothstep(0.0, 0.05 + 0.07 * lace, depth);
        col = mix(bottom * 0.82, col, thin);
        col = mix(col, water.foam.rgb * light, clamp(foam_all, 0.0, 1.0));
    }

    // Туман как у остального мира (под водой — цвета толщи воды).
    let fk = clamp((dist - water.sky.y) / (water.sky.z - water.sky.y), 0.0, 1.0);
    col = mix(col, water.fog_color.rgb, fk);

    // Альфа 0.75 — метка «вода» для пиксельного фильтра экрана (pixel.wesl её не обводит).
    // Материал непрозрачный, так что на смешивание это не влияет.
    return vec4<f32>(col, 0.75);
}
