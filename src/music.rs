//! Музыка.
//!
//! Меню: Marine Snow, песня пользователя (с 2026-12-16 вместо одноимённой у Creo; указана в углу
//! меню), `assets/music/marine_snow.mp3`. Играет по кругу в меню, плавно затихает при входе в
//! мир и снова появляется при выходе в меню.
//!
//! В мире: треки пользователя по биомам, папки `assets/music/<биом>/` (mp3 или ogg).
//! Трек играет один раз, потом тишина 30–75 с и следующий случайный трек того же биома (не
//! тот же самый подряд). Смена биома — текущий трек затихает за 3 с, через 3 с начинается
//! трек нового. В Esc-меню (и в настройках из него) трек мира стоит, играет своя песня по кругу,
//! `assets/music/pause/`; следующий раз она продолжается с того же места. Пока есть только биом `Dreamcore`; остальные
//! папки заполнены заранее и начнут играть, когда появятся их биомы (`CurrentBiome`).

use crate::menu::{Prev, Screen};
use bevy::audio::{AudioSink, AudioSinkPlayback, PlaybackMode, Volume};
use bevy::prelude::*;

/// Громкость музыки меню (1 — как в файле). Файл на 5 дБ тише прежней песни (у той было 0,28), на слух громкость та же.
const VOLUME: f32 = 0.5;
/// Песня Esc-меню: тихая.
const PAUSE_TRACK: &str = "music/pause/pause_theme.mp3";
const PAUSE_VOLUME: f32 = 0.17;
/// Громкость музыки в мире: фон.
const GAME_VOLUME: f32 = 0.4;
/// За сколько секунд музыка появляется и затихает.
const FADE_SECS: f32 = 1.5;
/// Затухание трека при смене биома и появление нового трека.
const TRACK_FADE_SECS: f32 = 3.0;
/// Через сколько секунд после входа в мир начинается первый трек.
const START_DELAY: f32 = 1.5;
/// Тишина между треками, секунды (от и до).
const GAP: (f32, f32) = (30.0, 75.0);

/// Биом с точки зрения музыки. Какой сейчас — решает мир через `CurrentBiome`.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Biome {
    /// Наш остров: пальмы, пляжи (Deep Currents, Deep Ocean).
    #[default]
    Dreamcore,
    /// Парящие острова, бирюзовые озёра, подземные сады (Land Above the Ocean).
    Sky,
    /// Спокойные биомы: янтарный лес, реликтовый березняк (Open Landscape).
    Calm,
    /// Мирные пещеры и кварцевые горы (Cavern Drift).
    Cave,
    /// Подводные биомы (Floating Crystals).
    Underwater,
    /// Опасные биомы и погони (Sun-Blasted Dunes).
    Danger,
    /// Серные пещеры (Sulfur Cavern Drones).
    Sulfur,
    /// Подводные туннели (Deep Current Drift).
    SeaCave,
}

impl Biome {
    const ALL: [Biome; 8] =
        [Biome::Dreamcore, Biome::Sky, Biome::Calm, Biome::Cave, Biome::Underwater, Biome::Danger, Biome::Sulfur, Biome::SeaCave];

    fn folder(self) -> &'static str {
        match self {
            Biome::Dreamcore => "dreamcore",
            Biome::Sky => "sky",
            Biome::Calm => "calm",
            Biome::Cave => "cave",
            Biome::Underwater => "underwater",
            Biome::Danger => "danger",
            Biome::Sulfur => "sulfur",
            Biome::SeaCave => "seacave",
        }
    }
}

/// Биом, в котором сейчас игрок.
#[derive(Resource, Default)]
pub struct CurrentBiome(pub Biome);

#[derive(Component)]
struct MenuMusic;

/// Песня Esc-меню.
#[derive(Component)]
struct PauseMusic;

/// Трек в мире и его биом.
#[derive(Component)]
struct GameMusic(Biome);

/// Найденный файл музыки меню (путь внутри assets) или `None`.
#[derive(Resource)]
struct Track(Option<String>);

/// Треки каждого биома (пути внутри assets), в порядке `Biome::ALL`.
#[derive(Resource)]
struct Playlists([Vec<String>; 8]);

