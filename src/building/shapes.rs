//! Формы как маски октантов и их меши.

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

pub const FULL: u8 = 0xff;
pub const SLAB_LOW: u8 = 0b0011_0011;
pub const SLAB_HIGH: u8 = 0b1100_1100;

/// Столб: вертикальная пара октантов в четверти `q` (бит 0 — x, бит 1 — z).
pub fn pillar(q: u8) -> u8 {
    let low = 1u8 << ((q & 1) | (q & 2) << 1);
    low | low << 2
}

/// Лестница: нижняя плита и задняя половина верха. `rot` — где высокая сторона (−Z, −X, +Z, +X).
pub fn stairs(rot: u8, flip: bool) -> u8 {
    let back = [0x0f, 0x55, 0xf0, 0xaa][rot as usize % 4];
    if flip { SLAB_HIGH | (SLAB_LOW & back) } else { SLAB_LOW | (SLAB_HIGH & back) }
}

fn bit(p: IVec3) -> u8 {
    1 << (p.x | p.y << 1 | p.z << 2)
}

fn inside(p: IVec3) -> bool {
    p.cmpge(IVec3::ZERO).all() && p.cmplt(IVec3::splat(2)).all()
}

/// Маска из коробок, как можно меньше, в координатах клетки 0..1 (лестница — две).
pub fn boxes(mask: u8) -> Vec<(Vec3, Vec3)> {
    let mut left = mask;
    let mut out = Vec::new();
    // Крупные коробки раньше мелких.
    const SIZES: [[i32; 3]; 8] = [[2, 2, 2], [2, 1, 2], [2, 2, 1], [1, 2, 2], [2, 1, 1], [1, 2, 1], [1, 1, 2], [1, 1, 1]];
    let octant = |i: i32| IVec3::new(i & 1, i >> 1 & 1, i >> 2 & 1);
    for s in SIZES {
        let s = IVec3::from(s);
        for at in (0..8).map(octant) {
            if (at + s).cmpgt(IVec3::splat(2)).any() {
                continue;
            }
            let m = (0..8).map(octant).filter(|q| q.cmpge(at).all() && q.cmplt(at + s).all()).fold(0, |m, q| m | bit(q));
            if left & m == m {
                left &= !m;
                out.push((at.as_vec3() * 0.5, (at + s).as_vec3() * 0.5));
            }
        }
    }
    out
}

/// Стороны грани с нормалью `n`: положительные оси, u × v = n.
fn sides(n: IVec3) -> (IVec3, IVec3) {
    let a = n.abs();
    if n.max_element() > 0 { (a.zxy(), a.yzx()) } else { (a.yzx(), a.zxy()) }
}

/// Открытая грань: угол, две стороны (u × v по нормали), нормаль.
#[derive(Clone, Copy, Debug)]
pub struct Face {
    pub at: Vec3,
    pub u: Vec3,
    pub v: Vec3,
    pub n: IVec3,
}

/// Открытые грани октантов `own` в клетке с общей маской `all`; `neighbor(направление)` — маска
/// соседней клетки. Целая сторона клетки — одна грань 1×1 (если `merge`), иначе четвертинки.
pub fn faces(own: u8, all: u8, merge: bool, neighbor: impl Fn(IVec3) -> u8) -> Vec<Face> {
    let mut out = Vec::new();
    for n in super::grid::DIRS {
        let (u, v) = sides(n);
        let near = neighbor(n);
        for layer in 0..2 {
            let mut open = [false; 4];
            for (k, o) in open.iter_mut().enumerate() {
                let k = k as i32;
                let p = u * (k & 1) + v * (k >> 1) + n.abs() * layer;
                let q = p + n;
                let covered = if inside(q) { all & bit(q) != 0 } else { near & bit(q - n * 2) != 0 };
                *o = own & bit(p) != 0 && !covered;
            }
            let plane = n.abs().as_vec3() * (layer + i32::from(n.max_element() > 0)) as f32 * 0.5;
            let (uf, vf) = (u.as_vec3(), v.as_vec3());
            let mut push = |at: Vec3, size: f32| out.push(Face { at, u: uf * size, v: vf * size, n });
            if merge && open == [true; 4] {
                push(plane, 1.0);
                continue;
            }
            for (k, o) in open.iter().enumerate() {
                if *o {
                    push(plane + (uf * (k & 1) as f32 + vf * (k >> 1) as f32) * 0.5, 0.5);
                }
            }
        }
    }
    out
}

/// Буфер вершин для склейки граней.
#[derive(Default)]
pub struct Quads {
    pub pos: Vec<[f32; 3]>,
    pub nor: Vec<[f32; 3]>,
    pub uv: Vec<[f32; 2]>,
    pub idx: Vec<u32>,
}

