//! Подземная крепость (Update 6.2): сюда ушли те из древнего народа, кто не захотел слышать море
//! (подводные руины — `sunken.rs`, оттуда же кольца, витые колонны и знаки). Одна на мир.
//!
//! Вход без загрузки: у разбитых ворот ступени уходят в открытую траншею (`TRENCH`), дальше под свод.
//! Внизу круглые залы (`ROOMS`), соединённые ходами (`HALLS`). Большой зал — провал глубиной `PIT - DEEP` м
//! с мостами к столбу посередине; из провала ведёт лестница. Всё в осях постройки: ворота у z = 0, вглубь +z.
//!
//! Связь с игрой: пол — `ground` (из `camp::mine::terrain_ground`), стены — `collide` (из `player`),
//! уступы, мосты, ступени и мебель — коробки построек. Темнота и туман — `darkness`
//! (`camp::underground::ambience`), поверхность прячется в глубине (`world::cull`).
//! Внутренность — отдельный меш (`Model::inner`), виден только рядом с воротами и внутри (`Inner`).

use super::boat::jar;
use super::geo::{Dice, Geo, Rgb, mix, shade};
use super::models::Model;
use super::sites::{self, Kind, Site};
use super::sunken::{BRONZE, DEEP as DARK, PALE, SIGN, SIGN_LIGHT, block, column, glyph, ring, shaft, stele, tint};
use crate::camp::ore::Mineral;
use crate::inventory::Item;
use crate::player::{Player, PlayerCamera};
use bevy::prelude::*;
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::sync::RwLock;

/// Пол залов и дно провала ниже площадки у ворот, м.
pub const DEEP: f32 = 12.0;
pub const PIT: f32 = 19.0;
/// Лестница: полуширина, длина, докуда она под открытым небом.
pub const STAIR_HALF: f32 = 1.9;
pub const STAIR: f32 = 20.0;
pub const TRENCH: f32 = 9.0;
/// Ходы: полуширина и высота стен до свода.
const HALF: f32 = 1.6;
const WALL: f32 = 2.2;
const STEPS: usize = 40;

/// Круглый зал: середина, радиус, высота стен, подъём купола.
pub struct Room {
    pub c: Vec2,
    pub r: f32,
    wall: f32,
    rise: f32,
}

const fn room(x: f32, z: f32, r: f32, wall: f32, rise: f32) -> Room {
    Room { c: Vec2::new(x, z), r, wall, rise }
}

/// 0 — прихожая, 1 — зал провала, 2 — зал кольца, 3 — архив, 4 — жилой, 5 — поворот хода.
pub const ROOMS: [Room; 6] = [
    room(0.0, 25.0, 5.5, 3.2, 1.7),
    room(0.0, 50.0, 13.0, 4.4, 3.2),
    room(0.0, 80.0, 10.0, 4.2, 2.8),
    room(28.0, 50.0, 7.0, 3.4, 2.0),
    room(-28.0, 50.0, 7.0, 3.4, 2.0),
    room(-28.0, 80.0, 2.9, 3.0, 1.1),
];
const CHASM: usize = 1;

/// Ходы между залами (номера).
const HALLS: [(usize, usize); 6] = [(0, 1), (1, 2), (1, 3), (1, 4), (2, 5), (5, 4)];

/// Насколько земля над сводами толще нуля при выборе места, м.
pub const COVER: f32 = 2.2;

/// Пол лестницы под точкой z.
fn ramp(z: f32) -> f32 {
    -DEEP * (z / STAIR).clamp(0.0, 1.0)
}

/// Ход между залами: рамка от середины до середины.
fn hall_rect(h: (usize, usize)) -> (Vec2, Vec2) {
    let (a, b) = (ROOMS[h.0].c, ROOMS[h.1].c);
    let side = if (a.x - b.x).abs() > (a.y - b.y).abs() { Vec2::new(0.0, HALF) } else { Vec2::new(HALF, 0.0) };
    (a.min(b) - side, a.max(b) + side)
}

fn in_rect(p: Vec2, (lo, hi): (Vec2, Vec2)) -> bool {
    p.x >= lo.x && p.x <= hi.x && p.y >= lo.y && p.y <= hi.y
}

/// Точка плана (оси постройки) внутри залов, ходов или лестницы с запасом `pad`.
fn in_plan(l: Vec2, pad: f32) -> bool {
    let e = Vec2::splat(pad);
    ROOMS.iter().any(|r| l.distance(r.c) <= r.r + pad)
        || HALLS.iter().any(|h| {
            let (lo, hi) = hall_rect(*h);
            in_rect(l, (lo - e, hi + e))
        })
        || (l.x.abs() <= STAIR_HALF + pad && l.y >= TRENCH && l.y <= 25.0)
}

/// Тело радиуса `r` помещается в плане.
fn fits(l: Vec2, r: f32) -> bool {
    let open = |q: Vec2| in_plan(q, 0.0) || (q.x.abs() <= STAIR_HALF && q.y > -4.0 && q.y < 25.0);
    (0..8).all(|k| open(l + Vec2::from_angle(k as f32 * FRAC_PI_2 * 0.5) * r))
}

/// Рамка всей крепости в осях постройки.
pub fn rect() -> (Vec2, Vec2) {
    (Vec2::new(-36.0, -9.0), Vec2::new(36.0, 91.0))
}

/// Над этой точкой плана копать нельзя.
pub fn roofed(l: Vec2) -> bool {
    in_plan(l, 4.0)
}

/// Где проверять землю над крепостью при выборе места: точка и высота свода над площадкой.
pub fn roof_probes() -> Vec<(Vec2, f32)> {
    let mut v = Vec::new();
    for r in &ROOMS {
        // К краю купол ниже.
        v.push((r.c, r.wall + r.rise - DEEP));
        for k in 0..12 {
            v.push((r.c + Vec2::from_angle(k as f32 / 12.0 * TAU) * r.r * 0.6, r.wall + r.rise * 0.9 - DEEP));
            v.push((r.c + Vec2::from_angle(k as f32 / 12.0 * TAU) * (r.r + 1.5), r.wall + 0.6 - DEEP));
        }
    }
    for h in HALLS {
        let (a, b) = (ROOMS[h.0].c, ROOMS[h.1].c);
        v.extend((0..=8).map(|k| (a.lerp(b, k as f32 / 8.0), WALL + HALF + 0.4 - DEEP)));
    }
    v
}

// ---------- крепость этого мира ----------

/// (зерно, ревизия построек, крепость).
static HERE: RwLock<Option<(u32, u32, Option<Site>)>> = RwLock::new(None);

/// Ближайшая крепость мира (обычно одна).
fn near(p: Vec3) -> Option<Site> {
    let key = (crate::world::terrain::stored_seed(), sites::revision());
    if let Ok(g) = HERE.read()
        && let Some((s, r, site)) = *g
        && (s, r) == key
    {
        return site;
    }
    let site = sites::all().into_iter().filter(|s| s.kind == Kind::Fort).min_by(|a, b| a.pos.distance_squared(p.xz()).total_cmp(&b.pos.distance_squared(p.xz())));
    if let Ok(mut g) = HERE.write() {
        *g = Some((key.0, key.1, site));
    }
    site
}

/// Точка в осях крепости, если она в ней: под сводом или в траншее у входа.
fn local(p: Vec3) -> Option<Vec3> {
    let site = near(p)?;
    if p.y > site.level + 1.0 || p.y < site.level - PIT - 3.0 || p.xz().distance_squared(site.pos) > 110.0 * 110.0 {
        return None;
    }
    let l = site.to_local(p.xz());
    let y = p.y - site.level;
    let trench = l.x.abs() < 2.0 && l.y >= 0.0 && l.y < TRENCH + 0.3 && y < 0.4;
    // Под сводом — только глубже земли над ним.
    let deep = y < -0.9 - ((l.y - TRENCH) * 0.25).clamp(0.0, 2.2) && in_plan(l, 0.45);
    (trench || deep).then_some(Vec3::new(l.x, y, l.y))
}

pub fn inside(p: Vec3) -> bool {
    local(p).is_some()
}

