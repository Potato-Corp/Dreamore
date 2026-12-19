//! Гладкие модели мебели в мире «как рыба» (Prerelease Update Part 2, п. 1): стул, стол, пуфик,
//! круглая тумба. Скруглённые доски, точёные ножки, тела вращения; пиксельный вид даёт общий фильтр
//! экрана. Начало координат — середина пола клетки, перёд — +Z (спинка стула сзади, −Z), метры.
//! Размеры совпадают с коробками `furniture::local_boxes`. Значки и модели в руке — кубики (`furniture::model`).

use super::furniture::Look;
use crate::structures::geo::{Geo, Rgb, mix, shade};
use bevy::prelude::*;
use std::f32::consts::TAU;

type Wood = [Rgb; 4];

/// `orient` нужен только деталям, чей вид зависит от соседей (`decor`).
pub fn mesh(look: Look, orient: u16) -> Mesh {
    match look {
        Look::Chair(w) => chair(&w),
        Look::Table(w) => table(&w),
        Look::Pouf(c) => pouf(c, 0.38, 0.48),
        Look::Tumba(c) => tumba(c, 0.40, 0.25, 0.28, 0.46),
        Look::Rug(c, p) => rug(c, p),
        Look::Decor(d) => super::decor::mesh(d, orient),
    }
}

/// Освещённость по нормали: верх светлее, низ темнее.
fn lit(c: Rgb) -> impl Fn(Vec3, Vec3) -> Rgb {
    move |_, n| shade(c, 0.9 + 0.12 * n.y.max(0.0) - 0.14 * (-n.y).max(0.0))
}

/// Доска со скруглёнными рёбрами.
fn board(g: &mut Geo, c: Vec3, half: Vec3, col: Rgb) {
    g.rbox_ex(c, half, half.min_element().min(0.02), lit(col), 0.0, None);
}

/// Точёная ножка: тоньше внизу, у пола круглая пятка.
fn leg(g: &mut Geo, a: Vec3, b: Vec3, ra: f32, rb: f32, c: Rgb) {
    g.tube(a + Vec3::Y * 0.02, b, ra, rb, 10, c, Some(shade(c, 1.1)));
    g.blob(a + Vec3::Y * 0.022, Vec3::new(ra * 1.15, 0.022, ra * 1.15), shade(c, 0.85), 0.0, 0);
}

/// Стул: четыре ножки, сиденье из четырёх досок, задние ножки уходят в спинку
/// с выгнутой верхней планкой и двумя рейками. Верх сиденья — `furniture::SEAT`.
fn chair(w: &Wood) -> Mesh {
    let mut g = Geo::default();
    g.kind = Some(1);
    let (seat, l) = (0.48, 0.25);
    for (x, z) in [(-l, l), (l, l)] {
        leg(&mut g, Vec3::new(x, 0.0, z), Vec3::new(x, seat - 0.03, z), 0.024, 0.032, w[1]);
    }
    // Задние ножки — одной деталью до верха спинки, чуть назад.
    for x in [-l, l] {
        leg(&mut g, Vec3::new(x, 0.0, -l), Vec3::new(x, seat, -l), 0.024, 0.032, w[1]);
        g.tube(Vec3::new(x, seat, -l), Vec3::new(x * 1.02, 0.86, -l - 0.05), 0.032, 0.027, 10, w[1], Some(shade(w[2], 1.0)));
    }
    // Царги под сиденьем.
    for s in [-1.0f32, 1.0] {
        board(&mut g, Vec3::new(0.0, seat - 0.07, s * l), Vec3::new(l, 0.03, 0.014), shade(w[1], 0.9));
        board(&mut g, Vec3::new(s * l, seat - 0.07, 0.0), Vec3::new(0.014, 0.03, l), shade(w[1], 0.9));
    }
    // Сиденье: четыре доски вперёд-назад с тонкими щелями.
    let cols = [w[3], mix(w[3], w[2], 0.35), w[3], shade(w[3], 0.93)];
    for (k, c) in cols.into_iter().enumerate() {
        let x = -0.24 + k as f32 * 0.16;
        board(&mut g, Vec3::new(x, seat - 0.022, 0.01), Vec3::new(0.074, 0.022, 0.31), c);
    }
    // Спинка: выгнутая верхняя планка (по дуге назад) и две рейки.
    let top_y = 0.79;
    g.at(Transform::from_xyz(0.0, top_y, -l - 0.04).with_rotation(Quat::from_rotation_x(-0.12)), |g| {
        g.rbox_ex(Vec3::ZERO, Vec3::new(l + 0.01, 0.055, 0.02), 0.018, lit(mix(w[3], w[2], 0.25)), 0.0, Some(1.6));
    });
    for x in [-0.085f32, 0.085] {
        let (a, b) = (Vec3::new(x, seat + 0.01, -l - 0.012), Vec3::new(x, top_y - 0.05, -l - 0.035));
        let mid = (a + b) * 0.5;
        let tilt = Quat::from_rotation_x(-((b.z - a.z) / (b.y - a.y)).atan());
        g.at(Transform::from_translation(mid).with_rotation(tilt), |g| {
            g.rbox_ex(Vec3::ZERO, Vec3::new(0.032, (b.y - a.y) * 0.5, 0.012), 0.01, lit(w[3]), 0.0, None);
        });
    }
    g.build()
}

