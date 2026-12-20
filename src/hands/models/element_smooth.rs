//! Гладкие модели предметов в руке и на земле (правки 2026-12-12c: «ПОЧЕМУ ВСЕ модельки результатов
//! облучателя СДЕЛАНЫ ИЗ КУБИКОВ», «почему панцирь улитки из кубиков»): элементы таблицы Ларбадора
//! и панцирь улитки; цветок (`nature::flowers::held_geo`). Формы и цвета — как у прежних кубиковых (`element_vox.rs`), но собраны
//! `structures::geo::Geo` из гладких тел: шары, тела вращения, трубки.
//! Строится в клетках предмета (`VS` м), хват — в нуле, верх — по +Y, перёд — −Z.
//! Альфа цвета вершин — 1 (вид материала шейдера построек здесь не нужен).

use super::VS;
use crate::inventory::Item;
use crate::structures::geo::{Geo, Rgb, mix, shade};
use bevy::mesh::VertexAttributeValues;
use bevy::prelude::*;
use std::f32::consts::{PI, TAU};

/// Гладкая модель предмета или `None` (тогда кубиковая).
pub fn mesh(item: Item) -> Option<Mesh> {
    let mut g = Geo::default();
    g.kind = Some(0);
    match item {
        Item::Element(n) => g.at(Transform::from_scale(Vec3::splat(VS)), |g| element(g, n)),
        Item::SnailShell => {
            let (a, b, c) = crate::critters::snail::SHELL_COLORS[0];
            let shell = crate::critters::snail::shell_geo(a, b, c).build();
            return Some(opaque(fit_shell(shell)));
        }
        Item::PalmSapling | Item::MapleSapling => {
            return Some(two_sided(opaque(crate::farm::trees::item_geo(item == Item::MapleSapling).build())).scaled_by(Vec3::splat(0.5)));
        }
        Item::Compost => g.at(Transform::from_scale(Vec3::splat(VS * 0.8)), compost),
        Item::WheatSeeds => g.at(Transform::from_scale(Vec3::splat(VS * 0.62)), |g| seeds(g, [0.90, 0.72, 0.36], Vec3::new(0.45, 0.45, 0.95))),
        Item::RadishSeeds => g.at(Transform::from_scale(Vec3::splat(VS * 0.62)), |g| seeds(g, [0.62, 0.34, 0.24], Vec3::splat(0.55))),
        Item::Radish => g.at(Transform::from_scale(Vec3::splat(VS * 0.72)), radish),
        Item::Wheat => g.at(Transform::from_scale(Vec3::splat(VS * 0.85)), sheaf),
        Item::Coin => g.at(Transform::from_translation(Vec3::Y * 2.2 * VS).with_rotation(Quat::from_rotation_x(PI * 0.5)).with_scale(Vec3::splat(VS)), coin),
        Item::Bread => g.at(Transform::from_scale(Vec3::splat(VS)), loaf),
        Item::Pearl => g.at(Transform::from_scale(Vec3::splat(VS)), |g| {
            ball(g, Vec3::Y * 2.0, Vec3::splat(2.2), 0.0, 0.0, |d| mix([0.82, 0.76, 0.90], [1.0, 0.98, 1.0], (d.y * 0.5 + 0.5 - d.z * 0.25).clamp(0.0, 1.0)));
        }),
        Item::Projector => return Some(opaque(crate::structures::holo::item_geo().build()).scaled_by(Vec3::splat(1.1))),
        Item::SeaHeart | Item::SeaEye => g.at(Transform::from_translation(Vec3::Y * 0.1).with_scale(Vec3::splat(0.1)), |g| g.append(crate::structures::pearls::ball(item))),
        Item::Reed => g.at(Transform::from_scale(Vec3::splat(VS * 0.78)), reeds),
        Item::Flower(s) => return Some(opaque(crate::nature::flowers::held_geo(s).build())),
        _ => return None,
    }
    Some(opaque(g.build()))
}

