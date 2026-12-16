//! Выходы руды (docs/archive/MINERALS.md, этап 2): галенит, арагонит, торбернит, шеелит, уголь.
//!
//! Один генератор `build_outcrop` с тремя размерами: малый (1–3 куска почти без камня), средний
//! (4–8 на бугре), большой (9–13 на высоком бугре, 1–2 главных). Низ на y=0, растёт по +Y:
//! `Crystals::outcrop_variant` поворачивает +Y по нормали места. Выбор размера — `pick_size`
//! (от зерна мира и места). Посмотреть в игре: `/outcrops` (ещё раз — убрать).

use super::*;

/// Что растёт.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Galena,
    Aragonite,
    Torbernite,
    Scheelite,
    Coal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OutcropSize {
    Small,
    Medium,
    Large,
}

impl OutcropSize {
    pub const ALL: [OutcropSize; 3] = [OutcropSize::Small, OutcropSize::Medium, OutcropSize::Large];

    /// Доля среди выходов (сумма 1).
    #[allow(dead_code)]
    pub fn weight(self) -> f32 {
        match self {
            OutcropSize::Small => 0.50,
            OutcropSize::Medium => 0.35,
            OutcropSize::Large => 0.15,
        }
    }

    /// Кусков: от и до.
    pub fn pieces(self) -> (u32, u32) {
        match self {
            OutcropSize::Small => (1, 3),
            OutcropSize::Medium => (4, 8),
            OutcropSize::Large => (9, 13),
        }
    }

    /// Бугор: радиус вдоль и поперёк, высота, м.
    fn bump(self) -> (f32, f32, f32) {
        match self {
            OutcropSize::Small => (0.19, 0.17, 0.05),
            OutcropSize::Medium => (0.30, 0.25, 0.14),
            OutcropSize::Large => (0.48, 0.36, 0.28),
        }
    }
}

/// Размер и зерно формы выхода: только от зерна мира и места (с точностью до сантиметра).
// Понадобится на этапе 4 (расстановка).
#[allow(dead_code)]
pub fn pick_size(seed: u32, at: Vec3) -> (OutcropSize, u32) {
    let q = (at * 100.0).round().as_ivec3();
    let mut h = seed ^ 0x9e37_79b9;
    for v in [q.x, q.y, q.z] {
        h = (h ^ v as u32).wrapping_mul(0x85eb_ca6b);
        h ^= h >> 13;
        h = h.wrapping_mul(0xc2b2_ae35);
        h ^= h >> 16;
    }
    let mut roll = (h % 10_000) as f32 / 10_000.0;
    let size = OutcropSize::ALL.into_iter().find(|s| {
        roll -= s.weight();
        roll < 0.0
    });
    (size.unwrap_or(OutcropSize::Large), h.rotate_left(11) | 1)
}

/// Вид кристалла (crystals.ron) и форма. Арагонит бывает белым и оранжево-розовым.
pub fn look_of(m: crate::camp::ore::Mineral, seed: u32) -> Option<(Look, &'static str)> {
    use crate::camp::ore::Mineral as M;
    Some(match m {
        M::Galena => (Look::Galena, "galena"),
        M::Aragonite if seed.is_multiple_of(2) => (Look::Aragonite, "aragonite"),
        M::Aragonite => (Look::Aragonite, "aragonite_pink"),
        M::Torbernite => (Look::Torbernite, "torbernite"),
        M::Scheelite => (Look::Scheelite, "scheelite"),
        M::Coal => (Look::Coal, "coal"),
        _ => return None,
    })
}

