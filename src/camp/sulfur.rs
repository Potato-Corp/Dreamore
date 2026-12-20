//! Серные реки (docs/archive/AMBER_SULFUR.md, этап 5, переделка 2026-11-29): в каждой серной зоне река
//! серного пара. Это не картинка на полу, а густой светящийся газ: несколько вложенных оболочек
//! над руслом, плотность пара в шейдере `sulfur_vapor.wesl` бежит по течению.
//!
//! Река начинается из стены главной пещеры или из обрыва над ямой (выбор по зерну зоны), стекает
//! по полу, с обрывов падает «водопадом» пара (под ним лужица), пересекает яму и падает на
//! террасу, где разливается озером. Из рек и озёр поднимаются пузырьки и пар.
//! Кто стоит в паре, получает урон и тошноту (`effects::EffectKind::Nausea`, экран качается).
//! Реки строятся заново, когда меняются серные зоны (`mine::zones_rev`, новый мир).

use super::mine;
use super::underground::{MineLight, MineState};
use crate::effects::{ActiveEffects, EffectKind};
use crate::player::Player;
use crate::survival::{Damage, DamageCause};
use bevy::asset::RenderAssetUsages;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;

/// Полуширина реки на полу и в падении, м.
const HALF_W: f32 = 0.6;
const FALL_HALF_W: f32 = 0.42;
/// Оболочек пара над руслом.
pub const SHELLS: usize = 4;
/// Радиус лужицы под водопадом и озера на террасе, м.
const SPLASH: f32 = 1.3;
const LAKE: f32 = 2.3;
/// Урон за такт и такт, с: 4 в секунду (из 120 здоровья).
const DAMAGE: f32 = 2.0;
const TICK: f32 = 0.5;
/// Сколько секунд тошнит после выхода из пара.
/// Тошнота после выхода из пара: от 7 с (задел) до 10 с (долго стоял), просьба 2026-12-04.
const NAUSEA_MIN: f32 = 7.0;
const NAUSEA_MAX: f32 = 10.0;

fn nausea_secs(stood: f32) -> f32 {
    NAUSEA_MIN + (NAUSEA_MAX - NAUSEA_MIN) * (stood / 6.0).clamp(0.0, 1.0)
}
/// Скорость течения пара, м/с.
const FLOW: f32 = 0.9;
/// Пузырьков и клубов пара на реку.
const BUBBLES: usize = 26;
const STEAM: usize = 12;
/// Дальше этого пузырьки и пар не двигаются, м.
const PUFF_FAR: f32 = 45.0;

/// Река: точки русла и длина до каждой. `fall[i]` — отрезок от точки i к следующей в воздухе
/// (исток из стены или падение с обрыва).
#[derive(Clone, Debug, Default)]
pub struct Stream {
    pub points: Vec<Vec3>,
    pub fall: Vec<bool>,
    lengths: Vec<f32>,
    /// Лужи и озёра: середина (поверхность) и радиус.
    pub pools: Vec<(Vec3, f32)>,
    /// Исток в стене пещеры (иначе — в обрыве над ямой).
    #[allow(dead_code)]
    pub from_wall: bool,
}

impl Stream {
    fn total(&self) -> f32 {
        self.lengths.last().copied().unwrap_or(0.0)
    }

    /// Точка на расстоянии `s` от истока.
    fn at(&self, s: f32) -> Vec3 {
        let i = self.lengths.partition_point(|l| *l < s).clamp(1, self.points.len().max(2) - 1);
        let (l0, l1) = (self.lengths[i - 1], self.lengths[i]);
        let t = if l1 > l0 { ((s - l0) / (l1 - l0)).clamp(0.0, 1.0) } else { 0.0 };
        self.points[i - 1].lerp(self.points[i], t)
    }

    /// Стоит ли игрок в паре: в реке, под водопадом или в озере.
    pub fn touches(&self, feet: Vec3) -> bool {
        let wet = |y: f32| feet.y > y - 0.5 && feet.y < y + 0.7;
        if self.pools.iter().any(|(c, r)| c.xz().distance(feet.xz()) < *r && wet(c.y)) {
            return true;
        }
        self.points.windows(2).any(|w| {
            let (a, b) = (w[0], w[1]);
            let ab = (b - a).xz();
            if ab.length_squared() < 0.04 {
                // Отвесное падение: столб пара.
                return a.xz().distance(feet.xz()) < FALL_HALF_W + 0.15 && feet.y > a.y.min(b.y) - 0.5 && feet.y < a.y.max(b.y) + 0.2;
            }
            let t = ((feet.xz() - a.xz()).dot(ab) / ab.length_squared()).clamp(0.0, 1.0);
            let f = a.lerp(b, t);
            f.xz().distance(feet.xz()) < HALF_W + 0.15 && wet(f.y)
        })
    }
}

/// Детерминированное число 0..1 от точки.
fn hash01(v: Vec3, k: f32) -> f32 {
    ((v.x * 12.9898 + v.z * 78.233 + v.y * 4.17 + k * 37.719).sin() * 43758.547).fract().abs()
}

