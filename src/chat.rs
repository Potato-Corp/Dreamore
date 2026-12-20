//! Чат слева сверху с командами для бета-теста.
//! Enter открывает чат, / открывает сразу с косой чертой, Esc закрывает, стрелка вверх — прошлое сообщение.
//! После / показываются подсказки (`commands::hints`): Tab вставляет, ещё Tab — следующая, стрелки выбирают.
//! Пока чат открыт, игрок не ходит и не крутит камеру.

use crate::commands;
use crate::inventory::{Inventory, InventoryUi, set_open};
use crate::player::Player;
use crate::sky::{DAY_SECS, DayCycle};
use crate::splash::SplashRequests;
use crate::water::WATER_Y;
use crate::world::terrain;
use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::prelude::*;

const LINES: usize = 24;
/// Сколько подсказок видно сразу.
const HINTS: usize = 8;
/// Сколько секунд сообщение видно при закрытом чате (последние 2 секунды оно тает).
const SHOW_SECS: f32 = 10.0;
const FONT_SIZE: f32 = 17.0;
const MAX_INPUT: usize = 120;
/// Ниже чат не опускается: там хотбар.
const BOTTOM: f32 = 100.0;

#[derive(Resource, Default)]
pub struct ChatState {
    pub open: bool,
    input: String,
    /// (текст, когда добавлено, цвет: `None` — белый)
    history: Vec<(String, f32, Option<Color>)>,
    sent: Vec<String>,
    recall: usize,
    just_closed: bool,
    /// Подсказки, для какой строки они посчитаны и которая выбрана.
    hints: commands::Hints,
    hints_for: String,
    pick: usize,
    /// Tab уже вставил подсказку: следующий Tab берёт другую из того же списка.
    cycling: bool,
    /// Строка взята из прошлых сообщений: стрелки листают их, а не подсказки.
    recalled: bool,
    /// Строки, которые нужно выполнить как отправленные (из режима снимков).
    pub pending: Vec<String>,
    /// Команды, которые хост разрешил и прислал выполнить у себя (`net::ops`): (команда без `/`,
    /// кто ввёл, кому ответить — когда хост выполняет общее для мира за другого игрока).
    pub granted: Vec<(String, String, Option<u32>)>,
    /// Ответы для других игроков: (номер, строка). Отправляет `net::ops::flush`.
    pub outbox: Vec<(u32, String)>,
    /// Ники для подсказок: кто в мире сейчас (`net::ops::chat_players`).
    players: Vec<String>,
    /// Ctrl+Z: прежние варианты строки и какой правкой сделан последний.
    undo: Vec<String>,
    last_edit: Option<Edit>,
}

/// Вид правки строки: подряд набранные буквы откатываются одним Ctrl+Z (до пробела).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Edit {
    Type,
    Erase,
    Other,
}

/// Сколько шагов помнит Ctrl+Z.
const UNDO_STEPS: usize = 100;

impl ChatState {
    /// Ответ в чат из другого модуля.
    pub fn reply(&mut self, text: impl Into<String>, now: f32) {
        self.say(text, now);
    }

    /// Строка своим цветом (вход и выход игроков, смерти в сети).
    pub fn tinted(&mut self, text: impl Into<String>, now: f32, color: Color) {
        self.say(text, now);
        if let Some(last) = self.history.last_mut() {
            last.2 = Some(color);
        }
    }

    /// Кто в мире изменился — подсказки с никами заново (ушедших в них больше нет).
    pub fn set_players(&mut self, players: Vec<String>) {
        if self.players != players {
            self.players = players;
            self.hints_for.clear();
            self.hints_for.push('\0');
            self.refresh();
        }
    }

    /// Строка изменилась — подсказки заново.
    fn refresh(&mut self) {
        if self.hints_for != self.input {
            self.hints_for.clone_from(&self.input);
            self.hints = commands::hints(&self.input, &self.players);
            self.pick = 0;
            self.cycling = false;
        }
    }

    /// Tab: вставить выбранную подсказку, повторно — следующую.
    fn tab(&mut self, back: bool) {
        let n = self.hints.list.len();
        if n == 0 {
            return;
        }
        if self.cycling {
            self.pick = if back { (self.pick + n - 1) % n } else { (self.pick + 1) % n };
        }
        self.input.truncate(self.hints.from);
        let text = self.hints.list[self.pick].text.clone();
        self.input.push_str(&text);
        self.hints_for.clone_from(&self.input);
        self.cycling = true;
        self.recalled = false;
    }

    /// Запомнить строку перед правкой. Буквы подряд (и стирание подряд) — одна правка.
    fn before_edit(&mut self, kind: Edit, word_end: bool) {
        if (self.last_edit != Some(kind) || kind == Edit::Other || word_end) && self.undo.last() != Some(&self.input) {
            self.undo.push(self.input.clone());
            let extra = self.undo.len().saturating_sub(UNDO_STEPS);
            self.undo.drain(..extra);
        }
        self.last_edit = Some(kind);
    }

