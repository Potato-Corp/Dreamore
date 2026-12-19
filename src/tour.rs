//! Тур для нового игрока (рисунки пользователя — `docs/refs/tour/`). Начинается через пару секунд
//! после входа в мир: салатовое свечение обводит часть интерфейса, от него линия ведёт к рамке
//! с текстом. Сначала HUD (полоски, деньги, карта), потом «открой инвентарь», окно инвентаря,
//! кнопки инвентаря (`books.rs`, невидимые метки `Mark`), потом «открой КПК» и части КПК внутри
//! (метки `Mark(PDA_*)` в `pda.rs`).
//!
//! Дальше — Esc, Enter или Пробел: тур забирает эти клавиши (`ButtonInput::reset`), чтобы не
//! открылись чат и пауза и игрок не прыгал. Под текстом шкала: заполняется за `READ_SECS`, пока
//! она не полная, шаг не листается (бездумно не пропустить, правки 2026-12-11).
//! Тур идёт только в выживании и хардкоре: в креативе ждёт, пока игрок не перейдёт в выживание.
//! Свечение — настоящее мягкое (`BoxShadow` с размытием) вокруг рамок и линии, без колец.
//! Пока шаг на что-то показывает, остальной экран затемнён, вокруг цели светлый круг: прозрачный
//! круглый узел с огромной тёмной границей (`DIM_W`, скругление 50 %), правки 2026-12-11b.
//! Шаги не перескакивают: открыл инвентарь на шагах HUD — тур просит закрыть его и не листается.
//!
//! Показывается один раз на всю игру, как предупреждение об эпилепсии: пройден — в папке
//! сохранений появляется файл `tour_seen`. В режиме снимков не показывается
//! (`DREAMORE_TOUR=1` — показать, `DREAMORE_TOUR_STEP=N` — начать с шага N). `/tour` — заново.

use crate::chat::ChatState;
use crate::inventory::InventoryUi;
use bevy::input::InputSystems;
use bevy::prelude::*;
use bevy::ui::UiGlobalTransform;

const SEEN_FILE: &str = "tour_seen";
/// За столько секунд заполняется шкала под текстом; раньше шаг не листается.
const READ_SECS: f32 = 1.0;
/// Через столько секунд игры в мире начинается тур.
const START_DELAY: f32 = 2.5;
const LIME: Color = Color::srgb(0.70, 1.0, 0.25);
/// Непрозрачная: линия к цели заходит под рамку и не должна просвечивать сквозь текст (правки 2026-12-12c).
const CARD_BG: Color = Color::srgb(0.02, 0.07, 0.03);
/// Столько секунд держать Esc, Enter или Пробел, чтобы пропустить тур целиком.
const SKIP_SECS: f32 = 1.2;

/// Метки частей КПК (`pda.rs`): вкладки, список записей, текст записи, «Назад».
pub const PDA_TABS: usize = 20;
pub const PDA_LIST: usize = 21;
pub const PDA_TEXT: usize = 22;
pub const PDA_CLOSE: usize = 23;
/// Кнопка КПК в ряду кнопок инвентаря (`books::BUTTONS`).
const PDA_BUTTON: usize = 5;

/// Что обводит шаг.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Target {
    Gauges,
    Money,
    Minimap,
    Inventory,
    /// Кнопка инвентаря номер N (`books::BUTTONS`).
    Button(usize),
    /// Часть открытого КПК (метка `PDA_*`).
    Pda(usize),
}

impl Target {
    fn in_inventory(self) -> bool {
        matches!(self, Target::Inventory | Target::Button(_) | Target::Pda(_))
    }

    fn in_pda(self) -> bool {
        matches!(self, Target::Pda(_))
    }
}

/// Шаг: что обвести, где центр рамки с текстом (доли экрана), заголовок, текст.
struct Step {
    target: Target,
    at: (f32, f32),
    title: &'static str,
    text: &'static str,
}

