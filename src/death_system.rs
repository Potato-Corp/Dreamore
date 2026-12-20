//! Смерть (DeathPlugin): мгновенно чёрное → терминал → вопрос REVIVE? (Y/N) → перезагрузки → зелёная вспышка →
//! подъём в беседке, и маяк на месте смерти. Весь расклад по времени — чистые функции от
//! секунд с момента смерти, без отдельных таймеров.
//!
//! Порядок в кадре (Update): урон (`SurvivalSystems`) → `trigger` → `drive` (время, возрождение)
//! → `camera` (после `PlayerSystems::Camera`), интерфейс, маяк.
//! Время — `Time<Virtual>`, и только на экране игры: в паузе последовательность стоит.
//! Пока она идёт, `menu::playing` ложно (ввод стоит), урон не проходит (`survival::apply_damage`).

use crate::hud::Vitals;
use crate::menu::Screen;
use crate::player::{Player, PlayerCamera, PlayerSystems};
use crate::survival::{Damage, DamageCause, LastHit, SurvivalSystems};
use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::NotShadowCaster;
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, RenderPipelineDescriptor, SpecializedMeshPipelineError, TextureDimension, TextureFormat,
};
use bevy::shader::ShaderRef;
use bevy::ui::RelativeCursorPosition;
use bevy::ui::widget::NodeImageMode;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};

// ---------- Все настройки ----------

// Время, секунды.
/// Чистое чёрное до терминала.
const BLACK_SECS: f32 = 0.6;
/// Проявление рамки, полос и зерна.
const BOOT: f32 = 0.4;
/// Голод и удушье: экран гаснет столько, потом всё как обычно (время идёт от минуса к нулю).
const FADE: f32 = 0.8;
/// Утонул: тело ещё несёт вверх, экран гаснет дольше (Update 5, этап 5).
const FLOAT_FADE: f32 = 2.4;
/// Камера утонувшего: куда запрокидывается и кренится к концу, рад.
const FLOAT_PITCH: f32 = 0.5;
const FLOAT_ROLL: f32 = 0.16;
/// За сколько опускается рука, пока экран гаснет.
const LOWER: f32 = 0.3;
/// Одна строка терминала.
const LINE: f32 = 1.6;
/// Пауза после третьей строки.
const HOLD: f32 = 0.6;
const FLASH: f32 = 0.12;
const WAKE: f32 = 1.6;
pub(crate) const WAKE_BLACK: f32 = 1.2;
// Появление в мире (Prerelease Part 2, этап 5): камера поднимается снизу за `WAKE`, потом
// выезжает хотбар, потом поднимается рука. Время — от вспышки (возрождение, новый мир)
// или от конца экрана загрузки (вход в сохранённый мир, `arrive_from_load`).
/// Хотбар выезжает снизу: через сколько после начала подъёма и за сколько.
const HOTBAR_AT: f32 = WAKE;
const HOTBAR_SECS: f32 = 0.45;
/// Рука поднимается: через сколько после начала подъёма и за сколько.
const RAISE_AT: f32 = WAKE + 0.3;
const RAISE_SECS: f32 = 0.45;
/// Позже этого после начала подъёма всё уже на месте.
const ARRIVE_DONE: f32 = RAISE_AT + RAISE_SECS + 0.1;
/// Насколько хотбар ниже своего места в начале, px.
pub const HOTBAR_DROP_PX: f32 = 180.0;
const CANCEL_SWING: f32 = 0.15;
const TERMINAL_AT: f32 = BLACK_SECS;
/// Третья строка дошла до 100%.
const LINES_DONE: f32 = BLACK_SECS + BOOT + 3.0 * LINE;
const FLASH_AT: f32 = BLACK_SECS + BOOT + 3.0 * LINE + HOLD;
const END_AT: f32 = FLASH_AT + WAKE;

// Пробуждение: камера.
const WAKE_PITCH_DEG: f32 = -18.0;
const WAKE_DROP: f32 = -0.35;
/// Не меньше этой доли голода после возрождения.
const HUNGER_MIN: f32 = 0.5;

// Цвета.
pub(crate) const BRIGHT: Color = Color::srgb(0.2, 1.0, 0.4); // #33FF66: вспышка и маяк
pub(crate) const GREEN: Color = Color::srgb(41.0 / 255.0, 204.0 / 255.0, 82.0 / 255.0); // #29CC52: терминал
const BLACK: Color = Color::srgb(5.0 / 255.0, 8.0 / 255.0, 5.0 / 255.0); // #050805

// Терминал. В самой первой сборке текст был 24; нужно в 2,25 раза больше.
// Если самая длинная строка не влезает в рамку, берётся наибольший размер, который влезает.
const FONT_SIZE: f32 = 24.0 * 2.25;
/// Шрифт терминала Sixtyfour (OFL, assets/fonts), встроен в exe, и ширина знака в долях размера.
const FONT: &[u8] = include_bytes!("../assets/fonts/Sixtyfour.ttf");
const GLYPH: f32 = 1.0;
/// Знаков в самой длинной строке: имя с «[» 24, десять клеток, «] 100% OK» 9.
const LONGEST: f32 = 43.0;
const BORDER_INSET: f32 = 24.0;
const BORDER_WIDTH: f32 = 2.0;
const BORDER_ALPHA: f32 = 0.7;
const PADDING: f32 = 24.0;
// В долях размера текста:
const ROW_HEIGHT: f32 = 1.3;
const ROW_GAP: f32 = 0.35;
const CELL_H: f32 = 0.75;
const CELL_GAP: f32 = 0.05;
const CELLS: usize = 10;
const CELL_EMPTY_ALPHA: f32 = 0.18;
/// Мерцание текста: ± доля прозрачности и период смены.
/// Мерцание текста как у старого монитора: дрожь яркости на FLICKER, шаг FLICKER_SECS,
/// иногда короткий провал до FLICKER_DIP (с шансом FLICKER_DIP_CHANCE на шаг).
const FLICKER: f32 = 0.12;
const FLICKER_SECS: f32 = 0.045;
const FLICKER_DIP: f32 = 0.45;
const FLICKER_DIP_CHANCE: f32 = 0.05;
// Зерно, полосы развёртки, размытие и свечение экрана — в `term_fx` (шейдер term_screen.wesl).

// Вопрос REVIVE?... (Y/N).
const PROMPT_FADE: f32 = 0.25;
/// Сколько строка должна быть видна целиком, чтобы клавиши заработали.
const PROMPT_ARM: f32 = 0.35;
/// Вспышка по краям экрана, когда Y или N нажали заранее: сила и длительность.
const EDGE_ALPHA: f32 = 1.0;
const EDGE_SECS: f32 = 0.55;
const HOVER_SCALE: f32 = 1.35;
const HOVER_SECS: f32 = 0.12;
/// Поля для клика вокруг буквы, в долях высоты строки.
const HIT_PAD: f32 = 0.6;
/// Пробел по бокам букв, `( Y / N )`, в долях размера текста: поле узла, а не знак — пробел в конце
/// строки разметка отбрасывает.
const LETTER_GAP: f32 = 0.8;

// Удар камеры при падении с уроном.
const IMPACT_GAIN: f32 = 3.0;
const IMPACT_MIN: f32 = 0.5;
const SHAKE_SECS: f32 = 0.30;
const SHAKE_HZ: f32 = 28.0;
const SHAKE_POS: f32 = 0.05;
const SHAKE_ROT_DEG: f32 = 2.5;
const SHAKE_DECAY: f32 = 4.0;
const DIP: f32 = -0.20;
const DIP_PITCH_DEG: f32 = -3.0;
const DIP_ROLL_DEG: f32 = 7.0;
const DIP_IN: f32 = 0.06;
const DIP_BACK: f32 = 1.6;

// Метка места смерти.
const BEAM_HEIGHT: f32 = 60.0;
const BEAM_WIDTH: f32 = 0.3;
/// Дальше этого (м) луч метки /locate не виден.
const LOCATE_BEAM_RANGE: f32 = 300.0;
const WAYPOINT_REMOVE: f32 = 3.0;
const MARK_UP: f32 = 1.0;
const MARK_MARGIN: f32 = 48.0;
/// Во сколько раз крупнее пиксели значка на 1080p (целое, не меньше MARK_SCALE_MIN).
const MARK_SCALE: f32 = 3.0;
const MARK_SCALE_MIN: f32 = 2.0;
const MARK_POP: f32 = 1.0;
/// Слой метки: выше шкал и ячеек, ниже меню (30) и терминала.
const MARK_Z: i32 = 12;
const BADGE_W: usize = 11;
const BADGE_H: usize = 15;
const BADGE_COLOR: [u8; 4] = [0, 0, 0, 255];
pub(crate) const DARK: [u8; 4] = [0x10, 0x10, 0x10, 255];
pub(crate) const WHITE: [u8; 4] = [255; 4];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum DeathPhase {
    #[default]
    Alive,
    Black,
    Terminal,
    Prompt,
    Flash,
    WakeUp,
}

/// Ответ на REVIVE?
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
#[require(crate::cursor::Clickable)]
enum Answer {
    Yes,
    No,
}

/// Нажатое в этом кадре: сами буквы и всё, что значит «да» или «нет».
#[derive(Clone, Copy, Default, Debug)]
struct Pressed {
    y: bool,
    n: bool,
    yes: bool,
    no: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum DeathCause {
    Fall,
    Drowning,
    Rockfall,
    Hunger,
    #[default]
    Entity,
    /// Кевин (Дюны): мгновенно, как удар существа.
    Kevin,
    /// Попытка ударить хомячка (`critters::hamster`): мгновенно, своя первая строка терминала.
    Hamster,
}

impl DeathCause {
    const ALL: [DeathCause; 7] =
        [DeathCause::Fall, DeathCause::Drowning, DeathCause::Rockfall, DeathCause::Hunger, DeathCause::Entity, DeathCause::Kevin, DeathCause::Hamster];

    /// Причина из последнего урона. Прочее (команды) — как удар существа.
    fn from_damage(c: DamageCause) -> Self {
        match c {
            DamageCause::Fall => DeathCause::Fall,
            DamageCause::Suffocation | DamageCause::Sulfur => DeathCause::Drowning,
            DamageCause::CaveIn => DeathCause::Rockfall,
            DamageCause::Starvation => DeathCause::Hunger,
            DamageCause::OneShot | DamageCause::RamFish | DamageCause::Bee | DamageCause::Player | DamageCause::Other => DeathCause::Entity,
            DamageCause::Kevin => DeathCause::Kevin,
            DamageCause::Hamster => DeathCause::Hamster,
        }
    }

    /// Гаснет постепенно, а не мгновенно.
    fn gradual(self) -> bool {
        matches!(self, DeathCause::Hunger | DeathCause::Drowning)
    }

