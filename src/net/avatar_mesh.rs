//! Цельная фигура игрока одной сеткой (Prerelease 4.2, этап 2): те же части, что раньше были
//! отдельными капсулами (`avatar`: живот, грудь, голова-шар, плечо, предплечье, бедро, голень), но
//! слитые в одну гладкую поверхность, без швов и складок на стыках.
//!
//! Устройство:
//! - Поле расстояний (SDF): капсулы частей в «позе A» (ноги и руки разведены, иначе соседние бёдра
//!   срастаются), склеенные мягким объединением `smin` — на стыках плавный переход вместо складки.
//! - Поверхность — «surface nets» по сетке `CELL`: вершина в каждой клетке, где поле меняет знак,
//!   притянута к поверхности; нормали — градиент поля, гладкие.
//! - Скиннинг: каждая вершина привязана к 1–4 суставам по близости к частям (`SOFT`), поэтому сгибы
//!   плавные. Левая конечность к правой не привязывается. Позы суставов прежние (`body::solve`).
//! - Обратные позы привязки — глобальные позы суставов в той же позе A (`binds`): сустав в покое
//!   (`Transform` без поворота) сводит руки и ноги обратно вниз.
//!
//! Строится один раз при запуске, общая для всех фигур; цвет — материал по нику.

use super::body;
use bevy::math::{Mat4, Quat, Vec3};

/// Порядок суставов: так же идут `SkinnedMesh::joints` и `binds`.
pub const PELVIS: usize = 0;
pub const WAIST: usize = 1;
pub const CHEST: usize = 2;
pub const NECK: usize = 3;
pub const HIPS: [usize; 2] = [4, 5];
pub const KNEES: [usize; 2] = [6, 7];
pub const SHOULDERS: [usize; 2] = [8, 9];
pub const ELBOWS: [usize; 2] = [10, 11];
pub const JOINTS: usize = 12;

/// Размеры частей (м): радиусы и длины цилиндров капсул. Суставы — в `body`.
pub const BELLY_R: f32 = 0.27;
pub const BELLY_LEN: f32 = 0.1;
pub const BELLY_UP: f32 = 0.12;
pub const CHEST_R: f32 = 0.28;
pub const CHEST_LEN: f32 = 0.12;
pub const CHEST_UP: f32 = 0.22;
pub const HEAD_R: f32 = 0.235;
pub const ARM_R: f32 = 0.11;
pub const FOREARM_R: f32 = 0.105;
pub const FOREARM_LEN: f32 = 0.15;
pub const THIGH_R: f32 = 0.135;
pub const SHIN_R: f32 = 0.125;
/// Руки чуть в стороны от плеча (по X), как раньше.
pub const ARM_X: f32 = 0.03;
/// Тело сплющено спереди назад.
const FLAT_Z: f32 = 0.8;

/// Поза привязки: ноги и руки разведены (рад), чтобы части не слиплись.
const LEG_OUT: f32 = 0.3;
const ARM_OUT: f32 = 0.7;
/// Шаг сетки, мягкость стыков и ширина плавной привязки к суставам (м).
const CELL: f32 = 0.018;
const BLEND: f32 = 0.035;
const SOFT: f32 = 0.022;

/// Часть тела: капсула от `a` до `b` радиуса `r` (в позе привязки), сплющенная или нет, на суставе.
#[derive(Clone, Copy, Debug)]
struct Part {
    a: Vec3,
    b: Vec3,
    r: f32,
    flat: bool,
    joint: usize,
    /// −1 левая, 1 правая, 0 — середина тела.
    side: f32,
}

