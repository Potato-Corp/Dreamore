//! Картина с БФ (правки 2026-12-12c): ставится на пол или на стену, по I её берут в обе руки
//! и рассматривают лицом к себе, по I (или сменой предмета) — обратно в руку.
//!
//! - Постройка `Item::Picture` в `craft::Placed`, как фонарь и факел: берётся по E, ударом не ломается.
//!   На полу стоит на подпорке, откинута назад на `LEAN` (поворот в `Transform`); на стене висит ровно.
//!   Стена или пол — по повороту (`rotation`/`saved_yaw`, как у факела: у настенной `yaw` + `WALL_YAW`).
//! - Холст — отдельный квадрат с текстурой `textures/posters/picture.png`, рамка — гладкая (`Geo`).
//! - Осмотр: `VIEWING` опускает обычную руку (`hands`), картина с двумя руками поднимается снизу
//!   к середине кадра в слое руки.

use crate::inventory::{Inventory, Item};
use crate::structures::geo::{Geo, Rgb, shade};
use bevy::camera::visibility::RenderLayers;
use bevy::light::NotShadowCaster;
use bevy::mesh::VertexAttributeValues;
use bevy::prelude::*;
use std::sync::atomic::{AtomicBool, Ordering};

/// Рамка: ширина и высота снаружи, ширина бруска, толщина (м).
const W: f32 = 0.5;
const H: f32 = 0.56;
const BAR: f32 = 0.045;
const DEPTH: f32 = 0.035;
/// Наклон назад у стоящей на полу.
const LEAN: f32 = 0.2;
const WALL_YAW: f32 = crate::qol::torch::WALL_YAW;
const REACH: f32 = 4.0;

/// Картину рассматривают (рука опущена).
pub static VIEWING: AtomicBool = AtomicBool::new(false);

pub fn viewing() -> bool {
    VIEWING.load(Ordering::Relaxed)
}

const WOOD: Rgb = [0.62, 0.38, 0.14];
const WOOD_TOP: Rgb = [0.86, 0.60, 0.26];

/// Рамка (лицом в +Z). `wall` — висит: начало координат в середине задней стороны;
/// иначе стоит: начало — середина нижнего края, сзади подпорка до пола (с учётом `LEAN`).
pub fn body(wall: bool) -> Mesh {
    let mut g = Geo::default();
    g.kind = Some(1);
    let y0 = if wall { -H * 0.5 } else { 0.0 };
    let z0 = if wall { DEPTH * 0.5 } else { 0.0 };
    let c = |x: f32, y: f32| Vec3::new(x, y0 + y, z0);
    let r = 0.012;
    let side = |n: Vec3| shade(WOOD, 0.85 + 0.15 * n.y.max(0.0) + 0.1 * n.z.max(0.0));
    g.rbox_ex(c(0.0, H - BAR * 0.5), Vec3::new(W * 0.5, BAR * 0.5, DEPTH * 0.5), r, |_, n| if n.y > 0.5 { WOOD_TOP } else { side(n) }, 0.0, None);
    g.rbox_ex(c(0.0, BAR * 0.5), Vec3::new(W * 0.5, BAR * 0.5, DEPTH * 0.5), r, |_, n| side(n), 0.0, None);
    for s in [-1.0f32, 1.0] {
        g.rbox_ex(c(s * (W - BAR) * 0.5, H * 0.5), Vec3::new(BAR * 0.5, H * 0.5 - BAR * 0.9, DEPTH * 0.5), r, |_, n| side(n), 0.0, None);
    }
    // Задник под холстом.
    g.rbox_ex(c(0.0, H * 0.5) - Vec3::Z * DEPTH * 0.3, Vec3::new(W * 0.5 - BAR * 0.6, H * 0.5 - BAR * 0.6, 0.006), 0.004, |_, _| shade(WOOD, 0.7), 0.0, None);
    if !wall {
        // Подпорка: от верхней трети задника к полу (после наклона на `LEAN` конец на y = 0).
        let back = Vec3::new(0.0, H * 0.62, -DEPTH * 0.5);
        let z = -0.28;
        let foot = Vec3::new(0.0, -z * LEAN.tan(), z);
        g.tube(back, foot, 0.014, 0.012, 8, shade(WOOD, 0.8), Some(shade(WOOD, 0.7)));
    } else {
        // Шнурок-петля над рамой.
        let top = y0 + H;
        g.rope(&[Vec3::new(-0.12, top - 0.04, 0.004), Vec3::new(0.0, top + 0.05, 0.004), Vec3::new(0.12, top - 0.04, 0.004)], 0.004, [0.25, 0.2, 0.16]);
    }
    let mut m = g.build();
    if let Some(VertexAttributeValues::Float32x4(c)) = m.attribute_mut(Mesh::ATTRIBUTE_COLOR) {
        for c in c.iter_mut() {
            c[3] = 1.0;
        }
    }
    m
}

