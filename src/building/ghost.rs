//! Призрак блока: одна сущность, меняется только вместе с целью.

use super::blocks::Block;
use super::grid::{self, CELL, Part};
use super::placement::Aim;
use super::shapes;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;

/// Делений сетки на сторону блока.
const GRID_LINES: f32 = 4.0;
/// Доля закрашенных пикселей заливки и ореола.
const BODY_FILL: f32 = 0.55;
const HALO_FILL: f32 = 0.3;
/// Толщина ореола, пикселей маленькой картинки.
const HALO_PX: f32 = 1.6;

#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub struct GhostMaterial {
    #[uniform(0)]
    body: Vec4,
    #[uniform(1)]
    look: Vec4,
}

impl Material for GhostMaterial {
    fn vertex_shader() -> ShaderRef {
        "shaders/ghost.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/ghost.wesl".into()
    }
    /// Рамка под прицелом (без сетки, `look.y` = 0) — настоящая прозрачность, призраки — дизеринг.
    fn alpha_mode(&self) -> AlphaMode {
        if self.look.y < 0.5 { AlphaMode::Blend } else { AlphaMode::Opaque }
    }
    fn enable_prepass() -> bool {
        false
    }
    fn enable_shadows() -> bool {
        false
    }
}

#[derive(Component)]
struct Ghost;

/// Призрак станции (верстак, печь, сундук…): ставит `craft::station_ghost`.
#[derive(Component)]
pub(crate) struct StationGhost;

/// Маска, у отдельных моделей — вид с поворотом (у стула и стола призраки разные).
type Key = (u8, Option<(Block, u16)>);

/// Едва заметная рамка блока под прицелом в креативе.
#[derive(Component)]
struct Hover;

/// Прозрачность её граней и рёбер; насколько она отодвинута от граней, м.
const HOVER_FILL: f32 = 0.04;
const HOVER_EDGE: f32 = 0.18;
/// Яркость ночью и под землёй (днём 1).
const HOVER_NIGHT: f32 = 0.06;
const HOVER_OUT: f32 = 0.008;

#[derive(Resource)]
pub(crate) struct GhostAssets {
    meshes: HashMap<Key, Handle<Mesh>>,
    pub(crate) good: Handle<GhostMaterial>,
    pub(crate) bad: Handle<GhostMaterial>,
}

pub fn plugin(app: &mut App) {
    app.add_plugins(MaterialPlugin::<GhostMaterial>::default())
        .add_systems(Startup, setup)
        .add_systems(Update, (show.after(super::placement::find), hover));
}

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<GhostMaterial>>) {
    let mut mat = |hex: &str, line: f32| {
        let c = LinearRgba::from(Srgba::hex(hex).unwrap_or_default());
        mats.add(GhostMaterial { body: Vec4::new(c.red, c.green, c.blue, line), look: Vec4::new(BODY_FILL, GRID_LINES, HALO_PX, HALO_FILL) })
    };
    let (good, bad) = (mat("#19E3E3", 1.0), mat("#FF3B3B", 0.3));
    let full = meshes.add(shapes::ghost_mesh(shapes::FULL, None));
    let faint = mats.add(GhostMaterial { body: Vec4::new(1.0, 1.0, 1.0, 0.0), look: Vec4::new(HOVER_FILL, 0.0, HOVER_OUT, HOVER_EDGE) });
    commands.spawn((Hover, Mesh3d(full.clone()), MeshMaterial3d(faint), Transform::default(), Visibility::Hidden, NotShadowCaster, NotShadowReceiver));
    commands.spawn((
        Ghost,
        Mesh3d(full.clone()),
        MeshMaterial3d(good.clone()),
        Transform::default(),
        Visibility::Hidden,
        NotShadowCaster,
        NotShadowReceiver,
    ));
    commands.spawn((
        StationGhost,
        Mesh3d(full.clone()),
        MeshMaterial3d(good.clone()),
        Transform::default(),
        Visibility::Hidden,
        NotShadowCaster,
        NotShadowReceiver,
    ));
    commands.insert_resource(GhostAssets { meshes: HashMap::from_iter([((shapes::FULL, None), full)]), good, bad });
}

