//! Анимации предмета в руке на данных (ViewmodelAnimPlugin).
//!
//! Клипы и параметры предметов — `assets/animations/<инструмент>.ron`, общие — `common.ron`
//! (перечитываются на ходу). Проигрывает их `hands::animate`; здесь — библиотека, события,
//! своя камера руки, превью (/anim) и съёмка плёнки кадров (DREAMORE_FILMSTRIP).
//!
//! Цепочка удара: клик → клип (`ToolSwingStarted`) → на доле `ImpactFrame` — `hands::Strike`
//! (по нему mining считает добычу, как раньше) и `ToolImpact` (куда попали) → хитстоп (плавное
//! замедление часов клипа, `common.hitstop`), если что-то задели.

pub mod clip;
pub mod feel;
// Готовый модуль: не правим, только стиль clippy глушим здесь.
#[allow(clippy::collapsible_if, dead_code)]
pub mod viewmodel_anim;
pub mod bridge;
pub mod eating;
pub mod eating_clips;
#[cfg(test)]
mod tests;

use crate::inventory::{Inventory, Item, Stack, Tool};
use crate::player::PlayerCamera;
use bevy::camera::{ClearColorConfig, RenderTarget};
use bevy::camera::visibility::RenderLayers;
use bevy::core_pipeline::tonemapping::{DebandDither, Tonemapping};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
pub use clip::{ClipEvent, Common, HitShape, ToolAnim, ViewmodelClip};
use std::time::SystemTime;

/// Слой камеры руки: его видит только она.
pub const VIEWMODEL_LAYER: usize = 5;

/// Файлы библиотеки и запасные копии (если файла нет или в нём ошибка).
const TOOL_FILES: [(Tool, &str, &str); 5] = [
    (Tool::Pickaxe, "pickaxe", include_str!("../../assets/animations/pickaxe.ron")),
    (Tool::Hammer, "hammer", include_str!("../../assets/animations/hammer.ron")),
    (Tool::Axe, "axe", include_str!("../../assets/animations/axe.ron")),
    (Tool::Sword, "sword", include_str!("../../assets/animations/sword.ron")),
    (Tool::Scythe, "scythe", include_str!("../../assets/animations/scythe.ron")),
];
const COMMON: &str = include_str!("../../assets/animations/common.ron");
/// Осмотр на H: `assets/animations/inspect/<имя>.ron` (пишет tools/hmi_inspect_gen.py).
const INSPECT_FILES: [(Tool, &str, &str); 3] = [
    (Tool::Sword, "sword", include_str!("../../assets/animations/inspect/sword.ron")),
    (Tool::Axe, "axe", include_str!("../../assets/animations/inspect/axe.ron")),
    (Tool::Hammer, "hammer", include_str!("../../assets/animations/inspect/hammer.ron")),
];

/// Клипы всех инструментов и общие настройки.
#[derive(Resource, Clone, Debug, Default)]
pub struct AnimLibrary {
    pub common: Common,
    pub tools: HashMap<Tool, ToolAnim>,
}

impl AnimLibrary {
    pub fn get(&self, tool: Tool) -> Option<&ToolAnim> {
        self.tools.get(&tool)
    }

    pub fn clip(&self, tool: Tool, name: &str) -> Option<&ViewmodelClip> {
        self.tools.get(&tool).and_then(|t| t.clips.get(name))
    }

    /// Только встроенные копии файлов (для тестов).
    #[cfg(test)]
    pub fn embedded() -> AnimLibrary {
        let common = parse(COMMON).unwrap_or_default();
        let mut tools = HashMap::default();
        for (tool, name, embedded) in TOOL_FILES {
            match parse::<ToolAnim>(embedded) {
                Ok(t) => {
                    tools.insert(tool, t);
                }
                Err(e) => panic!("{name}.ron: {e}"),
            }
        }
        for (tool, name, embedded) in INSPECT_FILES {
            let set = parse::<clip::InspectSet>(embedded).unwrap_or_else(|e| panic!("inspect/{name}.ron: {e}"));
            if let Some(t) = tools.get_mut(&tool) {
                t.add_inspect(set);
            }
        }
        AnimLibrary { common, tools }
    }