    fn damage(self) -> DamageCause {
        match self {
            DeathCause::Fall => DamageCause::Fall,
            DeathCause::Drowning => DamageCause::Suffocation,
            DeathCause::Rockfall => DamageCause::CaveIn,
            DeathCause::Hunger => DamageCause::Starvation,
            DeathCause::Entity => DamageCause::OneShot,
            DeathCause::Kevin => DamageCause::Kevin,
            DeathCause::Hamster => DamageCause::Hamster,
        }
    }
}

fn ease_out_quad(x: f32) -> f32 {
    1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(2)
}

fn ease_out_cubic(x: f32) -> f32 {
    1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(3)
}

pub fn phase_at(t: f32) -> DeathPhase {
    if t < TERMINAL_AT {
        DeathPhase::Black
    } else if t < FLASH_AT {
        DeathPhase::Terminal
    } else if t < FLASH_AT + FLASH {
        DeathPhase::Flash
    } else if t < END_AT {
        DeathPhase::WakeUp
    } else {
        DeathPhase::Alive
    }
}

/// Добавка к камере: (высота, тангаж). До вспышки камера стоит как была.
fn camera_offset(t: f32) -> (f32, f32) {
    if t < FLASH_AT {
        return (0.0, 0.0);
    }
    let k = 1.0 - ease_out_cubic((t - FLASH_AT) / WAKE);
    (WAKE_DROP * k, WAKE_PITCH_DEG.to_radians() * k)
}

/// Чёрное на весь экран: сплошное с нуля; до нуля (голод, удушье) темнеет постепенно.
fn black_alpha(t: f32) -> f32 {
    if t < 0.0 {
        let x = 1.0 + t / FADE;
        x * x * (3.0 - 2.0 * x)
    } else if t < FLASH_AT {
        1.0
    } else {
        1.0 - ease_out_quad((t - FLASH_AT) / WAKE_BLACK)
    }
}

/// Вспышка как от лампы: сразу полная, потом гаснет плавно (быстро, затем медленнее).
fn flash_alpha(t: f32) -> f32 {
    if t < FLASH_AT {
        return 0.0;
    }
    let x = t - FLASH_AT;
    if x > FLASH * 6.0 { 0.0 } else { (-x / FLASH).exp() * (1.0 - x / (FLASH * 6.0)) }
}

/// Импакт-кадр смерти от обвала и падения: чёрное → на миг белое → снова чёрное (задание Prerelease Patch).
const IMPACT_AT: f32 = 0.08;
const IMPACT_WHITE: f32 = 0.09;

/// Белый кадр поверх чёрного: только обвал и падение, только настоящая смерть (не создание мира).
fn impact_white(t: f32, cause: DeathCause, boot: bool) -> bool {
    matches!(cause, DeathCause::Rockfall | DeathCause::Fall) && !boot && (IMPACT_AT..IMPACT_AT + IMPACT_WHITE).contains(&t)
}

/// Рука: 1 — на месте, 0 — внизу и спрятана.
fn raise_at(t: f32) -> f32 {
    if t < 0.0 {
        return 1.0 - ((t + FADE) / LOWER).clamp(0.0, 1.0);
    }
    ease_out_cubic((t - FLASH_AT - RAISE_AT) / RAISE_SECS)
}

/// Подъём камеры при входе в сохранённый мир — та же кривая, что у пробуждения.
fn arrive_offset(since: f32) -> (f32, f32) {
    camera_offset(FLASH_AT + since)
}

/// Неровная загрузка строки: сглаженный ход и ступеньки разной длины; только растёт, 0..1.
fn progress(x: f32, line: u32) -> f32 {
    const N: usize = 14;
    let x = x.clamp(0.0, 1.0);
    let weight = |i: usize| {
        let h = ((i as f32 * 12.9898 + line as f32 * 78.233).sin() * 43758.547).fract().abs();
        0.1 + h * h * 2.0
    };
    let total: f32 = (0..N).map(weight).sum();
    let at = x * N as f32;
    let whole = (at as usize).min(N);
    let mut sum: f32 = (0..whole).map(weight).sum();
    if whole < N {
        sum += weight(whole) * at.fract();
    }
    (0.5 * x * x * (3.0 - 2.0 * x) + 0.5 * sum / total).clamp(0.0, 1.0)
}

/// Ход строки терминала: `u` — секунды с начала терминала. `None` — ещё не началась.
fn line_progress(u: f32, line: u32) -> Option<f32> {
    let x = u - BOOT - line as f32 * LINE;
    (x >= 0.0).then(|| if x >= LINE { 1.0 } else { progress(x / LINE, line).min(0.99) })
}

// ---------- Состояние ----------

#[derive(Resource, Debug, Default)]
pub struct DeathState {
    pub phase: DeathPhase,
    pub t: f32,
    pub cause: DeathCause,
    pub death_pos: Vec3,
    /// Секунды с появления вопроса.
    prompt: f32,
    /// Выбрано заранее (пока шёл терминал).
    stored: Option<Answer>,
    /// Выбор сделан, дальше ввод не слушаем.
    made: bool,
    /// Первый кадр смерти уже прошёл.
    ticked: bool,
    /// Сколько ещё горит вспышка по краям, секунды.
    edge: f32,
    /// Последняя нормальная точка игрока (если умер за краем мира).
    last_valid: Vec3,
    /// Отладка (/death freeze): время стоит.
    frozen: bool,
    /// Не смерть, а создание мира: те же экраны без вопроса; `ready` — мир построен.
    boot: bool,
    ready: bool,
    /// Секунды с начала подъёма камеры (`None` — появление закончилось или его не было).
    arrive: Option<f32>,
    /// Камеру поднимает само появление (вход в сохранённый мир), а не пробуждение.
    arrive_cam: bool,
    /// Точная причина и место для подписи в углу терминала (`death_info`).
    pub hit: Option<DamageCause>,
    /// За сколько гаснет экран при постепенной смерти.
    fade: f32,
    /// Утонул: где были глаза, где они сейчас (тело всплывает), скорость.
    afloat: Option<(Vec3, Vec3, Vec3)>,
}

impl DeathState {
    /// Вход в сохранённый мир: экран загрузки начал светлеть — камера поднимается снизу,
    /// потом выезжает хотбар и поднимается рука, как после возрождения.
    pub fn arrive_from_load(&mut self) {
        if self.alive() {
            self.arrive = Some(0.0);
            self.arrive_cam = true;
        }
    }

    /// Хотбар: 1 — на месте, 0 — внизу за краем экрана.
    pub fn hotbar_raise(&self) -> f32 {
        let since = match self.phase {
            DeathPhase::Alive => match self.arrive {
                Some(s) => s,
                None => return 1.0,
            },
            DeathPhase::Flash | DeathPhase::WakeUp => self.t - FLASH_AT,
            _ => return 0.0,
        };
        ease_out_cubic((since - HOTBAR_AT) / HOTBAR_SECS)
    }

    /// Шаг появления (живой игрок, экран игры).
    fn tick_arrive(&mut self, dt: f32) {
        if let Some(s) = self.arrive.as_mut() {
            *s += dt;
            if *s > ARRIVE_DONE {
                self.arrive = None;
                self.arrive_cam = false;
            }
        }
    }

    /// Создание мира: терминал сразу, без чёрной паузы.
    pub fn begin_boot(&mut self) {
        *self = DeathState { phase: DeathPhase::Terminal, t: TERMINAL_AT, ticked: true, boot: true, last_valid: self.last_valid, ..default() };
    }

    /// Мир построен: после строк можно вспыхнуть.
    pub fn boot_ready(&mut self) {
        self.ready = true;
    }

    pub fn alive(&self) -> bool {
        self.phase == DeathPhase::Alive
    }

    /// Идёт терминал создания мира (мир ещё строится или только что построен).
    pub fn booting(&self) -> bool {
        self.boot && !self.alive()
    }

    /// Ввод и игра стоят: от смерти до конца пробуждения.
    pub fn input_blocked(&self) -> bool {
        !self.alive()
    }

    /// Шкалы спрятаны, пока экран не начал светлеть.
    pub fn hide_hud(&self) -> bool {
        matches!(self.phase, DeathPhase::Black | DeathPhase::Terminal | DeathPhase::Prompt)
    }

    /// Меню паузы закрыто от смерти до начала пробуждения.
    pub fn blocks_pause(&self) -> bool {
        self.hide_hud()
    }

    /// Секунды с начала терминала, пока он на экране (`term_fx`).
    pub fn terminal_secs(&self) -> Option<f32> {
        matches!(self.phase, DeathPhase::Terminal | DeathPhase::Prompt).then(|| self.t - TERMINAL_AT + self.prompt)
    }

    /// Мышь свободна: ждём ответа.
    fn asking(&self) -> bool {
        self.phase == DeathPhase::Prompt
    }

    /// Время для картинки: пока ждём ответа, вспышка ещё не началась.
    fn view_t(&self) -> f32 {
        if self.asking() {
            FLASH_AT - 1e-3
        } else if self.t < 0.0 {
            // Гаснет за `fade`, а не за `FADE`: картинка та же, только медленнее.
            self.t / self.fade.max(FADE) * FADE
        } else {
            self.t
        }
    }

    /// Рука: 1 — на месте, 0 — спрятана (`hands::animate`).
    pub fn viewmodel_raise(&self) -> f32 {
        match (self.alive(), self.arrive) {
            (true, None) => 1.0,
            (true, Some(s)) => ease_out_cubic((s - RAISE_AT) / RAISE_SECS),
            (false, _) => raise_at(self.view_t()),
        }
    }

    /// Начать смерть. Ложь, если она уже идёт.
    fn begin(&mut self, cause: DeathCause) -> bool {
        if !self.alive() {
            return false;
        }
        self.phase = DeathPhase::Black;
        self.arrive = None;
        self.arrive_cam = false;
        self.t = if cause.gradual() { -FADE } else { 0.0 };
        self.fade = FADE;
        self.afloat = None;
        self.ticked = false;
        self.boot = false;
        self.edge = 0.0;
        self.prompt = 0.0;
        self.stored = None;
        self.made = false;
        self.cause = cause;
        self.death_pos = self.last_valid;
        true
    }

    /// Умер под водой: тело всплывает, экран гаснет дольше. `eye` — где глаза.
    fn float(&mut self, eye: Vec3) {
        if self.phase == DeathPhase::Black && self.t < 0.0 {
            self.fade = FLOAT_FADE;
            self.t = -FLOAT_FADE;
            self.afloat = Some((eye, eye, Vec3::ZERO));
        }
    }

    /// Добавка камеры утонувшего: (подъём, тангаж, крен). Дальше экран чёрный.
    fn float_offset(&self) -> (f32, f32, f32) {
        let Some((from, at, _)) = self.afloat.filter(|_| self.t < 0.0) else {
            return (0.0, 0.0, 0.0);
        };
        let x = (1.0 + self.t / self.fade.max(FADE)).clamp(0.0, 1.0);
        let k = x * x * (3.0 - 2.0 * x);
        (at.y - from.y, FLOAT_PITCH * k, FLOAT_ROLL * k)
    }

    /// Шаг времени. На вопросе останавливается, пока не выбран ответ.
    fn advance(&mut self, dt: f32) {
        self.ticked = true;
        if self.boot && self.phase != DeathPhase::Alive {
            let next = self.t + dt;
            // Мир ещё строится — ждём на последнем кадре терминала.
            self.t = if self.ready { next } else { next.min(FLASH_AT - 0.05) };
            self.phase = phase_at(self.t);
            if self.phase == DeathPhase::Alive {
                self.arrive = Some(self.t - FLASH_AT);
                self.arrive_cam = false;
            }
            return;
        }
        self.edge = (self.edge - dt).max(0.0);
        // Выбран выход: ждём меню на месте.
        if self.made && self.t < FLASH_AT {
            return;
        }
        match self.phase {
            DeathPhase::Alive => {}
            DeathPhase::Prompt => self.prompt += dt,
            _ if self.t < FLASH_AT => {
                self.t = (self.t + dt).min(FLASH_AT);
                self.phase = if self.t >= FLASH_AT { DeathPhase::Prompt } else { phase_at(self.t) };
            }
            _ => {
                self.t += dt;
                self.phase = phase_at(self.t);
                // Пробуждение кончилось: хотбар и рука появляются дальше уже у живого игрока.
                if self.phase == DeathPhase::Alive {
                    self.arrive = Some(self.t - FLASH_AT);
                    self.arrive_cam = false;
                }
            }
        }
    }

    /// Ввод этого кадра. `Some` — ровно один раз, когда ответ исполняется.
    fn decide(&mut self, k: Pressed) -> Option<Answer> {
        if self.made {
            return None;
        }
        let answer = match self.phase {
            // Кадр смерти не считается: это нажатие было до неё.
            DeathPhase::Black | DeathPhase::Terminal => {
                if self.ticked && (k.y || k.n) {
                    self.stored = Some(if k.y { Answer::Yes } else { Answer::No });
                    self.edge = EDGE_SECS;
                }
                // Выбрано заранее: исполняется сразу после третьих 100%, вопрос не появляется.
                self.stored.filter(|_| self.t >= LINES_DONE)
            }
            DeathPhase::Prompt => match self.stored {
                Some(a) => Some(a),
                None if self.prompt < PROMPT_FADE + PROMPT_ARM => None,
                None if k.yes => Some(Answer::Yes),
                None => k.no.then_some(Answer::No),
            },
            _ => None,
        }?;
        self.made = true;
        if answer == Answer::Yes {
            // Вспышка сейчас, дальше прежний расклад.
            self.t = FLASH_AT;
            self.phase = DeathPhase::Flash;
        }
        Some(answer)
    }
}

/// Мышь захвачена игрой (для `player::cursor_capture`). Пока на экране терминал смерти или
/// создания мира (чёрное, строки, вопрос), курсор виден и свободен.
pub fn cursor_locked(st: Res<DeathState>) -> bool {
    !st.hide_hud()
}

/// Добавка к камере от других систем (еда): складывается с толчками падения и смерти.
#[derive(Resource, Default, Debug, PartialEq, Clone, Copy)]
pub struct ExtraCameraOffset {
    pub y: f32,
    pub pitch: f32,
}

/// Когда добавки собираются в камеру.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct CameraOffsets;

/// Добавка к камере от смерти; применяет `camera` поверх расчёта игрока.
#[derive(Resource, Default, Debug, PartialEq)]
pub struct DeathCameraOffset {
    pub pos: Vec3,
    pub pitch: f32,
    pub yaw: f32,
    pub roll: f32,
}

/// Игрок умер (ровно один раз на смерть).
#[allow(dead_code)] // поля пока никто не читает: хук для звуков и штрафов
#[derive(Message, Clone, Copy, Debug)]
pub struct PlayerDied {
    pub position: Vec3,
    pub cause: DeathCause,
}

pub struct DeathPlugin;

/// Чёрный экран, терминал и вопрос REVIVE (и при смерти, и при создании мира): все звуки мира молчат
/// (правки 2026-12-12c, этап E: «терминал изолирован от всех сторонних звуков»). Ставит `hush_sync`.
static HUSH: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Идёт терминал: звуки, петли, пластинки и песня нубов заглушены.
pub fn hushed() -> bool {
    HUSH.load(std::sync::atomic::Ordering::Relaxed)
}

fn hush_sync(state: Res<DeathState>) {
    HUSH.store(state.hide_hud(), std::sync::atomic::Ordering::Relaxed);
}

impl Plugin for DeathPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<DeathState>()
            .init_resource::<DeathCameraOffset>()
            .init_resource::<ExtraCameraOffset>()
            .init_resource::<crate::camera_shake::CameraShake>()
            .init_resource::<BeaconSpot>()
            .init_resource::<FallImpactState>()
            .add_message::<FallImpact>()
            .add_message::<PlayerDied>()
            .add_plugins(MaterialPlugin::<BeaconMaterial>::default())
            .add_systems(Startup, spawn_layers)
            .add_systems(
                Update,
                (
                    (abort, commands_in, trigger, on_died, drive, hush_sync).chain().after(SurvivalSystems),
                    (impact, camera).chain().in_set(CameraOffsets).after(PlayerSystems::Camera),
                    (layers, dissolve, terminal, edge_flash, letters, free_cursor).chain(),
                    (waypoint_sync, waypoint_beam, waypoint_mark, temp_beams).chain(),
                )
                    .chain(),
            );
        #[cfg(debug_assertions)]
        app.add_systems(Update, debug_key.before(SurvivalSystems));
    }
}

