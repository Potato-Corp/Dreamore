//! КПК (PDA): заметки, лор и сообщения. Кнопка — последняя в ряду кнопок инвентаря (`books.rs`),
//! окно — бежевый корпус с чёрно-зелёным экраном (как у терминала смерти).
//!
//! Записи — данные `assets/config/pda.ron` (встроены в exe). Запись открывается по условию `When`:
//! сразу, найденный предмет, число видов минералов или рыб, рецепт Облучателя, записка с
//! затонувшего корабля, встреча с Кевином. Новая запись — уведомление над хотбаром в стиле
//! Subnautica и короткий сигнал (звук собирается в коде, файла нет, озвучки нет).
//! Другие модули шлют такие же уведомления через `Pda::notify`.
//!
//! Странные сообщения (`when: Strange`, Prerelease 3.4): редкие тревожные заметки ORION-9 / Velora без
//! объяснений. `strange` выбирает непоказанное случайно: не раньше `STRANGE_GAP` спокойной игры в мире
//! с прошлого (сохраняется строкой `pda w <сек>`) и `STRANGE_SESSION` в этом сеансе, потом раз в
//! минуту шанс `STRANGE_CHANCE`. Не в новом мире, не при смерти, паузе, в секторе и после финала.
//!
//! Сохранение: строки `pda u <id>` (запись открыта) и `pda r <id>` (прочитана). После загрузки всё,
//! что уже заслужено, открывается молча, без пачки уведомлений; стартовый набор нового мира —
//! молча и прочитанным (`absorb_kit`). Пока мир не готов (`save::world_ready`), записи не открываются.
//! Проверка: `/pda open|all|reset|test|strange`.

use crate::books::{Books, Discovered};
use crate::chat::ChatCommand;
use crate::icon_atlas::IconAtlas;
use crate::inventory::ui::PanelRoot;
use crate::inventory::{InventoryUi, Item};
use bevy::platform::collections::HashSet;
use bevy::prelude::*;
use bevy::ui::RelativeCursorPosition;
use serde::Deserialize;
use std::collections::VecDeque;
use std::sync::OnceLock;

// ---------- данные ----------

#[derive(Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Kind {
    #[default]
    Note,
    Lore,
    Message,
    /// Прочитанное в мире: терминалы, книги, плиты, голограммы.
    Record,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Note, Kind::Lore, Kind::Message, Kind::Record];

    fn tab(self) -> &'static str {
        match self {
            Kind::Note => "ЗАМЕТКИ",
            Kind::Lore => "ЛОР",
            Kind::Message => "СООБЩЕНИЯ",
            Kind::Record => "ЗАПИСИ",
        }
    }

    fn head(self) -> &'static str {
        match self {
            Kind::Note => "КПК · НОВАЯ ЗАМЕТКА",
            Kind::Lore => "КПК · НОВАЯ ЗАПИСЬ ЛОРА",
            Kind::Message => "КПК · НОВОЕ СООБЩЕНИЕ",
            Kind::Record => "КПК · СОХРАНЕНО В ЗАПИСИ",
        }
    }
}

/// Когда открывается запись.
#[derive(Deserialize, Clone, PartialEq, Debug)]
pub enum When {
    Start,
    Item(String),
    Minerals(usize),
    Fish(usize),
    Irradiator,
    Wreck(u8),
    Kevin,
    /// Побывал у стольких разных построек этого вида (`structures::sites::Kind::id`):
    /// первая постройка — вариант 1 сообщения, вторая — 2 и так далее.
    Structure(String, usize),
    /// Открыта клетка таблицы Ларбадора с этим номером (для 7–26 — реакцией в Облучателе).
    Cell(u8),
    /// Облучатель выдал шлак столько раз.
    Slag(u32),
    /// Совет или факт «когда тихо»: открывается по таймеру (`tips`) по порядку, сам по себе — нет.
    Tip,
    /// Редкое тревожное сообщение: открывает `strange` случайно, сам по себе — нет.
    Strange,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Entry {
    pub id: String,
    pub kind: Kind,
    #[serde(default)]
    pub from: String,
    pub title: String,
    pub when: When,
    #[serde(default)]
    text: String,
}

impl Entry {
    /// Текст записи; у записок с кораблей он берётся из самой записки.
    pub fn text(&self) -> &str {
        match (&self.when, self.text.is_empty()) {
            (When::Wreck(n), true) => crate::underwater::data::note_text(*n).unwrap_or_default(),
            _ => &self.text,
        }
    }
}

pub fn parse(src: &str) -> Result<Vec<Entry>, String> {
    ron::from_str(src).map_err(|e| e.to_string())
}

/// Все записи из `pda.ron` по порядку.
pub fn entries() -> &'static [Entry] {
    static ALL: OnceLock<Vec<Entry>> = OnceLock::new();
    ALL.get_or_init(|| {
        parse(include_str!("../assets/config/pda.ron")).unwrap_or_else(|e| {
            error!("pda.ron не читается: {e}");
            Vec::new()
        })
    })
}

/// Что известно о мире для условий записей.
pub struct Facts<'a> {
    pub seen: &'a Discovered,
    pub notes: &'a std::collections::HashSet<u8>,
    pub kevin: bool,
    /// Посещённые постройки: «вид id_места».
    pub visited: &'a HashSet<String>,
    /// Открытые клетки таблицы Ларбадора.
    pub cells: &'a HashSet<u8>,
    /// Сколько раз Облучатель выдал шлак.
    pub slag: u32,
}

pub fn met(when: &When, f: &Facts) -> bool {
    match when {
        When::Start => true,
        When::Item(id) => Item::from_id(id).is_some_and(|i| f.seen.0.contains(&i)),
        When::Minerals(n) => f.seen.minerals() >= *n,
        When::Fish(n) => f.seen.fish() >= *n,
        When::Irradiator => f.seen.irradiator(),
        When::Wreck(n) => f.notes.contains(n),
        When::Kevin => f.kevin,
        When::Structure(kind, n) => f.visited.iter().filter(|v| v.split_once(' ').is_some_and(|(k, _)| k == kind)).count() >= *n,
        When::Cell(n) => f.cells.contains(n),
        When::Slag(n) => f.slag >= *n,
        When::Tip | When::Strange => false,
    }
}

// ---------- состояние ----------