/// Пол под точкой (без мостов и уступов: они — коробки). Есть и пока модель не построена:
/// игрок, сохранившийся внутри, не проваливается.
pub fn ground(p: Vec3) -> Option<f32> {
    let l = local(p)?;
    let level = near(p)?.level;
    let y = if l.xz().distance(ROOMS[CHASM].c) <= ROOMS[CHASM].r {
        -PIT
    } else if l.z < STAIR && l.x.abs() < STAIR_HALF + 0.5 {
        ramp(l.z) - 0.3
    } else {
        -DEEP
    };
    Some(level + y)
}

/// Шаг тела: за стены не выйти, вдоль круглой стены скользим.
pub fn collide(from: Vec3, to: Vec3, r: f32) -> Vec3 {
    let Some(l) = local(from) else { return to };
    // У верхних ступеней держат парапеты.
    if l.y > -1.2 {
        return to;
    }
    let Some(site) = near(from) else { return to };
    let ok = |q: Vec2| fits(site.to_local(q), r);
    let (a, b) = (from.xz(), to.xz());
    if ok(b) || !ok(a) {
        return to;
    }
    let go = b - a;
    let q = [0.3f32, -0.3, 0.6, -0.6, 0.9, -0.9, 1.2, -1.2, 1.45, -1.45].into_iter().map(|t| a + Vec2::from_angle(t).rotate(go) * t.cos()).find(|q| ok(*q)).unwrap_or(a);
    Vec3::new(q.x, to.y, q.y)
}

/// Свод над точкой.
pub fn ceiling(p: Vec3) -> Option<f32> {
    let l = local(p)?;
    let level = near(p)?.level;
    let dome = ROOMS.iter().filter_map(|r| {
        let t = l.xz().distance(r.c) / r.r;
        (t <= 1.0).then(|| r.wall + r.rise * (1.0 - t * t).sqrt() - DEEP)
    });
    let y = dome.reduce(f32::max).unwrap_or(if l.z < TRENCH { return None } else if l.z < STAIR { ramp(l.z) + WALL + STAIR_HALF * 0.8 } else { WALL + HALF * 0.8 - DEEP });
    Some(level + y)
}

/// Темнота вокруг точки: 0 на улице, 1 внизу.
pub fn darkness(p: Vec3) -> f32 {
    local(p).map_or(0.0, |l| ((l.z - TRENCH + 1.0) / 9.0).clamp(0.0, 1.0))
}

/// Так глубоко, что поверхности не видно даже вдоль лестницы.
pub fn sealed(p: Vec3) -> bool {
    local(p).is_some_and(|l| l.z > 33.0)
}

/// Внутренность крепости: меш, свет и огни, видны у ворот и внутри.
#[derive(Component)]
pub struct Inner(pub Site);

pub fn show(player: Query<&Transform, With<Player>>, camera: Query<&GlobalTransform, With<PlayerCamera>>, mut q: Query<(&Inner, &mut Visibility)>) {
    if q.is_empty() {
        return;
    }
    let (Ok(p), Ok(c)) = (player.single(), camera.single()) else { return };
    for (i, mut v) in &mut q {
        let on = inside(p.translation) || inside(c.translation()) || i.0.pos.distance(p.translation.xz()) < 40.0;
        v.set_if_neq(if on { Visibility::Inherited } else { Visibility::Hidden });
    }
}

// ---------- модель ----------

/// Кладка: блоки рядами по поверхности `at(s, y, out)` (s — вдоль, y — вверх, out — отступ за стену),
/// швы тёмные. `hole(s, y)` — проём.
#[allow(clippy::too_many_arguments)]
fn masonry(g: &mut Geo, d: &mut Dice, len: f32, high: f32, long: f32, base: Rgb, at: &dyn Fn(f32, f32, f32) -> Vec3, hole: &dyn Fn(f32, f32) -> bool) {
    g.kind = Some(4);
    let rows = (high / 0.72).round().max(1.0);
    let n = (len / long).round().max(3.0);
    for j in 0..rows as usize {
        let (y0, y1) = (high * j as f32 / rows, high * (j + 1) as f32 / rows);
        let shift = if j % 2 == 0 { 0.0 } else { 0.5 };
        for i in 0..n as usize + (shift > 0.0) as usize {
            let s0 = ((i as f32 - shift) / n * len).max(0.0) + 0.022;
            let s1 = ((i as f32 + 1.0 - shift) / n * len).min(len) - 0.022;
            let jut = d.range(-0.05, 0.03);
            let col = shade(mix(base, DARK, d.range(0.0, 0.45)), d.range(0.82, 1.0));
            let fallen = d.next() < 0.018;
            if s1 - s0 < 0.1 || hole((s0 + s1) * 0.5, (y0 + y1) * 0.5) || fallen {
                continue;
            }
            g.surface(4, 2, false, |u, v| (at(s0 + (s1 - s0) * u, y0 + 0.02 + (y1 - y0 - 0.04) * v, jut), shade(col, 0.9 + 0.1 * v)));
        }
    }
    // Тёмная подложка за швами, в ней те же проёмы.
    let (nu, nv) = ((len / 0.45).ceil(), (high / 0.36).ceil());
    let joint = shade(DARK, 0.38);
    for j in 0..nv as usize {
        for i in 0..nu as usize {
            let (s, y) = (|t: f32| (i as f32 + t) / nu * len, |t: f32| (j as f32 + t) / nv * high);
            if hole(s(0.5), y(0.5)) {
                continue;
            }
            g.surface(2, 2, false, |u, v| (at(s(u), y(v), 0.1), joint));
        }
    }
    g.kind = None;
}

/// Арка хода: высота проёма на расстоянии `l` от оси.
fn arch(l: f32, half: f32) -> f32 {
    if l.abs() >= half { 0.0 } else { WALL + (half * half - l * l).sqrt() }
}

/// Проём в стене зала: точка `p` на круге, высота `y` над полом.
fn doorway(p: Vec2, y: f32) -> bool {
    HALLS.iter().any(|h| {
        let (lo, hi) = hall_rect(*h);
        let l = if hi.x - lo.x > hi.y - lo.y { p.y - (lo.y + hi.y) * 0.5 } else { p.x - (lo.x + hi.x) * 0.5 };
        in_rect(p, (lo, hi)) && y < arch(l, HALF)
    }) || (p.y < 25.0 && y < arch(p.x, STAIR_HALF))
}

/// Обрамление проёма: косяки и полукольцо. `tf` — середина порога, ось хода вдоль Z переноса.
fn frame(m: &mut Model, d: &mut Dice, tf: Transform, half: f32, signs: bool) {
    let r = half + 0.22;
    for s in [-1.0f32, 1.0] {
        let col = tint(d);
        m.body.at(tf, |g| {
            for k in 0..3 {
                block(g, Vec3::new(s * r, WALL * (k as f32 + 0.5) / 3.0, 0.0), Vec3::new(0.3, WALL / 6.0 - 0.012, 0.34), shade(col, 1.0 - 0.05 * k as f32));
            }
        });
    }
    ring(m, d, tf * Transform::from_xyz(0.0, WALL, 0.0).with_rotation(Quat::from_rotation_x(-FRAC_PI_2)), r, Vec2::new(0.34, 0.3), -FRAC_PI_2, FRAC_PI_2, 9, signs, |_| true);
}

/// Бронзовое кольцо, врезанное в пол или висящее.
fn band(g: &mut Geo, c: Vec3, r: f32, w: f32) {
    g.kind = Some(6);
    g.lathe(c, &[(r + w, -0.01), (r + w * 0.8, 0.014), (r - w * 0.8, 0.014), (r - w, -0.01)], (r * 10.0) as usize + 20, |_| BRONZE);
    g.kind = None;
}

