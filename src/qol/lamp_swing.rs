//! Висящий фонарь качается на цепочке, если задеть его головой (Prerelease, этап B).
//! Поворот вокруг крюка (у меша фонаря на цепочке начало — в крюке), маятник затухает сам.
//! Качаются все висящие: фонарь-станция, фонарь беседки и лампа-постройка (правки 2026-12-12c:
//! фонарь беседки и лампа-блок стояли «как булыжник»). Толкает и прыжок снизу, не только шаг вбок.

use crate::player::{Player, PlayerCamera};
use bevy::prelude::*;

/// Маятник висящего фонаря: отклонение (x — вокруг X, y — вокруг Z, рад) и скорость.
#[derive(Component, Debug)]
pub struct Swing {
    angle: Vec2,
    speed: Vec2,
    /// Пока голова в фонаре — новый толчок не даётся.
    touching: bool,
    /// Середина фонаря под крюком (м).
    len: f32,
}

impl Default for Swing {
    fn default() -> Self {
        Self::new((crate::craft::LAMP_CHAIN as f32 + 2.5) * crate::camp::models::VOX)
    }
}

/// Насколько близко голова задевает фонарь.
const BUMP: f32 = 0.42;

impl Swing {
    /// Маятник длиной `len` м (от крюка до середины фонаря).
    pub fn new(len: f32) -> Self {
        Self { angle: Vec2::ZERO, speed: Vec2::ZERO, touching: false, len }
    }

    fn drop_len(&self) -> f32 {
        self.len
    }

    /// Толчок в мире (м/с) — горизонтальная скорость головы.
    fn push(&mut self, v: Vec3) {
        let l = self.drop_len();
        // Скорость низа маятника → угловая: толкают вдоль Z — поворот вокруг X, вдоль X — вокруг Z.
        self.speed += Vec2::new(v.z, -v.x) / l * 0.8;
    }

    fn step(&mut self, dt: f32) {
        let g = 9.8 / self.drop_len();
        let acc = -self.angle * g - self.speed * 0.6;
        self.speed += acc * dt;
        self.angle = (self.angle + self.speed * dt).clamp(Vec2::splat(-1.0), Vec2::splat(1.0));
    }

    fn rotation(&self) -> Quat {
        Quat::from_rotation_x(self.angle.x) * Quat::from_rotation_z(self.angle.y)
    }
}

fn swing(time: Res<Time>, cam: Query<&GlobalTransform, With<PlayerCamera>>, player: Query<&Player>, mut q: Query<(&mut Swing, &mut Transform)>) {
    let dt = time.delta_secs().clamp(1e-4, 1.0 / 30.0);
    let (Ok(cam), Ok(pl)) = (cam.single(), player.single()) else { return };
    let head = cam.translation();
    for (mut s, mut tf) in &mut q {
        let yaw = tf.rotation.to_euler(EulerRot::YXZ).0;
        let hook = tf.translation;
        // Где сейчас фонарь (с учётом качания).
        let body = hook + Quat::from_rotation_y(yaw) * s.rotation() * Vec3::NEG_Y * s.drop_len();
        let near = (body - head).length() < BUMP;
        let mut v = pl.velocity.with_y(0.0);
        // Прыжок головой снизу: толкает от головы в сторону, куда смещён фонарь.
        if pl.velocity.y.abs() > 0.5 {
            let away = (body - head).with_y(0.0).normalize_or(Vec3::X);
            v += away * pl.velocity.y.abs() * 0.6;
        }
        if near && !s.touching && v.length() > 0.3 {
            s.push(Quat::from_rotation_y(-yaw) * v);
            // Правки 2026-12-12c, этап E: звякнул фонарь.
            crate::sound::play_at(crate::sound::SfxId::LampPush, body);
        }
        s.touching = near;
        if s.angle.length() < 1e-3 && s.speed.length() < 1e-3 {
            continue;
        }
        s.step(dt);
        tf.rotation = Quat::from_rotation_y(yaw) * s.rotation();
    }
}

pub struct LampSwingPlugin;

impl Plugin for LampSwingPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, swing);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bump_swings_then_settles() {
        let mut s = Swing::default();
        s.push(Vec3::new(0.0, 0.0, 4.0));
        let mut most = 0.0f32;
        for _ in 0..60 {
            s.step(1.0 / 60.0);
            most = most.max(s.angle.length());
        }
        assert!(most > 0.15, "{most}");
        for _ in 0..60 * 30 {
            s.step(1.0 / 60.0);
        }
        assert!(s.angle.length() < 0.02, "{s:?}");
    }
}
