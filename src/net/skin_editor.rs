//! Окно скина (Prerelease 4.3, этап 1, docs/archive/PRERELEASE_PART4_3_EN.md §2). Открывается кликом по
//! значку «Твой цвет» в Настройки → Мультиплеер (`request_open`). Слева три ползунка: цвет, яркость,
//! второй цвет (руки и ноги) и кнопки «Как по нику» и «Готово»; справа своя фигура, её можно
//! крутить, потянув мышью.
//!
//! Устройство:
//! - Отдельное окно поверх меню: меню перестраивается целиком при каждом изменении, ползунки в нём
//!   дёргались бы. Пока окно открыто (`is_open`), меню не берёт клики, колесо и Esc. Закрытие —
//!   в `PostUpdate`, чтобы закрывший клик или Esc не дошёл до меню в том же кадре.
//! - Фигура та же, что у игроков в сети (`avatar::spawn_rig`, `painted_body`, стойка `avatar::stand`),
//!   на своём слое `LAYER` со своей камерой, светом и фоновым освещением: мир её не видит и не
//!   освещает, камера игрока не меняется. Камера рисует в картинку `PREVIEW` (ближайший пиксель,
//!   как игра), картинка стоит в окне. Фигура далеко внизу (`ORIGIN`), вне всего мира.
//! - Пока ползунок тянут, меняется только своя сетка предпросмотра (перекраска вершин). В `MySkin` и
//!   `skin.txt` значение попадает, когда кнопку отпустили (и при закрытии) — по сети уходит только
//!   это (`net::skin_changed`). «Как по нику» убирает свой скин: цвета снова по нику.
//! - Поворот плавный: мышь задаёт целевой угол, фигура догоняет его экспоненциально.
//!
//! Режим «Лицо» (этап 2, §3): то же окно и та же фигура, слева — выбор лица (`face::FACES`) и
//! кнопки «Дюны» и «Удар», чтобы посмотреть реакции. Открывается кнопкой «:)» (`request_faces`).
//! Выбор сразу в `MyFace` и `face.txt`, по сети — `Msg::Face`.
//!
//! Снимки лиц (только `dev`): `DREAMORE_FACE_EDITOR=<поворот>` — окно лиц,
//! `DREAMORE_FACE_PREVIEW=hurt,dunes` — показать реакции, `DREAMORE_FACE=<n>` — лицо n (не записывается).
//!
//! Снимки (только `dev`): `DREAMORE_SKIN_EDITOR=<поворот, рад>` открывает окно на экране настроек,
//! `DREAMORE_SKIN_EDITOR_SKIN="оттенок,яркость,оттенок2"` — показать этот скин (никуда не записывается).

use super::avatar::{self, Avatar, AvatarAssets, Rig};
use super::face::{self, FaceAnim, FaceAssets, FaceKey};
use super::look::{self, Look, MyFace, MySkin, Skin};
use crate::menu::{MenuDirty, Screen};
use crate::style::{Fonts, horizontal};
use bevy::camera::visibility::RenderLayers;
use bevy::camera::{ClearColorConfig, RenderTarget};
use bevy::core_pipeline::tonemapping::{DebandDither, Tonemapping};
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::render::view::Msaa;
use bevy::ui::RelativeCursorPosition;
use bevy::window::PrimaryWindow;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

/// Слой предпросмотра (5 — руки, 2–3 — вода и тело игрока).
const LAYER: usize = 7;
/// Где стоит фигура предпросмотра: далеко под миром.
const ORIGIN: Vec3 = Vec3::new(0.0, -3000.0, 0.0);
/// Картинка предпросмотра, пиксели; в окне ровно вдвое крупнее при полном размере окна.
const PREVIEW: UVec2 = UVec2::new(162, 216);
/// Окно: ширина, высота и поля (точки).
const PANEL_W: f32 = 820.0;
const PANEL_H: f32 = 480.0;
const PAD: f32 = 24.0;
const TRACK_H: f32 = 22.0;
/// Поворот: радиан на точку мыши и скорость догоняния.
const TURN_PER_PX: f32 = 0.012;
const TURN_RATE: f32 = 14.0;
/// С какого угла фигура видна при открытии (чуть вполоборота).
const START_YAW: f32 = 0.45;

/// Что открыть: 0 — ничего, 1 — скин, 2 — лицо.
static REQUEST: AtomicU8 = AtomicU8::new(0);
static OPEN: AtomicBool = AtomicBool::new(false);

