//! Лица фигур (Prerelease 4.3, этап 2, docs/archive/PRERELEASE_PART4_3_EN.md §3).
//!
//! Лицо — выпуклая «наклейка» на голове (`patch_mesh`, кусок сферы чуть больше головы) с пиксельной
//! картинкой 32×32, нарисованной кодом (`draw`), ближайший пиксель и маска прозрачности, как вся игра.
//! Висит на суставе шеи (`avatar::spawn_rig`), поэтому поворачивается с головой.
//!
//! Что видно — `FaceKey`: выбранное лицо (`FACES` вариантов, `NAMES`) и временные реакции поверх.
//! Приоритет реакций (`want`): смерть и удар → глаза крестиком (`x_eyes`), они важнее всего;
//! окружение → метки (`marks`: в Дюнах скобочки под глазами от солнца), они не мешают крестику.
//! Новую реакцию окружения добавлять в `marks_at` (или новым полем `FaceKey` со своим рисунком) —
//! выбранное лицо при этом не трогается, реакции только накладываются.
//!
//! Смена вида — короткое моргание (`FaceAnim`): наклейка сжимается по высоте, на середине меняется
//! картинка, раскрывается обратно. Материалы и картинки — по ключу, общие для всех фигур (`FaceAssets`).
//! По сети идёт только номер лица (`Peer::face`); удар и смерть — уже в `Pose`, Дюны каждый считает
//! сам по месту фигуры.

use crate::world::terrain::{self, Biome};
use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use std::collections::HashMap;

/// Сколько лиц на выбор и их названия (для окна).
pub const FACES: u8 = 7;
pub const NAMES: [&str; FACES as usize] = ["Точки", "Улыбка", "Радость", "Сонный", "Удивление", "Хитрый", "Котик"];
/// Сторона картинки, пиксели.
const SIZE: i32 = 32;
/// Наклейка: на сколько больше головы и сколько охватывает (рад по горизонтали и вертикали от центра).
const LIFT: f32 = 0.006;
const SPAN_X: f32 = 0.95;
const SPAN_Y: f32 = 0.8;
/// Глаза: левый и правый столбцы (ширина 2), строка середины.
const EYE_L: i32 = 10;
const EYE_R: i32 = 20;
const EYE_Y: i32 = 13;
/// Моргание при смене вида (половина, с) и сколько держится крестик после удара.
const BLINK_HALF: f32 = 0.06;
pub const HURT_SECS: f32 = 0.7;

const INK: [u8; 4] = [16, 16, 20, 255];
/// Метки в Дюнах — светлее и теплее глаз, тонкие: заметны, но не спорят с лицом.
const MARK: [u8; 4] = [92, 52, 34, 255];

/// Что нарисовано на лице.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct FaceKey {
    pub face: u8,
    pub x_eyes: bool,
    pub marks: bool,
}

/// Реакции окружения: метки под глазами. Сейчас — Дюны (солнце и песок).
pub fn marks_at(pos: Vec3) -> bool {
    terrain::biome_at(pos.x, pos.z) == Biome::Dunes
}

/// Что показать сейчас: выбранное лицо и реакции поверх по приоритету.
pub fn want(face: u8, dead: bool, hurt: bool, pos: Vec3) -> FaceKey {
    FaceKey { face: face % FACES, x_eyes: dead || hurt, marks: !dead && marks_at(pos) }
}

/// Номер лица из сети или файла — в пределах.
pub fn clamp(face: u8) -> u8 {
    face % FACES
}