/// Плиты пола кругами.
fn paving(g: &mut Geo, d: &mut Dice, c: Vec3, r: f32) {
    g.kind = Some(4);
    g.lathe(c, &[(r + 0.3, -0.03), (0.0, -0.03)], 40, |_| shade(DARK, 0.4));
    let rings = (r / 1.15).round();
    for j in 0..rings as usize {
        let (r0, r1) = (r * j as f32 / rings + 0.02, r * (j + 1) as f32 / rings - 0.02);
        let n = ((r0 + r1) * PI / 1.5).round().max(3.0);
        let off = d.range(0.0, TAU);
        for i in 0..n as usize {
            let (a0, a1) = (off + i as f32 / n * TAU, off + (i + 1) as f32 / n * TAU);
            let gap = 0.022 / ((r0 + r1) * 0.5);
            let col = shade(mix(PALE, DARK, d.range(0.25, 0.7)), d.range(0.8, 0.95));
            let y = d.range(-0.016, 0.0);
            g.surface(4, 2, true, |u, v| {
                let a = a0 + gap + (a1 - a0 - 2.0 * gap) * u;
                let r = r0 + (r1 - r0) * v;
                (c + Vec3::new(a.cos() * r, y, a.sin() * r), col)
            });
        }
    }
    g.kind = None;
}

/// Чаша на ножке с негаснущим светом.
fn brazier(m: &mut Model, at: Vec3, warm: bool, power: f32) {
    let g = &mut m.body;
    g.kind = Some(4);
    g.lathe(at, &[(0.34, 0.0), (0.36, 0.1), (0.16, 0.2), (0.12, 0.6), (0.2, 0.74), (0.44, 0.9), (0.5, 1.02), (0.45, 1.04), (0.3, 0.94), (0.0, 0.9)], 20, |k| if (2..=5).contains(&k) { PALE } else { DARK });
    g.kind = None;
    g.solid(at - Vec3::new(0.3, 0.0, 0.3), at + Vec3::new(0.3, 1.0, 0.3));
    let (c, l) = if warm { ([0.62, 0.34, 0.12], Color::srgb(1.0, 0.68, 0.36)) } else { (SIGN, SIGN_LIGHT) };
    m.glow.blob(at + Vec3::Y * 1.06, Vec3::new(0.24, 0.17, 0.24), c, 0.05, 1);
    m.lights.push((at + Vec3::Y * 1.7, l, power));
}

/// Корни, проросшие сквозь свод.
fn roots(g: &mut Geo, d: &mut Dice, at: Vec3, n: usize) {
    g.kind = Some(1);
    for _ in 0..n {
        let o = Vec2::from_angle(d.range(0.0, TAU)) * d.range(0.0, 0.8);
        let (len, a) = (d.range(0.8, 2.6), d.range(0.0, TAU));
        let pts: Vec<Vec3> = (0..=6).map(|i| {
            let t = i as f32 / 6.0;
            at + Vec3::new(o.x + (t * 4.0 + a).sin() * 0.16 * t, 0.3 - t * len, o.y + (t * 5.0 + a).cos() * 0.16 * t)
        }).collect();
        let c = shade([0.36, 0.26, 0.18], d.range(0.8, 1.15));
        for (i, w) in pts.windows(2).enumerate() {
            let r = |k: usize| 0.05 * (1.0 - k as f32 / 6.5);
            g.tube(w[0], w[1], r(i), r(i + 1), 6, c, None);
        }
    }
    g.kind = None;
}

/// Светящиеся грибы у стены.
fn mushrooms(m: &mut Model, d: &mut Dice, at: Vec3, n: usize) {
    for _ in 0..n {
        let p = at + Vec3::new(d.range(-0.5, 0.5), 0.0, d.range(-0.5, 0.5));
        let (h, r) = (d.range(0.1, 0.32), d.range(0.06, 0.13));
        m.body.tube(p, p + Vec3::Y * h, r * 0.28, r * 0.2, 7, [0.72, 0.70, 0.62], None);
        m.glow.lathe(p + Vec3::Y * h, &[(r, 0.0), (r * 0.85, r * 0.4), (r * 0.4, r * 0.7), (0.0, r * 0.76)], 10, |_| [0.07, 0.20, 0.17]);
    }
}

/// Обломки кладки на полу.
fn rubble(g: &mut Geo, d: &mut Dice, at: Vec3, n: usize) {
    for _ in 0..n {
        let o = Vec2::from_angle(d.range(0.0, TAU)) * d.range(0.0, 1.2);
        let h = Vec3::new(d.range(0.14, 0.4), d.range(0.1, 0.22), d.range(0.14, 0.3));
        let (col, y, a) = (tint(d), d.range(0.0, TAU), d.range(-0.3, 0.3));
        g.at(Transform::from_translation(at + Vec3::new(o.x, h.y * 0.8, o.y)).with_rotation(Quat::from_rotation_y(y) * Quat::from_rotation_x(a)), |g| block(g, Vec3::ZERO, h, shade(col, 0.85)));
    }
}

pub fn build(m: &mut Model, d: &mut Dice, _site: &Site) {
    gate(m, d);
    let mut i = Model::default();
    stair(&mut i, d);
    shell(&mut i, d);
    entry(&mut i, d);
    chasm(&mut i, d);
    ring_hall(&mut i, d);
    archive(&mut i, d);
    dwelling(&mut i, d);
    // Кладка — в общий список столкновений и вещей постройки, меш и свет — отдельно.
    m.body.solids.append(&mut i.body.solids);
    m.chests.append(&mut i.chests);
    m.reads.append(&mut i.reads);
    m.holos.append(&mut i.holos);
    m.pearls.append(&mut i.pearls);
    m.inner = Some(Box::new(i));
}

/// Ворота на поверхности: разомкнутое кольцо над лестницей, витые колонны, парапеты, мощёная площадка.
fn gate(m: &mut Model, d: &mut Dice) {
    let g = &mut m.body;
    paving(g, d, Vec3::new(0.0, 0.05, -4.3), 3.9);
    band(g, Vec3::new(0.0, 0.06, -4.3), 2.2, 0.05);
    // Парапеты вокруг траншеи и над порталом, у края местами обрушены.
    for s in [-1.0f32, 1.0] {
        for k in 0..8 {
            let z = 0.9 + k as f32 * 1.12;
            let h = [0.34, 0.5, 0.5, 0.22, 0.5, 0.42, 0.5, 0.5][(k + if s > 0.0 { 3 } else { 0 }) % 8];
            let c = tint(d);
            block(g, Vec3::new(s * 2.24, h - 0.3, z), Vec3::new(0.33, h + 0.2, 0.55), c);
            g.solid(Vec3::new(s * 2.24 - 0.33, -1.6, z - 0.57), Vec3::new(s * 2.24 + 0.33, 0.95, z + 0.57));
        }
    }
    for k in 0..4 {
        let c = tint(d);
        block(g, Vec3::new(-1.95 + k as f32 * 1.3, 0.15, TRENCH + 0.35), Vec3::new(0.64, 0.55, 0.34), c);
    }
    g.solid(Vec3::new(-2.6, -0.6, TRENCH + 0.02), Vec3::new(2.6, 0.95, TRENCH + 0.7));
    // Кольцо-врата: стоит над первой ступенью, правый верх выпал.
    let r = 2.7;
    ring(m, d, Transform::from_xyz(0.0, 1.9, 0.0).with_rotation(Quat::from_rotation_x(-FRAC_PI_2)), r, Vec2::new(0.45, 0.4), -FRAC_PI_2 - 0.75, FRAC_PI_2 + 0.75, 17, true, |k| !(11..=13).contains(&k));
    column(m, d, Vec3::new(-4.4, 0.0, -0.6), 4.6, 1.0);
    column(m, d, Vec3::new(4.4, 0.0, -0.6), 4.6, 0.5);
    column(m, d, Vec3::new(-4.0, 0.0, -6.8), 4.2, 0.25);
    column(m, d, Vec3::new(4.0, 0.0, -6.8), 4.2, 0.8);
    for (x, z) in [(3.6f32, 1.6f32), (-3.6, 4.0), (3.9, 6.6)] {
        rubble(&mut m.body, d, Vec3::new(x, 0.0, z), 5);
    }
    m.lights.push((Vec3::new(0.0, 2.0, -0.9), SIGN_LIGHT, 1.6));
    stele(m, d, Vec3::new(-2.9, 0.0, -3.0), PI + 0.5, 104);
}