/// Бугор породы: два рваных кольца и вершина; край утоплен в стену.
fn bump(buf: &mut Buf, rng: &mut Rng, rx: f32, rz: f32, h: f32) {
    const N: usize = 9;
    let ring = |rng: &mut Rng, k: f32, y: f32, jit: f32| -> Vec<Vec3> {
        let turn = rng.f();
        (0..N)
            .map(|i| {
                let a = (i as f32 + turn + rng.range(-0.25, 0.25)) / N as f32 * 2.0 * PI;
                let r = k * rng.range(0.86, 1.12);
                Vec3::new(a.cos() * rx * r, y + h * rng.range(-jit, jit), a.sin() * rz * r)
            })
            .collect()
    };
    let low = ring(rng, 1.0, -0.06, 0.0);
    let mid = ring(rng, 0.72, h * 0.72, 0.14);
    let top = Vec3::new(rng.range(-0.1, 0.1) * rx, h, rng.range(-0.1, 0.1) * rz);
    let inside = Vec3::Y * -h;
    for i in 0..N {
        let j = (i + 1) % N;
        buf.quad(inside, (low[i], 0.0), (low[j], 0.0), (mid[j], 0.0), (mid[i], 0.0));
        buf.tri(inside, [(mid[i], 0.0), (mid[j], 0.0), (top, 0.0)]);
        // Низ: в стене его не видно, а у выпавшего куска без него была дыра.
        buf.tri(Vec3::ZERO, [(low[i], 0.0), (low[j], 0.0), (Vec3::Y * (-0.06 - h * 0.3), 0.0)]);
    }
}

/// Куб со срезанными рёбрами и углами.
fn beveled_cube(buf: &mut Buf, tf: &Transform, h: f32) {
    let b = h * 0.16;
    let sign = |s: usize| Vec3::new(if s & 1 == 0 { -1.0 } else { 1.0 }, if s & 2 == 0 { -1.0 } else { 1.0 }, if s & 4 == 0 { -1.0 } else { 1.0 });
    // Вершина угла `s` на грани оси `a`.
    let p = |s: usize, a: usize| {
        let mut v = sign(s) * (h - b);
        v[a] = sign(s)[a] * h;
        (tf.transform_point(v), (v.y / h + 1.0) * 0.5)
    };
    let c = tf.translation;
    for a in 0..3 {
        let (u, w) = (1 << ((a + 1) % 3), 1 << ((a + 2) % 3));
        for s in [0, 1 << a] {
            buf.quad(c, p(s, a), p(s | u, a), p(s | u | w, a), p(s | w, a));
        }
        // Скос вдоль оси `a`, между гранями двух других осей.
        let (a1, a2) = ((a + 1) % 3, (a + 2) % 3);
        for s in [0, u, w, u | w] {
            buf.quad(c, p(s, a1), p(s | 1 << a, a1), p(s | 1 << a, a2), p(s, a2));
        }
    }
    for s in 0..8 {
        buf.tri(c, [p(s, 0), p(s, 1), p(s, 2)]);
    }
}

/// Коробка `half` (квадратная пластинка торбернита).
fn slab(buf: &mut Buf, tf: &Transform, half: Vec3, t: f32) {
    let p = |x: f32, y: f32, z: f32| (tf.transform_point(Vec3::new(x, y, z) * half), t);
    let c = tf.translation;
    for (a, b) in [(1.0, 1.0), (-1.0, -1.0)] {
        buf.quad(c, p(a, -1.0, -b), p(a, -1.0, b), p(a, 1.0, b), p(a, 1.0, -b));
        buf.quad(c, p(-1.0, a, -1.0), p(1.0, a, -1.0), p(1.0, a, 1.0), p(-1.0, a, 1.0));
        buf.quad(c, p(-1.0, -1.0, a), p(1.0, -1.0, a), p(1.0, 1.0, a), p(-1.0, 1.0, a));
    }
}

