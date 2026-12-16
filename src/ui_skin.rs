//! Скины окон станций (UiSkinPlugin): верстак, печь, сундук — только вид, поведение окон прежнее.
//!
//! Данные — `assets/ui/skins.ron` (перечитывается на ходу), картинки — `assets/ui/*.png`
//! (`python tools/build_ui_skins.py`). Рамка окна режется на 9 частей (TextureSlicer), украшения
//! привязаны к углам и краям, у печи внизу угли, пламя по кадрам, искры и тёплая полоса света.
//! Общие части: табличка заголовка, строки списка (обычная/под мышью/нажатая), пиксельная полоса
//! прокрутки, кнопка закрытия, появление окна ступеньками. Звуки — крючок `UiSound`.
//! Проверка: `/gallery workbench|furnace|chest` и снимки в 1080p/1440p (scripts/ui_gallery.ps1).

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::ui::RelativeCursorPosition;
use bevy::ui::widget::NodeImageMode;
use serde::Deserialize;
use std::time::SystemTime;

const FILE: &str = "ui/skins.ron";

#[derive(Deserialize, Clone, Debug)]
pub struct Slice {
    pub image: String,
    pub border: f32,
}

#[derive(Deserialize, Clone, Copy, Debug)]
pub enum Anchor {
    TopLeft,
    Top,
    TopRight,
    Left,
    Right,
    BottomLeft,
    Bottom,
    BottomRight,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Deco {
    pub image: String,
    pub anchor: Anchor,
    pub offset: (f32, f32),
    /// Ширина 0 — на всю ширину окна.
    pub size: (f32, f32),
    /// Резать на 3 части по ширине с таким краем (крышка сундука).
    #[serde(default)]
    pub slice: Option<f32>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Fire {
    pub coals: String,
    pub frames: Vec<String>,
    pub fps: f32,
    pub coals_h: f32,
    pub flame_h: f32,
    pub glow: String,
    pub glow_h: f32,
    pub sparks: u32,
}

#[derive(Deserialize, Clone, Debug)]
pub struct StationSkin {
    pub panel: Slice,
    #[serde(default)]
    pub pad: Option<Slice>,
    #[serde(default)]
    pub decorations: Vec<Deco>,
    #[serde(default)]
    pub fire: Option<Fire>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct SkinFile {
    pub workbench: StationSkin,
    pub furnace: StationSkin,
    pub chest: StationSkin,
    pub anvil: StationSkin,
    pub title: Slice,
    pub row: Slice,
    pub row_hover: Slice,
    pub row_selected: Slice,
    pub scroll_track: Slice,
    pub scroll_thumb: Slice,
    pub close: String,
    pub close_hover: String,
    pub open_frames: Vec<f32>,
    pub open_frame_secs: f32,
}

/// Скин и загруженные картинки.
#[derive(Resource, Clone)]
pub struct UiSkin {
    pub file: SkinFile,
    images: HashMap<String, Handle<Image>>,
    /// Меняется при перечитывании: окна пересобирают украшения.
    pub version: u32,
}

impl UiSkin {
    pub fn img(&self, path: &str) -> Handle<Image> {
        self.images.get(path).cloned().unwrap_or_default()
    }

    /// Картинка, нарезанная на 9 частей.
    pub fn sliced(&self, s: &Slice) -> ImageNode {
        ImageNode::new(self.img(&s.image)).with_mode(NodeImageMode::Sliced(TextureSlicer {
            border: BorderRect::all(s.border),
            center_scale_mode: SliceScaleMode::Tile { stretch_value: 1.0 },
            sides_scale_mode: SliceScaleMode::Tile { stretch_value: 1.0 },
            max_corner_scale: 1.0,
        }))
    }

    fn load(server: &AssetServer, version: u32) -> Option<UiSkin> {
        let path = crate::assets_dir().join(FILE);
        let file: SkinFile = match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|s| ron::from_str(&s).map_err(|e| e.to_string())) {
            Ok(f) => f,
            Err(e) => {
                warn!("{}: {e} — окна станций по-старому", path.display());
                return None;
            }
        };
        let mut names: Vec<String> = vec![
            file.title.image.clone(),
            file.row.image.clone(),
            file.row_hover.image.clone(),
            file.row_selected.image.clone(),
            file.scroll_track.image.clone(),
            file.scroll_thumb.image.clone(),
            file.close.clone(),
            file.close_hover.clone(),
        ];
        for st in [&file.workbench, &file.furnace, &file.chest, &file.anvil] {
            names.push(st.panel.image.clone());
            names.extend(st.pad.iter().map(|p| p.image.clone()));
            names.extend(st.decorations.iter().map(|d| d.image.clone()));
            if let Some(f) = &st.fire {
                names.push(f.coals.clone());
                names.push(f.glow.clone());
                names.extend(f.frames.iter().cloned());
            }
        }
        let images = names.into_iter().map(|n| (n.clone(), server.load(n))).collect();
        Some(UiSkin { file, images, version })
    }
}

/// Крючок для звуков интерфейса (звуков пока нет): open, close, hover, click.
#[derive(Message, Clone, Debug)]
pub struct UiSound(pub &'static str);

/// Часть скина, вставленная в окно (снимается при смене станции).
#[derive(Component)]
pub struct SkinPart;

/// Подложка под списком (верстак): её место задаёт craft::art по списку.
#[derive(Component)]
pub struct SkinPad;

#[derive(Component)]
struct FireFlame;

#[derive(Component)]
struct Spark(u32);

/// Кнопка закрытия окна.
#[derive(Component)]
#[require(crate::cursor::Clickable)]
pub struct CloseButton;

pub struct UiSkinPlugin;

impl Plugin for UiSkinPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<UiSound>()
            .add_systems(Startup, setup)
            .add_systems(Update, (reload, animate_fire, close_button, log_sounds, gallery_cmd));
    }
}

fn setup(mut commands: Commands, server: Res<AssetServer>) {
    if let Some(s) = UiSkin::load(&server, 1) {
        commands.insert_resource(s);
    }
}

fn reload(
    mut commands: Commands,
    time: Res<Time>,
    server: Res<AssetServer>,
    skin: Option<Res<UiSkin>>,
    mut next: Local<f32>,
    mut stamp: Local<Option<SystemTime>>,
) {
    if time.elapsed_secs() < *next {
        return;
    }
    *next = time.elapsed_secs() + 1.0;
    let Ok(m) = std::fs::metadata(crate::assets_dir().join(FILE)).and_then(|m| m.modified()) else {
        return;
    };
    if stamp.is_some_and(|s| s != m) {
        let v = skin.map_or(1, |s| s.version + 1);
        if let Some(s) = UiSkin::load(&server, v) {
            commands.insert_resource(s);
            info!("skins.ron перечитан");
        }
    }
    *stamp = Some(m);
}

/// Узел, привязанный к углу или краю окна.
fn anchored(a: Anchor, off: (f32, f32), size: (f32, f32)) -> Node {
    let mut n = Node {
        position_type: PositionType::Absolute,
        width: if size.0 > 0.0 { Val::Px(size.0) } else { Val::Percent(100.0) },
        height: Val::Px(size.1),
        ..default()
    };
    let (x, y) = off;
    let center = |n: &mut Node| {
        if size.0 > 0.0 {
            n.left = Val::Percent(50.0);
            n.margin.left = Val::Px(-size.0 / 2.0 + x);
        } else {
            n.left = Val::Px(x);
        }
    };
    match a {
        Anchor::TopLeft => {
            n.left = Val::Px(x);
            n.top = Val::Px(y);
        }
        Anchor::Top => {
            center(&mut n);
            n.top = Val::Px(y);
        }
        Anchor::TopRight => {
            n.right = Val::Px(-x);
            n.top = Val::Px(y);
        }
        Anchor::Left => {
            n.left = Val::Px(x);
            n.top = Val::Percent(50.0);
            n.margin.top = Val::Px(-size.1 / 2.0 + y);
        }
        Anchor::Right => {
            n.right = Val::Px(-x);
            n.top = Val::Percent(50.0);
            n.margin.top = Val::Px(-size.1 / 2.0 + y);
        }
        Anchor::BottomLeft => {
            n.left = Val::Px(x);
            n.bottom = Val::Px(-y);
        }
        Anchor::Bottom => {
            center(&mut n);
            n.bottom = Val::Px(-y);
        }
        Anchor::BottomRight => {
            n.right = Val::Px(-x);
            n.bottom = Val::Px(-y);
        }
    }
    n
}

/// Вставить в окно украшения, подложку и огонь станции (дети узла фона).
pub fn spawn_parts(parent: &mut ChildSpawnerCommands, st: &StationSkin, skin: &UiSkin) {
    if let Some(pad) = &st.pad {
        parent.spawn((
            SkinPart,
            SkinPad,
            Node { position_type: PositionType::Absolute, ..default() },
            skin.sliced(pad),
        ));
    }
    if let Some(f) = &st.fire {
        let b = st.panel.border;
        parent
            .spawn((
                SkinPart,
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(b),
                    right: Val::Px(b),
                    bottom: Val::Px(b),
                    height: Val::Px(f.glow_h),
                    overflow: Overflow::clip(),
                    ..default()
                },
            ))
            .with_children(|fire| {
                let strip = |bottom: f32, h: f32| Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(0.0),
                    right: Val::Px(0.0),
                    bottom: Val::Px(bottom),
                    height: Val::Px(h),
                    ..default()
                };
                let tiled = NodeImageMode::Tiled { tile_x: true, tile_y: false, stretch_value: 1.0 };
                fire.spawn((strip(0.0, f.glow_h), ImageNode::new(skin.img(&f.glow)).with_mode(NodeImageMode::Stretch)));
                fire.spawn((FireFlame, strip(f.coals_h - 8.0, f.flame_h), ImageNode::new(skin.img(f.frames.first().map_or("", |s| s))).with_mode(tiled.clone())));
                fire.spawn((strip(0.0, f.coals_h), ImageNode::new(skin.img(&f.coals)).with_mode(tiled)));
                for i in 0..f.sparks {
                    fire.spawn((
                        Spark(i),
                        Node { position_type: PositionType::Absolute, width: Val::Px(4.0), height: Val::Px(4.0), ..default() },
                        BackgroundColor(Color::srgb(1.0, 0.75, 0.3)),
                    ));
                }
            });
    }
    for d in &st.decorations {
        let mut img = ImageNode::new(skin.img(&d.image)).with_mode(NodeImageMode::Stretch);
        if let Some(b) = d.slice {
            img = img.with_mode(NodeImageMode::Sliced(TextureSlicer {
                border: BorderRect::axes(b, 0.0),
                center_scale_mode: SliceScaleMode::Tile { stretch_value: 1.0 },
                sides_scale_mode: SliceScaleMode::Tile { stretch_value: 1.0 },
                max_corner_scale: 1.0,
            }));
        }
        parent.spawn((SkinPart, anchored(d.anchor, d.offset, d.size), img));
    }
}

