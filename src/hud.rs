//! Шкалы здоровья и голода справа сверху (HudPlugin), в духе Subnautica: кольцо-многоугольник
//! (шестиугольник, `sides` в `assets/config/hud.ron`) с иконкой посередине — пиксельное сердце
//! и окорочок (целый → надкусанный → кость). Здоровье — крупный центр в углу, вокруг него по дуге
//! веер мелких шкал (`fan` в hud.ron; в обычном режиме там только голод).
//!
//! Кольцо рисуется кодом в картинку пиксель за пикселем: у каждого пикселя кольца своя доля пути
//! по кругу от верха по часовой, поэтому заливка идёт целыми пикселями. Дорожка тёмная, заливка
//! яркая с бликом сверху-слева, обводка 1 px, внутри тёмный диск. Ниже 25% — тревожный цвет и
//! пульс (у сердца — удары), урон — вспышка 3 кадра и тряска, лечение и еда — подпрыгивание.
//!
//! Значения — ресурс `Vitals`, меняет их `survival`. Шкалы: здоровье, голод, кислород (O2).
//! Новая шкала веера — ещё один `GaugeKind` и его id в `fan`.
//! Проверка: `/hud hp 20`, `/hud food 60`, `/hud o2 40`, `/hud hit`, `/hud heal`, `/hud eat`.

use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use serde::Deserialize;
use std::f32::consts::{PI, TAU};
use std::time::SystemTime;

const FILE: &str = "config/hud.ron";
const EMBEDDED: &str = include_str!("../assets/config/hud.ron");
/// Точек экрана на пиксель рисунка (как у остального интерфейса).

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct GaugeColors {
    pub fill: String,
    pub warn: String,
    pub light: String,
}

#[derive(Resource, Deserialize, Clone, Debug, PartialEq)]
pub struct HudConfig {
    pub sides: u32,
    /// Размер мелкой шкалы веера в пикселях рисунка (на экране ×2).
    pub size: u32,
    /// Размер здоровья в пикселях рисунка и во сколько раз его пиксели крупнее.
    pub main_size: u32,
    pub main_scale: u32,
    /// Точек экрана на пиксель рисунка мелких шкал.
    pub point: f32,
    pub thickness: u32,
    pub margin: f32,
    pub gap: f32,
    /// Веер вокруг здоровья: какие шкалы, угол первой (градусы: 0 — вправо, 90 — вверх, 180 — влево)
    /// и шаг между ними.
    pub fan: Vec<String>,
    pub fan_start: f32,
    pub fan_step: f32,
    pub warn_below: f32,
    pub health: GaugeColors,
    pub hunger: GaugeColors,
    pub oxygen: GaugeColors,
    pub thirst: GaugeColors,
    pub stamina: GaugeColors,
    /// Серый лейбл эффектов (последний в веере, клавиша `EFFECTS_KEY` раскрывает список).
    pub effects: GaugeColors,
    pub track: String,
    pub inner: String,
    pub outline: String,
}

impl HudConfig {
    fn load() -> Option<HudConfig> {
        let path = crate::assets_dir().join(FILE);
        match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|s| ron::from_str(&s).map_err(|e| e.to_string())) {
            Ok(c) => Some(c),
            Err(e) => {
                warn!("{}: {e}", path.display());
                ron::from_str(EMBEDDED).ok()
            }
        }
    }
}

/// Здоровье, голод и кислород игрока. Меняет их `survival` (траты, урон, лечение).
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct Vitals {
    pub health: f32,
    pub max_health: f32,
    pub hunger: f32,
    pub max_hunger: f32,
    pub oxygen: f32,
    pub max_oxygen: f32,
    /// Хардкор: жажда и стамина.
    pub thirst: f32,
    pub max_thirst: f32,
    pub stamina: f32,
    pub max_stamina: f32,
    /// Выдохся: бегать нельзя, пока не отдышится.
    pub tired: bool,
}