    pub fn load() -> AnimLibrary {
        let dir = crate::assets_dir().join("animations");
        let common = read(&dir.join("common.ron"), COMMON).unwrap_or_default();
        let mut tools = HashMap::default();
        for (tool, name, embedded) in TOOL_FILES {
            if let Some(t) = read::<ToolAnim>(&dir.join(format!("{name}.ron")), embedded) {
                tools.insert(tool, t);
            }
        }
        for (tool, name, embedded) in INSPECT_FILES {
            if let Some(set) = read::<clip::InspectSet>(&dir.join("inspect").join(format!("{name}.ron")), embedded)
                && let Some(t) = tools.get_mut(&tool)
            {
                t.add_inspect(set);
            }
        }
        AnimLibrary { common, tools }
    }
}

/// Разбор RON: необязательные поля пишутся без Some() (implicit_some), BOM в начале не мешает.
pub fn parse<T: serde::de::DeserializeOwned>(text: &str) -> Result<T, String> {
    ron::Options::default()
        .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
        .from_str::<T>(text.trim_start_matches('\u{feff}'))
        .map_err(|e| e.to_string())
}

/// Файл, при ошибке — встроенная копия (ошибку пишем в лог).
fn read<T: serde::de::DeserializeOwned>(path: &std::path::Path, embedded: &str) -> Option<T> {
    let from_file = std::fs::read_to_string(path).map_err(|e| e.to_string()).and_then(|s| parse::<T>(&s));
    match from_file {
        Ok(v) => Some(v),
        Err(e) => {
            warn!("{}: {e} — беру встроенную копию", path.display());
            parse::<T>(embedded).map_err(|e| warn!("встроенная {}: {e}", path.display())).ok()
        }
    }
}

/// Что под прицелом в момент удара (пишет `mining::aim`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TargetKind {
    #[default]
    None,
    Ground,
    Tree,
    Rock,
    Bush,
    Ore,
}

#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct AimHit {
    pub kind: TargetKind,
    pub point: Option<Vec3>,
    pub normal: Option<Vec3>,
}

/// Начался удар.
#[derive(Message, Clone, Debug)]
pub struct ToolSwingStarted {
    pub tool: Tool,
    pub variation: usize,
    pub clip: String,
}

/// Кадр попадания удара.
#[derive(Message, Clone, Copy, Debug)]
pub struct ToolImpact {
    pub tool: Tool,
    pub target_kind: TargetKind,
    pub hit_point: Option<Vec3>,
    pub normal: Option<Vec3>,
    pub shape: HitShape,
}

/// Крючок для звука клипа (звуков инструментов пока нет).
#[derive(Message, Clone, Debug)]
pub struct ToolSound {
    pub tool: Tool,
    pub name: String,
}

/// Превью анимаций (/anim): клип держанного инструмента, пауза, перемотка, замедление.
#[derive(Resource, Clone, Debug)]
pub struct AnimPreview {
    pub active: bool,
    pub clip: Option<String>,
    pub t: f32,
    pub playing: bool,
    pub speed: f32,
    /// Последние события (для панели превью).
    pub last: String,
    /// Готовая поза (кадр симуляции для плёнки) вместо позы клипа в доле `t`.
    pub rig: Option<clip::RigPose>,
}

impl Default for AnimPreview {
    fn default() -> Self {
        AnimPreview { active: false, clip: None, t: 0.0, playing: true, speed: 1.0, last: String::new(), rig: None }
    }
}

/// Сколько кадров на клип в плёнке.
pub const FILM_FRAMES: usize = 16;

/// Инструменты с ударами на клипах.
#[cfg(test)]
pub const SWING_TOOLS: [(Item, Tool, &str); 5] = [
    (Item::Axe, Tool::Axe, "axe"),
    (Item::Sword, Tool::Sword, "sword"),
    (Item::Pickaxe, Tool::Pickaxe, "pickaxe"),
    (Item::Scythe, Tool::Scythe, "scythe"),
    (Item::Hammer, Tool::Hammer, "hammer"),
];

