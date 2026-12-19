//! Отклик интерфейса меню на мышь (Prerelease 5, этап 1): кнопки, карточки и логотип — пластины,
//! которые наклоняются за курсором с настоящей перспективой (`ui_button.wesl`, `ui_title.wesl`).
//!
//! В интерфейсе Bevy узлы умеют только плоские преобразования, поэтому 3D сделано так:
//! - сам узел кнопки никогда не двигается — область клика всегда одна и та же;
//! - фон рисует узел-пластина (`FxPlate`, появляется сам первым ребёнком, шире кнопки на поля):
//!   шейдер пускает луч камеры через каждую точку и честно проецирует наклонённую плоскость;
//! - значки и буквы после раскладки (`warp`) встают на ту же плоскость: каждый узел получает
//!   место и растяжение своей точки (`Plate::local`). Надписи больших кнопок набраны по букве
//!   (`menu::letters`), поэтому ближние буквы крупнее дальних.
//!
//! Движение (`Live`) — пружина с лёгким перелётом, одинаковая при любом FPS. Меню при каждой правке
//! строится заново, поэтому состояние помнится по ключу (`Memory`). Пока ничего не движется,
//! материалы не пишутся; градиент едет сам, в шейдере.
//! Выключить: Настройки → Графика → «Живой интерфейс» (`Settings::ui_motion`), по умолчанию
//! включён. На касание наклона нет: у пальца нет наведения.
//! Картинки без окна: `cargo test menu_sheet -- --ignored` → `shots/menu_sheet_*.png`.

use bevy::math::Affine2;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;
use bevy::ui::{RelativeCursorPosition, UiGlobalTransform, UiSystems};

/// Скорость, с которой наведение, нажатие и блик догоняют цель (1/с).
const HOVER_RATE: f32 = 13.0;
const PRESS_RATE: f32 = 30.0;
const SPOT_RATE: f32 = 16.0;
/// Пружина наклона: частота (рад/с) и затухание (меньше 1 — с лёгким перелётом).
const SPRING: f32 = 15.0;
const DAMPING: f32 = 0.62;
/// Нажатая кнопка наклонена слабее.
const PRESS_TILT: f32 = 0.6;

/// Цвета живого градиента. Номер идёт в шейдер (`look.w`).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tone {
    /// Оранжево-фиолетовый: всё меню и креатив.
    Sunset,
    /// Оранжево-жёлтый: выживание.
    Gold,
    /// Красный — светло-красный: хардкор.
    Red,
}

/// Вид кнопки.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Look {
    /// Обычная: тёмный индиго.
    Calm,
    /// Обычная в цвет режима: тот же градиент, но тёмный и неподвижный.
    Dim(Tone),
    /// Главная на экране: живой градиент.
    Warm(Tone),
    /// Выбранный вариант: тот же градиент.
    Chosen(Tone),
    /// Карточка с рисунком: цвет подписи.
    Card(Color),
}

/// Насколько «объёмная» пластина: предел наклона (вокруг вертикали и горизонтали, градусы),
/// расстояние до камеры (меньше — сильнее перспектива), толщина, на сколько над ней парит содержимое.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Depth {
    tilt: Vec2,
    dist: f32,
    thick: f32,
    float: f32,
}

impl Depth {
    /// Мелкие кнопки: без наклона.
    pub const FLAT: Self = Self { tilt: Vec2::ZERO, dist: 900.0, thick: 0.0, float: 0.0 };
    /// Выбранные варианты и включённые переключатели: наклон есть, но пластина тонкая.
    pub const SMALL: Self = Self { tilt: Vec2::new(11.0, 9.0), dist: 400.0, thick: 4.0, float: 3.0 };
    /// Большие кнопки меню.
    pub const BUTTON: Self = Self { tilt: Vec2::new(7.5, 9.0), dist: 400.0, thick: 6.0, float: 5.0 };
    /// Карточки режимов.
    pub const CARD: Self = Self { tilt: Vec2::new(9.0, 7.0), dist: 560.0, thick: 8.0, float: 10.0 };
    const TITLE: Self = Self { tilt: Vec2::new(7.0, 8.0), dist: 760.0, thick: 0.0, float: 0.0 };
}

/// Пластина в пространстве: оси вправо и вниз, z — к зрителю. Камера над серединой.
#[derive(Clone, Copy, Debug)]
struct Plate {
    u: Vec3,
    v: Vec3,
    scale: f32,
    dist: f32,
}

impl Plate {
    /// `tilt`: x — поворот вокруг вертикали (правый край уходит вдаль), y — вокруг горизонтали (нижний).
    fn new(tilt: Vec2, scale: f32, dist: f32) -> Self {
        let ((sy, cy), (sx, cx)) = (tilt.x.sin_cos(), tilt.y.sin_cos());
        Self { u: Vec3::new(cy, 0.0, -sy), v: Vec3::new(-sx * sy, cx, -sx * cy), scale, dist }
    }

    /// Точка пластины (от середины, `h` — над ней) на экране.
    fn project(&self, p: Vec2, h: f32) -> Vec2 {
        let at = (self.u * p.x + self.v * p.y) * self.scale + self.u.cross(self.v) * h;
        at.xy() * self.dist / (self.dist - at.z)
    }

