//! Живое убранство дна: морская трава, актинии, веера, светящиеся луковицы, губки, тарелки-полки, медузы.
//! Гибкое лежит в меше ламинарии (uv_b: вес качания, фаза), твёрдое — в меше декора.
//! Медузы — тот же меш, фаза 2..3: шейдер ещё поднимает и опускает их.

use super::decor_mesh::{Geo, place};
use super::placement::Inst;
use crate::nature::models::Rng;
use crate::sky::linear;
use bevy::prelude::*;
use std::f32::consts::TAU;

const GRASS: [[f32; 3]; 4] = [[0.22, 0.52, 0.26], [0.36, 0.58, 0.20], [0.14, 0.46, 0.42], [0.52, 0.32, 0.42]];
const SOFT: [[f32; 3]; 5] = [[0.96, 0.46, 0.60], [0.64, 0.42, 0.90], [0.98, 0.70, 0.34], [0.36, 0.84, 0.72], [0.92, 0.90, 0.60]];
const GLOWS: [[f32; 3]; 4] = [[0.25, 0.95, 0.90], [0.55, 0.60, 1.0], [0.98, 0.42, 0.90], [0.60, 1.0, 0.45]];

fn seeded(i: &Inst) -> Rng {
    let mut r = Rng::new(i.variant as u64 * 5147 + 29);
    r.next();
    r
}

fn mul(c: [f32; 3], k: f32) -> [f32; 3] {
    c.map(|v| (v * k).min(1.0))
}

/// Вес качания всем вершинам с номера `from`: ноль у дна, растёт к верхушке.
fn sway(g: &mut Geo, from: usize, at: Vec3, per_m: f32, phase: f32) {
    for k in from..g.p.len() {
        let y = (g.p[k][1] - at.y).max(0.0);
        g.data[k] = [(y * per_m).sqrt().min(1.2) * (y * 4.0).min(1.0), phase];
    }
}

/// Пучок узких лент, изогнутых наружу.
pub fn grass(g: &mut Geo, i: &Inst, at: Vec3) {
    let mut r = seeded(i);
    let from = g.len();
    let c = GRASS[i.variant as usize / 7 % GRASS.len()];
    for k in 0..6 {
        let a = i.yaw + k as f32 / 6.0 * TAU + r.range(-0.4, 0.4);
        let out = Vec3::new(a.cos(), 0.0, a.sin());
        let side = Vec3::new(-a.sin(), 0.0, a.cos()) * r.range(0.018, 0.03);
        let h = i.size * r.range(0.6, 1.15);
        let lean = r.range(0.08, 0.3) * h;
        let p = |t: f32| at + out * (0.04 + lean * t * t) + Vec3::Y * h * t;
        for s in 0..2 {
            let (t0, t1) = (s as f32 / 2.0, (s + 1) as f32 / 2.0);
            let (w0, w1) = (1.0 - t0 * 0.85, 1.0 - t1 * 0.85);
            let q = [p(t0) - side * w0, p(t0) + side * w0, p(t1) + side * w1, p(t1) - side * w1];
            let l = linear(mul(c, 0.7 + 0.5 * t1));
            // Нормаль вверх: трава светлая с обеих сторон.
            for j in [0usize, 1, 2, 0, 2, 3] {
                g.vertex(q[j], Vec3::new(0.1, 0.99, 0.1), [0.0; 2], [0.0; 2], [l[0], l[1], l[2], 0.0]);
            }
        }
    }
    sway(g, from, at, 0.4, i.variant as f32 / 4096.0);
}