/// Картинка лица: RGBA, строки сверху вниз.
pub fn draw(key: FaceKey) -> Vec<[u8; 4]> {
    let mut px = vec![[0u8; 4]; (SIZE * SIZE) as usize];
    let mut put = |x: i32, y: i32, c: [u8; 4]| {
        if (0..SIZE).contains(&x) && (0..SIZE).contains(&y) {
            px[(y * SIZE + x) as usize] = c;
        }
    };
    let line = |put: &mut dyn FnMut(i32, i32, [u8; 4]), (x0, y0): (i32, i32), (x1, y1): (i32, i32), c: [u8; 4]| {
        let n = (x1 - x0).abs().max((y1 - y0).abs()).max(1);
        for i in 0..=n {
            put(x0 + (x1 - x0) * i / n, y0 + (y1 - y0) * i / n, c);
        }
    };
    let face = key.face % FACES;
    for (k, ex) in [EYE_L, EYE_R].into_iter().enumerate() {
        if key.x_eyes {
            line(&mut put, (ex - 1, EYE_Y - 2), (ex + 2, EYE_Y + 1), INK);
            line(&mut put, (ex + 2, EYE_Y - 2), (ex - 1, EYE_Y + 1), INK);
            continue;
        }
        match (face, k) {
            // Радость: ^ ^
            (2, _) => {
                line(&mut put, (ex - 1, EYE_Y + 1), (ex, EYE_Y - 1), INK);
                line(&mut put, (ex + 1, EYE_Y - 1), (ex + 2, EYE_Y + 1), INK);
            }
            // Сонный: черта.
            (3, _) => line(&mut put, (ex - 1, EYE_Y), (ex + 2, EYE_Y), INK),
            // Удивление: круглые глаза.
            (4, _) => {
                for (dx, dy) in [(0, -1), (1, -1), (-1, 0), (0, 0), (1, 0), (2, 0), (-1, 1), (0, 1), (1, 1), (2, 1), (0, 2), (1, 2)] {
                    put(ex + dx, EYE_Y - 1 + dy, INK);
                }
            }
            // Хитрый: правый глаз подмигивает.
            (5, 1) => {
                line(&mut put, (ex - 1, EYE_Y), (ex + 2, EYE_Y), INK);
                put(ex - 1, EYE_Y - 1, INK);
            }
            // Остальные: вертикальные овалы, как значок игрока.
            _ => {
                for dy in -2..=1 {
                    put(ex, EYE_Y + dy, INK);
                    put(ex + 1, EYE_Y + dy, INK);
                }
            }
        }
    }
    let mouth: &[(i32, i32)] = match face {
        1 => &[(12, 19), (13, 20), (14, 21), (15, 21), (16, 21), (17, 21), (18, 20), (19, 19)],
        2 => &[(12, 19), (13, 19), (14, 19), (15, 19), (16, 19), (17, 19), (18, 19), (19, 19), (13, 20), (14, 20), (15, 20), (16, 20), (17, 20), (18, 20), (14, 21), (15, 21), (16, 21), (17, 21)],
        3 => &[(15, 20), (16, 20)],
        4 => &[(15, 19), (16, 19), (14, 20), (17, 20), (14, 21), (17, 21), (15, 22), (16, 22)],
        5 => &[(13, 21), (14, 21), (15, 21), (16, 21), (17, 20), (18, 19)],
        6 => &[(12, 19), (13, 20), (14, 20), (15, 19), (16, 19), (17, 20), (18, 20), (19, 19)],
        _ => &[],
    };
    for (x, y) in mouth {
        put(*x, *y, INK);
    }
    if key.marks {
        // «( )» под каждым глазом: маленькая дуга-скобка, повёрнутая вниз.
        for ex in [EYE_L, EYE_R] {
            for (dx, dy) in [(-1, 16), (0, 17), (1, 17), (2, 16)] {
                put(ex + dx, dy, MARK);
            }
        }
    }
    px
}

pub fn image(key: FaceKey) -> Image {
    let data: Vec<u8> = draw(key).into_iter().flatten().collect();
    let mut img = Image::new(
        Extent3d { width: SIZE as u32, height: SIZE as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    img.sampler = ImageSampler::nearest();
    img
}

/// Кусок сферы радиуса `r` спереди (−Z), центр — в начале координат. UV: картинка целиком.
pub fn patch_mesh(r: f32) -> Mesh {
    let (nx, ny) = (14, 12);
    let r = r + LIFT;
    let mut pos = Vec::new();
    let mut nrm = Vec::new();
    let mut uv = Vec::new();
    for j in 0..=ny {
        for i in 0..=nx {
            let (u, v) = (i as f32 / nx as f32, j as f32 / ny as f32);
            let (a, e) = ((u * 2.0 - 1.0) * SPAN_X, (1.0 - v * 2.0) * SPAN_Y);
            let d = Vec3::new(a.sin() * e.cos(), e.sin(), -a.cos() * e.cos());
            pos.push((d * r).to_array());
            nrm.push(d.to_array());
            uv.push([u, v]);
        }
    }
    let mut idx = Vec::new();
    let w = nx + 1;
    for j in 0..ny {
        for i in 0..nx {
            let a = j * w + i;
            // Снаружи (со стороны −Z) обход против часовой.
            idx.extend([a, a + w, a + 1, a + 1, a + w, a + w + 1]);
        }
    }
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nrm)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_indices(Indices::U32(idx))
}

/// Наклейка лица и картинки/материалы по ключу.
#[derive(Resource)]
pub struct FaceAssets {
    pub mesh: Handle<Mesh>,
    images: HashMap<FaceKey, Handle<Image>>,
    mats: HashMap<FaceKey, Handle<StandardMaterial>>,
}

impl FaceAssets {
    pub fn image(&mut self, key: FaceKey, images: &mut Assets<Image>) -> Handle<Image> {
        self.images.entry(key).or_insert_with(|| images.add(image(key))).clone()
    }

    pub fn material(&mut self, key: FaceKey, images: &mut Assets<Image>, mats: &mut Assets<StandardMaterial>) -> Handle<StandardMaterial> {
        if let Some(m) = self.mats.get(&key) {
            return m.clone();
        }
        let tex = self.image(key, images);
        let m = mats.add(StandardMaterial {
            base_color_texture: Some(tex),
            alpha_mode: AlphaMode::Mask(0.5),
            perceptual_roughness: 0.85,
            reflectance: 0.2,
            cull_mode: None,
            ..default()
        });
        self.mats.insert(key, m.clone());
        m
    }
}

pub struct FacePlugin;

impl Plugin for FacePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PreStartup, setup);
    }
}

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>) {
    commands.insert_resource(FaceAssets { mesh: meshes.add(patch_mesh(super::avatar_mesh::HEAD_R)), images: HashMap::new(), mats: HashMap::new() });
}

