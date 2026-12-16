//! Погода неба: ясно, обычные облака, пасмурно.
//!
//! Погода и кометы берутся из настоящего времени (UTC): у всех игроков сети небо одинаковое без
//! обмена по сети, а в сохранении ничего хранить не нужно. /tick на них не влияет.
//! Проверка: `/sky clear|normal|cloudy|comet|auto`, для снимков `DREAMORE_SKY=0..1`.

use super::clouds::Rng;
use super::{SkyState, mix3, smoothstep};
use bevy::prelude::*;
use std::time::{SystemTime, UNIX_EPOCH};

/// Сколько держится одна погода и за сколько сменяется следующей, с.
const SLOT: f64 = 600.0;
const CHANGE: f64 = 180.0;
/// Быстрее этого облачность не меняется (1/с): часы могли перевести, а команда — сменить погоду сразу.
const MAX_RATE: f32 = 0.08;
/// Обычное небо, каким оно было до погоды.
pub const NORMAL: f32 = 0.4;

#[derive(Resource)]
pub struct Weather {
    /// Облачность: 0 — ясно, `NORMAL` — обычные облака, 1 — пасмурно.
    pub cloudy: f32,
    /// Задано командой или для снимка.
    forced: Option<f32>,
    ready: bool,
}

impl Default for Weather {
    fn default() -> Self {
        let env = std::env::var("DREAMORE_SKY").ok().and_then(|v| v.parse().ok());
        // Снимки должны быть одинаковыми в любой час.
        let forced = env.or(crate::shot::active().then_some(NORMAL));
        Self { cloudy: NORMAL, forced, ready: false }
    }
}

/// Настоящее время, с.
pub fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

/// Случайные числа отрезка времени `slot`: одинаковые у всех.
pub fn slot_rng(slot: i64, salt: u64) -> Rng {
    let mut r = Rng::new((slot as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ salt);
    // Первые числа у соседних зёрен похожи.
    for _ in 0..4 {
        r.next();
    }
    r
}

fn slot_cloudy(slot: i64) -> f32 {
    let mut r = slot_rng(slot, 0x5EED);
    match r.next() {
        k if k < 0.3 => r.range(0.0, 0.12),
        k if k < 0.7 => r.range(0.3, 0.5),
        _ => r.range(0.85, 1.0),
    }
}

/// Облачность в момент `t`: держится весь отрезок, в конце плавно переходит к следующему.
fn cloudy_at(t: f64) -> f32 {
    let slot = (t / SLOT).floor();
    let k = ((t - slot * SLOT - (SLOT - CHANGE)) / CHANGE) as f32;
    let (a, b) = (slot_cloudy(slot as i64), slot_cloudy(slot as i64 + 1));
    a + (b - a) * smoothstep(0.0, 1.0, k)
}

impl Weather {
    pub fn step(&mut self, dt: f32) {
        let to = self.forced.unwrap_or_else(|| cloudy_at(now()));
        let max = if self.ready { MAX_RATE * dt } else { f32::MAX };
        self.ready = true;
        self.cloudy += (to - self.cloudy).clamp(-max, max);
    }

    /// Насколько пасмурно, 0..1: обычные облака света не убавляют.
    pub fn overcast(&self) -> f32 {
        smoothstep(NORMAL + 0.1, 1.0, self.cloudy)
    }

    /// В пасмурный день небо серо-лиловое, солнце и звёзды слабее.
    pub fn apply(&self, s: &mut SkyState) {
        let o = self.overcast();
        s.overcast = o;
        let k = 0.1 + 0.9 * s.day;
        s.top = mix3(s.top, [0.50 * k, 0.58 * k, 0.76 * k], o * 0.7);
        s.horizon = mix3(s.horizon, [0.76 * k, 0.79 * k, 0.88 * k], o * 0.6 * (1.0 - 0.5 * s.sunset));
        s.sunset *= 1.0 - 0.4 * o;
        s.stars *= 1.0 - 0.5 * o;
        // Ясный полдень: синева чуть глубже.
        let clear = 1.0 - smoothstep(0.0, NORMAL - 0.1, self.cloudy);
        s.top = mix3(s.top, [0.16 * k, 0.48 * k, 0.98 * k], clear * 0.5 * s.day * (1.0 - s.sunset));
    }
}

/// /sky — погода для проверок.
pub fn command(
    mut cmds: MessageReader<crate::chat::ChatCommand>,
    mut weather: ResMut<Weather>,
    mut comet: ResMut<super::comet::CometNow>,
) {
    for c in cmds.read() {
        match c.0.trim().strip_prefix("sky ").map(str::trim) {
            Some("clear") => weather.forced = Some(0.0),
            Some("normal") => weather.forced = Some(NORMAL),
            Some("cloudy") => weather.forced = Some(1.0),
            Some("auto") => weather.forced = None,
            Some("comet") => comet.0 = Some(now()),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weather_is_smooth_and_varied() {
        let (mut clear, mut cloudy, mut last) = (0, 0, cloudy_at(0.0));
        for i in 1..200_000 {
            let c = cloudy_at(i as f64 * 5.0);
            assert!((0.0..=1.0).contains(&c) && (c - last).abs() < 0.06, "{last} -> {c}");
            clear += u32::from(c < 0.15);
            cloudy += u32::from(c > 0.8);
            last = c;
        }
        for n in [clear, cloudy] {
            assert!((30_000..80_000).contains(&n), "ясно {clear}, пасмурно {cloudy}");
        }
    }

    #[test]
    fn normal_sky_is_unchanged() {
        let w = Weather { cloudy: NORMAL, forced: None, ready: true };
        for t in [600.0, 1180.0, 1500.0] {
            let (a, mut b) = (super::super::sky_state(t), super::super::sky_state(t));
            w.apply(&mut b);
            assert_eq!((a.top, a.horizon, a.stars, a.sunset), (b.top, b.horizon, b.stars, b.sunset));
        }
    }
}
