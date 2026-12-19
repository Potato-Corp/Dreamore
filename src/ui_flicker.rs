//! Мерцание текста в терминалах (Облучатель, торговый автомат, КПК, терминалы сектора):
//! как на старом ЭЛТ-мониторе (просьба 2026-12-05) меняется ЯРКОСТЬ цвета надписи, а не её
//! прозрачность: плавно и неровно, в пределах 75–100 %, у каждой строки свой ход (не синхронно).
//! Текст всегда виден. Терминал — окно с компонентом `Terminal`, мерцают все надписи внутри него.
//! Работает поверх цветов, которые ставят другие системы: если цвет поменяли не мы, он
//! становится новой основой.

use bevy::prelude::*;

/// Корень окна-терминала: надписи внутри мерцают.
#[derive(Component, Default)]
pub struct Terminal;

#[derive(Component)]
struct Flick {
    base: Color,
    wrote: Color,
    seed: f32,
}

fn hash(a: u32) -> f32 {
    let mut x = a.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x & 0xFFFF) as f32 / 65535.0
}

/// Гладкий шум 0..1 по времени: случайные значения в узлах, между ними плавный переход.
fn noise(x: f32, seed: u32) -> f32 {
    let i = x.floor();
    let f = x - i;
    let f = f * f * (3.0 - 2.0 * f);
    let a = hash((i as i32 as u32).wrapping_add(seed.wrapping_mul(7919)));
    let b = hash((i as i32 as u32).wrapping_add(1).wrapping_add(seed.wrapping_mul(7919)));
    a + (b - a) * f
}

/// Множитель яркости надписи в момент `t`: 0,75..1, плавно и неровно (два слоя шума
/// разной скорости и лёгкая рябь кадров, своя фаза у каждой строки). 90–100 % на глаз
/// было не видно (2026-12-05), поэтому шире.
pub fn level(t: f32, seed: f32) -> f32 {
    let s = (seed * 65_535.0) as u32;
    let slow = noise(t * 2.2 + seed * 37.0, s);
    let fast = noise(t * 7.5 + seed * 91.0, s ^ 0xA5A5);
    let ripple = 0.5 + 0.5 * (t * 23.0 + seed * 40.0).sin();
    let n = 0.55 * slow + 0.33 * fast + 0.12 * ripple;
    0.75 + 0.25 * n.clamp(0.0, 1.0)
}

/// Яркость цвета: множитель на RGB, прозрачность не трогаем.
fn scale(c: Color, k: f32) -> Color {
    let mut s = c.to_srgba();
    s.red *= k;
    s.green *= k;
    s.blue *= k;
    s.into()
}

#[allow(clippy::type_complexity)]
fn flicker(
    mut commands: Commands,
    time: Res<Time>,
    fresh: Query<(Entity, &TextColor), (Without<Flick>, Or<(With<Text>, With<TextSpan>)>)>,
    parents: Query<&ChildOf>,
    terminals: Query<(), With<Terminal>>,
    mut q: Query<(&mut TextColor, &mut Flick, &InheritedVisibility)>,
) {
    for (e, c) in &fresh {
        if parents.iter_ancestors(e).any(|a| terminals.contains(a)) {
            commands.entity(e).try_insert(Flick { base: c.0, wrote: c.0, seed: hash(e.index_u32()) });
        }
    }
    let t = time.elapsed_secs();
    for (mut c, mut f, seen) in &mut q {
        if !seen.get() {
            continue;
        }
        if c.0 != f.wrote {
            f.base = c.0;
        }
        let want = scale(f.base, level(t, f.seed));
        f.wrote = want;
        if c.0 != want {
            c.0 = want;
        }
    }
}

pub struct UiFlickerPlugin;

impl Plugin for UiFlickerPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PostUpdate, flicker.before(bevy::ui::UiSystems::Prepare));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn level_is_soft_and_smooth() {
        let mut prev = level(0.0, 0.37);
        for i in 1..5000 {
            let k = level(i as f32 / 60.0, 0.37);
            assert!((0.75..=1.0).contains(&k), "{k}");
            // За кадр (1/60 с) — плавно, без скачков.
            assert!((k - prev).abs() < 0.03, "скачок {prev} -> {k}");
            prev = k;
        }
        // У разных строк ход разный.
        assert!((0..50).any(|i| (level(i as f32 * 0.3, 0.1) - level(i as f32 * 0.3, 0.8)).abs() > 0.02));
    }

    #[test]
    fn brightness_not_alpha() {
        let c = scale(Color::srgba(0.5, 1.0, 0.5, 0.8), 0.9).to_srgba();
        assert!((c.alpha - 0.8).abs() < 1e-6 && (c.green - 0.9).abs() < 1e-6);
    }
}