impl Playlists {
    fn of(&self, b: Biome) -> &[String] {
        &self.0[Biome::ALL.iter().position(|x| *x == b).unwrap_or(0)]
    }
}

pub struct MusicPlugin;

impl Plugin for MusicPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CurrentBiome>()
            .add_systems(Startup, find_track)
            .add_systems(Update, (menu_music, pause_music, game_music, audio_log));
    }
}

fn find_track(mut commands: Commands) {
    let dir = crate::assets_dir().join("music");
    let found = ["marine_snow.mp3", "marine_snow.ogg"]
        .into_iter()
        .find(|f| dir.join(f).is_file())
        .map(|f| format!("music/{f}"));
    log_line(&format!("папка {} , меню: {found:?}", dir.display()));
    commands.insert_resource(Track(found));
    commands.insert_resource(Playlists(Biome::ALL.map(|b| {
        let mut list: Vec<String> = std::fs::read_dir(dir.join(b.folder()))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().into_string().ok()?;
                let ext = name.rsplit('.').next()?.to_ascii_lowercase();
                (ext == "mp3" || ext == "ogg").then(|| format!("music/{}/{name}", b.folder()))
            })
            .collect();
        list.sort();
        log_line(&format!("{}: {} трек(ов)", b.folder(), list.len()));
        list
    })));
}

pub fn in_menu(screen: Screen, prev: Option<&Prev>) -> bool {
    match screen {
        Screen::Main | Screen::Worlds | Screen::Create | Screen::Remote | Screen::Progress => true,
        // Настройки из паузы — мы в игре, музыка меню не нужна.
        Screen::Settings => prev.is_none_or(|p| p.0 != Screen::Pause),
        Screen::Playing | Screen::Pause => false,
    }
}

/// Снимки игры (shot.rs) — без звука (DREAMORE_SOUND=1 включает для проверки).
pub fn muted() -> bool {
    std::env::var_os("DREAMORE_SHOT").is_some() && std::env::var_os("DREAMORE_SOUND").is_none()
}

/// Строка в `%APPDATA%\Dreamore\music.log` и в консоль: у релиза консоли нет, а понять,
/// почему не слышно музыку, надо. Файл обрезается при запуске игры.
fn log_line(msg: &str) {
    use std::io::Write;
    info!("музыка: {msg}");
    static FIRST: std::sync::Once = std::sync::Once::new();
    let path = crate::save::root().join("music.log");
    FIRST.call_once(|| {
        let _ = std::fs::write(&path, "");
    });
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let _ = writeln!(f, "{t} {msg}");
    }
}

