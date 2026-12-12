//! Материалы шахты:
//! - камень стен — обычный матовый `StandardMaterial` (плоские грани, цвет из вершин,
//!   без кромок и обводок, металличность 0, шероховатость 1);
//! - `CrystalMaterial` — призмы кристаллов: пиксельная сетка, 4 полосы света, бегущие блики,
//!   мерцание и кромка, всё математикой без текстур (`assets/shaders/crystal_shader.wesl`).

use super::ore::Mineral;
use bevy::pbr::{ExtendedMaterial, MaterialExtension, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;

#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub struct CrystalShader {
    #[uniform(100)]
    pub shadow: Vec4,
    #[uniform(101)]
    pub mid: Vec4,
    #[uniform(102)]
    pub bright: Vec4,
    #[uniform(103)]
    pub rim: Vec4,
    /// rgb: цвет крапинок, w: их доля.
    #[uniform(104)]
    pub fleck: Vec4,
    /// x: пикселей на метр, y/z: пороги полос, w: порог «нет света».
    #[uniform(105)]
    pub params: Vec4,
}

impl MaterialExtension for CrystalShader {
    fn fragment_shader() -> ShaderRef {
        "shaders/crystal_shader.wesl".into()
    }
}

pub type CrystalMaterial = ExtendedMaterial<StandardMaterial, CrystalShader>;

/// Кромка только по настоящим острым рёбрам камня (rock_ridge.wesl).
#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub struct RockRidge {
    /// rgb: цвет кромки #cfd6e0, w: доля смешивания.
    #[uniform(100)]
    pub ridge: Vec4,
    /// x: порог ребра, y/z: дожим тёмного к чёрному.
    #[uniform(101)]
    pub params: Vec4,
}

impl MaterialExtension for RockRidge {
    fn fragment_shader() -> ShaderRef {
        "shaders/rock_ridge.wesl".into()
    }
}

pub type RockMaterial = ExtendedMaterial<StandardMaterial, RockRidge>;

pub struct MineFxPlugin;

impl Plugin for MineFxPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((MaterialPlugin::<CrystalMaterial>::default(), MaterialPlugin::<RockMaterial>::default()));
    }
}

fn lin(hex: u32) -> Vec4 {
    let c = Color::srgb_u8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8).to_linear();
    Vec4::new(c.red, c.green, c.blue, 1.0)
}

/// Матовый камень (стены шахты, бугры под кристаллами): цвет даёт вершина.
pub fn rock() -> StandardMaterial {
    StandardMaterial {
        perceptual_roughness: 1.0,
        metallic: 0.0,
        reflectance: 0.0,
        // Оболочка хода видна и изнутри изогнутых мест.
        cull_mode: None,
        double_sided: true,
        ..default()
    }
}

/// Пикселей кристалла на метр (одинаковые квадратные пиксели на всех гранях).
pub const CRYSTAL_PX: f32 = 28.0;

/// Материал призм минерала.
pub fn crystal(m: Mineral) -> CrystalMaterial {
    let [s, md, b, r] = super::gems::palette(m);
    ExtendedMaterial {
        base: StandardMaterial {
            perceptual_roughness: 0.45,
            metallic: 0.0,
            reflectance: 0.5,
            ..default()
        },
        extension: CrystalShader {
            shadow: lin(s),
            mid: lin(md),
            bright: lin(b),
            rim: lin(r),
            fleck: lin(0xeab308).with_w(super::gems::flecks(m)),
            params: Vec4::new(CRYSTAL_PX, 1.2, 0.0, 0.006),
        },
    }
}
