//! Звуки: сообщение `Sfx`, громкость из настройки «Звуки» и по расстоянию, лимит одновременных.
//!
//! Файлы `assets/sfx/<имя>_<n>.ogg`, варианты 1..N, высота ±5 %. Источники: freesound.org, только CC0
//! (`tools/sfx_fetch.py`, список в `assets/sfx/SOURCES.txt`); запасной синтез — `tools/sfx_gen.py`.
//! Сами звуки игрока (прыжок, приземление, вода, кислород, голод, урон) этот модуль ловит сам
//! по состоянию и сообщениям других модулей: им ничего писать не нужно.
//! Из систем без `MessageWriter<Sfx>` — `sound::play_at` (очередь). Фон по кругу (волны у моря,
//! подводный, лифт в движении) — `ambient`, петли сделаны `tools/sfx_loop.py`.
//!
//! Задержка: Bevy открывает звуковой вывод с буфером ~43 мс (rodio «50 мс на всякий случай»), с буфером
//! Windows удар звучал примерно через 0,1 с. Короткие звуки идут через свой вывод `FastOut` с буфером
//! 512 кадров (~11 мс); не открылся — как раньше, через Bevy. Музыка и петли — через Bevy.

use bevy::audio::{AudioSink, AudioSinkPlayback, PlaybackMode, Volume};
use std::sync::Mutex;
use bevy::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SfxId {
    Jump,
    Land,
    PickRock,
    PickWood,
    PickDirt,
    Grass,
    Pickup,
    Hurt,
    Fall,
    Hunger,
    Gasp,
    Splash,
    SplashSmall,
    /// Кристалл упал на пол: по размеру самородка.
    CrystalLight,
    CrystalMedium,
    CrystalHeavy,
    CaveIn,
    Leaves,
    /// Тихий звон споры у Царь-Древа (Update 6.2).
    Spore,
    FishCast,
    FishReel,
    LiftStop,
    RamThud,
    LedgeFall,
    Birds,
    FishBite,
    Drop,
    ItemSplash,
    PdaText,
    /// Правки 2026-12-11b, этап E: игла опустилась на пластинку.
    RecordStart,
    DoorOpen,
    DoorClose,
    Trapdoor,
    /// Кевин зарылся в песок.
    KevinBurrow,
    /// Prerelease Part 3, п. 2.2: жуткий шум (`atmosphere`).
    Eerie,
    /// Порыв ветра по шахте после шума.
    Gust,
    /// Правки 2026-12-12: укус пчелы (жужжание — петля `Loop::Bees`).
    BeeSting,
    /// Шаги других игроков в мультиплеере (`net::visible`): тихий звук приземления.
    Step,
    /// Правки 2026-12-12c, этап E: сундук открыт, крафт (молоток по дереву), толкнули фонарь, убита улитка.
    ChestOpen,
    Craft,
    LampPush,
    SnailSquish,
    /// Update 5, группа D: ковка, поставили наковальню, режут сено, открыли бочку.
    AnvilWork,
    AnvilPlace,
    HayBreak,
    BarrelOpen,
    /// Правки 2026-12-17: взмах инструмента.
    Swing,
    /// Каждый десятый уровень опыта (`level`), свой синтез: `tools/sfx_gen.py level_ten`.
    LevelTen,
    /// Правки 2026-12-19: блоки из минералов, удар в креативе, шаг по меторию.
    GemPlace,
    GemBreak,
    CreativeBreak,
    MeteorStep,
    /// Update 6.2, этап 5: хомячок пискнул.
    Hamster,
}

impl SfxId {
    const ALL: [SfxId; 53] = [
        SfxId::Spore,
        SfxId::Jump,
        SfxId::Land,
        SfxId::PickRock,
        SfxId::PickWood,
        SfxId::PickDirt,
        SfxId::Grass,
        SfxId::Pickup,
        SfxId::Hurt,
        SfxId::Fall,
        SfxId::Hunger,
        SfxId::Gasp,
        SfxId::Splash,
        SfxId::SplashSmall,
        SfxId::CrystalLight,
        SfxId::CrystalMedium,
        SfxId::CrystalHeavy,
        SfxId::CaveIn,
        SfxId::Leaves,
        SfxId::FishCast,
        SfxId::FishReel,
        SfxId::LiftStop,
        SfxId::RamThud,
        SfxId::LedgeFall,
        SfxId::Birds,
        SfxId::FishBite,
        SfxId::Drop,
        SfxId::ItemSplash,
        SfxId::PdaText,
        SfxId::RecordStart,
        SfxId::DoorOpen,
        SfxId::DoorClose,
        SfxId::Trapdoor,
        SfxId::KevinBurrow,
        SfxId::Eerie,
        SfxId::Gust,
        SfxId::BeeSting,
        SfxId::Step,
        SfxId::ChestOpen,
        SfxId::Craft,
        SfxId::LampPush,
        SfxId::SnailSquish,
        SfxId::AnvilWork,
        SfxId::AnvilPlace,
        SfxId::HayBreak,
        SfxId::BarrelOpen,
        SfxId::Swing,
        SfxId::LevelTen,
        SfxId::GemPlace,
        SfxId::GemBreak,
        SfxId::CreativeBreak,
        SfxId::MeteorStep,
        SfxId::Hamster,
    ];

