//! Стрелка к лифту: висит вверху кадра, пока игрок в шахте. Показывает не сквозь стены,
//! а по ходам: от лифта по воздуху шахты считается расстояние до каждой клетки (`Field`),
//! стрелка смотрит на самую дальнюю видимую точку этого пути. /arrow — вкл/выкл.

use super::mine::{self, MINE_TOP, NX, NY, NZ, VOXEL};
use crate::player::PlayerCamera;
use bevy::camera::visibility::{NoFrustumCulling, RenderLayers};
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use std::collections::VecDeque;

/// Ближе к лифту стрелка не нужна, м.
const HIDE_NEAR: f32 = 5.0;
/// Где висит (оси камеры руки) и насколько дальний край приподнят: вперёд = вверх на экране.
const PLACE: Vec3 = Vec3::new(0.0, 0.40, -1.0);
const TILT: f32 = 0.95;
/// Сколько клеток пути смотрим вперёд.
const LOOK: usize = 14;
/// Стрелка работает на стольких верхних этажах; глубже — ищи дорогу сам.
const GUIDE_FLOORS: usize = 2;
/// Как часто искать путь, с, и как быстро стрелка доворачивается.
const EVERY: f32 = 0.2;
const TURN: f32 = 7.0;

#[derive(Component)]
struct GuideArrow;

#[derive(Resource)]
struct Guide {
    on: bool,
    /// Сглаженное направление по горизонтали.
    dir: Vec2,
    want: Vec2,
    /// Наклон вверх-вниз, сглаженный и желаемый.
    pitch: f32,
    want_pitch: f32,
    wait: f32,
    rev: u32,
    field: Option<Field>,
}

impl Default for Guide {
    fn default() -> Self {
        Self { on: true, dir: Vec2::ZERO, want: Vec2::ZERO, pitch: 0.0, want_pitch: 0.0, wait: 0.0, rev: 0, field: None }
    }
}

pub struct GuidePlugin;

impl Plugin for GuidePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Guide>().add_systems(Update, (attach, command, point).chain());
    }
}

/// Шагов до лифта для каждой клетки воздуха шахты.
struct Field {
    steps: Vec<u16>,
}

const FAR: u16 = u16::MAX;
const SIDES: [IVec3; 6] = [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z, IVec3::Y, IVec3::NEG_Y];

fn pos(c: IVec3) -> Vec3 {
    mine::origin() + c.as_vec3() * VOXEL
}

fn cell(p: Vec3) -> IVec3 {
    ((p - mine::origin()) / VOXEL).round().as_ivec3()
}

/// По клетке можно пройти: воздух, и пол не глубже двух клеток.
fn walkable(v: &mine::Volume, c: IVec3) -> bool {
    let d = |j: i32| v.at(c.x, c.y - j, c.z);
    mine::in_points(c.x, c.y, c.z) && d(0) < -mine::SKIN && (d(1) > -mine::SKIN || d(2) > -mine::SKIN)
}

impl Field {
    fn build(v: &mine::Volume) -> Self {
        let mut steps = vec![FAR; (NX * NY * NZ) as usize];
        let mut queue = VecDeque::new();
        // Лифт есть на каждом этаже: ведём к ближайшему по ходам. Над люком камня нет —
        // клетки зала у лифта берём чуть шире ствола.
        for floor in 0..mine::LIFT_FLOORS {
            let start = cell(Vec3::new(super::layout::MINE.x, mine::level_y(floor) + 1.0, super::layout::MINE.y));
            for x in -3..=3 {
                for z in -3..=3 {
                    let c = start + IVec3::new(x, 0, z);
                    if v.at(c.x, c.y, c.z) < -mine::SKIN {
                        steps[mine::pidx(c.x, c.y, c.z)] = 0;
                        queue.push_back(c);
                    }
                }
            }
        }
        while let Some(c) = queue.pop_front() {
            let n = steps[mine::pidx(c.x, c.y, c.z)] + 1;
            for s in SIDES {
                let q = c + s;
                if walkable(v, q) && steps[mine::pidx(q.x, q.y, q.z)] == FAR && n < FAR {
                    steps[mine::pidx(q.x, q.y, q.z)] = n;
                    queue.push_back(q);
                }
            }
        }
        Self { steps }
    }

    fn at(&self, c: IVec3) -> u16 {
        if mine::in_points(c.x, c.y, c.z) { self.steps[mine::pidx(c.x, c.y, c.z)] } else { FAR }
    }

