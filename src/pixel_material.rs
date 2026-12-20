//! PixelMaterialPlugin: пиксельная поверхность (`assets/shaders/pixel_surface.wesl`).
//!
//! Материал — StandardMaterial (белый матовый, он только считает свет и тени) + расширение
//! `PixelSurface` с узором и ступенчатой палитрой. Палитры и узоры — в `assets/config/materials.ron`
//! (перечитывается на ходу), общие ручки (плотность текселей, полосы, дизеринг, туман,
//! переключатели F1/F2/F4/F6) — из `PixelSettings`.
//!
//! Получить материал: `PixelMaterials::get(&mut assets, "wood_pier", Axis::X)`. Ось — направление
//! волокон дерева (у столба Y, у доски вдоль X), для остальных узоров не важна.

use crate::pixel::PixelSettings;
use bevy::pbr::{ExtendedMaterial, MaterialExtension, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::time::SystemTime;

/// Данные шейдера; раскладка совпадает со `struct Surface` в pixel_surface.wesl.
#[derive(Clone, Debug, Default, ShaderType)]
pub struct SurfaceUniform {
    pub a: Vec4,
    pub b: Vec4,
    pub c: Vec4,
    pub fog_color: Vec4,
    pub edge: Vec4,
    pub ramps: [Vec4; 16],
}

#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub struct PixelSurface {
    #[uniform(100)]
    pub u: SurfaceUniform,
}

impl MaterialExtension for PixelSurface {
    fn fragment_shader() -> ShaderRef {
        "shaders/pixel_surface.wesl".into()
    }
}

pub type PixelMat = ExtendedMaterial<StandardMaterial, PixelSurface>;

#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum Pattern {
    Flat,
    Wood,
    Rock,
    Grass,
    Metal,
    /// Рудоносный камень: 2 тона камня и 2 тона вкраплений минерала; вид вкраплений — `variant`.
    Ore,
    /// Построечный камень: клетка с тёмной кромкой и крапинками (4 тона).
    Slab,
    /// Кирпич рядами со сдвигом: раствор, тёмный, основа, светлая фаска.
    Brick,
    /// Бревно: кора кольцами, на торце — кольца; ось — `Axis`.
    Bark,
    /// Доски по четыре в клетке: щель, тёмные волокна, основа, светлая кромка.
    Planks,
    /// Бревно без коры: волокна вдоль оси, на торце — кольца.
    Stripped,
    /// Солома крыши: ряды по четыре на клетку с тенью снизу, стебли.
    Thatch,
    /// Черепица: чешуйки рядами со сдвигом (тень, тёмная, основа, светлый край).
    Shingle,
    /// Полированный минерал: одна огранённая площадка на клетку; блик бежит, когда двигаешься.
    Gem,
    /// Плитка из того же минерала: четыре маленьких камня на клетку.
    GemTile,
    /// Меторий: тёмная порода с трещинами и редкими светлыми искрами (4 тона).
    Meteor,
}

/// Ось волокон дерева.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Axis {
    X,
    Y,
    Z,
}

#[derive(Deserialize, Clone, Debug)]
pub struct MaterialDef {
    pub pattern: Pattern,
    /// Цвета тонов узора при полном свете (1–4), от тёмного к светлому.
    pub tones: Vec<String>,
    /// Частота узора (дерево: полос на метр поперёк волокон; трава: кучки на метр).
    #[serde(default = "default_freq")]
    pub freq: f32,
    /// Своя плотность текселей (трава гуще), иначе `PixelSettings::texel_density`.
    #[serde(default)]
    pub density: Option<f32>,
    /// Светлая кромка на острых рёбрах (камень) и порог ребра.
    #[serde(default)]
    pub edge: Option<String>,
    #[serde(default = "default_edge_threshold")]
    pub edge_threshold: f32,
    /// Цвет, в который уходит туман (в шахте чёрный, снаружи — небо).
    #[serde(default)]
    pub fog_color: Option<String>,
    #[serde(default = "yes")]
    pub fog: bool,
    /// Свой множитель света (умножается на общий `light_scale`).
    #[serde(default = "one")]
    pub light: f32,
    /// Вариант узора руды: 0 — крапинки, 1 — гнёзда, 2 — жила.
    #[serde(default)]
    pub variant: u32,
}

