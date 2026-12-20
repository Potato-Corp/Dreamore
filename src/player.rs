//! Игрок от первого лица: мышь, ходьба и бег с разгоном, прыжок с приседом при приземлении,
//! плавание с выталкиванием к поверхности, покачивание камеры.

use crate::chat::{ChatState, chat_closed};
use crate::inventory::{InventoryUi, inventory_closed};
use crate::nature::Obstacles;
use crate::pixel::PixelTarget;
use crate::sky::{FOG_END, FOG_START, HORIZON_COLOR};
use crate::water::{WATER_LAYER, WATER_Y};
use crate::world::{terrain, world_half_size};
use bevy::camera::visibility::RenderLayers;
use bevy::core_pipeline::prepass::DepthPrepass;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::pbr::{DistanceFog, FogFalloff, ScreenSpaceTransmission};
use bevy::prelude::*;
use bevy::render::view::Msaa;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow, WindowFocused};

pub const FOV_DEGREES: f32 = 75.0;
pub const EYE: f32 = 1.62;
const BODY_RADIUS: f32 = 0.3;
/// На какую высоту можно просто шагнуть без прыжка.
/// Сколько от ступней до макушки: выше в шахте не подпрыгнуть.
const EYE_CLEARANCE: f32 = 1.85;
/// Рост под блоками: проходит под потолком в два блока (1,8 м).
const BUILT_HEIGHT: f32 = 1.75;
const STEP_UP: f32 = 0.45;
const WALK: f32 = 5.0;
const SPRINT: f32 = 8.5;
const JUMP: f32 = 8.0;
/// Шахта: в прыжке можно подтянуться на уступ не выше этого над ногами; скорость подъёма, м/с.
const LEDGE: f32 = 0.7;
const LEDGE_CLIMB: f32 = 4.0;
const GRAVITY: f32 = 26.0;
/// Прыжок не чаще раза в столько секунд: под низким свесом (крыша колодца) голова упиралась сразу,
/// прыжок кончался за миг, и с зажатым пробелом тело часто-часто дёргалось.
const JUMP_GAP: f32 = 0.7;
/// Скорость по лестнице, м/с.
const CLIMB_LADDER: f32 = 3.2;
const SENSITIVITY: f32 = 0.0022;
/// Разгон по земле и управление в воздухе, м/с².
const ACCEL_GROUND: f32 = 55.0;
const ACCEL_AIR: f32 = 11.0;
/// После приземления с такой скоростью игрок приседает и не может сразу прыгнуть.
const HARD_LANDING: f32 = 6.0;
const LAND_COOLDOWN: f32 = 0.5;
/// Покачивание при ходьбе: темп (рад фазы на метр), опускание головы на шаге, сдвиг вбок, крен.
const BOB_RATE: f32 = 0.85;
const BOB_UP: f32 = 0.032;
const BOB_SIDE: f32 = 0.018;
const BOB_ROLL: f32 = 0.006;
/// Гребков в секунду (рад фазы): около одного гребка за 1,5 с.
const STROKE_RATE: f32 = 4.2;
/// С какой глубины (от ступней) уже не идём по дну, а плывём.
const SWIM_DEPTH: f32 = 1.1;
/// Ступни под поверхностью, когда тело лежит на воде: глаза чуть над водой.
const FLOAT_DEPTH: f32 = 1.45;
const SWIM: f32 = 3.2;
const SWIM_SPRINT: f32 = 5.0;
const SWIM_UP: f32 = 3.2;
/// Разгон в воде и торможение без клавиш (меньше — дольше скользит).
const SWIM_ACCEL: f32 = 2.6;
const SWIM_GLIDE: f32 = 1.1;
/// Самая большая скорость всплытия без команды.
const BUOYANCY: f32 = 1.8;
/// Рывок вверх, чтобы вылезти из воды на берег.
const CLIMB_OUT: f32 = 6.5;
/// На сколько метров вниз игрок «прилипает» к склону, чтобы не подпрыгивать на спуске.
const STICK: f32 = 0.35;
/// Круче этого (спуск на метр по горизонтали) не прилипаем, а срываемся и падаем: иначе в выкопанную яму
/// игрока протаскивало по отвесной стенке до дна за пару кадров (правка 2026-12-18). Примерно 50°.
const STICK_SLOPE: f32 = 1.2;

/// Держится ли игрок за склон: спуск под ногами не больше `stick` и не круче `STICK_SLOPE` к пройденному.
fn sticks(drop: f32, moved: f32, stick: f32, stairs: bool) -> bool {
    drop < stick && (stairs || drop <= moved * STICK_SLOPE + 0.02)
}

/// Скорость (м/с), с которой другие игроки мягко отталкивают своего (`net::push`). Ноль без сети.
#[derive(Resource, Default)]
pub struct Shove(pub Vec3);

#[derive(Component)]
pub struct Player {
    pub velocity: Vec3,
    pub on_ground: bool,
    pub yaw: f32,
    pub pitch: f32,
    /// Сколько ещё нельзя прыгать после жёсткого приземления.
    land_cd: f32,
    /// Сколько ещё ждать до следующего прыжка (`JUMP_GAP`).
    jump_cd: f32,
    /// Время с приземления и глубина приседа камеры.
    land_t: f32,
    land_dip: f32,
    /// Сколько секунд в воздухе: мелкие ступеньки не считаются прыжком.
    air_time: f32,
    bob_phase: f32,
    bob_rate: f32,
    bob_amount: f32,
    /// Крен камеры при движении вбок.
    lean: f32,
    /// Насколько глаза ещё не догнали тело на ступеньке блока.
    step_lag: f32,
    /// Пригибание под низким сводом шахты, м (`camp::mine::duck`).
    duck: f32,
    /// Плывёт ли сейчас (а не идёт по дну).
    pub swimming: bool,
    /// Фаза и размах гребков, сила покачивания на воде.
    stroke_phase: f32,
    stroke_amount: f32,
    float_amount: f32,
}