/// Горка компоста: тёмные комочки, среди них зелёные обрывки листьев и соломинки.
fn compost(g: &mut Geo) {
    ball(g, Vec3::Y * 1.0, Vec3::new(3.4, 1.5, 3.2), 0.08, 5.0, |_| [0.34, 0.22, 0.13]);
    for k in 0..30 {
        let t = k as f32 / 30.0;
        let a = k as f32 * 2.4;
        let d = 3.2 * (1.0 - t).sqrt();
        let at = Vec3::new(a.cos() * d, 0.9 + 1.7 * t, a.sin() * d);
        let (c, r): (Rgb, Vec3) = match k % 5 {
            0 => ([0.48, 0.74, 0.24], Vec3::new(0.95, 0.16, 0.45)),
            3 => ([0.92, 0.76, 0.40], Vec3::new(1.0, 0.14, 0.14)),
            _ => ([0.48, 0.33, 0.20], Vec3::splat(0.5 + 0.2 * (a * 3.0).sin().abs())),
        };
        g.at(Transform::from_translation(at).with_rotation(Quat::from_euler(EulerRot::YXZ, a * 1.7, 0.4 * (a * 2.0).sin(), 0.3)), |g| ball(g, Vec3::ZERO, r, 0.0, k as f32, |_| c));
    }
}

/// Горсть семян: горка зёрен размером `r`.
fn seeds(g: &mut Geo, c: Rgb, r: Vec3) {
    for k in 0..26 {
        let t = k as f32 / 26.0;
        let a = k as f32 * 2.4;
        let d = 3.0 * (1.0 - t).sqrt();
        let at = Vec3::new(a.cos() * d, 1.0 + 2.0 * t, a.sin() * d);
        g.at(Transform::from_translation(at).with_rotation(Quat::from_euler(EulerRot::YXZ, a * 1.7, 0.3 * (a * 3.0).sin(), 0.0)), |g| {
            ball(g, Vec3::ZERO, r, 0.0, k as f32, |_| shade(c, 0.82 + 0.3 * (a * 5.0).sin().abs()));
        });
    }
}

/// Редис: розовый корнеплод с белым хвостиком и ботвой.
fn radish(g: &mut Geo) {
    ball(g, Vec3::new(0.0, 1.4, 0.0), Vec3::new(2.5, 2.4, 2.5), 0.03, 1.0, |d| mix([0.96, 0.82, 0.86], [0.90, 0.16, 0.36], ((d.y + 0.75) * 2.0).clamp(0.0, 1.0)));
    g.tube(Vec3::new(0.0, -0.8, 0.0), Vec3::new(0.2, -3.4, 0.1), 0.5, 0.08, 7, [0.97, 0.92, 0.92], None);
    for k in 0..5 {
        let a = k as f32 * 1.26;
        let out = Vec3::new(a.cos(), 0.0, a.sin());
        let (mid, top) = (Vec3::Y * 5.4 + out * 0.9, Vec3::Y * 8.0 + out * 2.2);
        g.tube(Vec3::Y * 3.5, mid, 0.28, 0.2, 5, [0.42, 0.66, 0.28], None);
        g.at(Transform::from_translation((mid + top) * 0.5).with_rotation(Quat::from_rotation_arc(Vec3::Y, (top - mid).normalize())), |g| {
            ball(g, Vec3::ZERO, Vec3::new(1.0, 1.9, 0.28), 0.02, k as f32, |_| [0.34, 0.62, 0.22]);
        });
    }
}

/// Сноп пшеницы: стебли веером, колосья из зёрен, посередине перевязка.
fn sheaf(g: &mut Geo) {
    let (straw, grain): (Rgb, Rgb) = ([0.80, 0.62, 0.28], [0.95, 0.76, 0.34]);
    for k in 0..9 {
        let a = k as f32 * 2.4;
        let d = if k == 0 { 0.0 } else { 0.35 + 0.08 * k as f32 };
        let out = Vec3::new(a.cos(), 0.0, a.sin()) * d;
        let (foot, waist) = (out * 1.5 - Vec3::Y * 3.0, out * 0.7 + Vec3::Y * 2.0);
        let top = out * 2.6 + Vec3::Y * (8.5 - 0.12 * k as f32);
        g.tube(foot, waist, 0.24, 0.22, 6, shade(straw, 0.85 + 0.03 * k as f32), Some(straw));
        g.tube(waist, top, 0.22, 0.16, 6, straw, None);
        let dir = (top - waist).normalize();
        let side = dir.cross(Vec3::X).normalize();
        for q in 0..5 {
            let up = top + dir * (q as f32 * 0.85);
            for s in [-1.0f32, 1.0] {
                let turn = Quat::from_axis_angle(dir, q as f32 * 1.3) * side * s;
                ball(g, up + turn * 0.34, Vec3::new(0.40, 0.62, 0.40), 0.0, 0.0, |_| shade(grain, 0.88 + 0.05 * q as f32));
            }
        }
        ball(g, top + dir * 4.1, Vec3::new(0.32, 0.7, 0.32), 0.0, 0.0, |_| grain);
    }
    ball(g, Vec3::Y * 2.0, Vec3::new(1.25, 0.6, 1.25), 0.03, 2.0, |_| [0.62, 0.42, 0.20]);
}