/// Открыть окно (кнопка в меню).
pub fn request_open() {
    REQUEST.store(1, Ordering::Relaxed);
}

/// Открыть окно выбора лица (кнопка «:)»).
pub fn request_faces() {
    REQUEST.store(2, Ordering::Relaxed);
}

/// Окно открыто: меню под ним не отвечает.
pub fn is_open() -> bool {
    OPEN.load(Ordering::Relaxed)
}

pub struct SkinEditorPlugin;

impl Plugin for SkinEditorPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Editor>()
            .add_systems(Update, (dev_open, open, (sliders, turn, buttons, esc).chain()).chain())
            .add_systems(PostUpdate, close);
    }
}

/// Что сейчас тянут мышью.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Grab {
    Slider(usize),
    Turn,
}

#[derive(Resource, Default)]
struct Editor {
    /// Вид по нику (блеск, шероховатость, цвета без скина).
    base: Option<Look>,
    skin: Option<Skin>,
    /// Свой ли скин (иначе — по нику, `MySkin(None)`).
    custom: bool,
    grab: Option<Grab>,
    last_cursor: Option<Vec2>,
    yaw: f32,
    target: f32,
    closing: bool,
    mesh: Handle<Mesh>,
    rig: Option<Rig>,
    figure: Option<Entity>,
    /// Режим «Лицо».
    faces: bool,
    face: u8,
    /// Показ реакций в окне: метки Дюн, крестик (удар — на время, `hold_hurt` — всё время, для снимков).
    dunes: bool,
    hold_hurt: bool,
    anim: Option<FaceAnim>,
}

impl Editor {
    fn look(&self) -> Look {
        let base = self.base.unwrap_or_else(|| look::look_for(""));
        if self.custom { base.with_skin(self.skin) } else { base }
    }

    fn skin(&self) -> Skin {
        self.skin.unwrap_or_else(|| Skin::from_look(&self.look()))
    }

    /// Положение ползунка `i`, 0..1.
    fn value(&self, i: usize) -> f32 {
        let s = self.skin();
        match i {
            0 => s.hue / 360.0,
            1 => s.bright,
            _ => s.hue2 / 360.0,
        }
    }

    fn set(&mut self, i: usize, v: f32) {
        let mut s = self.skin();
        let v = v.clamp(0.0, 1.0);
        match i {
            0 => s.hue = (v * 360.0).min(359.9),
            1 => s.bright = v,
            _ => s.hue2 = (v * 360.0).min(359.9),
        }
        self.skin = Some(s);
        self.custom = true;
    }

    /// Что записать в `MySkin`.
    fn chosen(&self) -> Option<Skin> {
        self.custom.then(|| self.skin().clamped())
    }
}

/// Всё окно и сцена предпросмотра: убирается разом.
#[derive(Component)]
struct EditorPart;

#[derive(Component)]
#[require(crate::cursor::Clickable)]
struct Track(usize);

#[derive(Component)]
struct Knob(usize);

#[derive(Component)]
struct PreviewImage;

#[derive(Component, Clone, Copy, PartialEq)]
#[require(crate::cursor::Clickable)]
enum EdButton {
    Reset,
    Done,
    Dunes,
    Hurt,
}

/// Кнопка-лицо в режиме «Лицо».
#[derive(Component, Clone, Copy)]
#[require(crate::cursor::Clickable)]
struct FaceChoice(u8);

/// Подписи ползунков.
const LABELS: [&str; 3] = ["Цвет", "Яркость", "Второй цвет"];

/// Радуга оттенков для дорожек цвета.
fn hue_stops() -> Vec<Color> {
    (0..=6).map(|i| Color::hsl(i as f32 * 60.0, 0.7, 0.55)).collect()
}

/// Дорожка яркости: от тёмного к светлому выбранного оттенка.
fn bright_stops(hue: f32) -> Vec<Color> {
    [0.0, 0.5, 1.0].iter().map(|b| Color::hsl(hue, 0.7, Skin { hue, bright: *b, hue2: hue }.lightness())).collect()
}

fn track_colors(i: usize, skin: &Skin) -> Vec<Color> {
    if i == 1 { bright_stops(skin.hue) } else { hue_stops() }
}

/// Цвет ручки ползунка — то, что он выбирает.
fn knob_color(i: usize, look: &Look) -> Color {
    if i == 2 { look.color2() } else { look.color() }
}