    /// Имя файла, число вариантов, громкость.
    fn spec(self) -> (&'static str, u32, f32) {
        match self {
            SfxId::Jump => ("jump", 3, 0.2),
            SfxId::Land => ("land", 3, 0.6),
            SfxId::PickRock => ("pick_rock", 4, 0.6),
            SfxId::PickWood => ("pick_wood", 4, 0.6),
            SfxId::PickDirt => ("pick_dirt", 3, 0.55),
            SfxId::Grass => ("grass", 4, 0.45),
            SfxId::Pickup => ("pickup", 4, 0.35),
            SfxId::Hurt => ("hurt", 2, 0.6),
            SfxId::Fall => ("fall", 3, 0.7),
            SfxId::Hunger => ("hunger", 2, 0.55),
            SfxId::Gasp => ("gasp", 3, 0.5),
            SfxId::Splash => ("splash", 4, 0.6),
            SfxId::SplashSmall => ("splash_small", 3, 0.5),
            SfxId::CrystalLight => ("crystal_light", 6, 0.45),
            SfxId::CrystalMedium => ("crystal_medium", 2, 0.5),
            SfxId::CrystalHeavy => ("crystal_heavy", 3, 0.6),
            SfxId::CaveIn => ("cave_in", 1, 0.9),
            SfxId::Leaves => ("leaves", 3, 0.45),
            SfxId::Spore => ("spore", 4, 0.22),
            SfxId::FishCast => ("fish_cast", 4, 0.5),
            SfxId::FishReel => ("fish_reel", 3, 0.35),
            SfxId::LiftStop => ("lift_stop", 1, 0.6),
            SfxId::RamThud => ("ram_thud", 3, 0.85),
            SfxId::LedgeFall => ("ledge_fall", 2, 0.75),
            SfxId::Birds => ("birds", 2, 0.3),
            SfxId::FishBite => ("fish_bite", 2, 0.55),
            SfxId::Drop => ("drop", 1, 0.4),
            SfxId::ItemSplash => ("item_splash", 2, 0.5),
            // Правки 2026-12-12c: тише (было 0,25).
            SfxId::PdaText => ("pda_text", 3, 0.1),
            SfxId::RecordStart => ("record_start", 2, 0.45),
            SfxId::DoorOpen => ("door_open", 2, 0.5),
            SfxId::DoorClose => ("door_close", 1, 0.38),
            SfxId::Trapdoor => ("trapdoor", 2, 0.55),
            SfxId::KevinBurrow => ("kevin_burrow", 2, 0.9),
            SfxId::Eerie => ("eerie", 2, 0.9),
            SfxId::Gust => ("gust", 2, 0.75),
            SfxId::BeeSting => ("bee_sting", 2, 0.14),
            // Отдельных файлов шагов нет: мягкие варианты приземления, тихо.
            SfxId::Step => ("land", 3, 0.16),
            SfxId::ChestOpen => ("chest_open", 1, 0.45),
            SfxId::Craft => ("craft", 3, 0.5),
            SfxId::LampPush => ("lamp_push", 2, 0.35),
            SfxId::SnailSquish => ("snail_squish", 3, 0.5),
            SfxId::AnvilWork => ("anvil_work", 3, 0.5),
            SfxId::AnvilPlace => ("anvil_place", 1, 0.6),
            SfxId::HayBreak => ("hay_break", 2, 0.5),
            SfxId::BarrelOpen => ("barrel_open", 3, 0.45),
            SfxId::Swing => ("swing", 4, 0.28),
            SfxId::LevelTen => ("level_ten", 1, 0.6),
            SfxId::GemPlace => ("gem_place", 3, 0.4),
            SfxId::GemBreak => ("gem_break", 3, 0.5),
            SfxId::CreativeBreak => ("creative_break", 2, 0.35),
            SfxId::MeteorStep => ("meteor_step", 4, 0.22),
            SfxId::Hamster => ("hamster", 3, 0.16),
        }
    }

    /// Подпись в субтитрах (`subtitles.rs`).
    pub fn caption(self) -> &'static str {
        match self {
            SfxId::Jump => "Прыжок",
            SfxId::Land => "Приземление",
            SfxId::PickRock => "Удар по камню",
            SfxId::PickWood => "Удар по дереву",
            SfxId::PickDirt => "Копание земли",
            SfxId::Grass => "Шорох травы",
            SfxId::Pickup => "Предмет подобран",
            SfxId::Hurt => "Урон",
            SfxId::Fall => "Удар о землю",
            SfxId::Hunger => "Урчит живот",
            SfxId::Gasp => "Не хватает воздуха",
            SfxId::Splash => "Всплеск",
            SfxId::SplashSmall => "Плеск воды",
            SfxId::CrystalLight => "Звякнул кристалл",
            SfxId::CrystalMedium => "Стукнул кристалл",
            SfxId::CrystalHeavy => "Грохнул кристалл",
            SfxId::CaveIn => "Обвал",
            SfxId::Leaves => "Шелест листвы",
            SfxId::Spore => "Звенят споры",
            SfxId::FishCast => "Заброс удочки",
            SfxId::FishReel => "Трещит катушка",
            SfxId::LiftStop => "Лифт остановился",
            SfxId::RamThud => "Удар таранной рыбы",
            SfxId::LedgeFall => "Упала руда",
            SfxId::Birds => "Кричат птицы",
            SfxId::FishBite => "Рыба клюёт",
            SfxId::Drop => "Предмет выброшен",
            SfxId::ItemSplash => "Предмет упал в воду",
            SfxId::PdaText => "Печать КПК",
            SfxId::RecordStart => "Игла на пластинке",
            SfxId::DoorOpen => "Дверь открылась",
            SfxId::DoorClose => "Дверь закрылась",
            SfxId::Trapdoor => "Стукнул люк",
            SfxId::KevinBurrow => "Кевин зарылся в песок",
            SfxId::Eerie => "Жуткий шум",
            SfxId::Gust => "Порыв ветра",
            SfxId::BeeSting => "Укус пчелы",
            SfxId::Step => "Шаги",
            SfxId::ChestOpen => "Сундук открылся",
            SfxId::Craft => "Стук молотка",
            SfxId::LampPush => "Качнулся фонарь",
            SfxId::SnailSquish => "Плюх",
            SfxId::AnvilWork => "Звон наковальни",
            SfxId::AnvilPlace => "Наковальня встала",
            SfxId::HayBreak => "Шуршит сено",
            SfxId::BarrelOpen => "Бочка открылась",
            SfxId::Swing => "Взмах",
            SfxId::LevelTen => "Достижение",
            SfxId::GemPlace => "Звякнул камень",
            SfxId::GemBreak => "Раскололся камень",
            SfxId::CreativeBreak => "Блок исчез",
            SfxId::MeteorStep => "Шаги по меторию",
            SfxId::Hamster => "Пискнул хомяк",
        }
    }
}

/// Сыграть звук. `at` — точка в мире (тише вдали), `None` — у игрока.
#[derive(Message, Clone, Copy, Debug)]
pub struct Sfx {
    pub id: SfxId,
    pub at: Option<Vec3>,
}

impl Sfx {
    pub fn here(id: SfxId) -> Self {
        Sfx { id, at: None }
    }
}

/// Звуки из систем, где нет `MessageWriter<Sfx>`: забираются в `play` того же или следующего кадра.
static QUEUE: Mutex<Vec<Sfx>> = Mutex::new(Vec::new());