const STEPS: [Step; 14] = [
    Step {
        target: Target::Gauges,
        at: (0.30, 0.42),
        title: "Здоровье, голод и кислород",
        text: "Сердце — здоровье. Рядом голод и кислород. Ешь, чтобы не голодать, и не сиди слишком долго под водой.",
    },
    Step {
        target: Target::Money,
        at: (0.32, 0.22),
        title: "Деньги",
        text: "Руды можно продать в торговом автомате. Цены плавают, а на деньги там же покупаются бусты.",
    },
    Step {
        target: Target::Minimap,
        at: (0.62, 0.22),
        title: "Карта",
        text: "M — большая карта.",
    },
    Step {
        target: Target::Inventory,
        at: (0.50, 0.85),
        title: "Инвентарь",
        text: "Всё, что ты несёшь. Перетаскивай мышью, «Сортировать» наведёт порядок. Справа — крафт.",
    },
    Step {
        target: Target::Button(0),
        at: (0.38, 0.42),
        title: "Бестиарий рыб",
        text: "Сюда записывается каждая рыба, которую ты поймал. Вкладки — места, где она водится.",
    },
    Step {
        target: Target::Button(1),
        at: (0.38, 0.42),
        title: "Бестиарий минералов",
        text: "Каждый минерал, который ты добыл. Собери 80 % — и откроется рецепт Облучателя.",
    },
    Step {
        target: Target::Button(2),
        at: (0.38, 0.42),
        title: "Слесарский стол",
        text: "Показывает и прячет окно крафта.",
    },
    Step {
        target: Target::Button(3),
        at: (0.38, 0.42),
        title: "Книга рецептов",
        text: "Все рецепты. Рецепт открывается, когда у тебя хоть раз были все его материалы.",
    },
    Step {
        target: Target::Button(4),
        at: (0.38, 0.42),
        title: "Таблица Ларбадора",
        text: "Главная цель игры. Первый ряд открывают найденные минералы, остальное — реакции в Облучателе. Заполни её целиком.",
    },
    Step {
        target: Target::Button(5),
        at: (0.38, 0.42),
        title: "КПК",
        text: "Заметки и сообщения от Бретта и Освальда. Зелёная точка — есть непрочитанное.",
    },
    Step {
        target: Target::Pda(PDA_TABS),
        at: (0.66, 0.76),
        title: "Разделы КПК",
        text: "Заметки — подсказки по игре. Лор — история этого места. Сообщения — письма от Бретта и Освальда.",
    },
    Step {
        target: Target::Pda(PDA_LIST),
        at: (0.66, 0.76),
        title: "Записи",
        text: "Новые записи приходят по ходу игры: за находки, минералы и рыбу. Звёздочка — ещё не прочитано. Колесо мыши листает.",
    },
    Step {
        target: Target::Pda(PDA_TEXT),
        at: (0.24, 0.62),
        title: "Текст записи",
        text: "Нажми на запись в списке — её текст появится здесь.",
    },
    Step {
        target: Target::Pda(PDA_CLOSE),
        at: (0.62, 0.30),
        title: "Назад",
        text: "Закрывает КПК. Загляни сюда первым делом: сообщения уже ждут.",
    },
];

/// Шаг в инвентаре, а инвентарь закрыт: просьба его открыть.
const OPEN_INV: (&str, &str) = ("Открой инвентарь", "Нажми E.");
/// Шаг в КПК, а КПК закрыт: просьба его открыть.
const OPEN_PDA: (&str, &str) = ("Открой КПК", "Нажми на кнопку КПК — она обведена.");
/// Шаг на экране игры, а инвентарь открыт: сначала досмотреть экран.
const CLOSE_INV: (&str, &str) = ("Закрой инвентарь", "Сначала досмотрим экран. Нажми E.");
/// Затемнение вокруг светлого круга.
const DIM: Color = Color::srgba(0.0, 0.0, 0.0, 0.9);
/// Толщина тёмной границы вокруг круга: шире диагонали любого экрана. Внешний край тоже круглый,
/// поэтому при 1800 у дальнего от цели угла оставалась светлая дуга (снимок пользователя 2026-12-11).
const DIM_W: f32 = 8000.0;

