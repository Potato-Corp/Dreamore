//! Вибрация игрока (по ней слепой Кевин находит добычу) и сейсмограф под миникартой.
//! Вибрация копится только в мёртвой зоне и только на песке: на камне и постройках игрок не слышен.

use super::kevin::KevinSignal;
use super::kevin::tuning as k;
use super::zone::{DeadZone, ZoneSystems};
use crate::death_system::DeathState;
use crate::menu::Screen;
use crate::player::{Exertion, Player};
use crate::save::Settings;
use crate::world::terrain;
use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::window::PrimaryWindow;

/// Как игрок двигается в этом кадре.
#[derive(Clone, Copy, Debug, Default)]
pub struct Motion {
    pub in_zone: bool,
    pub on_sand: bool,
    /// Стоит на земле (в прыжке и вплавь песок не трясётся и не затихает).
    pub grounded: bool,
    pub speed: f32,
    pub sprint: bool,
    pub crouch: bool,
}

/// Изменение вибрации в секунду.
pub fn rate(m: Motion) -> f32 {
    if !m.in_zone || !m.on_sand {
        return -k::VIB_STILL_DECAY;
    }
    if !m.grounded {
        return 0.0;
    }
    if m.speed < k::VIB_STILL_SPEED {
        -k::VIB_STILL_DECAY
    } else if m.crouch {
        k::VIB_CROUCH
    } else if m.speed < k::VIB_SLOW_SPEED {
        -k::VIB_SLOW_DECAY
    } else if m.sprint {
        k::VIB_SPRINT
    } else {
        k::VIB_WALK
    }
}

/// Шаг вибрации: скорость за `dt` плюс разовые толчки (приземление, удар, блок) — толчки только на песке зоны.
pub fn step(v: f32, dt: f32, m: Motion, kicks: f32) -> f32 {
    if !m.in_zone {
        return 0.0;
    }
    let kick = if m.on_sand { kicks } else { 0.0 };
    (v + rate(m) * dt + kick).clamp(0.0, k::VIB_MAX)
}

/// Стоит ли игрок прямо на песке Дюн (а не на камне, горе или постройке).
pub fn on_sand(feet: Vec3) -> bool {
    terrain::ground_at(feet.x, feet.z) == terrain::Ground::Sand && feet.y - terrain::surface_y(feet.x, feet.z) < k::VIB_OFF_SAND_LIFT
}

/// Вибрация игрока 0..1,5.
/// `on_sand` и `quiet_secs` читает Кевин.
#[derive(Resource, Default, Debug, Clone)]
pub struct Vibration {
    pub value: f32,
    /// Стоит на песке зоны (на камне и постройке Кевин его не найдёт).
    pub on_sand: bool,
    /// Сколько секунд вибрация держится на нуле (Кевин теряет след).
    pub quiet_secs: f32,
    was_grounded: bool,
    fall_speed: f32,
}

#[allow(clippy::too_many_arguments)]
fn vibrate(
    time: Res<Time>,
    (screen, death, zone): (Res<Screen>, Res<DeathState>, Res<DeadZone>),
    crouch: Res<crate::rules::Crouch>,
    exertion: Res<Exertion>,
    player: Query<(&Player, &Transform)>,
    mut impacts: MessageReader<crate::viewmodel::ToolImpact>,
    mut builds: MessageReader<crate::building::BuildSound>,
    mut vib: ResMut<Vibration>,
) {
    let (Ok((p, tf)), true) = (player.single(), *screen == Screen::Playing) else {
        impacts.clear();
        builds.clear();
        return;
    };
    if !death.alive() {
        impacts.clear();
        builds.clear();
        if vib.value != 0.0 {
            *vib = Vibration::default();
        }
        return;
    }
    let feet = tf.translation;
    let m = Motion {
        in_zone: zone.inside,
        on_sand: zone.inside && p.on_ground && !p.swimming && on_sand(feet),
        grounded: p.on_ground && !p.swimming,
        speed: p.velocity.xz().length(),
        sprint: exertion.sprinting,
        crouch: crouch.on,
    };
    let mut kicks = 0.0;
    // Приземление после прыжка или падения.
    if m.grounded && !vib.was_grounded && vib.fall_speed > 3.0 {
        kicks += k::VIB_LANDING;
    }
    for hit in impacts.read() {
        if hit.target_kind == crate::viewmodel::TargetKind::Ground
            && let Some(at) = hit.hit_point
            && terrain::ground_at(at.x, at.z) == terrain::Ground::Sand
        {
            kicks += k::VIB_DIG;
        }
    }
    for b in builds.read() {
        if b.placed {
            kicks += k::VIB_PLACE;
        }
    }
    let dt = time.delta_secs();
    let value = step(vib.value, dt, m, kicks);
    let quiet_secs = if value <= 0.0 { vib.quiet_secs + dt } else { 0.0 };
    *vib = Vibration { value, on_sand: m.on_sand, quiet_secs, was_grounded: m.grounded, fall_speed: (-p.velocity.y).max(0.0) };
}