impl Player {
    /// Сбросить движение после телепорта (возрождение): ни скорости, ни приседа, ни плавания.
    pub fn reset_motion(&mut self) {
        self.velocity = Vec3::ZERO;
        self.on_ground = false;
        self.land_cd = 0.0;
        self.jump_cd = 0.0;
        self.land_t = 1.0;
        self.land_dip = 0.0;
        self.air_time = 0.0;
        self.lean = 0.0;
        self.step_lag = 0.0;
        self.swimming = false;
        self.stroke_amount = 0.0;
        self.float_amount = 0.0;
    }
}

/// Что тело делало в этом кадре — для голода и урона от падения (`survival`).
/// Пишет `movement`; `jumps` и `landed` копятся, пока survival их не заберёт.
#[derive(Resource, Default, Debug)]
pub struct Exertion {
    /// Бежит по земле (Shift + W и правда движется).
    pub sprinting: bool,
    /// Плывёт и гребёт.
    pub swimming: bool,
    /// Прыжков с прошлого раза.
    pub jumps: u32,
    /// Скорость удара о землю при приземлении, м/с (самое сильное с прошлого раза).
    pub landed: Option<f32>,
    /// Сколько ещё секунд приземление не ранит (после отброса Кевином).
    pub fall_immune: f32,
}

#[derive(Component)]
pub struct PlayerCamera;

/// Захвачена ли мышь игрой. Пока захвачена, мышь крутит камеру.
#[derive(Resource)]
pub struct MouseCaptured(pub bool);

/// Захват мыши: инвентарь закрывается по Esc после него, чтобы Esc не отпустил мышь.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct MouseCapture;

pub struct PlayerPlugin;

impl Plugin for PlayerPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Exertion>();
        app.insert_resource(MouseCaptured(true))
            .init_resource::<ViewKick>()
            .init_resource::<Shove>()
            .add_systems(Startup, (spawn_player, spawn_crosshair))
            .add_systems(Update, (show_crosshair, bloom_by_daylight))
            .add_systems(
                Update,
                (
                    (
                        // Сама смотрит, открыт ли чат: при командной строке мышь свободна и видна.
                        cursor_capture.in_set(MouseCapture).run_if(crate::death_system::cursor_locked),
                        look.run_if(chat_closed).run_if(inventory_closed).run_if(crate::camp::lift_panel::closed).run_if(crate::menu::playing),
                    )
                        .run_if(crate::menu::in_world),
                    movement.run_if(crate::menu::playing).in_set(PlayerSystems::Move),
                    camera_feel.in_set(PlayerSystems::Camera),
                )
                    .chain(),
            );
    }
}

/// Порядок систем игрока для тех, кто должен идти между ними (рука — после движения, до камеры).
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PlayerSystems {
    Move,
    Camera,
}

impl Player {
    /// Игрок в покое: при появлении и в тестах.
    pub fn at_rest() -> Self {
        Player {
            velocity: Vec3::ZERO,
            on_ground: false,
            yaw: 0.0,
            pitch: 0.0,
            land_cd: 0.0,
            jump_cd: 0.0,
            land_t: 1.0,
            land_dip: 0.0,
            air_time: 0.0,
            bob_phase: 0.0,
            bob_rate: 0.0,
            bob_amount: 0.0,
            lean: 0.0,
            step_lag: 0.0,
            duck: 0.0,
            swimming: false,
            stroke_phase: 0.0,
            stroke_amount: 0.0,
            float_amount: 0.0,
        }
    }
}

/// Сила свечения по времени суток: на ярком дневном свету слабый ореол не виден,
/// ночью та же сила слепит. Днём `BLOOM_DAY`, ночью `BLOOM_NIGHT`.
const BLOOM_DAY: f32 = 0.45;
const BLOOM_NIGHT: f32 = 0.25;

fn bloom_by_daylight(sky: Option<Res<crate::sky::SkyState>>, mut q: Query<&mut bevy::post_process::bloom::Bloom, With<PlayerCamera>>) {
    let Some(sky) = sky else { return };
    let k = BLOOM_NIGHT + (BLOOM_DAY - BLOOM_NIGHT) * sky.day.clamp(0.0, 1.0);
    for mut b in &mut q {
        if (b.intensity - k).abs() > 0.005 {
            b.intensity = k;
        }
    }
}

fn spawn_player(mut commands: Commands, target: Res<PixelTarget>) {
    let ground = terrain::surface_y(0.5, 0.5);
    commands
        .spawn((
            Player::at_rest(),
            Transform::from_xyz(0.5, ground + 1.0, 0.5),
            Visibility::default(),
        ))
        .with_children(|p| {
            p.spawn((
                PlayerCamera,
                crate::crystal::CrystalView,
                // Глубину читает проход «пиксели крупнее вблизи» (`pixel_near`).
                Camera3d {
                    depth_texture_usages: (bevy::render::render_resource::TextureUsages::RENDER_ATTACHMENT
                        | bevy::render::render_resource::TextureUsages::TEXTURE_BINDING)
                        .into(),
                    ..default()
                },
                (crate::pixel_near::NearPixels, crate::light_fx::DepthLight::default()),
                bevy::camera::RenderTarget::Image(target.0.clone().into()),
                Projection::Perspective(PerspectiveProjection {
                    fov: FOV_DEGREES.to_radians(),
                    far: 1200.0,
                    ..default()
                }),
                Msaa::Off,
                // Глубина сцены для шейдера воды.
                DepthPrepass,
                // Без тонмаппинга: цвета чистые и сочные, белое остаётся белым.
                Tonemapping::None,
                bevy::core_pipeline::tonemapping::DebandDither::Disabled,
                // Свечение (bloom) только у ярче белого: светящиеся вещи (лампы, экраны,
                // огоньки, в `structures::GLOW` раз ярче белого) и солнечные блики. Порог 3:
                // освещённые солнцем стены и песок (до ~2) его не задевают.
                bevy::post_process::bloom::Bloom {
                    intensity: 0.3,
                    composite_mode: bevy::post_process::bloom::BloomCompositeMode::Additive,
                    prefilter: bevy::post_process::bloom::BloomPrefilter { threshold: 3.0, threshold_softness: 0.3 },
                    ..bevy::post_process::bloom::Bloom::OLD_SCHOOL
                },
                // Картинка сцены за водой: вода по ней рисует преломлённое дно.
                ScreenSpaceTransmission::default(),
                // Мир (слой 0) и вода. Камера отражений воду не видит.
                RenderLayers::from_layers(&[0, WATER_LAYER]),
                DistanceFog {
                    color: HORIZON_COLOR,
                    falloff: FogFalloff::Linear {
                        start: FOG_START,
                        end: FOG_END,
                    },
                    ..default()
                },
                Transform::from_xyz(0.0, EYE, 0.0),
            ));
        });
}