/// Уведомление над хотбаром.
#[derive(Clone, Debug, PartialEq)]
pub struct Toast {
    pub head: String,
    pub title: String,
}

#[derive(Resource, Default)]
pub struct Pda {
    /// Открытые записи (id).
    pub unlocked: HashSet<String>,
    /// Прочитанные записи (id).
    pub read: HashSet<String>,
    /// Записи не из `pda.ron`: свои и чужие голограммы (строки сохранения `x id текст`).
    own: Vec<Entry>,
    /// Постройки, у которых побывал игрок: «вид id_места» (сохраняются строками `v`).
    pub visited: HashSet<String>,
    /// Сколько раз Облучатель выдал шлак (строка сохранения `s N`).
    pub slag: u32,
    /// Секунды спокойной игры с прошлого странного сообщения (или с начала мира), строка `w N`.
    since_strange: f32,
    /// Секунды спокойной игры в этом сеансе (не сохраняется: после загрузки снова с нуля).
    session: f32,
    queue: VecDeque<Toast>,
    /// Следующая проверка условий открывает записи без уведомлений (старое сохранение).
    quiet: bool,
    /// Сохранение старше сообщений Облучателя: уже заработанные `Cell`/`Slag` открыть молча и прочитанными.
    old_irr: bool,
    tab: Kind,
    selected: Option<String>,
    /// Когда выбрана запись: текст печатается по буквам с этого момента.
    typed_from: f32,
}

impl Pda {
    /// Показать уведомление над хотбаром (с сигналом).
    pub fn notify(&mut self, head: impl Into<String>, title: impl Into<String>) {
        self.queue.push_back(Toast { head: head.into(), title: title.into() });
    }

    /// Прочитано в мире: сохранить во вкладке «Записи» (второй раз — ничего).
    pub fn keep_record(&mut self, id: &str, from: &str, text: &str) {
        if self.own.iter().any(|e| e.id == id) {
            return;
        }
        let e = own_entry(id, from, text);
        self.notify(e.kind.head(), e.title.clone());
        self.unlocked.insert(e.id.clone());
        self.own.push(e);
    }

    /// Запись по номеру: из `pda.ron` или своя.
    fn find(&self, id: &str) -> Option<&Entry> {
        entries().iter().chain(&self.own).find(|e| e.id == id)
    }

    #[cfg(test)]
    pub fn queued(&self) -> usize {
        self.queue.len()
    }

    pub fn unread(&self) -> usize {
        self.unlocked.iter().filter(|id| !self.read.contains(*id)).count()
    }

    /// Стартовый набор нового мира: записи «предмет побывал в инвентаре» про эти вещи открыть
    /// молча и сразу прочитанными — игрок их не добывал.
    pub fn absorb_kit(&mut self, items: &[Item]) {
        for e in entries() {
            if let When::Item(id) = &e.when
                && Item::from_id(id).is_some_and(|i| items.contains(&i))
            {
                self.unlocked.insert(e.id.clone());
                self.read.insert(e.id.clone());
            }
        }
    }

    /// Открыть записи, условия которых выполнены; новые попадают в очередь уведомлений.
    pub fn check(&mut self, f: &Facts) {
        let quiet = std::mem::take(&mut self.quiet);
        let old_irr = std::mem::take(&mut self.old_irr);
        let mut start_toast = false;
        for e in entries() {
            if self.unlocked.contains(&e.id) || !met(&e.when, f) {
                continue;
            }
            self.unlocked.insert(e.id.clone());
            if old_irr && matches!(e.when, When::Cell(_) | When::Slag(_)) {
                self.read.insert(e.id.clone());
                continue;
            }
            // На старте уведомление только у первой записи («Сеанс запущен»), остальные — молча в КПК.
            let quiet_start = e.when == When::Start && std::mem::replace(&mut start_toast, true);
            if !quiet && !quiet_start {
                self.notify(e.kind.head(), e.title.clone());
            }
        }
    }

    /// Пора ли бросать кубик на странное сообщение.
    fn strange_due(&self, minerals: usize) -> bool {
        self.since_strange >= STRANGE_GAP && self.session >= STRANGE_SESSION && minerals >= STRANGE_MINERALS && self.queue.is_empty()
    }

    /// Странное сообщение по случайному `r` (0..1) из ещё не показанных; `any` — и из показанных (отладка).
    fn strange_pick(&self, r: f32, any: bool) -> Option<&'static Entry> {
        let pool: Vec<&Entry> = entries().iter().filter(|e| e.when == When::Strange && (any || !self.unlocked.contains(&e.id))).collect();
        let i = ((r.clamp(0.0, 0.999_999) * pool.len() as f32) as usize).min(pool.len().saturating_sub(1));
        pool.get(i).copied()
    }

    /// Показать странное сообщение и начать отсчёт заново.
    fn show_strange(&mut self, e: &Entry) {
        self.unlocked.insert(e.id.clone());
        self.read.remove(&e.id);
        self.since_strange = 0.0;
        self.notify(e.kind.head(), e.title.clone());
    }

    /// Шаг таймера: `dt` секунд спокойной игры; `roll` — бросок раз в `STRANGE_ROLL` секунд
    /// (`Some(кубик, выбор)`), иначе `None`. Вернёт id показанного сообщения.
    fn strange_tick(&mut self, dt: f32, minerals: usize, roll: Option<(f32, f32)>) -> Option<String> {
        self.since_strange += dt;
        self.session += dt;
        let (dice, pick) = roll?;
        if !self.strange_due(minerals) || dice >= STRANGE_CHANCE {
            return None;
        }
        let e = self.strange_pick(pick, false)?;
        self.show_strange(e);
        Some(e.id.clone())
    }

    fn visible(&self, kind: Kind) -> Vec<&Entry> {
        entries().iter().chain(&self.own).filter(|e| e.kind == kind && self.unlocked.contains(&e.id)).collect()
    }

    /// При открытии окна: вкладка с непрочитанным, иначе прежняя.
    fn on_open(&mut self, now: f32) {
        if let Some(kind) = entries().iter().chain(&self.own).find(|e| self.unlocked.contains(&e.id) && !self.read.contains(&e.id)).map(|e| e.kind) {
            self.tab = kind;
        }
        let list = self.visible(self.tab);
        let keep = self.selected.as_ref().is_some_and(|s| list.iter().any(|e| &e.id == s));
        let first = list.iter().find(|e| !self.read.contains(&e.id)).or(list.first()).map(|e| e.id.clone());
        if !keep {
            self.selected = first;
        }
        self.restart(now);
    }

    /// Начать показ выбранного сообщения: новое печатается по буквам, прочитанное — сразу целиком.
    fn restart(&mut self, now: f32) {
        let read = self.selected.as_ref().is_some_and(|id| self.read.contains(id));
        self.typed_from = if read { now - 1.0e5 } else { now };
    }
}

