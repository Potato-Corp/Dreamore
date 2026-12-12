//! CrystalPlugin: пиксельные кристаллы (этап 3 промпта «Pixel-art 3D», docs/archive/PIXEL-PROMPT.md).
//!
//! * Генератор друз `Crystals::spawn(вид, зерно, место, Env, подставка)`: 3–7 шестигранных
//!   (иногда восьмигранных) призм с острыми кончиками, наклон до 25°, самая высокая в середине;
//!   опал — капля на тумбе; висмут — ступенчатые «лесенки». Плоские грани.
//! * `CrystalMat` (шейдер `assets/shaders/crystal_pixel.wesl`): ступени палитры по граням, полосы
//!   света с дизерингом, свечение к кончику, ободок, перелив опала и висмута, бегущий блик.
//! * Искры «+» (`CrystalSparkles`): пул билбордов внутри маленькой картинки, кадры
//!   точка → 3x3 → 5x5 (→ 7x7) → … → точка, ступенчато; позиция прижата к пикселю экрана,
//!   размер — ровно в пиксели картинки на любом расстоянии. F5 выключает.
//!
//! Виды, цвета и все ручки — `assets/config/crystals.ron` (перечитывается на ходу).
//! Камере, для которой считаются искры, нужен компонент `CrystalView`.

pub mod outcrops;

use crate::pixel::PixelSettings;
use crate::pixel_material::{Axis, MaterialDef, Pattern, PixelMat, PixelMaterials};
use bevy::asset::RenderAssetUsages;
use bevy::ecs::system::SystemParam;
use bevy::mesh::{PrimitiveTopology, VertexAttributeValues};
use bevy::pbr::{ExtendedMaterial, MaterialExtension, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, Extent3d, ShaderType, TextureDimension, TextureFormat};
use bevy::shader::ShaderRef;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::f32::consts::PI;
use std::time::SystemTime;

// ---------- материал ----------

/// Раскладка совпадает со `struct Crystal` в crystal_pixel.wesl (описание полей — там).
#[derive(Clone, Debug, Default, ShaderType)]
pub struct CrystalUniform {
    pub a: Vec4,
    pub b: Vec4,
    pub c: Vec4,
    pub d: Vec4,
    pub fog_color: Vec4,
    pub rim: Vec4,
    pub ramp: [Vec4; 4],
    pub iris: [Vec4; 8],
    pub e: Vec4,
    pub ramp2: [Vec4; 4],
    pub f: Vec4,
    pub ramp3: [Vec4; 4],
    pub g: Vec4,
    pub h: Vec4,
    /// x: число цветов полос (0 — нет), y: повторов, z: волнистость, w: клетка вспышек.
    pub i: Vec4,
}

#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub struct CrystalSurface {
    #[uniform(100)]
    pub u: CrystalUniform,
}

impl MaterialExtension for CrystalSurface {
    fn fragment_shader() -> ShaderRef {
        "shaders/crystal_pixel.wesl".into()
    }
}

pub type CrystalMat = ExtendedMaterial<StandardMaterial, CrystalSurface>;

// ---------- настройки ----------

#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    /// Друза призм (иглы, лезвия, мечи — через slim/length/flat/sides).
    Prism,
    /// Капли опала: большая и две поменьше по плоским бокам.
    Opal,
    /// Воронки висмута: ступеньки уходят вглубь.
    Bismuth,
    /// Окатанные камни (лабрадорит в стене, тигровый глаз).
    Rounded,
    /// Сколотый самородок с крупными плоскими сколами.
    Nugget,
    /// Половинка жеоды: чёрная корка, белый слой, кристаллы внутри.
    Geode,
    /// Натёчные пузыри с кольцами (малахит, родохрозит).
    Bubbles,
    /// Корка мелких кристалликов на глыбе (уваровит).
    Crust,
    /// Срез-пластина стоймя с полосами (родохрозит — кольца, флюорит — слои).
    Slab,
    /// Один овал, плоской стороной к зрителю; кольца вокруг середины (радужный обсидиан).
    Egg,
    /// Комок из плотных столбиков (аурипигмент).
    Columns,
    /// Выход руды (`outcrops.rs`): форму задаёт минерал, не этот список.
    Outcrop,
}

/// Размеры и число кусков друзы.
#[derive(Clone, Copy, Debug)]
pub struct Form {
    pub count: (u32, u32),
    pub tilt: f32,
    pub tip: f32,
    pub size: f32,
    pub slim: f32,
    pub length: f32,
    pub flat: f32,
    pub sides: u32,
    /// Размер подставки (множитель) и насколько кристалл утоплен в неё (м).
    pub base_size: f32,
    pub sink: f32,
    /// У среза полосы по высоте (слои), а не кольцами.
    pub layers: bool,
}

impl Default for Form {
    fn default() -> Self {
        Self { count: (4, 6), tilt: 1.0, tip: 1.0, size: 1.0, slim: 1.0, length: 1.0, flat: 1.0, sides: 0, base_size: 1.0, sink: 0.0, layers: false }
    }
}

#[derive(Deserialize, Clone, Debug)]
pub struct KindDef {
    pub shape: Shape,
    /// 4 ступени от тёмной нижней грани до светлой верхней.
    pub ramp: Vec<String>,
    pub rim: String,
    /// Ниже этой ступени (0..3) кристалл не темнеет.
    #[serde(default)]
    pub glow: f32,
    /// Материал подставки из materials.ron (у жеоды — корка).
    #[serde(default)]
    pub base: Option<String>,
    #[serde(default = "one_one")]
    pub count: (u32, u32),
    /// Цвета перелива (до 8). У вспышек (flash): 0 — основной, 1 — второй, 2 — край пятна, 3 — редкая середина.
    #[serde(default)]
    pub iris: Vec<String>,
    #[serde(default)]
    pub iris_mix: f32,
    /// Пятнистость перелива по месту (опал — пятна, висмут — 0: цвет меняется по граням целиком).
    #[serde(default)]
    pub iris_spots: f32,
    /// Насколько оттенок зависит от угла взгляда.
    #[serde(default = "one")]
    pub iris_view: f32,
    /// Вторая палитра: нижняя зона (аметрин), полосы колец (малахит), часть кусков (аурипигмент),
    /// тёплый свет (александрит).
    #[serde(default)]
    pub ramp2: Vec<String>,
    /// Граница зоны ramp2 (0..1, 0 — нет) и ширина перехода.
    #[serde(default)]
    pub zone: f32,
    #[serde(default = "zone_width")]
    pub zone_width: f32,
    /// Третья палитра ниже `zone2` (флюорит: три этажа).
    #[serde(default)]
    pub ramp3: Vec<String>,
    #[serde(default)]
    pub zone2: f32,
    /// Зона по высоте (false) или по диагонали друзы (true, азурмалахит: два минерала рядом).
    #[serde(default)]
    pub zone_diagonal: bool,
    /// Вспышки под углом (лабрадоресценция): ширина «окна» угла (0 — нет) и доля светящихся клеток.
    #[serde(default)]
    pub flash: f32,
    #[serde(default = "flash_fill")]
    pub flash_fill: f32,
    /// Кольца ramp2 по высоте пузыря (малахит): сколько колец.
    #[serde(default)]
    pub rings: f32,
    /// «Кошачий глаз»: ширина бегущей полоски (0 — нет) и частота шелковистых волокон.
    #[serde(default)]
    pub cat_eye: f32,
    #[serde(default)]
    pub fibers: f32,
    /// Александрит: в тёплом свете (факел, солнце) — палитра ramp2.
    #[serde(default)]
    pub alexandrite: bool,
    /// Доля кусков с палитрой ramp2 (аурипигмент и реальгар в одной друзе).
    #[serde(default)]
    pub piece_split: f32,
    /// Своё внутреннее свечение к кончику (иначе общее inner_glow).
    #[serde(default)]
    pub inner: Option<f32>,
    /// Тёмный контур цветом самой тёмной ступени.
    #[serde(default = "yes")]
    pub outline: bool,
    /// Два цвета вкраплений рудоносного камня (иначе ramp[1], ramp[2]).
    #[serde(default)]
    pub ore: Vec<String>,
    #[serde(default = "white")]
    pub sparkle: String,
    /// Множитель частоты искр.
    #[serde(default = "one")]
    pub sparkle_k: f32,
    #[serde(default = "white")]
    pub light: String,
    // Форма призм.
    #[serde(default = "one")]
    pub tilt: f32,
    #[serde(default = "one")]
    pub tip: f32,
    #[serde(default = "one")]
    pub size: f32,
    #[serde(default = "one")]
    pub slim: f32,
    #[serde(default = "one")]
    pub length: f32,
    #[serde(default = "one")]
    pub flat: f32,
    #[serde(default)]
    pub sides: u32,
    /// Полосы (до 8 цветов) по высоте куска: кольца малахита, слои флюорита, круги обсидиана.
    /// `band_repeat` — сколько раз список повторяется, `zig` — волнистость границ.
    #[serde(default)]
    pub bands: Vec<String>,
    #[serde(default = "one")]
    pub band_repeat: f32,
    #[serde(default = "zig")]
    pub zig: f32,
    /// Размер клетки пятен вспышек в текселях (1 — зерно, как у уваровита).
    #[serde(default = "three")]
    pub flash_cell: f32,
    #[serde(default = "one")]
    pub base_size: f32,
    #[serde(default)]
    pub sink: f32,
    #[serde(default)]
    pub layers: bool,
    /// Материал слоя жеоды (иначе белый geode_band).
    #[serde(default)]
    pub band: Option<String>,
}