impl Default for Vitals {
    fn default() -> Self {
        Vitals {
            health: 100.0,
            max_health: 100.0,
            hunger: 100.0,
            max_hunger: 100.0,
            oxygen: 100.0,
            max_oxygen: 100.0,
            thirst: 100.0,
            max_thirst: 100.0,
            stamina: 100.0,
            max_stamina: 100.0,
            tired: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GaugeKind {
    Health,
    Hunger,
    Oxygen,
    Thirst,
    Stamina,
    /// Серый лейбл: всегда полный, по клавише раскрывает список эффектов.
    Effects,
}

/// Клавиша, раскрывающая список эффектов (L — «лейбл», нигде больше не занята).
pub const EFFECTS_KEY: KeyCode = KeyCode::KeyL;

/// Раскрытый список эффектов под шкалами.
#[derive(Component)]
struct EffectsPanel;

#[derive(Component)]
struct EffectsText;

/// Список эффектов раскрыт (переключает `EFFECTS_KEY`).
#[derive(Resource, Default)]
pub struct EffectsOpen(pub bool);

/// Шкала: что показывает, иконка (id в атласе), цвет, значение и максимум.
#[derive(Component, Clone, Debug)]
pub struct HudGauge {
    pub kind: GaugeKind,
    pub icon: String,
    pub color: GaugeColors,
    pub value: f32,
    pub max: f32,
}

/// Шкалы в левом нижнем углу (здоровье и веер вокруг него).
#[derive(Component)]
pub struct HudGaugeRow;

/// Под миникартой: кружки действующих эффектов и раскрытый по L список (место ставит
/// `map::minimap_ui::layout`).
#[derive(Component)]
pub struct EffectRow;

/// Ряд кружков эффектов (дети пересобираются `effect_circles`).
#[derive(Component)]
struct EffectCircles;

/// Эффекты шкалы: вспышка (кадры), тряска и подпрыгивание (секунды), что нарисовано.
#[derive(Component, Default)]
struct GaugeFx {
    flash: u32,
    shake: f32,
    bounce: f32,
    drawn: Option<(u32, u8)>,
}

#[derive(Component)]
struct GaugeIcon;

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        let cfg = HudConfig::load();
        if let Some(cfg) = cfg {
            app.insert_resource(cfg);
        }
        app.init_resource::<Vitals>()
            .init_resource::<EffectsOpen>()
            .add_systems(Startup, spawn)
            .add_systems(Update, (reload, layout, commands_in, sync, draw, by_mode, effects_panel, effect_circles).chain());
    }
}

fn reload(time: Res<Time>, mut commands: Commands, mut next: Local<f32>, mut stamp: Local<Option<SystemTime>>) {
    if time.elapsed_secs() < *next {
        return;
    }
    *next = time.elapsed_secs() + 1.0;
    let Ok(m) = std::fs::metadata(crate::assets_dir().join(FILE)).and_then(|m| m.modified()) else {
        return;
    };
    if stamp.is_some_and(|s| s != m)
        && let Some(c) = HudConfig::load()
    {
        commands.insert_resource(c);
        info!("hud.ron перечитан");
    }
    *stamp = Some(m);
}

fn hex(s: &str) -> [u8; 3] {
    let s = s.trim_start_matches('#');
    let v = u32::from_str_radix(s, 16).unwrap_or(0xff00ff);
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

/// Размер шкалы на экране (точки) и пикселей рисунка.
fn gauge_size(cfg: &HudConfig, kind: GaugeKind) -> (f32, u32) {
    if kind == GaugeKind::Health {
        ((cfg.main_size * cfg.main_scale.max(1)) as f32, cfg.main_size)
    } else {
        (cfg.size as f32 * cfg.point, cfg.size)
    }
}

fn kind_of(id: &str) -> Option<GaugeKind> {
    match id {
        "hunger" => Some(GaugeKind::Hunger),
        "oxygen" => Some(GaugeKind::Oxygen),
        "thirst" => Some(GaugeKind::Thirst),
        "stamina" => Some(GaugeKind::Stamina),
        "effects" => Some(GaugeKind::Effects),
        _ => None,
    }
}

/// Шкалы веера по порядку, которые видны в этом режиме: жажда и стамина — только в хардкоре.
/// Скрытые места не занимают, поэтому серый лейбл в выживании встаёт сразу после кислорода,
/// а в хардкоре — справа под здоровьем.
fn fan(cfg: &HudConfig, hardcore: bool) -> Vec<GaugeKind> {
    cfg.fan.iter().filter_map(|id| kind_of(id)).filter(|k| hardcore || !matches!(k, GaugeKind::Thirst | GaugeKind::Stamina)).collect()
}

/// Сторона шкалы здоровья на экране, точки (вокруг неё кольцо опыта, `level`).
pub fn health_side(cfg: &HudConfig) -> f32 {
    gauge_size(cfg, GaugeKind::Health).0
}

/// Угол `i`-й шкалы веера стороной `small`.
fn fan_at(cfg: &HudConfig, i: usize, small: f32) -> (f32, f32) {
    let (big, _) = gauge_size(cfg, GaugeKind::Health);
    let r = big * 0.5 + small * 0.5 + cfg.gap;
    let a = (cfg.fan_start + cfg.fan_step * i as f32).to_radians();
    let c = big * 0.5;
    (c + r * a.cos() - small * 0.5, c - r * a.sin() - small * 0.5)
}

/// Где шкала: левый верхний угол относительно угла здоровья (точки). `None` — не показывать.
fn place(cfg: &HudConfig, kind: GaugeKind, hardcore: bool) -> Option<(f32, f32)> {
    if kind == GaugeKind::Health {
        return Some((0.0, 0.0));
    }
    let i = fan(cfg, hardcore).iter().position(|k| *k == kind)?;
    Some(fan_at(cfg, i, gauge_size(cfg, kind).0))
}

fn spawn(mut commands: Commands, cfg: Option<Res<HudConfig>>, atlas: Res<crate::icon_atlas::IconAtlas>, mut images: ResMut<Assets<Image>>, fonts: Res<crate::style::Fonts>) {
    let Some(cfg) = cfg else {
        return;
    };
    let dots = images.add(dots_icon());
    let (big, _) = gauge_size(&cfg, GaugeKind::Health);
    commands
        .spawn((
            HudGaugeRow,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(cfg.margin),
                bottom: Val::Px(cfg.margin),
                width: Val::Px(big),
                height: Val::Px(big),
                ..default()
            },
            Visibility::Hidden,
            GlobalZIndex(4),
        ))
        .with_children(|row| {
            for (kind, id, colors) in [
                (GaugeKind::Health, "hud_heart", cfg.health.clone()),
                (GaugeKind::Hunger, "hud_drumstick_full", cfg.hunger.clone()),
                (GaugeKind::Oxygen, "hud_o2", cfg.oxygen.clone()),
                (GaugeKind::Thirst, "hud_drop", cfg.thirst.clone()),
                (GaugeKind::Stamina, "hud_bolt", cfg.stamina.clone()),
                (GaugeKind::Effects, "", cfg.effects.clone()),
            ] {
                row.spawn((
                    HudGauge { kind, icon: id.to_string(), color: colors, value: 100.0, max: 100.0 },
                    GaugeFx::default(),
                    Node { position_type: PositionType::Absolute, ..default() },
                    ImageNode::default(),
                    UiTransform::default(),
                    Visibility::Inherited,
                ))
                .with_children(|g| {
                    g.spawn((
                        GaugeIcon,
                        Node { position_type: PositionType::Absolute, ..default() },
                        ImageNode::new(if kind == GaugeKind::Effects { dots.clone() } else { atlas.by_id.get(id).cloned().unwrap_or_default() }),
                        UiTransform::default(),
                    ));
                });
            }
        });
    // Кружки эффектов и список по L — под миникартой, прижаты к правому краю.
    commands
        .spawn((
            EffectRow,
            Node { position_type: PositionType::Absolute, top: Val::Px(cfg.margin), right: Val::Px(cfg.margin), flex_direction: FlexDirection::Column, align_items: AlignItems::FlexEnd, row_gap: Val::Px(6.0), ..default() },
            Visibility::Hidden,
            GlobalZIndex(4),
        ))
        .with_children(|row| {
            row.spawn((EffectCircles, Node { flex_direction: FlexDirection::RowReverse, column_gap: Val::Px(6.0), ..default() }));
            row.spawn((
                EffectsPanel,
                Node {
                    padding: UiRect::axes(Val::Px(8.0), Val::Px(6.0)),
                    border: UiRect::all(Val::Px(2.0)),
                    min_width: Val::Px(220.0),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.16, 0.16, 0.17, 0.92)),
                BorderColor::all(Color::srgb(0.55, 0.55, 0.56)),
                Visibility::Hidden,
            ))
            .with_children(|p| {
                p.spawn((EffectsText, Text::new(""), fonts.text(15.0), TextColor(Color::srgb(0.86, 0.86, 0.86))));
            });
        });
}