/// Запись о голограмме: заголовок — её первая строка.
fn own_entry(id: &str, from: &str, text: &str) -> Entry {
    let first = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("...");
    let mut title: String = first.chars().take(26).collect();
    if first.chars().count() > 26 {
        title.push('…');
    }
    Entry { id: id.into(), kind: Kind::Record, from: from.into(), title, when: When::Tip, text: text.into() }
}

pub fn save_lines(world: &World) -> Vec<String> {
    let p = world.resource::<Pda>();
    let mut out: Vec<String> = p
        .unlocked
        .iter()
        .map(|id| format!("u {id}"))
        .chain(p.read.iter().map(|id| format!("r {id}")))
        .chain(p.visited.iter().map(|v| format!("v {v}")))
        .chain(p.own.iter().map(|e| format!("x {} {}", e.id, crate::structures::holo::escape(&e.text))))
        .chain([format!("s {}", p.slag), format!("w {}", p.since_strange as u32)])
        .collect();
    out.sort();
    out
}

pub fn load(world: &mut World, lines: &[String]) {
    // Первая проверка после загрузки всегда молчит: что заслужено до сохранения (или стало
    // записью в новой версии игры), открывается без пачки уведомлений при входе в мир.
    let mut p = Pda { quiet: true, old_irr: !lines.iter().any(|l| l.starts_with("s ")), ..default() };
    for l in lines {
        match l.trim().split_once(' ') {
            Some(("u", id)) => drop(p.unlocked.insert(id.to_string())),
            Some(("r", id)) => drop(p.read.insert(id.to_string())),
            Some(("x", v)) => {
                if let Some((id, text)) = v.split_once(' ') {
                    p.own.push(own_entry(id, "Голограмма", &crate::structures::holo::unescape(text)));
                }
            }
            Some(("v", v)) => drop(p.visited.insert(v.to_string())),
            Some(("s", n)) => p.slag = n.parse().unwrap_or(0),
            Some(("w", n)) => p.since_strange = n.parse().unwrap_or(0.0),
            _ => {}
        }
    }
    *world.resource_mut::<Pda>() = p;
}

/// Новый мир: всё с нуля, приветствие придёт уведомлением.
pub fn reset(world: &mut World) {
    *world.resource_mut::<Pda>() = Pda::default();
}

// ---------- звук ----------

/// Короткий двухтоновый сигнал КПК, 44,1 кГц, моно.
#[derive(Asset, TypePath, Clone, Default)]
struct Beep;

const RATE: u32 = 44_100;
const BEEP_NOTES: [(f32, f32); 2] = [(1046.5, 0.07), (1568.0, 0.11)];

struct BeepSource(u32);

impl Iterator for BeepSource {
    type Item = bevy::audio::Sample;
    fn next(&mut self) -> Option<Self::Item> {
        let mut t = self.0 as f32 / RATE as f32;
        self.0 += 1;
        for (freq, len) in BEEP_NOTES {
            if t < len {
                // Мягкие края, чтобы не щёлкало; чуть третьей гармоники — «электронный» звук.
                let env = (t / 0.004).min(1.0) * ((len - t) / 0.03).clamp(0.0, 1.0);
                let ph = std::f32::consts::TAU * freq * t;
                return Some((ph.sin() + 0.25 * (3.0 * ph).sin()) * env * 0.35);
            }
            t -= len;
        }
        None
    }
}

impl bevy::audio::Source for BeepSource {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> bevy::audio::ChannelCount {
        bevy::audio::ChannelCount::MIN
    }
    fn sample_rate(&self) -> bevy::audio::SampleRate {
        bevy::audio::SampleRate::new(RATE).unwrap_or(bevy::audio::SampleRate::MIN)
    }
    fn total_duration(&self) -> Option<std::time::Duration> {
        Some(std::time::Duration::from_secs_f32(BEEP_NOTES.iter().map(|n| n.1).sum()))
    }
}

impl bevy::audio::Decodable for Beep {
    type Decoder = BeepSource;
    fn decoder(&self) -> BeepSource {
        BeepSource(0)
    }
}

#[derive(Resource)]
struct BeepSound(Handle<Beep>);

// ---------- интерфейс ----------

const GREEN: Color = Color::srgb(41.0 / 255.0, 204.0 / 255.0, 82.0 / 255.0);
const BRIGHT: Color = Color::srgb(0.2, 1.0, 0.4);
const DIM: Color = Color::srgb(0.10, 0.45, 0.20);
const BLACK: Color = Color::srgb(5.0 / 255.0, 8.0 / 255.0, 5.0 / 255.0);
const BEIGE: Color = Color::srgb_u8(0xd9, 0xcb, 0xa3);
const BEIGE_DARK: Color = Color::srgb_u8(0x8f, 0x7f, 0x5a);
const INK: Color = Color::srgb_u8(0x3b, 0x31, 0x22);

/// Сколько держится уведомление и сколько длятся появление и исчезновение, секунды.
const TOAST_IN: f32 = 0.25;
const TOAST_HOLD: f32 = 4.0;
const TOAST_OUT: f32 = 0.5;
/// Букв в секунду при печати текста записи.
const TYPE_SPEED: f32 = 90.0;

#[derive(Component)]
#[require(crate::ui_flicker::Terminal)]
struct PdaRoot;
#[derive(Component)]
#[require(crate::cursor::Clickable)]
struct PdaClose;
#[derive(Component)]
#[require(crate::cursor::Clickable)]
struct PdaTab(Kind);
#[derive(Component)]
struct PdaTabText(Kind);
#[derive(Component)]
struct PdaList;
#[derive(Component)]
#[require(crate::cursor::Clickable)]
struct PdaRow(String);
#[derive(Component)]
struct PdaFrom;
#[derive(Component)]
struct PdaTitle;
#[derive(Component)]
struct PdaBody;

