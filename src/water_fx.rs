//! Эффекты воды вокруг игрока:
//! пузыри под водой (облачко при нырке, потом выдохи порциями, на поверхности лопаются кругами),
//! водяная плёнка стекает по экрану после выныривания, вспышка при нырке, затемнение краёв под водой, брызги из-под ног на мелководье,
//! капли с тела после выхода из воды и плеск при резком выныривании.
//! Большой всплеск при прыжке в воду — в splash.rs.

use crate::player::{Player, PlayerCamera};
use crate::sky::SkyState;
use crate::water::{Underwater, WATER_LAYER, WATER_Y, WaterRipples};
use crate::world::terrain;
use bevy::camera::visibility::RenderLayers;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy::ui::UiSystems;

/// Длина шага по мелководью, после которого из-под ног летят брызги.
const STEP_LEN: f32 = 1.1;
const DRIP_GRAVITY: f32 = 18.0;
/// Сколько секунд с тела капает после выхода из воды.
const DRIP_SECS: f32 = 1.6;
/// Сколько длится вспышка при нырке и выныривании.
const FLASH_SECS: f32 = 0.35;

/// Пузырь: всплывает, виляя, и лопается у поверхности.
/// Живёт в 3D (`pos`), а рисуется поверх экрана в полном разрешении,
/// чтобы быть круглым и мультяшным, а не пикселем пиксельного рендера.
#[derive(Component)]
struct Bubble {
    pos: Vec3,
    velocity: Vec3,
    /// Радиус в метрах.
    radius: f32,
    seed: f32,
    age: f32,
    /// Сколько секунд уже лопается (None — ещё цел).
    pop: Option<f32>,
}

/// Сколько длится «пуф» лопнувшего пузыря.
const POP_SECS: f32 = 0.18;

/// Капля-кубик в воздухе: падает и исчезает в воде, на земле или по времени.
#[derive(Component)]
struct Drip {
    velocity: Vec3,
    life: f32,
}


/// Вспышка при нырке: экран на миг светлеет бирюзой.
#[derive(Component)]
struct ScreenFlash {
    age: f32,
}

/// Затемнение по краям экрана под водой.
#[derive(Component)]
struct UnderVignette;

#[derive(Resource)]
struct FxAssets {
    cube: Handle<Mesh>,
    bubble: Handle<Image>,
    pop: Handle<Image>,
    water: Handle<StandardMaterial>,
}

/// Что было в прошлом кадре, чтобы ловить моменты нырка, выныривания и выхода из воды.
#[derive(Default)]
struct FxState {
    was_under: bool,
    feet_wet: bool,
    breath_timer: f32,
    drip_left: f32,
    drip_timer: f32,
    walked: f32,
    light: f32,
    rng: u32,
}

impl FxState {
    fn rand(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        (self.rng >> 8) as f32 / (1u32 << 24) as f32
    }
    fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.rand()
    }
}

pub struct WaterFxPlugin;

impl Plugin for WaterFxPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup)
            .add_systems(
                Update,
                (detect, move_bubbles, move_drips, move_screen_drops),
            )
            .add_systems(
                PostUpdate,
                draw_bubbles
                    .after(TransformSystems::Propagate)
                    .before(UiSystems::Layout),
            );
    }
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    commands.insert_resource(FxAssets {
        cube: meshes.add(Cuboid::from_length(1.0)),
        bubble: images.add(bubble_image(false)),
        pop: images.add(bubble_image(true)),
        water: materials.add(StandardMaterial {
            base_color: Color::srgb(0.70, 0.90, 1.0),
            unlit: true,
            ..default()
        }),
    });
    commands.spawn((
        UnderVignette,
        ImageNode::new(images.add(vignette_image())),
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            ..default()
        },
        Visibility::Hidden,
        GlobalZIndex(3),
    ));
}

fn pixel_image(w: u32, h: u32, data: Vec<u8>) -> Image {
    let mut image = Image::new(
        bevy::render::render_resource::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        bevy::render::render_resource::TextureDimension::D2,
        data,
        bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
        bevy::asset::RenderAssetUsages::default(),
    );
    image.sampler = bevy::image::ImageSampler::nearest();
    image
}