    /// Ctrl+V: текст из буфера одной строкой (переводы строк — пробелы).
    fn paste(&mut self, text: &str) {
        let flat: String = text.chars().map(|c| if c == '\n' || c == '\r' || c == '\t' { ' ' } else { c }).collect();
        let flat = flat.trim_end();
        if flat.is_empty() {
            return;
        }
        self.before_edit(Edit::Other, false);
        push_text(&mut self.input, flat);
        self.recalled = false;
    }

    /// Ctrl+Z: вернуть строку до последней правки.
    fn undo(&mut self) {
        if let Some(prev) = self.undo.pop() {
            self.input = prev;
            self.recalled = false;
        }
        self.last_edit = None;
    }

    fn say(&mut self, text: impl Into<String>, now: f32) {
        let text = text.into();
        // Проверки сети (`DREAMORE_NET_EXIT`): каждая строка чата — в журнал.
        static LOG: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if *LOG.get_or_init(|| crate::DEV && std::env::var_os("DREAMORE_NET_EXIT").is_some()) {
            info!("CHAT {text}");
        }
        self.history.push((text, now, None));
        let extra = self.history.len().saturating_sub(100);
        self.history.drain(..extra);
    }
}

/// Условие для систем игрока: работают, только когда чат закрыт.
pub fn chat_closed(chat: Res<ChatState>, ui: Res<InventoryUi>) -> bool {
    !chat.open && !ui.typing
}

#[derive(Component)]
struct ChatLine(usize);

#[derive(Component)]
struct ChatInput;

#[derive(Component)]
struct HintRow(usize);

#[derive(Component)]
struct HintBox;

pub struct ChatPlugin;

impl Plugin for ChatPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ChatState>()
            .add_message::<ChatCommand>()
            .add_systems(Startup, spawn_ui)
            .add_systems(Update, (typing, open_chat, draw, draw_hints).chain());
    }
}

/// Шрифт игры (с кириллицей).
pub fn load_font(fonts: &mut Assets<Font>) -> Handle<Font> {
    fonts.add(Font::from_bytes(crate::style::GAME_FONT.to_vec()))
}

fn spawn_ui(
    mut commands: Commands,
    mut fonts: ResMut<Assets<Font>>,
    time: Res<Time>,
    mut chat: ResMut<ChatState>,
) {
    let font = TextFont {
        font: load_font(&mut fonts).into(),
        font_size: FONT_SIZE.into(),
        ..default()
    };
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(10.0),
                top: Val::Px(10.0),
                bottom: Val::Px(BOTTOM),
                width: Val::Px(560.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(2.0),
                ..default()
            },
            GlobalZIndex(10),
        ))
        .with_children(|root| {
            // Сообщения сжимаются, а строка ввода и подсказки всегда на экране: старое уходит за верх.
            root.spawn(Node {
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::FlexEnd,
                row_gap: Val::Px(2.0),
                flex_shrink: 1.0,
                min_height: Val::Px(0.0),
                overflow: Overflow::clip(),
                ..default()
            })
            .with_children(|list| {
                for i in 0..LINES {
                    list.spawn((
                        ChatLine(i),
                        Text::new(""),
                        font.clone(),
                        TextColor(Color::WHITE),
                        Node {
                            padding: UiRect::axes(Val::Px(6.0), Val::Px(2.0)),
                            flex_shrink: 0.0,
                            display: Display::None,
                            ..default()
                        },
                        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.45)),
                        Visibility::Hidden,
                    ));
                }
            });
            root.spawn((
                ChatInput,
                Text::new(""),
                font.clone(),
                TextColor(Color::WHITE),
                Node {
                    padding: UiRect::axes(Val::Px(6.0), Val::Px(3.0)),
                    margin: UiRect::top(Val::Px(4.0)),
                    flex_shrink: 0.0,
                    ..default()
                },
                BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.65)),
                Visibility::Hidden,
            ));
            // Над деньгами: FPS, компас из символов и Pixel Potato (`shop::info_hud`).
            root.spawn((
                crate::shop::InfoHud,
                Text::new(""),
                TextFont { font: fonts.add(Font::from_bytes(include_bytes!("../assets/fonts/PixelifySans.ttf").to_vec())).into(), font_size: 13.0.into(), ..default() },
                TextColor(Color::srgba(0.80, 0.80, 0.80, 0.72)),
                Node { margin: UiRect::top(Val::Px(4.0)), padding: UiRect::horizontal(Val::Px(4.0)), flex_shrink: 0.0, align_self: AlignSelf::FlexStart, ..default() },
                Visibility::Hidden,
            ));
            // Деньги игрока (`shop::money_hud`) — всегда под чатом.
            root.spawn((
                crate::shop::MoneyHud,
                Text::new(""),
                TextFont { font_size: 22.0.into(), ..font.clone() },
                TextColor(Color::srgb(0.55, 1.0, 0.55)),
                TextShadow { offset: Vec2::splat(2.0), color: Color::srgba(0.0, 0.0, 0.0, 0.8) },
                Node { margin: UiRect::top(Val::Px(4.0)), padding: UiRect::horizontal(Val::Px(4.0)), flex_shrink: 0.0, align_self: AlignSelf::FlexStart, ..default() },
                Visibility::Hidden,
            ));
            root.spawn((
                HintBox,
                Node {
                    flex_direction: FlexDirection::Column,
                    align_self: AlignSelf::FlexStart,
                    flex_shrink: 0.0,
                    min_width: Val::Px(200.0),
                    padding: UiRect::all(Val::Px(4.0)),
                    display: Display::None,
                    ..default()
                },
                BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.8)),
            ))
            .with_children(|b| {
                // Последняя строка — как пишется команда.
                for i in 0..=HINTS {
                    b.spawn((HintRow(i), Text::new(""), font.clone(), TextColor(Color::WHITE), Node { padding: UiRect::horizontal(Val::Px(4.0)), ..default() }));
                }
            });
        });
    chat.say(
        "Enter — чат, / — команда, /help — список команд",
        time.elapsed_secs(),
    );
}

