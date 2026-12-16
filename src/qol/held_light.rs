//! Фонарь и факел в руке (Prerelease, этап B): гладкие объёмные модели вместо кубиков,
//! светятся. Фонарь висит на дужке и качается маятником от движений игрока (разгон, торможение,
//! поворот головы), факел горит языками пламени и пускает дым в мир. Цветок (правки 2026-12-12c)
//! стоит стеблем вверх и качается тем же маятником в обратную сторону, с головки летит пыльца.
//!
//! У `HeldModel` для них пустышка (`hands::setup`), рисует этот модуль: сущность `HeldLight3d`
//! рядом с `HeldModel` под `ToolPivot`, в той же точке, но всегда стоит «вверх» по камере.

use super::light_sources::{LightProfile, LightSource};
use crate::hands::HeldModel;
use crate::inventory::{Inventory, Item};
use crate::player::PlayerCamera;
use crate::structures::geo::Geo;
use bevy::camera::visibility::RenderLayers;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;

/// Свет фонаря в руке: ровнее и шире факела, заметно освещает всё вокруг игрока.
const LAMP_HELD: LightProfile = LightProfile { color: Color::srgb(1.0, 0.76, 0.45), radius: 14.0, intensity: 160_000.0, flicker: 0.2 };

/// Длина «маятника» фонаря (м): от дужки до середины стекла.
const PENDULUM: f32 = 0.11;
/// Сколько секунд живёт клуб дыма.
const SMOKE_LIFE: f32 = 1.8;
const SMOKE_STEPS: usize = 6;

/// Сколько секунд живёт пылинка цветка.
const POLLEN_LIFE: f32 = 2.6;

#[derive(Resource)]
struct HeldAssets {
    flowers: Vec<Handle<Mesh>>,
    flower_mat: Handle<StandardMaterial>,
    pollen: Handle<StandardMaterial>,
    lamp: Handle<Mesh>,
    lamp_glass: Handle<Mesh>,
    torch: Handle<Mesh>,
    ball: Handle<Mesh>,
    body: Handle<StandardMaterial>,
    glass: Handle<StandardMaterial>,
    fire: [Handle<StandardMaterial>; 3],
    smoke: [Handle<StandardMaterial>; SMOKE_STEPS],
}

/// Корень модели в руке. `kind` — что сейчас показано.
#[derive(Component)]
struct HeldLight3d {
    kind: Option<Item>,
}

/// Пыльца с цветка в руке: редкие светлые пылинки уходят в мир, медленно плывут и тают.
fn pollen(
    mut commands: Commands,
    time: Res<Time>,
    assets: Res<HeldAssets>,
    heads: Query<(&GlobalTransform, &InheritedVisibility), With<FlowerHead>>,
    mut motes: Query<(Entity, &mut Pollen, &mut Transform)>,
    mut acc: Local<f32>,
    mut seed: Local<u32>,
) {
    let dt = time.delta_secs().min(1.0 / 30.0);
    let t = time.elapsed_secs();
    let mut rnd = || {
        *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (*seed >> 8) as f32 / (1u32 << 24) as f32
    };
    // Голова цветка — в слое руки; в мир пылинки выходят у камеры игрока, чуть впереди.
    if let Some((gt, _)) = heads.iter().find(|(_, v)| v.get()) {
        *acc += dt * 5.0;
        while *acc >= 1.0 {
            *acc -= 1.0;
            let at = gt.translation() + Vec3::new(rnd() - 0.5, rnd() - 0.3, rnd() - 0.5) * 0.06;
            let vel = Vec3::new((rnd() - 0.5) * 0.18, 0.05 + rnd() * 0.12, (rnd() - 0.5) * 0.18);
            commands.spawn((
                Pollen { vel, age: 0.0 },
                Mesh3d(assets.ball.clone()),
                MeshMaterial3d(assets.pollen.clone()),
                Transform::from_translation(at).with_scale(Vec3::splat(0.006)),
                NotShadowCaster,
            ));
        }
    }
    for (e, mut p, mut tf) in &mut motes {
        p.age += dt;
        if p.age >= POLLEN_LIFE {
            commands.entity(e).despawn();
            continue;
        }
        p.vel *= (-0.8 * dt).exp();
        p.vel.x += (t * 1.7 + p.age * 3.0 + tf.translation.z * 9.0).sin() * 0.06 * dt;
        p.vel.y -= 0.02 * dt;
        tf.translation += p.vel * dt;
        let k = p.age / POLLEN_LIFE;
        tf.scale = Vec3::splat(0.006 * (1.0 - k * k));
    }
}

