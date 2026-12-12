//! Общая тряска камеры: «травма» от ударов (`impulse`) и постоянные каналы гула (`set_rumble`).
//!
//! Применяется тем же путём, что пробуждение после смерти и удар при падении: `death_system::impact`
//! складывает `offset()` в `DeathCameraOffset` после расчёта камеры игрока. Только добавка: углы
//! взгляда игрока не меняются, мышь не блокируется. Руки висят на камере и трясутся вместе с ней.
//! `scale` — настройка 0..1 (0 — тряски нет совсем). Числа — `dunes::kevin::tuning`.

use crate::dunes::kevin::tuning as k;
use bevy::prelude::*;

/// Каналы постоянного гула (у каждого источника свой, складываются).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rumble {
    Kevin,
}

const CHANNELS: usize = 1;

#[derive(Resource, Debug, Clone, PartialEq)]
pub struct CameraShake {
    /// 0..1, спадает на `TRAUMA_DECAY` в секунду.
    pub trauma: f32,
    /// Сила гула по каналам 0..1 и сила медленного покачивания 0..1.
    rumble: [(f32, f32); CHANNELS],
    t: f32,
    /// Множитель всей тряски (настройка, 1 — полная).
    pub scale: f32,
    /// Толчок в сторону (промах Кевина): сдвиг в мире, наклон и крен (рад), возраст, с.
    kick: (Vec3, Vec2, f32),
}

impl Default for CameraShake {
    fn default() -> Self {
        Self { trauma: 0.0, rumble: [(0.0, 0.0); CHANNELS], t: 0.0, scale: 1.0, kick: (Vec3::ZERO, Vec2::ZERO, 1e9) }
    }
}

/// Гладкий шум около частоты `hz`: три синуса с несоизмеримыми частотами, примерно -1..1.
fn noise(t: f32, hz: f32, seed: f32) -> f32 {
    let w = std::f32::consts::TAU * hz;
    ((t * w * 0.81 + seed * 1.7).sin() + (t * w + seed * 4.3).sin() * 0.8 + (t * w * 1.33 + seed * 9.1).sin() * 0.6) / 2.4
}

impl CameraShake {
    /// Удар: добавить травму (0..1, сумма не больше 1).
    pub fn impulse(&mut self, trauma: f32) {
        self.trauma = (self.trauma + trauma.max(0.0)).min(1.0);
    }

    /// Гул канала: сила 0..1 и медленное покачивание 0..1 (ставится каждый кадр).
    pub fn set_rumble(&mut self, ch: Rumble, amp: f32, sway: f32) {
        self.rumble[ch as usize] = (amp.clamp(0.0, 1.0), sway.clamp(0.0, 1.0));
    }

    /// Толчок от точки удара: камеру отбрасывает по `away` (в мире) и наклоняет от удара.
    /// `yaw` — курс взгляда игрока (вперёд = поворот -Z).
    pub fn kick(&mut self, away: Vec3, yaw: f32) {
        let away = Vec3::new(away.x, 0.0, away.z).normalize_or_zero();
        let rot = Quat::from_rotation_y(yaw);
        let (fwd, right) = (rot * Vec3::NEG_Z, rot * Vec3::X);
        let a = k::KICK_DEG.to_radians();
        // Удар спереди — голову откидывает назад (взгляд вверх), сбоку — крен от удара.
        let tilt = Vec2::new(-away.dot(fwd) * a, -away.dot(right) * a);
        self.kick = (away * k::KICK_POS, tilt, 0.0);
    }

    pub fn advance(&mut self, dt: f32) {
        self.t = (self.t + dt) % 1000.0;
        self.kick.2 += dt;
        self.trauma = (self.trauma - k::TRAUMA_DECAY * dt).max(0.0);
    }