/// Струя, прилипшая к стене (2026-12-10: раньше висела в воздухе жёсткой трубой в 30 см от
/// обрыва). От `y0` вниз до `y1` шагами по 0,2 м: на каждой высоте ищем поверхность камня
/// у края `edge` (идём из глубины по `dir`, пока камень) и ставим точку в 6 см от неё.
/// Смещения сглажены, чтобы струя не дёргалась на неровностях стены.
fn hug(edge: Vec3, dir: Vec3, y0: f32, y1: f32) -> Vec<Vec3> {
    let mut out = Vec::new();
    let steps = ((y0 - y1) / 0.2).ceil().max(1.0) as usize;
    let mut prev: Option<f32> = None;
    for i in 0..=steps {
        let y = y0 + (y1 - y0) * i as f32 / steps as f32;
        let mut s = -0.6f32;
        while s < 1.5 && mine::solid((edge + dir * s).with_y(y)) {
            s += 0.04;
        }
        // Стены нет на этой высоте (ниша) — держимся прежнего отступа, не втягиваемся внутрь.
        let s = if s <= -0.59 { prev.unwrap_or(0.16) } else { s + 0.06 };
        let mut s = prev.map_or(s, |p| p * 0.45 + s * 0.55).max(prev.map_or(f32::MIN, |p| p - 0.15));
        // Сглаживание не должно заводить в камень: тогда наружу до свободного места.
        while s < 2.0 && (mine::solid((edge + dir * s).with_y(y)) || mine::solid((edge + dir * s).with_y(y + 0.1))) {
            s += 0.04;
        }
        prev = Some(s);
        out.push((edge + dir * s).with_y(y));
    }
    out
}

/// Сборка русла.
struct Route<'a, F: Fn(Vec3) -> f32> {
    floor: &'a F,
    points: Vec<Vec3>,
    fall: Vec<bool>,
    pools: Vec<(Vec3, f32)>,
    wobble: u32,
}

impl<F: Fn(Vec3) -> f32> Route<'_, F> {
    fn push(&mut self, p: Vec3, fall: bool) {
        self.points.push(p);
        self.fall.push(fall);
    }

    /// Пол под точкой, ищется чуть выше уровня `y`.
    fn floor_at(&self, q: Vec3, y: f32) -> f32 {
        (self.floor)(q.with_y(y + 0.8))
    }

    /// По полу от последней точки к `to` (по горизонтали). Ступень вниз больше 0,6 м — обрыв:
    /// пар переваливает через край и падает. Подъём больше метра — стена, дальше не течём.
    fn walk(&mut self, to: Vec3) {
        let Some(&start) = self.points.last() else {
            return;
        };
        let delta = (to - start).with_y(0.0);
        let len = delta.length();
        if len < 0.1 {
            return;
        }
        let dir = delta / len;
        let side = Vec3::new(-dir.z, 0.0, dir.x);
        let steps = (len / 0.3).ceil() as usize;
        let mut y = start.y - 0.03;
        let mut base = start.with_y(0.0);
        let mut done = 0.0;
        for i in 1..=steps {
            let t = i as f32 / steps as f32;
            let along = len * t - done;
            let q = base + dir * along;
            let g = self.floor_at(q, y);
            if g < y - 0.6 {
                // Край: губа на краю, клуб над пустотой, отвесно вниз до пола.
                let lip = (q - dir * 0.15).with_y(y + 0.03);
                let land = self.floor_at(q + dir * 0.3, y - 0.4);
                // Перевалив через губу, пар стекает по стене обрыва, а не падает трубой в воздухе.
                let sheet = hug(q - dir * 0.15, dir, y - 0.08, land + 0.18);
                let Some(&low) = sheet.last() else { break };
                // Пол — прямо под подножием (стена могла увести струю дальше от края).
                let land = self.floor_at(low + dir * 0.3, y - 0.4);
                let foot = (low + dir * 0.3).with_y(land + 0.03);
                // Край косо к стене: пар ушёл бы в камень — река тут кончается.
                if [lip, foot].iter().any(|p| mine::solid(*p + Vec3::Y * 0.1)) {
                    break;
                }
                self.push(lip, true);
                for p in sheet {
                    self.push(p, true);
                }
                self.push(foot, false);
                self.pools.push((foot.with_y(land + 0.04), SPLASH));
                y = land;
                base = foot.with_y(0.0);
                done = len * t + 0.3;
                continue;
            }
            if g > y + 1.0 {
                break;
            }
            y = g;
            self.wobble += 1;
            let wob = (self.wobble as f32 * 0.45).sin() * 0.25 * (t * std::f32::consts::PI).sin();
            let p = q + side * wob;
            let mut at = p.with_y(self.floor_at(p, y) + 0.03);
            // Покачивание русла не должно заводить пар в стену; упёрлись прямо — река кончилась.
            // У края обрыва покачивание может вынести точку за губу: тогда без покачивания.
            let floating = |at: Vec3| (self.floor)(at + Vec3::Y) < at.y - 0.3;
            if mine::solid(at + Vec3::Y * 0.1) || floating(at) {
                at = q.with_y(g + 0.03);
                if mine::solid(at + Vec3::Y * 0.1) {
                    break;
                }
                if floating(at) {
                    continue;
                }
            }
            self.push(at, false);
        }
    }
}

