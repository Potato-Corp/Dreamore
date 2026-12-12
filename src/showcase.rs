//! Сцена-витрина пиксельного облика (запуск: DREAMORE_SHOWCASE=1).
//!
//! Три площадки рядом с референсами из docs/reference:
//!   (a) x=0    — причал с рядом кристаллов и парящий аметист (01, 02, 05);
//!   (b) x=40   — коридор шахты: плиты стен, крепь, рельсы, голубой кристалл (06, 07);
//!   (c) x=-40  — трава и деревянная рама (03).
//! Этап 2: пиксельные материалы; этап 3: кристаллы (src/crystal.rs); шахта — этап 4.
//!
//! Управление: ПКМ + мышь — обзор, WASD — полёт, Space/Ctrl — вверх/вниз, F1–F7 — отладка,
//! 1–9, 0 — прыгнуть к позе (8 — новые минералы, 9 и 0 — галерея руды).
//! DREAMORE_SHOWCASE_SHOTS=папка — снять все позы (и каждую ещё раз со сдвигом камеры на 5 мм,
//! чтобы сравнить «переливание» пикселей) и закрыться.

use crate::crystal::{CrystalView, Crystals, Env, GEMS};
use crate::pixel::{DebugOverlay, PixelSettings, PixelTarget};
use crate::pixel_material::{Axis, PixelMat, PixelMaterials};
use bevy::core_pipeline::tonemapping::{DebandDither, Tonemapping};
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::light::{DirectionalLightShadowMap, ShadowFilteringMethod};
use bevy::prelude::*;
use bevy::render::view::Msaa;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use std::f32::consts::PI;

const SKY: Color = Color::srgb(0.192, 0.463, 0.918); // #3176ea из 01
const MINE_X: f32 = 40.0;
const GRASS_X: f32 = -40.0;
/// Площадка с новыми минералами и зал-галерея руды (выступы и рудоносные камни всех минералов).
const NEW_X: f32 = 12.0;
const HALL_X: f32 = 80.0;
const HALL_LEN: f32 = 38.0;

/// Поза камеры: имя (для снимка), глаза, точка взгляда, в шахте ли (тёмный ambient).
struct Pose {
    name: &'static str,
    eye: Vec3,
    look: Vec3,
    mine: bool,
}

fn poses() -> [Pose; 10] {
    [
        Pose { name: "01_floating_amethyst", eye: Vec3::new(0.0, 3.35, 4.75), look: Vec3::new(0.0, 3.25, 6.0), mine: false },
        Pose { name: "02_opal_closeup", eye: Vec3::new(1.15, 0.55, 0.05), look: Vec3::new(0.9, 0.24, 0.6), mine: false },
        Pose { name: "03_grass_frame", eye: Vec3::new(GRASS_X, 1.6, -6.5), look: Vec3::new(GRASS_X, 1.3, 0.0), mine: false },
        Pose { name: "04_bismuth", eye: Vec3::new(-0.8, 0.75, -0.1), look: Vec3::new(-0.9, 0.12, 0.6), mine: false },
        Pose { name: "05_crystal_row", eye: Vec3::new(0.0, 0.8, -1.25), look: Vec3::new(0.0, 0.2, 0.1), mine: false },
        Pose { name: "06_mine_corridor", eye: Vec3::new(MINE_X - 0.3, 1.7, 0.5), look: Vec3::new(MINE_X, 1.0, 12.0), mine: true },
        Pose { name: "07_mine_wall_crystal", eye: Vec3::new(MINE_X + 0.2, 1.5, 6.4), look: Vec3::new(MINE_X + 1.5, 1.2, 8.2), mine: true },
        Pose { name: "08_new_minerals", eye: Vec3::new(NEW_X, 1.7, -1.7), look: Vec3::new(NEW_X, 0.0, 0.9), mine: false },
        Pose { name: "09_gallery_outcrops", eye: Vec3::new(HALL_X + 0.2, 1.4, 0.4), look: Vec3::new(HALL_X - 1.4, 1.1, 5.0), mine: true },
        Pose { name: "10_gallery_ores", eye: Vec3::new(HALL_X - 0.2, 1.3, 0.4), look: Vec3::new(HALL_X + 1.4, 0.2, 5.0), mine: true },
    ]
}