// ---------- Сейсмограф ----------

/// Лента сейсмографа: отсчёты по кругу и сколько места она занимает под миникартой.
#[derive(Resource, Debug, Clone)]
pub struct SeismoStrip {
    /// Высота ленты с зазором, точек интерфейса: на столько ниже уходят шкалы HUD.
    pub reserved: f32,
    samples: [(f32, f32); k::SEISMO_W as usize],
    head: usize,
    acc: f32,
    rng: u32,
    image: Handle<Image>,
}

impl Default for SeismoStrip {
    fn default() -> Self {
        Self { reserved: 0.0, samples: [(0.0, 0.0); k::SEISMO_W as usize], head: 0, acc: 0.0, rng: 0x1234_5678, image: Handle::default() }
    }
}

impl SeismoStrip {
    fn noise(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        (self.rng >> 8) as f32 / (1u32 << 23) as f32 - 1.0
    }

    /// Новый отсчёт: отклонение −1..1 и его амплитуда (для цвета).
    fn push(&mut self, amp: f32) {
        let calm = 0.05 * self.noise();
        let v = (self.noise() * amp + calm).clamp(-1.0, 1.0);
        self.samples[self.head] = (v, amp);
        self.head = (self.head + 1) % self.samples.len();
    }
}

/// Амплитуда ленты: вибрация игрока или гул Кевина, что сильнее.
pub fn amplitude(vibration: f32, rumble: f32) -> f32 {
    (vibration / k::VIB_MAX).max(rumble).clamp(0.0, 1.0)
}

const BG: [u8; 4] = [0x05, 0x08, 0x05, 217];
const GREEN: [u8; 4] = [0x29, 0xCC, 0x52, 255];
const AMBER: [u8; 4] = [0xFF, 0xB0, 0x00, 255];
const RED: [u8; 4] = [0xFF, 0x3A, 0x26, 255];
const GRID: [u8; 4] = [0x0F, 0x2A, 0x16, 255];
const EDGE: [u8; 4] = [0x1E, 0x5C, 0x30, 255];

/// Картинка ленты: тёмный фон, рамка, средняя линия, след с самым старым отсчётом слева.
fn paint(strip: &SeismoStrip, attacking: bool, out: &mut [u8]) {
    let (w, h) = (k::SEISMO_W as usize, k::SEISMO_H as usize);
    let mid = (h / 2) as i32;
    let set = |out: &mut [u8], x: usize, y: usize, c: [u8; 4]| {
        let i = (y * w + x) * 4;
        out[i..i + 4].copy_from_slice(&c);
    };
    for y in 0..h {
        for x in 0..w {
            let edge = x == 0 || y == 0 || x == w - 1 || y == h - 1;
            let grid = y as i32 == mid || x % 17 == 0;
            set(out, x, y, if edge { EDGE } else if grid { GRID } else { BG });
        }
    }
    let half = (h as f32 - 3.0) * 0.5;
    let n = strip.samples.len();
    let mut prev: Option<i32> = None;
    for x in 1..w - 1 {
        let (v, amp) = strip.samples[(strip.head + x * n / w) % n];
        let y = (mid as f32 - v * half).round() as i32;
        let c = if attacking { RED } else if amp > k::SEISMO_AMBER_AT { AMBER } else { GREEN };
        let (a, b) = prev.map_or((y, y), |p| (p.min(y), p.max(y)));
        for yy in a..=b {
            set(out, x, yy.clamp(1, h as i32 - 2) as usize, c);
        }
        prev = Some(y);
    }
}