/// Один кружок: эффект или буст автомата.
struct Shown {
    id: &'static str,
    name: &'static str,
    what: &'static str,
    secs: f32,
    color: [u8; 3],
}

/// Всё действующее: эффекты (`effects`) и бусты торгового автомата (`shop::Market`).
fn effect_list(active: &crate::effects::ActiveEffects, market: &crate::shop::Market) -> Vec<Shown> {
    let mut out: Vec<Shown> = active
        .0
        .iter()
        .map(|e| Shown { id: "nausea", name: e.kind.name(), what: e.kind.what(), secs: e.secs, color: [139, 195, 74] })
        .collect();
    for b in crate::shop::Boost::ALL {
        let secs = market.boosts[b as usize];
        if secs > 0.0 {
            let color = match b {
                crate::shop::Boost::Speed => [56, 189, 248],
                crate::shop::Boost::Luck => [74, 222, 128],
                crate::shop::Boost::Haste => [245, 158, 11],
            };
            out.push(Shown { id: b.id(), name: b.name(), what: b.about(), secs, color });
        }
    }
    out
}

/// Иконка эффекта 12×12: «#» — цвет эффекта, «o» — белый блик.
fn effect_icon(id: &str, c: [u8; 3]) -> Image {
    let art: [&str; 12] = match id {
        // Скорость: двойной шеврон.
        "speed" => ["            ", " ##   ##    ", "  ##   ##   ", "   ##   ##  ", "    ##   ## ", "     o#   o#", "     ##   ##", "    ##   ## ", "   ##   ##  ", "  ##   ##   ", " ##   ##    ", "            "],
        // Удача: четырёхлистник.
        "luck" => ["            ", "  ###  ###  ", " ##o## #o## ", " ##### #### ", "  #### ###  ", "     ##     ", "  ### ####  ", " ##o# ##o## ", " #### ##### ", "  ##  ####  ", "     #      ", "    #       "],
        // Haste: молния.
        "haste" => ["      ####  ", "     ####   ", "    ####    ", "   ####     ", "  #######o  ", "     ####   ", "    ####    ", "   ###      ", "  ###       ", " ##         ", " #          ", "            "],
        // Тошнота: спираль.
        _ => ["            ", "   ######   ", "  #      #  ", " #  ####  # ", " # #    # # ", " # #  o # # ", " # #  # # # ", " #  ##  #  #", "  #     #  #", "   #####  # ", "         #  ", "            "],
    };
    let mut data = vec![0u8; 12 * 12 * 4];
    for (y, row) in art.iter().enumerate() {
        for (x, ch) in row.chars().take(12).enumerate() {
            let px = match ch {
                '#' => [c[0], c[1], c[2], 255],
                'o' => [255, 255, 255, 255],
                _ => continue,
            };
            data[(y * 12 + x) * 4..(y * 12 + x) * 4 + 4].copy_from_slice(&px);
        }
    }
    let mut img = Image::new(Extent3d { width: 12, height: 12, depth_or_array_layers: 1 }, TextureDimension::D2, data, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::default());
    img.sampler = ImageSampler::nearest();
    img
}

