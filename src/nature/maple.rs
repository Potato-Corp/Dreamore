//! Клёны Янтарного Леса (docs/archive/AMBER_SULFUR.md, этап 1): 4 формы, оранжевая листва.
//! Формы: 0 тонкий (как пальма), 1 толстый (как дуб), 2 широкий снизу и узкий к верхушке,
//! 3 большой с множеством веток. Чем больше дерево, тем больше у него запас (`hp`):
//! рубится дольше и даёт больше дерева (дерево падает с каждого удара).

use super::models::{Builder, Rng, WHITE_UV, blob};
use bevy::prelude::*;
use std::f32::consts::TAU;

/// Сколько форм и копий каждой формы (разные случайные модели).
pub const FORMS: usize = 4;
pub const COPIES: usize = 3;
pub const VARIANTS: usize = FORMS * COPIES;

/// Как часто встречается каждая форма (сумма 1).
const FORM_WEIGHTS: [f32; FORMS] = [0.25, 0.30, 0.30, 0.15];

/// Форма по случайному числу 0..1.
pub fn pick_form(roll: f32) -> usize {
    let mut acc = 0.0;
    for (i, w) in FORM_WEIGHTS.iter().enumerate() {
        acc += w;
        if roll < acc {
            return i;
        }
    }
    FORMS - 1
}

/// Насколько качается верхушка клёна (как у пальмы `PALM_TOP_SWAY`).
const MAPLE_SWAY: f32 = 0.42;

pub struct Maple {
    pub trunk: Mesh,
    pub leaves: Mesh,
    pub height: f32,
    /// Радиус ствола у земли и наверху (для ударов и столкновений).
    pub r0: f32,
    pub r1: f32,
    /// Запас прочности: у пальмы 1.
    pub hp: f32,
}

// Тон ствола (текстура коры его затемняет в бороздах): светлее, серее прежнего.
const BARK: [f32; 3] = [0.78, 0.60, 0.44];
const BARK_DARK: [f32; 3] = [0.58, 0.44, 0.32];

/// Оранжевая листва: светлая сторона золотистая, тень кирпично-красная.
fn leaf_palette(tone: f32) -> impl Fn(f32, f32) -> [f32; 3] {
    move |light, _| {
        let (hi, mid, lo) = if tone < 0.33 {
            ([1.00, 0.70, 0.22], [0.93, 0.48, 0.12], [0.66, 0.26, 0.08])
        } else if tone < 0.75 {
            ([0.98, 0.60, 0.18], [0.86, 0.38, 0.10], [0.60, 0.21, 0.07])
        } else {
            ([0.95, 0.50, 0.16], [0.80, 0.29, 0.09], [0.54, 0.16, 0.07])
        };
        if light > 0.45 {
            hi
        } else if light > -0.05 {
            mid
        } else {
            lo
        }
    }
}