/// Фонарь во второй руке: корень под `offhand::OffRoot`, рядом с моделью второй руки.
#[derive(Component)]
struct OffLamp;

/// Подвес фонаря (качается).
#[derive(Component)]
struct LampSwing;

/// Стебель цветка (качается против фонаря: опора внизу).
#[derive(Component)]
struct FlowerSway;

/// Головка цветка: отсюда летит пыльца.
#[derive(Component)]
struct FlowerHead;

/// Пылинка цветка в мире.
#[derive(Component)]
struct Pollen {
    vel: Vec3,
    age: f32,
}

/// Язык пламени факела: номер (0 — нижний, крупный).
#[derive(Component)]
struct Tongue(usize);

/// Свет фонаря от руки (у факела свой, в `torch`).
#[derive(Component)]
struct LampLight;

#[derive(Component)]
struct Smoke {
    vel: Vec3,
    age: f32,
    size: f32,
}

/// Маятник фонаря: отклонение (x — вбок, y — вперёд-назад, рад) и скорость.
#[derive(Resource, Default, Debug)]
struct Pendulum {
    angle: Vec2,
    speed: Vec2,
    last_pos: Option<Vec3>,
    last_vel: Vec3,
    last_yaw: Option<f32>,
}

impl Pendulum {
    /// Шаг маятника. `push` — разгон камеры в её осях (м/с²): фонарь отстаёт в обратную сторону.
    fn step(&mut self, push: Vec2, dt: f32) {
        let g = 9.8 / PENDULUM.max(0.02);
        // Затухание сильнее, толчок слабее (правки 2026-12-12c: «убавь дёргание лампы при ходьбе»).
        let acc = -self.angle * g - self.speed * 5.5 - push / PENDULUM * 0.45;
        self.speed += acc * dt;
        self.angle += self.speed * dt;
        self.angle = self.angle.clamp(Vec2::splat(-0.9), Vec2::splat(0.9));
    }
}

/// Фонарь: дужка сверху (начало координат — в кулаке), крышка-конус, четыре стойки, дно.
fn lamp_geo() -> (Geo, Geo) {
    let iron = [0.22, 0.22, 0.24];
    let brass = [0.62, 0.48, 0.24];
    let mut g = Geo::default();
    // Дужка: полукольцо из кулака вниз к крышке.
    let pts: Vec<Vec3> = (0..=8).map(|k| {
        let a = k as f32 / 8.0 * std::f32::consts::PI;
        Vec3::new(-a.cos() * 0.032, -0.03 + a.sin() * 0.03, 0.0)
    }).collect();
    g.rope(&pts, 0.0045, iron);
    let top = -0.035;
    g.tube(Vec3::Y * (top - 0.006), Vec3::Y * (top - 0.03), 0.014, 0.046, 12, iron, Some(iron));
    g.tube(Vec3::Y * (top - 0.03), Vec3::Y * (top - 0.036), 0.048, 0.048, 12, brass, Some(brass));
    let (y0, y1) = (top - 0.036, top - 0.125);
    for k in 0..4 {
        let a = k as f32 / 4.0 * std::f32::consts::TAU + std::f32::consts::FRAC_PI_4;
        let p = Vec3::new(a.cos(), 0.0, a.sin()) * 0.041;
        g.tube(p + Vec3::Y * y0, p + Vec3::Y * y1, 0.0055, 0.0055, 6, iron, None);
    }
    g.tube(Vec3::Y * y1, Vec3::Y * (y1 - 0.016), 0.05, 0.044, 12, brass, Some(iron));
    let mut glass = Geo::default();
    glass.tube(Vec3::Y * (y0 - 0.002), Vec3::Y * (y1 + 0.002), 0.036, 0.036, 12, [1.0, 0.86, 0.55], Some([1.0, 0.92, 0.7]));
    (g, glass)
}

