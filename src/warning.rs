//! Предупреждение об эпилепсии при самом первом запуске (просьба пользователя 2026-11-29).
//!
//! Чёрный экран, красный текст, внизу кнопка Proceed (или Enter / пробел). Заставка (`intro`)
//! и музыка меню ждут, пока игрок не нажмёт Proceed. После нажатия в папке сохранений
//! появляется файл `epilepsy_warning_seen`, и экран больше никогда не показывается.
//! Пока экран висит, играет обычный белый шум (`WhiteNoise`, бесконечный источник звука в коде, без файла).
//! Курсор на этом экране красный, крупными пикселями (`cursor`).
//! В режиме снимков не показывается; `DREAMORE_WARNING=1` — показать принудительно.
//!
//! Вид (правки 2026-12-11): пиксельный шрифт Monocraft (OFL, «как в Майнкрафте»), текст медленно
//! дрейфует и покачивается, как лого и название в конце титров, но слабее. Кнопка под курсором
//! светится и увеличивается. После нажатия (`OUT`): кнопка дёргается → текст сильно вытягивается
//! по Y вверх и вниз, ширина та же, буквы становятся полосами «штрихкода» → чуть наклоняется
//! влево → немного оседает по Y (не до исходного) → экран чернеет → заставка.
//! `DREAMORE_WARNING_AT=сек` — для снимков: кадр анимации через столько секунд после нажатия.

use crate::save::{Launch, Start};
use crate::style::Fonts;
use bevy::input::InputSystems;
use bevy::prelude::*;
use bevy::ui::{FocusPolicy, RelativeCursorPosition};

const SEEN_FILE: &str = "epilepsy_warning_seen";
pub const RED: Color = Color::srgb(0.90, 0.08, 0.08);
/// Громкость белого шума (0..1). Правки 2026-12-12c: «сильно тише» (было 0,12); Part 4.3 — ещё тише (было 0,03);
/// 2026-12-17 — снова намного тише (было 0,018).
const NOISE_VOLUME: f32 = 0.004;
const RED_DARK: Color = Color::srgb(0.30, 0.0, 0.0);
/// Шрифт экрана: пиксельный Monocraft (OFL, `assets/fonts/Monocraft-OFL.txt`).
const FONT: &[u8] = include_bytes!("../assets/fonts/Monocraft.ttf");
/// Дрейф и покачивание текста: как в конце титров (`sector::ending`), но вдвое слабее.
const DRIFT: Vec2 = Vec2::new(8.0, 5.0);
const DRIFT_PERIOD: Vec2 = Vec2::new(9.1, 6.4);
const SWAY_DEG: f32 = 1.6;
const SWAY_PERIOD: f32 = 7.3;
/// Кнопка под курсором.
const HOVER_SCALE: f32 = 1.12;

/// Шаги после нажатия, секунды от нажатия, каждый — мгновенный скачок: конец рывка кнопки и
/// растяжение, наклон, оседание, экран чёрный, заставка.
const OUT: [f32; 5] = [0.06, 0.12, 0.18, 0.26, 0.40];
/// Во сколько раз текст вытягивается по Y, и где останавливается после оседания.
const STRETCH: f32 = 3.0;
const SETTLE: f32 = 2.3;
/// Наклон влево, градусы.
const TILT_DEG: f32 = 2.0;

/// Нужно ли показать предупреждение при этом запуске.
pub fn needed(launch: &Launch) -> bool {
    if std::env::var_os("DREAMORE_WARNING").is_some() {
        return true;
    }
    let shot = std::env::var_os("DREAMORE_SHOT").is_some() || std::env::var_os("DREAMORE_NO_INTRO").is_some();
    launch.start == Start::Menu && !shot && !crate::save::root().join(SEEN_FILE).exists()
}

/// Пока предупреждение не принято. `ui` — экран уже построен.
#[derive(Resource)]
pub struct Pending {
    ui: bool,
    /// Когда нажали Proceed (секунды): дальше идёт анимация ухода.
    pressed: Option<f32>,
}

/// Текст целиком (дрейф, штрихкод, наклон).
#[derive(Component)]
struct TextBlock;