fn default_freq() -> f32 {
    3.0
}
fn default_edge_threshold() -> f32 {
    0.3
}
fn one() -> f32 {
    1.0
}
fn yes() -> bool {
    true
}

#[derive(Deserialize, Clone, Debug)]
pub struct MaterialConfig {
    /// Множитель яркости света перед разрезанием на полосы.
    pub light_scale: f32,
    /// Ступени палитры: доля цвета тона от тени до полного света (4 числа).
    pub shade: [f32; 4],
    /// Тени холоднее: к этому цвету тянутся тёмные ступени.
    pub shadow_tint: String,
    /// Насколько тянутся (0..1).
    pub shadow_tint_amount: f32,
    pub materials: BTreeMap<String, MaterialDef>,
}

impl Default for MaterialConfig {
    fn default() -> Self {
        Self {
            light_scale: 1.0,
            shade: [0.16, 0.42, 0.7, 1.0],
            shadow_tint: "#2a3570".into(),
            shadow_tint_amount: 0.35,
            materials: BTreeMap::new(),
        }
    }
}

const CONFIG: &str = "config/materials.ron";

impl MaterialConfig {
    pub fn load() -> Self {
        let path = crate::assets_dir().join(CONFIG);
        match std::fs::read_to_string(&path).map(|t| ron::from_str::<MaterialConfig>(&t)) {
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

/// Все выданные пиксельные материалы: при смене настроек или палитр они переписываются.
#[derive(Resource, Default)]
pub struct PixelMaterials {
    pub config: MaterialConfig,
    made: Vec<(Handle<PixelMat>, String, Axis)>,
    dirty: bool,
    /// Материалы, заданные кодом (руда минералов), — не пропадают при перечитывании файла.
    extra: BTreeMap<String, MaterialDef>,
}

fn hex(s: &str) -> Srgba {
    Srgba::hex(s).unwrap_or(Srgba::rgb(1.0, 0.0, 1.0))
}

fn linear(c: Srgba) -> Vec4 {
    let l = LinearRgba::from(c);
    Vec4::new(l.red, l.green, l.blue, 1.0)
}

impl PixelMaterials {
    /// Задать материал из кода (если в materials.ron такого имени нет).
    pub fn define(&mut self, name: &str, def: MaterialDef) {
        self.extra.insert(name.to_string(), def);
    }

    pub fn has(&self, name: &str) -> bool {
        self.config.materials.contains_key(name) || self.extra.contains_key(name)
    }

    /// Материал по имени из materials.ron (неизвестное имя — ярко-малиновый, сразу видно).
    pub fn get(&mut self, assets: &mut Assets<PixelMat>, settings: &PixelSettings, name: &str, axis: Axis) -> Handle<PixelMat> {
        if let Some((h, _, _)) = self.made.iter().find(|(_, n, a)| n == name && *a == axis) {
            return h.clone();
        }
        let h = assets.add(PixelMat {
            base: StandardMaterial {
                base_color: Color::WHITE,
                perceptual_roughness: 1.0,
                metallic: 0.0,
                reflectance: 0.0,
                ..default()
            },
            extension: PixelSurface { u: self.uniform(settings, name, axis) },
        });
        self.made.push((h.clone(), name.to_string(), axis));
        h
    }

    pub fn uniform(&self, s: &PixelSettings, name: &str, axis: Axis) -> SurfaceUniform {
        let cfg = &self.config;
        let fallback = MaterialDef {
            pattern: Pattern::Flat,
            tones: vec!["#ff00ff".into()],
            freq: 3.0,
            density: None,
            edge: None,
            edge_threshold: 0.3,
            fog_color: None,
            fog: true,
            light: 1.0,
            variant: 0,
        };
        let def = cfg.materials.get(name).or_else(|| self.extra.get(name)).unwrap_or(&fallback);
        let tint = hex(&cfg.shadow_tint);
        let mut ramps = [Vec4::ZERO; 16];
        let tones = def.tones.len().clamp(1, 4);
        for (t, tone) in def.tones.iter().take(4).enumerate() {
            let c = hex(tone);
            for (k, f) in cfg.shade.iter().enumerate() {
                // Тёмные ступени не просто темнее, а холоднее (цвет теней тянется к shadow_tint).
                let pull = (1.0 - f) * cfg.shadow_tint_amount;
                let mix = |a: f32, b: f32| (a * f) * (1.0 - pull) + b * f * pull;
                ramps[t * 4 + k] = linear(Srgba::rgb(mix(c.red, tint.red), mix(c.green, tint.green), mix(c.blue, tint.blue)));
            }
        }
        let pattern = match def.pattern {
            Pattern::Flat => 0.0,
            Pattern::Wood => 1.0,
            Pattern::Rock => 2.0,
            Pattern::Grass => 3.0,
            Pattern::Metal => 4.0,
            Pattern::Ore => 5.0,
            Pattern::Slab => 6.0,
            Pattern::Brick => 7.0,
            Pattern::Bark => 8.0,
            Pattern::Planks => 9.0,
            Pattern::Stripped => 10.0,
            Pattern::Thatch => 11.0,
            Pattern::Shingle => 12.0,
            Pattern::Gem => 13.0,
            Pattern::GemTile => 14.0,
            Pattern::Meteor => 15.0,
        };
        // Сетка дизеринга — только в шахтах. Камни в ямах на улице и блоки построек (узоры с 6) без неё
        // (правки 2026-12-19).
        let street = name == "rock_dig" || pattern >= 6.0;
        let flags = (s.texel_snap as u32)
            | ((s.light_banding as u32) << 1)
            | (((s.fog && def.fog) as u32) << 2)
            | (((s.dither && !street) as u32) << 3);
        // У руды на месте оси — вариант узора.
        let axis = match (def.pattern, axis) {
            (Pattern::Ore | Pattern::Gem, _) => def.variant as f32,
            (_, Axis::X) => 0.0,
            (_, Axis::Y) => 1.0,
            (_, Axis::Z) => 2.0,
        };
        let seed = name.bytes().fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32)) % 997;
        SurfaceUniform {
            a: Vec4::new(def.density.unwrap_or(s.texel_density), s.light_bands as f32, s.dither_strength, flags as f32),
            b: Vec4::new(pattern, def.freq, seed as f32, axis),
            c: Vec4::new(s.fog_start, s.fog_end, cfg.light_scale * def.light, tones as f32),
            fog_color: linear(hex(def.fog_color.as_deref().unwrap_or("#000000"))),
            edge: match &def.edge {
                Some(e) => linear(hex(e)).truncate().extend(def.edge_threshold),
                None => Vec4::ZERO,
            },
            ramps,
        }
    }
}

pub struct PixelMaterialPlugin;

impl Plugin for PixelMaterialPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<PixelMat>::default())
            .insert_resource(PixelMaterials { config: MaterialConfig::load(), ..default() })
            .add_systems(Update, (reload_config, sync).chain());
    }
}