/// Актиния: ножка и венчик щупалец со светлыми кончиками.
pub fn anemone(g: &mut Geo, i: &Inst, at: Vec3) {
    let mut r = seeded(i);
    let from = g.len();
    let c = SOFT[i.variant as usize / 5 % SOFT.len()];
    let s = i.size;
    let top = at + Vec3::Y * 0.16 * s;
    g.tube(at - Vec3::Y * 0.03, top, 0.15 * s, 0.12 * s, 7, mul(c, 0.55), mul(c, 0.8));
    for k in 0..14 {
        let a = k as f32 / 14.0 * TAU + i.yaw;
        let out = Vec3::new(a.cos(), 0.0, a.sin());
        let row = if k % 2 == 0 { 1.0 } else { 0.55 };
        let base = top + out * 0.1 * s * row;
        let mid = base + (out * 0.1 * row + Vec3::Y * 0.12) * s;
        let end = mid + (out * 0.08 * row + Vec3::Y * r.range(0.08, 0.16)) * s;
        g.tube(base, mid, 0.022 * s, 0.018 * s, 4, c, c);
        g.glow = 0.5;
        g.tube(mid, end, 0.018 * s, 0.026 * s, 4, mul(c, 1.25), mul(c, 1.4));
        g.glow = 0.0;
    }
    sway(g, from, at, 2.2, i.variant as f32 / 4096.0);
}

/// Морской веер: плоское ветвистое кружево, гнётся течением.
pub fn fan(g: &mut Geo, i: &Inst, at: Vec3) {
    #[allow(clippy::too_many_arguments)]
    fn grow(g: &mut Geo, r: &mut Rng, at: Vec3, side: Vec3, ang: f32, len: f32, w: f32, left: u32, c: [f32; 3]) {
        let end = at + (Vec3::Y * ang.cos() + side * ang.sin()) * len;
        g.tube(at, end, w, w * 0.75, 4, mul(c, if left > 1 { 0.75 } else { 1.15 }), c);
        if left > 0 {
            for d in [-1.0, 1.0] {
                let turn = r.range(0.25, 0.5);
                grow(g, r, end, side, ang * 0.8 + d * turn, len * 0.8, w * 0.72, left - 1, c);
            }
        }
    }
    let mut r = seeded(i);
    let from = g.len();
    let c = SOFT[i.variant as usize / 3 % SOFT.len()];
    let side = Quat::from_rotation_y(i.yaw) * Vec3::X;
    for a in [-0.45, 0.0, 0.45] {
        grow(g, &mut r, at, side, a, 0.22 * i.size, 0.028 * i.size, 2, c);
    }
    sway(g, from, at, 0.35, i.variant as f32 / 4096.0);
}

/// Луковицы на гибких стеблях, светятся.
pub fn bulb(g: &mut Geo, i: &Inst, at: Vec3) {
    let mut r = seeded(i);
    let from = g.len();
    let c = GLOWS[i.variant as usize / 9 % GLOWS.len()];
    for _ in 0..3 {
        let a = r.range(0.0, TAU);
        let out = Vec3::new(a.cos(), 0.0, a.sin());
        let h = i.size * r.range(0.45, 0.95);
        let mid = at + out * 0.08 + Vec3::Y * h * 0.5;
        let top = at + out * r.range(0.1, 0.25) + Vec3::Y * h;
        g.tube(at, mid, 0.03, 0.022, 4, [0.12, 0.30, 0.28], [0.1; 3]);
        g.tube(mid, top, 0.022, 0.016, 4, [0.16, 0.38, 0.34], [0.1; 3]);
        g.glow = 0.95;
        let w = r.range(0.07, 0.13) * i.size;
        g.ball(top, Vec3::new(w, w * 1.3, w), 5, 6, -1.0, |d| mul(c, 0.75 + 0.35 * d.y.max(0.0)));
        g.glow = 0.0;
        // Воротничок листиков под луковицей.
        for k in 0..4 {
            let b = k as f32 / 4.0 * TAU;
            let o = Vec3::new(b.cos(), 0.0, b.sin());
            let s = Vec3::new(-b.sin(), 0.0, b.cos()) * 0.05;
            let p = top - Vec3::Y * w;
            g.tri([p - s, p + s, p + o * w * 2.0 + Vec3::Y * 0.03], p - Vec3::Y, [0.14, 0.44, 0.36]);
        }
    }
    sway(g, from, at, 0.7, i.variant as f32 / 4096.0);
}

