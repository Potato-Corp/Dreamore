//! Режим окна между запусками (задание Prerelease Patch, п. 7): игра открывается так же, как её
//! закрыли — в окне, развёрнутой или во весь экран. F11 и строка в настройках переключают
//! полноэкранный режим (без рамки, на текущем мониторе). Состояние пишется в settings.txt
//! (`window`) при каждой смене, поэтому сохраняется и при закрытии крестиком.
//! В режиме снимков окно не трогается.

use crate::save::{Settings, WindowState};
use bevy::prelude::*;
use bevy::window::{MonitorSelection, PrimaryWindow, WindowMode};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

pub struct WindowModePlugin;

/// Окно уже на экране (плащ снят, `intro::show_window`). В режиме снимков — сразу.
static SHOWN: AtomicBool = AtomicBool::new(false);
/// Сколько конвейеров рендера ещё собирается (пишет мир рендера каждый кадр).
static WAITING: AtomicU32 = AtomicU32::new(u32::MAX);

pub fn shown() -> bool {
    SHOWN.load(Ordering::Relaxed) || crate::shot::offscreen()
}

pub fn mark_shown() {
    SHOWN.store(true, Ordering::Relaxed);
}

/// Все шейдеры, которые уже понадобились, собраны.
pub fn pipelines_ready() -> bool {
    WAITING.load(Ordering::Relaxed) == 0
}

fn count_waiting(cache: Res<bevy::render::render_resource::PipelineCache>) {
    WAITING.store(cache.waiting_pipelines().count() as u32, Ordering::Relaxed);
}

impl Plugin for WindowModePlugin {
    fn build(&self, app: &mut App) {
        if let Some(render) = app.get_sub_app_mut(bevy::render::RenderApp) {
            render.add_systems(bevy::render::Render, count_waiting.in_set(bevy::render::RenderSystems::Cleanup));
        }
        if crate::shot::offscreen() {
            return;
        }
        app.add_systems(Update, (toggle_key, track).chain());
    }
}

/// Режим окна для `Window` при создании.
pub fn initial(settings: &Settings) -> WindowMode {
    if settings.window == WindowState::Fullscreen && !crate::shot::offscreen() {
        WindowMode::BorderlessFullscreen(MonitorSelection::Current)
    } else {
        WindowMode::Windowed
    }
}

/// Нажатие F11 или кнопка в настройках.
pub fn set_fullscreen(window: &mut Window, on: bool) {
    window.mode = if on { WindowMode::BorderlessFullscreen(MonitorSelection::Current) } else { WindowMode::Windowed };
}

fn toggle_key(keys: Res<ButtonInput<KeyCode>>, mut window: Query<&mut Window, With<PrimaryWindow>>) {
    if !keys.just_pressed(KeyCode::F11) {
        return;
    }
    if let Ok(mut w) = window.single_mut() {
        let on = matches!(w.mode, WindowMode::Windowed);
        set_fullscreen(&mut w, on);
    }
}

/// Развернуть при запуске, потом следить за состоянием окна и запоминать его.
fn track(
    _main_thread: bevy::ecs::system::NonSendMarker,
    mut settings: ResMut<Settings>,
    mut dirty: ResMut<crate::menu::MenuDirty>,
    window: Query<(Entity, &Window), With<PrimaryWindow>>,
    mut started: Local<bool>,
    mut frames: Local<u32>,
) {
    let Ok((e, w)) = window.single() else {
        return;
    };
    if !*started {
        // Окно показывает и разворачивает `intro::show_window`; следим после этого.
        if !w.visible {
            return;
        }
        *started = true;
        *frames = 0;
        return;
    }
    // Окно опрашиваем не каждый кадр: состояние меняется редко. Первые полсекунды не трогаем:
    // окно ещё разворачивается.
    *frames += 1;
    if *frames < 30 || !(*frames).is_multiple_of(15) {
        return;
    }
    let maximized = bevy::winit::WINIT_WINDOWS.with_borrow(|ww| ww.get_window(e).map(|w| w.is_maximized()));
    let now = match w.mode {
        WindowMode::Windowed => match maximized {
            Some(true) => WindowState::Maximized,
            Some(false) => WindowState::Windowed,
            None => return,
        },
        _ => WindowState::Fullscreen,
    };
    if settings.window != now {
        settings.window = now;
        settings.store();
        // Строка «Полноэкранный режим» в открытых настройках.
        dirty.0 = true;
    }
}

/// Спрятать окно от экрана, не скрывая его от системы (DWM cloak), или показать снова.
/// Пока плащ надет, игра рисует в окно как обычно, но на экран оно не попадает.
pub fn cloak(e: Entity, on: bool) {
    #[cfg(windows)]
    {
        use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
        #[link(name = "dwmapi")]
        unsafe extern "system" {
            fn DwmSetWindowAttribute(hwnd: isize, attr: u32, value: *const core::ffi::c_void, size: u32) -> i32;
        }
        const DWMWA_CLOAK: u32 = 13;
        bevy::winit::WINIT_WINDOWS.with_borrow(|ww| {
            if let Some(w) = ww.get_window(e)
                && let Ok(h) = w.window_handle()
                && let RawWindowHandle::Win32(h) = h.as_raw()
            {
                let v: i32 = i32::from(on);
                // SAFETY: настоящее окно этого процесса, значение — 4 байта BOOL.
                let r = unsafe { DwmSetWindowAttribute(h.hwnd.get(), DWMWA_CLOAK, (&raw const v).cast(), 4) };
                if r != 0 {
                    warn!("DWM cloak {on}: {r:#x}");
                }
            }
        });
    }
    #[cfg(not(windows))]
    let _ = (e, on);
}