    /// Плоское преобразование, которое у точки `p` совпадает с проекцией: место и растяжение.
    fn local(&self, p: Vec2, h: f32) -> Affine2 {
        let o = self.project(p, h);
        let e = 0.5;
        let x = (self.project(p + Vec2::X * e, h) - self.project(p - Vec2::X * e, h)) / (2.0 * e);
        let y = (self.project(p + Vec2::Y * e, h) - self.project(p - Vec2::Y * e, h)) / (2.0 * e);
        Affine2::from_cols(x, y, o)
    }
}

#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct ButtonMaterial {
    #[uniform(0)]
    a: Vec4,
    #[uniform(0)]
    b: Vec4,
    #[uniform(0)]
    c: Vec4,
    #[uniform(0)]
    /// Цвет блика; w — насколько видна вся кнопка (`ui_fade`).
    glow: Vec4,
    /// xy — мышь в долях узла, z — наведение, w — нажатие.
    #[uniform(0)]
    state: Vec4,
    /// x — радиус блика, y — сила кромки, z — сила света, w — живой градиент: нечётное едет, чётное стоит,
    /// пары 1–2, 3–4, 5–6 — цвета `Tone`; 0 — нет.
    #[uniform(0)]
    look: Vec4,
    #[uniform(0)]
    u: Vec4,
    #[uniform(0)]
    v: Vec4,
    /// x — радиус углов, y — толщина, z — размытие тени, w — поля.
    #[uniform(0)]
    frame: Vec4,
    /// x — есть рисунок, y — его доля по высоте, z — яркость, w — золотая рамка.
    #[uniform(0)]
    art: Vec4,
    /// Переезд выделения (`Slide`): середина полосы от середины кнопки, половины сторон.
    #[uniform(0)]
    slide: Vec4,
    /// xy — угол выбранной кнопки от угла этой, z — доля промежутка, w — градиент полосы (0 — нет).
    #[uniform(0)]
    origin: Vec4,
    #[texture(1)]
    #[sampler(2)]
    picture: Option<Handle<Image>>,
}

impl ButtonMaterial {
    /// Насколько видна вся кнопка.
    pub fn set_alpha(&mut self, k: f32) {
        self.glow.w = k;
    }
}

impl UiMaterial for ButtonMaterial {
    fn fragment_shader() -> ShaderRef {
        "shaders/ui_button.wesl".into()
    }
}

#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct TitleMaterial {
    /// xy — мышь в долях картинки, z — сила отклика, w — ночь.
    #[uniform(0)]
    state: Vec4,
    #[uniform(0)]
    u: Vec4,
    #[uniform(0)]
    v: Vec4,
    /// x — поля, y — где начинается отражение, z — клетка рисунка, w — градиент едет (+2 — золотые буквы,
    /// +4·n — прозрачность: n = 0 видно целиком, 255 — совсем нет).
    #[uniform(0)]
    look: Vec4,
    #[texture(1)]
    #[sampler(2)]
    logo: Handle<Image>,
}

impl TitleMaterial {
    /// Насколько виден логотип.
    pub fn set_alpha(&mut self, k: f32) {
        self.look.w = self.look.w % 4.0 + 4.0 * ((1.0 - k) * 255.0).round();
    }
}

impl UiMaterial for TitleMaterial {
    fn fragment_shader() -> ShaderRef {
        "shaders/ui_title.wesl".into()
    }
}

/// Три цвета живого градиента тона (sRGB), слева направо. Им же красится разлёт удалённого мира (`menu_vanish`).
pub fn tone_edge(tone: Tone) -> [[f32; 3]; 3] {
    match tone {
        Tone::Sunset => [[1.0, 0.66, 0.27], [0.95, 0.36, 0.40], [0.50, 0.20, 0.72]],
        Tone::Gold => [[1.0, 0.82, 0.30], [0.95, 0.60, 0.15], [0.80, 0.38, 0.08]],
        Tone::Red => [[1.0, 0.50, 0.45], [0.85, 0.18, 0.18], [0.60, 0.06, 0.10]],
    }
}

fn rgba(r: f32, g: f32, b: f32, a: f32) -> Vec4 {
    Color::srgba(r, g, b, a).to_linear().to_vec4()
}

/// Анимация одной пластины. Наклон — в долях предела (-1..1).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Live {
    hover: f32,
    press: f32,
    /// Место блика в долях узла.
    spot: Vec2,
    tilt: Vec2,
    speed: Vec2,
}

impl Default for Live {
    fn default() -> Self {
        Self { hover: 0.0, press: 0.0, spot: Vec2::splat(0.5), tilt: Vec2::ZERO, speed: Vec2::ZERO }
    }
}

/// Плавно к цели, одинаково при любом FPS; совсем рядом — ровно в цель, чтобы анимация кончалась.
fn ease(from: f32, to: f32, rate: f32, dt: f32) -> f32 {
    let v = from + (to - from) * (1.0 - (-rate * dt).exp());
    if (v - to).abs() < 0.002 { to } else { v }
}