/// Стол: столешница из пяти досок с тёмной царгой, ножки толще кверху.
fn table(w: &Wood) -> Mesh {
    let mut g = Geo::default();
    g.kind = Some(1);
    let (top, l) = (0.80, 0.37);
    for (x, z) in [(-l, -l), (l, -l), (-l, l), (l, l)] {
        leg(&mut g, Vec3::new(x, 0.0, z), Vec3::new(x, top - 0.05, z), 0.026, 0.04, w[1]);
    }
    for s in [-1.0f32, 1.0] {
        board(&mut g, Vec3::new(0.0, top - 0.075, s * l), Vec3::new(l, 0.035, 0.016), shade(w[0], 1.25));
        board(&mut g, Vec3::new(s * l, top - 0.075, 0.0), Vec3::new(0.016, 0.035, l), shade(w[0], 1.25));
    }
    let cols = [w[3], shade(w[3], 0.92), mix(w[3], w[2], 0.3), w[3], shade(w[3], 0.95)];
    for (k, c) in cols.into_iter().enumerate() {
        let x = -0.356 + k as f32 * 0.178;
        board(&mut g, Vec3::new(x, top - 0.025, 0.0), Vec3::new(0.085, 0.025, 0.44), c);
    }
    // Торцевые планки поперёк досок (держат столешницу).
    for s in [-1.0f32, 1.0] {
        board(&mut g, Vec3::new(0.0, top - 0.058, s * 0.40), Vec3::new(0.42, 0.012, 0.03), shade(w[1], 0.9));
    }
    g.build()
}

/// Замкнутое кольцо из трубок (кант на пуфике).
fn ring(g: &mut Geo, y: f32, r: f32, t: f32, c: Rgb) {
    let pts: Vec<Vec3> = (0..=28).map(|k| k as f32 / 28.0 * TAU).map(|a| Vec3::new(r * a.cos(), y, r * a.sin())).collect();
    g.rope(&pts, t, c);
}

/// Пуфик: пузатый мягкий бочонок радиуса `r` и высоты `h`, кант сверху и снизу,
/// пуговица в ямке сверху (как в беседке).
pub fn pouf(c: Rgb, r: f32, h: f32) -> Mesh {
    let mut g = Geo::default();
    g.kind = Some(2);
    let prof = [
        (0.0, 0.0),
        (0.80, 0.0),
        (0.93, 0.04),
        (0.99, 0.17),
        (1.0, 0.5),
        (0.99, 0.80),
        (0.95, 0.92),
        (0.84, 0.985),
        (0.55, 1.0),
        (0.20, 0.985),
        (0.0, 0.965),
    ]
    .map(|(a, b)| (a * r, b * h));
    let k_of = |i: usize| match i {
        0..=1 => 0.62,
        2 => 0.85,
        3..=6 => 0.96,
        _ => 1.06,
    };
    g.lathe(Vec3::ZERO, &prof, 28, |i| shade(c, k_of(i)));
    ring(&mut g, h * 0.93, r * 0.95, 0.012 * (r / 0.38), shade(c, 0.9));
    ring(&mut g, h * 0.05, r * 0.94, 0.010 * (r / 0.38), shade(c, 0.8));
    g.blob(Vec3::Y * h * 0.968, Vec3::new(0.028, 0.012, 0.028) * (r / 0.38), shade(c, 0.72), 0.0, 0);
    g.build()
}