/// Клик захватывает мышь, Esc отпускает. При запуске мышь уже захвачена.
/// Пока открыт инвентарь, курсор свободен, а Esc закрывает окно, не отпуская захват.
#[allow(clippy::too_many_arguments)]
fn cursor_capture(
    mut captured: ResMut<MouseCaptured>,
    mut cursor: Query<&mut CursorOptions, With<PrimaryWindow>>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut focus: MessageReader<WindowFocused>,
    inventory: Res<InventoryUi>,
    mut window: Query<&mut Window, With<PrimaryWindow>>,
    (panel, map, chat): (Res<crate::camp::lift_panel::LiftPanel>, Res<crate::map::MapUi>, Res<crate::chat::ChatState>),
    mut frames: Local<u32>,
) {
    // Открытая строка чата тоже отпускает мышь (закрылась — захват вернётся сам).
    let free = inventory.open || panel.open || map.busy() || chat.open || crate::sector::ending::playing();
    // Окно получило фокус (в том числе сразу после запуска): захват нужно применить заново,
    // иначе Windows может оставить курсор видимым.
    let refocused = focus.read().any(|f| f.focused);
    if crate::shot::offscreen() {
        return;
    }
    // В Windows «захват» — это только удержание курсора в окне, и то когда окно в фокусе.
    // Поэтому в первые кадры просим фокус себе, а пока мышь захвачена — держим курсор в центре,
    // чтобы клик никогда не ушёл на рабочий стол или в другое окно.
    *frames += 1;
    if let Ok(mut w) = window.single_mut() {
        if *frames <= 30 && *frames % 10 == 1 && !w.focused && captured.0 {
            w.focused = true;
        }
        if captured.0 && !free && w.focused {
            let center = Vec2::new(w.width(), w.height()) / 2.0;
            if w.cursor_position().is_none_or(|p| p.distance(center) > 2.0) {
                w.set_cursor_position(Some(center));
            }
        }
    }
    if mouse.just_pressed(MouseButton::Left) {
        captured.0 = true;
    }
    let Ok(mut cursor) = cursor.single_mut() else {
        return;
    };
    let (mode, visible) = if captured.0 && !free {
        (CursorGrabMode::Locked, false)
    } else {
        (CursorGrabMode::None, true)
    };
    // Пишем только при изменении, чтобы не дёргать окно каждый кадр.
    if cursor.grab_mode != mode || cursor.visible != visible {
        cursor.grab_mode = mode;
        cursor.visible = visible;
    } else if refocused && captured.0 {
        cursor.set_changed();
    }
}

/// Маленькая белая точка в центре экрана.
#[derive(Component)]
struct Crosshair;

fn spawn_crosshair(mut commands: Commands) {
    commands.spawn((
        Crosshair,
        Node {
            position_type: PositionType::Absolute,
            left: Val::Percent(50.0),
            top: Val::Percent(50.0),
            width: Val::Px(8.0),
            height: Val::Px(8.0),
            margin: UiRect::new(Val::Px(-4.0), Val::ZERO, Val::Px(-4.0), Val::ZERO),
            border: UiRect::all(Val::Px(1.0)),
            ..default()
        },
        BackgroundColor(Color::WHITE),
        BorderColor::all(Color::srgba(0.0, 0.0, 0.0, 0.35)),
        GlobalZIndex(5),
    ));
}

