//! Геометрия технического сектора кодом, тем же сборщиком гладких мешей, что и постройки
//! мира (`structures::geo`): стены и своды по планировке (`layout`), колонны, пульты, стойки,
//! генераторы, баки, стеллажи, кабели и трубы. Всё в осях сектора (пол на y = 0).
//!
//! Экраны терминалов сюда не входят: у каждого свой материал (прочитан / не прочитан),
//! их ставит `mod.rs` по `Scene::screens`.

use super::layout::{self, DAIS, Look, ROOMS, Style, TERMINALS};
use crate::structures::geo::{Dice, Geo, Rgb, mix, shade};
use crate::structures::models::palette::{CONCRETE, ROCK, STONE, TEAL, WHITE_PANEL};
use bevy::prelude::*;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

/// Лампа сектора.
pub struct Lamp {
    pub at: Vec3,
    pub color: Color,
    pub power: f32,
    pub range: f32,
    /// Мигает (старая лампа дневного света, лампочка в катакомбах).
    pub flicker: bool,
}

/// Экран терминала: середина, поворот (экран смотрит по +z поворота), половины размеров.
#[derive(Clone, Copy, Debug)]
pub struct Screen {
    pub center: Vec3,
    pub rot: Quat,
    pub half: Vec2,
}

#[derive(Default)]
pub struct Scene {
    pub body: Geo,
    pub glow: Geo,
    pub lights: Vec<Lamp>,
    pub screens: Vec<Screen>,
}

// Цвета сектора: старый бетон, тёмная масляная краска, немного бирюзы Velora.
const FLOOR: Rgb = [0.40, 0.40, 0.38];
const FLOOR_DARK: Rgb = [0.30, 0.31, 0.30];
const CEILING: Rgb = [0.34, 0.34, 0.33];
const PAINT: Rgb = [0.30, 0.37, 0.34];
const SKIRT: Rgb = [0.24, 0.25, 0.25];
const STRIPE: Rgb = [0.14, 0.44, 0.43];
const HAZARD: Rgb = [0.70, 0.58, 0.20];
const METAL: Rgb = [0.40, 0.42, 0.44];
const METAL_DARK: Rgb = [0.22, 0.23, 0.25];
const BEIGE: Rgb = [0.76, 0.72, 0.60];
const ENAMEL: Rgb = [0.24, 0.33, 0.28];
const CABLE: Rgb = [0.10, 0.10, 0.11];
const SCREEN_DARK: Rgb = [0.015, 0.05, 0.03];
const SCAN: Rgb = [0.04, 0.16, 0.08];
const TEXT_GLOW: Rgb = [0.16, 0.62, 0.30];
const WARM: Rgb = [1.0, 0.86, 0.62];
const COLD: Rgb = [0.78, 0.92, 0.88];

/// Шаг разбиения стен вдоль, м (своды катакомб и проёмы-арки повторяют профиль).
const WALL_STEP: f32 = 0.25;

pub fn build() -> Scene {
    let mut s = Scene::default();
    let mut d = Dice::new(0x5EC7_0007);
    // Без ржавчины: бетон и кладка — камень, всё остальное — крашеный металл.
    s.body.kind = Some(4);
    shell(&mut s);
    s.body.kind = Some(6);
    hall(&mut s, &mut d);
    lobby(&mut s);
    server_room(&mut s, &mut d);
    generator_room(&mut s);
    archive(&mut s, &mut d);
    cooling_room(&mut s);
    corridors(&mut s);
    fill(&mut s, &mut d);
    s.body.kind = Some(4);
    catacombs(&mut s, &mut d);
    s.body.kind = Some(6);
    for (i, t) in TERMINALS.iter().enumerate() {
        let sc = terminal(&mut s, i, t);
        s.screens.push(sc);
    }
    s
}

// ---------- оболочка: пол, стены, потолки ----------

/// Слегка неровный бетон: пятна и потёки по точке.
fn stained(c: Rgb, p: Vec3) -> Rgb {
    let n = ((p.x * 0.37).sin() * (p.z * 0.29 + p.y * 0.6).cos() * 0.5 + 0.5) * ((p.x * 1.7 + p.z * 1.3).sin() * 0.5 + 0.5);
    let streak = ((p.x * 3.1 + p.z * 2.3).sin() * 0.5 + 0.5).powf(6.0) * (1.0 - (p.y / 4.0).clamp(0.0, 1.0));
    shade(c, 0.9 + 0.12 * n - 0.12 * streak)
}

/// Кладка катакомб: ряды камней со швами, каждый камень своего оттенка.
fn masonry(p: Vec3, along: f32) -> Rgb {
    let row = (p.y / 0.32).floor();
    let off = if row as i32 % 2 == 0 { 0.0 } else { 0.27 };
    let col = ((along + off) / 0.55).floor();
    let h = ((row * 12.9898 + col * 78.233).sin() * 43_758.547).fract().abs();
    let base = mix(STONE, ROCK, 0.35 + 0.4 * h);
    let fy = (p.y / 0.32).fract();
    let fx = ((along + off) / 0.55).fract();
    let seam = fy < 0.08 || fx < 0.05;
    if seam { shade(base, 0.55) } else { shade(base, 0.85 + 0.15 * h) }
}

/// Полосы стены по высоте для вида комнаты: (низ, верх, цвет).
fn bands(style: Style) -> Vec<(f32, f32, Rgb)> {
    match style {
        Style::Hall | Style::Tech => vec![(0.0, 0.15, SKIRT), (0.15, 1.15, PAINT), (1.15, 1.24, STRIPE), (1.24, 99.0, CONCRETE)],
        Style::Corridor => vec![(0.0, 0.1, SKIRT), (0.1, 1.2, PAINT), (1.2, 1.27, HAZARD), (1.27, 99.0, CONCRETE)],
        Style::Lobby => vec![(0.0, 0.45, [0.60, 0.62, 0.63]), (0.45, 2.0, WHITE_PANEL), (2.0, 2.25, TEAL), (2.25, 99.0, WHITE_PANEL)],
        Style::Catacomb => vec![(0.0, 99.0, STONE)],
    }
}

/// Сетка с нормалью внутрь `inward` (сам решает, переворачивать ли).
fn sheet(g: &mut Geo, nu: usize, nv: usize, inward: Vec3, f: impl Fn(f32, f32) -> (Vec3, Rgb)) {
    let (p00, _) = f(0.0, 0.0);
    let (p10, _) = f(1.0, 0.0);
    let (p01, _) = f(0.0, 1.0);
    let n = (p10 - p00).cross(p01 - p00);
    g.surface(nu, nv, n.dot(inward) < 0.0, f);
}

fn shell(s: &mut Scene) {
    for (i, r) in ROOMS.iter().enumerate() {
        floor_and_ceiling(s, i);
        let corners = [Vec2::new(r.lo.x, r.lo.y), Vec2::new(r.hi.x, r.lo.y), Vec2::new(r.hi.x, r.hi.y), Vec2::new(r.lo.x, r.hi.y)];
        for k in 0..4 {
            let (a, b) = (corners[k], corners[(k + 1) % 4]);
            let dir = (b - a).normalize();
            // Наружу: обход идёт по часовой (сверху, −z вверх), наружу — влево от хода.
            // (Было наоборот: проёмы не находились, и в каждом стояла стена без столкновения.)
            let out = Vec2::new(dir.y, -dir.x);
            wall_edge(s, i, a, b, out);
        }
    }
}

fn floor_and_ceiling(s: &mut Scene, i: usize) {
    let r = &ROOMS[i];
    let size = r.hi - r.lo;
    let g = &mut s.body;
    let floor_col = match r.style {
        Style::Catacomb => mix(STONE, ROCK, 0.6),
        Style::Lobby => [0.62, 0.64, 0.66],
        _ => FLOOR,
    };
    let nu = (size.x / 2.0).ceil() as usize + 1;
    let nv = (size.y / 2.0).ceil() as usize + 1;
    sheet(g, nu, nv, Vec3::Y, |u, v| {
        let p = Vec3::new(r.lo.x + size.x * u, 0.0, r.lo.y + size.y * v);
        (p, stained(floor_col, p))
    });
    // Швы плиток пола (в зале и комнатах — через 2 м, в ходах — поперёк через 1,5 м).
    let seam = shade(floor_col, 0.6);
    match r.style {
        Style::Hall | Style::Tech | Style::Lobby => {
            let step = if r.style == Style::Lobby { 1.0 } else { 2.0 };
            let mut x = r.lo.x + step;
            while x < r.hi.x - 0.1 {
                g.beam(Vec3::new(x, 0.004, (r.lo.y + r.hi.y) * 0.5), Vec3::new(0.02, 0.004, size.y * 0.5 - 0.02), seam);
                x += step;
            }
            let mut z = r.lo.y + step;
            while z < r.hi.y - 0.1 {
                g.beam(Vec3::new((r.lo.x + r.hi.x) * 0.5, 0.004, z), Vec3::new(size.x * 0.5 - 0.02, 0.004, 0.02), seam);
                z += step;
            }
        }
        Style::Corridor => {
            let long_x = size.x > size.y;
            let (a, b) = if long_x { (r.lo.x, r.hi.x) } else { (r.lo.y, r.hi.y) };
            let mut t = a + 1.5;
            while t < b - 0.2 {
                let c = if long_x { Vec3::new(t, 0.004, (r.lo.y + r.hi.y) * 0.5) } else { Vec3::new((r.lo.x + r.hi.x) * 0.5, 0.004, t) };
                let h = if long_x { Vec3::new(0.02, 0.004, size.y * 0.5 - 0.02) } else { Vec3::new(size.x * 0.5 - 0.02, 0.004, 0.02) };
                g.beam(c, h, seam);
                t += 1.5;
            }
        }
        Style::Catacomb => {}
    }
    // Потолок: у катакомб — свод.
    if r.style == Style::Catacomb {
        let along_z = size.x <= size.y;
        let (len, wid) = if along_z { (size.y, size.x) } else { (size.x, size.y) };
        let nu = (len / 0.5).ceil() as usize + 1;
        sheet(g, nu, 17, Vec3::NEG_Y, |u, v| {
            let l = if along_z { Vec2::new(r.lo.x + wid * v, r.lo.y + len * u) } else { Vec2::new(r.lo.x + len * u, r.lo.y + wid * v) };
            let y = layout::ceil_at(i, l);
            let p = Vec3::new(l.x, y, l.y);
            (p, masonry(Vec3::new(p.x, y + v * 2.0, p.z), len * u))
        });
    } else {
        sheet(g, nu, nv, Vec3::NEG_Y, |u, v| {
            let p = Vec3::new(r.lo.x + size.x * u, r.h, r.lo.y + size.y * v);
            (p, stained(CEILING, p))
        });
    }
}

/// Стена вдоль края комнаты `i` от `a` до `b`: куски без соседа — от пола до потолка,
/// против соседа (проём) — от его потолка до своего (перемычка, у катакомб арка).
fn wall_edge(s: &mut Scene, i: usize, a: Vec2, b: Vec2, out: Vec2) {
    let len = a.distance(b);
    let n = (len / WALL_STEP).ceil().max(1.0) as usize;
    let at = |k: f32| a + (b - a) * (k / n as f32);
    let neighbor = |k: usize| layout::room_at(at(k as f32 + 0.5) + out * 0.05).filter(|j| *j != i);
    let mut k = 0;
    while k < n {
        let nb = neighbor(k);
        let mut e = k + 1;
        while e < n && neighbor(e) == nb {
            e += 1;
        }
        let (p0, p1) = (at(k as f32), at(e as f32));
        wall_run(s, i, p0, p1, (e - k) + 1, nb, out);
        k = e;
    }
}

