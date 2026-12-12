//! Предупреждения мёртвой зоны: плашка вверху по центру в стиле терминала смерти.
//! Текст печатается (40 знаков в секунду), держится, уходит разрывом по строкам и растворяется.
//! Шрифт — DreamoreMono игры: в Sixtyfour терминала нет кириллицы.

use super::kevin::tuning as k;
use super::zone::ZoneCrossed;
use super::{DunesFlags, DunesSound};
use crate::death_system::DeathState;
use crate::menu::Screen;
use crate::style::Fonts;
use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::ui::widget::NodeImageMode;
use bevy::window::PrimaryWindow;

/// `Tracking` и `FirstSight` просит Кевин (этапы 3 и 5).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[allow(dead_code)]
pub enum BannerKind {
    Enter,
    Tracking,
    FirstSight,
    Leave,
}

const AMBER: (u8, u8, u8) = (0xFF, 0xB0, 0x00);
const RED_AMBER: (u8, u8, u8) = (0xFF, 0x5A, 0x36);
const GREEN: (u8, u8, u8) = (0x29, 0xCC, 0x52);

impl BannerKind {
    pub fn title(self) -> &'static str {
        match self {
            Self::Enter => "Внимание, достигнута экологически мертвая зона",
            Self::Tracking => "Внимание, зафиксирована сейсмическая активность",
            Self::FirstSight => "Ошибка классификации: объект не найден в базе фауны",
            Self::Leave => "Мертвая зона покинута",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            Self::Enter => "Фауна: не обнаружена. Сейсмическая активность: высокая.",
            _ => "",
        }
    }

    fn color(self) -> (u8, u8, u8) {
        match self {
            Self::Enter | Self::Tracking => AMBER,
            Self::FirstSight => RED_AMBER,
            Self::Leave => GREEN,
        }
    }

    fn hold(self) -> f32 {
        match self {
            Self::Enter => k::BANNER_HOLD_ENTER,
            Self::Tracking => k::BANNER_HOLD_TRACK,
            Self::FirstSight => k::BANNER_HOLD_FIRST_SIGHT,
            Self::Leave => k::BANNER_HOLD_LEAVE,
        }
    }

    /// Размах разрыва при уходе, точек при 1080p.
    fn glitch(self) -> f32 {
        if self == Self::FirstSight { 28.0 } else { 12.0 }
    }

    fn chars(self) -> usize {
        self.title().chars().count() + self.subtitle().chars().count()
    }

    /// Когда текст допечатан и выдержан: дальше уход.
    pub fn hold_end(self) -> f32 {
        self.chars() as f32 / k::BANNER_CPS + self.hold()
    }
}

/// Когда какой баннер можно показать. Чистая логика, проверяется тестами.
#[derive(Default, Debug, Clone)]
pub struct BannerRules {
    last_exit: Option<f64>,
    last_track: Option<f64>,
}

impl BannerRules {
    /// Можно ли показать `kind` сейчас; запоминает показ. Во время смерти — ничего
    /// (выход из зоны всё равно засчитывается, флаг первой встречи не тратится).
    pub fn allow(&mut self, kind: BannerKind, now: f64, alive: bool, flags: &mut DunesFlags) -> bool {
        if kind == BannerKind::Leave {
            self.last_exit = Some(now);
        }
        if !alive {
            return false;
        }
        match kind {
            BannerKind::Enter => self.last_exit.is_none_or(|t| now - t >= k::BANNER_REENTER_COOLDOWN as f64),
            BannerKind::Leave => true,
            BannerKind::Tracking => {
                if self.last_track.is_some_and(|t| now - t < k::BANNER_TRACK_COOLDOWN as f64) {
                    return false;
                }
                self.last_track = Some(now);
                true
            }
            BannerKind::FirstSight => {
                if flags.kevin_seen {
                    return false;
                }
                flags.kevin_seen = true;
                true
            }
        }
    }
}

/// Попросить баннер (Кевин, зона). Правила решают, показывать ли.
#[derive(Message, Clone, Copy, Debug)]
pub struct BannerRequest(pub BannerKind);