/// Русло реки зоны.
pub fn stream_of(z: &mine::SulfurZone, floor: impl Fn(Vec3) -> f32) -> Stream {
    let d = (z.pit - z.center).with_y(0.0).normalize_or(Vec3::X);
    // Спуск для ходьбы — с одной стороны, терраса — с другой; река течёт со стороны террасы.
    let off = (z.ledge - z.pit).with_y(0.0);
    let toward_ledge = (off - d * off.dot(d)).normalize_or(Vec3::new(-d.z, 0.0, d.x));
    let a = z.center + toward_ledge * z.w * 0.2;
    let cy = floor(a + Vec3::Y);
    let from_wall = hash01(z.center, 1.0) < 0.5;
    let mut r = Route { floor: &floor, points: Vec::new(), fall: Vec::new(), pools: Vec::new(), wobble: 0 };
    let mut started = false;
    if from_wall {
        // Ищем заднюю стену пещеры на высоте 1,5 м.
        let wall = (1..80).map(|i| i as f32 * 0.2).find(|s| mine::solid((a - d * *s).with_y(cy + 1.5)));
        if let Some(s) = wall.filter(|s| *s > 2.0) {
            // Начало трубы пара спрятано в камне: пар выходит прямо из стены.
            // Устье — первая свободная от камня точка, если идти из глубины стены наружу.
            let y = cy + 1.5;
            let mut face = a - d * s;
            while (mine::solid(face.with_y(y)) || mine::solid(face.with_y(y + 0.1))) && face.distance(a) > 1.0 {
                face += d * 0.05;
            }
            face += d * 0.05;
            r.push((face - d * 0.8).with_y(y), true);
            r.push(face.with_y(y), true);
            // Из устья — сразу вниз по стене до пола (раньше висел дугой в воздухе).
            let g = floor(face.with_y(cy + 1.0) + d * 0.4);
            for p in hug(face - d * 0.1, d, y - 0.12, g + 0.18) {
                r.push(p, true);
            }
            let low = *r.points.last().unwrap_or(&face);
            let g = floor((low + d * 0.3).with_y(cy + 1.0));
            let foot = (low + d * 0.3).with_y(g);
            r.push(foot.with_y(g + 0.03), false);
            r.pools.push((foot.with_y(g + 0.04), SPLASH));
            started = true;
        }
    }
    if !started {
        // Исток в обрыве: находим край пола пещеры по пути к яме, пар бьёт из стены обрыва.
        let edge = (1..120).map(|i| i as f32 * 0.15).find(|s| floor((a + d * *s).with_y(cy + 1.0)) < cy - 1.0);
        let s = edge.unwrap_or(z.w * 0.7);
        let below = floor((a + d * (s + 0.4)).with_y(cy + 1.0));
        let mut face = a + d * (s + 0.1);
        let h = below + (cy - below) * 0.55;
        while mine::solid(face.with_y(h)) && face.distance(a) < s + 2.0 {
            face += d * 0.1;
        }
        r.push((face - d * 0.7).with_y(h), true);
        r.push(face.with_y(h), true);
        let g = floor((face + d * 0.4).with_y(h));
        for p in hug(face - d * 0.1, d, h - 0.12, g + 0.18) {
            r.push(p, true);
        }
        let low = *r.points.last().unwrap_or(&face);
        let g = floor((low + d * 0.3).with_y(h));
        let foot = (low + d * 0.3).with_y(g);
        r.push(foot.with_y(g + 0.03), false);
        r.pools.push((foot.with_y(g + 0.04), SPLASH));
    }
    r.walk(z.pit + toward_ledge * z.pit_w * 0.15);
    r.walk(z.ledge);
    // Озеро на террасе; лужицы, которые в него попали, не нужны.
    let lake_y = floor(z.ledge + Vec3::Y * 1.0) + 0.04;
    let lake = z.ledge.with_y(lake_y);
    r.pools.retain(|(c, _)| c.xz().distance(lake.xz()) > LAKE || (c.y - lake.y).abs() > 0.5);
    r.pools.push((lake, LAKE));
    let mut lengths = vec![0.0];
    for w in r.points.windows(2) {
        lengths.push(lengths.last().copied().unwrap_or(0.0) + w[0].distance(w[1]));
    }
    Stream { points: r.points, fall: r.fall, lengths, pools: r.pools, from_wall: started }
}

