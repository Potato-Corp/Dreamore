//! Запись кадров обычной игры для проверки переходов (запуск, вход в мир, выход в меню).
//! Окно за краем экрана и без фокуса (`shot::offscreen`), меню и заставка — как у игрока.
//!   DREAMORE_FILM=папка            куда писать кадры: f00042_01234.png (номер кадра, мс от запуска)
//!   DREAMORE_FILM_FROM / _TO       с какого по какой кадр писать (0 и 600)
//!   DREAMORE_FILM_EVERY            писать каждый N-й кадр (2)
//!   DREAMORE_FILM_DO="120:load:ID;700:title;900:esc"   действия на кадрах:
//!       load:ID — загрузить мир, new:зерно — создать мир, title — «В главное меню», quit — выйти, esc, enter и e — нажать клавишу (up_e — отпустить), nochat — закрыть чат,
//!       click:FpsLimit(-1) — щёлкнуть кнопку меню с этим действием (`menu::Act`, как в Debug),
//!       chat:/команда — команда чата (смерть от обвала: chat:/death rock)
//! После кадра _TO игра закрывается сама.

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};

pub struct FilmPlugin;

impl Plugin for FilmPlugin {
    fn build(&self, app: &mut App) {
        let Ok(dir) = std::env::var("DREAMORE_FILM") else {
            return;
        };
        let num = |k: &str, d: u32| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
        let script = std::env::var("DREAMORE_FILM_DO")
            .unwrap_or_default()
            .split(';')
            .filter_map(|p| {
                let (n, act) = p.trim().split_once(':')?;
                Some((n.parse().ok()?, act.to_string()))
            })
            .collect();
        let _ = std::fs::create_dir_all(&dir);
        app.insert_resource(Film {
            dir,
            from: num("DREAMORE_FILM_FROM", 0),
            to: num("DREAMORE_FILM_TO", 600),
            every: num("DREAMORE_FILM_EVERY", 2).max(1),
            frame: 0,
            script,
        })
        // Не спать без фокуса: окно за краем экрана иначе рисуется рывками.
        .insert_resource(bevy::winit::WinitSettings {
            focused_mode: bevy::winit::UpdateMode::Continuous,
            unfocused_mode: bevy::winit::UpdateMode::Continuous,
        })
        .add_systems(PreUpdate, act.after(bevy::input::InputSystems).before(crate::warning::input))
        .add_systems(PreUpdate, click.after(bevy::ui::UiSystems::Focus))
        .add_systems(Last, record);
    }
}

#[derive(Resource)]
struct Film {
    dir: String,
    from: u32,
    to: u32,
    every: u32,
    frame: u32,
    script: Vec<(u32, String)>,
}

fn act(
    film: Res<Film>,
    mut cmd: ResMut<crate::save::Cmd>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut chat: ResMut<crate::chat::ChatState>,
) {
    for (n, a) in &film.script {
        if *n != film.frame {
            continue;
        }
        info!("FILM frame {n}: {a}");
        let (verb, arg) = a.split_once(':').unwrap_or((a.as_str(), ""));
        match verb {
            "load" => cmd.0 = Some(crate::save::Command::Load(arg.to_string())),
            "title" => cmd.0 = Some(crate::save::Command::ToTitle),
            "new" => cmd.0 = Some(crate::save::Command::Create(crate::save::NewWorld { seed: arg.to_string(), ..default() })),
            "quit" => cmd.0 = Some(crate::save::Command::Quit),
            "esc" => keys.press(KeyCode::Escape),
            "enter" => keys.press(KeyCode::Enter),
            "e" => {
                keys.release(KeyCode::KeyE);
                keys.press(KeyCode::KeyE);
            }
            "up_e" => keys.release(KeyCode::KeyE),
            "nochat" => chat.open = false,
            "chat" => {
                chat.pending.push(arg.to_string());
                chat.open = true;
            }
            "click" => {}
            _ => warn!("FILM: неизвестное действие {a}"),
        }
    }
}

/// Щелчок по кнопке меню: мышь «над ней» два кадра, в первом нажата, во втором отпущена.
fn click(film: Res<Film>, mut mouse: ResMut<ButtonInput<MouseButton>>, mut q: Query<(&crate::menu::Act, &mut bevy::ui::RelativeCursorPosition)>) {
    for (n, a) in &film.script {
        let Some(name) = a.strip_prefix("click:").filter(|_| *n == film.frame || *n + 1 == film.frame) else { continue };
        let Some((_, mut at)) = q.iter_mut().find(|(act, _)| format!("{act:?}") == name) else {
            warn!("FILM: нет кнопки {name}");
            continue;
        };
        at.cursor_over = true;
        if *n == film.frame {
            mouse.press(MouseButton::Left);
        } else {
            mouse.release(MouseButton::Left);
        }
    }
}

fn record(mut commands: Commands, mut film: ResMut<Film>, time: Res<Time<Real>>, mut exit: MessageWriter<AppExit>, mut keys: ResMut<ButtonInput<KeyCode>>) {
    film.frame += 1;
    keys.release(KeyCode::Escape);
    keys.release(KeyCode::Enter);
    let f = film.frame;
    if f >= film.from && f <= film.to && (f - film.from).is_multiple_of(film.every) {
        let path = format!("{}/f{:05}_{:05}.png", film.dir, f, time.elapsed().as_millis());
        commands.spawn(Screenshot::primary_window()).observe(save_to_disk(path));
    }
    if f == film.to + 30 {
        exit.write(AppExit::Success);
    }
}
