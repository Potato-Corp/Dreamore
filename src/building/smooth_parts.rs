//! Гладкие модели построек в мире «как рыба» (правки 2026-12-10, этап B): фонарь-мебель,
//! слесарный стол, стекольная печь, двери и люки. Размеры и точки прежние: модели пишутся
//! в кубиках старых моделей (`unit` — сторона кубика), но из скруглённых досок, брёвен,
//! тел вращения и камней (`structures::geo::Geo`). В руке и на значках — прежние кубики.

use crate::structures::geo::{Dice, Geo, Rgb, mix, shade};
use bevy::prelude::*;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

/// Модель в кубиках `unit` со сдвигом `offset` (м): всё внутри `f` пишется в кубиках.
fn in_cells(offset: Vec3, unit: f32, f: impl FnOnce(&mut Geo)) -> Geo {
    let mut g = Geo::default();
    g.at(Transform::from_translation(offset).with_scale(Vec3::splat(unit)), f);
    g
}

/// Брусок со скруглёнными рёбрами от угла `a` до угла `b` (в кубиках, включительно по клеткам).
fn slab(g: &mut Geo, a: Vec3, b: Vec3, r: f32, col: Rgb) {
    let (lo, hi) = (a.min(b), a.max(b));
    let half = (hi - lo) * 0.5;
    g.rbox_ex(lo + half, half, r.min(half.min_element() * 0.9), move |_, n| shade(col, 0.88 + 0.12 * n.y.max(0.0)), 0.0, None);
}

// ---------- фонарь-мебель ----------

const IRON: Rgb = [0.30, 0.30, 0.33];
const SHINE: Rgb = [0.62, 0.64, 0.70];
const BRASS: Rgb = [0.85, 0.66, 0.24];

/// Фонарь на цепи (клетка 16 кубиков, верх клетки — точка подвеса): цепь, крышка, четыре прута,
/// латунное дно. `offset` — где угол клетки (как у кубиковой модели).
/// `chain` — подвесная (цепь вверх); без неё фонарь стоит на полу, сверху ручка-дужка.
pub fn lamp(offset: Vec3, unit: f32, chain: bool) -> Mesh {
    in_cells(offset, unit, |g| {
        let c = Vec3::new(8.0, 0.0, 8.0);
        // Свеча внутри (правки 2026-12-12c: вместо светящегося овала — настоящий источник света).
        g.lathe(c, &[(0.0, 3.1), (1.05, 3.1), (1.05, 5.6), (0.85, 5.95), (0.0, 6.0)], 14, |_| [0.93, 0.88, 0.76]);
        g.tube(c + Vec3::Y * 5.9, c + Vec3::Y * 6.5, 0.12, 0.1, 6, [0.12, 0.1, 0.08], None);
        if !chain {
            // Дужка-ручка.
            let pts: Vec<Vec3> = (0..=12).map(|i| {
                let a = i as f32 / 12.0 * PI;
                c + Vec3::new(a.cos() * 2.2, 11.1 + a.sin() * 2.2, 0.0)
            }).collect();
            g.rope(&pts, 0.22, IRON);
        }
        // Цепь звеньями.
        for k in 0..if chain { 5 } else { 0 } {
            let mid = c + Vec3::Y * (15.5 - k as f32);
            let turn = if k % 2 == 0 { 0.0 } else { FRAC_PI_2 };
            let pts: Vec<Vec3> = (0..=10).map(|i| {
                let a = i as f32 / 10.0 * TAU;
                mid + Quat::from_rotation_y(turn) * Vec3::new(a.cos() * 0.35, a.sin() * 0.6, 0.0)
            }).collect();
            g.rope(&pts, 0.12, if k % 2 == 0 { SHINE } else { IRON });
        }
        g.lathe(c, &[(0.0, 12.0), (1.2, 12.0), (1.6, 11.6), (3.0, 10.8), (3.7, 10.2), (3.5, 9.8), (0.0, 9.8)], 18, |k| if k == 3 || k == 4 { SHINE } else { IRON });
        for k in 0..4 {
            let a = PI / 4.0 + k as f32 * FRAC_PI_2;
            let o = Vec3::new(a.cos(), 0.0, a.sin()) * 3.3;
            g.tube(c + o + Vec3::Y * 2.8, c + o + Vec3::Y * 10.0, 0.42, 0.42, 8, IRON, None);
        }
        g.lathe(c, &[(0.0, 1.9), (3.3, 1.9), (3.8, 2.3), (3.6, 2.9), (3.0, 3.1), (0.0, 3.1)], 18, |k| if k == 2 { [1.0, 0.86, 0.48] } else { BRASS });
    })
    .build()
}

