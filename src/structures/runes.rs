//! Знаки древнего народа (`sunken::glyph`, окно чтения `rune_ui`): один набор правил на камни и на экран.
//!
//! Знак — ломаные и дуги в квадрате −1..1. Восемь семейств (волна, глаз, ветвь, ступени, спираль, лестница,
//! лучи, чаша), у каждого свои случайные размеры, наклон и приметы, плюс общий мотив народа: незамкнутая дуга или
//! пара скоб. Зерно → всегда тот же знак.

use super::geo::Dice;
use bevy::prelude::*;
use std::f32::consts::{PI, TAU};

#[derive(Default, Clone, Debug)]
pub struct Rune {
    /// Черты в том порядке, в каком их «пишут».
    pub strokes: Vec<Vec<Vec2>>,
    pub dots: Vec<Vec2>,
}

fn arc(c: Vec2, r: f32, a0: f32, len: f32) -> Vec<Vec2> {
    let n = ((len.abs() * r * 7.0).ceil() as usize).clamp(4, 22);
    (0..=n).map(|i| c + Vec2::from_angle(a0 + len * i as f32 / n as f32) * r).collect()
}

pub fn rune(seed: u64) -> Rune {
    let mut d = Dice::new(seed ^ 0x617F_0B5E);
    let v = Vec2::new;
    let mut r = Rune::default();
    // Соседние номера — всегда разные семейства.
    match seed.wrapping_mul(5) % 8 {
        // Волны: две-три, разной длины.
        0 => {
            let n = 2 + (d.next() * 2.0) as usize;
            for k in 0..n {
                let y = 0.45 - k as f32 * 0.9 / (n - 1) as f32;
                let (half, ph, w) = (d.range(0.4, 0.75), d.range(0.0, TAU), d.range(4.5, 7.0));
                r.strokes.push((0..=14).map(|i| i as f32 / 7.0 - 1.0).map(|t| v(t * half, y + 0.14 * (t * w + ph).sin())).collect());
            }
            r.dots.push(v(0.0, if d.next() < 0.5 { 0.82 } else { -0.82 }));
        }
        // Глаз: две дуги и зрачок, иногда ресницы.
        1 => {
            let h = d.range(0.35, 0.6);
            for s in [1.0f32, -1.0] {
                r.strokes.push((0..=12).map(|i| i as f32 / 6.0 - 1.0).map(|t| v(t * 0.78, s * h * (1.0 - t * t))).collect());
            }
            r.strokes.push(arc(Vec2::ZERO, 0.2, 0.0, TAU));
            for k in 0..(d.next() * 4.0) as usize {
                let x = -0.45 + k as f32 * 0.45;
                r.strokes.push(vec![v(x * 0.9, h * (1.0 - x * x) + 0.12), v(x * 1.15, h + 0.36)]);
            }
        }
        // Ветвь: ствол и отростки.
        2 => {
            let lean = d.range(-0.2, 0.2);
            r.strokes.push(vec![v(-lean, -0.8), v(0.0, 0.0), v(lean, 0.8)]);
            for k in 0..3 + (d.next() * 2.0) as usize {
                let (y, s) = (-0.45 + k as f32 * 0.32, if k % 2 == 0 { 1.0 } else { -1.0 });
                let len = d.range(0.35, 0.65);
                r.strokes.push(vec![v(0.0, y), v(s * len * 0.6, y + 0.1), v(s * len, y + 0.34)]);
            }
            r.dots.push(v(lean, 1.0));
        }
        // Ступени-меандр.
        3 => {
            let s = if d.next() < 0.5 { 1.0 } else { -1.0 };
            let k = d.range(0.18, 0.34);
            r.strokes.push([v(-0.75, -0.65), v(-0.75, 0.6), v(0.6, 0.6), v(0.6, -0.3), v(-0.3, -0.3), v(-0.3, k), v(0.2, k)].map(|p| v(p.x * s, p.y)).to_vec());
            r.strokes.push(vec![v(-0.35 * s, -0.7), v(0.75 * s, -0.7)]);
        }
        // Спираль с хвостом.
        4 => {
            let (a0, turns) = (d.range(0.0, TAU), d.range(1.6, 2.4));
            let s = if d.next() < 0.5 { 1.0 } else { -1.0 };
            r.strokes.push((0..=26).map(|i| i as f32 / 26.0).map(|t| Vec2::from_angle(a0 + s * t * turns * TAU) * (0.08 + 0.62 * t)).collect());
            let end = Vec2::from_angle(a0 + s * turns * TAU) * 0.7;
            r.strokes.push(vec![end, end * 1.4]);
            r.dots.push(-end * 1.25);
        }
        // Лестница: две стойки, перекладины через одну сдвинуты.
        5 => {
            let w = d.range(0.28, 0.48);
            for s in [-1.0f32, 1.0] {
                r.strokes.push(vec![v(s * w, -0.8), v(s * w * d.range(0.6, 1.1), 0.8)]);
            }
            for k in 0..3 + (d.next() * 2.0) as usize {
                let (y, o) = (-0.5 + k as f32 * 0.32, if k % 2 == 0 { 0.22 } else { -0.04 });
                r.strokes.push(vec![v(-w - o, y), v(w + o, y + d.range(-0.08, 0.08))]);
            }
        }
        // Лучи из круга.
        6 => {
            r.strokes.push(arc(Vec2::ZERO, 0.3, d.range(0.0, TAU), TAU * 0.86));
            let n = 4 + (d.next() * 4.0) as usize;
            let a0 = d.range(0.0, TAU);
            for k in 0..n {
                let u = Vec2::from_angle(a0 + k as f32 / n as f32 * TAU);
                r.strokes.push(vec![u * 0.46, u * if k % 2 == 0 { 0.85 } else { 0.66 }]);
            }
        }
        // Чаша с каплей.
        _ => {
            let w = d.range(0.55, 0.8);
            r.strokes.push(arc(v(0.0, 0.1), w, PI, PI));
            r.strokes.push(vec![v(0.0, 0.1 - w), v(0.0, -0.9)]);
            r.strokes.push(vec![v(-0.35, -0.9), v(0.35, -0.9)]);
            let y = d.range(0.3, 0.5);
            r.strokes.push(vec![v(0.0, y + 0.45), v(0.16, y + 0.1), v(0.0, y - 0.05), v(-0.16, y + 0.1), v(0.0, y + 0.45)]);
        }
    }
    // Общий мотив: незамкнутая дуга, скобы или ничего.
    let a = d.range(0.0, TAU);
    match (d.next() * 3.0) as usize {
        0 => {
            let len = d.range(2.4, 4.4);
            r.strokes.push(arc(Vec2::ZERO, 1.3, a, len));
            r.dots.push(Vec2::from_angle(a + len + 0.4) * 1.3);
        }
        1 => {
            let half = d.range(0.45, 0.8);
            for s in [0.0, PI] {
                r.strokes.push(arc(Vec2::ZERO, 1.3, s - half, half * 2.0));
            }
        }
        _ => r.dots.push(Vec2::from_angle(a) * 1.25),
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runes_differ_stay_inside_and_repeat() {
        let key = |r: &Rune| format!("{:.2?}", r.strokes);
        let all: std::collections::HashSet<String> = (0..60).map(|s| key(&rune(s))).collect();
        assert!(all.len() >= 59, "повторы: {}", all.len());
        assert_eq!(key(&rune(7)), key(&rune(7)));
        for s in 0..300 {
            let r = rune(s);
            assert!(r.strokes.len() >= 2 && r.strokes.iter().all(|l| l.len() >= 2));
            assert!(r.strokes.iter().flatten().chain(&r.dots).all(|p| p.is_finite() && p.length() < 1.42), "{s}");
        }
    }
}
