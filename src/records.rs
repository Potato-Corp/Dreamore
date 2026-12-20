//! Проигрыватель и пластинки (Prerelease Update Part 2, п. 2).
//!
//! Проигрыватель — станция с верстака: деревянный ящик на ножках, золотая труба, диск и тонарм
//! с иглой. Гладкая модель «как рыба» (`structures::geo::Geo`), пиксельный вид даёт фильтр экрана.
//! Диск и тонарм — отдельные дети-сущности: диск крутится, игла скользит от края к середине.
//!
//! E с пластинкой в руке — поставить её и играть (старая возвращается в инвентарь).
//! E без пластинки в руке — играть или остановить. Shift+E — достать пластинку.
//! Песня начинается не сразу (правка 2026-12-16): тонарм переезжает на диск, игла касается и шуршит по
//! дорожке, и только потом музыка (`Cue`).
//! Пока играет пластинка и игрок её слышит, музыка биома затихает (`RecordOn`, `music.rs`);
//! после конца или остановки через пару секунд снова начинается обычная музыка.
//!
//! Пластинки находят в сундуках построек (`maybe_add`). Песни: `assets/music/records/<id>.mp3|ogg`.
//! Номер пластинки входит в сохранения: новые — только в конец `RECORDS`.

use crate::inventory::{Gain, Inventory, Item, Stack};
use crate::menu::Screen;
use crate::player::Player;
use crate::structures::geo::{Geo, Rgb, mix, shade};
use bevy::audio::{AudioSink, AudioSinkPlayback, PlaybackMode, Volume};
use bevy::prelude::*;
use std::f32::consts::{PI, TAU};

pub struct Record {
    /// Имя файла в `assets/music/records/` и часть ключа предмета.
    pub id: &'static str,
    pub item_id: &'static str,
    pub name: &'static str,
    /// Цвета наклейки от центра к краю (плавный переход).
    pub label: [Rgb; 3],
    /// Цвет самой пластинки вокруг наклейки (обычно чёрный).
    pub rim: Rgb,
}

const VINYL: Rgb = [0.07, 0.07, 0.08];

// Номера входят в сохранения: старые шесть временных пластинок заменены этими на тех же местах.
pub const RECORDS: [Record; 8] = [
    Record { id: "amber", item_id: "record_amber", name: "Пластинка «Amber»", label: [[0.98, 0.80, 0.26], [0.94, 0.50, 0.12], [0.48, 0.26, 0.10]], rim: VINYL },
    Record { id: "grass", item_id: "record_grass", name: "Пластинка «Grass»", label: [[0.78, 0.97, 0.22], [0.55, 0.86, 0.36], [0.16, 0.58, 0.20]], rim: VINYL },
    Record { id: "juice", item_id: "record_juice", name: "Пластинка «Juice»", label: [[0.99, 0.88, 0.30], [0.97, 0.93, 0.80], [0.84, 0.72, 0.52]], rim: VINYL },
    Record { id: "jump", item_id: "record_jump", name: "Пластинка «Jump»", label: [[0.98, 0.98, 0.98], [0.86, 0.86, 0.88], [0.72, 0.72, 0.75]], rim: [0.58, 0.07, 0.12] },
    Record { id: "waves", item_id: "record_waves", name: "Пластинка «Waves»", label: [[0.30, 0.92, 0.82], [0.24, 0.76, 0.90], [0.20, 0.52, 0.94]], rim: VINYL },
    Record { id: "nubs", item_id: "record_nubs", name: "Пластинка «Nubs»", label: [[0.42, 0.72, 1.0], [0.28, 0.58, 0.96], [0.18, 0.44, 0.88]], rim: [0.96, 0.80, 0.19] },
    // Бывшая песня титров (2026-12-10): золотой центр, серый ободок.
    Record { id: "room", item_id: "record_room", name: "Пластинка «Room»", label: [[1.0, 0.88, 0.42], [0.94, 0.72, 0.22], [0.72, 0.50, 0.12]], rim: [0.56, 0.56, 0.59] },
    // Update 6.2, песня обновления про стройку: наоборот, сама пластинка оранжевая, середина чёрная.
    Record { id: "built_by_hand", item_id: "record_built_by_hand", name: "Пластинка «Built By Hand»", label: [[0.05, 0.05, 0.06], [0.08, 0.075, 0.08], [0.13, 0.115, 0.11]], rim: [0.96, 0.47, 0.10] },
];

pub fn record(n: u8) -> Option<&'static Record> {
    RECORDS.get(n as usize)
}

pub fn label(n: u8) -> [Rgb; 3] {
    record(n).map_or([[0.8, 0.8, 0.8]; 3], |r| r.label)
}

pub fn rim(n: u8) -> Rgb {
    record(n).map_or(VINYL, |r| r.rim)
}

/// Файл песни пластинки из `music/records/`.
fn track(n: u8) -> Option<String> {
    let r = record(n)?;
    let dir = crate::assets_dir().join("music").join("records");
    ["ogg", "mp3"].into_iter().find(|ext| dir.join(format!("{}.{ext}", r.id)).is_file()).map(|ext| format!("music/records/{}.{ext}", r.id))
}