/// Пламя свечи фонаря-мебели: капля, ярче белого (свечение — блумом камеры, без колец).
pub fn lamp_glow(offset: Vec3, unit: f32) -> Mesh {
    in_cells(offset, unit, |g| {
        let c = Vec3::new(8.0, 0.0, 8.0);
        g.lathe(c, &[(0.0, 6.3), (0.38, 6.55), (0.55, 7.0), (0.45, 7.6), (0.22, 8.2), (0.0, 8.7)], 12, |k| if k <= 1 { [1.0, 0.55, 0.18] } else { [1.0, 0.86, 0.55] });
    })
    .build()
}

// ---------- станции ----------

fn wood_tone(d: &mut Dice, c: Rgb) -> Rgb {
    shade(c, 0.92 + 0.16 * d.next())
}

/// Слесарный стол (кубики 26 × 13 × 13, перёд +Z): столешница из досок, ноги, тумба с ящиками,
/// полка с ящиком обрезков, тиски, молоток, напильник и замок.
pub fn locksmith(offset: Vec3, unit: f32) -> Mesh {
    in_cells(offset, unit, |g| {
        let mut d = Dice::new(61);
        let wood: Rgb = [0.56, 0.38, 0.22];
        let dark: Rgb = [0.36, 0.23, 0.13];
        let iron: Rgb = [0.42, 0.44, 0.49];
        let shine: Rgb = [0.72, 0.74, 0.79];
        // Столешница: три доски вдоль X.
        for k in 0..3 {
            let z0 = k as f32 * 13.0 / 3.0;
            let c = wood_tone(&mut d, wood);
            slab(g, Vec3::new(0.0, 11.0, z0 + 0.05), Vec3::new(26.0, 13.0, z0 + 13.0 / 3.0 - 0.05), 0.45, c);
        }
        // Ноги — скруглённые брусья.
        for (x, z) in [(1.0, 1.0), (1.0, 10.0), (23.0, 1.0), (23.0, 10.0)] {
            slab(g, Vec3::new(x, 0.0, z), Vec3::new(x + 2.0, 11.2, z + 2.0), 0.6, dark);
        }
        // Нижняя полка и ящик с обрезками на ней.
        slab(g, Vec3::new(2.5, 2.0, 2.0), Vec3::new(15.0, 3.0, 11.0), 0.35, shade(wood, 0.8));
        slab(g, Vec3::new(5.0, 3.0, 4.0), Vec3::new(11.0, 6.0, 10.0), 0.4, shade(wood, 0.65));
        for (k, x) in [6.4, 7.8, 9.3].into_iter().enumerate() {
            g.blob(Vec3::new(x, 6.0, 7.0 + k as f32 * 0.6 - 0.6), Vec3::new(0.9, 0.35, 0.6), shine, 0.2, k as u32);
        }
        // Тумба с тремя ящиками и ручками.
        slab(g, Vec3::new(15.0, 1.0, 1.0), Vec3::new(25.0, 11.0, 12.0), 0.5, shade(wood, 0.82));
        for k in 0..3 {
            let y = 1.6 + k as f32 * 3.1;
            slab(g, Vec3::new(15.6, y, 11.7), Vec3::new(24.4, y + 2.8, 12.4), 0.3, shade(wood, 0.9));
            g.tube(Vec3::new(18.5, y + 1.4, 12.6), Vec3::new(21.5, y + 1.4, 12.6), 0.3, 0.3, 8, shine, Some(shine));
        }
        // Железные уголки столешницы.
        for x in [0.0, 25.0] {
            slab(g, Vec3::new(x - 0.1, 10.8, 10.0), Vec3::new(x + 1.1, 13.1, 13.1), 0.25, iron);
        }
        // Тиски: основание, две губки, винт с рукоятью.
        g.lathe(Vec3::new(5.5, 13.0, 8.5), &[(0.0, 0.0), (2.6, 0.0), (2.8, 0.4), (2.2, 1.0), (0.0, 1.0)], 14, |_| shade(iron, 0.8));
        slab(g, Vec3::new(3.0, 14.0, 7.0), Vec3::new(8.0, 16.0, 9.0), 0.4, iron);
        slab(g, Vec3::new(3.0, 14.0, 10.0), Vec3::new(8.0, 16.0, 12.0), 0.4, shine);
        g.tube(Vec3::new(5.5, 15.0, 9.0), Vec3::new(5.5, 15.0, 14.2), 0.45, 0.45, 10, shade(iron, 0.9), None);
        g.tube(Vec3::new(3.0, 15.0, 14.3), Vec3::new(8.0, 15.0, 14.3), 0.3, 0.3, 8, shine, Some(shine));
        // Молоток: рукоять и голова.
        g.tube(Vec3::new(12.0, 13.5, 3.5), Vec3::new(18.0, 13.5, 3.5), 0.45, 0.5, 8, [0.70, 0.50, 0.30], None);
        slab(g, Vec3::new(18.0, 13.0, 2.0), Vec3::new(20.0, 15.0, 5.0), 0.5, iron);
        // Напильник с ручкой.
        slab(g, Vec3::new(13.0, 13.0, 8.0), Vec3::new(20.0, 13.6, 9.0), 0.25, shine);
        g.tube(Vec3::new(20.0, 13.4, 8.5), Vec3::new(23.0, 13.4, 8.5), 0.55, 0.45, 8, [0.52, 0.22, 0.13], Some([0.40, 0.17, 0.10]));
        // Замок: корпус и дужка.
        slab(g, Vec3::new(22.0, 13.0, 3.0), Vec3::new(25.0, 15.0, 4.2), 0.5, [0.80, 0.62, 0.22]);
        let arc: Vec<Vec3> = (0..=8).map(|i| {
            let a = i as f32 / 8.0 * PI;
            Vec3::new(23.5 + a.cos() * 1.0, 15.0 + a.sin() * 1.2, 3.6)
        }).collect();
        g.rope(&arc, 0.22, shine);
    })
    .build()
}