fn wall_run(s: &mut Scene, i: usize, p0: Vec2, p1: Vec2, nu: usize, nb: Option<usize>, out: Vec2) {
    let r = &ROOMS[i];
    // Стенку чуть внутрь от края, иначе стены соседних комнат в проёме спорят за пиксели.
    let inset = -out * 0.002;
    let inward = Vec3::new(-out.x, 0.0, -out.y);
    let bottom = |p: Vec2| nb.map_or(0.0, |j| layout::ceil_at(j, p + out * 0.01));
    let top = |p: Vec2| layout::ceil_at(i, p - out * 0.01);
    let mid = (p0 + p1) * 0.5;
    if nb.is_some() && (0..=8).all(|k| {
        let p = p0.lerp(p1, k as f32 / 8.0);
        bottom(p) >= top(p) - 0.01
    }) {
        return;
    }
    let along = |p: Vec2| p.dot(Vec2::new(out.y, -out.x));
    for (lo, hi, c) in bands(r.style) {
        sheet(&mut s.body, nu, 2, inward, |u, v| {
            let p = p0.lerp(p1, u) + inset;
            let (b0, t0) = (bottom(p), top(p));
            let (y0, y1) = (lo.max(b0).min(t0), hi.min(t0).max(b0));
            let y0 = y0.min(y1);
            let y = y0 + (y1 - y0) * v;
            let q = Vec3::new(p.x, y, p.y);
            let col = if r.style == Style::Catacomb { masonry(q, along(p)) } else { stained(c, q) };
            (q, col)
        });
    }
    // Рама проёма: тёмный стальной косяк по краям, если сосед ниже (дверь в ход).
    if let Some(j) = nb
        && r.style != Style::Catacomb
        && ROOMS[j].style != Style::Catacomb
        && ROOMS[j].h < r.h - 0.05
    {
        let h = ROOMS[j].h;
        for p in [p0, p1] {
            let c = Vec3::new(p.x, h * 0.5, p.y) + inward * 0.06;
            s.body.rbox_ex(c, Vec3::new(0.09, h * 0.5, 0.09), 0.03, |_, _| METAL_DARK, 0.0, None);
        }
        let c = Vec3::new(mid.x, h + 0.08, mid.y) + inward * 0.06;
        let half_len = p0.distance(p1) * 0.5 + 0.09;
        let half = if out.x.abs() > 0.5 { Vec3::new(0.09, 0.1, half_len) } else { Vec3::new(half_len, 0.1, 0.09) };
        s.body.rbox_ex(c, half, 0.03, |_, _| METAL_DARK, 0.0, None);
        // Табличка-полоса над дверью.
        s.glow.beam(Vec3::new(mid.x, h + 0.3, mid.y) + inward * 0.02, if out.x.abs() > 0.5 { Vec3::new(0.005, 0.04, 0.35) } else { Vec3::new(0.35, 0.04, 0.005) }, [0.10, 0.32, 0.30]);
    }
}

// ---------- общие вещи ----------

/// Сделать `f` в повёрнутых осях (позиция, поворот по y) для меша и свечения сразу.
fn placed(s: &mut Scene, at: Vec3, yaw: f32, f: impl FnOnce(&mut Geo, &mut Geo)) {
    let tf = Transform::from_translation(at).with_rotation(Quat::from_rotation_y(yaw));
    let (b, g) = (s.body.xf, s.glow.xf);
    s.body.xf = b * tf;
    s.glow.xf = g * tf;
    f(&mut s.body, &mut s.glow);
    s.body.xf = b;
    s.glow.xf = g;
}

/// Во сколько раз ярче заданного (просьба 2026-12-04: «немного светлее»).
const BRIGHT: f32 = 1.6;

fn lamp(s: &mut Scene, at: Vec3, color: Rgb, power: f32, range: f32, flicker: bool) {
    s.lights.push(Lamp { at, color: Color::srgb(color[0], color[1], color[2]), power: power * BRIGHT, range: range * 1.15, flicker });
}

/// Подвесной светильник с эмалированным абажуром: трос от потолка до `y`.
fn hanging_lamp(s: &mut Scene, x: f32, z: f32, ceiling: f32, y: f32, power: f32, range: f32) {
    s.body.tube(Vec3::new(x, ceiling, z), Vec3::new(x, y + 0.25, z), 0.015, 0.015, 5, CABLE, None);
    s.body.lathe(Vec3::new(x, y, z), &[(0.0, 0.32), (0.08, 0.3), (0.12, 0.25), (0.42, 0.02), (0.44, -0.02)], 20, |k| if k >= 3 { [0.70, 0.72, 0.66] } else { ENAMEL });
    s.glow.blob(Vec3::new(x, y + 0.04, z), Vec3::new(0.11, 0.09, 0.11), WARM, 0.0, 0);
    lamp(s, Vec3::new(x, y - 0.3, z), WARM, power, range, false);
}

/// Лампочка в сетке на потолке хода.
fn caged_bulb(s: &mut Scene, at: Vec3, color: Rgb, power: f32, range: f32, flicker: bool) {
    s.body.lathe(at + Vec3::Y * 0.02, &[(0.0, 0.0), (0.09, 0.0), (0.09, 0.05), (0.0, 0.06)], 10, |_| METAL_DARK);
    for k in 0..4 {
        let a = k as f32 / 4.0 * TAU;
        let d = Vec3::new(a.cos(), 0.0, a.sin()) * 0.09;
        s.body.rope(&[at + d, at + d * 1.1 - Vec3::Y * 0.12, at - Vec3::Y * 0.2], 0.008, METAL_DARK);
    }
    s.glow.blob(at - Vec3::Y * 0.09, Vec3::splat(0.06), color, 0.0, 0);
    lamp(s, at - Vec3::Y * 0.3, color, power, range, flicker);
}

/// Провисший кабель между точками.
fn sag(g: &mut Geo, a: Vec3, b: Vec3, drop: f32, r: f32, c: Rgb) {
    let pts: Vec<Vec3> = (0..=12)
        .map(|k| {
            let t = k as f32 / 12.0;
            a.lerp(b, t) - Vec3::Y * drop * 4.0 * t * (1.0 - t)
        })
        .collect();
    g.rope(&pts, r, c);
}

/// Серверная стойка (лицо на +z): тёмный шкаф со скруглёнными краями, ряды огоньков.
fn rack(s: &mut Scene, at: Vec3, yaw: f32, d: &mut Dice, live: bool) {
    let leds: Vec<(Vec3, Rgb)> = if live {
        (0..10)
            .flat_map(|k| (0..3).map(move |j| (k, j)))
            .filter_map(|(k, j)| {
                if d.next() < 0.3 {
                    return None;
                }
                let c = match (d.next() * 4.0) as u32 {
                    0 => [1.0, 0.6, 0.15],
                    1 => [0.35, 0.75, 1.0],
                    _ => [0.3, 1.0, 0.45],
                };
                Some((Vec3::new(-0.2 + j as f32 * 0.08, 0.3 + k as f32 * 0.16, 0.365), c))
            })
            .collect()
    } else {
        Vec::new()
    };
    placed(s, at, yaw, |b, g| {
        b.rbox_ex(Vec3::Y * 1.0, Vec3::new(0.32, 1.0, 0.36), 0.05, |p, _| if (p.y * 6.0).fract() < 0.06 { METAL_DARK } else { [0.20, 0.22, 0.25] }, 0.0, None);
        // Ручка двери и решётка вентиляции.
        b.tube(Vec3::new(0.24, 0.8, 0.37), Vec3::new(0.24, 1.2, 0.37), 0.015, 0.015, 6, METAL, None);
        b.solid(Vec3::new(-0.32, 0.0, -0.36), Vec3::new(0.32, 2.0, 0.36));
        for (p, c) in leds {
            g.beam(p, Vec3::new(0.014, 0.012, 0.004), c);
        }
    });
}

/// Стол оператора с ЭЛТ-монитором (экран на +z, стул перед ним). `screen` — чем светится экран.
fn desk(s: &mut Scene, at: Vec3, yaw: f32, screen: Option<Rgb>, chair_turn: f32) {
    placed(s, at, yaw, |b, g| {
        b.rbox_ex(Vec3::new(0.0, 0.76, 0.0), Vec3::new(0.75, 0.03, 0.4), 0.02, |_, _| [0.46, 0.48, 0.47], 0.0, None);
        b.rbox_ex(Vec3::new(-0.45, 0.37, 0.0), Vec3::new(0.26, 0.37, 0.36), 0.04, |p, _| if (p.y * 4.0).fract() < 0.05 { METAL_DARK } else { [0.52, 0.55, 0.53] }, 0.0, None);
        for z in [-0.34, 0.34] {
            b.tube(Vec3::new(0.68, 0.0, z), Vec3::new(0.68, 0.74, z), 0.025, 0.025, 6, METAL, None);
        }
        // ЭЛТ-монитор: корпус и выпуклая спина.
        b.rbox_ex(Vec3::new(0.0, 1.07, -0.08), Vec3::new(0.24, 0.21, 0.2), 0.05, |_, _| BEIGE, 0.0, None);
        b.blob(Vec3::new(0.0, 1.06, -0.3), Vec3::new(0.19, 0.16, 0.14), BEIGE, 0.0, 0);
        b.lathe(Vec3::new(0.0, 0.79, -0.08), &[(0.0, 0.0), (0.13, 0.0), (0.1, 0.03), (0.05, 0.08), (0.0, 0.08)], 12, |_| BEIGE);
        b.rbox_ex(Vec3::new(0.0, 0.81, 0.22), Vec3::new(0.22, 0.015, 0.07), 0.01, |_, _| [0.70, 0.68, 0.60], 0.0, None);
        b.solid(Vec3::new(-0.75, 0.0, -0.42), Vec3::new(0.75, 0.82, 0.4));
        if let Some(c) = screen {
            g.surface(2, 2, false, |u, v| (Vec3::new(-0.19 + 0.38 * u, 0.93 + 0.29 * v, 0.122), c));
            // Строчки текста на экране.
            for k in 0..5 {
                let w = 0.06 + ((k * 37 % 11) as f32) * 0.012;
                g.beam(Vec3::new(-0.15 + w, 1.16 - k as f32 * 0.045, 0.124), Vec3::new(w, 0.008, 0.002), shade(c, 3.0));
            }
        } else {
            g.surface(2, 2, false, |u, v| (Vec3::new(-0.19 + 0.38 * u, 0.93 + 0.29 * v, 0.122), SCREEN_DARK));
        }
    });
    // Стул на колёсиках перед столом.
    let tf = Quat::from_rotation_y(yaw);
    let chair = at + tf * Vec3::new(0.1, 0.0, 0.85);
    office_chair(s, chair, yaw + chair_turn);
}

fn office_chair(s: &mut Scene, at: Vec3, yaw: f32) {
    placed(s, at, yaw, |b, _| {
        for k in 0..5 {
            let a = k as f32 / 5.0 * TAU;
            b.tube(Vec3::new(0.0, 0.08, 0.0), Vec3::new(a.cos() * 0.28, 0.05, a.sin() * 0.28), 0.02, 0.02, 5, METAL_DARK, None);
            b.blob(Vec3::new(a.cos() * 0.28, 0.03, a.sin() * 0.28), Vec3::splat(0.03), CABLE, 0.0, 0);
        }
        b.tube(Vec3::new(0.0, 0.08, 0.0), Vec3::new(0.0, 0.45, 0.0), 0.03, 0.03, 8, METAL, None);
        b.rbox_ex(Vec3::new(0.0, 0.48, 0.0), Vec3::new(0.24, 0.05, 0.23), 0.045, |_, _| [0.20, 0.30, 0.30], 0.0, None);
        b.rbox_ex(Vec3::new(0.0, 0.82, 0.22), Vec3::new(0.22, 0.27, 0.04), 0.04, |_, _| [0.20, 0.30, 0.30], 0.0, None);
    });
}

/// Большой тёмный экран на стене: рама, тусклые строки и блоки «данных».
fn big_display(s: &mut Scene, d: &mut Dice, c: Vec3, half: Vec2, yaw: f32) {
    let rows = ((half.y * 2.0) / 0.16) as i32;
    let blocks: Vec<(Vec3, Vec3)> = (0..rows)
        .filter_map(|k| {
            if d.next() < 0.35 {
                return None;
            }
            let w = half.x * (0.15 + d.next() * 0.6);
            let x = -half.x + 0.25 + w + d.next() * (half.x * 2.0 - 2.0 * w - 0.5).max(0.0);
            Some((Vec3::new(x, half.y - 0.25 - k as f32 * 0.16, 0.03), Vec3::new(w, 0.03, 0.003)))
        })
        .collect();
    placed(s, c, yaw, |b, g| {
        b.rbox_ex(Vec3::new(0.0, 0.0, -0.06), Vec3::new(half.x + 0.18, half.y + 0.18, 0.08), 0.06, |_, _| METAL_DARK, 0.0, None);
        g.surface(2, 2, false, |u, v| (Vec3::new(-half.x + 2.0 * half.x * u, -half.y + 2.0 * half.y * v, 0.025), SCREEN_DARK));
        let mut y = -half.y + 0.06;
        while y < half.y {
            g.beam(Vec3::new(0.0, y, 0.027), Vec3::new(half.x - 0.02, 0.006, 0.002), SCAN);
            y += 0.08;
        }
        for (p, h) in blocks {
            g.beam(p, h, TEXT_GLOW);
        }
        // Крепления к стене.
        for x in [-half.x * 0.6, half.x * 0.6] {
            b.tube(Vec3::new(x, half.y + 0.18, -0.06), Vec3::new(x, half.y + 0.7, -0.12), 0.04, 0.04, 6, METAL_DARK, None);
        }
    });
}