#[derive(Component)]
struct FlyCam {
    yaw: f32,
    pitch: f32,
}

/// Ход автоматической съёмки.
#[derive(Resource)]
struct ShotRun {
    dir: String,
    pose: usize,
    /// 0 — ждём и снимаем, 1 — сдвинули камеру, ждём и снимаем второй кадр.
    step: u8,
    wait: u32,
}

pub struct ShowcasePlugin;

impl Plugin for ShowcasePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(ClearColor(SKY))
            .insert_resource(DebugOverlay::always())
            // Маленькая карта теней: края теней ступеньками (реф 04).
            .insert_resource(DirectionalLightShadowMap { size: 1024 })
            .insert_resource(GlobalAmbientLight {
                color: Color::srgb(0.75, 0.85, 1.0),
                brightness: 500.0,
                ..default()
            })
            .add_systems(Startup, (spawn_camera, spawn_light, spawn_pier, spawn_mine, spawn_grass, spawn_halls, spawn_crystals))
            .add_systems(Update, (fly, jump_keys, lamp));
        if let Ok(dir) = std::env::var("DREAMORE_SHOWCASE_SHOTS") {
            let _ = std::fs::create_dir_all(&dir);
            app.insert_resource(ShotRun { dir, pose: 0, step: 0, wait: 240 })
                .add_systems(Update, shots.after(fly));
        }
    }
}

fn spawn_camera(mut commands: Commands, target: Res<PixelTarget>) {
    let p = &poses()[4];
    let (yaw, pitch) = yaw_pitch(p.eye, p.look);
    commands.spawn((
        Camera3d::default(),
        bevy::camera::RenderTarget::Image(target.0.clone().into()),
        Projection::Perspective(PerspectiveProjection { fov: 70f32.to_radians(), ..default() }),
        // Никакого сглаживания: ни MSAA, ни TAA/FXAA/SMAA, ни тонмаппинга, ни bloom.
        Msaa::Off,
        Tonemapping::None,
        DebandDither::Disabled,
        ShadowFilteringMethod::Hardware2x2,
        AmbientLight { color: Color::srgb(0.75, 0.85, 1.0), brightness: 500.0, ..default() },
        Transform::from_translation(p.eye).with_rotation(rot(yaw, pitch)),
        FlyCam { yaw, pitch },
        CrystalView,
        children![(
            // Лампа шахтёра: тёплая, короткая, светит только в шахте (apply_pose).
            HeadLamp,
            PointLight { color: Color::srgb(1.0, 0.94, 0.84), intensity: 0.0, range: 9.0, shadow_maps_enabled: true, ..default() },
            Transform::from_xyz(0.3, 0.2, 0.0),
        )],
    ));
}

#[derive(Component)]
struct HeadLamp;

fn spawn_light(mut commands: Commands) {
    commands.spawn((
        DirectionalLight {
            color: Color::srgb(1.0, 0.96, 0.88),
            illuminance: 9000.0,
            shadow_maps_enabled: true,
            ..default()
        },
        bevy::light::CascadeShadowConfigBuilder {
            num_cascades: 1,
            maximum_distance: 40.0,
            ..default()
        }
        .build(),
        Transform::from_rotation(Quat::from_euler(EulerRot::YXZ, 0.6, -0.9, 0.0)),
    ));
}

fn yaw_pitch(eye: Vec3, look: Vec3) -> (f32, f32) {
    let d = (look - eye).normalize();
    (f32::atan2(-d.x, -d.z), d.y.asin())
}

fn rot(yaw: f32, pitch: f32) -> Quat {
    Quat::from_euler(EulerRot::YXZ, yaw, pitch, 0.0)
}

