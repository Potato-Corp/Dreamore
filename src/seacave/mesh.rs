//! Стены туннелей: surface nets по кускам `CHUNK`³, плоские грани (колотый камень).
//! Дно моря рисуем только у провалов (кромка), остальное дно — обычный рельеф.

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use super::plan::{Cave, hash3};

pub const CHUNK: i32 = 16;

pub fn chunk_counts(c: &Cave) -> IVec3 {
    (c.n - IVec3::ONE + IVec3::splat(CHUNK - 1)) / CHUNK
}

fn cell_vertex(c: &Cave, i: i32, j: i32, k: i32) -> Option<Vec3> {
    let mut corner = [0.0f32; 8];
    let (mut any_in, mut any_out) = (false, false);
    for (n, v) in corner.iter_mut().enumerate() {
        *v = c.at(i + (n & 1) as i32, j + ((n >> 1) & 1) as i32, k + ((n >> 2) & 1) as i32);
        if *v > 0.0 { any_in = true } else { any_out = true }
    }
    if !(any_in && any_out) {
        return None;
    }
    const EDGES: [(usize, usize); 12] = [(0, 1), (2, 3), (4, 5), (6, 7), (0, 2), (1, 3), (4, 6), (5, 7), (0, 4), (1, 5), (2, 6), (3, 7)];
    let pos = |n: usize| Vec3::new((n & 1) as f32, ((n >> 1) & 1) as f32, ((n >> 2) & 1) as f32);
    let (mut sum, mut cnt) = (Vec3::ZERO, 0.0);
    for (a, b) in EDGES {
        let (da, db) = (corner[a], corner[b]);
        if (da > 0.0) != (db > 0.0) {
            sum += pos(a).lerp(pos(b), da / (da - db));
            cnt += 1.0;
        }
    }
    let mut p = c.lo.as_vec3() + IVec3::new(i, j, k).as_vec3() + sum / cnt;
    // Сколы: вершины чуть сдвинуты, но у самого дна нет (иначе камень торчит из песка).
    let deep = ((c.bed_at(p.x, p.z) - p.y - 0.8) / 1.5).clamp(0.0, 1.0);
    let jit = |s: u32| (hash3(i, j, k, s) % 1000) as f32 / 1000.0 - 0.5;
    p += Vec3::new(jit(1), jit(2), jit(3)) * 0.35 * deep;
    Some(p)
}

#[derive(Default)]
struct Buf {
    pos: Vec<[f32; 3]>,
    nrm: Vec<[f32; 3]>,
    uv: Vec<[f32; 2]>,
    col: Vec<[f32; 4]>,
}

impl Buf {
    fn tri(&mut self, mut p: [Vec3; 3], face: Vec3, rgb: [f32; 3]) {
        let mut n = (p[1] - p[0]).cross(p[2] - p[0]);
        if n.length_squared() < 1e-10 {
            return;
        }
        if n.dot(face) < 0.0 {
            p.swap(1, 2);
            n = -n;
        }
        let n = n.normalize();
        let lin = Color::srgb(rgb[0], rgb[1], rgb[2]).to_linear();
        // Текстура проецируется по главной оси грани.
        let ax = n.abs();
        for q in p {
            let uv = if ax.y >= ax.x && ax.y >= ax.z { [q.x, q.z] } else if ax.x >= ax.z { [q.z, q.y] } else { [q.x, q.y] };
            self.pos.push(q.to_array());
            self.nrm.push(n.to_array());
            self.uv.push([uv[0] * 0.5, uv[1] * 0.5]);
            self.col.push([lin.red, lin.green, lin.blue, 1.0]);
        }
    }

    fn mesh(self) -> Option<Mesh> {
        if self.pos.is_empty() {
            return None;
        }
        let idx: Vec<u32> = (0..self.pos.len() as u32).collect();
        Some(
            Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
                .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.pos)
                .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.nrm)
                .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uv)
                .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.col)
                .with_inserted_indices(Indices::U32(idx)),
        )
    }
}

/// Песок кромки темнее цвета узла рельефа (подобрано по снимку).
const SAND_DIM: f32 = 0.85;