fn zig() -> f32 {
    0.05
}
fn three() -> f32 {
    3.0
}

impl KindDef {
    pub fn form(&self) -> Form {
        Form {
            count: self.count,
            tilt: self.tilt,
            tip: self.tip,
            size: self.size,
            slim: self.slim,
            length: self.length,
            flat: self.flat,
            sides: self.sides,
            base_size: self.base_size,
            sink: self.sink,
            layers: self.layers,
        }
    }
}

fn one_one() -> (u32, u32) {
    (1, 1)
}
fn white() -> String {
    "#ffffff".into()
}
fn one() -> f32 {
    1.0
}
fn yes() -> bool {
    true
}
fn zone_width() -> f32 {
    0.3
}
fn flash_fill() -> f32 {
    0.7
}

#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct CrystalConfig {
    pub light_scale: f32,
    pub dither_scale: f32,
    pub mine_light: f32,
    pub outdoor_fog: String,
    pub inner_glow: f32,
    pub rim_strength: f32,
    pub glint_width: f32,
    pub glint_period: (f32, f32),
    pub glint_strength: f32,
    pub iris_speed: f32,
    /// Толщина контура (м) и во сколько раз он темнее самой тёмной ступени.
    pub outline_width: f32,
    pub outline_dark: f32,
    pub sparkle_rate: (f32, f32),
    pub sparkle_near: f32,
    pub sparkle_near_boost: f32,
    pub sparkle_cull: f32,
    pub sparkle_cap: usize,
    pub sparkle_life: (f32, f32),
    pub sparkle_big: f32,
    pub sparkle_dot: f32,
    pub mine_glow_intensity: f32,
    pub mine_glow_range: f32,
    pub kinds: BTreeMap<String, KindDef>,
}

impl Default for CrystalConfig {
    fn default() -> Self {
        Self {
            light_scale: 1.0,
            dither_scale: 0.5,
            mine_light: 2.5,
            outdoor_fog: "#a8dcf0".into(),
            inner_glow: 1.0,
            rim_strength: 0.7,
            glint_width: 0.09,
            glint_period: (2.0, 5.0),
            glint_strength: 0.75,
            iris_speed: 0.2,
            outline_width: 0.008,
            outline_dark: 0.6,
            sparkle_rate: (1.0, 3.0),
            sparkle_near: 3.0,
            sparkle_near_boost: 2.5,
            sparkle_cull: 25.0,
            sparkle_cap: 192,
            sparkle_life: (0.35, 0.9),
            sparkle_big: 0.1,
            sparkle_dot: 0.3,
            mine_glow_intensity: 3000.0,
            mine_glow_range: 3.0,
            kinds: BTreeMap::new(),
        }
    }
}

const CONFIG: &str = "config/crystals.ron";

/// Все минералы (только настоящие; вымышленные — потом, с сюжетом и биомами).
pub const GEMS: [&str; 29] = [
    "amethyst", "aquamarine", "peridot", "rose", "topaz", "ametrine", "opal", "bismuth", "labradorite",
    "black_opal", "alexandrite", "fluorite", "malachite", "tigers_eye", "crocoite", "stibnite", "azurmalachite",
    "cinnabar", "rhodochrosite", "kyanite", "orpiment", "realgar", "dioptase", "celestite", "uvarovite", "kunzite",
    "spodumene", "spodumene_pink", "rainbow_obsidian",
];

impl CrystalConfig {
    pub fn load() -> Self {
        let path = crate::assets_dir().join(CONFIG);
        match std::fs::read_to_string(&path).map(|t| ron::from_str::<CrystalConfig>(&t)) {
            Ok(Ok(c)) => c,
            Ok(Err(e)) => {
                warn!("{}: {e}", path.display());
                Self::default()
            }
            Err(e) => {
                warn!("{}: {e}", path.display());
                Self::default()
            }
        }
    }
}

/// Где стоит друза: снаружи (туман цвета неба) или в шахте (туман чёрный, свет слабее,
/// своя цветная лампа).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Env {
    Outdoor,
    Mine,
}

fn hex(s: &str) -> Srgba {
    Srgba::hex(s).unwrap_or(Srgba::rgb(1.0, 0.0, 1.0))
}

fn linear(c: Srgba) -> Vec4 {
    let l = LinearRgba::from(c);
    Vec4::new(l.red, l.green, l.blue, 1.0)
}

/// Палитра из 4 цветов; недостающие — из `fallback`.
fn ramp4(list: &[String], fallback: [Vec4; 4]) -> [Vec4; 4] {
    let mut r = fallback;
    for (i, h) in list.iter().take(4).enumerate() {
        r[i] = linear(hex(h));
    }
    r
}

/// Выданные материалы кристаллов, контуров и картинки искр; переписываются при смене настроек.
#[derive(Resource, Default)]
pub struct CrystalMaterials {
    pub config: CrystalConfig,
    made: Vec<(Handle<CrystalMat>, String, Env)>,
    dirty: bool,
    /// Материалы искр вида: размеры 1, 3, 5, 7, 9 пикселей.
    sparkle: BTreeMap<String, [Handle<StandardMaterial>; 5]>,
    outline: BTreeMap<String, Handle<StandardMaterial>>,
}

impl CrystalMaterials {
    /// У вида своя форма с витрины (жеода, опал, висмут, пластина…), а не обычная друза призм.
    pub fn own_shape(&self, kind: &str) -> bool {
        self.config.kinds.get(kind).is_some_and(|k| !matches!(k.shape, Shape::Prism | Shape::Outcrop))
    }

    pub fn get(&mut self, assets: &mut Assets<CrystalMat>, s: &PixelSettings, kind: &str, env: Env) -> Handle<CrystalMat> {
        if let Some((h, _, _)) = self.made.iter().find(|(_, k, e)| k == kind && *e == env) {
            return h.clone();
        }
        let h = assets.add(CrystalMat {
            base: StandardMaterial {
                base_color: Color::WHITE,
                perceptual_roughness: 1.0,
                metallic: 0.0,
                reflectance: 0.0,
                ..default()
            },
            extension: CrystalSurface { u: self.uniform(s, kind, env) },
        });
        self.made.push((h.clone(), kind.to_string(), env));
        h
    }

    /// Материал контура: без света, рисуется изнанкой (inverted hull).
    fn outline_mat(&mut self, mats: &mut Assets<StandardMaterial>, kind: &str, color: Srgba) -> Handle<StandardMaterial> {
        self.outline
            .entry(kind.to_string())
            .or_insert_with(|| {
                mats.add(StandardMaterial {
                    base_color: color.into(),
                    unlit: true,
                    fog_enabled: false,
                    cull_mode: Some(bevy::render::render_resource::Face::Front),
                    ..default()
                })
            })
            .clone()
    }

    fn uniform(&self, s: &PixelSettings, kind: &str, env: Env) -> CrystalUniform {
        let c = &self.config;
        let Some(k) = c.kinds.get(kind) else {
            // Неизвестный вид — ярко-малиновый, сразу видно.
            return CrystalUniform { ramp: [Vec4::new(1.0, 0.0, 1.0, 1.0); 4], b: Vec4::new(1.0, 3.0, 0.0, 0.0), ..default() };
        };
        let flags = (s.texel_snap as u32) | ((s.light_banding as u32) << 1) | ((s.fog as u32) << 2) | ((s.dither as u32) << 3);
        let light = c.light_scale * if env == Env::Mine { c.mine_light } else { 1.0 };
        let fog = if env == Env::Mine { "#000000" } else { c.outdoor_fog.as_str() };
        let ramp = ramp4(&k.ramp, [Vec4::ONE; 4]);
        // Полосы и перелив пользуются одним массивом цветов.
        let colors = if k.bands.is_empty() { &k.iris } else { &k.bands };
        let mut iris = [ramp[2]; 8];
        for (i, h) in colors.iter().take(8).enumerate() {
            iris[i] = linear(hex(h));
        }
        let iris_n = k.iris.len().clamp(1, 8) as f32;
        let iris_mix = if k.iris.is_empty() { 0.0 } else { k.iris_mix };
        let has2 = k.ramp2.len() >= 4;
        let has3 = k.ramp3.len() >= 4;
        CrystalUniform {
            a: Vec4::new(s.texel_density, s.light_bands as f32, s.dither_strength * c.dither_scale, flags as f32),
            b: Vec4::new(light, k.glow, k.inner.unwrap_or(c.inner_glow), iris_mix),
            c: Vec4::new(c.glint_width, c.glint_period.0, c.glint_period.1, c.glint_strength),
            d: Vec4::new(s.fog_start, s.fog_end, c.rim_strength, c.iris_speed),
            fog_color: linear(hex(fog)),
            rim: linear(hex(&k.rim)),
            ramp,
            iris,
            e: Vec4::new(k.iris_spots, k.iris_view, if has2 { k.zone } else { 0.0 }, if k.flash > 0.0 { 1.0 } else { 0.0 }),
            ramp2: ramp4(&k.ramp2, ramp),
            f: Vec4::new(k.zone_width, k.flash, iris_n, k.flash_fill),
            ramp3: ramp4(&k.ramp3, ramp),
            g: Vec4::new(
                if has3 { k.zone2 } else { 0.0 },
                if has2 { k.rings } else { 0.0 },
                k.cat_eye,
                k.zone_diagonal as u32 as f32,
            ),
            h: Vec4::new(
                (k.alexandrite && has2) as u32 as f32,
                (env == Env::Outdoor) as u32 as f32,
                k.fibers,
                if has2 { k.piece_split } else { 0.0 },
            ),
            i: Vec4::new(k.bands.len().min(8) as f32, k.band_repeat, k.zig, k.flash_cell.max(1.0)),
        }
    }
}