#[allow(clippy::too_many_arguments)]
fn open(
    mut commands: Commands,
    mut ed: ResMut<Editor>,
    (my, my_face, mut faces): (Res<MySkin>, Res<MyFace>, ResMut<FaceAssets>),
    fonts: Option<Res<Fonts>>,
    assets: Option<Res<AvatarAssets>>,
    mut meshes: ResMut<Assets<Mesh>>,
    (mut materials, mut body_mats): (ResMut<Assets<StandardMaterial>>, ResMut<Assets<super::look::BodyMat>>),
    mut images: ResMut<Assets<Image>>,
) {
    let req = REQUEST.swap(0, Ordering::Relaxed);
    if req == 0 || is_open() {
        return;
    }
    let (Some(fonts), Some(assets)) = (fonts, assets) else {
        return;
    };
    let base = look::look_for(&super::my_nick());
    *ed = Editor { base: Some(base), skin: my.0, custom: my.0.is_some(), yaw: START_YAW, target: START_YAW, faces: req == 2, face: my_face.0, ..default() };
    if crate::DEV {
        let env = |k: &str| std::env::var(k).ok();
        if let Some(yaw) = env("DREAMORE_SKIN_EDITOR").or(env("DREAMORE_FACE_EDITOR")).and_then(|v| v.parse().ok()) {
            (ed.yaw, ed.target) = (yaw, yaw);
        }
        if let Some(s) = std::env::var("DREAMORE_SKIN_EDITOR_SKIN").ok().and_then(|v| parse_skin(&v)) {
            (ed.skin, ed.custom) = (Some(s), true);
        }
        if let Some(f) = env("DREAMORE_FACE").and_then(|v| v.parse().ok()) {
            ed.face = face::clamp(f);
        }
        if let Some(v) = env("DREAMORE_FACE_PREVIEW") {
            (ed.hold_hurt, ed.dunes) = (v.contains("hurt"), v.contains("dunes"));
        }
    }
    let look = ed.look();

    // Сцена предпросмотра: картинка, камера, свет, фигура — всё на слое LAYER.
    let mut image = Image::new_target_texture(PREVIEW.x, PREVIEW.y, TextureFormat::Bgra8UnormSrgb, None);
    image.sampler = ImageSampler::nearest();
    let image = images.add(image);
    let layer = RenderLayers::layer(LAYER);
    let focus = ORIGIN + Vec3::Y * 0.92;
    commands.spawn((
        EditorPart,
        Camera3d::default(),
        Camera { order: -10, clear_color: ClearColorConfig::Custom(Color::NONE), ..default() },
        RenderTarget::Image(image.clone().into()),
        Projection::Perspective(PerspectiveProjection { fov: 36f32.to_radians(), ..default() }),
        Msaa::Off,
        Tonemapping::None,
        DebandDither::Disabled,
        AmbientLight { color: Color::srgb(0.75, 0.85, 1.0), brightness: 500.0, ..default() },
        // Лицо фигуры смотрит в −Z: камера с той стороны.
        Transform::from_translation(ORIGIN + Vec3::new(0.0, 1.0, -3.4)).looking_at(focus, Vec3::Y),
        layer.clone(),
    ));
    commands.spawn((
        EditorPart,
        DirectionalLight { color: Color::srgb(1.0, 0.96, 0.88), illuminance: 9000.0, shadow_maps_enabled: false, ..default() },
        Transform::from_translation(ORIGIN + Vec3::new(-1.6, 3.0, -2.6)).looking_at(focus, Vec3::Y),
        layer.clone(),
    ));
    ed.mesh = avatar::painted_body(&mut meshes, &assets, &look);
    let mat = body_mats.add(look.material());
    let root = commands
        .spawn((EditorPart, Transform::from_translation(ORIGIN).with_rotation(Quat::from_rotation_y(ed.yaw)), Visibility::default()))
        .id();
    let key = FaceKey { face: ed.face, x_eyes: ed.hold_hurt, marks: ed.dunes };
    ed.anim = Some(FaceAnim::new(key));
    let face_parts = (faces.mesh.clone(), faces.material(key, &mut images, &mut materials));
    ed.rig = Some(avatar::spawn_rig(&mut commands, root, &assets, &ed.mesh, &mat, face_parts, Some(layer)));
    let icons: Vec<Handle<Image>> = (0..face::FACES).map(|f| faces.image(FaceKey { face: f, ..default() }, &mut images)).collect();
    let (mode_faces, chosen_face) = (ed.faces, ed.face);
    ed.figure = Some(root);

    // Окно.
    let skin = ed.skin();
    let values: [f32; 3] = std::array::from_fn(|i| ed.value(i));
    commands
        .spawn((
            EditorPart,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.55)),
            GlobalZIndex(60),
        ))
        .with_children(|r| {
            r.spawn((
                Node {
                    width: Val::Px(PANEL_W),
                    height: Val::Px(PANEL_H),
                    max_width: Val::Percent(94.0),
                    max_height: Val::Percent(92.0),
                    padding: UiRect::all(Val::Px(PAD)),
                    column_gap: Val::Px(PAD),
                    border: UiRect::all(Val::Px(3.0)),
                    border_radius: BorderRadius::all(Val::Px(18.0)),
                    ..default()
                },
                BackgroundColor(Color::srgb(0.03, 0.09, 0.25)),
                BorderColor::all(Color::srgba(0.45, 0.78, 1.0, 0.85)),
            ))
            .with_children(|p| {
                // Слева: заголовок, ползунки, кнопки.
                p.spawn(Node { flex_grow: 1.0, flex_basis: Val::Px(0.0), min_width: Val::Px(0.0), flex_direction: FlexDirection::Column, row_gap: Val::Px(20.0), ..default() })
                    .with_children(|l| {
                        if mode_faces {
                            face_side(l, &fonts, &icons, chosen_face, look.color());
                            return;
                        }
                        l.spawn((Text::new("Скин"), fonts.text(30.0), TextColor(Color::WHITE)));
                        for (i, label) in LABELS.iter().enumerate() {
                            slider(l, &fonts, i, label, values[i], &track_colors(i, &skin), knob_color(i, &look));
                        }
                        l.spawn((Text::new("Потяни фигуру мышью, чтобы повернуть"), fonts.text(15.0), TextColor(Color::srgba(1.0, 1.0, 1.0, 0.6))));
                        l.spawn(Node { flex_grow: 1.0, ..default() });
                        l.spawn(Node { column_gap: Val::Px(12.0), ..default() }).with_children(|b| {
                            button(b, &fonts, "Как по нику", EdButton::Reset, 190.0);
                            button(b, &fonts, "Готово", EdButton::Done, 150.0);
                        });
                    });
                // Справа: фигура.
                p.spawn((
                    PreviewImage,
                    RelativeCursorPosition::default(),
                    ImageNode::new(image),
                    Node {
                        height: Val::Percent(100.0),
                        aspect_ratio: Some(PREVIEW.x as f32 / PREVIEW.y as f32),
                        flex_shrink: 0.0,
                        border_radius: BorderRadius::all(Val::Px(12.0)),
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.25)),
                ));
            });
        });
    OPEN.store(true, Ordering::Relaxed);
}