impl Quads {
    pub fn quad(&mut self, at: Vec3, u: Vec3, v: Vec3, n: Vec3) {
        let b = self.pos.len() as u32;
        for (p, uv) in [(at, [0.0, 0.0]), (at + u, [1.0, 0.0]), (at + u + v, [1.0, 1.0]), (at + v, [0.0, 1.0])] {
            self.pos.push(p.to_array());
            self.nor.push(n.to_array());
            self.uv.push(uv);
        }
        self.idx.extend([b, b + 1, b + 2, b, b + 2, b + 3]);
    }

    /// Четыре угла против часовой стрелки.
    pub fn four(&mut self, p: [Vec3; 4], n: Vec3, uv: [[f32; 2]; 4]) {
        let b = self.pos.len() as u32;
        self.pos.extend(p.map(|p| p.to_array()));
        self.nor.extend([n.to_array(); 4]);
        self.uv.extend(uv);
        self.idx.extend([b, b + 1, b + 2, b, b + 2, b + 3]);
    }

    /// Обход и нормали согласованы, площади не нулевые.
    #[cfg(test)]
    pub fn check(&self) {
        assert!(!self.idx.is_empty() && self.pos.len() == self.uv.len() && self.pos.len() == self.nor.len());
        for t in self.idx.chunks(3) {
            let [a, b, c] = [0, 1, 2].map(|k| Vec3::from(self.pos[t[k] as usize]));
            let n = Vec3::from(self.nor[t[0] as usize]);
            assert!((b - a).cross(c - a).normalize().dot(n) > 0.99, "{a} {b} {c} {n}");
        }
    }

    pub fn mesh(self) -> Mesh {
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.pos)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.nor)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uv)
            .with_inserted_indices(Indices::U32(self.idx))
    }
}

/// Меш одной части; начало координат — середина клетки.
pub fn part_mesh(mask: u8) -> Mesh {
    let mut q = Quads::default();
    for f in faces(mask, mask, true, |_| 0) {
        q.quad(f.at - 0.5, f.u, f.v, f.n.as_vec3());
    }
    q.mesh()
}

/// Меш призрака (начало — угол клетки). Цвет вершины — какие стороны квадрата (−u, +u, −v, +v)
/// настоящий край формы; `uv.x < -1` — оболочка ореола: вывернута наизнанку, её раздувает шейдер.
/// `side` — вторая клетка станции.
pub fn ghost_mesh(mask: u8, side: Option<IVec3>) -> Mesh {
    let mut q = Quads::default();
    let mut edges: Vec<[f32; 4]> = Vec::new();
    let mut list = faces(mask, mask, false, |d| if side == Some(d) { mask } else { 0 });
    if let Some(s) = side {
        list.extend(faces(mask, mask, false, |d| if d == -s { mask } else { 0 }).into_iter().map(|f| Face { at: f.at + s.as_vec3(), ..f }));
    }
    for f in &list {
        // Рядом такая же грань в той же плоскости — это не край.
        let same = |shift: Vec3| list.iter().any(|g| g.n == f.n && g.at.distance(f.at + shift) < 1e-3);
        let e = [-f.u, f.u, -f.v, f.v].map(|s| if same(s) { 0.0 } else { 1.0 });
        q.quad(f.at, f.u, f.v, f.n.as_vec3());
        edges.extend([e; 4]);
    }
    // Станция — одна длинная коробка.
    let shell = side.map_or_else(|| boxes(mask), |s| vec![(s.as_vec3().min(Vec3::ZERO), s.as_vec3().max(Vec3::ZERO) + 1.0)]);
    halo(&mut q, &mut edges, shell);
    q.mesh().with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, edges)
}

/// Призрак тонкой коробки (дверь, люк): грани режутся на квадраты до полуклетки.
pub fn ghost_box(lo: Vec3, hi: Vec3) -> Mesh {
    ghost_boxes(&[(lo, hi)])
}

/// Призрак из нескольких коробок (мебель).
pub fn ghost_boxes(list: &[(Vec3, Vec3)]) -> Mesh {
    let mut q = Quads::default();
    let mut edges: Vec<[f32; 4]> = Vec::new();
    for (n, &(lo, hi)) in list.iter().flat_map(|b| super::grid::DIRS.map(|n| (n, b))) {
        let (u, v) = sides(n);
        let (u, v) = (u.as_vec3() * (hi - lo), v.as_vec3() * (hi - lo));
        let at = lo + n.as_vec3().max(Vec3::ZERO) * (hi - lo);
        let count = |s: Vec3| (s.length() * 2.0 - 1e-3).ceil().max(1.0) as i32;
        let (nu, nv) = (count(u), count(v));
        let (du, dv) = (u / nu as f32, v / nv as f32);
        for i in 0..nu {
            for k in 0..nv {
                q.quad(at + du * i as f32 + dv * k as f32, du, dv, n.as_vec3());
                edges.extend([[i == 0, i == nu - 1, k == 0, k == nv - 1].map(|e| f32::from(u8::from(e))); 4]);
            }
        }
    }
    halo(&mut q, &mut edges, list.to_vec());
    q.mesh().with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, edges)
}