/// Факел: палка (кулак около её нижней трети) и обмотка сверху.
fn torch_geo() -> Geo {
    let mut g = Geo::default();
    let wood = [0.52, 0.34, 0.18];
    g.tube(Vec3::Y * -0.07, Vec3::Y * 0.16, 0.014, 0.017, 8, wood, Some([0.40, 0.26, 0.14]));
    // Обмотка с углём: три витка потолще.
    for k in 0..3 {
        let y = 0.125 + k as f32 * 0.016;
        g.tube(Vec3::Y * y, Vec3::Y * (y + 0.014), 0.022, 0.021, 8, if k % 2 == 0 { [0.16, 0.14, 0.14] } else { [0.26, 0.20, 0.15] }, Some([0.12, 0.11, 0.11]));
    }
    g
}

/// Верх обмотки факела (оттуда пламя и дым).
const TORCH_TOP: f32 = 0.172;

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>) {
    let (lamp, glass) = lamp_geo();
    let body = mats.add(StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.55, metallic: 0.2, ..default() });
    let glow = |m: &mut Assets<StandardMaterial>, c: Color, e: LinearRgba| m.add(StandardMaterial { base_color: c, emissive: e, unlit: true, ..default() });
    let fire = [
        glow(&mut mats, Color::srgb(1.0, 0.95, 0.65), LinearRgba::rgb(8.0, 6.0, 2.4)),
        glow(&mut mats, Color::srgb(1.0, 0.72, 0.26), LinearRgba::rgb(7.0, 3.4, 0.8)),
        glow(&mut mats, Color::srgb(0.98, 0.42, 0.10), LinearRgba::rgb(5.0, 1.4, 0.2)),
    ];
    let smoke = std::array::from_fn(|k| {
        let a = 0.42 * (1.0 - k as f32 / SMOKE_STEPS as f32);
        mats.add(StandardMaterial { base_color: Color::srgba(0.32, 0.30, 0.29, a), alpha_mode: AlphaMode::Blend, unlit: true, ..default() })
    });
    let flowers = crate::nature::flowers::Species::ALL.iter().map(|s| meshes.add(crate::nature::flowers::held_geo(*s).build())).collect();
    let pollen = mats.add(StandardMaterial { base_color: Color::srgb(1.0, 0.92, 0.55), emissive: LinearRgba::rgb(2.4, 2.0, 0.8), unlit: true, alpha_mode: AlphaMode::Blend, ..default() });
    commands.insert_resource(HeldAssets {
        flowers,
        // Без освещения: лицом к камере цветок оказывался против солнца, и белая ромашка выходила серой.
        flower_mat: mats.add(StandardMaterial { base_color: Color::srgb(0.92, 0.92, 0.92), unlit: true, perceptual_roughness: 0.8, reflectance: 0.15, double_sided: true, cull_mode: None, ..default() }),
        pollen,
        lamp: meshes.add(lamp.build()),
        lamp_glass: meshes.add(glass.build()),
        torch: meshes.add(torch_geo().build()),
        ball: meshes.add(Sphere::new(1.0).mesh().ico(2).unwrap_or_else(|_| Sphere::new(1.0).mesh().uv(10, 8))),
        body,
        glass: glow(&mut mats, Color::srgb(1.0, 0.84, 0.52), LinearRgba::rgb(5.5, 3.6, 1.5)),
        fire,
        smoke,
    });
}

/// Что из света сейчас в главной руке.
fn shown(inv: &Inventory) -> Option<Item> {
    inv.held().filter(|i| matches!(i, Item::Lamp | Item::Torch | Item::Flower(_)))
}