/// Все реки зоны: главная (`stream_of`) и ещё три из других стен пещеры (просьба 2026-12-04:
/// «4 реки вместо 1»). Боковые текут к яме и падают в неё, на дне — лужа.
pub fn streams_of(z: &mine::SulfurZone, floor: impl Fn(Vec3) -> f32) -> Vec<Stream> {
    let mut out = vec![stream_of(z, &floor)];
    out.extend((1..4).filter_map(|k| side_stream(z, &floor, k)));
    out
}

fn side_stream(z: &mine::SulfurZone, floor: &impl Fn(Vec3) -> f32, k: usize) -> Option<Stream> {
    let d = (z.pit - z.center).with_y(0.0).normalize_or(Vec3::X);
    let side = Vec3::new(-d.z, 0.0, d.x);
    let out = Quat::from_rotation_y([0.0, 1.9, -1.9, std::f32::consts::PI][k]) * d;
    let a = z.center + out * z.w * 0.3;
    let cy = floor(a + Vec3::Y);
    let y = cy + 1.4 + 0.2 * k as f32;
    let s = (1..120).map(|i| i as f32 * 0.2).find(|s| mine::solid((a + out * *s).with_y(y)))?;
    if s < 1.0 {
        return None;
    }
    let mut r = Route { floor, points: Vec::new(), fall: Vec::new(), pools: Vec::new(), wobble: k as u32 * 17 };
    let inward = -out;
    let mut face = a + out * s;
    while (mine::solid(face.with_y(y)) || mine::solid(face.with_y(y + 0.1))) && face.distance(a) > 1.0 {
        face += inward * 0.05;
    }
    face += inward * 0.05;
    // Исток в толще камня: у тонкой перегородки за ней пустота — оттуда реку не пускаем.
    if !mine::solid((face - inward * 0.8).with_y(y)) {
        return None;
    }
    r.push((face - inward * 0.8).with_y(y), true);
    r.push(face.with_y(y), true);
    let g = floor((face + inward * 0.45).with_y(cy + 1.0));
    for p in hug(face - inward * 0.1, inward, y - 0.12, g + 0.18) {
        r.push(p, true);
    }
    let low = *r.points.last().unwrap_or(&face);
    let g = floor((low + inward * 0.3).with_y(cy + 1.0));
    let foot = (low + inward * 0.3).with_y(g);
    r.push(foot.with_y(g + 0.03), false);
    r.pools.push((foot.with_y(g + 0.04), SPLASH));
    // К краю ямы, каждая к своему месту, и вниз.
    let to = z.pit + side * z.pit_w * [0.0, 0.5, -0.5, 0.15][k];
    r.walk(to);
    let end = *r.points.last()?;
    r.pools.push((end.with_y(floor(end + Vec3::Y * 0.8) + 0.04), SPLASH * 1.2));
    if r.points.len() < 6 {
        return None;
    }
    let mut lengths = vec![0.0];
    for w in r.points.windows(2) {
        lengths.push(lengths.last().copied().unwrap_or(0.0) + w[0].distance(w[1]));
    }
    Some(Stream { points: r.points, fall: r.fall, lengths, pools: r.pools, from_wall: true })
}

/// Добавить треугольник с обеих сторон (пар видно и снизу, и изнутри).
fn tri2(idx: &mut Vec<u32>, a: u32, b: u32, c: u32) {
    idx.extend_from_slice(&[a, b, c, a, c, b]);
}