/// Зелёная точка на кнопке КПК: есть непрочитанное (ставит `books.rs`).
#[derive(Component)]
pub struct UnreadDot;

#[derive(Component)]
struct ToastRoot;
#[derive(Component)]
struct ToastCard;
#[derive(Component)]
struct ToastIcon;
#[derive(Component)]
struct ToastHead;
#[derive(Component)]
struct ToastTitle;

/// Уведомление, которое сейчас на экране, и когда оно появилось.
#[derive(Resource, Default)]
struct Showing(Option<(Toast, f32)>);

pub struct PdaPlugin;

impl Plugin for PdaPlugin {
    fn build(&self, app: &mut App) {
        use bevy::audio::AddAudioSource;
        app.add_audio_source::<Beep>()
            .init_resource::<Pda>()
            .init_resource::<Showing>()
            .add_systems(Startup, |mut commands: Commands, mut beeps: ResMut<Assets<Beep>>| {
                commands.insert_resource(BeepSound(beeps.add(Beep)));
            })
            .add_systems(
                Update,
                (
                    commands_in,
                    visit.run_if(crate::menu::playing),
                    unlock.run_if(crate::menu::playing).run_if(crate::save::world_ready),
                    tips.run_if(crate::menu::playing),
                    strange.run_if(crate::menu::playing).run_if(crate::save::world_ready),
                    spawn_ui,
                    window_input,
                    draw_window,
                    scroll_list,
                    unread_dot,
                    toasts,
                )
                    .chain(),
            );
    }
}

/// Секунд тишины (нет новых записей и уведомлений) до следующего совета.
const TIP_QUIET: f32 = 240.0;

/// Когда долго тихо — следующий совет или факт от Бретта и Освальда (записи `when: Tip`).
fn tips(time: Res<Time>, mut pda: ResMut<Pda>, mut quiet: Local<(f32, usize)>) {
    let n = pda.unlocked.len();
    if n != quiet.1 || !pda.queue.is_empty() {
        *quiet = (0.0, n);
        return;
    }
    quiet.0 += time.delta_secs();
    if quiet.0 < TIP_QUIET {
        return;
    }
    quiet.0 = 0.0;
    if let Some(e) = entries().iter().find(|e| matches!(e.when, When::Tip) && !pda.unlocked.contains(&e.id)) {
        pda.unlocked.insert(e.id.clone());
        pda.notify(e.kind.head(), e.title.clone());
    }
}

/// Странные сообщения: минимум секунд спокойной игры в мире с прошлого (45 мин).
const STRANGE_GAP: f32 = 2700.0;
/// И минимум секунд в текущем сеансе: не сразу после входа в мир (10 мин).
const STRANGE_SESSION: f32 = 600.0;
/// Потом бросок раз в столько секунд с таким шансом: в среднем ещё ~20 мин.
const STRANGE_ROLL: f32 = 60.0;
const STRANGE_CHANCE: f32 = 0.05;
/// Мир уже не новый: найдено столько видов минералов.
const STRANGE_MINERALS: usize = 3;

/// Простой случайный поток (xorshift); зерно — системное время.
fn rand01(state: &mut u32) -> f32 {
    if *state == 0 {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos() ^ d.as_secs() as u32);
        *state = t | 1;
    }
    *state ^= *state << 13;
    *state ^= *state >> 17;
    *state ^= *state << 5;
    (*state >> 8) as f32 / (1u32 << 24) as f32
}

/// Редкое тревожное сообщение (`when: Strange`). Время не идёт в технической секции и после финала.
#[allow(clippy::too_many_arguments)]
fn strange(
    time: Res<Time>,
    mut pda: ResMut<Pda>,
    seen: Res<Discovered>,
    sector: Option<Res<crate::sector::SectorState>>,
    ending: Option<Res<crate::sector::ending::Ending>>,
    player: Query<&Transform, With<crate::player::Player>>,
    mut roll_in: Local<f32>,
    mut rng: Local<u32>,
) {
    let in_sector = player.single().is_ok_and(|p| crate::sector::inside(p.translation));
    if in_sector || sector.is_some_and(|s| s.ended) || ending.is_some_and(|e| e.t.is_some()) {
        return;
    }
    let dt = time.delta_secs();
    *roll_in -= dt;
    let roll = (*roll_in <= 0.0).then(|| {
        *roll_in = STRANGE_ROLL;
        (rand01(&mut rng), rand01(&mut rng))
    });
    if let Some(id) = pda.strange_tick(dt, seen.minerals(), roll) {
        info!("КПК: странное сообщение {id}");
    }
}

/// Игрок подошёл к постройке: запомнить (раз в полсекунды).
fn visit(time: Res<Time>, mut next: Local<f32>, player: Query<&Transform, With<crate::player::Player>>, mut pda: ResMut<Pda>) {
    if time.elapsed_secs() < *next {
        return;
    }
    *next = time.elapsed_secs() + 0.5;
    let Ok(p) = player.single() else { return };
    let at = p.translation.xz();
    // Биом тоже как «постройка»: Structure("amber_forest", 1) — первый заход в Янтарный Лес.
    if crate::world::terrain::biome_at(at.x, at.y) == crate::world::terrain::Biome::Amber && !pda.visited.contains("amber_forest 0") {
        pda.visited.insert("amber_forest 0".into());
    }
    for s in crate::structures::sites::all() {
        let (c, h) = s.kind.pad();
        let reach = h.length() + c.length() + 6.0 + if s.kind == crate::structures::sites::Kind::Bridge { s.span * 0.5 } else { 0.0 };
        if s.pos.distance(at) < reach {
            let key = format!("{} {}", s.kind.id(), s.id);
            if !pda.visited.contains(&key) {
                pda.visited.insert(key);
            }
        }
    }
}

fn unlock(
    mut pda: ResMut<Pda>,
    seen: Res<Discovered>,
    changes: Option<Res<crate::underwater::Changes>>,
    dunes: Option<Res<crate::dunes::DunesFlags>>,
    table: Option<Res<crate::larbador::Larbador>>,
) {
    let no_cells = HashSet::new();
    let empty = std::collections::HashSet::new();
    let visited = std::mem::take(&mut pda.visited);
    let facts = Facts {
        seen: &seen,
        notes: changes.as_ref().map_or(&empty, |c| &c.notes),
        kevin: dunes.is_some_and(|d| d.kevin_seen),
        visited: &visited,
        cells: table.as_ref().map_or(&no_cells, |t| &t.found),
        slag: pda.slag,
    };
    pda.check(&facts);
    pda.visited = visited;
}