/// Модель рядом с `HeldModel`: создать, переключить фонарь/факел, поставить в кулак «вверх» по камере.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn follow(
    mut commands: Commands,
    assets: Res<HeldAssets>,
    inv: Res<Inventory>,
    cam: Query<&GlobalTransform, With<PlayerCamera>>,
    held: Query<(&Transform, &Visibility, &RenderLayers, &ChildOf), (With<HeldModel>, Without<HeldLight3d>)>,
    pivots: Query<&GlobalTransform>,
    mut roots: Query<(Entity, &mut HeldLight3d, &mut Transform, &mut Visibility), Without<HeldModel>>,
) {
    let Ok((htf, hvis, layer, parent)) = held.single() else { return };
    let want = shown(&inv);
    let Some((e, mut root, mut tf, mut vis)) = roots.iter_mut().next() else {
        commands.entity(parent.parent()).with_child((HeldLight3d { kind: None }, Transform::IDENTITY, Visibility::Hidden));
        return;
    };
    if root.kind != want {
        root.kind = want;
        commands.entity(e).despawn_children();
        let part = |mesh: &Handle<Mesh>, mat: &Handle<StandardMaterial>| (Mesh3d(mesh.clone()), MeshMaterial3d(mat.clone()), layer.clone(), NotShadowCaster);
        match want {
            Some(Item::Lamp) => {
                commands.entity(e).with_children(|c| {
                    c.spawn((LampSwing, Transform::IDENTITY, Visibility::Inherited)).with_children(|s| {
                        s.spawn(part(&assets.lamp, &assets.body));
                        s.spawn(part(&assets.lamp_glass, &assets.glass));
                    });
                });
            }
            Some(Item::Flower(sp)) => {
                let i = crate::nature::flowers::Species::ALL.iter().position(|x| *x == sp).unwrap_or(0);
                commands.entity(e).with_children(|c| {
                    c.spawn((FlowerSway, Transform::from_scale(Vec3::splat(0.8)), Visibility::Inherited)).with_children(|s| {
                        s.spawn(part(&assets.flowers[i], &assets.flower_mat));
                        s.spawn((FlowerHead, Transform::from_xyz(0.01, 0.17, 0.0), Visibility::Inherited));
                    });
                });
            }
            Some(_) => {
                commands.entity(e).with_children(|c| {
                    c.spawn(part(&assets.torch, &assets.body));
                    for k in 0..3 {
                        c.spawn((Tongue(k), part(&assets.ball, &assets.fire[k]), Transform::from_xyz(0.0, TORCH_TOP, 0.0).with_scale(Vec3::splat(0.01))));
                    }
                });
            }
            None => {}
        }
    }
    vis.set_if_neq(if want.is_some() { *hvis } else { Visibility::Hidden });
    // В кулаке, но «вверх» по камере: фонарь висит, факел стоит, как бы ни был повёрнут кулак.
    let (Ok(cam), Ok(pivot)) = (cam.single(), pivots.get(parent.parent())) else { return };
    let up = pivot.rotation().inverse() * cam.rotation();
    // Фонарь выше кулака (иначе его закрывает хотбар): рука держит его приподнятым.
    let lift = match want {
        Some(Item::Torch) => Vec3::ZERO,
        Some(Item::Flower(_)) => Vec3::new(-0.03, 0.07, -0.03),
        _ => Vec3::new(-0.04, 0.17, -0.03),
    };
    tf.translation = htf.translation + up * lift;
    tf.rotation = up * Quat::from_rotation_z(if want == Some(Item::Torch) { -0.18 } else { 0.0 }) * Quat::from_rotation_x(if want == Some(Item::Torch) { -0.12 } else { 0.0 });
}

/// Маятник фонаря: разгон и поворот камеры раскачивают его, потом он успокаивается.
#[allow(clippy::type_complexity)]
fn swing(time: Res<Time>, cam: Query<&GlobalTransform, With<PlayerCamera>>, mut pend: ResMut<Pendulum>, mut q: Query<(&mut Transform, Has<FlowerSway>), Or<(With<LampSwing>, With<FlowerSway>)>>) {
    let dt = time.delta_secs().clamp(1e-4, 1.0 / 30.0);
    let Ok(cam) = cam.single() else { return };
    let pos = cam.translation();
    let vel = pend.last_pos.map_or(Vec3::ZERO, |p| (pos - p) / dt);
    // Телепорт или возрождение — не рывок.
    let vel = if vel.length() > 30.0 { pend.last_vel } else { vel };
    pend.last_pos = Some(pos);
    // Скорость сглажена: покачивание головы при шагах не дёргает фонарь каждый шаг.
    let vel = pend.last_vel.lerp(vel, 1.0 - (-dt * 6.0).exp());
    let acc = (vel - pend.last_vel) / dt;
    pend.last_vel = vel;
    let (yaw, _, _) = cam.rotation().to_euler(EulerRot::YXZ);
    let turn = pend.last_yaw.map_or(0.0, |y| {
        let mut d = yaw - y;
        if d > std::f32::consts::PI {
            d -= std::f32::consts::TAU;
        } else if d < -std::f32::consts::PI {
            d += std::f32::consts::TAU;
        }
        d / dt
    });
    pend.last_yaw = Some(yaw);
    let local = cam.rotation().inverse() * acc.clamp_length_max(25.0);
    // Вбок: разгон вбок и поворот головы (кулак уезжает, фонарь отстаёт); вперёд-назад: разгон вперёд.
    let push = Vec2::new(local.x + turn.clamp(-8.0, 8.0) * 0.5, -local.z);
    pend.step(push, dt);
    let rot = Quat::from_rotation_z(-pend.angle.x) * Quat::from_rotation_x(pend.angle.y);
    for (mut tf, flower) in &mut q {
        // Цветок стоит на опоре снизу: головка отстаёт туда же, куда низ фонаря, — наклон обратный.
        // Цветок чуть наклонён головкой к камере: видно лицо цветка, а не изнанку.
        tf.rotation = if flower { Quat::from_rotation_x(0.6) * rot.inverse() } else { rot };
    }
}