/// Оболочки пара над руслом и над озёрами одним мешем.
/// uv.x — метры от истока (у озёр −(1 + доля радиуса)), uv.y — оболочка × 2 + доля поперёк.
fn vapor_mesh(s: &Stream) -> Mesh {
    let mut pos: Vec<[f32; 3]> = Vec::new();
    let mut nor: Vec<[f32; 3]> = Vec::new();
    let mut uv: Vec<[f32; 2]> = Vec::new();
    let mut idx: Vec<u32> = Vec::new();
    let n = s.points.len();
    if n >= 2 {
        // Рамки: вбок (по горизонтали) и «вверх» от русла (у водопада — от стены).
        let mut last_side = s.points.windows(2).map(|w| (w[1] - w[0]).xz()).find(|h| h.length() > 0.05).map_or(Vec3::Z, |h| Vec3::new(-h.y, 0.0, h.x).normalize());
        let mut frames = Vec::with_capacity(n);
        for i in 0..n {
            let dir = (s.points[(i + 1).min(n - 1)] - s.points[i.saturating_sub(1)]).normalize_or(Vec3::X);
            let h = dir.xz();
            if h.length() > 0.3 {
                last_side = Vec3::new(-h.y, 0.0, h.x).normalize();
            }
            let up = last_side.cross(dir).normalize_or(Vec3::Y);
            let airborne = s.fall[i] || (i > 0 && s.fall[i - 1]);
            frames.push((last_side, up, if airborne { FALL_HALF_W } else { HALF_W }, if airborne { 0.45 } else { 1.0 }));
        }
        const SEG: usize = 8;
        for k in 0..SHELLS {
            let kf = k as f32;
            let (wk, hk) = (0.85 + 0.1 * kf, 0.13 + 0.12 * kf);
            let first = pos.len() as u32;
            for (i, p) in s.points.iter().enumerate() {
                let (side, up, half, thin) = frames[i];
                for j in 0..=SEG {
                    let th = j as f32 / SEG as f32 * std::f32::consts::PI;
                    // По стене — тонкая плёнка, а не толстая труба.
                    let q = *p + side * th.cos() * half * wk + up * th.sin() * hk * thin;
                    pos.push(q.into());
                    nor.push(up.into());
                    uv.push([s.lengths[i], kf * 2.0 + j as f32 / SEG as f32]);
                }
            }
            let row = (SEG + 1) as u32;
            for i in 0..(n - 1) as u32 {
                for j in 0..SEG as u32 {
                    let a = first + i * row + j;
                    tri2(&mut idx, a, a + row, a + 1);
                    tri2(&mut idx, a + 1, a + row, a + row + 1);
                }
            }
        }
    }
    // Озёра: купола из колец, по оболочке на слой.
    for (c, r) in &s.pools {
        const RING: usize = 20;
        let rings = [0.0f32, 0.35, 0.7, 1.0];
        for k in 0..SHELLS {
            let kf = k as f32;
            let first = pos.len() as u32;
            for f in rings {
                for a in 0..RING {
                    let ang = a as f32 / RING as f32 * std::f32::consts::TAU;
                    let wob = 1.0 + 0.12 * (ang * 3.0 + c.x).sin();
                    let rad = r * (1.0 - 0.1 * kf) * f * wob;
                    let y = 0.03 + kf * 0.12 * (1.0 - f * f * 0.6);
                    pos.push((*c + Vec3::new(ang.cos() * rad, y, ang.sin() * rad)).into());
                    nor.push([0.0, 1.0, 0.0]);
                    uv.push([-(1.0 + f), kf * 2.0 + 0.5]);
                }
            }
            let ring = RING as u32;
            for ri in 0..(rings.len() - 1) as u32 {
                for a in 0..ring {
                    let b = (a + 1) % ring;
                    let (i0, i1) = (first + ri * ring, first + (ri + 1) * ring);
                    tri2(&mut idx, i0 + a, i1 + a, i1 + b);
                    tri2(&mut idx, i0 + a, i1 + b, i0 + b);
                }
            }
        }
    }
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nor)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_indices(Indices::U32(idx))
}

/// Материал пара: без смешивания, пиксели отбрасываются по Байеру (`sulfur_vapor.wesl`).
#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub struct VaporMaterial {
    /// rgb — цвет ядра (линейный), w — скорость течения.
    #[uniform(0)]
    core: Vec4,
    /// rgb — цвет краёв, w — число оболочек.
    #[uniform(1)]
    rim: Vec4,
}

impl VaporMaterial {
    /// Жёлто-зелёный газ реки (и облака из ведра, `bucket`).
    pub fn gas() -> Self {
        let lin = |c: Color| {
            let l = LinearRgba::from(c);
            Vec3::new(l.red, l.green, l.blue)
        };
        Self { core: lin(Color::srgb(0.86, 0.98, 0.40)).extend(FLOW), rim: lin(Color::srgb(0.42, 0.66, 0.10)).extend(SHELLS as f32) }
    }
}

impl Material for VaporMaterial {
    fn fragment_shader() -> ShaderRef {
        "shaders/sulfur_vapor.wesl".into()
    }
    fn enable_prepass() -> bool {
        false
    }
    fn enable_shadows() -> bool {
        false
    }
}

#[derive(Resource, Default)]
pub struct Streams {
    rev: u32,
    /// Камень шахты, по которому построены реки (`mine::revision`).
    rock: u32,
    /// Через сколько секунд можно снова перестроить реки после копания.
    wait: f32,
    pub list: Vec<Stream>,
    pieces: Vec<Entity>,
    tick: f32,
    /// Сколько секунд игрок простоял в паре подряд (от этого длина тошноты).
    stood: f32,
}

/// Зелёный пар реки: в его шейдере нет тумана, он виден и в черноте (см. `mine_far`).
#[derive(Component)]
pub(super) struct Vapor;

/// Пузырёк или клуб пара: живёт `life` секунд с места `from`, потом всплывает заново в другом месте.
#[derive(Component)]
struct Puff {
    stream: usize,
    steam: bool,
    t: f32,
    life: f32,
    from: Vec3,
    seed: f32,
    round: u32,
}

/// Случайное место на поверхности пара: в озере/лужице или на реке.
fn spot(s: &Stream, u: f32, v: f32, w: f32) -> Vec3 {
    if u < 0.45 && !s.pools.is_empty() {
        // Озеро последнее и самое большое — туда чаще.
        let i = if v < 0.6 { s.pools.len() - 1 } else { ((v - 0.6) / 0.4 * s.pools.len() as f32) as usize % s.pools.len() };
        let (c, r) = s.pools[i];
        let a = w * std::f32::consts::TAU;
        let rad = r * 0.8 * ((u / 0.45 * 7.3).fract()).sqrt();
        return c + Vec3::new(a.cos() * rad, 0.1, a.sin() * rad);
    }
    let p = s.at(s.total() * v);
    p + Vec3::new((w - 0.5) * HALF_W, 0.1, ((w * 5.7).fract() - 0.5) * HALF_W)
}