/// Вышли в главное меню посреди смерти: последовательность не должна утечь в другой мир.
fn abort(screen: Res<Screen>, mut st: ResMut<DeathState>, mut last: ResMut<LastHit>) {
    if !st.alive() && !st.boot && matches!(*screen, Screen::Main | Screen::Worlds | Screen::Create) {
        st.phase = DeathPhase::Alive;
        st.t = 0.0;
        last.0 = None;
    }
}

#[allow(clippy::too_many_arguments)]
fn trigger(
    vitals: Res<Vitals>,
    last: Res<LastHit>,
    screen: Res<Screen>,
    mut st: ResMut<DeathState>,
    player: Query<&Transform, With<Player>>,
    mut spots: ResMut<BeaconSpot>,
    mut died: MessageWriter<PlayerDied>,
) {
    if !st.alive() {
        return;
    }
    let Ok(tf) = player.single() else {
        return;
    };
    let p = tf.translation;
    let half = crate::world::world_half_size();
    if p.is_finite() && p.y > -500.0 && p.x.abs() <= half && p.z.abs() <= half {
        st.last_valid = p;
    }
    if vitals.health > 0.0 || *screen != Screen::Playing {
        return;
    }
    let cause = last.0.map_or(DeathCause::Entity, DeathCause::from_damage);
    if st.begin(cause) {
        let eye = p + Vec3::Y * crate::player::EYE;
        if cause == DeathCause::Drowning && crate::water::depth_at(eye) > 0.3 {
            st.float(eye);
        }
        st.hit = last.0;
        info!("смерть: {cause:?} в {:.1?}", st.death_pos);
        spots.0 = Some(DeathWaypoint { pos: st.death_pos, color: vibrant(time_seed()) });
        died.write(PlayerDied { position: st.death_pos, cause });
    }
}

/// В кадр смерти: окна и чат закрыты, рыбалка брошена, взмах прерван.
fn on_died(
    mut died: MessageReader<PlayerDied>,
    mut ui: ResMut<crate::inventory::InventoryUi>,
    mut inv: ResMut<crate::inventory::Inventory>,
    mut fishing: ResMut<crate::fishing::Fishing>,
    mut chat: ResMut<crate::chat::ChatState>,
    mut animator: ResMut<crate::viewmodel::bridge::Animator>,
) {
    if died.read().count() == 0 {
        return;
    }
    if ui.open {
        crate::inventory::set_open(&mut ui, &mut inv, false);
    }
    chat.open = false;
    fishing.cancel();
    animator.0.cancel(CANCEL_SWING);
}

/// Место в беседке: свободное от мебели и построек игрока.
fn gazebo_spawn(obstacles: &crate::nature::Obstacles) -> Vec3 {
    use crate::camp::layout::{GAZEBO, GAZEBO_HALF};
    let base = crate::player::find_spawn(obstacles);
    if (base.xz() - GAZEBO).abs().max_element() > GAZEBO_HALF {
        warn!("беседки нет: возрождение в точке появления мира {base:.1?}");
        return base;
    }
    let free = |p: Vec2| {
        (p - GAZEBO).abs().max_element() < GAZEBO_HALF - 0.8
            && obstacles.push_out(p, 0.5).distance(p) < 1e-3
            && obstacles.rock_top(p).is_none()
    };
    for ring in 0..8 {
        for k in 0..12 {
            let a = k as f32 / 12.0 * std::f32::consts::TAU;
            let p = base.xz() + Vec2::new(a.cos(), a.sin()) * ring as f32 * 0.6;
            if free(p) {
                // Ровно на полу беседки: ниже — тело выталкивает вверх и камера дёргается.
                return Vec3::new(p.x, crate::player::stand_y(p.x, p.y), p.y);
            }
        }
    }
    base
}

/// Состояние возрождения: место, движение, шкалы.
#[derive(bevy::ecs::system::SystemParam)]
struct Revive<'w, 's> {
    obstacles: Res<'w, crate::nature::Obstacles>,
    bed: Res<'w, crate::structures::props::BedSpawn>,
    vitals: ResMut<'w, Vitals>,
    last: ResMut<'w, LastHit>,
    hands: ResMut<'w, crate::hands::HandsReset>,
    exertion: ResMut<'w, crate::player::Exertion>,
    player: Query<'w, 's, (&'static mut Player, &'static mut Transform)>,
}

impl Revive<'_, '_> {
    fn apply(&mut self) {
        if let Ok((mut p, mut tf)) = self.player.single_mut() {
            // Кровать игрока (E по кровати) — точка возрождения, иначе беседка.
            let at = self.bed.stand(&self.obstacles).unwrap_or_else(|| gazebo_spawn(&self.obstacles));
            tf.translation = at;
            p.reset_motion();
            // У кровати — лицом к ней, в беседке — к середине.
            let to = self.bed.0.filter(|b| b.0.distance(at) < 4.0).map_or(crate::camp::layout::GAZEBO, |b| b.0.xz()) - at.xz();
            if to.length_squared() > 0.01 {
                p.yaw = (-to.x).atan2(-to.y);
            }
            p.pitch = 0.0;
            tf.rotation = Quat::from_rotation_y(p.yaw);
            info!("смерть: возрождение в {at:.1?}");
        }
        // Накопленное падение не должно ранить после возрождения.
        self.exertion.landed = None;
        self.exertion.jumps = 0;
        let v = &mut *self.vitals;
        v.health = v.max_health;
        v.oxygen = v.max_oxygen;
        v.hunger = v.hunger.max(v.max_hunger * HUNGER_MIN);
        v.thirst = v.thirst.max(v.max_thirst * HUNGER_MIN);
        v.stamina = v.max_stamina;
        v.tired = false;
        self.last.0 = None;
        self.hands.0 = true;
    }
}

#[allow(clippy::too_many_arguments)]
fn drive(
    time: Res<Time<Virtual>>,
    screen: Res<Screen>,
    settings: Res<crate::save::Settings>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    letters: Query<(&Answer, &RelativeCursorPosition)>,
    mut st: ResMut<DeathState>,
    mut spots: ResMut<BeaconSpot>,
    mut cmd: ResMut<crate::save::Cmd>,
    mut revive: Revive,
) {
    if *screen != Screen::Playing || st.frozen {
        return;
    }
    if st.alive() {
        if st.arrive.is_some() {
            st.tick_arrive(time.delta_secs().min(0.1));
        }
        return;
    }
    let click = if mouse.just_pressed(MouseButton::Left) { hovered(&letters) } else { None };
    let esc = keys.just_pressed(KeyCode::Escape);
    // Esc при включённой настройке — то же, что N: и на вопросе, и заранее, пока идут строки.
    let (y, n) = (keys.just_pressed(KeyCode::KeyY), keys.just_pressed(KeyCode::KeyN) || esc && settings.death_esc_quits);
    // Прыжок и «вперёд» в игре — Space и W (`player::movement`), переназначения клавиш нет.
    let quick = keys.any_just_pressed([KeyCode::Enter, KeyCode::Space, KeyCode::KeyW]);
    let pressed = Pressed {
        y,
        n,
        yes: y || quick || click == Some(Answer::Yes),
        no: n || click == Some(Answer::No),
    };
    if esc && st.blocks_pause() {
        // Это нажатие не должно открыть ещё и паузу.
        keys.clear_just_pressed(KeyCode::Escape);
    }
    if st.boot {
        st.advance(time.delta_secs().min(0.1));
        return;
    }
    match st.decide(pressed) {
        Some(Answer::Yes) => revive.apply(),
        Some(Answer::No) => {
            // Сохраняется живой игрок; дальше — обычный выход в меню. Экран остаётся чёрным,
            // пока меню не откроется, и тогда `abort` сбросит состояние.
            revive.apply();
            spots.clear();
            cmd.0 = Some(crate::save::Command::ToTitle);
        }
        None => {
            let dt = time.delta_secs().min(0.1);
            if st.t < 0.0
                && let Some((_, at, vel)) = st.afloat.as_mut()
            {
                crate::item_physics::body_rises(at, vel, 0.25, dt);
            }
            st.advance(dt);
        }
    }
}

/// Буква под мышью. Поля букв шире промежутка: если попали в обе — та, что ближе.
fn hovered(q: &Query<(&Answer, &RelativeCursorPosition)>) -> Option<Answer> {
    q.iter()
        .filter(|(_, r)| r.cursor_over())
        .min_by(|a, b| {
            let d = |r: &RelativeCursorPosition| r.normalized.map_or(1.0, |n| n.x.abs());
            d(a.1).total_cmp(&d(b.1))
        })
        .map(|(a, _)| *a)
}

/// В терминале смерти и создания мира мышь видна и свободна; обратно захватывает `player::cursor_capture`.
fn free_cursor(st: Res<DeathState>, mut cursor: Query<&mut CursorOptions, With<PrimaryWindow>>) {
    if !st.hide_hud() || crate::shot::offscreen() {
        return;
    }
    if let Ok(mut c) = cursor.single_mut()
        && (c.grab_mode != CursorGrabMode::None || !c.visible)
    {
        c.grab_mode = CursorGrabMode::None;
        c.visible = true;
    }
}

// ---------- Удар камеры при падении ----------

/// Падение ранило (но не убило): пишет `survival::apply_damage`.
#[derive(Message, Clone, Copy, Debug)]
pub struct FallImpact {
    pub damage: f32,
}

/// `dip`: высота, тангаж, крен (м, радианы).
#[derive(Resource, Default, Debug)]
struct FallImpactState {
    active: bool,
    t: f32,
    k: f32,
    from: Vec3,
    peak: Vec3,
    seed: u64,
}

fn ease_in_out_cubic(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    if x < 0.5 { 4.0 * x * x * x } else { 1.0 - (2.0 - 2.0 * x).powi(3) / 2.0 }
}

fn impact_strength(damage: f32, max_health: f32) -> f32 {
    (damage / max_health.max(1e-3) * IMPACT_GAIN).clamp(IMPACT_MIN, 1.0)
}

/// Присед и наклон: быстро к `peak`, медленно к нулю.
fn dip_at(t: f32, from: Vec3, peak: Vec3) -> Vec3 {
    if t < DIP_IN {
        from + (peak - from) * ease_out_quad(t / DIP_IN)
    } else {
        peak * (1.0 - ease_in_out_cubic((t - DIP_IN) / DIP_BACK))
    }
}

/// Гладкий шум −1..1 на частоте `SHAKE_HZ`, в нуле — ноль.
fn shake_noise(t: f32, seed: u64, axis: u64) -> f32 {
    let x = (t * SHAKE_HZ).max(0.0);
    let at = |i: u64| {
        if i == 0 {
            return 0.0;
        }
        let mut s = (seed ^ axis.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ i.wrapping_mul(0xD1B5_4A32_D192_ED03)) | 1;
        xorshift(&mut s);
        xorshift(&mut s);
        (xorshift(&mut s) >> 40) as f32 / (1u64 << 23) as f32 - 1.0
    };
    let (i, f) = (x as u64, x.fract());
    let w = f * f * (3.0 - 2.0 * f);
    at(i) * (1.0 - w) + at(i + 1) * w
}

/// Сила тряски: затухает и ровно в конце — ноль.
fn shake_envelope(t: f32) -> f32 {
    let x = (t / SHAKE_SECS).clamp(0.0, 1.0);
    (-SHAKE_DECAY * x).exp() * (1.0 - x)
}

impl FallImpactState {
    fn start(&mut self, damage: f32, max_health: f32, mut seed: u64) {
        let from = self.dip();
        let k = impact_strength(damage, max_health);
        let sign = if (xorshift(&mut seed) >> 33) & 1 == 0 { 1.0 } else { -1.0 };
        *self = FallImpactState {
            active: true,
            t: 0.0,
            k,
            from,
            peak: Vec3::new(DIP, DIP_PITCH_DEG.to_radians(), DIP_ROLL_DEG.to_radians() * sign) * k,
            seed,
        };
    }

    fn dip(&self) -> Vec3 {
        if self.active { dip_at(self.t, self.from, self.peak) } else { Vec3::ZERO }
    }