fn commands_in(mut cmds: MessageReader<ChatCommand>, mut pda: ResMut<Pda>, mut books: ResMut<Books>, mut ui: ResMut<InventoryUi>, time: Res<Time>) {
    for ChatCommand(c) in cmds.read() {
        let Some(arg) = c.strip_prefix("pda") else {
            continue;
        };
        match arg.trim() {
            "all" => pda.unlocked.extend(entries().iter().map(|e| e.id.clone())),
            "reset" => *pda = Pda::default(),
            "test" => pda.notify(Kind::Message.head(), "Проверка связи"),
            // Сразу странное сообщение: сначала непоказанные, когда кончатся — любое заново.
            "strange" => {
                let mut seed = 0;
                let r = rand01(&mut seed);
                if let Some(e) = pda.strange_pick(r, false).or_else(|| pda.strange_pick(r, true)) {
                    pda.show_strange(e);
                }
            }
            _ => {
                books.page = None;
                books.table = false;
                books.pda = true;
                ui.open = true;
                pda.on_open(time.elapsed_secs());
            }
        }
    }
}

fn text(fonts: &crate::style::Fonts, s: &str, size: f32, color: Color) -> impl Bundle {
    (Text::new(s), fonts.text(size), TextColor(color))
}

fn spawn_ui(
    mut commands: Commands,
    root: Query<Entity, With<PanelRoot>>,
    done: Query<(), With<PdaRoot>>,
    fonts: Res<crate::style::Fonts>,
    atlas: Res<IconAtlas>,
) {
    let (Ok(root), true) = (root.single(), done.is_empty()) else {
        return;
    };
    commands.entity(root).with_children(|r| {
        r.spawn((
            PdaRoot,
            Node {
                width: Val::Px(1000.0),
                height: Val::Px(600.0),
                padding: UiRect::all(Val::Px(14.0)),
                border: UiRect::all(Val::Px(6.0)),
                flex_direction: FlexDirection::Column,
                display: Display::None,
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(BEIGE),
            BorderColor::all(BEIGE_DARK),
        ))
        .with_children(|b| {
            // Корпус: надпись, лампочка, «Назад».
            b.spawn(Node {
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                margin: UiRect::bottom(Val::Px(10.0)),
                ..default()
            })
            .with_children(|h| {
                h.spawn(Node { align_items: AlignItems::Center, column_gap: Val::Px(10.0), ..default() }).with_children(|l| {
                    l.spawn((Node { width: Val::Px(10.0), height: Val::Px(10.0), ..default() }, BackgroundColor(BRIGHT)));
                    l.spawn(text(&fonts, "VELORA  PDA-9", 18.0, INK));
                });
                h.spawn((
                    PdaClose,
                    crate::tour::Mark(crate::tour::PDA_CLOSE),
                    RelativeCursorPosition::default(),
                    Node {
                        padding: UiRect::axes(Val::Px(16.0), Val::Px(5.0)),
                        border: UiRect::all(Val::Px(2.0)),
                        ..default()
                    },
                    BackgroundColor(BEIGE_DARK),
                    BorderColor::all(INK),
                ))
                .with_children(|c| {
                    c.spawn(text(&fonts, "Назад", 16.0, Color::WHITE));
                });
            });
            // Экран.
            b.spawn((
                Node {
                    flex_grow: 1.0,
                    flex_direction: FlexDirection::Column,
                    padding: UiRect::all(Val::Px(12.0)),
                    border: UiRect::all(Val::Px(3.0)),
                    row_gap: Val::Px(10.0),
                    overflow: Overflow::clip(),
                    min_height: Val::Px(0.0),
                    ..default()
                },
                BackgroundColor(BLACK), crate::term_fx::CrtScreen::default(),
                BorderColor::all(Color::srgb_u8(0x3a, 0x35, 0x28)),
            ))
            .with_children(|s| {
                s.spawn((crate::tour::Mark(crate::tour::PDA_TABS), Node { column_gap: Val::Px(8.0), align_self: AlignSelf::FlexStart, ..default() })).with_children(|t| {
                    for k in Kind::ALL {
                        t.spawn((
                            PdaTab(k),
                            RelativeCursorPosition::default(),
                            Node {
                                padding: UiRect::axes(Val::Px(10.0), Val::Px(3.0)),
                                border: UiRect::all(Val::Px(1.0)),
                                ..default()
                            },
                            BorderColor::all(GREEN),
                            BackgroundColor(Color::NONE),
                        ))
                        .with_children(|c| {
                            c.spawn((PdaTabText(k), text(&fonts, k.tab(), 15.0, GREEN)));
                        });
                    }
                });
                s.spawn(Node { flex_grow: 1.0, column_gap: Val::Px(14.0), min_height: Val::Px(0.0), ..default() }).with_children(|row| {
                    row.spawn((
                        PdaList,
                        crate::tour::Mark(crate::tour::PDA_LIST),
                        Node {
                            width: Val::Px(290.0),
                            flex_shrink: 0.0,
                            flex_direction: FlexDirection::Column,
                            row_gap: Val::Px(2.0),
                            padding: UiRect::right(Val::Px(8.0)),
                            border: UiRect::right(Val::Px(1.0)),
                            // Записей больше, чем влезает (2026-12-04: 25 сообщений) — колесо мыши.
                            overflow: Overflow::scroll_y(),
                            min_height: Val::Px(0.0),
                            ..default()
                        },
                        ScrollPosition::default(),
                        BorderColor::all(DIM),
                    ));
                    row.spawn((crate::tour::Mark(crate::tour::PDA_TEXT), Node { flex_grow: 1.0, flex_direction: FlexDirection::Column, row_gap: Val::Px(6.0), ..default() })).with_children(|r| {
                        r.spawn((PdaFrom, text(&fonts, "", 14.0, DIM)));
                        r.spawn((PdaTitle, text(&fonts, "", 23.0, BRIGHT)));
                        r.spawn((PdaBody, text(&fonts, "", 18.0, GREEN)));
                    });
                });
            });
        });
    });

    // Уведомление над хотбаром.
    commands
        .spawn((
            ToastRoot,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                right: Val::Px(0.0),
                bottom: Val::Px(150.0),
                justify_content: JustifyContent::Center,
                ..default()
            },
            Visibility::Hidden,
            GlobalZIndex(5),
        ))
        .with_children(|r| {
            r.spawn((
                ToastCard,
                Node {
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(10.0),
                    padding: UiRect::new(Val::Px(6.0), Val::Px(16.0), Val::Px(6.0), Val::Px(6.0)),
                    border: UiRect::all(Val::Px(3.0)),
                    min_width: Val::Px(320.0),
                    ..default()
                },
                BackgroundColor(BLACK),
                BorderColor::all(BEIGE),
                UiTransform::default(),
            ))
            .with_children(|c| {
                c.spawn((ToastIcon, Node { width: Val::Px(48.0), height: Val::Px(48.0), ..default() }, ImageNode::new(atlas.by_id.get("pda").cloned().unwrap_or_default())));
                c.spawn(Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(2.0), ..default() }).with_children(|t| {
                    t.spawn((ToastHead, text(&fonts, "", 13.0, BRIGHT)));
                    t.spawn((ToastTitle, text(&fonts, "", 18.0, GREEN)));
                });
            });
        });
}