    /// Куда идти от глаз `eye`: самая дальняя точка пути, до которой нет камня.
    fn target(&self, v: &mine::Volume, eye: Vec3) -> Option<Vec3> {
        let chest = eye - Vec3::Y * 0.7;
        let base = cell(chest);
        // Ближайшая клетка пути рядом с игроком (он может стоять у самой стены).
        let mut c = (-2..=2)
            .flat_map(|x| (-2..=2).flat_map(move |y| (-2..=2).map(move |z| base + IVec3::new(x, y, z))))
            .filter(|q| self.at(*q) != FAR && clear(v, chest, pos(*q)))
            .min_by(|a, b| pos(*a).distance_squared(chest).total_cmp(&pos(*b).distance_squared(chest)))?;
        let mut best = c;
        for _ in 0..LOOK {
            let n = self.at(c);
            let Some(next) = SIDES.iter().map(|s| c + *s).find(|q| self.at(*q) < n) else {
                break;
            };
            c = next;
            if clear(v, chest, pos(c)) {
                best = c;
            }
        }
        Some(pos(best))
    }
}

/// Нет ли камня на отрезке.
fn clear(v: &mine::Volume, a: Vec3, b: Vec3) -> bool {
    let n = (a.distance(b) / 0.3).ceil().max(1.0) as i32;
    (0..=n).all(|i| v.density(a.lerp(b, i as f32 / n as f32)) < -0.1)
}

/// Стрелка остриём на −Z: светлый верх, тёмные бока.
pub fn arrow_mesh() -> Mesh {
    let mut b = crate::nature::models::Builder::default();
    // Контур против часовой, если смотреть сверху.
    let pts = [(0.0, -0.5), (-0.36, -0.06), (-0.14, -0.06), (-0.14, 0.42), (0.14, 0.42), (0.14, -0.06), (0.36, -0.06)];
    let at = |i: usize, y: f32| Vec3::new(pts[i].0, y, pts[i].1);
    let (top, side, dark) = ([1.0, 0.80, 0.22], [0.62, 0.36, 0.06], [0.40, 0.22, 0.04]);
    let h = 0.09;
    for [x, y, z] in [[0, 1, 6], [2, 3, 4], [2, 4, 5]] {
        b.flat(at(x, h), at(y, h), at(z, h), top);
        b.flat(at(x, -h), at(z, -h), at(y, -h), dark);
    }
    for i in 0..pts.len() {
        let j = (i + 1) % pts.len();
        b.flat(at(i, h), at(i, -h), at(j, -h), side);
        b.flat(at(i, h), at(j, -h), at(j, h), side);
    }
    b.build()
}

/// Стрелка — на слое руки: не залезает в стены, туман и темнота её не гасят.
fn attach(
    mut commands: Commands,
    lib: Res<crate::viewmodel::AnimLibrary>,
    cams: Query<Entity, Added<PlayerCamera>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
) {
    let layer = if lib.common.own_camera { crate::viewmodel::VIEWMODEL_LAYER } else { crate::water::WATER_LAYER };
    for cam in &cams {
        commands.entity(cam).with_child((
            GuideArrow,
            Mesh3d(meshes.add(arrow_mesh())),
            MeshMaterial3d(mats.add(StandardMaterial { unlit: true, fog_enabled: false, cull_mode: None, ..default() })),
            Transform::from_translation(PLACE).with_scale(Vec3::splat(0.12)),
            RenderLayers::layer(layer),
            NotShadowCaster,
            NoFrustumCulling,
            Visibility::Hidden,
        ));
    }
}