// ---------- меши ----------

/// Маленький детерминированный генератор (xorshift).
struct Rng(u32);

impl Rng {
    fn new(seed: u32) -> Self {
        Self(seed.wrapping_mul(2_654_435_761).max(1))
    }
    fn f(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / (1u32 << 24) as f32
    }
    fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.f()
    }
}

/// Треугольники с плоскими гранями; t — высота вдоль кристалла для свечения к кончику.
#[derive(Default)]
struct Buf {
    p: Vec<Vec3>,
    t: Vec<f32>,
    /// Случайное число куска (кристалла, ступеньки) у каждой вершины: свой оттенок перелива.
    piece: Vec<f32>,
    /// Точка, от которой вершина выдавливается наружу для контура.
    ctr: Vec<Vec3>,
    cur: f32,
    /// Центры граней и нормали наружу — места для искр.
    spots: Vec<(Vec3, Vec3)>,
}

impl Buf {
    /// Треугольник лицом наружу от `center` (для выпуклых кусков).
    fn tri(&mut self, center: Vec3, v: [(Vec3, f32); 3]) {
        let mid = (v[0].0 + v[1].0 + v[2].0) / 3.0;
        self.push(mid - center, center, v);
    }

    /// Треугольник лицом в сторону `dir` (вогнутые места: ступеньки воронки, внутренность жеоды).
    fn tri_n(&mut self, dir: Vec3, v: [(Vec3, f32); 3]) {
        let mid = (v[0].0 + v[1].0 + v[2].0) / 3.0;
        self.push(dir, mid - dir.normalize_or_zero() * 0.05, v);
    }

    fn push(&mut self, dir: Vec3, ctr: Vec3, v: [(Vec3, f32); 3]) {
        let [mut a, b, mut c] = v;
        let n = (b.0 - a.0).cross(c.0 - a.0);
        if n.length_squared() < 1e-12 {
            return;
        }
        if n.dot(dir) < 0.0 {
            std::mem::swap(&mut a, &mut c);
        }
        let n = (b.0 - a.0).cross(c.0 - a.0).normalize();
        for (p, t) in [a, b, c] {
            self.p.push(p);
            self.t.push(t);
            self.piece.push(self.cur);
            self.ctr.push(ctr);
        }
        self.spots.push(((a.0 + b.0 + c.0) / 3.0, n));
    }

    fn quad(&mut self, center: Vec3, a: (Vec3, f32), b: (Vec3, f32), c: (Vec3, f32), d: (Vec3, f32)) {
        self.tri(center, [a, b, c]);
        self.tri(center, [a, c, d]);
    }

    fn quad_n(&mut self, dir: Vec3, a: (Vec3, f32), b: (Vec3, f32), c: (Vec3, f32), d: (Vec3, f32)) {
        self.tri_n(dir, [a, b, c]);
        self.tri_n(dir, [a, c, d]);
    }

    /// Меш кристалла: позиции, плоские нормали и данные в цвете вершин
    /// (r — высота, g — фаза друзы, b — место вдоль диагонали для блика, a — кусок).
    fn crystal_mesh(&self, phase: f32) -> Mesh {
        let diag = Vec3::new(1.0, 1.0, 0.3).normalize();
        let (lo, hi) = self.p.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p.dot(diag)), hi.max(p.dot(diag))));
        let span = (hi - lo).max(1e-3);
        let colors: Vec<[f32; 4]> = self
            .p
            .iter()
            .zip(&self.t)
            .zip(&self.piece)
            .map(|((p, t), k)| [*t, phase, (p.dot(diag) - lo) / span, *k])
            .collect();
        let mut m = self.plain_mesh();
        m.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
        m
    }

    fn plain_mesh(&self) -> Mesh {
        Self::mesh_of(self.p.iter().copied())
    }

    /// Оболочка контура: вершины выдавлены наружу на `w`; рисуется изнанкой тёмным цветом
    /// (inverted hull), поэтому вокруг силуэта остаётся тёмная кайма.
    fn outline_mesh(&self, w: f32) -> Mesh {
        Self::mesh_of(self.p.iter().zip(&self.ctr).map(|(p, c)| *p + (*p - *c).normalize_or_zero() * w))
    }

    fn mesh_of(p: impl Iterator<Item = Vec3>) -> Mesh {
        let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
        m.insert_attribute(Mesh::ATTRIBUTE_POSITION, p.map(|v| v.to_array()).collect::<Vec<_>>());
        m.compute_flat_normals();
        m
    }
}

/// Призма с острым кончиком, сужается кверху. `tf` ставит её в друзу.
fn prism(buf: &mut Buf, tf: &Transform, sides: usize, r: f32, body: f32, tip: f32) {
    let top_r = r * 0.82;
    let len = body + tip;
    let ring = |rad: f32, y: f32, i: usize| {
        let a = i as f32 / sides as f32 * 2.0 * PI;
        (tf.transform_point(Vec3::new(a.cos() * rad, y, a.sin() * rad)), y / len)
    };
    let apex = (tf.transform_point(Vec3::Y * len), 1.0);
    let bottom = (tf.transform_point(Vec3::ZERO), 0.0);
    let center = tf.transform_point(Vec3::Y * len * 0.5);
    for i in 0..sides {
        let j = (i + 1) % sides;
        let (b0, b1) = (ring(r, 0.0, i), ring(r, 0.0, j));
        let (t0, t1) = (ring(top_r, body, i), ring(top_r, body, j));
        buf.quad(center, b0, b1, t1, t0);
        buf.tri(center, [t0, t1, apex]);
        buf.tri(center, [b0, b1, bottom]);
    }
}

/// Треугольники икосферы (подразбиение `sub`) единичного радиуса.
fn ico(sub: u32) -> Vec<[Vec3; 3]> {
    let m = Sphere::new(1.0).mesh().ico(sub).unwrap_or_else(|_| Sphere::new(1.0).mesh().build());
    let Some(VertexAttributeValues::Float32x3(p)) = m.attribute(Mesh::ATTRIBUTE_POSITION) else {
        return Vec::new();
    };
    let idx: Vec<usize> = match m.indices() {
        Some(i) => i.iter().collect(),
        None => (0..p.len()).collect(),
    };
    idx.as_chunks::<3>().0.iter().map(|c| [Vec3::from(p[c[0]]), Vec3::from(p[c[1]]), Vec3::from(p[c[2]])]).collect()
}

/// Глыба как у наших камней (src/nature/rocks.rs): коробка с рваными и вдавленными углами.
/// `rough` — насколько рваные углы (1 — как у камней, меньше — ровнее, для подставок).
fn chip_block(buf: &mut Buf, rng: &mut Rng, center: Vec3, half: Vec3, rot: Quat, rough: f32) {
    let corners: [Vec3; 8] = std::array::from_fn(|k| {
        let sign = Vec3::new(
            if k & 1 == 0 { -1.0 } else { 1.0 },
            if k & 2 == 0 { -1.0 } else { 1.0 },
            if k & 4 == 0 { -1.0 } else { 1.0 },
        );
        let jit = Vec3::new(rng.range(-0.3, 0.2), rng.range(-0.3, 0.2), rng.range(-0.3, 0.2)) * rough;
        // Часть углов вдавлена к центру: не коробка, а глыба со сколами (у подставки — только низ).
        let can_chip = rough >= 1.0 || k & 2 == 0;
        let chip = if can_chip && rng.f() < 0.35 { rng.range(0.6, 0.8) } else { 1.0 };
        center + rot * (sign * half * (Vec3::ONE + jit) * chip)
    });
    const FACES: [[usize; 4]; 6] = [[0, 1, 3, 2], [4, 5, 7, 6], [0, 1, 5, 4], [2, 3, 7, 6], [0, 2, 6, 4], [1, 3, 7, 5]];
    for f in FACES {
        let v = f.map(|i| (corners[i], 0.0));
        buf.quad(center, v[0], v[1], v[2], v[3]);
    }
}