/// Кора клёна 32x64. Пользователю не понравилась «кладка» из пластин рядами (правки 2026-12-10, п. 7):
/// теперь как настоящий старый клён — длинные волнистые вертикальные гребни, между ними глубокие
/// тёмные борозды, которые сходятся и расходятся; на гребнях редкие поперечные трещинки.
/// Ступени светлоты как у пиксельных текстур игры. Белое = цвет вершины как есть, к тёмному — борозда.
/// Рисунок бесшовный по обеим осям.
pub fn bark_texture() -> Image {
    use bevy::asset::RenderAssetUsages;
    use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
    const W: u32 = 32;
    const H: u32 = 64;
    let hash = |x: u32, y: u32, k: u32| {
        let mut v = x.wrapping_mul(374_761_393) ^ y.wrapping_mul(668_265_263) ^ k.wrapping_mul(2_246_822_519);
        v = (v ^ (v >> 13)).wrapping_mul(1_274_126_177);
        (v ^ (v >> 16)) % 100
    };
    let shade = |l: f32| {
        let l = l.clamp(0.0, 1.0);
        let dark = [0.26f32, 0.18, 0.12];
        [0, 1, 2].map(|i| ((dark[i] + (1.0 - dark[i]) * l) * 255.0) as u8)
    };
    let mut px = Vec::with_capacity((W * H * 4) as usize);
    for y in 0..H {
        for x in 0..W {
            let (fx, fy) = (x as f32, y as f32);
            // Борозды каждые 8 пикселей; их линия виляет по высоте (два периода по 64 и 32 px).
            let wander = 1.6 * (fy / H as f32 * TAU).sin() + 0.8 * (fy / H as f32 * 2.0 * TAU + fx / W as f32 * TAU).sin();
            let ridge = ((fx + wander) / 8.0 * TAU).cos();
            // Гребень плоский и светлый, к борозде ступенями темнее.
            let mut l: f32 = if ridge > 0.55 {
                1.0
            } else if ridge > -0.1 {
                0.84
            } else if ridge > -0.7 {
                0.62
            } else {
                0.30
            };
            // Перемычки: местами борозда прерывается (гребни сливаются).
            let cell = (fy / 12.0) as u32 % (H / 12 + 1);
            if ridge <= -0.7 && hash(((fx + wander) / 8.0).floor() as u32 % 4, cell, 5) < 25 {
                l = 0.62;
            }
            // Поперечные трещинки на гребнях: короткий тёмный штрих 2–3 пикселя.
            if ridge > 0.2 && hash(x / 3, y, 9) < 4 {
                l = 0.5;
            }
            // Мелкие крапины лишайника и неровности.
            let spot = hash(x, y, 4);
            if spot < 4 {
                l -= 0.12;
            } else if spot > 96 && ridge > 0.0 {
                l = (l + 0.08).min(1.0);
            }
            let c = shade(l);
            px.extend_from_slice(&[c[0], c[1], c[2], 255]);
        }
    }
    let mut img = Image::new(Extent3d { width: W, height: H, depth_or_array_layers: 1 }, TextureDimension::D2, px, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::default());
    img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor { address_mode_u: ImageAddressMode::Repeat, address_mode_v: ImageAddressMode::Repeat, ..ImageSamplerDescriptor::nearest() });
    img
}

/// Сколько раз текстура коры идёт по кругу ствола и сколько метров на один её повтор по высоте.
const BARK_AROUND: f32 = 2.0;
const BARK_TALL: f32 = 1.6;

/// Ветка или ствол: гранёный конус от `a` (радиус `ra`) до `c` (радиус `rc`).
fn limb(b: &mut Builder, a: Vec3, c: Vec3, ra: f32, rc: f32, sides: usize) {
    let axis = (c - a).normalize_or(Vec3::Y);
    let u = axis.any_orthonormal_vector();
    let v = u.cross(axis);
    let light = Vec3::new(0.35, 1.0, 0.25).normalize();
    for s in 0..sides {
        let (a0, a1) = (s as f32 / sides as f32 * TAU, (s + 1) as f32 / sides as f32 * TAU);
        let dir = |t: f32| u * t.cos() + v * t.sin();
        let (p00, p01) = (a + dir(a0) * ra, a + dir(a1) * ra);
        let (p10, p11) = (c + dir(a0) * rc, c + dir(a1) * rc);
        let n = dir((a0 + a1) * 0.5);
        let k = 0.5 + 0.5 * n.dot(light).max(0.0);
        let col = [
            BARK_DARK[0] + (BARK[0] - BARK_DARK[0]) * k,
            BARK_DARK[1] + (BARK[1] - BARK_DARK[1]) * k,
            BARK_DARK[2] + (BARK[2] - BARK_DARK[2]) * k,
        ];
        // Текстура коры: по кругу `BARK_AROUND` повторов, по высоте — по длине ветки.
        let (u0, u1) = (s as f32 / sides as f32 * BARK_AROUND, (s + 1) as f32 / sides as f32 * BARK_AROUND);
        let v1 = a.distance(c) / BARK_TALL;
        b.flat_uv(p00, p10, p11, col, [[u0, 0.0], [u0, v1], [u1, v1]]);
        b.flat_uv(p00, p11, p01, col, [[u0, 0.0], [u1, v1], [u1, 0.0]]);
    }
}