/// Жерло стекольной печи: половина ширины, низ, верх, глубина (в кубиках, как у кубиковой).
const MOUTH: (f32, f32, f32, f32) = (5.0, 2.0, 9.0, 7.0);

/// Стекольная печь (кубики 26 × 13 × 13, перёд +Z): кирпичная кладка рядами на растворе,
/// каменная арка жерла, закопчённая топка, труба сзади и готовое стекло на крыше.
pub fn kiln(offset: Vec3, unit: f32) -> Mesh {
    in_cells(offset, unit, |g| {
        let mut d = Dice::new(67);
        let (sx, sy, sz) = (26.0f32, 13.0f32, 13.0f32);
        let (mh, my0, my1, md) = MOUTH;
        let (mx0, mx1, mz) = (sx * 0.5 - mh, sx * 0.5 + mh, sz - md);
        let mortar: Rgb = [0.33, 0.28, 0.27];
        let soot: Rgb = [0.16, 0.12, 0.11];
        // Тело из раствора: зад целиком, спереди столбы, порог и перемычка вокруг жерла.
        slab(g, Vec3::new(0.2, 0.0, 0.2), Vec3::new(sx - 0.2, sy - 0.2, mz), 0.4, mortar);
        slab(g, Vec3::new(0.2, 0.0, mz - 0.5), Vec3::new(mx0, sy - 0.2, sz - 0.2), 0.4, mortar);
        slab(g, Vec3::new(mx1, 0.0, mz - 0.5), Vec3::new(sx - 0.2, sy - 0.2, sz - 0.2), 0.4, mortar);
        slab(g, Vec3::new(mx0 - 0.5, 0.0, mz - 0.5), Vec3::new(mx1 + 0.5, my0, sz - 0.2), 0.3, mortar);
        slab(g, Vec3::new(mx0 - 0.5, my1, mz - 0.5), Vec3::new(mx1 + 0.5, sy - 0.2, sz - 0.2), 0.3, mortar);
        // Копоть внутри топки.
        slab(g, Vec3::new(mx0, my0, mz - 0.3), Vec3::new(mx1, my1, mz + 0.05), 0.1, soot);
        slab(g, Vec3::new(mx0 - 0.05, my0 - 0.05, mz), Vec3::new(mx0 + 0.15, my1, sz - 0.3), 0.05, soot);
        slab(g, Vec3::new(mx1 - 0.15, my0 - 0.05, mz), Vec3::new(mx1 + 0.05, my1, sz - 0.3), 0.05, soot);
        slab(g, Vec3::new(mx0, my1 - 0.15, mz), Vec3::new(mx1, my1 + 0.05, sz - 0.3), 0.05, soot);
        // Кирпичи рядами по четырём сторонам: ряд 3 кубика, кирпич 6, ряды сдвинуты на полкирпича.
        let brick = |d: &mut Dice| -> Rgb { shade([0.64, 0.33, 0.24], 0.82 + 0.34 * d.next()) };
        let rows = (sy / 3.0).ceil() as i32;
        for (out, along, len, depth) in [(Vec3::Z, Vec3::X, sx, sz), (Vec3::NEG_Z, Vec3::X, sx, 0.0), (Vec3::X, Vec3::Z, sz, sx), (Vec3::NEG_X, Vec3::Z, sz, 0.0)] {
            for r in 0..rows {
                let (y0, y1) = (r as f32 * 3.0, ((r + 1) as f32 * 3.0).min(sy));
                let shift = if r % 2 == 0 { 0.0 } else { 3.0 };
                let mut t = -shift;
                while t < len {
                    let (a, b) = (t.max(0.0), (t + 6.0).min(len));
                    t += 6.0;
                    if b - a < 1.0 {
                        continue;
                    }
                    let mid_t = (a + b) * 0.5;
                    let mid_y = (y0 + y1) * 0.5;
                    // Спереди кирпичи не закрывают жерло.
                    if out == Vec3::Z && mid_y > my0 - 0.5 && mid_y < my1 + 0.5 && b > mx0 - 0.5 && a < mx1 + 0.5 {
                        continue;
                    }
                    let face = if out.x + out.z > 0.0 { depth + 0.25 } else { -0.25 };
                    let c = along * mid_t + Vec3::Y * mid_y + out.abs() * face;
                    let half = along * ((b - a) * 0.5 - 0.22) + Vec3::Y * ((y1 - y0) * 0.5 - 0.22) + out.abs() * 0.4;
                    let col = brick(&mut d);
                    g.rbox_ex(c, half, 0.45, move |_, n| shade(col, 0.88 + 0.14 * n.y.max(0.0)), 0.0, None);
                }
            }
        }
        // Кирпичи крыши: 4 ряда вдоль X.
        for r in 0..4 {
            let z0 = r as f32 * sz / 4.0;
            let mut t = if r % 2 == 0 { 0.0 } else { -3.0 };
            while t < sx {
                let (a, b) = (f32::max(t, 0.0), (t + 6.0).min(sx));
                t += 6.0;
                if b - a < 1.0 {
                    continue;
                }
                let col = brick(&mut d);
                slab(g, Vec3::new(a + 0.2, sy - 0.6, z0 + 0.2), Vec3::new(b - 0.2, sy + 0.2, z0 + sz / 4.0 - 0.2), 0.4, col);
            }
        }
        // Каменная арка вокруг жерла: клинья сверху, боковые камни и порог.
        let stone = |d: &mut Dice| -> Rgb { shade([0.58, 0.59, 0.62], 0.85 + 0.25 * d.next()) };
        for k in 0..5 {
            let a = PI * (k as f32 + 0.5) / 5.0;
            let c = Vec3::new(sx * 0.5 + a.cos() * (mh + 0.6), my1 - 1.0 + a.sin() * 2.2, sz + 0.2);
            g.blob(c, Vec3::new(1.2, 1.0, 0.6), stone(&mut d), 0.08, k);
        }
        for s in [-1.0f32, 1.0] {
            for k in 0..2 {
                g.blob(Vec3::new(sx * 0.5 + s * (mh + 0.8), my0 + 1.2 + k as f32 * 2.4, sz + 0.2), Vec3::new(0.9, 1.15, 0.6), stone(&mut d), 0.08, 10 + k);
            }
        }
        g.blob(Vec3::new(sx * 0.5, my0 - 0.4, sz + 0.1), Vec3::new(mh + 1.2, 0.5, 0.7), stone(&mut d), 0.05, 20);
        // Труба сзади: кладка в два ряда, тёмное отверстие сверху.
        let (cx, cz) = (20.0, 3.0);
        for r in 0..2 {
            let y0 = sy + r as f32 * 2.0;
            for (dx, dz, hx, hz) in [(0.0, -2.0, 2.5, 0.5), (0.0, 2.0, 2.5, 0.5), (-2.0, 0.0, 0.5, 1.6), (2.0, 0.0, 0.5, 1.6)] {
                let col = brick(&mut d);
                let o = if r % 2 == 0 { 0.0 } else { 0.15 };
                slab(g, Vec3::new(cx + dx - hx + o, y0, cz + dz - hz), Vec3::new(cx + dx + hx + o, y0 + 1.9, cz + dz + hz), 0.35, col);
            }
        }
        slab(g, Vec3::new(cx - 1.6, sy, cz - 1.6), Vec3::new(cx + 1.6, sy + 3.6, cz + 1.6), 0.2, soot);
        g.lathe(Vec3::new(cx, sy + 4.0, cz), &[(3.0, 0.0), (3.2, 0.3), (3.0, 0.8), (1.7, 0.8), (1.6, 0.5)], 16, |k| if k >= 3 { soot } else { [0.50, 0.50, 0.53] });
        // Готовое стекло на крыше: два гладких бруска.
        for (x, h, c) in [(4.5, 2.4, [0.55, 0.86, 0.80]), (8.5, 3.4, [0.62, 0.88, 0.95])] {
            g.rbox_ex(Vec3::new(x, sy + h * 0.5 + 0.1, 7.5), Vec3::new(0.9, h * 0.5, 0.9), 0.45, move |p, _| mix(c, [0.88, 0.99, 0.98], (p.y / h + 0.5).clamp(0.0, 1.0) * 0.6), 0.0, None);
        }
    })
    .build()
}