/// Лестница вниз: ступени, стены траншеи, портал и наклонный свод.
fn stair(m: &mut Model, d: &mut Dice) {
    let g = &mut m.body;
    for k in 0..STEPS {
        let (z, y) = (k as f32 * STAIR / STEPS as f32, -DEEP * (k + 1) as f32 / STEPS as f32);
        let half = STAIR / STEPS as f32 * 0.5;
        let c = shade(mix(PALE, DARK, d.range(0.15, 0.5)), d.range(0.85, 1.0));
        // Середина ступени стёрта ногами: светлее.
        block(g, Vec3::new(0.0, y - 0.2, z + half), Vec3::new(STAIR_HALF + 0.05, 0.2, half + 0.02), c);
        g.solid(Vec3::new(-STAIR_HALF - 0.2, y - 0.5, z), Vec3::new(STAIR_HALF + 0.2, y, z + half * 2.0));
    }
    // Порог: без него между первой ступенью и площадкой ворот сквозь землю было видно небо.
    for k in 0..3 {
        let c = shade(mix(PALE, DARK, 0.2 + 0.1 * k as f32), 0.95);
        block(g, Vec3::new((k as f32 - 1.0) * 1.5, -0.42, -0.34), Vec3::new(0.745, 0.45, 0.36), c);
    }
    g.solid(Vec3::new(-2.25, -0.8, -0.7), Vec3::new(2.25, 0.03, 0.0));
    let base = mix(PALE, DARK, 0.3);
    for s in [-1.0f32, 1.0] {
        masonry(g, d, TRENCH, 6.0, 1.3, base, &|z, y, o| Vec3::new(s * (1.94 + o), y - 6.0, z), &|z, y| y - 6.0 < ramp(z) - 0.7);
    }
    // Наклонный ход под землёй: профиль «стена, полукруг, стена».
    let prof = 2.0 * WALL + PI * STAIR_HALF;
    let at = |z: f32, p: f32, o: f32| profile(p, STAIR_HALF, o) + Vec3::new(0.0, ramp(TRENCH + z) - 0.35, TRENCH + z);
    masonry(g, d, STAIR - TRENCH - 0.2, prof, 1.2, base, &at, &|_, _| false);
    // Стена портала над аркой.
    masonry(g, d, 4.4, 5.6, 1.1, base, &|x, y, o| Vec3::new(x - 2.2, y + ramp(TRENCH) - 0.2, TRENCH + 0.02 + o), &|x, y| y < arch(x - 2.2, STAIR_HALF) || y > 5.4 - 0.1);
    frame(m, d, Transform::from_xyz(0.0, ramp(TRENCH) - 0.1, TRENCH + 0.1), STAIR_HALF, true);
    for z in [12.5f32, 16.0] {
        frame(m, d, Transform::from_xyz(0.0, ramp(z) - 0.2, z), STAIR_HALF - 0.12, false);
        m.lights.push((Vec3::new(0.0, ramp(z) + 2.6, z), SIGN_LIGHT, 0.9));
    }
}

/// Сечение хода: путь `p` по стене, своду и другой стене → точка (z = 0), `o` — наружу.
fn profile(p: f32, half: f32, o: f32) -> Vec3 {
    let arc = PI * half;
    if p < WALL {
        Vec3::new(-half - o, p, 0.0)
    } else if p < WALL + arc {
        let a = PI - (p - WALL) / half;
        Vec3::new(a.cos() * (half + o), WALL + a.sin() * (half + o), 0.0)
    } else {
        Vec3::new(half + o, 2.0 * WALL + arc - p, 0.0)
    }
}

/// Стены, купола и полы залов, ходы между ними.
fn shell(m: &mut Model, d: &mut Dice) {
    let f = -DEEP;
    for (i, r) in ROOMS.iter().enumerate() {
        let len = TAU * r.r;
        let dir = |s: f32| Vec2::from_angle(s / r.r);
        let (low, base) = if i == CHASM { (PIT - DEEP, mix(PALE, DARK, 0.55)) } else { (0.0, mix(PALE, DARK, 0.25)) };
        let g = &mut m.body;
        masonry(
            g,
            d,
            len,
            r.wall + low,
            1.25,
            base,
            &|s, y, o| {
                let p = r.c + dir(s) * (r.r + o);
                Vec3::new(p.x, f - low + y, p.y)
            },
            &|s, y| doorway(r.c + dir(s) * r.r, y - low) && y > low,
        );
        // Купол: ряды сходятся к кольцу наверху.
        let top = 1.36f32;
        let arc = (r.r + r.rise) * 0.5 * FRAC_PI_2 * 1.15;
        masonry(
            g,
            d,
            len,
            arc,
            1.7,
            shade(base, 0.9),
            &|s, y, o| {
                let q = y / arc * top;
                let p = r.c + dir(s) * (r.r + o) * q.cos();
                Vec3::new(p.x, f + r.wall + (r.rise + o) * q.sin(), p.y)
            },
            &|_, _| false,
        );
        let eye = r.r * top.cos();
        let y = f + r.wall + r.rise * top.sin();
        g.lathe(Vec3::new(r.c.x, y, r.c.y), &[(eye + 0.1, 0.06), (0.0, 0.1)], 24, |_| shade(DARK, 0.25));
        g.kind = Some(6);
        g.lathe(Vec3::new(r.c.x, y, r.c.y), &[(eye + 0.12, 0.05), (eye + 0.1, -0.05), (eye - 0.06, -0.07), (eye - 0.1, 0.02)], 28, |_| BRONZE);
        // Знак в глазу купола смотрит вниз.
        if i < 5 {
            let face = Transform::from_xyz(r.c.x, y + 0.03, r.c.y).with_rotation(Quat::from_rotation_x(FRAC_PI_2));
            glyph(&mut m.glow, face, eye * 0.6, 40 + i as u64);
        }
        let g = &mut m.body;
        // Карниз под куполом.
        g.kind = Some(4);
        g.lathe(Vec3::new(r.c.x, f + r.wall, r.c.y), &[(r.r + 0.05, -0.2), (r.r - 0.12, -0.16), (r.r - 0.2, 0.0), (r.r - 0.12, 0.1), (r.r + 0.05, 0.12)], 56, |_| PALE);
        g.kind = None;
        let floor = if i == CHASM { -PIT } else { f };
        paving(g, d, Vec3::new(r.c.x, floor, r.c.y), r.r);
    }
    for h in HALLS {
        let (ra, rb) = (&ROOMS[h.0], &ROOMS[h.1]);
        let dir = (rb.c - ra.c).normalize();
        let edge = |r: &Room| (r.r * r.r - HALF * HALF).sqrt();
        let a = ra.c + dir * (edge(ra) - 0.05);
        let b = rb.c - dir * (edge(rb) - 0.05);
        let len = a.distance(b);
        let tf = Transform::from_xyz(a.x, f, a.y).with_rotation(Quat::from_rotation_y(dir.x.atan2(dir.y)));
        m.body.at(tf, |g| {
            masonry(g, d, len, 2.0 * WALL + PI * HALF, 1.3, mix(PALE, DARK, 0.4), &|z, p, o| profile(p, HALF, o) + Vec3::Z * z, &|_, _| false);
            // Пол: поперечные плиты.
            let n = (len / 0.9).round();
            for k in 0..n as usize {
                let c = shade(mix(PALE, DARK, d.range(0.3, 0.75)), d.range(0.8, 0.95));
                block(g, Vec3::new(0.0, -0.1, (k as f32 + 0.5) / n * len), Vec3::new(HALF + 0.1, 0.1, len / n * 0.5 - 0.012), c);
            }
        });
        // Обрамления у залов и рёбра внутри.
        frame(m, d, tf * Transform::from_xyz(0.0, 0.0, 0.12), HALF, true);
        frame(m, d, tf * Transform::from_xyz(0.0, 0.0, len - 0.12), HALF, true);
        let n = (len / 4.5).floor() as usize;
        for k in 1..n {
            frame(m, d, tf * Transform::from_xyz(0.0, 0.0, len * k as f32 / n as f32), HALF - 0.12, false);
        }
        m.lights.push((tf.transform_point(Vec3::new(0.0, 2.6, len * 0.5)), SIGN_LIGHT, 0.8));
    }
}

