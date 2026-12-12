//! Гладкие модели поставленных в мир построек «как рыба» (Prerelease Patch, п. 12):
//! верстак, наковальня, сундук с полкой, клетка лифта.
//! Объёмные формы со скруглёнными краями (`structures::geo::Geo`), без кубиков;
//! пиксельный вид даёт общий фильтр экрана. Размеры и точки (топка, высота сундука,
//! стойки клетки) совпадают со старыми кубиковыми моделями: столкновения и свет не меняются.
//! Модели в руке и значки остаются из кубиков (`craft/models.rs`, `camp/models.rs`).

use crate::structures::geo::{Geo, Rgb, shade};
use bevy::prelude::*;
use std::f32::consts::{PI, TAU};

/// Брусок «доски»: скруглённая коробка с более светлым верхом.
fn plank(g: &mut Geo, c: Vec3, half: Vec3, col: Rgb) {
    g.rbox_ex(c, half, (half.min_element() * 0.45).min(0.025), move |_, n| shade(col, 0.86 + 0.14 * n.y.max(0.0)), 0.0, None);
}

/// Верстак: столешница из четырёх досок, ноги, царги, нижняя полка; на столе молоток, пила и обрезок.
pub fn workbench() -> Mesh {
    let mut g = Geo::default();
    let (lx, lz, top) = (0.54, 0.27, 0.84);
    let leg: Rgb = [0.40, 0.26, 0.15];
    for (i, z) in [-0.285f32, -0.095, 0.095, 0.285].into_iter().enumerate() {
        let c = if i % 2 == 0 { [0.66, 0.46, 0.28] } else { [0.60, 0.41, 0.24] };
        plank(&mut g, Vec3::new(0.0, top - 0.035 + 0.003 * (i % 2) as f32, z), Vec3::new(0.64, 0.035, 0.092), c);
    }
    for (x, z) in [(-lx, -lz), (lx, -lz), (-lx, lz), (lx, lz)] {
        plank(&mut g, Vec3::new(x, (top - 0.07) / 2.0, z), Vec3::new(0.042, (top - 0.07) / 2.0, 0.042), leg);
    }
    for s in [-1.0f32, 1.0] {
        plank(&mut g, Vec3::new(0.0, top - 0.12, s * lz), Vec3::new(lx, 0.045, 0.022), shade(leg, 1.1));
        plank(&mut g, Vec3::new(s * lx, top - 0.12, 0.0), Vec3::new(0.022, 0.045, lz), shade(leg, 1.1));
    }
    // Нижняя полка на перекладинах.
    plank(&mut g, Vec3::new(0.0, 0.20, 0.0), Vec3::new(lx, 0.018, lz - 0.01), [0.56, 0.38, 0.22]);
    // Молоток: деревянная рукоять, железная голова.
    let y = top + 0.02;
    g.tube(Vec3::new(-0.42, y, -0.20), Vec3::new(-0.13, y, -0.12), 0.017, 0.02, 8, [0.72, 0.52, 0.31], Some([0.80, 0.62, 0.40]));
    g.at(Transform::from_xyz(-0.11, top + 0.035, -0.115).with_rotation(Quat::from_rotation_y(-0.27)), |g| {
        g.rbox_ex(Vec3::ZERO, Vec3::new(0.03, 0.033, 0.075), 0.014, |_, n| shade([0.52, 0.53, 0.57], 0.85 + 0.25 * n.y.max(0.0)), 0.0, None)
    });
    // Пила: полотно и ручка.
    g.at(Transform::from_xyz(0.24, top + 0.006, 0.11).with_rotation(Quat::from_rotation_y(0.12)), |g| {
        g.rbox_ex(Vec3::new(0.04, 0.0, 0.0), Vec3::new(0.19, 0.005, 0.055), 0.004, |p, _| if p.z > 0.04 { [0.46, 0.47, 0.50] } else { [0.74, 0.75, 0.78] }, 0.0, None);
        g.rbox_ex(Vec3::new(-0.18, 0.015, 0.0), Vec3::new(0.05, 0.02, 0.05), 0.016, |_, _| [0.48, 0.22, 0.13], 0.0, None);
    });
    // Обрезок доски.
    g.at(Transform::from_xyz(-0.24, top + 0.02, 0.15).with_rotation(Quat::from_rotation_y(0.35)), |g| plank(g, Vec3::ZERO, Vec3::new(0.12, 0.02, 0.065), [0.76, 0.56, 0.35]));
    g.build()
}

/// Сечение «скруглённый прямоугольник» (суперэллипс) с полуосями `hx`, `hz`.
fn squircle(hx: f32, hz: f32, a: f32) -> Vec2 {
    let (c, s) = (a.cos(), a.sin());
    Vec2::new(c.signum() * c.abs().powf(0.45) * hx, s.signum() * s.abs().powf(0.45) * hz)
}