/// Бочонки губок с тёмным нутром; у части внутри огонёк.
pub fn sponge(g: &mut Geo, i: &Inst, at: Vec3) {
    let mut r = seeded(i);
    let c = SOFT[i.variant as usize / 4 % SOFT.len()];
    let lit = i.variant.is_multiple_of(3);
    let heart = GLOWS[i.variant as usize / 11 % GLOWS.len()];
    g.tag = [0.0, r.next()];
    for k in 0..3 + i.variant % 3 {
        let a = k as f32 * 2.1 + i.yaw;
        let base = at + Vec3::new(a.cos(), 0.0, a.sin()) * 0.16 * i.size * (k.min(1) as f32);
        let h = r.range(0.35, 0.85) * i.size;
        let w = r.range(0.1, 0.17) * i.size;
        let tilt = Vec3::new(a.cos() * 0.15, 1.0, a.sin() * 0.15);
        let (m, t) = (base + tilt * h * 0.55, base + tilt * h);
        g.tube(base - Vec3::Y * 0.05, m, w * 0.65, w * 1.1, 7, mul(c, 0.7), c);
        g.tube(m, t, w * 1.1, w * 0.9, 7, mul(c, 0.9), mul(c, 1.15));
        g.glow = if lit { 0.95 } else { 0.0 };
        let hole = if lit { heart } else { mul(c, 0.25) };
        g.tube(t, t + Vec3::Y * 0.012, w * 0.62, w * 0.55, 7, hole, hole);
        g.glow = 0.0;
    }
    g.tag = [0.0; 2];
}

/// Широкие полки-тарелки на общей ножке, край светлее.
pub fn plate(g: &mut Geo, i: &Inst, at: Vec3) {
    let mut r = seeded(i);
    let c = SOFT[i.variant as usize / 6 % SOFT.len()];
    let q = place(i);
    let s = i.size;
    g.tube(at - Vec3::Y * 0.1, at + q * Vec3::Y * 0.55 * s, 0.13 * s, 0.08 * s, 6, mul(c, 0.45), mul(c, 0.5));
    for k in 0..3 {
        let a = i.yaw + k as f32 * 2.2 + r.range(-0.3, 0.3);
        let mid = at + q * (Vec3::Y * (0.2 + 0.2 * k as f32) * s + Vec3::new(a.cos(), 0.0, a.sin()) * 0.18 * s);
        let w = r.range(0.35, 0.55) * s;
        let n = 10;
        let edge = |j: usize| {
            let b = j as f32 / n as f32 * TAU;
            let bump = 1.0 + 0.12 * (j as f32 * 2.4 + a).sin();
            mid + Vec3::new(b.cos() * w * bump, 0.09 * s, b.sin() * w * bump)
        };
        let up = Vec3::Y * 0.05 * s;
        let top = mid + up;
        for j in 0..n {
            let (a0, a1) = (edge(j), edge((j + 1) % n));
            g.tri([mid, a0, a1], mid + Vec3::Y * 3.0, mul(c, 0.55));
            g.quad([a0, a1, a1 + up, a0 + up], mid, mul(c, 1.25));
            g.tri([top, a0 + up, a1 + up], mid - Vec3::Y * 3.0, if j % 2 == 0 { c } else { mul(c, 0.88) });
        }
    }
}

/// Медуза: светящийся купол и щупальца; `size` — высота над дном.
pub fn jelly(g: &mut Geo, i: &Inst, at: Vec3) {
    let mut r = seeded(i);
    let from = g.len();
    let c = GLOWS[i.variant as usize / 13 % GLOWS.len()];
    let w = r.range(0.14, 0.3);
    let top = at + Vec3::Y * i.size.max(0.8);
    g.glow = 0.6;
    g.ball(top, Vec3::new(w, w * 0.8, w), 6, 8, -0.15, |d| if (d.x.atan2(d.z) * 4.0).sin() > 0.3 { mul(c, 0.6) } else { mul(c, 0.85) });
    g.glow = 0.95;
    g.ball(top - Vec3::Y * w * 0.15, Vec3::new(w, w * 0.8, w) * 0.4, 4, 6, -1.0, |_| c);
    g.glow = 0.45;
    for k in 0..6 {
        let a = k as f32 / 6.0 * TAU;
        let o = Vec3::new(a.cos(), 0.0, a.sin());
        let mut p = top + o * w * 0.7;
        for s in 0..4 {
            let n = p - Vec3::Y * w * r.range(0.4, 0.7) + o * 0.02;
            let t = Vec3::new(-a.sin(), 0.0, a.cos()) * 0.016 * (1.0 - s as f32 * 0.2);
            g.quad([p - t, p + t, n + t * 0.8, n - t * 0.8], top, mul(c, 0.9 - 0.15 * s as f32));
            p = n;
        }
    }
    g.glow = 0.0;
    let phase = 2.0 + i.variant as f32 / 4096.0;
    for k in from..g.p.len() {
        // Купол плывёт целиком, щупальца отстают и гуляют шире.
        let down = (top.y - g.p[k][1]).max(0.0);
        g.data[k] = [0.75 + down * 0.5, phase];
    }
}