    /// (сдвиг, (тангаж, рыскание, крен)) вместе с тряской.
    fn offset(&self) -> (Vec3, Vec3) {
        if !self.active {
            return (Vec3::ZERO, Vec3::ZERO);
        }
        let d = self.dip();
        let e = shake_envelope(self.t) * self.k;
        let n = |a: u64| shake_noise(self.t, self.seed, a) * e;
        let pos = Vec3::new(n(1), n(2), n(3)) * SHAKE_POS;
        let rot = Vec3::new(n(4), n(5), n(6)) * SHAKE_ROT_DEG.to_radians();
        (pos + Vec3::Y * d.x, rot + Vec3::new(d.y, 0.0, d.z))
    }

    fn advance(&mut self, dt: f32) {
        self.t += dt;
        if self.t >= DIP_IN + DIP_BACK {
            self.active = false;
        }
    }
}

/// Удар о землю и пробуждение складываются в одну добавку к камере.
#[allow(clippy::too_many_arguments)]
fn impact(
    time: Res<Time<Virtual>>,
    screen: Res<Screen>,
    st: Res<DeathState>,
    vitals: Res<Vitals>,
    mut hits: MessageReader<FallImpact>,
    mut fx: ResMut<FallImpactState>,
    mut offset: ResMut<DeathCameraOffset>,
    extra: Res<ExtraCameraOffset>,
    mut shake: ResMut<crate::camera_shake::CameraShake>,
    settings: Res<crate::save::Settings>,
) {
    let scale = settings.camera_shake.min(100) as f32 / 100.0;
    if shake.scale != scale {
        shake.scale = scale;
    }
    if *screen == Screen::Playing {
        fx.advance(time.delta_secs());
        shake.advance(time.delta_secs());
    }
    for h in hits.read() {
        fx.start(h.damage, vitals.max_health, time_seed());
    }
    if !st.alive() {
        fx.active = false;
    }
    let (wake_y, wake_pitch) = match (st.alive(), st.arrive) {
        (true, Some(s)) if st.arrive_cam => arrive_offset(s),
        (true, _) => (0.0, 0.0),
        (false, _) => camera_offset(st.view_t()),
    };
    let (float_y, float_pitch, float_roll) = st.float_offset();
    let (pos, rot) = fx.offset();
    // Настройка тряски гасит и толчок падения.
    let (pos, rot) = (pos * scale, rot * scale);
    // Общая тряска (гул Кевина и удары) складывается с толчком падения.
    let (spos, srot) = shake.offset();
    let (pos, rot) = (pos + spos, rot + srot);
    offset.set_if_neq(DeathCameraOffset { pos: pos + Vec3::Y * (wake_y + float_y + extra.y), pitch: rot.x + wake_pitch + float_pitch + extra.pitch, yaw: rot.y, roll: rot.z + float_roll });
}

/// `camera_feel` каждый кадр пишет камеру целиком, поэтому добавка не копится.
fn camera(offset: Res<DeathCameraOffset>, mut cam: Query<&mut Transform, With<PlayerCamera>>) {
    if *offset == DeathCameraOffset::default() {
        return;
    }
    for mut tf in &mut cam {
        tf.translation += offset.pos;
        tf.rotation *= Quat::from_euler(EulerRot::YXZ, offset.yaw, offset.pitch, offset.roll);
    }
}

/// Debug: F9 — убить игрока, причины по кругу; F10 — падение на 20% здоровья (без урона).
#[cfg(debug_assertions)]
fn debug_key(
    keys: Res<ButtonInput<KeyCode>>,
    vitals: Res<Vitals>,
    mut n: Local<usize>,
    mut damage: MessageWriter<Damage>,
    mut falls: MessageWriter<FallImpact>,
) {
    if keys.just_pressed(KeyCode::F9) {
        let cause = DeathCause::ALL[*n % DeathCause::ALL.len()];
        *n += 1;
        info!("F9: {cause:?}");
        damage.write(Damage::kill(cause.damage()));
    }
    if keys.just_pressed(KeyCode::F10) {
        falls.write(FallImpact { damage: vitals.max_health * 0.2 });
    }
}

/// /death fall|drown|rock|hunger|entity|kevin|hamster · /death at <с> · /death freeze · /death answer y|n · /death impact <урон> · /death beacon x y z · /death clear.
fn commands_in(
    mut cmds: MessageReader<crate::chat::ChatCommand>,
    mut st: ResMut<DeathState>,
    mut spots: ResMut<BeaconSpot>,
    mut damage: MessageWriter<Damage>,
    mut falls: MessageWriter<FallImpact>,
) {
    for crate::chat::ChatCommand(c) in cmds.read() {
        let parts: Vec<&str> = c.split_whitespace().collect();
        let num = |i: usize| parts.get(i).and_then(|s| s.parse::<f32>().ok()).unwrap_or(0.0);
        match parts.as_slice() {
            // Только до вспышки: возрождение пропускать нельзя.
            ["death", "at", _] => {
                if matches!(st.phase, DeathPhase::Black | DeathPhase::Terminal) {
                    st.t = num(2).min(FLASH_AT - 1e-3);
                    st.phase = phase_at(st.t);
                }
            }
            ["death", "freeze"] => st.frozen = !st.frozen,
            ["death", "beacon", _, _, _] => {
                spots.0 = Some(DeathWaypoint { pos: Vec3::new(num(2), num(3), num(4)), color: vibrant(time_seed()) });
            }
            ["death", "answer", a] => {
                st.stored = Some(if *a == "y" { Answer::Yes } else { Answer::No });
                st.edge = EDGE_SECS;
            }
            ["death", "impact", _] => {
                falls.write(FallImpact { damage: num(2) });
            }
            ["death", "clear"] => spots.clear(),
            ["death", name] => {
                if let Some(i) = ["fall", "drown", "rock", "hunger", "entity", "kevin", "hamster"].iter().position(|n| n == name) {
                    damage.write(Damage::kill(DeathCause::ALL[i].damage()));
                }
            }
            _ => {}
        }
    }
}

// ---------- Слои экрана ----------

/// Поверх всего интерфейса; в паузе — сразу под её окном (у меню слой 30).
const Z_TOP: i32 = 10_000;
const Z_PAUSED: i32 = 20;

#[derive(Component, Clone, Copy, PartialEq)]
enum Layer {
    Black,
    Terminal,
    Flash,
}

impl Layer {
    fn z(self, paused: bool) -> i32 {
        let base = if paused { Z_PAUSED } else { Z_TOP };
        base + match self {
            Layer::Black => 0,
            Layer::Terminal => 1,
            Layer::Flash => 2,
        }
    }
}

fn full() -> Node {
    Node {
        position_type: PositionType::Absolute,
        left: Val::Px(0.0),
        top: Val::Px(0.0),
        width: Val::Percent(100.0),
        height: Val::Percent(100.0),
        ..default()
    }
}

fn spawn_layers(mut commands: Commands, mut images: ResMut<Assets<Image>>, mut fonts: ResMut<Assets<Font>>) {
    commands.insert_resource(TermFont(fonts.add(Font::from_bytes(FONT.to_vec()))));
    commands.spawn((EdgeFlash, full(), ImageNode { image: images.add(edge_image()), color: Color::NONE, image_mode: NodeImageMode::Stretch, ..default() }, GlobalZIndex(Z_TOP + 3), Pickable::IGNORE, Visibility::Hidden));
    let dark = [5u8, 8, 5, 0].repeat((DISSOLVE.0 * DISSOLVE.1) as usize);
    commands.spawn((
        Dissolve,
        full(),
        ImageNode { image: images.add(pixel_image(DISSOLVE.0, DISSOLVE.1, dark)), image_mode: NodeImageMode::Stretch, ..default() },
        GlobalZIndex(Layer::Black.z(false)),
        Pickable::IGNORE,
        Visibility::Hidden,
    ));
    for l in [Layer::Black, Layer::Flash] {
        commands.spawn((
            l,
            full(),
            BackgroundColor(Color::NONE),
            GlobalZIndex(l.z(false)),
            Pickable::IGNORE,
            Visibility::Hidden,
        ));
    }
}

/// Вспышка по краям экрана (заранее нажали Y или N).
#[derive(Component)]
struct EdgeFlash;

/// Картинка вспышки: гладкий свет от краёв внутрь (без ступеней и дизеринга, сглаженная),
/// у самой кромки почти белый, и слабая заливка всего экрана — читается как вспышка света.
fn edge_image() -> Image {
    const W: u32 = 480;
    const H: u32 = 270;
    let mut data = Vec::with_capacity((W * H * 4) as usize);
    for y in 0..H {
        for x in 0..W {
            let d = x.min(W - 1 - x).min(y).min(H - 1 - y) as f32;
            let light = ((-d / 22.0).exp() * 0.85 + 0.15).min(1.0);
            let white = (-d / 5.0).exp() * 0.8;
            let c = [0.2f32, 1.0, 0.4].map(|v| ((v + (1.0 - v) * white) * 255.0) as u8);
            data.extend_from_slice(&[c[0], c[1], c[2], (light * 255.0) as u8]);
        }
    }
    let mut img = pixel_image(W, H, data);
    img.sampler = bevy::image::ImageSampler::linear();
    img
}

fn edge_flash(st: Res<DeathState>, mut q: Query<(&mut ImageNode, &mut Visibility), With<EdgeFlash>>, mut borders: Query<&mut BorderColor, With<TermBorder>>, mut texts: Query<&mut TextColor, With<TermText>>) {
    // Резко вспыхивает и плавно гаснет.
    let x = (st.edge / EDGE_SECS).clamp(0.0, 1.0);
    let a = if st.alive() { 0.0 } else { EDGE_ALPHA * x * x * (3.0 - 2.0 * x) };
    for (mut g, mut vis) in &mut q {
        vis.set_if_neq(if a > 0.0 { Visibility::Inherited } else { Visibility::Hidden });
        if a > 0.0 {
            g.color = Color::WHITE.with_alpha(a);
            // Свет вспышки ложится на рамку и буквы терминала.
            let lit = Color::srgb(0.2 + 0.6 * a, 1.0, 0.4 + 0.5 * a);
            for mut b in &mut borders {
                *b = BorderColor::all(lit);
            }
            for mut t in &mut texts {
                t.0 = lit;
            }
        }
    }
}

fn xorshift(s: &mut u64) -> u64 {
    *s ^= *s << 13;
    *s ^= *s >> 7;
    *s ^= *s << 17;
    *s
}

#[derive(Resource)]
pub(crate) struct TermFont(pub Handle<Font>);

pub(crate) fn pixel_image(w: u32, h: u32, data: Vec<u8>) -> Image {
    let size = Extent3d { width: w, height: h, depth_or_array_layers: 1 };
    let mut img = Image::new(size, TextureDimension::D2, data, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::default());
    img.sampler = bevy::image::ImageSampler::nearest();
    img
}

fn layers(
    st: Res<DeathState>,
    screen: Res<Screen>,
    mut q: Query<(&Layer, &mut BackgroundColor, &mut GlobalZIndex, &mut Visibility)>,
) {
    let on = !st.alive();
    let paused = *screen != Screen::Playing;
    for (l, mut bg, mut z, mut vis) in &mut q {
        let want_z = GlobalZIndex(l.z(paused));
        if *z != want_z {
            *z = want_z;
        }
        let (color, a) = match l {
            // Постепенная смерть и пробуждение: экран закрывает `dissolve`.
            Layer::Black if pixelated(st.view_t()) => (BLACK, 0.0),
            Layer::Black => (BLACK, black_alpha(st.view_t())),
            // В самом начале почти белая, гаснет в зелёный.
            Layer::Flash if impact_white(st.view_t(), st.cause, st.boot) => (Color::WHITE, 1.0),
            Layer::Flash => {
                let a = flash_alpha(st.view_t());
                (BRIGHT.mix(&Color::WHITE, 0.7 * a), a)
            }
            Layer::Terminal => continue,
        };
        vis.set_if_neq(if on && a > 0.0 { Visibility::Inherited } else { Visibility::Hidden });
        bg.set_if_neq(BackgroundColor(color.with_alpha(a)));
    }
}

/// Чёрное уходит или приходит пикселями, а не ровно: постепенная смерть и пробуждение.
fn pixelated(t: f32) -> bool {
    t < 0.0 || t >= FLASH_AT
}

/// Экран постепенной смерти (голод, удушье): гаснет крупными квадратными пикселями от краёв к середине.
/// Пробуждение — то же наоборот: мир собирается из пикселей от середины (Update 5, этап 7).
#[derive(Component)]
struct Dissolve;

pub(crate) const DISSOLVE: (u32, u32) = (96, 54);