/// Кабельный лоток вдоль стены на высоте `y` от `a` до `b` (точки на полу у стены), с жгутом.
fn cable_tray(s: &mut Scene, a: Vec3, b: Vec3, y: f32) {
    let (a, b) = (a.with_y(y), b.with_y(y));
    let dir = (b - a).normalize_or(Vec3::X);
    let side = Vec3::new(-dir.z, 0.0, dir.x);
    s.body.beam_to(a, b, 0.32, 0.04, METAL);
    for off in [-0.15f32, 0.15] {
        s.body.beam_to(a + side * off + Vec3::Y * 0.05, b + side * off + Vec3::Y * 0.05, 0.02, 0.1, METAL);
    }
    for (k, off) in [-0.08f32, 0.0, 0.08].into_iter().enumerate() {
        let lift = 0.05 + k as f32 * 0.015;
        s.body.tube(a + side * off + Vec3::Y * lift, b + side * off + Vec3::Y * lift, 0.03, 0.03, 6, if k == 1 { [0.18, 0.30, 0.45] } else { CABLE }, None);
    }
}

/// Подвесы лотка к потолку `ceil` через 1,8 м: две тяги и поперечина под лотком
/// (раньше лоток в серверной висел в воздухе — «палка летает»).
fn tray_hangers(s: &mut Scene, a: Vec3, b: Vec3, y: f32, ceil: f32) {
    let len = a.xz().distance(b.xz());
    let dir = (b - a).with_y(0.0).normalize_or(Vec3::X);
    let side = Vec3::new(-dir.z, 0.0, dir.x);
    let n = (len / 1.8).ceil().max(1.0) as usize;
    for k in 0..=n {
        let p = a.with_y(y) + dir * (0.25 + (len - 0.5) * k as f32 / n as f32);
        s.body.beam_to(p - side * 0.2 - Vec3::Y * 0.03, p + side * 0.2 - Vec3::Y * 0.03, 0.04, 0.03, METAL_DARK);
        for o in [-0.19f32, 0.19] {
            s.body.tube(p + side * o - Vec3::Y * 0.04, (p + side * o).with_y(ceil), 0.012, 0.012, 5, METAL_DARK, None);
        }
        s.body.beam_to(p.with_y(ceil - 0.01) - side * 0.24, p.with_y(ceil - 0.01) + side * 0.24, 0.08, 0.02, METAL_DARK);
    }
}

/// Кронштейны лотка у стены: полка от стены (`wall` — куда стена) и раскос вниз.
fn tray_brackets(s: &mut Scene, a: Vec3, b: Vec3, y: f32, wall: Vec3, gap: f32) {
    let len = a.xz().distance(b.xz());
    let dir = (b - a).with_y(0.0).normalize_or(Vec3::X);
    let n = (len / 2.0).ceil().max(1.0) as usize;
    for k in 0..=n {
        let p = a.with_y(y) + dir * (0.25 + (len - 0.5) * k as f32 / n as f32);
        let w = p + wall * gap;
        s.body.beam_to(w - Vec3::Y * 0.03, p - wall * 0.18 - Vec3::Y * 0.03, 0.04, 0.03, METAL_DARK);
        s.body.beam_to(w - Vec3::Y * 0.45, p - wall * 0.1 - Vec3::Y * 0.05, 0.03, 0.03, METAL_DARK);
        s.body.beam_to(w - Vec3::Y * 0.5, w + Vec3::Y * 0.02, 0.08, 0.02, METAL_DARK);
    }
}

// ---------- главный зал ----------

fn hall(s: &mut Scene, d: &mut Dice) {
    let r = ROOMS[layout::HALL];
    let h = r.h;
    // Колонны.
    for x in [-7.0f32, 7.0] {
        for z in [-7.0f32, 1.0, 9.0] {
            s.body.lathe(Vec3::new(x, 0.0, z), &[(0.0, 0.0), (0.66, 0.0), (0.66, 0.35), (0.48, 0.5), (0.46, h - 0.9), (0.62, h - 0.6), (0.7, h - 0.45), (0.7, h), (0.0, h)], 24, |k| if k <= 2 { SKIRT } else { CONCRETE });
            // Полоса краски и номер-табличка.
            s.body.lathe(Vec3::new(x, 1.15, z), &[(0.475, 0.0), (0.475, 0.1)], 24, |_| STRIPE);
            s.body.solid(Vec3::new(x - 0.66, 0.0, z - 0.66), Vec3::new(x + 0.66, h, z + 0.66));
        }
    }
    // Балки потолка поперёк и вдоль.
    let mut z = r.lo.y + 2.0;
    while z < r.hi.y - 1.0 {
        s.body.beam_to(Vec3::new(r.lo.x, h - 0.35, z), Vec3::new(r.hi.x, h - 0.35, z), 0.45, 0.7, shade(CONCRETE, 0.92));
        z += 4.0;
    }
    for x in [-7.0f32, 7.0] {
        s.body.beam_to(Vec3::new(x, h - 0.3, r.lo.y), Vec3::new(x, h - 0.3, r.hi.y), 0.6, 0.6, shade(CONCRETE, 0.95));
    }
    // Помост и центральный пульт стоит на нём (терминал 1).
    let (dc, dh, dy) = DAIS;
    s.body.rbox_ex(Vec3::new(dc.x, dy * 0.5, dc.y), Vec3::new(dh.x, dy * 0.5, dh.y), 0.08, |p, n| if n.y > 0.5 && (p.x.abs() > dh.x - 0.3 || p.z.abs() > dh.y - 0.3) { HAZARD } else { shade(FLOOR_DARK, 0.95 + 0.05 * n.y) }, 0.0, None);
    s.body.solid(Vec3::new(dc.x - dh.x, 0.0, dc.y - dh.y), Vec3::new(dc.x + dh.x, dy, dc.y + dh.y));
    // Два боковых пульта на помосте, без экранов-терминалов: старые мониторы.
    for x in [-3.2f32, 3.2] {
        desk(s, Vec3::new(x, dy, -3.4), 0.0, Some([0.05, 0.22, 0.10]), 0.3 * x.signum());
    }
    // Ряды столов операторов южнее помоста, лицом к экранам.
    for (row, z) in [4.0f32, 7.6].into_iter().enumerate() {
        for (k, x) in [-5.4f32, -1.8, 1.8, 5.4].into_iter().enumerate() {
            let on = (row * 4 + k) % 3 != 1;
            desk(s, Vec3::new(x, 0.0, z), 0.0, on.then_some([0.04, 0.17, 0.08]), (k as f32 - 1.5) * 0.25);
        }
    }
    // Большие экраны на северной стене.
    let wall = r.lo.y + 0.1;
    big_display(s, d, Vec3::new(0.0, 5.1, wall), Vec2::new(4.0, 1.9), 0.0);
    for x in [-9.5f32, 9.5] {
        big_display(s, d, Vec3::new(x, 5.0, wall), Vec2::new(2.3, 1.35), 0.0);
    }
    lamp(s, Vec3::new(0.0, 4.6, wall + 1.5), [0.35, 0.95, 0.55], 9_000.0, 12.0, false);
    // Банк приборных шкафов под экранами (с прохода в северный ход у западного края — свободно).
    s.body.rbox_ex(Vec3::new(2.0, 0.65, wall + 0.33), Vec3::new(10.5, 0.65, 0.33), 0.06, |p, _| if (p.x * 1.25).fract().abs() < 0.03 { METAL_DARK } else { [0.36, 0.40, 0.38] }, 0.0, None);
    s.body.rbox_ex(Vec3::new(2.0, 1.32, wall + 0.42), Vec3::new(10.5, 0.04, 0.42), 0.03, |_, _| [0.46, 0.48, 0.47], 0.0, None);
    s.body.solid(Vec3::new(-8.5, 0.0, r.lo.y), Vec3::new(12.5, 1.36, wall + 0.84));
    for k in 0..34 {
        let x = -8.0 + k as f32 * 0.6;
        let c = [[0.3, 1.0, 0.45], [1.0, 0.65, 0.15], [0.3, 1.0, 0.45], [0.8, 0.15, 0.1]][k % 4];
        s.glow.beam(Vec3::new(x, 0.95, wall + 0.665), Vec3::new(0.03, 0.02, 0.004), shade(c, 0.7));
    }
    // Стойки вдоль боковых стен (кроме проёмов в ходы).
    let mut z = r.lo.y + 1.2;
    while z < r.hi.y - 1.0 {
        if !(-2.2..=2.2).contains(&z) {
            rack(s, Vec3::new(r.lo.x + 0.42, 0.0, z), FRAC_PI_2, d, (z as i32) % 4 != 0);
        }
        if !(3.3..=7.7).contains(&z) {
            rack(s, Vec3::new(r.hi.x - 0.42, 0.0, z), -FRAC_PI_2, d, (z as i32) % 5 != 0);
        }
        z += 0.72;
    }
    // Лотки над стойками, кабели от лотков провисают к колоннам и дальше к экранам.
    for (x, wall) in [(r.lo.x + 0.4, Vec3::NEG_X), (r.hi.x - 0.4, Vec3::X)] {
        let (a, b) = (Vec3::new(x, 0.0, r.lo.y + 0.5), Vec3::new(x, 0.0, r.hi.y - 0.5));
        cable_tray(s, a, b, 2.6);
        tray_brackets(s, a, b, 2.6, wall, 0.4);
    }
    for z in [-7.0f32, 1.0, 9.0] {
        sag(&mut s.body, Vec3::new(r.lo.x + 0.4, 2.7, z), Vec3::new(-7.46, 6.2, z), -0.6, 0.05, CABLE);
        sag(&mut s.body, Vec3::new(r.hi.x - 0.4, 2.7, z), Vec3::new(7.46, 6.2, z), -0.6, 0.05, CABLE);
        sag(&mut s.body, Vec3::new(-6.6, 6.6, z), Vec3::new(6.6, 6.6, z), 1.4, 0.045, if z > 0.0 { CABLE } else { [0.18, 0.30, 0.45] });
    }
    for x in [-7.0f32, 7.0] {
        sag(&mut s.body, Vec3::new(x, 6.9, -7.4), Vec3::new(x * 0.4, 7.2, r.lo.y + 0.2), 0.9, 0.05, CABLE);
    }
    // Галерея над входом с юга: плита на кронштейнах и перила (недоступна, для вида).
    let gy = 4.3;
    s.body.rbox_ex(Vec3::new(0.0, gy, r.hi.y - 0.9), Vec3::new(9.0, 0.08, 0.9), 0.04, |_, n| if n.y > 0.5 { [0.34, 0.36, 0.37] } else { METAL_DARK }, 0.0, None);
    let rail: Vec<Vec3> = (0..=18).map(|k| Vec3::new(-9.0 + k as f32, gy + 1.0, r.hi.y - 1.75)).collect();
    s.body.rope(&rail, 0.03, METAL);
    for k in 0..=6 {
        let x = -9.0 + k as f32 * 3.0;
        s.body.tube(Vec3::new(x, gy, r.hi.y - 1.75), Vec3::new(x, gy + 1.0, r.hi.y - 1.75), 0.025, 0.025, 6, METAL, None);
        s.body.beam_to(Vec3::new(x, gy - 1.2, r.hi.y - 0.05), Vec3::new(x, gy - 0.05, r.hi.y - 1.6), 0.1, 0.12, METAL_DARK);
    }
    // Свет: подвесные лампы над рядами, по одной у боковых стен.
    for (x, z) in [(-3.5f32, 5.8f32), (3.5, 5.8), (-3.5, -2.0), (3.5, -2.0), (-10.5, 2.0), (10.5, 2.0), (0.0, 12.5), (0.0, -9.5)] {
        hanging_lamp(s, x, z, h - 0.7, 5.6, 26_000.0, 16.0);
    }
}

// ---------- лифтовая ----------