/// Кружки эффектов под картой: появляются, когда эффект наложен, под кружком — сколько осталось.
#[allow(clippy::too_many_arguments)]
fn effect_circles(
    mut commands: Commands,
    time: Res<Time>,
    screen: Res<crate::menu::Screen>,
    dead: Option<Res<crate::death_system::DeathState>>,
    (active, market, fonts): (Res<crate::effects::ActiveEffects>, Res<crate::shop::Market>, Res<crate::style::Fonts>),
    mut images: ResMut<Assets<Image>>,
    mut row: Query<&mut Visibility, With<EffectRow>>,
    circles: Query<(Entity, Option<&Children>), With<EffectCircles>>,
    mut icons: Local<std::collections::HashMap<&'static str, Handle<Image>>>,
    mut next: Local<f32>,
    mut shown: Local<Vec<(&'static str, u32)>>,
) {
    let show = *screen == crate::menu::Screen::Playing && !dead.is_some_and(|d| d.hide_hud());
    for mut v in &mut row {
        v.set_if_neq(if show { Visibility::Inherited } else { Visibility::Hidden });
    }
    if time.elapsed_secs() < *next {
        return;
    }
    *next = time.elapsed_secs() + 0.25;
    let list = effect_list(&active, &market);
    // Пересобирать, только когда изменился состав или показанные секунды.
    let key: Vec<(&'static str, u32)> = list.iter().map(|e| (e.id, e.secs.ceil() as u32)).collect();
    if *shown == key {
        return;
    }
    *shown = key;
    let Ok((root, kids)) = circles.single() else { return };
    for k in kids.into_iter().flatten() {
        commands.entity(*k).despawn();
    }
    let t = time.elapsed_secs();
    for e in list {
        let icon = icons.entry(e.id).or_insert_with(|| images.add(effect_icon(e.id, e.color))).clone();
        let c = Color::srgb_u8(e.color[0], e.color[1], e.color[2]);
        // Последние 10 секунд кружок мигает.
        let blink = e.secs < 10.0 && (t * 3.0).floor() as i32 % 2 == 0;
        commands.entity(root).with_children(|r| {
            r.spawn(Node { flex_direction: FlexDirection::Column, align_items: AlignItems::Center, row_gap: Val::Px(2.0), ..default() }).with_children(|col| {
                col.spawn((
                    Node {
                        width: Val::Px(36.0),
                        height: Val::Px(36.0),
                        border: UiRect::all(Val::Px(3.0)),
                        border_radius: BorderRadius::MAX,
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.07, 0.07, 0.10, if blink { 0.55 } else { 0.85 })),
                    BorderColor::all(if blink { Color::WHITE } else { c }),
                ))
                .with_children(|ring| {
                    ring.spawn((Node { width: Val::Px(24.0), height: Val::Px(24.0), ..default() }, ImageNode::new(icon)));
                });
                // Время — на тёмной плашке: на светлом небе белый текст не читается.
                col.spawn((Node { padding: UiRect::axes(Val::Px(4.0), Val::Px(1.0)), border_radius: BorderRadius::all(Val::Px(4.0)), ..default() }, BackgroundColor(Color::srgba(0.07, 0.07, 0.10, 0.75))))
                    .with_children(|t| {
                        t.spawn((Text::new(duration_text(Some(e.secs))), fonts.text(11.0), TextColor(Color::srgb(0.95, 0.95, 0.95))));
                    });
            });
        });
    }
}

/// Значок серого лейбла: три светло-серые точки (16×16, как иконки атласа).
fn dots_icon() -> Image {
    let mut data = vec![0u8; 16 * 16 * 4];
    for cx in [4usize, 7, 10] {
        for y in 7..9 {
            for x in cx..cx + 2 {
                data[(y * 16 + x) * 4..(y * 16 + x) * 4 + 4].copy_from_slice(&[0xd4, 0xd4, 0xd4, 255]);
            }
        }
    }
    let mut img = Image::new(Extent3d { width: 16, height: 16, depth_or_array_layers: 1 }, TextureDimension::D2, data, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::default());
    img.sampler = ImageSampler::nearest();
    img
}

/// «1:05», «12 с», «—» (пока состояние не изменится).
fn duration_text(secs: Option<f32>) -> String {
    match secs {
        None => "—".into(),
        Some(s) if s < 60.0 => format!("{} с", s.ceil() as u32),
        Some(s) if s < 3600.0 => format!("{}:{:02}", s as u32 / 60, s as u32 % 60),
        Some(s) => format!("{}:{:02}:{:02}", s as u32 / 3600, s as u32 / 60 % 60, s as u32 % 60),
    }
}

/// L раскрывает и сворачивает список эффектов; текст обновляется 4 раза в секунду.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn effects_panel(
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
    chat: Option<Res<crate::chat::ChatState>>,
    mut open: ResMut<EffectsOpen>,
    rules: Res<crate::rules::Rules>,
    active: Res<crate::effects::ActiveEffects>,
    market: Res<crate::shop::Market>,
    mut panel: Query<&mut Visibility, With<EffectsPanel>>,
    mut text: Query<&mut Text, With<EffectsText>>,
    mut next: Local<f32>,
) {
    let _ = &rules;
    if keys.just_pressed(EFFECTS_KEY) && !chat.is_some_and(|c| c.open) {
        open.0 = !open.0;
        *next = 0.0;
    }
    let on = open.0;
    for mut p in &mut panel {
        p.set_if_neq(if on { Visibility::Inherited } else { Visibility::Hidden });
    }
    if !on || time.elapsed_secs() < *next {
        return;
    }
    *next = time.elapsed_secs() + 0.25;
    let mut s = String::from("Эффекты  [L]");
    let list = effect_list(&active, &market);
    if list.is_empty() {
        s.push_str("\nэффектов нет");
    }
    for e in &list {
        s.push_str(&format!("\n{} — {}  {}", e.name, e.what, duration_text(Some(e.secs))));
    }
    for mut t in &mut text {
        if t.0 != s {
            t.0 = s.clone();
        }
    }
}

