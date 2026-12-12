//! Физика лежащих предметов (контент-апдейт, этап 4): выброшенные предметы (`drops::Dropped`)
//! и кристаллы шахты (`underground::Nugget`) — тела `ItemBody`.
//!
//! - Падают, отскакивают, скользят и останавливаются, упираются в стены, камни и стволы.
//! - В воде медленно всплывают и качаются на поверхности.
//! - Толкают друг друга: двигающееся тело будит лежащее.
//! - Зажать ЛКМ на предмете — держать (на том же расстоянии), отпустить — выпустить (на махе летит),
//!   ПКМ, пока держишь, — бросить вперёд, E — в инвентарь.
//! - Игрок толкает предметы телом.
//!
//! Клик забирается в PreUpdate (`input`), до инструментов: пока предмет в руке, они кликов не видят.

use crate::drops::{Dropped, Interact, REACH, ray_hit};
use crate::nature::Obstacles;
use crate::player::{Player, PlayerCamera};
use bevy::input::ButtonState;
use bevy::input::mouse::MouseButtonInput;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;

const GRAVITY: f32 = 14.0;
/// Тело игрока для толкания: радиус, высота.
const PLAYER_R: f32 = 0.38;
const PLAYER_H: f32 = 1.7;
/// Предмет застрял и отстал дальше этого — выпадает.
const CARRY_BREAK: f32 = 2.6;
const CARRY_SPEED: f32 = 12.0;
const THROW_SPEED: f32 = 11.0;
/// Скорость всплытия и глубина, на которой предмет плавает.
const RISE: f32 = 0.6;
const FLOAT_DEPTH: f32 = 0.06;
/// Земля выше предмета больше чем на столько — стена, а не склон.
const WALL: f32 = 0.5;
/// Медленнее этого на земле — лёг.
const REST_SPEED: f32 = 0.15;
const BOUNCE: f32 = 0.35;
/// Удар о пол быстрее этого, м/с, — звук кристалла.
const CLINK_SPEED: f32 = 1.6;

#[derive(Component, Clone, Debug)]
#[require(Tumble)]
pub struct ItemBody {
    pub vel: Vec3,
    /// Полувысота: на сколько центр выше пола.
    pub half: f32,
    /// Радиус для толкания.
    pub radius: f32,
    pub resting: bool,
    pub floating: bool,
    pub held: bool,
}

impl ItemBody {
    pub fn new(vel: Vec3, half: f32, radius: f32) -> Self {
        ItemBody { vel, half, radius, resting: false, floating: false, held: false }
    }
}

/// Наклон и кувырок модели предмета (тело физики — шар, ему поворот не нужен).
/// В руке предмет отстаёт от движения и раскачивается, брошенный кувыркается, на земле успокаивается.
/// Модель берёт `rot` (дропы — `drops::spin`, самородки — `underground::nugget_turn`).
#[derive(Component, Clone, Debug)]
pub struct Tumble {
    pub rot: Quat,
    /// Угловая скорость, рад/с (ось * скорость).
    pub spin: Vec3,
    /// Поворот вокруг вертикали (самородок поворачивается, когда скользит).
    pub yaw: f32,
    last_vel: Vec3,
    was_held: bool,
    started: bool,
}

impl Default for Tumble {
    fn default() -> Self {
        Tumble { rot: Quat::IDENTITY, spin: Vec3::ZERO, yaw: 0.0, last_vel: Vec3::ZERO, was_held: false, started: false }
    }
}

/// Сила, с которой ускорение руки наклоняет предмет, пружина назад и затухание (в руке).
const SWAY: f32 = 0.9;
const HELD_SPRING: f32 = 38.0;
const HELD_DAMP: f32 = 4.5;
/// Наибольший наклон в руке, рад.
const HELD_MAX: f32 = 1.1;