impl Live {
    /// Шаг анимации. `mouse` — место мыши в узле (0..1) и сила отклика, если она рядом;
    /// `lean` — можно ли наклоняться.
    fn step(self, mouse: Option<(Vec2, f32)>, down: bool, lean: bool, dt: f32) -> Self {
        let (at, power) = mouse.unwrap_or((self.spot, 0.0));
        // Мышь только пришла: блик сразу под ней, а не едет через всю кнопку.
        let spot = if self.hover < 0.03 && power > 0.0 { at } else { Vec2::new(ease(self.spot.x, at.x, SPOT_RATE, dt), ease(self.spot.y, at.y, SPOT_RATE, dt)) };
        let press = ease(self.press, if down { power } else { 0.0 }, PRESS_RATE, dt);
        let goal = if lean { ((at - 0.5) * 2.0).clamp(Vec2::NEG_ONE, Vec2::ONE) * power * (1.0 - PRESS_TILT * press) } else { Vec2::ZERO };
        let (mut tilt, mut speed) = (self.tilt, self.speed);
        // Мелкие ровные шаги: пружина не зависит от частоты кадров и не разлетается.
        let n = (dt * 240.0).ceil().max(1.0);
        let h = dt / n;
        for _ in 0..n as u32 {
            speed += ((goal - tilt) * SPRING * SPRING - speed * 2.0 * DAMPING * SPRING) * h;
            tilt += speed * h;
        }
        if (tilt - goal).abs().max_element() < 1e-3 && speed.abs().max_element() < 1e-2 {
            (tilt, speed) = (goal, Vec2::ZERO);
        }
        Self { hover: ease(self.hover, power, HOVER_RATE, dt), press, spot, tilt, speed }
    }

    fn idle(self) -> bool {
        self.hover == 0.0 && self.press == 0.0 && self.tilt == Vec2::ZERO && self.speed == Vec2::ZERO
    }

    fn plate(self, depth: Depth, grow: f32, px: f32) -> Plate {
        Plate::new(self.tilt * depth.tilt * std::f32::consts::PI / 180.0, 1.0 + grow * self.hover - 0.04 * self.press, depth.dist * px)
    }
}

/// Кнопка с откликом. `key` — одна и та же кнопка после перестройки меню, `grow` — рост при наведении.
#[derive(Component, Clone, Debug)]
#[require(RelativeCursorPosition, crate::cursor::Clickable)]
pub struct FxButton {
    pub look: Look,
    pub key: String,
    pub grow: f32,
    pub depth: Depth,
    /// Рисунок карточки, его доля по высоте и выбрана ли она.
    pub art: Option<(Handle<Image>, f32, bool)>,
    /// Варианты одного выбора: выделение переезжает между ними (`Slide`), и вид невыбранного.
    pub group: Option<(String, Look)>,
    live: Live,
    /// Точек экрана в точке интерфейса, под которые посчитан материал.
    px: f32,
}

impl FxButton {
    pub fn new(look: Look, key: String, grow: f32, depth: Depth) -> Self {
        Self { look, key, grow, depth, art: None, group: None, live: Live::default(), px: 1.0 }
    }

    /// Поля вокруг кнопки: тень и выступающие углы.
    fn margin(&self) -> f32 {
        if self.depth.tilt == Vec2::ZERO {
            14.0
        } else if self.depth == Depth::SMALL {
            30.0
        } else {
            40.0
        }
    }

    /// Переменная часть материала.
    fn pose(&self, m: &mut ButtonMaterial) {
        let (l, p) = (self.live, self.live.plate(self.depth, self.grow, self.px));
        m.state = l.spot.extend(l.hover).extend(l.press);
        m.u = p.u.extend(p.scale);
        m.v = p.v.extend(p.dist);
    }

    /// Материал, пока выделение едет: сама кнопка обычная, полоса — поверх.
    fn slid(&self, radius: f32, motion: bool, s: &Slide, me: Rect) -> ButtonMaterial {
        let mut m = self.material(radius, motion);
        if s.dest.as_ref() == Some(&self.key)
            && let Some((_, rest)) = &self.group
        {
            let base = Self { look: *rest, ..self.clone() }.material(radius, motion);
            let k = smooth(s.t);
            let end = [m.a, m.b, m.c, m.glow];
            m = base;
            (m.a, m.b, m.c, m.glow) = (m.a.lerp(end[0], k), m.b.lerp(end[1], k), m.c.lerp(end[2], k), m.glow.lerp(end[3], k));
        }
        let band = s.band();
        let home = if s.dest.is_some() { s.to } else { s.from };
        m.slide = (band.center() - me.center()).extend(0.0).extend(0.0) + Vec4::new(0.0, 0.0, band.half_size().x, band.half_size().y);
        m.origin = Vec4::new(home.min.x - me.min.x, home.min.y - me.min.y, SLIDE_GAP * self.px, s.flow);
        m
    }

    /// Номер живого градиента для шейдера.
    fn flow(&self, motion: bool) -> f32 {
        match self.look {
            Look::Warm(tone) | Look::Chosen(tone) => 2.0 * tone as u8 as f32 + if motion { 1.0 } else { 2.0 },
            _ => 0.0,
        }
    }