/// Раскладка из hud.ron (и при его перечитывании): здоровье в углу, веер вокруг.
#[allow(clippy::type_complexity)]
fn layout(
    cfg: Option<Res<HudConfig>>,
    rules: Res<crate::rules::Rules>,
    mut row: Query<&mut Node, (With<HudGaugeRow>, Without<HudGauge>, Without<GaugeIcon>)>,
    mut gauges: Query<(&HudGauge, &mut Node, &mut Visibility, &mut GaugeFx, &Children), (Without<HudGaugeRow>, Without<GaugeIcon>)>,
    mut icons: Query<&mut Node, (With<GaugeIcon>, Without<HudGauge>, Without<HudGaugeRow>)>,
) {
    let Some(cfg) = cfg else {
        return;
    };
    if !cfg.is_changed() && !rules.is_changed() {
        return;
    }
    let hard = rules.hardcore();
    let (big, _) = gauge_size(&cfg, GaugeKind::Health);
    for mut n in &mut row {
        n.left = Val::Px(cfg.margin);
        n.bottom = Val::Px(cfg.margin);
        n.width = Val::Px(big);
        n.height = Val::Px(big);
    }
    for (g, mut n, mut vis, mut fx, kids) in &mut gauges {
        let (side, _) = gauge_size(&cfg, g.kind);
        fx.drawn = None;
        match place(&cfg, g.kind, hard) {
            Some((x, y)) => {
                n.left = Val::Px(x);
                n.top = Val::Px(y);
                n.width = Val::Px(side);
                n.height = Val::Px(side);
                *vis = Visibility::Inherited;
            }
            None => *vis = Visibility::Hidden,
        }
        // Иконка 16 пикселей рисунка: у здоровья пиксели крупнее во столько же раз, что и кольцо.
        let k = if g.kind == GaugeKind::Health { cfg.main_scale as f32 } else { cfg.point };
        let icon = 16.0 * k;
        for c in kids.iter() {
            if let Ok(mut i) = icons.get_mut(c) {
                i.left = Val::Px((side - icon) / 2.0);
                i.top = Val::Px((side - icon) / 2.0);
                i.width = Val::Px(icon);
                i.height = Val::Px(icon);
            }
        }
    }
}