impl Puff {
    fn respawn(&mut self, s: &Stream) {
        self.round += 1;
        let k = self.seed * 13.1 + self.round as f32 * 1.618;
        let h = |m: f32| ((k * m).sin() * 43758.547).fract().abs();
        self.from = spot(s, h(1.3), h(2.7), h(4.1));
        self.t = 0.0;
        self.life = if self.steam { 3.5 + h(5.3) * 2.5 } else { 0.9 + h(6.1) * 1.1 };
    }
}

pub struct SulfurPlugin;

impl Plugin for SulfurPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<VaporMaterial>::default())
            .init_resource::<Streams>()
            .add_systems(Update, (build_streams, puffs, burn.run_if(crate::menu::playing)));
    }
}

#[allow(clippy::too_many_arguments)]
fn build_streams(
    mut commands: Commands,
    time: Res<Time>,
    player: Query<&Transform, With<Player>>,
    mut streams: ResMut<Streams>,
    state: Option<Res<MineState>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut vapor: ResMut<Assets<VaporMaterial>>,
) {
    let Some(state) = state else {
        return;
    };
    // Реки строятся заново: новые зоны (новый мир) или камень под ними изменился — раскопки
    // из сохранения, кирка, молот, обвал. Раньше реки строились один раз по нетронутому камню
    // и потом висели в воздухе над выкопанным полом.
    let rev = mine::zones_rev();
    let rock = mine::revision();
    streams.wait -= time.delta_secs();
    let near = player.single().is_ok_and(|p| mine::zones().iter().any(|z| z.contains(p.translation)));
    let dug = streams.rock != rock && (near || streams.list.is_empty()) && streams.wait <= 0.0;
    if streams.rev == rev && !dug {
        return;
    }
    streams.rev = rev;
    streams.rock = rock;
    streams.wait = 0.4;
    for e in std::mem::take(&mut streams.pieces) {
        commands.entity(e).try_despawn();
    }
    let gas = vapor.add(VaporMaterial::gas());
    let bubble_mat = materials.add(StandardMaterial { base_color: Color::srgb(0.95, 1.0, 0.70), unlit: true, ..default() });
    let steam_mat = materials.add(StandardMaterial { base_color: Color::srgba(0.80, 0.95, 0.50, 0.16), alpha_mode: AlphaMode::Blend, unlit: true, ..default() });
    let bubble_mesh = meshes.add(Sphere::new(0.05).mesh().ico(0).unwrap_or_else(|_| Cuboid::new(0.08, 0.08, 0.08).into()));
    let steam_mesh = meshes.add(Sphere::new(0.5).mesh().ico(1).unwrap_or_else(|_| Cuboid::new(0.8, 0.8, 0.8).into()));
    streams.list = mine::zones().iter().flat_map(|z| streams_of(z, mine::terrain_ground)).collect();
    let list = streams.list.clone();
    for (i, s) in list.iter().enumerate() {
        let Some(first) = s.points.first() else {
            continue;
        };
        let root = state.root_at(first.y);
        let e = commands.spawn((Vapor, Mesh3d(meshes.add(vapor_mesh(s))), MeshMaterial3d(gas.clone()), NotShadowCaster, NotShadowReceiver, Transform::IDENTITY, ChildOf(root))).id();
        streams.pieces.push(e);
        // Ядовито-зелёный отсвет на стенах: у истока и над каждой лужей.
        let glow = std::iter::once((*first, 1.0)).chain(s.pools.iter().map(|(c, r)| (*c, *r)));
        for (c, r) in glow {
            let base = 90_000.0 * (r / LAKE).max(0.45);
            let l = commands
                .spawn((
                    MineLight { base },
                    PointLight { color: Color::srgb(0.70, 1.0, 0.30), intensity: base, range: 9.0, shadow_maps_enabled: false, ..default() },
                    Transform::from_translation(c + Vec3::Y * 1.2),
                    Visibility::Inherited,
                    ChildOf(state.root_at(c.y)),
                ))
                .id();
            streams.pieces.push(l);
        }
        for g in 0..BUBBLES + STEAM {
            let steam = g >= BUBBLES;
            let mut puff = Puff { stream: i, steam, t: 0.0, life: 1.0, from: *first, seed: g as f32 + i as f32 * 101.0, round: 0 };
            puff.respawn(s);
            // Разбросать по времени, чтобы не всплывали разом.
            puff.t = puff.life * ((g as f32 * 0.618).fract());
            let (mesh, mat) = if steam { (steam_mesh.clone(), steam_mat.clone()) } else { (bubble_mesh.clone(), bubble_mat.clone()) };
            let e = commands.spawn((Mesh3d(mesh), MeshMaterial3d(mat), NotShadowCaster, NotShadowReceiver, Transform::from_translation(puff.from), puff, ChildOf(root))).id();
            streams.pieces.push(e);
        }
    }
    info!("серных рек: {}", streams.list.len());
}