/// Уменьшенная глыба: ядро размером `size` (низ на y=0) и 1–2 обломка рядом.
/// `stand` — подставка: верх ровнее, чтобы кристаллы не висели над сколами.
/// Возвращает высоту, на которой стоят кристаллы (чуть ниже верха — основания утоплены).
fn chip_pile(buf: &mut Buf, rng: &mut Rng, size: Vec3, stand: bool) -> f32 {
    let rot = Quat::from_rotation_y(rng.f() * PI) * Quat::from_rotation_x(if stand { 0.0 } else { rng.range(-0.1, 0.1) });
    chip_block(buf, rng, Vec3::Y * size.y * 0.5, size * 0.5, rot, if stand { 0.45 } else { 1.0 });
    for _ in 0..1 + (rng.f() * 2.0) as usize {
        let a = rng.f() * 2.0 * PI;
        let s = size * rng.range(0.3, 0.45);
        let pos = Vec3::new(a.cos() * size.x * 0.5, s.y * 0.4, a.sin() * size.z * 0.5);
        let rot = Quat::from_rotation_y(rng.f() * PI) * Quat::from_rotation_z(rng.range(-0.4, 0.4));
        chip_block(buf, rng, pos, s * 0.5, rot, 1.0);
    }
    if stand { size.y * 0.9 } else { size.y * 0.75 }
}

/// Размер подставки под основания кусков: квадрат ядра повёрнут как угодно, поэтому
/// его половина должна быть больше радиуса оснований.
fn stand_size(roots: f32, h: f32, k: f32) -> Vec3 {
    let w = ((roots * 1.15 + 0.03) * 2.0).max(0.22) * k;
    Vec3::new(w, h * k.sqrt(), w * 0.92)
}

/// Воронка висмута («скелетный» кристалл): квадратные ступеньки уходят вглубь к середине.
/// Каждая ступенька — свой кусок, поэтому соседние окрашены по-разному.
fn hopper(buf: &mut Buf, tf: &Transform, size: f32, hue: f32) {
    const STEPS: usize = 4;
    let top = size * 0.55;
    let depth = size * 0.11;
    let half = |k: usize| size * 0.5 * (1.0 - k as f32 * 0.2);
    let y = |k: usize| top - k as f32 * depth;
    let pt = |x: f32, yv: f32, z: f32| (tf.transform_point(Vec3::new(x, yv, z)), yv / top);
    let dir = |v: Vec3| tf.rotation * v;
    // Стенки квадрата `a` от y0 до y1; `s` = 1 — лицом наружу, -1 — внутрь воронки.
    let walls = |buf: &mut Buf, a: f32, y0: f32, y1: f32, s: f32| {
        buf.quad_n(dir(Vec3::X * s), pt(a, y0, -a), pt(a, y0, a), pt(a, y1, a), pt(a, y1, -a));
        buf.quad_n(dir(-Vec3::X * s), pt(-a, y0, -a), pt(-a, y0, a), pt(-a, y1, a), pt(-a, y1, -a));
        buf.quad_n(dir(Vec3::Z * s), pt(-a, y0, a), pt(a, y0, a), pt(a, y1, a), pt(-a, y1, a));
        buf.quad_n(dir(-Vec3::Z * s), pt(-a, y0, -a), pt(a, y0, -a), pt(a, y1, -a), pt(-a, y1, -a));
    };
    buf.cur = hue;
    walls(buf, half(0), 0.0, top, 1.0);
    for k in 0..STEPS {
        buf.cur = (hue + k as f32 * 0.23).fract();
        let (a, b, yk) = (half(k), half(k + 1), y(k));
        // Верх ступеньки — рамка между квадратами a и b.
        let up = dir(Vec3::Y);
        buf.quad_n(up, pt(b, yk, -b), pt(a, yk, -a), pt(a, yk, a), pt(b, yk, b));
        buf.quad_n(up, pt(-b, yk, -b), pt(-a, yk, -a), pt(-a, yk, a), pt(-b, yk, b));
        buf.quad_n(up, pt(-b, yk, b), pt(-a, yk, a), pt(a, yk, a), pt(b, yk, b));
        buf.quad_n(up, pt(-b, yk, -b), pt(-a, yk, -a), pt(a, yk, -a), pt(b, yk, -b));
        // Внутренняя стенка вниз к следующей ступеньке.
        walls(buf, b, y(k + 1), yk, -1.0);
    }
    let (b, yb) = (half(STEPS), y(STEPS));
    buf.quad_n(dir(Vec3::Y), pt(-b, yb, -b), pt(b, yb, -b), pt(b, yb, b), pt(-b, yb, b));
}

/// Что получилось у генератора: кристалл, подставка, белый слой жеоды и высота подставки.
struct Built {
    body: Buf,
    base: Buf,
    band: Buf,
    lift: f32,
}

fn pick(rng: &mut Rng, count: (u32, u32), max: u32) -> u32 {
    (count.0 + (rng.f() * (count.1.saturating_sub(count.0) + 1) as f32) as u32).clamp(1, max)
}