/// Смена вида морганием и таймер крестика после удара.
#[derive(Clone, Copy, Debug)]
pub struct FaceAnim {
    pub shown: FaceKey,
    t: Option<f32>,
    pub hurt: f32,
}

impl FaceAnim {
    pub fn new(shown: FaceKey) -> Self {
        Self { shown, t: None, hurt: 0.0 }
    }

    /// Удар: крестик на `HURT_SECS`.
    pub fn hit(&mut self) {
        self.hurt = HURT_SECS;
    }

    pub fn hurting(&self) -> bool {
        self.hurt > 0.0
    }

    /// Шаг: что поставить сейчас (если пора сменить картинку) и сжатие по высоте (1 — обычное).
    pub fn step(&mut self, want: FaceKey, dt: f32) -> (Option<FaceKey>, f32) {
        self.hurt = (self.hurt - dt).max(0.0);
        if self.t.is_none() && want != self.shown {
            self.t = Some(0.0);
        }
        let Some(t) = self.t else {
            return (None, 1.0);
        };
        let t = t + dt;
        let mut swap = None;
        if t >= BLINK_HALF && self.shown != want {
            self.shown = want;
            swap = Some(want);
        }
        let k = (t / (2.0 * BLINK_HALF)).min(1.0);
        self.t = if t >= 2.0 * BLINK_HALF {
            // За время моргания захотелось другое — моргнуть ещё раз.
            (self.shown != want).then_some(0.0)
        } else {
            Some(t)
        };
        (swap, 1.0 - 0.85 * (k * std::f32::consts::PI).sin())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inked(key: FaceKey) -> usize {
        draw(key).iter().filter(|p| p[3] > 0).count()
    }

    #[test]
    fn faces_differ_and_reactions_overlay() {
        let mut seen = Vec::new();
        for f in 0..FACES {
            let base = FaceKey { face: f, ..default() };
            let img = draw(base);
            assert!(inked(base) >= 10, "лицо {f}");
            assert!(!seen.contains(&img), "лицо {f} повторяет другое");
            seen.push(img.clone());
            // Крестик меняет только глаза, метки только добавляют пиксели.
            let x = draw(FaceKey { x_eyes: true, ..base });
            assert_ne!(x, img);
            let marks = draw(FaceKey { marks: true, ..base });
            assert!(img.iter().zip(&marks).all(|(a, b)| a[3] == 0 || a == b));
            assert!(inked(FaceKey { marks: true, ..base }) > inked(base));
        }
        assert_eq!(clamp(FACES + 2), 2);
    }

    #[test]
    fn dead_beats_dunes_marks() {
        let far = Vec3::new(0.0, 20.0, 0.0);
        assert_eq!(want(1, true, false, far), FaceKey { face: 1, x_eyes: true, marks: false });
        assert_eq!(want(9, false, true, far).face, 9 % FACES);
    }

    #[test]
    fn blink_swaps_in_the_middle_and_settles() {
        let a = FaceKey::default();
        let b = FaceKey { x_eyes: true, ..a };
        let mut anim = FaceAnim::new(a);
        assert_eq!(anim.step(a, 0.016), (None, 1.0));
        let (s, k) = anim.step(b, 0.03);
        assert!(s.is_none() && k < 1.0);
        let (s, _) = anim.step(b, 0.04);
        assert_eq!(s, Some(b));
        let (s, k) = anim.step(b, 0.1);
        assert!(s.is_none() && (k - 1.0).abs() < 1e-3);
        assert_eq!(anim.step(b, 0.016), (None, 1.0));
        anim.hit();
        assert!(anim.hurting());
        anim.step(b, HURT_SECS + 0.01);
        assert!(!anim.hurting());
    }

    #[test]
    fn patch_has_no_nan_and_faces_forward() {
        use bevy::mesh::VertexAttributeValues;
        let m = patch_mesh(0.2);
        let Some(VertexAttributeValues::Float32x3(p)) = m.attribute(Mesh::ATTRIBUTE_POSITION) else { panic!() };
        assert!(p.iter().flatten().all(|v| v.is_finite()));
        assert!(p.iter().all(|v| v[2] < 0.0), "наклейка спереди, в −Z");
    }
}
