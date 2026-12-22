//! Материал рельефа с каустиками на морском дне (`assets/shaders/terrain.wesl`).
//!
//! Это обычный материал рельефа (StandardMaterial с текстурой), к которому шейдер-расширение
//! добавляет бегущую сетку бликов: только там, где над клеткой море (в меше чанка `uv_b.x` = 1,
//! `build_chunk_mesh`), слабее с глубиной и ночью, ступенькой на сетке пикселей мира (pixel.ron).
//! Размер, скорость, сила и глубина — те же, что у флоры (`underwater_flora.ron`, `look.caustics`).

use bevy::pbr::{ExtendedMaterial, MaterialExtension, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;

#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub struct SeabedUniform {
    /// Каустики: размер ячейки, скорость, сила, уровень воды.
    pub c: Vec4,
    /// x: глубина затухания, y: текселей на метр, z: ночь 0..1, w: включены ли (0/1).
    pub d: Vec4,
}

#[derive(Asset, AsBindGroup, TypePath, Clone, Debug, Default)]
pub struct Seabed {
    #[uniform(100)]
    pub u: SeabedUniform,
}

impl MaterialExtension for Seabed {
    fn fragment_shader() -> ShaderRef {
        "shaders/terrain.wesl".into()
    }
}

pub type TerrainMaterial = ExtendedMaterial<StandardMaterial, Seabed>;

pub struct SeabedPlugin;

impl Plugin for SeabedPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<TerrainMaterial>::default()).add_systems(Update, sync);
    }
}

/// Данные шейдера: каустики из настроек флоры, плотность пикселей из pixel.ron.
pub fn uniform(texels: f32, night: f32) -> SeabedUniform {
    let k = crate::underwater::config::cfg().look.caustics;
    SeabedUniform {
        c: Vec4::new(k.size, k.speed, k.strength, crate::water::WATER_Y),
        d: Vec4::new(k.depth, texels, night, 1.0),
    }
}

/// Ночь, пиксели и настройки флоры — в материал. Ночь ступенями по 0,1: материал, меняющийся
/// каждый кадр, дорог (Bevy пересчитывает рамки всех мешей с ним).
fn sync(
    h: Option<Res<super::TerrainMat>>,
    pixel: Option<Res<crate::pixel::PixelSettings>>,
    cycle: Option<Res<crate::sky::DayCycle>>,
    flora: Option<Res<crate::underwater::config::Flora>>,
    mut last: Local<Option<(f32, f32, u32)>>,
    mut mats: ResMut<Assets<TerrainMaterial>>,
) {
    let Some(h) = h else { return };
    let night = cycle.map_or(0.0, |c| (crate::map::night_k(c.time) * 10.0).round() / 10.0);
    let texels = pixel.map_or(16.0, |p| p.texel_density);
    let want = (night, texels, flora.map_or(0, |f| f.version));
    if *last == Some(want) {
        return;
    }
    if let Some(mut m) = mats.get_mut(&h.1) {
        m.extension.u = uniform(texels, night);
        *last = Some(want);
    }
}