/// Раскалённое нутро стекольной печи: задняя стенка жерла с жаром и угли на поду.
pub fn kiln_embers(offset: Vec3, unit: f32) -> Mesh {
    in_cells(offset, unit, |g| {
        let (mh, my0, my1, md) = MOUTH;
        let mz = 13.0 - md;
        g.rbox_ex(Vec3::new(13.0, (my0 + my1) * 0.5, mz + 0.2), Vec3::new(mh - 0.3, (my1 - my0) * 0.5 - 0.2, 0.12), 0.1, |p, _| {
            let k = p.y / (my1 - my0) + 0.5;
            if k < 0.3 { [1.0, 0.92, 0.55] } else if k < 0.7 { [1.0, 0.62, 0.18] } else { [0.85, 0.30, 0.08] }
        }, 0.0, None);
        let mut d = Dice::new(71);
        for k in 0..14 {
            let c = Vec3::new(13.0 + d.range(-mh + 0.8, mh - 0.8), my0 + 0.3, d.range(mz + 0.6, 12.0));
            let col = if d.next() > 0.6 { [1.0, 0.75, 0.25] } else { [0.80, 0.28, 0.08] };
            g.blob(c, Vec3::new(0.7, 0.35, 0.6), col, 0.2, k);
        }
    })
    .build()
}