fn lobby(s: &mut Scene) {
    let r = ROOMS[layout::LOBBY];
    // Клеть лифта у южной стены: рама из труб, решётчатая дверь отъехала.
    let (x0, x1, z0, z1) = (-1.3f32, 1.3f32, 30.4f32, r.hi.y - 0.05);
    for (x, z) in [(x0, z0), (x1, z0), (x0, z1), (x1, z1)] {
        s.body.tube(Vec3::new(x, 0.0, z), Vec3::new(x, r.h, z), 0.06, 0.06, 8, METAL_DARK, None);
    }
    s.body.rbox_ex(Vec3::new(0.0, 0.05, (z0 + z1) * 0.5), Vec3::new(1.25, 0.05, (z1 - z0) * 0.5), 0.03, |p, _| if ((p.x + p.z) * 3.0).fract() < 0.5 { HAZARD } else { METAL_DARK }, 0.0, None);
    let mut x = x0 + 0.15;
    while x < -0.2 {
        s.body.tube(Vec3::new(x, 0.1, z0), Vec3::new(x, 2.4, z0), 0.015, 0.015, 5, METAL, None);
        x += 0.14;
    }
    s.body.beam_to(Vec3::new(x0, 2.4, z0), Vec3::new(x1, 2.4, z0), 0.08, 0.08, METAL_DARK);
    s.body.beam_to(Vec3::new(x0, 0.12, z0), Vec3::new(-0.2, 0.12, z0), 0.06, 0.06, METAL_DARK);
    for x in [x0, x1] {
        for y in [0.8f32, 1.6] {
            s.body.tube(Vec3::new(x, y, z0), Vec3::new(x, y, z1), 0.02, 0.02, 5, METAL, None);
        }
    }
    // Тросы уходят в потолок.
    for x in [-0.4f32, 0.4] {
        s.body.tube(Vec3::new(x, 2.4, (z0 + z1) * 0.5), Vec3::new(x, r.h, (z0 + z1) * 0.5), 0.02, 0.02, 5, CABLE, None);
    }
    // Клеть проходная (просьба 2026-12-05: «зайти в лифт и стоять»): твёрдые бока и
    // задвинутая часть решётки, проём справа открыт. Пол клети — ступенька 0,1 м.
    s.body.solid(Vec3::new(x0 - 0.08, 0.0, z0 - 0.06), Vec3::new(x0 + 0.06, r.h, r.hi.y));
    s.body.solid(Vec3::new(x1 - 0.06, 0.0, z0 - 0.06), Vec3::new(x1 + 0.08, r.h, r.hi.y));
    s.body.solid(Vec3::new(x0, 0.0, z0 - 0.06), Vec3::new(-0.2, r.h, z0 + 0.06));
    // Пульт лифта: пластина и две кнопки.
    let p = layout::LIFT_PANEL;
    s.body.rbox_ex(p + Vec3::new(0.0, 0.0, -0.02), Vec3::new(0.16, 0.26, 0.03), 0.02, |_, _| [0.80, 0.82, 0.82], 0.0, None);
    s.glow.blob(p + Vec3::new(0.0, 0.08, -0.055), Vec3::new(0.045, 0.045, 0.02), [0.3, 1.0, 0.45], 0.0, 0);
    s.glow.blob(p + Vec3::new(0.0, -0.08, -0.055), Vec3::new(0.045, 0.045, 0.02), [0.9, 0.2, 0.12], 0.0, 0);
    // Знак Velora на восточной стене: бирюзовая табличка со светящимся кольцом.
    let sign = Vec3::new(r.hi.x - 0.04, 2.0, 28.8);
    s.body.rbox_ex(sign, Vec3::new(0.04, 0.35, 0.9), 0.05, |_, _| TEAL, 0.0, None);
    s.glow.at(Transform::from_translation(sign - Vec3::X * 0.045).with_rotation(Quat::from_rotation_z(FRAC_PI_2)), |g| {
        g.lathe(Vec3::new(0.0, 0.0, -0.55), &[(0.16, 0.0), (0.2, 0.0), (0.2, 0.01), (0.16, 0.01)], 20, |_| [0.6, 1.0, 0.95]);
    });
    for k in 0..3 {
        s.glow.beam(sign + Vec3::new(-0.045, 0.1 - k as f32 * 0.1, 0.25), Vec3::new(0.003, 0.025, 0.42 - k as f32 * 0.1), [0.85, 0.97, 0.95]);
    }
    // Скамья у восточной стены.
    s.body.rbox_ex(Vec3::new(r.hi.x - 0.35, 0.45, 27.2), Vec3::new(0.25, 0.05, 0.8), 0.04, |_, _| [0.24, 0.46, 0.48], 0.0, None);
    for z in [26.6f32, 27.8] {
        s.body.tube(Vec3::new(r.hi.x - 0.35, 0.0, z), Vec3::new(r.hi.x - 0.35, 0.42, z), 0.03, 0.03, 6, METAL, None);
    }
    s.body.solid(Vec3::new(r.hi.x - 0.6, 0.0, 26.4), Vec3::new(r.hi.x, 0.5, 28.0));
    // Плоский светильник на потолке.
    s.body.rbox_ex(Vec3::new(0.0, r.h - 0.04, 28.6), Vec3::new(0.9, 0.04, 0.3), 0.03, |_, _| [0.80, 0.82, 0.82], 0.0, None);
    s.glow.beam(Vec3::new(0.0, r.h - 0.085, 28.6), Vec3::new(0.82, 0.005, 0.22), COLD);
    lamp(s, Vec3::new(0.0, r.h - 0.6, 28.6), COLD, 9_000.0, 10.0, false);
}

// ---------- серверная ----------

fn server_room(s: &mut Scene, d: &mut Dice) {
    let r = ROOMS[4];
    for z in [-6.6f32, -3.2, 3.2, 6.6] {
        let yaw = if z < 0.0 { 0.0 } else { PI };
        let mut x = -33.2;
        while x < -25.3 {
            if !(-31.4..=-28.6).contains(&x) {
                let live = d.next() > 0.15;
                rack(s, Vec3::new(x, 0.0, z), yaw, d, live);
            }
            x += 0.7;
        }
        // Лоток над рядом.
        cable_tray(s, Vec3::new(-33.6, 0.0, z), Vec3::new(-25.0, 0.0, z), 2.35);
        tray_hangers(s, Vec3::new(-33.6, 0.0, z), Vec3::new(-25.0, 0.0, z), 2.35, r.h);
    }
    // Кабели с лотков к потолку и в стену.
    for z in [-6.6f32, -3.2, 3.2, 6.6] {
        sag(&mut s.body, Vec3::new(-25.0, 2.42, z), Vec3::new(-24.05, 3.9, z * 0.6), 0.25, 0.04, CABLE);
    }
    // Охлаждение: решётки в полу вдоль рядов (тёмные полосы).
    for z in [-4.9f32, 4.9] {
        s.body.beam(Vec3::new(-29.3, 0.006, z), Vec3::new(4.2, 0.006, 0.3), [0.18, 0.19, 0.19]);
    }
    for x in [-31.5f32, -27.0] {
        for z in [-5.0f32, 0.0, 5.0] {
            caged_bulb(s, Vec3::new(x, r.h - 0.05, z), COLD, if z == 0.0 { 11_000.0 } else { 4_000.0 }, 10.0, x < -30.0 && z > 0.0);
        }
    }
}

// ---------- генераторная ----------

fn generator(s: &mut Scene, x0: f32, x1: f32, z: f32) {
    let len = x1 - x0;
    let axis_y = 1.6;
    s.body.rbox_ex(Vec3::new((x0 + x1) * 0.5, 0.2, z), Vec3::new(len * 0.5 + 0.3, 0.2, 1.1), 0.06, |p, n| stained(shade(CONCRETE, 0.85), p * (0.8 + 0.2 * n.y)), 0.0, None);
    let prof = [(0.0, 0.0), (0.9, 0.0), (1.2, 0.25), (1.25, 0.4), (1.25, len - 0.4), (1.2, len - 0.25), (0.9, len), (0.4, len + 0.25), (0.0, len + 0.3)];
    s.body.at(Transform::from_xyz(x0, axis_y, z).with_rotation(Quat::from_rotation_z(-FRAC_PI_2)), |g| {
        g.lathe(Vec3::ZERO, &prof, 32, |k| if k == 0 || k == 8 { METAL_DARK } else { ENAMEL });
        // Бандажи.
        for t in [0.9f32, len * 0.5, len - 0.9] {
            g.lathe(Vec3::Y * t, &[(1.27, 0.0), (1.32, 0.05), (1.32, 0.2), (1.27, 0.25)], 32, |_| METAL);
        }
    });
    // Лапы, патрубки вверх, табличка и лампа-маячок.
    for x in [x0 + 0.8, x1 - 0.8] {
        s.body.rbox_ex(Vec3::new(x, 0.55, z), Vec3::new(0.25, 0.3, 1.0), 0.05, |_, _| METAL_DARK, 0.0, None);
    }
    for (k, x) in [x0 + 1.6, x1 - 1.6].into_iter().enumerate() {
        let top = Vec3::new(x, axis_y + 1.2, z);
        s.body.tube(top, top + Vec3::Y * 1.6, 0.22, 0.22, 14, METAL, Some(METAL_DARK));
        s.body.tube(top + Vec3::Y * 1.6, Vec3::new(x, 6.4, z - 0.3 + k as f32 * 0.6), 0.22, 0.22, 14, METAL, None);
    }
    s.glow.blob(Vec3::new(x0 + 0.3, axis_y + 1.25, z), Vec3::splat(0.09), [1.0, 0.55, 0.1], 0.0, 0);
    s.body.solid(Vec3::new(x0 - 0.35, 0.0, z - 1.3), Vec3::new(x1 + 0.35, axis_y + 1.3, z + 1.3));
}

fn generator_room(s: &mut Scene) {
    let r = ROOMS[7];
    generator(s, 33.0, 39.0, -6.6);
    generator(s, 33.0, 39.0, -11.1);
    // Трансформаторные шкафы у западной стены, с жёлто-чёрной полосой внизу.
    for z in [-13.5f32, -11.6, -9.7, -7.8, -5.9] {
        s.body.rbox_ex(Vec3::new(r.lo.x + 0.55, 1.05, z), Vec3::new(0.5, 1.05, 0.85), 0.06, |p, _| if p.y < 0.35 && ((p.y + p.z) * 4.0).fract() < 0.5 { HAZARD } else if p.y < 0.35 { CABLE } else { [0.44, 0.47, 0.45] }, 0.0, None);
        s.glow.beam(Vec3::new(r.lo.x + 1.06, 1.7, z), Vec3::new(0.004, 0.06, 0.25), [1.0, 0.65, 0.15]);
        s.body.solid(Vec3::new(r.lo.x, 0.0, z - 0.85), Vec3::new(r.lo.x + 1.05, 2.1, z + 0.85));
    }
    let (ta, tb) = (Vec3::new(r.lo.x + 0.5, 0.0, r.lo.y + 0.6), Vec3::new(r.lo.x + 0.5, 0.0, r.hi.y - 0.6));
    cable_tray(s, ta, tb, 3.2);
    tray_brackets(s, ta, tb, 3.2, Vec3::NEG_X, 0.5);
    // Магистраль под потолком вдоль генераторов.
    for k in 0..2 {
        let y = 5.6 + k as f32 * 0.5;
        s.body.tube(Vec3::new(r.lo.x + 0.4, y, -8.85 + k as f32 * 0.6), Vec3::new(r.hi.x - 0.1, y, -8.85 + k as f32 * 0.6), 0.16, 0.16, 12, if k == 0 { METAL } else { ENAMEL }, None);
    }
    // Оранжевый тёплый свет и тусклые лампы.
    for (x, z) in [(30.0f32, -4.5f32), (30.0, -12.5), (36.0, -8.85)] {
        hanging_lamp(s, x, z, r.h - 0.2, 4.4, 15_000.0, 13.0);
    }
    lamp(s, Vec3::new(33.2, 3.2, -8.85), [1.0, 0.55, 0.15], 4_000.0, 6.0, true);
}

// ---------- архив ----------

fn shelf_row(s: &mut Scene, d: &mut Dice, x0: f32, x1: f32, z: f32) {
    let h = 2.4;
    let depth = 0.3;
    let mut x = x0;
    while x <= x1 + 0.01 {
        s.body.rbox_ex(Vec3::new(x, h * 0.5, z), Vec3::new(0.03, h * 0.5, depth), 0.015, |_, _| METAL, 0.0, None);
        x += 1.0;
    }
    for k in 0..5 {
        let y = 0.12 + k as f32 * 0.55;
        s.body.rbox_ex(Vec3::new((x0 + x1) * 0.5, y, z), Vec3::new((x1 - x0) * 0.5, 0.015, depth), 0.01, |_, _| shade(METAL, 1.1), 0.0, None);
        if k == 4 {
            break;
        }
        // Коробки с документами и катушки плёнки.
        let mut px = x0 + 0.1;
        while px < x1 - 0.2 {
            let w = 0.12 + d.next() * 0.12;
            if d.next() < 0.2 {
                px += w * 2.0 + 0.05;
                continue;
            }
            if d.next() < 0.35 {
                // Катушка: диск на ребре.
                s.body.at(Transform::from_xyz(px + 0.06, y + 0.17, z).with_rotation(Quat::from_rotation_z(FRAC_PI_2)), |g| {
                    g.lathe(Vec3::ZERO, &[(0.0, 0.0), (0.16, 0.0), (0.16, 0.05), (0.05, 0.05), (0.05, 0.07), (0.0, 0.07)], 14, |_| [0.28, 0.27, 0.26]);
                });
                px += 0.12;
            } else {
                let hh = 0.12 + d.next() * 0.1;
                let col = mix([0.62, 0.52, 0.38], [0.70, 0.66, 0.56], d.next());
                s.body.rbox_ex(Vec3::new(px + w, y + 0.015 + hh, z + (d.next() - 0.5) * 0.05), Vec3::new(w, hh, depth * 0.8), 0.02, |_, n| shade(col, 0.85 + 0.15 * n.y.max(0.0)), 0.0, None);
                px += w * 2.0 + 0.02;
            }
        }
    }
    s.body.solid(Vec3::new(x0 - 0.05, 0.0, z - depth), Vec3::new(x1 + 0.05, h, z + depth));
}

