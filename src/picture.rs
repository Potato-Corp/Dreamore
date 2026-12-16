//! Картина с БФ (правки 2026-12-12c): ставится на пол или на стену, по I она
//! вылетает к лицу, парит сама по себе (без рук) и через несколько секунд возвращается.
//!
//! - Постройка `Item::Picture` в `craft::Placed`, как фонарь и факел: берётся по E, ударом не ломается.
//!   На полу стоит на подпорке, откинута назад на `LEAN` (поворот в `Transform`); на стене висит ровно.
//!   Стена или пол — по повороту (`rotation`/`saved_yaw`, как у факела: у настенной `yaw` + `WALL_YAW`).
//! - Холст — отдельный квадрат с текстурой `textures/posters/picture.png`, рамка — гладкая (`Geo`).
//! - Осмотр: `VIEWING` опускает обычную руку (`hands`), картина летает в слое руки (`flight`).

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
}

/// Холст уже повешен на эту постройку.
#[derive(Component)]
struct Hung;

/// Летающая картина (корень под камерой игрока): секунды с начала и насколько вылетела.
#[derive(Component, Default)]
struct ViewRoot {
    t: f32,
    seen: f32,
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

/// Осмотр: картина вылетает снизу, парит перед лицом и сама улетает.
const FLY_IN: f32 = 0.8;
const HOLD: f32 = 5.0;
const FLY_OUT: f32 = 0.7;

/// Место и поворот картины: `t` — секунды с начала, `seen` — насколько она вылетела (0..1).
fn flight(t: f32, seen: f32) -> Transform {
    let k = seen * seen * (3.0 - 2.0 * seen);
    let drift = Vec3::new(0.075 * (t * 1.15).sin(), 0.035 * (t * 2.1).sin(), 0.07 * (t * 0.9).sin());
    let turn = Quat::from_euler(EulerRot::YXZ, 0.42 * (t * 1.3).sin(), 0.13 * (t * 1.7 + 0.6).sin(), 0.07 * (t * 1.05).sin());
    let low = Quat::from_euler(EulerRot::YXZ, -0.9 * (1.0 - k), -0.6 * (1.0 - k), 0.0);
    Transform::from_translation(Vec3::new(0.0, -0.01, -0.84) + drift * k + Vec3::new(0.0, -0.75, 0.1) * (1.0 - k)).with_rotation(low * Quat::IDENTITY.slerp(turn, k))
}

/// I — рассмотреть картину: рука опускается, картина парит перед лицом без рук и сама возвращается.
/// Повторное I (или другой предмет в руке) отпускает её раньше.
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
    mut root: Query<(&mut ViewRoot, &mut Transform, &mut Visibility)>,
    mut cmds: MessageReader<crate::chat::ChatCommand>,
) {
    let forced = cmds.read().any(|c| c.0.trim() == "picview");
    let holding = inv.held() == Some(Item::Picture);
    let playing = *screen == crate::menu::Screen::Playing;
    let free = playing && !ui.open && !chat.open;
    let Ok((mut v, mut tf, mut vis)) = root.single_mut() else {
        let (Ok(cam), Ok(layer)) = (cam.single(), held.single()) else { return };
        let part = |mesh: &Handle<Mesh>, mat: &Handle<StandardMaterial>, tf: Transform| (Mesh3d(mesh.clone()), MeshMaterial3d(mat.clone()), tf, layer.clone(), NotShadowCaster);
        let (at, _) = canvas(true);
        commands.entity(cam).with_children(|c| {
            c.spawn((ViewRoot::default(), Transform::IDENTITY, Visibility::Hidden)).with_children(|r| {
                r.spawn(part(&assets.view_body, &assets.frame, Transform::IDENTITY));
                r.spawn(part(&assets.quad, &assets.canvas, Transform::from_translation(at)));
            });
        });
        return;
    };
    let mut on = viewing();
    if !holding || !playing {
        on = false;
    } else if (free && keys.just_pressed(KeyCode::KeyI)) || forced {
        on = !on;
        if on && v.seen == 0.0 {
            v.t = 0.0;
        }
    }
    let dt = time.delta_secs().min(0.1);
    v.t += dt;
    if v.t > FLY_IN + HOLD {
        on = false;
    }
    VIEWING.store(on, Ordering::Relaxed);
    // Вылетает, когда рука уже опустилась.
    v.seen = if on {
        if v.t > 0.15 { (v.seen + dt / FLY_IN).min(1.0) } else { v.seen }
    } else {
        (v.seen - dt / FLY_OUT).max(0.0)
    };
    vis.set_if_neq(if v.seen > 0.0 { Visibility::Inherited } else { Visibility::Hidden });
    if v.seen > 0.0 {
        *tf = flight(v.t, v.seen);
    }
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
    fn flight_stays_in_view_and_faces_the_player() {
        for i in 0..=100 {
            let t = i as f32 / 100.0 * (FLY_IN + HOLD);
            let f = flight(t, 1.0);
            assert!(f.translation.xy().length() < 0.12 && (-1.0..-0.7).contains(&f.translation.z), "{t}: {}", f.translation);
            assert!((f.rotation * Vec3::Z).z > 0.85, "{t}: картина отвернулась");
        }
        // Спрятана — ниже кадра.
        assert!(flight(0.0, 0.0).translation.y < -0.7);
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