/// Холст: середина и размер в осях рамки (`body(wall)`).
fn canvas(wall: bool) -> (Vec3, Vec2) {
    let y0 = if wall { -H * 0.5 } else { 0.0 };
    let z0 = if wall { DEPTH * 0.5 } else { 0.0 };
    (Vec3::new(0.0, y0 + H * 0.5, z0 + DEPTH * 0.2), Vec2::new(W - BAR * 1.6, H - BAR * 1.6))
}

/// Поворот постройки: у настенной `yaw` больше `WALL_YAW * 0.5`, стоящая откинута назад.
pub fn rotation(yaw: f32) -> Quat {
    if on_wall(yaw) { Quat::from_rotation_y(yaw - WALL_YAW) } else { Quat::from_rotation_y(yaw) * Quat::from_rotation_x(-LEAN) }
}

pub fn on_wall(yaw: f32) -> bool {
    yaw > WALL_YAW * 0.5
}

/// Поворот для сохранения (обратное к `rotation`).
pub fn saved_yaw(rot: Quat) -> f32 {
    let (yaw, pitch, _) = rot.to_euler(EulerRot::YXZ);
    if pitch < -LEAN * 0.5 { yaw } else { yaw + WALL_YAW }
}

/// Стена по взгляду: блок постройки сбоку или стена шахты. `None` — стены нет (тогда на пол).
pub fn wall_spot(cam: &GlobalTransform) -> Option<(Vec3, f32)> {
    use crate::camp::mine;
    let (o, dir) = (cam.translation(), cam.forward().as_vec3());
    let block = crate::building::grid::ray(o, dir, REACH).filter(|h| h.normal.y.abs() < 0.5);
    let mut t = 0.3;
    while t < REACH {
        let q = o + dir * t;
        if let Some(b) = block.filter(|b| b.t <= t) {
            return Some((b.point + b.normal * 0.004, b.normal.x.atan2(b.normal.z) + WALL_YAW));
        }
        if mine::inside(q) && !crate::camp::layout::in_shaft(q.x, q.z) && mine::solid(q) {
            let n = crate::qol::torch::rock_normal(q).with_y(0.0);
            let n0 = crate::qol::torch::rock_normal(q);
            if n0.y.abs() > 0.6 || n.length() < 0.3 {
                return None;
            }
            let n = n.normalize();
            return Some((q + n * 0.03, n.x.atan2(n.z) + WALL_YAW));
        }
        if q.y < mine::ground(q) {
            return None;
        }
        t += 0.03;
    }
    None
}

#[derive(Resource)]
struct PictureAssets {
    canvas: Handle<StandardMaterial>,
    frame: Handle<StandardMaterial>,
    quad: Handle<Mesh>,
    view_body: Handle<Mesh>,
    arm: Handle<Mesh>,
}

/// Холст уже повешен на эту постройку.
#[derive(Component)]
struct Hung;

/// Картина в руках при осмотре (корень под камерой игрока).
#[derive(Component)]
struct ViewRoot {
    t: f32,
}

fn setup(mut commands: Commands, assets: Res<AssetServer>, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>) {
    let image: Handle<Image> = assets.load("textures/posters/picture.png");
    let canvas = mats.add(StandardMaterial { base_color_texture: Some(image), perceptual_roughness: 0.85, reflectance: 0.2, ..default() });
    let frame = mats.add(StandardMaterial { perceptual_roughness: 0.7, ..default() });
    let (_, size) = canvas_size();
    commands.insert_resource(PictureAssets {
        canvas,
        frame,
        quad: meshes.add(Rectangle::new(size.x, size.y)),
        view_body: meshes.add(body(true)),
        arm: meshes.add(crate::hands::models::arm()),
    });
}

fn canvas_size() -> (Vec3, Vec2) {
    canvas(true)
}

/// Поставленной картине — холст с текстурой.
fn hang_canvas(mut commands: Commands, assets: Res<PictureAssets>, q: Query<(Entity, &crate::craft::Placed, &Transform), Without<Hung>>) {
    for (e, p, tf) in &q {
        if p.item != Item::Picture {
            continue;
        }
        let wall = tf.rotation.to_euler(EulerRot::YXZ).1 > -LEAN * 0.5;
        let (at, _) = canvas(wall);
        commands.entity(e).insert(Hung).with_child((Mesh3d(assets.quad.clone()), MeshMaterial3d(assets.canvas.clone()), Transform::from_translation(at)));
    }
}