fn archive(s: &mut Scene, d: &mut Dice) {
    let r = ROOMS[9];
    shelf_row(s, d, -12.0, 1.0, -34.6);
    shelf_row(s, d, -7.5, 1.0, -25.7);
    // Стол с картами посередине.
    let t = Vec3::new(-3.0, 0.0, -32.3);
    s.body.rbox_ex(t + Vec3::Y * 0.85, Vec3::new(1.5, 0.04, 0.6), 0.03, |_, _| [0.42, 0.33, 0.24], 0.0, None);
    for (dx, dz) in [(-1.35, -0.5), (1.35, -0.5), (-1.35, 0.5), (1.35, 0.5)] {
        s.body.tube(t + Vec3::new(dx, 0.0, dz), t + Vec3::new(dx, 0.82, dz), 0.035, 0.035, 6, METAL_DARK, None);
    }
    for k in 0..4 {
        let p = t + Vec3::new(-1.0 + k as f32 * 0.6, 0.895, (k as f32 * 0.7).sin() * 0.2);
        s.body.rbox_ex(p, Vec3::new(0.25, 0.003, 0.18), 0.002, |_, _| [0.82, 0.80, 0.72], 0.0, None);
    }
    s.body.solid(t - Vec3::new(1.5, 0.0, 0.6), t + Vec3::new(1.5, 0.9, 0.6));
    // Люминесцентные лампы: одна мигает.
    for (x, flick) in [(-8.0f32, false), (-1.0, true)] {
        let c = Vec3::new(x, r.h - 0.08, -30.0);
        s.body.rbox_ex(c, Vec3::new(0.7, 0.05, 0.14), 0.03, |_, _| METAL, 0.0, None);
        s.glow.tube(c + Vec3::new(-0.62, -0.07, 0.0), c + Vec3::new(0.62, -0.07, 0.0), 0.025, 0.025, 8, COLD, None);
        lamp(s, c - Vec3::Y * 0.5, COLD, 9_000.0, 11.0, flick);
    }
}

// ---------- охлаждение ----------

fn cooling_room(s: &mut Scene) {
    let r = ROOMS[11];
    let tank = [0.52, 0.60, 0.64];
    for x in [15.5f32, 19.5, 23.5, 27.5] {
        let c = Vec3::new(x, 0.0, -33.6);
        s.body.lathe(c, &[(0.0, 0.0), (1.0, 0.0), (1.05, 0.12), (1.05, 3.1), (0.85, 3.5), (0.3, 3.65), (0.0, 3.68)], 28, |k| if k <= 1 { METAL_DARK } else { tank });
        for y in [0.8f32, 1.9, 2.9] {
            s.body.lathe(c + Vec3::Y * y, &[(1.06, 0.0), (1.1, 0.04), (1.1, 0.14), (1.06, 0.18)], 28, |_| METAL);
        }
        // Шкала уровня и вентиль.
        s.glow.beam(c + Vec3::new(0.0, 1.6, 1.07), Vec3::new(0.03, 0.6, 0.004), [0.25, 0.75, 0.95]);
        s.body.tube(c + Vec3::Y * 3.6, Vec3::new(x, r.h, -33.6), 0.14, 0.14, 12, METAL, None);
        s.body.solid(c - Vec3::new(1.1, 0.0, 1.1), c + Vec3::new(1.1, 3.6, 1.1));
    }
    // Коллектор: труба между баками у потолка и вниз в пол.
    s.body.tube(Vec3::new(13.0, 3.9, -33.6), Vec3::new(31.0, 3.9, -33.6), 0.18, 0.18, 12, METAL, None);
    s.body.rope(&[Vec3::new(31.0, 3.9, -33.6), Vec3::new(31.4, 3.9, -33.6), Vec3::new(31.4, 0.0, -33.6)], 0.18, METAL);
    // Вытяжные вентиляторы в южной стене.
    for x in [16.0f32, 22.0] {
        s.body.at(Transform::from_xyz(x, 2.4, r.hi.y - 0.02).with_rotation(Quat::from_rotation_x(-FRAC_PI_2)), |g| {
            g.lathe(Vec3::ZERO, &[(0.85, 0.0), (0.9, 0.05), (0.9, 0.25), (0.75, 0.3), (0.7, 0.05)], 28, |_| METAL_DARK);
            g.lathe(Vec3::Y * 0.12, &[(0.0, 0.0), (0.12, 0.0), (0.12, 0.1), (0.0, 0.12)], 12, |_| METAL);
        });
        for k in 0..5 {
            let a = k as f32 / 5.0 * TAU + 0.3;
            let c = Vec3::new(x, 2.4, r.hi.y - 0.14);
            s.body.beam_to(c, c + Vec3::new(a.cos(), a.sin(), 0.0) * 0.68, 0.18, 0.02, [0.30, 0.32, 0.33]);
        }
    }
    for x in [15.0f32, 24.0] {
        caged_bulb(s, Vec3::new(x, r.h - 0.05, -27.5), [0.70, 0.90, 1.0], 10_000.0, 12.0, false);
    }
}

// ---------- наполнение (просьба 2026-12-05: «очень пусто») ----------
// Мелочи по стенам и полу всех комнат и ходов: ящики, бочки, шкафчики, щитки,
// огнетушители, таблички, насосы, верстак, тележки. Проёмы дверей и проходы к
// терминалам свободны (тесты `fill_keeps_doors_free`, `whole_sector_is_reachable`).

const WOOD: Rgb = [0.50, 0.38, 0.24];
const RED: Rgb = [0.70, 0.12, 0.10];
const BLUE_DRUM: Rgb = [0.18, 0.32, 0.52];
const OLIVE: Rgb = [0.34, 0.38, 0.24];

/// Поворот предмета «лицом» от стены: запад (+x), восток (−x), север (+z), юг (−z).
const FACE_E: f32 = FRAC_PI_2;
const FACE_W: f32 = -FRAC_PI_2;
const FACE_S: f32 = 0.0;
const FACE_N: f32 = PI;

/// Ящик: низ по центру `c`, половины `half`; доски, тёмная обвязка по рёбрам.
fn crate_box(s: &mut Scene, c: Vec3, half: Vec3, col: Rgb) {
    s.body.rbox_ex(c + Vec3::Y * half.y, half, 0.02, move |p, _| {
        let e = half - p.abs();
        let rim = [e.x < 0.06, e.y < 0.06, e.z < 0.06].iter().filter(|b| **b).count() >= 2;
        if rim {
            shade(col, 0.62)
        } else if ((p.y + half.y) * 7.0).fract() < 0.1 {
            shade(col, 0.78)
        } else {
            col
        }
    }, 0.0, None);
    s.body.solid(c - Vec3::new(half.x, 0.0, half.z), c + Vec3::new(half.x, half.y * 2.0, half.z));
}

/// Бочка (200 л): низ в `c`, обручи.
fn drum(s: &mut Scene, c: Vec3, col: Rgb) {
    s.body.lathe(c, &[(0.0, 0.0), (0.28, 0.0), (0.3, 0.03), (0.3, 0.85), (0.28, 0.88), (0.0, 0.88)], 18, |_| col);
    for y in [0.29f32, 0.58] {
        s.body.lathe(c + Vec3::Y * y, &[(0.3, 0.0), (0.315, 0.015), (0.315, 0.035), (0.3, 0.05)], 18, |_| shade(col, 0.7));
    }
    s.body.lathe(c + Vec3::new(0.15, 0.88, 0.0), &[(0.0, 0.0), (0.04, 0.0), (0.04, 0.02), (0.0, 0.02)], 8, |_| METAL_DARK);
    s.body.solid(c - Vec3::new(0.3, 0.0, 0.3), c + Vec3::new(0.3, 0.88, 0.3));
}

/// Шкафчик-локер у стены (лицо на +z поворота): прорези вентиляции и ручка.
fn locker(s: &mut Scene, at: Vec3, yaw: f32, col: Rgb) {
    placed(s, at, yaw, |b, _| {
        b.rbox_ex(Vec3::Y * 0.95, Vec3::new(0.22, 0.95, 0.22), 0.02, move |p, _| {
            if p.z > 0.2 && ((0.55..0.72).contains(&p.y) || (-0.75..-0.6).contains(&p.y)) && (p.x * 18.0).fract().abs() < 0.45 {
                shade(col, 0.45)
            } else if p.z > 0.2 && p.x.abs() < 0.008 {
                shade(col, 0.6)
            } else {
                col
            }
        }, 0.0, None);
        b.tube(Vec3::new(0.15, 0.9, 0.235), Vec3::new(0.15, 1.1, 0.235), 0.012, 0.012, 5, METAL, None);
        b.solid(Vec3::new(-0.22, 0.0, -0.22), Vec3::new(0.22, 1.9, 0.22));
    });
}

/// Электрощиток на стене: `at` — середина на стене, кабель-канал до потолка `top`.
fn fuse_box(s: &mut Scene, at: Vec3, yaw: f32, top: f32) {
    let up = top - at.y;
    placed(s, at, yaw, |b, g| {
        b.rbox_ex(Vec3::Z * 0.07, Vec3::new(0.22, 0.3, 0.07), 0.02, |_, _| [0.52, 0.55, 0.54], 0.0, None);
        b.beam(Vec3::new(0.0, 0.2, 0.143), Vec3::new(0.12, 0.025, 0.003), HAZARD);
        b.beam(Vec3::new(0.0, -0.05, 0.143), Vec3::new(0.16, 0.003, 0.002), METAL_DARK);
        b.tube(Vec3::new(0.12, -0.05, 0.15), Vec3::new(0.12, -0.15, 0.15), 0.012, 0.012, 5, METAL_DARK, None);
        g.blob(Vec3::new(-0.14, -0.2, 0.145), Vec3::splat(0.018), [0.3, 1.0, 0.45], 0.0, 0);
        b.beam(Vec3::new(0.0, 0.3 + (up - 0.3) * 0.5, 0.05), Vec3::new(0.05, (up - 0.3) * 0.5, 0.04), [0.46, 0.48, 0.47]);
    });
}

/// Огнетушитель на кронштейне: `at` — точка на полу у стены.
fn extinguisher(s: &mut Scene, at: Vec3, yaw: f32) {
    placed(s, at, yaw, |b, _| {
        b.beam(Vec3::new(0.0, 0.95, 0.03), Vec3::new(0.07, 0.03, 0.03), METAL_DARK);
        b.lathe(Vec3::new(0.0, 0.42, 0.13), &[(0.0, 0.0), (0.08, 0.0), (0.09, 0.03), (0.09, 0.46), (0.06, 0.52), (0.025, 0.56), (0.0, 0.57)], 14, |k| if k == 3 { [0.85, 0.85, 0.80] } else { RED });
        b.tube(Vec3::new(0.0, 1.0, 0.13), Vec3::new(0.0, 1.06, 0.13), 0.02, 0.02, 6, METAL_DARK, None);
        b.rope(&[Vec3::new(0.02, 1.03, 0.15), Vec3::new(0.09, 0.95, 0.2), Vec3::new(0.11, 0.6, 0.2)], 0.014, CABLE);
        // Табличка над ним.
        b.beam(Vec3::new(0.0, 1.35, 0.008), Vec3::new(0.12, 0.12, 0.006), RED);
        b.beam(Vec3::new(0.0, 1.35, 0.016), Vec3::new(0.05, 0.08, 0.003), [0.92, 0.92, 0.88]);
    });
}