/// Чёрная шторка поверх всего (последний шаг).
#[derive(Component)]
struct Curtain;

#[derive(Component)]
struct WarningRoot;

#[derive(Component)]
#[require(crate::cursor::Clickable)]
pub struct ProceedButton;

#[derive(Component)]
struct Noise;

/// Белый шум: бесконечный звук из равномерных случайных отсчётов (xorshift), 44,1 кГц, моно.
#[derive(Asset, TypePath, Clone, Default)]
struct WhiteNoise;

struct NoiseSource(u32);

impl Iterator for NoiseSource {
    type Item = bevy::audio::Sample;
    fn next(&mut self) -> Option<Self::Item> {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        Some((x as f32 / u32::MAX as f32) * 2.0 - 1.0)
    }
}

impl bevy::audio::Source for NoiseSource {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> bevy::audio::ChannelCount {
        bevy::audio::ChannelCount::MIN
    }
    fn sample_rate(&self) -> bevy::audio::SampleRate {
        bevy::audio::SampleRate::new(44_100).unwrap_or(bevy::audio::SampleRate::MIN)
    }
    fn total_duration(&self) -> Option<std::time::Duration> {
        None
    }
}

impl bevy::audio::Decodable for WhiteNoise {
    type Decoder = NoiseSource;
    fn decoder(&self) -> NoiseSource {
        NoiseSource(0x9E37_79B9)
    }
}

pub struct WarningPlugin;

impl Plugin for WarningPlugin {
    fn build(&self, app: &mut App) {
        use bevy::audio::AddAudioSource;
        app.add_audio_source::<WhiteNoise>()
            .add_systems(Startup, setup)
            .add_systems(PreUpdate, input.after(InputSystems).before(bevy::ui::UiSystems::Focus))
            .add_systems(Update, (spawn_ui, animate, proceed).chain().run_if(resource_exists::<Pending>));
    }
}

fn setup(mut commands: Commands, launch: Res<Launch>, mut gate: ResMut<crate::intro::MusicGate>) {
    if needed(&launch) {
        gate.hold = true;
        commands.insert_resource(Pending { ui: false, pressed: None });
    }
}

fn spawn_ui(mut commands: Commands, mut pending: ResMut<Pending>, fonts: Option<Res<Fonts>>, mut font_assets: ResMut<Assets<Font>>, mut sources: ResMut<Assets<WhiteNoise>>) {
    if pending.ui {
        return;
    }
    if fonts.is_none() {
        return;
    }
    pending.ui = true;
    let font = font_assets.add(Font::from_bytes(FONT.to_vec()));
    let px = |size: f32| crate::style::pixel_text(font.clone(), size);
    let noise = sources.add(WhiteNoise);
    commands.spawn((
        Noise,
        AudioPlayer::<WhiteNoise>(noise),
        PlaybackSettings { mode: bevy::audio::PlaybackMode::Once, volume: bevy::audio::Volume::Linear(NOISE_VOLUME), ..default() },
    ));
    let center = TextLayout::justify(Justify::Center);
    commands
        .spawn((
            WarningRoot,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                padding: UiRect::all(Val::Percent(6.0)),
                row_gap: Val::Px(22.0),
                ..default()
            },
            BackgroundColor(Color::BLACK),
            GlobalZIndex(i32::MAX),
            FocusPolicy::Block,
        ))
        .with_children(|p| {
            p.spawn((
                TextBlock,
                UiTransform::default(),
                Node { flex_direction: FlexDirection::Column, align_items: AlignItems::Center, row_gap: Val::Px(22.0), ..default() },
            ))
            .with_children(|p| {
                p.spawn((Text::new("WARNING"), px(64.0), TextColor(RED), center));
                p.spawn((Text::new("PHOTOSENSITIVE EPILEPSY"), px(30.0), TextColor(RED), center));
                p.spawn((
                    Text::new(
                        "This game contains flashing lights, bright colors and screen effects\n\
                         that may trigger seizures in people with photosensitive epilepsy.\n\n\
                         If you or anyone in your family has a history of epilepsy,\n\
                         consult a doctor before playing.\n\
                         Stop playing immediately if you feel dizzy or unwell.",
                    ),
                    px(21.0),
                    TextColor(RED),
                    center,
                    Node { margin: UiRect::vertical(Val::Px(12.0)), ..default() },
                ));
            });
            // Кнопка внизу экрана, по центру.
            p.spawn(Node {
                position_type: PositionType::Absolute,
                bottom: Val::Percent(9.0),
                left: Val::Px(0.0),
                right: Val::Px(0.0),
                justify_content: JustifyContent::Center,
                ..default()
            })
            .with_children(|row| {
                row.spawn((
                    ProceedButton,
                    RelativeCursorPosition::default(),
                    UiTransform::default(),
                    Node { padding: UiRect::axes(Val::Px(48.0), Val::Px(12.0)), border: UiRect::all(Val::Px(3.0)), ..default() },
                    BorderColor::all(RED),
                    BackgroundColor(Color::BLACK),
                    BoxShadow::new(Color::NONE, Val::Px(0.0), Val::Px(0.0), Val::Px(0.0), Val::Px(26.0)),
                ))
                .with_children(|b| {
                    b.spawn((Text::new("PROCEED"), px(26.0), TextColor(RED)));
                });
            });
            // Шторка: прозрачная, на последнем шаге чернеет поверх текста и кнопки.
            p.spawn((
                Curtain,
                Node { position_type: PositionType::Absolute, left: Val::Px(0.0), right: Val::Px(0.0), top: Val::Px(0.0), bottom: Val::Px(0.0), ..default() },
                BackgroundColor(Color::NONE),
                Pickable::IGNORE,
            ));
        });
}