/// Круглая тумба: столешница радиуса `rt` от `hb` до `h` на тёмной ножке-цилиндре радиуса `rb`,
/// гладкий камень без прожилок (пользователю не нравились «меловые линии»).
pub fn tumba(c: Rgb, rt: f32, rb: f32, hb: f32, h: f32) -> Mesh {
    let mut g = Geo::default();
    g.kind = Some(4);
    let foot = shade(c, 0.74);
    g.lathe(
        Vec3::ZERO,
        &[(0.0, 0.0), (rb * 1.08, 0.0), (rb * 1.1, 0.02), (rb, 0.05), (rb * 0.95, hb * 0.5), (rb, hb - 0.01), (rb * 0.9, hb + 0.005)],
        28,
        |i| if i < 3 { shade(foot, 0.85) } else { foot },
    );
    let edge = 0.022 * (rt / 0.4).min(1.6);
    g.lathe(
        Vec3::ZERO,
        &[(0.0, hb), (rt - edge, hb), (rt - edge * 0.3, hb + edge * 0.3), (rt, hb + edge), (rt, h - edge), (rt - edge * 0.3, h - edge * 0.3), (rt - edge, h), (0.0, h)],
        36,
        |i| match i {
            0..=2 => shade(c, 0.8),
            3..=5 => shade(c, 0.92),
            _ => c,
        },
    );
    g.build()
}

/// Ковёр: точная копия коврика из избы (правки 2026-12-11b: «ТОЧНО такой же как в избе») —
/// плоский овал 1,6×2,2 м из трёх колец (кайма, светлое кольцо, середина), узор по цвету
/// вершин, вид материала — как у избы (по цвету). Шире клетки: ковры на полу так и лежат.
fn rug(c: Rgb, p: Rgb) -> Mesh {
    let mut g = Geo::default();
    g.surface(24, 4, false, |u, vv| {
        let a = u * TAU;
        let at = Vec3::new(a.cos() * RUG_RX * vv, 0.006, a.sin() * RUG_RZ * vv);
        (at, super::furniture::rug_texel(c, p, 0.0, vv))
    });
    g.build()
}

/// Полуоси ковра (как у коврика в избе).
pub const RUG_RX: f32 = 0.8;
pub const RUG_RZ: f32 = 1.1;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::building::blocks::Block;
    use bevy::mesh::VertexAttributeValues;

    /// Все модели мебели — в своей клетке (по X и Z до ±0.45, по высоте до клетки).
    #[test]
    fn smooth_furniture_fits_its_cell() {
        for block in Block::ALL {
            let Some(l) = crate::building::furniture::look(block) else { continue };
            let m = mesh(l, 0);
            let Some(VertexAttributeValues::Float32x3(pos)) = m.attribute(Mesh::ATTRIBUTE_POSITION) else { panic!() };
            assert!(!pos.is_empty());
            // Ковёр — плоский овал шире клетки (копия коврика из избы).
            let (lx, lz) = if block == Block::Rug { (RUG_RX + 0.01, RUG_RZ + 0.01) } else { (0.46, 0.46) };
            for p in pos {
                assert!(p[0].abs() <= lx && p[2].abs() <= lz, "{block:?} {p:?}");
                assert!(p[1] >= -0.001 && p[1] <= 0.9001, "{block:?} {p:?}");
            }
        }
    }
}