#[derive(Debug, Clone, Copy, PartialEq)]
struct Active {
    kind: BannerKind,
    t: f32,
    /// Уход: кадров разрыва прошло и время растворения.
    leaving: Option<(u32, f32)>,
}

/// Баннер на экране и следующий в очереди (не больше одного).
#[derive(Resource, Default, Debug, Clone)]
pub struct Banners {
    rules: BannerRules,
    current: Option<Active>,
    pending: Option<BannerKind>,
    /// Знаков уже напечатано (для звука печати).
    typed: usize,
}

impl Banners {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Новый баннер: текущий сразу уходит, новый ждёт; без текущего — сразу на экран.
    fn push(&mut self, kind: BannerKind) {
        match &mut self.current {
            None => self.start(kind),
            Some(a) => {
                if a.leaving.is_none() {
                    a.leaving = Some((0, 0.0));
                }
                self.pending = Some(kind);
            }
        }
    }

    fn start(&mut self, kind: BannerKind) {
        self.current = Some(Active { kind, t: 0.0, leaving: None });
        self.typed = 0;
    }

    /// Шаг времени. Возвращает, сколько новых знаков напечатано.
    fn tick(&mut self, dt: f32) -> usize {
        let Some(a) = &mut self.current else {
            return 0;
        };
        a.t += dt;
        match &mut a.leaving {
            None if a.t >= a.kind.hold_end() => a.leaving = Some((0, 0.0)),
            None => {}
            Some((frames, fade)) => {
                if *frames < k::BANNER_GLITCH_FRAMES {
                    *frames += 1;
                } else {
                    *fade += dt;
                }
                if *fade >= k::BANNER_FADE {
                    self.current = None;
                    if let Some(next) = self.pending.take() {
                        self.start(next);
                    }
                    return 0;
                }
            }
        }
        let Some(a) = &self.current else {
            return 0;
        };
        let typed = ((a.t * k::BANNER_CPS) as usize).min(a.kind.chars());
        let new = typed.saturating_sub(self.typed);
        self.typed = typed;
        new
    }

    #[allow(dead_code)]
    pub fn showing(&self) -> Option<BannerKind> {
        self.current.map(|a| a.kind)
    }
}

// ---------- Интерфейс ----------

#[derive(Component)]
struct BannerRoot;
#[derive(Component)]
struct BannerPanel;
#[derive(Component)]
struct BannerGlyph;
#[derive(Component)]
struct BannerTitle;
#[derive(Component)]
struct BannerSub;
#[derive(Component)]
struct BannerLines;

fn rgba(c: (u8, u8, u8), a: f32) -> Color {
    Color::srgba_u8(c.0, c.1, c.2, (a.clamp(0.0, 1.0) * 255.0) as u8)
}

/// Полосы развёртки: чётные строки чуть темнее.
fn scanlines() -> Image {
    let (w, h) = (4u32, 64u32);
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for _ in 0..w {
            px.extend_from_slice(if y % 2 == 0 { &[0, 0, 0, 70] } else { &[0, 0, 0, 0] });
        }
    }
    let mut img = Image::new(Extent3d { width: w, height: h, depth_or_array_layers: 1 }, TextureDimension::D2, px, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::default());
    img.sampler = ImageSampler::nearest();
    img
}