/// Пузырьки всплывают и лопаются, пар поднимается, раздувается и тает.
fn puffs(time: Res<Time>, streams: Res<Streams>, camera: Query<&GlobalTransform, With<crate::player::PlayerCamera>>, mut q: Query<(&mut Puff, &ViewVisibility, &mut Transform)>) {
    // Сотни клубов двигались каждый кадр, даже когда игрок на поверхности: каждое движение стоит
    // пересчёта места и отправки на видеокарту (замер 2026-12-19). Вдали от реки они спят.
    let Ok(eye) = camera.single().map(|c| c.translation()) else { return };
    if eye.y > mine::MINE_TOP {
        return;
    }
    let dt = time.delta_secs().min(0.1);
    for (mut p, seen, mut tf) in &mut q {
        if p.from.distance_squared(eye) > PUFF_FAR * PUFF_FAR {
            continue;
        }
        let Some(s) = streams.list.get(p.stream) else {
            continue;
        };
        p.t += dt;
        if p.t >= p.life {
            p.respawn(s);
        }
        // Не в кадре: время идёт, а место и отправка на видеокарту не нужны.
        if !seen.get() {
            continue;
        }
        let u = (p.t / p.life).clamp(0.0, 1.0);
        let ph = p.seed * 2.3 + p.t;
        if p.steam {
            let rise = 2.4 * u;
            let drift = Vec3::new((ph * 0.7).sin(), 0.0, (ph * 0.5).cos()) * 0.25 * u;
            tf.translation = p.from + Vec3::Y * (0.15 + rise) + drift;
            tf.scale = Vec3::splat(0.2 + 0.4 * (u * std::f32::consts::PI).sin().max(0.0) * (1.0 - u * 0.4));
        } else {
            let rise = 0.75 * u;
            let wob = Vec3::new((ph * 9.0).sin(), 0.0, (ph * 7.0).cos()) * 0.03;
            tf.translation = p.from + Vec3::Y * rise + wob;
            // Под конец пузырёк раздувается и лопается.
            tf.scale = Vec3::splat(if u > 0.88 { 1.0 + (u - 0.88) * 8.0 } else { 0.6 + u * 0.45 }) * if u > 0.97 { 0.0 } else { 1.0 };
        }
    }
}