fn fly(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    settings: Res<PixelSettings>,
    shots: Option<Res<ShotRun>>,
    mut cam: Query<(&mut Transform, &mut FlyCam)>,
) {
    if shots.is_some() {
        return;
    }
    let Ok((mut tf, mut fc)) = cam.single_mut() else {
        return;
    };
    if mouse.pressed(MouseButton::Right) {
        fc.yaw -= motion.delta.x * 0.003;
        fc.pitch = (fc.pitch - motion.delta.y * 0.003).clamp(-1.5, 1.5);
        tf.rotation = rot(fc.yaw, fc.pitch);
    }
    let mut dir = Vec3::ZERO;
    let fwd = tf.forward().as_vec3();
    let right = tf.right().as_vec3();
    for (k, v) in [
        (KeyCode::KeyW, fwd),
        (KeyCode::KeyS, -fwd),
        (KeyCode::KeyD, right),
        (KeyCode::KeyA, -right),
        (KeyCode::Space, Vec3::Y),
        (KeyCode::ControlLeft, -Vec3::Y),
    ] {
        if keys.pressed(k) {
            dir += v;
        }
    }
    tf.translation += dir.normalize_or_zero() * settings.fly_speed * time.delta_secs();
}

/// 1–9, 0: камера в позу.
fn jump_keys(keys: Res<ButtonInput<KeyCode>>, mut cam: Query<(&mut Transform, &mut FlyCam, &mut AmbientLight)>) {
    let digits = [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
        KeyCode::Digit7,
        KeyCode::Digit8,
        KeyCode::Digit9,
        KeyCode::Digit0,
    ];
    for (i, k) in digits.iter().enumerate() {
        if keys.just_pressed(*k)
            && let Ok((mut tf, mut fc, mut amb)) = cam.single_mut()
        {
            apply_pose(&poses()[i], &mut tf, &mut fc, &mut amb);
        }
    }
}

fn apply_pose(p: &Pose, tf: &mut Transform, fc: &mut FlyCam, amb: &mut AmbientLight) {
    let (yaw, pitch) = yaw_pitch(p.eye, p.look);
    *fc = FlyCam { yaw, pitch };
    *tf = Transform::from_translation(p.eye).with_rotation(rot(yaw, pitch));
    // В шахте ambient почти чёрный, чуть синий (промпт §6: 2–4 %).
    amb.brightness = if p.mine { 30.0 } else { 500.0 };
    amb.color = if p.mine { Color::srgb(0.6, 0.7, 1.0) } else { Color::srgb(0.75, 0.85, 1.0) };
}

/// Лампа горит, когда ambient тёмный (позы шахты).
fn lamp(cam: Query<&AmbientLight, With<FlyCam>>, mut lamp: Query<&mut PointLight, With<HeadLamp>>) {
    let (Ok(a), Ok(mut l)) = (cam.single(), lamp.single_mut()) else {
        return;
    };
    let want = if a.brightness < 100.0 { 80_000.0 } else { 0.0 };
    if l.intensity != want {
        l.intensity = want;
    }
}

fn shots(
    mut commands: Commands,
    mut run: ResMut<ShotRun>,
    target: Res<PixelTarget>,
    mut cam: Query<(&mut Transform, &mut FlyCam, &mut AmbientLight)>,
    mut exit: MessageWriter<AppExit>,
) {
    let all = poses();
    let Ok((mut tf, mut fc, mut amb)) = cam.single_mut() else {
        return;
    };
    if run.pose >= all.len() {
        // Последний кадр — всё окно с интерфейсом (проверка растяжения и прохода UI).
        if run.wait == 30 {
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(format!("{}/window.png", run.dir)));
        }
        if run.wait == 0 {
            exit.write(AppExit::Success);
        }
        run.wait = run.wait.saturating_sub(1);
        return;
    }
    let p = &all[run.pose];
    if run.step == 0 && run.wait > 0 {
        apply_pose(p, &mut tf, &mut fc, &mut amb);
    }
    if run.step == 1 && run.wait == 20 {
        // Сдвиг на 5 мм вправо: меньше пикселя картинки на любом расстоянии сцены.
        let nudge = std::env::var("DREAMORE_NUDGE").ok().and_then(|v| v.parse().ok()).unwrap_or(0.005);
        let right = tf.right().as_vec3();
        tf.translation += right * nudge;
    }
    if run.wait > 0 {
        run.wait -= 1;
        return;
    }
    let name = if run.step == 0 { p.name.to_string() } else { format!("{}_nudge", p.name) };
    commands
        .spawn(Screenshot::image(target.0.clone()))
        .observe(save_to_disk(format!("{}/{name}.png", run.dir)));
    if run.step == 0 {
        // Сдвиг камеры — в следующем кадре: снимок рисуется по позе конца этого кадра.
        run.step = 1;
        run.wait = 20;
    } else {
        run.step = 0;
        run.pose += 1;
        run.wait = if run.pose >= all.len() { 40 } else { 30 };
    }
}