/// I — взять картину в обе руки / вернуть в руку. Рука опускается, картина поднимается к лицу.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn view(
    mut commands: Commands,
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    inv: Res<Inventory>,
    ui: Res<crate::inventory::InventoryUi>,
    chat: Res<crate::chat::ChatState>,
    screen: Res<crate::menu::Screen>,
    assets: Res<PictureAssets>,
    cam: Query<Entity, With<crate::player::PlayerCamera>>,
    held: Query<&RenderLayers, With<crate::hands::HeldModel>>,
    mut root: Query<(Entity, &mut ViewRoot, &mut Transform, &mut Visibility)>,
    mut cmds: MessageReader<crate::chat::ChatCommand>,
) {
    let forced = cmds.read().any(|c| c.0.trim() == "picview");
    let holding = inv.held() == Some(Item::Picture);
    let free = *screen == crate::menu::Screen::Playing && !ui.open && !chat.open;
    let mut on = viewing();
    if !holding || *screen != crate::menu::Screen::Playing {
        on = false;
    } else if (free && keys.just_pressed(KeyCode::KeyI)) || forced {
        on = !on;
    }
    VIEWING.store(on, Ordering::Relaxed);
    let Ok((e, mut v, mut tf, mut vis)) = root.single_mut() else {
        let (Ok(cam), Ok(layer)) = (cam.single(), held.single()) else { return };
        let part = |mesh: &Handle<Mesh>, mat: &Handle<StandardMaterial>, tf: Transform| (Mesh3d(mesh.clone()), MeshMaterial3d(mat.clone()), tf, layer.clone(), NotShadowCaster);
        let (at, _) = canvas(true);
        commands.entity(cam).with_children(|c| {
            c.spawn((ViewRoot { t: 0.0 }, Transform::IDENTITY, Visibility::Hidden)).with_children(|r| {
                r.spawn(part(&assets.view_body, &assets.frame, Transform::IDENTITY));
                r.spawn(part(&assets.quad, &assets.canvas, Transform::from_translation(at)));
                // Две руки держат раму за бока: от плеч снизу к середине боковых брусков.
                for s in [-1.0f32, 1.0] {
                    let grip = Vec3::new(s * (W * 0.5 + 0.01), -0.04, 0.0);
                    let shoulder = Vec3::new(s * 0.36, -0.62, 0.38);
                    let d = grip - shoulder;
                    let k = d.length() / crate::hands::models::fist().length().max(0.01);
                    let rot = Quat::from_rotation_arc(Vec3::NEG_Z, d.normalize()) * Quat::from_rotation_z(-s * 1.2);
                    r.spawn(part(&assets.arm, &assets.frame, Transform::from_translation(shoulder).with_rotation(rot).with_scale(Vec3::new(1.0, 1.0, k))));
                }
            });
        });
        return;
    };
    let dt = time.delta_secs().min(0.1);
    // Поднимается после того, как опустилась рука; уходит быстрее.
    v.t = if on { (v.t + dt * 2.4).min(1.0) } else { (v.t - dt * 3.5).max(0.0) };
    let k = ((v.t - 0.25) / 0.75).clamp(0.0, 1.0);
    let ease = k * k * (3.0 - 2.0 * k);
    vis.set_if_neq(if ease > 0.0 { Visibility::Inherited } else { Visibility::Hidden });
    let rest = Vec3::new(0.0, -0.03, -0.82);
    tf.translation = rest + Vec3::new(0.0, -0.55, 0.1) * (1.0 - ease);
    tf.rotation = Quat::from_rotation_x(-0.5 * (1.0 - ease)) * Quat::from_rotation_z(0.015 * (time.elapsed_secs() * 0.9).sin());
    let _ = e;
}

pub struct PicturePlugin;

impl Plugin for PicturePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup).add_systems(Update, (hang_canvas, view));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floor_picture_foot_touches_floor_and_yaw_roundtrips() {
        // Конец подпорки после наклона — на полу.
        let z = -0.28f32;
        let foot = Vec3::new(0.0, -z * LEAN.tan(), z);
        let p = Quat::from_rotation_x(-LEAN) * foot;
        assert!(p.y.abs() < 0.01, "подпорка: {p}");
        for yaw in [0.3f32, -2.0, 1.4] {
            assert!((saved_yaw(rotation(yaw)) - yaw).abs() < 1e-3);
            let w = yaw + WALL_YAW;
            assert!(on_wall(saved_yaw(rotation(w))));
        }
    }

    #[test]
    fn frames_have_no_nan() {
        for wall in [false, true] {
            let m = body(wall);
            let Some(VertexAttributeValues::Float32x3(p)) = m.attribute(Mesh::ATTRIBUTE_POSITION) else { panic!() };
            assert!(p.iter().all(|v| Vec3::from(*v).is_finite()));
        }
    }
}