/// /hud hp|food <0-100>, /hud hit|heal|eat.
fn commands_in(mut cmds: MessageReader<crate::chat::ChatCommand>, mut v: ResMut<Vitals>, mut open: ResMut<EffectsOpen>) {
    for crate::chat::ChatCommand(c) in cmds.read() {
        let parts: Vec<&str> = c.split_whitespace().collect();
        match parts.as_slice() {
            ["hud", "hp", n] => v.health = n.parse::<f32>().unwrap_or(v.health).clamp(0.0, v.max_health),
            ["hud", "food", n] => v.hunger = n.parse::<f32>().unwrap_or(v.hunger).clamp(0.0, v.max_hunger),
            ["hud", "effects"] => open.0 = !open.0,
            ["hud", "hit"] => v.health = (v.health - 15.0).max(0.0),
            ["hud", "heal"] => v.health = (v.health + 20.0).min(v.max_health),
            ["hud", "eat"] => v.hunger = (v.hunger + 25.0).min(v.max_hunger),
            ["hud", "water", n] => v.thirst = n.parse::<f32>().unwrap_or(v.thirst).clamp(0.0, v.max_thirst),
            ["hud", "o2", n] => v.oxygen = n.parse::<f32>().unwrap_or(v.oxygen).clamp(0.0, v.max_oxygen),
            _ => {}
        }
    }
}

/// Жажда и стамина — только в хардкоре, в креативе шкал нет совсем.
fn by_mode(rules: Res<crate::rules::Rules>, cfg: Option<Res<HudConfig>>, mut q: Query<(&HudGauge, &mut Visibility)>, mut rows: Query<&mut Visibility, (With<HudGaugeRow>, Without<HudGauge>)>) {
    let Some(cfg) = cfg else { return };
    for (g, mut v) in &mut q {
        let on = place(&cfg, g.kind, rules.hardcore()).is_some();
        v.set_if_neq(if on { Visibility::Inherited } else { Visibility::Hidden });
    }
    if rules.creative() {
        for mut v in &mut rows {
            v.set_if_neq(Visibility::Hidden);
        }
    }
}

/// Значения в шкалы; изменение запускает вспышку и тряску (меньше) или подпрыгивание (больше).
fn sync(v: Res<Vitals>, mut q: Query<(&mut HudGauge, &mut GaugeFx)>) {
    for (mut g, mut fx) in &mut q {
        let (val, max) = match g.kind {
            GaugeKind::Health => (v.health, v.max_health),
            GaugeKind::Hunger => (v.hunger, v.max_hunger),
            GaugeKind::Oxygen => (v.oxygen, v.max_oxygen),
            GaugeKind::Thirst => (v.thirst, v.max_thirst),
            GaugeKind::Stamina => (v.stamina, v.max_stamina),
            GaugeKind::Effects => (1.0, 1.0),
        };
        if (g.value - val).abs() > 1e-3 {
            if val < g.value && g.kind == GaugeKind::Health {
                fx.flash = 3;
                fx.shake = 0.25;
            } else if val > g.value + 2.0 {
                fx.bounce = 0.24;
            }
            g.value = val;
        }
        if g.max != max {
            g.max = max;
        }
    }
}

/// Точек картинки на пиксель рисунка: кольцо рисуется гладким, со сглаженными краями
/// (просьба 2026-12-04: лейблы менее пиксельные).
const SS: u32 = 4;

fn mix3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