/// Затемнение краёв 128x72: к углам темнее, ступеньками (по-пиксельному).
fn vignette_image() -> Image {
    let (w, h) = (128u32, 72u32);
    let mut data = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let u = (x as f32 + 0.5) / w as f32 * 2.0 - 1.0;
            let v = (y as f32 + 0.5) / h as f32 * 2.0 - 1.0;
            let r = (u * u + v * v).sqrt();
            let k = ((r - 0.6) / 0.8).clamp(0.0, 1.0);
            let a = ((k * 4.0).floor() / 4.0 * 190.0) as u8;
            data.extend_from_slice(&[2, 18, 36, a]);
        }
    }
    pixel_image(w, h, data)
}

#[allow(clippy::too_many_arguments)]
fn detect(
    mut commands: Commands,
    time: Res<Time>,
    sky: Res<SkyState>,
    assets: Res<FxAssets>,
    underwater: Res<Underwater>,
    mut ripples: ResMut<WaterRipples>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    player: Query<(&Player, &Transform)>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    (screen, pending): (Res<crate::menu::Screen>, Res<crate::save::PendingLoad>),
    mut st: Local<FxState>,
    mut last_feet: Local<Option<Vec3>>,
) {
    let (Ok((p, tf)), Ok(cam)) = (player.single(), camera.single()) else {
        return;
    };
    // В меню камера стоит в море, а вход в мир и выход в меню переносят игрока скачком: это не
    // нырок и не выход из воды. Состояние молча принимаем как есть — без пузырей, вспышек и
    // капель с тела (они и были «белыми хлопьями» под игроком после входа в мир).
    let jumped = last_feet.replace(tf.translation).is_some_and(|l| l.distance(tf.translation) > 4.0);
    if *screen != crate::menu::Screen::Playing || pending.0.is_some() || jumped {
        st.was_under = underwater.active();
        st.feet_wet = crate::water::depth_at(tf.translation) > 0.02;
        st.drip_left = 0.0;
        st.walked = 0.0;
        return;
    }
    if st.rng == 0 {
        st.rng = 0x9E37_79B9;
    }
    let dt = time.delta_secs();
    // Ночью капли и пузыри не светятся белым.
    let light = 0.25 + 0.75 * sky.day;
    // Материалы обновляются, только когда свет заметно изменился.
    if (light - st.light).abs() > 0.01 {
        st.light = light;
        if let Some(mut m) = materials.get_mut(&assets.water) {
            m.base_color = Color::srgb(0.70 * light, 0.90 * light, light);
        }
    }

    let feet = tf.translation;
    let eye = cam.translation();
    let mouth = eye + cam.forward() * 0.7 - Vec3::Y * 0.25;
    let under = underwater.active();
    let depth = crate::water::depth_at(feet);

    // Нырок: облако пузырей вокруг головы и тела.
    if under && !st.was_under {
        for _ in 0..16 {
            let off = Vec3::new(
                st.range(-0.5, 0.5),
                st.range(-1.2, 0.2),
                st.range(-0.5, 0.5),
            );
            spawn_bubble(&mut commands, &assets, &mut st, mouth + off);
        }
        st.breath_timer = 1.2;
    }
    // Под водой: выдохи порциями по 2-5 пузырей.
    if under {
        st.breath_timer -= dt;
        if st.breath_timer <= 0.0 {
            st.breath_timer = st.range(1.6, 3.2);
            let n = st.range(2.0, 6.0) as usize;
            for k in 0..n {
                let off = Vec3::new(
                    st.range(-0.05, 0.05),
                    -(k as f32) * 0.09,
                    st.range(-0.05, 0.05),
                );
                spawn_bubble(&mut commands, &assets, &mut st, mouth + off);
            }
        }
    }
    // Нырок: короткая бирюзовая вспышка.
    if under && !st.was_under {
        commands.spawn((
            ScreenFlash { age: 0.0 },
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
            BackgroundColor(Color::srgba(0.75, 0.97, 1.0, 0.35)),
            GlobalZIndex(4),
        ));
    }
    // Выныривание: просто короткая светлая вспышка (волнистая плёнка не понравилась).
    if !under && st.was_under {
        commands.spawn((
            ScreenFlash { age: 0.0 },
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
            BackgroundColor(Color::srgba(0.92, 0.99, 1.0, 0.35)),
            GlobalZIndex(4),
        ));
        if p.velocity.y > 2.0 {
            let at = Vec3::new(eye.x, WATER_Y, eye.z);
            for _ in 0..10 {
                let a = st.range(0.0, std::f32::consts::TAU);
                let v = Vec3::new(
                    a.cos() * st.range(0.8, 1.8),
                    st.range(2.0, 3.5),
                    a.sin() * st.range(0.8, 1.8),
                );
                spawn_drip(&mut commands, &assets, &mut st, at, v);
            }
            ripples.add(at.xz(), 0.9);
        }
    }
    st.was_under = under;

    // Ноги в воде; вышел на сушу — с тела ещё капает.
    let wet = depth > 0.02;
    if st.feet_wet && !wet {
        st.drip_left = DRIP_SECS;
    }
    if wet && depth > 0.6 {
        st.drip_left = 0.0;
    }
    st.feet_wet = wet;
    if st.drip_left > 0.0 {
        st.drip_left -= dt;
        st.drip_timer -= dt;
        if st.drip_timer <= 0.0 {
            // Чем дольше на суше, тем реже капли.
            st.drip_timer = 0.05 + 0.2 * (1.0 - st.drip_left / DRIP_SECS);
            let a = st.range(0.0, std::f32::consts::TAU);
            let at = feet + Vec3::new(a.cos() * 0.32, st.range(0.3, 1.5), a.sin() * 0.32);
            spawn_drip(
                &mut commands,
                &assets,
                &mut st,
                at,
                Vec3::new(0.0, -0.5, 0.0),
            );
        }
    }

    // Мелководье: каждый шаг выбивает брызги вперёд-вверх.
    let speed = p.velocity.xz().length();
    if wet && !p.swimming && depth < 1.1 && p.on_ground && speed > 1.5 {
        st.walked += speed * dt;
        if st.walked > STEP_LEN {
            st.walked = 0.0;
            let dir = p.velocity.xz().normalize_or_zero();
            let at = Vec3::new(feet.x + dir.x * 0.4, WATER_Y, feet.z + dir.y * 0.4);
            let n = if speed > 7.0 { 8 } else { 5 };
            for _ in 0..n {
                let side = Vec2::new(-dir.y, dir.x) * st.range(-1.0, 1.0);
                let push = dir * st.range(0.8, 2.2) + side;
                let v = Vec3::new(push.x, st.range(1.8, 3.2) * (speed / 5.0).min(1.5), push.y);
                spawn_drip(&mut commands, &assets, &mut st, at, v);
            }
        }
    } else {
        st.walked = 0.0;
    }
}