/// Шаг вращения одного тела (чистая функция, проверяется тестом).
pub fn tumble_step(t: &mut Tumble, b: &ItemBody, dt: f32) {
    if dt <= 0.0 {
        return;
    }
    let accel = ((b.vel - t.last_vel) / dt).clamp_length_max(80.0);
    let flying = !b.held && !b.resting && !b.floating;
    // Только что брошен (с руки или из инвентаря) — закрутить по скорости: вперёд через голову и чуть вбок.
    if flying && (t.was_held || !t.started) && b.vel.length() > 1.0 {
        let flip = Vec3::Y.cross(b.vel).normalize_or_zero() * b.vel.length().min(12.0) * 0.9;
        t.spin += flip + Vec3::Y * (b.vel.x - b.vel.z).signum() * 2.0;
    }
    t.started = true;
    t.was_held = b.held;
    t.last_vel = b.vel;
    let angle = t.rot.to_scaled_axis();
    let (spring, damp, push) = if b.held {
        // Отстаёт от руки: ускорение вправо — верх уходит влево.
        (HELD_SPRING, HELD_DAMP, accel.cross(Vec3::Y) * SWAY)
    } else if flying {
        (0.0, 0.25, Vec3::ZERO)
    } else if b.floating {
        (8.0, 2.5, Vec3::ZERO)
    } else {
        (70.0, 13.0, Vec3::ZERO)
    };
    t.spin += (push - angle * spring) * dt;
    t.spin *= (-damp * dt).exp();
    t.rot = (Quat::from_scaled_axis(t.spin * dt) * t.rot).normalize();
    if b.held {
        let a = t.rot.to_scaled_axis();
        if a.length() > HELD_MAX {
            t.rot = Quat::from_scaled_axis(a.clamp_length_max(HELD_MAX));
            t.spin *= 0.5;
        }
    }
}

fn tumble(time: Res<Time>, mut q: Query<(&ItemBody, &mut Tumble)>) {
    let dt = time.delta_secs().min(1.0 / 30.0);
    for (b, mut t) in &mut q {
        tumble_step(&mut t, b, dt);
    }
}

/// Что игрок держит из лежавшего и где оно в осях камеры.
#[derive(Resource, Default)]
pub struct Carry(pub Option<(Entity, Vec3)>);

pub struct ItemPhysicsPlugin;

impl Plugin for ItemPhysicsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Carry>()
            .add_systems(PreUpdate, input.after(bevy::input::InputSystems))
            .add_systems(
                Update,
                (
                    commands_in,
                    simulate.run_if(crate::menu::in_world).after(crate::player::PlayerSystems::Move),
                    tumble.run_if(crate::menu::in_world).after(simulate),
                    offer.in_set(crate::drops::Aiming),
                ),
            );
    }
}

// ---------- Рука ----------

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn input(
    screen: Res<crate::menu::Screen>,
    death: Res<crate::death_system::DeathState>,
    (ui, chat, fishing): (Res<crate::inventory::InventoryUi>, Res<crate::chat::ChatState>, Res<crate::fishing::Fishing>),
    time: Res<Time>,
    interact: Res<Interact>,
    aim: Res<crate::viewmodel::AimHit>,
    mut clicks: MessageReader<MouseButtonInput>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    mut carry: ResMut<Carry>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    mut bodies: Query<(&mut ItemBody, &Transform, Option<&mut Dropped>)>,
) {
    // Нажатия ниже гасятся, поэтому отпускание ловим по сообщениям.
    let released = clicks.read().any(|c| c.button == MouseButton::Left && c.state == ButtonState::Released);
    let Ok(cam) = camera.single() else {
        return;
    };
    let playing = *screen == crate::menu::Screen::Playing;
    let free = playing && !death.input_blocked() && !ui.open && (!chat.open || crate::shot::active());
    if let Some((e, local)) = carry.0 {
        // Подобрали, исчез, сменили мир.
        let Ok((mut b, tf, drop)) = bodies.get_mut(e) else {
            carry.0 = None;
            return;
        };
        let throw = free && mouse.just_pressed(MouseButton::Right);
        let lost = tf.translation.distance(cam.transform_point(local)) > CARRY_BREAK;
        if free {
            mouse.reset(MouseButton::Left);
            mouse.reset(MouseButton::Right);
        }
        if throw || released || lost || !free {
            b.held = false;
            b.resting = false;
            // Отпустил на махе — летит с этой скоростью.
            b.vel = if throw { throw_velocity(cam.forward().as_vec3()) } else { b.vel.clamp_length_max(THROW_SPEED) };
            if let Some(mut d) = drop {
                d.touch(time.elapsed_secs());
            }
            carry.0 = None;
        }
        return;
    }
    // Леска заброшена — клик для рыбалки.
    if !free || released || fishing.phase != crate::fishing::Phase::Idle || !mouse.just_pressed(MouseButton::Left) {
        return;
    }
    let Some(e) = interact.target else {
        return;
    };
    let Ok((mut b, tf, _)) = bodies.get_mut(e) else {
        return;
    };
    // Точнее, чем для E: клик рядом с предметом должен достаться инструменту.
    let Some(dist) = ray_hit(cam, tf.translation, 0.3) else {
        return;
    };
    // Камень или дерево ближе предмета — это удар.
    if aim.point.is_some_and(|p| p.distance(cam.translation()) + 0.3 < dist) {
        return;
    }
    take(e, &mut b, &mut carry, cam, tf.translation);
    mouse.reset(MouseButton::Left);
}