/// Цвет грани: у дна — как дно рядом, глубже — холодный сине-серый камень пятнами.
fn color(c: &Cave, at: Vec3, h: u32) -> [f32; 3] {
    let under = c.bed_at(at.x, at.z) - at.y;
    let t = ((under - 0.3) / 1.6).clamp(0.0, 1.0);
    let (xi, zi) = (at.x.round() as i32, at.z.round() as i32);
    // Как у рельефа: цвет узла с его наклоном (иначе кромка светлее дна вокруг).
    let nat = |x: i32, z: i32| crate::world::terrain::natural_height(x, z);
    let h0 = nat(xi, zi);
    let ny = Vec3::new(nat(xi - 1, zi) - nat(xi + 1, zi), 2.0, nat(xi, zi - 1) - nat(xi, zi + 1)).normalize().y;
    // Дно вокруг под тенью травы и водорослей темнее, чем голый меш: подгоняем на глаз.
    let sand = crate::world::terrain::node_color(xi, zi, h0, ny).map(|v| v * SAND_DIM);
    let v = (h % 1000) as f32 / 1000.0 * 0.07 - 0.035;
    let deep = ((under - 4.0) / 14.0).clamp(0.0, 1.0);
    let rock = [0.40 + v - 0.06 * deep, 0.44 + v - 0.04 * deep, 0.47 + v - 0.01 * deep];
    std::array::from_fn(|i| sand[i] + (rock[i] - sand[i]) * t)
}

/// Глубже стольких метров под дном моря стены — камень шахты (плиты, `rock_back`), выше —
/// песок кромки (материал рельефа). Второй отзыв: «текстура камня не та».
pub const DEEP: f32 = 1.6;

/// Грань глубоко под дном (камень), иначе кромка (песок).
pub fn is_deep(c: &Cave, at: Vec3) -> bool {
    c.bed_at(at.x, at.z) - at.y >= DEEP
}

/// Меш куска `ch` системы `c`: `deep` — только каменные грани, иначе только песчаные.
/// `None` — граней нет.
pub fn chunk_mesh(c: &Cave, ch: IVec3, deep: bool) -> Option<Mesh> {
    let mut b = Buf::default();
    let lo = ch * CHUNK;
    let hi = (lo + IVec3::splat(CHUNK)).min(c.n - IVec3::ONE);
    let axes = [IVec3::X, IVec3::Y, IVec3::Z];
    for j in lo.y..hi.y.min(lo.y + CHUNK) {
        for k in lo.z..hi.z.min(lo.z + CHUNK) {
            for i in lo.x..hi.x.min(lo.x + CHUNK) {
                let d0 = c.at(i, j, k);
                for (ax, e) in axes.iter().enumerate() {
                    let nb = IVec3::new(i, j, k) + *e;
                    if nb.x >= c.n.x || nb.y >= c.n.y || nb.z >= c.n.z {
                        continue;
                    }
                    let d1 = c.at(nb.x, nb.y, nb.z);
                    if (d0 > 0.0) == (d1 > 0.0) {
                        continue;
                    }
                    let (u, w) = match ax {
                        0 => (IVec3::Y, IVec3::Z),
                        1 => (IVec3::Z, IVec3::X),
                        _ => (IVec3::X, IVec3::Y),
                    };
                    let base = IVec3::new(i, j, k);
                    let cells = [base - u - w, base - w, base, base - u];
                    let mut q = [Vec3::ZERO; 4];
                    let mut ok = true;
                    for (s, cell) in cells.iter().enumerate() {
                        if cell.min_element() < 0 || cell.x >= c.n.x - 1 || cell.y >= c.n.y - 1 || cell.z >= c.n.z - 1 {
                            ok = false;
                            break;
                        }
                        match cell_vertex(c, cell.x, cell.y, cell.z) {
                            Some(p) => q[s] = p,
                            None => {
                                ok = false;
                                break;
                            }
                        }
                    }
                    if !ok {
                        continue;
                    }
                    let mid = (q[0] + q[1] + q[2] + q[3]) * 0.25;
                    // Обычное дно рисует рельеф; здесь только стены ходов и кромка провалов.
                    let (ci, ck) = (mid.x.floor() as i32 - c.lo.x, mid.z.floor() as i32 - c.lo.z);
                    if mid.y > c.bed_at(mid.x, mid.z) - 0.6 && !c.rim_col(ci, ck) {
                        continue;
                    }
                    if is_deep(c, mid) != deep {
                        continue;
                    }
                    let to_air = if d0 > 0.0 { e.as_vec3() } else { -e.as_vec3() };
                    let h = hash3(i, j, k, ax as u32 + 7);
                    let rgb = color(c, mid, h);
                    b.tri([q[0], q[1], q[2]], to_air, rgb);
                    b.tri([q[0], q[2], q[3]], to_air, rgb);
                }
            }
        }
    }
    b.mesh()
}