/// Двойная пирамида: четыре грани вверх и четыре вниз, пояс квадратный.
fn bipyramid(buf: &mut Buf, tf: &Transform, r: f32, h: f32) {
    let at = |v: Vec3| tf.transform_point(v);
    let (up, down) = ((at(Vec3::Y * h), 1.0), (at(Vec3::Y * -h), 0.0));
    let belt = |i: usize| {
        let a = (i % 4) as f32 * PI * 0.5;
        (at(Vec3::new(a.cos() * r, 0.0, a.sin() * r)), 0.5)
    };
    for i in 0..4 {
        buf.tri(tf.translation, [belt(i), belt(i + 1), up]);
        buf.tri(tf.translation, [belt(i), belt(i + 1), down]);
    }
}

/// Случайное направление вокруг `n`, не дальше `max` радиан.
fn around(rng: &mut Rng, n: Vec3, max: f32) -> Vec3 {
    let (a, b) = n.any_orthonormal_pair();
    let (ang, lean) = (rng.f() * 2.0 * PI, max * rng.f().sqrt());
    (n * lean.cos() + (a * ang.cos() + b * ang.sin()) * lean.sin()).normalize_or(n)
}

/// Выход вида `look` размера `size`.
pub(super) fn build_outcrop(look: Look, size: OutcropSize, seed: u32) -> Built {
    let mut rng = Rng::new(seed ^ ((size as u32 + 1) * 7919));
    for _ in 0..3 {
        rng.f();
    }
    let mut c = Buf::default();
    let mut base = Buf::default();
    let (mut rx, mut rz, mut h) = size.bump();
    if look == Look::Coal {
        // Уголь шире и ниже.
        (rx, rz, h) = (rx * 1.1, rz * 1.15, h * 0.8);
    }
    bump(&mut base, &mut rng, rx, rz, h);
    let n = pick(&mut rng, size.pieces(), 16);
    let chiefs = match size {
        OutcropSize::Large => 1 + (rng.f() < 0.5) as u32,
        _ => 0,
    };
    // Главные куски крупнее и ближе к вершине, остальные — вокруг по спирали.
    let spot = {
        let turn = rng.f() * 2.0 * PI;
        move |rng: &mut Rng, i: u32| {
            let chief = i < chiefs;
            let k = if chief { 0.22 * i as f32 } else { 0.78 * ((i + 1 - chiefs) as f32 / (n + 1 - chiefs) as f32).sqrt() };
            let a = turn + i as f32 * 2.4 + rng.range(-0.3, 0.3);
            let k = if n == 1 { 0.05 } else { k };
            let pos = Vec3::new(a.cos() * rx * k, h * (1.0 - 0.5 * k * k), a.sin() * rz * k);
            // Наружу от бугра: чем дальше от вершины, тем сильнее наклон.
            let out = Vec3::new(a.cos() * k * 0.9, 1.0, a.sin() * k * 0.9).normalize();
            let scale = if chief { 1.9 - 0.35 * i as f32 } else { rng.range(0.75, 1.15) };
            (pos, out, scale, chief)
        }
    };
    match look {
        Look::Galena => {
            // Лесенка: все кубы в одних осях, следующий вдвинут в прошлый и на ступеньку ниже.
            let face = Quat::from_rotation_y(rng.f() * PI) * Quat::from_rotation_x(rng.range(-0.25, 0.25));
            let unit = 0.065;
            let mut prev = (Vec3::Y * (h + unit * 0.35), 0.0f32);
            for i in 0..n {
                let half = unit
                    * match size {
                        OutcropSize::Large if i < chiefs => 2.0,
                        OutcropSize::Small => rng.range(1.0, 1.35),
                        _ => rng.range(0.7, 1.2),
                    };
                let pos = if i == 0 {
                    Vec3::Y * (h + half * 0.6)
                } else {
                    // Вдоль одной из осей куба; каждые три ступеньки — от середины в новую сторону.
                    let (from, d) = if i % 3 == 1 { ((Vec3::Y * h), unit) } else { prev };
                    let dir = match (i / 3 + (rng.f() * 2.0) as u32) % 4 {
                        0 => Vec3::X,
                        1 => Vec3::Z,
                        2 => Vec3::NEG_X,
                        _ => Vec3::NEG_Z,
                    };
                    let mut p = from + face * dir * (d + half) * rng.range(0.8, 1.0) - Vec3::Y * half * rng.range(0.3, 0.8);
                    let (kx, kz) = (p.x / rx, p.z / rz);
                    let k = (kx * kx + kz * kz).sqrt();
                    if k > 0.8 {
                        p.x *= 0.8 / k;
                        p.z *= 0.8 / k;
                    }
                    p.y = p.y.max(h * (1.0 - 0.5 * k.min(0.8)) + half * 0.45);
                    p
                };
                prev = (pos, half);
                c.cur = rng.f();
                beveled_cube(&mut c, &Transform::from_translation(pos).with_rotation(face), half);
            }
        }
        Look::Aragonite => {
            // Кусок — пучок игл из одной точки во все стороны наружу.
            for i in 0..n {
                let (pos, out, k, chief) = spot(&mut rng, i);
                let needles = match size {
                    OutcropSize::Small => 14 + (rng.f() * 8.0) as u32,
                    _ if chief => 26 + (rng.f() * 4.0) as u32,
                    _ => 10 + (rng.f() * 3.0) as u32,
                };
                for q in 0..needles {
                    // Равномерно по куполу: спираль, у края иглы короче.
                    let f = (q as f32 + 0.5) / needles as f32;
                    let (lean, a) = (f.sqrt() * 1.35, q as f32 * 2.4 + rng.range(-0.2, 0.2));
                    let (u, w) = out.any_orthonormal_pair();
                    let dir = out * lean.cos() + (u * a.cos() + w * a.sin()) * lean.sin();
                    let len = 0.19 * k * rng.range(0.7, 1.15) * (1.0 - 0.25 * f);
                    let r = 0.0095 * k.sqrt() * rng.range(0.85, 1.2);
                    let tf = Transform::from_translation(pos - out * 0.02).with_rotation(Quat::from_rotation_arc(Vec3::Y, dir.normalize_or(out)));
                    c.cur = rng.f();
                    prism(&mut c, &tf, 4, r, len, r * 2.2);
                }
            }
        }
        Look::Torbernite => {
            // Кусок — стопка тонких квадратных пластинок, чуть повёрнутых друг относительно друга.
            for i in 0..n {
                let (pos, out, k, chief) = spot(&mut rng, i);
                let up = around(&mut rng, out, 0.5);
                let rot = Quat::from_rotation_arc(Vec3::Y, up) * Quat::from_rotation_y(rng.f() * PI);
                let layers = if chief { 6 } else { 3 + (rng.f() * 3.0) as u32 };
                let w = 0.058 * k;
                let th = 0.009 * k.sqrt();
                let mut y = -th;
                let mut drift = Vec3::ZERO;
                for q in 0..layers {
                    let half = Vec3::new(w, th, w) * Vec3::new(rng.range(0.72, 1.05), 1.0, rng.range(0.72, 1.05));
                    let tf = Transform::from_translation(pos + rot * (drift + Vec3::Y * (y + th)))
                        .with_rotation(rot * Quat::from_rotation_y(rng.range(-0.22, 0.22)));
                    c.cur = rng.f();
                    slab(&mut c, &tf, half, (q + 1) as f32 / layers as f32);
                    y += th * 2.1;
                    drift += Vec3::new(rng.range(-1.0, 1.0), 0.0, rng.range(-1.0, 1.0)) * w * 0.2;
                }
            }
        }
        Look::Scheelite => {
            // Несколько крупных двойных пирамид, треть утоплена в камень.
            let few = match size {
                OutcropSize::Small => n.min(2),
                OutcropSize::Medium => n.min(5),
                OutcropSize::Large => n.min(9),
            };
            for i in 0..few {
                let (pos, out, k, _) = spot(&mut rng, i);
                let up = around(&mut rng, out, 0.45);
                let r = 0.066 * k;
                let tall = r * rng.range(1.35, 1.65);
                let tf = Transform::from_translation(pos + up * tall * 0.4).with_rotation(Quat::from_rotation_arc(Vec3::Y, up) * Quat::from_rotation_y(rng.f() * PI));
                c.cur = rng.f();
                bipyramid(&mut c, &tf, r, tall);
            }
        }
        Look::Coal => {
            // Угловатые плитчатые куски.
            for i in 0..n {
                let (pos, out, k, _) = spot(&mut rng, i);
                let half = Vec3::new(0.085, 0.05, 0.07) * k * rng.range(0.85, 1.15);
                let rot = Quat::from_rotation_arc(Vec3::Y, around(&mut rng, out, 0.4)) * Quat::from_rotation_y(rng.f() * PI);
                c.cur = rng.f();
                chip_block(&mut c, &mut rng, pos + out * half.y * 0.5, half, rot, 1.0);
            }
        }
    }
    Built { body: c, base, band: Buf::default(), lift: 0.0 }
}