/// Прихожая: четыре колонны, знак на полу.
fn entry(m: &mut Model, d: &mut Dice) {
    let c = Vec3::new(0.0, -DEEP, 25.0);
    for (k, w) in [1.0f32, 1.0, 0.45, 1.0].into_iter().enumerate() {
        let a = (k as f32 + 0.5) * FRAC_PI_2;
        column(m, d, c + Vec3::new(a.cos(), 0.0, a.sin()) * 3.9, 3.9, w);
    }
    band(&mut m.body, c, 1.5, 0.06);
    glyph(&mut m.glow, Transform::from_translation(c + Vec3::Y * 0.012).with_rotation(Quat::from_rotation_x(-FRAC_PI_2)), 0.7, 77);
    m.lights.push((c + Vec3::Y * 1.6, SIGN_LIGHT, 1.8));
    roots(&mut m.body, d, c + Vec3::new(2.0, 4.4, -1.0), 7);
    rubble(&mut m.body, d, c + Vec3::new(-3.4, 0.0, -2.6), 6);
    mushrooms(m, d, c + Vec3::new(4.4, 0.0, 1.0), 8);
}

/// Зал провала: уступы у дверей, столб посередине, четыре моста (западный рухнул), лестница со дна.
fn chasm(m: &mut Model, d: &mut Dice) {
    let c = Vec3::new(0.0, -DEEP, 50.0);
    let down = PIT - DEEP;
    let r = ROOMS[CHASM].r;
    let g = &mut m.body;
    // Уступы: сегменты круга за хордой. `turn` — к какой двери.
    for (turn, chord) in [(0.0f32, 7.5f32), (PI, 7.5), (FRAC_PI_2, 9.5), (-FRAC_PI_2, 9.5)] {
        let tf = Transform::from_translation(c).with_rotation(Quat::from_rotation_y(turn));
        g.at(tf, |g| {
            let n = 14;
            let w = (r * r - chord * chord).sqrt();
            for k in 0..n {
                let (x0, x1) = (-w + k as f32 / n as f32 * 2.0 * w, -w + (k + 1) as f32 / n as f32 * 2.0 * w);
                let far = (r * r - ((x0 + x1) * 0.5).powi(2)).max(0.0).sqrt();
                // Верх — плиты, под ними отвесная кладка.
                let rows = ((far - chord) / 1.1).ceil().max(1.0);
                for j in 0..rows as usize {
                    let (z0, z1) = (chord + (far + 0.2 - chord) * j as f32 / rows, chord + (far + 0.2 - chord) * (j + 1) as f32 / rows);
                    let col = shade(mix(PALE, DARK, d.range(0.2, 0.65)), d.range(0.82, 0.98));
                    block(g, Vec3::new((x0 + x1) * 0.5, -0.2, (z0 + z1) * 0.5), Vec3::new((x1 - x0) * 0.5 - 0.012, 0.2, (z1 - z0) * 0.5 - 0.012), col);
                }
                g.solid(Vec3::new(x0, -down, chord), Vec3::new(x1, 0.0, far.max(chord + 0.3)));
            }
            masonry(g, d, 2.0 * w, down - 0.35, 1.3, mix(PALE, DARK, 0.6), &|s, y, o| Vec3::new(s - w, y - down, chord + 0.06 + o), &|_, _| false);
            // Бронзовый край.
            g.kind = Some(6);
            g.rbox_ex(Vec3::new(0.0, -0.02, chord - 0.01), Vec3::new(w - 0.3, 0.035, 0.03), 0.02, |_, _| BRONZE, 0.0, None);
            g.kind = None;
        });
    }
    // Столб: толстый витой ствол, на нём круглая площадка.
    g.at(Transform::from_translation(c - Vec3::Y * down).with_scale(Vec3::new(4.2, 1.0, 4.2)), |g| shaft(g, Vec3::ZERO, down - 0.5, 0.0, 1.0, PALE, 2.0));
    g.kind = Some(4);
    g.lathe(c, &[(1.5, -1.3), (1.9, -1.0), (2.9, -0.5), (3.2, -0.42), (3.2, -0.05), (3.15, 0.0), (0.0, 0.0)], 44, |k| if k < 3 { DARK } else { PALE });
    g.kind = None;
    for k in 0..10 {
        let x = -3.2 + k as f32 * 0.64;
        let z = (3.2f32 * 3.2 - (x + 0.32) * (x + 0.32)).max(0.0).sqrt();
        g.solid(c + Vec3::new(x, -0.5, -z), c + Vec3::new(x + 0.64, 0.0, z));
    }
    g.solid(c + Vec3::new(-1.3, -down, -1.3), c + Vec3::new(1.3, -0.4, 1.3));
    band(g, c + Vec3::Y * 0.005, 2.6, 0.06);
    band(g, c + Vec3::Y * 0.005, 1.1, 0.05);
    // Мосты: плиты на полуарке.
    for (turn, chord, gap) in [(0.0f32, 7.5f32, None), (PI, 7.5, None), (FRAC_PI_2, 9.5, None), (-FRAC_PI_2, 9.5, Some((4.6f32, 7.3f32)))] {
        let (a, b) = (3.0f32, chord + 0.1);
        g.at(Transform::from_translation(c).with_rotation(Quat::from_rotation_y(turn)), |g| {
            let n = ((b - a) / 0.6).round();
            for k in 0..n as usize {
                let z = a + (b - a) * (k as f32 + 0.5) / n;
                if gap.is_some_and(|(p, q)| z > p && z < q) {
                    continue;
                }
                // Снизу мост тоньше к середине.
                let t = (z - a) / (b - a) * 2.0 - 1.0;
                let h = 0.14 + 0.5 * t * t;
                let col = shade(mix(PALE, DARK, d.range(0.1, 0.5)), d.range(0.85, 1.0));
                let hz = (b - a) / n * 0.5;
                block(g, Vec3::new(0.0, -h, z), Vec3::new(1.15, h, hz - 0.01), col);
                g.solid(Vec3::new(-1.15, -2.0 * h, z - hz), Vec3::new(1.15, 0.0, z + hz));
                // Низкий бортик, местами сбит.
                for s in [-1.0f32, 1.0] {
                    if d.next() < 0.78 {
                        block(g, Vec3::new(s * 1.05, 0.13, z), Vec3::new(0.11, 0.15, hz - 0.015), shade(col, 0.95));
                    }
                }
            }
        });
    }
    // Лестница со дна к южному уступу: вдоль его стены с запада на восток.
    let n = 20;
    for k in 0..n {
        let run = 0.405;
        let (x, y) = (-9.3 + k as f32 * run, -down + down * (k + 1) as f32 / n as f32);
        let z = -6.8;
        let col = tint(d);
        block(g, c + Vec3::new(x + run * 0.5, y - 0.17, z), Vec3::new(run * 0.5 + 0.01, 0.17, 0.68), shade(col, 0.9));
        block(g, c + Vec3::new(x + run * 0.5, (y - 0.34 - down) * 0.5, z), Vec3::new(run * 0.5, (y - 0.34 + down).max(0.05) * 0.5, 0.6), shade(DARK, 0.9));
        g.solid(c + Vec3::new(x, -down, z - 0.75), c + Vec3::new(x + run, y, z + 0.68));
    }
    // Висячее кольцо-светильник на цепях, знаки смотрят вниз.
    let hang = c + Vec3::Y * 4.6;
    ring(m, d, Transform::from_translation(hang), 2.3, Vec2::new(0.16, 0.2), 0.0, 5.3, 15, true, |_| true);
    // Сквозь кольцо никто не ходит: коробки не нужны, но и не мешают.
    for k in 0..4 {
        let a = k as f32 * 1.3 + 0.2;
        let u = Vec3::new(a.sin(), 0.0, a.cos());
        m.body.tube(hang + u * 2.3, c + Vec3::Y * 7.4 + u * 0.8, 0.035, 0.035, 6, BRONZE, None);
    }
    m.lights.push((hang - Vec3::Y * 0.8, SIGN_LIGHT, 6.0));
    // Дно: рухнувшие плиты западного моста, вода-грибы, сундук того, кто сорвался.
    let low = c - Vec3::Y * down;
    rubble(&mut m.body, d, low + Vec3::new(-6.0, 0.0, 0.6), 9);
    rubble(&mut m.body, d, low + Vec3::new(5.2, 0.0, 5.0), 7);
    for (x, z) in [(6.0f32, -4.6f32), (-4.6, 5.6), (7.2, 3.4), (2.5, 6.0)] {
        mushrooms(m, d, low + Vec3::new(x, 0.0, z), 9);
    }
    m.lights.push((low + Vec3::new(5.0, 1.6, -3.0), Color::srgb(0.45, 1.0, 0.75), 2.2));
    m.lights.push((low + Vec3::new(-5.0, 1.6, 4.0), Color::srgb(0.45, 1.0, 0.75), 2.2));
    m.chests.push((low + Vec3::new(5.6, 0.0, -2.2), 1.1, vec![(Item::Ore(Mineral::Amethyst), 2), (Item::Ore(Mineral::Silver), 3), (Item::Coin, 6), (Item::IronIngot, 3), (Item::Rope, 3), (Item::Torch, 4)]));
    stele(m, d, low + Vec3::new(1.5, 0.0, 5.6), PI, 108);
    for (x, z, n) in [(-7.0f32, -6.0f32, 8), (6.4, 6.6, 9), (8.0, -3.0, 6)] {
        roots(&mut m.body, d, c + Vec3::new(x, 5.4, z), n);
    }
    for s in [-1.0f32, 1.0] {
        brazier(m, c + Vec3::new(s * 3.4, 0.0, -9.2), false, 1.6);
        brazier(m, c + Vec3::new(s * 3.4, 0.0, 9.2), false, 1.6);
    }
}