/// Монетка: золотой кружок с бортиком и звёздочкой-бугорком (ось — Y, потом встаёт лицом к игроку).
fn coin(g: &mut Geo) {
    let (gold, rim): (Rgb, Rgb) = ([0.90, 0.66, 0.20], [1.0, 0.86, 0.42]);
    g.lathe(Vec3::ZERO, &[(0.0, -0.28), (1.65, -0.28), (1.75, -0.42), (2.1, -0.42), (2.2, -0.28), (2.2, 0.28), (2.1, 0.42), (1.75, 0.42), (1.65, 0.28), (0.0, 0.28)], 24, |k| if (2..=7).contains(&k) { rim } else { gold });
    for y in [-0.28f32, 0.28] {
        ball(g, Vec3::Y * y, Vec3::new(0.85, 0.22, 0.85), 0.0, 0.0, |_| rim);
    }
}

/// Хлеб: круглобокий батон с тремя светлыми надрезами.
fn loaf(g: &mut Geo) {
    ball(g, Vec3::Y * 2.0, Vec3::new(5.0, 2.2, 2.7), 0.03, 3.0, |d| mix([0.62, 0.36, 0.15], [0.86, 0.56, 0.26], (d.y * 0.6 + 0.5).clamp(0.0, 1.0)));
    for x in [-2.3f32, 0.0, 2.3] {
        let top = 2.0 + 2.2 * (1.0 - (x / 5.0) * (x / 5.0)).sqrt();
        g.at(Transform::from_translation(Vec3::new(x, top - 0.12, 0.0)).with_rotation(Quat::from_rotation_y(0.45)), |g| {
            ball(g, Vec3::ZERO, Vec3::new(0.42, 0.28, 1.5), 0.0, 0.0, |_| [0.97, 0.82, 0.55]);
        });
    }
}

/// Сноп рогоза: пять стеблей веером, у трёх початки, посередине перевязка.
fn reeds(g: &mut Geo) {
    let (dark, light): (Rgb, Rgb) = ([0.26, 0.44, 0.16], [0.66, 0.76, 0.34]);
    for k in 0..5 {
        let a = (k as f32 - 2.0) * 0.5;
        let z = [0.3, -0.5, 0.4, -0.3, 0.5][k];
        let h = [10.5, 13.0, 14.5, 12.0, 9.5][k];
        let at = |t: f32| Vec3::new(a * (0.5 + 1.5 * t * t), -4.0 + (h + 4.0) * t, z);
        for i in 0..6 {
            let (t0, t1) = (i as f32 / 6.0, (i + 1) as f32 / 6.0);
            let (p0, p1) = (at(t0), at(t1));
            let r = |t: f32| 0.34 * (1.0 - t * 0.7);
            g.tube(p0, p1, r(t0), r(t1), 7, mix(dark, light, t0), None);
        }
        if k % 2 == 0 {
            let (lo, hi) = (at(0.74), at(0.90));
            ball(g, (lo + hi) * 0.5, Vec3::new(0.75, (hi.y - lo.y) * 0.5, 0.75), 0.02, k as f32, |_| [0.44, 0.25, 0.11]);
        }
    }
    ball(g, Vec3::new(0.0, 0.5, 0.0), Vec3::new(1.1, 0.6, 0.95), 0.03, 2.0, |_| [0.80, 0.66, 0.40]);
}

/// Тонкие листья видны с обеих сторон: материал руки рисует только лицевую, поэтому добавляется изнанка.
fn two_sided(m: Mesh) -> Mesh {
    let n = m.count_vertices() as u32;
    let mut back = m.clone();
    if let Some(VertexAttributeValues::Float32x3(nrm)) = back.attribute_mut(Mesh::ATTRIBUTE_NORMAL) {
        nrm.iter_mut().for_each(|v| *v = v.map(|k| -k));
    }
    let mut idx: Vec<u32> = m.indices().map_or_else(|| (0..n).collect(), |i| i.iter().map(|v| v as u32).collect());
    idx.as_chunks_mut::<3>().0.iter_mut().for_each(|t| t.swap(1, 2));
    back.insert_indices(bevy::mesh::Indices::U32(idx));
    let mut m = m;
    let _ = m.merge(&back);
    m
}