impl Crystals<'_, '_> {
    /// Выход минерала `m` в точке `at` стены или пола с нормалью `normal`. У минерала без своей
    /// модели — `None`.
    pub fn outcrop_variant(&mut self, m: crate::camp::ore::Mineral, size: OutcropSize, seed: u32, at: Vec3, normal: Vec3, env: Env) -> Option<Entity> {
        let (look, kind) = look_of(m, seed)?;
        let up = normal.normalize_or(Vec3::Y);
        let tf = Transform::from_translation(at).with_rotation(Quat::from_rotation_arc(Vec3::Y, up));
        let built = build_outcrop(look, size, seed);
        let root = self.spawn_built(kind, built, seed, tf, env, true, false);
        if look == Look::Torbernite {
            // Слабое кислотное свечение.
            let k = [0.6, 1.0, 1.5][size as usize];
            self.commands.entity(root).with_child((
                PointLight { color: Color::srgb(0.52, 1.0, 0.36), intensity: 900.0 * k, range: 1.6 + 0.6 * k, shadow_maps_enabled: false, ..default() },
                Transform::from_xyz(0.0, 0.35, 0.0),
            ));
        }
        Some(root)
    }
}

/// Выходы из `/outcrops`.
#[derive(Component)]
pub(super) struct Shown;