impl Part {
    fn dist(&self, p: Vec3) -> f32 {
        let s = if self.flat { Vec3::new(1.0, 1.0, 1.0 / FLAT_Z) } else { Vec3::ONE };
        // Сплющивание вокруг середины части: поле от растянутой точки, его ноль — ровно сплющенная капсула.
        let c = (self.a + self.b) * 0.5;
        let q = c + (p - c) * s;
        let ab = self.b - self.a;
        let t = if ab.length_squared() > 1e-8 { ((q - self.a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
        let d = (q - (self.a + ab * t)).length() - self.r;
        if self.flat { d * FLAT_Z } else { d }
    }
}

/// Мягкий минимум (полиномиальный): на стыке частей поверхность скругляется на `k`.
fn smin(a: f32, b: f32, k: f32) -> f32 {
    let h = (0.5 + 0.5 * (b - a) / k).clamp(0.0, 1.0);
    b + (a - b) * h - k * h * (1.0 - h)
}

/// Глобальные позы суставов в позе привязки (в осях фигуры, ступни в нуле).
pub fn binds() -> [Mat4; JOINTS] {
    let mut g = [Mat4::IDENTITY; JOINTS];
    let at = |parent: Mat4, t: Vec3, r: Quat| parent * Mat4::from_rotation_translation(r, t);
    let above = |up: f32| up - body::WAIST_UP - body::CHEST_AT;
    g[PELVIS] = at(Mat4::IDENTITY, Vec3::Y * body::HIP_Y, Quat::IDENTITY);
    g[WAIST] = at(g[PELVIS], Vec3::Y * body::WAIST_UP, Quat::IDENTITY);
    g[CHEST] = at(g[WAIST], Vec3::Y * body::CHEST_AT, Quat::IDENTITY);
    g[NECK] = at(g[CHEST], Vec3::Y * above(body::NECK_UP), Quat::IDENTITY);
    for i in 0..2 {
        let side = body::SIDES[i];
        g[HIPS[i]] = at(g[PELVIS], Vec3::X * side * body::HIP_X, Quat::from_rotation_z(side * LEG_OUT));
        g[KNEES[i]] = at(g[HIPS[i]], Vec3::NEG_Y * body::THIGH, Quat::IDENTITY);
        g[SHOULDERS[i]] = at(g[CHEST], Vec3::new(side * body::SHOULDER_X, above(body::SHOULDER_UP), 0.0), Quat::from_rotation_z(side * ARM_OUT));
        g[ELBOWS[i]] = at(g[SHOULDERS[i]], Vec3::NEG_Y * body::UPPER_ARM, Quat::IDENTITY);
    }
    g
}

fn parts(g: &[Mat4; JOINTS]) -> Vec<Part> {
    let mut out = Vec::new();
    let mut add = |joint: usize, a: Vec3, b: Vec3, r: f32, flat: bool, side: f32| {
        out.push(Part { a: g[joint].transform_point3(a), b: g[joint].transform_point3(b), r, flat, joint, side });
    };
    let y = |v: f32| Vec3::Y * v;
    add(PELVIS, y(BELLY_UP - BELLY_LEN * 0.5), y(BELLY_UP + BELLY_LEN * 0.5), BELLY_R, true, 0.0);
    let chest_at = CHEST_UP - body::CHEST_AT;
    add(CHEST, y(chest_at - CHEST_LEN * 0.5), y(chest_at + CHEST_LEN * 0.5), CHEST_R, true, 0.0);
    add(NECK, y(body::HEAD_UP), y(body::HEAD_UP), HEAD_R, false, 0.0);
    for i in 0..2 {
        let side = body::SIDES[i];
        add(HIPS[i], Vec3::ZERO, y(-body::THIGH), THIGH_R, false, side);
        add(KNEES[i], Vec3::ZERO, y(-(body::SHIN - SHIN_R)), SHIN_R, false, side);
        let x = Vec3::X * side * ARM_X;
        add(SHOULDERS[i], x, x + y(-body::UPPER_ARM), ARM_R, false, side);
        add(ELBOWS[i], x, x + y(-FOREARM_LEN), FOREARM_R, false, side);
    }
    out
}

fn field(parts: &[Part], p: Vec3) -> f32 {
    parts.iter().fold(f32::MAX, |f, part| {
        let d = part.dist(p);
        if f == f32::MAX { d } else { smin(f, d, BLEND) }
    })
}

fn gradient(parts: &[Part], p: Vec3) -> Vec3 {
    let e = CELL * 0.3;
    let d = |v: Vec3| field(parts, p + v) - field(parts, p - v);
    Vec3::new(d(Vec3::X * e), d(Vec3::Y * e), d(Vec3::Z * e)) / (2.0 * e)
}

/// Готовая сетка: вершины в позе привязки, нормали, треугольники и привязка к суставам.
pub struct BodyMesh {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub indices: Vec<u32>,
    pub joints: Vec<[u16; 4]>,
    pub weights: Vec<[f32; 4]>,
}

/// Привязка вершины: до 4 суставов с весами по близости к частям.
fn skin(parts: &[Part], p: Vec3) -> ([u16; 4], [f32; 4]) {
    let ds: Vec<f32> = parts.iter().map(|part| part.dist(p)).collect();
    let near = ds.iter().copied().fold(f32::MAX, f32::min);
    let mut per = [0.0f32; JOINTS];
    for (part, d) in parts.iter().zip(&ds) {
        // Левая рука или нога правую сторону не тянет (и наоборот).
        if part.side != 0.0 && p.x * part.side < -0.01 {
            continue;
        }
        per[part.joint] += (-(d - near).max(0.0) / SOFT).exp();
    }
    let mut order: Vec<usize> = (0..JOINTS).collect();
    order.sort_by(|a, b| per[*b].total_cmp(&per[*a]));
    let mut j = [0u16; 4];
    let mut w = [0.0f32; 4];
    for k in 0..4 {
        j[k] = order[k] as u16;
        // Совсем слабые привязки отбрасываются: меньше дрожи от дальних суставов.
        w[k] = if per[order[k]] > per[order[0]] * 0.04 { per[order[k]] } else { 0.0 };
    }
    let sum: f32 = w.iter().sum();
    if sum > 0.0 {
        for x in &mut w {
            *x /= sum;
        }
    } else {
        w = [1.0, 0.0, 0.0, 0.0];
    }
    (j, w)
}

pub fn build() -> BodyMesh {
    let g = binds();
    let parts = parts(&g);
    let (mut lo, mut hi) = (Vec3::MAX, Vec3::MIN);
    for p in &parts {
        let r = p.r / if p.flat { FLAT_Z } else { 1.0 };
        lo = lo.min(p.a.min(p.b) - Vec3::splat(r));
        hi = hi.max(p.a.max(p.b) + Vec3::splat(r));
    }
    lo -= Vec3::splat(CELL * 2.0);
    hi += Vec3::splat(CELL * 2.0);
    let n = ((hi - lo) / CELL).ceil().as_uvec3() + 1;
    let (nx, ny, nz) = (n.x as usize, n.y as usize, n.z as usize);
    let at = |i: usize, j: usize, k: usize| lo + Vec3::new(i as f32, j as f32, k as f32) * CELL;
    let idx = |i: usize, j: usize, k: usize| (k * ny + j) * nx + i;
    let mut f = vec![0.0f32; nx * ny * nz];
    for k in 0..nz {
        for j in 0..ny {
            for i in 0..nx {
                f[idx(i, j, k)] = field(&parts, at(i, j, k));
            }
        }
    }

    // Вершина в каждой клетке со сменой знака: среднее точек пересечения рёбер, потом к поверхности.
    const CORNERS: [[usize; 3]; 8] = [[0, 0, 0], [1, 0, 0], [0, 1, 0], [1, 1, 0], [0, 0, 1], [1, 0, 1], [0, 1, 1], [1, 1, 1]];
    const EDGES: [[usize; 2]; 12] = [[0, 1], [2, 3], [4, 5], [6, 7], [0, 2], [1, 3], [4, 6], [5, 7], [0, 4], [1, 5], [2, 6], [3, 7]];
    let cells = (nx - 1) * (ny - 1) * (nz - 1);
    let cell = |i: usize, j: usize, k: usize| (k * (ny - 1) + j) * (nx - 1) + i;
    let mut vert = vec![u32::MAX; cells];
    let mut m = BodyMesh { positions: Vec::new(), normals: Vec::new(), indices: Vec::new(), joints: Vec::new(), weights: Vec::new() };
    for k in 0..nz - 1 {
        for j in 0..ny - 1 {
            for i in 0..nx - 1 {
                let v: [f32; 8] = CORNERS.map(|c| f[idx(i + c[0], j + c[1], k + c[2])]);
                let inside = v.iter().filter(|x| **x < 0.0).count();
                if inside == 0 || inside == 8 {
                    continue;
                }
                let (mut sum, mut cnt) = (Vec3::ZERO, 0.0);
                for e in EDGES {
                    let (a, b) = (v[e[0]], v[e[1]]);
                    if (a < 0.0) != (b < 0.0) {
                        let t = a / (a - b);
                        let pa = Vec3::new(CORNERS[e[0]][0] as f32, CORNERS[e[0]][1] as f32, CORNERS[e[0]][2] as f32);
                        let pb = Vec3::new(CORNERS[e[1]][0] as f32, CORNERS[e[1]][1] as f32, CORNERS[e[1]][2] as f32);
                        sum += pa + (pb - pa) * t;
                        cnt += 1.0;
                    }
                }
                let mut p = at(i, j, k) + sum / cnt * CELL;
                for _ in 0..2 {
                    let gr = gradient(&parts, p);
                    let l2 = gr.length_squared();
                    if l2 > 1e-6 {
                        p -= gr * (field(&parts, p) / l2);
                    }
                }
                let nrm = gradient(&parts, p).normalize_or(Vec3::Y);
                let (jj, ww) = skin(&parts, p);
                vert[cell(i, j, k)] = m.positions.len() as u32;
                m.positions.push(p.to_array());
                m.normals.push(nrm.to_array());
                m.joints.push(jj);
                m.weights.push(ww);
            }
        }
    }

    // Четырёхугольник на каждое ребро сетки со сменой знака: из четырёх клеток вокруг ребра.
    let dims = [nx, ny, nz];
    for k in 0..nz {
        for j in 0..ny {
            for i in 0..nx {
                let p = [i, j, k];
                let a = f[idx(i, j, k)];
                for axis in 0..3 {
                    let (u, w) = ((axis + 1) % 3, (axis + 2) % 3);
                    if p[axis] + 1 >= dims[axis] || p[u] == 0 || p[w] == 0 || p[u] >= dims[u] - 1 || p[w] >= dims[w] - 1 {
                        continue;
                    }
                    let mut q = p;
                    q[axis] += 1;
                    let b = f[idx(q[0], q[1], q[2])];
                    if (a < 0.0) == (b < 0.0) {
                        continue;
                    }
                    let corner = |du: usize, dw: usize| {
                        let mut c = p;
                        c[u] = c[u] + du - 1;
                        c[w] = c[w] + dw - 1;
                        vert[cell(c[0], c[1], c[2])]
                    };
                    let quad = [corner(0, 0), corner(1, 0), corner(1, 1), corner(0, 1)];
                    if quad.contains(&u32::MAX) {
                        continue;
                    }
                    // Внутри с начала ребра — наружу по оси: обход против часовой, если смотреть снаружи.
                    let tris = if a < 0.0 { [quad[0], quad[1], quad[2], quad[0], quad[2], quad[3]] } else { [quad[0], quad[2], quad[1], quad[0], quad[3], quad[2]] };
                    m.indices.extend(tris);
                }
            }
        }
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_closed_smooth_body() {
        let m = build();
        let n = m.positions.len();
        eprintln!("фигура: {n} вершин, {} треугольников", m.indices.len() / 3);
        assert!((4_000..80_000).contains(&n), "вершин {n}");
        assert!(m.indices.len() % 3 == 0 && m.indices.iter().all(|i| (*i as usize) < n));
        assert!(m.positions.iter().chain(&m.normals).flatten().all(|v| v.is_finite()), "без NaN");
        // Все треугольники смотрят наружу (по нормали поля).
        let p = |i: u32| Vec3::from(m.positions[i as usize]);
        let mut wrong = 0;
        for t in m.indices.chunks(3) {
            let face = (p(t[1]) - p(t[0])).cross(p(t[2]) - p(t[0]));
            let nrm = Vec3::from(m.normals[t[0] as usize]) + Vec3::from(m.normals[t[1] as usize]) + Vec3::from(m.normals[t[2] as usize]);
            wrong += usize::from(face.dot(nrm) < 0.0);
        }
        assert!(wrong * 100 < m.indices.len() / 3, "вывернутых треугольников {wrong}");
        // Замкнутая поверхность: каждое ребро ровно у двух треугольников.
        let mut edges = std::collections::HashMap::new();
        for t in m.indices.chunks(3) {
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                *edges.entry((a.min(b), a.max(b))).or_insert(0) += 1;
            }
        }
        let open = edges.values().filter(|c| **c != 2).count();
        assert!(open * 1000 < edges.len(), "дыр {open} из {}", edges.len());
        // Ростом как раньше: от земли до макушки около 1,8 м.
        let (lo, hi) = m.positions.iter().fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v[1]), hi.max(v[1])));
        assert!(lo > -0.1 && lo < 0.05 && (1.7..1.9).contains(&hi), "{lo}..{hi}");
    }