/// Табличка на стене: плашка цвета `col` со стрелкой (`arrow` — куда, ±1 по x поворота).
fn sign(s: &mut Scene, at: Vec3, yaw: f32, col: Rgb, arrow: f32) {
    placed(s, at, yaw, |b, _| {
        b.rbox_ex(Vec3::Z * 0.012, Vec3::new(0.38, 0.11, 0.012), 0.01, |_, _| col, 0.0, None);
        let w: Rgb = [0.92, 0.93, 0.88];
        b.beam(Vec3::new(-0.08 * arrow, 0.0, 0.026), Vec3::new(0.16, 0.018, 0.003), w);
        for k in [-1.0f32, 1.0] {
            b.beam_to(Vec3::new(0.1 * arrow, 0.0, 0.027), Vec3::new(0.02 * arrow, 0.06 * k, 0.027), 0.035, 0.006, w);
        }
        b.beam(Vec3::new(0.26 * -arrow, 0.0, 0.026), Vec3::new(0.05, 0.05, 0.003), w);
    });
}

/// Доска объявлений с листками.
fn notice_board(s: &mut Scene, at: Vec3, yaw: f32, d: &mut Dice) {
    let sheets: Vec<(Vec3, Vec3, Rgb)> = (0..6)
        .map(|k| {
            let x = -0.42 + (k % 3) as f32 * 0.42 + (d.next() - 0.5) * 0.08;
            let y = 0.12 - (k / 3) as f32 * 0.26 + (d.next() - 0.5) * 0.06;
            (Vec3::new(x, y, 0.03), Vec3::new(0.11 + d.next() * 0.04, 0.1, 0.003), mix([0.90, 0.88, 0.80], [0.85, 0.80, 0.55], d.next()))
        })
        .collect();
    placed(s, at, yaw, |b, _| {
        b.rbox_ex(Vec3::Z * 0.015, Vec3::new(0.65, 0.33, 0.015), 0.012, |p, _| if p.x.abs() > 0.61 || p.y.abs() > 0.29 { WOOD } else { [0.55, 0.42, 0.30] }, 0.0, None);
        for (c, h, col) in sheets {
            b.beam(c, h, col);
            b.blob(c + Vec3::new(0.0, h.y - 0.02, 0.004), Vec3::splat(0.012), RED, 0.0, 0);
        }
    });
}

/// Поддон с ящиками: центр низа `c`.
fn pallet(s: &mut Scene, c: Vec3, d: &mut Dice) {
    for z in [-0.4f32, 0.0, 0.4] {
        s.body.beam(c + Vec3::new(0.0, 0.05, z), Vec3::new(0.6, 0.05, 0.05), shade(WOOD, 0.85));
    }
    for k in 0..5 {
        s.body.beam(c + Vec3::new(-0.5 + k as f32 * 0.25, 0.125, 0.0), Vec3::new(0.08, 0.025, 0.5), WOOD);
    }
    s.body.solid(c - Vec3::new(0.6, 0.0, 0.5), c + Vec3::new(0.6, 0.15, 0.5));
    let base = c + Vec3::Y * 0.15;
    let (w1, w2) = (0.26 + d.next() * 0.04, 0.26 + d.next() * 0.04);
    crate_box(s, base + Vec3::new(-0.3, 0.0, 0.0), Vec3::new(w1, 0.25, 0.45), WOOD);
    crate_box(s, base + Vec3::new(0.3, 0.0, 0.05), Vec3::new(w2, 0.22, 0.4), mix(WOOD, BEIGE, 0.3));
    if d.next() > 0.3 {
        crate_box(s, base + Vec3::new(-0.25, 0.5, 0.02), Vec3::new(0.22, 0.18, 0.3), mix(WOOD, BEIGE, 0.5));
    }
}

/// Верстак у стены (лицо на +z поворота): столешница, полка, тиски, щит с инструментом.
fn workbench(s: &mut Scene, at: Vec3, yaw: f32) {
    placed(s, at, yaw, |b, _| {
        b.rbox_ex(Vec3::new(0.0, 0.9, 0.35), Vec3::new(1.0, 0.04, 0.35), 0.02, |_, _| WOOD, 0.0, None);
        b.rbox_ex(Vec3::new(0.0, 0.25, 0.35), Vec3::new(0.95, 0.02, 0.3), 0.01, |_, _| METAL, 0.0, None);
        for (x, z) in [(-0.94f32, 0.06f32), (0.94, 0.06), (-0.94, 0.64), (0.94, 0.64)] {
            b.beam(Vec3::new(x, 0.43, z), Vec3::new(0.03, 0.43, 0.03), METAL_DARK);
        }
        b.rbox_ex(Vec3::new(0.7, 1.0, 0.6), Vec3::new(0.09, 0.06, 0.07), 0.015, |_, _| [0.24, 0.36, 0.48], 0.0, None);
        b.tube(Vec3::new(0.7, 1.0, 0.68), Vec3::new(0.7, 1.0, 0.82), 0.012, 0.012, 5, METAL, None);
        b.rbox_ex(Vec3::new(-0.4, 0.99, 0.3), Vec3::new(0.2, 0.05, 0.1), 0.02, |_, _| RED, 0.0, None);
        b.rbox_ex(Vec3::new(0.0, 1.6, 0.02), Vec3::new(0.9, 0.45, 0.02), 0.01, |p, _| if (p.x * 12.0).fract().abs() < 0.15 && (p.y * 12.0).fract().abs() < 0.15 { [0.35, 0.33, 0.28] } else { [0.62, 0.56, 0.44] }, 0.0, None);
        for (k, (x, len)) in [(-0.6f32, 0.3f32), (-0.35, 0.22), (-0.1, 0.35), (0.2, 0.26), (0.5, 0.3)].into_iter().enumerate() {
            let c = if k % 2 == 0 { METAL_DARK } else { RED };
            b.tube(Vec3::new(x, 1.75, 0.05), Vec3::new(x, 1.75 - len, 0.05), 0.018, 0.018, 6, c, None);
        }
        b.solid(Vec3::new(-1.0, 0.0, 0.0), Vec3::new(1.0, 0.95, 0.7));
    });
}

/// Насос у бака (лицо на +z поворота): мотор, улитка, труба вверх и назад в бак на `back` м.
fn pump(s: &mut Scene, at: Vec3, yaw: f32, back: f32) {
    placed(s, at, yaw, |b, g| {
        b.rbox_ex(Vec3::Y * 0.08, Vec3::new(0.55, 0.08, 0.35), 0.03, |_, _| METAL_DARK, 0.0, None);
        b.at(Transform::from_xyz(-0.45, 0.42, 0.0).with_rotation(Quat::from_rotation_z(-FRAC_PI_2)), |m| {
            m.lathe(Vec3::ZERO, &[(0.0, 0.0), (0.2, 0.0), (0.22, 0.04), (0.22, 0.55), (0.2, 0.6), (0.0, 0.6)], 18, |_| [0.24, 0.42, 0.36]);
            for t in [0.15f32, 0.3, 0.45] {
                m.lathe(Vec3::Y * t, &[(0.22, 0.0), (0.24, 0.01), (0.24, 0.03), (0.22, 0.04)], 18, |_| METAL);
            }
        });
        b.blob(Vec3::new(0.32, 0.42, 0.0), Vec3::new(0.2, 0.26, 0.24), METAL, 0.0, 0);
        b.tube(Vec3::new(0.32, 0.55, 0.0), Vec3::new(0.32, 2.2, 0.0), 0.08, 0.08, 10, METAL, None);
        b.blob(Vec3::new(0.32, 2.2, 0.0), Vec3::splat(0.082), METAL, 0.0, 0);
        b.tube(Vec3::new(0.32, 2.2, 0.0), Vec3::new(0.32, 2.2, -back), 0.08, 0.08, 10, METAL, None);
        // Вентиль на стояке.
        b.at(Transform::from_xyz(0.32, 1.4, 0.1).with_rotation(Quat::from_rotation_x(FRAC_PI_2)), |m| {
            m.lathe(Vec3::ZERO, &[(0.13, 0.0), (0.15, 0.015), (0.15, 0.03), (0.13, 0.045)], 16, |_| RED);
        });
        b.tube(Vec3::new(0.32, 1.4, 0.0), Vec3::new(0.32, 1.4, 0.12), 0.02, 0.02, 6, METAL_DARK, None);
        g.blob(Vec3::new(-0.2, 0.68, 0.18), Vec3::splat(0.02), [0.3, 1.0, 0.45], 0.0, 0);
        b.solid(Vec3::new(-0.55, 0.0, -0.35), Vec3::new(0.55, 0.9, 0.35));
    });
}

/// Катушка кабеля на ребре: низ в `c`, ось вдоль x.
fn cable_reel(s: &mut Scene, c: Vec3) {
    s.body.at(Transform::from_translation(c + Vec3::new(-0.3, 0.5, 0.0)).with_rotation(Quat::from_rotation_z(-FRAC_PI_2)), |m| {
        m.lathe(Vec3::ZERO, &[(0.0, 0.0), (0.5, 0.0), (0.5, 0.05), (0.32, 0.05), (0.32, 0.55), (0.5, 0.55), (0.5, 0.6), (0.0, 0.6)], 22, |k| if k == 3 || k == 4 { CABLE } else { WOOD });
    });
    s.body.solid(c - Vec3::new(0.3, 0.0, 0.5), c + Vec3::new(0.3, 1.0, 0.5));
}

/// Тележка с бумагами или приборами (лицо на +z поворота).
fn cart(s: &mut Scene, at: Vec3, yaw: f32, top: Rgb) {
    placed(s, at, yaw, |b, _| {
        for y in [0.25f32, 0.8] {
            b.rbox_ex(Vec3::Y * y, Vec3::new(0.45, 0.02, 0.3), 0.01, |_, _| METAL, 0.0, None);
        }
        for (x, z) in [(-0.42f32, -0.27f32), (0.42, -0.27), (-0.42, 0.27), (0.42, 0.27)] {
            b.tube(Vec3::new(x, 0.08, z), Vec3::new(x, 0.82, z), 0.015, 0.015, 5, METAL_DARK, None);
            b.blob(Vec3::new(x, 0.05, z), Vec3::new(0.05, 0.05, 0.02), CABLE, 0.0, 0);
        }
        b.rope(&[Vec3::new(0.42, 0.82, -0.27), Vec3::new(0.55, 1.0, -0.27), Vec3::new(0.55, 1.0, 0.27), Vec3::new(0.42, 0.82, 0.27)], 0.015, METAL_DARK);
        b.rbox_ex(Vec3::new(-0.1, 0.9, 0.0), Vec3::new(0.25, 0.08, 0.2), 0.02, |_, _| top, 0.0, None);
        b.rbox_ex(Vec3::new(0.0, 0.36, 0.0), Vec3::new(0.3, 0.09, 0.22), 0.02, |_, _| mix(BEIGE, WOOD, 0.4), 0.0, None);
        b.solid(Vec3::new(-0.45, 0.0, -0.3), Vec3::new(0.55, 1.0, 0.3));
    });
}

/// Газовые баллоны у стены в ряд вдоль `along` от `c`, с цепью.
fn cylinders(s: &mut Scene, c: Vec3, along: Vec3, n: usize, col: Rgb) {
    for k in 0..n {
        let p = c + along * (k as f32 * 0.3);
        s.body.lathe(p, &[(0.0, 0.0), (0.12, 0.0), (0.13, 0.03), (0.13, 1.2), (0.09, 1.32), (0.04, 1.36), (0.0, 1.37)], 14, |k| if k >= 4 { [0.85, 0.85, 0.80] } else { col });
        s.body.tube(p + Vec3::Y * 1.37, p + Vec3::Y * 1.47, 0.03, 0.03, 6, METAL_DARK, None);
    }
    let end = c + along * ((n - 1) as f32 * 0.3);
    s.body.solid(c.min(end) - Vec3::new(0.14, 0.0, 0.14), c.max(end) + Vec3::new(0.14, 1.4, 0.14));
    // Цепь поперёк баллонов со стороны комнаты (`side` — от стены).
    let side = Vec3::new(along.z, 0.0, -along.x);
    let a = c + Vec3::Y - along * 0.2 + side * 0.14;
    let b = end + Vec3::Y + along * 0.2 + side * 0.14;
    s.body.rope(&[a, (a + b) * 0.5 + side * 0.06 - Vec3::Y * 0.05, b], 0.012, METAL);
}

