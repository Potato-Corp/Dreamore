//! Режим снимков: игра ставит камеру в заданную точку, делает снимок кадра 640x360 и закрывается.
//! Нужен, чтобы проверять картинку без игрока. Включается переменными окружения:
//!   DREAMORE_SHOT=путь.png          куда сохранить снимок (без неё режим выключен)
//!   DREAMORE_TIME=секунды           время суток от рассвета (день 0..1200, ночь 1200..1800)
//!   DREAMORE_POSE=x,y,z,yaw,pitch   где стоят глаза и куда смотрят (углы в градусах)
//!   DREAMORE_POSE_SECTOR=1          поза в осях технического сектора (DREAMORE_SEED нужен свой)
//!   DREAMORE_CHAT=строка;строка    выполнить в чате и снять всё окно с интерфейсом (@N строка — на кадре N)
//!   DREAMORE_SPLASH=x,z,кадр        всплеск в точке x,z; кадр анимации, на котором снять (0..8)

use crate::chat::ChatState;
use crate::pixel::PixelTarget;
use crate::player::{Player, PlayerCamera};
use crate::sky::DayCycle;
use crate::splash::SplashRequests;
use crate::water::WATER_Y;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::transform::TransformSystems;

/// Кадр снимка можно поменять через DREAMORE_FRAME, чтобы снять анимацию в разные моменты.
fn shot_frame() -> u32 {
    std::env::var("DREAMORE_FRAME")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(300)
}

#[derive(Resource)]
struct ShotConfig {
    path: String,
    time: Option<f32>,
    pose: Option<[f32; 5]>,
    splash: Option<[f32; 3]>,
    /// Строки чата через ; — выполняются в начале, снимок тогда делается со всего окна.
    chat: Option<String>,
    frame: u32,
}

/// Идёт ли автоматический снимок. Тогда окно открывается за краем экрана без фокуса,
/// а игра не трогает курсор и фокус, чтобы не мешать человеку за компьютером.
pub fn active() -> bool {
    std::env::var_os("DREAMORE_SHOT").is_some()
}

/// Запись кадров обычной игры (`film`): меню, заставка и переходы как у игрока.
pub fn film() -> bool {
    std::env::var_os("DREAMORE_FILM").is_some()
}

/// Окно за краем экрана, без фокуса и значка на панели задач: снимки, запись кадров и проверки
/// без рук (`DREAMORE_QUIET=1`, например два окна мультиплеера: иначе окно забирает фокус при показе).
pub fn offscreen() -> bool {
    active() || film() || std::env::var_os("DREAMORE_QUIET").is_some()
}

pub struct ShotPlugin;

impl Plugin for ShotPlugin {
    fn build(&self, app: &mut App) {
        let Ok(path) = std::env::var("DREAMORE_SHOT") else {
            return;
        };
        // Замер без vsync: свёрнутое окно без фокуса Bevy иначе держит на 60 кадрах.
        if std::env::var_os("DREAMORE_NOVSYNC").is_some() {
            app.insert_resource(bevy::winit::WinitSettings {
                focused_mode: bevy::winit::UpdateMode::Continuous,
                unfocused_mode: bevy::winit::UpdateMode::Continuous,
            });
        }
        // DREAMORE_GPU=1: в лог время GPU по проходам рендера (что тормозит).
        if std::env::var_os("DREAMORE_GPU").is_some() {
            app.add_plugins(bevy::render::diagnostic::RenderDiagnosticsPlugin)
                .init_resource::<Churn>()
                .add_systems(Update, gpu_report)
                .add_systems(Last, churn);
        }
        let time = std::env::var("DREAMORE_TIME")
            .ok()
            .and_then(|s| s.parse().ok());
        let pose = std::env::var("DREAMORE_POSE").ok().and_then(|s| {
            let v: Vec<f32> = s.split(',').filter_map(|x| x.trim().parse().ok()).collect();
            <[f32; 5]>::try_from(v).ok()
        });
        let splash = std::env::var("DREAMORE_SPLASH").ok().and_then(|s| {
            let v: Vec<f32> = s.split(',').filter_map(|x| x.trim().parse().ok()).collect();
            <[f32; 3]>::try_from(v).ok()
        });
        app.insert_resource(ShotConfig {
            path,
            time,
            pose,
            splash,
            chat: std::env::var("DREAMORE_CHAT").ok(),
            frame: 0,
        })
        .add_systems(Update, take_shot)
        .add_systems(PostUpdate, hold_pose.before(TransformSystems::Propagate));
    }
}

