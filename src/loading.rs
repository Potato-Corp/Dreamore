//! Экран загрузки при входе в сохранённый мир и при выходе в главное меню (Prerelease Patch, п. 4).
//!
//! Раньше вход в тот же мир шёл без загрузки: экран сразу переключался, секунду было видно пустое
//! небо с интерфейсом, потом мир появлялся рывком; выход в меню — так же. Теперь:
//! - затемнение плавно появляется (`FADE_IN`), и только потом выполняется команда (`save::apply_cmd`
//!   держит её в `Busy`, пока `fading_in`);
//! - экран держится, пока сохранение не применено и все чанки вокруг игрока (или камеры меню)
//!   ближе `READY_DIST` не встали на место, но не меньше `MIN_SHOW`;
//! - затемнение плавно уходит (`FADE_OUT`).
//! Темнеет и светлеет экран пикселями, как при появлении в мире (`death_system::dissolve_alpha`), а поверх
//! лежит экран терминала с тем же зерном, только синий (`term_fx`, правка 2026-12-16).
//! Создание мира идёт через терминал (`death_system`), здесь его нет.
//! Время — настоящее (`Time<Real>`): пауза и подвисания на него не влияют.

use crate::death_system::{DISSOLVE, WAKE_BLACK, dissolve_alpha, pixel_image};
use crate::player::Player;
use crate::save::{Busy, Command, PendingLoad};
use crate::style::Fonts;
use bevy::prelude::*;

const FADE_IN: f32 = 0.55;
/// Как у появления в мире.
const FADE_OUT: f32 = WAKE_BLACK;
/// Не короче (иначе мелькнёт).
const MIN_SHOW: f32 = 0.5;
/// Не дольше: если что-то не грузится, всё равно открыть мир.
const MAX_WAIT: f32 = 20.0;
/// Сколько метров вокруг должно быть построено.
const READY_DIST: f32 = 140.0;
const BG: Color = Color::srgb(0.01, 0.03, 0.09);
/// Свет синего экрана: им окрашены зерно и блик стекла.
pub const GLOW: Color = Color::srgb(0.30, 0.55, 1.0);
const INK: Color = Color::srgb(0.72, 0.85, 1.0);
/// Над интерфейсом и паузой, под терминалом смерти (10 000).
const Z: i32 = 9_000;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum Phase {
    #[default]
    Off,
    In,
    Wait,
    Out,
}

#[derive(Resource, Default)]
pub struct Loading {
    phase: Phase,
    /// Секунды в текущей фазе.
    t: f32,
    /// Секунды с начала затемнения.
    total: f32,
    label: &'static str,
    /// Команда — вход в мир (не выход в меню): в конце камера поднимается (`DeathState::arrive_from_load`).
    to_world: bool,
}

impl Loading {
    pub fn active(&self) -> bool {
        self.phase != Phase::Off
    }

    /// Экран ещё темнеет: команду входа или выхода пока не выполнять (`save::apply_cmd`).
    pub fn fading_in(&self) -> bool {
        self.phase == Phase::In
    }

    /// Начать затемнение перед командой. Ложь — уже идёт.
    pub fn begin(&mut self, cmd: &Command) -> bool {
        if self.active() {
            return false;
        }
        self.label = match cmd {
            Command::ToTitle => "Сохраняем мир…",
            _ => "Загружаем мир…",
        };
        self.to_world = !matches!(cmd, Command::ToTitle);
        self.phase = Phase::In;
        self.t = 0.0;
        self.total = 0.0;
        true
    }

    /// Насколько экран закрыт (0..1).
    pub fn alpha(&self) -> f32 {
        let smooth = |x: f32| {
            let x = x.clamp(0.0, 1.0);
            x * x * (3.0 - 2.0 * x)
        };
        match self.phase {
            Phase::Off => 0.0,
            Phase::In => smooth(self.t / FADE_IN),
            Phase::Wait => 1.0,
            // Та же кривая, что у пробуждения (`black_alpha`).
            Phase::Out => (1.0 - (self.t / FADE_OUT).clamp(0.0, 1.0)).powi(2),
        }
    }

    /// Шаг времени. `ready` — мир построен вокруг, `waiting` — команда ещё не выполнена.
    fn advance(&mut self, dt: f32, waiting: bool, ready: bool) {
        self.t += dt;
        self.total += dt;
        match self.phase {
            Phase::Off => {}
            Phase::In if self.t >= FADE_IN => self.go(Phase::Wait),
            Phase::Wait if !waiting && (ready && self.total >= MIN_SHOW || self.total >= MAX_WAIT) => self.go(Phase::Out),
            Phase::Out if self.t >= FADE_OUT => self.go(Phase::Off),
            _ => {}
        }
    }

    fn go(&mut self, p: Phase) {
        self.phase = p;
        self.t = 0.0;
    }
}

pub struct LoadingPlugin;

impl Plugin for LoadingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Loading>().add_systems(Update, (drive, draw).chain());
    }
}