/// Точка видна, пока мышь захвачена игрой и чат закрыт.
fn show_crosshair(
    captured: Res<MouseCaptured>,
    chat: Res<ChatState>,
    inventory: Res<InventoryUi>,
    screen: Res<crate::menu::Screen>,
    mut dot: Query<&mut Visibility, With<Crosshair>>,
) {
    let play = *screen == crate::menu::Screen::Playing;
    for mut v in &mut dot {
        *v = if play && captured.0 && !chat.open && !inventory.open {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }
}

fn look(
    motion: Res<AccumulatedMouseMotion>,
    captured: Res<MouseCaptured>,
    settings: Res<crate::save::Settings>,
    zoom: Res<crate::qol::zoom::Zoom>,
    mut player: Query<(&mut Player, &mut Transform), Without<PlayerCamera>>,
    mut camera: Query<&mut Transform, With<PlayerCamera>>,
) {
    if !captured.0 || motion.delta == Vec2::ZERO {
        return;
    }
    let (Ok((mut p, mut ptf)), Ok(mut ctf)) = (player.single_mut(), camera.single_mut()) else {
        return;
    };
    let k = SENSITIVITY * settings.sensitivity * zoom.slow();
    p.yaw -= motion.delta.x * k;
    let dy = if settings.invert_y { -motion.delta.y } else { motion.delta.y };
    p.pitch = (p.pitch - dy * k).clamp(-1.54, 1.54);
    ptf.rotation = Quat::from_rotation_y(p.yaw);
    ctf.rotation = Quat::from_rotation_x(p.pitch);
}

/// Высота, на которой стоят ноги в точке: пол беседки, настил пирса, постройки игрока или рельеф
/// (`camp::mine::ground`). Появляться ровно на ней: ниже — физика выталкивает тело вверх и камера
/// дёргается (пол беседки на 20 см выше земли, 2026-12-11).
pub fn stand_y(x: f32, z: f32) -> f32 {
    crate::camp::mine::ground(Vec3::new(x, terrain::surface_y(x, z) + 1.0, z))
}

/// Безопасная точка появления: суша заметно выше воды, ровно, не в камне и не в стволе.
/// Ищем по спирали от центра острова.
pub fn find_spawn(obstacles: &Obstacles) -> Vec3 {
    // В каждом мире есть лагерь: появляемся в беседке.
    let c = crate::camp::spawn_point();
    if terrain::surface_y(c.x, c.y) > WATER_Y + 1.0 {
        return Vec3::new(c.x, stand_y(c.x, c.y), c.y);
    }
    let ok = |x: f32, z: f32| {
        let g = terrain::surface_y(x, z);
        if g < WATER_Y + 1.2 {
            return false;
        }
        // Ровное место: перепад вокруг меньше метра.
        let slope = [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)]
            .iter()
            .map(|(dx, dz)| (terrain::surface_y(x + dx, z + dz) - g).abs())
            .fold(0.0f32, f32::max);
        if slope > 0.9 {
            return false;
        }
        // Не в камне (и не вплотную к нему) и не в стволе.
        let around = [(0.0, 0.0), (1.2, 0.0), (-1.2, 0.0), (0.0, 1.2), (0.0, -1.2)];
        if around.iter().any(|(dx, dz)| obstacles.rock_top(Vec2::new(x + dx, z + dz)).is_some()) {
            return false;
        }
        let p = Vec2::new(x, z);
        obstacles.push_out(p, 0.9).distance(p) < 1e-3
    };
    let mut r = 0.0f32;
    while r < 150.0 {
        let n = ((r * std::f32::consts::TAU / 1.5) as i32).max(1);
        for k in 0..n {
            let a = k as f32 / n as f32 * std::f32::consts::TAU;
            let (x, z) = (0.5 + a.cos() * r, 0.5 + a.sin() * r);
            if ok(x, z) {
                return Vec3::new(x, stand_y(x, z), z);
            }
        }
        r += 1.5;
    }
    Vec3::new(0.5, terrain::surface_y(0.5, 0.5) + 0.05, 0.5)
}

/// Ступенчатое сглаживание 0..1.
fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Подтягивает горизонтальную скорость к желаемой не быстрее `accel` м/с².
fn approach(v: Vec2, target: Vec2, max_step: f32) -> Vec2 {
    let d = target - v;
    let len = d.length();
    if len <= max_step || len < 1e-5 {
        target
    } else {
        v + d / len * max_step
    }
}