/// Пишет в лог, когда трек начал играть или не загрузился (для отладки звука).
fn audio_log(
    assets: Res<AssetServer>,
    started: Query<&AudioPlayer, Added<AudioSink>>,
    waiting: Query<&AudioPlayer, Without<AudioSink>>,
    mut failed: Local<bool>,
) {
    for p in &started {
        log_line(&format!("играет {:?}", p.0.path()));
    }
    for p in &waiting {
        if let Some(bevy::asset::LoadState::Failed(e)) = assets.get_load_state(&p.0)
            && !*failed
        {
            *failed = true;
            log_line(&format!("ОШИБКА: не загрузилась {:?}: {e}", p.0.path()));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn menu_music(
    mut commands: Commands,
    time: Res<Time>,
    screen: Res<Screen>,
    prev: Option<Res<Prev>>,
    track: Option<Res<Track>>,
    assets: Res<AssetServer>,
    mut level: Local<f32>,
    mut music: Query<(Entity, Option<&mut AudioSink>), With<MenuMusic>>,
    gate: Option<Res<crate::intro::MusicGate>>,
    settings: Res<crate::save::Settings>,
) {
    let Some(Track(Some(path))) = track.as_deref() else {
        return;
    };
    if muted() {
        return;
    }
    // Пока идёт заставка (и 0,5 с после её звука), музыка меню ждёт.
    let want = in_menu(*screen, prev.as_deref()) && !gate.is_some_and(|g| g.hold);
    let step = time.delta_secs() / FADE_SECS;
    *level = if want { (*level + step).min(1.0) } else { (*level - step).max(0.0) };

    if music.is_empty() {
        if want {
            log_line(&format!("меню: запуск {path}"));
            commands.spawn((
                MenuMusic,
                AudioPlayer::new(assets.load::<AudioSource>(path.clone())),
                PlaybackSettings {
                    mode: PlaybackMode::Loop,
                    volume: Volume::Linear(0.0),
                    ..default()
                },
            ));
        }
        return;
    }
    for (e, sink) in &mut music {
        if *level <= 0.0 && !want {
            commands.entity(e).despawn();
        } else if let Some(mut sink) = sink {
            sink.set_volume(Volume::Linear(*level * *level * VOLUME * settings.music_volume()));
        }
    }
}

/// Сейчас открыто Esc-меню игры: сама пауза или настройки из неё.
fn in_pause(screen: Screen, prev: Option<&Prev>) -> bool {
    screen != Screen::Playing && !in_menu(screen, prev)
}

/// Песня Esc-меню: плавно появляется и затихает, между открытиями стоит на паузе.
#[allow(clippy::too_many_arguments)]
fn pause_music(
    mut commands: Commands,
    time: Res<Time<Real>>,
    screen: Res<Screen>,
    prev: Option<Res<Prev>>,
    assets: Res<AssetServer>,
    mut level: Local<f32>,
    mut music: Query<(Entity, Option<&mut AudioSink>), With<PauseMusic>>,
    (loading, record): (Option<Res<crate::loading::Loading>>, Option<Res<crate::records::RecordOn>>),
    settings: Res<crate::save::Settings>,
) {
    if muted() {
        return;
    }
    // Выход в меню: песня затихает уже под экраном «Сохраняем мир…».
    let want = in_pause(*screen, prev.as_deref()) && !loading.is_some_and(|l| l.active()) && !crate::sector::ending::playing()
        // Рядом играет пластинка — она звучит и в меню, своей песни у паузы тогда нет.
        && !record.is_some_and(|r| r.on);
    let step = time.delta_secs().min(0.1) / FADE_SECS;
    *level = if want { (*level + step).min(1.0) } else { (*level - step).max(0.0) };
    if music.is_empty() && want {
        log_line(&format!("пауза: запуск {PAUSE_TRACK}"));
        commands.spawn((
            PauseMusic,
            AudioPlayer::new(assets.load::<AudioSource>(PAUSE_TRACK)),
            PlaybackSettings { mode: PlaybackMode::Loop, volume: Volume::Linear(0.0), ..default() },
        ));
        return;
    }
    for (e, sink) in &mut music {
        if *level <= 0.0 && in_menu(*screen, prev.as_deref()) {
            commands.entity(e).despawn();
            continue;
        }
        let Some(mut sink) = sink else { continue };
        sink.set_volume(Volume::Linear(*level * *level * PAUSE_VOLUME * settings.music_volume()));
        let hold = *level <= 0.0 && !want;
        if hold != sink.is_paused() {
            if hold { sink.pause() } else { sink.play() }
        }
    }
}

/// Состояние музыки в мире между кадрами.
struct GameState {
    /// Общая громкость: 1 в игре, 0 в паузе и вне мира.
    level: f32,
    /// Громкость текущего трека: растёт после старта, падает при смене биома.
    fade: f32,
    /// Секунд до следующего трека, пока трека нет.
    wait: f32,
    /// Трек был в прошлом кадре: если пропал — доиграл.
    had: bool,
    last: Option<String>,
    rng: u64,
}

impl Default for GameState {
    fn default() -> Self {
        let rng = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0x9E37_79B9, |d| d.as_nanos() as u64);
        // Перемешать: старшие биты часов меняются раз в часы, и первым всегда шёл один и тот же трек.
        let mut h = rng.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        h = (h ^ (h >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        h = (h ^ (h >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        let rng = (h ^ (h >> 31)) | 1;
        Self { level: 0.0, fade: 0.0, wait: START_DELAY, had: false, last: None, rng }
    }
}

impl GameState {
    /// Случайное число 0..1 (xorshift).
    fn roll(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng >> 40) as f32 / (1u64 << 24) as f32
    }
}

#[allow(clippy::too_many_arguments)]
fn game_music(
    mut commands: Commands,
    time: Res<Time>,
    screen: Res<Screen>,
    prev: Option<Res<Prev>>,
    biome: Res<CurrentBiome>,
    lists: Option<Res<Playlists>>,
    assets: Res<AssetServer>,
    mut st: Local<GameState>,
    mut music: Query<(Entity, &GameMusic, Option<&mut AudioSink>)>,
    death: Option<Res<crate::death_system::DeathState>>,
    record: Option<Res<crate::records::RecordOn>>,
    settings: Res<crate::save::Settings>,
) {
    let Some(lists) = lists else {
        return;
    };
    if muted() {
        return;
    }
    let dt = time.delta_secs();
    let in_world = !in_menu(*screen, prev.as_deref());
    // После смерти (чёрный экран, терминал) музыка затихает.
    let dead = death.is_some_and(|d| !d.alive());
    // Играет пластинка (`records`): трек биома затихает и не начинается новый.
    let duck = record.is_some_and(|r| r.on) || crate::sector::ending::playing();
    let target = match *screen {
        _ if dead => 0.0,
        Screen::Playing => 1.0,
        // Esc-меню: трек мира стоит на паузе, играет песня меню (`pause_music`).
        _ => 0.0,
    };
    let step = dt / FADE_SECS;
    st.level = if st.level < target {
        (st.level + step).min(target)
    } else {
        (st.level - step).max(target)
    };

    let mut playing = false;
    for (e, m, sink) in &mut music {
        playing = true;
        let tstep = dt / TRACK_FADE_SECS;
        let keep = m.0 == biome.0 && !duck;
        st.fade = if keep { (st.fade + tstep).min(1.0) } else { (st.fade - tstep).max(0.0) };
        // Вышли в меню и всё затихло, или биом сменился (пластинка) и трек затих — убрать.
        let gone = (!in_world && st.level <= 0.0) || st.fade <= 0.0 && !keep;
        if gone {
            commands.entity(e).despawn();
            st.wait = if in_world { TRACK_FADE_SECS } else { START_DELAY };
            st.had = false;
            return;
        }
        if let Some(mut sink) = sink {
            let v = st.level * st.level * st.fade * GAME_VOLUME * settings.music_volume();
            sink.set_volume(Volume::Linear(v));
            let hold = in_world && *screen != Screen::Playing && st.level <= 0.0;
            if hold != sink.is_paused() {
                if hold { sink.pause() } else { sink.play() }
            }
        }
    }
    if playing {
        st.had = true;
        return;
    }
    // Трек доиграл сам (PlaybackMode::Despawn убрал его) — тишина перед следующим.
    if st.had {
        st.had = false;
        st.wait = GAP.0 + (GAP.1 - GAP.0) * st.roll();
    }
    if !in_world {
        st.wait = st.wait.max(START_DELAY);
        return;
    }
    // В паузе новый трек не начинается.
    if *screen != Screen::Playing {
        return;
    }
    // Пока играет пластинка — ждать; после неё трек биома начнётся через пару секунд.
    if duck {
        st.wait = TRACK_FADE_SECS;
        return;
    }
    st.wait -= dt;
    let list = lists.of(biome.0);
    if st.wait > 0.0 || list.is_empty() {
        return;
    }
    // Случайный трек, не тот же, что был последним (если есть выбор).
    let choices: Vec<&String> =
        list.iter().filter(|p| list.len() < 2 || Some(*p) != st.last.as_ref()).collect();
    let pick = choices[((st.roll() * choices.len() as f32) as usize).min(choices.len() - 1)].clone();
    log_line(&format!("запуск {pick}"));
    st.last = Some(pick.clone());
    st.fade = 0.0;
    commands.spawn((
        GameMusic(biome.0),
        AudioPlayer::new(assets.load::<AudioSource>(pick)),
        PlaybackSettings { mode: PlaybackMode::Despawn, volume: Volume::Linear(0.0), ..default() },
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pause_song_plays_only_in_the_game_menu() {
        assert!(in_pause(Screen::Pause, None));
        assert!(in_pause(Screen::Settings, Some(&Prev(Screen::Pause))), "настройки из паузы");
        assert!(!in_pause(Screen::Settings, Some(&Prev(Screen::Main))), "настройки из главного меню");
        assert!(!in_pause(Screen::Playing, None) && !in_pause(Screen::Main, None));
        assert!(crate::assets_dir().join(PAUSE_TRACK).is_file());
    }
}