/// Всё наполнение. Координаты — по планировке (`layout::ROOMS`), север к −z.
fn fill(s: &mut Scene, d: &mut Dice) {
    // Лифтовая (−3..3, 26..32): шкафчики, щиток, огнетушитель, доска, ящики у клети.
    let lob = ROOMS[layout::LOBBY];
    for z in [26.55f32, 27.03] {
        locker(s, Vec3::new(-2.76, 0.0, z), FACE_E, [0.32, 0.42, 0.40]);
    }
    fuse_box(s, Vec3::new(-2.3, 1.5, lob.lo.y), FACE_S, lob.h);
    extinguisher(s, Vec3::new(2.35, 0.0, lob.lo.y), FACE_S);
    notice_board(s, Vec3::new(lob.lo.x, 1.55, 30.4), FACE_E, d);
    crate_box(s, Vec3::new(-2.45, 0.0, 31.4), Vec3::new(0.4, 0.3, 0.38), WOOD);
    crate_box(s, Vec3::new(-2.5, 0.6, 31.42), Vec3::new(0.28, 0.2, 0.28), mix(WOOD, BEIGE, 0.4));
    drum(s, Vec3::new(2.45, 0.0, 30.35), OLIVE);

    // Ходы: щитки, огнетушители, таблички и ящики по стене без труб.
    let sc = ROOMS[1];
    fuse_box(s, Vec3::new(sc.lo.x, 1.5, 19.0), FACE_E, sc.h);
    extinguisher(s, Vec3::new(sc.lo.x, 0.0, 23.4), FACE_E);
    sign(s, Vec3::new(sc.lo.x, 1.95, 21.0), FACE_E, TEAL, 1.0);
    crate_box(s, Vec3::new(-1.13, 0.0, 17.3), Vec3::new(0.3, 0.28, 0.36), WOOD);
    let wc = ROOMS[3];
    crate_box(s, Vec3::new(-20.6, 0.0, wc.hi.y - 0.36), Vec3::new(0.42, 0.3, 0.32), WOOD);
    crate_box(s, Vec3::new(-20.55, 0.6, wc.hi.y - 0.36), Vec3::new(0.3, 0.2, 0.28), mix(WOOD, BEIGE, 0.4));
    drum(s, Vec3::new(-19.5, 0.0, wc.hi.y - 0.34), BLUE_DRUM);
    fuse_box(s, Vec3::new(-17.0, 1.5, wc.hi.y), FACE_N, wc.h);
    sign(s, Vec3::new(-22.0, 1.95, wc.hi.y), FACE_N, TEAL, 1.0);
    let ec = ROOMS[5];
    crate_box(s, Vec3::new(19.0, 0.0, ec.lo.y + 0.34), Vec3::new(0.45, 0.32, 0.32), WOOD);
    crate_box(s, Vec3::new(19.95, 0.0, ec.lo.y + 0.3), Vec3::new(0.3, 0.25, 0.28), mix(WOOD, BEIGE, 0.4));
    extinguisher(s, Vec3::new(16.5, 0.0, ec.lo.y), FACE_S);
    sign(s, Vec3::new(22.5, 1.95, ec.lo.y), FACE_S, HAZARD, 1.0);
    let eb = ROOMS[6];
    fuse_box(s, Vec3::new(eb.lo.x, 1.5, 1.0), FACE_E, eb.h);
    let ns = ROOMS[8];
    extinguisher(s, Vec3::new(ns.hi.x, 0.0, -19.0), FACE_W);
    sign(s, Vec3::new(ns.hi.x, 1.95, -16.5), FACE_W, TEAL, -1.0);
    let ap = ROOMS[10];
    fuse_box(s, Vec3::new(7.0, 1.4, ap.hi.y), FACE_N, ap.h);

    // Главный зал: поддоны в южных углах.
    let hall = ROOMS[layout::HALL];
    pallet(s, Vec3::new(-11.4, 0.0, hall.hi.y - 1.0), d);
    pallet(s, Vec3::new(11.4, 0.0, hall.hi.y - 1.0), d);

    // Серверная (−36..−24, −9..9): шкафы ИБП в восточных углах, ящики запчастей у западной
    // стены, тележка с прибором, катушка кабеля в проходе.
    for z in [-8.45f32, -7.85, 7.85, 8.45] {
        s.body.rbox_ex(Vec3::new(-24.45, 0.8, z), Vec3::new(0.38, 0.8, 0.28), 0.03, |p, _| if p.y > 0.55 && p.x < -0.36 { [0.2, 0.22, 0.24] } else { [0.62, 0.64, 0.62] }, 0.0, None);
        s.glow.beam(Vec3::new(-24.84, 1.45, z), Vec3::new(0.004, 0.03, 0.12), [0.3, 1.0, 0.45]);
        s.body.solid(Vec3::new(-24.83, 0.0, z - 0.28), Vec3::new(-24.0, 1.6, z + 0.28));
    }
    crate_box(s, Vec3::new(-35.4, 0.0, 8.35), Vec3::new(0.45, 0.3, 0.4), OLIVE);
    crate_box(s, Vec3::new(-35.4, 0.6, 8.3), Vec3::new(0.35, 0.22, 0.3), OLIVE);
    crate_box(s, Vec3::new(-35.45, 0.0, -8.4), Vec3::new(0.4, 0.28, 0.4), OLIVE);
    cart(s, Vec3::new(-34.9, 0.0, 4.6), FACE_E, [0.22, 0.24, 0.26]);
    cable_reel(s, Vec3::new(-28.0, 0.0, 1.9));
    extinguisher(s, Vec3::new(-24.0, 0.0, 4.4), FACE_W);

    // Генераторная (22..40, −16..−2): бочки топлива, баллоны, верстак, поддон.
    for (x, z) in [(24.0f32, -15.3f32), (24.65, -15.3), (24.33, -14.72)] {
        drum(s, Vec3::new(x, 0.0, z), [0.62, 0.40, 0.14]);
    }
    cylinders(s, Vec3::new(39.7, 0.0, -2.6), Vec3::NEG_Z, 5, [0.20, 0.40, 0.30]);
    workbench(s, Vec3::new(35.5, 0.0, -2.0), FACE_N);
    pallet(s, Vec3::new(26.8, 0.0, -12.4), d);
    extinguisher(s, Vec3::new(33.4, 0.0, -16.0), FACE_S);
    sign(s, Vec3::new(30.0, 2.9, -16.0), FACE_S, HAZARD, -1.0);

    // Охлаждение (12..32, −36..−22): насосы перед баками, бочки хладагента, ящики.
    for x in [17.5f32, 25.5] {
        pump(s, Vec3::new(x, 0.0, -31.2), FACE_S, 1.3);
    }
    for (x, z) in [(12.95f32, -22.6f32), (13.62, -22.6), (13.28, -23.18)] {
        drum(s, Vec3::new(x, 0.0, z), BLUE_DRUM);
    }
    crate_box(s, Vec3::new(31.4, 0.0, -25.2), Vec3::new(0.4, 0.3, 0.45), WOOD);
    crate_box(s, Vec3::new(31.45, 0.6, -25.25), Vec3::new(0.3, 0.2, 0.3), mix(WOOD, BEIGE, 0.4));
    fuse_box(s, Vec3::new(32.0, 1.5, -28.0), FACE_W, ROOMS[11].h);
    notice_board(s, Vec3::new(20.0, 1.6, -22.0), FACE_N, d);

    // Архив (−14..2, −36..−24): картотеки у стен, коробки на полу, тележка.
    for z in [-33.4f32, -32.85] {
        locker(s, Vec3::new(-13.76, 0.0, z), FACE_E, [0.50, 0.50, 0.44]);
    }
    for z in [-33.2f32, -32.65, -27.4] {
        locker(s, Vec3::new(1.76, 0.0, z), FACE_W, [0.50, 0.50, 0.44]);
    }
    crate_box(s, Vec3::new(-6.5, 0.0, -28.6), Vec3::new(0.3, 0.2, 0.22), BEIGE);
    crate_box(s, Vec3::new(-6.45, 0.4, -28.62), Vec3::new(0.26, 0.17, 0.2), mix(BEIGE, WOOD, 0.3));
    crate_box(s, Vec3::new(-5.8, 0.0, -28.4), Vec3::new(0.22, 0.17, 0.3), mix(BEIGE, WOOD, 0.5));
    cart(s, Vec3::new(-9.0, 0.0, -30.6), FACE_S, BEIGE);
}

// ---------- ходы ----------

/// Трубы вдоль стены хода `i` (на стороне `side` — +1 или −1 поперёк) с хомутами;
/// на концах уходят в потолок. `turn_end` — дальний конец не поднимается, а доходит до угла
/// поворота (к стене соседнего хода, там продолжается его трубами): так на изгибе тоннеля
/// трубы идут сплошь, а не обрываются (просьба 2026-12-05).
fn pipes(s: &mut Scene, i: usize, side: f32, turn_end: Option<f32>) {
    let r = ROOMS[i];
    let size = r.hi - r.lo;
    let long_x = size.x > size.y;
    let h = r.h;
    for (k, (y, rad, col)) in [(h - 0.62, 0.07f32, METAL), (h - 0.42, 0.05, ENAMEL), (h - 0.25, 0.09, [0.48, 0.36, 0.26])].into_iter().enumerate() {
        let off = 0.16 + k as f32 * 0.05 + rad;
        let (a, b) = if long_x {
            let z = if side > 0.0 { r.hi.y - off } else { r.lo.y + off };
            let end = turn_end.map_or(r.hi.x - 0.12, |w| w - off);
            (Vec3::new(r.lo.x + 0.12, y, z), Vec3::new(end, y, z))
        } else {
            let x = if side > 0.0 { r.hi.x - off } else { r.lo.x + off };
            let end = turn_end.map_or(r.hi.y - 0.12, |w| w - off);
            (Vec3::new(x, y, r.lo.y + 0.12), Vec3::new(x, y, end))
        };
        s.body.tube(a, b, rad, rad, 10, col, None);
        let risers: &[Vec3] = if turn_end.is_some() { &[a] } else { &[a, b] };
        for p in risers {
            s.body.tube(*p, p.with_y(h), rad, rad, 10, col, None);
        }
        // Колена: шар на каждом изломе, без щели на внешней стороне угла.
        for p in [a, b] {
            s.body.blob(p, Vec3::splat(rad * 1.02), col, 0.0, 0);
        }
        // Хомуты через 1,5 м.
        let len = a.distance(b);
        let dir = (b - a) / len;
        let mut t = 0.75;
        while t < len {
            let p = a + dir * t;
            s.body.tube(p - dir * 0.03, p + dir * 0.03, rad + 0.02, rad + 0.02, 10, METAL_DARK, None);
            t += 1.5;
        }
    }
}

fn corridors(s: &mut Scene) {
    // (номер хода, сторона труб, лампа: точка на потолке, мигает)
    let list: [(usize, f32, Vec2, bool); 7] = [
        (1, 1.0, Vec2::new(0.0, 21.0), false),
        (3, -1.0, Vec2::new(-19.0, 0.0), false),
        (5, 1.0, Vec2::new(20.0, 5.5), true),
        (6, 1.0, Vec2::new(27.5, 2.5), false),
        (8, -1.0, Vec2::new(-10.75, -19.0), false),
        (10, -1.0, Vec2::new(7.0, -30.0), true),
        (12, 1.0, Vec2::new(30.0, -19.0), false),
    ];
    for (i, side, l, flick) in list {
        // Ход 5 и поворот 6 — один изгиб: трубы сходятся в углу (x = 29, z = 7).
        let turn = match i {
            5 => Some(ROOMS[6].hi.x),
            6 => Some(ROOMS[5].hi.y),
            _ => None,
        };
        pipes(s, i, side, turn);
        let h = ROOMS[i].h;
        caged_bulb(s, Vec3::new(l.x, h - 0.03, l.y), WARM, 6_000.0, 9.0, flick);
    }
}

// ---------- катакомбы ----------

