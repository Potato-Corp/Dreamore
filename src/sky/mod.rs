//! Небо: смена дня и ночи, свет, купол с градиентом, облака, солнце, луна, звёзды.
//! День длится 20 минут, ночь 10. Ход времени — команда /tick в чате (и отладочная /speed).

mod celestial;
mod clouds;
mod comet;
mod dome;
mod weather;

use bevy::pbr::DistanceFog;
use bevy::prelude::*;

pub const DAY_SECS: f32 = 20.0 * 60.0;
pub const NIGHT_SECS: f32 = 10.0 * 60.0;
pub const CYCLE_SECS: f32 = DAY_SECS + NIGHT_SECS;
/// Игра начинается утром: солнце прошло часть дневного пути.
const START_TIME: f32 = DAY_SECS * 0.22;

/// Начальный цвет горизонта, пока цикл не пересчитал его в первом кадре.
pub const HORIZON_COLOR: Color = Color::srgb(0.70, 0.86, 1.0);

/// Радиус купола неба. Камера должна видеть дальше (far в player.rs).
pub const DOME_RADIUS: f32 = 900.0;

/// Туман: с какого расстояния начинается и где мир полностью скрыт.
pub const FOG_START: f32 = 70.0;
pub const FOG_END: f32 = 230.0;

#[derive(Resource)]
pub struct DayCycle {
    /// Секунды от начала суток (рассвета).
    pub time: f32,
    /// Множитель скорости времени (1 — обычная).
    pub speed: f32,
    /// Время стоит (/tick freeze).
    pub frozen: bool,
    /// `/gamerule doDaylightCycle false`: солнце стоит, но мир живёт (`ticking` не трогает).
    pub halt: bool,
    /// Сколько игровых секунд ещё промотать быстро (/tick run).
    pub run: f32,
    /// Сколько прыгнуть в следующем кадре (/tick step).
    pub step: f32,
    /// Сколько игровых секунд прошло за этот кадр (костры, печи).
    pub dt: f32,
}

/// Во столько раз быстрее идёт время при /tick run: сутки за 30 секунд.
const RUN_SPEED: f32 = 60.0;

impl DayCycle {
    fn advance(&mut self, real: f32) -> f32 {
        let flow = if self.run > 0.0 {
            let d = (real * RUN_SPEED).min(self.run);
            self.run -= d;
            d
        } else if self.frozen || self.halt {
            0.0
        } else {
            real * self.speed
        };
        flow + std::mem::take(&mut self.step)
    }

    /// Другой мир: время идёт как обычно.
    pub fn reset_flow(&mut self) {
        self.frozen = false;
        self.run = 0.0;
        self.step = 0.0;
    }
}

/// Небо главного меню: свои быстрые сутки за `MENU_SECS`. Время мира (`DayCycle`) при этом не
/// трогается. Начинаются с того времени, что было в мире, поэтому выход в меню без скачка света.
#[derive(Resource, Default, Debug)]
pub struct MenuSky {
    on: bool,
    /// Время суток меню; None — взять у мира.
    time: Option<f32>,
}

/// Сутки в меню, с: закат и рассвет видно, но свет не мечется.
const MENU_SECS: f32 = 240.0;

impl MenuSky {
    /// Открыто меню (без мира за ним) или уже нет.
    pub fn set_if_changed(&mut self, on: bool) {
        if self.on != on {
            *self = Self { on, time: None };
        }
    }

    /// Время суток для неба: меню — своё, иначе время мира.
    fn step(&mut self, world: f32, dt: f32) -> f32 {
        if !self.on {
            return world;
        }
        let t = self.time.map_or(world, |t| (t + dt * CYCLE_SECS / MENU_SECS).rem_euclid(CYCLE_SECS));
        self.time = Some(t);
        t
    }
}

/// Время мира идёт (для животных и прочего живого).
pub fn ticking(cycle: Res<DayCycle>) -> bool {
    !cycle.frozen || cycle.run > 0.0
}

/// Окраска неба зоной (Дюны): верх и горизонт днём, сила 0..1. Пишет зона, применяет `advance_time`.
#[derive(Resource, Default, Clone, Copy)]
pub struct SkyTint {
    pub amount: f32,
    pub top: [f32; 3],
    pub horizon: [f32; 3],
}

impl SkyTint {
    /// Небо с окраской: днём — цвет зоны, ночью темнее, закатные краски слабее.
    pub fn apply(&self, s: &mut SkyState) {
        if self.amount <= 0.0 {
            return;
        }
        let k = 0.12 + 0.88 * s.day;
        let dim = |c: [f32; 3]| [c[0] * k, c[1] * k, c[2] * k];
        s.top = mix3(s.top, dim(self.top), self.amount);
        s.horizon = mix3(s.horizon, dim(self.horizon), self.amount);
        s.sunset *= 1.0 - 0.6 * self.amount;
        s.stars *= 1.0 - 0.5 * self.amount;
    }
}