/// Сыграть звук в точке (тише вдали).
pub fn play_at(id: SfxId, at: Vec3) {
    if let Ok(mut q) = QUEUE.lock() {
        q.push(Sfx { id, at: Some(at) });
    }
}

/// Сыграть звук у игрока не чаще раза в `gap` секунд (печать текста и т. п.).
pub fn play_every(id: SfxId, gap: f32) {
    static LAST: Mutex<Vec<(SfxId, std::time::Instant)>> = Mutex::new(Vec::new());
    let now = std::time::Instant::now();
    let Ok(mut last) = LAST.lock() else {
        return;
    };
    match last.iter_mut().find(|(i, _)| *i == id) {
        Some((_, t)) if now.duration_since(*t).as_secs_f32() < gap => return,
        Some((_, t)) => *t = now,
        None => last.push((id, now)),
    }
    drop(last);
    play_here(id);
}

/// Сыграть звук у игрока.
pub fn play_here(id: SfxId) {
    if let Ok(mut q) = QUEUE.lock() {
        q.push(Sfx::here(id));
    }
}

/// Общее усиление звуков (просьба 2026-12-16: «все звуки, кроме музыки, оч тихие»). Записи уже доведены
/// до предела, поэтому пики мягко прижимает `Soft`, а не обрезает вывод.
const BOOST: f32 = 2.0;
/// Петли (волны, вода, лифт, костёр) играют через Bevy без `Soft`: им прибавка поменьше.
const LOOP_BOOST: f32 = 1.5;

/// Пик сигнала: до 0,6 как есть, выше плавно прижимается к 1.
fn soft(v: f32) -> f32 {
    const KNEE: f32 = 0.6;
    let a = v.abs();
    if a <= KNEE { v } else { v.signum() * (KNEE + (1.0 - KNEE) * ((a - KNEE) / (1.0 - KNEE)).tanh()) }
}

/// Источник, у которого громкие места прижаты (`soft`).
struct Soft<S>(S);

impl<S: rodio::Source> Iterator for Soft<S> {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        self.0.next().map(soft)
    }
}

impl<S: rodio::Source> rodio::Source for Soft<S> {
    fn current_span_len(&self) -> Option<usize> {
        self.0.current_span_len()
    }
    fn channels(&self) -> rodio::ChannelCount {
        self.0.channels()
    }
    fn sample_rate(&self) -> rodio::SampleRate {
        self.0.sample_rate()
    }
    fn total_duration(&self) -> Option<std::time::Duration> {
        self.0.total_duration()
    }
}

/// Сколько звуков может звучать сразу.
const MAX_PLAYING: usize = 14;
/// Дальше этого звук не слышен, м.
const HEAR_RANGE: f32 = 32.0;

#[derive(Resource, Default)]
struct Bank(Vec<Vec<Handle<AudioSource>>>);

#[derive(Component)]
struct SfxPlaying;

/// Свой звуковой вывод с маленьким буфером. `None` — не открылся, звуки идут через Bevy.
#[derive(Resource)]
struct FastOut(Option<rodio::MixerDeviceSink>);

/// Звук, играющий через `FastOut`: сущность живёт, пока он звучит (для лимита и субтитров).
#[derive(Component)]
pub struct FastVoice(rodio::Player);

/// Звук-эффект звучит (через Bevy или свой вывод): для лимита одновременных.
type SfxBusy = Or<(With<SfxPlaying>, With<FastVoice>)>;

/// Звучит сейчас (через Bevy или свой вывод).
pub type Sounding = Or<(With<AudioPlayer>, With<FastVoice>)>;

/// Кадров в буфере своего вывода: 512 при 48 кГц — около 11 мс.
const FAST_BUFFER: u32 = 512;

fn open_fast() -> Option<rodio::MixerDeviceSink> {
    let b = rodio::DeviceSinkBuilder::from_default_device().ok()?.with_buffer_size(rodio::cpal::BufferSize::Fixed(FAST_BUFFER));
    match b.open_stream() {
        Ok(mut s) => {
            s.log_on_drop(false);
            info!("звуки: свой вывод, буфер {FAST_BUFFER} кадров");
            Some(s)
        }
        Err(e) => {
            warn!("звуки: свой вывод не открылся ({e}), звуки идут через Bevy");
            None
        }
    }
}

/// Убрать отзвучавшие голоса `FastOut`.
fn reap(mut commands: Commands, voices: Query<(Entity, &FastVoice)>) {
    let hush = crate::death_system::hushed();
    for (e, v) in &voices {
        // Начался терминал — недозвучавшее обрывается.
        if v.0.empty() || hush {
            v.0.stop();
            commands.entity(e).despawn();
        }
    }
}

pub struct SoundPlugin;

impl Plugin for SoundPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Sfx>()
            .init_resource::<Bank>()
            .init_resource::<Hum>()
            .add_systems(Startup, load)
            .add_systems(Startup, start_loops)
            .insert_resource(FastOut(None))
            .add_systems(Startup, |mut out: ResMut<FastOut>| out.0 = open_fast())
            .add_systems(Update, (body, swings, hits, gains, doors, blocks, meteor_steps, chests, damage, vitals, fishing, foliage, chimes, play, ambient, reap).chain());
    }
}

fn load(assets: Res<AssetServer>, mut bank: ResMut<Bank>) {
    bank.0 = SfxId::ALL
        .iter()
        .map(|id| {
            let (name, n, _) = id.spec();
            (1..=n).map(|k| assets.load(format!("sfx/{name}_{k}.ogg"))).collect()
        })
        .collect();
}

/// Простой генератор для выбора варианта и высоты.
fn next(seed: &mut u32) -> f32 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 17;
    *seed ^= *seed << 5;
    (*seed % 10_000) as f32 / 10_000.0
}

