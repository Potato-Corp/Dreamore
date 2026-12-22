//! Камни-основы кластеров (Update 6.3): гладкие, неровные (шум в несколько октав), тёмно-серо-синие,
//! наполовину в песке (плоский срез ниже песка). Сверху местами налёт водорослей (акцент палитры).
//! Формы: валун, скала с уступом, плоская плита, два сросшихся валуна.

use super::coral::kit::{Ctx, fbm, smooth};
use super::decor_mesh::{Geo, place};
use super::placement::Inst;
use super::shape::Paint;
use bevy::prelude::*;

pub const SHAPES: u32 = 4;

/// Тело камня: полуоси `r`, шум `rough`, `floor` — срез (доля полуоси y, ниже — в песке).
#[allow(clippy::too_many_arguments)]
fn body(g: &mut Geo, c: &Ctx, at: Vec3, r: Vec3, rough: f32, floor: f32, rings: usize, sides: usize, off: Vec3) {
    let shape = |d: Vec3| {
        // Крупные массы + грани (|шум| даёт складки, сглаженные сеткой) + мелкие бугры.
        let big = fbm(d * 1.2 + off, 2);
        let ridge = 1.0 - fbm(d * 1.8 + off * 1.3, 2).abs() * 2.5;
        1.0 + rough * (0.75 * big + 0.35 * ridge) + 0.05 * fbm(d * 4.0 + off, 2)
    };
    let (pal, tint) = (c.pal, c.tint);
    let center = at + Vec3::Y * (-floor * r.y - 0.04);
    g.blob(center, r, rings, sides, floor, shape, move |d| {
        // Налёт водорослей: только сверху и пятнами.
        let moss = smooth(0.45, 0.8, d.y) * smooth(0.0, 0.35, fbm(d * 3.0 + off * 0.5, 2));
        Paint::new(pal).tint(tint).accent(if moss > 0.5 { 1.0 } else { 0.0 })
    });
}

pub fn build(g: &mut Geo, i: &Inst, at: Vec3) {
    let mut c = Ctx::new(i, "rock", SHAPES, false);
    let s = c.s;
    let off = c.seed;
    let from = g.len();
    match c.shape {
        0 => {
            let r = Vec3::new(c.range(0.75, 0.95), c.range(0.6, 0.75), c.range(0.6, 0.8)) * s;
            body(g, &c, Vec3::ZERO, r, 0.5, -0.15, 13, 24, off);
        }
        1 => {
            let r = Vec3::new(c.range(0.55, 0.7), c.range(0.75, 0.95), c.range(0.5, 0.65)) * s;
            body(g, &c, Vec3::ZERO, r, 0.55, -0.25, 13, 24, off);
        }
        2 => {
            let r = Vec3::new(c.range(0.95, 1.15), c.range(0.38, 0.46), c.range(0.75, 0.9)) * s;
            body(g, &c, Vec3::ZERO, r, 0.4, -0.2, 11, 26, off);
        }
        _ => {
            let r = Vec3::new(0.62, 0.62, 0.55) * s;
            body(g, &c, Vec3::new(-0.3, 0.0, 0.0) * s, r, 0.45, -0.3, 10, 17, off);
            let r2 = Vec3::new(0.48, 0.46, 0.44) * s * c.range(0.8, 1.0);
            body(g, &c, Vec3::new(0.45, 0.0, 0.12) * s, r2, 0.45, -0.3, 9, 16, off + Vec3::splat(4.0));
        }
    }
    g.transform(from, place(i), at);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::underwater::placement::Kind;

    #[test]
    fn rocks_are_smooth_finite_and_cheap() {
        for v in 0..64u32 {
            let i = Inst { id: 0, kind: Kind::Rock, variant: v * 389 + 7, pos: Vec3::ZERO, normal: Vec3::Y, yaw: 0.4, size: 1.2 };
            let mut g = Geo::default();
            build(&mut g, &i, Vec3::ZERO);
            let tris = g.idx.len() / 3;
            assert!(tris > 200 && tris <= 700, "камень {v}: {tris} треугольников");
            let (mut lo, mut hi) = (Vec3::MAX, Vec3::MIN);
            for (p, n) in g.p.iter().zip(&g.n) {
                let (p, n) = (Vec3::from_array(*p), Vec3::from_array(*n));
                assert!(p.is_finite() && n.is_finite());
                lo = lo.min(p);
                hi = hi.max(p);
            }
            assert!(lo.y < 0.0 && lo.y > -0.6, "низ в песке: {lo}");
            let size = hi - lo;
            assert!(size.x < 3.0 * i.size && size.z < 3.0 * i.size && size.y < 1.6 * i.size && size.y > 0.25, "{size}");
            // Детерминированно.
            let mut g2 = Geo::default();
            build(&mut g2, &i, Vec3::ZERO);
            assert_eq!(g.p, g2.p);
        }
    }
}