/// Мышь в окне КПК: вкладки, записи, «Назад».
#[allow(clippy::too_many_arguments)]
fn window_input(
    mouse: Res<ButtonInput<MouseButton>>,
    time: Res<Time>,
    mut books: ResMut<Books>,
    mut pda: ResMut<Pda>,
    tabs: Query<(&PdaTab, &RelativeCursorPosition)>,
    rows: Query<(&PdaRow, &RelativeCursorPosition)>,
    close: Query<&RelativeCursorPosition, With<PdaClose>>,
    mut was_open: Local<bool>,
) {
    let now = time.elapsed_secs();
    if books.pda && !*was_open {
        pda.on_open(now);
    }
    *was_open = books.pda;
    if !books.pda {
        return;
    }
    if let Some(id) = pda.selected.clone() {
        pda.read.insert(id);
    }
    if !mouse.just_pressed(MouseButton::Left) {
        return;
    }
    if close.iter().any(|c| c.cursor_over()) {
        books.pda = false;
        return;
    }
    if let Some((t, _)) = tabs.iter().find(|(_, c)| c.cursor_over())
        && pda.tab != t.0
    {
        pda.tab = t.0;
        pda.selected = pda.visible(t.0).first().map(|e| e.id.clone());
        pda.restart(now);
        return;
    }
    if let Some((r, _)) = rows.iter().find(|(_, c)| c.cursor_over())
        && pda.selected.as_ref() != Some(&r.0)
    {
        pda.selected = Some(r.0.clone());
        pda.restart(now);
    }
}

/// Колесо мыши листает список записей.
fn scroll_list(mut wheel: MessageReader<bevy::input::mouse::MouseWheel>, books: Res<Books>, mut list: Query<&mut ScrollPosition, With<PdaList>>) {
    let dy: f32 = wheel.read().map(|w| if w.unit == bevy::input::mouse::MouseScrollUnit::Line { w.y * 40.0 } else { w.y }).sum();
    if !books.pda || dy == 0.0 {
        return;
    }
    for mut sp in &mut list {
        sp.y = (sp.y - dy).max(0.0);
    }
}

/// Окно: видимость, вкладки, список, текст с печатью по буквам и мигающим курсором.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn draw_window(
    mut commands: Commands,
    time: Res<Time>,
    books: Res<Books>,
    ui: Res<InventoryUi>,
    pda: Res<Pda>,
    fonts: Res<crate::style::Fonts>,
    mut root: Query<&mut Node, With<PdaRoot>>,
    mut tabs: Query<(&PdaTab, &mut BackgroundColor)>,
    mut tab_text: Query<(&PdaTabText, &mut Text, &mut TextColor), (Without<PdaFrom>, Without<PdaTitle>, Without<PdaBody>)>,
    list: Query<Entity, With<PdaList>>,
    mut parts: Query<(&mut Text, Has<PdaFrom>, Has<PdaTitle>), (Or<(With<PdaFrom>, With<PdaTitle>, With<PdaBody>)>, Without<PdaTabText>)>,
    mut last: Local<Option<(Kind, Option<String>, usize, usize)>>,
) {
    if ui.closing() {
        return;
    }
    let on = books.pda && ui.open;
    for mut n in &mut root {
        let want = if on { Display::Flex } else { Display::None };
        if n.display != want {
            n.display = want;
        }
    }
    if !on {
        *last = None;
        return;
    }
    for (t, mut bg) in &mut tabs {
        bg.set_if_neq(BackgroundColor(if t.0 == pda.tab { GREEN } else { Color::NONE }));
    }
    for (t, mut txt, mut color) in &mut tab_text {
        let fresh = pda.visible(t.0).iter().filter(|e| !pda.read.contains(&e.id)).count();
        let want = if fresh > 0 { format!("{} *{fresh}", t.0.tab()) } else { t.0.tab().to_string() };
        if txt.0 != want {
            txt.0 = want;
        }
        color.set_if_neq(TextColor(if t.0 == pda.tab { BLACK } else { GREEN }));
    }

    let sig = (pda.tab, pda.selected.clone(), pda.unlocked.len(), pda.read.len());
    if last.as_ref() != Some(&sig)
        && let Ok(list) = list.single()
    {
        *last = Some(sig);
        commands.entity(list).despawn_children();
        let entries = pda.visible(pda.tab);
        commands.entity(list).with_children(|l| {
            if entries.is_empty() {
                l.spawn(text(&fonts, "> пусто", 15.0, DIM));
            }
            for e in entries {
                let sel = pda.selected.as_ref() == Some(&e.id);
                let mark = if pda.read.contains(&e.id) { "  " } else { "* " };
                l.spawn((
                    PdaRow(e.id.clone()),
                    RelativeCursorPosition::default(),
                    Node { padding: UiRect::axes(Val::Px(6.0), Val::Px(3.0)), ..default() },
                    BackgroundColor(if sel { GREEN.with_alpha(0.22) } else { Color::NONE }),
                ))
                .with_children(|r| {
                    r.spawn(text(&fonts, &format!("{mark}{}", e.title), 15.0, if sel { BRIGHT } else { GREEN }));
                });
            }
        });
    }

    let entry = pda.selected.as_ref().and_then(|id| pda.find(id));
    let now = time.elapsed_secs();
    let body = entry.map_or(String::new(), |e| {
        // Перевод до печати по буквам: иначе словарь не узнал бы обрезанный текст.
        let full = crate::lang::tr(e.text());
        let shown = ((now - pda.typed_from) * TYPE_SPEED).max(0.0) as usize;
        if shown < full.chars().count() {
            crate::sound::play_every(crate::sound::SfxId::PdaText, 0.075);
        }
        let mut s: String = full.chars().take(shown).collect();
        // Курсор мигает два раза в секунду.
        if ((now * 2.0) as u32).is_multiple_of(2) {
            s.push('█');
        }
        s
    });
    for (mut t, from, title) in &mut parts {
        let want = match (from, title, entry) {
            (true, _, Some(e)) if !e.from.is_empty() => format!("ОТ: {}", e.from),
            (true, _, _) => String::new(),
            (_, true, Some(e)) => e.title.clone(),
            (_, true, None) => String::new(),
            _ => body.clone(),
        };
        if t.0 != want {
            t.0 = want;
        }
    }
}