/// Движение головы инструмента по кадрам при `fps`: позиция, скорость, ускорение и рывок (jerk)
/// в осях камеры. Пишет `<id>_<клип>_motion_<fps>.txt`; возвращает кадры (t, позиция головы, удар ли).
#[cfg(test)]
pub fn write_motion(dir: &std::path::Path, id: &str, item: Item, anim: &ToolAnim, common: &Common, name: &str, fps: f32) -> Vec<(f32, Vec3, bool)> {
    let head = crate::hands::tool_head(item, Some(anim));
    let frames = feel::simulate_fps(anim, common, name, 7, 0.0, head, 0, fps);
    let pts: Vec<(f32, Vec3, bool)> =
        frames.iter().enumerate().map(|(i, f)| (i as f32 / fps, f.rig.to_camera(head), f.events.contains(&ClipEvent::ImpactFrame))).collect();
    let dt = 1.0 / fps;
    let mut s = String::from("# t head_x head_y head_z speed accel jerk impact (m, m/s, m/s2, m/s3)\n");
    let (mut v0, mut a0) = (None::<Vec3>, None::<Vec3>);
    for (i, (t, p, hit)) in pts.iter().enumerate() {
        let v = (i > 0).then(|| (*p - pts[i - 1].1) / dt);
        let a = v.zip(v0).map(|(v, v0)| (v - v0) / dt);
        let j = a.zip(a0).map(|(a, a0)| (a - a0) / dt);
        s.push_str(&format!(
            "{t:.5} {:.5} {:.5} {:.5} {:.4} {:.3} {:.2} {}\n",
            p.x,
            p.y,
            p.z,
            v.map_or(0.0, |v| v.length()),
            a.map_or(0.0, |a| a.length()),
            j.map_or(0.0, |j| j.length()),
            u8::from(*hit)
        ));
        v0 = v;
        a0 = a;
    }
    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::write(dir.join(format!("{id}_{name}_motion_{}.txt", fps as u32)), s);
    pts
}

/// Симуляция удара для плёнки и графиков: первый удар (seed 7) и следующий за ним (seed 7, после
/// одного удара — другой разброс и чуть усталости). Пишет в `dir`:
/// `<id>_<клип>_trail.txt` (t, хват x y, голова x y — экран −1..1), `<id>_<клип>_trail2.txt`
/// (то же для второго удара) и `<id>_<клип>_speed.txt` (t, °/с плеча, инструмента, кисти; кадр удара).
/// Возвращает кадры первого удара.
pub fn write_sim(dir: &std::path::Path, id: &str, item: Item, anim: &ToolAnim, common: &Common, name: &str, aspect: f32) -> Vec<feel::Frame> {
    let head = crate::hands::tool_head(item, Some(anim));
    let a = feel::simulate(anim, common, name, 7, 0.0, head, 0);
    let b = feel::simulate(anim, common, name, 7, 0.0, head, 1);
    let trail = |frames: &[feel::Frame]| {
        let mut out = String::from("# t grip_x grip_y head_x head_y\n");
        let n = frames.len().max(2) - 1;
        let mut impact = -1.0;
        for (i, f) in frames.iter().enumerate() {
            let t = i as f32 / n as f32;
            if f.events.contains(&ClipEvent::ImpactFrame) {
                impact = t;
            }
            let g = crate::hands::to_screen_aspect(f.rig.to_camera(Vec3::ZERO), common.fov, aspect);
            let h = crate::hands::to_screen_aspect(f.rig.to_camera(head), common.fov, aspect);
            out.push_str(&format!("{t:.4} {:.4} {:.4} {:.4} {:.4}\n", g.x, g.y, h.x, h.y));
        }
        out.push_str(&format!("# impact {impact:.4}\n"));
        out
    };
    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::write(dir.join(format!("{id}_{name}_trail.txt")), trail(&a));
    let _ = std::fs::write(dir.join(format!("{id}_{name}_trail2.txt")), trail(&b));
    let mut sp = String::from("# sec arm tool wrist hit grip | second swing: arm tool wrist hit grip (deg/s, m/s)\n");
    for i in 0..a.len().max(b.len()) {
        let row = |f: Option<&feel::Frame>| {
            f.map_or("- - - - -".to_string(), |f| {
                format!("{:.1} {:.1} {:.1} {} {:.3}", f.arm_speed, f.tool_speed, f.wrist_speed, u8::from(f.events.contains(&ClipEvent::ImpactFrame)), f.grip_speed)
            })
        };
        sp.push_str(&format!("{:.4} {} {}\n", i as f32 / 60.0, row(a.get(i)), row(b.get(i))));
    }
    let _ = std::fs::write(dir.join(format!("{id}_{name}_speed.txt")), sp);
    a
}

