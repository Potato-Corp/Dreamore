//! Параметры рыбалки из `assets/config/fishing.ron` (перечитываются раз в секунду).

use bevy::prelude::*;
use serde::Deserialize;
use std::time::SystemTime;

const FILE: &str = "config/fishing.ron";
const EMBEDDED: &str = include_str!("../../assets/config/fishing.ron");

#[derive(Resource, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct FishingConfig {
    pub charge_secs: f32,
    pub min_speed: f32,
    pub max_speed: f32,
    pub up_bias: f32,
    pub gravity: f32,
    pub bite_min: f32,
    pub bite_max: f32,
    pub bite_window: f32,
    pub pull_every: (f32, f32),
    pub reel_secs: f32,
    pub reel_spin: f32,
    pub perfect_share: f32,
    pub catch_secs: f32,
    pub show_secs: f32,
    pub max_line: f32,
    pub max_bend: f32,
}

impl Default for FishingConfig {
    fn default() -> Self {
        ron::from_str(EMBEDDED).unwrap_or(FishingConfig {
            charge_secs: 1.2,
            min_speed: 5.0,
            max_speed: 15.0,
            up_bias: 0.35,
            gravity: 16.0,
            bite_min: 3.0,
            bite_max: 9.0,
            bite_window: 1.0,
            pull_every: (0.9, 2.4),
            reel_secs: 1.4,
            reel_spin: 16.0,
            perfect_share: 0.4,
            catch_secs: 0.9,
            show_secs: 1.3,
            max_line: 32.0,
            max_bend: 55.0,
        })
    }
}

impl FishingConfig {
    pub fn load() -> Self {
        let path = crate::assets_dir().join(FILE);
        match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|s| ron::from_str(&s).map_err(|e| e.to_string())) {
            Ok(c) => c,
            Err(e) => {
                warn!("{}: {e}", path.display());
                Self::default()
            }
        }
    }
}

pub fn reload(time: Res<Time>, mut cfg: ResMut<FishingConfig>, mut next: Local<f32>, mut stamp: Local<Option<SystemTime>>) {
    if time.elapsed_secs() < *next {
        return;
    }
    *next = time.elapsed_secs() + 1.0;
    let Ok(m) = std::fs::metadata(crate::assets_dir().join(FILE)).and_then(|m| m.modified()) else {
        return;
    };
    if stamp.is_some_and(|s| s != m) {
        *cfg = FishingConfig::load();
        info!("fishing.ron перечитан");
    }
    *stamp = Some(m);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_config_parses() {
        assert!(ron::from_str::<FishingConfig>(EMBEDDED).is_ok());
    }
}