#[allow(clippy::too_many_arguments)]
fn movement(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    (chat, bag): (Res<ChatState>, Res<crate::inventory::InventoryUi>),
    (chest, books): (Res<crate::inventory::ChestView>, Res<crate::books::Books>),
    (rules, vitals, crouch, fly): (Res<crate::rules::Rules>, Res<crate::hud::Vitals>, Res<crate::rules::Crouch>, Res<crate::rules::Fly>),
    (obstacles, shove): (Res<Obstacles>, Res<Shove>),
    waves: Res<crate::water::WaterSettings>,
    mut ex: ResMut<Exertion>,
    mut player: Query<(&mut Player, &mut Transform)>,
) {
    let Ok((mut p, mut tf)) = player.single_mut() else {
        return;
    };
    let dt = time.delta_secs().min(1.0 / 30.0);

    // Пока открыт чат, клавиши идут в чат, а игрок только падает и плывёт по инерции.
    // У открытой станции (сундук, наковальня, верстак, печь) стоим на месте.
    let station = crate::inventory::at_station(&bag, &chest, &books);
    let pressed = |k: KeyCode| !chat.open && !station && !bag.typing && keys.pressed(k);
    let mut input = Vec3::ZERO;
    if pressed(KeyCode::KeyW) {
        input.z -= 1.0;
    }
    if pressed(KeyCode::KeyS) {
        input.z += 1.0;
    }
    if pressed(KeyCode::KeyA) {
        input.x -= 1.0;
    }
    if pressed(KeyCode::KeyD) {
        input.x += 1.0;
    }
    let input = input.normalize_or_zero();
    // Хардкор: без сил не побежишь и не прыгнешь.
    let sprint = pressed(KeyCode::ShiftLeft) && input.z < 0.0 && !crouch.on && !(rules.hardcore() && vitals.tired);
    let can_jump = !rules.hardcore() || vitals.stamina >= crate::survival::JUMP_STAMINA;

    p.land_cd = (p.land_cd - dt).max(0.0);
    p.jump_cd = (p.jump_cd - dt).max(0.0);
    p.land_t += dt;

    let feet = tf.translation.y;
    // Насколько глубоко стоим в воде (от ступней до поверхности).
    // Вода считается только там, где она есть (клетка связана с морем), а не в любой яме ниже уровня моря.
    let depth = crate::water::depth_at(tf.translation);
    // Плывём, когда вода по грудь; выходим, только когда стало мельче (без дрожания на границе).
    // Наблюдатель не плавает: летит сквозь воду и камень с одной скоростью.
    let swimming = !rules.spectator() && (depth > SWIM_DEPTH || (p.swimming && depth > SWIM_DEPTH - 0.3));
    p.swimming = swimming;

    if fly.0 || rules.spectator() {
        // Полёт в креативе: W летит туда, куда смотришь; Space вверх, Ctrl вниз, Shift быстрее.
        let speed = SPRINT * if sprint { 3.0 } else { 1.6 };
        let look = Quat::from_rotation_y(p.yaw) * Quat::from_rotation_x(p.pitch);
        let mut wish = look * input * speed;
        wish.y += speed * 0.7 * (pressed(KeyCode::Space) as i32 - pressed(KeyCode::ControlLeft) as i32) as f32;
        let k = 1.0 - (-8.0 * dt).exp();
        p.velocity = p.velocity.lerp(wish, k);
        p.on_ground = false;
        p.air_time = 0.0;
    } else if swimming {
        // Плавание как в Subnautica: тело в воде невесомо, W плывёт ровно туда, куда смотришь
        // (взгляд вниз — нырок, вверх — всплытие), A/D — вбок, Space — вверх, Ctrl/C — вниз,
        // Shift — быстрее. Отпустил клавиши — тело скользит по инерции и зависает на месте.
        // На поверхности держимся на воде: выше воды не выплыть, только вылезти на берег.
        let speed = if sprint { SWIM_SPRINT } else { SWIM } * crate::shop::speed();
        let look = Quat::from_rotation_y(p.yaw) * Quat::from_rotation_x(p.pitch);
        let mut wish = look * input * speed;
        let up = pressed(KeyCode::Space);
        let down = pressed(KeyCode::ControlLeft) || pressed(KeyCode::KeyC);
        if up {
            wish.y += SWIM_UP;
        }
        if down {
            wish.y -= SWIM_UP;
        }
        // В воздушном кармане туннелей вода стоячая: держимся ровно, без покачивания.
        let sway = if crate::seacave::pocket_level(tf.translation).is_some() { 0.0 } else { 0.07 };
        let float = crate::water::surface_at(&waves, tf.translation, time.elapsed_secs_wrapped()) - FLOAT_DEPTH + sway * (time.elapsed_secs() * 1.8).sin();
        let at_surface = feet > float - 0.25;
        if at_surface && wish.y >= -0.3 {
            // На поверхности: держимся на волне, вверх не вылетаем.
            wish.y = ((float - feet) * 2.0).clamp(-1.0, BUOYANCY);
        }
        // Разгон плавный, торможение ещё плавнее — тело скользит в воде.
        let moving = wish.length_squared() > 0.01;
        let rate = if moving { SWIM_ACCEL } else { SWIM_GLIDE };
        let k = 1.0 - (-rate * dt).exp();
        p.velocity = p.velocity.lerp(wish, k);
        // Вылезти на берег: на поверхности Space у края суши даёт рывок вверх.
        if at_surface && up && !down {
            let fwd = Quat::from_rotation_y(p.yaw) * Vec3::NEG_Z;
            let ahead = tf.translation + fwd * 0.9;
            if terrain::surface_y(ahead.x, ahead.z) > feet - 0.3 || crate::camp::layout::on_pier(ahead.x, ahead.z) {
                p.velocity.y = CLIMB_OUT;
            }
        }
        p.on_ground = false;
        p.air_time = 0.0;
    } else {
        // Вброд медленнее; после жёсткого приземления ноги пружинят и шаг короче.
        let wade = 1.0 - 0.35 * (depth / SWIM_DEPTH).clamp(0.0, 1.0);
        let recover = 1.0 - 0.55 * (p.land_cd / LAND_COOLDOWN);
        let speed = if sprint { SPRINT } else { WALK } * wade * recover * (1.0 - 0.5 * crouch.k) * crate::shop::speed();
        let target = (Quat::from_rotation_y(p.yaw) * input * speed).xz();
        let accel = if p.on_ground { ACCEL_GROUND } else { ACCEL_AIR };
        let h = approach(p.velocity.xz(), target, accel * dt);
        p.velocity.x = h.x;
        p.velocity.z = h.y;

        // В лифте не прыгают.
        if pressed(KeyCode::Space) && can_jump && p.on_ground && p.land_cd <= 0.0 && p.jump_cd <= 0.0 && !crate::camp::mine::in_cage(tf.translation) {
            p.velocity.y = JUMP * if depth > 0.3 { 0.8 } else { 1.0 };
            p.on_ground = false;
            p.jump_cd = JUMP_GAP;
            ex.jumps += 1;
        }
        // Лестница (главный корпус Velora): W — вверх, S — вниз, без клавиш — висим.
        // Наверху ноги выше крыши — W шагает на неё.
        let facing = Quat::from_rotation_y(p.yaw) * Vec3::NEG_Z;
        // Лезут лицом к лестнице; спиной или боком — просто проходят мимо.
        let ladder = crate::structures::hq::ladder_top(tf.translation).filter(|(_, n)| facing.dot(*n) > 0.3 || !p.on_ground).map(|(t, _)| t);
        let up = pressed(KeyCode::KeyW);
        let down = pressed(KeyCode::KeyS) || pressed(KeyCode::ControlLeft);
        match ladder {
            Some(top) if up || down || !p.on_ground => {
                p.velocity.y = if up && feet < top { CLIMB_LADDER } else if down { -CLIMB_LADDER } else { 0.0 };
                p.air_time = 0.0;
            }
            _ => p.velocity.y = (p.velocity.y - GRAVITY * dt).max(-50.0),
        }
    }

    // Течение в подводных туннелях несёт тело (против него плыть медленнее).
    let drift = if swimming { crate::seacave::current(tf.translation) } else { Vec3::ZERO };
    // Мягкий толчок от других игроков (`net::push`): идёт через те же столкновения, в стену не вдавит.
    let drift = drift + shove.0;
    let mut pos = tf.translation + (p.velocity + drift) * dt;
    let limit = world_half_size() - BODY_RADIUS - 0.2;
    pos.x = pos.x.clamp(-limit, limit);
    pos.z = pos.z.clamp(-limit, limit);
    // Наблюдатель летит сквозь всё.
    if rules.spectator() {
        p.swimming = false;
        tf.translation = pos;
        return;
    }
    let feet_before = tf.translation.y;
    // Стволы не пускают сквозь себя (только те, что на нашей высоте: в шахте поверхность не мешает).
    let pushed = obstacles.push_out_at(pos.xz(), BODY_RADIUS, feet_before);
    pos.x = pushed.x;
    pos.z = pushed.y;
    // Постройки: стены, потолок, пол и ступеньки.
    let built = crate::building::colliders::step_body(tf.translation, pos, BODY_RADIUS, BUILT_HEIGHT, p.on_ground);
    pos = built.pos;
    if built.bumped {
        p.velocity.y = p.velocity.y.min(0.0);
    }
    // Постройки мира (колодцы, вышки, хижины, мосты, шахты).
    let st = crate::structures::collide::step(tf.translation, pos, BODY_RADIUS, BUILT_HEIGHT, p.on_ground);
    pos = st.pos;
    if st.bumped {
        p.velocity.y = p.velocity.y.min(0.0);
    }
    // Технический сектор: стены по планировке.
    let in_sector = crate::sector::inside(tf.translation);
    if in_sector {
        pos = crate::sector::collide(tf.translation, pos, BODY_RADIUS);
    }
    // Камень: если его верх выше колен — это стена, если ниже — на него можно шагнуть или запрыгнуть.
    // Вдоль камня скользим; уже внутри него (выступ открылся рядом) — выйти можно.
    let from = tf.translation.xz();
    // Сначала с запасом на тело; если уже стоим вплотную (камень опустился, появились рядом) — хотя бы серединой.
    let body = [BODY_RADIUS - 0.05, 0.0].into_iter().find(|r| !obstacles.rock_wall(from, *r, feet_before, STEP_UP));
    if let Some(r) = body
        && obstacles.rock_wall(pos.xz(), r, feet_before, STEP_UP)
    {
        let blocked = |q: Vec2| obstacles.rock_wall(q, r, feet_before, STEP_UP);
        let go = pos.xz() - from;
        // Скользим вдоль грани: чем меньше отклонение от хода, тем раньше проверяем.
        let slide = [0.4f32, -0.4, 0.8, -0.8, 1.2, -1.2]
            .into_iter()
            .map(|a| from + Vec2::from_angle(a).rotate(go) * a.cos())
            .find(|q| !blocked(*q))
            .unwrap_or(from);
        pos.x = slide.x;
        pos.z = slide.y;
    }
    // Ствол шахты: ниже края не выйти сквозь обшивку.
    let shaft = crate::camp::layout::in_shaft(tf.translation.x, tf.translation.z);
    // Только в самом стволе: внизу (в зале шахты) и наверху из клетки выходить можно.
    let in_tube = feet_before > crate::camp::mine::level_below(feet_before) + 1.0;
    if shaft && in_tube && feet_before < crate::camp::layout::get().level - 0.6 {
        let c = crate::camp::layout::MINE;
        let h = crate::camp::layout::SHAFT_HALF - BODY_RADIUS;
        pos.x = pos.x.clamp(c.x - h, c.x + h);
        pos.z = pos.z.clamp(c.y - h, c.y + h);
    }
    // Лифт едет: за борта клетки не выйти.
    if crate::camp::mine::riding() {
        let c = crate::camp::layout::MINE;
        // Стоял ближе к борту — остаётся где был: рывка к середине на старте нет.
        let h = (tf.translation.xz() - c).abs().max(Vec2::splat(0.7));
        pos.x = pos.x.clamp(c.x - h.x, c.x + h.x);
        pos.z = pos.z.clamp(c.y - h.y, c.y + h.y);
    }
    // Шахта: стены-клетки и потолок (над лифтом в потолке ствол).
    if feet_before < crate::camp::mine::MINE_TOP && !in_sector && !crate::camp::layout::in_shaft(pos.x, pos.z) {
        pos = crate::camp::mine::collide_step(tf.translation, pos, BODY_RADIUS);
        let ceiling = crate::camp::mine::ceiling(pos.with_y(feet_before)) - EYE_CLEARANCE;
        if pos.y > ceiling {
            pos.y = ceiling;
            p.velocity.y = p.velocity.y.min(0.0);
        }
        // Подтягивание на уступ: в прыжке упёрся в край ямы не выше LEDGE над ногами — залезаем.
        // Без этого из выкопанной вниз ямы не выбраться: край закруглён, стена отталкивает
        // заранее, и над краем прыжок держит слишком мало, чтобы успеть на него шагнуть.
        let dir = p.velocity.xz().normalize_or_zero();
        if !p.on_ground && !swimming && dir != Vec2::ZERO {
            let ahead = tf.translation + Vec3::new(dir.x, 0.0, dir.y) * (BODY_RADIUS + 0.35);
            let ledge = crate::camp::mine::ground(ahead.with_y(feet_before + 1.0));
            let here = crate::camp::mine::ground(tf.translation.with_y(feet_before + 0.3));
            let room = crate::camp::mine::ceiling(ahead.with_y(ledge)) - ledge >= EYE_CLEARANCE;
            if room && ledge > here + 0.3 && ledge > feet_before - 0.05 && ledge <= feet_before + LEDGE {
                pos.y = pos.y.max((feet_before + LEDGE_CLIMB * dt).min(ledge + 0.15));
                p.velocity.y = p.velocity.y.max(0.0);
                let along = p.velocity.xz().dot(dir);
                if along < 2.0 {
                    p.velocity.x += dir.x * (2.0 - along);
                    p.velocity.z += dir.y * (2.0 - along);
                }
            }
        }
    }
    // Заброшенные шахты построек: стены и свод в камне (camp::oldmine).
    if crate::camp::oldmine::inside(tf.translation) {
        pos = crate::camp::oldmine::collide_step(tf.translation, pos, BODY_RADIUS);
        if let Some(c) = crate::camp::oldmine::ceiling(pos.with_y(feet_before)) {
            let top = c - EYE_CLEARANCE;
            if pos.y > top {
                pos.y = top.max(feet_before.min(pos.y));
                p.velocity.y = p.velocity.y.min(0.0);
            }
        }
    }
    // Подземная крепость: круглые стены и своды.
    if crate::structures::fort::inside(tf.translation) {
        pos = crate::structures::fort::collide(tf.translation, pos, BODY_RADIUS);
        if let Some(c) = crate::structures::fort::ceiling(pos.with_y(feet_before)) {
            let top = c - EYE_CLEARANCE;
            if pos.y > top {
                pos.y = top.max(feet_before.min(pos.y));
                p.velocity.y = p.velocity.y.min(0.0);
            }
        }
    }
    // Подводные туннели: стены и свод.
    if crate::seacave::inside(tf.translation) {
        pos = crate::seacave::collide(pos, BODY_RADIUS);
        if let Some(c) = crate::seacave::ceiling(pos.with_y(feet_before)) {
            let top = c - EYE_CLEARANCE;
            if pos.y > top {
                pos.y = top.max(feet_before.min(pos.y));
                p.velocity.y = p.velocity.y.min(0.0);
            }
        }
    }
    let mut ground = crate::camp::mine::terrain_ground(pos.with_y(feet_before));
    // Шахта: склон у стены круче шага или голова на новой высоте в камне — это стена,
    // не лезем по ней (иначе камера скачет).
    if feet_before < crate::camp::mine::MINE_TOP
        && !in_sector
        && p.on_ground
        && !swimming
        && !crate::camp::layout::in_shaft(pos.x, pos.z)
        && !crate::camp::mine::can_stand(tf.translation, pos, feet_before, ground, BODY_RADIUS, STEP_UP)
    {
        pos.x = tf.translation.x;
        pos.z = tf.translation.z;
        ground = crate::camp::mine::terrain_ground(pos.with_y(feet_before));
    }
    // То же в заброшенных шахтах построек.
    // Упёрлись — скользим вдоль стены.
    if crate::camp::oldmine::inside(tf.translation) && p.on_ground && !swimming {
        let q = crate::camp::oldmine::step_along(tf.translation, pos, feet_before, BODY_RADIUS, STEP_UP, crate::camp::mine::terrain_ground);
        if q.xz() != pos.xz() {
            pos = q;
            ground = crate::camp::mine::terrain_ground(pos.with_y(feet_before));
        }
    }
    // Под низким потолком из блоков земля поднимается: дальше не пролезть.
    if built.ceiling.is_some_and(|c| c - ground < BUILT_HEIGHT - 0.02) && p.on_ground && !swimming {
        pos.x = tf.translation.x;
        pos.z = tf.translation.z;
        ground = crate::camp::mine::terrain_ground(pos.with_y(feet_before));
    }
    let floor = match (built.floor, st.floor) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, b) => a.or(b),
    };
    let stepped = floor.filter(|f| *f > ground);
    if let Some(top) = stepped {
        ground = top;
        // Ступенька: тело встаёт сразу, а глаза догоняют плавно.
        if p.on_ground && (top - feet_before).abs() > 0.1 && (top - feet_before).abs() < 0.6 && p.velocity.y <= 0.0 {
            p.step_lag = (p.step_lag + top - feet_before).clamp(-0.6, 0.6);
        }
    }
    let stick = if stepped.is_some() { crate::building::colliders::STEP } else { STICK };
    if let Some(top) = obstacles.rock_top_at(pos.xz(), Some(feet_before))
        && feet_before >= top - STEP_UP
    {
        ground = ground.max(top);
    }
    // Мебель: запрыгнул — стоишь на ней.
    if let Some(top) = obstacles.furniture_top(pos.xz(), BODY_RADIUS, feet_before) {
        ground = ground.max(top);
    }
    let was_on_ground = p.on_ground;
    let falling = p.velocity.y <= 0.0;
    if swimming {
        // В воде дно — просто преграда: не ходим по нему, а отталкиваемся и плывём дальше.
        if pos.y <= ground {
            pos.y = ground;
            p.velocity.y = p.velocity.y.max(0.0);
        }
        p.on_ground = false;
    } else if pos.y <= ground || (p.on_ground && falling && sticks(pos.y - ground, (pos.xz() - tf.translation.xz()).length(), stick, stepped.is_some())) {
        let impact = -p.velocity.y;
        pos.y = ground;
        p.velocity.y = 0.0;
        p.on_ground = true;
        if !was_on_ground && !swimming {
            ex.landed = Some(ex.landed.unwrap_or(0.0).max(impact));
            // Приземление: ноги пружинят, камера приседает. Сильное — ещё и пауза перед прыжком.
            if impact > HARD_LANDING {
                p.land_cd = LAND_COOLDOWN;
                p.land_dip = (impact * 0.035).clamp(0.14, 0.5);
                p.land_t = 0.0;
            } else if impact > 2.5 && p.air_time > 0.12 {
                p.land_dip = impact * 0.02;
                p.land_t = 0.0;
            }
        }
        p.air_time = 0.0;
    } else {
        p.on_ground = false;
        if !swimming {
            p.air_time += dt;
        }
    }
    // Упёрлись — скорость по земле та, с какой реально сдвинулись: иначе качание камеры
    // при ходьбе продолжалось бы на месте у стены.
    if dt > 0.0 {
        let moved = (pos - tf.translation).xz() / dt;
        let want = p.velocity.xz();
        if moved.length() < want.length() {
            p.velocity.x = moved.x;
            p.velocity.z = moved.y;
        }
    }
    ex.sprinting = sprint && !swimming && p.on_ground && p.velocity.xz().length() > WALK + 0.5;
    ex.swimming = swimming && p.velocity.length() > 0.8;
    tf.translation = pos;
}