fn reload_config(time: Res<Time>, mut mats: ResMut<PixelMaterials>, mut next: Local<f32>, mut stamp: Local<Option<SystemTime>>) {
    if time.elapsed_secs() < *next {
        return;
    }
    *next = time.elapsed_secs() + 1.0;
    let Ok(m) = std::fs::metadata(crate::assets_dir().join(CONFIG)).and_then(|m| m.modified()) else {
        return;
    };
    if stamp.is_some() && *stamp != Some(m) {
        mats.config = MaterialConfig::load();
        mats.dirty = true;
        info!("materials.ron перечитан");
    }
    *stamp = Some(m);
}

/// Переписывает все материалы, когда поменялись настройки (F-клавиши, pixel.ron) или палитры.
fn sync(settings: Res<PixelSettings>, mut mats: ResMut<PixelMaterials>, mut assets: ResMut<Assets<PixelMat>>) {
    if !settings.is_changed() && !mats.dirty {
        return;
    }
    mats.dirty = false;
    let fresh: Vec<_> = mats.made.iter().map(|(h, n, a)| (h.clone(), mats.uniform(&settings, n, *a))).collect();
    for (h, u) in fresh {
        if let Some(mut m) = assets.get_mut(&h) {
            m.extension.u = u;
        }
    }
}
