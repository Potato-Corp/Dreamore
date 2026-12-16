//! Редкая ночная комета: медленно проходит по дуге неба за `LIFE` секунд, хвост тает.
//! Когда и где — от настоящего времени (`weather`), поэтому в сети её видят все сразу.
//! За ночь их обычно 2–3 (правка 2026-12-15: раньше никто не замечал). Проверка: `/sky comet`, снимок — `DREAMORE_COMET=<доля пути>`.

use super::dome::{FollowCamera, sky_material};
use super::weather::{now, slot_rng};
use super::{DOME_RADIUS, SkyState, smoothstep};
use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

const LIFE: f32 = 24.0;
/// Ночь 600 с — четыре таких отрезка, в каждом комета с вероятностью `CHANCE`.
const SLOT: f64 = 150.0;
const CHANCE: f32 = 0.65;
/// Ближе звёзд, дальше облаков.
const DISTANCE: f32 = DOME_RADIUS - 70.0;
/// Какую дугу проходит, рад.
const ARC: f32 = 0.95;
const TAIL: f32 = 380.0;

/// Комета, вызванная командой: когда началась.
#[derive(Resource, Default)]
pub struct CometNow(pub Option<f64>);

#[derive(Component)]
pub struct Comet;

#[derive(Resource)]
pub struct CometMaterial(Handle<StandardMaterial>);

/// Полёт: сколько прошло (0..1), откуда и вокруг какой оси.
#[derive(Debug, Clone, Copy)]
struct Flight {
    k: f32,
    start: Vec3,
    axis: Vec3,
}

fn flight(slot: i64, k: f32) -> Flight {
    let mut r = slot_rng(slot, 0xC0E7);
    let az = r.range(0.0, std::f32::consts::TAU);
    let up = r.range(0.5, 0.8);
    let start = Vec3::new(az.cos() * up.cos(), up.sin(), az.sin() * up.cos());
    // Вбок и немного вниз: у горизонта её закрыли бы деревья.
    let side = Vec3::Y.cross(start).normalize() * if r.next() < 0.5 { 1.0 } else { -1.0 };
    let dir = (side - Vec3::Y * r.range(0.0, 0.12)).normalize();
    Flight { k, start, axis: start.cross(dir).normalize() }
}

/// Летит ли комета в момент `t`.
fn at(t: f64) -> Option<Flight> {
    let slot = (t / SLOT).floor();
    let mut r = slot_rng(slot as i64, 0xFA11);
    if r.next() >= CHANCE {
        return None;
    }
    let begin = r.next() as f64 * (SLOT - LIFE as f64);
    let k = ((t - slot * SLOT - begin) / LIFE as f64) as f32;
    (0.0..1.0).contains(&k).then(|| flight(slot as i64, k))
}

/// Голова и хвост вдоль −X, всё в плоскости XY. Хвост из прямоугольников, они редеют и тают:
/// на маленькой картинке это отдельные пиксели, а не гладкая полоса.
fn mesh() -> Mesh {
    let (mut pos, mut col, mut idx) = (Vec::new(), Vec::new(), Vec::new());
    let mut quad = |x0: f32, x1: f32, y: f32, h0: f32, h1: f32, a: [f32; 4], b: [f32; 4]| {
        let n = pos.len() as u32;
        pos.extend([[x0, y - h0, 0.0], [x1, y - h1, 0.0], [x1, y + h1, 0.0], [x0, y + h0, 0.0]]);
        col.extend([a, b, b, a]);
        idx.extend([n, n + 1, n + 2, n, n + 2, n + 3]);
    };
    let tail = |k: f32, gain: f32| {
        // От бело-голубого к лиловому.
        let c = [0.75 - 0.25 * k, 0.92 - 0.5 * k, 1.0];
        [c[0], c[1], c[2], gain * (1.0 - k) * (1.0 - k)]
    };
    const PARTS: usize = 24;
    for i in 0..PARTS {
        let (a, b) = (i as f32 / PARTS as f32, (i + 1) as f32 / PARTS as f32);
        let wide = |k: f32| 11.0 * (1.0 - k) + 1.6;
        quad(-a * TAIL, -b * TAIL, 0.0, wide(a), wide(b), tail(a, 0.6), tail(b, 0.6));
        quad(-a * TAIL * 0.7, -b * TAIL * 0.7, 0.0, wide(a) * 0.45, wide(b) * 0.45, tail(a, 1.0), tail(b, 1.0));
    }
    // Искры, отставшие от хвоста.
    let mut r = slot_rng(7, 7);
    for _ in 0..26 {
        let k = r.range(0.08, 1.15);
        let y = r.range(-1.0, 1.0) * (3.0 + 9.0 * k);
        let s = r.range(1.3, 2.4);
        let x = -k * TAIL;
        let c = tail((k * 0.8).min(1.0), 0.8);
        quad(x - s, x + s, y, s, s, c, c);
    }
    // Голова: ярче белого, чтобы её подхватило свечение.
    for (s, c) in [(10.0, [0.7, 0.9, 1.1, 0.5]), (6.0, [4.4, 4.9, 5.4, 1.0])] {
        quad(-s, s, 0.0, s, s, c, c);
    }
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, col)
        .with_inserted_indices(Indices::U32(idx))
}