#[derive(Component)]
struct SeismoNode;

fn spawn(mut commands: Commands, mut images: ResMut<Assets<Image>>, mut strip: ResMut<SeismoStrip>) {
    let (w, h) = (k::SEISMO_W, k::SEISMO_H);
    let mut img = Image::new(
        Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        TextureDimension::D2,
        vec![0; (w * h * 4) as usize],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    img.sampler = ImageSampler::nearest();
    strip.image = images.add(img);
    commands.spawn((SeismoNode, Node { position_type: PositionType::Absolute, ..default() }, ImageNode::new(strip.image.clone()), GlobalZIndex(4), Pickable::IGNORE, Visibility::Hidden));
}

#[allow(clippy::too_many_arguments)]
fn draw(
    time: Res<Time>,
    (screen, death, zone, map_ui): (Res<Screen>, Res<DeathState>, Res<DeadZone>, Res<crate::map::MapUi>),
    (vib, signal, settings): (Res<Vibration>, Res<KevinSignal>, Res<Settings>),
    window: Query<&Window, With<PrimaryWindow>>,
    mut strip: ResMut<SeismoStrip>,
    mut images: ResMut<Assets<Image>>,
    mut node: Query<(&mut Node, &mut Visibility), With<SeismoNode>>,
) {
    let (Ok((mut n, mut vis)), Ok(w)) = (node.single_mut(), window.single()) else {
        return;
    };
    let on = zone.inside && *screen == Screen::Playing && death.alive() && !map_ui.busy();
    vis.set_if_neq(if on { Visibility::Inherited } else { Visibility::Hidden });
    let (top, right, _, art) = crate::map::below_caption(w, &settings);
    // Целый масштаб: лента шириной в половину рамки карты, пиксель ленты — 2 пикселя рисунка карты.
    let px = 2.0 * art;
    let (sw, sh) = (k::SEISMO_W as f32 * px, k::SEISMO_H as f32 * px);
    let reserved = if on { sh + 6.0 } else { 0.0 };
    if strip.reserved != reserved {
        strip.reserved = reserved;
    }
    if n.top != Val::Px(top) || n.right != Val::Px(right) || n.width != Val::Px(sw) {
        n.top = Val::Px(top);
        n.right = Val::Px(right);
        n.width = Val::Px(sw);
        n.height = Val::Px(sh);
    }
    if !on {
        return;
    }
    strip.acc += time.delta_secs();
    let tick = 1.0 / k::SEISMO_HZ;
    if strip.acc < tick {
        return;
    }
    let amp = amplitude(vib.value, signal.rumble);
    while strip.acc >= tick {
        strip.acc -= tick;
        strip.push(amp);
    }
    strip.acc = strip.acc.min(tick);
    if let Some(mut img) = images.get_mut(&strip.image)
        && let Some(d) = img.data.as_mut()
    {
        paint(&strip, signal.attacking, d);
    }
}

/// Вибрация посчитана (её читает Кевин).
#[derive(SystemSet, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct SeismoSystems;

pub fn plugin(app: &mut App) {
    app.init_resource::<Vibration>()
        .init_resource::<SeismoStrip>()
        .add_systems(Startup, spawn)
        .add_systems(Update, (vibrate.after(crate::player::PlayerSystems::Move).in_set(SeismoSystems), draw).chain().after(ZoneSystems));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn walk(speed: f32) -> Motion {
        Motion { in_zone: true, on_sand: true, grounded: true, speed, sprint: false, crouch: false }
    }

    fn run_for(secs: f32, m: Motion, from: f32) -> f32 {
        let mut v = from;
        let dt = 1.0 / 60.0;
        for _ in 0..(secs / dt).round() as usize {
            v = step(v, dt, m, 0.0);
        }
        v
    }

    #[test]
    fn rates_match_the_spec() {
        assert_eq!(rate(walk(4.0)), k::VIB_WALK);
        assert_eq!(rate(Motion { sprint: true, ..walk(8.0) }), k::VIB_SPRINT);
        assert_eq!(rate(Motion { crouch: true, ..walk(2.0) }), k::VIB_CROUCH);
        assert_eq!(rate(walk(0.0)), -k::VIB_STILL_DECAY);
        assert_eq!(rate(walk(1.0)), -k::VIB_SLOW_DECAY);
        // Бег ~2 с до порога слежки, ходьба — дольше 6 с.
        let t_sprint = k::VIB_TRACK_AT / k::VIB_SPRINT;
        assert!((2.0..4.0).contains(&t_sprint), "{t_sprint}");
        assert!((run_for(t_sprint + 0.05, Motion { sprint: true, ..walk(8.0) }, 0.0) - k::VIB_TRACK_AT).abs() < 0.05);
        assert!(run_for(6.0, walk(4.0), 0.0) < k::VIB_TRACK_AT);
    }

    #[test]
    fn decays_and_clamps() {
        assert!(run_for(20.0, Motion { sprint: true, ..walk(8.0) }, 0.0) <= k::VIB_MAX);
        let v = run_for(2.0, walk(0.0), 1.0);
        assert!((v - (1.0 - 2.0 * k::VIB_STILL_DECAY)).abs() < 0.01);
        assert_eq!(run_for(20.0, walk(0.0), 1.0), 0.0);
        // Медленный шаг гасит, но медленнее стояния.
        assert!(run_for(2.0, walk(1.0), 1.0) > v);
    }

    #[test]
    fn rock_and_blocks_make_no_vibration() {
        let off = Motion { on_sand: false, ..walk(8.0) };
        let off_run = Motion { sprint: true, ..off };
        // Ни бег, ни прыжки, ни удары не трясут камень и постройки.
        assert_eq!(step(0.0, 1.0, off_run, k::VIB_LANDING + k::VIB_DIG + k::VIB_PLACE), 0.0);
        assert!(step(1.0, 1.0, off_run, 1.0) < 1.0);
        // Вне зоны — ноль сразу.
        assert_eq!(step(1.2, 0.016, Motion { in_zone: false, ..walk(8.0) }, 0.5), 0.0);
        // На песке толчки складываются.
        let v = step(0.0, 0.0, walk(0.0), k::VIB_LANDING + k::VIB_DIG + k::VIB_PLACE);
        assert!((v - (k::VIB_LANDING + k::VIB_DIG + k::VIB_PLACE)).abs() < 1e-6);
    }

    #[test]
    fn standing_on_a_block_is_not_sand() {
        let p = super::super::zone::dunes_point(Vec3::ZERO);
        let ground = Vec3::new(p.x, terrain::surface_y(p.x, p.z), p.z);
        assert!(on_sand(ground));
        assert!(!on_sand(ground + Vec3::Y * 0.9), "на блоке 0,9 м");
        assert!(!on_sand(Vec3::new(0.0, terrain::surface_y(0.0, 0.0), 0.0)) || terrain::ground_at(0.0, 0.0) == terrain::Ground::Sand);
    }

    #[test]
    fn seismograph_amplitude() {
        assert_eq!(amplitude(0.0, 0.0), 0.0);
        assert!(amplitude(1.0, 0.0) > k::SEISMO_AMBER_AT);
        assert_eq!(amplitude(0.0, 1.0), 1.0);
        let mut s = SeismoStrip::default();
        for _ in 0..200 {
            s.push(0.0);
        }
        assert!(s.samples.iter().all(|(v, _)| v.abs() <= 0.05), "спокойно — почти ровно");
        let mut buf = vec![0u8; (k::SEISMO_W * k::SEISMO_H * 4) as usize];
        paint(&s, false, &mut buf);
        assert!(buf.chunks(4).any(|c| c == GREEN));
        paint(&s, true, &mut buf);
        assert!(buf.chunks(4).any(|c| c == RED));
    }
}