    fn material(&self, radius: f32, motion: bool) -> ButtonMaterial {
        let calm = (rgba(0.27, 0.36, 0.80, 0.93), rgba(0.19, 0.20, 0.58, 0.93), rgba(0.20, 0.11, 0.42, 0.93));
        // У живого градиента эти цвета видны только на торце.
        let edge = |tone: Tone| {
            let [a, b, c] = tone_edge(tone).map(|[r, g, b]| rgba(r, g, b, 0.97));
            (a, b, c)
        };
        let ((a, b, c), glow, power, spot) = match self.look {
            Look::Calm => (calm, rgba(0.45, 0.80, 1.0, 1.0), 0.42, 95.0),
            Look::Dim(tone) => (
                match tone {
                    Tone::Sunset => (rgba(0.58, 0.27, 0.16, 0.95), rgba(0.42, 0.15, 0.31, 0.95), rgba(0.27, 0.11, 0.43, 0.95)),
                    Tone::Gold => (rgba(0.62, 0.41, 0.10, 0.95), rgba(0.50, 0.27, 0.07, 0.95), rgba(0.38, 0.17, 0.06, 0.95)),
                    Tone::Red => (rgba(0.58, 0.20, 0.20, 0.95), rgba(0.43, 0.08, 0.11, 0.95), rgba(0.29, 0.03, 0.08, 0.95)),
                },
                rgba(1.0, 0.75, 0.50, 1.0),
                0.36,
                95.0,
            ),
            Look::Warm(tone) => (edge(tone), rgba(1.0, 0.82, 0.50, 1.0), 0.30, 105.0),
            Look::Chosen(tone) => (edge(tone), rgba(1.0, 0.82, 0.50, 1.0), 0.26, 70.0),
            Look::Card(low) => {
                let low = low.to_linear().to_vec4();
                ((low, low, low), rgba(0.80, 0.88, 1.0, 1.0), 0.13, 130.0)
            }
        };
        let flow = self.flow(motion);
        let px = self.px;
        let shade = if self.depth.tilt == Vec2::ZERO {
            6.0
        } else if self.depth == Depth::SMALL {
            9.0
        } else {
            15.0
        };
        let mut m = ButtonMaterial {
            a,
            b,
            c,
            glow,
            state: Vec4::ZERO,
            look: Vec4::new(spot * px, 1.0, power, flow),
            u: Vec4::ZERO,
            v: Vec4::ZERO,
            frame: Vec4::new(radius, self.depth.thick, shade, self.margin()) * px,
            art: self.art.as_ref().map_or(Vec4::ZERO, |(_, part, on)| Vec4::new(1.0, *part, if *on { 1.0 } else { 0.55 }, f32::from(u8::from(*on)))),
            slide: Vec4::ZERO,
            origin: Vec4::ZERO,
            picture: self.art.as_ref().map(|a| a.0.clone()),
        };
        self.pose(&mut m);
        m
    }
}

/// Фон кнопки или логотипа: рисует шейдер, на раскладку не влияет.
#[derive(Component)]
pub struct FxPlate;

/// Надпись-логотип: картинка, с какой доли высоты у неё отражение и сторона клетки рисунка в точках.
#[derive(Component)]
#[require(RelativeCursorPosition)]
pub struct FxTitle {
    pub image: Handle<Image>,
    pub mirror: f32,
    pub cell: f32,
    pub key: &'static str,
    /// Тёплые буквы золотые (оранжевый → жёлтый → золотой), а не закатные.
    pub gold: bool,
}

/// Поля логотипа, точек.
const TITLE_MARGIN: f32 = 48.0;

/// Сколько выделение едет к новому варианту, с; сколько промежутка красит каждая кнопка, точек.
const SLIDE_SECS: f32 = 0.34;
const SLIDE_GAP: f32 = 6.0;

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Выделение переезжает: сначала полоса натягивается от старого варианта до нового, потом её хвост
/// подтягивается к новому. У одиночного переключателя она вырастает из середины или сжимается в неё.
#[derive(Clone, Debug, PartialEq)]
struct Slide {
    from: Rect,
    to: Rect,
    /// Ключ нового варианта (`None` — переключатель выключили).
    dest: Option<String>,
    /// Градиент полосы, как `look.w` материала.
    flow: f32,
    t: f32,
}

impl Slide {
    /// `old` и `new` — места вариантов. `None`, если ехать неоткуда и некуда.
    fn new(old: Option<Rect>, new: Option<Rect>, dest: Option<String>, flow: f32) -> Option<Self> {
        let point = |r: Rect| Rect::from_center_size(r.center(), Vec2::ZERO);
        let (from, to) = match (old, new) {
            (Some(a), Some(b)) => (a, b),
            (None, Some(b)) => (point(b), b),
            (Some(a), None) => (a, point(a)),
            (None, None) => return None,
        };
        // Сжатие начинается сразу: натягивать нечего.
        Some(Self { from, to, dest, flow, t: if new.is_none() { 0.35 } else { 0.0 } })
    }