/// Громкость пластинки рядом (как музыка меню, громче фоновой).
const VOLUME: f32 = 0.6;
/// Ближе этого — полная громкость, дальше `RANGE` — тишина и снова музыка биома.
const NEAR: f32 = 4.0;
const RANGE: f32 = 32.0;
/// Оборотов в секунду: 33⅓ в минуту.
const SPIN: f32 = TAU * 33.333 / 60.0;
/// За сколько секунд игла проходит пластинку от края до середины.
const SIDE_SECS: f32 = 240.0;

// Размеры модели (метры, центр основания в нуле, перёд +Z).
const TOP: f32 = 0.64;
/// Середина диска и его радиус.
const PLATTER: Vec3 = Vec3::new(-0.05, TOP, 0.03);
const PLATTER_R: f32 = 0.2;
const DISC_R: f32 = 0.185;
/// Ось тонарма и длина от оси до иглы.
const PIVOT: Vec3 = Vec3::new(0.19, TOP, 0.21);
const ARM_L: f32 = 0.27;
/// Где игла в начале и в конце пластинки (расстояние от середины).
const GROOVE: (f32, f32) = (0.172, 0.096);
/// Высота диска над крышкой и толщина пластинки.
const PLATTER_H: f32 = 0.028;
const DISC_H: f32 = 0.006;
/// Радиус цветной наклейки в середине.
const LABEL_R: f32 = 0.092;

/// Проигрыватель в мире.
#[derive(Component, Default)]
pub struct Turntable {
    pub disc: Option<u8>,
    /// Звук пластинки, пока играет.
    sound: Option<Entity>,
    /// Скорость вращения (рад/с) и поворот диска.
    speed: f32,
    turn: f32,
    /// Поворот тонарма сейчас.
    arm: f32,
}

impl Turntable {
    pub fn from_store(store: Option<[Option<Stack>; crate::inventory::CHEST_SLOTS]>) -> Self {
        let disc = store.and_then(|s| s[0]).and_then(|s| match s.item {
            Item::Record(n) => Some(n),
            _ => None,
        });
        Self { disc, arm: rest_angle(), ..default() }
    }

    pub fn playing(&self) -> bool {
        self.sound.is_some()
    }
}

#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum Part {
    Platter,
    Disc,
    Arm,
}

/// Звук пластинки и его проигрыватель.
#[derive(Component)]
struct RecordSound(Entity);

/// Песня ещё не началась: сколько секунд с пуска, коснулась ли игла. `None` — снимок без звука.
#[derive(Component)]
struct Cue {
    path: Option<String>,
    t: f32,
    down: bool,
}

/// Когда игла касается диска и когда начинается песня, с от пуска.
const NEEDLE_AT: f32 = 0.7;
const SONG_AT: f32 = 2.4;

/// Пластинку сейчас слышно: музыка биома молчит.
#[derive(Resource, Default)]
pub struct RecordOn {
    pub on: bool,
    /// Насколько пластинка заглушает остальное, 0..1 (плавно).
    duck: f32,
}

impl RecordOn {
    /// Множитель громкости звуков мира и игрока: у играющего проигрывателя они тише (просьба 2026-12-17).
    pub fn others(&self) -> f32 {
        1.0 - 0.65 * self.duck
    }
}

/// E по проигрывателю (из `craft::use_station`).
#[derive(Message, Clone, Copy)]
pub struct UseTurntable(pub Entity);

#[derive(Resource)]
pub struct RecordAssets {
    platter: Handle<Mesh>,
    discs: Vec<Handle<Mesh>>,
    arm: Handle<Mesh>,
}

pub struct RecordsPlugin;

impl Plugin for RecordsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<RecordOn>()
            .add_message::<UseTurntable>()
            .add_systems(Startup, setup)
            .add_systems(Update, (furnish, command, use_turntable, cues, sounds, animate, unstack).chain());
    }
}

/// Стопки пластинок из старых сохранений — по одной в клетку (в инвентаре и открытом сундуке).
fn unstack(mut inv: ResMut<crate::inventory::Inventory>, mut chest: ResMut<crate::inventory::ChestView>) {
    use crate::inventory::{over_stacked, unstack_over};
    if over_stacked(&inv.slots) {
        unstack_over(&mut inv.slots);
    }
    if over_stacked(&chest.slots) {
        unstack_over(&mut chest.slots);
    }
}

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>) {
    commands.insert_resource(RecordAssets {
        platter: meshes.add(platter()),
        discs: (0..RECORDS.len() as u8).map(|n| meshes.add(disc(label(n), rim(n)))).collect(),
        arm: meshes.add(arm()),
    });
}