fn take(e: Entity, b: &mut ItemBody, carry: &mut Carry, cam: &GlobalTransform, at: Vec3) {
    b.held = true;
    b.resting = false;
    b.floating = false;
    carry.0 = Some((e, cam.affine().inverse().transform_point3(at)));
}

fn throw_velocity(fwd: Vec3) -> Vec3 {
    fwd * THROW_SPEED + Vec3::Y * 1.5
}

/// Пока предмет в руке, E кладёт в инвентарь именно его. Без подсказки.
fn offer(carry: Res<Carry>, mut interact: ResMut<Interact>) {
    if let Some((e, _)) = carry.0 {
        interact.offer(e, -1.0, String::new());
    }
}

/// /carry — взять ближний предмет, /carry throw — бросить (проверка снимками).
fn commands_in(
    mut cmds: MessageReader<crate::chat::ChatCommand>,
    mut carry: ResMut<Carry>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    mut bodies: Query<(Entity, &mut ItemBody, &Transform)>,
) {
    for crate::chat::ChatCommand(c) in cmds.read() {
        let Ok(cam) = camera.single() else {
            continue;
        };
        match c.trim() {
            "carry" => {
                let eye = cam.translation();
                let near = bodies.iter().map(|(e, _, t)| (e, t.translation.distance(eye))).min_by(|a, b| a.1.total_cmp(&b.1));
                if let Some((e, _)) = near.filter(|n| n.1 < REACH)
                    && let Ok((_, mut b, tf)) = bodies.get_mut(e)
                {
                    take(e, &mut b, &mut carry, cam, tf.translation);
                }
            }
            "carry throw" => {
                if let Some((_, mut b, _)) = carry.0.take().and_then(|(e, _)| bodies.get_mut(e).ok()) {
                    b.held = false;
                    b.vel = throw_velocity(cam.forward().as_vec3());
                }
            }
            _ => {}
        }
    }
}

// ---------- Движение ----------

/// Высота, на которой лежит предмет: земля, шпалы или верх камня под ним.
fn floor(obstacles: &Obstacles, p: Vec3) -> f32 {
    let g = crate::camp::mine::ground(p);
    // На рельсах — верх шпал (иначе кристалл проваливался в них).
    let g = crate::camp::mine::rail_top(p).filter(|t| *t <= p.y + 0.3).map_or(g, |t| t.max(g));
    obstacles.rock_top_at(p.xz(), Some(p.y)).filter(|t| *t <= p.y + 0.3).map_or(g, |t| t.max(g))
}

/// Пол или верх мебели под предметом, чей низ на высоте `bottom`.
fn support(obstacles: &Obstacles, p: Vec3, edge: f32, bottom: f32) -> f32 {
    let g = floor(obstacles, p);
    let g = crate::structures::collide::top_under(p, edge, bottom).map_or(g, |t| t.max(g));
    obstacles.furniture_top(p.xz(), edge, bottom).map_or(g, |t| t.max(g))
}