/// Ввод до меню не доходит (меню ловит клики по положению курсора, а не по фокусу).
/// Клик по Proceed, Enter или пробел — принять.
pub fn input(
    time: Res<Time>,
    pending: Option<ResMut<Pending>>,
    button: Query<&RelativeCursorPosition, With<ProceedButton>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
) {
    let Some(mut pending) = pending else { return };
    let click = mouse.just_pressed(MouseButton::Left) && button.iter().any(|c| c.cursor_over());
    if (click || keys.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter, KeyCode::Space])) && pending.pressed.is_none() {
        pending.pressed = Some(time.elapsed_secs());
    }
    keys.reset_all();
    mouse.reset_all();
}

fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Вид текста через `u` секунд после нажатия: (растяжение по Y, наклон в градусах, чернота 0..1).
fn out_at(u: f32) -> (f32, f32, f32) {
    // Без плавности (правки 2026-12-11, раунд 2: «резко, без easing»): каждый шаг — мгновенный
    // скачок в свой момент, между шагами кадр стоит.
    // OUT: растяжение, наклон, оседание, чернота, заставка.
    let [stretch, tilt, settle, black, _] = OUT;
    let y = if u < stretch {
        1.0
    } else if u < settle {
        STRETCH
    } else {
        SETTLE
    };
    let deg = if u < tilt { 0.0 } else { TILT_DEG };
    let dark = if u < black { 0.0 } else { 1.0 };
    (y, deg, dark)
}

