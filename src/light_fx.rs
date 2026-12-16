//! Качество света (Prerelease 5, этап 2): Настройки → Графика → «Свет и тени».
//!
//! - Низкое: только карта теней 2048.
//! - Среднее: ещё тени в углах и под предметами (`near_pixels.wesl`, по глубине, без своего прохода).
//! - Высокое: карта теней 4096 и тени от ближайшей лампы (`qol::light_sources`).
//!
//! Встроенные SSAO и контактные тени Bevy не подошли: первому нужны нормали в prepass, где листвы
//! нет, вторые без TAA мерцают (шум меняется каждый кадр).

use crate::player::PlayerCamera;
use crate::save::Settings;
use crate::sky::{SkyLight, SkyState};
use bevy::light::DirectionalLightShadowMap;
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::extract_component::ExtractComponent;
use bevy::render::render_resource::ShaderType;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Quality {
    Low,
    Medium,
    High,
}

impl Quality {
    pub const ALL: [Self; 3] = [Self::Low, Self::Medium, Self::High];

    pub fn word(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }

    pub fn from_word(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|q| q.word() == s)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Low => "Низкое",
            Self::Medium => "Среднее",
            Self::High => "Высокое",
        }
    }

    fn shadow_map(self) -> usize {
        if self == Self::High { 4096 } else { 2048 }
    }
}

/// Тени по глубине для `near_pixels.wesl`, поля описаны там.
#[derive(Component, Clone, Copy, Default, ShaderType, ExtractComponent)]
#[extract_app(RenderApp)]
pub struct DepthLight {
    pub ao: Vec4,
    pub sun: Vec4,
    pub proj: Vec4,
    pub up: Vec4,
    pub heat: Vec4,
    /// Лучи в воде: сила (0 — глаза не в море), глубина глаз, м, время, с.
    pub sea: Vec4,
    /// Глаза в мире и оси мира X и Z в осях камеры.
    pub eye: Vec4,
    pub east: Vec4,
    pub south: Vec4,
}

const AO: f32 = 1.0;
const AO_RADIUS: f32 = 1.2;
const CONTACT: f32 = 0.7;
const CONTACT_LEN: f32 = 0.6;
/// Вдали тени в углах мельче пикселя и только рябят.
const FADE: (f32, f32) = (30.0, 60.0);
/// Марево Дюн: сдвиг картинки, пикселей при высоте 540 строк.
const HEAT: f32 = 8.0;
/// Лучи солнца в воде.
const SEA_RAYS: f32 = 0.8;

/// Настройка, с подменой для снимков: `DREAMORE_LIGHT=low|medium|high`.
pub fn quality(s: Option<&Settings>) -> Quality {
    static FORCED: std::sync::OnceLock<Option<Quality>> = std::sync::OnceLock::new();
    FORCED
        .get_or_init(|| std::env::var("DREAMORE_LIGHT").ok().and_then(|v| Quality::from_word(&v)))
        .unwrap_or_else(|| s.map_or(Quality::High, |s| s.light))
}

fn shadow_map(settings: Option<Res<Settings>>, mut map: ResMut<DirectionalLightShadowMap>) {
    let size = quality(settings.as_deref()).shadow_map();
    if map.size != size {
        map.size = size;
    }
}

fn depth_light(
    settings: Option<Res<Settings>>,
    sky: Res<SkyState>,
    time: Res<Time>,
    dunes: Res<crate::sky::SkyTint>,
    under: Res<crate::water::Underwater>,
    sun: Query<&DirectionalLight, With<SkyLight>>,
    mut cam: Query<(&GlobalTransform, &Projection, &mut DepthLight), With<PlayerCamera>>,
) {
    let on = quality(settings.as_deref()) > Quality::Low;
    for (tf, proj, mut d) in &mut cam {
        let Projection::Perspective(p) = proj else { continue };
        // Под землёй солнце погашено (`ambience` шахты, пещер, сектора): нет его и здесь.
        let k = sun.single().map_or(0.0, |l| (l.illuminance / 1500.0).min(1.0));
        let dir = tf.rotation().inverse() * sky.light().0;
        // Песок греет солнце: ночью, в пасмурный день и под землёй воздух спокоен.
        let hot = k * ((sky.sun_height - 0.04) / 0.22).clamp(0.0, 1.0) * (1.0 - 0.5 * sky.overcast);
        let tan = (p.fov * 0.5).tan();
        let (eye, inv) = (tf.translation(), tf.rotation().inverse());
        // Лучи — только от высокого солнца и в открытом море, не в туннелях.
        let rays = if on && under.active() && !crate::seacave::inside(eye) { SEA_RAYS * k * sky.day * (1.0 - 0.7 * sky.overcast) } else { 0.0 };
        *d = DepthLight {
            sea: Vec4::new(rays, under.eye_depth, time.elapsed_secs_wrapped(), if under.active() { 1.0 } else { 0.0 }),
            eye: eye.extend(0.0),
            east: (inv * Vec3::X).extend(0.0),
            south: (inv * Vec3::Z).extend(0.0),
            ao: if on { Vec4::new(AO, AO_RADIUS, CONTACT * k, CONTACT_LEN) } else { Vec4::ZERO },
            sun: dir.extend(0.0),
            proj: Vec4::new(tan * p.aspect_ratio, tan, FADE.0, FADE.1),
            up: (tf.rotation().inverse() * Vec3::Y).extend(tf.rotation().to_euler(EulerRot::YXZ).0),
            heat: Vec4::new(HEAT * dunes.amount.min(1.0) * hot, time.elapsed_secs_wrapped(), 0.0, 0.0),
        };
    }
}

pub struct LightFxPlugin;

impl Plugin for LightFxPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(DirectionalLightShadowMap { size: Quality::High.shadow_map() })
            .add_systems(Update, shadow_map)
            .add_systems(PostUpdate, depth_light.after(TransformSystems::Propagate));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_round_trip_and_grow() {
        for q in Quality::ALL {
            assert_eq!(Quality::from_word(q.word()), Some(q));
        }
        assert!(Quality::Low < Quality::Medium && Quality::Medium < Quality::High);
        assert_eq!(Quality::from_word("ultra"), None);
    }
}