fn command(mut cmds: MessageReader<crate::chat::ChatCommand>, mut g: ResMut<Guide>, mut notice: ResMut<crate::inventory::Notice>) {
    for c in cmds.read() {
        if c.0.trim() == "arrow" {
            g.on = !g.on;
            notice.0 = Some(if g.on { "Стрелка к лифту включена" } else { "Стрелка к лифту выключена" }.into());
        }
    }
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn point(
    time: Res<Time>,
    screen: Res<crate::menu::Screen>,
    death: Res<crate::death_system::DeathState>,
    ride: Res<super::Ride>,
    locate: Res<crate::locate::LocateTarget>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    mut g: ResMut<Guide>,
    mut arrows: Query<(&mut Transform, &mut Visibility), With<GuideArrow>>,
) {
    let (Ok(cam), Ok((mut tf, mut vis))) = (camera.single(), arrows.single_mut()) else {
        return;
    };
    let eye = cam.translation();
    let lift = super::layout::MINE;
    // Ведёт стрелка /locate — эта не мешает.
    let show = g.on
        && !locate.active()
        && *screen == crate::menu::Screen::Playing
        && death.alive()
        && !ride.active
        && eye.y < MINE_TOP
        && mine::inside(eye)
        && mine::level_of(eye.y) < GUIDE_FLOORS
        && eye.xz().distance(lift) > HIDE_NEAR;
    vis.set_if_neq(if show { Visibility::Inherited } else { Visibility::Hidden });
    if !show {
        g.dir = Vec2::ZERO;
        g.wait = 0.0;
        return;
    }
    let dt = time.delta_secs();
    g.wait -= dt;
    if g.wait <= 0.0 {
        g.wait = EVERY;
        let rev = mine::revision();
        if g.field.is_none() || g.rev != rev {
            g.field = mine::with(Field::build);
            g.rev = rev;
        }
        // Пути нет (засыпало) — прямо к лифту.
        let to3 = g.field.as_ref().and_then(|f| mine::with(|v| f.target(v, eye)).flatten());
        let to = to3.map_or(lift, |t| t.xz());
        let way = to - eye.xz();
        // Спуск или подъём по ходу: стрелка наклоняется (глаза на 1,6 м выше пола).
        g.want_pitch = to3.map_or(0.0, |t| arrow_pitch(t.y - (eye.y - 1.6), way.length()));
        if way.length() > 0.5 {
            g.want = way.normalize();
        } else if g.want == Vec2::ZERO {
            g.want = (lift - eye.xz()).normalize_or(Vec2::NEG_Y);
        }
    }
    let k = 1.0 - (-TURN * dt).exp();
    g.dir = if g.dir == Vec2::ZERO {
        g.want
    } else {
        let a = g.dir.angle_to(g.want) * k;
        Vec2::from_angle(a).rotate(g.dir).normalize_or(g.want)
    };
    g.pitch += (g.want_pitch - g.pitch) * k;
    let t = time.elapsed_secs();
    tf.translation = PLACE + Vec3::Y * (t * 2.4).sin() * 0.012;
    tf.rotation = arrow_rotation(cam, g.dir, g.pitch);
}

/// Наклон стрелки к цели выше или ниже глаз, рад: `rise` м вверх на `run` м по горизонтали.
pub fn arrow_pitch(rise: f32, run: f32) -> f32 {
    rise.atan2(run.max(0.5)).clamp(-MAX_PITCH, MAX_PITCH)
}

/// Сильнее стрелка не задирается, рад (почти отвесно).
const MAX_PITCH: f32 = 1.35;

/// Поворот стрелки: `dir` — куда по горизонтали, `pitch` — вверх (+) или вниз (−).
/// У камеры берём «вправо» — оно не пропадает, если смотреть вниз.
pub fn arrow_rotation(cam: &GlobalTransform, dir: Vec2, pitch: f32) -> Quat {
    let right = cam.right().as_vec3().xz().normalize_or(Vec2::X);
    let forward = Vec2::new(right.y, -right.x);
    let yaw = -dir.dot(right).atan2(dir.dot(forward));
    Quat::from_rotation_x(TILT) * Quat::from_rotation_y(yaw) * Quat::from_rotation_x(pitch)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Из любого хода стрелка доводит до лифта, если идти за ней.
    #[test]
    fn following_the_arrow_reaches_the_lift() {
        let _g = mine::volume_lock();
        for seed in [1u32, 7, 42] {
            let plan = mine::plan(seed);
            mine::set_volume(mine::generate(&plan));
            mine::set_zones(plan.sulfur.clone());
            let (mut ok, mut all) = (0, 0);
            mine::with(|v| {
                let f = Field::build(v);
                // Стрелка есть только на этажах с лифтом (ниже — свои спуски).
                // Узлы над серной ямой висят в воздухе (оттуда спрыгивают в яму): их не берём.
                for t in plan.tunnels.iter().filter(|t| mine::level_of(t.a.y) < mine::LIFT_FLOORS && mine::level_of(t.b.y) < mine::LIFT_FLOORS && !mine::in_sulfur(t.a)) {
                    all += 1;
                    let mut p = t.a + Vec3::Y * 1.6;
                    for _ in 0..200 {
                        if p.xz().distance(super::super::layout::MINE) < HIDE_NEAR {
                            ok += 1;
                            break;
                        }
                        let Some(to) = f.target(v, p) else {
                            println!("не дошли от {:?} (ход {:?} -> {:?}, w {})", p, t.a, t.b, t.w);
                            break;
                        };
                        p = to + Vec3::Y * 0.7;
                    }
                }
            });
            println!("зерно {seed}: дошли {ok} из {all}");
            assert_eq!(ok, all, "зерно {seed}");
        }
    }

    /// Лифт впереди — остриё смотрит вверх экрана.
    #[test]
    fn forward_is_up_on_screen() {
        let tip = Quat::from_rotation_x(TILT) * Vec3::NEG_Z;
        assert!(tip.y > 0.5);
    }
}