/// Новому проигрывателю — диск, пластинка и тонарм.
fn furnish(
    mut commands: Commands,
    assets: Res<RecordAssets>,
    // Станции на материале построек: со старым `StandardMaterial` запрос ничего не находил,
    // и у проигрывателя не было ни диска, ни пластинки, ни тонарма (правки 2026-12-11b).
    added: Query<(Entity, &MeshMaterial3d<crate::structures::StructureMat>, &Turntable), Added<Turntable>>,
) {
    for (e, mat, t) in &added {
        commands.entity(e).with_children(|c| {
            c.spawn((Part::Platter, Mesh3d(assets.platter.clone()), MeshMaterial3d(mat.0.clone()), Transform::from_translation(PLATTER)));
            c.spawn((
                Part::Disc,
                Mesh3d(assets.discs[0].clone()),
                MeshMaterial3d(mat.0.clone()),
                Transform::from_translation(PLATTER + Vec3::Y * PLATTER_H),
                if t.disc.is_some() { Visibility::Inherited } else { Visibility::Hidden },
            ));
            c.spawn((Part::Arm, Mesh3d(assets.arm.clone()), MeshMaterial3d(mat.0.clone()), Transform::from_translation(PIVOT).with_rotation(Quat::from_rotation_y(rest_angle()))));
        });
    }
}

/// Подсказка под прицелом.
pub fn prompt(t: &Turntable, held: Option<Item>) -> String {
    let name = |n: u8| record(n).map_or("Пластинка", |r| r.name);
    match (held, t.disc) {
        (Some(Item::Record(n)), None) => format!("[E] Поставить: {}", name(n)),
        (Some(Item::Record(n)), Some(_)) => format!("[E] Сменить на: {}", name(n)),
        (_, Some(n)) if t.playing() => format!("[E] Стоп — {}  ·  [Shift+E] Достать", name(n)),
        (_, Some(n)) => format!("[E] Играть: {}  ·  [Shift+E] Достать", name(n)),
        (_, None) => "Проигрыватель: нужна пластинка в руке".into(),
    }
}

/// /record [номер] — для снимков и проверки: ближайший проигрыватель (до 8 м).
fn command(
    mut cmds: MessageReader<crate::chat::ChatCommand>,
    player: Query<&Transform, With<Player>>,
    mut tables: Query<(Entity, &mut Turntable, &Transform)>,
    mut out: MessageWriter<UseTurntable>,
) {
    for crate::chat::ChatCommand(c) in cmds.read() {
        let mut w = c.split_whitespace();
        if w.next() != Some("record") {
            continue;
        }
        let Ok(me) = player.single().map(|t| t.translation) else {
            continue;
        };
        let Some((e, mut t, _)) = tables.iter_mut().filter(|(_, _, tf)| tf.translation.distance(me) < 8.0).min_by(|a, b| a.2.translation.distance(me).total_cmp(&b.2.translation.distance(me))) else {
            continue;
        };
        if let Some(n) = w.next().and_then(|n| n.parse::<u8>().ok()).filter(|n| (*n as usize) < RECORDS.len()) {
            t.disc = Some(n);
            if t.playing() {
                continue;
            }
        }
        out.write(UseTurntable(e));
    }
}

#[allow(clippy::too_many_arguments)]
fn use_turntable(
    mut commands: Commands,
    mut msgs: MessageReader<UseTurntable>,
    keys: Res<ButtonInput<KeyCode>>,
    mut inv: ResMut<Inventory>,
    mut tables: Query<(&mut Turntable, &Transform)>,
    mut gain: MessageWriter<Gain>,
    mut notice: ResMut<crate::inventory::Notice>,
) {
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    for m in msgs.read() {
        let Ok((mut t, tf)) = tables.get_mut(m.0) else {
            continue;
        };
        let at = tf.translation + Vec3::Y * 0.8;
        let stop = |t: &mut Turntable, commands: &mut Commands| {
            if let Some(s) = t.sound.take() {
                commands.entity(s).try_despawn();
            }
        };
        if shift {
            stop(&mut t, &mut commands);
            if let Some(n) = t.disc.take() {
                gain.write(Gain { item: Item::Record(n), count: 1, at, wear: 0, mods: None });
            }
            continue;
        }
        if let Some(Item::Record(n)) = inv.held() {
            let slot = inv.selected;
            inv.use_one(slot);
            stop(&mut t, &mut commands);
            if let Some(old) = t.disc.replace(n) {
                gain.write(Gain { item: Item::Record(old), count: 1, at, wear: 0, mods: None });
            }
            t.sound = start(&mut commands, m.0, n);
            continue;
        }
        match t.disc {
            Some(_) if t.playing() => stop(&mut t, &mut commands),
            Some(n) => t.sound = start(&mut commands, m.0, n),
            None => notice.0 = Some("Возьми пластинку в руку: их находят в сундуках построек".into()),
        }
    }
}

/// Мультиплеер: проигрыватель у другого игрока — эта пластинка, играет ли. Повторяет у себя.
pub fn remote_state(world: &mut World, e: Entity, disc: Option<u8>, play: bool) {
    let Some(mut t) = world.get_mut::<Turntable>(e) else {
        return;
    };
    if t.disc == disc && t.sound.is_some() == play {
        return;
    }
    let old = t.sound.take();
    t.disc = disc;
    if let Some(s) = old {
        let _ = world.try_despawn(s);
    }
    let Some(n) = disc.filter(|_| play) else {
        return;
    };
    let Some(path) = track(n) else {
        return;
    };
    let sound = world.spawn(cue(e, path)).id();
    if let Some(mut t) = world.get_mut::<Turntable>(e) {
        t.sound = Some(sound);
    }
}