/// Комок листвы: 180 мелких граней (просьба 2026-12-16, было 80; 320 роняли FPS в лесу на треть). Крупные бугры держат прежний
/// неровный силуэт, мелкая неровность даёт граням разный наклон.
fn clump(b: &mut Builder, at: Vec3, r: f32, rng: &mut Rng) {
    let tone = rng.next();
    // Прежний комок тратит те же случайные числа: высота стволов в старых мирах не меняется.
    blob(&mut Builder::default(), rng, 1, at, Vec3::ONE, 0.22, None, [WHITE_UV; 3], |_, _| [0.0; 3]);
    let mut own = Rng::new((tone * 1e6) as u64 ^ ((at.x * 977.0) as i64 as u64) ^ ((at.y * 613.0) as i64 as u64) << 16);
    let bumps: [(Vec3, f32); 9] = std::array::from_fn(|_| {
        let d = Vec3::new(own.range(-1.0, 1.0), own.range(-0.8, 1.0), own.range(-1.0, 1.0)).normalize_or(Vec3::Y);
        (d, own.range(-0.16, 0.24))
    });
    leaf_ball(b, 2, at, Vec3::new(r, r * 0.78, r), &bumps, &mut own, leaf_palette(tone));
}

/// Гранёный ком листвы: икосфера (`sub` — мелкость граней), бугры `bumps` (куда, насколько) и мелкая дрожь.
pub fn leaf_ball(b: &mut Builder, sub: u32, at: Vec3, scale: Vec3, bumps: &[(Vec3, f32)], rng: &mut Rng, palette: impl Fn(f32, f32) -> [f32; 3]) {
    let (verts, tris) = super::models::ico(sub);
    let moved: Vec<Vec3> = verts
        .iter()
        .map(|v| {
            let big: f32 = bumps.iter().map(|(d, h)| h * ((v.dot(*d) - 0.45) / 0.55).clamp(0.0, 1.0)).sum();
            at + *v * scale * (1.0 + big + rng.range(-0.075, 0.075))
        })
        .collect();
    let light = Vec3::new(0.35, 1.0, 0.25).normalize();
    for t in tris {
        let (p, q, s) = (moved[t[0]], moved[t[1]], moved[t[2]]);
        let n = (q - p).cross(s - p).normalize_or(Vec3::Y);
        // Тон грани чуть гуляет, иначе соседние мелкие грани сливаются в одно пятно.
        b.flat_uv(p, q, s, palette(n.dot(light) + rng.range(-0.16, 0.16), n.y), [WHITE_UV; 3]);
    }
}

/// Ветка от точки ствола наружу и вверх, с комком листвы на конце.
#[allow(clippy::too_many_arguments)]
fn branch(trunk: &mut Builder, leaves: &mut Builder, from: Vec3, angle: f32, len: f32, rise: f32, r: f32, leaf: f32, rng: &mut Rng) -> Vec3 {
    let out = Vec3::new(angle.cos(), 0.0, angle.sin());
    let end = from + out * len + Vec3::Y * rise;
    limb(trunk, from, end, r, r * 0.55, 5);
    clump(leaves, end + Vec3::Y * leaf * 0.3, leaf, rng);
    end
}