fn spawn(mut commands: Commands, mut images: ResMut<Assets<Image>>, fonts: Res<Fonts>) {
    let lines = images.add(scanlines());
    let abs = || Node { position_type: PositionType::Absolute, ..default() };
    commands
        .spawn((
            BannerRoot,
            Node { left: Val::Px(0.0), right: Val::Px(0.0), top: Val::Px(k::BANNER_TOP_PX), justify_content: JustifyContent::Center, ..abs() },
            GlobalZIndex(12),
            Pickable::IGNORE,
            Visibility::Hidden,
        ))
        .with_children(|r| {
            r.spawn((
                BannerPanel,
                Node {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(12.0),
                    padding: UiRect::axes(Val::Px(16.0), Val::Px(9.0)),
                    border: UiRect::all(Val::Px(2.0)),
                    ..default()
                },
                BackgroundColor(Color::srgba_u8(0x05, 0x08, 0x05, 217)),
                BorderColor::all(rgba(AMBER, 1.0)),
                Pickable::IGNORE,
            ))
            .with_children(|p| {
                // Квадратный знак: рамка и точка в середине.
                p.spawn((
                    BannerGlyph,
                    Node { width: Val::Px(16.0), height: Val::Px(16.0), border: UiRect::all(Val::Px(2.0)), justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..default() },
                    BorderColor::all(rgba(AMBER, 1.0)),
                    Pickable::IGNORE,
                ))
                .with_children(|g| {
                    g.spawn((Node { width: Val::Px(4.0), height: Val::Px(4.0), ..default() }, BackgroundColor(rgba(AMBER, 1.0)), Pickable::IGNORE));
                });
                p.spawn((Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(4.0), ..default() }, Pickable::IGNORE)).with_children(|c| {
                    let text = |size: f32| (Text::new(""), fonts.text(size), TextLayout { linebreak: LineBreak::NoWrap, ..default() }, TextColor(Color::NONE), Pickable::IGNORE);
                    c.spawn((BannerTitle, Node::default(), text(k::BANNER_TITLE_PX)));
                    c.spawn((BannerSub, Node::default(), text(k::BANNER_SUB_PX)));
                });
                p.spawn((
                    BannerLines,
                    Node { left: Val::Px(0.0), right: Val::Px(0.0), top: Val::Px(0.0), bottom: Val::Px(0.0), ..abs() },
                    ImageNode { image: lines, image_mode: NodeImageMode::Stretch, ..default() },
                    Pickable::IGNORE,
                ));
            });
        });
}

fn requests(
    time: Res<Time>,
    death: Res<DeathState>,
    mut crossed: MessageReader<ZoneCrossed>,
    mut asked: MessageReader<BannerRequest>,
    mut banners: ResMut<Banners>,
    mut flags: ResMut<DunesFlags>,
    mut sounds: MessageWriter<DunesSound>,
) {
    let now = time.elapsed_secs_f64();
    let alive = death.alive();
    let kinds = crossed.read().map(|c| if c.entered { BannerKind::Enter } else { BannerKind::Leave }).chain(asked.read().map(|r| r.0));
    for kind in kinds.collect::<Vec<_>>() {
        if banners.rules.allow(kind, now, alive, &mut flags) {
            banners.push(kind);
            if kind == BannerKind::FirstSight {
                sounds.write(DunesSound::BannerAlarm);
            }
        }
    }
    // Умер — плашка сразу пропадает.
    if !alive && banners.current.is_some() {
        banners.current = None;
        banners.pending = None;
    }
}