/// Друза вида `shape` в локальных координатах (кристаллы растут от y=0, подставка ниже `lift`).
fn build(shape: Shape, form: &Form, seed: u32) -> Built {
    let mut rng = Rng::new(seed);
    let count = form.count;
    let mut c = Buf::default();
    let mut base = Buf::default();
    let mut band = Buf::default();
    let mut lift = 0.0;
    match shape {
        Shape::Prism => {
            let mut roots: f32 = 0.0;
            for i in 0..pick(&mut rng, count, 16) {
                let mid = i == 0;
                let sides = if form.sides >= 3 { form.sides as usize } else if rng.f() < 0.25 { 8 } else { 6 };
                let h = if mid { rng.range(0.3, 0.4) } else { rng.range(0.13, 0.27) } * form.size * form.length;
                let r = if mid { rng.range(0.06, 0.075) } else { rng.range(0.042, 0.062) } * form.size * form.slim;
                let a = rng.f() * 2.0 * PI;
                // Наклон наружу до 25°: поворот вокруг y на a переводит +x в (cos a, 0, -sin a).
                let out = Vec3::new(a.cos(), 0.0, -a.sin());
                let off = if mid { Vec3::ZERO } else { out * rng.range(0.035, 0.085) * form.size };
                let tilt = if mid { rng.range(0.0, 0.12) } else { rng.range(0.2, 0.436) * form.tilt };
                let off = off * form.tilt.clamp(0.6, 1.0);
                // flat < 1 — плоское сечение (лезвия кианита, мечи стибнита).
                let tf = Transform::from_translation(off)
                    .with_rotation(Quat::from_rotation_y(a) * Quat::from_rotation_z(-tilt) * Quat::from_rotation_y(rng.f() * PI))
                    .with_scale(Vec3::new(1.0, 1.0, form.flat));
                c.cur = rng.f();
                prism(&mut c, &tf, sides, r, h, r * rng.range(1.3, 1.9) * form.tip);
                roots = roots.max(off.length() + r);
            }
            lift = chip_pile(&mut base, &mut rng, stand_size(roots, 0.16, form.base_size), true);
        }
        Shape::Opal => {
            // Большая капля и по её плоским бокам ещё две, каждая меньше предыдущей.
            let drops = [
                (Vec3::new(0.0, 0.17, 0.0), Vec3::new(0.14, 0.19, 0.06), 0.3, 0.0),
                (Vec3::new(0.05, 0.12, 0.06), Vec3::new(0.105, 0.14, 0.045), -0.3, 0.5),
                (Vec3::new(-0.06, 0.09, -0.055), Vec3::new(0.08, 0.11, 0.04), 0.65, -0.4),
            ];
            for (pos, sc, rz, ry) in drops {
                c.cur = rng.f();
                let rot = Quat::from_rotation_y(ry) * Quat::from_rotation_z(rz) * Quat::from_rotation_x(-0.15);
                for t in ico(1) {
                    let v = t.map(|p| {
                        let k = if p.y > 0.0 { 1.0 - 0.4 * p.y } else { 1.0 };
                        (pos + rot * (Vec3::new(p.x * k, p.y, p.z * k) * sc), (p.y + 1.0) * 0.5)
                    });
                    c.tri(pos, v);
                }
            }
            lift = chip_pile(&mut base, &mut rng, stand_size(0.12, 0.12, form.base_size), true);
        }
        Shape::Bismuth => {
            for i in 0..pick(&mut rng, count, 7) {
                let size = if i == 0 { rng.range(0.24, 0.3) } else { rng.range(0.12, 0.2) };
                let a = rng.f() * 2.0 * PI;
                let off = if i == 0 { Vec3::ZERO } else { Vec3::new(a.cos(), 0.0, a.sin()) * rng.range(0.15, 0.24) };
                let tf = Transform::from_translation(off)
                    .with_rotation(Quat::from_rotation_y(rng.f() * PI) * Quat::from_rotation_x(rng.range(-0.25, 0.25)));
                let hue = rng.f();
                hopper(&mut c, &tf, size, hue);
            }
        }
        Shape::Rounded => {
            // Окатанные камни: икосфера, сплюснутая и чуть помятая, лежат кучкой.
            for i in 0..pick(&mut rng, count, 5) {
                let k = if i == 0 { 1.0 } else { rng.range(0.5, 0.75) };
                let size = Vec3::new(rng.range(0.14, 0.17), rng.range(0.08, 0.1), rng.range(0.11, 0.13)) * k;
                let a = rng.f() * 2.0 * PI;
                let off = if i == 0 { Vec3::ZERO } else { Vec3::new(a.cos(), 0.0, a.sin()) * rng.range(0.13, 0.18) };
                let center = off + Vec3::Y * size.y * 0.85;
                let rot = Quat::from_rotation_y(rng.f() * PI) * Quat::from_rotation_x(rng.range(-0.25, 0.25));
                let bump = rng.f() * 10.0;
                c.cur = rng.f();
                for t in ico(2) {
                    let v = t.map(|p| {
                        let w = 1.0 + 0.07 * (p.x * 3.1 + bump).sin() * (p.z * 2.7 + bump).cos();
                        (center + rot * (p * size * w), (p.y + 1.0) * 0.5)
                    });
                    c.tri(center, v);
                }
            }
        }
        Shape::Bubbles => {
            // Натёчные «пузыри» (малахит, родохрозит): кучка полусфер разного размера.
            // Высота t на каждом пузыре своя — по ней шейдер рисует кольца, сверху — концентрические.
            let mut roots: f32 = 0.0;
            for i in 0..pick(&mut rng, count, 14) {
                let r = if i == 0 { 0.09 } else { rng.range(0.035, 0.075) } * form.size;
                let a = rng.f() * 2.0 * PI;
                let off = if i == 0 { Vec3::ZERO } else { Vec3::new(a.cos(), 0.0, a.sin()) * rng.range(0.06, 0.15) * form.size };
                let center = off + Vec3::Y * r * 0.35;
                roots = roots.max(off.length() + r * 0.7);
                c.cur = rng.f();
                for t in ico(2) {
                    let v = t.map(|p| (center + p * r, (p.y + 1.0) * 0.5));
                    c.tri(center, v);
                }
            }
            lift = chip_pile(&mut base, &mut rng, stand_size(roots, 0.1, form.base_size), true);
        }
        Shape::Crust => {
            // Корка мелких гранатов (уваровит) на глыбе: много крошечных многогранников.
            lift = chip_pile(&mut base, &mut rng, stand_size(0.12, 0.12, form.base_size), true);
            for _ in 0..pick(&mut rng, count, 120) {
                let a = rng.f() * 2.0 * PI;
                let d = rng.f().sqrt() * 0.11;
                let center = Vec3::new(a.cos() * d, rng.range(-0.01, 0.01), a.sin() * d);
                let r = rng.range(0.008, 0.016) * form.size;
                let rot = Quat::from_euler(EulerRot::XYZ, rng.f() * PI, rng.f() * PI, 0.0);
                c.cur = rng.f();
                for t in ico(0) {
                    c.tri(center, t.map(|p| (center + rot * p * r, 0.5 + p.y * 0.5)));
                }
            }
        }
        Shape::Nugget => {
            // Сколотый самородок: икосфера, срезанная 6 случайными плоскостями — крупные плоские сколы.
            c.cur = rng.f();
            let size = Vec3::new(0.17, 0.12, 0.14);
            let cuts: Vec<(Vec3, f32)> = (0..6)
                .map(|_| {
                    let n = Vec3::new(rng.range(-1.0, 1.0), rng.range(-0.3, 1.0), rng.range(-1.0, 1.0)).normalize_or(Vec3::Y);
                    (n, rng.range(0.55, 0.8))
                })
                .collect();
            let center = Vec3::Y * size.y * 0.8;
            for t in ico(1) {
                let v = t.map(|p| {
                    let mut q = p;
                    for (n, d) in &cuts {
                        let k = q.dot(*n);
                        if k > *d {
                            q -= *n * (k - d);
                        }
                    }
                    (center + q * size, (p.y + 1.0) * 0.5)
                });
                c.tri(center, v);
            }
            lift = chip_pile(&mut base, &mut rng, stand_size(0.13, 0.1, form.base_size), true);
        }
        Shape::Geode => {
            // Половинка распиленной жеоды: бугристый неровный овал в корке, на ровном срезе —
            // тонкие полоски агата (корка, светлый слой, тёмная линия, светлый слой), полость
            // сплошь заросла кристаллами, они растут от стенки к середине. Дно на y=0.
            const SEG: usize = 20;
            const RINGS: usize = 6;
            let ro = 0.22;
            let (ox, oz, dy) = (1.0, rng.range(0.78, 0.9), rng.range(0.78, 0.9));
            let top = ro * dy;
            // Плавная неровность формы (одна на все слои, чтобы полоски шли вдоль края)
            // и мелкие бугры корки (только снаружи).
            let (s1, s2, s3, s4) = (rng.f() * 6.3, rng.f() * 6.3, rng.f() * 6.3, rng.f() * 6.3);
            let shape = move |ph: f32, th: f32| 1.0 + 0.08 * (2.0 * ph + s1).sin() * (1.8 * th + s2).cos() + 0.05 * (3.0 * ph + s3 + th).sin();
            let cav = move |ph: f32, th: f32| shape(ph, th) * (1.0 + 0.05 * (4.0 * ph + s4).sin() * (1.0 - th * 0.5));
            let lumps: Vec<f32> = (0..SEG * (RINGS + 1)).map(|_| rng.range(0.93, 1.07)).collect();
            let ang = |i: usize, j: usize| ((i % SEG) as f32 / SEG as f32 * 2.0 * PI, j as f32 / RINGS as f32 * PI * 0.5 * 0.97);
            let unit = |ph: f32, th: f32| Vec3::new(th.cos() * ph.cos() * ox, -th.sin() * dy, th.cos() * ph.sin() * oz);
            let outer = |i: usize, j: usize| {
                let (ph, th) = ang(i, j);
                let k = if j == 0 { 1.0 } else { lumps[j * SEG + i % SEG] };
                (unit(ph, th) * ro * shape(ph, th) * k + Vec3::Y * top, 0.0)
            };
            // Полость: доля `f` от наружного радиуса.
            let rc = 0.74;
            let inner = |i: usize, j: usize, f: f32| {
                let (ph, th) = ang(i, j);
                (unit(ph, th) * ro * f * cav(ph, th) + Vec3::Y * top, 0.0)
            };
            let mid = Vec3::Y * top * 0.6;
            for j in 0..RINGS {
                for i in 0..SEG {
                    base.quad(mid, outer(i, j), outer(i + 1, j), outer(i + 1, j + 1), outer(i, j + 1));
                    let w = |i, j| inner(i, j, rc);
                    let m = (w(i, j).0 + w(i + 1, j + 1).0) * 0.5;
                    band.quad_n(Vec3::Y * top - m, w(i, j), w(i + 1, j), w(i + 1, j + 1), w(i, j + 1));
                }
            }
            for i in 0..SEG {
                // Дно корки и дно полости.
                base.tri(mid, [outer(i, RINGS), outer(i + 1, RINGS), (Vec3::ZERO, 0.0)]);
                let floor = (Vec3::Y * (top - ro * rc * dy), 0.0);
                band.tri_n(Vec3::Y, [inner(i, RINGS, rc), inner(i + 1, RINGS, rc), floor]);
                // Срез: от края к полости — корка, агат, тёмная линия, агат.
                let ring = |a: (Vec3, f32), b: (Vec3, f32), f: f32| [a, b, inner(i + 1, 0, f), inner(i, 0, f)];
                let [a, b, c2, d] = ring(outer(i, 0), outer(i + 1, 0), 0.9);
                base.quad_n(Vec3::Y, a, b, c2, d);
                for (f0, f1, light) in [(0.9, 0.85, true), (0.85, 0.825, false), (0.825, 0.79, true), (0.79, rc, false)] {
                    let [a, b, c2, d] = ring(inner(i, 0, f0), inner(i + 1, 0, f0), f1);
                    if light { band.quad_n(Vec3::Y, a, b, c2, d) } else { base.quad_n(Vec3::Y, a, b, c2, d) }
                }
            }
            // Кристаллы равномерно по стенке полости (по площади), кончиком к середине;
            // у дна крупнее, у среза мельче и лежат почти поперёк, чтобы не торчать над срезом.
            let sides = if form.sides >= 3 { form.sides as usize } else { 6 };
            for _ in 0..pick(&mut rng, count, 220) {
                let th = rng.f().asin() * 0.97;
                let ph = rng.f() * 2.0 * PI;
                let pos = unit(ph, th) * ro * rc * cav(ph, th) * 1.02 + Vec3::Y * top;
                let to_mid = (Vec3::Y * top * 0.75 - pos).normalize_or(Vec3::Y);
                let wobble = Vec3::new(rng.range(-1.0, 1.0), rng.range(-1.0, 1.0), rng.range(-1.0, 1.0)) * 0.25;
                let point = (to_mid + wobble).normalize_or(Vec3::Y);
                let deep = (th / (PI * 0.5)).clamp(0.0, 1.0);
                let r = rng.range(0.012, 0.022) * (0.75 + 0.5 * deep) * form.size * form.slim;
                let body = rng.range(0.006, 0.02) * form.size * form.length;
                let tip = r * rng.range(1.5, 2.1) * form.tip * (0.8 + 0.4 * deep);
                let tf = Transform::from_translation(pos)
                    .with_rotation(Quat::from_rotation_arc(Vec3::Y, point) * Quat::from_rotation_y(rng.f() * PI));
                c.cur = rng.f();
                prism(&mut c, &tf, sides, r, body, tip);
            }
        }
        Shape::Slab => {
            // Пластина-срез стоймя: контур из 14 точек и вложенные «кольца» до середины.
            // t = номер кольца (кольца родохрозита) или высота (слои флюорита).
            const N: usize = 14;
            const K: usize = 6;
            let (w, h, th) = (0.17 * form.size, 0.14 * form.size, 0.03 * form.size);
            let outline: Vec<f32> = (0..N).map(|_| rng.range(0.78, 1.0)).collect();
            let wob: Vec<f32> = (0..N * K).map(|_| rng.range(0.9, 1.08)).collect();
            let center = Vec3::Y * h;
            let pt = |i: usize, k: usize, z: f32| {
                let a = (i % N) as f32 / N as f32 * 2.0 * PI;
                let s = (1.0 - k as f32 / K as f32) * if k == 0 { 1.0 } else { wob[k * N + i % N] };
                let r = outline[i % N] * s;
                center + Vec3::new(a.cos() * w * r, a.sin() * h * r, z)
            };
            let tval = |p: Vec3, k: usize| if form.layers { ((p.y - center.y) / (2.0 * h) + 0.5).clamp(0.0, 1.0) } else { k as f32 / K as f32 };
            c.cur = rng.f();
            for side in [1.0f32, -1.0] {
                let z = th * side;
                let dir = Vec3::Z * side;
                for k in 0..K {
                    for i in 0..N {
                        let (a, b) = (pt(i, k, z), pt(i + 1, k, z));
                        if k + 1 < K {
                            let (cc, d) = (pt(i + 1, k + 1, z), pt(i, k + 1, z));
                            c.quad_n(dir, (a, tval(a, k)), (b, tval(b, k)), (cc, tval(cc, k + 1)), (d, tval(d, k + 1)));
                        } else {
                            let m = center + Vec3::Z * z;
                            c.tri_n(dir, [(a, tval(a, k)), (b, tval(b, k)), (m, tval(m, K))]);
                        }
                    }
                }
            }
            for i in 0..N {
                let (a, b, cc, d) = (pt(i, 0, th), pt(i + 1, 0, th), pt(i + 1, 0, -th), pt(i, 0, -th));
                c.quad(center, (a, tval(a, 0)), (b, tval(b, 0)), (cc, tval(cc, 0)), (d, tval(d, 0)));
            }
            lift = chip_pile(&mut base, &mut rng, stand_size(0.12, 0.08, form.base_size), true);
        }
        Shape::Egg => {
            // Овал, плоской стороной к -z (к зрителю витрины), чуть откинут назад;
            // t растёт к середине плоской стороны — кольца вокруг неё.
            let sc = Vec3::new(0.16, 0.2, 0.08) * form.size;
            let pos = Vec3::Y * sc.y * 0.95;
            let rot = Quat::from_rotation_x(0.25);
            c.cur = rng.f();
            for t in ico(2) {
                let v = t.map(|p| {
                    let k = if p.y > 0.0 { 1.0 - 0.15 * p.y } else { 1.0 };
                    (pos + rot * (Vec3::new(p.x * k, p.y, p.z * k) * sc), ((1.0 - p.z) * 0.5).clamp(0.0, 1.0))
                });
                c.tri(pos, v);
            }
            lift = chip_pile(&mut base, &mut rng, stand_size(0.13, 0.1, form.base_size), true);
        }
        // Формы выходов строит `outcrops::build_outcrop`.
        Shape::Outcrop => return outcrops::build_outcrop(outcrops::Look::Galena, outcrops::OutcropSize::Small, seed),
        Shape::Columns => {
            // Комок плотных квадратных столбиков разной высоты (середина выше), как у аурипигмента.
            let n = 5;
            let cell = 0.05 * form.size;
            for gx in 0..n {
                for gz in 0..n - 1 {
                    let (x, z) = ((gx as f32 - (n - 1) as f32 * 0.5) * cell, (gz as f32 - (n - 2) as f32 * 0.5) * cell);
                    let edge = (x.abs() / (cell * n as f32 * 0.5)).max(z.abs() / (cell * (n - 1) as f32 * 0.5));
                    if edge > 0.95 && rng.f() < 0.4 {
                        continue;
                    }
                    let h = (0.2 * (1.0 - edge * 0.6) * rng.range(0.7, 1.1)) * form.size * form.length;
                    let tf = Transform::from_xyz(x + rng.range(-0.006, 0.006), 0.0, z)
                        .with_rotation(Quat::from_rotation_y(PI / 4.0 + rng.range(-0.08, 0.08)) * Quat::from_rotation_x(rng.range(-0.08, 0.08)));
                    c.cur = rng.f();
                    prism(&mut c, &tf, 4, cell * 0.75, h, cell * 0.25 * form.tip);
                }
            }
        }
    }
    Built { body: c, base, band, lift }
}