/// Стена ли в точке: камень шахты, крутой склон, бок валуна.
fn blocked(obstacles: &Obstacles, p: Vec3, half: f32) -> bool {
    use crate::camp::{layout, mine, oldmine};
    if mine::inside(p) && !layout::in_shaft(p.x, p.z) {
        return mine::solid(p);
    }
    if oldmine::inside(p) {
        return oldmine::solid(p);
    }
    // Стенки построек мира, бочки, ящики, вагонетки: предмет отскакивает, а не пролетает.
    crate::structures::collide::solid_at(p, half * 0.6) || crate::building::grid::solid(p) || mine::ground(p) + half > p.y + WALL || obstacles.rock_top_at(p.xz(), Some(p.y)).is_some_and(|t| t > p.y + 0.3)
}

/// Скорость в воде на глубине `depth`: вязко и медленно вверх, к глубине плавания.
fn swim(mut vel: Vec3, depth: f32, dt: f32) -> Vec3 {
    let slow = (-2.5 * dt).exp();
    vel.x *= slow;
    vel.z *= slow;
    let want = ((depth - FLOAT_DEPTH) * 1.5).clamp(-0.4, RISE);
    vel.y += (want - vel.y) * (1.0 - (-3.5 * dt).exp());
    vel
}

/// Касание пола: (новая скорость, лёг ли).
fn land(vel: Vec3, dt: f32) -> (Vec3, bool) {
    if vel.y < -2.0 {
        return (Vec3::new(vel.x * 0.7, -vel.y * 0.3, vel.z * 0.7), false);
    }
    let slow = (-5.0 * dt).exp();
    let v = Vec3::new(vel.x * slow, vel.y.max(0.0), vel.z * slow);
    if v.length() < REST_SPEED { (Vec3::ZERO, true) } else { (v, false) }
}

/// Столкновение тела `a` с телом `b`: (сдвиг a, сдвиг b, скорость a, скорость b).
/// Тело в руке не сдвигается и скорости не теряет. `None` — не касаются.
fn push(a: (Vec3, &ItemBody), b: (Vec3, &ItemBody)) -> Option<(Vec3, Vec3, Vec3, Vec3)> {
    let d = b.0 - a.0;
    let min = a.1.radius + b.1.radius;
    let len = d.length();
    if len >= min {
        return None;
    }
    // Точно друг на друге (только что выпали вместе): расходятся вбок, а не дрожат стопкой.
    let n = if d.xz().length() < 0.02 { Vec3::new(1.0, 0.3 * d.y.signum(), 0.0).normalize() } else { d / len };
    let (ka, kb) = match (a.1.held, b.1.held) {
        (true, true) => return None,
        (true, false) => (0.0, 1.0),
        (false, true) => (1.0, 0.0),
        _ => (0.5, 0.5),
    };
    let fix = n * (min - len) * 0.5;
    let (mut va, mut vb) = (a.1.vel, b.1.vel);
    let closing = (va - vb).dot(n);
    if closing > 0.0 {
        let j = n * closing * (1.0 + BOUNCE);
        va -= j * ka;
        vb += j * kb;
    }
    Some((-fix * ka, fix * kb, va, vb))
}

/// Игрок телом толкает предмет: (сдвиг, новая скорость предмета). `None` — не касается.
fn kick(feet: Vec3, player: Vec3, at: Vec3, vel: Vec3, radius: f32) -> Option<(Vec3, Vec3)> {
    let h = at.y - feet.y;
    if !(-0.1..PLAYER_H).contains(&h) {
        return None;
    }
    let d = (at - feet).xz();
    let min = PLAYER_R + radius;
    if d.length() >= min {
        return None;
    }
    // Точно под ногами — в сторону движения.
    let n = if d.length() < 0.03 { player.xz().normalize_or(Vec2::X) } else { d.normalize() };
    let fix = n * (min - d.length());
    let push = player.xz().dot(n).max(0.0) * 1.1;
    let now = vel.xz().dot(n);
    let v = vel.xz() + n * (push - now).max(0.0);
    Some((Vec3::new(fix.x, 0.0, fix.y), Vec3::new(v.x, vel.y, v.y)))
}

fn cell(p: Vec3) -> IVec3 {
    p.floor().as_ivec3()
}

