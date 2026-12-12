//! Минералы туннелей: выступы из песчаника на стенах и полу ходов и залов.
//! Только настоящие морские минералы: кальцит, арагонит, гипс (роза пустыни), целестин, пирит.
//! Ставит и ломает их шахта (`camp::underground::stream_sea_ores`), здесь только места.

use bevy::prelude::*;

use super::flora;
use super::plan::{Cave, Rng};
use crate::camp::ore::Mineral;

/// Номера выступов туннелей: `BASE` + система × 1000 + номер места.
pub const BASE: u32 = 300_000;
/// Сколько выступов на систему.
const COUNT: (f32, f32) = (10.0, 16.0);
/// Не ближе этого друг к другу, м.
const APART: f32 = 4.0;

/// Минералы туннелей и их доля.
pub const MINERALS: [(Mineral, f32); 5] = [
    (Mineral::OpticalCalcite, 0.30),
    (Mineral::Aragonite, 0.25),
    (Mineral::DesertRose, 0.20),
    (Mineral::Celestite, 0.15),
    (Mineral::Pyrite, 0.10),
];

fn pick(roll: f32) -> Mineral {
    let mut left = roll;
    for (m, w) in MINERALS {
        left -= w;
        if left < 0.0 {
            return m;
        }
    }
    MINERALS[0].0
}

/// Выступы системы номер `no`: номер, минерал, место (ось Y выступа — из камня наружу).
pub fn spots(c: &Cave, no: usize, seed: u32) -> Vec<(u32, Mineral, Transform)> {
    let mut r = Rng::new(seed as u64 ^ (c.lo.x as u64) << 20 ^ (c.lo.z as u64 & 0xFFFF) ^ 0x0E_5EA);
    let glows = flora::place(c, seed);
    let want = r.range(COUNT.0, COUNT.1) as usize;
    let mut out: Vec<(u32, Mineral, Transform)> = Vec::new();
    // Точки, откуда ищем стену: по ходам и по залам.
    let mut from: Vec<Vec3> = Vec::new();
    for s in &c.segs {
        from.push(s.a.lerp(s.b, 0.5));
    }
    for g in &c.grottos {
        for _ in 0..4 {
            let a = r.range(0.0, std::f32::consts::TAU);
            from.push(g.c + Vec3::new(a.cos(), 0.0, a.sin()) * g.r * r.range(0.2, 0.6));
        }
    }
    for k in 0..from.len() * 3 {
        if out.len() >= want {
            break;
        }
        let p = from[(r.next() * from.len() as f32) as usize % from.len()];
        // Чаще вбок (стены), иногда вниз (пол).
        let a = r.range(0.0, std::f32::consts::TAU);
        let y = if r.next() < 0.3 { -r.range(0.6, 1.0) } else { r.range(-0.3, 0.2) };
        let dir = Vec3::new(a.cos(), y, a.sin()).normalize();
        let Some((at, n)) = flora::hit_wall(c, p, dir) else { continue };
        // Не у самого входа, не на своде, не в растениях и не друг в друге.
        // Только в камне (не в песке кромки) и не на своде.
        if c.under_bed(at) < super::mesh::DEEP + 0.6 || n.y < -0.3 {
            continue;
        }
        if out.iter().any(|(_, _, t)| t.translation.distance(at) < APART) || glows.iter().any(|g| g.at.distance(at) < 0.9) {
            continue;
        }
        // Меньше и глубже в камне, как выступы в шахте (второй отзыв: «выходят за текстуру»).
        let s = r.range(1.1, 1.5);
        let rot = Quat::from_rotation_arc(Vec3::Y, n) * Quat::from_rotation_y(r.range(0.0, std::f32::consts::TAU));
        let tf = Transform::from_translation(at - n * 0.12 * s).with_rotation(rot).with_scale(Vec3::splat(s));
        out.push((BASE + no as u32 * 1000 + k as u32, pick(r.next()), tf));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::terrain;

    /// Где выступы первой системы: `cargo test print_sea_ores -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn print_sea_ores() {
        let _g = terrain::lock_seed(0);
        let caves = super::super::plan::generate(0);
        for (_, m, t) in spots(&caves[0], 0, 0) {
            println!("{m:?} {:?} up {:?}", t.translation, t.rotation * Vec3::Y);
        }
    }

    #[test]
    fn every_cave_has_sandstone_minerals() {
        let _g = terrain::lock_seed(12345);
        for (no, c) in super::super::plan::generate(12345).iter().enumerate() {
            let s = spots(c, no, 12345);
            assert!(s.len() >= 6, "у системы {no} всего {} выступов", s.len());
            for (_, _, t) in &s {
                // Основание в камне, верх выступа в воде.
                let up = t.rotation * Vec3::Y;
                assert!(c.density(t.translation - up * 0.1) > -0.2, "выступ висит в воде: {:?}", t.translation);
                assert!(c.density(t.translation + up * 0.6) < 0.0, "выступ утоплен в камень: {:?}", t.translation);
            }
        }
    }
}