#[allow(clippy::too_many_arguments)]
fn drive(
    time: Res<Time<Real>>,
    mut loading: ResMut<Loading>,
    busy: Res<Busy>,
    pending: Res<PendingLoad>,
    stream: Res<crate::world::stream::Stream>,
    player: Query<&Transform, With<Player>>,
    screen: Res<crate::menu::Screen>,
    mut death: ResMut<crate::death_system::DeathState>,
) {
    if !loading.active() {
        return;
    }
    let waiting = busy.0.is_some() || pending.0.is_some();
    let ready = player.single().is_ok_and(|tf| stream.ready_around(tf.translation.xz(), READY_DIST));
    let was = loading.phase;
    loading.advance(time.delta_secs().min(0.1), waiting, ready);
    // Экран начал светлеть над миром — игрок появляется: камера поднимается снизу.
    if was == Phase::Wait && loading.phase == Phase::Out && loading.to_world && *screen == crate::menu::Screen::Playing {
        death.arrive_from_load();
    }
}

#[derive(Component)]
struct LoadingRoot;

#[derive(Component)]
struct LoadingText;

fn draw(
    mut commands: Commands,
    loading: Res<Loading>,
    fonts: Res<Fonts>,
    mut images: ResMut<Assets<Image>>,
    root: Query<(Entity, &ImageNode), With<LoadingRoot>>,
    mut text: Query<(&mut Text, &mut TextColor), With<LoadingText>>,
    mut drawn: Local<f32>,
) {
    if !loading.active() {
        for (e, _) in &root {
            commands.entity(e).despawn();
        }
        return;
    }
    let k = loading.alpha();
    let Ok((_, node)) = root.single() else {
        let [r, g, b, _] = BG.to_srgba().to_u8_array();
        let mut img = pixel_image(DISSOLVE.0, DISSOLVE.1, [r, g, b, 0].repeat((DISSOLVE.0 * DISSOLVE.1) as usize));
        cover(&mut img, k);
        *drawn = k;
        commands
            .spawn((
                LoadingRoot,
                Node {
                    position_type: PositionType::Absolute,
                    width: Val::Percent(100.0),
                    height: Val::Percent(100.0),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    ..default()
                },
                ImageNode { image: images.add(img), image_mode: NodeImageMode::Stretch, ..default() },
                GlobalZIndex(Z),
            ))
            .with_children(|r| {
                r.spawn((LoadingText, Text::new(loading.label), fonts.text(44.0), TextColor(INK.with_alpha(0.0))));
            });
        return;
    };
    if *drawn != k {
        *drawn = k;
        if let Some(mut img) = images.get_mut(&node.image) {
            cover(&mut img, k);
        }
    }
    // Надпись появляется, когда середина уже закрыта, и уходит первой: середина открывается раньше краёв.
    let a = ((k - 0.75) / 0.25).clamp(0.0, 1.0);
    for (mut t, mut c) in &mut text {
        if t.0 != loading.label {
            t.0 = loading.label.into();
        }
        c.set_if_neq(TextColor(INK.with_alpha(a)));
    }
}

/// Прозрачность клеток экрана, закрытого на `k`.
fn cover(img: &mut Image, k: f32) {
    if let Some(data) = img.data.as_mut() {
        for (i, c) in data.chunks_exact_mut(4).enumerate() {
            let i = i as u32;
            c[3] = (dissolve_alpha(i % DISSOLVE.0, i / DISSOLVE.0, k) * 255.0) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fades_in_waits_for_world_and_fades_out() {
        let mut l = Loading::default();
        assert!(l.begin(&Command::ToTitle));
        assert!(!l.begin(&Command::ToTitle), "второй раз не начинается");
        let step = |l: &mut Loading, secs: f32, waiting: bool, ready: bool| {
            for _ in 0..(secs * 60.0) as usize {
                l.advance(1.0 / 60.0, waiting, ready);
            }
        };
        assert_eq!(l.alpha(), 0.0, "начинается с прозрачного, без рывка");
        step(&mut l, FADE_IN + 0.05, true, false);
        assert_eq!(l.alpha(), 1.0);
        step(&mut l, 3.0, false, false);
        assert_eq!(l.phase, Phase::Wait, "мир не построен — ждём");
        step(&mut l, 0.05, false, true);
        assert_eq!(l.phase, Phase::Out);
        step(&mut l, FADE_OUT / 2.0, false, true);
        assert!((0.1..0.9).contains(&l.alpha()), "уходит плавно");
        step(&mut l, FADE_OUT, false, true);
        assert!(!l.active());
    }

    #[test]
    fn never_hangs_forever() {
        let mut l = Loading::default();
        l.begin(&Command::Load("w".into()));
        for _ in 0..((MAX_WAIT + FADE_IN + FADE_OUT + 1.0) * 60.0) as usize {
            l.advance(1.0 / 60.0, false, false);
        }
        assert!(!l.active());
    }
}