// ---------- создание друз ----------

/// Друза в мире: вид, места для искр (в координатах друзы) и частота искр.
#[derive(Component)]
pub struct CrystalCluster {
    pub kind: String,
    spots: Vec<(Vec3, Vec3)>,
    rate: f32,
}

/// Всё, что нужно, чтобы поставить друзу: `crystals.spawn("amethyst", 3, place, Env::Outdoor, true)`.
#[derive(SystemParam)]
pub struct Crystals<'w, 's> {
    pub commands: Commands<'w, 's>,
    meshes: ResMut<'w, Assets<Mesh>>,
    mats: ResMut<'w, Assets<CrystalMat>>,
    smats: ResMut<'w, Assets<StandardMaterial>>,
    cm: ResMut<'w, CrystalMaterials>,
    pm: ResMut<'w, PixelMaterials>,
    pa: ResMut<'w, Assets<PixelMat>>,
    settings: Res<'w, PixelSettings>,
}

impl Crystals<'_, '_> {
    /// Ставит друзу и возвращает её корень. `with_base` — с подставкой (глыба, жеода).
    pub fn spawn(&mut self, kind: &str, seed: u32, at: Transform, env: Env, with_base: bool) -> Entity {
        self.spawn_ex(kind, seed, at, env, with_base, env == Env::Mine, None)
    }

    /// Как `spawn`, плюс: `light` — своя цветная лампа, `shape` — другая форма тех же цветов
    /// (аметист в стене растёт друзой, а не жеодой).
    #[allow(clippy::too_many_arguments)]
    pub fn spawn_ex(&mut self, kind: &str, seed: u32, at: Transform, env: Env, with_base: bool, light: bool, shape: Option<Shape>) -> Entity {
        let def = self.cm.config.kinds.get(kind).cloned();
        let (kshape, form) = def.as_ref().map(|k| (k.shape, k.form())).unwrap_or((Shape::Prism, Form::default()));
        let b = build(shape.unwrap_or(kshape), &form, seed);
        self.spawn_built(kind, b, seed, at, env, with_base, light)
    }

    /// Готовая модель `b` в цветах вида `kind`.
    #[allow(clippy::too_many_arguments)]
    fn spawn_built(&mut self, kind: &str, b: Built, seed: u32, at: Transform, env: Env, with_base: bool, light: bool) -> Entity {
        let def = self.cm.config.kinds.get(kind).cloned();
        let form = def.as_ref().map(|k| k.form()).unwrap_or_default();
        let base_name = def.as_ref().and_then(|k| k.base.clone()).filter(|_| with_base);
        let lift = if base_name.is_some() { b.lift - form.sink } else { 0.0 };
        let band_name = def.as_ref().and_then(|k| k.band.clone()).unwrap_or_else(|| "geode_band".into());
        let mut rng = Rng::new(seed ^ 0x5bd1_e995);
        let phase = rng.f();
        let rate = rng.range(self.cm.config.sparkle_rate.0, self.cm.config.sparkle_rate.1) * def.as_ref().map(|k| k.sparkle_k).unwrap_or(1.0);
        let mat = self.cm.get(&mut self.mats, &self.settings, kind, env);
        let mesh = self.meshes.add(b.body.crystal_mesh(phase));
        let spots = b.body.spots.iter().map(|(p, n)| (*p + Vec3::Y * lift, *n)).collect();
        let root = self.commands.spawn((at, Visibility::default(), CrystalCluster { kind: kind.to_string(), spots, rate })).id();
        let outline = def.as_ref().filter(|k| k.outline).map(|k| {
            // Контур — основной цвет кристалла, только темнее.
            let dark = hex(&k.ramp[1.min(k.ramp.len().saturating_sub(1))]) * self.cm.config.outline_dark;
            self.cm.outline_mat(&mut self.smats, kind, dark.with_alpha(1.0))
        });
        let outline_mesh = outline.as_ref().map(|_| self.meshes.add(b.body.outline_mesh(self.cm.config.outline_width)));
        self.commands.entity(root).with_children(|ch| {
            let mut body = ch.spawn((Mesh3d(mesh), MeshMaterial3d(mat), Transform::from_xyz(0.0, lift, 0.0)));
            if let (Some(om), Some(mesh)) = (outline, outline_mesh) {
                body.with_child((Mesh3d(mesh), MeshMaterial3d(om), bevy::light::NotShadowCaster));
            }
        });
        if let Some(name) = base_name {
            let bm = self.pm.get(&mut self.pa, &self.settings, &name, Axis::X);
            let mesh = self.meshes.add(b.base.plain_mesh());
            let band = (!b.band.p.is_empty()).then(|| {
                (self.meshes.add(b.band.plain_mesh()), self.pm.get(&mut self.pa, &self.settings, &band_name, Axis::X))
            });
            self.commands.entity(root).with_children(|ch| {
                ch.spawn((Mesh3d(mesh), MeshMaterial3d(bm)));
                if let Some((m, h)) = band {
                    ch.spawn((Mesh3d(m), MeshMaterial3d(h)));
                }
            });
        }
        if light {
            // Слабая цветная лампа: друза чуть подсвечивает камень вокруг.
            let c = hex(def.as_ref().map(|k| k.light.as_str()).unwrap_or("#ffffff"));
            let (i, r) = (self.cm.config.mine_glow_intensity, self.cm.config.mine_glow_range);
            self.commands.entity(root).with_children(|ch| {
                ch.spawn((
                    PointLight { color: c.into(), intensity: i, range: r, shadow_maps_enabled: false, ..default() },
                    Transform::from_xyz(0.0, 0.25, 0.0),
                ));
            });
        }
        root
    }