/// Читает все нажатия клавиш (даже при закрытом чате, чтобы старые не всплыли потом).
#[allow(clippy::too_many_arguments)]
fn typing(
    (mut keys_in, shifts, mut clip): (MessageReader<KeyboardInput>, Res<ButtonInput<KeyCode>>, Option<ResMut<bevy::clipboard::Clipboard>>),
    time: Res<Time>,
    mut chat: ResMut<ChatState>,
    mut cycle: ResMut<DayCycle>,
    mut splashes: ResMut<SplashRequests>,
    mut player: Query<(&mut Player, &mut Transform)>,
    mut inv: ResMut<Inventory>,
    mut inv_ui: ResMut<InventoryUi>,
    mut preview: ResMut<crate::hands::PosePreview>,
    mut hits: ResMut<crate::mining::AutoStrike>,
    mut forward: MessageWriter<ChatCommand>,
    (mut rules, mut slot): (ResMut<crate::rules::Rules>, ResMut<crate::save::Slot>),
    (net, mut say_net, mut ask_net): (Res<crate::net::Net>, MessageWriter<crate::net::SayChat>, MessageWriter<crate::net::ops::AskCommand>),
) {
    let mut fwd = Vec::new();
    let mut ask = Vec::new();
    let mut bag = Bag {
        inv: &mut inv,
        ui: &mut inv_ui,
        preview: &mut preview,
        hits: &mut hits.0,
        fwd: &mut fwd,
        cheats: rules.cheats || crate::shot::offscreen(),
        mode: None,
        online: net.active(),
        granted: false,
        ask: &mut ask,
    };
    let shift = shifts.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let ctrl = shifts.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    let events: Vec<KeyboardInput> = keys_in.read().cloned().collect();
    let now = time.elapsed_secs();
    // Команды других модулей уходят сообщением после разбора.
    let send = |fwd: &mut Vec<String>, forward: &mut MessageWriter<ChatCommand>| {
        for c in fwd.drain(..) {
            forward.write(ChatCommand(c));
        }
    };
    // Разрешённое хостом: без проверки читов и обратно в сеть не уходит.
    let granted = std::mem::take(&mut chat.granted);
    if !granted.is_empty() {
        let (cheats, me) = (bag.cheats, crate::net::my_nick());
        bag.cheats = true;
        bag.granted = true;
        for (cmd, by, back) in granted {
            if by != me && back.is_none() {
                let name = cmd.split_whitespace().next().unwrap_or_default().to_lowercase();
                chat.say(format!("{by} применил к тебе /{name}"), now);
            }
            for r in run_command(&cmd, &mut cycle, &mut splashes, &mut player, &mut chat, &mut bag) {
                match back {
                    Some(id) => chat.outbox.push((id, r)),
                    None => chat.say(r, now),
                }
            }
        }
        bag.cheats = cheats;
        bag.granted = false;
    }
    for text in std::mem::take(&mut chat.pending) {
        // «type строка» — напечатать, не отправляя (снимки подсказок); «tab» — нажать Tab.
        if let Some(t) = text.strip_prefix("type ") {
            chat.input = t.to_string();
            chat.refresh();
        } else if text == "tab" {
            chat.tab(false);
        } else if let Some(cmd) = text.strip_prefix('/') {
            for r in run_command(
                cmd,
                &mut cycle,
                &mut splashes,
                &mut player,
                &mut chat,
                &mut bag,
            ) {
                chat.say(r, now);
            }
        } else {
            chat.say(format!("Ты: {text}"), now);
        }
    }
    send(bag.fwd, &mut forward);
    for c in bag.ask.drain(..) {
        ask_net.write(crate::net::ops::AskCommand(c));
    }
    let opened = chat.open;
    for ev in events {
        if !opened {
            break;
        }
        if ev.state != ButtonState::Pressed {
            continue;
        }
        // Ctrl+V и Ctrl+Z — по месту клавиши, при любой раскладке. Прочие Ctrl+буква не печатают.
        if ctrl {
            match ev.key_code {
                KeyCode::KeyV => {
                    if let Some(Ok(text)) = clip.as_mut().and_then(|c| c.fetch_text().poll_result()) {
                        chat.paste(&text);
                    }
                }
                KeyCode::KeyZ => chat.undo(),
                _ => {}
            }
            if matches!(ev.logical_key, Key::Character(_) | Key::Space) {
                chat.refresh();
                continue;
            }
        }
        match &ev.logical_key {
            Key::Enter => {
                let text = chat.input.trim().to_string();
                chat.input.clear();
                chat.open = false;
                chat.just_closed = true;
                if text.is_empty() {
                    break;
                }
                chat.sent.push(text.clone());
                chat.recall = chat.sent.len();
                if let Some(cmd) = text.strip_prefix('/') {
                    let replies = run_command(
                        cmd,
                        &mut cycle,
                        &mut splashes,
                        &mut player,
                        &mut chat,
                        &mut bag,
                    );
                    for r in replies {
                        chat.say(r, now);
                    }
                    send(bag.fwd, &mut forward);
                    for c in bag.ask.drain(..) {
                        ask_net.write(crate::net::ops::AskCommand(c));
                    }
                } else if net.active() {
                    // В сети — всем; своё вернётся от хоста с ником, по общему порядку.
                    say_net.write(crate::net::SayChat(text));
                } else {
                    chat.say(format!("Ты: {text}"), now);
                }
                break;
            }
            Key::Escape => {
                chat.input.clear();
                chat.open = false;
                chat.just_closed = true;
                break;
            }
            Key::Backspace => {
                chat.before_edit(Edit::Erase, false);
                chat.input.pop();
                chat.recalled = false;
            }
            Key::Tab => {
                chat.before_edit(Edit::Other, false);
                chat.tab(shift);
            }
            Key::ArrowUp | Key::ArrowDown if !chat.recalled && !chat.hints.list.is_empty() => {
                let n = chat.hints.list.len();
                let d = if ev.logical_key == Key::ArrowUp { n - 1 } else { 1 };
                chat.pick = (chat.pick + d) % n;
                chat.cycling = false;
            }
            Key::ArrowUp => {
                chat.recalled = true;
                if chat.recall > 0 {
                    chat.recall -= 1;
                    chat.input = chat.sent[chat.recall].clone();
                }
            }
            Key::ArrowDown => {
                if chat.recall + 1 < chat.sent.len() {
                    chat.recall += 1;
                    chat.input = chat.sent[chat.recall].clone();
                } else {
                    chat.recall = chat.sent.len();
                    chat.input.clear();
                }
            }
            Key::Space => {
                chat.before_edit(Edit::Type, true);
                push_text(&mut chat.input, " ");
                chat.recalled = false;
            }
            Key::Character(s) => {
                chat.before_edit(Edit::Type, false);
                push_text(&mut chat.input, s);
                chat.recalled = false;
            }
            _ => {}
        }
        chat.refresh();
    }
    let mode = bag.mode.take();
    if let Some(m) = mode {
        set_mode(m, &mut rules, &mut slot, &mut player);
    }
}