/// Зал кольца: колонны по кругу, посередине огромное разомкнутое кольцо и недостающий камень перед ним.
fn ring_hall(m: &mut Model, d: &mut Dice) {
    let c = Vec3::new(0.0, -DEEP, 80.0);
    for k in 0..12 {
        // Перед ходами (юг и запад) колонн нет: они стоят через 30° со сдвигом на 15°.
        let a = (k as f32 + 0.5) / 12.0 * TAU;
        column(m, d, c + Vec3::new(a.sin(), 0.0, a.cos()) * 7.9, 4.9, if k == 2 { 0.5 } else if k == 7 { 0.75 } else { 1.0 });
    }
    let g = &mut m.body;
    for rr in [3.0, 3.3, 6.4] {
        band(g, c, rr, 0.06);
    }
    // Помост с кольцом у дальней стены.
    g.kind = Some(4);
    g.lathe(c + Vec3::Z * 3.2, &[(3.0, 0.0), (3.0, 0.2), (2.95, 0.24), (2.9, 0.24), (0.0, 0.24)], 40, |_| PALE);
    g.kind = None;
    for k in 0..10 {
        let x = -3.0 + k as f32 * 0.6;
        let z = (9.0f32 - (x + 0.3) * (x + 0.3)).max(0.0).sqrt();
        g.solid(c + Vec3::new(x, 0.0, 3.2 - z), c + Vec3::new(x + 0.6, 0.24, 3.2 + z));
    }
    let r = 2.35;
    ring(m, d, Transform::from_translation(c + Vec3::new(0.0, 0.24 + r + 0.15, 3.6)).with_rotation(Quat::from_rotation_x(FRAC_PI_2)), r, Vec2::new(0.44, 0.34), 0.0, TAU, 22, true, |k| k != 13);
    // Последний камень стоит отдельно: кольцо не замкнули нарочно.
    let g = &mut m.body;
    g.kind = Some(4);
    g.lathe(c + Vec3::new(0.0, 0.0, -1.6), &[(0.62, 0.0), (0.66, 0.12), (0.46, 0.22), (0.4, 0.7), (0.56, 0.86), (0.6, 0.96), (0.0, 0.96)], 24, |k| if k < 3 { DARK } else { PALE });
    g.rbox_ex(c + Vec3::new(0.0, 1.32, -1.6), Vec3::new(0.32, 0.36, 0.3), 0.07, |_, n| shade(PALE, 0.9 + 0.1 * n.y), 0.0, None);
    g.kind = None;
    g.solid(c + Vec3::new(-0.5, 0.0, -2.1), c + Vec3::new(0.5, 1.65, -1.1));
    glyph(&mut m.glow, Transform::from_translation(c + Vec3::new(0.0, 1.32, -1.91)).with_rotation(Quat::from_rotation_y(PI)), 0.15, 5);
    m.lights.push((c + Vec3::new(0.0, 2.9, 2.4), SIGN_LIGHT, 5.0));
    m.lights.push((c + Vec3::new(0.0, 2.2, -2.8), SIGN_LIGHT, 1.8));
    stele(m, d, c + Vec3::new(2.4, 0.0, -2.2), PI + 0.4, 107);
    m.chests.push((c + Vec3::new(0.0, 0.24, 5.3), PI, vec![(Item::Ore(Mineral::Ruby), 1), (Item::Ore(Mineral::Lapis), 3), (Item::Ore(Mineral::Silver), 3), (Item::Pearl, 2), (Item::GoldIngot, 2), (Item::Coin, 8)]));
    for s in [-1.0f32, 1.0] {
        brazier(m, c + Vec3::new(s * 4.3, 0.0, 4.4), true, 2.2);
    }
    // За кольцом и сундуком, перед колоннами (текст между ними не помещался), — чужая вещь.
    super::holo::body(m, c + Vec3::new(0.0, 0.0, 6.75));
    roots(&mut m.body, d, c + Vec3::new(-4.5, 5.6, -3.0), 8);
    rubble(&mut m.body, d, c + Vec3::new(6.3, 0.0, 0.4), 7);
    mushrooms(m, d, c + Vec3::new(-6.6, 0.0, 6.0), 9);
}

/// Где на табличке архива знак в шапке (доля высоты от середины).
const HEAD: f32 = 0.385;