/// Каждый кадр держит камеру и время на месте, чтобы игрок не упал и солнце не ушло.
fn hold_pose(
    (cfg, time): (Res<ShotConfig>, Res<Time>),
    mut cycle: ResMut<DayCycle>,
    mut player: Query<(&mut Player, &mut Transform), Without<PlayerCamera>>,
    mut camera: Query<&mut Transform, With<PlayerCamera>>,
) {
    if let Some(t) = cfg.time {
        cycle.time = t;
    }
    let Some([x, y, z, yaw, pitch]) = cfg.pose else {
        return;
    };
    // Катсцена терминала сама ведёт камеру (иначе поза и катсцена раскачивают друг друга).
    if crate::station_view::active() {
        return;
    }
    let (Ok((mut p, mut ptf)), Ok(mut ctf)) = (player.single_mut(), camera.single_mut()) else {
        return;
    };
    p.velocity = Vec3::ZERO;
    // DREAMORE_SPIN=<градусов в секунду>: замер FPS при повороте.
    static SPIN: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    let spin = *SPIN.get_or_init(|| std::env::var("DREAMORE_SPIN").ok().and_then(|v| v.parse().ok()).unwrap_or(0.0));
    p.yaw = yaw.to_radians() + time.elapsed_secs() * spin.to_radians();
    p.pitch = pitch.to_radians();
    // Камера на высоте глаз над телом игрока.
    // DREAMORE_POSE_SECTOR: поза в осях технического сектора (пол сектора на y = 0).
    let base = if std::env::var_os("DREAMORE_POSE_SECTOR").is_some() { crate::sector::anchor() } else { Vec3::ZERO };
    // DREAMORE_POSE_HQ: поза в осях главного корпуса Velora (как в `structures/hq.rs`).
    // DREAMORE_POSE_SITE=<имя>[:вариант]: то же для любой постройки (ближайшей к центру мира).
    let hq = std::env::var_os("DREAMORE_POSE_HQ").map(|_| "velora_hq".to_string()).or_else(|| std::env::var("DREAMORE_POSE_SITE").ok()).and_then(|w| {
        let (id, v) = w.split_once(':').map_or((w.as_str(), None), |(a, b)| (a, b.parse::<u8>().ok()));
        let kind = crate::structures::sites::Kind::from_id(id)?;
        crate::structures::sites::nearest_where(kind, Vec2::ZERO, |s| v.is_none_or(|v| s.variant() == v))
    });
    if let Some(s) = hq {
        let eye = s.origin() + s.rot() * Vec3::new(x, y, z);
        p.yaw += s.turn as f32 * std::f32::consts::FRAC_PI_2;
        ptf.translation = eye - Vec3::Y * ctf.translation.y;
        ptf.rotation = Quat::from_rotation_y(p.yaw);
        ctf.rotation = Quat::from_rotation_x(p.pitch);
        return;
    }
    ptf.translation = base + Vec3::new(x, y - ctf.translation.y, z);
    ptf.rotation = Quat::from_rotation_y(p.yaw);
    ctf.rotation = Quat::from_rotation_x(p.pitch);
}

