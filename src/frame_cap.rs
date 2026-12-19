//! Предел FPS (Настройки → Графика): игра ждёт в конце кадра, пока не выйдет его время.
//! Вертикальная синхронизация ограничивает кадры сама, отдельно от этого. Снимки и замеры пределом не
//! связаны, если не задан `DREAMORE_FPS=<число>`.
//! FPS Reducer (там же, по умолчанию выключен): окно свёрнуто или не активно, либо игрок `AFK` секунд
//! ничего не трогает — `REDUCED` кадров в секунду. Любая клавиша, мышь или возврат в окно снимают предел сразу.

use bevy::input::mouse::{MouseMotion, MouseWheel};
use bevy::prelude::*;
use std::time::{Duration, Instant};

/// Что можно выбрать; 0 — без предела.
pub const STEPS: [u32; 9] = [30, 60, 75, 90, 120, 144, 165, 240, 0];

/// Номер значения в `STEPS`; незнакомое число — ближайшее сверху.
fn index(v: u32) -> usize {
    if v == 0 {
        return STEPS.len() - 1;
    }
    STEPS.iter().position(|s| *s >= v || *s == 0).unwrap_or(STEPS.len() - 1)
}

pub fn nearest(v: u32) -> u32 {
    STEPS[index(v)]
}

/// Следующее (`d` = 1) или предыдущее (−1) значение; на краях стоит.
pub fn step(v: u32, d: i32) -> u32 {
    STEPS[(index(v) as i32 + d).clamp(0, STEPS.len() as i32 - 1) as usize]
}

/// Когда должен начаться следующий кадр. Отсчёт от прошлого срока, а не от «сейчас»: иначе каждый
/// недосып копился бы, и вместо 60 выходило 58. Отставание больше кадра не догоняется рывком.
fn next(due: Instant, now: Instant, frame: Duration) -> Instant {
    if now > due + frame { now } else { due + frame }
}

/// Последние полтора миллисекунды крутимся: сон Windows просыпается с опозданием.
const SPIN: Duration = Duration::from_micros(1500);

/// FPS Reducer: сколько кадров оставлять и через сколько без действий.
const REDUCED: u32 = 15;
const AFK: Duration = Duration::from_secs(60);

/// Предел с учётом FPS Reducer.
fn limit_now(limit: u32, reducer: bool, focused: bool, idle: Duration) -> u32 {
    if reducer && (!focused || idle >= AFK) { if limit == 0 { REDUCED } else { limit.min(REDUCED) } } else { limit }
}

#[allow(clippy::too_many_arguments)]
fn cap(
    settings: Res<crate::save::Settings>,
    window: Query<&Window, With<bevy::window::PrimaryWindow>>,
    (keys, buttons): (Res<ButtonInput<KeyCode>>, Res<ButtonInput<MouseButton>>),
    (mut motion, mut wheel): (MessageReader<MouseMotion>, MessageReader<MouseWheel>),
    mut due: Local<Option<Instant>>,
    mut forced: Local<Option<Option<u32>>>,
    mut touched: Local<Option<Instant>>,
) {
    let moved = motion.read().count() + wheel.read().count() > 0;
    let now = Instant::now();
    // Титры и концовку смотрят, не трогая клавиш.
    if moved || touched.is_none() || keys.get_pressed().next().is_some() || buttons.get_pressed().next().is_some() || crate::sector::ending::playing() {
        *touched = Some(now);
    }
    let idle = touched.map_or(Duration::ZERO, |t| now - t);
    let focused = window.single().is_ok_and(|w| w.focused);
    let forced = *forced.get_or_insert_with(|| std::env::var("DREAMORE_FPS").ok().and_then(|v| v.parse().ok()));
    let limit = forced.unwrap_or(if crate::shot::active() { 0 } else { limit_now(settings.fps_limit, settings.fps_reducer, focused, idle) });
    if limit == 0 {
        *due = None;
        return;
    }
    let frame = Duration::from_secs_f64(1.0 / f64::from(limit));
    let mut at = *due.get_or_insert_with(Instant::now);
    // Предел только что вырос: не дожидаться срока, назначенного для 15 кадров.
    if at > now + frame {
        at = now;
    }
    let left = at.saturating_duration_since(Instant::now());
    if left > SPIN {
        std::thread::sleep(left - SPIN);
    }
    while Instant::now() < at {
        std::hint::spin_loop();
    }
    *due = Some(next(at, Instant::now(), frame));
}

pub struct FrameCapPlugin;

impl Plugin for FrameCapPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Last, cap);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_walk_and_stop_at_the_ends() {
        assert_eq!(step(0, 1), 0);
        assert_eq!(step(0, -1), 240);
        assert_eq!(step(30, -1), 30);
        assert_eq!((step(144, 1), step(144, -1)), (165, 120));
        assert_eq!((nearest(100), nearest(999), nearest(0), nearest(60)), (120, 0, 0, 60));
    }

    #[test]
    fn reducer_only_when_away() {
        let (zero, long) = (Duration::ZERO, AFK);
        assert_eq!(limit_now(0, false, false, long), 0, "выключен — не вмешивается");
        assert_eq!(limit_now(0, true, true, zero), 0);
        assert_eq!(limit_now(144, true, true, AFK - Duration::from_secs(1)), 144);
        assert_eq!((limit_now(0, true, false, zero), limit_now(144, true, true, long)), (REDUCED, REDUCED));
    }

    #[test]
    fn late_frames_are_not_chased() {
        let (t, f) = (Instant::now(), Duration::from_millis(10));
        assert_eq!(next(t, t + Duration::from_millis(3), f), t + f, "срок от срока");
        let late = t + Duration::from_millis(50);
        assert_eq!(next(t, late, f), late);
    }
}