/// Выдача пиксельных материалов при сборке сцены.
struct Pm<'a> {
    pm: &'a mut PixelMaterials,
    assets: &'a mut Assets<PixelMat>,
    s: &'a PixelSettings,
}

impl Pm<'_> {
    fn get(&mut self, name: &str, axis: Axis) -> Handle<PixelMat> {
        self.pm.get(self.assets, self.s, name, axis)
    }
}

/// Низкополигональный «камень» с плоскими гранями.
fn flat_ico(r: f32, subdiv: u32) -> Mesh {
    let mut m = Sphere::new(r).mesh().ico(subdiv).unwrap_or_else(|_| Sphere::new(r).mesh().build());
    m.duplicate_vertices();
    m.compute_flat_normals();
    m
}

// ---------- модели витрины ----------

/// Маленький детерминированный генератор случайных чисел (xorshift).
struct Rng(u32);

impl Rng {
    fn f(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / (1u32 << 24) as f32
    }
    fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.f()
    }
}

fn spawn_pier(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut pm: ResMut<PixelMaterials>, mut pa: ResMut<Assets<PixelMat>>, settings: Res<PixelSettings>,
) {
    let mut px = Pm { pm: &mut pm, assets: &mut pa, s: &settings };
    let water = px.get("water", Axis::X);
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(80.0, 80.0))),
        MeshMaterial3d(water),
        Transform::from_xyz(0.0, -0.6, 10.0),
    ));
    // Доски причала вдоль x.
    let plank_wood = px.get("wood_pier", Axis::X);
    let post_wood = px.get("wood_pier", Axis::Y);
    let plank = meshes.add(Cuboid::new(7.0, 0.1, 0.34));
    for i in 0..10 {
        let z = -2.5 + i as f32 * 0.36;
        commands.spawn((
            Mesh3d(plank.clone()),
            MeshMaterial3d(plank_wood.clone()),
            Transform::from_xyz(0.0, -0.05, z),
        ));
    }
    let post = meshes.add(Cylinder::new(0.15, 1.2).mesh().resolution(8));
    for x in [-3.3, 3.3] {
        for z in [-2.5, 0.8] {
            commands.spawn((Mesh3d(post.clone()), MeshMaterial3d(post_wood.clone()), Transform::from_xyz(x, -0.5, z)));
        }
    }
    // Парящий аметист на тёмной глыбе (реф 01).
    let rock = px.get("rock_light", Axis::X);
    let chunk = meshes.add(flat_ico(0.45, 0));
    commands.spawn((Mesh3d(chunk), MeshMaterial3d(rock), Transform::from_xyz(0.0, 2.75, 6.0).with_scale(Vec3::new(1.1, 0.55, 1.0))));
    // Облака из угловатых комков (реф 01) — за аметистом.
    let cloud = px.get("cloud", Axis::X);
    let blob = meshes.add(flat_ico(1.0, 1));
    let mut rng = Rng(77);
    for k in 0..9 {
        let p = Vec3::new(-6.0 + k as f32 * 1.4 + rng.range(-0.4, 0.4), 4.5 + rng.range(-0.6, 0.8), 18.0 + rng.range(-1.0, 1.0));
        commands.spawn((
            Mesh3d(blob.clone()),
            MeshMaterial3d(cloud.clone()),
            Transform::from_translation(p).with_scale(Vec3::new(1.3, 0.8, 0.8) * rng.range(0.7, 1.3)),
            bevy::light::NotShadowCaster,
        ));
    }
}