// ---------- двери и люки ----------

/// Дверь (16 × 32 × 3 кубика): рама, доски, окошко крестом, железные петли, ручка с двух сторон.
/// Петли слева, у `right` — справа. `boards` — светлый и тёмный тон досок, `frame` — рама.
pub fn door(offset: Vec3, unit: f32, right: bool, frame: Rgb, boards: [Rgb; 2]) -> Mesh {
    in_cells(offset, unit, |g| {
        let fx = |x: f32| if right { 16.0 - x } else { x };
        let bx = |g: &mut Geo, x0: f32, y0: f32, z0: f32, x1: f32, y1: f32, z1: f32, r: f32, c: Rgb| {
            slab(g, Vec3::new(fx(x0), y0, z0), Vec3::new(fx(x1), y1, z1), r, c);
        };
        let (t, inset) = (3.0, 0.45);
        // Рама: стойки, низ, верх, средняя перекладина, рамка окна.
        bx(g, 0.0, 0.0, 0.0, 2.0, 32.0, t, 0.5, frame);
        bx(g, 14.0, 0.0, 0.0, 16.0, 32.0, t, 0.5, frame);
        bx(g, 1.5, 0.0, 0.0, 14.5, 2.0, t, 0.5, shade(frame, 0.95));
        bx(g, 1.5, 30.0, 0.0, 14.5, 32.0, t, 0.5, shade(frame, 0.95));
        bx(g, 1.5, 15.0, 0.0, 14.5, 17.0, t, 0.5, frame);
        bx(g, 3.0, 19.0, 0.1, 13.0, 20.0, t - 0.1, 0.4, frame);
        bx(g, 3.0, 28.0, 0.1, 13.0, 29.0, t - 0.1, 0.4, frame);
        bx(g, 3.0, 19.5, 0.1, 4.0, 28.5, t - 0.1, 0.4, frame);
        bx(g, 12.0, 19.5, 0.1, 13.0, 28.5, t - 0.1, 0.4, frame);
        // Доски внизу (три, вертикально) и вверху вокруг окна.
        for k in 0..3 {
            let x0 = 2.0 + k as f32 * 4.0;
            bx(g, x0 + 0.08, 1.8, inset, x0 + 4.0 - 0.08, 15.2, t - inset, 0.35, boards[k % 2]);
        }
        bx(g, 2.0, 16.8, inset, 3.1, 30.2, t - inset, 0.3, boards[1]);
        bx(g, 12.9, 16.8, inset, 14.0, 30.2, t - inset, 0.3, boards[1]);
        bx(g, 3.0, 16.8, inset, 13.0, 19.2, t - inset, 0.3, boards[0]);
        bx(g, 3.0, 28.8, inset, 13.0, 30.2, t - inset, 0.3, boards[0]);
        // Перекрестие окна (тоньше полотна).
        bx(g, 7.0, 20.0, 1.0, 9.0, 28.0, 2.0, 0.3, frame);
        bx(g, 4.0, 23.0, 1.0, 12.0, 25.0, 2.0, 0.3, frame);
        // Петли: железные полосы с обеих сторон и ось.
        for y in [5.0f32, 29.0] {
            for (z0, z1) in [(-0.35, 0.05), (t - 0.05, t + 0.35)] {
                bx(g, 0.0, y, z0, 6.0, y + 2.0, z1, 0.15, IRON);
            }
            g.tube(Vec3::new(fx(0.0), y - 0.3, t * 0.5), Vec3::new(fx(0.0), y + 2.3, t * 0.5), 0.55, 0.55, 10, SHINE, Some(SHINE));
        }
        // Ручка: латунная скоба с двух сторон.
        for (z, dz) in [(-0.2f32, -1.0f32), (t + 0.2, 1.0)] {
            let pts = [Vec3::new(fx(13.0), 12.0, z), Vec3::new(fx(13.0), 12.2, z + dz * 0.8), Vec3::new(fx(13.0), 14.8, z + dz * 0.8), Vec3::new(fx(13.0), 15.0, z)];
            g.rope(&pts, 0.35, BRASS);
        }
    })
    .build()
}