/// Сменить режим: и в игре, и в описании мира (сохранится с ним).
fn set_mode(m: crate::rules::Mode, rules: &mut crate::rules::Rules, slot: &mut crate::save::Slot, player: &mut Query<(&mut Player, &mut Transform)>) {
    let ghost = rules.spectator();
    rules.mode = m;
    if let Some(meta) = slot.0.as_mut() {
        meta.rules.mode = m;
    }
    // Наблюдатель остановился внутри камня или под землёй: вынести наверх.
    if ghost
        && !rules.spectator()
        && let Ok((mut p, mut tf)) = player.single_mut()
    {
        use crate::camp::{layout, mine};
        let at = tf.translation;
        let top = terrain::surface_y(at.x, at.z);
        let stuck = at.y < top && !layout::in_shaft(at.x, at.z) && (!mine::inside(at) || mine::solid(at + Vec3::Y * 0.2) || mine::solid(at + Vec3::Y * 1.5));
        if stuck {
            tf.translation.y = top.max(WATER_Y) + 0.3;
            p.velocity = Vec3::ZERO;
        }
    }
}

fn push_text(input: &mut String, s: &str) {
    for c in s.chars().filter(|c| !c.is_control()) {
        if input.chars().count() < MAX_INPUT {
            input.push(c);
        }
    }
}