/// Альфа цвета — 1: у предметов в руке и на земле она не вид материала.
fn opaque(mut m: Mesh) -> Mesh {
    if let Some(VertexAttributeValues::Float32x4(c)) = m.attribute_mut(Mesh::ATTRIBUTE_COLOR) {
        for c in c.iter_mut() {
            c[3] = 1.0;
        }
    }
    m
}

/// Раковина живой улитки (ось витка по X, метры) → предмет: спираль лицом вперёд, крупнее
/// (как прежний кубиковый, ~18 см), низ на хвате.
fn fit_shell(mut m: Mesh) -> Mesh {
    let k = 1.35;
    let rot = Quat::from_rotation_y(PI * 0.5);
    let mut lo = Vec3::splat(f32::MAX);
    let mut hi = Vec3::splat(f32::MIN);
    if let Some(VertexAttributeValues::Float32x3(p)) = m.attribute(Mesh::ATTRIBUTE_POSITION) {
        for p in p {
            let q = rot * Vec3::from(*p) * k;
            lo = lo.min(q);
            hi = hi.max(q);
        }
    }
    let shift = Vec3::new(-(lo.x + hi.x) * 0.5, -lo.y + VS, -(lo.z + hi.z) * 0.5);
    if let Some(VertexAttributeValues::Float32x3(p)) = m.attribute_mut(Mesh::ATTRIBUTE_POSITION) {
        for p in p.iter_mut() {
            *p = (rot * Vec3::from(*p) * k + shift).to_array();
        }
    }
    if let Some(VertexAttributeValues::Float32x3(n)) = m.attribute_mut(Mesh::ATTRIBUTE_NORMAL) {
        for n in n.iter_mut() {
            *n = (rot * Vec3::from(*n)).to_array();
        }
    }
    m
}

fn hash(a: f32, b: f32, c: f32) -> f32 {
    let h = (a * 12.9898 + b * 78.233 + c * 37.719).sin() * 43_758.547;
    h - h.floor()
}

/// Шар-комок: `c` центр, `r` радиусы, `bump` неровность, цвет по направлению от центра
/// (единичный вектор), светлее сверху.
fn ball(g: &mut Geo, c: Vec3, r: Vec3, bump: f32, seed: f32, col: impl Fn(Vec3) -> Rgb) {
    g.surface(20, 14, true, |u, v| {
        let th = u * TAU;
        let ph = (v - 0.5) * PI;
        let d = Vec3::new(ph.cos() * th.cos(), ph.sin(), ph.cos() * th.sin());
        let wob = 1.0 + bump * ((th * 3.0 + seed).sin() * (ph * 2.0 + seed * 0.7).cos() + 0.5 * (th * 5.0 - seed).cos() * ph.cos());
        (c + d * r * wob, shade(col(d), 0.86 + 0.14 * d.y))
    });
}

/// Кристалл: шестигранный столбик от `base` вверх (или вниз), острие с гранями, цвет по высоте 0..1.
fn crystal(g: &mut Geo, base: Vec3, h: f32, r: f32, up: bool, col: impl Fn(f32) -> Rgb) {
    let prof = [(0.0, 0.0), (r * 0.9, 0.0), (r, 0.08), (r * 0.92, 0.62), (r * 0.35, 0.9), (0.0, 1.0)];
    // Профиль всегда снизу вверх (иначе грани смотрят внутрь): вниз — от острия к основанию.
    let mut prof: Vec<(f32, f32)> = prof.to_vec();
    if !up {
        prof.reverse();
    }
    let s = if up { 1.0 } else { -1.0 };
    let pts: Vec<(f32, f32)> = prof.iter().map(|&(rr, t)| (rr, s * t * h)).collect();
    let tops: Vec<f32> = prof.iter().map(|&(_, t)| t).collect();
    g.lathe(base, &pts, 6, |k| col(tops[k]));
}

/// Ампула: стекло с жидкостью, горлышко, пробка.
fn vial(g: &mut Geo, liquid: Rgb) {
    let glass: Rgb = [0.85, 0.92, 0.98];
    let light = mix(liquid, [1.0, 1.0, 1.0], 0.3);
    g.lathe(Vec3::ZERO, &[(0.0, -0.2), (1.6, -0.1), (2.4, 1.0), (2.5, 2.4), (2.2, 3.6), (1.0, 4.6), (0.9, 6.0), (0.0, 6.0)], 18, |k| match k {
        0..=2 => liquid,
        3 => light,
        _ => glass,
    });
    g.lathe(Vec3::ZERO, &[(0.0, 5.9), (1.1, 5.9), (1.2, 6.4), (1.1, 7.3), (0.0, 7.4)], 14, |_| [0.70, 0.48, 0.26]);
}

