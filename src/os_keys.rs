//! Клавиши мимо раскладки и программ ввода (Windows).
//!
//! Вьетнамский Telex (встроенный или Unikey/EVKey) перехватывает буквы: W становится «ư», A/S/D —
//! знаки тона. Программа съедает настоящее нажатие и присылает вместо него свой символ, поэтому
//! игра через winit клавишу просто не видела. Здесь свой низкоуровневый хук клавиатуры
//! (`WH_KEYBOARD_LL`) на отдельном потоке: он видит физическую клавишу по скан-коду раньше программ
//! ввода и складывает нажатия в очередь, `map::gate` добавляет их к обычным.
//!
//! - Хуки вызываются от последнего поставленного к первому, поэтому при каждом возврате фокуса окну
//!   хук ставится заново (`rehook`) и оказывается первым, даже если программа ввода запущена позже.
//! - Пишутся только нажатия, пока впереди окно этой игры: набор в других программах не читается.
//! - Подставные нажатия (флаг `LLKHF_INJECTED`: символы Unikey, Backspace от него) пропускаются —
//!   они и так приходят через winit как текст.
//! - Хук ничего не блокирует: всегда `CallNextHookEx`.
//!
//! Не Windows и тесты: хука нет, `drain` пуст.

use bevy::prelude::*;

pub struct OsKeysPlugin;

impl Plugin for OsKeysPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, start).add_systems(PreUpdate, rehook_on_focus);
    }
}

fn start() {
    imp::start();
}

/// Окно снова в фокусе — хук ставится заново, первым в цепочке.
fn rehook_on_focus(mut focus: MessageReader<bevy::window::WindowFocused>) {
    if focus.read().any(|f| f.focused) {
        imp::rehook();
    }
}

/// Нажатия (клавиша, зажата) с прошлого вызова, по порядку.
pub fn drain() -> Vec<(KeyCode, bool)> {
    imp::drain()
}

#[cfg(windows)]
mod imp {
    use bevy::input::keyboard::KeyCode;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};
    use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, HC_ACTION, KBDLLHOOKSTRUCT, LLKHF_EXTENDED, LLKHF_INJECTED, LLKHF_UP, MSG,
        PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_APP,
    };

    /// Сколько нажатий держать, если игра их не забирает.
    const CAP: usize = 256;
    const WM_REHOOK: u32 = WM_APP + 7;
    /// Символ от программы ввода, а не клавиша.
    const VK_PACKET: u32 = 0xE7;

    static QUEUE: Mutex<Vec<(KeyCode, bool)>> = Mutex::new(Vec::new());
    static THREAD: AtomicU32 = AtomicU32::new(0);
    static HOOK: AtomicIsize = AtomicIsize::new(0);

    pub fn start() {
        if THREAD.load(Ordering::Relaxed) != 0 {
            return;
        }
        let _ = std::thread::Builder::new().name("os-keys".into()).spawn(|| unsafe {
            THREAD.store(GetCurrentThreadId(), Ordering::Relaxed);
            set_hook();
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, 0, 0, 0) > 0 {
                if msg.message == WM_REHOOK {
                    set_hook();
                }
            }
        });
    }

    pub fn rehook() {
        let t = THREAD.load(Ordering::Relaxed);
        if t != 0 {
            unsafe {
                PostThreadMessageW(t, WM_REHOOK, 0, 0);
            }
        }
    }

    pub fn drain() -> Vec<(KeyCode, bool)> {
        QUEUE.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default()
    }

    /// Снять прежний хук и поставить новый (он станет первым в цепочке).
    unsafe fn set_hook() {
        unsafe {
            let old = HOOK.swap(0, Ordering::Relaxed);
            if old != 0 {
                UnhookWindowsHookEx(old);
            }
            let h = SetWindowsHookExW(WH_KEYBOARD_LL, Some(proc), GetModuleHandleW(std::ptr::null()), 0);
            HOOK.store(h, Ordering::Relaxed);
        }
    }

    fn ours_in_front() -> bool {
        unsafe {
            let w = GetForegroundWindow();
            if w == 0 {
                return false;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(w, &mut pid);
            pid == GetCurrentProcessId()
        }
    }

    /// Скан-код хука → клавиша Bevy (тот же перевод, что у winit: расширенные — с 0xE000).
    pub fn key_of(scan: u32, extended: bool) -> Option<KeyCode> {
        use winit::platform::scancode::PhysicalKeyExtScancode;
        let code = (scan & 0xFF) | if extended { 0xE000 } else { 0 };
        let k = bevy::winit::converters::convert_physical_key_code(winit::keyboard::PhysicalKey::from_scancode(code));
        (!matches!(k, KeyCode::Unidentified(_))).then_some(k)
    }

    unsafe extern "system" fn proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code == HC_ACTION as i32 && lparam != 0 {
            let k = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
            if k.flags & LLKHF_INJECTED == 0 && k.vkCode != VK_PACKET && ours_in_front()
                && let Some(key) = key_of(k.scanCode, k.flags & LLKHF_EXTENDED != 0)
                // Ждём замок, а не пропускаем: потерянное отпускание оставило бы клавишу зажатой.
                // Игра держит его лишь на миг (`drain`).
                && let Ok(mut q) = QUEUE.lock()
                && q.len() < CAP
            {
                q.push((key, k.flags & LLKHF_UP == 0));
            }
        }
        unsafe { CallNextHookEx(0, code, wparam, lparam) }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn scancodes_map_to_physical_keys() {
            // Положение клавиш, а не буквы: W A S D, пробел, левый Shift, стрелка вверх (расширенная).
            assert_eq!(key_of(0x11, false), Some(KeyCode::KeyW));
            assert_eq!(key_of(0x1E, false), Some(KeyCode::KeyA));
            assert_eq!(key_of(0x1F, false), Some(KeyCode::KeyS));
            assert_eq!(key_of(0x20, false), Some(KeyCode::KeyD));
            assert_eq!(key_of(0x39, false), Some(KeyCode::Space));
            assert_eq!(key_of(0x2A, false), Some(KeyCode::ShiftLeft));
            assert_eq!(key_of(0x48, true), Some(KeyCode::ArrowUp));
            assert_eq!(key_of(0x1D, true), Some(KeyCode::ControlRight));
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use bevy::input::keyboard::KeyCode;
    pub fn start() {}
    pub fn rehook() {}
    pub fn drain() -> Vec<(KeyCode, bool)> {
        Vec::new()
    }
}