    #[test]
    fn skin_weights_are_sane() {
        let m = build();
        for (j, w) in m.joints.iter().zip(&m.weights) {
            assert!((w.iter().sum::<f32>() - 1.0).abs() < 1e-4 && w.iter().all(|x| *x >= 0.0));
            assert!(j.iter().all(|x| (*x as usize) < JOINTS));
        }
        // Стопа — только на голени своей стороны, макушка — на шее, кисть — на локте.
        let find = |pred: &dyn Fn(Vec3) -> bool| m.positions.iter().position(|p| pred(Vec3::from(*p))).unwrap();
        let foot = find(&|p| p.y < 0.03 && p.x > 0.1);
        assert_eq!(m.joints[foot][0] as usize, KNEES[1]);
        assert!(m.weights[foot][0] > 0.99, "{:?}", m.weights[foot]);
        let top = m.positions.iter().enumerate().max_by(|a, b| a.1[1].total_cmp(&b.1[1])).unwrap().0;
        assert_eq!(m.joints[top][0] as usize, NECK);
        // Ни одна вершина справа не тянется левой ногой или рукой.
        for (p, (j, w)) in m.positions.iter().zip(m.joints.iter().zip(&m.weights)) {
            if p[0] > 0.05 {
                for (x, wx) in j.iter().zip(w) {
                    let left = [HIPS[0], KNEES[0], SHOULDERS[0], ELBOWS[0]].contains(&(*x as usize));
                    assert!(!left || *wx == 0.0, "вершина {p:?} на левой стороне");
                }
            }
        }
    }

    #[test]
    fn rest_pose_brings_limbs_down() {
        // Сустав в покое (без поворота) сводит разведённую в позе привязки ногу вниз: стопа под бедром.
        let g = binds();
        let rest_knee = Mat4::from_translation(Vec3::new(body::HIP_X, body::HIP_Y - body::THIGH, 0.0));
        let foot_bind = g[KNEES[1]].transform_point3(Vec3::NEG_Y * (body::SHIN - SHIN_R));
        let foot_rest = (rest_knee * g[KNEES[1]].inverse()).transform_point3(foot_bind);
        assert!((foot_rest.x - body::HIP_X).abs() < 1e-4 && (foot_rest.y - (body::HIP_Y - body::THIGH - body::SHIN + SHIN_R)).abs() < 1e-4, "{foot_rest}");
    }
}