/// События ударов в лог (debug) и в панель превью.
fn log_events(
    mut started: MessageReader<ToolSwingStarted>,
    mut impacts: MessageReader<ToolImpact>,
    mut sounds: MessageReader<ToolSound>,
    mut pv: ResMut<AnimPreview>,
) {
    for s in started.read() {
        debug!("удар {:?}: {} (вариант {})", s.tool, s.clip, s.variation);
        pv.last = format!("{:?} {} #{}", s.tool, s.clip, s.variation);
    }
    for i in impacts.read() {
        debug!("попадание {:?} по {:?} в {:?}, нормаль {:?}, форма {:?}", i.tool, i.target_kind, i.hit_point, i.normal, i.shape);
        pv.last = format!("{} -> {:?}", pv.last, i.target_kind);
    }
    for s in sounds.read() {
        debug!("звук {:?}: {}", s.tool, s.name);
    }
}

#[derive(Component)]
struct PreviewText;

/// Панель превью слева сверху: клип, доля, скорость, подсказка по клавишам.
fn preview_overlay(
    mut commands: Commands,
    pv: Res<AnimPreview>,
    fonts: Res<crate::style::Fonts>,
    mut text: Query<(Entity, &mut Text), With<PreviewText>>,
) {
    let want = pv.active && !filmstrip_active();
    match (want, text.single_mut()) {
        (true, Ok((_, mut t))) => {
            let s = format!(
                "/anim  {}  t={:.2}  x{:.2}  {}\nP пауза  [ ] кадр  - = скорость  N клип\n{}",
                pv.clip.as_deref().unwrap_or("-"),
                pv.t.min(1.0),
                pv.speed,
                if pv.playing { "играет" } else { "пауза" },
                pv.last
            );
            if t.0 != s {
                t.0 = s;
            }
        }
        (true, Err(_)) => {
            commands.spawn((
                PreviewText,
                Text::new(""),
                TextFont { font: fonts.bold.clone().into(), font_size: bevy::text::FontSize::Px(16.0), ..default() },
                TextColor(Color::srgb(1.0, 0.95, 0.6)),
                Node { position_type: PositionType::Absolute, left: Val::Px(12.0), top: Val::Px(40.0), ..default() },
            ));
        }
        (false, Ok((e, _))) => commands.entity(e).despawn(),
        (false, Err(_)) => {}
    }
}

/// Камера руки (дочерняя камеры игрока).
#[derive(Component)]
pub struct ViewmodelCamera;

pub struct ViewmodelAnimPlugin;

impl Plugin for ViewmodelAnimPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(eating::EatingPlugin)
            .insert_resource(AnimLibrary::load())
            .init_resource::<AimHit>()
            .init_resource::<AnimPreview>()
            .add_message::<ToolSwingStarted>()
            .add_message::<ToolImpact>()
            .add_message::<ToolSound>()
            .add_message::<bridge::StrikeLanded>()
            .init_resource::<bridge::Animator>()
            .add_systems(Startup, bridge::build_calib)
            .add_systems(Update, (reload, spawn_camera, sync_camera, preview_keys, preview_cmd, filmstrip, log_events, preview_overlay));
    }
}