/// Снимки: открыть окно само, как только открылись настройки.
fn dev_open(screen: Res<Screen>, mut done: Local<bool>) {
    if *done || !crate::DEV || *screen != Screen::Settings {
        return;
    }
    *done = true;
    if std::env::var_os("DREAMORE_SKIN_EDITOR").is_some() {
        request_open();
    } else if std::env::var_os("DREAMORE_FACE_EDITOR").is_some() {
        request_faces();
    }
}

/// Рамка выбранного лица и остальных.
const PICKED: Color = Color::WHITE;
const UNPICKED: Color = Color::srgba(1.0, 1.0, 1.0, 0.12);

/// Левая часть в режиме «Лицо»: сетка лиц, показ реакций, «Готово».
fn face_side(l: &mut ChildSpawnerCommands, fonts: &Fonts, icons: &[Handle<Image>], chosen: u8, color: Color) {
    l.spawn((Text::new("Лицо"), fonts.text(30.0), TextColor(Color::WHITE)));
    l.spawn(Node { flex_wrap: FlexWrap::Wrap, column_gap: Val::Px(6.0), row_gap: Val::Px(8.0), ..default() }).with_children(|g| {
        for (i, icon) in icons.iter().enumerate() {
            g.spawn(Node { flex_direction: FlexDirection::Column, align_items: AlignItems::Center, row_gap: Val::Px(4.0), width: Val::Px(96.0), ..default() }).with_children(|c| {
                c.spawn((
                    FaceChoice(i as u8),
                    RelativeCursorPosition::default(),
                    Node { width: Val::Px(64.0), height: Val::Px(64.0), border: UiRect::all(Val::Px(3.0)), border_radius: BorderRadius::MAX, ..default() },
                    BackgroundColor(color),
                    BorderColor::all(if i as u8 == chosen { PICKED } else { UNPICKED }),
                ))
                .with_children(|b| {
                    b.spawn((ImageNode::new(icon.clone()), Node { width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() }, Pickable::IGNORE));
                });
                c.spawn((Text::new(face::NAMES[i].to_string()), fonts.text(14.0), TextColor(Color::srgba(1.0, 1.0, 1.0, 0.8))));
            });
        }
    });
    l.spawn((Text::new("Лицо меняется само: в Дюнах под глазами следы от солнца, при ударе глаза крестиком. Проверь:"), fonts.text(15.0), TextColor(Color::srgba(1.0, 1.0, 1.0, 0.6))));
    l.spawn(Node { column_gap: Val::Px(12.0), ..default() }).with_children(|b| {
        button(b, fonts, "Дюны", EdButton::Dunes, 130.0);
        button(b, fonts, "Удар", EdButton::Hurt, 130.0);
    });
    l.spawn(Node { flex_grow: 1.0, ..default() });
    l.spawn(Node::default()).with_children(|b| button(b, fonts, "Готово", EdButton::Done, 150.0));
}

