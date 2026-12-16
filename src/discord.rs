//! Статус в Discord (Rich Presence, просьба пользователя 2026-12-05): название Dreamore, картинка
//! и строка о том, чем занят игрок («Копается в шахте», «Дышит серой» …). Выключается в настройках.
//!
//! Нужно приложение Discord с именем «Dreamore» (discord.com/developers): его Application ID —
//! `APP_ID`, картинка — Rich Presence → Art Assets с ключом `logo`. Пустой `APP_ID` — модуль молчит.
//!
//! Discord разрешает менять статус не чаще раза в несколько секунд, поэтому связь — в отдельном
//! потоке: он берёт последний статус, шлёт его и ждёт `MIN_GAP`. Нет Discord — тихо пробует снова.

use crate::menu::{Prev, Screen};
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::prelude::*;
use discord_rich_presence::{DiscordIpc, DiscordIpcClient, activity};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Application ID приложения «Dreamore» в Discord Developer Portal.
const APP_ID: &str = "1578813992627998763";
/// Ключ картинки в Art Assets приложения.
const LOGO: &str = "logo";
/// Сколько секунд без движения и клавиш — «Отдыхает».
const AFK_SECS: f32 = 90.0;
/// Не чаще одного обновления за столько.
const MIN_GAP: Duration = Duration::from_secs(5);
/// Без Discord — повторная попытка подключиться.
const RETRY: Duration = Duration::from_secs(20);
/// Уровень моря (вода на 14,6).
const SEA: f32 = 14.6;

/// Чем занят игрок. `None` в канале — убрать статус (выключено в настройках).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Doing {
    Menu,
    Islands,
    Amber,
    Sulfur,
    Underwater,
    Synth,
    Resting,
    Mine,
}

impl Doing {
    pub fn text(self) -> &'static str {
        match self {
            Doing::Menu => "В главном меню",
            Doing::Islands => "На мальдивах",
            Doing::Amber => "Исследует янтарь",
            Doing::Sulfur => "Дышит серой",
            Doing::Underwater => "Переключился на Subnautica",
            Doing::Synth => "Синтезирует...",
            Doing::Resting => "Отдыхает",
            Doing::Mine => "Копается в шахте",
        }
    }
}

#[derive(Resource)]
struct Presence {
    tx: Sender<Option<Doing>>,
    sent: Option<Option<Doing>>,
    idle: f32,
}

pub struct DiscordPlugin;

impl Plugin for DiscordPlugin {
    fn build(&self, app: &mut App) {
        if APP_ID.is_empty() || std::env::var_os("DREAMORE_SHOT").is_some() {
            return;
        }
        let (tx, rx) = channel();
        std::thread::Builder::new().name("discord".into()).spawn(move || worker(rx)).ok();
        app.insert_resource(Presence { tx, sent: None, idle: 0.0 }).add_systems(Update, update);
    }
}

/// Поток связи с Discord.
fn worker(rx: Receiver<Option<Doing>>) {
    let start = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
    let mut client: Option<DiscordIpcClient> = None;
    let mut want: Option<Doing> = None;
    let mut dirty = false;
    let mut last_send = Instant::now() - MIN_GAP;
    loop {
        match rx.recv_timeout(if dirty { MIN_GAP } else { RETRY }) {
            Ok(d) => {
                want = d;
                dirty = true;
            }
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
        // Пачку изменений сводим к последнему.
        while let Ok(d) = rx.try_recv() {
            want = d;
            dirty = true;
        }
        if !dirty || last_send.elapsed() < MIN_GAP {
            continue;
        }
        if client.is_none() {
            let mut c = DiscordIpcClient::new(APP_ID);
            if c.connect().is_err() {
                continue;
            }
            info!("Discord: подключено");
            client = Some(c);
        }
        let Some(c) = client.as_mut() else { continue };
        let ok = match want {
            Some(d) => c
                .set_activity(
                    activity::Activity::new()
                        .details(crate::lang::tr(d.text()))
                        .assets(activity::Assets::new().large_image(LOGO).large_text("Dreamore"))
                        .timestamps(activity::Timestamps::new().start(start)),
                )
                .is_ok(),
            None => c.clear_activity().is_ok(),
        };
        last_send = Instant::now();
        if ok {
            info!("Discord: статус обновлён");
            dirty = false;
        } else {
            // Discord закрыли — переподключимся при следующей попытке.
            let _ = c.close();
            client = None;
        }
    }
    if let Some(mut c) = client {
        let _ = c.close();
    }
}

/// Где игрок и что делает.
#[allow(clippy::too_many_arguments)]
fn update(
    mut p: ResMut<Presence>,
    time: Res<Time>,
    settings: Res<crate::save::Settings>,
    screen: Res<Screen>,
    prev: Option<Res<Prev>>,
    books: Res<crate::books::Books>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    player: Query<&Transform, With<crate::player::Player>>,
) {
    let moved = keys.get_pressed().next().is_some() || mouse.get_pressed().next().is_some() || motion.delta != Vec2::ZERO;
    p.idle = if moved { 0.0 } else { p.idle + time.delta_secs() };

    let menu = match *screen {
        Screen::Main | Screen::Worlds | Screen::Create | Screen::Remote | Screen::Progress => true,
        Screen::Settings => prev.is_none_or(|p| p.0 != Screen::Pause),
        Screen::Playing | Screen::Pause => false,
    };
    let doing = if menu {
        Doing::Menu
    } else if books.irr.is_some() || books.shop.is_some() || books.table {
        Doing::Synth
    } else if let Ok(tf) = player.single() {
        let at = tf.translation;
        // Клетка лифта в стволе ниже уровня моря, но ещё не в шахте: раньше поездка считалась «под водой».
        let lift = crate::camp::mine::riding() || (crate::camp::mine::in_cage(at) && at.y + 1.0 < SEA);
        let deck = crate::camp::layout::on_deck(at.x, at.z) && at.y > crate::camp::mine::MINE_TOP && !lift;
        if lift && p.idle <= AFK_SECS {
            Doing::Mine
        } else if p.idle > AFK_SECS || deck {
            Doing::Resting
        } else if crate::camp::mine::in_sulfur(at) {
            Doing::Sulfur
        } else if crate::camp::mine::inside(at) || at.y < crate::camp::mine::MINE_TOP {
            Doing::Mine
        } else if at.y + 1.0 < SEA || crate::seacave::under_bed(at + Vec3::Y) > 0.5 {
            Doing::Underwater
        } else if crate::world::terrain::biome_at(at.x, at.z) == crate::world::terrain::Biome::Amber {
            Doing::Amber
        } else {
            Doing::Islands
        }
    } else {
        Doing::Islands
    };
    let want = settings.discord.then_some(doing);
    if p.sent != Some(want) {
        p.sent = Some(want);
        let _ = p.tx.send(want);
    }
}