fn spawn_bubble(commands: &mut Commands, assets: &FxAssets, st: &mut FxState, at: Vec3) {
    // Мелких больше, крупные изредка.
    let r = st.rand();
    let radius = 0.012 + 0.04 * r * r;
    commands.spawn((
        Bubble {
            pos: at,
            velocity: Vec3::new(st.range(-0.2, 0.2), st.range(0.2, 0.6), st.range(-0.2, 0.2)),
            radius,
            seed: st.range(0.0, 100.0),
            age: 0.0,
            pop: None,
        },
        Node {
            position_type: PositionType::Absolute,
            ..default()
        },
        ImageNode::new(assets.bubble.clone()),
        UiTransform::default(),
        Visibility::Hidden,
        GlobalZIndex(3),
    ));
}

/// Картинка пузыря 64x64 с плавными краями: тёмно-голубой контур, белый ободок,
/// почти прозрачная середина, большой блик слева сверху, точка-блик и отсвет снизу справа.
/// `ring` — кольцо для «пуфа», когда пузырь лопается.
fn bubble_image(ring: bool) -> Image {
    const S: usize = 64;
    let mut data = vec![0u8; S * S * 4];
    let c = S as f32 / 2.0;
    let rad = c - 1.5;
    // Мягкая ступенька: 1 внутри [a, b], плавно гаснет за 1 пиксель.
    let band =
        |v: f32, a: f32, b: f32| ((v - a + 1.0).clamp(0.0, 1.0)) * ((b - v + 1.0).clamp(0.0, 1.0));
    for y in 0..S {
        for x in 0..S {
            let (px, py) = (x as f32 + 0.5 - c, y as f32 + 0.5 - c);
            let d = (px * px + py * py).sqrt();
            // Слои снизу вверх: (цвет, прозрачность).
            let mut col = [0.0f32; 3];
            let mut a = 0.0f32;
            let mut over = |cc: [f32; 3], ca: f32| {
                let na = ca + a * (1.0 - ca);
                if na > 0.0 {
                    for i in 0..3 {
                        col[i] = (cc[i] * ca + col[i] * a * (1.0 - ca)) / na;
                    }
                }
                a = na;
            };
            if ring {
                let w = band(d, rad - 4.0, rad);
                over([0.85, 0.98, 1.0], w * 0.9);
            } else {
                let t = (d / rad).clamp(0.0, 1.0);
                // Середина: лёгкий голубой, к краю гуще.
                over(
                    [0.55, 0.88, 1.0],
                    band(d, 0.0, rad) * (0.10 + 0.35 * t.powi(3)),
                );
                // Белый ободок и тёмно-голубой контур снаружи.
                over([0.92, 1.0, 1.0], band(d, rad - 5.0, rad - 2.0) * 0.85);
                over([0.20, 0.55, 0.85], band(d, rad - 2.0, rad) * 0.95);
                // Отсвет-полумесяц снизу справа.
                let ang = py.atan2(px);
                let side = ((ang - 0.8).cos()).max(0.0).powi(3);
                over(
                    [0.80, 1.0, 1.0],
                    band(d, rad - 11.0, rad - 7.0) * side * 0.55,
                );
                // Большой блик: наклонный овал слева сверху.
                let (hx, hy) = (px + rad * 0.38, py + rad * 0.38);
                let (u, v) = (
                    (hx - hy) * std::f32::consts::FRAC_1_SQRT_2,
                    (hx + hy) * std::f32::consts::FRAC_1_SQRT_2,
                );
                let e = (u / (rad * 0.30)).powi(2) + (v / (rad * 0.15)).powi(2);
                over([1.0, 1.0, 1.0], ((1.0 - e) * 6.0).clamp(0.0, 1.0));
                // Маленькая точка-блик рядом.
                let (dx, dy) = (px + rad * 0.02, py + rad * 0.62);
                let dd = (dx * dx + dy * dy).sqrt();
                over([1.0, 1.0, 1.0], (rad * 0.08 - dd + 0.5).clamp(0.0, 1.0));
            }
            let i = (y * S + x) * 4;
            for k in 0..3 {
                data[i + k] = (col[k].clamp(0.0, 1.0) * 255.0) as u8;
            }
            data[i + 3] = (a.clamp(0.0, 1.0) * 255.0) as u8;
        }
    }
    let mut image = Image::new(
        bevy::render::render_resource::Extent3d {
            width: S as u32,
            height: S as u32,
            depth_or_array_layers: 1,
        },
        bevy::render::render_resource::TextureDimension::D2,
        data,
        bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
        bevy::asset::RenderAssetUsages::default(),
    );
    image.sampler = bevy::image::ImageSampler::linear();
    image
}