    /// Пиксельный материал рудоносного камня вида `kind`: камень шахты с вкраплениями цвета минерала.
    fn ore_material(&mut self, kind: &str, variant: u32) -> Handle<PixelMat> {
        let name = format!("ore_{kind}_{variant}");
        if !self.pm.has(&name) {
            let rock = self.pm.config.materials.get("rock_mine").cloned();
            let rock_tones = rock.as_ref().map(|r| r.tones.clone()).unwrap_or_else(|| vec!["#4c4d4e".into(), "#7c7e80".into(), "#a9adb1".into()]);
            let k = self.cm.config.kinds.get(kind);
            let ore = match k {
                Some(k) if k.ore.len() >= 2 => k.ore.clone(),
                Some(k) => vec![k.ramp[1.min(k.ramp.len() - 1)].clone(), k.ramp[2.min(k.ramp.len() - 1)].clone()],
                None => vec!["#ff00ff".into(), "#ff00ff".into()],
            };
            let def = MaterialDef {
                pattern: Pattern::Ore,
                tones: vec![rock_tones[0].clone(), rock_tones[1.min(rock_tones.len() - 1)].clone(), ore[0].clone(), ore[1].clone()],
                freq: [7.0, 3.5, 2.2][variant as usize % 3],
                density: None,
                edge: rock.as_ref().and_then(|r| r.edge.clone()),
                edge_threshold: rock.as_ref().map(|r| r.edge_threshold).unwrap_or(0.3),
                fog_color: None,
                fog: true,
                light: rock.as_ref().map(|r| r.light).unwrap_or(2.5),
                variant: variant % 3,
            };
            self.pm.define(&name, def);
        }
        self.pm.get(&mut self.pa, &self.settings, &name, Axis::X)
    }

    /// Рудоносный камень (как руда в майне): глыба шахты, на гранях вкрапления минерала.
    /// `variant`: 0 — мелкие крапинки, 1 — гнёзда, 2 — жила.
    pub fn ore_stone(&mut self, kind: &str, variant: u32, seed: u32, at: Transform) -> Entity {
        let mat = self.ore_material(kind, variant);
        let mut rng = Rng::new(seed);
        let mut buf = Buf::default();
        let k = rng.range(0.85, 1.15);
        chip_pile(&mut buf, &mut rng, Vec3::new(0.42, 0.3, 0.36) * k, false);
        let mesh = self.meshes.add(buf.plain_mesh());
        self.commands.spawn((Mesh3d(mesh), MeshMaterial3d(mat), at)).id()
    }

    /// Выступ из стены шахты с минералом. `at` — точка на стене, `out` — наружу из стены.
    /// `variant`: 0 — бугор с друзой, 1 — уступ-полочка с кристаллами сверху, 2 — жила из
    /// мелких наполовину утопленных кристаллов.
    pub fn outcrop(&mut self, kind: &str, variant: u32, seed: u32, at: Vec3, out: Vec3) {
        let out = out.normalize_or(Vec3::X);
        let rock = self.pm.get(&mut self.pa, &self.settings, "rock_mine", Axis::X);
        let mut rng = Rng::new(seed);
        let shape = match self.cm.config.kinds.get(kind).map(|k| k.shape) {
            Some(Shape::Geode) => Some(Shape::Prism),
            Some(Shape::Opal | Shape::Egg | Shape::Slab) => Some(Shape::Rounded),
            _ => None,
        };
        let face = Quat::from_rotation_arc(Vec3::Y, out);
        let along = out.cross(Vec3::Y).normalize_or(Vec3::Z);
        let mut buf = Buf::default();
        match variant % 3 {
            0 => {
                chip_pile(&mut buf, &mut rng, Vec3::new(0.3, 0.2, 0.28), false);
                let dir = (out + Vec3::Y * 0.4).normalize();
                let tf = Transform::from_translation(at + out * 0.14).with_rotation(Quat::from_rotation_arc(Vec3::Y, dir)).with_scale(Vec3::splat(0.75));
                self.spawn_ex(kind, seed, tf, Env::Mine, false, false, shape);
            }
            1 => {
                // Полочка: плоская глыба торчит горизонтально, кристаллы стоят на ней.
                chip_block(&mut buf, &mut rng, Vec3::Y * 0.1, Vec3::new(0.2, 0.1, 0.18), Quat::IDENTITY, 1.0);
                let tf = Transform::from_translation(at + out * 0.2 + Vec3::Y * 0.05).with_scale(Vec3::splat(0.6));
                self.spawn_ex(kind, seed, tf, Env::Mine, false, false, shape);
            }
            _ => {
                chip_pile(&mut buf, &mut rng, Vec3::new(0.45, 0.07, 0.3), false);
                for k in 0..3 {
                    let off = along * (k as f32 - 1.0) * 0.14 + Vec3::Y * (k as f32 - 1.0) * 0.09;
                    let tf = Transform::from_translation(at + off + out * 0.03).with_rotation(face).with_scale(Vec3::splat(0.38));
                    self.spawn_ex(kind, seed + k * 7, tf, Env::Mine, false, false, shape);
                }
            }
        }
        // Полочка лежит горизонтально, остальные глыбы — «лицом» из стены.
        let rot = if variant % 3 == 1 { Quat::from_rotation_arc(Vec3::X, out) } else { face };
        let mesh = self.meshes.add(buf.plain_mesh());
        self.commands.spawn((Mesh3d(mesh), MeshMaterial3d(rock), Transform::from_translation(at).with_rotation(rot)));
    }
}

/// Меш каменного выступа руды для игры (как бугор у `Crystals::outcrop`): низ на y=0,
/// «лицо» вверх по Y.
pub fn outcrop_rock(seed: u32, size: Vec3) -> Mesh {
    let mut rng = Rng::new(seed);
    let mut buf = Buf::default();
    chip_pile(&mut buf, &mut rng, size, false);
    buf.plain_mesh()
}

// ---------- искры ----------

/// Камера, для которой рисуются искры (3D-камера маленькой картинки).
#[derive(Component)]
pub struct CrystalView;

/// Кадры искры — индексы размеров 1, 3, 5, 7 пикселей.
/// Обычная искра доходит до 7 пикселей, большая — до 9 (промпт: 5–9 пикселей картинки).
const NORMAL: &[usize] = &[0, 1, 2, 3, 3, 2, 1, 0];
const BIG: &[usize] = &[0, 1, 2, 3, 4, 4, 3, 2, 1, 0];
const DOT: &[usize] = &[0, 0, 0];
const SIZES: [u32; 5] = [1, 3, 5, 7, 9];

#[derive(Component, Default)]
struct Sparkle {
    on: bool,
    pos: Vec3,
    seq: &'static [usize],
    t: f32,
    life: f32,
    kind: String,
}

/// Картинка искры n×n: белая середина, лучи «+» к концам уходят в цвет кристалла.
fn sparkle_image(n: u32, tint: Srgba) -> Image {
    let c = (n / 2) as i32;
    let mut data = vec![0u8; (n * n * 4) as usize];
    for y in 0..n as i32 {
        for x in 0..n as i32 {
            let (dx, dy) = ((x - c).abs(), (y - c).abs());
            if dx != 0 && dy != 0 {
                continue;
            }
            let d = dx.max(dy);
            // Середина и ближние пиксели белые, к концам лучей — цвет кристалла.
            let col = if d == 0 || (d as u32) < n / 4 + (n >= 5) as u32 { Srgba::WHITE } else { tint };
            let i = ((y as u32 * n + x as u32) * 4) as usize;
            data[i..i + 4].copy_from_slice(&col.to_u8_array());
        }
    }
    Image::new(
        Extent3d { width: n, height: n, depth_or_array_layers: 1 },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    )
}

fn spawn_pool(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>, cm: Res<CrystalMaterials>) {
    let quad = meshes.add(Rectangle::new(1.0, 1.0));
    let blank = mats.add(StandardMaterial { unlit: true, ..default() });
    for _ in 0..cm.config.sparkle_cap.clamp(8, 1024) {
        commands.spawn((
            Sparkle::default(),
            Mesh3d(quad.clone()),
            MeshMaterial3d(blank.clone()),
            Transform::default(),
            Visibility::Hidden,
            bevy::light::NotShadowCaster,
            bevy::light::NotShadowReceiver,
        ));
    }
}