/// Прозрачность клетки, когда экран погас на `k` (0..1).
pub(crate) fn dissolve_alpha(x: u32, y: u32, k: f32) -> f32 {
    let (w, h) = DISSOLVE;
    let u = (x as f32 + 0.5) / w as f32 * 2.0 - 1.0;
    let v = (y as f32 + 0.5) / h as f32 * 2.0 - 1.0;
    let mut s = ((x as u64) << 32 | y as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    xorshift(&mut s);
    let noise = (xorshift(&mut s) >> 40) as f32 / (1u64 << 24) as f32;
    // Когда клетке гаснуть: край раньше, середина позже, у каждой свой сдвиг.
    let at = 0.62 * (1.0 - (u * u + v * v).sqrt().min(1.3) / 1.3) + 0.2 * noise;
    let a = ((k - at) / 0.18).clamp(0.0, 1.0);
    (a * 4.0).round() / 4.0
}

fn dissolve(
    st: Res<DeathState>,
    screen: Res<Screen>,
    mut images: ResMut<Assets<Image>>,
    mut q: Query<(&ImageNode, &mut Visibility, &mut GlobalZIndex), With<Dissolve>>,
) {
    let on = !st.alive() && pixelated(st.view_t()) && black_alpha(st.view_t()) > 0.0;
    for (node, mut vis, mut z) in &mut q {
        vis.set_if_neq(if on { Visibility::Inherited } else { Visibility::Hidden });
        z.set_if_neq(GlobalZIndex(Layer::Black.z(*screen != Screen::Playing)));
        if !on {
            continue;
        }
        let k = black_alpha(st.view_t());
        if let Some(mut img) = images.get_mut(&node.image)
            && let Some(data) = img.data.as_mut()
        {
            for (i, c) in data.chunks_exact_mut(4).enumerate() {
                let i = i as u32;
                c[3] = (dissolve_alpha(i % DISSOLVE.0, i / DISSOLVE.0, k) * 255.0) as u8;
            }
        }
    }
}

// ---------- Терминал ----------

const BOOT_LABELS: [&str; 3] = ["CHOOSING SEED...", "CONVERT Player_1...", "SPAWNING..."];
const LABELS: [&str; 3] = ["REVIVING Player_1...", "STABILIZING...", "CHOOSING SPAWNPOINT..."];
/// Ударил хомячка: первая строка своя (хомячки под защитой TWILIGHT), потом возрождение как обычно.
const HAMSTER_LABELS: [&str; 3] = ["SMALL ONE UNHARMED...", "REVIVING Player_1...", "CHOOSING SPAWNPOINT..."];

/// Строки терминала: создание мира, обычная смерть или своя по причине.
fn labels(cause: DeathCause, boot: bool) -> [&'static str; 3] {
    match (boot, cause) {
        (true, _) => BOOT_LABELS,
        (false, DeathCause::Hamster) => HAMSTER_LABELS,
        _ => LABELS,
    }
}

#[derive(Component)]
struct TermLine(u32);

/// Текст терминала: мерцает вместе со всеми.
#[derive(Component)]
struct TermText;

#[derive(Component)]
struct TermCell(u32, usize);

/// Проценты и OK.
#[derive(Component)]
struct TermTail(u32);

#[derive(Component)]
struct TermBorder;

/// Строка отчёта о смерти (`death_info`) в левом нижнем углу.
#[derive(Component)]
struct DeathInfo(usize);

/// Строка вопроса: обычный текст вокруг букв.
#[derive(Component)]
struct PromptRow;

#[derive(Component)]
struct PromptText;

/// Рост буквы под мышью: от `from` к `to` за `HOVER_SECS`.
#[derive(Component, Default)]
struct LetterAnim {
    from: f32,
    to: f32,
    t: f32,
}

impl LetterAnim {
    fn value(&self) -> f32 {
        self.from + (self.to - self.from) * ease_out_cubic(self.t / HOVER_SECS)
    }

    /// Новая цель — с того места, где сейчас.
    fn aim(&mut self, to: f32) {
        if self.to != to {
            *self = LetterAnim { from: self.value(), to, t: 0.0 };
        }
    }
}

/// Наибольший размер текста, с которым длинная строка входит в рамку.
fn terminal_font(window_width: f32) -> f32 {
    let room = window_width - 2.0 * (BORDER_INSET + BORDER_WIDTH + PADDING);
    FONT_SIZE.min((room / (LONGEST * GLYPH)).floor()).max(8.0)
}

fn spawn_terminal(commands: &mut Commands, face: Handle<Font>, size: f32, labels: [&str; 3], info: Option<Handle<Font>>) {
    let tf = TextFont { font: face.clone().into(), font_size: size.into(), ..default() };
    let text = |s: String| (TermText, Text::new(s), tf.clone(), TextColor(GREEN));
    commands
        .spawn((Layer::Terminal, full(), BackgroundColor(BLACK), GlobalZIndex(Layer::Terminal.z(false)), Pickable::IGNORE, Visibility::Inherited))
        .with_children(|t| {
            t.spawn((
                TermBorder,
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(BORDER_INSET),
                    right: Val::Px(BORDER_INSET),
                    top: Val::Px(BORDER_INSET),
                    bottom: Val::Px(BORDER_INSET),
                    border: UiRect::all(Val::Px(BORDER_WIDTH)),
                    padding: UiRect::all(Val::Px(PADDING)),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(ROW_GAP * size),
                    ..default()
                },
                BorderColor::all(Color::NONE),
            ))
            .with_children(|f| {
                for i in 0..3u32 {
                    let row = Node { align_items: AlignItems::Center, height: Val::Px(ROW_HEIGHT * size), ..default() };
                    f.spawn((TermLine(i), row, Visibility::Hidden)).with_children(|r| {
                        r.spawn(text(format!("{:<23}[", labels[i as usize])));
                        // Клетки узлами: знаков █ и ░ в шрифте нет.
                        for c in 0..CELLS {
                            r.spawn((
                                TermCell(i, c),
                                Node {
                                    width: Val::Px((GLYPH - 2.0 * CELL_GAP) * size),
                                    height: Val::Px(CELL_H * size),
                                    margin: UiRect::horizontal(Val::Px(CELL_GAP * size)),
                                    ..default()
                                },
                                BackgroundColor(GREEN.with_alpha(CELL_EMPTY_ALPHA)),
                            ));
                        }
                        r.spawn((TermTail(i), text("]   0%".into())));
                    });
                }
                let plain = |s: &str| {
                    (PromptText, Text::new(s), tf.clone(), TextColor(GREEN.with_alpha(0.0)))
                };
                let row = Node { align_items: AlignItems::Center, height: Val::Px(ROW_HEIGHT * size), ..default() };
                f.spawn((PromptRow, row, Visibility::Hidden)).with_children(|r| {
                    r.spawn(plain("REVIVE?... ("));
                    for (answer, letter, after) in [(Answer::Yes, "Y", "/"), (Answer::No, "N", ")")] {
                        // Поля для клика не двигают соседей: отступ наружу с обратным знаком.
                        let pad = HIT_PAD * ROW_HEIGHT * size;
                        r.spawn((
                            answer,
                            LetterAnim::default(),
                            RelativeCursorPosition::default(),
                            UiTransform::default(),
                            Node { padding: UiRect::all(Val::Px(pad)), margin: UiRect::axes(Val::Px(LETTER_GAP * size - pad), Val::Px(-pad)), ..default() },
                        ))
                        .with_children(|l| {
                            l.spawn((Text::new(letter), tf.clone(), TextColor(GREEN.with_alpha(0.0))));
                        });
                        r.spawn(plain(after));
                    }
                });
            });
            if let Some(font) = info {
                spawn_info(t, font, size);
            }
        });
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn terminal(
    mut commands: Commands,
    st: Res<DeathState>,
    window: Query<&Window, With<PrimaryWindow>>,
    font: Res<TermFont>,
    mut fonts: ResMut<Assets<Font>>,
    mut info_face: Local<Option<Handle<Font>>>,
    roots: Query<(Entity, &Layer)>,
    mut lines: Query<(&TermLine, &mut Visibility)>,
    mut borders: Query<&mut BorderColor, With<TermBorder>>,
    mut infos: Query<(&DeathInfo, &mut Text), Without<TermTail>>,
    mut cells: Query<(&TermCell, &mut BackgroundColor)>,
    mut tails: Query<(&TermTail, &mut Text)>,
    mut colors: Query<&mut TextColor, With<TermText>>,
) {
    let root = roots.iter().find(|(_, l)| **l == Layer::Terminal).map(|(e, _)| e);
    if !matches!(st.phase, DeathPhase::Terminal | DeathPhase::Prompt) {
        if let Some(e) = root {
            commands.entity(e).despawn();
        }
        return;
    }
    if root.is_none() {
        let width = window.single().map_or(1280.0, |w| w.width());
        let info = (!st.boot).then(|| info_face.get_or_insert_with(|| fonts.add(Font::from_bytes(INFO_FONT.to_vec()))).clone());
        spawn_terminal(&mut commands, font.0.clone(), terminal_font(width), labels(st.cause, st.boot), info);
        return;
    }
    let u = st.t - TERMINAL_AT + st.prompt;
    let boot = (u / BOOT).clamp(0.0, 1.0);
    for mut b in &mut borders {
        b.set_if_neq(BorderColor::all(GREEN.with_alpha(BORDER_ALPHA * boot)));
    }
    let tint = GREEN.with_alpha(flicker(u));
    let report = death_info(st.hit);
    for (i, mut text) in &mut infos {
        let want = typed(&report, i.0, u - INFO_AT);
        if text.0 != want {
            text.0 = want;
        }
    }
    for mut c in &mut colors {
        c.set_if_neq(TextColor(tint));
    }
    for (l, mut v) in &mut lines {
        v.set_if_neq(if line_progress(u, l.0).is_some() { Visibility::Inherited } else { Visibility::Hidden });
    }
    for (c, mut bg) in &mut cells {
        let full = (line_progress(u, c.0).unwrap_or(0.0) * CELLS as f32 + 1e-3) as usize > c.1;
        bg.set_if_neq(BackgroundColor(if full { tint } else { GREEN.with_alpha(CELL_EMPTY_ALPHA) }));
    }
    for (l, mut text) in &mut tails {
        let Some(p) = line_progress(u, l.0) else {
            continue;
        };
        let want = format!("] {:>3}%{}", (p * 100.0).floor() as u32, if p >= 1.0 { " OK" } else { "" });
        if text.0 != want {
            text.0 = want;
        }
    }
}

/// Отчёт о смерти в левом нижнем углу: печатается по буквам после первой строки терминала.
const INFO_AT: f32 = BOOT + 0.5;
const INFO_CHARS_PER_SEC: f32 = 42.0;
/// Размер в долях размера строк терминала.
const INFO_SIZE: f32 = 0.34;
const INFO_MIN_PX: f32 = 13.0;
/// Свой шрифт отчёта — Monocraft (OFL, assets/fonts): уже и мельче, чем строки терминала.
const INFO_FONT: &[u8] = include_bytes!("../assets/fonts/Monocraft.ttf");

/// Причина смерти по последнему урону, сухо и технически (в чате — свои сообщения, `net::deaths`). Терминал TWILIGHT всегда пишет по-английски.
fn cause_text(hit: Option<DamageCause>) -> &'static str {
    match hit {
        Some(DamageCause::Fall) => "fatal fall",
        Some(DamageCause::CaveIn | DamageCause::RamFish | DamageCause::Kevin | DamageCause::Player) => "impact trauma",
        Some(DamageCause::Suffocation | DamageCause::Sulfur) => "suffocation",
        // Этой строки в списке пользователя нет: «unknown» при голоде путало бы.
        Some(DamageCause::Starvation) => "starvation",
        Some(DamageCause::Hamster | DamageCause::Bee | DamageCause::OneShot | DamageCause::Other) | None => "unknown",
    }
}

fn death_info(hit: Option<DamageCause>) -> [String; 3] {
    [
        r"C:\Users\Brett\Twilight\audit".into(),
        format!("death reason - {}", cause_text(hit)),
        "initiating emergency protocol...".into(),
    ]
}

/// Что уже напечатано в строке `i` через `t` секунд; у последней — мигающий курсор.
fn typed(lines: &[String; 3], i: usize, t: f32) -> String {
    let before: usize = lines[..i].iter().map(|l| l.len() + 10).sum();
    let n = (t * INFO_CHARS_PER_SEC - before as f32).max(0.0) as usize;
    let line = &lines[i];
    let mut out = line[..n.min(line.len())].to_string();
    let typing = n > 0 && n < line.len();
    if typing || (i == 2 && n > 0 && (t * 1.8).fract() < 0.5) {
        out.push('_');
    }
    out
}

fn spawn_info(t: &mut ChildSpawnerCommands, face: Handle<Font>, size: f32) {
    let px = (size * INFO_SIZE).max(INFO_MIN_PX).round();
    t.spawn((
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(BORDER_INSET + BORDER_WIDTH + PADDING),
            bottom: Val::Px(BORDER_INSET + BORDER_WIDTH + PADDING * 0.5),
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(px * 0.3),
            ..default()
        },
        Pickable::IGNORE,
    ))
    .with_children(|b| {
        for i in 0..3 {
            b.spawn((
                DeathInfo(i),
                crate::lang::Verbatim,
                Text::new(""),
                TextFont { font: face.clone().into(), font_size: px.into(), ..default() },
                TextColor(GREEN.with_alpha([0.55, 0.95, 0.7][i])),
                // Высота строки не зависит от текста: соседи не прыгают при печати.
                Node { height: Val::Px(px * 1.25), ..default() },
            ));
        }
    });
}