fn open_chat(
    keys: Res<ButtonInput<KeyCode>>,
    screen: Res<crate::menu::Screen>,
    death: Res<crate::death_system::DeathState>,
    ui: Res<InventoryUi>,
    mut chat: ResMut<ChatState>,
) {
    if ui.typing || death.input_blocked() || *screen != crate::menu::Screen::Playing && !crate::shot::active() {
        return;
    }
    if chat.just_closed {
        chat.just_closed = false;
        return;
    }
    if chat.open {
        return;
    }
    let slash = keys.just_pressed(KeyCode::Slash) || keys.just_pressed(KeyCode::NumpadDivide);
    // T — чат без слеша (просьба пользователя 2026-12-11).
    let t = keys.just_pressed(KeyCode::KeyT);
    if keys.just_pressed(KeyCode::Enter) || keys.just_pressed(KeyCode::NumpadEnter) || slash || t {
        chat.open = true;
        chat.input = if slash { "/".into() } else { String::new() };
        chat.recall = chat.sent.len();
        chat.recalled = false;
        chat.undo.clear();
        chat.last_edit = None;
        chat.refresh();
    }
}

#[allow(clippy::type_complexity)]
fn draw(
    time: Res<Time>,
    chat: Res<ChatState>,
    mut lines: Query<
        (
            &ChatLine,
            &mut Text,
            &mut TextColor,
            &mut BackgroundColor,
            &mut Visibility,
            &mut Node,
        ),
        Without<ChatInput>,
    >,
    mut input: Query<(&mut Text, &mut Visibility), With<ChatInput>>,
    screen: Res<crate::menu::Screen>,
) {
    let now = time.elapsed_secs();
    // В меню чата нет (кроме снимков, где команды идут через чат).
    let in_menu = *screen != crate::menu::Screen::Playing && !crate::shot::active();
    let start = chat.history.len().saturating_sub(LINES);
    let shown = &chat.history[start..];
    for (line, mut text, mut color, mut bg, mut vis, mut node) in &mut lines {
        let Some((msg, at, tint)) = shown.get(line.0).filter(|_| !in_menu) else {
            *vis = Visibility::Hidden;
            if node.display != Display::None {
                node.display = Display::None;
            }
            continue;
        };
        if node.display != Display::Flex {
            node.display = Display::Flex;
        }
        let age = now - at;
        let alpha = if chat.open {
            1.0
        } else {
            ((SHOW_SECS - age) / 2.0).clamp(0.0, 1.0)
        };
        *vis = if alpha > 0.0 {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if text.0 != *msg {
            text.0.clone_from(msg);
        }
        color.0 = tint.unwrap_or(Color::WHITE).with_alpha(alpha);
        bg.0 = Color::srgba(0.0, 0.0, 0.0, 0.45 * alpha);
    }
    if let Ok((mut text, mut vis)) = input.single_mut() {
        *vis = if chat.open {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        // Мигающий курсор.
        let cursor = if (now * 2.0) as i32 % 2 == 0 {
            "_"
        } else {
            " "
        };
        let s = format!("> {}{}", chat.input, cursor);
        if text.0 != s {
            text.0 = s;
        }
    }
}

/// Подсказки под строкой ввода и как пишется команда.
fn draw_hints(
    chat: Res<ChatState>,
    mut boxes: Query<&mut Node, (With<HintBox>, Without<HintRow>)>,
    mut rows: Query<(&HintRow, &mut Text, &mut TextColor, &mut Node), Without<HintBox>>,
) {
    let list = &chat.hints.list;
    let on = chat.open && chat.input.starts_with('/');
    let name = chat.input.trim_start_matches('/').split(' ').next().unwrap_or_default();
    let usage = match commands::find(name) {
        Some(c) if c.future => format!("/{} {} - {} (в будущем)", c.name, c.args, c.help),
        Some(c) => format!("/{} {} - {}", c.name, c.args, c.help),
        None => String::new(),
    };
    for mut n in &mut boxes {
        let want = if on && !(list.is_empty() && usage.is_empty()) { Display::Flex } else { Display::None };
        if n.display != want {
            n.display = want;
        }
    }
    if !on {
        return;
    }
    // Окно списка едет за выбранной строкой.
    let first = (chat.pick + 1).saturating_sub(HINTS);
    for (row, mut text, mut color, mut n) in &mut rows {
        let (s, c) = if row.0 == HINTS {
            (usage.clone(), Color::srgb(0.6, 0.62, 0.66))
        } else {
            let i = first + row.0;
            let c = if i == chat.pick { Color::srgb(1.0, 0.85, 0.25) } else { Color::srgb(0.82, 0.84, 0.88) };
            let s = match list.get(i) {
                Some(h) if h.note.is_empty() => h.text.clone(),
                Some(h) => format!("{} - {}", h.text, h.note),
                None => String::new(),
            };
            (s, c)
        };
        if text.0 != s {
            text.0 = s.to_string();
        }
        color.set_if_neq(TextColor(c));
        let want = if s.is_empty() { Display::None } else { Display::Flex };
        if n.display != want {
            n.display = want;
        }
    }
}

/// Команды для проверок: в подсказках их нет, список — /help debug.
const DEBUG_HELP: &[&str] = &[
    "Отладка:",
    "/speed <x> — скорость времени (1 — обычная, 60 — сутки за полминуты)",
    "/record [номер] — ближайший проигрыватель: поставить пластинку и играть, без номера — играть/стоп",
    "/dunes — в Дюны (Alt+1); /kevin demo|track|slow|gizmo|near — Кевин: восьмёрка (Alt+2), выследить (Alt+3), 0,25x (Alt+4), схема (Alt+5), проплыть рядом (Alt+6)",
    "/splash — всплеск рядом",
    "/sky clear|normal|cloudy|auto — погода, /sky comet — комета (ночью)",
    "/picview — картина в руке: осмотр (как I)",
    "/fish [id] [win] — сразу клюёт (win — сразу пойман), /fish find [предмет] [win] — находка, /fishes — живые рыбы рядом",
    "/drop — выбросить предмет из руки (как Q)",
    "/newworld [зерно] — создать новый мир прямо сейчас",
    "/slot <1-9> — выбрать клетку хотбара",
    "/vein — прокопать ход к ближайшей жиле руды (проверка)",
    "/arrow — стрелка к лифту в шахте вкл/выкл",
    "/pose <0-1> — заморозить взмах (r0.4 — справа налево, c0.4 — топор по дереву, i0.3 — осмотр), /pose off — обратно",
    "/inv — открыть или закрыть инвентарь",
    "/drag — тащить предмет поддельным курсором восьмёркой (проверка эффектов), ещё раз — стоп",
    "/hit [n] — n ударов тем, что в руке, без мыши (проверка добычи)",
    "/place workbench|furnace — поставить перед собой, /craft <id> — сделать рецепт",
    "/near palm|rock|bush|big — встать перед ближайшим объектом",
    "/pit x z [n] — выкопать яму (для снимков)",
    "/mine — в шахту к лифту, /mine up — наверх к вышке, /campkit — ещё раз стартовые вещи лагеря, /lift — поехать на лифте, /pixelfx — пиксельный фильтр вкл/выкл",
    "/anim [клип|t 0.4|speed 0.25] — превью ударов (P пауза, [ ] кадр, - = скорость, N клип)",
    "/rod charge 0.8|wait|bite, /fish <id> bar 0.5|reel 0.5|land 1.2 — застыть в фазе рыбалки (снимки)",
    "/hud hp|food|o2 <0-100>, /hud hit|heal|eat — проверка шкал здоровья, голода, кислорода; /hud effects — список эффектов (L); /effect nausea [сек] | clear — наложить или снять эффект",
    "/hurt <n|kill> [fall|starve|drown|cavein|hit] — урон; /death fall|drown|rock|hunger|entity — умереть (F9)",
    "/death at <cut|fade|pause|terminal|hold|flash|flashfade> [строка] [доля], /death speed <k>, /death beacon x y z, /death tp, /death clear",
    "/inspect sword|axe|hammer [клип] — осмотр (H) с этим предметом в руке",
    "/anvil name|rod|tool|close — открыть ближайшую наковальню (до этого /place anvil), /ring — соседний сундук в открытой ленте",
    "/anvil held <предмет> <лезвие 0-9> [рукоять 0-10] — кованый инструмент в руку",
    "/gallery workbench|furnace|chest — открыть окно станции с примером (снимки)",
    "/book fish|ore|recipes|craft|close|all — книги инвентаря (all — открыть всё)",
    "/pda open|all|reset|test|strange — КПК (all — открыть все записи, test — уведомление, strange — странное сообщение сейчас)",
    "/holo — включить ближайшую капсулу с голограммой",
    "/read 109 — открыть записку или знаки по номеру",
    "/tour — показать тур по кнопкам инвентаря заново",
    "/larbador open|all|reset|<номер> — таблица Ларбадора (all — открыть все клетки, номер — одну)",
    "/xp <N> — добавить опыта",
    "/bucket cloud — серное облако из ведра перед собой",
    "/farm field|grow|clear — грядки: поле всех стадий, созреть, убрать",
    "/shop place [x z [град]]|open|coins N|boost speed|luck|haste|clear|day N — торговый автомат",
    "/irradiator place [x z]|open|run|throw <id*n>|fill <id*n> <id*n> — Облучатель (place — поставить перед собой)",
    "/map open|close|all|new|zoom <k>|layer <0-3>|round|rotate|stats — карта (проверка)",
    "/event tree — уронить вдали одно-два дерева (обычно редко и краем глаза)",
    "/sector [up|open|reset|hatch] — технический сектор Velora: спуститься, подняться, открыть люк без таблицы, сбросить, встать к люку",
    "/critter snail|hamster [n] — мирные мобы рядом",
    "/bees [hive|drop] — полянка с пчёлами перед собой | улей на ближайшее дерево | уронить ближайший улей",
    "/event wind|noise — случайное событие сейчас: шум, порыв ветра и факелы гаснут (в шахте) | только жуткий шум; /event — когда следующее",
];

/// Инвентарь для команд /give и /inv.
struct Bag<'a> {
    inv: &'a mut Inventory,
    ui: &'a mut InventoryUi,
    preview: &'a mut crate::hands::PosePreview,
    hits: &'a mut u32,
    fwd: &'a mut Vec<String>,
    cheats: bool,
    /// Новый режим игры (/gamemode).
    mode: Option<crate::rules::Mode>,
    /// Идёт сетевая игра: команды с правами решает хост.
    online: bool,
    /// Команду прислал хост: права уже проверены.
    granted: bool,
    /// Команды для хоста (`net::ops::AskCommand`).
    ask: &'a mut Vec<String>,
}

/// Команда чата, которую разбирает другой модуль (рыбалка, стили). Ответ — через `ChatState::reply`.
#[derive(Message, Clone, Debug)]
pub struct ChatCommand(pub String);

/// Команды, которые обрабатывают другие модули.
const FORWARDED: &[&str] = &["tree", "anvil", "ring", "turn", "pitch", "pit", "place", "craft", "near", "fish", "fishes", "drop", "carry", "charge", "newworld", "pixel", "drag", "campkit", "mine", "pixelfx", "lift", "nuggets", "chest", "rod", "anim", "hud", "gallery", "inspect", "death", "hurt", "kill", "vein", "rockfall", "arrow", "book", "map", "uw", "stack", "torch", "hold", "fire", "off", "stackin", "stackout", "birds", "seabed", "pin", "outcrops", "build", "dunes", "kevin", "effect", "locate", "summon", "fx", "pda", "larbador", "irradiator", "shop", "xp", "farm", "bucket", "lookin", "sector", "tour", "record", "event", "critter", "bees", "lan", "join", "leave", "net", "picview", "sky", "holo", "read"];

fn parse(args: &[&str]) -> Option<Vec<f32>> {
    args.iter()
        .map(|a| a.replace(',', ".").parse().ok())
        .collect()
}

/// Выполняет команду (без косой черты) и возвращает строки ответа.
fn run_command(
    cmd: &str,
    cycle: &mut DayCycle,
    splashes: &mut SplashRequests,
    player: &mut Query<(&mut Player, &mut Transform)>,
    chat: &mut ChatState,
    bag: &mut Bag,
) -> Vec<String> {
    let parts: Vec<&str> = cmd.split_whitespace().collect();
    let Some((&name, args)) = parts.split_first() else {
        return vec!["Пустая команда. /help — список".into()];
    };
    let spec = commands::find(name);
    // Сборка для игроков (без `dev`): только команды из общего списка /help.
    if !crate::DEV && spec.is_none() {
        return vec![format!("Нет команды /{}. /help — список", name.to_lowercase())];
    }
    if spec.is_some_and(|c| c.future) {
        return vec![format!("/{} появится позже", name.to_lowercase())];
    }
    // Права операторов решает хост (без сети — свой мир), в сети и всё с правами: игрок только просит.
    let scope = commands::scope(name);
    if scope == commands::Scope::Admin || (bag.online && !bag.granted && scope != commands::Scope::Local) {
        bag.ask.push(cmd.to_string());
        return vec![];
    }
    if !bag.cheats && !spec.is_some_and(|c| c.free) {
        return vec!["В этом мире читы выключены".into()];
    }
    match name.to_lowercase().as_str() {
        "help" if crate::DEV && args == ["debug"] => DEBUG_HELP.iter().map(|s| s.to_string()).collect(),
        "help" => commands::COMMANDS
            .iter()
            .map(|c| {
                let soon = if c.future { " (в будущем)" } else { "" };
                let gap = if c.args.is_empty() { "" } else { " " };
                format!("/{}{gap}{} - {}{soon}", c.name, c.args, c.help)
            })
            .collect(),
        "gamemode" => match commands::gamemode(args) {
            Ok(m) => {
                bag.mode = Some(m);
                vec![format!("Режим: {}", m.name())]
            }
            Err(e) => vec![e],
        },
        "time" => match commands::time(args) {
            Ok(commands::TimeCmd::Set(t)) => {
                cycle.time = t;
                vec![format!("Время: {}", args[1].to_lowercase())]
            }
            Ok(commands::TimeCmd::Query) => {
                let part = if cycle.time < DAY_SECS { "день" } else { "ночь" };
                vec![format!("Сейчас {:.0} с ({part})", cycle.time)]
            }
            Err(e) => vec![e],
        },
        "tick" => match commands::tick(args) {
            Ok(commands::TickCmd::Run(s)) => {
                cycle.run = s;
                vec![format!("Промотка: {}", args[1])]
            }
            Ok(commands::TickCmd::Step(s)) => {
                cycle.step += s;
                vec![format!("Вперёд на {}", args[1])]
            }
            Ok(commands::TickCmd::Freeze) => {
                cycle.run = 0.0;
                cycle.frozen = true;
                vec!["Время остановлено".into()]
            }
            Ok(commands::TickCmd::Unfreeze) => {
                cycle.frozen = false;
                vec!["Время идёт".into()]
            }
            Err(e) => vec![e],
        },
        "speed" => match parse(args).as_deref() {
            Some([x]) if *x >= 0.0 && *x <= 1000.0 => {
                cycle.speed = *x;
                vec![format!("Скорость времени x{x}")]
            }
            _ => vec!["Пример: /speed 60 (0-1000)".into()],
        },
        "tp" => {
            let Ok((mut p, mut tf)) = player.single_mut() else {
                return vec!["Игрок не найден".into()];
            };
            // Без координат — координаты из последних сообщений чата (/locate, «встретимся на …»).
            let from_chat = if args.is_empty() || (args.len() == 1 && commands::target(args[0]).is_ok()) {
                match commands::coords_from_chat(chat.history.iter().map(|(t, ..)| t.as_str())) {
                    Some(c) => Some(c),
                    None => return vec!["В последних трёх сообщениях нет координат. Пример: /tp 10 20 -5".into()],
                }
            } else {
                None
            };
            let target = match from_chat.map(|c| Ok((c.x, Some(c.y), c.z))).unwrap_or_else(|| commands::tp(args, tf.translation)) {
                Ok((x, Some(y), z)) => Vec3::new(x, y, z),
                Ok((x, None, z)) => Vec3::new(x, terrain::surface_y(x, z).max(WATER_Y) + 0.5, z),
                Err(e) => return vec![e],
            };
            tf.translation = target;
            p.velocity = Vec3::ZERO;
            vec![format!(
                "Телепорт: {:.1} {:.1} {:.1}",
                target.x, target.y, target.z
            )]
        }
        "seed" => vec![format!(
            "Зерно мира: {}",
            crate::world::terrain::world_seed()
        )],
        "pos" => match player.single() {
            Ok((_, tf)) => {
                let t = tf.translation;
                vec![format!("Ты здесь: {:.1} {:.1} {:.1}", t.x, t.y, t.z)]
            }
            Err(_) => vec!["Игрок не найден".into()],
        },
        "splash" => match player.single() {
            Ok((_, tf)) => {
                let fwd = tf.rotation * Vec3::NEG_Z;
                let at = tf.translation + fwd * 4.0;
                splashes.0.push((Vec3::new(at.x, WATER_Y - 0.1, at.z), 1.0));
                vec!["Плюх!".into()]
            }
            Err(_) => vec!["Игрок не найден".into()],
        },
        "clear" => {
            chat.history.clear();
            vec![]
        }
        "give" => match commands::give(args) {
            Ok((item, n)) => {
                let left = bag.inv.add(item, n);
                if left == n { vec!["Инвентарь полон".into()] } else { vec![format!("Выдано: {} x{}", item.name(), n - left)] }
            }
            Err(e) => vec![e],
        },
        "hit" => {
            let n = args.first().and_then(|a| a.parse().ok()).unwrap_or(1u32);
            *bag.hits = n.min(100);
            vec![format!("Удары: {n}")]
        }
        "slot" => match args.first().and_then(|a| a.parse::<usize>().ok()) {
            Some(n @ 1..=9) => {
                bag.inv.selected = n - 1;
                vec![]
            }
            _ => vec!["Номер клетки 1-9".into()],
        },
        "pose" => match args.first().map(|a| {
            let mode = match a.chars().next() {
                Some('l') => 1,
                Some('r') => 2,
                Some('i') => 3,
                Some('c') => 4,
                _ => 0,
            };
            (
                mode,
                a.trim_start_matches(['i', 'l', 'r', 'c'])
                    .replace(',', ".")
                    .parse::<f32>(),
            )
        }) {
            Some((mode, Ok(f))) if (0.0..=1.0).contains(&f) => {
                bag.preview.0 = Some(f);
                bag.preview.1 = mode;
                vec![]
            }
            _ => {
                bag.preview.0 = None;
                vec!["Взмах снова обычный".into()]
            }
        },
        "inv" => {
            let open = !bag.ui.open;
            set_open(bag.ui, bag.inv, open);
            vec![]
        }
        other if FORWARDED.contains(&other) => {
            bag.fwd.push(cmd.to_string());
            vec![]
        }
        other => vec![format!("Нет команды /{other}. /help — список")],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(chat: &mut ChatState, s: &str) {
        for c in s.chars() {
            chat.before_edit(Edit::Type, c == ' ');
            push_text(&mut chat.input, &c.to_string());
        }
    }

    #[test]
    fn undo_takes_back_a_word_then_paste() {
        let mut chat = ChatState::default();
        typed(&mut chat, "/give wood");
        chat.paste(" 64\r\n");
        assert_eq!(chat.input, "/give wood 64");
        chat.undo();
        assert_eq!(chat.input, "/give wood");
        chat.undo();
        assert_eq!(chat.input, "/give");
        chat.undo();
        assert_eq!(chat.input, "");
        chat.undo();
        assert_eq!(chat.input, "");
    }

    #[test]
    fn paste_flattens_lines_and_respects_limit() {
        let mut chat = ChatState::default();
        chat.paste("a\nb\tc");
        assert_eq!(chat.input, "a b c");
        chat.paste(&"x".repeat(MAX_INPUT * 2));
        assert_eq!(chat.input.chars().count(), MAX_INPUT);
    }
}