fn spawn_mine(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut pm: ResMut<PixelMaterials>, mut pa: ResMut<Assets<PixelMat>>, settings: Res<PixelSettings>,
) {
    let mut px = Pm { pm: &mut pm, assets: &mut pa, s: &settings };
    // Задник за плитами — тёмный камень, а не чёрный: щелей между плитами не видно.
    let back = px.get("rock_back", Axis::X);
    let stone = px.get("rock_mine", Axis::X);
    let len = 24.0;
    let zc = len / 2.0;
    // Чёрная оболочка: не пускает солнце и даёт чёрные щели между плитами.
    for (size, pos) in [
        (Vec3::new(5.0, 0.4, len), Vec3::new(0.0, -0.2, zc)),
        (Vec3::new(5.0, 0.4, len), Vec3::new(0.0, 3.4, zc)),
        (Vec3::new(0.4, 3.8, len), Vec3::new(-2.3, 1.5, zc)),
        (Vec3::new(0.4, 3.8, len), Vec3::new(2.3, 1.5, zc)),
        (Vec3::new(5.0, 3.8, 0.4), Vec3::new(0.0, 1.5, len)),
    ] {
        commands.spawn((Mesh3d(meshes.add(Cuboid::from_size(size))), MeshMaterial3d(back.clone()), Transform::from_translation(pos + Vec3::X * MINE_X)));
    }
    // Плиты стен, свода и пола: случайные плоские бруски (настоящие сколы — этап 4).
    let mut rng = Rng(4242);
    let slab = meshes.add(Cuboid::new(1.0, 1.0, 0.25));
    let mut z = 0.0;
    while z < len {
        for side in [-1.0f32, 1.0] {
            for y in [0.4, 1.3, 2.2] {
                let s = rng.range(0.6, 1.3);
                commands.spawn((
                    Mesh3d(slab.clone()),
                    MeshMaterial3d(stone.clone()),
                    Transform::from_xyz(MINE_X + side * 1.95, y + rng.range(-0.15, 0.15), z + rng.range(-0.2, 0.2))
                        .with_rotation(Quat::from_euler(EulerRot::YXZ, PI / 2.0 + rng.range(-0.4, 0.4), rng.range(-0.5, 0.5), rng.range(-0.6, 0.6)))
                        .with_scale(Vec3::new(s, s * rng.range(0.6, 1.0), 1.0)),
                ));
            }
        }
        for x in [-1.2, 0.0, 1.2] {
            let s = rng.range(0.7, 1.3);
            commands.spawn((
                Mesh3d(slab.clone()),
                MeshMaterial3d(stone.clone()),
                Transform::from_xyz(MINE_X + x, 3.0, z)
                    .with_rotation(Quat::from_euler(EulerRot::XYZ, PI / 2.0 + rng.range(-0.3, 0.3), rng.range(-0.3, 0.3), rng.range(0.0, PI)))
                    .with_scale(Vec3::splat(s)),
            ));
        }
        z += 1.0;
    }
    let floor = px.get("floor_mine", Axis::X);
    commands.spawn((Mesh3d(meshes.add(Cuboid::new(3.8, 0.05, len))), MeshMaterial3d(floor), Transform::from_xyz(MINE_X, 0.0, zc)));
    // Крепь каждые 3 м.
    let timber = px.get("timber_mine", Axis::Y);
    let timber_x = px.get("timber_mine", Axis::X);
    let post = meshes.add(Cuboid::new(0.3, 2.8, 0.3));
    let beam = meshes.add(Cuboid::new(3.4, 0.3, 0.3));
    let mut z = 3.0;
    while z < len - 1.0 {
        for x in [-1.5, 1.5] {
            commands.spawn((
                Mesh3d(post.clone()),
                MeshMaterial3d(timber.clone()),
                Transform::from_xyz(MINE_X + x, 1.4, z).with_rotation(Quat::from_rotation_z(rng.range(-0.04, 0.04))),
            ));
        }
        commands.spawn((Mesh3d(beam.clone()), MeshMaterial3d(timber_x.clone()), Transform::from_xyz(MINE_X, 2.85, z)));
        z += 3.0;
    }
    // Рельсы и шпалы.
    let rail = px.get("rail", Axis::Z);
    let sleeper = timber_x.clone();
    for x in [-0.45, 0.45] {
        commands.spawn((Mesh3d(meshes.add(Cuboid::new(0.08, 0.1, len))), MeshMaterial3d(rail.clone()), Transform::from_xyz(MINE_X + x, 0.13, zc)));
    }
    let sl = meshes.add(Cuboid::new(1.4, 0.07, 0.24));
    let mut z = 0.4;
    while z < len {
        commands.spawn((Mesh3d(sl.clone()), MeshMaterial3d(sleeper.clone()), Transform::from_xyz(MINE_X, 0.05, z)));
        z += 0.8;
    }
    // Рудный выступ: каменный бугор торчит из стены, из него — кристаллы (идея пользователя:
    // ломаешь выступ — выпадает только кристалл). Материал кристаллов временный, новый — этап 3.
    outcrop(&mut commands, &mut meshes, &stone, OUTCROP);
    // Факелы на столбах крепи, через раз по сторонам.
    let flame_outer = mats.add(StandardMaterial { base_color: Srgba::hex("#ff9a2e").unwrap_or(Srgba::RED).into(), unlit: true, ..default() });
    let flame_inner = mats.add(StandardMaterial { base_color: Srgba::hex("#ffe27a").unwrap_or(Srgba::WHITE).into(), unlit: true, ..default() });
    let stick = meshes.add(Cuboid::new(0.06, 0.38, 0.06));
    let outer = meshes.add(Cuboid::new(0.12, 0.17, 0.12));
    let inner = meshes.add(Cuboid::new(0.06, 0.1, 0.06));
    for (i, z) in [3.0f32, 9.0, 18.0].iter().enumerate() {
        let side = if i % 2 == 0 { -1.0 } else { 1.0 };
        let at = Vec3::new(MINE_X + side * 1.28, 1.85, *z);
        commands.spawn((
            Transform::from_translation(at).with_rotation(Quat::from_rotation_z(side * 0.35)),
            Visibility::default(),
            children![
                (Mesh3d(stick.clone()), MeshMaterial3d(timber.clone()), Transform::default()),
                (Mesh3d(outer.clone()), MeshMaterial3d(flame_outer.clone()), Transform::from_xyz(0.0, 0.26, 0.0), bevy::light::NotShadowCaster),
                (Mesh3d(inner.clone()), MeshMaterial3d(flame_inner.clone()), Transform::from_xyz(0.0, 0.25, 0.0), bevy::light::NotShadowCaster),
            ],
        ));
        commands.spawn((
            PointLight { color: Color::srgb(1.0, 0.62, 0.28), intensity: 40_000.0, range: 9.0, shadow_maps_enabled: false, ..default() },
            Transform::from_translation(at + Vec3::new(-side * 0.25, 0.4, 0.0)),
        ));
    }
}