const WEEDS: [[f32; 3]; 5] = [[0.20, 0.50, 0.22], [0.42, 0.54, 0.16], [0.14, 0.44, 0.40], [0.56, 0.34, 0.16], [0.46, 0.22, 0.36]];

/// Толстый изогнутый лист: ромбическое сечение, поэтому у него есть объём.
#[allow(clippy::too_many_arguments)]
fn blade(g: &mut Geo, at: Vec3, out: Vec3, h: f32, lean: f32, w: f32, c: [f32; 3], steps: usize) {
    let side = Vec3::new(-out.z, 0.0, out.x);
    let p = |t: f32| at + out * lean * t * t + Vec3::Y * h * (t - 0.12 * t * t);
    // Шире всего на середине, к концу острый.
    let width = |t: f32| w * (0.35 + 1.5 * t * (1.0 - t)) * (1.0 - t * t * 0.75);
    for k in 0..steps {
        let (t0, t1) = (k as f32 / steps as f32, (k + 1) as f32 / steps as f32);
        let ring = |t: f32| {
            let (c, w) = (p(t), width(t));
            [c + side * w, c + out * w * 0.4, c - side * w, c - out * w * 0.4]
        };
        let (a, b) = (ring(t0), ring(t1));
        let mid = p((t0 + t1) * 0.5);
        let tone = mul(c, 0.65 + 0.6 * t1);
        for j in 0..4 {
            let n = (j + 1) % 4;
            g.quad([a[j], a[n], b[n], b[j]], mid, if j % 2 == 0 { tone } else { mul(tone, 0.86) });
        }
    }
}

/// Большой пышный куст: венцы толстых листьев и пузыри-поплавки между ними.
pub fn weed(g: &mut Geo, i: &Inst, at: Vec3) {
    let mut r = seeded(i);
    let from = g.len();
    let c = WEEDS[i.variant as usize / 3 % WEEDS.len()];
    let s = i.size.max(0.5);
    g.ball(at, Vec3::new(0.22, 0.16, 0.22) * s, 4, 6, -0.4, |_| mul(c, 0.5));
    for (n, up, spread) in [(8, 0.6, 0.75), (6, 0.85, 0.45), (4, 1.0, 0.2)] {
        for k in 0..n {
            let a = i.yaw + (k as f32 + r.range(-0.3, 0.3)) / n as f32 * TAU;
            let out = Vec3::new(a.cos(), 0.0, a.sin());
            let h = s * up * r.range(0.8, 1.05);
            blade(g, at + out * 0.08 * s, out, h, s * spread * r.range(0.8, 1.2), 0.15 * s * r.range(0.8, 1.25), mul(c, r.range(0.85, 1.15)), 3);
        }
    }
    for _ in 0..5 {
        let a = r.range(0.0, TAU);
        let q = at + Vec3::new(a.cos() * 0.3 * s, r.range(0.3, 0.7) * s, a.sin() * 0.3 * s);
        g.ball(q, Vec3::splat(r.range(0.04, 0.07) * s), 4, 5, -1.0, |_| mul(c, 1.5));
    }
    sway(g, from, at, 0.22, i.variant as f32 / 4096.0);
}