/// Кроны подняты выше головы (просьба 2026-12-04: игрок терялся в листве).
pub fn maple(rng: &mut Rng, form: usize) -> Maple {
    let mut trunk = Builder::default();
    let mut leaves = Builder::default();
    let (height, r0, r1, hp) = match form {
        // Тонкий: высокий прямой ствол, узкая крона сверху.
        0 => {
            let h = rng.range(10.0, 13.0);
            let (r0, r1) = (0.22, 0.12);
            limb(&mut trunk, Vec3::ZERO, Vec3::Y * h, r0, r1, 6);
            let n = rng.range(4.0, 6.0) as usize;
            for i in 0..n {
                let t = i as f32 / n as f32;
                let a = rng.range(0.0, TAU);
                let off = Vec3::new(a.cos(), 0.0, a.sin()) * rng.range(0.2, 0.6) * (1.0 - t * 0.6);
                clump(&mut leaves, Vec3::Y * (h * (0.72 + 0.3 * t)) + off, rng.range(0.9, 1.25) * (1.0 - t * 0.35), rng);
            }
            (h, r0, r1, 1.0)
        }
        // Толстый, как дуб: короткий широкий ствол, толстые ветки, широкая круглая крона.
        1 => {
            let h = rng.range(7.0, 8.5);
            let (r0, r1) = (0.55, 0.36);
            limb(&mut trunk, Vec3::ZERO, Vec3::Y * h, r0, r1, 8);
            let n = rng.range(3.0, 5.0) as usize;
            let a0 = rng.range(0.0, TAU);
            for i in 0..n {
                let a = a0 + i as f32 / n as f32 * TAU + rng.range(-0.3, 0.3);
                let from = Vec3::Y * h * rng.range(0.6, 0.9);
                branch(&mut trunk, &mut leaves, from, a, rng.range(1.8, 2.6), rng.range(1.0, 1.8), 0.22, rng.range(1.5, 1.9), rng);
            }
            clump(&mut leaves, Vec3::Y * (h + 1.2), rng.range(2.0, 2.4), rng);
            for _ in 0..4 {
                let a = rng.range(0.0, TAU);
                let at = Vec3::Y * (h + rng.range(0.2, 1.4)) + Vec3::new(a.cos(), 0.0, a.sin()) * rng.range(1.2, 2.2);
                clump(&mut leaves, at, rng.range(1.3, 1.7), rng);
            }
            (h, r0, r1, 2.0)
        }
        // Широкий снизу, к верхушке тоньше: ярусы крон уменьшаются вверх.
        2 => {
            let h = rng.range(11.0, 13.0);
            let (r0, r1) = (0.42, 0.14);
            limb(&mut trunk, Vec3::ZERO, Vec3::Y * h, r0, r1, 7);
            let tiers = 5;
            for k in 0..tiers {
                let t = k as f32 / (tiers - 1) as f32;
                let y = h * (0.42 + 0.54 * t);
                let spread = 2.9 * (1.0 - t) + 0.2;
                let count = if k + 1 == tiers { 1 } else { (6.0 - 3.0 * t) as usize };
                let a0 = rng.range(0.0, TAU);
                for i in 0..count {
                    let a = a0 + i as f32 / count as f32 * TAU;
                    let at = Vec3::Y * y + Vec3::new(a.cos(), 0.0, a.sin()) * spread * if count == 1 { 0.0 } else { 0.75 };
                    if count > 1 && k < 2 {
                        limb(&mut trunk, Vec3::Y * (y - 0.4), at, 0.12, 0.06, 4);
                    }
                    clump(&mut leaves, at, (1.5 * (1.0 - t) + 0.7) * rng.range(0.9, 1.1), rng);
                }
            }
            (h, r0, r1, 1.6)
        }
        // Большой, с множеством веток: толстый высокий ствол, ветки в два яруса, огромная крона.
        _ => {
            let h = rng.range(12.0, 14.5);
            let (r0, r1) = (0.78, 0.40);
            limb(&mut trunk, Vec3::ZERO, Vec3::Y * h, r0, r1, 9);
            // Корни-упоры у земли.
            for i in 0..5 {
                let a = i as f32 / 5.0 * TAU + rng.range(-0.2, 0.2);
                let out = Vec3::new(a.cos(), 0.0, a.sin());
                limb(&mut trunk, Vec3::Y * 1.1 + out * 0.3, out * 1.3 - Vec3::Y * 0.1, 0.26, 0.1, 4);
            }
            let n = rng.range(7.0, 10.0) as usize;
            for i in 0..n {
                let a = i as f32 * 2.4 + rng.range(-0.2, 0.2);
                let low = i % 2 == 0;
                let from = Vec3::Y * h * if low { rng.range(0.45, 0.6) } else { rng.range(0.7, 0.9) };
                let len = if low { rng.range(3.2, 4.2) } else { rng.range(2.4, 3.2) };
                let end = branch(&mut trunk, &mut leaves, from, a, len, rng.range(1.4, 2.4), 0.3, rng.range(1.7, 2.2), rng);
                // Отросток с ещё одним комком.
                let side = a + rng.range(-0.9, 0.9);
                branch(&mut trunk, &mut leaves, end - Vec3::Y * 0.3, side, rng.range(1.0, 1.6), rng.range(0.5, 1.0), 0.14, rng.range(1.2, 1.6), rng);
            }
            clump(&mut leaves, Vec3::Y * (h + 1.5), rng.range(2.5, 3.0), rng);
            (h, r0, r1, 3.0)
        }
    };
    let sway_h = height + 3.0;
    Maple {
        // Колышется на ветру: ствол и листва по одной кривой, чтобы крона не отрывалась от веток,
        // листве чуть больше — она трепещет.
        trunk: trunk.build_sway(move |p, _| [MAPLE_SWAY * (p.y / sway_h).clamp(0.0, 1.0).powi(2), 0.0]),
        leaves: leaves.build_sway(move |p, _| [0.06 + MAPLE_SWAY * (p.y / sway_h).clamp(0.0, 1.0).powi(2), 0.0]),
        height,
        r0,
        r1,
        hp,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bigger_forms_are_tougher() {
        let mut rng = Rng::new(7);
        let hp: Vec<f32> = (0..FORMS).map(|f| maple(&mut rng, f).hp).collect();
        // Тонкий слабее всех, большой крепче всех.
        assert!(hp[0] < hp[2] && hp[2] < hp[1] && hp[1] < hp[3], "{hp:?}");
    }

    #[test]
    fn form_weights_cover_all() {
        assert_eq!(pick_form(0.0), 0);
        assert_eq!(pick_form(0.999), FORMS - 1);
        assert!((FORM_WEIGHTS.iter().sum::<f32>() - 1.0).abs() < 1e-5);
    }

    #[test]
    fn amber_forest_grows_maples_not_palms() {
        use crate::world::terrain::{self, Biome};
        let _seed = terrain::lock_seed(12345);
        let (ax, az) = terrain::amber_point(0, 300.0);
        assert_eq!(terrain::biome_at(ax, az), Biome::Amber);
        assert_eq!(terrain::biome_at(0.0, 0.0), Biome::Dream);
        // Лес начинается ближе к центру и там сплошная суша.
        let (nx, nz) = terrain::amber_point(0, 150.0);
        assert_eq!(terrain::biome_at(nx, nz), Biome::Amber);
        assert!(terrain::surface_y(nx, nz) > crate::world::SEA_LEVEL as f32 + 1.0);
        let mid = IVec2::new((ax / 32.0) as i32, (az / 32.0) as i32);
        let (mut maples, mut palms) = (0, 0);
        for cx in -2..2 {
            for cz in -2..2 {
                for p in super::super::plan_chunk(mid + IVec2::new(cx, cz)) {
                    if p.kind == super::super::Kind::Palm {
                        if super::super::is_maple(p.variant) {
                            maples += 1
                        } else if terrain::amber_weight(p.pos.x, p.pos.z) > 0.97 {
                            // У кромки леса пальмы бывают, в глубине — нет.
                            palms += 1
                        }
                    }
                }
            }
        }
        println!("клёнов {maples}, пальм {palms}, высота {:.1}", terrain::surface_y(ax, az));
        assert!(maples > 20, "клёнов {maples}");
        assert_eq!(palms, 0);
    }
}