#[derive(Resource)]
pub struct Tour {
    step: Option<usize>,
    /// Уже пройден (есть файл `tour_seen`) или выключен в режиме снимков.
    done: bool,
    /// Когда показан текущий шаг (секунды игры).
    shown_at: f32,
    /// Сколько секунд зажата клавиша тура (долгое нажатие — пропуск).
    hold: f32,
}

impl Default for Tour {
    fn default() -> Self {
        let shot = std::env::var_os("DREAMORE_SHOT").is_some() && std::env::var_os("DREAMORE_TOUR").is_none();
        Self { step: None, done: shot || crate::save::root().join(SEEN_FILE).exists(), shown_at: 0.0, hold: 0.0 }
    }
}

impl Tour {
    pub fn on(&self) -> bool {
        self.step.is_some()
    }

    /// Какую кнопку инвентаря (`books::BUTTONS`) можно нажать сейчас: обведённую, а когда тур просит
    /// открыть КПК — кнопку КПК. Раньше во время тура не нажималась ни одна, и тур застревал на КПК.
    pub fn button(&self, pda_open: bool) -> Option<usize> {
        match self.step.map(|i| STEPS[i].target)? {
            Target::Button(b) => Some(b),
            Target::Pda(_) if !pda_open => Some(PDA_BUTTON),
            _ => None,
        }
    }

    fn go(&mut self, step: Option<usize>, now: f32) {
        self.step = step;
        self.shown_at = now;
    }

    fn finish(&mut self) {
        self.step = None;
        self.done = true;
        if cfg!(test) {
            return;
        }
        let dir = crate::save::root();
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join(SEEN_FILE), "1\n");
    }

    /// Доля заполнения шкалы под текстом шага в момент `now`.
    fn ready(&self, now: f32) -> f32 {
        ((now - self.shown_at) / READ_SECS).clamp(0.0, 1.0)
    }

    /// Клавиша «дальше» в момент `now`: пока шкала не полная — ничего. Возвращает true, если шаг сменился.
    fn press(&mut self, now: f32, inventory_open: bool, pda_open: bool) -> bool {
        let Some(i) = self.step else { return false };
        if self.ready(now) < 1.0 {
            return false;
        }
        // Шаг в инвентаре при закрытом инвентаре ждёт E, шаг в КПК — открытого КПК.
        let t = STEPS[i].target;
        if (t.in_inventory() && !inventory_open) || (t.in_pda() && !pda_open) || (!t.in_inventory() && inventory_open) {
            return false;
        }
        if i + 1 >= STEPS.len() {
            self.finish();
        } else {
            self.go(Some(i + 1), now);
        }
        true
    }
}

/// Невидимая метка поверх кнопки инвентаря номер N (ставит `books::spawn`): по ней тур знает, где кнопка.
#[derive(Component)]
pub struct Mark(pub usize);

#[derive(Component)]
struct Overlay;

#[derive(Component)]
struct Glow;

/// Затемнение: прозрачный круг вокруг цели, всё вокруг — тёмная обводка.
#[derive(Component)]
struct Dim;

#[derive(Component)]
struct Line;

#[derive(Component)]
struct Card;

#[derive(Component)]
struct CardTitle;

#[derive(Component)]
struct CardText;

#[derive(Component)]
struct CardCount;

/// Заполнение шкалы под текстом.
#[derive(Component)]
struct ReadFill;

pub struct TourPlugin;

impl Plugin for TourPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Tour>()
            .add_systems(PreUpdate, input.after(InputSystems).before(bevy::ui::UiSystems::Focus))
            .add_systems(Update, (commands_in, start, spawn, draw).chain());
    }
}

fn in_game(screen: &crate::menu::Screen) -> bool {
    *screen == crate::menu::Screen::Playing || crate::shot::active()
}

fn commands_in(mut cmds: MessageReader<crate::chat::ChatCommand>, mut tour: ResMut<Tour>) {
    for crate::chat::ChatCommand(c) in cmds.read() {
        if c.trim() == "tour" {
            *tour = Tour { done: false, ..default() };
        }
    }
}