/// Наковальня: широкая пята, тонкая шейка, тяжёлый верх с площадкой, конусный рог в −X.
pub fn anvil() -> Mesh {
    let mut g = Geo::default();
    let iron: Rgb = [0.30, 0.31, 0.34];
    // Натёртая сталь верха: светлее чугуна, но не белая (пользователь: «почему сверху белая»).
    let face: Rgb = [0.42, 0.43, 0.47];
    // (y, полуширина по X, полуглубина по Z) снизу вверх.
    let rows: [(f32, f32, f32); 11] = [
        (0.0, 0.40, 0.25),
        (0.05, 0.42, 0.27),
        (0.10, 0.36, 0.22),
        (0.20, 0.20, 0.15),
        (0.30, 0.15, 0.12),
        (0.40, 0.16, 0.12),
        (0.48, 0.30, 0.18),
        (0.55, 0.46, 0.26),
        (0.70, 0.48, 0.275),
        (0.755, 0.475, 0.27),
        (0.77, 0.45, 0.25),
    ];
    let n = 28;
    g.surface(n, rows.len(), true, |u, v| {
        let i = ((v * (rows.len() - 1) as f32).round() as usize).min(rows.len() - 1);
        let (y, hx, hz) = rows[i];
        let p = squircle(hx, hz, u * TAU);
        let c = if i >= 9 { face } else if i == 8 || i == 1 { shade(iron, 1.2) } else if (3..=5).contains(&i) { shade(iron, 0.8) } else { iron };
        (Vec3::new(p.x, y, p.y), c)
    });
    let ring = |y: f32, hx: f32, hz: f32| -> Vec<Vec3> { (0..n - 1).map(|k| squircle(hx, hz, k as f32 / (n - 1) as f32 * TAU)).map(|p| Vec3::new(p.x, y, p.y)).collect() };
    g.fan(&ring(0.77, 0.45, 0.25), Vec3::Y, face);
    g.fan(&ring(0.0, 0.40, 0.25), Vec3::NEG_Y, shade(iron, 0.6));
    // Квадратное отверстие у пяты.
    g.rbox_ex(Vec3::new(0.32, 0.771, 0.0), Vec3::new(0.032, 0.002, 0.032), 0.004, |_, _| [0.06, 0.06, 0.08], 0.0, None);
    // Рог: два сужающихся отрезка, кончик чуть задран.
    let (a, b, c) = (Vec3::new(-0.40, 0.655, 0.0), Vec3::new(-0.72, 0.665, 0.0), Vec3::new(-1.0, 0.70, 0.0));
    g.tube(a, b, 0.115, 0.065, 14, shade(iron, 1.05), None);
    g.tube(b, c, 0.065, 0.012, 14, shade(iron, 1.05), None);
    g.blob(b, Vec3::splat(0.065), shade(iron, 1.05), 0.0, 0);
    g.blob(c, Vec3::splat(0.013), face, 0.0, 0);
    // Натёртая полоса по верху рога.
    g.tube(a + Vec3::Y * 0.09, b + Vec3::Y * 0.055, 0.03, 0.018, 8, face, None);
    g.tube(b + Vec3::Y * 0.055, c + Vec3::Y * 0.008, 0.018, 0.004, 8, face, None);
    g.build()
}

const CHEST_DARK: Rgb = [0.40, 0.26, 0.15];
const CHEST_WOOD: Rgb = [0.62, 0.42, 0.24];
const CHEST_LIGHT: Rgb = [0.80, 0.62, 0.38];
const CHEST_IRON: Rgb = [0.42, 0.42, 0.46];
const CHEST_BRASS: Rgb = [0.92, 0.76, 0.34];

/// Полукруглая крышка от `x0` до `x1`, дуга от угла `a0` до `a1` (0 — перёд −Z, π — зад).
#[allow(clippy::too_many_arguments)]
fn lid_strip(g: &mut Geo, x0: f32, x1: f32, a0: f32, a1: f32, y0: f32, rz: f32, ry: f32, col: Rgb) {
    g.surface(3, 5, true, |u, v| {
        let a = a0 + (a1 - a0) * v;
        let x = x0 + (x1 - x0) * u;
        (Vec3::new(x, y0 + ry * a.sin(), -rz * a.cos()), shade(col, 0.86 + 0.14 * a.sin()))
    });
}