#[allow(clippy::type_complexity)]
#[allow(clippy::too_many_arguments)]
fn simulate(
    time: Res<Time>,
    obstacles: Res<Obstacles>,
    carry: Res<Carry>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    player: Query<(&Player, &Transform), Without<ItemBody>>,
    mut q: Query<(Entity, &mut ItemBody, &mut Transform)>,
    mut grid: Local<HashMap<IVec3, Vec<Entity>>>,
    (dropped, mut splashes): (Query<&crate::drops::Dropped>, ResMut<crate::splash::SplashRequests>),
    (nuggets, mut sfx): (Query<&crate::camp::underground::Nugget>, MessageWriter<crate::sound::Sfx>),
) {
    let dt = time.delta_secs().min(1.0 / 30.0);
    let hold = carry.0.zip(camera.single().ok()).map(|((_, local), cam)| cam.transform_point(local));
    let body = player.single().ok().map(|(p, tf)| (tf.translation, p.velocity));
    grid.clear();
    let mut moving = Vec::new();
    for (e, mut b, mut tf) in &mut q {
        if let Some((feet, vel)) = body
            && !b.held
            && let Some((by, v)) = kick(feet, vel, tf.translation, b.vel, b.radius)
        {
            shift(&obstacles, &mut tf, by, b.half);
            b.vel = v;
            b.resting = false;
        }
        let was = tf.translation;
        let fall = b.vel.y;
        let impact = step(&obstacles, b, &mut tf, hold, dt);
        // Кристалл стукнулся о пол (отскоки тоже, пока бьётся сильно).
        if impact > CLINK_SPEED
            && let Ok(n) = nuggets.get(e)
        {
            use crate::sound::SfxId as S;
            let id = if n.size < 0.35 { S::CrystalLight } else if n.size < 0.7 { S::CrystalMedium } else { S::CrystalHeavy };
            sfx.write(crate::sound::Sfx { id, at: Some(tf.translation) });
        }
        // Упал в воду: всплеск по весу.
        if fall < -1.5 && crate::water::depth_at(was) <= 0.0 && crate::water::depth_at(tf.translation) > 0.0 {
            let kg = dropped.get(e).map_or(2.0, |d| d.stack.item.mass() * (d.stack.count.min(10) as f32).sqrt());
            splashes.1.push((tf.translation.with_y(crate::water::WATER_Y - 0.05), crate::splash::tier(kg)));
            crate::sound::play_at(crate::sound::SfxId::ItemSplash, tf.translation);
        }
        let key = cell(tf.translation);
        grid.entry(key).or_default().push(e);
    }
    for (e, b, _) in &q {
        if !b.resting {
            moving.push(e);
        }
    }
    // Толкание: двигающиеся со всеми рядом (каждая пара один раз).
    for &a in &moving {
        let Ok((_, _, ta)) = q.get(a) else {
            continue;
        };
        let c = cell(ta.translation);
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    for &other in grid.get(&(c + IVec3::new(dx, dy, dz))).into_iter().flatten() {
                        if other == a {
                            continue;
                        }
                        let Ok([(_, mut ba, mut ta), (_, mut bb, mut tb)]) = q.get_many_mut([a, other]) else {
                            continue;
                        };
                        if !bb.resting && other < a {
                            continue;
                        }
                        let Some((sa, sb, va, vb)) = push((ta.translation, &ba), (tb.translation, &bb)) else {
                            continue;
                        };
                        shift(&obstacles, &mut ta, sa, ba.half);
                        ba.vel = va;
                        shift(&obstacles, &mut tb, sb, bb.half);
                        bb.vel = vb;
                        bb.resting = false;
                    }
                }
            }
        }
    }
}

/// Раздвинуть, но не в стену.
fn shift(obstacles: &Obstacles, tf: &mut Transform, by: Vec3, half: f32) {
    let p = tf.translation + by;
    if by != Vec3::ZERO && !blocked(obstacles, p, half) {
        tf.translation = p;
    }
}