fn reload(time: Res<Time>, mut lib: ResMut<AnimLibrary>, mut next: Local<f32>, mut stamps: Local<Vec<SystemTime>>) {
    if time.elapsed_secs() < *next {
        return;
    }
    *next = time.elapsed_secs() + 1.0;
    let dir = crate::assets_dir().join("animations");
    let mut now = Vec::new();
    let files = ["common".to_string()]
        .into_iter()
        .chain(TOOL_FILES.iter().map(|t| t.1.to_string()))
        .chain(INSPECT_FILES.iter().map(|t| format!("inspect/{}", t.1)));
    for name in files {
        let m = std::fs::metadata(dir.join(format!("{name}.ron"))).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
        now.push(m);
    }
    if stamps.is_empty() {
        *stamps = now;
        return;
    }
    if *stamps != now {
        *stamps = now;
        *lib = AnimLibrary::load();
        info!("анимации перечитаны");
    }
}

/// Своя камера руки: та же картинка, что у мира, глубина своя (рука не залезает в стены),
/// свой угол обзора. Рисуется после мира (order 1), экран и интерфейс — после неё.
fn spawn_camera(
    mut commands: Commands,
    lib: Res<AnimLibrary>,
    cams: Query<(Entity, &RenderTarget), Added<PlayerCamera>>,
) {
    if !lib.common.own_camera {
        return;
    }
    for (cam, target) in &cams {
        commands.entity(cam).with_children(|c| {
            c.spawn((
                ViewmodelCamera,
                Camera3d::default(),
                Camera { order: 1, clear_color: ClearColorConfig::None, ..default() },
                // HDR, как у камеры мира: рисуют в одну картинку.
                bevy::camera::Hdr,
                target.clone(),
                Projection::Perspective(PerspectiveProjection {
                    fov: lib.common.fov.to_radians(),
                    near: 0.02,
                    far: 30.0,
                    ..default()
                }),
                Msaa::Off,
                Tonemapping::None,
                DebandDither::Disabled,
                (crate::pixel_near::NearPixels, crate::pixel_near::HANDS),
                RenderLayers::layer(VIEWMODEL_LAYER),
                Transform::IDENTITY,
            ));
        });
    }
}

/// Угол обзора из common.ron и та же картинка, что у камеры мира (она меняется при смене размера).
fn sync_camera(
    lib: Res<AnimLibrary>,
    world: Query<&RenderTarget, (With<PlayerCamera>, Without<ViewmodelCamera>)>,
    mut vm: Query<(&mut RenderTarget, &mut Projection), With<ViewmodelCamera>>,
) {
    let Ok(wt) = world.single() else {
        return;
    };
    for (mut t, mut proj) in &mut vm {
        let same = match (&*t, wt) {
            (RenderTarget::Image(a), RenderTarget::Image(b)) => a.handle == b.handle,
            _ => true,
        };
        if !same {
            *t = wt.clone();
        }
        if let Projection::Perspective(p) = proj.as_mut() {
            let fov = lib.common.fov.to_radians();
            if (p.fov - fov).abs() > 1e-5 {
                p.fov = fov;
            }
        }
    }
}

/// Точка руки (её видит камера руки со своим углом обзора) → точка мира, которая на экране
/// там же (для лески от кончика удочки). Глубина та же, x и y в осях камеры растягиваются.
pub fn to_world_view(p: Vec3, cam: &GlobalTransform, lib: &AnimLibrary) -> Vec3 {
    if !lib.common.own_camera {
        return p;
    }
    let local = cam.affine().inverse().transform_point3(p);
    let k = (crate::player::FOV_DEGREES.to_radians() * 0.5).tan() / (lib.common.fov.to_radians() * 0.5).tan();
    cam.transform_point(Vec3::new(local.x * k, local.y * k, local.z))
}