/// Камера живёт вместе с телом: приседает при приземлении, кренится вправо-влево при ходьбе и беге.
/// Толчок камеры от удара (как в модах с «сочными» анимациями): голова чуть кивает
/// и кренится в сторону удара, быстро затухает. `power` 0..1, `side` −1..1.
#[derive(Resource, Default)]
pub struct ViewKick {
    pub power: f32,
    pub side: f32,
    /// Камера чуть следует за взмахом: (yaw влево, pitch вверх), радианы (задаёт рука каждый кадр).
    pub follow: Vec2,
}

fn camera_feel(
    mut kick: ResMut<ViewKick>,
    time: Res<Time>,
    mut player: Query<(&mut Player, &Transform), Without<PlayerCamera>>,
    mut camera: Query<&mut Transform, With<PlayerCamera>>,
    crouch: Res<crate::rules::Crouch>,
    cart: Option<Res<crate::structures::props::CartFeel>>,
) {
    let (Ok((mut p, ptf)), Ok(mut ctf)) = (player.single_mut(), camera.single_mut()) else {
        return;
    };
    // В воздушном кармане туннелей покачивание почти не видно: просто держимся на воде.
    let pocket = crate::seacave::pocket_level(ptf.translation).is_some();
    let dt = time.delta_secs().min(1.0 / 30.0);

    p.step_lag *= (-14.0 * dt).exp();
    let duck = crate::camp::mine::duck(ptf.translation, EYE);
    // Вниз сразу (иначе глаз на миг в камне), вверх плавно.
    p.duck = duck.max(p.duck + (duck - p.duck) * (1.0 - (-8.0 * dt).exp()));

    // Присед: быстро вниз за первую пятую часть, плавно обратно.
    let u = p.land_t / LAND_COOLDOWN;
    let dip = if u < 0.2 {
        p.land_dip * smooth(u / 0.2)
    } else {
        p.land_dip * (1.0 - smooth((u - 0.2) / 0.8))
    };

    // Шаги. Один период фазы — два шага: левой и правой.
    // Темп и размах меняются плавно, а после остановки фаза ещё идёт, пока покачивание затухает,
    // поэтому голова не замирает на полпути.
    let speed = p.velocity.xz().length();
    let walking = p.on_ground && speed > 0.6;
    let ease = |k: f32| 1.0 - (-k * dt).exp();
    if walking {
        p.bob_rate += (speed * BOB_RATE - p.bob_rate) * ease(4.0);
    }
    p.bob_phase = (p.bob_phase + p.bob_rate * dt) % std::f32::consts::TAU;
    let target = if walking {
        (speed / WALK).min(1.5)
    } else {
        0.0
    };
    p.bob_amount += (target - p.bob_amount) * ease(if walking { 3.0 } else { 5.0 });
    let a = p.bob_amount;
    let (s1, c2) = (p.bob_phase.sin(), (p.bob_phase * 2.0).cos());
    // Вниз на каждом шаге (дважды за период), плавно, без изломов.
    let down = (1.0 - c2) * 0.5;
    let bob_y = -down * BOB_UP * a;
    // Голова переносится с ноги на ногу: чуть вбок и чуть кренится.
    let bob_x = s1 * BOB_SIDE * a;
    let roll = s1 * BOB_ROLL * a;
    // При движении вбок камера немного кренится в сторону движения.
    let side = (Quat::from_rotation_y(-p.yaw) * p.velocity).x;
    p.lean += (-side / SPRINT * 0.02 - p.lean) * ease(5.0);

    // Плавание: гребки — рывок вверх и кивок, тело чуть перекатывается; в воде всё мягко колышется.
    let stroking = p.swimming && speed > 0.5;
    p.stroke_amount += ((if stroking {
        (speed / SWIM).min(1.4)
    } else {
        0.0
    }) - p.stroke_amount)
        * ease(3.0);
    p.float_amount += ((if p.swimming { 1.0 } else { 0.0 }) - p.float_amount) * ease(2.0);
    p.stroke_phase = (p.stroke_phase + STROKE_RATE * (0.6 + 0.4 * p.stroke_amount) * dt)
        % (2.0 * std::f32::consts::TAU);
    let (sa, fa, t) = (p.stroke_amount, p.float_amount * if pocket { 0.15 } else { 1.0 }, time.elapsed_secs());
    let stroke = p.stroke_phase.sin();
    let swim_y = stroke * 0.045 * sa + (t * 0.9).sin() * 0.02 * fa;
    let swim_nod = (p.stroke_phase + 0.8).cos() * 0.012 * sa + (t * 0.8).sin() * 0.006 * fa;
    let swim_roll = (p.stroke_phase * 0.5).sin() * 0.012 * sa + (t * 1.1).sin() * 0.012 * fa;

    ctf.translation = Vec3::new(bob_x, EYE - p.duck - dip - p.step_lag + bob_y + swim_y - crate::rules::CROUCH_DROP * crouch.k, 0.0);
    // При приседе и на каждом шаге голова чуть клонится вперёд.
    let nod = dip * 0.12 + down * 0.004 * a + swim_nod;
    let k = kick.power;
    kick.power *= (-16.0 * time.delta_secs()).exp();
    ctf.rotation = Quat::from_rotation_y(kick.follow.x)
        * Quat::from_rotation_x(p.pitch - nod - k * 0.035 + kick.follow.y)
        * Quat::from_rotation_z(roll + p.lean + swim_roll + k * kick.side * 0.02);
    // Езда в вагонетке: склон, крен в повороте, дрожь.
    if let Some(c) = cart {
        let (q, off) = c.camera(ptf.rotation);
        ctf.rotation = q * ctf.rotation;
        ctf.translation += off;
    }
}