/// Снимки без звука: всё равно «играет», чтобы крутился диск.
fn cue(table: Entity, path: String) -> (RecordSound, Cue) {
    (RecordSound(table), Cue { path: (!crate::music::muted()).then_some(path), t: 0.0, down: false })
}

fn start(commands: &mut Commands, table: Entity, n: u8) -> Option<Entity> {
    let path = track(n)?;
    info!("пластинка: {path}");
    Some(commands.spawn(cue(table, path)).id())
}

/// Пауза перед песней: игла опускается, шуршит, потом музыка. Файл грузится заранее.
fn cues(
    mut commands: Commands,
    time: Res<Time>,
    screen: Res<Screen>,
    assets: Res<AssetServer>,
    tables: Query<&Transform, With<Turntable>>,
    mut q: Query<(Entity, &RecordSound, &mut Cue)>,
    mut early: Local<Vec<Handle<AudioSource>>>,
) {
    if *screen != Screen::Playing {
        return;
    }
    for (e, s, mut c) in &mut q {
        if c.t == 0.0
            && let Some(p) = &c.path
        {
            early.push(assets.load::<AudioSource>(p.clone()));
        }
        c.t += time.delta_secs();
        if !c.down && c.t >= NEEDLE_AT {
            c.down = true;
            if let Ok(tf) = tables.get(s.0) {
                crate::sound::play_at(crate::sound::SfxId::RecordStart, tf.translation + Vec3::Y * 0.8);
            }
        }
        if c.t < SONG_AT {
            continue;
        }
        let mut song = commands.entity(e);
        song.remove::<Cue>();
        if let Some(p) = c.path.take() {
            song.insert((
                AudioPlayer::new(assets.load::<AudioSource>(p)),
                PlaybackSettings { mode: PlaybackMode::Despawn, volume: Volume::Linear(0.0), ..default() },
            ));
        }
    }
    if q.is_empty() {
        early.clear();
    }
}

/// За сколько секунд пластинка появляется, затихает и глушит остальные звуки.
const FADE: f32 = 1.2;

/// Громкость по расстоянию; звук без проигрывателя (мир выгружен, станцию сломали) — убрать.
#[allow(clippy::too_many_arguments)]
fn sounds(
    mut commands: Commands,
    (time, screen, prev): (Res<Time<Real>>, Res<Screen>, Option<Res<crate::menu::Prev>>),
    player: Query<&Transform, With<Player>>,
    mut tables: Query<(&mut Turntable, &Transform)>,
    mut playing: Query<(Entity, &RecordSound, Option<&mut AudioSink>)>,
    mut on: ResMut<RecordOn>,
    settings: Res<crate::save::Settings>,
    mut fade: Local<f32>,
) {
    let dt = time.delta_secs().min(0.1);
    let me = player.single().map(|t| t.translation).ok();
    // Терминал смерти или создания мира: пластинка не слышна. В Esc-меню она играет дальше (песни меню тогда нет).
    let level = if crate::death_system::hushed() || crate::music::in_menu(*screen, prev.as_deref()) { 0.0 } else { 1.0 };
    *fade += (level - *fade).clamp(-dt / FADE, dt / FADE);
    let mut heard = false;
    let mut loud = 0.0f32;
    for (e, s, sink) in &mut playing {
        let Ok((t, tf)) = tables.get(s.0) else {
            commands.entity(e).despawn();
            continue;
        };
        if t.sound != Some(e) {
            commands.entity(e).despawn();
            continue;
        }
        let d = me.map_or(RANGE, |m| m.distance(tf.translation));
        let k = (1.0 - (d - NEAR) / (RANGE - NEAR)).clamp(0.0, 1.0);
        if k > 0.0 && level > 0.0 {
            heard = true;
        }
        if let Some(mut sink) = sink {
            loud = loud.max(k * level);
            let v = VOLUME * k * k * *fade * settings.music_volume();
            if (sink.volume().to_linear() - v).abs() > 0.002 {
                sink.set_volume(Volume::Linear(v));
            }
        }
    }
    // Доиграла (PlaybackMode::Despawn убрал звук) — проигрыватель останавливается.
    for (mut t, _) in &mut tables {
        if let Some(s) = t.sound
            && playing.get(s).is_err()
        {
            t.sound = None;
        }
    }
    if on.on != heard {
        on.on = heard;
    }
    // Заглушение нарастает и спадает за секунду с лишним, без рывка. Выключенная музыка ничего не глушит.
    let want = if settings.music_volume() > 0.0 { (loud * 1.6).min(1.0) } else { 0.0 };
    if on.duck != want {
        on.duck += (want - on.duck).clamp(-dt / FADE, dt / FADE);
    }
}

