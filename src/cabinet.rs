//! Корпус «старый бежевый сервер» для Облучателя и торгового автомата (просьба 2026-12-04):
//! высокая скруглённая тумба, экран-терминал наверху на уровне глаз, отсеки дисководов,
//! решётки, кабели сзади. Гладкие панели (`structures::geo::Geo`), никаких кубиков:
//! пиксельный вид даёт фильтр экрана.
//!
//! Начало координат — середина низа, перед смотрит в +Z.

use crate::structures::geo::{Geo, Rgb, shade};
use bevy::prelude::*;

/// Полуширина, полуглубина и высота корпуса.
pub const HX: f32 = 0.44;
pub const HZ: f32 = 0.34;
pub const HEIGHT: f32 = 1.98;
/// Где кончается нижняя тумба и начинается блок монитора.
const BODY_TOP: f32 = 1.30;

/// Экран: середина, наклон вниз (рад), полуразмеры стекла.
pub const SCREEN_Y: f32 = 1.62;
const SCREEN_TILT: f32 = 0.14;
pub const SCREEN_HALF: Vec2 = Vec2::new(0.24, 0.17);
const SCREEN_Z: f32 = HZ - 0.02;

/// Отверстия Облучателя: середина по x, общая высота и полуразмер.
pub const INTAKE_X: f32 = -0.22;
pub const OUTLET_X: f32 = 0.22;
pub const HOLE_Y: f32 = 0.62;
pub const HOLE_HALF: f32 = 0.13;

/// Лоток выдачи автомата и щель для монет.
const TRAY: Vec3 = Vec3::new(-0.08, 0.30, HZ);
const SLOT: Vec3 = Vec3::new(0.24, 1.0, HZ);

const BEIGE: Rgb = [0.86, 0.80, 0.64];
const BEIGE_DARK: Rgb = [0.70, 0.64, 0.50];
const PLASTIC_DARK: Rgb = [0.20, 0.19, 0.18];
const HOLE: Rgb = [0.04, 0.04, 0.05];
const SCREEN: Rgb = [0.03, 0.10, 0.05];
const TEXT: Rgb = [0.35, 1.0, 0.55];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Irradiator,
    Shop,
}

/// Середина отверстия Облучателя в осях постройки (на передней плоскости).
pub fn hole(x: f32) -> Vec3 {
    Vec3::new(x, HOLE_Y, HZ)
}

pub fn tray() -> Vec3 {
    TRAY
}

pub fn slot() -> Vec3 {
    SLOT
}

/// Экран в осях постройки: середина стекла и куда оно смотрит.
pub fn screen() -> (Vec3, Vec3) {
    let rot = Quat::from_rotation_x(SCREEN_TILT);
    (Vec3::new(0.0, SCREEN_Y, SCREEN_Z + 0.05), rot * Vec3::Z)
}

/// Бежевый с лёгким затенением снизу и боков — пластик старого корпуса.
fn plastic(c: Rgb) -> impl Fn(Vec3, Vec3) -> Rgb {
    move |_, n| shade(c, 0.86 + 0.1 * n.y.max(0.0) + 0.04 * n.z.max(0.0))
}

pub fn mesh(kind: Kind) -> Mesh {
    let mut g = Geo::default();
    build(&mut g, kind);
    g.build()
}