/// Дрейф текста, кнопка под курсором (свечение и рост), рывок кнопки и уход текста «штрихкодом».
#[allow(clippy::type_complexity)]
fn animate(
    time: Res<Time>,
    pending: Res<Pending>,
    mut block: Query<&mut UiTransform, (With<TextBlock>, Without<ProceedButton>)>,
    mut button: Query<(&RelativeCursorPosition, &mut UiTransform, &mut BackgroundColor, &mut BoxShadow), (With<ProceedButton>, Without<TextBlock>)>,
    mut curtain: Query<&mut BackgroundColor, (With<Curtain>, Without<ProceedButton>)>,
    mut grow: Local<f32>,
) {
    let t = time.elapsed_secs();
    let tau = std::f32::consts::TAU;
    let ramp = smooth(t / 2.0);
    let drift = Vec2::new((t * tau / DRIFT_PERIOD.x).sin() * DRIFT.x, (t * tau / DRIFT_PERIOD.y).sin() * DRIFT.y) * ramp;
    let sway = (t * tau / SWAY_PERIOD).sin() * SWAY_DEG * ramp;
    // Снимок: `DREAMORE_WARNING_AT` держит кадр анимации ухода.
    let u = std::env::var("DREAMORE_WARNING_AT").ok().and_then(|s| s.parse::<f32>().ok()).or(pending.pressed.map(|p| t - p));
    let (stretch, tilt, dark) = u.map_or((1.0, 0.0, 0.0), out_at);
    if let Ok(mut tf) = block.single_mut() {
        tf.translation = Val2::px(drift.x, drift.y);
        // Наклон влево — против часовой стрелки (в UI угол растёт по часовой).
        tf.rotation = Rot2::degrees(sway - tilt);
        tf.scale = Vec2::new(1.0, stretch);
    }
    if let Ok((cursor, mut tf, mut bg, mut shadow)) = button.single_mut() {
        let over = cursor.cursor_over() || u.is_some();
        let target = if over { 1.0 } else { 0.0 };
        *grow = target;
        let mut scale = 1.0 + (HOVER_SCALE - 1.0) * *grow;
        let mut shift = 0.0;
        // Рывок: два резких кадра — сжалась и вбок, потом в другую сторону.
        if let Some(u) = u.filter(|u| *u < OUT[0]) {
            let first = u < OUT[0] * 0.5;
            scale *= if first { 0.86 } else { 0.94 };
            shift = if first { 10.0 } else { -6.0 };
        }
        tf.scale = Vec2::splat(scale);
        tf.translation = Val2::px(shift, 0.0);
        let want = if over { RED_DARK } else { Color::BLACK };
        bg.set_if_neq(BackgroundColor(want));
        if let Some(s) = shadow.0.first_mut() {
            s.color = RED.with_alpha(0.75 * *grow);
            s.spread_radius = Val::Px(2.0 + 4.0 * *grow);
        }
    }
    if let Ok(mut c) = curtain.single_mut() {
        c.set_if_neq(BackgroundColor(Color::BLACK.with_alpha(dark)));
    }
}

/// Принято: запомнить навсегда, убрать экран и запустить обычную заставку.
#[allow(clippy::type_complexity)]
fn proceed(
    mut commands: Commands,
    time: Res<Time>,
    pending: Res<Pending>,
    roots: Query<Entity, Or<(With<WarningRoot>, With<Noise>)>>,
    assets: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
    mut gate: ResMut<crate::intro::MusicGate>,
) {
    let at = std::env::var_os("DREAMORE_WARNING_AT").is_some();
    if at || !pending.pressed.is_some_and(|p| time.elapsed_secs() - p >= OUT[4]) {
        return;
    }
    let dir = crate::save::root();
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join(SEEN_FILE), "1\n");
    for e in &roots {
        commands.entity(e).try_despawn();
    }
    commands.remove_resource::<Pending>();
    crate::intro::play(&mut commands, &assets, &mut images, &mut gate);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn out_animation_stretches_tilts_settles_and_goes_black() {
        assert_eq!(out_at(0.0), (1.0, 0.0, 0.0));
        assert_eq!(out_at(OUT[0] + 0.01), (STRETCH, 0.0, 0.0), "растянулся резко");
        assert_eq!(out_at(OUT[1] + 0.01), (STRETCH, TILT_DEG, 0.0), "наклонился резко");
        let (y, _, dark) = out_at(OUT[2] + 0.01);
        assert!(y == SETTLE && y > 1.0 && dark == 0.0, "осел, но не до исходного");
        assert_eq!(out_at(OUT[3] + 0.01).2, 1.0);
    }

    #[test]
    fn noise_is_loud_and_centered() {
        let samples: Vec<f32> = NoiseSource(0x9E37_79B9).take(88_200).collect();
        let mean = samples.iter().sum::<f32>() / samples.len() as f32;
        let rms = (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt();
        assert!(samples.iter().all(|s| (-1.0..=1.0).contains(s)));
        assert!(mean.abs() < 0.02 && rms > 0.5, "mean {mean} rms {rms}");
    }
}