/// Угол тонарма, при котором игла на расстоянии `r` от середины диска.
fn angle_for(r: f32) -> f32 {
    // Перебор: игла = ось + длина·(−sin a, 0, −cos a). Только от «смотрит назад» (a = 0) до
    // «смотрит в середину диска»: с другой стороны те же расстояния, но тонарм лёг бы поперёк.
    let to_c = PLATTER - PIVOT;
    let max = (-to_c.x).atan2(-to_c.z);
    let mut best = (f32::MAX, 0.0);
    for i in 0..=720 {
        let a = i as f32 / 720.0 * max;
        let tip = PIVOT + ARM_L * Vec3::new(-a.sin(), 0.0, -a.cos());
        let err = ((tip - PLATTER).xz().length() - r).abs();
        if err < best.0 {
            best = (err, a);
        }
    }
    best.1
}

/// Тонарм на подставке, справа от диска.
fn rest_angle() -> f32 {
    angle_for(GROOVE.0) - 0.42
}

#[allow(clippy::type_complexity)]
fn animate(
    time: Res<Time>,
    assets: Res<RecordAssets>,
    mut tables: Query<(&mut Turntable, &Children)>,
    sinks: Query<&AudioSink>,
    mut parts: Query<(&Part, &mut Transform, &mut Visibility, &mut Mesh3d)>,
) {
    let dt = time.delta_secs().min(0.1);
    let (outer, inner) = (angle_for(GROOVE.0), angle_for(GROOVE.1));
    for (mut t, children) in &mut tables {
        let on = t.playing();
        // Диск разгоняется и останавливается за секунду с небольшим.
        let want = if on { SPIN } else { 0.0 };
        t.speed += (want - t.speed).clamp(-SPIN * dt, SPIN * dt);
        t.turn = (t.turn - t.speed * dt).rem_euclid(TAU);
        // Игла: по позиции трека от края к середине; без пластинки — на подставку.
        let target = match t.sound.and_then(|s| sinks.get(s).ok()) {
            Some(sink) => outer + (inner - outer) * (sink.position().as_secs_f32() / SIDE_SECS).min(1.0),
            None if on => outer,
            None => rest_angle(),
        };
        let step = 1.2 * dt;
        t.arm += (target - t.arm).clamp(-step, step);
        let lift = if on && (t.arm - target).abs() < 0.01 { 0.0 } else { 0.06 };
        for c in children.iter() {
            let Ok((part, mut tf, mut vis, mut mesh)) = parts.get_mut(c) else {
                continue;
            };
            match part {
                Part::Platter => tf.rotation = Quat::from_rotation_y(t.turn),
                Part::Disc => {
                    let show = if t.disc.is_some() { Visibility::Inherited } else { Visibility::Hidden };
                    if *vis != show {
                        *vis = show;
                    }
                    if let Some(n) = t.disc
                        && let Some(h) = assets.discs.get(n as usize)
                        && mesh.0 != *h
                    {
                        mesh.0 = h.clone();
                    }
                    tf.rotation = Quat::from_rotation_y(t.turn);
                }
                Part::Arm => tf.rotation = Quat::from_rotation_y(t.arm) * Quat::from_rotation_x(lift),
            }
        }
    }
}

/// Положить пластинку в сундук постройки с шансом: свободная клетка, номер по зерну.
pub fn maybe_add(slots: &mut [Option<Stack>; crate::inventory::CHEST_SLOTS], seed: u64) {
    let mut d = crate::structures::geo::Dice::new(seed ^ 0x5EC0_4D15);
    if d.next() > 0.35 {
        return;
    }
    let n = ((d.next() * RECORDS.len() as f32) as usize).min(RECORDS.len() - 1) as u8;
    let free: Vec<usize> = (0..slots.len()).filter(|i| slots[*i].is_none()).collect();
    if free.is_empty() {
        return;
    }
    let i = free[((d.next() * free.len() as f32) as usize).min(free.len() - 1)];
    slots[i] = Some(Stack::new(Item::Record(n), 1));
}

// ---------- Модели ----------

const WOOD: Rgb = [0.46, 0.27, 0.15];
const WOOD_DARK: Rgb = [0.28, 0.16, 0.09];
const WOOD_LIGHT: Rgb = [0.66, 0.44, 0.26];
const GOLD: Rgb = [0.96, 0.74, 0.28];
const GOLD_DARK: Rgb = [0.66, 0.44, 0.12];
const IRON: Rgb = [0.55, 0.56, 0.60];
const CHROME: Rgb = [0.80, 0.81, 0.85];

fn lit(c: Rgb) -> impl Fn(Vec3, Vec3) -> Rgb {
    move |_, n| shade(c, 0.9 + 0.12 * n.y.max(0.0) - 0.16 * (-n.y).max(0.0))
}

