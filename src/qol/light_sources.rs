//! Общие источники света: настоящими становятся `MAX_REAL_LIGHTS` ближайших к игроку.

use crate::player::PlayerCamera;
use bevy::prelude::*;

pub const MAX_REAL_LIGHTS: usize = 8;
/// Горящая лампа считается ближе на столько метров: две равные не меняются местами.
const HYSTERESIS: f32 = 1.5;
/// Лампа разгорается и гаснет за столько секунд.
const FADE_SECS: f32 = 0.3;
/// Тень даёт только ближайшая чужая лампа не дальше этого, м (шесть проходов геометрии на лампу).
const SHADOW_DIST: f32 = 12.0;
/// Светлее этого на улице лампа теней не даёт (0 — ночь, 1 — день).
const SHADOW_DAY: f32 = 0.7;
/// Ближе к огню тени не считаются: иначе корпус лампы закрыл бы собой весь свет.
const SHADOW_NEAR: f32 = 0.45;

#[derive(Clone, Copy, Debug)]
pub struct LightProfile {
    pub color: Color,
    pub radius: f32,
    pub intensity: f32,
    /// Доля мерцания: 1 — обычное пламя, 0 — ровный свет.
    pub flicker: f32,
}

/// Источник. `PointLight` на той же сущности ведёт `manage`.
#[derive(Component)]
#[require(PointLight { intensity: 0.0, shadow_maps_enabled: false, ..default() }, Transform, Visibility::Hidden)]
pub struct LightSource {
    pub profile: LightProfile,
    /// Множитель яркости (два факела, слабое пламя); 0 — погашен.
    pub power: f32,
    /// Свет самого игрока: в отборе всегда первый.
    pub own: bool,
    real: bool,
    fade: f32,
    /// Последняя яркость: с ней погашенная лампа дотухает.
    last: f32,
}

impl LightSource {
    pub fn new(profile: LightProfile) -> Self {
        Self { profile, power: 1.0, own: false, real: false, fade: 0.0, last: 1.0 }
    }

    pub fn own(profile: LightProfile) -> Self {
        Self { own: true, power: 0.0, ..Self::new(profile) }
    }
}

#[derive(Clone, Copy, Debug)]
struct Candidate {
    key: u64,
    dist: f32,
    own: bool,
    real: bool,
}

/// Оставляет в списке только настоящие лампы: свои, потом ближайшие.
fn choose(list: &mut Vec<Candidate>, max: usize) {
    let score = |c: &Candidate| if c.own { -1.0 } else { c.dist - if c.real { HYSTERESIS } else { 0.0 } };
    list.sort_unstable_by(|a, b| score(a).total_cmp(&score(b)).then(a.key.cmp(&b.key)));
    list.truncate(max);
}

/// Мерцание: множители яркости (±10 %) и радиуса (±3 %).
fn flicker(t: f32, phase: f32) -> (f32, f32) {
    let n = {
        // Гладкий шум: случайные значения 7 раз в секунду.
        let x = t * 7.0 + phase * 13.0;
        let h = |i: f32| ((i * 12.9898 + phase).sin() * 43758.547).rem_euclid(1.0) * 2.0 - 1.0;
        let k = x.fract();
        h(x.floor()).lerp(h(x.floor() + 1.0), k * k * (3.0 - 2.0 * k))
    };
    let w = 0.45 * (t * 9.0 + phase).sin() + 0.25 * (t * 17.0 + phase * 1.3).sin() + 0.3 * n;
    (1.0 + 0.1 * w, 1.0 + 0.03 * w)
}