/// Превью: P — пауза, [ ] — перемотка, - = — скорость, N — следующий клип.
fn preview_keys(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    chat: Res<crate::chat::ChatState>,
    inv: Res<Inventory>,
    lib: Res<AnimLibrary>,
    mut pv: ResMut<AnimPreview>,
) {
    if !pv.active {
        return;
    }
    let names = inv.held().and_then(Item::tool).and_then(|t| lib.get(t)).map(ToolAnim::clip_names).unwrap_or_default();
    if pv.clip.as_ref().is_none_or(|c| !names.contains(c)) {
        pv.clip = names.first().cloned();
    }
    let dur = inv
        .held()
        .and_then(Item::tool)
        .zip(pv.clip.clone())
        .and_then(|(t, c)| lib.clip(t, &c).map(|c| c.duration))
        .unwrap_or(0.5);
    if !chat.open {
        if keys.just_pressed(KeyCode::KeyP) {
            pv.playing = !pv.playing;
        }
        if keys.pressed(KeyCode::BracketLeft) {
            pv.t = (pv.t - time.delta_secs() * 0.25).max(0.0);
            pv.playing = false;
        }
        if keys.pressed(KeyCode::BracketRight) {
            pv.t = (pv.t + time.delta_secs() * 0.25).min(1.0);
            pv.playing = false;
        }
        if keys.just_pressed(KeyCode::Minus) {
            pv.speed = (pv.speed * 0.5).max(0.05);
        }
        if keys.just_pressed(KeyCode::Equal) {
            pv.speed = (pv.speed * 2.0).min(2.0);
        }
        if keys.just_pressed(KeyCode::KeyN) && !names.is_empty() {
            let i = pv.clip.as_ref().and_then(|c| names.iter().position(|n| n == c)).map_or(0, |i| (i + 1) % names.len());
            pv.clip = names.get(i).cloned();
            pv.t = 0.0;
        }
    }
    if pv.playing {
        pv.t += time.delta_secs() * pv.speed / dur.max(0.05);
        if pv.t > 1.25 {
            pv.t = 0.0;
        }
    }
}

/// /anim — вкл/выкл превью; /anim <клип>; /anim t 0.4; /anim speed 0.25.
fn preview_cmd(mut cmds: MessageReader<crate::chat::ChatCommand>, mut pv: ResMut<AnimPreview>) {
    for crate::chat::ChatCommand(c) in cmds.read() {
        let parts: Vec<&str> = c.split_whitespace().collect();
        match parts.as_slice() {
            ["anim"] => {
                pv.active = !pv.active;
                pv.t = 0.0;
                pv.rig = None;
            }
            ["anim", "t", v] => {
                if let Ok(v) = v.replace(',', ".").parse::<f32>() {
                    pv.active = true;
                    pv.t = v.clamp(0.0, 1.0);
                    pv.playing = false;
                }
            }
            ["anim", "speed", v] => {
                if let Ok(v) = v.replace(',', ".").parse::<f32>() {
                    pv.speed = v.clamp(0.05, 2.0);
                }
            }
            ["anim", name] => {
                pv.active = true;
                pv.clip = Some((*name).to_string());
                pv.t = 0.0;
            }
            _ => {}
        }
    }
}