/// `/outcrops` — все выходы рядами перед игроком: слева направо виды, ближе — малые. Ещё раз — убрать.
/// `/outcrops N` — другое зерно форм.
pub(super) fn show_command(
    mut cmds: MessageReader<crate::chat::ChatCommand>,
    mut cr: Crystals,
    camera: Query<&GlobalTransform, With<crate::player::PlayerCamera>>,
    shown: Query<Entity, With<Shown>>,
) {
    use crate::camp::ore::Mineral as M;
    for crate::chat::ChatCommand(line) in cmds.read() {
        let (Some(arg), Ok(cam)) = (line.strip_prefix("outcrops"), camera.single()) else {
            continue;
        };
        let seed = arg.trim().parse::<u32>().ok();
        let had = !shown.is_empty();
        for e in &shown {
            cr.commands.entity(e).despawn();
        }
        if had && seed.is_none() {
            continue;
        }
        let f = cam.forward().as_vec3().with_y(0.0).normalize_or(Vec3::NEG_Z);
        let side = f.cross(Vec3::Y);
        // Арагонит дважды: чётное зерно — белый, нечётное — розовый.
        let list = [(M::Galena, 0), (M::Aragonite, 0), (M::Aragonite, 1), (M::Torbernite, 0), (M::Scheelite, 0), (M::Coal, 0)];
        for (row, size) in OutcropSize::ALL.into_iter().enumerate() {
            for (i, (m, odd)) in list.into_iter().enumerate() {
                let flat = cam.translation() + f * (1.5 + 0.95 * row as f32 + if row == 2 { 0.15 } else { 0.0 }) + side * (i as f32 - 2.5) * (0.62 + 0.2 * row as f32);
                let at = flat.with_y(crate::camp::mine::ground(flat));
                let env = if crate::world::terrain::surface_y(at.x, at.z) - at.y > 3.0 { Env::Mine } else { Env::Outdoor };
                let s = (seed.unwrap_or(1) * 100 + i as u32 * 10 + row as u32) * 2 + odd;
                if let Some(e) = cr.outcrop_variant(m, size, s, at, Vec3::Y, env) {
                    cr.commands.entity(e).insert(Shown);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOOKS: [Look; 5] = [Look::Galena, Look::Aragonite, Look::Torbernite, Look::Scheelite, Look::Coal];

    #[test]
    fn weights_sum_to_one_and_choice_is_deterministic() {
        let sum: f32 = OutcropSize::ALL.iter().map(|s| s.weight()).sum();
        assert!((sum - 1.0).abs() < 1e-6);
        let mut count = [0; 3];
        for k in 0..6000 {
            let at = Vec3::new(k as f32 * 0.37, -20.0 + (k % 7) as f32, (k % 91) as f32 * 1.3);
            let a = pick_size(42, at);
            assert_eq!(a, pick_size(42, at));
            count[a.0 as usize] += 1;
        }
        for s in OutcropSize::ALL {
            let share = count[s as usize] as f32 / 6000.0;
            assert!((share - s.weight()).abs() < 0.03, "{s:?}: {share}");
        }
        assert!((0..50).any(|k| pick_size(1, Vec3::splat(k as f32)) != pick_size(2, Vec3::splat(k as f32))));
    }

    #[test]
    fn outcrops_are_finite_and_grow_with_size() {
        for look in LOOKS {
            for seed in 0..40 {
                let mut last = 0.0;
                for size in OutcropSize::ALL {
                    let b = build_outcrop(look, size, seed);
                    assert!(!b.body.p.is_empty() && !b.base.p.is_empty());
                    assert!(b.body.p.iter().chain(&b.base.p).all(|p| p.is_finite() && p.y > -0.25 && p.length() < 1.2), "{look:?} {size:?}");
                    assert!(b.body.t.iter().all(|t| (-0.001..=1.001).contains(t)));
                    let top = b.body.p.iter().map(|p| p.y).fold(0.0, f32::max);
                    let wide = b.base.p.iter().map(|p| p.x.abs()).fold(0.0, f32::max);
                    assert!(top > size.bump().2 * 0.7, "{look:?} {size:?} {seed}: кусков не видно");
                    assert!(wide > last, "{look:?} {size:?}");
                    last = wide;
                    // Низкополигонально.
                    assert!(b.body.p.len() / 3 < 6000, "{look:?} {size:?}: {}", b.body.p.len() / 3);
                    let again = build_outcrop(look, size, seed);
                    assert_eq!(b.body.p, again.body.p);
                }
            }
        }
    }

    #[test]
    fn every_look_has_a_kind() {
        use crate::camp::ore::Mineral as M;
        let text = std::fs::read_to_string(crate::assets_dir().join(CONFIG)).expect("crystals.ron");
        let c: CrystalConfig = ron::from_str(&text).expect("разбор crystals.ron");
        let pm = std::fs::read_to_string(crate::assets_dir().join("config/materials.ron")).expect("materials.ron");
        for m in [M::Galena, M::Aragonite, M::Torbernite, M::Scheelite, M::Coal] {
            for seed in 0..2 {
                let (_, kind) = look_of(m, seed).expect("модель");
                let k = c.kinds.get(kind).expect("вид");
                let base = k.base.as_ref().expect("порода");
                assert!(pm.contains(&format!("\"{base}\"")), "{kind}: нет материала {base}");
            }
        }
        assert!(look_of(M::Ruby, 0).is_none());
    }
}