#[allow(clippy::too_many_arguments)]
fn take_shot(
    mut commands: Commands,
    mut cfg: ResMut<ShotConfig>,
    target: Res<PixelTarget>,
    mut splashes: ResMut<SplashRequests>,
    mut chat: ResMut<ChatState>,
    time: Res<Time>,
    mut exit: MessageWriter<AppExit>,
    mut mark: Local<f32>,
    mut worst: Local<f32>,
    mut times: Local<Vec<f32>>,
) {
    cfg.frame += 1;
    // FPS меряем на 140 кадрах вокруг снимка, без запуска и сборки шейдеров.
    if cfg.frame + 100 == shot_frame() {
        *mark = time.elapsed_secs();
        *worst = 0.0;
    }
    // Кадр снимка сам по себе долгий (чтение картинки), его не считаем.
    if cfg.frame < shot_frame() {
        *worst = worst.max(time.delta_secs());
        if cfg.frame + 100 > shot_frame() {
            times.push(time.delta_secs());
        }
        if time.delta_secs() > 0.025 && cfg.frame + 100 > shot_frame() {
            info!("SLOW frame {} {:.1} ms", cfg.frame, time.delta_secs() * 1000.0);
        }
    }
    // Строка «@N команда» выполняется на кадре N, остальные — на 30-м.
    if let Some(lines) = &cfg.chat {
        for line in lines.split(';').map(str::trim) {
            let (at, cmd) = match line.strip_prefix('@').and_then(|r| r.split_once(' ')) {
                Some((n, c)) => (n.parse().unwrap_or(30), c),
                None => (30, line),
            };
            if at == cfg.frame {
                chat.pending.push(cmd.to_string());
                chat.open = true;
            }
        }
    }
    // Всплеск запускается заранее, чтобы к снимку дойти до нужного кадра анимации
    // (кадр всплеска 0.09 с — около 5.4 кадра игры при 60 FPS).
    if let Some([x, z, f]) = cfg.splash
        && cfg.frame + (f * 5.4) as u32 + 1 == shot_frame()
    {
        splashes.0.push((Vec3::new(x, WATER_Y - 0.1, z), 1.0));
    }
    if cfg.frame == shot_frame() {
        let shot = if (cfg.chat.is_some() && std::env::var_os("DREAMORE_IMAGE").is_none()) || std::env::var_os("DREAMORE_WINDOW").is_some() {
            Screenshot::primary_window()
        } else {
            Screenshot::image(target.0.clone())
        };
        commands.spawn(shot).observe(save_to_disk(cfg.path.clone()));
    }
    if cfg.frame == shot_frame() + 40 && !crate::viewmodel::filmstrip_active() {
        info!(
            "SHOT FPS ~{:.0}, worst {:.1} ms, 5% slow {:.1} ms",
            140.0 / (time.elapsed_secs() - *mark).max(0.001),
            *worst * 1000.0,
            slow_frame(&mut times) * 1000.0
        );
        exit.write(AppExit::Success);
    }
}

/// Кадр, дольше которого только пять из ста: худший один бывает случайным.
fn slow_frame(times: &mut [f32]) -> f32 {
    times.sort_by(f32::total_cmp);
    times.get(times.len() * 95 / 100).copied().unwrap_or(0.0)
}

/// Что меняется каждый кадр и заставляет Bevy заново обходить мир (меши, материалы, узлы интерфейса, места).
#[derive(Resource, Default)]
struct Churn {
    frames: u32,
    /// Кадров, где менялся хоть один меш.
    mesh_frames: u32,
    count: std::collections::BTreeMap<String, u32>,
}

/// Кадры, за которые считается `Churn`.
const CHURN_FRAMES: u32 = 100;

