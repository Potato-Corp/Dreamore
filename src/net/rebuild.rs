//! Сборка игрока из пикселей (Update 5, этап 7): возродился или вошёл в мир — рассыпанные квадратные
//! пиксели его цветов слетаются снизу вверх в фигуру, она проступает, пиксели тают.
//!
//! Пиксели летят на тело в его настоящей позе: вершины каждый кадр проходят тот же скиннинг, что и сетка
//! (`posed`). Раньше брались вершины позы привязки, и фигура вырастала с разведёнными руками (T-поза).
//!
//! По сети ничего нового: каждый видит переход «мёртв → жив» и новый номер игрока сам (`avatar::sync`).
//! Один меш на сборку, меняется только пока она идёт. Фигуру прячет и показывает `avatar` (`hidden`).

use bevy::asset::RenderAssetUsages;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology, VertexAttributeValues};
use bevy::prelude::*;
use super::avatar_mesh::{self as shape, JOINTS};
use std::f32::consts::TAU;

const PIXELS: usize = 150;
/// Половина стороны пикселя, м.
const HALF: f32 = 0.042;
/// Полёт одного пикселя; последний встаёт в `GATHER`; фигура видна с `SHOW`; конец — `END`, с.
const FLY: f32 = 0.6;
const GATHER: f32 = 1.15;
const SHOW: f32 = 1.05;
const END: f32 = 1.5;

/// Пиксель: место на теле, откуда летит, когда стартует, цвет.
#[derive(Clone, Copy)]
struct Bit {
    /// Вершина в позе привязки и её суставы с весами.
    bind: Vec3,
    joints: [u16; 4],
    weights: [f32; 4],
    to: Vec3,
    from: Vec3,
    start: f32,
    color: [f32; 4],
}

#[derive(Component)]
pub struct Rebuild {
    avatar: Entity,
    joints: [Entity; JOINTS],
    t: f32,
    bits: Vec<Bit>,
}

/// Фигуры ещё не видно.
pub fn hidden(t: f32) -> bool {
    t < SHOW
}

pub fn done(t: f32) -> bool {
    t >= END
}

fn hash(i: usize, k: f32) -> f32 {
    ((i as f32 * 12.9898 + k * 78.233).sin() * 43758.547).fract().abs()
}

/// Пиксели по вершинам раскрашенного тела (ступни в нуле).
fn bits(points: &[[f32; 3]], colors: &[[f32; 4]], joints: &[[u16; 4]], weights: &[[f32; 4]]) -> Vec<Bit> {
    if points.is_empty() {
        return Vec::new();
    }
    let top = points.iter().fold(0.1f32, |m, p| m.max(p[1]));
    (0..PIXELS)
        .map(|i| {
            let v = ((hash(i, 1.0) * points.len() as f32) as usize).min(points.len() - 1);
            let to = Vec3::from(points[v]);
            let (a, r) = (hash(i, 2.0) * TAU, 0.7 + 0.9 * hash(i, 3.0));
            let from = Vec3::new(a.cos() * r, 0.05 + 2.2 * hash(i, 4.0), a.sin() * r);
            // Ступни раньше, голова позже.
            let start = (GATHER - FLY) * (0.75 * to.y / top + 0.25 * hash(i, 5.0)).clamp(0.0, 1.0);
            Bit {
                bind: to,
                joints: joints.get(v).copied().unwrap_or_default(),
                weights: weights.get(v).copied().unwrap_or([1.0, 0.0, 0.0, 0.0]),
                to,
                from,
                start,
                color: colors.get(v).copied().unwrap_or([1.0; 4]),
            }
        })
        .collect()
}

/// Место вершины на теле в позе `pose` (матрицы суставов в осях фигуры × обратные позы привязки).
fn posed(b: &Bit, pose: &[Mat4; JOINTS]) -> Vec3 {
    b.joints.iter().zip(b.weights).fold(Vec3::ZERO, |p, (j, w)| p + pose[(*j as usize).min(JOINTS - 1)].transform_point3(b.bind) * w)
}

/// Где пиксель в момент `t` и его размер 0..1.
fn at(b: &Bit, t: f32) -> (Vec3, f32) {
    let x = ((t - b.start) / FLY).clamp(0.0, 1.0);
    let k = x * x * (3.0 - 2.0 * x);
    // По дуге вокруг тела, а не по прямой.
    let swirl = Quat::from_rotation_y((1.0 - k) * 1.4);
    let p = swirl * b.from.lerp(b.to, k).with_y(0.0) + Vec3::Y * (b.from.y + (b.to.y - b.from.y) * k);
    let born = (t / 0.25).clamp(0.0, 1.0);
    let melt = 1.0 - ((t - SHOW) / (END - SHOW)).clamp(0.0, 1.0);
    (p, born * melt)
}

/// Меш всех пикселей: кубики без поворота — ровная сетка, как у пикселей экрана.
fn mesh(bits: &[Bit], t: f32) -> Mesh {
    let n = bits.len() * 24;
    let (mut pos, mut nor, mut col, mut idx) = (Vec::with_capacity(n), Vec::with_capacity(n), Vec::with_capacity(n), Vec::with_capacity(bits.len() * 36));
    for b in bits {
        let (c, size) = at(b, t);
        let h = HALF * size;
        for axis in Vec3::AXES {
            for n in [axis, -axis] {
                let u = if n.y.abs() > 0.5 { Vec3::X } else { Vec3::Y };
                let v = n.cross(u);
                let base = pos.len() as u32;
                for (a, e) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                    pos.push((c + (n + u * a + v * e) * h).to_array());
                    nor.push(n.to_array());
                    col.push(b.color);
                }
                idx.extend([0, 1, 2, 0, 2, 3].map(|i| base + i));
            }
        }
    }
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nor)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, col)
        .with_inserted_indices(Indices::U32(idx))
}