#[allow(clippy::too_many_arguments)]
fn play(
    mut commands: Commands,
    mut sfx: MessageReader<Sfx>,
    bank: Res<Bank>,
    sources: Res<Assets<AudioSource>>,
    fast: Res<FastOut>,
    settings: Res<crate::save::Settings>,
    player: Query<&Transform, With<crate::player::Player>>,
    playing: Query<(), SfxBusy>,
    (mut captions, record): (ResMut<crate::subtitles::Captions>, Option<Res<crate::records::RecordOn>>),
    mut seed: Local<u32>,
) {
    if *seed == 0 {
        *seed = 0x9E37_79B9;
    }
    // Снимки идут без звука, как и музыка.
    // Во время титров звуки заглушены (`ending::hush`): через свой вывод их просто не играем.
    // Терминал (смерть, создание мира) — тишина (`death_system::hushed`).
    let master = if crate::music::muted() || crate::sector::ending::playing() || crate::death_system::hushed() { 0.0 } else { settings.sfx_volume() * record.map_or(1.0, |r| r.others()) };
    let here = player.single().ok().map(|t| t.translation);
    let mut count = playing.iter().count();
    let queued: Vec<Sfx> = QUEUE.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default();
    for s in sfx.read().chain(queued.iter()) {
        if master <= 0.0 || count >= MAX_PLAYING {
            continue;
        }
        let (_, _, gain) = s.id.spec();
        let fade = match (s.at, here) {
            (Some(at), Some(me)) => (1.0 - at.distance(me) / HEAR_RANGE).clamp(0.0, 1.0).powi(2),
            _ => 1.0,
        };
        let volume = master * gain * fade * BOOST;
        if volume < 0.01 {
            continue;
        }
        let Some(list) = bank.0.get(s.id as usize).filter(|l| !l.is_empty()) else {
            continue;
        };
        let pick = (next(&mut seed) * list.len() as f32) as usize % list.len();
        let speed = 0.95 + 0.1 * next(&mut seed);
        if let (Some(out), Some(src)) = (&fast.0, sources.get(&list[pick])) {
            use bevy::audio::Decodable;
            use rodio::Source;
            let voice = rodio::Player::connect_new(out.mixer());
            voice.append(Soft(src.decoder().amplify(volume)).speed(speed));
            let e = commands.spawn(FastVoice(voice)).id();
            if settings.subtitles {
                captions.sound(s.id.caption(), s.at, e);
            }
            count += 1;
            continue;
        }
        let e = commands
            .spawn((
                SfxPlaying,
                AudioPlayer(list[pick].clone()),
                PlaybackSettings { mode: PlaybackMode::Despawn, volume: Volume::Linear(volume), speed, ..default() },
            ))
            .id();
        if settings.subtitles {
            captions.sound(s.id.caption(), s.at, e);
        }
        count += 1;
    }
}

/// Прыжок, приземление и вход в воду — по состоянию игрока.
fn body(
    time: Res<Time>,
    (rules, fly): (Res<crate::rules::Rules>, Res<crate::rules::Fly>),
    player: Query<(&crate::player::Player, &Transform)>,
    mut out: MessageWriter<Sfx>,
    mut last: Local<Option<(bool, f32, f32, Vec3)>>,
    mut jumped: Local<f32>,
) {
    let Ok((p, tf)) = player.single() else {
        *last = None;
        return;
    };
    let pos = tf.translation;
    // Вход в воду — и в море, и в пруд или речку Янтарного леса.
    let depth = crate::water::depth_at(pos).max(crate::water::surface_level(pos.x, pos.z).map_or(-100.0, |l| l - pos.y));
    if let Some((was_ground, vy, was_depth, was_pos)) = *last {
        // Телепорт (команда, лифт, загрузка) — не звук.
        if pos.distance(was_pos) < 3.0 {
            // Не чаще раза в 0,2 с: дрожь «на земле — в воздухе» на кромке не даёт двойной звук.
            if was_ground && !p.on_ground && p.velocity.y > 4.0 && time.elapsed_secs() - *jumped > 0.2 {
                *jumped = time.elapsed_secs();
                out.write(Sfx::here(SfxId::Jump));
            }
            // Без звука — только посадка из полёта в креативе; с любой высоты приземление слышно.
            let flying = rules.creative() && fly.0;
            if !was_ground && p.on_ground && vy < -3.0 && !flying {
                out.write(Sfx::here(SfxId::Land));
            }
            if was_depth < 0.15 && depth >= 0.15 {
                let fall = (was_pos.y - pos.y) / time.delta_secs().max(1e-3);
                out.write(Sfx::here(if fall > 5.0 { SfxId::Splash } else { SfxId::SplashSmall }));
            }
        }
    }
    *last = Some((p.on_ground, p.velocity.y, depth, pos));
}

/// Взмах инструмента (событие `whoosh` анимаций).
fn swings(mut msgs: MessageReader<crate::viewmodel::ToolSound>, mut out: MessageWriter<Sfx>) {
    if msgs.read().filter(|s| s.name == "whoosh").count() > 0 {
        out.write(Sfx::here(SfxId::Swing));
    }
}

/// Удар инструментом по чему-то: звук по материалу.
fn hits(mut landed: MessageReader<crate::viewmodel::bridge::StrikeLanded>, mut out: MessageWriter<Sfx>) {
    use crate::viewmodel::viewmodel_anim::Material as M;
    for l in landed.read() {
        let id = match l.0 {
            M::Rock => SfxId::PickRock,
            M::Wood => SfxId::PickWood,
            M::Dirt | M::Creature => SfxId::PickDirt,
            M::Grass => SfxId::Grass,
        };
        out.write(Sfx::here(id));
    }
}

/// Предмет попал в инвентарь (подбор, добыча): короткий щелчок, не чаще раза в 0,08 с.
fn gains(time: Res<Time>, mut gain: MessageReader<crate::inventory::Gain>, mut out: MessageWriter<Sfx>, mut last: Local<f32>) {
    let now = time.elapsed_secs();
    if gain.read().count() > 0 && now - *last > 0.08 {
        *last = now;
        out.write(Sfx::here(SfxId::Pickup));
    }
}

/// Блоки: минералы звенят, когда их ставят и ломают; в креативе всё остальное ломается с хлопком.
fn blocks(mut msgs: MessageReader<crate::building::BuildSound>, rules: Res<crate::rules::Rules>, mut out: MessageWriter<Sfx>) {
    for b in msgs.read() {
        if let Some(id) = block_sound(b.block, b.placed, rules.creative()) {
            out.write(Sfx { id, at: Some(b.at) });
        }
    }
}

fn block_sound(block: crate::building::blocks::Block, placed: bool, creative: bool) -> Option<SfxId> {
    match (block.gem().is_some(), placed) {
        (true, true) => Some(SfxId::GemPlace),
        (true, false) => Some(SfxId::GemBreak),
        (false, false) if creative => Some(SfxId::CreativeBreak),
        _ => None,
    }
}