/// Языки пламени факела: дрожат и тянутся вверх; дым уходит в мир.
#[allow(clippy::too_many_arguments)]
fn flame(
    mut commands: Commands,
    time: Res<Time>,
    assets: Res<HeldAssets>,
    mut tongues: Query<(&Tongue, &mut Transform, &GlobalTransform, &InheritedVisibility)>,
    mut smokes: Query<(Entity, &mut Smoke, &mut Transform, &mut MeshMaterial3d<StandardMaterial>), Without<Tongue>>,
    mut acc: Local<f32>,
    mut seed: Local<u32>,
) {
    let t = time.elapsed_secs();
    let dt = time.delta_secs().min(1.0 / 30.0);
    let mut rnd = || {
        *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (*seed >> 8) as f32 / (1u32 << 24) as f32
    };
    let mut top = None;
    for (k, mut tf, gt, vis) in &mut tongues {
        let i = k.0 as f32;
        let flick = 1.0 + 0.18 * (t * (9.0 + i * 3.1)).sin() + 0.1 * (t * (17.0 + i * 5.3)).sin();
        let r = [0.026, 0.019, 0.012][k.0] * flick;
        let h = [0.03, 0.055, 0.08][k.0] * (1.0 + 0.15 * (t * (6.0 + i)).sin());
        tf.translation = Vec3::new(0.004 * (t * (7.0 + i * 2.0)).sin() * i, TORCH_TOP + h * 0.55, 0.0);
        tf.scale = Vec3::new(r, h * 0.7, r);
        if k.0 == 2 && vis.get() {
            top = Some(gt.translation() + Vec3::Y * 0.04);
        }
    }
    // Дым — в мир (его видит обычная камера), идёт вверх, растёт и тает.
    if let Some(at) = top {
        *acc += dt * 7.0;
        while *acc >= 1.0 {
            *acc -= 1.0;
            let vel = Vec3::new((rnd() - 0.5) * 0.12, 0.45 + rnd() * 0.25, (rnd() - 0.5) * 0.12);
            commands.spawn((
                Smoke { vel, age: 0.0, size: 0.018 + rnd() * 0.01 },
                Mesh3d(assets.ball.clone()),
                MeshMaterial3d(assets.smoke[0].clone()),
                Transform::from_translation(at).with_scale(Vec3::splat(0.02)),
                NotShadowCaster,
            ));
        }
    }
    for (e, mut s, mut tf, mut mat) in &mut smokes {
        s.age += dt;
        if s.age >= SMOKE_LIFE || crate::water::depth_at(tf.translation) > 0.0 {
            commands.entity(e).despawn();
            continue;
        }
        let k = s.age / SMOKE_LIFE;
        s.vel *= (-0.6 * dt).exp();
        s.vel.x += (t * 1.3 + s.size * 300.0).sin() * 0.05 * dt;
        tf.translation += s.vel * dt;
        tf.scale = Vec3::splat(s.size * (1.0 + k * 4.0));
        let step = ((k * SMOKE_STEPS as f32) as usize).min(SMOKE_STEPS - 1);
        if mat.0 != assets.smoke[step] {
            mat.0 = assets.smoke[step].clone();
        }
    }
}