/// Начать сборку фигуры `avatar` с телом `body`.
pub fn start(commands: &mut Commands, meshes: &mut Assets<Mesh>, mat: &Handle<StandardMaterial>, (avatar, joints): (Entity, [Entity; JOINTS]), body: &Handle<Mesh>) {
    let Some(m) = meshes.get(body) else {
        return;
    };
    let (Some(VertexAttributeValues::Float32x3(p)), Some(VertexAttributeValues::Float32x4(c))) = (m.attribute(Mesh::ATTRIBUTE_POSITION), m.attribute(Mesh::ATTRIBUTE_COLOR)) else {
        return;
    };
    let (Some(VertexAttributeValues::Uint16x4(j)), Some(VertexAttributeValues::Float32x4(w))) = (m.attribute(Mesh::ATTRIBUTE_JOINT_INDEX), m.attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT)) else {
        return;
    };
    let bits = bits(p, c, j, w);
    let first = meshes.add(mesh(&bits, 0.0));
    commands.spawn((
        Rebuild { avatar, joints, t: 0.0, bits },
        Mesh3d(first),
        MeshMaterial3d(mat.clone()),
        // Меш меняется каждый кадр, а рамка у него была бы от первого.
        bevy::camera::visibility::NoFrustumCulling,
        NotShadowCaster,
        Transform::default(),
        Visibility::default(),
    ));
}

#[allow(clippy::type_complexity)]
pub fn play(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut q: Query<(Entity, &mut Rebuild, &Mesh3d, &mut Transform)>,
    bodies: Query<(&Transform, &GlobalTransform), Without<Rebuild>>,
    nodes: Query<&GlobalTransform>,
    mut unbind: Local<Option<[Mat4; JOINTS]>>,
) {
    for (e, mut r, m, mut tf) in &mut q {
        r.t += time.delta_secs().min(0.1);
        // Игрок ушёл или фигура пересоздана.
        let Ok((body, root)) = bodies.get(r.avatar) else {
            commands.entity(e).despawn();
            continue;
        };
        if done(r.t) {
            commands.entity(e).despawn();
            continue;
        }
        *tf = Transform::from_translation(body.translation).with_rotation(body.rotation);
        let unbind = unbind.get_or_insert_with(|| shape::binds().map(|b| b.inverse()));
        if let Ok(now) = nodes.get_many(r.joints) {
            let inv = root.to_matrix().inverse();
            let pose: [Mat4; JOINTS] = std::array::from_fn(|i| inv * now[i].to_matrix() * unbind[i]);
            for b in &mut r.bits {
                let p = posed(b, &pose);
                // Первый кадр новой фигуры: суставы ещё не расставлены.
                if p.is_finite() {
                    b.to = p;
                }
            }
        }
        if let Some(mut slot) = meshes.get_mut(&m.0) {
            *slot = mesh(&r.bits, r.t);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Опущенная рука: пиксели кисти — у кисти, а не там, где она в позе привязки.
    #[test]
    fn pixels_follow_the_pose() {
        let bind = shape::binds();
        let mesh = shape::build();
        let elbow = shape::ELBOWS[1];
        let bits = bits(&mesh.positions, &vec![[1.0; 4]; mesh.positions.len()], &mesh.joints, &mesh.weights);
        let rest = std::array::from_fn(|_| Mat4::IDENTITY);
        assert!(bits.iter().all(|b| posed(b, &rest).distance(b.bind) < 1e-3));
        // Предплечье поднято на полметра: за ним идут только его вершины.
        let up: [Mat4; JOINTS] = std::array::from_fn(|i| if i == elbow { bind[i] * bind[i].inverse() * Mat4::from_translation(Vec3::Y * 0.5) } else { Mat4::IDENTITY });
        let moved = bits.iter().filter(|b| posed(b, &up).y > b.bind.y + 0.3).count();
        assert!(moved > 0 && moved < bits.len() / 3, "{moved}");
    }

    #[test]
    fn pixels_gather_on_the_body_before_it_shows() {
        let body: Vec<[f32; 3]> = (0..400).map(|i| [0.2 * hash(i, 9.0), 1.8 * i as f32 / 400.0, 0.1]).collect();
        let b = bits(&body, &vec![[1.0, 0.0, 0.0, 1.0]; 400], &[], &[]);
        assert_eq!(b.len(), PIXELS);
        for bit in &b {
            assert!(at(bit, 0.0).0.distance(bit.to) > 0.2, "сначала рассыпаны");
            assert_eq!(at(bit, 0.0).1, 0.0);
            assert!(at(bit, GATHER).0.distance(bit.to) < 1e-3, "все на теле");
            assert_eq!(at(bit, END).1, 0.0, "растаяли");
            let mut last = at(bit, 0.0).0;
            for f in 1..90 {
                let p = at(bit, f as f32 / 60.0).0;
                assert!(p.distance(last) < 0.2, "без рывков");
                last = p;
            }
        }
        assert!(hidden(SHOW - 0.01) && !hidden(SHOW) && done(END));
        assert!(mesh(&b, 0.5).count_vertices() == PIXELS * 24);
    }
}