/// Скин из строки «оттенок,яркость,оттенок2».
pub fn parse_skin(text: &str) -> Option<Skin> {
    let v: Vec<f32> = text.split(',').map(|x| x.trim().parse().ok()).collect::<Option<_>>()?;
    let [hue, bright, hue2] = v[..] else {
        return None;
    };
    Some(Skin { hue, bright, hue2 }.clamped())
}

fn slider(p: &mut ChildSpawnerCommands, fonts: &Fonts, i: usize, label: &str, value: f32, colors: &[Color], knob: Color) {
    p.spawn(Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(8.0), width: Val::Percent(100.0), ..default() }).with_children(|c| {
        c.spawn((Text::new(label.to_string()), fonts.text(18.0), TextColor(Color::WHITE)));
        c.spawn((
            Track(i),
            RelativeCursorPosition::default(),
            Node {
                width: Val::Percent(100.0),
                height: Val::Px(TRACK_H),
                border: UiRect::all(Val::Px(2.0)),
                border_radius: BorderRadius::MAX,
                ..default()
            },
            horizontal(colors),
            BorderColor::all(Color::srgba(0.0, 0.0, 0.0, 0.5)),
        ))
        .with_children(|t| {
            t.spawn((
                Knob(i),
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Percent(value * 100.0),
                    top: Val::Px(-7.0),
                    width: Val::Px(18.0),
                    height: Val::Px(TRACK_H + 10.0),
                    margin: UiRect::left(Val::Px(-9.0)),
                    border: UiRect::all(Val::Px(3.0)),
                    border_radius: BorderRadius::all(Val::Px(7.0)),
                    ..default()
                },
                BackgroundColor(knob),
                BorderColor::all(Color::WHITE),
                Pickable::IGNORE,
            ));
        });
    });
}

fn button(p: &mut ChildSpawnerCommands, fonts: &Fonts, label: &str, act: EdButton, width: f32) {
    p.spawn((
        act,
        RelativeCursorPosition::default(),
        Node {
            width: Val::Px(width),
            height: Val::Px(46.0),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            border: UiRect::all(Val::Px(2.0)),
            border_radius: BorderRadius::all(Val::Px(23.0)),
            ..default()
        },
        BackgroundColor(Color::srgba(0.10, 0.46, 0.96, 0.92)),
        BorderColor::all(Color::srgba(1.0, 1.0, 1.0, 0.7)),
    ))
    .with_children(|b| {
        b.spawn((Text::new(label.to_string()), fonts.text(20.0), TextColor(Color::WHITE), Pickable::IGNORE));
    });
}