/// Тур начинается через `START_DELAY` секунд игры в мире. Открытый инвентарь шаги не листает
/// (раньше он перескакивал к шагам инвентаря, правки 2026-12-11b).
#[allow(clippy::too_many_arguments)]
fn start(time: Res<Time>, screen: Res<crate::menu::Screen>, ui: Res<InventoryUi>, books: Res<crate::books::Books>, rules: Res<crate::rules::Rules>, mut tour: ResMut<Tour>, mut played: Local<f32>) {
    let survival = matches!(rules.mode, crate::rules::Mode::Survival | crate::rules::Mode::Hardcore);
    // Пауза, меню, свёрнутое окно: тур стоит на своём шаге (раньше сбрасывался в начало, просьба 2026-12-11).
    if tour.done || !in_game(&screen) {
        return;
    }
    if !survival {
        // Креатив: тур ждёт выживания и потом начинается с начала.
        *played = 0.0;
        if tour.step.is_some() {
            tour.step = None;
        }
        return;
    }
    *played += time.delta_secs();
    let now = time.elapsed_secs();
    match tour.step {
        None if *played > START_DELAY => {
            let forced = std::env::var("DREAMORE_TOUR_STEP").ok().and_then(|s| s.parse::<usize>().ok());
            tour.go(Some(forced.unwrap_or(0).min(STEPS.len() - 1)), now);
        }
        // Нажал обведённую кнопку КПК — сразу к шагам внутри КПК.
        Some(i) if books.pda && STEPS[i].target == Target::Button(PDA_BUTTON) => {
            tour.go(Some(i + 1), now);
        }
        // Инвентарь закрыли посреди шагов КПК — вернуть к кнопке КПК.
        Some(i) if !ui.open && STEPS[i].target.in_pda() => {
            let button = STEPS.iter().position(|s| s.target == Target::Button(PDA_BUTTON)).unwrap_or(0);
            tour.go(Some(button), now - READ_SECS);
        }
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn input(
    time: Res<Time>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    screen: Res<crate::menu::Screen>,
    chat: Res<ChatState>,
    ui: Res<InventoryUi>,
    books: Res<crate::books::Books>,
    mut events: MessageReader<bevy::input::keyboard::KeyboardInput>,
    mut tour: ResMut<Tour>,
    mut held: Local<Vec<KeyCode>>,
) {
    const KEYS: [KeyCode; 4] = [KeyCode::Escape, KeyCode::Enter, KeyCode::NumpadEnter, KeyCode::Space];
    // Какие клавиши тура зажаты: `reset` ниже стирает их из `ButtonInput`, поэтому — по событиям.
    for e in events.read() {
        if KEYS.contains(&e.key_code) {
            held.retain(|k| *k != e.key_code);
            if e.state.is_pressed() {
                held.push(e.key_code);
            }
        }
    }
    if !tour.on() || chat.open || ui.typing || !in_game(&screen) {
        tour.hold = 0.0;
        return;
    }
    let mut pressed = false;
    for k in KEYS {
        if keys.just_pressed(k) {
            pressed = true;
        }
        if keys.pressed(k) || keys.just_pressed(k) {
            keys.reset(k);
        }
    }
    if pressed {
        tour.press(time.elapsed_secs(), ui.open, books.pda);
    }
    // Долго держит — пропустить тур целиком.
    if held.is_empty() {
        tour.hold = 0.0;
    } else {
        tour.hold += time.delta_secs();
        if tour.hold >= SKIP_SECS {
            tour.hold = 0.0;
            tour.finish();
        }
    }
}

/// Мягкое свечение: размытая салатовая тень вокруг узла (без колец, правки 2026-12-11).
fn halo(blur: f32, alpha: f32) -> BoxShadow {
    BoxShadow::new(LIME.with_alpha(alpha), Val::Px(0.0), Val::Px(0.0), Val::Px(1.0), Val::Px(blur))
}

/// Обводка цели: четыре светящиеся кромки (у каждой своя размытая тень), середина не закрашена.
fn edges(p: &mut ChildSpawnerCommands) {
    let w = Val::Px(3.0);
    let z = Val::Px(0.0);
    let auto = Val::Auto;
    for (left, right, top, bottom, width, height) in [
        (z, z, z, auto, auto, w),
        (z, z, auto, z, auto, w),
        (z, auto, z, z, w, auto),
        (auto, z, z, z, w, auto),
    ] {
        p.spawn((
            Node { position_type: PositionType::Absolute, left, right, top, bottom, width, height, ..default() },
            BackgroundColor(LIME),
            halo(14.0, 0.85),
            Pickable::IGNORE, bevy::ui::FocusPolicy::Pass,
        ));
    }
}

fn framed() -> Node {
    Node { position_type: PositionType::Absolute, border: UiRect::all(Val::Px(3.0)), border_radius: BorderRadius::all(Val::Px(10.0)), ..default() }
}

fn spawn(mut commands: Commands, done: Query<(), With<Overlay>>, fonts: Res<crate::style::Fonts>) {
    if !done.is_empty() {
        return;
    }
    let grey = Color::srgb(0.55, 0.65, 0.55);
    commands
        .spawn((
            Overlay,
            Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() },
            GlobalZIndex(400),
            Pickable::IGNORE, bevy::ui::FocusPolicy::Pass,
            Visibility::Hidden,
        ))
        .with_children(|o| {
            // Затемнение под всем остальным: круг размером с цель, обводка шире любого экрана.
            o.spawn((
                Dim,
                Node { position_type: PositionType::Absolute, border: UiRect::all(Val::Px(DIM_W)), border_radius: BorderRadius::all(Val::Percent(50.0)), ..default() },
                BorderColor::all(DIM),
                Pickable::IGNORE, bevy::ui::FocusPolicy::Pass,
                Visibility::Hidden,
            ));
            // Линия: яркая, со свечением вокруг.
            o.spawn((Line, Node { position_type: PositionType::Absolute, height: Val::Px(4.0), ..default() }, BackgroundColor(LIME), halo(10.0, 0.8), UiTransform::default(), Pickable::IGNORE, bevy::ui::FocusPolicy::Pass));
            o.spawn((Glow, Node { position_type: PositionType::Absolute, ..default() }, Pickable::IGNORE, bevy::ui::FocusPolicy::Pass)).with_children(edges);
            let card = Node { width: Val::Px(420.0), padding: UiRect::all(Val::Px(14.0)), flex_direction: FlexDirection::Column, row_gap: Val::Px(6.0), ..framed() };
            o.spawn((Card, card, BorderColor::all(LIME), BackgroundColor(CARD_BG), halo(22.0, 0.55), Pickable::IGNORE, bevy::ui::FocusPolicy::Pass)).with_children(|c| {
                c.spawn((CardTitle, Text::new(""), fonts.text(22.0), TextColor(LIME)));
                c.spawn((CardText, Text::new(""), fonts.text(16.0), TextColor(Color::srgb(0.92, 0.96, 0.90))));
                // Шкала: пока не заполнилась, дальше не пускает.
                c.spawn((
                    Node { height: Val::Px(6.0), margin: UiRect::top(Val::Px(4.0)), border_radius: BorderRadius::all(Val::Px(3.0)), overflow: Overflow::clip(), ..default() },
                    BackgroundColor(LIME.with_alpha(0.15)),
                    Pickable::IGNORE, bevy::ui::FocusPolicy::Pass,
                ))
                .with_children(|b| {
                    b.spawn((ReadFill, Node { width: Val::Percent(0.0), height: Val::Percent(100.0), ..default() }, BackgroundColor(LIME.with_alpha(0.6)), Pickable::IGNORE, bevy::ui::FocusPolicy::Pass));
                });
                c.spawn((CardCount, Text::new(""), fonts.text(14.0), TextColor(grey), Node { align_self: AlignSelf::FlexEnd, ..default() }));
            });
        });
}

/// Прямоугольник в логических пикселях: левый верх и размер.
#[derive(Clone, Copy, Debug)]
struct Rect2 {
    min: Vec2,
    size: Vec2,
}

impl Rect2 {
    fn of(n: &ComputedNode, t: &UiGlobalTransform) -> Self {
        let k = n.inverse_scale_factor();
        let size = n.size() * k;
        Self { min: t.translation * k - size * 0.5, size }
    }

    fn union(self, o: Self) -> Self {
        let min = self.min.min(o.min);
        let max = (self.min + self.size).max(o.min + o.size);
        Self { min, size: max - min }
    }

    fn center(self) -> Vec2 {
        self.min + self.size * 0.5
    }

    /// Точка на краю прямоугольника по направлению к `to`.
    fn edge(self, to: Vec2) -> Vec2 {
        let c = self.center();
        let d = to - c;
        let h = self.size * 0.5;
        let tx = if d.x.abs() > 1e-3 { h.x / d.x.abs() } else { f32::MAX };
        let ty = if d.y.abs() > 1e-3 { h.y / d.y.abs() } else { f32::MAX };
        c + d * tx.min(ty).min(1.0)
    }

    fn touches(self, b: Self) -> bool {
        self.min.x < b.min.x + b.size.x && b.min.x < self.min.x + self.size.x && self.min.y < b.min.y + b.size.y && b.min.y < self.min.y + self.size.y
    }
}

type Seen<'a> = (&'a ComputedNode, &'a UiGlobalTransform, &'a InheritedVisibility);