/// Состояние неба на этот кадр. Его читают все системы неба.
#[derive(Resource, Default, Clone)]
pub struct SkyState {
    pub sun_dir: Vec3,
    pub moon_dir: Vec3,
    /// Высота солнца: 1 в зените, 0 на горизонте, ниже нуля ночью.
    pub sun_height: f32,
    /// 1 днём, 0 ночью.
    pub day: f32,
    /// Сила закатных и рассветных красок.
    pub sunset: f32,
    /// Видимость звёзд.
    pub stars: f32,
    pub top: [f32; 3],
    pub horizon: [f32; 3],
    /// Насколько пасмурно, 0..1 (`weather`).
    pub overcast: f32,
}

impl SkyState {
    /// Кто светит (солнце или луна) и насколько, 0..1. Светило меняется в полной темноте: раньше
    /// солнце гасло, а луна вспыхивала за один кадр, и тени прыгали на другую сторону.
    pub fn light(&self) -> (Vec3, f32) {
        if self.sun_height > -0.05 {
            (self.sun_dir, smoothstep(-0.05, 0.06, self.sun_height))
        } else {
            (self.moon_dir, smoothstep(0.05, 0.16, -self.sun_height))
        }
    }
}

pub struct SkyPlugin;

impl Plugin for SkyPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(DayCycle {
            time: START_TIME,
            speed: 1.0,
            frozen: false,
            halt: false,
            run: 0.0,
            step: 0.0,
            dt: 0.0,
        })
        .insert_resource(sky_state(START_TIME))
        .init_resource::<SkyTint>()
        .init_resource::<MenuSky>()
        .init_resource::<weather::Weather>()
        .init_resource::<comet::CometNow>()
        .add_plugins(MaterialPlugin::<celestial::StarMaterial>::default())
        .insert_resource(ClearColor(HORIZON_COLOR))
        .insert_resource(GlobalAmbientLight {
            color: Color::srgb(0.75, 0.85, 1.0),
            brightness: 600.0,
            ..default()
        })
        .add_systems(
            Startup,
            (spawn_light, dome::spawn, clouds::spawn, celestial::spawn, comet::spawn),
        )
        .add_systems(
            Update,
            (
                advance_time,
                (
                    apply_light,
                    dome::recolor,
                    clouds::update,
                    celestial::update,
                    comet::update,
                ),
            )
                .chain(),
        )
        .add_systems(Update, weather::command.before(advance_time).run_if(on_message::<crate::chat::ChatCommand>))
        .add_systems(PostUpdate, dome::follow_camera);
    }
}

/// Солнце или луна: единственный направленный свет с тенями.
#[derive(Component)]
pub struct SkyLight;

/// Рассеянный свет с направлением, без теней: раньше его целиком давал ровный ambient, и в тени
/// форма предметов пропадала. Часть ambient отдана двум слабым источникам.
#[derive(Component, Clone, Copy, PartialEq)]
enum Fill {
    /// Небо сверху.
    Sky,
    /// Отсвет земли: снизу и со стороны, противоположной солнцу.
    Ground,
}

/// Сколько ambient остаётся ровным.
const FLAT: f32 = 0.74;
/// Яркость 1 ambient — это столько люкс направленного света.
const AMBIENT_LUX: f32 = std::f32::consts::PI;

fn spawn_light(mut commands: Commands) {
    commands.spawn((
        SkyLight,
        // Тени от солнца как у референса: мягкие, синевато-серые (их подсвечивает голубой ambient).
        DirectionalLight {
            color: Color::srgb(1.0, 0.96, 0.88),
            illuminance: 9000.0,
            shadow_maps_enabled: true,
            ..default()
        },
        bevy::light::CascadeShadowConfigBuilder {
            // Два каскада до 120 м: каскады считаются и для камеры отражений, третий давал
            // заметную нагрузку, а дальние тени всё равно тонут в дымке.
            // Вдали пиксели крупные (`pixel_near`), второго каскада хватает и на 120 м.
            num_cascades: 2,
            first_cascade_far_bound: 18.0,
            maximum_distance: 120.0,
            overlap_proportion: 0.3,
            ..default()
        }
        .build(),
        Transform::default(),
    ));
    for fill in [Fill::Sky, Fill::Ground] {
        commands.spawn((
            fill,
            DirectionalLight { illuminance: 0.0, shadow_maps_enabled: false, ..default() },
            // Руку рисует своя камера: ей нужна та же добавка, раз ambient стал слабее.
            bevy::camera::visibility::RenderLayers::from_layers(&[0, crate::viewmodel::VIEWMODEL_LAYER]),
            Transform::default(),
        ));
    }
}