/// Колонна водорослей до самой поверхности: витой ствол, мутовки толстых листьев, поплавки.
pub fn tower(g: &mut Geo, i: &Inst, at: Vec3) {
    let mut r = seeded(i);
    let from = g.len();
    let c = WEEDS[(i.variant as usize / 5 + 1) % WEEDS.len()];
    let h = i.size.max(1.2);
    let n = (h / 0.7).ceil() as usize;
    let p = |k: usize| {
        let t = k as f32 / n as f32;
        let a = i.yaw + t * 5.0;
        at + Vec3::new(a.cos() * 0.12 * t, h * t, a.sin() * 0.12 * t)
    };
    for k in 0..n {
        let w = 0.09 * (1.0 - 0.55 * k as f32 / n as f32);
        g.tube(p(k), p(k + 1), w, w * 0.92, 5, mul(c, 0.6), mul(c, 0.6));
        let m = if k + 1 == n { 5 } else { 4 };
        for j in 0..m {
            let a = k as f32 * 0.9 + j as f32 / m as f32 * TAU + r.range(-0.2, 0.2);
            let out = Vec3::new(a.cos(), 0.0, a.sin());
            let len = r.range(0.6, 1.05);
            blade(g, p(k + 1), out, len * 0.75, len, 0.21, mul(c, 0.8 + 0.4 * k as f32 / n as f32), 2);
        }
        let a = r.range(0.0, TAU);
        g.ball(p(k + 1) + Vec3::new(a.cos(), 0.0, a.sin()) * 0.17, Vec3::splat(0.075), 4, 5, -1.0, |_| mul(c, 1.55));
    }
    sway(g, from, at, 0.2, i.variant as f32 / 4096.0);
}

/// Кувшинка: толстый круглый лист с вырезом, у части — цветок. Плавает сама (`lilies`).
/// Кувшинка (Update 6.3, гладкая): лист — круг с вырезом и загнутым краем, жилки и кромка — акцентом;
/// цветок — два ряда ложечек-лепестков и пушистая серединка. Цвет — палитры `lily_*` из underwater_flora.ron.
/// `flower`: нет цветка, розовый (зелёный канал < 0.85) или белый.
pub fn lily_mesh(flower: Option<[f32; 3]>) -> Mesh {
    use super::shape::Paint;
    use std::f32::consts::PI;
    let f = super::config::cfg();
    let mut g = Geo::default();
    let leaf = f.palette("lily_leaf");
    // Лист: u — по кругу (без выреза), v — от середины к краю.
    let cut = 0.3;
    g.grid(28, 6, false, false, |u, v| {
        let a = cut + u * (TAU - 2.0 * cut);
        let wave = 1.0 + 0.04 * (a * 5.0).sin() + 0.025 * (a * 11.0 + 1.0).sin();
        let r = 0.47 * v * wave;
        let y = 0.02 + 0.012 * (1.0 - v) + 0.06 * v.powi(5);
        let vein = (u * 9.0).fract();
        let accent = if v > 0.9 || (v > 0.15 && v < 0.85 && (vein < 0.08 || vein > 0.92)) { 1.0 } else { 0.0 };
        (Vec3::new(a.cos() * r, y, a.sin() * r), Paint::new(leaf).accent(accent))
    });
    if let Some(c) = flower {
        let petal = f.palette(if c[1] < 0.85 { "lily_pink" } else { "lily_white" });
        for (m, len, lift, turn, width) in [(9, 0.24, 0.55, 0.0, 0.085), (7, 0.17, 0.95, 0.35, 0.07)] {
            for k in 0..m {
                let a = k as f32 / m as f32 * TAU + turn;
                let (o, side) = (Vec3::new(a.cos(), 0.0, a.sin()), Vec3::new(-a.sin(), 0.0, a.cos()));
                // Лепесток-ложечка: шире к середине, кончик острый и поднят, края чуть вверх (чашечка).
                g.grid(4, 6, false, false, |u, v| {
                    let w = (PI * v.powf(0.8)).sin() * width * (1.0 - 0.3 * v);
                    let x = (u - 0.5) * 2.0;
                    let along = o * (0.03 + len * v) + Vec3::Y * (0.05 + len * lift * v * v);
                    let cup = Vec3::Y * 0.03 * x * x * (PI * v).sin();
                    (along + side * x * w + cup, Paint::new(petal).accent(if v > 0.78 { 1.0 } else { 0.0 }))
                });
            }
        }
        // Серединка: бугристая, тычинки — акцентом.
        let mid = f.palette("lily_center");
        g.blob(Vec3::Y * 0.1, Vec3::new(0.06, 0.045, 0.06), 6, 10, -0.6, |d| 1.0 + 0.12 * (d.x * 17.0).sin() * (d.z * 15.0).cos(), |d| Paint::new(mid).accent(if d.y > 0.55 { 1.0 } else { 0.0 }));
    }
    g.build(0.0).0
}