/// Ящик на точёных ножках, крышка, ручка завода сбоку и золотая труба сзади.
pub fn body() -> Mesh {
    let mut g = Geo::default();
    let (hx, hz) = (0.33, 0.30);
    let (y0, y1) = (0.30, TOP);
    // Ножки.
    for (x, z) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        let p = Vec3::new(x * (hx - 0.05), 0.0, z * (hz - 0.05));
        g.lathe(p, &[(0.028, 0.0), (0.034, 0.02), (0.024, 0.06), (0.020, 0.16), (0.030, 0.22), (0.026, 0.27), (0.040, y0 + 0.01)], 10, |k| {
            if k == 4 { WOOD_LIGHT } else { WOOD_DARK }
        });
    }
    // Корпус: ящик со скруглёнными рёбрами, тёмный цоколь и светлый поясок под крышкой.
    let mid = (y0 + y1) / 2.0;
    g.rbox_ex(Vec3::new(0.0, mid, 0.0), Vec3::new(hx, (y1 - y0) / 2.0, hz), 0.03, lit(WOOD), 0.0, None);
    g.rbox_ex(Vec3::new(0.0, y0 + 0.02, 0.0), Vec3::new(hx + 0.015, 0.025, hz + 0.015), 0.018, lit(WOOD_DARK), 0.0, None);
    g.rbox_ex(Vec3::new(0.0, y1 - 0.015, 0.0), Vec3::new(hx + 0.012, 0.02, hz + 0.012), 0.015, lit(shade(WOOD_DARK, 1.15)), 0.0, None);
    // Филёнки на боках: рамка чуть темнее, середина чуть светлее.
    for (c, half) in [
        (Vec3::new(0.0, mid, hz + 0.004), Vec3::new(hx - 0.06, (y1 - y0) / 2.0 - 0.06, 0.008)),
        (Vec3::new(0.0, mid, -hz - 0.004), Vec3::new(hx - 0.06, (y1 - y0) / 2.0 - 0.06, 0.008)),
        (Vec3::new(hx + 0.004, mid, 0.0), Vec3::new(0.008, (y1 - y0) / 2.0 - 0.06, hz - 0.06)),
        (Vec3::new(-hx - 0.004, mid, 0.0), Vec3::new(0.008, (y1 - y0) / 2.0 - 0.06, hz - 0.06)),
    ] {
        g.rbox_ex(c, half, 0.008, lit(mix(WOOD, WOOD_LIGHT, 0.35)), 0.0, None);
    }
    // Золотая табличка спереди.
    g.rbox_ex(Vec3::new(0.0, mid + 0.02, hz + 0.016), Vec3::new(0.06, 0.022, 0.006), 0.005, lit(GOLD), 0.0, None);
    // Ручка завода справа: ось, кривошип, деревянная рукоятка.
    let crank = Vec3::new(hx + 0.01, mid, 0.06);
    g.tube(crank, crank + Vec3::X * 0.06, 0.012, 0.012, 8, GOLD_DARK, Some(GOLD));
    g.tube(crank + Vec3::X * 0.06, crank + Vec3::new(0.06, -0.09, 0.0), 0.009, 0.009, 8, GOLD, None);
    g.tube(crank + Vec3::new(0.06, -0.09, 0.0), crank + Vec3::new(0.12, -0.09, 0.0), 0.016, 0.014, 8, WOOD_DARK, Some(WOOD_LIGHT));
    // Подставка тонарма и упор, куда он ложится.
    g.lathe(PIVOT, &[(0.045, 0.0), (0.045, 0.012), (0.03, 0.02), (0.022, 0.05), (0.0, 0.05)], 14, |k| if k < 2 { GOLD_DARK } else { GOLD });
    let rest = PIVOT + ARM_L * 0.72 * Vec3::new(-rest_angle().sin(), 0.0, -rest_angle().cos());
    g.tube(rest, rest + Vec3::Y * 0.055, 0.008, 0.008, 8, IRON, None);
    g.blob(rest + Vec3::Y * 0.058, Vec3::new(0.016, 0.008, 0.016), [0.2, 0.2, 0.2], 0.0, 0);
    // Ось диска под ним (сам диск — отдельная деталь).
    g.lathe(PLATTER, &[(0.05, 0.0), (0.05, 0.008), (0.0, 0.008)], 14, |_| IRON);
    horn(&mut g);
    g.build()
}