/// Врезанный текст таблички: у каждой свой вид письма (`k`) — сплошные строки, слова, столбцы, счёт
/// зарубками, рисунок с кольцом. `y0` — середина плиты, текст ниже шапки со знаком.
fn inscription(g: &mut Geo, d: &mut Dice, k: usize, y0: f32, tall: f32) {
    let ink = shade(DARK, 0.5);
    let cut = |g: &mut Geo, x0: f32, x1: f32, y: f32, h: f32| {
        g.rbox_ex(Vec3::new((x0 + x1) * 0.5, y, 0.112), Vec3::new((x1 - x0) * 0.5, h, 0.006), 0.004, |_, _| ink, 0.0, None);
    };
    let (top, low) = (y0 + tall * 0.27, y0 - tall * 0.37);
    // Слова разной длины от края до края.
    let words = |g: &mut Geo, d: &mut Dice, y: f32, x0: f32, x1: f32| {
        let mut x = x0;
        while x < x1 - 0.05 {
            let w = d.range(0.05, 0.22).min(x1 - x);
            cut(g, x, x + w, y, 0.013);
            // Над словом изредка надстрочный знак.
            if d.next() < 0.25 {
                cut(g, x + w * 0.4, x + w * 0.4 + 0.022, y + 0.034, 0.009);
            }
            x += w + d.range(0.035, 0.06);
        }
    };
    match k % 5 {
        // Абзацы: строки словами, между абзацами пусто, первая с отступом, последняя короткая.
        0 => {
            let n = 9;
            for row in 0..n {
                if row == 4 {
                    continue;
                }
                let y = top + (low - top) * row as f32 / (n - 1) as f32;
                let from = if row == 0 || row == 5 { -0.3 } else { -0.46 };
                let to = if row == 3 || row == n - 1 { d.range(-0.15, 0.15) } else { d.range(0.36, 0.46) };
                words(g, d, y, from, to);
            }
        }
        // Два столбца с чертой посередине.
        1 => {
            cut(g, -0.007, 0.007, (top + low) * 0.5, (top - low) * 0.5);
            for row in 0..8 {
                let y = top + (low - top) * row as f32 / 7.0;
                let (a, b) = (d.range(-0.2, -0.06), d.range(0.28, 0.46));
                words(g, d, y, -0.46, a);
                words(g, d, y, 0.06, b);
            }
        }
        // Счёт: зарубки пятёрками, пятая — перечёркивает.
        2 => {
            for row in 0..5 {
                let y = top + (low - top) * row as f32 / 4.0;
                for five in 0..if row == 4 { 2 } else { 4 } {
                    let x = -0.42 + five as f32 * 0.225;
                    for i in 0..4 {
                        cut(g, x + i as f32 * 0.04, x + i as f32 * 0.04 + 0.014, y, 0.042);
                    }
                    if row < 4 || five == 0 {
                        g.beam_to(Vec3::new(x - 0.02, y - 0.03, 0.113), Vec3::new(x + 0.155, y + 0.03, 0.113), 0.014, 0.012, ink);
                    }
                }
            }
        }
        // Рисунок: разомкнутое кольцо с волнами, под ним подпись.
        3 => {
            let c = Vec3::new(0.0, top - tall * 0.15, 0.113);
            for (r, a0) in [(0.27f32, 0.5f32), (0.17, 2.6)] {
                let arc: Vec<Vec3> = (0..=18).map(|i| c + (Vec2::from_angle(a0 + i as f32 / 18.0 * 5.3) * r).extend(0.0)).collect();
                g.rope(&arc, 0.011, ink);
            }
            let wave: Vec<Vec3> = (0..=12).map(|i| c + Vec3::new(-0.1 + i as f32 / 60.0, 0.022 * (i as f32 * 1.6).sin(), 0.0)).collect();
            g.rope(&wave, 0.01, ink);
            g.kind = Some(4);
            for row in 0..3 {
                let w = [0.34, 0.4, 0.2][row];
                words(g, d, low + 0.16 - row as f32 * 0.08, -w, w);
            }
        }
        // Столбцы знаков сверху вниз: крючки, точки и черты.
        _ => {
            for col in 0..6 {
                let x = -0.4 + col as f32 * 0.16;
                let n = 6 + (d.next() * 4.0) as usize;
                for i in 0..n {
                    let y = top - i as f32 * (top - low) / 9.0;
                    match (d.next() * 4.0) as usize {
                        0 => cut(g, x - 0.035, x + 0.035, y, 0.012),
                        1 => cut(g, x - 0.007, x + 0.007, y, 0.034),
                        2 => {
                            cut(g, x - 0.035, x + 0.02, y + 0.022, 0.01);
                            cut(g, x + 0.012, x + 0.026, y - 0.002, 0.03);
                        }
                        _ => cut(g, x - 0.014, x + 0.014, y, 0.014),
                    }
                }
            }
        }
    }
}

/// Архив: каменные таблички на полках-нишах вдоль стены, круглый стол.
fn archive(m: &mut Model, d: &mut Dice) {
    let c = Vec3::new(28.0, -DEEP, 50.0);
    for k in 0..13 {
        // Дверь на западе.
        let a = PI + (k as f32 + 1.4) / 14.8 * TAU;
        let u = Vec3::new(a.cos(), 0.0, a.sin());
        let tf = Transform::from_translation(c + u * 6.25).with_rotation(Quat::from_rotation_y((-u.x).atan2(-u.z)));
        let tall = d.range(1.7, 2.3);
        let fell = k == 4 || k == 9;
        let col = tint(d);
        let lay = if fell { tf * Transform::from_xyz(0.2, 0.12, 1.2).with_rotation(Quat::from_rotation_x(-FRAC_PI_2 + 0.06)) } else { tf };
        m.body.at(lay, |g| {
            g.kind = Some(4);
            let y0 = if fell { -0.8 } else { tall * 0.5 };
            g.rbox_ex(Vec3::Y * y0, Vec3::new(0.62, tall * 0.5, 0.11), 0.09, |_, n| shade(col, 0.9 + 0.1 * n.y), 0.0, None);
            inscription(g, d, k, y0, tall);
            g.kind = None;
            if !fell {
                g.solid(Vec3::new(-0.55, 0.0, -0.1), Vec3::new(0.55, tall, 0.1));
            }
        });
        if !fell && k % 2 == 0 {
            // Знак — в шапке плиты, врезан в её лицо (раньше висел над верхним краем).
            glyph(&mut m.glow, tf * Transform::from_xyz(0.0, tall * 0.5 + tall * HEAD, 0.112), 0.085, 300 + k as u64);
        }
    }
    let g = &mut m.body;
    g.kind = Some(4);
    g.lathe(c, &[(0.7, 0.0), (0.74, 0.1), (0.4, 0.2), (0.36, 0.6), (1.2, 0.74), (1.5, 0.78), (1.52, 0.88), (1.46, 0.92), (0.0, 0.92)], 34, |k| if k < 3 { DARK } else { PALE });
    g.kind = None;
    g.solid(c - Vec3::new(1.1, 0.0, 1.1), c + Vec3::new(1.1, 0.92, 1.1));
    // На столе чаша света, разложенные таблички и кувшинчик.
    for (x, z, a) in [(-0.8f32, 0.3f32, 0.3f32), (0.5, -0.85, 1.2), (0.75, 0.6, -0.7)] {
        g.at(Transform::from_translation(c + Vec3::new(x, 0.95, z)).with_rotation(Quat::from_rotation_y(a)), |g| block(g, Vec3::ZERO, Vec3::new(0.24, 0.03, 0.17), shade(PALE, 0.95)));
    }
    jar(g, c + Vec3::new(-0.4, 0.92, -0.8), 0.28, [0.44, 0.50, 0.48]);
    // «Глаз Морей» (`pearls`) со своим светом; общий свет слабее: без Глаза в архиве сумрачно.
    m.pearls.push((c + Vec3::Y * 1.14, Item::SeaEye, 0.2));
    m.lights.push((c + Vec3::Y * 2.4, Color::srgb(1.0, 0.72, 0.42), 1.4));
    band(&mut m.body, c, 3.4, 0.05);
    stele(m, d, c + Vec3::new(2.9, 0.0, 2.6), -2.3, 105);
    m.chests.push((c + Vec3::new(4.5, 0.0, 0.0), -FRAC_PI_2, vec![(Item::Ore(Mineral::Lapis), 3), (Item::Ore(Mineral::Silver), 3), (Item::Coin, 6), (Item::Pearl, 1), (Item::Glass, 4), (Item::Charcoal, 5)]));
}