/// Сундук: короб из досок в светлой раме, полукруглая крышка из досок, железные полосы
/// с заклёпками, латунный замок спереди (−Z). Ширина 1.4 м, высота 0.98 м, глубина 0.98 м.
pub fn chest() -> Mesh {
    let mut g = Geo::default();
    let (hx, hz, body) = (0.66, 0.47, 0.63);
    // Короб — четыре доски одна на другой (тёмные снизу).
    for i in 0..4 {
        let h = body / 4.0;
        let c = if i < 2 { shade(CHEST_DARK, if i % 2 == 0 { 1.0 } else { 1.18 }) } else if i % 2 == 0 { shade(CHEST_WOOD, 0.88) } else { CHEST_WOOD };
        plank(&mut g, Vec3::new(0.0, h * (i as f32 + 0.5), 0.0), Vec3::new(hx, h / 2.0, hz), c);
    }
    // Тёмная щель под крышкой и светлая обвязка по верху короба.
    plank(&mut g, Vec3::new(0.0, body + 0.005, 0.0), Vec3::new(hx + 0.015, 0.03, hz + 0.015), CHEST_LIGHT);
    // Светлые угловые стойки.
    for (x, z) in [(-1.0f32, -1.0f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        plank(&mut g, Vec3::new(x * (hx - 0.01), body / 2.0, z * (hz - 0.01)), Vec3::new(0.05, body / 2.0, 0.05), CHEST_LIGHT);
    }
    // Крышка: пять досок по дуге, светлые торцы.
    let (y0, rz, ry) = (body + 0.04, hz + 0.005, 0.31);
    let n = 5;
    for i in 0..n {
        let (a0, a1) = (i as f32 / n as f32 * PI, (i + 1) as f32 / n as f32 * PI);
        let c = if i % 2 == 0 { CHEST_WOOD } else { shade(CHEST_LIGHT, 0.9) };
        lid_strip(&mut g, -hx + 0.02, hx - 0.02, a0 + 0.012, a1 - 0.012, y0, rz, ry, c);
        // Подложка под щелью между досками.
        lid_strip(&mut g, -hx + 0.02, hx - 0.02, a0, a1, y0, rz - 0.012, ry - 0.012, shade(CHEST_DARK, 0.6));
    }
    for s in [-1.0f32, 1.0] {
        let x = s * hx;
        let half: Vec<Vec3> = (0..=10).map(|k| k as f32 / 10.0 * PI).map(|a| Vec3::new(x, y0 + (ry + 0.01) * a.sin(), -(rz + 0.01) * a.cos())).collect();
        g.fan(&half, Vec3::X * s, CHEST_LIGHT);
        // Боковая доска рамы крышки: толщина торца.
        let (a, b) = if s > 0.0 { (hx - 0.03, hx) } else { (-hx, -hx + 0.03) };
        lid_strip(&mut g, a, b, 0.0, PI, y0, rz + 0.01, ry + 0.01, CHEST_LIGHT);
    }
    // Нижняя кромка крышки (её срез над обвязкой).
    g.rbox_ex(Vec3::new(0.0, y0 - 0.005, 0.0), Vec3::new(hx, 0.008, hz + 0.01), 0.004, |_, _| shade(CHEST_DARK, 0.7), 0.0, None);
    // Железные полосы через короб и крышку, заклёпки.
    for s in [-1.0f32, 1.0] {
        let x = s * 0.44;
        g.rbox_ex(Vec3::new(x, body / 2.0, 0.0), Vec3::new(0.035, body / 2.0 + 0.005, hz + 0.014), 0.012, |_, n| shade(CHEST_IRON, 0.85 + 0.2 * n.y.max(0.0)), 0.0, None);
        lid_strip(&mut g, x - 0.035, x + 0.035, 0.0, PI, y0, rz + 0.018, ry + 0.018, CHEST_IRON);
        for y in [0.08, body - 0.08] {
            for z in [-1.0f32, 1.0] {
                g.blob(Vec3::new(x, y, z * (hz + 0.02)), Vec3::splat(0.014), shade(CHEST_IRON, 1.5), 0.0, 0);
            }
        }
    }
    // Замок: латунная пластина на стыке, скважина.
    g.rbox_ex(Vec3::new(0.0, body + 0.01, -hz - 0.03), Vec3::new(0.075, 0.10, 0.02), 0.014, |_, n| shade(CHEST_BRASS, 0.85 + 0.2 * n.y.max(0.0)), 0.0, None);
    g.rbox_ex(Vec3::new(0.0, body - 0.02, -hz - 0.05), Vec3::new(0.012, 0.026, 0.004), 0.003, |_, _| [0.10, 0.07, 0.05], 0.0, None);
    g.build()
}

/// Полка под верхним сундуком: доска и четыре стойки до пола нижнего. Верх доски — в нуле.
pub fn chest_shelf() -> Mesh {
    let mut g = Geo::default();
    plank(&mut g, Vec3::new(0.0, -0.035, 0.0), Vec3::new(0.77, 0.035, 0.56), CHEST_LIGHT);
    for (x, z) in [(-1.0f32, -1.0f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        plank(&mut g, Vec3::new(x * 0.735, -0.665, z * 0.525), Vec3::new(0.035, 0.595, 0.035), CHEST_WOOD);
    }
    g.build()
}

/// Клетка лифта 2.25×2.25 м: дощатый пол в железной раме, стойки-трубы, перила с трёх сторон
/// (открыта +Z), верхняя рама с траверсой вдоль X, рычаг с красной ручкой справа у входа.
pub fn cage() -> Mesh {
    let mut g = Geo::default();
    let iron: Rgb = [0.30, 0.30, 0.33];
    let iron_l: Rgb = [0.48, 0.48, 0.52];
    let h = 1.125;
    let post = h - 0.0625;
    let top = 2.44;
    // Пол: доски вдоль X в раме.
    for k in 0..9 {
        let z = -h + 0.125 + k as f32 * 0.25;
        let c = if k % 2 == 0 { [0.62, 0.43, 0.26] } else { [0.55, 0.37, 0.22] };
        plank(&mut g, Vec3::new(0.0, 0.07, z), Vec3::new(h - 0.04, 0.045, 0.118), c);
    }
    for s in [-1.0f32, 1.0] {
        g.beam(Vec3::new(0.0, 0.06, s * (h - 0.03)), Vec3::new(h, 0.06, 0.035), iron);
        g.beam(Vec3::new(s * (h - 0.03), 0.06, 0.0), Vec3::new(0.035, 0.06, h), iron);
    }
    // Стойки.
    let corners = [(-post, -post), (post, -post), (-post, post), (post, post)];
    for (x, z) in corners {
        g.tube(Vec3::new(x, 0.1, z), Vec3::new(x, top, z), 0.05, 0.05, 10, iron_l, Some(iron));
    }
    // Перила (две трубы) на трёх сторонах и верхняя рама по кругу.
    let rail = |g: &mut Geo, a: (f32, f32), b: (f32, f32), y: f32, r: f32| {
        g.tube(Vec3::new(a.0, y, a.1), Vec3::new(b.0, y, b.1), r, r, 8, iron, None);
    };
    let sides = [((-post, -post), (post, -post)), ((-post, -post), (-post, post)), ((post, -post), (post, post))];
    for (a, b) in sides {
        rail(&mut g, a, b, 0.95, 0.03);
        rail(&mut g, a, b, 0.52, 0.022);
    }
    for (a, b) in [((-post, -post), (post, -post)), ((-post, post), (post, post)), ((-post, -post), (-post, post)), ((post, -post), (post, post))] {
        rail(&mut g, a, b, top - 0.04, 0.04);
    }
    // Шарики-болты на стыках.
    for (x, z) in corners {
        for y in [0.52, 0.95, top - 0.04] {
            g.blob(Vec3::new(x, y, z), Vec3::splat(0.06), iron_l, 0.0, 0);
        }
    }
    // Траверса поверху через центр вдоль X и проушина для тросов.
    g.beam(Vec3::new(0.0, top + 0.06, 0.0), Vec3::new(h, 0.07, 0.11), iron);
    g.lathe(Vec3::new(0.0, top + 0.13, 0.0), &[(0.08, 0.0), (0.075, 0.05), (0.05, 0.08), (0.0, 0.09)], 10, |_| iron_l);
    // Рычаг: стойка-труба и красная ручка-шар.
    let lever = Vec3::new(h - 0.3125, 0.12, h - 0.3125);
    g.tube(lever, lever + Vec3::new(0.0, 0.75, 0.0), 0.028, 0.022, 8, iron, None);
    g.blob(lever + Vec3::new(0.0, 0.80, 0.0), Vec3::splat(0.055), [0.85, 0.18, 0.14], 0.0, 0);
    g.blob(lever, Vec3::new(0.07, 0.03, 0.07), iron_l, 0.0, 0);
    g.build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::mesh::VertexAttributeValues;

    fn finite(m: &Mesh) -> bool {
        match m.attribute(Mesh::ATTRIBUTE_POSITION) {
            Some(VertexAttributeValues::Float32x3(v)) => !v.is_empty() && v.iter().flatten().all(|f| f.is_finite()),
            _ => false,
        }
    }

    #[test]
    fn smooth_station_meshes_have_no_nan() {
        for m in [workbench(), anvil(), chest(), chest_shelf(), cage()] {
            assert!(finite(&m), "NaN или пустой меш");
        }
    }
}