/// Меш призрака части (начало — угол её клетки).
fn shape(assets: &mut GhostAssets, meshes: &mut Assets<Mesh>, part: Part) -> Handle<Mesh> {
    let block = part.block;
    // У станции и двери — обе клетки сразу.
    let side = part.mate(IVec3::ZERO).map(|m| m.0);
    let own = block.modeled() || block.thin() || block.sloped();
    let build = || {
        if block.thin() {
            let mut q = shapes::Quads::default();
            super::glass::build(&mut q, Vec3::ZERO, part);
            let shell = part.pieces(IVec3::ZERO).into_iter().flat_map(|(c, p)| p.boxes().into_iter().map(move |b| (b.0 + c.as_vec3(), b.1 + c.as_vec3())));
            shapes::ghost_thin(q, shell.collect())
        } else if block.sloped() {
            let mut q = shapes::Quads::default();
            super::slopes::build(&mut q, Vec3::ZERO, part);
            shapes::ghost_thin(q, shapes::boxes(part.mask))
        } else if block.furniture() {
            shapes::ghost_boxes(&part.boxes())
        } else if block.hinged() {
            let (lo, hi) = super::doors::panel(part);
            shapes::ghost_box(lo, hi + side.map_or(Vec3::ZERO, |s| s.as_vec3()))
        } else {
            shapes::ghost_mesh(part.mask, side)
        }
    };
    assets.meshes.entry((part.mask, own.then_some((block, part.orient)))).or_insert_with(|| meshes.add(build())).clone()
}

/// Креатив: блок, который сломает удар, чуть подсвечен.
#[allow(clippy::too_many_arguments)]
fn hover(
    rules: Res<crate::rules::Rules>,
    (screen, captured, ui): (Res<crate::menu::Screen>, Res<crate::player::MouseCaptured>, Res<crate::inventory::InventoryUi>),
    cam: Query<&GlobalTransform, With<crate::player::PlayerCamera>>,
    mut assets: ResMut<GhostAssets>,
    mut meshes: ResMut<Assets<Mesh>>,
    (sky, mut mats): (Res<crate::sky::SkyState>, ResMut<Assets<GhostMaterial>>),
    mut q: Query<(&mut Mesh3d, &mut Transform, &mut Visibility, &MeshMaterial3d<GhostMaterial>), With<Hover>>,
) {
    let Ok((mut mesh, mut tf, mut vis, mat)) = q.single_mut() else { return };
    let on = rules.creative() && *screen == crate::menu::Screen::Playing && !ui.open && (captured.0 || crate::shot::active());
    let hit = cam.single().ok().filter(|_| on).and_then(|c| grid::ray(c.translation(), c.forward().as_vec3(), crate::mining::REACH));
    // Целиком: станция, дверь и гнутое стекло — от главной клетки.
    let found = hit.and_then(|h| match h.free {
        Some(at) => Some((grid::Free { at, part: h.part }.corner(), h.part)),
        None => {
            let cell = h.part.master(h.cell);
            let part = if cell == h.cell { h.part } else { grid::with(|g| g.cell(cell).and_then(|s| s.parts.iter().copied().find(|p| p.block == h.part.block))).flatten()? };
            Some((cell.as_vec3(), part))
        }
    });
    let Some((corner, part)) = found else {
        vis.set_if_neq(Visibility::Hidden);
        return;
    };
    // Ночью и в шахте белая рамка слепила бы: гаснет вместе со светом.
    let day = if corner.y * CELL < crate::camp::mine::MINE_TOP { 0.0 } else { sky.day };
    let glow = HOVER_NIGHT + (1.0 - HOVER_NIGHT) * (day * 20.0).round() / 20.0;
    if mats.get(&mat.0).is_some_and(|m| m.body.x != glow)
        && let Some(mut m) = mats.get_mut(&mat.0)
    {
        m.body = Vec4::new(glow, glow, glow, 0.0);
    }
    let want = shape(&mut assets, &mut meshes, part);
    if mesh.0 != want {
        mesh.0 = want;
    }
    tf.set_if_neq(Transform::from_translation(corner * CELL).with_scale(Vec3::splat(CELL)));
    vis.set_if_neq(Visibility::Visible);
}

fn show(
    aim: Res<Aim>,
    mut assets: ResMut<GhostAssets>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut ghost: Query<(&mut Mesh3d, &mut MeshMaterial3d<GhostMaterial>, &mut Transform, &mut Visibility), With<Ghost>>,
) {
    if !aim.is_changed() {
        return;
    }
    let Ok((mut mesh, mut mat, mut tf, mut vis)) = ghost.single_mut() else { return };
    let Some(t) = &aim.target else {
        vis.set_if_neq(Visibility::Hidden);
        return;
    };
    mesh.0 = if aim.mark {
        // Первая точка гнутого стекла — столбик посреди клетки.
        let post = || shapes::ghost_box(Vec3::new(0.4, 0.0, 0.4), Vec3::new(0.6, 1.0, 0.6));
        assets.meshes.entry((0, None)).or_insert_with(|| meshes.add(post())).clone()
    } else {
        shape(&mut assets, &mut meshes, t.part)
    };
    mat.0 = if t.verdict.is_ok() { assets.good.clone() } else { assets.bad.clone() };
    let corner = match t.free {
        Some(at) => super::grid::Free { at, part: t.part }.corner(),
        None => t.cell.as_vec3(),
    };
    *tf = Transform::from_translation(corner * CELL).with_scale(Vec3::splat(CELL));
    vis.set_if_neq(Visibility::Visible);
}