/// Жилой зал: каменные ложа с истлевшими подстилками, очаг, кувшины.
fn dwelling(m: &mut Model, d: &mut Dice) {
    let c = Vec3::new(-28.0, -DEEP, 50.0);
    for k in 0..6 {
        // Двери на востоке (0) и на юге по z (+π/2).
        let a = [0.75f32, 2.35, 2.95, 3.6, 4.3, 5.2][k];
        let u = Vec3::new(a.cos(), 0.0, a.sin());
        let tf = Transform::from_translation(c + u * 5.1).with_rotation(Quat::from_rotation_y((-u.x).atan2(-u.z)));
        let cloth = [[0.42, 0.34, 0.28], [0.30, 0.42, 0.42], [0.46, 0.40, 0.28]][k % 3];
        let col = tint(d);
        m.body.at(tf, |g| {
            block(g, Vec3::new(0.0, 0.2, 0.0), Vec3::new(0.56, 0.22, 1.0), col);
            block(g, Vec3::new(0.0, 0.48, -0.82), Vec3::new(0.4, 0.09, 0.16), shade(DARK, 1.1));
            g.kind = Some(2);
            if k != 3 {
                g.surface(9, 9, true, |u, v| (Vec3::new((u - 0.5) * 1.14, 0.44 + 0.02 * (u * 12.0 + v * 7.0).sin() - 0.2 * ((u - 0.5).abs() * 2.0).powi(8), (v - 0.5) * 1.3 + 0.2), shade(cloth, 0.8 + 0.2 * v)));
            }
            g.kind = None;
            g.solid(Vec3::new(-0.5, 0.0, -0.95), Vec3::new(0.5, 0.42, 0.95));
        });
    }
    // Очаг: кольцо камней, зола, котёл.
    let g = &mut m.body;
    for k in 0..10 {
        let a = k as f32 / 10.0 * TAU;
        let col = tint(d);
        g.at(Transform::from_translation(c + Vec3::new(a.cos() * 0.95, 0.12, a.sin() * 0.95)).with_rotation(Quat::from_rotation_y(-a)), |g| block(g, Vec3::ZERO, Vec3::new(0.2, 0.16, 0.26), shade(col, 0.8)));
    }
    g.blob(c, Vec3::new(0.78, 0.1, 0.78), [0.22, 0.21, 0.21], 0.08, 5);
    g.solid(c - Vec3::new(0.95, 0.0, 0.95), c + Vec3::new(0.95, 0.26, 0.95));
    g.kind = Some(3);
    g.lathe(c + Vec3::new(0.1, 0.1, 0.0), &[(0.0, 0.0), (0.22, 0.02), (0.33, 0.16), (0.34, 0.34), (0.3, 0.42), (0.34, 0.46), (0.3, 0.44), (0.0, 0.2)], 18, |_| [0.36, 0.30, 0.22]);
    g.kind = None;
    for (x, z, h) in [(4.6f32, -3.6f32, 0.7f32), (4.2, -4.2, 0.52), (3.5, 4.9, 0.6), (-1.9, -0.6, 0.34), (1.7, -1.4, 0.3)] {
        let col = shade([0.46, 0.52, 0.49], d.range(0.85, 1.1));
        jar(g, c + Vec3::new(x, 0.0, z), h, col);
        if h > 0.5 {
            g.solid(c + Vec3::new(x - 0.2, 0.0, z - 0.2), c + Vec3::new(x + 0.2, h, z + 0.2));
        }
    }
    brazier(m, c + Vec3::new(2.6, 0.0, 2.6), true, 2.8);
    brazier(m, c + Vec3::new(-2.8, 0.0, -2.4), true, 2.0);
    stele(m, d, c + Vec3::new(3.0, 0.0, -2.6), -0.9, 106);
    m.chests.push((c + Vec3::new(-2.4, 0.0, 2.2), 2.3, vec![(Item::Bread, 2), (Item::WheatSeeds, 8), (Item::Ore(Mineral::Amethyst), 3), (Item::Rope, 3), (Item::Coin, 6), (Item::Torch, 6), (Item::Ore(Mineral::Gold), 3)]));
    mushrooms(m, d, c + Vec3::new(-5.6, 0.0, 2.6), 8);
    roots(&mut m.body, d, c + Vec3::new(1.0, 4.4, 3.0), 6);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::structures::{collide as boxes, models, to_world};
    use crate::world::terrain;

    /// Тело идёт по точкам плана как игрок: стены крепости, коробки, шаг на ступень, падение.
    fn walk(site: &Site, from: Vec3, to: &[Vec2]) -> Vec3 {
        let mut p = to_world(site, from);
        let mut vy = 0.0f32;
        let mut on = true;
        for t in to {
            let goal = site.to_world(*t);
            for _ in 0..900 {
                let go = goal - p.xz();
                if go.length() < 0.15 && on {
                    break;
                }
                let dt = 1.0 / 60.0;
                vy -= 25.0 * dt;
                let v = go.normalize_or_zero() * (go.length() / dt).min(4.0);
                let want = p + Vec3::new(v.x, vy, v.y) * dt;
                let m = boxes::step(p, want, 0.3, 1.75, on);
                let mut q = collide(p, m.pos, 0.3);
                let g = crate::camp::mine::terrain_ground(q.with_y(p.y)).max(m.floor.unwrap_or(f32::MIN));
                if q.y <= g || (on && q.y - g < 0.4) {
                    q.y = g;
                    vy = 0.0;
                    on = true;
                } else {
                    on = false;
                }
                p = q;
            }
        }
        let l = site.to_local(p.xz());
        Vec3::new(l.x, p.y - site.level, l.y)
    }

    #[test]
    fn fortress_is_walkable_everywhere_and_has_a_way_out_of_the_pit() {
        let _seed = terrain::lock_seed(12345);
        let site = sites::all().into_iter().find(|s| s.kind == Kind::Fort).expect("крепость есть");
        let m = models::build(&site);
        boxes::register(site.id, m.body.solids.iter().map(|(a, b)| {
            let (a, b) = (to_world(&site, *a), to_world(&site, *b));
            (a.min(b), a.max(b))
        }).collect());
        let v = Vec2::new;
        let start = Vec3::new(0.0, 0.1, -3.0);
        let down = walk(&site, start, &[v(0.0, 25.0)]);
        let hall = walk(&site, down, &[v(0.0, 36.0), v(0.0, 48.0)]);
        let far = walk(&site, hall, &[v(0.0, 60.0), v(0.0, 74.0)]);
        let west = walk(&site, far, &[v(-4.0, 79.9), v(-28.0, 80.0), v(-28.0, 53.0)]);
        let east = walk(&site, hall, &[v(0.5, 50.0), v(24.5, 50.0)]);
        // Шаг с западного обрыва: упали на дно, по лестнице вернулись и вышли на улицу.
        let pit = walk(&site, hall, &[v(0.0, 50.0), v(-6.0, 50.0)]);
        let back = walk(&site, pit, &[v(-9.6, 46.0), v(-9.6, 43.3), v(-1.6, 43.3), v(-1.2, 41.0)]);
        let out = walk(&site, back, &[v(0.0, 40.0), v(0.0, 25.0), v(0.0, -4.0)]);
        // Сквозь стену зала не выйти.
        let wall = walk(&site, down, &[v(9.0, 25.0)]);
        let chests: Vec<_> = m.chests.iter().map(|(at, _, _)| {
            let (lo, hi) = (*at + Vec3::new(-0.3, 0.2, -0.3), *at + Vec3::new(0.3, 0.6, 0.3));
            (*at, m.body.solids.iter().any(|b| b.0.cmplt(hi).all() && b.1.cmpgt(lo).all()))
        }).collect();
        boxes::register(site.id, vec![(Vec3::splat(-1e6), Vec3::splat(-1e6 + 0.1))]);
        let at = |p: Vec3, x: f32, y: f32, z: f32| p.distance(Vec3::new(x, y, z)) < 0.7;
        assert!(at(down, 0.0, -DEEP, 25.0), "вниз: {down}");
        assert!(at(hall, 0.0, -DEEP, 48.0), "мост: {hall}");
        assert!(at(far, 0.0, -DEEP, 74.0), "зал кольца: {far}");
        assert!(at(west, -28.0, -DEEP, 53.0), "жилой: {west}");
        assert!(at(east, 24.5, -DEEP, 50.0), "архив: {east}");
        assert!(pit.y < -PIT + 1.5, "не упал: {pit}");
        assert!(at(back, -1.2, -DEEP, 41.0), "со дна не поднялся: {pit} -> {back}");
        assert!(at(out, 0.0, 0.0, -4.0), "наружу не вышел: {out}");
        assert!(wall.x < 5.5, "вышел в камень: {wall}");
        assert!(chests.iter().all(|c| !c.1), "сундук в камне: {chests:?}");
    }

    #[test]
    fn surface_above_the_fortress_is_ordinary_ground() {
        for seed in [0u32, 1, 7, 12345, 1545077405, 99] {
            let _seed = terrain::lock_seed(seed);
            let list: Vec<Site> = sites::all().into_iter().filter(|s| s.kind == Kind::Fort).collect();
            assert_eq!(list.len(), 1, "зерно {seed}");
            let s = list[0];
            println!("зерно {seed}: крепость {} уровень {:.1} поворот {}", s.pos, s.level, s.turn);
            assert!(s.level - PIT - 1.0 > crate::camp::mine::MINE_TOP, "задевает шахту");
            for (l, roof) in roof_probes() {
                let w = s.to_world(l);
                let y = terrain::surface_y(w.x, w.y);
                assert!(y > s.level + roof + 1.2, "зерно {seed}: свод у {l} торчит");
                assert!(!inside(Vec3::new(w.x, y + 0.05, w.y)), "на земле над {l}");
                assert!(sites::no_dig(w.x, w.y));
            }
            assert!(darkness(s.origin() + s.rot() * Vec3::new(0.0, -11.0, 50.0)) >= 1.0 && darkness(s.origin() + Vec3::Y) == 0.0);
        }
    }
}