/// Пламя по кадрам, искры поднимаются от углей ступеньками по 2 точки.
fn animate_fire(
    time: Res<Time>,
    skin: Option<Res<UiSkin>>,
    mut flames: Query<&mut ImageNode, With<FireFlame>>,
    mut sparks: Query<(&Spark, &mut Node, &mut BackgroundColor)>,
) {
    let Some(skin) = skin else {
        return;
    };
    let Some(f) = skin.file.furnace.fire.as_ref() else {
        return;
    };
    let t = time.elapsed_secs();
    if !f.frames.is_empty() {
        let i = (t * f.fps) as usize % f.frames.len();
        let want = skin.img(&f.frames[i]);
        for mut img in &mut flames {
            if img.image != want {
                img.image = want.clone();
            }
        }
    }
    for (s, mut node, mut bg) in &mut sparks {
        // Каждая искра: своя колонка и период; поднимается и гаснет.
        let seed = s.0 as f32 * 7.31;
        let period = 1.1 + (seed * 0.37).fract() * 0.9;
        let u = ((t + seed) / period).fract();
        let x = ((seed * 0.618).fract() * 92.0 + (u * 9.0 + seed).sin() * 3.0).round() * 2.0 / 2.0;
        let y = (f.coals_h + u * (f.glow_h - f.coals_h)) / 2.0;
        node.left = Val::Percent(x.clamp(2.0, 96.0));
        node.bottom = Val::Px(y.floor() * 2.0);
        let a = if u < 0.75 { 1.0 } else { 0.4 };
        bg.0 = if u < 0.4 { Color::srgba(1.0, 0.92, 0.55, a) } else { Color::srgba(1.0, 0.55, 0.2, a) };
    }
}

