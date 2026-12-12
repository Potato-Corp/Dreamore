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
                .add_systems(Update, gpu_report);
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
    cfg: Res<ShotConfig>,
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
    p.yaw = yaw.to_radians();
    p.pitch = pitch.to_radians();
    // Камера на высоте глаз над телом игрока.
    // DREAMORE_POSE_SECTOR: поза в осях технического сектора (пол сектора на y = 0).
    let base = if std::env::var_os("DREAMORE_POSE_SECTOR").is_some() { crate::sector::anchor() } else { Vec3::ZERO };
    // DREAMORE_POSE_HQ: поза в осях главного корпуса Velora (как в `structures/hq.rs`).
    let hq = std::env::var_os("DREAMORE_POSE_HQ").and_then(|_| crate::structures::sites::all().into_iter().find(|s| s.kind == crate::structures::sites::Kind::Hq));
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
            "SHOT FPS ~{:.0}, worst {:.1} ms",
            140.0 / (time.elapsed_secs() - *mark).max(0.001),
            *worst * 1000.0
        );
        exit.write(AppExit::Success);
    }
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