/// Призрак стекла: те же грани, верх и низ светятся; ореол — по коробкам.
pub fn ghost_thin(mut q: Quads, shell: Vec<(Vec3, Vec3)>) -> Mesh {
    let mut edges = Vec::new();
    for f in q.uv.chunks(4) {
        edges.extend([if f[0][0] < -5.0 { [1.0; 4] } else { [0.0, 0.0, 1.0, 1.0] }; 4]);
    }
    for (k, uv) in q.uv.iter_mut().enumerate() {
        *uv = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]][k % 4];
    }
    halo(&mut q, &mut edges, shell);
    q.mesh().with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, edges)
}

/// Оболочки ореола.
fn halo(q: &mut Quads, edges: &mut Vec<[f32; 4]>, shell: Vec<(Vec3, Vec3)>) {
    for (lo, hi) in shell {
        for n in super::grid::DIRS {
            let (u, v) = sides(n);
            let (u, v, size) = (u.as_vec3(), v.as_vec3(), hi - lo);
            let first = q.pos.len();
            // Обход наоборот: видны только дальние стенки оболочки.
            q.quad(lo + n.as_vec3().max(Vec3::ZERO) * size, v * size, u * size, n.as_vec3());
            for k in first..q.pos.len() {
                q.nor[k] = (Vec3::from(q.pos[k]) - (lo + hi) * 0.5).signum().to_array();
                q.uv[k] = [-10.0, 0.0];
            }
            edges.extend([[0.0; 4]; 4]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_have_the_right_size() {
        assert_eq!(SLAB_LOW | SLAB_HIGH, FULL);
        assert_eq!(SLAB_LOW & SLAB_HIGH, 0);
        assert_eq!((0..4).fold(0, |m, q| m | pillar(q)), FULL);
        for q in 0..4 {
            assert_eq!(pillar(q).count_ones(), 2);
            assert_eq!(boxes(pillar(q)).len(), 1);
        }
        for r in 0..4 {
            for f in [false, true] {
                assert_eq!(stairs(r, f).count_ones(), 6);
                assert_eq!(boxes(stairs(r, f)).len(), 2, "лестница — две коробки");
            }
        }
        assert_eq!(boxes(FULL), vec![(Vec3::ZERO, Vec3::ONE)]);
        // Любая маска раскладывается точно.
        for m in 1..=255u8 {
            let v: f32 = boxes(m).iter().map(|(a, b)| (*b - *a).element_product()).sum();
            assert!((v * 8.0 - m.count_ones() as f32).abs() < 1e-4);
        }
    }

    #[test]
    fn faces_look_outside() {
        for m in [FULL, SLAB_LOW, stairs(1, false), pillar(3)] {
            for f in faces(m, m, true, |_| 0) {
                assert!(f.u.cross(f.v).dot(f.n.as_vec3()) > 0.0, "{f:?}");
                let inside = f.at + (f.u + f.v) * 0.5 - f.n.as_vec3() * 0.1;
                assert!(m & (1 << crate::building::grid::octant_at(inside)) != 0);
            }
        }
        assert_eq!(faces(FULL, FULL, true, |_| 0).len(), 6);
        assert_eq!(faces(FULL, FULL, true, |d| if d == IVec3::X { FULL } else { 0 }).len(), 5, "между полными блоками грани нет");
        assert_eq!(faces(FULL, FULL, true, |d| if d == IVec3::X { SLAB_LOW } else { 0 }).len(), 7, "плита закрывает половину стороны");
    }

    #[test]
    fn ghost_mesh_is_valid() {
        let door = ghost_box(Vec3::new(0.0, 0.0, 0.8), Vec3::new(1.0, 2.0, 1.0));
        // Две большие стороны 2×4, два бока 1×4, верх и низ 2×1, ореол 6.
        assert_eq!(door.count_vertices(), (16 + 8 + 4 + 6) * 4);
        assert_eq!(door.attribute(Mesh::ATTRIBUTE_COLOR).unwrap().len(), door.count_vertices());
        for (m, side) in [(FULL, None), (SLAB_HIGH, None), (stairs(2, true), None), (FULL, Some(IVec3::NEG_X))] {
            let mesh = ghost_mesh(m, side);
            let n = mesh.count_vertices();
            assert!(mesh.indices().unwrap().iter().all(|i| i < n));
            assert_eq!(mesh.attribute(Mesh::ATTRIBUTE_COLOR).unwrap().len(), n);
        }
    }
}