/// Кнопка закрытия: подсветка под мышью, клик закрывает окно.
#[allow(clippy::type_complexity)]
fn close_button(
    mouse: Res<ButtonInput<MouseButton>>,
    skin: Option<Res<UiSkin>>,
    mut ui: ResMut<crate::inventory::InventoryUi>,
    mut inv: ResMut<crate::inventory::Inventory>,
    mut q: Query<(&RelativeCursorPosition, &mut ImageNode), With<CloseButton>>,
    mut sounds: MessageWriter<UiSound>,
    mut was_over: Local<bool>,
) {
    let Some(skin) = skin else {
        return;
    };
    for (cur, mut img) in &mut q {
        let over = cur.cursor_over();
        let want = skin.img(if over { &skin.file.close_hover } else { &skin.file.close });
        if img.image != want {
            img.image = want;
        }
        if over && !*was_over {
            sounds.write(UiSound("hover"));
        }
        *was_over = over;
        if over && ui.open && mouse.just_pressed(MouseButton::Left) {
            crate::inventory::set_open(&mut ui, &mut inv, false);
            sounds.write(UiSound("close"));
        }
    }
}

fn log_sounds(mut sounds: MessageReader<UiSound>) {
    for s in sounds.read() {
        debug!("звук интерфейса: {}", s.0);
    }
}