    fn band(&self) -> Rect {
        let (lead, trail) = (smooth(self.t / 0.52), smooth((self.t - 0.40) / 0.60));
        let side = |a: f32, b: f32, ahead: bool| a + (b - a) * if ahead { lead } else { trail };
        let (a, b) = (self.from, self.to);
        Rect {
            min: Vec2::new(side(a.min.x, b.min.x, b.min.x < a.min.x), side(a.min.y, b.min.y, b.min.y < a.min.y)),
            max: Vec2::new(side(a.max.x, b.max.x, b.max.x > a.max.x), side(a.max.y, b.max.y, b.max.y > a.max.y)),
        }
    }
}

/// Последнее состояние по ключу.
#[derive(Resource, Default)]
struct Memory {
    live: HashMap<String, Live>,
    /// Где стоят варианты выбора (точки экрана), что выбрано в каждой группе (и её градиент), что едет.
    rects: HashMap<String, Rect>,
    chosen: HashMap<String, (Option<String>, f32)>,
    slides: HashMap<String, Slide>,
}

impl Memory {
    /// В группе теперь выбрано `key`: если было другое — выделение поедет.
    fn choose(&mut self, group: &str, key: Option<String>, flow: f32, motion: bool) {
        let old = self.chosen.get(group).cloned();
        let flow = if key.is_some() { flow } else { old.as_ref().map_or(0.0, |o| o.1) };
        self.chosen.insert(group.to_string(), (key.clone(), flow));
        let Some((was, _)) = old.filter(|o| o.0 != key) else {
            return;
        };
        let place = |k: &Option<String>| k.as_ref().and_then(|k| self.rects.get(k)).copied();
        // Передумали на полпути: ехать оттуда, где полоса сейчас.
        let from = self.slides.get(group).map(Slide::band).or_else(|| place(&was));
        let to = place(&key);
        self.slides.remove(group);
        if motion
            && to.is_some() == key.is_some()
            && let Some(s) = Slide::new(from, to, key, flow)
        {
            self.slides.insert(group.to_string(), s);
        }
    }
}

/// Наклоны и бегущий градиент включены.
#[derive(Resource, Clone, Copy, PartialEq)]
pub struct UiMotion(pub bool);

/// «Эффекты анимации» в Windows. Раньше от них зависело начальное значение настройки; теперь нужны
/// только для старых файлов настроек (`save::Settings::load`).
pub fn system_motion() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW};
        let mut on: i32 = 1;
        // SAFETY: для этого запроса Windows пишет один BOOL по переданному адресу.
        let ok = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut on).cast(), 0) };
        ok == 0 || on != 0
    }
    #[cfg(not(windows))]
    true
}

/// Пластины кнопок и логотипа новых окон уже на месте.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct PlatesReady;

pub struct UiFxPlugin;

impl Plugin for UiFxPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((UiMaterialPlugin::<ButtonMaterial>::default(), UiMaterialPlugin::<TitleMaterial>::default()))
            .init_resource::<Memory>()
            .insert_resource(UiMotion(true))
            .add_systems(Update, (animate, slide, animate_title))
            .add_systems(PostUpdate, (
                // До расчёта слоёв и рассылки событий ассетов: иначе фон новой кнопки на один кадр уходил под
                // окно, и при каждом клике в настройках все кнопки гасли (правка 2026-12-16).
                (follow_setting, attach, attach_title).chain().in_set(PlatesReady).before(UiSystems::Prepare).before(UiSystems::Stack).before(bevy::asset::AssetEventSystems),
                (remember, warp).chain().after(UiSystems::PostLayout),
            ));
    }
}

fn follow_setting(settings: Option<Res<crate::save::Settings>>, mut motion: ResMut<UiMotion>) {
    if let Some(s) = settings {
        motion.set_if_neq(UiMotion(s.ui_motion));
    }
}

/// Узел пластины: на `margin` шире родителя со всех сторон.
fn plate_node(margin: f32) -> (FxPlate, Node) {
    let m = Val::Px(-margin);
    (FxPlate, Node { position_type: PositionType::Absolute, left: m, right: m, top: m, bottom: m, ..default() })
}

fn attach(
    mut commands: Commands,
    mut memory: ResMut<Memory>,
    motion: Res<UiMotion>,
    window: Query<&Window>,
    mut mats: ResMut<Assets<ButtonMaterial>>,
    mut fresh: Query<(Entity, &mut FxButton, &Node), Added<FxButton>>,
) {
    let px = window.iter().next().map_or(1.0, |w| w.scale_factor());
    let mut groups: HashMap<String, (Option<String>, f32)> = HashMap::default();
    for (_, b, _) in &fresh {
        if let Some((g, _)) = &b.group {
            let at = groups.entry(g.clone()).or_insert((None, 0.0));
            if matches!(b.look, Look::Chosen(_)) {
                *at = (Some(b.key.clone()), b.flow(motion.0));
            }
        }
    }
    for (g, (key, flow)) in groups {
        memory.choose(&g, key, flow, motion.0);
    }
    for (e, mut b, node) in &mut fresh {
        b.live = memory.live.get(&b.key).copied().unwrap_or_default();
        b.px = px;
        let radius = if let Val::Px(r) = node.border_radius.top_left.x { r } else { 0.0 };
        let sliding = b.group.as_ref().and_then(|(g, _)| memory.slides.get(g)).zip(memory.rects.get(&b.key));
        let look = sliding.map_or_else(|| b.material(radius, motion.0), |(s, me)| b.slid(radius, motion.0, s, *me));
        let plate = commands.spawn((plate_node(b.margin()), MaterialNode(mats.add(look)))).id();
        commands.entity(e).insert_children(0, &[plate]);
    }
}