/// Шагов по меторию: через столько метров пути.
const METEOR_STRIDE: f32 = 1.7;

/// Свои шаги по меторию: блок прямо под ногами, игрок идёт, а не летит.
fn meteor_steps(player: Query<(&crate::player::Player, &Transform)>, mut out: MessageWriter<Sfx>, mut state: Local<(Vec2, f32)>) {
    let Ok((p, tf)) = player.single() else { return };
    let at = tf.translation.xz();
    let moved = at.distance(std::mem::replace(&mut state.0, at));
    // Телепорт и прыжок шагами не считаются.
    if moved > 1.0 || p.velocity.y.abs() > 1.0 {
        return;
    }
    state.1 += moved;
    if state.1 < METEOR_STRIDE {
        return;
    }
    state.1 = 0.0;
    let under = crate::building::grid::ray(tf.translation + Vec3::Y * 0.3, Vec3::NEG_Y, 0.5);
    if under.is_some_and(|h| h.part.block == crate::building::blocks::Block::Meteor) {
        out.write(Sfx::here(SfxId::MeteorStep));
    }
}

/// Двери и люки построек (`building::DoorSound`).
fn doors(mut msgs: MessageReader<crate::building::DoorSound>, mut out: MessageWriter<Sfx>) {
    for d in msgs.read() {
        let id = match (d.block, d.open) {
            (crate::building::blocks::Block::Trapdoor, _) => SfxId::Trapdoor,
            (_, true) => SfxId::DoorOpen,
            (_, false) => SfxId::DoorClose,
        };
        out.write(Sfx { id, at: Some(d.at) });
    }
}

/// Открыли сундук (любой: постройки, бочка, сундук мира, `/chest`) — скрип крышки у него.
/// Листание ленты сундуков (сундук сменился на другой) звука не даёт.
fn chests(chest: Res<crate::inventory::ChestView>, at: Query<(&GlobalTransform, Option<&crate::structures::props::Prop>)>, mut out: MessageWriter<Sfx>, mut was: Local<Option<Entity>>) {
    let now = chest.open;
    if was.is_none()
        && let Some(e) = now
    {
        let found = at.get(e).ok();
        let barrel = found.is_some_and(|(_, p)| p.is_some_and(|p| p.barrel()));
        out.write(Sfx { id: if barrel { SfxId::BarrelOpen } else { SfxId::ChestOpen }, at: found.map(|(g, _)| g.translation()) });
    }
    *was = now;
}

fn damage(time: Res<Time>, rules: Res<crate::rules::Rules>, mut hits: MessageReader<crate::survival::Damage>, mut out: MessageWriter<Sfx>, mut last: Local<f32>) {
    use crate::survival::DamageCause as C;
    let now = time.elapsed_secs();
    // В креативе урона нет — и звука урона тоже.
    if rules.creative() {
        hits.clear();
        return;
    }
    for d in hits.read() {
        if now - *last < 0.25 {
            continue;
        }
        *last = now;
        let id = match d.cause {
            C::Fall => SfxId::Fall,
            C::Starvation => SfxId::Hunger,
            _ => SfxId::Hurt,
        };
        out.write(Sfx::here(id));
    }
}

/// Мало кислорода — пузыри каждые 1,6 с; сильный голод — урчание раз в 25 с.
fn vitals(time: Res<Time>, v: Option<Res<crate::hud::Vitals>>, mut out: MessageWriter<Sfx>, mut next_at: Local<(f32, f32, f32)>) {
    let Some(v) = v else { return };
    let now = time.elapsed_secs();
    let (gasp_at, growl_at, prev_oxygen) = &mut *next_at;
    let losing = v.oxygen < *prev_oxygen;
    *prev_oxygen = v.oxygen;
    if losing && v.oxygen > 0.0 && v.oxygen < v.max_oxygen * 0.3 && now >= *gasp_at {
        *gasp_at = now + 1.6;
        out.write(Sfx::here(SfxId::Gasp));
    }
    if v.health > 0.0 && v.hunger > 0.0 && v.hunger < v.max_hunger * 0.15 && now >= *growl_at {
        if *growl_at > 0.0 {
            out.write(Sfx::here(SfxId::Hunger));
        }
        *growl_at = now + 25.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Усиление не даёт треска: тихое не меняется, громкое не выше 1, порядок сохраняется.
    #[test]
    fn soft_limit_keeps_peaks_below_one() {
        assert_eq!(soft(0.3), 0.3);
        assert_eq!(soft(-0.3), -0.3);
        for k in 1..200 {
            let (a, b) = (soft((k - 1) as f32 * 0.01), soft(k as f32 * 0.01));
            assert!(b > a && b < 1.0);
        }
    }

    /// Куст слышно везде, где видно его листья, и не слышно в стороне; над кустом и под кроной — тишина.
    #[test]
    fn leaves_are_heard_where_they_are_seen() {
        use crate::nature::{Body, Kind, Solid};
        let bush = Solid { kind: Kind::Bush, body: Body::Sphere { lift: 0.45, r: 0.95 }, obstacle: None, hp: 2.0, max_hp: 2.0, color: 0 };
        let heard = |x: f32, y: f32| leaf_touch(&bush, Vec3::ZERO, Vec3::new(x, y, 0.0)).is_some();
        assert!(heard(0.0, 0.0) && heard(1.3, 0.0));
        assert!(!heard(2.0, 0.0) && !heard(0.0, 2.0));
        let palm = Solid { kind: Kind::Palm, body: Body::Trunk { lean: Vec3::X, height: 6.0, r0: 0.3, r1: 0.2, rings: 8.0 }, color: 0, ..bush };
        assert!(leaf_touch(&palm, Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0)).is_none(), "под пальмой листьев нет");
        assert!(leaf_touch(&palm, Vec3::ZERO, Vec3::new(1.0, 5.5, 0.0)).is_some());
    }

    /// Сквозь заросли: звук есть при любой скорости, в густых кустах не чаще `RUSTLE_GAP`, в стороне тихо.
    #[test]
    fn foliage_rustles_at_any_speed_without_spam() {
        use crate::nature::{Body, Kind, Solid};
        let run = |speed: f32, bushes: usize, off: f32| {
            let mut app = App::new();
            app.add_message::<Sfx>().init_resource::<Time>().init_resource::<crate::farm::trees::Trees>().add_systems(Update, foliage);
            for i in 0..bushes {
                app.world_mut().spawn((
                    Solid { kind: Kind::Bush, body: Body::Sphere { lift: 0.45, r: 0.95 }, obstacle: None, hp: 2.0, max_hp: 2.0, color: 0 },
                    GlobalTransform::from_xyz(20.0 + i as f32 * 1.2, 0.0, off),
                ));
            }
            let me = app.world_mut().spawn((crate::player::Player::at_rest(), Transform::default())).id();
            let (dt, mut n, mut t) = (1.0 / 60.0, 0, 0.0);
            while t * speed < 50.0 {
                app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(dt));
                app.world_mut().get_mut::<Transform>(me).unwrap().translation.x = t * speed;
                app.update();
                n += app.world_mut().resource_mut::<Messages<Sfx>>().drain().count();
                t += dt;
            }
            n
        };
        for speed in [2.0, 7.0, 25.0] {
            assert!(run(speed, 1, 0.0) >= 1, "один куст, {speed} м/с");
            assert_eq!(run(speed, 1, 4.0), 0, "мимо, {speed} м/с");
        }
        // 12 кустов подряд — 16 м листвы, 2,3 с бега.
        let n = run(7.0, 12, 0.0);
        assert!((5..=12).contains(&n), "густые кусты: {n}");
    }

    /// Ветер: прыжок молчит, чем дольше падаешь — тем громче, медленный спуск молчит.
    #[test]
    fn wind_grows_with_the_fall() {
        assert_eq!(fall_wind(2.0, 10.0), 0.0);
        assert_eq!(fall_wind(30.0, 3.0), 0.0);
        assert!(fall_wind(8.0, 20.0) > 0.2);
        assert!(fall_wind(20.0, 30.0) > fall_wind(8.0, 20.0));
        assert_eq!(fall_wind(60.0, 50.0), 1.0);
    }

    /// Число вариантов в `spec` совпадает с файлами в assets/sfx (после замены звуков легко забыть).
    #[test]
    fn every_variant_file_exists() {
        for id in SfxId::ALL {
            let (name, n, _) = id.spec();
            for k in 1..=n + 1 {
                let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("assets/sfx/{name}_{k}.ogg"));
                assert_eq!(p.exists(), k <= n, "{}", p.display());
            }
        }
    }
}