fn element(g: &mut Geo, n: u8) {
    let k = crate::larbador::color(n);
    let stone: Rgb = [0.46, 0.50, 0.56];
    let mid = Vec3::Y * 2.5;
    match n {
        1 => ball(g, mid, Vec3::new(2.6, 2.3, 2.3), 0.12, 1.0, |d| if (d.x * 3.0 + d.y * 2.0).sin() > 0.55 && d.z < 0.2 { [0.25, 0.55, 1.0] } else { stone }),
        2 => {
            // Ступени висмута: три уменьшающихся рамки-уступа, плёнка разного цвета.
            let film = [[0.85, 0.35, 0.75], [0.95, 0.75, 0.30], [0.30, 0.80, 0.75]];
            for (i, c) in film.iter().enumerate() {
                let w = 3.2 - i as f32 * 0.95;
                let c = *c;
                g.rbox_ex(Vec3::Y * (i as f32 * 1.6 + 0.8), Vec3::new(w, 0.8, w), 0.45, move |_, nn| if nn.y > 0.5 { mix(c, [1.0, 1.0, 1.0], 0.2) } else { c }, 0.0, None);
            }
        }
        3 => ball(g, mid, Vec3::new(2.6, 2.4, 2.4), 0.14, 3.0, |d| if d.x < 0.0 && d.y > 0.3 { [1.0, 0.95, 0.55] } else { [1.0, 0.80, 0.22] }),
        4 => {
            // Натёк остриём вниз, светлый, с голубой каплей.
            ball(g, Vec3::Y * 8.0, Vec3::new(2.3, 1.2, 2.3), 0.15, 4.0, |_| [0.55, 0.57, 0.60]);
            crystal(g, Vec3::Y * 7.6, 7.0, 1.8, false, |t| mix([0.92, 0.90, 0.82], [0.78, 0.74, 0.64], t));
            ball(g, Vec3::Y * 0.2, Vec3::new(0.6, 0.8, 0.6), 0.0, 0.0, |_| [0.45, 0.80, 0.95]);
        }
        5 => ball(g, mid, Vec3::new(2.7, 2.5, 2.5), 0.1, 5.0, |d| if (d.y * 9.0).sin() > 0.0 { [1.0, 0.70, 0.78] } else { [0.88, 0.42, 0.55] }),
        6 => {
            let flecks = [[0.30, 0.85, 0.55], [0.35, 0.55, 1.0], [1.0, 0.45, 0.40], [0.95, 0.80, 0.30], [0.75, 0.40, 0.95]];
            ball(g, Vec3::Y * 2.3, Vec3::new(3.0, 2.2, 2.3), 0.08, 6.0, move |d| {
                let h = hash((d.x * 4.0).floor(), (d.y * 4.0).floor(), (d.z * 4.0).floor());
                let i = (h * 9.0) as usize;
                if i < flecks.len() { flecks[i] } else { [0.90, 0.90, 0.94] }
            });
        }
        7 => ball(g, Vec3::Y * 2.7, Vec3::splat(2.6), 0.0, 0.0, |d| if d.x < 0.0 && d.y > 0.3 { [1.0, 1.0, 1.0] } else { [0.80, 0.95, 1.0] }),
        8 => ball(g, Vec3::Y * 1.5, Vec3::new(1.5, 1.3, 1.5), 0.05, 8.0, |d| if d.y > 0.2 && d.x < 0.0 { [0.62, 0.60, 0.74] } else { [0.36, 0.34, 0.46] }),
        9 => ball(g, mid, Vec3::new(2.6, 2.3, 2.4), 0.16, 9.0, |d| if hash((d.x * 5.0).floor(), (d.y * 5.0).floor(), (d.z * 5.0).floor()) < 0.2 { [1.0, 0.85, 0.30] } else { [0.80, 0.28, 0.10] }),
        10 => {
            ball(g, mid, Vec3::new(2.5, 2.3, 2.4), 0.12, 10.0, |d| if d.y > 0.4 { [0.55, 0.72, 0.70] } else { [0.42, 0.58, 0.56] });
            ball(g, Vec3::new(1.4, 4.9, -1.0), Vec3::new(0.6, 0.75, 0.6), 0.0, 0.0, |_| [0.45, 0.80, 0.95]);
        }
        11 => {
            crystal(g, Vec3::ZERO, 7.0, 2.0, true, |t| mix([0.22, 0.62, 0.30], [0.55, 0.95, 0.55], t));
            g.tube(Vec3::Y * 6.8, Vec3::Y * 8.6, 0.35, 0.3, 8, [0.30, 0.65, 0.25], None);
            for s in [-1.0f32, 1.0] {
                g.at(Transform::from_translation(Vec3::new(s * 0.9, 8.8, 0.0)).with_rotation(Quat::from_rotation_z(-s * 0.5)), |g| {
                    ball(g, Vec3::ZERO, Vec3::new(1.0, 0.35, 0.6), 0.0, 0.0, |_| [0.45, 0.90, 0.35]);
                });
            }
        }
        12 => vial(g, k),
        21 => {
            // Банка с короной вокруг солнца: шире ампулы, внутри золотое кольцо и солнце.
            let glass: Rgb = [0.85, 0.92, 0.98];
            // Стекло просвечивает: посередине банки — свет солнца и золото короны.
            g.lathe(Vec3::ZERO, &[(0.0, -0.2), (2.4, -0.1), (2.9, 0.8), (2.9, 1.9), (2.9, 3.0), (2.9, 4.1), (2.9, 5.0), (2.4, 5.8), (2.0, 6.2), (0.0, 6.2)], 18, |k| match k {
                3 | 5 => mix(glass, [1.0, 0.62, 0.20], 0.55),
                4 => mix(glass, [1.0, 0.95, 0.70], 0.6),
                _ => glass,
            });
            ball(g, Vec3::Y * 3.0, Vec3::splat(1.0), 0.0, 0.0, |_| [1.0, 0.95, 0.70]);
            let ring: Vec<Vec3> = (0..=16).map(|i| {
                let a = i as f32 / 16.0 * TAU;
                Vec3::new(a.cos() * 1.9, 3.0 + 0.3 * (a * 3.0).sin(), a.sin() * 1.9)
            }).collect();
            g.rope(&ring, 0.32, [1.0, 0.62, 0.20]);
            g.lathe(Vec3::ZERO, &[(0.0, 6.1), (2.1, 6.1), (2.2, 6.7), (2.0, 7.3), (0.0, 7.4)], 16, |_| [0.70, 0.48, 0.26]);
        }
        13 => {
            // Трёхгранная призма из стекла, грань переливается цветами «вне радуги».
            let odd = [[0.95, 0.40, 0.80], [0.40, 0.95, 0.80], [0.80, 1.0, 0.35], [0.55, 0.40, 1.0]];
            g.lathe(Vec3::ZERO, &[(0.0, 0.0), (3.0, 0.0), (3.2, 0.3), (3.2, 5.7), (3.0, 6.0), (0.0, 6.0)], 3, move |k| if (1..=4).contains(&k) { odd[k - 1] } else { [0.82, 0.90, 0.96] });
        }
        14 => ball(g, Vec3::Y * 2.5, Vec3::splat(2.5), 0.06, 14.0, |d| if d.x < -0.2 && d.y > 0.3 && d.z < -0.2 { [0.70, 0.68, 0.80] } else { [0.14, 0.13, 0.18] }),
        15 => crystal(g, Vec3::ZERO, 8.0, 2.2, true, |t| if (0.25..0.55).contains(&t) { [1.0, 0.98, 0.70] } else { [0.98, 0.72, 0.30] }),
        16 => {
            // Жеода: серый шар, спереди (−Z) срез, внутри бирюзовые кристаллики.
            g.surface(22, 14, true, |u, v| {
                let th = u * TAU;
                let ph = (v - 0.5) * PI;
                let d = Vec3::new(ph.cos() * th.cos(), ph.sin(), ph.cos() * th.sin());
                let mut p = d * 2.8;
                p.z = p.z.max(-1.6);
                let c = if p.z <= -1.59 { [0.35, 0.62, 0.60] } else { shade([0.50, 0.52, 0.55], 0.85 + 0.15 * d.y) };
                (p + Vec3::Y * 2.8, c)
            });
            for i in 0..7 {
                let a = i as f32 / 7.0 * TAU;
                let r = if i == 0 { 0.0 } else { 1.1 };
                let base = Vec3::new(a.cos() * r, 2.8 + a.sin() * r, -1.55);
                g.at(Transform::from_translation(base).with_rotation(Quat::from_rotation_x(-PI * 0.5)), |g| {
                    crystal(g, Vec3::ZERO, 0.9, 0.42, true, |t| mix([0.35, 0.70, 0.66], [0.62, 0.96, 0.88], t));
                });
            }
        }
        17 => {
            // Росток-цветок с корешками.
            ball(g, Vec3::Y * 2.3, Vec3::new(1.7, 1.2, 1.7), 0.1, 17.0, |_| [0.62, 0.42, 0.24]);
            g.rope(&[Vec3::Y * 1.2, Vec3::new(-0.8, 0.0, 0.2), Vec3::new(-1.6, -1.4, 0.0)], 0.3, [0.85, 0.75, 0.55]);
            // Концы корешков закрыты, стебель входит в цветок: раньше цветок висел отдельно.
            for end in [Vec3::new(-1.6, -1.4, 0.0), Vec3::new(1.6, -1.3, 0.5)] {
                ball(g, end, Vec3::splat(0.3), 0.0, 0.0, |_| [0.85, 0.75, 0.55]);
            }
            g.rope(&[Vec3::new(0.3, 1.2, 0.0), Vec3::new(1.0, 0.0, 0.3), Vec3::new(1.6, -1.3, 0.5)], 0.3, [0.85, 0.75, 0.55]);
            g.tube(Vec3::Y * 3.2, Vec3::Y * 7.5, 0.35, 0.3, 8, [0.30, 0.65, 0.25], None);
            for i in 0..5 {
                let a = i as f32 / 5.0 * TAU;
                let o = Vec3::new(a.cos(), 0.0, a.sin()) * 0.9;
                g.at(Transform::from_translation(Vec3::Y * 7.5 + o).with_rotation(Quat::from_rotation_y(-a)), |g| {
                    ball(g, Vec3::ZERO, Vec3::new(0.9, 0.35, 0.6), 0.0, 0.0, |_| [0.95, 0.50, 0.70]);
                });
            }
            ball(g, Vec3::Y * 7.6, Vec3::splat(0.55), 0.0, 0.0, |_| [1.0, 0.85, 0.30]);
        }
        18 => ball(g, mid, Vec3::new(2.7, 2.5, 2.5), 0.13, 18.0, |d| if d.y > 0.3 && d.x < 0.0 { [0.50, 0.32, 0.72] } else { [0.30, 0.17, 0.46] }),
        19 => {
            let bands = [[0.40, 0.95, 0.55], [0.35, 0.85, 0.85], [0.55, 0.50, 1.0], [0.85, 0.45, 0.90]];
            crystal(g, Vec3::ZERO, 8.0, 2.0, true, move |t| bands[((t * 3.99) as usize).min(3)]);
        }
        20 => crystal(g, Vec3::ZERO, 7.0, 2.0, true, |t| mix([0.07, 0.09, 0.15], [0.25, 0.38, 0.62], t)),
        22 => {
            ball(g, Vec3::Y * 8.0, Vec3::new(2.1, 1.1, 2.1), 0.15, 22.0, |_| [0.12, 0.12, 0.14]);
            crystal(g, Vec3::Y * 7.6, 7.0, 1.8, false, |t| if t > 0.7 { [0.45, 0.95, 1.0] } else { mix([0.10, 0.17, 0.34], [0.18, 0.28, 0.50], t) });
        }
        23 => ball(g, mid, Vec3::new(3.0, 2.5, 2.5), 0.1, 23.0, |d| {
            if hash((d.x * 5.0).floor(), (d.y * 5.0).floor(), (d.z * 5.0).floor()) < 0.16 {
                [0.70, 0.30, 0.40]
            } else if d.y > 0.4 {
                [1.0, 0.75, 0.80]
            } else {
                [0.92, 0.55, 0.62]
            }
        }),
        24 => ball(g, Vec3::Y * 2.7, Vec3::splat(2.6), 0.0, 0.0, |d| {
            if d.y > 0.35 {
                [0.35, 0.25, 0.70]
            } else if d.y > -0.25 {
                [0.80, 0.40, 0.70]
            } else {
                [1.0, 0.60, 0.35]
            }
        }),
        25 | 26 => {
            // Пушистый комочек с ушками и глазками (глаза спереди, −Z).
            let fur: Rgb = if n == 25 { [0.95, 0.72, 0.35] } else { [0.96, 0.96, 0.94] };
            ball(g, Vec3::Y * 2.7, Vec3::new(2.8, 2.6, 2.7), 0.05, n as f32, move |_| fur);
            for x in [-1.8f32, 1.8] {
                ball(g, Vec3::new(x, 5.0, 0.0), Vec3::new(0.8, 1.1, 0.6), 0.0, 0.0, move |_| fur);
                ball(g, Vec3::new(x * 0.5, 3.2, -2.55), Vec3::new(0.35, 0.45, 0.2), 0.0, 0.0, |_| [0.08, 0.07, 0.06]);
            }
        }
        _ => vial(g, k),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smooth_items_have_no_nan_and_are_sized() {
        let mut items: Vec<Item> = (1..=26).map(Item::Element).collect();
        items.push(Item::SnailShell);
        items.extend([Item::PalmSapling, Item::MapleSapling, Item::Compost, Item::Wheat, Item::Coin, Item::Bread, Item::Pearl, Item::Reed, Item::WheatSeeds, Item::RadishSeeds, Item::Radish]);
        for it in items {
            let m = mesh(it).expect("гладкая модель");
            let Some(VertexAttributeValues::Float32x3(p)) = m.attribute(Mesh::ATTRIBUTE_POSITION) else { panic!() };
            assert!(!p.is_empty());
            let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
            for p in p {
                let v = Vec3::from(*p);
                assert!(v.is_finite(), "{it:?}: NaN");
                lo = lo.min(v);
                hi = hi.max(v);
            }
            let size = (hi - lo).max_element();
            assert!((0.04..0.3).contains(&size), "{it:?}: размер {size}");
        }
    }

    /// Выгрузка всех гладких предметов в текст (для просмотра): `DREAMORE_DUMP=файл cargo test dump_smooth_items -- --ignored`.
    #[test]
    #[ignore]
    fn dump_smooth_items() {
        use std::fmt::Write;
        let mut items: Vec<Item> = (1..=26).map(Item::Element).collect();
        items.push(Item::SnailShell);
        items.extend(crate::nature::flowers::Species::ALL.map(Item::Flower));
        let mut out = String::new();
        for (k, it) in items.into_iter().enumerate() {
            let m = mesh(it).unwrap();
            let Some(VertexAttributeValues::Float32x3(p)) = m.attribute(Mesh::ATTRIBUTE_POSITION) else { panic!() };
            let Some(VertexAttributeValues::Float32x4(c)) = m.attribute(Mesh::ATTRIBUTE_COLOR) else { panic!() };
            let Some(bevy::mesh::Indices::U32(i)) = m.indices() else { panic!() };
            writeln!(out, "item {k} {it:?}").unwrap();
            for t in i.chunks(3) {
                let v: Vec<String> = t.iter().map(|&j| format!("{} {} {} {} {} {}", p[j as usize][0], p[j as usize][1], p[j as usize][2], c[j as usize][0], c[j as usize][1], c[j as usize][2])).collect();
                writeln!(out, "t {}", v.join(" ")).unwrap();
            }
        }
        // Живая улитка: тело и раковина вместе (посадка раковины).
        let (a, b, c) = crate::critters::snail::SHELL_COLORS[0];
        let mut snail = crate::critters::snail::body_geo([0.52, 0.47, 0.40], [0.70, 0.65, 0.56]).build();
        snail.merge(&crate::critters::snail::shell_geo(a, b, c).build()).unwrap();
        let m = snail;
        let Some(VertexAttributeValues::Float32x3(p)) = m.attribute(Mesh::ATTRIBUTE_POSITION) else { panic!() };
        let Some(VertexAttributeValues::Float32x4(c)) = m.attribute(Mesh::ATTRIBUTE_COLOR) else { panic!() };
        let Some(bevy::mesh::Indices::U32(i)) = m.indices() else { panic!() };
        writeln!(out, "item 99 LiveSnail").unwrap();
        for t in i.chunks(3) {
            let v: Vec<String> = t.iter().map(|&j| format!("{} {} {} {} {} {}", p[j as usize][0], p[j as usize][1], p[j as usize][2], c[j as usize][0], c[j as usize][1], c[j as usize][2])).collect();
            writeln!(out, "t {}", v.join(" ")).unwrap();
        }
        std::fs::write(std::env::var("DREAMORE_DUMP").unwrap(), out).unwrap();
    }
}