/// Мышь над узлом в его долях. Палец не считается: у касания нет наведения.
fn pointer(at: &RelativeCursorPosition, touch: bool) -> Option<Vec2> {
    at.normalized.filter(|_| !touch).map(|n| n + 0.5)
}

#[allow(clippy::too_many_arguments)]
fn animate(
    time: Res<Time<Real>>,
    mouse: Res<ButtonInput<MouseButton>>,
    touches: Option<Res<Touches>>,
    motion: Res<UiMotion>,
    mut memory: ResMut<Memory>,
    mut mats: ResMut<Assets<ButtonMaterial>>,
    mut q: Query<(&mut FxButton, &RelativeCursorPosition, &Children)>,
    plates: Query<&MaterialNode<ButtonMaterial>, With<FxPlate>>,
) {
    let dt = time.delta_secs().min(0.1);
    let down = mouse.pressed(MouseButton::Left);
    let touch = touches.is_some_and(|t| t.iter().next().is_some());
    for (mut b, at, kids) in &mut q {
        let over = pointer(at, touch).filter(|_| at.cursor_over).map(|p| (p, 1.0));
        let next = b.live.step(over, down, motion.0, dt);
        if next == b.live {
            continue;
        }
        b.live = next;
        // Успокоившиеся не храним: иначе список растёт с каждым миром и адресом.
        if next.idle() {
            memory.live.remove(&b.key);
        } else {
            memory.live.insert(b.key.clone(), next);
        }
        if let Some(mut m) = kids.iter().find_map(|c| plates.get(c).ok()).and_then(|h| mats.get_mut(&h.0)) {
            b.pose(&mut m);
        }
    }
}

/// Везёт выделение между вариантами.
fn slide(
    time: Res<Time<Real>>,
    motion: Res<UiMotion>,
    mut memory: ResMut<Memory>,
    mut mats: ResMut<Assets<ButtonMaterial>>,
    q: Query<(&FxButton, &Node, &Children)>,
    plates: Query<&MaterialNode<ButtonMaterial>, With<FxPlate>>,
) {
    if memory.slides.is_empty() {
        return;
    }
    // Кадр перестройки окна долгий: он не должен съесть начало движения.
    let dt = time.delta_secs().min(1.0 / 30.0);
    let Memory { rects, slides, .. } = &mut *memory;
    for s in slides.values_mut() {
        s.t += dt / SLIDE_SECS;
    }
    for (b, node, kids) in &q {
        let Some((s, me)) = b.group.as_ref().and_then(|(g, _)| slides.get(g)).zip(rects.get(&b.key)) else {
            continue;
        };
        let radius = if let Val::Px(r) = node.border_radius.top_left.x { r } else { 0.0 };
        if let Some(mut m) = kids.iter().find_map(|c| plates.get(c).ok()).and_then(|h| mats.get_mut(&h.0)) {
            *m = if s.t < 1.0 && motion.0 { b.slid(radius, motion.0, s, *me) } else { b.material(radius, motion.0) };
        }
    }
    slides.retain(|_, s| s.t < 1.0 && motion.0);
}

/// Запоминает места вариантов: окно перестраивается целиком, а ехать надо от старого места.
fn remember(mut memory: ResMut<Memory>, q: Query<(&FxButton, &UiGlobalTransform, &ComputedNode)>) {
    for (b, tf, node) in &q {
        if b.group.is_none() || node.size().x < 1.0 {
            continue;
        }
        let r = Rect::from_center_size(tf.translation, node.size());
        if memory.rects.get(&b.key) != Some(&r) {
            memory.rects.insert(b.key.clone(), r);
        }
    }
}

/// Содержимое кнопок — на ту же плоскость, что и фон. Раскладка каждый кадр считает ровные места
/// заново, поэтому наклон не накапливается, а клики меряются по ровной кнопке.
fn warp(q: Query<(&FxButton, &UiGlobalTransform, &Children)>, kids: Query<&Children>, plates: Query<(), With<FxPlate>>, mut nodes: Query<&mut UiGlobalTransform, Without<FxButton>>) {
    for (b, root, children) in &q {
        if b.live.idle() {
            continue;
        }
        let Some(back) = root.try_inverse() else {
            continue;
        };
        let plate = b.live.plate(b.depth, b.grow, b.px);
        let h = b.depth.float * b.live.hover * b.px;
        let mut stack: Vec<Entity> = children.iter().filter(|c| !plates.contains(*c)).collect();
        while let Some(e) = stack.pop() {
            if let Ok(mut tf) = nodes.get_mut(e) {
                let flat = back * tf.affine();
                let mut local = plate.local(flat.translation, h);
                local.matrix2 *= flat.matrix2;
                *tf = (root.affine() * local).into();
            }
            if let Ok(more) = kids.get(e) {
                stack.extend(more.iter());
            }
        }
    }
}