/// Мерцание текста терминала (`u` — секунды с его начала): дрожь яркости каждый шаг,
/// медленная волна и редкие провалы.
fn flicker(u: f32) -> f32 {
    let step = (u / FLICKER_SECS).floor();
    let rnd = |s: f32| ((step * 12.9898 + s * 78.233).sin() * 43758.547).fract().abs();
    let wave = 0.5 + 0.5 * (u * std::f32::consts::TAU * 0.7).sin();
    if rnd(1.0) < FLICKER_DIP_CHANCE {
        return FLICKER_DIP + 0.15 * rnd(2.0);
    }
    1.0 - FLICKER * (0.6 * rnd(0.0) + 0.4 * wave)
}

/// Строка REVIVE?... (Y/N): появление и рост букв под мышью.
#[allow(clippy::type_complexity)]
fn letters(
    time: Res<Time<Virtual>>,
    st: Res<DeathState>,
    mut rows: Query<&mut Visibility, With<PromptRow>>,
    cursor: Query<(&Answer, &RelativeCursorPosition)>,
    mut q: Query<(&Answer, &mut LetterAnim, &mut UiTransform, &Children)>,
    mut texts: Query<&mut TextColor, With<PromptText>>,
    mut colors: Query<&mut TextColor, Without<PromptText>>,
) {
    let on = st.asking();
    for mut v in &mut rows {
        v.set_if_neq(if on { Visibility::Inherited } else { Visibility::Hidden });
    }
    if !on {
        return;
    }
    let alpha = (st.prompt / PROMPT_FADE).clamp(0.0, 1.0) * flicker(st.t - TERMINAL_AT + st.prompt);
    for mut c in &mut texts {
        c.set_if_neq(TextColor(GREEN.with_alpha(alpha)));
    }
    let over = hovered(&cursor);
    let (a, b) = (GREEN.to_srgba(), BRIGHT.to_srgba());
    for (answer, mut anim, mut tf, kids) in &mut q {
        let to = (over == Some(*answer)) as u8 as f32;
        anim.aim(to);
        anim.t += time.delta_secs();
        let v = anim.value();
        let scale = Vec2::splat(1.0 + (HOVER_SCALE - 1.0) * v);
        if tf.scale != scale {
            tf.scale = scale;
        }
        let mix = |x: f32, y: f32| x + (y - x) * v;
        for c in kids.iter() {
            if let Ok(mut col) = colors.get_mut(c) {
                col.set_if_neq(TextColor(Color::srgba(mix(a.red, b.red), mix(a.green, b.green), mix(a.blue, b.blue), alpha)));
            }
        }
    }
}

// ---------- Метка места смерти ----------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DeathWaypoint {
    pub pos: Vec3,
    pub color: Color,
}

/// Метка (одна). Место сохраняется в save.rs, цвет после загрузки новый.
#[derive(Resource, Default, Debug)]
pub struct BeaconSpot(pub Option<DeathWaypoint>);

impl BeaconSpot {
    pub fn clear(&mut self) {
        self.0 = None;
    }
}

pub fn saved_beacon(world: &World) -> Vec<Vec3> {
    world.get_resource::<BeaconSpot>().and_then(|b| b.0).map(|w| w.pos).into_iter().collect()
}

pub fn restore_beacon(world: &mut World, spots: Vec<Vec3>) {
    if let Some(mut b) = world.get_resource_mut::<BeaconSpot>() {
        b.0 = spots.last().map(|p| DeathWaypoint { pos: *p, color: vibrant(time_seed()) });
    }
}

fn time_seed() -> u64 {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64);
    t.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1
}

/// Случайный яркий цвет.
fn vibrant(mut seed: u64) -> Color {
    let mut unit = || (xorshift(&mut seed) >> 40) as f32 / (1u64 << 24) as f32;
    let (h, s) = (unit() * 360.0, 0.85 + unit() * 0.15);
    Color::from(Color::hsv(h, s, 1.0).to_srgba())
}

fn reached(player: Vec3, pos: Vec3) -> bool {
    player.distance(pos) < WAYPOINT_REMOVE
}

fn distance_text(m: f32) -> String {
    let whole = m.round() as i64;
    if whole >= 1000 { format!("{:.1}km", whole as f32 / 1000.0) } else { format!("{whole}m") }
}

/// Знаки 5x7, строка — 5 бит слева направо.
pub(crate) fn glyph(c: char) -> [u8; 7] {
    match c {
        '0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b01000, 0b11111],
        '3' => [0b11111, 0b00010, 0b00100, 0b00010, 0b00001, 0b10001, 0b01110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
        'm' => [0b00000, 0b00000, 0b11010, 0b10101, 0b10101, 0b10101, 0b10101],
        'k' => [0b10000, 0b10000, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010],
        '.' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b01100],
        'D' => [0b11110, 0b11011, 0b11011, 0b11011, 0b11011, 0b11011, 0b11110],
        // Жирная, как D: значок «E» у предметов мира (раньше буквы не было — значок был пустой).
        'E' => [0b11111, 0b11000, 0b11000, 0b11110, 0b11000, 0b11000, 0b11111],
        _ => [0; 7],
    }
}

/// Картинка в памяти: ширина, высота, пиксели.
pub(crate) struct Art {
    w: usize,
    h: usize,
    px: Vec<[u8; 4]>,
}

impl Art {
    fn new(w: usize, h: usize) -> Self {
        Art { w, h, px: vec![[0; 4]; w * h] }
    }

    #[cfg(test)]
    fn get(&self, x: usize, y: usize) -> [u8; 4] {
        self.px[y * self.w + x]
    }

    fn set(&mut self, x: usize, y: usize, c: [u8; 4]) {
        if x < self.w && y < self.h {
            self.px[y * self.w + x] = c;
        }
    }

    /// Знак с тёмной тенью вправо-вниз.
    fn glyph(&mut self, c: char, x: usize, y: usize) {
        let rows = glyph(c);
        for (off, color) in [(1, DARK), (0, WHITE)] {
            for (j, row) in rows.iter().enumerate() {
                for i in (0..5).filter(|i| row >> (4 - i) & 1 == 1) {
                    self.set(x + i + off, y + j + off, color);
                }
            }
        }
    }

    pub(crate) fn image(self) -> Image {
        pixel_image(self.w as u32, self.h as u32, self.px.concat())
    }
}

/// Внутри ли значка: квадрат 11x11 и остриё вниз из четырёх рядов (7, 5, 3, 1).
fn in_badge(x: i32, y: i32) -> bool {
    match y {
        0..11 => (0..11).contains(&x),
        11..15 => (y - 9..20 - y).contains(&x),
        _ => false,
    }
}

/// Значок клавиши (как метка смерти, с буквой `c`): индикатор «можно нажать» у предметов мира.
pub(crate) fn key_badge(c: char) -> Image {
    badge(BADGE_COLOR, WHITE, glyph(c).map(|r| r << 1), true, false).image()
}

/// Рисунок значка паузы: стрелочка влево (плей/пауза), остриё слева, центр тяжести посередине.
pub(crate) const PAUSE_MARK: [u8; 7] = [0b0000100, 0b0001100, 0b0011100, 0b0111100, 0b0011100, 0b0001100, 0b0000100];

/// Значок паузы над другим игроком (мультиплеер): как значок «E», но со стрелочкой.
pub(crate) fn pause_badge() -> Image {
    badge(BADGE_COLOR, WHITE, PAUSE_MARK, true, false).image()
}

/// Размер значка клавиши: картинка в пикселях и острие (низ посередине).
pub(crate) const KEY_BADGE: (f32, f32) = (BADGE_W as f32, BADGE_H as f32);

/// Целый масштаб значка клавиши: как у метки смерти, не меньше 2 (на ступень меньше был почти не виден).
pub(crate) fn key_badge_scale(h: f32) -> f32 {
    mark_scale(h).max(2.0)
}

/// Чёрный значок с белой буквой D точно посередине квадрата.
fn badge_art() -> Art {
    badge(BADGE_COLOR, WHITE, glyph('D').map(|r| r << 1), true, false)
}

/// Значок: квадрат 11x11 цвета `fill` с рисунком 7x7 посередине (7 бит в строке).
/// `tip` — остриё вниз, `outline` — тёмная обводка в пиксель вокруг (картинка шире на 2).
pub(crate) fn badge(fill: [u8; 4], mark: [u8; 4], rows: [u8; 7], tip: bool, outline: bool) -> Art {
    let pad = outline as usize;
    let h = if tip { BADGE_H } else { BADGE_W };
    let body = |x: i32, y: i32| y < h as i32 && in_badge(x, y);
    let mut art = Art::new(BADGE_W + pad * 2, h + pad * 2);
    for y in 0..art.h {
        for x in 0..art.w {
            let (bx, by) = (x as i32 - pad as i32, y as i32 - pad as i32);
            if body(bx, by) {
                art.set(x, y, fill);
            } else if outline && (-1..=1).any(|dy| (-1..=1).any(|dx| body(bx + dx, by + dy))) {
                art.set(x, y, DARK);
            }
        }
    }
    for (j, row) in rows.iter().enumerate() {
        for i in (0..7).filter(|i| row >> (6 - i) & 1 == 1) {
            art.set(pad + 2 + i, pad + 2 + j, mark);
        }
    }
    art
}

fn label_art(text: &str) -> Art {
    let mut art = Art::new(text.chars().count() * 6, 8);
    for (i, c) in text.chars().enumerate() {
        art.glyph(c, i * 6, 0);
    }
    art
}

/// Целый масштаб пикселей значка на экране высотой `h` физических точек.
fn mark_scale(h: f32) -> f32 {
    (MARK_SCALE * h / 1080.0).round().max(MARK_SCALE_MIN)
}

/// Левый верхний угол метки. `seen` — точка на экране, если она перед камерой; `local` — точка
/// в осях камеры (сзади z > 0); `tip` — остриё внутри метки.
fn place_mark(seen: Option<Vec2>, local: Vec3, win: Vec2, size: Vec2, tip: Vec2) -> Vec2 {
    if let Some(p) = seen
        && p.cmpge(Vec2::ZERO).all()
        && p.cmple(win).all()
    {
        return p - tip;
    }
    // За краем или сзади: направление в осях камеры (оно верно и сзади, где проекция зеркальна).
    let mut dir = Vec2::new(local.x, -local.y);
    if local.z > 0.0 && dir.length() < 0.05 * local.z {
        dir = Vec2::Y;
    }
    let dir = dir.normalize_or(Vec2::Y);
    let half = win * 0.5 - MARK_MARGIN;
    let p = win * 0.5 + dir * (half.x / dir.x.abs().max(1e-4)).min(half.y / dir.y.abs().max(1e-4));
    let max = (win - size - MARK_MARGIN).max(Vec2::splat(MARK_MARGIN));
    (p - tip).clamp(Vec2::splat(MARK_MARGIN), max)
}

#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub struct BeaconMaterial {
    #[uniform(0)]
    pub tint: Vec4,
}

impl Material for BeaconMaterial {
    fn fragment_shader() -> ShaderRef {
        "shaders/beacon.wesl".into()
    }
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }
    /// Последним из прозрачного: вода и листва его не перекрывают.
    fn depth_bias(&self) -> f32 {
        100_000.0
    }
    fn enable_prepass() -> bool {
        false
    }
    fn enable_shadows() -> bool {
        false
    }
    /// Глубина проверяется как обычно: стены и земля луч закрывают (правка 2026-12-15).
    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

#[derive(Component)]
struct Beam;

#[derive(Component)]
struct Mark {
    text: String,
    age: f32,
}

#[derive(Component)]
struct MarkBadge;

#[derive(Component)]
struct MarkLabel;

#[allow(clippy::type_complexity)]
fn waypoint_sync(
    mut commands: Commands,
    spots: Res<BeaconSpot>,
    parts: Query<Entity, Or<(With<Beam>, With<Mark>)>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<BeaconMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut shown: Local<Option<DeathWaypoint>>,
) {
    if *shown == spots.0 {
        return;
    }
    *shown = spots.0;
    for e in &parts {
        commands.entity(e).despawn();
    }
    let Some(w) = spots.0 else {
        return;
    };
    commands.spawn((
        Beam,
        Mesh3d(meshes.add(Rectangle::new(1.0, 1.0))),
        MeshMaterial3d(mats.add(BeaconMaterial { tint: w.color.to_linear().to_vec4() })),
        Transform::from_translation(w.pos + Vec3::Y * BEAM_HEIGHT * 0.5),
        NotShadowCaster,
        NoFrustumCulling,
        Visibility::Hidden,
    ));
    let part = || Node { position_type: PositionType::Absolute, ..default() };
    commands
        .spawn((
            Mark { text: String::new(), age: 0.0 },
            part(),
            UiTransform::default(),
            GlobalZIndex(MARK_Z),
            Pickable::IGNORE,
            Visibility::Hidden,
        ))
        .with_children(|m| {
            m.spawn((MarkBadge, part(), ImageNode::new(images.add(badge_art().image())), Pickable::IGNORE));
            m.spawn((MarkLabel, part(), ImageNode::default(), Pickable::IGNORE));
        });
}