/// Труба: изогнутое колено из задней части крышки вверх и раструб-цветок вперёд.
fn horn(g: &mut Geo) {
    // Колено: от крышки назад-вверх, потом вперёд.
    let base = Vec3::new(0.16, TOP, -0.2);
    let pts: Vec<Vec3> = (0..=10)
        .map(|i| {
            let t = i as f32 / 10.0;
            let a = t * PI * 0.75;
            base + Vec3::new(-0.10 * t, 0.44 * a.sin() + 0.14 * t, -0.08 * a.sin() + 0.06 * t * t)
        })
        .collect();
    g.lathe(base, &[(0.05, 0.0), (0.05, 0.015), (0.035, 0.03), (0.0, 0.03)], 12, |_| GOLD_DARK);
    for (i, w) in pts.windows(2).enumerate() {
        let r = 0.022 + 0.018 * i as f32 / 10.0;
        g.tube(w[0], w[1], r, r + 0.0018, 10, GOLD, None);
        if i > 0 {
            g.blob(w[0], Vec3::splat(r), GOLD, 0.0, 0);
        }
    }
    // Раструб: тело вращения, ось смотрит вперёд и чуть вверх, края лепестками.
    let mouth = *pts.last().unwrap_or(&base);
    let dir = (pts[10] - pts[9]).normalize_or(Vec3::Z).lerp(Vec3::new(0.0, 0.75, 1.0).normalize(), 0.7).normalize();
    let rot = Quat::from_rotation_arc(Vec3::Y, dir);
    let n = 16;
    let prof: Vec<(f32, f32)> = (0..=n)
        .map(|i| {
            let t = i as f32 / n as f32;
            (0.04 + 0.21 * t.powf(2.6), 0.34 * t)
        })
        .collect();
    g.at(Transform::from_translation(mouth).with_rotation(rot), |g| {
        // Снаружи золото, к краю светлее; внутри темнее (вторая оболочка чуть меньше).
        g.lathe(Vec3::ZERO, &prof, 24, |k| mix(GOLD_DARK, GOLD, k as f32 / n as f32));
        let inner: Vec<(f32, f32)> = prof.iter().rev().map(|(r, y)| (r * 0.94, *y + 0.004)).collect();
        g.lathe(Vec3::ZERO, &inner, 24, |k| shade(mix(GOLD, GOLD_DARK, k as f32 / n as f32), 0.7));
        // Ободок по краю раструба.
        let (re, ye) = prof[n];
        for s in 0..24 {
            let a0 = s as f32 / 24.0 * TAU;
            let a1 = (s + 1) as f32 / 24.0 * TAU;
            let p = |a: f32| Vec3::new(a.cos() * re, ye, a.sin() * re);
            g.tube(p(a0), p(a1), 0.009, 0.009, 6, shade(GOLD, 1.1), None);
        }
        // Рёбра-швы по раструбу (как у настоящих граммофонов).
        for s in 0..8 {
            let a = s as f32 / 8.0 * TAU + 0.2;
            let seam: Vec<Vec3> = prof.iter().step_by(4).map(|(r, y)| Vec3::new(a.cos() * r * 1.01, *y, a.sin() * r * 1.01)).collect();
            g.rope(&seam, 0.0045, GOLD_DARK);
        }
    });
}

/// Диск под пластинку: металл и зелёное сукно сверху, у края метки (видно вращение).
fn platter() -> Mesh {
    let mut g = Geo::default();
    let felt: Rgb = [0.14, 0.36, 0.22];
    g.lathe(Vec3::ZERO, &[(PLATTER_R - 0.01, 0.0), (PLATTER_R, 0.006), (PLATTER_R, PLATTER_H - 0.004), (PLATTER_R - 0.006, PLATTER_H), (0.0, PLATTER_H)], 40, |k| {
        if k >= 3 { felt } else { IRON }
    });
    for s in 0..16 {
        let a = s as f32 / 16.0 * TAU;
        let p = Vec3::new(a.cos() * PLATTER_R, PLATTER_H * 0.5, a.sin() * PLATTER_R);
        g.blob(p, Vec3::new(0.006, 0.006, 0.006), [0.85, 0.85, 0.88], 0.0, 0);
    }
    g.build()
}

/// Пластинка: чёрный винил с дорожками-кольцами, цветная наклейка с белой меткой, ось.
pub fn disc(label: [Rgb; 3], rim: Rgb) -> Mesh {
    let mut g = Geo::default();
    // Чистые цвета пластинки, без узора дерева/ткани шейдера построек.
    g.kind = Some(0);
    let h = DISC_H;
    // Кольца: дорожки чуть светлее, между песнями тёмные полосы. Цвет — от цвета пластинки.
    let mut prof: Vec<(f32, f32)> = vec![(DISC_R - 0.002, 0.0), (DISC_R, h * 0.5), (DISC_R - 0.002, h)];
    let rings = 12;
    for i in 0..=rings {
        let r = DISC_R - 0.006 - (DISC_R - LABEL_R - 0.004) * i as f32 / rings as f32;
        prof.push((r, h));
    }
    prof.push((LABEL_R, h + 0.0005));
    let dark = rim.iter().sum::<f32>() < 0.5;
    let groove = |k: f32| if dark { mix(rim, [0.20, 0.20, 0.22], k) } else { shade(rim, 0.7 + 0.45 * k) };
    g.lathe(Vec3::ZERO, &prof, 40, |k| {
        if k < 3 {
            rim
        } else if k % 5 == 0 {
            shade(rim, 0.55)
        } else if k % 2 == 0 {
            groove(0.6)
        } else {
            groove(0.25)
        }
    });
    // Наклейка: круг с плавным переходом трёх цветов от центра к краю, край чуть темнее.
    let steps = 8;
    let mut lab: Vec<(f32, f32)> = vec![(LABEL_R, 0.0), (LABEL_R - 0.002, 0.0015)];
    for i in 1..=steps {
        lab.push((LABEL_R - 0.002 - (LABEL_R - 0.002) * i as f32 / steps as f32, 0.0015));
    }
    g.lathe(Vec3::Y * (h + 0.0005), &lab, 32, |k| {
        if k == 0 {
            return shade(label[2], 0.8);
        }
        let t = 1.0 - (k as f32 - 1.0) / steps as f32;
        if t > 0.5 { mix(label[1], label[2], (t - 0.5) * 2.0) } else { mix(label[0], label[1], t * 2.0) }
    });
    // Золотая ось.
    g.lathe(Vec3::Y * h, &[(0.006, 0.0), (0.006, 0.018), (0.0, 0.022)], 10, |_| GOLD);
    g.build()
}