#[allow(clippy::too_many_arguments)]
fn sparkles(
    time: Res<Time>,
    settings: Res<PixelSettings>,
    mut cm: ResMut<CrystalMaterials>,
    mut images: ResMut<Assets<Image>>,
    mut smats: ResMut<Assets<StandardMaterial>>,
    cam: Query<(&Camera, &GlobalTransform, &Projection), With<CrystalView>>,
    clusters: Query<(&CrystalCluster, &GlobalTransform)>,
    mut pool: Query<(&mut Sparkle, &mut Transform, &mut Visibility, &mut MeshMaterial3d<StandardMaterial>)>,
    mut seed: Local<u32>,
) {
    if *seed == 0 {
        *seed = 0x9e37_79b9;
    }
    let mut rng = Rng(*seed);
    let Ok((camera, cam_gt, proj)) = cam.single() else {
        return;
    };
    if !settings.sparkles {
        for (mut s, _, mut vis, _) in &mut pool {
            if s.on {
                s.on = false;
                *vis = Visibility::Hidden;
            }
        }
        return;
    }
    let dt = time.delta_secs();
    let cfg = cm.config.clone();
    let cam_pos = cam_gt.translation();
    let fwd = cam_gt.forward().as_vec3();

    // Новые искры.
    for (cl, gt) in &clusters {
        if cl.spots.is_empty() {
            continue;
        }
        let to = gt.translation() - cam_pos;
        let d = to.length();
        if d > cfg.sparkle_cull {
            continue;
        }
        let looking = d > 0.01 && fwd.dot(to / d) > 0.985;
        let rate = cl.rate * if d < cfg.sparkle_near || looking { cfg.sparkle_near_boost } else { 1.0 };
        if rng.f() >= rate * dt {
            continue;
        }
        let Some((mut s, ..)) = pool.iter_mut().find(|(s, ..)| !s.on) else {
            break;
        };
        // Место на грани, смотрящей к камере (за кристаллом искру не видно): до 6 попыток.
        let mut pick = || {
            let (p, n) = cl.spots[((rng.f() * cl.spots.len() as f32) as usize).min(cl.spots.len() - 1)];
            (gt.transform_point(p), gt.affine().transform_vector3(n).normalize_or_zero())
        };
        let (mut wp, mut wn) = pick();
        for _ in 0..5 {
            if wn.dot(cam_pos - wp) > 0.0 {
                break;
            }
            (wp, wn) = pick();
        }
        let r = rng.f();
        let (seq, off) = if r < cfg.sparkle_dot {
            (DOT, rng.range(0.05, 0.15))
        } else if r < cfg.sparkle_dot + cfg.sparkle_big {
            (BIG, rng.range(0.02, 0.05))
        } else {
            (NORMAL, rng.range(0.02, 0.05))
        };
        *s = Sparkle {
            on: true,
            pos: wp + wn * off,
            seq,
            t: 0.0,
            life: rng.range(cfg.sparkle_life.0, cfg.sparkle_life.1),
            kind: cl.kind.clone(),
        };
    }
    *seed = rng.0;

    // Размер пикселя картинки в метрах на расстоянии 1 м.
    let fov = match proj {
        Projection::Perspective(p) => p.fov,
        _ => 1.2,
    };
    let px_per_m = 2.0 * (fov * 0.5).tan() / crate::pixel::size().y.max(1) as f32;

    for (mut s, mut tf, mut vis, mut mat) in &mut pool {
        if !s.on {
            continue;
        }
        s.t += dt;
        if s.t >= s.life {
            s.on = false;
            *vis = Visibility::Hidden;
            continue;
        }
        let frame = s.seq[((s.t / s.life * s.seq.len() as f32) as usize).min(s.seq.len() - 1)];
        let mut pos = s.pos;
        // Прижать середину к центру пикселя картинки: «+» всегда ровный.
        if let Ok(vp) = camera.world_to_viewport(cam_gt, pos)
            && let Ok(ray) = camera.viewport_to_world(cam_gt, vp.floor() + 0.5)
        {
            let z = (pos - cam_pos).dot(fwd);
            let dir = ray.direction.as_vec3();
            let k = (z - (ray.origin - cam_pos).dot(fwd)) / dir.dot(fwd).max(1e-4);
            // Чуть ближе к камере вдоль луча: не прячется в грани, на которой родилась.
            pos = ray.origin + dir * (k - 0.04);
        }
        let z = (pos - cam_pos).dot(fwd);
        if z < 0.05 {
            *vis = Visibility::Hidden;
            continue;
        }
        let Some(handles) = sparkle_mats(&mut cm, &mut images, &mut smats, &s.kind) else {
            continue;
        };
        tf.translation = pos;
        tf.rotation = cam_gt.rotation();
        tf.scale = Vec3::splat(SIZES[frame] as f32 * px_per_m * z);
        if mat.0 != handles[frame] {
            mat.0 = handles[frame].clone();
        }
        if *vis != Visibility::Visible {
            *vis = Visibility::Visible;
        }
    }
}

/// Материалы искр вида (создаются при первой искре).
fn sparkle_mats(
    cm: &mut CrystalMaterials,
    images: &mut Assets<Image>,
    mats: &mut Assets<StandardMaterial>,
    kind: &str,
) -> Option<[Handle<StandardMaterial>; 5]> {
    if let Some(h) = cm.sparkle.get(kind) {
        return Some(h.clone());
    }
    let tint = hex(&cm.config.kinds.get(kind)?.sparkle);
    let h = SIZES.map(|n| {
        let img = images.add(sparkle_image(n, tint));
        mats.add(StandardMaterial {
            base_color_texture: Some(img),
            unlit: true,
            fog_enabled: false,
            alpha_mode: AlphaMode::Mask(0.5),
            cull_mode: None,
            ..default()
        })
    });
    cm.sparkle.insert(kind.to_string(), h.clone());
    Some(h)
}

// ---------- плагин ----------

pub struct CrystalPlugin;

impl Plugin for CrystalPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<CrystalMat>::default())
            .insert_resource(CrystalMaterials { config: CrystalConfig::load(), ..default() })
            .add_systems(Startup, spawn_pool)
            .add_message::<crate::chat::ChatCommand>()
            .add_systems(Update, ((reload_config, sync, sparkles).chain(), outcrops::show_command));
    }
}

fn reload_config(time: Res<Time>, mut cm: ResMut<CrystalMaterials>, mut next: Local<f32>, mut stamp: Local<Option<SystemTime>>) {
    if time.elapsed_secs() < *next {
        return;
    }
    *next = time.elapsed_secs() + 1.0;
    let Ok(m) = std::fs::metadata(crate::assets_dir().join(CONFIG)).and_then(|m| m.modified()) else {
        return;
    };
    if stamp.is_some() && *stamp != Some(m) {
        cm.config = CrystalConfig::load();
        cm.sparkle.clear();
        cm.outline.clear();
        cm.dirty = true;
        info!("crystals.ron перечитан");
    }
    *stamp = Some(m);
}

fn sync(settings: Res<PixelSettings>, mut cm: ResMut<CrystalMaterials>, mut assets: ResMut<Assets<CrystalMat>>) {
    if !settings.is_changed() && !cm.dirty {
        return;
    }
    cm.dirty = false;
    let fresh: Vec<_> = cm.made.iter().map(|(h, k, e)| (h.clone(), cm.uniform(&settings, k, *e))).collect();
    for (h, u) in fresh {
        if let Some(mut m) = assets.get_mut(&h) {
            m.extension.u = u;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clusters_have_outward_faces_and_no_nan() {
        use Shape::*;
        for shape in [Prism, Opal, Bismuth, Rounded, Nugget, Geode, Bubbles, Crust, Slab, Egg, Columns] {
            for seed in 0..20 {
                let b = build(shape, &Form { count: (3, 7), ..Form::default() }, seed);
                let c = &b.body;
                assert!(!c.p.is_empty(), "{shape:?} пустой");
                assert!(c.p.iter().chain(&b.base.p).chain(&b.band.p).all(|p| p.is_finite()), "{shape:?} NaN");
                assert!(c.t.iter().all(|t| (0.0..=1.001).contains(t)));
                assert_eq!(c.p.len(), c.spots.len() * 3);
                assert_eq!(c.p.len(), c.ctr.len());
                // Кристалл стоит над подставкой, ничего не уходит под пол.
                assert!(c.p.iter().chain(&b.base.p).all(|p| p.y > -0.08), "{shape:?} ниже пола");
            }
        }
    }

    #[test]
    fn config_parses_with_all_kinds() {
        let text = std::fs::read_to_string(crate::assets_dir().join(CONFIG)).expect("crystals.ron");
        let c: CrystalConfig = ron::from_str(&text).expect("разбор crystals.ron");
        for k in crate::crystal::GEMS {
            assert!(c.kinds.contains_key(k), "нет вида {k}");
        }
    }

    #[test]
    fn sparkle_image_is_a_plus() {
        let img = sparkle_image(5, Srgba::RED);
        let data = img.data.as_ref().expect("данные");
        let alpha = |x: usize, y: usize| data[(y * 5 + x) * 4 + 3];
        assert_eq!(alpha(2, 2), 255);
        assert_eq!(alpha(0, 2), 255);
        assert_eq!(alpha(0, 0), 0);
        assert_eq!(alpha(1, 1), 0);
    }
}