impl TitleMaterial {
    fn pose(&mut self, l: Live, night: f32, px: f32) {
        let p = l.plate(Depth::TITLE, 0.02, px);
        self.state = l.spot.extend(l.hover).extend(night);
        self.u = p.u.extend(p.scale);
        self.v = p.v.extend(p.dist);
    }
}

fn attach_title(
    mut commands: Commands,
    memory: Res<Memory>,
    motion: Res<UiMotion>,
    sky: Option<Res<crate::sky::SkyState>>,
    window: Query<&Window>,
    mut mats: ResMut<Assets<TitleMaterial>>,
    fresh: Query<(Entity, &FxTitle), Added<FxTitle>>,
) {
    let px = window.iter().next().map_or(1.0, |w| w.scale_factor());
    let night = sky.map_or(0.0, |s| 1.0 - s.day);
    for (e, t) in &fresh {
        let look = Vec4::new(TITLE_MARGIN * px, t.mirror, t.cell, f32::from(u8::from(motion.0) + 2 * u8::from(t.gold)));
        let mut m = TitleMaterial { state: Vec4::ZERO, u: Vec4::ZERO, v: Vec4::ZERO, look, logo: t.image.clone() };
        m.pose(memory.live.get(t.key).copied().unwrap_or_default(), night, px);
        let plate = commands.spawn((plate_node(TITLE_MARGIN), MaterialNode(mats.add(m)))).id();
        commands.entity(e).insert_children(0, &[plate]);
    }
}

/// Логотип отвечает мыши, только когда она над буквами (`at` — доли картинки, `mirror` — где
/// кончаются буквы и начинается отражение). Плавность даёт пружина `Live`.
fn title_power(at: Vec2, mirror: f32) -> f32 {
    f32::from(u8::from((0.0..=1.0).contains(&at.x) && (0.0..=mirror).contains(&at.y)))
}