/// Столб повёрнут к камере вокруг вертикали; издалека не тоньше полутора пикселей кадра.
fn waypoint_beam(
    st: Res<DeathState>,
    screen: Res<Screen>,
    mut spots: ResMut<BeaconSpot>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    player: Query<&Transform, (With<Player>, Without<Beam>)>,
    mut beams: Query<(&mut Transform, &mut Visibility), With<Beam>>,
) {
    let (Some(w), Ok(cam), Ok(ptf)) = (spots.0, camera.single(), player.single()) else {
        return;
    };
    if st.alive() && *screen == Screen::Playing && reached(ptf.translation, w.pos) {
        spots.clear();
    }
    let px = 1.309 / crate::pixel::size().y.max(1) as f32;
    let flat = (cam.translation() - w.pos).xz();
    for (mut tf, mut vis) in &mut beams {
        vis.set_if_neq(if st.alive() { Visibility::Inherited } else { Visibility::Hidden });
        *tf = Transform::from_translation(w.pos + Vec3::Y * BEAM_HEIGHT * 0.5)
            .with_rotation(Quat::from_rotation_y(flat.x.atan2(flat.y)))
            .with_scale(Vec3::new(BEAM_WIDTH.max(flat.length() * px * 1.5), BEAM_HEIGHT, 1.0));
    }
}

/// Луч-маяк временной метки (метка /locate): цвета метки, тот же, что у точки смерти.
/// Просьба 2026-12-04. Гаснет рядом с меткой и пропадает вместе с ней.
#[derive(Component)]
struct TempBeam(u32);

#[allow(clippy::type_complexity)]
fn temp_beams(
    mut commands: Commands,
    points: Res<crate::map::waypoints::Waypoints>,
    st: Res<DeathState>,
    screen: Res<Screen>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    mut beams: Query<(Entity, &TempBeam, &mut Transform, &mut Visibility)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<BeaconMaterial>>,
) {
    use crate::map::waypoints::Kind;
    let marks: Vec<&crate::map::waypoints::Waypoint> = points.0.iter().filter(|w| w.kind == Kind::Locate && w.visible).collect();
    for (e, b, _, _) in &beams {
        if !marks.iter().any(|w| w.id == b.0) {
            commands.entity(e).despawn();
        }
    }
    for w in &marks {
        if !beams.iter().any(|(_, b, _, _)| b.0 == w.id) {
            let c = Color::srgb_u8(w.color[0], w.color[1], w.color[2]);
            commands.spawn((
                TempBeam(w.id),
                Mesh3d(meshes.add(Rectangle::new(1.0, 1.0))),
                MeshMaterial3d(mats.add(BeaconMaterial { tint: c.to_linear().to_vec4().with_w(0.5) })),
                Transform::from_translation(w.pos + Vec3::Y * BEAM_HEIGHT * 0.5),
                NotShadowCaster,
                NoFrustumCulling,
                Visibility::Hidden,
            ));
        }
    }
    let Ok(cam) = camera.single() else { return };
    let px = 1.309 / crate::pixel::size().y.max(1) as f32;
    for (_, b, mut tf, mut vis) in &mut beams {
        let Some(w) = marks.iter().find(|w| w.id == b.0) else { continue };
        let flat = (cam.translation() - w.pos).xz();
        // Видно только поблизости: не через всю карту (дальше ведут стрелка и карта).
        let shown = (6.0..LOCATE_BEAM_RANGE).contains(&flat.length());
        vis.set_if_neq(if st.alive() && *screen == Screen::Playing && shown { Visibility::Inherited } else { Visibility::Hidden });
        *tf = Transform::from_translation(w.pos + Vec3::Y * BEAM_HEIGHT * 0.5)
            .with_rotation(Quat::from_rotation_y(flat.x.atan2(flat.y)))
            .with_scale(Vec3::new((BEAM_WIDTH * 2.5).max(flat.length() * px * 1.5).min(1.5), BEAM_HEIGHT, 1.0));
    }
}

fn ease_out_back(x: f32) -> f32 {
    let (c, x) = (1.70158, x.clamp(0.0, 1.0) - 1.0);
    1.0 + (c + 1.0) * x * x * x + c * x * x
}

