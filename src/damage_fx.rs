//! Отклик экрана на урон (Update 5, этап 5): красная пиксельная кромка.
//!
//! Следит за самим здоровьем, а не за сообщениями: любой урон, дошедший до игрока, виден одинаково.
//! Удар — кромка быстро проступает и плавно гаснет, сила — по доле потерянного здоровья; при малом
//! здоровье она слабо бьётся, как пульс. Середина экрана всегда чистая, а на терминале и пробуждении
//! кромки нет. Картинка крупными пикселями и ступенями, как остальная виньетка (`water_fx`).

use crate::death_system::DeathState;
use crate::hud::Vitals;
use crate::menu::Screen;
use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::ui::widget::NodeImageMode;

/// Проступает и гаснет, с.
const RISE: f32 = 0.07;
const FADE: f32 = 0.9;
/// Сила от потерянной доли здоровья: наименьшая, прибавка, предел.
const HIT: (f32, f32, f32) = (0.38, 1.5, 0.95);
/// Меньше этой доли здоровья — пульс; его сила и ударов в секунду.
const LOW: f32 = 0.25;
const PULSE: (f32, f32) = (0.34, 1.1);
/// Картинка: ширина, высота, ступеней прозрачности.
const SIZE: (u32, u32) = (128, 72);
const STEPS: f32 = 5.0;

#[derive(Component)]
struct HurtEdge;

#[derive(Default)]
struct Hurt {
    last: Option<f32>,
    /// Сила последнего удара и сколько секунд прошло.
    power: f32,
    age: f32,
    /// Показано сейчас.
    shown: f32,
}

/// Сила удара по доле потерянного здоровья. Мелкая убыль (округление) — ничего.
fn hit_power(lost: f32) -> f32 {
    if lost < 0.004 { 0.0 } else { (HIT.0 + lost * HIT.1).min(HIT.2) }
}

/// Яркость удара через `age` секунд.
fn hit_at(power: f32, age: f32) -> f32 {
    let up = (age / RISE).clamp(0.0, 1.0);
    let down = (1.0 - (age - RISE) / FADE).clamp(0.0, 1.0);
    power * up * down * down
}

/// Пульс малого здоровья (двойной толчок, как сердце).
fn pulse(share: f32, t: f32) -> f32 {
    if share >= LOW || share <= 0.0 {
        return 0.0;
    }
    let x = (t * PULSE.1).fract();
    let beat = (-((x - 0.15) / 0.09).powi(2)).exp() + 0.6 * (-((x - 0.42) / 0.11).powi(2)).exp();
    PULSE.0 * (1.0 - 0.5 * share / LOW) * (0.45 + 0.55 * beat.min(1.0))
}

fn image() -> Image {
    let (w, h) = SIZE;
    let mut data = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let u = (x as f32 + 0.5) / w as f32 * 2.0 - 1.0;
            let v = (y as f32 + 0.5) / h as f32 * 2.0 - 1.0;
            // Неровный край: соседние пиксели чуть сдвинуты.
            let n = ((x as f32 * 12.9898 + y as f32 * 78.233).sin() * 43758.547).fract().abs() - 0.5;
            let r = (u.abs().powf(2.6) + v.abs().powf(2.6)).powf(1.0 / 2.6);
            let k = ((r - 0.77) / 0.34 + n * 0.10).clamp(0.0, 1.0);
            let step = (k * STEPS).floor() / STEPS;
            let deep = 1.0 - 0.45 * step;
            data.extend([(205.0 * deep) as u8, (26.0 * deep) as u8, (34.0 * deep) as u8, (step * 215.0) as u8]);
        }
    }
    let size = Extent3d { width: w, height: h, depth_or_array_layers: 1 };
    let mut img = Image::new(size, TextureDimension::D2, data, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::default());
    img.sampler = ImageSampler::nearest();
    img
}

fn spawn(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    commands.spawn((
        HurtEdge,
        Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() },
        ImageNode { image: images.add(image()), color: Color::NONE, image_mode: NodeImageMode::Stretch, ..default() },
        // Под шкалами и хотбаром.
        GlobalZIndex(-1),
        Pickable::IGNORE,
        Visibility::Hidden,
    ));
}

fn show(
    time: Res<Time<Virtual>>,
    screen: Res<Screen>,
    vitals: Res<Vitals>,
    death: Res<DeathState>,
    mut s: Local<Hurt>,
    mut edge: Query<(&mut ImageNode, &mut Visibility), With<HurtEdge>>,
) {
    let share = vitals.health / vitals.max_health.max(1.0);
    if !death.alive() || !matches!(*screen, Screen::Playing | Screen::Pause | Screen::Settings) {
        // Смерть или меню: старое здоровье не сравниваем с новым.
        *s = Hurt::default();
    } else {
        let dt = time.delta_secs();
        s.age += dt;
        let power = hit_power(s.last.map_or(0.0, |l| l - share));
        // Слабый удар не гасит ещё яркий след сильного.
        if power > 0.0 && power >= hit_at(s.power, s.age) {
            s.power = power;
            s.age = 0.0;
        }
        s.last = Some(share);
        s.shown = hit_at(s.power, s.age).max(pulse(share, time.elapsed_secs()));
    }
    for (mut img, mut vis) in &mut edge {
        let on = s.shown > 0.004;
        vis.set_if_neq(if on { Visibility::Inherited } else { Visibility::Hidden });
        if on {
            img.color = Color::WHITE.with_alpha(s.shown);
        }
    }
}

pub struct DamageFxPlugin;

impl Plugin for DamageFxPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn).add_systems(Update, show.after(crate::survival::SurvivalSystems));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hit_rises_fast_and_fades_smoothly() {
        assert_eq!(hit_power(0.0), 0.0);
        assert!(hit_power(0.05) < hit_power(0.3) && hit_power(9.0) <= HIT.2);
        assert_eq!(hit_at(0.8, 0.0), 0.0);
        assert!((hit_at(0.8, RISE) - 0.8).abs() < 1e-5);
        assert_eq!(hit_at(0.8, RISE + FADE), 0.0);
        let mut last = 1.0;
        for i in 0..50 {
            let a = hit_at(0.8, RISE + FADE * i as f32 / 50.0);
            assert!(a <= last);
            last = a;
        }
    }

    #[test]
    fn pulse_only_at_low_health() {
        assert_eq!(pulse(0.5, 1.0), 0.0);
        assert_eq!(pulse(0.0, 1.0), 0.0);
        for i in 0..100 {
            let p = pulse(0.1, i as f32 * 0.03);
            assert!(p > 0.05 && p <= PULSE.0);
        }
    }

    #[test]
    fn middle_of_the_screen_stays_clear() {
        let img = image();
        let d = img.data.unwrap();
        let (w, h) = SIZE;
        for y in h / 4..h * 3 / 4 {
            for x in w / 4..w * 3 / 4 {
                assert_eq!(d[((y * w + x) * 4 + 3) as usize], 0);
            }
        }
        assert!(d[3] > 150, "угол закрашен");
    }
}