#[cfg(test)]
mod spawn_tests {
    use super::*;

    #[test]
    fn steep_pit_wall_drops_instead_of_sticking() {
        // Бег 6 м/с, 60 кадров: шаг 0,1 м. Пологий спуск держит, стенка ямы — нет.
        assert!(sticks(0.08, 0.1, STICK, false));
        assert!(!sticks(0.3, 0.1, STICK, false), "отвесная стенка: падаем");
        assert!(!sticks(0.1, 0.0, STICK, false), "яма под стоящим: падаем");
        assert!(sticks(0.3, 0.1, 0.5, true), "ступенька постройки держит как раньше");
    }

    /// Игрок появляется ровно на полу беседки, а не под ним (иначе его выталкивает вверх и камера дёргается).
    #[test]
    fn spawn_stands_on_the_gazebo_deck() {
        let _seed = terrain::lock_seed(0);
        let at = find_spawn(&crate::nature::Obstacles::default());
        let deck = crate::camp::layout::get().level + crate::camp::layout::DECK;
        assert!(crate::camp::layout::on_deck(at.x, at.z));
        assert!((at.y - deck.max(terrain::surface_y(at.x, at.z))).abs() < 1e-4, "{at} deck {deck}");
        assert_eq!(at.y, crate::camp::mine::ground(at));
    }
}