#[allow(clippy::too_many_arguments)]
fn animate_title(
    time: Res<Time<Real>>,
    touches: Option<Res<Touches>>,
    sky: Option<Res<crate::sky::SkyState>>,
    motion: Res<UiMotion>,
    mut memory: ResMut<Memory>,
    mut mats: ResMut<Assets<TitleMaterial>>,
    q: Query<(&FxTitle, &RelativeCursorPosition, &ComputedNode, &Children)>,
    plates: Query<&MaterialNode<TitleMaterial>, With<FxPlate>>,
) {
    let dt = time.delta_secs().min(0.1);
    let touch = touches.is_some_and(|t| t.iter().next().is_some());
    let night = sky.map_or(0.0, |s| 1.0 - s.day);
    for (t, at, node, kids) in &q {
        let old = memory.live.get(t.key).copied().unwrap_or_default();
        let near = pointer(at, touch).map(|p| (p, title_power(p, t.mirror))).filter(|n| n.1 > 0.0);
        let next = old.step(near, false, motion.0, dt);
        let Some(id) = kids.iter().find_map(|c| plates.get(c).ok()).map(|h| &h.0) else {
            continue;
        };
        let stale = mats.get(id).is_some_and(|m| (m.state.w - night).abs() > 0.004);
        if next == old && !stale {
            continue;
        }
        memory.live.insert(t.key.to_string(), next);
        if let Some(mut m) = mats.get_mut(id) {
            m.pose(next, night, node.inverse_scale_factor.recip());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(mut l: Live, mouse: Option<(Vec2, f32)>, down: bool, secs: f32, fps: f32) -> Live {
        for _ in 0..(secs * fps).round() as u32 {
            l = l.step(mouse, down, true, 1.0 / fps);
        }
        l
    }

    #[test]
    fn ui_fx_choice_stretches_then_settles() {
        let (a, b) = (Rect::new(0.0, 0.0, 100.0, 38.0), Rect::new(212.0, 0.0, 312.0, 38.0));
        let mut m = Memory::default();
        m.rects.insert("a".into(), a);
        m.rects.insert("b".into(), b);
        m.choose("g", Some("a".into()), 1.0, true);
        assert!(m.slides.is_empty(), "первый показ — без движения");
        m.choose("g", Some("b".into()), 1.0, true);
        let s = m.slides.get_mut("g").unwrap();
        assert_eq!(s.band(), a);
        s.t = 0.46;
        assert!(s.band().min.x < 10.0 && s.band().max.x > 300.0, "натянута между кнопками: {:?}", s.band());
        s.t = 1.0;
        assert_eq!(s.band(), b);
        // Передумали на полпути — без скачка.
        s.t = 0.3;
        let mid = s.band();
        m.choose("g", Some("a".into()), 1.0, true);
        assert_eq!(m.slides["g"].band(), mid);
        // Переключатель: выключили — сжимается в середину, градиент прежний.
        m.slides.clear();
        m.choose("g", None, 0.0, true);
        let s = m.slides.get_mut("g").unwrap();
        assert_eq!(s.flow, 1.0);
        s.t = 1.0;
        assert!(s.band().size().length() < 1e-3);
        m.slides.clear();
        m.choose("g", Some("b".into()), 1.0, false);
        assert!(m.slides.is_empty(), "без «Живого интерфейса» — сразу");
    }

    #[test]
    fn ui_fx_hover_settles_and_returns() {
        let at = Some((Vec2::new(0.9, 0.2), 1.0));
        let first = Live::default().step(at, false, true, 1.0 / 60.0);
        assert_eq!(first.spot, Vec2::new(0.9, 0.2), "блик появляется под мышью");
        assert!(first.hover < 0.5 && first.tilt.length() < 0.2, "без рывка");
        let on = run(first, at, false, 3.0, 60.0);
        assert!((on.tilt - Vec2::new(0.8, -0.6)).length() < 1e-4, "{:?}", on.tilt);
        assert_eq!(on, on.step(at, false, true, 1.0 / 60.0), "в покое ничего не пишется");
        let pressed = run(on, at, true, 3.0, 60.0);
        assert!(pressed.tilt.length() < on.tilt.length() * 0.5 && pressed.plate(Depth::BUTTON, 0.03, 1.0).scale < on.plate(Depth::BUTTON, 0.03, 1.0).scale);
        assert!(run(pressed, None, false, 3.0, 60.0).idle(), "ушла мышь — ровно");
    }

    #[test]
    fn ui_fx_spring_is_elastic_but_calm_at_any_fps() {
        let at = Some((Vec2::new(1.0, 0.5), 1.0));
        let (slow, fast) = (run(Live::default(), at, false, 0.2, 30.0), run(Live::default(), at, false, 0.2, 240.0));
        assert!((slow.tilt - fast.tilt).length() < 0.05, "{:?} {:?}", slow.tilt, fast.tilt);
        let mut l = Live::default();
        let mut top = 0.0f32;
        for _ in 0..240 {
            l = l.step(at, false, true, 1.0 / 120.0);
            top = top.max(l.tilt.x);
        }
        assert!(top > 1.01 && top < 1.12, "перелёт есть, но небольшой: {top}");
    }

    #[test]
    fn ui_fx_near_corners_are_bigger() {
        // Мышь справа внизу: правый нижний угол дальше от камеры, левый верхний ближе.
        let l = Live { tilt: Vec2::ONE, ..default() };
        let p = l.plate(Depth::BUTTON, 0.0, 1.0);
        let (w, h) = (170.0, 30.0);
        let side = |x: f32| p.project(Vec2::new(x, h), 0.0).distance(p.project(Vec2::new(x, -h), 0.0));
        assert!(side(-w) / side(w) > 1.08, "левый край заметно выше: {} {}", side(-w), side(w));
        let corner = |x: f32, y: f32| p.local(Vec2::new(x, y), 0.0).matrix2.determinant();
        assert!(corner(-w, -h) > corner(w, -h) && corner(-w, -h) > corner(-w, h) && corner(w, h) < corner(w, -h));
        // Ровная пластина ничего не меняет.
        let flat = Live::default().plate(Depth::BUTTON, 0.05, 1.0);
        assert!(flat.project(Vec2::new(w, h), 0.0).distance(Vec2::new(w, h)) < 1e-3);
    }

    #[test]
    fn ui_fx_motion_off_keeps_plates_flat() {
        let l = (0..60).fold(Live::default(), |l, _| l.step(Some((Vec2::ZERO, 1.0)), false, false, 1.0 / 60.0));
        assert_eq!((l.tilt, l.hover), (Vec2::ZERO, 1.0));
    }

    #[test]
    fn ui_fx_corners_stay_inside_the_margin() {
        for (d, half, grow) in [(Depth::BUTTON, Vec2::new(170.0, 30.0), 0.03), (Depth::CARD, Vec2::new(92.0, 161.0), 0.035), (Depth::SMALL, Vec2::new(160.0, 19.0), 0.05)] {
            let m = FxButton::new(Look::Calm, String::new(), grow, d).margin();
            for (x, y) in [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
                for t in [Vec2::ONE, -Vec2::ONE, Vec2::new(1.0, -1.0), Vec2::new(-1.0, 1.0)] {
                    let p = Live { tilt: t * 1.1, hover: 1.0, ..default() }.plate(d, grow, 1.0).project(half * Vec2::new(x, y), 0.0);
                    assert!((p.abs() - half).max_element() < m - 4.0, "{p}");
                }
            }
        }
    }

    #[test]
    fn ui_fx_title_answers_only_over_the_letters() {
        assert_eq!(title_power(Vec2::new(0.5, 0.3), 0.66), 1.0);
        for out in [Vec2::new(0.5, 0.8), Vec2::new(0.5, -0.01), Vec2::new(1.01, 0.3)] {
            assert_eq!(title_power(out, 0.66), 0.0);
        }
    }
}