fn ambient_rgb(c: Color) -> [f32; 3] {
    let s = c.to_srgba();
    [s.red, s.green, s.blue]
}

pub fn mix3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

/// Цвет sRGB в линейный RGBA для атрибута вершин.
pub fn linear(c: [f32; 3]) -> [f32; 4] {
    Color::srgb(c[0], c[1], c[2]).to_linear().to_f32_array()
}

pub fn srgb(c: [f32; 3]) -> Color {
    Color::srgb(c[0], c[1], c[2])
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Направление на солнце по углу на его круге (0 восход на востоке, PI закат).
fn orbit_dir(angle: f32) -> Vec3 {
    Vec3::new(angle.cos(), angle.sin() * 0.92, 0.38).normalize()
}

/// Чистая функция: время суток -> состояние неба.
pub fn sky_state(time: f32) -> SkyState {
    let t = time.rem_euclid(CYCLE_SECS);
    // Днём солнце проходит половину круга за DAY_SECS, ночью вторую половину за NIGHT_SECS.
    let angle = if t < DAY_SECS {
        t / DAY_SECS * std::f32::consts::PI
    } else {
        std::f32::consts::PI * (1.0 + (t - DAY_SECS) / NIGHT_SECS)
    };
    let sun_dir = orbit_dir(angle);
    let moon_dir = Vec3::new(-sun_dir.x, -sun_dir.y, sun_dir.z).normalize();
    let h = angle.sin();

    let day = smoothstep(-0.08, 0.3, h);
    let sunset = (1.0 - (h - 0.02).abs() / 0.22).clamp(0.0, 1.0);
    let stars = 1.0 - smoothstep(-0.15, 0.05, h);

    const DAY_TOP: [f32; 3] = [0.26, 0.58, 1.0];
    const DAY_HORIZON: [f32; 3] = [0.78, 0.92, 1.0];
    const SUNSET_TOP: [f32; 3] = [0.32, 0.36, 0.72];
    const SUNSET_HORIZON: [f32; 3] = [1.0, 0.62, 0.42];
    const NIGHT_TOP: [f32; 3] = [0.02, 0.03, 0.09];
    const NIGHT_HORIZON: [f32; 3] = [0.07, 0.09, 0.21];

    let top = mix3(mix3(NIGHT_TOP, DAY_TOP, day), SUNSET_TOP, sunset * 0.4);
    let horizon = mix3(
        mix3(NIGHT_HORIZON, DAY_HORIZON, day),
        SUNSET_HORIZON,
        sunset * 0.85,
    );

    SkyState {
        sun_dir,
        moon_dir,
        sun_height: h,
        day,
        sunset,
        stars,
        top,
        horizon,
        overcast: 0.0,
    }
}

fn advance_time(time: Res<Time>, mut cycle: ResMut<DayCycle>, mut state: ResMut<SkyState>, tint: Res<SkyTint>, mut menu: ResMut<MenuSky>, mut weather: ResMut<weather::Weather>) {
    cycle.dt = cycle.advance(time.delta_secs());
    cycle.time = (cycle.time + cycle.dt).rem_euclid(CYCLE_SECS);
    *state = sky_state(menu.step(cycle.time, time.delta_secs()));
    weather.step(time.delta_secs());
    weather.apply(&mut state);
    tint.apply(&mut state);
}

#[allow(clippy::type_complexity)]
fn apply_light(
    state: Res<SkyState>,
    mut clear: ResMut<ClearColor>,
    mut ambient: ResMut<GlobalAmbientLight>,
    mut light: Query<(&mut DirectionalLight, &mut Transform), (With<SkyLight>, Without<Fill>)>,
    mut fills: Query<(&Fill, &mut DirectionalLight, &mut Transform), Without<SkyLight>>,
    mut fog: Query<&mut DistanceFog>,
    tint: Res<SkyTint>,
) {
    let horizon = srgb(state.horizon);
    clear.0 = horizon;
    for mut f in &mut fog {
        f.color = horizon;
    }

    // Днём ambient голубоватый: тени на песке синевато-серые, а не чёрные.
    // В ясный день рассеянного света меньше: тени от солнца видно сразу.
    ambient.brightness = 120.0 + 390.0 * state.day * (1.0 + 0.35 * state.overcast);
    ambient.color = srgb(mix3([0.45, 0.55, 1.0], [0.72, 0.82, 1.0], state.day));
    if tint.amount > 0.0 {
        // Пыльный воздух: свет желтоватый, а не голубой.
        let warm = mix3(ambient_rgb(ambient.color), tint.horizon, tint.amount * 0.7);
        ambient.color = srgb(warm);
    }

    // На закате тени лиловые, а не серые.
    ambient.color = ambient.color.mix(&Color::srgb(0.80, 0.62, 0.95), 0.45 * state.sunset * (1.0 - tint.amount));

    let total = ambient.brightness;
    ambient.brightness = total * FLAT;
    let lux = total * (1.0 - FLAT) * AMBIENT_LUX;
    let sun = state.light().0;
    for (fill, mut l, mut tf) in &mut fills {
        let (dir, k, color) = match fill {
            Fill::Sky => (Vec3::new(-sun.x * 0.25, 1.0, -sun.z * 0.25), 1.25, srgb(mix3(state.top, [1.0; 3], 0.55))),
            Fill::Ground => (Vec3::new(-sun.x, -0.6, -sun.z), 0.8, srgb(mix3([0.62, 0.66, 1.0], [1.0, 0.86, 0.66], state.day))),
        };
        l.illuminance = lux * k;
        l.color = color;
        *tf = Transform::IDENTITY.looking_to(-dir.normalize(), Vec3::X);
    }

    let Ok((mut l, mut tf)) = light.single_mut() else {
        return;
    };
    // Днём светит солнце, ночью луна: слабым голубым светом.
    let (dir, illuminance, color) = if state.sun_height > -0.05 {
        let warm = mix3([1.0, 0.97, 0.90], [1.0, 0.62, 0.34], state.sunset);
        (state.sun_dir, 400.0 + 6600.0 * state.day, warm)
    } else {
        (state.moon_dir, 700.0 * state.stars, [0.60, 0.70, 1.0])
    };
    let illuminance = illuminance * state.light().1 * (1.0 - 0.3 * tint.amount) * (1.0 - 0.5 * state.overcast);
    let color = mix3(color, [1.0, 0.88, 0.66], 0.5 * tint.amount);
    l.illuminance = illuminance;
    l.color = srgb(color);
    *tf = Transform::IDENTITY.looking_to(-dir, Vec3::Y);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn freeze_run_and_step() {
        let mut c = DayCycle { time: 0.0, speed: 1.0, frozen: true, halt: false, run: 0.0, step: 0.0, dt: 0.0 };
        assert_eq!(c.advance(0.1), 0.0);
        c.step = 1800.0;
        assert_eq!((c.advance(0.1), c.advance(0.1)), (1800.0, 0.0), "прыжок один раз");
        c.run = 10.0;
        let total: f32 = (0..10).map(|_| c.advance(0.1)).sum();
        assert!((total - 10.0).abs() < 1e-3, "промотка ровно на столько, потом снова стоит");
    }

    #[test]
    fn noon_is_bright_and_midnight_is_dark() {
        let noon = sky_state(DAY_SECS * 0.5);
        assert!(noon.day > 0.99 && noon.stars < 0.01);
        let midnight = sky_state(DAY_SECS + NIGHT_SECS * 0.5);
        assert!(midnight.day < 0.01 && midnight.stars > 0.99);
    }

    #[test]
    fn day_is_twice_as_long_as_night() {
        assert!(sky_state(1.0).sun_height > 0.0);
        assert!(sky_state(DAY_SECS - 1.0).sun_height > 0.0);
        assert!(sky_state(DAY_SECS + 1.0).sun_height < 0.0);
        assert!(sky_state(CYCLE_SECS - 1.0).sun_height < 0.0);
    }

    #[test]
    fn light_never_jumps() {
        // Полный круг мелкими шагами: свет и краски меняются понемногу, тени не прыгают на свету.
        let mut last = sky_state(0.0);
        for i in 1..=(CYCLE_SECS as u32 * 2) {
            let s = sky_state(i as f32 * 0.5);
            let ((d0, k0), (d1, k1)) = (last.light(), s.light());
            assert!((k1 - k0).abs() < 0.05, "{i}: {k0} -> {k1}");
            assert!(d0.dot(d1) > 0.99 || k0.max(k1) < 0.02, "{i}: светило сменилось на свету");
            assert!((s.top[2] - last.top[2]).abs() < 0.02 && (s.horizon[0] - last.horizon[0]).abs() < 0.02);
            last = s;
        }
    }

    #[test]
    fn menu_sky_runs_alone_and_starts_from_the_world() {
        let mut m = MenuSky::default();
        assert_eq!(m.step(300.0, 1.0), 300.0, "в мире — время мира");
        m.set_if_changed(true);
        assert_eq!(m.step(300.0, 1.0), 300.0, "вход в меню без скачка");
        let per_sec = CYCLE_SECS / MENU_SECS;
        assert!((m.step(300.0, 1.0) - 300.0 - per_sec).abs() < 1e-3);
        m.set_if_changed(false);
        assert_eq!(m.step(900.0, 1.0), 900.0);
    }

    #[test]
    fn sunset_colors_only_near_horizon() {
        assert!(sky_state(DAY_SECS * 0.5).sunset < 0.01);
        assert!(sky_state(DAY_SECS).sunset > 0.9);
    }
}