/// Картинка кольца: `frac` 0..1 заливки, цвета RGB. Размер `size` пикселей рисунка, ×`SS` точек.
/// Заливка — градиент по кругу от тёмного оттенка цвета в начале до яркого на конце
/// (здоровье: тёмно-красный → красный), по внешнему краю мягкий блик.
pub fn ring_image(cfg: &HudConfig, size: u32, frac: f32, fill: [u8; 3], light: [u8; 3]) -> Image {
    let n = size.max(8);
    let sides = cfg.sides.clamp(3, 12) as f32;
    let half = n as f32 / 2.0;
    // Вершины многоугольника дальше от центра, чем грани (в 1/cos(π/sides) раз): считаем по
    // вершинам, иначе углы шестиугольника слева и справа обрезаются краем картинки.
    let r_out = (half - 2.0) * (PI / sides).cos();
    let r_in = r_out - cfg.thickness as f32;
    let f3 = |c: [u8; 3]| [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0];
    let (track, inner, outline) = (f3(hex(&cfg.track)), f3(hex(&cfg.inner)), f3(hex(&cfg.outline)));
    let (fill, light) = (f3(fill), f3(light));
    let dark = mix3([0.0, 0.0, 0.0], fill, 0.42);
    // Многоугольник с плоским верхом: нормали граней через 2π/sides, первая — вверх.
    let normals: Vec<Vec2> = (0..cfg.sides.clamp(3, 12))
        .map(|i| {
            let a = -PI / 2.0 + TAU * i as f32 / sides;
            Vec2::new(a.cos(), a.sin())
        })
        .collect();
    let aa = 1.0 / SS as f32;
    // Покрытие «внутри края `edge`» с полосой сглаживания в одну точку картинки.
    let inside = |edge: f32, r: f32| ((edge - r) / aa + 0.5).clamp(0.0, 1.0);
    let side = n * SS;
    let mut data = Vec::with_capacity((side * side * 4) as usize);
    for y in 0..side {
        for x in 0..side {
            let p = Vec2::new((x as f32 + 0.5) / SS as f32 - half, (y as f32 + 0.5) / SS as f32 - half);
            let r = normals.iter().map(|nm| p.dot(*nm)).fold(f32::MIN, f32::max);
            let alpha = inside(r_out + 1.0, r);
            if alpha <= 0.0 {
                data.extend_from_slice(&[0, 0, 0, 0]);
                continue;
            }
            // Доля по кругу от верха по часовой (y вниз) и сколько точек до конца заливки.
            let f = ((p.x.atan2(-p.y) + TAU) % TAU) / TAU;
            let arc = (frac - f) * TAU * r.max(1.0);
            let cover = if frac <= 0.0 { 0.0 } else { (arc / aa + 0.5).clamp(0.0, 1.0) };
            let t = (f / frac.max(0.02)).clamp(0.0, 1.0);
            let mut c = mix3(dark, fill, t.powf(0.8));
            // Блик по внешнему краю сверху-слева.
            let rim = ((r - (r_out - 1.2)) / 1.2).clamp(0.0, 1.0) * (-(p.x + p.y) / half).clamp(0.0, 1.0);
            c = mix3(c, light, rim * 0.6);
            let ring = mix3(track, c, cover);
            let body = mix3(ring, inner, inside(r_in, r));
            let out = mix3(outline, body, inside(r_out, r));
            let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            data.extend_from_slice(&[b(out[0]), b(out[1]), b(out[2]), b(alpha)]);
        }
    }
    let mut img = Image::new(
        Extent3d { width: side, height: side, depth_or_array_layers: 1 },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    img.sampler = ImageSampler::linear();
    img
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn draw(
    time: Res<Time>,
    cfg: Option<Res<HudConfig>>,
    screen: Res<crate::menu::Screen>,
    dead: Option<Res<crate::death_system::DeathState>>,
    atlas: Res<crate::icon_atlas::IconAtlas>,
    mut images: ResMut<Assets<Image>>,
    mut row: Query<&mut Visibility, With<HudGaugeRow>>,
    mut gauges: Query<(&HudGauge, &mut GaugeFx, &mut ImageNode, &mut UiTransform, &Children), Without<GaugeIcon>>,
    mut icons: Query<(&mut ImageNode, &mut UiTransform), With<GaugeIcon>>,
) {
    let Some(cfg) = cfg else {
        return;
    };
    let show = *screen == crate::menu::Screen::Playing && !dead.is_some_and(|d| d.hide_hud());
    for mut v in &mut row {
        v.set_if_neq(if show { Visibility::Inherited } else { Visibility::Hidden });
    }
    let t = time.elapsed_secs();
    let dt = time.delta_secs();
    for (g, mut fx, mut img, mut tf, kids) in &mut gauges {
        let frac = (g.value / g.max.max(1e-3)).clamp(0.0, 1.0);
        let warn = frac < cfg.warn_below;
        // Тревога: цвет мигает ступенькой два раза в секунду.
        let pulse_on = warn && (t * 4.0).floor() as i32 % 2 == 0;
        let color_id: u8 = if fx.flash > 0 { 3 } else if pulse_on { 2 } else { 1 };
        let (fill, light) = match color_id {
            3 => ([255, 255, 255], [255, 255, 255]),
            2 => (hex(&g.color.warn), hex(&g.color.light)),
            _ => (hex(&g.color.fill), hex(&g.color.light)),
        };
        // Шаг заливки: 1/200 (у кольца меньше пикселей по кругу, так что ступеньки — пиксели).
        let key = ((frac * 200.0).round() as u32, color_id);
        if fx.drawn != Some(key) {
            img.image = images.add(ring_image(&cfg, gauge_size(&cfg, g.kind).1, frac, fill, light));
            fx.drawn = Some(key);
        }
        fx.flash = fx.flash.saturating_sub(1);
        // Тряска при уроне: ±2 точки ступеньками; подпрыгивание: 3 ступени масштаба.
        let shake = if fx.shake > 0.0 { if ((fx.shake * 40.0) as i32) % 2 == 0 { 2.0 } else { -2.0 } } else { 0.0 };
        fx.shake = (fx.shake - dt).max(0.0);
        let bounce = if fx.bounce > 0.0 { [1.0, 1.08, 1.16][((fx.bounce / 0.24) * 3.0).min(2.0) as usize] } else { 1.0 };
        fx.bounce = (fx.bounce - dt).max(0.0);
        // Сердцебиение при тревоге: двойной удар раз в 0,9 с.
        let beat = if warn && g.kind == GaugeKind::Health {
            let ph = (t / 0.9).fract();
            if ph < 0.08 || (0.18..0.26).contains(&ph) { 1.12 } else { 1.0 }
        } else if warn {
            if (t * 2.0).fract() < 0.15 { 1.08 } else { 1.0 }
        } else {
            1.0
        };
        let want = UiTransform { translation: Val2::px(shake, 0.0), scale: Vec2::splat(bounce), ..default() };
        if *tf != want {
            *tf = want;
        }
        for c in kids.iter() {
            if let Ok((mut icon, mut itf)) = icons.get_mut(c) {
                // Окорочок: целый → надкусанный → кость.
                let id = match g.kind {
                    GaugeKind::Thirst => "hud_drop",
                    GaugeKind::Stamina => "hud_bolt",
                    GaugeKind::Hunger if frac > 0.66 => "hud_drumstick_full",
                    GaugeKind::Hunger if frac > 0.33 => "hud_drumstick_bitten",
                    GaugeKind::Hunger => "hud_drumstick_bone",
                    GaugeKind::Health | GaugeKind::Oxygen => g.icon.as_str(),
                    GaugeKind::Effects => "",
                };
                if let Some(h) = atlas.by_id.get(id)
                    && icon.image != *h
                {
                    icon.image = h.clone();
                }
                let s = Vec2::splat(beat);
                if itf.scale != s {
                    itf.scale = s;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> HudConfig {
        ron::from_str(EMBEDDED).expect("hud.ron")
    }

    /// Здоровье крупнее голода, голод в веере рядом и не налезает на здоровье.
    #[test]
    fn health_is_big_center_and_hunger_fans_around() {
        let c = cfg();
        let (big, _) = gauge_size(&c, GaugeKind::Health);
        let (small, _) = gauge_size(&c, GaugeKind::Hunger);
        assert!(big >= small * 2.0, "здоровье {big}, голод {small}");
        let (x, y) = place(&c, GaugeKind::Hunger, true).expect("голод в веере");
        let (cx, cy) = (x + small * 0.5 - big * 0.5, y + small * 0.5 - big * 0.5);
        assert!((cx * cx + cy * cy).sqrt() >= big * 0.5 + small * 0.5, "налезает");
        // Голод прямо над здоровьем (угол слева снизу).
        assert!(y + small <= 0.0 && (x + small * 0.5 - big * 0.5).abs() < 1.0, "{x} {y}");
    }

    /// Доля залитых пикселей кольца примерно равна значению, пустое — без заливки.
    #[test]
    fn ring_fill_follows_value_in_whole_pixels() {
        let c = cfg();
        let fill = [255, 0, 0];
        let count = |f: f32| {
            let img = ring_image(&c, c.size, f, fill, fill);
            let d = img.data.unwrap_or_default();
            d.chunks(4).filter(|p| p[0] > 90 && p[1] < 30 && p[2] < 30).count()
        };
        let full = count(1.0) as f32;
        assert!(full > 0.0);
        assert_eq!(count(0.0), 0);
        let half = count(0.5) as f32 / full;
        assert!((half - 0.5).abs() < 0.08, "{half}");
    }

    #[test]
    fn polygon_corners_fit_inside_image() {
        // Углы шестиугольника слева и справа раньше обрезались краем картинки.
        for sides in [5, 6] {
            let mut c = cfg();
            c.sides = sides;
            let img = ring_image(&c, c.size, 1.0, [9, 9, 9], [9, 9, 9]);
            let n = img.width() as usize;
            let data = img.data.unwrap_or_default();
            let alpha = |x: usize, y: usize| data[(y * n + x) * 4 + 3];
            for i in 0..n {
                for (x, y) in [(0, i), (n - 1, i), (i, 0), (i, n - 1)] {
                    assert_eq!(alpha(x, y), 0, "sides {sides}: край ({x},{y}) закрашен");
                }
            }
        }
    }

    /// Шкалы в левом нижнем углу: веер вверх и вправо от здоровья, ничего не уходит за край экрана.
    #[test]
    fn fan_stays_on_screen_in_bottom_left() {
        let c = cfg();
        let (big, _) = gauge_size(&c, GaugeKind::Health);
        for hard in [false, true] {
            for k in fan(&c, hard) {
                let (small, _) = gauge_size(&c, k);
                let (x, y) = place(&c, k, hard).expect("в веере");
                assert!(x >= -c.margin, "{k:?} за левым краем");
                assert!(y + small <= big + c.margin, "{k:?} за нижним краем");
            }
        }
        assert_eq!(place(&c, GaugeKind::Effects, true), None, "эффекты — кружки под картой");
        assert_eq!(place(&c, GaugeKind::Stamina, false), None);
    }

    #[test]
    fn sides_are_configurable() {
        let mut c = cfg();
        c.sides = 5;
        let five = ring_image(&c, c.size, 1.0, [9, 9, 9], [9, 9, 9]).data.unwrap_or_default();
        c.sides = 6;
        let six = ring_image(&c, c.size, 1.0, [9, 9, 9], [9, 9, 9]).data.unwrap_or_default();
        assert_ne!(five, six);
    }
}