/// В паре: урон каждые полсекунды и тошнота.
fn burn(
    time: Res<Time>,
    mut streams: ResMut<Streams>,
    player: Query<&Transform, With<Player>>,
    mut effects: ResMut<ActiveEffects>,
    mut damage: MessageWriter<Damage>,
    rules: Res<crate::rules::Rules>,
    clouds: Query<(&crate::bucket::Cloud, &Transform), Without<Player>>,
) {
    let Ok(tf) = player.single() else {
        return;
    };
    let feet = tf.translation;
    // Креатив и наблюдатель: пар не жжёт и не мутит.
    if rules.creative() {
        streams.tick = 0.0;
        streams.stood = 0.0;
        return;
    }
    let river = feet.y <= mine::MINE_TOP && streams.list.iter().any(|s| s.touches(feet));
    let cloud = clouds.iter().any(|(c, at)| at.translation.distance(feet + Vec3::Y * 0.9) < c.radius() + 0.2);
    if !river && !cloud {
        streams.tick = 0.0;
        streams.stood = 0.0;
        return;
    }
    streams.stood += time.delta_secs();
    effects.add(EffectKind::Nausea, nausea_secs(streams.stood));
    streams.tick += time.delta_secs();
    // Первый ожог сразу, дальше по такту.
    if streams.tick == time.delta_secs() || streams.tick >= TICK {
        if streams.tick >= TICK {
            streams.tick -= TICK;
        }
        damage.write(Damage { amount: DAMAGE, cause: DamageCause::Sulfur });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rivers_start_in_rock_fall_off_cliffs_and_end_in_a_lake() {
        let _g = mine::volume_lock();
        let (mut walls, mut cliffs) = (0, 0);
        for seed in [0u32, 7, 42, 3, 11] {
            let plan = mine::plan(seed);
            mine::set_volume(mine::generate(&plan));
            assert!(!plan.sulfur.is_empty());
            for z in &plan.sulfur {
                let s = stream_of(z, mine::terrain_ground);
                if s.from_wall {
                    walls += 1;
                } else {
                    cliffs += 1;
                }
                assert!(s.points.len() > 20, "зерно {seed}: короткая река {}", s.points.len());
                // points[0] спрятан в камне, исток виден с points[1].
                assert!(mine::solid(s.points[0]), "зерно {seed}: начало пара не в камне {}", s.points[0]);
                let (first, last) = (s.points[1], *s.points.last().unwrap());
                assert!(last.y < first.y - 1.5, "река не спускается: {first} -> {last}");
                // Исток прямо у камня: в метре от него есть стена.
                let near_rock = (0..16).any(|a| {
                    let ang = a as f32 / 16.0 * std::f32::consts::TAU;
                    mine::solid(first + Vec3::new(ang.cos(), 0.0, ang.sin()) * 0.8)
                });
                assert!(near_rock, "зерно {seed}: исток не у стены {first}");
                // Из стены река обязательно падает с обрыва в яму (из обрыва — уже падает в истоке).
                assert!(!s.from_wall || s.fall.iter().skip(2).any(|f| *f), "зерно {seed}: нет водопада");
                // Нигде не в камне, на полу — не над пустотой.
                for (i, (p, f)) in s.points.iter().zip(&s.fall).enumerate().skip(1) {
                    assert!(!mine::solid(*p + Vec3::Y * 0.1), "река в камне {p}, точка {i}, стена {}", s.from_wall);
                    if !*f {
                        assert!(mine::terrain_ground(*p + Vec3::Y) > p.y - 0.3, "река над пустотой {p}");
                    }
                }
                // Озеро на террасе.
                let lake = s.pools.last().unwrap();
                assert!(lake.0.xz().distance(z.ledge.xz()) < 0.1 && lake.1 == LAKE);
                assert!(s.touches(s.points[s.points.len() / 2]));
                assert!(s.touches(lake.0 + Vec3::X * 1.0));
                // Над рекой (в прыжке) и далеко в стороне не жжёт.
                // Точка на полу подальше от водопадов и луж.
                let far = |p: &Vec3| {
                    let falls = s.points.iter().zip(&s.fall).filter(|(_, f)| **f).map(|(q, _)| q.xz().distance(p.xz())).fold(f32::MAX, f32::min);
                    let pools = s.pools.iter().map(|(c, r)| c.xz().distance(p.xz()) - r).fold(f32::MAX, f32::min);
                    falls.min(pools)
                };
                let mid = s.points.iter().zip(&s.fall).filter(|(_, f)| !**f).map(|(p, _)| *p).max_by(|a, b| far(a).total_cmp(&far(b))).unwrap();
                assert!(!s.touches(mid + Vec3::Y * 1.5));
                assert!(!s.touches(z.center + Vec3::new(0.0, 0.0, 30.0)));
            }
        }
        assert!(walls > 0 && cliffs > 0, "нужны оба истока: из стены {walls}, из обрыва {cliffs}");
    }

    /// Серная пещера всегда есть на 5-м этаже (дно лифта), и в зоне почти всегда 4 реки.
    #[test]
    fn floor_five_always_has_sulfur_and_zones_have_four_rivers() {
        let _g = mine::volume_lock();
        let (mut zones, mut rivers) = (0, 0);
        for seed in [0u32, 7, 42, 3, 11, 1545077405, 99, 123456] {
            let plan = mine::plan(seed);
            let five = mine::level_y(4);
            assert!(plan.sulfur.iter().any(|z| (z.center.y - five).abs() < 1.0), "зерно {seed}: нет серной пещеры на 5 этаже");
            mine::set_volume(mine::generate(&plan));
            for z in &plan.sulfur {
                let list = streams_of(z, mine::terrain_ground);
                zones += 1;
                rivers += list.len();
                for s in &list[1..] {
                    assert!(mine::solid(s.points[0]), "зерно {seed}: боковая река не из камня");
                    for (p, f) in s.points.iter().zip(&s.fall).skip(1) {
                        assert!(!mine::solid(*p + Vec3::Y * 0.1), "зерно {seed}: боковая река в камне {p}, точка {} из {}, падение {f}", s.points.iter().position(|q| q == p).unwrap_or(0), s.points.len());
                        if !*f {
                            assert!(mine::terrain_ground(*p + Vec3::Y) > p.y - 0.3, "боковая река над пустотой {p}, точка {} из {}, пол {}", s.points.iter().position(|q| q == p).unwrap_or(0), s.points.len(), mine::terrain_ground(*p + Vec3::Y));
                        }
                    }
                }
            }
        }
        assert!(rivers as f32 >= zones as f32 * 3.5, "мало рек: {rivers} на {zones} зон");
    }
}

#[cfg(test)]
mod survey {
    use super::*;

    /// Где снимать реки: `cargo test --release sulfur_spots -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn sulfur_spots() {
        let _g = mine::volume_lock();
        let seed = crate::world::terrain::world_seed();
        let plan = mine::plan(seed);
        mine::set_volume(mine::generate(&plan));
        for z in &plan.sulfur {
            let s = stream_of(z, mine::terrain_ground);
            println!("seed {seed} wall {} center {} pit {} ledge {} first {} lake {:?}", s.from_wall, z.center, z.pit, z.ledge, s.points[0], s.pools.last());
        }
    }
}
