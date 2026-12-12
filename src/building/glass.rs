//! Стеклянная панель и материал стекла. Панель занимает клетку целиком (`FULL`), а бьют и держат тело
//! тонкие полосы: биты 0–3 `orient` — связи с соседями (+X, −X, +Z, −Z), их ведёт `Grid::relink`,
//! бит 4 — ось одинокой панели (0 — X, 1 — Z).

use super::blocks::Form;
use super::grid::{DIRS, Part};
use super::shapes::Quads;
use bevy::prelude::*;

/// Толщина стекла, клеток.
pub const THICK: f32 = 2.0 / 16.0;
/// Бит оси одинокой панели.
pub const ALONG_Z: u16 = 16;
/// Связи по порядку битов.
pub const SIDES: [IVec3; 4] = [DIRS[0], DIRS[1], DIRS[4], DIRS[5]];

/// Плечи панели: без соседей или с одним — прямая через всю клетку.
fn arms(orient: u16) -> u16 {
    let links = orient & 15;
    match links.count_ones() {
        0 if orient & ALONG_Z != 0 => 0b1100,
        0 => 0b0011,
        1 if links & 0b0011 != 0 => 0b0011,
        1 => 0b1100,
        _ => links,
    }
}

/// Полосы панели: (вдоль Z ли, от, до).
fn lines(orient: u16) -> Vec<(bool, f32, f32)> {
    let a = arms(orient);
    let h = THICK * 0.5;
    [(false, a & 3), (true, a >> 2)]
        .into_iter()
        .filter(|l| l.1 != 0)
        .map(|(z, m)| (z, if m & 2 != 0 { 0.0 } else { 0.5 - h }, if m & 1 != 0 { 1.0 } else { 0.5 + h }))
        .collect()
}

pub fn boxes(orient: u16) -> Vec<(Vec3, Vec3)> {
    let (a, b) = (0.5 - THICK * 0.5, 0.5 + THICK * 0.5);
    lines(orient)
        .into_iter()
        .map(|(z, lo, hi)| if z { (Vec3::new(a, 0.0, lo), Vec3::new(b, 1.0, hi)) } else { (Vec3::new(lo, 0.0, a), Vec3::new(hi, 1.0, b)) })
        .collect()
}

/// Сплошной торец (см. glass.wesl).
const RIM: [f32; 2] = [-10.0, 0.0];

/// Меш панели; `base` — угол клетки.
fn pane(q: &mut Quads, base: Vec3, orient: u16) {
    for (z, lo, hi) in lines(orient) {
        let (dir, side) = if z { (Vec3::Z, Vec3::X) } else { (Vec3::X, Vec3::Z) };
        let mid = base + side * 0.5;
        let half = side * THICK * 0.5;
        // Половинами: боковая рама только у свободного края.
        for (from, to, bit) in [(lo, 0.5, 2), (0.5, hi, 1)] {
            let linked = (orient >> if z { 2 } else { 0 }) & bit != 0;
            let add = if linked { 10.0 } else { 0.0 };
            wall(q, [mid + dir * from, mid + dir * to], [half, half], [from + add, to + add]);
        }
        // Торец на стыке не нужен: просвечивал бы полосой.
        for (at, n, bit) in [(lo, -dir, 2), (hi, dir, 1)] {
            if (orient >> if z { 2 } else { 0 }) & bit == 0 {
                end(q, mid + dir * at, n);
            }
        }
    }
}

/// Торец стенки: `n` — наружу.
pub fn end(q: &mut Quads, at: Vec3, n: Vec3) {
    let w = Vec3::Y.cross(n) * THICK;
    let p = at - w * 0.5;
    q.four([p, p + w, p + w + Vec3::Y, p + Vec3::Y], n, [RIM; 4]);
}

/// Стенка высотой в клетку по отрезку: две стороны, верх и низ. `half` — полутолщина на концах, `uv` — путь по x.
pub fn wall(q: &mut Quads, [a, b]: [Vec3; 2], [ha, hb]: [Vec3; 2], uv: [f32; 2]) {
    let up = Vec3::Y;
    for s in [1.0, -1.0] {
        let (p0, p1) = (a + ha * s, b + hb * s);
        let n = (p1 - p0).cross(up).normalize_or_zero();
        let face = [[uv[0], 0.0], [uv[1], 0.0], [uv[1], 1.0], [uv[0], 1.0]];
        // Нормаль должна смотреть наружу, от середины.
        if n.dot(ha * s) > 0.0 {
            q.four([p0, p1, p1 + up, p0 + up], n, face);
        } else {
            q.four([p1, p0, p0 + up, p1 + up], -n, [face[1], face[0], face[3], face[2]]);
        }
    }
    for (y, n) in [(1.0, up), (0.0, -up)] {
        let o = up * y;
        let p = [a - ha + o, b - hb + o, b + hb + o, a + ha + o];
        let turn = (p[1] - p[0]).cross(p[3] - p[0]).dot(n) > 0.0;
        q.four(if turn { p } else { [p[0], p[3], p[2], p[1]] }, n, [RIM; 4]);
    }
}