fn unread_dot(pda: Res<Pda>, mut dots: Query<&mut Visibility, With<UnreadDot>>) {
    let want = if pda.unread() > 0 { Visibility::Inherited } else { Visibility::Hidden };
    for mut v in &mut dots {
        v.set_if_neq(want);
    }
}

/// Уведомления по очереди: выезжают снизу, держатся, тают. В начале каждого — сигнал.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn toasts(
    mut commands: Commands,
    time: Res<Time>,
    screen: Res<crate::menu::Screen>,
    ui: Res<InventoryUi>,
    (beep, settings): (Option<Res<BeepSound>>, Res<crate::save::Settings>),
    mut pda: ResMut<Pda>,
    mut showing: ResMut<Showing>,
    mut root: Query<&mut Visibility, With<ToastRoot>>,
    mut card: Query<(&mut BackgroundColor, &mut BorderColor, &mut UiTransform), With<ToastCard>>,
    mut icon: Query<&mut ImageNode, With<ToastIcon>>,
    mut texts: Query<(&mut Text, &mut TextColor, Has<ToastHead>), Or<(With<ToastHead>, With<ToastTitle>)>>,
    mut playing_since: Local<Option<f32>>,
) {
    let now = time.elapsed_secs();
    let Ok(mut vis) = root.single_mut() else {
        return;
    };
    if *screen != crate::menu::Screen::Playing {
        *playing_since = None;
        vis.set_if_neq(Visibility::Hidden);
        return;
    }
    // После входа в мир — пауза, чтобы первое уведомление не потерялось при загрузке.
    let since = *playing_since.get_or_insert(now);
    if showing.0.as_ref().is_some_and(|(_, at)| now - at > TOAST_IN + TOAST_HOLD + TOAST_OUT) {
        showing.0 = None;
    }
    // Пока открыт инвентарь, новые не начинаются, а текущее не видно (оно легло бы на окна).
    if showing.0.is_none()
        && !ui.open
        && now - since > 1.5
        && !crate::death_system::hushed()
        && let Some(t) = pda.queue.pop_front()
    {
        // Громкость — ползунок «Звуки», как у остальных звуков.
        let volume = settings.sfx_volume();
        if let Some(b) = &beep
            && volume > 0.0
            && !crate::music::muted()
        {
            commands.spawn((AudioPlayer::<Beep>(b.0.clone()), PlaybackSettings::DESPAWN.with_volume(bevy::audio::Volume::Linear(volume))));
        }
        for (mut txt, _, head) in &mut texts {
            txt.0 = if head { t.head.clone() } else { t.title.clone() };
        }
        showing.0 = Some((t, now));
    }
    let (Some((_, at)), false) = (&showing.0, ui.open) else {
        vis.set_if_neq(Visibility::Hidden);
        return;
    };
    let age = now - at;
    let alpha = if age < TOAST_IN {
        age / TOAST_IN
    } else {
        (1.0 - (age - TOAST_IN - TOAST_HOLD) / TOAST_OUT).clamp(0.0, 1.0)
    };
    let rise = (1.0 - (age / TOAST_IN).min(1.0)).powi(2) * 30.0;
    vis.set_if_neq(Visibility::Inherited);
    for (mut bg, mut border, mut tf) in &mut card {
        bg.set_if_neq(BackgroundColor(BLACK.with_alpha(0.92 * alpha)));
        border.set_if_neq(BorderColor::all(BEIGE.with_alpha(alpha)));
        let want = UiTransform { translation: Val2::px(0.0, rise), ..default() };
        if *tf != want {
            *tf = want;
        }
    }
    for mut img in &mut icon {
        let want = Color::WHITE.with_alpha(alpha);
        if img.color != want {
            img.color = want;
        }
    }
    for (_, mut color, head) in &mut texts {
        color.set_if_neq(TextColor((if head { BRIGHT } else { GREEN }).with_alpha(alpha)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_parses_and_ids_are_unique() {
        let all = parse(include_str!("../assets/config/pda.ron")).expect("pda.ron");
        assert!(all.len() >= 10);
        let ids: HashSet<&str> = all.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids.len(), all.len(), "id записей повторяются");
        for e in &all {
            assert!(!e.text().is_empty(), "у {} нет текста", e.id);
            assert!(!e.id.contains(' '), "пробел в id {}", e.id);
            if let When::Item(i) = &e.when {
                assert!(Item::from_id(i).is_some(), "нет предмета {i}");
            }
        }
        // «Записи» в начале пустые: ещё ничего не прочитано.
        for k in Kind::ALL.into_iter().filter(|k| *k != Kind::Record) {
            assert!(all.iter().any(|e| e.kind == k && e.when == When::Start), "вкладка {k:?} пустая на старте");
        }
    }

    #[test]
    fn irradiator_messages_follow_cells_and_slag() {
        let seen = Discovered::default();
        let notes = std::collections::HashSet::new();
        let visited = HashSet::new();
        let cells = HashSet::from([7u8, 24]);
        let f = Facts { seen: &seen, notes: &notes, kevin: false, visited: &visited, cells: &cells, slag: 5 };
        let mut p = Pda::default();
        p.check(&f);
        for id in ["irr_7", "irr_24", "irr_slag_1", "irr_slag_5"] {
            assert!(p.unlocked.contains(id) && !p.read.contains(id), "{id}");
        }
        assert!(!p.unlocked.contains("irr_8") && !p.unlocked.contains("irr_slag_15"));
        // Старое сохранение (без строки `s`): заработанное открывается молча и прочитанным.
        let mut old = Pda { old_irr: true, ..default() };
        old.unlocked = p.unlocked.iter().filter(|id| !id.starts_with("irr_")).cloned().collect();
        let before = old.queued();
        old.check(&f);
        assert_eq!(old.queued(), before);
        assert!(old.read.contains("irr_7") && old.read.contains("irr_slag_5"));
    }

    #[test]
    fn unlocks_notify_once_and_quiet_load_is_silent() {
        let seen = Discovered::default();
        let notes = std::collections::HashSet::from([2u8]);
        let visited = HashSet::new();
        let f = Facts { seen: &seen, notes: &notes, kevin: false, visited: &visited, cells: &HashSet::new(), slag: 0 };
        let mut p = Pda::default();
        p.check(&f);
        assert!(p.unlocked.contains("welcome") && p.unlocked.contains("wreck_2"));
        assert!(!p.unlocked.contains("kevin") && !p.unlocked.contains("wreck_0"));
        let n = p.queue.len();
        let starts = entries().iter().filter(|e| e.when == When::Start).count();
        assert_eq!(n, p.unlocked.len() + 1 - starts, "на старте одно уведомление");
        assert_eq!(p.queue[0].title, "Сеанс запущен");
        p.check(&f);
        assert_eq!(p.queue.len(), n, "повторных уведомлений нет");

        let mut q = Pda { quiet: true, ..default() };
        q.check(&f);
        assert!(q.queue.is_empty() && !q.unlocked.is_empty());
    }

    #[test]
    fn strange_messages_are_rare_and_never_repeat() {
        let all: Vec<&Entry> = entries().iter().filter(|e| e.when == When::Strange).collect();
        assert!((6..=12).contains(&all.len()), "странных сообщений {}", all.len());
        assert!(all.iter().all(|e| e.id.starts_with("strange_") && e.kind == Kind::Message && !e.from.is_empty()));
        // Сами по себе не открываются.
        let seen = Discovered::default();
        let notes = std::collections::HashSet::new();
        let visited = HashSet::new();
        let f = Facts { seen: &seen, notes: &notes, kevin: false, visited: &visited, cells: &HashSet::new(), slag: 0 };
        let mut p = Pda::default();
        p.check(&f);
        assert!(!p.unlocked.iter().any(|id| id.starts_with("strange_")));
        p.queue.clear();

        // Кубик всегда «да»: всё решают только паузы.
        let yes = Some((0.0, 0.5));
        assert_eq!(p.strange_tick(STRANGE_GAP + STRANGE_SESSION, 0, yes), None, "новый мир (нет минералов)");
        let mut q = Pda::default();
        assert_eq!(q.strange_tick(STRANGE_SESSION, 5, yes), None, "мало времени с начала мира");
        // Загрузка мира, где с прошлого прошло много: в сеансе ещё рано.
        let mut q = Pda { since_strange: STRANGE_GAP * 2.0, ..default() };
        assert_eq!(q.strange_tick(60.0, 5, yes), None, "сразу после входа");
        assert!(q.strange_tick(STRANGE_SESSION, 5, None).is_none(), "без броска — ничего");
        assert!(q.strange_tick(1.0, 5, Some((STRANGE_CHANCE + 0.01, 0.5))).is_none(), "кубик «нет»");
        let first = q.strange_tick(1.0, 5, yes).expect("пора");
        assert_eq!(q.queued(), 1);
        assert_eq!(q.strange_tick(1.0, 5, yes), None, "уведомление ещё в очереди");
        q.queue.clear();
        assert_eq!(q.strange_tick(STRANGE_GAP - 10.0, 5, yes), None, "пауза между сообщениями");

        // Без повторов: все по разу, потом тишина; показанное переживает сохранение.
        let mut shown = vec![first];
        for i in 0..all.len() * 3 {
            q.queue.clear();
            if let Some(id) = q.strange_tick(STRANGE_GAP, 5, Some((0.0, i as f32 * 0.37 % 1.0))) {
                assert!(!shown.contains(&id), "повтор {id}");
                shown.push(id);
            }
        }
        assert_eq!(shown.len(), all.len());
        let mut lines = vec!["u strange_power".to_string(), "w 1234".to_string(), "s 0".to_string()];
        lines.sort();
        let mut w = World::new();
        w.init_resource::<Pda>();
        load(&mut w, &lines);
        let r = w.resource::<Pda>();
        assert!(r.unlocked.contains("strange_power") && r.since_strange == 1234.0 && r.session == 0.0);
        assert!(r.strange_pick(0.0, false).is_some_and(|e| e.id != "strange_power"));
        assert!(save_lines(&w).contains(&"w 1234".to_string()));
    }

    #[test]
    fn strange_rate_is_about_one_per_hour_or_less() {
        // Ожидание после паузы: бросок раз в минуту с шансом p — в среднем 1/p минут.
        let mean_wait = STRANGE_ROLL / STRANGE_CHANCE;
        let gap = STRANGE_GAP + mean_wait;
        assert!(gap >= 3600.0, "в среднем раз в {gap} с — слишком часто");
        const { assert!(STRANGE_SESSION >= 300.0) };
        let mut s = 7;
        let v: Vec<f32> = (0..1000).map(|_| rand01(&mut s)).collect();
        assert!(v.iter().all(|x| (0.0..1.0).contains(x)));
        let hits = v.iter().filter(|x| **x < STRANGE_CHANCE).count();
        assert!((20..90).contains(&hits), "кубик кривой: {hits}");
    }

    #[test]
    fn beep_is_short() {
        let n = BeepSource(0).count() as f32 / RATE as f32;
        assert!((0.1..0.3).contains(&n));
    }
}