/// Рудный выступ у правой стены шахты: место и направление наружу из стены.
const OUTCROP: (Vec3, Vec3) = (Vec3::new(MINE_X + 1.72, 1.15, 8.2), Vec3::NEG_X);

/// Рудный выступ: плоскогранный каменный бугор у стены. Кристаллы на нём ставит `spawn_crystals`
/// (ломаешь выступ — выпадает только кристалл, этап 4).
fn outcrop(commands: &mut Commands, meshes: &mut Assets<Mesh>, stone: &Handle<PixelMat>, (at, _out): (Vec3, Vec3)) {
    commands.spawn((
        Mesh3d(meshes.add(flat_ico(0.45, 1))),
        MeshMaterial3d(stone.clone()),
        Transform::from_translation(at)
            .with_rotation(Quat::from_euler(EulerRot::YXZ, 0.4, 0.3, 0.2))
            .with_scale(Vec3::new(0.75, 0.7, 1.0)),
    ));
}

/// Площадка для новых минералов и закрытый тёмный зал-галерея руды.
fn spawn_halls(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut pm: ResMut<PixelMaterials>, mut pa: ResMut<Assets<PixelMat>>, settings: Res<PixelSettings>,
) {
    let mut px = Pm { pm: &mut pm, assets: &mut pa, s: &settings };
    let wood = px.get("wood_pier", Axis::X);
    commands.spawn((Mesh3d(meshes.add(Cuboid::new(7.6, 0.1, 4.2))), MeshMaterial3d(wood), Transform::from_xyz(NEW_X, -0.05, 0.8)));
    // Зал: пол, свод, стены из тёмного камня; солнце внутрь не попадает.
    let back = px.get("rock_back", Axis::X);
    let floor = px.get("floor_mine", Axis::X);
    let len = HALL_LEN;
    for (size, pos, m) in [
        (Vec3::new(4.4, 0.4, len), Vec3::new(0.0, -0.2, len / 2.0), &floor),
        (Vec3::new(4.4, 0.4, len), Vec3::new(0.0, 3.6, len / 2.0), &back),
        (Vec3::new(0.4, 4.0, len), Vec3::new(-2.0, 1.7, len / 2.0), &back),
        (Vec3::new(0.4, 4.0, len), Vec3::new(2.0, 1.7, len / 2.0), &back),
        (Vec3::new(4.4, 4.0, 0.4), Vec3::new(0.0, 1.7, -0.3), &back),
        (Vec3::new(4.4, 4.0, 0.4), Vec3::new(0.0, 1.7, len + 0.2), &back),
    ] {
        commands.spawn((Mesh3d(meshes.add(Cuboid::from_size(size))), MeshMaterial3d(m.clone()), Transform::from_translation(pos + Vec3::X * HALL_X)));
    }
    let mut z = 2.0;
    while z < len {
        commands.spawn((
            PointLight { color: Color::srgb(1.0, 0.8, 0.6), intensity: 30_000.0, range: 7.0, shadow_maps_enabled: false, ..default() },
            Transform::from_xyz(HALL_X, 3.0, z),
        ));
        z += 4.0;
    }
}