// ---------- кувшинки на воде ----------

const LILY_DIST: f32 = 70.0;

#[derive(Resource)]
pub struct LilyMeshes(Vec<Handle<Mesh>>);

#[derive(Component)]
pub struct Lily {
    chunk: IVec2,
    id: u32,
    phase: f32,
}

pub fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>) {
    let kinds = [None, Some([1.0, 0.72, 0.86]), Some([0.98, 0.97, 0.92])];
    commands.insert_resource(LilyMeshes(kinds.into_iter().map(|k| meshes.add(lily_mesh(k))).collect()));
}

/// Кувшинки рядом с камерой: появляются, качаются на волне, вдали убираются.
#[allow(clippy::too_many_arguments)]
pub fn lilies(
    mut commands: Commands,
    time: Res<Time>,
    cam: Query<&GlobalTransform, With<crate::player::PlayerCamera>>,
    chunks: Res<super::Chunks>,
    meshes: Res<LilyMeshes>,
    mats: Res<super::decor_mesh::UwMats>,
    waves: Res<crate::water::WaterSettings>,
    mut alive: Query<(Entity, &Lily, &mut Transform)>,
    mut wait: Local<f32>,
) {
    let Ok(cam) = cam.single() else { return };
    let here = cam.translation();
    if here.y < crate::camp::mine::MINE_TOP {
        return;
    }
    let t = time.elapsed_secs_wrapped();
    for (_, l, mut tf) in &mut alive {
        let at = tf.translation;
        if here.xz().distance(at.xz()) > 45.0 {
            continue;
        }
        // Высота волны — одна проба (она считает рельеф), наклон — лёгкое покачивание.
        let n = Vec3::new((t * 1.1 + l.phase).sin() * 0.06, 1.0, (t * 0.9 + l.phase * 2.0).cos() * 0.06).normalize();
        tf.translation.y = crate::water::surface_at(&waves, at, t) + 0.02;
        tf.rotation = Quat::from_rotation_arc(Vec3::Y, n) * Quat::from_rotation_y(l.phase + (t * 0.3 + l.phase).sin() * 0.15);
    }
    *wait -= time.delta_secs();
    if *wait > 0.0 {
        return;
    }
    *wait = 0.7;
    let eye = cam.translation();
    let mut have = std::collections::HashSet::new();
    for (e, l, tf) in &alive {
        if tf.translation.xz().distance(eye.xz()) > LILY_DIST + 6.0 || !chunks.has(l.chunk, l.id) {
            commands.entity(e).despawn();
        } else {
            have.insert((l.chunk, l.id));
        }
    }
    chunks.near(eye, LILY_DIST, |c, i| {
        if i.kind == super::placement::Kind::Lily && !have.contains(&(c, i.id)) {
            let k = [0, 0, 1, 0, 2][i.variant as usize % 5];
            commands.spawn((
                super::UwPiece,
                Lily { chunk: c, id: i.id, phase: i.yaw },
                Mesh3d(meshes.0[k].clone()),
                MeshMaterial3d(mats.0[0].clone()),
                Transform::from_translation(i.pos.with_y(crate::water::WATER_Y)).with_scale(Vec3::splat(i.size * 1.1)),
                bevy::light::NotShadowCaster,
            ));
        }
    });
}