/// Фонарь во второй руке: та же объёмная модель, что в главной, зеркально слева, качается
/// тем же маятником. Стоит над кулаком второй руки (`OffModel` уже в позе руки).
#[allow(clippy::type_complexity)]
fn off_lamp(
    mut commands: Commands,
    assets: Res<HeldAssets>,
    inv: Res<Inventory>,
    roots: Query<Entity, With<super::offhand::OffRoot>>,
    model: Query<(&Transform, &RenderLayers), (With<super::offhand::OffModel>, Without<OffLamp>)>,
    mut lamp: Query<(&mut Transform, &mut Visibility), With<OffLamp>>,
) {
    let Ok(root) = roots.single() else { return };
    let Ok((mtf, layer)) = model.single() else { return };
    let Ok((mut tf, mut vis)) = lamp.single_mut() else {
        let part = |mesh: &Handle<Mesh>, mat: &Handle<StandardMaterial>| (Mesh3d(mesh.clone()), MeshMaterial3d(mat.clone()), layer.clone(), NotShadowCaster);
        commands.entity(root).with_children(|r| {
            r.spawn((OffLamp, Transform::IDENTITY, Visibility::Hidden)).with_children(|c| {
                c.spawn((LampSwing, Transform::IDENTITY, Visibility::Inherited)).with_children(|s| {
                    // Корпус непрозрачный, как в главной руке: полупрозрачный засвечивался стеклом и пропадал.
                    s.spawn(part(&assets.lamp, &assets.body));
                    s.spawn(part(&assets.lamp_glass, &assets.glass));
                });
            });
        });
        return;
    };
    let on = inv.off_active().map(|s| s.item) == Some(Item::Lamp);
    vis.set_if_neq(if on { Visibility::Inherited } else { Visibility::Hidden });
    // Как в главной руке, только зеркально: выше кулака, чтобы не закрывал хотбар.
    tf.translation = mtf.translation + Vec3::new(-0.03, 0.1, -0.1);
    tf.rotation = Quat::IDENTITY;
    tf.scale = Vec3::splat(0.8);
}

/// Свет фонаря в руке (главная или вторая рука): у той руки, где фонарь.
fn lamp_light(
    mut commands: Commands,
    inv: Res<Inventory>,
    cam: Query<Entity, With<PlayerCamera>>,
    mut light: Query<(&mut LightSource, &mut Transform), With<LampLight>>,
) {
    let main = inv.held() == Some(Item::Lamp);
    let on = main || inv.off_active().map(|s| s.item) == Some(Item::Lamp);
    let power = if on { 1.0 } else { 0.0 };
    match light.single_mut() {
        Ok((mut l, mut tf)) => {
            if l.power != power {
                l.power = power;
            }
            // Впереди и выше руки: сам фонарь не пересвечивается, а дорогу освещает.
            let at = Vec3::new(if main { 0.25 } else { -0.25 }, 0.2, -1.0);
            if tf.translation != at {
                tf.translation = at;
            }
        }
        Err(_) => {
            if let Ok(cam) = cam.single() {
                commands.entity(cam).with_child((LampLight, LightSource::own(LAMP_HELD), Transform::from_xyz(0.3, -0.2, -0.5)));
            }
        }
    }
}

pub struct HeldLightPlugin;

impl Plugin for HeldLightPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Pendulum>().add_systems(Startup, setup).add_systems(PostUpdate, (follow, off_lamp, swing, flame, pollen, lamp_light).chain().before(TransformSystems::Propagate));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pendulum_lags_and_settles() {
        let mut p = Pendulum::default();
        // Разгон вправо — фонарь отклоняется влево (отстаёт).
        for _ in 0..6 {
            p.step(Vec2::new(8.0, 0.0), 1.0 / 60.0);
        }
        assert!(p.angle.x < -0.05, "{:?}", p.angle);
        for _ in 0..600 {
            p.step(Vec2::ZERO, 1.0 / 60.0);
        }
        assert!(p.angle.length() < 0.01 && p.speed.length() < 0.05, "{:?}", p);
    }

    #[test]
    fn models_are_not_empty() {
        let (lamp, glass) = lamp_geo();
        assert!(!lamp.is_empty() && !glass.is_empty() && !torch_geo().is_empty());
    }
}