/// Объединение видимых узлов.
fn area<'a>(nodes: impl Iterator<Item = Seen<'a>>) -> Option<Rect2> {
    nodes.filter(|(_, _, v)| v.get()).map(|(n, t, _)| Rect2::of(n, t)).reduce(Rect2::union)
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn draw(
    time: Res<Time>,
    tour: Res<Tour>,
    (ui, place): (Res<InventoryUi>, Res<crate::menu::Screen>),
    gauges: Query<Seen, With<crate::hud::HudGauge>>,
    money: Query<Seen, With<crate::shop::MoneyHud>>,
    minimap: Query<Seen, With<crate::map::MiniFrame>>,
    inventory: Query<Seen, (With<crate::inventory::ui::PanelBox>, Without<crate::craft::ui::CraftPanel>, Without<crate::inventory::catalog::CatalogPanel>)>,
    books: Res<crate::books::Books>,
    marks: Query<(&Mark, &ComputedNode, &UiGlobalTransform, &InheritedVisibility)>,
    mut dim: Query<(&mut Node, &mut Visibility), (With<Dim>, Without<Overlay>, Without<Glow>, Without<Line>, Without<Card>, Without<ReadFill>)>,
    mut overlay: Query<(&ComputedNode, &mut Visibility), (With<Overlay>, Without<Glow>, Without<Line>)>,
    mut glow: Query<(&mut Node, &mut Visibility), (With<Glow>, Without<Overlay>, Without<Line>, Without<Card>, Without<ReadFill>)>,
    mut line: Query<(&mut Node, &mut UiTransform, &mut Visibility), (With<Line>, Without<Overlay>, Without<Glow>, Without<Card>, Without<ReadFill>)>,
    mut card: Query<(&mut Node, &ComputedNode), (With<Card>, Without<Glow>, Without<Line>, Without<ReadFill>)>,
    mut fill: Query<(&mut Node, &mut BackgroundColor), (With<ReadFill>, Without<Card>, Without<Glow>, Without<Line>)>,
    mut texts: ParamSet<(Single<&mut Text, With<CardTitle>>, Single<&mut Text, With<CardText>>, Single<(&mut Text, &mut TextColor), With<CardCount>>)>,
) {
    let now = time.elapsed_secs();
    let Ok((screen, mut ov)) = overlay.single_mut() else { return };
    // В главном меню карточка ждёт: тур продолжится в мире.
    let menu = !in_game(&place) && *place != crate::menu::Screen::Pause;
    ov.set_if_neq(if tour.on() && !menu { Visibility::Inherited } else { Visibility::Hidden });
    let screen = screen.size() * screen.inverse_scale_factor();
    let step = tour.step.map(|i| &STEPS[i]);
    let need_inv = step.is_some_and(|s| s.target.in_inventory() && !ui.open);
    let need_close = step.is_some_and(|s| !s.target.in_inventory() && ui.open);
    let need_pda = !need_inv && step.is_some_and(|s| s.target.in_pda() && !books.pda);

    // Что обвести.
    // Только видимые метки: у скрытой кнопки старое место (линия уводила в небо).
    let mark = |b: usize| marks.iter().find(|(m, _, _, v)| m.0 == b && v.get()).map(|(_, n, t, _)| Rect2::of(n, t));
    let target = match step.map(|s| s.target) {
        _ if need_inv || need_close => None,
        _ if need_pda => mark(PDA_BUTTON),
        Some(Target::Gauges) => area(gauges.iter()),
        Some(Target::Money) => area(money.iter()),
        Some(Target::Minimap) => area(minimap.iter()),
        Some(Target::Inventory) => area(inventory.iter()),
        Some(Target::Button(b)) | Some(Target::Pda(b)) => mark(b),
        None => None,
    }
    .filter(|r| r.size.x > 1.0);

    // Рамка с текстом.
    let Ok((mut card_node, card_size)) = card.single_mut() else { return };
    let size = card_size.size() * card_size.inverse_scale_factor();
    let at = match step {
        Some(s) if !need_inv && !need_pda && !need_close => s.at,
        _ if need_pda => (0.62, 0.30),
        _ => (0.5, 0.35),
    };
    let center = Vec2::new(at.0, at.1) * screen;
    let min = (center - size * 0.5).clamp(Vec2::splat(10.0), (screen - size - 10.0).max(Vec2::splat(10.0)));
    // Узел трогать только при перемене: любая правка пересчитывает раскладку всего интерфейса (~1 мс).
    let (left, top) = (Val::Px(min.x), Val::Px(min.y));
    if tour.on() && (card_node.left != left || card_node.top != top) {
        card_node.left = left;
        card_node.top = top;
    }
    let card_rect = Rect2 { min, size };

    // Затемнение: светлый круг (у вытянутой цели — овал), в который цель вписана целиком.
    if let Ok((mut node, mut v)) = dim.single_mut() {
        v.set_if_neq(if target.is_some() { Visibility::Inherited } else { Visibility::Hidden });
        if let Some(r) = target {
            let d = (r.size + 24.0) * std::f32::consts::SQRT_2;
            let side = d.max(Vec2::splat(d.max_element() * 0.6));
            let c = r.center();
            node.left = Val::Px(c.x - side.x * 0.5 - DIM_W);
            node.top = Val::Px(c.y - side.y * 0.5 - DIM_W);
            node.width = Val::Px(side.x + 2.0 * DIM_W);
            node.height = Val::Px(side.y + 2.0 * DIM_W);
        }
    }
    // Свечение вокруг цели.
    if let Ok((mut node, mut v)) = glow.single_mut() {
        v.set_if_neq(if target.is_some() { Visibility::Inherited } else { Visibility::Hidden });
        if let Some(r) = target {
            let pad = 6.0;
            node.left = Val::Px(r.min.x - pad);
            node.top = Val::Px(r.min.y - pad);
            node.width = Val::Px(r.size.x + pad * 2.0);
            node.height = Val::Px(r.size.y + pad * 2.0);
        }
    }
    // Линия от цели к рамке.
    if let Ok((mut node, mut tf, mut v)) = line.single_mut() {
        let r = target.filter(|r| size.x > 1.0 && !r.touches(card_rect));
        v.set_if_neq(if r.is_some() { Visibility::Inherited } else { Visibility::Hidden });
        if let Some(r) = r {
            let a = r.edge(card_rect.center()) + (card_rect.center() - r.center()).normalize_or_zero() * 6.0;
            // Конец линии заходит под рамку (рамка рисуется поверх): без щели у скруглённых углов.
            let b = card_rect.edge(r.center());
            let b = b + (b - a).normalize_or_zero() * 16.0;
            let d = b - a;
            let len = d.length();
            let mid = (a + b) * 0.5;
            node.width = Val::Px(len);
            node.left = Val::Px(mid.x - len * 0.5);
            node.top = Val::Px(mid.y - 2.0);
            tf.rotation = Rot2::radians(d.y.atan2(d.x));
        }
    }

    let Some(i) = tour.step else { return };
    let (title, text) = if need_close {
        CLOSE_INV
    } else if need_inv {
        OPEN_INV
    } else if need_pda {
        OPEN_PDA
    } else {
        (STEPS[i].title, STEPS[i].text)
    };
    set(&mut texts.p0().0, title);
    set(&mut texts.p1().0, text);
    // Шкала: заполняется, потом подсказка загорается. Когда ждём E или КПК — шкала не нужна.
    let waiting = need_inv || need_pda || need_close;
    let k = if waiting { 0.0 } else { tour.ready(now) };
    if let Ok((mut node, mut bg)) = fill.single_mut() {
        let w = Val::Percent(k * 100.0);
        if node.width != w {
            node.width = w;
        }
        bg.set_if_neq(BackgroundColor(if k >= 1.0 { LIME } else { LIME.with_alpha(0.6) }));
    }
    let mut count = texts.p2();
    let hint = if tour.hold > 0.15 {
        format!("   пропуск {}%", (tour.hold / SKIP_SECS * 100.0).min(99.0) as u32)
    } else if waiting {
        "   держи Esc — пропустить".into()
    } else {
        "   Пробел, Enter, Esc →   (держи — пропустить)".into()
    };
    set(&mut count.0.0, &format!("{} / {}{hint}", i + 1, STEPS.len()));
    let c = if k >= 1.0 { LIME } else { Color::srgb(0.40, 0.48, 0.40) };
    if count.1.0 != c {
        count.1.0 = c;
    }
}

fn set(t: &mut String, s: &str) {
    if t != s {
        *t = s.into();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh() -> Tour {
        Tour { step: None, done: false, shown_at: 0.0, hold: 0.0 }
    }

    #[test]
    fn early_presses_do_nothing_and_a_full_bar_advances() {
        let mut t = fresh();
        t.go(Some(0), 0.0);
        for k in 0..((READ_SECS / 0.05) as i32 - 1) {
            assert!(!t.press(k as f32 * 0.05, false, false), "шкала не полная — не листается");
        }
        assert_eq!(t.step, Some(0));
        assert!(!t.done);
        assert!(t.press(READ_SECS + 0.01, false, false));
        assert_eq!(t.step, Some(1));
    }

    #[test]
    fn inventory_and_pda_steps_wait_and_last_step_finishes() {
        let first = STEPS.iter().position(|s| s.target.in_inventory()).unwrap();
        let mut t = fresh();
        t.go(Some(first), 0.0);
        t.press(5.0, false, false);
        assert_eq!(t.step, Some(first), "без инвентаря не листается");
        t.go(Some(0), 0.0);
        t.press(5.0, true, false);
        assert_eq!(t.step, Some(0), "открытый инвентарь не листает шаги экрана");
        let pda = STEPS.iter().position(|s| s.target.in_pda()).unwrap();
        t.go(Some(pda), 10.0);
        t.press(15.0, true, false);
        assert_eq!(t.step, Some(pda), "без КПК не листается");
        t.go(Some(STEPS.len() - 1), 20.0);
        t.press(25.0, true, true);
        assert!(t.done);
    }

    #[test]
    fn only_the_outlined_button_is_clickable() {
        let mut t = fresh();
        assert_eq!(t.button(false), None);
        let pda = STEPS.iter().position(|s| s.target == Target::Button(PDA_BUTTON)).unwrap();
        t.go(Some(pda), 0.0);
        assert_eq!(t.button(false), Some(PDA_BUTTON));
        t.go(Some(pda + 1), 0.0);
        assert_eq!(t.button(false), Some(PDA_BUTTON), "просит открыть КПК — кнопка КПК нажимается");
        assert_eq!(t.button(true), None);
    }

    #[test]
    fn edge_point_lies_on_the_border() {
        let r = Rect2 { min: Vec2::ZERO, size: Vec2::new(100.0, 50.0) };
        assert_eq!(r.edge(Vec2::new(500.0, 25.0)), Vec2::new(100.0, 25.0));
        assert_eq!(r.edge(Vec2::new(50.0, -300.0)), Vec2::new(50.0, 0.0));
    }
}