fn churn(
    world: &mut World,
    mut meshes: Local<bevy::ecs::message::MessageCursor<AssetEvent<Mesh>>>,
    mut q: Local<Option<(QueryState<(Entity, &'static Mesh3d)>, QueryState<Entity, Changed<Node>>, QueryState<Entity, Changed<Transform>>, QueryState<(), With<Node>>)>>,
) {
    let frame = world.resource::<ShotConfig>().frame;
    let ids: Vec<(bool, AssetId<Mesh>)> = meshes
        .read(world.resource::<Messages<AssetEvent<Mesh>>>())
        .filter_map(|e| match e {
            AssetEvent::Modified { id } => Some((true, *id)),
            AssetEvent::Added { id } => Some((false, *id)),
            _ => None,
        })
        .collect();
    let from = shot_frame().saturating_sub(CHURN_FRAMES + 5);
    if q.is_none() {
        *q = Some((world.query(), world.query_filtered(), world.query_filtered(), world.query_filtered()));
    }
    let Some((with_mesh, nodes, places, all_nodes)) = q.as_mut() else { return };
    let changed_nodes: Vec<Entity> = nodes.iter(world).collect();
    let changed_places: Vec<Entity> = places.iter(world).collect();
    if frame <= from || frame > from + CHURN_FRAMES {
        return;
    }
    let mut seen: Vec<String> = Vec::new();
    for (modified, id) in &ids {
        let owner = with_mesh.iter(world).find(|(_, m)| m.0.id() == *id).map(|(e, _)| e);
        seen.push(format!("{} {}", if *modified { "меш изменён" } else { "меш новый" }, owner.map_or("ничей".into(), |e| kind_of(world, e))));
    }
    seen.extend(changed_nodes.iter().map(|e| format!("узел {}", kind_of(world, *e))));
    seen.extend(changed_places.iter().map(|e| format!("место {}", kind_of(world, *e))));
    let total = all_nodes.iter(world).count();
    let mut extra = world.query_filtered::<Entity, Changed<Mesh3d>>();
    let list: Vec<Entity> = extra.iter(world).collect();
    seen.extend(list.iter().map(|e| format!("ссылка на меш {}", kind_of(world, *e))));
    let mut extra = world.query_filtered::<Entity, Changed<Visibility>>();
    let list: Vec<Entity> = extra.iter(world).collect();
    seen.extend(list.iter().map(|e| format!("видимость {}", kind_of(world, *e))));
    // Что будит раскладку интерфейса (`ui_idle`).
    macro_rules! ui {
        ($($t:ty => $name:literal),*) => { $(
            let mut extra = world.query_filtered::<Entity, (With<Node>, Changed<$t>)>();
            let list: Vec<Entity> = extra.iter(world).collect();
            seen.extend(list.iter().map(|e| format!("{} {}", $name, kind_of(world, *e))));
        )* };
    }
    ui!(UiTransform => "поворот узла", ScrollPosition => "прокрутка", bevy::ui::ContentSize => "размер содержимого",
        bevy::ui::ComputedUiRenderTargetInfo => "экран узла", bevy::text::EmSize => "em", Children => "дети узла", Outline => "обводка");
    let mut extra = world.query_filtered::<(), (With<Mesh3d>, Without<bevy::camera::primitives::Aabb>)>();
    let bare = extra.iter(world).count();
    seen.extend((0..bare).map(|_| "меш без рамки".to_string()));
    let mut extra = world.query_filtered::<Entity, Changed<bevy::camera::primitives::Aabb>>();
    let list: Vec<Entity> = extra.iter(world).collect();
    seen.extend(list.iter().map(|e| format!("рамка {}", kind_of(world, *e))));
    let mut c = world.resource_mut::<Churn>();
    c.frames += 1;
    c.mesh_frames += u32::from(!ids.is_empty());
    for s in seen {
        *c.count.entry(s).or_default() += 1;
    }
    if c.frames == CHURN_FRAMES {
        info!("CHURN кадров со сменой мешей {} из {}, узлов интерфейса {total}", c.mesh_frames, c.frames);
        let mut rows: Vec<_> = c.count.iter().collect();
        rows.sort_by(|a, b| b.1.cmp(a.1));
        for (k, n) in rows.into_iter().take(45) {
            info!("CHURN {:.2} за кадр: {k}", *n as f32 / CHURN_FRAMES as f32);
        }
    }
}

/// Свои компоненты объекта — по ним видно, чей он.
fn kind_of(world: &World, e: Entity) -> String {
    let Ok(list) = world.inspect_entity(e) else { return "нет".into() };
    let names: Vec<String> = list
        .map(|c| c.1.name().to_string())
        .filter(|n| n.starts_with("dreamore::"))
        .map(|n| n.trim_start_matches("dreamore::").to_string())
        .take(3)
        .collect();
    if names.is_empty() { "без своих компонентов".into() } else { names.join(" + ") }
}

/// Пишет в лог время GPU и CPU каждого прохода рендера, самые долгие сверху.
#[allow(clippy::type_complexity)]
fn gpu_report(
    cfg: Res<ShotConfig>,
    store: Res<bevy::diagnostic::DiagnosticsStore>,
    all: Query<()>,
    meshes: Query<(), With<Mesh3d>>,
    lights: Query<(), Or<(With<PointLight>, With<SpotLight>)>>,
) {
    if cfg.frame != shot_frame() + 30 {
        return;
    }
    info!(
        "GPU entities {} meshes {} lights {}",
        all.iter().count(),
        meshes.iter().count(),
        lights.iter().count()
    );
    let mut rows: Vec<(String, f64)> = store
        .iter()
        .filter(|d| d.path().as_str().ends_with("elapsed_gpu"))
        .filter_map(|d| d.smoothed().map(|v| (d.path().as_str().to_string(), v)))
        .collect();
    rows.sort_by(|a, b| b.1.total_cmp(&a.1));
    for (p, v) in rows.iter().take(14) {
        info!("GPU {v:.2} ms {p}");
    }
}