/// Возвращает скорость удара о землю (0 — не ударился): по ней звук падения кристалла.
fn step(obstacles: &Obstacles, mut b: Mut<ItemBody>, tf: &mut Mut<Transform>, hold: Option<Vec3>, dt: f32) -> f32 {
    use crate::camp::{layout, mine};
    let old = tf.translation;
    let mut impact = 0.0;
    if b.resting {
        let ground = support(obstacles, old, b.radius * 0.6, old.y - b.half) + b.half;
        // Землю могли выкопать или насыпать — тогда снова двигается.
        if old.y <= ground + 0.05 && old.y >= ground - 0.3 {
            return 0.0;
        }
        b.resting = false;
    }
    let depth = crate::water::depth_at(old);
    let wet = depth > 0.0;
    if b.held {
        if let Some(h) = hold {
            b.vel = ((h - old) * CARRY_SPEED).clamp_length_max(14.0);
        }
    } else if wet {
        b.vel = swim(b.vel, depth, dt);
    } else {
        b.vel.y -= GRAVITY * dt;
    }
    let mut p = old + b.vel * dt;
    // Стена: по горизонтали дальше нельзя (если уже внутри — выпускаем).
    if blocked(obstacles, p.with_y(old.y), b.half) && !blocked(obstacles, old, b.half) {
        p.x = old.x;
        p.z = old.z;
        b.vel.x *= -BOUNCE;
        b.vel.z *= -BOUNCE;
    }
    // Низ до шага: быстро падающий предмет не проскочит верх мебели.
    let bottom = old.y - b.half;
    let edge = b.radius * 0.6;
    let out = if b.held { p.xz() } else { obstacles.push_out_at(p.xz(), edge, bottom) };
    if out != p.xz() {
        // Ствол или мебель: скорость внутрь гаснет.
        let n = (out - p.xz()).normalize_or_zero();
        let into = b.vel.xz().dot(n).min(0.0);
        b.vel.x -= n.x * into * (1.0 + BOUNCE);
        b.vel.z -= n.y * into * (1.0 + BOUNCE);
        p.x = out.x;
        p.z = out.y;
    }
    if mine::inside(p) && !layout::in_shaft(p.x, p.z) {
        let ceil = mine::ceiling(p) - b.half;
        if p.y > ceil {
            p.y = ceil;
            b.vel.y = b.vel.y.min(0.0);
        }
    }
    if let Some(c) = crate::camp::oldmine::ceiling(p) {
        let ceil = c - b.half;
        if p.y > ceil {
            p.y = ceil;
            b.vel.y = b.vel.y.min(0.0);
        }
    }
    let ground = support(obstacles, p, edge, bottom) + b.half;
    if p.y <= ground {
        p.y = ground;
        if !b.held {
            if wet {
                b.vel.y = b.vel.y.max(0.0);
            } else {
                impact = -b.vel.y;
                let (v, rest) = land(b.vel, dt);
                b.vel = v;
                b.resting = rest;
            }
        }
    }
    // У самой поверхности и не на дне — плавает.
    b.floating = !b.held && !b.resting && depth > -0.15 && depth < 0.4 && b.vel.y.abs() < 0.8 && p.y > ground + 0.02;
    tf.translation = p;
    impact
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    fn body(vel: Vec3) -> ItemBody {
        ItemBody::new(vel, 0.2, 0.2)
    }

    #[test]
    fn sunk_item_rises_slowly_and_stays_at_the_surface() {
        // Брошен с силой вниз на глубину 3 м.
        let (mut depth, mut vel) = (3.0f32, Vec3::new(2.0, -5.0, 0.0));
        let mut t = 0.0;
        let mut top = f32::MIN;
        let mut reached = None;
        while t < 30.0 {
            vel = swim(vel, depth, DT);
            depth -= vel.y * DT;
            top = top.max(vel.y);
            t += DT;
            if depth < 0.2 && reached.is_none() {
                reached = Some(t);
            }
        }
        assert!(top <= RISE + 1e-3, "всплывает быстрее {RISE}: {top}");
        assert!(reached.is_some_and(|t| t > 4.0 && t < 20.0), "{reached:?}");
        assert!((depth - FLOAT_DEPTH).abs() < 0.03, "{depth}");
        assert!(vel.length() < 0.05);
    }

    #[test]
    fn moving_item_pushes_a_resting_one() {
        let a = body(Vec3::X * 4.0);
        let b = body(Vec3::ZERO);
        let (sa, sb, va, vb) = push((Vec3::ZERO, &a), (Vec3::X * 0.3, &b)).expect("касаются");
        assert!(vb.x > 2.0 && va.x < 2.0, "{va} {vb}");
        // Импульс сохраняется, тела раздвигаются.
        assert!((va.x + vb.x - 4.0).abs() < 1e-4);
        assert!(sa.x < 0.0 && sb.x > 0.0);
        assert!(push((Vec3::ZERO, &a), (Vec3::X * 0.5, &b)).is_none());
    }

    #[test]
    fn held_item_sways_thrown_spins_and_landed_settles() {
        let dt = 1.0 / 60.0;
        let mut t = Tumble::default();
        let mut b = ItemBody::new(Vec3::ZERO, 0.1, 0.1);
        b.held = true;
        tumble_step(&mut t, &b, dt);
        // Рука резко пошла вправо: предмет наклоняется, но не больше предела.
        for _ in 0..20 {
            b.vel.x += 0.6;
            tumble_step(&mut t, &b, dt);
        }
        let tilt = t.rot.to_scaled_axis();
        assert!(tilt.length() > 0.1 && tilt.length() <= HELD_MAX + 1e-3, "{tilt}");
        // Бросок: кувыркается.
        b.held = false;
        b.vel = Vec3::new(0.0, 1.5, -11.0);
        tumble_step(&mut t, &b, dt);
        assert!(t.spin.length() > 5.0);
        // Лёг — через пару секунд прямо.
        b.resting = true;
        b.vel = Vec3::ZERO;
        for _ in 0..180 {
            tumble_step(&mut t, &b, dt);
        }
        assert!(t.rot.to_scaled_axis().length() < 0.05 && t.rot.is_finite());
    }

    #[test]
    fn held_item_pushes_but_is_not_pushed() {
        let mut a = body(Vec3::X * 3.0);
        a.held = true;
        let (sa, _, va, vb) = push((Vec3::ZERO, &a), (Vec3::X * 0.2, &body(Vec3::ZERO))).expect("касаются");
        assert_eq!(sa, Vec3::ZERO);
        assert_eq!(va, a.vel);
        assert!(vb.x >= 3.0);
    }

    #[test]
    fn player_body_kicks_items_away() {
        let (by, v) = kick(Vec3::ZERO, Vec3::X * 4.0, Vec3::new(0.4, 0.2, 0.0), Vec3::ZERO, 0.2).expect("касается");
        assert!(by.x > 0.0 && v.x > 4.0 && v.y == 0.0);
        // Стоя — только раздвигает; выше головы и далеко не достаёт.
        let (_, v) = kick(Vec3::ZERO, Vec3::ZERO, Vec3::new(0.4, 0.2, 0.0), Vec3::ZERO, 0.2).expect("касается");
        assert_eq!(v, Vec3::ZERO);
        assert!(kick(Vec3::ZERO, Vec3::X, Vec3::new(0.4, 2.0, 0.0), Vec3::ZERO, 0.2).is_none());
        assert!(kick(Vec3::ZERO, Vec3::X, Vec3::new(0.7, 0.2, 0.0), Vec3::ZERO, 0.2).is_none());
        let (by, _) = kick(Vec3::ZERO, Vec3::ZERO, Vec3::ZERO, Vec3::ZERO, 0.2).expect("касается");
        assert!(by.is_finite() && by.length() > 0.5);
    }

    #[test]
    fn stacked_items_slide_apart() {
        let (_, sb, ..) = push((Vec3::ZERO, &body(Vec3::ZERO)), (Vec3::ZERO, &body(Vec3::ZERO))).expect("касаются");
        assert!(sb.x > 0.0 && sb.is_finite());
    }

    #[test]
    fn landing_bounces_then_rests() {
        let (v, rest) = land(Vec3::new(1.0, -6.0, 0.0), DT);
        assert!(v.y > 1.0 && !rest);
        let mut v = Vec3::new(3.0, -0.2, 0.0);
        let mut frames = 0;
        loop {
            let (n, rest) = land(v, DT);
            if rest {
                break;
            }
            v = n - Vec3::Y * GRAVITY * DT;
            frames += 1;
            assert!(frames < 120, "не останавливается");
        }
        assert!(frames > 10, "толкнутый предмет должен проскользить");
    }
}