fn spawn_drip(
    commands: &mut Commands,
    assets: &FxAssets,
    st: &mut FxState,
    at: Vec3,
    velocity: Vec3,
) {
    let size = st.range(0.05, 0.09);
    commands.spawn((
        Drip {
            velocity,
            life: 2.0,
        },
        Mesh3d(assets.cube.clone()),
        MeshMaterial3d(assets.water.clone()),
        Transform::from_translation(at).with_scale(Vec3::splat(size)),
        NotShadowCaster,
        RenderLayers::layer(WATER_LAYER),
    ));
}

fn move_bubbles(
    mut commands: Commands,
    time: Res<Time>,
    mut ripples: ResMut<WaterRipples>,
    mut bubbles: Query<(Entity, &mut Bubble)>,
) {
    let dt = time.delta_secs();
    for (e, mut b) in &mut bubbles {
        b.age += dt;
        if let Some(t) = b.pop.as_mut() {
            *t += dt;
            if *t >= POP_SECS {
                commands.entity(e).despawn();
            }
            continue;
        }
        // Разгоняются вверх (крупные быстрее) и виляют.
        let top = 0.9 + b.radius * 18.0;
        b.velocity.y = (b.velocity.y + 3.0 * dt).min(top);
        b.velocity.x *= 1.0 - 2.0 * dt;
        b.velocity.z *= 1.0 - 2.0 * dt;
        let wobble = Vec3::new(
            (b.age * 7.0 + b.seed).sin(),
            0.0,
            (b.age * 6.0 + b.seed * 1.7).cos(),
        ) * 0.25;
        let step = (b.velocity + wobble) * dt;
        b.pos += step;
        if b.pos.y > WATER_Y - 0.05 || b.age > 8.0 {
            // Лопнул: изредка маленький круг, чтобы не забить все круги воды.
            if b.seed < 25.0 && b.age < 8.0 {
                ripples.add(b.pos.xz(), 0.25);
            }
            b.pop = Some(0.0);
        }
    }
}