pub fn spawn(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let mat = materials.add(StandardMaterial { alpha_mode: AlphaMode::Blend, ..sky_material(Color::srgba(1.0, 1.0, 1.0, 0.0)) });
    commands
        .spawn((FollowCamera, Transform::default(), Visibility::Hidden, Comet))
        .with_child((Mesh3d(meshes.add(mesh())), MeshMaterial3d(mat.clone()), Transform::from_xyz(0.0, 0.0, -DISTANCE), bevy::light::NotShadowCaster));
    commands.insert_resource(CometMaterial(mat));
}

pub fn update(
    state: Res<SkyState>,
    mat: Res<CometMaterial>,
    mut called: ResMut<CometNow>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut comet: Query<(&mut Transform, &mut Visibility), With<Comet>>,
    mut shot: Local<Option<Option<f32>>>,
) {
    let shot = *shot.get_or_insert_with(|| std::env::var("DREAMORE_COMET").ok().and_then(|v| v.parse().ok()));
    let Ok((mut tf, mut vis)) = comet.single_mut() else { return };
    let t = now();
    let mine = called.0.map(|b| (b, ((t - b) / LIFE as f64) as f32));
    if mine.is_some_and(|(_, k)| !(0.0..1.0).contains(&k)) {
        called.0 = None;
    }
    let night = smoothstep(0.55, 0.9, state.stars) * (1.0 - state.overcast);
    let now_flying = if state.stars < 0.5 {
        None
    } else if let Some(k) = shot {
        Some(flight(3, k))
    } else if let Some((b, k)) = mine.filter(|(_, k)| *k < 1.0) {
        Some(flight(b as i64, k.max(0.0)))
    } else if crate::shot::active() {
        None
    } else {
        at(t)
    };
    let bright = now_flying.map_or(0.0, |f| night * smoothstep(0.0, 0.2, f.k) * (1.0 - smoothstep(0.7, 1.0, f.k)));
    let Some(f) = now_flying.filter(|_| bright > 0.0) else {
        vis.set_if_neq(Visibility::Hidden);
        return;
    };
    vis.set_if_neq(Visibility::Inherited);
    let dir = Quat::from_axis_angle(f.axis, f.k * ARC) * f.start;
    // Локальная −Z смотрит на комету, X — по ходу полёта: хвост остаётся позади.
    let z = -dir;
    let x = f.axis.cross(dir).normalize();
    tf.rotation = Quat::from_mat3(&Mat3::from_cols(x, z.cross(x), z));
    if let Some(mut m) = materials.get_mut(&mat.0) {
        m.base_color = Color::srgba(1.0, 1.0, 1.0, bright);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_few_every_night() {
        // Ночь — четыре отрезка подряд.
        let has = |s: i64| slot_rng(s, 0xFA11).next() < CHANCE;
        let nights = (0..2000).filter(|n| (0..4).any(|i| has(n * 4 + i))).count();
        assert!(nights > 1900, "{nights} ночей из 2000");
    }

    #[test]
    fn stays_above_the_horizon() {
        for s in 0..500 {
            for i in 0..=10 {
                let f = flight(s, i as f32 / 10.0);
                let d = Quat::from_axis_angle(f.axis, f.k * ARC) * f.start;
                assert!(d.y > 0.12 && (d.length() - 1.0).abs() < 1e-3, "{s}: {d}");
            }
        }
    }

    /// Куда смотреть на снимке с `DREAMORE_COMET=0.5`: cargo test comet_pose -- --ignored --nocapture
    #[test]
    #[ignore]
    fn comet_pose() {
        let f = flight(3, 0.5);
        let d = Quat::from_axis_angle(f.axis, f.k * ARC) * f.start;
        println!("yaw {:.0} pitch {:.0}", (-d.x).atan2(-d.z).to_degrees(), d.y.asin().to_degrees());
    }
}