/// Псевдослучайное смещение строки при разрыве.
fn jitter(seed: u32) -> f32 {
    let mut h = seed.wrapping_mul(0x9e37_79b9) ^ 0x85eb_ca6b;
    h ^= h >> 15;
    h = h.wrapping_mul(0xc2b2_ae35);
    h ^= h >> 13;
    (h & 0xffff) as f32 / 32767.5 - 1.0
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn draw(
    time: Res<Time>,
    screen: Res<Screen>,
    window: Query<&Window, With<PrimaryWindow>>,
    mut banners: ResMut<Banners>,
    mut sounds: MessageWriter<DunesSound>,
    mut root: Query<&mut Visibility, With<BannerRoot>>,
    mut panel: Query<(&mut Node, &mut BorderColor, &mut BackgroundColor), (With<BannerPanel>, Without<BannerGlyph>)>,
    mut glyph: Query<(&mut BorderColor, &Children), (With<BannerGlyph>, Without<BannerPanel>)>,
    mut dot: Query<&mut BackgroundColor, (Without<BannerPanel>, Without<BannerGlyph>)>,
    mut title: Query<(&mut Text, &mut TextColor, &mut TextFont, &mut Node), (With<BannerTitle>, Without<BannerSub>, Without<BannerPanel>)>,
    mut sub: Query<(&mut Text, &mut TextColor, &mut TextFont, &mut Node), (With<BannerSub>, Without<BannerTitle>, Without<BannerPanel>)>,
    mut lines: Query<&mut ImageNode, With<BannerLines>>,
) {
    let Ok(mut vis) = root.single_mut() else {
        return;
    };
    if *screen == Screen::Playing && banners.tick(time.delta_secs()) > 0 {
        sounds.write(DunesSound::BannerTick);
    }
    let Some(a) = banners.current else {
        vis.set_if_neq(Visibility::Hidden);
        return;
    };
    // Под паузой и в меню не видно (пауза рисуется выше, но главное меню — нет).
    let on = matches!(*screen, Screen::Playing | Screen::Pause);
    vis.set_if_neq(if on { Visibility::Inherited } else { Visibility::Hidden });
    let s = window.single().map_or(1.0, |w| (w.height() / 1080.0).max(0.5));
    // Растворение ступенями (как дизеринг терминала), разрыв — первые кадры ухода.
    let (glitching, alpha) = match a.leaving {
        Some((f, _)) if f < k::BANNER_GLITCH_FRAMES => (true, 1.0),
        Some((_, t)) => (false, 1.0 - ((t / k::BANNER_FADE) * 4.0).ceil() / 4.0),
        None => (false, 1.0),
    };
    let c = a.kind.color();
    let typed = ((a.t * k::BANNER_CPS) as usize).min(a.kind.chars());
    let title_n = a.kind.title().chars().count();
    let seed = (time.elapsed_secs() * 60.0) as u32;
    let amp = if glitching { a.kind.glitch() * s } else { 0.0 };
    if let Ok((mut n, mut b, mut bg)) = panel.single_mut() {
        let left = Val::Px((jitter(seed) * amp * 0.5).round());
        if n.left != left {
            n.left = left;
        }
        let pad = UiRect::axes(Val::Px(16.0 * s), Val::Px(9.0 * s));
        if n.padding != pad {
            n.padding = pad;
            n.column_gap = Val::Px(12.0 * s);
        }
        b.set_if_neq(BorderColor::all(rgba(c, alpha)));
        bg.set_if_neq(BackgroundColor(Color::srgba_u8(0x05, 0x08, 0x05, (217.0 * alpha) as u8)));
    }
    if let Ok((mut b, kids)) = glyph.single_mut() {
        b.set_if_neq(BorderColor::all(rgba(c, alpha)));
        for kid in kids.iter() {
            if let Ok(mut d) = dot.get_mut(kid) {
                // Знак мигает, пока печатается текст.
                let blink = if typed < a.kind.chars() && (a.t * 6.0) as u32 % 2 == 1 { 0.3 } else { 1.0 };
                d.set_if_neq(BackgroundColor(rgba(c, alpha * blink)));
            }
        }
    }
    let dim = (((c.0 as f32) * 0.72) as u8, ((c.1 as f32) * 0.72) as u8, ((c.2 as f32) * 0.72) as u8);
    let rows = [
        (a.kind.title().chars().take(typed).collect::<String>(), c, k::BANNER_TITLE_PX, 1),
        (a.kind.subtitle().chars().take(typed.saturating_sub(title_n)).collect::<String>(), dim, k::BANNER_SUB_PX, 2),
    ];
    for (i, (txt, col, px, salt)) in rows.into_iter().enumerate() {
        let q = if i == 0 { title.single_mut() } else { sub.single_mut() };
        let Ok((mut t, mut tc, mut tf, mut n)) = q else {
            continue;
        };
        if t.0 != txt {
            t.0 = txt;
        }
        // Разрыв: каждая строка уезжает в свою сторону; у «первой встречи» ещё и красное мерцание.
        let flicker = if glitching && a.kind == BannerKind::FirstSight && jitter(seed + 7) > 0.0 { (255, 255, 255) } else { col };
        tc.set_if_neq(TextColor(rgba(flicker, alpha)));
        let size = (px * s * 0.92).round().max(11.0);
        if tf.font_size != size.into() {
            tf.font_size = size.into();
        }
        let left = Val::Px((jitter(seed * 3 + salt) * amp).round());
        if n.left != left {
            n.left = left;
        }
        let show = i == 0 || !a.kind.subtitle().is_empty();
        let disp = if show { Display::Flex } else { Display::None };
        if n.display != disp {
            n.display = disp;
        }
    }
    if let Ok(mut img) = lines.single_mut() {
        let want = Color::srgba(1.0, 1.0, 1.0, alpha);
        if img.color != want {
            img.color = want;
        }
    }
}

pub fn plugin(app: &mut App) {
    app.init_resource::<Banners>()
        .add_message::<BannerRequest>()
        .add_systems(Startup, spawn)
        .add_systems(Update, (requests, draw).chain().after(super::zone::ZoneSystems));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enter_once_with_reentry_cooldown() {
        let mut r = BannerRules::default();
        let mut f = DunesFlags::default();
        assert!(r.allow(BannerKind::Enter, 0.0, true, &mut f));
        assert!(r.allow(BannerKind::Leave, 10.0, true, &mut f));
        // Вернулся через 30 с после выхода — молча.
        assert!(!r.allow(BannerKind::Enter, 40.0, true, &mut f));
        assert!(r.allow(BannerKind::Leave, 50.0, true, &mut f));
        // Через 60 с после выхода — снова.
        assert!(r.allow(BannerKind::Enter, 110.0, true, &mut f));
    }

    #[test]
    fn tracking_has_cooldown() {
        let mut r = BannerRules::default();
        let mut f = DunesFlags::default();
        assert!(r.allow(BannerKind::Tracking, 5.0, true, &mut f));
        assert!(!r.allow(BannerKind::Tracking, 40.0, true, &mut f));
        assert!(r.allow(BannerKind::Tracking, 65.0, true, &mut f));
    }

    #[test]
    fn first_sight_once_per_save_and_not_while_dead() {
        let mut r = BannerRules::default();
        let mut f = DunesFlags::default();
        assert!(!r.allow(BannerKind::FirstSight, 1.0, false, &mut f));
        assert!(!f.kevin_seen, "во время смерти флаг не тратится");
        assert!(r.allow(BannerKind::FirstSight, 2.0, true, &mut f));
        assert!(!r.allow(BannerKind::FirstSight, 500.0, true, &mut f));
        // Флаг из сохранения.
        let mut r2 = BannerRules::default();
        assert!(!r2.allow(BannerKind::FirstSight, 0.0, true, &mut f));
    }

    #[test]
    fn nothing_during_death() {
        let mut r = BannerRules::default();
        let mut f = DunesFlags::default();
        for kind in [BannerKind::Enter, BannerKind::Tracking, BannerKind::FirstSight, BannerKind::Leave] {
            assert!(!r.allow(kind, 0.0, false, &mut f), "{kind:?}");
        }
    }

    #[test]
    fn one_at_a_time_queue_of_one() {
        let mut b = Banners::default();
        b.push(BannerKind::Enter);
        b.push(BannerKind::Tracking);
        b.push(BannerKind::FirstSight);
        assert_eq!(b.showing(), Some(BannerKind::Enter));
        assert_eq!(b.pending, Some(BannerKind::FirstSight), "в очереди только последний");
        // Текущий уходит: разрыв и растворение, потом следующий.
        for _ in 0..200 {
            b.tick(1.0 / 60.0);
            if b.showing() != Some(BannerKind::Enter) {
                break;
            }
        }
        assert_eq!(b.showing(), Some(BannerKind::FirstSight));
        // Сам уходит после печати и выдержки.
        let mut t = 0.0;
        while b.showing().is_some() && t < 20.0 {
            b.tick(1.0 / 60.0);
            t += 1.0 / 60.0;
        }
        let want = BannerKind::FirstSight.hold_end() + k::BANNER_FADE;
        assert!((t - want).abs() < 0.2, "ушёл за {t}, ждали {want}");
    }

    #[test]
    fn typing_speed() {
        let mut b = Banners::default();
        b.push(BannerKind::Leave);
        let mut n = 0;
        for _ in 0..60 {
            n += b.tick(1.0 / 60.0);
        }
        assert_eq!(n, (k::BANNER_CPS as usize).min(BannerKind::Leave.chars()));
    }
}