/// Рыбалка: заброс и катушка — у игрока; всплеск поплавка, поклёвка, рыба из воды и сход — со стороны
/// поплавка (Update 6.1, этап 5). Точка — на полпути к поплавку: на 20–30 м звук иначе почти пропадает.
fn fishing(
    time: Res<Time>,
    f: Option<Res<crate::fishing::Fishing>>,
    me: Query<&Transform, With<crate::player::Player>>,
    mut out: MessageWriter<Sfx>,
    mut last: Local<(Option<crate::fishing::Phase>, f32)>,
) {
    use crate::fishing::Phase;
    let Some(f) = f else {
        return;
    };
    let (was, ref mut reel) = *last;
    let changed = |to: Phase| was.is_some_and(|w| w != to) && f.phase == to;
    let there = me.single().map_or(f.bobber(), |tf| tf.translation.lerp(f.bobber(), 0.5));
    let at = |id| Sfx { id, at: Some(there) };
    if changed(Phase::Flying) {
        out.write(Sfx::here(SfxId::FishCast));
    }
    if was == Some(Phase::Flying) && f.phase == Phase::Waiting {
        out.write(at(SfxId::ItemSplash));
    }
    if changed(Phase::Bite) {
        out.write(at(SfxId::FishBite));
    }
    if changed(Phase::Caught) {
        out.write(at(SfxId::SplashSmall));
    }
    if changed(Phase::Result) && f.game.result == Some(0) {
        out.write(at(SfxId::ItemSplash));
    }
    if f.phase == Phase::Reeling {
        *reel -= time.delta_secs();
        if *reel <= 0.0 {
            out.write(Sfx::here(SfxId::FishReel));
            *reel = 1.35;
        }
    } else {
        *reel = 0.0;
    }
    last.0 = Some(f.phase);
}

/// Фон по кругу: громкость плавно идёт к нужной, звук не обрывается.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
enum Loop {
    Waves,
    Underwater,
    Lift,
    /// Пар из-под люка при спуске в сектор.
    Steam,
    /// Треск горящего костра рядом (правки 2026-12-11b, этап E).
    Fire,
    /// Update 6.2, этап 5: пчёлы рядом (`Hum` от `critters::bees`) и свист ветра при падении.
    Bees,
    Wind,
    /// Update 6.2, этап 8: листва и тихий гул Царь-Древа.
    Grove,
}

/// Насколько слышно ближайшую пчелу: громкость 0..1, злая ли и где она. Пишет `critters::bees::buzz`.
#[derive(Resource, Default)]
pub struct Hum {
    pub level: f32,
    pub angry: bool,
    pub at: Option<Vec3>,
}

/// Свист ветра при падении 0..1: растёт с пройденной высотой, у маленьких прыжков его нет.
fn fall_wind(fallen: f32, speed: f32) -> f32 {
    let k = ((fallen - 3.0) / 37.0).clamp(0.0, 1.0);
    // Корень: слышно уже с 5–6 м, дальше крепнет до 40 м. Медленный спуск (вода, лестница) молчит.
    k.sqrt() * ((speed - 8.0) / 6.0).clamp(0.0, 1.0)
}

impl Loop {
    fn spec(self) -> (&'static [&'static str], f32) {
        match self {
            Loop::Waves => (&["sfx/waves_1.ogg", "sfx/waves_2.ogg"], 0.5),
            Loop::Underwater => (&["sfx/underwater_1.ogg"], 0.6),
            Loop::Lift => (&["sfx/lift_1.ogg"], 0.55),
            Loop::Steam => (&["sfx/hatch_smoke_1.ogg"], 0.6),
            Loop::Fire => (&["sfx/fire_1.ogg"], 0.7),
            Loop::Bees => (&["sfx/bees_1.ogg"], 0.28),
            Loop::Wind => (&["sfx/fall_wind_1.ogg"], 0.6),
            Loop::Grove => (&["sfx/king_tree_1.ogg"], 0.5),
        }
    }

    /// Подпись в субтитрах, пока петля слышна.
    fn caption(self) -> &'static str {
        match self {
            Loop::Waves => "Плещут волны",
            Loop::Underwater => "Гул под водой",
            Loop::Lift => "Гудит лифт",
            Loop::Steam => "Шипит пар",
            Loop::Fire => "Трещит костёр",
            Loop::Bees => "Жужжит пчела",
            Loop::Wind => "Свистит ветер",
            Loop::Grove => "Шелестит Царь-Древо",
        }
    }
}