/// Кристаллы витрины (этап 3): ряд как в реф 05, жеода аметиста (01), опал (02), висмут (04),
/// лабрадорит в рудном выступе шахты (07), новые минералы на площадке (08), галерея руды (9, 0).
fn spawn_crystals(mut cr: Crystals) {
    let row = ["aquamarine", "topaz", "peridot", "rose", "ametrine"];
    for (i, kind) in row.iter().enumerate() {
        // Камера смотрит вдоль +z, поэтому +x — слева: голубой слева, как в реф 05.
        let x = 1.2 - i as f32 * 0.6;
        cr.spawn(kind, i as u32 + 1, Transform::from_xyz(x, 0.0, 0.0), Env::Outdoor, true);
    }
    // Второй ряд: висмут, лабрадорит-самородок, опал.
    cr.spawn("bismuth", 11, Transform::from_xyz(-0.9, 0.0, 0.6), Env::Outdoor, false);
    cr.spawn("labradorite_nugget", 13, Transform::from_xyz(0.0, 0.0, 0.6), Env::Outdoor, true);
    cr.spawn("opal", 12, Transform::from_xyz(0.9, 0.0, 0.6).with_rotation(Quat::from_rotation_y(-0.5)), Env::Outdoor, true);
    // Жеода аметиста на парящей глыбе, срезом к камере.
    cr.spawn(
        "amethyst",
        9,
        Transform::from_xyz(0.0, 3.0, 6.0).with_rotation(Quat::from_rotation_x(-0.8)).with_scale(Vec3::splat(1.6)),
        Env::Outdoor,
        true,
    );
    // Шахта: лабрадорит торчит из выступа (пользователю нравится — не менять).
    let (at, out) = OUTCROP;
    for (k, (dir, shift, scale)) in [
        (out + Vec3::Y * 0.35, Vec3::ZERO, 2.0),
        (out + Vec3::new(0.0, 0.9, -0.6), Vec3::new(0.0, 0.1, -0.2), 1.3),
        (out + Vec3::new(0.0, -0.3, 0.7), Vec3::new(0.0, -0.12, 0.22), 1.1),
    ]
    .into_iter()
    .enumerate()
    {
        let dir = dir.normalize();
        let place = Transform::from_translation(at + shift + dir * 0.22)
            .with_rotation(Quat::from_rotation_arc(Vec3::Y, dir))
            .with_scale(Vec3::splat(scale));
        cr.spawn("labradorite", 31 + k as u32, place, Env::Mine, false);
    }
    // Новые минералы: ряды по 8 на площадке.
    for (i, kind) in GEMS[9..].iter().enumerate() {
        let (col, rowz) = (i % 8, (i / 8) as f32 * 0.8);
        let x = NEW_X + 2.45 - col as f32 * 0.7;
        cr.spawn(kind, 100 + i as u32, Transform::from_xyz(x, 0.0, rowz), Env::Outdoor, true);
    }
    // Галерея: у каждого минерала 3 выступа на левой стене (бугор, полочка, жила) и
    // 3 рудоносных камня у правой (крапинки, гнёзда, жила).
    for (i, kind) in GEMS.iter().enumerate() {
        let z = 1.5 + i as f32 * 1.2;
        for v in 0..3u32 {
            let seed = 500 + i as u32 * 10 + v;
            cr.outcrop(kind, v, seed, Vec3::new(HALL_X - 1.8, 0.45 + v as f32 * 0.75, z), Vec3::X);
            let place = Transform::from_xyz(HALL_X + 1.45, 0.0, z + (v as f32 - 1.0) * 0.36)
                .with_rotation(Quat::from_rotation_y(seed as f32))
                .with_scale(Vec3::splat(0.7));
            cr.ore_stone(kind, v, seed, place);
        }
    }
}