/// Люк (16 × 3 × 16 кубиков, петли у z = 0): рама, доски вдоль Z, две железные полосы, кольцо.
pub fn trapdoor(offset: Vec3, unit: f32, frame: Rgb, boards: [Rgb; 2]) -> Mesh {
    in_cells(offset, unit, |g| {
        let t = 3.0;
        slab(g, Vec3::new(0.0, 0.0, 0.0), Vec3::new(16.0, t, 1.5), 0.45, frame);
        slab(g, Vec3::new(0.0, 0.0, 14.5), Vec3::new(16.0, t, 16.0), 0.45, frame);
        slab(g, Vec3::new(0.0, 0.0, 1.0), Vec3::new(1.5, t, 15.0), 0.45, frame);
        slab(g, Vec3::new(14.5, 0.0, 1.0), Vec3::new(16.0, t, 15.0), 0.45, frame);
        for k in 0..4 {
            let x0 = 1.5 + k as f32 * 13.0 / 4.0;
            slab(g, Vec3::new(x0 + 0.06, 0.4, 1.4), Vec3::new(x0 + 13.0 / 4.0 - 0.06, t - 0.4, 14.6), 0.35, boards[k % 2]);
        }
        // Полосы сверху и снизу.
        for x in [3.5f32, 12.5] {
            for (y0, y1) in [(-0.3, 0.1), (t - 0.1, t + 0.3)] {
                slab(g, Vec3::new(x - 0.6, y0, 0.0), Vec3::new(x + 0.6, y1, 13.0), 0.15, IRON);
            }
            g.tube(Vec3::new(x - 1.2, t * 0.5, 0.25), Vec3::new(x + 1.2, t * 0.5, 0.25), 0.6, 0.6, 10, SHINE, Some(SHINE));
        }
        // Кольцо сверху и снизу.
        for y in [t + 0.25, -0.25] {
            let pts: Vec<Vec3> = (0..=16).map(|i| {
                let a = i as f32 / 16.0 * TAU;
                Vec3::new(8.0 + a.cos() * 1.6, y, 11.5 + a.sin() * 1.3)
            }).collect();
            g.rope(&pts, 0.3, BRASS);
        }
    })
    .build()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smooth_building_parts_are_valid() {
        let o = Vec3::ZERO;
        let u = 0.056;
        let meshes = [lamp(o, u, true), lamp(o, u, false), lamp_glow(o, u), locksmith(o, u), kiln(o, u), kiln_embers(o, u), door(o, u, true, [0.47, 0.31, 0.17], [[0.76, 0.56, 0.33], [0.62, 0.43, 0.24]]), trapdoor(o, u, [0.47, 0.31, 0.17], [[0.76, 0.56, 0.33], [0.62, 0.43, 0.24]])];
        for (i, m) in meshes.iter().enumerate() {
            let Some(bevy::mesh::VertexAttributeValues::Float32x3(p)) = m.attribute(Mesh::ATTRIBUTE_POSITION) else { panic!("{i}") };
            assert!(!p.is_empty() && p.iter().flatten().all(|v| v.is_finite()), "{i}");
            // Всё в пределах клетки-двух (нет улетевших вершин).
            assert!(p.iter().all(|v| v.iter().all(|c| c.abs() < 2.2)), "{i}");
        }
    }
}