fn catacombs(s: &mut Scene, d: &mut Dice) {
    for (i, r) in ROOMS.iter().enumerate() {
        if r.style != Style::Catacomb {
            continue;
        }
        let size = r.hi - r.lo;
        let along_z = size.x <= size.y;
        let (len, wid) = if along_z { (size.y, size.x) } else { (size.x, size.y) };
        // Каменные рёбра свода через 1,8 м.
        let mut t = 0.9;
        while t < len - 0.3 {
            let pts: Vec<Vec3> = (0..=14)
                .map(|k| {
                    let v = 0.02 + 0.96 * k as f32 / 14.0;
                    let l = if along_z { Vec2::new(r.lo.x + wid * v, r.lo.y + t) } else { Vec2::new(r.lo.x + t, r.lo.y + wid * v) };
                    Vec3::new(l.x, layout::ceil_at(i, l) - 0.06, l.y)
                })
                .collect();
            let mut full = vec![pts[0].with_y(0.0)];
            full.extend(pts.iter().copied());
            full.push(pts[14].with_y(0.0));
            s.body.rope(&full, 0.09, shade(ROCK, 0.85));
            t += 1.8;
        }
        // Обломки у стен.
        let n = (len / 2.5) as usize;
        for _ in 0..n {
            let v = if d.next() < 0.5 { 0.08 } else { 0.92 };
            let u = 0.1 + d.next() * 0.8;
            let l = if along_z { Vec2::new(r.lo.x + wid * v, r.lo.y + len * u) } else { Vec2::new(r.lo.x + len * u, r.lo.y + wid * v) };
            let rr = 0.1 + d.next() * 0.14;
            s.body.blob(Vec3::new(l.x, rr * 0.4, l.y), Vec3::new(rr * 1.3, rr, rr), mix(STONE, ROCK, d.next()), 0.25, (d.next() * 100.0) as u32);
        }
        // Старый кабель по своду.
        let a = if along_z { Vec3::new(r.lo.x + wid * 0.3, 0.0, r.lo.y + 0.2) } else { Vec3::new(r.lo.x + 0.2, 0.0, r.lo.y + wid * 0.3) };
        let b = if along_z { Vec3::new(r.lo.x + wid * 0.3, 0.0, r.hi.y - 0.2) } else { Vec3::new(r.hi.x - 0.2, 0.0, r.lo.y + wid * 0.3) };
        let ya = layout::ceil_at(i, a.xz()) - 0.15;
        sag(&mut s.body, a.with_y(ya), b.with_y(ya), 0.12 * len / 4.0, 0.025, CABLE);
    }
    // Склеп: мёртвые стойки у стен, опрокинутый стул.
    let mut dead = Dice::new(7);
    for z in [-41.0f32, -40.3] {
        rack(s, Vec3::new(-23.55, 0.0, z), FRAC_PI_2, &mut dead, false);
    }
    rack(s, Vec3::new(-18.45, 0.0, -40.6), -FRAC_PI_2, &mut dead, false);
    let chair = Vec3::new(-19.8, 0.22, -38.6);
    s.body.at(Transform::from_translation(chair).with_rotation(Quat::from_rotation_z(1.45) * Quat::from_rotation_y(0.8)), |g| {
        g.rbox_ex(Vec3::Y * 0.47, Vec3::new(0.22, 0.04, 0.22), 0.035, |_, _| [0.20, 0.30, 0.30], 0.0, None);
        g.rbox_ex(Vec3::new(0.0, 0.78, 0.2), Vec3::new(0.22, 0.26, 0.035), 0.03, |_, _| [0.20, 0.30, 0.30], 0.0, None);
        g.tube(Vec3::ZERO, Vec3::Y * 0.45, 0.03, 0.03, 6, METAL_DARK, None);
    });
    // Лампочки на проводе: тёплые, тусклые, одна мигает.
    for (p, flick) in [(Vec3::new(-21.5, 2.4, -30.0), false), (Vec3::new(-30.0, 2.4, -20.0), true), (Vec3::new(-21.0, 2.9, -40.5), false), (Vec3::new(-30.0, 2.4, -12.0), false)] {
        s.body.tube(p, p + Vec3::Y * 0.4, 0.01, 0.01, 4, CABLE, None);
        s.glow.blob(p, Vec3::new(0.05, 0.07, 0.05), WARM, 0.0, 0);
        lamp(s, p - Vec3::Y * 0.2, WARM, 3_000.0, 7.0, flick);
    }
}

// ---------- терминалы ----------

/// Корпус терминала по виду; возвращает экран (в осях сектора).
fn terminal(s: &mut Scene, i: usize, t: &layout::TermSpot) -> Screen {
    let (center, half) = match t.look {
        Look::Wall => {
            placed(s, t.at, t.yaw, |b, _| {
                b.rbox_ex(Vec3::new(0.0, 1.5, -0.02), Vec3::new(0.52, 0.4, 0.06), 0.04, |_, _| METAL_DARK, 0.0, None);
                b.rbox_ex(Vec3::new(0.0, 1.0, 0.14), Vec3::new(0.38, 0.03, 0.15), 0.02, |_, _| METAL, 0.0, None);
                b.rbox_ex(Vec3::new(0.0, 1.04, 0.16), Vec3::new(0.26, 0.012, 0.08), 0.008, |_, _| [0.70, 0.68, 0.60], 0.0, None);
                b.tube(Vec3::new(0.3, 1.0, 0.04), Vec3::new(0.3, 0.0, 0.04), 0.03, 0.03, 6, CABLE, None);
                b.solid(Vec3::new(-0.5, 0.9, -0.1), Vec3::new(0.5, 1.06, 0.3));
            });
            (Vec3::new(0.0, 1.5, 0.045), Vec2::new(0.42, 0.3))
        }
        Look::Console => {
            placed(s, t.at, t.yaw, |b, g| {
                b.rbox_ex(Vec3::new(0.0, 0.45, 0.0), Vec3::new(1.4, 0.45, 0.55), 0.08, |p, _| if (p.y - 0.25).abs() < 0.04 { STRIPE } else { [0.36, 0.40, 0.38] }, 0.0, None);
                b.at(Transform::from_xyz(0.0, 0.97, 0.12).with_rotation(Quat::from_rotation_x(0.45)), |b| {
                    b.rbox_ex(Vec3::ZERO, Vec3::new(1.38, 0.04, 0.42), 0.03, |_, _| [0.46, 0.48, 0.47], 0.0, None);
                });
                g.at(Transform::from_xyz(0.0, 0.97, 0.12).with_rotation(Quat::from_rotation_x(0.45)), |g| {
                    for k in 0..24 {
                        let c = [[0.3, 1.0, 0.45], [1.0, 0.65, 0.15], [0.35, 0.75, 1.0]][k % 3];
                        g.beam(Vec3::new(-1.2 + (k % 12) as f32 * 0.2, 0.045, -0.2 + (k / 12) as f32 * 0.22), Vec3::new(0.035, 0.005, 0.035), shade(c, 0.8));
                    }
                });
                b.rbox_ex(Vec3::new(0.0, 1.62, -0.38), Vec3::new(0.95, 0.46, 0.1), 0.06, |_, _| METAL_DARK, 0.0, None);
                b.tube(Vec3::new(0.0, 1.0, -0.38), Vec3::new(0.0, 1.2, -0.38), 0.08, 0.08, 10, METAL_DARK, None);
                b.solid(Vec3::new(-1.4, 0.0, -0.55), Vec3::new(1.4, 1.1, 0.55));
                b.solid(Vec3::new(-0.95, 1.1, -0.5), Vec3::new(0.95, 2.1, -0.26));
            });
            (Vec3::new(0.0, 1.62, -0.27), Vec2::new(0.85, 0.38))
        }
        Look::Desk => {
            desk(s, t.at, t.yaw, None, 0.0);
            (Vec3::new(0.0, 1.075, 0.126), Vec2::new(0.19, 0.145))
        }
        Look::Cabinet => {
            placed(s, t.at, t.yaw, |b, _| {
                b.rbox_ex(Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.6, 1.0, 0.35), 0.06, |p, _| if p.y < 0.3 && ((p.x + p.y) * 4.0).fract() < 0.5 { HAZARD } else { [0.40, 0.44, 0.40] }, 0.0, None);
                b.rbox_ex(Vec3::new(0.0, 0.95, 0.4), Vec3::new(0.55, 0.03, 0.12), 0.02, |_, _| METAL, 0.0, None);
                for k in 0..4 {
                    b.tube(Vec3::new(-0.4 + k as f32 * 0.27, 0.98, 0.42), Vec3::new(-0.4 + k as f32 * 0.27, 1.08, 0.45), 0.02, 0.012, 6, [0.8, 0.2, 0.12], None);
                }
                b.solid(Vec3::new(-0.6, 0.0, -0.35), Vec3::new(0.6, 2.0, 0.52));
            });
            (Vec3::new(0.0, 1.45, 0.355), Vec2::new(0.42, 0.3))
        }
    };
    let rot = Quat::from_rotation_y(t.yaw);
    // Свет экрана на окружение.
    let c = super::terminal::INFO[i].screen;
    lamp(s, t.at + rot * (center + Vec3::Z * 0.6), c, 1_500.0, 4.0, false);
    Screen { center: t.at + rot * center, rot, half }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// В проёмах нет стен: ни один треугольник стены не стоит в середине проёма ниже его верха.
    #[test]
    fn doorways_are_open() {
        let s = build();
        for d in layout::doorways() {
            let c = (d.a + d.b) * 0.5;
            let p = Vec3::new(c.x, 1.2, c.y);
            let hit = s.body.triangles().iter().any(|(t, _)| {
                let (lo, hi) = (t[0].min(t[1]).min(t[2]), t[0].max(t[1]).max(t[2]));
                lo.y < p.y && hi.y > p.y && (hi.x - lo.x < 0.01 || hi.z - lo.z < 0.01) && lo.x <= p.x + 0.01 && hi.x >= p.x - 0.01 && lo.z <= p.z + 0.01 && hi.z >= p.z - 0.01 && (hi - lo).length() > 0.2
            });
            assert!(!hit, "стена в проёме {d:?}");
        }
    }

    /// Наполнение не стоит там, где поворачиваются створки дверей.
    #[test]
    fn fill_keeps_doors_free() {
        let mut s = Scene::default();
        fill(&mut s, &mut Dice::new(1));
        for d in layout::doorways() {
            // Как в `doors::sync`: широкий проём — две створки от краёв, узкий — одна.
            let width = d.a.distance(d.b);
            let dir = (d.b - d.a) / width;
            let leaves = if width > 1.7 { vec![(d.a, dir, width * 0.5), (d.b, -dir, width * 0.5)] } else { vec![(d.a, dir, width)] };
            for (hinge, dir, w) in leaves {
                for k in 0..=20 {
                    let ang = 1.75 * k as f32 / 20.0;
                    let r = dir * ang.cos() + d.swing * ang.sin();
                    for t in 0..=10 {
                        let p = hinge + r * w * t as f32 / 10.0;
                        for (lo, hi) in &s.body.solids {
                            let inside = p.x > lo.x - 0.05 && p.x < hi.x + 0.05 && p.y > lo.z - 0.05 && p.y < hi.z + 0.05;
                            assert!(!inside, "вещь {lo} {hi} мешает двери {d:?}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn scene_builds_without_nan() {
        let s = build();
        assert!(!s.body.is_empty() && !s.glow.is_empty());
        for (tri, _) in s.body.triangles().iter().chain(s.glow.triangles().iter()) {
            assert!(tri.iter().all(|p| p.is_finite()), "NaN в вершинах");
        }
        assert_eq!(s.screens.len(), TERMINALS.len());
    }

    /// Пройти можно везде: от точки прибытия по клеткам 0,25 м (тело 0,35 м, коробки
    /// мебели мешают) — до каждой комнаты и к каждому терминалу.
    #[test]
    fn whole_sector_is_reachable() {
        let s = build();
        let r = 0.35;
        let blocked = |p: Vec2| s.body.solids.iter().any(|(lo, hi)| hi.y > 0.55 && lo.y < 1.8 && p.x > lo.x - r && p.x < hi.x + r && p.y > lo.z - r && p.y < hi.z + r);
        let (lo, hi) = layout::bounds();
        let step = 0.25;
        let nx = ((hi.x - lo.x) / step) as i32 + 1;
        let nz = ((hi.y - lo.y) / step) as i32 + 1;
        let cell = |p: Vec2| (((p.x - lo.x) / step).round() as i32, ((p.y - lo.y) / step).round() as i32);
        let pos = |c: (i32, i32)| Vec2::new(lo.x + c.0 as f32 * step, lo.y + c.1 as f32 * step);
        let ok = |c: (i32, i32)| c.0 >= 0 && c.1 >= 0 && c.0 < nx && c.1 < nz && layout::walkable(pos(c), r) && !blocked(pos(c));
        let start = cell(layout::ARRIVE.xz());
        assert!(ok(start), "точка прибытия занята");
        let mut seen = std::collections::HashSet::new();
        let mut q = std::collections::VecDeque::from([start]);
        seen.insert(start);
        while let Some(c) = q.pop_front() {
            for d in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let n = (c.0 + d.0, c.1 + d.1);
                if !seen.contains(&n) && ok(n) {
                    seen.insert(n);
                    q.push_back(n);
                }
            }
        }
        for (i, room) in ROOMS.iter().enumerate() {
            let any = seen.iter().any(|c| layout::room_at(pos(*c)) == Some(i));
            assert!(any, "в {} не пройти", room.name);
        }
        for t in &TERMINALS {
            let sp = layout::stand_point(t);
            let near = seen.iter().any(|c| pos(*c).distance(sp) < 0.6);
            assert!(near, "к терминалу у {:?} не подойти", t.at);
        }
    }
}