/// Тонарм: шарнир, изогнутая трубка вдоль −Z, головка с иглой. Начало — ось вращения.
fn arm() -> Mesh {
    let mut g = Geo::default();
    let y = 0.065;
    g.lathe(Vec3::ZERO, &[(0.026, 0.04), (0.026, 0.06), (0.018, 0.075), (0.0, 0.08)], 14, |_| GOLD);
    // Противовес сзади.
    g.tube(Vec3::new(0.0, y, 0.01), Vec3::new(0.0, y, 0.07), 0.022, 0.022, 12, IRON, Some(shade(IRON, 1.2)));
    // Трубка: чуть изогнута (S-образно), к игле опускается.
    let tip = Vec3::new(0.0, PLATTER_H + DISC_H + 0.012, -ARM_L);
    let pts: Vec<Vec3> = (0..=6)
        .map(|i| {
            let t = i as f32 / 6.0;
            Vec3::new(0.025 * (t * PI).sin(), y + (tip.y + 0.02 - y) * t * t, -ARM_L * 0.86 * t)
        })
        .collect();
    g.rope(&pts, 0.009, CHROME);
    // Головка и игла.
    let head = Vec3::new(0.0, tip.y + 0.014, -ARM_L + 0.01);
    g.tube(pts[6], head, 0.009, 0.009, 8, CHROME, None);
    g.at(Transform::from_translation(head).with_rotation(Quat::from_rotation_y(0.25)), |g| {
        g.rbox_ex(Vec3::ZERO, Vec3::new(0.016, 0.008, 0.026), 0.006, lit([0.15, 0.15, 0.16]), 0.0, None);
    });
    g.tube(head - Vec3::Y * 0.006 - Vec3::Z * 0.01, tip - Vec3::Y * 0.012, 0.003, 0.0012, 6, [0.85, 0.85, 0.9], None);
    g.build()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_arm_reaches_both_grooves() {
        for r in [GROOVE.0, GROOVE.1] {
            let a = angle_for(r);
            let tip = PIVOT + ARM_L * Vec3::new(-a.sin(), 0.0, -a.cos());
            assert!(((tip - PLATTER).xz().length() - r).abs() < 0.003, "игла не достаёт до {r}");
        }
        assert!(angle_for(GROOVE.1) > angle_for(GROOVE.0), "игла должна идти к середине");
    }

    #[test]
    fn record_meshes_have_no_nan() {
        for m in [body(), platter(), disc(label(5), rim(5)), disc(label(0), rim(0)), arm()] {
            let Some(bevy::mesh::VertexAttributeValues::Float32x3(p)) = m.attribute(Mesh::ATTRIBUTE_POSITION) else {
                panic!("нет вершин");
            };
            assert!(!p.is_empty() && p.iter().flatten().all(|v| v.is_finite()));
        }
    }

    #[test]
    fn record_ids_unique_and_tracks_exist() {
        let ids: std::collections::HashSet<_> = RECORDS.iter().map(|r| r.item_id).collect();
        assert_eq!(ids.len(), RECORDS.len());
        for n in 0..RECORDS.len() as u8 {
            let p = track(n).unwrap();
            assert!(crate::assets_dir().join(&p).is_file(), "нет файла {p}");
        }
    }

    /// Песня Update 6.2 читается декодером игры до конца (3:10), и пластинка попадается в сундуках.
    #[test]
    fn built_by_hand_plays_to_the_end() {
        use bevy::audio::Decodable;
        let n = RECORDS.iter().position(|r| r.id == "built_by_hand").expect("пластинка есть") as u8;
        let bytes = std::fs::read(crate::assets_dir().join(track(n).expect("файл есть"))).expect("файл читается");
        let samples = AudioSource { bytes: bytes.into() }.decoder().count();
        let secs = samples as f32 / (48_000.0 * 2.0);
        assert!((188.0..192.0).contains(&secs), "{secs} с");
        let found = (0..3000u64).any(|s| {
            let mut slots = [None; crate::inventory::CHEST_SLOTS];
            maybe_add(&mut slots, s);
            slots.iter().flatten().any(|s| s.item == Item::Record(n))
        });
        assert!(found, "ни в одном сундуке");
    }

    #[test]
    fn some_chests_get_records() {
        let n = (0..200u64)
            .filter(|s| {
                let mut slots = [None; crate::inventory::CHEST_SLOTS];
                maybe_add(&mut slots, *s);
                slots.iter().flatten().any(|s| matches!(s.item, Item::Record(_)))
            })
            .count();
        assert!((40..110).contains(&n), "пластинок {n} из 200");
    }
}