fn build(g: &mut Geo, kind: Kind) {
    let fz = HZ; // передняя плоскость
    // Цоколь.
    g.rbox_ex(Vec3::new(0.0, 0.045, 0.0), Vec3::new(HX - 0.01, 0.045, HZ - 0.01), 0.02, plastic(PLASTIC_DARK), 0.0, None);
    // Тумба: сзади сплошная, спереди панели вокруг отверстий / лотка.
    let lo = 0.09;
    let back = 0.20;
    let col_main = move |p: Vec3, n: Vec3| {
        // Задняя стенка ниш отверстий — почти чёрная.
        let wy = p.y + (lo + BODY_TOP) * 0.5;
        let in_hole = n.z > 0.7 && (wy - HOLE_Y).abs() < HOLE_HALF && ((p.x - INTAKE_X).abs() < HOLE_HALF || (p.x - OUTLET_X).abs() < HOLE_HALF);
        if kind == Kind::Irradiator && in_hole { HOLE } else { shade(BEIGE, 0.86 + 0.1 * n.y.max(0.0)) }
    };
    let zc = (-HZ + back) * 0.5;
    g.rbox_ex(Vec3::new(0.0, (lo + BODY_TOP) * 0.5, zc), Vec3::new(HX, (BODY_TOP - lo) * 0.5, (HZ + back) * 0.5), 0.04, col_main, 0.0, None);
    let pz = (back + fz) * 0.5;
    let ph = (fz - back) * 0.5;
    let panel = |g: &mut Geo, x0: f32, x1: f32, y0: f32, y1: f32| {
        g.rbox_ex(Vec3::new((x0 + x1) * 0.5, (y0 + y1) * 0.5, pz), Vec3::new((x1 - x0) * 0.5, (y1 - y0) * 0.5, ph), 0.025, plastic(BEIGE), 0.0, None);
    };
    match kind {
        Kind::Irradiator => {
            let (h0, h1) = (HOLE_Y - HOLE_HALF, HOLE_Y + HOLE_HALF);
            panel(g, -HX, HX, lo, h0);
            panel(g, -HX, HX, h1, BODY_TOP);
            let (a0, a1) = (INTAKE_X - HOLE_HALF, INTAKE_X + HOLE_HALF);
            let (b0, b1) = (OUTLET_X - HOLE_HALF, OUTLET_X + HOLE_HALF);
            panel(g, -HX, a0, h0, h1);
            panel(g, a1, b0, h0, h1);
            panel(g, b1, HX, h0, h1);
            // Рамки: приёмник зелёный, выдача янтарная.
            for (x, c) in [(INTAKE_X, [0.25, 0.85, 0.42]), (OUTLET_X, [0.98, 0.72, 0.20])] {
                let r = HOLE_HALF + 0.012;
                let z = fz + 0.006;
                g.tube(Vec3::new(x - r, HOLE_Y - r, z), Vec3::new(x + r, HOLE_Y - r, z), 0.012, 0.012, 8, c, None);
                g.tube(Vec3::new(x - r, HOLE_Y + r, z), Vec3::new(x + r, HOLE_Y + r, z), 0.012, 0.012, 8, c, None);
                g.tube(Vec3::new(x - r, HOLE_Y - r, z), Vec3::new(x - r, HOLE_Y + r, z), 0.012, 0.012, 8, c, None);
                g.tube(Vec3::new(x + r, HOLE_Y - r, z), Vec3::new(x + r, HOLE_Y + r, z), 0.012, 0.012, 8, c, None);
                for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                    g.blob(Vec3::new(x + sx * r, HOLE_Y + sy * r, z), Vec3::splat(0.013), c, 0.0, 0);
                }
                // Стрелка под отверстием: «внутрь» и «наружу».
                g.beam(Vec3::new(x, HOLE_Y - HOLE_HALF - 0.06, fz + 0.004), Vec3::new(0.05, 0.008, 0.004), shade(c, 0.8));
            }
        }
        Kind::Shop => {
            // Лоток выдачи внизу: ниша с металлической губой.
            let (t0, t1) = (TRAY.y - 0.09, TRAY.y + 0.09);
            let (x0, x1) = (TRAY.x - 0.2, TRAY.x + 0.2);
            panel(g, -HX, HX, lo, t0);
            panel(g, -HX, HX, t1, BODY_TOP);
            panel(g, -HX, x0, t0, t1);
            panel(g, x1, HX, t0, t1);
            g.rbox_ex(Vec3::new(TRAY.x, TRAY.y, back + 0.01), Vec3::new(0.2, 0.09, 0.012), 0.01, |_, _| HOLE, 0.0, None);
            g.rbox_ex(Vec3::new(TRAY.x, t0 + 0.012, pz + 0.01), Vec3::new(0.2, 0.012, ph), 0.01, plastic([0.62, 0.64, 0.68]), 0.0, None);
            // Щель для монет в хромовой рамке и кнопка возврата.
            g.rbox_ex(SLOT + Vec3::Z * 0.008, Vec3::new(0.055, 0.04, 0.012), 0.012, plastic([0.72, 0.74, 0.78]), 0.0, None);
            g.beam(SLOT + Vec3::Z * 0.021, Vec3::new(0.035, 0.006, 0.003), HOLE);
            g.tube(SLOT + Vec3::new(0.0, -0.1, 0.0), SLOT + Vec3::new(0.0, -0.1, 0.02), 0.022, 0.022, 12, [0.85, 0.25, 0.2], Some([0.95, 0.35, 0.3]));
            // Кнопки цен: столбик под экраном.
            for k in 0..4 {
                let y = 0.98 - k as f32 * 0.07 + 0.07;
                g.rbox_ex(Vec3::new(-0.2, y, fz + 0.01), Vec3::new(0.1, 0.022, 0.012), 0.01, plastic([0.30, 0.62, 0.36]), 0.0, None);
                g.beam(Vec3::new(-0.06, y, fz + 0.004), Vec3::new(0.025, 0.006, 0.003), TEXT);
            }
            // Наклейка с ценой.
            g.rbox_ex(Vec3::new(0.25, 0.62, fz + 0.003), Vec3::new(0.09, 0.06, 0.003), 0.004, |_, _| [0.98, 0.86, 0.3], 0.0, None);
            g.beam(Vec3::new(0.25, 0.63, fz + 0.007), Vec3::new(0.05, 0.008, 0.002), [0.55, 0.12, 0.08]);
        }
    }
    // Решётка внизу: горизонтальные прорези.
    for k in 0..5 {
        let y = 0.14 + k as f32 * 0.045;
        let x = if kind == Kind::Shop { 0.26 } else { 0.0 };
        let w = if kind == Kind::Shop { 0.13 } else { 0.3 };
        if kind == Kind::Shop && y > TRAY.y - 0.12 {
            continue;
        }
        g.rbox_ex(Vec3::new(x, y, fz + 0.002), Vec3::new(w, 0.009, 0.004), 0.004, |_, _| PLASTIC_DARK, 0.0, None);
    }
    // Отсеки дисководов: две панели со щелью и кнопкой.
    if kind == Kind::Irradiator {
        for (k, y) in [0.94, 1.07].into_iter().enumerate() {
            g.rbox_ex(Vec3::new(-0.09, y, fz + 0.006), Vec3::new(0.27, 0.05, 0.008), 0.012, plastic(BEIGE_DARK), 0.0, None);
            g.beam(Vec3::new(-0.13, y + 0.005, fz + 0.015), Vec3::new(0.17, 0.007, 0.003), HOLE);
            g.blob(Vec3::new(0.11, y - 0.022, fz + 0.015), Vec3::new(0.018, 0.01, 0.008), shade(BEIGE, 0.95 - k as f32 * 0.1), 0.0, 0);
        }
        // Кнопка питания и лампочки.
        g.tube(Vec3::new(0.32, 1.0, fz), Vec3::new(0.32, 1.0, fz + 0.022), 0.035, 0.03, 14, BEIGE_DARK, Some(BEIGE));
        g.blob(Vec3::new(0.32, 1.1, fz + 0.01), Vec3::splat(0.012), [0.25, 1.0, 0.45], 0.0, 0);
        g.blob(Vec3::new(0.36, 1.1, fz + 0.01), Vec3::splat(0.012), [1.0, 0.55, 0.15], 0.0, 0);
    }
    // Полоса Velora под монитором.
    let stripe: Rgb = if kind == Kind::Shop { [0.20, 0.62, 0.32] } else { [0.18, 0.52, 0.62] };
    g.rbox_ex(Vec3::new(0.0, BODY_TOP - 0.06, fz + 0.004), Vec3::new(HX - 0.03, 0.018, 0.006), 0.006, plastic(stripe), 0.0, None);
    // Боковые решётки.
    for sx in [-1.0f32, 1.0] {
        for k in 0..6 {
            let z = -0.2 + k as f32 * 0.06;
            g.rbox_ex(Vec3::new(sx * (HX + 0.002), 0.75, z), Vec3::new(0.004, 0.3, 0.012), 0.004, |_, _| shade(BEIGE, 0.55), 0.0, None);
        }
    }
    // Блок монитора: бежевый короб, экран в утопленной рамке, козырёк.
    let top = HEIGHT - 0.02;
    g.rbox_ex(Vec3::new(0.0, (BODY_TOP + top) * 0.5, -0.02), Vec3::new(HX - 0.02, (top - BODY_TOP) * 0.5, HZ - 0.03), 0.06, plastic(BEIGE), 0.0, None);
    g.at(Transform::from_xyz(0.0, SCREEN_Y, SCREEN_Z).with_rotation(Quat::from_rotation_x(SCREEN_TILT)), |g| {
        g.rbox_ex(Vec3::ZERO, Vec3::new(SCREEN_HALF.x + 0.05, SCREEN_HALF.y + 0.05, 0.035), 0.03, plastic(BEIGE_DARK), 0.0, None);
        g.rbox_ex(Vec3::new(0.0, 0.0, 0.03), Vec3::new(SCREEN_HALF.x + 0.012, SCREEN_HALF.y + 0.012, 0.012), 0.01, |_, _| PLASTIC_DARK, 0.0, None);
        // Стекло чуть выпуклое, как у кинескопа.
        g.surface(10, 8, false, |u, v| {
            let x = (u - 0.5) * 2.0 * SCREEN_HALF.x;
            let y = (v - 0.5) * 2.0 * SCREEN_HALF.y;
            let bulge = 0.012 * (1.0 - (2.0 * u - 1.0).powi(2)) * (1.0 - (2.0 * v - 1.0).powi(2));
            (Vec3::new(x, y, 0.044 + bulge), SCREEN)
        });
        // Строки текста.
        for (k, w) in [0.17, 0.11, 0.19, 0.08, 0.14].into_iter().enumerate() {
            let y = SCREEN_HALF.y - 0.045 - k as f32 * 0.055;
            g.beam(Vec3::new(-SCREEN_HALF.x + 0.03 + w * 0.5, y, 0.058), Vec3::new(w * 0.5, 0.009, 0.002), if k == 0 { TEXT } else { shade(TEXT, 0.7) });
        }
    });
    g.rbox_ex(Vec3::new(0.0, SCREEN_Y + SCREEN_HALF.y + 0.1, HZ - 0.02), Vec3::new(SCREEN_HALF.x + 0.08, 0.018, 0.07), 0.015, plastic(BEIGE), 0.0, None);
    // Наверху: у Облучателя янтарная лампа, у автомата — вывеска с монетой.
    match kind {
        Kind::Irradiator => {
            g.lathe(Vec3::new(0.3, top, -0.15), &[(0.0, 0.0), (0.05, 0.0), (0.05, 0.03), (0.04, 0.09), (0.0, 0.11)], 12, |k| if k < 3 { PLASTIC_DARK } else { [1.0, 0.62, 0.15] });
            for k in 0..4 {
                g.rbox_ex(Vec3::new(-0.12 + k as f32 * 0.07, top + 0.002, -0.05), Vec3::new(0.02, 0.004, 0.18), 0.003, |_, _| shade(BEIGE, 0.6), 0.0, None);
            }
        }
        Kind::Shop => {
            g.rbox_ex(Vec3::new(0.0, top + 0.13, 0.0), Vec3::new(0.3, 0.11, 0.04), 0.03, plastic(stripe), 0.0, None);
            g.tube(Vec3::new(0.0, top + 0.13, 0.03), Vec3::new(0.0, top + 0.13, 0.055), 0.07, 0.07, 18, [0.85, 0.62, 0.15], Some([1.0, 0.82, 0.3]));
            g.tube(Vec3::new(0.0, top + 0.13, -0.03), Vec3::new(0.0, top + 0.13, -0.055), 0.07, 0.07, 18, [0.85, 0.62, 0.15], Some([1.0, 0.82, 0.3]));
            for sx in [-1.0f32, 1.0] {
                g.tube(Vec3::new(sx * 0.22, top - 0.01, 0.0), Vec3::new(sx * 0.22, top + 0.03, 0.0), 0.012, 0.012, 6, PLASTIC_DARK, None);
                g.blob(Vec3::new(sx * 0.36, top + 0.03, 0.0), Vec3::splat(0.03), [1.0, 0.8, 0.35], 0.0, 0);
            }
        }
    }
    // Кабели сзади до пола.
    for (x, c) in [(-0.2, [0.12, 0.12, 0.13]), (0.15, [0.22, 0.2, 0.18])] {
        g.rope(&[Vec3::new(x, 1.45, -HZ), Vec3::new(x * 1.1, 1.1, -HZ - 0.08), Vec3::new(x * 1.3, 0.35, -HZ - 0.14), Vec3::new(x * 1.6, 0.02, -HZ - 0.32)], 0.016, c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_is_high_and_faces_forward() {
        let (c, n) = screen();
        assert!(c.y > 1.4 && c.y < HEIGHT);
        assert!(n.z > 0.9 && n.y < 0.0);
        assert!(hole(INTAKE_X).x < 0.0 && hole(OUTLET_X).x > 0.0);
        let _ = mesh(Kind::Irradiator);
        let _ = mesh(Kind::Shop);
    }

    /// Выгрузка для просмотра без игры: `cargo test dump_cabinets -- --ignored`,
    /// потом `python target/structures_dump/render.py irradiator _a`.
    #[test]
    #[ignore]
    fn dump_cabinets() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/structures_dump");
        std::fs::create_dir_all(&dir).unwrap();
        for (kind, name) in [(Kind::Irradiator, "irradiator"), (Kind::Shop, "shop")] {
            let mut g = Geo::default();
            build(&mut g, kind);
            let mut out = String::new();
            for (t, c) in g.triangles() {
                for p in t {
                    out.push_str(&format!("{} {} {} ", p.x, p.y, p.z));
                }
                out.push_str(&format!("{} {} {} 0
", c[0], c[1], c[2]));
            }
            std::fs::write(dir.join(format!("{name}.txt")), out).unwrap();
        }
    }
}