/// Текущая громкость петли 0..1.
#[derive(Component, Default)]
struct LoopLevel(f32);

fn start_loops(mut commands: Commands, assets: Res<AssetServer>) {
    let pick = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos())) as usize;
    for l in [Loop::Waves, Loop::Underwater, Loop::Lift, Loop::Steam, Loop::Fire, Loop::Bees, Loop::Wind, Loop::Grove] {
        let (files, _) = l.spec();
        commands.spawn((
            l,
            LoopLevel::default(),
            AudioPlayer::new(assets.load(files[pick % files.len()])),
            PlaybackSettings { mode: PlaybackMode::Loop, volume: Volume::Linear(0.0), ..default() },
        ));
    }
}

/// Доля моря на кольцах вокруг игрока: у берега часть точек — море, часть — суша.
fn shore(at: Vec3) -> f32 {
    if at.y > crate::water::WATER_Y + 14.0 || at.y < crate::water::WATER_Y - 1.0 {
        return 0.0;
    }
    let mut sea = 0;
    let mut all = 0;
    for r in [5.0, 11.0, 18.0] {
        for k in 0..12 {
            let a = k as f32 / 12.0 * std::f32::consts::TAU;
            all += 1;
            sea += usize::from(crate::water::is_sea(at.x + a.cos() * r, at.z + a.sin() * r));
        }
    }
    let f = sea as f32 / all as f32;
    // Совсем без моря — тихо; посреди моря тоже тише, чем у кромки.
    (f * 2.5).min(1.0) * (1.0 - 0.5 * f)
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn ambient(
    time: Res<Time>,
    settings: Res<crate::save::Settings>,
    screen: Res<crate::menu::Screen>,
    under: Option<Res<crate::water::Underwater>>,
    player: Query<(&Transform, &crate::player::Player)>,
    cages: Query<&GlobalTransform, With<crate::camp::Cage>>,
    fires: Query<(&GlobalTransform, &crate::qol::campfire::Campfire)>,
    mut loops: Query<(&Loop, &mut LoopLevel, Option<&mut AudioSink>)>,
    (descent, record, hum, rules, fly): (
        Option<Res<crate::sector::ride::Descent>>,
        Option<Res<crate::records::RecordOn>>,
        Res<Hum>,
        Res<crate::rules::Rules>,
        Res<crate::rules::Fly>,
    ),
    mut lift: Local<(Option<f32>, f32)>,
    mut shore_cache: Local<(f32, f32)>,
    mut drop: Local<(f32, f32)>,
    mut captions: ResMut<crate::subtitles::Captions>,
) {
    let dt = time.delta_secs();
    let playing = *screen == crate::menu::Screen::Playing;
    let master = if crate::music::muted() || !playing || crate::death_system::hushed() { 0.0 } else { settings.sfx_volume() * record.map_or(1.0, |r| r.others()) };
    let body = player.single().ok();
    let me = body.map(|(t, _)| t.translation);
    let wet = under.is_some_and(|u| u.active());
    // Лифт: едет — гул у клетки, встал после езды — лязг.
    let mut lift_level = 0.0;
    let mut lift_at = None;
    if let (Ok(cage), Some(me)) = (cages.single(), me) {
        lift_at = Some(cage.translation());
        let y = cage.translation().y;
        let speed = lift.0.map_or(0.0, |was| (y - was).abs() / dt.max(1e-3));
        lift.0 = Some(y);
        let near = (1.0 - cage.translation().distance(me) / 40.0).clamp(0.0, 1.0);
        if speed > 0.3 && speed < 40.0 {
            lift.1 += dt;
            lift_level = near;
        } else {
            if lift.1 > 0.6 && playing {
                play_at(SfxId::LiftStop, cage.translation());
            }
            lift.1 = 0.0;
        }
    }
    // Падение: сколько пролетел вниз без опоры. Вода, полёт в креативе и скачок места сбрасывают счёт.
    let (fallen, was_y) = &mut *drop;
    let mut wind = 0.0;
    if let Some((tf, p)) = body {
        let down = *was_y - tf.translation.y;
        *was_y = tf.translation.y;
        let flying = rules.spectator() || rules.creative() && fly.0;
        if p.on_ground || p.swimming || wet || flying || p.velocity.y > -1.0 || down.abs() > 8.0 {
            *fallen = 0.0;
        } else {
            *fallen += down.max(0.0);
        }
        wind = fall_wind(*fallen, -p.velocity.y);
    }
    // Костёр: громче всего у ближайшего горящего, слышно до 14 м, у догорающего тише.
    let mut fire_level = 0.0f32;
    let mut fire_at = None;
    if let Some(me) = me {
        for (tf, c) in &fires {
            let k = match c.fire.state() {
                crate::qol::campfire::State::Burning => 1.0,
                crate::qol::campfire::State::Low => 0.5,
                crate::qol::campfire::State::Out => continue,
            };
            let near = (1.0 - tf.translation().distance(me) / 14.0).clamp(0.0, 1.0);
            let v = near * near * k;
            if v > fire_level {
                fire_level = v;
                fire_at = Some(tf.translation());
            }
        }
    }
    // Берег считаем раз в полсекунды: 36 точек.
    shore_cache.1 -= dt;
    if shore_cache.1 <= 0.0 {
        shore_cache.1 = 0.5;
        shore_cache.0 = me.map_or(0.0, shore);
    }
    let grove = me.map_or(0.0, crate::structures::king::closeness);
    for (l, mut level, sink) in &mut loops {
        let want = match l {
            Loop::Waves if !wet => shore_cache.0,
            Loop::Waves => 0.0,
            Loop::Underwater => f32::from(u8::from(wet)),
            Loop::Lift => lift_level,
            Loop::Steam => f32::from(u8::from(descent.as_ref().is_some_and(|d| d.steaming()))),
            Loop::Fire => fire_level,
            Loop::Bees => hum.level,
            Loop::Wind => wind,
            Loop::Grove if wet => 0.0,
            Loop::Grove => grove,
        };
        let rate = match l {
            Loop::Lift => 4.0,
            // Ветер крепнет плавно, а на земле и в воде стихает сразу.
            Loop::Wind if want < level.0 => 9.0,
            Loop::Wind | Loop::Bees => 3.0,
            _ => 1.2,
        };
        level.0 += (want - level.0).clamp(-rate * dt, rate * dt);
        let volume = level.0 * l.spec().1 * master * LOOP_BOOST;
        if let Some(mut sink) = sink {
            sink.set_volume(Volume::Linear(volume));
            // Злая пчела звенит выше, быстрый ветер свистит тоньше.
            match l {
                Loop::Bees => sink.set_speed(if hum.angry { 1.22 } else { 1.0 }),
                Loop::Wind => sink.set_speed(0.85 + 0.35 * level.0),
                _ => {}
            }
        }
        // Субтитр держится, пока петлю слышно; потом гаснет сам.
        if settings.subtitles && volume > if *l == Loop::Bees { 0.02 } else { 0.05 } {
            let at = match l {
                Loop::Lift => lift_at,
                Loop::Fire => fire_at,
                Loop::Bees => hum.at,
                _ => None,
            };
            captions.hold(l.caption(), at);
        }
    }
}

/// Изредка рядом с игроком в святилище Царь-Древа тихо звенит спора.
fn chimes(time: Res<Time>, player: Query<&Transform, With<crate::player::Player>>, mut out: MessageWriter<Sfx>, mut wait: Local<f32>) {
    *wait -= time.delta_secs();
    if *wait > 0.0 {
        return;
    }
    let Ok(tf) = player.single() else {
        return;
    };
    // Без внешнего случая: дробная часть времени гуляет сама.
    let roll = (time.elapsed_secs() * 7.31).fract();
    *wait = 5.0 + 7.0 * roll;
    if crate::structures::king::peaceful(tf.translation) {
        out.write(Sfx { id: SfxId::Spore, at: Some(tf.translation + Quat::from_rotation_y(roll * 43.0) * Vec3::new(0.0, 2.5, 4.0)) });
    }
}

/// Полуширина тела: лист задевает не середина игрока, а бок.
const SHOULDER: f32 = 0.3;

/// Каких листьев касается тело (ноги в `feet`, рост 1,7 м): точка касания или `None`.
/// Куст — шар по настоящим комкам модели (они шире шара для ударов), крона клёна и пальмы — приплюснутый шар.
fn leaf_touch(s: &crate::nature::Solid, at: Vec3, feet: Vec3) -> Option<Vec3> {
    use crate::nature::{Body, Kind, MAPLE_COLOR};
    let (c, r, half) = match (s.kind, &s.body) {
        (Kind::Bush, Body::Sphere { lift, r, .. }) => (at + Vec3::Y * *lift, r * 1.25, r * 0.95),
        (Kind::Palm, Body::Trunk { lean, height, .. }) if s.color == MAPLE_COLOR => {
            (at + *lean + Vec3::Y * (height * 0.85), 1.0 + height * 0.22, height * 0.35)
        }
        (Kind::Palm, Body::Trunk { lean, height, .. }) => (at + *lean + Vec3::Y * *height, 2.2, 0.9),
        _ => return None,
    };
    touch(c, r, half, feet)
}

/// Тело касается приплюснутого шара (радиус `r`, полувысота `half`): ближайшая к его середине точка тела.
fn touch(c: Vec3, r: f32, half: f32, feet: Vec3) -> Option<Vec3> {
    let p = Vec3::new(feet.x, c.y.clamp(feet.y, feet.y + 1.7), feet.z);
    let side = (p.xz().distance(c.xz()) - SHOULDER).max(0.0) / r;
    let up = (p.y - c.y) / half;
    (side * side + up * up < 1.0).then_some(p)
}

/// Не чаще: шорохи в густых зарослях не сливаются в треск.
const RUSTLE_GAP: f32 = 0.32;
/// Через столько метров пути внутри листвы — новый шорох.
const RUSTLE_STEP: f32 = 1.5;
/// Шаг проверки пути: быстрый бег и полёт не проскакивают куст между проверками.
const RUSTLE_SCAN: f32 = 0.5;

/// Шорох листвы: задел куст, крону или саженец — сразу, дальше через каждые `RUSTLE_STEP` пути внутри.
///
/// Раньше звук терялся: куст считался уже, чем нарисован, тело — точкой, у пальм и саженцев листвы не было
/// вовсе, а положение проверялось раз в 0,08 с без пути между проверками.
fn foliage(
    time: Res<Time>,
    player: Query<&Transform, With<crate::player::Player>>,
    solids: Query<(&crate::nature::Solid, &GlobalTransform)>,
    trees: Res<crate::farm::trees::Trees>,
    mut out: MessageWriter<Sfx>,
    // Был ли внутри, ждать до следующего звука, до проверки, путь с прошлого звука, прошлое место.
    mut state: Local<(bool, f32, f32, f32, Vec3)>,
) {
    let Ok(tf) = player.single() else {
        return;
    };
    let dt = time.delta_secs();
    let (was_in, wait, check, walked, from) = &mut *state;
    *wait -= dt;
    *check -= dt;
    if *check > 0.0 {
        return;
    }
    *check = 0.08;
    let feet = tf.translation;
    let path = from.distance(feet);
    // Телепорт — не путь сквозь листву.
    let start = if path > 8.0 { feet } else { *from };
    *from = feet;
    let near: Vec<_> = solids
        .iter()
        .map(|(s, g)| (s, g.translation()))
        .filter(|(s, at)| s.kind != crate::nature::Kind::Rock && at.xz().distance(feet.xz()) < 16.0)
        .collect();
    let steps = (start.distance(feet) / RUSTLE_SCAN).ceil().max(1.0) as usize;
    let hit = (0..=steps).rev().find_map(|i| {
        let at = start.lerp(feet, i as f32 / steps as f32);
        near.iter().find_map(|(s, g)| leaf_touch(s, *g, at)).or_else(|| trees.leaves_at(at).and_then(|(c, r, half)| touch(c, r, half, at)))
    });
    let Some(at) = hit else {
        *was_in = false;
        return;
    };
    *walked += start.distance(feet);
    if *wait <= 0.0 && (!*was_in || *walked >= RUSTLE_STEP) {
        out.write(Sfx { id: SfxId::Leaves, at: Some(at) });
        *wait = RUSTLE_GAP;
        *walked = 0.0;
        *was_in = true;
    }
}