/// Плёнка кадров: DREAMORE_FILMSTRIP=<инструмент> (pickaxe, axe, sword, scythe) снимает каждый
/// клип в 12 равных долях в DREAMORE_FILMSTRIP_DIR (`<инструмент>_<клип>_<NN>.png`) и выходит.
/// Листы собирает `python tools/anim_sheets.py`. Запуск: `scripts/anim_sheets.ps1`.
#[allow(clippy::too_many_arguments)]
fn filmstrip(
    mut commands: Commands,
    lib: Res<AnimLibrary>,
    mut inv: ResMut<Inventory>,
    mut pv: ResMut<AnimPreview>,
    target: Option<Res<crate::pixel::PixelTarget>>,
    mut exit: MessageWriter<AppExit>,
    mut frame: Local<u32>,
    mut done: Local<u32>,
    mut cfg: Local<Option<Option<(Tool, String, std::path::PathBuf)>>>,
    mut sim: Local<Vec<feel::Frame>>,
) {
    let cfg = cfg.get_or_insert_with(|| {
        let id = std::env::var("DREAMORE_FILMSTRIP").ok()?;
        let tool = Item::from_id(&id).and_then(Item::tool)?;
        let dir = std::env::var("DREAMORE_FILMSTRIP_DIR").map_or_else(|_| crate::assets_dir().join("../target/anim_sheets/frames"), std::path::PathBuf::from);
        let _ = std::fs::create_dir_all(&dir);
        Some((tool, id, dir))
    });
    let Some((tool, id, dir)) = cfg.clone() else {
        // Плёнка заказана, но инструмент не найден — выходим, а не висим.
        if filmstrip_active() {
            warn!("DREAMORE_FILMSTRIP: нет такого инструмента с клипами");
            exit.write(AppExit::error());
        }
        return;
    };
    let Some(target) = target else {
        return;
    };
    let Some(anim) = lib.get(tool) else {
        warn!("DREAMORE_FILMSTRIP: у {id} нет клипов");
        exit.write(AppExit::error());
        return;
    };
    *frame += 1;
    if let Some(item) = Item::from_id(&id)
        && inv.held() != Some(item)
    {
        inv.slots[0] = Some(Stack::new(item, 1));
        inv.selected = 0;
    }
    // С 320-го кадра (шейдеры собраны) каждые 6 кадров — новая поза, снимок на 5-м.
    const START: u32 = 320;
    const STEP: u32 = 6;
    // DREAMORE_FILM_N — кадров на клип (осмотр — 20), DREAMORE_FILM_ONLY — только клипы с этим началом имени.
    let n_env = std::env::var("DREAMORE_FILM_N").ok().and_then(|v| v.parse::<u32>().ok());
    let n_frames: u32 = n_env.unwrap_or(FILM_FRAMES as u32).max(2);
    let only = std::env::var("DREAMORE_FILM_ONLY").unwrap_or_default();
    let names: Vec<String> = anim.clip_names().into_iter().filter(|n| n.starts_with(&only)).collect();
    if *frame < START {
        pv.active = true;
        pv.playing = false;
        pv.clip = names.first().cloned();
        pv.t = 0.0;
        return;
    }
    let k = (*frame - START) / STEP;
    let (ci, fi) = ((k / n_frames) as usize, k % n_frames);
    let Some(name) = names.get(ci) else {
        // Выход не сразу после снимка: чтение картинки ещё идёт (иначе зависает).
        if *done == 0 {
            *done = *frame;
        }
        if *frame == *done + 30 {
            exit.write(AppExit::Success);
        }
        return;
    };
    pv.active = true;
    pv.playing = false;
    pv.clip = Some(name.clone());
    // Кадры — из симуляции удара (цепочка, пружины, разброс), 12 равных долей от старта до покоя.
    if fi == 0 && (*frame - START).is_multiple_of(STEP) {
        let size = crate::pixel::size();
        let aspect = size.x.max(1) as f32 / size.y.max(1) as f32;
        let item = Item::from_id(&id).unwrap_or(Item::Axe);
        *sim = write_sim(&dir, &id, item, anim, &lib.common, name, aspect);
    }
    let n = sim.len().max(2) - 1;
    let even = |i: usize| (i * n + (n_frames as usize - 1) / 2) / (n_frames as usize - 1);
    let mut idx = even(fi as usize);
    // Ближайший к удару кадр плёнки — ровно кадр удара (иначе быстрый удар проскакивает между кадрами).
    if let Some(hit) = sim.iter().position(|f| f.events.contains(&ClipEvent::ImpactFrame)) {
        let near = (0..n_frames as usize).min_by_key(|&i| even(i).abs_diff(hit)).unwrap_or(0);
        if near == fi as usize {
            idx = hit;
        }
    }
    pv.rig = sim.get(idx.min(n)).map(|f| f.rig);
    pv.t = idx as f32 / n as f32;
    if (*frame - START) % STEP == STEP - 1 {
        let path = dir.join(format!("{id}_{name}_{fi:02}.png"));
        commands
            .spawn(bevy::render::view::screenshot::Screenshot::image(target.0.clone()))
            .observe(bevy::render::view::screenshot::save_to_disk(path));
    }
}

/// Работает ли съёмка плёнки (тогда обычный снимок shot.rs не выходит из игры).
pub fn filmstrip_active() -> bool {
    std::env::var_os("DREAMORE_FILMSTRIP").is_some()
}