/// Значок с буквой D и расстоянием: остриё на точке смерти, за экраном — у края.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn waypoint_mark(
    time: Res<Time<Virtual>>,
    st: Res<DeathState>,
    (screen, ui, spots): (Res<Screen>, Res<crate::inventory::InventoryUi>, Res<BeaconSpot>),
    window: Query<&Window, With<PrimaryWindow>>,
    camera: Query<(&Camera, &GlobalTransform), With<PlayerCamera>>,
    player: Query<&Transform, With<Player>>,
    mut images: ResMut<Assets<Image>>,
    mut marks: Query<(&mut Mark, &mut Node, &mut UiTransform, &mut Visibility), (Without<MarkBadge>, Without<MarkLabel>)>,
    mut badges: Query<&mut Node, (With<MarkBadge>, Without<MarkLabel>)>,
    mut labels: Query<(&mut Node, &mut ImageNode), With<MarkLabel>>,
) {
    let (Some(w), Ok(window), Ok((cam, cam_tf)), Ok(ptf)) = (spots.0, window.single(), camera.single(), player.single()) else {
        return;
    };
    let on = st.alive() && *screen == Screen::Playing && !ui.open;
    for (mut mark, mut node, mut tf, mut vis) in &mut marks {
        vis.set_if_neq(if on { Visibility::Inherited } else { Visibility::Hidden });
        if !on {
            continue;
        }
        let text = distance_text(ptf.translation.distance(w.pos));
        let redraw = mark.text != text;
        // Точек интерфейса на пиксель значка: в физических точках масштаб целый.
        let sf = window.scale_factor();
        let k = mark_scale(window.physical_height() as f32) / sf;
        let label_w = (text.chars().count() * 6) as f32;
        let width = label_w.max(BADGE_W as f32);
        let size = Vec2::new(width, (BADGE_H + 1 + 8) as f32) * k;
        let tip = Vec2::new(((width - BADGE_W as f32) * 0.5).round() + BADGE_W as f32 * 0.5, BADGE_H as f32) * k;
        for mut b in &mut badges {
            b.left = Val::Px(((width - BADGE_W as f32) * 0.5).round() * k);
            b.top = Val::Px(0.0);
            b.width = Val::Px(BADGE_W as f32 * k);
            b.height = Val::Px(BADGE_H as f32 * k);
        }
        for (mut l, mut img) in &mut labels {
            l.left = Val::Px((tip.x / k - label_w * 0.5).round() * k);
            l.top = Val::Px((BADGE_H + 1) as f32 * k);
            l.width = Val::Px(label_w * k);
            l.height = Val::Px(8.0 * k);
            if redraw {
                img.image = images.add(label_art(&text).image());
            }
        }
        if redraw {
            mark.text = text;
        }
        let target = w.pos + Vec3::Y * MARK_UP;
        let local = cam_tf.affine().inverse().transform_point3(target);
        let seen = if local.z < 0.0 { crate::inventory::ui::to_screen(window, cam, cam_tf, target) } else { None };
        let win = Vec2::new(window.width(), window.height());
        let at = (place_mark(seen, local, win, size, tip) * sf).round() / sf;
        node.left = Val::Px(at.x);
        node.top = Val::Px(at.y);
        node.width = Val::Px(size.x);
        node.height = Val::Px(size.y);
        // Появление: 0.5 → 1 с перелётом, в конце ровно целый масштаб.
        mark.age += time.delta_secs();
        let scale = Vec2::splat(if mark.age < MARK_POP { 0.5 + 0.5 * ease_out_back(mark.age / MARK_POP) } else { 1.0 });
        if tf.scale != scale {
            tf.scale = scale;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rockfall_impact_is_black_white_black() {
        let r = DeathCause::Rockfall;
        assert!(!impact_white(0.0, r, false), "сначала чёрное");
        assert!(impact_white(IMPACT_AT + 0.01, r, false), "потом белое");
        assert!(!impact_white(IMPACT_AT + IMPACT_WHITE + 0.01, r, false), "и снова чёрное");
        assert!(IMPACT_AT + IMPACT_WHITE < TERMINAL_AT, "до терминала");
        assert!(impact_white(IMPACT_AT + 0.01, DeathCause::Fall, false), "падение — так же");
        assert!(!impact_white(IMPACT_AT + 0.01, DeathCause::Hunger, false), "другие смерти без кадра");
        assert!(!impact_white(IMPACT_AT + 0.01, r, true), "не при создании мира");
    }

    #[test]
    fn easings_hit_ends_and_grow() {
        for f in [ease_out_quad, ease_out_cubic] {
            assert_eq!(f(-1.0), 0.0);
            assert_eq!(f(0.0), 0.0);
            assert_eq!(f(1.0), 1.0);
            assert_eq!(f(2.0), 1.0);
            assert!((1..=100).all(|i| f(i as f32 / 100.0) >= f((i - 1) as f32 / 100.0)));
        }
        assert!(ease_out_quad(0.5) > 0.5 && ease_out_cubic(0.5) > ease_out_quad(0.5));
    }

    #[test]
    fn phases_follow_the_timeline() {
        use DeathPhase::*;
        for (t, p) in [(0.0, Black), (0.59, Black), (0.61, Terminal), (6.39, Terminal), (6.41, Flash), (6.53, WakeUp), (7.99, WakeUp), (8.01, Alive)] {
            assert_eq!(phase_at(t), p, "{t}");
        }
    }

    fn died() -> DeathState {
        let mut st = DeathState::default();
        assert!(st.begin(DeathCause::Fall));
        st
    }

    /// Шаг как в игре; нажатия только в этом кадре.
    fn frame(st: &mut DeathState, k: Pressed) -> Option<Answer> {
        let a = st.decide(k);
        if a.is_none() {
            st.advance(1.0 / 60.0);
        }
        a
    }

    fn run(st: &mut DeathState, secs: f32) -> Option<Answer> {
        (0..(secs * 60.0) as usize).find_map(|_| frame(st, Pressed::default()))
    }

    const Y: Pressed = Pressed { y: true, n: false, yes: true, no: false };
    const N: Pressed = Pressed { y: false, n: true, yes: false, no: true };
    const ENTER: Pressed = Pressed { y: false, n: false, yes: true, no: false };
    const ESC: Pressed = Pressed { y: false, n: false, yes: false, no: true };
    const BOTH: Pressed = Pressed { y: true, n: true, yes: true, no: true };

    #[test]
    fn death_fires_once_and_waits_for_the_answer() {
        let mut st = died();
        assert!(!st.begin(DeathCause::Hunger));
        assert_eq!(st.cause, DeathCause::Fall);
        assert_eq!(run(&mut st, 60.0), None);
        assert_eq!(st.phase, DeathPhase::Prompt);
        assert_eq!(frame(&mut st, Y), Some(Answer::Yes));
        assert_eq!(st.phase, DeathPhase::Flash);
        assert_eq!(flash_alpha(st.view_t()), 1.0);
        // Второго ответа нет, дальше прежнее пробуждение.
        assert_eq!(frame(&mut st, N), None);
        assert_eq!(run(&mut st, WAKE + 0.1), None);
        assert!(st.alive());
        assert!(st.begin(DeathCause::Drowning));
    }

    #[test]
    fn prompt_shows_no_flash_before_the_answer() {
        let mut st = died();
        run(&mut st, 8.0);
        assert_eq!(flash_alpha(st.view_t()), 0.0);
        assert_eq!(black_alpha(st.view_t()), 1.0);
        assert!(st.blocks_pause());
        frame(&mut st, Y);
        assert!(!st.blocks_pause());
    }

    #[test]
    fn live_keys_wait_until_the_prompt_is_armed() {
        let mut st = died();
        while st.phase != DeathPhase::Prompt {
            frame(&mut st, Pressed::default());
        }
        while st.prompt < PROMPT_FADE + PROMPT_ARM - 0.02 {
            assert_eq!(frame(&mut st, BOTH), None);
            assert_eq!(st.stored, None);
        }
        // Удерживаемая клавиша новых нажатий не даёт.
        assert_eq!(run(&mut st, 1.0), None);
        assert_eq!(frame(&mut st, BOTH), Some(Answer::Yes));
        let mut st = died();
        run(&mut st, 8.0);
        assert_eq!(frame(&mut st, ESC), Some(Answer::No));
        assert_eq!(st.phase, DeathPhase::Prompt, "до меню экран чёрный");
    }

    #[test]
    fn early_letters_are_remembered_and_the_last_wins() {
        for (first, second, want) in [(Y, N, Answer::No), (N, Y, Answer::Yes), (N, BOTH, Answer::Yes)] {
            let mut st = died();
            run(&mut st, 0.3);
            frame(&mut st, first);
            run(&mut st, 3.0);
            frame(&mut st, second);
            assert!(st.edge > 0.0, "вспышка по краям");
            let mut done = None;
            while done.is_none() {
                done = frame(&mut st, Pressed::default());
                assert!(st.phase != DeathPhase::Prompt, "вопрос не появляется");
            }
            assert_eq!(done, Some(want));
            if want == Answer::No {
                assert!(st.t >= LINES_DONE && st.t < LINES_DONE + 0.05);
                run(&mut st, 2.0);
                assert_eq!(st.phase, DeathPhase::Terminal, "ждёт меню");
            }
        }
    }

    #[test]
    fn hunger_and_drowning_fade_to_black() {
        let mut st = DeathState::default();
        assert!(st.begin(DeathCause::Hunger));
        assert_eq!(black_alpha(st.view_t()), 0.0);
        assert_eq!(st.viewmodel_raise(), 1.0);
        let mut last = 0.0;
        while st.t < 0.0 {
            let a = black_alpha(st.view_t());
            assert!(a >= last && st.phase == DeathPhase::Black);
            last = a;
            frame(&mut st, Pressed::default());
        }
        assert!(last > 0.9);
        assert_eq!(black_alpha(0.0), 1.0);
        assert_eq!(black_alpha(died().view_t()), 1.0, "остальные — мгновенно");
    }

    #[test]
    fn drowned_body_rises_while_the_screen_fades() {
        let mut st = DeathState::default();
        assert!(st.begin(DeathCause::Drowning));
        st.float(Vec3::ZERO);
        assert_eq!((st.t, st.phase), (-FLOAT_FADE, DeathPhase::Black));
        assert_eq!(black_alpha(st.view_t()), 0.0);
        assert_eq!(st.float_offset(), (0.0, 0.0, 0.0));
        st.afloat.as_mut().unwrap().1.y = 1.0;
        st.t = -0.1;
        let (y, pitch, roll) = st.float_offset();
        assert!(y == 1.0 && pitch > 0.4 && roll > 0.1);
        assert!(black_alpha(st.view_t()) > 0.9);
        // Экран чёрный — камера на месте, терминал идёт как обычно.
        st.t = 0.0;
        assert_eq!(st.float_offset(), (0.0, 0.0, 0.0));
        // Мгновенная смерть не всплывает.
        let mut st = DeathState::default();
        st.begin(DeathCause::Kevin);
        st.float(Vec3::ZERO);
        assert!(st.afloat.is_none() && st.t == 0.0);
    }

    #[test]
    fn screen_dissolves_from_the_edges() {
        let (w, h) = DISSOLVE;
        let sum = |k: f32| (0..w * h).map(|i| dissolve_alpha(i % w, i / w, k)).sum::<f32>() / (w * h) as f32;
        assert_eq!(sum(0.0), 0.0);
        assert_eq!(sum(1.0), 1.0, "к концу чёрное целиком");
        assert!((1..10).all(|i| sum(i as f32 / 10.0) >= sum((i - 1) as f32 / 10.0)));
        assert!(dissolve_alpha(0, 0, 0.45) == 1.0 && dissolve_alpha(w / 2, h / 2, 0.45) == 0.0);
    }

    #[test]
    fn only_letters_after_death_count_early() {
        let mut st = died();
        // Кадр самой смерти не считается.
        frame(&mut st, N);
        assert_eq!(st.stored, None);
        run(&mut st, 1.0);
        frame(&mut st, ENTER);
        frame(&mut st, ESC);
        assert_eq!(st.stored, None);
    }

    #[test]
    fn letter_grows_and_retargets_without_a_jump() {
        let mut a = LetterAnim::default();
        a.aim(1.0);
        assert_eq!(a.value(), 0.0);
        a.t = HOVER_SECS * 0.5;
        let mid = a.value();
        a.aim(0.0);
        assert!((a.value() - mid).abs() < 1e-6 && mid > 0.5);
        a.t = HOVER_SECS;
        assert_eq!(a.value(), 0.0);
    }

    #[test]
    fn hamster_death_has_its_own_first_line() {
        assert_eq!(DeathCause::from_damage(DamageCause::Hamster), DeathCause::Hamster);
        assert_eq!(DeathCause::Hamster.damage(), DamageCause::Hamster);
        assert!(!DeathCause::Hamster.gradual(), "мгновенно, как Кевин");
        let l = labels(DeathCause::Hamster, false);
        assert_ne!(l[0], LABELS[0]);
        assert_eq!((l[1], l[2]), (LABELS[0], LABELS[2]), "дальше обычное возрождение");
        assert_eq!(labels(DeathCause::Kevin, false), LABELS);
        assert_eq!(labels(DeathCause::Hamster, true), BOOT_LABELS);
        // Имя строки с пробелом и «[» — не длиннее самой длинной (LONGEST).
        for s in [BOOT_LABELS, LABELS, HAMSTER_LABELS].concat() {
            assert!(s.chars().count() + 2 <= 24, "{s}");
        }
    }

    #[test]
    fn terminal_text_fits() {
        for w in [1280.0, 1920.0] {
            let f = terminal_font(w);
            assert!(LONGEST * GLYPH * f <= w - 2.0 * (BORDER_INSET + BORDER_WIDTH + PADDING));
            // Четыре строки в рамке 720 точек.
            assert!(f * (4.0 * ROW_HEIGHT + 3.0 * ROW_GAP) < 720.0 - 2.0 * (BORDER_INSET + BORDER_WIDTH + PADDING));
        }
    }

    #[test]
    fn dip_peaks_fast_and_returns_to_zero() {
        let mut fx = FallImpactState::default();
        fx.start(20.0, 100.0, 7);
        assert!((fx.k - 0.6).abs() < 1e-5);
        assert_eq!(impact_strength(1.0, 100.0), IMPACT_MIN);
        assert_eq!(impact_strength(90.0, 100.0), 1.0);
        assert_eq!(fx.offset(), (Vec3::ZERO, Vec3::ZERO));
        assert!((dip_at(DIP_IN, fx.from, fx.peak) - fx.peak).length() < 1e-6);
        assert!((fx.peak.x - DIP * 0.6).abs() < 1e-6);
        assert!(dip_at(DIP_IN + DIP_BACK, fx.from, fx.peak).length() == 0.0);
        let mut last = f32::MAX;
        for i in 0..=400 {
            let d = dip_at(DIP_IN + DIP_BACK * i as f32 / 400.0, fx.from, fx.peak).length();
            assert!(d <= last + 1e-6 && d <= fx.peak.length() + 1e-6);
            last = d;
        }
        // Второе приземление — с текущего места.
        fx.advance(0.5);
        let now = fx.dip();
        fx.start(80.0, 100.0, 9);
        assert!((fx.dip() - now).length() < 1e-6);
        fx.advance(DIP_IN + DIP_BACK);
        assert_eq!(fx.offset(), (Vec3::ZERO, Vec3::ZERO));
    }

    #[test]
    fn shake_starts_and_ends_at_zero() {
        assert_eq!(shake_noise(0.0, 5, 1), 0.0);
        assert_eq!(shake_envelope(SHAKE_SECS), 0.0);
        assert_eq!(shake_envelope(9.0), 0.0);
        assert!((0..300).all(|i| shake_noise(i as f32 * 0.001, 5, 2).abs() <= 1.0));
        assert!((0..300).any(|i| shake_noise(i as f32 * 0.001, 5, 2).abs() > 0.2));
    }

    #[test]
    fn colors_are_vibrant() {
        for i in 1..500u64 {
            let c = vibrant(i.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1).to_srgba();
            let (hi, lo) = (c.red.max(c.green).max(c.blue), c.red.min(c.green).min(c.blue));
            assert!((hi - 1.0).abs() < 1e-3 && (-1e-3..=0.151).contains(&lo), "{c:?}");
        }
    }

    #[test]
    fn badge_and_label_pixels() {
        let a = badge_art();
        assert_eq!((a.w, a.h), (11, 15));
        assert_eq!((a.get(0, 0), a.get(5, 14)), (BADGE_COLOR, BADGE_COLOR));
        assert_eq!((a.get(0, 14), a.get(1, 11)), ([0; 4], [0; 4]));
        assert_eq!(a.get(3, 2), WHITE, "D");
        assert!(a.px.iter().all(|p| [[0; 4], BADGE_COLOR, WHITE].contains(p)), "только чёрный и белый");
        let l = label_art("42m");
        assert_eq!((l.w, l.h), (18, 8));
        assert_eq!(l.get(3, 0), WHITE);
        assert_eq!(l.get(4, 1), DARK);
        assert_eq!(l.get(0, 0), [0; 4]);
        assert_eq!(l.image().width(), 18);
    }

    #[test]
    fn mark_stays_on_screen() {
        let (win, size, tip) = (Vec2::new(1280.0, 720.0), Vec2::new(60.0, 75.0), Vec2::new(30.0, 48.0));
        let at = |seen: Option<Vec2>, local: Vec3| place_mark(seen, local, win, size, tip);
        assert_eq!(at(Some(Vec2::new(300.0, 200.0)), Vec3::NEG_Z), Vec2::new(270.0, 152.0));
        for (local, check) in [
            (Vec3::new(-50.0, 0.0, -1.0), Vec2::new(-1.0, 0.0)),
            (Vec3::new(50.0, 0.0, -1.0), Vec2::new(1.0, 0.0)),
            (Vec3::new(0.0, 50.0, -1.0), Vec2::new(0.0, -1.0)),
            (Vec3::new(0.0, -50.0, -1.0), Vec2::new(0.0, 1.0)),
            (Vec3::new(50.0, 0.0, 30.0), Vec2::new(1.0, 0.0)),
            (Vec3::new(0.0, 0.0, 30.0), Vec2::new(0.0, 1.0)),
        ] {
            let p = at(None, local);
            assert!(p.cmpge(Vec2::splat(MARK_MARGIN)).all() && (p + size).cmple(win - MARK_MARGIN).all(), "{local} {p}");
            assert!((p + tip - win * 0.5).dot(check) > 100.0, "{local} {p}");
        }
        assert_eq!((mark_scale(1080.0), mark_scale(720.0), mark_scale(2160.0)), (3.0, 2.0, 6.0));
    }

    #[test]
    fn distances_and_removal() {
        assert_eq!(distance_text(41.6), "42m");
        assert_eq!(distance_text(999.4), "999m");
        assert_eq!(distance_text(1234.0), "1.2km");
        assert!(reached(Vec3::ZERO, Vec3::new(0.0, 2.9, 0.0)));
        assert!(!reached(Vec3::ZERO, Vec3::new(0.0, 3.1, 0.0)));
        assert_eq!((ease_in_out_cubic(0.0), ease_in_out_cubic(0.5), ease_in_out_cubic(1.0)), (0.0, 0.5, 1.0));
        assert!((ease_out_back(1.0) - 1.0).abs() < 1e-6 && ease_out_back(0.0).abs() < 1e-5);
    }

    #[test]
    fn black_is_instant_and_camera_waits_for_the_flash() {
        assert_eq!(black_alpha(0.0), 1.0);
        assert_eq!(black_alpha(FLASH_AT), 1.0);
        assert_eq!(black_alpha(FLASH_AT + WAKE_BLACK), 0.0);
        assert_eq!(camera_offset(FLASH_AT - 0.01), (0.0, 0.0));
        assert!((camera_offset(FLASH_AT).0 - WAKE_DROP).abs() < 1e-6);
        assert_eq!(camera_offset(END_AT), (0.0, 0.0));
        assert_eq!(raise_at(FLASH_AT), 0.0);
        // Рука поднимается только после подъёма камеры и хотбара (Part 2, этап 5).
        assert_eq!(raise_at(END_AT), 0.0);
        assert!(raise_at(FLASH_AT + ARRIVE_DONE) > 0.999);
    }

    /// Появление: камера поднимается, встаёт ровно на место, потом хотбар, потом рука.
    #[test]
    fn arrival_goes_camera_then_hotbar_then_hand() {
        let mut st = DeathState::default();
        st.arrive_from_load();
        assert!(arrive_offset(0.0).0 < -0.3);
        assert_eq!((st.hotbar_raise(), st.viewmodel_raise()), (0.0, 0.0));
        let mut last = arrive_offset(0.0);
        let mut seen = (None, None);
        while st.arrive.is_some() {
            let s = st.arrive.unwrap_or(0.0);
            let now = arrive_offset(s);
            // Камера только поднимается, без возврата вниз.
            assert!(now.0 >= last.0 - 1e-6 && now.1 >= last.1 - 1e-6);
            last = now;
            if s < WAKE {
                assert_eq!(st.hotbar_raise(), 0.0);
            }
            if seen.0.is_none() && st.hotbar_raise() > 0.0 {
                seen.0 = Some(s);
            }
            if seen.1.is_none() && st.viewmodel_raise() > 0.0 {
                seen.1 = Some(s);
            }
            st.tick_arrive(1.0 / 60.0);
        }
        assert_eq!(arrive_offset(WAKE), (0.0, 0.0));
        let (bar, hand) = (seen.0.unwrap(), seen.1.unwrap());
        assert!(bar >= WAKE && hand > bar);
        assert_eq!((st.hotbar_raise(), st.viewmodel_raise()), (1.0, 1.0));
    }

    #[test]
    fn lines_load_one_after_another_and_never_go_back() {
        for line in 0..3 {
            assert!((1..=200).all(|i| progress(i as f32 / 200.0, line) >= progress((i - 1) as f32 / 200.0, line)));
            assert_eq!(progress(0.0, line), 0.0);
            assert!(progress(1.0, line) > 0.999);
        }
        assert_eq!(line_progress(BOOT - 0.01, 0), None);
        assert_eq!(line_progress(BOOT + LINE - 0.01, 1), None);
        assert_eq!(line_progress(BOOT + LINE + 0.01, 0), Some(1.0));
        assert!(line_progress(BOOT + LINE + 0.01, 1).is_some());
        assert_eq!(line_progress(BOOT + 3.0 * LINE + 0.01, 2), Some(1.0));
    }
}