fn spawn_grass(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut pm: ResMut<PixelMaterials>, mut pa: ResMut<Assets<PixelMat>>, settings: Res<PixelSettings>,
) {
    let mut px = Pm { pm: &mut pm, assets: &mut pa, s: &settings };
    let grass = px.get("grass", Axis::X);
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(30.0, 30.0))),
        MeshMaterial3d(grass),
        Transform::from_xyz(GRASS_X, 0.0, 2.0),
    ));
    // Рама входа: два столба и перекладина (реф 03).
    let wood = px.get("wood_frame", Axis::Y);
    let wood_x = px.get("wood_frame", Axis::X);
    let post = meshes.add(Cuboid::new(0.3, 2.6, 0.3));
    for x in [-1.3, 1.3] {
        commands.spawn((Mesh3d(post.clone()), MeshMaterial3d(wood.clone()), Transform::from_xyz(GRASS_X + x, 1.3, 0.0)));
    }
    commands.spawn((Mesh3d(meshes.add(Cuboid::new(3.2, 0.3, 0.35))), MeshMaterial3d(wood_x), Transform::from_xyz(GRASS_X, 2.7, 0.0)));
    commands.spawn((
        Mesh3d(meshes.add(Cuboid::new(0.2, 2.0, 0.2))),
        MeshMaterial3d(wood.clone()),
        Transform::from_xyz(GRASS_X - 0.6, 1.8, 0.0).with_rotation(Quat::from_rotation_z(0.9)),
    ));
    // Пальмы-заглушки за рамой.
    let trunk = wood.clone();
    let leaf = px.get("palm_leaf", Axis::X);
    for (i, x) in [-5.0f32, 4.0, 7.5].iter().enumerate() {
        let base = Vec3::new(GRASS_X + x, 0.0, 6.0 + i as f32 * 2.0);
        commands.spawn((Mesh3d(meshes.add(Cylinder::new(0.18, 5.0).mesh().resolution(6))), MeshMaterial3d(trunk.clone()), Transform::from_translation(base + Vec3::Y * 2.5)));
        for k in 0..6 {
            let a = k as f32 / 6.0 * 2.0 * PI;
            commands.spawn((
                Mesh3d(meshes.add(Cuboid::new(2.2, 0.05, 0.5))),
                MeshMaterial3d(leaf.clone()),
                Transform::from_translation(base + Vec3::Y * 5.0 + Vec3::new(a.cos(), 0.0, a.sin()) * 1.0)
                    .with_rotation(Quat::from_rotation_y(-a) * Quat::from_rotation_z(-0.35)),
            ));
        }
    }
}
