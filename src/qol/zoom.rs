//! Зум: пока зажата Z, камера плавно приближает, колесо мыши меняет силу (2–8 раз).
//! Мышь при этом медленнее во столько же раз. Камера отражений воды идёт следом, иначе
//! отражения разъехались бы с картинкой. Рука не меняется: у неё своя камера.

use crate::player::{FOV_DEGREES, PlayerCamera};
use crate::water::ReflectionCamera;
use bevy::input::mouse::{AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;

const KEY: KeyCode = KeyCode::KeyZ;
const POWER: (f32, f32) = (2.0, 8.0);
const START: f32 = 3.0;
/// Скорость перехода, 1/с.
const RATE: f32 = 11.0;

#[derive(Resource)]
pub struct Zoom {
    pub held: bool,
    /// Во сколько раз приближено сейчас.
    now: f32,
    power: f32,
}

impl Default for Zoom {
    fn default() -> Self {
        Self { held: false, now: 1.0, power: START }
    }
}

impl Zoom {
    /// Множитель скорости мыши.
    pub fn slow(&self) -> f32 {
        1.0 / self.now
    }

    fn fov(&self) -> f32 {
        2.0 * ((FOV_DEGREES.to_radians() * 0.5).tan() / self.now).atan()
    }

    fn step(&mut self, held: bool, notches: f32, dt: f32) {
        if !held {
            self.power = START;
        } else if self.held {
            self.power = (self.power * 1.2f32.powf(notches)).clamp(POWER.0, POWER.1);
        }
        self.held = held;
        let to = if held { self.power } else { 1.0 };
        self.now += (to - self.now) * (1.0 - (-RATE * dt).exp());
        if (self.now - to).abs() < 0.002 {
            self.now = to;
        }
    }
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn zoom(
    time: Res<Time<Real>>,
    keys: Res<ButtonInput<KeyCode>>,
    scroll: Res<AccumulatedMouseScroll>,
    (screen, chat, ui, map): (Res<crate::menu::Screen>, Res<crate::chat::ChatState>, Res<crate::inventory::InventoryUi>, Res<crate::map::MapUi>),
    lock: Res<crate::hands::HandLock>,
    death: Res<crate::death_system::DeathState>,
    mut zoom: ResMut<Zoom>,
    mut cams: Query<&mut Projection, Or<(With<PlayerCamera>, With<ReflectionCamera>)>>,
) {
    let free = *screen == crate::menu::Screen::Playing && !chat.open && !ui.open && !ui.typing && !map.busy() && !lock.0 && death.alive();
    let notches = match scroll.unit {
        MouseScrollUnit::Line => scroll.delta.y,
        MouseScrollUnit::Pixel => scroll.delta.y / 40.0,
    };
    zoom.step(free && keys.pressed(KEY), notches, time.delta_secs());
    let fov = zoom.fov();
    for mut p in &mut cams {
        let far_off = matches!(&*p, Projection::Perspective(q) if (q.fov - fov).abs() > 1e-5);
        if far_off && let Projection::Perspective(q) = &mut *p {
            q.fov = fov;
        }
    }
}

pub struct ZoomPlugin;

impl Plugin for ZoomPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Zoom>().add_systems(Update, zoom);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zooms_in_and_returns_exactly() {
        let mut z = Zoom::default();
        let base = z.fov();
        assert!((base - FOV_DEGREES.to_radians()).abs() < 1e-5);
        (0..120).for_each(|_| z.step(true, 0.0, 1.0 / 60.0));
        assert_eq!(z.now, START);
        (0..120).for_each(|_| z.step(true, 1.0, 1.0 / 60.0));
        assert_eq!(z.now, POWER.1);
        (0..240).for_each(|_| z.step(false, 0.0, 1.0 / 60.0));
        assert_eq!((z.now, z.fov()), (1.0, base));
    }
}