/// Кнопка закрытия в правом верхнем углу окна.
pub fn spawn_close(parent: &mut ChildSpawnerCommands, skin: &UiSkin) {
    parent.spawn((
        CloseButton,
        RelativeCursorPosition::default(),
        Node {
            position_type: PositionType::Absolute,
            right: Val::Px(8.0),
            top: Val::Px(8.0),
            width: Val::Px(22.0),
            height: Val::Px(22.0),
            ..default()
        },
        ImageNode::new(skin.img(&skin.file.close)),
        ZIndex(5),
    ));
}

/// /gallery workbench|furnace|chest — поставить станцию рядом, выдать примеры и открыть окно.
fn gallery_cmd(mut cmds: MessageReader<crate::chat::ChatCommand>, mut chat: ResMut<crate::chat::ChatState>) {
    for crate::chat::ChatCommand(c) in cmds.read() {
        let parts: Vec<&str> = c.split_whitespace().collect();
        let list: &[&str] = match parts.as_slice() {
            ["gallery", "workbench"] => &["/place workbench", "/give @s wood 64", "/give @s rope 9", "/give @s stone 40", "/give @s fiber 12", "/inv"],
            ["gallery", "furnace"] => &["/place furnace", "/give @s ironore 6", "/give @s goldore 4", "/give @s charcoal 9", "/give @s sand 12", "/give @s wood 20", "/give @s sardine 2", "/inv"],
            ["gallery", "chest"] => &["/place chest", "/give @s wood 20", "/give @s ruby 3", "/give @s bread 5", "/chest"],
            _ => continue,
        };
        chat.pending.extend(list.iter().map(|s| (*s).to_string()));
    }
}