/// Перекрасить предпросмотр и ползунки под текущий выбор.
fn refresh(
    ed: &Editor,
    meshes: &mut Assets<Mesh>,
    assets: &AvatarAssets,
    knobs: &mut Query<(&Knob, &mut Node, &mut BackgroundColor)>,
    tracks: &mut Query<(&Track, &mut BackgroundGradient)>,
) {
    let look = ed.look();
    if let Some(mut mesh) = meshes.get_mut(&ed.mesh) {
        avatar::paint(&mut mesh, &assets.share, &look);
    }
    for (k, mut node, mut bg) in knobs.iter_mut() {
        node.left = Val::Percent(ed.value(k.0) * 100.0);
        bg.0 = knob_color(k.0, &look);
    }
    let skin = ed.skin();
    for (t, mut g) in tracks.iter_mut() {
        if t.0 == 1 {
            *g = horizontal(&track_colors(1, &skin));
        }
    }
}

/// Записать выбор в `MySkin` и `skin.txt`, если он поменялся.
fn commit(ed: &Editor, my: &mut MySkin) {
    let chosen = ed.chosen();
    if my.0 == chosen {
        return;
    }
    my.0 = chosen;
    match chosen {
        Some(s) => look::store_skin(s),
        None => look::clear_skin(),
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn sliders(
    mouse: Res<ButtonInput<MouseButton>>,
    mut ed: ResMut<Editor>,
    mut my: ResMut<MySkin>,
    assets: Option<Res<AvatarAssets>>,
    mut meshes: ResMut<Assets<Mesh>>,
    track_pos: Query<(&Track, &RelativeCursorPosition)>,
    preview: Query<&RelativeCursorPosition, With<PreviewImage>>,
    mut knobs: Query<(&Knob, &mut Node, &mut BackgroundColor)>,
    mut tracks: Query<(&Track, &mut BackgroundGradient)>,
) {
    if !is_open() || ed.closing {
        return;
    }
    let Some(assets) = assets else {
        return;
    };
    if mouse.just_pressed(MouseButton::Left) {
        ed.grab = track_pos.iter().find(|(_, c)| c.cursor_over()).map(|(t, _)| Grab::Slider(t.0));
        if ed.grab.is_none() && preview.iter().any(|c| c.cursor_over()) {
            ed.grab = Some(Grab::Turn);
            ed.last_cursor = None;
        }
    }
    if let Some(Grab::Slider(i)) = ed.grab {
        // Пока кнопка зажата, ползунок идёт за мышью и за краями дорожки.
        if let Some(x) = track_pos.iter().find(|(t, _)| t.0 == i).and_then(|(_, c)| c.normalized).map(|n| n.x + 0.5)
            && (x.clamp(0.0, 1.0) - ed.value(i)).abs() > 1e-4
        {
            ed.set(i, x);
            refresh(&ed, &mut meshes, &assets, &mut knobs, &mut tracks);
        }
    }
    if mouse.just_released(MouseButton::Left) || !mouse.pressed(MouseButton::Left) {
        if matches!(ed.grab, Some(Grab::Slider(_))) {
            commit(&ed, &mut my);
        }
        ed.grab = None;
    }
}

/// Поворот фигуры мышью, плавно; стойка каждый кадр (суставы появляются кадром позже).
#[allow(clippy::too_many_arguments)]
fn turn(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut ed: ResMut<Editor>,
    window: Query<&Window, With<PrimaryWindow>>,
    mut joints: Query<&mut Transform, Without<Avatar>>,
    mut faces: ResMut<FaceAssets>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    if !is_open() {
        return;
    }
    let cursor = window.single().ok().and_then(|w| w.cursor_position());
    if ed.grab == Some(Grab::Turn) {
        if let (Some(c), Some(last)) = (cursor, ed.last_cursor) {
            ed.target += (c.x - last.x) * TURN_PER_PX;
        }
        ed.last_cursor = cursor;
    }
    let dt = time.delta_secs();
    let k = 1.0 - (-TURN_RATE * dt).exp();
    ed.yaw += (ed.target - ed.yaw) * k;
    if let Some(rig) = ed.rig {
        avatar::stand(&rig, &mut joints);
        // Лицо: выбор и показ реакций, смена морганием.
        let (face, dunes, hold) = (ed.face, ed.dunes, ed.hold_hurt);
        if let Some(anim) = ed.anim.as_mut() {
            let want = FaceKey { face, x_eyes: hold || anim.hurting(), marks: dunes };
            let (swap, squash) = anim.step(want, dt);
            if let Some(key) = swap {
                commands.entity(rig.face).insert(MeshMaterial3d(faces.material(key, &mut images, &mut materials)));
            }
            if let Ok(mut t) = joints.get_mut(rig.face) {
                t.scale.y = squash;
            }
        }
    }
    if let Some(root) = ed.figure
        && let Ok(mut t) = joints.get_mut(root)
    {
        t.rotation = Quat::from_rotation_y(ed.yaw);
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn buttons(
    mouse: Res<ButtonInput<MouseButton>>,
    mut ed: ResMut<Editor>,
    mut my: ResMut<MySkin>,
    assets: Option<Res<AvatarAssets>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut q: Query<(&EdButton, &RelativeCursorPosition, &mut BackgroundColor), Without<Knob>>,
    mut knobs: Query<(&Knob, &mut Node, &mut BackgroundColor)>,
    mut tracks: Query<(&Track, &mut BackgroundGradient)>,
    (mut choices, mut my_face): (Query<(&FaceChoice, &RelativeCursorPosition, &mut BorderColor)>, ResMut<MyFace>),
) {
    if !is_open() || ed.closing {
        return;
    }
    let mut hit = None;
    for (b, c, mut bg) in &mut q {
        let over = c.cursor_over();
        let want = if over {
            Color::srgb(0.26, 0.68, 1.0)
        } else if *b == EdButton::Dunes && ed.dunes {
            Color::srgb(0.95, 0.62, 0.18)
        } else {
            Color::srgba(0.10, 0.46, 0.96, 0.92)
        };
        if bg.0 != want {
            bg.0 = want;
        }
        if over && mouse.just_pressed(MouseButton::Left) {
            hit = Some(*b);
        }
    }
    // Лицо: выбор сразу записывается.
    if mouse.just_pressed(MouseButton::Left)
        && let Some(f) = choices.iter().find(|(_, c, _)| c.cursor_over()).map(|(f, ..)| f.0)
    {
        ed.face = f;
        if my_face.0 != f {
            my_face.0 = f;
            look::store_face(f);
        }
        for (c, _, mut border) in &mut choices {
            *border = BorderColor::all(if c.0 == f { PICKED } else { UNPICKED });
        }
    }
    match hit {
        Some(EdButton::Done) => ed.closing = true,
        Some(EdButton::Dunes) => ed.dunes = !ed.dunes,
        Some(EdButton::Hurt) => {
            if let Some(a) = ed.anim.as_mut() {
                a.hit();
            }
        }
        Some(EdButton::Reset) => {
            ed.custom = false;
            ed.skin = None;
            commit(&ed, &mut my);
            if let Some(assets) = assets {
                refresh(&ed, &mut meshes, &assets, &mut knobs, &mut tracks);
            }
        }
        None => {}
    }
}

fn esc(keys: Res<ButtonInput<KeyCode>>, mut ed: ResMut<Editor>, screen: Res<Screen>) {
    if !is_open() {
        return;
    }
    // Окно живёт только в настройках: ушли оттуда (пауза по потере фокуса и т. п.) — закрыть.
    if keys.just_pressed(KeyCode::Escape) || *screen != Screen::Settings {
        ed.closing = true;
    }
}

fn close(
    mut commands: Commands,
    mut ed: ResMut<Editor>,
    mut my: ResMut<MySkin>,
    mut dirty: ResMut<MenuDirty>,
    parts: Query<Entity, With<EditorPart>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    if !ed.closing {
        return;
    }
    commit(&ed, &mut my);
    for e in &parts {
        commands.entity(e).try_despawn();
    }
    meshes.remove(&ed.mesh);
    *ed = Editor::default();
    OPEN.store(false, Ordering::Relaxed);
    // Значок «Твой цвет» в меню — с новым цветом.
    dirty.0 = true;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sliders_map_to_skin() {
        let mut ed = Editor { base: Some(look::look_for("Bob")), ..default() };
        assert_eq!(ed.chosen(), None);
        ed.set(0, 0.5);
        ed.set(1, 2.0);
        ed.set(2, 1.0);
        let s = ed.chosen().unwrap();
        assert!((s.hue - 180.0).abs() < 1e-3);
        assert_eq!(s.bright, 1.0);
        assert!(s.hue2 < 360.0 && s.hue2 > 359.0);
        assert!((ed.value(0) - 0.5).abs() < 1e-4);
        // Без своего скина ползунки стоят там, где вид по нику.
        let fresh = Editor { base: Some(look::look_for("Bob")), ..default() };
        assert!((fresh.value(0) * 360.0 - look::look_for("Bob").hue).abs() < 1e-3);
    }
}