    /// Добавка к камере: сдвиг (м) и углы (наклон, курс, крен; радианы).
    pub fn offset(&self) -> (Vec3, Vec3) {
        let s = self.scale.clamp(0.0, 1.0);
        if s <= 0.0 {
            return (Vec3::ZERO, Vec3::ZERO);
        }
        let t = self.t;
        let mut pos = Vec3::ZERO;
        let mut rot = Vec3::ZERO;
        let tr = self.trauma * self.trauma;
        if tr > 0.0 {
            let f = k::TRAUMA_HZ;
            pos += Vec3::new(noise(t, f, 1.0), noise(t, f, 2.0), noise(t, f, 3.0)) * k::TRAUMA_POS * tr;
            rot += Vec3::new(
                noise(t, f, 4.0) * k::TRAUMA_PITCH_DEG,
                noise(t, f, 5.0) * k::TRAUMA_YAW_DEG,
                noise(t, f, 6.0) * k::TRAUMA_ROLL_DEG,
            )
            .map(f32::to_radians)
                * tr;
        }
        for (i, &(amp, sway)) in self.rumble.iter().enumerate() {
            if amp <= 0.0 && sway <= 0.0 {
                continue;
            }
            let seed = 10.0 + i as f32 * 7.0;
            let f = k::RUMBLE_HZ;
            pos += Vec3::new(noise(t, f, seed), noise(t, f, seed + 1.0), noise(t, f, seed + 2.0)) * k::RUMBLE_POS * amp;
            let r = k::RUMBLE_ROT_DEG.to_radians() * amp;
            rot.x += noise(t, f, seed + 3.0) * r;
            rot.z += noise(t, f, seed + 4.0) * r;
            rot.z += (t * std::f32::consts::TAU * k::SWAY_HZ).sin() * k::SWAY_DEG.to_radians() * sway;
        }
        if self.kick.2 < k::KICK_SECS {
            let x = self.kick.2 / k::KICK_SECS;
            let f = (1.0 - x).powi(3);
            pos += self.kick.0 * f;
            rot.x += self.kick.1.x * f;
            rot.z += self.kick.1.y * f;
        }
        // Суммарный поворот не больше SHAKE_MAX_DEG.
        let max = k::SHAKE_MAX_DEG.to_radians();
        let len = rot.length();
        if len > max {
            rot *= max / len;
        }
        (pos * s, rot * s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trauma_decays_to_zero() {
        let mut c = CameraShake::default();
        c.impulse(1.0);
        c.impulse(0.5);
        assert_eq!(c.trauma, 1.0);
        for _ in 0..(2.0 / (1.0 / 60.0)) as usize {
            c.advance(1.0 / 60.0);
        }
        assert_eq!(c.trauma, 0.0);
        assert_eq!(c.offset(), (Vec3::ZERO, Vec3::ZERO));
    }

    #[test]
    fn zero_setting_means_no_shake() {
        let mut c = CameraShake { scale: 0.0, ..default() };
        c.impulse(1.0);
        c.set_rumble(Rumble::Kevin, 1.0, 1.0);
        for i in 0..300 {
            c.advance(1.0 / 144.0);
            assert_eq!(c.offset(), (Vec3::ZERO, Vec3::ZERO), "кадр {i}");
        }
    }

    #[test]
    fn rotation_is_clamped_and_rumble_is_small() {
        let mut c = CameraShake::default();
        c.set_rumble(Rumble::Kevin, 1.0, 1.0);
        let mut max_pos: f32 = 0.0;
        for _ in 0..1000 {
            c.advance(1.0 / 144.0);
            let (p, r) = c.offset();
            max_pos = max_pos.max(p.abs().max_element());
            assert!(r.length() <= (k::RUMBLE_ROT_DEG * 2.0 + k::SWAY_DEG).to_radians() + 1e-4);
        }
        assert!(max_pos <= k::RUMBLE_POS * 1.01 && max_pos > k::RUMBLE_POS * 0.3, "{max_pos}");
        c.impulse(1.0);
        for _ in 0..200 {
            c.advance(1.0 / 144.0);
            assert!(c.offset().1.length() <= k::SHAKE_MAX_DEG.to_radians() + 1e-5);
        }
    }
}