/// Меш тонкой части в координатах главной клетки.
pub fn build(q: &mut Quads, base: Vec3, part: Part) {
    match part.block.form() {
        Form::Pane => pane(q, base, part.orient),
        Form::Curve => super::curved_glass::build(q, base, part.orient),
        _ => {}
    }
}

/// Отдельный меш (начало — середина клетки) для «выскакивания».
pub fn mesh(part: Part) -> Mesh {
    let mut q = Quads::default();
    build(&mut q, Vec3::splat(-0.5), part);
    colored(q.mesh())
}

/// Тянется ли панель к соседу; `n` — сторона от панели к нему.
pub fn joins(other: &Part, n: IVec3) -> bool {
    match other.block.form() {
        Form::Pane => true,
        Form::Curve => super::curved_glass::open_end(other.orient) == Some(-n),
        _ => false,
    }
}

/// Материал стекла — тот же, что у окон главного корпуса Velora (`structures::WindowMaterial`,
/// window.wesl): видно сцену за стеклом, отражение неба, блик солнца (правки 2026-12-10, этап C).
/// Режим 3 в альфе цвета вершин — рама панели по uv (как раньше в glass.wesl).
#[derive(Resource, Default)]
pub struct GlassAsset(pub Handle<crate::structures::WindowMat>);

/// Имя материала стекла в мешах чанков.
pub const NAME: &str = "build_glass";
/// Оттенок стекла (sRGB) и режим окна для стекла блоков.
const TINT: [f32; 3] = [0.66, 0.86, 0.95];
const MODE: f32 = 3.0;

/// Цвет вершин стекла: оттенок и режим 3 (рама по uv).
pub fn colored(mesh: Mesh) -> Mesh {
    let n = mesh.count_vertices();
    let c = LinearRgba::from(Srgba::new(TINT[0], TINT[1], TINT[2], 1.0));
    mesh.with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vec![[c.red, c.green, c.blue, MODE / 8.0]; n])
}

pub fn plugin(app: &mut App) {
    app.init_resource::<GlassAsset>().add_systems(Startup, setup);
}

fn setup(mut wmats: ResMut<Assets<crate::structures::WindowMat>>, mut out: ResMut<GlassAsset>) {
    out.0 = crate::structures::new_window_material(&mut wmats);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::building::blocks::Block;
    use crate::building::grid::Grid;
    use crate::building::shapes;

    fn part(block: Block, orient: u16) -> Part {
        Part { block, mask: shapes::FULL, orient }
    }

    fn links(g: &Grid, c: IVec3) -> u16 {
        g.cell(c).unwrap().parts[0].orient & 15
    }

    #[test]
    fn panes_join_neighbours_and_let_go() {
        let mut g = Grid::default();
        // На границе чанков.
        let c = IVec3::new(15, 2, 0);
        assert!(g.add(c, part(Block::Pane, 0)));
        assert_eq!((links(&g, c), arms(0), arms(ALONG_Z)), (0, 0b11, 0b1100));
        g.add(c + IVec3::X, part(Block::Pane, ALONG_Z));
        assert_eq!((links(&g, c), links(&g, c + IVec3::X)), (1, 2));
        // Один сосед — прямая, два поперёк — угол, камень держит, плита нет.
        assert_eq!(arms(1), 0b11);
        g.add(c + IVec3::Z, part(Block::Glass, 1));
        assert_eq!(arms(links(&g, c)), 0b0101);
        g.add(c - IVec3::X, Part { mask: shapes::SLAB_LOW, ..part(Block::StoneSlab, 1) });
        assert_eq!(links(&g, c), 0b0101);
        g.add(c - IVec3::Z, part(Block::Stone, 1));
        assert_eq!(links(&g, c), 0b1101);
        for d in [IVec3::Z, IVec3::NEG_Z, IVec3::X] {
            g.remove(c + d, 0);
        }
        assert_eq!(links(&g, c), 0);
        // Дверь панель не держит.
        g.add(c + IVec3::Z, part(Block::Door, 0));
        assert_eq!(links(&g, c), 0);
    }

    #[test]
    fn pane_is_thin_for_body_and_ray() {
        let mut g = Grid::default();
        g.add(IVec3::ZERO, part(Block::Pane, 0));
        assert_eq!((g.cover(IVec3::ZERO, true), g.fits(IVec3::ZERO, 1)), (0, false));
        let h = g.ray(Vec3::new(0.5, 0.5, 3.0), Vec3::NEG_Z, 5.0).unwrap();
        assert!((h.point.z - 0.5 - THICK * 0.5).abs() < 1e-5);
        assert!(g.ray(Vec3::new(3.0, 0.5, 0.2), Vec3::NEG_X, 5.0).is_none(), "мимо стекла");
        assert_eq!(g.remove(IVec3::ZERO, 5).unwrap().block, Block::Pane);
    }

    #[test]
    fn meshes_look_outside() {
        for o in 0..32 {
            let mut q = Quads::default();
            build(&mut q, Vec3::ZERO, part(Block::Pane, o));
            q.check();
            for p in q.pos.iter().map(|p| Vec3::from(*p)) {
                assert!(boxes(o).iter().any(|b| b.0.cmple(p + 1e-4).all() && b.1.cmpge(p - 1e-4).all()), "{o}");
            }
        }
    }
}
