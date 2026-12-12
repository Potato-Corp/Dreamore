//! Призрак блока: одна сущность, меняется только вместе с целью.

use super::blocks::Form;
use super::grid::CELL;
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

/// Маска и, у отдельных моделей, форма с поворотом.
type Key = (u8, Option<(Form, u16)>);

#[derive(Resource)]
pub(crate) struct GhostAssets {
    meshes: HashMap<Key, Handle<Mesh>>,
    pub(crate) good: Handle<GhostMaterial>,
    pub(crate) bad: Handle<GhostMaterial>,
}

pub fn plugin(app: &mut App) {
    app.add_plugins(MaterialPlugin::<GhostMaterial>::default())
        .add_systems(Startup, setup)
        .add_systems(Update, show.after(super::placement::find));
}

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<GhostMaterial>>) {
    let mut mat = |hex: &str, line: f32| {
        let c = LinearRgba::from(Srgba::hex(hex).unwrap_or_default());
        mats.add(GhostMaterial { body: Vec4::new(c.red, c.green, c.blue, line), look: Vec4::new(BODY_FILL, GRID_LINES, HALO_PX, HALO_FILL) })
    };
    let (good, bad) = (mat("#19E3E3", 1.0), mat("#FF3B3B", 0.3));
    let full = meshes.add(shapes::ghost_mesh(shapes::FULL, None));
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
    // У станции и двери — обе клетки сразу.
    let side = t.part.mate(IVec3::ZERO).map(|m| m.0);
    let own = t.part.block.modeled() || t.part.block.thin() || t.part.block.form() == super::blocks::Form::Roof;
    let key = (t.part.mask, own.then_some((t.part.block.form(), t.part.orient)));
    let build = || {
        if t.part.block.thin() {
            let mut q = shapes::Quads::default();
            super::glass::build(&mut q, Vec3::ZERO, t.part);
            let shell = t.part.pieces(IVec3::ZERO).into_iter().flat_map(|(c, p)| p.boxes().into_iter().map(move |b| (b.0 + c.as_vec3(), b.1 + c.as_vec3())));
            shapes::ghost_thin(q, shell.collect())
        } else if t.part.block.form() == super::blocks::Form::Roof {
            let mut q = shapes::Quads::default();
            super::furniture::roof(&mut q, Vec3::ZERO, t.part);
            shapes::ghost_thin(q, shapes::boxes(t.part.mask))
        } else if t.part.block.furniture() {
            shapes::ghost_boxes(&t.part.boxes())
        } else if t.part.block.hinged() {
            let (lo, hi) = super::doors::panel(t.part);
            shapes::ghost_box(lo, hi + side.map_or(Vec3::ZERO, |s| s.as_vec3()))
        } else {
            shapes::ghost_mesh(t.part.mask, side)
        }
    };
    mesh.0 = if aim.mark {
        // Первая точка гнутого стекла — столбик посреди клетки.
        let post = || shapes::ghost_box(Vec3::new(0.4, 0.0, 0.4), Vec3::new(0.6, 1.0, 0.6));
        assets.meshes.entry((0, None)).or_insert_with(|| meshes.add(post())).clone()
    } else {
        assets.meshes.entry(key).or_insert_with(|| meshes.add(build())).clone()
    };
    mat.0 = if t.verdict.is_ok() { assets.good.clone() } else { assets.bad.clone() };
    *tf = Transform::from_translation(t.cell.as_vec3() * CELL).with_scale(Vec3::splat(CELL));
    vis.set_if_neq(Visibility::Visible);
}