/// Переносит пузыри из 3D на экран: место и размер по проекции камеры,
/// покачивание «желе» и «пуф» при лопании. Видны только под водой.
#[allow(clippy::type_complexity)]
fn draw_bubbles(
    assets: Res<FxAssets>,
    sky: Res<SkyState>,
    underwater: Res<Underwater>,
    window: Query<&Window, With<bevy::window::PrimaryWindow>>,
    camera: Query<(&Camera, &GlobalTransform), With<PlayerCamera>>,
    mut bubbles: Query<(
        &Bubble,
        &mut Node,
        &mut ImageNode,
        &mut UiTransform,
        &mut Visibility,
    )>,
) {
    let (Ok(window), Ok((cam, cam_tf))) = (window.single(), camera.single()) else {
        return;
    };
    let (w, h) = (window.width(), window.height());
    let px = crate::pixel::size().as_vec2();
    let (pw, ph) = (px.x, px.y);
    let scale = (w / pw).min(h / ph);
    let offset = Vec2::new((w - pw * scale) / 2.0, (h - ph * scale) / 2.0);
    let under = underwater.active();
    let light = 0.45 + 0.55 * sky.day;
    let up = cam_tf.up().as_vec3();
    for (b, mut node, mut img, mut tf, mut vis) in &mut bubbles {
        let hidden = !under || b.pos.y < terrain::surface_y(b.pos.x, b.pos.z);
        let (Ok(c), Ok(edge)) = (
            cam.world_to_viewport(cam_tf, b.pos),
            cam.world_to_viewport(cam_tf, b.pos + up * b.radius),
        ) else {
            *vis = Visibility::Hidden;
            continue;
        };
        if hidden {
            *vis = Visibility::Hidden;
            continue;
        }
        *vis = Visibility::Inherited;
        // Совсем вплотную к глазу не раздувать на пол-экрана.
        let r = (c.distance(edge) * scale).clamp(1.5, 90.0);
        let center = offset + c * scale;
        node.left = Val::Px(center.x - r);
        node.top = Val::Px(center.y - r);
        node.width = Val::Px(r * 2.0);
        node.height = Val::Px(r * 2.0);
        match b.pop {
            Some(t) => {
                let k = t / POP_SECS;
                img.image = assets.pop.clone();
                tf.scale = Vec2::splat(1.0 + 0.7 * k);
                img.color = Color::srgba(light, light, light, 1.0 - k);
            }
            None => {
                // Пузырь «дышит»: сплющивается и вытягивается, крупные сильнее.
                let s = (b.age * (14.0 - b.radius * 80.0) + b.seed).sin() * (0.05 + b.radius * 2.0);
                tf.scale = Vec2::new(1.0 + s, 1.0 - s);
                // Появляется не мгновенно.
                let fade = (b.age / 0.12).min(1.0);
                img.color = Color::srgba(light, light, light, fade);
            }
        }
    }
}

fn move_drips(
    mut commands: Commands,
    time: Res<Time>,
    mut drips: Query<(Entity, &mut Drip, &mut Transform)>,
) {
    let dt = time.delta_secs();
    for (e, mut d, mut tf) in &mut drips {
        d.life -= dt;
        d.velocity.y -= DRIP_GRAVITY * dt;
        tf.translation += d.velocity * dt;
        let p = tf.translation;
        let landed = d.velocity.y < 0.0 && (p.y < WATER_Y || p.y < terrain::surface_y(p.x, p.z));
        if landed || d.life <= 0.0 {
            commands.entity(e).despawn();
        }
    }
}

/// Плёнка сползает вниз всё быстрее и тает; вспышка гаснет; под водой края темнее.
#[allow(clippy::type_complexity)]
fn move_screen_drops(
    mut commands: Commands,
    time: Res<Time>,
    underwater: Res<Underwater>,
    mut flashes: Query<(Entity, &mut ScreenFlash, &mut BackgroundColor)>,
    mut vignette: Query<&mut Visibility, With<UnderVignette>>,
) {
    let dt = time.delta_secs();
    for (e, mut f, mut bg) in &mut flashes {
        f.age += dt;
        let t = f.age / FLASH_SECS;
        if t >= 1.0 {
            commands.entity(e).despawn();
            continue;
        }
        bg.0.set_alpha(0.35 * (1.0 - t) * (1.0 - t));
    }
    for mut v in &mut vignette {
        v.set_if_neq(if underwater.active() { Visibility::Inherited } else { Visibility::Hidden });
    }
}
