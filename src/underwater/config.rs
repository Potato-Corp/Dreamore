//! Настройки подводной растительности: `assets/config/underwater_flora.ron` (Update 6.3).
//!
//! Один источник правды: значения по умолчанию — тот же файл, вшитый в exe (`include_str!`), поэтому
//! в тестах и без папки assets всё совпадает с игрой. Файл перечитывается на ходу (раз в секунду по
//! времени изменения); после смены `Flora.version` растёт и `stream` пересобирает всё вокруг.
//!
//! Чистые функции расстановки и сборщики мешей читают `cfg()` (общий снимок), а не ресурс: их зовут
//! и из тестов, и из потока генерации.

use bevy::prelude::*;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::{Arc, RwLock};
use std::time::SystemTime;

pub const CONFIG: &str = "config/underwater_flora.ron";
const BUILTIN: &str = include_str!("../../assets/config/underwater_flora.ron");
/// Сколько палитр влезает в материал (по 4 цвета).
pub const MAX_PALETTES: usize = 48;

#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Sway {
    pub speed: f32,
    pub amplitude: f32,
    /// Вторая волна вдоль листа/лопасти (во сколько раз чаще основной).
    pub wave: f32,
    /// Доля общего течения.
    pub current: f32,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct Seagrass {
    pub height: (f32, f32),
    pub density: f32,
    pub sway_speed: f32,
    pub sway_amplitude: f32,
    pub shore_blend: (f32, f32),
    pub base: [f32; 3],
    pub tip: [f32; 3],
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Caustics {
    pub size: f32,
    pub speed: f32,
    pub strength: f32,
    pub depth: f32,
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub texel_scale: f32,
    pub bands: u32,
    pub rim: f32,
    pub caustics: Caustics,
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Lod {
    pub decor_dist: f32,
    pub kelp_dist: f32,
    pub thin_from: f32,
    pub thin_keep: f32,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct Palette {
    pub name: String,
    pub base: [f32; 3],
    pub shadow: [f32; 3],
    pub highlight: [f32; 3],
    pub accent: [f32; 3],
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct FloraConfig {
    pub seed_salt: u64,
    pub seagrass_depth: (f32, f32),
    pub coral_depth: (f32, f32),
    pub kelp_depth: (f32, f32),
    pub depth_blend: f32,
    pub cluster_spacing: f32,
    pub cluster_chance: f32,
    pub cluster_radius: (f32, f32),
    pub corridor_width: f32,
    pub coral_per_cluster: (u32, u32),
    pub rocks_per_cluster: (u32, u32),
    pub coral_weights: [f32; 6],
    pub coral_size: (f32, f32),
    pub kelp_tufts_per_cluster: (u32, u32),
    pub deep_kelp_per_chunk: u32,
    pub kelp_blades: (u32, u32),
    pub kelp_height: (f32, f32),
    pub shore_clear_depth: f32,
    pub spawn_clear: f32,
    pub kelp_sway: Sway,
    pub soft_coral_sway: Sway,
    pub seagrass: Seagrass,
    pub look: Look,
    pub lod: Lod,
    pub palettes: Vec<Palette>,
    pub kind_palettes: BTreeMap<String, Vec<String>>,
}

impl Default for FloraConfig {
    fn default() -> Self {
        ron::from_str(BUILTIN).expect("вшитый underwater_flora.ron не читается")
    }
}

impl FloraConfig {
    fn load() -> Self {
        let path = crate::assets_dir().join(CONFIG);
        match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|s| ron::from_str::<Self>(&s).map_err(|e| e.to_string())) {
            Ok(c) => c,
            Err(e) => {
                warn!("{CONFIG}: {e}; беру вшитые значения");
                Self::default()
            }
        }
    }

    /// Номер палитры по имени (номер в таблице материала); нет такой — 0.
    pub fn palette(&self, name: &str) -> u32 {
        self.palettes.iter().position(|p| p.name == name).unwrap_or(0).min(MAX_PALETTES - 1) as u32
    }

    /// Палитра вида (`"branch"`, `"kelp"` …) по номеру варианта: одна и та же для одного варианта.
    pub fn palette_for(&self, kind: &str, variant: u32) -> u32 {
        match self.kind_palettes.get(kind) {
            Some(l) if !l.is_empty() => self.palette(&l[variant as usize % l.len()]),
            _ => 0,
        }
    }

    /// Все палитры по 4 цвета (основа, тень, блик, акцент) в линейном цвете для шейдера.
    pub fn palette_table(&self) -> [Vec4; MAX_PALETTES * 4] {
        let mut t = [Vec4::ZERO; MAX_PALETTES * 4];
        for (k, p) in self.palettes.iter().take(MAX_PALETTES).enumerate() {
            for (j, c) in [p.base, p.shadow, p.highlight, p.accent].into_iter().enumerate() {
                let l = crate::sky::linear(c);
                t[k * 4 + j] = Vec4::new(l[0], l[1], l[2], 1.0);
            }
        }
        t
    }
}

static CURRENT: RwLock<Option<Arc<FloraConfig>>> = RwLock::new(None);

/// Текущие настройки (снимок). До первой загрузки — вшитые.
pub fn cfg() -> Arc<FloraConfig> {
    if let Some(c) = CURRENT.read().ok().and_then(|g| g.clone()) {
        return c;
    }
    let c = Arc::new(FloraConfig::default());
    if let Ok(mut g) = CURRENT.write() {
        g.get_or_insert_with(|| c.clone());
    }
    c
}

/// Номер версии настроек: меняется после каждого перечитывания файла.
#[derive(Resource, Default)]
pub struct Flora {
    pub version: u32,
}

pub fn setup(mut flora: ResMut<Flora>) {
    let c = Arc::new(FloraConfig::load());
    if let Ok(mut g) = CURRENT.write() {
        *g = Some(c);
    }
    flora.version += 1;
}

/// Раз в секунду смотрит, не изменился ли файл, и перечитывает его.
pub fn reload(time: Res<Time>, mut flora: ResMut<Flora>, mut next: Local<f32>, mut stamp: Local<Option<SystemTime>>) {
    if time.elapsed_secs() < *next {
        return;
    }
    *next = time.elapsed_secs() + 1.0;
    let Ok(modified) = std::fs::metadata(crate::assets_dir().join(CONFIG)).and_then(|m| m.modified()) else { return };
    if stamp.replace(modified).is_none_or(|old| old == modified) {
        return;
    }
    let fresh = FloraConfig::load();
    if *cfg() != fresh {
        info!("{CONFIG} перечитан");
        if let Ok(mut g) = CURRENT.write() {
            *g = Some(Arc::new(fresh));
        }
        flora.version += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_config_parses_and_names_resolve() {
        let c = FloraConfig::default();
        assert!(c.palettes.len() <= MAX_PALETTES);
        for (kind, list) in &c.kind_palettes {
            for name in list {
                assert!(c.palettes.iter().any(|p| &p.name == name), "{kind}: нет палитры {name}");
            }
        }
        for kind in ["branch", "brain", "plate", "fan", "tube", "soft", "rock", "kelp"] {
            assert!(c.kind_palettes.contains_key(kind), "{kind}");
        }
        assert!((2..=4).contains(&c.look.bands));
    }
}