fn manage(
    time: Res<Time>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    mut q: Query<(Entity, &mut LightSource, &mut PointLight, &mut Visibility, &GlobalTransform)>,
    mut list: Local<Vec<Candidate>>,
    mut shown: Local<usize>,
    settings: Option<Res<crate::save::Settings>>,
    sky: Option<Res<crate::sky::SkyState>>,
) {
    let Ok(cam) = camera.single() else { return };
    let o = cam.translation();
    list.clear();
    list.extend(q.iter().filter(|s| s.1.power > 0.0).map(|(e, s, _, _, tf)| Candidate {
        key: e.to_bits(),
        dist: tf.translation().distance(o),
        own: s.own,
        real: s.real,
    }));
    choose(&mut list, MAX_REAL_LIGHTS);
    // Под землёй тени уже даёт налобный фонарь.
    let shadows = crate::light_fx::quality(settings.as_deref()) == crate::light_fx::Quality::High && o.y > 0.0
        // Днём тень лампы на солнце не видна, а стоит шесть лишних проходов по миру.
        && sky.is_none_or(|s| s.day < SHADOW_DAY);
    let caster = list.iter().find(|c| shadows && !c.own && c.dist < SHADOW_DIST).map(|c| c.key);
    let (t, step) = (time.elapsed_secs_wrapped(), time.delta_secs() / FADE_SECS);
    for (e, mut s, mut l, mut vis, _) in &mut q {
        let real = list.iter().any(|c| c.key == e.to_bits());
        let to = if real { 1.0f32 } else { 0.0 };
        let fade = s.fade + (to - s.fade).clamp(-step, step);
        if !real && s.fade == 0.0 {
            if *vis != Visibility::Hidden {
                *vis = Visibility::Hidden;
            }
            s.real = false;
            continue;
        }
        s.real = real;
        s.fade = fade;
        let phase = (e.to_bits() % 97) as f32 * 0.37;
        let (fi, fr) = flicker(t, phase);
        let k = s.profile.flicker;
        // Погашенная лампа (power 0) дотухает с последней яркостью.
        if s.power > 0.0 {
            s.last = s.power;
        }
        let power = s.last;
        l.color = s.profile.color;
        l.shadow_maps_enabled = caster == Some(e.to_bits());
        l.shadow_map_near_z = SHADOW_NEAR;
        l.intensity = s.profile.intensity * power * fade * (1.0 + (fi - 1.0) * k);
        l.range = s.profile.radius * (1.0 + (fr - 1.0) * k);
        vis.set_if_neq(Visibility::Inherited);
    }
    if cfg!(debug_assertions) && *shown != list.len() {
        *shown = list.len();
        debug!("ламп QoL горит: {}", list.len());
    }
}

pub struct LightSourcesPlugin;

impl Plugin for LightSourcesPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PostUpdate, manage.before(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(key: u64, dist: f32, real: bool) -> Candidate {
        Candidate { key, dist, own: false, real }
    }

    #[test]
    fn nearest_win_and_player_is_first() {
        let mut l: Vec<_> = (0..20).map(|i| c(i, 20.0 - i as f32, false)).collect();
        l.push(Candidate { key: 99, dist: 1000.0, own: true, real: false });
        choose(&mut l, MAX_REAL_LIGHTS);
        assert_eq!(l.len(), MAX_REAL_LIGHTS);
        assert_eq!(l[0].key, 99);
        assert!(l[1..].iter().all(|x| x.dist < 8.5));
    }

    #[test]
    fn close_rivals_do_not_swap() {
        let mut l = vec![c(1, 5.0, false), c(2, 6.0, true)];
        choose(&mut l, 1);
        assert_eq!(l[0].key, 2, "горящая держится при небольшой разнице");
        let mut l = vec![c(1, 4.0, false), c(2, 6.0, true)];
        choose(&mut l, 1);
        assert_eq!(l[0].key, 1);
        // Равные расстояния: выбор не зависит от порядка.
        for mut l in [vec![c(1, 5.0, false), c(2, 5.0, false)], vec![c(2, 5.0, false), c(1, 5.0, false)]] {
            choose(&mut l, 1);
            assert_eq!(l[0].key, 1);
        }
    }

    #[test]
    fn flicker_stays_in_bounds() {
        for i in 0..5000 {
            let (a, b) = flicker(i as f32 * 0.017, 3.3);
            assert!((0.9..=1.1).contains(&a) && (0.97..=1.03).contains(&b));
        }
    }
}
